use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::CascadeShadowConfigBuilder;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use i82_formats::ascii::{MsaLevel, WeatherKind};
use i82_vfs::VfsProvider;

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
    pub surface_fog_range: (f32, f32),
    pub underground_ambient_color: Color,
    pub underground_ambient_brightness: f32,
    pub underground_sun_color: Color,
    pub underground_sun_illuminance: f32,
    pub underground_fog_color: Color,
    pub underground_fog_range: (f32, f32),
}

impl UndergroundLightingConfig {
    pub fn from_msa(msa: &MsaLevel) -> Self {
        let light = &msa.world.lighting;
        let ug_light = &msa.world.underground_lighting;
        let fog = &msa.world.fog;
        let ug_fog = &msa.world.underground_fog;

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

        let surface_ambient_color =
            Color::srgb_u8(light.color_rgb[0], light.color_rgb[1], light.color_rgb[2]);
        let surface_ambient_brightness = (light.ambient * 1600.0).clamp(220.0, 950.0);
        let surface_sun_color = surface_ambient_color;
        let surface_sun_illuminance = 14_000.0 * light.diffuse.clamp(0.15, 1.5);
        let surface_fog_color =
            Color::srgb_u8(fog.color_rgba[0], fog.color_rgba[1], fog.color_rgba[2]);
        let surface_fog_range = (
            (fog.min * 2.5).max(80.0),
            (fog.max * 2.5).max(fog.min * 2.5 + 80.0),
        );

        let underground_ambient_color = Color::srgb_u8(
            ug_light.color_rgb[0],
            ug_light.color_rgb[1],
            ug_light.color_rgb[2],
        );
        // Retail R8: obey Underground_Light_Ambiant / Diffuse (m08 = 0.0/0.0 pitch black tunnels)
        let underground_ambient_brightness = (ug_light.ambient * 1600.0).clamp(15.0, 500.0);
        let underground_sun_color = underground_ambient_color;
        let underground_sun_illuminance = 14_000.0 * ug_light.diffuse.clamp(0.0, 1.5);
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
        let underground_fog_range = (ug_min * 1.6, ug_max * 1.6);

        Self {
            enabled,
            ceiling_y,
            floor_y,
            surface_ambient_color,
            surface_ambient_brightness,
            surface_sun_color,
            surface_sun_illuminance,
            surface_fog_color,
            surface_fog_range,
            underground_ambient_color,
            underground_ambient_brightness,
            underground_sun_color,
            underground_sun_illuminance,
            underground_fog_color,
            underground_fog_range,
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

fn build_sky_dome_mesh(radius: f32, rings: usize, sectors: usize) -> Mesh {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();

    for r in 0..=rings {
        let v_frac = r as f32 / rings as f32;
        let elev = -0.18 * FRAC_PI_2 + v_frac * (1.18 * FRAC_PI_2);
        let y = radius * elev.sin();
        let ring_r = radius * elev.cos();

        for s in 0..=sectors {
            let u_frac = s as f32 / sectors as f32;
            let theta = u_frac * TAU;
            let x = ring_r * theta.cos();
            let z = ring_r * theta.sin();
            positions.push([x, y, z]);
            normals.push([-x / radius, -y / radius, -z / radius]);
            // Exact DLL 0x100a9990: v = 1 - sin(elevation)
            let v_uv = (1.0 - elev.max(0.0).sin()).clamp(0.0, 1.0);
            uvs.push([u_frac * 4.0, v_uv]);
        }
    }

    let stride = (sectors + 1) as u32;
    for r in 0..rings as u32 {
        for s in 0..sectors as u32 {
            let i00 = r * stride + s;
            let i10 = i00 + 1;
            let i01 = (r + 1) * stride + s;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i10, i01, i10, i11, i01]);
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
        let x = radius * cos_t;
        let z = radius * sin_t;
        let n = [-cos_t, 0.0, -sin_t];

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
        indices.extend_from_slice(&[b0, b1, t0, b1, t1, t0]);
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
    let light = &msa.world.lighting;

    let sun_dir = Vec3::from_array(light.dir).normalize_or(Vec3::new(0.41, 0.82, 0.41));
    let mut lighting = UndergroundLightingConfig::from_msa(msa);
    let mut sun = DirectionalLight {
        color: lighting.surface_sun_color,
        illuminance: lighting.surface_sun_illuminance,
        shadow_depth_bias: 0.04,
        shadow_normal_bias: 1.4,
        ..default()
    };
    let sun_transform =
        Transform::from_translation(sun_dir * 100.0).looking_at(Vec3::ZERO, Vec3::Y);
    if cfg.enhanced_lighting {
        sun.shadow_maps_enabled = true;
        sun.shadow_depth_bias = 0.025;
        sun.shadow_normal_bias = 1.6;
        sun.illuminance *= 1.18;
        lighting.surface_sun_illuminance = sun.illuminance;
        // WebGL2 supports one directional light and one cascade. The client's
        // tunnel and lightning transitions also require a single mutable sun.
        let directional_fill = !cfg!(target_arch = "wasm32")
            && !lighting.enabled
            && msa.world.weather != WeatherKind::Thunderstorm;
        let ambient = lighting.surface_ambient_color.to_srgba();
        let tint = if directional_fill { 0.18 } else { 0.32 };
        lighting.surface_ambient_color = Color::srgb(
            ambient.red + (0.68 - ambient.red) * tint,
            ambient.green + (0.82 - ambient.green) * tint,
            ambient.blue + (1.0 - ambient.blue) * tint,
        );
        lighting.surface_ambient_brightness = (lighting.surface_ambient_brightness
            * if directional_fill { 1.16 } else { 1.38 })
        .clamp(320.0, 1300.0);
        let cascades = CascadeShadowConfigBuilder {
            first_cascade_far_bound: 12.0,
            maximum_distance: if cfg!(target_arch = "wasm32") {
                64.0
            } else {
                128.0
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
                    color: Color::srgb(0.67, 0.81, 1.0),
                    illuminance: lighting.surface_sun_illuminance * 0.18,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(opposite + Vec3::Y * 0.32)
                    .looking_at(Vec3::ZERO, Vec3::Y),
                ChildOf(parent),
            ));
        }
    } else {
        commands.spawn((sun, sun_transform, ChildOf(parent)));
    }
    commands.insert_resource(GlobalAmbientLight {
        color: lighting.surface_ambient_color,
        brightness: lighting.surface_ambient_brightness,
        ..default()
    });
    commands.insert_resource(lighting);

    let center = Vec3::new(2048.0, 0.0, 2048.0);
    if !msa.sky.sky_texture.is_empty() {
        let sky_tex = textures
            .load(&msa.sky.sky_texture, TextureRole::Sky, vfs, images)
            .map(|(h, _)| h);
        let sky_mesh = meshes.add(build_sky_dome_mesh(3400.0, 16, 40));
        let sky_mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: sky_tex,
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            ..default()
        });
        let mut background = commands.spawn((
            Mesh3d(sky_mesh),
            MeshMaterial3d(sky_mat),
            Transform::from_translation(center),
            SkyFollowCamera { y_offset: -80.0 },
            ChildOf(parent),
        ));
        if cfg.enhanced_lighting {
            background.insert(bevy::light::NotShadowCaster);
        }
    }

    let hor_low = msa.sky.horizon_texture.trim().to_ascii_lowercase();
    if !hor_low.is_empty()
        && hor_low != "hblacksl.tga"
        && let Some((hor_tex, has_alpha)) =
            textures.load(&hor_low, TextureRole::HorizonPanorama, vfs, images)
    {
        // Exact DLL 0x100aace0: ring spans +/-atan(h/2) centered at camera height, repeating 4x around
        let h_half = 3100.0 * (msa.sky.horizon_height.clamp(0.15, 0.95) * 0.5);
        let hor_mesh = meshes.add(build_horizon_ring_mesh(
            3100.0,
            -h_half,
            h_half * 2.0,
            64,
            4.0,
        ));
        let hor_mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(hor_tex),
            unlit: true,
            fog_enabled: false,
            cull_mode: None,
            alpha_mode: if has_alpha {
                AlphaMode::Mask(0.45)
            } else {
                AlphaMode::Opaque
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

    Ok(())
}

pub fn build_distance_fog(msa: &MsaLevel, cfg: &I82RenderConfig) -> DistanceFog {
    let fog = &msa.world.fog;
    let (start, end, _) = crate::effective_fog_range(&msa.world, cfg);
    DistanceFog {
        color: Color::srgb_u8(fog.color_rgba[0], fog.color_rgba[1], fog.color_rgba[2]),
        falloff: FogFalloff::Linear { start, end },
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::unpack_two_strip_horizon;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_formats::image_fmt::decode_tga;
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    fn fog_scales_between_authentic_and_extended() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();

        let ext = build_distance_fog(&msa, &I82RenderConfig::default());
        let auth = build_distance_fog(
            &msa,
            &I82RenderConfig {
                authentic_1999_fog: true,
                ..default()
            },
        );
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
}
