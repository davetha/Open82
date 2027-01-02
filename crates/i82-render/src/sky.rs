use std::f32::consts::{FRAC_PI_2, TAU};

use crate::outdoor::{ArenaSky, Mood, PendingSky};
use crate::realism::AerialHaze;
use crate::rt_bake::linear_rgb;
use crate::texture::unpack_two_strip_horizon;
use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::light::{CascadeShadowConfigBuilder, EnvironmentMapLight};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDataOrder, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
};
use i82_formats::ascii::{MsaLevel, WeatherKind};
use i82_formats::image_fmt::{DecodedImage, decode_texture_by_ext, decode_tga};
use i82_formats::mrm::MrmTerrain;
use i82_vfs::VfsProvider;

use crate::headlight::{
    FLAT_FOG_MARK, RETAIL_FULL_AMBIENT, RETAIL_FULL_SUN, RETAIL_SUN_MARK, SCREEN_GAMMA,
    retail_level,
};
use crate::texture::{TextureCache, TextureRole};
use crate::{I82RenderConfig, RenderResult, SkyFollowCamera};

#[derive(Resource, Debug, Clone)]
pub struct UndergroundLightingConfig {
    pub enabled: bool,
    pub ceiling_y: f32,
    pub floor_y: f32,
    pub surface_ambient_color: Color,
    pub surface_ambient_brightness: f32,
    pub surface_sun_color: Color,
    pub surface_sun_illuminance: f32,
    pub surface_fog_color: Color,
    /// `shadow_balance` as used for the surface light; taken back under a roof.
    pub balance: (f32, f32),
    /// The level was lit for the film curve. A preset picked later waits for the next load.
    pub filmed: bool,
    pub surface_fog_range: (f32, f32),
    pub underground_ambient_color: Color,
    pub underground_ambient_brightness: f32,
    pub underground_sun_color: Color,
    pub underground_sun_illuminance: f32,
    pub underground_fog_color: Color,
    pub underground_fog_range: (f32, f32),
    /// How much of the picture full fog covers, above and below ground.
    pub fog_strength: (f32, f32),
}

impl UndergroundLightingConfig {
    /// Sun and ambient light on the surface with this much roof (0 to 1) over the camera. Thin
    /// walls and roofs let a strong sun through.
    pub fn surface_light(&self, roof: f32) -> (f32, f32) {
        let fade = |gain: f32| 1.0 + (1.0 / gain - 1.0) * roof;
        (
            self.surface_sun_illuminance * fade(self.balance.0),
            self.surface_ambient_brightness * fade(self.balance.1),
        )
    }

    pub fn from_msa(msa: &MsaLevel) -> Self {
        Self::from_msa_with_config(msa, &I82RenderConfig::default())
    }

    pub fn from_msa_with_config(msa: &MsaLevel, cfg: &I82RenderConfig) -> Self {
        let light = &msa.world.lighting;
        let ug_light = &msa.world.underground_lighting;
        let fog = &msa.world.fog;
        let ug_fog = &msa.world.underground_fog;
        let hdr_mode = cfg.enhanced_lighting || cfg.hardware_raytracing;

        let has_altitude_band = fog.altitude > ug_fog.altitude && fog.altitude > 0.0;
        let enabled = msa.world.underground || has_altitude_band;
        let ceiling_y = if has_altitude_band || fog.altitude > -999.0 {
            fog.altitude
        } else {
            ug_fog.altitude
        };
        let floor_y = if has_altitude_band {
            ug_fog.altitude
        } else {
            ceiling_y - 6.0
        };

        // The colour does need the curve, as a picture from 1999 of the red ground at Area 49 shows.
        let light_color = |[r, g, b]: [u8; 3]| Color::srgb_u8(r, g, b);
        let surface_ambient_color = light_color(light.color_rgb);
        // Classic lights like the original: picture * (ambient + diffuse * (N·L)²), both limited
        // to 0..1 (0x10117510).
        let surface_ambient_brightness = if hdr_mode {
            (light.ambient * 1600.0).clamp(220.0, 950.0)
        } else {
            RETAIL_FULL_AMBIENT * retail_level(light.ambient.max(0.04))
        };
        // Strong light of one colour turns everything that colour in the HDR modes: on m12 a blue
        // car came out orange. Mix in some white there.
        let surface_ambient_color = if hdr_mode {
            soften(surface_ambient_color)
        } else {
            surface_ambient_color
        };
        let surface_sun_color = surface_ambient_color;
        let surface_sun_illuminance = if hdr_mode {
            14_000.0 * light.diffuse.clamp(0.15, 1.5)
        } else {
            RETAIL_FULL_SUN * retail_level(light.diffuse)
        };
        let surface_fog_color = surface_fog(msa, cfg);
        let (sf_min, sf_max, _) = crate::effective_fog_range(&msa.world, cfg);
        let surface_fog_range = (sf_min, sf_max);

        let underground_ambient_color = light_color(ug_light.color_rgb);
        // Retail R8: obey Underground_Light_Ambiant / Diffuse (m08 = 0.0/0.0 pitch black tunnels)
        let underground_ambient_brightness = if hdr_mode {
            (ug_light.ambient * 1600.0).clamp(110.0, 500.0)
        } else {
            RETAIL_FULL_AMBIENT * retail_level(ug_light.ambient.max(0.01))
        };
        let underground_sun_color = underground_ambient_color;
        let underground_sun_illuminance = if hdr_mode {
            14_000.0 * ug_light.diffuse.clamp(0.0, 1.5)
        } else {
            RETAIL_FULL_SUN * retail_level(ug_light.diffuse)
        };
        let underground_fog_color = Color::srgb_u8(
            ug_fog.color_rgba[0],
            ug_fog.color_rgba[1],
            ug_fog.color_rgba[2],
        );
        let ug_min = if ug_fog.min > 1.0 { ug_fog.min } else { 75.0 };
        let ug_max = if ug_fog.max > ug_min {
            ug_fog.max
        } else {
            ug_min + 75.0
        };
        let ug_scale = if cfg.authentic_1999_fog { 1.0 } else { 1.6 };
        let underground_fog_range = (ug_min * ug_scale, ug_max * ug_scale);

        Self {
            enabled,
            balance: (1.0, 1.0),
            ceiling_y,
            floor_y,
            surface_ambient_color,
            surface_ambient_brightness,
            surface_sun_color,
            surface_sun_illuminance,
            surface_fog_color,
            filmed: hdr_mode,
            surface_fog_range,
            underground_ambient_color,
            underground_ambient_brightness,
            underground_sun_color,
            underground_sun_illuminance,
            underground_fog_color,
            underground_fog_range,
            fog_strength: (strength(fog.intensity), strength(ug_fog.intensity)),
        }
    }

    /// Retail R8 altitude blend factor in `[0.0, 1.0]` (0 = surface, 1 = underground).
    pub fn altitude_blend(&self, camera_y: f32) -> f32 {
        if !self.enabled {
            return 0.0;
        }
        let span = (self.ceiling_y - self.floor_y).max(1.0);
        ((self.ceiling_y - camera_y) / span).clamp(0.0, 1.0)
    }
}

/// Between two strengths of light. Classic's are added up on the screen, so there the way between
/// them runs in screen values too (0x1019c19e).
pub fn blend_light(from: f32, to: f32, t: f32, filmed: bool) -> f32 {
    if filmed {
        from + (to - from) * t
    } else {
        (from.powf(1.0 / SCREEN_GAMMA) * (1.0 - t) + to.powf(1.0 / SCREEN_GAMMA) * t)
            .powf(SCREEN_GAMMA)
    }
}

/// Some white mixed in, the more the stronger the colour is.
fn soften(color: Color) -> Color {
    let c = color.to_linear();
    let (most, least) = (
        c.red.max(c.green).max(c.blue),
        c.red.min(c.green).min(c.blue),
    );
    let white = 0.3 * (most - least) / most.max(1e-3);
    color.mix(&LinearRgba::rgb(most, most, most).into(), white)
}

/// Light from the side away from the sun: the blue of a day sky, but the sun's own colour when
/// that is strong, or a sunset would leave white things cold.
fn fill_color(sun: Color) -> Color {
    let c = sun.to_srgba();
    let most = c.red.max(c.green).max(c.blue);
    let strength = (most - c.red.min(c.green).min(c.blue)) / most.max(1e-3);
    Color::srgb(0.67, 0.81, 1.0).mix(&sun, ((strength - 0.35) / 0.25).clamp(0.0, 1.0))
}

/// The sky dome, or with `below` the part under the horizon, whose picture spans two degrees.
fn build_sky_dome_mesh(radius: f32, rings: usize, sectors: usize, below: bool) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();

    let elevations: Vec<f32> = if below {
        vec![-FRAC_PI_2, -0.5 * FRAC_PI_2, -0.18 * FRAC_PI_2, -0.035, 0.0]
    } else {
        (0..=rings)
            .map(|r| r as f32 / rings as f32 * FRAC_PI_2)
            .collect()
    };
    for &elev in &elevations {
        let y = radius * elev.sin();
        let ring_r = radius * elev.cos();

        for s in 0..=sectors {
            let u_frac = s as f32 / sectors as f32;
            let theta = u_frac * TAU;
            // 0x100a9c27: x is the sine and z the cosine. The other way round mirrors the sky.
            let x = ring_r * theta.sin();
            let z = ring_r * theta.cos();
            positions.push([x, y, z]);
            normals.push([-x / radius, -y / radius, -z / radius]);
            // Exact DLL 0x100a9990: v = 1 - sin(elevation)
            let v_uv = if below {
                (elev / -0.035).min(1.0)
            } else {
                1.0 - elev.sin()
            };
            uvs.push([u_frac * 4.0, v_uv]);
        }
    }

    let stride = (sectors + 1) as u32;
    for r in 0..elevations.len() as u32 - 1 {
        for s in 0..sectors as u32 {
            let i00 = r * stride + s;
            let i10 = i00 + 1;
            let i01 = (r + 1) * stride + s;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

fn build_horizon_ring_mesh(
    radius: f32,
    bottom_y: f32,
    height: f32,
    sectors: usize,
    repeat_u: f32,
) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();

    for s in 0..=sectors {
        let u_frac = s as f32 / sectors as f32;
        let theta = u_frac * TAU;
        let cos_t = theta.cos();
        let sin_t = theta.sin();
        let x = radius * sin_t;
        let z = radius * cos_t;
        let n = [-sin_t, 0.0, -cos_t];

        positions.push([x, bottom_y, z]);
        normals.push(n);
        uvs.push([u_frac * repeat_u, 1.0]);

        positions.push([x, bottom_y + height, z]);
        normals.push(n);
        uvs.push([u_frac * repeat_u, 0.0]);
    }

    for s in 0..sectors as u32 {
        let b0 = s * 2;
        let t0 = b0 + 1;
        let b1 = b0 + 2;
        let t1 = b0 + 3;
        indices.extend_from_slice(&[b0, t0, b1, b1, t0, t1]);
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

fn average_opaque(rgba: &[u8]) -> Option<Vec3> {
    // Sample the source pixels in linear light. A prime stride avoids
    // repeatedly sampling the same column on power-of-two retail textures.
    let pixels = rgba.as_chunks::<4>().0;
    let mut sum = Vec3::ZERO;
    let mut count = 0;
    for &[r, g, b, alpha] in pixels
        .iter()
        .step_by(if pixels.len() > 4096 { 17 } else { 1 })
    {
        if alpha >= 115 {
            sum += linear_rgb([r, g, b]);
            count += 1;
        }
    }
    (count > 0).then(|| sum / count as f32)
}

pub(crate) fn texture_average(name: &str, vfs: &dyn VfsProvider) -> Option<Vec3> {
    let image = decode_texture_by_ext(name, &vfs.read_bytes(name).ok()?).ok()?;
    average_opaque(&image.rgba8)
}

/// Fades the lowest row of the sky picture into one colour, top to bottom.
fn sky_into(name: &str, vfs: &dyn VfsProvider, end: Color) -> Option<Image> {
    const ROWS: u32 = 16;
    let image = decode_texture_by_ext(name, &vfs.read_bytes(name).ok()?).ok()?;
    let width = image.width;
    let last = image
        .rgba8
        .get(image.rgba8.len().checked_sub(width as usize * 4)?..)?;
    let end = end.to_srgba().to_u8_array();
    let mut data = Vec::with_capacity((width * ROWS * 4) as usize);
    for row in 0..ROWS {
        let k = row as f32 / (ROWS - 1) as f32;
        data.extend(last.iter().enumerate().map(|(i, &c)| {
            let to = f32::from(if i % 4 == 3 { 255 } else { end[i % 4] });
            (f32::from(c) + (to - f32::from(c)) * k).round() as u8
        }));
    }
    let mut faded = Image::new(
        bevy::render::render_resource::Extent3d {
            width,
            height: ROWS,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    faded.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        ..bevy::image::ImageSamplerDescriptor::linear()
    });
    Some(faded)
}

pub(crate) fn ground_albedo(
    msa: &MsaLevel,
    mrm: Option<&MrmTerrain>,
    vfs: &dyn VfsProvider,
) -> Vec3 {
    let [r, g, b, _] = msa.world.fog.color_rgba;
    let fallback = linear_rgb([r, g, b]);
    let Some(mrm) = mrm else { return fallback };
    let mut counts = vec![0_u32; mrm.textures.len()];
    for tile in &mrm.tiles {
        for index in tile.texture_indices {
            if let Some(count) = counts.get_mut(index as usize) {
                *count += 1;
            }
        }
    }
    let mut sum = Vec3::ZERO;
    let mut total = 0;
    for (count, texture) in counts.into_iter().zip(&mrm.textures) {
        if count > 0
            && let Some(rgb) = texture_average(&texture.name, vfs)
        {
            sum += rgb * count as f32;
            total += count;
        }
    }
    if total > 0 {
        sum / total as f32
    } else {
        fallback
    }
}

pub(crate) fn panorama(msa: &MsaLevel, vfs: &dyn VfsProvider) -> Option<DecodedImage> {
    let name = msa.sky.horizon_texture.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("hblacksl.tga") {
        return None;
    }
    let mut image = decode_tga(&vfs.read_bytes(name).ok()?).ok()?;
    (image.width, image.height, image.rgba8) =
        unpack_two_strip_horizon(image.width, image.height, image.rgba8);
    Some(image)
}

fn sample_image(image: &DecodedImage, u: f32, v: f32) -> (Vec3, f32) {
    let x = (u.rem_euclid(1.0) * image.width as f32) as usize % image.width as usize;
    let y = ((v * image.height as f32) as usize).min(image.height as usize - 1);
    let [r, g, b, a] = image.rgba8.as_chunks::<4>().0[y * image.width as usize + x];
    (linear_rgb([r, g, b]), a as f32 / 255.0)
}

fn cube_direction(face: u32, x: u32, y: u32, size: u32) -> Vec3 {
    let u = (2 * x + 1) as f32 / size as f32 - 1.0;
    let v = (2 * y + 1) as f32 / size as f32 - 1.0;
    match face {
        0 => Vec3::new(1.0, -v, -u),
        1 => Vec3::new(-1.0, -v, u),
        2 => Vec3::new(u, 1.0, v),
        3 => Vec3::new(u, -1.0, -v),
        4 => Vec3::new(u, -v, 1.0),
        _ => Vec3::new(-u, -v, -1.0),
    }
    .normalize()
}

fn cube_level(size: u32, sample: impl Fn(Vec3) -> Vec3) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        &[0; 8],
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::linear();
    for face in 0..6 {
        for y in 0..size {
            for x in 0..size {
                let c = sample(cube_direction(face, x, y, size));
                image
                    .set_color_at_3d(x, y, face, Color::linear_rgb(c.x, c.y, c.z))
                    .expect("valid RGBA16F cubemap texel");
            }
        }
    }
    image
}

/// Standalone entry point. The scene loader already has the MRM in memory
/// and shares its palette estimate with the ray tracer.
pub fn build_arena_sky_environment_map(
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
) -> EnvironmentMapLight {
    let terrain = vfs
        .read_bytes(&msa.terrain_file)
        .ok()
        .and_then(|bytes| MrmTerrain::parse(&bytes).ok());
    let ground = ground_albedo(msa, terrain.as_ref(), vfs);
    arena_environment(msa, vfs, images, ground, false).0
}

pub(crate) fn arena_environment(
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
    ground: Vec3,
    high_res_specular: bool,
) -> (EnvironmentMapLight, Option<Color>) {
    let sky_name = &msa.sky.sky_texture;
    let sky = vfs
        .read_bytes(sky_name)
        .ok()
        .and_then(|bytes| decode_texture_by_ext(sky_name, &bytes).ok());
    let refl_name = msa.world.reflection_map.trim();
    let refl_tex = (!refl_name.is_empty())
        .then(|| {
            vfs.read_bytes(refl_name)
                .ok()
                .and_then(|bytes| decode_texture_by_ext(refl_name, &bytes).ok())
        })
        .flatten();
    let refl_is_polar = !refl_name.to_ascii_lowercase().ends_with(".tga");
    let horizon = panorama(msa, vfs);
    let light = &msa.world.lighting;
    let sun = Vec3::from_array(light.dir).normalize_or(Vec3::Y);
    let sun_color = linear_rgb(light.color_rgb);
    const LUMA: Vec3 = Vec3::new(0.2126, 0.7152, 0.0722);
    let hue = sun_color / sun_color.max_element().max(1e-3);
    // Pure blue counts for little brightness, and those nights would go black.
    let hue = hue * (0.3 / hue.dot(LUMA).max(1e-3)).clamp(1.0, 2.0);
    let [r, g, b, _] = msa.world.fog.color_rgba;
    let fog = linear_rgb([r, g, b]);
    let fog_color = horizon.as_ref().and_then(|image| {
        let row = image.width as usize * 4;
        let h = image.height as usize;
        let band = average_opaque(&image.rgba8[(h * 3 / 8) * row..(h * 5 / 8) * row])?;
        let mixed = fog.lerp(band, 0.18);
        Some(Color::linear_rgb(mixed.x, mixed.y, mixed.z))
    });
    let ground = ground * sun_color * (light.ambient + light.diffuse).clamp(0.1, 1.0);
    let radiance = |dir: Vec3| {
        // Match the four wraps and elevation mapping of the retail dome and
        // ring. Alpha-hole pixels in the panorama expose the dome behind it.
        let u = dir.x.atan2(dir.z) * (4.0 / TAU);
        let dome = sky
            .as_ref()
            .map_or(fog, |image| sample_image(image, u, 1.0 - dir.y.max(0.0)).0);
        let glow = sun_color * (dir.dot(sun).max(0.0).powi(384) * 5.0 * light.diffuse);
        let mut rgb = (dome + glow).lerp(ground, (-dir.y * 6.0).clamp(0.0, 1.0));
        if let Some(image) = &horizon {
            let v = 0.5
                - dir.y / (dir.xz().length().max(0.001) * msa.sky.horizon_height.clamp(0.15, 0.95));
            if (0.0..=1.0).contains(&v) {
                let (band, alpha) = sample_image(image, u, v);
                rgb = rgb.lerp(band, alpha);
            }
        }
        if let Some(refl) = &refl_tex {
            let refl_rgb = sample_retail_reflection_map(refl, refl_is_polar, dir);
            rgb = rgb.lerp(refl_rgb, 0.25);
        }
        // The map's own light colour carries its mood: orange evenings, blue nights.
        rgb.lerp(hue * rgb.dot(LUMA), 0.6)
    };
    let intensity = 1800.0 * (light.ambient + light.diffuse).clamp(0.1, 1.0);
    let spec_size = if high_res_specular { 256 } else { 32 };
    // Ray tracing shades for itself.
    let diffuse_gain = if high_res_specular {
        1.0
    } else {
        shadow_balance(msa).1
    };
    (
        environment_from(radiance, images, spec_size, intensity, diffuse_gain),
        fog_color,
    )
}

/// Diffuse and roughness-filtered specular cubemaps of any sky. `diffuse_gain` dims the light it
/// sheds but not its reflections.
pub(crate) fn environment_from(
    radiance: impl Fn(Vec3) -> Vec3,
    images: &mut Assets<Image>,
    spec_size: u32,
    intensity: f32,
    diffuse_gain: f32,
) -> EnvironmentMapLight {
    // Integrate a cosine-weighted hemisphere over equal-solid-angle samples.
    // Convolving in world space avoids seams along cube face boundaries.
    let samples: Vec<_> = (0..192)
        .map(|i| {
            let y = 1.0 - (i as f32 + 0.5) / 96.0;
            let radius = (1.0 - y * y).sqrt();
            let (s, c) = (i as f32 * 2.3999631).sin_cos();
            let dir = Vec3::new(c * radius, y, s * radius);
            (dir, radiance(dir))
        })
        .collect();
    let diffuse = |dir: Vec3| {
        let mut sum = Vec3::ZERO;
        let mut total = 0.0;
        for &(incoming, color) in &samples {
            let w = incoming.dot(dir).max(0.0);
            sum += color * w;
            total += w;
        }
        sum / total
    };
    let diffuse_map = images.add(cube_level(16, |d| diffuse(d) * diffuse_gain));
    let spec_mips: u32 = spec_size.trailing_zeros();
    let mut specular = cube_level(spec_size, &radiance);
    // Pack each complete six-face level before the next. Increasing roughness
    // broadens the reflection toward the hemispherical integral.
    specular.data_order = TextureDataOrder::MipMajor;
    for level in 1..=spec_mips {
        let smooth = (level as f32 / spec_mips as f32).powi(2);
        let mip = cube_level(spec_size >> level, |d| radiance(d).lerp(diffuse(d), smooth));
        specular.data.as_mut().unwrap().extend(mip.data.unwrap());
        specular.texture_descriptor.mip_level_count += 1;
    }
    EnvironmentMapLight {
        diffuse_map,
        specular_map: images.add(specular),
        intensity,
        ..default()
    }
}

fn sample_retail_reflection_map(image: &DecodedImage, polar_dome: bool, dir: Vec3) -> Vec3 {
    if polar_dome {
        // Retail .bmp reflection maps (lvenv.bmp, envtest2.bmp, a49agenv.bmp, a49ugenv.bmp,
        // rainenv.bmp, swrenv.bmp, minenv.bmp) are azimuthal polar domes: zenith +Y at center
        // (0.5, 0.5), horizon around radius ~0.38, lower hemisphere toward the outer rim.
        let theta = dir.z.atan2(dir.x);
        let r = ((1.0 - dir.y.clamp(-1.0, 1.0)) * 0.245).clamp(0.0, 0.49);
        let u = (0.5 + r * theta.cos()).clamp(0.0, 1.0);
        let v = (0.5 + r * theta.sin()).clamp(0.0, 1.0);
        sample_image(image, u, v).0
    } else {
        // Retail envtest1.tga is a horizontal latitude-longitude chrome highlight band.
        let u = (dir.z.atan2(dir.x) / TAU).rem_euclid(1.0);
        let v = (0.5 - 0.5 * dir.y.clamp(-1.0, 1.0)).clamp(0.0, 1.0);
        sample_image(image, u, v).0
    }
}

/// Builds a specular-only `EnvironmentMapLight` from a retail 1999 `Reflection_Map` or
/// `Underground_Reflection_Map` texture (R3). Diffuse cubemap stays near-zero so Classic 1999
/// terrain/prop diffuse shading is unaffected while car paint shine masks and `MAT_FLAG_ENV_MAP`
/// chrome reflect the arena's authentic 1999 reflection map.
pub fn build_retail_reflection_env_map(
    tex_name: &str,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
    intensity: f32,
) -> Option<EnvironmentMapLight> {
    let clean = tex_name.trim();
    if clean.is_empty() {
        return None;
    }
    let bytes = vfs.read_bytes(clean).ok()?;
    let decoded = decode_texture_by_ext(clean, &bytes).ok()?;
    if decoded.width == 0 || decoded.height == 0 {
        return None;
    }
    let polar_dome = !clean.to_ascii_lowercase().ends_with(".tga");
    let mean = average_opaque(&decoded.rgba8).unwrap_or(Vec3::splat(0.25));
    // Any light here would lie like a veil over everything that has no shine.
    let diffuse_map = images.add(cube_level(4, |_| Vec3::ZERO));
    let spec_size: u32 = 32;
    let spec_mips: u32 = spec_size.trailing_zeros();
    let sample_dir = |d: Vec3| sample_retail_reflection_map(&decoded, polar_dome, d);
    let mut specular = cube_level(spec_size, sample_dir);
    specular.data_order = TextureDataOrder::MipMajor;
    for level in 1..=spec_mips {
        let smooth = (level as f32 / spec_mips as f32).powi(2);
        let mip = cube_level(spec_size >> level, |d| sample_dir(d).lerp(mean, smooth));
        specular.data.as_mut().unwrap().extend(mip.data.unwrap());
        specular.texture_descriptor.mip_level_count += 1;
    }
    Some(EnvironmentMapLight {
        diffuse_map,
        specular_map: images.add(specular),
        intensity,
        ..default()
    })
}

pub(crate) fn retail_reflection_environments(
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    images: &mut Assets<Image>,
) -> Option<crate::RetailReflectionEnvironmentMap> {
    let light = &msa.world.lighting;
    let surface_intensity = 1550.0 * (light.ambient + light.diffuse).clamp(0.35, 1.0);
    let surface_env_map =
        build_retail_reflection_env_map(&msa.world.reflection_map, vfs, images, surface_intensity)?;
    let ug_name = msa.world.underground_reflection_map.trim();
    let underground_env_map =
        if !ug_name.is_empty() && !ug_name.eq_ignore_ascii_case(msa.world.reflection_map.trim()) {
            build_retail_reflection_env_map(ug_name, vfs, images, 1450.0)
        } else {
            None
        };
    let night_env_map = crate::night::is_night(&msa.world)
        .then(|| build_retail_reflection_env_map("nghtenv1.bmp", vfs, images, surface_intensity))
        .flatten();
    Some(crate::RetailReflectionEnvironmentMap {
        surface_env_map,
        underground_env_map,
        night_env_map,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sky_and_lighting(
    commands: &mut Commands,
    parent: Entity,
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cfg: &I82RenderConfig,
) -> RenderResult<()> {
    spawn_sky_with_fog(
        commands, parent, msa, vfs, textures, meshes, materials, images, cfg, None, None,
    )
    .map(|_| ())
}

/// Draw order for the haze layers. The horizon ring, haze shell and particles are all
/// camera-centered transparents, so without a bias the shell would paint over explosions.
const HORIZON_SORT_BIAS: f32 = -20_000.0;
/// Before the blended ground of the Classic preset.
const CLASSIC_HORIZON_SORT_BIAS: f32 = -60_000.0;
const HAZE_SORT_BIAS: f32 = -10_000.0;

/// The film curve swallows the dim glow of the painted night skies.
fn night_sky_gain(msa: &MsaLevel, cfg: &I82RenderConfig) -> f32 {
    let filmed = cfg.enhanced_lighting || cfg.hardware_raytracing;
    if filmed && crate::night::is_night(&msa.world) {
        1.8
    } else {
        1.0
    }
}

pub(crate) fn spawn_haze_shell(
    commands: &mut Commands,
    parent: Entity,
    haze: &AerialHaze,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    commands.spawn((
        Mesh3d(meshes.add(haze.shell_mesh(3000.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            alpha_mode: AlphaMode::Premultiplied,
            depth_bias: HAZE_SORT_BIAS,
            ..default()
        })),
        Transform::from_translation(Vec3::new(2048.0, 0.0, 2048.0)),
        SkyFollowCamera { y_offset: 0.0 },
        bevy::light::NotShadowCaster,
        ChildOf(parent),
    ));
}

/// `(sun, ambient)` scale that brings Enhanced ground to about Classic's brightness,
/// by day, at dusk and at night.
const ENHANCED_LIGHT: (f32, f32) = (0.25, 0.7);

/// The same brightness with more of it from the sun, or its shadows are too faint to see and
/// everything seems to float: `(sun, ambient)`. Maps that author little sun keep their ambient.
/// A moon and a storm cast no hard shadows.
fn shadow_balance(msa: &MsaLevel) -> (f32, f32) {
    if crate::night::is_night(&msa.world) || msa.world.weather == WeatherKind::Thunderstorm {
        return (1.0, 1.0);
    }
    let light = &msa.world.lighting;
    let share = light.diffuse / (light.ambient + light.diffuse).max(0.01);
    (1.5, 1.0 - 0.6 * share.clamp(0.0, 1.0))
}

/// Least moonlight under the realistic sky, enough to show a road without neon.
const NIGHT_LUX: f32 = 3_600.0;

/// Returns the illuminance of the arena's key light.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_sky_with_fog(
    commands: &mut Commands,
    parent: Entity,
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cfg: &I82RenderConfig,
    surface_fog: Option<Color>,
    real_sky: Option<&ArenaSky>,
) -> RenderResult<f32> {
    let light = &msa.world.lighting;

    let sun_dir = Vec3::from_array(light.dir).normalize_or(Vec3::new(0.41, 0.82, 0.41));
    let mut lighting = UndergroundLightingConfig::from_msa_with_config(msa, cfg);
    if let Some(color) = surface_fog {
        lighting.surface_fog_color = color;
    }
    let mut sun = DirectionalLight {
        color: lighting.surface_sun_color,
        illuminance: lighting.surface_sun_illuminance,
        shadow_depth_bias: 0.04,
        shadow_normal_bias: 1.4,
        ..default()
    };
    let sun_transform =
        Transform::from_translation(sun_dir * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
    if cfg.hardware_raytracing {
        // Bevy Solari traces hardware ray-traced sun shadows and multi-bounce GI directly
        // against the TLAS, so disable raster shadow maps and synthetic fill lights.
        sun.shadow_maps_enabled = false;
        sun.illuminance = (lighting.surface_sun_illuminance * 1.45).max(16_000.0);
        lighting.surface_sun_illuminance = sun.illuminance;
        commands.spawn((sun, sun_transform, ChildOf(parent)));
    } else if cfg.enhanced_lighting {
        sun.shadow_maps_enabled = msa.world.weather != WeatherKind::Thunderstorm;
        sun.shadow_depth_bias = 0.025;
        sun.shadow_normal_bias = 1.6;
        let (sun_scale, ambient_scale) = ENHANCED_LIGHT;
        // The physically based skies bring their own balance.
        let (sun_gain, ambient_gain) = match real_sky {
            None => shadow_balance(msa),
            Some(_) => (1.0, 1.0),
        };
        lighting.balance = (sun_gain, ambient_gain);
        sun.illuminance *= 1.18 * sun_scale * sun_gain;
        lighting.surface_sun_illuminance = sun.illuminance;
        // WebGL2 supports one directional light and one cascade. The client's
        // tunnel and lightning transitions also require a single mutable sun.
        let directional_fill = !cfg!(target_arch = "wasm32")
            && !real_sky.is_some_and(|s| s.mood.is_day())
            && !lighting.enabled
            // Fog scatters every directional light, so a fill light would add a second sun glow.
            && !(cfg.realism.aerial_haze && AerialHaze::is_daylit(lighting.surface_fog_color))
            && msa.world.weather != WeatherKind::Thunderstorm;
        let ambient = lighting.surface_ambient_color.to_srgba();
        // Coloured light, such as m12's orange, sets the mood of a map: leave it its colour.
        let high = ambient.red.max(ambient.green).max(ambient.blue).max(1e-3);
        let low = ambient.red.min(ambient.green).min(ambient.blue);
        let tint = if directional_fill { 0.18 } else { 0.32 } * low / high;
        lighting.surface_ambient_color = Color::srgb(
            ambient.red + (0.68 - ambient.red) * tint,
            ambient.green + (0.82 - ambient.green) * tint,
            ambient.blue + (1.0 - ambient.blue) * tint,
        );
        lighting.surface_ambient_brightness = (lighting.surface_ambient_brightness
            * if directional_fill { 1.16 } else { 1.38 })
        .clamp(320.0, 1300.0)
            * ambient_scale
            * ambient_gain;
        if let Some(sky) = real_sky.filter(|s| s.mood.is_day()) {
            // The reflection cubemap already carries the whole sky as ambient light.
            let peak = sky.sun.max_element().max(1e-3);
            let color = sky.sun / peak;
            sun.color = Color::linear_rgb(color.x, color.y, color.z);
            sun.illuminance = peak / bevy::camera::Exposure::default().exposure();
            lighting.surface_sun_color = sun.color;
            lighting.surface_sun_illuminance = sun.illuminance;
            // A little on top softens the shade. Tunnels get more, see `Shelters`.
            lighting.surface_ambient_brightness = 260.0;
        }
        if real_sky.is_some_and(|s| s.mood == Mood::Night) {
            sun.illuminance = sun.illuminance.max(NIGHT_LUX);
            lighting.surface_sun_illuminance = sun.illuminance;
        }
        let cascades = CascadeShadowConfigBuilder {
            first_cascade_far_bound: if cfg!(target_arch = "wasm32") {
                16.0
            } else {
                20.0
            },
            maximum_distance: if cfg!(target_arch = "wasm32") {
                160.0
            } else {
                280.0
            },
            overlap_proportion: 0.16,
            ..default()
        }
        .build();
        commands.spawn((sun, sun_transform, cascades, ChildOf(parent)));
        if directional_fill {
            let opposite = Vec3::new(-sun_dir.x, 0.0, -sun_dir.z).normalize_or(Vec3::X);
            commands.spawn((
                DirectionalLight {
                    color: fill_color(lighting.surface_sun_color),
                    illuminance: lighting.surface_sun_illuminance * 0.18 / sun_gain,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(opposite + Vec3::Y * 0.32)
                    .looking_at(Vec3::ZERO, Vec3::Y),
                ChildOf(parent),
            ));
        }
    } else {
        sun.shadow_depth_bias = RETAIL_SUN_MARK;
        commands.spawn((sun, sun_transform, ChildOf(parent)));
    }
    commands.insert_resource(GlobalAmbientLight {
        color: lighting.surface_ambient_color,
        brightness: lighting.surface_ambient_brightness,
        ..default()
    });
    let sun_illuminance = lighting.surface_sun_illuminance;
    let below_color = lighting.surface_fog_color;
    commands.insert_resource(lighting);

    let center = Vec3::new(2048.0, 0.0, 2048.0);
    if let Some(sky) = real_sky {
        commands.spawn((
            Mesh3d(meshes.add(Sphere::new(3400.0).mesh().uv(48, 24))),
            PendingSky(sky.material(images)),
            Transform::from_translation(center),
            SkyFollowCamera { y_offset: 0.0 },
            bevy::light::NotShadowCaster,
            ChildOf(parent),
        ));
    } else if !msa.sky.sky_texture.is_empty() {
        let glow = night_sky_gain(msa, cfg);
        let sky_tex = textures
            .load(&msa.sky.sky_texture, TextureRole::Sky, vfs, images)
            .map(|(h, _)| h);
        // The original's sky ends at the horizon (0x100a9bb8), with black below. The ground fades
        // into the fog, so its colour hides the gap better.
        let below = sky_into(&msa.sky.sky_texture, vfs, below_color).map(|i| images.add(i));
        for (picture, under) in [(sky_tex, false), (below, true)] {
            if under && picture.is_none() {
                continue;
            }
            let sky_mat = materials.add(StandardMaterial {
                base_color: LinearRgba::rgb(glow, glow, glow).into(),
                base_color_texture: picture,
                unlit: true,
                fog_enabled: false,
                cull_mode: None,
                // Under Bevy Solari (deferred opaque pass), unlit opaque geometry is
                // overwritten as zero-radiance black; routing the sky dome to the forward
                // transparent pass preserves the crisp 1999 sky texture in ReSTIR RT mode.
                alpha_mode: if cfg.hardware_raytracing {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Opaque
                },
                ..default()
            });
            let mut background = commands.spawn((
                Mesh3d(meshes.add(build_sky_dome_mesh(3400.0, 14, 40, under))),
                MeshMaterial3d(sky_mat),
                Transform::from_translation(center),
                SkyFollowCamera { y_offset: -80.0 },
                ChildOf(parent),
            ));
            if cfg.enhanced_lighting {
                background.insert(bevy::light::NotShadowCaster);
            }
        }
    }

    let hor_low = msa.sky.horizon_texture.trim().to_ascii_lowercase();
    if !hor_low.is_empty()
        && hor_low != "hblacksl.tga"
        && !real_sky.is_some_and(ArenaSky::has_ranges)
        && let Some((hor_tex, has_alpha)) =
            textures.load(&hor_low, TextureRole::HorizonPanorama, vfs, images)
    {
        // Exact DLL 0x100aace0: ring spans +/-atan(h/2) centered at camera height, repeating 4x around.
        // NR2 / P1-5: attenuate panorama luminance toward the arena fog mist band so distant
        // fogged hills blend naturally into the mountain range instead of dark grey cut-outs.
        let active_fog = surface_fog.unwrap_or_else(|| {
            let f = &msa.world.fog;
            Color::srgb_u8(f.color_rgba[0], f.color_rgba[1], f.color_rgba[2])
        });
        let classic = !cfg.enhanced_lighting && !cfg.hardware_raytracing;
        let hor_tint = if classic {
            Color::WHITE
        } else if let Some(mist) = sample_horizon_mist_color(msa, vfs) {
            let fl = active_fog.to_linear();
            let ml = mist.to_linear();
            let mix = 0.72f32;
            let r = 1.0 + ((fl.red / ml.red.max(0.04)).clamp(0.32, 1.0) - 1.0) * mix;
            let g = 1.0 + ((fl.green / ml.green.max(0.04)).clamp(0.32, 1.0) - 1.0) * mix;
            let b = 1.0 + ((fl.blue / ml.blue.max(0.04)).clamp(0.32, 1.0) - 1.0) * mix;
            Color::linear_rgb(r, g, b)
        } else {
            Color::WHITE
        };
        let h_half = 3100.0 * (msa.sky.horizon_height.clamp(0.15, 0.95) * 0.5);
        let hor_mesh = meshes.add(build_horizon_ring_mesh(
            3100.0,
            -h_half,
            h_half * 2.0,
            64,
            4.0,
        ));
        let hor_mat = materials.add(StandardMaterial {
            base_color: (hor_tint.to_linear() * night_sky_gain(msa, cfg))
                .with_alpha(1.0)
                .into(),
            base_color_texture: Some(hor_tex),
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            // The original blends the soft ridgelines (0x10174dd0), before all else.
            alpha_mode: if cfg.hardware_raytracing || (classic && has_alpha) {
                AlphaMode::Blend
            } else if has_alpha {
                AlphaMode::Mask(0.5)
            } else {
                AlphaMode::Opaque
            },
            depth_bias: if cfg.realism.aerial_haze {
                HORIZON_SORT_BIAS
            } else if classic {
                CLASSIC_HORIZON_SORT_BIAS
            } else {
                0.0
            },
            ..default()
        });
        let mut background = commands.spawn((
            Mesh3d(hor_mesh),
            MeshMaterial3d(hor_mat),
            Transform::from_translation(center),
            SkyFollowCamera { y_offset: 0.0 },
            ChildOf(parent),
        ));
        if cfg.enhanced_lighting {
            background.insert(bevy::light::NotShadowCaster);
        }
    }

    Ok(sun_illuminance)
}

/// The fog of the level. The film curve darkens a flat grey more than the bright horizon picture
/// behind it, so the dense 1999 fog stood there as a dark wall.
fn surface_fog(msa: &MsaLevel, cfg: &I82RenderConfig) -> Color {
    let [r, g, b, _] = msa.world.fog.color_rgba;
    let fog = Color::srgb_u8(r, g, b);
    let filmed = cfg.enhanced_lighting || cfg.hardware_raytracing;
    if filmed && cfg.authentic_1999_fog && AerialHaze::is_daylit(fog) {
        (fog.to_linear() * 1.9).with_alpha(1.0).into()
    } else {
        fog
    }
}

/// `Fog_Intensity` is where the fog stops getting thicker, and zero turns it off (0x1016a976).
fn strength(intensity: f32) -> f32 {
    intensity.clamp(0.0, 1.0)
}

pub fn build_distance_fog(msa: &MsaLevel, cfg: &I82RenderConfig) -> DistanceFog {
    let (start, end, _) = crate::effective_fog_range(&msa.world, cfg);
    DistanceFog {
        color: surface_fog(msa, cfg).with_alpha(strength(msa.world.fog.intensity)),
        falloff: FogFalloff::Linear { start, end },
        directional_light_exponent: if cfg.enhanced_lighting || cfg.hardware_raytracing {
            DistanceFog::default().directional_light_exponent
        } else {
            FLAT_FOG_MARK
        },
        ..default()
    }
}

/// Samples the lower-band horizon mist color from the arena's panoramic horizon texture
/// (`msa.sky.horizon_texture`) so distant terrain blends smoothly into the mountain panorama
/// instead of forming a darker flat grey cardboard cut-out silhouette (NR2 / P1-5).
pub fn sample_horizon_mist_color(msa: &MsaLevel, vfs: &dyn VfsProvider) -> Option<Color> {
    let hor_low = msa.sky.horizon_texture.trim().to_ascii_lowercase();
    if hor_low.is_empty() || hor_low == "hblacksl.tga" {
        return None;
    }
    let bytes = vfs.read_bytes(&hor_low).ok()?;
    let decoded = i82_formats::image_fmt::decode_tga(&bytes).ok()?;
    let w = decoded.width as usize;
    let h = decoded.height as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let y0 = (h * 62) / 100;
    let y1 = (h * 92) / 100;
    let mut r_sum = 0.0f64;
    let mut g_sum = 0.0f64;
    let mut b_sum = 0.0f64;
    let mut count = 0u64;
    for y in y0..y1 {
        for x in 0..w {
            let idx = (y * w + x) * 4;
            let a = decoded.rgba8[idx + 3];
            if a < 128 {
                continue;
            }
            r_sum += decoded.rgba8[idx] as f64 / 255.0;
            g_sum += decoded.rgba8[idx + 1] as f64 / 255.0;
            b_sum += decoded.rgba8[idx + 2] as f64 / 255.0;
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let r = (r_sum / count as f64) as f32;
    let g = (g_sum / count as f64) as f32;
    let b = (b_sum / count as f64) as f32;
    let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if luma < 0.22 {
        return None;
    }
    Some(Color::srgb(r, g, b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    fn classic_light_is_blended_in_screen_values() {
        let half = blend_light(retail_level(0.6), 0.0, 0.5, false);
        assert!((half - retail_level(0.3)).abs() < 1e-5);
        assert_eq!(blend_light(4.0, 2.0, 0.5, true), 3.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_ibl_cubes_are_finite_directional_and_arena_specific() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut maps = Vec::new();
        for level in ["m10", "m05", "m13", "m09"] {
            let msa = parse_msa(&decode_i82_text(
                &vfs.read_bytes(&format!("{level}.msa")).unwrap(),
            ))
            .unwrap();
            let mut images = Assets::default();
            let env = build_arena_sky_environment_map(&msa, &vfs, &mut images);
            assert!(env.intensity.is_finite() && env.intensity > 0.0);
            assert_ne!(env.diffuse_map, env.specular_map);
            for (handle, size, levels) in [(&env.specular_map, 32, 6), (&env.diffuse_map, 16, 1)] {
                let image = images.get(handle).unwrap();
                assert_eq!(image.texture_descriptor.format, TextureFormat::Rgba16Float);
                assert_eq!(
                    image.texture_descriptor.size,
                    Extent3d {
                        width: size,
                        height: size,
                        depth_or_array_layers: 6
                    }
                );
                assert_eq!(
                    image.texture_view_descriptor.as_ref().unwrap().dimension,
                    Some(TextureViewDimension::Cube)
                );
                assert_eq!(image.texture_descriptor.mip_level_count, levels);
                let data = image.data.as_ref().unwrap();
                let len: usize = (0..levels)
                    .map(|i| 6 * 8 * ((size >> i) as usize).pow(2))
                    .sum();
                assert_eq!(data.len(), len);
                // All half-floats, including the roughness mip chain, must
                // have a finite exponent. Alpha is exactly one.
                assert!(
                    data.as_chunks::<2>()
                        .0
                        .iter()
                        .all(|&b| u16::from_le_bytes(b) & 0x7c00 != 0x7c00)
                );
                assert!(data.as_chunks::<8>().0.iter().all(|b| b[6..] == [0, 0x3c]));
            }
            let spec = images.get(&env.specular_map).unwrap();
            let center = |face| spec.get_color_at_3d(16, 16, face).unwrap().to_linear();
            let (sky, horizon, ground) = (center(2), center(0), center(3));
            assert_ne!(sky, ground, "{level}");
            if level != "m09" {
                assert_ne!(sky, horizon, "{level}");
                assert_ne!(ground, horizon, "{level}");
            } else {
                assert!(panorama(&msa, &vfs).is_none());
            }
            let diffuse = images.get(&env.diffuse_map).unwrap();
            assert_ne!(sky, diffuse.get_color_at_3d(8, 8, 2).unwrap().to_linear());
            assert!(
                !maps.contains(&(sky, horizon, ground)),
                "identical IBL on {level}"
            );
            maps.push((sky, horizon, ground));
        }
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mut images = Assets::default();
        let (rt_env, _) = arena_environment(&msa, &vfs, &mut images, Vec3::splat(0.5), true);
        let rt_spec = images.get(&rt_env.specular_map).unwrap();
        assert_eq!(rt_spec.texture_descriptor.size.width, 256);
        assert_eq!(rt_spec.texture_descriptor.mip_level_count, 9);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn fog_scales_between_authentic_and_extended() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();

        let ext = build_distance_fog(
            &msa,
            &I82RenderConfig {
                authentic_1999_fog: false,
                ..default()
            },
        );
        let auth = build_distance_fog(&msa, &I82RenderConfig::default());
        match (ext.falloff, auth.falloff) {
            (
                FogFalloff::Linear { start: es, end: ee },
                FogFalloff::Linear {
                    start: as_,
                    end: ae,
                },
            ) => {
                assert!(es > as_ && ee > ae);
            }
            _ => panic!("expected linear fog"),
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn underground_lighting_config_detects_all_underground_arenas() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();

        let underground_expected = [
            ("m01.msa", 120.0_f32),
            ("m04.msa", 35.0_f32),
            ("m08.msa", 121.0_f32),
            ("m09.msa", 35.0_f32),
            ("m12.msa", 120.0_f32),
        ];
        for (name, expected_ceiling) in underground_expected {
            let msa = parse_msa(&decode_i82_text(&vfs.read_bytes(name).unwrap())).unwrap();
            let cfg = UndergroundLightingConfig::from_msa(&msa);
            assert!(cfg.enabled, "{name} should enable underground lighting");
            assert!(
                (cfg.ceiling_y - expected_ceiling).abs() < 0.01,
                "{name} ceiling_y={} expected {expected_ceiling}",
                cfg.ceiling_y
            );
            assert_eq!(cfg.underground_fog_color, Color::srgb_u8(0, 0, 0));
        }

        // R8: altitude_blend smoothly transitions across [floor_y, ceiling_y] and m08 goes dark underground
        let m08 = parse_msa(&decode_i82_text(&vfs.read_bytes("m08.msa").unwrap())).unwrap();
        let cfg8 = UndergroundLightingConfig::from_msa(&m08);
        assert_eq!(cfg8.altitude_blend(130.0), 0.0);
        assert!((cfg8.altitude_blend(111.0) - 0.5).abs() < 0.05);
        assert_eq!(cfg8.altitude_blend(95.0), 1.0);
        assert!(cfg8.underground_sun_illuminance < 1.0);
        assert!(cfg8.underground_ambient_brightness <= 20.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn two_strip_horizon_unpacks_to_512x128_panorama() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for name in [
            "ht03sl00.tga",
            "ht04sl00.tga",
            "ht01sl00.tga",
            "ht17sl00.tga",
        ] {
            let decoded = decode_tga(&vfs.read_bytes(name).unwrap()).unwrap();
            let (w, h, rgba) =
                unpack_two_strip_horizon(decoded.width, decoded.height, decoded.rgba8);
            assert_eq!((w, h), (512, 128), "{name} should unpack to 512x128");
            assert_eq!(rgba.len(), 512 * 128 * 4);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave144_retail_reflection_maps_build_cubemaps_for_surface_and_underground() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut images = Assets::default();
        for (arena, expect_ug) in [("m05.msa", true), ("m01.msa", true), ("m10.msa", false)] {
            let msa = parse_msa(&decode_i82_text(&vfs.read_bytes(arena).unwrap())).unwrap();
            let refl = retail_reflection_environments(&msa, &vfs, &mut images)
                .unwrap_or_else(|| panic!("{arena} should build retail Reflection_Map cubemap"));
            assert!(images.contains(&refl.surface_env_map.specular_map));
            assert!(images.contains(&refl.surface_env_map.diffuse_map));
            assert_eq!(
                refl.underground_env_map.is_some(),
                expect_ug,
                "{arena} underground reflection map presence mismatch"
            );
            assert_eq!(refl.night_env_map.is_some(), arena == "m05.msa", "{arena}");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn classic_ridgelines_blend_and_come_first() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut textures = TextureCache::new();
        let root = world.spawn_empty().id();
        {
            let mut commands = world.commands();
            spawn_sky_and_lighting(
                &mut commands,
                root,
                &msa,
                &vfs,
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
                &I82RenderConfig::default(),
            )
            .unwrap();
        }
        world.flush();
        let ring = (materials.iter())
            .find(|(_, mat)| mat.depth_bias == CLASSIC_HORIZON_SORT_BIAS)
            .unwrap()
            .1;
        assert_eq!(ring.alpha_mode, AlphaMode::Blend);
        assert_eq!(ring.base_color.to_linear(), LinearRgba::WHITE);
        let suns: Vec<f32> = (world.query::<&DirectionalLight>().iter(&world))
            .map(|l| l.shadow_depth_bias)
            .collect();
        assert_eq!(suns, [RETAIL_SUN_MARK]);
        let fog = build_distance_fog(&msa, &I82RenderConfig::default());
        assert_eq!(fog.directional_light_exponent, FLAT_FOG_MARK);
    }
}
