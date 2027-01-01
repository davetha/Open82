//! Ground at a natural scale. Retail stretches 128 texels over 16 m, so the original colors are
//! drawn again at a few meters per repeat and carry relief generated here at map load.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_path};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::material::OpaqueRendererMethod;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use i82_formats::ascii::WorldData;
use i82_formats::image_fmt::decode_texture_by_ext;
use i82_vfs::VfsProvider;

use super::{hash3, par_rows, smoothstep};
use crate::realism::SurfaceClass;
use crate::rt_bake::linear_rgb;

/// Generated relief for one kind of ground.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Relief {
    Gravel,
    Sand,
    Rock,
    Turf,
    Snow,
    Paving,
}

impl Relief {
    /// Meters covered by one repeat.
    fn span(self) -> f32 {
        match self {
            Self::Gravel | Self::Sand => 3.2,
            Self::Rock => 5.5,
            Self::Turf => 2.0,
            Self::Snow => 4.5,
            Self::Paving => 1.6,
        }
    }

    fn roughness(self) -> f32 {
        match self {
            Self::Rock => 0.84,
            Self::Snow => 0.62,
            Self::Turf => 0.88,
            _ => 0.93,
        }
    }
}

/// What a retail ground texture shows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Ground {
    /// Dirt, sand, rock, grass or snow without anything painted on it.
    Natural(Relief),
    /// Lanes, slabs or other artwork that must stay where it was painted.
    Painted(Relief),
}

/// `terr_sq.def` codes of a transition tile such as `tdycky00`, or the same code twice.
pub(super) fn tile_codes(name: &str) -> Option<([u8; 2], Option<[u8; 2]>)> {
    let file = name.rsplit(['/', '\\']).next()?;
    let b = file.split('.').next()?.to_ascii_lowercase().into_bytes();
    if b.len() != 8 || b[0] != b't' || &b[6..] != b"00" {
        return None;
    }
    let (from, to) = ([b[1], b[2]], [b[4], b[5]]);
    match b[3] {
        b'_' if from == to => Some((from, None)),
        b'c' | b'd' => Some((from, Some(to))),
        _ => None,
    }
}

fn pure_name(code: [u8; 2]) -> String {
    let [a, b] = code.map(char::from);
    format!("t{a}{b}_{a}{b}00.bmp")
}

/// `mean` is the average linear color of the texture.
pub(super) fn relief_for(class: SurfaceClass, mean: Vec3) -> Relief {
    match class {
        SurfaceClass::Snow | SurfaceClass::Ice => Relief::Snow,
        SurfaceClass::Asphalt
        | SurfaceClass::Concrete
        | SurfaceClass::Polished
        | SurfaceClass::Metal => Relief::Paving,
        // Retail files olive and brown ground under the same codes, so the color decides.
        _ if mean.y > mean.x * 1.04 => Relief::Turf,
        SurfaceClass::Sand => Relief::Sand,
        _ => Relief::Gravel,
    }
}

/// Retail art prepared for drawing at a new scale.
struct Art {
    w: usize,
    h: usize,
    texels: Vec<Vec3>,
    mean: Vec3,
}

impl Art {
    fn read(name: &str, vfs: &dyn VfsProvider) -> Option<Self> {
        let image = decode_texture_by_ext(name, &vfs.read_bytes(name).ok()?).ok()?;
        let texels: Vec<Vec3> = image
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[r, g, b, _]| linear_rgb([r, g, b]))
            .collect();
        let (w, h) = (image.width as usize, image.height as usize);
        if texels.is_empty() || texels.len() != w * h {
            return None;
        }
        let mean = texels.iter().sum::<Vec3>() / texels.len() as f32;
        Some(Self { w, h, texels, mean })
    }

    fn at(&self, u: f32, v: f32) -> Vec3 {
        let (x, y) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        // A cubic blend keeps magnified texels from showing as diamonds.
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let get = |i: isize, j: isize| {
            self.texels[(y as isize + j).rem_euclid(self.h as isize) as usize * self.w
                + (x as isize + i).rem_euclid(self.w as isize) as usize]
        };
        let row = |j| get(0, j).lerp(get(1, j), ease(fx));
        row(0).lerp(row(1), ease(fy))
    }

    /// Repeats without a seam, and without the broad shading that would give the repeat away.
    fn seamless(&self) -> Vec<Vec3> {
        const N: usize = ART;
        let mut out = vec![Vec3::ZERO; N * N];
        for (i, texel) in out.iter_mut().enumerate() {
            let (u, v) = (
                (i % N) as f32 / N as f32 + 0.5 / N as f32,
                (i / N) as f32 / N as f32 + 0.5 / N as f32,
            );
            // The border is covered by the middle of a shifted copy.
            let rim = u.min(1.0 - u).min(v).min(1.0 - v);
            let keep = smoothstep(0.02, 0.16, rim);
            let own = self.at(u, v);
            let other = self.at((u + 0.5).fract(), (v + 0.5).fract());
            // Blending two samples loses contrast, which this restores.
            let sharpen = 1.0 / (keep * keep + (1.0 - keep) * (1.0 - keep)).sqrt();
            *texel = self.mean + (other.lerp(own, keep) - self.mean) * sharpen;
        }
        let broad = blur(&out, N, N / 7);
        for (texel, broad) in out.iter_mut().zip(broad) {
            let flat = *texel * (self.mean / broad.max(Vec3::splat(1e-3)));
            *texel = texel.lerp(flat, 0.7).max(Vec3::ZERO);
        }
        out
    }
}

fn blur(src: &[Vec3], n: usize, r: usize) -> Vec<Vec3> {
    let pass = |src: &[Vec3], across: bool| {
        let at = |a: usize, b: usize| {
            if across {
                src[a * n + b]
            } else {
                src[b * n + a]
            }
        };
        let mut out = vec![Vec3::ZERO; n * n];
        for a in 0..n {
            let mut sum = (0..2 * r + 1).map(|k| at(a, (k + n - r) % n)).sum::<Vec3>();
            for b in 0..n {
                out[if across { a * n + b } else { b * n + a }] = sum / (2 * r + 1) as f32;
                sum += at(a, (b + r + 1) % n) - at(a, (b + n - r) % n);
            }
        }
        out
    };
    pass(&pass(src, true), false)
}

const ART: usize = 256;
const RELIEF: usize = 512;

/// Smooth noise that repeats after `cells` cells.
fn noise(p: Vec2, cells: i32, seed: u32) -> f32 {
    let q = p * cells as f32;
    let cell = q.floor();
    let f = q - cell;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let corner = |x: i32, y: i32| {
        let c = cell.as_ivec2() + IVec2::new(x, y);
        let h = hash3(c.rem_euclid(IVec2::splat(cells)).extend(9), seed).xy() * 2.0 - 1.0;
        h.dot(f - Vec2::new(x as f32, y as f32))
    };
    let a = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * u.x;
    let b = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * u.x;
    (a + (b - a) * u.y) * 1.4
}

fn fbm(p: Vec2, cells: i32, octaves: i32, gain: f32, seed: u32) -> f32 {
    (0..octaves)
        .map(|o| noise(p, cells << o, seed + o as u32) * gain.powi(o))
        .sum()
}

/// Half-buried stones, one per cell at most: `(height in cells, tint 0 to 1)`.
fn stones(p: Vec2, cells: i32, fill: f32, seed: u32) -> (f32, f32) {
    let q = p * cells as f32;
    let cell = q.floor().as_ivec2();
    let mut best = (0.0_f32, 0.5);
    for y in -1..=1 {
        for x in -1..=1 {
            let c = cell + IVec2::new(x, y);
            let wrapped = c.rem_euclid(IVec2::splat(cells));
            let h = hash3(wrapped.extend(1), seed);
            if h.z > fill {
                continue;
            }
            let k = hash3(wrapped.extend(2), seed);
            let d = q - (c.as_vec2() + h.xy());
            let (s, co) = (k.x * TAU).sin_cos();
            let d = Vec2::new(d.x * co + d.y * s, (d.y * co - d.x * s) * (1.0 + 0.7 * k.y));
            // Uneven outlines: no two lobes the same.
            let a = d.y.atan2(d.x);
            let lobes = 1.0
                + 0.13 * (a * 2.0 + k.z * 9.0).sin()
                + 0.09 * (a * 3.0 + k.y * 7.0).sin()
                + 0.05 * (a * 5.0 + k.x * 5.0).sin();
            let r = (0.16 + 0.36 * k.z * k.z) * lobes;
            let t = 1.0 - (d.length() / r).powi(2);
            if t > 0.0 {
                // Flattened tops with steep sides read as stone rather than as a ball.
                let height = r * (t * 2.2).min(1.0).sqrt() * (0.55 + 0.45 * t);
                if height > best.0 {
                    best = (height, k.y);
                }
            }
        }
    }
    best
}

/// `(height in meters, brightness)` of a relief at a point of its tile.
fn relief_at(kind: Relief, p: Vec2) -> (f32, f32) {
    let span = kind.span();
    let stone = |cells: i32, fill: f32, seed: u32| {
        let (h, tint) = stones(p, cells, fill, seed);
        (h * span / cells as f32, tint)
    };
    match kind {
        Relief::Gravel | Relief::Sand => {
            let sand = kind == Relief::Sand;
            let soil = fbm(p, 5, 6, 0.52, 100) * if sand { 0.018 } else { 0.026 };
            let mut h = soil;
            let mut tone = 1.0 + fbm(p, 9, 4, 0.6, 120) * 0.22;
            let sizes: &[(i32, f32, f32)] = if sand {
                &[(13, 0.07, 0.55), (34, 0.14, 0.7), (90, 0.32, 0.8)]
            } else {
                &[
                    (11, 0.15, 0.6),
                    (26, 0.36, 0.7),
                    (62, 0.55, 0.8),
                    (130, 0.7, 0.8),
                ]
            };
            for (i, &(cells, fill, proud)) in sizes.iter().enumerate() {
                let (s, tint) = stone(cells, fill, 140 + i as u32);
                let top = soil * 0.6 + s * proud;
                if s > 0.0 && top > h {
                    h = top;
                    tone = 0.80 + 0.50 * tint;
                }
            }
            h += fbm(p, 120, 2, 0.5, 160) * 0.0016;
            (h, tone)
        }
        Relief::Rock => {
            let warp = Vec2::new(fbm(p, 4, 3, 0.5, 200), fbm(p, 4, 3, 0.5, 210)) * 0.06;
            let q = p + warp;
            let ridge = (0..6)
                .map(|o| (0.5 - noise(q, 4 << o, 220 + o).abs()) * 0.52_f32.powi(o as i32))
                .sum::<f32>();
            // Ledges: the height sticks at a few levels.
            let level = ridge * 5.0;
            let ledge = (level.floor() + smoothstep(0.35, 0.95, level.fract())) / 5.0;
            let crack = smoothstep(0.045, 0.0, noise(q, 7, 240).abs()) * 0.6
                + smoothstep(0.03, 0.0, noise(q, 15, 241).abs()) * 0.3;
            let h = (ridge * 0.45 + ledge * 0.55) * 0.20 - crack * 0.045;
            (h, 0.92 + fbm(p, 8, 5, 0.6, 250) * 0.30 - crack * 0.45)
        }
        Relief::Snow => {
            let drift = fbm(p, 3, 5, 0.42, 300) * 0.075;
            (
                drift + fbm(p, 60, 2, 0.5, 310) * 0.0022,
                1.0 + fbm(p, 4, 3, 0.5, 320) * 0.05,
            )
        }
        Relief::Paving => {
            let (s, tint) = stone(105, 0.85, 400);
            let grain = fbm(p, 150, 2, 0.6, 410) * 0.0007;
            let worn = fbm(p, 6, 4, 0.55, 420);
            (
                (s * 0.22).min(0.0016) + grain,
                1.0 + (tint - 0.5) * if s > 0.0 { 0.42 } else { 0.0 } + worn * 0.12
                    - if s > 0.0 { 0.0 } else { 0.14 },
            )
        }
        // Drawn as strokes instead, see `turf`.
        Relief::Turf => (0.0, 1.0),
    }
}

/// Matted grass: thousands of short overlapping blades.
fn turf() -> Vec<(f32, f32)> {
    let n = RELIEF as f32;
    let span = Relief::Turf.span();
    let mut out: Vec<(f32, f32)> = (0..RELIEF * RELIEF)
        .map(|i| {
            let p = Vec2::new((i % RELIEF) as f32, (i / RELIEF) as f32) / n;
            (
                fbm(p, 5, 4, 0.5, 500) * 0.012,
                0.62 + fbm(p, 7, 4, 0.6, 510) * 0.20,
            )
        })
        .collect();
    for i in 0..26_000 {
        let h = hash3(IVec3::new(i, 0, 0), 520);
        let k = hash3(IVec3::new(i, 1, 0), 520);
        let root = h.xy() * n;
        let length = (0.035 + 0.06 * k.x) / span * n;
        let angle = h.z * TAU;
        let bend = (k.y - 0.5) * 1.6;
        let tint = 0.78 + 0.55 * k.z;
        let steps = (length * 1.6) as usize;
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let (sin, cos) = (angle + bend * t).sin_cos();
            let at = root + Vec2::new(cos, sin) * length * t;
            let height = 0.006 + 0.026 * (t * 1.9).min(1.0) * (1.0 - 0.4 * t) + 0.008 * k.x;
            let wide = if t < 0.7 { 2 } else { 1 };
            for w in 0..wide {
                let q = at + Vec2::new(-sin, cos) * w as f32;
                let cell = q.floor().as_ivec2().rem_euclid(IVec2::splat(RELIEF as i32));
                let texel = &mut out[cell.y as usize * RELIEF + cell.x as usize];
                if height > texel.0 {
                    *texel = (height, tint * (0.72 + 0.4 * t));
                }
            }
        }
    }
    out
}

/// Slopes in red and green (0.5 is level, the range is 2), height in blue, brightness in alpha.
fn relief_texels(kind: Relief) -> Vec<Vec4> {
    let field = if kind == Relief::Turf {
        turf()
    } else {
        let mut field = vec![(0.0, 0.0); RELIEF * RELIEF];
        par_rows(&mut field, RELIEF, |y, row| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = relief_at(
                    kind,
                    Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / RELIEF as f32,
                );
            }
        });
        field
    };
    let count = field.len() as f32;
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for (h, _) in &field {
        low = low.min(*h);
        high = high.max(*h);
    }
    let bright = field.iter().map(|f| f.1).sum::<f32>() / count;
    let step = kind.span() / RELIEF as f32;
    let at = |x: usize, y: usize| field[(y % RELIEF) * RELIEF + x % RELIEF].0;
    (0..field.len())
        .map(|i| {
            let (x, y) = (i % RELIEF, i / RELIEF);
            let dx = (at(x + 1, y) - at(x + RELIEF - 1, y)) / (2.0 * step);
            let dy = (at(x, y + 1) - at(x, y + RELIEF - 1)) / (2.0 * step);
            Vec4::new(
                0.5 + dx.clamp(-1.9, 1.9) * 0.25,
                0.5 + dy.clamp(-1.9, 1.9) * 0.25,
                (field[i].0 - low) / (high - low).max(1e-6),
                0.5 * field[i].1 / bright,
            )
        })
        .collect()
}

/// A repeating texture with every mip averaged channel by channel.
fn mipped(mut texels: Vec<Vec4>, n: usize, srgb: bool) -> Image {
    let levels = n.ilog2() + 1;
    let mut data = Vec::with_capacity(n * n * 16 / 3 + 16);
    let mut size = n;
    for _ in 0..levels {
        for t in &texels {
            let t = if srgb {
                let c = LinearRgba::rgb(t.x, t.y, t.z);
                Srgba::from(c).to_vec4()
            } else {
                *t
            };
            data.extend(
                t.to_array()
                    .map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8),
            );
        }
        let half = (size / 2).max(1);
        if size > 1 {
            texels = (0..half * half)
                .map(|i| {
                    let (x, y) = (i % half * 2, i / half * 2);
                    (texels[y * size + x]
                        + texels[y * size + x + 1]
                        + texels[(y + 1) * size + x]
                        + texels[(y + 1) * size + x + 1])
                        * 0.25
                })
                .collect();
        }
        size = half;
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: n as u32,
            height: n as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        },
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

/// How much of the second ground each texel of a transition tile shows.
fn transition_mask(tile: &Art, a: Vec3, b: Vec3) -> Image {
    let axis = b - a;
    let len = axis.length_squared().max(1e-5);
    let (w, h) = (tile.w as isize, tile.h as isize);
    let share = |x: isize, y: isize| {
        let c = tile.texels[(y.clamp(0, h - 1) * w + x.clamp(0, w - 1)) as usize];
        ((c - a).dot(axis) / len).clamp(-0.5, 1.5)
    };
    let r = (w / 24).max(1);
    let data = (0..w * h)
        .map(|i| {
            let mut sum = 0.0;
            for dy in -r..=r {
                for dx in -r..=r {
                    sum += share(i % w + dx, i / w + dy);
                }
            }
            let mean = sum / ((2 * r + 1) * (2 * r + 1)) as f32;
            (smoothstep(0.12, 0.88, mean) * 255.0 + 0.5) as u8
        })
        .collect();
    Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_linear_clamp()
}

trait LinearClamp {
    fn with_linear_clamp(self) -> Self;
}

impl LinearClamp for Image {
    fn with_linear_clamp(mut self) -> Self {
        self.sampler = ImageSampler::linear();
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct GroundParams {
    span: Vec4,
    look: Vec4,
    tint: Vec4,
    finish: Vec4,
    /// Where the ground dissolves: meters to its end, and how long it takes. 0 = nowhere.
    edge: Vec4,
}

impl GroundSkin {
    pub(crate) fn set_edge(&mut self, edge: Vec4) {
        self.params.edge = edge;
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GroundSkin {
    #[uniform(100)]
    params: GroundParams,
    #[texture(101)]
    #[sampler(102)]
    color_a: Handle<Image>,
    #[texture(103)]
    color_b: Handle<Image>,
    #[texture(104)]
    #[sampler(105)]
    mask: Handle<Image>,
    #[texture(106)]
    detail_a: Handle<Image>,
    #[texture(107)]
    detail_b: Handle<Image>,
    #[texture(108)]
    detail_rock: Handle<Image>,
}

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundSkin>;

impl MaterialExtension for GroundSkin {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("ground.wesl")).with_source("embedded"),
        )
    }

    fn deferred_fragment_shader() -> ShaderRef {
        Self::fragment_shader()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("ground_prepass.wesl")).with_source("embedded"),
        )
    }
}

/// Meters covered by one repeat of the original art. Retail uses 16.
const ART_SPAN: f32 = 6.5;

/// Builds the skins of one arena and shares their textures.
pub(crate) struct GroundArt {
    wetness: f32,
    /// Lowest roughness of paving. Dry concrete must not mirror a low sun.
    smoothest: f32,
    colors: HashMap<String, Option<(Handle<Image>, Vec3)>>,
    details: HashMap<Relief, Handle<Image>>,
    blank: Option<Handle<Image>>,
}

/// Tags terrain and roads until [`swap_ground`] gives them a [`GroundMaterial`].
#[derive(Component, Clone)]
pub(crate) struct PendingGround(GroundSkin);

impl GroundArt {
    /// `None` with a warning when the arena cannot use it.
    pub(crate) fn for_arena(cfg: &crate::I82RenderConfig, world: &WorldData) -> Option<Self> {
        use crate::night::Pavement;
        if !cfg.realism.fine_ground {
            return None;
        }
        let off = |why: &str| warn!("Fine Ground is off: {why}. Using the 1999 ground.");
        if let Some(why) = super::unsupported(cfg) {
            off(why);
            return None;
        }
        let wetness = crate::realism::weather_wetness(world.weather);
        let puddles = wetness > 0.0 || Pavement::for_arena(cfg, world) == Some(Pavement::Wet);
        Some(Self {
            wetness,
            smoothest: if puddles { 0.0 } else { 0.66 },
            colors: HashMap::new(),
            details: HashMap::new(),
            blank: None,
        })
    }

    fn detail(&mut self, kind: Relief, images: &mut Assets<Image>) -> Handle<Image> {
        self.details
            .entry(kind)
            .or_insert_with(|| images.add(mipped(relief_texels(kind), RELIEF, false)))
            .clone()
    }

    fn color(
        &mut self,
        name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<(Handle<Image>, Vec3)> {
        self.colors
            .entry(name.to_ascii_lowercase())
            .or_insert_with(|| {
                let art = Art::read(name, vfs)?;
                // Shading painted into snow turns into grime once it repeats every few meters.
                let snow = SurfaceClass::from_ground(name, false) == SurfaceClass::Snow
                    && art.mean.min_element() > 0.35;
                let keep = if snow { 0.14 } else { 1.0 };
                let texels = art
                    .seamless()
                    .into_iter()
                    .map(|c| (art.mean.lerp(c, keep) * lift(art.mean)).extend(1.0))
                    .collect();
                Some((images.add(mipped(texels, ART, true)), art.mean))
            })
            .clone()
    }

    /// The skin for one retail texture, or `None` when the texture cannot be read.
    /// `road` is the width of a road in meters.
    pub(crate) fn skin(
        &mut self,
        name: &str,
        road: Option<f32>,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<PendingGround> {
        let Some(tile) = Art::read(name, vfs) else {
            warn!("Fine Ground: cannot read {name}. It keeps its 1999 look.");
            return None;
        };
        let kind = classify(name, road.is_some(), tile.mean);
        let blank = self
            .blank
            .get_or_insert_with(|| images.add(mipped(vec![Vec4::ONE], 1, false)))
            .clone();
        let mut skin = GroundSkin {
            params: GroundParams {
                span: Vec4::splat(ART_SPAN),
                look: Vec4::new(0.0, 0.0, self.wetness, 0.0),
                tint: Vec4::new(1.0, 1.0, 1.0, road.unwrap_or(0.0)),
                finish: Vec4::splat(0.9),
                edge: Vec4::ZERO,
            },
            color_a: blank.clone(),
            color_b: blank.clone(),
            mask: blank.clone(),
            detail_a: blank.clone(),
            detail_b: blank.clone(),
            detail_rock: blank,
        };
        let p = &mut skin.params;
        match kind {
            Ground::Painted(relief) => {
                skin.detail_a = self.detail(relief, images);
                p.span.x = relief.span();
                p.finish.x = relief.roughness();
                p.finish.y = self.smoothest;
                p.span.w = lift(tile.mean);
                // Dirt roads crumble into the ground. Asphalt only loses its ruler-straight edge.
                p.finish.w = if relief == Relief::Paving { 0.10 } else { 0.9 };
            }
            Ground::Natural(relief) => {
                let (from, to) = tile_codes(name)?;
                let (color, mean) = self.color(&pure_name(from), vfs, images)?;
                skin.color_a = color;
                skin.detail_a = self.detail(relief, images);
                skin.detail_rock = self.detail(Relief::Rock, images);
                p.span.x = relief.span();
                p.span.z = Relief::Rock.span();
                p.finish.x = relief.roughness();
                p.finish.z = Relief::Rock.roughness();
                p.look.x = 1.0;
                p.look.w = if relief == Relief::Snow { 0.6 } else { 1.0 };
                if let Some(to) = to {
                    let other = pure_name(to);
                    let (color, far_mean) = self.color(&other, vfs, images)?;
                    let relief = relief_for(SurfaceClass::from_ground(&other, false), far_mean);
                    skin.color_b = color;
                    skin.detail_b = self.detail(relief, images);
                    skin.mask = images.add(transition_mask(&tile, mean, far_mean));
                    p.span.y = relief.span();
                    p.finish.y = relief.roughness();
                    p.look.y = 1.0;
                }
            }
        }
        Some(PendingGround(skin))
    }
}

pub(super) fn classify(name: &str, road: bool, mean: Vec3) -> Ground {
    let class = SurfaceClass::from_ground(name, road);
    let relief = relief_for(class, mean);
    if road || relief == Relief::Paving || tile_codes(name).is_none() {
        Ground::Painted(relief)
    } else {
        Ground::Natural(relief)
    }
}

/// The 1999 renderer lit dark art flatly from everywhere. Under a real sun and sky the darkest
/// asphalt and turf turn nearly black, so they are painted a little lighter.
fn lift(mean: Vec3) -> f32 {
    (0.085 / super::lum(mean).max(1e-3)).clamp(1.0, 1.9)
}

/// Average linear color of a retail texture.
pub(super) fn mean_color(name: &str, vfs: &dyn VfsProvider) -> Option<Vec3> {
    Art::read(name, vfs).map(|art| art.mean)
}

pub(super) fn swap_ground(
    mut commands: Commands,
    pending: Query<(
        Entity,
        &PendingGround,
        &MeshMaterial3d<StandardMaterial>,
        Option<&crate::ground_fade::FadingGround>,
    )>,
    standard: Res<Assets<StandardMaterial>>,
    wet: Option<Res<crate::night::WetArena>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
) {
    let deferred = wet.is_some_and(|w| w.0);
    let mut made: HashMap<(AssetId<StandardMaterial>, u32), Handle<GroundMaterial>> =
        HashMap::new();
    for (entity, skin, material, fading) in &pending {
        let edge = fading.and_then(|f| f.solid_edge());
        let Some(base) = standard.get(&material.0) else {
            continue;
        };
        let handle = made
            .entry((material.0.id(), skin.0.params.tint.w.to_bits()))
            .or_insert_with(|| {
                let mut extension = skin.0.clone();
                let tint = base.base_color.to_linear();
                let road = extension.params.tint.w;
                extension.params.edge = edge.unwrap_or(Vec4::ZERO);
                extension.params.tint = Vec4::new(tint.red, tint.green, tint.blue, road);
                grounds.add(ExtendedMaterial {
                    base: StandardMaterial {
                        // The stretched 1999 relief is what made roads look like rippled water.
                        normal_map_texture: None,
                        depth_map: None,
                        alpha_mode: if road > 0.0 {
                            AlphaMode::Mask(0.5)
                        } else if edge.is_some() {
                            // The depth pass has to leave out the same dots.
                            AlphaMode::Mask(0.0)
                        } else {
                            AlphaMode::Opaque
                        },
                        opaque_render_method: if deferred {
                            OpaqueRendererMethod::Deferred
                        } else {
                            OpaqueRendererMethod::Auto
                        },
                        ..base.clone()
                    },
                    extension,
                })
            })
            .clone();
        commands
            .entity(entity)
            .remove::<(PendingGround, MeshMaterial3d<StandardMaterial>)>()
            .insert(MeshMaterial3d(handle));
    }
}

#[cfg(test)]
mod tests {
    use super::super::lum;
    use super::*;

    #[test]
    fn retail_names_split_into_ground_codes() {
        assert_eq!(tile_codes("TKY_KY00.bmp"), Some((*b"ky", None)));
        assert_eq!(tile_codes("tdycky00.bmp"), Some((*b"dy", Some(*b"ky"))));
        for painted in [
            "lvz4lnrd.bmp",
            "tmr_mr01.bmp",
            "t14trenf.bmp",
            "la_tnfl1.bmp",
        ] {
            assert_eq!(tile_codes(painted), None, "{painted}");
        }
        assert!(matches!(
            classify("ra22_a22.bmp", true, Vec3::ONE),
            Ground::Painted(Relief::Paving)
        ));
    }

    #[test]
    fn generated_relief_repeats_without_a_seam_and_stays_in_range() {
        for kind in [
            Relief::Gravel,
            Relief::Sand,
            Relief::Rock,
            Relief::Turf,
            Relief::Snow,
            Relief::Paving,
        ] {
            let texels = relief_texels(kind);
            assert!(texels.iter().all(|t| t.is_finite()), "{kind:?}");
            let mean = texels.iter().sum::<Vec4>() / texels.len() as f32;
            // Level on average, and it neither lightens nor darkens the original colors.
            assert!((mean.x - 0.5).abs() < 0.02 && (mean.y - 0.5).abs() < 0.02);
            assert!((mean.w - 0.5).abs() < 0.02, "{kind:?} {mean}");
            let step = |a: usize, b: usize| {
                (0..RELIEF)
                    .map(|y| (texels[y * RELIEF + a].z - texels[y * RELIEF + b].z).abs())
                    .sum::<f32>()
            };
            let inside = (1..RELIEF).map(|x| step(x - 1, x)).fold(0.0, f32::max);
            assert!(step(RELIEF - 1, 0) <= inside * 1.2, "{kind:?}");
        }
    }

    #[test]
    fn repeated_art_keeps_the_original_color() {
        let art = Art {
            w: 32,
            h: 32,
            texels: (0..1024)
                .map(|i| Vec3::new(0.3, 0.2, 0.1) * (0.7 + 0.6 * ((i * 7919) % 101) as f32 / 100.0))
                .collect(),
            mean: Vec3::new(0.3, 0.2, 0.1),
        };
        let out = art.seamless();
        let mean = out.iter().sum::<Vec3>() / out.len() as f32;
        assert!((lum(mean) / lum(art.mean) - 1.0).abs() < 0.08, "{mean}");
    }
}
