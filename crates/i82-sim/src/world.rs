use std::collections::HashMap;

use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use i82_formats::aim::AimNavMesh;
use i82_formats::ascii::{
    MapRadarDef, MsaLevel, ObjectClass, ObjectDef, ObjectPlacement, RoadSegment, SurfaceDef,
    decode_i82_text, parse_map_radar, parse_stf,
};
use i82_formats::mrm::MrmTerrain;
use i82_formats::sbx::{SbxModel, SbxNodeAnim};
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GroundContact {
    pub height: f32,
    pub normal: Vec3,
    pub surface_index: u8,
    pub friction: f32,
    pub rolling_resistance: f32,
    pub damage_per_sec: f32,
    pub on_driveable_prop: bool,
}

impl Default for GroundContact {
    fn default() -> Self {
        Self {
            height: 0.0,
            normal: Vec3::Y,
            surface_index: 1,
            friction: 1.9,
            rolling_resistance: 0.03,
            damage_per_sec: 0.0,
            on_driveable_prop: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeshTri {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub normal: Vec3,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub min_z: f32,
    pub max_z: f32,
}

#[derive(Debug, Clone)]
pub struct SolidBoxCollider {
    pub center: Vec3,
    pub half_extents: Vec3,
    pub rotation: Quat,
    pub inv_rotation: Quat,
    pub bounding_radius_xz: f32,
}

#[derive(Debug, Clone)]
pub struct MeshCollider {
    pub prop_id: Option<u32>,
    pub active: bool,
    pub is_support: bool,
    pub name: String,
    pub center: Vec3,
    pub bounding_radius_xz: f32,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub min_z: f32,
    pub max_z: f32,
    pub floor_tris: Vec<MeshTri>,
    pub wall_tris: Vec<MeshTri>,
}

#[derive(Debug, Clone)]
pub struct BreakableProp {
    pub prop_id: u32,
    pub center: Vec3,
    pub half_extents: Vec3,
    pub rotation: Quat,
    pub inv_rotation: Quat,
    pub bounding_radius_xz: f32,
    pub is_window: bool,
    pub weapon_only: bool,
    pub explodes: bool,
    pub hp: f32,
    pub max_hp: f32,
    pub sound: String,
    pub broken: bool,
    pub impact_velocity: Vec3,
}

#[derive(Debug, Clone)]
pub struct GateInstance {
    pub prop_id: u32,
    pub name: String,
    pub position: Vec3,
    pub open_progress: f32,
    pub hold_timer: f32,
    pub trigger_radius: f32,
    pub open_sound: String,
    pub close_sound: String,
    pub collider_idx: Option<usize>,
    pub is_open_state: bool,
}

#[derive(Debug, Clone)]
pub struct SwitchInstance {
    pub prop_id: u32,
    pub position: Vec3,
    pub radius: f32,
    pub cooldown: f32,
    pub sound: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegenPad {
    pub position: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TroutZone {
    pub team: i32,
    pub position: Vec3,
    pub radius: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnPoint {
    pub position: Vec3,
    pub rotation: Quat,
    pub team: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct CollisionHit {
    pub push_out: Vec3,
    pub normal: Vec3,
}

#[derive(Clone, Copy)]
struct Material {
    friction: f32,
    resistance: f32,
    damage: f32,
    audio_index: u8,
}

// terr_sq.def IDs are two bytes (including digits and underscores). Audio consumers
// index the world's surface names separately from the MRM texture slots.
fn parse_materials(text: &str, surfaces: &mut Vec<SurfaceDef>) -> Vec<([u8; 2], Material)> {
    let mut records = Vec::new();
    for block in text
        .split('}')
        .filter_map(|b| b.split_once('{').map(|(_, body)| body))
    {
        let mut id = None;
        let mut friction = None;
        let mut resistance = None;
        let mut damage = 0.0;
        let mut audio = "Concrete";
        for (key, value) in block.lines().filter_map(|line| line.split_once(':')) {
            let value = value.trim().trim_matches('"');
            match key.trim().to_ascii_lowercase().as_str() {
                "id" => id = value.as_bytes().first_chunk::<2>().copied(),
                "friction" => friction = value.parse::<f32>().ok(),
                "rolling_resistance" => resistance = value.parse::<f32>().ok(),
                "damage" => damage = value.parse().unwrap_or(0.0),
                "surface_audio_type" => audio = value,
                _ => {}
            }
        }
        let (Some(mut id), Some(friction), Some(resistance)) = (id, friction, resistance) else {
            continue;
        };
        id.make_ascii_uppercase();
        let name = match audio {
            "Concrete" => "Paved-Road",
            "Dirt" => "Packed-Dirt",
            _ => audio,
        };
        let audio_index = surfaces
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))
            .map(|s| s.index as u8)
            .unwrap_or_else(|| {
                let index = surfaces.len() as u32;
                surfaces.push(SurfaceDef {
                    index,
                    name: name.to_owned(),
                    ..Default::default()
                });
                index as u8
            });
        records.push((
            id,
            Material {
                friction,
                resistance,
                damage,
                audio_index,
            },
        ));
    }
    records
}

struct RoadTriangle {
    points: [Vec2; 3],
    material: Material,
}

impl RoadTriangle {
    fn contains(&self, p: Vec2) -> bool {
        let [a, b, c] = self.points;
        let ab = (b - a).perp_dot(p - a);
        let bc = (c - b).perp_dot(p - b);
        let ca = (a - c).perp_dot(p - c);
        ab.min(bc).min(ca) >= 0.0 || ab.max(bc).max(ca) <= 0.0
    }
}

type RoadTiles = HashMap<(i32, i32), Vec<RoadTriangle>>;

fn road_tile(x: f32) -> i32 {
    ((x / i82_formats::mrm::TILE_SIZE).floor() as i32)
        .clamp(0, i82_formats::mrm::GRID_TILES as i32 - 1)
}

// Project the same five-metre lanes and 12-step cubic strips used by the renderer.
// Bin triangles once so each wheel only checks roads crossing its current tile.
fn add_road(tiles: &mut RoadTiles, road: &i82_formats::ascii::RoadDef, material: Material) {
    let half_width = road.lanes.max(1) as f32 * 2.5;
    for segment in &road.segments {
        let samples: Vec<Vec2> = match segment {
            RoadSegment::Straight([a, b]) => vec![a.xz(), b.xz()],
            RoadSegment::Curved([a, b, c, d]) => (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    a.xz() * (u * u * u)
                        + b.xz() * (3.0 * u * u * t)
                        + c.xz() * (3.0 * u * t * t)
                        + d.xz() * (t * t * t)
                })
                .collect(),
        };
        let mut prev = None;
        for (i, &p) in samples.iter().enumerate() {
            let tangent = samples[(i + 1).min(samples.len() - 1)] - samples[i.saturating_sub(1)];
            let Some(dir) = tangent.try_normalize() else {
                continue;
            };
            let offset = dir.perp() * half_width;
            let (left, right) = (p - offset, p + offset);
            if let Some((pl, pr)) = prev {
                for [a, b, c] in [[pl, left, pr], [pr, left, right]] {
                    if (b - a).perp_dot(c - a).abs() < 1e-6 {
                        continue;
                    }
                    let min = a.min(b).min(c);
                    let max = a.max(b).max(c);
                    for x in road_tile(min.x)..=road_tile(max.x) {
                        for z in road_tile(min.y)..=road_tile(max.y) {
                            tiles.entry((x, z)).or_default().push(RoadTriangle {
                                points: [a, b, c],
                                material,
                            });
                        }
                    }
                }
            }
            prev = Some((left, right));
        }
    }
}

pub struct SimWorld {
    texture_materials: Vec<Material>,
    road_tiles: RoadTiles,
    pub level_name: String,
    pub description: String,
    pub terrain: MrmTerrain,
    pub surfaces: Vec<SurfaceDef>,
    pub water_level: f32,
    pub weather: i82_formats::ascii::WeatherKind,
    pub music_track: Option<u32>,
    pub env_sounds: Vec<i82_formats::ascii::EnvSound>,
    pub radar_map: Option<MapRadarDef>,
    pub nav_mesh: Option<AimNavMesh>,
    pub box_colliders: Vec<SolidBoxCollider>,
    pub mesh_colliders: Vec<MeshCollider>,
    pub breakables: Vec<BreakableProp>,
    pub gates: Vec<GateInstance>,
    pub switches: Vec<SwitchInstance>,
    pub regen_pads: Vec<RegenPad>,
    pub trout_zones: Vec<TroutZone>,
    pub spawn_points: Vec<SpawnPoint>,
    pub race_checkpoints: Vec<Vec3>,
    pub user_spawn: Option<SpawnPoint>,
    pub restrictions: i82_formats::ascii::MapWeaponRestrictions,
}

pub fn placement_rotation(p: &ObjectPlacement) -> Quat {
    let mut x = Vec3::from_array(p.transform[0]);
    let mut y = Vec3::from_array(p.transform[1]);
    let z_raw = Vec3::from_array(p.transform[2]);
    let sx = x.length();
    let sy = y.length();
    if sx < 1e-5 || sy < 1e-5 {
        return Quat::IDENTITY;
    }
    x /= sx;
    y = (y - x * y.dot(x)).normalize_or(Vec3::Y);
    let mut z = x.cross(y).normalize_or(Vec3::Z);
    if z.dot(z_raw) < 0.0 {
        z = -z;
    }
    let q = Quat::from_mat3(&Mat3::from_cols(x, y, z));
    if q.is_finite() { q } else { Quat::IDENTITY }
}

fn resolve_sbx_bytes(geom_name: &str, vfs: &dyn VfsProvider) -> Option<Vec<u8>> {
    let low = geom_name.trim().to_ascii_lowercase();
    let sbx_name = if let Some(stem) = low.strip_suffix(".six") {
        format!("{stem}.sbx")
    } else if low.ends_with(".sbx") {
        low.clone()
    } else {
        format!("{low}.sbx")
    };
    vfs.read_bytes(&sbx_name)
        .ok()
        .or_else(|| vfs.read_bytes(&low).ok())
}

fn node_has_moving_anim(node: &i82_formats::sbx::SbxNode) -> bool {
    node.animations.iter().any(|a| match a {
        SbxNodeAnim::Transform {
            rotations,
            positions,
            scales,
            ..
        } => rotations.len() > 1 || positions.len() > 1 || scales.len() > 1,
        SbxNodeAnim::VertexMorph { frames, .. } => frames.len() > 1,
    })
}

fn node_or_ancestor_is_animated(model: &SbxModel, ni: usize) -> bool {
    let mut cur = ni;
    let mut guard = 0;
    while guard <= model.nodes.len() {
        if node_has_moving_anim(&model.nodes[cur]) {
            return true;
        }
        match model.nodes[cur].parent {
            Some(p) if p < model.nodes.len() && p != cur => cur = p,
            _ => break,
        }
        guard += 1;
    }
    false
}

fn make_mesh_collider(
    prop_id: Option<u32>,
    name: String,
    is_support: bool,
    floor_tris: Vec<MeshTri>,
    wall_tris: Vec<MeshTri>,
) -> Option<MeshCollider> {
    if floor_tris.is_empty() && wall_tris.is_empty() {
        return None;
    }
    let mut min_p = Vec3::splat(f32::INFINITY);
    let mut max_p = Vec3::splat(f32::NEG_INFINITY);
    for tri in floor_tris.iter().chain(wall_tris.iter()) {
        min_p = min_p.min(tri.a).min(tri.b).min(tri.c);
        max_p = max_p.max(tri.a).max(tri.b).max(tri.c);
    }
    let center = (min_p + max_p) * 0.5;
    let half = (max_p - min_p) * 0.5;
    let bounding_radius_xz = (half.x.powi(2) + half.z.powi(2)).sqrt() + 1.0;
    Some(MeshCollider {
        prop_id,
        active: true,
        is_support,
        name,
        center,
        bounding_radius_xz,
        min_x: min_p.x,
        max_x: max_p.x,
        min_y: min_p.y,
        max_y: max_p.y,
        min_z: min_p.z,
        max_z: max_p.z,
        floor_tris,
        wall_tris,
    })
}

#[allow(clippy::type_complexity)]
fn extract_mesh_tris_and_coll_boxes(
    model: &SbxModel,
    world_pos: Vec3,
    world_rot: Quat,
    extract_tris: bool,
    split_animated_leaves: bool,
) -> (
    Vec<(Vec3, Vec3)>,
    Vec<MeshTri>,
    Vec<MeshTri>,
    Vec<MeshTri>,
    Vec<MeshTri>,
) {
    let mut coll_boxes: Vec<(Vec3, Vec3)> = Vec::new();
    let mut lod1_boxes: Vec<(Vec3, Vec3)> = Vec::new();
    let mut floor_tris: Vec<MeshTri> = Vec::new();
    let mut wall_tris: Vec<MeshTri> = Vec::new();
    let mut leaf_floor_tris: Vec<MeshTri> = Vec::new();
    let mut leaf_wall_tris: Vec<MeshTri> = Vec::new();
    let has_lod1 = model.find_node("H_LOD1").is_some();
    let world_mat = Mat4::from_rotation_translation(world_rot, world_pos);

    for (ni, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let mut cur = ni;
        let mut in_coll = false;
        let mut skip_lod1 = false;
        let mut guard = 0;
        while guard <= model.nodes.len() {
            let n = &model.nodes[cur].name;
            if n.eq_ignore_ascii_case("H_COLL") {
                in_coll = true;
            }
            if n.eq_ignore_ascii_case("H_HULK")
                || n.eq_ignore_ascii_case("H_CHUNK")
                || n.eq_ignore_ascii_case("H_DAMAGE")
                || n.eq_ignore_ascii_case("H_ANIM")
                || n.eq_ignore_ascii_case("H_VPIT")
                || n.eq_ignore_ascii_case("H_LIGHTS")
                || n.eq_ignore_ascii_case("H_LGTC")
                || (has_lod1
                    && (n.eq_ignore_ascii_case("H_LOD2") || n.eq_ignore_ascii_case("H_LOD3")))
            {
                skip_lod1 = true;
            }
            match model.nodes[cur].parent {
                Some(p) if p < model.nodes.len() && p != cur => cur = p,
                _ => break,
            }
            guard += 1;
        }

        let node_mat = model.world_transform(ni);
        let mut min_pt = Vec3::splat(f32::INFINITY);
        let mut max_pt = Vec3::splat(f32::NEG_INFINITY);
        for &v in &mesh.vertices {
            let lv = node_mat.transform_point3(Vec3::from_array(v));
            if lv.is_finite() {
                min_pt = min_pt.min(lv);
                max_pt = max_pt.max(lv);
            }
        }
        if !min_pt.is_finite() || !max_pt.is_finite() {
            continue;
        }
        let span = max_pt - min_pt;
        let local_center = (min_pt + max_pt) * 0.5;
        let half_extents = span * 0.5;

        if in_coll {
            if span.y >= 0.45 && (span.x >= 0.7 || span.z >= 0.7) {
                coll_boxes.push((local_center, half_extents.max(Vec3::splat(0.2))));
            }
            continue;
        }
        if skip_lod1 {
            continue;
        }

        if span.y >= 0.45 && min_pt.y < 2.6 && (span.x >= 0.9 || span.z >= 0.9) {
            lod1_boxes.push((local_center, half_extents.max(Vec3::splat(0.2))));
        }

        if extract_tris {
            let is_moving_leaf = split_animated_leaves && node_or_ancestor_is_animated(model, ni);
            let full = world_mat * node_mat;
            for face in &mesh.faces {
                let (Some(&va), Some(&vb), Some(&vc)) = (
                    mesh.vertices.get(face.vertex_indices[0] as usize),
                    mesh.vertices.get(face.vertex_indices[1] as usize),
                    mesh.vertices.get(face.vertex_indices[2] as usize),
                ) else {
                    continue;
                };
                let a = full.transform_point3(Vec3::from_array(va));
                let b = full.transform_point3(Vec3::from_array(vb));
                let c = full.transform_point3(Vec3::from_array(vc));
                let raw_n = (b - a).cross(c - a);
                if raw_n.length_squared() < 1e-4 {
                    continue;
                }
                let n = raw_n.normalize();
                let tri = MeshTri {
                    a,
                    b,
                    c,
                    normal: if n.y < 0.0 { -n } else { n },
                    min_x: a.x.min(b.x).min(c.x),
                    max_x: a.x.max(b.x).max(c.x),
                    min_y: a.y.min(b.y).min(c.y),
                    max_y: a.y.max(b.y).max(c.y),
                    min_z: a.z.min(b.z).min(c.z),
                    max_z: a.z.max(b.z).max(c.z),
                };
                if n.y.abs() >= 0.60 {
                    if is_moving_leaf {
                        leaf_floor_tris.push(tri);
                    } else {
                        floor_tris.push(tri);
                    }
                } else if (tri.max_y - tri.min_y) >= 0.45 {
                    if is_moving_leaf {
                        leaf_wall_tris.push(tri);
                    } else {
                        wall_tris.push(tri);
                    }
                }
            }
        }
    }

    let boxes = if !coll_boxes.is_empty() {
        coll_boxes
    } else {
        lod1_boxes
    };
    (
        boxes,
        floor_tris,
        wall_tris,
        leaf_floor_tris,
        leaf_wall_tris,
    )
}

impl SimWorld {
    pub fn from_arena(
        level_name: impl Into<String>,
        msa: &MsaLevel,
        terrain: MrmTerrain,
        vfs: &dyn VfsProvider,
    ) -> Self {
        let mut stf_cache: HashMap<String, Option<ObjectDef>> = HashMap::new();
        let mut sbx_cache: HashMap<String, Option<SbxModel>> = HashMap::new();

        let mut box_colliders = Vec::new();
        let mut mesh_colliders = Vec::new();
        let mut breakables = Vec::new();
        let mut gates = Vec::new();
        let mut switches = Vec::new();
        let mut regen_pads = Vec::new();
        let mut trout_zones = Vec::new();
        let mut spawn_points = Vec::new();

        for (placement_idx, placement) in msa.objects.iter().enumerate() {
            let file_low = placement.file.trim().to_ascii_lowercase();
            let pos = Vec3::from_array(placement.position);
            let rot = placement_rotation(placement);

            if file_low.contains("spawn") {
                spawn_points.push(SpawnPoint {
                    position: pos,
                    rotation: rot,
                    team: placement.team,
                });
                continue;
            }
            if file_low.contains("ctfba") {
                // Retail A1 (PARITY_AUDIT_WAVE36.md): trust placement.team (1..=4) first so m12.msa
                // (where a_ctfba1 has Team: 2 and a_ctfba2 has Team: 1) assigns both teams cleanly.
                let team = if (1..=4).contains(&placement.team) {
                    placement.team
                } else if file_low.contains("ctfba2") {
                    2
                } else if file_low.contains("ctfba3") {
                    3
                } else if file_low.contains("ctfba4") {
                    4
                } else {
                    1
                };
                trout_zones.push(TroutZone {
                    team,
                    position: pos,
                    radius: 8.0,
                });
            }

            if file_low.contains("bnk") && file_low.ends_with(".vdf") {
                // Retail m01/m12 static armored bunker emplacements (t14bnk01.vdf)
                box_colliders.push(SolidBoxCollider {
                    center: pos + Vec3::Y * 1.6,
                    half_extents: Vec3::new(3.4, 1.8, 3.4),
                    rotation: rot,
                    inv_rotation: rot.inverse(),
                    bounding_radius_xz: 5.0,
                });
                continue;
            }
            if !file_low.ends_with(".stf") {
                continue;
            }

            let stf = if let Some(c) = stf_cache.get(&file_low) {
                c.clone()
            } else {
                let parsed = vfs
                    .read_bytes(&file_low)
                    .ok()
                    .and_then(|b| parse_stf(&decode_i82_text(&b)).ok());
                stf_cache.insert(file_low.clone(), parsed.clone());
                parsed
            };

            let Some(stf_def) = stf else {
                continue;
            };

            let Some(geom) = stf_def.entity.geometry_files.first() else {
                continue;
            };
            let gkey = geom.trim().to_ascii_lowercase();
            let model = if let Some(c) = sbx_cache.get(&gkey) {
                c.clone()
            } else {
                let parsed = resolve_sbx_bytes(&gkey, vfs).and_then(|b| SbxModel::parse(&b).ok());
                sbx_cache.insert(gkey, parsed.clone());
                parsed
            };

            let Some(model) = model else {
                continue;
            };

            // 0x1009f3f7..0x1009f4cd: Regen_Object registers a sphere at
            // frm-H_REGEN. The separate animated aagyrpt1 is a Structure_Object.
            // Trigger_Radius alone is also used by other classes (e.g. gates).
            let regen_node = model.find_node("H_REGEN");
            if stf_def.class == ObjectClass::Regen || regen_node.is_some() {
                let local = regen_node
                    .map(|i| model.world_transform(i).w_axis.truncate())
                    .unwrap_or(Vec3::ZERO);
                regen_pads.push(RegenPad {
                    position: pos + rot * local,
                    radius: stf_def
                        .trigger_radius
                        .filter(|&r| r >= 0.001)
                        .unwrap_or(1.0),
                });
            }

            if stf_def.class == ObjectClass::Switch || file_low.contains("stsw") {
                switches.push(SwitchInstance {
                    prop_id: placement_idx as u32,
                    position: pos,
                    radius: stf_def.trigger_radius.unwrap_or(6.5).max(5.0),
                    cooldown: 0.0,
                    sound: stf_def
                        .open_sound
                        .clone()
                        .unwrap_or_else(|| "bswitchn.wav".to_string()),
                });
            }

            if stf_def.window || stf_def.breakaway {
                let (boxes, _, _, _, _) =
                    extract_mesh_tris_and_coll_boxes(&model, pos, rot, false, false);
                let mut min_p = Vec3::splat(f32::INFINITY);
                let mut max_p = Vec3::splat(f32::NEG_INFINITY);
                for (lc, he) in &boxes {
                    min_p = min_p.min(*lc - *he);
                    max_p = max_p.max(*lc + *he);
                }
                let (local_center, half_extents) = if min_p.is_finite() && max_p.is_finite() {
                    (
                        (min_p + max_p) * 0.5,
                        ((max_p - min_p) * 0.5).max(Vec3::splat(0.4)),
                    )
                } else {
                    (Vec3::Y, Vec3::splat(1.2))
                };
                let world_center = pos + rot * local_center;
                let bounding_radius_xz =
                    (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 0.5;
                let default_snd = if stf_def.window {
                    "bglasslg.wav"
                } else {
                    "vcrashlt.wav"
                };
                let max_hp = stf_def.hit_points.unwrap_or(100.0).max(1.0);
                breakables.push(BreakableProp {
                    prop_id: placement_idx as u32,
                    center: world_center,
                    half_extents,
                    rotation: rot,
                    inv_rotation: rot.inverse(),
                    bounding_radius_xz,
                    is_window: stf_def.window,
                    weapon_only: false,
                    explodes: stf_def.explodes,
                    hp: max_hp,
                    max_hp,
                    sound: stf_def
                        .break_sound
                        .clone()
                        .unwrap_or_else(|| default_snd.to_string()),
                    broken: false,
                    impact_velocity: Vec3::ZERO,
                });
                continue;
            }

            // Retail Gate_Object handling: every Gate_Object with moving SBX door animation
            // (including driveable ramp-gates aaedrjp1 & mall doors a_mldpd1!) splits its static
            // structure (ramps/walls) from its animated door leaves so the ramps/walls stay solid
            // while the open doorway lets cars drive cleanly through!
            let has_moving_gate_anim = stf_def.class == ObjectClass::Gate
                && (0..model.nodes.len()).any(|ni| node_or_ancestor_is_animated(&model, ni));
            let is_gate = has_moving_gate_anim
                || (stf_def.class == ObjectClass::Gate
                    && !stf_def.driveable
                    && !file_low.contains("mldpt"));
            let is_support = stf_def.driveable
                || stf_def.class == ObjectClass::CtfBase
                || file_low.contains("ramp")
                || file_low.contains("brdg")
                || file_low.contains("ctfba");
            let use_mesh_collision = is_support
                || stf_def.bsp_collision
                || is_gate
                || file_low.contains("hngr")
                || file_low.contains("tnl");

            let (boxes, floor_tris, wall_tris, leaf_floor_tris, leaf_wall_tris) =
                extract_mesh_tris_and_coll_boxes(
                    &model,
                    pos,
                    rot,
                    use_mesh_collision,
                    has_moving_gate_anim,
                );

            if use_mesh_collision
                && (!floor_tris.is_empty()
                    || !wall_tris.is_empty()
                    || !leaf_floor_tris.is_empty()
                    || !leaf_wall_tris.is_empty())
            {
                let static_mc = make_mesh_collider(
                    Some(placement_idx as u32),
                    file_low.clone(),
                    is_support,
                    floor_tris,
                    wall_tris,
                );
                let leaf_mc = make_mesh_collider(
                    Some(placement_idx as u32),
                    format!("{file_low}#door"),
                    is_support,
                    leaf_floor_tris,
                    leaf_wall_tris,
                );

                // Compute aggregate bounds for breakable props before pushing colliders
                let mut agg_min = Vec3::splat(f32::INFINITY);
                let mut agg_max = Vec3::splat(f32::NEG_INFINITY);
                for mc in static_mc.iter().chain(leaf_mc.iter()) {
                    agg_min = agg_min.min(Vec3::new(mc.min_x, mc.min_y, mc.min_z));
                    agg_max = agg_max.max(Vec3::new(mc.max_x, mc.max_y, mc.max_z));
                }
                let center = (agg_min + agg_max) * 0.5;
                let half = (agg_max - agg_min) * 0.5;
                let bounding_radius_xz = (half.x.powi(2) + half.z.powi(2)).sqrt() + 1.0;

                let mut static_idx = None;
                if let Some(mc) = static_mc {
                    static_idx = Some(mesh_colliders.len());
                    mesh_colliders.push(mc);
                }
                let mut leaf_idx = None;
                let mut gate_trigger_pos = pos;
                if let Some(mc) = leaf_mc {
                    gate_trigger_pos = mc.center;
                    leaf_idx = Some(mesh_colliders.len());
                    mesh_colliders.push(mc);
                }
                let added_collider_idx = leaf_idx.or(static_idx);

                if stf_def.destructible || stf_def.explodes {
                    let max_hp = stf_def.hit_points.unwrap_or(5000.0).max(200.0);
                    let default_snd = if stf_def.explodes {
                        "btowfall.wav"
                    } else {
                        "vcrashlt.wav"
                    };
                    breakables.push(BreakableProp {
                        prop_id: placement_idx as u32,
                        center,
                        half_extents: half.max(Vec3::splat(1.0)),
                        rotation: Quat::IDENTITY,
                        inv_rotation: Quat::IDENTITY,
                        bounding_radius_xz,
                        is_window: false,
                        weapon_only: true,
                        explodes: stf_def.explodes,
                        hp: max_hp,
                        max_hp,
                        sound: stf_def
                            .break_sound
                            .clone()
                            .unwrap_or_else(|| default_snd.to_string()),
                        broken: false,
                        impact_velocity: Vec3::ZERO,
                    });
                }
                if is_gate {
                    gates.push(GateInstance {
                        prop_id: placement_idx as u32,
                        name: file_low.clone(),
                        position: gate_trigger_pos,
                        open_progress: 0.0,
                        hold_timer: 0.0,
                        trigger_radius: stf_def.trigger_radius.unwrap_or(24.0).max(22.0),
                        open_sound: stf_def
                            .open_sound
                            .clone()
                            .unwrap_or_else(|| "bdoor49o.wav".to_string()),
                        close_sound: stf_def
                            .close_sound
                            .clone()
                            .unwrap_or_else(|| "bdoor49c.wav".to_string()),
                        collider_idx: added_collider_idx,
                        is_open_state: false,
                    });
                }
                continue;
            }

            if (stf_def.destructible || stf_def.explodes) && !boxes.is_empty() {
                let mut min_p = Vec3::splat(f32::INFINITY);
                let mut max_p = Vec3::splat(f32::NEG_INFINITY);
                for (lc, he) in &boxes {
                    min_p = min_p.min(*lc - *he);
                    max_p = max_p.max(*lc + *he);
                }
                let local_center = (min_p + max_p) * 0.5;
                let half_extents = ((max_p - min_p) * 0.5).max(Vec3::splat(1.0));
                let world_center = pos + rot * local_center;
                let bounding_radius_xz =
                    (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 1.0;
                let max_hp = stf_def.hit_points.unwrap_or(5000.0).max(200.0);
                let default_snd = if stf_def.explodes {
                    "btowfall.wav"
                } else {
                    "vcrashlt.wav"
                };
                breakables.push(BreakableProp {
                    prop_id: placement_idx as u32,
                    center: world_center,
                    half_extents,
                    rotation: rot,
                    inv_rotation: rot.inverse(),
                    bounding_radius_xz,
                    is_window: false,
                    weapon_only: true,
                    explodes: stf_def.explodes,
                    hp: max_hp,
                    max_hp,
                    sound: stf_def
                        .break_sound
                        .clone()
                        .unwrap_or_else(|| default_snd.to_string()),
                    broken: false,
                    impact_velocity: Vec3::ZERO,
                });
            }

            if is_gate {
                gates.push(GateInstance {
                    prop_id: placement_idx as u32,
                    name: file_low.clone(),
                    position: pos,
                    open_progress: 0.0,
                    hold_timer: 0.0,
                    trigger_radius: stf_def.trigger_radius.unwrap_or(18.0).max(14.0),
                    open_sound: stf_def
                        .open_sound
                        .clone()
                        .unwrap_or_else(|| "bdoor49o.wav".to_string()),
                    close_sound: stf_def
                        .close_sound
                        .clone()
                        .unwrap_or_else(|| "bdoor49c.wav".to_string()),
                    collider_idx: None,
                    is_open_state: false,
                });
            }

            for (local_center, half_extents) in boxes {
                let world_center = pos + rot * local_center;
                let bounding_radius_xz =
                    (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 0.5;
                box_colliders.push(SolidBoxCollider {
                    center: world_center,
                    half_extents,
                    rotation: rot,
                    inv_rotation: rot.inverse(),
                    bounding_radius_xz,
                });
            }
        }

        let user_spawn = msa.user.as_ref().map(|u| SpawnPoint {
            position: Vec3::from_array(u.position),
            rotation: placement_rotation(u),
            team: u.team,
        });

        let mut numbered_cps: Vec<(u32, Vec3)> = Vec::new();
        for path in &msa.paths {
            let low = path.name.trim().to_ascii_lowercase();
            let Some(rest) = low.strip_prefix("checkpoint") else {
                continue;
            };
            let Ok(num) = rest.trim().parse::<u32>() else {
                continue;
            };
            let center = path.segments.first().map(|seg| match seg {
                i82_formats::ascii::RoadSegment::Straight([a, b]) => (*a + *b) * 0.5,
                i82_formats::ascii::RoadSegment::Curved([a, _, _, d]) => (*a + *d) * 0.5,
            });
            if let Some(pos) = center {
                numbered_cps.push((num, pos));
            }
        }
        numbered_cps.sort_by_key(|(n, _)| *n);
        let race_checkpoints: Vec<Vec3> = numbered_cps.into_iter().map(|(_, p)| p).collect();

        let level_str = level_name.into();
        let stem = level_str
            .trim_end_matches(".msa")
            .trim_end_matches(".MSA")
            .to_ascii_lowercase();
        let radar_map = vfs
            .read_bytes(&format!("{stem}.map"))
            .ok()
            .and_then(|b| parse_map_radar(&decode_i82_text(&b)).ok());
        let nav_mesh = msa
            .ai_mesh
            .as_deref()
            .and_then(|f| vfs.read_bytes(f).ok())
            .or_else(|| vfs.read_bytes(&format!("{stem}.aim")).ok())
            .and_then(|b| AimNavMesh::parse(&b).ok());

        let mut surfaces = msa.surfaces.clone();
        let records = vfs
            .read_bytes("terr_sq.def")
            .map(|bytes| parse_materials(&decode_i82_text(&bytes), &mut surfaces))
            .unwrap_or_default();
        let lookup = |id: &[u8]| {
            records
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(id))
                .or_else(|| records.first())
                .map(|(_, m)| *m)
        };
        let texture_materials = terrain
            .surface_textures()
            .iter()
            .filter_map(|texture| lookup(texture.name.as_bytes().get(1..3).unwrap_or_default()))
            .collect();
        let mut road_tiles = RoadTiles::new();
        for road in &msa.roads {
            // 0x100a858e -> 0x100b44c0 uses a different key for road textures.
            let id = match road.filename.as_bytes().get(1).map(u8::to_ascii_uppercase) {
                Some(b'D') => b"DR",
                Some(b'G') => b"GY",
                Some(b'T') => b"DW",
                _ => b"AS",
            };
            if let Some(material) = lookup(id) {
                add_road(&mut road_tiles, road, material);
            }
        }

        Self {
            texture_materials,
            road_tiles,
            level_name: level_str,
            description: msa.world.mission_description.clone(),
            terrain,
            surfaces,
            water_level: msa.water.level,
            weather: msa.world.weather,
            music_track: msa.music_track,
            env_sounds: msa.env_sounds.clone(),
            radar_map,
            nav_mesh,
            box_colliders,
            mesh_colliders,
            breakables,
            gates,
            switches,
            regen_pads,
            trout_zones,
            spawn_points,
            race_checkpoints,
            user_spawn,
            restrictions: msa.world.restrictions,
        }
    }

    pub fn surface_def(&self, index: u8) -> Option<&SurfaceDef> {
        self.surfaces
            .iter()
            .find(|s| s.index == index as u32)
            .or_else(|| self.surfaces.get(index as usize))
    }

    pub fn sample_ground(&self, pos: Vec3) -> GroundContact {
        // 0x100e1697: support segment starts 1.50 m above the actual probe.
        self.sample_ground_below(pos, pos.y + 1.50)
    }

    pub(crate) fn sample_ground_below(&self, pos: Vec3, max_step_up: f32) -> GroundContact {
        let mut contact = if let Some(s) = self.terrain.sample(pos.x, pos.z) {
            let material = self
                .road_tiles
                .get(&(road_tile(pos.x), road_tile(pos.z)))
                .and_then(|tris| tris.iter().find(|tri| tri.contains(pos.xz())))
                .map(|tri| tri.material)
                .or_else(|| {
                    self.texture_materials
                        .get(s.surface_index as usize)
                        .copied()
                })
                .unwrap_or_else(|| {
                    // Legacy/custom maps without terr_sq.def retain the MSA fallback.
                    let def = self.surface_def(s.surface_index);
                    Material {
                        friction: def.map_or(1.9, |d| d.friction),
                        resistance: def.map_or(0.03, |d| d.rolling_resistance),
                        damage: def.map_or(0.0, |d| d.damage as f32 * 4.0),
                        audio_index: s.surface_index,
                    }
                });
            GroundContact {
                height: s.height,
                normal: Vec3::from_array(s.normal).normalize_or(Vec3::Y),
                surface_index: material.audio_index,
                friction: material.friction,
                rolling_resistance: material.resistance,
                damage_per_sec: material.damage,
                on_driveable_prop: false,
            }
        } else {
            GroundContact::default()
        };

        let mut best_prop_y = contact.height;
        let mut best_prop_normal = Vec3::Y;

        for mc in &self.mesh_colliders {
            if !mc.active
                || !mc.is_support
                || mc.floor_tris.is_empty()
                || pos.x < mc.min_x
                || pos.x > mc.max_x
                || pos.z < mc.min_z
                || pos.z > mc.max_z
                || max_step_up < mc.min_y
                || contact.height - 1.50 > mc.max_y
            {
                continue;
            }
            for tri in &mc.floor_tris {
                if pos.x < tri.min_x
                    || pos.x > tri.max_x
                    || pos.z < tri.min_z
                    || pos.z > tri.max_z
                    || tri.max_y < best_prop_y
                {
                    continue;
                }
                if let Some(h) = tri_height_at_xz(tri, pos.x, pos.z)
                    && h <= max_step_up
                    && h > best_prop_y
                {
                    best_prop_y = h;
                    best_prop_normal = tri.normal;
                }
            }
        }

        if best_prop_y > contact.height {
            contact.height = best_prop_y;
            contact.normal = best_prop_normal;
            contact.damage_per_sec = 0.0;
            contact.on_driveable_prop = true;
        }

        contact
    }

    /// Vertical limits for a flying hull. A roof may block descent even on
    /// buildings that aren't driveable. Never promote an overhead layer to
    /// ground just because the hover target is above it.
    pub(crate) fn flight_limits(&self, feet: Vec3, roof: f32) -> (f32, f32) {
        let mut floor = self
            .terrain
            .sample_height(feet.x, feet.z)
            .unwrap_or_default();
        if self.water_level > 0.01 {
            floor = floor.max(self.water_level);
        }
        let mut ceiling = f32::INFINITY;
        for mc in &self.mesh_colliders {
            if !mc.active
                || feet.x < mc.min_x
                || feet.x > mc.max_x
                || feet.z < mc.min_z
                || feet.z > mc.max_z
                || mc.max_y < floor
            {
                continue;
            }
            for tri in &mc.floor_tris {
                if let Some(y) = tri_height_at_xz(tri, feet.x, feet.z) {
                    if y <= feet.y + 0.35 {
                        floor = floor.max(y);
                    } else if y >= roof - 0.35 {
                        ceiling = ceiling.min(y);
                    }
                }
            }
        }
        // Clip the vertical line against each box in its own frame, including
        // pitched and banked props. Side entries use the horizontal solver.
        'boxes: for col in &self.box_colliders {
            let delta = feet - col.center;
            if delta.xz().length_squared() > col.bounding_radius_xz.powi(2) {
                continue;
            }
            let origin = col.inv_rotation * delta;
            let dir = col.inv_rotation * Vec3::Y;
            let mut lo = f32::NEG_INFINITY;
            let mut hi = f32::INFINITY;
            for i in 0..3 {
                let extent = col.half_extents[i];
                if dir[i].abs() < 1e-6 {
                    if origin[i].abs() > extent {
                        continue 'boxes;
                    }
                    continue;
                }
                let a = (-extent - origin[i]) / dir[i];
                let b = (extent - origin[i]) / dir[i];
                lo = lo.max(a.min(b));
                hi = hi.min(a.max(b));
            }
            if lo <= hi {
                if hi <= 0.35 {
                    floor = floor.max(feet.y + hi);
                } else if feet.y + lo >= roof - 0.35 {
                    ceiling = ceiling.min(feet.y + lo);
                }
            }
        }
        (floor, ceiling)
    }

    // Resolve only genuine crossings of box caps. A body inside the XZ
    // footprint after landing must not be sent out through the nearest side.
    // As with mesh support, reject hits that start on the far side.
    pub(crate) fn box_cap_hit(&self, from: Vec3, to: Vec3) -> Option<CollisionHit> {
        if from.y == to.y {
            return None;
        }
        let sign = (from.y - to.y).signum();
        let mut earliest = f32::INFINITY;
        let mut hit = None;
        let reach = (to - from).xz().length();
        for col in &self.box_colliders {
            if (from - col.center).xz().length_squared() > (col.bounding_radius_xz + reach).powi(2)
            {
                continue;
            }
            let start = col.inv_rotation * (from - col.center);
            let end = col.inv_rotation * (to - col.center);
            let before = sign * start.y - col.half_extents.y;
            let after = sign * end.y - col.half_extents.y;
            if before < -1e-4 || after >= 0.0 || after >= before {
                continue;
            }
            let t = before.max(0.0) / (before - after);
            let point = start.lerp(end, t);
            if t < earliest
                && point.x.abs() <= col.half_extents.x
                && point.z.abs() <= col.half_extents.z
            {
                let normal = col.rotation * (Vec3::Y * sign);
                earliest = t;
                hit = Some(CollisionHit {
                    normal,
                    push_out: normal * -after,
                });
            }
        }
        hit
    }

    // A roof approaching a polygon from below must meet its underside. Keep
    // this sweep independent of support eligibility and SBX triangle winding.
    pub(crate) fn ceiling_hit(&self, from: Vec3, to: Vec3) -> Option<CollisionHit> {
        if to.y <= from.y {
            return None;
        }
        let lo = from.min(to);
        let hi = from.max(to);
        let mut first = self.box_cap_hit(from, to);
        let mut earliest = first.map_or(1.0, |hit| {
            1.0 + hit.push_out.dot(hit.normal) / (to - from).dot(hit.normal)
        });
        for mc in &self.mesh_colliders {
            if !mc.active
                || lo.x > mc.max_x
                || hi.x < mc.min_x
                || lo.z > mc.max_z
                || hi.z < mc.min_z
                || lo.y > mc.max_y
                || hi.y < mc.min_y
            {
                continue;
            }
            for tri in &mc.floor_tris {
                let before = (from - tri.a).dot(tri.normal);
                let after = (to - tri.a).dot(tri.normal);
                if before > 0.0 || after <= 0.0 {
                    continue;
                }
                let t = before / (before - after);
                let point = from.lerp(to, t);
                if t < earliest && tri_height_at_xz(tri, point.x, point.z).is_some() {
                    earliest = t;
                    first = Some(CollisionHit {
                        normal: -tri.normal,
                        push_out: -tri.normal * after,
                    });
                }
            }
        }
        first
    }

    pub fn resolve_horizontal_collision(
        &self,
        pos: Vec3,
        radius: f32,
        half_height: f32,
    ) -> Option<CollisionHit> {
        let mut best_push = Vec3::ZERO;
        let mut best_normal = Vec3::ZERO;
        let mut hit = false;

        let sphere_center = pos + Vec3::Y * half_height;
        let min_y = pos.y + 0.35;
        let max_y = pos.y + half_height * 2.0;

        for mc in &self.mesh_colliders {
            if !mc.active
                || mc.wall_tris.is_empty()
                || max_y < mc.min_y
                || min_y > mc.max_y
                || pos.x + radius < mc.min_x
                || pos.x - radius > mc.max_x
                || pos.z + radius < mc.min_z
                || pos.z - radius > mc.max_z
            {
                continue;
            }
            for tri in &mc.wall_tris {
                if tri.max_y <= min_y
                    || max_y < tri.min_y
                    || pos.x + radius < tri.min_x
                    || pos.x - radius > tri.max_x
                    || pos.z + radius < tri.min_z
                    || pos.z - radius > tri.max_z
                {
                    continue;
                }
                let closest = closest_point_on_triangle(sphere_center, tri.a, tri.b, tri.c);
                if closest.y <= min_y {
                    continue;
                }
                let delta = sphere_center - closest;
                let horiz = Vec3::new(delta.x, 0.0, delta.z);
                let dist_sq = horiz.length_squared();
                if dist_sq < radius * radius
                    && (sphere_center.y - closest.y).abs() <= half_height + 0.35
                {
                    // A long ramp skirt may rise well above the car at the far
                    // end. Check deck height at the actual wall contact.
                    if mc.is_support
                        && mc.floor_tris.iter().any(|ft| {
                            tri_height_at_xz(ft, closest.x, closest.z).is_some_and(|h| {
                                h <= pos.y + 1.50
                                    && h >= closest.y - 0.25
                                    && ft.max_y >= tri.max_y - 0.25
                            })
                        })
                    {
                        continue;
                    }
                    let (n, pen) = if dist_sq > 1e-6 {
                        let d = dist_sq.sqrt();
                        (horiz / d, radius - d)
                    } else {
                        let hn = Vec3::new(tri.normal.x, 0.0, tri.normal.z).normalize_or(Vec3::X);
                        (hn, radius * 0.5)
                    };
                    let push = n * pen;
                    if push.length_squared() > best_push.length_squared() {
                        best_push = push;
                        best_normal = n;
                        hit = true;
                    }
                }
            }
        }

        for col in &self.box_colliders {
            let dx = pos.x - col.center.x;
            let dz = pos.z - col.center.z;
            let max_r = col.bounding_radius_xz + radius;
            if dx * dx + dz * dz > max_r * max_r {
                continue;
            }

            let local = col.inv_rotation * (sphere_center - col.center);
            if local.y + half_height < -col.half_extents.y + 0.1
                || local.y - half_height > col.half_extents.y - 0.1
            {
                continue;
            }

            let clamped_x = local.x.clamp(-col.half_extents.x, col.half_extents.x);
            let clamped_z = local.z.clamp(-col.half_extents.z, col.half_extents.z);
            let diff_x = local.x - clamped_x;
            let diff_z = local.z - clamped_z;
            let dist_sq = diff_x * diff_x + diff_z * diff_z;

            let (local_push, local_n) = if dist_sq < 1e-6 {
                let pen_x = col.half_extents.x - local.x.abs() + radius;
                let pen_z = col.half_extents.z - local.z.abs() + radius;
                if pen_x < pen_z {
                    let sign = if local.x >= 0.0 { 1.0 } else { -1.0 };
                    (Vec3::new(sign * pen_x, 0.0, 0.0), Vec3::new(sign, 0.0, 0.0))
                } else {
                    let sign = if local.z >= 0.0 { 1.0 } else { -1.0 };
                    (Vec3::new(0.0, 0.0, sign * pen_z), Vec3::new(0.0, 0.0, sign))
                }
            } else if dist_sq < radius * radius {
                let dist = dist_sq.sqrt();
                let pen = radius - dist;
                let nx = diff_x / dist;
                let nz = diff_z / dist;
                (Vec3::new(nx * pen, 0.0, nz * pen), Vec3::new(nx, 0.0, nz))
            } else {
                continue;
            };

            let world_push = col.rotation * local_push;
            let world_n = (col.rotation * local_n).normalize_or(Vec3::X);
            let flat_push = Vec3::new(world_push.x, 0.0, world_push.z);
            if flat_push.length_squared() > best_push.length_squared() {
                best_push = flat_push;
                best_normal = Vec3::new(world_n.x, 0.0, world_n.z).normalize_or(Vec3::X);
                hit = true;
            }
        }

        if hit {
            Some(CollisionHit {
                push_out: best_push,
                normal: best_normal,
            })
        } else {
            None
        }
    }

    pub fn smash_breakables_near(
        &mut self,
        pos: Vec3,
        radius: f32,
        impact_vel: Vec3,
    ) -> Vec<(u32, Vec3, String, bool)> {
        let mut smashed = Vec::new();
        for prop in &mut self.breakables {
            if prop.broken || prop.weapon_only {
                continue;
            }
            let dx = pos.x - prop.center.x;
            let dz = pos.z - prop.center.z;
            let max_r = prop.bounding_radius_xz + radius;
            if dx * dx + dz * dz > max_r * max_r {
                continue;
            }
            let local = prop.inv_rotation * (pos + Vec3::Y * 0.9 - prop.center);
            if local.y.abs() > prop.half_extents.y + 1.4 {
                continue;
            }
            if local.x.abs() <= prop.half_extents.x + radius
                && local.z.abs() <= prop.half_extents.z + radius
            {
                prop.broken = true;
                prop.hp = 0.0;
                prop.impact_velocity = impact_vel;
                smashed.push((
                    prop.prop_id,
                    prop.center,
                    prop.sound.clone(),
                    prop.is_window,
                ));
            }
        }
        smashed
    }

    pub fn damage_breakables_near(
        &mut self,
        pos: Vec3,
        radius: f32,
        damage: f32,
        impact_vel: Vec3,
    ) -> Vec<(u32, Vec3, String, bool, bool)> {
        let mut destroyed_ids = Vec::new();
        let mut results = Vec::new();
        for prop in &mut self.breakables {
            if prop.broken {
                continue;
            }
            let dx = pos.x - prop.center.x;
            let dz = pos.z - prop.center.z;
            let max_r = prop.bounding_radius_xz + radius;
            if dx * dx + dz * dz > max_r * max_r {
                continue;
            }
            let local = prop.inv_rotation * (pos - prop.center);
            if local.y.abs() > prop.half_extents.y + radius + 1.2 {
                continue;
            }
            if local.x.abs() <= prop.half_extents.x + radius
                && local.z.abs() <= prop.half_extents.z + radius
            {
                prop.hp = (prop.hp - damage).max(0.0);
                if prop.hp <= 0.0 {
                    prop.broken = true;
                    prop.impact_velocity = impact_vel;
                    destroyed_ids.push(prop.prop_id);
                    results.push((
                        prop.prop_id,
                        prop.center,
                        prop.sound.clone(),
                        prop.is_window,
                        prop.explodes,
                    ));
                }
            }
        }
        for pid in destroyed_ids {
            for mc in &mut self.mesh_colliders {
                if mc.prop_id == Some(pid) {
                    mc.active = false;
                }
            }
        }
        results
    }

    /// Exact DLL 0x1009a4a0 / 0x1009a712 (S1): on-foot pedestrian only, within 2.0 m
    /// (`dist_sq < 4.0`) and facing the switch (`ped_forward.dot(to_switch) > 0.5`).
    pub fn activate_switch_near(
        &mut self,
        ped_pos: Vec3,
        ped_forward: Vec3,
    ) -> Vec<(String, Vec3)> {
        let mut sound_events = Vec::new();
        let mut triggered_positions = Vec::new();
        let fwd_xz = Vec3::new(ped_forward.x, 0.0, ped_forward.z).normalize_or(Vec3::Z);
        for sw in &mut self.switches {
            if sw.cooldown <= 0.0 {
                let to_sw = sw.position - ped_pos;
                let dist_sq_3d = to_sw.length_squared();
                let dist_sq_xz = to_sw.x * to_sw.x + to_sw.z * to_sw.z;
                if dist_sq_3d < 4.0 || (dist_sq_xz < 4.0 && to_sw.y.abs() < 2.2) {
                    let facing_ok = if dist_sq_xz < 0.04 {
                        true
                    } else {
                        let dir_xz = Vec3::new(to_sw.x, 0.0, to_sw.z) / dist_sq_xz.sqrt();
                        fwd_xz.dot(dir_xz) > 0.5
                    };
                    if facing_ok {
                        sw.cooldown = 3.0;
                        sound_events.push((sw.sound.clone(), sw.position));
                        triggered_positions.push(sw.position);
                    }
                }
            }
        }
        if triggered_positions.is_empty() {
            return sound_events;
        }
        let mut remote_gates: Vec<usize> = Vec::new();
        for sp in &triggered_positions {
            let any_local = self
                .gates
                .iter()
                .any(|g| sp.distance_squared(g.position) <= 120.0 * 120.0);
            if !any_local
                && let Some((best_idx, _)) =
                    self.gates.iter().enumerate().min_by(|(_, a), (_, b)| {
                        sp.distance_squared(a.position)
                            .total_cmp(&sp.distance_squared(b.position))
                    })
            {
                remote_gates.push(best_idx);
            }
        }
        for (gate_idx, gate) in self.gates.iter_mut().enumerate() {
            let hit = triggered_positions
                .iter()
                .any(|sp| sp.distance_squared(gate.position) <= 120.0 * 120.0)
                || remote_gates.contains(&gate_idx);
            if hit {
                gate.hold_timer = 6.0;
                if !gate.is_open_state {
                    gate.is_open_state = true;
                    sound_events.push((gate.open_sound.clone(), gate.position));
                }
            }
        }
        sound_events
    }

    pub fn step_gates_and_switches(
        &mut self,
        actor_positions: &[Vec3],
        dt: f32,
    ) -> Vec<(String, Vec3)> {
        let mut sound_events = Vec::new();

        for sw in &mut self.switches {
            sw.cooldown = (sw.cooldown - dt).max(0.0);
        }

        for gate in &mut self.gates {
            let near_actor = actor_positions.iter().any(|p| {
                let d = *p - gate.position;
                d.x * d.x + d.z * d.z <= gate.trigger_radius * gate.trigger_radius
                    && d.y.abs() < 12.0
            });
            if near_actor {
                gate.hold_timer = 4.5;
            } else {
                gate.hold_timer = (gate.hold_timer - dt).max(0.0);
            }

            let want_open = gate.hold_timer > 0.0;
            if want_open && !gate.is_open_state {
                gate.is_open_state = true;
                sound_events.push((gate.open_sound.clone(), gate.position));
            } else if !want_open && gate.is_open_state {
                gate.is_open_state = false;
                sound_events.push((gate.close_sound.clone(), gate.position));
            }

            let speed = 0.95;
            if want_open {
                gate.open_progress = (gate.open_progress + speed * dt).min(1.0);
            } else {
                gate.open_progress = (gate.open_progress - speed * dt).max(0.0);
            }

            if let Some(ci) = gate.collider_idx
                && let Some(mc) = self.mesh_colliders.get_mut(ci)
            {
                mc.active = gate.open_progress <= 0.40;
            }
        }

        sound_events
    }

    pub fn is_on_regen_pad(&self, pos: Vec3) -> bool {
        // The vehicle position is near the tires. At local z=9.535 the Tube
        // deck is at 6.82, but H_REGEN is at 10.028. Approximate the chassis
        // with a sphere resting on the deck, not a point at ground level.
        self.touches_regen_pad(pos + Vec3::Y * 1.25, 1.25)
    }

    pub(crate) fn touches_regen_pad(&self, center: Vec3, radius: f32) -> bool {
        self.regen_pads
            .iter()
            .any(|p| center.distance_squared(p.position) <= (p.radius + radius).powi(2))
    }

    pub fn world_to_radar_uv(&self, pos: Vec3) -> Option<[f32; 2]> {
        let rm = self.radar_map.as_ref()?;
        let ws = rm.world_size.max(64) as f32;
        let px = (pos.x / 4096.0) * ws - rm.offsets[0] as f32;
        let pz = (pos.z / 4096.0) * ws - rm.offsets[1] as f32;
        let u = (px / 256.0).clamp(0.02, 0.98);
        let v = (1.0 - (pz / 256.0)).clamp(0.02, 0.98);
        Some([u, v])
    }
}

fn tri_height_at_xz(tri: &MeshTri, x: f32, z: f32) -> Option<f32> {
    let v0x = tri.c.x - tri.a.x;
    let v0z = tri.c.z - tri.a.z;
    let v1x = tri.b.x - tri.a.x;
    let v1z = tri.b.z - tri.a.z;
    let v2x = x - tri.a.x;
    let v2z = z - tri.a.z;

    let dot00 = v0x * v0x + v0z * v0z;
    let dot01 = v0x * v1x + v0z * v1z;
    let dot02 = v0x * v2x + v0z * v2z;
    let dot11 = v1x * v1x + v1z * v1z;
    let dot12 = v1x * v2x + v1z * v2z;

    let denom = dot00 * dot11 - dot01 * dot01;
    if denom.abs() < 1e-6 {
        return None;
    }
    let inv = 1.0 / denom;
    let u = (dot11 * dot02 - dot01 * dot12) * inv;
    let v = (dot00 * dot12 - dot01 * dot02) * inv;
    if u >= -0.001 && v >= -0.001 && (u + v) <= 1.001 {
        Some(tri.a.y + u * (tri.c.y - tri.a.y) + v * (tri.b.y - tri.a.y))
    } else {
        None
    }
}

fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return a + ab * v;
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return a + ac * w;
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return b + (c - b) * w;
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    a + ab * v + ac * w
}
