use std::collections::BTreeMap;

use crate::{half_diagonal, hidden_beyond};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use i82_formats::ascii::{
    ChassisDef, ObjectDef, VehicleDef, WeaponDef, decode_i82_text, parse_wdf,
};
use i82_formats::image_fmt::{decode_bmp, decode_tga};
use i82_formats::sbx::{
    MAT_FLAG_ADDITIVE, MAT_FLAG_ALPHA_TEST, MAT_FLAG_ENV_MAP, MAT_FLAG_TWO_SIDED, SbxFace,
    SbxMaterial, SbxMesh, SbxModel, SbxNodeAnim,
};
use i82_vfs::VfsProvider;

use crate::realism::{SurfaceClass, SurfaceMaps, flip_tangent_handedness, hdr_lamp};
use crate::texture::{TextureCache, TextureRole};
use crate::{
    AmbientPropAnimNode, BdyUvTriangle, BunkerTurret, CockpitGaugeKind, CockpitLampKind,
    CockpitReadoutKind, GateAnimNode, GunPart, HandgunSide, LampKind, MountedGun, MountedWeapon,
    RenderError, RenderResult, SbxAnimClip, SbxAnimatedNode, SbxEyeSocket, SbxUvAnim,
    SwitchAnimNode, VehicleBodyPanel, VehicleCockpitArrow, VehicleCockpitGauge, VehicleCockpitLamp,
    VehicleCockpitRadarPanel, VehicleCockpitReadout, VehicleCockpitVpit, VehicleCockpitWeaponPanel,
    VehicleCockpitWindshield, VehicleDrill, VehicleExteriorBody, VehicleHeadlightProjector,
    VehicleLamp, VehicleMortar, VehiclePaintMesh, VehiclePaintSurface, VehiclePovHandgunRig,
    VehicleRegenGlow, VehicleRobotLimb, VehicleRotorBlade, VehicleShockSkin, VehicleSteeringWheel,
    VehicleWheel, VehicleWheelRimMesh,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModelLod {
    Lod1,
    Lod2,
    Lod3,
    Hulk,
    VpitHood,
    Dead,
    /// The falling model a tower or hangar plays once before its wreck.
    Collapse,
    All,
    WeaponInternal,
    WeaponTop,
    WeaponTurret,
    /// One half of a bumper weapon.
    Bumper {
        left: bool,
    },
    Wheel {
        left: bool,
    },
}

fn ancestor_names(model: &SbxModel, mut idx: usize) -> Vec<&str> {
    let mut names = Vec::new();
    let mut guard = 0;
    while guard <= model.nodes.len() {
        let node = &model.nodes[idx];
        names.push(node.name.as_str());
        match node.parent {
            Some(p) if p < model.nodes.len() && p != idx => idx = p,
            _ => break,
        }
        guard += 1;
    }
    names
}

/// Black backs and live numbers for the dash windows, placed as in 1999 preview shots of the
/// cockpit. The shipped cvpitdef.sbx leaves the windows open.
fn spawn_cockpit_readouts(
    commands: &mut Commands,
    vpit: Entity,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    let mut unlit = |color: Color, image: Option<Handle<Image>>| {
        materials.add(StandardMaterial {
            base_color: color,
            alpha_mode: if image.is_some() {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            },
            base_color_texture: image,
            unlit: true,
            fog_enabled: false,
            ..default()
        })
    };
    // Facing the driver, who looks along +Z with +X on the left.
    let at = |x: f32, y: f32, z: f32| {
        Transform::from_xyz(x, y, z).with_rotation(Quat::from_rotation_y(std::f32::consts::PI))
    };
    commands.spawn((
        Mesh3d(meshes.add(Rectangle::new(0.815, 0.137))),
        MeshMaterial3d(unlit(Color::BLACK, None)),
        at(0.5175, 1.5235, 1.206),
        ChildOf(vpit),
    ));
    commands.spawn((
        VehicleCockpitReadout {
            kind: CockpitReadoutKind::Internal,
            digits: std::sync::Arc::from([]),
        },
        Mesh3d(meshes.add(Rectangle::new(crate::COCKPIT_BAR_WIDTH, 0.032))),
        MeshMaterial3d({
            let bar = textures
                .load("life_bar.bmp", TextureRole::Prop, vfs, images)
                .map(|(h, _)| h);
            unlit(Color::srgb(0.95, 0.85, 0.14), bar)
        }),
        // 3 mm in front of the green bar it lies on (1.2017). Any closer and the two flicker,
        // as positions far from the map's origin are rounded to about 0.1 mm.
        at(0.546, 1.613, 1.1985),
        Visibility::Hidden,
        ChildOf(vpit),
    ));

    let digits: std::sync::Arc<[_]> = (0..10)
        .filter_map(|d| {
            let name = format!("zlogtfn{d}.tga");
            let (image, _) = textures.load(&name, TextureRole::Prop, vfs, images)?;
            Some(unlit(Color::WHITE, Some(image)))
        })
        .collect();
    if digits.len() == 10 {
        let quad = meshes.add(Rectangle::new(0.034, 0.034));
        let places = [
            (CockpitReadoutKind::Mph(2), 0.888),
            (CockpitReadoutKind::Mph(1), 0.858),
            (CockpitReadoutKind::Mph(0), 0.828),
            (CockpitReadoutKind::Rpm(1), 0.695),
            (CockpitReadoutKind::Rpm(0), 0.665),
        ];
        for (kind, x) in places {
            commands.spawn((
                VehicleCockpitReadout {
                    kind,
                    digits: digits.clone(),
                },
                Mesh3d(quad.clone()),
                MeshMaterial3d(digits[0].clone()),
                at(x, 1.566, 1.2),
                Visibility::Hidden,
                ChildOf(vpit),
            ));
        }
    } else {
        warn!("cockpit speed and RPM digits are missing");
    }
    let Some(sheet) = vfs
        .read_bytes("wpnicon2.bmp")
        .ok()
        .and_then(|b| decode_bmp(&b).ok())
    else {
        warn!("cannot read wpnicon2.bmp: the cockpit gauges have no labels");
        return;
    };
    for ([x0, y0, w, h], x, y) in [
        ([65usize, 101usize, 28usize, 11usize], 0.873, 1.535),
        ([65, 116, 23, 10], 0.68, 1.535),
        ([91, 116, 25, 10], 0.625, 1.566),
    ] {
        let mut rgba = Vec::with_capacity(w * h * 4);
        for row in y0..y0 + h {
            let from = (row * sheet.width as usize + x0) * 4;
            let Some(px) = sheet.rgba8.get(from..from + w * 4) else {
                warn!("wpnicon2.bmp is too small for the cockpit gauge labels");
                return;
            };
            for p in px.chunks_exact(4) {
                rgba.extend([255, 255, 255, p[0].max(p[1]).max(p[2])]);
            }
        }
        let image = images.add(Image::new(
            Extent3d {
                width: w as u32,
                height: h as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ));
        commands.spawn((
            Mesh3d(meshes.add(Rectangle::new(w as f32 * 0.0015, h as f32 * 0.0015))),
            MeshMaterial3d(unlit(Color::WHITE, Some(image))),
            at(x, y, 1.2),
            ChildOf(vpit),
        ));
    }
}

pub fn find_vpit_handle(model: &SbxModel) -> Option<usize> {
    model
        .nodes
        .iter()
        .position(|n| n.name.to_ascii_lowercase().starts_with("h_vpithandle"))
}

/// Size of everything hung around the driver's eye in the interior view. Shrunk about the eye it
/// looks the same, but lies nearer than low bonnets and dashboards that would poke through it.
pub const COCKPIT_SHRINK: f32 = 0.4;
/// The driver's eye in cvpitdef.sbx, before the car scales it.
const COCKPIT_EYE: Vec3 = Vec3::new(0.593_208, 1.823_865, 0.406_08);

/// Places the cockpit so its eye is at the car's `H_POV`. The handle does that by itself on most
/// cars, but the two small 800cc cars never had theirs set and three others are 6-8 cm off.
fn cockpit_transform(body: &SbxModel) -> Transform {
    let mut tf = find_vpit_handle(body)
        .map(|i| safe_transform_from_mat4(body.world_transform(i)))
        .unwrap_or_default();
    let Some(pov) = body
        .find_node("H_POV")
        .map(|i| body.world_transform(i).w_axis.truncate())
    else {
        return tf;
    };
    if tf.transform_point(COCKPIT_EYE).distance(pov) > 0.15 {
        tf.scale = Vec3::splat(pov.x / COCKPIT_EYE.x);
    }
    tf.translation += pov - tf.transform_point(COCKPIT_EYE);
    tf
}

/// Pure CPU compositor for `cvpitdef.sbx` `G_weapons` (128x128 `zsoctwea.bmp` base).
/// Blits weapon icons (`wpnicon1/2.bmp` 64x16 cells), selected cyan lamp, green ammo bars,
/// and special icons (`shldicon.bmp` 64x24 cells) into exact retail texel rectangles.
#[allow(clippy::too_many_arguments)]
pub fn composite_cockpit_weapons_panel(
    dst: &mut [u8],
    base_128: &[u8],
    weapon_icons: &std::collections::HashMap<u8, (Vec<u8>, usize, usize)>,
    special_icons: &std::collections::HashMap<u8, (Vec<u8>, usize, usize)>,
    weapons: &[(u8, bool, f32)],
    specials: &[(u8, bool, f32)],
) {
    const W: usize = 128;
    const H: usize = 128;
    if dst.len() < W * H * 4 {
        return;
    }
    if base_128.len() >= W * H * 4 {
        dst[..W * H * 4].copy_from_slice(&base_128[..W * H * 4]);
    } else {
        for px in dst[..W * H * 4].as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[24, 24, 28, 255]);
        }
    }

    let put_px = |buf: &mut [u8], x: usize, y: usize, rgb: [u8; 3]| {
        if x < W && y < H {
            let i = (y * W + x) * 4;
            buf[i] = rgb[0];
            buf[i + 1] = rgb[1];
            buf[i + 2] = rgb[2];
            buf[i + 3] = 255;
        }
    };

    const WPN_ROWS: [(usize, usize); 6] =
        [(6, 21), (24, 39), (42, 57), (60, 75), (88, 103), (106, 121)];
    for (row_idx, &(icon_key, selected, ammo_frac)) in weapons.iter().take(6).enumerate() {
        let (y0, y1) = WPN_ROWS[row_idx];
        let y_mid = (y0 + y1) / 2;
        // Cyan selection lamp at x=13, row middle
        let lamp_rgb = if selected {
            [32, 245, 255]
        } else {
            [18, 52, 62]
        };
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                if dx * dx + dy * dy <= 5 {
                    let lx = (13i32 + dx).max(0) as usize;
                    let ly = (y_mid as i32 + dy).max(0) as usize;
                    put_px(dst, lx, ly, lamp_rgb);
                }
            }
        }
        // Weapon icon window x=19..68
        let bg_rgb = if selected {
            [168, 24, 22]
        } else {
            [102, 16, 16]
        };
        for y in y0..=y1 {
            for x in 19..=68 {
                put_px(dst, x, y, bg_rgb);
            }
        }
        if let Some((icon_rgba, iw, ih)) = weapon_icons.get(&icon_key) {
            let dw = 50usize;
            let dh = (y1 - y0 + 1).max(1);
            for dy in 0..dh {
                let sy = (dy * *ih) / dh;
                for dx in 0..dw {
                    let sx = (dx * *iw) / dw;
                    let si = (sy * *iw + sx) * 4;
                    if si + 3 < icon_rgba.len() {
                        let a = icon_rgba[si + 3] as f32 / 255.0;
                        if a > 0.25 {
                            let lum = (icon_rgba[si] as f32 * 0.35
                                + icon_rgba[si + 1] as f32 * 0.45
                                + icon_rgba[si + 2] as f32 * 0.20)
                                / 255.0;
                            let boost = if selected { 1.25 } else { 0.92 };
                            let r = (255.0 * (0.45 + 0.55 * lum) * boost).min(255.0) as u8;
                            let g = (72.0 * lum * boost).min(255.0) as u8;
                            let b = (56.0 * lum * boost).min(255.0) as u8;
                            put_px(dst, 19 + dx, y0 + dy, [r, g, b]);
                        }
                    }
                }
            }
        }
        // Green ammo box x=72..82
        let fill_h = ((y1 - y0 + 1) as f32 * ammo_frac.clamp(0.0, 1.0)).round() as usize;
        let fill_top = y1.saturating_sub(fill_h.saturating_sub(1));
        for y in y0..=y1 {
            let rgb = if fill_h > 0 && y >= fill_top {
                if ammo_frac > 0.25 {
                    [58, 224, 72]
                } else {
                    [235, 64, 48]
                }
            } else {
                [18, 34, 22]
            };
            for x in 72..=82 {
                put_px(dst, x, y, rgb);
            }
        }
    }

    const SPEC_ROWS: [(usize, usize); 6] =
        [(10, 20), (24, 34), (38, 48), (52, 62), (66, 76), (80, 90)];
    for (row_idx, &(spec_key, selected, ammo_frac)) in specials.iter().take(6).enumerate() {
        let (y0, y1) = SPEC_ROWS[row_idx];
        let bg_rgb = if selected {
            [218, 122, 24]
        } else {
            [132, 64, 16]
        };
        for y in y0..=y1 {
            for x in 103..=119 {
                put_px(dst, x, y, bg_rgb);
            }
        }
        if let Some((icon_rgba, iw, ih)) = special_icons.get(&spec_key) {
            let dw = 17usize;
            let dh = (y1 - y0 + 1).max(1);
            for dy in 0..dh {
                let sy = (dy * *ih) / dh;
                for dx in 0..dw {
                    let sx = (dx * *iw) / dw;
                    let si = (sy * *iw + sx) * 4;
                    if si + 3 < icon_rgba.len() && icon_rgba[si + 3] > 64 {
                        let boost = if selected { 1.2 } else { 0.88 };
                        put_px(
                            dst,
                            103 + dx,
                            y0 + dy,
                            [
                                (icon_rgba[si] as f32 * boost).min(255.0) as u8,
                                (icon_rgba[si + 1] as f32 * boost).min(255.0) as u8,
                                (icon_rgba[si + 2] as f32 * boost).min(255.0) as u8,
                            ],
                        );
                    }
                }
            }
        }
        // Special ammo sliver x=121..124
        let fill_h = ((y1 - y0 + 1) as f32 * ammo_frac.clamp(0.0, 1.0)).round() as usize;
        let fill_top = y1.saturating_sub(fill_h.saturating_sub(1));
        for y in y0..=y1 {
            let rgb = if fill_h > 0 && y >= fill_top {
                [80, 232, 88]
            } else {
                [24, 38, 24]
            };
            for x in 121..=124 {
                put_px(dst, x, y, rgb);
            }
        }
    }
}

/// The windscreen of `cvpitdef.sbx`: `vp_wndsh.tga` (64x64) with a `splat1.tga` (16x16) at every
/// mark, given as column, row and lost alpha (0x1017d6b0). Paint replaces the colour below it and
/// adds its alpha.
pub fn composite_cockpit_windshield(
    dst: &mut [u8],
    base_64: &[u8],
    splat_16: &[u8],
    marks: impl IntoIterator<Item = [u8; 3]>,
) {
    const W: usize = 64;
    const SIZE: usize = 16;
    let (glass, _) = dst.as_chunks_mut::<4>();
    if glass.len() < W * W {
        return;
    }
    let (base, _) = base_64.as_chunks::<4>();
    if base.len() >= W * W {
        glass[..W * W].copy_from_slice(&base[..W * W]);
    } else {
        glass[..W * W].fill([18, 26, 30, 36]);
    }
    let (splat, _) = splat_16.as_chunks::<4>();
    if splat.len() < SIZE * SIZE {
        return;
    }
    for [left, top, lost] in marks {
        for (n, &[r, g, b, a]) in splat[..SIZE * SIZE].iter().enumerate() {
            let (x, y) = (usize::from(left) + n % SIZE, usize::from(top) + n / SIZE);
            let a = a.saturating_sub(lost);
            if a == 0 || x >= W || y >= W {
                continue;
            }
            let under = &mut glass[y * W + x];
            if under[3] < 255 {
                *under = [r, g, b, under[3].saturating_add(a)];
            }
        }
    }
}

/// Pure CPU compositor for `cvpitdef.sbx` `G_Radar` (64x64 `zr8dt001.tga` base + rotating sweep + blips).
/// Horizontally mirrors blips because `G_Radar` UVs run `u=1` at model `+x` (screen-left).
pub fn composite_cockpit_radar_panel(
    dst: &mut [u8],
    base_64: &[u8],
    sweep_angle: Option<f32>,
    blips: &[(f32, f32, [u8; 3], Option<[u8; 3]>)],
) {
    const W: usize = 64;
    const H: usize = 64;
    if dst.len() < W * H * 4 {
        return;
    }
    // The cockpit shows the whole picture, grey frame and screws too. Its alpha is for the HUD.
    for y in 0..H {
        for x in 0..W {
            let i = (y * W + x) * 4;
            let mut r = 6.0_f32;
            let mut g = 18.0_f32;
            let mut b = 8.0_f32;
            if i + 3 < base_64.len() {
                [r, g, b] = [0, 1, 2].map(|c| base_64[i + c] as f32);
            }
            // Rotating radar sweep wedge (DLL 0x1014dc2a / 0x1014dd29)
            let dx = (W as f32 * 0.5) - (x as f32 + 0.5); // flipped u=1 at screen-left
            let dy = (H as f32 * 0.5) - (y as f32 + 0.5);
            let dist = (dx * dx + dy * dy).sqrt();
            if let Some(sweep_angle) = sweep_angle
                && dist <= 29.0
                && dist > 1.5
            {
                let ang = dx.atan2(dy);
                let mut diff = (sweep_angle - ang).rem_euclid(std::f32::consts::TAU);
                if diff < 0.0 {
                    diff += std::f32::consts::TAU;
                }
                if diff < 0.78 {
                    let glow = (1.0 - diff / 0.78).powi(2) * 0.65;
                    g = (g + glow * 170.0).min(255.0);
                    r = (r + glow * 40.0).min(255.0);
                }
            }
            dst[i] = r.clamp(0.0, 255.0) as u8;
            dst[i + 1] = g.clamp(0.0, 255.0) as u8;
            dst[i + 2] = b.clamp(0.0, 255.0) as u8;
            dst[i + 3] = 255;
        }
    }

    let put_px = |buf: &mut [u8], x: i32, y: i32, rgb: [u8; 3]| {
        if (0..W as i32).contains(&x) && (0..H as i32).contains(&y) {
            let i = (y as usize * W + x as usize) * 4;
            buf[i] = rgb[0];
            buf[i + 1] = rgb[1];
            buf[i + 2] = rgb[2];
            buf[i + 3] = 255;
        }
    };

    // Heading-up contacts (rel_x right -> u decreases because u=1 is screen-left)
    for &(rel_x, rel_z, rgb, frame) in blips {
        let px = (32.0 - rel_x * 27.0).round() as i32;
        let py = (32.0 - rel_z * 27.0).round() as i32;
        if let Some(frame) = frame {
            for d in -2..=2 {
                put_px(dst, px + d, py - 2, frame);
                put_px(dst, px + d, py + 2, frame);
                put_px(dst, px - 2, py + d, frame);
                put_px(dst, px + 2, py + d, frame);
            }
        }
        for dy in -1..=1 {
            for dx in -1..=1 {
                put_px(dst, px + dx, py + dy, rgb);
            }
        }
    }
}

pub fn update_cockpit_gauge_mesh(mesh: &mut Mesh, x_left: f32, x_right: f32, frac: f32) {
    let f = frac.clamp(0.0, 1.0);
    // Never quite closed: the moving edge is told from the fixed one by its place.
    let target_x = x_left + (x_right - x_left) * f.max(0.002);
    let still = (x_left - x_right).abs() * 0.001;
    let moving_indices: Vec<usize> = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) => pos
            .iter()
            .enumerate()
            .filter_map(|(i, p)| ((p[0] - x_left).abs() > still).then_some(i))
            .collect(),
        _ => return,
    };
    if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_POSITION)
    {
        for &i in &moving_indices {
            if let Some(p) = pos.get_mut(i) {
                p[0] = target_x;
            }
        }
    }
    if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_UV_0)
    {
        for &i in &moving_indices {
            if let Some(uv) = uvs.get_mut(i) {
                uv[0] = f;
            }
        }
    }
}

fn is_chunk_node_name(name: &str) -> bool {
    name.eq_ignore_ascii_case("H_CHUNK") || name.eq_ignore_ascii_case("H_CHUNKS")
}

pub fn should_render_node(model: &SbxModel, node_idx: usize, lod: ModelLod) -> bool {
    if model.nodes[node_idx].mesh.is_none() {
        return false;
    }
    if lod == ModelLod::All {
        return true;
    }

    let ancestors = ancestor_names(model, node_idx);
    let has_anc = |target: &str| ancestors.iter().any(|n| n.eq_ignore_ascii_case(target));
    let has_lod1 = model.find_node("H_LOD1").is_some();

    match lod {
        ModelLod::Wheel { left } => {
            // The wheel SBX contains both mirrored variants at the same origin.
            let other = if left { "H_RIGHT" } else { "H_LEFT" };
            !has_anc(other) && should_render_node(model, node_idx, ModelLod::Lod1)
        }
        ModelLod::Lod1 => {
            if has_anc("H_HULK")
                || ancestors.iter().any(|n| is_chunk_node_name(n))
                || has_anc("H_DAMAGE")
                || has_anc("H_DEAD")
                || has_anc("H_DEATH")
                || has_anc("H_ANIM")
                || has_anc("H_VPIT")
                || has_anc("H_POV")
                || has_anc("H_LIGHTS")
                || has_anc("H_COLL")
                || has_anc("H_LGTC")
            {
                return false;
            }
            if has_lod1 && (has_anc("H_LOD2") || has_anc("H_LOD3")) {
                return false;
            }
            true
        }
        ModelLod::Lod2 => {
            if model.find_node("H_LOD2").is_some() {
                has_anc("H_LOD2")
            } else {
                should_render_node(model, node_idx, ModelLod::Lod1)
            }
        }
        ModelLod::Lod3 => {
            if model.find_node("H_LOD3").is_some() {
                has_anc("H_LOD3")
            } else {
                should_render_node(model, node_idx, ModelLod::Lod1)
            }
        }
        ModelLod::Hulk => {
            if model.find_node("H_HULK").is_some() {
                has_anc("H_HULK")
            } else {
                true
            }
        }
        ModelLod::VpitHood => (has_anc("H_VPIT") || has_anc("H_POV")) && !has_anc("H_COLL"),
        ModelLod::Dead => {
            if !has_anc("H_DEAD") {
                return false;
            }
            let has_dead_lod1 = model.find_node("H_LOD1ALT").is_some()
                || model.nodes.iter().enumerate().any(|(i, n)| {
                    n.name.eq_ignore_ascii_case("H_LOD1")
                        && ancestor_names(model, i)
                            .iter()
                            .any(|a| a.eq_ignore_ascii_case("H_DEAD"))
                });
            if has_dead_lod1
                && (has_anc("H_LOD2")
                    || has_anc("H_LOD3")
                    || has_anc("H_LOD2ALT")
                    || has_anc("H_LOD3ALT"))
            {
                return false;
            }
            true
        }
        ModelLod::Collapse => has_anc("H_ANIM"),
        ModelLod::All => !has_anc("H_COLL") && !has_anc("H_LIGHTS") && !has_anc("H_LGTC"),
        ModelLod::WeaponInternal => {
            if has_anc("H_COLL") || has_anc("H_LIGHTS") || has_anc("H_LGTC") {
                return false;
            }
            let has_internal = model
                .nodes
                .iter()
                .any(|n| n.name.eq_ignore_ascii_case("H_INTERNAL"));
            if has_internal {
                has_anc("H_INTERNAL")
            } else {
                !has_anc("H_TURRET")
                    && !has_anc("H_TURRETED")
                    && !has_anc("H_SIDE")
                    && !has_anc("H_TOP")
            }
        }
        ModelLod::Bumper { left } => has_anc(if left { "H_BUMPERL" } else { "H_BUMPERR" }),
        ModelLod::WeaponTop => {
            if has_anc("H_COLL") || has_anc("H_LIGHTS") || has_anc("H_LGTC") {
                return false;
            }
            let has_top = model
                .nodes
                .iter()
                .any(|n| n.name.eq_ignore_ascii_case("H_TOP"));
            if has_top {
                has_anc("H_TOP")
            } else {
                !has_anc("H_TURRET") && !has_anc("H_TURRETED") && !has_anc("H_SIDE")
            }
        }
        ModelLod::WeaponTurret => {
            if has_anc("H_COLL") || has_anc("H_LIGHTS") || has_anc("H_LGTC") {
                return false;
            }
            let has_tur = model.nodes.iter().any(|n| {
                n.name.eq_ignore_ascii_case("H_TURRET") || n.name.eq_ignore_ascii_case("H_TURRETED")
            });
            if has_tur {
                has_anc("H_TURRET") || has_anc("H_TURRETED")
            } else {
                !has_anc("H_SIDE") && !has_anc("H_INTERNAL")
            }
        }
    }
}

pub fn safe_transform_from_mat4(mat: Mat4) -> Transform {
    let mut x = mat.x_axis.truncate();
    let mut y = mat.y_axis.truncate();
    let mut z = mat.z_axis.truncate();
    let t = mat.w_axis.truncate();

    let sx = x.length();
    let sy = y.length();
    let sz = z.length();

    if !t.is_finite()
        || sx < 1e-5
        || sy < 1e-5
        || sz < 1e-5
        || !sx.is_finite()
        || !sy.is_finite()
        || !sz.is_finite()
    {
        return Transform::from_translation(if t.is_finite() { t } else { Vec3::ZERO });
    }

    x /= sx;
    y = (y - x * y.dot(x)).normalize_or(Vec3::Y);
    let cross = x.cross(y);
    let handed = if cross.dot(z) < 0.0 { -1.0 } else { 1.0 };
    z = cross.normalize_or(Vec3::Z);

    let rot = Quat::from_mat3(&Mat3::from_cols(x, y, z));
    let scale = Vec3::new(sx, sy, sz * handed);
    Transform {
        translation: t,
        rotation: if rot.is_finite() { rot } else { Quat::IDENTITY },
        scale,
    }
}

/// Version 9 models store a color for every corner of every face, in the order of their
/// texture points. By vertex, the red lamps of the sewers landed on other walls.
fn corner_color(mesh: &SbxMesh, vertex: usize, uv: usize) -> [u8; 3] {
    let by_vertex = mesh.vertex_colors.len() == mesh.vertices.len();
    let at = if by_vertex { vertex } else { uv };
    mesh.vertex_colors.get(at).copied().unwrap_or([255; 3])
}

fn build_submesh_with_usage(
    mesh: &SbxMesh,
    faces: &[(usize, &SbxFace)],
    usage: RenderAssetUsages,
) -> Option<Mesh> {
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(faces.len() * 3);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(faces.len() * 3);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(faces.len() * 3);
    let use_colors = !mesh.vertex_colors.is_empty();
    let mut colors: Vec<[f32; 4]> = if use_colors {
        Vec::with_capacity(faces.len() * 3)
    } else {
        Vec::new()
    };

    for &(_, face) in faces {
        for corner in 0..3 {
            let vi = face.vertex_indices[corner] as usize;
            let ni = face.normal_indices[corner] as usize;
            let uvi = face.uv_indices[corner] as usize;
            let Some(&pos) = mesh.vertices.get(vi) else {
                continue;
            };
            let norm = mesh
                .normals
                .get(ni)
                .copied()
                .map(|n| Vec3::from_array(n).normalize_or(Vec3::Y).to_array())
                .unwrap_or([0.0, 1.0, 0.0]);
            let uv = mesh.uvs.get(uvi).copied().unwrap_or([0.0, 0.0]);
            positions.push(pos);
            normals.push(norm);
            uvs.push(uv);
            if use_colors {
                let c = corner_color(mesh, vi, uvi);
                colors.push([
                    c[0] as f32 / 255.0,
                    c[1] as f32 / 255.0,
                    c[2] as f32 / 255.0,
                    1.0,
                ]);
            }
        }
    }

    if positions.len() < 3 {
        return None;
    }

    let mut tangents: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, 1.0]; positions.len()];
    for tri in (0..positions.len()).step_by(3) {
        if tri + 2 >= positions.len() {
            break;
        }
        let p0 = Vec3::from_array(positions[tri]);
        let p1 = Vec3::from_array(positions[tri + 1]);
        let p2 = Vec3::from_array(positions[tri + 2]);
        let uv0 = Vec2::from_array(uvs[tri]);
        let uv1 = Vec2::from_array(uvs[tri + 1]);
        let uv2 = Vec2::from_array(uvs[tri + 2]);
        let e1 = p1 - p0;
        let e2 = p2 - p0;
        let duv1 = uv1 - uv0;
        let duv2 = uv2 - uv0;
        let det = duv1.x * duv2.y - duv1.y * duv2.x;
        let raw_t = if det.abs() > 1e-6 {
            (e1 * duv2.y - e2 * duv1.y) / det
        } else {
            Vec3::X
        };
        let raw_b = if det.abs() > 1e-6 {
            (e2 * duv1.x - e1 * duv2.x) / det
        } else {
            Vec3::Z
        };
        for k in 0..3 {
            let n = Vec3::from_array(normals[tri + k]).normalize_or(Vec3::Y);
            let t = (raw_t - n * n.dot(raw_t)).normalize_or_zero();
            let t = if t.length_squared() > 0.25 {
                t
            } else {
                let fb = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                (fb - n * n.dot(fb)).normalize_or(Vec3::X)
            };
            let w = if n.cross(t).dot(raw_b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            tangents[tri + k] = [t.x, t.y, t.z, w];
        }
    }

    let indices: Vec<u32> = (0..positions.len() as u32).collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, usage)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_indices(Indices::U32(indices));

    if use_colors && colors.len() == out.count_vertices() {
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    Some(out)
}

/// Strips optional `ATTRIBUTE_COLOR` when hardware ray tracing (`bevy_solari`) is active so
/// every SBX mesh strictly matches the 48-byte `[POSITION, NORMAL, UV_0, TANGENT]` BLAS layout.
fn prepare_mesh_for_rt(mut mesh: Mesh, hardware_raytracing: bool) -> Mesh {
    if hardware_raytracing {
        mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
    }
    mesh
}

fn body_triangles(nodes: &StaticNodeFaces<'_>) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for (at, mesh, faces) in nodes {
        let order = if at.determinant() < 0.0 {
            [0, 2, 1]
        } else {
            [0, 1, 2]
        };
        for face in faces {
            let corner = |i: usize| mesh.vertices.get(face.vertex_indices[i] as usize);
            if let [Some(a), Some(b), Some(c)] = order.map(corner) {
                out.push([a, b, c].map(|v| at.transform_point3(Vec3::from_array(*v))));
            }
        }
    }
    out
}

/// Every triangle carries one corner of the whole picture.
fn shock_skin_mesh(faces: &[[Vec3; 3]]) -> Mesh {
    let positions = faces.as_flattened().to_vec();
    let count = positions.len();
    let uvs: Vec<[f32; 2]> = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]].repeat(count / 3);
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![Vec3::Y; count])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
}

fn build_submesh(mesh: &SbxMesh, faces: &[(usize, &SbxFace)]) -> Option<Mesh> {
    build_submesh_with_usage(mesh, faces, RenderAssetUsages::RENDER_WORLD)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubdivisionMode {
    /// Smooths across all edges (including 90° corners) so boxy 1999 pedestrian heads, limbs,
    /// and octagonal wheels curve into genuinely round organic silhouettes with zero joint shrinkage.
    Organic,
    /// Smooths across curved joins (< 48°) while keeping sharp architectural/door/bumper creases crisp.
    CreaseAware,
}

fn quantize_pos(p: Vec3) -> (i32, i32, i32) {
    (
        (p.x * 500.0).round() as i32,
        (p.y * 500.0).round() as i32,
        (p.z * 500.0).round() as i32,
    )
}

/// Curved PN-Triangle (Vlachos et al. 2001) mesh tessellation for Enhanced Graphics v4.
/// Welds coincident positions across UV seams to compute smooth/crease-aware normals, lifts each
/// triangle onto a cubic Bézier surface patch, and subdivides it into `level * level` sub-triangles
/// with interpolated UVs, colors, smooth normals, and orthonormal tangents.
pub fn build_submesh_subdivided(
    mesh: &SbxMesh,
    faces: &[(usize, &SbxFace)],
    mode: SubdivisionMode,
    level: usize,
    usage: RenderAssetUsages,
) -> Option<Mesh> {
    let n = level.clamp(1, 4);
    if n <= 1 || faces.is_empty() {
        return build_submesh_with_usage(mesh, faces, usage);
    }

    // 1. Collect area-weighted face normals across the whole SBX node mesh (not just one material)
    // so multi-material seams stay crack-free!
    let mut face_normals: Vec<Vec3> = Vec::with_capacity(mesh.faces.len());
    let mut pos_incidents: std::collections::HashMap<(i32, i32, i32), Vec<Vec3>> =
        std::collections::HashMap::new();
    for f in &mesh.faces {
        let (Some(&a), Some(&b), Some(&c)) = (
            mesh.vertices.get(f.vertex_indices[0] as usize),
            mesh.vertices.get(f.vertex_indices[1] as usize),
            mesh.vertices.get(f.vertex_indices[2] as usize),
        ) else {
            face_normals.push(Vec3::Y);
            continue;
        };
        let va = Vec3::from_array(a);
        let vb = Vec3::from_array(b);
        let vc = Vec3::from_array(c);
        let raw = (vb - va).cross(vc - va);
        let fn_unit = raw.normalize_or(Vec3::Y);
        face_normals.push(fn_unit);
        for v in [va, vb, vc] {
            pos_incidents.entry(quantize_pos(v)).or_default().push(raw);
        }
    }

    let crease_cos = 48.0_f32.to_radians().cos();
    let smooth_normal_for = |p: Vec3, ref_fn: Vec3| -> Vec3 {
        let Some(list) = pos_incidents.get(&quantize_pos(p)) else {
            return ref_fn;
        };
        let mut acc = Vec3::ZERO;
        for &raw in list {
            let unit = raw.normalize_or(ref_fn);
            match mode {
                SubdivisionMode::Organic => acc += raw,
                SubdivisionMode::CreaseAware => {
                    if unit.dot(ref_fn) >= crease_cos {
                        acc += raw;
                    }
                }
            }
        }
        acc.normalize_or(ref_fn)
    };

    let use_colors = !mesh.vertex_colors.is_empty();
    let total_tris = faces.len() * n * n;
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(total_tris * 3);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(total_tris * 3);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(total_tris * 3);
    let mut colors: Vec<[f32; 4]> = if use_colors {
        Vec::with_capacity(total_tris * 3)
    } else {
        Vec::new()
    };

    // Project edge control point onto the tangent plane of `p` with normal `np`, scaled gently
    // so curved organic limbs look round without ballooning past silhouette bounds.
    let proj_weight = match mode {
        SubdivisionMode::Organic => 0.92_f32,
        SubdivisionMode::CreaseAware => 0.78_f32,
    };
    let project_ctrl = |p: Vec3, q: Vec3, np: Vec3| -> Vec3 {
        let w = (q - p).dot(np) * proj_weight;
        (2.0 * p + q - w * np) / 3.0
    };

    let inv_n = 1.0 / n as f32;
    let mut grid_pos = Vec::with_capacity((n + 1) * (n + 2) / 2);
    let mut grid_nrm = Vec::with_capacity((n + 1) * (n + 2) / 2);
    let mut grid_uv = Vec::with_capacity((n + 1) * (n + 2) / 2);
    let mut grid_col = Vec::with_capacity((n + 1) * (n + 2) / 2);

    for &(fi, face) in faces {
        let (Some(&p0a), Some(&p1a), Some(&p2a)) = (
            mesh.vertices.get(face.vertex_indices[0] as usize),
            mesh.vertices.get(face.vertex_indices[1] as usize),
            mesh.vertices.get(face.vertex_indices[2] as usize),
        ) else {
            continue;
        };
        let p0 = Vec3::from_array(p0a);
        let p1 = Vec3::from_array(p1a);
        let p2 = Vec3::from_array(p2a);
        let ref_fn = face_normals.get(fi).copied().unwrap_or(Vec3::Y);
        let n0 = smooth_normal_for(p0, ref_fn);
        let n1 = smooth_normal_for(p1, ref_fn);
        let n2 = smooth_normal_for(p2, ref_fn);

        let uv0 = Vec2::from_array(
            mesh.uvs
                .get(face.uv_indices[0] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]),
        );
        let uv1 = Vec2::from_array(
            mesh.uvs
                .get(face.uv_indices[1] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]),
        );
        let uv2 = Vec2::from_array(
            mesh.uvs
                .get(face.uv_indices[2] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]),
        );

        let col_of = |corner: usize| -> Vec4 {
            let c = corner_color(
                mesh,
                face.vertex_indices[corner] as usize,
                face.uv_indices[corner] as usize,
            );
            Vec4::new(
                c[0] as f32 / 255.0,
                c[1] as f32 / 255.0,
                c[2] as f32 / 255.0,
                1.0,
            )
        };
        let c0 = col_of(0);
        let c1 = col_of(1);
        let c2 = col_of(2);

        // Cubic Bézier PN-Triangle control points
        let b300 = p0;
        let b030 = p1;
        let b003 = p2;
        let b210 = project_ctrl(p0, p1, n0);
        let b120 = project_ctrl(p1, p0, n1);
        let b021 = project_ctrl(p1, p2, n1);
        let b012 = project_ctrl(p2, p1, n2);
        let b102 = project_ctrl(p2, p0, n2);
        let b201 = project_ctrl(p0, p2, n0);
        let e = (b210 + b120 + b021 + b012 + b102 + b201) / 6.0;
        let v = (p0 + p1 + p2) / 3.0;
        let b111 = e + (e - v) * 0.5;

        // Quadratic Bézier normal control points
        let edge_nrm = |pa: Vec3, pb: Vec3, na: Vec3, nb: Vec3| -> Vec3 {
            let d = pb - pa;
            let len_sq = d.length_squared();
            if len_sq < 1e-8 {
                return (na + nb).normalize_or(ref_fn);
            }
            let v12 = 2.0 * d.dot(na + nb) / len_sq;
            (na + nb - v12 * d).normalize_or(ref_fn)
        };
        let n110 = edge_nrm(p0, p1, n0, n1);
        let n011 = edge_nrm(p1, p2, n1, n2);
        let n101 = edge_nrm(p2, p0, n2, n0);

        // Evaluate triangular barycentric grid (row i = 0..=n, col j = 0..=n-i)
        grid_pos.clear();
        grid_nrm.clear();
        grid_uv.clear();
        grid_col.clear();
        for i in 0..=n {
            for j in 0..=(n - i) {
                let k = n - i - j;
                let w = i as f32 * inv_n; // p0 weight
                let u = j as f32 * inv_n; // p1 weight
                let vv = k as f32 * inv_n; // p2 weight

                let pos = b300 * (w * w * w)
                    + b030 * (u * u * u)
                    + b003 * (vv * vv * vv)
                    + b210 * (3.0 * w * w * u)
                    + b120 * (3.0 * w * u * u)
                    + b201 * (3.0 * w * w * vv)
                    + b021 * (3.0 * u * u * vv)
                    + b102 * (3.0 * w * vv * vv)
                    + b012 * (3.0 * u * vv * vv)
                    + b111 * (6.0 * w * u * vv);
                let nrm = (n0 * (w * w)
                    + n1 * (u * u)
                    + n2 * (vv * vv)
                    + n110 * (2.0 * w * u)
                    + n011 * (2.0 * u * vv)
                    + n101 * (2.0 * w * vv))
                    .normalize_or(ref_fn);
                let uv = uv0 * w + uv1 * u + uv2 * vv;
                grid_pos.push(pos.to_array());
                grid_nrm.push(nrm.to_array());
                grid_uv.push(uv.to_array());
                if use_colors {
                    grid_col.push((c0 * w + c1 * u + c2 * vv).to_array());
                }
            }
        }

        let row_start = |r: usize| -> usize { r * (n + 1) - r * r.saturating_sub(1) / 2 };
        let mut push_tri = |a: usize, b: usize, c: usize| {
            for idx in [a, b, c] {
                positions.push(grid_pos[idx]);
                normals.push(grid_nrm[idx]);
                uvs.push(grid_uv[idx]);
                if use_colors {
                    colors.push(grid_col[idx]);
                }
            }
        };
        for i in 0..n {
            let r0 = row_start(i);
            let r1 = row_start(i + 1);
            let cols = n - i;
            for j in 0..cols {
                // Keep exact original winding: (w, u, v) = (i, j, n-i-j) -> p0 is at i=n, p1 at j=n, p2 at (0,0)
                // Verify triangle (p0, p1, p2) = ((n,0), (0,n), (0,0)):
                // For n=1: r0=0 -> (0,0)=p2 [idx 0], (0,1)=p1 [idx 1]; r1=2 -> (1,0)=p0 [idx 2].
                // Original winding is (p0, p1, p2) = (r1+0, r0+1, r0+0).
                push_tri(r1 + j, r0 + j + 1, r0 + j);
                if j + 1 < cols {
                    push_tri(r1 + j, r1 + j + 1, r0 + j + 1);
                }
            }
        }
    }

    if positions.len() < 3 {
        return None;
    }

    let mut tangents: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, 1.0]; positions.len()];
    for tri in (0..positions.len()).step_by(3) {
        if tri + 2 >= positions.len() {
            break;
        }
        let p0 = Vec3::from_array(positions[tri]);
        let p1 = Vec3::from_array(positions[tri + 1]);
        let p2 = Vec3::from_array(positions[tri + 2]);
        let uv0 = Vec2::from_array(uvs[tri]);
        let uv1 = Vec2::from_array(uvs[tri + 1]);
        let uv2 = Vec2::from_array(uvs[tri + 2]);
        let e1 = p1 - p0;
        let e2 = p2 - p0;
        let duv1 = uv1 - uv0;
        let duv2 = uv2 - uv0;
        let det = duv1.x * duv2.y - duv1.y * duv2.x;
        let raw_t = if det.abs() > 1e-6 {
            (e1 * duv2.y - e2 * duv1.y) / det
        } else {
            Vec3::X
        };
        let raw_b = if det.abs() > 1e-6 {
            (e2 * duv1.x - e1 * duv2.x) / det
        } else {
            Vec3::Z
        };
        for k in 0..3 {
            let nrm = Vec3::from_array(normals[tri + k]).normalize_or(Vec3::Y);
            let t = (raw_t - nrm * nrm.dot(raw_t)).normalize_or_zero();
            let t = if t.length_squared() > 0.25 {
                t
            } else {
                let fb = if nrm.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                (fb - nrm * nrm.dot(fb)).normalize_or(Vec3::X)
            };
            let w = if nrm.cross(t).dot(raw_b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            tangents[tri + k] = [t.x, t.y, t.z, w];
        }
    }

    let indices: Vec<u32> = (0..positions.len() as u32).collect();
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, usage)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_indices(Indices::U32(indices));

    if use_colors && colors.len() == out.count_vertices() {
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    Some(out)
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_model(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    paint_override: Option<&str>,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_model_opts(
        commands,
        parent,
        transform,
        model,
        lod,
        paint_override,
        false,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
}

// Several Vegas signs animate back to their starting UV, including long holds.
// Keep the authored time series even when the net displacement is zero.
fn uv_offsets(mat: &SbxMaterial) -> Option<Vec<(f32, Vec2)>> {
    let keys = &mat
        .uv_animations
        .iter()
        .find(|a| a.keyframes.len() > 1)?
        .keyframes;
    Some(
        keys.iter()
            .map(|k| (k.time, Vec2::new(k.value[0], k.value[1])))
            .collect(),
    )
}

pub fn sample_uv_offsets(keys: &[(f32, Vec2)], time: f32) -> Vec2 {
    let Some(&(start, first)) = keys.first() else {
        return Vec2::ZERO;
    };
    let duration = keys[keys.len() - 1].0 - start;
    if duration <= 1e-5 {
        return first;
    }
    let t = start + time.rem_euclid(duration);
    for pair in keys.windows(2) {
        let (t0, a) = pair[0];
        let (t1, b) = pair[1];
        if t <= t1 {
            return a.lerp(b, ((t - t0) / (t1 - t0).max(1e-5)).clamp(0.0, 1.0));
        }
    }
    first
}

// Preserve the original SBX distinction between diffuse masonry and
// specular panels without assigning every prop a metallic coating.
/// Retail `i82sim.unpacked.dll` (`0x1013da92..0x1013dd1f`) Las Vegas casino facade night-glow table:
/// maps the 14 exact retail Vegas building textures to their alpha-window `.tga` twin and
/// `dplights.bmp` / `dp_wosth.bmp` glowing window lightmap underlay.
pub fn vegas_facade_lightmap(tex_name: &str) -> Option<(&'static str, &'static str)> {
    match tex_name.trim().to_ascii_lowercase().as_str() {
        "lv_lfac1.bmp" => Some(("lv_lfac1.tga", "dplights.bmp")),
        "lv_lfac3.bmp" => Some(("lv_lfac3.tga", "dplights.bmp")),
        "lv_lfac4.bmp" => Some(("lv_lfac4.tga", "dplights.bmp")),
        "lv_lfac7.bmp" => Some(("lv_lfac7.tga", "dplights.bmp")),
        "lv_lfac12.bmp" => Some(("lv_lfac12.tga", "dplights.bmp")),
        "lv_lfac13.bmp" => Some(("lv_lfac13.tga", "dplights.bmp")),
        "lv_lfac16.bmp" => Some(("lv_lfac16.tga", "dplights.bmp")),
        "lv_lfac19.bmp" => Some(("lv_lfac19.tga", "dplights.bmp")),
        "lv_lfac21.bmp" => Some(("lv_lfac21.tga", "dplights.bmp")),
        "lv_cfac4.bmp" => Some(("lv_cfac4.tga", "dplights.bmp")),
        "lv_cfac11.bmp" => Some(("lv_cfac11.tga", "dplights.bmp")),
        "lv_cfac13.bmp" => Some(("lv_cfac13.tga", "dplights.bmp")),
        "lvwwosth.bmp" | "lvwwosth.tga" => Some(("lvwwosth.tga", "dp_wosth.bmp")),
        _ => None,
    }
}

/// Composites a retail Las Vegas `.tga` alpha-cutout facade over its tiled `dplights.bmp` /
/// `dp_wosth.bmp` lightmap (`0x1013da92..0x1013dd1f`), returning `(opaque_base_image, emissive_image)`
/// so only the transparent window cutouts glow warmly at night while solid walls remain naturally lit.
pub fn composite_vegas_facade_lightmap(
    facade_tga: &str,
    lightmap_bmp: &str,
    lit_rooms: bool,
    vfs: &dyn VfsProvider,
) -> Option<(Image, Image)> {
    let facade_bytes = vfs.read_bytes(facade_tga).ok()?;
    let light_bytes = vfs.read_bytes(lightmap_bmp).ok()?;
    let facade = decode_tga(&facade_bytes).ok()?;
    let mut light = decode_bmp(&light_bytes).ok()?;
    if lit_rooms {
        crate::night::light_rooms(&mut light);
    }
    let fw = facade.width as usize;
    let fh = facade.height as usize;
    let lw = light.width as usize;
    let lh = light.height as usize;
    if fw == 0 || fh == 0 || lw == 0 || lh == 0 {
        return None;
    }

    let mut base_rgba = vec![0u8; fw * fh * 4];
    let mut emissive_rgba = vec![0u8; fw * fh * 4];
    for y in 0..fh {
        let ly = y % lh;
        for x in 0..fw {
            let lx = x % lw;
            let fi = (y * fw + x) * 4;
            let li = (ly * lw + lx) * 4;
            let fr = facade.rgba8[fi] as f32;
            let fg = facade.rgba8[fi + 1] as f32;
            let fb = facade.rgba8[fi + 2] as f32;
            let fa = facade.rgba8[fi + 3] as f32 / 255.0;
            let lr = light.rgba8[li] as f32;
            let lg = light.rgba8[li + 1] as f32;
            let lb = light.rgba8[li + 2] as f32;

            if facade.has_alpha {
                let win = (1.0 - fa).clamp(0.0, 1.0);
                base_rgba[fi] = (fr * fa + lr * win).round().clamp(0.0, 255.0) as u8;
                base_rgba[fi + 1] = (fg * fa + lg * win).round().clamp(0.0, 255.0) as u8;
                base_rgba[fi + 2] = (fb * fa + lb * win).round().clamp(0.0, 255.0) as u8;
                base_rgba[fi + 3] = 255;

                emissive_rgba[fi] = (lr * win).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 1] = (lg * win).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 2] = (lb * win).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 3] = 255;
            } else {
                // 24-bit facade (`lvwwosth.tga`): keep diffuse and add warm neon underlay emissive.
                base_rgba[fi] = facade.rgba8[fi];
                base_rgba[fi + 1] = facade.rgba8[fi + 1];
                base_rgba[fi + 2] = facade.rgba8[fi + 2];
                base_rgba[fi + 3] = 255;

                emissive_rgba[fi] = (lr * 0.55).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 1] = (lg * 0.55).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 2] = (lb * 0.55).round().clamp(0.0, 255.0) as u8;
                emissive_rgba[fi + 3] = 255;
            }
        }
    }

    let make_img = |rgba: Vec<u8>| {
        let mut img = Image::new(
            Extent3d {
                width: facade.width,
                height: facade.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
            address_mode_u: bevy::image::ImageAddressMode::Repeat,
            address_mode_v: bevy::image::ImageAddressMode::Repeat,
            mag_filter: bevy::image::ImageFilterMode::Linear,
            min_filter: bevy::image::ImageFilterMode::Linear,
            ..default()
        });
        img
    };

    Some((make_img(base_rgba), make_img(emissive_rgba)))
}

/// One wall tile is one point of `dplights.bmp` (UV scale 1/32 at `0x1013dcfe`), so each window
/// belongs to one room, lit or dark. The picture holds this many tiles a side instead of all 32.
const VEGAS_TILES: usize = 8;

/// The wall with its rooms behind it, and the light of the rooms alone.
pub fn vegas_rooms(facade_tga: &str, vfs: &dyn VfsProvider) -> Option<(Image, Image)> {
    let facade = decode_tga(&vfs.read_bytes(facade_tga).ok()?).ok()?;
    let light = decode_bmp(&vfs.read_bytes("dplights.bmp").ok()?).ok()?;
    let (fw, fh) = (facade.width as usize, facade.height as usize);
    let (lw, lh) = (light.width as usize, light.height as usize);
    if fw * fh * lw * lh == 0 || !facade.has_alpha {
        return None;
    }
    // 0x1013dc3e: this wall has two rows of rooms in a tile.
    let rows = if facade_tga.eq_ignore_ascii_case("lv_cfac11.tga") {
        2
    } else {
        1
    };
    let (w, h) = (fw * VEGAS_TILES, fh * VEGAS_TILES);
    let mut wall = Vec::with_capacity(w * h * 4);
    let mut glow = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let room_y = y * rows / fh % lh;
        for x in 0..w {
            let f = (y % fh * fw + x % fw) * 4;
            let l = (room_y * lw + x / fw % lw) * 4;
            let solid = facade.rgba8[f + 3] as f32 / 255.0;
            for c in 0..3 {
                let behind = light.rgba8[l + c] as f32 * (1.0 - solid);
                wall.push((facade.rgba8[f + c] as f32 * solid + behind).round() as u8);
                glow.push(behind.round() as u8);
            }
            wall.push(255);
            glow.push(255);
        }
    }
    let image = |rgba| {
        crate::texture::build_mipmapped_rgba8_image(
            w as u32,
            h as u32,
            rgba,
            TextureFormat::Rgba8UnormSrgb,
            bevy::image::ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
                address_mode_u: bevy::image::ImageAddressMode::Repeat,
                address_mode_v: bevy::image::ImageAddressMode::Repeat,
                ..bevy::image::ImageSamplerDescriptor::linear()
            }),
        )
    };
    Some((image(wall), image(glow)))
}

fn prop_roughness(mat: &SbxMaterial) -> f32 {
    let highlight = mat
        .specular
        .into_iter()
        .fold(0.0_f32, f32::max)
        .clamp(0.0, 1.0);
    let gloss =
        (highlight * (mat.power / 32.0).clamp(0.0, 1.0)).max(mat.reflectivity.clamp(0.0, 1.0));
    0.82 - gloss * 0.36
}

/// Enhanced Graphics v5 finish shared by SBX materials: flake paint coat, rain film and HDR neon.
fn finish_v5_material(
    std_mat: &mut StandardMaterial,
    textures: &TextureCache,
    is_vehicle_paint: bool,
    is_self_lit: bool,
    mat: &SbxMaterial,
) {
    let v5 = textures.realism;
    if is_self_lit {
        // Only authored neon, lamps and arrows (additive bit) glow. Plain unlit art does not.
        let neon = textures.neon_lights && textures.neon.is_known_sign(mat);
        if neon || v5.dynamic_lights && (mat.flags & MAT_FLAG_ADDITIVE) != 0 {
            std_mat.base_color = hdr_lamp(std_mat.base_color, 2.4);
        } else if textures.enhanced_lighting && (mat.flags & MAT_FLAG_ADDITIVE) == 0 {
            // The film curve of these modes crushes dark art with its light painted in, such as
            // the mine of t07.
            std_mat.base_color = hdr_lamp(std_mat.base_color, 2.4);
        }
        return;
    }
    if textures.neon_lights && !is_vehicle_paint {
        crate::night::light_lamp_glass(std_mat, mat);
    }
    if is_vehicle_paint && v5.paint_flake {
        std_mat.clearcoat = 1.0;
        std_mat.clearcoat_perceptual_roughness = 0.055;
    }
    if is_vehicle_paint && textures.wetness > 0.0 {
        std_mat.clearcoat = std_mat.clearcoat.max(0.9 * textures.wetness);
        std_mat.clearcoat_perceptual_roughness = std_mat.clearcoat_perceptual_roughness.min(0.045);
    }
    if v5.dynamic_lights && std_mat.emissive_texture.is_some() {
        std_mat.emissive *= 2.0;
    }
}
/// Shared quads and materials for the lamps of one vehicle.
struct LampArt {
    quads: std::sync::Arc<[Handle<Mesh>]>,
}

impl LampArt {
    fn new(meshes: &mut Assets<Mesh>) -> Self {
        const LEVELS: usize = 8;
        let quads = (1..=LEVELS)
            .map(|level| {
                let shine = level as f32 / LEVELS as f32;
                let quad = Mesh::from(Rectangle::new(1.0, 1.0)).with_inserted_attribute(
                    Mesh::ATTRIBUTE_COLOR,
                    vec![[shine, shine, shine, 1.0]; 4],
                );
                meshes.add(quad)
            })
            .collect();
        Self { quads }
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn(
        &self,
        commands: &mut Commands,
        parent: Entity,
        kind: LampKind,
        anchor: Vec3,
        facing: Vec3,
        vfs: &dyn VfsProvider,
        textures: &mut TextureCache,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) {
        let (texture, color) = match kind {
            LampKind::Headlight => ("lfhhead.tga", Color::WHITE),
            LampKind::Tail => ("lfhtail.tga", Color::WHITE),
            LampKind::Brake => ("lfhbrake.tga", Color::WHITE),
            LampKind::SirenRed => ("lfhhead.tga", Color::srgb(1.0, 0.0, 0.0)),
            LampKind::SirenBlue => ("lfhhead.tga", Color::srgb(0.0, 0.5, 1.0)),
        };
        let Some((image, _)) = textures.load(texture, TextureRole::Prop, vfs, images) else {
            warn!("cannot read {texture}: {kind:?} lamps have no glow");
            return;
        };
        let material = materials.add(glow_material(image, color));
        commands.spawn((
            VehicleLamp {
                kind,
                anchor,
                facing,
                quads: self.quads.clone(),
            },
            Mesh3d(self.quads[0].clone()),
            MeshMaterial3d(material),
            Transform::from_translation(anchor),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            ChildOf(parent),
        ));
    }
}

/// Quads and material shared by every street lamp of a level.
pub(crate) struct StreetLampArt {
    quads: std::sync::Arc<[Handle<Mesh>]>,
    material: Handle<StandardMaterial>,
}

impl StreetLampArt {
    pub(crate) fn new(
        vfs: &dyn VfsProvider,
        textures: &mut TextureCache,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> Option<Self> {
        let Some((image, _)) = textures.load("lfhhead.tga", TextureRole::Prop, vfs, images) else {
            warn!("cannot read lfhhead.tga: street lamps have no glow");
            return None;
        };
        Some(Self {
            quads: LampArt::new(meshes).quads,
            // Ten meters wide: at the strength of a car's lamp it was a white disc.
            material: materials.add(StandardMaterial {
                base_color: hdr_lamp(Color::WHITE, 1.1),
                ..glow_material(image, Color::WHITE)
            }),
        })
    }

    pub(crate) fn spawn(&self, commands: &mut Commands, parent: Entity, anchor: Vec3) {
        commands.spawn((
            crate::StreetLampGlow {
                anchor,
                quads: self.quads.clone(),
                seen: false,
            },
            Mesh3d(self.quads[0].clone()),
            MeshMaterial3d(self.material.clone()),
            Transform::from_translation(anchor),
            Visibility::Hidden,
            bevy::light::NotShadowCaster,
            ChildOf(parent),
        ));
    }
}

fn glow_material(image: Handle<Image>, color: Color) -> StandardMaterial {
    StandardMaterial {
        // Retail added the glow to finished screen colors, which shows more of its faint halo.
        base_color: hdr_lamp(color, 2.6),
        base_color_texture: Some(image),
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        fog_enabled: false,
        ..default()
    }
}

/// Shared asset prototype for a single submesh of a static world `.sbx` prop (Wave 221–222).
#[derive(Clone)]
pub struct CachedSbxSubmesh {
    pub mesh: Option<Handle<Mesh>>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub tangents: Vec<[f32; 4]>,
    pub colors: Vec<[f32; 4]>,
    pub material: Handle<StandardMaterial>,
    pub has_depth: bool,
    pub uv_anim: Option<Vec<(f32, Vec2)>>,
}

struct WorldBatchBucket {
    material: Handle<StandardMaterial>,
    has_depth: bool,
    uv_anim: Option<Vec<(f32, Vec2)>>,
    entries: Vec<(Transform, (String, bool), usize)>,
}

/// Per-arena cache sharing immutable GPU `Handle<Mesh>`, `Handle<StandardMaterial>`, and
/// composited Vegas facade lightmap `Handle<Image>` pairs across repeated static `.sbx` props,
/// plus adaptive 256m spatial-chunk batching (merging only buckets with >=2 instances so
/// singletons reuse shared prototype meshes with zero extra VRAM) (Wave 221–222).
type StaticMatKey = (Option<String>, u32, [u32; 3], bool, bool);
type StaticNodeFaces<'a> = Vec<(Mat4, &'a SbxMesh, Vec<&'a SbxFace>)>;
type WorldBatchKey = (i32, i32, AssetId<StandardMaterial>);

#[derive(Default)]
pub struct StaticSbxPrototypeCache {
    prototypes: std::collections::HashMap<(String, bool), Vec<CachedSbxSubmesh>>,
    vegas_lightmaps: std::collections::HashMap<String, (Handle<Image>, Handle<Image>)>,
    shared_materials: std::collections::HashMap<StaticMatKey, (Handle<StandardMaterial>, bool)>,
    world_batches: std::collections::HashMap<WorldBatchKey, WorldBatchBucket>,
    uv_anim_spawned: std::collections::HashSet<AssetId<StandardMaterial>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) detailed: crate::remaster::BuildingCache,
}

impl StaticSbxPrototypeCache {
    /// Whether [`crate::remaster`] prepared a detailed twin of this building.
    pub(crate) fn has_detail(&self, _geom: &str) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        return self.detailed.has(&_geom.trim().to_ascii_lowercase());
        #[cfg(target_arch = "wasm32")]
        false
    }

    /// Flushes all accumulated 256m spatial-chunk static scenery buckets:
    /// - Single-instance buckets reuse the shared prototype `Handle<Mesh>` directly (zero extra VRAM).
    /// - Multi-instance buckets (`>= 2`) merge all transforms into one GPU `Mesh` + one draw call.
    pub fn flush_world_batches(
        &mut self,
        commands: &mut Commands,
        root: Entity,
        meshes: &mut Assets<Mesh>,
        hardware_raytracing: bool,
        prop_vis_max: f32,
    ) -> usize {
        let mut spawned = 0usize;
        let drained: Vec<WorldBatchBucket> = self.world_batches.drain().map(|(_, b)| b).collect();
        if drained.is_empty() {
            return 0;
        }
        let batch_root = commands
            .spawn((Transform::IDENTITY, Visibility::default(), ChildOf(root)))
            .id();
        for bucket in drained {
            if bucket.entries.is_empty() {
                continue;
            }
            let mat_id = bucket.material.id();
            if bucket.entries.len() == 1 {
                let (tf, proto_key, part_idx) = &bucket.entries[0];
                if let Some(parts) = self.prototypes.get_mut(proto_key)
                    && let Some(part) = parts.get_mut(*part_idx)
                {
                    let size = tf.scale.abs().max_element();
                    let half = half_diagonal(part.positions.iter().copied()) * size;
                    let mesh_h = part
                        .mesh
                        .get_or_insert_with(|| {
                            let m = build_bevy_mesh_from_buffers(
                                part.positions.clone(),
                                part.normals.clone(),
                                part.uvs.clone(),
                                part.tangents.clone(),
                                part.colors.clone(),
                                part.has_depth,
                                hardware_raytracing,
                            );
                            meshes.add(m)
                        })
                        .clone();
                    let mut ent = commands.spawn((
                        Mesh3d(mesh_h),
                        MeshMaterial3d(bucket.material.clone()),
                        *tf,
                        hidden_beyond(prop_vis_max, half),
                        ChildOf(batch_root),
                    ));
                    if bucket.uv_anim.is_none() {
                        ent.insert(crate::ground_fade::ClippedProp);
                    }
                    if let Some(offsets) = bucket.uv_anim
                        && self.uv_anim_spawned.insert(mat_id)
                    {
                        ent.insert(SbxUvAnim {
                            offsets,
                            material_handle: bucket.material,
                        });
                    }
                    spawned += 1;
                }
                continue;
            }

            let mut positions: Vec<[f32; 3]> = Vec::new();
            let mut normals: Vec<[f32; 3]> = Vec::new();
            let mut uvs: Vec<[f32; 2]> = Vec::new();
            let mut tangents: Vec<[f32; 4]> = Vec::new();
            let mut colors: Vec<[f32; 4]> = Vec::new();
            let mut any_colors = false;

            for (tf, proto_key, part_idx) in &bucket.entries {
                let Some(part) = self
                    .prototypes
                    .get(proto_key)
                    .and_then(|ps| ps.get(*part_idx))
                else {
                    continue;
                };
                let world_mat = tf.to_matrix();
                let m3 = Mat3::from_mat4(world_mat);
                let det = m3.determinant();
                let norm_mat = if det.abs() > 1e-8 {
                    m3.inverse().transpose()
                } else {
                    Mat3::IDENTITY
                };
                let flip_w = if det < 0.0 { -1.0f32 } else { 1.0f32 };
                let prev_verts = positions.len();
                let part_has_colors = !part.colors.is_empty();
                if part_has_colors && !any_colors {
                    any_colors = true;
                    colors.resize(prev_verts, [1.0, 1.0, 1.0, 1.0]);
                }
                positions.reserve(part.positions.len());
                normals.reserve(part.normals.len());
                uvs.extend_from_slice(&part.uvs);
                tangents.reserve(part.tangents.len());
                for &p in &part.positions {
                    positions.push(world_mat.transform_point3(Vec3::from_array(p)).to_array());
                }
                for &n in &part.normals {
                    normals.push(
                        (norm_mat * Vec3::from_array(n))
                            .normalize_or(Vec3::Y)
                            .to_array(),
                    );
                }
                for &t in &part.tangents {
                    let tv = (norm_mat * Vec3::new(t[0], t[1], t[2])).normalize_or(Vec3::X);
                    tangents.push([tv.x, tv.y, tv.z, t[3] * flip_w]);
                }
                if any_colors {
                    if part_has_colors {
                        colors.extend_from_slice(&part.colors);
                    } else {
                        colors.resize(positions.len(), [1.0, 1.0, 1.0, 1.0]);
                    }
                }
            }
            if positions.len() < 3 {
                continue;
            }
            let half = half_diagonal(positions.iter().copied());
            let bevy_mesh = build_bevy_mesh_from_buffers(
                positions,
                normals,
                uvs,
                tangents,
                if any_colors { colors } else { Vec::new() },
                bucket.has_depth,
                hardware_raytracing,
            );
            let mut ent = commands.spawn((
                Mesh3d(meshes.add(bevy_mesh)),
                MeshMaterial3d(bucket.material.clone()),
                Transform::IDENTITY,
                hidden_beyond(prop_vis_max, half),
                ChildOf(batch_root),
            ));
            if bucket.uv_anim.is_none() {
                ent.insert(crate::ground_fade::ClippedProp);
            }
            if let Some(offsets) = bucket.uv_anim
                && self.uv_anim_spawned.insert(mat_id)
            {
                ent.insert(SbxUvAnim {
                    offsets,
                    material_handle: bucket.material,
                });
            }
            spawned += 1;
        }
        spawned
    }
}

/// Persistent GPU prototype cache for transient & dynamic VFX/projectile `.sbx` models
/// (bullets, rockets, missiles, mortars, cannon shells, karpoons, flares, proximity mines,
/// muzzle flashes, and explosion spheres/clouds). Parses and uploads each `.sbx` model
/// and its textures ONCE, then spawns every subsequent shot/blast by cloning GPU handles
/// with `NotShadowCaster` — eliminating the per-shot VRAM/GC leak in heavy combat (Wave 223).
type VfxSbxKey = (String, ModelLod, bool);
type VfxSbxParts = Vec<(Handle<Mesh>, Handle<StandardMaterial>)>;

#[derive(Resource, Default)]
pub struct SbxVfxPrototypeCache {
    textures: TextureCache,
    prototypes: std::collections::HashMap<VfxSbxKey, Option<VfxSbxParts>>,
}

impl SbxVfxPrototypeCache {
    pub fn clear(&mut self) {
        self.textures = TextureCache::new();
        self.prototypes.clear();
    }

    pub fn cached_prototype_count(&self) -> usize {
        self.prototypes.values().filter(|v| v.is_some()).count()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        parent: Option<Entity>,
        transform: Transform,
        model_name: &str,
        lod: ModelLod,
        dynamic_lights: bool,
        vfs: &dyn VfsProvider,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> Option<Entity> {
        let key = (model_name.to_ascii_lowercase(), lod, dynamic_lights);
        if !self.prototypes.contains_key(&key) {
            self.textures.realism.dynamic_lights = dynamic_lights;
            let built = resolve_sbx_bytes(model_name, vfs)
                .ok()
                .and_then(|bytes| SbxModel::parse(&bytes).ok())
                .and_then(|model| {
                    let mut mat_handles: Vec<Handle<StandardMaterial>> =
                        Vec::with_capacity(model.materials.len());
                    for mat in &model.materials {
                        let is_self_lit = self.textures.is_self_lit(mat, vfs);
                        let (tex_handle, has_alpha) = if let Some(tex_name) = &mat.texture_name {
                            self.textures
                                .load(tex_name, TextureRole::Prop, vfs, images)
                                .map(|(h, a)| (Some(h), a))
                                .unwrap_or((None, false))
                        } else {
                            (None, false)
                        };
                        let diffuse_sum = mat.diffuse[0] + mat.diffuse[1] + mat.diffuse[2];
                        let base_color = if tex_handle.is_some() && diffuse_sum < 0.05 {
                            Color::WHITE
                        } else if diffuse_sum < 0.05 {
                            Color::srgb(0.6, 0.6, 0.6)
                        } else {
                            Color::srgb(
                                mat.diffuse[0].clamp(0.0, 1.0),
                                mat.diffuse[1].clamp(0.0, 1.0),
                                mat.diffuse[2].clamp(0.0, 1.0),
                            )
                        };
                        let alpha_mode = if (mat.flags & MAT_FLAG_ALPHA_TEST) != 0 || has_alpha {
                            self.textures.prop_alpha(mat)
                        } else {
                            AlphaMode::Opaque
                        };
                        let double_sided = (mat.flags & MAT_FLAG_TWO_SIDED) != 0;
                        let mut std_mat = StandardMaterial {
                            base_color,
                            base_color_texture: tex_handle,
                            perceptual_roughness: 1.0,
                            metallic: 0.0,
                            reflectance: 0.0,
                            unlit: is_self_lit,
                            alpha_mode,
                            double_sided,
                            cull_mode: if double_sided {
                                None
                            } else {
                                Some(bevy::render::render_resource::Face::Back)
                            },
                            ..default()
                        };
                        finish_v5_material(&mut std_mat, &self.textures, false, is_self_lit, mat);
                        mat_handles.push(materials.add(std_mat));
                    }
                    let fallback_mat = materials.add(StandardMaterial {
                        base_color: Color::srgb(0.7, 0.7, 0.7),
                        perceptual_roughness: 0.8,
                        ..default()
                    });
                    let mut merged_by_mat: BTreeMap<u16, StaticNodeFaces<'_>> = BTreeMap::new();
                    for (node_idx, node) in model.nodes.iter().enumerate() {
                        if !should_render_node(&model, node_idx, lod) {
                            continue;
                        }
                        let Some(mesh) = &node.mesh else {
                            continue;
                        };
                        if mesh.faces.is_empty() || mesh.vertices.is_empty() {
                            continue;
                        }
                        let node_world = model.world_transform(node_idx);
                        let mut by_mat: BTreeMap<u16, Vec<&SbxFace>> = BTreeMap::new();
                        for face in &mesh.faces {
                            by_mat.entry(face.material_index).or_default().push(face);
                        }
                        for (mat_idx, faces) in by_mat {
                            merged_by_mat
                                .entry(mat_idx)
                                .or_default()
                                .push((node_world, mesh, faces));
                        }
                    }
                    let mut parts = Vec::with_capacity(merged_by_mat.len());
                    for (mat_idx, node_faces) in merged_by_mat {
                        let Some(bufs) = build_merged_static_buffers(&node_faces) else {
                            continue;
                        };
                        let mesh_h = meshes.add(build_bevy_mesh_from_buffers(
                            bufs.positions,
                            bufs.normals,
                            bufs.uvs,
                            bufs.tangents,
                            bufs.colors,
                            false,
                            false,
                        ));
                        let mat_h = mat_handles
                            .get(mat_idx as usize)
                            .cloned()
                            .unwrap_or_else(|| fallback_mat.clone());
                        parts.push((mesh_h, mat_h));
                    }
                    (!parts.is_empty()).then_some(parts)
                });
            self.prototypes.insert(key.clone(), built);
        }

        let parts = self.prototypes.get(&key)?.as_ref()?;
        let root = match parent {
            Some(p) => commands
                .spawn((transform, Visibility::default(), ChildOf(p)))
                .id(),
            None => commands.spawn((transform, Visibility::default())).id(),
        };
        for (mesh_h, mat_h) in parts {
            commands.spawn((
                Mesh3d(mesh_h.clone()),
                MeshMaterial3d(mat_h.clone()),
                Transform::IDENTITY,
                bevy::light::NotShadowCaster,
                ChildOf(root),
            ));
        }
        Some(root)
    }
}

struct MergedStaticBuffers {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tangents: Vec<[f32; 4]>,
    colors: Vec<[f32; 4]>,
}

fn build_bevy_mesh_from_buffers(
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    tangents: Vec<[f32; 4]>,
    colors: Vec<[f32; 4]>,
    has_depth: bool,
    hardware_raytracing: bool,
) -> Mesh {
    let indices: Vec<u32> = (0..positions.len() as u32).collect();
    let mut out = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
    .with_inserted_indices(Indices::U32(indices));

    if !colors.is_empty() && colors.len() == out.count_vertices() {
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    let mut out = prepare_mesh_for_rt(out, hardware_raytracing);
    if has_depth {
        flip_tangent_handedness(&mut out);
    }
    out
}

/// Builds merged CPU vertex buffers combining all static SBX child nodes sharing a `material_index`
/// by baking each node's `world_transform` into vertex positions and normals (Wave 221–222).
fn build_merged_static_buffers(
    node_faces: &[(Mat4, &SbxMesh, Vec<&SbxFace>)],
) -> Option<MergedStaticBuffers> {
    let total_faces: usize = node_faces.iter().map(|(_, _, f)| f.len()).sum();
    if total_faces == 0 {
        return None;
    }
    let any_colors = node_faces
        .iter()
        .any(|(_, m, _)| !m.vertex_colors.is_empty());
    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(total_faces * 3);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(total_faces * 3);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(total_faces * 3);
    let mut colors: Vec<[f32; 4]> = if any_colors {
        Vec::with_capacity(total_faces * 3)
    } else {
        Vec::new()
    };

    for (node_world, mesh, faces) in node_faces {
        let m3 = Mat3::from_mat4(*node_world);
        let det = m3.determinant();
        let norm_mat = if det.abs() > 1e-8 {
            m3.inverse().transpose()
        } else {
            Mat3::IDENTITY
        };
        let corners: [usize; 3] = if det < 0.0 { [0, 2, 1] } else { [0, 1, 2] };
        let has_cols = !mesh.vertex_colors.is_empty();

        for face in faces {
            let mut tri_pos = [[0.0f32; 3]; 3];
            let mut tri_norm = [[0.0f32; 3]; 3];
            let mut tri_uv = [[0.0f32; 2]; 3];
            let mut tri_col = [[1.0f32; 4]; 3];
            let mut valid = true;
            for (slot, &corner) in corners.iter().enumerate() {
                let vi = face.vertex_indices[corner] as usize;
                let ni = face.normal_indices[corner] as usize;
                let uvi = face.uv_indices[corner] as usize;
                let Some(&raw_pos) = mesh.vertices.get(vi) else {
                    valid = false;
                    break;
                };
                let raw_n = mesh
                    .normals
                    .get(ni)
                    .copied()
                    .map(Vec3::from_array)
                    .unwrap_or(Vec3::Y);
                let wp = node_world.transform_point3(Vec3::from_array(raw_pos));
                let wn = (norm_mat * raw_n).normalize_or(Vec3::Y);
                tri_pos[slot] = wp.to_array();
                tri_norm[slot] = wn.to_array();
                tri_uv[slot] = mesh.uvs.get(uvi).copied().unwrap_or([0.0, 0.0]);
                if any_colors && has_cols {
                    let c = corner_color(mesh, vi, uvi);
                    tri_col[slot] = [
                        c[0] as f32 / 255.0,
                        c[1] as f32 / 255.0,
                        c[2] as f32 / 255.0,
                        1.0,
                    ];
                }
            }
            if valid {
                positions.extend_from_slice(&tri_pos);
                normals.extend_from_slice(&tri_norm);
                uvs.extend_from_slice(&tri_uv);
                if any_colors {
                    colors.extend_from_slice(&tri_col);
                }
            }
        }
    }

    if positions.len() < 3 {
        return None;
    }

    let mut tangents: Vec<[f32; 4]> = vec![[1.0, 0.0, 0.0, 1.0]; positions.len()];
    for tri in (0..positions.len()).step_by(3) {
        if tri + 2 >= positions.len() {
            break;
        }
        let p0 = Vec3::from_array(positions[tri]);
        let p1 = Vec3::from_array(positions[tri + 1]);
        let p2 = Vec3::from_array(positions[tri + 2]);
        let uv0 = Vec2::from_array(uvs[tri]);
        let uv1 = Vec2::from_array(uvs[tri + 1]);
        let uv2 = Vec2::from_array(uvs[tri + 2]);
        let e1 = p1 - p0;
        let e2 = p2 - p0;
        let duv1 = uv1 - uv0;
        let duv2 = uv2 - uv0;
        let det = duv1.x * duv2.y - duv1.y * duv2.x;
        let raw_t = if det.abs() > 1e-6 {
            (e1 * duv2.y - e2 * duv1.y) / det
        } else {
            Vec3::X
        };
        let raw_b = if det.abs() > 1e-6 {
            (e2 * duv1.x - e1 * duv2.x) / det
        } else {
            Vec3::Z
        };
        for k in 0..3 {
            let n = Vec3::from_array(normals[tri + k]).normalize_or(Vec3::Y);
            let t = (raw_t - n * n.dot(raw_t)).normalize_or_zero();
            let t = if t.length_squared() > 0.25 {
                t
            } else {
                let fb = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                (fb - n * n.dot(fb)).normalize_or(Vec3::X)
            };
            let w = if n.cross(t).dot(raw_b) < 0.0 {
                -1.0
            } else {
                1.0
            };
            tangents[tri + k] = [t.x, t.y, t.z, w];
        }
    }

    Some(MergedStaticBuffers {
        positions,
        normals,
        uvs,
        tangents,
        colors: if any_colors { colors } else { Vec::new() },
    })
}

/// Whether another face of the model wears the same picture as a shiny one. Its alpha is then
/// the shine here too: holes need the cut-out flag.
fn shares_shine(model: &SbxModel, mat: &SbxMaterial) -> bool {
    let shiny =
        |m: &&SbxMaterial| m.flags & (MAT_FLAG_ENV_MAP | MAT_FLAG_ALPHA_TEST) == MAT_FLAG_ENV_MAP;
    let Some(name) = mat.texture_name.as_deref() else {
        return false;
    };
    mat.flags & (MAT_FLAG_ENV_MAP | MAT_FLAG_ALPHA_TEST) == 0
        && (model.materials.iter().filter(shiny))
            .any(|m| (m.texture_name.as_deref()).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

pub(crate) fn sbx_has_vehicle_or_cockpit_nodes(model: &SbxModel) -> bool {
    model.nodes.iter().any(|n| {
        let low = n.name.to_ascii_lowercase();
        matches!(
            low.as_str(),
            "blade1"
                | "blade2"
                | "l_leg11"
                | "r_leg11"
                | "l_arm11"
                | "r_arm11"
                | "g_alacid"
                | "g_alfire"
                | "g_alheat"
                | "g_alradar"
                | "g_dabrake"
                | "g_daengine"
                | "g_dasusp"
                | "g_datrans"
                | "g_dammeter"
                | "g_speed"
                | "g_tachometer"
                | "g_weapons"
                | "g_radar"
                | "g_arrow"
                | "windshield"
        )
    })
}

/// Spawns a static `ModelLod::Lod1` world `.sbx` prop using `StaticSbxPrototypeCache`.
/// When `allow_world_batch` is `true`, non-breakable unnamed static scenery is accumulated into
/// 128m spatial-chunk batches by material (`flush_world_batches`) instead of spawning individual
/// per-prop draw calls (Wave 222).
#[allow(clippy::too_many_arguments)]
pub fn spawn_static_sbx_cached(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    geom_key: &str,
    model: &SbxModel,
    is_window: bool,
    allow_world_batch: bool,
    vis_distance: Option<f32>,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cache: &mut StaticSbxPrototypeCache,
) -> RenderResult<Option<Entity>> {
    if sbx_has_vehicle_or_cockpit_nodes(model) {
        return spawn_sbx_model_opts(
            commands,
            parent,
            transform,
            model,
            ModelLod::Lod1,
            None,
            is_window,
            vfs,
            textures,
            meshes,
            materials,
            images,
        )
        .map(Some);
    }

    let cache_key = (geom_key.to_ascii_lowercase(), is_window);
    if !cache.prototypes.contains_key(&cache_key) {
        let mut mat_handles: Vec<Handle<StandardMaterial>> =
            Vec::with_capacity(model.materials.len());
        let mut mat_has_depth: Vec<bool> = Vec::with_capacity(model.materials.len());
        let mut mat_uv = Vec::with_capacity(model.materials.len());

        // The detailed buildings take these materials with the walls' own texture scale.
        let rooms = !textures.realism.detailed_buildings && !is_window;
        for mat in &model.materials {
            let uv_anim_opt = uv_offsets(mat);
            let mat_dedup_key = if uv_anim_opt.is_none() {
                Some((
                    mat.texture_name.as_ref().map(|s| s.to_ascii_lowercase()),
                    mat.flags,
                    [
                        mat.diffuse[0].to_bits(),
                        mat.diffuse[1].to_bits(),
                        mat.diffuse[2].to_bits(),
                    ],
                    is_window,
                    shares_shine(model, mat),
                ))
            } else {
                None
            };
            if let Some(ref key) = mat_dedup_key
                && let Some((existing_mat, existing_depth)) = cache.shared_materials.get(key)
            {
                mat_has_depth.push(*existing_depth);
                mat_handles.push(existing_mat.clone());
                mat_uv.push(None);
                continue;
            }
            let is_windshield = mat
                .texture_name
                .as_deref()
                .is_some_and(|n| n.to_ascii_lowercase().contains("wndsh"));
            let is_glass_mat = is_window || is_windshield;
            let is_env_gloss = !is_glass_mat
                && (mat.flags & MAT_FLAG_ENV_MAP) != 0
                && (mat.flags & MAT_FLAG_ALPHA_TEST) == 0;
            let alpha_is_shine = is_env_gloss || (!is_glass_mat && shares_shine(model, mat));
            let is_self_lit = textures.is_self_lit(mat, vfs);

            let mut vegas_emissive: Option<Handle<Image>> = None;
            let mut mr_tex: Option<Handle<Image>> = None;
            let mut surface: Option<SurfaceMaps> = None;
            let (tex_handle, has_alpha, normal_tex) = if let Some(tex_name) = &mat.texture_name {
                if let Some((wall, glow)) = vegas_facade_lightmap(tex_name)
                    .filter(|(_, light)| rooms && *light == "dplights.bmp")
                    .and_then(|(tga, _)| match cache.vegas_lightmaps.get(tga) {
                        Some(made) => Some(made.clone()),
                        None => {
                            let (wall, glow) = vegas_rooms(tga, vfs)?;
                            let made = (images.add(wall), images.add(glow));
                            cache.vegas_lightmaps.insert(tga.into(), made.clone());
                            Some(made)
                        }
                    })
                {
                    vegas_emissive = Some(glow);
                    (Some(wall), false, None)
                } else if let Some((tga_name, light_name)) = vegas_facade_lightmap(tex_name) {
                    let lm_key = format!("{tga_name}:{light_name}");
                    let pair = if let Some(existing) = cache.vegas_lightmaps.get(&lm_key) {
                        Some(existing.clone())
                    } else if let Some((base_img, em_img)) = composite_vegas_facade_lightmap(
                        tga_name,
                        light_name,
                        textures.neon_lights || textures.realism.detailed_buildings,
                        vfs,
                    ) {
                        let p = (images.add(base_img), images.add(em_img));
                        cache.vegas_lightmaps.insert(lm_key, p.clone());
                        Some(p)
                    } else {
                        None
                    };
                    if let Some((base_h, em_h)) = pair {
                        vegas_emissive = Some(em_h);
                        let nm =
                            textures.load_normal_map(tex_name, TextureRole::Prop, 1.5, vfs, images);
                        surface = textures.load_surface_maps(
                            tex_name,
                            TextureRole::Prop,
                            SurfaceClass::Facade,
                            vfs,
                            images,
                        );
                        (Some(base_h), false, nm)
                    } else {
                        (None, false, None)
                    }
                } else {
                    let role = if alpha_is_shine {
                        TextureRole::VehiclePaint
                    } else {
                        TextureRole::Prop
                    };
                    let (h, a) = textures
                        .load(tex_name, role, vfs, images)
                        .map(|(h, a)| (Some(h), a))
                        .unwrap_or((None, false));
                    let nm = if !is_self_lit && !is_glass_mat {
                        let strength = if is_env_gloss { 0.85 } else { 1.85 };
                        textures.load_normal_map(tex_name, role, strength, vfs, images)
                    } else {
                        None
                    };
                    if !is_self_lit && !is_glass_mat && !is_env_gloss {
                        surface = textures.load_surface_maps(
                            tex_name,
                            role,
                            SurfaceClass::from_prop(tex_name),
                            vfs,
                            images,
                        );
                    }
                    if !is_self_lit && !is_glass_mat && surface.is_none() {
                        mr_tex = textures.load_metallic_roughness_map(
                            tex_name,
                            role,
                            is_env_gloss,
                            vfs,
                            images,
                        );
                    }
                    (h, a, nm)
                }
            } else {
                (None, false, None)
            };

            let diffuse_sum = mat.diffuse[0] + mat.diffuse[1] + mat.diffuse[2];
            let base_color = if tex_handle.is_some() && diffuse_sum < 0.05 {
                Color::WHITE
            } else if diffuse_sum < 0.05 {
                Color::srgb(0.6, 0.6, 0.6)
            } else {
                Color::srgb(
                    mat.diffuse[0].clamp(0.0, 1.0),
                    mat.diffuse[1].clamp(0.0, 1.0),
                    mat.diffuse[2].clamp(0.0, 1.0),
                )
            };

            let alpha_mode = if is_glass_mat && has_alpha {
                AlphaMode::Blend
            } else if !alpha_is_shine && ((mat.flags & MAT_FLAG_ALPHA_TEST) != 0 || has_alpha) {
                textures.prop_alpha(mat)
            } else {
                AlphaMode::Opaque
            };

            let double_sided = is_glass_mat || (mat.flags & MAT_FLAG_TWO_SIDED) != 0;
            let enhanced = textures.enhanced_lighting || textures.realism.pbr_materials;
            let has_mr = mr_tex.is_some();
            let mut std_mat = StandardMaterial {
                base_color,
                base_color_texture: tex_handle,
                normal_map_texture: normal_tex,
                metallic_roughness_texture: mr_tex,
                emissive: if vegas_emissive.is_some() {
                    LinearRgba::new(2.2, 1.95, 1.55, 1.0)
                } else {
                    LinearRgba::BLACK
                },
                emissive_texture: vegas_emissive,
                perceptual_roughness: if has_mr {
                    1.0
                } else if is_glass_mat {
                    if enhanced { 0.10 } else { 0.18 }
                } else if is_env_gloss {
                    if enhanced { 0.20 } else { 0.34 }
                } else if enhanced {
                    prop_roughness(mat)
                } else {
                    1.0
                },
                metallic: if has_mr {
                    1.0
                } else if is_glass_mat {
                    if enhanced { 0.22 } else { 0.15 }
                } else if is_env_gloss {
                    if enhanced { 0.42 } else { 0.22 }
                } else {
                    0.0
                },
                clearcoat: if enhanced && is_env_gloss && !is_self_lit {
                    0.85
                } else if enhanced && is_glass_mat {
                    0.90
                } else {
                    0.0
                },
                clearcoat_perceptual_roughness: if enhanced && (is_env_gloss || is_glass_mat) {
                    0.08
                } else {
                    0.5
                },
                reflectance: if enhanced && (is_env_gloss || is_glass_mat) {
                    0.78
                } else if is_env_gloss || is_glass_mat {
                    0.50
                } else if enhanced {
                    0.35
                } else {
                    0.0
                },
                unlit: is_self_lit,
                alpha_mode,
                double_sided,
                cull_mode: if double_sided {
                    None
                } else {
                    Some(bevy::render::render_resource::Face::Back)
                },
                ..default()
            };
            let has_depth = surface.is_some_and(|maps| {
                let has_depth = maps.apply(&mut std_mat);
                if maps.orm.is_some() {
                    std_mat.perceptual_roughness = prop_roughness(mat) / 0.82;
                }
                has_depth
            });
            finish_v5_material(&mut std_mat, textures, false, is_self_lit, mat);
            let handle = materials.add(std_mat);
            if let Some(key) = mat_dedup_key {
                cache
                    .shared_materials
                    .insert(key, (handle.clone(), has_depth));
            }
            mat_has_depth.push(has_depth);
            mat_handles.push(handle);
            mat_uv.push(uv_anim_opt);
        }

        let fallback_mat = materials.add(StandardMaterial {
            base_color: Color::srgb(0.7, 0.7, 0.7),
            perceptual_roughness: 0.8,
            ..default()
        });

        // Merge all static child nodes of this `.sbx` that share the same `material_index`
        // into ONE GPU mesh so multi-part buildings/streetlamps render in 1-4 draw calls
        // instead of 15-40 separate entities.
        let mut merged_by_mat: BTreeMap<u16, StaticNodeFaces<'_>> = BTreeMap::new();
        for (node_idx, node) in model.nodes.iter().enumerate() {
            if !should_render_node(model, node_idx, ModelLod::Lod1) {
                continue;
            }
            let Some(mesh) = &node.mesh else {
                continue;
            };
            let node_world = model.world_transform(node_idx);
            let mut by_mat: BTreeMap<u16, Vec<&SbxFace>> = BTreeMap::new();
            for face in &mesh.faces {
                by_mat.entry(face.material_index).or_default().push(face);
            }
            for (mat_idx, faces) in by_mat {
                merged_by_mat
                    .entry(mat_idx)
                    .or_default()
                    .push((node_world, mesh, faces));
            }
        }

        let mut parts: Vec<CachedSbxSubmesh> = Vec::with_capacity(merged_by_mat.len());
        for (mat_idx, node_faces) in merged_by_mat {
            let Some(mut bufs) = build_merged_static_buffers(&node_faces) else {
                continue;
            };
            let texture = model
                .materials
                .get(mat_idx as usize)
                .and_then(|m| m.texture_name.as_deref());
            if rooms
                && texture
                    .and_then(vegas_facade_lightmap)
                    .is_some_and(|(tga, _)| cache.vegas_lightmaps.contains_key(tga))
            {
                for uv in &mut bufs.uvs {
                    *uv = uv.map(|c| c / VEGAS_TILES as f32);
                }
            }
            let mat_handle = mat_handles
                .get(mat_idx as usize)
                .cloned()
                .unwrap_or_else(|| fallback_mat.clone());
            let has_depth = mat_has_depth
                .get(mat_idx as usize)
                .copied()
                .unwrap_or(false);
            let uv_anim = mat_uv.get_mut(mat_idx as usize).and_then(Option::take);
            parts.push(CachedSbxSubmesh {
                mesh: None,
                positions: bufs.positions,
                normals: bufs.normals,
                uvs: bufs.uvs,
                tangents: bufs.tangents,
                colors: bufs.colors,
                material: mat_handle,
                has_depth,
                uv_anim,
            });
        }
        cache.prototypes.insert(cache_key.clone(), parts);
        #[cfg(not(target_arch = "wasm32"))]
        if textures.realism.detailed_buildings && !is_window && !textures.hardware_raytracing {
            cache.detailed.building(
                &cache_key.0,
                model,
                &mat_handles,
                vfs,
                textures,
                meshes,
                materials,
                images,
            );
        }
    }

    // A broken prop sinks or goes as a whole, so its detailed twin follows as a child.
    #[cfg(not(target_arch = "wasm32"))]
    let detailed = (!is_window)
        .then(|| cache.detailed.get(&cache_key.0))
        .flatten();
    #[cfg(not(target_arch = "wasm32"))]
    let allow_world_batch = allow_world_batch && detailed.is_none();

    if allow_world_batch {
        const CHUNK_SIZE: f32 = 256.0;
        let cx = (transform.translation.x / CHUNK_SIZE).floor() as i32;
        let cz = (transform.translation.z / CHUNK_SIZE).floor() as i32;
        if let Some(parts) = cache.prototypes.get(&cache_key) {
            for (part_idx, part) in parts.iter().enumerate() {
                let bkey = (cx, cz, part.material.id());
                let bucket = cache
                    .world_batches
                    .entry(bkey)
                    .or_insert_with(|| WorldBatchBucket {
                        material: part.material.clone(),
                        has_depth: part.has_depth,
                        uv_anim: part.uv_anim.clone(),
                        entries: Vec::new(),
                    });
                bucket
                    .entries
                    .push((transform, cache_key.clone(), part_idx));
            }
        }
        return Ok(None);
    }

    let root = match parent {
        Some(p) => commands
            .spawn((transform, Visibility::default(), ChildOf(p)))
            .id(),
        None => commands.spawn((transform, Visibility::default())).id(),
    };

    if let Some(parts) = cache.prototypes.get_mut(&cache_key) {
        for part in parts.iter_mut() {
            let mesh_h = part
                .mesh
                .get_or_insert_with(|| {
                    let m = build_bevy_mesh_from_buffers(
                        part.positions.clone(),
                        part.normals.clone(),
                        part.uvs.clone(),
                        part.tangents.clone(),
                        part.colors.clone(),
                        part.has_depth,
                        textures.hardware_raytracing,
                    );
                    meshes.add(m)
                })
                .clone();
            let mut submesh = commands.spawn((
                Mesh3d(mesh_h),
                MeshMaterial3d(part.material.clone()),
                Transform::IDENTITY,
                ChildOf(root),
            ));
            if let Some(distance) = vis_distance {
                let size = transform.scale.abs().max_element();
                let half = half_diagonal(part.positions.iter().copied()) * size;
                submesh.insert(hidden_beyond(distance, half));
                if part.uv_anim.is_none() {
                    submesh.insert(crate::ground_fade::ClippedProp);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(detailed) = &detailed {
                let size = transform.scale.abs().max_element();
                let half = half_diagonal(part.positions.iter().copied()) * size;
                submesh.remove::<(crate::FogCulled, crate::ground_fade::ClippedProp)>();
                submesh.insert(detailed.beyond(vis_distance.map(|d| d + half)));
            }
            if let Some(offsets) = &part.uv_anim
                && cache.uv_anim_spawned.insert(part.material.id())
            {
                submesh.insert(SbxUvAnim {
                    offsets: offsets.clone(),
                    material_handle: part.material.clone(),
                });
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(detailed) = &detailed {
        detailed.spawn(commands, root);
    }
    Ok(Some(root))
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_model_opts(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    paint_override: Option<&str>,
    is_window: bool,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    let root = match parent {
        Some(p) => commands
            .spawn((transform, Visibility::default(), ChildOf(p)))
            .id(),
        None => commands.spawn((transform, Visibility::default())).id(),
    };

    let is_wheel_lod = matches!(lod, ModelLod::Wheel { .. });
    let blown_wheel_mats: Option<(Handle<StandardMaterial>, Handle<StandardMaterial>)> =
        if is_wheel_lod {
            let side_tex = textures
                .load("whl_side.tga", TextureRole::Prop, vfs, images)
                .map(|(h, _)| h);
            let edge_tex = textures
                .load("whl_edge.bmp", TextureRole::Prop, vfs, images)
                .map(|(h, _)| h);
            let side_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.76, 0.72, 0.68),
                base_color_texture: side_tex,
                alpha_mode: AlphaMode::Mask(0.45),
                perceptual_roughness: 0.68,
                metallic: 0.35,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            let edge_mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.68, 0.66, 0.64),
                base_color_texture: edge_tex,
                alpha_mode: AlphaMode::Opaque,
                perceptual_roughness: 0.62,
                metallic: 0.45,
                ..default()
            });
            Some((side_mat, edge_mat))
        } else {
            None
        };

    #[cfg(not(target_arch = "wasm32"))]
    let detailed =
        crate::remaster::vehicle_pieces(model, lod, paint_override, vfs, textures, meshes, images);
    let mut mat_handles: Vec<Handle<StandardMaterial>> = Vec::with_capacity(model.materials.len());
    let mut mat_is_paint: Vec<bool> = Vec::with_capacity(model.materials.len());
    let mut mat_has_depth: Vec<bool> = Vec::with_capacity(model.materials.len());
    let mut mat_uv = Vec::with_capacity(model.materials.len());
    for (mat_idx, mat) in model.materials.iter().enumerate() {
        let is_vehicle_paint = paint_override.is_some()
            && (mat_idx == 0
                || mat
                    .texture_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(".tga")));
        mat_is_paint.push(is_vehicle_paint);
        let is_windshield = mat
            .texture_name
            .as_deref()
            .is_some_and(|n| n.to_ascii_lowercase().contains("wndsh"));
        let is_glass_mat = (is_window || is_windshield) && !is_vehicle_paint;
        let is_env_gloss = !is_glass_mat
            && (mat.flags & MAT_FLAG_ENV_MAP) != 0
            && (mat.flags & MAT_FLAG_ALPHA_TEST) == 0;
        let is_gloss_surface = is_vehicle_paint || is_env_gloss;
        let alpha_is_shine = is_gloss_surface || (!is_glass_mat && shares_shine(model, mat));
        // In SBX materials, bit 0x100 (MAT_FLAG_ADDITIVE) marks self-illuminated / fullbright
        // neon signs, lamps, and Trout Zone arrows rather than translucent additive blending.
        let is_self_lit = textures.is_self_lit(mat, vfs);

        let mut vegas_emissive: Option<Handle<Image>> = None;
        let mut mr_tex: Option<Handle<Image>> = None;
        let mut surface: Option<SurfaceMaps> = None;
        let (tex_handle, has_alpha, normal_tex) = if is_vehicle_paint {
            let paint_name = paint_override.unwrap();
            let (h, a) = textures
                .load(paint_name, TextureRole::VehiclePaint, vfs, images)
                .map(|(h, a)| (Some(h), a))
                .unwrap_or((None, false));
            let nm = if !is_self_lit {
                textures.load_normal_map(paint_name, TextureRole::VehiclePaint, 0.85, vfs, images)
            } else {
                None
            };
            if !is_self_lit {
                mr_tex = textures.load_metallic_roughness_map(
                    paint_name,
                    TextureRole::VehiclePaint,
                    true,
                    vfs,
                    images,
                );
            }
            (h, a, nm)
        } else if let Some(tex_name) = &mat.texture_name {
            if let Some((tga_name, light_name)) = vegas_facade_lightmap(tex_name)
                && let Some((base_img, em_img)) =
                    composite_vegas_facade_lightmap(tga_name, light_name, textures.neon_lights, vfs)
            {
                let base_h = images.add(base_img);
                vegas_emissive = Some(images.add(em_img));
                let nm = textures.load_normal_map(tex_name, TextureRole::Prop, 1.5, vfs, images);
                surface = textures.load_surface_maps(
                    tex_name,
                    TextureRole::Prop,
                    SurfaceClass::Facade,
                    vfs,
                    images,
                );
                (Some(base_h), false, nm)
            } else {
                let role = if alpha_is_shine {
                    TextureRole::VehiclePaint
                } else {
                    TextureRole::Prop
                };
                let (h, a) = textures
                    .load(tex_name, role, vfs, images)
                    .map(|(h, a)| (Some(h), a))
                    .unwrap_or((None, false));
                let nm = if !is_self_lit && !is_glass_mat {
                    let strength = if is_gloss_surface { 0.85 } else { 1.85 };
                    textures.load_normal_map(tex_name, role, strength, vfs, images)
                } else {
                    None
                };
                if !is_self_lit && !is_glass_mat && !is_wheel_lod && !is_gloss_surface {
                    surface = textures.load_surface_maps(
                        tex_name,
                        role,
                        SurfaceClass::from_prop(tex_name),
                        vfs,
                        images,
                    );
                }
                // The sheet of a car masks the shine, so that the rubber of its wheels stays dull.
                let masked = !is_wheel_lod || is_gloss_surface;
                if !is_self_lit && !is_glass_mat && masked && surface.is_none() {
                    mr_tex = textures.load_metallic_roughness_map(
                        tex_name,
                        role,
                        is_gloss_surface,
                        vfs,
                        images,
                    );
                }
                (h, a, nm)
            }
        } else {
            (None, false, None)
        };

        let diffuse_sum = mat.diffuse[0] + mat.diffuse[1] + mat.diffuse[2];
        let base_color = if tex_handle.is_some() && diffuse_sum < 0.05 {
            Color::WHITE
        } else if diffuse_sum < 0.05 {
            Color::srgb(0.6, 0.6, 0.6)
        } else {
            Color::srgb(
                mat.diffuse[0].clamp(0.0, 1.0),
                mat.diffuse[1].clamp(0.0, 1.0),
                mat.diffuse[2].clamp(0.0, 1.0),
            )
        };

        let alpha_mode = if is_glass_mat && has_alpha {
            AlphaMode::Blend
        } else if !alpha_is_shine && ((mat.flags & MAT_FLAG_ALPHA_TEST) != 0 || has_alpha) {
            textures.prop_alpha(mat)
        } else {
            AlphaMode::Opaque
        };

        let double_sided = is_glass_mat || (mat.flags & MAT_FLAG_TWO_SIDED) != 0;
        let enhanced = textures.enhanced_lighting || textures.realism.pbr_materials;
        let has_mr = mr_tex.is_some();
        let mut std_mat = StandardMaterial {
            base_color,
            base_color_texture: tex_handle,
            normal_map_texture: normal_tex,
            metallic_roughness_texture: mr_tex,
            emissive: if vegas_emissive.is_some() {
                LinearRgba::new(2.2, 1.95, 1.55, 1.0)
            } else {
                LinearRgba::BLACK
            },
            emissive_texture: vegas_emissive,
            perceptual_roughness: if has_mr {
                1.0
            } else if is_glass_mat {
                if enhanced { 0.10 } else { 0.18 }
            } else if is_gloss_surface {
                if enhanced { 0.20 } else { 0.34 }
            } else if enhanced {
                prop_roughness(mat)
            } else {
                // Retail R3: Classic scenery/props stay matte so `.msa` reflection cubemap
                // shines strictly on vehicle bodies/chrome/glass.
                1.0
            },
            metallic: if has_mr {
                1.0
            } else if is_glass_mat {
                if enhanced { 0.22 } else { 0.15 }
            } else if is_gloss_surface {
                if enhanced { 0.42 } else { 0.22 }
            } else {
                0.0
            },
            // Only the hub of a wheel is shiny, and its sheet holds the tyre too.
            clearcoat: if enhanced && is_gloss_surface && !is_self_lit && !is_wheel_lod {
                0.85
            } else if enhanced && is_glass_mat {
                0.90
            } else {
                0.0
            },
            clearcoat_perceptual_roughness: if enhanced && (is_gloss_surface || is_glass_mat) {
                0.08
            } else {
                0.5
            },
            reflectance: if enhanced && (is_gloss_surface || is_glass_mat) {
                0.78
            } else if is_gloss_surface || is_glass_mat || is_vehicle_paint {
                0.50
            } else if enhanced {
                0.35
            } else {
                0.0
            },
            unlit: is_self_lit,
            alpha_mode,
            double_sided,
            cull_mode: if double_sided {
                None
            } else {
                Some(bevy::render::render_resource::Face::Back)
            },
            ..default()
        };
        let has_depth = surface.is_some_and(|mut maps| {
            // Vehicle bodies and parts keep their authored silhouettes. Relief is for scenery.
            if paint_override.is_some() {
                maps.depth = None;
            }
            let has_depth = maps.apply(&mut std_mat);
            if maps.orm.is_some() {
                // The authored SBX specular still scales the synthesized gloss.
                std_mat.perceptual_roughness = prop_roughness(mat) / 0.82;
            }
            has_depth
        });
        finish_v5_material(&mut std_mat, textures, is_vehicle_paint, is_self_lit, mat);
        mat_has_depth.push(has_depth);
        mat_handles.push(materials.add(std_mat));
        mat_uv.push(uv_offsets(mat));
    }

    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.7),
        perceptual_roughness: 0.8,
        ..default()
    });

    let mut rotor_pivots: BTreeMap<usize, (Entity, Mat4)> = BTreeMap::new();
    let mut robot_limb_pivots: BTreeMap<usize, (Entity, Mat4)> = BTreeMap::new();
    let mut bunker_pivots: BTreeMap<usize, (Entity, Vec3)> = BTreeMap::new();

    for (node_idx, node) in model.nodes.iter().enumerate() {
        if !should_render_node(model, node_idx, lod) {
            continue;
        }
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let node_world = model.world_transform(node_idx);
        let mut submesh_parent = root;
        // Retail `CAR` wheel attach (`i82sim.unpacked.dll` `0x1005f155..0x1005f20f`):
        // extracts the child of `frm-H_LEFT`/`frm-H_RIGHT` as the wheel root and overwrites
        // its transform with the `WHL*` dummy matrix, discarding `H_TOTAL`/`WAUTO` export X-offsets
        // (e.g., `-0.46 m` on `wxbusn.sbx` Bus left wheels and `-0.57 m` on `wmxmarxn.sbx`).
        let mut node_tf = if is_wheel_lod {
            let mut tf = safe_transform_from_mat4(node_world);
            tf.translation = Vec3::ZERO;
            tf
        } else {
            safe_transform_from_mat4(node_world)
        };

        if lod == ModelLod::Lod1 {
            // Tandem rotors on hidden disc aircraft (aavhrcg1.sbx UFO & aavhrcg2.sbx Helicopter)
            let mut cur = Some(node_idx);
            let mut guard = 0usize;
            let (mut rotor_anc, mut drill_anc) = (None, None);
            let mut robot_anc: Option<(usize, bool, bool)> = None;
            // From the mesh outwards: the arms come before the turntable they stand on.
            let mut bunker_anc: Vec<(usize, BunkerTurret)> = Vec::new();
            while let Some(ci) = cur {
                if guard > model.nodes.len() {
                    break;
                }
                guard += 1;
                let cname = model.nodes[ci].name.to_ascii_lowercase();
                if rotor_anc.is_none() && (cname == "blade1" || cname == "blade2") {
                    rotor_anc = Some(ci);
                }
                if drill_anc.is_none() && cname.starts_with("drill") {
                    drill_anc = Some(ci);
                }
                if cname.starts_with("pivotx_") {
                    bunker_anc.push((ci, BunkerTurret::Arms));
                } else if cname.starts_with("pivoty_") {
                    bunker_anc.push((ci, BunkerTurret::Turntable));
                }
                if robot_anc.is_none() {
                    match cname.as_str() {
                        "l_leg11" => robot_anc = Some((ci, true, false)),
                        "r_leg11" => robot_anc = Some((ci, false, false)),
                        "l_arm11" => robot_anc = Some((ci, true, true)),
                        "r_arm11" => robot_anc = Some((ci, false, true)),
                        _ => {}
                    }
                }
                cur = model.nodes[ci]
                    .parent
                    .filter(|&p| p < model.nodes.len() && p != ci);
            }

            if let Some(blade_idx) = rotor_anc {
                let (piv_ent, piv_mat) = *rotor_pivots.entry(blade_idx).or_insert_with(|| {
                    let pmat = model.world_transform(blade_idx);
                    let ptf = safe_transform_from_mat4(pmat);
                    let ent = commands
                        .spawn((
                            ptf,
                            Visibility::default(),
                            VehicleRotorBlade {
                                speed: rotor_speed(&model.nodes[blade_idx].animations),
                                base_rotation: ptf.rotation,
                            },
                            ChildOf(root),
                        ))
                        .id();
                    (ent, pmat)
                });
                submesh_parent = piv_ent;
                node_tf = safe_transform_from_mat4(piv_mat.inverse() * node_world);
            } else if let Some(joint) = drill_anc
                && let drill = &model.nodes[joint]
                && let base = safe_transform_from_mat4(mat4_from_d3d_rows(&drill.local_transform))
                && let Some(clip) = sbx_clips(drill, base).into_iter().next()
            {
                let at = model.world_transform(joint);
                let pivot = *rotor_pivots.entry(joint).or_insert_with(|| {
                    let drill = VehicleDrill {
                        holder: at * base.to_matrix().inverse(),
                        base,
                        clip,
                    };
                    let bundle = (drill.pose(0.), Visibility::default(), drill, ChildOf(root));
                    (commands.spawn(bundle).id(), at)
                });
                submesh_parent = pivot.0;
                node_tf = safe_transform_from_mat4(at.inverse() * node_world);
            } else if !bunker_anc.is_empty() {
                let (mut parent, mut origin) = (root, Vec3::ZERO);
                for (joint, part) in bunker_anc.into_iter().rev() {
                    let (ent, at) = *bunker_pivots.entry(joint).or_insert_with(|| {
                        let at = model.world_transform(joint).transform_point3(Vec3::ZERO);
                        let tf = Transform::from_translation(at - origin);
                        let bundle = (tf, Visibility::default(), part, ChildOf(parent));
                        (commands.spawn(bundle).id(), at)
                    });
                    (parent, origin) = (ent, at);
                }
                submesh_parent = parent;
                node_tf = safe_transform_from_mat4(Mat4::from_translation(-origin) * node_world);
            } else if let Some((limb_idx, is_left, is_arm)) = robot_anc {
                let (piv_ent, piv_mat) = *robot_limb_pivots.entry(limb_idx).or_insert_with(|| {
                    let joint_name = match (is_left, is_arm) {
                        (true, false) => "leftthigh11",
                        (false, false) => "rightthigh11",
                        (true, true) => "leftshoulder11",
                        (false, true) => "rightshoulder11",
                    };
                    let joint_pos = model
                        .nodes
                        .iter()
                        .enumerate()
                        .find(|(_, n)| n.name.eq_ignore_ascii_case(joint_name))
                        .map(|(ji, joint)| {
                            let world = model.world_transform(ji);
                            let mut pivot = world.transform_point3(Vec3::ZERO);
                            // Shoulder origins are joints, thigh origins are mesh
                            // centers. The hip is at the upper end of the thigh.
                            if !is_arm && let Some(mesh) = &joint.mesh {
                                for &point in &mesh.vertices {
                                    pivot.y = pivot
                                        .y
                                        .max(world.transform_point3(Vec3::from_array(point)).y);
                                }
                            }
                            pivot
                        })
                        .unwrap_or_else(|| {
                            model.world_transform(limb_idx).transform_point3(Vec3::ZERO)
                        });
                    let pmat = Mat4::from_translation(joint_pos);
                    let ptf = Transform::from_translation(joint_pos);
                    let ent = commands
                        .spawn((
                            ptf,
                            Visibility::default(),
                            VehicleRobotLimb {
                                phase: 0.0,
                                is_left,
                                is_arm,
                                base_rotation: Quat::IDENTITY,
                            },
                            ChildOf(root),
                        ))
                        .id();
                    (ent, pmat)
                });
                submesh_parent = piv_ent;
                node_tf = safe_transform_from_mat4(piv_mat.inverse() * node_world);
                if !is_arm && node.name.to_ascii_lowercase().ends_with("foot11") {
                    // Keep the broad sole level by counter-rotating at the knee.
                    let joint = if is_left { "LeftKnee11" } else { "RightKnee11" };
                    if let Some(knee) = model.find_node(joint) {
                        let pivot = model.world_transform(knee).transform_point3(Vec3::ZERO);
                        let local = piv_mat.inverse().transform_point3(pivot);
                        submesh_parent = commands
                            .spawn((
                                crate::VehicleRobotFoot,
                                Transform::from_translation(local),
                                Visibility::default(),
                                ChildOf(piv_ent),
                            ))
                            .id();
                        node_tf.translation -= local;
                    }
                }
            }
        }

        let gun_part = GunPart::new(model, node_idx, lod, root);

        let mut by_mat: BTreeMap<u16, Vec<(usize, &SbxFace)>> = BTreeMap::new();
        for (fi, face) in mesh.faces.iter().enumerate() {
            by_mat
                .entry(face.material_index)
                .or_default()
                .push((fi, face));
        }

        let node_low = node.name.to_ascii_lowercase();
        let lamp_kind = match node_low.as_str() {
            "g_alacid" => Some(CockpitLampKind::Acid),
            "g_alfire" => Some(CockpitLampKind::Fire),
            "g_alheat" => Some(CockpitLampKind::Heat),
            "g_alradar" => Some(CockpitLampKind::Radar),
            "g_dabrake" => Some(CockpitLampKind::Brake),
            "g_daengine" => Some(CockpitLampKind::Engine),
            "g_dasusp" => Some(CockpitLampKind::Suspension),
            "g_datrans" => Some(CockpitLampKind::Transmission),
            _ => None,
        };
        let gauge_kind = match node_low.as_str() {
            "g_dammeter" => Some(CockpitGaugeKind::Damage),
            "g_speed" => Some(CockpitGaugeKind::Speed),
            "g_tachometer" => Some(CockpitGaugeKind::Tachometer),
            _ => None,
        };
        let is_body = paint_override.is_some() && node_low.contains("bdy");
        let is_cockpit_weapons = node_low == "g_weapons";
        let is_cockpit_radar = node_low == "g_radar";
        let is_cockpit_arrow = node_low == "g_arrow";
        let is_cockpit_windshield = node_low == "windshield";

        for (mat_idx, faces) in by_mat {
            let usage = if gauge_kind.is_some() || is_body {
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD
            } else {
                RenderAssetUsages::RENDER_WORLD
            };
            let built_mesh = if textures.mesh_subdivision && gauge_kind.is_none() {
                if is_wheel_lod {
                    build_submesh_subdivided(mesh, &faces, SubdivisionMode::Organic, 2, usage)
                } else if paint_override.is_some() && lod == ModelLod::Lod1 {
                    build_submesh_subdivided(mesh, &faces, SubdivisionMode::CreaseAware, 2, usage)
                } else {
                    build_submesh_with_usage(mesh, &faces, usage)
                }
            } else {
                build_submesh_with_usage(mesh, &faces, usage)
            };
            let Some(bevy_mesh) = built_mesh else {
                continue;
            };
            // K2 / H1: dedicated dynamic textures for G_dammeter, G_weapons, G_Radar, and Windshield
            let mut cockpit_wpn_img: Option<Handle<Image>> = None;
            let mut cockpit_rdr_img: Option<Handle<Image>> = None;
            let mut cockpit_wnd_img: Option<Handle<Image>> = None;
            let mat_handle = if gauge_kind == Some(CockpitGaugeKind::Damage) {
                let bar_tex = textures
                    .load("life_bar.bmp", TextureRole::Prop, vfs, images)
                    .map(|(h, _)| h);
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: bar_tex,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            } else if is_cockpit_weapons {
                let rgba = vfs
                    .read_bytes("zsoctwea.bmp")
                    .ok()
                    .and_then(|b| decode_bmp(&b).ok())
                    .filter(|d| d.width == 128 && d.height == 128)
                    .map(|d| d.rgba8)
                    .unwrap_or_else(|| vec![28u8; 128 * 128 * 4]);
                let img = Image::new(
                    Extent3d {
                        width: 128,
                        height: 128,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    rgba,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
                let h = images.add(img);
                cockpit_wpn_img = Some(h.clone());
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: Some(h),
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            } else if is_cockpit_radar {
                let mut rgba = vec![0u8; 64 * 64 * 4];
                let base = vfs
                    .read_bytes("zr8dt001.tga")
                    .ok()
                    .and_then(|b| decode_tga(&b).ok())
                    .filter(|d| d.width == 64 && d.height == 64)
                    .map(|d| d.rgba8)
                    .unwrap_or_default();
                composite_cockpit_radar_panel(&mut rgba, &base, Some(0.0), &[]);
                let img = Image::new(
                    Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    rgba,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
                let h = images.add(img);
                cockpit_rdr_img = Some(h.clone());
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: Some(h),
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            } else if is_cockpit_arrow {
                let arrow_tex = textures
                    .load("pvpgarrw.bmp", TextureRole::Prop, vfs, images)
                    .map(|(h, _)| h);
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: arrow_tex,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            } else if is_cockpit_windshield {
                let mut rgba = vec![0u8; 64 * 64 * 4];
                let base = vfs
                    .read_bytes("vp_wndsh.tga")
                    .ok()
                    .and_then(|b| decode_tga(&b).ok())
                    .filter(|d| d.width == 64 && d.height == 64)
                    .map(|d| d.rgba8)
                    .unwrap_or_default();
                composite_cockpit_windshield(&mut rgba, &base, &[], []);
                let img = Image::new(
                    Extent3d {
                        width: 64,
                        height: 64,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    rgba,
                    TextureFormat::Rgba8UnormSrgb,
                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                );
                let h = images.add(img);
                cockpit_wnd_img = Some(h.clone());
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: Some(h),
                    alpha_mode: AlphaMode::Blend,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    ..default()
                })
            } else {
                mat_handles
                    .get(mat_idx as usize)
                    .cloned()
                    .unwrap_or_else(|| fallback_mat.clone())
            };
            let mut bevy_mesh = prepare_mesh_for_rt(bevy_mesh, textures.hardware_raytracing);
            if mat_has_depth
                .get(mat_idx as usize)
                .copied()
                .unwrap_or(false)
            {
                flip_tangent_handedness(&mut bevy_mesh);
            }
            #[cfg(not(target_arch = "wasm32"))]
            let detailed_here = detailed.as_deref().is_some_and(|d| {
                d.spawn_node(
                    commands,
                    (node_idx, mat_idx),
                    is_body,
                    node_tf,
                    submesh_parent,
                    &mat_handle,
                    materials,
                )
            }) || (is_wheel_lod && detailed.is_some());
            // The far model and small parts keep the color of the detailed ones. Dents copy the
            // material of any of them for the whole car.
            #[cfg(not(target_arch = "wasm32"))]
            let painted = mat_is_paint.get(mat_idx as usize).copied().unwrap_or(false);
            #[cfg(not(target_arch = "wasm32"))]
            let mat_handle = if detailed_here
                || (painted && crate::remaster::wears_detailed_paint(paint_override, textures))
            {
                crate::remaster::paint_look(&mat_handle, materials)
            } else {
                mat_handle
            };
            let mut submesh = commands.spawn((
                Mesh3d(meshes.add(bevy_mesh)),
                MeshMaterial3d(mat_handle.clone()),
                node_tf,
                ChildOf(submesh_parent),
            ));
            #[cfg(not(target_arch = "wasm32"))]
            if detailed_here {
                submesh.insert(crate::remaster::beyond_detail());
            }
            if let Some(part) = &gun_part {
                submesh.insert(part.clone());
            }
            if mat_is_paint.get(mat_idx as usize).copied().unwrap_or(false) {
                submesh.insert(VehiclePaintMesh);
            }
            if is_body {
                submesh.insert(VehicleBodyPanel);
            }
            if let Some((ref side_mat, ref edge_mat)) = blown_wheel_mats {
                let is_side = model
                    .materials
                    .get(mat_idx as usize)
                    .and_then(|m| m.texture_name.as_deref())
                    .is_some_and(|n| {
                        let low = n.to_ascii_lowercase();
                        low.ends_with(".tga") || low.contains("side") || low.contains("_s")
                    });
                submesh.insert(VehicleWheelRimMesh {
                    wheel_entity: root,
                    intact_mat: mat_handle.clone(),
                    blown_mat: if is_side {
                        side_mat.clone()
                    } else {
                        edge_mat.clone()
                    },
                    is_blown: false,
                });
            }
            if let Some(kind) = lamp_kind {
                submesh.insert((VehicleCockpitLamp { kind }, Visibility::Hidden));
            }
            if let Some(img) = cockpit_wpn_img {
                submesh.insert(VehicleCockpitWeaponPanel {
                    image: img,
                    last_sig: u64::MAX,
                });
            }
            if let Some(img) = cockpit_rdr_img {
                submesh.insert(VehicleCockpitRadarPanel { image: img });
            }
            if let Some(img) = cockpit_wnd_img {
                submesh.insert(VehicleCockpitWindshield {
                    image: img,
                    last_quant: 0,
                });
            }
            if is_cockpit_arrow {
                submesh.insert((
                    VehicleCockpitArrow {
                        base_scale: node_tf.scale,
                    },
                    Visibility::Hidden,
                ));
            }
            if let Some(kind) = gauge_kind {
                let mut x_left = f32::NEG_INFINITY;
                let mut x_right = f32::INFINITY;
                for &(_, face) in &faces {
                    for &vi in &face.vertex_indices {
                        if let Some(p) = mesh.vertices.get(vi as usize) {
                            x_left = x_left.max(p[0]);
                            x_right = x_right.min(p[0]);
                        }
                    }
                }
                if x_left.is_finite() && x_right.is_finite() && (x_left - x_right).abs() > 1e-4 {
                    submesh.insert(VehicleCockpitGauge {
                        kind,
                        x_left,
                        x_right,
                        last_quant: -1,
                    });
                }
            }
            if let Some(offsets) = mat_uv.get_mut(mat_idx as usize).and_then(Option::take) {
                submesh.insert(SbxUvAnim {
                    offsets,
                    material_handle: mat_handle,
                });
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(detailed), Some(blown)) = (&detailed, &blown_wheel_mats) {
        detailed.spawn_wheel(commands, root, blown, meshes, materials, images);
    }
    Ok(root)
}

/// Which nodes of a destroyed object [`spawn_sbx_damage_shards`] takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShardKind {
    /// The pieces modelled for the explosion (`0x100b2546`).
    Chunk,
    /// The intact object, with meshes that can be reshaped afterwards.
    Whole,
}

#[derive(Debug)]
pub struct Shard {
    pub root: Entity,
    pub at: Vec3,
    /// One metre down in the piece's own space.
    pub down: Vec3,
    /// One mesh per material.
    pub parts: Vec<(Entity, Handle<Mesh>)>,
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_damage_shards(
    commands: &mut Commands,
    parent: Entity,
    prop_transform: Transform,
    model: &SbxModel,
    kind: ShardKind,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Vec<Shard>> {
    let mut mat_handles: Vec<Handle<StandardMaterial>> = Vec::with_capacity(model.materials.len());
    let enhanced = textures.enhanced_lighting || textures.realism.pbr_materials;
    for mat in &model.materials {
        // As on the intact object: here the alpha of the picture is its shine, not holes.
        let shiny = (mat.flags & MAT_FLAG_ENV_MAP) != 0 && (mat.flags & MAT_FLAG_ALPHA_TEST) == 0;
        let role = if shiny {
            TextureRole::VehiclePaint
        } else {
            TextureRole::Prop
        };
        let (tex_handle, has_alpha) = if let Some(tex_name) = &mat.texture_name {
            textures
                .load(tex_name, role, vfs, images)
                .map(|(h, a)| (Some(h), a))
                .unwrap_or((None, false))
        } else {
            (None, false)
        };
        let alpha_mode = if shiny || shares_shine(model, mat) {
            AlphaMode::Opaque
        } else if has_alpha || (mat.flags & MAT_FLAG_ALPHA_TEST) != 0 {
            textures.prop_alpha(mat)
        } else {
            AlphaMode::Opaque
        };
        let mut std_mat = StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: tex_handle,
            perceptual_roughness: match (shiny, enhanced) {
                (true, true) => 0.20,
                (true, false) => 0.34,
                (_, true) => prop_roughness(mat),
                _ => 1.0,
            },
            metallic: match (shiny, enhanced) {
                (true, true) => 0.42,
                (true, false) => 0.22,
                _ => 0.0,
            },
            reflectance: match (shiny, enhanced) {
                (true, _) => 0.5,
                (_, true) => 0.35,
                _ => 0.0,
            },
            alpha_mode,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        let self_lit = textures.is_self_lit(mat, vfs);
        std_mat.unlit = self_lit;
        finish_v5_material(&mut std_mat, textures, false, self_lit, mat);
        mat_handles.push(materials.add(std_mat));
    }

    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.7),
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    let prop_mat = prop_transform.to_matrix();
    let mut shards = Vec::new();

    for (node_idx, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let under = |names: &[&str]| {
            ancestor_names(model, node_idx)
                .iter()
                .any(|a| names.iter().any(|n| a.eq_ignore_ascii_case(n)))
        };
        let wanted = match kind {
            ShardKind::Chunk => under(&["H_CHUNK"]),
            ShardKind::Whole => should_render_node(model, node_idx, ModelLod::Lod1),
        };
        if !wanted {
            continue;
        }
        let usage = if kind == ShardKind::Whole {
            RenderAssetUsages::default()
        } else {
            RenderAssetUsages::RENDER_WORLD
        };

        let world_tf = safe_transform_from_mat4(prop_mat * model.world_transform(node_idx));
        let mut by_mat: BTreeMap<u16, Vec<(usize, &SbxFace)>> = BTreeMap::new();
        for (fi, face) in mesh.faces.iter().enumerate() {
            by_mat
                .entry(face.material_index)
                .or_default()
                .push((fi, face));
        }

        let shard_root = commands
            .spawn((world_tf, Visibility::default(), ChildOf(parent)))
            .id();
        let mut parts = Vec::new();
        for (mat_idx, faces) in by_mat {
            let Some(bevy_mesh) = build_submesh_with_usage(mesh, &faces, usage) else {
                continue;
            };
            let mat_handle = mat_handles
                .get(mat_idx as usize)
                .cloned()
                .unwrap_or_else(|| fallback_mat.clone());
            let mesh = meshes.add(bevy_mesh);
            let part = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(mat_handle),
                    Transform::IDENTITY,
                    ChildOf(shard_root),
                ))
                .id();
            parts.push((part, mesh));
        }
        shards.push(Shard {
            root: shard_root,
            at: world_tf.translation,
            down: world_tf.rotation.inverse() * Vec3::NEG_Y / world_tf.scale.max(Vec3::splat(0.01)),
            parts,
        });
    }

    Ok(shards)
}

// Both hubs turn the same way. Read their first angular interval to
// preserve constant speed across the UFO clip's uneven closing key.
fn rotor_speed(animations: &[SbxNodeAnim]) -> f32 {
    if let Some(SbxNodeAnim::Transform { rotations, .. }) = animations.first()
        && let [a, b, ..] = rotations.as_slice()
        && b.time > a.time
    {
        let delta =
            sbx_rotation(a.value, Quat::IDENTITY).inverse() * sbx_rotation(b.value, Quat::IDENTITY);
        let facing = delta * Vec3::Z;
        return facing.x.atan2(facing.z) / (b.time - a.time);
    }
    18.0
}

pub(crate) fn mat4_from_d3d_rows(rows: &[[f32; 4]; 4]) -> Mat4 {
    Mat4::from_cols(
        Vec4::new(rows[0][0], rows[0][1], rows[0][2], rows[0][3]),
        Vec4::new(rows[1][0], rows[1][1], rows[1][2], rows[1][3]),
        Vec4::new(rows[2][0], rows[2][1], rows[2][2], rows[2][3]),
        Vec4::new(rows[3][0], rows[3][1], rows[3][2], rows[3][3]),
    )
}

/// Sample an SBX animation clip clamped to `[0.0, 1.0]` progress (no wrap-around at `1.0`),
/// used by `Gate_Object` doors and `Switch_Object` levers (`t = 0` closed/off -> `t = duration` open/on).
pub fn sample_sbx_clip_clamped(clip: &SbxAnimClip, progress: f32, base: Transform) -> Transform {
    sample_sbx_at(
        clip,
        progress.clamp(0.0, 1.0) * sbx_clip_duration(clip),
        base,
    )
}

/// Effective duration in seconds across all channels of an SBX clip.
pub fn sbx_clip_duration(clip: &SbxAnimClip) -> f32 {
    clip.duration
        .max(clip.rotations.last().map_or(0.0, |k| k.0))
        .max(clip.positions.last().map_or(0.0, |k| k.0))
        .max(clip.scales.last().map_or(0.0, |k| k.0))
}

/// True when any node in `model` has a multi-keyframe animation (real moving door/gate/prop).
pub fn sbx_has_moving_animation(model: &SbxModel) -> bool {
    model.nodes.iter().any(|n| {
        n.animations.iter().any(|a| match a {
            SbxNodeAnim::Transform {
                rotations,
                positions,
                scales,
                ..
            } => rotations.len() > 1 || positions.len() > 1 || scales.len() > 1,
            SbxNodeAnim::VertexMorph { frames, .. } => frames.len() > 1,
        })
    })
}

pub fn sample_sbx_clip(clip: &SbxAnimClip, time: f32, base: Transform) -> Transform {
    let duration = sbx_clip_duration(clip);
    let t = if duration > 1e-5 {
        time.rem_euclid(duration)
    } else {
        0.0
    };
    sample_sbx_at(clip, t, base)
}

fn sample_sbx_at(clip: &SbxAnimClip, t: f32, mut tf: Transform) -> Transform {
    if !clip.rotations.is_empty() {
        tf.rotation = sample_quat_keys(&clip.rotations, t);
    }
    if !clip.positions.is_empty() {
        tf.translation = sample_vec3_keys(&clip.positions, t);
    }
    if !clip.scales.is_empty() {
        let s = sample_vec3_keys(&clip.scales, t);
        if s.is_finite() && s.abs().min_element() > 1e-3 {
            tf.scale = s;
        }
    }
    tf
}

/// Every clip of a node that moves the node itself.
pub(crate) fn sbx_clips(node: &i82_formats::sbx::SbxNode, local_tf: Transform) -> Vec<SbxAnimClip> {
    node.animations
        .iter()
        .filter_map(|anim| match anim {
            SbxNodeAnim::Transform {
                duration,
                rotations,
                positions,
                scales,
                ..
            } => Some(SbxAnimClip {
                duration: *duration,
                rotations: rotations
                    .iter()
                    .map(|k| (k.time, sbx_rotation(k.value, local_tf.rotation)))
                    .collect(),
                positions: positions
                    .iter()
                    .map(|k| (k.time, Vec3::from_array(k.value)))
                    .collect(),
                scales: scales
                    .iter()
                    .map(|k| (k.time, Vec3::from_array(k.value)))
                    .collect(),
            }),
            SbxNodeAnim::VertexMorph { .. } => None,
        })
        .collect()
}

// SBX quaternions encode the inverse of the basis obtained by loading the
// D3D rows as glam columns. Compare e.g. Taurus jnt32, clip 0, key 0.
fn sbx_rotation(value: [f32; 4], fallback: Quat) -> Quat {
    let [x, y, z, w] = value;
    let q = Quat::from_xyzw(x, y, z, w);
    if q.length_squared() > 1e-10 {
        q.normalize().conjugate()
    } else {
        fallback
    }
}

fn sample_quat_keys(keys: &[(f32, Quat)], t: f32) -> Quat {
    if keys.len() == 1 || t <= keys[0].0 {
        return keys[0].1;
    }
    for win in keys.windows(2) {
        let (t0, q0) = win[0];
        let (t1, q1) = win[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-5);
            let alpha = ((t - t0) / span).clamp(0.0, 1.0);
            let q1_aligned = if q0.dot(q1) < 0.0 { -q1 } else { q1 };
            return q0.slerp(q1_aligned, alpha).normalize();
        }
    }
    keys.last().map(|k| k.1).unwrap_or(Quat::IDENTITY)
}

fn sample_vec3_keys(keys: &[(f32, Vec3)], t: f32) -> Vec3 {
    if keys.len() == 1 || t <= keys[0].0 {
        return keys[0].1;
    }
    for win in keys.windows(2) {
        let (t0, v0) = win[0];
        let (t1, v1) = win[1];
        if t <= t1 {
            let span = (t1 - t0).max(1e-5);
            let alpha = ((t - t0) / span).clamp(0.0, 1.0);
            return v0.lerp(v1, alpha);
        }
    }
    keys.last().map(|k| k.1).unwrap_or(Vec3::ZERO)
}

#[derive(Clone, Copy)]
enum PropAnimKind {
    None,
    Ambient(usize),
    Gate(u32),
    Switch(u32),
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_animated_rig(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_animated_rig_inner(
        commands,
        parent,
        transform,
        model,
        lod,
        PropAnimKind::None,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .map(|(root, _)| root)
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_ambient_prop(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_ambient_prop_clip(
        commands, parent, transform, model, lod, 0, vfs, textures, meshes, materials, images,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_ambient_prop_clip(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    clip_index: usize,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_animated_rig_inner(
        commands,
        parent,
        transform,
        model,
        lod,
        PropAnimKind::Ambient(clip_index),
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .map(|(root, _)| root)
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_gate_prop(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    prop_id: u32,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_animated_rig_inner(
        commands,
        parent,
        transform,
        model,
        lod,
        PropAnimKind::Gate(prop_id),
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .map(|(root, _)| root)
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_switch_prop(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    prop_id: u32,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_sbx_animated_rig_inner(
        commands,
        parent,
        transform,
        model,
        lod,
        PropAnimKind::Switch(prop_id),
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .map(|(root, _)| root)
}

/// Mount one retail arm under the local car. Return the animated POF entity
/// so a flash inherits the gun, hand and arm transforms even during recoil.
#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle_pov_handgun(
    commands: &mut Commands,
    vehicle: Entity,
    eye: Vec3,
    side: HandgunSide,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    let file = match side {
        HandgunSide::Left => "l_vshtta.sbx",
        HandgunSide::Right => "r_vshtta.sbx",
    };
    let mut model = SbxModel::parse(&vfs.read_bytes(file)?)?;
    let muzzle = model
        .find_node("POF")
        .ok_or_else(|| RenderError::MissingAsset(format!("{file} POF")))?;
    // The v8 rig omits the hold between frames 19 and 22. Its hand
    // track even starts mid-kick. Restore the arm and wrist at frame 21
    // from their final rest keys to prevent recoil bleeding into the draw.
    if side == HandgunSide::Right {
        for name in ["arm", "hand"] {
            if let Some(index) = model.find_node(name)
                && let Some(SbxNodeAnim::Transform { rotations, .. }) =
                    model.nodes[index].animations.first_mut()
                && let Some(mut rest) = rotations.last().cloned()
            {
                rest.time = 0.7;
                let hold = rotations.partition_point(|key| key.time < rest.time);
                rotations.insert(hold, rest);
            }
        }
    }
    let (root, nodes) = spawn_sbx_animated_rig_inner(
        commands,
        Some(vehicle),
        Transform::from_translation(eye),
        &model,
        ModelLod::Lod1,
        PropAnimKind::None,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )?;
    commands
        .entity(root)
        .insert((VehiclePovHandgunRig { side }, Visibility::Hidden));
    Ok(nodes[muzzle])
}

/// The DLL holds both arms at 0x3f2aaab0 seconds (0x1007ae09), then
/// plays the remainder of each clip on a shot. Their durations differ.
pub const HANDGUN_READY: f32 = 2.0 / 3.0;

pub fn sample_vehicle_handgun(node: &SbxAnimatedNode, draw: f32, recoil: f32) -> Transform {
    let Some(clip) = node.clips.first() else {
        return node.base_transform;
    };
    let t = HANDGUN_READY * draw + (clip.duration - HANDGUN_READY) * recoil;
    sample_sbx_at(clip, t, node.base_transform)
}

fn rig_parents(model: &SbxModel) -> Vec<Option<usize>> {
    let mut parents = vec![None; model.nodes.len()];
    for (i, node) in model.nodes.iter().enumerate() {
        let mut child = node.first_child;
        while let Some(j) = child {
            if parents[j].is_some() {
                break;
            }
            parents[j] = Some(i);
            child = model.nodes[j].next_sibling;
        }
    }
    for (i, node) in model.nodes.iter().enumerate() {
        parents[i] = parents[i].or(node.parent);
    }
    // Do not install a cyclic ChildOf relationship from a malformed asset.
    for i in 0..parents.len() {
        let mut current = parents[i];
        for _ in 0..parents.len() {
            let Some(j) = current else { break };
            if i == j {
                parents[i] = None;
                break;
            }
            current = parents[j];
        }
    }
    parents
}

#[allow(clippy::too_many_arguments)]
fn spawn_sbx_animated_rig_inner(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    model: &SbxModel,
    lod: ModelLod,
    prop_anim: PropAnimKind,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<(Entity, Vec<Entity>)> {
    let tag_ambient_prop = !matches!(prop_anim, PropAnimKind::None);
    let root = match parent {
        Some(p) => commands
            .spawn((transform, Visibility::default(), ChildOf(p)))
            .id(),
        None => commands.spawn((transform, Visibility::default())).id(),
    };

    let mut mat_handles: Vec<Handle<StandardMaterial>> = Vec::with_capacity(model.materials.len());
    let mut mat_uv = Vec::with_capacity(model.materials.len());
    for mat in &model.materials {
        let std_mat = if tag_ambient_prop {
            let is_env_gloss =
                (mat.flags & MAT_FLAG_ENV_MAP) != 0 && (mat.flags & MAT_FLAG_ALPHA_TEST) == 0;
            let is_self_lit = textures.is_self_lit(mat, vfs);
            let role = if is_env_gloss {
                TextureRole::VehiclePaint
            } else {
                TextureRole::Prop
            };
            let (tex_handle, has_alpha) = if let Some(tex_name) = &mat.texture_name {
                textures
                    .load(tex_name, role, vfs, images)
                    .map(|(h, a)| (Some(h), a))
                    .unwrap_or((None, false))
            } else {
                (None, false)
            };
            let enhanced =
                (textures.enhanced_lighting || textures.realism.pbr_materials) && !is_self_lit;
            let normal_map_texture = if enhanced && tex_handle.is_some() {
                let strength = if is_env_gloss { 0.85 } else { 1.85 };
                mat.texture_name
                    .as_deref()
                    .and_then(|name| textures.load_normal_map(name, role, strength, vfs, images))
            } else {
                None
            };
            let diffuse_sum = mat.diffuse[0] + mat.diffuse[1] + mat.diffuse[2];
            let base_color = if tex_handle.is_some() && diffuse_sum < 0.05 {
                Color::WHITE
            } else if diffuse_sum < 0.05 {
                Color::srgb(0.6, 0.6, 0.6)
            } else {
                Color::srgb(
                    mat.diffuse[0].clamp(0.0, 1.0),
                    mat.diffuse[1].clamp(0.0, 1.0),
                    mat.diffuse[2].clamp(0.0, 1.0),
                )
            };
            let alpha_mode =
                if !is_env_gloss && ((mat.flags & MAT_FLAG_ALPHA_TEST) != 0 || has_alpha) {
                    textures.prop_alpha(mat)
                } else {
                    AlphaMode::Opaque
                };
            let double_sided = (mat.flags & MAT_FLAG_TWO_SIDED) != 0;
            let mut std_mat = StandardMaterial {
                base_color,
                base_color_texture: tex_handle,
                normal_map_texture,
                perceptual_roughness: match (is_env_gloss, enhanced) {
                    (true, true) => 0.20,
                    (true, false) => 0.34,
                    (false, true) => prop_roughness(mat),
                    // Classic: only the materials with the flag shine.
                    (false, false) => 1.0,
                },
                metallic: match (is_env_gloss, enhanced) {
                    (true, true) => 0.42,
                    (true, false) => 0.22,
                    (false, _) => 0.0,
                },
                reflectance: if is_env_gloss || enhanced { 0.5 } else { 0.0 },
                unlit: is_self_lit,
                alpha_mode,
                double_sided,
                cull_mode: if double_sided {
                    None
                } else {
                    Some(bevy::render::render_resource::Face::Back)
                },
                ..default()
            };
            if !is_self_lit
                && !is_env_gloss
                && let Some(name) = &mat.texture_name
                && let Some(mut maps) = textures.load_surface_maps(
                    name,
                    role,
                    SurfaceClass::from_prop(name),
                    vfs,
                    images,
                )
                && maps.orm.is_some()
            {
                // Moving joints keep plain UVs, so animated props skip parallax.
                maps.depth = None;
                maps.apply(&mut std_mat);
                std_mat.perceptual_roughness = prop_roughness(mat) / 0.82;
            }
            finish_v5_material(&mut std_mat, textures, false, is_self_lit, mat);
            std_mat
        } else {
            let wants_alpha_test = (mat.flags & MAT_FLAG_ALPHA_TEST) != 0;
            let (tex_handle, has_alpha, ped_normal) = if let Some(tex_name) = &mat.texture_name {
                let role = if wants_alpha_test {
                    TextureRole::Prop
                } else {
                    TextureRole::VehiclePaint
                };
                let (h, a) = textures
                    .load(tex_name, role, vfs, images)
                    .map(|(h, a)| (Some(h), a))
                    .unwrap_or((None, false));
                let nm = textures.load_normal_map(tex_name, role, 0.9, vfs, images);
                (h, a, nm)
            } else {
                (None, false, None)
            };
            let alpha_mode = if wants_alpha_test && has_alpha {
                AlphaMode::Mask(0.45)
            } else {
                AlphaMode::Opaque
            };
            StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: tex_handle,
                normal_map_texture: ped_normal,
                perceptual_roughness: if textures.enhanced_lighting {
                    0.64
                } else {
                    1.0
                },
                metallic: if textures.enhanced_lighting {
                    0.05
                } else {
                    0.0
                },
                reflectance: if textures.enhanced_lighting { 0.5 } else { 0.0 },
                alpha_mode,
                double_sided: (mat.flags & MAT_FLAG_TWO_SIDED) != 0,
                ..default()
            }
        };
        mat_handles.push(materials.add(std_mat));
        mat_uv.push(uv_offsets(mat));
    }
    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.7, 0.7, 0.7),
        perceptual_roughness: 0.8,
        ..default()
    });

    #[cfg(not(target_arch = "wasm32"))]
    let person = crate::remaster::person(model, vfs, textures, meshes, materials, images);

    // An SBX child may precede its parent. In all four pedestrian rigs the
    // final Old_Lod_Object cancels skel_total's lateral and backward travel.
    let parents = rig_parents(model);
    let node_entities: Vec<_> = model
        .nodes
        .iter()
        .map(|_| commands.spawn_empty().id())
        .collect();
    for (idx, node) in model.nodes.iter().enumerate() {
        let local_tf = safe_transform_from_mat4(mat4_from_d3d_rows(&node.local_transform));
        let clips = sbx_clips(node, local_tf);

        let parent_ent = parents[idx].map_or(root, |i| node_entities[i]);
        let ent = node_entities[idx];
        let mut ec = commands.entity(ent);
        ec.insert((local_tf, Visibility::default(), ChildOf(parent_ent)));
        if node.name.to_ascii_lowercase().contains("steering") {
            ec.insert(VehicleSteeringWheel {
                base_rotation: local_tf.rotation,
            });
        }
        if node.name.eq_ignore_ascii_case("H_POV") {
            ec.insert(SbxEyeSocket { rig_root: root });
        }
        if !clips.is_empty() {
            ec.insert(SbxAnimatedNode {
                rig_root: root,
                handgun_joint: matches!(node.name.as_str(), "jnt18" | "jnt182" | "jnt28"),
                neck_joint: node.name == "jnt26",
                clips,
                base_transform: local_tf,
            });
            match prop_anim {
                PropAnimKind::Gate(prop_id) => {
                    ec.insert(GateAnimNode { prop_id });
                }
                PropAnimKind::Switch(prop_id) => {
                    ec.insert(SwitchAnimNode {
                        prop_id,
                        progress: 0.0,
                    });
                }
                PropAnimKind::Ambient(clip_index) => {
                    ec.insert(AmbientPropAnimNode { clip_index });
                }
                PropAnimKind::None => {}
            }
        }

        if should_render_node(model, idx, lod)
            && let Some(mesh) = &node.mesh
        {
            let mut by_mat: BTreeMap<u16, Vec<(usize, &SbxFace)>> = BTreeMap::new();
            for (fi, face) in mesh.faces.iter().enumerate() {
                by_mat
                    .entry(face.material_index)
                    .or_default()
                    .push((fi, face));
            }
            for (mat_idx, faces) in by_mat {
                let built = if textures.mesh_subdivision && matches!(prop_anim, PropAnimKind::None)
                {
                    build_submesh_subdivided(
                        mesh,
                        &faces,
                        SubdivisionMode::Organic,
                        3,
                        RenderAssetUsages::RENDER_WORLD,
                    )
                } else {
                    build_submesh(mesh, &faces)
                };
                let Some(bevy_mesh) = built else {
                    continue;
                };
                let bevy_mesh = prepare_mesh_for_rt(bevy_mesh, textures.hardware_raytracing);
                let mat_handle = mat_handles
                    .get(mat_idx as usize)
                    .cloned()
                    .unwrap_or_else(|| fallback_mat.clone());
                let mut submesh = commands.spawn((
                    Mesh3d(meshes.add(bevy_mesh)),
                    MeshMaterial3d(mat_handle.clone()),
                    Transform::IDENTITY,
                    ChildOf(ent),
                ));
                #[cfg(not(target_arch = "wasm32"))]
                if person.is_some() {
                    submesh.insert(crate::remaster::beyond_person());
                }
                if let Some(offsets) = mat_uv.get_mut(mat_idx as usize).and_then(Option::take) {
                    submesh.insert(SbxUvAnim {
                        offsets,
                        material_handle: mat_handle,
                    });
                }
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    if let Some(person) = &person {
        person.spawn(commands, root, &node_entities);
    }
    Ok((root, node_entities))
}

pub fn resolve_sbx_bytes(geom_name: &str, vfs: &dyn VfsProvider) -> RenderResult<Vec<u8>> {
    let low = geom_name.trim().to_ascii_lowercase();
    let sbx_name = if let Some(stem) = low.strip_suffix(".six") {
        format!("{stem}.sbx")
    } else if low.ends_with(".sbx") {
        low.clone()
    } else {
        format!("{low}.sbx")
    };
    if let Ok(bytes) = vfs.read_bytes(&sbx_name) {
        return Ok(bytes);
    }
    if let Ok(bytes) = vfs.read_bytes(&low) {
        return Ok(bytes);
    }
    Err(RenderError::MissingAsset(sbx_name))
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_stf_object(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    stf: &ObjectDef,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Option<Entity>> {
    let Some(first_geom) = stf.entity.geometry_files.first() else {
        return Ok(None);
    };
    if first_geom.eq_ignore_ascii_case("a_spawn.six")
        || first_geom.eq_ignore_ascii_case("a_spawn.sbx")
    {
        return Ok(None);
    }
    let bytes = resolve_sbx_bytes(first_geom, vfs)?;
    let model = SbxModel::parse(&bytes)?;
    let entity = spawn_sbx_model(
        commands,
        parent,
        transform,
        &model,
        ModelLod::Lod1,
        None,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )?;
    Ok(Some(entity))
}

fn find_weapon_def(weapon_name: &str, vfs: &dyn VfsProvider) -> Option<WeaponDef> {
    let target = weapon_name.trim();
    // The cut weapons have no file on the disc. Each borrows the body of its nearest relative.
    let low = target.to_ascii_lowercase();
    let relative = [
        ("turreted_acid", "gflthrot.wdf"),
        ("acid_thrower", "gflthro.wdf"),
        ("mine_dropper", "gdmine.wdf"),
        ("smoke_sprayer", "gdpspray.wdf"),
        ("bouncing_missile", "grlfirit.wdf"),
    ];
    for file in vfs.list_by_ext("wdf") {
        if let Ok(bytes) = vfs.read_bytes(&file)
            && let Ok(wdf) = parse_wdf(&decode_i82_text(&bytes))
            && (wdf.id.eq_ignore_ascii_case(target) || wdf.name.eq_ignore_ascii_case(target))
        {
            return Some(wdf);
        }
    }
    let (_, file) = relative.iter().find(|(name, _)| low.contains(name))?;
    parse_wdf(&decode_i82_text(&vfs.read_bytes(file).ok()?)).ok()
}

/// One white beam from the left lamp: 60 m, 25 degrees inner, 37.5 outer (0x10113bba).
fn spawn_headlight_beam(commands: &mut Commands, car: Entity, lamp: Vec3) {
    // The robot has its lamps 17 m up. Level, they would light nothing.
    let aim = if lamp.y > 4. {
        Vec3::new(0., -lamp.y, 28.)
    } else {
        Vec3::Z
    };
    commands.spawn((
        VehicleHeadlightProjector,
        SpotLight {
            color: Color::WHITE,
            intensity: 0.0,
            range: crate::headlight::BEAM_RANGE,
            inner_angle: 25.0_f32.to_radians(),
            outer_angle: 37.5_f32.to_radians(),
            shadow_maps_enabled: false,
            ..default()
        },
        Visibility::Hidden,
        Transform::from_translation(lamp).looking_to(aim, Vec3::Y),
        ChildOf(car),
    ));
}

fn hardpoint_prefix(mount: &str) -> &'static str {
    let low = mount.to_ascii_lowercase();
    if low.contains("front") {
        "gnf"
    } else if low.contains("top") || low.contains("turret") || low.contains("roof") {
        "gnt"
    } else if low.contains("back") || low.contains("rear") {
        "gnr"
    } else if low.contains("drop") {
        "gnd"
    } else if low.contains("bump") {
        "bump"
    } else {
        "gnt"
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    vdf: &VehicleDef,
    cdf: &ChassisDef,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_vehicle_with_lod(
        commands,
        parent,
        transform,
        vdf,
        cdf,
        ModelLod::Lod1,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle_with_lod(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    vdf: &VehicleDef,
    cdf: &ChassisDef,
    lod: ModelLod,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    let default_weapons: Vec<(String, String)> = vdf
        .weapons
        .iter()
        .map(|w| (w.mount.clone(), w.name.clone()))
        .collect();
    spawn_vehicle_with_opts(
        commands,
        parent,
        transform,
        vdf,
        cdf,
        lod,
        None,
        &default_weapons,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle_with_opts(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    vdf: &VehicleDef,
    cdf: &ChassisDef,
    lod: ModelLod,
    paint_override: Option<&str>,
    active_weapons: &[(String, String)],
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    spawn_vehicle_with_cockpit_opt(
        commands,
        parent,
        transform,
        vdf,
        cdf,
        lod,
        paint_override,
        active_weapons,
        true,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle_with_cockpit_opt(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    vdf: &VehicleDef,
    cdf: &ChassisDef,
    lod: ModelLod,
    paint_override: Option<&str>,
    active_weapons: &[(String, String)],
    include_cockpit: bool,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    let variant_low = vdf.variant_name.to_ascii_lowercase();
    if (variant_low.contains("cut bike") || variant_low.contains("cut motorcycle"))
        && let Ok(bike_ent) = spawn_cut_motorcycle(
            commands,
            parent,
            transform,
            lod == ModelLod::Hulk,
            active_weapons,
            vfs,
            textures,
            meshes,
            materials,
            images,
        )
    {
        return Ok(bike_ent);
    }

    let body_geom = cdf
        .entity
        .geometry_files
        .first()
        .ok_or_else(|| RenderError::MissingAsset(format!("{} geometry", cdf.chassis.name)))?;
    let body_bytes = resolve_sbx_bytes(body_geom, vfs)?;
    let body_model = SbxModel::parse(&body_bytes)?;

    let paint = if lod == ModelLod::Hulk {
        None
    } else {
        paint_override
            .or(vdf.paint.as_deref())
            .or_else(|| cdf.chassis.stock_paint.as_ref().map(|p| p.file.as_str()))
    };

    let mut root_cmd = commands.spawn((transform, Visibility::default()));
    if let Some(p) = parent {
        root_cmd.insert(ChildOf(p));
    }
    let car_root = root_cmd.id();

    let body_ent = spawn_sbx_model(
        commands,
        Some(car_root),
        Transform::IDENTITY,
        &body_model,
        lod,
        paint,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )?;
    commands.entity(body_ent).insert(VehicleExteriorBody);
    if lod != ModelLod::Hulk
        && let Some(paint_name) = paint
    {
        let bdy_tris = extract_bdy_uv_triangles(&body_model);
        if !bdy_tris.is_empty() {
            commands.entity(car_root).insert(VehiclePaintSurface {
                paint_name: paint_name.to_string(),
                bdy_triangles: std::sync::Arc::new(bdy_tris),
                #[cfg(not(target_arch = "wasm32"))]
                detailed_sheet: crate::remaster::vehicle_pieces(
                    &body_model,
                    ModelLod::Lod1,
                    Some(paint_name),
                    vfs,
                    textures,
                    meshes,
                    images,
                )
                .and_then(|d| d.sheet.clone()),
                #[cfg(target_arch = "wasm32")]
                detailed_sheet: None,
            });
        }
    }

    if lod == ModelLod::Hulk {
        return Ok(car_root);
    }

    // Retail CAR::Render (0x10055ff3 -> 0x10055360): additive BDY energy glow shell pulsed
    // over 0.8 s in RGB (207, 239, 255) during Regen_Object regeneration.
    let body_at = (0..body_model.nodes.len())
        .find(|&i| {
            body_model.nodes[i]
                .name
                .to_ascii_uppercase()
                .ends_with("BDY")
                && should_render_node(&body_model, i, ModelLod::Lod1)
        })
        .map_or(Vec3::ZERO, |i| {
            body_model.world_transform(i).w_axis.truncate()
        });
    let regen_mat = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let regen_light = commands
        .spawn((
            PointLight {
                color: Color::srgb(207.0 / 255.0, 239.0 / 255.0, 1.0),
                intensity: 0.0,
                range: 18.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
            Transform::from_xyz(0.0, 1.4, 0.0),
            ChildOf(car_root),
        ))
        .id();
    let regen_root = commands
        .spawn((
            // 0x10055488: a tenth larger than the car, about the origin of its body.
            Transform::from_translation(body_at * -0.1).with_scale(Vec3::splat(1.1)),
            Visibility::Hidden,
            VehicleRegenGlow {
                material: regen_mat.clone(),
                light: regen_light,
            },
            ChildOf(car_root),
        ))
        .id();
    let mut regen_node_faces: StaticNodeFaces<'_> = Vec::new();
    for (node_idx, node) in body_model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        if !should_render_node(&body_model, node_idx, ModelLod::Lod1) {
            continue;
        }
        let faces: Vec<&SbxFace> = mesh.faces.iter().collect();
        if !faces.is_empty() {
            regen_node_faces.push((body_model.world_transform(node_idx), mesh, faces));
        }
    }
    if let Some(bufs) = build_merged_static_buffers(&regen_node_faces) {
        let bevy_mesh = build_bevy_mesh_from_buffers(
            bufs.positions,
            bufs.normals,
            bufs.uvs,
            bufs.tangents,
            bufs.colors,
            false,
            textures.hardware_raytracing,
        );
        commands.spawn((
            Mesh3d(meshes.add(bevy_mesh)),
            MeshMaterial3d(regen_mat.clone()),
            Transform::IDENTITY,
            bevy::light::NotShadowCaster,
            ChildOf(regen_root),
        ));
        let faces = body_triangles(&regen_node_faces);
        commands.spawn((
            Mesh3d(meshes.add(shock_skin_mesh(&faces))),
            MeshMaterial3d(regen_mat.clone()),
            Transform::from_scale(Vec3::splat(1.1)),
            Visibility::Hidden,
            VehicleShockSkin { faces },
            bevy::light::NotShadowCaster,
            ChildOf(car_root),
        ));
    }

    if include_cockpit
        && (body_model.find_node("H_VPIT").is_some() || body_model.find_node("H_POV").is_some())
        && let Ok(vpit_hood_ent) = spawn_sbx_model(
            commands,
            Some(car_root),
            Transform::IDENTITY,
            &body_model,
            ModelLod::VpitHood,
            paint,
            vfs,
            textures,
            meshes,
            materials,
            images,
        )
    {
        commands
            .entity(vpit_hood_ent)
            .insert((VehicleCockpitVpit, Visibility::Hidden));
    }

    if include_cockpit
        && let Some(vpit_geom) = cdf.entity.geometry_files.get(1)
        && let Ok(vpit_bytes) = resolve_sbx_bytes(vpit_geom, vfs)
        && let Ok(vpit_model) = SbxModel::parse(&vpit_bytes)
    {
        let mut vpit_tf = cockpit_transform(&body_model);
        let eye = vpit_tf.transform_point(COCKPIT_EYE);
        vpit_tf.translation = eye + (vpit_tf.translation - eye) * COCKPIT_SHRINK;
        vpit_tf.scale *= COCKPIT_SHRINK;
        if let Ok(vpit_ent) = spawn_sbx_model(
            commands,
            Some(car_root),
            vpit_tf,
            &vpit_model,
            ModelLod::All,
            None,
            vfs,
            textures,
            meshes,
            materials,
            images,
        ) {
            commands
                .entity(vpit_ent)
                .insert((VehicleCockpitVpit, Visibility::Hidden));
            spawn_cockpit_readouts(commands, vpit_ent, vfs, textures, meshes, materials, images);
        }
    }

    if let (Some(wheel_geom), Some(wheels_group)) =
        (cdf.chassis.wheels.first(), body_model.find_node("H_WHEELS"))
        && let Ok(wheel_bytes) = resolve_sbx_bytes(wheel_geom, vfs)
        && let Ok(wheel_model) = SbxModel::parse(&wheel_bytes)
    {
        for dummy_idx in body_model.children(wheels_group) {
            let dummy_tf = safe_transform_from_mat4(body_model.world_transform(dummy_idx));
            let is_front = dummy_tf.translation.z > 0.0;
            let is_left = dummy_tf.translation.x >= 0.0;
            let wheel_index = match (is_front, is_left) {
                (true, true) => 0,
                (true, false) => 1,
                (false, true) => 2,
                (false, false) => 3,
            };
            if let Ok(wheel_entity) = spawn_sbx_model(
                commands,
                Some(car_root),
                dummy_tf,
                &wheel_model,
                ModelLod::Wheel { left: is_left },
                None,
                vfs,
                textures,
                meshes,
                materials,
                images,
            ) {
                commands.entity(wheel_entity).insert(VehicleWheel {
                    is_front,
                    wheel_index,
                    base_pos: dummy_tf.translation,
                    base_rotation: dummy_tf.rotation,
                });
            }
        }
    }

    if !active_weapons.is_empty()
        && let Some(weapons_group) = body_model.find_node("H_WEAPONS")
    {
        let dummies: Vec<(String, Transform)> = body_model
            .children(weapons_group)
            .into_iter()
            .map(|idx| {
                (
                    body_model.nodes[idx].name.to_ascii_lowercase(),
                    safe_transform_from_mat4(body_model.world_transform(idx)),
                )
            })
            .collect();
        let mut used = vec![false; dummies.len()];
        let eye_height = body_model
            .find_node("H_POV")
            .map_or(f32::INFINITY, |i| body_model.world_transform(i).w_axis.y);

        for (slot_index, (mount, wname)) in active_weapons.iter().enumerate() {
            let Some(wdf) = find_weapon_def(wname, vfs) else {
                continue;
            };
            let mount_low = mount.to_ascii_lowercase();
            let prefix = hardpoint_prefix(mount);

            // 0x1005c700, 0x101c809d: a bumper has a half for each side of the car, and the mount
            // takes the place of that half's own origin.
            if prefix == "bump" {
                let Some(model) = (wdf.geometry_files.first())
                    .and_then(|name| SbxModel::parse(&resolve_sbx_bytes(name, vfs).ok()?).ok())
                else {
                    continue;
                };
                for (name, left) in [("bumpl", true), ("bumpr", false)] {
                    let Some((_, tf)) = dummies.iter().find(|(n, _)| n.contains(name)) else {
                        continue;
                    };
                    let half = if left { "H_BUMPERL" } else { "H_BUMPERR" };
                    let own = (model.find_node(half))
                        .map_or(Mat4::IDENTITY, |i| model.world_transform(i).inverse());
                    let part = spawn_sbx_model(
                        commands,
                        Some(car_root),
                        safe_transform_from_mat4(tf.to_matrix() * own),
                        &model,
                        ModelLod::Bumper { left },
                        None,
                        vfs,
                        textures,
                        meshes,
                        materials,
                        images,
                    )?;
                    commands.entity(part).insert(MountedWeapon);
                }
                continue;
            }
            let (slot_idx, mount_tf) = {
                let numbered = mount_low
                    .chars()
                    .find(char::is_ascii_digit)
                    .map(|digit| format!("{prefix}{digit}"));
                let idx = dummies
                    .iter()
                    .enumerate()
                    .filter(|(i, (name, _))| !used[*i] && name.contains(prefix))
                    .min_by_key(|(_, (name, _))| {
                        numbered.as_ref().is_some_and(|n| !name.contains(n))
                    })
                    .or_else(|| dummies.iter().enumerate().find(|(i, _)| !used[*i]))
                    .map(|(i, _)| i);
                (idx, idx.map(|i| dummies[i].1))
            };

            if let Some(si) = slot_idx
                && let Some(tf) = mount_tf
                && let Some(wgeom) = wdf.geometry_files.first()
            {
                let is_turret = wdf.yaw_rate.is_some() || mount_low.contains("turret");
                let w_lod = if is_turret {
                    ModelLod::WeaponTurret
                } else if prefix == "gnt" {
                    ModelLod::WeaponTop
                } else {
                    ModelLod::WeaponInternal
                };
                // All shipped Mortar loadouts use Top. The longer v8 clip
                // contains only H_TOP. The WDF's v9 model also has H_INTERNAL
                // and supplies both animations if the separate rig is missing.
                let mortar = wdf.id.eq_ignore_ascii_case("Mortar");
                let load = |name: &str| SbxModel::parse(&resolve_sbx_bytes(name, vfs).ok()?).ok();
                let roof_rig = (mortar && w_lod == ModelLod::WeaponTop)
                    .then(|| load("anim-gmortar.sbx"))
                    .flatten()
                    .filter(|model| model.find_node("GMOP11GN").is_some());
                let Some(wmodel) = roof_rig.or_else(|| load(wgeom)) else {
                    continue;
                };
                used[si] = true;
                if mortar {
                    let rig = spawn_sbx_animated_rig(
                        commands,
                        Some(car_root),
                        tf,
                        &wmodel,
                        w_lod,
                        vfs,
                        textures,
                        meshes,
                        materials,
                        images,
                    )?;
                    commands
                        .entity(rig)
                        .insert((MountedWeapon, VehicleMortar { slot_index }));
                    continue;
                }
                if let Ok(went) = spawn_sbx_model(
                    commands,
                    Some(car_root),
                    tf,
                    &wmodel,
                    w_lod,
                    None,
                    vfs,
                    textures,
                    meshes,
                    materials,
                    images,
                ) {
                    commands.entity(went).insert(MountedWeapon);
                    (commands.entity(went)).insert(MountedGun::new(slot_index, tf.rotation));
                    // A roof gun would hang in the windscreen, so it goes with the body.
                    if tf.translation.y > eye_height {
                        commands.entity(went).insert(VehicleExteriorBody);
                    }
                }
            }
        }
    }

    // Retail lamps (0x100573c5..0x10058692). Tail and brake glows share the TLGT nodes, and the
    // BLGT nodes in the models are never read.
    let mut light_nodes: Vec<usize> = Vec::new();
    for group_name in ["H_LOD1", "H_LIGHTS"] {
        if let Some(grp) = body_model.find_node(group_name) {
            light_nodes.extend(body_model.children(grp));
        }
    }
    // The MoleMaster keeps its lamps one group further down.
    for i in 0..light_nodes.len() {
        light_nodes.extend(body_model.children(light_nodes[i]));
    }
    let lamps = LampArt::new(meshes);
    for (name, kinds) in [
        ("HLGTL", &[LampKind::Headlight][..]),
        ("HLGTR", &[LampKind::Headlight]),
        ("CLGTR", &[LampKind::SirenRed]),
        ("CLGTB", &[LampKind::SirenBlue]),
        ("TLGTL", &[LampKind::Tail, LampKind::Brake]),
        ("TLGTR", &[LampKind::Tail, LampKind::Brake]),
    ] {
        let Some(&node) = light_nodes
            .iter()
            .find(|&&i| body_model.nodes[i].name.to_ascii_uppercase().contains(name))
        else {
            continue;
        };
        let place = body_model.world_transform(node);
        let pos = place.w_axis.truncate();
        if !pos.is_finite() {
            continue;
        }
        let facing = place.z_axis.truncate().normalize_or(Vec3::Z);
        for &kind in kinds {
            lamps.spawn(
                commands, car_root, kind, pos, facing, vfs, textures, materials, images,
            );
        }
        if name == "HLGTL" {
            spawn_headlight_beam(commands, car_root, pos);
        }
    }

    // Retail NR4 (`0x1012ad09..0x1012b43c`): project the vehicle's actual Lod1 SBX chassis
    // triangles top-down onto a 128x128 silhouette texture (`0x80101010`) so every car, truck,
    // UFO, and boss casts its real silhouette instead of a flat rectangular shadowmp.tga quad.
    if let Some((shadow_img, sw, sl, center_x, center_z)) =
        build_vehicle_silhouette_shadow(&body_model)
    {
        let shadow_tex = images.add(shadow_img);
        let shadow_mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(shadow_tex),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        commands.spawn((
            Mesh3d(meshes.add(Plane3d::default().mesh().size(sw, sl))),
            MeshMaterial3d(shadow_mat),
            Transform::from_xyz(center_x, 0.04, center_z),
            ChildOf(car_root),
        ));
    }

    Ok(car_root)
}

/// Retail NR4 (`0x1012ad09..0x1012b43c`): rasterize an authentic top-down orthographic silhouette
/// texture (`128x128`, tint `0x80101010`) directly from a vehicle SBX model's `Lod1` triangles.
pub fn build_vehicle_silhouette_shadow(model: &SbxModel) -> Option<(Image, f32, f32, f32, f32)> {
    const W: usize = 128;
    const H: usize = 128;
    let mut tris: Vec<[Vec2; 3]> = Vec::new();
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;

    for (ni, node) in model.nodes.iter().enumerate() {
        if !should_render_node(model, ni, ModelLod::Lod1) {
            continue;
        }
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let m = model.world_transform(ni);
        for face in &mesh.faces {
            if face.vertex_indices.len() < 3 {
                continue;
            }
            let v0 = mesh
                .vertices
                .get(face.vertex_indices[0] as usize)
                .map(|&v| m.transform_point3(Vec3::from_array(v)));
            let Some(p0) = v0.filter(|p| p.is_finite()) else {
                continue;
            };
            for i in 1..(face.vertex_indices.len() - 1) {
                let (Some(&raw1), Some(&raw2)) = (
                    mesh.vertices.get(face.vertex_indices[i] as usize),
                    mesh.vertices.get(face.vertex_indices[i + 1] as usize),
                ) else {
                    continue;
                };
                let p1 = m.transform_point3(Vec3::from_array(raw1));
                let p2 = m.transform_point3(Vec3::from_array(raw2));
                if !p1.is_finite() || !p2.is_finite() {
                    continue;
                }
                for p in [p0, p1, p2] {
                    min_x = min_x.min(p.x);
                    max_x = max_x.max(p.x);
                    min_z = min_z.min(p.z);
                    max_z = max_z.max(p.z);
                }
                tris.push([
                    Vec2::new(p0.x, p0.z),
                    Vec2::new(p1.x, p1.z),
                    Vec2::new(p2.x, p2.z),
                ]);
            }
        }
    }

    if tris.is_empty() || !min_x.is_finite() || !max_x.is_finite() {
        return None;
    }
    let pad_x = ((max_x - min_x) * 0.08).max(0.12);
    let pad_z = ((max_z - min_z) * 0.08).max(0.16);
    min_x -= pad_x;
    max_x += pad_x;
    min_z -= pad_z;
    max_z += pad_z;
    let sw = (max_x - min_x).clamp(1.2, 6.0);
    let sl = (max_z - min_z).clamp(1.8, 12.5);
    let inv_w = 1.0 / (max_x - min_x).max(0.01);
    let inv_l = 1.0 / (max_z - min_z).max(0.01);

    let mut mask = vec![0u8; W * H];
    let edge = |a: Vec2, b: Vec2, c: Vec2| (c.x - a.x) * (b.y - a.y) - (c.y - a.y) * (b.x - a.x);
    for [a, b, c] in tris {
        let to_px = |p: Vec2| {
            Vec2::new(
                ((p.x - min_x) * inv_w) * (W as f32),
                ((p.y - min_z) * inv_l) * (H as f32),
            )
        };
        let pa = to_px(a);
        let pb = to_px(b);
        let pc = to_px(c);
        let area = edge(pa, pb, pc);
        if area.abs() < 1e-4 {
            continue;
        }
        let x0 = (pa.x.min(pb.x).min(pc.x).floor() as isize).clamp(0, (W - 1) as isize) as usize;
        let x1 = (pa.x.max(pb.x).max(pc.x).ceil() as isize).clamp(0, (W - 1) as isize) as usize;
        let y0 = (pa.y.min(pb.y).min(pc.y).floor() as isize).clamp(0, (H - 1) as isize) as usize;
        let y1 = (pa.y.max(pb.y).max(pc.y).ceil() as isize).clamp(0, (H - 1) as isize) as usize;
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = edge(pb, pc, p);
                let w1 = edge(pc, pa, p);
                let w2 = edge(pa, pb, p);
                let inside = if area > 0.0 {
                    w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0
                } else {
                    w0 <= 0.0 && w1 <= 0.0 && w2 <= 0.0
                };
                if inside {
                    mask[y * W + x] = 255;
                }
            }
        }
    }

    // One-pass 3x3 box soften for anti-aliased silhouette boundary + retail 0x80101010 shadow fill.
    let mut rgba = vec![0u8; W * H * 4];
    for y in 0..H {
        for x in 0..W {
            let mut sum = 0u32;
            let mut cnt = 0u32;
            for dy in -1isize..=1 {
                let ny = y as isize + dy;
                if ny < 0 || ny >= H as isize {
                    continue;
                }
                for dx in -1isize..=1 {
                    let nx = x as isize + dx;
                    if nx < 0 || nx >= W as isize {
                        continue;
                    }
                    sum += u32::from(mask[ny as usize * W + nx as usize]);
                    cnt += 1;
                }
            }
            let cov = (sum / cnt.max(1)) as f32 / 255.0;
            let a = (cov * 136.0).round().clamp(0.0, 255.0) as u8;
            let off = (y * W + x) * 4;
            rgba[off] = 16;
            rgba[off + 1] = 16;
            rgba[off + 2] = 16;
            rgba[off + 3] = a;
        }
    }

    let img = Image::new(
        Extent3d {
            width: W as u32,
            height: H as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    Some((img, sw, sl, (min_x + max_x) * 0.5, (min_z + max_z) * 0.5))
}

/// Lost Features Cut Motorcycle Prototype: extracts the authentic 1999 3D motorcycle sub-hierarchy
/// (`CCE_BIK1` -> `body1`, `gastank1`, `handlebars1`, `front_fend1`, `tirefront1`, 265 verts / 125 tris)
/// hidden in the bed of `'70 Courcheval El Paseo` (`ccelpasn.sbx`), stands it upright facing `+Z`,
/// clones `tirefront1` for the rear wheel (hidden under `CCE_TARP1` in the pickup bed), and wires
/// live wheel spin/steer, handlebar steering, weapon hardpoints, lights, and regen glow.
#[allow(clippy::too_many_arguments)]
pub fn spawn_cut_motorcycle(
    commands: &mut Commands,
    parent: Option<Entity>,
    transform: Transform,
    burnt: bool,
    active_weapons: &[(String, String)],
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Entity> {
    let bytes = resolve_sbx_bytes("ccelpasn.sbx", vfs)?;
    let model = SbxModel::parse(&bytes)?;
    let bik_root = model
        .find_node("CCE_BIK1")
        .ok_or_else(|| RenderError::MissingAsset("ccelpasn.sbx CCE_BIK1".into()))?;

    let mut root_cmd = commands.spawn((transform, Visibility::default()));
    if let Some(p) = parent {
        root_cmd.insert(ChildOf(p));
    }
    let bike_root = root_cmd.id();

    // Scale recovered pickup-bed dirtbike (~1.35 m) to full-size combat motorcycle (~2.0 m)
    const BIKE_SCALE: f32 = 1.45;
    let body_group = commands
        .spawn((
            Transform::from_scale(Vec3::splat(BIKE_SCALE)),
            Visibility::default(),
            ChildOf(bike_root),
        ))
        .id();

    let bars_group = commands
        .spawn((
            Transform::from_scale(Vec3::splat(BIKE_SCALE)),
            Visibility::default(),
            ChildOf(bike_root),
        ))
        .id();

    let mat_handles: Vec<Handle<StandardMaterial>> = model
        .materials
        .iter()
        .map(|m| {
            let loaded = m
                .texture_name
                .as_deref()
                .and_then(|n| textures.load(n, TextureRole::Prop, vfs, images));
            let has_alpha = loaded.as_ref().is_some_and(|(_, a)| *a);
            let tex = loaded.map(|(h, _)| h);
            let tint = |c: f32| if burnt { 0.1 } else { c.max(0.72) };
            let sm = StandardMaterial {
                base_color: Color::srgb(tint(m.diffuse[0]), tint(m.diffuse[1]), tint(m.diffuse[2])),
                base_color_texture: tex,
                alpha_mode: if has_alpha {
                    AlphaMode::Mask(0.5)
                } else {
                    AlphaMode::Opaque
                },
                perceptual_roughness: 0.45,
                metallic: 0.22,
                double_sided: true,
                cull_mode: None,
                ..default()
            };
            materials.add(sm)
        })
        .collect();

    let regen_mat = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let regen_light = commands
        .spawn((
            PointLight {
                color: Color::srgb(207.0 / 255.0, 239.0 / 255.0, 1.0),
                intensity: 0.0,
                range: 18.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
            Transform::from_xyz(0.0, 1.2, 0.0),
            ChildOf(bike_root),
        ))
        .id();
    let regen_root = commands
        .spawn((
            Transform::from_scale(Vec3::splat(BIKE_SCALE * 1.02)),
            Visibility::Hidden,
            VehicleRegenGlow {
                material: regen_mat.clone(),
                light: regen_light,
            },
            ChildOf(bike_root),
        ))
        .id();

    let spawn_part_meshes = |commands: &mut Commands,
                             meshes: &mut Assets<Mesh>,
                             part_parent: Entity,
                             node_mesh: &i82_formats::sbx::SbxMesh,
                             mats: &[Handle<StandardMaterial>]| {
        let mut by_mat: std::collections::HashMap<u16, Vec<(usize, &SbxFace)>> =
            std::collections::HashMap::new();
        for (fi, f) in node_mesh.faces.iter().enumerate() {
            by_mat.entry(f.material_index).or_default().push((fi, f));
        }
        for (mi, faces) in by_mat {
            if let Some(bm) = build_submesh(node_mesh, &faces)
                && let Some(mh) = mats.get(mi as usize)
            {
                commands.spawn((
                    Mesh3d(meshes.add(bm)),
                    MeshMaterial3d(mh.clone()),
                    Transform::IDENTITY,
                    ChildOf(part_parent),
                ));
            }
        }
    };

    let mut tire_node_idx: Option<usize> = None;
    for ci in model.children(bik_root) {
        let node = &model.nodes[ci];
        let Some(node_mesh) = &node.mesh else {
            continue;
        };
        let low = node.name.to_ascii_lowercase();
        if low.contains("tirefront") {
            tire_node_idx = Some(ci);
            continue;
        }
        // In ccelpasn.sbx, CCE_BIK1 parts carry pickup-bed tilt in their SBX local_transform,
        // while their raw mesh vertices are modeled upright facing +Z.
        let local_tf = if low.contains("handlebar") {
            // Modelled turned 30 degrees, like the whole bike in the bed. Its fork ends at the axle.
            Transform::from_xyz(0.0, 0.90, 0.50).with_rotation(Quat::from_rotation_y(-0.52))
        } else if low.contains("front_fend") {
            // Modelled turned 73 degrees in the pickup's bed. Its curve fits round the wheel.
            let turn = Transform::from_rotation(Quat::from_rotation_y(-1.269))
                .with_translation(Vec3::new(0.0, 0.28, 0.90))
                .with_scale(Vec3::splat(1.2));
            // Forward over the top of the wheel, or it would scrape the road.
            let turn = turn.with_rotation(Quat::from_rotation_x(0.6) * turn.rotation);
            turn * Transform::from_xyz(-0.197, 0.073, -0.062)
        } else {
            Transform::from_xyz(0.0, 0.24, 0.0)
        };
        // The rider looks over the handlebars.
        let group = if low.contains("handlebar") {
            bars_group
        } else {
            body_group
        };
        let part_ent = commands
            .spawn((local_tf, Visibility::default(), ChildOf(group)))
            .id();
        spawn_part_meshes(commands, meshes, part_ent, node_mesh, &mat_handles);

        // Mirror body meshes into additive regen glow shell
        let all_faces: Vec<(usize, &SbxFace)> = node_mesh.faces.iter().enumerate().collect();
        if let Some(bm) = build_submesh(node_mesh, &all_faces) {
            commands.spawn((
                Mesh3d(meshes.add(bm)),
                MeshMaterial3d(regen_mat.clone()),
                local_tf,
                ChildOf(regen_root),
            ));
        }
    }

    // Spawn spinning front wheel + matching cloned rear wheel from original CCE_BIK1 `tirefront1`.
    // Center wheel vertices around the tire's bounding-box center so VehicleWheel spins cleanly around its axle.
    // A burnt one has lost its wheels already.
    if !burnt
        && let Some(ti) = tire_node_idx
        && let Some(tire_mesh) = &model.nodes[ti].mesh
    {
        let mut min_v = Vec3::splat(f32::MAX);
        let mut max_v = Vec3::splat(f32::MIN);
        for v in &tire_mesh.vertices {
            let p = Vec3::from_array(*v);
            min_v = min_v.min(p);
            max_v = max_v.max(p);
        }
        let center = if min_v.x <= max_v.x {
            (min_v + max_v) * 0.5
        } else {
            Vec3::ZERO
        };
        let mut centered_tire = tire_mesh.clone();
        for v in &mut centered_tire.vertices {
            v[0] -= center.x;
            v[1] -= center.y;
            v[2] -= center.z;
        }
        // The pickup hides half of the wheel, so its tread has only a front half. Add the other.
        let side = |f: &SbxFace| {
            let x = f
                .vertex_indices
                .map(|i| centered_tire.vertices[i as usize][0]);
            (x[0] - x[1]).abs() + (x[1] - x[2]).abs() < 0.01
        };
        let tread: Vec<SbxFace> = (centered_tire.faces.iter())
            .filter(|f| !side(f))
            .cloned()
            .collect();
        for mut face in tread {
            for k in 0..3 {
                let [x, y, z] = centered_tire.vertices[face.vertex_indices[k] as usize];
                face.vertex_indices[k] = centered_tire.vertices.len() as u16;
                centered_tire.vertices.push([x, -y, -z]);
                let normal = centered_tire.normals.get(face.normal_indices[k] as usize);
                if let Some(&[x, y, z]) = normal {
                    face.normal_indices[k] = centered_tire.normals.len() as u16;
                    centered_tire.normals.push([x, -y, -z]);
                }
            }
            centered_tire.faces.push(face);
        }
        let axle_y = 0.28 * BIKE_SCALE;
        for (is_front, wheel_index, z_off) in [(true, 0usize, 0.90_f32), (false, 2usize, -0.44_f32)]
        {
            let base_pos = Vec3::new(0.0, axle_y, z_off * BIKE_SCALE);
            let wheel_ent = commands
                .spawn((
                    Transform::from_translation(base_pos).with_scale(Vec3::splat(BIKE_SCALE)),
                    Visibility::default(),
                    VehicleWheel {
                        is_front,
                        wheel_index,
                        base_pos,
                        base_rotation: Quat::IDENTITY,
                    },
                    ChildOf(bike_root),
                ))
                .id();
            spawn_part_meshes(commands, meshes, wheel_ent, &centered_tire, &mat_handles);
        }
    }

    if burnt {
        return Ok(bike_root);
    }

    // Mount active weapons onto front (cftbik01) & rear/top (cftbik02) hardpoints
    let hardpoints = [
        ("front", Transform::from_xyz(0.0, 1.05, 1.20)),
        ("top", Transform::from_xyz(0.0, 1.15, -0.35)),
        (
            "dropper",
            Transform::from_xyz(0.0, 0.65, -0.95)
                .with_rotation(Quat::from_rotation_y(std::f32::consts::PI)),
        ),
    ];
    for (slot_index, (mount_name, weapon_name)) in active_weapons.iter().enumerate() {
        let Some(wdf) = find_weapon_def(weapon_name, vfs) else {
            continue;
        };
        let Some(wgeom) = wdf.geometry_files.first() else {
            continue;
        };
        let Ok(wbytes) = resolve_sbx_bytes(wgeom, vfs) else {
            continue;
        };
        let Ok(wmodel) = SbxModel::parse(&wbytes) else {
            continue;
        };
        let ml = mount_name.to_ascii_lowercase();
        let tf = if ml.contains("drop") || ml.contains("back") || ml.contains("rear") {
            hardpoints[2].1
        } else if ml.contains("top") || ml.contains("roof") {
            hardpoints[1].1
        } else {
            hardpoints[0].1
        };
        let is_turret = wdf.yaw_rate.is_some() || ml.contains("turret");
        let w_lod = if is_turret {
            ModelLod::WeaponTurret
        } else {
            ModelLod::WeaponInternal
        };
        if let Ok(went) = spawn_sbx_model(
            commands,
            Some(bike_root),
            tf,
            &wmodel,
            w_lod,
            None,
            vfs,
            textures,
            meshes,
            materials,
            images,
        ) {
            commands.entity(went).insert(MountedWeapon);
            (commands.entity(went)).insert(MountedGun::new(slot_index, tf.rotation));
        }
    }

    let lamps = LampArt::new(meshes);
    for (kind, pos, facing) in [
        (LampKind::Headlight, Vec3::new(0.0, 1.22, 1.38), Vec3::Z),
        (LampKind::Tail, Vec3::new(0.0, 0.72, -0.62), Vec3::NEG_Z),
        (LampKind::Brake, Vec3::new(0.0, 0.72, -0.62), Vec3::NEG_Z),
    ] {
        lamps.spawn(
            commands, bike_root, kind, pos, facing, vfs, textures, materials, images,
        );
    }
    spawn_headlight_beam(commands, bike_root, Vec3::new(0.0, 1.22, 1.38));

    Ok(bike_root)
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_vehicle_chunks(
    commands: &mut Commands,
    parent: Entity,
    car_transform: Transform,
    cdf: &ChassisDef,
    paint_override: Option<&str>,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> RenderResult<Vec<(Entity, Vec3)>> {
    let body_geom = cdf
        .entity
        .geometry_files
        .first()
        .ok_or_else(|| RenderError::MissingAsset(format!("{} geometry", cdf.chassis.name)))?;
    let body_bytes = resolve_sbx_bytes(body_geom, vfs)?;
    let model = SbxModel::parse(&body_bytes)?;

    let paint =
        paint_override.or_else(|| cdf.chassis.stock_paint.as_ref().map(|p| p.file.as_str()));
    let mut mat_handles: Vec<Handle<StandardMaterial>> = Vec::with_capacity(model.materials.len());
    for (mat_idx, mat) in model.materials.iter().enumerate() {
        let is_paint = paint.is_some()
            && (mat_idx == 0
                || mat
                    .texture_name
                    .as_deref()
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(".tga")));
        let tex = if is_paint {
            textures
                .load(paint.unwrap(), TextureRole::VehiclePaint, vfs, images)
                .map(|(h, _)| h)
        } else if let Some(tn) = &mat.texture_name {
            textures
                .load(tn, TextureRole::VehiclePaint, vfs, images)
                .map(|(h, _)| h)
        } else {
            None
        };
        mat_handles.push(materials.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.83, 0.81),
            base_color_texture: tex,
            perceptual_roughness: 0.78,
            double_sided: true,
            cull_mode: None,
            ..default()
        }));
    }
    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.25, 0.22, 0.20),
        double_sided: true,
        cull_mode: None,
        ..default()
    });

    let car_mat = car_transform.to_matrix();
    let mut chunks = Vec::new();
    for (node_idx, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let ancestors = ancestor_names(&model, node_idx);
        if !ancestors.iter().any(|n| is_chunk_node_name(n)) {
            continue;
        }
        let world_tf = safe_transform_from_mat4(car_mat * model.world_transform(node_idx));
        let mut by_mat: BTreeMap<u16, Vec<(usize, &SbxFace)>> = BTreeMap::new();
        for (fi, face) in mesh.faces.iter().enumerate() {
            by_mat
                .entry(face.material_index)
                .or_default()
                .push((fi, face));
        }
        let chunk_root = commands
            .spawn((world_tf, Visibility::default(), ChildOf(parent)))
            .id();
        for (mat_idx, faces) in by_mat {
            let Some(bevy_mesh) = build_submesh(mesh, &faces) else {
                continue;
            };
            let mh = mat_handles
                .get(mat_idx as usize)
                .cloned()
                .unwrap_or_else(|| fallback_mat.clone());
            commands.spawn((
                Mesh3d(meshes.add(bevy_mesh)),
                MeshMaterial3d(mh),
                Transform::IDENTITY,
                ChildOf(chunk_root),
            ));
        }
        chunks.push((chunk_root, world_tf.translation));
    }
    Ok(chunks)
}

/// Extracts vehicle-local painted `BDY` LOD1 triangles and texture UVs for retail `paintdmg.tga`
/// dent stamping (`0x1006b6b0` -> `0x100eba20`, R2).
pub fn extract_bdy_uv_triangles(model: &SbxModel) -> Vec<BdyUvTriangle> {
    let mut tris = Vec::new();
    for (node_idx, node) in model.nodes.iter().enumerate() {
        if !should_render_node(model, node_idx, ModelLod::Lod1) {
            continue;
        }
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let node_world = model.world_transform(node_idx);
        for face in &mesh.faces {
            let mat_idx = face.material_index as usize;
            let is_paint = mat_idx == 0
                || model
                    .materials
                    .get(mat_idx)
                    .and_then(|m| m.texture_name.as_deref())
                    .is_some_and(|n| n.to_ascii_lowercase().ends_with(".tga"));
            if !is_paint {
                continue;
            }
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                mesh.vertices.get(face.vertex_indices[0] as usize),
                mesh.vertices.get(face.vertex_indices[1] as usize),
                mesh.vertices.get(face.vertex_indices[2] as usize),
            ) else {
                continue;
            };
            let uv0 = mesh
                .uvs
                .get(face.uv_indices[0] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]);
            let uv1 = mesh
                .uvs
                .get(face.uv_indices[1] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]);
            let uv2 = mesh
                .uvs
                .get(face.uv_indices[2] as usize)
                .copied()
                .unwrap_or([0.0, 0.0]);
            tris.push(BdyUvTriangle {
                p0: node_world.transform_point3(Vec3::from_array(v0)),
                p1: node_world.transform_point3(Vec3::from_array(v1)),
                p2: node_world.transform_point3(Vec3::from_array(v2)),
                uv0,
                uv1,
                uv2,
            });
        }
    }
    tris
}

fn intersect_segment_triangle_uv(
    orig: Vec3,
    dir: Vec3,
    max_t: f32,
    tri: &BdyUvTriangle,
) -> Option<(f32, [f32; 2])> {
    let e1 = tri.p1 - tri.p0;
    let e2 = tri.p2 - tri.p0;
    // Retail DLL 0x100ec005..0x100ec085: accept front-facing hits (face_normal dot dir < 0)
    // with 0 <= t <= 1 along the segment and barycentric bounds -0.01..=1.01 (0x100ec43c..0x100ec4b8).
    let face_n = e1.cross(e2);
    if face_n.dot(dir) >= 0.0 {
        return None;
    }
    let pvec = dir.cross(e2);
    let det = e1.dot(pvec);
    if det.abs() < 1e-6 {
        return None;
    }
    let inv_det = 1.0 / det;
    let tvec = orig - tri.p0;
    let u = tvec.dot(pvec) * inv_det;
    if !(-0.01..=1.01).contains(&u) {
        return None;
    }
    let qvec = tvec.cross(e1);
    let v = dir.dot(qvec) * inv_det;
    if v < -0.01 || u + v > 1.01 {
        return None;
    }
    let t = e2.dot(qvec) * inv_det;
    if !(0.0..=max_t).contains(&t) {
        return None;
    }
    let w = 1.0 - u - v;
    let tex_u = w * tri.uv0[0] + u * tri.uv1[0] + v * tri.uv2[0];
    let tex_v = w * tri.uv0[1] + u * tri.uv1[1] + v * tri.uv2[1];
    Some((t, [tex_u, tex_v]))
}

/// Casts retail segment `P + local_normal` toward `P - local_normal` against the vehicle's `BDY`
/// painted triangles to obtain the barycentric paint texture UV (`0x1006b6b0` -> `0x100eba20`).
/// Matches retail DLL `0x100ec005..0x100ec4b8`: a miss returns `None` (no dent stamped).
pub fn raycast_bdy_paint_uv(
    tris: &[BdyUvTriangle],
    local_point: Vec3,
    local_normal: Vec3,
) -> Option<[f32; 2]> {
    if tris.is_empty() {
        return None;
    }
    let n = local_normal.normalize_or_zero();
    if n.length_squared() < 1e-6 {
        return None;
    }
    let start = local_point + n;
    let end = local_point - n;
    let seg = end - start;
    let len = seg.length();
    if len < 1e-5 {
        return None;
    }
    let dir = seg / len;
    let mut best: Option<(f32, [f32; 2])> = None;
    for tri in tris {
        if let Some((t, uv)) = intersect_segment_triangle_uv(start, dir, len, tri)
            && best.is_none_or(|(bt, _)| t < bt)
        {
            best = Some((t, uv));
        }
    }
    best.map(|(_, uv)| uv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    fn channels_share_a_clock_and_missing_channels_keep_the_bind_pose() {
        let base = Transform::from_xyz(3.0, 1.0, 2.0).with_scale(Vec3::splat(2.0));
        let end = Quat::from_rotation_y(1.0);
        let mut clip = SbxAnimClip {
            duration: 1.0,
            rotations: vec![(0.0, Quat::IDENTITY), (1.0, -end)],
            positions: vec![],
            scales: vec![],
        };
        let open = sample_sbx_clip_clamped(&clip, 1.0, base);
        assert!(open.rotation.dot(end).abs() > 0.9999);
        assert_eq!(open.translation, base.translation);
        assert_eq!(open.scale, base.scale);
        assert_eq!(sample_sbx_clip(&clip, 1.0, base).rotation, Quat::IDENTITY);
        clip.positions = vec![(0.0, Vec3::ZERO), (2.0, Vec3::X)];
        let midway = sample_sbx_clip(&clip, 1.0, base);
        assert!(midway.rotation.dot(end).abs() > 0.9999);
        assert_eq!(midway.translation, Vec3::X * 0.5);
        clip.rotations.clear();
        assert_eq!(
            sample_sbx_clip_clamped(&clip, 2.0, open).rotation,
            open.rotation
        );
    }

    #[test]
    fn flashing_uv_keys_keep_holds_and_return_to_the_first_frame() {
        let keys = [
            (0.0, Vec2::ZERO),
            (0.25, Vec2::ZERO),
            (0.5, Vec2::Y),
            (1.0, Vec2::ZERO),
        ];
        assert_eq!(sample_uv_offsets(&keys, 0.125), Vec2::ZERO);
        assert_eq!(sample_uv_offsets(&keys, 1.5), Vec2::Y);
        assert_eq!(sample_uv_offsets(&keys, 2.0), Vec2::ZERO);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_vehicle_handguns_mount_under_the_car_and_kick_at_the_muzzle() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut world = World::new();
        let car = world.spawn_empty().id();
        let eye = Vec3::new(0.35, 1.45, -0.21);
        let mut textures = TextureCache::new();
        let mut meshes = Assets::default();
        let mut materials = Assets::default();
        let mut images = Assets::default();
        for (side, sign) in [(HandgunSide::Left, 1.0), (HandgunSide::Right, -1.0)] {
            let muzzle = spawn_vehicle_pov_handgun(
                &mut world.commands(),
                car,
                eye,
                side,
                &vfs,
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .unwrap();
            world.flush();
            let root = world.get::<SbxAnimatedNode>(muzzle).unwrap().rig_root;
            assert_eq!(world.get::<ChildOf>(root).unwrap().parent(), car);
            assert_eq!(world.get::<Transform>(root).unwrap().translation, eye);
            assert_eq!(world.get::<VehiclePovHandgunRig>(root).unwrap().side, side);
            assert_eq!(world.get::<Visibility>(root), Some(&Visibility::Hidden));

            let point = |draw, recoil| {
                let mut p = Vec3::ZERO;
                let mut entity = muzzle;
                while entity != root {
                    let tf = if let Some(node) = world.get::<SbxAnimatedNode>(entity) {
                        assert!(!node.clips.is_empty());
                        sample_vehicle_handgun(node, draw, recoil)
                    } else {
                        *world.get::<Transform>(entity).unwrap()
                    };
                    p = tf.transform_point(p);
                    entity = world.get::<ChildOf>(entity).unwrap().parent();
                }
                p
            };
            let ready = point(1.0, 0.0);
            assert!(point(0.0, 0.0).y < -0.5);
            assert!(ready.x * sign > 0.4, "{side:?}: {ready:?}");
            assert!(point(1.0, 0.4).y > ready.y + 0.15);
            assert!(point(1.0, 1.0).distance(ready) < 0.001);
        }
        assert!(!meshes.is_empty());
        assert!(textures.missing.is_empty());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_rigs_keep_the_late_parent_and_match_d3d_bind_rotation() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for file in ["taurus.sbx", "skye.sbx", "dickie.sbx", "sheriff.sbx"] {
            let model = SbxModel::parse(&vfs.read_bytes(file).unwrap()).unwrap();
            let parents = rig_parents(&model);
            let skeleton = model.find_node("skel_total").unwrap();
            let correction = model.find_node("Old_Lod_Object").unwrap();
            assert_eq!(parents[skeleton], Some(correction));
            let thigh = &model.nodes[model.find_node("jnt32").unwrap()];
            let bind = safe_transform_from_mat4(mat4_from_d3d_rows(&thigh.local_transform));
            // Clip 0 starts in each character's own bind pose. Forward clip 6
            // shares Taurus's thigh keys even on rigs with a different bind.
            let SbxNodeAnim::Transform { rotations, .. } = &thigh.animations[0] else {
                panic!()
            };
            let bind_key = sbx_rotation(rotations[0].value, Quat::IDENTITY);
            assert!(bind_key.dot(bind.rotation).abs() > 0.9999, "{file}");

            let SbxNodeAnim::Transform { rotations, .. } = &thigh.animations[6] else {
                panic!()
            };
            let start = sbx_rotation(rotations[0].value, Quat::IDENTITY);
            assert!(
                rotations
                    .iter()
                    .any(|k| start.dot(sbx_rotation(k.value, start)).abs() < 0.95),
                "{file} clip 6 should move the thigh"
            );
            for clip in [4, 5, 7] {
                let travel = |index: usize| {
                    let SbxNodeAnim::Transform { positions, .. } =
                        &model.nodes[index].animations[clip]
                    else {
                        panic!()
                    };
                    Vec3::from_array(positions.last().unwrap().value)
                        - Vec3::from_array(positions[0].value)
                };
                assert!(
                    (travel(skeleton) + travel(correction)).length() < 0.05,
                    "{file} clip {clip}"
                );
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn colightn_lod1_skips_lod2_lod3_hulk_chunk_vpit() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("colightn.sbx").unwrap()).unwrap();
        let kept: Vec<&str> = (0..model.nodes.len())
            .filter(|&i| should_render_node(&model, i, ModelLod::Lod1))
            .map(|i| model.nodes[i].name.as_str())
            .collect();
        assert_eq!(kept, vec!["COL11_BDY"]);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn colightn_vpit_hood_renders_only_h_vpit_hood() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("colightn.sbx").unwrap()).unwrap();
        let kept: Vec<&str> = (0..model.nodes.len())
            .filter(|&i| should_render_node(&model, i, ModelLod::VpitHood))
            .map(|i| model.nodes[i].name.as_str())
            .collect();
        assert_eq!(kept, vec!["Hood"]);

        // Also verify spawn_vehicle_with_opts spawns a hidden painted VpitHood child.
        let vdf = i82_formats::ascii::parse_vdf(&decode_i82_text(
            &vfs.read_bytes("litstock.vdf").unwrap(),
        ))
        .unwrap();
        let cdf = i82_formats::ascii::parse_cdf(&decode_i82_text(
            &vfs.read_bytes("colightn.cdf").unwrap(),
        ))
        .unwrap();
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        let mut textures = TextureCache::new();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                    let mut commands = world.commands();
                    spawn_vehicle_with_opts(
                        &mut commands,
                        None,
                        Transform::IDENTITY,
                        &vdf,
                        &cdf,
                        ModelLod::Lod1,
                        None,
                        &[],
                        &vfs,
                        &mut textures,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                    .expect("spawn_vehicle_with_opts should succeed");
                });
            });
        });
        world.flush();

        let vpit_hidden_count = world
            .query::<(&VehicleCockpitVpit, &Visibility)>()
            .iter(&world)
            .filter(|(_, vis)| **vis == Visibility::Hidden)
            .count();
        assert!(
            vpit_hidden_count >= 2,
            "expected both H_VPIT/Hood and cvpitdef.sbx tagged (VehicleCockpitVpit, Visibility::Hidden), got {vpit_hidden_count}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn aaeptwr1_dead_lod_renders_h_dead_ruins() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("aaeptwr1.sbx").unwrap()).unwrap();
        let kept: Vec<&str> = (0..model.nodes.len())
            .filter(|&i| should_render_node(&model, i, ModelLod::Dead))
            .map(|i| model.nodes[i].name.as_str())
            .collect();
        assert!(
            !kept.is_empty(),
            "aaeptwr1.sbx should render H_DEAD ruin meshes"
        );
        assert!(
            kept.iter().any(|n| n.eq_ignore_ascii_case("DTowerBase1")),
            "expected DTowerBase1 in H_DEAD ruins, got {kept:?}"
        );
        assert!(
            !kept.iter().any(|n| n.eq_ignore_ascii_case("TowerBase")),
            "H_DEAD should exclude intact H_LOD1 TowerBase, got {kept:?}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn a_vctlr1_excludes_h_chunks_from_intact_lod1() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("a_vctlr1.sbx").unwrap()).unwrap();
        let kept: Vec<&str> = (0..model.nodes.len())
            .filter(|&i| should_render_node(&model, i, ModelLod::Lod1))
            .map(|i| model.nodes[i].name.as_str())
            .collect();
        assert!(
            kept.iter().any(|n| n.eq_ignore_ascii_case("HG1_BLD1_1")),
            "expected intact HG1_BLD1_1 in a_vctlr1 Lod1, got {kept:?}"
        );
        assert!(
            !kept.iter().any(|n| n.eq_ignore_ascii_case("cube1")),
            "a_vctlr1 Lod1 must exclude H_CHUNKS debris cube1..cube4, got {kept:?}"
        );
        assert!(is_chunk_node_name("H_CHUNK"));
        assert!(is_chunk_node_name("H_CHUNKS"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn a_vslip1_dead_lod_excludes_h_lod3alt_when_h_lod1alt_exists() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("a_vslip1.sbx").unwrap()).unwrap();
        let kept: Vec<&str> = (0..model.nodes.len())
            .filter(|&i| should_render_node(&model, i, ModelLod::Dead))
            .map(|i| model.nodes[i].name.as_str())
            .collect();
        assert!(
            kept.iter().any(|n| n.eq_ignore_ascii_case("HT1ABLD1")),
            "expected high-LOD H_LOD1ALT ruin HT1ABLD1 in a_vslip1 Dead LOD, got {kept:?}"
        );
        assert!(
            !kept.iter().any(|n| n.eq_ignore_ascii_case("HT3ABLD1")),
            "a_vslip1 Dead LOD must not stack low-LOD H_LOD3ALT HT3ABLD1 on top of H_LOD1ALT, got {kept:?}"
        );
    }

    #[test]
    fn cockpit_gauge_mesh_crops_width_and_u_accurately() {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![
                [0.372, 0.016, 0.0],
                [-0.372, 0.016, 0.0],
                [-0.372, -0.016, 0.0],
                [0.372, -0.016, 0.0],
            ],
        )
        .with_inserted_attribute(
            Mesh::ATTRIBUTE_UV_0,
            vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
        );

        // Down to nothing first: the edge has to come back from there.
        for frac in [0.1, 0.0, 0.5] {
            update_cockpit_gauge_mesh(&mut mesh, 0.372, -0.372, frac);
        }
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("missing positions");
        };
        let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("missing uvs");
        };
        assert!((pos[0][0] - 0.372).abs() < 1e-5);
        assert!(
            pos[1][0].abs() < 1e-5,
            "half width expected 0.0, got {}",
            pos[1][0]
        );
        assert!(
            (uvs[1][0] - 0.5).abs() < 1e-5,
            "u expected 0.5, got {}",
            uvs[1][0]
        );
        assert!((uvs[0][0] - 0.0).abs() < 1e-5);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn lisbon_camera_vpit_handle_prefix_and_csx420xn_hood() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for name in ["calisbon.sbx", "cccameon.sbx"] {
            let model = SbxModel::parse(&vfs.read_bytes(name).unwrap()).unwrap();
            let idx = find_vpit_handle(&model)
                .unwrap_or_else(|| panic!("{name} should match H_VPITHANDLE* prefix"));
            let tf = safe_transform_from_mat4(model.world_transform(idx));
            assert!(
                tf.scale.x < 0.85,
                "{name} H_VPITHANDLE* should have cockpit scale < 0.85, got {:?}",
                tf.scale
            );
        }
        let sx = SbxModel::parse(&vfs.read_bytes("csx420xn.sbx").unwrap()).unwrap();
        let vpit_kept: Vec<&str> = (0..sx.nodes.len())
            .filter(|&i| should_render_node(&sx, i, ModelLod::VpitHood))
            .map(|i| sx.nodes[i].name.as_str())
            .collect();
        assert!(
            !vpit_kept.is_empty(),
            "csx420xn.sbx should render Hood under H_POV in ModelLod::VpitHood"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave251_cockpit_eye_sits_at_the_drivers_eye() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = LocalDirProvider::open(&dir).unwrap();
        // Small Lansell and Stein (no handle), Clydesdale and Palomino (a few cm off), Viper (fine).
        for (name, scale) in [
            ("celansel", 0.55),
            ("cestein", 0.55),
            ("cfdclydn", 1.0),
            ("cfpalmnn", 0.6),
            ("clperrig", 0.53),
        ] {
            let cdf = vfs.read_bytes(&format!("{name}.cdf")).unwrap();
            let cdf =
                i82_formats::ascii::parse_cdf(&i82_formats::ascii::decode_i82_text(&cdf)).unwrap();
            let body = resolve_sbx_bytes(&cdf.entity.geometry_files[0], &vfs).unwrap();
            let body = SbxModel::parse(&body).unwrap();
            let pov = body.world_transform(body.find_node("H_POV").unwrap());
            let tf = cockpit_transform(&body);
            let eye = tf.transform_point(COCKPIT_EYE);
            assert!(eye.distance(pov.w_axis.truncate()) < 1e-3, "{name}: {eye}");
            assert!((tf.scale.x - scale).abs() < 0.001, "{name}: {}", tf.scale);
        }
    }

    #[test]
    fn cockpit_panel_compositors_draw_selected_lamp_ammo_and_mirrored_radar_blip() {
        let mut wpn_dst = vec![0u8; 128 * 128 * 4];
        let base_wpn = vec![20u8; 128 * 128 * 4];
        let icons = std::collections::HashMap::new();
        composite_cockpit_weapons_panel(
            &mut wpn_dst,
            &base_wpn,
            &icons,
            &icons,
            &[(0, true, 1.0)],
            &[(2, true, 0.5)],
        );
        // Row 0 selected cyan lamp at (13, 13)
        let li = (13 * 128 + 13) * 4;
        assert!(
            wpn_dst[li + 1] > 200 && wpn_dst[li + 2] > 200,
            "cyan lamp should be lit"
        );
        // Row 0 green ammo box at (77, 13)
        let ai = (13 * 128 + 77) * 4;
        assert!(wpn_dst[ai + 1] > 180, "green ammo box should be filled");

        // Radar blip at rel_x = +0.5 (right) maps to x = 32 - 13 = 19 (u=1 is screen-left)
        let mut rdr_dst = vec![0u8; 64 * 64 * 4];
        let base_rdr = vec![0u8; 64 * 64 * 4];
        composite_cockpit_radar_panel(
            &mut rdr_dst,
            &base_rdr,
            Some(0.0),
            &[(0.5, 0.0, [255, 40, 40], Some([255, 255, 0]))],
        );
        let bi = (32 * 64 + 19) * 4;
        assert_eq!(
            [rdr_dst[bi], rdr_dst[bi + 1], rdr_dst[bi + 2]],
            [255, 40, 40]
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn aastsw00_switch_spawns_switch_anim_node_not_ambient() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("aastsw00.sbx").unwrap()).unwrap();
        assert!(
            sbx_has_moving_animation(&model),
            "retail aastsw00.sbx switch lever must carry multi-keyframe animation"
        );

        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        let mut textures = TextureCache::new();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                    let mut commands = world.commands();
                    spawn_sbx_switch_prop(
                        &mut commands,
                        None,
                        Transform::IDENTITY,
                        &model,
                        ModelLod::Lod1,
                        42,
                        &vfs,
                        &mut textures,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                    .expect("spawn_sbx_switch_prop should succeed");
                });
            });
        });
        world.flush();

        let switch_nodes: Vec<(SwitchAnimNode, SbxAnimatedNode)> = world
            .query::<(&SwitchAnimNode, &SbxAnimatedNode)>()
            .iter(&world)
            .map(|(s, a)| (*s, a.clone()))
            .collect();
        assert!(
            !switch_nodes.is_empty(),
            "aastsw00.sbx must tag animated lever nodes with SwitchAnimNode"
        );
        assert_eq!(
            world.query::<&AmbientPropAnimNode>().iter(&world).count(),
            0,
            "Switch_Object must not be tagged with looping AmbientPropAnimNode"
        );
        assert_eq!(
            world.query::<&GateAnimNode>().iter(&world).count(),
            0,
            "Switch_Object must not be tagged with GateAnimNode"
        );
        let mut found_moving_clip = false;
        for (sw, anim) in &switch_nodes {
            assert_eq!(sw.prop_id, 42);
            assert_eq!(sw.progress, 0.0);
            if let Some(clip) = anim.clips.first() {
                let dur = sbx_clip_duration(clip);
                let closed = sample_sbx_clip_clamped(clip, 0.0, anim.base_transform);
                let open = sample_sbx_clip_clamped(clip, 1.0, anim.base_transform);
                if dur > 0.0
                    && ((closed.translation - open.translation).length() > 1e-4
                        || closed.rotation.angle_between(open.rotation) > 1e-3)
                {
                    found_moving_clip = true;
                }
            }
        }
        assert!(
            found_moving_clip,
            "at least one SwitchAnimNode clip 0 must move between closed (0.0) and open (1.0)"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn cvpitdef_tags_g_arrow_as_vehicle_cockpit_arrow() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("cvpitdef.sbx").unwrap()).unwrap();
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        let mut textures = TextureCache::new();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                    let mut commands = world.commands();
                    spawn_sbx_model(
                        &mut commands,
                        None,
                        Transform::IDENTITY,
                        &model,
                        ModelLod::Lod1,
                        None,
                        &vfs,
                        &mut textures,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                    .expect("spawn cvpitdef.sbx should succeed");
                });
            });
        });
        world.flush();

        let arrows: Vec<(VehicleCockpitArrow, Visibility)> = world
            .query::<(&VehicleCockpitArrow, &Visibility)>()
            .iter(&world)
            .map(|(a, v)| (*a, *v))
            .collect();
        assert_eq!(
            arrows.len(),
            1,
            "cvpitdef.sbx must tag G_ARROW as VehicleCockpitArrow"
        );
        assert_eq!(
            arrows[0].1,
            Visibility::Hidden,
            "G_ARROW must start hidden until an off-axis target or beacon is active"
        );
        let windshields: Vec<VehicleCockpitWindshield> = world
            .query::<&VehicleCockpitWindshield>()
            .iter(&world)
            .cloned()
            .collect();
        assert_eq!(
            windshields.len(),
            1,
            "cvpitdef.sbx must tag Windshield as VehicleCockpitWindshield"
        );
    }

    #[test]
    fn windscreen_paint_lies_where_it_hit_adds_up_and_fades() {
        let base = [20u8, 30, 40, 20].repeat(64 * 64);
        let splat = [240u8, 220, 30, 150].repeat(16 * 16);
        let glass = |marks: &[[u8; 3]]| {
            let mut out = vec![0u8; 64 * 64 * 4];
            composite_cockpit_windshield(&mut out, &base, &splat, marks.iter().copied());
            move |x: usize, y: usize| <[u8; 4]>::try_from(&out[(y * 64 + x) * 4..][..4]).unwrap()
        };
        let clean = [20, 30, 40, 20];
        let one = glass(&[[3, 47, 0]]);
        assert_eq!(
            (one(3, 47), one(18, 62)),
            ([240, 220, 30, 170], [240, 220, 30, 170])
        );
        assert_eq!((one(2, 47), one(19, 62), one(30, 5)), (clean, clean, clean));
        let two = glass(&[[3, 47, 0], [10, 40, 0]]);
        assert_eq!(
            (two(12, 50)[3], two(4, 60)[3], two(20, 41)[3]),
            (255, 170, 170)
        );
        assert_eq!(glass(&[[3, 47, 100]])(5, 50), [240, 220, 30, 70]);
        assert_eq!(glass(&[[3, 47, 200]])(5, 50), clean);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn cut_motorcycle_spawns_original_cce_bik1_five_meshes_plus_rear_wheel() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut textures = TextureCache::new();

        let mut queue = bevy::ecs::world::CommandQueue::default();
        {
            let mut commands = Commands::new(&mut queue, &world);
            let root = spawn_cut_motorcycle(
                &mut commands,
                None,
                Transform::IDENTITY,
                false,
                &[],
                &vfs,
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .expect("spawn_cut_motorcycle from ccelpasn.sbx CCE_BIK1");
            assert!(root != Entity::PLACEHOLDER);
        }
        queue.apply(&mut world);

        let wheels: Vec<VehicleWheel> = world
            .query::<&VehicleWheel>()
            .iter(&world)
            .copied()
            .collect();
        assert_eq!(
            wheels.len(),
            2,
            "Cut motorcycle must have front + rear original wheels"
        );
        assert!(wheels.iter().any(|w| w.is_front) && wheels.iter().any(|w| !w.is_front));
        assert!(
            world.query::<&Mesh3d>().iter(&world).count() >= 6,
            "Cut motorcycle must spawn all original CCE_BIK1 parts plus cloned rear wheel"
        );
        assert_eq!(
            world.query::<&VehicleRegenGlow>().iter(&world).count(),
            1,
            "Cut motorcycle must include retail VehicleRegenGlow shell"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn vegas_facade_lightmap_matches_all_14_dll_textures_and_composites_emissive_windows() {
        for name in [
            "lv_lfac1.bmp",
            "lv_lfac3.bmp",
            "lv_lfac4.bmp",
            "lv_lfac7.bmp",
            "lv_lfac12.bmp",
            "lv_lfac13.bmp",
            "lv_lfac16.bmp",
            "lv_lfac19.bmp",
            "lv_lfac21.bmp",
            "lv_cfac4.bmp",
            "lv_cfac11.bmp",
            "lv_cfac13.bmp",
        ] {
            assert_eq!(
                vegas_facade_lightmap(name).map(|(_, l)| l),
                Some("dplights.bmp"),
                "{name} must map to dplights.bmp per DLL 0x1013da92..0x1013dc7e"
            );
        }
        assert_eq!(
            vegas_facade_lightmap("lvwwosth.bmp"),
            Some(("lvwwosth.tga", "dp_wosth.bmp"))
        );
        assert_eq!(
            vegas_facade_lightmap("LVWWOSTH.TGA"),
            Some(("lvwwosth.tga", "dp_wosth.bmp"))
        );
        assert!(vegas_facade_lightmap("g_wall.bmp").is_none());

        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let (base_img, em_img) =
            composite_vegas_facade_lightmap("lv_lfac1.tga", "dplights.bmp", false, &vfs)
                .expect("composite lv_lfac1.tga + dplights.bmp");
        assert_eq!(base_img.width(), 64);
        assert_eq!(em_img.width(), 64);
        let em_bytes = em_img.data.as_ref().expect("emissive rgba bytes");
        let lit_pixels = em_bytes
            .chunks_exact(4)
            .filter(|px| px[0] > 16 || px[1] > 16 || px[2] > 16)
            .count();
        let dark_pixels = em_bytes
            .chunks_exact(4)
            .filter(|px| px[0] == 0 && px[1] == 0 && px[2] == 0)
            .count();
        assert!(
            lit_pixels > 0 && dark_pixels > 0,
            "lv_lfac1.tga + dplights.bmp must light window cutouts ({lit_pixels}) while keeping concrete dark ({dark_pixels})"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wheel_lod_spawns_blown_rim_materials_from_whl_side_and_whl_edge() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let bytes = vfs.read_bytes("wxbusn.sbx").expect("read wxbusn.sbx");
        let model = SbxModel::parse(&bytes).expect("parse wxbusn.sbx");
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut textures = TextureCache::new();

        let mut queue = bevy::ecs::world::CommandQueue::default();
        let wheel_root = {
            let mut commands = Commands::new(&mut queue, &world);
            spawn_sbx_model(
                &mut commands,
                None,
                Transform::IDENTITY,
                &model,
                ModelLod::Wheel { left: true },
                None,
                &vfs,
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .expect("spawn wheel LOD")
        };
        queue.apply(&mut world);

        let rims: Vec<(VehicleWheelRimMesh, Transform)> = world
            .query::<(&VehicleWheelRimMesh, &Transform)>()
            .iter(&world)
            .map(|(r, tf)| (r.clone(), *tf))
            .collect();
        assert!(
            !rims.is_empty(),
            "ModelLod::Wheel must tag wheel submeshes with VehicleWheelRimMesh"
        );
        for (rim, tf) in &rims {
            assert_eq!(rim.wheel_entity, wheel_root);
            assert_ne!(rim.intact_mat, rim.blown_mat);
            assert!(!rim.is_blown);
            assert_eq!(
                tf.translation,
                Vec3::ZERO,
                "DLL 0x1005f1fe overwrites wheel root matrix with WHL* dummy, discarding H_TOTAL/WAUTO export X-offsets"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn pn_triangle_subdivision_rounds_organic_box_and_preserves_creases_and_ped_head() {
        let cube_verts = vec![
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        let tris: &[[u16; 3]] = &[
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [2, 3, 7],
            [2, 7, 6],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        let faces: Vec<SbxFace> = tris
            .iter()
            .map(|&vi| SbxFace {
                vertex_indices: vi,
                normal_indices: [0, 0, 0],
                uv_indices: [0, 0, 0],
                material_index: 0,
            })
            .collect();
        let sbx_mesh = SbxMesh {
            vertices: cube_verts,
            normals: vec![[0.0, 1.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            vertex_colors: vec![],
            faces,
        };
        let face_refs: Vec<(usize, &SbxFace)> = sbx_mesh.faces.iter().enumerate().collect();
        let organic = build_submesh_subdivided(
            &sbx_mesh,
            &face_refs,
            SubdivisionMode::Organic,
            3,
            RenderAssetUsages::MAIN_WORLD,
        )
        .expect("organic subdivision");
        assert_eq!(organic.count_vertices(), 12 * 9 * 3);
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(org_pos)) =
            organic.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("missing positions");
        };
        let max_face_bulge = org_pos
            .iter()
            .map(|p| p[0].abs().max(p[1].abs()).max(p[2].abs()))
            .fold(0.0_f32, f32::max);
        assert!(
            max_face_bulge > 1.08,
            "Organic PN-triangles must curve flat 90° box faces outward into a rounded silhouette (got max coord {max_face_bulge})"
        );

        let creased = build_submesh_subdivided(
            &sbx_mesh,
            &face_refs,
            SubdivisionMode::CreaseAware,
            2,
            RenderAssetUsages::MAIN_WORLD,
        )
        .expect("crease-aware subdivision");
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(cr_pos)) =
            creased.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("missing creased positions");
        };
        let max_creased = cr_pos
            .iter()
            .map(|p| p[0].abs().max(p[1].abs()).max(p[2].abs()))
            .fold(0.0_f32, f32::max);
        assert!(
            (max_creased - 1.0).abs() < 1e-4,
            "CreaseAware must keep 90° architectural corners flat (got {max_creased})"
        );

        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let ped_bytes = vfs.read_bytes("taurus.sbx").expect("read taurus.sbx");
        let ped_model = SbxModel::parse(&ped_bytes).expect("parse taurus.sbx");
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut classic_tex = TextureCache::new();
        let mut enhanced_tex = TextureCache::new();
        enhanced_tex.mesh_subdivision = true;
        enhanced_tex.enhanced_lighting = true;

        let mut q1 = bevy::ecs::world::CommandQueue::default();
        {
            let mut cmds = Commands::new(&mut q1, &world);
            spawn_sbx_animated_rig(
                &mut cmds,
                None,
                Transform::IDENTITY,
                &ped_model,
                ModelLod::Lod1,
                &vfs,
                &mut classic_tex,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .expect("classic taurus");
        }
        q1.apply(&mut world);
        let classic_tris: usize = world
            .query::<&Mesh3d>()
            .iter(&world)
            .filter_map(|m| meshes.get(&m.0).map(|mesh| mesh.count_vertices() / 3))
            .sum();

        let mut world2 = World::new();
        let mut q2 = bevy::ecs::world::CommandQueue::default();
        {
            let mut cmds = Commands::new(&mut q2, &world2);
            spawn_sbx_animated_rig(
                &mut cmds,
                None,
                Transform::IDENTITY,
                &ped_model,
                ModelLod::Lod1,
                &vfs,
                &mut enhanced_tex,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .expect("enhanced rounded taurus");
        }
        q2.apply(&mut world2);
        let enhanced_tris: usize = world2
            .query::<&Mesh3d>()
            .iter(&world2)
            .filter_map(|m| meshes.get(&m.0).map(|mesh| mesh.count_vertices() / 3))
            .sum();
        assert_eq!(
            enhanced_tris,
            classic_tris * 9,
            "Organic n=3 subdivision must 9x-tessellate Taurus pedestrian rig ({classic_tris} -> {enhanced_tris})"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave142_bdy_uv_raycast_hits_retail_lightning_body_panel() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let bytes = resolve_sbx_bytes("colightn.sbx", &vfs).expect("colightn.sbx");
        let model = SbxModel::parse(&bytes).expect("parse colightn.sbx");
        let tris = extract_bdy_uv_triangles(&model);
        assert!(
            tris.len() > 20,
            "expected painted BDY triangles on colightn.sbx, got {}",
            tris.len()
        );
        // Pick a real front-facing triangle from colightn.sbx and probe along its outward normal.
        let tri = tris
            .iter()
            .find(|t| (t.p1 - t.p0).cross(t.p2 - t.p0).length() > 0.05)
            .expect("non-degenerate BDY triangle");
        let center = (tri.p0 + tri.p1 + tri.p2) * (1.0 / 3.0);
        let normal = (tri.p1 - tri.p0).cross(tri.p2 - tri.p0).normalize();
        let uv = raycast_bdy_paint_uv(&tris, center, normal)
            .expect("exterior impact along triangle normal must resolve BDY UV");
        assert!(uv[0].is_finite() && uv[1].is_finite());
        // A ray completely outside the chassis must return None (retail 0x100ec005 miss skips mark).
        assert!(
            raycast_bdy_paint_uv(&tris, Vec3::new(50.0, 50.0, 50.0), Vec3::X).is_none(),
            "miss outside chassis must return None"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave147_headlight_projector_anchors_at_sbx_hlgtl_with_retail_cone() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let vdf = i82_formats::ascii::parse_vdf(&i82_formats::ascii::decode_i82_text(
            &vfs.read_bytes("litstock.vdf").unwrap(),
        ))
        .unwrap();
        let cdf = i82_formats::ascii::parse_cdf(&i82_formats::ascii::decode_i82_text(
            &vfs.read_bytes("colightn.cdf").unwrap(),
        ))
        .unwrap();
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut textures = TextureCache::new();
        {
            let mut commands = world.commands();
            spawn_vehicle(
                &mut commands,
                None,
                Transform::IDENTITY,
                &vdf,
                &cdf,
                &vfs,
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .unwrap();
        }
        world.flush();
        let projectors: Vec<(&Transform, &SpotLight)> = world
            .query_filtered::<(&Transform, &SpotLight), With<VehicleHeadlightProjector>>()
            .iter(&world)
            .collect();
        assert_eq!(
            projectors.len(),
            1,
            "retail DLL 0x10057668 spawns exactly ONE headlight projector at HLGTL"
        );
        let (tf, spot) = projectors[0];
        assert!(
            tf.translation.x > 0.5 && tf.translation.z > 2.5,
            "colightn HLGTL must anchor on +X left front (~+0.68, 0.77, 2.73), got {:?}",
            tf.translation
        );
        assert!((spot.range - 60.0).abs() < 1e-3);
        assert!((spot.inner_angle - 25.0_f32.to_radians()).abs() < 1e-4);
        assert!((spot.outer_angle - 37.5_f32.to_radians()).abs() < 1e-4);
        let mut query = world.query::<&VehicleLamp>();
        let lamps: Vec<_> = query.iter(&world).collect();
        for kind in [LampKind::Headlight, LampKind::Tail, LampKind::Brake] {
            // Tail and brake lamps shine backwards from the rear of the car.
            let forward = if kind == LampKind::Headlight {
                1.0
            } else {
                -1.0
            };
            let found: Vec<_> = lamps.iter().filter(|l| l.kind == kind).collect();
            assert_eq!(found.len(), 2, "{kind:?}");
            assert!(
                found
                    .iter()
                    .all(|l| l.facing.z * forward > 0.9 && l.anchor.z * forward > 2.0)
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave152_vehicle_silhouette_shadow_projects_real_sbx_footprint() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("colightn.sbx").unwrap()).unwrap();
        let (img, sw, sl, cx, cz) =
            build_vehicle_silhouette_shadow(&model).expect("colightn silhouette shadow");
        assert!(sw > 1.8 && sw < 3.5, "expected car width, got {sw}");
        assert!(sl > 4.0 && sl < 7.0, "expected car length, got {sl}");
        assert!(cx.abs() < 0.4 && cz.abs() < 0.6);
        let data = img.data.as_deref().expect("rgba silhouette pixels");
        let opaque_pixels = data.chunks_exact(4).filter(|px| px[3] >= 100).count();
        let transparent_pixels = data.chunks_exact(4).filter(|px| px[3] == 0).count();
        assert!(
            opaque_pixels > 2000 && transparent_pixels > 1000,
            "silhouette must cover interior and stay transparent outside chassis: opaque={opaque_pixels}, clear={transparent_pixels}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave219_all_33_retail_vehicles_and_64_paints_spawn_cleanly() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut paint_count = 0usize;
        let mut anomalies = Vec::new();

        // 1) Verify all custom `.tga` liveries in `paint/` decode cleanly with finite RGBA dimensions
        let paint_dir = dir.join("paint");
        if let Ok(rd) = std::fs::read_dir(&paint_dir) {
            for ent in rd.flatten() {
                let path = ent.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if !name.to_ascii_lowercase().ends_with(".tga") {
                    continue;
                }
                paint_count += 1;
                match std::fs::read(&path)
                    .ok()
                    .and_then(|b| i82_formats::image_fmt::decode_texture_by_ext(name, &b).ok())
                {
                    Some(dec) if dec.width >= 32 && dec.height >= 32 => {}
                    Some(dec) => anomalies.push(format!(
                        "paint/{name}: tiny dimensions {}x{}",
                        dec.width, dec.height
                    )),
                    None => anomalies.push(format!("paint/{name}: failed TGA decode")),
                }
            }
        }
        assert!(
            paint_count >= 64,
            "expected all 64 retail paint/*.tga liveries, found {paint_count}"
        );

        // 2) Verify every stock retail vehicle `.vdf` spawns intact LOD1 meshes + valid silhouette shadow
        let mut vdf_checked = 0usize;
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());

        for name in vfs.list_files() {
            let low = name.to_ascii_lowercase();
            if !low.ends_with(".vdf") || !low.contains("stock") {
                continue;
            }
            let Ok(vbytes) = vfs.read_bytes(&name) else {
                continue;
            };
            let Ok(vdf) =
                i82_formats::ascii::parse_vdf(&i82_formats::ascii::decode_i82_text(&vbytes))
            else {
                anomalies.push(format!("{name}: parse_vdf failed"));
                continue;
            };
            let cdf_name = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                vdf.chassis.to_ascii_lowercase()
            } else {
                format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
            };
            let Ok(cbytes) = vfs.read_bytes(&cdf_name) else {
                anomalies.push(format!("{name}: missing {cdf_name}"));
                continue;
            };
            let Ok(cdf) =
                i82_formats::ascii::parse_cdf(&i82_formats::ascii::decode_i82_text(&cbytes))
            else {
                anomalies.push(format!("{name}: parse_cdf failed for {cdf_name}"));
                continue;
            };
            let Some(sbx_raw) = cdf.entity.geometry_files.first() else {
                anomalies.push(format!("{name}: empty geometry_files in {cdf_name}"));
                continue;
            };
            let sbx_name = sbx_raw.to_ascii_lowercase().replace(".six", ".sbx");
            let Ok(sbytes) = vfs.read_bytes(&sbx_name) else {
                anomalies.push(format!("{name}: missing {sbx_name}"));
                continue;
            };
            let Ok(model) = SbxModel::parse(&sbytes) else {
                anomalies.push(format!("{name}: SbxModel::parse failed for {sbx_name}"));
                continue;
            };
            if build_vehicle_silhouette_shadow(&model).is_none() {
                anomalies.push(format!(
                    "{name} ({sbx_name}): silhouette shadow returned None"
                ));
            }
            let mut meshes = world.remove_resource::<Assets<Mesh>>().unwrap();
            let mut materials = world.remove_resource::<Assets<StandardMaterial>>().unwrap();
            let mut images = world.remove_resource::<Assets<Image>>().unwrap();
            let mut tex_cache = TextureCache::default();
            let spawned = {
                let mut cmds = world.commands();
                spawn_vehicle_with_opts(
                    &mut cmds,
                    None,
                    Transform::IDENTITY,
                    &vdf,
                    &cdf,
                    ModelLod::Lod1,
                    None,
                    &[],
                    &vfs,
                    &mut tex_cache,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            };
            world.insert_resource(meshes);
            world.insert_resource(materials);
            world.insert_resource(images);
            world.flush();
            if let Err(err) = spawned {
                anomalies.push(format!("{name}: spawn_vehicle_with_opts error: {err}"));
            }
            vdf_checked += 1;
        }
        assert!(
            vdf_checked >= 25,
            "expected >=25 *stock.vdf retail vehicles, checked {vdf_checked}"
        );
        assert!(
            anomalies.is_empty(),
            "Retail vehicle & paint rendering audit anomalies:\n{}",
            anomalies.join("\n")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave223_vfx_prototype_cache_reuses_gpu_meshes_materials_and_textures() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let mut cache = SbxVfxPrototypeCache::default();

        let models = [
            ("mbullet3.sbx", ModelLod::All),
            ("missile1.sbx", ModelLod::All),
            ("mfmachgn.sbx", ModelLod::All),
            ("exbd_fbl.sbx", ModelLod::All),
            ("mflare1.sbx", ModelLod::All),
            ("mdmine.sbx", ModelLod::Lod1),
        ];

        // First wave warms the cache.
        for &(name, lod) in &models {
            let mut cmds = world.commands();
            let ent = cache.spawn(
                &mut cmds,
                None,
                Transform::IDENTITY,
                name,
                lod,
                false,
                &vfs,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            assert!(ent.is_some(), "expected {name} to spawn from retail VFS");
        }
        world.flush();
        let meshes_after_first = meshes.len();
        let mats_after_first = materials.len();
        let imgs_after_first = images.len();

        // Spawning 50 more shots/blasts/flares/mines must allocate ZERO new GPU assets.
        for i in 0..50 {
            let (name, lod) = models[i % models.len()];
            let mut cmds = world.commands();
            let ent = cache.spawn(
                &mut cmds,
                None,
                Transform::from_xyz(i as f32, 0.0, 0.0),
                name,
                lod,
                false,
                &vfs,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            assert!(ent.is_some());
        }
        world.flush();
        assert_eq!(
            meshes.len(),
            meshes_after_first,
            "VFX cache leaked GPU meshes"
        );
        assert_eq!(
            materials.len(),
            mats_after_first,
            "VFX cache leaked GPU materials"
        );
        assert_eq!(
            images.len(),
            imgs_after_first,
            "VFX cache leaked GPU images"
        );
        assert_eq!(cache.cached_prototype_count(), models.len());
    }
}
