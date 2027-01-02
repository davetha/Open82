mod contacts;
mod shots;
mod surfaces;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;
pub use surfaces::SurfaceQuality;

use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use i82_formats::aim::AimNavMesh;
use i82_formats::ascii::{
    MapRadarDef, MsaLevel, ObjectClass, ObjectDef, ObjectPlacement, RoadSegment, SurfaceDef,
    WeatherKind, decode_i82_text, parse_map_radar, parse_stf,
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
    /// Parsed surface metadata. Wheel contact does not consume this as DPS.
    pub damage_per_sec: f32,
    pub on_driveable_prop: bool,
    /// What a wheel throws up here.
    pub throws: WheelThrows,
}

/// `Particle` of a ground in `terr_sq.def` (0x100b41bb).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WheelThrows {
    #[default]
    Nothing,
    LightDust,
    DarkDust,
    LightDirt,
    DarkDirt,
    TireSmoke,
    Leaves,
    Grass,
    Snow,
}

impl WheelThrows {
    fn parse(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "dust_light" => Self::LightDust,
            "dust_dark" => Self::DarkDust,
            "dirt_light" => Self::LightDirt,
            "dirt_dark" => Self::DarkDirt,
            "tire_smoke" => Self::TireSmoke,
            "leaves" => Self::Leaves,
            "grass" => Self::Grass,
            "snow" => Self::Snow,
            _ => Self::Nothing,
        }
    }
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
            throws: WheelThrows::Nothing,
        }
    }
}

#[derive(Debug, Clone)]
pub struct MeshTri {
    /// SBX texture quality at 0x1013df48. Wheels still read terrain/road.
    pub surface: Option<Arc<SurfaceQuality>>,
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub normal: Vec3,
    /// True when the raw (unflipped) triangle normal faces upward (`raw_n.y > 0.0`).
    /// Preserves deck tops vs tunnel/overpass undersides so ceiling clamps never push
    /// vehicles downward through bridge or Capture the Trout base decks.
    pub faces_up: bool,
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

// Scripted emplacements own projectiles without occupying vehicle roster slots.
pub(crate) fn bunker_id(placement: usize) -> u32 {
    0x8000_0000 | placement as u32
}

// Parametric interval of a line inside local box bounds.
pub(crate) fn box_interval(origin: Vec3, direction: Vec3, half: Vec3) -> Option<(f32, f32)> {
    let mut lo = f32::NEG_INFINITY;
    let mut hi = f32::INFINITY;
    for i in 0..3 {
        if direction[i].abs() < 1e-6 {
            if origin[i].abs() > half[i] {
                return None;
            }
            continue;
        }
        let a = (-half[i] - origin[i]) / direction[i];
        let b = (half[i] - origin[i]) / direction[i];
        lo = lo.max(a.min(b));
        hi = hi.min(a.max(b));
    }
    (lo <= hi).then_some((lo, hi))
}

// Outward normal of the closest face at a local segment entry.
pub(crate) fn box_normal(point: Vec3, half: Vec3) -> Vec3 {
    let gap = (half - point.abs()).abs();
    let axis = if gap.x <= gap.y && gap.x <= gap.z {
        0
    } else if gap.y <= gap.z {
        1
    } else {
        2
    };
    let mut normal = Vec3::ZERO;
    normal[axis] = point[axis].signum();
    normal
}

impl SolidBoxCollider {
    // The slewing SBX barrel can still be inside a corner of the fixed
    // placement. Extend its ray past the collision probe in that case.
    pub(crate) fn clear_bunker_muzzle(&self, muzzle: Vec3, direction: Vec3) -> Vec3 {
        let start = self.inv_rotation * (muzzle + Vec3::Y * 0.35 - self.center);
        let extent = self.half_extents + Vec3::splat(0.36);
        if start.abs().cmpge(extent).any() {
            return muzzle;
        }
        let dir = self.inv_rotation * direction;
        let mut exit = f32::INFINITY;
        for i in 0..3 {
            if dir[i].abs() > 1e-5 {
                exit = exit.min((extent[i].copysign(dir[i]) - start[i]) / dir[i]);
            }
        }
        muzzle + direction * exit
    }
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
    /// Sloped faces of a solid building. Wheels never climb these, so they stop a car.
    pub(crate) bank_tris: Vec<MeshTri>,
    pub(crate) activation: u32,
}

impl MeshCollider {
    // Is this point under the outside of a low cap? In a room the nearest face overhead
    // is a ceiling, which faces down.
    fn encloses(&self, p: Vec3) -> bool {
        const REACH: f32 = 2.;
        self.floor_tris
            .iter()
            .filter(|t| t.max_y > p.y && t.min_y < p.y + REACH)
            .filter_map(|t| Some((tri_height_at_xz(t, p.x, p.z)?, t.faces_up)))
            .filter(|(y, _)| (p.y..p.y + REACH).contains(y))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .is_some_and(|(_, up)| up)
    }

    /// Mark a discontinuity even if both transitions happen between strides.
    pub fn set_active(&mut self, active: bool) {
        if self.active != active {
            self.active = active;
            self.activation = self.activation.wrapping_add(1);
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct WallSweep {
    pub(crate) activation: u32,
    pub(crate) prop: Option<u32>,
    pub(crate) corners: Vec<(Vec3, Vec3)>,
    pub(crate) edges: Vec<[usize; 2]>,
    pub(crate) deviation: f64,
}

/// Hit points of a prop that only a mission script can destroy.
pub const SCRIPT_ONLY_HP: f32 = f32::MAX;

#[derive(Debug, Clone)]
pub struct BreakableProp {
    pub prop_id: u32,
    pub team: i32,
    pub name: String,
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
    /// A car knocked it over, so it flies off whole.
    pub rammed: bool,
}

impl BreakableProp {
    pub fn script_only(&self) -> bool {
        self.max_hp == SCRIPT_ONLY_HP
    }
}

/// The throw of a rammed object is the car's impulse over the car's mass (0x101e8867). The
/// impulse is passed on for this mass, so the other players need not know the car.
pub const RAM_MASS_KG: f32 = 1500.;

#[derive(Debug, Clone)]
pub struct GateInstance {
    pub prop_id: u32,
    pub name: String,
    pub position: Vec3,
    pub open_progress: f32,
    /// A duration can be supplied by a scenario. Retail gate state latches.
    pub hold_timer: Option<f32>,
    pub animation_duration: f32,
    pub model_file: String,
    pub open_sound: String,
    pub close_sound: String,
    pub collider_idx: Option<usize>,
    pub is_open_state: bool,
}

#[derive(Debug, Clone)]
pub struct SwitchInstance {
    pub prop_id: u32,
    pub position: Vec3,
    pub name: String,
    pub forward: Vec3,
    pub is_open_state: bool,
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
    plant: u8,
    throws: WheelThrows,
}

// terr_sq.def IDs are two bytes (including digits and underscores). Audio consumers
// index the world's surface names separately from the MRM texture slots.
fn parse_materials(text: &str, surfaces: &mut Vec<SurfaceDef>) -> Vec<([u8; 2], Material)> {
    let mut records = Vec::new();
    for SurfaceQuality {
        id,
        friction,
        resistance,
        damage,
        audio,
        plant,
        particle,
        ..
    } in surfaces::qualities(text)
    {
        let name = match audio.as_str() {
            "Concrete" => "Paved-Road",
            "Dirt" => "Packed-Dirt",
            _ => audio.as_str(),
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
                plant,
                throws: WheelThrows::parse(&particle),
            },
        ));
    }
    records
}

#[derive(Clone)]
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

// 0x100e04b0 marks the 16 m squares under both edges of a road.
pub(crate) fn square(p: Vec2) -> (i32, i32) {
    let p = (p / 16.).floor().as_ivec2();
    (p.x, p.y)
}

fn road_squares(tiles: &RoadTiles) -> HashSet<(i32, i32)> {
    let mut squares = HashSet::new();
    for tri in tiles.values().flatten() {
        let [a, b, c] = tri.points;
        for (p, q) in [(a, b), (b, c), (c, a)] {
            let steps = (p.distance(q) / 4.).ceil().max(1.) as usize;
            squares.extend((0..=steps).map(|i| square(p.lerp(q, i as f32 / steps as f32))));
        }
    }
    squares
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

// The right and left edge along a road, seen in drawing direction, about every two metres
// (0x100a5850, 0x100a5b30). The rest of a segment counts towards the first step of the next.
fn road_edges(road: &i82_formats::ascii::RoadDef) -> Vec<(Vec2, Vec2)> {
    const STEP: f32 = 2.;
    let half = road.lanes.max(1) as f32 * 2.5;
    let mut edges = Vec::new();
    let mut left_over = STEP;
    for segment in &road.segments {
        let at = |t: f32| match segment {
            RoadSegment::Straight([a, b]) => a.xz().lerp(b.xz(), t),
            RoadSegment::Curved([a, b, c, d]) => {
                let u = 1. - t;
                a.xz() * (u * u * u)
                    + b.xz() * (3. * u * u * t)
                    + c.xz() * (3. * u * t * t)
                    + d.xz() * (t * t * t)
            }
        };
        let length = match segment {
            RoadSegment::Straight([a, b]) => a.xz().distance(b.xz()),
            RoadSegment::Curved([a, b, c, d]) => [(a, b), (b, c), (c, d)]
                .map(|(p, q)| p.xz().distance(q.xz()))
                .iter()
                .sum(),
        };
        // Ten looks per metre, and a bound for a broken file.
        let looks = (length * 10.).clamp(1., 100_000.) as usize;
        let mut before = at(0.);
        for i in 0..=looks {
            let t = |i: usize| i.min(looks) as f32 / looks as f32;
            let point = at(t(i));
            left_over += point.distance(before);
            let ahead = at(t(i + 1)) - at(t(i.saturating_sub(1)));
            before = point;
            if left_over >= STEP
                && let Some(dir) = ahead.try_normalize()
            {
                left_over = 0.;
                let side = dir.perp() * half;
                edges.push((point + side, point - side));
            }
        }
    }
    edges
}

// This is a global config.def token (0x10070028), independent of
// World_Data in an MSA or the engine tier in a CDF.
fn configured_gravity(vfs: &dyn VfsProvider) -> f32 {
    let mut gravity = crate::vehicle::GRAVITY;
    if let Ok(bytes) = vfs.read_bytes("config.def") {
        for line in decode_i82_text(&bytes).lines() {
            let mut fields = line
                .split("//")
                .next()
                .unwrap_or_default()
                .split(|c: char| c.is_ascii_whitespace() || matches!(c, ':' | '='))
                .filter(|s| !s.is_empty());
            if fields
                .next()
                .is_some_and(|s| s.eq_ignore_ascii_case("Gravity_Scale"))
                && let Some(scale) = fields.next().and_then(|s| s.parse::<f32>().ok())
                && scale >= 0.
                && (9.8 * scale).is_finite()
            {
                gravity = 9.8 * scale;
            }
        }
    }
    gravity
}

/// Lost Features low gravity: `Gravity_Scale 1.0`, half the stock 19.6.
pub const LOW_GRAVITY: f32 = 9.8;

impl SimWorld {
    /// Lost Features weather. `None` restores what the map asks for.
    pub fn set_weather(&mut self, kind: WeatherKind) {
        self.weather = if kind == WeatherKind::None {
            self.arena_weather
        } else {
            kind
        };
    }

    pub fn set_low_gravity(&mut self, on: bool) {
        self.gravity = if on {
            self.arena_gravity.min(LOW_GRAVITY)
        } else {
            self.arena_gravity
        };
    }

    /// People fall at the original's fixed rate unless the low gravity option is on.
    pub(crate) fn ped_gravity(&self) -> f32 {
        if self.gravity < self.arena_gravity {
            crate::pedestrian::PED_GRAVITY * self.gravity / self.arena_gravity
        } else {
            crate::pedestrian::PED_GRAVITY
        }
    }
}

// State of the weather object, separate from terrain and tire materials.
#[derive(Default, Clone)]
pub(crate) struct WeatherState {
    kind: WeatherKind,
    heading: f32,
    particle_delay: f32,
    storm_delay: f32,
    pub(crate) flash: bool,
}

impl WeatherState {
    pub(crate) fn advance(
        &mut self,
        kind: WeatherKind,
        player: Option<(Vec3, Vec3)>,
        dt: f32,
        rng: &mut u32,
        drops: &mut Vec<glam::Vec2>,
    ) -> Vec3 {
        // 0x100c9554, 0x100c97cf. The first update belongs to the
        // weather object, even when it is created after simulation start.
        if kind != self.kind {
            *self = Self {
                kind,
                storm_delay: 13.,
                ..Default::default()
            };
            return Vec3::ZERO;
        }
        if kind == WeatherKind::None {
            return Vec3::ZERO;
        }
        let mut draw = || crate::vehicle::retail_draw(rng) & 0x7fff;
        let elapsed = dt.min(1.);
        if kind == WeatherKind::Thunderstorm {
            // 0x100c991b..0x100c9a7d. A flash cannot stay on for two ticks.
            self.storm_delay -= elapsed;
            if self.storm_delay <= 0. {
                self.storm_delay = 3. + f32::from(draw() % 1000) / 1000. * 10.;
            }
            self.flash = self.storm_delay <= 1. && !self.flash && draw() & 1 != 0;
        }
        if kind != WeatherKind::Snowing {
            // 0x100c9a83..0x100c9c86 spends two screen coordinates per
            // type-40 particle before drawing the wind heading.
            self.particle_delay -= elapsed;
            if let Some((velocity, forward)) = player {
                let speed = if velocity.dot(forward) < 0. {
                    1.
                } else {
                    velocity.length().clamp(1., 1000.)
                };
                let period = if kind == WeatherKind::Raining {
                    0.7
                } else {
                    1.
                } / speed;
                while self.particle_delay < 0. {
                    let mut across = || f32::from(draw() % 1000) * 0.001;
                    let at = glam::Vec2::new(across(), across());
                    // Nobody collects them on a server or in a test.
                    if drops.len() < 64 {
                        drops.push(at);
                    }
                    self.particle_delay += period;
                }
            }
        }
        let rate = (f32::from(draw() % 1000) - 500.) * 0.002 * 0.5;
        self.heading += dt * rate;
        let (sin, cos) = f64::from(self.heading).sin_cos();
        Vec3::new((1.5 * sin) as f32, 0., (1.5 * cos) as f32)
    }
}

const COLLIDER_GRID_CELL: f32 = 64.0;
const COLLIDER_GRID_PAD: f32 = 1.0;

#[inline]
fn collider_cell(coord: f32) -> i32 {
    (coord / COLLIDER_GRID_CELL).floor() as i32
}

#[derive(Clone)]
struct ColliderSpatialGrid {
    mesh_len: usize,
    box_len: usize,
    mesh_cells: HashMap<(i32, i32), Vec<usize>>,
    box_cells: HashMap<(i32, i32), Vec<usize>>,
    gate_meshes: Vec<usize>,
}

impl ColliderSpatialGrid {
    fn build(
        mesh_colliders: &[MeshCollider],
        box_colliders: &[SolidBoxCollider],
        gates: &[GateInstance],
    ) -> Self {
        let mut gate_meshes: Vec<usize> = Vec::new();
        for (idx, mc) in mesh_colliders.iter().enumerate() {
            let is_gate = gates.iter().any(|g| {
                g.collider_idx == Some(idx)
                    || (mc.prop_id.is_some() && mc.prop_id == Some(g.prop_id))
            });
            if is_gate {
                gate_meshes.push(idx);
            }
        }
        let mut mesh_cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (idx, mc) in mesh_colliders.iter().enumerate() {
            if gate_meshes.binary_search(&idx).is_ok() {
                continue;
            }
            if !mc.min_x.is_finite()
                || !mc.max_x.is_finite()
                || !mc.min_z.is_finite()
                || !mc.max_z.is_finite()
            {
                continue;
            }
            let x0 = collider_cell(mc.min_x - COLLIDER_GRID_PAD);
            let x1 = collider_cell(mc.max_x + COLLIDER_GRID_PAD);
            let z0 = collider_cell(mc.min_z - COLLIDER_GRID_PAD);
            let z1 = collider_cell(mc.max_z + COLLIDER_GRID_PAD);
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    mesh_cells.entry((cx, cz)).or_default().push(idx);
                }
            }
        }
        let mut box_cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (idx, b) in box_colliders.iter().enumerate() {
            let r = b.bounding_radius_xz.max(b.half_extents.length()) + COLLIDER_GRID_PAD;
            if !r.is_finite() || !b.center.x.is_finite() || !b.center.z.is_finite() {
                continue;
            }
            let x0 = collider_cell(b.center.x - r);
            let x1 = collider_cell(b.center.x + r);
            let z0 = collider_cell(b.center.z - r);
            let z1 = collider_cell(b.center.z + r);
            for cz in z0..=z1 {
                for cx in x0..=x1 {
                    box_cells.entry((cx, cz)).or_default().push(idx);
                }
            }
        }
        Self {
            mesh_len: mesh_colliders.len(),
            box_len: box_colliders.len(),
            mesh_cells,
            box_cells,
            gate_meshes,
        }
    }

    #[inline]
    fn meshes_valid(&self, len: usize) -> bool {
        len > 16 && len == self.mesh_len
    }

    #[inline]
    fn boxes_valid(&self, len: usize) -> bool {
        len > 16 && len == self.box_len
    }
}

enum ColliderIdxIter<'a> {
    All(std::ops::Range<usize>),
    Single {
        cell: &'a [usize],
        extra: &'a [usize],
        pos: usize,
    },
    Multi(std::vec::IntoIter<usize>),
}

impl Iterator for ColliderIdxIter<'_> {
    type Item = usize;

    #[inline]
    fn next(&mut self) -> Option<usize> {
        match self {
            Self::All(r) => r.next(),
            Self::Single { cell, extra, pos } => {
                let i = *pos;
                if i < cell.len() {
                    *pos = i + 1;
                    Some(cell[i])
                } else {
                    let j = i - cell.len();
                    if j < extra.len() {
                        *pos = i + 1;
                        Some(extra[j])
                    } else {
                        None
                    }
                }
            }
            Self::Multi(it) => it.next(),
        }
    }
}

#[derive(Clone)]
pub struct SimWorld {
    entity_audio: surfaces::EntityAudio,
    prop_audio: HashMap<u32, String>,
    box_props: Vec<u32>,
    probe_excluded: Vec<bool>,
    bsp_breakaways: Vec<bool>,
    shot_bodies: BTreeMap<u32, shots::ShotBody>,
    /// Placements a car hits as plain boxes, which push back harder than a mesh.
    pub(crate) solid_boxes: BTreeSet<u32>,
    pub(crate) solid_poles: BTreeSet<u32>,
    texture_materials: Vec<Material>,
    road_tiles: RoadTiles,
    pub(crate) road_cells: HashSet<(i32, i32)>,
    pub(crate) road_edges: Vec<Vec<(Vec2, Vec2)>>,
    collider_grid: ColliderSpatialGrid,
    pub level_name: String,
    pub description: String,
    pub terrain: MrmTerrain,
    pub surfaces: Vec<SurfaceDef>,
    pub water_level: f32,
    /// Downward acceleration shared by rigid bodies and mortar shells.
    pub gravity: f32,
    /// `gravity` as loaded, before the Lost Features low-gravity option.
    arena_gravity: f32,
    arena_weather: WeatherKind,
    /// Global particle setting (DLL 0x102edd18 + 0x188). Independent of wet physics.
    pub particle_detail: f32,
    pub weather: i82_formats::ascii::WeatherKind,
    pub music_track: Option<u32>,
    pub env_sounds: Vec<i82_formats::ascii::EnvSound>,
    pub radar_map: Option<MapRadarDef>,
    pub nav_mesh: Option<AimNavMesh>,
    pub box_colliders: Vec<SolidBoxCollider>,
    pub camera_occluder_boxes: Vec<SolidBoxCollider>,
    tower_effects: BTreeMap<u32, Vec3>,
    // STRU actor origins differ from the centers of aggregate collision boxes.
    prop_origins: BTreeMap<u32, Vec3>,
    /// Where the last shot met each prop (+0x254). Long ones start to fall there.
    pub prop_contacts: BTreeMap<u32, Vec3>,
    pub(crate) breakable_boxes: BTreeMap<u32, Vec<SolidBoxCollider>>,
    pub(crate) bunker_colliders: BTreeMap<u32, SolidBoxCollider>,
    /// Mesh collider that takes over when a prop with an `H_DEAD` wreck breaks.
    pub(crate) wrecks: BTreeMap<u32, usize>,
    /// The leaves of each gate where they stand when it is open.
    pub(crate) open_leaves: BTreeMap<u32, usize>,
    pub mesh_colliders: Vec<MeshCollider>,
    /// Damage this machine did to things that still stand, until the room is told.
    pub prop_hurts: HashMap<u32, f32>,
    pub breakables: Vec<BreakableProp>,
    pub gates: Vec<GateInstance>,
    // Static GATE placements answer script queries without entering
    // the host's moving-door list or deactivating their building.
    static_gates: Vec<(String, bool)>,
    pub(crate) gate_revision: u32,
    pub(crate) wall_sweeps: BTreeMap<usize, WallSweep>,
    pub switches: Vec<SwitchInstance>,
    pub regen_pads: Vec<RegenPad>,
    ped_pad_sphere: (Vec3, f32),
    pub trout_zones: Vec<TroutZone>,
    pub spawn_points: Vec<SpawnPoint>,
    pub race_checkpoints: Vec<Vec3>,
    pub(crate) race_finish: Option<Vec3>,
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

// The model with clip 0 at its end: where the original's gate leaves are solid once open.
fn open_pose(model: &SbxModel) -> SbxModel {
    let mut open = model.clone();
    for node in &mut open.nodes {
        let base = Mat4::from_cols_array_2d(&node.local_transform);
        for anim in &node.animations {
            match anim {
                SbxNodeAnim::Transform {
                    id: 0,
                    rotations,
                    positions,
                    scales,
                    ..
                } => {
                    let (mut scale, mut rotation, mut position) =
                        base.to_scale_rotation_translation();
                    // Keys hold the inverse of the rotation in the rows.
                    if let Some(q) = rotations
                        .last()
                        .map(|k| Quat::from_array(k.value))
                        .filter(|q| q.length_squared() > 1e-10)
                    {
                        rotation = q.normalize().conjugate();
                    }
                    if let Some(k) = positions.last() {
                        position = Vec3::from_array(k.value);
                    }
                    if let Some(s) = scales
                        .last()
                        .map(|k| Vec3::from_array(k.value))
                        .filter(|s| s.is_finite() && s.abs().min_element() > 1e-3)
                    {
                        scale = s;
                    }
                    node.local_transform =
                        Mat4::from_scale_rotation_translation(scale, rotation, position)
                            .to_cols_array_2d();
                }
                SbxNodeAnim::VertexMorph { id: 0, frames, .. } => {
                    if let (Some(mesh), Some(last)) = (&mut node.mesh, frames.last())
                        && last.vertices.len() == mesh.vertices.len()
                    {
                        mesh.vertices.clone_from(&last.vertices);
                    }
                }
                _ => {}
            }
        }
    }
    open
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

pub(crate) fn make_mesh_collider(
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
    let bank_tris = floor_tris
        .iter()
        .filter(|t| !is_support && t.faces_up && t.normal.y < 0.95 && t.max_y - t.min_y >= 0.45)
        .cloned()
        .collect();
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
        bank_tris,
        activation: 0,
    })
}

/// Height above the feet below which a wall or box is passed over.
#[derive(Clone, Copy)]
pub(crate) struct Clearance {
    pub mesh: f32,
    pub solid_box: f32,
    /// Real hull top. Walls are then measured from the middle of the hull itself.
    pub hull_top: Option<f32>,
}

pub(crate) const WALKER_CLEARANCE: Clearance = Clearance {
    mesh: 0.35,
    solid_box: 0.1,
    hull_top: None,
};

// A pole is a zero-width segment at 0x101d3230; keep just enough width for a box.
const POLE_HALF_WIDTH: f32 = 0.05;

/// Centre, half size and turn of a collision box in the model's own space.
type LocalBox = (Vec3, Vec3, Quat);

fn local_box_bounds(boxes: &[LocalBox]) -> (Vec3, Vec3) {
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for &(center, half, turn) in boxes {
        let m = Mat3::from_quat(turn);
        let reach = m.x_axis.abs() * half.x + m.y_axis.abs() * half.y + m.z_axis.abs() * half.z;
        min = min.min(center - reach);
        max = max.max(center + reach);
    }
    (min, max)
}

/// Retail `0x100b0857..0x100b0bf5`, for objects without `BSP_Collision`. Under
/// `H_COLL`, `H_POL*` is a vertical pole spanning the model height, `H_BOX*` is a
/// box, and other names are ignored (case matters). Without `H_COLL`, one box
/// covers the whole LOD1 model.
fn retail_collision_boxes(model: &SbxModel) -> Vec<LocalBox> {
    let has_ancestor = |mut ni: usize, names: &[&str]| {
        for _ in 0..=model.nodes.len() {
            if names
                .iter()
                .any(|n| model.nodes[ni].name.eq_ignore_ascii_case(n))
            {
                return true;
            }
            match model.nodes[ni].parent {
                Some(p) if p < model.nodes.len() && p != ni => ni = p,
                _ => break,
            }
        }
        false
    };
    let bounds = |keep: &dyn Fn(usize) -> bool| {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for (ni, node) in model.nodes.iter().enumerate() {
            let Some(mesh) = node.mesh.as_ref().filter(|_| keep(ni)) else {
                continue;
            };
            let mat = model.world_transform(ni);
            for &v in &mesh.vertices {
                let p = mat.transform_point3(Vec3::from_array(v));
                if p.is_finite() {
                    min = min.min(p);
                    max = max.max(p);
                }
            }
        }
        (min.is_finite() && max.is_finite()).then_some((min, max))
    };
    let has_lod1 = model.find_node("H_LOD1").is_some();
    let visible = bounds(&|ni| {
        (!has_lod1 || has_ancestor(ni, &["H_LOD1"]))
            && !has_ancestor(
                ni,
                &[
                    "H_COLL", "H_HULK", "H_CHUNK", "H_CHUNKS", "H_DAMAGE", "H_DEAD", "H_DEATH",
                    "H_ANIM", "H_VPIT", "H_LIGHTS", "H_LGTC",
                ],
            )
    });
    let as_box = |(min, max): (Vec3, Vec3)| ((min + max) * 0.5, (max - min) * 0.5, Quat::IDENTITY);

    let Some(coll) = model.find_node("H_COLL") else {
        // Flat road decals have a zero-height box, which a car never touches.
        let solid = visible.filter(|(min, max)| max.y - min.y >= 0.05);
        return solid.map(as_box).into_iter().collect();
    };
    let mut out = Vec::new();
    for (ni, node) in model.nodes.iter().enumerate() {
        if node.parent != Some(coll) {
            continue;
        }
        if node.name.starts_with("H_POL") {
            if let Some((min, max)) = visible {
                let at = model.world_transform(ni).transform_point3(Vec3::ZERO);
                let (center, half, _) = as_box((at.with_y(at.y + min.y), at.with_y(at.y + max.y)));
                out.push((
                    center,
                    half + Vec3::new(POLE_HALF_WIDTH, 0., POLE_HALF_WIDTH),
                    Quat::IDENTITY,
                ));
            }
        } else if node.name.starts_with("H_BOX") {
            // 0x10108790 measures the box along the node's own axes, and 0x100b0a8b
            // hands the node's turn on with it.
            let (scale, turn, at) = model.world_transform(ni).to_scale_rotation_translation();
            let Some(mesh) = node.mesh.as_ref().filter(|_| turn.is_finite()) else {
                continue;
            };
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for &v in &mesh.vertices {
                let p = Vec3::from_array(v) * scale;
                if p.is_finite() {
                    min = min.min(p);
                    max = max.max(p);
                }
            }
            if min.is_finite() && max.is_finite() {
                let (center, half, _) = as_box((min, max));
                out.push((at + turn * center, half, turn));
            }
        }
    }
    out
}

#[allow(clippy::type_complexity)]
fn extract_mesh_tris_and_coll_boxes(
    model: &SbxModel,
    qualities: &[Arc<SurfaceQuality>],
    world_pos: Vec3,
    world_rot: Quat,
    extract_tris: bool,
    split_animated_leaves: bool,
    wreck: bool,
) -> (
    Vec<LocalBox>,
    Vec<(Vec3, Vec3)>,
    Vec<MeshTri>,
    Vec<MeshTri>,
    Vec<MeshTri>,
    Vec<MeshTri>,
) {
    let mut camera_boxes: Vec<(Vec3, Vec3)> = Vec::new();
    let mut floor_tris: Vec<MeshTri> = Vec::new();
    let mut wall_tris: Vec<MeshTri> = Vec::new();
    let mut leaf_floor_tris: Vec<MeshTri> = Vec::new();
    let mut leaf_wall_tris: Vec<MeshTri> = Vec::new();
    let materials: Vec<_> = model
        .materials
        .iter()
        .map(|m| surfaces::object_quality(qualities, m.texture_name.as_deref()))
        .collect();
    let has_lod1 = model.find_node("H_LOD1").is_some();
    let world_mat = Mat4::from_rotation_translation(world_rot, world_pos);

    for (ni, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        let mut cur = ni;
        let mut in_coll = false;
        let mut skip_lod1 = false;
        let mut in_wreck = false;
        let mut guard = 0;
        while guard <= model.nodes.len() {
            let n = &model.nodes[cur].name;
            if n.eq_ignore_ascii_case("H_COLL") {
                in_coll = true;
            }
            let lower_detail =
                has_lod1 && (n.eq_ignore_ascii_case("H_LOD2") || n.eq_ignore_ascii_case("H_LOD3"));
            // Wrecks hang under `H_DAMAGE` in some models, so only the detail level matters there.
            if lower_detail
                || !wreck
                    && [
                        "H_HULK", "H_CHUNK", "H_CHUNKS", "H_DAMAGE", "H_ANIM", "H_VPIT",
                        "H_LIGHTS", "H_LGTC",
                    ]
                    .iter()
                    .any(|s| n.eq_ignore_ascii_case(s))
            {
                skip_lod1 = true;
            }
            in_wreck |= n.eq_ignore_ascii_case("H_DEAD") || n.eq_ignore_ascii_case("H_DEATH");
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

        if in_coll || skip_lod1 || in_wreck != wreck {
            continue;
        }

        let at_car_height = span.y >= 0.45 && min_pt.y < 2.6 && (span.x >= 0.9 || span.z >= 0.9);
        if !at_car_height
            && ((span.x >= 1.2 && span.z >= 1.2) || (span.y >= 0.08 && span.x.max(span.z) >= 2.0))
        {
            // Overhead canopies, porch awnings (e.g. a_vmbhm1.six cube1 at Y=2.62), and thin
            // flat eaves are excluded from ground-level vehicle boxes but must block camera rays.
            camera_boxes.push((local_center, half_extents.max(Vec3::splat(0.12))));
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
                    surface: materials
                        .get(face.material_index as usize)
                        .cloned()
                        .flatten(),
                    a,
                    b,
                    c,
                    normal: if n.y < 0.0 { -n } else { n },
                    faces_up: n.y > 0.0,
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

    (
        retail_collision_boxes(model),
        camera_boxes,
        floor_tris,
        wall_tris,
        leaf_floor_tris,
        leaf_wall_tris,
    )
}

// The gun's own model, hull and barrels, in its own axes.
fn bunker_box(vdf_file: &str, vfs: &dyn VfsProvider) -> (Vec3, Vec3) {
    vfs.read_bytes(vdf_file)
        .ok()
        .and_then(|b| i82_formats::ascii::parse_vdf(&decode_i82_text(&b)).ok())
        .and_then(|vdf| {
            let stem = vdf.chassis.trim().to_ascii_lowercase();
            let cdf = format!("{}.cdf", stem.trim_end_matches(".cdf"));
            let cdf = vfs.read_bytes(&cdf).ok()?;
            let cdf = i82_formats::ascii::parse_cdf(&decode_i82_text(&cdf)).ok()?;
            let geom = cdf.entity.geometry_files.first()?;
            let bytes = resolve_sbx_bytes(&geom.trim().to_ascii_lowercase(), vfs)?;
            crate::vehicle::model_bounds(&SbxModel::parse(&bytes).ok()?)
        })
        .map(|(min, max)| ((min + max) * 0.5, (max - min) * 0.5))
        // Size of the small armoured bunker, for a gun whose model is missing.
        .unwrap_or((Vec3::Y * 1.6, Vec3::new(3.4, 1.8, 3.4)))
}

// PEDO 0x10092dd0..0x10092e0b trims the model by .1 on X/Z,
// and fixes Y to .65..1.4 before the same sphere builder as CAR.
fn pedestrian_pad_sphere(vfs: &dyn VfsProvider, has_pads: bool) -> (Vec3, f32) {
    let model = has_pads
        .then(|| resolve_sbx_bytes("taurus.six", vfs))
        .flatten()
        .and_then(|bytes| SbxModel::parse(&bytes).ok());
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    if let Some(model) = model {
        for (i, node) in model.nodes.iter().enumerate() {
            if let Some(mesh) = &node.mesh {
                let m = model.world_transform(i);
                for &vertex in &mesh.vertices {
                    let p = m.transform_point3(Vec3::from_array(vertex));
                    min = min.min(p);
                    max = max.max(p);
                }
            }
        }
    }
    if !min.is_finite() || !max.is_finite() {
        return (Vec3::Y * 1.025, 0.5);
    }
    let trim = Vec3::new(0.1, 0., 0.1);
    pad_sphere(min.with_y(0.65) + trim, max.with_y(1.4) - trim)
}

// 0x101d73e3..0x101d751e, local box midpoint and half diagonal.
pub(crate) fn pad_sphere(min: Vec3, max: Vec3) -> (Vec3, f32) {
    let half = (max - min) * 0.5;
    (min + half, half.length())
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

        let qualities = vfs
            .read_bytes("ldm_sq.def")
            .map(|b| {
                surfaces::qualities(&decode_i82_text(&b))
                    .map(Arc::new)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let entity_audio = vfs
            .read_bytes("entaudio.def")
            .map(|b| surfaces::EntityAudio::parse(&decode_i82_text(&b)))
            .unwrap_or_default();
        let mut prop_audio = HashMap::new();
        let mut box_props = Vec::new();
        let mut box_colliders = Vec::new();
        let mut camera_occluder_boxes = Vec::new();
        let mut probe_excluded = vec![false; msa.objects.len()];
        let mut bsp_breakaways = vec![false; msa.objects.len()];
        let mut shot_bodies = BTreeMap::new();
        let mut shot_models: HashMap<String, Option<Arc<shots::ShotModel>>> = HashMap::new();
        let mut solid_boxes = BTreeSet::new();
        let mut solid_poles = BTreeSet::new();
        let mut tower_effects = BTreeMap::new();
        let mut breakable_boxes = BTreeMap::new();
        let mut bunker_colliders = BTreeMap::new();
        let mut bunker_bounds: HashMap<String, (Vec3, Vec3)> = HashMap::new();
        let mut wrecks: BTreeMap<u32, usize> = BTreeMap::new();
        let mut open_leaves: BTreeMap<u32, usize> = BTreeMap::new();
        let mut mesh_colliders = Vec::new();
        let mut breakables = Vec::new();
        let mut gates = Vec::new();
        let mut static_gates = Vec::new();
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
                // 0x10075b92..0x10075c09 creates the contact sphere at
                // frm-H_FLAG. All four shipped bases use a_flgbs1.sbx
                // (translation 0,2.5,0) and the default radius 0x100756ee.
                trout_zones.push(TroutZone {
                    team,
                    position: pos + rot * Vec3::Y * 2.5,
                    radius: 1.0,
                });
            }

            if file_low.contains("bnk") && file_low.ends_with(".vdf") {
                let (center, half_extents) = *bunker_bounds
                    .entry(file_low.clone())
                    .or_insert_with(|| bunker_box(&file_low, vfs));
                bunker_colliders.insert(
                    bunker_id(placement_idx),
                    SolidBoxCollider {
                        center: pos + rot * center,
                        half_extents,
                        rotation: rot,
                        inv_rotation: rot.inverse(),
                        // The wall-mounted guns are tipped, so any axis can lie flat.
                        bounding_radius_xz: half_extents.length() + 0.2,
                    },
                );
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

            // STRU +0x248 and +0x24b are STF tokens 6 and 8. AI_Ignore
            // is a different token (10) and is not tested by this cast.
            probe_excluded[placement_idx] =
                stf_def.driveable || stf_def.breakaway || stf_def.class == ObjectClass::CtfBase;
            if let Some(name) = &stf_def.entity.surface_audio_type {
                prop_audio.insert(placement_idx as u32, name.to_ascii_lowercase());
            }
            let Some(geom) = stf_def.entity.geometry_files.first() else {
                continue;
            };
            let gkey = geom.trim().to_ascii_lowercase();
            let model = if let Some(c) = sbx_cache.get(&gkey) {
                c.clone()
            } else {
                let parsed = resolve_sbx_bytes(&gkey, vfs).and_then(|b| SbxModel::parse(&b).ok());
                sbx_cache.insert(gkey.clone(), parsed.clone());
                parsed
            };

            let Some(model) = model else {
                continue;
            };

            // 0x1009f3f7..0x1009f4cd: Regen_Object registers a sphere at
            // frm-H_REGEN. The separate animated aagyrpt1 is a Structure_Object.
            // Trigger_Radius alone is also used by other classes (e.g. gates).
            if stf_def.class == ObjectClass::Regen
                && let Some(node) = model.find_node("H_REGEN")
            {
                let local = model.world_transform(node).w_axis.truncate();
                regen_pads.push(RegenPad {
                    position: pos + rot * local,
                    radius: stf_def
                        .trigger_radius
                        .filter(|&r| r >= 0.001)
                        .unwrap_or(1.0),
                });
            }

            if stf_def.class == ObjectClass::Switch {
                switches.push(SwitchInstance {
                    prop_id: placement_idx as u32,
                    position: pos,
                    name: placement.name.clone(),
                    forward: rot * Vec3::Z,
                    is_open_state: false,
                    sound: stf_def
                        .open_sound
                        .clone()
                        .unwrap_or_else(|| "bswitchn.wav".to_string()),
                });
            }

            if file_low == "aaeptwr1.stf" {
                let y = terrain.sample_height(pos.x, pos.z).unwrap_or_default() + 10.;
                tower_effects.insert(placement_idx as u32, pos.with_y(y));
            }

            let mut shot_body = |breakaway| {
                let shape = shot_models.entry(gkey.clone());
                let shape = shape.or_insert_with(|| shots::ShotModel::new(&model));
                if let Some(shape) = shape {
                    shot_bodies.insert(
                        placement_idx as u32,
                        shots::ShotBody {
                            model: shape.clone(),
                            position: pos,
                            rotation: rot,
                            breakaway,
                        },
                    );
                }
            };
            if stf_def.window || stf_def.breakaway {
                shot_body(true);
                bsp_breakaways[placement_idx] = stf_def.bsp_collision;
                let (boxes, _, _, _, _, _) =
                    extract_mesh_tris_and_coll_boxes(&model, &[], pos, rot, false, false, false);
                let (min_p, max_p) = local_box_bounds(&boxes);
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
                let max_hp = stf_def.hit_points.unwrap_or(100.0).max(1.0);
                breakables.push(BreakableProp {
                    prop_id: placement_idx as u32,
                    team: placement.team,
                    name: placement.name.clone(),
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
                    // Defaults set at 0x100b04e2 and 0x100b04ad. A window sounds its death (0x100b2426).
                    sound: if stf_def.window {
                        stf_def.death_sound.as_ref()
                    } else {
                        None
                    }
                    .or(stf_def.breakaway_sound.as_ref())
                    .cloned()
                    .unwrap_or_else(|| "bcactusx.wav".to_string()),
                    broken: false,
                    impact_velocity: Vec3::ZERO,
                    rammed: false,
                });
                continue;
            }

            // Retail Gate_Object handling: every Gate_Object with moving SBX door animation
            // (including driveable ramp-gates aaedrjp1 & mall doors a_mldpd1!) splits its static
            // structure (ramps/walls) from its animated door leaves so the ramps/walls stay solid
            // while the open doorway lets cars drive cleanly through!
            // +0x298 belongs to the class, even on a model with no moving
            // clip. In that case the animation dispatch leaves the BSP alone.
            let is_gate = stf_def.class == ObjectClass::Gate;
            let has_moving_gate_anim = is_gate
                && (0..model.nodes.len()).any(|ni| node_or_ancestor_is_animated(&model, ni));
            if is_gate && !has_moving_gate_anim {
                static_gates.push((placement.name.clone(), false));
            }
            // 0x10087770 selects clip 0, flag 8 for reverse playback.
            let gate = |position, collider_idx| {
                let animation_duration = model
                    .nodes
                    .iter()
                    .flat_map(|n| &n.animations)
                    .filter_map(|a| match a {
                        SbxNodeAnim::Transform {
                            id: 0, duration, ..
                        }
                        | SbxNodeAnim::VertexMorph {
                            id: 0, duration, ..
                        } => Some(*duration),
                        _ => None,
                    })
                    .fold(0., f32::max);
                GateInstance {
                    prop_id: placement_idx as u32,
                    name: placement.name.clone(),
                    model_file: file_low.clone(),
                    position,
                    animation_duration,
                    open_progress: 0.,
                    hold_timer: None,
                    open_sound: stf_def
                        .open_sound
                        .clone()
                        .unwrap_or_else(|| "bdoor49o.wav".to_string()),
                    close_sound: stf_def
                        .close_sound
                        .clone()
                        .unwrap_or_else(|| "bdoor49c.wav".to_string()),
                    collider_idx,
                    is_open_state: false,
                }
            };
            let is_support = stf_def.driveable
                || stf_def.class == ObjectClass::CtfBase
                || file_low.contains("ramp")
                || file_low.contains("brdg")
                || file_low.contains("ctfba");
            let pole = model.nodes.iter().any(|n| n.name.starts_with("H_POL"));
            let use_mesh_collision = is_support
                || stf_def.bsp_collision
                || is_gate
                || file_low.contains("hngr")
                // Not the tunnel lamp posts, whose arm is above any car.
                || file_low.contains("tnl") && !pole;
            // Poles have a handler of their own.
            if !use_mesh_collision {
                shot_body(false);
                if pole {
                    solid_poles.insert(placement_idx as u32);
                } else {
                    solid_boxes.insert(placement_idx as u32);
                }
            }

            let (boxes, camera_boxes, floor_tris, wall_tris, leaf_floor_tris, leaf_wall_tris) =
                extract_mesh_tris_and_coll_boxes(
                    &model,
                    &qualities,
                    pos,
                    rot,
                    use_mesh_collision,
                    has_moving_gate_anim,
                    false,
                );

            // 0x100b2a9d and 0x100b2ada keep a collision object when the model has a wreck.
            let script_only = stf_def.is_script_breakable(&placement.name, &model);
            if script_only
                || (stf_def.destructible || stf_def.explodes) && model.find_node("H_DEAD").is_some()
            {
                let (_, _, floors, walls, _, _) = extract_mesh_tris_and_coll_boxes(
                    &model, &qualities, pos, rot, true, false, true,
                );
                if let Some(mut wreck) =
                    make_mesh_collider(None, format!("{file_low}#wreck"), false, floors, walls)
                {
                    wreck.active = false;
                    wrecks.insert(placement_idx as u32, mesh_colliders.len());
                    mesh_colliders.push(wreck);
                }
            }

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

                if let Some(mc) = static_mc {
                    mesh_colliders.push(mc);
                }
                let mut leaf_idx = None;
                if let Some(mc) = leaf_mc {
                    leaf_idx = Some(mesh_colliders.len());
                    mesh_colliders.push(mc);
                }

                if stf_def.destructible || stf_def.explodes || script_only {
                    // 0x100b0512: only `Destructible` takes damage.
                    let max_hp = if script_only || !stf_def.destructible {
                        SCRIPT_ONLY_HP
                    } else {
                        stf_def.hit_points.unwrap_or(100.0).max(1.0)
                    };
                    breakables.push(BreakableProp {
                        prop_id: placement_idx as u32,
                        team: placement.team,
                        name: placement.name.clone(),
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
                            .death_sound
                            .clone()
                            .unwrap_or_else(|| "cardeath.wav".to_string()),
                        broken: false,
                        impact_velocity: Vec3::ZERO,
                        rammed: false,
                    });
                }
                if has_moving_gate_anim {
                    gates.push(gate(pos, leaf_idx));
                    let (_, _, _, _, floors, walls) = extract_mesh_tris_and_coll_boxes(
                        &open_pose(&model),
                        &qualities,
                        pos,
                        rot,
                        true,
                        true,
                        false,
                    );
                    if let Some(mut leaf) = make_mesh_collider(
                        Some(placement_idx as u32),
                        format!("{file_low}#open"),
                        is_support,
                        floors,
                        walls,
                    ) {
                        leaf.active = false;
                        open_leaves.insert(placement_idx as u32, mesh_colliders.len());
                        mesh_colliders.push(leaf);
                    }
                }
                continue;
            }

            if (stf_def.destructible || stf_def.explodes) && !boxes.is_empty() {
                let (min_p, max_p) = local_box_bounds(&boxes);
                let local_center = (min_p + max_p) * 0.5;
                let half_extents = ((max_p - min_p) * 0.5).max(Vec3::splat(1.0));
                let world_center = pos + rot * local_center;
                let bounding_radius_xz =
                    (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 1.0;
                let max_hp = if stf_def.destructible {
                    stf_def.hit_points.unwrap_or(100.0).max(1.0)
                } else {
                    SCRIPT_ONLY_HP
                };
                breakables.push(BreakableProp {
                    prop_id: placement_idx as u32,
                    team: placement.team,
                    name: placement.name.clone(),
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
                        .death_sound
                        .clone()
                        .unwrap_or_else(|| "cardeath.wav".to_string()),
                    broken: false,
                    impact_velocity: Vec3::ZERO,
                    rammed: false,
                });
            }

            if has_moving_gate_anim {
                gates.push(gate(pos, None));
            }

            let destination = if stf_def.destructible || stf_def.explodes {
                breakable_boxes.entry(placement_idx as u32).or_default()
            } else {
                box_props.extend(std::iter::repeat_n(placement_idx as u32, boxes.len()));
                &mut box_colliders
            };
            for (local_center, half_extents, turn) in boxes {
                let world_center = pos + rot * local_center;
                let rot = (rot * turn).normalize();
                let bounding_radius_xz =
                    (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 0.5;
                destination.push(SolidBoxCollider {
                    center: world_center,
                    half_extents,
                    rotation: rot,
                    inv_rotation: rot.inverse(),
                    bounding_radius_xz,
                });
            }
            if !use_mesh_collision && !(stf_def.destructible || stf_def.explodes) {
                for (local_center, half_extents) in camera_boxes {
                    let world_center = pos + rot * local_center;
                    let bounding_radius_xz =
                        (half_extents.x.powi(2) + half_extents.z.powi(2)).sqrt() + 0.5;
                    camera_occluder_boxes.push(SolidBoxCollider {
                        center: world_center,
                        half_extents,
                        rotation: rot,
                        inv_rotation: rot.inverse(),
                        bounding_radius_xz,
                    });
                }
            }
        }

        let user_spawn = msa.user.as_ref().map(|u| SpawnPoint {
            position: Vec3::from_array(u.position),
            rotation: placement_rotation(u),
            team: u.team,
        });

        // a01.slc thread 3785 uses the first point of each path, then
        // a separate isWithin(USER, racebanner, 10) before each inc.
        let race_finish = msa
            .objects
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case("racebanner"))
            .map(|p| Vec3::from_array(p.position));
        let mut numbered_cps: Vec<(u32, Vec3)> = Vec::new();
        for path in &msa.paths {
            let low = path.name.trim().to_ascii_lowercase();
            let Some(rest) = low.strip_prefix("checkpoint") else {
                continue;
            };
            let Ok(num) = rest.trim().parse::<u32>() else {
                continue;
            };
            let anchor = path.segments.first().map(|seg| match seg {
                i82_formats::ascii::RoadSegment::Straight([a, _])
                | i82_formats::ascii::RoadSegment::Curved([a, _, _, _])
                    if race_finish.is_some() =>
                {
                    *a
                }
                i82_formats::ascii::RoadSegment::Straight([a, b]) => (*a + *b) * 0.5,
                i82_formats::ascii::RoadSegment::Curved([a, _, _, d]) => (*a + *d) * 0.5,
            });
            if let Some(pos) = anchor {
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

        let collider_grid = ColliderSpatialGrid::build(&mesh_colliders, &box_colliders, &gates);
        Self {
            prop_audio,
            probe_excluded,
            bsp_breakaways,
            shot_bodies,
            solid_boxes,
            solid_poles,
            box_props,
            entity_audio,
            texture_materials,
            road_cells: road_squares(&road_tiles),
            road_edges: msa.roads.iter().map(road_edges).collect(),
            road_tiles,
            collider_grid,
            level_name: level_str,
            description: msa.world.mission_description.clone(),
            terrain,
            surfaces,
            water_level: msa.water.level,
            gravity: configured_gravity(vfs),
            arena_gravity: configured_gravity(vfs),
            arena_weather: msa.world.weather,
            particle_detail: 1.0,
            weather: msa.world.weather,
            music_track: msa.music_track,
            env_sounds: msa.env_sounds.clone(),
            radar_map,
            nav_mesh,
            box_colliders,
            camera_occluder_boxes,
            tower_effects,
            prop_contacts: BTreeMap::new(),
            prop_origins: breakables
                .iter()
                .map(|p| {
                    (
                        p.prop_id,
                        Vec3::from_array(msa.objects[p.prop_id as usize].position),
                    )
                })
                .collect(),
            breakable_boxes,
            bunker_colliders,
            wrecks,
            open_leaves,
            mesh_colliders,
            prop_hurts: HashMap::new(),
            breakables,
            gates,
            static_gates,
            gate_revision: 0,
            wall_sweeps: BTreeMap::new(),
            switches,
            ped_pad_sphere: pedestrian_pad_sphere(vfs, !regen_pads.is_empty()),
            regen_pads,
            trout_zones,
            spawn_points,
            race_checkpoints,
            race_finish,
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

    // 0x100e4f30 sets tile flag 0x800 if any vertex is under water.
    // 0x100cb4c1 then checks the uncompressed tire base against the plane.
    pub(crate) fn wheel_in_water(&self, base: Vec3) -> bool {
        if base.y >= self.water_level {
            return false;
        }
        let bounds = self.terrain.bounds;
        let tx = road_tile(base.x - bounds.x0 as f32) as usize;
        let tz = road_tile(base.z - bounds.z0 as f32) as usize;
        self.terrain.tile_at(tx, tz).is_some_and(|tile| {
            tile.heights
                .iter()
                .any(|&h| f32::from(h) * i82_formats::mrm::HEIGHT_SCALE < self.water_level)
        })
    }

    #[inline]
    fn mesh_indices_aabb(
        &self,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> ColliderIdxIter<'_> {
        let len = self.mesh_colliders.len();
        if !self.collider_grid.meshes_valid(len) {
            return ColliderIdxIter::All(0..len);
        }
        let x0 = collider_cell(min_x);
        let x1 = collider_cell(max_x);
        let z0 = collider_cell(min_z);
        let z1 = collider_cell(max_z);
        if x0 == x1 && z0 == z1 {
            let cell = self
                .collider_grid
                .mesh_cells
                .get(&(x0, z0))
                .map_or(&[][..], Vec::as_slice);
            return ColliderIdxIter::Single {
                cell,
                extra: &self.collider_grid.gate_meshes,
                pos: 0,
            };
        }
        let mut idxs = Vec::with_capacity(16);
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                if let Some(cell) = self.collider_grid.mesh_cells.get(&(cx, cz)) {
                    idxs.extend_from_slice(cell);
                }
            }
        }
        idxs.extend_from_slice(&self.collider_grid.gate_meshes);
        idxs.sort_unstable();
        idxs.dedup();
        ColliderIdxIter::Multi(idxs.into_iter())
    }

    #[inline]
    fn box_indices_aabb(
        &self,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> ColliderIdxIter<'_> {
        let len = self.box_colliders.len();
        if !self.collider_grid.boxes_valid(len) {
            return ColliderIdxIter::All(0..len);
        }
        let x0 = collider_cell(min_x);
        let x1 = collider_cell(max_x);
        let z0 = collider_cell(min_z);
        let z1 = collider_cell(max_z);
        if x0 == x1 && z0 == z1 {
            let cell = self
                .collider_grid
                .box_cells
                .get(&(x0, z0))
                .map_or(&[][..], Vec::as_slice);
            return ColliderIdxIter::Single {
                cell,
                extra: &[],
                pos: 0,
            };
        }
        let mut idxs = Vec::with_capacity(16);
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                if let Some(cell) = self.collider_grid.box_cells.get(&(cx, cz)) {
                    idxs.extend_from_slice(cell);
                }
            }
        }
        idxs.sort_unstable();
        idxs.dedup();
        ColliderIdxIter::Multi(idxs.into_iter())
    }

    #[inline]
    fn meshes_at_point(&self, x: f32, z: f32) -> impl Iterator<Item = &MeshCollider> {
        self.mesh_indices_aabb(x, x, z, z)
            .map(|i| &self.mesh_colliders[i])
    }

    #[inline]
    fn meshes_in_aabb(
        &self,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> impl Iterator<Item = &MeshCollider> {
        self.mesh_indices_aabb(min_x, max_x, min_z, max_z)
            .map(|i| &self.mesh_colliders[i])
    }

    #[inline]
    fn boxes_in_aabb(
        &self,
        min_x: f32,
        max_x: f32,
        min_z: f32,
        max_z: f32,
    ) -> impl Iterator<Item = &SolidBoxCollider> {
        self.box_indices_aabb(min_x, max_x, min_z, max_z)
            .map(|i| &self.box_colliders[i])
    }

    pub fn sample_ground(&self, pos: Vec3) -> GroundContact {
        // 0x100e1697: support segment starts 1.50 m above the actual probe.
        self.sample_ground_below(pos, pos.y + 1.50)
    }

    // Only a box cap crossed by the suspension ray can support a tire.
    // Use the same limits when rechecking a deck after destruction.
    pub(crate) fn wheel_contact(&self, top: Vec3, full_droop_probe: Vec3) -> GroundContact {
        self.wheel_contact_with_surface(top, full_droop_probe).0
    }

    // Keep the fallback floor for physics, but distinguish it from a
    // terrain material returned by the same query for wheel audio.
    pub(crate) fn wheel_contact_with_surface(
        &self,
        top: Vec3,
        full_droop_probe: Vec3,
    ) -> (GroundContact, Option<u8>) {
        let (mut contact, surface) = self.ground_in(
            full_droop_probe,
            full_droop_probe.y + 1.50,
            self.meshes_at_point(full_droop_probe.x, full_droop_probe.z),
        );
        if top.y > full_droop_probe.y
            && let Some(hit) = self.box_cap_hit(top, full_droop_probe)
        {
            let height = full_droop_probe.y + hit.push_out.length() / hit.normal.y.max(0.01);
            if hit.normal.y > 0.6 && height > contact.height {
                contact.height = height;
                contact.normal = hit.normal;
                contact.on_driveable_prop = true;
                contact.damage_per_sec = 0.0;
            }
        }
        (contact, surface)
    }

    pub(crate) fn sample_driveable_seam(&self, pos: Vec3, max_step_up: f32) -> Option<(f32, Vec3)> {
        const SEAM_PAD: f32 = 0.04;
        let mut best_y = f32::NEG_INFINITY;
        let mut best_n = Vec3::Y;
        for mc in self.meshes_at_point(pos.x, pos.z) {
            if !mc.active
                || !mc.is_support
                || mc.floor_tris.is_empty()
                || pos.x < mc.min_x - SEAM_PAD
                || pos.x > mc.max_x + SEAM_PAD
                || pos.z < mc.min_z - SEAM_PAD
                || pos.z > mc.max_z + SEAM_PAD
                || max_step_up < mc.min_y
            {
                continue;
            }
            for tri in &mc.floor_tris {
                if pos.x < tri.min_x - SEAM_PAD
                    || pos.x > tri.max_x + SEAM_PAD
                    || pos.z < tri.min_z - SEAM_PAD
                    || pos.z > tri.max_z + SEAM_PAD
                    || tri.max_y < best_y
                {
                    continue;
                }
                if let Some(h) = tri_height_at_xz_padded(tri, pos.x, pos.z)
                    && h <= max_step_up
                    && h > best_y
                {
                    best_y = h;
                    best_n = tri.normal;
                }
            }
        }
        best_y.is_finite().then_some((best_y, best_n))
    }

    pub(crate) fn sample_ground_below(&self, pos: Vec3, max_step_up: f32) -> GroundContact {
        self.ground_in(pos, max_step_up, self.meshes_at_point(pos.x, pos.z))
            .0
    }

    fn ground_in<'a>(
        &self,
        pos: Vec3,
        max_step_up: f32,
        meshes: impl Iterator<Item = &'a MeshCollider>,
    ) -> (GroundContact, Option<u8>) {
        let terrain = self.terrain.sample(pos.x, pos.z);
        let mut contact = if let Some(s) = terrain {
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
                        damage: def.map_or(0.0, |d| d.damage as f32),
                        audio_index: s.surface_index,
                        plant: 0,
                        throws: WheelThrows::Nothing,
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
                throws: material.throws,
            }
        } else {
            GroundContact::default()
        };

        let mut best_prop_y = contact.height;
        let mut best_prop_normal = Vec3::Y;

        for mc in meshes {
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
            // Decks and ramps are hard ground.
            contact.throws = WheelThrows::TireSmoke;
        }

        (contact, terrain.map(|_| contact.surface_index))
    }

    /// Where a plant could stand at this spot, and which `ns_dbsNN` model its ground names.
    /// None on roads, hard ground, steep banks, in water, under roofs and near walls.
    pub fn plant_spot(&self, at: Vec2) -> Option<(Vec3, u8)> {
        let s = self.terrain.sample(at.x, at.y)?;
        let plant = self
            .texture_materials
            .get(s.surface_index as usize)
            .map(|m| m.plant)
            // Model 1 belongs to asphalt, metal and marble.
            .filter(|plant| *plant > 1)?;
        let spot = Vec3::new(at.x, s.height, at.y);
        let near_road = [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
            .iter()
            .any(|d| {
                let p = at + *d * 3.;
                let tris = self.road_tiles.get(&(road_tile(p.x), road_tile(p.y)));
                tris.is_some_and(|tris| tris.iter().any(|tri| tri.contains(p)))
            });
        let up = spot + Vec3::Y;
        let walled = [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z]
            .iter()
            .any(|d| self.exit_ray_blocked(up, up + *d * 2.5));
        let free = !near_road
            && !walled
            && Vec3::from_array(s.normal).normalize_or(Vec3::Y).y > 0.9
            && (self.water_level <= 0.01 || spot.y > self.water_level + 0.3)
            && !self.exit_ray_blocked(spot + Vec3::Y * 60., spot + Vec3::Y * 0.5)
            && !self.sample_ground(spot).on_driveable_prop
            && self
                .spawn_points
                .iter()
                .all(|p| p.position.distance_squared(spot) > 64.);
        free.then_some((spot, plant))
    }

    /// The bases only stand in Capture the Trout. The original deletes them from the loaded
    /// world in every other mode, and those of teams that do not play (0x100d6258).
    pub fn set_trout_bases(&mut self, playing: bool) {
        for mesh in &mut self.mesh_colliders {
            if let Some((_, rest)) = mesh.name.split_once("ctfba") {
                let spare = rest.starts_with(['3', '4']);
                mesh.set_active(playing && !spare);
            }
        }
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
        for col in self.solid_boxes() {
            let delta = feet - col.center;
            if delta.xz().length_squared() > col.bounding_radius_xz.powi(2) {
                continue;
            }
            let origin = col.inv_rotation * delta;
            let dir = col.inv_rotation * Vec3::Y;
            if let Some((lo, hi)) = box_interval(origin, dir, col.half_extents) {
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
        let lo_x = from.x.min(to.x);
        let hi_x = from.x.max(to.x);
        let lo_z = from.z.min(to.z);
        let hi_z = from.z.max(to.z);
        let boxes = self
            .boxes_in_aabb(lo_x, hi_x, lo_z, hi_z)
            .chain(self.breakable_boxes.values().flatten())
            .chain(self.bunker_colliders.values());
        for col in boxes {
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

    // Project each face vertically onto the pitched roof before clipping.
    // An oblique strip can cross the roof without covering any corner.
    // For a recovery, classify faces using the *old* body center. The
    // inverted car's origin can already be above the beam.
    pub(crate) fn roof_limits(
        &self,
        origin: Vec3,
        rotation: Quat,
        lo: Vec3,
        hi: Vec3,
        recovery_center: Option<f32>,
    ) -> (f32, f32) {
        let inverse = rotation.conjugate();
        let vertical = inverse * Vec3::Y;
        let radius = lo.abs().max(hi.abs()).length();
        let top = origin.y
            + hi.y * vertical.y
            + (lo.x * vertical.x).max(hi.x * vertical.x)
            + (lo.z * vertical.z).max(hi.z * vertical.z);
        let middle = recovery_center.unwrap_or(origin.y + vertical.dot((lo + hi) * 0.5));
        let mut drop = 0_f32;
        let mut floor = f32::NEG_INFINITY;
        let mut face = Vec::new();
        let mut clipped = Vec::new();
        let mut check = |points: &[Vec3], upper_cap: bool| {
            face.clear();
            face.extend(points.iter().map(|&p| {
                let local = inverse * (p - origin);
                // XZ locate the projected point in roof coordinates. Y
                // carries the vertical correction through interpolation.
                let depth = (hi.y - local.y) / vertical.y;
                (local + vertical * depth).with_y(depth)
            }));
            for (axis, bound, sign) in
                [(0, lo.x, 1.), (0, hi.x, -1.), (2, lo.z, 1.), (2, hi.z, -1.)]
            {
                let Some(mut prev) = face.last().copied() else {
                    return;
                };
                clipped.clear();
                for &point in &face {
                    let inside = (point[axis] - bound) * sign >= 0.;
                    if inside != ((prev[axis] - bound) * sign >= 0.) {
                        let t = (bound - prev[axis]) / (point[axis] - prev[axis]);
                        clipped.push(prev.lerp(point, t));
                    }
                    if inside {
                        clipped.push(point);
                    }
                    prev = point;
                }
                std::mem::swap(&mut face, &mut clipped);
            }
            for p in &face {
                let height = origin.y + vertical.dot(p.with_y(hi.y)) - p.y;
                if height > middle {
                    if !upper_cap {
                        drop = drop.max(p.y);
                    }
                } else if recovery_center.is_some() {
                    floor = floor.max(height);
                }
            }
        };
        for mesh in &self.mesh_colliders {
            if mesh.active
                && (recovery_center.is_some() || mesh.max_y > middle)
                && mesh.min_y < top
                && mesh.min_x <= origin.x + radius
                && mesh.max_x >= origin.x - radius
                && mesh.min_z <= origin.z + radius
                && mesh.max_z >= origin.z - radius
            {
                for t in &mesh.floor_tris {
                    if t.faces_up
                        && (mesh.is_support || t.max_y <= origin.y + 0.08)
                        && recovery_center.is_none()
                    {
                        continue;
                    }
                    if t.min_y < top
                        && (recovery_center.is_some() || t.max_y > middle)
                        && t.min_x <= origin.x + radius
                        && t.max_x >= origin.x - radius
                        && t.min_z <= origin.z + radius
                        && t.max_z >= origin.z - radius
                    {
                        check(&[t.a, t.b, t.c], false);
                    }
                }
            }
        }
        for b in self.solid_boxes() {
            if (origin - b.center).xz().length_squared() > (radius + b.bounding_radius_xz).powi(2) {
                continue;
            }
            let h = b.half_extents;
            let cap = |y| {
                [(-h.x, -h.z), (-h.x, h.z), (h.x, h.z), (h.x, -h.z)]
                    .map(|(x, z)| b.center + b.rotation * Vec3::new(x, y, z))
            };
            check(&cap(-h.y), false);
            if recovery_center.is_some() {
                check(&cap(h.y), true);
            }
        }
        (drop, floor)
    }

    // Door clearance uses a finite, two-sided segment, including the
    // part beyond H_PED. A raised ray can pass over a low obstacle.
    /// [`Self::exit_ray_blocked`] for a short ray, looking only at the colliders around it.
    pub(crate) fn near_ray_blocked(&self, from: Vec3, to: Vec3) -> bool {
        let (lo, hi) = (from.min(to), from.max(to));
        let delta = to - from;
        let solid = |b: &SolidBoxCollider| {
            box_interval(
                b.inv_rotation * (from - b.center),
                b.inv_rotation * delta,
                b.half_extents,
            )
            .is_some_and(|(a, z)| a <= 1. && z >= 0.)
        };
        self.boxes_in_aabb(lo.x, hi.x, lo.z, hi.z).any(solid)
            || self
                .meshes_in_aabb(lo.x, hi.x, lo.z, hi.z)
                .filter(|m| m.active && hi.y >= m.min_y && lo.y <= m.max_y)
                .flat_map(|m| m.wall_tris.iter().chain(&m.floor_tris))
                .filter(|t| {
                    hi.x >= t.min_x
                        && lo.x <= t.max_x
                        && hi.z >= t.min_z
                        && lo.z <= t.max_z
                        && hi.y >= t.min_y
                        && lo.y <= t.max_y
                })
                .any(|tri| {
                    let denom = delta.dot(tri.normal);
                    let t = (tri.a - from).dot(tri.normal) / denom;
                    denom.abs() > 1e-6 && (0. ..=1.).contains(&t) && {
                        let p = from + delta * t;
                        let on = closest_point_on_triangle(p, tri.a, tri.b, tri.c);
                        p.distance_squared(on) < 1e-6
                    }
                })
    }

    pub(crate) fn exit_ray_blocked(&self, from: Vec3, to: Vec3) -> bool {
        self.solid_ray_fraction(from, to).is_some()
    }

    // 0x100ea910 mode 2. A finite segment can cross a thin wall,
    // hit the underside of a bridge or canopy, or start inside a solid.
    pub fn solid_ray_fraction(&self, from: Vec3, to: Vec3) -> Option<f32> {
        self.solid_ray_except(from, to, None, false).map(|h| h.0)
    }

    // Camera anti-clip raycast: checks all solid physics colliders plus overhead
    // architectural canopies, porch awnings, and thin roof eaves excluded from car boxes.
    pub fn camera_ray_fraction(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let mut first = self
            .solid_ray_except(from, to, None, false)
            .map_or(f32::INFINITY, |h| h.0);
        let delta = to - from;
        for b in &self.camera_occluder_boxes {
            if let Some((lo, hi)) = box_interval(
                b.inv_rotation * (from - b.center),
                b.inv_rotation * delta,
                b.half_extents,
            ) && lo <= 1.
                && hi >= 0.
                && lo.max(0.) < first
            {
                first = lo.max(0.);
            }
        }
        first.is_finite().then_some(first)
    }

    // Mode 3 adds projected walls for steep terrain, without treating
    // ordinary ground under the chassis as a forward obstruction.
    pub(crate) fn probe_fraction(&self, from: Vec3, to: Vec3) -> Option<f32> {
        use i82_formats::mrm::{GRID_TILES, TILE_SIZE};
        let mut first = self
            .solid_ray_except(from, to, None, true)
            .map_or(f32::INFINITY, |h| h.0);
        let a = from.xz();
        let b = to.xz();
        let origin = Vec2::new(self.terrain.bounds.x0 as f32, self.terrain.bounds.z0 as f32);
        let low = ((a.min(b) - origin) / TILE_SIZE)
            .floor()
            .as_ivec2()
            .max(glam::IVec2::ZERO);
        let high = ((a.max(b) - origin) / TILE_SIZE)
            .floor()
            .as_ivec2()
            .min(glam::IVec2::splat(GRID_TILES as i32 - 1));
        for z in low.y..=high.y {
            for x in low.x..=high.x {
                let Some(tile) = self.terrain.tile_at(x as usize, z as usize) else {
                    continue;
                };
                for q in 0..4 {
                    let base =
                        origin + Vec2::new((x * 2 + q % 2) as f32, (z * 2 + q / 2) as f32) * 16.;
                    if a.max(b).cmplt(base).any() || a.min(b).cmpgt(base + Vec2::splat(16.)).any() {
                        continue;
                    }
                    let flags = self.steep_flags(tile, q, base);
                    probe_edges(a - base, b - base, flags, &mut first);
                }
            }
        }
        first.is_finite().then_some(first)
    }

    // 0x100e5140 samples the two normal Ys in each quadrant.
    // The split changes the sample pair.
    fn steep_flags(&self, tile: &i82_formats::mrm::MrmTile, quadrant: i32, base: Vec2) -> u8 {
        let split = tile.diagonal_mask & (1 << quadrant) != 0;
        let steep = |x, z| {
            self.terrain
                .sample(base.x + x, base.y + z)
                .is_some_and(|s| s.normal[1] <= 0.74)
        };
        let first = steep(if split { 12. } else { 4. }, 4.);
        let second = steep(if split { 4. } else { 12. }, 12.);
        u8::from(first) * 0x40 | u8::from(second) * 0x20
    }

    pub(crate) fn steep_square(&self, (x, z): (i32, i32)) -> bool {
        let base = Vec2::new(x as f32, z as f32) * 16.;
        let origin = Vec2::new(self.terrain.bounds.x0 as f32, self.terrain.bounds.z0 as f32);
        let local = ((base - origin) / 16.).round().as_ivec2();
        let [Ok(tx), Ok(tz)] = [local.x >> 1, local.y >> 1].map(usize::try_from) else {
            return false;
        };
        let quadrant = (local.y & 1) * 2 + (local.x & 1);
        self.terrain
            .tile_at(tx, tz)
            .is_some_and(|tile| self.steep_flags(tile, quadrant, base) != 0)
    }

    fn solid_ray_except(
        &self,
        from: Vec3,
        to: Vec3,
        owner: Option<u32>,
        probe: bool,
    ) -> Option<(f32, Option<u32>, Vec3)> {
        let excluded = |id: Option<u32>| {
            probe && id.is_some_and(|i| self.probe_excluded.get(i as usize) == Some(&true))
        };
        let shot = owner.is_some();
        let delta = to - from;
        let mut first = f32::INFINITY;
        let mut prop = None;
        let mut normal = Vec3::ZERO;
        if let Some((t, id, face)) = self.shot_body_hit(from, to, false).filter(|_| shot) {
            (first, prop, normal) = (t, Some(id), face);
        }
        for (b, id) in self
            .box_colliders
            .iter()
            .enumerate()
            .map(|(i, b)| (b, self.box_props.get(i).copied()))
            .chain(
                self.breakable_boxes
                    .iter()
                    .flat_map(|(&id, boxes)| boxes.iter().map(move |b| (b, Some(id)))),
            )
            .chain(
                self.bunker_colliders
                    .iter()
                    .filter_map(|(&id, b)| (Some(id) != owner).then_some((b, None))),
            )
        {
            if excluded(id) || shot && id.is_some_and(|i| self.shot_bodies.contains_key(&i)) {
                continue;
            }
            if let Some((lo, hi)) = box_interval(
                b.inv_rotation * (from - b.center),
                b.inv_rotation * delta,
                b.half_extents,
            ) && lo <= 1.
                && hi >= 0.
                && lo.max(0.) < first
            {
                first = lo.max(0.);
                prop = id;
                let local = b.inv_rotation * (from + delta * first - b.center);
                normal = b.rotation * box_normal(local, b.half_extents);
            }
        }
        let lo = from.min(to);
        let hi = from.max(to);
        for mesh in &self.mesh_colliders {
            if !mesh.active
                || excluded(mesh.prop_id)
                || hi.x < mesh.min_x
                || lo.x > mesh.max_x
                || hi.y < mesh.min_y
                || lo.y > mesh.max_y
                || hi.z < mesh.min_z
                || lo.z > mesh.max_z
            {
                continue;
            }
            for tri in mesh.wall_tris.iter().chain(&mesh.floor_tris) {
                let denom = delta.dot(tri.normal);
                if denom.abs() < 1e-6 {
                    continue;
                }
                let t = (tri.a - from).dot(tri.normal) / denom;
                if t >= first || !(0. ..=1.).contains(&t) || shot && shots::hits_back(delta, tri) {
                    continue;
                }
                let point = from + delta * t;
                if point.distance_squared(closest_point_on_triangle(point, tri.a, tri.b, tri.c))
                    < 1e-6
                {
                    first = t;
                    prop = mesh.prop_id;
                    normal = if denom > 0. { -tri.normal } else { tri.normal };
                }
            }
        }
        first.is_finite().then_some((first, prop, normal))
    }

    #[cfg(test)]
    pub(crate) fn weapon_ray_fraction(&self, from: Vec3, to: Vec3, owner: u32) -> Option<f32> {
        self.weapon_contact(from, to, owner).map(|h| h.0)
    }

    pub(crate) fn weapon_contact(
        &self,
        from: Vec3,
        to: Vec3,
        owner: u32,
    ) -> Option<(f32, Option<u32>)> {
        self.weapon_contact_face(from, to, owner)
            .map(|(t, id, _)| (t, id))
    }

    // Preserve the winning face for the stall sensor. A terrain hit has
    // no explicit face, so only that sensor needs to sample its normal.
    pub(crate) fn weapon_contact_face(
        &self,
        from: Vec3,
        to: Vec3,
        owner: u32,
    ) -> Option<(f32, Option<u32>, Option<Vec3>)> {
        let mut first = self
            .solid_ray_except(from, to, Some(owner), false)
            .map(|(t, id, normal)| (t, id, Some(normal)));
        let delta = to - from;
        if let Some((t, id, normal)) = self.breakaway_contact(from, to)
            && first.is_none_or(|h| t < h.0)
        {
            first = Some((t, Some(id), Some(normal)));
        }
        // Retail MRM tiles have two 16 m cells per axis. Between cell edges
        // and diagonals, the height difference along the ray is linear.
        // Checking all four edge families catches grazing a narrow ridge.
        let below = |t| {
            let p: Vec3 = from + delta * t;
            p.y <= self.terrain.sample_height(p.x, p.z).unwrap_or_default()
        };
        if below(0.) {
            return Some((0., None, None));
        }
        let mut hi = first.map_or(1., |h| h.0);
        let mut terrain_hit = below(hi);
        let x = from.x - self.terrain.bounds.x0 as f32;
        let z = from.z - self.terrain.bounds.z0 as f32;
        for (start, span) in [
            (x, delta.x),
            (z, delta.z),
            (x + z, delta.x + delta.z),
            (x - z, delta.x - delta.z),
        ] {
            if span == 0. {
                continue;
            }
            let start = span.signum() * start;
            let step = i82_formats::mrm::TILE_SIZE / 2.;
            let edge = (start / step).floor() * step;
            // Keep malformed, unbounded network velocities out of the loop.
            let crossings = ((start + span.abs() * hi - edge) / step).clamp(0., 128.) as u32;
            for i in 1..=crossings {
                let t = (edge + i as f32 * step - start) / span.abs();
                if t < hi && below(t) {
                    hi = t;
                    terrain_hit = true;
                    break;
                }
            }
        }
        if !terrain_hit {
            return first;
        }
        let mut lo = 0.;
        for _ in 0..22 {
            let mid = 0.5 * (lo + hi);
            if below(mid) {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        Some((hi, None, None))
    }

    /// Descending body-contact sweep against solid box caps AND up-facing roof triangles
    /// of non-driveable solid buildings (`!mc.is_support && tri.faces_up`). Keeps cars
    /// resting on solid roofs without granting wheel grip (retail 0x100e17f5).
    /// `tyres` and `belly` are (from, to) sweeps: tyres stand on box caps, but only the
    /// hull underside meets a building's slab.
    pub(crate) fn roof_landing_hit(
        &self,
        tyres: (Vec3, Vec3),
        belly: (Vec3, Vec3),
    ) -> Option<CollisionHit> {
        let mut best = self.box_cap_hit(tyres.0, tyres.1);
        let (from, to) = belly;
        if to.y >= from.y {
            return best;
        }
        let lo = from.min(to);
        let hi = from.max(to);
        let mut earliest = best.map_or(1.0, |hit| {
            let denom = (to - from).dot(hit.normal);
            if denom.abs() > 1e-6 {
                (1.0 + hit.push_out.dot(hit.normal) / denom).clamp(0.0, 1.0)
            } else {
                1.0
            }
        });
        for mc in self.meshes_in_aabb(lo.x, hi.x, lo.z, hi.z) {
            if !mc.active
                || mc.is_support
                || mc.floor_tris.is_empty()
                || lo.x > mc.max_x
                || hi.x < mc.min_x
                || lo.z > mc.max_z
                || hi.z < mc.min_z
                || lo.y > mc.max_y + 0.05
                || hi.y < mc.min_y - 0.05
            {
                continue;
            }
            for tri in &mc.floor_tris {
                if !tri.faces_up {
                    continue;
                }
                let before = (from - tri.a).dot(tri.normal);
                let after = (to - tri.a).dot(tri.normal);
                if before < -0.05 || after > 0.0 {
                    continue;
                }
                let denom = before - after;
                if denom <= 1e-6 {
                    continue;
                }
                let t = (before / denom).clamp(0.0, 1.0);
                let point = from.lerp(to, t);
                if t < earliest && tri_height_at_xz(tri, point.x, point.z).is_some() {
                    earliest = t;
                    best = Some(CollisionHit {
                        normal: tri.normal,
                        push_out: tri.normal * (-after),
                    });
                }
            }
        }
        best
    }

    // A roof approaching a polygon from below must meet its underside.
    pub(crate) fn ceiling_hit(&self, from: Vec3, to: Vec3) -> Option<CollisionHit> {
        self.ceiling_hit_filtered(from, to, false)
    }

    pub(crate) fn ceiling_hit_filtered(
        &self,
        from: Vec3,
        to: Vec3,
        skip_support_up_faces: bool,
    ) -> Option<CollisionHit> {
        if to.y <= from.y {
            return None;
        }
        let lo = from.min(to);
        let hi = from.max(to);
        let mut first = self.box_cap_hit(from, to);
        let mut earliest = first.map_or(1.0, |hit| {
            1.0 + hit.push_out.dot(hit.normal) / (to - from).dot(hit.normal)
        });
        for mc in self.meshes_in_aabb(lo.x, hi.x, lo.z, hi.z) {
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
                if skip_support_up_faces && tri.faces_up && mc.is_support {
                    continue;
                }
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
        self.wall_hit(pos, radius, half_height, WALKER_CLEARANCE)
            .map(|(hit, _)| hit)
    }

    // Keep the winning placement with the normal. Looking it up from
    // the displaced car position could hit a different adjacent panel.
    pub(crate) fn wall_hit(
        &self,
        pos: Vec3,
        radius: f32,
        half_height: f32,
        clearance: Clearance,
    ) -> Option<(CollisionHit, Option<u32>)> {
        let boxes = self
            .boxes_in_aabb(
                pos.x - radius,
                pos.x + radius,
                pos.z - radius,
                pos.z + radius,
            )
            .map(|b| (b, None))
            .chain(
                self.breakable_boxes
                    .iter()
                    .flat_map(|(&id, boxes)| boxes.iter().map(move |b| (b, Some(id)))),
            )
            .chain(self.bunker_colliders.values().map(|b| (b, None)));
        Self::horizontal_in(
            pos,
            radius,
            half_height,
            clearance,
            self.meshes_in_aabb(
                pos.x - radius,
                pos.x + radius,
                pos.z - radius,
                pos.z + radius,
            ),
            boxes,
        )
    }

    // The swept leaves already have time-dependent support planes.
    // Testing their end pose here would double-count them at substeps.
    pub(crate) fn static_wall_hit(
        &self,
        pos: Vec3,
        radius: f32,
        half_height: f32,
    ) -> Option<CollisionHit> {
        let boxes = self
            .boxes_in_aabb(
                pos.x - radius,
                pos.x + radius,
                pos.z - radius,
                pos.z + radius,
            )
            .chain(self.breakable_boxes.values().flatten())
            .chain(self.bunker_colliders.values())
            .map(|b| (b, None));
        let fixed_meshes = self
            .mesh_indices_aabb(
                pos.x - radius,
                pos.x + radius,
                pos.z - radius,
                pos.z + radius,
            )
            .filter_map(|i| {
                let mesh = &self.mesh_colliders[i];
                let moving = self.wall_sweeps.get(&i).is_some_and(|s| {
                    s.activation == mesh.activation && s.prop == mesh.prop_id && !s.edges.is_empty()
                });
                (!moving).then_some(mesh)
            });
        Self::horizontal_in(
            pos,
            radius,
            half_height,
            WALKER_CLEARANCE,
            fixed_meshes,
            boxes,
        )
        .map(|(hit, _)| hit)
    }

    fn fixed_meshes(&self) -> impl Iterator<Item = &MeshCollider> {
        self.mesh_colliders
            .iter()
            .enumerate()
            .filter_map(|(i, mesh)| {
                let moving = self.wall_sweeps.get(&i).is_some_and(|s| {
                    s.activation == mesh.activation && s.prop == mesh.prop_id && !s.edges.is_empty()
                });
                (!moving).then_some(mesh)
            })
    }

    // Conservative certificate for sliding along a fixed face with too
    // little clearance for the ordinary padded chord samples. Require a
    // separating plane over the whole chord for each nearby triangle.
    pub(crate) fn clear_wall_slide(
        &self,
        from: Vec3,
        to: Vec3,
        radius: f32,
        half_height: f32,
    ) -> bool {
        let lo = from.min(to) - Vec3::splat(radius);
        let hi = from.max(to) + Vec3::splat(radius);
        if self.solid_boxes().any(|b| {
            b.center.x + b.bounding_radius_xz >= lo.x
                && b.center.x - b.bounding_radius_xz <= hi.x
                && b.center.z + b.bounding_radius_xz >= lo.z
                && b.center.z - b.bounding_radius_xz <= hi.z
        }) {
            return false;
        }
        let travel = (to.as_dvec3() - from.as_dvec3()).with_y(0.);
        self.fixed_meshes().filter(|m| m.active).all(|m| {
            m.wall_tris.iter().all(|tri| {
                tri.max_y <= from.y + 0.35
                    || from.y + 2. * half_height < tri.min_y
                    || tri.max_x < lo.x
                    || tri.min_x > hi.x
                    || tri.max_z < lo.z
                    || tri.min_z > hi.z
                    || {
                        // A closest pair involves an edge normal or two
                        // vertices. Test each axis against the entire
                        // triangle and both stored ends of the chord.
                        let points = [tri.a, tri.b, tri.c]
                            .map(|p| (p.as_dvec3() - from.as_dvec3()).with_y(0.));
                        let separates = |axis: glam::DVec3| {
                            let n = axis.normalize_or_zero();
                            let d = travel.dot(n);
                            points
                                .iter()
                                .all(|p| p.dot(n) >= d.max(0.) + f64::from(radius))
                                || points
                                    .iter()
                                    .all(|p| p.dot(n) <= d.min(0.) - f64::from(radius))
                        };
                        separates(glam::DVec3::Y.cross(travel))
                            || (0..3).any(|i| {
                                let p = points[i];
                                separates(glam::DVec3::Y.cross(points[(i + 1) % 3] - p))
                                    || separates(p)
                                    || separates(p - travel)
                            })
                    }
            })
        })
    }

    // A detour probes thousands of nearby cells. Cull once per search,
    // keeping references only for this tick so broken spans and moving
    // gates cannot leave stale entries in a spatial cache.
    pub(crate) fn walk_probe(
        &self,
        origin: Vec3,
        reach: f32,
        radius: f32,
        half_height: f32,
        step_height: f32,
    ) -> impl Fn(Vec3) -> Option<GroundContact> + '_ {
        let reach = reach + radius;
        let meshes: Vec<_> = self
            .mesh_colliders
            .iter()
            .filter(|m| {
                m.active
                    && origin.x + reach >= m.min_x
                    && origin.x - reach <= m.max_x
                    && origin.z + reach >= m.min_z
                    && origin.z - reach <= m.max_z
            })
            .collect();
        let boxes: Vec<_> = self
            .solid_boxes()
            .filter(|b| {
                (origin - b.center).xz().length_squared() <= (reach + b.bounding_radius_xz).powi(2)
            })
            .collect();
        move |pos| {
            let (ground, _) = self.ground_in(pos, pos.y + 1.5, meshes.iter().copied());
            let feet = pos.with_y(ground.height);
            // A center ray directly on the edge of a ramp admits paths
            // that step off the side as soon as the walker turns.
            if ground.on_driveable_prop
                && [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z]
                    .into_iter()
                    .any(|axis| {
                        let (side, _) = self.ground_in(
                            feet + axis * radius,
                            feet.y + 1.5,
                            meshes.iter().copied(),
                        );
                        (side.height - feet.y).abs() > step_height
                    })
            {
                return None;
            }
            if Self::horizontal_in(
                feet,
                radius,
                half_height,
                WALKER_CLEARANCE,
                meshes.iter().copied(),
                boxes.iter().map(|&b| (b, None)),
            )
            .is_some()
            {
                return None;
            }
            let head = feet.y + 2. * half_height;
            for m in &meshes {
                if m.max_y <= feet.y + 0.02
                    || m.min_y >= head
                    || pos.x < m.min_x
                    || pos.x > m.max_x
                    || pos.z < m.min_z
                    || pos.z > m.max_z
                {
                    continue;
                }
                if m.floor_tris.iter().any(|tri| {
                    tri.max_y > feet.y + 0.02
                        && tri.min_y < head
                        && tri_height_at_xz(tri, pos.x, pos.z)
                            .is_some_and(|y| y > feet.y + 0.02 && y < head)
                }) {
                    return None;
                }
            }
            Some(ground)
        }
    }

    pub(crate) fn inside_solid(&self, p: Vec3) -> bool {
        self.meshes_at_point(p.x, p.z)
            .any(|m| !m.is_support && m.encloses(p))
    }

    fn horizontal_in<'a>(
        pos: Vec3,
        radius: f32,
        half_height: f32,
        clearance: Clearance,
        meshes: impl Iterator<Item = &'a MeshCollider>,
        boxes: impl Iterator<Item = (&'a SolidBoxCollider, Option<u32>)>,
    ) -> Option<(CollisionHit, Option<u32>)> {
        let mut best_push = Vec3::ZERO;
        let mut best_normal = Vec3::ZERO;
        let mut owner = None;

        let sphere_center = pos + Vec3::Y * half_height;
        let min_y = pos.y + clearance.mesh;
        let (max_y, wall_center) = match clearance.hull_top {
            Some(top) => (pos.y + top, pos + Vec3::Y * ((clearance.mesh + top) * 0.5)),
            None => (pos.y + half_height * 2.0, sphere_center),
        };

        for mc in meshes {
            if !mc.active
                || (mc.wall_tris.is_empty() && mc.bank_tris.is_empty())
                || max_y < mc.min_y
                || min_y > mc.max_y
                || pos.x + radius < mc.min_x
                || pos.x - radius > mc.max_x
                || pos.z + radius < mc.min_z
                || pos.z - radius > mc.max_z
            {
                continue;
            }
            let banks = clearance.hull_top.map_or(&[][..], |_| &mc.bank_tris[..]);
            for tri in mc.wall_tris.iter().chain(banks) {
                if tri.max_y <= min_y
                    || max_y < tri.min_y
                    || pos.x + radius < tri.min_x
                    || pos.x - radius > tri.max_x
                    || pos.z + radius < tri.min_z
                    || pos.z - radius > tri.max_z
                {
                    continue;
                }
                if clearance.hull_top.is_some() {
                    let outward = if tri.faces_up || tri.normal.y == 0. {
                        tri.normal
                    } else {
                        -tri.normal
                    };
                    // 0x101e876d: a face stops what comes at its front. Who is behind it gets out.
                    // A bank leans, so its front is also what lies above it.
                    let mut from = wall_center - tri.a;
                    if !tri.faces_up {
                        from.y = 0.;
                    }
                    if from.dot(outward) < 0. {
                        continue;
                    }
                }
                let closest = closest_point_on_triangle(wall_center, tri.a, tri.b, tri.c);
                if closest.y <= min_y {
                    continue;
                }
                let delta = wall_center - closest;
                let horiz = Vec3::new(delta.x, 0.0, delta.z);
                let dist_sq = horiz.length_squared();
                if dist_sq < radius * radius
                    && (wall_center.y - closest.y).abs() <= half_height + 0.35
                {
                    // A long ramp skirt may rise well above the car at the far
                    // end. Check deck height at the actual wall contact.
                    if mc.is_support
                        && mc.floor_tris.iter().any(|ft| {
                            tri_height_at_xz(ft, closest.x, closest.z).is_some_and(|h| {
                                // A level deck this far up is a low building, not a ramp.
                                let reach = if ft.normal.y > 0.995 { 0.9 } else { 1.50 };
                                h <= pos.y + reach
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
                        owner = mc.prop_id;
                    }
                }
            }
        }

        for (col, id) in boxes {
            let dx = pos.x - col.center.x;
            let dz = pos.z - col.center.z;
            let max_r = col.bounding_radius_xz + radius;
            if dx * dx + dz * dz > max_r * max_r {
                continue;
            }

            let local = col.inv_rotation * (sphere_center - col.center);
            if local.y + half_height < -col.half_extents.y + 0.1
                || local.y - half_height > col.half_extents.y - clearance.solid_box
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
                owner = id;
            }
        }

        (best_push != Vec3::ZERO).then_some((
            CollisionHit {
                push_out: best_push,
                normal: best_normal,
            },
            owner,
        ))
    }

    fn solid_boxes(&self) -> impl Iterator<Item = &SolidBoxCollider> {
        self.box_colliders
            .iter()
            .chain(self.breakable_boxes.values().flatten())
            .chain(self.bunker_colliders.values())
    }

    /// Breaks an object and remembers how loud a car hit it, if it was a car.
    pub(crate) fn ram_prop(
        &mut self,
        index: usize,
        velocity: Vec3,
        ram: Option<f32>,
        events: &mut Vec<crate::SimEvent>,
    ) -> bool {
        let start = events.len();
        if self.break_prop(index, velocity, events).is_none() {
            return false;
        }
        if let Some(loud) = ram {
            self.breakables[index].rammed = true;
            for event in &mut events[start..] {
                if let crate::SimEvent::PropBroken {
                    loudness, rammed, ..
                } = event
                {
                    *loudness = loud;
                    *rammed = true;
                }
            }
        }
        true
    }

    // Keep the placement in its original slot: script handles use its index
    // and isDead reads this flag. A gate can own both static and leaf meshes.
    pub(crate) fn break_prop(
        &mut self,
        index: usize,
        velocity: Vec3,
        events: &mut Vec<crate::SimEvent>,
    ) -> Option<&BreakableProp> {
        let prop = self.breakables.get_mut(index).filter(|p| !p.broken)?;
        prop.broken = true;
        prop.hp = 0.;
        prop.impact_velocity = velocity;
        self.breakable_boxes.remove(&prop.prop_id);
        for mesh in &mut self.mesh_colliders {
            if mesh.prop_id == Some(prop.prop_id) {
                mesh.set_active(false);
            }
        }
        if let Some(wreck) = self
            .wrecks
            .get(&prop.prop_id)
            .and_then(|&i| self.mesh_colliders.get_mut(i))
        {
            wreck.set_active(true);
        }
        events.push(crate::SimEvent::PropBroken {
            prop_id: prop.prop_id,
            position: prop.center,
            sound: prop.sound.clone(),
            // The default of 0x101f0919, in 127ths
            loudness: 80. / 127.,
            rammed: false,
        });
        // 0x100b24d2..0x100b25ff passes zero damage to the explosion
        // constructor. Keep the effect separate from weapon blast damage.
        if prop.explodes {
            events.push(crate::SimEvent::Explosion {
                position: self
                    .tower_effects
                    .get(&prop.prop_id)
                    .copied()
                    .unwrap_or(prop.center),
                radius: 0.,
                look: crate::weapons::BlastLook::Ring,
            });
        }
        Some(prop)
    }

    fn ram_targets(&self, pos: Vec3, radius: f32) -> Vec<usize> {
        self.breakables
            .iter()
            .enumerate()
            .filter_map(|(i, prop)| {
                if prop.broken
                    || prop.weapon_only
                    || (pos - prop.center).xz().length_squared()
                        > (prop.bounding_radius_xz + radius).powi(2)
                {
                    return None;
                }
                let local = prop.inv_rotation * (pos + Vec3::Y * 0.9 - prop.center);
                (local.y.abs() <= prop.half_extents.y + 1.4
                    && local.x.abs() <= prop.half_extents.x + radius
                    && local.z.abs() <= prop.half_extents.z + radius)
                    .then_some(i)
            })
            .collect()
    }

    // Preserve the standalone world API used by the window demo.
    pub fn smash_breakables_near(
        &mut self,
        pos: Vec3,
        radius: f32,
        impact_vel: Vec3,
    ) -> Vec<(u32, Vec3, String, bool)> {
        let mut events = Vec::new();
        self.ram_targets(pos, radius)
            .into_iter()
            .filter_map(|i| {
                let p = self.break_prop(i, impact_vel, &mut events)?;
                Some((p.prop_id, p.center, p.sound.clone(), p.is_window))
            })
            .collect()
    }

    // Windows and breakaways have no solid collider. Sweep the shot through
    // their local bounds so a fast bullet cannot pass between tick samples.
    pub(crate) fn breakaway_hit(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.breakaway_contact(from, to)
            .map(|(t, ..)| from.lerp(to, t))
    }

    fn breakaway_contact(&self, from: Vec3, to: Vec3) -> Option<(f32, u32, Vec3)> {
        let delta = to - from;
        let reach = delta.xz().length();
        self.breakables
            .iter()
            .filter_map(|p| {
                if p.broken
                    || p.weapon_only
                    || self.shot_bodies.contains_key(&p.prop_id)
                    || (from - p.center).xz().length_squared()
                        > (p.bounding_radius_xz + reach).powi(2)
                {
                    return None;
                }
                let (enter, exit) = box_interval(
                    p.inv_rotation * (from - p.center),
                    p.inv_rotation * delta,
                    p.half_extents,
                )?;
                let t = enter.max(0.);
                let local = p.inv_rotation * (from + delta * t - p.center);
                let normal = p.rotation * box_normal(local, p.half_extents);
                (exit >= 0. && enter <= 1.).then_some((t, p.prop_id, normal))
            })
            .chain(self.shot_body_hit(from, to, true))
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub fn damage_breakables_near(
        &mut self,
        pos: Vec3,
        radius: f32,
        damage: f32,
        impact_vel: Vec3,
    ) -> Vec<(u32, Vec3, String, bool, bool)> {
        self.damage_props(pos, damage, radius, impact_vel, &mut Vec::new())
            .into_iter()
            .map(|i| {
                let p = &self.breakables[i];
                (
                    p.prop_id,
                    p.center,
                    p.sound.clone(),
                    p.is_window,
                    p.explodes,
                )
            })
            .collect()
    }

    // Aggregate bounds reject distant blasts cheaply. Within them use the
    // closest live surface, including separate static and moving gate pieces.
    fn prop_distance(&self, prop: &BreakableProp, pos: Vec3, reach: f32) -> f32 {
        let local = prop.inv_rotation * (pos - prop.center);
        let bounds = (local.abs() - prop.half_extents).max(Vec3::ZERO).length();
        if bounds > reach || !prop.weapon_only {
            return bounds;
        }
        let mut closest_sq = f32::INFINITY;
        let mut has_geometry = false;
        if let Some(boxes) = self.breakable_boxes.get(&prop.prop_id) {
            for b in boxes {
                has_geometry = true;
                let local = b.inv_rotation * (pos - b.center);
                closest_sq = closest_sq.min(
                    (local.abs() - b.half_extents)
                        .max(Vec3::ZERO)
                        .length_squared(),
                );
            }
        }
        for mesh in &self.mesh_colliders {
            if mesh.prop_id != Some(prop.prop_id) {
                continue;
            }
            has_geometry = true;
            if !mesh.active {
                continue;
            }
            for tri in mesh.floor_tris.iter().chain(&mesh.wall_tris) {
                if pos.x + reach < tri.min_x
                    || pos.x - reach > tri.max_x
                    || pos.y + reach < tri.min_y
                    || pos.y - reach > tri.max_y
                    || pos.z + reach < tri.min_z
                    || pos.z - reach > tri.max_z
                {
                    continue;
                }
                let contact = closest_point_on_triangle(pos, tri.a, tri.b, tri.c);
                closest_sq = closest_sq.min(pos.distance_squared(contact));
            }
        }
        if has_geometry {
            closest_sq.sqrt()
        } else {
            bounds
        }
    }

    pub(crate) fn damage_direct_prop(
        &mut self,
        id: u32,
        damage: f32,
        impulse: Vec3,
        events: &mut Vec<crate::SimEvent>,
    ) {
        if let Some(i) = self
            .breakables
            .iter()
            .position(|p| p.prop_id == id && !p.broken)
        {
            self.damage_prop(i, damage, impulse, events);
        }
    }

    fn damage_prop(
        &mut self,
        i: usize,
        amount: f32,
        impulse: Vec3,
        events: &mut Vec<crate::SimEvent>,
    ) -> bool {
        // 0x100794ed adds 1.5 * 2^52 before the integer dispatch.
        let amount = amount.round_ties_even();
        if amount <= 0. {
            return false;
        }
        if self.breakables[i].script_only() {
            return false;
        }
        if self.breakables[i].hp > amount {
            self.breakables[i].hp -= amount;
            let id = self.breakables[i].prop_id;
            *self.prop_hurts.entry(id).or_default() += amount;
            false
        } else {
            self.break_prop(i, impulse, events).is_some()
        }
    }

    // 0x10079c02..8f tests the actor origin. Only a direct ray uses
    // the nearest face. +0x18 of the damage call receives a zero vector.
    pub(crate) fn blast_props(
        &mut self,
        pos: Vec3,
        class: crate::WeaponClass,
        damage: f32,
        radius: f32,
        exclude: Option<u32>,
        events: &mut Vec<crate::SimEvent>,
    ) {
        for i in 0..self.breakables.len() {
            let prop = &self.breakables[i];
            if prop.broken || Some(prop.prop_id) == exclude {
                continue;
            }
            let origin = self
                .prop_origins
                .get(&prop.prop_id)
                .copied()
                .unwrap_or(prop.center);
            let factor = crate::weapons::blast_factor(class, origin.distance_squared(pos), radius);
            self.damage_prop(i, damage * factor, Vec3::ZERO, events);
        }
    }

    // Standalone proximity query used by damage_breakables_near. Its
    // radius measures clearance from geometry, unlike actor explosions.
    pub(crate) fn damage_props(
        &mut self,
        pos: Vec3,
        damage: f32,
        splash_radius: f32,
        impact_vel: Vec3,
        events: &mut Vec<crate::SimEvent>,
    ) -> Vec<usize> {
        let mut broken = Vec::new();
        for i in 0..self.breakables.len() {
            let prop = &self.breakables[i];
            if prop.broken {
                continue;
            }
            let probe = crate::weapons::PROJECTILE_RADIUS;
            let distance = self.prop_distance(prop, pos, splash_radius.max(probe));
            let amount = if distance <= probe {
                damage
            } else {
                damage * crate::weapons::quadratic_splash_falloff(distance, splash_radius)
            };
            if self.damage_prop(i, amount, impact_vel, events) {
                broken.push(i);
            }
        }
        broken
    }

    /// 0x102ee144 controls wheel spray and the ambient sound branch.
    /// It does not mark the tires as immersed.
    pub fn rain_effects(&self) -> bool {
        matches!(
            self.weather,
            WeatherKind::Raining | WeatherKind::Thunderstorm
        )
    }

    /// `wind.wav` ships but nothing in the retail game plays it.
    pub fn weather_loop(&self) -> Option<&'static str> {
        if self.rain_effects() {
            Some("envrain2.wav")
        } else {
            (self.weather == WeatherKind::Windy).then_some("wind.wav")
        }
    }

    // 0x1009a712 compares the two actor axes, even at the same position.
    pub fn activate_switch_near(
        &mut self,
        ped_pos: Vec3,
        ped_forward: Vec3,
    ) -> Option<(String, Vec3, bool)> {
        let sw = self.switches.iter_mut().find(|sw| {
            sw.position.distance_squared(ped_pos) < 4. && ped_forward.dot(sw.forward) < -0.5
        })?;
        let was_open = sw.is_open_state;
        sw.is_open_state = !was_open;
        Some((sw.sound.clone(), sw.position, was_open))
    }

    // triggerGate and isOpen dispatch on the named placement. Linking
    // a switch to one or more gates is done in SLC (e.g. t23).
    pub(crate) fn trigger_gate(&mut self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        if let Some(g) = self
            .gates
            .iter_mut()
            .find(|g| g.name.eq_ignore_ascii_case(name))
        {
            g.is_open_state = !g.is_open_state;
            // 0x1012dafe..0x1012db28 reloads the clip endpoint on
            // every dispatch, even if the previous play was mid-stroke.
            g.open_progress = if g.is_open_state { 0. } else { 1. };
            g.hold_timer = None;
            true
        } else if let Some((_, open)) = self
            .static_gates
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            *open = !*open;
            true
        } else if let Some(sw) = self
            .switches
            .iter_mut()
            .find(|sw| sw.name.eq_ignore_ascii_case(name))
        {
            sw.is_open_state = !sw.is_open_state;
            true
        } else {
            false
        }
    }

    /// Anything `trigger_gate` can flip.
    pub(crate) fn has_gate(&self, name: &str) -> bool {
        !name.is_empty()
            && (self.gates.iter().map(|g| &g.name))
                .chain(self.static_gates.iter().map(|(n, _)| n))
                .chain(self.switches.iter().map(|s| &s.name))
                .any(|n| n.eq_ignore_ascii_case(name))
    }

    pub(crate) fn is_open(&self, name: &str) -> bool {
        !name.is_empty()
            && (self
                .gates
                .iter()
                .any(|g| g.is_open_state && g.name.eq_ignore_ascii_case(name))
                || self
                    .static_gates
                    .iter()
                    .any(|(n, open)| *open && n.eq_ignore_ascii_case(name))
                || self
                    .switches
                    .iter()
                    .any(|s| s.is_open_state && s.name.eq_ignore_ascii_case(name)))
    }

    /// Supply the start poses of moving wall corners for this sample. Index
    /// vertices in the *new* mesh (three per triangle), even if the previous
    /// panel belonged to a different prop. For pivoting corners, bound the
    /// deviation from the linear chord in metres (radius * angle² / 8).
    /// Supply the bound for the entire stride. Internal substeps follow
    /// parts of this same chord, so each retains the full allowance.
    /// Supply both horizontal endpoints to sweep a whole wall edge.
    /// Publish after updating solidity. The next gate step clears all samples.
    pub fn set_wall_sweep(&mut self, collider: usize, starts: &[(usize, Vec3)], deviation: f64) {
        let mesh = &self.mesh_colliders[collider];
        let corners: Vec<_> = starts
            .iter()
            .map(|&(slot, old)| {
                let t = &mesh.wall_tris[slot / 3];
                (old, [t.a, t.b, t.c][slot % 3])
            })
            .collect();
        // Only join endpoints on a common triangle. Submission order is
        // arbitrary and a single collider can contain disjoint panels.
        let mut edges = Vec::new();
        for tri in &mesh.wall_tris {
            let indices = [tri.a, tri.b, tri.c]
                .map(|p| corners.iter().position(|&(_, q)| p.x == q.x && p.z == q.z));
            for [a, b] in [[0, 1], [1, 2], [2, 0]] {
                if let (Some(i), Some(j)) = (indices[a], indices[b]) {
                    let edge = [i.min(j), i.max(j)];
                    if i != j && !edges.contains(&edge) {
                        edges.push(edge);
                    }
                }
            }
        }
        self.wall_sweeps.insert(
            collider,
            WallSweep {
                activation: mesh.activation,
                prop: mesh.prop_id,
                corners,
                edges,
                deviation,
            },
        );
    }

    pub fn step_gates_and_switches(&mut self, dt: f32) -> Vec<(String, Vec3)> {
        self.wall_sweeps.clear();
        let mut sound_events = Vec::new();
        for gate in &mut self.gates {
            let want_open = if let Some(timer) = &mut gate.hold_timer {
                *timer = (*timer - dt).max(0.);
                *timer > 0.
            } else {
                gate.is_open_state
            };
            if want_open && !gate.is_open_state {
                gate.is_open_state = true;
                sound_events.push((gate.open_sound.clone(), gate.position));
            } else if !want_open && gate.is_open_state {
                gate.is_open_state = false;
                sound_events.push((gate.close_sound.clone(), gate.position));
            }

            let advance = if gate.animation_duration > 0. {
                dt / gate.animation_duration
            } else {
                1.
            };
            if want_open {
                gate.open_progress = (gate.open_progress + advance).min(1.0);
            } else {
                gate.open_progress = (gate.open_progress - advance).max(0.0);
            }

            // The original moves the solid leaves with the clip. Ours stand in the closed or the
            // open pose and are out of the way in between.
            let broken = self
                .breakables
                .iter()
                .any(|p| p.prop_id == gate.prop_id && p.broken);
            for (index, active) in [
                (gate.collider_idx, gate.open_progress <= 0.40),
                (
                    self.open_leaves.get(&gate.prop_id).copied(),
                    gate.open_progress >= 0.95,
                ),
            ] {
                let active = active && !broken;
                if let Some(mc) = index.and_then(|i| self.mesh_colliders.get_mut(i))
                    && active != mc.active
                {
                    mc.set_active(active);
                    self.gate_revision = self.gate_revision.wrapping_add(1);
                }
            }
        }

        sound_events
    }

    pub fn is_on_regen_pad(&self, pos: Vec3) -> bool {
        // Position-only query for the client. Simulation uses the actual
        // transformed actor sphere, including chassis-specific offsets.
        self.touches_regen_pad(pos + Vec3::Y * 1.25, 1.25)
    }

    pub(crate) fn pedestrian_pad(&self, position: Vec3, yaw: f32) -> bool {
        let (local, radius) = self.ped_pad_sphere;
        self.touches_regen_pad(position + Quat::from_rotation_y(yaw) * local, radius)
    }

    // 0x101ea98e -> 0x101d24e0 accepts equality in all three dimensions.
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
        // 0x1014a569..0x1014a596: z runs down the picture. Off the map goes past 0..1.
        Some([px / 256.0, pz / 256.0])
    }
}

// 0x100ecb12..0x100ed253 always tests the descending diagonal for
// either bit. Each half adds its two outer edges. Height is immaterial.
fn probe_edges(from: Vec2, to: Vec2, flags: u8, first: &mut f32) {
    if flags & 0x60 == 0 {
        return;
    }
    let delta = to - from;
    let mut edge = |p: Vec2, q: Vec2| {
        let v = q - p;
        let det = delta.perp_dot(v);
        if det.abs() < 1e-6 {
            return;
        }
        let t = (p - from).perp_dot(v) / det;
        let u = (p - from).perp_dot(delta) / det;
        if (0.0..=1.).contains(&u) && (0.0..=1.).contains(&t) && t < *first {
            *first = t;
        }
    };
    let a = Vec2::Y * 16.;
    let b = Vec2::X * 16.;
    edge(a, b);
    for (mask, corner) in [(0x40, Vec2::ZERO), (0x20, a + b)] {
        if flags & mask != 0 {
            edge(a, corner);
            edge(b, corner);
        }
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

fn tri_height_at_xz_padded(tri: &MeshTri, x: f32, z: f32) -> Option<f32> {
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
    if u >= -0.01 && v >= -0.01 && (u + v) <= 1.01 {
        let cu = u.clamp(0.0, 1.0);
        let cv = v.clamp(0.0, 1.0 - cu);
        Some(tri.a.y + cu * (tri.c.y - tri.a.y) + cv * (tri.b.y - tri.a.y))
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

#[test]
fn wave112_weather_clocks_and_draw_order() {
    use crate::vehicle::{RETAIL_SEED, retail_draw};
    let forward = Some((Vec3::Z * 4., Vec3::Z));
    let reverse = Some((-Vec3::Z * 4., Vec3::Z));
    let mut drops = Vec::new();
    for (kind, player, draws) in [
        (WeatherKind::None, forward, 0),
        (WeatherKind::Snowing, forward, 1),
        (WeatherKind::Windy, forward, 5),
        (WeatherKind::Raining, forward, 7),
        (WeatherKind::Bugs, reverse, 3),
        (WeatherKind::Thunderstorm, None, 1),
    ] {
        let mut state = WeatherState::default();
        let mut rng = RETAIL_SEED;
        assert_eq!(
            state.advance(kind, player, 0.5, &mut rng, &mut drops),
            Vec3::ZERO
        );
        assert_eq!(rng, RETAIL_SEED);
        let wind = state.advance(kind, player, 0.5, &mut rng, &mut drops);
        let mut expected = RETAIL_SEED;
        let mut roll = 0;
        for _ in 0..draws {
            roll = (retail_draw(&mut expected) & 0x7fff) % 1000;
        }
        assert_eq!(rng, expected);
        if draws > 0 {
            let angle = (f32::from(roll) - 500.) * 0.0005;
            assert!((wind.x - 1.5 * angle.sin()).abs() < 1e-6);
        }
    }
    let mut storm = WeatherState::default();
    let mut rng = RETAIL_SEED;
    assert_eq!(drops.len(), 2 + 3 + 1);
    assert!(
        drops
            .iter()
            .all(|d| d.min_element() >= 0. && d.max_element() < 1.)
    );
    let mut tick = |state: &mut WeatherState, dt| {
        state.advance(WeatherKind::Thunderstorm, None, dt, &mut rng, &mut drops);
    };
    tick(&mut storm, 1.);
    for _ in 0..11 {
        tick(&mut storm, 2.);
        assert!(!storm.flash);
    }
    assert_eq!(storm.storm_delay, 2.);
    let mut flashes = 0;
    for _ in 0..159 {
        let previous = storm.flash;
        tick(&mut storm, crate::FIXED_DT);
        assert!(!previous || !storm.flash);
        flashes += u32::from(storm.flash);
    }
    assert!(flashes > 0);
    tick(&mut storm, 0.1);
    assert!((3.0..13.0).contains(&storm.storm_delay) && !storm.flash);
    assert_eq!(
        storm.advance(WeatherKind::Snowing, forward, 0.5, &mut rng, &mut drops),
        Vec3::ZERO
    );
}

#[test]
fn wave129_probe_edges() {
    let mut world = SimWorld::from_arena(
        "flat",
        &MsaLevel::default(),
        crate::tests::flat_terrain(),
        &i82_vfs::MemoryOverlayProvider::new(),
    );
    let mut wall = |id, z| {
        world.box_props.push(id);
        world.box_colliders.push(SolidBoxCollider {
            center: Vec3::Z * z,
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            half_extents: Vec3::ONE,
            bounding_radius_xz: 2.,
        });
    };
    wall(0, 2.);
    wall(1, 5.);
    world.probe_excluded = vec![true, false];
    let end = Vec3::Z * 8.;
    assert_eq!(world.solid_ray_fraction(Vec3::ZERO, end), Some(0.125));
    assert_eq!(world.probe_fraction(Vec3::ZERO, end), Some(0.5));
    for (bits, expected) in [(0x40, 0.125), (0x20, 0.875), (0x60, 0.125), (0x10, 1.)] {
        let mut first = 1.;
        probe_edges(Vec2::new(-2., 4.), Vec2::new(14., 4.), bits, &mut first);
        assert_eq!(first, expected);
        println!("MISSION w129 edge {bits} {first}");
    }

    // A 32 m drop across 16 m gives a steep low corner. The
    // descending diagonal is eleven metres ahead, independent of Y.
    world.terrain.tiles.push(i82_formats::mrm::MrmTile {
        x0: 0,
        z0: 0,
        x1: 32,
        z1: 32,
        detail_level: 0,
        grid_dim: 3,
        step: 16,
        heights: vec![3200, 0, 0, 0, 0, 0, 0, 0, 0],
        normal_indices: vec![0; 9],
        diagonal_mask: 0,
        tex_flip_u: 0,
        tex_flip_v: 0,
        tex_rotations: [0; 4],
        texture_indices: [0; 4],
        extra_flags: 0,
        bounding_center: [0.; 3],
        bounding_radius: 32.,
    });
    let a = Vec3::new(1., 60., 4.);
    let b = a + Vec3::X * 14.;
    assert_eq!(world.probe_fraction(a, b), Some(11. / 14.));
    world.terrain.tiles[0].heights.fill(0);
    assert_eq!(world.probe_fraction(a, b), None);
}

#[test]
#[cfg_attr(no_game_data, ignore = "needs the game files")]
fn wave225_collider_spatial_grid_matches_linear_scan_on_vegas() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
    if !dir.is_dir() {
        return;
    }
    let vfs = i82_vfs::LocalDirProvider::open(&dir).expect("open i82 dir");
    let msa_bytes = vfs.read_bytes("t01.msa").expect("t01.msa");
    let msa = i82_formats::ascii::parse_msa(&i82_formats::ascii::decode_i82_text(&msa_bytes))
        .expect("parse t01");
    let mrm_bytes = vfs.read_bytes(&msa.terrain_file).expect("t01 mrm");
    let mrm = MrmTerrain::parse(&mrm_bytes).expect("parse mrm");
    let grid_world = SimWorld::from_arena("t01.msa", &msa, mrm, &vfs);
    assert!(
        grid_world
            .collider_grid
            .meshes_valid(grid_world.mesh_colliders.len())
    );

    let mut linear_world = grid_world.clone();
    linear_world.collider_grid.mesh_len = 0;
    linear_world.collider_grid.box_len = 0;

    let mut probes = Vec::new();
    for sp in &grid_world.spawn_points {
        probes.push(sp.position);
        probes.push(sp.position + Vec3::new(3.5, 0.2, -2.5));
    }
    for mc in grid_world.mesh_colliders.iter().take(80) {
        probes.push(Vec3::new(
            0.5 * (mc.min_x + mc.max_x),
            mc.max_y + 0.5,
            0.5 * (mc.min_z + mc.max_z),
        ));
    }
    for p in probes {
        let g1 = grid_world.sample_ground(p);
        let g2 = linear_world.sample_ground(p);
        assert_eq!(
            g1.height.to_bits(),
            g2.height.to_bits(),
            "ground height mismatch at {p:?}"
        );
        assert_eq!(g1.on_driveable_prop, g2.on_driveable_prop);

        let w1 = grid_world.wall_hit(p, 2.2, 0.8, WALKER_CLEARANCE);
        let w2 = linear_world.wall_hit(p, 2.2, 0.8, WALKER_CLEARANCE);
        assert_eq!(
            w1.map(|(h, id)| (h.push_out.to_array().map(f32::to_bits), id)),
            w2.map(|(h, id)| (h.push_out.to_array().map(f32::to_bits), id)),
            "wall hit mismatch at {p:?}"
        );
    }
}

#[cfg(test)]
mod scenery_box_tests {
    use super::*;
    use i82_formats::sbx::{SbxMesh, SbxNode};

    type ModelNode<'a> = (&'a str, Option<usize>, &'a [[f32; 3]]);

    fn model(nodes: &[ModelNode]) -> SbxModel {
        let node = |&(name, parent, verts): &(&str, Option<usize>, &[[f32; 3]])| SbxNode {
            name: name.into(),
            parent,
            next_sibling: None,
            first_child: None,
            local_transform: Mat4::IDENTITY.to_cols_array_2d(),
            mesh: (!verts.is_empty()).then(|| SbxMesh {
                vertices: verts.to_vec(),
                normals: vec![],
                uvs: vec![],
                vertex_colors: vec![],
                faces: vec![],
            }),
            bsp: None,
            animations: vec![],
        };
        SbxModel {
            version: 0,
            header_flags: 0,
            materials: vec![],
            nodes: nodes.iter().map(node).collect(),
        }
    }

    const LAMP: &[[f32; 3]] = &[[-7.3, 14.8, 0.0], [0.2, 0.0, -0.2], [0.2, 15.3, 0.2]];

    #[test]
    fn collision_nodes_choose_pole_box_or_whole_model() {
        let base = [("ROOT", None, &[][..]), ("H_LOD1", Some(0), LAMP)];
        let whole = retail_collision_boxes(&model(&base));
        assert_eq!(whole.len(), 1);
        assert!((whole[0].1.x - 3.75).abs() < 1e-4);

        let coll = |child: &'static str, mesh: &'static [[f32; 3]]| {
            let mut n = base.to_vec();
            n.extend([("H_COLL", Some(0), &[][..]), (child, Some(2), mesh)]);
            retail_collision_boxes(&model(&n))
        };
        let pole = coll("H_POL1", &[]);
        assert_eq!(pole.len(), 1);
        assert!(pole[0].0.x.abs() < 1e-4 && pole[0].1.x <= POLE_HALF_WIDTH);
        assert!((pole[0].1.y - 7.65).abs() < 1e-4);
        assert_eq!(
            coll("H_BOX1", &[[0.; 3], [2.; 3]]),
            [(Vec3::ONE, Vec3::ONE, Quat::IDENTITY)]
        );
        // The retail name check is case-sensitive (sd03fw00 ships an `H_POl1`).
        assert!(coll("H_POl1", &[]).is_empty());
    }

    /// The spot from the Vegas bug report: the pole is inside a building and its arm
    /// hangs over the pavement. The original game drives straight through.
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn vegas_pavement_under_street_light_is_clear() {
        let mode = crate::modes::GameMode::KillFest;
        let Some(sim) = crate::tests::load_test_session_mode("t01", mode, false) else {
            return;
        };
        let mut car = sim.vehicles[0].clone();
        car.reset_at(Vec3::new(2322.0, 1.03, 2112.0), Quat::IDENTITY);
        car.velocity = Vec3::Z * 25.0;
        car.engine_running = true;
        car.occupied = true;
        let input = crate::vehicle::VehicleInput {
            throttle: 1.0,
            ..Default::default()
        };
        for _ in 0..160 {
            crate::vehicle::step_vehicle(&mut car, input, &sim.world, crate::FIXED_DT);
        }
        assert!(car.position.z > 2155.0, "stopped at {:?}", car.position);
    }

    /// Cars that came down across the t17 tunnel parapet or an m04 street block were held
    /// between its two faces for good.
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn car_straddling_a_slab_drives_off_it() {
        let mode = crate::modes::GameMode::KillFest;
        for (level, start, heading) in [
            ("t17", Vec3::new(1388.0, 130.3, 1734.8), Vec3::NEG_Z),
            ("t17", Vec3::new(1776.7, 130.0, 1733.5), Vec3::NEG_Z),
            ("m04", Vec3::new(312.0, 60.75, 1529.3), Vec3::NEG_Z),
        ] {
            let Some(sim) = crate::tests::load_test_session_mode(level, mode, false) else {
                return;
            };
            let moved = [1.0, -1.0].map(|pedal: f32| {
                let mut car = sim.vehicles[0].clone();
                car.reset_at(start, Quat::from_rotation_arc(Vec3::Z, heading));
                car.engine_running = true;
                car.occupied = true;
                let input = crate::vehicle::VehicleInput {
                    throttle: pedal.max(0.0),
                    brake: (-pedal).max(0.0),
                    ..Default::default()
                };
                for _ in 0..240 {
                    crate::vehicle::step_vehicle(&mut car, input, &sim.world, crate::FIXED_DT);
                }
                (car.position - start).xz().length()
            });
            assert!(moved[0].max(moved[1]) > 4.0, "{level} {start:?}: {moved:?}");
        }
    }
}
