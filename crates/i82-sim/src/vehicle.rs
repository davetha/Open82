use glam::{Mat3, Quat, Vec3};
use i82_formats::ascii::{ChassisDef, VehicleDef};
use i82_formats::sbx::SbxModel;
use serde::{Deserialize, Serialize};

use crate::world::SimWorld;

pub const GRAVITY: f32 = 19.6;

const REVERSE_GEAR_RATIO: f32 = 2.60;
const FORWARD_GEAR_RATIOS: [f32; 4] = [2.52, 1.88, 1.46, 1.00];
const WATTS_PER_HP: f32 = 746.0;
const IDLE_RPM: f32 = 1050.0;
const SHIFT_RPM_FULL_THROTTLE: f32 = 6000.0;
const SHIFT_RPM_CRUISE: f32 = 3200.0;
const REDLINE_RPM: f32 = 6500.0;
const SLOPE_CUTOFF_30DEG: f32 = 7.462_686_5;
const MAX_OMEGA_RAD_S: f32 = 5.0;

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
    pub bbox_max: Vec3,
    pub bbox_center: Vec3,
    pub half_width: f32,
    pub half_length: f32,
    pub half_height: f32,
    pub bounding_radius: f32,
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
fn extract_sbx_vehicle_geometry(
    model: &SbxModel,
    robot: bool,
) -> ([Vec3; 4], f32, Vec3, Vec3, Vec3, Vec3, Vec3, Vec3) {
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
            }
        }
    }
    if !min_pt.is_finite() || !max_pt.is_finite() {
        min_pt = Vec3::new(-1.12, 0.25, -2.65);
        max_pt = Vec3::new(1.12, 1.56, 2.65);
    }

    let pov = model
        .find_node("H_POV")
        .map(|i| model.world_transform(i).w_axis.truncate())
        .filter(|p| p.is_finite() && p.length_squared() > 0.01)
        .unwrap_or(Vec3::new(0.35, 1.35, -0.15));

    // Retail cvpitdef.sbx H_camera Position & Interest transformed through H_VPITHANDLE*
    const CVPIT_CAM_POS: Vec3 = Vec3::new(0.5932, 1.8239, 0.4061);
    const CVPIT_CAM_LOOK: Vec3 = Vec3::new(0.6075, 2.2305, 2.2361);
    let (cockpit_eye, cockpit_look) = model
        .nodes
        .iter()
        .position(|n| n.name.to_ascii_lowercase().starts_with("h_vpithandle"))
        .map(|i| {
            let m = model.world_transform(i);
            let eye = m.transform_point3(CVPIT_CAM_POS);
            let look = m.transform_point3(CVPIT_CAM_LOOK);
            (eye, look)
        })
        .filter(|(e, l)| e.is_finite() && l.is_finite() && (*l - *e).length_squared() > 1e-4)
        .unwrap_or((
            pov + Vec3::new(0.0, 0.10, -0.06),
            pov + Vec3::new(0.0, 0.30, 2.0),
        ));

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
        let weight_lb = vdf.weight.unwrap_or(cdf.chassis.weight);
        let mass_kg = (weight_lb * 0.454_545).max(100.0);
        let max_armor = vdf.armor.unwrap_or(cdf.chassis.armor).max(2000) as f32;
        let max_internal = cdf.chassis.internal.max(2000) as f32;

        let (
            wheel_offsets,
            wheel_radius,
            mut bbox_min,
            mut bbox_max,
            pov_local,
            cockpit_eye,
            cockpit_look,
            ped_door_local,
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
            ));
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

        let cg_offset = pick_tier(&cdf.chassis.cg_offset, vdf.suspension, -0.14);
        let mut cg_local =
            (wheel_offsets[0] + wheel_offsets[1] + wheel_offsets[2] + wheel_offsets[3]) * 0.25;
        cg_local.y = (cg_local.y + cg_offset).max(0.0);

        // 0x10100497..0x10100593 uses actual half-extents for inertia.
        // Keep the generous collision proxies separate from the rigid body.
        let he = ((bbox_max - bbox_min) * 0.5).max(Vec3::splat(0.01));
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
        let he = he.max(Vec3::new(0.85, 0.55, 1.6));
        let bounding_radius = he.length().max(2.2);

        let mut shields = ShieldFlags::default();
        let mut equipped_shield_ids: Vec<u8> = Vec::new();
        let mut bonus_armor = 0.0_f32;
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
            } else if low.contains("arm") {
                // Exact garmor.wdf: +1500 Armor_Points even when vdf.armor is populated
                bonus_armor += 1500.0;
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
            pick_tier(&cdf.chassis.rear_differential, vdf.transmission, 3.1);
        let mut springs = pick_tier(&cdf.chassis.springs, vdf.suspension, 1.3);
        if rig {
            if pick_tier(&cdf.chassis.engine_power, vdf.engine, 0.0) < 100.0 {
                engine_power = 1423.0;
            }
            if cdf.chassis.rear_differential.is_empty() || rear_differential < 1.5 {
                rear_differential = 5.2;
            }
            if springs < 0.5 {
                springs = 1.3;
            }
        }
        let pov_local = if locomotion == ChassisLocomotion::HoverAircraft {
            Vec3::new(0.0, bbox_max.y * 0.68, bbox_max.z * 0.45)
        } else {
            pov_local
        };

        Self {
            name,
            vdf_file: vdf_file.to_string(),
            cdf_file: cdf_file.to_string(),
            paint_override: vdf.paint.clone(),
            locomotion,
            mass_kg,
            weight_lb,
            engine_power,
            burnout: cdf.chassis.burnout.unwrap_or(1) != 0,
            coef_drag: (pick_tier(&cdf.chassis.coef_drag, vdf.engine, 6.0) * 0.1).max(0.0),
            rear_differential: rear_differential.clamp(1.5, 8.0),
            brakes_force: pick_tier(&cdf.chassis.brakes_force, vdf.brakes, 9.0).clamp(2.0, 40.0),
            tire_friction: pick_tier(&cdf.chassis.tire_friction, vdf.suspension, 1.2).max(0.2),
            tire_skid_friction: pick_tier(&cdf.chassis.tire_skid_friction, vdf.suspension, 1.0)
                .max(0.1),
            springs: springs.clamp(0.5, 3.5),
            cg_offset,
            cg_local,
            max_armor: max_armor + bonus_armor,
            max_internal,
            wheel_offsets,
            wheel_radius,
            bbox_min,
            bbox_max,
            bbox_center: (bbox_min + bbox_max) * 0.5,
            half_width: he.x,
            half_length: he.z,
            half_height: he.y,
            bounding_radius,
            collision_radius: he.x,
            inertia_dyn,
            inertia_col,
            pov_local,
            cockpit_eye,
            cockpit_look,
            ped_door_local,
            weapon_hardpoints,
            has_front_bumper: vdf.weapons.iter().any(|w| {
                w.name.eq_ignore_ascii_case("Structo_Bumper")
                    || w.name.eq_ignore_ascii_case("gbumper")
            }),
            has_carbide_cutters: vdf.weapons.iter().any(|w| {
                let l = w.name.to_ascii_lowercase();
                l.contains("carbide") || l.contains("kutter") || l.contains("cutter")
            }),
            has_siren: cdf_file.to_ascii_lowercase().contains("police")
                || vdf_file.to_ascii_lowercase().contains("pol")
                || cdf.chassis.name.to_ascii_lowercase().contains("cruiser"),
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
        }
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
            bbox_max: Vec3::new(1.12, 1.56, 2.65),
            bbox_center: Vec3::new(0.0, 0.905, 0.0),
            half_width: he.x,
            half_length: he.z,
            half_height: he.y,
            bounding_radius: he.length(),
            collision_radius: he.x,
            inertia_dyn,
            inertia_col,
            pov_local: Vec3::new(0.35, 1.35, -0.15),
            cockpit_eye: Vec3::new(0.35, 1.45, -0.21),
            cockpit_look: Vec3::new(0.35, 1.65, 1.85),
            ped_door_local: Vec3::new(1.10, 0.0, -0.31),
            weapon_hardpoints: Vec::new(),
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
    pub horn: bool,
    pub steer_is_analog: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct InternalDamage {
    pub engine: f32,
    pub transmission: f32,
    pub suspension: f32,
    pub brakes: f32,
}

impl InternalDamage {
    pub fn degrade_bucket(&mut self, seed: u32) {
        let mut idx = (seed as usize) & 3;
        for _ in 0..4 {
            let slot = match idx {
                0 => &mut self.engine,
                1 => &mut self.transmission,
                2 => &mut self.suspension,
                _ => &mut self.brakes,
            };
            if *slot < 0.99 {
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
    /// Exact DLL 0x10078f66 (F1): burn damage multiplier (0.2 self, 0.4 PvP, 1.0 vs AI).
    #[serde(default)]
    pub fire_rate_mult: f32,
    /// Exact DLL 0x10186c60 (S3): Fire-X 0.5 s countdown before extinguishing fire.
    #[serde(default)]
    pub fire_x_timer: f32,
    pub radar_lock: bool,
    pub ir_lock: bool,
    pub stall_timer: f32,
    pub paint_blind_timer: f32,
    pub magma_beacon_timer: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleState {
    pub id: u32,
    pub team: i32,
    pub driver_name: String,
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
    pub wheel_skidding: [bool; 4],
    pub wheel_blown: [bool; 4],
    #[serde(default)]
    pub on_regen_pad: bool,
    pub grounded: bool,
    pub in_water: bool,
    pub air_peak_y: f32,
    pub bot_stuck_timer: f32,
    pub bot_reverse_timer: f32,
    pub bot_overturned_timer: f32,
    #[serde(skip)]
    pub bot_path: Vec<Vec3>,
    #[serde(skip)]
    pub bot_path_timer: f32,
    #[serde(skip)]
    pub bot_lock_target: Option<u32>,
    #[serde(skip)]
    pub bot_lock_progress: f32,
    pub overturned: bool,
    pub braking: bool,
    pub gear: i8,
    pub rpm: f32,
    pub speed_mps: f32,
    pub engine_running: bool,
    pub headlights_on: bool,
    pub no2_timer: f32,
    pub skidding: bool,
    pub surface_index: u8,
    pub armor: f32,
    pub internal: f32,
    pub destroyed: bool,
    pub respawn_timer: f32,
    pub internal_damage: InternalDamage,
    pub threats: ThreatFlags,
    /// Retail DLL 0x101cb0c0 / 0x101cb310: 2.5s per-shield HUD flash countdowns (indexed 0..7).
    #[serde(default)]
    pub shield_flash_timers: [f32; 7],
    /// Continuous cutter damage per second from the equipped WDF.
    pub contact_damage_bonus: f32,
}

impl VehicleState {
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
        let (yaw, pitch, roll) = rotation.to_euler(glam::EulerRot::YXZ);
        let armor = spec.max_armor;
        let internal = spec.max_internal;
        let rest_droop = spec.rest_droops();
        let grounded = spec.locomotion != ChassisLocomotion::HoverAircraft;
        Self {
            id,
            team,
            driver_name: driver_name.into(),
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
            wheel_skidding: [false; 4],
            wheel_blown: [false; 4],
            on_regen_pad: false,
            grounded,
            in_water: false,
            air_peak_y: position.y,
            bot_stuck_timer: 0.0,
            bot_reverse_timer: 0.0,
            bot_overturned_timer: 0.0,
            bot_path: Vec::new(),
            bot_path_timer: 0.0,
            bot_lock_target: None,
            bot_lock_progress: 0.0,
            overturned: false,
            braking: false,
            gear: 1,
            rpm: IDLE_RPM,
            speed_mps: 0.0,
            engine_running: occupied,
            headlights_on: false,
            no2_timer: 0.0,
            skidding: false,
            surface_index: 1,
            armor,
            internal,
            destroyed: false,
            respawn_timer: 0.0,
            internal_damage: InternalDamage::default(),
            threats: ThreatFlags::default(),
            shield_flash_timers: [0.0; 7],
            contact_damage_bonus: 0.0,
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

    pub fn speed_mph(&self) -> f32 {
        self.speed_mps * 2.236_936_3
    }

    pub fn condition_fraction(&self) -> f32 {
        let total = (self.spec.max_armor + self.spec.max_internal).max(1.0);
        ((self.armor + self.internal) / total).clamp(0.0, 1.0)
    }

    pub fn apply_damage(&mut self, amount: f32, seed: u32) -> bool {
        if self.destroyed || amount <= 0.0 {
            return false;
        }
        let prev_internal = self.internal;
        if self.armor > 0.0 {
            let absorbed = self.armor.min(amount);
            self.armor -= absorbed;
            let overflow = amount - absorbed;
            if overflow > 0.0 {
                self.internal = (self.internal - overflow).max(0.0);
            }
        } else {
            self.internal = (self.internal - amount).max(0.0);
        }
        // Exact i82sim.dll 0x100793a2: 40 buckets of 2.5% internal HP, 25% roll per bucket crossed
        if self.internal < prev_internal {
            let max_i = self.spec.max_internal.max(1.0);
            let prev_bucket = ((prev_internal / max_i) * 40.0).floor() as i32;
            let next_bucket = ((self.internal / max_i) * 40.0).floor() as i32;
            for b in next_bucket..prev_bucket {
                let h = seed
                    .wrapping_mul(1_103_515_245)
                    .wrapping_add((b as u32).wrapping_mul(12_345) ^ 0x5bd1_e995);
                if ((h >> 8) % 100) < 25 {
                    self.internal_damage.degrade_bucket(h >> 16);
                }
            }
        }
        if self.internal_damage.suspension > 0.72 {
            self.wheel_blown[(seed as usize) & 3] = true;
        }
        if self.internal <= 0.0 {
            self.destroyed = true;
            self.respawn_timer = 4.5;
            self.engine_running = false;
            self.threats.fire_timer = 12.0;
            return true;
        }
        false
    }

    pub fn reset_at(&mut self, pos: Vec3, rot: Quat) {
        let (yaw, pitch, roll) = rot.to_euler(glam::EulerRot::YXZ);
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
        self.skidding = false;
        self.in_water = false;
        self.braking = false;
        self.wheel_travel = [0.0; 4];
        self.wheel_spin = 0.0;
        self.no2_timer = 0.0;
        self.prev_wheel_on_prop = [false; 4];
        self.prev_bumper_pen = [0.0; 8];
        self.wheel_skidding = [false; 4];
        self.wheel_blown = [false; 4];
        self.on_regen_pad = false;
        self.air_peak_y = pos.y;
        self.bot_stuck_timer = 0.0;
        self.bot_reverse_timer = 0.0;
        self.bot_overturned_timer = 0.0;
        self.speed_mps = 0.0;
        self.gear = 1;
        self.rpm = IDLE_RPM;
        self.armor = self.spec.max_armor;
        self.internal = self.spec.max_internal;
        self.internal_damage = InternalDamage::default();
        self.threats = ThreatFlags::default();
        self.destroyed = false;
        self.overturned = false;
        self.respawn_timer = 0.0;
        self.engine_running = self.occupied;
    }

    // 0x100a0620 -> 0x100a05a0 -> car vtable +0xfc (0x10067640):
    // one activation, no speed test. Model the retail regeneration sequence
    // as a full service on entry, preserving the driver's pose and momentum.
    pub(crate) fn enter_regen_pad(&mut self, world: &SimWorld) -> bool {
        let inside = !self.destroyed && world.is_on_regen_pad(self.position);
        let entered = inside && !self.on_regen_pad;
        self.on_regen_pad = inside;
        if !entered {
            return false;
        }
        self.armor = self.spec.max_armor;
        self.internal = self.spec.max_internal;
        self.internal_damage = InternalDamage::default();
        self.wheel_blown = [false; 4];
        self.threats.fire_timer = 0.0;
        self.threats.fire_rate_mult = 0.0;
        self.threats.fire_x_timer = 0.0;
        self.threats.oil_slick_timer = 0.0;
        self.threats.stall_timer = 0.0;
        true
    }

    pub fn flip_upright(&mut self) {
        self.overturned = false;
        self.pitch = 0.0;
        self.roll = 0.0;
        self.angular_velocity = Vec3::ZERO;
        self.position.y += 1.2;
        self.velocity.y = 4.0;
        self.rotation = Quat::from_euler(glam::EulerRot::YXZ, self.yaw, 0.0, 0.0);
    }
}

pub struct VehicleStepEvents {
    pub regen_started: bool,
    pub wall_impact_speed: f32,
    pub surface_damage: f32,
    pub burned_out: bool,
    pub trans_grind: bool,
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
) -> Option<(crate::world::CollisionHit, Vec3)> {
    // Use true 3D chassis orientation so nose/tail collision spheres follow pitch & roll on ramps
    let fwd = rot * Vec3::Z;
    let right = rot * Vec3::X;
    // Shift pill spine by bbox_center so asymmetric trailers (cxmilkn -3.19m, cmcargon -2.16m) align!
    let center = pos + fwd * spec.bbox_center.z + right * spec.bbox_center.x;
    let radius = spec.half_width;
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
            let hit = world.resolve_horizontal_collision(sample, radius, spec.half_height)?;
            let point = sample - hit.normal * radius;
            Some((hit, point))
        })
        .max_by(|(a, _), (b, _)| {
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
        && v.internal_damage.engine < 1.0;
    let controlled = powered && v.occupied;
    let steer = if controlled {
        input.steer.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    v.steer_axis += (steer - v.steer_axis) * (10.0 * dt).min(1.0);
    v.angular_velocity = Vec3::Y * (-turn_rate * v.steer_axis);
    let yaw = Quat::from_rotation_y(v.yaw + v.angular_velocity.y * dt);
    let forward = yaw * Vec3::Z;
    v.yaw = forward.x.atan2(forward.z);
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
        v.velocity.y = (v.velocity.y.min(0.0) - GRAVITY * dt).max(-45.0);
        v.position.y += v.velocity.y * dt;
        v.grounded = anchored || v.position.y <= ground.height + 0.35;
        if v.grounded {
            v.position.y = ground.height;
            v.velocity.y = 0.0;
        }
        v.in_water = world.water_level > 0.01 && v.position.y < world.water_level;
    }
    if !anchored
        && let Some((hit, _)) = resolve_pill_world_collision(v.position, v.rotation, &v.spec, world)
    {
        v.position += hit.push_out;
        let closing = (-v.velocity.dot(hit.normal)).max(0.0);
        v.velocity += hit.normal * closing;
        if closing > 9.5 {
            ev.wall_impact_speed = closing;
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
    v.rpm = if powered {
        IDLE_RPM + 3950.0 * (v.speed_mps / top_speed.max(1.0)).min(1.0)
    } else {
        0.0
    };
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
    let slope = (1.0 + SLOPE_CUTOFF_30DEG * (normal_y - 1.0)).max(0.0);
    let active = if *skidding { skid } else { grip };
    let limit = (active * slope).max(0.0);
    let force = request.clamp(-limit, limit);
    let latched = can_latch && force != request;
    *skidding |= latched;
    (force, latched)
}

pub fn step_vehicle(
    v: &mut VehicleState,
    input: VehicleInput,
    world: &SimWorld,
    dt: f32,
) -> VehicleStepEvents {
    let mut ev = integrate_vehicle(v, input, world, dt);
    ev.regen_started = v.enter_regen_pad(world);
    ev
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
        surface_damage: 0.0,
        burned_out: false,
        trans_grind: false,
    };

    if input.toggle_engine && v.occupied && !v.destroyed {
        v.engine_running = !v.engine_running;
    }

    v.threats.oil_slick_timer = (v.threats.oil_slick_timer - dt).max(0.0);
    v.threats.stall_timer = (v.threats.stall_timer - dt).max(0.0);
    v.threats.paint_blind_timer = (v.threats.paint_blind_timer - dt).max(0.0);
    v.threats.magma_beacon_timer = (v.threats.magma_beacon_timer - dt).max(0.0);
    v.no2_timer = (v.no2_timer - dt).max(0.0);
    for t in &mut v.shield_flash_timers {
        *t = (*t - dt).max(0.0);
    }

    if v.threats.fire_x_timer > 0.0 {
        v.threats.fire_x_timer = (v.threats.fire_x_timer - dt).max(0.0);
        // Exact DLL 0x10186c60 (S3): Fire-X clears burn status when its 0.5 s timer expires (no immunity).
        if v.threats.fire_x_timer <= 0.0 {
            v.threats.fire_timer = 0.0;
            v.threats.fire_rate_mult = 0.0;
        }
    }

    if v.threats.fire_timer > 0.0 {
        v.threats.fire_timer = (v.threats.fire_timer - dt).max(0.0);
        // Exact DLL 0x10079620 / 0x10078f66 (F1): Type 4 fire burns at 900/s for 7.0 s,
        // scaled by fire_rate_mult (0.2 self, 0.4 PvP, 1.0 vs AI).
        let fire_mult = if v.threats.fire_rate_mult > 0.0 {
            v.threats.fire_rate_mult
        } else {
            1.0
        };
        if !v.spec.shields.fire_shield
            && !v.destroyed
            && v.apply_damage(900.0 * fire_mult * dt, (v.position.x as u32) ^ 0x55aa)
        {
            ev.burned_out = true;
        }
        if v.threats.fire_timer <= 0.0 {
            v.threats.fire_rate_mult = 0.0;
        }
    }

    if v.spec.locomotion != ChassisLocomotion::Wheeled {
        step_special_chassis(v, input, world, dt, &mut ev);
        return ev;
    }

    let prev_speed = v.velocity.length();
    let up_world = v.up();
    let fwd_world = v.forward();
    // Retail FSM `isFlipped` predicate (DLL 0x100111c0): `[obj+0x2c] <= 0.0f`, the up.y element of the
    // orientation matrix. No speed term, and exactly-horizontal (up.y == 0.0) counts as flipped.
    v.overturned = up_world.y <= 0.0;

    let can_drive = v.occupied
        && v.engine_running
        && !v.destroyed
        && v.threats.stall_timer <= 0.0
        && up_world.y > 0.25;

    let raw_steer = if v.occupied && !v.destroyed {
        input.steer.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    if input.steer_is_analog {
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
    if !can_drive {
        steer_curved *= 0.2;
    }
    let v_fwd = v.velocity.dot(fwd_world);
    let speed_steer_scale = (1.0 - v_fwd.abs() * 0.0217).max(0.1);
    let susp_health = 1.0 - 0.35 * v.internal_damage.suspension;
    // Blown front tire asymmetric pull toward the flat wheel side
    let flat_pull = if v_fwd.abs() > 2.5 {
        let fl = if v.wheel_blown[0] { -0.14 } else { 0.0 };
        let fr = if v.wheel_blown[1] { 0.14 } else { 0.0 };
        (fl + fr) * (v_fwd.abs() / 20.0).min(1.0)
    } else {
        0.0
    };
    // Exact 0x10067e80: steering angle does not shrink with suspension damage
    v.steer_angle = (std::f32::consts::FRAC_PI_4 * steer_curved * speed_steer_scale + flat_pull)
        .clamp(-std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_4);

    let throttle = if can_drive {
        input.throttle.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let brake_in = if v.occupied && !v.destroyed {
        input.brake.clamp(0.0, 1.0)
    } else if !v.occupied {
        0.5
    } else {
        0.7
    };

    // 0x100ff7bf..0x100ff862: both directions use the same 4 m/s
    // changeover band. Keep proportional pedal input for gamepads and bots.
    let reverse_engaged = v_fwd < -4.0
        || (v_fwd <= 4.0 && can_drive && (brake_in > 0.0 || (throttle == 0.0 && v.gear < 0)));
    let (eff_throttle, eff_brake) = if reverse_engaged && can_drive {
        (brake_in, throttle)
    } else {
        (throttle, brake_in)
    };
    v.braking = eff_brake > 0.05 || input.handbrake || (reverse_engaged && brake_in > 0.05);

    // Exact i82sim.dll discrete component damage tables:
    // ENGINE__ (0x1026d5d0): [1.0, 0.85, 0.60, 0.20, 0.0]
    // BRAKES__ (0x1026d618): [1.0, 0.75, 0.50, 0.25, 0.0]
    // TRANSMIS (0x1007ce30): health 4,3,2,1,0 -> max gear [4, 4, 2, 1, 0] (0 = neutral, no drive)
    const ENGINE_TABLE: [f32; 5] = [1.0, 0.85, 0.60, 0.20, 0.0];
    const BRAKE_TABLE: [f32; 5] = [1.0, 0.75, 0.50, 0.25, 0.0];
    const GEAR_TABLE: [i8; 5] = [4, 4, 2, 1, 0];
    let eng_dmg_tier = (v.internal_damage.engine * 4.0).round().clamp(0.0, 4.0) as usize;
    let brk_dmg_tier = (v.internal_damage.brakes * 4.0).round().clamp(0.0, 4.0) as usize;
    let trn_dmg_tier = (v.internal_damage.transmission * 4.0)
        .round()
        .clamp(0.0, 4.0) as usize;
    let engine_health = ENGINE_TABLE[eng_dmg_tier];
    let brake_health = BRAKE_TABLE[brk_dmg_tier];
    let max_gear: i8 = GEAR_TABLE[trn_dmg_tier];
    let prev_gear = v.gear;
    let burnout_active = v.is_player && v.spec.burnout;
    let wheels_skidding_count = v.wheel_skidding.iter().filter(|&&s| s).count();
    let free_rev_mode = !v.grounded || wheels_skidding_count >= 2;

    // Use road speed for the automatic gearbox. Vertical velocity on a ramp
    // must not cause an early upshift before the car reaches the lip.
    let road_speed = v
        .velocity
        .dot(fwd_world.with_y(0.0).normalize_or(Vec3::Z))
        .abs();
    let wheel_rpm = (road_speed / (std::f32::consts::TAU * v.spec.wheel_radius.max(0.25))) * 60.0;
    if !v.engine_running || v.destroyed || engine_health <= 0.0 {
        v.gear = 0;
        v.rpm = 0.0;
    } else if reverse_engaged {
        v.gear = -1;
        let target_rpm = if free_rev_mode {
            if eff_throttle < 0.002 {
                IDLE_RPM
            } else {
                IDLE_RPM + 3950.0 * eff_throttle
            }
        } else {
            (IDLE_RPM + wheel_rpm * REVERSE_GEAR_RATIO * v.spec.rear_differential)
                .clamp(IDLE_RPM, REDLINE_RPM)
        };
        v.rpm += (target_rpm - v.rpm) * (4.0 * dt).min(1.0);
    } else if max_gear <= 0 {
        // Retail 0x1007ce6f: TRANSMIS health 0 (tier 4) locks forward drive in neutral (gear 0, no torque)
        v.gear = 0;
        let target_rpm = if eff_throttle < 0.002 {
            IDLE_RPM
        } else {
            IDLE_RPM + 3950.0 * eff_throttle
        }
        .clamp(IDLE_RPM, REDLINE_RPM);
        v.rpm += (target_rpm - v.rpm) * (4.0 * dt).min(1.0);
    } else {
        let shift_rpm = if eff_throttle > 0.8 {
            SHIFT_RPM_FULL_THROTTLE
        } else {
            SHIFT_RPM_CRUISE
        };
        let mut chosen_gear = max_gear;
        for g in 1..=max_gear {
            let ratio = FORWARD_GEAR_RATIOS[(g - 1) as usize];
            let g_rpm = IDLE_RPM + wheel_rpm * ratio * v.spec.rear_differential;
            if g_rpm < shift_rpm {
                chosen_gear = g;
                break;
            }
        }
        v.gear = chosen_gear;
        let active_ratio = FORWARD_GEAR_RATIOS[(v.gear.clamp(1, 4) - 1) as usize];
        let target_rpm = if free_rev_mode {
            if eff_throttle < 0.002 {
                IDLE_RPM
            } else if wheel_rpm < 550.0 {
                IDLE_RPM + 3950.0 * eff_throttle
            } else {
                IDLE_RPM + 5450.0 * eff_throttle
            }
        } else {
            IDLE_RPM + wheel_rpm * active_ratio * v.spec.rear_differential
        }
        .clamp(IDLE_RPM, REDLINE_RPM);
        v.rpm += (target_rpm - v.rpm) * (4.0 * dt).min(1.0);
    }
    // Retail 0x1007d140: play trnsdmg.wav on a gear change when transmission is damaged
    if v.gear != prev_gear && trn_dmg_tier > 0 && v.engine_running && !v.destroyed {
        ev.trans_grind = true;
    }

    let total_gear_ratio = if v.gear < 0 {
        REVERSE_GEAR_RATIO * v.spec.rear_differential
    } else if v.gear >= 1 {
        FORWARD_GEAR_RATIOS[(v.gear.clamp(1, 4) - 1) as usize] * v.spec.rear_differential
    } else {
        0.0
    };

    let p_watts = if v.engine_running && !v.destroyed {
        engine_power_watts(&v.spec, v.rpm, v.gear, burnout_active) * engine_health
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
    let drive_mag = 0.0005 * eff_throttle * gear_mult * p_watts * total_gear_ratio * boost_mul;
    // Retail DLL 0x1007d730 / 0x1022ddb8 (128451760.0f verified under Wine): retail has zero
    // coasting or redline engine braking; deceleration off-throttle is pure aero + rolling drag.
    let net_rear_drive = if reverse_engaged {
        -drive_mag
    } else {
        drive_mag
    };

    let radii = v.spec.wheel_radii();
    let droops = v.spec.rest_droops();
    let quarter_mass = 0.25 * v.spec.mass_kg;
    let ai_anti_roll = !v.is_player;

    let cg_world = v.position + v.rotation * v.spec.cg_local;
    let mut rot_mat = Mat3::from_quat(v.rotation);
    let prev_omega_body = rot_mat.transpose() * v.angular_velocity;

    let mut force_pass1 = Vec3::new(0.0, -v.spec.mass_kg * GRAVITY, 0.0);
    let mut torque_pass1_body = Vec3::ZERO;
    let mut force_pass2 = Vec3::ZERO;
    let mut torque_pass2_body = Vec3::ZERO;

    let mut wheels_on_ground = 0usize;
    let impact_velocity = v.velocity;
    let mut deepest = 0.0;
    let mut contact_normal = Vec3::Y;
    let was_bottomed = v
        .prev_wheel_comp
        .iter()
        .enumerate()
        .any(|(i, &c)| c > droops[i] + 0.2 * radii[i])
        || v.prev_bumper_pen.iter().any(|&pen| pen > 0.0);
    let mut active_surface = v.surface_index;
    let rear_oiled = v.threats.oil_slick_timer > 0.0;

    #[derive(Clone, Copy)]
    struct GroundedWheel {
        r_local: Vec3,
        load: f32,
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

    for (i, gw_slot) in grounded_wheels.iter_mut().enumerate() {
        let is_front = i < 2;
        let r_wheel = radii[i];
        let rest_droop = droops[i];
        let max_up_travel = 0.20 * r_wheel;
        let max_compression = rest_droop + max_up_travel;
        let k_wheel = quarter_mass * GRAVITY / rest_droop;
        let c_wheel = 1.5 * (quarter_mass * k_wheel).sqrt();
        let mount_local = v.spec.wheel_offsets[i];
        let hub_world = v.position + v.rotation * mount_local;
        let full_droop_probe = hub_world - up_world * (r_wheel + rest_droop);
        let mut contact = world.sample_ground(full_droop_probe);
        // A box below a tire can support it, but cannot lift a car up
        // a vertical wall just because the wheel ray is within 1.5 m.
        let tire_base = hub_world - up_world * r_wheel;
        if up_world.y > 0.15
            && let Some(hit) =
                world.box_cap_hit(tire_base + up_world * max_up_travel, full_droop_probe)
        {
            let height = full_droop_probe.y + hit.push_out.length() / hit.normal.y.max(0.01);
            if hit.normal.y > 0.6 && height > contact.height {
                contact.height = height;
                contact.normal = hit.normal;
                contact.on_driveable_prop = true;
                contact.damage_per_sec = 0.0;
            }
        }
        let raw_comp = contact.height - full_droop_probe.y;
        let comp = raw_comp.clamp(0.0, max_compression + 0.35);

        if raw_comp > 0.0 && up_world.y > 0.15 {
            let travel = (comp - rest_droop).min(max_up_travel);
            v.wheel_travel[i] = travel.clamp(-rest_droop, max_up_travel);

            // Compression history is continuous across terrain/prop boundaries.
            v.prev_wheel_on_prop[i] = contact.on_driveable_prop;

            let v_comp = if dt > 0.0001 {
                ((comp - v.prev_wheel_comp[i]) / dt).clamp(-12.0, 12.0)
            } else {
                0.0
            };
            let mut f_spring = k_wheel * comp + c_wheel * v_comp;
            v.prev_wheel_comp[i] = comp;

            if f_spring > 0.0 {
                wheels_on_ground += 1;
                active_surface = contact.surface_index;
                let excess = raw_comp - max_compression;
                if excess > deepest {
                    deepest = excess;
                    contact_normal = contact.normal;
                }
                if excess > 0.0 {
                    f_spring *= 2.0;
                    bottomed_out_wheels += 1;
                }
                f_spring = f_spring.min(v.spec.mass_kg * GRAVITY * 4.5);

                if contact.damage_per_sec > 0.0 && v.speed_mps > 2.0 && !v.destroyed {
                    let dmg = contact.damage_per_sec * 0.25 * dt;
                    ev.surface_damage += dmg;
                    v.apply_damage(dmg, 3);
                }

                let contact_local = Vec3::new(
                    mount_local.x,
                    mount_local.y - r_wheel + travel,
                    mount_local.z,
                );
                let mut r_local = contact_local - v.spec.cg_local;
                if ai_anti_roll {
                    r_local.y = 0.0;
                }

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
                let n_eff = f_spring * eff_surface_friction;
                let f_grip_lat = n_eff * v.spec.tire_friction * susp_health;
                let f_skid_lat = n_eff * v.spec.tire_skid_friction * susp_health;
                let submerged = world.water_level > 0.01 && contact.height < world.water_level;
                if submerged {
                    v.threats.fire_timer = 0.0;
                }

                let wheel_steer = if is_front { -v.steer_angle } else { 0.0 };
                let wheel_local_rot = Quat::from_rotation_y(wheel_steer);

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
                torque_pass1_body += r_local.cross(f_p1_body);

                *gw_slot = Some(GroundedWheel {
                    r_local,
                    load: f_spring,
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
            v.wheel_travel[i] = -rest_droop;
            v.prev_wheel_comp[i] = 0.0;
            v.prev_wheel_on_prop[i] = false;
            v.wheel_skidding[i] = false;
        }
    }

    let was_grounded = v.grounded;
    v.surface_index = active_surface;
    // Exact 0x100630d8: vehicle is grounded if ANY wheel is in contact
    v.grounded = wheels_on_ground > 0;
    v.in_water = grounded_wheels.iter().flatten().any(|gw| gw.submerged);

    let bmin = v.spec.bbox_min + Vec3::new(0.06, 0.0, 0.16);
    let bmax = v.spec.bbox_max - Vec3::new(0.06, 0.0, 0.08);
    let corners = [
        Vec3::new(bmin.x, 0.0, bmin.z),
        Vec3::new(bmax.x, 0.0, bmin.z),
        Vec3::new(bmin.x, 0.0, bmax.z),
        Vec3::new(bmax.x, 0.0, bmax.z),
        Vec3::new(bmin.x, bmax.y, bmin.z),
        Vec3::new(bmax.x, bmax.y, bmin.z),
        Vec3::new(bmin.x, bmax.y, bmax.z),
        Vec3::new(bmax.x, bmax.y, bmax.z),
    ];
    let k_bump = 1.22 * GRAVITY * v.spec.mass_kg;
    let c_bump = 3.0 * (v.spec.mass_kg * k_bump).sqrt();
    // Exact 0x1006081c: underbody corners 0..3 only active when destroyed; roof corners 4..7 always active
    let start_corner = if v.destroyed { 0 } else { 4 };
    let mut corner_hit = false;
    let mut corner_depth = 0.0;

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
                deepest = deepest.max(pen);
                contact_normal = cg.normal;
            }
            let v_pen = ((pen - v.prev_bumper_pen[ci]) / dt).clamp(-15.0, 15.0);
            v.prev_bumper_pen[ci] = pen;
            if pen > 2.0 {
                let vn = v.velocity.dot(cg.normal);
                if vn < 0.0 {
                    v.velocity = (v.velocity - cg.normal * (2.0 * vn)) * 0.2;
                }
            } else {
                let f_n =
                    (k_bump * pen + c_bump * v_pen).clamp(0.0, v.spec.mass_kg * GRAVITY * 6.0);
                let f_vec = cg.normal * f_n;
                let r_c = cworld - cg_world;
                force_pass1 += f_vec;
                torque_pass1_body += rot_mat.transpose() * r_c.cross(f_vec);

                // Exact 0x10064bc0: scraping friction only when destroyed or inverted, scaled by -(up.n) when upright-intact
                let up_dot_n = up_world.dot(cg.normal);
                if v.destroyed || up_dot_n < 0.0 {
                    let v_c = v.velocity + v.angular_velocity.cross(r_c);
                    let v_tan = v_c - cg.normal * v_c.dot(cg.normal);
                    let tan_spd = v_tan.length();
                    if tan_spd > 0.1 {
                        let inv_scale = if v.destroyed {
                            1.0
                        } else {
                            (-up_dot_n).clamp(0.0, 1.0)
                        };
                        let f_fric = -(v_tan / tan_spd)
                            * (4.0 * f_n * (0.05 * tan_spd).min(1.0) * inv_scale);
                        force_pass2 += f_fric;
                        torque_pass2_body += rot_mat.transpose() * r_c.cross(f_fric);
                    }
                }
            }
        } else {
            v.prev_bumper_pen[ci] = 0.0;
        }
    }

    // Track airborne height independently of wheel grounding. A soft touch may
    // precede bottom-out, and an inverted car may only touch on its roof.
    if !v.grounded && !corner_hit {
        if was_grounded || was_bottomed {
            v.air_peak_y = v.position.y;
        } else {
            v.air_peak_y = v.air_peak_y.max(v.position.y);
        }
    } else if deepest > 0.0 && !was_bottomed {
        let drop_height = (v.air_peak_y - v.position.y).max(0.0);
        // Exact DLL 0x10063144 (J1): closing speed into contact normal, not raw -v.y
        let closing = (-impact_velocity.dot(contact_normal)).max(0.0);
        if drop_height > 30.0 && !v.destroyed {
            // Exact 0x100630d8 (ds:0x1022d308 = 30.0 m): fatal fall!
            v.apply_damage(v.spec.max_armor + v.spec.max_internal + 5000.0, 3);
        } else if !v.destroyed {
            // Exact DLL 0x10063144..0x10063558 impact damage formula
            let mut dmg = 0.0_f32;
            if closing > 20.0 {
                dmg += (closing - 20.0) * closing * 5.0;
            }
            if up_world.dot(contact_normal) < 0.0 && prev_speed > 10.0 {
                dmg += (prev_speed - 10.0) * prev_speed * 5.0;
            }
            if dmg > 0.0 {
                v.apply_damage(dmg, if bottomed_out_wheels >= 2 { 2 } else { 3 });
                // Exact DLL 0x10063558 (J3): grounded landing with dmg > 3000 rolls
                // (dmg - 3000) * 0.015 % chance of one SUSPENSI damage level (+0.25)
                if dmg > 3000.0 {
                    let susp_chance = ((dmg - 3000.0) * 0.00015).clamp(0.0, 1.0);
                    let hash = v.position.x.to_bits().wrapping_mul(73856093)
                        ^ v.position.z.to_bits().wrapping_mul(19349663)
                        ^ (dmg as u32).wrapping_mul(83492791);
                    let roll = (hash as f32) / (u32::MAX as f32);
                    if roll < susp_chance {
                        v.internal_damage.suspension =
                            (v.internal_damage.suspension + 0.25).min(1.0);
                    }
                }
            }
        }
        v.air_peak_y = v.position.y;
    } else if deepest > 0.0 || was_grounded || v.velocity.y >= 0.0 {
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
    v.angular_velocity = w0 + alpha1_world * dt;
    if v.angular_velocity.length_squared() > MAX_OMEGA_RAD_S * MAX_OMEGA_RAD_S {
        v.angular_velocity = v.angular_velocity.normalize() * MAX_OMEGA_RAD_S;
    }

    // Exact RigidBody::Pass1 -> Pass2 orientation update (0x10101013):
    // Rebuild rotation matrix with Pass-1 midpoint quaternion before Pass 2 tire traction runs
    let w_p1_mid = (w0 + v.angular_velocity) * 0.5;
    let dq_p1 = Quat::from_xyzw(w_p1_mid.x, w_p1_mid.y, w_p1_mid.z, 0.0) * v.rotation * (0.5 * dt);
    let q_p1 = Quat::from_xyzw(
        v.rotation.x + dq_p1.x,
        v.rotation.y + dq_p1.y,
        v.rotation.z + dq_p1.z,
        v.rotation.w + dq_p1.w,
    )
    .normalize();
    rot_mat = Mat3::from_quat(q_p1);
    let vel_body_p2 = rot_mat.transpose() * v.velocity;
    let omega_body_p2 = rot_mat.transpose() * v.angular_velocity;
    // Exact 0x10064780: off-engine/parked hold drag = 0.1 * mass
    let engine_hold = if !v.engine_running || v.destroyed {
        0.1 * v.spec.mass_kg
    } else {
        0.0
    };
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
        let v_pt_body = vel_body_p2 + omega_body_p2.cross(gw.r_local);
        let v_pt_wheel = gw.wheel_local_rot.inverse() * v_pt_body;
        let v_loc_x = v_pt_wheel.x;
        let v_loc_z = v_pt_wheel.z;

        let mut latched_this_step = gw.hb_wheel || gw.drive_broke_traction;

        let mut f_brake_wheel = 0.0_f32;
        let wheel_brake_in = if gw.hb_wheel { 1.0 } else { eff_brake };
        if wheel_brake_in > 1e-4 {
            let brake_force_max = 1000.0 * v.spec.brakes_force * brake_health / radii[i];
            let req_brake = (-wheel_brake_in * brake_force_max * 0.3 * v_loc_z)
                .clamp(-brake_force_max, brake_force_max);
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
        let corner_k = if v.is_player { 12.0 } else { 1.0 };

        // All four contacts use the same pass-1 velocity. At 80 Hz the
        // retail player gain can reverse a tiny slip in one step, feeding
        // alternating yaw back into an otherwise straight ramp approach.
        // Share the impulse that would stop slip at this contact among
        // the four tires, including the rotational response at the hub.
        let lever = gw.r_local.cross(gw.wheel_local_rot * Vec3::X);
        let inv_contact_mass = inv_mass + lever.dot(lever * inv_i_body);
        let damping = (gw.f_grip_lat * corner_k).min(0.25 / (dt * inv_contact_mass));
        let mut f_lat = (-damping * v_loc_x).clamp(-f_active_lat, f_active_lat);

        // Exact DLL 0x100cce99..0x100cced5 (K2): friction-circle rescale does NOT write the skid latch
        let comb_sq = f_lat * f_lat + f_brake_wheel * f_brake_wheel;
        if comb_sq > f_active_lat * f_active_lat {
            let scale = f_active_lat / comb_sq.sqrt();
            f_lat *= scale;
            f_brake_wheel *= scale;
        }

        // Exact DLL 0x100cbeb0 (K1 & K2) per grounded wheel not already latched this step:
        // 1. |v_wheel_lateral| > 5.0 -> latch skid
        // 2. else if not already skidding -> stay gripping
        // 3. else if front wheel (ref speed = 0) -> release skid
        // 4. else (rear wheel already skidding) -> keep skid only while wheelspin persists
        if !latched_this_step {
            if v_loc_x.abs() > 5.0 {
                v.wheel_skidding[i] = true;
            } else if v.wheel_skidding[i] {
                // 0x1007d4f2 and 0x100cbf71..0x100cbff6. The rear
                // reference stays signed even when both tires are spinning.
                let spin = rear_wheel_omega * radii[i];
                v.wheel_skidding[i] =
                    i >= 2 && (spin * v_loc_z < 0.0 || spin.abs() - v_loc_z.abs() > 5.0);
            }
        }

        // Exact 0x100ccf4d..0x100ccf7a (P3): surface rr < 1e-5 defaults to 1.0; submerged or blown wheel applies 20x (400x total)
        let base_rr = if gw.rolling_resistance < 1e-5 {
            1.0
        } else {
            gw.rolling_resistance
        };
        let water_or_blown_mul = if gw.submerged || v.wheel_blown[i] {
            20.0
        } else {
            1.0
        };
        let roll_k = base_rr * 20.0 * water_or_blown_mul + engine_hold;
        let f_p2_wheel = Vec3::new(
            f_lat - roll_k * v_loc_x,
            0.0,
            f_brake_wheel - roll_k * v_loc_z,
        );
        let f_p2_body = gw.wheel_local_rot * f_p2_wheel;
        force_pass2 += q_p1 * f_p2_body;
        let mut torque = gw.r_local.cross(f_p2_body);
        // The DLL can zero the whole vertical lever (0x10064853).
        // For players retain visible lean but limit lateral load transfer
        // to 70% of each spring's restoring moment on supported turns.
        // Leave pitch, yaw, uneven landings and airborne rotation alone.
        if v.is_player && wheels_on_ground >= 3 && up_world.y > 0.7 {
            let limit = 0.7 * gw.r_local.x.abs() * gw.load;
            torque.z = torque.z.clamp(-limit, limit);
        }
        torque_pass2_body += torque;
    }
    // 0x10067d74..0x10067e40: retain individual latches below the
    // threshold but suppress tire audio and marks at rest.
    v.skidding = v.velocity.length_squared() >= 1.0
        && v.wheel_skidding.iter().filter(|&&skid| skid).count() >= 2;

    let spd_mag = v.velocity.length();
    let f_drag = -v.velocity * (v.spec.coef_drag * spd_mag);
    force_pass2 += f_drag;

    let alpha2_body = torque_pass2_body * inv_i_body;
    let alpha2_world = rot_mat * alpha2_body;

    v.velocity += (force_pass2 * inv_mass) * dt;
    v.angular_velocity += alpha2_world * dt;

    if v.angular_velocity.length_squared() > MAX_OMEGA_RAD_S * MAX_OMEGA_RAD_S {
        v.angular_velocity = v.angular_velocity.normalize() * MAX_OMEGA_RAD_S;
    }

    // Retail DLL 0x10064190: player yaw stabiliser when all 4 wheel skid latches (+0x19a) are set
    // and speed > 8.1 m/s; linear in already-squared steer input with no reverse sign flip.
    if v.is_player && v.wheel_skidding.iter().all(|&s| s) && spd_mag > 8.1 {
        let t = ((spd_mag - 8.1) / 5.3).clamp(0.0, 1.0);
        let omega_body = rot_mat.transpose() * v.angular_velocity;
        let w_target = -std::f32::consts::PI * steer_curved;
        let w_goal = omega_body.y + (w_target - omega_body.y) * t;
        // 0x1006430a: snap the final small error rather than integrating
        // an imperceptible correction indefinitely.
        let error = w_goal - prev_omega_body.y;
        let w_new = if dt > 0.95 || error.abs() < 0.005 {
            w_goal
        } else {
            prev_omega_body.y + error * dt
        };
        if (w_new - w_goal).abs() < (omega_body.y - w_goal).abs() {
            v.angular_velocity = rot_mat * Vec3::new(omega_body.x, w_new, omega_body.z);
        }
    }

    let new_speed = v.velocity.length();
    if corner_hit && new_speed > 2.0 && new_speed > prev_speed {
        v.velocity = v.velocity.normalize() * (prev_speed * 0.8);
    }

    // The velocity-proportional rear brake (0x100ccd20) produces no force
    // at rest. Allow static hold on the 15.8 degree Tube deck with both
    // rear tires planted. Preserve the idle limit and the first tire strike.
    let parking = input.handbrake
        && brake_health > 0.0
        && grounded_wheels[2].is_some()
        && grounded_wheels[3].is_some();
    let min_normal_y = if parking { 0.95 } else { 0.965 };
    if wheels_on_ground >= 3
        && was_grounded
        && !v.destroyed
        && input.throttle <= 0.0
        && input.brake <= 0.0
        && (!input.handbrake || parking)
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
    let cg_next = cg_world + v_mid * dt;
    let dq = Quat::from_xyzw(w_mid.x, w_mid.y, w_mid.z, 0.0) * v.rotation * (0.5 * dt);
    v.rotation = Quat::from_xyzw(
        v.rotation.x + dq.x,
        v.rotation.y + dq.y,
        v.rotation.z + dq.z,
        v.rotation.w + dq.w,
    )
    .normalize();

    v.position = cg_next - v.rotation * v.spec.cg_local;

    v.position.x = v.position.x.clamp(32.0, 4064.0);
    v.position.z = v.position.z.clamp(32.0, 4064.0);

    if up_world.y > 0.0 {
        if previous_position.y > v.position.y
            && let Some(hit) = world.box_cap_hit(previous_position, v.position)
        {
            v.position += hit.push_out;
            v.velocity -= hit.normal * v.velocity.dot(hit.normal).min(0.0);
            // This sweep has consumed the impact. Do not differentiate
            // the positional correction as a second shock next tick.
            v.prev_wheel_comp = droops;
            v.grounded = true;
        }
        for &corner in &corners[4..] {
            let from = previous_position + previous_rotation * corner;
            let to = v.position + v.rotation * corner;
            if let Some(hit) = world.ceiling_hit(from, to) {
                v.position += hit.push_out;
                v.velocity -= hit.normal * v.velocity.dot(hit.normal).min(0.0);
            }
        }
    }

    // The recovery ray may only include decks crossed from above. On an
    // ascent (or a short descent), only terrain can require deep recovery.
    let floor = if previous_position.y - v.position.y > 1.15 && v.velocity.y < 0.0 {
        world
            .sample_ground_below(v.position, previous_position.y)
            .height
    } else {
        world
            .terrain
            .sample_height(v.position.x, v.position.z)
            .unwrap_or_default()
    };
    if v.position.y < floor - 1.15 {
        v.position.y = floor - 0.25;
        if v.velocity.y < 0.0 {
            v.velocity.y = -v.velocity.y * 0.20;
        }
    }

    let (yaw, pitch, roll) = v.rotation.to_euler(glam::EulerRot::YXZ);
    v.yaw = yaw;
    v.pitch = pitch;
    v.roll = roll;

    if let Some((hit, contact_pt)) =
        resolve_pill_world_collision(v.position, v.rotation, &v.spec, world)
    {
        // Use the CG at the contact pose, before translating the entire
        // body out of penetration. A rotating nose can strike a wall even
        // when the CG travels parallel to it (0x10102941..0x10102a35).
        let arm = collision_arm(v, contact_pt);
        let into = (v.velocity + v.angular_velocity.cross(arm)).dot(hit.normal);
        v.position += hit.push_out;
        if into < 0.0 {
            let impact = -into;
            let dw = angular_response(v, arm, hit.normal);
            let j_mag = -1.20 * into / (inv_mass + arm.cross(hit.normal).dot(dw));
            v.velocity += hit.normal * (j_mag * inv_mass);
            v.angular_velocity =
                (v.angular_velocity + dw * j_mag).clamp_length_max(MAX_OMEGA_RAD_S);
            if impact > 20.0 {
                let veff = impact.min(60.0);
                let dmg = 5.0 * veff * (veff - 20.0);
                ev.wall_impact_speed = impact;
                v.apply_damage(dmg, 1);
            } else if impact > 9.5 {
                ev.wall_impact_speed = impact;
            }
        }
    }

    v.speed_mps = Vec3::new(v.velocity.x, 0.0, v.velocity.z).length();
    let signed_spd = v.velocity.dot(v.forward());
    v.wheel_spin = (v.wheel_spin + (signed_spd / v.spec.wheel_radius) * dt) % std::f32::consts::TAU;

    ev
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
    resolve_vehicle_contact(a, b, pass, crate::FIXED_DT).map(|(impact, da, db, _)| (impact, da, db))
}

// 0x10102941..0x10102a35: remove the vertical arm in body space,
// normalize to 1.48 m, then use the rotated collision inertia.
fn collision_arm(v: &VehicleState, point: Vec3) -> Vec3 {
    let local = v.rotation.inverse() * (point - v.position) - v.spec.cg_local;
    v.rotation * local.with_y(0.0).normalize_or_zero() * 1.48
}

fn angular_response(v: &VehicleState, arm: Vec3, normal: Vec3) -> Vec3 {
    if v.spec.locomotion == ChassisLocomotion::TurretBunker {
        return Vec3::ZERO;
    }
    let torque = v.rotation.inverse() * arm.cross(normal);
    v.rotation * (torque / v.spec.inertia_col.max(Vec3::splat(1.0)))
}

pub(crate) fn resolve_vehicle_contact(
    a: &mut VehicleState,
    b: &mut VehicleState,
    pass: usize,
    dt: f32,
) -> Option<(f32, f32, f32, bool)> {
    const KICKS: [f32; 4] = [0.0, 1.6, 2.9, 4.7];
    let pass = pass.min(3);
    let ca = a.position + a.rotation * a.spec.bbox_center;
    let cb = b.position + b.rotation * b.spec.bbox_center;
    let delta = cb - ca;
    let max_reach = a.spec.bounding_radius + b.spec.bounding_radius;
    if delta.length_squared() >= max_reach * max_reach {
        return None;
    }

    let axes = |v: &VehicleState| [v.rotation * Vec3::X, v.up(), v.forward()];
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
    let edge_axes = aa.into_iter().flat_map(|x| ba.map(|y| x.cross(y)));
    for axis in aa.into_iter().chain(ba).chain(edge_axes) {
        if axis.length_squared() < 1e-10 {
            continue;
        }
        let dist = delta.dot(axis);
        let overlap = radius(aa, ah, axis) + radius(ba, bh, axis) - dist.abs();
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
    // A sub-millimetre clearance prevents f32 rounding at large world XZ from
    // turning a fully separated free pair into a retry.
    let pen = min_pen + 0.0005;
    let kick_dir = (a.position - b.position).normalize_or(-n);

    let inverse_mass = |v: &VehicleState| {
        if v.spec.locomotion == ChassisLocomotion::TurretBunker {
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

    a.position -= n * (pen * (inv_a / inv_sum));
    b.position += n * (pen * (inv_b / inv_sum));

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

    // 0x101d0294..0x101d0387 tests the direction to the hit, not the
    // separating axis. A side swipe near the rear mustn't trigger a ram.
    let front = |v: &VehicleState| {
        (p_contact - v.position)
            .normalize_or_zero()
            .dot(v.forward())
            > 0.832
    };
    let a_front_ram = front(a);
    let b_front_ram = front(b);
    let cuts_a = pass == 0 && b_front_ram && b.spec.has_carbide_cutters && !b.destroyed;
    let cuts_b = pass == 0 && a_front_ram && a.spec.has_carbide_cutters && !a.destroyed;

    let vel_a_pt = a.velocity + a.angular_velocity.cross(r_vec_a);
    let vel_b_pt = b.velocity + b.angular_velocity.cross(r_vec_b);
    let sep_vel = (vel_b_pt - vel_a_pt).dot(n);

    let mut impact = 0.0_f32;
    let mut dmg_to_a = 0.0_f32;
    let mut dmg_to_b = 0.0_f32;

    if sep_vel < 0.0 {
        let dw_a = angular_response(a, r_vec_a, n);
        let dw_b = angular_response(b, r_vec_b, n);
        let denom = inv_sum + r_vec_a.cross(n).dot(dw_a) + r_vec_b.cross(n).dot(dw_b);

        impact = -sep_vel;
        let restitution = if inv_a == 0.0 || inv_b == 0.0 {
            0.2
        } else {
            0.6
        };
        let impulse = -(1.0 + restitution) * sep_vel / denom * ((pass + 5) as f32 * 0.2);
        a.velocity -= n * (impulse * inv_a);
        b.velocity += n * (impulse * inv_b);

        a.angular_velocity =
            (a.angular_velocity - dw_a * impulse).clamp_length_max(MAX_OMEGA_RAD_S);
        b.angular_velocity =
            (b.angular_velocity + dw_b * impulse).clamp_length_max(MAX_OMEGA_RAD_S);

        // Apply collision damage only on initial contact pass so wedge escalation doesn't multiply damage
        if pass == 0 {
            let v_eff = (impulse * inv_sum).min(60.0);
            // Exact DLL 0x101cffc1: zero car-vs-car collision damage at v_eff <= 20 m/s; 5*v*(v-20) above 20
            if v_eff > 20.0 {
                let base_dmg = 5.0 * v_eff * (v_eff - 20.0);
                let mut mul_a = inv_a / inv_sum;
                let mut mul_b = inv_b / inv_sum;

                if a.spec.has_front_bumper && a_front_ram {
                    mul_a *= 0.2;
                    mul_b *= 3.0;
                }
                if b.spec.has_front_bumper && b_front_ram {
                    mul_b *= 0.2;
                    mul_a *= 3.0;
                }

                dmg_to_a = base_dmg * mul_a;
                dmg_to_b = base_dmg * mul_b;
            }
        }
    }

    // 0x101a13b4..0x101a13ea: cutter damage = WDF Damages * dt.
    // This contact weapon works even below the ram threshold.
    if cuts_a {
        dmg_to_a += b.contact_damage_bonus * dt;
    }
    if cuts_b {
        dmg_to_b += a.contact_damage_bonus * dt;
    }
    a.apply_damage(dmg_to_a, a.id ^ b.id);
    b.apply_damage(dmg_to_b, b.id ^ (a.id << 1));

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

    Some((impact, dmg_to_a, dmg_to_b, cuts_a || cuts_b))
}
