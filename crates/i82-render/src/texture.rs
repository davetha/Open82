use std::collections::HashMap;
use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use i82_formats::ascii::WeatherKind;
use i82_formats::image_fmt::{decode_bmp, decode_texture_by_ext, decode_tga};
use i82_formats::sbx::{MAT_FLAG_ADDITIVE, MAT_FLAG_UNLIT, SbxMaterial};
use i82_vfs::VfsProvider;

use crate::I82RenderConfig;
use crate::night::{self, NeonArtCache, Pavement};
use crate::realism::{
    RealismOptions, SurfaceClass, SurfaceMaps, SurfaceTiling, add_paint_flakes, append_orm_mips,
    halve_rgba, synthesize_surface,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextureRole {
    Terrain,
    Road,
    Water,
    Prop,
    VehiclePaint,
    Sky,
    HorizonPanorama,
}

#[derive(Debug, Default)]
pub struct TextureCache {
    pub handles: HashMap<(String, TextureRole), (Handle<Image>, bool)>,
    pub normal_handles: HashMap<(String, TextureRole), Handle<Image>>,
    pub roughness_handles: HashMap<(String, TextureRole), Handle<Image>>,
    /// Retail 1999 car-paint shine masks decoded from the 32-bit TGA alpha channel (`0x10131e00`,
    /// R3) before alpha is forced opaque on the diffuse texture.
    pub paint_shine_masks: HashMap<String, (u32, u32, Vec<u8>)>,
    pub missing: Vec<String>,
    pub texture_upscale_2x: bool,
    pub anisotropic_filtering: bool,
    pub enhanced_lighting: bool,
    pub mesh_subdivision: bool,
    pub hardware_raytracing: bool,
    /// Enhanced Graphics v5 layers.
    pub realism: RealismOptions,
    /// Arena surface water in `[0, 1]`. Stays 0 unless `realism.wet_surfaces` is on.
    pub wetness: f32,
    /// Neon Lighting applies to this arena.
    pub(crate) neon_lights: bool,
    /// The arena plays at night, so rooms behind generated windows are lit.
    pub(crate) night: bool,
    /// Paint sheets replaced by those of detailed cars. The far model wears them too.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) detailed_paints: std::collections::HashSet<String>,
    /// Night finish for paved ground in this arena.
    pub(crate) pavement: Option<Pavement>,
    pub(crate) neon: NeonArtCache,
    pub(crate) surface_maps: HashMap<(String, TextureRole), SurfaceMaps>,
    /// Pictures of water or glass: no texel of them is solid or empty.
    see_through: std::collections::HashSet<String>,
    /// Additional level-zero texels allocated by upscaling in this cache.
    pub extra_texels: usize,
}

impl TextureCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_config(cfg: &I82RenderConfig) -> Self {
        Self {
            texture_upscale_2x: cfg.texture_upscale_2x,
            anisotropic_filtering: cfg.anisotropic_filtering,
            enhanced_lighting: cfg.enhanced_lighting,
            mesh_subdivision: cfg.mesh_subdivision,
            hardware_raytracing: cfg.hardware_raytracing,
            realism: cfg.realism,
            ..Self::default()
        }
    }

    /// Vegas walls ship unlit. They must take light once there is any to take.
    pub(crate) fn is_self_lit(&mut self, mat: &SbxMaterial, vfs: &dyn VfsProvider) -> bool {
        // Detailed Vegas fronts need light for their relief. Other unlit walls are lit interiors.
        let vegas = |m: &SbxMaterial| {
            let name = m.texture_name.as_deref().unwrap_or_default().as_bytes();
            name.get(..2).is_some_and(|p| p.eq_ignore_ascii_case(b"lv"))
        };
        // The cockpit (`vp_*`) is as bright at night as by day.
        let cockpit = mat
            .texture_name
            .as_deref()
            .is_some_and(|n| n.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("vp_")));
        if cockpit {
            return true;
        }
        let relit = self.neon_lights || (self.realism.detailed_buildings && vegas(mat));
        mat.flags & (MAT_FLAG_UNLIT | MAT_FLAG_ADDITIVE) != 0
            && !(relit && self.neon.is_unlit_wall(mat, vfs))
    }

    /// How a prop with alpha is drawn: cut out at the edges, or blended if all of it is see-through.
    pub(crate) fn prop_alpha(&self, mat: &SbxMaterial) -> AlphaMode {
        let name = mat.texture_name.as_deref().unwrap_or_default();
        if self
            .see_through
            .contains(&name.trim().replace('\\', "/").to_ascii_lowercase())
        {
            AlphaMode::Blend
        } else {
            AlphaMode::Mask(0.45)
        }
    }

    fn pavement(&self, name: &str, role: TextureRole) -> Option<Pavement> {
        let class = SurfaceClass::from_ground(name, role == TextureRole::Road);
        self.pavement.filter(|_| {
            matches!(role, TextureRole::Terrain | TextureRole::Road) && night::is_paved(class)
        })
    }

    /// Like [`Self::from_config`], plus the arena's authored weather for wet surfaces.
    pub fn for_arena(cfg: &I82RenderConfig, weather: WeatherKind) -> Self {
        let mut cache = Self::from_config(cfg);
        if cfg.realism.wet_surfaces {
            cache.wetness = crate::weather_wetness(weather);
        }
        cache
    }

    pub fn load(
        &mut self,
        name: &str,
        role: TextureRole,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<(Handle<Image>, bool)> {
        let key = name.trim().replace('\\', "/").to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.handles.get(&(key.clone(), role)) {
            return Some(cached.clone());
        }

        let bytes = match vfs.read_bytes(&key) {
            Ok(b) => b,
            Err(_) if role == TextureRole::VehiclePaint && !key.contains('/') => {
                match vfs.read_bytes(&format!("paint/{key}")) {
                    Ok(b) => b,
                    Err(_) => {
                        self.record_missing(&key);
                        return None;
                    }
                }
            }
            Err(_) => {
                self.record_missing(&key);
                return None;
            }
        };

        let mut decoded = match decode_texture_by_ext(&key, &bytes) {
            Ok(img) => img,
            Err(_) => {
                self.record_missing(&key);
                return None;
            }
        };

        let (width, height, mut rgba8, has_alpha) = match role {
            TextureRole::VehiclePaint => {
                // Retail DLL 0x10131e00 (R3): vehicle paint TGAs store the per-texel env-map
                // reflection/glossiness mask in the alpha channel (0 = matte rubber/trim,
                // 255 = chrome/glossy paint). Preserve it before making diffuse alpha opaque.
                let mut has_shine_variation = false;
                let mut shine = Vec::with_capacity((decoded.width * decoded.height) as usize);
                for px in decoded.rgba8.as_chunks_mut::<4>().0 {
                    let a = px[3];
                    if a < 250 {
                        has_shine_variation = true;
                    }
                    shine.push(a);
                    px[3] = 255;
                }
                if has_shine_variation {
                    self.paint_shine_masks
                        .insert(key.clone(), (decoded.width, decoded.height, shine));
                }
                (decoded.width, decoded.height, decoded.rgba8, false)
            }
            TextureRole::Terrain | TextureRole::Road | TextureRole::Water => {
                if key.ends_with(".bmp") {
                    for px in decoded.rgba8.as_chunks_mut::<4>().0 {
                        px[3] = 255;
                    }
                    (decoded.width, decoded.height, decoded.rgba8, false)
                } else {
                    (
                        decoded.width,
                        decoded.height,
                        decoded.rgba8,
                        decoded.has_alpha,
                    )
                }
            }
            TextureRole::HorizonPanorama => {
                let (w, h, rgba) =
                    unpack_two_strip_horizon(decoded.width, decoded.height, decoded.rgba8);
                let any_alpha = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
                (w, h, rgba, any_alpha)
            }
            TextureRole::Prop | TextureRole::Sky => (
                decoded.width,
                decoded.height,
                decoded.rgba8,
                decoded.has_alpha,
            ),
        };

        if width == 0 || height == 0 {
            return None;
        }
        if role == TextureRole::Prop && has_alpha && is_see_through(&rgba8) {
            self.see_through.insert(key.clone());
        }
        // Retail NR3: shipped `i82.cfg` enables `MIPMapping` + `TriLinearFiltering 1` on world
        // surfaces so distant building windows and terrain tiles never shimmer.
        let mipmapped = !matches!(role, TextureRole::Sky | TextureRole::HorizonPanorama);
        let edges = TextureEdges::for_texture(&key, role, mipmapped);
        if has_alpha && self.texture_upscale_2x {
            pad_transparent_edges(width as usize, &mut rgba8);
        }
        let (width, height, mut rgba8) = if self.texture_upscale_2x
                && width.max(height) <= 256
                && !is_glow_or_smoke(&key)
                // Hard edges turn soft clouds into squares.
                && !matches!(role, TextureRole::Sky | TextureRole::HorizonPanorama)
        {
            let world = matches!(
                role,
                TextureRole::Terrain | TextureRole::Road | TextureRole::Prop
            );
            // Terrain is loaded first. Limit browser upscaling to 8 Mi extra
            // texels per cache (~85 MiB with diffuse, normals and all mips).
            // Late props and paint can fall back to 2x or retail resolution.
            let remaining = if cfg!(target_arch = "wasm32") {
                (8 * 1024 * 1024usize).saturating_sub(self.extra_texels)
            } else {
                usize::MAX
            };
            let scale = upscale_factor(width, height, world, remaining);
            self.extra_texels += width as usize * height as usize * (scale * scale - 1);
            if scale == 1 {
                (width, height, rgba8)
            } else if world {
                // Keeping edges hard turns speckled rock and snow into a field of squares. Only
                // paving has painted edges to keep.
                let soft = match role {
                    TextureRole::Terrain => !matches!(
                        SurfaceClass::from_ground(&key, false),
                        SurfaceClass::Asphalt
                            | SurfaceClass::Concrete
                            | SurfaceClass::Polished
                            | SurfaceClass::Metal
                    ),
                    TextureRole::Prop => is_bare_ground(&key),
                    _ => false,
                };
                upscale_world(width, height, &rgba8, edges, role, scale == 4, soft)
            } else {
                upscale_rgba_2x_edge_preserving(width, height, &rgba8)
            }
        } else {
            (width, height, rgba8)
        };
        let sampler = edges.sampler(self.anisotropic_filtering);
        let format = TextureFormat::Rgba8UnormSrgb;
        let image = if mipmapped {
            if has_alpha {
                pad_transparent_edges(width as usize, &mut rgba8);
            }
            build_mipmapped_rgba8_image(width, height, rgba8, format, sampler)
        } else {
            rgba8_image(width, height, rgba8, format, sampler)
        };
        let handle = images.add(image);
        let entry = (handle, has_alpha);
        self.handles.insert((key, role), entry.clone());
        Some(entry)
    }

    /// Synthesize a tiling-safe tangent-space normal map on the fly directly from the
    /// original 1999 diffuse texture when `enhanced_lighting` is enabled (Classic 1999 returns `None`).
    pub fn load_normal_map(
        &mut self,
        name: &str,
        role: TextureRole,
        strength: f32,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let flakes = self.realism.paint_flake && role == TextureRole::VehiclePaint;
        if !(self.enhanced_lighting || self.realism.pbr_materials || flakes) {
            return None;
        }
        let key = name.trim().replace('\\', "/").to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.normal_handles.get(&(key.clone(), role)) {
            return Some(cached.clone());
        }
        // During scene construction the diffuse is still resident in Assets.
        // Reuse precisely its base level, including grain, alpha policy and scale.
        let (diffuse, _) = self.load(&key, role, vfs, images)?;
        let source = images.get(&diffuse)?;
        let (w, h) = (source.width(), source.height());
        let rgba = source.data.as_deref()?.get(..w as usize * h as usize * 4)?;
        let edges = TextureEdges::for_texture(&key, role, true);
        let mut normal_rgba =
            surface_normals(w, h, rgba, strength, edges, role == TextureRole::Water);
        // Only real car paint (32-bit TGAs) carries flake, not chrome trim textures.
        if flakes && key.ends_with(".tga") {
            let shine = self
                .paint_shine_masks
                .get(&key)
                .map(|(w, h, mask)| (*w as usize, *h as usize, mask.as_slice()));
            add_paint_flakes(w as usize, h as usize, &mut normal_rgba, rgba, shine);
        }
        if let Some(pavement) = self.pavement(&key, role) {
            let pinned = role == TextureRole::Terrain;
            pavement.smooth_normals(w as usize, h as usize, &mut normal_rgba, pinned);
        }
        let image = build_mipmapped_rgba8_image(
            w,
            h,
            normal_rgba,
            TextureFormat::Rgba8Unorm,
            edges.sampler(self.anisotropic_filtering),
        );
        let handle = images.add(image);
        self.normal_handles.insert((key, role), handle.clone());
        Some(handle)
    }

    /// Synthesizes a glTF-standard linear metallic-roughness texture (G = roughness, B = metallic).
    /// For retail vehicle paints with an alpha-channel shine mask (`0x10131e00`, R3), this runs in
    /// BOTH Classic 1999 and Enhanced modes so matte rubber/grilles/vents stay matte while painted
    /// body panels and chrome trim catch real specular/environment shine exactly where authored.
    pub fn load_metallic_roughness_map(
        &mut self,
        name: &str,
        role: TextureRole,
        is_vehicle_paint: bool,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let key = name.trim().replace('\\', "/").to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(cached) = self.roughness_handles.get(&(key.clone(), role)) {
            return Some(cached.clone());
        }
        let (diffuse, _) = self.load(&key, role, vfs, images)?;
        let shine_mask = if is_vehicle_paint {
            self.paint_shine_masks.get(&key)
        } else {
            None
        };
        let enhanced = self.enhanced_lighting || self.realism.pbr_materials;
        if !enhanced && shine_mask.is_none() {
            return None;
        }
        let source = images.get(&diffuse)?;
        let (w, h) = (source.width(), source.height());
        let rgba = source.data.as_deref()?.get(..w as usize * h as usize * 4)?;
        let mr_rgba = if let Some((sw, sh, mask)) = shine_mask {
            synthesize_vehicle_shine_metallic_roughness_map(w, h, rgba, *sw, *sh, mask, enhanced)
        } else {
            synthesize_metallic_roughness_map(w, h, rgba, is_vehicle_paint)
        };
        let edges = TextureEdges::for_texture(&key, role, true);
        let sampler = edges.sampler(self.anisotropic_filtering);
        let image = if self.realism.pbr_materials {
            let normals = self.normal_texels(&(key.clone(), role), w, h, images);
            orm_image(w, h, mr_rgba, normals, sampler)
        } else {
            build_mipmapped_rgba8_image(w, h, mr_rgba, TextureFormat::Rgba8Unorm, sampler)
        };
        let handle = images.add(image);
        self.roughness_handles.insert((key, role), handle.clone());
        Some(handle)
    }

    /// Level-zero texels of an already synthesized normal map, if it matches this size.
    fn normal_texels<'a>(
        &self,
        key: &(String, TextureRole),
        w: u32,
        h: u32,
        images: &'a Assets<Image>,
    ) -> Option<&'a [u8]> {
        let image = images.get(self.normal_handles.get(key)?)?;
        (image.width() == w && image.height() == h)
            .then(|| image.data.as_deref()?.get(..w as usize * h as usize * 4))
            .flatten()
    }

    /// Enhanced Graphics v5: roughness/metallic/AO and parallax depth synthesized from the same
    /// original texels as the diffuse. Returns `None` when no layer needs them.
    pub fn load_surface_maps(
        &mut self,
        name: &str,
        role: TextureRole,
        class: SurfaceClass,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<SurfaceMaps> {
        let pavement = self.pavement(name, role);
        if pavement.is_none() && !self.realism.wants_surface_maps(self.wetness) {
            return None;
        }
        let key = (name.trim().replace('\\', "/").to_ascii_lowercase(), role);
        if let Some(cached) = self.surface_maps.get(&key) {
            return Some(cached.clone());
        }
        let (diffuse, has_alpha) = self.load(&key.0, role, vfs, images)?;
        let source = images.get(&diffuse)?;
        let (w, h) = (source.width(), source.height());
        let rgba = source.data.as_deref()?.get(..w as usize * h as usize * 4)?;
        let edges = TextureEdges::for_texture(&key.0, role, true);
        let tiling = SurfaceTiling {
            repeat_u: edges.repeat_u,
            repeat_v: edges.repeat_v,
            pin_all_edges: role == TextureRole::Terrain,
        };
        let normals = self.normal_texels(&key, w, h, images);
        // Browser memory: these maps are low frequency, so cap them at 256 texels.
        let reduced = (cfg!(target_arch = "wasm32") && w.max(h) > 256).then(|| {
            let cap = |texels: &[u8]| {
                let mut out = (w as usize, h as usize, texels.to_vec());
                while out.0.max(out.1) > 256 {
                    out = halve_rgba(out.0, out.1, &out.2);
                }
                out
            };
            let (nw, nh, base) = cap(rgba);
            (nw as u32, nh as u32, base, normals.map(|n| cap(n).2))
        });
        let (w, h, rgba, normals) = match &reduced {
            Some((w, h, rgba, normals)) => (*w, *h, rgba.as_slice(), normals.as_deref()),
            None => (w, h, rgba, normals),
        };
        let mut texels = synthesize_surface(w, h, rgba, class, tiling, self.wetness)?;
        if let Some(pavement) = pavement {
            let (w, h) = (w as usize, h as usize);
            let pinned = tiling.pin_all_edges;
            pavement.finish(class, w, h, &mut texels.orm, &mut texels.depth, pinned);
        }
        let sampler = edges.sampler(self.anisotropic_filtering);
        let orm = (self.realism.pbr_materials || self.wetness > 0.0 || pavement.is_some())
            .then(|| orm_image(w, h, texels.orm, normals, sampler.clone()));
        let profile = class.profile();
        // Solari's deferred path has no parallax, and cutouts would shear their silhouettes.
        let depth = (self.realism.parallax_relief
            && profile.depth_uv > 0.0
            && !has_alpha
            && !self.hardware_raytracing)
            .then(|| {
                let mut image = Image::new(
                    Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    texels.depth,
                    TextureFormat::R8Unorm,
                    RenderAssetUsages::RENDER_WORLD,
                );
                image.sampler = sampler;
                image
            });
        let maps = SurfaceMaps {
            orm: orm.map(|image| images.add(image)),
            depth: depth.map(|image| images.add(image)),
            profile,
            wetness: self.wetness,
            pavement,
        };
        self.surface_maps.insert(key, maps.clone());
        Some(maps)
    }

    pub(crate) fn world_filtering(&self) -> bool {
        self.anisotropic_filtering
            || self.texture_upscale_2x
            || self.enhanced_lighting
            || self.pavement.is_some()
            || self.realism.wants_surface_maps(self.wetness)
    }

    fn record_missing(&mut self, key: &str) {
        if !self.missing.iter().any(|m| m == key) {
            self.missing.push(key.to_string());
        }
    }
}

#[derive(Clone, Copy)]
struct TextureEdges {
    repeat_u: bool,
    repeat_v: bool,
}

impl TextureEdges {
    const REPEAT: Self = Self {
        repeat_u: true,
        repeat_v: true,
    };

    fn for_texture(key: &str, role: TextureRole, enhanced: bool) -> Self {
        match role {
            TextureRole::Sky | TextureRole::HorizonPanorama => Self {
                repeat_u: true,
                repeat_v: false,
            },
            TextureRole::Road if enhanced => Self {
                repeat_u: false,
                repeat_v: true,
            },
            TextureRole::Terrain if enhanced => {
                // tXX_XX are repeating ground. Rotated c/d transition tiles
                // deliberately have different surface types at opposite ends.
                let name = key.rsplit('/').next().unwrap_or(key).as_bytes();
                let repeat = name.starts_with(b"t") && name.get(3) == Some(&b'_');
                Self {
                    repeat_u: repeat,
                    repeat_v: repeat,
                }
            }
            _ => Self::REPEAT,
        }
    }

    fn sampler(self, anisotropic: bool) -> ImageSampler {
        let mode = |repeat| {
            if repeat {
                ImageAddressMode::Repeat
            } else {
                ImageAddressMode::ClampToEdge
            }
        };
        ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: mode(self.repeat_u),
            address_mode_v: mode(self.repeat_v),
            address_mode_w: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            anisotropy_clamp: if anisotropic { 16 } else { 1 },
            ..default()
        })
    }
}

fn rgba8_image(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    format: TextureFormat,
    sampler: ImageSampler,
) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = sampler;
    image
}

// Keep the sRGB transfer functions out of the texel loop, especially on wasm.
static LINEAR: LazyLock<[f32; 256]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
});
static SRGB: LazyLock<[u8; 8193]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let v = i as f32 / 8192.0;
        let s = if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (s * 255.0 + 0.5) as u8
    })
});

fn encode_normal(n: Vec3) -> [u8; 4] {
    let n = n.normalize_or(Vec3::Z) * 127.5 + Vec3::splat(127.5);
    [n.x as u8, n.y as u8, n.z as u8, 255]
}

fn mip_texel<'a>(samples: impl Iterator<Item = (&'a [u8; 4], f32)>, srgb: bool) -> [u8; 4] {
    let mut sum = Vec3::ZERO;
    if !srgb {
        for (&[x, y, z, _], weight) in samples {
            sum += (Vec3::new(x as f32, y as f32, z as f32) - Vec3::splat(127.5)) * weight;
        }
        // Round after normalization to avoid accumulating a negative
        // half-byte bias at every level of a nearly flat normal map.
        let n = sum.normalize_or(Vec3::Z) * 127.5 + Vec3::splat(128.0);
        return [n.x as u8, n.y as u8, n.z as u8, 255];
    }
    let mut alpha = 0.0;
    let mut area = 0.0;
    let linear = &*LINEAR;
    for (&[r, g, b, a], weight) in samples {
        let coverage = a as f32 * weight;
        sum += Vec3::new(linear[r as usize], linear[g as usize], linear[b as usize]) * coverage;
        alpha += coverage;
        area += weight;
    }
    if alpha == 0.0 {
        return [0; 4];
    }
    let rgb = sum * (8192.0 / alpha);
    let srgb = &*SRGB;
    let encode = |v: f32| srgb[(v + 0.5) as usize];
    [
        encode(rgb.x),
        encode(rgb.y),
        encode(rgb.z),
        (alpha / area + 0.5) as u8,
    ]
}

// Let hardware bilinear filtering see the nearest visible color in the
// transparent gutter without changing a single coverage value.
fn pad_transparent_edges(width: usize, rgba: &mut [u8]) {
    let pixels = rgba.as_chunks_mut::<4>().0;
    for i in 0..pixels.len() {
        if pixels[i][3] != 0 {
            continue;
        }
        let x = i % width;
        let left = if x == 0 { i + width - 1 } else { i - 1 };
        let right = if x + 1 == width { i + 1 - width } else { i + 1 };
        let above = if i < width {
            i + pixels.len() - width
        } else {
            i - width
        };
        let below = if i + width >= pixels.len() {
            i + width - pixels.len()
        } else {
            i + width
        };
        if let Some(j) = [left, right, above, below]
            .into_iter()
            .find(|&j| pixels[j][3] != 0)
        {
            let [r, g, b, _] = pixels[j];
            pixels[i] = [r, g, b, 0];
        }
    }
}

fn downsample(src: &[[u8; 4]], dst: &mut [[u8; 4]], w: usize, h: usize, srgb: bool) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    if w.is_multiple_of(2) && h.is_multiple_of(2) {
        for y in 0..nh {
            for x in 0..nw {
                let i = 2 * (y * w + x);
                let samples = [i, i + 1, i + w, i + w + 1]
                    .into_iter()
                    .map(|j| (&src[j], 1.0));
                dst[y * nw + x] = mip_texel(samples, srgb);
            }
        }
        return;
    }
    // Exact box overlap for odd dimensions, including 1xN tails. A 5→2
    // reduction shares the middle column equally and retains the last one.
    for y in 0..nh {
        let (top, bottom) = (y * h, (y + 1) * h);
        for x in 0..nw {
            let (left, right) = (x * w, (x + 1) * w);
            let samples = (top / nh..bottom.div_ceil(nh)).flat_map(|sy| {
                let dy = bottom.min((sy + 1) * nh) - top.max(sy * nh);
                (left / nw..right.div_ceil(nw)).map(move |sx| {
                    let dx = right.min((sx + 1) * nw) - left.max(sx * nw);
                    (&src[sy * w + sx], (dx * dy) as f32)
                })
            });
            dst[y * nw + x] = mip_texel(samples, srgb);
        }
    }
}

/// A picture with only its first `levels` sizes, for sheets whose neighbours must not mix.
pub fn short_mips(width: u32, height: u32, rgba: Vec<u8>, levels: u32) -> Image {
    let format = TextureFormat::Rgba8UnormSrgb;
    let sampler = ImageSampler::linear();
    let mut image = build_mipmapped_rgba8_image(width, height, rgba, format, sampler);
    let levels = levels.min(image.texture_descriptor.mip_level_count);
    image.texture_descriptor.mip_level_count = levels;
    let size: u32 = (0..levels)
        .map(|l| (width >> l).max(1) * (height >> l).max(1) * 4)
        .sum();
    if let Some(data) = image.data.as_mut() {
        data.truncate(size as usize);
    }
    image
}

pub(crate) fn build_mipmapped_rgba8_image(
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    format: TextureFormat,
    sampler: ImageSampler,
) -> Image {
    // Image::new validates just level zero. Bevy uploads single-layer data
    // through wgpu create_texture_with_data in tightly packed mip order.
    let mut image = rgba8_image(width, height, rgba, format, sampler);
    let levels = width.max(height).ilog2() + 1;
    let data = image.data.get_or_insert_default();
    let extra = (1..levels)
        .map(|l| (width >> l).max(1) as usize * (height >> l).max(1) as usize * 4)
        .sum();
    data.reserve_exact(extra);
    let srgb = format == TextureFormat::Rgba8UnormSrgb;
    let mut start = 0;
    let (mut w, mut h) = (width as usize, height as usize);
    for _ in 1..levels {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let end = data.len();
        data.resize(end + nw * nh * 4, 0);
        let (prev, next) = data[start..].split_at_mut(end - start);
        downsample(
            prev.as_chunks::<4>().0,
            next.as_chunks_mut::<4>().0,
            w,
            h,
            srgb,
        );
        if srgb {
            pad_transparent_edges(nw, next);
        }
        start = end;
        (w, h) = (nw, nh);
    }
    image.texture_descriptor.mip_level_count = levels;
    image
}

/// Linear occlusion/roughness/metallic image. `build_mipmapped_rgba8_image` treats every linear
/// texture as a normal map, which is wrong for these channels.
fn orm_image(
    width: u32,
    height: u32,
    mut orm: Vec<u8>,
    normals: Option<&[u8]>,
    sampler: ImageSampler,
) -> Image {
    let base = orm.clone();
    let levels = append_orm_mips(width as usize, height as usize, &mut orm, normals);
    let mut image = rgba8_image(width, height, base, TextureFormat::Rgba8Unorm, sampler);
    image.data = Some(orm);
    image.texture_descriptor.mip_level_count = levels;
    image
}

/// Interstate '82 `htXXsl00.tga` 256x256 horizon files pack two 256x128 strips vertically
/// (top half = strip 0, bottom half = strip 1, separated by a transparent sky row at y = height/2).
/// Stitch them side-by-side into a single seamless (2*W)x(H/2) 360-degree panorama strip.
pub fn unpack_two_strip_horizon(width: u32, height: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h < 4 || !h.is_multiple_of(2) || rgba.len() != w * h * 4 {
        return (width, height, rgba);
    }

    let half_h = h / 2;
    let mid_row_start = half_h * w * 4;
    let mid_row = &rgba[mid_row_start..mid_row_start + w * 4];
    let mid_transparent = mid_row
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] < 32)
        .count();
    let is_two_strip = mid_transparent * 2 >= w;

    let (out_w, out_h, mut out) = if is_two_strip {
        let out_w = w * 2;
        let mut stitched = vec![0u8; out_w * half_h * 4];
        for y in 0..half_h {
            let src_top = &rgba[y * w * 4..(y + 1) * w * 4];
            let src_bot = &rgba[(half_h + y) * w * 4..(half_h + y + 1) * w * 4];
            let dst_left = y * out_w * 4;
            let dst_right = dst_left + w * 4;
            stitched[dst_left..dst_left + w * 4].copy_from_slice(src_top);
            stitched[dst_right..dst_right + w * 4].copy_from_slice(src_bot);
        }
        (out_w, half_h, stitched)
    } else {
        (w, h, rgba)
    };

    // Keep the bottom ground band fully opaque so the lower edge does not show sky through it.
    let solid_rows = out_h.min(3);
    for y in (out_h - solid_rows)..out_h {
        let row = &mut out[y * out_w * 4..(y + 1) * out_w * 4];
        for px in row.as_chunks_mut::<4>().0 {
            if px[3] > 0 {
                px[3] = 255;
            }
        }
    }

    (out_w as u32, out_h as u32, out)
}

/// Pure-Rust runtime 2x edge-preserving upscaler (AdvMAME2x / EPX with perceptual tolerance
/// plus subtle opaque-interior unsharp detail pass). Enhances original 1999 64x64..256x256
/// textures in memory without modifying or replacing any retail disc assets.
pub fn upscale_rgba_2x_edge_preserving(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() != w * h * 4 {
        return (width, height, rgba.to_vec());
    }
    let px = |x: usize, y: usize| -> [u8; 4] {
        let i = (y * w + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    let similar = |a: [u8; 4], b: [u8; 4]| -> bool {
        (a[0] as i32 - b[0] as i32).abs() <= 26
            && (a[1] as i32 - b[1] as i32).abs() <= 26
            && (a[2] as i32 - b[2] as i32).abs() <= 26
            && (a[3] as i32 - b[3] as i32).abs() <= 32
    };
    let blend = |a: [u8; 4], b: [u8; 4]| -> [u8; 4] {
        [
            ((a[0] as u16 + b[0] as u16) >> 1) as u8,
            ((a[1] as u16 + b[1] as u16) >> 1) as u8,
            ((a[2] as u16 + b[2] as u16) >> 1) as u8,
            ((a[3] as u16 + b[3] as u16) >> 1) as u8,
        ]
    };

    let ow = w * 2;
    let oh = h * 2;
    let mut out = vec![0u8; ow * oh * 4];

    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let c = px(x, y);
            let n = px(x, ym);
            let s = px(x, yp);
            let w_px = px(xm, y);
            let e = px(xp, y);

            let (p0, p1, p2, p3) = if !similar(n, s) && !similar(w_px, e) {
                (
                    if similar(w_px, n) { blend(c, w_px) } else { c },
                    if similar(n, e) { blend(c, e) } else { c },
                    if similar(w_px, s) { blend(c, w_px) } else { c },
                    if similar(s, e) { blend(c, e) } else { c },
                )
            } else {
                (c, c, c, c)
            };

            let put = |buf: &mut [u8], dx: usize, dy: usize, col: [u8; 4]| {
                let idx = (dy * ow + dx) * 4;
                buf[idx..idx + 4].copy_from_slice(&col);
            };
            put(&mut out, x * 2, y * 2, p0);
            put(&mut out, x * 2 + 1, y * 2, p1);
            put(&mut out, x * 2, y * 2 + 1, p2);
            put(&mut out, x * 2 + 1, y * 2 + 1, p3);
        }
    }

    // Subtle 0.16 unsharp detail pass on interior opaque pixels to crisp up stripes & signage
    let base = out.clone();
    for y in 1..(oh - 1) {
        for x in 1..(ow - 1) {
            let i = (y * ow + x) * 4;
            if base[i + 3] < 250 {
                continue;
            }
            let n = ((y - 1) * ow + x) * 4;
            let s = ((y + 1) * ow + x) * 4;
            let l = (y * ow + (x - 1)) * 4;
            let r = (y * ow + (x + 1)) * 4;
            if base[n + 3] < 250 || base[s + 3] < 250 || base[l + 3] < 250 || base[r + 3] < 250 {
                continue;
            }
            for ch in 0..3 {
                let c = base[i + ch] as i32;
                let avg = (base[n + ch] as i32
                    + base[s + ch] as i32
                    + base[l + ch] as i32
                    + base[r + ch] as i32)
                    >> 2;
                let sharp = c + (((c - avg) * 16) / 100);
                out[i + ch] = sharp.clamp(0, 255) as u8;
            }
        }
    }

    (ow as u32, oh as u32, out)
}

fn neighbors(i: usize, size: usize, repeat: bool) -> [usize; 2] {
    let prev = if i > 0 {
        i - 1
    } else if repeat {
        size - 1
    } else {
        0
    };
    let next = if i + 1 < size {
        i + 1
    } else if repeat {
        0
    } else {
        i
    };
    [prev, next]
}

fn luminance([r, g, b, _]: [u8; 4]) -> i32 {
    (77 * r as i32 + 150 * g as i32 + 29 * b as i32) >> 8
}

// Texel coordinates are periodic, including on non-square maps. The seed
// comes from the source texel so neighboring materials don't share a pattern.
fn grain(x: usize, y: usize, w: usize, h: usize, seed: i32) -> i32 {
    let mut v = ((y % h) * w + x % w) as u32 ^ (seed as u32).wrapping_mul(0x9e37_79b9);
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    ((v >> 23) as i32) - 256
}

/// Reconstruct at quarter-texel offsets. Each axis contributes up to 1/4
/// of a neighbor, falling to zero across paint edges and alpha transitions.
fn world_pass(
    w: usize,
    h: usize,
    rgba: &[u8],
    edges: TextureEdges,
    grain_limit: i32,
    soft: bool,
) -> Vec<u8> {
    let src = rgba.as_chunks::<4>().0;
    let mut out = vec![0; w * h * 16];
    let dst = out.as_chunks_mut::<4>().0;
    let ow = w * 2;
    for y in 0..h {
        let [up, down] = neighbors(y, h, edges.repeat_v);
        for x in 0..w {
            let [left, right] = neighbors(x, w, edges.repeat_u);
            let c = src[y * w + x];
            let adjacent = [
                src[y * w + left],
                src[y * w + right],
                src[up * w + x],
                src[down * w + x],
            ];
            let luma = luminance(c);
            let weights = adjacent.map(|p| {
                if p[3] != c[3] {
                    return 0;
                }
                if soft {
                    return 64;
                }
                let delta = p[0]
                    .abs_diff(c[0])
                    .max(p[1].abs_diff(c[1]))
                    .max(p[2].abs_diff(c[2]));
                64 - delta.saturating_sub(12).min(64) as i32
            });
            let opaque = c[3] == 255 && adjacent.iter().all(|p| p[3] == 255);
            let (sharp, amplitude) = if opaque && grain_limit > 0 {
                let [l, r, t, b] = adjacent.map(luminance);
                let contrast = (l - r).abs().max((t - b).abs());
                let sharp = ((4 * luma - l - r - t - b) / 16).clamp(-6, 6);
                (sharp, (6 + contrast / 9).min(grain_limit))
            } else {
                (0, 0)
            };
            for dy in 0..2 {
                for dx in 0..2 {
                    let (ox, oy) = (x * 2 + dx, y * 2 + dy);
                    let noise = if amplitude == 0 {
                        0
                    } else {
                        grain(ox, oy, ow, h * 2, luma) * amplitude
                    };
                    let pixel = &mut dst[oy * ow + ox];
                    for ch in 0..3 {
                        let center = c[ch] as i32;
                        let along_u = (adjacent[dx][ch] as i32 - center) * weights[dx];
                        let along_v = (adjacent[dy + 2][ch] as i32 - center) * weights[dy + 2];
                        let value = center + ((along_u + along_v + 128) >> 8) + sharp;
                        pixel[ch] = (value + value * noise / 25600).clamp(0, 255) as u8;
                    }
                    // Holes get round edges, or a chain-link fence becomes a basket of bars.
                    let alpha = i32::from(c[3]);
                    let along_u = (i32::from(adjacent[dx][3]) - alpha) * 64;
                    let along_v = (i32::from(adjacent[dy + 2][3]) - alpha) * 64;
                    pixel[3] = (alpha + ((along_u + along_v + 128) >> 8)) as u8;
                }
            }
        }
    }
    out
}

/// Lamp glows, smoke and fire are soft spots: finding edges in them makes staircases.
fn is_glow_or_smoke(name: &str) -> bool {
    ["lfh", "lff", "pfx", "xplna", "grdfir", "shockwav"]
        .iter()
        .any(|s| name.starts_with(s))
}

/// Rock and earth on a model: mine walls (`li_ft00`), tunnels (`a_rktnl1`), ground tiles
/// (`tftcdy00`).
fn is_bare_ground(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    let tile = stem.len() == 8 && stem.starts_with('t') && stem.ends_with("00");
    tile || stem.contains("ft0") || stem.starts_with("a_rk") || stem.starts_with("a_snb")
}

fn upscale_factor(width: u32, height: u32, world: bool, remaining: usize) -> usize {
    let pixels = width as usize * height as usize;
    if world && width.max(height) <= 128 && 15 * pixels <= remaining {
        4
    } else if width.max(height) <= 256 && 3 * pixels <= remaining {
        2
    } else {
        1
    }
}

fn upscale_world(
    width: u32,
    height: u32,
    rgba: &[u8],
    edges: TextureEdges,
    role: TextureRole,
    twice: bool,
    soft: bool,
) -> (u32, u32, Vec<u8>) {
    let (w, h) = (width as usize, height as usize);
    let limit = if role == TextureRole::Prop { 8 } else { 11 };
    if twice {
        let first = world_pass(w, h, rgba, edges, 0, soft);
        (
            4 * width,
            4 * height,
            world_pass(2 * w, 2 * h, &first, edges, limit, soft),
        )
    } else {
        (
            2 * width,
            2 * height,
            world_pass(w, h, rgba, edges, limit, soft),
        )
    }
}

/// Multiscale height gradients in tangent space. The public helper wraps both axes.
pub fn generate_sobel_normal_map(width: u32, height: u32, rgba: &[u8], strength: f32) -> Vec<u8> {
    surface_normals(width, height, rgba, strength, TextureEdges::REPEAT, false)
}

fn stencil(i: usize, size: usize, repeat: bool) -> [usize; 4] {
    let [l, r] = neighbors(i, size, repeat);
    [
        neighbors(l, size, repeat)[0],
        l,
        r,
        neighbors(r, size, repeat)[1],
    ]
}

fn surface_normals(
    width: u32,
    height: u32,
    rgba: &[u8],
    strength: f32,
    edges: TextureEdges,
    water: bool,
) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        return vec![128, 128, 255, 255];
    }
    let src = rgba.as_chunks::<4>().0;
    let mut lum = Vec::with_capacity(w * h);
    for (i, &pixel) in src.iter().enumerate() {
        let mut value = luminance(pixel) as f32;
        if water {
            // A quarter-turn and three repeats of the same retail height
            // field give cross-ripples without a second plane or texture bind.
            let u = (i / w * 3 % h) * w / h;
            let v = h - 1 - (i % w * 3 % w) * h / w;
            value = 0.72 * value + 0.28 * luminance(src[v * w + u]) as f32;
        }
        lum.push(value * (strength / 255.0));
    }
    let columns: Vec<_> = (0..w).map(|x| stencil(x, w, edges.repeat_u)).collect();
    let mut out = vec![0; rgba.len()];
    let pixels = out.as_chunks_mut::<4>().0;
    for y in 0..h {
        let [tt, t, b, bb] = stencil(y, h, edges.repeat_v).map(|row| row * w);
        let mid = y * w;
        for (x, &[ll, l, r, rr]) in columns.iter().enumerate() {
            if src[mid + x][3] == 0 {
                pixels[mid + x] = [128, 128, 255, 255];
                continue;
            }
            // Dilated 5x5 and standard 3x3 Sobel capture masonry and
            // original artwork. The central difference retains fine grit.
            let sobel = |left: usize, right: usize, top: usize, bottom: usize| {
                let a = lum[bottom + right] - lum[top + left];
                let d = lum[top + right] - lum[bottom + left];
                Vec2::new(
                    a + d + 2.0 * (lum[mid + right] - lum[mid + left]),
                    a - d + 2.0 * (lum[bottom + x] - lum[top + x]),
                )
            };
            let fine = Vec2::new(lum[mid + r] - lum[mid + l], lum[b + x] - lum[t + x]);
            let grad = sobel(ll, rr, tt, bb) * 0.20 + sobel(l, r, t, b) * 0.30 + fine * 0.65;
            // Our bitangent follows increasing V, so both slopes oppose rising height.
            pixels[mid + x] = encode_normal(Vec3::new(-grad.x, -grad.y, 1.0));
        }
    }
    out
}

/// Synthesizes a glTF-standard linear metallic-roughness texture (R=1, G=roughness, B=metallic)
/// strictly from original 1999 diffuse texels: smooth painted areas stay glossy, dark rubber/grime
/// and high-frequency seams go matte, and bright neutral-chroma chrome highlights gain metallic sheen.
/// Builds a glTF linear metallic-roughness texture driven directly by the retail 1999 vehicle
/// paint TGA alpha-channel shine mask (`0x10131e00`, R3):
/// - alpha = 0 (tires, rubber trim, grilles, vents) -> matte (`roughness ~0.90`, `metallic ~0.04`)
/// - alpha = 128..190 (painted steel panels) -> glossy automotive sheen
/// - alpha >= 200 (chrome bumpers, mirrors, glass specular) -> crisp metallic reflection
/// Glass and water (no holes, much of it half clear) or a soft glow (hardly any solid part).
/// Fences, trees and signs are neither: they stay cut out, so that they hide what is behind.
fn is_see_through(rgba: &[u8]) -> bool {
    let texels = rgba.as_chunks::<4>().0;
    let holes = texels.iter().filter(|p| p[3] < 25).count();
    let solid = texels.iter().filter(|p| p[3] >= 232).count();
    let half = texels.len() - holes - solid;
    let percent = |n: usize| n * 100 / texels.len().max(1);
    (holes == 0 && percent(half) >= 35) || (percent(solid) < 5 && percent(half) >= 25)
}

pub fn synthesize_vehicle_shine_metallic_roughness_map(
    width: u32,
    height: u32,
    rgba: &[u8],
    shine_w: u32,
    shine_h: u32,
    shine_mask: &[u8],
    enhanced: bool,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let sw = shine_w.max(1) as usize;
    let sh = shine_h.max(1) as usize;
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let sy = (y * sh / h.max(1)).min(sh - 1);
        for x in 0..w {
            let sx = (x * sw / w.max(1)).min(sw - 1);
            let idx = y * w + x;
            let shine = shine_mask.get(sy * sw + sx).copied().unwrap_or(128) as f32 / 255.0;
            let px = &rgba[idx * 4..idx * 4 + 4];
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1e-4 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let is_chrome = shine > 0.72 && max_c > 0.55 && sat < 0.22;
            let rough = if is_chrome {
                if enhanced { 0.10 } else { 0.16 }
            } else {
                let min_r = if enhanced { 0.14 } else { 0.20 };
                (0.92 - shine * (0.92 - min_r)).clamp(min_r, 0.95)
            };
            let metal = if is_chrome {
                if enhanced { 0.88 } else { 0.72 }
            } else {
                let max_m = if enhanced { 0.58 } else { 0.42 };
                (0.04 + shine * max_m).clamp(0.04, 0.85)
            };
            let oi = idx * 4;
            out[oi] = 255;
            out[oi + 1] = (rough * 255.0).round().clamp(0.0, 255.0) as u8;
            out[oi + 2] = (metal * 255.0).round().clamp(0.0, 255.0) as u8;
            out[oi + 3] = 255;
        }
    }
    out
}

pub fn synthesize_metallic_roughness_map(
    width: u32,
    height: u32,
    rgba: &[u8],
    is_vehicle_paint: bool,
) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let mut lum = vec![0.0_f32; w * h];
    for (dst, px) in lum.iter_mut().zip(rgba.chunks_exact(4)) {
        *dst = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
    }
    let mut out = vec![255u8; w * h * 4];
    for y in 0..h {
        let ym = y.saturating_sub(1);
        let yp = (y + 1).min(h - 1);
        for x in 0..w {
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(w - 1);
            let idx = y * w + x;
            let px = &rgba[idx * 4..idx * 4 + 4];
            let r = px[0] as f32 / 255.0;
            let g = px[1] as f32 / 255.0;
            let b = px[2] as f32 / 255.0;
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = if max_c > 1e-4 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let l = lum[idx];
            let gx = (lum[y * w + xp] - lum[y * w + xm]).abs();
            let gy = (lum[yp * w + x] - lum[ym * w + x]).abs();
            let detail = (gx + gy).clamp(0.0, 1.0);

            let (rough, metal) = if is_vehicle_paint {
                // Dark vents/tires/trim are matte; smooth paint panels stay glossy; bright neutral pixels read as chrome.
                let is_chrome = l > 0.62 && sat < 0.18;
                let rough = if is_chrome {
                    (0.14 + detail * 0.25).clamp(0.10, 0.55)
                } else if l < 0.16 {
                    (0.76 + detail * 0.20).clamp(0.65, 0.96)
                } else {
                    (0.24 + detail * 0.45 + (1.0 - l) * 0.18).clamp(0.16, 0.85)
                };
                let metal = if is_chrome {
                    0.85
                } else if l < 0.16 {
                    0.06
                } else {
                    (0.32 + sat * 0.22).clamp(0.20, 0.60)
                };
                (rough, metal)
            } else {
                let rough = (0.68 + detail * 0.28 - l * 0.12).clamp(0.38, 0.96);
                let metal = if l > 0.68 && sat < 0.16 { 0.35 } else { 0.02 };
                (rough, metal)
            };

            let oi = idx * 4;
            out[oi] = 255;
            out[oi + 1] = (rough * 255.0).round().clamp(0.0, 255.0) as u8;
            out[oi + 2] = (metal * 255.0).round().clamp(0.0, 255.0) as u8;
            out[oi + 3] = 255;
        }
    }
    out
}

/// Decode a retail vehicle paint `.tga`/`.bmp` preserving its original 32-bit RGBA bytes
/// (including the raw shine-mask alpha channel required by retail `0x1017d520` dent stamping).
pub fn decode_raw_rgba_for_paint(name: &str, vfs: &dyn VfsProvider) -> Option<(u32, u32, Vec<u8>)> {
    let key = name.trim().replace('\\', "/");
    if key.is_empty() {
        return None;
    }
    let bytes = vfs.read_bytes(&key).ok()?;
    let lower = key.to_ascii_lowercase();
    let decoded = if lower.ends_with(".bmp") {
        decode_bmp(&bytes).ok()?
    } else if lower.ends_with(".tga") {
        decode_tga(&bytes).ok()?
    } else {
        decode_tga(&bytes).or_else(|_| decode_bmp(&bytes)).ok()?
    };
    if decoded.width == 0
        || decoded.height == 0
        || decoded.rgba8.len() < (decoded.width * decoded.height * 4) as usize
    {
        return None;
    }
    Some((decoded.width, decoded.height, decoded.rgba8))
}

/// Exact retail DLL `0x1017d520` (called via `0x1006b6b0` -> `0x1017ee80` -> `0x1017cfd0` mode 4)
/// `paintdmg.tga` dent/scuff stamper onto a vehicle's 32-bit RGBA paint texture.
///
/// For each overlapping texel centered at wrapped UV `(center_u, center_v)`:
/// - If `dst_a > 128` (chrome/glass/lights), the pixel is skipped untouched.
/// - Otherwise RGB applies signed offset around mid-grey (`(src + dst - 128).clamp(0, 255)`)
///   and alpha scales shine (`(src_a * dst_a) >> 8`).
#[allow(clippy::too_many_arguments)]
pub fn stamp_paint_damage_rgba(
    dst: &mut [u8],
    dst_w: usize,
    dst_h: usize,
    stamp: &[u8],
    stamp_w: usize,
    stamp_h: usize,
    center_u: f32,
    center_v: f32,
) -> bool {
    if dst_w == 0
        || dst_h == 0
        || stamp_w == 0
        || stamp_h == 0
        || dst.len() < dst_w * dst_h * 4
        || stamp.len() < stamp_w * stamp_h * 4
    {
        return false;
    }
    // Retail DLL 0x1006b6b0 -> 0x1017ee80 -> 0x1017cfd0: truncates raw UV * size directly
    // (no wrapping; UV 1.0 clips off-edge) and places the 32x32 stamp upper-left at (x0, y0).
    let x0 = (center_u * dst_w as f32).trunc() as i32;
    let y0 = (center_v * dst_h as f32).trunc() as i32;

    let mut changed = false;
    for sy in 0..stamp_h {
        let dy = y0 + sy as i32;
        if dy < 0 || dy >= dst_h as i32 {
            continue;
        }
        for sx in 0..stamp_w {
            let dx = x0 + sx as i32;
            if dx < 0 || dx >= dst_w as i32 {
                continue;
            }
            let di = (dy as usize * dst_w + dx as usize) * 4;
            let dst_a = dst[di + 3];
            // DLL 0x1017d5c1: `cmp dx, 0x80; jg skip` protects chrome/glass (alpha > 128).
            if dst_a > 128 {
                continue;
            }
            let si = (sy * stamp_w + sx) * 4;
            let nr = (stamp[si] as i32 + dst[di] as i32 - 128).clamp(0, 255) as u8;
            let ng = (stamp[si + 1] as i32 + dst[di + 1] as i32 - 128).clamp(0, 255) as u8;
            let nb = (stamp[si + 2] as i32 + dst[di + 2] as i32 - 128).clamp(0, 255) as u8;
            let na = ((stamp[si + 3] as u16 * dst_a as u16) >> 8) as u8;
            if dst[di] != nr || dst[di + 1] != ng || dst[di + 2] != nb || dst[di + 3] != na {
                dst[di] = nr;
                dst[di + 1] = ng;
                dst[di + 2] = nb;
                dst[di + 3] = na;
                changed = true;
            }
        }
    }
    changed
}

/// Builds an opaque GPU `Image` from a mutable vehicle paint RGBA buffer (setting GPU alpha to 255
/// while keeping the caller's shine-mask alpha intact in CPU memory for subsequent dent stamps).
pub fn build_opaque_paint_image_from_rgba(
    w: u32,
    h: u32,
    rgba_with_shine_alpha: &[u8],
    anisotropic: bool,
) -> Image {
    let mut gpu = rgba_with_shine_alpha.to_vec();
    for px in gpu.chunks_exact_mut(4) {
        px[3] = 255;
    }
    build_mipmapped_rgba8_image(
        w,
        h,
        gpu,
        TextureFormat::Rgba8UnormSrgb,
        TextureEdges::REPEAT.sampler(anisotropic),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    fn glass_and_glows_are_see_through_but_fences_are_not() {
        let sheet = |holes: usize, half: usize, solid: usize| {
            let alphas = [(holes, 0u8), (half, 120), (solid, 255)];
            let texels = alphas.iter().flat_map(|&(n, a)| vec![[9, 9, 9, a]; n]);
            is_see_through(&texels.flatten().collect::<Vec<u8>>())
        };
        assert!(sheet(0, 100, 0), "water");
        assert!(sheet(0, 45, 55), "a shop window with letters");
        assert!(sheet(20, 77, 3), "a spinning rotor");
        assert!(!sheet(26, 66, 8), "a chain-link fence");
        assert!(!sheet(44, 29, 27), "a pine");
        assert!(!sheet(0, 5, 95), "a plain wall");
    }

    #[test]
    fn metallic_roughness_map_separates_chrome_paint_and_matte_rubber() {
        // 3x1: dark rubber, bright blue paint, bright silver chrome
        let src = [
            18, 18, 18, 255, // matte dark rubber
            25, 95, 220, 255, // blue glossy paint
            225, 228, 232, 255, // bright chrome
        ];
        let mr = synthesize_metallic_roughness_map(3, 1, &src, true);
        let (r_rubber, m_rubber) = (mr[1], mr[2]);
        let (r_paint, m_paint) = (mr[5], mr[6]);
        let (r_chrome, m_chrome) = (mr[9], mr[10]);
        assert!(
            r_rubber > r_paint && r_paint >= r_chrome,
            "expected roughness rubber({r_rubber}) > paint({r_paint}) >= chrome({r_chrome})"
        );
        assert!(
            m_chrome > m_paint && m_paint > m_rubber,
            "expected metallic chrome({m_chrome}) > paint({m_paint}) > rubber({m_rubber})"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn vehicle_shine_mask_maps_alpha_to_roughness_and_metallic() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut cache = TextureCache::new();
        let mut images = Assets::<Image>::default();
        let mr_h = cache
            .load_metallic_roughness_map(
                "colightn.tga",
                TextureRole::VehiclePaint,
                true,
                &vfs,
                &mut images,
            )
            .expect(
                "colightn.tga alpha shine mask must produce a metallic-roughness map in Classic mode",
            );
        assert!(cache.paint_shine_masks.contains_key("colightn.tga"));
        let mr_img = images.get(&mr_h).unwrap();
        let data = mr_img.data.as_ref().unwrap();
        let mut min_r = 255u8;
        let mut max_r = 0u8;
        for px in data
            .chunks_exact(4)
            .take((mr_img.width() * mr_img.height()) as usize)
        {
            min_r = min_r.min(px[1]);
            max_r = max_r.max(px[1]);
        }
        assert!(
            max_r.saturating_sub(min_r) >= 120,
            "colightn.tga shine mask should strongly separate matte trim from glossy paint: min_r={min_r} max_r={max_r}"
        );
    }

    #[test]
    fn mip_chain_packs_odd_rectangles_and_filters_in_linear_light() {
        for (w, h, levels, pixels) in [
            (1, 1, 1, 1),
            (8, 4, 4, 32 + 8 + 2 + 1),
            (5, 3, 3, 15 + 2 + 1),
            (1, 7, 3, 7 + 3 + 1),
        ] {
            let image = build_mipmapped_rgba8_image(
                w,
                h,
                vec![255; (w * h * 4) as usize],
                TextureFormat::Rgba8UnormSrgb,
                ImageSampler::Default,
            );
            assert_eq!(image.texture_descriptor.mip_level_count, levels);
            assert_eq!(image.data.unwrap(), vec![255; pixels * 4]);
        }
        let data = build_mipmapped_rgba8_image(
            2,
            1,
            vec![0, 0, 0, 255, 255, 255, 255, 255],
            TextureFormat::Rgba8UnormSrgb,
            ImageSampler::Default,
        )
        .data
        .unwrap();
        assert_eq!(&data[8..], &[188, 188, 188, 255]);

        let data = build_mipmapped_rgba8_image(
            3,
            1,
            vec![255, 0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 255],
            TextureFormat::Rgba8UnormSrgb,
            ImageSampler::Default,
        )
        .data
        .unwrap();
        assert_eq!(
            &data[12..],
            &[0, 255, 0, 85],
            "transparent red must not tint the green edge"
        );
    }

    #[test]
    fn normal_mips_renormalize_and_keep_positive_z() {
        let rgba = [255, 128, 128, 255, 0, 127, 128, 255].repeat(8);
        let image = build_mipmapped_rgba8_image(
            4,
            4,
            rgba,
            TextureFormat::Rgba8Unorm,
            ImageSampler::Default,
        );
        let data = image.data.unwrap();
        assert_eq!(image.texture_descriptor.mip_level_count, 3);
        assert_eq!(data.len(), (16 + 4 + 1) * 4);
        for &[r, g, b, a] in data[64..].as_chunks::<4>().0 {
            assert!(r.abs_diff(128) <= 1 && g.abs_diff(128) <= 1 && b >= 254 && a == 255);
        }
    }

    #[test]
    fn upscale_limits_bound_dimensions_and_browser_allocations() {
        assert_eq!(upscale_factor(128, 128, true, usize::MAX), 4);
        assert_eq!(upscale_factor(128, 256, true, usize::MAX), 2);
        assert_eq!(upscale_factor(512, 64, true, usize::MAX), 1);
        assert_eq!(upscale_factor(64, 64, false, usize::MAX), 2);
        assert_eq!(upscale_factor(128, 128, true, 3 * 128 * 128), 2);
        assert_eq!(upscale_factor(128, 128, true, 3 * 128 * 128 - 1), 1);
    }

    #[test]
    fn terrain_detail_is_periodic_deterministic_and_alpha_safe() {
        let edges = TextureEdges::REPEAT;
        let src = [100, 120, 140, 255].repeat(64 * 64);
        let (w, h, rgba) = upscale_world(64, 64, &src, edges, TextureRole::Terrain, true, false);
        assert_eq!((w, h), (256, 256));
        assert_eq!(
            rgba,
            upscale_world(64, 64, &src, edges, TextureRole::Terrain, true, false).2
        );
        assert!(
            rgba.as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] == 255 && p[0].abs_diff(100) <= 6)
        );
        assert!(rgba.as_chunks::<4>().0.iter().any(|p| p[0] != 100));
        for i in 0..256 {
            assert_eq!(grain(i, 0, 256, 128, 92), grain(i + 256, 128, 256, 128, 92));
        }
        let src = [0, 120, 0, 255, 255, 0, 0, 0];
        let (_, _, rgba) = upscale_world(2, 1, &src, edges, TextureRole::Prop, true, false);
        for (i, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
            // The cut keeps its place, at the alpha of 0.45 the materials use.
            assert_eq!(p[3] > 115, i % 8 < 4);
            if p[3] == 255 {
                assert_eq!(p[0], 0);
            }
        }
    }

    #[test]
    fn speckled_ground_is_enlarged_without_hard_squares() {
        let mut src = [20, 20, 20, 255].repeat(8);
        src[12..15].fill(240);
        let step = |soft| {
            let (_, _, out) = upscale_world(
                8,
                1,
                &src,
                TextureEdges::REPEAT,
                TextureRole::Prop,
                true,
                soft,
            );
            let row = &out.as_chunks::<4>().0[..32];
            row.windows(2)
                .map(|p| p[0][0].abs_diff(p[1][0]))
                .max()
                .unwrap()
        };
        assert!(step(false) > 180);
        assert!(step(true) < 90, "{}", step(true));
    }

    #[test]
    fn transition_tiles_clamp_while_roads_repeat_along_v() {
        let transition = TextureEdges::for_texture("tkyddy00.bmp", TextureRole::Terrain, true);
        assert!(!transition.repeat_u && !transition.repeat_v);
        let road = TextureEdges::for_texture("ra42_a42.bmp", TextureRole::Road, true);
        assert!(!road.repeat_u && road.repeat_v);
        let classic = TextureEdges::for_texture("tkyddy00.bmp", TextureRole::Terrain, false);
        assert!(classic.repeat_u && classic.repeat_v);
        let ground = TextureEdges::for_texture("tky_ky00.bmp", TextureRole::Terrain, true);
        let mut src = [100, 100, 100, 255].repeat(8);
        src[28..31].fill(140);
        let wrapped = world_pass(8, 1, &src, ground, 0, false);
        let clamped = world_pass(8, 1, &src, transition, 0, false);
        assert!(wrapped[0] > clamped[0]);
        assert_eq!(clamped[0], 100);
        assert_eq!(surface_normals(8, 1, &src, 2.6, transition, false)[0], 127);
        assert!(generate_sobel_normal_map(8, 1, &src, 2.6)[0] > 127);
    }

    #[test]
    fn multiscale_normals_respond_two_texels_away_and_stay_unit_length() {
        let mut src = [0, 0, 0, 255].repeat(7 * 5);
        src[(2 * 7 + 5) * 4..(2 * 7 + 5) * 4 + 3].fill(255);
        let normals = generate_sobel_normal_map(7, 5, &src, 2.6);
        assert!(normals[(2 * 7 + 3) * 4] < 120);
        for &[r, g, b, a] in normals.as_chunks::<4>().0 {
            let n = Vec3::new(r as f32, g as f32, b as f32) / 127.5 - Vec3::ONE;
            assert!((n.length() - 1.0).abs() < 0.015 && n.z > 0.0 && a == 255);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_tile_classic_and_enhanced_uploads() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut images = Assets::<Image>::default();
        let name = "tkyddy00.bmp";
        let role = TextureRole::Terrain;
        let mut classic = TextureCache::new();
        let (base, _) = classic.load(name, role, &vfs, &mut images).unwrap();
        let raw = decode_texture_by_ext(name, &vfs.read_bytes(name).unwrap()).unwrap();
        let img = images.get(&base).unwrap();
        // Retail NR3: Classic 1999 generates full mipmap chain + trilinear filtering matching i82.cfg.
        assert_eq!(img.texture_descriptor.mip_level_count, 8);
        assert_eq!(
            img.data.as_deref().map(|d| &d[..raw.rgba8.len()]),
            Some(raw.rgba8.as_slice())
        );
        assert!(
            classic
                .load_normal_map(name, role, 2.6, &vfs, &mut images)
                .is_none()
        );
        for (upscale, aniso, lighting) in [
            (false, true, false),
            (false, false, true),
            (true, false, false),
            (true, true, true),
        ] {
            let mut cache = TextureCache::from_config(&I82RenderConfig {
                texture_upscale_2x: upscale,
                anisotropic_filtering: aniso,
                enhanced_lighting: lighting,
                ..default()
            });
            let (diffuse, _) = cache.load(name, role, &vfs, &mut images).unwrap();
            let normal = cache.load_normal_map(name, role, 2.6, &vfs, &mut images);
            assert_eq!(normal.is_some(), lighting);
            for handle in [Some(diffuse), normal].into_iter().flatten() {
                let img = images.get(&handle).unwrap();
                assert_eq!(img.width(), if upscale { 512 } else { 128 });
                assert_eq!(
                    img.texture_descriptor.mip_level_count,
                    if upscale { 10 } else { 8 }
                );
                let ImageSampler::Descriptor(sampler) = &img.sampler else {
                    panic!("missing sampler")
                };
                assert_eq!(sampler.anisotropy_clamp, if aniso { 16 } else { 1 });
                assert_eq!(sampler.address_mode_u, ImageAddressMode::ClampToEdge);
            }
        }
    }

    #[test]
    fn sobel_normal_map_encodes_flat_neutral_and_edge_tilt() {
        let flat = vec![120u8; 4 * 4 * 4];
        let nm_flat = generate_sobel_normal_map(4, 4, &flat, 2.0);
        assert_eq!(nm_flat.len(), 4 * 4 * 4);
        assert_eq!(&nm_flat[0..4], &[127, 127, 255, 255]);

        let mut step = vec![255u8; 4 * 4 * 4];
        for y in 0..4usize {
            for x in 0..4usize {
                let v = if x < 2 { 20u8 } else { 230u8 };
                let i = (y * 4 + x) * 4;
                step[i..i + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let nm_step = generate_sobel_normal_map(4, 4, &step, 2.0);
        // At x=1 (dark->bright edge to the right), gx > 0 -> nx < 0 -> R < 127
        let edge_r = nm_step[5 * 4];
        assert!(
            edge_r < 90,
            "expected strong negative-X tilt at luminance step, got {edge_r}"
        );
    }

    #[test]
    fn upscale_2x_edge_preserving_doubles_dimensions_and_preserves_alpha() {
        let mut src = vec![0u8; 4 * 4 * 4];
        for y in 0..4usize {
            for x in 0..4usize {
                let i = (y * 4 + x) * 4;
                if x < 2 {
                    src[i..i + 4].copy_from_slice(&[20, 120, 240, 255]);
                } else {
                    src[i..i + 4].copy_from_slice(&[240, 220, 40, 0]);
                }
            }
        }
        let (uw, uh, up) = upscale_rgba_2x_edge_preserving(4, 4, &src);
        assert_eq!((uw, uh), (8, 8));
        assert_eq!(up.len(), 8 * 8 * 4);
        assert_eq!(up[3], 255, "opaque half must remain opaque");
        assert_eq!(
            up[(7 * 4) + 3],
            0,
            "transparent half must remain transparent"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn loads_vehicle_paint_opaque_and_prop_alpha() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut images = Assets::<Image>::default();
        let mut cache = TextureCache::new();

        let (paint_h, paint_alpha) = cache
            .load("colightn.tga", TextureRole::VehiclePaint, &vfs, &mut images)
            .expect("colightn.tga should load");
        assert!(!paint_alpha, "vehicle paint diffuse must be opaque");
        let paint_img = images.get(&paint_h).unwrap();
        assert!(
            paint_img
                .data
                .as_ref()
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[3] == 255)
        );

        let (_fence_h, fence_alpha) = cache
            .load("atclfnc1.tga", TextureRole::Prop, &vfs, &mut images)
            .expect("atclfnc1.tga should load");
        assert!(fence_alpha, "chain-link fence must preserve TGA alpha");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave142_stamp_paint_damage_matches_dll_0x1017d520() {
        // 4x4 destination paint: left half painted steel (alpha=64), right half chrome (alpha=200).
        let mut dst = vec![0u8; 4 * 4 * 4];
        for y in 0..4 {
            for x in 0..4 {
                let i = (y * 4 + x) * 4;
                dst[i..i + 4].copy_from_slice(&[100, 120, 160, if x < 2 { 64 } else { 200 }]);
            }
        }
        // 2x2 stamp: top row mid-grey identity (128,128,128,255), bottom row dark dent (40,40,40,96).
        let stamp = vec![
            128, 128, 128, 255, 128, 128, 128, 255, //
            40, 40, 40, 96, 40, 40, 40, 96,
        ];
        // Stamp with upper-left at (1, 1): covers x in 1..3, y in 1..3.
        let changed = stamp_paint_damage_rgba(&mut dst, 4, 4, &stamp, 2, 2, 0.25, 0.25);
        assert!(changed);
        // Pixel (1,2) is painted steel under bottom-left dent: (40 + 100 - 128) = 12, a = (96*64)>>8 = 24
        let p_steel = (2 * 4 + 1) * 4;
        assert_eq!(&dst[p_steel..p_steel + 4], &[12, 32, 72, 24]);
        // Pixel (2,2) is chrome (dst_a=200 > 128): must remain completely untouched!
        let p_chrome = (2 * 4 + 2) * 4;
        assert_eq!(&dst[p_chrome..p_chrome + 4], &[100, 120, 160, 200]);

        // Also test against real retail paintdmg.tga + colight2.tga when game data is present.
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let (sw, sh, dmg) = decode_raw_rgba_for_paint("paintdmg.tga", &vfs).expect("paintdmg.tga");
        let (pw, ph, mut paint) =
            decode_raw_rgba_for_paint("colight2.tga", &vfs).expect("colight2.tga");
        assert_eq!((sw, sh), (32, 32));
        let orig = paint.clone();
        assert!(stamp_paint_damage_rgba(
            &mut paint,
            pw as usize,
            ph as usize,
            &dmg,
            sw as usize,
            sh as usize,
            0.5,
            0.5
        ));
        assert_ne!(paint, orig);
    }
}
