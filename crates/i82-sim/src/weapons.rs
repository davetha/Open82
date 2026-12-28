use std::collections::HashMap;

use glam::Vec3;
use i82_formats::ascii::{VehicleDef, WeaponDef, decode_i82_text, parse_wdf};
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};

use crate::vehicle::{GRAVITY, VehicleState};
use crate::world::SimWorld;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WeaponClass {
    Slug,
    Cannon,
    Rocket,
    IrMissile,
    RadarMissile,
    Flame,
    KarpoonChip,
    KarpoonHavik,
    KarpoonMagma,
    DropperOil,
    DropperFire,
    DropperMine,
    DropperPaint,
    ContactBumper,
    ContactCutters,
    Mortar,
    Laser,
    OrbitalUplink,
    SpecialFlare,
    SpecialChaff,
    SpecialNo2,
    SpecialExtinguisher,
    SpecialSuccler,
    Shield,
}

impl WeaponClass {
    pub fn classify(id: &str, name: &str) -> Self {
        let low = format!("{} {}", id.to_ascii_lowercase(), name.to_ascii_lowercase());
        if low.contains("flare") {
            Self::SpecialFlare
        } else if low.contains("chaff") {
            Self::SpecialChaff
        } else if low.contains("no2") || low.contains("n02") || low.contains("nitro") {
            Self::SpecialNo2
        } else if low.contains("extinguish")
            || low.contains("fire_x")
            || low.contains("fire-x")
            || low.contains("gspfire")
        {
            Self::SpecialExtinguisher
        } else if low.contains("succl") || low.contains("sccl") {
            Self::SpecialSuccler
        } else if low.contains("shield") || low.contains("armor") {
            Self::Shield
        } else if low.contains("chip") {
            Self::KarpoonChip
        } else if low.contains("havik") {
            Self::KarpoonHavik
        } else if low.contains("magma") {
            Self::KarpoonMagma
        } else if low.contains("oil") {
            Self::DropperOil
        } else if low.contains("fire_drop") || low.contains("lava") {
            Self::DropperFire
        } else if low.contains("mine") {
            Self::DropperMine
        } else if low.contains("paint") || low.contains("spray") {
            Self::DropperPaint
        } else if low.contains("bumper") {
            Self::ContactBumper
        } else if low.contains("carbide") || low.contains("cutter") {
            Self::ContactCutters
        } else if low.contains("mortar") {
            Self::Mortar
        } else if low.contains("uplink") || low.contains("l.a.r.s") || low.contains("lars") {
            Self::OrbitalUplink
        } else if low.contains("laser") {
            Self::Laser
        } else if low.contains("flame") || low.contains("fire-fry") {
            Self::Flame
        } else if low.contains("ir_missile")
            || low.contains("aim-nein")
            || low.contains("ir missile")
        {
            Self::IrMissile
        } else if low.contains("radar_missile")
            || low.contains("dr. radar")
            || low.contains("radar missile")
        {
            Self::RadarMissile
        } else if low.contains("rocket") || low.contains("fire-rite") {
            Self::Rocket
        } else if low.contains("cannon") || low.contains("homekeeper") {
            Self::Cannon
        } else {
            Self::Slug
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Slug => "slug",
            Self::Cannon => "cannon",
            Self::Rocket => "rocket",
            Self::IrMissile => "ir_missile",
            Self::RadarMissile => "radar_missile",
            Self::Flame => "flame",
            Self::KarpoonChip => "karpoon_chip",
            Self::KarpoonHavik => "karpoon_havik",
            Self::KarpoonMagma => "karpoon_magma",
            Self::DropperOil => "dropper_oil",
            Self::DropperFire => "dropper_fire",
            Self::DropperMine => "dropper_mine",
            Self::DropperPaint => "dropper_paint",
            Self::ContactBumper => "bumper",
            Self::ContactCutters => "cutters",
            Self::Mortar => "mortar",
            Self::Laser => "laser",
            Self::OrbitalUplink => "orbital_uplink",
            Self::SpecialFlare => "flare",
            Self::SpecialChaff => "chaff",
            Self::SpecialNo2 => "no2",
            Self::SpecialExtinguisher => "extinguisher",
            Self::SpecialSuccler => "succler",
            Self::Shield => "shield",
        }
    }

    pub fn from_slug(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "cannon" => Self::Cannon,
            "rocket" => Self::Rocket,
            "ir_missile" => Self::IrMissile,
            "radar_missile" => Self::RadarMissile,
            "flame" => Self::Flame,
            "karpoon_chip" => Self::KarpoonChip,
            "karpoon_havik" => Self::KarpoonHavik,
            "karpoon_magma" => Self::KarpoonMagma,
            "dropper_oil" => Self::DropperOil,
            "dropper_fire" => Self::DropperFire,
            "dropper_mine" => Self::DropperMine,
            "dropper_paint" => Self::DropperPaint,
            "bumper" => Self::ContactBumper,
            "cutters" => Self::ContactCutters,
            "mortar" => Self::Mortar,
            "laser" => Self::Laser,
            "orbital_uplink" => Self::OrbitalUplink,
            "flare" => Self::SpecialFlare,
            "chaff" => Self::SpecialChaff,
            "no2" => Self::SpecialNo2,
            "extinguisher" => Self::SpecialExtinguisher,
            "succler" => Self::SpecialSuccler,
            "shield" => Self::Shield,
            _ => Self::Slug,
        }
    }

    pub fn is_special(self) -> bool {
        matches!(
            self,
            Self::SpecialFlare
                | Self::SpecialChaff
                | Self::SpecialNo2
                | Self::SpecialExtinguisher
                | Self::SpecialSuccler
        )
    }

    pub fn requires_lock(self) -> bool {
        matches!(self, Self::IrMissile | Self::RadarMissile)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponSlot {
    pub id: String,
    pub display_name: String,
    pub mount: String,
    pub turreted: bool,
    pub yaw_rate: f32,
    pub pitch_rate: f32,
    pub turret_yaw: f32,
    pub turret_pitch: f32,
    pub class: WeaponClass,
    pub ammo: u32,
    pub max_ammo: u32,
    pub bullet_velocity: f32,
    pub max_range: f32,
    pub fire_rate: f32,
    pub damage: f32,
    /// Parsed from `.wdf` `Fire_Deviation`, unused by retail `i82sim.dll` (`0x1026dcc0` has no loader entry).
    pub deviation: f32,
    pub cooldown: f32,
    #[serde(default)]
    pub recharge_accum: f32,
    pub firing_sound: String,
}

impl WeaponSlot {
    pub fn from_wdf(wdf: &WeaponDef, mount: &str) -> Self {
        let class = WeaponClass::classify(&wdf.id, &wdf.name);
        // Retail parity (W-1): only dedicated turret weapons with Yaw_Rate auto-aim; fixed Top roof guns fire forward.
        let turreted = wdf.yaw_rate.is_some();
        let max_ammo = if class == WeaponClass::Flame {
            (wdf.max_ammo.max(12) as u32) * 10
        } else if class == WeaponClass::Laser {
            (wdf.max_ammo.max(5) as u32) * 10
        } else if class == WeaponClass::DropperPaint {
            (wdf.max_ammo.max(14) as u32) * 10
        } else if class == WeaponClass::DropperOil {
            // Exact DLL 0x101b3ca0 (D1): 14 s continuous oil tank (10 ticks/s -> 140 units)
            (wdf.max_ammo.max(14) as u32) * 10
        } else if class == WeaponClass::DropperFire {
            // Exact DLL 0x101b3ca0 (D1): 8 s continuous fire tank (10 ticks/s -> 80 units)
            (wdf.max_ammo.max(8) as u32) * 10
        } else if wdf.max_ammo > 0 {
            wdf.max_ammo as u32
        } else {
            50
        };
        let fire_rate = if matches!(
            class,
            WeaponClass::Flame
                | WeaponClass::Laser
                | WeaponClass::DropperPaint
                | WeaponClass::DropperOil
                | WeaponClass::DropperFire
        ) {
            10.0
        } else if wdf.fire_rate > 0.0 {
            wdf.fire_rate.clamp(0.05, 25.0)
        } else {
            2.0
        };
        let low_id = wdf.id.to_ascii_lowercase();
        let default_sound = match class {
            WeaponClass::Slug
                if low_id.contains("heavy")
                    || low_id.contains("hmg")
                    || low_id.contains("auto") =>
            {
                "whacfire.wav"
            }
            // A1: Cannon / Machine Cannon uses shipped wmcan.wav / wcanfire.wav
            WeaponClass::Cannon if low_id.contains("auto") || low_id.contains("mach") => {
                "wmcan.wav"
            }
            WeaponClass::Cannon => "wcanfire.wav",
            WeaponClass::Rocket => "wrockfire.wav",
            WeaponClass::IrMissile | WeaponClass::RadarMissile => "missile.wav",
            WeaponClass::Flame => "wflamthr.wav",
            WeaponClass::Laser => "wcutlase.wav",
            WeaponClass::OrbitalUplink => "wlarfira.wav",
            WeaponClass::Mortar => "wmortarx.wav",
            WeaponClass::DropperOil => "wsmodrop.wav",
            WeaponClass::DropperMine => "wminedrp.wav",
            WeaponClass::DropperFire => "wfiredrp.wav",
            WeaponClass::DropperPaint => "wpaidrop.wav",
            WeaponClass::ContactCutters => "wcarbcut.wav",
            WeaponClass::KarpoonChip | WeaponClass::KarpoonHavik | WeaponClass::KarpoonMagma => {
                "wkarfire.wav"
            }
            // Exact DLL weapon table 0x101beaf9..0x101bf339 (W1): Light MG plays wmacfire.wav, never wlmgun.wav
            _ => "wmacfire.wav",
        };
        let raw_wdf_sound = wdf.firing_sound.trim();
        let firing_sound = if raw_wdf_sound.is_empty()
            || raw_wdf_sound.eq_ignore_ascii_case("wlmgun.wav")
            || raw_wdf_sound.eq_ignore_ascii_case("whmgun.wav")
            || raw_wdf_sound.eq_ignore_ascii_case("wvulcan.wav")
            || raw_wdf_sound.eq_ignore_ascii_case("shield.wav")
        {
            default_sound.to_string()
        } else {
            raw_wdf_sound.to_ascii_lowercase()
        };

        Self {
            id: wdf.id.clone(),
            display_name: if wdf.name.is_empty() {
                wdf.id.clone()
            } else {
                wdf.name.clone()
            },
            mount: mount.to_string(),
            turreted,
            yaw_rate: wdf.yaw_rate.unwrap_or(1.0).max(0.1),
            pitch_rate: wdf.pitch_rate.unwrap_or(1.0).max(0.1),
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class,
            ammo: max_ammo,
            max_ammo,
            bullet_velocity: if wdf.bullet_velocity > 0.0 {
                wdf.bullet_velocity.max(25.0)
            } else {
                140.0
            },
            max_range: if wdf.max_range > 0.0 {
                wdf.max_range.max(30.0)
            } else {
                300.0
            },
            fire_rate,
            damage: if wdf.damages > 0.0 {
                wdf.damages
            } else if matches!(
                class,
                WeaponClass::KarpoonChip
                    | WeaponClass::KarpoonHavik
                    | WeaponClass::KarpoonMagma
                    | WeaponClass::DropperOil
                    | WeaponClass::DropperPaint
            ) {
                0.0
            } else if class.is_special() {
                // W-M3: defensive specials (flare / chaff / Fire-X / NO2 / SuCCLeR) ship `Damage: 0` and
                // never deal projectile damage - keep 0 instead of the generic 400 fallback.
                0.0
            } else {
                400.0
            },
            deviation: if wdf.fire_deviation > 0.0 {
                wdf.fire_deviation
            } else {
                0.03
            },
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound,
        }
    }

    pub(crate) fn seeker(&self) -> Option<(WeaponClass, bool)> {
        self.class.requires_lock().then(|| {
            let mount = self.mount.to_ascii_lowercase();
            (
                self.class,
                mount.starts_with("back") || mount.starts_with("rear"),
            )
        })
    }

    // 0x100b6140, 0x100b6440: range is horizontal but the cone is
    // measured in the mount's frame, including chassis pitch and roll.
    pub(crate) fn can_lock(&self, shooter: &VehicleState, target: &VehicleState) -> bool {
        let Some((class, rear)) = self.seeker() else {
            return false;
        };
        let offset = target.position - shooter.position;
        if !target.engine_running
            || target.destroyed
            || shooter.id == target.id
            || offset.x * offset.x + offset.z * offset.z > 300.0 * 300.0
        {
            return false;
        }
        let f = offset.dot(shooter.forward()) * if rear { -1.0 } else { 1.0 };
        let u = offset.dot(shooter.up());
        let r = offset.dot(shooter.right());
        let d = offset.length();
        match class {
            WeaponClass::IrMissile => {
                f >= std::f32::consts::FRAC_1_SQRT_2 * d && u.abs() < f && 7.5 * r * r < f * f
            }
            WeaponClass::RadarMissile => {
                f >= 0.832 * d && 3.0 * u * u < f * f && 3.0 * r * r < f * f
            }
            _ => false,
        }
    }

    pub fn recharge_fraction(&self) -> f32 {
        let interval = 1.0 / self.fire_rate.max(0.05);
        (1.0 - (self.cooldown / interval)).clamp(0.0, 1.0)
    }

    pub fn ammo_fraction(&self) -> f32 {
        if self.max_ammo == 0 {
            0.0
        } else {
            (self.ammo as f32 / self.max_ammo as f32).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct WeaponCatalog {
    pub by_id: HashMap<String, WeaponDef>,
}

impl WeaponCatalog {
    pub fn load_from_vfs(vfs: &dyn VfsProvider) -> Self {
        let mut by_id = HashMap::new();
        for file in vfs.list_by_ext("wdf") {
            if let Ok(bytes) = vfs.read_bytes(&file)
                && let Ok(wdf) = parse_wdf(&decode_i82_text(&bytes))
            {
                by_id.insert(wdf.id.to_ascii_lowercase(), wdf.clone());
                by_id.insert(file.trim_end_matches(".wdf").to_ascii_lowercase(), wdf);
            }
        }
        Self { by_id }
    }

    pub fn get(&self, id: &str) -> Option<&WeaponDef> {
        self.by_id.get(&id.trim().to_ascii_lowercase())
    }

    pub fn build_loadout(
        &self,
        vdf: &VehicleDef,
        ensure_starter_kit: bool,
    ) -> (Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
        let mut weapons = Vec::new();
        let mut specials = Vec::new();
        let mut contact_bonus = 0.0_f32;

        for item in &vdf.weapons {
            if let Some(wdf) = self.get(&item.name) {
                let slot = WeaponSlot::from_wdf(wdf, &item.mount);
                match slot.class {
                    // The bumper modifies the ram split. Only cutters
                    // dispatch WDF damage independently (0x101a13c6).
                    WeaponClass::ContactBumper => {}
                    WeaponClass::ContactCutters => contact_bonus += slot.damage,
                    c if c.is_special() => specials.push(slot),
                    WeaponClass::Shield => {}
                    _ => weapons.push(slot),
                }
            }
        }

        for item in &vdf.specials {
            if let Some(wdf) = self.get(&item.name) {
                let slot = WeaponSlot::from_wdf(wdf, &item.mount);
                // Retail W3: 29 campaign/egg VDFs list `Armor` under Specials; never push Shield/Armor as a selectable special slot
                if slot.class.is_special() {
                    specials.push(slot);
                }
            }
        }

        if ensure_starter_kit && weapons.is_empty() {
            for (id, mount) in [
                ("Light_Machine_Gun", "Front"),
                ("Rocket_Launcher", "Top"),
                ("IR_Missile_Launcher", "Top"),
                ("Oil_Dropper", "Dropper1"),
            ] {
                if let Some(wdf) = self.get(id) {
                    weapons.push(WeaponSlot::from_wdf(wdf, mount));
                }
            }
            if weapons.is_empty() {
                weapons.push(WeaponSlot {
                    id: "Light_Machine_Gun".to_string(),
                    display_name: "Light Machine Gun".to_string(),
                    mount: "Front".to_string(),
                    turreted: false,
                    yaw_rate: 1.0,
                    pitch_rate: 1.0,
                    turret_yaw: 0.0,
                    turret_pitch: 0.0,
                    class: WeaponClass::Slug,
                    ammo: 500,
                    max_ammo: 500,
                    bullet_velocity: 150.0,
                    max_range: 300.0,
                    fire_rate: 6.0,
                    damage: 400.0,
                    deviation: 0.04,
                    cooldown: 0.0,
                    recharge_accum: 0.0,
                    firing_sound: "wlmgun.wav".to_string(),
                });
            }
        }

        if ensure_starter_kit && specials.is_empty() {
            for id in ["gspno2_1", "gspflar1", "gspsccl1"] {
                if let Some(wdf) = self.get(id) {
                    specials.push(WeaponSlot::from_wdf(wdf, "Internal"));
                }
            }
            if specials.is_empty() {
                specials.push(WeaponSlot {
                    id: "NO2".to_string(),
                    display_name: "N02 Nitrous".to_string(),
                    mount: "Internal".to_string(),
                    turreted: false,
                    yaw_rate: 1.0,
                    pitch_rate: 1.0,
                    turret_yaw: 0.0,
                    turret_pitch: 0.0,
                    class: WeaponClass::SpecialNo2,
                    ammo: 5,
                    max_ammo: 5,
                    bullet_velocity: 0.0,
                    max_range: 0.0,
                    fire_rate: 0.5,
                    damage: 0.0,
                    deviation: 0.0,
                    cooldown: 0.0,
                    recharge_accum: 0.0,
                    firing_sound: "wflamthr.wav".to_string(),
                });
            }
        }

        (weapons, specials, contact_bonus)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveLaserBeam {
    pub owner_vehicle_id: u32,
    pub origin: Vec3,
    pub end_point: Vec3,
    pub hit_something: bool,
    pub remaining_life: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Projectile {
    pub id: u64,
    pub owner_vehicle_id: u32,
    pub class: WeaponClass,
    pub position: Vec3,
    pub velocity: Vec3,
    #[serde(default)]
    pub max_speed: f32,
    pub damage: f32,
    pub splash_radius: f32,
    pub remaining_life: f32,
    pub target_vehicle_id: Option<u32>,
    #[serde(default)]
    pub cosmetic: bool,
    #[serde(default)]
    pub from_handgun: bool,
}

impl Projectile {
    pub(crate) fn position_after(&self, dt: f32) -> Vec3 {
        if self.class == WeaponClass::Mortar {
            let t = dt.min(self.remaining_life.max(0.0));
            self.position + self.velocity * t - Vec3::Y * (0.5 * GRAVITY * t * t)
        } else {
            self.position + self.velocity * dt.min(self.remaining_life.max(0.0))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HazardKind {
    OilSlick,
    FirePatch,
    ProximityMine,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hazard {
    pub id: u64,
    pub owner_vehicle_id: u32,
    pub kind: HazardKind,
    pub position: Vec3,
    pub radius: f32,
    pub damage: f32,
    pub remaining_life: f32,
    pub arm_delay: f32,
    #[serde(default)]
    pub cosmetic: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TargetLockState {
    pub targeted_vehicle_id: Option<u32>,
    pub lock_progress: f32,
    pub locked: bool,
    #[serde(default)]
    pub shielded: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SimEvent {
    WeaponFired {
        vehicle_id: u32,
        class: WeaponClass,
        sound: String,
        position: Vec3,
        #[serde(default)]
        projectile_id: Option<u64>,
    },
    Explosion {
        position: Vec3,
        radius: f32,
    },
    VehicleHit {
        target_id: u32,
        attacker_id: u32,
        damage: f32,
        position: Vec3,
        #[serde(default = "default_hit_weapon_class")]
        weapon_class: WeaponClass,
    },
    VehicleDestroyed {
        target_id: u32,
        attacker_id: Option<u32>,
        position: Vec3,
        message: String,
    },
    VehicleCollision {
        a_id: u32,
        b_id: u32,
        impact_speed: f32,
        position: Vec3,
        #[serde(default)]
        carbide_cutters: bool,
    },
    DriverEjected {
        vehicle_id: u32,
    },
    PropBroken {
        prop_id: u32,
        position: Vec3,
        sound: String,
    },
    GateSound {
        sound: String,
        position: Vec3,
    },
    TransmissionGrind {
        vehicle_id: u32,
        position: Vec3,
    },
    WeaponEmptyClick {
        vehicle_id: u32,
    },
    ShieldDeflect {
        vehicle_id: u32,
        position: Vec3,
    },
    KarpoonHit {
        class: WeaponClass,
        position: Vec3,
    },
    PaintSplat {
        position: Vec3,
    },
    LarsImpact {
        position: Vec3,
    },
    BulletRicochet {
        position: Vec3,
    },
    PedestrianRammed {
        position: Vec3,
    },
    VehiclePushed {
        position: Vec3,
    },
    RegenCar {
        position: Vec3,
    },
    RegenPed {
        position: Vec3,
    },
    MineBounce {
        position: Vec3,
    },
    HazardDropped {
        owner_id: u32,
        kind: HazardKind,
        position: Vec3,
        radius: f32,
        damage: f32,
    },
    CountermeasureDeployed {
        vehicle_id: u32,
        is_flare: bool,
        position: Vec3,
        velocity: Vec3,
    },
    FeedMessage(String),
}

/// Retail DLL 0x10089780 / 0x101c8417: slew turret yaw/pitch at `.wdf` `Yaw_Rate`/`Pitch_Rate` (rad/s),
/// clamped to pitch [-15 deg, +45 deg] (`-0.261799..+0.785398`) and yaw [-pi, +pi].
pub fn step_turret_slew(
    slot: &mut WeaponSlot,
    shooter: &VehicleState,
    target: Option<&VehicleState>,
    dt: f32,
) {
    if !slot.turreted {
        return;
    }
    const MIN_PITCH: f32 = -0.261_799_4;
    const MAX_PITCH: f32 = std::f32::consts::FRAC_PI_4;

    let (des_yaw, des_pitch) = if let Some(tgt) = target
        && !tgt.destroyed
    {
        let to_tgt_world = (tgt.position + Vec3::Y * 0.9) - (shooter.position + Vec3::Y * 1.55);
        let local = (shooter.rotation.inverse() * to_tgt_world).normalize_or(Vec3::Z);
        let y = local.x.atan2(local.z);
        let p = local.y.clamp(-1.0, 1.0).asin().clamp(MIN_PITCH, MAX_PITCH);
        (y, p)
    } else {
        (0.0, 0.0)
    };

    let mut dy = des_yaw - slot.turret_yaw;
    while dy > std::f32::consts::PI {
        dy -= std::f32::consts::TAU;
    }
    while dy < -std::f32::consts::PI {
        dy += std::f32::consts::TAU;
    }
    let max_dy = slot.yaw_rate.max(0.1) * dt;
    slot.turret_yaw += dy.clamp(-max_dy, max_dy);
    while slot.turret_yaw > std::f32::consts::PI {
        slot.turret_yaw -= std::f32::consts::TAU;
    }
    while slot.turret_yaw < -std::f32::consts::PI {
        slot.turret_yaw += std::f32::consts::TAU;
    }

    let dp = des_pitch - slot.turret_pitch;
    let max_dp = slot.pitch_rate.max(0.1) * dt;
    slot.turret_pitch = (slot.turret_pitch + dp.clamp(-max_dp, max_dp)).clamp(MIN_PITCH, MAX_PITCH);
}

#[allow(clippy::too_many_arguments)]
pub fn fire_weapon_slot(
    slot: &mut WeaponSlot,
    shooter: &VehicleState,
    target: Option<&VehicleState>,
    locked: bool,
    world: &SimWorld,
    next_id: &mut u64,
    projectiles: &mut Vec<Projectile>,
    hazards: &mut Vec<Hazard>,
    events: &mut Vec<SimEvent>,
) -> bool {
    if shooter.destroyed {
        return false;
    }
    if slot.ammo == 0 && slot.max_ammo > 0 {
        if slot.cooldown <= 0.0 {
            slot.cooldown = 0.35;
            events.push(SimEvent::WeaponEmptyClick {
                vehicle_id: shooter.id,
            });
        }
        return false;
    }
    if slot.cooldown > 0.0 {
        return false;
    }
    // Retail DLL 0x101b18b0: L.A.R.S. Orbital Uplink refuses to fire without a valid target (no ammo spent)
    if slot.class == WeaponClass::OrbitalUplink && !target.is_some_and(|t| !t.destroyed) {
        return false;
    }

    slot.ammo = slot.ammo.saturating_sub(1);
    slot.cooldown = 1.0 / slot.fire_rate.max(0.05);

    let fwd = shooter.forward();
    let mount_low = slot.mount.to_ascii_lowercase();
    let is_rear = mount_low.starts_with("back") || mount_low.starts_with("rear");
    // Retail T-1 & W1: turreted guns fire along actual slewed yaw/pitch; Back* mounts fire rearward (-fwd)
    let aim_dir = if slot.turreted {
        let cp = slot.turret_pitch.cos();
        let local_aim = Vec3::new(
            slot.turret_yaw.sin() * cp,
            slot.turret_pitch.sin(),
            slot.turret_yaw.cos() * cp,
        );
        (shooter.rotation * local_aim).normalize_or(fwd)
    } else if is_rear {
        -fwd
    } else {
        fwd
    };

    // 0x101c1baa passes the mount unchanged. In gmortar.sbx, composing
    // GMOP11GN and GMOP1_PF (+Z = 0,.510769,.521551) gives 44.402°.
    // GMOI1_PF has the same pitch. Rotate with the car, including bank.
    let aim_dir = if slot.class == WeaponClass::Mortar {
        aim_dir * 0.714_453_46 + shooter.up() * 0.699_682_95
    } else {
        aim_dir
    };

    // Retail V1 (PARITY_AUDIT_WAVE37.md): fire from the chassis's actual `H_WEAPONS` hardpoint
    // dummy (`GNF`/`GNT`/`GNR`/`GND`) instead of hardcoded 2.8 m offsets (crucial on Semi/Bus/6x6).
    let hp_local = shooter
        .spec
        .muzzle_local_for_mount(&slot.mount, slot.turreted);
    let hp_world = shooter.position + shooter.rotation * hp_local;
    let barrel_lead = if slot.turreted { 1.1 } else { 0.85 };
    let muzzle = hp_world + aim_dir * barrel_lead;

    let mut spawned_proj_id: Option<u64> = None;

    match slot.class {
        WeaponClass::DropperOil | WeaponClass::DropperFire | WeaponClass::DropperMine => {
            let kind = match slot.class {
                WeaponClass::DropperOil => HazardKind::OilSlick,
                WeaponClass::DropperFire => HazardKind::FirePatch,
                _ => HazardKind::ProximityMine,
            };
            let raw_drop = if shooter
                .spec
                .weapon_hardpoints
                .iter()
                .any(|(n, _)| n.contains("gnd"))
            {
                let d_local = shooter.spec.muzzle_local_for_mount("Dropper1", false);
                shooter.position + shooter.rotation * d_local - fwd * 0.9
            } else {
                shooter.position - fwd * (shooter.spec.half_length + 1.4)
            };
            let gy = world
                .sample_ground_below(raw_drop, raw_drop.y + 0.35)
                .height;
            let drop_pos = Vec3::new(raw_drop.x, gy, raw_drop.z);
            // Exact DLL 0x101a88b2 / 0x101a84da (D1): oil & fire droppers lay continuous
            // 1.5 m radius trail nodes (15.0 s lifetime) from a seconds-of-charge tank;
            // proximity mines stay discrete 3.6 m trigger / 28 s mines.
            let is_trail = matches!(kind, HazardKind::OilSlick | HazardKind::FirePatch);
            let radius = if is_trail { 1.5 } else { 3.6 };
            let life = if is_trail { 15.0 } else { 28.0 };
            let damage = if kind == HazardKind::ProximityMine {
                slot.damage.max(7500.0)
            } else {
                slot.damage.max(2500.0)
            };
            // 0x101a8b2e / 0x101b9621 reject consecutive samples below
            // 1.9 m (squared distance 3.61). Reconstruct the path between
            // tank ticks so a fast car cannot leave gaps wider than a patch.
            let previous = if is_trail {
                hazards
                    .iter()
                    .filter(|h| h.kind == kind && h.owner_vehicle_id == shooter.id && !h.cosmetic)
                    .max_by_key(|h| h.id)
            } else {
                None
            };
            let mut first = drop_pos;
            let mut count = 1;
            let mut end = drop_pos;
            if let Some(last) = previous {
                let distance = last.position.distance(drop_pos);
                if distance < 1.9 && last.remaining_life >= 10.0 {
                    count = 0;
                } else if last.remaining_life >= life - 0.125 && distance <= 16.0 {
                    first = last.position;
                    count = (distance / 1.9).floor().max(1.0) as usize;
                    if distance > 3.0 * count as f32 {
                        end = first.lerp(drop_pos, count as f32 * 1.9 / distance);
                    }
                }
            }
            for sample in 1..=count {
                let mut drop_pos = first.lerp(end, sample as f32 / count as f32);
                if end != first {
                    let surface = world.sample_ground_below(drop_pos, drop_pos.y + 0.35);
                    if (surface.height - drop_pos.y).abs() > 0.35 {
                        continue;
                    }
                    drop_pos.y = surface.height;
                }
                if is_trail {
                    let trail_count = hazards
                        .iter()
                        .filter(|h| matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch))
                        .count();
                    if trail_count >= 120
                        && let Some(oldest) = hazards.iter().position(|h| {
                            matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch)
                        })
                    {
                        hazards.remove(oldest);
                    }
                }
                let id = *next_id;
                *next_id += 1;
                hazards.push(Hazard {
                    id,
                    owner_vehicle_id: shooter.id,
                    kind,
                    position: drop_pos,
                    radius,
                    damage,
                    remaining_life: life,
                    arm_delay: if is_trail { 0.35 } else { 0.75 },
                    cosmetic: false,
                });
                events.push(SimEvent::HazardDropped {
                    owner_id: shooter.id,
                    kind,
                    position: drop_pos,
                    radius,
                    damage,
                });
                if kind == HazardKind::ProximityMine {
                    // Retail DLL 0x101acac3 (A1): proximity mine ground bounce sound
                    events.push(SimEvent::MineBounce { position: drop_pos });
                }
            }
        }
        WeaponClass::DropperPaint => {
            let id = *next_id;
            *next_id += 1;
            spawned_proj_id = Some(id);
            projectiles.push(Projectile {
                id,
                owner_vehicle_id: shooter.id,
                class: slot.class,
                position: shooter.position - fwd * 2.8 + Vec3::Y * 0.85,
                velocity: -fwd * 22.0 + shooter.velocity * 0.25,
                max_speed: 22.0,
                damage: 0.0,
                splash_radius: 5.5,
                remaining_life: 1.2,
                target_vehicle_id: None,
                cosmetic: false,
                from_handgun: false,
            });
        }
        WeaponClass::Mortar => {
            let id = *next_id;
            *next_id += 1;
            spawned_proj_id = Some(id);
            // 0x101bc8d4 initializes +0x170 with the launcher's velocity.
            // 0x101b7707..0x101b775f adds the pitched quarter-speed shot.
            let vel = aim_dir * (slot.bullet_velocity * 0.25) + shooter.velocity;
            let dmg = slot.damage.max(7000.0);
            // Exact DLL 0x10083a40 (X1): shared explosion radius = 0.0025 * damage (7000 -> 17.5 m)
            let splash = (dmg * 0.0025).max(6.0);
            projectiles.push(Projectile {
                id,
                owner_vehicle_id: shooter.id,
                class: WeaponClass::Mortar,
                position: muzzle,
                velocity: vel,
                max_speed: vel.length(),
                damage: dmg,
                splash_radius: splash,
                // 0x101c822c uses the unscaled WDF velocity (1500 / 100).
                remaining_life: slot.max_range / slot.bullet_velocity.max(1.0),
                target_vehicle_id: None,
                cosmetic: false,
                from_handgun: false,
            });
        }
        WeaponClass::Laser => {
            // Retail DLL 0x101a51b2 / 0x101b2860 (V2): Cutting Laser is a persistent beam
            // up to glaser.wdf Max_Range (500 m), dealing 4800/s (480 per 0.1 s tick).
            let id = *next_id;
            *next_id += 1;
            spawned_proj_id = Some(id);
            let range = slot.max_range.clamp(50.0, 500.0);
            projectiles.push(Projectile {
                id,
                owner_vehicle_id: shooter.id,
                class: WeaponClass::Laser,
                position: muzzle,
                velocity: aim_dir * range,
                max_speed: range,
                damage: slot.damage.max(4800.0) / 10.0,
                splash_radius: 0.0,
                remaining_life: 0.14,
                target_vehicle_id: None,
                cosmetic: false,
                from_handgun: false,
            });
        }
        WeaponClass::OrbitalUplink => {
            // Exact DLL 0x101b18b0 / 0x1018a6f0: 2.0s lead, 3.5s beam impact delay, 64m banded blast
            let Some(tgt) = target.filter(|t| !t.destroyed) else {
                return false;
            };
            let strike_xz = tgt.position + tgt.velocity * 2.0;
            let gy = world.sample_ground(strike_xz + Vec3::Y * 4.0).height;
            let id = *next_id;
            *next_id += 1;
            spawned_proj_id = Some(id);
            events.push(SimEvent::FeedMessage(
                "L.A.R.S. Orbital Strike incoming!".to_string(),
            ));
            projectiles.push(Projectile {
                id,
                owner_vehicle_id: shooter.id,
                class: WeaponClass::OrbitalUplink,
                position: Vec3::new(strike_xz.x, gy + 455.0, strike_xz.z),
                velocity: Vec3::new(0.0, -130.0, 0.0),
                max_speed: 130.0,
                damage: slot.damage.max(70_000.0),
                splash_radius: 64.0,
                remaining_life: 4.2,
                target_vehicle_id: None,
                cosmetic: false,
                from_handgun: false,
            });
        }
        _ => {
            let id = *next_id;
            *next_id += 1;
            spawned_proj_id = Some(id);
            let dmg = match slot.class {
                WeaponClass::Flame => slot.damage.max(1200.0) / 10.0,
                _ => slot.damage,
            };
            // Exact DLL 0x10083a40 / 0x1019efb0 (X1 & X2):
            // Shared explosion radius = 0.0025 * damage (Fire-Rite 2600 -> 6.5m, IR 7500 -> 18.75m,
            // Radar 10000 -> 25m). Cannon (0x1019efb0) calls damage directly with NO splash!
            let splash = match slot.class {
                WeaponClass::IrMissile | WeaponClass::RadarMissile | WeaponClass::Rocket => {
                    (dmg * 0.0025).max(6.0)
                }
                WeaponClass::Cannon => 0.0,
                WeaponClass::Flame => 2.4,
                _ => 0.0,
            };
            let max_speed = match slot.class {
                WeaponClass::Flame => 12.0,
                _ => slot.bullet_velocity.max(60.0),
            };
            // Exact DLL 0x101ad080: missiles start at 1.0 m/s and accelerate at 0.5 * max_speed m/s^2
            let init_vel = match slot.class {
                WeaponClass::IrMissile | WeaponClass::RadarMissile => aim_dir,
                // 0x101c3c90..0x101c3cce overwrites +0x170, while the
                // shared Karpoon ctor adds to it (0x101b0866..0x101b08ce).
                WeaponClass::Rocket => aim_dir * max_speed,
                WeaponClass::KarpoonChip
                | WeaponClass::KarpoonHavik
                | WeaponClass::KarpoonMagma => aim_dir * max_speed + shooter.velocity,
                _ => aim_dir * max_speed + shooter.velocity * 0.35,
            };
            let life = match slot.class {
                WeaponClass::Flame => 0.85,
                // Exact DLL 0x101c8226 (W2): Max_Range / Bullet_Velocity; allow up to 8.0 s so gccannon (750 m / 100 m/s = 7.5 s) reaches full range
                WeaponClass::IrMissile | WeaponClass::RadarMissile => {
                    (slot.max_range / max_speed).clamp(4.0, 15.0)
                }
                _ => (slot.max_range / max_speed).clamp(0.35, 8.0),
            };
            let homing_target = if slot.class.requires_lock() && locked {
                target.map(|t| t.id)
            } else {
                None
            };
            projectiles.push(Projectile {
                id,
                owner_vehicle_id: shooter.id,
                class: slot.class,
                position: muzzle,
                velocity: init_vel,
                max_speed,
                damage: dmg,
                splash_radius: splash,
                remaining_life: life,
                target_vehicle_id: homing_target,
                cosmetic: false,
                from_handgun: false,
            });
        }
    }

    events.push(SimEvent::WeaponFired {
        vehicle_id: shooter.id,
        class: slot.class,
        sound: slot.firing_sound.clone(),
        position: muzzle,
        projectile_id: spawned_proj_id,
    });

    true
}

fn advance_projectile(
    proj: &mut Projectile,
    dt: f32,
    world: &SimWorld,
    vehicles: &[VehicleState],
) -> Option<(Vec3, Option<usize>)> {
    let mortar = proj.class == WeaponClass::Mortar;
    let travel_time = dt.min(proj.remaining_life.max(0.0));
    // Bound each swept probe by the existing 35 cm collision radius.
    // Evaluate the original parabola at every sample so subdivision does
    // not change launch speed, apex or fuse time.
    let swept = mortar
        || matches!(
            proj.class,
            WeaponClass::Rocket
                | WeaponClass::IrMissile
                | WeaponClass::RadarMissile
                | WeaponClass::KarpoonChip
                | WeaponClass::KarpoonHavik
                | WeaponClass::KarpoonMagma
        );
    let steps = if swept {
        let speed_bound = proj.velocity.length() + GRAVITY * travel_time;
        (speed_bound * travel_time / 0.35).ceil().clamp(1.0, 256.0) as u32
    } else {
        1
    };
    let mut prev = proj.position;
    for i in 1..=steps {
        let pos = proj.position_after(travel_time * (i as f32 / steps as f32));
        let ground = if swept {
            // A shell below a bridge can strike the underside on ascent,
            // but must never snap onto a higher deck via wheel step-up.
            if let Some(hit) = world.ceiling_hit(prev, pos) {
                return Some((pos + hit.push_out, None));
            }
            world.sample_ground_below(pos, prev.y.max(pos.y))
        } else {
            world.sample_ground(pos)
        };
        if pos.y <= ground.height {
            return Some((pos.with_y(ground.height), None));
        }
        if world
            .resolve_horizontal_collision(pos, 0.35, 0.35)
            .is_some()
        {
            return Some((pos, None));
        }
        for (vi, veh) in vehicles.iter().enumerate() {
            if veh.id == proj.owner_vehicle_id {
                continue;
            }
            let center = veh.position + Vec3::Y * 0.9;
            if center.distance_squared(pos) <= (veh.spec.collision_radius + 0.5).powi(2) {
                return Some((pos, Some(vi)));
            }
        }
        prev = pos;
    }
    proj.position = prev;
    proj.remaining_life -= travel_time;
    if mortar {
        proj.velocity.y -= GRAVITY * travel_time;
        // 0x101bd393..0x101bd3ae dispatches vtable +0xa4, which calls
        // the same explosion function as a surface hit (0x101b7a8f).
        if proj.remaining_life <= 0.0 {
            return Some((prev, None));
        }
    }
    None
}

// All three fields dispatch missile vtable +0xa4 within 8 m. Both
// IR (0x101b052f) and radar (0x101c3a3f) call the same blast routine.
pub(crate) fn guide_missile(
    shot: &mut Projectile,
    dt: f32,
    vehicles: &mut [VehicleState],
    decoys: &[crate::CountermeasureDecoy],
    events: &mut Vec<SimEvent>,
) -> bool {
    let speed = shot.velocity.length().max(1.0);
    let mut dir = shot.velocity.normalize_or(Vec3::Z);
    let target = vehicles
        .iter()
        .find(|v| Some(v.id) == shot.target_vehicle_id && !v.destroyed);
    // Flare IRMS 0x101ac4f1 and chaff RDMS 0x101a2901 both register
    // 150 m fields (0x1019224a / 0x101a215f). The -0.3 dot test uses
    // the target-to-decoy offset divided by missile-to-decoy distance.
    let decoy = decoys
        .iter()
        .filter(|d| d.is_flare == (shot.class == WeaponClass::IrMissile))
        .filter_map(|d| {
            let offset = d.position - shot.position;
            let d2 = offset.length_squared();
            if d2 > 150.0 * 150.0 {
                return None;
            }
            let dot = if let Some(t) = target {
                dir.dot(d.position - t.position) / d2.sqrt().max(0.001)
            } else {
                // With no previous target the DLL skips the square root.
                dir.dot(offset) / d2.max(0.001)
            };
            (d2 < 64.0 || dot >= -0.3).then_some((d2, d.position))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let aim = if let Some((d2, position)) = decoy {
        shot.target_vehicle_id = None;
        if d2 < 64.0 {
            return true;
        }
        Some(position)
    } else {
        // MaGMA installs an AFXM field with radius 300 at 0x101b5d8b.
        // Only a closer beacon can replace another (0x101b6592).
        let beacon = vehicles
            .iter()
            .filter(|v| {
                !v.destroyed
                    && v.id != shot.owner_vehicle_id
                    && v.threats.magma_beacon_timer > 0.0
                    && v.position.distance_squared(shot.position) <= 300.0 * 300.0
            })
            .min_by(|a, b| {
                a.position
                    .distance_squared(shot.position)
                    .total_cmp(&b.position.distance_squared(shot.position))
            })
            .map(|v| v.id);
        if let Some(id) = beacon {
            let tracking = shot.target_vehicle_id == Some(id);
            shot.target_vehicle_id = Some(id);
            // 0x101b65c2..0x101b65e2 checks the previous target first.
            if tracking && target.is_some_and(|v| v.position.distance_squared(shot.position) < 64.0)
            {
                return true;
            }
        }
        vehicles
            .iter_mut()
            .find(|v| Some(v.id) == shot.target_vehicle_id && !v.destroyed)
            .and_then(|v| {
                // 0x101ad569 drops tracking permanently. A MaGMA beacon
                // overrides both shields during its lifetime.
                let shield = match shot.class {
                    WeaponClass::IrMissile if v.spec.shields.heat_shield => Some(1),
                    WeaponClass::RadarMissile if v.spec.shields.radar_shield => Some(0),
                    _ => None,
                };
                if let Some(index) = shield
                    && v.threats.magma_beacon_timer <= 0.0
                {
                    shot.target_vehicle_id = None;
                    v.trigger_shield_flash(index);
                    events.push(SimEvent::ShieldDeflect {
                        vehicle_id: v.id,
                        position: v.position,
                    });
                    None
                } else {
                    Some(v.position + Vec3::Y * 0.9)
                }
            })
    };
    // 0x101ad901 reads the *incoming* speed before 0x101ae610
    // accelerates. Countermeasures use exactly the same turn budget.
    if let Some(position) = aim {
        let desired = (position - shot.position).normalize_or(dir);
        let angle = dir.dot(desired).clamp(-1.0, 1.0).acos();
        let turn = speed * dt / 10.0;
        if angle <= turn {
            dir = desired;
        } else {
            let cross = dir.cross(desired);
            let axis = if cross.length_squared() > 1e-10 {
                cross.normalize()
            } else if dir.y.abs() < 0.9 {
                dir.cross(Vec3::Y).normalize()
            } else {
                dir.cross(Vec3::X).normalize()
            };
            dir = glam::Quat::from_axis_angle(axis, turn) * dir;
        }
    }
    let max_speed = if shot.max_speed > 1.0 {
        shot.max_speed
    } else {
        100.0
    };
    shot.velocity = dir * (speed + 0.5 * max_speed * dt).min(max_speed);
    false
}

pub fn step_projectiles_and_hazards(
    dt: f32,
    world: &SimWorld,
    vehicles: &mut [VehicleState],
    projectiles: &mut Vec<Projectile>,
    hazards: &mut Vec<Hazard>,
    active_laser_beams: &mut Vec<ActiveLaserBeam>,
    events: &mut Vec<SimEvent>,
) {
    step_with_decoys(
        dt,
        world,
        &[],
        vehicles,
        projectiles,
        hazards,
        active_laser_beams,
        events,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn step_with_decoys(
    dt: f32,
    world: &SimWorld,
    decoys: &[crate::CountermeasureDecoy],
    vehicles: &mut [VehicleState],
    projectiles: &mut Vec<Projectile>,
    hazards: &mut Vec<Hazard>,
    active_laser_beams: &mut Vec<ActiveLaserBeam>,
    events: &mut Vec<SimEvent>,
) {
    for beam in active_laser_beams.iter_mut() {
        beam.remaining_life -= dt;
    }
    active_laser_beams.retain(|b| b.remaining_life > 0.0);

    let mut i = 0;
    while i < projectiles.len() {
        // Retail DLL 0x101a51b2 / 0x101b2860 (V2): Cutting Laser resolves as an instant
        // hitscan beam spanning muzzle -> hit point (or Max_Range) while firing.
        if projectiles[i].class == WeaponClass::Laser {
            let proj = projectiles.swap_remove(i);
            let origin = proj.position;
            let dir = proj.velocity.normalize_or(Vec3::Z);
            let max_range = proj.max_speed.clamp(50.0, 500.0);
            let mut best_t = max_range;
            let mut hit_something = false;
            let mut hit_target_idx: Option<usize> = None;

            for (vi, veh) in vehicles.iter().enumerate() {
                if veh.id == proj.owner_vehicle_id || veh.destroyed {
                    continue;
                }
                let center = veh.position + Vec3::Y * 0.9;
                let to_c = center - origin;
                let proj_t = to_c.dot(dir);
                if proj_t < 0.0 || proj_t > best_t {
                    continue;
                }
                let radius = veh.spec.collision_radius + 0.55;
                let perp_sq = to_c.length_squared() - proj_t * proj_t;
                if perp_sq <= radius * radius {
                    let hit_t = (proj_t - (radius * radius - perp_sq).max(0.0).sqrt()).max(0.0);
                    if hit_t < best_t {
                        best_t = hit_t;
                        hit_something = true;
                        hit_target_idx = Some(vi);
                    }
                }
            }

            let step_len = 2.5_f32;
            let mut t = step_len;
            while t < best_t {
                let pt = origin + dir * t;
                let ground = world.sample_ground(Vec3::new(pt.x, pt.y + 1.2, pt.z));
                let hit_env = pt.y <= ground.height
                    || world.resolve_horizontal_collision(pt, 0.35, 0.35).is_some();
                if hit_env {
                    let mut lo = (t - step_len).max(0.0);
                    let mut hi = t;
                    for _ in 0..5 {
                        let mid = 0.5 * (lo + hi);
                        let mpt = origin + dir * mid;
                        let mg = world.sample_ground(Vec3::new(mpt.x, mpt.y + 1.2, mpt.z));
                        if mpt.y <= mg.height
                            || world
                                .resolve_horizontal_collision(mpt, 0.35, 0.35)
                                .is_some()
                        {
                            hi = mid;
                        } else {
                            lo = mid;
                        }
                    }
                    best_t = hi;
                    hit_something = true;
                    hit_target_idx = None;
                    break;
                }
                t += step_len;
            }

            let end_point = origin + dir * best_t;
            if let Some(existing) = active_laser_beams
                .iter_mut()
                .find(|b| b.owner_vehicle_id == proj.owner_vehicle_id)
            {
                existing.origin = origin;
                existing.end_point = end_point;
                existing.hit_something = hit_something;
                existing.remaining_life = 0.14;
            } else {
                active_laser_beams.push(ActiveLaserBeam {
                    owner_vehicle_id: proj.owner_vehicle_id,
                    origin,
                    end_point,
                    hit_something,
                    remaining_life: 0.14,
                });
            }

            if hit_something {
                apply_projectile_hit(&proj, end_point, hit_target_idx, vehicles, events);
            }
            continue;
        }

        let impact = if projectiles[i].class.requires_lock()
            && guide_missile(&mut projectiles[i], dt, vehicles, decoys, events)
        {
            Some((projectiles[i].position, None))
        } else {
            advance_projectile(&mut projectiles[i], dt, world, vehicles)
        };
        if impact.is_some() || projectiles[i].remaining_life <= 0.0 {
            let proj = projectiles.swap_remove(i);
            if let Some((hit_pos, hit_target_idx)) = impact {
                if proj.class == WeaponClass::Slug && hit_target_idx.is_none() {
                    events.push(SimEvent::BulletRicochet { position: hit_pos });
                }
                if proj.class == WeaponClass::OrbitalUplink {
                    events.push(SimEvent::LarsImpact { position: hit_pos });
                }
                if proj.splash_radius > 0.0 {
                    events.push(SimEvent::Explosion {
                        position: hit_pos,
                        radius: proj.splash_radius,
                    });
                }
                apply_projectile_hit(&proj, hit_pos, hit_target_idx, vehicles, events);
            }
        } else {
            i += 1;
        }
    }

    let mut hi = 0;
    while hi < hazards.len() {
        hazards[hi].remaining_life -= dt;
        hazards[hi].arm_delay = (hazards[hi].arm_delay - dt).max(0.0);
        let mut consumed = false;
        let hpos = hazards[hi].position;
        let hrad = hazards[hi].radius;
        let hkind = hazards[hi].kind;
        let hdmg = hazards[hi].damage;
        let howner = hazards[hi].owner_vehicle_id;
        let hcosmetic = hazards[hi].cosmetic;

        // Retail W-4 + X1: expired proximity mines detonate with 0.0025 * damage radius (18.75 m for 7500 dmg)
        let expired_mine = hkind == HazardKind::ProximityMine && hazards[hi].remaining_life <= 0.0;
        let mine_blast_r = (hdmg * 0.0025).max(7.5);

        if hazards[hi].arm_delay <= 0.0 || expired_mine {
            if expired_mine {
                events.push(SimEvent::Explosion {
                    position: hpos,
                    radius: mine_blast_r,
                });
                consumed = true;
            } else {
                let owner_is_player = vehicles
                    .iter()
                    .find(|v| v.id == howner)
                    .is_some_and(|v| v.is_player);
                for veh in vehicles.iter_mut() {
                    if veh.destroyed {
                        continue;
                    }
                    let delta = veh.position - hpos;
                    let in_range = match hkind {
                        // 0x101a889c..0x101a88bd sums all three squares.
                        HazardKind::OilSlick | HazardKind::FirePatch => {
                            delta.length_squared() < hrad * hrad
                        }
                        HazardKind::ProximityMine => {
                            delta.with_y(0.0).length_squared()
                                <= (hrad + veh.spec.collision_radius * 0.5).powi(2)
                                && delta.y.abs() < 3.0
                        }
                    };
                    if in_range {
                        match hkind {
                            HazardKind::OilSlick => {
                                // Exact DLL 0x100616ce (O1): 4.5 s oil timer on rear wheels
                                veh.threats.oil_slick_timer = 4.5;
                            }
                            HazardKind::FirePatch => {
                                // Exact DLL 0x10061880 / 0x10079620 (F1): refreshes 7.0 s / 900 dps
                                // Type 4 burn without extra direct patch DPS (blocked by Flame Shield).
                                let self_inflicted = veh.id == howner;
                                let both_human =
                                    !self_inflicted && owner_is_player && veh.is_player;
                                ignite_vehicle(veh, self_inflicted, both_human, events);
                            }
                            HazardKind::ProximityMine => {
                                events.push(SimEvent::Explosion {
                                    position: hpos,
                                    radius: mine_blast_r,
                                });
                                consumed = true;
                                break;
                            }
                        }
                    }
                }
            }
            if consumed && hkind == HazardKind::ProximityMine && !hcosmetic {
                let mut death_blasts: Vec<(Vec3, Option<u32>)> = Vec::new();
                for v_splash in vehicles.iter_mut() {
                    if v_splash.destroyed {
                        continue;
                    }
                    let dist = (v_splash.position + Vec3::Y * 0.9).distance(hpos);
                    if dist <= mine_blast_r {
                        // Retail DLL 0x10079aa0 (X1): mine linear falloff with 0.30 floor
                        let falloff = (1.0 - (dist / mine_blast_r)).clamp(0.30, 1.0);
                        let dmg = hdmg * falloff;
                        let killed = v_splash.apply_damage(dmg, v_splash.id ^ 7);
                        apply_explosion_knockback(v_splash, hpos, dmg);
                        events.push(SimEvent::VehicleHit {
                            target_id: v_splash.id,
                            attacker_id: howner,
                            damage: dmg,
                            position: v_splash.position,
                            weapon_class: WeaponClass::DropperMine,
                        });
                        if killed {
                            death_blasts.push((v_splash.position, Some(howner)));
                            events.push(SimEvent::VehicleDestroyed {
                                target_id: v_splash.id,
                                attacker_id: Some(howner),
                                position: v_splash.position,
                                message: format!(
                                    "{} was roasted by a proximity mine!",
                                    v_splash.driver_name
                                ),
                            });
                        }
                    }
                }
                for (bpos, battacker) in death_blasts {
                    trigger_vehicle_death_blast(bpos, battacker, vehicles, events);
                }
            }
        }

        if consumed || hazards[hi].remaining_life <= 0.0 {
            hazards.swap_remove(hi);
        } else {
            hi += 1;
        }
    }
}

fn default_hit_weapon_class() -> WeaponClass {
    WeaponClass::Slug
}

/// Exact DLL 0x10079620 / 0x10078f66 (F1): Type 4 fire burns at 900/s for 7.0 s
/// (refreshes timer without stacking; mult = 0.2 self, 0.4 PvP, 1.0 vs AI).
pub fn ignite_vehicle(
    veh: &mut VehicleState,
    self_inflicted: bool,
    both_human: bool,
    events: &mut Vec<SimEvent>,
) {
    if !veh.spec.shields.fire_shield {
        let already_burning = veh.threats.fire_timer > 0.01;
        veh.threats.fire_timer = 7.0;
        let mult = if self_inflicted {
            0.2
        } else if both_human {
            0.4
        } else {
            1.0
        };
        veh.threats.fire_rate_mult = if already_burning && veh.threats.fire_rate_mult > 0.0 {
            veh.threats.fire_rate_mult.max(mult)
        } else {
            mult
        };
    } else {
        veh.trigger_shield_flash(4);
        events.push(SimEvent::ShieldDeflect {
            vehicle_id: veh.id,
            position: veh.position,
        });
    }
}

/// Retail DLL 0x10079e8d..0x10079f56 (X4): explosions push nearby vehicles along
/// `normalize(veh.pos - blast_pos + (0, 1.3, 0))` scaled by dealt damage (capped at 15000).
/// Exact retail impulse unit scaling is inferred; tuned here for crisp, controllable blast knockback.
pub fn apply_explosion_knockback(veh: &mut VehicleState, blast_pos: Vec3, dealt_damage: f32) {
    if dealt_damage <= 0.0 || veh.destroyed {
        return;
    }
    let dir = (veh.position - blast_pos + Vec3::Y * 1.3).normalize_or(Vec3::Y);
    let capped = dealt_damage.min(15_000.0);
    let dv = ((capped / veh.spec.mass_kg.max(500.0)) * 0.65).min(18.0);
    veh.velocity += dir * dv;
}

/// Exact DLL 0x1006846f..0x10068489 (X3): a destroyed vehicle explodes with radius 7.5 m and
/// 2500 damage, pushing and damaging neighbouring vehicles. Chain reactions are queued iteratively
/// and strictly bounded because each vehicle can transition `destroyed: false -> true` at most once.
pub fn trigger_vehicle_death_blast(
    origin: Vec3,
    attacker_id: Option<u32>,
    vehicles: &mut [VehicleState],
    events: &mut Vec<SimEvent>,
) {
    const DEATH_BLAST_RADIUS: f32 = 7.5;
    const DEATH_BLAST_DAMAGE: f32 = 2500.0;

    let mut queue: Vec<(Vec3, Option<u32>)> = vec![(origin, attacker_id)];
    let mut head = 0usize;
    while head < queue.len() && head < 16 {
        let (blast_pos, att) = queue[head];
        head += 1;
        events.push(SimEvent::Explosion {
            position: blast_pos,
            radius: DEATH_BLAST_RADIUS,
        });
        for veh in vehicles.iter_mut() {
            if veh.destroyed {
                continue;
            }
            let dist = (veh.position + Vec3::Y * 0.9).distance(blast_pos);
            let falloff = quadratic_splash_falloff(dist, DEATH_BLAST_RADIUS);
            if falloff > 0.0 {
                let dmg = DEATH_BLAST_DAMAGE * falloff;
                let killed = veh.apply_damage(dmg, veh.id ^ 0xDEAD);
                apply_explosion_knockback(veh, blast_pos, dmg);
                events.push(SimEvent::VehicleHit {
                    target_id: veh.id,
                    attacker_id: att.unwrap_or(0),
                    damage: dmg,
                    position: veh.position,
                    weapon_class: WeaponClass::Rocket,
                });
                if killed {
                    queue.push((veh.position, att));
                    events.push(SimEvent::VehicleDestroyed {
                        target_id: veh.id,
                        attacker_id: att,
                        position: veh.position,
                        message: format!(
                            "{} was caught in a burning wreck blast!",
                            veh.driver_name
                        ),
                    });
                }
            }
        }
    }
}

/// Exact DLL 0x1019f570 / 0x1019f590 (P2): `.45` handgun per-hit headshot ejection chance.
/// Uses retail's exact crossed maxima (`armor / max_internal` while armoured -> <= ~3%,
/// `internal / max_armor` once armour is stripped -> 10%..25%).
pub fn handgun_headshot_chance(veh: &VehicleState) -> f32 {
    if veh.armor > 0.0 {
        let ratio = veh.armor / veh.spec.max_internal.max(1.0);
        ((1.0 - ratio) * 0.035 - 0.005).clamp(0.0, 0.035)
    } else {
        let ratio = veh.internal / veh.spec.max_armor.max(1.0);
        ((1.0 - ratio) * 0.15 + 0.10).clamp(0.10, 0.25)
    }
}

pub fn apply_weapon_status_effect(
    class: WeaponClass,
    from_handgun: bool,
    veh: &mut VehicleState,
    events: &mut Vec<SimEvent>,
) {
    if from_handgun && class == WeaponClass::Slug && veh.occupied {
        let p = handgun_headshot_chance(veh);
        if p > 0.0 {
            let h = veh.id.wrapping_mul(2_654_435_761)
                ^ (veh.armor.to_bits().wrapping_mul(224_682_251))
                ^ (veh.internal.to_bits().wrapping_mul(326_648_991))
                ^ (veh.position.x.to_bits());
            let roll = (h & 0x7FFF) as f32 / 32767.0;
            if roll <= p {
                events.push(SimEvent::DriverEjected { vehicle_id: veh.id });
                events.push(SimEvent::FeedMessage(format!(
                    ".45 headshot waxed {} out of their ride!",
                    veh.driver_name
                )));
                return;
            }
        }
    }
    match class {
        WeaponClass::Flame => {
            ignite_vehicle(veh, false, false, events);
        }
        WeaponClass::KarpoonMagma => {
            // Exact DLL 0x1018b2f2 / 0x101af303 (S1): Surge Shield (bit 0x20) blocks ONLY HaVIK,
            // never MaGMA Karpoon — MaGMA always attaches its 15 s magnetic missile attractor beacon.
            veh.threats.magma_beacon_timer = veh.threats.magma_beacon_timer.max(15.0);
            events.push(SimEvent::KarpoonHit {
                class: WeaponClass::KarpoonMagma,
                position: veh.position,
            });
            events.push(SimEvent::FeedMessage(format!(
                "MaGMA missile beacon attached to {}!",
                veh.driver_name
            )));
        }
        WeaponClass::KarpoonHavik => {
            if !veh.spec.shields.surge_shield {
                veh.threats.stall_timer = 4.5;
                events.push(SimEvent::KarpoonHit {
                    class: WeaponClass::KarpoonHavik,
                    position: veh.position,
                });
            } else {
                veh.trigger_shield_flash(5);
                events.push(SimEvent::ShieldDeflect {
                    vehicle_id: veh.id,
                    position: veh.position,
                });
            }
        }
        WeaponClass::KarpoonChip => {
            if !veh.spec.shields.air_freshener && veh.occupied {
                events.push(SimEvent::KarpoonHit {
                    class: WeaponClass::KarpoonChip,
                    position: veh.position,
                });
                events.push(SimEvent::DriverEjected { vehicle_id: veh.id });
            } else if veh.spec.shields.air_freshener {
                veh.trigger_shield_flash(2);
                events.push(SimEvent::ShieldDeflect {
                    vehicle_id: veh.id,
                    position: veh.position,
                });
            }
        }
        WeaponClass::DropperPaint => {
            veh.threats.paint_blind_timer = 5.0;
            events.push(SimEvent::PaintSplat {
                position: veh.position,
            });
        }
        _ => {}
    }
}

/// Exact DLL 0x10079aa0 L.A.R.S. banded blast falloff (`e = blast_radius / 8.0`).
pub fn lars_banded_falloff(dist: f32, blast_radius: f32) -> f32 {
    if blast_radius <= 0.0 || dist < 0.0 {
        return 0.0;
    }
    let e = blast_radius / 8.0;
    if dist < e {
        1.0
    } else if dist < 2.0 * e {
        (1.0 - 0.975 * (dist - e) / e).max(0.0)
    } else if dist < 6.0 * e {
        (0.025 * (1.0 - (dist - 3.0 * e).max(0.0) / (3.0 * e))).max(0.0)
    } else {
        0.0
    }
}

/// Exact DLL 0x10079aa0 default quadratic explosion falloff: `(r^2 - d^2) / r^2`.
pub fn quadratic_splash_falloff(dist: f32, radius: f32) -> f32 {
    if radius <= 0.0 || dist >= radius {
        return 0.0;
    }
    let r2 = radius * radius;
    ((r2 - dist * dist) / r2).clamp(0.0, 1.0)
}

fn apply_projectile_hit(
    proj: &Projectile,
    hit_pos: Vec3,
    direct_idx: Option<usize>,
    vehicles: &mut [VehicleState],
    events: &mut Vec<SimEvent>,
) {
    // MP-2: cosmetic remote replays produce explosions/VFX only; shooter authority sends the damage packet
    if proj.cosmetic {
        return;
    }

    let scale_dmg = |veh: &mut VehicleState, raw: f32, events: &mut Vec<SimEvent>| -> f32 {
        // Exact DLL 0x10079cda / 0x101b3943 / 0x10185ae2: Reflect-o blocks L.A.R.S./Laser 100%; Flame Shield blocks Flame 100%
        let blocked_idx = if veh.spec.shields.reflect_shield
            && matches!(proj.class, WeaponClass::Laser | WeaponClass::OrbitalUplink)
        {
            Some(6)
        } else if veh.spec.shields.fire_shield && proj.class == WeaponClass::Flame {
            Some(4)
        } else {
            None
        };
        if let Some(sidx) = blocked_idx {
            veh.trigger_shield_flash(sidx);
            events.push(SimEvent::ShieldDeflect {
                vehicle_id: veh.id,
                position: veh.position,
            });
            0.0
        } else {
            raw
        }
    };

    let owner_is_player = vehicles
        .iter()
        .find(|v| v.id == proj.owner_vehicle_id)
        .is_some_and(|v| v.is_player);
    let mut death_blasts: Vec<(Vec3, Option<u32>)> = Vec::new();

    if proj.splash_radius > 0.0 {
        for (vi, veh) in vehicles.iter_mut().enumerate() {
            if veh.destroyed {
                continue;
            }
            let dist = (veh.position + Vec3::Y * 0.9).distance(hit_pos);
            // Exact DLL 0x10079c14..0x10079dcd (X1): centre-to-centre falloff (direct hit = 1.0)
            let falloff = if direct_idx == Some(vi) {
                1.0
            } else if proj.class == WeaponClass::OrbitalUplink {
                lars_banded_falloff(dist, proj.splash_radius)
            } else {
                quadratic_splash_falloff(dist, proj.splash_radius)
            };
            if falloff > 0.0 {
                let dmg = scale_dmg(veh, proj.damage * falloff, events);
                if proj.class == WeaponClass::Flame {
                    let self_inflicted = veh.id == proj.owner_vehicle_id;
                    let both_human = !self_inflicted && owner_is_player && veh.is_player;
                    ignite_vehicle(veh, self_inflicted, both_human, events);
                } else {
                    apply_weapon_status_effect(proj.class, proj.from_handgun, veh, events);
                }
                let killed = veh.apply_damage(dmg, proj.id as u32);
                if proj.class != WeaponClass::Flame {
                    apply_explosion_knockback(veh, hit_pos, dmg);
                }
                events.push(SimEvent::VehicleHit {
                    target_id: veh.id,
                    attacker_id: proj.owner_vehicle_id,
                    damage: dmg,
                    position: hit_pos,
                    weapon_class: proj.class,
                });
                if killed {
                    death_blasts.push((veh.position, Some(proj.owner_vehicle_id)));
                    events.push(SimEvent::VehicleDestroyed {
                        target_id: veh.id,
                        attacker_id: Some(proj.owner_vehicle_id),
                        position: veh.position,
                        message: format!("{} roasted in a burning wreck!", veh.driver_name),
                    });
                }
            }
        }
    } else if let Some(vi) = direct_idx {
        let veh = &mut vehicles[vi];
        if !veh.destroyed {
            let dmg = scale_dmg(veh, proj.damage, events);
            if proj.class == WeaponClass::Flame {
                let self_inflicted = veh.id == proj.owner_vehicle_id;
                let both_human = !self_inflicted && owner_is_player && veh.is_player;
                ignite_vehicle(veh, self_inflicted, both_human, events);
            } else {
                apply_weapon_status_effect(proj.class, proj.from_handgun, veh, events);
            }
            let killed = veh.apply_damage(dmg, proj.id as u32);
            events.push(SimEvent::VehicleHit {
                target_id: veh.id,
                attacker_id: proj.owner_vehicle_id,
                damage: dmg,
                position: hit_pos,
                weapon_class: proj.class,
            });
            if killed {
                death_blasts.push((veh.position, Some(proj.owner_vehicle_id)));
                events.push(SimEvent::VehicleDestroyed {
                    target_id: veh.id,
                    attacker_id: Some(proj.owner_vehicle_id),
                    position: veh.position,
                    message: format!("{} roasted in a burning wreck!", veh.driver_name),
                });
            }
        }
    }
    for (bpos, battacker) in death_blasts {
        trigger_vehicle_death_blast(bpos, battacker, vehicles, events);
    }
}
