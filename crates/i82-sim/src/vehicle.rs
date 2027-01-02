use glam::{Mat3, Quat, Vec3};
use i82_formats::ascii::{ChassisDef, VehicleDef};
use i82_formats::sbx::SbxModel;
use serde::{Deserialize, Serialize};

use crate::world::SimWorld;

pub const GRAVITY: f32 = 19.6;

/// Cockpit camera direction from `H_camera` in cvpitdef.sbx, 12.5 degrees up.
pub const COCKPIT_LOOK: Vec3 = Vec3::new(0.0, 0.2219, 1.0);

// Different atan2f implementations round the same steering sample a ULP
// apart. Evaluate in double precision before rounding back to simulation
// precision, including the yaw fed back into the next AI tick.
pub(crate) fn heading_angle(y: f32, x: f32) -> f32 {
    f64::from(y).atan2(f64::from(x)) as f32
}

// Match the pairwise sums and component division of the x86 SIMD path
// on scalar targets too. A single ULP here feeds back into both tire passes.
fn integrate_rotation(q: Quat, omega: Vec3, dt: f32) -> Quat {
    let [x, y, z, w] = q.to_array();
    let [a, b, c] = omega.to_array();
    let rate = Quat::from_xyzw(
        a * w + (b * z - c * y),
        -a * z + (b * w + c * x),
        a * y + (c * w - b * x),
        -a * x - (b * y + c * z),
    );
    let [x, y, z, w] = (q + rate * (0.5 * dt)).to_array();
    let len = ((x * x + z * z) + (y * y + w * w)).sqrt();
    Quat::from_xyzw(x / len, y / len, z / len, w / len)
}

fn vehicle_angles(rotation: Quat) -> (f32, f32, f32) {
    // Intrinsic YXZ, retaining the f32 singularity threshold used by glam.
    let m = Mat3::from_quat(rotation);
    let cy = (m.y_axis.y * m.y_axis.y + m.x_axis.y * m.x_axis.y).sqrt();
    let pitch = heading_angle(-m.z_axis.y, cy);
    if cy <= 16. * f32::EPSILON {
        (heading_angle(-m.x_axis.z, m.x_axis.x), pitch, 0.)
    } else if cy < f32::EPSILON.sqrt() {
        // Close to vertical, subtracting nearly equal f32 products in two
        // independent columns corrupts the coupled yaw and roll. Evaluate
        // those columns together in f64. The common scale cancels in atan2.
        let [x, y, z, w] = rotation.to_array().map(f64::from);
        (
            (2. * (x * z + w * y)).atan2(w * w + z * z - x * x - y * y) as f32,
            pitch,
            (2. * (x * y + w * z)).atan2(w * w + y * y - x * x - z * z) as f32,
        )
    } else {
        (
            heading_angle(m.z_axis.x, m.z_axis.z),
            pitch,
            heading_angle(m.x_axis.y, m.y_axis.y),
        )
    }
}

const REVERSE_GEAR_RATIO: f32 = 2.60;
const FORWARD_GEAR_RATIOS: [f32; 4] = [2.52, 1.88, 1.46, 1.00];
const WATTS_PER_HP: f32 = 746.0;
const IDLE_RPM: f32 = 1050.0;
const SHIFT_RPM_FULL_THROTTLE: f32 = 6000.0;
const SHIFT_RPM_CRUISE: f32 = 3200.0;
const SLOPE_CUTOFF_30DEG: f32 = 7.462_686_5;

// 0x10100dee..0x10100e9a and 0x1010128e..0x1010133a. Both rigid-body
// passes bound the vector, including in free flight. The collision impulse
// writer (0x10102bce -> 0x10102290) stores the uncapped angular kick.
fn limit_spin(omega: Vec3) -> Vec3 {
    let squared = omega.length_squared();
    if squared > 25. {
        let scale = f32::from_bits(0x3f7f_fffe) / squared.sqrt();
        (omega * scale) * 5.
    } else {
        omega
    }
}

/// How a chassis moves. Every car in `carlist.def` is `Wheeled`; the other variants cover the
/// non-car chassis shipped on the 1999 disc (see `ChassisLocomotion::for_cdf`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ChassisLocomotion {
    #[default]
    Wheeled,
    /// `cheliufo.cdf` / `chelicop1.cdf`: thrust-driven craft holding a terrain-following hover.
    HoverAircraft,
    /// `crobot.cdf`: the two-legged `'82rina`, ground-locked and kept upright.
    GiantRobot,
    /// `aaebnkr1.cdf` / `aaepbkr1.cdf`: emplacement that only rotates in yaw.
    TurretBunker,
}

impl ChassisLocomotion {
    /// Four hidden CDFs share the placeholder name "Bunker".
    fn for_cdf(cdf_file: &str, cdf_name: &str) -> (Self, String) {
        match cdf_file.to_ascii_lowercase().as_str() {
            "cheliufo.cdf" => (Self::HoverAircraft, "UFO".to_string()),
            "chelicop1.cdf" => (Self::HoverAircraft, "Attack Helicopter".to_string()),
            "crobot.cdf" => (Self::GiantRobot, "'82rina Robot".to_string()),
            "cxmindr2.cdf" => (Self::Wheeled, "Rank's Drill Rig".to_string()),
            "aaebnkr1.cdf" => (Self::TurretBunker, "Area 49 Bunker".to_string()),
            "aaepbkr1.cdf" => (Self::TurretBunker, "Police Bunker".to_string()),
            _ => (Self::Wheeled, cdf_name.to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ShieldFlags {
    pub radar_shield: bool,
    pub heat_shield: bool,
    pub fire_shield: bool,
    pub reflect_shield: bool,
    pub surge_shield: bool,
    pub air_freshener: bool,
    #[serde(default)]
    pub acid_shield: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehiclePhysicsSpec {
    pub name: String,
    pub vdf_file: String,
    pub cdf_file: String,
    pub paint_override: Option<String>,
    /// `Wheeled` for every retail car; selects the `step_vehicle` branch for the hidden chassis.
    #[serde(default)]
    pub locomotion: ChassisLocomotion,
    pub mass_kg: f32,
    pub weight_lb: f32,
    pub engine_power: f32,
    pub burnout: bool,
    pub coef_drag: f32,
    pub rear_differential: f32,
    pub brakes_force: f32,
    pub tire_friction: f32,
    pub tire_skid_friction: f32,
    pub springs: f32,
    pub cg_offset: f32,
    pub cg_local: Vec3,
    pub max_armor: f32,
    pub max_internal: f32,
    pub wheel_offsets: [Vec3; 4],
    pub wheel_radius: f32,
    pub bbox_min: Vec3,
    #[serde(default)]
    pub bbox_bottom_offset: f32,
    /// What the original cuts off a robot's top. Ours only ignores it against scenery, so that
    /// shots still meet the cockpit (0x10058c34).
    #[serde(default)]
    pub top_cut: f32,
    pub bbox_max: Vec3,
    pub bbox_center: Vec3,
    pub half_width: f32,
    pub half_length: f32,
    pub half_height: f32,
    pub bounding_radius: f32,
    /// Farthest body vertex from `bbox_center`. Sets the chase camera distance.
    pub view_radius: f32,
    pub collision_radius: f32,
    pub inertia_dyn: Vec3,
    pub inertia_col: Vec3,
    pub pov_local: Vec3,
    pub cockpit_eye: Vec3,
    pub cockpit_look: Vec3,
    /// Retail `H_DUMMIES/H_PED` local driver-side door point (used for ped exit & 1.8 m entry check).
    #[serde(default = "default_ped_door_local")]
    pub ped_door_local: Vec3,
    /// Retail `H_WEAPONS` hardpoint dummy positions (`(lowercase_name, local_pos)`), e.g. `gnf1`, `gnt1`, `gnr1`, `gnd1`.
    #[serde(default)]
    pub weapon_hardpoints: Vec<(String, Vec3)>,
    /// Nothing to draw around the driver in the interior view.
    #[serde(default)]
    pub no_cockpit: bool,
    pub has_front_bumper: bool,
    pub has_carbide_cutters: bool,
    pub has_siren: bool,
    pub shields: ShieldFlags,
    /// Exact retail `shldicon.bmp` icon indices (0=Radar, 1=Heat, 2=CHIP, 3=Acid, 4=Flame, 5=Electro, 6=Energy) in loadout order.
    #[serde(default)]
    pub equipped_shield_ids: Vec<u8>,
    pub engine_sound: Option<String>,
    pub engine_perf_sound: Option<String>,
    pub engine_tier: u8,
    pub start_sound: Option<String>,
}

fn default_ped_door_local() -> Vec3 {
    Vec3::new(1.55, 0.0, -0.3)
}

fn pick_tier(values: &[f32], tier: u32, fallback: f32) -> f32 {
    if values.is_empty() {
        return fallback;
    }
    let idx = (tier as usize).min(values.len() - 1);
    values[idx]
}

#[allow(clippy::type_complexity)]
/// Bounds of the drawn model, without wrecks, debris, cockpit or light volumes.
pub(crate) fn model_bounds(model: &SbxModel) -> Option<(Vec3, Vec3)> {
    const SKIP: [&str; 12] = [
        "H_HULK", "H_CHUNK", "H_CHUNKS", "H_DAMAGE", "H_DEAD", "H_DEATH", "H_ANIM", "H_VPIT",
        "H_LIGHTS", "H_LGTC", "H_COLL", "H_POV",
    ];
    let has_lod1 = model.find_node("H_LOD1").is_some();
    let drawn = |mut ni: usize| {
        for _ in 0..=model.nodes.len() {
            let name = &model.nodes[ni].name;
            if SKIP.iter().any(|s| name.eq_ignore_ascii_case(s))
                || has_lod1
                    && (name.eq_ignore_ascii_case("H_LOD2") || name.eq_ignore_ascii_case("H_LOD3"))
            {
                return false;
            }
            match model.nodes[ni].parent {
                Some(p) if p < model.nodes.len() && p != ni => ni = p,
                _ => break,
            }
        }
        true
    };
    let mut bounds: Option<(Vec3, Vec3)> = None;
    for (ni, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = node.mesh.as_ref().filter(|_| drawn(ni)) else {
            continue;
        };
        let m = model.world_transform(ni);
        for &v in &mesh.vertices {
            let p = m.transform_point3(Vec3::from_array(v));
            if p.is_finite() {
                let (min, max) = bounds.unwrap_or((p, p));
                bounds = Some((min.min(p), max.max(p)));
            }
        }
    }
    bounds
}

fn extract_sbx_vehicle_geometry(
    model: &SbxModel,
    robot: bool,
) -> ([Vec3; 4], f32, Vec3, Vec3, Vec3, Vec3, Vec3, Vec3, f32) {
    let mut fl = Vec3::new(0.72, 0.43, 1.60);
    let mut fr = Vec3::new(-0.72, 0.43, 1.60);
    let mut rl = Vec3::new(0.72, 0.43, -1.45);
    let mut rr = Vec3::new(-0.72, 0.43, -1.45);

    let mut wheel_pts: Vec<Vec3> = Vec::new();
    if let Some(wgrp) = model.find_node("H_WHEELS") {
        for ci in model.children(wgrp) {
            let t = model.world_transform(ci).w_axis.truncate();
            if t.is_finite() {
                wheel_pts.push(t);
            }
        }
    }
    for wp in &wheel_pts {
        match (wp.x >= 0.0, wp.z >= 0.0) {
            (true, true) => fl = *wp,
            (false, true) => fr = *wp,
            (true, false) => rl = *wp,
            (false, false) => rr = *wp,
        }
    }
    let wheel_radius = if !wheel_pts.is_empty() {
        let avg_y = wheel_pts.iter().map(|p| p.y).sum::<f32>() / wheel_pts.len() as f32;
        avg_y.clamp(0.15, 1.35)
    } else {
        0.43
    };

    let mut min_pt = Vec3::splat(f32::INFINITY);
    let mut max_pt = Vec3::splat(f32::NEG_INFINITY);
    let mut points = Vec::new();
    let has_lod1 = model.find_node("H_LOD1").is_some();
    for (ni, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else {
            continue;
        };
        // crobot's light volume extends below the feet and nine metres
        // fore/aft. The antenna above the head is not a solid body either.
        if robot
            && (node.name.eq_ignore_ascii_case("h_lgtc")
                || node.name.to_ascii_lowercase().starts_with("robotanten"))
        {
            continue;
        }
        let mut cur = ni;
        let mut skip = false;
        let mut guard = 0;
        while guard <= model.nodes.len() {
            let n = &model.nodes[cur].name;
            if n.eq_ignore_ascii_case("H_HULK")
                || n.eq_ignore_ascii_case("H_CHUNK")
                || n.eq_ignore_ascii_case("H_VPIT")
                || n.eq_ignore_ascii_case("H_COLL")
                || (has_lod1
                    && (n.eq_ignore_ascii_case("H_LOD2") || n.eq_ignore_ascii_case("H_LOD3")))
            {
                skip = true;
                break;
            }
            match model.nodes[cur].parent {
                Some(p) if p < model.nodes.len() && p != cur => cur = p,
                _ => break,
            }
            guard += 1;
        }
        if skip {
            continue;
        }
        let m = model.world_transform(ni);
        for &v in &mesh.vertices {
            let p = m.transform_point3(Vec3::from_array(v));
            if p.is_finite() {
                min_pt = min_pt.min(p);
                max_pt = max_pt.max(p);
                points.push(p);
            }
        }
    }
    if !min_pt.is_finite() || !max_pt.is_finite() {
        min_pt = Vec3::new(-1.12, 0.25, -2.65);
        max_pt = Vec3::new(1.12, 1.56, 2.65);
        points = vec![min_pt, max_pt];
    }
    let center = (min_pt + max_pt) * 0.5;
    let view_radius = points
        .iter()
        .map(|p| p.distance(center))
        .fold(0.0, f32::max);

    let pov = model
        .find_node("H_POV")
        .map(|i| model.world_transform(i).w_axis.truncate())
        .filter(|p| p.is_finite() && p.length_squared() > 0.01)
        .unwrap_or(Vec3::new(0.35, 1.35, -0.15));

    // Retail's interior view sits at H_POV and looks level, but draws no cockpit. Ours restores
    // the cut one, so it looks up as the camera in cvpitdef.sbx does, to fit the overhead panel.
    let cockpit_eye = pov;
    let cockpit_look = pov + COCKPIT_LOOK;

    let ped_door = model
        .find_node("H_PED")
        .map(|i| model.world_transform(i).w_axis.truncate())
        .filter(|p| p.is_finite() && p.length_squared() > 0.05)
        .unwrap_or_else(|| Vec3::new((max_pt.x + 0.45).max(1.3), 0.0, 0.0));

    (
        [fl, fr, rl, rr],
        wheel_radius,
        min_pt,
        max_pt,
        pov,
        cockpit_eye,
        cockpit_look,
        ped_door,
        view_radius,
    )
}

fn extract_sbx_weapon_hardpoints(model: &SbxModel) -> Vec<(String, Vec3)> {
    let mut out = Vec::new();
    if let Some(wgrp) = model.find_node("H_WEAPONS") {
        for ci in model.children(wgrp) {
            let t = model.world_transform(ci).w_axis.truncate();
            if t.is_finite() {
                out.push((model.nodes[ci].name.to_ascii_lowercase(), t));
            }
        }
    } else {
        // Aircraft and bunker guns live under the intact pivot assembly.
        // Only indices 1/2 belong to LOD1, higher indices are wreck copies.
        for key in ["AAE_GNI1", "AAE_GNI2", "AAE_GNT1", "AAE_GNT2"] {
            if let Some(i) = model.find_node(key) {
                let pos = model.world_transform(i).w_axis.truncate();
                if pos.is_finite() {
                    out.push((key.to_ascii_lowercase().replace("gni", "gnf"), pos));
                }
            }
        }
    }
    out
}

impl VehiclePhysicsSpec {
    // Both hidden aircraft VDFs are Bunker_Object. Their locomotion
    // differs from static emplacements, but the dispatch table is BUNK.
    /// A gun emplacement whose data names no engine sound has none (0x1007c760).
    pub fn silent_engine(&self) -> bool {
        self.is_bunker() && self.engine_sound.is_none() && self.engine_perf_sound.is_none()
    }

    pub(crate) fn is_bunker(&self) -> bool {
        matches!(
            self.locomotion,
            ChassisLocomotion::TurretBunker | ChassisLocomotion::HoverAircraft
        )
    }

    // 0x10058adf..0x10058cc1. The lower plane replaces the model's
    // minimum Y before applying the CDF bottom offset.
    fn contact_bounds(&self) -> (Vec3, Vec3) {
        let min = self.bbox_min.with_y(0.5 + self.bbox_bottom_offset);
        (
            min + Vec3::new(0.06, 0., 0.16),
            self.bbox_max - Vec3::new(0.06, self.top_cut, 0.08),
        )
    }

    // 0x100594e5..0x1005987c copies these eight points to the springs.
    fn scrape_corners(&self) -> [Vec3; 8] {
        let (min, max) = self.contact_bounds();
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 4 == 0 { min.y } else { max.y },
                if i & 2 == 0 { min.z } else { max.z },
            )
        })
    }

    // 0x100caf7f..0x100cb030: radius is the individual mount's Y.
    fn wheel_radii(&self) -> [f32; 4] {
        self.wheel_offsets
            .map(|p| if p.y > 0.01 { p.y } else { self.wheel_radius })
    }

    fn rest_droops(&self) -> [f32; 4] {
        self.wheel_radii().map(|r| 0.34 * self.springs * r)
    }

    pub(crate) fn is_hidden(&self) -> bool {
        self.locomotion != ChassisLocomotion::Wheeled
            || self.cdf_file.eq_ignore_ascii_case("cxmindr2.cdf")
    }

    // The VDF mount names repeat. Keep the physical dummy positions for
    // aiming, and extend each barrel along its shot ray to the exit face.
    pub(crate) fn clear_muzzle(&self, mount: &str, turreted: bool, aim: Vec3) -> Vec3 {
        let origin = self.mount_local(mount, turreted);
        let mut distance = f32::INFINITY;
        for i in 0..3 {
            if aim[i].abs() > 1e-5 {
                let edge = if aim[i] > 0.0 {
                    self.bbox_max[i]
                } else {
                    self.bbox_min[i]
                };
                distance = distance.min((edge - origin[i]) / aim[i]);
            }
        }
        origin + aim * (distance.max(0.0) + 0.25)
    }

    pub fn muzzle_local_for_mount(&self, mount: &str, turreted: bool) -> Vec3 {
        if !self.is_hidden() {
            return self.mount_local(mount, turreted);
        }
        let low = mount.to_ascii_lowercase();
        let rear = low.starts_with("back") || low.starts_with("rear") || low.starts_with("drop");
        self.clear_muzzle(mount, turreted, if rear { -Vec3::Z } else { Vec3::Z })
    }

    /// Retail V1 (PARITY_AUDIT_WAVE37.md): resolve a weapon mount name (`Front`, `Top1`, `Back`,
    /// `Dropper1`, etc.) to this chassis's actual `H_WEAPONS` dummy position in local space.
    pub(crate) fn mount_local(&self, mount: &str, turreted: bool) -> Vec3 {
        let low = mount.to_ascii_lowercase();
        let low = match low.as_str() {
            "left" if self.locomotion == ChassisLocomotion::TurretBunker => "front1",
            "right" if self.locomotion == ChassisLocomotion::TurretBunker => "front2",
            "left#2" if self.locomotion == ChassisLocomotion::TurretBunker => "top1",
            "right#2" if self.locomotion == ChassisLocomotion::TurretBunker => "top2",
            other => other,
        };
        let (prefix, is_rear, is_drop) = if low.contains("front") {
            ("gnf", false, false)
        } else if low.contains("back") || low.contains("rear") {
            ("gnr", true, false)
        } else if low.contains("drop") {
            ("gnd", true, true)
        } else {
            ("gnt", false, false)
        };
        let slot_digit = low.chars().find(|c| c.is_ascii_digit());
        if let Some(d) = slot_digit {
            let exact = format!("{prefix}{d}");
            if let Some((_, p)) = self
                .weapon_hardpoints
                .iter()
                .find(|(n, _)| n.contains(&exact))
            {
                return *p;
            }
        }
        if let Some((_, p)) = self
            .weapon_hardpoints
            .iter()
            .find(|(n, _)| n.contains(prefix))
        {
            return *p;
        }
        // Fallback scaled by actual chassis half_length / half_height if dummy is absent
        if is_drop {
            Vec3::new(0.0, 0.45, -(self.half_length + 0.6))
        } else if turreted {
            Vec3::new(0.0, self.bbox_max.y + 0.2, 0.0)
        } else if is_rear {
            Vec3::new(0.0, self.half_height + 0.4, -(self.half_length + 0.35))
        } else {
            Vec3::new(0.0, self.half_height + 0.4, self.half_length + 0.35)
        }
    }

    pub fn from_vdf_cdf_sbx(
        vdf_file: &str,
        vdf: &VehicleDef,
        cdf_file: &str,
        cdf: &ChassisDef,
        sbx: Option<&SbxModel>,
    ) -> Self {
        let (locomotion, name) = ChassisLocomotion::for_cdf(cdf_file, &cdf.chassis.name);
        let robot = locomotion == ChassisLocomotion::GiantRobot;
        let rig = cdf_file.eq_ignore_ascii_case("cxmindr2.cdf");
        // 0x1005c930 replaces +544 outright. Fitted equipment has no
        // second mass pass before the 100 kg floor at 0x100591d7.
        let weight_lb = vdf.weight.unwrap_or(cdf.chassis.weight);
        let mass_kg = (weight_lb * 0.454_545).max(100.0);
        // CDF initializes the pool (0x1006db00). VDF Armor adds to it
        // (0x1005cc2d -> 0x1006db30). The seven shield names at
        // 0x1005d11c..0x1005d232 do not include the garage Armor tile.
        // BUNK calls the same setters at 0x1004e79f/0x1004e7d7 and
        // adder at 0x1004dd57. None imposes a minimum hit point pool.
        let max_armor = cdf.chassis.armor as f32 + vdf.armor.unwrap_or_default() as f32;
        // Internal is an unmodeled VDF key in the shared parser. Both
        // 0x1004dd8f and 0x1005cc65 add it to the current maximum.
        let max_internal = vdf
            .extra_fields
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case("Internal"))
            .filter_map(|(_, value)| value.parse::<i32>().ok())
            .fold(cdf.chassis.internal as f32, |hp, delta| hp + delta as f32);

        let (
            wheel_offsets,
            wheel_radius,
            mut bbox_min,
            mut bbox_max,
            pov_local,
            cockpit_eye,
            cockpit_look,
            ped_door_local,
            view_radius,
        ) = sbx
            .map(|model| extract_sbx_vehicle_geometry(model, robot))
            .unwrap_or((
                [
                    Vec3::new(0.72, 0.43, 1.60),
                    Vec3::new(-0.72, 0.43, 1.60),
                    Vec3::new(0.72, 0.43, -1.45),
                    Vec3::new(-0.72, 0.43, -1.45),
                ],
                0.43,
                Vec3::new(-1.12, 0.25, -2.65),
                Vec3::new(1.12, 1.56, 2.65),
                Vec3::new(0.35, 1.35, -0.15),
                Vec3::new(0.35, 1.45, -0.21),
                Vec3::new(0.35, 1.65, 1.85),
                Vec3::new(1.55, 0.0, -0.3),
                2.95,
            ));
        // BUNK initializes +0x350 before loading its model and only copies
        // H_PED's local translation if found (0x1004c2f7, 0x1004c51a).
        let ped_door_local = match locomotion {
            ChassisLocomotion::TurretBunker | ChassisLocomotion::HoverAircraft => sbx
                .and_then(|model| {
                    model
                        .find_node("H_PED")
                        .map(|i| model.nodes[i].local_transform[3])
                })
                .map(|[x, y, z, _]| Vec3::new(x, y, z))
                .unwrap_or(Vec3::new(0.4, 0.1, -4.5)),
            _ => ped_door_local,
        };
        // Both aircraft lack the node, and the bunker's place is inside their hull.
        let no_door = sbx.is_some_and(|model| model.find_node("H_PED").is_none());
        let ped_door_local = if locomotion == ChassisLocomotion::HoverAircraft && no_door {
            Vec3::new(bbox_max.x + 1.0, 0.1, 0.0)
        } else {
            ped_door_local
        };
        let weapon_hardpoints = sbx.map(extract_sbx_weapon_hardpoints).unwrap_or_default();
        if robot && sbx.is_none() {
            bbox_min = Vec3::new(-3.0, 0.0, -2.7);
            bbox_max = Vec3::new(3.0, 17.9, 3.42);
        } else if rig && sbx.is_none() {
            bbox_min = Vec3::new(-2.59, 0.02, -4.38);
            bbox_max = Vec3::new(2.59, 3.12, 3.09);
        } else if let Some(off) = &cdf.chassis.bbox_offsets {
            bbox_min.x += off.left.unwrap_or(0.0);
            bbox_min.y += off.bottom.unwrap_or(0.0);
            bbox_min.z += off.rear.unwrap_or(0.0);
            bbox_max.x -= off.right.unwrap_or(0.0);
            // Keep crobot's narrow torso footprint but include the head and
            // chest guns. The retail 10 m top cut also removes the cockpit.
            if !robot {
                bbox_max.y -= off.top.unwrap_or(0.0);
                bbox_max.z -= off.front.unwrap_or(0.0);
            }
        }

        let top_cut = (cdf.chassis.bbox_offsets.as_ref())
            .filter(|_| robot)
            .and_then(|off| off.top)
            .unwrap_or(0.0);

        // Missing tiers retain the constructor values (0x10056906..0x100569e6).
        let cg_offset = pick_tier(&cdf.chassis.cg_offset, vdf.suspension, 0.);
        let mut cg_local =
            (wheel_offsets[0] + wheel_offsets[1] + wheel_offsets[2] + wheel_offsets[3]) * 0.25;
        cg_local.y = (cg_local.y + cg_offset).max(0.0);

        // 0x10100497..0x10100593 uses actual half-extents for inertia, with the
        // floor raised like the contact box. Keep the generous collision proxies
        // separate from the rigid body.
        let he = ((bbox_max - bbox_min) * 0.5).max(Vec3::splat(0.01));
        let bbox_bottom_offset = cdf
            .chassis
            .bbox_offsets
            .as_ref()
            .and_then(|o| o.bottom)
            .unwrap_or_default();
        let body_min = bbox_min.with_y(0.5 + bbox_bottom_offset);
        let body_he = ((bbox_max - body_min) * 0.5).max(Vec3::splat(0.01));
        let inertia_dyn = Vec3::new(
            (mass_kg / 3.0) * (body_he.y * body_he.y + body_he.z * body_he.z),
            (mass_kg / 3.0) * (body_he.x * body_he.x + body_he.z * body_he.z),
            (mass_kg / 3.0) * (body_he.x * body_he.x + body_he.y * body_he.y),
        );
        let inertia_col = Vec3::new(
            inertia_dyn.x * 6.0,
            inertia_dyn.y * 2.0,
            inertia_dyn.z * 6.0,
        );
        // Retail uses the real half size (0x10058adf). The floor only guards against bad models.
        let he = he.max(Vec3::new(0.4, 0.3, 0.8));
        let bounding_radius = he.length().max(2.2);

        let mut shields = ShieldFlags::default();
        let mut equipped_shield_ids: Vec<u8> = Vec::new();
        for sh in &vdf.shields {
            let low = sh.name.to_ascii_lowercase();
            if low.contains("rad") {
                shields.radar_shield = true;
                if !equipped_shield_ids.contains(&0) {
                    equipped_shield_ids.push(0);
                }
            } else if low.contains("heat") || low.contains("ir") {
                shields.heat_shield = true;
                if !equipped_shield_ids.contains(&1) {
                    equipped_shield_ids.push(1);
                }
            } else if low.contains("chip")
                || low.contains("press")
                || low.contains("air")
                || low.contains("pine")
                || low.contains("fresh")
            {
                shields.air_freshener = true;
                if !equipped_shield_ids.contains(&2) {
                    equipped_shield_ids.push(2);
                }
            } else if low.contains("acid") {
                shields.acid_shield = true;
                if !equipped_shield_ids.contains(&3) {
                    equipped_shield_ids.push(3);
                }
            } else if low.contains("fire") || low.contains("flame") {
                shields.fire_shield = true;
                if !equipped_shield_ids.contains(&4) {
                    equipped_shield_ids.push(4);
                }
            } else if low.contains("surg")
                || low.contains("emp")
                || low.contains("lctro")
                || low.contains("electro")
            {
                shields.surge_shield = true;
                if !equipped_shield_ids.contains(&5) {
                    equipped_shield_ids.push(5);
                }
            } else if low.contains("refl")
                || low.contains("las")
                || low.contains("enrgy")
                || low.contains("energy")
            {
                shields.reflect_shield = true;
                if !equipped_shield_ids.contains(&6) {
                    equipped_shield_ids.push(6);
                }
            }
        }

        // Retail DLL 0x1005e58d (P4): if tier-0 engine_power < 100, discard table and default to 260 hp
        let mut engine_power = if cdf.chassis.engine_power.first().copied().unwrap_or(0.0) < 100.0 {
            260.0
        } else {
            pick_tier(&cdf.chassis.engine_power, vdf.engine, 260.0).max(100.0)
        };

        // t07rank selects 1423 hp, 5.2 differential and 1.3 springs.
        // Only substitute missing/stub tiers, keeping the real CDF tuning.
        let mut rear_differential =
            pick_tier(&cdf.chassis.rear_differential, vdf.transmission, 3.538);
        let mut springs = pick_tier(&cdf.chassis.springs, vdf.suspension, 1.0);
        if rig {
            if pick_tier(&cdf.chassis.engine_power, vdf.engine, 0.0) < 100.0 {
                engine_power = 1423.0;
            }
            if cdf.chassis.rear_differential.is_empty() || rear_differential < 1.5 {
                rear_differential = 5.2;
            }
            if cdf.chassis.springs.is_empty() || springs < 0.5 {
                springs = 1.3;
            }
        }
        let pov_local = if locomotion == ChassisLocomotion::HoverAircraft {
            // Nobody was meant to fly these, so they have no viewpoint. Sit in the nose.
            Vec3::new(0.0, bbox_max.y * 0.68, bbox_max.z + 0.1)
        } else {
            pov_local
        };
        let (cockpit_eye, cockpit_look) = if locomotion == ChassisLocomotion::HoverAircraft {
            (pov_local, pov_local + COCKPIT_LOOK)
        } else {
            (cockpit_eye, cockpit_look)
        };

        let mut spec = Self {
            name,
            vdf_file: vdf_file.to_string(),
            cdf_file: cdf_file.to_string(),
            paint_override: vdf.paint.clone(),
            locomotion,
            mass_kg,
            weight_lb,
            engine_power,
            burnout: cdf.chassis.burnout.unwrap_or(1) != 0,
            coef_drag: (pick_tier(&cdf.chassis.coef_drag, vdf.engine, 0.0) * 0.1).max(0.0),
            rear_differential: rear_differential.clamp(1.5, 8.0),
            brakes_force: pick_tier(&cdf.chassis.brakes_force, vdf.brakes, 1.0),
            tire_friction: pick_tier(&cdf.chassis.tire_friction, vdf.suspension, 2.0).max(0.2),
            tire_skid_friction: pick_tier(&cdf.chassis.tire_skid_friction, vdf.suspension, 1.0)
                .max(0.1),
            springs: springs.clamp(0.5, 3.5),
            cg_offset,
            cg_local,
            max_armor,
            max_internal,
            wheel_offsets,
            wheel_radius,
            bbox_min,
            bbox_bottom_offset,
            top_cut,
            bbox_max,
            bbox_center: (bbox_min + bbox_max) * 0.5,
            half_width: he.x,
            half_length: he.z,
            half_height: he.y,
            bounding_radius,
            view_radius,
            collision_radius: he.x,
            inertia_dyn,
            inertia_col,
            pov_local,
            cockpit_eye,
            cockpit_look,
            ped_door_local,
            weapon_hardpoints,
            // The robot and the gun bunkers name no cockpit model either.
            no_cockpit: locomotion == ChassisLocomotion::HoverAircraft
                || cdf.entity.geometry_files.len() < 2,
            has_front_bumper: vdf.weapons.iter().any(|w| {
                w.name.eq_ignore_ascii_case("Structo_Bumper")
                    || w.name.eq_ignore_ascii_case("gbumper")
            }),
            has_carbide_cutters: vdf.weapons.iter().any(|w| {
                let l = w.name.to_ascii_lowercase();
                l.contains("carbide") || l.contains("kutter") || l.contains("cutter")
            }),
            has_siren: cdf.chassis.siren,
            shields,
            equipped_shield_ids,
            engine_sound: cdf
                .chassis
                .engine_stock
                .clone()
                .or_else(|| cdf.chassis.engine_performance.clone()),
            engine_perf_sound: cdf.chassis.engine_performance.clone(),
            engine_tier: (vdf.engine as u8).clamp(0, 3),
            start_sound: cdf.chassis.engine_start.clone(),
        };
        if vdf.variant_name.to_ascii_lowercase().contains("cut bike") {
            spec.fit_cut_motorcycle();
        }
        spec
    }

    /// The restored motorcycle rides on a sports car chassis. Give it the size, guns and
    /// view of the bike that is drawn (`spawn_cut_motorcycle`); the wheels and weight
    /// stay the car's, or it would fall over.
    fn fit_cut_motorcycle(&mut self) {
        self.bbox_min = Vec3::new(-0.4, self.bbox_min.y, -1.1);
        self.bbox_max = Vec3::new(0.4, 1.84, 1.74);
        self.bbox_center = (self.bbox_min + self.bbox_max) * 0.5;
        self.half_width = 0.5;
        self.collision_radius = 0.5;
        self.half_length = (self.bbox_max.z - self.bbox_min.z) * 0.5;
        self.half_height = (self.bbox_max.y - self.bbox_min.y) * 0.5;
        self.pov_local = Vec3::new(0.0, 1.9, -0.3);
        self.no_cockpit = true;
        self.cockpit_eye = self.pov_local;
        self.cockpit_look = self.pov_local + COCKPIT_LOOK;
        self.weapon_hardpoints = [
            ("gnf1", Vec3::new(0.0, 1.05, 1.20)),
            ("gnt1", Vec3::new(0.0, 1.15, -0.35)),
            ("gnd1", Vec3::new(0.0, 0.65, -0.95)),
            ("gnr1", Vec3::new(0.0, 0.65, -0.95)),
        ]
        .map(|(name, at)| (name.to_string(), at))
        .to_vec();
    }

    pub fn from_vdf_cdf(
        vdf_file: &str,
        vdf: &VehicleDef,
        cdf_file: &str,
        cdf: &ChassisDef,
    ) -> Self {
        Self::from_vdf_cdf_sbx(vdf_file, vdf, cdf_file, cdf, None)
    }

    pub fn fallback_muscle() -> Self {
        let mass_kg = 3500.0 * 0.454_545;
        let he = Vec3::new(1.12, 0.65, 2.65);
        let inertia_dyn = Vec3::new(
            (mass_kg / 3.0) * (he.y * he.y + he.z * he.z),
            (mass_kg / 3.0) * (he.x * he.x + he.z * he.z),
            (mass_kg / 3.0) * (he.x * he.x + he.y * he.y),
        );
        let inertia_col = Vec3::new(
            inertia_dyn.x * 6.0,
            inertia_dyn.y * 2.0,
            inertia_dyn.z * 6.0,
        );
        Self {
            name: "'69 Dover Lightning V/X".to_string(),
            vdf_file: "litstock.vdf".to_string(),
            cdf_file: "colightn.cdf".to_string(),
            paint_override: None,
            locomotion: ChassisLocomotion::Wheeled,
            mass_kg,
            weight_lb: 3500.0,
            engine_power: 323.0,
            burnout: true,
            coef_drag: 0.40,
            rear_differential: 3.22,
            brakes_force: 12.0,
            tire_friction: 1.25,
            tire_skid_friction: 0.95,
            springs: 1.3,
            cg_offset: -0.14,
            cg_local: Vec3::new(0.0, 0.29, 0.08),
            max_armor: 12500.0,
            max_internal: 7500.0,
            wheel_offsets: [
                Vec3::new(0.72, 0.43, 1.60),
                Vec3::new(-0.72, 0.43, 1.60),
                Vec3::new(0.72, 0.43, -1.45),
                Vec3::new(-0.72, 0.43, -1.45),
            ],
            wheel_radius: 0.43,
            bbox_min: Vec3::new(-1.12, 0.25, -2.65),
            bbox_bottom_offset: 0.,
            top_cut: 0.,
            bbox_max: Vec3::new(1.12, 1.56, 2.65),
            bbox_center: Vec3::new(0.0, 0.905, 0.0),
            half_width: he.x,
            half_length: he.z,
            half_height: he.y,
            bounding_radius: he.length(),
            view_radius: he.length(),
            collision_radius: he.x,
            inertia_dyn,
            inertia_col,
            pov_local: Vec3::new(0.35, 1.35, -0.15),
            cockpit_eye: Vec3::new(0.35, 1.45, -0.21),
            cockpit_look: Vec3::new(0.35, 1.45, -0.21) + COCKPIT_LOOK,
            ped_door_local: Vec3::new(1.10, 0.0, -0.31),
            weapon_hardpoints: Vec::new(),
            no_cockpit: false,
            has_front_bumper: false,
            has_carbide_cutters: false,
            has_siren: false,
            shields: ShieldFlags::default(),
            equipped_shield_ids: Vec::new(),
            engine_sound: Some("engxohig.wav".to_string()),
            engine_perf_sound: Some("engxohig.wav".to_string()),
            engine_tier: 1,
            start_sound: Some("elg5star.wav".to_string()),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct VehicleInput {
    pub throttle: f32,
    pub brake: f32,
    pub steer: f32,
    pub handbrake: bool,
    pub fire: bool,
    pub use_special: bool,
    pub toggle_engine: bool,
    /// Held horn level. Police cars toggle their siren switch on the rising edge.
    pub horn: bool,
    pub steer_is_analog: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct InternalDamage {
    pub engine: f32,
    pub transmission: f32,
    pub suspension: f32,
    pub brakes: f32,
}

impl InternalDamage {
    pub(crate) fn tier(damage: f32) -> usize {
        (damage * 4.).round().clamp(0., 4.) as usize
    }

    pub(crate) fn engine_failed(&self) -> bool {
        Self::tier(self.engine) == 4
    }

    fn engine_multiplier(&self) -> f32 {
        [1., 0.85, 0.60, 0.20, 0.][Self::tier(self.engine)]
    }

    // 0x1005fe90..0x1005fff2 scales the service pedal between two
    // strict tests. The rear handbrake overrides it later at 0x100ccd20.
    fn service_brake(&self, pedal: f32, powered: bool) -> f32 {
        let pedal = if powered { pedal } else { 0.75 * pedal };
        if pedal <= 0.4 {
            return 0.;
        }
        let scaled = pedal * [1., 0.75, 0.5, 0.25, 0.][Self::tier(self.brakes)];
        if scaled > 0.4 { scaled } else { 0. }
    }

    fn suspension_clunk(&self, delta: f32) -> bool {
        // 0x10062c0c skips healthy suspension, including large strokes.
        let tier = Self::tier(self.suspension);
        tier != 0 && delta.abs() > [0.30, 0.15, 0.10, 0.05, 0.02][tier]
    }

    fn max_forward_gear(&self) -> i8 {
        [4, 4, 2, 1, 0][Self::tier(self.transmission)]
    }

    pub fn degrade_bucket(&mut self, index: u32) {
        // 0x10079486 rounds to nearest, so the first probe may hit the
        // unused zero-health entry 4. It still consumes one of four probes.
        let mut idx = index as usize;
        for _ in 0..4 {
            let slot = match idx {
                0 => &mut self.engine,
                1 => &mut self.transmission,
                2 => &mut self.suspension,
                3 => &mut self.brakes,
                _ => {
                    idx = 1;
                    continue;
                }
            };
            if Self::tier(*slot) < 4 {
                *slot = (*slot + 0.25).min(1.0);
                return;
            }
            idx = (idx + 1) & 3;
        }
    }

    pub fn apply_damage(&mut self, amount: f32, seed: u32) {
        let delta = (amount / 2500.0).clamp(0.0, 1.0);
        match seed % 4 {
            0 => self.engine = (self.engine + delta).min(1.0),
            1 => self.transmission = (self.transmission + delta).min(1.0),
            2 => self.suspension = (self.suspension + delta).min(1.0),
            _ => self.brakes = (self.brakes + delta).min(1.0),
        }
    }

    pub fn repair(&mut self, amount: f32) {
        self.engine = (self.engine - amount).max(0.0);
        self.transmission = (self.transmission - amount).max(0.0);
        self.suspension = (self.suspension - amount).max(0.0);
        self.brakes = (self.brakes - amount).max(0.0);
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct ThreatFlags {
    pub oil_slick_timer: f32,
    pub fire_timer: f32,
    /// Current type-4 multiplier, evaluated from the two ACTR controllers.
    #[serde(default)]
    pub fire_rate_mult: f32,
    #[serde(default)]
    pub fire_owner: Option<u32>,
    // 0x10079815 prepends a node. The registration survives refresh and
    // the final damage tick, until the next status pass unlinks the node.
    #[serde(default)]
    pub(crate) fire_order: Option<u64>,
    #[serde(default)]
    pub(crate) acid_order: Option<u64>,
    /// Exact DLL 0x10186c60 (S3): Fire-X 0.5 s countdown before extinguishing fire.
    #[serde(default)]
    pub fire_x_timer: f32,
    pub radar_lock: bool,
    pub ir_lock: bool,
    /// Radar, heat: 1 while being locked on to, 2 with a missile in the air (0x101421d0).
    #[serde(default)]
    pub warnings: [u8; 2],
    pub stall_timer: f32,
    /// Seconds represented by the local windshield's remaining 0..512 units.
    pub paint_blind_timer: f32,
    #[serde(default)]
    pub paint_control_timer: f32,
    #[serde(default)]
    paint_fraction: f32,
    pub magma_beacon_timer: f32,
    /// Lost Features cut Acid Thrower (`gacthro.rim`) corrosion timer (7.0 s DoT, lights `G_alacid`).
    #[serde(default)]
    pub acid_timer: f32,
    #[serde(default)]
    pub acid_owner: Option<u32>,
    #[serde(default)]
    pub(crate) acid_rate_mult: f32,
    /// Lost Features cut Radar-X Cloak (`gspcloa1/2.rim`) stealth timer (8.0 s radar/missile hide).
    #[serde(default)]
    pub radar_cloak_timer: f32,
}

impl ThreatFlags {
    pub(crate) fn register_damage(&mut self, next: &mut u64) {
        for (timer, order) in [
            (self.acid_timer, &mut self.acid_order),
            (self.fire_timer, &mut self.fire_order),
        ] {
            if timer > 0. && order.is_none() {
                *order = Some(*next);
                *next += 1;
            }
        }
    }

    pub(crate) fn clear_acid(&mut self) {
        self.acid_timer = 0.;
        self.acid_owner = None;
        self.acid_order = None;
        self.acid_rate_mult = 0.;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct MagmaField {
    #[serde(default)]
    registration: Option<u64>,
    id: u64,
    local: Vec3,
    age: f32,
}

/// Eligible loop materials for this physics step. Both cues can be
/// active at once. A missing right-front tile silences both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TireAudio {
    pub skid: Option<u8>,
    pub road_noise: Option<u8>,
}

// The controller keeps its sign and sample clock across paint hits.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct PaintSteering {
    sign: f32,
    remaining: f32,
    offset: f32,
}

// Both 0x1013b640 and 0x1013b6b0 advance the same register by 16 bits.
// Only the second entry point masks the sign bit.
pub(crate) fn retail_draw(state: &mut u32) -> u16 {
    for _ in 0..16 {
        let s = *state;
        *state = (s << 1) | (((s >> 30) ^ (s >> 29)) & 1);
    }
    *state as u16
}

/// One candidate for a BDY paint stamp, in chassis coordinates. The
/// renderer resolves the triangle and UV. No stamp if the segment misses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaintDentHit {
    pub local_point: Vec3,
    /// Outward contact axis, or reverse flight direction for a bullet.
    pub local_normal: Vec3,
    /// Mode 4 always uses the full stamp, independent of HP loss.
    pub intensity: f32,
    /// How hard a crash bends the body there, 0 to 1 (0x10129e55). Bullets only scratch.
    pub bend: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleState {
    /// Inspect once after each simulation step, before the next step clears it.
    #[serde(skip)]
    pub paint_dents: Vec<PaintDentHit>,
    /// Changes on chassis replacement, including a same-model respawn.
    #[serde(skip)]
    pub paint_generation: u32,
    pub id: u32,
    /// The car's first number, once two drivers swapped cars. The dents stay with the car.
    #[serde(skip)]
    pub body: Option<u32>,
    pub team: i32,
    pub driver_name: String,
    #[serde(skip)]
    pub mission_driver: Option<String>,
    /// The mission driver was killed in the seat; cleared when somebody boards.
    #[serde(skip)]
    pub(crate) driver_dead: bool,
    /// Immutable Trip chassis identity, independent of the current driver.
    #[serde(skip)]
    pub mission_car: Option<String>,
    /// Script/driver request (+0x6a). May survive shutdown. Use
    /// siren_active() for both audio and the light bar (0x1006a914).
    #[serde(default)]
    pub siren_on: bool,
    #[serde(default)]
    siren_active: bool,
    #[serde(default)]
    siren_switch: bool,
    #[serde(default)]
    horn_down: bool,
    #[serde(default = "default_carjack")]
    pub carjack_allowed: bool,
    #[serde(skip)]
    pub mission_hidden: bool,
    #[serde(skip)]
    pub(crate) mission_invincible: bool,
    #[serde(skip)]
    pub(crate) cheat_invincible: bool,
    #[serde(skip)]
    pub(crate) match_finished: bool,
    #[serde(skip)]
    pub(crate) last_input: VehicleInput,
    #[serde(skip)]
    pub(crate) cheat_stranded: bool,
    /// ACTR+0x2dc -> +0x138, cleared by the constructor at 0x10025fb4.
    // Controller save/restore at 0x10027461 / 0x100276d0.
    #[serde(default)]
    pub(crate) script_controlled: bool,
    #[serde(skip, default = "unit_damage_scale")]
    pub(crate) damage_scale: f32,
    // A placed chassis without a driver has no permanent participant slot.
    #[serde(default)]
    pub ambient: bool,
    pub occupied: bool,
    pub is_player: bool,
    pub spec: VehiclePhysicsSpec,
    pub position: Vec3,
    pub rotation: Quat,
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub steer_axis: f32,
    pub steer_angle: f32,
    pub wheel_spin: f32,
    pub wheel_travel: [f32; 4],
    pub prev_wheel_comp: [f32; 4],
    pub prev_wheel_on_prop: [bool; 4],
    pub prev_bumper_pen: [f32; 8],
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) contact_sample: ContactSample,
    #[cfg(test)]
    #[serde(skip)]
    pub(crate) pair_steps: Option<Vec<PairStep>>,
    pub wheel_skidding: [bool; 4],
    /// Imported condition bits retained for snapshots and peer state.
    /// WHEEL +0x1d0 is recomputed from water contact each step.
    pub wheel_blown: [bool; 4],
    #[serde(default)]
    pub on_regen_pad: bool,
    #[serde(default)]
    pub(crate) regen: Option<crate::RegenRequest>,
    #[serde(default)]
    paint_steering: PaintSteering,
    pub grounded: bool,
    // A body sweep may catch a car after all four wheel probes missed.
    #[serde(skip)]
    pub(crate) body_support_only: bool,
    pub in_water: bool,
    /// Per-wheel wake points on the water plane, valid for one physics tick.
    #[serde(skip)]
    pub wheel_wakes: [Option<Vec3>; 4],
    #[serde(skip)]
    wake_origins: [Option<Vec3>; 4],
    pub air_peak_y: f32,
    pub bot_stuck_timer: f32,
    pub bot_reverse_timer: f32,
    /// When a racing or evading driver next changes sides, and the side it keeps to now.
    #[serde(default)]
    pub bot_lane: (f32, bool),
    /// A stand-in for somebody walking, which the targeting code treats as a car.
    #[serde(skip)]
    pub on_foot: bool,
    /// The place on the map this body came from. It stays with the body when drivers change.
    #[serde(skip)]
    pub map_car: Option<u32>,
    pub bot_overturned_timer: f32,
    #[serde(skip)]
    pub bot_path: Vec<Vec3>,
    #[serde(skip)]
    pub(crate) bot_portals: Vec<[Vec3; 2]>,
    #[serde(skip)]
    pub(crate) bot_search: Option<Box<crate::ai::MeshSearch>>,
    #[serde(skip)]
    pub bot_path_timer: f32,
    #[serde(skip)]
    pub bot_lock_target: Option<u32>,
    #[serde(skip)]
    pub(crate) bot_seeker: Option<crate::WeaponClass>,
    #[serde(skip)]
    pub(crate) bot_nav_triangle: Option<usize>,
    #[serde(skip)]
    pub(crate) bot_tactic: Option<crate::ai::AttackTactic>,
    /// The arena scripts keep a chosen enemy for five seconds (mbrawl.slc PC 3520).
    #[serde(skip)]
    pub(crate) bot_foe: Option<u32>,
    #[serde(skip)]
    pub(crate) bot_foe_hold: f32,
    /// Came within 150 m of that enemy since it was picked.
    pub(crate) bot_foe_near: bool,
    /// Above zero: time left to reach a repair pad. Below: time to fight before trying again.
    #[serde(skip)]
    pub(crate) bot_repair: f32,
    /// The pad picked when it was first hurt, kept through the fights between (mbrawl.slc PC 3509).
    #[serde(skip)]
    pub(crate) bot_pad: Option<Vec3>,
    #[serde(skip)]
    pub(crate) bot_dead_drive: f32,
    #[serde(skip)]
    pub(crate) bot_hang: crate::ai::Hang,
    /// Zero-based aggression row selected in the retail AI editor.
    #[serde(default)]
    pub bot_aggression: Option<i32>,
    #[serde(skip)]
    pub bot_lock_progress: f32,
    // Per mount, in the same order as SimSession::vehicle_weapons.
    #[serde(default, rename = "bot_drop_bursts")]
    pub(crate) bot_weapon_bursts: Vec<f32>,
    pub overturned: bool,
    pub braking: bool,
    /// Steps in a row the service brake has been on, see [`Self::brake_lamps_lit`].
    #[serde(skip)]
    pub(crate) brake_steps: u8,
    /// A scene is driving the player's car, so the pedals are not the player's.
    #[serde(skip)]
    pub(crate) on_route: bool,
    /// The script's `hide` has switched this driver's engine off.
    #[serde(default)]
    pub(crate) hiding: bool,
    pub gear: i8,
    // CAR +0x52c is the controller direction, independent of the gearbox.
    #[serde(default)]
    pub(crate) reverse_direction: bool,
    pub rpm: f32,
    pub speed_mps: f32,
    pub engine_running: bool,
    pub headlights_on: bool,
    pub no2_timer: f32,
    /// Given away to a walker, who waits for the room's word.
    #[serde(skip)]
    pub(crate) promised: bool,
    #[serde(default)]
    pub(crate) special_banks: crate::weapons::SpecialBanks,
    #[serde(default)]
    pub(crate) weapon_selection: crate::weapons::WeaponSelection,
    #[serde(skip)]
    pub(crate) target_age: f32,
    pub skidding: bool,
    #[serde(skip)]
    pub tire_audio: TireAudio,
    pub surface_index: u8,
    pub armor: f32,
    pub internal: f32,
    pub destroyed: bool,
    // Local actor record +0x60. The first eligible observation starts the clock.
    #[serde(skip)]
    wreck_ticks: Option<f64>,
    /// Legacy snapshot field. Melee uses the reservation in `regen`.
    pub respawn_timer: f32,
    pub internal_damage: InternalDamage,
    pub threats: ThreatFlags,
    // Driver retained by a fire patch, distinct from the firing chassis.
    #[serde(default)]
    pub(crate) fire_driver: Option<String>,
    // Earlier Fire-X instances retain their own strict deadlines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    prior_fire_x: Vec<f32>,
    /// Retail DLL 0x101cb0c0 / 0x101cb310: 2.5s per-shield HUD flash countdowns (indexed 0..7).
    #[serde(default)]
    pub shield_flash_timers: [f32; 7],
    /// Continuous cutter damage per second from the equipped WDF.
    pub contact_damage_bonus: f32,
    #[serde(default)]
    ignition_delay: f32,
    #[serde(default)]
    starter_rng: u32,
    #[serde(default)]
    /// Seconds since each CHIP dart hit.
    pub chip_ages: Vec<f32>,
    /// The paint on the player's windscreen: column, row and how much of it has faded.
    #[serde(skip)]
    pub paint_marks: Vec<[u8; 3]>,
    /// Seconds into the 5-second turn of the scope's beam.
    #[serde(default)]
    pub scope_clock: f32,
    /// Seconds the cutters are still heard.
    #[serde(skip)]
    pub cut_noise: f32,
    #[serde(skip)]
    pub wreck_age: f32,
    #[serde(default)]
    magma_fields: Vec<MagmaField>,
    // Earlier HaVIK darts still contribute to +0x37c until each expires.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    prior_havik: Vec<f32>,
    #[serde(default)]
    next_field: u64,
    #[serde(default = "damage_seed", rename = "handgun_rng")]
    damage_rng: u32,
    /// VehicleHit index for this step's fatal driver shot.
    #[serde(skip)]
    pub(crate) headshot_hit: Option<usize>,
    /// What shots and blasts pushed this car with in the last step, for its owner online.
    #[serde(skip)]
    pub(crate) net_push: Vec3,
    /// Another player's car is being replaced on a pad. Only its owner knows `regen`.
    #[serde(skip)]
    pub(crate) remote_regen: bool,
    /// Killed by a contact this step. Holds the other car, or nobody for a wall or a fall.
    #[serde(skip)]
    pub(crate) crash_death: Option<Option<u32>>,
    /// Blown up by the potato, which has already been scored: only the car's own blast is due.
    #[serde(skip)]
    pub(crate) potato_blast: bool,
    /// An arena bot was shot or ejected out of this car and needs a new one.
    #[serde(skip)]
    pub(crate) driver_lost: bool,
    /// Seconds of horn left. A dead driver leans on it for 15 (0x100617bc).
    #[serde(skip)]
    pub horn_time: f32,
    #[serde(skip)]
    pub(crate) engine_failed: bool,
    /// The local player's own build, wherever it ends up. A borrowed car is not.
    #[serde(default)]
    pub own_build: bool,
    /// Another player's garage build, kept to describe the car to others once it changes hands.
    #[serde(skip)]
    pub build_text: Option<std::sync::Arc<str>>,
    /// This is the stock car that its `vdf_file` names, already loaded.
    #[serde(skip)]
    pub(crate) stock_build: bool,
}

/// What a car has suffered, to carry over a lost connection.
#[derive(Clone)]
pub struct CarWounds {
    car: String,
    armor: f32,
    internal: f32,
    internal_damage: InternalDamage,
    threats: ThreatFlags,
    wheel_blown: [bool; 4],
}

pub(crate) const RETAIL_SEED: u32 = 0xacdc_3494; // 0x10274e50

fn damage_seed() -> u32 {
    RETAIL_SEED
}

fn default_carjack() -> bool {
    true // 0x100bd4e7
}

fn unit_damage_scale() -> f32 {
    1.
}

impl VehicleState {
    /// `None` for a wreck: its driver gets a new car anyway.
    pub fn wounds(&self) -> Option<CarWounds> {
        (!self.destroyed).then(|| CarWounds {
            car: self.spec.vdf_file.clone(),
            armor: self.armor,
            internal: self.internal,
            internal_damage: self.internal_damage,
            threats: self.threats.clone(),
            wheel_blown: self.wheel_blown,
        })
    }

    pub fn suffer(&mut self, wounds: CarWounds) {
        if wounds.car == self.spec.vdf_file {
            self.armor = wounds.armor.min(self.armor);
            self.internal = wounds.internal.min(self.internal);
            self.internal_damage = wounds.internal_damage;
            self.threats = wounds.threats;
            self.wheel_blown = wounds.wheel_blown;
        }
    }

    pub(crate) fn hull_center(&self) -> Vec3 {
        self.position + self.rotation * self.spec.bbox_center
    }

    // CAR vtable 0x1022d618 -> 0x1004a1c0 copies H_POV and adds
    // one metre to local Y before the parent transform.
    pub(crate) fn objective_position(&self) -> Vec3 {
        self.position + self.rotation * (self.spec.pov_local + Vec3::Y)
    }

    pub(crate) fn invincible(&self) -> bool {
        self.mission_invincible || self.cheat_invincible || self.match_finished
    }

    pub fn is_regenerating(&self) -> bool {
        self.regen.is_some()
    }

    /// A hidden mission actor can still be queried by the VM, but cannot
    /// drive, acquire targets or take part in combat.
    pub fn is_active(&self) -> bool {
        !self.destroyed && !self.mission_hidden && self.regen.is_none() && !self.remote_regen
    }

    /// Exact retail `CAR::Render` (`0x10055ff3..0x10056098`) regen BDY glow intensity:
    /// ramps `0.0 -> 1.0` over `0.0..0.4 s`, then fades `1.0 -> 0.0` over `0.4..0.8 s`.
    pub fn regen_glow_fraction(&self) -> f32 {
        let Some(req) = self.regen.as_ref() else {
            return 0.0;
        };
        if req.from_ped || req.from_wreck {
            return 0.0;
        }
        if req.age < 0.4 {
            (req.age / 0.4).clamp(0.0, 1.0)
        } else if req.age < 0.8 {
            ((0.8 - req.age) / 0.4).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// 0x1005610b: halfway through a repair the car is gone and only its glow is left.
    pub fn regen_glow_alone(&self) -> bool {
        (self.regen.as_ref()).is_some_and(|r| !r.from_ped && !r.from_wreck && r.age >= 0.4)
    }

    pub(crate) fn seeker_powered(&self) -> bool {
        self.is_active() && self.occupied && self.engine_powered()
    }

    /// What the developers' car readout of 0x10069f90 shows, line by line.
    pub fn telemetry(&self) -> String {
        let (at, front, speed) = (self.position, self.forward(), self.velocity);
        let power = engine_power_watts(&self.spec, self.rpm, self.gear, false);
        let turning = (self.rpm * std::f32::consts::TAU / 60.0).max(1.0);
        format!(
            "Car position: x = {:.4} y = {:.4} z = {:.4}\n\
             Front Vector: x = {:.4} y = {:.4} z = {:.4}\n\
             Velocity:     x = {:.4} y = {:.4} z = {:.4}\n\
             Engine Gear:      {}\n\
             Engine RPM:       {:.4}\n\
             Engine power:     {power:.4}\n\
             Engine torque:    {:.4}",
            at.x,
            at.y,
            at.z,
            front.x,
            front.y,
            front.z,
            speed.x,
            speed.y,
            speed.z,
            self.gear,
            self.rpm,
            power / turning,
        )
    }

    pub(crate) fn engine_powered(&self) -> bool {
        self.engine_running
            && self.internal_damage.engine_multiplier() > 0.
            && self.threats.stall_timer <= 0.
    }

    /// CAR +0x51d (0x1006a4af..0x1006a632). Keep the +0x51c switch
    /// latched across power loss for scripts, replication and restart.
    pub fn headlights_lit(&self) -> bool {
        self.headlights_on && self.engine_powered() && !self.destroyed
    }

    /// 0x1005f610: lit from the second step of the service brake, not by the handbrake or by
    /// reversing. A driver with a dead engine holds the brake fully on (0x1005f963).
    pub fn brake_lamps_lit(&self) -> bool {
        !self.destroyed
            && self.occupied
            // 0x1005f61c
            && self.havik_count() == 0
            && (self.brake_steps > 1 || (self.is_player && !self.engine_powered()))
    }

    // A replacement driver inherits the chassis, not the previous driver's
    // cached route, recovery maneuver or missile lock.
    pub(crate) fn seat_driver(&mut self, player: bool, mission_driver: Option<String>) {
        self.bind_driver(player, mission_driver);
        // USER requests the siren before the starter (0x1009a06b).
        if player && self.spec.has_siren {
            self.request_siren(true, true);
        }
        // PEDO state 20 samples the old driver before attachment. A new
        // occupant requests the ordinary starter (0x10099f20..0x1009a086).
        if !self.engine_running && self.havik_count() == 0 && self.ignition_delay == 0. {
            self.start_engine();
        }
        if self.engine_running {
            self.tire_audio.road_noise = None;
        }
    }

    // A pending PEDO replacement has no engine to start yet.
    pub(crate) fn bind_driver(&mut self, player: bool, mission_driver: Option<String>) {
        self.occupied = true;
        self.is_player = player;
        self.mission_driver = mission_driver;
        self.driver_dead = false;
        self.bot_aggression = None;
        self.bot_path.clear();
        self.bot_portals.clear();
        self.bot_search = None;
        self.bot_path_timer = 0.;
        self.bot_stuck_timer = 0.;
        self.bot_reverse_timer = 0.;
        self.bot_overturned_timer = 0.;
        self.bot_lock_target = None;
        self.bot_seeker = None;
        self.bot_nav_triangle = None;
        self.bot_tactic = None;
        self.bot_lock_progress = 0.;
        self.bot_weapon_bursts.clear();
    }

    pub(crate) fn has_forward_drive(&self) -> bool {
        let damage = &self.internal_damage;
        if self.spec.locomotion == ChassisLocomotion::Wheeled {
            damage.engine_multiplier() > 0. && damage.max_forward_gear() > 0
        } else {
            damage.engine_multiplier() > 0.
        }
    }

    /// Whether this tyre slides. Of other players' cars only the sum is known, so their rear
    /// tyres stand for it.
    pub fn wheel_slides(&self, wheel: usize) -> bool {
        self.wheel_skidding[wheel]
            || (self.skidding && wheel >= 2 && self.wheel_skidding == [false; 4])
    }

    fn update_tire_audio(&mut self, surface: Option<u8>) {
        // 0x10067d74..0x10067e40 tests the stored 3D speed after
        // pass two. Low speed suppresses the aggregate, not the latches.
        let speed = self.velocity.length();
        self.skidding = speed >= 1. && self.wheel_skidding.iter().filter(|&&s| s).count() >= 2;
        // 0x100652ca..0x100654aa. +0x41c is engine +0x68.
        // RoadNoise has no slip test. Retain the last known surface
        // for other consumers, but never play a stale cue on a null tile.
        let surface = surface.filter(|_| self.is_active());
        self.tire_audio = TireAudio {
            skid: surface.filter(|_| self.skidding),
            road_noise: surface.filter(|_| !self.engine_running && speed > 3. && self.grounded),
        };
    }

    /// What others need for this car's tyre smoke, marks and dust: bits 0-3 name the sliding wheels, bit 4 says
    /// that it is in the air.
    pub fn body_id(&self) -> u32 {
        self.body.unwrap_or(self.id)
    }

    pub fn wire_wheels(&self) -> Option<u8> {
        let skids = (0..4).fold(0, |bits, i| bits | (u8::from(self.wheel_skidding[i]) << i));
        Some(skids | (u8::from(!self.grounded) << 4)).filter(|bits| *bits != 0)
    }

    pub(crate) fn apply_remote_wheels(&mut self, bits: u8) {
        self.wheel_skidding = std::array::from_fn(|i| bits & (1 << i) != 0);
        self.skidding = self.velocity.length() >= 1. && (bits & 15).count_ones() >= 2;
        self.grounded = bits & 16 == 0;
        self.prev_wheel_comp = if self.grounded {
            self.spec.rest_droops()
        } else {
            [0.; 4]
        };
    }

    fn unload_wheel(&mut self, i: usize, droop: f32) {
        self.wheel_travel[i] = -droop;
        self.prev_wheel_comp[i] = 0.;
        self.prev_wheel_on_prop[i] = false;
        self.wheel_skidding[i] = false;
    }

    // Prop impacts can happen after integration or between ticks. Drop
    // stale spring history now, without integrating the chassis twice.
    pub(crate) fn refresh_prop_support(&mut self, world: &SimWorld) {
        if !self.prev_wheel_on_prop.contains(&true) {
            return;
        }
        let up = self.up();
        let droops = self.spec.rest_droops();
        for (i, radius) in self.spec.wheel_radii().into_iter().enumerate() {
            if !self.prev_wheel_on_prop[i] {
                continue;
            }
            let hub = self.position + self.rotation * self.spec.wheel_offsets[i];
            let probe = hub - up * (radius + droops[i]);
            let contact = world.wheel_contact(hub - up * (0.8 * radius), probe);
            if contact.height <= probe.y || up.y <= 0.15 {
                self.unload_wheel(i, droops[i]);
            } else {
                self.prev_wheel_on_prop[i] = contact.on_driveable_prop;
            }
        }
        if self.prev_wheel_comp == [0.; 4] {
            self.grounded = false;
            self.air_peak_y = self.position.y;
        }
        self.skidding &= self.wheel_skidding.iter().filter(|&&s| s).count() >= 2;
        if !self.skidding {
            self.tire_audio.skid = None;
        }
        if !self.grounded {
            self.tire_audio.road_noise = None;
        }
    }

    pub(crate) fn reset_wakes(&mut self) {
        self.wheel_wakes = [None; 4];
        self.wake_origins = [None; 4];
    }

    // Player fire is reported as the firing car, NPC fire as its driver.
    pub(crate) fn mission_attack_source(&self) -> &str {
        if self.is_player {
            self.mission_car.as_deref().unwrap_or("USER")
        } else {
            self.mission_actor()
        }
    }

    pub(crate) fn mission_actor(&self) -> &str {
        if self.is_player {
            "USER"
        } else {
            self.mission_driver
                .as_deref()
                .or(self.mission_car.as_deref())
                .unwrap_or(&self.driver_name)
        }
    }

    pub(crate) fn matches_actor(&self, name: &str) -> bool {
        self.driver_name.eq_ignore_ascii_case(name)
            || self
                .mission_car
                .as_deref()
                .is_some_and(|car| car.eq_ignore_ascii_case(name))
            || self
                .mission_driver
                .as_ref()
                .is_some_and(|id| id.eq_ignore_ascii_case(name))
            || (self.is_player && name.eq_ignore_ascii_case("USER"))
            || (self.is_player
                && self.mission_car.is_none()
                && name.eq_ignore_ascii_case("USERcar"))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        id: u32,
        team: i32,
        driver_name: impl Into<String>,
        occupied: bool,
        is_player: bool,
        spec: VehiclePhysicsSpec,
        position: Vec3,
        rotation: Quat,
    ) -> Self {
        let (yaw, pitch, roll) = vehicle_angles(rotation);
        let armor = spec.max_armor;
        let internal = spec.max_internal;
        let rest_droop = spec.rest_droops();
        let grounded = spec.locomotion != ChassisLocomotion::HoverAircraft;
        Self {
            id,
            team,
            paint_dents: Vec::new(),
            paint_generation: 0,
            body: None,
            driver_name: driver_name.into(),
            mission_driver: None,
            driver_dead: false,
            mission_car: None,
            siren_on: spec.has_siren && is_player && occupied,
            siren_active: spec.has_siren && is_player && occupied,
            siren_switch: spec.has_siren,
            horn_down: false,
            carjack_allowed: true,
            mission_hidden: false,
            mission_invincible: false,
            cheat_invincible: false,
            match_finished: false,
            last_input: VehicleInput::default(),
            cheat_stranded: false,
            script_controlled: false,
            damage_scale: 1.,
            ambient: !occupied && !is_player,
            occupied,
            is_player,
            spec,
            position,
            rotation,
            velocity: Vec3::ZERO,
            angular_velocity: Vec3::ZERO,
            yaw,
            pitch,
            roll,
            steer_axis: 0.0,
            steer_angle: 0.0,
            wheel_spin: 0.0,
            wheel_travel: [0.0; 4],
            prev_wheel_comp: rest_droop,
            prev_wheel_on_prop: [false; 4],
            prev_bumper_pen: [0.0; 8],
            #[cfg(test)]
            contact_sample: ContactSample::default(),
            #[cfg(test)]
            pair_steps: None,
            wheel_skidding: [false; 4],
            wheel_blown: [false; 4],
            on_regen_pad: false,
            regen: None,
            paint_steering: PaintSteering::default(),
            grounded,
            body_support_only: false,
            in_water: false,
            wheel_wakes: [None; 4],
            wake_origins: [None; 4],
            air_peak_y: position.y,
            bot_stuck_timer: 0.0,
            bot_reverse_timer: 0.0,
            bot_lane: (0.0, false),
            on_foot: false,
            map_car: None,
            bot_overturned_timer: 0.0,
            bot_path: Vec::new(),
            bot_portals: Vec::new(),
            bot_search: None,
            bot_path_timer: 0.0,
            bot_lock_target: None,
            bot_seeker: None,
            bot_nav_triangle: None,
            bot_tactic: None,
            bot_foe: None,
            bot_foe_hold: 0.,
            bot_foe_near: false,
            bot_repair: 0.,
            bot_pad: None,
            bot_dead_drive: 0.,
            bot_hang: Default::default(),
            bot_aggression: None,
            bot_lock_progress: 0.0,
            bot_weapon_bursts: Vec::new(),
            overturned: (rotation * Vec3::Y).y <= 0.,
            braking: false,
            brake_steps: 0,
            on_route: false,
            hiding: false,
            // 0x1007c3bf initializes the gearbox to neutral.
            gear: 0,
            reverse_direction: false,
            rpm: IDLE_RPM,
            speed_mps: 0.0,
            engine_running: occupied,
            headlights_on: false,
            no2_timer: 0.0,
            promised: false,
            special_banks: Default::default(),
            weapon_selection: Default::default(),
            target_age: 3.,
            skidding: false,
            tire_audio: TireAudio::default(),
            surface_index: 1,
            armor,
            internal,
            destroyed: false,
            wreck_ticks: None,
            respawn_timer: 0.0,
            internal_damage: InternalDamage::default(),
            threats: ThreatFlags::default(),
            chip_ages: Vec::new(),
            paint_marks: Vec::new(),
            cut_noise: 0.,
            scope_clock: 0.,
            wreck_age: 0.,
            magma_fields: Vec::new(),
            prior_havik: Vec::new(),
            next_field: 0,
            damage_rng: damage_seed(),
            headshot_hit: None,
            net_push: Vec3::ZERO,
            remote_regen: false,
            crash_death: None,
            potato_blast: false,
            driver_lost: false,
            horn_time: 0.,
            engine_failed: false,
            own_build: false,
            build_text: None,
            stock_build: false,
            fire_driver: None,
            prior_fire_x: Vec::new(),
            shield_flash_timers: [0.0; 7],
            contact_damage_bonus: 0.0,
            ignition_delay: 0.,
            starter_rng: id,
        }
    }

    pub fn trigger_shield_flash(&mut self, shield_idx: usize) {
        if let Some(t) = self.shield_flash_timers.get_mut(shield_idx) {
            *t = 2.5;
        }
    }

    pub fn forward(&self) -> Vec3 {
        (self.rotation * Vec3::Z).normalize_or(Vec3::Z)
    }

    pub fn right(&self) -> Vec3 {
        (self.rotation * -Vec3::X).normalize_or(-Vec3::X)
    }

    pub fn up(&self) -> Vec3 {
        (self.rotation * Vec3::Y).normalize_or(Vec3::Y)
    }

    // 0x1013b6b0 advances 16 bits per draw. Keep a local stream as
    // with the starter, so unrelated actors cannot change a hit.
    pub(crate) fn handgun_roll(&mut self) -> f32 {
        (retail_draw(&mut self.damage_rng) & 0x7fff) as f32 / 32767.
    }

    // 0x10063293..0x100632f8 consumes a draw even at rounded 0% and 100%.
    fn roll_suspension_damage(&mut self, damage: f32, wheel_hit: bool) {
        if wheel_hit && damage > 3000. {
            let percent = ((damage - 3000.) * 0.015).round_ties_even() as u32;
            if u32::from(retail_draw(&mut self.damage_rng) & 0x7fff) % 100 < percent {
                // 0x1006da9b uses the same four-probe loop as a random
                // component hit, starting at SUSPENSI (index 2).
                self.internal_damage.degrade_bucket(2);
            }
        }
    }

    pub(crate) fn init_controller(&mut self, rng: &mut u32) {
        // 0x10026113..0x10026145 uses a *signed* draw once at construction.
        if self.paint_steering.sign == 0. {
            self.paint_steering.sign = if retail_draw(rng) as i16 > 0 { 1. } else { -1. };
        }
    }

    pub(crate) fn steer_painted(&mut self, input: &mut VehicleInput, dt: f32, rng: &mut u32) {
        if self.is_player
            || !self.occupied
            || !self.is_active()
            || self.threats.paint_control_timer <= 0.
        {
            return;
        }
        // 0x10026d3d..0x10026e09 uses the target axis (+4), bypassing
        // both normal smoothing and keyboard ramping. No overshoot carry.
        let sample = &mut self.paint_steering;
        sample.remaining -= dt;
        if sample.remaining < 0. {
            sample.remaining = 0.4;
            sample.offset = f32::from(retail_draw(rng) & 0x7fff) * sample.sign / 40_000.;
        }
        input.steer = (input.steer + sample.offset).clamp(-1., 1.);
        input.steer_is_analog = true;
    }

    // 0x101a3393 compares elapsed + dt before the shared attachment
    // update. A locked or empty vehicle consumes that dart's one attempt.
    pub(crate) fn tick_chip(&mut self, dt: f32) -> bool {
        let mut crossed = false;
        self.chip_ages.retain_mut(|age| {
            let before = *age;
            *age += dt;
            crossed |= before <= 2.5 && *age > 2.5;
            *age <= 8.
        });
        crossed && self.occupied && !self.destroyed && self.carjack_allowed
    }

    pub(crate) fn paint_hit(&mut self) {
        // AFXP +0x1ac sets +0x388 on every vehicle. Only the local
        // windshield gets splat1.tga and a fresh 512 units (0x1018cc72).
        self.threats.paint_control_timer = 8.;
        if self.is_player {
            // 0x1018cbff: one more splash somewhere on the glass. What had faded stays faded.
            let faded = self.paint_faded();
            if self.threats.paint_blind_timer <= 0. {
                self.paint_marks.clear();
            } else if self.paint_marks.len() >= 160 {
                self.paint_marks.remove(0);
            }
            for mark in &mut self.paint_marks {
                mark[2] = mark[2].saturating_add(faded);
            }
            // The place is for the eye only, so it must not use up the game's random numbers.
            let mut seed = self.position.x.to_bits()
                ^ self.position.z.to_bits().rotate_left(11)
                ^ (self.paint_marks.iter()).fold(0x9e37_79b9, |h: u32, m| {
                    (h ^ u32::from(m[0]) ^ u32::from(m[1]) << 8).wrapping_mul(0x0100_0193)
                });
            let mut draw = || (crate::ai::crt_draw(&mut seed) % 48) as u8;
            self.paint_marks.push([draw(), draw(), 0]);
            self.threats.paint_blind_timer = 10.;
        }
    }

    /// How much the paint on the glass has lost since the last splash (0x100be002): nothing for
    /// five seconds, then one of 256 steps at a time.
    pub fn paint_faded(&self) -> u8 {
        let left = (self.threats.paint_blind_timer * 51.2).round() as i32;
        (256 - left).clamp(0, 255) as u8
    }

    pub(crate) fn tick_paint(&mut self, dt: f32) {
        let t = &mut self.threats;
        t.paint_control_timer = (t.paint_control_timer - dt).max(0.);
        if self.is_player && t.paint_blind_timer > 0. {
            // 0x100bdfda..0x100be0ad truncates whole units, retaining
            // the fractional accumulator across splats.
            const RATE: f32 = 51.2;
            t.paint_fraction += dt * RATE;
            let units = t.paint_fraction.trunc();
            t.paint_fraction -= units;
            let remaining = (t.paint_blind_timer * RATE).round();
            t.paint_blind_timer = (remaining - units).max(0.) / RATE;
        }
    }

    // The bumper flag is only set in the >20 damage branch. It changes
    // the damage split and sound, never the contact impulse.
    pub(crate) fn bumper_hit(&self, point: Vec3) -> bool {
        self.spec.has_front_bumper
            && contact_direction(point - self.position).dot(self.forward()) > 0.832
    }

    // 0x1005c700..0x1005c81a installs a separate weapon on each bumper
    // dummy. Each tries the upward ray first, then the outward ray on
    // a miss (0x101a0fa2..0x101a133c), so each can deal damage once.
    // Gives back the mounts that cut, with the side each is on.
    pub(crate) fn cutter_hits(&self, mut hit: impl FnMut(Vec3, Vec3) -> bool) -> Vec<(Vec3, f32)> {
        let mut hits = Vec::new();
        if !self.spec.has_carbide_cutters || !self.is_active() {
            return hits;
        }
        let forward = self.forward();
        let mut probe = |mount: Vec3, sign: f32| {
            let origin = self.position + self.rotation * mount - forward * 0.2;
            hit(origin, forward * 1.2 + self.up() * 0.7)
                || hit(
                    origin,
                    forward * 1.2 + self.rotation * Vec3::X * (sign * 0.75),
                )
        };
        let mut mounted = false;
        for (name, sign) in [("bumpl", 1.), ("bumpr", -1.)] {
            if let Some((_, mount)) = self
                .spec
                .weapon_hardpoints
                .iter()
                .find(|(n, _)| n.contains(name))
            {
                mounted = true;
                if probe(*mount, sign) {
                    hits.push((*mount, sign));
                }
            }
        }
        if mounted {
            return hits;
        }
        // Model-free chassis have only a single synthetic contact weapon.
        let made_up = [1., -1.].map(|sign| {
            let x = sign * self.spec.half_width * 0.5;
            let mount = Vec3::new(x, self.spec.bbox_center.y, self.spec.bbox_max.z);
            (mount, sign)
        });
        hits.extend(made_up.into_iter().find(|&(at, sign)| probe(at, sign)));
        hits
    }

    pub(crate) fn chassis_corners(&self) -> [Vec3; 8] {
        self.spec
            .scrape_corners()
            .map(|p| self.position + self.rotation * p)
    }

    pub(crate) fn hull_intersection(&self, from: Vec3, delta: Vec3) -> Option<f32> {
        let inv = self.rotation.inverse();
        let (lo, hi) = crate::world::box_interval(
            inv * (from - self.position) - self.spec.bbox_center,
            inv * delta,
            (self.spec.bbox_max - self.spec.bbox_min) * 0.5,
        )?;
        (lo <= 1. && hi >= 0.).then_some(lo.max(0.))
    }

    /// Engine +0x6b drives the loop at 0x1007d238, independently of +0xf0.
    pub fn siren_active(&self) -> bool {
        self.siren_active && self.is_active()
    }

    /// CAR +0xa0e is independent of the engine and script request.
    pub fn siren_switch(&self) -> bool {
        self.siren_switch
    }

    /// What the other players see and hear of this car, as sent online.
    pub fn wire_flags(&self) -> u8 {
        u8::from(self.brake_steps > 1)
            | u8::from(self.headlights_on) << 1
            | u8::from(self.no2_timer > 0.) << 2
            | u8::from(self.siren_active()) << 3
            | u8::from(self.siren_switch()) << 4
            | u8::from(self.siren_on) << 5
            | u8::from(self.horn_time > 0.) << 6
    }

    pub(crate) fn apply_remote_siren_flags(&mut self, flags: u8) {
        let active = (flags & 8) != 0;
        let switch = (flags & 16) != 0;
        let requested = (flags & 32) != 0;
        self.siren_active = active;
        self.siren_switch = switch || active;
        self.siren_on = requested || active;
    }

    // 0x1007c630 remembers the request even with ignition off. Only the
    // running path calls the handle-guarded transition at 0x1007c670.
    pub(crate) fn request_siren(&mut self, on: bool, delayed: bool) {
        self.siren_on = on;
        if self.engine_running {
            self.switch_siren(on, delayed);
        } else {
            self.siren_active = false;
        }
    }

    /// Player police cars start with the siren on.
    pub(crate) fn reset_siren(&mut self) {
        self.siren_switch = self.spec.has_siren;
        self.horn_down = false;
        self.siren_on = self.spec.has_siren && self.is_player && self.occupied;
        self.siren_active = self.siren_on && self.engine_running && self.ignition_delay == 0.;
    }

    fn switch_siren(&mut self, on: bool, delayed: bool) {
        if !self.spec.has_siren {
            return;
        }
        if !delayed {
            self.ignition_delay = 0.;
        } else if on != self.siren_active {
            self.ignition_delay = if on { 0.5 } else { 1. };
        }
        self.siren_active = on;
    }

    // Both ignition and the wreck axis use CRT rand() % 4.
    fn draw_quadrant(state: &mut u32) -> u32 {
        *state = state.wrapping_mul(214013).wrapping_add(2531011);
        (*state >> 16) & 3
    }

    pub(crate) fn start_engine(&mut self) {
        let roll = Self::draw_quadrant(&mut self.starter_rng);
        self.engine_running = roll < 4 - InternalDamage::tier(self.internal_damage.engine) as u32;
        self.ignition_delay = if self.engine_running { 1. } else { 3. };
    }

    /// Every order to a computer driver tries the starter again (0x10024a94).
    pub(crate) fn retry_engine(&mut self) {
        let sits = !self.is_player && self.occupied && !self.destroyed && !self.hiding;
        if sits && !self.engine_running && self.ignition_delay == 0. && self.havik_count() == 0 {
            self.start_engine();
        }
    }

    /// Time remaining before the drivetrain can process another update.
    pub fn ignition_delay(&self) -> f32 {
        self.ignition_delay
    }

    pub(crate) fn tick_attachments(&mut self, dt: f32) {
        self.tick_magma(dt);
        // Retail CAR::vtable+0x198: player car (0x1005f550) restarts only under script control,
        // while base CAR (0x10053be0) restarts whenever scripted OR occupied by a driver/bot.
        if self.tick_havik(dt)
            && (self.script_controlled || (!self.is_player && self.occupied))
            && !self.engine_running
            && self.ignition_delay == 0.
        {
            self.start_engine();
        }
        // 0x10186f77..0x10186fb2 removes the active type-4 burn.
        let previous = self.prior_fire_x.len();
        self.prior_fire_x
            .retain_mut(|timer| !tick_strict(timer, dt));
        if tick_strict(&mut self.threats.fire_x_timer, dt) || previous != self.prior_fire_x.len() {
            self.clear_burn();
        }
    }

    pub(crate) fn attach_havik(&mut self) {
        // 0x100bf6ab calls the ordinary ignition toggle only if running.
        // Its starter delay gate at 0x1007d7e7 still applies.
        let previous = std::mem::replace(&mut self.threats.stall_timer, 8.);
        if previous > 0. {
            self.prior_havik.push(previous);
        } else {
            self.prior_havik.clear();
        }
        if self.ignition_delay == 0. {
            self.engine_running = false;
        }
    }

    /// What the darts stuck to this car sound like (0x101b0bc0), its cutters and its burning wreck.
    pub fn dart_sounds(&self) -> impl Iterator<Item = &'static str> {
        let alive = !self.destroyed;
        [
            // 0x10083de0 gives the fire of a wreck 20 seconds.
            (self.destroyed && !self.mission_hidden && self.wreck_age < 20.)
                .then_some("vfirblaz.wav"),
            (self.cut_noise > 0.).then_some("wcarbcut.wav"),
            (alive && !self.chip_ages.is_empty()).then_some("chiphiss.wav"),
            (alive && self.havik_count() > 0).then_some("wkarhav2.wav"),
            (alive && self.threats.magma_beacon_timer > 0.).then_some("magping.wav"),
        ]
        .into_iter()
        .flatten()
    }

    pub(crate) fn havik_count(&self) -> usize {
        self.prior_havik.len() + usize::from(self.threats.stall_timer > 0.)
    }

    pub(crate) fn tick_havik(&mut self, dt: f32) -> bool {
        let attached = self.havik_count() != 0;
        self.prior_havik.retain_mut(|timer| !tick_strict(timer, dt));
        tick_strict(&mut self.threats.stall_timer, dt);
        attached && self.havik_count() == 0
    }

    pub(crate) fn attach_magma(&mut self, position: Vec3) {
        // 0x101b0fa6..0x101b103b converts the hit into BDY space.
        // Each dart creates its own AFXM, even on the same host.
        if self.threats.magma_beacon_timer <= 0. {
            self.magma_fields.clear();
        }
        self.next_field += 1;
        self.magma_fields.push(MagmaField {
            registration: None,
            id: self.next_field,
            local: self.rotation.inverse() * (position - self.position),
            age: 0.,
        });
        self.threats.magma_beacon_timer = 8.;
    }

    /// Takes over a dart that only the car's owner and the shooter saw land.
    pub(crate) fn sync_magma(&mut self, left: f32) {
        // Our own copy is younger than the owner's by the time a report takes to travel.
        if left <= self.threats.magma_beacon_timer + 0.75 {
            return;
        }
        self.attach_magma(self.position);
        self.threats.magma_beacon_timer = left;
        if let Some(field) = self.magma_fields.last_mut() {
            field.age = 8. - left;
        }
    }

    /// Seconds left on the newest HaVIK and CHIP darts.
    pub(crate) fn darts_left(&self) -> Option<[f32; 2]> {
        let chip = self.chip_ages.iter().map(|age| 8. - age).fold(0., f32::max);
        Some([self.threats.stall_timer.max(0.), chip]).filter(|l| *l != [0., 0.])
    }

    pub(crate) fn sync_darts(
        &mut self,
        [havik, chip]: [f32; 2],
        events: &mut Vec<crate::SimEvent>,
    ) {
        use crate::weapons::WeaponClass::{KarpoonChip, KarpoonHavik};
        let [own_havik, own_chip] = self.darts_left().unwrap_or_default();
        let position = self.position;
        if havik > own_havik + 0.75 {
            self.attach_havik();
            self.threats.stall_timer = havik;
            let class = KarpoonHavik;
            events.push(crate::SimEvent::KarpoonHit { class, position });
        }
        if chip > own_chip + 0.75 {
            self.chip_ages.push(8. - chip);
            let class = KarpoonChip;
            events.push(crate::SimEvent::KarpoonHit { class, position });
        }
    }

    pub(crate) fn register_magma(&mut self, next: &mut u64) {
        for field in &mut self.magma_fields {
            if field.registration.is_none() {
                field.registration = Some(*next);
                *next += 1;
            }
        }
    }

    /// The MaGMA darts in this car: id, age and place.
    pub fn magma_darts(&self) -> impl Iterator<Item = (u64, f32, Vec3)> + '_ {
        self.magma_fields
            .iter()
            .map(|f| (f.id, f.age, self.position + self.rotation * f.local))
    }

    pub(crate) fn beacons(&self) -> impl Iterator<Item = (u64, Vec3)> + '_ {
        self.registered_beacons().map(|(_, id, p)| (id, p))
    }

    pub(crate) fn registered_beacons(&self) -> impl Iterator<Item = (u64, u64, Vec3)> + '_ {
        // Timer-only snapshots predate the list. Standalone attachments
        // are newest until a session assigns their registration order.
        let legacy = self
            .magma_fields
            .is_empty()
            .then_some((0, 0, self.position));
        self.magma_fields
            .iter()
            .map(|f| {
                (
                    f.registration.unwrap_or(u64::MAX),
                    f.id,
                    self.position + self.rotation * f.local,
                )
            })
            .chain(legacy)
            .filter(|_| self.threats.magma_beacon_timer > 0.)
    }

    pub(crate) fn tick_magma(&mut self, dt: f32) {
        // 0x101b0bf6..0x101b0c29, 0x101b5ee5. Retiring the oldest
        // field invalidates only its own lock. The HUD shows the last.
        tick_strict(&mut self.threats.magma_beacon_timer, dt);
        if !self.magma_fields.is_empty() {
            self.magma_fields.retain_mut(|f| {
                f.age += dt;
                f.age <= 8. && self.threats.magma_beacon_timer > 0.
            });
            if self.magma_fields.is_empty() {
                self.threats.magma_beacon_timer = 0.;
            }
        }
    }

    pub(crate) fn deploy_fire_x(&mut self) {
        // Each activation constructs a separate object (0x101c5afc..5b6e).
        let previous = std::mem::replace(&mut self.threats.fire_x_timer, 0.5);
        if previous > 0. && previous != 0.5 {
            self.prior_fire_x.push(previous);
        }
    }

    pub(crate) fn clear_threats(&mut self) {
        self.prior_fire_x.clear();
        self.threats = ThreatFlags::default();
        self.chip_ages.clear();
        self.prior_havik.clear();
        self.magma_fields.clear();
        self.fire_driver = None;
    }

    pub fn speed_mph(&self) -> f32 {
        self.speed_mps * 2.236_936_3
    }

    /// What the instruments show: falling counts too (0x10100d51).
    pub fn shown_mph(&self) -> f32 {
        self.velocity.length() * 2.236_936_3
    }

    pub fn condition_fraction(&self) -> f32 {
        let total = (self.spec.max_armor + self.spec.max_internal).max(1.0);
        ((self.armor + self.internal) / total).clamp(0.0, 1.0)
    }

    /// Type 5 smoke from a living CAR (0x1006190d, 0x10198300).
    /// Use the combined pools before rounding to a HUD percentage. Zero
    /// is a valid black puff, distinct from an emitter that did not tick.
    pub fn damage_smoke_gray(&self, particle_detail: f32) -> Option<u8> {
        if self.destroyed || self.mission_hidden || self.spec.is_bunker() {
            return None;
        }
        let current = f64::from(self.armor) + f64::from(self.internal);
        let maximum = f64::from(self.spec.max_armor) + f64::from(self.spec.max_internal);
        let percent = current * 100. / maximum;
        (particle_detail > 0.01 && percent > 0. && percent < 50.)
            .then(|| (percent / 50. * 255.) as u8)
    }

    // 0x1007925b checks the final argument. Keep raw impact damage,
    // network packets and explicit destruction on apply_damage.
    pub(crate) fn apply_actor_damage(&mut self, amount: f32, seed: u32) -> bool {
        self.apply_damage(amount * self.damage_scale, seed)
    }

    pub(crate) fn dent(&mut self, point: Vec3, normal: Vec3) {
        if !self.is_active() || self.spec.is_bunker() || !point.is_finite() {
            return;
        }
        let inverse = self.rotation.conjugate();
        if let Some(local_normal) = (inverse * normal).try_normalize() {
            self.paint_dents.push(PaintDentHit {
                local_point: inverse * (point - self.position),
                local_normal,
                intensity: 1.,
                bend: 0.,
            });
        }
    }

    /// A dent that also bends the body (0x100632fd, 0x101d1772).
    pub(crate) fn crush(&mut self, point: Vec3, normal: Vec3, damage: f32) {
        let before = self.paint_dents.len();
        self.dent(point, normal);
        for hit in &mut self.paint_dents[before..] {
            hit.bend = (damage / 3000.).clamp(0., 1.);
        }
    }

    pub fn apply_damage(&mut self, amount: f32, _seed: u32) -> bool {
        if self.destroyed
            || self.regen.is_some()
            || self.invincible()
            || !amount.is_finite()
            || amount <= 0.0
        {
            return false;
        }
        let prev_internal = self.internal;
        // 0x10079358 and 0x1006db70 subtract the scalar overflow
        // without clamping. Overkill crosses signed bands before death.
        if amount <= self.armor {
            self.armor -= amount;
            // Both branches converge at the internal check (0x100794b4).
            if self.internal <= 0. {
                self.destroy();
                return true;
            }
            return false;
        }
        self.internal -= amount - self.armor;
        self.armor = 0.;
        // Exact i82sim.dll 0x100793a2: 40 buckets of 2.5% internal HP, 25% roll per bucket crossed
        if self.internal < prev_internal {
            let max_i = self.spec.max_internal.max(1.0);
            let bucket = |hp: f32| (f64::from(hp) * 10_000. / f64::from(max_i)) as i32 / 250;
            let prev_bucket = bucket(prev_internal);
            let next_bucket = bucket(self.internal);
            // 0x10079447..0x100794ad takes one draw per crossed band
            // and a second draw only on success, from the damage stream.
            for _ in next_bucket..prev_bucket {
                if retail_draw(&mut self.damage_rng) & 0x7fff < 8192 {
                    let roll = retail_draw(&mut self.damage_rng) & 0x7fff;
                    let index = (f32::from(roll) / 8192.).round_ties_even() as u32;
                    self.internal_damage.degrade_bucket(index);
                }
            }
        }
        if self.internal <= 0.0 {
            self.destroy();
            return true;
        }
        false
    }

    // Hot Potato calls the destruction slot directly (0x10088b84).
    pub(crate) fn destroy(&mut self) {
        if self.destroyed {
            return;
        }
        self.mark_wreck();
        if self.spec.locomotion == ChassisLocomotion::Wheeled {
            // 0x10069770..0x1006986b. Preserve horizontal momentum, replace
            // spin, and cap the resulting vertical velocity only from above.
            // Keep launch draws independent of ignition and damage rolls.
            let mut axis_seed = self.id ^ self.damage_rng;
            let axis = Self::draw_quadrant(&mut axis_seed);
            let mut launch_rng = self.damage_rng;
            let mut draw = || f32::from(retail_draw(&mut launch_rng) & 0x7fff) / 65535.;
            let spin = (2. + 2. * draw()) * std::f32::consts::FRAC_PI_8;
            self.velocity.y = (self.velocity.y + (6. + 6. * draw())).min(20.);
            self.angular_velocity = Vec3::new(
                if axis & 2 == 0 { spin } else { -spin },
                0.,
                if axis & 1 == 0 { spin } else { -spin } * 0.5,
            );
        }
    }

    // Replication already carries the owner's launch velocity. The status
    // list and attached darts outlive the wreck transition.
    pub(crate) fn mark_wreck(&mut self) {
        self.destroyed = true;
        self.engine_running = false;
        self.grounded = false;
        self.skidding = false;
        self.braking = false;
        self.reset_wakes();
        for (i, droop) in self.spec.rest_droops().into_iter().enumerate() {
            self.unload_wheel(i, droop);
        }
        self.tire_audio = TireAudio::default();
        // 0x1006838e -> 0x1007d9a0 resets engine +0x40 and +0x3c.
        self.no2_timer = 0.;
        // 0x10186f1b..38 retires FIRX before it can remove type 4.
        self.threats.fire_x_timer = 0.;
        self.prior_fire_x.clear();
    }

    pub(crate) fn wreck_expired(&mut self, dt: f32, carrying: bool) -> bool {
        // 0x10030594..0x10030701. A held objective skips the comparison,
        // but does not reset a timestamp already recorded.
        if !self.destroyed || self.occupied || self.regen.is_some() {
            return false;
        }
        if let Some(ticks) = &mut self.wreck_ticks {
            *ticks += if dt == crate::FIXED_DT {
                1.
            } else {
                f64::from(dt) * 80.
            };
            return !carrying && *ticks > 30. * 80.;
        }
        if !carrying {
            self.wreck_ticks = Some(0.);
        }
        false
    }

    // 0x10060b3d starts a metre above support and aligns the heading with the ground normal.
    fn seat(&self, world: &SimWorld, at: Vec3, heading: Quat) -> (Vec3, Quat) {
        let ground = world.sample_ground(at);
        let mut forward = heading * Vec3::Z;
        if ground.normal.y > 1e-5 {
            forward.y = -ground.normal.dot(forward.with_y(0.)) / ground.normal.y;
        }
        let forward = forward.normalize_or(Vec3::Z);
        let right = ground.normal.cross(forward).normalize_or(Vec3::X);
        let rot = Quat::from_mat3(&Mat3::from_cols(right, forward.cross(right), forward));
        let mut pos = at.with_y(ground.height + 1.);
        // 0x10060ddb..0x10060f25 subtracts the smallest of four
        // (uncompressed tire base +0x21c) - (support height +0x174).
        let up = rot * Vec3::Y;
        let droops = self.spec.rest_droops();
        let mut clearance = f32::INFINITY;
        for (i, r) in self.spec.wheel_radii().into_iter().enumerate() {
            let hub = pos + rot * self.spec.wheel_offsets[i];
            let base = hub - up * r;
            let support = world.wheel_contact(base + up * (0.2 * r), hub - up * (r + droops[i]));
            clearance = clearance.min(base.y - support.height);
        }
        pos.y -= clearance;
        (pos, rot)
    }

    /// A script's teleport (0x10010830): the pose and speed change, the car's state does not.
    pub(crate) fn teleport(&mut self, world: &SimWorld, at: Vec3, yaw: f32, speed: f32) {
        let heading = Quat::from_rotation_y(yaw);
        let (pos, rot) = if self.spec.locomotion == ChassisLocomotion::HoverAircraft {
            let floor = world.sample_ground(at).height + 0.15;
            (at.with_y(at.y.max(floor)), heading)
        } else {
            self.seat(world, at, heading)
        };
        (self.yaw, self.pitch, self.roll) = vehicle_angles(rot);
        self.position = pos;
        self.rotation = rot;
        self.velocity = rot * Vec3::Z * speed;
        self.angular_velocity = Vec3::ZERO;
        self.prev_wheel_comp = self.spec.rest_droops();
        self.bot_path.clear();
        self.bot_path_timer = 0.;
        self.bot_reverse_timer = 0.;
        self.bot_stuck_timer = 0.;
        self.air_peak_y = pos.y;
        self.reset_wakes();
    }

    // 0x10034f0b passes zero forward speed.
    pub(crate) fn regenerate(&mut self, world: &SimWorld, spawn: &crate::world::SpawnPoint) {
        let (pos, rot) = self.seat(world, spawn.position, spawn.rotation);
        self.reset_at(pos, rot);
        // 0x10034ff7 rebinds the surviving PEDO to an empty replacement
        // before state 20. The new engine starts from neutral (+0x48 = 1).
        self.gear = 0;
        self.engine_running = false;
        if self.occupied {
            self.start_engine();
        }
    }

    // 0x10035820 builds a fresh VHCL. A pose reset alone (e.g. a
    // scripted teleport) must not refill weapons or change selection.
    pub(crate) fn reset_replacement_state(
        &mut self,
        weapons: &mut [crate::weapons::WeaponSlot],
        specials: &mut [crate::weapons::WeaponSlot],
        now: f64,
    ) {
        // A new car, not the one from the map that was wrecked.
        self.map_car = None;
        self.paint_generation = self.paint_generation.wrapping_add(1);
        self.paint_dents.clear();
        self.weapon_selection = Default::default();
        self.special_banks = Default::default();
        for slot in weapons.iter_mut().chain(specials.iter_mut()) {
            slot.ammo = slot.max_ammo;
            slot.cooldown = 0.;
            slot.recharge_accum = 0.;
            slot.turret_yaw = 0.;
            slot.turret_pitch = 0.;
        }
        // A new -1 stamp is relative to the session clock (0x101c4f47).
        self.special_banks.update(specials, now, 0.);
        self.target_age = 3.;
        self.reset_siren();
        self.headlights_on = false;
        self.shield_flash_timers.fill(0.);
        self.bot_path.clear();
        self.bot_portals.clear();
        self.bot_search = None;
        self.bot_path_timer = 0.;
        self.bot_lock_target = None;
        self.bot_seeker = None;
        self.bot_nav_triangle = None;
        self.bot_tactic = None;
        self.bot_lock_progress = 0.;
        self.bot_weapon_bursts.clear();
    }

    /// Lifts the car to another place, facing `toward`, with all its damage.
    pub(crate) fn put_down(&mut self, pos: Vec3, toward: Vec3) {
        let damage = (
            self.armor,
            self.internal,
            self.internal_damage,
            self.wheel_blown,
        );
        let way = toward - pos;
        self.reset_at(pos, Quat::from_rotation_y(way.x.atan2(way.z)));
        (
            self.armor,
            self.internal,
            self.internal_damage,
            self.wheel_blown,
        ) = damage;
        self.bot_path.clear();
        self.bot_path_timer = 0.;
    }

    pub fn reset_at(&mut self, pos: Vec3, rot: Quat) {
        self.horn_time = 0.;
        let (yaw, pitch, roll) = vehicle_angles(rot);
        self.position = pos;
        self.rotation = rot;
        self.velocity = Vec3::ZERO;
        self.angular_velocity = Vec3::ZERO;
        self.yaw = yaw;
        self.pitch = pitch;
        self.roll = roll;
        self.steer_axis = 0.0;
        self.steer_angle = 0.0;
        self.prev_wheel_comp = self.spec.rest_droops();
        self.grounded = self.spec.locomotion != ChassisLocomotion::HoverAircraft;
        self.body_support_only = false;
        self.skidding = false;
        self.tire_audio = TireAudio::default();
        self.in_water = false;
        self.reset_wakes();
        self.braking = false;
        self.wheel_travel = [0.0; 4];
        self.wheel_spin = 0.0;
        self.no2_timer = 0.0;
        self.prev_wheel_on_prop = [false; 4];
        self.prev_bumper_pen = [0.0; 8];
        self.wheel_skidding = [false; 4];
        self.wheel_blown = [false; 4];
        self.on_regen_pad = false;
        if self.regen.take().is_some() || self.wreck_ticks.is_some() {
            self.mission_hidden = false;
        }
        self.wreck_ticks = None;
        self.paint_steering = PaintSteering::default();
        self.air_peak_y = pos.y;
        self.bot_stuck_timer = 0.0;
        self.bot_reverse_timer = 0.0;
        self.bot_overturned_timer = 0.0;
        self.speed_mps = 0.0;
        self.gear = 1;
        self.reverse_direction = false;
        self.rpm = IDLE_RPM;
        self.armor = self.spec.max_armor;
        self.internal = self.spec.max_internal;
        self.internal_damage = InternalDamage::default();
        self.clear_threats();
        self.headshot_hit = None;
        self.destroyed = false;
        self.overturned = self.up().y <= 0.;
        self.respawn_timer = 0.0;
        self.engine_running = self.occupied;
        self.ignition_delay = 0.;
    }

    /// A retail session load constructs a new status pool before importing
    /// actors (0x100f0c49 -> 0x100ce687 -> 0x10078d27). Drop the old live
    /// burn only. Wreck timers and independently restored patches are
    /// separate, and ordinary simulation snapshots keep active burns.
    pub fn reset_retail_burn_status(&mut self) {
        if !self.destroyed {
            self.clear_burn();
            self.threats.clear_acid();
        }
    }

    fn clear_burn(&mut self) {
        self.threats.fire_timer = 0.0;
        self.threats.fire_rate_mult = 0.0;
        self.threats.fire_owner = None;
        self.threats.fire_order = None;
        self.fire_driver = None;
    }

    // Only report contact here. The multiplayer manager replaces the
    // actor, independently of the old car's fade (0x100610a0).
    pub(crate) fn enter_regen_pad(&mut self, world: &SimWorld) -> bool {
        let inside = self.is_active() && !world.regen_pads.is_empty() && {
            let (min, max) = self.spec.contact_bounds();
            let (local, radius) = crate::world::pad_sphere(min, max);
            world.touches_regen_pad(self.position + self.rotation * local, radius)
        };
        let entered = inside && !self.on_regen_pad;
        self.on_regen_pad = inside;
        entered
    }

    pub fn flip_upright(&mut self) {
        self.orient_upright();
        self.position.y += 1.2;
        self.velocity.y = 4.0;
    }

    // Half a millimetre accommodates world-coordinate rounding.
    const ROOF_MARGIN: f32 = 0.0005;

    // Constrain vertical motion only, so a closing leaf cannot snag a car.
    fn lower_roof(&mut self, drop: f32) {
        if drop > 0. {
            self.position.y -= drop + Self::ROOF_MARGIN;
            self.velocity.y = self.velocity.y.min(0.);
        }
    }

    pub(crate) fn resolve_roof(&mut self, world: &SimWorld) {
        let up_y = self.up().y;
        if up_y > 0.5 {
            let (drop, _) = world.roof_limits(
                self.position,
                self.rotation,
                self.spec.bbox_min,
                self.spec.bbox_max - Vec3::Y * self.spec.top_cut,
                None,
            );
            // A loaded chassis can sink into the deck during a hard
            // landing. If the surface reaches the lower half of the hull
            // it is not a shallow contact on the underside of a ceiling.
            if drop * up_y < self.spec.half_height - self.spec.top_cut * 0.5 {
                self.lower_roof(drop);
            }
        }
    }

    // Test the proposed pose before changing orientation or spring history.
    // A blocked bot keeps its elapsed timer and retries on the next tick.
    pub(crate) fn recover_upright(&mut self, world: &SimWorld) {
        let rotation = Quat::from_rotation_y(self.yaw);
        let lo = self.spec.bbox_min;
        let hi = self.spec.bbox_max;
        let center = self.hull_center();
        let (drop, mut floor) = world.roof_limits(self.position, rotation, lo, hi, Some(center.y));
        if drop > 0. {
            for (x, z) in [
                (lo.x, lo.z),
                (lo.x, hi.z),
                (hi.x, lo.z),
                (hi.x, hi.z),
                (0., 0.),
            ] {
                let p = self.position + rotation * Vec3::new(x, 0., z);
                floor = floor.max(world.terrain.sample_height(p.x, p.z).unwrap_or_default());
            }
            if self.position.y - (drop + Self::ROOF_MARGIN) + lo.y < floor {
                return;
            }
        }
        self.orient_upright();
        self.lower_roof(drop);
        self.bot_overturned_timer = 0.;
    }

    // A resting roof already holds the origin above the ground. Reserve
    // the upward push for a manual flip and let gravity settle the bot.
    fn orient_upright(&mut self) {
        self.overturned = false;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.angular_velocity = Vec3::ZERO;
        self.prev_bumper_pen = [0.; 8];
        self.rotation = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, 0.0, 0.0);
    }
}

#[cfg(test)]
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct ContactSample {
    pub input: VehicleInput,
    pub wheel_n: f32,
    loads: [f32; 4],
    pub friction: [f32; 4],
    pub brakes: [f32; 4],
    pub axle_drive: f32,
    pub roof_n: f32,
    pub uncorrected_depth: f32,
    // Intended pair displacement before snapping either coordinate to f32.
    pub pair_translation: glam::DVec3,
}

#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct PairStep {
    pub other: u32,
    pub supported: bool,
    pub requested: glam::DVec3,
    pub nearest: glam::DVec3,
    pub stored: glam::DVec3,
}

pub struct VehicleStepEvents {
    pub regen_started: bool,
    pub wall_impact_speed: f32,
    /// What a loud enough contact struck, where, and its damage.
    pub(crate) contact: Option<(Option<u32>, Vec3, f32)>,
    /// Damage of a hard landing, and the place and ground of its deepest contact.
    pub(crate) landing: Option<(f32, Vec3, u8)>,
    pub(crate) structure_hit: Option<(u32, f32, Vec3)>,
    pub surface_damage: f32,
    pub burned_out: bool,
    /// Source of the lethal status tick, including the final tick before expiry.
    pub burn_attacker: Option<u32>,
    pub chip_ejection: bool,
    pub trans_grind: bool,
    pub suspension_clunk: bool,
    /// Retail brake damage cue level, zero when the latch is clear.
    pub brake_noise: u8,
}

pub(crate) fn engine_power_watts(
    spec: &VehiclePhysicsSpec,
    rpm: f32,
    gear: i8,
    burnout_active: bool,
) -> f32 {
    let p_max = spec.engine_power * WATTS_PER_HP;
    let p = if gear < 0 {
        if rpm > 3500.0 {
            let d = rpm - 3500.0;
            p_max - d * d * (p_max / 2_250_000.0)
        } else {
            p_max
        }
    } else if burnout_active || rpm > 5000.0 {
        let d = rpm - 5000.0;
        let coeff = if rpm < 5000.0 { -1.0e-9 } else { -5.0e-10 };
        // 0x1007d5ac..0x1007d61a only floors negative power.
        // Tire load and the grade factor limit the actual hill-start force.
        p_max * (1.0 + coeff * d * d * d)
    } else {
        p_max
    };
    p.max(0.0)
}

fn resolve_pill_world_collision(
    pos: Vec3,
    rot: Quat,
    spec: &VehiclePhysicsSpec,
    world: &SimWorld,
) -> Option<(crate::world::CollisionHit, Vec3, Option<u32>)> {
    // Use true 3D chassis orientation so nose/tail collision spheres follow pitch & roll on ramps
    let fwd = rot * Vec3::Z;
    let right = rot * Vec3::X;
    // Shift pill spine by bbox_center so asymmetric trailers (cxmilkn -3.19m, cmcargon -2.16m) align!
    let center = pos + fwd * spec.bbox_center.z + right * spec.bbox_center.x;
    let radius = spec.half_width;
    // Retail tests the hull box, whose underside clears low slabs and kerbs: a live car
    // drove over 0.42 m and stopped at 0.60 m.
    let (lo, hi) = spec.contact_bounds();
    let underside = lo.y;
    let clearance = crate::world::Clearance {
        mesh: underside,
        solid_box: underside,
        hull_top: Some(hi.y),
    };
    let half_height = spec.half_height - spec.top_cut * 0.5;
    let nose_tail = (spec.half_length - radius).max(0.5);
    // max_by keeps the last equal maximum. On a flush side scrape prefer
    // the midpoint, or equal penetration along an entire wall creates an
    // artificial tail strike and turns the nose into the next panel.
    let samples: &[f32] = if spec.half_length > 3.4 {
        &[1.0, -1.0, 0.5, -0.5, 0.0]
    } else {
        &[1.0, -1.0, 0.0]
    };

    // The normal, lever and displacement must all describe the same
    // contact. Averaging normals from opposing walls can even reverse it.
    samples
        .iter()
        .filter_map(|&fraction| {
            let sample = center + fwd * (fraction * nose_tail);
            let (hit, prop) = world.wall_hit(sample, radius, half_height, clearance)?;
            // A low slab between this end and the middle of the car is already under the
            // hull (the car came down on it). Obeying it pins the car there for good.
            if fraction * hit.normal.dot(fwd) > 0.8 * fraction.abs()
                && [0., 0.25, 0.5, 0.75].iter().any(|t| {
                    let under = center + fwd * (fraction * nose_tail * t);
                    world.inside_solid(under + Vec3::Y * underside)
                })
            {
                return None;
            }
            let point = sample - hit.normal * radius;
            Some((hit, point, prop))
        })
        .max_by(|(a, ..), (b, ..)| {
            a.push_out
                .length_squared()
                .total_cmp(&b.push_out.length_squared())
        })
}

fn step_hover(v: &mut VehicleState, world: &SimWorld, powered: bool, climb: bool, dt: f32) {
    let heli = v.spec.cdf_file.eq_ignore_ascii_case("chelicop1.cdf");
    let hover = if heli { 3.5 } else { 3.0 };
    let mut floor = f32::NEG_INFINITY;
    let mut ceiling = f32::INFINITY;
    let min = v.spec.bbox_min;
    let max = v.spec.bbox_max;
    // Sample the footprint, including bank and pitch. The centre catches
    // small pads and the outer points prevent a wing clipping a bridge.
    for (x, z) in [
        (0.0, 0.0),
        (min.x, min.z),
        (min.x, max.z),
        (max.x, min.z),
        (max.x, max.z),
    ] {
        let lower = v.rotation * Vec3::new(x, min.y, z);
        let upper = v.rotation * Vec3::new(x, max.y, z);
        let (below, above) = world.flight_limits(v.position + lower, v.position.y + upper.y);
        floor = floor.max(below - lower.y);
        ceiling = ceiling.min(above - upper.y - 0.05);
    }
    // Follow the centre height smoothly. A sudden drop-off must never
    // teleport the craft down to its nominal 42 m service ceiling.
    let ground = world.sample_ground_below(v.position, v.position.y + 0.35);
    v.surface_index = ground.surface_index;
    let base = if world.water_level > 0.01 {
        ground.height.max(world.water_level)
    } else {
        ground.height
    };
    let target = if !powered {
        floor
    } else if climb {
        base + 42.0
    } else {
        base + hover
    };
    let target = target
        .max(floor + if powered { 0.4 } else { 0.0 })
        .min(ceiling);
    let rate = ((target - v.position.y) * 3.0).clamp(-12.0, 14.0);
    v.velocity.y += (rate - v.velocity.y) * (10.0 * dt).min(1.0);
    let next = v.position.y + v.velocity.y * dt;
    v.position.y = next.clamp(floor, ceiling.max(floor));
    if next != v.position.y {
        v.velocity.y = 0.0;
    }
    v.grounded = !powered && v.position.y <= floor + 0.03;
}

// Playable controls for the disc's scripted actors. They share damage,
// collision, weapon and HUD state, but have no tire contact forces.
fn step_special_chassis(
    v: &mut VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    dt: f32,
    starting: bool,
    ev: &mut VehicleStepEvents,
) {
    let (top_speed, turn_rate, accel) = match v.spec.locomotion {
        ChassisLocomotion::HoverAircraft
            if v.spec.cdf_file.eq_ignore_ascii_case("chelicop1.cdf") =>
        {
            (48.0, 1.85, 19.0)
        }
        ChassisLocomotion::HoverAircraft => (55.0, 2.35, 23.0),
        ChassisLocomotion::GiantRobot => (24.0, 1.55, 12.0),
        ChassisLocomotion::TurretBunker => (0.0, 1.8, 0.0),
        ChassisLocomotion::Wheeled => unreachable!(),
    };
    let flying = v.spec.locomotion == ChassisLocomotion::HoverAircraft;
    let anchored = v.spec.locomotion == ChassisLocomotion::TurretBunker;
    let powered = !v.destroyed
        && v.engine_running
        && v.threats.stall_timer <= 0.0
        && v.internal_damage.engine_multiplier() > 0.;
    let controlled = powered && v.occupied && !starting;
    let steer = if controlled || (anchored && v.occupied && v.engine_running && !v.destroyed) {
        input.steer.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    v.steer_axis += (steer - v.steer_axis) * (10.0 * dt).min(1.0);
    // Bunker_Object 0x10050b3c..0x10050c23: cap normalized slew
    // after measuring its magnitude. The port exposes yaw only.
    let slew = if starting || (anchored && !controlled) {
        0.
    } else if anchored {
        let cap = v.internal_damage.engine_multiplier();
        v.steer_axis.clamp(-cap, cap)
    } else {
        v.steer_axis
    };
    v.angular_velocity = Vec3::Y * (-turn_rate * slew);
    let yaw = Quat::from_rotation_y(v.yaw + v.angular_velocity.y * dt);
    let forward = yaw * Vec3::Z;
    v.yaw = heading_angle(forward.x, forward.z);
    let pedal = if controlled && !anchored && (flying || !input.handbrake) {
        (input.throttle - input.brake).clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let desired = forward * (pedal * top_speed);
    let horizontal = v.velocity.with_y(0.0);
    let acceleration = ((desired - horizontal) * 3.0).clamp_length_max(accel);
    if flying {
        let ease = (6.0 * dt).min(1.0);
        v.pitch += (0.16 * acceleration.dot(forward) / accel - v.pitch) * ease;
        v.roll += (0.32 * v.steer_axis * (horizontal.length() / 18.0).min(1.0) - v.roll) * ease;
    } else {
        v.pitch = 0.0;
        v.roll = 0.0;
    }
    v.rotation = Quat::from_euler(glam::EulerRot::YXZ, v.yaw, v.pitch, v.roll);
    v.overturned = false;
    v.steer_angle = 0.0;
    v.skidding = false;
    v.wheel_skidding = [false; 4];
    v.wheel_travel = [0.0; 4];
    v.braking = !anchored && (pedal < 0.0 || (!flying && input.handbrake));
    v.brake_steps = if v.braking { 2 } else { 0 };
    v.in_water = false;
    if anchored {
        v.velocity = Vec3::ZERO;
    } else {
        v.velocity += acceleration * dt;
        v.position.x = (v.position.x + v.velocity.x * dt).clamp(32.0, 4064.0);
        v.position.z = (v.position.z + v.velocity.z * dt).clamp(32.0, 4064.0);
    }
    if flying {
        // The client maps both Shift and Z to handbrake. Hold to climb,
        // release to descend. During NO2, handbrake commands descent.
        let climb = controlled && (input.handbrake != (v.no2_timer > 0.0));
        step_hover(v, world, controlled, climb, dt);
    } else {
        let ground = world.sample_ground(v.position);
        v.surface_index = ground.surface_index;
        v.velocity.y = (v.velocity.y.min(0.0) - world.gravity * dt).max(-45.0);
        v.position.y += v.velocity.y * dt;
        v.grounded = anchored || v.position.y <= ground.height + 0.35;
        if v.grounded {
            v.position.y = ground.height;
            v.velocity.y = 0.0;
        }
        v.in_water = world.water_level > 0.01 && v.position.y < world.water_level;
    }
    if !anchored
        && let Some((hit, contact, prop)) =
            resolve_pill_world_collision(v.position, v.rotation, &v.spec, world)
    {
        v.position += hit.push_out;
        let closing = (-v.velocity.dot(hit.normal)).max(0.0);
        v.velocity += hit.normal * closing;
        if closing > 9.5 {
            ev.wall_impact_speed = closing;
        }
        let mass = v.spec.mass_kg;
        let effective = wall_effective_speed(1.2 * closing * mass, mass);
        let damage = impact_damage(effective);
        if effective > 5. {
            ev.contact = Some((prop, contact, damage));
        }
        if damage > 0. && hit.normal.y.abs() < 0.7 {
            v.crush(contact, -hit.normal, damage);
            if let Some(id) = prop {
                ev.structure_hit = Some((id, damage, -hit.normal));
            }
            if v.apply_damage(damage, 1) {
                v.crash_death = Some(None);
            }
        }
    }
    v.speed_mps = v.velocity.with_y(0.0).length();
    v.gear = if !powered || anchored {
        0
    } else if v.velocity.dot(forward) < -0.1 {
        -1
    } else {
        1
    };
    // 0x1007d2c3..0x1007d31a clears the slew but leaves RPM alone.
    v.rpm = if starting {
        v.rpm
    } else if anchored && v.engine_running && !v.destroyed {
        IDLE_RPM + 5000. * v.steer_axis.abs()
    } else if powered {
        IDLE_RPM + 3950.0 * (v.speed_mps / top_speed.max(1.0)).min(1.0)
    } else {
        0.0
    };
}

// 0x1006426f..0x10064362. Blend the goal from current spin, but
// interpolate from the pre-step sample. Round at the x87 stores.
pub(crate) fn skid_yaw(
    speed: f32,
    steer: f32,
    previous: f32,
    current: f32,
    dt: f32,
) -> Option<f32> {
    if speed <= 8.1 {
        return None;
    }
    let weight = if speed >= 13.4 {
        1.
    } else {
        (speed - 8.1) / (13.4 - 8.1)
    };
    // Positive steering turns toward local -X in the sim.
    let target = -std::f32::consts::PI * steer;
    let goal =
        (f64::from(current) + (f64::from(target) - f64::from(current)) * f64::from(weight)) as f32;
    let delta = f64::from(goal) - f64::from(previous);
    let candidate = if !(0. ..=0.95).contains(&dt) || delta.abs() < 0.005 {
        goal
    } else {
        (f64::from(previous) + f64::from(delta as f32) * f64::from(dt)) as f32
    };
    let error = |yaw: f32| (f64::from(yaw) - f64::from(goal)).abs();
    (error(candidate) < error(current)).then_some(candidate)
}

// 0x10067ed8..0x10067f10 applies the same limit to both front
// wheels. Preserve the port's binary32 arithmetic for recorded AI paths.
fn front_lock(steer: f32, forward_speed: f32) -> f32 {
    let scale = (1. - forward_speed.abs() * 0.0217).max(0.1);
    std::f32::consts::FRAC_PI_4 * steer * scale
}

// 0x100ccd20 forces full input before the service pedal threshold.
// The rear lock uses the stored inverse radius (+0x234) and one
// signed request store before saturation at 0x100ccd7f.
fn brake_request(pedal: f32, handbrake: bool, torque: f32, radius: f32, speed: f32) -> Option<f32> {
    if handbrake {
        let limit = torque * radius.recip();
        let request = -f64::from(limit) * f64::from(0.3_f32) * f64::from(speed);
        Some((request as f32).clamp(-limit, limit))
    } else if pedal > 1e-5 {
        // Retain binary32 service braking for the campaign recordings.
        let limit = torque / radius;
        Some((-pedal * limit * 0.3 * speed).clamp(-limit, limit))
    } else {
        None
    }
}

fn grade_grip(normal_y: f32) -> f32 {
    // 0x100ccbd0..0x100ccbe2 stores only after the subtraction.
    let k = f64::from(SLOPE_CUTOFF_30DEG);
    (k * f64::from(normal_y) + 1. - k).max(0.) as f32
}

// 0x100ccbc6..0x100ccc58. Grip and skid are already multiplied by effective
// normal load. The request uses the incoming latch, even on the first clip.
pub(crate) fn saturate_longitudinal(
    request: f32,
    grip: f32,
    skid: f32,
    normal_y: f32,
    skidding: &mut bool,
    can_latch: bool,
) -> (f32, bool) {
    let slope = grade_grip(normal_y);
    let active = if *skidding { skid } else { grip };
    let limit = (active * slope).max(0.0);
    let force = request.clamp(-limit, limit);
    let latched = can_latch && force != request;
    *skidding |= latched;
    (force, latched)
}

// 0x1007cf49..0x1007cfb8 stores the target directly for a tiny
// difference or an out-of-range interpolation weight.
fn approach_rpm(rpm: f32, target: f32, dt: f32) -> f32 {
    let weight = 4. * dt;
    if !(0.0..=0.95).contains(&weight) || (target - rpm).abs() < 0.005 {
        target
    } else {
        rpm + (target - rpm) * weight
    }
}

// Wheel +0x190 and corner +0x5e0 share the same history update
// (0x100cc682, 0x10064974). Keep the signed result for rebound and
// deep-contact rejection. No derivative clamp precedes this store.
fn spring_load(k: f32, c: f32, depth: f32, previous: &mut f32, dt: f32) -> f32 {
    let rate = if dt > 0.0001 {
        (depth - *previous) / dt
    } else {
        0.
    };
    *previous = depth;
    k * depth + c * rate
}

// 0x10064717..27, 0x100cce32..88. At low slip the DLL uses the
// grip coefficient even when skid sets the saturation limit.
// Retail ticks every 4-5 ms, where that gain settles. At 12.5 ms it overshoots and
// flips sign each tick, so four wheels together may at most cancel the slip.
fn lateral_force(slip: f32, grip: f32, limit: f32, player: bool, step_inverse_mass: f32) -> f32 {
    let gain = grip * if player { 12. } else { 1. };
    let stable_gain = gain.min(0.25 / step_inverse_mass);
    (-stable_gain * slip).clamp(-limit, limit)
}

// 0x100cbefa..0x100cbff9. Only lateral slip starts a new latch here.
// Opposed spin retains an existing one even below the excess-speed gate.
fn wheel_slip(latched: bool, lateral: f32, forward: f32, spin: f32) -> bool {
    lateral.abs() > 5. || (latched && (spin * forward < 0. || spin.abs() - forward.abs() > 5.))
}

// 0x100cce99..0x100cced5 limits brake and lateral force together
// without writing the slip latch. Drive already acted in pass one.
fn friction_circle(lateral: f32, brake: f32, limit: f32) -> (f32, f32) {
    let combined = lateral * lateral + brake * brake;
    if combined > limit * limit {
        // 0x100cceb2..0x100ccec3 multiplies before rounding the scale.
        let scale = (crate::retail_recip_sqrt(f64::from(combined)) * f64::from(limit)) as f32;
        (lateral * scale, brake * scale)
    } else {
        (lateral, brake)
    }
}

// 0x10064bc0..0x10064f10. Resolve point velocity along the surface
// before applying the low-speed ramp. A wreck ignores orientation.
fn scrape_force(velocity: Vec3, normal: Vec3, up_dot_n: f32, wreck: bool, load: f32) -> Vec3 {
    if !wreck && up_dot_n >= 0. {
        return Vec3::ZERO;
    }
    let tangent = velocity - normal * velocity.dot(normal);
    let squared = tangent.length_squared();
    if squared <= 0.01 {
        return Vec3::ZERO;
    }
    let speed = squared.sqrt();
    let mut force = 4. * load;
    if speed < 20. {
        force *= 0.05 * speed;
    }
    if !wreck {
        force *= -up_dot_n;
    }
    tangent * (-force / speed)
}

pub fn step_vehicle(
    v: &mut VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    dt: f32,
) -> VehicleStepEvents {
    let mut ev = step_chassis(v, input, world, dt);
    v.tick_attachments(dt);
    let order = if v.threats.acid_order > v.threats.fire_order {
        [DamageStatus::Acid, DamageStatus::Fire]
    } else {
        [DamageStatus::Fire, DamageStatus::Acid]
    };
    for kind in order {
        if let Some(attacker) = tick_status(v, dt, kind) {
            ev.burned_out = true;
            ev.burn_attacker = attacker;
        }
    }
    ev
}

#[derive(Clone, Copy)]
pub(crate) enum DamageStatus {
    Fire,
    Acid,
}

// 0x10078e8b checks time on entry. A positive remainder buys a full
// damage step, even when shorter than dt. Only the next pass unlinks it.
pub(crate) fn tick_status(
    v: &mut VehicleState,
    dt: f32,
    kind: DamageStatus,
) -> Option<Option<u32>> {
    let t = &v.threats;
    let (rate, mult, owner, shield, seed) = match kind {
        DamageStatus::Fire => {
            if t.fire_timer <= 0. {
                v.clear_burn();
                return None;
            }
            (
                900.,
                t.fire_rate_mult,
                t.fire_owner,
                v.spec.shields.fire_shield,
                (v.position.x as u32) ^ 0x55aa,
            )
        }
        DamageStatus::Acid => {
            if t.acid_timer <= 0. {
                v.threats.clear_acid();
                return None;
            }
            (
                500.,
                t.acid_rate_mult,
                t.acid_owner,
                v.spec.shields.acid_shield,
                (v.position.z as u32) ^ 0xAC1D,
            )
        }
    };
    let damage = rate * (if mult > 0. { mult } else { 1. }) * dt;
    let killed = !shield && !v.destroyed && v.apply_actor_damage(damage, seed);
    let timer = match kind {
        DamageStatus::Fire => &mut v.threats.fire_timer,
        DamageStatus::Acid => &mut v.threats.acid_timer,
    };
    *timer = (*timer - dt).max(0.);
    killed.then_some(owner)
}

pub(crate) fn step_chassis(
    v: &mut VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    dt: f32,
) -> VehicleStepEvents {
    #[cfg(test)]
    {
        v.contact_sample = ContactSample {
            input,
            ..Default::default()
        };
    }
    v.wheel_wakes = [None; 4];
    v.tire_audio = TireAudio::default();
    let mut ev = integrate_vehicle(v, input, world, dt);
    ev.regen_started = v.enter_regen_pad(world);
    ev
}

// Attached Karpoons and Fire-X expire strictly after their deadline.
// Represent an exact zero as still pending without adding a save field.
fn tick_strict(timer: &mut f32, dt: f32) -> bool {
    if *timer <= 0. {
        return false;
    }
    let remaining = *timer - dt;
    *timer = if remaining == 0. {
        f32::MIN_POSITIVE
    } else {
        remaining.max(0.)
    };
    remaining < 0.
}

fn integrate_vehicle(
    v: &mut VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    dt: f32,
) -> VehicleStepEvents {
    let mut ev = VehicleStepEvents {
        regen_started: false,
        wall_impact_speed: 0.0,
        contact: None,
        landing: None,
        structure_hit: None,
        surface_damage: 0.0,
        burned_out: false,
        burn_attacker: None,
        chip_ejection: v.tick_chip(dt),
        trans_grind: false,
        suspension_clunk: false,
        brake_noise: 0,
    };

    // CAR +0x138 rejects wrecked vehicles and missing drivers before
    // reading the ignition key (0x1005f9a2..0x1005f9f5).
    if !v.occupied && v.ignition_delay == 0. {
        v.engine_running = false;
    } else if input.toggle_engine
        && v.occupied
        && v.is_active()
        // +0x37c substitutes a bank with the ignition key up before
        // +0x38 can retire the final dart (0x1005fa00..0x1005fadc).
        && v.havik_count() == 0
        && v.ignition_delay == 0.
    {
        if v.engine_running {
            v.engine_running = false;
        } else {
            v.start_engine();
        }
    }
    if v.spec.has_siren {
        // 0x10060632 follows the ignition key. An immediate edge can
        // cancel a successful crank, even if +0x6b already matches.
        if v.occupied && v.is_active() && v.havik_count() == 0 {
            if input.horn && !v.horn_down {
                v.siren_switch = !v.siren_switch;
                v.request_siren(v.siren_switch, false);
            }
            v.horn_down = input.horn;
        }
        // 0x1007cc5a reconciles ignition before consuming the shared
        // clock. Automatic shutdown leaves the request latched.
        if !v.engine_running && v.siren_active {
            v.switch_siren(false, true);
        } else if v.engine_running && v.siren_on && !v.siren_active {
            v.switch_siren(true, true);
        }
    }
    // 0x1007ccba..0x1007cd08 skips the whole update on the expiry tick.
    let starting = v.ignition_delay > 0.;
    if starting {
        v.ignition_delay = (v.ignition_delay - dt).max(0.);
    }

    // 0x1005fa00: a car with an HaVIK dart in it hears neither pedals nor handbrake, and next
    // to nothing of the wheel.
    let dazed = v.is_player && v.havik_count() > 0;
    let input = if dazed {
        VehicleInput {
            throttle: 0.,
            brake: 0.1,
            handbrake: false,
            ..input
        }
    } else {
        input
    };

    v.threats.oil_slick_timer = (v.threats.oil_slick_timer - dt).max(0.0);
    v.tick_paint(dt);
    if !starting {
        v.no2_timer = (v.no2_timer - dt).max(0.0);
    }
    for t in &mut v.shield_flash_timers {
        *t = (*t - dt).max(0.0);
    }

    if v.threats.radar_cloak_timer > 0.0 {
        v.threats.radar_cloak_timer = (v.threats.radar_cloak_timer - dt).max(0.0);
        v.threats.radar_lock = false;
        v.threats.ir_lock = false;
        v.threats.warnings = [0; 2];
    }

    // SYRUP, 0x10063ac3..10063b17. Controller and weapon clocks still run.
    if v.cheat_stranded {
        v.velocity = Vec3::ZERO;
        v.angular_velocity = Vec3::ZERO;
        v.speed_mps = 0.;
        return ev;
    }
    if v.spec.locomotion != ChassisLocomotion::Wheeled {
        step_special_chassis(v, input, world, dt, starting, &mut ev);
        return ev;
    }

    let prev_speed = v.velocity.length();
    let up_world = v.up();
    let fwd_world = v.forward();
    // Chassis orientation only. The mission isFlipped predicate
    // additionally tests linear velocity at 0x1001120d..0x10011238.
    v.overturned = up_world.y <= 0.0;

    // Engine +0x64 (health), +0x61 (disable) and +0x68 (ignition)
    // gate steering, pedal assist and hold independently of RPM.
    let engine_health = v.internal_damage.engine_multiplier();
    let powered =
        v.engine_running && !v.destroyed && engine_health > 0. && v.threats.stall_timer <= 0.;
    let can_drive = v.occupied && powered && up_world.y > 0.25;

    let raw_steer = input.steer.clamp(-1.0, 1.0);
    if !v.occupied || v.destroyed {
        // 0x1005f963 clears the controller output immediately.
        v.steer_axis = 0.;
    } else if input.steer_is_analog {
        // Exact 0x100fd44c: analog devices bypass the keyboard 0.3 jump & 2.0/s ramp
        v.steer_axis = raw_steer;
    } else if raw_steer.abs() > 0.75 || (!v.is_player && raw_steer.abs() > 0.05) {
        // 0x100fd49b..0x100fd5d6 adds the ramp BEFORE flooring at 0.30.
        let direction = raw_steer.signum();
        let axis = (direction * v.steer_axis + 2.0 * dt).clamp(0.3, 1.0);
        // Preserve the bots' proportional steering below the keyboard threshold.
        v.steer_axis = direction
            * if v.is_player {
                axis
            } else {
                axis.min(raw_steer.abs())
            };
    } else if v.steer_axis.abs() <= 4.0 * dt {
        v.steer_axis = 0.0;
    } else {
        v.steer_axis -= v.steer_axis.signum() * 4.0 * dt;
    }

    let mut steer_curved = v.steer_axis.signum() * v.steer_axis * v.steer_axis;
    if dazed {
        steer_curved *= 0.0016 * v.steer_axis * v.steer_axis;
    }
    // 0x1005fb6f..0x1005fbdb checks only health, disable and ignition.
    // A banked chassis still has steering assist even if it cannot drive.
    if !powered {
        steer_curved *= 0.2;
    }
    let v_fwd = v.velocity.dot(fwd_world);
    // 0x10067ed0..0x10067f10 uses forward speed, even in reverse.
    v.steer_angle = front_lock(steer_curved, v_fwd);

    // Ignition alone selects free rev (0x1007cee5). Zero health
    // removes the resulting torque, not the pedal input.
    let throttle = if v.occupied
        && v.engine_running
        && !v.destroyed
        && v.threats.stall_timer <= 0.
        && up_world.y > 0.25
    {
        input.throttle.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let brake_in = if v.destroyed {
        0.
    } else if v.occupied {
        input.brake.clamp(0.0, 1.0)
    } else {
        // 0x1006244f: an empty car stands on a full brake.
        1.0
    };

    // 0x100ff7bf..0x100ff862: both directions use the same 4 m/s
    // changeover band. CAR +0x52c selects reverse at 0x1006280c before
    // +0x514 locks only the rear wheels at 0x10062a1f and 0x10062a78.
    let changeover = if powered { 4. } else { 0. };
    // 0x100ff824..0x100ff864: the combined player pedal must cross
    // ±0.4 to change direction. AI writes its own signed control bank.
    let pedal = throttle - brake_in;
    // +0x524 controller, mode 1 (0x1005fe7f, 0x100ff70c). In the
    // changeover band a neutral pedal preserves the previous sign, even
    // during starter delay or with the gearbox in neutral.
    if v.is_player {
        if v_fwd.abs() > changeover {
            v.reverse_direction = v_fwd < 0.;
        } else if pedal.abs() > 0.4 {
            v.reverse_direction = pedal < 0.;
        }
    } else if let Some(tactic) = v.bot_tactic {
        // Attack entries select forward. Recovery explicitly reverses.
        v.reverse_direction = tactic.reversing();
    }
    let request_reverse = if v.is_player {
        v.reverse_direction
    } else {
        // The AI adapter also uses brake for stopping under handbrake.
        !input.handbrake && (brake_in > 0. || (throttle == 0. && v.gear < 0))
    };
    let reverse_engaged =
        v_fwd < -changeover || (v_fwd <= changeover && can_drive && request_reverse);
    // Mode 1 (0x1005fe4e) feeds the front service brakes, with or without the handbrake.
    // A centered pedal holds the current direction, with full braking up
    // to 1 m/s and a linear release by 4 m/s (0x100ff864..0x100ff8c0).
    let (eff_throttle, eff_brake) = if v.is_player && !v.on_route && can_drive {
        let signed = if v_fwd.abs() <= changeover && pedal.abs() <= 0.4 {
            ((v_fwd.abs() - 4.) / 3.).max(-1.)
        } else if reverse_engaged {
            -pedal
        } else {
            pedal
        };
        // 0x100ffa87..0x100ffaf9. The brake damage gate follows below.
        (if signed > 0.4 { signed } else { 0. }, (-signed).max(0.))
    } else if reverse_engaged && v.occupied && !v.destroyed {
        (brake_in, throttle)
    } else {
        (throttle, brake_in)
    };
    let was_braking = v.braking;
    let service_brake = if v.is_player && v.occupied && !v.destroyed {
        v.internal_damage.service_brake(eff_brake, powered)
    } else {
        // 0x100c19a8 and 0x100c2307 write signed AI controls
        // directly, bypassing the player controller's pedal thresholds.
        eff_brake
    };
    v.brake_steps = if service_brake > 0. {
        v.brake_steps.saturating_add(1)
    } else {
        0
    };
    // The automatic brake is not the driver's: letting go still counts as coasting below.
    let by_itself = v.is_player && !v.on_route && can_drive && pedal.abs() <= 0.4;
    v.braking = !v.destroyed
        && ((service_brake > 0. && !by_itself)
            || input.handbrake
            || (reverse_engaged && brake_in > 0.05));

    if service_brake > 0. && prev_speed > 0.2 {
        ev.brake_noise = [0, 40, 60, 80, 100][InternalDamage::tier(v.internal_damage.brakes)];
    }
    let max_gear = v.internal_damage.max_forward_gear();
    let prev_gear = v.gear;
    let burnout_active = v.is_player && v.spec.burnout;
    // 0x1007cbbc masks the aggregate skid and all-air flags. A pair
    // of locked wheels below the speed threshold is not a free rev.
    let free_rev_mode = !v.grounded || v.skidding;

    // 0x1006267f..0x100626e6 projects onto the full chassis forward axis.
    // 0x10062835..0x10062892 uses WHLB's reciprocal radius.
    let radii = v.spec.wheel_radii();
    let wheel_rpm = v_fwd.abs() * 9.549_296 * radii[2].recip();
    let differential = v.spec.rear_differential;
    let gear_rpm = |ratio: f32| IDLE_RPM + wheel_rpm * (ratio * differential);
    let select_forward_gear = |cap: i8| {
        let shift_rpm = if eff_throttle > 0.8 {
            SHIFT_RPM_FULL_THROTTLE
        } else {
            SHIFT_RPM_CRUISE
        };
        (1..cap)
            .find(|&g| {
                // 0x1007df27 compares ST(0) before storing the RPM target.
                let ratio = FORWARD_GEAR_RATIOS[(g - 1) as usize] * differential;
                f64::from(IDLE_RPM) + f64::from(wheel_rpm) * f64::from(ratio) < f64::from(shift_rpm)
            })
            .unwrap_or(cap)
    };
    // 0x1007cfbb..0x1007d079 applies ENGINE only after the RPM update.
    // A dead engine loses drive but does not switch off the ignition.
    if v.destroyed {
        v.gear = 0;
        v.rpm = 0.0;
    } else if starting {
        // Retain the previous gear and RPM while the starter is busy.
    } else if !v.engine_running {
        // 0x1007cdbd branches past both gear stores with ignition off.
        // Torque and shaft speed are zero even if a ratio is selected.
        v.rpm = approach_rpm(v.rpm, 0., dt);
    } else if free_rev_mode {
        // 0x1007ceb7..0x1007cf46 bypasses the damage cap and
        // uses the same wheel speed split in both directions.
        // 0x1007cec3 skips the +0x48 write for a reverse request.
        // Torque changes sign immediately, but the previous ratio and
        // shaft direction remain until the tires regain grip.
        if !reverse_engaged {
            v.gear = select_forward_gear(4);
        } else if !v.is_player {
            // The bot adapter synthesizes a brake pedal from a signed AI
            // command. Keep its existing reverse mapping for recorded trips.
            v.gear = -1;
        }
        let target = if eff_throttle < 0.002 {
            IDLE_RPM
        } else if wheel_rpm < 550. {
            IDLE_RPM + 3950. * eff_throttle
        } else {
            IDLE_RPM + 5450. * eff_throttle
        };
        v.rpm = approach_rpm(v.rpm, target, dt);
    } else if reverse_engaged {
        v.gear = -1;
        let target = gear_rpm(REVERSE_GEAR_RATIO);
        v.rpm = approach_rpm(v.rpm, target, dt);
    } else if max_gear == 0 {
        // 0x1007ce62..0x1007ce9a caps to index 1 (neutral)
        // and loads 1050 RPM even with the pedal down.
        v.gear = 0;
        v.rpm = approach_rpm(v.rpm, IDLE_RPM, dt);
    } else {
        v.gear = select_forward_gear(max_gear);
        let active_ratio = FORWARD_GEAR_RATIOS[(v.gear - 1) as usize];
        let target = gear_rpm(active_ratio);
        v.rpm = approach_rpm(v.rpm, target, dt);
    }
    // Retail 0x1007d140: play trnsdmg.wav on a gear change when transmission is damaged
    if !free_rev_mode
        && v.gear != prev_gear
        && InternalDamage::tier(v.internal_damage.transmission) > 0
        && v.engine_running
        && !v.destroyed
    {
        ev.trans_grind = true;
    }

    let total_gear_ratio = if v.gear < 0 {
        REVERSE_GEAR_RATIO * v.spec.rear_differential
    } else if v.gear >= 1 {
        FORWARD_GEAR_RATIOS[(v.gear.clamp(1, 4) - 1) as usize] * v.spec.rear_differential
    } else {
        0.0
    };

    let p_watts = if powered && !starting {
        engine_power_watts(&v.spec, v.rpm, v.gear, burnout_active)
    } else {
        0.0
    };
    let gear_mult = if v.gear < 0 {
        4.0
    } else if burnout_active {
        if v.gear == 1 && eff_throttle > 0.8 {
            10.0
        } else {
            1.0
        }
    } else if v.gear == 1 && eff_throttle > 0.5 {
        8.0
    } else {
        2.0
    };
    // Exact retail i82sim.unpacked.dll (0x1007cfe7..0x1007d05d):
    // NO2 multiplies engine torque by 5.0x for 5.0s, tapering linearly to 2.5x over the final 2.0s.
    let boost_mul = if v.no2_timer > 2.0 {
        5.0
    } else if v.no2_timer > 0.0 {
        (v.no2_timer * 0.25 + 0.5) * 5.0
    } else {
        1.0
    };
    let available_power = p_watts * boost_mul * engine_health;
    let drive_mag = 0.0005 * eff_throttle * (available_power * gear_mult) * total_gear_ratio;
    // Retail DLL 0x1007d730 / 0x1022ddb8 (128450736.0f): retail has zero
    // coasting or redline engine braking; deceleration off-throttle is pure aero + rolling drag.
    let net_rear_drive = if reverse_engaged {
        -drive_mag
    } else {
        drive_mag
    };

    #[cfg(test)]
    {
        v.contact_sample.axle_drive = net_rear_drive;
    }
    let droops = v.spec.rest_droops();
    // 0x1005644a and 0x100cb016 use literal 19.6 even with Gravity_Scale.
    let static_load = 0.25 * v.spec.mass_kg * GRAVITY;
    // 0x10064674 / 0x10064853 test controller +0x138, including
    // scripted USER cars. Retain the parked-shell stabilization used
    // by the position solver for unoccupied rows of cars.
    let parked = !v.occupied && !v.is_player;

    let cg_world = v.position + v.rotation * v.spec.cg_local;
    let mut rot_mat = Mat3::from_quat(v.rotation);
    let prev_omega_body = rot_mat.transpose() * v.angular_velocity;

    let mut force_pass1 = Vec3::new(0.0, -v.spec.mass_kg * world.gravity, 0.0);
    let mut torque_pass1_body = Vec3::ZERO;
    let mut force_pass2 = Vec3::ZERO;
    let mut torque_pass2_body = Vec3::ZERO;

    let mut wheels_on_ground = 0usize;
    let mut right_front_surface = None;
    let impact_velocity = v.velocity;
    let mut deepest = 0.0;
    let mut contact_normal = Vec3::Y;
    let mut landed_on = (v.position, v.surface_index);
    let was_bottomed = v
        .prev_wheel_comp
        .iter()
        .enumerate()
        .any(|(i, &c)| c > droops[i] + 0.2 * radii[i])
        || v.prev_bumper_pen.iter().any(|&pen| pen > 0.0);
    let rear_oiled = v.threats.oil_slick_timer > 0.0;
    // Round the steering half-angle once for both front tires. The
    // platform sinf/cosf difference otherwise feeds back through grip.
    let (sin, cos) = (-0.5 * f64::from(v.steer_angle)).sin_cos();
    let front_rotation = Quat::from_xyzw(0., sin as f32, 0., cos as f32);

    #[derive(Clone, Copy)]
    struct GroundedWheel {
        velocity_arm: Vec3,
        torque_arm: Vec3,
        f_grip_lat: f32,
        f_skid_lat: f32,
        normal_y: f32,
        wheel_local_rot: Quat,
        hb_wheel: bool,
        rolling_resistance: f32,
        submerged: bool,
        drive_broke_traction: bool,
    }
    let mut grounded_wheels: [Option<GroundedWheel>; 4] = [None; 4];
    let mut bottomed_out_wheels = 0usize;
    let previous_left = v.prev_wheel_comp[0];
    v.in_water = false;

    for (i, gw_slot) in grounded_wheels.iter_mut().enumerate() {
        // 0x100620b4 -> 0x10063690 runs the corner springs instead of
        // suspension. Pass two skips all four wheel calls at 0x10064553.
        if v.destroyed {
            v.unload_wheel(i, droops[i]);
            continue;
        }
        let is_front = i < 2;
        let r_wheel = radii[i];
        let rest_droop = droops[i];
        let max_up_travel = 0.20 * r_wheel;
        let max_compression = rest_droop + max_up_travel;
        let k_wheel = static_load / rest_droop;
        let c_wheel = 1.5 * (static_load / GRAVITY * k_wheel).sqrt();
        let mount_local = v.spec.wheel_offsets[i];
        let hub_world = v.position + v.rotation * mount_local;
        let full_droop_probe = hub_world - up_world * (r_wheel + rest_droop);
        let tire_base = hub_world - up_world * r_wheel;
        let (mut contact, surface) = world
            .wheel_contact_with_surface(tire_base + up_world * max_up_travel, full_droop_probe);
        if !contact.on_driveable_prop
            && v.prev_wheel_on_prop[i]
            && let Some((seam_y, seam_n)) =
                world.sample_driveable_seam(full_droop_probe, full_droop_probe.y + 1.50)
            && seam_y > contact.height
        {
            contact.height = seam_y;
            contact.normal = seam_n;
            contact.on_driveable_prop = true;
            contact.damage_per_sec = 0.0;
        }
        // The DLL samples WHRF before testing compression (0x100cc4c6).
        // Its material can change with only the other wheels supporting us.
        if i == 1 {
            right_front_surface = surface;
        }
        // Enter the water before the suspension loads on the bottom. Only
        // supporting wheels contribute tire forces in the second pass.
        let submerged = world.wheel_in_water(tire_base);
        v.in_water |= submerged;
        // 0x100cb52c..0x100cb6b8 compares 3D displacement from the last
        // wake (+0x1bc), updating that point only after emission.
        let origin = v.wake_origins[i].get_or_insert(tire_base);
        // 0x100cb4ef sets wet before the global particle gate at 0x100cb50e.
        if submerged && world.particle_detail > 0.01 && tire_base.distance_squared(*origin) > 4.0 {
            v.wheel_wakes[i] = Some(tire_base.with_y(world.water_level));
            *origin = tire_base;
        }
        let raw_comp = contact.height - full_droop_probe.y;
        // 0x100cc584 stores compression separately from capped visual
        // travel. Open82 allows 35 cm of additional stroke in the
        // solver before treating a support jump as a discontinuity.
        let comp = raw_comp.clamp(0., max_compression + 0.35);

        if raw_comp > 0.0 && up_world.y > 0.15 {
            let travel = (comp - rest_droop).min(max_up_travel);
            v.wheel_travel[i] = travel.clamp(-rest_droop, max_up_travel);

            // Compression history is continuous across terrain/prop boundaries.
            v.prev_wheel_on_prop[i] = contact.on_driveable_prop;

            // The explicit solver bounds a compression spike at 12 m/s
            // of damping. Rebound uses the signed, unbounded derivative.
            let mut f_spring = spring_load(k_wheel, c_wheel, comp, &mut v.prev_wheel_comp[i], dt)
                .min(k_wheel * comp + c_wheel * 12.);

            if f_spring > 0.0 {
                wheels_on_ground += 1;
                let excess = raw_comp - max_compression;
                if excess > deepest {
                    deepest = excess;
                    contact_normal = contact.normal;
                    landed_on = (tire_base, surface.unwrap_or(v.surface_index));
                }
                if excess > 0.0 {
                    f_spring *= 2.0;
                    bottomed_out_wheels += 1;
                }
                // Bound the explicit chassis impulse at a discontinuous support
                // change, after applying the bump stop.
                f_spring = f_spring.min(18. * static_load);

                #[cfg(test)]
                {
                    v.contact_sample.wheel_n += f_spring;
                    v.contact_sample.loads[i] = f_spring;
                }
                // The retail wheel uses friction and resistance, but
                // does not apply the material's +0x38 as a damage rate.
                let contact_local = Vec3::new(
                    mount_local.x,
                    mount_local.y - r_wheel + travel,
                    mount_local.z,
                );
                let contact_arm = contact_local - v.spec.cg_local;
                let mut torque_arm = contact_arm;
                if v.script_controlled || parked {
                    torque_arm.y = 0.;
                }
                // 0x100cc8b2..0x100cc964 retains the height for slip,
                // even during scripted USER control. Keep the projected
                // velocity arm for NPC routes: with the full one the T09
                // convoy falls through its bridge (tried again in Wave 347).
                let velocity_arm = if v.is_player { contact_arm } else { torque_arm };

                // Exact DLL 0x100616ce / 0x100cc4ff (O1): oil slick swaps ONLY rear wheels (WHLB/WHRB)
                // to surface `OL` (terr_sq.def: Friction=0.3, Rolling_Resistance=0.0) for 4.5 s,
                // keeping front steering grip intact so the tail spins out authentically.
                let wheel_oiled = rear_oiled && !is_front;
                let eff_surface_friction = if wheel_oiled { 0.3 } else { contact.friction };
                let eff_rolling_res = if wheel_oiled {
                    0.0
                } else {
                    contact.rolling_resistance
                };
                #[cfg(test)]
                {
                    v.contact_sample.friction[i] = eff_surface_friction;
                }
                let n_eff = f_spring * eff_surface_friction;
                let f_grip_lat = n_eff * v.spec.tire_friction;
                let f_skid_lat = n_eff * v.spec.tire_skid_friction;

                let wheel_local_rot = if is_front {
                    front_rotation
                } else {
                    Quat::IDENTITY
                };

                let hb_wheel = !is_front && input.handbrake;
                if hb_wheel {
                    v.wheel_skidding[i] = true;
                }
                let (f_drive_wheel, drive_broke_traction) = if !is_front && !hb_wheel {
                    saturate_longitudinal(
                        net_rear_drive / r_wheel,
                        f_grip_lat,
                        f_skid_lat,
                        contact.normal.y,
                        &mut v.wheel_skidding[i],
                        true,
                    )
                } else {
                    (0.0, false)
                };
                // 0x100cca0c: the spring acts along local Y even at a ramp transition.
                let f_p1_body = wheel_local_rot * Vec3::new(0.0, f_spring, f_drive_wheel);
                force_pass1 += v.rotation * f_p1_body;
                torque_pass1_body += torque_arm.cross(f_p1_body);

                *gw_slot = Some(GroundedWheel {
                    velocity_arm,
                    torque_arm,
                    f_grip_lat,
                    f_skid_lat,
                    normal_y: contact.normal.y,
                    wheel_local_rot,
                    hb_wheel,
                    rolling_resistance: eff_rolling_res,
                    submerged,
                    drive_broke_traction,
                });
            } else {
                v.wheel_skidding[i] = false;
            }
        } else {
            v.unload_wheel(i, rest_droop);
        }
    }

    // Wheel +0x804, before and after pass one. 0x100ccac0 reports
    // compression divided by full stroke, not metres of travel.
    let stroke = droops[0] + 0.20 * radii[0];
    ev.suspension_clunk = !v.destroyed
        && v.internal_damage
            .suspension_clunk(previous_left / stroke - v.prev_wheel_comp[0] / stroke);

    let was_grounded = v.grounded;
    // 0x10062f91..0x10063094 samples all four wheels before body correction.
    v.body_support_only = false;
    v.grounded = wheels_on_ground > 0;
    // Skid skips a null surface (0x100652ea). RoadNoise skips all-air
    // frames (0x1006303e, 0x100653f5). Neither selects a substitute wheel.
    if v.grounded
        && let Some(surface) = right_front_surface
    {
        v.surface_index = surface;
    }
    let corners = v.spec.scrape_corners();
    let k_bump = 1.22 * GRAVITY * v.spec.mass_kg;
    let c_bump = 3.0 * (v.spec.mass_kg * k_bump).sqrt();
    // Exact 0x1006081c: underbody corners 0..3 only active when destroyed; roof corners 4..7 always active
    let start_corner = if v.destroyed { 0 } else { 4 };
    let mut corner_hit = false;
    let mut corner_depth = 0.0;
    let mut corner_point = None;

    for (ci, &clocal) in corners.iter().enumerate() {
        if ci < start_corner {
            v.prev_bumper_pen[ci] = 0.0;
            continue;
        }
        let cworld = v.position + v.rotation * clocal;
        let cg = world.sample_ground(cworld);
        // An upright roof beneath a deck is on the wrong side for a support
        // spring. Test its upward sweep against the solid after integration.
        let overhead = cg.on_driveable_prop && cworld.y > cg_world.y;
        let pen = if overhead { 0.0 } else { cg.height - cworld.y };
        if pen > 0.0 {
            corner_hit = true;
            // A penetrating body corner overrides wheel travel even when
            // the wheel is deeper (0x10062c74..0x10062ccf).
            if pen > corner_depth {
                corner_depth = pen;
                corner_point = Some(cworld);
                deepest = deepest.max(pen);
                contact_normal = cg.normal;
                landed_on = (cworld, cg.surface_index);
            }
            // 0x10064974..0x10064b5a updates the history even when the
            // unloading spring would pull the car back into the ground.
            let load = spring_load(k_bump, c_bump, pen, &mut v.prev_bumper_pen[ci], dt);
            if load < 0. {
                continue;
            }
            let vn = v.velocity.dot(cg.normal);
            if pen > 2.0 && vn < 0.0 {
                v.velocity = (v.velocity - cg.normal * (2.0 * vn)) * 0.2;
            } else {
                // Open82 impulse budget for a sudden change of supporting
                // surface. The DLL only rejects negative load here.
                let f_n = load.min(v.spec.mass_kg * GRAVITY * 6.0);
                #[cfg(test)]
                {
                    v.contact_sample.roof_n += f_n;
                }
                // 0x10062e02 precedes the first rigid-body pass at 0x10062e7a.
                let r_c = cworld - cg_world;
                // 0x10064c54 turns the corner about the car's origin for the slip, and the
                // friction acts in the second pass.
                let friction = scrape_force(
                    v.velocity + v.angular_velocity.cross(cworld - v.position),
                    cg.normal,
                    up_world.dot(cg.normal),
                    v.destroyed,
                    f_n,
                );
                let force = cg.normal * f_n;
                let to_body = rot_mat.transpose();
                force_pass1 += force;
                torque_pass1_body += to_body * r_c.cross(force);
                force_pass2 += friction;
                torque_pass2_body += to_body * r_c.cross(friction);
            }
        } else {
            v.prev_bumper_pen[ci] = 0.0;
        }
    }

    if v.destroyed {
        v.grounded = corner_hit;
        v.body_support_only = corner_hit;
    }

    // Track airborne height independently of wheel grounding. A soft touch may
    // precede bottom-out, and an inverted car may only touch on its roof.
    if !v.grounded && !corner_hit {
        v.air_peak_y = v.air_peak_y.max(v.position.y);
    } else if deepest > 0.0 && !was_bottomed {
        let drop_height = (v.air_peak_y - v.position.y).max(0.0);
        // Exact DLL 0x10063144 (J1): closing speed into contact normal, not raw -v.y
        let closing = (-impact_velocity.dot(contact_normal)).max(0.0);
        if drop_height > 30.0 && !v.destroyed {
            // Exact 0x100630d8 (ds:0x1022d308 = 30.0 m): fatal fall!
            if v.apply_damage(v.spec.max_armor + v.spec.max_internal + 5000.0, 3) {
                v.crash_death = Some(None);
            }
        } else if !v.destroyed {
            // Exact DLL 0x10063144..0x10063558 impact damage formula
            let mut dmg = 0.0_f32;
            if closing > 20.0 {
                dmg += (closing - 20.0) * closing * 5.0;
            }
            if up_world.dot(contact_normal) < 0.0 && prev_speed > 10.0 {
                dmg += (prev_speed - 10.0) * prev_speed * 5.0;
            }
            // 0x10063558..0x10063611
            if closing > 8. {
                ev.landing = Some((dmg, landed_on.0, landed_on.1));
            }
            if dmg > 0.0 {
                // 0x100632fd excludes wheel-only bottom-outs.
                if let Some(point) = corner_point {
                    v.crush(point, -contact_normal, dmg);
                }
                if v.apply_actor_damage(dmg, if bottomed_out_wheels >= 2 { 2 } else { 3 }) {
                    v.crash_death = Some(None);
                }
                v.roll_suspension_damage(dmg, bottomed_out_wheels > 0);
            }
        }
        // 0x1006303e, 0x10063626: only a wheel on the ground ends the fall, not the roof.
        if wheels_on_ground > 0 {
            v.air_peak_y = v.position.y;
        }
    } else if wheels_on_ground > 0 {
        v.air_peak_y = v.position.y;
    }

    let inv_i_body = Vec3::new(
        1.0 / v.spec.inertia_dyn.x.max(50.0),
        1.0 / v.spec.inertia_dyn.y.max(50.0),
        1.0 / v.spec.inertia_dyn.z.max(50.0),
    );
    let inv_mass = 1.0 / v.spec.mass_kg;

    let v0 = v.velocity;
    let w0 = v.angular_velocity;
    let alpha1_body = torque_pass1_body * inv_i_body;
    let alpha1_world = rot_mat * alpha1_body;

    v.velocity = v0 + (force_pass1 * inv_mass) * dt;
    v.angular_velocity = limit_spin(w0 + alpha1_world * dt);

    // Exact RigidBody::Pass1 -> Pass2 orientation update (0x10101013):
    // Rebuild rotation matrix with Pass-1 midpoint quaternion before Pass 2 tire traction runs
    let w_p1_mid = (w0 + v.angular_velocity) * 0.5;
    let q_p1 = integrate_rotation(v.rotation, w_p1_mid, dt);
    rot_mat = Mat3::from_quat(q_p1);
    // 0x100cc7a0..0x100cc9ab: tire slip still reads the state from before pass one,
    // and turns about the vehicle origin rather than the center of gravity.
    let start_rotation = v.rotation.inverse();
    let slip_velocity = start_rotation * v0;
    let slip_omega = start_rotation * w0;
    // Exact 0x10064780: off-engine/parked hold drag = 0.1 * mass
    let engine_hold = if !powered { 0.1 * v.spec.mass_kg } else { 0.0 };
    // Wheel surface speed for longitudinal burnout wheelspin skid latch (0x100cbeb0)
    let rear_wheel_omega = if total_gear_ratio > 0.1 && v.engine_running && !v.destroyed {
        ((v.rpm - IDLE_RPM).max(0.0) / total_gear_ratio)
            * (std::f32::consts::PI / 30.0)
            * v.gear.signum() as f32
    } else {
        0.0
    };

    for (i, gw_opt) in grounded_wheels.iter().enumerate() {
        let Some(gw) = gw_opt else {
            continue;
        };
        let v_pt_body = slip_velocity + slip_omega.cross(gw.velocity_arm + v.spec.cg_local);
        let v_pt_wheel = gw.wheel_local_rot.inverse() * v_pt_body;
        let v_loc_x = v_pt_wheel.x;
        let v_loc_z = v_pt_wheel.z;

        let mut latched_this_step = gw.hb_wheel || gw.drive_broke_traction;

        let mut f_brake_wheel = 0.0_f32;
        if let Some(req_brake) = brake_request(
            service_brake,
            gw.hb_wheel,
            1000. * v.spec.brakes_force,
            radii[i],
            v_loc_z,
        ) {
            let (force, latched) = saturate_longitudinal(
                req_brake,
                gw.f_grip_lat,
                gw.f_skid_lat,
                gw.normal_y,
                &mut v.wheel_skidding[i],
                v_pt_wheel.length_squared() > 1.0,
            );
            f_brake_wheel = force;
            latched_this_step |= latched;
        }
        // 0x100cce0e re-reads the latch after braking, without the grade penalty.
        let f_active_lat = if v.wheel_skidding[i] {
            gw.f_skid_lat
        } else {
            gw.f_grip_lat
        };
        // Sideways slide and yaw are separate responses, so the stiffer one sets the cap.
        let lever = gw.torque_arm.cross(gw.wheel_local_rot * Vec3::X);
        let inv_contact_mass = inv_mass.max(lever.dot(lever * inv_i_body));
        let mut f_lat = lateral_force(
            v_loc_x,
            gw.f_grip_lat,
            f_active_lat,
            v.is_player,
            dt * inv_contact_mass,
        );

        (f_lat, f_brake_wheel) = friction_circle(f_lat, f_brake_wheel, f_active_lat);

        #[cfg(test)]
        {
            v.contact_sample.brakes[i] = f_brake_wheel;
        }

        // 0x100cc005 calls 0x100cc090 even for a fresh latch.
        // A wet wheel (+0x1d0) clears +0x19a at 0x100cc01c before
        // the aggregate counts it. Dry blown tires still count.
        if gw.submerged {
            v.wheel_skidding[i] = false;
        } else if !latched_this_step {
            let spin = if i >= 2 {
                rear_wheel_omega * radii[i]
            } else {
                0.
            };
            v.wheel_skidding[i] = wheel_slip(v.wheel_skidding[i], v_loc_x, v_loc_z, spin);
        }

        // 0x100cb455..0x100cb4ef sets +0x1d0 for water alone.
        let base_rr = if gw.rolling_resistance < 1e-5 {
            1.0
        } else {
            gw.rolling_resistance
        };
        let wet = if gw.submerged { 20. } else { 1. };
        let roll_k = base_rr * 20. * wet + engine_hold;
        let f_p2_wheel = Vec3::new(
            f_lat - roll_k * v_loc_x,
            0.0,
            f_brake_wheel - roll_k * v_loc_z,
        );
        let f_p2_body = gw.wheel_local_rot * f_p2_wheel;
        force_pass2 += q_p1 * f_p2_body;
        // Both torque passes use the same controller gate.
        torque_pass2_body += gw.torque_arm.cross(f_p2_body);
    }
    // 0x10064490 uses the 3D speed and velocity in pass two, including
    // vertical motion and ticks without any wheel contact.
    let spd_mag = v.velocity.length();
    let f_drag = -v.velocity * (v.spec.coef_drag * spd_mag);
    force_pass2 += f_drag;

    let alpha2_body = torque_pass2_body * inv_i_body;
    let alpha2_world = rot_mat * alpha2_body;

    v.velocity += (force_pass2 * inv_mass) * dt;
    v.angular_velocity = limit_spin(v.angular_velocity + alpha2_world * dt);

    // 0x10101236 refreshes +0x3c in pass two before 0x10062ed5.
    let new_speed = v.velocity.length();
    if v.is_player && v.wheel_skidding.iter().all(|&s| s) {
        let mut omega = rot_mat.transpose() * v.angular_velocity;
        if let Some(yaw) = skid_yaw(new_speed, steer_curved, prev_omega_body.y, omega.y, dt) {
            omega.y = yaw;
            v.angular_velocity = rot_mat * omega;
        }
    }

    if corner_hit && new_speed > 2.0 && new_speed > prev_speed {
        v.velocity = v.velocity.normalize() * (prev_speed * 0.8);
    }

    v.update_tire_audio(right_front_surface);

    // The velocity-proportional rear brake (0x100ccd20) produces no force
    // at rest. Allow static hold on the 15.8 degree Tube deck with both
    // rear tires planted. Preserve the idle limit and the first tire strike.
    // A yaw-free hold requires both sides of the axle to resist
    // their share of gravity. Use this tick's suspension load and surface
    // at each tire, capped by the independent handbrake torque.
    let demand = 0.5 * v.spec.mass_kg * world.gravity * fwd_world.y.abs();
    let parking = input.handbrake
        && (2..4).all(|i| {
            grounded_wheels[i].is_some_and(|gw| {
                let brake = 1000.0 * v.spec.brakes_force / radii[i];
                let grip = gw.f_grip_lat * grade_grip(gw.normal_y);
                brake.min(grip) >= demand
            })
        });
    // Keep the parked-car stabilizer, but allow a driver releasing the
    // handbrake to coast on grades beyond near-level contact jitter.
    let coasting = v.is_player && (was_braking || v0.with_y(0.).length_squared() > 0.01 * 0.01);
    let min_normal_y = if parking {
        0.95
    } else if coasting {
        0.999
    } else {
        0.965
    };
    // 0x10062150 puts a living car to rest on any slope once it has all but stopped and no
    // pedal is pressed. Our brake pedal also reverses, so it wakes the car as well.
    let rests = wheels_on_ground > 0
        && was_grounded
        && !v.destroyed
        && input.throttle < 0.2
        && (input.handbrake || input.brake <= 0.0)
        && v.no2_timer <= 0.0
        && v0.length_squared() < 0.2 * 0.2
        && v.velocity.length_squared() < 0.2 * 0.2
        && w0.length_squared() < 0.1;
    // The same place puts a wreck to rest that lies on the ground, until something pushes it.
    let wreck_rests = v.destroyed
        && was_grounded
        && corner_hit
        && v0.length_squared() < 0.2 * 0.2
        && w0.length_squared() < 0.1;
    if wreck_rests {
        v.velocity = Vec3::ZERO;
        v.angular_velocity = Vec3::ZERO;
    } else if rests {
        v.velocity.x = 0.0;
        v.velocity.z = 0.0;
        v.angular_velocity.y = 0.0;
    } else if wheels_on_ground >= 3
        && was_grounded
        && !v.destroyed
        && input.throttle <= 0.0
        // Pressing the service brake as well must not defeat parking hold.
        && (parking || (!input.handbrake && input.brake <= 0.0))
        && v.no2_timer <= 0.0
        && up_world.y > 0.95
        && v0.length_squared() < 0.64
        && v.velocity.length_squared() < 0.64
        && grounded_wheels
            .iter()
            .flatten()
            .all(|gw| gw.normal_y > min_normal_y)
    {
        v.velocity.x = 0.0;
        v.velocity.z = 0.0;
        v.angular_velocity.y = 0.0;
    }

    // RK2 midpoint position & quaternion step
    let v_mid = (v0 + v.velocity) * 0.5;
    let w_mid = (w0 + v.angular_velocity) * 0.5;
    let previous_position = v.position;
    let previous_rotation = v.rotation;
    if !wreck_rests {
        let cg_next = cg_world + v_mid * dt;
        v.rotation = integrate_rotation(v.rotation, w_mid, dt);
        v.position = cg_next - v.rotation * v.spec.cg_local;
    }

    v.position.x = v.position.x.clamp(32.0, 4064.0);
    v.position.z = v.position.z.clamp(32.0, 4064.0);

    if up_world.y > 0.0 {
        // Swept at tyre level, a low building slab held the car up with no wheel grip.
        // Retail settles through it until the hull underside or the ground stops it.
        let belly = Vec3::Y * v.spec.contact_bounds().0.y;
        if previous_position.y > v.position.y
            && let Some(hit) = world.roof_landing_hit(
                (previous_position, v.position),
                (
                    previous_position + previous_rotation * belly,
                    v.position + v.rotation * belly,
                ),
            )
        {
            v.position += hit.push_out;
            v.velocity -= hit.normal * v.velocity.dot(hit.normal).min(0.0);
            // This sweep has consumed the impact. Do not differentiate
            // the positional correction as a second shock next tick.
            if !v.destroyed {
                v.prev_wheel_comp = droops;
            }
            v.body_support_only = wheels_on_ground == 0;
            v.grounded = true;
        }
        for &corner in &corners[4..] {
            let from = previous_position + previous_rotation * corner;
            let to = v.position + v.rotation * corner;
            if let Some(hit) = world.ceiling_hit_filtered(from, to, true) {
                v.position += hit.push_out;
                v.velocity -= hit.normal * v.velocity.dot(hit.normal).min(0.0);
            }
        }
    }

    // The recovery ray may only include decks crossed from above. On an
    // ascent (or a short descent), only terrain can require deep recovery.
    const MAX_DEPTH: f32 = 1.15;
    let terrain_y = world
        .terrain
        .sample_height(v.position.x, v.position.z)
        .unwrap_or_default();
    let mut crossed_deck = false;
    let floor = if v.velocity.y < 0.0 && previous_position.y > v.position.y {
        let swept = world.sample_ground_below(v.position, previous_position.y + 0.35);
        if swept.on_driveable_prop && previous_position.y >= swept.height - 0.35 {
            crossed_deck = true;
            swept.height.max(terrain_y)
        } else if previous_position.y - v.position.y > MAX_DEPTH {
            swept.height.max(terrain_y)
        } else {
            terrain_y
        }
    } else {
        terrain_y
    };
    #[cfg(test)]
    {
        v.contact_sample.uncorrected_depth = floor - v.position.y;
    }
    let recovery_height = floor - 0.25;
    if crossed_deck && v.position.y < recovery_height {
        v.position.y = recovery_height;
        v.velocity.y = v.velocity.y.max(0.0);
    } else if !was_grounded
        && bottomed_out_wheels == 4
        && previous_position.y >= recovery_height
        && v.position.y < recovery_height
    {
        // A flat landing has exhausted the travel on both axles. Stop
        // sinking before all four saturated springs can launch the car.
        v.position.y = recovery_height;
        v.velocity.y = v.velocity.y.max(0.);
    } else if v.position.y < floor - MAX_DEPTH {
        // When springs are already supporting the chassis, correct only
        // the excess penetration. Resetting to 25 cm here displaced a
        // loaded car by almost a metre in one step on a rising bank.
        v.position.y = if v.grounded || corner_hit {
            floor - MAX_DEPTH
        } else {
            recovery_height
        };
        if v.velocity.y < 0.0 {
            v.velocity.y = -v.velocity.y * 0.20;
        }
    }

    let (yaw, pitch, roll) = vehicle_angles(v.rotation);
    v.yaw = yaw;
    v.pitch = pitch;
    v.roll = roll;

    if let Some((mut hit, mut contact_pt, prop)) =
        resolve_pill_world_collision(v.position, v.rotation, &v.spec, world)
    {
        if let Some(id) = prop
            && let Some((normal, point)) =
                world.structure_contact(id, v.position, &v.chassis_corners(), hit.normal)
        {
            hit.normal = normal;
            contact_pt = point;
        }
        // Use the CG at the contact pose, before translating the entire
        // body out of penetration. 0x10080480 uses the entire contact
        // offset for point velocity even on the single-body path.
        let arm = collision_arm(v, contact_pt);
        let into = contact_velocity(v, contact_pt).dot(hit.normal);
        let bumper = prop.is_some() && v.bumper_hit(contact_pt);
        let candidate = v.position + hit.push_out;
        let opposing = resolve_pill_world_collision(candidate, v.rotation, &v.spec, world)
            .filter(|(opp, ..)| opp.normal.dot(hit.normal) < -0.5);
        if let Some((opp, ..)) = opposing {
            // P2-7: pinched between two opposing walls/railings; settle cleanly at the
            // corridor midpoint and cancel normal-axis bounce to eliminate 1 m/tick ping-pong.
            v.position += hit.push_out + opp.push_out * 0.5;
            let vn = v.velocity.dot(hit.normal);
            v.velocity -= hit.normal * vn;
        } else {
            v.position = candidate;
            // Pole: 0x101dd152 and 0x101dd2ba. Box: 0x101e51ac. Model: 0x101e8705. All act on a
            // car that is already drifting away slowly.
            let (bias, bounce) = if prop.is_some_and(|id| world.solid_poles.contains(&id)) {
                (0.4, 1.5)
            } else if prop.is_some_and(|id| world.solid_boxes.contains(&id)) {
                (0.4, 1.2)
            } else {
                (0.15, 1.2)
            };
            let into = into - bias;
            if into < 0.0 {
                let impact = -into;
                let dw = angular_response(v, arm, hit.normal);
                let j_mag =
                    bounce * closing_speed(into) / (inv_mass + arm.cross(hit.normal).dot(dw));
                v.velocity += hit.normal * (j_mag * inv_mass);
                v.angular_velocity += dw * j_mag;
                // The missing second rigid body keeps the 100,000 kg
                // default at 0x101cff16. Only pairs split the damage.
                let effective = wall_effective_speed(j_mag, v.spec.mass_kg);
                if effective > 5. {
                    ev.wall_impact_speed = impact;
                }
                let damage = impact_damage(effective);
                if effective > 5. {
                    ev.contact = Some((prop, contact_pt, damage));
                }
                if damage > 0. {
                    let share = if bumper { 0.2 * damage } else { damage };
                    v.crush(contact_pt + hit.push_out, -hit.normal, share);
                }
                // 0x101d0395 / 0x101d1b14. The opposite actor gets the
                // original contact normal and the bumper multiplier, once.
                if let Some(id) = prop
                    && damage > 0.
                {
                    ev.structure_hit =
                        Some((id, if bumper { 3. * damage } else { damage }, -hit.normal));
                }
                // With a second actor, 0x101d129b falls through to the
                // modified self share at 0x101d140f. An anonymous wall
                // takes 0x101d1437 and uses the original [ebp-0x20].
                if v.apply_damage(if bumper { 0.2 * damage } else { damage }, 1) {
                    v.crash_death = Some(None);
                }
            }
        }
    }

    let raised = v.position.y;
    v.resolve_roof(world);
    // Never press a car under the ground beneath a low overhang: it was buried over a
    // metre deep, with no way to drive out.
    if v.position.y < raised {
        let ground = world.sample_ground_below(v.position.with_y(raised), raised + 0.35);
        if v.position.y < ground.height - 0.25 {
            v.position.y = raised;
        }
    }
    v.speed_mps = Vec3::new(v.velocity.x, 0.0, v.velocity.z).length();
    if !v.destroyed {
        let signed_spd = v.velocity.dot(v.forward());
        v.wheel_spin =
            (v.wheel_spin + (signed_spd / v.spec.wheel_radius) * dt) % std::f32::consts::TAU;
    }

    ev
}

fn wall_effective_speed(impulse: f32, mass: f32) -> f32 {
    (mass + 100_000.) * impulse / (mass * 100_000.)
}

// 0x101cffa1..0x101cfffb. Terrain bottom-out has its own uncapped law.
pub(crate) fn impact_damage(effective: f32) -> f32 {
    let speed = effective.min(60.);
    if speed > 20. {
        5. * speed * (speed - 20.)
    } else {
        0.
    }
}

pub fn resolve_vehicle_pair(a: &mut VehicleState, b: &mut VehicleState) -> Option<(f32, f32, f32)> {
    resolve_vehicle_pair_with_iter(a, b, 0)
}

/// One contact sweep of the DLL's within-step loop (0x101d5846..0x101d6058).
/// Only pass zero deals damage. Later sweeps resolve residual overlaps.
pub fn resolve_vehicle_pair_with_iter(
    a: &mut VehicleState,
    b: &mut VehicleState,
    pass: usize,
) -> Option<(f32, f32, f32)> {
    let cuts = |source: &VehicleState, target: &VehicleState| {
        if pass != 0 || !target.is_active() {
            return 0.;
        }
        let hits =
            source.cutter_hits(|from, delta| target.hull_intersection(from, delta).is_some());
        hits.len() as f32 * source.contact_damage_bonus * crate::FIXED_DT * target.damage_scale
    };
    let (cut_a, cut_b) = (cuts(b, a), cuts(a, b));
    let contact = resolve_vehicle_contact(
        a,
        b,
        pass.min(IMPULSE_PASSES - 1),
        std::cmp::Ordering::Equal,
        None,
    );
    // A blade can reach past the chassis even in this two-body API.
    if contact.is_none() && cut_a == 0. && cut_b == 0. {
        return None;
    }
    let contact = contact.unwrap_or_default();
    a.apply_damage(cut_a, a.id ^ b.id);
    b.apply_damage(cut_b, b.id ^ (a.id << 1));
    Some((
        contact.impact,
        contact.damage_a + cut_a,
        contact.damage_b + cut_b,
    ))
}

// 0x100a1db8..0x100a1dda biases an accepted, slowly closing contact.
pub(crate) fn closing_speed(separation: f32) -> f32 {
    if separation > -0.001 {
        0.001 - separation
    } else {
        -separation
    }
}

// Both the boarding and bumper cones scale to just under unit length
// before testing the strict dot thresholds (0x1009e075, 0x101d030a).
pub(crate) fn contact_direction(offset: Vec3) -> Vec3 {
    let length = offset.length();
    if length > 0. {
        offset * (f32::from_bits(0x3f7f_fffe) / length)
    } else {
        Vec3::ZERO
    }
}

pub(crate) fn contact_resistance(v: &VehicleState, point: Vec3, normal: Vec3) -> f32 {
    let arm = contact_offset(v, point);
    arm.cross(normal).dot(angular_response(v, arm, normal))
}

fn contact_offset(v: &VehicleState, point: Vec3) -> Vec3 {
    (point - v.position) - v.rotation * v.spec.cg_local
}

pub(crate) fn contact_velocity(v: &VehicleState, point: Vec3) -> Vec3 {
    v.velocity + v.angular_velocity.cross(contact_offset(v, point))
}

// 0x10102941..0x10102a35: remove the vertical arm in body space,
// normalize to 1.48 m, then use the rotated collision inertia.
pub(crate) fn collision_arm(v: &VehicleState, point: Vec3) -> Vec3 {
    let local = v.rotation.inverse() * (point - v.position) - v.spec.cg_local;
    // Both 0x100a22eb and 0x101029ea use 0x3f7ffffe / length.
    contact_direction(v.rotation * local.with_y(0.0)) * 1.48
}

pub(crate) fn angular_response(v: &VehicleState, arm: Vec3, normal: Vec3) -> Vec3 {
    if v.spec.locomotion == ChassisLocomotion::TurretBunker {
        return Vec3::ZERO;
    }
    let torque = v.rotation.inverse() * arm.cross(normal);
    v.rotation * (torque / v.spec.inertia_col.max(Vec3::splat(1.0)))
}

const KICKS: [f32; 4] = [0.0, 1.6, 2.9, 4.7];
pub(crate) const IMPULSE_PASSES: usize = KICKS.len();

// Round a one-body projection on the grid of stored positions. The
// smaller normal component gives finer steps in projected distance.
// Compensate for rounding the larger component before rounding it out.
fn project_supported(pos: Vec3, n: Vec3, depth: f32, row: Option<Vec3>) -> Vec3 {
    let mut target = pos + n * depth;
    let (major, minor) = if n.x.abs() >= n.z.abs() {
        (0, 2)
    } else {
        (2, 0)
    };
    let required = |fixed: usize, adjust: usize, value: f32| {
        let moved = f64::from(value) - f64::from(pos[fixed]);
        // The depth was rounded to f32 after projecting and normalizing.
        // Round it outward before subtracting almost equal displacements.
        let residual = f64::from(depth.next_up()) - moved * f64::from(n[fixed]);
        f64::from(pos[adjust]) + residual / f64::from(n[adjust])
    };
    let outward = |axis: usize, exact: f64| {
        let rounded = exact as f32;
        if (f64::from(rounded) - exact) * f64::from(n[axis]) >= 0. {
            rounded
        } else if n[axis] > 0. {
            rounded.next_up()
        } else {
            rounded.next_down()
        }
    };
    // When both coordinates are on the coarse grid, even three
    // neighbouring projections can each waste most of a minor spacing.
    // Search up to four steps either way there, stopping once the error
    // fits the finer grid's ~0.1 mm budget. At a 10:1 axis ratio each
    // extra major spacing costs up to ten sideways steps.
    let spacing = |v: f32| v.abs().next_up() - v.abs();
    let major_step = spacing(target[major]);
    let minor_step = spacing(target[minor]);
    let coarse = major_step.min(minor_step) >= 0.0002;
    let reach = if coarse { 4 } else { 1 };

    if n[minor] != 0. {
        // The nearest major coordinate can already require half the
        // axis ratio in minor steps. Cap this extra allowance so nearly
        // axial normals cannot cause unbounded sideways jumps.
        let ratio = n[major].abs() / n[minor].abs();
        // Along a shared row normal, chasing a fraction of one
        // minor spacing can steer every supported body sideways by
        // another major step times the axis ratio. Keep the closest
        // feasible major point there. Retain the tighter error budget
        // for skew projections that have to share the remaining slack.
        let aligned = row.is_some_and(|forward| forward.dot(n).abs() < 1e-5);
        let tolerance = f64::from(minor_step)
            * if aligned && ratio >= 22. {
                1.
            } else {
                ((f64::from(ratio) - 22.) / 8.).clamp(if coarse { 0.4 } else { 0.75 }, 1.)
            };
        let limit = ((10 * reach + 5) as f32).max((ratio * 0.5).min(32.)) * major_step + minor_step;
        let mut best = f64::INFINITY;
        let mut candidate = target;
        let mut lo = target[major];
        let mut hi = lo;
        // Step in representable coordinates. Spacing can change at a power of two.
        for k in 0..=2 * reach {
            let value = if k == 0 {
                lo
            } else if k % 2 == 1 {
                lo = lo.next_down();
                lo
            } else {
                hi = hi.next_up();
                hi
            };
            let exact = required(major, minor, value);
            if (exact - f64::from(target[minor])).abs() > f64::from(limit) {
                continue;
            }
            let rounded = outward(minor, exact);
            let excess = (f64::from(rounded) - exact).abs();
            // Near an integer grid ratio, consecutive candidates can
            // differ only by the error in the f32 contact normal. Prefer
            // the nearby point over chasing a fraction of a spacing.
            if excess + f64::from(minor_step) * 0.001 < best {
                best = excess;
                candidate[major] = value;
                candidate[minor] = rounded;
                // Prefer the nearest acceptable coordinate to limit lateral drift.
                // Above the sideways allowance, taking another major
                // step to improve a few micrometres of clearance can
                // accumulate centimetres of lateral travel per sweep.
                if best <= tolerance {
                    break;
                }
            }
        }
        if best.is_finite() {
            return candidate;
        }
    }
    target[major] = outward(major, required(minor, major, target[minor]));
    target
}

#[derive(Default)]
pub(crate) struct VehicleContact {
    pub impact: f32,
    /// Where they touch. The crash sounds from here (0x101d07d3).
    pub point: Vec3,
    /// The cars closed in on each other, however gently.
    pub rammed: bool,
    pub audible: bool,
    pub structo_bumper: bool,
    /// Unsplit, before the bumpers.
    pub damage: f32,
    damage_a: f32,
    damage_b: f32,
}

pub(crate) fn resolve_vehicle_contact(
    a: &mut VehicleState,
    b: &mut VehicleState,
    pass: usize,
    support_order: std::cmp::Ordering,
    support_forward: Option<Vec3>,
) -> Option<VehicleContact> {
    // 0x1006844f unregisters the CAR collision body. Corner springs
    // continue independently until the actor is removed or replaced.
    if !a.is_active() || !b.is_active() {
        return None;
    }
    let offset_a = a.rotation * a.spec.bbox_center;
    let offset_b = b.rotation * b.spec.bbox_center;
    let ca = a.position + offset_a;
    let cb = b.position + offset_b;
    let delta = cb - ca;
    let max_reach = a.spec.bounding_radius + b.spec.bounding_radius;
    if delta.length_squared() >= max_reach * max_reach {
        return None;
    }

    let axes = |v: &VehicleState| [v.rotation * Vec3::X, v.up(), v.forward()];
    // Subtract the stored origins before projecting onto horizontal axes.
    // Rounding both offset centres at map scale can turn a legal gap
    // into a contact when one of the two cars is rolled.
    let local_delta = (b.position - a.position) + (offset_b - offset_a);
    let aa = axes(a);
    let ba = axes(b);
    let extents = |v: &VehicleState| {
        Vec3::new(
            (v.spec.half_width - 0.06).max(0.55),
            (v.spec.bbox_max.y - v.spec.bbox_min.y) * 0.5,
            (v.spec.half_length - 0.12).max(1.0),
        )
    };
    let ah = extents(a);
    let bh = extents(b);
    let radius = |basis: [Vec3; 3], half: Vec3, axis: Vec3| {
        half.x * basis[0].dot(axis).abs()
            + half.y * basis[1].dot(axis).abs()
            + half.z * basis[2].dot(axis).abs()
    };
    // Reject on all 15 OBB axes, including tilted faces and edge cross products.
    // Separate horizontally while retaining all three angular axes.
    // Measure how far an XZ translation must go to clear each axis.
    let mut min_pen = f32::INFINITY;
    let mut n = Vec3::X;
    let precise_overlap = |axis: glam::DVec3| {
        let radius = |basis: [Vec3; 3], half: Vec3| {
            let projected = basis.map(|v| v.as_dvec3().dot(axis).abs());
            glam::DVec3::from_array(projected).dot(half.as_dvec3())
        };
        let separation = b.position.as_dvec3() - a.position.as_dvec3()
            + (offset_b.as_dvec3() - offset_a.as_dvec3());
        radius(aa, ah) + radius(ba, bh) - separation.dot(axis).abs()
    };
    let parallel = aa[2].cross(ba[2]).length_squared() < 1e-10;
    // A tilted edge can alternate between the two side normals on
    // repeated compressions. Limit the shared side plane to nearly
    // parallel upright cars abreast, never stacked or inverted bodies.
    let skew = !parallel
        && aa[2].dot(ba[2]).abs() > 0.999
        && aa[1].y.min(ba[1].y) > 0.99
        && local_delta.y.abs() < ah.y.min(bh.y)
        && (aa[0].y != 0. || ba[0].y != 0. || support_forward.is_some());
    let pitched = aa[2].y.abs() > 1e-5 || ba[2].y.abs() > 1e-5;
    let rolled_neighbors = parallel && aa[0].y != 0. && ba[0].y != 0.;
    let supported = support_order != std::cmp::Ordering::Equal;
    let edge_axes = aa.into_iter().flat_map(|x| ba.map(|y| x.cross(y)));
    for axis in aa.into_iter().chain(ba).chain(edge_axes) {
        if axis.length_squared() < 1e-10 {
            continue;
        }
        let dist = if axis.y == 0. || rolled_neighbors || supported {
            local_delta
        } else {
            delta
        }
        .dot(axis);
        // Supported projections have no separation padding. Subtract
        // before rounding the projected radii and centre distance, or a
        // sub-ULP underestimate can leave the two faces overlapping.
        let extent = radius(aa, ah, axis) + radius(ba, bh, axis);
        let overlap = extent - dist.abs();
        // Rechecks with equal support must also respect a sub-ULP gap.
        // Otherwise the first impulse on the next tick kicks a clear pair.
        let overlap = if supported
            || ((axis.y == 0. || rolled_neighbors) && overlap.abs() <= 8. * f32::EPSILON * extent)
            || (skew && overlap.abs() <= 0.0005 * axis.length())
        {
            let axis = axis.as_dvec3();
            precise_overlap(axis) as f32
        } else {
            overlap
        };
        if overlap <= 0.0 {
            return None;
        }
        let horizontal = axis.with_y(0.0);
        let len = horizontal.length();
        if len > 1e-5 && overlap / len < min_pen {
            min_pen = overlap / len;
            n = horizontal * (dist.signum() / len);
        }
    }
    // Roof correction can invalidate a tilted separating face after
    // the last sweep. Project abreast rolled cars to the horizontal
    // support plane, independent of the subsequent vertical drop.
    let contact_normal = n;
    let abreast = skew && n.dot(aa[2]).abs() < 0.35 && n.dot(ba[2]).abs() < 0.35;
    if abreast {
        // Preserve the upright side of a row, falling back to the
        // bisector for two rolled neighbours without a shared heading.
        // Impulses and angular response still use the SAT normal.
        // Use the moving body's horizontal heading from first contact.
        // Crossing with Y below discards pitch, even on a bank.
        let forward = if a.spec.locomotion == ChassisLocomotion::TurretBunker {
            ba[2]
        } else if b.spec.locomotion == ChassisLocomotion::TurretBunker {
            aa[2]
        } else if let Some(row) = support_forward.filter(|row| {
            // Unequal yaw makes the bisector consume slack needed by
            // the next car. Use the supporting heading when it lies
            // between the two nearly parallel longitudinal axes.
            let side = Vec3::Y.cross(*row);
            let (a, b) = (side.dot(aa[2]), side.dot(ba[2]));
            aa[2].dot(*row).abs().min(ba[2].dot(*row).abs()) > 0.999
                && (a * b * aa[2].dot(ba[2]) <= 0. || a.abs().min(b.abs()) < 1e-6)
        }) {
            row
        } else if aa[0].y == 0. {
            aa[2]
        } else if ba[0].y == 0. {
            ba[2]
        } else {
            aa[2] + ba[2] * aa[2].dot(ba[2]).signum()
        };
        let side = Vec3::Y.cross(forward).normalize_or(n);
        n = side * side.dot(n).signum();
    }
    if abreast || (supported && (pitched || (rolled_neighbors && n.dot(aa[2]).abs() < 0.00001))) {
        // project_supported compares the displacement dotted with n.
        // Dividing by its rounded squared length can undershoot.
        min_pen = precise_overlap(n.as_dvec3()) as f32;
    }
    let kick_dir = contact_direction(a.position - b.position);

    let inverse_mass = |v: &VehicleState| {
        if v.cheat_stranded || v.spec.locomotion == ChassisLocomotion::TurretBunker {
            0.0
        } else {
            1.0 / v.spec.mass_kg.max(100.0)
        }
    };
    let inv_a = inverse_mass(a);
    let inv_b = inverse_mass(b);
    let inv_sum = inv_a + inv_b;
    if inv_sum == 0.0 {
        return None;
    }

    // During position-only sweeps, move the farther body away from
    // the supported one instead of pushing the latter back into its chain.
    #[cfg(test)]
    let ids = [a.id, b.id];
    let translate = |car: &mut VehicleState, dir: Vec3, amount: f32| {
        #[cfg(test)]
        let before = car.position;
        if supported {
            car.position = project_supported(car.position, dir, amount, support_forward);
        } else {
            car.position += dir * amount;
        }
        #[cfg(test)]
        {
            let requested = dir.as_dvec3() * f64::from(amount);
            car.contact_sample.pair_translation += requested;
            if let Some(steps) = &mut car.pair_steps {
                steps.push(PairStep {
                    other: ids[usize::from(car.id == ids[0])],
                    supported,
                    requested,
                    nearest: (before + dir * amount).as_dvec3() - before.as_dvec3(),
                    stored: car.position.as_dvec3() - before.as_dvec3(),
                });
            }
        }
    };
    match support_order {
        std::cmp::Ordering::Less => translate(b, n, min_pen),
        std::cmp::Ordering::Greater => translate(a, -n, min_pen),
        std::cmp::Ordering::Equal => {
            let pen = min_pen + 0.0005;
            translate(a, -n, pen * (inv_a / inv_sum));
            translate(b, n, pen * (inv_b / inv_sum));
        }
    }

    // A chain can still overlap after the four impulse passes. Further
    // projections must not add kicks, cutter damage or angular momentum.
    if pass >= IMPULSE_PASSES {
        return Some(VehicleContact::default());
    }

    let n = contact_normal;
    // Exact OBB contact point around bbox_center without 0.0.signum() corner-snapping on head-on/T-bone hits
    let ca_post = a.position + a.rotation * a.spec.bbox_center;
    let cb_post = b.position + b.rotation * b.spec.bbox_center;
    let support = |basis: [Vec3; 3], half: Vec3, dir: Vec3| {
        let sign = |d: f32| if d.abs() < 0.22 { 0.0 } else { d.signum() };
        basis[0] * (half.x * sign(dir.dot(basis[0])))
            + basis[1] * (half.y * sign(dir.dot(basis[1])))
            + basis[2] * (half.z * sign(dir.dot(basis[2])))
    };
    let sup_a = ca_post + support(aa, ah, n);
    let sup_b = cb_post + support(ba, bh, -n);
    let mut p_contact = (sup_a + sup_b) * 0.5;
    // For parallel, flush faces use the midpoint between the projected
    // mass centers. A shared longitudinal CG offset isn't a glancing hit.
    let face_on = |axes: [Vec3; 3]| axes.iter().any(|axis| axis.dot(n).abs() > 0.9999);
    if face_on(aa) && face_on(ba) {
        let cg_mid =
            (a.position + a.rotation * a.spec.cg_local + b.position + b.rotation * b.spec.cg_local)
                * 0.5;
        let offset = cg_mid - p_contact;
        p_contact += offset - n * offset.dot(n);
    }
    let r_vec_a = collision_arm(a, p_contact);
    let r_vec_b = collision_arm(b, p_contact);

    let vel_a_pt = contact_velocity(a, p_contact);
    let vel_b_pt = contact_velocity(b, p_contact);
    let parting = (vel_b_pt - vel_a_pt).dot(n);
    // 0x101e16bc..0x101e182b: two cars that touch push each other away a little, even parting.
    let sep_vel = if parting - 0.4 < -0.05 {
        parting - 0.4
    } else {
        -0.3
    };

    let mut contact = VehicleContact {
        point: p_contact,
        ..VehicleContact::default()
    };

    {
        let dw_a = angular_response(a, r_vec_a, n);
        let dw_b = angular_response(b, r_vec_b, n);
        contact.impact = (-parting).max(0.);
        contact.rammed = pass == 0 && parting < 0.;
        // 0x100a1ded..0x100a21d0 uses full arms in the paired denominator.
        // Only the static denominator and the applied kicks use 1.48 m.
        let fixed = inv_a == 0. || inv_b == 0.;
        let denom = if fixed {
            inv_sum + r_vec_a.cross(n).dot(dw_a) + r_vec_b.cross(n).dot(dw_b)
        } else {
            inv_sum + contact_resistance(a, p_contact, n) + contact_resistance(b, p_contact, n)
        };
        let impulse = (if fixed { 1.2 } else { 1.6 }) * closing_speed(sep_vel) / denom
            * ((pass + 5) as f32 * 0.2);
        a.velocity -= n * (impulse * inv_a);
        b.velocity += n * (impulse * inv_b);

        a.angular_velocity -= dw_a * impulse;
        b.angular_velocity += dw_b * impulse;

        // Apply collision damage only on initial contact pass so wedge escalation doesn't multiply damage
        if pass == 0 {
            let effective = if fixed {
                wall_effective_speed(impulse, 1. / inv_sum)
            } else {
                impulse * inv_sum
            };
            contact.audible = effective > 5.;
            let base_dmg = impact_damage(effective);
            contact.damage = base_dmg;
            if base_dmg > 0. {
                // 0x101d020c/1b stores each split before applying
                // either bumper. Both independent cones can pass.
                contact.damage_a = base_dmg * (inv_a / inv_sum);
                contact.damage_b = base_dmg * (inv_b / inv_sum);
                if a.bumper_hit(p_contact) {
                    contact.structo_bumper = true;
                    contact.damage_a *= 0.2;
                    contact.damage_b *= 3.;
                }
                if b.bumper_hit(p_contact) {
                    contact.structo_bumper = true;
                    contact.damage_b *= 0.2;
                    contact.damage_a *= 3.;
                }
                // Each body bends by its own share (0x101d1772, 0x101d1ed0).
                a.crush(p_contact, n, contact.damage_a);
                b.crush(p_contact, -n, contact.damage_b);
            }
        }
    }

    if a.apply_damage(contact.damage_a, a.id ^ b.id) {
        a.crash_death = Some(Some(b.id));
    }
    if b.apply_damage(contact.damage_b, b.id ^ (a.id << 1)) {
        b.crash_death = Some(Some(a.id));
    }

    // 0x101d0e2b: each live body receives the full kick, independent of mass.
    if pass > 0 && !a.destroyed && !b.destroyed {
        let kick = kick_dir * KICKS[pass];
        if inv_a > 0.0 {
            a.velocity += kick;
        }
        if inv_b > 0.0 {
            b.velocity -= kick;
        }
    }

    Some(contact)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FIXED_DT;
    use i82_formats::mrm::{MrmBounds, MrmTerrain, MrmTile};

    #[test]
    fn wave136_steer_and_lock() {
        let mut sim = tire_session();
        let car = &mut sim.vehicles[0];
        let mut axis = Vec::new();
        for (steer, analog) in [
            (0.75, false),
            (1., false),
            (1., false),
            (-1., false),
            (-0.75, false),
            (0.125, true),
            (0., true),
        ] {
            step_vehicle(
                car,
                VehicleInput {
                    steer,
                    steer_is_analog: analog,
                    ..Default::default()
                },
                &sim.world,
                FIXED_DT,
            );
            axis.push(car.steer_axis);
        }
        assert_eq!(axis, [0., 0.3, 0.3 + 2. * FIXED_DT, -0.3, -0.25, 0.125, 0.]);
        assert_eq!(front_lock(1., 50.), front_lock(1., -50.));
        assert_eq!(front_lock(1., 50.), std::f32::consts::FRAC_PI_4 * 0.1);
        assert_eq!(brake_request(1e-5, false, 6000., 0.5, 10.), None);
        assert_eq!(brake_request(0., true, 6000., 0.5, -10.), Some(12000.));
        assert_eq!(brake_request(0., true, 6000., 0.5, 1.), Some(-3600.0002));
        car.reset_at(Vec3::new(32., 0., 32.), Quat::IDENTITY);
        car.velocity = Vec3::Z * 2.;
        car.engine_running = false;
        step_vehicle(
            car,
            VehicleInput {
                handbrake: true,
                ..Default::default()
            },
            &sim.world,
            FIXED_DT,
        );
        let brakes = car.contact_sample.brakes;
        assert_eq!(car.wheel_skidding, [false, false, true, true]);
        assert_eq!(&brakes[..2], &[0., 0.]);
        assert!(brakes[2] < 0. && brakes[2] == brakes[3]);
        step_vehicle(car, VehicleInput::default(), &sim.world, FIXED_DT);
        assert_eq!(car.wheel_skidding, [false; 4]);
        car.reset_at(Vec3::new(32., 15., 32.), Quat::from_rotation_z(0.6));
        step_vehicle(
            car,
            VehicleInput {
                handbrake: true,
                steer: 1.,
                ..Default::default()
            },
            &sim.world,
            FIXED_DT,
        );
        assert!(!car.grounded && !car.skidding);
        assert_eq!(car.angular_velocity, Vec3::ZERO);
        println!(
            "MISSION w136 steer {axis:?} brake {:08x} roll {:08x}",
            brakes[2].to_bits(),
            car.roll.to_bits()
        );
    }

    #[test]
    fn wave112_contact_bias_bumper_cone_and_audio_gate() {
        assert_eq!(closing_speed(-0.001), 0.001);
        assert_eq!(closing_speed(-0.0005), 0.0015);
        let mut car = VehicleState::spawn(
            1,
            1,
            "Bumper",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        car.spec.has_front_bumper = true;
        for z in [0.8319_f32, 0.8321] {
            assert_eq!(
                car.bumper_hit(Vec3::new((1. - z * z).sqrt(), 0., z)),
                z > 0.832
            );
        }
        for (speed, pass, audible) in [(2.72, 0, false), (2.73, 0, true), (25., 1, false)] {
            let mut a = car.clone();
            a.velocity.z = speed;
            let mut b = car.clone();
            b.id = 2;
            b.position.z = 5.;
            let hit =
                resolve_vehicle_contact(&mut a, &mut b, pass, std::cmp::Ordering::Equal, None)
                    .unwrap();
            assert_eq!(hit.audible, audible);
            assert_eq!((hit.damage_a, hit.damage_b), (0., 0.));
        }
    }

    #[test]
    fn wave110_landing_roll_is_conditional_and_sequential() {
        let mut car = VehicleState::spawn(
            1,
            1,
            "Landing",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        car.roll_suspension_damage(3000., true);
        car.roll_suspension_damage(5400., false);
        assert_eq!(car.damage_rng, RETAIL_SEED);
        // Remainders 36 and 26 straddle the strict 36% threshold.
        car.roll_suspension_damage(5400., true);
        assert_eq!(car.internal_damage.suspension, 0.);
        car.roll_suspension_damage(5400., true);
        assert_eq!(car.internal_damage.suspension, 0.25);
        car.roll_suspension_damage(3001., true);
        assert_eq!(car.damage_rng & 0x7fff, 32435);
        car.roll_suspension_damage(10000., true);
        assert_eq!(car.damage_rng & 0x7fff, 6941);
        assert_eq!(car.internal_damage.suspension, 0.5);
        car.internal_damage.suspension = 1.;
        car.roll_suspension_damage(10000., true);
        assert_eq!(car.internal_damage.brakes, 0.25);
    }

    #[test]
    fn wave134_starter() {
        let mut car = VehicleState::spawn(
            1,
            1,
            "Starter",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let mut successes = [0; 5];
        for (tier, count) in successes.iter_mut().enumerate() {
            car.internal_damage.engine = tier as f32 * 0.25;
            // Select one seed for each possible rand()%4 result.
            for seed in [0, 1, 3, 4] {
                car.engine_running = false;
                car.ignition_delay = 0.;
                car.starter_rng = seed;
                car.start_engine();
                *count += u8::from(car.engine_running);
                assert_eq!(car.ignition_delay, if car.engine_running { 1. } else { 3. });
            }
        }
        assert_eq!(successes, [4, 3, 2, 1, 0]);
        println!("DAMAGE w134 starter {successes:?}");
    }

    #[test]
    fn wave110_engine_curve_and_independent_radii() {
        let mut spec = VehiclePhysicsSpec::fallback_muscle();
        spec.wheel_offsets[2].y = 0.5;
        spec.wheel_offsets[3].y = 0.25;
        assert_eq!(spec.rest_droops()[2], 2. * spec.rest_droops()[3]);
        let power = |rpm, gear, burnout| {
            engine_power_watts(&spec, rpm, gear, burnout) / (746. * spec.engine_power)
        };
        for (rpm, gear, burnout, expected) in [
            (3500., -1, false, 1.),
            (4250., -1, false, 0.75),
            (5100., -1, false, 0.),
            (4000., 1, true, 2.),
            (5000., 1, false, 1.),
            (6000., 1, false, 0.5),
            (6500., 1, false, 0.),
        ] {
            assert!((power(rpm, gear, burnout) - expected).abs() < 1e-5);
        }
    }

    #[test]
    fn wave109_brake_and_corner_share_the_current_limit() {
        assert_eq!(friction_circle(3., -4., 5.), (3., -4.));
        let clipped = friction_circle(-6., 8., 5.);
        assert!((clipped.0 + 3.).abs() < 0.00003 && (clipped.1 - 4.).abs() < 0.00003);
        assert_eq!(
            friction_circle(6., -8., 2.5),
            (-clipped.0 * 0.5, -clipped.1 * 0.5)
        );
        assert_eq!(friction_circle(0., 0., 0.), (0., 0.));
    }

    #[test]
    fn wave132_springs_and_scrape_box() {
        let mut spec = VehiclePhysicsSpec::fallback_muscle();
        spec.bbox_min = Vec3::new(-2., -0.8, -3.);
        spec.bbox_max = Vec3::new(1., 1.75, 4.);
        spec.bbox_bottom_offset = 0.125;
        let corners = spec.scrape_corners();
        assert_eq!(corners[0], Vec3::new(-1.94, 0.625, -2.84));
        assert_eq!(corners[7], Vec3::new(0.94, 1.75, 3.92));
        for i in 0..4 {
            assert_eq!(corners[i].with_y(1.75), corners[i + 4]);
        }
        let mut history = 0.;
        let strike = spring_load(100., 10., 0.5, &mut history, 0.0125);
        assert_eq!(strike, 450.);
        assert_eq!(spring_load(100., 10., 0.25, &mut history, 0.0125), -175.);
        assert_eq!(history, 0.25);
        assert_eq!(spring_load(100., 10., 0.5, &mut history, 0.0001), 50.);
        assert_eq!(spring_load(100., 10., 0.5, &mut history, 0.0125), 50.);
        // A skidding tire still uses grip for gain. The active limit
        // applies to both signs, with zero demand at exact rest.
        for sign in [-1., 1.] {
            assert_eq!(lateral_force(sign * 0.01, 100., 50., false, 0.0001), -sign);
            assert_eq!(
                lateral_force(sign * 0.01, 100., 50., true, 0.0001),
                -12. * sign
            );
            assert_eq!(lateral_force(sign, 100., 50., true, 0.0001), -50. * sign);
            let slip = sign * 0.001;
            let residual = slip + 4. * 0.01 * lateral_force(slip, 100., 50., true, 0.01);
            assert!(residual.abs() < 1e-9);
        }
        assert_eq!(lateral_force(0., 100., 50., true, 0.01), 0.);
        println!(
            "DAMAGE w132 suspension {strike} {:?} {:?}",
            corners[0], corners[7]
        );
    }

    #[test]
    fn wave131_contact_limits() {
        let wall = Vec3::X;
        let sliding = Vec3::new(-5., 0., 10.);
        assert_eq!(scrape_force(sliding, wall, 0., false, 10.), Vec3::ZERO);
        assert_eq!(
            scrape_force(sliding, wall, -0.5, false, 10.),
            -Vec3::Z * 10.
        );
        assert_eq!(scrape_force(sliding, wall, 1., true, 10.), -Vec3::Z * 20.);
        for speed in [20., 40.] {
            assert_eq!(
                scrape_force(Vec3::X * speed, Vec3::Y, -1., false, 10.),
                -Vec3::X * 40.
            );
        }
        let slow = Vec3::X * 0.1_f32.next_down();
        assert_eq!(scrape_force(slow, Vec3::Y, -1., false, 10.), Vec3::ZERO);
        let spin = Vec3::new(3., -4., 0.);
        assert_eq!(limit_spin(spin), spin);
        let capped = limit_spin(2. * spin);
        assert!(capped.length() < 5. && capped.distance(spin) < 1e-6);
        assert_eq!(grade_grip(0.866), 0.);
        let slope = grade_grip(0.866_f32.next_up());
        assert_eq!(slope, 4.2371607e-7);
        let forces = friction_circle(-6., 8., 5.);
        assert_eq!(forces.0.to_bits(), 0xc040_0056);
        assert_eq!(forces.1.to_bits(), 0x4080_0039);
        println!(
            "DAMAGE w131 limits {:08x?} {:08x} {forces:?}",
            capped.to_array().map(f32::to_bits),
            slope.to_bits()
        );
    }

    #[test]
    fn wave108_static_damage_thresholds() {
        assert_eq!(wall_effective_speed(100_000., 100_000.), 2.);
        assert_eq!(impact_damage(20.), 0.);
        assert_eq!(impact_damage(21.), 105.);
        assert_eq!(impact_damage(60.), 12_000.);
        assert_eq!(impact_damage(120.), 12_000.);
    }

    fn ramp_world(setup: impl FnOnce(&mut MrmTerrain)) -> Option<SimWorld> {
        use i82_formats::ascii::{decode_i82_text, parse_msa};
        use i82_vfs::{LocalDirProvider, VfsProvider};
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return None;
        }
        let vfs = LocalDirProvider::open(dir).unwrap();
        let mut msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        // Hold the SBX placement and elevation fixed. Force the underlying
        // texture IDs because the supplied terrain has no SL quadrants.
        msa.roads.clear();
        msa.objects
            .retain(|p| p.file.eq_ignore_ascii_case("a_eramp1.stf"));
        let mut terrain = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        setup(&mut terrain);
        let world = SimWorld::from_arena("m10.msa", &msa, terrain, &vfs);
        assert_eq!(world.mesh_colliders.len(), 1);
        assert_eq!(world.mesh_colliders[0].floor_tris.len(), 10);
        Some(world)
    }

    fn split_ramp(swap: bool, second: &str) -> Option<SimWorld> {
        ramp_world(|terrain| {
            terrain.textures[0].name = "tSL_test.bmp".into();
            terrain.textures[1].name = second.into();
            for tile in &mut terrain.tiles {
                tile.texture_indices = [i32::from((tile.z0 >= 2176) != swap); 4];
            }
        })
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave82_braking_seam() {
        braking_seam(0.);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave83_diagonal_braking_seam() {
        braking_seam(0.36);
        braking_seam(-0.36);
    }

    fn aligned_ramp(swap: bool) -> Option<(SimWorld, Vec3)> {
        aligned_material_ramp(swap, "tAS_test.bmp")
    }

    fn aligned_material_ramp(swap: bool, second: &str) -> Option<(SimWorld, Vec3)> {
        let mut world = split_ramp(swap, second)?;
        // Rigidly align the shared level edge with the terrain tile boundary.
        let tris = &world.mesh_colliders[0].floor_tris;
        let center = tris[8].a.midpoint(tris[9].c);
        let downhill = tris[8].normal.with_y(0.).normalize();
        let across = Vec3::Y.cross(downhill);
        let origin = Vec3::new(center.x, center.y, 2176.);
        let align = |p: Vec3| {
            let d = p - center;
            origin + Vec3::new(d.dot(across), d.y, d.dot(downhill))
        };
        let aligned = tris
            .iter()
            .map(|t| crate::mission::wave66::triangle(align(t.a), align(t.b), align(t.c)))
            .collect();
        world.mesh_colliders[0] =
            crate::world::make_mesh_collider(None, "ramp".into(), true, aligned, vec![]).unwrap();
        let tris = &world.mesh_colliders[0].floor_tris;
        assert_eq!(tris[8].a, tris[6].b);
        assert_eq!(tris[9].c, tris[6].c);
        assert_eq!(tris[8].a.z, 2176.);
        assert_eq!(tris[9].c.z, 2176.);
        Some((world, origin))
    }

    fn seam_probe(
        world: &SimWorld,
        origin: Vec3,
        swap: bool,
        car: &VehicleState,
        i: usize,
    ) -> (bool, f32, f32, u8) {
        let tris = &world.mesh_colliders[0].floor_tris;
        let r = car.spec.wheel_radii()[i];
        let hub = car.position + car.rotation * car.spec.wheel_offsets[i];
        let probe = hub - car.up() * (r + car.spec.rest_droops()[i]);
        let c = world.wheel_contact(hub - car.up() * r + car.up() * (0.2 * r), probe);
        let steep = probe.z < 2176.;
        let normal = tris[if steep { 8 } else { 6 }].normal;
        let height = origin.y - (probe - origin).with_y(0.).dot(normal) / normal.y;
        assert!(c.on_driveable_prop && c.height > probe.y && c.damage_per_sec == 0.);
        assert!(c.normal.distance(normal) < 0.000002);
        let expected = if steep != swap {
            (1., 0., 10)
        } else {
            (2.1, 0.01, 1)
        };
        assert_eq!(
            (c.friction, c.rolling_resistance, c.surface_index),
            expected
        );

        let error = (height - c.height).abs();
        println!(
            "wheel {i} z {} y {} err {error} surface {} normal {} prop {} comp {}",
            probe.z,
            c.height,
            c.surface_index,
            c.normal.distance(normal),
            c.on_driveable_prop,
            c.height - probe.y
        );
        (steep, c.height, error, c.surface_index)
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave87_airborne_right_front_audio() {
        crest_audio(false);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave88_oil_slick_crest_audio() {
        crest_audio(true);
    }

    #[test]
    fn wave90_tire_audio_thresholds() {
        for sign in [-1., 1.] {
            assert!(!wheel_slip(false, sign * 5., 0., 0.));
            assert!(wheel_slip(false, sign * 5_f32.next_up(), 0., 0.));
            assert!(!wheel_slip(true, 0., sign, sign * 6.));
            assert!(wheel_slip(true, 0., sign, sign * 6_f32.next_up()));
            assert!(wheel_slip(true, 0., sign, -sign * 2.));
            assert!(!wheel_slip(false, 0., sign, -sign * 2.));
            assert!(!wheel_slip(true, 0., sign, 0.));
        }
        let mut car = VehicleState::spawn(
            1,
            1,
            "Test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        for speed in [1_f32.next_down(), 1., 3., 3_f32.next_up()] {
            // Include the vertical component in the speed gate.
            car.velocity = Vec3::Y * speed;
            for engine in [false, true] {
                car.engine_running = engine;
                for grounded in [false, true] {
                    car.grounded = grounded;
                    for latches in 0..=4 {
                        car.wheel_skidding = std::array::from_fn(|i| grounded && i < latches);
                        for surface in [Some(10), Some(1), None] {
                            car.update_tire_audio(surface);
                            let skid = grounded && latches >= 2 && speed >= 1.;
                            assert_eq!(car.skidding, skid);
                            assert_eq!(car.tire_audio.skid, if skid { surface } else { None });
                            assert_eq!(
                                car.tire_audio.road_noise,
                                if grounded && !engine && speed > 3. {
                                    surface
                                } else {
                                    None
                                }
                            );
                        }
                    }
                }
            }
        }
    }

    // The right front is alone on the far side of both tile boundaries.
    // Water is a synthetic audio type here. Submersion is a separate test.
    fn tire_session() -> crate::SimSession {
        use i82_formats::mrm::{GRID_TILES, MrmSurfaceTexture};
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let mut terrain = audit_world().terrain;
        terrain.bounds.x1 = 64;
        terrain.bounds.z1 = 64;
        terrain
            .tiles
            .resize(GRID_TILES + 2, terrain.tiles[0].clone());
        let mut materials = String::new();
        for (id, name, friction) in [
            ("OL", "Concrete", 0.3),
            ("SL", "Ice", 1.),
            ("DR", "Dirt", 1.7),
            ("WT", "Water", 1.),
        ] {
            terrain.textures.push(MrmSurfaceTexture {
                name: format!("t{id}_test.bmp"),
            });
            materials.push_str(&format!("Surface_Quality_Info {{\nId: {id}\nFriction: {friction}\nRolling_Resistance: 0.01\nDamage: 15\nSurface_Audio_Type: {name}\n}}\n"));
        }
        vfs.insert("terr_sq.def", materials);
        let mut sim =
            crate::SimSession::from_arena("flat.msa", &Default::default(), terrain, &vfs, None);
        let i = sim.player_vehicle_index().unwrap();
        let car = &mut sim.vehicles[i];
        car.spec = VehiclePhysicsSpec::fallback_muscle();
        car.reset_at(Vec3::new(32., 0., 32.), Quat::IDENTITY);
        car.engine_running = true;
        sim
    }

    #[test]
    fn wave98_wheel_material_does_not_burn_armor() {
        let mut sim = tire_session();
        let i = sim.player_vehicle_index().unwrap();
        let car = &mut sim.vehicles[i];
        car.velocity = Vec3::Z * 12.;
        car.speed_mps = 12.;
        let before = car.armor;
        assert_eq!(sim.world.sample_ground(car.position).damage_per_sec, 15.);
        let ev = step_vehicle(car, VehicleInput::default(), &sim.world, FIXED_DT);
        assert!(car.grounded && car.contact_sample.wheel_n > 0.);
        assert_eq!(ev.surface_damage, 0.);
        assert_eq!(car.armor, before);
    }

    #[test]
    fn wave92_player_tire_material_and_teardown() {
        use i82_formats::mrm::GRID_TILES;
        let mut sim = tire_session();
        let i = sim.player_vehicle_index().unwrap();
        let names = ["Paved-Road", "Ice", "Packed-Dirt", "Water"];
        let silence = TireAudio::default();
        // Retain the same vehicle, latches and previous cue across every
        // change, including both loops active on entry to a null tile.
        for (engine, handbrake) in [
            (false, true),
            (false, false),
            (true, false),
            (true, true),
            (false, true),
        ] {
            // Let the previous crank finish before another ignition change.
            sim.vehicles[i].ignition_delay = 0.;
            for material in [Some(0), Some(1), Some(2), Some(3), None, Some(2)] {
                let tile = &mut sim.world.terrain.tiles[GRID_TILES];
                tile.grid_dim = if material.is_some() { 2 } else { 0 };
                tile.texture_indices.fill(material.unwrap_or(0));
                let car = &mut sim.vehicles[i];
                car.velocity = Vec3::Z * 12.;
                let toggle_engine = engine != car.engine_running;
                step_vehicle(
                    car,
                    VehicleInput {
                        toggle_engine,
                        handbrake,
                        ..Default::default()
                    },
                    &sim.world,
                    FIXED_DT,
                );
                assert_eq!(car.engine_running, engine);
                assert!(car.grounded && !car.in_water);
                assert_eq!(car.skidding, handbrake);
                let surface = material.map(|m| {
                    assert_eq!(
                        sim.world.surface_def(car.surface_index).unwrap().name,
                        names[m as usize]
                    );
                    car.surface_index
                });
                assert_eq!(
                    sim.player_tire_audio(),
                    TireAudio {
                        skid: surface.filter(|_| handbrake),
                        road_noise: surface.filter(|_| !engine),
                    }
                );
            }
        }
        let live = sim.player_tire_audio();
        assert!(live.skid.is_some() && live.road_noise.is_some());
        sim.vehicles[i].mission_hidden = true;
        assert_eq!(sim.player_tire_audio(), silence);
        sim.vehicles[i].mission_hidden = false;
        assert_eq!(sim.player_tire_audio(), live);
        let car = &mut sim.vehicles[i];
        assert!(car.apply_damage(car.armor + car.internal + 1., 4));
        assert_eq!(car.tire_audio, silence);
        assert_eq!(sim.player_tire_audio(), silence);
        // Even stale replicated cues cannot restart a wreck's loops.
        sim.vehicles[i].tire_audio = live;
        assert_eq!(sim.player_tire_audio(), silence);
    }

    #[test]
    fn wave92_player_tire_wet_transitions() {
        let mut sim = tire_session();
        let i = sim.player_vehicle_index().unwrap();
        sim.vehicles[i].engine_running = false;
        for (roll, wet, latches) in [
            (0., false, [true; 4]),
            (0.08, true, [true, false, true, false]),
            (0., false, [true; 4]),
            (-0.08, true, [false, true, false, true]),
            (0., true, [false; 4]),
            (0., false, [true; 4]),
        ] {
            sim.world.water_level = if wet { 0.02 } else { 0. };
            // Reapply the same lateral load without resetting skid history.
            let car = &mut sim.vehicles[i];
            car.position = Vec3::new(32., 0., 32.);
            car.rotation = Quat::from_rotation_z(roll);
            car.angular_velocity = Vec3::ZERO;
            car.prev_wheel_comp = [0.; 4];
            car.velocity = Vec3::X * 12.;
            step_vehicle(
                car,
                VehicleInput {
                    handbrake: true,
                    ..Default::default()
                },
                &sim.world,
                FIXED_DT,
            );
            assert_eq!(car.in_water, wet);
            assert_eq!(car.wheel_skidding, latches);
            let surface = car.surface_index;
            assert_eq!(
                sim.player_tire_audio(),
                TireAudio {
                    skid: (latches != [false; 4]).then_some(surface),
                    road_noise: Some(surface),
                }
            );
        }
    }

    #[test]
    fn wave93_tire_material_on_water_exit() {
        use i82_formats::mrm::GRID_TILES;
        let mut sim = tire_session();
        let i = sim.player_vehicle_index().unwrap();
        sim.vehicles[i].engine_running = false;
        // Change the right-front tile on the same tick that the wheels
        // leave the water. Cover a dry exit with and without renewed slip.
        for (wet, lateral, material, name) in [
            (false, true, 0, "Paved-Road"),
            (false, true, 1, "Ice"),
            (true, true, 2, "Packed-Dirt"),
            (false, true, 1, "Ice"),
            (true, true, 0, "Paved-Road"),
            (false, false, 2, "Packed-Dirt"),
            (false, true, 0, "Paved-Road"),
        ] {
            sim.world.terrain.tiles[GRID_TILES]
                .texture_indices
                .fill(material);
            sim.world.water_level = if wet { 0.02 } else { 0. };
            let car = &mut sim.vehicles[i];
            car.position = Vec3::new(32., 0., 32.);
            car.rotation = Quat::IDENTITY;
            car.angular_velocity = Vec3::ZERO;
            car.velocity = if lateral { Vec3::X } else { Vec3::Z } * 12.;
            step_vehicle(car, VehicleInput::default(), &sim.world, FIXED_DT);
            assert!(car.grounded && !car.engine_running);
            assert_eq!(car.in_water, wet);
            let skid = lateral && !wet;
            assert_eq!(car.wheel_skidding, [skid; 4]);
            let surface = car.surface_index;
            assert_eq!(sim.world.surface_def(surface).unwrap().name, name);
            assert_eq!(
                sim.player_tire_audio(),
                TireAudio {
                    skid: skid.then_some(surface),
                    road_noise: Some(surface),
                }
            );
        }
    }

    #[test]
    fn wave93_tire_carjack_and_respawn() {
        use crate::{PlayerCommand, world::SpawnPoint};
        use i82_formats::mrm::GRID_TILES;
        let mut sim = tire_session();
        // Keep both real doors inside the world (local z = -0.31).
        sim.vehicles[0].position.z = 33.;
        let silence = TireAudio::default();
        let i = sim.player_vehicle_index().unwrap();
        let mut other = sim.vehicles[i].clone();
        other.id = 99;
        other.team = 1;
        other.seat_driver(false, None);
        other.reset_at(Vec3::new(42., 0., 32.), Quat::IDENTITY);
        let j = sim.vehicles.len();
        sim.vehicles.push(other);
        sim.vehicle_weapons.push(vec![]);
        sim.vehicle_specials.push(vec![]);
        let switch = PlayerCommand {
            vehicle: VehicleInput {
                handbrake: true,
                ..Default::default()
            },
            toggle_exit_enter: true,
            ..Default::default()
        };
        for (index, tile) in [(i, GRID_TILES), (j, GRID_TILES + 1)] {
            sim.world.terrain.tiles[tile]
                .texture_indices
                .fill(i32::from(index == j));
            let car = &mut sim.vehicles[index];
            // The handbrake can latch the rear wheels below the 5 m/s
            // boarding limit, where pure lateral slip would release.
            car.velocity = Vec3::Z * 4.5;
            car.engine_running = false;
            step_vehicle(car, switch.vehicle, &sim.world, FIXED_DT);
            assert!(car.tire_audio.skid.is_some() && car.tire_audio.road_noise.is_some());
            if index == i {
                assert_eq!(sim.player_tire_audio(), sim.vehicles[i].tire_audio);
                sim.step(FIXED_DT, &switch);
                assert_eq!(sim.player_vehicle_index(), None);
                assert_eq!(sim.player_tire_audio(), silence);
            }
        }
        let ice = sim.vehicles[j].surface_index;
        assert_eq!(sim.world.surface_def(ice).unwrap().name, "Ice");
        assert_ne!(sim.vehicles[i].surface_index, ice);
        assert_eq!(sim.player_tire_audio(), silence);
        // Stage the next tire sample after the exit lock.
        sim.advance_interaction_delay(0.5);
        sim.pedestrian.position = sim.vehicles[j].position + Vec3::X * 2.;
        sim.pedestrian.yaw = -std::f32::consts::FRAC_PI_2;
        sim.step(FIXED_DT, &switch);
        // Boarding trades places: the driver stays car 0, the old car takes the other slot.
        let j = i;
        assert_eq!(sim.player_vehicle_index(), Some(j));
        assert!(sim.vehicles[j].engine_running);
        assert_eq!(
            sim.player_tire_audio(),
            TireAudio {
                skid: Some(ice),
                road_noise: None
            }
        );

        sim.world.spawn_points = vec![SpawnPoint {
            team: 1,
            position: Vec3::new(54., 0., 32.),
            rotation: Quat::IDENTITY,
        }];
        let car = &mut sim.vehicles[j];
        car.engine_running = false;
        car.velocity = Vec3::X * 12.;
        step_vehicle(car, VehicleInput::default(), &sim.world, FIXED_DT);
        let live = car.tire_audio;
        assert_eq!(
            live,
            TireAudio {
                skid: Some(ice),
                road_noise: Some(ice)
            }
        );
        assert!(car.apply_damage(car.armor + car.internal + 1., 4));
        assert_eq!(car.tire_audio, silence);
        assert_eq!(sim.player_tire_audio(), silence);
        for manual in [false, true] {
            let mut run = sim.clone();
            run.vehicles[j].tire_audio = live;
            assert_eq!(run.player_tire_audio(), silence);
            if manual {
                run.respawn_player_vehicle();
            } else {
                run.world.spawn_points[0].team = 0;
                run.mp_auto_respawn = true;
                for _ in 0..=123 {
                    run.step(FIXED_DT, &PlayerCommand::default());
                }
            }
            assert_eq!(run.player_vehicle_index(), Some(j));
            let car = &run.vehicles[j];
            assert!(car.is_active() && car.engine_running && !car.skidding);
            assert_eq!(car.wheel_skidding, [false; 4]);
            assert_eq!(car.tire_audio, silence);
            assert_eq!(run.player_tire_audio(), silence);
        }
    }

    #[test]
    fn wave94_tire_carjack_chain_and_wet_respawn() {
        use crate::{PlayerCommand, world::SpawnPoint};
        use i82_formats::mrm::GRID_TILES;
        let mut sim = tire_session();
        // Keep both real doors inside the world (local z = -0.31).
        sim.vehicles[0].position.z = 33.;
        let first = sim.player_vehicle_index().unwrap();
        let silence = TireAudio::default();
        let switch = PlayerCommand {
            toggle_exit_enter: true,
            vehicle: VehicleInput {
                handbrake: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let driver = first;
        for (id, x, material, name) in [(98, 42., 1, "Ice"), (99, 54., 2, "Packed-Dirt")] {
            // Keep the tire samples fixed while the handoff clock runs.
            sim.advance_interaction_delay(0.5);
            let car = &mut sim.vehicles[driver];
            car.engine_running = false;
            car.velocity = Vec3::Z * 4.5;
            step_vehicle(car, switch.vehicle, &sim.world, FIXED_DT);
            let old = sim.player_tire_audio();
            assert!(old.road_noise.is_some() && old.skid.is_some());
            sim.world.water_level = 1.4;
            sim.step(FIXED_DT, &switch);
            assert!(!sim.pedestrian.swimming && sim.player_vehicle_index().is_none());
            assert_eq!(sim.player_tire_audio(), silence);
            sim.world.water_level = 0.;
            let mut target = sim.vehicles[first].clone();
            target.id = id;
            target.team = 1;
            target.seat_driver(false, None);
            target.reset_at(Vec3::new(x, 0., 33.), Quat::IDENTITY);
            target.engine_running = false;
            target.velocity = Vec3::Z * 4.5;
            sim.world.terrain.tiles[GRID_TILES + 1]
                .texture_indices
                .fill(material);
            step_vehicle(&mut target, switch.vehicle, &sim.world, FIXED_DT);
            let surface = target.surface_index;
            assert_eq!(sim.world.surface_def(surface).unwrap().name, name);
            assert_ne!(old.skid, Some(surface));
            assert_eq!(
                target.tire_audio,
                TireAudio {
                    skid: Some(surface),
                    road_noise: Some(surface)
                }
            );
            assert!(target.occupied && !target.engine_running);
            sim.advance_interaction_delay(0.5);
            sim.pedestrian.position = target.position + Vec3::X * 2.;
            sim.pedestrian.yaw = -std::f32::consts::FRAC_PI_2;
            sim.vehicles.push(target);
            sim.vehicle_weapons.push(vec![]);
            sim.vehicle_specials.push(vec![]);
            assert_eq!(sim.player_tire_audio(), silence);
            sim.step(FIXED_DT, &switch);
            assert_eq!(sim.player_vehicle_index(), Some(driver));
            assert_eq!(
                sim.player_tire_audio(),
                TireAudio {
                    skid: Some(surface),
                    road_noise: None
                }
            );
        }
        // Swap the material under both live loops immediately before wrecking.
        let car = &mut sim.vehicles[driver];
        car.engine_running = false;
        car.velocity = Vec3::X * 12.;
        for material in [2, 1] {
            sim.world.terrain.tiles[GRID_TILES + 1]
                .texture_indices
                .fill(material);
            step_vehicle(car, VehicleInput::default(), &sim.world, FIXED_DT);
            assert_eq!(
                car.tire_audio,
                TireAudio {
                    skid: Some(car.surface_index),
                    road_noise: Some(car.surface_index)
                }
            );
        }
        assert!(car.apply_damage(car.armor + car.internal + 1., 4));
        assert_eq!(sim.player_tire_audio(), silence);
        let tile = &mut sim.world.terrain.tiles[GRID_TILES + 1];
        tile.heights.copy_from_slice(&[0, 160, 0, 160]);
        tile.texture_indices.fill(3);
        let position = Vec3::new(48., 1., 48.);
        let ground = sim.world.sample_ground(position);
        assert!(ground.normal.x.abs() > 0.04);
        sim.world.water_level = ground.height + 0.25;
        sim.world.spawn_points = vec![SpawnPoint {
            team: 1,
            position,
            rotation: Quat::from_rotation_arc(Vec3::Y, ground.normal),
        }];
        for manual in [false, true] {
            let mut run = sim.clone();
            if manual {
                run.respawn_player_vehicle();
            } else {
                run.world.spawn_points[0].team = 0;
                run.mp_auto_respawn = true;
                for _ in 0..=123 {
                    run.step(FIXED_DT, &PlayerCommand::default());
                }
            }
            assert_eq!(run.player_vehicle_index(), Some(driver));
            assert_eq!(run.player_tire_audio(), silence);
            let car = &mut run.vehicles[driver];
            assert!(car.is_active() && car.engine_running && car.up().dot(ground.normal) > 0.999);
            assert_eq!(car.wheel_skidding, [false; 4]);
            car.velocity = Vec3::Z * 4.5;
            car.engine_running = false;
            step_vehicle(car, switch.vehicle, &run.world, FIXED_DT);
            // A manual reset starts 8 cm high. The reservation path
            // has already settled the tires onto the surface.
            if manual {
                assert!(car.in_water && !car.grounded);
                assert_eq!(car.tire_audio, silence);
                step_vehicle(car, switch.vehicle, &run.world, FIXED_DT);
            }
            assert!(car.in_water && car.grounded && !car.skidding);
            let surface = car.surface_index;
            assert_eq!(run.world.surface_def(surface).unwrap().name, "Water");
            assert_eq!(
                run.player_tire_audio(),
                TireAudio {
                    skid: None,
                    road_noise: Some(surface)
                }
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave90_oil_audio_transition() {
        let Some((world, origin)) = aligned_material_ramp(false, "tOL_test.bmp") else {
            return;
        };
        let p = origin - Vec3::Z * 1.7;
        let deck = world.sample_ground(p.with_y(55.));
        let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal) * Quat::from_rotation_y(0.09);
        let mut car = VehicleState::spawn(
            1,
            1,
            "Test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            p.with_y(deck.height),
            rot,
        );
        car.velocity = rot * Vec3::new(1., 0., 36.);
        for (surface, mu) in [(10, 1.), (1, 0.3)] {
            for timer in [0., FIXED_DT, 4.5] {
                for engine in [false, true] {
                    for handbrake in [false, true] {
                        let mut fork = car.clone();
                        fork.engine_running = engine;
                        fork.threats.oil_slick_timer = timer;
                        step_vehicle(
                            &mut fork,
                            VehicleInput {
                                handbrake,
                                ..Default::default()
                            },
                            &world,
                            FIXED_DT,
                        );
                        let rear = if timer > FIXED_DT { 0.3 } else { 1. };
                        assert_eq!(fork.contact_sample.friction, [1., mu, rear, rear]);
                        assert_eq!(fork.tire_audio.skid, handbrake.then_some(surface));
                        assert_eq!(fork.tire_audio.road_noise, (!engine).then_some(surface));
                    }
                }
            }
            step_vehicle(
                &mut car,
                VehicleInput {
                    handbrake: true,
                    ..Default::default()
                },
                &world,
                FIXED_DT,
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave89_mapped_oil_at_right_front() {
        let Some((world, origin)) = aligned_material_ramp(false, "tOL_test.bmp") else {
            return;
        };
        assert_eq!(world.surface_def(1).unwrap().name, "Paved-Road");
        let p = origin - Vec3::Z * 1.7;
        let deck = world.sample_ground(p.with_y(55.));
        let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal) * Quat::from_rotation_y(0.09);
        let mut car = VehicleState::spawn(
            1,
            1,
            "Test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            p.with_y(deck.height),
            rot,
        );
        car.velocity = rot * Vec3::new(1., 0., 36.);
        let input = VehicleInput {
            handbrake: true,
            ..Default::default()
        };
        // On the second tick only WHRF has crossed. Fork at identical
        // pre-step poses so rear grip cannot change which tile it samples.
        for tick in 0..=1 {
            let hub = car.position + car.rotation * car.spec.wheel_offsets[1];
            let r = car.spec.wheel_radii()[1];
            let probe = hub - car.up() * (r + car.spec.rest_droops()[1]);
            let c = world.wheel_contact(hub - car.up() * (0.8 * r), probe);
            assert!(c.on_driveable_prop && c.height > probe.y);
            assert_eq!(probe.z >= 2176., tick == 1);
            let (mu, audio) = if tick == 0 { (1., 10) } else { (0.3, 1) };
            assert_eq!(
                (c.friction, c.rolling_resistance, c.surface_index),
                (mu, 0., audio)
            );
            for timer in [4.5, FIXED_DT] {
                let mut slick = car.clone();
                slick.threats.oil_slick_timer = timer;
                step_vehicle(&mut slick, input, &world, FIXED_DT);
                let rear = if timer > FIXED_DT { 0.3 } else { 1. };
                assert_eq!(slick.threats.oil_slick_timer, timer - FIXED_DT);
                assert_eq!(slick.contact_sample.friction, [1., mu, rear, rear]);
                assert_eq!(slick.surface_index, audio);
                assert!(slick.wheel_skidding[2] && slick.wheel_skidding[3]);
            }
            step_vehicle(&mut car, input, &world, FIXED_DT);
            assert_eq!(car.contact_sample.friction, [1., mu, 1., 1.]);
            assert_eq!(car.surface_index, audio);
            println!(
                "tick {tick} WHRF Z {} audio {audio} friction {:?}",
                probe.z, car.contact_sample.friction
            );
        }
    }

    fn crest_audio(oil: bool) {
        for swap in [false, true] {
            let Some((mut world, origin)) = aligned_ramp(swap) else {
                return;
            };
            let p = origin - Vec3::Z * 1.7;
            let deck = world.sample_ground(p.with_y(55.));
            let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal)
                * Quat::from_rotation_y(0.09)
                * Quat::from_rotation_x(-0.05)
                * Quat::from_rotation_z(-0.10);
            let mut car = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                p.with_y(deck.height + 0.115),
                rot,
            );
            car.velocity = Quat::from_rotation_arc(Vec3::Y, deck.normal) * Vec3::Z * 36.;
            let input = VehicleInput {
                handbrake: true,
                ..Default::default()
            };
            for blown in [false, true] {
                let mut car = car.clone();
                car.wheel_blown[1] = blown;
                let (near, far) = if swap { (1, 10) } else { (10, 1) };
                for tick in 0..3 {
                    let probes = std::array::from_fn::<_, 4, _>(|i| {
                        let r = car.spec.wheel_radii()[i];
                        let hub = car.position + car.rotation * car.spec.wheel_offsets[i];
                        let probe = hub - car.up() * (r + car.spec.rest_droops()[i]);
                        let c = world.wheel_contact(hub - car.up() * (0.8 * r), probe);
                        (probe.z, c.height - probe.y, c.surface_index)
                    });
                    if tick == 1 {
                        assert_eq!(probes.map(|p| p.2), [near, far, near, near]);
                        assert_eq!(probes.map(|p| p.1 > 0.), [true, false, true, true]);
                        if oil {
                            // The rear +0x24c timers replace only their +0x170
                            // materials. WHRF still supplies both audio cues.
                            car.threats.oil_slick_timer = 4.5;
                        }
                        // Fork at the same seam with the other three wheels
                        // lifted, or the WHRF terrain tile missing altogether.
                        let mut jump = car.clone();
                        jump.position.y += 1.;
                        step_vehicle(&mut jump, input, &world, FIXED_DT);
                        assert!(!jump.grounded && !jump.skidding);
                        assert_eq!(jump.prev_wheel_comp, [0.; 4]);
                        assert_eq!(jump.surface_index, near);

                        let mut missing = car.clone();
                        let bound = world.terrain.bounds.z1;
                        world.terrain.bounds.z1 = 2176;
                        step_vehicle(&mut missing, input, &world, FIXED_DT);
                        world.terrain.bounds.z1 = bound;
                        assert!(missing.grounded && missing.skidding);
                        assert_eq!(missing.surface_index, near);
                    }
                    let mut dry = car.clone();
                    dry.threats.oil_slick_timer = 0.;
                    step_vehicle(&mut dry, input, &world, FIXED_DT);
                    step_vehicle(&mut car, input, &world, FIXED_DT);
                    if oil && tick == 1 {
                        assert_eq!(car.contact_sample.loads, dry.contact_sample.loads);
                        let road = if swap { 2.1 } else { 1. };
                        assert_eq!(car.contact_sample.friction, [road, 0., 0.3, 0.3]);
                        assert_eq!(dry.contact_sample.friction, [road, 0., road, road]);
                        assert_eq!(car.surface_index, dry.surface_index);
                        // Advance to the last oil tick at the same crest.
                        car.threats.oil_slick_timer = FIXED_DT;
                    } else if oil && tick == 2 {
                        assert_eq!(car.threats.oil_slick_timer, 0.);
                        assert_eq!(car.contact_sample.friction, dry.contact_sample.friction);
                        assert!(car.contact_sample.friction[2..].iter().any(|&mu| mu > 0.3));
                    }
                    println!(
                        "{swap} {tick} {probes:?} loads {:?} audio {} skid {:?}",
                        car.contact_sample.loads, car.surface_index, car.wheel_skidding
                    );
                    assert_eq!(car.surface_index, if tick == 0 { near } else { far });
                    if tick == 1 {
                        assert!(car.grounded && car.skidding);
                        assert_eq!(
                            car.contact_sample.loads.map(|x| x > 0.),
                            [true, false, true, true]
                        );
                        assert_eq!(car.wheel_skidding, [false, false, true, true]);
                    } else if tick == 2 {
                        assert!(car.contact_sample.loads[1] > 0.);
                    }
                }
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave86_both_rears_rebound_at_seam() {
        for (swap, speed, crossing) in [(false, 36., 8), (true, 40., 7)] {
            let Some((world, origin)) = aligned_ramp(swap) else {
                return;
            };
            let p = origin - Vec3::Z * 1.7;
            let deck = world.sample_ground(p.with_y(55.));
            let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal) * Quat::from_rotation_y(0.09);
            // Begin in compression. Let the springs rebound under braking
            // without rewriting the suspension history between steps.
            let mut car = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                p.with_y(deck.height - 0.16),
                rot,
            );
            car.velocity = rot * Vec3::new(1., 0., speed);
            let input = VehicleInput {
                brake: 0.8,
                ..Default::default()
            };
            let crossings = [2, 1, crossing, crossing];
            let mut previous = [None; 4];
            let mut max_step = 0_f32;
            let mut max_error = 0_f32;
            for tick in 0..=crossing + 6 {
                let mut surfaces = [0; 4];
                for (i, expected) in crossings.into_iter().enumerate() {
                    let (steep, height, error, surface) = seam_probe(&world, origin, swap, &car, i);
                    assert_eq!(steep, tick < expected);
                    if let Some(y) = previous[i].replace(height) {
                        assert!(height < y);
                        max_step = max_step.max(y - height);
                    }
                    max_error = max_error.max(error);
                    surfaces[i] = surface;
                }
                let forward = car.forward();
                let speed = car.velocity.dot(forward);
                step_vehicle(&mut car, input, &world, FIXED_DT);
                let sample = car.contact_sample;
                let decel = (speed - car.velocity.dot(forward)) / FIXED_DT;
                println!(
                    "swap {swap} tick {tick} loads {:?} brakes {:?} omega {} slip {} decel {decel} audio {}",
                    sample.loads,
                    sample.brakes,
                    car.angular_velocity.length(),
                    car.velocity.dot(car.right()),
                    car.surface_index
                );
                assert!(car.grounded && car.braking);
                assert!(car.angular_velocity.length() < 1.5);
                if tick > crossing {
                    assert!(decel > 0. && car.velocity.dot(car.right()).abs() < 0.25);
                }
                assert_eq!(car.surface_index, surfaces[1]);
                if tick == 1 {
                    assert_ne!(surfaces[0], surfaces[1]);
                    assert_eq!(surfaces[0], surfaces[3]);
                }
                for (i, load) in sample.loads.into_iter().enumerate() {
                    // One rear may keep a last 1 kN of its 140 kN as the rebound starts or ends.
                    if (i == 2 && tick == 1) || (i == 3 && tick == crossing) {
                        assert!(load < 1500.);
                        continue;
                    }
                    let unloaded = i >= 2 && (1..=crossing).contains(&tick);
                    assert_eq!(load == 0., unloaded);
                    if unloaded || tick < crossings[i] {
                        assert_eq!(sample.brakes[i], 0.);
                    } else {
                        assert!(sample.brakes[i] < 0.);
                    }
                }
            }
            assert!(max_error < 0.00001 && max_step < 0.28);
            assert!(car.velocity.dot(car.right()).abs() < 0.03);
            println!("swap {swap} max step {max_step} max error {max_error}");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave84_downhill_braking_seam() {
        downhill_braking_seam(false);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave85_mirrored_downhill_braking_seam() {
        downhill_braking_seam(true);
    }

    fn downhill_braking_seam(mirror: bool) {
        let sign = if mirror { -1. } else { 1. };
        let rear = if mirror { 2 } else { 3 };
        // Choose the run-up on each material so the last spring rebounds
        // across the seam without modifying compression history.
        for (swap, distance, speed, ticks) in [(false, 2.7, 32., 19), (true, 1.8, 28., 17)] {
            let Some((world, origin)) = aligned_ramp(swap) else {
                return;
            };
            let p = origin - Vec3::Z * distance;
            let deck = world.sample_ground(p.with_y(55.));
            let rot =
                Quat::from_rotation_arc(Vec3::Y, deck.normal) * Quat::from_rotation_y(sign * 0.54);
            let mut car = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                p.with_y(deck.height),
                rot,
            );
            car.velocity = rot * Vec3::new(sign * 3., 0., speed);
            let input = VehicleInput {
                brake: 0.8,
                ..Default::default()
            };

            let mut expected = if swap { [5, 2, 13, 10] } else { [7, 5, 15, 12] };
            if mirror {
                expected.swap(0, 1);
                expected.swap(2, 3);
            }
            let recontact = expected[rear] + 1;
            let switch = expected[1];
            let mut previous = [None; 4];
            let mut crossed = [None; 4];
            let mut unloaded = vec![];
            let mut max_error = 0_f32;
            let mut max_step = 0_f32;
            for tick in 0..ticks {
                let mut surfaces = [0; 4];
                for i in 0..4 {
                    let (steep, height, error, surface) = seam_probe(&world, origin, swap, &car, i);
                    if !steep {
                        crossed[i].get_or_insert(tick);
                    }
                    assert_eq!(steep, crossed[i].is_none());
                    if let Some(y) = previous[i].replace(height) {
                        assert!(height < y);
                        max_step = max_step.max(y - height);
                    }
                    surfaces[i] = surface;
                    max_error = max_error.max(error);
                }
                let forward = car.forward();
                let lateral = -car.right() * sign;
                let slip = car.velocity.dot(lateral);
                let mut coast = car.clone();
                step_vehicle(&mut coast, VehicleInput::default(), &world, FIXED_DT);
                let before = car.velocity.dot(forward);
                let old = car.surface_index;
                let events = step_vehicle(&mut car, input, &world, FIXED_DT);
                assert!(car.braking && before > 4. && events.surface_damage == 0.);
                let sample = car.contact_sample;
                let decel = (before - car.velocity.dot(forward)) / FIXED_DT;
                let lateral_decel = (slip - car.velocity.dot(lateral)) / FIXED_DT;

                let brake = (coast.velocity - car.velocity).dot(forward) / FIXED_DT;
                assert!(
                    sample
                        .loads
                        .iter()
                        .enumerate()
                        .all(|(i, &load)| i == rear || load > 0.)
                );
                if sample.loads[rear] == 0. {
                    unloaded.push(tick);
                }
                // Above the 30 degree cutoff the wheels exert no service
                // brake force. A rebound must still be silent below it.
                for (i, force) in sample.brakes.into_iter().enumerate() {
                    if crossed[i].is_some() && sample.loads[i] > 0. {
                        assert!(force < 0.);
                    } else {
                        assert_eq!(force, 0.);
                    }
                }
                if tick < expected[0].min(expected[1]) {
                    assert!(brake.abs() < 0.0001 && decel < 0.);
                } else {
                    assert!(brake > 0.);
                }
                let loaded = if sample.loads[3] > 0. { 3 } else { 2 };
                assert_eq!(car.surface_index, surfaces[1]);
                if tick > 0 {
                    assert_eq!(old != car.surface_index, tick == switch);
                }
                assert!(car.grounded && car.angular_velocity.length() < 1.5);
                if tick < recontact {
                    assert!(lateral_decel > 0. || slip.abs() < 0.15);
                } else {
                    assert!(slip.abs() < 0.12 && lateral_decel.abs() < 5.);
                    assert!(decel > 0. && sample.loads[rear] > 0.);
                }
                if tick == expected[rear] || tick == recontact {
                    assert_ne!(surfaces[2], surfaces[3]);
                    let right = mirror || swap || tick == recontact;
                    assert_eq!(loaded, if right { 3 } else { 2 });
                }
                println!(
                    "run {swap} tick {tick} speed {before} decel {decel} brake {brake} lat {lateral_decel} slip {slip} audio {old} -> {} surfaces {surfaces:?} loads {:?} brakes {:?} omega {} comp {}",
                    car.surface_index,
                    sample.loads,
                    sample.brakes,
                    car.angular_velocity.length(),
                    car.prev_wheel_comp[rear]
                );
            }
            assert_eq!(crossed, expected.map(Some));
            let start = if swap { 3 } else { 7 };
            // On the shallower break the wheel takes load again one tick sooner.
            let end = recontact - usize::from(swap);
            assert_eq!(unloaded, (start..end).collect::<Vec<_>>());
            assert!(max_error < 0.00001 && max_step < 0.19);
            println!(
                "run {swap} unloaded {unloaded:?} crossings {crossed:?} max step {max_step} err {max_error}"
            );
        }
    }

    fn braking_seam(angle: f32) {
        for swap in [false, true] {
            let Some((world, origin)) = aligned_ramp(swap) else {
                return;
            };
            let p = origin + Vec3::Z * 2.7;
            let deck = world.sample_ground(p.with_y(55.));
            let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal)
                * Quat::from_rotation_y(std::f32::consts::PI + angle);
            let mut car = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                p.with_y(deck.height),
                rot,
            );
            car.velocity = rot * Vec3::new(3., 0., 22.);
            let input = VehicleInput {
                brake: 0.8,
                ..Default::default()
            };
            let mut crossed = [None; 4];
            let mut previous_brake = [0.; 4];
            let mut switched = None;
            let mut last = [None; 4];
            let mut max_step = 0_f32;
            let mut max_error = 0_f32;
            let mut unloaded = vec![];
            let mut split_rebounds = 0;
            for tick in 0..25 {
                let mut surfaces = [0; 4];
                for i in 0..4 {
                    let (steep, height, error, surface) = seam_probe(&world, origin, swap, &car, i);
                    if steep && crossed[i].is_none() {
                        assert!(
                            previous_brake[i] < 0.,
                            "wheel {i} must be braking into the seam"
                        );
                        crossed[i] = Some(tick);
                    }
                    assert_eq!(steep, crossed[i].is_some());
                    if let Some(y) = last[i].replace(height) {
                        max_step = max_step.max((height - y).abs());
                    }
                    max_error = max_error.max(error);
                    surfaces[i] = surface;
                }
                let forward = car.forward();
                if tick == 5 && angle == 0. {
                    // Give the rear springs a rebound stroke. Their probes
                    // still touch the old material, but exert no force.
                    let mut rebound = car.clone();
                    rebound.prev_wheel_comp[2..].fill(0.5);
                    step_vehicle(&mut rebound, input, &world, FIXED_DT);
                    assert_eq!(rebound.contact_sample.loads[2..], [0.; 2]);
                    assert!(rebound.contact_sample.loads[1] > 0.);
                    assert_ne!(surfaces[1], surfaces[3]);
                    assert_eq!(rebound.surface_index, surfaces[1]);
                }
                if surfaces[2] != surfaces[3] {
                    // When the rear wheels straddle the break, unload just
                    // the last one. Its probe still reports the other material.
                    let mut rebound = car.clone();
                    rebound.prev_wheel_comp[3] = 0.5;
                    step_vehicle(&mut rebound, input, &world, FIXED_DT);
                    let loads = rebound.contact_sample.loads;
                    assert!(loads[..3].iter().all(|&load| load > 0.));
                    assert_eq!(loads[3], 0.);
                    assert_eq!(rebound.contact_sample.brakes[3], 0.);
                    assert_eq!(rebound.surface_index, surfaces[1]);
                    println!(
                        "tick {tick} rear rebound audio {} loads {loads:?}",
                        rebound.surface_index
                    );
                    split_rebounds += 1;
                }
                let lateral = -car.right();
                let slip = car.velocity.dot(lateral);
                let mut coast = car.clone();
                step_vehicle(&mut coast, VehicleInput::default(), &world, FIXED_DT);
                let before = car.velocity.dot(forward);
                let old = car.surface_index;
                let events = step_vehicle(&mut car, input, &world, FIXED_DT);
                assert!(car.braking && before > 4. && events.surface_damage == 0.);
                let sample = car.contact_sample;
                if sample.loads.contains(&0.) {
                    assert!(sample.loads[..3].iter().all(|&load| load > 0.));
                    unloaded.push(tick);
                }
                previous_brake = sample.brakes;
                assert_eq!(car.surface_index, surfaces[1]);
                if tick > 0 && old != car.surface_index {
                    assert!(switched.replace(tick).is_none());
                }
                // The steep plane exceeds the 30 degree longitudinal cutoff
                // with either material. A loaded wheel still supplies lateral grip.
                for (i, force) in sample.brakes.into_iter().enumerate() {
                    if crossed[i].is_none() && sample.loads[i] > 0. {
                        assert!(force < 0.);
                    } else {
                        assert_eq!(force, 0.);
                    }
                }
                let decel = (before - car.velocity.dot(forward)) / FIXED_DT;
                let lateral_decel = (slip - car.velocity.dot(lateral)) / FIXED_DT;
                if tick == 0 {
                    assert!(lateral_decel > 0.);
                }
                let brake = (coast.velocity - car.velocity).dot(forward) / FIXED_DT;
                assert!(decel > 0. && car.velocity.dot(car.right()).abs() < 3.);
                if sample.brakes.iter().any(|&f| f < 0.) {
                    assert!(brake > 0.);
                } else {
                    assert_eq!(brake, 0.);
                }
                println!(
                    "tick {tick} speed {before} decel {decel} brake {brake} lateral {lateral_decel} slip {} audio {} surfaces {surfaces:?} load {:?} forces {:?}",
                    car.velocity.dot(-car.right()),
                    car.surface_index,
                    car.contact_sample.loads,
                    car.contact_sample.brakes
                );
            }
            println!(
                "angle {angle} swap {swap} unloaded {unloaded:?} crossed {crossed:?} switched {switched:?} max_step {max_step} max_error {max_error}"
            );
            assert!(max_error < 0.00001 && max_step < 0.17);
            let rear = if swap { 17 } else { 18 };
            let expected = if angle > 0. {
                assert_eq!(unloaded, if swap { vec![8, 9, 10] } else { vec![7, 8, 9] });
                [7, 5, rear + 2, rear]
            } else if angle < 0. {
                assert!(unloaded.is_empty());
                [5, 7, 17, 19]
            } else {
                [5, 5, rear, rear]
            };
            assert_eq!(split_rebounds, if angle == 0. { 0 } else { 2 });
            assert_eq!(crossed, expected.map(Some));
            assert_eq!(switched, crossed[1]);
        }
    }

    #[test]
    fn player_tires_settle_instead_of_flipping_each_tick() {
        let world = audit_world();
        for (slide, steer) in [(0.4, 0.), (0., 0.3)] {
            let mut car = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                Vec3::new(160., 0., 160.),
                Quat::IDENTITY,
            );
            car.velocity = Vec3::new(slide, 0., 18.);
            let input = VehicleInput {
                throttle: 0.5,
                steer,
                steer_is_analog: true,
                ..Default::default()
            };
            let (mut last, mut flips) = (0_f32, 0);
            for tick in 0..80 {
                let before = car.velocity;
                step_vehicle(&mut car, input, &world, FIXED_DT);
                let push = (car.velocity - before).dot(car.right()) / FIXED_DT;
                if tick >= 20 && push.abs() > 0.5 && push * last < 0. {
                    flips += 1;
                }
                last = push;
            }
            assert!(car.grounded && flips == 0, "{flips} flips");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave81_ramp_seam() {
        let Some(world) = split_ramp(false, "tAS_test.bmp") else {
            return;
        };
        let p = Vec3::new(1771.8, 55., 2173.6);
        let deck = world.sample_ground(p);
        let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal) * Quat::from_rotation_y(-0.8);
        let mut car = VehicleState::spawn(
            1,
            1,
            "Test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            p.with_y(deck.height),
            rot,
        );
        // Free rolling, without the brake of a released pedal.
        car.on_route = true;
        let lateral = rot * Vec3::X;
        car.velocity = lateral * 22.;
        // These adjacent strips share a level edge. Evaluate both planes
        // directly to check height independently of the barycentric probe.
        let tris = &world.mesh_colliders[0].floor_tris;
        let edge = tris[8].a;
        assert_eq!(edge, tris[6].b);
        assert_eq!(tris[9].c, tris[6].c);
        let mut last = [None; 4];
        let mut max_step = 0_f32;
        let mut max_error = 0_f32;
        let mut speed = 22.;
        let mut max_drop = 0_f32;
        for tick in 0..35 {
            for (i, r) in car.spec.wheel_radii().into_iter().enumerate() {
                let hub = car.position + car.rotation * car.spec.wheel_offsets[i];
                let probe = hub - car.up() * (r + car.spec.rest_droops()[i]);
                let c = world.wheel_contact(hub - car.up() * (0.8 * r), probe);
                let paved = probe.z >= 2176.;
                assert_eq!(paved, tick >= [5, 10, 18, 25][i]);
                let material = if paved { (2.1, 0.01, 1) } else { (1., 0., 10) };
                assert_eq!(
                    (c.friction, c.rolling_resistance, c.surface_index),
                    material
                );
                assert!(c.on_driveable_prop && c.damage_per_sec == 0. && c.height > probe.y);
                let height = |n: Vec3| edge.y - (probe - edge).with_y(0.).dot(n) / n.y;
                let steep = tris[8].normal;
                let shallow = tris[6].normal;
                let downhill = height(shallow) > height(steep);
                assert_eq!(downhill, tick >= [19, 26, 9, 14][i]);
                let normal = if downhill { shallow } else { steep };
                assert!(c.normal.distance(normal) < 0.000002);
                max_error = max_error.max((height(normal) - c.height).abs());
                if let Some(y) = last[i].replace(c.height) {
                    max_step = max_step.max((y - c.height).abs());
                }
                println!("tick {tick} wheel {i} {c:?}");
            }
            step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
            assert_eq!(car.prev_wheel_on_prop, [true; 4]);
            assert_eq!(car.surface_index, if tick >= 10 { 1 } else { 10 });
            let next = car.velocity.dot(lateral);
            assert!(next < speed && next > 0.);
            max_drop = max_drop.max(speed - next);
            speed = next;
            println!("tick {tick} speed {speed} audio {}", car.surface_index);
        }
        println!("peak height step {max_step} plane error {max_error} speed drop {max_drop}");
        assert!(max_step < 0.11 && max_error < 0.0001 && max_drop < 0.9);
        assert!((speed - 11.760006).abs() < 0.0001);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave80_ramp_wheel_material() {
        let trial = |id: &str, mu, rr, audio| {
            let world = ramp_world(|terrain| {
                for texture in &mut terrain.textures {
                    texture.name = format!("t{id}_test.bmp");
                }
            })?;
            let pos = Vec3::new(1770., 55., 2176.);
            let deck = world.sample_ground(pos);
            println!("{id} deck {deck:?}");
            assert!(deck.on_driveable_prop);
            let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal)
                * Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
            let mut v = VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                pos.with_y(deck.height),
                rot,
            );
            v.velocity = rot * Vec3::X * 15.;
            let mut heights = [0.; 4];
            for (i, r) in v.spec.wheel_radii().into_iter().enumerate() {
                let hub = v.position + rot * v.spec.wheel_offsets[i];
                let probe = hub - v.up() * (r + v.spec.rest_droops()[i]);
                let contact = world.wheel_contact(hub - v.up() * (0.8 * r), probe);
                println!("wheel {i} {contact:?}");
                assert!(contact.on_driveable_prop);
                assert_eq!(contact.surface_index, audio);
                assert_eq!(
                    (
                        contact.friction,
                        contact.rolling_resistance,
                        contact.damage_per_sec
                    ),
                    (mu, rr, 0.)
                );
                heights[i] = contact.height;
            }
            for _ in 0..8 {
                step_vehicle(&mut v, VehicleInput::default(), &world, FIXED_DT);

                assert_eq!(v.prev_wheel_on_prop, [true; 4]);
                assert_eq!(v.surface_index, audio);
            }
            println!("{id} lateral {} m/s", v.velocity.dot(rot * Vec3::X));
            Some((heights, v.velocity.dot(rot * Vec3::X)))
        };
        let Some(ice) = trial("SL", 1., 0., 10) else {
            return;
        };
        let asphalt = trial("AS", 2.1, 0.01, 1).unwrap();
        assert_eq!(ice.0, asphalt.0);
        assert!(ice.1 > asphalt.1);
    }

    #[test]
    fn wave74_quaternion_rounding() {
        // Creep4, second approach tick. Scalar normalization and
        // left-associated products previously changed x and two angles.
        let q = Quat::from_array(
            [0xb8c5_4182, 0x32ab_67e4, 0x397c_9445, 0x3f80_0000].map(f32::from_bits),
        );
        let w0 = Vec3::from_array([0xbcf6_91e2, 0x36d6_41dd, 0x3d9d_dcab].map(f32::from_bits));
        let w1 = Vec3::from_array([0xbd29_ab3e, 0, 0x3e39_f7bb].map(f32::from_bits));
        let q = integrate_rotation(q, (w0 + w1) * 0.5, FIXED_DT);
        assert_eq!(
            q.to_array().map(f32::to_bits),
            [0xb9a6_7ed6, 0x3298_1d33, 0x3a89_8826, 0x3f7f_fff6]
        );
        let (yaw, pitch, roll) = vehicle_angles(q);
        assert_eq!(
            [yaw, pitch, roll].map(f32::to_bits),
            [0xb529_6308, 0xba26_7ed0, 0x3b09_8829]
        );
    }

    fn audit_world() -> SimWorld {
        let terrain = MrmTerrain {
            version: 1,
            bounds: MrmBounds {
                x0: 0,
                x1: 32,
                z0: 0,
                z1: 32,
            },
            textures: vec![],
            tiles: vec![MrmTile {
                x0: 0,
                z0: 0,
                x1: 32,
                z1: 32,
                detail_level: 0,
                grid_dim: 2,
                step: 32,
                heights: vec![0; 4],
                normal_indices: vec![0; 4],
                diagonal_mask: 0,
                tex_flip_u: 0,
                tex_flip_v: 0,
                tex_rotations: [0; 4],
                texture_indices: [0; 4],
                extra_flags: 0,
                bounding_center: [16., 0., 16.],
                bounding_radius: 23.,
            }],
            normal_count: 0,
            normal_table: vec![],
            splines: vec![],
            spline_flags: vec![],
        };
        SimWorld::from_arena(
            "flat",
            &Default::default(),
            terrain,
            &i82_vfs::MemoryOverlayProvider::new(),
        )
    }

    #[test]
    fn wave108_ray_grazes_terrain_diagonal() {
        let mut world = audit_world();
        world.terrain.tiles[0].heights = vec![0, 1000, 1000, 0];
        // The 10 m ridge crosses x + z = 32. Both endpoints are clear.
        let a = Vec3::new(15.5, 9.99, 16.);
        let b = Vec3::new(16.5, 9.99, 16.);
        for (from, to) in [(a, b), (b, a)] {
            let t = world.weapon_ray_fraction(from, to, 0).unwrap();
            assert!((t - 0.468).abs() < 0.0001);
            assert_eq!(
                world.weapon_ray_fraction(from.with_y(10.01), to.with_y(10.01), 0),
                None
            );
        }
    }

    #[test]
    fn wave62_rolling_inverted_upright_landing_audit() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let mut world = audit_world();
        let bed = Vec3::new(16., 0., 16.);
        let mut car = VehicleState::spawn(
            1,
            1,
            "Landing",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            bed,
            Quat::IDENTITY,
        );
        // At 56 m/s the wheel roll is guaranteed. The very same damage on
        // the side, or 10,000 on the roof, cannot trip the wheel-only branch.
        for (angle, y, speed, damage, suspension) in [
            (0., -0.125, 56., 10080., 0.25),
            (FRAC_PI_2, 1., 56., 10080., 0.),
            (-FRAC_PI_2, 1., 56., 10080., 0.),
            (PI, 1.5, 40., 10000., 0.),
        ] {
            car.reset_at(bed.with_y(y), Quat::from_rotation_z(angle));
            car.grounded = false;
            car.velocity = -Vec3::Y * speed;
            car.angular_velocity = Vec3::Z * 1.5;
            step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
            assert!(
                (car.spec.max_armor - car.armor - damage).abs() < 0.1,
                "angle {angle}, armor {}",
                car.armor
            );
            assert_eq!(car.internal_damage.suspension, suspension);
        }

        // Keep tangential speed above the roof threshold while sliding.
        car.reset_at(bed.with_y(1.5), Quat::from_rotation_z(PI));
        car.velocity = Vec3::new(0., -4., 32.);
        step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
        let armor = car.armor;
        assert!(
            (car.spec.max_armor - armor - 5. * 1040_f32.sqrt() * (1040_f32.sqrt() - 10.)).abs()
                < 0.1
        );
        for _ in 0..5 {
            assert!(car.prev_bumper_pen[4..].iter().any(|&p| p > 0.));
            assert!(car.velocity.length() > 10.);
            step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
            assert_eq!(car.armor, armor);
        }
        for (drop, fatal) in [(30., false), (30.01, true)] {
            car.reset_at(bed.with_y(-0.125), Quat::IDENTITY);
            car.air_peak_y = car.position.y + drop;
            car.grounded = false;
            step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
            assert_eq!(car.destroyed, fatal);
        }
        // 3:4 grade, n=(-0.6,0.8,0). The two side strikes have identical
        // closing speed (35), but only one has negative body-up dot normal.
        world.terrain.tiles[0].heights = vec![0, 2400, 0, 2400];
        for (angle, extra) in [
            (FRAC_PI_2, 0.),
            (-FRAC_PI_2, 5. * 1250_f32.sqrt() * (1250_f32.sqrt() - 10.)),
        ] {
            let y = 12. + 1.06 - angle.signum() * 1.56 * 0.75 - 0.05;
            car.reset_at(bed.with_y(y), Quat::from_rotation_z(angle));
            car.grounded = false;
            car.velocity = Vec3::new(25., -25., 0.);
            step_vehicle(&mut car, VehicleInput::default(), &world, FIXED_DT);
            assert!(
                (car.spec.max_armor - car.armor - 2625. - extra).abs() < 0.1,
                "angle {angle}, armor {}",
                car.armor
            );
            assert_eq!(car.internal_damage.suspension, 0.);
        }
    }

    #[test]
    fn wave61_inverted_landing_and_wake_gate_audit() {
        let mut world = audit_world();
        world.water_level = 0.5;
        assert_eq!(world.particle_detail, 1.0);
        let bed = Vec3::new(16., 0., 16.);
        let mut v = VehicleState::spawn(
            1,
            1,
            "Audit",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            bed,
            Quat::IDENTITY,
        );
        let mut step = |v: &mut VehicleState, detail: f32| {
            world.particle_detail = detail;
            step_vehicle(v, VehicleInput::default(), &world, FIXED_DT);
        };
        step(&mut v, 1.);
        for (detail, emit) in [(0., false), (0.01, false), (0.0101, true), (1., false)] {
            v.position = bed + Vec3::Z * 3.;
            v.rotation = Quat::IDENTITY;
            v.velocity = Vec3::ZERO;
            step(&mut v, detail);
            assert!(v.in_water);
            assert!(v.wheel_wakes.iter().all(|p| p.is_some() == emit));
        }

        // Force the first contact on the flat bed. A 40 m/s roof strike
        // combines the two terms but cannot roll wheel suspension damage.
        for (inverted, velocity, damage) in [
            (false, -Vec3::Y * 20., 0.),
            (false, -Vec3::Y * 40., 4000.),
            (true, -Vec3::Y * 10., 0.),
            (true, Vec3::new(12., -16., 0.), 1000.),
            (true, -Vec3::Y * 40., 10000.),
        ] {
            let (height, rot) = if inverted {
                (
                    v.spec.bbox_max.y - 0.05,
                    Quat::from_rotation_z(std::f32::consts::PI),
                )
            } else {
                (-0.12, Quat::IDENTITY)
            };
            v.reset_at(bed.with_y(height), rot);
            v.grounded = false;
            v.velocity = velocity;
            step(&mut v, 1.);
            assert!(
                (v.spec.max_armor - v.armor - damage).abs() < 0.1,
                "{velocity:?} inverted={inverted} armor={}",
                v.armor
            );
            if inverted {
                assert!(!v.grounded && v.prev_bumper_pen[4..].iter().any(|p| *p > 0.));
                assert_eq!(v.internal_damage.suspension, 0.);
                let armor = v.armor;
                step(&mut v, 1.);
                assert_eq!(v.armor, armor);
            }
        }
    }

    #[test]
    fn wave162_bridge_deck_drop_and_span_seam_never_tunnel() {
        let mut world = audit_world();
        let y = 20.0;
        let tri = crate::mission::wave66::triangle;
        let span1 = vec![
            tri(
                Vec3::new(6., y, 2.0),
                Vec3::new(26., y, 2.0),
                Vec3::new(26., y, 16.0),
            ),
            tri(
                Vec3::new(6., y, 2.0),
                Vec3::new(26., y, 16.0),
                Vec3::new(6., y, 16.0),
            ),
        ];
        let span2 = vec![
            tri(
                Vec3::new(6., y, 16.02),
                Vec3::new(26., y, 16.02),
                Vec3::new(26., y, 30.0),
            ),
            tri(
                Vec3::new(6., y, 16.02),
                Vec3::new(26., y, 30.0),
                Vec3::new(6., y, 30.0),
            ),
        ];
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "bridge1".into(), true, span1, vec![]).unwrap(),
        );
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "bridge2".into(), true, span2, vec![]).unwrap(),
        );

        let mut v = VehicleState::spawn(
            1,
            1,
            "BridgeTest",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(16.0, y + 1.2, 5.0),
            Quat::IDENTITY,
        );
        v.velocity = Vec3::new(0.0, -15.0, 16.0);
        let inp = VehicleInput {
            throttle: 1.0,
            ..Default::default()
        };
        for _ in 0..80 {
            step_vehicle(&mut v, inp, &world, 1.0 / 60.0);
            if v.position.z > 26.0 {
                break;
            }
            assert!(
                v.position.y > y - 0.5,
                "vehicle fell through bridge deck at z={} y={}",
                v.position.z,
                v.position.y
            );
        }
        assert!(
            v.position.z > 20.0,
            "vehicle should cross bridge seam to span 2 (z={})",
            v.position.z
        );
    }

    #[test]
    fn wave173_sloped_bridge_ramp_and_hard_landing_never_trigger_ceiling_pushdown() {
        let mut world = audit_world();
        let tri = crate::mission::wave66::triangle;
        let ramp = vec![
            tri(
                Vec3::new(6.0, 20.0, 2.0),
                Vec3::new(26.0, 23.5, 22.0),
                Vec3::new(26.0, 20.0, 2.0),
            ),
            tri(
                Vec3::new(6.0, 20.0, 2.0),
                Vec3::new(6.0, 23.5, 22.0),
                Vec3::new(26.0, 23.5, 22.0),
            ),
        ];
        assert!(
            ramp.iter().all(|t| t.faces_up),
            "sloped ramp top faces must be marked faces_up"
        );
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "trout_ramp".into(), true, ramp, vec![])
                .unwrap(),
        );

        let mut v = VehicleState::spawn(
            2,
            2,
            "RampLanding",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(16.0, 22.2, 12.0),
            Quat::IDENTITY,
        );
        v.velocity = Vec3::new(0.0, -20.0, 18.0);
        let inp = VehicleInput {
            throttle: 1.0,
            ..Default::default()
        };
        for _ in 0..40 {
            step_vehicle(&mut v, inp, &world, 1.0 / 60.0);
            if v.position.z > 20.5 {
                break;
            }
            let deck_y = 20.0 + 3.5 * ((v.position.z - 2.0) / 20.0).clamp(0.0, 1.0);
            assert!(
                v.position.y >= deck_y - 0.55,
                "hard landing pushed vehicle through sloped deck at z={} y={} deck={}",
                v.position.z,
                v.position.y,
                deck_y
            );
        }
    }

    #[test]
    fn wave175_solid_building_roof_stops_falling_car_without_wheel_support() {
        let mut world = audit_world();
        let tri = crate::mission::wave66::triangle;
        let ground_y = world.terrain.sample_height(110.0, 110.0).unwrap_or(0.0);
        let roof_y = ground_y + 14.0;
        let roof = vec![
            tri(
                Vec3::new(100.0, roof_y, 100.0),
                Vec3::new(120.0, roof_y, 120.0),
                Vec3::new(120.0, roof_y, 100.0),
            ),
            tri(
                Vec3::new(100.0, roof_y, 100.0),
                Vec3::new(100.0, roof_y, 120.0),
                Vec3::new(120.0, roof_y, 120.0),
            ),
        ];
        assert!(roof.iter().all(|t| t.faces_up));
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "solid_building".into(), false, roof, vec![])
                .unwrap(),
        );

        let mut v = VehicleState::spawn(
            3,
            3,
            "RoofDrop",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(110.0, roof_y + 1.5, 110.0),
            Quat::IDENTITY,
        );
        v.velocity = Vec3::new(0.0, -8.0, 0.0);
        for _ in 0..90 {
            step_vehicle(&mut v, VehicleInput::default(), &world, 1.0 / 60.0);
            // Retail rests the hull underside on the cap, with the tyres sunk below it.
            let underside = v.position.y + v.spec.contact_bounds().0.y;
            assert!(
                underside >= roof_y - 0.15,
                "car fell through non-driveable solid building roof (y={} roof={})",
                v.position.y,
                roof_y
            );
        }
        assert!(
            v.body_support_only,
            "building roof must give body-only support"
        );
    }

    /// Measured in the original game: a car drives over 0.30 m and 0.42 m building slabs
    /// without rising, drops through them onto the ground, and is stopped by 0.60 m.
    #[test]
    fn wave228_low_slab_passes_under_the_hull_and_never_traps_a_car() {
        let ground = audit_world()
            .terrain
            .sample_height(110.0, 110.0)
            .unwrap_or(0.0);
        let slab_world = |height: f32| {
            let mut world = audit_world();
            let tri = crate::mission::wave66::triangle;
            let (lo, top) = (ground - 0.6, ground + height);
            let ring = [(100., 110.), (100., 124.), (118., 124.), (118., 110.)];
            let at = |i: usize, y| Vec3::new(ring[i % 4].0, y, ring[i % 4].1);
            let walls = (0..4)
                .flat_map(|i| {
                    [
                        tri(at(i, lo), at(i + 1, top), at(i, top)),
                        tri(at(i, lo), at(i + 1, lo), at(i + 1, top)),
                    ]
                })
                .collect();
            let caps = vec![
                tri(at(0, top), at(1, top), at(2, top)),
                tri(at(0, top), at(2, top), at(3, top)),
            ];
            assert!(caps.iter().all(|t| t.faces_up));
            world.mesh_colliders.push(
                crate::world::make_mesh_collider(None, "slab".into(), false, caps, walls).unwrap(),
            );
            world
        };
        let car = |position| {
            let mut v = VehicleState::spawn(
                3,
                3,
                "Slab",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                position,
                Quat::IDENTITY,
            );
            v.engine_running = true;
            v
        };
        let drive = |v: &mut VehicleState, world: &SimWorld, input: VehicleInput| {
            for _ in 0..240 {
                step_vehicle(v, input, world, 1.0 / 80.0);
            }
        };
        let throttle = VehicleInput {
            throttle: 1.0,
            ..Default::default()
        };
        for (height, passes) in [(0.30, true), (0.42, true), (0.60, false)] {
            let world = slab_world(height);
            let mut v = car(Vec3::new(109.0, ground + 0.03, 98.0));
            drive(&mut v, &world, throttle);
            assert_eq!(v.position.z > 124.0, passes, "{height} m: {}", v.position);
        }
        let world = slab_world(0.42);
        let mut v = car(Vec3::new(109.0, ground + 2.5, 117.0));
        drive(&mut v, &world, VehicleInput::default());
        assert!(
            (v.position.y - ground).abs() < 0.1,
            "rests at {}",
            v.position
        );
        drive(&mut v, &world, throttle);
        assert!(v.position.z > 124.0, "trapped at {}", v.position);
    }

    #[test]
    fn wave178_opposing_railings_wedge_settles_without_ping_pong_jitter() {
        let mut world = audit_world();
        let ground_y = world.terrain.sample_height(110.0, 110.0).unwrap_or(0.0);
        let tri = crate::mission::wave66::triangle;
        // Two parallel railings separated by 1.6 m (narrower than a full-size car's 2.2 m pill).
        let left_rail = vec![
            tri(
                Vec3::new(109.2, ground_y, 98.0),
                Vec3::new(109.2, ground_y + 3.0, 98.0),
                Vec3::new(109.2, ground_y + 3.0, 122.0),
            ),
            tri(
                Vec3::new(109.2, ground_y, 98.0),
                Vec3::new(109.2, ground_y + 3.0, 122.0),
                Vec3::new(109.2, ground_y, 122.0),
            ),
        ];
        let right_rail = vec![
            tri(
                Vec3::new(110.8, ground_y, 122.0),
                Vec3::new(110.8, ground_y + 3.0, 122.0),
                Vec3::new(110.8, ground_y + 3.0, 98.0),
            ),
            tri(
                Vec3::new(110.8, ground_y, 122.0),
                Vec3::new(110.8, ground_y + 3.0, 98.0),
                Vec3::new(110.8, ground_y, 98.0),
            ),
        ];
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "left_rail".into(), false, vec![], left_rail)
                .unwrap(),
        );
        world.mesh_colliders.push(
            crate::world::make_mesh_collider(None, "right_rail".into(), false, vec![], right_rail)
                .unwrap(),
        );

        let mut v = VehicleState::spawn(
            4,
            4,
            "WedgedCar",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(109.6, ground_y + 0.6, 110.0),
            Quat::IDENTITY,
        );
        step_vehicle(&mut v, VehicleInput::default(), &world, 1.0 / 60.0);
        let mut max_step_dx = 0.0f32;
        for _ in 0..30 {
            let prev_x = v.position.x;
            step_vehicle(&mut v, VehicleInput::default(), &world, 1.0 / 60.0);
            max_step_dx = max_step_dx.max((v.position.x - prev_x).abs());
        }
        assert!(
            max_step_dx < 0.05,
            "wedged car between opposing railings must settle without ping-pong jitter (max dx={max_step_dx})"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave196_all_33_retail_vehicles_drive_steer_and_stay_upright() {
        use i82_vfs::VfsProvider;
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let cat = crate::catalog::build_garage_catalog(&vfs, Some(&game_dir));
        assert!(
            cat.vehicles.len() >= 33,
            "expected at least 33 retail vehicles, got {}",
            cat.vehicles.len()
        );
        let world = audit_world();
        let ground_y = world.terrain.sample_height(100.0, 100.0).unwrap_or(0.0);
        let mut anomalies = Vec::new();
        for entry in &cat.vehicles {
            let Ok(vbytes) = vfs.read_bytes(&entry.vdf) else {
                anomalies.push(format!("{}: missing vdf", entry.vdf));
                continue;
            };
            let Ok(vdf) =
                i82_formats::ascii::parse_vdf(&i82_formats::ascii::decode_i82_text(&vbytes))
            else {
                anomalies.push(format!("{}: vdf parse error", entry.vdf));
                continue;
            };
            let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                vdf.chassis.to_ascii_lowercase()
            } else {
                format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
            };
            let Ok(cbytes) = vfs.read_bytes(&cdf_file) else {
                anomalies.push(format!("{}: missing cdf {cdf_file}", entry.vdf));
                continue;
            };
            let Ok(cdf) =
                i82_formats::ascii::parse_cdf(&i82_formats::ascii::decode_i82_text(&cbytes))
            else {
                anomalies.push(format!("{}: cdf parse error {cdf_file}", entry.vdf));
                continue;
            };
            let sbx = cdf.entity.geometry_files.first().and_then(|g| {
                let sbx_name = g.to_ascii_lowercase().replace(".six", ".sbx");
                vfs.read_bytes(&sbx_name)
                    .ok()
                    .and_then(|b| i82_formats::sbx::SbxModel::parse(&b).ok())
            });
            let spec = VehiclePhysicsSpec::from_vdf_cdf_sbx(
                &entry.vdf,
                &vdf,
                &cdf_file,
                &cdf,
                sbx.as_ref(),
            );
            if spec.mass_kg <= 0.0 || !spec.mass_kg.is_finite() || spec.wheel_radius <= 0.05 {
                anomalies.push(format!(
                    "{}: invalid mass={} wheel_r={}",
                    entry.vdf, spec.mass_kg, spec.wheel_radius
                ));
                continue;
            }
            let spawn_pos = Vec3::new(100.0, ground_y + 1.0, 100.0);
            let mut v = VehicleState::spawn(
                1,
                1,
                &entry.name,
                true,
                true,
                spec,
                spawn_pos,
                Quat::IDENTITY,
            );
            // Settle 30 ticks at idle
            for _ in 0..30 {
                step_vehicle(&mut v, VehicleInput::default(), &world, crate::FIXED_DT);
            }
            let idle_dx = v.position.x - spawn_pos.x;
            let idle_dz = v.position.z - spawn_pos.z;
            let idle_drift = (idle_dx * idle_dx + idle_dz * idle_dz).sqrt();
            if idle_drift > 1.5 {
                anomalies.push(format!("{}: idle drift {idle_drift:.2}m", entry.vdf));
            }
            // Drive straight 180 ticks (2.25s at 80 Hz)
            let drive = VehicleInput {
                throttle: 1.0,
                ..Default::default()
            };
            let mut max_fwd = 0.0f32;
            let mut min_up_y = 1.0f32;
            for _ in 0..180 {
                step_vehicle(&mut v, drive, &world, crate::FIXED_DT);
                let fwd_spd = v.velocity.dot(v.forward());
                max_fwd = max_fwd.max(fwd_spd);
                min_up_y = min_up_y.min((v.rotation * Vec3::Y).y);
            }
            // Moderate 40% steer turn for 120 ticks (1.5s) — must NOT roll over on flat asphalt!
            let turn = VehicleInput {
                throttle: 0.75,
                steer: 0.40,
                ..Default::default()
            };
            for _ in 0..120 {
                step_vehicle(&mut v, turn, &world, crate::FIXED_DT);
                min_up_y = min_up_y.min((v.rotation * Vec3::Y).y);
            }
            if !v.position.is_finite() || !v.velocity.is_finite() {
                anomalies.push(format!("{}: NaN/infinite state", entry.vdf));
            } else {
                // Hovercraft / non-car boss chassis may behave differently; regular road cars must accelerate cleanly
                let is_special_boss = entry.vdf.contains("ufo")
                    || entry.vdf.contains("hel")
                    || entry.vdf.contains("rbt")
                    || entry.vdf.contains("bnk");
                let min_speed = if entry.vdf.contains("drl") { 4.0 } else { 8.0 };
                if !is_special_boss && max_fwd < min_speed {
                    anomalies.push(format!(
                        "{} ({}): too slow max_fwd={max_fwd:.2} m/s",
                        entry.vdf, entry.name
                    ));
                }
                if !is_special_boss && min_up_y < 0.55 {
                    anomalies.push(format!(
                        "{} ({}): rolled/tipped during moderate turn min_up_y={min_up_y:.2}",
                        entry.vdf, entry.name
                    ));
                }
            }
        }
        assert!(
            anomalies.is_empty(),
            "Retail 33-vehicle physics audit anomalies:\n{}",
            anomalies.join("\n")
        );
    }
}

#[cfg(test)]
mod damage_tests {
    use super::*;

    #[test]
    fn wave104_component_boundaries() {
        for (tier, damage) in [0., 0.125, 0.375, 0.625, 0.875].into_iter().enumerate() {
            let d = InternalDamage {
                engine: damage,
                brakes: damage,
                suspension: damage,
                ..Default::default()
            };
            assert_eq!(d.engine_multiplier(), [1., 0.85, 0.6, 0.2, 0.][tier]);
            assert_eq!(d.service_brake(1., true), [1., 0.75, 0.5, 0., 0.][tier]);
            assert_eq!(d.service_brake(1., false), [0.75, 0.5625, 0., 0., 0.][tier]);
            assert_eq!(d.service_brake(0.4, true), 0.);
            let cutoff = [0.30, 0.15, 0.1, 0.05, 0.02][tier];
            assert!(!d.suspension_clunk(cutoff));
            assert_eq!(d.suspension_clunk(-cutoff.next_up()), tier != 0);
            if tier != 0 {
                assert_eq!(InternalDamage::tier(damage.next_down()), tier - 1);
            }
        }
        let mut d = InternalDamage {
            suspension: 0.875,
            brakes: 0.5,
            ..Default::default()
        };
        assert_eq!(d.service_brake(0.8, true), 0.);
        assert!(d.service_brake(0.8_f32.next_up(), true) > 0.);
        d.degrade_bucket(2);
        assert_eq!(d.brakes, 0.75);
    }
}
