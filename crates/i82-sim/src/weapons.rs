use std::collections::HashMap;

use glam::{Quat, Vec3};
use i82_formats::ascii::{VehicleDef, WeaponDef, decode_i82_text, parse_wdf};
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};

use crate::vehicle::VehicleState;

mod flight;
pub use flight::FlightState;
mod streams;
use crate::world::SimWorld;
pub use streams::FlameRibbon;
pub(crate) use streams::{Emitters, drop_mount};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    SpecialAcidX,
    SpecialRadarCloak,
    Shield,
    DropperSmoke,
    AcidThrower,
    DropperPopUpMine,
    BouncingMissile,
}

/// What an explosion shows, after the table at 0x10083a40.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlastLook {
    /// Type 0.
    #[default]
    Plain,
    /// Types 1 to 4, with the shock ring.
    Ring,
    /// The L.A.R.S. strike only does damage; its column and rings are drawn by themselves.
    Unseen,
}

impl WeaponClass {
    /// Rocket, infrared and radar hits pass type 0 (0x101c39eb, 0x101b04d6, 0x101c415b).
    pub fn blast_look(self) -> BlastLook {
        match self {
            Self::Rocket | Self::IrMissile | Self::RadarMissile => BlastLook::Plain,
            Self::OrbitalUplink => BlastLook::Unseen,
            _ => BlastLook::Ring,
        }
    }

    pub fn classify(id: &str, name: &str) -> Self {
        let low = format!("{} {}", id.to_ascii_lowercase(), name.to_ascii_lowercase());
        if low.contains("flare") {
            Self::SpecialFlare
        } else if low.contains("chaff") {
            Self::SpecialChaff
        } else if low.contains("no2") || low.contains("n02") || low.contains("nitro") {
            Self::SpecialNo2
        } else if low.contains("acid-x") || low.contains("acid_x") || low.contains("gspacid") {
            Self::SpecialAcidX
        } else if low.contains("radar-x")
            || low.contains("radar_x")
            || low.contains("cloak")
            || low.contains("gspcloa")
        {
            Self::SpecialRadarCloak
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
        } else if acid_thrower(id) {
            Self::AcidThrower
        } else if low.contains("bouncing_missile") || low.contains("bouncing ground missile") {
            Self::BouncingMissile
        } else if low.contains("popup") || low.contains("pop-up") || low.contains("gbilmin") {
            Self::DropperPopUpMine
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
        } else if low.contains("smoke_sprayer")
            || low.contains("smoke sprayer")
            || low.contains("gdsmoke")
        {
            Self::DropperSmoke
        } else if low.contains("paint") || low.contains("gdpspray") {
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
            Self::DropperSmoke => "dropper_smoke",
            Self::AcidThrower => "acid_thrower",
            Self::DropperPopUpMine => "dropper_popup_mine",
            Self::BouncingMissile => "bouncing_missile",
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
            Self::SpecialAcidX => "acid_x",
            Self::SpecialRadarCloak => "radar_cloak",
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
            "dropper_smoke" => Self::DropperSmoke,
            "acid_thrower" => Self::AcidThrower,
            "dropper_popup_mine" => Self::DropperPopUpMine,
            "bouncing_missile" => Self::BouncingMissile,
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
            "acid_x" => Self::SpecialAcidX,
            "radar_cloak" => Self::SpecialRadarCloak,
            "shield" => Self::Shield,
            _ => Self::Slug,
        }
    }

    // 0x1027a060 / 0x1027a0a8 map both VDF suffixes to the same five indices.
    fn stock_bank(self) -> Option<usize> {
        match self {
            Self::SpecialSuccler => Some(0),
            Self::SpecialChaff => Some(1),
            Self::SpecialFlare => Some(2),
            Self::SpecialExtinguisher => Some(3),
            Self::SpecialNo2 => Some(4),
            _ => None,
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
                | Self::SpecialAcidX
                | Self::SpecialRadarCloak
        )
    }

    pub fn requires_lock(self) -> bool {
        matches!(self, Self::IrMissile | Self::RadarMissile)
    }

    // Inventory +0x220. This key is independent of the weapon's firing
    // class and mount. -1 in the common constructor means no group.
    fn link_group(self) -> Option<u8> {
        Some(match self {
            Self::Slug | Self::Cannon => 0,
            Self::Rocket => 1,
            Self::IrMissile => 2,
            Self::RadarMissile => 3,
            Self::KarpoonChip | Self::KarpoonHavik | Self::KarpoonMagma => 4,
            Self::Mortar => 6,
            Self::Flame => 7,
            Self::Laser => 8,
            _ => return None,
        })
    }

    // The three attachment callbacks and the two sprayers never dispatch
    // ordinary contact damage, even if a definition lists a damage value.
    pub(crate) fn contact_damage(self, amount: f32) -> f32 {
        match self {
            Self::KarpoonChip
            | Self::KarpoonHavik
            | Self::KarpoonMagma
            | Self::DropperPaint
            | Self::DropperSmoke => 0.,
            _ => amount,
        }
    }

    fn blocked_by(self, veh: &VehicleState) -> Option<usize> {
        let shields = &veh.spec.shields;
        match self {
            Self::Flame if shields.fire_shield => Some(4),
            Self::AcidThrower if shields.acid_shield => Some(3),
            Self::Laser | Self::OrbitalUplink if shields.reflect_shield => Some(6),
            Self::KarpoonChip if shields.air_freshener => Some(2),
            Self::KarpoonHavik if shields.surge_shield => Some(5),
            _ => None,
        }
    }
}

// No retail registration exists. Only explicit Lost Features IDs may
// opt in, never a display name or an unrelated item containing "acid".
fn acid_thrower(id: &str) -> bool {
    [
        "Acid_Thrower",
        "Turreted_Acid_Thrower",
        "gacthro",
        "gacthrot",
    ]
    .iter()
    .any(|name| id.trim().eq_ignore_ascii_case(name))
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
    /// The end of the barrel, from the mount, before the turret turns.
    #[serde(default)]
    pub barrel: Option<[f32; 3]>,
    /// The joint a turret turns about, from the mount.
    #[serde(default)]
    pub pivot: [f32; 3],
    /// Shots so far, for the kick of the gun.
    #[serde(skip)]
    pub shots: u32,
}

/// The slot of this class whose mount is closest to a shot's origin.
pub(crate) fn gun_near(
    car: &VehicleState,
    slots: &[WeaponSlot],
    class: WeaponClass,
    origin: Vec3,
) -> Option<usize> {
    let away = |slot: &WeaponSlot| {
        let at = (car.spec).muzzle_local_for_mount(&slot.mount, slot.turreted);
        origin.distance_squared(car.position + car.rotation * at)
    };
    (slots.iter().enumerate())
        .filter(|(_, slot)| slot.class == class)
        .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))
        .map(|(i, _)| i)
}

// 0x101cad50 compares +0x220 only for mount codes 0, 1 and 2.
// The selected weapon always counts, including rear and ungrouped slots.
pub fn linked_weapon_mask(slots: &[WeaponSlot], selected: usize, linked: bool) -> u8 {
    let Some(slot) = slots.get(selected).filter(|_| selected < 6) else {
        return 0;
    };
    let mut mask = 1 << selected;
    if linked && let Some(group) = slot.front_group() {
        for (i, other) in slots.iter().take(6).enumerate() {
            if other.front_group() == Some(group) {
                mask |= 1 << i;
            }
        }
    }
    mask
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct WeaponSelection {
    pub(crate) selected: usize,
    pub(crate) linked: bool,
    empty_time: f32,
}

impl Default for WeaponSelection {
    fn default() -> Self {
        Self {
            selected: 0,
            linked: true,
            empty_time: 0.,
        }
    }
}

impl WeaponSelection {
    // 0x101cb4c0 skips every member of the current group. Only manual
    // cycling may fall back to the first unloaded alternative.
    fn cycle(&mut self, slots: &[WeaponSlot], manual: bool) {
        let mask = linked_weapon_mask(slots, self.selected, self.linked);
        let mut first = None;
        for offset in 1..slots.len() {
            let i = (self.selected + offset) % slots.len();
            if mask & (1 << i) != 0 {
                continue;
            }
            if slots[i].loaded() {
                self.selected = i;
                return;
            }
            first.get_or_insert(i);
        }
        if manual && let Some(i) = first {
            self.selected = i;
        }
    }

    pub(crate) fn update(&mut self, slots: &[WeaponSlot], manual: bool, toggle: bool, dt: f32) {
        let slots = &slots[..slots.len().min(6)];
        self.selected %= slots.len().max(1);
        if manual {
            self.cycle(slots, true);
        }
        self.linked ^= toggle;
        let mask = linked_weapon_mask(slots, self.selected, self.linked);
        if mask == 0
            || slots
                .iter()
                .enumerate()
                .any(|(i, w)| mask & (1 << i) != 0 && w.loaded())
        {
            self.empty_time = 0.;
        } else {
            self.empty_time += dt;
            if self.empty_time > 0.8 {
                self.cycle(slots, false);
                self.empty_time = 0.;
            }
        }
    }
}

// Keep the public HUD/loadout vector compact. Physical indices are stable
// across holes, key selection, and transfers between drivers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SpecialBanks {
    last_use: [f32; 5],
    pub(crate) selected: usize,
    empty_time: f32,
}

impl Default for SpecialBanks {
    fn default() -> Self {
        Self {
            last_use: [-1.; 5],
            selected: 0,
            empty_time: 0.,
        }
    }
}

impl SpecialBanks {
    // Compare against a deadline so even the last representable instant
    // before 1.5 s stays locked when the construction stamp is -1.
    fn ready_at(&self, bank: usize) -> f64 {
        f64::from(self.last_use[bank]) + f64::from(WeaponSlot::SPECIAL_LOCKOUT)
    }

    pub(crate) fn update(&self, slots: &mut [WeaponSlot], now: f64, dt: f32) {
        for slot in slots {
            slot.cooldown = if let Some(bank) = slot.class.stock_bank() {
                (self.ready_at(bank) - now).max(0.) as f32
            } else {
                // Lost Features items keep their original countdown and immediate first use.
                (slot.cooldown - dt).max(0.)
            };
        }
    }

    /// Stamps the banks by what another machine says is left of each lockout.
    pub(crate) fn adopt(&mut self, slots: &[WeaponSlot], now: f64) {
        for slot in slots {
            if let Some(bank) = slot.class.stock_bank() {
                let used = now + f64::from(slot.cooldown - WeaponSlot::SPECIAL_LOCKOUT);
                self.last_use[bank] = used as f32;
            }
        }
    }

    // 0x101cb7d0 remembers the first depleted alternative, but only
    // manual selection may use it when every other bank is depleted.
    fn cycle(&mut self, slots: &[WeaponSlot], manual: bool) {
        let mut empty = None;
        for offset in 1..slots.len() {
            let i = (self.selected + offset) % slots.len();
            if slots[i].ammo > 0 {
                self.selected = i;
                return;
            }
            if manual && empty.is_none() {
                empty = Some(i);
            }
        }
        if let Some(i) = empty {
            self.selected = i;
        }
    }

    pub(crate) fn select(
        &mut self,
        slots: &[WeaponSlot],
        selected: usize,
        manual: bool,
        dt: f32,
    ) -> usize {
        self.selected = selected % slots.len().max(1);
        if manual {
            self.cycle(slots, true);
        }
        // 0x101cb3d2..0x101cb456 advances only the USER inventory.
        if slots.get(self.selected).is_some_and(|s| s.ammo == 0) {
            self.empty_time += dt;
            if self.empty_time > 0.8 {
                self.cycle(slots, false);
                self.empty_time = 0.;
            }
        } else {
            self.empty_time = 0.;
        }
        self.selected
    }

    /// `None` while locked out, else whether there was a charge left to use.
    pub(crate) fn try_use(&mut self, slot: &mut WeaponSlot, now: f64) -> Option<bool> {
        if let Some(bank) = slot.class.stock_bank() {
            // 0x101c4ff6 compares in double precision, then +0x4c
            // receives the rounded float BEFORE even a failed debit.
            if now < self.ready_at(bank) {
                return None;
            }
            self.last_use[bank] = now as f32;
        } else if !slot.class.is_special() || slot.cooldown > 0. {
            return None;
        }
        slot.cooldown = WeaponSlot::SPECIAL_LOCKOUT;
        let Some(charge) = slot.ammo.checked_sub(1) else {
            return Some(false);
        };
        slot.ammo = charge;
        Some(true)
    }
}

impl WeaponSlot {
    /// 0x101c0c20 hands the flag to every straight shot, turrets included.
    /// Homing missiles and the mortar pass 0; 0x101a49a2 skips the laser turret.
    pub(crate) fn aim_assisted(&self) -> bool {
        match self.class {
            WeaponClass::Slug
            | WeaponClass::Cannon
            | WeaponClass::Rocket
            | WeaponClass::KarpoonChip
            | WeaponClass::KarpoonHavik
            | WeaponClass::KarpoonMagma => true,
            WeaponClass::Laser => !self.turreted,
            _ => false,
        }
    }

    /// 0x101c4fed..0x101c5010 checks elapsed time per special, ignoring Fire_Rate.
    pub(crate) const SPECIAL_LOCKOUT: f32 = 2.5;

    fn front_group(&self) -> Option<u8> {
        let mount = crate::mount_group(&self.mount).trim_end_matches(|c: char| c.is_ascii_digit());
        if ["Front", "Top", "Top_Turret"]
            .iter()
            .any(|m| mount.eq_ignore_ascii_case(m))
        {
            self.class.link_group()
        } else {
            None
        }
    }

    /// 0x1004dba9: a bunker has twelve times the shots, except for lasers.
    pub(crate) fn stock_bunker(&mut self) {
        if self.class != WeaponClass::Laser {
            self.max_ammo *= 12;
            self.ammo *= 12;
        }
    }

    fn loaded(&self) -> bool {
        self.max_ammo > 0
            && (self.ammo > 0
                // These tanks answer with their exact charge (0x101b3db0).
                || (matches!(
                    self.class,
                    WeaponClass::Flame | WeaponClass::DropperOil | WeaponClass::DropperFire
                ) && self.recharge_accum > 0.))
    }

    /// Lit share of the weapon's icon: one minus the reload each class reports at vtable +0xa4.
    pub fn icon_charge(&self) -> f32 {
        if self.ammo == 0 && self.max_ammo > 0 && !(self.continuous() && self.recharge_accum > 0.) {
            return 0.;
        }
        let interval = self.fire_rate.recip();
        if self.class == WeaponClass::OrbitalUplink || (self.discrete_reload() && interval > 0.5) {
            (1. - self.cooldown / interval).clamp(0., 1.)
        } else {
            1.
        }
    }

    /// Tanks drain and specials lock out without showing it (0x101ab460, 0x10156ad2).
    fn discrete_reload(&self) -> bool {
        !self.continuous() && !self.class.is_special()
    }

    fn rear_mount(&self) -> bool {
        let mount = self.mount.to_ascii_lowercase();
        mount.starts_with("back") || mount.starts_with("rear")
    }

    pub(crate) fn bore(&self, shooter: &VehicleState) -> Vec3 {
        let fwd = shooter.forward();
        // Retail T-1 & W1: turreted guns fire along actual slewed yaw/pitch; Back* mounts fire rearward (-fwd)
        if self.turreted {
            let cp = self.turret_pitch.cos();
            let local_aim = Vec3::new(
                self.turret_yaw.sin() * cp,
                self.turret_pitch.sin(),
                self.turret_yaw.cos() * cp,
            );
            (shooter.rotation * local_aim).normalize_or(fwd)
        } else if self.rear_mount() {
            -fwd
        } else {
            fwd
        }
    }

    pub(crate) fn muzzle(&self, shooter: &VehicleState, aim_dir: Vec3, world: &SimWorld) -> Vec3 {
        // Retail V1 (PARITY_AUDIT_WAVE37.md): fire from the chassis's actual `H_WEAPONS` hardpoint
        // dummy (`GNF`/`GNT`/`GNR`/`GND`) instead of hardcoded 2.8 m offsets (crucial on Semi/Bus/6x6).
        let hp_local = if self.turreted && shooter.spec.is_hidden() {
            shooter
                .spec
                .clear_muzzle(&self.mount, true, shooter.rotation.inverse() * aim_dir)
        } else {
            shooter
                .spec
                .muzzle_local_for_mount(&self.mount, self.turreted)
        };
        let hp_world = shooter.position + shooter.rotation * hp_local;
        if let Some(barrel) = self.barrel
            && !shooter.spec.is_hidden()
            && !world.bunker_colliders.contains_key(&shooter.id)
        {
            let turned = if self.turreted {
                Quat::from_rotation_y(self.turret_yaw) * Quat::from_rotation_x(-self.turret_pitch)
            } else if self.rear_mount() {
                Quat::from_rotation_y(std::f32::consts::PI)
            } else {
                Quat::IDENTITY
            };
            let pivot = Vec3::from_array(self.pivot);
            let end = pivot + turned * (Vec3::from_array(barrel) - pivot);
            return hp_world + shooter.rotation * end;
        }
        let barrel_lead = if self.turreted { 1.1 } else { 0.85 };
        let muzzle = hp_world + aim_dir * barrel_lead;
        world
            .bunker_colliders
            .get(&shooter.id)
            .map_or(muzzle, |body| body.clear_bunker_muzzle(muzzle, aim_dir))
    }

    pub(crate) fn mortar_velocity(&self, shooter: &VehicleState, axis: Vec3) -> Vec3 {
        axis * (self.bullet_velocity * 0.25) + shooter.velocity
    }

    pub(crate) fn mortar_bore(&self, shooter: &VehicleState) -> Vec3 {
        // 0x101c1baa passes the mount unchanged. In gmortar.sbx, composing
        // GMOP11GN and GMOP1_PF (+Z = 0,.510769,.521551) gives 44.402°.
        // GMOI1_PF has the same pitch. Rotate with the car, including bank.
        self.bore(shooter) * 0.714_453_46 + shooter.up() * 0.699_682_95
    }

    pub fn from_wdf(wdf: &WeaponDef, mount: &str) -> Self {
        let class = WeaponClass::classify(&wdf.id, &wdf.name);
        // 0x101c830b requires mount code 2 before looking up the GN
        // controller node. The WDF rate is our proxy for that node.
        let turreted =
            crate::mount_group(mount).eq_ignore_ascii_case("Top_Turret") && wdf.yaw_rate.is_some();
        let max_ammo = match class {
            WeaponClass::Laser
            | WeaponClass::Flame
            | WeaponClass::DropperOil
            | WeaponClass::DropperPaint
            | WeaponClass::DropperFire => (wdf.max_ammo.max(0) as u32).saturating_mul(40),
            _ => wdf.max_ammo.max(0) as u32,
        };
        let fire_rate = if class == WeaponClass::DropperPaint {
            20.
        } else if wdf.fire_rate > 0.0 {
            // 0x101c7b50..0x101c7b92 keeps the raw rate and reciprocal.
            wdf.fire_rate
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
            // 0x101bf80e, 0x101bf9b2 and their turreted copies.
            WeaponClass::IrMissile | WeaponClass::RadarMissile => "wmisfire.wav",
            WeaponClass::Flame => "wflamthr.wav",
            WeaponClass::AcidThrower => "wacidthr.wav",
            WeaponClass::Laser => "wcutlase.wav",
            WeaponClass::OrbitalUplink => "wlarfira.wav",
            WeaponClass::Mortar => "wmortarx.wav",
            // 0x101b3c11, 0x101b3c4c.
            WeaponClass::DropperOil | WeaponClass::DropperFire => "wpaispla.wav",
            WeaponClass::DropperSmoke => "wsmodrop.wav",
            WeaponClass::DropperMine | WeaponClass::DropperPopUpMine => "wminedrp.wav",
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
            yaw_rate: wdf.yaw_rate.unwrap_or(1.0).max(0.),
            pitch_rate: wdf.pitch_rate.unwrap_or(1.0).max(0.),
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class,
            ammo: max_ammo,
            max_ammo,
            bullet_velocity: wdf.bullet_velocity,
            max_range: wdf.max_range,
            fire_rate,
            damage: match class {
                WeaponClass::DropperSmoke | WeaponClass::DropperPaint => 0.,
                _ => wdf.damages.max(0.),
            },
            deviation: if wdf.fire_deviation > 0.0 {
                wdf.fire_deviation
            } else {
                0.03
            },
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound,
            barrel: wdf.firing_points[if turreted {
                2
            } else if crate::mount_group(mount)
                .to_ascii_lowercase()
                .starts_with("top")
            {
                1
            } else {
                0
            }],
            pivot: wdf.turret_pivot,
            shots: 0,
        }
    }

    fn continuous(&self) -> bool {
        matches!(
            self.class,
            WeaponClass::Laser
                | WeaponClass::Flame
                | WeaponClass::DropperOil
                | WeaponClass::DropperPaint
                | WeaponClass::DropperFire
        )
    }

    // 0x1020edd0 sets both x87 rounding bits for truncation. Retain
    // the fractional tank charge alongside the integer gauge.
    fn adjust_charge(&mut self, delta: f32) -> bool {
        let charge =
            (self.ammo as f32 + self.recharge_accum + delta).clamp(0., self.max_ammo as f32);
        self.ammo = charge as u32;
        self.recharge_accum = charge - self.ammo as f32;
        charge > 0.
    }

    pub(crate) fn step_cooldown(&mut self, dt: f32) {
        if self.continuous() {
            self.cooldown = 0.;
            return;
        }
        // 0x101c88a6..0x101c8919 freezes an empty discrete weapon's
        // timer and tests the stored float against zero, without epsilon.
        if self.ammo == 0 && !self.class.is_special() && self.class != WeaponClass::OrbitalUplink {
            return;
        }
        self.cooldown = (self.cooldown - dt).max(0.0);
        if self.class == WeaponClass::OrbitalUplink {
            // 0x101b228a..0x101b22f3. The counter is a recharge
            // gauge. The timer, not the displayed gauge, gates the shot.
            self.ammo = (self.max_ammo as f32 * (1. - self.cooldown * self.fire_rate))
                .clamp(0., self.max_ammo as f32) as u32;
        }
    }

    pub(crate) fn finish_trigger(&mut self, dt: f32) {
        // 0x101a4816..0x101a48c4 uses raw Fire_Rate, not its reciprocal.
        // Sample after input so the very first released frame recharges.
        if self.class == WeaponClass::Laser && self.cooldown == 0. {
            self.adjust_charge(dt * self.fire_rate * 40.);
        }
    }

    pub(crate) fn shielded(&self, target: &VehicleState) -> bool {
        // 0x100b69e0 reads the shield bits even with MaGMA attached.
        match self.class {
            WeaponClass::IrMissile => target.spec.shields.heat_shield,
            WeaponClass::RadarMissile => target.spec.shields.radar_shield,
            _ => false,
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

    // 0x100b61a0 and 0x100b6140 validate the tracked actor independently
    // of the selected weapon. The range test ignores height.
    pub(crate) fn valid_target(shooter: &VehicleState, target: &VehicleState) -> bool {
        shooter.id != target.id
            && target.seeker_powered()
            && Self::in_tracking_range(shooter.position, target.position)
    }

    pub(crate) fn in_tracking_range(origin: Vec3, position: Vec3) -> bool {
        let offset = position - origin;
        offset.x * offset.x + offset.z * offset.z < 300.0 * 300.0
    }

    pub(crate) fn can_lock(&self, shooter: &VehicleState, target: &VehicleState) -> bool {
        Self::valid_target(shooter, target) && self.seeker_aligned(shooter, target)
    }

    pub(crate) fn seeker_aligned(&self, shooter: &VehicleState, target: &VehicleState) -> bool {
        let Some((class, rear)) = self.seeker() else {
            return false;
        };
        // 0x100b64e8 -> 0x101cc320 tests the selected slot's ammo.
        if self.ammo == 0 || !shooter.seeker_powered() || target.threats.radar_cloak_timer > 0.0 {
            return false;
        }
        let offset = target.position - shooter.position;
        let f = offset.dot(shooter.forward()) * if rear { -1.0 } else { 1.0 };
        let u = offset.dot(shooter.up());
        let r = offset.dot(shooter.right());
        let d = offset.length();
        match class {
            WeaponClass::IrMissile => {
                // 0x1022f69c is 0.7071, distinct from 1/sqrt(2).
                f >= f32::from_bits(0x3f35_0481) * d && u.abs() < f && 7.5 * r * r < f * f
            }
            WeaponClass::RadarMissile => {
                f >= 0.832 * d && 3.0 * u * u < f * f && 3.0 * r * r < f * f
            }
            _ => false,
        }
    }

    pub fn recharge_fraction(&self) -> f32 {
        if self.continuous() {
            return self.ammo_fraction();
        }
        let interval = if self.class.is_special() {
            Self::SPECIAL_LOCKOUT
        } else {
            1.0 / self.fire_rate
        };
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

/// 0x101c82b7 looks the node `_PF` up in the weapon's model; 0x101c0dd3 fires from it.
/// Its turret turns about the node `GN` and leaves the stand alone (0x100894e7).
fn firing_points(
    wdf: &WeaponDef,
    vfs: &dyn VfsProvider,
) -> ([Option<[f32; 3]>; 3], Option<[f32; 3]>) {
    let Some(geometry) = wdf.geometry_files.first() else {
        return ([None; 3], None);
    };
    let name = geometry.trim().to_ascii_lowercase();
    let stem = name.trim_end_matches(".six").trim_end_matches(".sbx");
    let Some(model) = vfs
        .read_bytes(&format!("{stem}.sbx"))
        .ok()
        .and_then(|bytes| i82_formats::sbx::SbxModel::parse(&bytes).ok())
    else {
        return ([None; 3], None);
    };
    let parents = model.scene_graph_parents();
    let below = |mut node: usize, roots: &[&str]| {
        for _ in 0..model.nodes.len() {
            if roots
                .iter()
                .any(|r| model.nodes[node].name.eq_ignore_ascii_case(r))
            {
                return true;
            }
            let Some(up) = parents.get(node).copied().flatten() else {
                break;
            };
            node = up;
        }
        false
    };
    const TURRET: &[&str] = &["H_TURRET", "H_TURRETED"];
    let place = |end: &str, roots: &[&str]| {
        let node = (0..model.nodes.len()).find(|&i| {
            let name = model.nodes[i].name.to_ascii_uppercase();
            name.ends_with(end) && below(i, roots)
        })?;
        Some(model.world_transform(node).w_axis.truncate().to_array())
    };
    (
        [&["H_INTERNAL"][..], &["H_TOP"], TURRET].map(|roots| place("_PF", roots)),
        place("GN", TURRET),
    )
}

impl WeaponCatalog {
    pub fn load_from_vfs(vfs: &dyn VfsProvider) -> Self {
        let mut by_id = HashMap::new();
        for file in vfs.list_by_ext("wdf") {
            if let Ok(bytes) = vfs.read_bytes(&file)
                && let Ok(mut wdf) = parse_wdf(&decode_i82_text(&bytes))
            {
                let (points, pivot) = firing_points(&wdf, vfs);
                wdf.firing_points = points;
                wdf.turret_pivot = pivot.unwrap_or_default();
                by_id.insert(wdf.id.to_ascii_lowercase(), wdf.clone());
                by_id.insert(file.trim_end_matches(".wdf").to_ascii_lowercase(), wdf);
            }
        }
        Self { by_id }
    }

    pub fn get(&self, id: &str) -> Option<&WeaponDef> {
        self.by_id.get(&id.trim().to_ascii_lowercase())
    }

    // Prefer the peer's loadout. Before it arrives, fixed and turreted
    // versions share the same range and nominal velocity in i82.zfs.
    pub(crate) fn replay_profile(
        &self,
        class: WeaponClass,
        slots: &[WeaponSlot],
    ) -> Option<(f32, f32)> {
        if let Some(s) = slots.iter().find(|s| s.class == class) {
            return Some((s.max_range, s.bullet_velocity));
        }
        let key = match class {
            WeaponClass::Cannon => "gccannon",
            WeaponClass::Rocket => "grlfirit",
            WeaponClass::IrMissile => "grlirmis",
            WeaponClass::RadarMissile => "grradmis",
            WeaponClass::KarpoonChip => "gchipkpo",
            WeaponClass::KarpoonHavik => "ghakarpo",
            WeaponClass::KarpoonMagma => "gmakarpo",
            WeaponClass::Mortar => "gmortar",
            WeaponClass::AcidThrower => {
                let s = Self::lost_feature_slot("Acid_Thrower", "Front")?;
                return Some((s.max_range, s.bullet_velocity));
            }
            WeaponClass::BouncingMissile => {
                let s = Self::lost_feature_slot("Bouncing_Missile", "Front")?;
                return Some((s.max_range, s.bullet_velocity));
            }
            _ => return None,
        };
        self.get(key).map(|w| (w.max_range, w.bullet_velocity))
    }

    /// Construct a Lost Features cut weapon/special slot when a custom VDF equips one of the
    /// unearthed `ui565.zfs` cut items (`gacthro`/`gacthrot`/`gbilmin`/`gdsmoke`/`gspacid`/`gspcloa`)
    /// that have no shipped `.wdf` file in `i82.zfs`.
    pub fn lost_feature_slot(name: &str, mount: &str) -> Option<WeaponSlot> {
        let low = name.trim().to_ascii_lowercase();
        let turreted = low.contains("turret") || low.contains("gacthrot");
        if low.contains("acid-x") || low.contains("acid_x") || low.contains("gspacid") {
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: "Acid-X Neutralizer".to_string(),
                mount: mount.to_string(),
                turreted: false,
                yaw_rate: 1.0,
                pitch_rate: 1.0,
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::SpecialAcidX,
                ammo: 5,
                max_ammo: 5,
                bullet_velocity: 0.0,
                max_range: 0.0,
                fire_rate: 0.5,
                damage: 0.0,
                deviation: 0.0,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "mortar.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else if low.contains("radar-x")
            || low.contains("radar_x")
            || low.contains("cloak")
            || low.contains("gspcloa")
        {
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: "Radar-X Stealth Cloak".to_string(),
                mount: mount.to_string(),
                turreted: false,
                yaw_rate: 1.0,
                pitch_rate: 1.0,
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::SpecialRadarCloak,
                ammo: 3,
                max_ammo: 3,
                bullet_velocity: 0.0,
                max_range: 0.0,
                fire_rate: 0.5,
                damage: 0.0,
                deviation: 0.0,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "mortar.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else if acid_thrower(name) {
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: if turreted {
                    "Turreted Acid Thrower".to_string()
                } else {
                    "Acid Thrower".to_string()
                },
                mount: mount.to_string(),
                turreted,
                yaw_rate: if turreted { 1.6 } else { 1.0 },
                pitch_rate: if turreted { 1.2 } else { 1.0 },
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::AcidThrower,
                ammo: 18,
                max_ammo: 18,
                bullet_velocity: 38.0,
                max_range: 36.0,
                fire_rate: 3.0,
                damage: 1450.0,
                deviation: 0.04,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "wacidthr.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else if low.contains("bouncing_missile") {
            // Retail ships the projectile (ctor 0x101ac910) but no weapon
            // definition. Speed, range, rate, ammo and damage are ours.
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: "Bouncing Ground Missile".to_string(),
                mount: mount.to_string(),
                turreted: false,
                yaw_rate: 1.0,
                pitch_rate: 1.0,
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::BouncingMissile,
                ammo: 12,
                max_ammo: 12,
                bullet_velocity: 60.0,
                max_range: 240.0,
                fire_rate: 0.8,
                damage: 5000.0,
                deviation: 0.0,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "wrockfire.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else if low.contains("popup") || low.contains("pop-up") || low.contains("gbilmin") {
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: "Pop-Up Bouncing Mine".to_string(),
                mount: mount.to_string(),
                turreted: false,
                yaw_rate: 1.0,
                pitch_rate: 1.0,
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::DropperPopUpMine,
                ammo: 12,
                max_ammo: 12,
                bullet_velocity: 0.0,
                max_range: 0.0,
                fire_rate: 0.7,
                damage: 9000.0,
                deviation: 0.0,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "wminedrp.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else if low.contains("smoke_sprayer")
            || low.contains("smoke sprayer")
            || low.contains("gdsmoke")
        {
            Some(WeaponSlot {
                id: name.to_string(),
                display_name: "Smoke Sprayer".to_string(),
                mount: mount.to_string(),
                turreted: false,
                yaw_rate: 1.0,
                pitch_rate: 1.0,
                turret_yaw: 0.0,
                turret_pitch: 0.0,
                class: WeaponClass::DropperSmoke,
                ammo: 14,
                max_ammo: 14,
                bullet_velocity: 0.0,
                max_range: 0.0,
                fire_rate: 1.5,
                damage: 0.0,
                deviation: 0.0,
                cooldown: 0.0,
                recharge_accum: 0.0,
                firing_sound: "wsmodrop.wav".to_string(),
                barrel: None,
                pivot: [0.0; 3],
                shots: 0,
            })
        } else {
            None
        }
    }

    pub fn build_loadout(
        &self,
        vdf: &VehicleDef,
        ensure_starter_kit: bool,
    ) -> (Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
        self.build_session_loadout(vdf, ensure_starter_kit, false)
    }

    pub(crate) fn build_session_loadout(
        &self,
        vdf: &VehicleDef,
        ensure_starter_kit: bool,
        arena: bool,
    ) -> (Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
        let mut weapons: Vec<WeaponSlot> = Vec::new();
        let mut specials = Vec::new();
        let mut contact_bonus = 0.0_f32;
        let mut side_counts = [0; 2];
        let mut mounts = [0; 2];

        for item in &vdf.weapons {
            // 0x1005c05d: a car has no mount of this name, so the gun in t01manta.vdf stays off.
            if item.mount.eq_ignore_ascii_case("Turret")
                && vdf.object_kind != i82_formats::ascii::VehicleObjectKind::Bunker
            {
                continue;
            }
            let slot = self
                .get(&item.name)
                .map(|wdf| WeaponSlot::from_wdf(wdf, &item.mount))
                .or_else(|| Self::lost_feature_slot(&item.name, &item.mount));
            if let Some(mut slot) = slot {
                // 0x1004d9fd/0x1004da71 allocate GNI then GNT on each
                // side in VDF order, before insertion into fire groups.
                if vdf.object_kind == i82_formats::ascii::VehicleObjectKind::Bunker
                    && let Some(side) = ["Left", "Right"]
                        .iter()
                        .position(|name| item.mount.eq_ignore_ascii_case(name))
                {
                    side_counts[side] += 1;
                    match side_counts[side] {
                        1 => {}
                        2 => slot.mount.push_str("#2"),
                        _ => continue,
                    }
                }
                match slot.class {
                    // The bumper modifies the ram split. Only cutters
                    // dispatch WDF damage independently (0x101a13c6).
                    WeaponClass::ContactBumper => {}
                    WeaponClass::ContactCutters => contact_bonus += slot.damage,
                    c if c.is_special() => specials.push(slot),
                    WeaponClass::Shield => {}
                    // 0x101cbd00 inserts after the LAST matching group,
                    // including rear members even though they cannot link.
                    _ if weapons.len() < 6 => {
                        // 0x1005c027: a car's second Front or Top is numbered as its file has them,
                        // before the guns are sorted into groups. Every gun fires from the place it
                        // is drawn at.
                        let place = match slot.mount.to_ascii_lowercase().as_str() {
                            "front" => Some(0),
                            "top" | "top_turret" => Some(1),
                            _ => None,
                        };
                        if let Some(place) = place {
                            mounts[place] += 1;
                            if mounts[place] > 1 {
                                slot.mount.push_str(&format!("#{}", mounts[place]));
                            }
                        }
                        let after = slot.class.link_group().and_then(|group| {
                            weapons
                                .iter()
                                .rposition(|w| w.class.link_group() == Some(group))
                        });
                        weapons.insert(after.map_or(weapons.len(), |i| i + 1), slot);
                    }
                    _ => {}
                }
            }
        }

        for item in &vdf.specials {
            let slot = self
                .get(&item.name)
                .map(|wdf| WeaponSlot::from_wdf(wdf, &item.mount))
                .or_else(|| Self::lost_feature_slot(&item.name, &item.mount));
            if let Some(slot) = slot {
                // Retail W3: 29 campaign/egg VDFs list `Armor` under Specials; never push Shield/Armor as a selectable special slot
                if slot.class.is_special() {
                    specials.push(slot);
                }
            }
        }

        // Only a bare stock car gets the kit. A car with its own guns keeps what it was given.
        let ensure_starter_kit =
            ensure_starter_kit && vdf.weapons.is_empty() && specials.is_empty();
        if ensure_starter_kit {
            for (id, mount) in [
                ("Light_Machine_Gun", "Front"),
                ("Rocket_Launcher", "Top"),
                ("IR_Missile_Launcher", "Top#2"),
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
                    barrel: None,
                    pivot: [0.0; 3],
                    shots: 0,
                });
            }
        }

        if ensure_starter_kit {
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
                    barrel: None,
                    pivot: [0.0; 3],
                    shots: 0,
                });
            }
        }

        // The garage counts tiles before duplicate banks are merged. Cut
        // specials have no retail tile and keep their independent slots.
        if arena {
            let mut fitted = 0;
            specials.retain(|slot| {
                if slot.class.stock_bank().is_none() {
                    return true;
                }
                fitted += 1;
                fitted <= 2
            });
        }
        // 0x1005d308..0x1005d3a1 counts each NAME, then fills one
        // tank per bank using the fixed WDF table at 0x1027a0f0.
        let mut copies = [0u32; 5];
        specials.retain_mut(|slot| {
            let Some(bank) = slot.class.stock_bank() else {
                return true;
            };
            copies[bank] += 1;
            if copies[bank] != 1 {
                return false;
            }
            let file = ["gspsccl1", "gspchaf1", "gspflar1", "gspfire2", "gspno2_2"][bank];
            if let Some(wdf) = self.get(file) {
                *slot = WeaponSlot::from_wdf(wdf, &slot.mount);
            }
            slot.max_ammo > 0
        });
        specials.sort_by_key(|slot| slot.class.stock_bank().unwrap_or(5));
        for slot in &mut specials {
            if let Some(bank) = slot.class.stock_bank() {
                slot.max_ammo = slot.max_ammo.saturating_mul(copies[bank]);
                slot.ammo = slot.max_ammo;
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
    #[serde(default)]
    pub flight: FlightState,
}

impl Projectile {
    // Both POF paths call 0x1019f230, replacing inherited velocity
    // with the transformed (0, 0, 100) and setting lifetime and damage.
    pub(crate) fn handgun(id: u64, owner_vehicle_id: u32, position: Vec3, dir: Vec3) -> Self {
        Self {
            id,
            owner_vehicle_id,
            class: WeaponClass::Slug,
            position,
            velocity: dir * 100.,
            max_speed: 100.,
            damage: 10.,
            splash_radius: 0.,
            remaining_life: 1.5,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: true,
            flight: Default::default(),
        }
    }

    // 0x101acbc0: reflect and keep half the speed. Below 1 m/s the shot
    // and its gravity stop until the fuse. Returns whether it is audible:
    // bounces within ~11 degrees of vertical are silent (0x10233990).
    fn bounce(&mut self, normal: Vec3) -> bool {
        let speed = self.velocity.length();
        if speed < 1. {
            self.velocity = Vec3::ZERO;
            return false;
        }
        let dir = self.velocity / speed;
        let dir = (dir - normal * (2. * dir.dot(normal))).normalize_or(normal);
        self.velocity = dir * (speed * 0.5);
        dir.y.abs() < 0.98
    }

    /// The cloud drifts to a stop and grows (0x10191a40); nothing stops it. Returns its radius.
    /// `max_speed` holds its whole life, and it starts with a little push upwards.
    fn drift_paint(&mut self, dt: f32) -> f32 {
        let life = self.max_speed;
        if self.remaining_life >= life {
            self.velocity.y += 4. / life;
        }
        let slowing = self.velocity / self.remaining_life.max(dt);
        self.position += self.velocity * dt - slowing * (0.5 * dt * dt);
        self.velocity -= slowing * dt;
        self.remaining_life -= dt;
        let k = (1. - self.remaining_life / life).min(1.);
        0.5 + 7.5 * (k - 0.5 * k * k)
    }

    pub(crate) fn position_after(&self, dt: f32) -> Vec3 {
        if self.class == WeaponClass::Mortar {
            // 0x101bd393 checks strict expiry *before* moving. Each live
            // pass uses incoming velocity, then updates velocity once.
            if dt > self.remaining_life {
                return self.position;
            }
            self.position + self.velocity * dt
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

pub(crate) const POP_UP_RADIUS: f32 = 4.2;
/// Nobody's: whoever drives over a map mine did it to themselves.
pub const LAND_MINE_OWNER: u32 = u32::MAX;
pub(crate) const POP_UP_LIFE: f32 = 14.;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hazard {
    pub id: u64,
    pub owner_vehicle_id: u32,
    /// After retail reference resolution the sensor can exclude a PEDO
    /// instead of the chassis. Live drops and older records exclude the chassis.
    #[serde(default)]
    pub mine_sensor_is_driver: bool,
    /// First center of the strip. Appending a row does not move the
    /// strip to the head of the retail fire list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fire_strip: Option<u64>,
    /// Damage ACTR retained independently of the sensor.
    #[serde(default)]
    pub source_driver: Option<String>,
    pub kind: HazardKind,
    pub position: Vec3,
    pub radius: f32,
    pub damage: f32,
    pub remaining_life: f32,
    pub arm_delay: f32,
    #[serde(default)]
    pub cosmetic: bool,
}

// 0x101a8526 -> 0x101aafd0 inserts at the head. 0x101a7396..0x101a73c0
// returns just the first contacting strip. Keep legacy ties in input order.
pub(crate) fn fire_contact(hazards: &[Hazard], position: Vec3) -> Option<&Hazard> {
    hazards
        .iter()
        .filter(|h| {
            h.kind == HazardKind::FirePatch
                && h.arm_delay <= 0.
                && position.distance_squared(h.position) < h.radius * h.radius
        })
        .min_by_key(|h| std::cmp::Reverse(h.fire_strip))
}

impl Hazard {
    /// Apply once after importing a retail mine and its actor list. The
    /// importer has already mapped the layer index to owner_vehicle_id
    /// and any distinct damage actor to source_driver. Ordinary snapshots
    /// retain the resolved sensor flag without repeating this lookup.
    pub fn restore_retail_mine_references(&mut self, vehicles: &[VehicleState]) {
        if self.kind != HazardKind::ProximityMine {
            return;
        }
        // 0x101b728f / 0x101b732c both resolve via slot +0xf0 at
        // 0x10082834, after the nested driver load at 0x100bfde8.
        let driver = vehicles
            .iter()
            .find(|v| v.id == self.owner_vehicle_id && v.occupied)
            .and_then(|v| {
                if v.is_player {
                    Some("USER")
                } else {
                    v.mission_driver.as_deref()
                }
            });
        self.mine_sensor_is_driver = driver.is_some();
        if self.source_driver.is_none() {
            self.source_driver = driver.map(str::to_owned);
        }
    }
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
        #[serde(default)]
        look: BlastLook,
    },
    VehicleHit {
        target_id: u32,
        attacker_id: u32,
        damage: f32,
        position: Vec3,
        #[serde(default = "default_hit_weapon_class")]
        weapon_class: WeaponClass,
        /// Online the victim rolls the headshot, so the shooter must say so.
        #[serde(default)]
        from_handgun: bool,
        /// A peer's id names both the person and their car. This hit struck the person.
        #[serde(default)]
        person: bool,
    },
    VehicleDestroyed {
        target_id: u32,
        attacker_id: Option<u32>,
        position: Vec3,
        message: String,
        /// The player died on foot. There is no wreck to blow up.
        #[serde(default)]
        on_foot: bool,
    },
    /// The fuse ran out. Only the host counts it, so the holder reports no kill.
    PotatoDetonated {
        vehicle_id: u32,
    },
    /// A .45 headshot. The car survives, so it leaves no wreck.
    DriverKilled {
        vehicle_id: u32,
        attacker_id: u32,
    },
    VehicleCollision {
        a_id: u32,
        b_id: u32,
        impact_speed: f32,
        position: Vec3,
        #[serde(default)]
        carbide_cutters: bool,
        #[serde(default)]
        structo_bumper: bool,
        /// Before armour, bumpers and the split between the cars. Sets the loudness.
        #[serde(default)]
        damage: f32,
    },
    /// A car struck something that is not a car, or came down hard.
    Impact {
        sound: String,
        position: Vec3,
        damage: f32,
    },
    /// The worst flashing damage lamp on the player's dashboard came on.
    DamageAlarm,
    /// Somebody's seeker lamp on the player's dashboard came on. It sounds otherwise behind the
    /// matching shield.
    SeekerAlarm {
        shielded: bool,
    },
    /// A target key was pressed.
    TargetKey {
        found: bool,
    },
    /// Somebody else got into a car or out of it.
    CarDoor {
        position: Vec3,
        boarding: bool,
    },
    DriverEjected {
        vehicle_id: u32,
    },
    /// A driver of this machine is promised the spawn marker `marker`.
    SpawnClaimed {
        vehicle_id: u32,
        marker: u32,
    },
    /// The player on foot asks for another player's car.
    CarWanted {
        car_id: u32,
    },
    PropBroken {
        prop_id: u32,
        position: Vec3,
        sound: String,
        /// Playing volume; a car's gentle push is quieter.
        loudness: f32,
        /// Knocked over by a car, which is not heard as far.
        rammed: bool,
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
    /// The beam has reached its full width, 1.5 s before it does damage.
    LarsBeam {
        position: Vec3,
    },
    LarsImpact {
        position: Vec3,
    },
    BulletRicochet {
        position: Vec3,
        /// Only the handgun's own ricochet handle overrides Miles distances.
        #[serde(default)]
        from_handgun: bool,
    },
    /// A heavy round glanced off and struck a spark.
    HeavySpark {
        position: Vec3,
        velocity: Vec3,
    },
    /// A round struck the bare ground.
    BulletDust {
        position: Vec3,
    },
    /// A round struck the player on foot.
    PedestrianShot {
        position: Vec3,
        damage: f32,
    },
    PedestrianRammed {
        position: Vec3,
        #[serde(default)]
        damage: f32,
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
        life: f32,
    },
    /// Our burning or crashed wreck hurt another player's car. `attacker_id` lit the wreck.
    WreckBlastHit {
        target_id: u32,
        attacker_id: u32,
        damage: f32,
    },
    CountermeasureDeployed {
        vehicle_id: u32,
        is_flare: bool,
        position: Vec3,
        velocity: Vec3,
    },
    MissionObjective {
        index: usize,
        text: String,
        completed: bool,
    },
    /// `killCB`: stop the current line.
    MissionVoStop,
    MissionVo {
        clip: String,
    },
    MissionResult {
        succeeded: bool,
        quip: Option<String>,
    },
    FeedMessage(String),
    BrakeDamageCue {
        vehicle_id: u32,
        volume_pct: u8,
    },
    SuspensionClunk {
        vehicle_id: u32,
    },
    /// Optional Open82 HUD hints, kept separate from localized game text.
    HelperMessage(String),
}

/// Retail DLL 0x10089780 / 0x101c8417: slew turret yaw/pitch at `.wdf` `Yaw_Rate`/`Pitch_Rate` (rad/s),
/// clamped to pitch [-15 deg, +45 deg] (`-0.261799..+0.785398`) and yaw [-pi, +pi].
pub fn step_turret_slew(
    slot: &mut WeaponSlot,
    shooter: &VehicleState,
    target: Option<&VehicleState>,
    dt: f32,
) {
    if !slot.turreted || !dt.is_finite() || dt <= 0. {
        return;
    }
    // 0x101c8421 / 0x101c8426 pass these exact single-precision limits.
    const MIN_PITCH: f32 = f32::from_bits(0xbe86_0a90);
    const MAX_PITCH: f32 = f32::from_bits(0x3f49_0fd9);

    // 0x100898c9..0x100899ab transforms the target's +0x5c center
    // into the current turret frame. Use the hull center and mount dummy
    // as proxies for the retail bounding sphere and turret pivot.
    let (local, tolerance) = if let Some(tgt) = target {
        // 0x100898b8 exits on an invalid reference. The next update
        // receives a null pointer and takes the return branch.
        if !tgt.is_active() {
            return;
        }
        let center = tgt.hull_center();
        let pivot = shooter.spec.mount_local(&slot.mount, true) + Vec3::from_array(slot.pivot);
        let direction = shooter.rotation.inverse() * (center - shooter.position) - pivot;
        let local = (glam::Quat::from_rotation_x(slot.turret_pitch)
            * glam::Quat::from_rotation_y(-slot.turret_yaw)
            * direction)
            .normalize_or_zero();
        (local, 1e-5)
    } else {
        // 0x100893a4, 0x10089eb5..0x10089fd8. Project the neutral
        // bore onto the current turret axes. Both axes depend on yaw.
        let (sy, cy) = f64::from(slot.turret_yaw).sin_cos();
        let (sp, cp) = f64::from(slot.turret_pitch).sin_cos();
        (
            Vec3::new(-sy as f32, -(cy * sp) as f32, (cy * cp) as f32),
            1e-4,
        )
    };
    // Tracking and return use different alignment thresholds. Pitch
    // advances by the local vertical component, not the elevation angle.
    if 1. - f64::from(local.z) <= tolerance {
        return;
    }
    let dy = f64::from(local.x).atan2(f64::from(local.z)) as f32;
    let dp = local.y;

    let max_dy = slot.yaw_rate.max(0.) * dt;
    slot.turret_yaw += dy.clamp(-max_dy, max_dy);
    while slot.turret_yaw > std::f32::consts::PI {
        slot.turret_yaw -= std::f32::consts::TAU;
    }
    while slot.turret_yaw < -std::f32::consts::PI {
        slot.turret_yaw += std::f32::consts::TAU;
    }

    let max_dp = slot.pitch_rate.max(0.) * dt;
    slot.turret_pitch = (slot.turret_pitch + dp.clamp(-max_dp, max_dp)).clamp(MIN_PITCH, MAX_PITCH);
}

/// Turns another machine's turret to the angles it sent, no faster than the gun can.
pub(crate) fn turn_turret_to(slot: &mut WeaponSlot, [yaw, pitch]: [f32; 2], dt: f32) {
    let wrap = |a: f32| (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU);
    let way = wrap(yaw - slot.turret_yaw) - std::f32::consts::PI;
    let (fast_yaw, fast_pitch) = (slot.yaw_rate.max(0.) * dt, slot.pitch_rate.max(0.) * dt);
    slot.turret_yaw = wrap(slot.turret_yaw + way.clamp(-fast_yaw, fast_yaw)) - std::f32::consts::PI;
    slot.turret_pitch += (pitch - slot.turret_pitch).clamp(-fast_pitch, fast_pitch);
}

/// Stage a single trigger sample with no preceding stream history.
/// Live sessions retain Emitters across samples for jet reach and strip rows.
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
    Emitters::default().fire(
        slot,
        shooter,
        target,
        locked,
        world,
        next_id,
        projectiles,
        hazards,
        events,
    )
}

impl Emitters {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fire(
        &mut self,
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
        if shooter.promised {
            return false;
        }
        let orbital_point = target
            .filter(|t| t.is_active())
            .map(|t| t.position + t.velocity * 2.);
        self.fire_aimed(
            slot,
            shooter,
            target,
            locked,
            world,
            next_id,
            projectiles,
            hazards,
            events,
            orbital_point,
        )
    }

    fn assisted_axis(
        &self,
        slot: &WeaponSlot,
        shooter: &VehicleState,
        target: Option<&VehicleState>,
        muzzle: Vec3,
        bore: Vec3,
    ) -> Vec3 {
        if !slot.aim_assisted() {
            return bore;
        }
        // The standalone weapon API supplies only one candidate.
        let fallback = target
            .filter(|v| self.aim_points.is_empty() && v.is_active())
            .map(AimPoint::car);
        assisted_aim(
            muzzle,
            bore,
            shooter.up(),
            shooter.id,
            self.aim_points
                .iter()
                .copied()
                .chain(fallback)
                .map(|p| (p.id, p.at)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn fire_aimed(
        &mut self,
        slot: &mut WeaponSlot,
        shooter: &VehicleState,
        target: Option<&VehicleState>,
        locked: bool,
        world: &SimWorld,
        next_id: &mut u64,
        projectiles: &mut Vec<Projectile>,
        hazards: &mut Vec<Hazard>,
        events: &mut Vec<SimEvent>,
        orbital_point: Option<Vec3>,
    ) -> bool {
        if !shooter.is_active() {
            return false;
        }
        // 0x101c88d0 checks an empty trigger before cooldown. Its cue
        // does not write a fresh firing interval or debit another round.
        if !slot.continuous() && slot.class != WeaponClass::OrbitalUplink && slot.ammo == 0 {
            if shooter.is_player {
                events.push(SimEvent::WeaponEmptyClick {
                    vehicle_id: shooter.id,
                });
            }
            return false;
        }
        if slot.cooldown > 0. {
            // 0x101b1c63..0x101b1d0d calls the local empty-cue handler
            // only after the first half second of an uplink recharge.
            if slot.class == WeaponClass::OrbitalUplink
                && shooter.is_player
                && slot.cooldown < 1. / slot.fire_rate - 0.5
            {
                events.push(SimEvent::WeaponEmptyClick {
                    vehicle_id: shooter.id,
                });
            }
            return false;
        }
        let mut paint_count = 0;
        if slot.class == WeaponClass::DropperPaint {
            // 0x101bb827 tests the charge before draining. Even the last
            // fraction of a unit can start a new stream.
            if slot.ammo == 0 && slot.recharge_accum <= 0. {
                if shooter.is_player && shooter.seeker_powered() {
                    events.push(SimEvent::WeaponEmptyClick {
                        vehicle_id: shooter.id,
                    });
                }
                return false;
            }
            slot.cooldown = self.dt;
            slot.adjust_charge(-40. * self.dt.min(1.));
            paint_count = self.paint_emissions(shooter.id, &slot.mount);
            if paint_count == 0 {
                return false;
            }
        } else if slot.continuous() {
            // 0x101ab934..0x101ab989 requests the local empty cue before
            // draining. The final half-unit is silent even though it cannot fire.
            if matches!(
                slot.class,
                WeaponClass::Flame | WeaponClass::DropperOil | WeaponClass::DropperFire
            ) && slot.ammo == 0
                && slot.recharge_accum <= 0.
                && shooter.is_player
                && shooter.seeker_powered()
            {
                events.push(SimEvent::WeaponEmptyClick {
                    vehicle_id: shooter.id,
                });
            }
            // All four test for strictly positive charge AFTER the drain.
            // A held empty laser stays empty and does not enter click cooldown.
            slot.cooldown = self.dt;
            if !slot.adjust_charge(-40. * self.dt) {
                return false;
            }
        } else if slot.class == WeaponClass::OrbitalUplink {
            if orbital_point.is_none() {
                return false;
            }
            slot.ammo = 0;
            slot.cooldown = 1. / slot.fire_rate;
        } else {
            slot.ammo -= 1;
            slot.shots = slot.shots.wrapping_add(1);
            slot.cooldown = 1.0 / slot.fire_rate;
        }

        let fwd = shooter.forward();
        let aim_dir = if slot.class == WeaponClass::Mortar {
            slot.mortar_bore(shooter)
        } else {
            slot.bore(shooter)
        };

        let muzzle = slot.muzzle(shooter, aim_dir, world);

        let mut spawned_proj_id: Option<u64> = None;
        let mut sound_position = muzzle;

        match slot.class {
            WeaponClass::DropperOil
            | WeaponClass::DropperFire
            | WeaponClass::DropperMine
            | WeaponClass::DropperPopUpMine => {
                let kind = match slot.class {
                    WeaponClass::DropperOil => HazardKind::OilSlick,
                    WeaponClass::DropperFire => HazardKind::FirePatch,
                    _ => HazardKind::ProximityMine,
                };
                let is_pop = slot.class == WeaponClass::DropperPopUpMine;
                let damage = slot.damage;
                let (positions, life, radius, first, fire_strip) =
                    if kind == HazardKind::ProximityMine {
                        // 0x101b67c0..0x101b6814. The transform is projected
                        // straight down once. No rear kick, flight or bounce.
                        let p = drop_mount(shooter, slot);
                        (
                            vec![p.with_y(world.sample_ground(p).height)],
                            if is_pop { POP_UP_LIFE } else { 10. },
                            if is_pop { POP_UP_RADIUS } else { 3. },
                            None,
                            None,
                        )
                    } else {
                        let rows = self.lay(slot, shooter, world, hazards, *next_id);
                        let strip = (kind == HazardKind::FirePatch).then_some(rows.first_id);
                        (rows.centers, rows.life, 1.5, rows.previous, strip)
                    };
                // 0x101a84ea retains the driver on the strip, including
                // across driver changes. Rollover copies it at 0x101a893d.
                let source_driver = if let Some(h) = first {
                    h.source_driver.clone()
                } else if !shooter.occupied || kind == HazardKind::OilSlick {
                    None
                } else if shooter.is_player {
                    Some("USER".to_owned())
                } else {
                    shooter.mission_driver.clone()
                };
                for drop_pos in positions {
                    let id = *next_id;
                    *next_id += 1;
                    hazards.push(Hazard {
                        fire_strip,
                        mine_sensor_is_driver: false,
                        source_driver: source_driver.clone(),
                        id,
                        owner_vehicle_id: shooter.id,
                        kind,
                        position: drop_pos,
                        radius,
                        damage,
                        remaining_life: life,
                        arm_delay: 0.,
                        cosmetic: false,
                    });
                    events.push(SimEvent::HazardDropped {
                        owner_id: shooter.id,
                        kind,
                        position: drop_pos,
                        radius,
                        damage,
                        life,
                    });
                }
            }
            // Class 14 jumps straight to the particle manager at
            // 0x101c1dc8..0x101c1df9. No shot, hazard or status effect.
            WeaponClass::DropperSmoke => {
                sound_position = drop_mount(shooter, slot);
            }
            WeaponClass::DropperPaint => {
                sound_position = drop_mount(shooter, slot);
                for _ in 0..paint_count {
                    let id = *next_id;
                    *next_id += 1;
                    spawned_proj_id = Some(id);
                    let life = paint_life(id, sound_position);
                    projectiles.push(Projectile {
                        id,
                        owner_vehicle_id: shooter.id,
                        class: slot.class,
                        position: sound_position,
                        // 0x101bb874..0x101bb8d6 adds the full carrier
                        // velocity to the sprayer axis scaled by eight.
                        velocity: shooter.velocity - fwd * 8.,
                        max_speed: life,
                        damage: 0.0,
                        splash_radius: 0.,
                        remaining_life: life,
                        target_vehicle_id: None,
                        cosmetic: false,
                        from_handgun: false,
                        flight: Default::default(),
                    });
                }
            }
            WeaponClass::Mortar => {
                let id = *next_id;
                *next_id += 1;
                spawned_proj_id = Some(id);
                // 0x101bc8d4 initializes +0x170 with the launcher's velocity.
                // 0x101b7707..0x101b775f adds the pitched quarter-speed shot.
                let vel = slot.mortar_velocity(shooter, aim_dir);
                let dmg = slot.damage;
                // Exact DLL 0x10083a40 (X1): shared explosion radius = 0.0025 * damage (7000 -> 17.5 m)
                let splash = dmg * 0.0025;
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
                    remaining_life: FlightState::lifetime(slot.max_range, slot.bullet_velocity),
                    target_vehicle_id: None,
                    cosmetic: false,
                    from_handgun: false,
                    flight: Default::default(),
                });
            }
            WeaponClass::Laser | WeaponClass::Flame => {
                let id = *next_id;
                *next_id += 1;
                spawned_proj_id = Some(id);
                let ray = if slot.class == WeaponClass::Laser {
                    self.assisted_axis(slot, shooter, target, muzzle, aim_dir) * 100.
                } else {
                    self.jet(slot, shooter, id, muzzle, aim_dir)
                };
                projectiles.push(Projectile {
                    id,
                    owner_vehicle_id: shooter.id,
                    class: slot.class,
                    position: muzzle,
                    velocity: ray,
                    max_speed: ray.length(),
                    damage: slot.damage,
                    splash_radius: 0.,
                    remaining_life: self.dt,
                    target_vehicle_id: None,
                    cosmetic: false,
                    from_handgun: false,
                    flight: Default::default(),
                });
            }
            WeaponClass::OrbitalUplink => {
                // The point is frozen at launch, including the 2 s target lead.
                let strike_xz = orbital_point.expect("validated before spending ammo");
                // 0x101b1f43 passes 1e16 for the support probe's Y.
                // This includes the highest driveable deck at the point.
                let floor = world
                    .sample_ground(strike_xz.with_y(1e16))
                    .height
                    .max(world.water_level);
                // 0x101b1fbb..0x101b2038 traces UP from half a metre
                // above the clamped floor, selecting the first overhead face.
                let low = strike_xz.with_y(floor + 0.5);
                let high = strike_xz.with_y(floor + 1000.);
                let gy = world
                    .solid_ray_fraction(low, high)
                    .map_or(floor, |t| low.lerp(high, t).y);
                sound_position = strike_xz.with_y(gy);
                let id = *next_id;
                *next_id += 1;
                spawned_proj_id = Some(id);
                projectiles.push(Projectile {
                    id,
                    owner_vehicle_id: shooter.id,
                    class: WeaponClass::OrbitalUplink,
                    position: Vec3::new(strike_xz.x, gy + LARS_DELAY * 130., strike_xz.z),
                    velocity: Vec3::new(0.0, -130.0, 0.0),
                    max_speed: 130.0,
                    damage: slot.damage,
                    splash_radius: 64.0,
                    remaining_life: LARS_DELAY,
                    target_vehicle_id: None,
                    cosmetic: false,
                    from_handgun: false,
                    flight: Default::default(),
                });
            }
            _ => {
                let id = *next_id;
                *next_id += 1;
                spawned_proj_id = Some(id);
                let aim_dir = self.assisted_axis(slot, shooter, target, muzzle, aim_dir);
                let dmg = slot.class.contact_damage(slot.damage);
                // Exact DLL 0x10083a40 / 0x1019efb0 (X1 & X2):
                // Shared explosion radius = 0.0025 * damage (Fire-Rite 2600 -> 6.5m, IR 7500 -> 18.75m,
                // Radar 10000 -> 25m). Cannon (0x1019efb0) calls damage directly with NO splash!
                let splash = match slot.class {
                    WeaponClass::IrMissile
                    | WeaponClass::RadarMissile
                    | WeaponClass::Rocket
                    | WeaponClass::BouncingMissile => dmg * 0.0025,
                    _ => 0.0,
                };
                let max_speed = slot.bullet_velocity;
                let init_vel = match slot.class {
                    WeaponClass::IrMissile | WeaponClass::RadarMissile => aim_dir,
                    WeaponClass::Rocket => aim_dir * max_speed,
                    WeaponClass::Slug | WeaponClass::Cannon => {
                        // 0x101a0363 / 0x1019fa83 / 0x1019eca2: signed
                        // remainder in the transform's translation row.
                        let dx = crate::vehicle::retail_draw(&mut self.gun_rng) as i16 % 2;
                        shooter.velocity + (aim_dir * max_speed + Vec3::X * f32::from(dx))
                    }
                    _ => aim_dir * max_speed + shooter.velocity,
                };
                let life = FlightState::lifetime(slot.max_range, max_speed);
                let homing_target = target.filter(|t| {
                    // 0x100b6a30 passes the acquisition flags to +98/+9c.
                    // The AI validator can admit a stopped target, but launch
                    // still needs ignition unless a MaGMA field overrides it.
                    locked
                        && slot.class.requires_lock()
                        && t.is_active()
                        && (t.threats.magma_beacon_timer > 0.
                            || (t.engine_running && !slot.shielded(t)))
                });
                let gun_at = homing_target
                    .filter(|t| {
                        t.spec.locomotion == crate::vehicle::ChassisLocomotion::TurretBunker
                    })
                    .map(|t| t.position);
                let homing_target = homing_target.map(|t| t.id);
                // The launch transform uses local +X. VehicleState::right is -X.
                let local_x = if slot.turreted {
                    let (sin, cos) = slot.turret_yaw.sin_cos();
                    Vec3::new(cos, 0., -sin)
                } else if slot.rear_mount() {
                    -Vec3::X
                } else {
                    Vec3::X
                };
                let mut flight = if slot.class == WeaponClass::AcidThrower {
                    FlightState::acid(aim_dir * max_speed)
                } else if slot.id.eq_ignore_ascii_case("Heavy_Machine_Gun")
                    || slot.id.eq_ignore_ascii_case("Turreted_Heavy_Machine_Gun")
                {
                    FlightState::heavy_slug()
                } else {
                    FlightState::launch(
                        slot.class,
                        muzzle,
                        aim_dir,
                        shooter.rotation * local_x,
                        init_vel,
                        world,
                    )
                };
                flight.gun_at = gun_at;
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
                    flight,
                });
            }
        }

        events.push(SimEvent::WeaponFired {
            vehicle_id: shooter.id,
            class: slot.class,
            sound: slot.firing_sound.clone(),
            position: sound_position,
            projectile_id: spawned_proj_id,
        });

        true
    }
}

// 0x1018abea..0x1018ad58 stores elapsed as f32 and resets to
// zero at each transition. At 80 Hz these stages last 81, 81 and
// 120 ticks. The port uses a descending visual as the warning clock.
const fn warning_ticks(duration: f32) -> u32 {
    let mut elapsed = 0.;
    let mut ticks = 0;
    while elapsed < duration {
        elapsed += crate::FIXED_DT;
        ticks += 1;
    }
    ticks
}

pub(crate) const LARS_DELAY: f32 =
    (2 * warning_ticks(1.) + warning_ticks(1.5)) as f32 * crate::FIXED_DT;

pub(crate) const PROJECTILE_RADIUS: f32 = 0.35;

#[derive(Clone, Copy, Debug)]
pub(crate) struct AimPoint {
    pub id: u32,
    /// 0x101bcc35 (shots), 0x101a4b6d (laser): the origin, not the middle of the body.
    pub at: Vec3,
}

impl AimPoint {
    pub fn car(car: &VehicleState) -> Self {
        Self {
            id: car.id,
            at: car.position,
        }
    }

    pub fn person(id: u32, at: Vec3) -> Self {
        Self { id, at }
    }
}

// 0x101bc90e (shots) and 0x101a4a0d (laser) run the same search. Candidates
// are scored in the firing frame before any obstruction test or range clip.
pub(crate) fn assisted_aim(
    origin: Vec3,
    bore: Vec3,
    up: Vec3,
    owner: u32,
    candidates: impl Iterator<Item = (u32, Vec3)>,
) -> Vec3 {
    let right = up.cross(bore).normalize_or_zero();
    let up = bore.cross(right);
    let mut best = 1.;
    let mut axis = bore;
    for (id, center) in candidates {
        let offset = center - origin;
        let d2 = offset.length_squared();
        let forward = bore.dot(offset);
        if id == owner
            || !(0.001..=22_500.).contains(&d2)
            || forward < 0.
            || forward * forward < 0.5 * d2
        {
            continue;
        }
        let x = right.dot(offset);
        let y = up.dot(offset);
        // 0x101a4d3b..0x101a4dad accepts equal scores, so later
        // candidates win ties. 0x101a4f4c lifts VHCL and PEDO in world Y.
        let score = (57.7 * x * x + 3. * y * y) / (forward * forward);
        if score <= best {
            best = score;
            axis = offset * (1. - score) + bore * (score * d2.sqrt()) + Vec3::Y * 0.6;
        }
    }
    axis.normalize_or(bore)
}

// The mode-2 weapons share a finite, first-contact segment.
// Test in each car's local frame so a parallel near miss is not a hit.
pub(crate) fn weapon_ray(
    world: &SimWorld,
    vehicles: &[VehicleState],
    owner: u32,
    from: Vec3,
    to: Vec3,
) -> Option<(Vec3, Option<usize>)> {
    trace_weapon(world, vehicles, owner, from, to).map(|h| (h.point, h.vehicle))
}

pub(crate) fn stall_ray_normal(
    world: &SimWorld,
    vehicles: &[VehicleState],
    owner: u32,
    from: Vec3,
    to: Vec3,
) -> Option<Vec3> {
    let hit = trace_weapon(world, vehicles, owner, from, to)?;
    Some(hit.contact_normal(world, vehicles))
}

struct RayHit {
    point: Vec3,
    normal: Option<Vec3>,
    vehicle: Option<usize>,
    prop: Option<u32>,
}

impl RayHit {
    fn contact_normal(&self, world: &SimWorld, vehicles: &[VehicleState]) -> Vec3 {
        if let Some(i) = self.vehicle {
            let car = &vehicles[i];
            let local = car.rotation.inverse() * (self.point - car.hull_center());
            let half = (car.spec.bbox_max - car.spec.bbox_min) * 0.5;
            return car.rotation * crate::world::box_normal(local, half);
        }
        self.normal
            .unwrap_or_else(|| world.sample_ground(self.point).normal)
    }
}

/// 0x101ae810: a guided missile bursts once it comes inside the sphere around its target, unless
/// it meets a wall or the sphere of another car before.
fn meets_target(
    world: &SimWorld,
    vehicles: &[VehicleState],
    owner: u32,
    target: u32,
    (from, to): (Vec3, Vec3),
) -> Option<usize> {
    let delta = to - from;
    let first = vehicles
        .iter()
        .enumerate()
        .filter(|(_, v)| v.id != owner && v.is_active())
        .filter_map(|(i, v)| {
            let middle = v.position + v.rotation * v.spec.bbox_center;
            let reach = v.spec.view_radius.powi(2);
            // 0x100eb6b7: a start inside the sphere counts at once, before any wall further on.
            let t = if from.distance_squared(middle) <= reach {
                0.
            } else {
                let along = (middle - from).dot(delta) / delta.length_squared().max(1e-12);
                along.clamp(0., 1.)
            };
            let near = (from + delta * t).distance_squared(middle) <= reach;
            near.then_some((t, i))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    let wall = world.weapon_contact_face(from, to, owner);
    (vehicles[first.1].id == target && wall.is_none_or(|(t, ..)| t > first.0)).then_some(first.1)
}

fn trace_weapon(
    world: &SimWorld,
    vehicles: &[VehicleState],
    owner: u32,
    from: Vec3,
    to: Vec3,
) -> Option<RayHit> {
    let delta = to - from;
    if delta.length_squared() < 1e-12 {
        return None;
    }
    let mut first = world
        .weapon_contact_face(from, to, owner)
        .map(|(t, id, normal)| (t, None, id, normal));
    for (i, car) in vehicles.iter().enumerate() {
        if car.id == owner || !car.is_active() {
            continue;
        }
        if let Some(enter) = car.hull_intersection(from, delta)
            && first.is_none_or(|(t, ..)| enter < t)
        {
            first = Some((enter, Some(i), None, None));
        }
    }
    first.map(|(t, vehicle, prop, normal)| RayHit {
        normal,
        point: from + delta * t,
        vehicle,
        prop,
    })
}

/// How far along a shot of `length` it enters a person standing at `feet`. The original tests
/// every triangle of the body (0x100eb2a6, 0x100eba20); an upright capsule stands in for them.
pub(crate) fn body_entry(from: Vec3, axis: Vec3, length: f32, feet: Vec3) -> Option<f32> {
    const RADIUS: f32 = 0.3;
    const HEIGHT: f32 = 1.75;
    let bones = HEIGHT - 2. * RADIUS;
    let foot = feet + Vec3::Y * RADIUS - from;
    // Closest points of the shot and the upright line through the body.
    let flat = 1. - axis.y * axis.y;
    let up = if flat > 1e-6 {
        ((axis.y * foot.dot(axis) - foot.y) / flat).clamp(0., bones)
    } else {
        (-foot.y).clamp(0., bones)
    };
    let along = (foot + Vec3::Y * up).dot(axis).clamp(0., length);
    let up = if flat > 1e-6 {
        (axis.y * along - foot.y).clamp(0., bones)
    } else {
        up
    };
    crate::pedestrian::ray_sphere_entry(foot + Vec3::Y * up, axis, RADIUS)
        .filter(|entry| *entry <= length)
}

// 0x100ec075..0x100ec085 keeps only a strictly earlier intersection.
pub(crate) fn beam_pedestrian(
    from: Vec3,
    to: Vec3,
    candidates: impl Iterator<Item = (Option<u32>, Vec3)>,
) -> Option<(Vec3, Option<u32>)> {
    let delta = to - from;
    let length = delta.length();
    let axis = delta.try_normalize()?;
    let mut nearest = length;
    let mut hit = None;
    for (peer, feet) in candidates {
        if let Some(entry) = body_entry(from, axis, length, feet)
            && entry < nearest
        {
            nearest = entry;
            hit = Some((from + axis * entry, peer));
        }
    }
    hit
}

fn advance_projectile(
    proj: &mut Projectile,
    dt: f32,
    world: &SimWorld,
    vehicles: &[VehicleState],
) -> Option<(Vec3, Option<usize>)> {
    let travel_time = dt.min(proj.remaining_life.max(0.0));
    if proj.class == WeaponClass::OrbitalUplink {
        // The descending visual is a timer, including on cosmetic peers.
        // Keep the full last step within the timer's f32 round-off.
        let span = if dt - travel_time < 1e-5 {
            dt
        } else {
            travel_time
        };
        proj.position += proj.velocity * span;
        proj.remaining_life -= travel_time;
        return (proj.remaining_life <= 0.00001).then_some((proj.position, None));
    }
    let pos = proj.position_after(travel_time);
    let ground = world.sample_ground(pos);
    if pos.y <= ground.height {
        return Some((pos.with_y(ground.height), None));
    }
    if let Some(hit) = world.breakaway_hit(proj.position, pos) {
        return Some((hit, None));
    }
    if world
        .resolve_horizontal_collision(pos, PROJECTILE_RADIUS, PROJECTILE_RADIUS)
        .is_some()
    {
        return Some((pos, None));
    }
    for (vi, veh) in vehicles.iter().enumerate() {
        if veh.id == proj.owner_vehicle_id || !veh.is_active() {
            continue;
        }
        let center = veh.position + Vec3::Y * 0.9;
        if center.distance_squared(pos) <= (veh.spec.collision_radius + 0.5).powi(2) {
            return Some((pos, Some(vi)));
        }
    }
    proj.position = pos;
    proj.remaining_life -= travel_time;
    None
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Vehicle(u32),
    Gun(u32),
    Magnet(u32, u64),
    Decoy(u64),
}

// All three fields dispatch missile vtable +0xa4 within 8 m. Both
// IR (0x101b052f) and radar (0x101c3a3f) call the same blast routine.
pub(crate) fn guide_missile(
    shot: &mut Projectile,
    dt: f32,
    vehicles: &mut [VehicleState],
    decoys: &[crate::CountermeasureDecoy],
) -> bool {
    let speed = shot
        .flight
        .speed()
        .unwrap_or_else(|| shot.velocity.length().max(1.0));
    let mut dir = shot.velocity.normalize_or(Vec3::Z);
    // A launched seeker tests object validity (+4), not acquisition
    // eligibility. IR passes true at 0x101b05b4 and radar passes false
    // at 0x101c3ac4, both bypassing the ignition/wreck branches.
    let present = |v: &VehicleState| !v.mission_hidden && v.regen.is_none();
    let target = vehicles
        .iter()
        .find(|v| Some(v.id) == shot.target_vehicle_id && present(v));
    // The common AFX list (0x1038ff38) is walked head to tail by
    // 0x10180290. Each callback reads the previous callback's +0x1b4.
    let flare = shot.class == WeaponClass::IrMissile;
    let mut lock = if let Some(id) = shot.flight.decoy {
        decoys
            .iter()
            .find(|d| d.id == id && d.is_flare == flare)
            .map(|d| (Field::Decoy(id), d.position))
    } else if let Some(id) = shot.flight.beacon {
        target.and_then(|v| {
            v.beacons()
                .find(|(i, _)| *i == id)
                .map(|(_, p)| (Field::Magnet(v.id, id), p))
        })
    } else {
        target
            .map(|v| (Field::Vehicle(v.id), v.position))
            .or_else(|| Some((Field::Gun(shot.target_vehicle_id?), shot.flight.gun_at?)))
    };
    let mut magnets = Vec::new();
    for v in vehicles
        .iter()
        .filter(|v| present(v) && v.threats.magma_beacon_timer > 0.)
    {
        for (order, id, p) in v.registered_beacons() {
            magnets.push((order, Field::Magnet(v.id, id), p));
        }
    }
    magnets.sort_by_key(|m| m.0);
    let mut magnets = magnets.into_iter().peekable();
    let mut matching = decoys.iter().filter(|d| d.is_flare == flare).peekable();
    loop {
        let (field, point, radius) = if let Some(d) = matching.peek()
            && magnets.peek().is_none_or(|m| m.0 > d.id)
        {
            let d = matching.next().unwrap();
            (Field::Decoy(d.id), d.position, 150.)
        } else if let Some((_, field, p)) = magnets.next() {
            (field, p, 300.)
        } else {
            break;
        };
        let offset = point - shot.position;
        // 0x10180233..279 compares the unrounded sum to the squared
        // radius. The callback itself stores distance squared as f32.
        let d2 = offset.as_dvec3().length_squared();
        if d2 > radius * radius {
            continue;
        }
        let d2 = d2 as f32;
        if matches!(field, Field::Magnet(..)) {
            // GDMS, with no host, owner or direction check. Only a nearer
            // AFXM displaces an AFXM. Burst tests the incoming identity.
            if let Some((old @ Field::Magnet(..), p)) = lock {
                if old == field && d2 < 64. {
                    return true;
                }
                if d2 >= (p - shot.position).as_dvec3().length_squared() as f32 {
                    continue;
                }
            }
            lock = Some((field, point));
        } else {
            let scaled = if let Some((old, p)) = lock {
                if d2 < 64. {
                    return true;
                }
                if old == field {
                    continue;
                }
                (point - p) * d2.sqrt().recip()
            } else {
                // Null target skips both proximity and sqrt.
                if d2 == 0. {
                    continue;
                }
                offset * d2.recip()
            };
            if dir.dot(scaled) >= -0.3 {
                lock = Some((field, point));
            }
        }
    }
    shot.flight.decoy = None;
    shot.flight.beacon = None;
    shot.target_vehicle_id = None;
    let aim = lock.and_then(|(field, p)| {
        match field {
            Field::Decoy(id) => shot.flight.decoy = Some(id),
            Field::Magnet(host, id) => {
                shot.flight.beacon = Some(id);
                shot.target_vehicle_id = Some(host);
            }
            Field::Gun(id) => shot.target_vehicle_id = Some(id),
            Field::Vehicle(id) => {
                let v = vehicles.iter().find(|v| v.id == id)?;
                let blocked = if flare {
                    v.spec.shields.heat_shield
                } else {
                    v.spec.shields.radar_shield
                };
                // The in-flight callback drops the pointer silently. The
                // USER warning panel, not homing failure, flashes shields.
                if blocked && v.threats.magma_beacon_timer <= 0. {
                    return None;
                }
                shot.target_vehicle_id = Some(id);
            }
        }
        Some(p)
    });
    dir = shot.flight.steer(dir, speed, shot.position, aim, dt);
    let max_speed = if shot.max_speed > 0. {
        shot.max_speed
    } else {
        100.
    };
    let speed = (speed + 0.5 * max_speed * dt).min(max_speed);
    shot.flight.set_speed(speed);
    shot.velocity = dir * speed;
    false
}

pub(crate) fn contact_strips(
    hazards: &[Hazard],
    vehicles: &mut [VehicleState],
    mission: Option<&crate::mission::MissionRuntime>,
    user_scripted: bool,
    events: &mut Vec<SimEvent>,
) {
    if hazards.iter().any(|h| h.kind != HazardKind::ProximityMine) {
        for i in 0..vehicles.len() {
            if !vehicles[i].is_active() {
                continue;
            }
            // CAR calls both pool queries before the managers age their
            // strips (0x100616ce, 0x10061880, 0x100d9614..0x100d962d).
            let position = vehicles[i].position;
            if hazards.iter().any(|h| {
                h.kind == HazardKind::OilSlick
                    && h.arm_delay <= 0.
                    && position.distance_squared(h.position) < h.radius * h.radius
            }) {
                vehicles[i].threats.oil_slick_timer = 4.5;
            }
            if let Some(h) = fire_contact(hazards, vehicles[i].position) {
                let driver = h.source_driver.as_deref();
                let scripted =
                    source_scripted(driver, h.owner_vehicle_id, vehicles, mission, user_scripted);
                ignite_from(
                    &mut vehicles[i],
                    h.owner_vehicle_id,
                    driver,
                    scripted,
                    events,
                );
            }
        }
    }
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
    let mut visual_explosions = Vec::new();
    contact_strips(hazards, vehicles, None, false, events);
    step_with_decoys(
        dt,
        ProjectileWorld::ReadOnly(world),
        &[],
        vehicles,
        projectiles,
        hazards,
        active_laser_beams,
        events,
        |_, _, _, _| None,
        &mut visual_explosions,
        &mut Vec::new(),
    );
    events.extend(visual_explosions);
}

// The standalone weapon step accepts a shared world. Live sessions
// also resolve destructible geometry immediately between shots.
pub(crate) enum ProjectileWorld<'a> {
    ReadOnly(&'a SimWorld),
    Live {
        world: &'a mut SimWorld,
        mission: Option<&'a mut crate::mission::MissionRuntime>,
        user_scripted: bool,
        emitters: &'a mut Emitters,
        next_field_id: &'a mut u64,
        next_status_id: &'a mut u64,
    },
}

impl ProjectileWorld<'_> {
    fn source_scripted(&self, driver: Option<&str>, owner: u32, vehicles: &[VehicleState]) -> bool {
        match self {
            Self::Live {
                mission,
                user_scripted,
                ..
            } => source_scripted(driver, owner, vehicles, mission.as_deref(), *user_scripted),
            Self::ReadOnly(_) => source_scripted(driver, owner, vehicles, None, false),
        }
    }

    fn finish_shot(
        &mut self,
        shot: &Projectile,
        impact: Option<(Vec3, Option<(u32, Vec3)>)>,
        events: &mut Vec<SimEvent>,
        first: usize,
    ) {
        let Self::Live { world, mission, .. } = self else {
            return;
        };
        if shot.cosmetic {
            return;
        }
        // Include BUNK impacts in the firing-identity snapshot before
        // retiring the projectile, even after its launcher changes hands.
        if let Some(rt) = mission {
            if shot.class != WeaponClass::AcidThrower
                && let Some((position, prop)) = impact
                && (prop.is_none() || shot.splash_radius > 0.)
            {
                rt.hit_artillery(world, shot, position, events);
            }
            rt.finish_shot(shot, events, first);
        }
        // 0x1019ea12..0x1019ea71 damages VHCL only.
        if shot.class == WeaponClass::AcidThrower {
            return;
        }
        let Some((position, prop)) = impact else {
            return;
        };
        // 0x10133861 and 0x100ebec7 store the rotated face normal
        // at hit +0x24. 0x1019eff1 and 0x101c4108 forward it unchanged.
        if let Some((id, normal)) = prop {
            world.prop_contacts.insert(id, position);
            world.damage_direct_prop(id, shot.class.contact_damage(shot.damage), normal, events);
        }
        if shot.splash_radius > 0. {
            // As for vehicles, only IRMS supplies a null exclusion.
            let exclude = prop
                .map(|(id, _)| id)
                .filter(|_| shot.class != WeaponClass::IrMissile);
            world.blast_props(
                position,
                shot.class,
                shot.damage,
                shot.splash_radius,
                exclude,
                events,
            );
        }
    }
}

/// Three to seven seconds (0x10191a46). Taken from the place, so as not to use up the game's
/// random numbers.
pub(crate) fn paint_life(id: u64, at: Vec3) -> f32 {
    let mut seed = id as u32 ^ at.x.to_bits() ^ at.z.to_bits().rotate_left(11);
    3. + (crate::ai::crt_draw(&mut seed) % 1000) as f32 / 250.
}

// Keep source and damage beside the event index. Cosmetic explosions
// never enter this list, and the serialized Explosion stays unchanged.
#[derive(Clone)]
pub(crate) struct BlastSource {
    pub event: usize,
    pub owner: Option<u32>,
    pub damage: f32,
    pub scripted: bool,
    pub class: WeaponClass,
    /// Scenery still has to feel it. A shot has already seen to that itself.
    pub props: bool,
    /// The person the shot hit outright feels no blast on top (0x10079bee).
    pub struck: Option<Person>,
}

/// Somebody on foot by peer id, or the local player.
pub(crate) type Person = Option<u32>;

impl BlastSource {
    fn shot(event: usize, shot: &Projectile, vehicles: &[VehicleState]) -> Self {
        Self {
            props: false,
            struck: None,
            event,
            owner: Some(shot.owner_vehicle_id),
            damage: shot.damage,
            scripted: vehicles
                .iter()
                .any(|v| v.id == shot.owner_vehicle_id && v.script_controlled),
            class: shot.class,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn step_with_decoys(
    dt: f32,
    mut environment: ProjectileWorld<'_>,
    decoys: &[crate::CountermeasureDecoy],
    vehicles: &mut [VehicleState],
    projectiles: &mut Vec<Projectile>,
    hazards: &mut Vec<Hazard>,
    active_laser_beams: &mut Vec<ActiveLaserBeam>,
    events: &mut Vec<SimEvent>,
    mut pedestrian_hit: impl FnMut(
        &Projectile,
        Vec3,
        Option<Vec3>,
        &mut Vec<SimEvent>,
    ) -> Option<(Vec3, Person)>,
    visual_explosions: &mut Vec<SimEvent>,
    blasts: &mut Vec<BlastSource>,
) {
    for beam in active_laser_beams.iter_mut() {
        beam.remaining_life -= dt;
    }
    // 0x101b2c25 seeds one step. A held mount adds dt at 0x101b3410,
    // and 0x101b33ac..0x101b33f0 retires the visual below -0.001.
    active_laser_beams.retain(|b| b.remaining_life > -0.001);

    // 0x100616bc walks the sensor list for each CAR. The callback
    // detonates immediately, before later projectiles can kill the car.
    // 0x101b6c0a appends sensors, so removing one must preserve order.
    if hazards.iter().any(|h| h.kind == HazardKind::ProximityMine) {
        for i in 0..vehicles.len() {
            if !vehicles[i].is_active() {
                continue;
            }
            let (id, position) = (vehicles[i].id, vehicles[i].position);
            hazards.retain(|h| {
                if h.kind == HazardKind::ProximityMine
                    && h.arm_delay <= dt
                    && (h.mine_sensor_is_driver || id != h.owner_vehicle_id)
                    && position.distance_squared(h.position) <= h.radius * h.radius
                {
                    detonate(h, &environment, vehicles, events, visual_explosions, blasts);
                    return false;
                }
                true
            });
        }
    }
    // Only surviving mines have a fuse pass (+0x38, 0x101b70eb).
    // Locally created rounds and mines share the next_id sequence.
    let mut expired = Vec::new();
    hazards.retain_mut(|h| {
        h.remaining_life -= dt;
        h.arm_delay = (h.arm_delay - dt).max(0.);
        if h.remaining_life < 0. && h.kind == HazardKind::ProximityMine {
            expired.push(h.clone());
        }
        h.remaining_life >= 0.
    });
    let mut fuses = expired.into_iter().peekable();
    // Stable order matters when a shot opens a hole for the next shot.
    projectiles.retain_mut(|proj| {
        while let Some(mine) = fuses.next_if(|mine| mine.id < proj.id) {
            detonate(
                &mine,
                &environment,
                vehicles,
                events,
                visual_explosions,
                blasts,
            );
        }
        let first = events.len();
        if proj.class == WeaponClass::DropperPaint {
            let before = proj.remaining_life;
            let inside = proj.drift_paint(dt);
            // Each cloud splashes by itself (0x1018cbd0), ten times a second in ours.
            let again = (before * 10.).floor() != (proj.remaining_life * 10.).floor();
            for i in 0..vehicles.len() {
                if !vehicles[i].is_active()
                    || (!again && vehicles[i].threats.paint_control_timer > 7.9)
                    || vehicles[i].position.distance(proj.position) > inside
                {
                    continue;
                }
                apply_projectile_hit(proj, proj.position, Some(i), vehicles, events, blasts);
                if let ProjectileWorld::Live { next_status_id, .. } = &mut environment {
                    vehicles[i].threats.register_damage(next_status_id);
                }
            }
            if proj.remaining_life <= 0. {
                environment.finish_shot(proj, None, events, first);
                return false;
            }
            if let ProjectileWorld::Live {
                mission: Some(rt), ..
            } = &mut environment
            {
                rt.remember_shot(proj, vehicles);
            }
            return true;
        }
        let beam = matches!(proj.class, WeaponClass::Laser | WeaponClass::Flame);
        let world: &SimWorld = match &environment {
            ProjectileWorld::ReadOnly(world) => world,
            ProjectileWorld::Live { world, .. } => world,
        };
        // The common round step expires before movement. A missile
        // steers before casting, without the ballistic 1.7 m extension.
        let mortar = proj.class == WeaponClass::Mortar;
        let bouncing = proj.class == WeaponClass::BouncingMissile;
        let round = proj.class.is_round();
        let expired = round && proj.flight.expired(&mut proj.remaining_life, dt);
        if expired && proj.splash_radius <= 0. {
            environment.finish_shot(proj, None, events, first);
            return false;
        }
        let burst =
            expired || (proj.class.requires_lock() && guide_missile(proj, dt, vehicles, decoys));
        let mut start = proj.position;
        let mut end = proj.position;
        let mut prop = None;
        let mut slug_normal = None;
        let mut bounce = None;
        let mut shielded = None;
        let shell_hit = if burst {
            Some((proj.position, None))
        } else if round {
            proj.update_acid_velocity(vehicles);
            end = proj.round_end(world, dt);
            if !proj.class.requires_lock()
                && !bouncing
                && !proj.flight.bounced
                && proj.class != WeaponClass::AcidThrower
            {
                // 0x101bd864 uses the float just two ULPs below 1.
                let delta = end - start;
                if delta.length_squared() > 0. {
                    start -= delta * (f32::from_bits(0x3f7f_fffe) / delta.length()) * 1.7;
                }
            }
            let own = proj.owner_vehicle_id;
            // 0x1019f570 knows no exception for the shooter's own empty car. The 1.7 m behind
            // the muzzle must not count, or nobody could shoot with their back to it.
            let walked_away = proj.from_handgun
                && vehicles.iter().any(|v| {
                    v.id == own
                        && !v.occupied
                        && v.hull_intersection(start, proj.position - start).is_none()
                });
            let skip = if walked_away { u32::MAX } else { own };
            let hit = trace_weapon(world, vehicles, skip, start, end).map(|h| {
                prop = h.prop.zip(h.normal);
                if proj.class == WeaponClass::Slug {
                    slug_normal = Some(h.contact_normal(world, vehicles));
                }
                if bouncing && h.vehicle.is_none() && h.prop.is_none() {
                    bounce = Some((h.point, h.contact_normal(world, vehicles)));
                }
                if let Some(i) = h.vehicle
                    && matches!(
                        proj.class,
                        WeaponClass::KarpoonChip | WeaponClass::KarpoonHavik
                    )
                    && let Some(slot) = proj.class.blocked_by(&vehicles[i])
                {
                    let normal = h.contact_normal(world, vehicles);
                    let mut seed = proj.id as u32 ^ proj.remaining_life.to_bits();
                    let draw = crate::ai::crt_draw(&mut seed);
                    shielded = FlightState::off_shield(proj.velocity, normal, draw)
                        .map(|velocity| (h.point + normal * 0.02, velocity, i, slot));
                }
                (h.point, h.vehicle)
            });
            let hit = if let Some((point, velocity, i, slot)) = shielded {
                if !proj.cosmetic {
                    deflect(&mut vehicles[i], slot, events);
                }
                proj.velocity = velocity;
                proj.flight.bounced = true;
                end = point;
                None
            } else if let Some((point, normal)) = bounce {
                if proj.bounce(normal) {
                    events.push(SimEvent::MineBounce { position: point });
                }
                // Stay clear of the surface so the next sweep starts outside it.
                end = point + normal * 0.02;
                None
            } else {
                hit
            };
            let guided = (proj.target_vehicle_id)
                .filter(|_| proj.class.requires_lock())
                .and_then(|id| meets_target(world, vehicles, own, id, (start, end)));
            // 0x101ae8dd..0x101ae962 substitutes the new point for a
            // mode-1 hit whose root is the tracked vehicle.
            guided.map_or(hit, |i| Some((end, Some(i))))
        } else {
            None
        };
        let clip = round.then(|| shell_hit.map_or(end, |(p, _)| p));
        if !beam
            && !burst
            && let Some((position, person)) = pedestrian_hit(proj, start, clip, events)
        {
            let local = person.is_none();
            if local
                && !proj.cosmetic
                && proj.class != WeaponClass::AcidThrower
                && let ProjectileWorld::Live {
                    mission: Some(rt), ..
                } = &mut environment
            {
                rt.hit_user(proj, vehicles);
            }
            if proj.splash_radius > 0.0 {
                let explosion = SimEvent::Explosion {
                    position,
                    radius: proj.splash_radius,
                    look: proj.class.blast_look(),
                };
                if proj.cosmetic {
                    visual_explosions.push(explosion);
                } else {
                    blasts.push(BlastSource {
                        struck: (proj.class != WeaponClass::IrMissile).then_some(person),
                        ..BlastSource::shot(events.len(), proj, vehicles)
                    });
                    events.push(explosion);
                }
                apply_projectile_hit(proj, position, None, vehicles, events, blasts);
            }
            environment.finish_shot(
                proj,
                (proj.splash_radius > 0.).then_some((position, None)),
                events,
                first,
            );
            return false;
        }
        if beam {
            let origin = proj.position;
            let laser = proj.class == WeaponClass::Laser;
            let ray = if laser {
                proj.velocity.normalize_or(Vec3::Z) * 100.
            } else {
                proj.velocity
            };
            let hit = trace_weapon(world, vehicles, proj.owner_vehicle_id, origin, origin + ray)
                .map(|h| {
                    prop = h.prop.zip(h.normal);
                    (h.point, h.vehicle)
                });
            let mut hit_something = hit.is_some();
            let (mut end_point, hit_target_idx) = hit.unwrap_or((origin + ray, None));
            // Both damage callbacks multiply the WDF rate by this update's dt.
            proj.damage *= dt;
            let ped = if ray.length_squared() > 0. {
                pedestrian_hit(proj, origin, Some(end_point), events)
            } else {
                None
            };
            if let Some((position, person)) = ped {
                let local = person.is_none();
                end_point = position;
                hit_something = true;
                if local
                    && !proj.cosmetic
                    && let ProjectileWorld::Live {
                        mission: Some(rt), ..
                    } = &mut environment
                {
                    rt.hit_user(proj, vehicles);
                }
            }
            if !laser {
                if let ProjectileWorld::Live { emitters, .. } = &mut environment {
                    let fraction = if hit_something && ray.length_squared() > 0. {
                        (end_point.distance(origin) / ray.length()).min(1.)
                    } else {
                        1.
                    };
                    emitters.clip_jet(proj.id, fraction);
                }
            } else if let Some(existing) = active_laser_beams
                .iter_mut()
                .find(|b| b.owner_vehicle_id == proj.owner_vehicle_id && b.remaining_life <= 0.)
            {
                existing.origin = origin;
                existing.end_point = end_point;
                existing.hit_something = hit_something;
                existing.remaining_life = dt;
            } else {
                active_laser_beams.push(ActiveLaserBeam {
                    owner_vehicle_id: proj.owner_vehicle_id,
                    origin,
                    end_point,
                    hit_something,
                    remaining_life: dt,
                });
            }

            if ped.is_some() {
                environment.finish_shot(proj, None, events, first);
            } else if hit_something {
                apply_projectile_hit(proj, end_point, hit_target_idx, vehicles, events, blasts);
                if let Some(index) = hit_target_idx
                    && let ProjectileWorld::Live { next_status_id, .. } = &mut environment
                {
                    vehicles[index].threats.register_damage(next_status_id);
                }
                // 0x10185bf4..0x10185ce2 and 0x101b3983..0x101b39e8
                // dispatch only the selected actor, even for adjacent props.
                if !proj.cosmetic
                    && hit_target_idx.is_none()
                    && let ProjectileWorld::Live { world, mission, .. } = &mut environment
                {
                    if let Some((id, normal)) = prop {
                        world.prop_contacts.insert(id, end_point);
                        world.damage_direct_prop(id, proj.damage, normal, events);
                    } else if let Some(rt) = mission {
                        rt.hit_artillery(world, proj, end_point, events);
                    }
                }
                environment.finish_shot(proj, None, events, first);
            }
            return false;
        }

        let impact = if round {
            proj.position = end;
            let falling = mortar || (bouncing && proj.velocity != Vec3::ZERO);
            if falling && !expired && world.gravity != 0. {
                // 0x101bc802, 0x101bd603..0x101bd752. Only acceleration
                // enables the speed limit, after advancing the position.
                proj.velocity.y -= world.gravity * dt;
                let speed = proj.velocity.length();
                if speed > 1000. {
                    proj.velocity *= 1000. / speed;
                }
            }
            shell_hit
        } else {
            if proj.class == WeaponClass::OrbitalUplink {
                // 0x1018acd7
                let full = LARS_DELAY - 2. * warning_ticks(1.) as f32 * crate::FIXED_DT;
                if proj.remaining_life > full && proj.remaining_life - dt <= full {
                    events.push(SimEvent::LarsBeam {
                        position: proj.position + proj.velocity * proj.remaining_life,
                    });
                }
            }
            advance_projectile(proj, dt, world, vehicles)
        };
        if impact.is_some() || (!round && proj.remaining_life <= 0.) {
            if let Some((hit_pos, hit_target_idx)) = impact {
                if let Some(normal) = slug_normal {
                    // 0x1019f580: only where it hit nothing but terrain.
                    if prop.is_none() && hit_target_idx.is_none() {
                        events.push(SimEvent::BulletDust { position: hit_pos });
                    }
                    // 0x101be350 is independent of the projectile's own sound.
                    // A surface already requesting ricochet.wav needs only one cue.
                    let material = prop.and_then(|(id, _)| world.bullet_impact(id, hit_pos));
                    let already_playing = matches!(material, Some(SimEvent::BulletRicochet { .. }));
                    events.extend(material);
                    // Isolate the audio draw from gameplay RNG and shot ordering.
                    let mut seed = proj.id as u32;
                    let glanced =
                        proj.flight
                            .ricochet(proj.velocity, normal, crate::ai::crt_draw(&mut seed));
                    if glanced
                        && let Some(velocity) = proj.flight.spark(proj.velocity, normal, &mut seed)
                    {
                        events.push(SimEvent::HeavySpark {
                            position: hit_pos,
                            velocity,
                        });
                    }
                    if glanced && !already_playing {
                        events.push(SimEvent::BulletRicochet {
                            position: hit_pos,
                            from_handgun: proj.from_handgun,
                        });
                    }
                }
                if proj.class == WeaponClass::OrbitalUplink {
                    events.push(SimEvent::LarsImpact { position: hit_pos });
                }
                if proj.splash_radius > 0.0 {
                    let sink = if proj.cosmetic {
                        &mut *visual_explosions
                    } else {
                        blasts.push(BlastSource::shot(events.len(), proj, vehicles));
                        &mut *events
                    };
                    sink.push(SimEvent::Explosion {
                        position: hit_pos,
                        radius: proj.splash_radius,
                        look: proj.class.blast_look(),
                    });
                }
                apply_projectile_hit(proj, hit_pos, hit_target_idx, vehicles, events, blasts);
                if let Some(index) = hit_target_idx
                    && let ProjectileWorld::Live {
                        next_status_id,
                        next_field_id,
                        ..
                    } = &mut environment
                {
                    vehicles[index].threats.register_damage(next_status_id);
                    if proj.class == WeaponClass::KarpoonMagma {
                        vehicles[index].register_magma(next_field_id);
                    }
                }
            }
            environment.finish_shot(proj, impact.map(|(pos, _)| (pos, prop)), events, first);
            false
        } else {
            if let ProjectileWorld::Live {
                mission: Some(rt), ..
            } = &mut environment
            {
                rt.remember_shot(proj, vehicles);
            }
            true
        }
    });

    for mine in fuses {
        detonate(
            &mine,
            &environment,
            vehicles,
            events,
            visual_explosions,
            blasts,
        );
    }
}

fn detonate(
    mine: &Hazard,
    environment: &ProjectileWorld<'_>,
    vehicles: &mut [VehicleState],
    events: &mut Vec<SimEvent>,
    visual_explosions: &mut Vec<SimEvent>,
    blasts: &mut Vec<BlastSource>,
) {
    let Hazard {
        position: hpos,
        radius: hrad,
        damage: hdmg,
        owner_vehicle_id: howner,
        cosmetic: hcosmetic,
        ..
    } = *mine;
    let mine_blast_r = hdmg * 0.0025;
    let owner_scripted =
        environment.source_scripted(mine.source_driver.as_deref(), howner, vehicles);
    // The cut Pop-Up shares the wire kind with a BM21. The
    // launcher gives its sensor a distinct 4.2 m radius.
    let (class, blast_pos) = if hrad == POP_UP_RADIUS {
        events.push(SimEvent::MineBounce { position: hpos });
        (WeaponClass::DropperPopUpMine, hpos + Vec3::Y * 2.2)
    } else {
        (WeaponClass::DropperMine, hpos)
    };
    let explosion = SimEvent::Explosion {
        position: blast_pos,
        radius: mine_blast_r,
        look: BlastLook::Ring,
    };
    if hcosmetic {
        visual_explosions.push(explosion);
        return;
    }
    let laid = howner != LAND_MINE_OWNER;
    blasts.push(BlastSource {
        event: events.len(),
        owner: laid.then_some(howner),
        damage: hdmg,
        scripted: owner_scripted,
        class,
        props: true,
        struck: None,
    });
    events.push(explosion);
    let mut death_blasts: Vec<(Vec3, Option<u32>)> = Vec::new();
    for v_splash in vehicles.iter_mut() {
        if !v_splash.is_active() {
            continue;
        }
        let dist_sq = v_splash.position.distance_squared(blast_pos);
        if dist_sq < mine_blast_r * mine_blast_r {
            // 0x101b71dc -> 0x10083a83 selects ordinary
            // quadratic falloff, including the owner in range.
            let falloff = blast_factor(class, dist_sq, mine_blast_r);
            let mult = if v_splash.script_controlled && owner_scripted {
                0.4
            } else {
                1.
            };
            let dmg = hdmg * falloff * mult;
            let howner = if laid { howner } else { v_splash.id };
            let killed = v_splash.apply_actor_damage(dmg, v_splash.id ^ 7);
            apply_explosion_knockback(v_splash, blast_pos, hdmg * falloff);
            events.push(SimEvent::VehicleHit {
                target_id: v_splash.id,
                attacker_id: howner,
                damage: dmg,
                position: v_splash.position,
                weapon_class: class,
                from_handgun: false,
                person: false,
            });
            if killed {
                if !v_splash.spec.is_bunker() {
                    death_blasts.push((v_splash.position, Some(howner)));
                }
                events.push(SimEvent::VehicleDestroyed {
                    target_id: v_splash.id,
                    attacker_id: Some(howner),
                    position: v_splash.position,
                    message: format!("{} was roasted by a proximity mine!", v_splash.driver_name),
                    on_foot: false,
                });
            }
        }
    }
    for (bpos, battacker) in death_blasts {
        death_blast(bpos, battacker, vehicles, events, blasts);
    }
}

fn default_hit_weapon_class() -> WeaponClass {
    WeaponClass::Slug
}

// 0x10078fdc / 0x1007908f read both controllers on every status tick.
pub(crate) fn burn_multiplier(target: &VehicleState, self_hit: bool, owner_scripted: bool) -> f32 {
    if target.script_controlled && self_hit {
        0.2
    } else if target.script_controlled && owner_scripted {
        0.4
    } else {
        1.
    }
}

pub(crate) fn source_scripted(
    driver: Option<&str>,
    owner: u32,
    vehicles: &[VehicleState],
    mission: Option<&crate::mission::MissionRuntime>,
    user_scripted: bool,
) -> bool {
    match driver {
        Some(name) if name.eq_ignore_ascii_case("USER") => user_scripted,
        Some(name) => mission.is_some_and(|rt| rt.driver_scripted(name)),
        None => vehicles
            .iter()
            .any(|v| v.id == owner && v.script_controlled),
    }
}

fn ignite_from(
    veh: &mut VehicleState,
    owner: u32,
    driver: Option<&str>,
    scripted: bool,
    events: &mut Vec<SimEvent>,
) {
    let fresh = veh.threats.fire_timer <= 0. && veh.threats.fire_order.is_none();
    ignite_vehicle(veh, driver.is_none() && veh.id == owner, scripted, events);
    if fresh && veh.threats.fire_timer > 0. {
        veh.threats.fire_owner = Some(owner);
        veh.fire_driver = driver.map(str::to_owned);
    }
}

// 0x101cb0c0 always refreshes the flash but only restarts the cue
// when the previous timer is at or below 2 s. The shield stays equipped.
fn deflect(veh: &mut VehicleState, index: usize, events: &mut Vec<SimEvent>) {
    if veh.shield_flash_timers[index] <= 2. {
        events.push(SimEvent::ShieldDeflect {
            vehicle_id: veh.id,
            position: veh.position,
        });
    }
    veh.trigger_shield_flash(index);
}

// 0x101421d0 takes the highest warning per channel. Only warning 1
// (acquisition) tests the shield at 0x1014184a. Incoming rounds use 2.
pub(crate) fn seeker_warnings(car: &mut VehicleState, levels: [u8; 2], events: &mut Vec<SimEvent>) {
    let [radar, heat] = levels;
    car.threats.radar_lock = radar != 0;
    car.threats.ir_lock = heat != 0;
    car.threats.warnings = levels;
    if radar == 1 && car.spec.shields.radar_shield {
        deflect(car, 0, events);
    }
    if heat == 1 && car.spec.shields.heat_shield {
        deflect(car, 1, events);
    }
}

/// Wire name of a .45 hit. Older clients read an unknown name as a slug.
pub const HANDGUN_SLUG: &str = "handgun";
/// The host's order to a remote Hot Potato holder whose fuse ran out.
pub const POTATO_SLUG: &str = "hot_potato";

// Peer packets carry the authoritative damage amount, but the receiver
// owns the victim's shields and the outgoing car's pending flag. A
// rejected packet must not attach a status or report a successful hit.
pub(crate) fn remote_hit(
    veh: &mut VehicleState,
    owner: u32,
    class: WeaponClass,
    from_handgun: bool,
    amount: f32,
    events: &mut Vec<SimEvent>,
) -> Option<(f32, bool)> {
    if !veh.is_active() || class == WeaponClass::DropperSmoke {
        return None;
    }
    if let Some(index) = class.blocked_by(veh) {
        deflect(veh, index, events);
        return None;
    }
    let damage = class.contact_damage(amount);
    let killed = veh.apply_damage(damage, owner ^ 0x99);
    if class == WeaponClass::Flame {
        ignite_from(veh, owner, None, false, events);
    } else {
        apply_status_at(
            class,
            from_handgun,
            veh,
            events,
            Some((owner, false)),
            veh.position,
        );
    }
    Some((damage, killed))
}

/// Type 4 fire burns at 900/s for 7 s. Refresh preserves the first source.
pub fn ignite_vehicle(
    veh: &mut VehicleState,
    self_inflicted: bool,
    owner_scripted: bool,
    events: &mut Vec<SimEvent>,
) {
    if !veh.spec.shields.fire_shield {
        // 0x100796cb updates only time remaining. A second patch
        // cannot replace the original attacker.
        if veh.threats.fire_order.is_none()
            && (veh.threats.fire_timer <= 0. || veh.threats.fire_rate_mult <= 0.)
        {
            veh.fire_driver = None;
            veh.threats.fire_owner = self_inflicted.then_some(veh.id);
            veh.threats.fire_rate_mult = burn_multiplier(veh, self_inflicted, owner_scripted);
        }
        veh.threats.fire_timer = 7.0;
    } else {
        deflect(veh, 4, events);
    }
}

/// Retail DLL 0x10079e8d..0x10079f56 (X4): explosions push nearby vehicles along
/// `normalize(veh.pos - blast_pos + (0, 1.3, 0))` scaled by dealt damage (capped at 15000).
/// VHCL +0x184 (0x10069880) adds 2F/m, doubling Z, plus the
/// body-up cross product weighted by the incidence cosine.
pub fn apply_explosion_knockback(veh: &mut VehicleState, blast_pos: Vec3, dealt_damage: f32) {
    if dealt_damage == 0.0 || !veh.is_active() {
        return;
    }
    // 0x10079eba uses 0x3f7ffffe. A degenerate lifted offset has
    // no direction, so leave both velocities unchanged.
    let dir = crate::vehicle::contact_direction(veh.position - blast_pos + Vec3::Y * 1.3);
    let impulse = dir * dealt_damage.min(15_000.0);
    apply_impulse(veh, impulse);
}

pub(crate) fn apply_impulse(veh: &mut VehicleState, impulse: Vec3) {
    veh.net_push += impulse;
    let scale = 2. / veh.spec.mass_kg.max(1.);
    let dv = impulse * scale;
    veh.velocity += dv.with_z(2. * dv.z);
    let up = veh.up();
    let length = impulse.length();
    if length > 0. {
        // 0x1006998f divides the dot by the length, then scales the
        // cross product by this signed cosine before applying 2/m.
        let cosine = up.dot(impulse) / length;
        veh.angular_velocity += (up.cross(impulse) * cosine) * scale;
    }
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
    death_blast(origin, attacker_id, vehicles, events, &mut Vec::new());
}

pub(crate) fn death_blast(
    origin: Vec3,
    attacker_id: Option<u32>,
    vehicles: &mut [VehicleState],
    events: &mut Vec<SimEvent>,
    blasts: &mut Vec<BlastSource>,
) {
    const DEATH_BLAST_RADIUS: f32 = 7.5;
    const DEATH_BLAST_DAMAGE: f32 = 2500.0;

    let mut queue: Vec<(Vec3, Option<u32>)> = vec![(origin, attacker_id)];
    let mut head = 0usize;
    // Every enqueue requires a fresh destruction. The roster bounds
    // the chain, including missions with more than 16 vehicles.
    while head < queue.len() {
        let (blast_pos, att) = queue[head];
        head += 1;
        let scripted = vehicles
            .iter()
            .any(|v| Some(v.id) == att && v.script_controlled);
        blasts.push(BlastSource {
            event: events.len(),
            owner: att,
            damage: DEATH_BLAST_DAMAGE,
            scripted,
            class: WeaponClass::Rocket,
            props: true,
            struck: None,
        });
        events.push(SimEvent::Explosion {
            position: blast_pos,
            radius: DEATH_BLAST_RADIUS,
            look: BlastLook::Ring,
        });
        for veh in vehicles.iter_mut() {
            if !veh.is_active() {
                continue;
            }
            let dist_sq = veh.position.distance_squared(blast_pos);
            let falloff = blast_factor(WeaponClass::Rocket, dist_sq, DEATH_BLAST_RADIUS);
            if falloff > 0.0 {
                let raw = DEATH_BLAST_DAMAGE * falloff;
                let dmg = if scripted && veh.script_controlled {
                    raw * 0.4
                } else {
                    raw
                };
                let killed = veh.apply_actor_damage(dmg, veh.id ^ 0xDEAD);
                apply_explosion_knockback(veh, blast_pos, raw);
                events.push(SimEvent::VehicleHit {
                    target_id: veh.id,
                    attacker_id: att.unwrap_or(0),
                    damage: dmg,
                    position: veh.position,
                    weapon_class: WeaponClass::Rocket,
                    from_handgun: false,
                    person: false,
                });
                if killed {
                    if !veh.spec.is_bunker() {
                        queue.push((veh.position, att));
                    }
                    events.push(SimEvent::VehicleDestroyed {
                        target_id: veh.id,
                        attacker_id: att,
                        position: veh.position,
                        message: format!(
                            "{} was caught in a burning wreck blast!",
                            veh.driver_name
                        ),
                        on_foot: false,
                    });
                }
            }
        }
    }
}

/// 0x1006db00 / 0x1006dbd0 pair current and maximum armor, then
/// current and maximum internal HP. The roll follows ordinary damage.
pub fn handgun_headshot_chance(veh: &VehicleState) -> f32 {
    handgun_threshold(veh).max(0.)
}

// 0x1019f797..0x1019f7cf carries the intermediate ratio on the
// x87 stack and rounds the threshold once, before an inclusive test.
fn handgun_threshold(veh: &VehicleState) -> f32 {
    let (hp, max, slope, offset) = if veh.armor > 0. {
        (veh.armor, veh.spec.max_armor, 0.035_f32, -0.005_f32)
    } else {
        (veh.internal, veh.spec.max_internal, 0.15_f32, 0.10_f32)
    };
    let ratio = f64::from(hp) / f64::from(max.max(1.));
    ((1. - ratio) * f64::from(slope) + f64::from(offset)) as f32
}

pub fn apply_weapon_status_effect(
    class: WeaponClass,
    from_handgun: bool,
    veh: &mut VehicleState,
    events: &mut Vec<SimEvent>,
) {
    apply_status_at(class, from_handgun, veh, events, None, veh.position);
}

fn apply_status_at(
    class: WeaponClass,
    from_handgun: bool,
    veh: &mut VehicleState,
    events: &mut Vec<SimEvent>,
    source: Option<(u32, bool)>,
    position: Vec3,
) {
    if from_handgun
        && class == WeaponClass::Slug
        && veh.occupied
        && !veh.destroyed
        && !veh.invincible()
        && veh.headshot_hit.is_none()
    {
        let roll = veh.handgun_roll();
        if roll <= handgun_threshold(veh) {
            // PEDO +0x88 kills the driver, never a live dismount.
            veh.headshot_hit = Some(events.len());
        }
    }
    match class {
        WeaponClass::Flame => {
            ignite_vehicle(veh, false, false, events);
        }
        WeaponClass::AcidThrower => {
            if !veh.spec.shields.acid_shield {
                // Lost Features connects the dormant acid callback to
                // type 2. 0x10079648..0x10079688 refreshes time only.
                if veh.threats.acid_timer <= 0. && veh.threats.acid_order.is_none() {
                    veh.threats.acid_owner = source.map(|(id, _)| id);
                    veh.threats.acid_rate_mult = burn_multiplier(
                        veh,
                        veh.threats.acid_owner == Some(veh.id),
                        source.is_some_and(|(_, scripted)| scripted),
                    );
                }
                veh.threats.acid_timer = 7.0;
                events.push(SimEvent::HelperMessage(format!(
                    "{} coated in corrosive acid!",
                    veh.driver_name
                )));
            } else {
                deflect(veh, 3, events);
            }
        }
        WeaponClass::KarpoonMagma => {
            // Exact DLL 0x1018b2f2 / 0x101af303 (S1): Surge Shield (bit 0x20) blocks ONLY HaVIK,
            // never MaGMA Karpoon — MaGMA attaches a magnetic missile attractor beacon.
            veh.attach_magma(position);
            events.push(SimEvent::KarpoonHit {
                class: WeaponClass::KarpoonMagma,
                position,
            });
            events.push(SimEvent::HelperMessage(format!(
                "MaGMA missile beacon attached to {}!",
                veh.driver_name
            )));
        }
        WeaponClass::KarpoonHavik => {
            if !veh.spec.shields.surge_shield {
                // 0x101b092a, 0x101b0c14: common attached lifetime.
                veh.attach_havik();
                events.push(SimEvent::KarpoonHit {
                    class: WeaponClass::KarpoonHavik,
                    position,
                });
            } else {
                deflect(veh, 5, events);
            }
        }
        WeaponClass::KarpoonChip => {
            if !veh.spec.shields.air_freshener {
                veh.chip_ages.push(0.);
                if veh.occupied {
                    // 0x101a3d5b: the driver coughs.
                    events.push(SimEvent::GateSound {
                        sound: "cough.wav".into(),
                        position: veh.position,
                    });
                }
                events.push(SimEvent::KarpoonHit {
                    class: WeaponClass::KarpoonChip,
                    position: veh.position,
                });
            } else {
                deflect(veh, 2, events);
            }
        }
        WeaponClass::DropperPaint => {
            veh.paint_hit();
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
    } else if dist <= blast_radius {
        // 0x10079d8d uses 3e as the origin even between 2e and 3e.
        // Signed values beyond 6e reach the armor subtractor unchanged.
        0.025 * (1.0 - (dist - 3.0 * e) / (3.0 * e))
    } else {
        0.0
    }
}

/// Exact DLL 0x10079aa0 default quadratic explosion falloff: `(r^2 - d^2) / r^2`.
pub fn quadratic_splash_falloff(dist: f32, radius: f32) -> f32 {
    if radius <= 0.0 || dist >= radius {
        return 0.0;
    }
    blast_factor(WeaponClass::Rocket, dist * dist, radius)
}

// 0x10079c7f..8f retains the squared distance through the ordinary
// falloff. Only the banded uplink path takes a square root.
pub(crate) fn blast_factor(class: WeaponClass, d2: f32, radius: f32) -> f32 {
    let r2 = radius * radius;
    if radius <= 0. || d2 > r2 {
        0.
    } else if class == WeaponClass::OrbitalUplink {
        lars_banded_falloff(d2.sqrt(), radius)
    } else {
        (r2 - d2) / r2
    }
}

pub(crate) fn splash_falloff(class: WeaponClass, distance: f32, radius: f32) -> f32 {
    if class == WeaponClass::OrbitalUplink {
        lars_banded_falloff(distance, radius)
    } else {
        quadratic_splash_falloff(distance, radius)
    }
}

pub(crate) fn apply_projectile_hit(
    proj: &Projectile,
    hit_pos: Vec3,
    direct_idx: Option<usize>,
    vehicles: &mut [VehicleState],
    events: &mut Vec<SimEvent>,
    blasts: &mut Vec<BlastSource>,
) {
    // MP-2: cosmetic remote replays produce explosions/VFX only; shooter authority sends the damage packet
    if proj.cosmetic {
        return;
    }

    let owner_scripted = vehicles
        .iter()
        .any(|v| v.id == proj.owner_vehicle_id && v.script_controlled);
    let mut death_blasts = Vec::new();
    let mut hit = |veh: &mut VehicleState, raw: f32, radial: bool| {
        if let Some(index) = proj.class.blocked_by(veh) {
            deflect(veh, index, events);
            return;
        }
        // The four gun callbacks query paint after a direct body contact.
        // The simulation sweep has no mesh UV. Keep the shot axis for the
        // renderer to intersect against the unmodified car model.
        if !radial && matches!(proj.class, WeaponClass::Slug | WeaponClass::Cannon) {
            veh.dent(hit_pos, -proj.velocity);
        }
        if !radial && !proj.from_handgun && proj.class != WeaponClass::Flame {
            apply_status_at(
                proj.class,
                false,
                veh,
                events,
                Some((proj.owner_vehicle_id, owner_scripted)),
                hit_pos,
            );
        }
        let damage = if radial && owner_scripted && veh.script_controlled {
            raw * 0.4
        } else {
            raw
        };
        // Only the signed outer L.A.R.S. band reaches 0x1006dab0
        // with negative damage. Ordinary and network hits stay positive.
        let killed = if radial && proj.class == WeaponClass::OrbitalUplink && damage < 0. {
            if !veh.invincible() {
                veh.armor -= damage * veh.damage_scale;
            }
            false
        } else {
            veh.apply_actor_damage(damage, proj.id as u32)
        };
        if !radial && proj.class == WeaponClass::Flame {
            // 0x10185b32..0x10185bea applies the direct hit before type 4.
            ignite_from(veh, proj.owner_vehicle_id, None, owner_scripted, events);
        }
        if !radial && proj.from_handgun {
            // 0x1019f639 precedes the driver check at 0x1019f6f4.
            apply_weapon_status_effect(proj.class, true, veh, events);
        }
        if !radial && proj.class == WeaponClass::Cannon {
            // 0x1019f09a reads the firing transform, not the sum of
            // carrier velocity and muzzle velocity.
            let bore = proj
                .flight
                .bore()
                .unwrap_or_else(|| proj.velocity.normalize_or_zero());
            apply_impulse(veh, bore * raw.min(15_000.));
        }
        if radial {
            // 0x10079ef0 uses the unscaled falloff product, even for scripted actors.
            apply_explosion_knockback(veh, hit_pos, raw);
        }
        events.push(SimEvent::VehicleHit {
            target_id: veh.id,
            attacker_id: proj.owner_vehicle_id,
            damage,
            position: hit_pos,
            weapon_class: proj.class,
            from_handgun: proj.from_handgun,
            person: false,
        });
        if killed {
            if !veh.spec.is_bunker() {
                death_blasts.push(veh.position);
            }
            events.push(SimEvent::VehicleDestroyed {
                target_id: veh.id,
                attacker_id: Some(proj.owner_vehicle_id),
                position: veh.position,
                message: format!("{} roasted in a burning wreck!", veh.driver_name),
                on_foot: false,
            });
        }
    };

    // The impact callback runs first. Mortar, rocket and RDMS pass the
    // direct victim as the explosion exclusion, IRMS pushes NULL instead
    // (0x101b7893, 0x101c4137, 0x101c39c7, 0x101b04b7).
    if let Some(vi) = direct_idx
        && vehicles[vi].is_active()
    {
        hit(
            &mut vehicles[vi],
            proj.class.contact_damage(proj.damage),
            false,
        );
    }
    if proj.splash_radius > 0.
        && !matches!(proj.class, WeaponClass::Flame | WeaponClass::DropperPaint)
    {
        for (vi, veh) in vehicles.iter_mut().enumerate() {
            if !veh.is_active() || (Some(vi) == direct_idx && proj.class != WeaponClass::IrMissile)
            {
                continue;
            }
            let dist_sq = veh.position.distance_squared(hit_pos);
            if dist_sq <= proj.splash_radius * proj.splash_radius {
                let falloff = blast_factor(proj.class, dist_sq, proj.splash_radius);
                if falloff != 0.
                    || (proj.class == WeaponClass::OrbitalUplink && veh.spec.shields.reflect_shield)
                {
                    hit(veh, proj.damage * falloff, true);
                }
            }
        }
    }
    for pos in death_blasts {
        death_blast(pos, Some(proj.owner_vehicle_id), vehicles, events, blasts);
    }
}
