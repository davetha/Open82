mod ai;
mod bots_on_foot;
mod car_theft;
pub mod catalog;
mod cheats;
mod difficulty;
mod fence;
mod labels;
mod lamps;
mod messages;
pub mod mission;
pub mod modes;
mod parked_online;
pub use parked_online::{FIRST_PARKED_ID, MAX_PARKED, is_parked_id};
pub mod pedestrian;
mod road_route;
mod roster;
mod routes;
pub mod vehicle;
#[cfg(test)]
mod wave130;
#[cfg(test)]
mod wave142;
pub mod weapons;
pub mod world;

use glam::{Quat, Vec2, Vec3};
use i82_formats::ascii::{
    MsaLevel, SimTextTable, decode_i82_text, parse_cdf, parse_simtext, parse_vdf,
};
use i82_formats::mrm::MrmTerrain;
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};

use crate::ai::compute_bot_goal;
pub use crate::car_theft::CarLoad;
pub use crate::cheats::{RETAIL_CHEAT_CODES, match_cheat_code_suffix};
pub use crate::labels::WorldLabel;
pub use crate::mission::resolve_profanity_vo_clip;
use crate::mission::{ActorOrder, MissionAction, MissionRuntime, MissionWorldView};
pub use crate::modes::SalvageHud;
use crate::modes::{AiSkill, GameMode, ModeRuntime, ScoreRow};
pub use crate::pedestrian::PedAnimState;
use crate::pedestrian::{ControlMode, PedestrianInput, PedestrianState, RemotePedestrian};
pub use crate::roster::{CustomBotConfig, custom_teams};
#[cfg(test)]
use crate::vehicle::step_vehicle;
pub use crate::vehicle::{ChassisLocomotion, PaintDentHit};
use crate::vehicle::{
    InternalDamage, ThreatFlags, VehicleInput, VehiclePhysicsSpec, VehicleState,
    resolve_vehicle_contact,
};
use crate::weapons::{
    ActiveLaserBeam, Hazard, HazardKind, Projectile, SimEvent, TargetLockState, WeaponCatalog,
    WeaponClass, WeaponSlot,
};
use crate::world::{SimWorld, placement_rotation};

const BOT_DICE_HZ: f32 = 30.;
pub const FIXED_DT: f32 = 1.0 / 80.0;

// 0x1013ac10 builds the seed table. Recreate just the selected byte
// and apply the single biased Newton step at 0x1013ac80, shared by
// actor probes and the wheel force limiter.
fn retail_recip_sqrt(x: f64) -> f64 {
    let slot = (x.to_bits() >> 45) & 255;
    let byte = if slot == 128 {
        255
    } else {
        let bucket = f64::from_bits((0x3fe << 52) | (slot << 45));
        ((bucket.sqrt().recip().to_bits() + (0x400 << 32)) >> 44) & 255
    };
    let exponent = (0xbfc - (x.to_bits() >> 52)) >> 1;
    let seed = f64::from_bits((exponent << 52) | (byte << 44));
    seed * 0.5 * (3. - seed * seed * x) * 1.00001
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CameraMode {
    #[default]
    Chase,
    Hood,
    Interior,
    Cinematic,
    Target,
    FreeCam,
}

impl CameraMode {
    pub fn next(self) -> Self {
        match self {
            Self::Chase => Self::Hood,
            Self::Hood => Self::Interior,
            Self::Interior => Self::Target,
            Self::Target => Self::Cinematic,
            // The fly camera takes every control away, so it has its own key.
            Self::Cinematic | Self::FreeCam => Self::Chase,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Chase => "Chase",
            Self::Hood => "Hood",
            Self::Interior => "Interior",
            Self::Target => "Target",
            Self::Cinematic => "Cinematic",
            Self::FreeCam => "FreeCam",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct PlayerCommand {
    pub vehicle: VehicleInput,
    pub pedestrian: PedestrianInput,
    pub cycle_weapon: bool,
    pub cycle_special: bool,
    pub toggle_group_weapons: bool,
    pub fire_hardpoint: Option<usize>,
    /// Additional held hardpoint keys, low bit = key 1. Combined with fire_hardpoint.
    pub fire_hardpoints: u8,
    /// Host camera state for delayed reacquisition after losing a target.
    pub target_view: bool,
    /// Zero-based fitted bank for 7, 8, 9, 0 or minus.
    pub use_special_slot: Option<usize>,
    pub fire_in_car_handgun: bool,
    /// Snapped look yaw in radians, including when only primary fire is held.
    /// A side view redirects primary fire. Looking back leaves it on the car.
    pub in_car_handgun_yaw: f32,
    pub cycle_target_enemy: bool,
    pub cycle_target_friendly: bool,
    pub toggle_exit_enter: bool,
    /// The "Escape Menu" key, the only one that skips a scene (0x1000b46b).
    pub skip_scene: bool,
}

/// Actor references accepted by the extended target validator. Driver
/// IDs are simulation IDs. A trout base is distinct from its movable flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackingTarget {
    Driver(u32),
    TroutBase(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadarBlipKind {
    Enemy,
    Ally,
    EmptyCar,
    TroutBlue,
    TroutRed,
    TroutGold,
    TroutGrey,
    HotPotato,
    RaceCheckpoint,
    MissionBeacon,
}

impl RadarBlipKind {
    /// The first five are the original's palette at 0x1026d798.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::EmptyCar => [0x00, 0xbf, 0x00],
            Self::Ally | Self::TroutBlue => [0x2f, 0x2f, 0xff],
            Self::Enemy | Self::TroutRed => [0xef, 0x00, 0x00],
            Self::TroutGold => [0xef, 0xd7, 0x00],
            Self::TroutGrey => [0xaf, 0xaf, 0xaf],
            Self::HotPotato => [255, 160, 28],
            Self::RaceCheckpoint => [255, 240, 48],
            Self::MissionBeacon => [90, 255, 150],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadarBlip {
    pub vehicle_id: u32,
    /// Place on the scope, 1 at its rim.
    pub rel_x: f32,
    pub rel_z: f32,
    /// The scope draws it; the map draws whatever has a `map_uv`.
    pub on_scope: bool,
    pub map_uv: Option<[f32; 2]>,
    pub kind: RadarBlipKind,
    /// What it carries: its colour on the map.
    pub cargo: Option<RadarBlipKind>,
    /// 0x1014ea1b: a flag here gets a frame that blinks around the dot.
    pub flagged: bool,
    pub team: i32,
    pub occupied: bool,
    pub targeted: bool,
}

/// 0x100b7565: the scope reaches 300 m and spreads out what is near.
fn scope_point(rel: Vec2) -> Option<Vec2> {
    let t = rel.length() / 300.;
    (t < 1.).then(|| rel / 300. * (t * t - 3. * t + 3.))
}

fn trout_kind(team: i32) -> RadarBlipKind {
    match team {
        1 => RadarBlipKind::TroutBlue,
        2 => RadarBlipKind::TroutRed,
        3 => RadarBlipKind::TroutGold,
        _ => RadarBlipKind::TroutGrey,
    }
}

/// Separate driver switch, engine request and audible/light-bar output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SirenState {
    pub switch: bool,
    pub requested: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HudFeedKind {
    #[default]
    Status,
    Alert,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HudFeedEntry {
    pub text: String,
    #[serde(default)]
    pub kind: HudFeedKind,
    #[serde(default)]
    pub age_sec: f32,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct HudWeaponState {
    #[serde(default)]
    pub charge_frac: f32,
    #[serde(default)]
    pub usable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HudSnapshot {
    pub level_name: String,
    pub description: String,
    pub control_mode: ControlMode,
    pub vehicle_name: String,
    pub speed_mph: f32,
    pub rpm: f32,
    pub gear: i8,
    pub engine_running: bool,
    #[serde(default)]
    pub engine_state_age_sec: f32,
    /// Seconds the scope has had power: its sweep stands still without (0x1014e157).
    #[serde(default)]
    pub scope_clock: f32,
    #[serde(default)]
    pub ignition_delay: f32,
    pub skidding: bool,
    pub armor_frac: f32,
    pub internal_frac: f32,
    pub condition_frac: f32,
    #[serde(default)]
    pub max_armor: f32,
    #[serde(default)]
    pub max_internal: f32,
    pub destroyed: bool,
    #[serde(default)]
    pub respawn_pending: bool,
    /// The restored lost vehicles have no dashboard, so their driver keeps the plain HUD.
    #[serde(default)]
    pub no_cockpit: bool,
    pub internal_damage: InternalDamage,
    /// Transmission, engine, suspension, brakes: lit at this moment.
    #[serde(default)]
    pub damage_lamps: [bool; 4],
    /// Radar, heat: whether the lamp is in the bright half of its blinking.
    pub seeker_lamps: [bool; 2],
    pub threats: ThreatFlags,
    pub weapons: Vec<WeaponSlot>,
    #[serde(default)]
    pub weapon_states: Vec<HudWeaponState>,
    pub selected_weapon: usize,
    pub weapons_grouped: bool,
    pub specials: Vec<WeaponSlot>,
    #[serde(default)]
    pub special_states: Vec<HudWeaponState>,
    pub selected_special: usize,
    /// Equipped shields in loadout order: `(shldicon_idx 0..7, flash_frac 0.0..1.0)`.
    #[serde(default)]
    pub equipped_shields: Vec<(u8, f32)>,
    pub lock_state: TargetLockState,
    pub target_name: Option<String>,
    pub target_distance: Option<f32>,
    #[serde(default)]
    pub target_max_armor: f32,
    #[serde(default)]
    pub target_max_internal: f32,
    #[serde(default)]
    pub target_radius_m: f32,
    #[serde(default)]
    pub target_shielded: bool,
    pub nearby_car_prompt: Option<String>,
    pub player_radar_uv: Option<[f32; 2]>,
    pub player_yaw: f32,
    pub radar_blips: Vec<RadarBlip>,
    pub feed: Vec<String>,
    #[serde(default)]
    pub feed_entries: Vec<HudFeedEntry>,
    pub game_mode: GameMode,
    pub mode_banner: String,
    #[serde(default)]
    pub mission_objective: Option<String>,
    /// Lines of the list beside the map, and whether each is done.
    #[serde(default)]
    pub objective_rows: Vec<(String, bool)>,
    #[serde(default)]
    pub objective_rgb: [u8; 3],
    pub carrying_trout: bool,
    pub has_hot_potato: bool,
    /// What is left of the fuse and what it started at, for whoever holds the potato.
    pub potato_timer: Option<(f32, f32)>,
    pub scores: Vec<ScoreRow>,
    /// What the match is played to, 0 for no limit.
    #[serde(default)]
    pub score_limit: i32,
}

#[derive(Debug, Clone)]
pub struct CountermeasureDecoy {
    id: u64,
    pub position: Vec3,
    pub velocity: Vec3,
    pub is_flare: bool,
    pub ttl: f32,
    /// What `ttl` was at the launch.
    pub life: f32,
    acceleration: Vec3,
    chaff_age: f32,
}

impl CountermeasureDecoy {
    // The packet already carries the deployed velocity (including the flare kick).
    fn launch(position: Vec3, velocity: Vec3, is_flare: bool, rng: &mut u32) -> Self {
        let (ttl, acceleration) = if is_flare {
            // 0x10191ffb..0x10192159. Acceleration is fixed at launch.
            let roll = (vehicle::retail_draw(rng) & 0x7fff) % 1000;
            let ttl = (5. + (f64::from(roll) - 500.) * f64::from(0.002_f32)) as f32;
            let mut a = velocity * (-1. / ttl);
            a.y *= 1.5;
            (ttl, a)
        } else {
            (10., Vec3::NEG_Y * 9.8)
        };
        Self {
            position,
            velocity,
            is_flare,
            id: 0,
            ttl,
            life: ttl,
            acceleration,
            chaff_age: 0.,
        }
    }

    /// How bright a flare is (0x10192001): it lights up, burns and dies down.
    pub fn glow(&self) -> f32 {
        let gone = 1. - self.ttl / self.life;
        (gone / 0.2).min((1. - gone) / 0.3).clamp(0., 1.)
    }

    fn step(&mut self, dt: f32, world: &SimWorld, wind: Vec3) -> bool {
        if self.is_flare {
            // 0x101949a7..0x101949cc and flags 0x041a3227. No floor bit.
            self.ttl -= dt;
            if self.ttl < 0. {
                return false;
            }
            self.position += self.velocity * dt;
            self.velocity += self.acceleration * dt;
            self.position += self.acceleration * (0.5 * dt * dt);
            self.position += wind * dt;
        } else {
            // 0x101a2288..0x101a22c1 uses elapsed time, not a countdown.
            self.chaff_age += dt;
            self.ttl = 10. - self.chaff_age;
            if self.chaff_age > 10. {
                return false;
            }
            self.position += self.velocity * dt;
            // Below (not on) the ground schedules removal on the next pass.
            if world.sample_ground(self.position).height > self.position.y {
                self.chaff_age = 10.1;
                self.ttl = 10. - self.chaff_age;
            }
            self.velocity += self.acceleration * dt;
            self.acceleration.y = (f64::from(-7.3_f32) - 3. * f64::from(self.velocity.y)) as f32;
        }
        true
    }
}

// 0x10030432..0x100304b6 and 0x100308c0..0x10030a01.
// The outgoing car's effect clock is independent of spawn reservation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct RegenRequest {
    pub(crate) age: f32,
    since_send_ms: f64,
    sends: u8,
    spawn: Option<usize>,
    pub(crate) from_ped: bool,
    #[serde(default)]
    from_wreck: bool,
}

impl RegenRequest {
    fn advance(
        &mut self,
        dt: f32,
        world: &SimWorld,
        team: Option<i32>,
        living: &[(u32, Vec3)],
        rng: &mut u32,
    ) -> Option<usize> {
        self.age += dt;
        // Retail uses a double precision wall clock. Accumulate simulation
        // milliseconds so 40 fixed steps land exactly on the 500 ms boundary.
        self.since_send_ms += f64::from(dt * 1000.);
        if self.spawn.is_some_and(|i| i >= world.spawn_points.len()) {
            self.spawn = None;
            self.sends = 0;
        }
        if self.spawn.is_some() && self.since_send_ms <= 500. {
            return None;
        }
        let free = |i: usize| {
            let p = &world.spawn_points[i];
            living
                .iter()
                .all(|(_, pos)| pos.distance_squared(p.position) >= 16.)
        };
        if self.sends == 2 && self.spawn.is_some_and(|i| !free(i)) {
            // Recheck before sending the third reservation (0x10030918).
            self.spawn = None;
            self.sends = 0;
        }
        if self.spawn.is_none() {
            let n = world.spawn_points.len();
            if n == 0 {
                return None;
            }
            // A roster may use a team this arena has no markers for.
            let team = team.filter(|t| world.spawn_points.iter().any(|s| s.team == *t));
            // 0x10048079 selects a cursor, 0x10031314 advances it before testing.
            *rng = rng.wrapping_mul(214013).wrapping_add(2531011);
            let start = ((*rng >> 16) & 0x7fff) as usize + 1;
            self.spawn = (0..n)
                .map(|i| (start + i) % n)
                .find(|&i| team.is_none_or(|t| world.spawn_points[i].team == t) && free(i));
            self.spawn?;
        }
        if self.sends == 3 {
            return self.spawn;
        }
        self.sends += 1;
        self.since_send_ms = 0.;
        None
    }
}

// Reserved by the MP server. Slots keep their wire ID across host changes.
const FIRST_BOT_ID: u32 = 1000;
/// Marks a trout base in `SimSession::touched`, out of the way of every car's number.
const TOUCHED_BASE: u32 = 0x7f00_0000;
/// Seconds the cutters' loop outlasts a contact, so that it does not stutter.
const CUT_NOISE: f32 = 0.1;
const BOT_PRESETS: [&str; 7] = [
    "camstock.vdf",
    "panstock.vdf",
    "copstock.vdf",
    "fiastock.vdf",
    "delstock.vdf",
    "polstock.vdf",
    "cusstock.vdf",
];

#[derive(Serialize)]
pub struct MpBotPose<'a> {
    pub peer_id: u32,
    pub name: &'a str,
    pub team: i32,
    pub vehicle: &'a str,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub vel: [f32; 3],
    pub destroyed: bool,
    pub steer: f32,
    pub flags: u8,
    pub wheel_blown: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeking: Option<Seeking>,
    /// Seconds left on the newest MaGMA dart in this car.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub magnet: Option<f32>,
    /// The same for the newest HaVIK and CHIP darts, 0 for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub darts: Option<[f32; 2]>,
    /// See `VehicleState::wire_wheels`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wheels: Option<u8>,
    pub rpm: f32,
    pub armor: f32,
    pub health: f32,
    /// Yaw and pitch of every turret.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub turrets: Vec<[f32; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub walker: Option<BotWalker>,
}

/// A bot that left its car.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotWalker {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub vel: [f32; 3],
    pub anim: u8,
    /// The rest is for the machine that takes the bot over. Older ones do not send it.
    #[serde(default = "walker_health")]
    pub health: f32,
    #[serde(default)]
    pub roll: f32,
    #[serde(default)]
    pub airborne: bool,
    /// Where the fall counts from, and the car that threw him.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fall: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thrower: Option<u32>,
}

fn walker_health() -> f32 {
    PedestrianState::default().health
}

/// Whom a missile seeker is locking onto, and its lamp: 0 for radar, 1 for heat.
pub type Seeking = (u32, u8);

fn seeking(target: Option<u32>, seeker: Option<WeaponClass>, progress: f32) -> Option<Seeking> {
    let lamp = match seeker? {
        WeaponClass::RadarMissile => 0,
        WeaponClass::IrMissile => 1,
        _ => return None,
    };
    target.filter(|_| progress > 0.).map(|id| (id, lamp))
}

#[derive(Debug, Clone, Copy)]
struct RemotePoseTarget {
    target_pos: Vec3,
    target_rot: Quat,
    target_vel: Vec3,
    target_ang_vel: Vec3,
    age_sec: f32,
}

#[derive(Debug, Clone, Copy)]
struct RemotePedTarget {
    target_pos: Vec3,
    target_yaw: f32,
    target_vel: Vec3,
    age_sec: f32,
}

/// News of a held flame thrower come every 0.1 s.
const REMOTE_FLAME_SECONDS: f32 = 0.25;

#[derive(Clone)]
pub struct SimSession {
    pub world: SimWorld,
    regen_approaches: Vec<ai::RegenApproach>,
    pub catalog: WeaponCatalog,
    pub simtext: Option<SimTextTable>,
    pub vehicles: Vec<VehicleState>,
    pub vehicle_weapons: Vec<Vec<WeaponSlot>>,
    pub vehicle_specials: Vec<Vec<WeaponSlot>>,
    pub decoys: Vec<CountermeasureDecoy>,
    next_field_id: u64,
    next_status_id: u64,
    effects_rng: u32,
    /// Lines waiting to be spoken where no mission script runs, and the time left of this one.
    speech: std::collections::VecDeque<String>,
    speech_left: f32,
    spawn_rng: u32,
    ai_gun_rng: u32,
    routes: routes::Routes,
    weather_state: world::WeatherState,
    pub wind: Vec3,
    pub remote_vehicle_ids: Vec<u32>,
    pub(crate) arena_fence: fence::ArenaFence,
    remote_generations: std::collections::HashMap<u32, u64>,
    /// Players whose car file has not arrived, and for how long they have driven the plain car.
    stand_ins: std::collections::BTreeMap<u32, f32>,
    pub remote_smoothing_enabled: bool,
    remote_pose_targets: std::collections::HashMap<u32, RemotePoseTarget>,
    /// Another player's car this player has asked for, and until when to wait for the answer.
    wanted_car: Option<(u32, f32)>,
    promised_cars: Vec<car_theft::Promise>,
    /// Yaw and pitch of every turret of the other players' cars and bots, as they sent them.
    remote_turrets: std::collections::HashMap<u32, Vec<[f32; 2]>>,
    /// Players who have just been given a car, and until when old news of them may arrive.
    boarding_peers: std::collections::HashMap<u32, (f32, bool)>,
    remote_ped_targets: std::collections::HashMap<u32, RemotePedTarget>,
    /// What the host last told about its walking bots.
    remote_walkers: std::collections::HashMap<u32, BotWalker>,
    /// With the seconds since its owner last said so.
    remote_seeking: std::collections::HashMap<u32, (Seeking, f32)>,
    /// Flame throwers other players hold down: car, mount, time left without news.
    remote_flames: Vec<(u32, usize, f32)>,
    /// The side the driver's arm is out on and for how long it has been coming.
    window_arm: (f32, f32),
    pub remote_pedestrians: Vec<RemotePedestrian>,
    pub(crate) bots_on_foot: Vec<bots_on_foot::BotOnFoot>,
    pub bots_enabled: bool,
    pub ai_skill: AiSkill,
    damage_levels: difficulty::DamageLevels,
    /// M1: user/room requested mode preserved across arena swaps even if an interim map lacks trout zones.
    pub requested_mode: GameMode,
    /// M2: match options preserved across mode switches without arena reload.
    pub match_time_limit_min: u32,
    pub match_potato_timer_sec: u32,
    pub match_condition_limit: u32,
    pub low_gravity: bool,
    pub land_mines: bool,
    /// Lost Features weather, or `None` for the map's own.
    pub lost_weather: i82_formats::ascii::WeatherKind,
    /// New raindrops on the screen, as fractions of its size. The client takes them.
    pub screen_drops: Vec<glam::Vec2>,
    pub match_team_count: u8,
    pub mode_runtime: ModeRuntime,
    solo_cash: modes::SoloCash,
    /// The car last driven and its file, which a trip carries into the next mission.
    last_car: (u32, String),
    /// Bots roll for a shot once per drawn picture in the original (0x100f0360), not per step.
    /// Thirty a second stands in for a 1999 machine.
    bot_dice_clock: f32,
    bot_dice_due: bool,
    /// Present for the simulation step which dispatches the 30 s ticker.
    pub score_ticker: Option<String>,
    pub player_control: ControlMode,
    pub pedestrian: PedestrianState,
    // +0x2d8 on the current local input actor (PEDO or VHCL).
    interaction_delay: f32,
    pub selected_weapon: usize,
    pub selected_special: usize,
    pub weapons_grouped: bool,
    pub target_lock: TargetLockState,
    lock_seeker: Option<WeaponClass>,
    /// The order in which the target keys go through the drivers (0x102e1708).
    target_order: Vec<u32>,
    target_idle: f32,
    /// Camera host should return to chase after a failed Target View search.
    pub target_view_expired: bool,
    pub projectiles: Vec<Projectile>,
    pub hazards: Vec<Hazard>,
    /// A script killed the player on foot; the next step plays the death.
    script_death: bool,
    pub active_laser_beams: Vec<ActiveLaserBeam>,
    emitters: weapons::Emitters,
    /// Seconds the player has lain dead on foot.
    foot_dead_for: f32,
    pub events: Vec<SimEvent>,
    /// Full history, including the optional Open82 control and mode hints.
    pub feed: Vec<String>,
    // Keep a separate six-line history so helper toasts cannot displace kills
    // or captions when the host switches HUD presentation mid-match.
    classic_feed: Vec<String>,
    /// Timestamped retail feed entries `(text, kind, sim_time_posted)` for 5.0 s expiry (`NH7`).
    classic_feed_entries: Vec<(String, HudFeedKind, f32)>,
    /// The last objective shown, and when.
    mission_line: Option<(String, f32)>,
    /// How the mission ended, while that stays on the screen.
    verdict: Option<String>,
    helper_feed_entries: Vec<(String, f32)>,
    player_engine_last_state: Option<(bool, f32)>,
    damage_lamps: lamps::DamageLamps,
    seeker_lamps: lamps::ThreatLamps,
    /// Whether anybody, and whether the player, sat in each car a step ago.
    seated: std::collections::HashMap<u32, (bool, bool)>,
    alarm_tones: [bool; 2],
    pub sim_time: f32,
    special_time_residual: f64,
    /// The running scene caught the player's car in a jump: it lands with this much gas.
    scene_jump: Option<f32>,
    pub local_peer_id: Option<u32>,
    pub mp_ai_bots: u8,
    pub mp_ai_difficulty: u8,
    pub mp_is_host: bool,
    /// Melee wreck request without Weapon Fire (settings +0x39).
    pub mp_auto_respawn: bool,
    pub mission_runtime: Option<MissionRuntime>,
    /// Lost Features classic DLL cheat flags (`0x100f4053`, strictly disabled in online MP).
    pub cheat_god_mode: bool,
    pub cheat_syrup: bool,
    pub cheat_freeze_ai: bool,
    /// Retail Profanity 0 is the default.
    pub profanity_vo: bool,
    /// Lost Features only. Play the cut dive on voluntary exits above the
    /// boarding speed. Does not change the retail exit gate or momentum.
    pub bail_out_dive: bool,
    pending_cheats: cheats::PendingCheats,
    /// Network hits land between ticks. Hand their events out with the next step.
    net_events: Vec<SimEvent>,
    peer_broken: std::collections::HashSet<u32>,
    /// Where each racing bot has been about, and for how many seconds.
    race_haunts: std::collections::HashMap<u32, (Vec3, f32)>,
    /// Peers whose wreck was already shown, by the time it blew up.
    remote_wrecks: std::collections::HashMap<u32, f32>,
    /// Gentle touches of this tick, for the mission script only.
    soft_rams: Vec<(u32, u32)>,
    /// The empty cars of an arena as the map places them, with their weapons.
    map_cars: Option<Vec<parked_online::MapCar>>,
    /// The bridge falls were recorded with cautious drivers on the script paths.
    #[cfg(test)]
    pub(crate) recorded_drivers: bool,
    respawn_requested: bool,
    /// Rounds fired this tick. A beam is gone again before the client can look it up.
    pub launched: Vec<Projectile>,
    next_id: u64,
}

/// Initial placement and explicit Open82 resets allow occupied fallbacks.
/// Melee replacement instead waits for a free marker in RegenRequest.
fn pick_team_spawn(
    world: &SimWorld,
    team: i32,
    is_team_mode: bool,
    occupied_positions: &[(u32, Vec3)],
    exclude_vid: u32,
    seed: usize,
) -> (Vec3, Quat) {
    let n = world.spawn_points.len();
    if n > 0 {
        let start = seed % n;
        let find_match = |team_filter: i32, check_occ: bool| -> Option<(Vec3, Quat)> {
            for k in 0..n {
                let sp = &world.spawn_points[(start + k) % n];
                // team_filter > 0: require exact sp.team == team_filter;
                // team_filter == 0: require neutral sp.team == 0;
                // team_filter < 0: accept any spawn point.
                if team_filter >= 0 && sp.team != team_filter {
                    continue;
                }
                if check_occ
                    && occupied_positions.iter().any(|&(oid, opos)| {
                        oid != exclude_vid && opos.distance_squared(sp.position) < 4.0 * 4.0
                    })
                {
                    continue;
                }
                return Some((sp.position, sp.rotation));
            }
            None
        };
        if is_team_mode && team > 0 {
            if let Some(res) = find_match(team, true)
                .or_else(|| find_match(team, false))
                .or_else(|| find_match(0, true))
                .or_else(|| find_match(-1, true))
                .or_else(|| find_match(-1, false))
            {
                return res;
            }
        } else if let Some(res) = find_match(0, true)
            .or_else(|| find_match(-1, true))
            .or_else(|| find_match(-1, false))
        {
            return res;
        }
    }
    if let Some(us) = &world.user_spawn {
        return (us.position, us.rotation);
    }
    let h = world.terrain.sample_height(2048.0, 2048.0).unwrap_or(10.0);
    (Vec3::new(2048.0, h, 2048.0), Quat::IDENTITY)
}

#[derive(Default)]
struct CutterStrikes {
    vehicles: Vec<(usize, usize)>,
    pedestrian: Vec<usize>,
    props: Vec<(usize, u32, Vec3)>,
    /// Mission people and computer drivers on foot.
    people: Vec<(usize, u32, Vec3)>,
    blades: Vec<CuttingBlade>,
}

/// A cutter blade that is in something right now.
#[derive(Clone, Copy, Debug)]
pub struct CuttingBlade {
    pub position: Vec3,
    pub axis: Vec3,
    pub forward: Vec3,
    /// 1 on the car's left mount, -1 on the right one.
    pub side: f32,
    pub car_velocity: Vec3,
}

impl SimSession {
    /// Whether lightning lights the scene right now (0x100c9a7d).
    pub fn storm_flash(&self) -> bool {
        self.weather_state.flash
    }

    /// For the sparks. Every machine works them out itself, other players' cars included.
    pub fn cutting_blades(&self) -> Vec<CuttingBlade> {
        self.cutter_strikes().blades
    }

    // 0x101a130e..0x101a13ea traces once per blade per update, before
    // requiring any chassis overlap. A hit blocks the fallback ray even
    // when the first obstruction is scenery.
    fn cutter_strikes(&self) -> CutterStrikes {
        let mut strikes = CutterStrikes::default();
        let mut people = Vec::new();
        if self.vehicles.iter().any(|v| v.spec.has_carbide_cutters) {
            if let Some(rt) = &self.mission_runtime {
                people.extend(rt.standing_people());
            }
            let bots = self.bots_on_foot.iter().filter(|b| b.alive());
            people.extend(bots.map(|b| (b.id, &b.ped)));
        }
        for (i, car) in self.vehicles.iter().enumerate() {
            let cutting = car.cutter_hits(|from, delta| {
                let world = self.world.weapon_contact(from, from + delta, car.id);
                let mut first = world.map(|(t, _)| t);
                let mut victim = None;
                for (j, other) in self.vehicles.iter().enumerate() {
                    if i != j
                        && other.is_active()
                        && let Some(t) = other.hull_intersection(from, delta)
                        && first.is_none_or(|best| t < best)
                    {
                        first = Some(t);
                        victim = Some(j);
                    }
                }
                // One actor per blade. A separate pedestrian pass would
                // cut through solid geometry or hit two actors on one ray.
                if self.player_control == ControlMode::OnFoot
                    && self.pedestrian.health > 0.
                    && let Some(t) = self.pedestrian.cutter_entry(from, delta)
                    && first.is_none_or(|best| t < best)
                {
                    strikes.pedestrian.push(i);
                    return true;
                }
                let mut person = None;
                for &(id, ped) in &people {
                    if let Some(t) = ped.cutter_entry(from, delta)
                        && first.is_none_or(|best| t < best)
                    {
                        first = Some(t);
                        person = Some((i, id, from + delta * t));
                    }
                }
                if let Some(person) = person {
                    strikes.people.push(person);
                } else if let Some(j) = victim {
                    strikes.vehicles.push((i, j));
                } else if let Some((t, Some(id))) = world {
                    strikes.props.push((i, id, from + delta * t));
                }
                first.is_some()
            });
            strikes.blades.extend(cutting.iter().map(|&(mount, side)| {
                // Where `H_BLADE` sits in gcarbide.sbx, measured from the mount.
                let blade = mount + Vec3::new(side * 0.57, 0.01, 0.23);
                CuttingBlade {
                    position: car.position + car.rotation * blade,
                    axis: car.up(),
                    forward: car.forward(),
                    side,
                    car_velocity: car.velocity,
                }
            }));
        }
        strikes
    }

    fn resolve_vehicle_collisions(&mut self, dt: f32) -> Vec<usize> {
        // Each positional correction can push a car into another pair. Rebuild
        // contacts from the updated positions, with no retry state across ticks.
        let mut pair_collisions = Vec::new();
        let mut emitted = std::collections::HashSet::new();
        let CutterStrikes {
            vehicles: strikes,
            pedestrian,
            props,
            people,
            ..
        } = self.cutter_strikes();
        for (i, target_id, position) in people {
            self.vehicles[i].cut_noise = CUT_NOISE;
            self.events.push(SimEvent::VehicleHit {
                target_id,
                attacker_id: self.vehicles[i].id,
                damage: self.vehicles[i].contact_damage_bonus * dt,
                position,
                weapon_class: WeaponClass::ContactCutters,
                from_handgun: false,
                person: true,
            });
        }
        for (i, id, _) in props {
            // 0x101a13a1 holds the sound for as long as a blade touches, even scenery.
            self.vehicles[i].cut_noise = CUT_NOISE;
            self.world.damage_direct_prop(
                id,
                self.vehicles[i].contact_damage_bonus * dt,
                Vec3::ZERO,
                &mut self.events,
            );
        }
        for &(i, j) in &strikes {
            self.vehicles[i].cut_noise = CUT_NOISE;
            let damage = self.vehicles[i].contact_damage_bonus * dt;
            let seed = self.vehicles[j].id ^ (self.vehicles[i].id << 1);
            if self.vehicles[j].apply_actor_damage(damage, seed) {
                self.vehicles[j].crash_death = Some(Some(self.vehicles[i].id));
            }
        }
        // Four impulse passes, then at most eight position-only sweeps.
        const MAX_PASSES: usize = vehicle::IMPULSE_PASSES + 8;
        let mut pass = 0;
        let mut depth = Vec::new();
        let mut headings = Vec::new();
        let mut anchors = Vec::new();
        let count = self.vehicles.len();
        while pass < MAX_PASSES {
            // Propagate support from immovable bodies only during projection.
            // A reverse-ordered chain can advance one link per sweep.
            if pass >= vehicle::IMPULSE_PASSES && depth.is_empty() {
                depth.extend(self.vehicles.iter().map(|v| {
                    if v.cheat_stranded || v.spec.locomotion == ChassisLocomotion::TurretBunker {
                        0
                    } else {
                        usize::MAX
                    }
                }));
            }
            let mut any_overlap = false;
            for i in 0..self.vehicles.len() {
                for j in (i + 1)..self.vehicles.len() {
                    let (left, right) = self.vehicles.split_at_mut(j);
                    let (a, b) = (&mut left[i], &mut right[0]);
                    let anchor = anchors
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| anchors.get(j).copied().flatten());
                    let row = headings
                        .get(i)
                        .copied()
                        .flatten()
                        .or_else(|| headings.get(j).copied().flatten());
                    let Some(contact) = resolve_vehicle_contact(
                        a,
                        b,
                        pass,
                        depth.get(i).cmp(&depth.get(j)),
                        anchor.or(row),
                    ) else {
                        continue;
                    };
                    // A skew bunker can steer an entire chain sideways.
                    // Carry only the moving car's yaw. Pitch changes
                    // the length of its horizontal forward projection.
                    for (index, source, next) in [(j, &*a, &*b), (i, &*b, &*a)] {
                        let fixed = source.spec.locomotion == ChassisLocomotion::TurretBunker;
                        let heading = if fixed {
                            Some(source.forward())
                        } else {
                            anchor
                        };
                        if let Some(dir) = heading.filter(|dir| {
                            dir.y.abs() <= 1e-5
                                && next.forward().dot(*dir).abs() > 0.999
                                && (next.position - source.position).dot(*dir).abs()
                                    < next.spec.half_length
                        }) {
                            if anchors.is_empty() {
                                anchors.resize(count, None);
                            }
                            anchors[index] = Some(if fixed {
                                let forward = next.forward();
                                if forward.y.abs() <= 1e-5 {
                                    forward
                                } else {
                                    forward.with_y(0.).normalize_or(dir)
                                }
                            } else {
                                dir
                            });
                        }
                    }
                    // Carry the upright neighbour's heading through this
                    // solve only, including the initial impulse passes.
                    for (index, tilted, upright) in [(i, &*a, &*b), (j, &*b, &*a)] {
                        if (tilted.rotation * Vec3::X).y != 0.
                            && (upright.rotation * Vec3::X).y == 0.
                            && tilted.forward().dot(upright.forward()).abs() > 0.999
                        {
                            if headings.is_empty() {
                                headings.resize(count, None);
                            }
                            headings[index] = Some(upright.forward());
                        }
                    }
                    if !depth.is_empty() {
                        depth[i] = depth[i].min(depth[j].saturating_add(1));
                        depth[j] = depth[j].min(depth[i].saturating_add(1));
                    }
                    any_overlap = true;
                    let pair = (a.id, b.id);
                    if !pair_collisions.contains(&pair) {
                        pair_collisions.push(pair);
                    }
                    // 0x101d1303: scripts hear of a nudge too gentle to make a sound.
                    if contact.rammed && !contact.audible && self.mission_runtime.is_some() {
                        self.soft_rams.push(pair);
                    }
                    if contact.audible && emitted.insert(pair) {
                        self.events.push(SimEvent::VehicleCollision {
                            a_id: a.id,
                            b_id: b.id,
                            impact_speed: contact.impact,
                            position: contact.point,
                            structo_bumper: contact.structo_bumper,
                            damage: contact.damage,
                            carbide_cutters: strikes.contains(&(i, j)) || strikes.contains(&(j, i)),
                        });
                    }
                }
            }
            if pair_collisions.is_empty() {
                break;
            }
            // Leave two sweeps for a roof drop and the following contact
            // even when a reverse-ordered support chain uses every pass.
            if pass + 3 < MAX_PASSES && any_overlap {
                pass += 1;
                continue;
            }
            // Separation can move a roof under a leaf. A vertical drop can
            // in turn invalidate a separating axis on a tilted neighbour.
            let mut lowered = false;
            for v in &mut self.vehicles {
                if v.is_active()
                    && v.spec.locomotion == vehicle::ChassisLocomotion::Wheeled
                    && pair_collisions.iter().any(|&(a, b)| v.id == a || v.id == b)
                {
                    let y = v.position.y;
                    v.resolve_roof(&self.world);
                    lowered |= v.position.y < y;
                }
            }
            if !lowered && !any_overlap {
                break;
            }
            pass = (pass + 1).max(vehicle::IMPULSE_PASSES);
        }
        // A ray alone can play the cutter cue, but cannot transfer a potato.
        for (i, j) in strikes {
            let (a, b) = (&self.vehicles[i.min(j)], &self.vehicles[i.max(j)]);
            if emitted.insert((a.id, b.id)) {
                self.events.push(SimEvent::VehicleCollision {
                    a_id: a.id,
                    b_id: b.id,
                    impact_speed: 0.,
                    position: (a.position + b.position) * 0.5,
                    carbide_cutters: true,
                    structo_bumper: false,
                    damage: 0.,
                });
            }
        }
        for (a_id, b_id) in pair_collisions {
            self.mode_runtime.localized_collision(
                a_id,
                b_id,
                &self.vehicles,
                self.simtext.as_ref(),
                &mut self.events,
            );
        }
        pedestrian
    }

    pub fn from_arena(
        level_name: &str,
        msa: &MsaLevel,
        terrain: MrmTerrain,
        vfs: &dyn VfsProvider,
        player_vdf_override: Option<&str>,
    ) -> Self {
        Self::from_arena_with_mode(
            level_name,
            msa,
            terrain,
            vfs,
            player_vdf_override,
            GameMode::CaptureTheTrout,
            true,
        )
    }

    pub fn from_arena_with_mode(
        level_name: &str,
        msa: &MsaLevel,
        terrain: MrmTerrain,
        vfs: &dyn VfsProvider,
        player_vdf_override: Option<&str>,
        requested_mode: GameMode,
        bots_enabled: bool,
    ) -> Self {
        Self::from_arena_scripted(
            level_name,
            msa,
            terrain,
            vfs,
            player_vdf_override,
            requested_mode,
            bots_enabled,
            bots_enabled,
        )
    }

    /// `scripts` off plays a story or training map as a plain arena.
    #[allow(clippy::too_many_arguments)]
    pub fn from_arena_scripted(
        level_name: &str,
        msa: &MsaLevel,
        terrain: MrmTerrain,
        vfs: &dyn VfsProvider,
        player_vdf_override: Option<&str>,
        requested_mode: GameMode,
        bots_enabled: bool,
        scripts: bool,
    ) -> Self {
        let mut world = SimWorld::from_arena(level_name, msa, terrain, vfs);
        let catalog = WeaponCatalog::load_from_vfs(vfs);
        let simtext = vfs
            .read_bytes("simtext.txt")
            .ok()
            .and_then(|b| parse_simtext(&decode_i82_text(&b)).ok());

        let mut vehicles = Vec::new();
        let mut vehicle_weapons = Vec::new();
        let mut vehicle_specials = Vec::new();
        let mut next_vid = 1u32;

        let effective_mode =
            if requested_mode == GameMode::CaptureTheTrout && world.trout_zones.is_empty() {
                GameMode::KillFest
            } else {
                requested_mode
            };
        let is_team_mode = effective_mode == GameMode::CaptureTheTrout;
        world.set_trout_bases(is_team_mode);

        let player_team = if is_team_mode { 1 } else { 0 };
        let (player_pos, player_rot) = if is_team_mode {
            pick_team_spawn(&world, player_team, true, &[], 0, 0)
        } else {
            world
                .user_spawn
                .as_ref()
                .map(|s| (s.position, s.rotation))
                .unwrap_or_else(|| pick_team_spawn(&world, player_team, false, &[], 0, 0))
        };
        // Training tapes share courses with Race. Only the training
        // session should interpret the tape or park the player's vehicle.
        let mut mission_runtime = load_mission_runtime(
            level_name,
            msa,
            vfs,
            &catalog,
            scripts && effective_mode != GameMode::Race,
        );
        // a01, t04, t17 and t25 place a pedestrian in User_Header. The player's
        // parked chassis is a distinct Object_Header at another position.
        let parked = msa
            .user
            .as_ref()
            .filter(|user| {
                mission_runtime.is_some() && user.file.to_ascii_lowercase().ends_with(".stf")
            })
            .and_then(|_| {
                msa.objects.iter().position(|o| {
                    o.file.eq_ignore_ascii_case("user.vdf")
                        || (o.name.eq_ignore_ascii_case("USERcar")
                            && o.file.to_ascii_lowercase().ends_with(".vdf"))
                })
            });
        // Tape 1 names a specific VDF for USERcar instead of user.vdf.
        let parked_vdf = parked
            .map(|i| msa.objects[i].file.as_str())
            // t01 names the starting car (usercar.vdf) in User_Header itself.
            .or(msa
                .user
                .as_ref()
                .filter(|user| {
                    mission_runtime.is_some() && user.file.to_ascii_lowercase().ends_with(".vdf")
                })
                .map(|user| user.file.as_str()))
            .filter(|file| !file.eq_ignore_ascii_case("user.vdf"));
        let player_vdf_name = player_vdf_override.or(parked_vdf).unwrap_or("litstock.vdf");
        let (mut p_spec, mut p_wpns, mut p_specs, mut p_contact) = load_session_vehicle(
            player_vdf_name,
            vfs,
            &catalog,
            true,
            mission_runtime.is_none(),
        );
        apply_map_restrictions(
            &world.restrictions,
            &mut p_spec,
            &mut p_wpns,
            &mut p_specs,
            &mut p_contact,
        );
        // Scripted arenas use Kill Fest as a mode fallback. Keep the
        // chassis allegiance from the MSA even when USER starts on foot.
        let (car_pos, car_rot, car_team) = if let Some(i) = parked {
            let car = &msa.objects[i];
            (
                Vec3::from_array(car.position),
                placement_rotation(car),
                car.team,
            )
        } else if mission_runtime.is_some() {
            (
                player_pos,
                player_rot,
                msa.user.as_ref().map_or(player_team, |user| user.team),
            )
        } else {
            (player_pos, player_rot, player_team)
        };
        let mut p_veh = VehicleState::spawn(
            next_vid,
            car_team,
            "You",
            parked.is_none(),
            parked.is_none(),
            p_spec,
            car_pos,
            car_rot,
        );
        // USER owns a score slot even in missions that start on foot.
        p_veh.ambient = false;
        p_veh.own_build = true;
        p_veh.contact_damage_bonus = p_contact;
        let p_ground = world.sample_ground(p_veh.position);
        p_veh.position.y = p_ground.height + 0.04;
        let pedestrian = if parked.is_some() {
            // Retail starts USER at User_Header and leaves the walk to the car.
            PedestrianState {
                position: player_pos.with_y(world.sample_ground(player_pos).height),
                yaw: player_rot.to_euler(glam::EulerRot::YXZ).0,
                ..Default::default()
            }
        } else {
            PedestrianState::default()
        };
        let player_vid = p_veh.id;
        let mut solo_cash = modes::SoloCash::new(msa.user.as_ref());
        if let Some(i) = parked {
            solo_cash.place(player_vid, &msa.objects[i]);
        }
        vehicles.push(p_veh);
        vehicle_weapons.push(p_wpns);
        vehicle_specials.push(p_specs);
        next_vid += 1;

        // Clown Town already has seven SSS driver placeholders. Do not
        // count those as extra players alongside the selected AI list.
        let clown_town = mission_runtime.is_none()
            && matches!(
                world.level_name.to_ascii_lowercase().as_str(),
                "m06" | "m06.msa"
            )
            && vfs.exists("ais02.cfg");
        let mut placed_bot_idx = 0usize;
        let mut occupied_bots = 0usize;
        for (placement, obj) in msa.objects.iter().enumerate() {
            if Some(placement) == parked {
                continue;
            }
            let low = obj.file.trim().to_ascii_lowercase();
            if mission_runtime.is_some() && low.contains("bnk") {
                // A gun pays like a car (0x10052853).
                solo_cash.place(world::bunker_id(placement), obj);
            }
            // B1: never spawn static armored bunker emplacements (t14bnk01.vdf / aaebnkr1.cdf) as driving bots
            if !low.ends_with(".vdf")
                || (low == "user.vdf" && mission_runtime.is_none())
                || (clown_town
                    && low == "roygen01.vdf"
                    && obj
                        .driver
                        .as_deref()
                        .is_some_and(|d| d.eq_ignore_ascii_case("sss.stf")))
                || low.contains("bnk")
                || low.contains("bunker")
            {
                continue;
            }
            let pos = Vec3::from_array(obj.position);
            let rot = placement_rotation(obj);
            let (mut spec, mut wpns, mut specs, mut contact) = load_vehicle_spec_and_loadout(
                if low == "user.vdf" {
                    player_vdf_name
                } else {
                    &low
                },
                vfs,
                &catalog,
                false,
            );
            apply_map_restrictions(
                &world.restrictions,
                &mut spec,
                &mut wpns,
                &mut specs,
                &mut contact,
            );
            if spec.cdf_file.to_ascii_lowercase().contains("bnkr") {
                continue;
            }
            // W3: Driver: None placed vehicles (golf carts on m02, civilian cars on m03/m07/m11) spawn unoccupied!
            let has_driver = obj.driver.as_deref().is_some_and(|d| {
                let dl = d.trim().to_ascii_lowercase();
                !dl.is_empty() && dl != "none"
            });
            let team = if mission_runtime.is_some() {
                obj.team
            } else if !has_driver || !is_team_mode {
                0
            } else if obj.team > 0 {
                obj.team
            } else if placed_bot_idx.is_multiple_of(2) {
                2
            } else {
                1
            };
            if has_driver {
                placed_bot_idx += 1;
                occupied_bots += 1;
            }
            let mut veh = VehicleState::spawn(
                next_vid,
                team,
                if obj.name.is_empty() || obj.name.eq_ignore_ascii_case("untitled") {
                    spec.name.clone()
                } else {
                    obj.name.clone()
                },
                has_driver,
                false,
                spec,
                pos,
                rot,
            );
            solo_cash.place(next_vid, obj);
            veh.mission_driver = obj.driver_id.clone();
            veh.contact_damage_bonus = contact;
            let g = world.sample_ground(veh.position);
            veh.position.y = g.height + 0.04;
            vehicles.push(veh);
            vehicle_weapons.push(wpns);
            vehicle_specials.push(specs);
            next_vid += 1;
        }

        // Spawn retail arena roster bots when the arena has no driven placed cars (m10, m02, etc.)
        if occupied_bots == 0 {
            let retail_roster = roster::load(&world.level_name, vfs);
            let starting = if retail_roster.is_empty() || mission_runtime.is_some() {
                3
            } else {
                retail_roster
                    .iter()
                    .filter(|r| r.active)
                    .count()
                    .min(BOT_PRESETS.len())
            };
            let mut extra_spawns: Vec<_> = world
                .spawn_points
                .iter()
                .filter(|s| s.position.distance(player_pos) > 25.0)
                .collect();
            extra_spawns.sort_by_key(|s| s.team != 0);
            extra_spawns.truncate(starting);
            for (idx, sp) in extra_spawns.into_iter().enumerate() {
                let (mut spec, mut wpns, mut specs, mut contact) = load_session_vehicle(
                    roster::vehicle(retail_roster.get(idx), idx),
                    vfs,
                    &catalog,
                    retail_roster.get(idx).is_none_or(|d| d.vdf.is_none()),
                    mission_runtime.is_none(),
                );
                apply_map_restrictions(
                    &world.restrictions,
                    &mut spec,
                    &mut wpns,
                    &mut specs,
                    &mut contact,
                );
                let team = if !is_team_mode {
                    0
                } else {
                    // Fill the smaller side; the first bot is an opponent.
                    let on = |t| {
                        vehicles
                            .iter()
                            .filter(|v| v.occupied && v.team == t)
                            .count()
                    };
                    if on(1) < on(2) { 1 } else { 2 }
                };
                let driver = retail_roster.get(idx);
                let team = driver.filter(|d| d.team > 0).map_or(team, |d| d.team);
                // Everybody starts at their own base.
                let (start, rotation) = if is_team_mode {
                    let taken: Vec<_> = vehicles.iter().map(|v| (v.id, v.position)).collect();
                    pick_team_spawn(&world, team, true, &taken, next_vid, idx + 1)
                } else {
                    (sp.position, sp.rotation)
                };
                let bot_name = driver.map(|r| r.name.clone()).unwrap_or_else(|| {
                    if team == 1 {
                        format!("Wingman {}", idx + 1)
                    } else {
                        format!("Creeper {}", idx + 1)
                    }
                });
                let mut veh = VehicleState::spawn(
                    next_vid, team, bot_name, true, false, spec, start, rotation,
                );
                veh.bot_aggression = driver.and_then(|r| r.aggression);
                veh.contact_damage_bonus = contact;
                let g = world.sample_ground(veh.position);
                veh.position.y = g.height + 0.04;
                vehicles.push(veh);
                vehicle_weapons.push(wpns);
                vehicle_specials.push(specs);
                next_vid += 1;
            }
        }

        let mode_runtime = ModeRuntime::new(effective_mode, &world, &vehicles);
        if let Some(rt) = &mut mission_runtime {
            let chassis = parked.map(|i| &msa.objects[i]).or(msa.user.as_ref());
            if let Some(table) = &simtext {
                for (label, id) in rt.result_labels.iter_mut().zip([80, 82]) {
                    if let Some(value) = table.entries.get(&id) {
                        label.clone_from(value);
                    }
                }
            }
            rt.bind_regen_paths(msa, &world);
            rt.bind_vehicles(&mut vehicles, chassis.map_or("USERcar", |o| &o.name));
        }

        Self {
            regen_approaches: ai::RegenApproach::from_arena(msa, &world),
            world,
            catalog,
            simtext,
            vehicles,
            vehicle_weapons,
            vehicle_specials,
            decoys: Vec::new(),
            next_field_id: 1,
            next_status_id: 1,
            effects_rng: vehicle::RETAIL_SEED,
            speech: Default::default(),
            speech_left: 0.,
            spawn_rng: 1,
            ai_gun_rng: 1,
            routes: Default::default(),
            weather_state: Default::default(),
            wind: Vec3::ZERO,
            remote_vehicle_ids: Vec::new(),
            arena_fence: Default::default(),
            remote_generations: Default::default(),
            stand_ins: Default::default(),
            remote_smoothing_enabled: false,
            remote_pose_targets: Default::default(),
            wanted_car: None,
            promised_cars: Vec::new(),
            remote_turrets: Default::default(),
            boarding_peers: Default::default(),
            remote_ped_targets: Default::default(),
            remote_walkers: Default::default(),
            remote_seeking: Default::default(),
            remote_flames: Vec::new(),
            window_arm: (0.0, 0.0),
            remote_pedestrians: Vec::new(),
            bots_on_foot: Vec::new(),
            bots_enabled,
            ai_skill: AiSkill::Medium,
            damage_levels: difficulty::DamageLevels::load(vfs),
            requested_mode,
            match_time_limit_min: 0,
            match_potato_timer_sec: 60,
            match_condition_limit: 0,
            low_gravity: false,
            land_mines: false,
            lost_weather: Default::default(),
            screen_drops: Vec::new(),
            match_team_count: 0,
            mode_runtime,
            solo_cash,
            last_car: Default::default(),
            bot_dice_clock: 1.,
            bot_dice_due: true,
            score_ticker: None,
            player_control: if parked.is_some() {
                ControlMode::OnFoot
            } else {
                ControlMode::InVehicle(player_vid)
            },
            pedestrian,
            interaction_delay: 0.,
            selected_weapon: 0,
            selected_special: 0,
            weapons_grouped: true,
            lock_seeker: None,
            target_order: Vec::new(),
            target_idle: 0.,
            target_view_expired: false,
            target_lock: TargetLockState::default(),
            projectiles: Vec::new(),
            hazards: Vec::new(),
            script_death: false,
            active_laser_beams: Vec::new(),
            emitters: weapons::Emitters::default(),
            foot_dead_for: 0.,
            events: Vec::new(),
            classic_feed: Vec::new(),
            classic_feed_entries: Vec::new(),
            mission_line: None,
            verdict: None,
            helper_feed_entries: Vec::new(),
            player_engine_last_state: None,
            damage_lamps: Default::default(),
            seeker_lamps: Default::default(),
            seated: Default::default(),
            alarm_tones: [false; 2],
            feed: vec![format!(
                "Entered {} - \"{}\" [{}]",
                level_name,
                msa.world.mission_description,
                effective_mode.label()
            )],
            sim_time: 0.0,
            special_time_residual: 0.,
            local_peer_id: None,
            mp_ai_bots: 0,
            mp_ai_difficulty: 1,
            mp_is_host: false,
            mp_auto_respawn: false,
            mission_runtime,
            cheat_god_mode: false,
            cheat_syrup: false,
            scene_jump: None,
            profanity_vo: false,
            bail_out_dive: false,
            pending_cheats: Default::default(),
            net_events: Vec::new(),
            peer_broken: Default::default(),
            race_haunts: Default::default(),
            launched: Vec::new(),
            remote_wrecks: Default::default(),
            soft_rams: Vec::new(),
            map_cars: None,
            #[cfg(test)]
            recorded_drivers: false,
            respawn_requested: false,
            cheat_freeze_ai: false,
            next_id: 1,
        }
    }

    /// Host exit from an unfinished standalone mission (0x100f1888).
    /// A locked verdict cannot be replaced by a later exit.
    pub fn end_mission_incomplete(&mut self) -> bool {
        self.local_peer_id.is_none() && self.finish_mission_now(false)
    }

    fn finish_mission_now(&mut self, auto_win: bool) -> bool {
        if !self
            .mission_runtime
            .as_mut()
            .is_some_and(|rt| rt.lock_result(self.sim_time, auto_win))
        {
            return false;
        }
        let (id, fallback) = if auto_win {
            (83, "Cheater!")
        } else {
            (81, "Mission Incomplete")
        };
        let text = self
            .simtext
            .as_ref()
            .and_then(|t| t.entries.get(&id))
            .cloned()
            .unwrap_or_else(|| fallback.into());
        self.push_feed(text.clone());
        self.events.push(SimEvent::MissionResult {
            succeeded: auto_win,
            quip: Some(text),
        });
        true
    }

    /// MSA placement, world yaw in radians and destruction state for each Trip bunker.
    /// Where the guns of each bunker point, sideways and up, and whether it is a wreck.
    pub fn bunker_visual_states(&self) -> Vec<(u32, [f32; 2], bool)> {
        self.mission_runtime
            .as_ref()
            .map_or_else(Vec::new, MissionRuntime::bunker_visual_states)
    }

    pub fn active_mission_objective(&self) -> Option<String> {
        self.mission_runtime
            .as_ref()
            .and_then(MissionRuntime::active_objective_text)
    }

    pub fn active_mission_beacon(&self) -> Option<Vec3> {
        self.mission_runtime
            .as_ref()
            .and_then(MissionRuntime::active_beacon)
    }

    pub fn set_game_mode(&mut self, mode: GameMode) {
        // M1: remember requested_mode so an arena switch evaluates CTT against the NEW arena
        self.requested_mode = mode;
        let effective = if mode == GameMode::CaptureTheTrout && self.world.trout_zones.is_empty() {
            GameMode::KillFest
        } else {
            mode
        };
        // B2 + M1: keep teams balanced in CTT (1/2), Team Kill Fest or Race (1..=team_count), and FFA-hostile (0) otherwise
        if self.mission_runtime.is_none()
            && self.local_peer_id.is_none()
            && self.remote_vehicle_ids.is_empty()
        {
            let team_n = if effective == GameMode::CaptureTheTrout {
                2usize
            } else if effective.has_team_choice() && self.match_team_count >= 2 {
                (self.match_team_count as usize).clamp(2, 4)
            } else {
                0usize
            };
            let mut bot_i = 0usize;
            for v in &mut self.vehicles {
                if team_n >= 2 {
                    if v.is_player {
                        v.team = 1;
                    } else if !v.occupied {
                        v.team = 0;
                    } else {
                        v.team = ((bot_i + 1) % team_n) as i32 + 1;
                        bot_i += 1;
                    }
                } else {
                    v.team = 0;
                }
            }
        }
        self.world
            .set_trout_bases(effective == GameMode::CaptureTheTrout);
        self.mode_runtime = ModeRuntime::new(effective, &self.world, &self.vehicles);
        self.routes = Default::default();
        self.solo_cash.reset_score();
        self.score_ticker = None;
        // M2: re-apply persisted match options so mode changes never drop time/potato/condition limits
        self.apply_persisted_match_options();
        if self.mission_runtime.is_none() {
            self.balance_mp_bots();
        }
        self.push_helper(format!("Mode switched to {}", effective.label()));
    }

    fn apply_persisted_match_options(&mut self) {
        self.mode_runtime.time_limit_sec = (self.match_time_limit_min as f32) * 60.0;
        if let Some(hp) = self.mode_runtime.potato.as_mut()
            && self.match_potato_timer_sec >= 10
        {
            hp.max_timer = self.match_potato_timer_sec as f32;
            // The first bomb is handed out before the room's fuse length is known.
            hp.timer = if self.mode_runtime.match_time < 1. {
                hp.max_timer
            } else {
                hp.timer.min(hp.max_timer)
            };
        }
        self.mode_runtime.condition_limit = self.match_condition_limit;
        self.mode_runtime.team_count =
            if self.mode_runtime.mode.has_team_choice() && self.match_team_count >= 2 {
                self.match_team_count.clamp(2, 4)
            } else {
                0
            };
        if let Some(race) = self.mode_runtime.race.as_mut() {
            race.total_laps = self.match_condition_limit;
        }
    }

    pub fn set_player_vehicle(&mut self, vdf_file: &str, vfs: &dyn VfsProvider) {
        let normalized = if vdf_file.to_ascii_lowercase().ends_with(".vdf") {
            vdf_file.trim().to_ascii_lowercase()
        } else {
            format!("{}.vdf", vdf_file.trim().to_ascii_lowercase())
        };
        let (mut spec, mut wpns, mut specs, mut contact) = load_session_vehicle(
            &normalized,
            vfs,
            &self.catalog,
            true,
            self.mission_runtime.is_none() && self.local_peer_id.is_none(),
        );
        apply_map_restrictions(
            &self.world.restrictions,
            &mut spec,
            &mut wpns,
            &mut specs,
            &mut contact,
        );
        if let Some(pidx) = self.player_vehicle_index() {
            let pos = self.vehicles[pidx].position;
            let rot = self.vehicles[pidx].rotation;
            let name = spec.name.clone();
            self.vehicles[pidx].spec = spec;
            self.vehicles[pidx].own_build = true;
            self.vehicles[pidx].contact_damage_bonus = contact;
            self.vehicles[pidx].reset_at(pos, rot);
            self.vehicles[pidx].reset_siren();
            self.vehicle_weapons[pidx] = wpns;
            self.vehicle_specials[pidx] = specs;
            self.vehicles[pidx].special_banks = Default::default();
            self.vehicles[pidx].weapon_selection = Default::default();
            self.weapons_grouped = true;
            self.selected_weapon = 0;
            self.selected_special = 0;
            if let Some(row) = self
                .mode_runtime
                .scores
                .iter_mut()
                .find(|r| r.vehicle_id == self.vehicles[pidx].id)
            {
                row.vehicle_name = name.clone();
            }
            self.push_helper(format!("Switched vehicle to {name}"));
        }
    }

    pub fn set_player_custom_vdf(&mut self, vdf_text: &str, vfs: &dyn VfsProvider) -> bool {
        let Ok(mut vdf) = parse_vdf(vdf_text) else {
            return false;
        };
        let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.to_ascii_lowercase()
        } else {
            format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
        };
        let Ok(cdf_bytes) = vfs.read_bytes(&cdf_file) else {
            return false;
        };
        let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes)) else {
            return false;
        };
        let sbx_model = cdf.entity.geometry_files.first().and_then(|geom| {
            let low = geom.trim().to_ascii_lowercase();
            let sbx_name = if let Some(stem) = low.strip_suffix(".six") {
                format!("{stem}.sbx")
            } else if low.ends_with(".sbx") {
                low.clone()
            } else {
                format!("{low}.sbx")
            };
            vfs.read_bytes(&sbx_name)
                .or_else(|_| vfs.read_bytes(&low))
                .ok()
                .and_then(|b| i82_formats::sbx::SbxModel::parse(&b).ok())
        });
        let arena = self.mission_runtime.is_none() && self.local_peer_id.is_none();
        if arena {
            limit_arena_shields(&mut vdf);
        }
        let vdf_tag = format!(
            "custom_{}.vdf",
            vdf.variant_name.trim().to_ascii_lowercase()
        );
        let mut spec = VehiclePhysicsSpec::from_vdf_cdf_sbx(
            &vdf_tag,
            &vdf,
            &cdf_file,
            &cdf,
            sbx_model.as_ref(),
        );
        let (mut wpns, mut specs, mut contact) =
            self.catalog.build_session_loadout(&vdf, false, arena);
        number_first_mounts(&spec, &mut wpns);
        apply_map_restrictions(
            &self.world.restrictions,
            &mut spec,
            &mut wpns,
            &mut specs,
            &mut contact,
        );
        // Some missions start on foot beside the player's parked car.
        let parked = (self.mission_runtime.is_some() && self.player_control == ControlMode::OnFoot)
            .then(|| self.vehicles.iter().position(|v| v.id == 1))
            .flatten();
        if let Some(pidx) = self.player_vehicle_index().or(parked) {
            let pos = self.vehicles[pidx].position;
            let rot = self.vehicles[pidx].rotation;
            let name = format!("{} ({})", spec.name, vdf.variant_name);
            self.vehicles[pidx].spec = spec;
            self.vehicles[pidx].own_build = true;
            self.vehicles[pidx].contact_damage_bonus = contact;
            self.vehicles[pidx].reset_at(pos, rot);
            self.vehicles[pidx].reset_siren();
            self.vehicle_weapons[pidx] = wpns;
            self.vehicle_specials[pidx] = specs;
            self.vehicles[pidx].special_banks = Default::default();
            self.vehicles[pidx].weapon_selection = Default::default();
            self.weapons_grouped = true;
            self.selected_weapon = 0;
            self.selected_special = 0;
            if let Some(row) = self
                .mode_runtime
                .scores
                .iter_mut()
                .find(|r| r.vehicle_id == self.vehicles[pidx].id)
            {
                // Like every other row, without the variant.
                row.vehicle_name.clone_from(&self.vehicles[pidx].spec.name);
            }
            if self.mission_runtime.is_none() {
                self.push_helper(format!("Equipped custom {name}"));
            }
            return true;
        }
        false
    }

    pub fn toggle_player_headlights(&mut self) -> bool {
        if let Some(pidx) = self.player_vehicle_index() {
            let on = !self.vehicles[pidx].headlights_on;
            self.vehicles[pidx].headlights_on = on;
            self.push_helper(if on {
                "Headlights ON".to_string()
            } else {
                "Headlights OFF".to_string()
            });
            return on;
        }
        if self.player_control == ControlMode::OnFoot && self.pedestrian.health > 0. {
            self.pedestrian.light_on = !self.pedestrian.light_on;
            return self.pedestrian.light_on;
        }
        false
    }

    /// Call right after the switch was turned. A running engine lights the lamps without a click.
    pub fn click_dead_light_switch(&mut self) {
        let Some(car) = self.player_vehicle_index().map(|i| &self.vehicles[i]) else {
            return;
        };
        if !car.destroyed && !car.engine_powered() {
            let position = car.position;
            self.pending_cheats.events.push(SimEvent::GateSound {
                sound: "bswitchn.wav".to_string(),
                position,
            });
        }
    }

    pub fn set_ai_skill(&mut self, skill: AiSkill) {
        self.ai_skill = skill;
    }

    /// 0x100312d0: a game against the computer starts everyone on any free marker, like a new car
    /// later on. Races keep their grid and missions their places.
    pub fn shuffle_starts(&mut self, seed: u32) {
        // 0x100f03c2: the clock also sets what the computer drivers will roll.
        self.ai_gun_rng = seed;
        // And where the dead come back (0x100f03b7), online too.
        self.spawn_rng = seed;
        if self.mission_runtime.is_some()
            || self.local_peer_id.is_some()
            || self.mode_runtime.mode == GameMode::Race
        {
            return;
        }
        let sides = self.mode_runtime.mode == GameMode::CaptureTheTrout;
        let parked = self.vehicles.iter().filter(|v| !v.occupied);
        let mut taken: Vec<_> = parked.map(|v| (v.id, v.position)).collect();
        for car in self.vehicles.iter_mut().filter(|v| v.occupied) {
            let team = if sides { car.team } else { 0 };
            let mut request = RegenRequest::default();
            request.advance(0., &self.world, Some(team), &taken, &mut self.spawn_rng);
            if let Some(i) = request.spawn {
                let marker = &self.world.spawn_points[i];
                let floor = self.world.sample_ground(marker.position).height;
                car.reset_at(marker.position.with_y(floor + 0.04), marker.rotation);
            }
            taken.push((car.id, car.position));
        }
    }

    pub fn set_solo_bot_count(&mut self, desired_bots: usize, vfs: &dyn VfsProvider) {
        self.configure_solo_bots(desired_bots, None, vfs);
    }

    /// Replace the solo arena lineup in slot order, leaving parked cars alone.
    /// Up to seven bots are used. Aggression above row 4 selects Very Hard.
    /// An empty lineup disables bots. Trips and network sessions ignore it.
    pub fn set_custom_ai_roster(&mut self, bots: &[CustomBotConfig], vfs: &dyn VfsProvider) {
        if self.mission_runtime.is_some()
            || self.local_peer_id.is_some()
            || !self.remote_vehicle_ids.is_empty()
        {
            return;
        }
        let bots = &bots[..bots.len().min(BOT_PRESETS.len())];
        let teams = custom_teams(self.mode_runtime.mode, bots);
        let last = teams.iter().max().map_or(0, |&t| t as u8);
        if last > 0 && self.mode_runtime.mode.has_team_choice() {
            // Puts the player on Blue as well.
            self.set_team_count(last.max(self.match_team_count).max(2));
        }
        let mut drivers: Vec<_> = bots.iter().map(roster::Driver::from).collect();
        for (driver, team) in drivers.iter_mut().zip(teams) {
            driver.team = team;
        }
        self.configure_solo_bots(drivers.len(), Some(&drivers), vfs);
    }

    fn configure_solo_bots(
        &mut self,
        desired_bots: usize,
        custom: Option<&[roster::Driver]>,
        vfs: &dyn VfsProvider,
    ) {
        if self.local_peer_id.is_some() || !self.remote_vehicle_ids.is_empty() {
            return;
        }
        let target = desired_bots.min(BOT_PRESETS.len());
        self.bots_enabled = target > 0;
        let current_bots: Vec<usize> = self
            .vehicles
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.is_player && v.occupied)
            .map(|(i, _)| i)
            .collect();
        if let Some(drivers) = custom {
            for (slot, (&idx, driver)) in current_bots.iter().zip(drivers).enumerate() {
                self.update_solo_driver(idx, slot, driver, vfs);
            }
        }
        if current_bots.len() > target {
            let remove_count = current_bots.len() - target;
            for &idx in current_bots.iter().rev().take(remove_count) {
                let vid = self.vehicles[idx].id;
                if custom.is_some() {
                    self.mode_runtime.remove_objective_holder(
                        vid,
                        Some(self.vehicles[idx].objective_position()),
                    );
                    if self.target_lock.targeted_vehicle_id == Some(vid) {
                        self.target_lock = TargetLockState::default();
                    }
                }
                self.solo_cash.forget(vid);
                self.vehicles.remove(idx);
                self.vehicle_weapons.remove(idx);
                self.vehicle_specials.remove(idx);
                self.mode_runtime.scores.retain(|r| r.vehicle_id != vid);
                self.mode_runtime.penalties.remove(&vid);
            }
            if target == 0 {
                self.mode_runtime.redeal_potato();
            }
            return;
        }
        if current_bots.len() < target {
            let need = target - current_bots.len();
            let retail_roster;
            let drivers = if let Some(drivers) = custom {
                drivers
            } else {
                retail_roster = roster::load(&self.world.level_name, vfs);
                &retail_roster
            };
            let is_team_mode = self.mode_runtime.mode == GameMode::CaptureTheTrout;
            let p_pos = self.player_position();
            let base_vid = self.vehicles.iter().map(|v| v.id).max().unwrap_or(1) + 1;
            let mut spawns: Vec<_> = self
                .world
                .spawn_points
                .iter()
                .filter(|s| s.position.distance(p_pos) > 18.0)
                .collect();
            spawns.sort_by_key(|s| s.team != 0);
            for i in 0..need {
                let vid = base_vid + i as u32;
                let idx = current_bots.len() + i;
                let (mut pos, mut rot) = spawns
                    .get(idx % spawns.len().max(1))
                    .map(|s| (s.position, s.rotation))
                    .unwrap_or_else(|| {
                        let a = (idx as f32) * 1.1;
                        (
                            p_pos + Vec3::new(a.cos() * 45.0, 0.0, a.sin() * 45.0),
                            Quat::IDENTITY,
                        )
                    });
                pos.y = self.world.sample_ground(pos).height + 0.04;
                let driver = drivers.get(idx);
                let (spec, wpns, specs, contact) = self.bot_loadout(idx, driver, vfs);
                let team = if !is_team_mode {
                    0
                } else if idx.is_multiple_of(2) {
                    2
                } else {
                    1
                };
                let team = driver
                    .filter(|d| custom.is_some() || d.team > 0)
                    .map_or(team, |d| d.team);
                if is_team_mode {
                    let taken: Vec<_> = self.vehicles.iter().map(|v| (v.id, v.position)).collect();
                    (pos, rot) = pick_team_spawn(&self.world, team, true, &taken, vid, idx + 1);
                    pos.y = self.world.sample_ground(pos).height + 0.04;
                }
                let bot_name = driver
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| format!("Driver {}", idx + 1));
                let mut veh = VehicleState::spawn(vid, team, bot_name, true, false, spec, pos, rot);
                veh.bot_aggression = driver.and_then(|r| r.aggression);
                veh.contact_damage_bonus = contact;
                self.mode_runtime.ensure_score_row(&veh);
                self.vehicles.push(veh);
                self.vehicle_weapons.push(wpns);
                self.vehicle_specials.push(specs);
            }
        }
    }

    fn update_solo_driver(
        &mut self,
        idx: usize,
        slot: usize,
        driver: &roster::Driver,
        vfs: &dyn VfsProvider,
    ) {
        let car = &self.vehicles[idx];
        if car.team != driver.team {
            self.mode_runtime
                .remove_objective_holder(car.id, Some(car.objective_position()));
        }
        // Keep the slot ID, pose and score when swapping chassis. Editing a
        // driver alone must not repair the car or replenish its ammunition.
        if driver.vdf.as_deref() != Some(car.spec.vdf_file.as_str()) {
            let (spec, weapons, specials, contact) = self.bot_loadout(slot, Some(driver), vfs);
            let mut replacement = VehicleState::spawn(
                car.id,
                driver.team,
                driver.name.clone(),
                true,
                false,
                spec,
                car.position,
                car.rotation,
            );
            replacement.bot_aggression = driver.aggression;
            replacement.contact_damage_bonus = contact;
            self.vehicles[idx] = replacement;
            self.vehicle_weapons[idx] = weapons;
            self.vehicle_specials[idx] = specials;
        } else if car.team != driver.team
            || car.bot_aggression != driver.aggression
            || car.driver_name != driver.name
        {
            let car = &mut self.vehicles[idx];
            car.bind_driver(false, None);
            car.team = driver.team;
            car.driver_name.clone_from(&driver.name);
            car.bot_aggression = driver.aggression;
        } else {
            return;
        }
        let car = &self.vehicles[idx];
        self.mode_runtime.ensure_score_row(car);
        if let Some(row) = self
            .mode_runtime
            .scores
            .iter_mut()
            .find(|r| r.vehicle_id == car.id)
        {
            row.player_name.clone_from(&car.driver_name);
            row.vehicle_name.clone_from(&car.spec.name);
            row.team = car.team;
        }
    }

    fn bot_loadout(
        &self,
        slot: usize,
        driver: Option<&roster::Driver>,
        vfs: &dyn VfsProvider,
    ) -> (VehiclePhysicsSpec, Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
        let solo = self.mission_runtime.is_none() && self.local_peer_id.is_none();
        let load = |armed| {
            let car = roster::vehicle(driver, slot);
            load_session_vehicle(car, vfs, &self.catalog, armed, solo)
        };
        let (mut spec, mut weapons, mut specials, mut contact) =
            load(driver.is_none_or(|d| d.vdf.is_none()));
        // A car of the player's choice comes bare from the factory.
        if solo && weapons.is_empty() && specials.is_empty() {
            (spec, weapons, specials, contact) = load(true);
        }
        apply_map_restrictions(
            &self.world.restrictions,
            &mut spec,
            &mut weapons,
            &mut specials,
            &mut contact,
        );
        (spec, weapons, specials, contact)
    }

    /// Names the local player's car, as other players already see it.
    pub fn set_local_driver_name(&mut self, name: &str) {
        for car in self.vehicles.iter_mut().filter(|v| v.is_player) {
            car.driver_name = name.trim().to_string();
            let id = car.id;
            let rows = &mut self.mode_runtime.scores;
            if let Some(row) = rows.iter_mut().find(|r| r.vehicle_id == id) {
                row.player_name.clone_from(&car.driver_name);
            }
        }
    }

    pub fn set_local_peer_id(&mut self, peer_id: Option<u32>) {
        let next = peer_id.filter(|&id| id > 0);
        if next == self.local_peer_id {
            return;
        }
        if self.local_peer_id.is_some() {
            self.remove_mp_slots_from(0);
            self.drop_parked_cars(|_| true);
        }
        if next.is_none() {
            // Nobody will move these cars again, and they would keep the solo bots away.
            let mut gone = self.remote_vehicle_ids.clone();
            gone.extend(self.remote_pedestrians.iter().map(|p| p.peer_id));
            for id in gone {
                self.remove_remote_vehicle(id);
            }
        }
        for car in &mut self.vehicles {
            if car.regen.take().is_some() {
                car.mission_hidden = false;
            }
            car.on_regen_pad = false;
        }
        self.local_peer_id = next;
        self.mp_ai_bots = 0;
        self.mp_ai_difficulty = 1;
        self.mp_is_host = false;
        if next.is_some() {
            self.cheat_syrup = false;
            self.cheat_freeze_ai = false;
            self.cheat_god_mode = false;
            self.pending_cheats = Default::default();
            for v in &mut self.vehicles {
                v.cheat_invincible = false;
                v.cheat_stranded = false;
            }
            if let Some(rt) = &mut self.mission_runtime {
                rt.freeze_actors = false;
                rt.protect_teammates(None);
            }
            self.strip_solo_bots();
        }
    }

    fn remove_mp_slots_from(&mut self, first: u8) {
        for slot in first..self.mp_ai_bots {
            let id = FIRST_BOT_ID + u32::from(slot);
            // Share disconnect cleanup for carried objectives, score rows and parallel loadout arrays.
            self.remove_remote_vehicle(id);
            if self.target_lock.targeted_vehicle_id == Some(id) {
                self.target_lock = TargetLockState::default();
            }
        }
    }

    pub fn is_host_bot(&self, id: u32) -> bool {
        self.mp_is_host
            && (parked_online::is_parked_id(id)
                || (FIRST_BOT_ID..FIRST_BOT_ID + u32::from(self.mp_ai_bots)).contains(&id))
    }

    pub fn set_mp_ai_config(
        &mut self,
        bots: u8,
        difficulty: u8,
        is_host: bool,
        vfs: &dyn VfsProvider,
    ) {
        if self.local_peer_id.is_none() {
            return;
        }
        if is_host && !self.mp_is_host {
            self.adopt_parked_cars();
        } else if self.mp_is_host && !is_host {
            self.drop_parked_cars(|_| true);
        }
        let count = bots.min(BOT_PRESETS.len() as u8);
        self.remove_mp_slots_from(if self.mp_is_host && !is_host {
            0
        } else {
            count
        });
        self.mp_ai_bots = count;
        self.mp_ai_difficulty = difficulty.min(2);
        self.mp_is_host = is_host;
        if !is_host || count == 0 {
            return;
        }
        self.ai_skill = AiSkill::from_u8(self.mp_ai_difficulty);
        let mut roster = None;
        for slot in 0..usize::from(count) {
            let id = FIRST_BOT_ID + slot as u32;
            if let Some(idx) = self.vehicles.iter().position(|v| v.id == id) {
                if self.remote_vehicle_ids.contains(&id) {
                    // Promote the previous host's shadow in place. Keep its position, velocity,
                    // score and any carried objective, but restore a drivable local loadout.
                    self.remote_vehicle_ids.retain(|&remote| remote != id);
                    self.remote_generations.remove(&id);
                    self.remote_turrets.remove(&id);
                    self.stand_ins.remove(&id);
                    let driver = roster
                        .get_or_insert_with(|| roster::load(&self.world.level_name, vfs))
                        .get(slot);
                    let (spec, weapons, specials, contact) = self.bot_loadout(slot, driver, vfs);
                    let v = &mut self.vehicles[idx];
                    v.bot_aggression = driver.and_then(|r| r.aggression);
                    v.engine_running = !v.destroyed;
                    // A bot that took another car on the way keeps it, once that car is loaded.
                    if spec.vdf_file.eq_ignore_ascii_case(&v.spec.vdf_file)
                        || v.spec.cdf_file == "peer.cdf"
                    {
                        v.spec = spec;
                        v.contact_damage_bonus = contact;
                        self.vehicle_weapons[idx] = weapons;
                        self.vehicle_specials[idx] = specials;
                    }
                    self.adopt_walking_bot(idx);
                }
                continue;
            }
            let roster = roster.get_or_insert_with(|| roster::load(&self.world.level_name, vfs));
            let driver = roster.get(slot);
            let name = driver
                .map(|r| r.name.clone())
                .unwrap_or_else(|| format!("Driver {}", slot + 1));
            let (spec, weapons, specials, contact) = self.bot_loadout(slot, driver, vfs);
            let team = self.mp_bot_team(id);
            let occupied: Vec<_> = self.vehicles.iter().map(|v| (v.id, v.position)).collect();
            let (mut pos, rot) = {
                // The first markers are for the people, see `place_for_match`.
                {
                    let bases = self.mode_runtime.mode == GameMode::CaptureTheTrout;
                    pick_team_spawn(&self.world, team, bases, &occupied, id, slot + 8)
                }
            };
            if occupied.iter().any(|(_, p)| p.distance_squared(pos) < 16.0)
                || self.world.spawn_points.is_empty()
            {
                let angle = slot as f32 * std::f32::consts::TAU / BOT_PRESETS.len() as f32;
                pos = self.player_position() + Vec3::new(angle.cos(), 0.0, angle.sin()) * 45.0;
            }
            pos.y = self.world.sample_ground(pos).height + 0.04;
            let mut v = VehicleState::spawn(id, team, name, true, false, spec, pos, rot);
            v.bot_aggression = driver.and_then(|r| r.aggression);
            v.contact_damage_bonus = contact;
            self.mode_runtime.ensure_score_row(&v);
            self.vehicles.push(v);
            self.vehicle_weapons.push(weapons);
            self.vehicle_specials.push(specials);
        }
        self.balance_mp_bots();
    }

    fn bot_teams(&self) -> i32 {
        match self.mode_runtime.mode {
            GameMode::CaptureTheTrout => 2,
            mode if mode.has_team_choice() => i32::from(self.mode_runtime.team_count),
            _ => 0,
        }
    }

    fn team_size(&self, team: i32, without: u32) -> usize {
        // A player on foot left a car of no team behind, but still plays for theirs.
        let walks = self.player_control == ControlMode::OnFoot && self.local_peer_id.is_some();
        let own = walks.then(|| self.vehicles.first().map(|v| v.id)).flatten();
        let user = own.is_some() && self.pedestrian.driver_team == Some(team);
        let cars = self.vehicles.iter();
        cars.filter(|v| v.team == team && v.id != without && Some(v.id) != own)
            .count()
            + usize::from(user)
    }

    /// The smallest team as it is without this bot.
    fn mp_bot_team(&self, id: u32) -> i32 {
        (1..=self.bot_teams())
            .min_by_key(|&team| self.team_size(team, id))
            .unwrap_or(0)
    }

    fn balance_mp_bots(&mut self) {
        if !self.mp_is_host {
            return;
        }
        for slot in 0..self.mp_ai_bots {
            let id = FIRST_BOT_ID + u32::from(slot);
            let Some(now) = self.vehicles.iter().find(|v| v.id == id).map(|v| v.team) else {
                continue;
            };
            let team = self.mp_bot_team(id);
            // Nobody changes sides without need, or with points the team would lose.
            if (1..=self.bot_teams()).contains(&now) {
                let mode = &self.mode_runtime;
                let carries = (mode.trouts.iter()).any(|t| t.carrier_vehicle_id == Some(id));
                let scored =
                    (mode.scores.iter()).any(|r| r.vehicle_id == id && r.points(mode.mode) != 0);
                let even = self.team_size(now, id) <= self.team_size(team, id);
                if carries || scored || even {
                    continue;
                }
            }
            if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == id) {
                v.team = team;
            }
            if let Some(bot) = self.bots_on_foot.iter_mut().find(|b| b.id == id) {
                bot.ped.driver_team = Some(team);
            }
            if let Some(row) = self
                .mode_runtime
                .scores
                .iter_mut()
                .find(|r| r.vehicle_id == id)
            {
                row.team = team;
            }
        }
    }

    pub fn mp_bot_poses(&self) -> Vec<MpBotPose<'_>> {
        if !self.mp_is_host {
            return Vec::new();
        }
        (0..self.mp_ai_bots)
            .filter_map(|slot| {
                let id = FIRST_BOT_ID + u32::from(slot);
                let v = self.vehicles.iter().find(|v| v.id == id)?;
                Some(self.bot_pose(v))
            })
            .collect()
    }

    fn bot_pose<'a>(&'a self, v: &'a VehicleState) -> MpBotPose<'a> {
        MpBotPose {
            peer_id: v.id,
            name: &v.driver_name,
            team: v.team,
            vehicle: &v.spec.vdf_file,
            pos: v.position.to_array(),
            rot: v.rotation.to_array(),
            vel: v.velocity.to_array(),
            destroyed: v.destroyed,
            steer: v.steer_angle,
            flags: v.wire_flags(),
            wheel_blown: v
                .wheel_blown
                .iter()
                .enumerate()
                .fold(0, |mask, (i, &blown)| mask | (u8::from(blown) << i)),
            seeking: seeking(v.bot_lock_target, v.bot_seeker, v.bot_lock_progress),
            magnet: Some(v.threats.magma_beacon_timer).filter(|t| *t > 0.),
            darts: v.darts_left(),
            wheels: v.wire_wheels(),
            rpm: v.rpm.round().clamp(0., 9999.),
            armor: v.armor.ceil(),
            health: v.internal.ceil(),
            turrets: self.turret_angles(v.id),
            walker: self
                .bots_on_foot
                .iter()
                .find(|b| b.id == v.id)
                .map(|b| BotWalker {
                    pos: b.ped.position.to_array(),
                    yaw: b.ped.yaw,
                    vel: b.ped.velocity.to_array(),
                    anim: b.ped.wire_anim(),
                    health: b.ped.health,
                    roll: b.ped.roll_timer,
                    airborne: !b.ped.grounded,
                    fall: b.ped.fall_origin,
                    thrower: b.ped.thrown_by.map(|id| self.to_wire_vid(id)),
                }),
        }
    }

    /// The other player this player's missile seeker is locking onto.
    pub fn player_seeking(&self) -> Option<Seeking> {
        let lock = &self.target_lock;
        let target = lock
            .targeted_vehicle_id
            .filter(|id| self.remote_vehicle_ids.contains(id));
        seeking(target, self.lock_seeker, lock.lock_progress)
    }

    /// What a guest just touched: a car with the potato in play, or a trout base as
    /// `TOUCHED_BASE | team`. The host decides on it.
    pub fn touched(&self) -> Option<u32> {
        let mode = &self.mode_runtime;
        let base = mode
            .fresh_base_touch()
            .map(|team| TOUCHED_BASE | team as u32);
        mode.fresh_potato_touch()
            .or(base)
            .filter(|_| !self.mp_is_host)
    }

    /// A guest's machine saw its car touch a car or a trout base.
    pub fn remote_touch(&mut self, vehicle_id: u32, touched: u32) {
        if touched & TOUCHED_BASE != TOUCHED_BASE {
            self.remote_potato_touch(vehicle_id, touched);
            return;
        }
        let team = (touched & 0xff) as i32;
        let base = self.world.trout_zones.iter().find(|z| z.team == team);
        let car = self.vehicles.iter().find(|v| v.id == vehicle_id);
        // As far as a car gets while its line is quiet.
        let near = base
            .zip(car)
            .is_some_and(|(b, c)| b.position.distance(c.position) < 150.);
        if self.mp_is_host && near {
            self.mode_runtime.reported_bases.push((vehicle_id, team));
        }
    }

    /// A guest's machine saw its car touch another one. Cars far apart here are a stale report.
    fn remote_potato_touch(&mut self, vehicle_id: u32, touched: u32) {
        let touched = self.from_wire_vid(touched);
        let place = |id| {
            self.vehicles
                .iter()
                .find(|v| v.id == id)
                .map(|v| v.position)
        };
        let near = matches!((place(vehicle_id), place(touched)),
            (Some(a), Some(b)) if a.distance(b) < 15.);
        if !self.mp_is_host || !near || self.mode_runtime.match_over {
            return;
        }
        let mut said = Vec::new();
        self.mode_runtime.localized_collision(
            vehicle_id,
            touched,
            &self.vehicles,
            self.simtext.as_ref(),
            &mut said,
        );
        for event in said {
            if let SimEvent::FeedMessage(line) = event {
                self.push_feed(line);
            }
        }
    }

    /// The warning lamp lights before a missile is fired (0x1014184a), so others say whom they
    /// are locking onto.
    pub fn set_remote_seeking(&mut self, vehicle_id: u32, seeking: Option<Seeking>) {
        match seeking {
            Some(s) => self.remote_seeking.insert(vehicle_id, (s, 0.)),
            None => self.remote_seeking.remove(&vehicle_id),
        };
    }

    /// Seconds left on the newest MaGMA dart in the player's own car.
    pub fn player_magnet(&self) -> Option<f32> {
        let car = &self.vehicles[self.player_vehicle_index()?];
        Some(car.threats.magma_beacon_timer).filter(|t| *t > 0.)
    }

    pub fn player_darts(&self) -> Option<[f32; 2]> {
        self.vehicles[self.player_vehicle_index()?].darts_left()
    }

    /// The other darts stall an engine and gas a driver (0x100c12b8, 0x100c1696). Who was not
    /// there for the shot sees and hears them from now on.
    pub fn set_remote_darts(&mut self, vehicle_id: u32, left: Option<[f32; 2]>) {
        let Some(left) = left.filter(|l| l.iter().all(|t| (0. ..=8.).contains(t))) else {
            return;
        };
        if self.remote_vehicle_ids.contains(&vehicle_id)
            && let Some(car) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id)
        {
            car.sync_darts(left, &mut self.events);
        }
    }

    /// A car being replaced on a pad is out of play, and drops a trout or the bomb.
    pub fn set_remote_regen(&mut self, vehicle_id: u32, regen: bool) {
        if self.remote_vehicle_ids.contains(&vehicle_id)
            && let Some(car) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id)
        {
            car.remote_regen = regen;
        }
    }

    /// A MaGMA dart draws everyone's missiles, so every peer needs to know of it.
    pub fn set_remote_magnet(&mut self, vehicle_id: u32, left: Option<f32>) {
        let Some(left) = left.filter(|t| t.is_finite()).map(|t| t.clamp(0., 8.)) else {
            return;
        };
        if self.remote_vehicle_ids.contains(&vehicle_id)
            && let Some(car) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id)
        {
            car.sync_magma(left);
            car.register_magma(&mut self.next_field_id);
        }
    }

    pub fn set_remote_walker(&mut self, bot: u32, walker: Option<BotWalker>) {
        match walker {
            Some(walker) => self.remote_walkers.insert(bot, walker),
            None => self.remote_walkers.remove(&bot),
        };
    }

    pub fn set_remote_wheels(&mut self, vehicle_id: u32, bits: u8) {
        if self.remote_vehicle_ids.contains(&vehicle_id)
            && let Some(car) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id)
            && car.spec.locomotion == ChassisLocomotion::Wheeled
        {
            car.apply_remote_wheels(bits);
        }
    }

    pub fn strip_solo_bots(&mut self) {
        self.note_map_cars();
        let mut keep_indices = Vec::new();
        let mut kept_ids = Vec::new();
        for (i, v) in self.vehicles.iter().enumerate() {
            if v.is_player || self.remote_vehicle_ids.contains(&v.id) {
                keep_indices.push(i);
                kept_ids.push(v.id);
            } else {
                self.solo_cash.forget(v.id);
            }
        }
        if keep_indices.len() == self.vehicles.len() {
            return;
        }
        let mut new_v = Vec::with_capacity(keep_indices.len());
        let mut new_w = Vec::with_capacity(keep_indices.len());
        let mut new_s = Vec::with_capacity(keep_indices.len());
        for i in keep_indices {
            new_v.push(self.vehicles[i].clone());
            new_w.push(self.vehicle_weapons[i].clone());
            new_s.push(self.vehicle_specials[i].clone());
        }
        self.vehicles = new_v;
        self.vehicle_weapons = new_w;
        self.vehicle_specials = new_s;
        self.mode_runtime
            .scores
            .retain(|r| kept_ids.contains(&r.vehicle_id));
        self.mode_runtime
            .penalties
            .retain(|id, _| kept_ids.contains(id));
        self.mode_runtime.redeal_potato();
        if let Some(tid) = self.target_lock.targeted_vehicle_id
            && !kept_ids.contains(&tid)
        {
            self.target_lock = TargetLockState::default();
        }
    }

    /// Translate local vehicle id (1 = local player) to network peer id on outbound MP packets (MP-1).
    pub fn to_wire_vid(&self, local_vid: u32) -> u32 {
        if local_vid == 1 {
            self.local_peer_id.unwrap_or(1)
        } else {
            local_vid
        }
    }

    /// 0x10037d70: another machine promises the marker to its driver `by`. The lower number keeps
    /// it, and a driver of ours with a higher one draws again.
    pub fn spawn_claimed_elsewhere(&mut self, by: u32, marker: usize) {
        for i in 0..self.vehicles.len() {
            let id = self.vehicles[i].id;
            let yields =
                by < self.to_wire_vid(id) && by != id && !self.remote_vehicle_ids.contains(&id);
            if let Some(request) = &mut self.vehicles[i].regen
                && yields
                && request.spawn == Some(marker)
            {
                request.spawn = None;
                request.sends = 0;
            }
        }
    }

    /// Translate network peer id back to local vehicle id (my_peer_id -> 1) on inbound MP packets (MP-1).
    pub fn from_wire_vid(&self, wire_vid: u32) -> u32 {
        if let Some(my_id) = self.local_peer_id {
            if wire_vid == my_id {
                return 1;
            }
            if wire_vid == 1 {
                // Never alias another peer's local id 1 onto our own vehicle
                return 0;
            }
        }
        wire_vid
    }

    pub fn spawn_remote_hazard(
        &mut self,
        owner_id: u32,
        kind: HazardKind,
        position: Vec3,
        radius: f32,
        damage: f32,
    ) {
        self.spawn_remote_hazard_with_ttl(owner_id, kind, position, radius, damage, None);
    }

    /// N3 & N5: remote oil/fire trails match owner lifetime (15 s), radius (1.5 m), and shared
    /// 120-node cap; late-joiners supply remaining `ttl_override` so hazards expire in lockstep.
    pub fn spawn_remote_hazard_with_ttl(
        &mut self,
        owner_id: u32,
        kind: HazardKind,
        position: Vec3,
        radius: f32,
        damage: f32,
        ttl_override: Option<f32>,
    ) {
        let is_trail = matches!(kind, HazardKind::OilSlick | HazardKind::FirePatch);
        let default_life = if is_trail {
            15.
        } else if radius == weapons::POP_UP_RADIUS {
            weapons::POP_UP_LIFE
        } else {
            10.
        };
        let remaining_life = ttl_override
            .map(|t| t.clamp(0.1, default_life))
            .unwrap_or(default_life);
        let eff_radius = if is_trail {
            radius.clamp(1.0, 2.0)
        } else {
            radius.clamp(2.5, 4.5)
        };
        let eff_damage = if kind == HazardKind::ProximityMine {
            damage.max(7500.0)
        } else {
            damage.max(1500.0)
        };
        if is_trail {
            let trail_count = self
                .hazards
                .iter()
                .filter(|h| matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch))
                .count();
            if trail_count >= 120
                && let Some(oldest) = self
                    .hazards
                    .iter()
                    .position(|h| matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch))
            {
                self.hazards.remove(oldest);
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        let gy = self.world.sample_ground(position + Vec3::Y * 1.5).height;
        self.hazards.push(Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id,
            owner_vehicle_id: owner_id,
            kind,
            position: Vec3::new(position.x, gy, position.z),
            radius: eff_radius,
            damage: eff_damage,
            remaining_life,
            arm_delay: 0.,
            cosmetic: true,
        });
    }

    pub fn spawn_remote_decoy(
        &mut self,
        vehicle_id: u32,
        is_flare: bool,
        position: Vec3,
        velocity: Vec3,
    ) {
        let start = self.events.len();
        self.deploy_decoy(vehicle_id, is_flare, position, velocity);
        self.keep_net_events(start);
    }

    fn deploy_decoy(&mut self, vehicle_id: u32, is_flare: bool, position: Vec3, velocity: Vec3) {
        let mut decoy =
            CountermeasureDecoy::launch(position, velocity, is_flare, &mut self.effects_rng);
        // 0x101cb9e9 passes zero lag. Chaff calls +0x38 even at zero
        // (0x101c5869), so -9.8 is replaced before the first live tick.
        if !is_flare {
            decoy.step(0., &self.world, self.wind);
        }
        for v in &mut self.vehicles {
            v.register_magma(&mut self.next_field_id);
        }
        decoy.id = self.next_field_id;
        self.next_field_id += 1;
        self.decoys.push(decoy);
        self.events.push(SimEvent::CountermeasureDeployed {
            vehicle_id,
            is_flare,
            position,
            velocity,
        });
    }

    /// Capture this opaque generation when scheduling a VDF load. It stays
    /// unique across arena replacements in the same process or wasm instance.
    /// Poses and respawns keep it. Disconnect and bot promotion retire it.
    pub fn remote_peer_generation(&self, vehicle_id: u32) -> Option<u64> {
        self.remote_generations.get(&vehicle_id).copied()
    }

    /// Discard delayed stock loads for an earlier occupant of the same ID.
    pub fn try_apply_remote_vdf_by_name_for_generation(
        &mut self,
        vehicle_id: u32,
        generation: u64,
        vdf_name: &str,
        vfs: &dyn VfsProvider,
    ) -> bool {
        self.remote_peer_generation(vehicle_id) == Some(generation)
            && self.try_apply_remote_vdf_by_name(vehicle_id, vdf_name, vfs)
    }

    /// Check the connection before parsing custom text or reading its chassis.
    pub fn set_remote_custom_vdf_for_generation(
        &mut self,
        vehicle_id: u32,
        generation: u64,
        vdf_text: &str,
        vfs: &dyn VfsProvider,
    ) -> bool {
        self.remote_peer_generation(vehicle_id) == Some(generation)
            && self.set_remote_custom_vdf(vehicle_id, vdf_text, vfs)
    }

    pub fn try_apply_remote_vdf_by_name(
        &mut self,
        vehicle_id: u32,
        vdf_name: &str,
        vfs: &dyn VfsProvider,
    ) -> bool {
        let clean = vdf_name.trim().to_ascii_lowercase();
        if clean.is_empty() {
            return false;
        }
        // Every state names the car, twenty times a second.
        if let Some(v) = self.vehicles.iter().find(|v| v.id == vehicle_id)
            && v.stock_build
            && v.spec.vdf_file == clean
        {
            return true;
        }
        let Ok(bytes) = vfs.read_bytes(&clean) else {
            return false;
        };
        let text = decode_i82_text(&bytes);
        if !self.set_remote_custom_vdf(vehicle_id, &text, vfs) {
            return false;
        }
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id) {
            v.spec.vdf_file = clean;
            v.build_text = None;
            v.stock_build = true;
        }
        true
    }

    pub fn set_remote_vehicle_visuals(
        &mut self,
        vehicle_id: u32,
        steer: f32,
        flags: u8,
        wheel_blown: u8,
        ped_anim: u8,
    ) {
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id) {
            v.steer_angle = if steer.is_finite() {
                steer.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            v.braking = (flags & 1) != 0;
            v.brake_steps = if v.braking { 2 } else { 0 };
            v.headlights_on = (flags & 2) != 0;
            // N1 (DLL 0x101cd6ee): rising edge of remote N2O sets full 5.0s boost timer
            v.no2_timer = if !v.destroyed && (flags & 4) != 0 {
                if v.no2_timer <= 0.0 { 5.0 } else { v.no2_timer }
            } else {
                0.0
            };
            v.apply_remote_siren_flags(flags);
            // Longer than the gap between two states, so a held horn does not stutter.
            v.horn_time = if flags & 64 != 0 { 0.5 } else { 0. };
            for (i, blown) in v.wheel_blown.iter_mut().enumerate() {
                *blown = (wheel_blown & (1 << i)) != 0;
            }
        }
        if let Some(rp) = self
            .remote_pedestrians
            .iter_mut()
            .find(|p| p.peer_id == vehicle_id)
        {
            rp.anim = ped_anim;
        }
    }

    fn replace_remote_spec(v: &mut VehicleState, spec: VehiclePhysicsSpec) {
        // A respawn pose can restore full HP before its chassis arrives.
        // Carry full health across that swap, preserving existing damage
        // on a repeated VDF delivery.
        if v.armor == v.spec.max_armor {
            v.armor = spec.max_armor;
        }
        if v.internal == v.spec.max_internal {
            v.internal = spec.max_internal;
        }
        v.armor = v.armor.min(spec.max_armor);
        v.internal = v.internal.min(spec.max_internal);
        v.spec = spec;
        v.own_build = false;
    }

    pub fn set_remote_custom_vdf(
        &mut self,
        vehicle_id: u32,
        vdf_text: &str,
        vfs: &dyn VfsProvider,
    ) -> bool {
        let Ok(vdf) = parse_vdf(vdf_text) else {
            return false;
        };
        let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.to_ascii_lowercase()
        } else {
            format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
        };
        let Ok(cdf_bytes) = vfs.read_bytes(&cdf_file) else {
            return false;
        };
        let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes)) else {
            return false;
        };
        let sbx_model = cdf.entity.geometry_files.first().and_then(|geom| {
            let low = geom.trim().to_ascii_lowercase();
            let sbx_name = if let Some(stem) = low.strip_suffix(".six") {
                format!("{stem}.sbx")
            } else if low.ends_with(".sbx") {
                low.clone()
            } else {
                format!("{low}.sbx")
            };
            vfs.read_bytes(&sbx_name)
                .or_else(|_| vfs.read_bytes(&low))
                .ok()
                .and_then(|b| i82_formats::sbx::SbxModel::parse(&b).ok())
        });
        let vdf_tag = format!("remote_{vehicle_id}.vdf");
        let mut spec = VehiclePhysicsSpec::from_vdf_cdf_sbx(
            &vdf_tag,
            &vdf,
            &cdf_file,
            &cdf,
            sbx_model.as_ref(),
        );
        let (mut wpns, mut specs, mut contact) = self.catalog.build_loadout(&vdf, false);
        number_first_mounts(&spec, &mut wpns);
        apply_map_restrictions(
            &self.world.restrictions,
            &mut spec,
            &mut wpns,
            &mut specs,
            &mut contact,
        );
        if let Some(idx) = self.vehicles.iter().position(|v| v.id == vehicle_id) {
            Self::replace_remote_spec(&mut self.vehicles[idx], spec);
            self.stand_ins.remove(&vehicle_id);
            self.vehicles[idx].stock_build = false;
            self.vehicles[idx].build_text = Some(vdf_text.into());
            self.vehicles[idx].contact_damage_bonus = contact;
            self.vehicle_weapons[idx] = wpns;
            self.vehicle_specials[idx] = specs;
            self.vehicles[idx].special_banks = Default::default();
            self.vehicles[idx].weapon_selection = Default::default();
            return true;
        }
        false
    }

    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    /// The host's result in this player's own words, such as "You have won!".
    pub fn apply_match_end(&mut self, mut end: modes::MatchEnd) {
        end.vehicle_id = self.from_wire_vid(end.vehicle_id);
        end.team = end.team.clamp(0, 4);
        let viewer = self
            .player_vehicle_index()
            .or((!self.vehicles.is_empty()).then_some(0))
            .map(|i| {
                let car = &self.vehicles[i];
                // Out of the car, the car no longer carries the player's team.
                let foot = self.player_control == ControlMode::OnFoot;
                let team = self.pedestrian.driver_team.filter(|_| foot);
                (car.id, team.unwrap_or(car.team))
            });
        self.mode_runtime.status_banner =
            self.mode_runtime
                .result_line(&end, viewer, self.simtext.as_ref());
        self.mode_runtime.result = Some(end);
    }

    /// Returns whose race row is ahead of the host's and stays as it is, with its times.
    pub fn apply_authoritative_mode_sync(
        &mut self,
        team_scores: [i32; 5],
        trout_carriers: &[(i32, Option<u32>, [f32; 3], bool)],
        potato_carrier: Option<u32>,
        potato_timer: f32,
        match_over: bool,
        match_time: Option<f32>,
        scores: &[(u32, i32, u32, u32, u32, u32, u32, usize, i32, u32, u32, u32)],
    ) -> Vec<u32> {
        let mut kept = Vec::new();
        let my_peer_id = self.local_peer_id;
        let map_wire = |wire_vid: u32| -> u32 {
            if let Some(my_id) = my_peer_id {
                if wire_vid == my_id {
                    return 1;
                }
                if wire_vid == 1 {
                    return 0;
                }
            }
            wire_vid
        };
        let map_opt = |cid: Option<u32>| cid.map(map_wire).filter(|&id| id > 0);
        // An old packet can bring back the row of somebody who has returned since.
        let listed: Vec<u32> = scores.iter().map(|s| map_wire(s.0)).collect();
        if !listed.is_empty() {
            (self.mode_runtime.scores)
                .retain(|r| !r.disconnected || listed.contains(&r.vehicle_id));
        }
        self.mode_runtime.team_scores = team_scores;
        self.mode_runtime.match_over = match_over;
        if !match_over {
            self.mode_runtime.match_exit_deadline = None;
        }
        if let Some(mt) = match_time
            && mt.is_finite()
            && mt >= 0.0
        {
            self.mode_runtime.set_match_time(mt);
        }
        for &(team, carrier, pos, at_home) in trout_carriers {
            let local_carrier = map_opt(carrier);
            if let Some(t) = self.mode_runtime.trouts.iter_mut().find(|t| t.team == team) {
                t.carrier_vehicle_id = local_carrier;
                t.position = Vec3::from_array(pos);
                t.at_home = at_home;
            }
        }
        let local_potato_carrier = map_opt(potato_carrier);
        let mut taker = None;
        if let Some(hp) = self.mode_runtime.potato.as_mut() {
            taker = local_potato_carrier.filter(|_| hp.carrier_vehicle_id != local_potato_carrier);
            hp.carrier_vehicle_id = local_potato_carrier;
            hp.timer = potato_timer;
        }
        if let Some(car) = taker.and_then(|id| self.vehicles.iter().find(|v| v.id == id))
            && !self.mp_is_host
            && !match_over
        {
            let says = self
                .simtext
                .as_ref()
                .map_or("has the hot potato!", |t| messages::entry(t, 62));
            self.push_feed(format!("{} {says}", car.driver_name));
        }
        for &(
            wire_vid,
            score,
            kills,
            deaths,
            catches,
            saves,
            laps,
            next_cp,
            cash,
            wins,
            losses,
            carries,
        ) in scores
        {
            let vid = map_wire(wire_vid);
            if vid == 0 {
                continue;
            }
            // The host may credit a shot after a cart was vacated locally.
            // Drop any empty rows again after applying the packet.
            if let Some(v) = self.vehicles.iter().find(|v| v.id == vid && v.ambient) {
                self.mode_runtime.insert_score_row(v);
            }
            if let Some(r) = self
                .mode_runtime
                .scores
                .iter_mut()
                .find(|r| r.vehicle_id == vid)
            {
                // A wire record replaces local estimates. A positive
                // unsigned count supersedes any earlier negative balance.
                if let Some([kill_debt, save_debt]) = self.mode_runtime.penalties.get_mut(&vid) {
                    if kills > 0 {
                        *kill_debt = 0;
                    }
                    if saves > 0 {
                        *save_debt = 0;
                    }
                }
                // The host saw the gate we have just passed a moment later. Going back to it would
                // count it, and maybe the finish, twice.
                let race = self.mode_runtime.race.as_ref();
                let passed = race.and_then(|race| race.passed_at.get(&vid));
                // The host's clock may run behind ours, so this has one of its own.
                let gate_age = race.zip(passed).map_or(f32::MAX, |(r, at)| r.clock - at);
                let ours = race.map(|race| {
                    let gates = race.checkpoints.len().max(1);
                    let at = |laps: u32, next: usize| laps as usize * gates + next;
                    at(r.laps, r.next_checkpoint) == at(laps, next_cp) + 1
                });
                let (score, laps, next_cp) = if ours == Some(true) && gate_age < 1.5 && !match_over
                {
                    kept.push(vid);
                    (r.score, r.laps, r.next_checkpoint)
                } else {
                    (score, laps, next_cp)
                };
                r.score = score;
                r.kills = kills;
                r.deaths = deaths;
                r.catches = catches;
                r.saves = saves;
                r.laps = laps;
                r.next_checkpoint = next_cp;
                r.cash = cash;
                r.wins = wins;
                r.losses = losses;
                r.carries = carries;
            }
        }
        self.mode_runtime.sync_ambient_rows(&self.vehicles);
        kept
    }

    /// A player came back after losing the connection: their row goes on under the new id.
    pub fn resume_player(&mut self, old_wire: u32, new_wire: u32) {
        let (old, new) = (self.from_wire_vid(old_wire), self.from_wire_vid(new_wire));
        let mode = &mut self.mode_runtime;
        if old == new || !mode.scores.iter().any(|r| r.vehicle_id == old) {
            return;
        }
        mode.scores.retain(|r| r.vehicle_id != new);
        if let Some(row) = mode.scores.iter_mut().find(|r| r.vehicle_id == old) {
            row.vehicle_id = new;
            row.disconnected = false;
        }
        if let Some(debt) = mode.penalties.remove(&old) {
            mode.penalties.insert(new, debt);
        }
        if let Some(race) = &mut mode.race {
            race.completed_lap_secs.remove(&new);
            if let Some(secs) = race.completed_lap_secs.remove(&old) {
                race.completed_lap_secs.insert(new, secs);
            }
        }
    }

    /// A row the host still lists for a player who left, maybe before we joined.
    pub fn apply_departed_player(&mut self, wire_vid: u32, name: &str, vehicle: &str, team: i32) {
        let id = self.from_wire_vid(wire_vid);
        if id <= 1 || self.vehicles.iter().any(|v| v.id == id) {
            return;
        }
        let rows = &mut self.mode_runtime.scores;
        if !rows.iter().any(|r| r.vehicle_id == id) {
            rows.push(ScoreRow {
                vehicle_id: id,
                player_name: name.chars().take(32).collect(),
                vehicle_name: vehicle.chars().take(32).collect(),
                team: team.clamp(0, 4),
                disconnected: true,
                ..Default::default()
            });
        }
    }

    /// The host's signed totals. The plain counters cannot go below zero.
    pub fn apply_net_counts(&mut self, wire_vid: u32, net_kills: i32, net_saves: i32) {
        let id = self.from_wire_vid(wire_vid);
        let mode = &mut self.mode_runtime;
        let Some(row) = mode.scores.iter().find(|r| r.vehicle_id == id) else {
            return;
        };
        let debt = |count: u32, net: i32| (count as i32).saturating_sub(net).max(0) as u32;
        let kills = if mode.mode == GameMode::KillFest {
            0
        } else {
            debt(row.kills, net_kills)
        };
        let owed = [kills, debt(row.saves, net_saves)];
        if owed == [0; 2] {
            mode.penalties.remove(&id);
        } else {
            mode.penalties.insert(id, owed);
        }
    }

    fn refresh_prop_support(&mut self) {
        for car in &mut self.vehicles {
            car.refresh_prop_support(&self.world);
        }
    }

    /// Something another player just broke, heard and seen here as well.
    /// `ram` is how loud a car hit it, none for a shot or a blast.
    pub fn hear_remote_prop_broken(&mut self, prop_id: u32, impact_vel: Vec3, ram: Option<f32>) {
        let start = self.events.len();
        self.break_remote_prop(prop_id, impact_vel, ram);
        if self.events.len() > start {
            self.peer_broken.insert(prop_id);
        }
        self.keep_net_events(start);
    }

    /// Whether the news came from the room, which then needs no telling.
    pub fn broken_by_peer(&self, prop_id: u32) -> bool {
        self.peer_broken.contains(&prop_id)
    }

    /// What had been broken before this player came in: no noise about it.
    pub fn apply_remote_prop_broken(&mut self, prop_id: u32, impact_vel: Vec3) {
        self.break_remote_prop(prop_id, impact_vel, None);
    }

    fn break_remote_prop(&mut self, prop_id: u32, impact_vel: Vec3, ram: Option<f32>) {
        let ram = ram.map(|l| l.clamp(0., 1.));
        if let Some(i) = self
            .world
            .breakables
            .iter()
            .position(|p| p.prop_id == prop_id)
            && self.world.ram_prop(i, impact_vel, ram, &mut self.events)
        {
            self.refresh_prop_support();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_remote_peer_state(
        &mut self,
        vehicle_id: u32,
        name: String,
        team: i32,
        vdf_file: String,
        paint_override: Option<String>,
        pos: Vec3,
        rot: Quat,
        vel: Vec3,
        destroyed: bool,
        on_foot: bool,
        ped_pos: Vec3,
        ped_yaw: f32,
        ped_vel: Vec3,
        ped_grounded: bool,
    ) {
        self.upsert_remote_vehicle(
            vehicle_id,
            name.clone(),
            team,
            vdf_file,
            pos,
            rot,
            vel,
            destroyed,
        );
        if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == vehicle_id) {
            if let Some(p) = paint_override {
                // No name at all says nothing; an empty one means the car has its own paint.
                v.spec.paint_override = Some(p).filter(|s| !s.trim().is_empty());
            }
            v.occupied = !on_foot;
        }
        if on_foot {
            if let Some(rp) = self
                .remote_pedestrians
                .iter_mut()
                .find(|p| p.peer_id == vehicle_id)
            {
                rp.name = name;
                rp.team = team;
                rp.velocity = ped_vel;
                rp.grounded = ped_grounded;
                if self.remote_smoothing_enabled && rp.position.distance(ped_pos) <= 12.0 {
                    self.remote_ped_targets.insert(
                        vehicle_id,
                        RemotePedTarget {
                            target_pos: ped_pos,
                            target_yaw: ped_yaw,
                            target_vel: ped_vel,
                            age_sec: 0.0,
                        },
                    );
                } else {
                    rp.position = ped_pos;
                    rp.yaw = ped_yaw;
                    self.remote_ped_targets.remove(&vehicle_id);
                }
            } else {
                self.remote_pedestrians.push(RemotePedestrian {
                    peer_id: vehicle_id,
                    name,
                    team,
                    position: ped_pos,
                    velocity: ped_vel,
                    yaw: ped_yaw,
                    grounded: ped_grounded,
                    anim: 0,
                    model: None,
                });
                self.remote_ped_targets.remove(&vehicle_id);
            }
        } else {
            self.remote_pedestrians.retain(|p| p.peer_id != vehicle_id);
            self.remote_ped_targets.remove(&vehicle_id);
        }
    }

    /// Yaw and pitch of every turret on a car, in the order of its guns.
    pub fn turret_angles(&self, id: u32) -> Vec<[f32; 2]> {
        let guns = (self.vehicles.iter().position(|v| v.id == id))
            .and_then(|i| self.vehicle_weapons.get(i));
        (guns.into_iter().flatten())
            .filter(|w| w.turreted)
            .map(|w| [w.turret_yaw, w.turret_pitch])
            .collect()
    }

    /// The same as another machine sent it. Its guns turn there and aim at nothing themselves.
    pub fn set_remote_turrets(&mut self, id: u32, angles: Option<Vec<[f32; 2]>>) {
        let Some(angles) = angles else {
            return;
        };
        if angles.iter().flatten().all(|a| a.is_finite()) && self.remote_vehicle_ids.contains(&id) {
            if !self.remote_turrets.contains_key(&id)
                && let Some(i) = self.car_index(id)
            {
                // The first news puts each gun where it is, later ones turn it there.
                let guns = self.vehicle_weapons[i].iter_mut().filter(|w| w.turreted);
                for (gun, &[yaw, pitch]) in guns.zip(&angles) {
                    (gun.turret_yaw, gun.turret_pitch) = (yaw, pitch);
                }
            }
            self.remote_turrets.insert(id, angles);
        }
    }

    /// Somebody else damaged scenery that still stands on their machine. Returns nothing: what
    /// breaks here by it is told to the room like any other.
    pub fn hear_prop_hurt(&mut self, prop_id: u32, amount: f32) {
        let Some(i) = (self.world.breakables.iter())
            .position(|p| p.prop_id == prop_id && !p.broken && !p.script_only())
            .filter(|_| amount.is_finite() && amount > 0.)
        else {
            return;
        };
        if self.world.breakables[i].hp > amount {
            self.world.breakables[i].hp -= amount;
        } else {
            let start = self.events.len();
            self.apply_remote_prop_broken(prop_id, Vec3::ZERO);
            self.keep_net_events(start);
        }
    }

    /// What another player's engine sounds like. An older client does not say.
    pub fn set_remote_rpm(&mut self, id: u32, rpm: Option<f32>) {
        let rpm = rpm.filter(|r| (0. ..=9999.).contains(r));
        if let (Some(rpm), Some(v)) = (rpm, self.vehicles.iter_mut().find(|v| v.id == id)) {
            v.rpm = rpm;
        }
    }

    /// Retail NM2: apply extended optional peer state (armor/health/engine/turret/ang_vel)
    /// so target bars reflect real remote armor and engine-off remote cars vanish from radar.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_peer_extended_state(
        &mut self,
        vehicle_id: u32,
        health: Option<f32>,
        armor: Option<f32>,
        max_armor: Option<f32>,
        max_internal: Option<f32>,
        engine_running: Option<bool>,
        turret_yaw: Option<f32>,
        ang_vel: Option<Vec3>,
        selected_weapon: Option<u8>,
    ) {
        let Some(idx) = self.vehicles.iter().position(|v| v.id == vehicle_id) else {
            return;
        };
        let v = &mut self.vehicles[idx];
        if let Some(ma) = max_armor.filter(|x| x.is_finite() && *x > 0.0) {
            v.spec.max_armor = ma;
        }
        if let Some(mi) = max_internal.filter(|x| x.is_finite() && *x > 0.0) {
            v.spec.max_internal = mi;
        }
        if let Some(a) = armor.filter(|x| x.is_finite() && *x >= 0.0) {
            v.armor = a.min(v.spec.max_armor.max(a));
        }
        if let Some(h) = health.filter(|x| x.is_finite() && *x >= 0.0) {
            v.internal = h.min(v.spec.max_internal.max(h));
        }
        if let Some(eng) = engine_running {
            v.engine_running = eng;
        }
        if let Some(av) = ang_vel.filter(|v| v.is_finite()) {
            v.angular_velocity = av;
            if let Some(target) = self.remote_pose_targets.get_mut(&vehicle_id) {
                target.target_ang_vel = av;
            }
        }
        if let Some(ty) = turret_yaw.filter(|x| x.is_finite())
            && !self.remote_turrets.contains_key(&vehicle_id)
        {
            for slot in &mut self.vehicle_weapons[idx] {
                if slot.turreted {
                    slot.turret_yaw = ty;
                }
            }
        }
        if let Some(sel) = selected_weapon {
            let max_idx = self.vehicle_weapons[idx].len().saturating_sub(1);
            v.weapon_selection.selected = (sel as usize).min(max_idx);
        }
    }

    /// Says so when another player is seen and shot at in the wrong car.
    fn step_stand_ins(&mut self, dt: f32) {
        const PATIENCE: f32 = 15.;
        let mut late = Vec::new();
        self.stand_ins.retain(|&id, age| {
            *age += dt;
            if *age >= PATIENCE {
                late.push(id);
            }
            *age < PATIENCE
        });
        for id in late {
            if let Some(v) = self.vehicles.iter().find(|v| v.id == id) {
                let line = format!(
                    "The car of {} did not load. A plain Lightning stands in for it.",
                    v.driver_name
                );
                self.push_feed(line);
            }
        }
    }

    fn step_remote_pose_smoothing(&mut self, dt: f32) {
        if !self.remote_smoothing_enabled || dt <= 0.0 {
            return;
        }
        let blend = (1.0 - (-18.0 * dt).exp()).clamp(0.0, 1.0);
        for v in &mut self.vehicles {
            if !self.remote_vehicle_ids.contains(&v.id) {
                continue;
            }
            let Some(target) = self.remote_pose_targets.get_mut(&v.id) else {
                continue;
            };
            if target.age_sec < 0.25 {
                let extrap_dt = dt.min(0.25 - target.age_sec);
                target.target_pos += target.target_vel * extrap_dt;
                let w_mag = target.target_ang_vel.length();
                if w_mag > 1e-4 && w_mag < 12.0 {
                    let dq =
                        Quat::from_axis_angle(target.target_ang_vel / w_mag, w_mag * extrap_dt);
                    target.target_rot = (dq * target.target_rot).normalize();
                }
            }
            target.age_sec = (target.age_sec + dt).min(1.0);
            if v.position.distance(target.target_pos) > 12.0 {
                v.position = target.target_pos;
                v.rotation = target.target_rot;
            } else {
                v.position = v.position.lerp(target.target_pos, blend);
                v.rotation = v.rotation.slerp(target.target_rot, blend);
            }
            let (yaw, pitch, roll) = v.rotation.to_euler(glam::EulerRot::YXZ);
            v.yaw = yaw;
            v.pitch = pitch;
            v.roll = roll;
        }
        for rp in &mut self.remote_pedestrians {
            let Some(target) = self.remote_ped_targets.get_mut(&rp.peer_id) else {
                continue;
            };
            if target.age_sec < 0.25 {
                let extrap_dt = dt.min(0.25 - target.age_sec);
                target.target_pos += target.target_vel * extrap_dt;
            }
            target.age_sec = (target.age_sec + dt).min(1.0);
            if rp.position.distance(target.target_pos) > 12.0 {
                rp.position = target.target_pos;
                rp.yaw = target.target_yaw;
            } else {
                rp.position = rp.position.lerp(target.target_pos, blend);
                let dy = (target.target_yaw - rp.yaw + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                rp.yaw += dy * blend;
            }
        }
    }

    /// Online, every machine would put its own player on the same first marker. `place` is the
    /// player's place in the room, `in_team` among the players of the same team.
    pub fn place_for_match(&mut self, place: usize, in_team: usize) {
        if self.mission_runtime.is_some() || self.mode_runtime.match_time > 15. {
            return;
        }
        let Some(index) = self.player_vehicle_index() else {
            return;
        };
        // The world loader (0x100d6436) drops the teams' markers in every other mode.
        let bases = self.mode_runtime.mode == GameMode::CaptureTheTrout;
        let others: Vec<_> = self.vehicles.iter().map(|v| (v.id, v.position)).collect();
        let car = &self.vehicles[index];
        let (team, turn) = if bases {
            (car.team, in_team)
        } else {
            (0, place)
        };
        let own: Vec<_> = self
            .world
            .spawn_points
            .iter()
            .filter(|p| p.team == team)
            .collect();
        let (mut pos, rot) = if own.is_empty() {
            pick_team_spawn(&self.world, car.team, bases, &others, car.id, place)
        } else {
            let marker = own[turn % own.len()];
            (marker.position, marker.rotation)
        };
        pos.y = self.world.sample_ground(pos).height + 0.08;
        self.vehicles[index].reset_at(pos, rot);
    }

    pub fn respawn_player_vehicle(&mut self) {
        let is_team_mode = self.mode_runtime.mode == GameMode::CaptureTheTrout;
        let held = self.mission_runtime.is_some()
            && self.player_control == ControlMode::OnFoot
            && self
                .vehicles
                .first()
                .is_some_and(|v| v.occupied && v.is_active() && v.mission_driver.is_some());
        let (p_vid, p_team) = self
            .player_vehicle_index()
            .map(|i| (self.vehicles[i].id, self.vehicles[i].team))
            .or_else(|| {
                self.vehicles.first().map(|v| {
                    (
                        v.id,
                        self.mission_runtime
                            .as_ref()
                            .and_then(|rt| rt.user_team)
                            .or(self.pedestrian.driver_team)
                            .unwrap_or(v.team),
                    )
                })
            })
            .unwrap_or((1, if is_team_mode { 1 } else { 0 }));
        let living: Vec<(u32, Vec3)> = self
            .vehicles
            .iter()
            .filter(|v| !v.destroyed)
            .map(|v| (v.id, v.position))
            .collect();
        let (mut pos, rot) = pick_team_spawn(
            &self.world,
            p_team,
            is_team_mode,
            &living,
            if held { 0 } else { p_vid },
            self.sim_time as usize,
        );
        pos.y = self.world.sample_ground(pos).height + 0.08;
        let index = if let Some(i) = self.player_vehicle_index() {
            i
        } else if let Some(first) = self.vehicles.first_mut() {
            if let Some(rt) = &mut self.mission_runtime {
                // A live scripted driver still owns this chassis. Respawn
                // USER at the chosen spawn without erasing or moving them.
                if held {
                    self.pedestrian = PedestrianState {
                        position: pos.with_y(self.world.sample_ground(pos).height),
                        yaw: rot.to_euler(glam::EulerRot::YXZ).0,
                        health: self.pedestrian.max_health,
                        max_health: self.pedestrian.max_health,
                        ..Default::default()
                    };
                    self.push_helper("Respawned on foot!".to_string());
                    return;
                }
                rt.board_respawn(first, self.events.len());
            } else {
                first.team = p_team;
                first.seat_driver(true, None);
            }
            self.player_control = ControlMode::InVehicle(first.id);
            self.sync_driver_teams();
            0
        } else {
            return;
        };
        self.vehicles[index].reset_at(pos, rot);
        let now = f64::from(self.sim_time) + self.special_time_residual;
        self.emitters.retire_mounts(self.vehicles[index].id);
        self.vehicles[index].reset_replacement_state(
            &mut self.vehicle_weapons[index],
            &mut self.vehicle_specials[index],
            now,
        );
        self.target_lock = TargetLockState::default();
        self.finish_player_respawn();
        self.push_helper("Vehicle respawned!".to_string());
    }

    fn finish_player_respawn(&mut self) {
        self.interaction_delay = 0.;
        self.pedestrian.health = self.pedestrian.max_health;
        self.pedestrian.anim_time = 0.;
        self.pedestrian.anim_state = PedAnimState::Locomotion;
        self.pedestrian.fall_origin = None;
        self.pedestrian.thrown_by = None;
        self.reset_boarding_controls();
        // The manager reuses the PEDO and its +0x398 targeting object.
        // Revalidate from the new position before starting a fresh lock.
        let targeted_vehicle_id = (self.target_lock.targeted_vehicle_id)
            .filter(|&id| (self.target_body(id)).is_some_and(|v| self.player_target_valid(v)));
        self.target_lock = TargetLockState {
            targeted_vehicle_id,
            ..Default::default()
        };
        self.lock_seeker = None;
        self.target_idle = 0.;
        self.target_view_expired = false;
    }

    // Ours, not the original's: its level shot passes over every low car.
    // Tilt toward the nearest car in line; the heading stays the player's.
    /// Lost Feature: the fist reaches the nearest person in front, or thuds on a car.
    fn land_punch(&mut self) {
        let feet = self.pedestrian.position;
        let ahead = Quat::from_rotation_y(self.pedestrian.yaw) * Vec3::Z;
        let fist = feet + Vec3::Y * 1.2 + ahead * 0.8;
        let struck = self
            .remote_pedestrians
            .iter()
            .filter(|p| !p.is_dead())
            .map(|p| (p.peer_id, p.position, p.position - feet))
            .filter(|(.., to)| {
                let flat = to.with_y(0.);
                to.y.abs() < 1. && flat.length() < 1.7 && flat.dot(ahead) > 0.5 * flat.length()
            })
            .min_by(|a, b| a.2.length_squared().total_cmp(&b.2.length_squared()));
        if let Some((target_id, at, _)) = struck {
            self.events.push(SimEvent::VehicleHit {
                target_id,
                attacker_id: self.vehicles.first().map_or(1, |v| v.id),
                damage: 10.,
                position: at + Vec3::Y * 1.2,
                weapon_class: WeaponClass::Slug,
                from_handgun: true,
                person: true,
            });
        }
        let on_car = || {
            self.vehicles.iter().any(|v| {
                let local = v.rotation.inverse() * (fist - v.position);
                let near = local.clamp(v.spec.bbox_min, v.spec.bbox_max);
                local.distance(near) < 0.4
            })
        };
        if struck.is_some() || on_car() {
            self.events.push(SimEvent::GateSound {
                sound: "phitvehi.wav".into(),
                position: fist,
            });
        }
    }

    /// Drivers, guns and people a shot can be drawn to (0x101bc90e).
    fn aim_points(&self) -> Vec<weapons::AimPoint> {
        // The list holds drivers, not cars (0x1009187f).
        let drivers = self
            .vehicles
            .iter()
            .filter(|v| v.is_active() && v.occupied)
            .map(weapons::AimPoint::car);
        let guns = self.mission_runtime.iter().flat_map(|rt| rt.bunker_aims());
        let walker = (self.player_control == ControlMode::OnFoot && self.pedestrian.health > 0.)
            .then(|| weapons::AimPoint::person(u32::MAX, self.pedestrian.position));
        let others = self
            .remote_pedestrians
            .iter()
            .map(|p| weapons::AimPoint::person(p.peer_id, p.position));
        drivers.chain(guns).chain(walker).chain(others).collect()
    }

    /// 0x1007b56e, 0x1009b259: a handgun round gets the same help as the guns of a car.
    /// The gun of a car that fired a shot seen at `at`.
    pub fn gun_near(&self, vehicle: u32, class: WeaponClass, at: Vec3) -> Option<&WeaponSlot> {
        let i = self.vehicles.iter().position(|v| v.id == vehicle)?;
        let slots = self.vehicle_weapons.get(i)?;
        slots.get(weapons::gun_near(&self.vehicles[i], slots, class, at)?)
    }

    /// 0x1007afa0: the driver's arm takes two thirds of a second to come out of the window, and
    /// as long to go back in, before the pistol can fire.
    fn reach_out(&mut self, side: Option<f32>, dt: f32) -> bool {
        let (out, reach) = &mut self.window_arm;
        match side.map(f32::signum) {
            Some(side) if side == *out || *reach <= 0.0 => {
                let ready = side == *out && *reach >= pedestrian::ARM_OUT;
                *out = side;
                *reach = (*reach + dt).min(pedestrian::ARM_OUT);
                ready
            }
            _ => {
                *reach = (*reach - dt).max(0.0);
                false
            }
        }
    }

    fn handgun_aim(&self, origin: Vec3, dir: Vec3, up: Vec3, owner: u32) -> Vec3 {
        let points = self.aim_points();
        weapons::assisted_aim(
            origin,
            dir,
            up,
            owner,
            points.into_iter().map(|p| (p.id, p.at)),
        )
    }

    // Story reboarding and maps with no melee markers have no reservation manager.
    fn foot_death(&mut self) {
        // A mission's own script sees the dead player and ends the mission.
        if self.mission_runtime.is_none() && self.world.spawn_points.is_empty() {
            self.pedestrian.health = self.pedestrian.max_health;
            self.respawn_player_vehicle();
        } else {
            self.pedestrian.health = 0.;
            // A hard landing has already started the fall.
            if self.pedestrian.anim_state != PedAnimState::Collapse {
                self.pedestrian.collapse();
            }
        }
    }

    pub fn set_local_ping_ms(&mut self, ping_ms: u32) {
        if let Some(pidx) = self.player_vehicle_index() {
            self.set_ping_ms(self.vehicles[pidx].id, ping_ms);
        }
    }

    /// The time a player's messages take, for the score sheet.
    pub fn set_ping_ms(&mut self, vehicle_id: u32, ping_ms: u32) {
        let mut rows = self.mode_runtime.scores.iter_mut();
        if let Some(row) = rows.find(|r| r.vehicle_id == vehicle_id) {
            row.ping_ms = ping_ms;
        }
    }

    pub fn set_local_team(&mut self, team: i32) {
        // N2: allow team = 0 for FFA rooms so client matches server/peers instead of clamping to Blue (1)
        let clamped = team.clamp(0, 4);
        let id = if let Some(pidx) = self.player_vehicle_index() {
            self.vehicles[pidx].team = clamped;
            self.vehicles[pidx].id
        } else {
            self.pedestrian.driver_team = Some(clamped);
            let Some(car) = self.vehicles.first() else {
                return;
            };
            car.id
        };
        self.balance_mp_bots();
        let rows = &mut self.mode_runtime.scores;
        if let Some(row) = rows.iter_mut().find(|r| r.vehicle_id == id) {
            row.team = clamped;
        }
    }

    pub fn set_match_options(&mut self, time_limit_min: u32, potato_timer_sec: u32) {
        self.match_time_limit_min = time_limit_min;
        if potato_timer_sec >= 10 {
            self.match_potato_timer_sec = potato_timer_sec;
        }
        self.apply_persisted_match_options();
    }

    /// Retail's hidden `Gravity_Scale`, as an arena option. Missions keep stock gravity.
    pub fn set_low_gravity(&mut self, on: bool) {
        self.low_gravity = on && self.mission_runtime.is_none();
        self.world.set_low_gravity(self.low_gravity);
    }

    /// The map mine of 1999 (`Land_Mine_Object`, 0x1008a840): strength 5000, so a blast of 12.5 m.
    /// No map places one, and its own trigger forgot to ignore the sign of the distance, so it went
    /// off for cars far away. Ours waits for a car to drive over it. Offline arenas only.
    pub fn set_land_mines(&mut self, on: bool) {
        self.land_mines = on && self.mission_runtime.is_none() && self.local_peer_id.is_none();
        self.hazards
            .retain(|h| h.owner_vehicle_id != weapons::LAND_MINE_OWNER);
        if !self.land_mines {
            return;
        }
        let spawns: Vec<Vec3> = (self.world.spawn_points.iter().map(|s| s.position))
            .chain(self.vehicles.iter().map(|v| v.position))
            .collect();
        let mut laid: Vec<Vec3> = Vec::new();
        let mut seed = 0x1999_u32;
        let mut part = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32
        };
        for try_no in 0..2000 {
            if laid.len() == 24 || spawns.is_empty() {
                break;
            }
            let from = spawns[try_no % spawns.len()];
            let (angle, far) = (part() * std::f32::consts::TAU, 25.0 + part() * 135.0);
            let at = from + Vec3::new(angle.cos(), 0.0, angle.sin()) * far;
            let ground = self.world.sample_ground_below(at, from.y + 6.0);
            let at = at.with_y(ground.height);
            let inside = (64.0..=4032.0).contains(&at.x) && (64.0..=4032.0).contains(&at.z);
            let body = at + Vec3::Y * 0.1;
            if !inside
                || ground.normal.y < 0.97
                || (at.y - from.y).abs() > 6.0
                || (self.world.resolve_horizontal_collision(body, 2.5, 0.9)).is_some()
                || spawns.iter().any(|s| s.distance(at) < 18.0)
                || laid.iter().any(|m| m.distance(at) < 20.0)
            {
                continue;
            }
            laid.push(at);
            let id = self.next_id;
            self.next_id += 1;
            self.hazards.push(Hazard {
                fire_strip: None,
                mine_sensor_is_driver: false,
                source_driver: None,
                id,
                owner_vehicle_id: weapons::LAND_MINE_OWNER,
                kind: HazardKind::ProximityMine,
                position: at,
                radius: 2.0,
                damage: 5000.0,
                remaining_life: f32::MAX,
                arm_delay: 0.,
                cosmetic: false,
            });
        }
    }

    /// Two of these weathers ship in the DLL but no map uses them. Missions keep their own.
    pub fn set_lost_weather(&mut self, kind: i82_formats::ascii::WeatherKind) {
        self.lost_weather = if self.mission_runtime.is_none() {
            kind
        } else {
            Default::default()
        };
        self.world.set_weather(self.lost_weather);
    }

    pub fn set_condition_limit(&mut self, condition_limit: u32) {
        self.match_condition_limit = condition_limit.min(999);
        self.apply_persisted_match_options();
    }

    /// Configure two to four teams in Kill Fest, Scored or Race, or zero for FFA.
    pub fn set_team_count(&mut self, team_count: u8) {
        let next = if team_count >= 2 {
            team_count.clamp(2, 4)
        } else {
            0
        };
        if next == self.match_team_count {
            return;
        }
        self.match_team_count = next;
        if self.mission_runtime.is_none() && self.mode_runtime.mode.has_team_choice() {
            self.set_game_mode(self.requested_mode);
        } else {
            self.apply_persisted_match_options();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn spawn_remote_projectile(
        &mut self,
        owner_vehicle_id: u32,
        origin: Vec3,
        velocity: Vec3,
        damage: f32,
        splash_radius: f32,
        sound: String,
        weapon_class: Option<&str>,
        target_peer_id: Option<u32>,
    ) {
        if weapon_class == Some(WeaponClass::Flame.slug())
            && self.hold_remote_flame(owner_vehicle_id, origin)
        {
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let marked = origin;
        let class = weapon_class.map(WeaponClass::from_slug).unwrap_or_else(|| {
            if splash_radius > 1.0 {
                WeaponClass::Rocket
            } else {
                WeaponClass::Slug
            }
        });
        let local_target = target_peer_id
            .map(|tid| self.from_wire_vid(tid))
            .filter(|&tid| tid > 0);
        // The wire velocity is already in world space. Recover the fuse
        // and launch mode without firing a second time or drawing gun RNG.
        // Slug also covers the handgun, so leave unidentified shots alone.
        let owner = self.vehicles.iter().position(|v| v.id == owner_vehicle_id);
        if let Some(i) = owner.filter(|_| !sound.starts_with("h45")) {
            // The gun nearest to where the shot started is the one that kicks.
            let slots = self.vehicle_weapons.get(i).map_or(&[][..], Vec::as_slice);
            if let Some(slot) = weapons::gun_near(&self.vehicles[i], slots, class, origin) {
                let slot = &mut self.vehicle_weapons[i][slot];
                slot.shots = slot.shots.wrapping_add(1);
            }
        }
        let mut flight = weapons::FlightState::default();
        let mut remaining_life = match class {
            WeaponClass::OrbitalUplink => weapons::LARS_DELAY,
            WeaponClass::Mortar => 15.,
            WeaponClass::DropperPaint => weapons::paint_life(id, origin),
            _ => 2.,
        };
        let mut max_speed = if class == WeaponClass::DropperPaint {
            remaining_life
        } else {
            velocity.length().max(100.)
        };
        if class != WeaponClass::Slug && class.is_round() {
            let slots = owner.and_then(|i| self.vehicle_weapons.get(i));
            if let Some((range, speed)) = self
                .catalog
                .replay_profile(class, slots.map_or(&[], Vec::as_slice))
            {
                remaining_life = weapons::FlightState::lifetime(range, speed);
                max_speed = speed;
            }
            let carrier = owner.map(|i| &self.vehicles[i]);
            flight = if class == WeaponClass::AcidThrower {
                carrier.map_or_else(weapons::FlightState::default, |v| {
                    weapons::FlightState::acid(velocity - v.velocity)
                })
            } else {
                weapons::FlightState::launch(
                    class,
                    origin,
                    velocity.normalize_or(Vec3::Z),
                    carrier.map_or(Vec3::X, |v| v.rotation * Vec3::X),
                    velocity,
                    &self.world,
                )
            };
        }
        self.projectiles.push(Projectile {
            id,
            owner_vehicle_id,
            class,
            // The wire carries the marked ground point. The beam comes down onto it.
            position: if class == WeaponClass::OrbitalUplink {
                marked - velocity * weapons::LARS_DELAY
            } else {
                origin
            },
            velocity,
            max_speed,
            damage,
            splash_radius,
            remaining_life,
            target_vehicle_id: local_target,
            cosmetic: true,
            from_handgun: false,
            flight,
        });
        let start = self.events.len();
        self.events.push(SimEvent::WeaponFired {
            vehicle_id: owner_vehicle_id,
            class,
            sound,
            position: origin,
            projectile_id: None,
        });
        self.keep_net_events(start);
    }

    /// The mount next to where the other player's flames start burns on until the news stop.
    fn hold_remote_flame(&mut self, owner: u32, origin: Vec3) -> bool {
        let Some(car) = self.vehicles.iter().position(|v| v.id == owner) else {
            return false;
        };
        let shooter = &self.vehicles[car];
        let far = |slot: &WeaponSlot| {
            let muzzle = slot.muzzle(shooter, slot.bore(shooter), &self.world);
            muzzle.distance_squared(origin)
        };
        let mount = self.vehicle_weapons.get(car).and_then(|slots| {
            let throwers = slots.iter().enumerate();
            throwers
                .filter(|(_, s)| s.class == WeaponClass::Flame)
                .min_by(|a, b| far(a.1).total_cmp(&far(b.1)))
        });
        let Some((mount, _)) = mount else {
            return false;
        };
        let held = |f: &&mut (u32, usize, f32)| f.0 == owner && f.1 == mount;
        match self.remote_flames.iter_mut().find(held) {
            Some(flame) => flame.2 = REMOTE_FLAME_SECONDS,
            None => self
                .remote_flames
                .push((owner, mount, REMOTE_FLAME_SECONDS)),
        }
        true
    }

    fn burn_remote_flames(&mut self, dt: f32) {
        let mut held = std::mem::take(&mut self.remote_flames);
        held.retain_mut(|(owner, mount, left)| {
            *left -= dt;
            let Some(car) = self.vehicles.iter().position(|v| v.id == *owner) else {
                return false;
            };
            let shooter = &self.vehicles[car];
            let slot = self.vehicle_weapons.get(car).and_then(|s| s.get(*mount));
            let Some(slot) = slot.filter(|s| s.class == WeaponClass::Flame) else {
                return false;
            };
            if *left <= 0. || shooter.destroyed {
                return false;
            }
            let id = self.next_id;
            self.next_id += 1;
            let (position, velocity) = self.emitters.replay_flame(slot, shooter, &self.world, id);
            self.projectiles.push(Projectile {
                id,
                owner_vehicle_id: *owner,
                class: WeaponClass::Flame,
                position,
                velocity,
                max_speed: 100.,
                damage: 0.,
                splash_radius: 0.,
                remaining_life: 2.,
                target_vehicle_id: None,
                cosmetic: true,
                from_handgun: false,
                flight: Default::default(),
            });
            self.events.push(SimEvent::WeaponFired {
                vehicle_id: *owner,
                class: WeaponClass::Flame,
                sound: slot.firing_sound.clone(),
                position,
                projectile_id: None,
            });
            true
        });
        self.remote_flames = held;
    }

    // The on-foot player has no chassis to carry the mission damage guard.
    fn match_finished(&self) -> bool {
        self.mode_runtime.match_over && self.mission_runtime.is_none()
    }

    // 0x100d87f3 also spares the walker from the verdict on.
    fn user_invincible(&self) -> bool {
        (self.local_peer_id.is_none() && self.cheat_god_mode)
            || self.match_finished()
            || self
                .mission_runtime
                .as_ref()
                .is_some_and(|rt| rt.is_invincible("USER"))
    }

    // The host already charged the loss, so nothing is scored here.
    fn detonate_potato(&mut self) {
        let on_foot = self.player_control == ControlMode::OnFoot;
        let index = self.player_vehicle_index().unwrap_or(0);
        let Some(car) = self.vehicles.get_mut(index) else {
            return;
        };
        if on_foot && self.pedestrian.health <= 0. || !on_foot && car.destroyed {
            return;
        }
        let target_id = car.id;
        let position = if on_foot {
            self.pedestrian.position
        } else {
            car.destroy();
            car.potato_blast = true;
            car.position
        };
        if on_foot {
            self.foot_death();
        }
        self.events.push(SimEvent::PotatoDetonated {
            vehicle_id: target_id,
        });
        self.events.push(SimEvent::VehicleDestroyed {
            target_id,
            attacker_id: None,
            position,
            message: "You held the hot potato too long!".to_string(),
            on_foot,
        });
    }

    fn headshot_kill(&mut self, index: usize, attacker: u32, firing: Option<i32>) {
        let id = self.vehicles[index].id;
        self.vehicles[index].horn_time = 15.;
        self.events.push(SimEvent::HelperMessage(format!(
            ".45 headshot killed {}!",
            self.vehicles[index].driver_name
        )));
        self.events.push(SimEvent::DriverKilled {
            vehicle_id: id,
            attacker_id: attacker,
        });
        self.record_kill_for_team(
            id,
            Some(attacker),
            modes::KillTeams {
                mission: self.mission_runtime.is_some(),
                firing,
                ..Default::default()
            },
        );
        if self.player_control == ControlMode::InVehicle(id) {
            self.respawn_player_vehicle();
        } else if let Some(rt) = &mut self.mission_runtime {
            rt.kill_driver(&mut self.vehicles[index]);
        } else {
            let car = &mut self.vehicles[index];
            car.driver_lost |= std::mem::take(&mut car.occupied);
        }
    }

    /// The Respawn button while wrecked or dead. Same as pressing fire there.
    pub fn request_respawn(&mut self) {
        self.respawn_requested = true;
    }

    /// The flames of every flame thrower that is burning now.
    pub fn flame_ribbons(&self) -> impl Iterator<Item = weapons::FlameRibbon> + '_ {
        self.emitters.flame_ribbons()
    }

    /// The bright middle of each burning jet.
    pub fn flame_cores(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.emitters.flame_cores()
    }

    /// Where the jets of flame throwers end in something.
    pub fn flame_hits(&self) -> impl Iterator<Item = Vec3> + '_ {
        self.emitters.flame_hits()
    }

    /// Transmission, engine, suspension, brakes, as on the HUD.
    pub fn damage_lamps(&self) -> [bool; 4] {
        self.damage_lamps.lit
    }

    /// Everybody else's car doors. A dead or wrecked driver does not get out.
    fn hear_car_doors(&mut self) {
        for v in &self.vehicles {
            if v.destroyed || v.regen.is_some() || v.mission_hidden || v.driver_dead {
                self.seated.remove(&v.id);
                continue;
            }
            let now = (v.occupied, v.is_player);
            let Some(before) = self.seated.insert(v.id, now) else {
                continue;
            };
            if before.0 != now.0 && !before.1 && !now.1 {
                self.events.push(SimEvent::CarDoor {
                    position: v.position,
                    boarding: now.0,
                });
            }
        }
    }

    /// Radar and heat, whether each lamp is in the bright half of its blinking.
    pub fn seeker_lamps(&self) -> [bool; 2] {
        self.seeker_lamps.lit
    }

    /// Alarms that go on for as long as they last: a missile on its way, and fire or oil.
    pub fn alarm_tones(&self) -> [bool; 2] {
        self.alarm_tones
    }

    /// Wrecked in a car or dead on foot, waiting to come back.
    pub fn awaiting_respawn(&self) -> bool {
        match self.player_control {
            ControlMode::OnFoot => self.pedestrian.health <= 0.,
            ControlMode::InVehicle(_) => self
                .player_vehicle_index()
                .is_some_and(|i| self.vehicles[i].destroyed),
        }
    }

    /// A hit on the car this player left parked. Nobody dies with it, so nothing is scored.
    pub fn apply_remote_parked_damage(
        &mut self,
        attacker_id: u32,
        amount: f32,
        weapon_class: Option<&str>,
    ) {
        if self.player_control != ControlMode::OnFoot {
            return self.apply_remote_damage(attacker_id, amount, weapon_class);
        }
        let Some(car) = self.vehicles.first_mut().filter(|car| !car.destroyed) else {
            return;
        };
        let start = self.events.len();
        let wclass = weapon_class
            .map(WeaponClass::from_slug)
            .unwrap_or(WeaponClass::Slug);
        let hit = weapons::remote_hit(car, attacker_id, wclass, false, amount, &mut self.events);
        if let Some((_, true)) = hit {
            self.events.push(SimEvent::VehicleDestroyed {
                target_id: car.id,
                attacker_id: Some(attacker_id),
                position: car.position,
                message: "Your parked car was destroyed!".to_string(),
                on_foot: false,
            });
        }
        self.keep_net_events(start);
    }

    // Only this machine knows that our car burned out or crashed, so nobody else reports whom the
    // blast hurt. Hits credited to us or our bots are reported like any other shot.
    fn report_wreck_blast(&mut self, wreck: usize, start: usize) {
        if self.remote_vehicle_ids.contains(&self.vehicles[wreck].id) {
            return;
        }
        let own = self.vehicles[0].id;
        let hits: Vec<_> = self.events[start..]
            .iter()
            .filter_map(|e| match e {
                SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    damage,
                    ..
                } if self.remote_vehicle_ids.contains(target_id)
                    && *attacker_id != own
                    && !self.is_host_bot(*attacker_id) =>
                {
                    Some(SimEvent::WreckBlastHit {
                        target_id: *target_id,
                        attacker_id: *attacker_id,
                        damage: *damage,
                    })
                }
                _ => None,
            })
            .collect();
        self.events.extend(hits);
    }

    /// Another player's burned-out wreck hurt our car, or a computer driver we host.
    /// `attacker_id` lit the wreck. It can be ourselves, or 0 for nobody.
    pub fn apply_remote_wreck_blast(&mut self, bot_id: Option<u32>, attacker_id: u32, amount: f32) {
        let attacker_id = self.from_wire_vid(attacker_id);
        let class = Some(WeaponClass::Rocket.slug());
        match bot_id {
            Some(id) => self.hit_host_bot(id, attacker_id, amount, class),
            None => self.apply_remote_parked_damage(attacker_id, amount, class),
        }
    }

    /// The push that goes with the first damage report of this step to the car's owner.
    pub fn take_net_push(&mut self, target_id: u32) -> Option<Vec3> {
        let car = self.vehicles.iter_mut().find(|v| v.id == target_id)?;
        Some(std::mem::take(&mut car.net_push)).filter(|push| *push != Vec3::ZERO)
    }

    /// A cannon or blast that another player saw hit our car, or a computer driver we host.
    pub fn apply_remote_push(&mut self, bot_id: Option<u32>, push: Vec3) {
        let car = match bot_id {
            Some(id) if self.is_host_bot(id) => self.vehicles.iter_mut().find(|v| v.id == id),
            Some(_) => None,
            None => {
                let own = self.player_vehicle_index().unwrap_or(0);
                self.vehicles.get_mut(own)
            }
        };
        if let Some(car) = car.filter(|car| car.is_active())
            && push.is_finite()
        {
            // 0x10079ef0 caps one blast at 15000; a salvo can add up.
            weapons::apply_impulse(car, push.clamp_length_max(60_000.));
        }
    }

    pub fn apply_remote_damage(
        &mut self,
        attacker_id: u32,
        amount: f32,
        weapon_class: Option<&str>,
    ) {
        let start = self.events.len();
        self.take_remote_damage(attacker_id, amount, weapon_class);
        self.keep_net_events(start);
    }

    // Without this copy the next step clears the death, and no peer hears of it.
    fn keep_net_events(&mut self, start: usize) {
        for index in start..self.events.len() {
            let event = self.events[index].clone();
            match &event {
                SimEvent::FeedMessage(message) => self.push_feed(message.clone()),
                SimEvent::HelperMessage(message) => self.push_helper(message.clone()),
                _ => {}
            }
            self.net_events.push(event);
        }
    }

    fn take_remote_damage(&mut self, attacker_id: u32, amount: f32, weapon_class: Option<&str>) {
        if weapon_class == Some(weapons::POTATO_SLUG) {
            self.detonate_potato();
            return;
        }
        let from_handgun = weapon_class == Some(weapons::HANDGUN_SLUG);
        let wclass = weapon_class
            .map(WeaponClass::from_slug)
            .unwrap_or(WeaponClass::Slug);
        if self.player_control == ControlMode::OnFoot {
            if self.pedestrian.health <= 0. {
                return;
            }
            // P1: incoming remote damage while on foot hurts the pedestrian directly
            // The acid callback exits on every non-VHCL (0x1019ea12).
            if wclass == WeaponClass::AcidThrower {
                return;
            }
            let amount = wclass.contact_damage(amount);
            if amount > 0.0 && !self.user_invincible() {
                let ped_dmg = difficulty::pedestrian_damage(amount, 1.);
                self.pedestrian.health = (self.pedestrian.health - ped_dmg).max(0.0);
                self.events.push(SimEvent::PedestrianShot {
                    position: self.pedestrian.position,
                    damage: amount,
                });
                if self.pedestrian.health <= 0.0 {
                    let p_vid = self.vehicles.first().map(|v| v.id).unwrap_or(1);
                    let pos = self.pedestrian.position;
                    self.events.push(SimEvent::VehicleDestroyed {
                        target_id: p_vid,
                        attacker_id: Some(attacker_id),
                        position: pos,
                        message: "You were gunned down on foot!".to_string(),
                        on_foot: true,
                    });
                    self.record_kill_for_team(
                        p_vid,
                        Some(attacker_id),
                        modes::KillTeams {
                            on_foot: true,
                            ..Default::default()
                        },
                    );
                    self.foot_death();
                }
            }
            return;
        }
        if let Some(pidx) = self.player_vehicle_index() {
            let vid = self.vehicles[pidx].id;
            let pos = self.vehicles[pidx].position;
            let Some((damage, killed)) = weapons::remote_hit(
                &mut self.vehicles[pidx],
                attacker_id,
                wclass,
                from_handgun,
                amount,
                &mut self.events,
            ) else {
                return;
            };
            self.vehicles[pidx]
                .threats
                .register_damage(&mut self.next_status_id);
            self.vehicles[pidx].register_magma(&mut self.next_field_id);
            self.events.push(SimEvent::VehicleHit {
                target_id: vid,
                attacker_id,
                damage,
                position: pos,
                weapon_class: wclass,
                from_handgun,
                person: false,
            });
            if killed {
                self.events.push(SimEvent::VehicleDestroyed {
                    target_id: vid,
                    attacker_id: Some(attacker_id),
                    position: pos,
                    message: "You were roasted in a burning wreck!".to_string(),
                    on_foot: false,
                });
                self.record_kill(vid, Some(attacker_id));
            }
            if self.vehicles[pidx].headshot_hit.take().is_some() && !killed {
                self.headshot_kill(pidx, attacker_id, None);
            }
        }
    }

    pub fn apply_remote_bot_damage(
        &mut self,
        target_id: u32,
        attacker_id: u32,
        amount: f32,
        weapon_class: Option<&str>,
        person: bool,
    ) {
        if !self.remote_vehicle_ids.contains(&attacker_id) {
            return;
        }
        if person && self.is_host_bot(target_id) {
            let class = weapon_class.map_or(WeaponClass::Slug, WeaponClass::from_slug);
            let start = self.events.len();
            self.hit_bot_on_foot(target_id, attacker_id, amount, class);
            self.keep_net_events(start);
        } else {
            self.hit_host_bot(target_id, attacker_id, amount, weapon_class);
        }
    }

    fn hit_host_bot(
        &mut self,
        target_id: u32,
        attacker_id: u32,
        amount: f32,
        weapon_class: Option<&str>,
    ) {
        if !self.is_host_bot(target_id) {
            return;
        }
        let Some(v) = self
            .vehicles
            .iter_mut()
            .find(|v| v.id == target_id && v.is_active())
        else {
            return;
        };
        let class = weapon_class
            .map(WeaponClass::from_slug)
            .unwrap_or(WeaponClass::Slug);
        let start = self.events.len();
        let from_handgun = weapon_class == Some(weapons::HANDGUN_SLUG);
        let hit = weapons::remote_hit(
            v,
            attacker_id,
            class,
            from_handgun,
            amount,
            &mut self.events,
        );
        v.threats.register_damage(&mut self.next_status_id);
        v.register_magma(&mut self.next_field_id);
        let headshot = v.headshot_hit.take().is_some();
        let (position, name) = (v.position, v.driver_name.clone());
        if let Some((_, true)) = hit {
            self.events.push(SimEvent::VehicleDestroyed {
                target_id,
                attacker_id: Some(attacker_id),
                position,
                message: format!("{name} roasted in a burning wreck!"),
                on_foot: false,
            });
            self.record_kill(target_id, Some(attacker_id));
        } else if headshot && let Some(i) = self.vehicles.iter().position(|v| v.id == target_id) {
            self.headshot_kill(i, attacker_id, None);
        }
        self.keep_net_events(start);
    }

    pub fn record_remote_kill(&mut self, victim_peer_id: u32, attacker_peer_id: Option<u32>) {
        // N1: dying local player already recorded their own death locally in step();
        // ignore echoed peer_killed for self so deaths/team scores are never doubled.
        if Some(victim_peer_id) == self.local_peer_id {
            return;
        }
        let vid = self.from_wire_vid(victim_peer_id);
        if vid == 0 {
            return;
        }
        let aid = attacker_peer_id
            .map(|id| self.from_wire_vid(id))
            .filter(|&id| id > 0);
        // Network commands arrive between ticks. Preserve the new feed lines
        // before the next step clears the event buffer.
        let start = self.events.len();
        self.record_kill(vid, aid);
        for index in start..self.events.len() {
            if let SimEvent::FeedMessage(message) = &self.events[index] {
                self.push_feed(message.clone());
            }
        }
    }

    // A kill still needs the body's place. Everyone else only meets the living.
    fn objective_pedestrians(&self, with_dead: bool) -> Vec<modes::FootActor> {
        if !matches!(
            self.mode_runtime.mode,
            GameMode::CaptureTheTrout | GameMode::HotPotato
        ) {
            return Vec::new();
        }
        let mut feet = Vec::new();
        if self.player_control == ControlMode::OnFoot
            && (with_dead || self.pedestrian.health > 0.)
            && let Some(car) = self.vehicles.first()
        {
            feet.push(modes::FootActor {
                id: car.id,
                team: self.pedestrian.driver_team.unwrap_or(car.team),
                position: self.pedestrian.position,
                alive: self.pedestrian.health > 0.,
            });
        }
        feet.extend(
            self.remote_pedestrians
                .iter()
                .filter(|p| with_dead || !p.is_dead())
                .map(|p| modes::FootActor {
                    id: p.peer_id,
                    team: p.team,
                    position: p.position,
                    alive: !p.is_dead(),
                }),
        );
        feet
    }

    fn record_kill(&mut self, victim: u32, attacker: Option<u32>) {
        self.record_kill_for_team(victim, attacker, modes::KillTeams::default());
    }

    fn record_kill_for_team(
        &mut self,
        victim: u32,
        attacker: Option<u32>,
        mut teams: modes::KillTeams,
    ) {
        // All bots play on the host's machine. A guest cannot tell host and bots
        // apart here, the host's own count corrects that.
        let local = self.local_peer_id.map_or(0, |id| self.from_wire_vid(id));
        let machine = |id: u32| {
            if self.is_host_bot(id) {
                local
            } else {
                id.min(FIRST_BOT_ID)
            }
        };
        teams.across = self.local_peer_id.is_some()
            && attacker.is_some_and(|id| machine(id) != machine(victim));
        let pedestrians = self.objective_pedestrians(true);
        // PEDO, CAR and BUNK call the named formatter only in Melee
        // mode 1 (0x1009ab0b, 0x10068014, 0x10052804). Objective
        // deaths have separate ledger messages.
        let vehicle = |id| self.vehicles.iter().find(|v| v.id == id);
        if let Some(target) = vehicle(victim) {
            if let Some(table) = &self.simtext {
                if self.mission_runtime.is_none() && self.mode_runtime.mode == GameMode::KillFest {
                    let viewer = self
                        .player_vehicle_index()
                        .or_else(|| (self.player_control == ControlMode::OnFoot).then_some(0))
                        .and_then(|i| self.vehicles.get(i))
                        .map(|v| v.id);
                    let foot = teams.on_foot
                        || self.remote_pedestrians.iter().any(|p| p.peer_id == victim);
                    if let Some(message) =
                        messages::death(table, target, attacker.and_then(vehicle), foot, viewer)
                    {
                        self.events.push(SimEvent::FeedMessage(message));
                    }
                }
            } else if attacker == Some(victim) {
                self.events.push(SimEvent::FeedMessage(format!(
                    "{} self-destructed!",
                    target.driver_name
                )));
            }
        }
        if let Some(killer) = attacker {
            self.score_solo_cash(victim, killer, &teams);
        }
        self.mode_runtime.record_kill_for_team(
            victim,
            attacker.filter(|&id| id != victim),
            teams,
            modes::Roster {
                cars: &self.vehicles,
                pedestrians: &pedestrians,
            },
            self.simtext.as_ref(),
            &mut self.events,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_remote_vehicle(
        &mut self,
        vehicle_id: u32,
        name: String,
        team: i32,
        vdf_file: String,
        pos: Vec3,
        rot: Quat,
        vel: Vec3,
        destroyed: bool,
    ) {
        let clean_vdf = vdf_file.trim().to_ascii_lowercase();
        let named = !clean_vdf.is_empty()
            && !clean_vdf.starts_with("custom_")
            && !clean_vdf.starts_with("remote_");
        if let Some(idx) = self.vehicles.iter().position(|v| v.id == vehicle_id) {
            let v = &mut self.vehicles[idx];
            let team_changed = v.team != team;
            let respawned = v.destroyed && !destroyed;
            v.driver_name = name;
            v.team = team;
            // Only named VDF application can distinguish an explicit
            // Lightning selection from a garage build's fallback pose.
            let custom = v.spec.vdf_file.starts_with("remote_");
            if named && clean_vdf != v.spec.vdf_file && !(custom && clean_vdf == "litstock.vdf") {
                // A stock-to-stock change can also precede its VFS data.
                // Don't expose the outgoing chassis and slots under a new tag.
                Self::replace_remote_spec(v, VehiclePhysicsSpec::fallback_muscle());
                v.stock_build = false;
                v.contact_damage_bonus = 0.;
                self.vehicle_weapons[idx].clear();
                self.vehicle_specials[idx].clear();
                v.spec.vdf_file = clean_vdf;
                self.stand_ins.insert(vehicle_id, 0.);
            }
            let smooth = self.remote_smoothing_enabled
                && !respawned
                && !destroyed
                && !v.destroyed
                && v.position.distance(pos) <= 12.0;
            v.velocity = vel;
            if smooth {
                let prev_ang = self
                    .remote_pose_targets
                    .get(&vehicle_id)
                    .map(|t| t.target_ang_vel)
                    .unwrap_or(v.angular_velocity);
                self.remote_pose_targets.insert(
                    vehicle_id,
                    RemotePoseTarget {
                        target_pos: pos,
                        target_rot: rot.normalize(),
                        target_vel: vel,
                        target_ang_vel: prev_ang,
                        age_sec: 0.0,
                    },
                );
            } else {
                v.position = pos;
                v.rotation = rot;
                let (yaw, pitch, roll) = rot.to_euler(glam::EulerRot::YXZ);
                v.yaw = yaw;
                v.pitch = pitch;
                v.roll = roll;
                self.remote_pose_targets.remove(&vehicle_id);
            }
            if destroyed {
                // A shooter's own shadow kill already showed this wreck.
                let shown = self
                    .remote_wrecks
                    .get(&vehicle_id)
                    .is_some_and(|t| self.sim_time - t < 3.);
                if !v.destroyed && !shown {
                    self.remote_wrecks.insert(vehicle_id, self.sim_time);
                    self.net_events.push(SimEvent::VehicleDestroyed {
                        target_id: vehicle_id,
                        attacker_id: None,
                        position: pos,
                        message: String::new(),
                        on_foot: false,
                    });
                }
                v.mark_wreck();
            } else {
                v.destroyed = false;
            }
            if respawned {
                // Restore the peer's transmitted motion after clearing wreck state.
                v.reset_at(pos, rot);
                v.velocity = vel;
                self.emitters.retire_mounts(v.id);
                v.reset_replacement_state(
                    &mut self.vehicle_weapons[idx],
                    &mut self.vehicle_specials[idx],
                    f64::from(self.sim_time) + self.special_time_residual,
                );
            }
            // 0x100a0685 excludes remote actors. A pose on a pad is
            // not evidence of a successful replacement on the owner.
            v.speed_mps = Vec3::new(vel.x, 0.0, vel.z).length();
            if team_changed {
                if let Some(row) = self
                    .mode_runtime
                    .scores
                    .iter_mut()
                    .find(|r| r.vehicle_id == vehicle_id)
                {
                    row.team = team;
                }
                self.balance_mp_bots();
            }
            return;
        }
        let mut spec = VehiclePhysicsSpec::fallback_muscle();
        if named {
            spec.vdf_file = clean_vdf;
        }
        let parked = parked_online::is_parked_id(vehicle_id);
        let mut v = VehicleState::spawn(vehicle_id, team, name, !parked, false, spec, pos, rot);
        v.velocity = vel;
        if destroyed {
            v.mark_wreck();
        }
        self.mode_runtime.ensure_score_row(&v);
        self.vehicles.push(v);
        self.vehicle_weapons.push(Vec::new());
        self.vehicle_specials.push(Vec::new());
        self.stand_ins.insert(vehicle_id, 0.);
        if !self.remote_vehicle_ids.contains(&vehicle_id) {
            self.remote_vehicle_ids.push(vehicle_id);
            // A delayed asset can outlive the entire arena. Only uniqueness
            // matters here. No simulation state is published through this counter.
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
            self.remote_generations
                .insert(vehicle_id, NEXT_GENERATION.fetch_add(1, Ordering::Relaxed));
            self.balance_mp_bots();
        }
    }

    pub fn remove_remote_vehicle(&mut self, vehicle_id: u32) {
        let removed_info = self
            .vehicles
            .iter()
            .position(|v| v.id == vehicle_id)
            .map(|idx| {
                let v = self.vehicles.remove(idx);
                self.vehicle_weapons.remove(idx);
                self.vehicle_specials.remove(idx);
                let position = v.objective_position();
                (v.driver_name, position)
            });
        self.remote_vehicle_ids.retain(|&id| id != vehicle_id);
        self.remote_generations.remove(&vehicle_id);
        self.remote_turrets.remove(&vehicle_id);
        self.stand_ins.remove(&vehicle_id);
        self.remote_pedestrians.retain(|p| p.peer_id != vehicle_id);
        self.balance_mp_bots();
        self.mode_runtime.disconnect_row(vehicle_id);

        if self
            .mode_runtime
            .remove_objective_holder(vehicle_id, removed_info.as_ref().map(|(_, pos)| *pos))
            && let Some((name, _)) = removed_info
        {
            self.push_helper(format!("{name} disconnected and dropped the trout!"));
        }
    }

    /// Whether the car behind [`Self::last_car_file`] carries a weapon or special.
    pub fn last_car_armed(&self) -> bool {
        let id = self.last_car.0.max(1);
        self.vehicles
            .iter()
            .position(|v| v.id == id)
            .is_some_and(|i| {
                !self.vehicle_weapons[i].is_empty() || !self.vehicle_specials[i].is_empty()
            })
    }

    /// File of the car the player last sat in, or of their parked one.
    pub fn last_car_file(&self) -> &str {
        if self.last_car.0 != 0 {
            return &self.last_car.1;
        }
        self.vehicles
            .iter()
            .find(|v| v.id == 1)
            .map_or("", |v| v.spec.vdf_file.as_str())
    }

    pub fn player_vehicle_index(&self) -> Option<usize> {
        match self.player_control {
            ControlMode::InVehicle(id) => self.vehicles.iter().position(|v| v.id == id),
            ControlMode::OnFoot => None,
        }
    }

    /// Continuous tire cues belong to the controlled car. A listener on
    /// foot must not keep playing the previous driver's last loop.
    pub fn player_tire_audio(&self) -> vehicle::TireAudio {
        self.player_vehicle_index()
            .filter(|&i| self.vehicles[i].is_active())
            .map(|i| self.vehicles[i].tire_audio)
            .unwrap_or_default()
    }

    pub fn player_position(&self) -> Vec3 {
        if let Some(idx) = self.player_vehicle_index() {
            self.vehicles[idx].position
        } else {
            self.pedestrian.position
        }
    }

    pub fn player_yaw(&self) -> f32 {
        if let Some(idx) = self.player_vehicle_index() {
            self.vehicles[idx].yaw
        } else {
            self.pedestrian.yaw
        }
    }

    pub fn force_exit_to_pedestrian(&mut self) -> bool {
        self.exit_to_pedestrian(true)
    }

    fn exit_to_pedestrian(&mut self, forced: bool) -> bool {
        let Some(idx) = self.player_vehicle_index() else {
            return false;
        };
        if !self.vehicles[idx].is_active() || !self.vehicles[idx].occupied {
            return false;
        }
        // A borrowed craft sinks to walking height by itself once nobody makes it climb.
        let car = &self.vehicles[idx];
        if !forced
            && car.spec.locomotion == ChassisLocomotion::HoverAircraft
            && car.position.y - self.world.sample_ground(car.position).height > 6.
        {
            self.push_feed("Too high to get out - let it sink first".to_string());
            return false;
        }
        let Some(mut ped) = self
            .pedestrian
            .dismount(&self.vehicles[idx], &self.world, forced)
        else {
            return false;
        };
        // Nobody drops out of a borrowed craft that hovers: its crew steps down to the ground.
        if !forced && self.vehicles[idx].spec.locomotion == ChassisLocomotion::HoverAircraft {
            let ground = self.world.sample_ground(ped.position).height;
            if !ped.grounded && ped.position.y - ground < 6. {
                ped.position.y = ground;
                ped.grounded = true;
            }
        }
        // Stock 0x100999f5 / 0x10099c70 zero PEDO velocity on either side.
        // Use the boarding limit (0x1009ddaf) only as a cosmetic cutoff.
        if self.bail_out_dive && !forced && self.vehicles[idx].velocity.length_squared() > 25. {
            ped.anim_state = PedAnimState::BailOutDive;
            ped.roll_timer = 0.;
        }
        // Forced placement is also used by the host to stage a pedestrian
        // directly. Only the ordinary exit transfers the half-second lock.
        self.interaction_delay = if forced { 0. } else { 0.5 };
        self.vehicles[idx].occupied = false;
        self.vehicles[idx].is_player = false;
        self.vehicles[idx].cheat_invincible = false;
        // 0x10099ad8 carries the light switch over.
        ped.light_on = self.vehicles[idx].headlights_on;
        self.pedestrian = ped;
        self.player_control = ControlMode::OnFoot;
        if let Some(rt) = &mut self.mission_runtime {
            rt.release_user(&mut self.vehicles[idx]);
            self.sync_driver_teams();
        } else {
            self.vehicles[idx].team = 0;
            // 0x100be983..e9a4 hands the attachment to the released PEDO.
            self.mode_runtime.change_body(
                self.vehicles[idx].id,
                self.vehicles[0].id,
                self.pedestrian.position + Vec3::Y * crate::modes::FOOT_MOUNT,
            );
        }
        self.mode_runtime.sync_ambient_rows(&self.vehicles);
        self.push_helper("Exited vehicle - On foot (.45 Handgun)".to_string());
        true
    }

    fn sync_driver_teams(&mut self) {
        if let Some(rt) = &mut self.mission_runtime {
            for (id, team) in std::mem::take(&mut rt.team_updates) {
                self.solo_cash.drove(id, team);
                if let Some(row) = self
                    .mode_runtime
                    .scores
                    .iter_mut()
                    .find(|row| row.vehicle_id == id)
                {
                    row.team = team;
                }
            }
        }
    }

    fn advance_interaction_delay(&mut self, dt: f32) {
        self.interaction_delay = (self.interaction_delay - dt).max(0.);
    }

    fn reset_boarding_controls(&mut self) {
        // Window recoil belongs to the new car's arm controller. The
        // previous PEDO clip has no bearing on the first window shot.
        self.pedestrian.handgun_cooldown = 0.;
        if let Some(i) = self.player_vehicle_index() {
            self.selected_weapon = self.vehicles[i].weapon_selection.selected;
            self.weapons_grouped = self.vehicles[i].weapon_selection.linked;
        }
        self.selected_special = self
            .player_vehicle_index()
            .map_or(0, |i| self.vehicles[i].special_banks.selected);
        if let ControlMode::InVehicle(id) = self.player_control
            && self.target_lock.targeted_vehicle_id == Some(id)
        {
            self.target_lock = TargetLockState::default();
            self.lock_seeker = None;
        }
    }

    fn push_target(&self) -> Option<(usize, f32)> {
        self.interaction_target(true)
    }

    fn entry_target(&self) -> Option<usize> {
        self.interaction_target(false).map(|(i, _)| i)
    }

    fn interaction_target(&self, push: bool) -> Option<(usize, f32)> {
        self.vehicles
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_active() && (v.up().y < 0.) == push && v.carjack_allowed)
            .filter_map(|(i, v)| {
                self.pedestrian
                    .entry_door(v, &self.world)
                    .map(|(distance, sign)| (i, distance, sign))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _, sign)| (i, sign))
    }

    /// Gives the driver of car `own` the body of car `vi`, and that car's id the old body.
    fn swap_chassis(&mut self, own: usize, vi: usize) {
        let (mine, other) = (self.vehicles[own].id, self.vehicles[vi].id);
        let user = self.vehicles.first().map(|v| v.id);
        let vacant = !self.vehicles[vi].occupied && Some(other) != user;
        for i in [own, vi] {
            let car = &mut self.vehicles[i];
            car.body = Some(car.body_id());
        }
        self.vehicles.swap(own, vi);
        self.vehicle_weapons.swap(own, vi);
        self.vehicle_specials.swap(own, vi);
        let (a, b) = self.vehicles.split_at_mut(own.max(vi));
        let (low, high) = (&mut a[own.min(vi)], &mut b[0]);
        std::mem::swap(&mut low.id, &mut high.id);
        std::mem::swap(&mut low.team, &mut high.team);
        std::mem::swap(&mut low.ambient, &mut high.ambient);
        std::mem::swap(&mut low.driver_name, &mut high.driver_name);
        std::mem::swap(&mut low.bot_aggression, &mut high.bot_aggression);
        std::mem::swap(&mut low.driver_lost, &mut high.driver_lost);
        let left = &mut self.vehicles[vi];
        if vacant && !left.driver_lost {
            left.driver_name.clone_from(&left.spec.name);
        }
        self.vehicles[own].regen = None;
        for i in [own, vi] {
            self.vehicles[i].stock_build = false;
        }
        for p in &mut self.projectiles {
            if p.target_vehicle_id == Some(mine) {
                p.target_vehicle_id = Some(other);
            } else if p.target_vehicle_id == Some(other) {
                p.target_vehicle_id = Some(mine);
            }
        }
        for i in [own, vi] {
            let car = &self.vehicles[i];
            self.emitters.retire_mounts(car.id);
            let mut rows = self.mode_runtime.scores.iter_mut();
            if let Some(row) = rows.find(|r| r.vehicle_id == car.id) {
                row.vehicle_name.clone_from(&car.spec.name);
            }
        }
    }

    /// Arena boarding. A car's ID is its driver's identity: it holds their score, their
    /// objective and their place in an online room. So the cars change places and the IDs stay.
    fn take_chassis(&mut self, vi: usize) {
        if vi > 0 {
            let other = self.vehicles[vi].id;
            let evicted = self.vehicles[vi].occupied;
            if evicted {
                let at = self.vehicles[vi].objective_position();
                self.mode_runtime.remove_objective_holder(other, Some(at));
            }
            self.throw_out_driver(vi);
            self.swap_chassis(0, vi);
            let theirs = &mut self.vehicles[vi];
            if evicted {
                // The thrown-out driver usually walks to the car left behind.
                theirs.driver_lost = true;
            }
            theirs.occupied = false;
            theirs.is_player = false;
            self.target_lock = TargetLockState::default();
        }
        self.take_wheel();
    }

    fn append_line(feed: &mut Vec<String>, msg: String) {
        if feed.len() == 6 {
            feed.remove(0);
        }
        feed.push(msg);
    }

    /// A caption, localized notification or other line for both HUD styles.
    pub fn push_feed(&mut self, msg: String) {
        if self.classic_feed_entries.len() == 6 {
            self.classic_feed_entries.remove(0);
        }
        self.classic_feed_entries
            .push((msg.clone(), HudFeedKind::Status, self.sim_time));
        Self::append_line(&mut self.classic_feed, msg.clone());
        Self::append_line(&mut self.feed, msg);
    }

    /// Keeps a line on the screen that still holds.
    pub fn hold_feed(&mut self, msg: &str) {
        for (line, _, since) in &mut self.classic_feed_entries {
            if line == msg {
                *since = self.sim_time;
            }
        }
    }

    /// Takes a line off the screen that no longer holds; the history keeps it.
    pub fn retract_feed(&mut self, msg: &str) {
        self.classic_feed_entries.retain(|(line, ..)| line != msg);
        self.classic_feed.retain(|line| line != msg);
    }

    /// Retail NH7 (`0x100fada0`): centered alert feed line expiring at 5.0 s.
    pub fn push_alert_feed(&mut self, msg: String) {
        if self.classic_feed_entries.len() == 6 {
            self.classic_feed_entries.remove(0);
        }
        self.classic_feed_entries
            .push((msg.clone(), HudFeedKind::Alert, self.sim_time));
        Self::append_line(&mut self.classic_feed, msg.clone());
        Self::append_line(&mut self.feed, msg);
    }

    /// An Open82 hint, visible only in the HUD with helpers enabled.
    pub fn push_helper(&mut self, msg: String) {
        if self.helper_feed_entries.len() == 6 {
            self.helper_feed_entries.remove(0);
        }
        self.helper_feed_entries.push((msg.clone(), self.sim_time));
        Self::append_line(&mut self.feed, msg);
    }

    fn activate_special(&mut self, vi: usize, index: usize, announce: bool) {
        let Some(slot) = self.vehicle_specials[vi].get_mut(index) else {
            return;
        };
        let car = &mut self.vehicles[vi];
        let class = slot.class;
        let now = f64::from(self.sim_time) + self.special_time_residual;
        if !car.is_active() || car.promised {
            return;
        }
        match car.special_banks.try_use(slot, now) {
            Some(true) => {}
            Some(false) => {
                // 0x101c50a5
                if car.is_player && car.engine_powered() {
                    let vehicle_id = car.id;
                    self.events.push(SimEvent::WeaponEmptyClick { vehicle_id });
                }
                return;
            }
            None => return,
        }
        let sound = slot.firing_sound.clone();
        let position = car.position;
        let vehicle_id = car.id;
        let message = match class {
            // The CAR check follows the slot lockout and charge debit.
            WeaponClass::SpecialNo2 if car.spec.locomotion == ChassisLocomotion::Wheeled => {
                car.no2_timer += 5.;
                "NO2 Boost engaged!"
            }
            WeaponClass::SpecialSuccler if car.spec.locomotion == ChassisLocomotion::Wheeled => {
                // 0x101c545c..0x101c57da: no ground test or auto-righting.
                let fwd = car.forward();
                let sign = if car.velocity.dot(fwd) < 0. {
                    -0.25
                } else {
                    0.25
                };
                car.velocity += car.up() * 14. + fwd * sign;
                car.grounded = false;
                "SuCCLeR Jump Jets fired!"
            }
            WeaponClass::SpecialExtinguisher => {
                car.deploy_fire_x();
                "Fire-X Extinguisher deployed"
            }
            WeaponClass::SpecialAcidX => {
                car.threats.clear_acid();
                "Acid-X Neutralizer deployed!"
            }
            WeaponClass::SpecialRadarCloak => {
                car.threats.radar_cloak_timer = 8.0;
                car.threats.radar_lock = false;
                car.threats.ir_lock = false;
                car.threats.warnings = [0; 2];
                "Radar-X Stealth Cloak engaged!"
            }
            WeaponClass::SpecialFlare | WeaponClass::SpecialChaff => {
                let flare = class == WeaponClass::SpecialFlare;
                let velocity = if flare {
                    car.velocity + Vec3::Y * 15.
                } else {
                    Vec3::Y * 38.
                };
                self.deploy_decoy(vehicle_id, flare, position, velocity);
                if flare {
                    "Sure-Hot IR Flare deployed!"
                } else {
                    "Threat-be-gone Radar Chaff deployed!"
                }
            }
            _ => return,
        };
        if announce {
            self.push_helper(message.into());
        }
        self.events.push(SimEvent::WeaponFired {
            vehicle_id,
            class,
            sound,
            position,
            projectile_id: None,
        });
    }

    pub fn step(&mut self, dt: f32, cmd: &PlayerCommand) -> Vec<SimEvent> {
        self.step_parked_cars();
        let first_round = self.next_id;
        // 0x1005f747: the script's own inputs replace the player's during a scene.
        let watching;
        let presented = self
            .mission_runtime
            .as_ref()
            .is_some_and(MissionRuntime::is_presented);
        let scene = self
            .mission_runtime
            .as_ref()
            .is_some_and(MissionRuntime::scene_playing);
        // 0x1005f722 holds no brake either. In t12 the camera comes on over the gorge, and the
        // mission only goes on once the car has driven up to the police.
        self.scene_jump = self.scene_jump.filter(|_| scene).or_else(|| {
            let car = &self.vehicles[self.player_vehicle_index().filter(|_| scene)?];
            (!car.grounded && car.speed_mps > 10.0).then_some(cmd.vehicle.throttle)
        });
        let cmd = if scene {
            watching = PlayerCommand {
                vehicle: VehicleInput {
                    handbrake: self.scene_jump.is_none(),
                    throttle: self.scene_jump.unwrap_or(0.0),
                    ..Default::default()
                },
                skip_scene: cmd.skip_scene,
                ..Default::default()
            };
            &watching
        } else {
            cmd
        };
        // 0x100d86d0: with the winner known the player's keys are dead and the car is safe.
        let finished = self.match_finished();
        let hands_off = PlayerCommand::default();
        let cmd = if finished { &hands_off } else { cmd };
        // 0x10060058: with a dead engine or an HaVIK dart on the car no weapon key answers.
        // A wreck keeps its fire key: that is what asks for the next car.
        let unpowered;
        let cmd = if (self.player_vehicle_index())
            .is_some_and(|i| !self.vehicles[i].destroyed && !self.vehicles[i].engine_powered())
        {
            unpowered = PlayerCommand {
                vehicle: VehicleInput {
                    fire: false,
                    use_special: false,
                    ..cmd.vehicle
                },
                cycle_weapon: false,
                cycle_special: false,
                toggle_group_weapons: false,
                fire_hardpoint: None,
                fire_hardpoints: 0,
                use_special_slot: None,
                fire_in_car_handgun: false,
                ..cmd.clone()
            };
            &unpowered
        } else {
            cmd
        };
        for car in &mut self.vehicles {
            car.match_finished = finished && car.is_player;
            car.cut_noise = (car.cut_noise - dt).max(0.);
            if car.engine_powered() {
                car.scope_clock = (car.scope_clock + dt) % 5.;
            }
            car.wreck_age = if car.destroyed {
                car.wreck_age + dt
            } else {
                0.
            };
        }
        let freeze = self.cheat_freeze_ai && self.local_peer_id.is_none();
        let syrup = self.cheat_syrup && self.local_peer_id.is_none();
        // Keep the existing public f32 mission clock. Accumulate its
        // rounding error so the special clock sees tick × dt in f64.
        let now = f64::from(self.sim_time) + self.special_time_residual + f64::from(dt);
        self.sim_time = now as f32;
        self.special_time_residual = now - f64::from(self.sim_time);
        self.emitters.begin_tick(dt);
        // 0x101a4a0d scans the actor list, independently of target lock.
        // Capture current centers before any vehicle integrates this step.
        if self
            .vehicle_weapons
            .iter()
            .flatten()
            .any(weapons::WeaponSlot::aim_assisted)
        {
            self.emitters.aim_points = self.aim_points();
        }
        self.events.clear();
        for car in &mut self.vehicles {
            car.net_push = Vec3::ZERO;
        }
        let pending = std::mem::take(&mut self.pending_cheats);
        self.events.extend(pending.events);
        self.speech_left = (self.speech_left - dt).max(0.);
        if self.speech_left <= 0.
            && let Some(clip) = self.speech.pop_front()
        {
            // Until the host reports the real length.
            self.speech_left = 20.;
            self.events.push(SimEvent::MissionVo { clip });
        }
        for veh in &mut self.vehicles {
            veh.paint_dents.clear();
            if freeze && !veh.is_player {
                continue;
            }
            veh.init_controller(&mut self.effects_rng);
            for burst in &mut veh.bot_weapon_bursts {
                *burst = (*burst - dt).max(0.);
            }
        }
        self.respawn_requested &= !finished;
        let player_motion = match self.player_control {
            ControlMode::InVehicle(_) => self.player_vehicle_index().map(|i| {
                let car = &self.vehicles[i];
                (car.velocity, car.forward())
            }),
            ControlMode::OnFoot => Some((
                self.pedestrian.velocity,
                Quat::from_rotation_y(self.pedestrian.yaw) * Vec3::Z,
            )),
        };
        self.wind = self.weather_state.advance(
            self.world.weather,
            player_motion,
            dt,
            &mut self.effects_rng,
            &mut self.screen_drops,
        );
        if let Some(rt) = &mut self.mission_runtime {
            rt.clear_hit_sources();
        }

        // 0x100303ca takes PEDO straight to the car loader. Reuse the
        // parked slot as the pending replacement, without a second kill.
        self.respawn_requested &= self.awaiting_respawn();
        let dead_on_foot =
            self.player_control == ControlMode::OnFoot && self.pedestrian.health <= 0.;
        if dead_on_foot {
            self.pedestrian.lie(&self.world, dt);
            self.foot_dead_for += dt;
        } else {
            self.foot_dead_for = 0.;
        }
        // Not every script watches the player, so a mission may not hold the body forever.
        let may_return = self.mission_runtime.is_none() || self.foot_dead_for > 15.;
        if dead_on_foot
            && may_return
            && !pending.foot
            && (self.mp_auto_respawn
                || self.respawn_requested
                || cmd.vehicle.fire
                || cmd.pedestrian.fire_handgun)
            && let Some(car) = self.vehicles.first_mut()
        {
            car.team = self.pedestrian.driver_team.unwrap_or(car.team);
            car.bind_driver(true, None);
            car.regen = Some(RegenRequest {
                from_ped: true,
                from_wreck: true,
                ..Default::default()
            });
            self.player_control = ControlMode::InVehicle(car.id);
            self.sync_driver_teams();
        }

        let idle = PlayerCommand::default();
        let cmd = if dead_on_foot
            || self
                .player_vehicle_index()
                .is_some_and(|i| self.vehicles[i].regen.is_some())
        {
            &idle
        } else {
            cmd
        };

        // 0x100b709d..0x100b70ca -> PEDO +0x124. A recent
        // contact stays recent while valid. Selection revives a stale one.
        for i in 0..self.vehicles.len() {
            let v = &self.vehicles[i];
            let recent = Some(v.id) == self.target_lock.targeted_vehicle_id
                || (v.target_age <= 3. && self.player_target_valid(v));
            self.vehicles[i].target_age = if recent { 0. } else { v.target_age + dt };
        }
        let current = self.target_lock.targeted_vehicle_id;
        // A gun's driver is a person in the same list, so a gun stays recent the same way.
        let recent_guns: Vec<u32> = (self.mission_runtime.iter())
            .flat_map(MissionRuntime::targetable_bunkers)
            .filter(|g| g.target_age <= 3.)
            .map(|g| g.id)
            .filter(|&id| (self.target_body(id)).is_some_and(|v| self.player_target_valid(v)))
            .collect();
        for gun in (self.mission_runtime.iter_mut()).flat_map(MissionRuntime::bunkers_mut) {
            let recent = Some(gun.id) == current || recent_guns.contains(&gun.id);
            gun.target_age = if recent { 0. } else { gun.target_age + dt };
        }
        if cmd.cycle_target_enemy {
            let found = self.cycle_target(Some(false));
            self.events.push(SimEvent::TargetKey { found });
        }
        if cmd.cycle_target_friendly {
            let found = self.cycle_target(Some(true));
            self.events.push(SimEvent::TargetKey { found });
        }

        self.auto_target(dt, cmd.target_view);

        // Retail T-1: slew all player & bot turreted weapons at their .wdf Yaw_Rate/Pitch_Rate (rad/s)
        let player_tgt_clone = self
            .target_lock
            .targeted_vehicle_id
            .and_then(|tid| self.aimed_at(tid))
            .filter(VehicleState::is_active);
        let mut vehicles_snapshot: Vec<VehicleState> = self.vehicles.clone();
        // Keep stable vehicle indices, but exclude hidden drivers from
        // AI enemy searches and generic arena goal selection.
        for v in &mut vehicles_snapshot {
            if v.mission_hidden || v.regen.is_some() {
                v.occupied = false;
            }
        }
        // The targeting interfaces take a vehicle-shaped motion sample.
        // Keep this aim point out of the roster, collisions and score table.
        let walker = |team: i32, position, velocity, yaw| {
            vehicles_snapshot.first().map(|v| {
                let mut body = v.clone();
                body.id = u32::MAX;
                body.team = team;
                body.position = position;
                body.velocity = velocity;
                body.yaw = yaw;
                body.rotation = Quat::from_rotation_y(yaw);
                body.engine_running = false;
                body.mission_hidden = false;
                body.destroyed = false;
                body.on_foot = true;
                body
            })
        };
        let ped = &self.pedestrian;
        let foot_target =
            if self.player_control == ControlMode::OnFoot && ped.health > 0. && !freeze {
                let home = self.vehicles.first().map_or(0, |v| v.team);
                let team = match &self.mission_runtime {
                    Some(rt) => rt.user_team.unwrap_or(home),
                    None => ped.driver_team.unwrap_or(home),
                };
                walker(team, ped.position, ped.velocity, ped.yaw)
            } else {
                None
            };
        // Arena drivers hunt people on foot too. A walker keeps the driver's ID, as the
        // objectives do, and the empty car with the same ID is not an enemy.
        let mut foes = Vec::new();
        if self.mission_runtime.is_none() {
            let local = foot_target
                .as_ref()
                .filter(|_| self.vehicles.first().is_some_and(|v| v.regen.is_none()))
                .map(|body| (self.vehicles[0].id, body.clone()));
            let peers = self
                .remote_pedestrians
                .iter()
                .filter(|p| !p.is_dead())
                .filter_map(|p| Some((p.peer_id, walker(p.team, p.position, p.velocity, p.yaw)?)));
            for (id, mut body) in local.into_iter().chain(peers) {
                body.id = id;
                body.occupied = true;
                body.regen = None;
                foes.push(body);
            }
            if !foes.is_empty() {
                let walking: Vec<u32> = foes.iter().map(|b| b.id).collect();
                foes.extend(
                    vehicles_snapshot
                        .iter()
                        .filter(|v| !walking.contains(&v.id))
                        .cloned(),
                );
            }
        }
        // 0x1000a282 attacks any object: Groove's trailer in t04.
        let targets = self.mission_runtime.iter().flat_map(|rt| rt.attacked());
        let objects: Vec<(String, VehicleState)> = targets
            .filter_map(|name| {
                let named = |b: &&crate::world::BreakableProp| {
                    b.name.eq_ignore_ascii_case(name) && !b.broken
                };
                let b = self.world.breakables.iter().find(named)?;
                let mut body = walker(b.team, b.center, Vec3::ZERO, 0.)?;
                body.id = 0xa000_0000 | b.prop_id;
                body.on_foot = false;
                Some((name.to_owned(), body))
            })
            .collect();
        let foes: &[VehicleState] = if foes.is_empty() {
            &vehicles_snapshot
        } else {
            &foes
        };
        let mission_target = |name: &str| {
            if name.eq_ignore_ascii_case("user") && foot_target.is_some() {
                foot_target.as_ref()
            } else {
                vehicles_snapshot
                    .iter()
                    .find(|v| v.matches_actor(name) && v.is_active())
                    .or_else(|| {
                        let named = |(n, _): &&(String, _)| n.eq_ignore_ascii_case(name);
                        objects.iter().find(named).map(|(_, body)| body)
                    })
            }
        };
        // Both turret and trigger consume the command target. A dead
        // scripted target must not silently fall back to a nearby car.
        let solo_ai =
            self.local_peer_id.is_none() && self.bots_enabled && self.remote_vehicle_ids.is_empty();
        let mut bot_targets = vec![None; self.vehicles.len()];
        let controller_target = |v: &VehicleState| match self
            .mission_runtime
            .as_ref()
            .filter(|_| solo_ai)
            .and_then(|rt| rt.vehicle_order(v))
        {
            Some((ActorOrder::Attack(name), _)) => mission_target(name),
            Some((ActorOrder::Goto(_), _)) => self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.path_target(v, &self.world))
                .and_then(mission_target),
            Some((ActorOrder::Guard(_), _)) => self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.guard_target(v))
                .and_then(mission_target),
            // 0x10024e6a..0x10024e83 passes direct follow's third argument
            // to the weapon controller independently of the leader.
            Some((
                ActorOrder::Follow(_),
                Some(mission::Route::Formation {
                    target,
                    mesh: false,
                    ..
                }),
            )) => self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.actor_name(target))
                .and_then(mission_target),
            Some((ActorOrder::Sit | ActorOrder::Hide | ActorOrder::Follow(_), _)) => None,
            // Only script commands start a driver (0x100249e0). Without an order it just sits.
            None if solo_ai && self.mission_runtime.is_some() => None,
            _ => ai::combat_target(v, foes, &self.mode_runtime),
        };
        self.bot_dice_clock += dt * BOT_DICE_HZ;
        self.bot_dice_due = self.bot_dice_clock >= 1.;
        if self.bot_dice_due {
            self.bot_dice_clock = (self.bot_dice_clock - 1.).min(1.);
        }
        for (vi, wlist) in self.vehicle_weapons.iter_mut().enumerate() {
            let shooter = &vehicles_snapshot[vi];
            if shooter.mission_hidden || (freeze && !shooter.is_player) {
                continue;
            }
            let tgt_ref = if shooter.is_player {
                player_tgt_clone.as_ref()
            } else {
                bot_targets[vi] = controller_target(shooter);
                if self.mission_runtime.is_none() {
                    let bot = &mut self.vehicles[vi];
                    let foe = bot_targets[vi].map(|t| t.id);
                    if foe != bot.bot_foe || bot.bot_foe_hold <= 0. {
                        bot.bot_foe = foe;
                        bot.bot_foe_hold = 5.;
                        bot.bot_foe_near = false;
                    }
                    bot.bot_foe_near |=
                        bot_targets[vi].is_some_and(|t| t.position.distance(bot.position) <= 150.);
                    bot.bot_foe_hold -= dt;
                }
                bot_targets[vi]
            };
            let told = (self.remote_vehicle_ids.contains(&shooter.id))
                .then(|| self.remote_turrets.get(&shooter.id))
                .flatten();
            let mut aims = told.map(|a| a.iter());
            for w in wlist {
                w.step_cooldown(dt);
                match &mut aims {
                    Some(aims) if w.turreted => {
                        if let Some(&aim) = aims.next() {
                            weapons::turn_turret_to(w, aim, dt);
                        }
                    }
                    Some(_) => {}
                    None => weapons::step_turret_slew(w, shooter, tgt_ref, dt),
                }
            }
        }
        for (car, slots) in self.vehicles.iter().zip(&mut self.vehicle_specials) {
            if !freeze || car.is_player {
                car.special_banks.update(slots, now, dt);
            }
        }

        // 0x1009a4a0 spends the pedestrian retry interval even on a
        // miss. A scripted triggerGate never goes through this input gate.
        if (cmd.toggle_exit_enter || cmd.pedestrian.interact_vehicle)
            && self.interaction_delay <= 0.001
        {
            // Exact DLL 0x1009a4a0 / 0x1009a712 (S1): only an on-foot pedestrian within 2 m
            // facing a Switch_Object can flip it; drivers only exit/enter vehicles on [X].
            let switch = if self.player_control == ControlMode::OnFoot {
                self.interaction_delay = 0.2;
                let ped_fwd = Vec3::new(self.pedestrian.yaw.sin(), 0.0, self.pedestrian.yaw.cos());
                self.world
                    .activate_switch_near(self.pedestrian.position, ped_fwd)
            } else {
                None
            };
            if let Some((sound, position, was_open)) = switch {
                self.events.push(SimEvent::GateSound { sound, position });
                self.pedestrian.work_switch(was_open);
                self.push_helper("Switch activated!".to_string());
            } else {
                match self.player_control {
                    ControlMode::InVehicle(vid) => {
                        if let Some(idx) = self.vehicles.iter().position(|v| v.id == vid) {
                            // 0x10060767..0x1006078a tests speed strictly below 10.
                            if self.vehicles[idx].velocity.length_squared() < 100. {
                                self.exit_to_pedestrian(false);
                            } else {
                                self.push_helper("Slow down before exiting vehicle!".to_string());
                            }
                        }
                    }
                    ControlMode::OnFoot => {
                        let push = self.push_target();
                        if let Some((vi, _)) = push.filter(|&(i, _)| {
                            self.remote_vehicle_ids.contains(&self.vehicles[i].id)
                        }) {
                            // Its own machine turns it over and throws the driver out.
                            if !self.waits_for_car() {
                                self.ask_for_car(vi);
                            }
                        } else if let Some((vi, sign)) = push {
                            let car = &mut self.vehicles[vi];
                            PedestrianState::push_from_door(car, sign);
                            self.events.push(SimEvent::VehiclePushed {
                                position: car.position,
                            });
                            let name = car.spec.name.clone();
                            self.push_helper(format!("Pushed {name}"));
                        } else if self.waits_for_car() {
                        } else if let Some(vi) = self
                            .entry_target()
                            .filter(|&i| self.remote_vehicle_ids.contains(&self.vehicles[i].id))
                        {
                            self.ask_for_car(vi);
                        } else if let Some(vi) = self.entry_target()
                            && self.mission_runtime.as_mut().is_none_or(|rt| {
                                rt.unseat_driver(&mut self.vehicles[vi], &self.world, true)
                            })
                        {
                            if let Some(rt) = &mut self.mission_runtime {
                                rt.board_user(&mut self.vehicles[vi]);
                                self.sync_driver_teams();
                            }
                            if self.mission_runtime.is_none() {
                                self.take_chassis(vi);
                            } else {
                                self.sit_down(vi);
                            }
                        }
                    }
                }
            }
        }

        // 0x100955b3 -> 0x10049eec subtracts after input.
        self.advance_interaction_delay(dt);
        if let Some(pidx) = self.player_vehicle_index() {
            self.vehicles[pidx].cheat_invincible =
                self.cheat_god_mode && self.local_peer_id.is_none();
            let selection = &mut self.vehicles[pidx].weapon_selection;
            selection.selected = self.selected_weapon;
            selection.linked = self.weapons_grouped;
            selection.update(
                &self.vehicle_weapons[pidx],
                cmd.cycle_weapon,
                cmd.toggle_group_weapons,
                dt,
            );
            let mut refused = cmd.cycle_weapon && selection.selected == self.selected_weapon;
            self.selected_weapon = selection.selected;
            self.weapons_grouped = selection.linked;
            if cmd.toggle_group_weapons {
                self.push_helper(if self.weapons_grouped {
                    "Weapons GROUPED".to_string()
                } else {
                    "Weapons UNGROUPED".to_string()
                });
            }
            let special = self.vehicles[pidx].special_banks.select(
                &self.vehicle_specials[pidx],
                self.selected_special,
                cmd.cycle_special,
                dt,
            );
            refused |= cmd.cycle_special && special == self.selected_special;
            self.selected_special = special;
            // 0x101cb640: a change is silent, and a key that changes nothing is refused aloud.
            if refused && self.vehicles[pidx].engine_powered() {
                self.events.push(SimEvent::TargetKey { found: false });
            }
        }

        self.update_target_lock(dt);

        self.hold_promised_cars();
        // Who gets the kill: nobody for a script or a fall, the driver for a thrown walker.
        let mut fatal_landing = std::mem::take(&mut self.script_death).then_some(None);
        if let Some(pidx) = self.player_vehicle_index() {
            // 0x100602ee..0x100604ff sets independent trigger latches.
            // A primary and a direct request for the same slot coalesce.
            let target = (self.target_lock.targeted_vehicle_id).and_then(|id| self.aimed_at(id));
            let slots = &mut self.vehicle_weapons[pidx];
            let mut triggers = cmd.fire_hardpoints & 0x3f;
            if let Some(index) = cmd.fire_hardpoint.filter(|&i| i < 6) {
                triggers |= 1 << index;
            }
            // 0x1006021f..0x10060303 and 0x1007bd00..0x1007bda1 use
            // the same look axis. Hosts pass the resulting ±90° snap.
            let side_view =
                (cmd.in_car_handgun_yaw.abs() - std::f32::consts::FRAC_PI_2).abs() < 1e-5;
            if cmd.vehicle.fire && !side_view {
                triggers |=
                    weapons::linked_weapon_mask(slots, self.selected_weapon, self.weapons_grouped);
            }
            if triggers != 0 {
                for (i, slot) in slots.iter_mut().take(6).enumerate() {
                    if triggers & (1 << i) == 0 {
                        continue;
                    }
                    let locked = self.target_lock.locked && Some(slot.class) == self.lock_seeker;
                    self.emitters.fire(
                        slot,
                        &self.vehicles[pidx],
                        target.as_ref(),
                        locked,
                        &self.world,
                        &mut self.next_id,
                        &mut self.projectiles,
                        &mut self.hazards,
                        &mut self.events,
                    );
                }
            }

            // 0x10060504..0x1006062d dispatches both independently.
            // Key ordinals count fitted banks, including depleted ones.
            // Direct use leaves the selected bank unchanged.
            if cmd.vehicle.use_special {
                self.activate_special(pidx, self.selected_special, true);
            }
            if let Some(key @ 0..5) = cmd.use_special_slot {
                self.activate_special(pidx, key, true);
            }

            // Retail manual W-5 + R5: .45 Handgun carries pv.id so MP damage works while from_handgun keeps headshot ejection
            self.pedestrian.handgun_cooldown = (self.pedestrian.handgun_cooldown - dt).max(0.0);
            let arm_out = self.reach_out(side_view.then_some(cmd.in_car_handgun_yaw), dt);
            if (cmd.fire_in_car_handgun || (cmd.vehicle.fire && side_view))
                && (arm_out || !side_view)
                && self.pedestrian.handgun_cooldown <= 0.0
                && !self.vehicles[pidx].destroyed
            {
                self.pedestrian.handgun_cooldown =
                    pedestrian::window_interval(cmd.in_car_handgun_yaw, dt);
                let pv = &self.vehicles[pidx];
                let side_yaw = if cmd.in_car_handgun_yaw.abs() >= 0.05 {
                    cmd.in_car_handgun_yaw
                } else {
                    0.0
                };
                let aim_dir = (pv.rotation * (Quat::from_rotation_y(side_yaw) * Vec3::Z))
                    .normalize_or(pv.forward());
                let lateral_offset = if side_yaw.abs() >= 0.05 {
                    aim_dir * (pv.spec.half_width + 0.45)
                } else {
                    aim_dir * (pv.spec.half_length + 0.5)
                };
                let origin = pv.position + pv.up() * 1.45 + lateral_offset;
                let aim_dir = self.handgun_aim(origin, aim_dir, pv.up(), pv.id);
                let id = self.next_id;
                self.next_id += 1;
                self.projectiles
                    .push(Projectile::handgun(id, pv.id, origin, aim_dir));
                self.events.push(SimEvent::WeaponFired {
                    vehicle_id: pv.id,
                    class: WeaponClass::Slug,
                    sound: "h45chxxx.wav".to_string(),
                    position: origin,
                    projectile_id: Some(id),
                });
            }
        } else if !dead_on_foot && !pending.foot {
            let health = self.pedestrian.health;
            let before = self.pedestrian.position;
            // A scene can send the player somewhere on foot too (t08 PC 6774).
            let walk = self
                .mission_runtime
                .as_ref()
                .filter(|rt| rt.scene_playing())
                .and_then(|rt| rt.player_route);
            let input = walk.map_or(cmd.pedestrian, |(to, ..)| {
                self.pedestrian.walk_toward(to, dt)
            });
            self.pedestrian.step(input, &self.world, dt);
            if self.pedestrian.swing(cmd.pedestrian.punch, dt) {
                self.land_punch();
            }
            // 0x10097809: a walker is put back where it stood.
            let fences = &self.world.terrain.splines;
            let at = self.pedestrian.position;
            if self.arena_fence.track(fences, None, at, dt).is_some() {
                self.pedestrian.position = before.with_y(at.y);
            }
            if health > 0. && self.pedestrian.health <= 0. {
                if self.user_invincible() {
                    self.pedestrian.survive_landing(health);
                } else {
                    fatal_landing = Some(self.pedestrian.thrown_by.take());
                }
            }
            // 0x1009c2e0 removes PEDO immediately and requests a new
            // vehicle. The driver regains max HP at reboarding, not here.
            // Retail +0x198 (`mission_runtime.is_none()`) is active in BOTH Instant Action & Online MP.
            let ppos = self.pedestrian.position;
            if self.mission_runtime.is_none()
                && self.pedestrian.health > 0.
                && self.world.pedestrian_pad(ppos, self.pedestrian.yaw)
                && let Some(car) = self.vehicles.first_mut()
            {
                car.team = self.pedestrian.driver_team.unwrap_or(car.team);
                car.bind_driver(true, None);
                car.position = ppos;
                car.velocity = Vec3::ZERO;
                car.regen = Some(RegenRequest {
                    from_ped: true,
                    ..Default::default()
                });
                self.player_control = ControlMode::InVehicle(car.id);
                self.reset_boarding_controls();
                self.events.push(SimEvent::RegenPed { position: ppos });
                self.events.push(SimEvent::GateSound {
                    sound: "regen.wav".into(),
                    position: ppos,
                });
            } else if cmd.pedestrian.fire_handgun
                && self.pedestrian.health > 0.
                && self.pedestrian.handgun_cooldown <= 0.0
                && self.pedestrian.anim_state != PedAnimState::Punch
            {
                self.pedestrian.handgun_cooldown = pedestrian::HANDGUN_INTERVAL;
                // 0x1009ae60: the gun arm follows a look to the side, but not behind.
                let look = cmd.in_car_handgun_yaw;
                let side = if (look.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.1 {
                    look
                } else {
                    0.
                };
                let dir = Quat::from_rotation_y(self.pedestrian.yaw + side) * Vec3::Z;
                let origin = self.pedestrian.muzzle(dir);
                let id = self.next_id;
                self.next_id += 1;
                let shooter_vid = self.vehicles.first().map(|v| v.id).unwrap_or(1);
                let dir = self.handgun_aim(origin, dir, Vec3::Y, shooter_vid);
                self.projectiles
                    .push(Projectile::handgun(id, shooter_vid, origin, dir));
                self.events.push(SimEvent::WeaponFired {
                    vehicle_id: shooter_vid,
                    class: WeaponClass::Slug,
                    sound: "h45chxxx.wav".to_string(),
                    position: origin,
                    projectile_id: Some(id),
                });
            }
        }

        // Vehicle integration precedes the VM. A skip must give this frame's
        // input back to the driver before consuming last frame's path.
        let any_keypress = cmd.skip_scene
            || cmd.vehicle.throttle > 0.05
            || cmd.vehicle.brake > 0.05
            || cmd.vehicle.steer.abs() > 0.05
            || cmd.vehicle.fire
            || cmd.vehicle.handbrake
            || cmd.vehicle.use_special
            || cmd.vehicle.horn
            || cmd.vehicle.toggle_engine
            || cmd.cycle_weapon
            || cmd.cycle_special
            || cmd.fire_in_car_handgun
            || cmd.toggle_exit_enter
            || cmd.pedestrian.move_forward.abs() > 0.05
            || cmd.pedestrian.fire_handgun;
        let any_keypress = if presented {
            cmd.skip_scene
        } else {
            any_keypress
        };
        let p_vid = match self.player_control {
            ControlMode::InVehicle(id) => Some(id),
            ControlMode::OnFoot => None,
        };

        let host_ai = self.mp_is_host && self.mp_ai_bots > 0;
        let bot_ids = FIRST_BOT_ID..FIRST_BOT_ID + u32::from(self.mp_ai_bots);
        self.routes.new_tick();
        let drives_bot = |id: u32| solo_ai || (host_ai && bot_ids.contains(&id));
        // Plan against a single frame before mutating path caches. Keep
        // goals separate from waypoints so a bend never becomes a fire target.
        let mut bot_inputs = vec![VehicleInput::default(); self.vehicles.len()];
        for (vi, veh) in self.vehicles.iter_mut().enumerate() {
            if Some(veh.id) == p_vid {
                veh.on_route = false;
                bot_inputs[vi] = cmd.vehicle;
                if !any_keypress
                    && let Some((point, speed, roads)) =
                        self.mission_runtime.as_ref().and_then(|rt| rt.player_route)
                {
                    ai::refresh_goto_path(veh, roads.then_some(point), &self.world);
                    let mut input = ai::drive(
                        veh,
                        (Some(point), false),
                        None,
                        &[],
                        &self.world,
                        self.ai_skill,
                    );
                    input.steer_is_analog = true;
                    ai::pace_route(veh, &mut input, speed);
                    veh.on_route = true;
                    bot_inputs[vi] = input;
                }
            } else if !freeze && drives_bot(veh.id) && veh.occupied && veh.is_active() {
                let order = self
                    .mission_runtime
                    .as_ref()
                    .filter(|_| solo_ai)
                    .and_then(|rt| rt.vehicle_order(veh));
                // setAgg changes the tactic row, not gun accuracy or damage.
                // Unprofiled controllers start at row 4 (0x100256ea).
                let arena_goal = (order.is_none() && self.mission_runtime.is_none()).then(|| {
                    // mbrawl.slc PC 3625, 3613, 3687: up to 9 s of fighting, then up to 12 + 5 s
                    // to reach a pad, and so on.
                    if !modes::needs_repair(veh, self.mode_runtime.mode) {
                        veh.bot_repair = 0.;
                        veh.bot_pad = None;
                    } else {
                        if veh.bot_pad.is_none() {
                            veh.bot_pad =
                                ai::RegenApproach::nearest(&self.regen_approaches, veh.position);
                        }
                        let mut pick = |max: u32| {
                            0.1 * (1 + ai::crt_draw(&mut self.ai_gun_rng) % (max * 10)) as f32
                        };
                        let left = veh.bot_repair;
                        veh.bot_repair = if left < 0. && left + dt >= 0. {
                            pick(12) + 5.
                        } else if left < 0. {
                            left + dt
                        } else if left > dt {
                            left - dt
                        } else {
                            -pick(9)
                        };
                    }
                    compute_bot_goal(
                        &vehicles_snapshot[vi],
                        foes,
                        &self.mode_runtime,
                        &self.world,
                        true,
                    )
                });
                let holds_potato = (self.mode_runtime.potato.as_ref())
                    .is_some_and(|p| p.carrier_vehicle_id == Some(veh.id));
                // mbrawl.slc PC 3413, 3472: beyond 150 m a driver only drives there. Once the
                // fight is on, the distance is looked at again when it next picks an enemy (PC 3523).
                let far = arena_goal.is_some_and(|g| g.1)
                    && self.mode_runtime.mode != GameMode::CaptureTheTrout
                    && bot_targets[vi].is_some()
                    && !veh.bot_foe_near;
                let attack = match (order, &self.mission_runtime) {
                    _ if far => None,
                    (Some((ActorOrder::Attack(_), route)), Some(rt)) => {
                        let profile = rt
                            .actor_aggression(
                                veh.mission_driver.as_deref().unwrap_or(&veh.driver_name),
                            )
                            .or_else(|| {
                                veh.mission_car
                                    .as_deref()
                                    .and_then(|name| rt.actor_aggression(name))
                            });
                        Some((profile, matches!(route, Some(mission::Route::Ram))))
                    }
                    // The bomb holder only rams (third argument 2, mpotat.slc PC 3563).
                    (None, None) if arena_goal.is_some_and(|g| g.1) && holds_potato => {
                        Some((veh.bot_aggression, true))
                    }
                    // Keep checkpoint, repair and objective navigation in control.
                    (None, None)
                        if veh.bot_aggression.is_some() && arena_goal.is_some_and(|g| g.1) =>
                    {
                        Some((veh.bot_aggression, false))
                    }
                    _ => None,
                };
                veh.bot_tactic = match (attack, bot_targets[vi]) {
                    (Some((profile, forced)), Some(enemy))
                        if veh.spec.locomotion == ChassisLocomotion::Wheeled =>
                    {
                        veh.bot_nav_triangle =
                            ai::nav_triangle(&self.world, veh.position, veh.bot_nav_triangle);
                        // A preceding route may still have a generic reverse
                        // timer. Attack handlers own direction from here on.
                        veh.bot_reverse_timer = 0.;
                        veh.bot_stuck_timer = 0.;
                        if let Some(mut tactic) = veh.bot_tactic {
                            tactic.pop_interrupts(
                                veh,
                                enemy,
                                &self.world,
                                &vehicles_snapshot,
                                self.sim_time,
                            );
                            veh.bot_tactic = Some(tactic);
                        }
                        ai::attack_order(
                            veh,
                            enemy,
                            profile,
                            forced,
                            self.sim_time,
                            &mut self.ai_gun_rng,
                        )
                    }
                    _ => None,
                };
                let idle = order.is_none() && solo_ai && self.mission_runtime.is_some();
                // 0x10024aff: an attack order on somebody dead brakes too.
                let spent =
                    matches!(order, Some((ActorOrder::Attack(_), _))) && bot_targets[vi].is_none();
                // 0x10023700 holds the brake for sitting, hiding and guarding alike.
                if idle
                    || spent
                    || matches!(
                        order,
                        Some((ActorOrder::Sit | ActorOrder::Hide | ActorOrder::Guard(_), _))
                    )
                {
                    bot_inputs[vi] = VehicleInput {
                        brake: 1.0,
                        handbrake: true,
                        fire: matches!(order, Some((ActorOrder::Guard(_), _))),
                        ..Default::default()
                    };
                } else {
                    // The same script, PC 3425 and 3684 (to a repair pad).
                    let to_pad = arena_goal.is_some_and(|g| !g.1)
                        && modes::needs_repair(veh, self.mode_runtime.mode)
                        && matches!(
                            self.mode_runtime.mode,
                            GameMode::KillFest | GameMode::Scored | GameMode::HotPotato
                        );
                    let mut speed_limit = if far {
                        Some(24.)
                    } else {
                        to_pad.then_some(30.)
                    };
                    let mut at_follow = None;
                    let mut goal = match order {
                        Some((ActorOrder::Goto(pos), route)) => {
                            let mut point = *pos;
                            if let Some(mission::Route::Direct { speed }) = route {
                                speed_limit = (speed > 0.).then_some(speed);
                            }
                            if let Some(mission::Route::Path {
                                speed,
                                intent,
                                path,
                                index,
                                ..
                            }) = route
                            {
                                speed_limit = (speed > 0.).then_some(speed);
                                if let mission::PathIntent::Evade(id) = intent
                                    && let Some(name) = self
                                        .mission_runtime
                                        .as_ref()
                                        .and_then(|rt| rt.actor_name(id))
                                    && let Some(threat) = mission_target(name)
                                {
                                    let rt = self.mission_runtime.as_ref();
                                    let by_hand =
                                        rt.is_some_and(|rt| rt.evades_by_hand(path, &self.world));
                                    point = if by_hand {
                                        ai::zigzag(
                                            veh,
                                            point,
                                            rt.and_then(|rt| rt.path_heading(path, index))
                                                .unwrap_or_default(),
                                            threat,
                                            self.sim_time,
                                            &mut self.ai_gun_rng,
                                        )
                                    } else {
                                        ai::evade_goal(veh, point, threat)
                                    };
                                }
                            }
                            (Some(point), false)
                        }
                        Some((ActorOrder::Attack(_), _)) => {
                            (bot_targets[vi].map(|v| v.position), true)
                        }
                        Some((
                            ActorOrder::Follow(name),
                            Some(mission::Route::Formation { offset, mesh, .. }),
                        )) => {
                            let target = vehicles_snapshot
                                .iter()
                                .find(|v| v.matches_actor(name) && v.is_active())
                                .map(|v| {
                                    let (aim, speed, arrived) =
                                        ai::pace_formation(veh, v, offset, mesh, &self.world);
                                    at_follow = arrived;
                                    speed_limit = Some(speed);
                                    aim
                                });
                            (target, false)
                        }
                        _ => arena_goal.unwrap_or_else(|| {
                            compute_bot_goal(
                                &vehicles_snapshot[vi],
                                &vehicles_snapshot,
                                &self.mode_runtime,
                                &self.world,
                                self.mission_runtime.is_none(),
                            )
                        }),
                    };
                    if let Some(target) = goal.0
                        && let Some(waypoint) = self
                            .regen_approaches
                            .iter()
                            .find_map(|r| r.waypoint(veh.position, target))
                    {
                        goal.0 = Some(waypoint);
                    }
                    goal.1 &= !far;
                    let path_goal = match (veh.bot_tactic, bot_targets[vi]) {
                        (Some(_), Some(enemy)) => Some(enemy.position),
                        _ => goal.0,
                    };
                    // A scripted point is driven to head on.
                    let roads = matches!(order, None | Some((ActorOrder::Attack(_), _)));
                    let fixed = goal.0.filter(|goal| {
                        self.world.nav_mesh.is_none()
                            && self.mission_runtime.is_none()
                            && veh.spec.locomotion == ChassisLocomotion::Wheeled
                            && (self.world.regen_pads.iter().any(|p| p.position == *goal)
                                || self.mode_runtime.mode == GameMode::Race
                                || self.mode_runtime.mode == GameMode::CaptureTheTrout
                                    && self.world.trout_zones.iter().any(|z| z.position == *goal))
                    });
                    let on_way = fixed.is_some_and(|goal| {
                        ai::follow_way(veh, goal, &mut self.routes, &self.world, dt)
                    });
                    // 0x1001c180: a goto point off the nav mesh is searched for like any other.
                    let searched = matches!(
                        order,
                        Some((
                            ActorOrder::Goto(_),
                            Some(mission::Route::Path {
                                gait: mission::PathGait::Round(_),
                                ..
                            })
                        ))
                    ) && veh.spec.locomotion == ChassisLocomotion::Wheeled
                        && goal
                            .0
                            .is_some_and(|goal| ai::refresh_lane_path(veh, goal, &self.world));
                    if !on_way && !searched {
                        ai::refresh_bot_nav_path(veh, path_goal, roads, &self.world, dt);
                    }
                    let racing = self.mission_runtime.is_none()
                        && self.mode_runtime.mode == GameMode::Race
                        && veh.spec.locomotion == ChassisLocomotion::Wheeled;
                    if let Some(checkpoint) = goal.0.filter(|_| racing) {
                        bot_targets[vi] = None;
                        // Who drives to and fro in a pit goes on from the gate before it.
                        let (place, since) =
                            (self.race_haunts.entry(veh.id)).or_insert((veh.position, 0.));
                        *since += dt;
                        if place.distance_squared(veh.position) > 100. * 100. {
                            (*place, *since) = (veh.position, 0.);
                        } else if *since > 45.
                            && let Some(gate) = self.mode_runtime.gate_before(veh.id)
                            && (vehicles_snapshot.iter())
                                .all(|v| v.position.distance_squared(gate) > 64.)
                        {
                            let on = self.world.sample_ground(gate).height + 0.04;
                            veh.put_down(gate.with_y(on), checkpoint);
                            (*place, *since) = (veh.position, 0.);
                            bot_inputs[vi] = VehicleInput::default();
                            continue;
                        }
                        bot_inputs[vi] = ai::race(
                            veh,
                            checkpoint,
                            self.mode_runtime.race.as_ref().and_then(|r| r.nav.as_ref()),
                            on_way,
                            &self.world,
                            self.ai_skill,
                            self.sim_time,
                            &mut self.ai_gun_rng,
                            dt,
                        );
                        ai::brake_at_edge(veh, &self.world, &mut bot_inputs[vi]);
                        veh.steer_painted(&mut bot_inputs[vi], dt, &mut self.effects_rng);
                        continue;
                    }
                    let scripted = order;
                    #[cfg(test)]
                    let scripted = scripted.filter(|_| !self.recorded_drivers);
                    if let (Some(point), Some((ActorOrder::Goto(_), route))) = (goal.0, scripted)
                        && veh.spec.locomotion == ChassisLocomotion::Wheeled
                    {
                        let aim = match route {
                            Some(mission::Route::Path {
                                path,
                                index,
                                gait: mission::PathGait::Exact,
                                ..
                            }) => (self.mission_runtime.as_ref())
                                .and_then(|rt| rt.along_path(path, index, veh.position, 11.)),
                            _ => ai::path_aim(veh, 11.),
                        };
                        let fire = ai::plan_drive(
                            veh,
                            goal,
                            bot_targets[vi],
                            &self.vehicle_weapons[vi],
                            &self.world,
                            self.ai_skill,
                            None,
                        )
                        .fire;
                        veh.bot_reverse_timer = 0.;
                        veh.bot_stuck_timer = 0.;
                        bot_inputs[vi] = ai::drive_path(veh, aim.unwrap_or(point), speed_limit, dt);
                        bot_inputs[vi].fire = fire;
                        // Never given up: the script still needs the car.
                        ai::leave_hang(veh, &mut bot_inputs[vi], dt);
                        veh.steer_painted(&mut bot_inputs[vi], dt, &mut self.effects_rng);
                        continue;
                    }
                    let tactical = (self.mission_runtime.is_none() || veh.bot_tactic.is_some())
                        && veh.spec.locomotion == ChassisLocomotion::Wheeled;
                    if let (Some(mut tactic), Some(enemy)) = (veh.bot_tactic, bot_targets[vi]) {
                        tactic.check_mesh(veh, enemy, &self.world, &vehicles_snapshot);
                        veh.bot_tactic = Some(tactic);
                    }
                    bot_inputs[vi] = ai::plan_drive(
                        veh,
                        goal,
                        bot_targets[vi],
                        &self.vehicle_weapons[vi],
                        &self.world,
                        self.ai_skill,
                        tactical.then_some(dt),
                    );
                    if let (Some(mut tactic), Some(enemy)) = (veh.bot_tactic, bot_targets[vi]) {
                        tactic.interrupt(
                            veh,
                            enemy,
                            &self.world,
                            &vehicles_snapshot,
                            self.sim_time,
                            &mut bot_inputs[vi],
                        );
                        tactic.remember_pedal(bot_inputs[vi]);
                        veh.bot_tactic = Some(tactic);
                    }
                    if order.is_none() && !bot_inputs[vi].steer_is_analog {
                        ai::smooth_steering(veh, &mut bot_inputs[vi], dt);
                    }
                    if let (Some(arrived), Some(rt)) = (at_follow, &mut self.mission_runtime) {
                        if arrived {
                            rt.at_follow.insert(veh.id);
                        } else {
                            rt.at_follow.remove(&veh.id);
                        }
                    }
                    if let Some(limit) = speed_limit {
                        ai::pace_route(veh, &mut bot_inputs[vi], limit);
                    }
                    if self.mission_runtime.is_none() {
                        ai::brake_at_edge(veh, &self.world, &mut bot_inputs[vi]);
                    }
                }
                // 0x1005f71c selects the local input bank before the
                // non-USER virtual controller update at 0x1005f8f1.
                veh.steer_painted(&mut bot_inputs[vi], dt, &mut self.effects_rng);
            }
        }

        // 0x10026cd4: after the match a bot holds its last gas and steering, and no longer fires.
        let mut hopeless = Vec::new();
        for (veh, input) in self.vehicles.iter_mut().zip(&mut bot_inputs) {
            if finished && Some(veh.id) != p_vid {
                *input = VehicleInput {
                    fire: false,
                    ..veh.last_input
                };
            }
            if self.mission_runtime.is_none()
                && Some(veh.id) != p_vid
                && drives_bot(veh.id)
                && veh.occupied
                && veh.is_active()
                && veh.grounded
                && veh.spec.locomotion == ChassisLocomotion::Wheeled
                && !freeze
                && !finished
            {
                if ai::leave_hang(veh, input, dt) {
                    hopeless.push(veh.id);
                }
            }
            veh.last_input = *input;
        }
        // What a stuck player does with NUKEME.
        for id in hopeless {
            self.cheat_destroy(id, Some(id), false);
        }

        let mut warnings = [0; 2];
        // A player who goes silent stops counting after a second.
        self.remote_seeking.retain(|_, (_, age)| {
            *age += dt;
            *age <= 1.
        });
        for (by, &((target, lamp), _)) in &self.remote_seeking {
            if Some(target) == self.local_peer_id
                && let Some(level) = warnings.get_mut(usize::from(lamp))
                && self.vehicles.iter().any(|v| v.id == *by && v.is_active())
            {
                *level = 1;
            }
        }
        // 0x10026862 walks weapons at +0x20 only. The five specials
        // at +0x58 are activated separately by input or replicated state.
        // Do not synthesize special key presses from AI driving or alarms.
        if (solo_ai || host_ai) && !freeze && !finished {
            for (vi, b_in) in bot_inputs.iter().enumerate() {
                let vid = self.vehicles[vi].id;
                if Some(vid) != p_vid
                    && drives_bot(vid)
                    && self.vehicles[vi].occupied
                    && self.vehicles[vi].is_active()
                    && !self.remote_vehicle_ids.contains(&vid)
                {
                    let nearest_enemy = bot_targets[vi];

                    // 0x10024e8a: seeker and weapons get the target of the order, fleeing or not.
                    let locked = self.update_bot_lock(vi, nearest_enemy, dt);
                    if self.vehicles[vi].bot_lock_progress > 0.
                        && nearest_enemy.is_some_and(|enemy| Some(enemy.id) == p_vid)
                    {
                        for slot in &self.vehicle_weapons[vi] {
                            match slot.class {
                                WeaponClass::RadarMissile => warnings[0] = 1,
                                WeaponClass::IrMissile => warnings[1] = 1,
                                _ => {}
                            }
                        }
                    }
                    if let Some(enemy) = nearest_enemy {
                        self.fire_bot_weapons(vi, enemy, *b_in, locked);
                    } else if self.vehicles[vi].seeker_powered() {
                        // The weapon callback still updates idle flame tips
                        // when there is no controller target this frame.
                        for slot in &self.vehicle_weapons[vi] {
                            if slot.class == WeaponClass::Flame {
                                self.emitters
                                    .flame_tip(slot, &self.vehicles[vi], &self.world);
                            }
                        }
                    }
                }
            }
        }

        self.burn_remote_flames(dt);
        for (car, slots) in self.vehicles.iter().zip(&mut self.vehicle_weapons) {
            if !car.mission_hidden {
                for slot in slots {
                    slot.finish_trigger(dt);
                }
            }
        }

        // 0x100d865c resolves the USER driver even when riding. Refresh
        // after boarding and before any integration or projectile damage.
        let user_team = self
            .mission_runtime
            .as_ref()
            .and_then(|rt| rt.user_team)
            .or_else(|| self.player_vehicle_index().map(|i| self.vehicles[i].team))
            .or(self.pedestrian.driver_team)
            .or_else(|| self.vehicles.first().map(|v| v.team))
            .unwrap_or(0);
        self.note_map_cars();
        let scale = |team| {
            self.damage_levels
                .factor(self.ai_skill, self.local_peer_id.is_some(), user_team, team)
        };
        let pedestrian_scale = scale(user_team);
        let ped_hit = |amount| difficulty::pedestrian_damage(amount, pedestrian_scale);
        if let Some(rt) = &mut self.mission_runtime {
            rt.set_artillery_damage_scale(scale);
        }
        // A local host can have several pending drivers. Reserve their
        // destinations even while the outgoing cars have no collision.
        let mut living_positions: Vec<(u32, Vec3)> = self
            .vehicles
            .iter()
            .filter_map(|v| {
                if v.is_active() {
                    return Some((v.id, v.position));
                }
                let i = v.regen.as_ref()?.spawn?;
                Some((v.id, self.world.spawn_points.get(i)?.position))
            })
            .collect();
        // 0x10030378 also keeps clear of a driver who is on foot.
        if self.mission_runtime.is_none() {
            if self.player_control == ControlMode::OnFoot
                && self.pedestrian.health > 0.
                && let Some(car) = self.vehicles.first()
            {
                living_positions.push((car.id, self.pedestrian.position));
            }
            let bots = self.bots_on_foot.iter().filter(|b| b.alive());
            living_positions.extend(bots.map(|b| (b.id, b.ped.position)));
            let peers = self.remote_pedestrians.iter().filter(|p| !p.is_dead());
            living_positions.extend(peers.map(|p| (p.peer_id, p.position)));
        }
        let ctt_mode = self.mode_runtime.mode == GameMode::CaptureTheTrout;
        let regen_team = |team| {
            if ctt_mode {
                (team != 0).then_some(team)
            } else {
                Some(0)
            }
        };
        // The mark goes with the body, whoever drives it. Free once no such car stands anywhere.
        let mut standing: Vec<u32> = (self.vehicles.iter())
            .filter(|v| !v.mission_hidden)
            .filter_map(|v| v.map_car)
            .collect();
        // One lost in a driver's hands returns to the place of a car that was cleared away.
        for (vi, veh) in self.vehicles.iter_mut().enumerate() {
            let cleared = veh.mission_hidden && veh.destroyed && !veh.occupied && !veh.is_player;
            // Online the host's own rule brings them back.
            let keeps = self.mission_runtime.is_some() || self.local_peer_id.is_some();
            if keeps || !cleared || veh.driver_lost || veh.regen.is_some() {
                continue;
            }
            let mut cars = self.map_cars.iter().flatten();
            let gone = |c: &u32| !standing.contains(c);
            let Some((car, guns, specials)) = cars.find(|c| c.0.map_car.as_ref().is_some_and(gone))
            else {
                break;
            };
            let id = veh.id;
            veh.clone_from(car);
            veh.id = id;
            self.vehicle_weapons[vi].clone_from(guns);
            self.vehicle_specials[vi].clone_from(specials);
            standing.extend(car.map_car);
        }
        let mut player_replaced = false;
        let walking: Vec<u32> = self
            .bots_on_foot
            .iter()
            .filter(|b| b.alive())
            .map(|b| b.id)
            .collect();
        // Kill Fest and Scored share the script that sends drivers out on foot (0x10007450).
        let may_walk = (solo_ai || host_ai)
            && self.mission_runtime.is_none()
            && matches!(
                self.mode_runtime.mode,
                GameMode::KillFest | GameMode::Scored
            );
        for (vi, veh) in self.vehicles.iter_mut().enumerate() {
            veh.cheat_stranded = (syrup || freeze) && Some(veh.id) != p_vid;
            if freeze && Some(veh.id) != p_vid {
                continue;
            }
            veh.damage_scale = scale(veh.team);
            // His wreck is long gone, but its driver was still about. Now he needs a new car.
            let bereft = self.mission_runtime.is_none()
                && veh.mission_hidden
                && veh.driver_lost
                && !walking.contains(&veh.id);
            if veh.mission_hidden && veh.regen.is_none() && !bereft {
                veh.reset_wakes();
                continue;
            }
            if self.remote_vehicle_ids.contains(&veh.id) {
                veh.position += veh.velocity * dt;
                let g = self.world.sample_ground(veh.position);
                if veh.position.y < g.height {
                    veh.position.y = g.height;
                }
                if !veh.destroyed && veh.spec.locomotion == ChassisLocomotion::Wheeled {
                    let signed_speed = veh.velocity.dot(veh.rotation * Vec3::Z);
                    veh.wheel_spin += signed_speed / veh.spec.wheel_radius.max(0.01) * dt;
                }
                veh.horn_time = (veh.horn_time - dt).max(0.);
                continue;
            }
            // The local Melee manager retires abandoned wrecks. Keep the
            // roster slot for score identity and a later PEDO replacement.
            if self.mission_runtime.is_none() && veh.destroyed && !veh.occupied && !bereft {
                let carrying = self
                    .mode_runtime
                    .potato
                    .as_ref()
                    .is_some_and(|p| p.carrier_vehicle_id == Some(veh.id))
                    || self
                        .mode_runtime
                        .trouts
                        .iter()
                        .any(|t| t.carrier_vehicle_id == Some(veh.id));
                if veh.wreck_expired(dt, carrying) {
                    let mark = veh.map_car.take().unwrap_or(u32::MAX);
                    veh.mission_hidden = true;
                    veh.clear_threats();
                    self.emitters.retire_mounts(veh.id);
                    // 0x10033122 frees the map's entry with the wreck, and a new car takes it.
                    let mut cars = self.map_cars.iter().flatten();
                    let solo = self.local_peer_id.is_none();
                    let gone = |c: &u32| solo && (*c == mark || !standing.contains(c));
                    if let Some((car, guns, specials)) =
                        cars.find(|c| c.0.map_car.as_ref().is_some_and(gone))
                    {
                        let id = veh.id;
                        veh.clone_from(car);
                        veh.id = id;
                        self.vehicle_weapons[vi].clone_from(guns);
                        self.vehicle_specials[vi].clone_from(specials);
                    }
                    continue;
                }
            }
            // 0x100d808b..813e latches the request without a delay.
            // Host bots have no input bank, so request automatically.
            let requested = if Some(veh.id) == p_vid {
                cmd.vehicle.fire || self.mp_auto_respawn || self.respawn_requested
            } else {
                (veh.occupied || veh.driver_lost)
                    && drives_bot(veh.id)
                    && !walking.contains(&veh.id)
            };
            if host_ai && bot_ids.contains(&veh.id) && !veh.occupied {
                // Also for a bot that was on foot when its host left the room.
                veh.driver_lost = true;
            }
            if Some(veh.id) == p_vid && std::mem::take(&mut veh.driver_lost) {
                // The player took the empty car before its driver came back.
                veh.regen = None;
            }
            if (veh.destroyed || veh.driver_lost)
                && self.mission_runtime.is_none()
                && veh.regen.is_none()
                && requested
            {
                veh.regen = Some(RegenRequest {
                    from_wreck: true,
                    ..Default::default()
                });
            }
            if let Some(request) = &mut veh.regen {
                let wreck = request.from_wreck;
                // The actor sound is separate from the structure's entry cue.
                if !wreck && !request.from_ped && request.age < 0.4 && request.age + dt >= 0.4 {
                    self.events.push(SimEvent::RegenCar {
                        position: veh.position,
                    });
                }
                // +0x754 stage 3 drops the old car from the scene at .8 s.
                veh.mission_hidden = request.from_ped || (!wreck && request.age + dt >= 0.8);
                living_positions.retain(|&(id, _)| id != veh.id);
                if wreck && self.world.spawn_points.is_empty() {
                    // The race courses have no markers at all, so nothing would ever come.
                    let (mut pos, rot) = pick_team_spawn(
                        &self.world,
                        veh.team,
                        false,
                        &living_positions,
                        veh.id,
                        vi,
                    );
                    pos.y = self.world.sample_ground(pos).height + 0.08;
                    veh.regen = None;
                    veh.mission_hidden = false;
                    veh.occupied |= std::mem::take(&mut veh.driver_lost);
                    veh.reset_at(pos, rot);
                    self.emitters.retire_mounts(veh.id);
                    veh.reset_replacement_state(
                        &mut self.vehicle_weapons[vi],
                        &mut self.vehicle_specials[vi],
                        now,
                    );
                    player_replaced |= Some(veh.id) == p_vid;
                    living_positions.push((veh.id, veh.position));
                } else if let Some(index) = request.advance(
                    dt,
                    &self.world,
                    regen_team(veh.team),
                    &living_positions,
                    &mut self.spawn_rng,
                ) {
                    // 0x10034ff7: the driver sits down first, then the engine starts.
                    veh.occupied |= std::mem::take(&mut veh.driver_lost);
                    veh.regenerate(&self.world, &self.world.spawn_points[index]);
                    self.emitters.retire_mounts(veh.id);
                    veh.reset_replacement_state(
                        &mut self.vehicle_weapons[vi],
                        &mut self.vehicle_specials[vi],
                        now,
                    );
                    living_positions.push((veh.id, veh.position));
                    if Some(veh.id) == p_vid {
                        player_replaced = true;
                        let message = if wreck {
                            "Vehicle respawned!"
                        } else {
                            "Vehicle regenerated!"
                        };
                        self.events.push(SimEvent::HelperMessage(message.into()));
                    }
                } else if let Some(i) = request.spawn {
                    living_positions.push((veh.id, self.world.spawn_points[i].position));
                }
                continue;
            }
            if Some(veh.id) == p_vid
                && let Some(push) =
                    self.arena_fence
                        .track(&self.world.terrain.splines, p_vid, veh.position, dt)
            {
                veh.velocity += push * dt;
            }
            let ev = vehicle::step_chassis(veh, bot_inputs[vi], &self.world, dt);
            if let Some((id, damage, normal)) = ev.structure_hit {
                self.world
                    .damage_direct_prop(id, damage, normal, &mut self.events);
            }
            #[cfg(test)]
            mission::wave72::trace_vehicle(veh, bot_inputs[vi]);
            let may_walk = may_walk && Some(veh.id) != p_vid && veh.occupied && drives_bot(veh.id);
            if may_walk
                && mission::MissionRuntime::flipped(veh)
                && let Some(bot) = bots_on_foot::BotOnFoot::leave(veh, &self.world, false)
            {
                self.bots_on_foot.push(bot);
                continue;
            }
            if Some(veh.id) != p_vid && !veh.destroyed {
                // Bot recovery uses the port's horizontal speed and timer.
                // Mission isFlipped has its own 3D speed gate (0x1001122d).
                // Below 0.25 the wheels no longer drive, so a car on its side is stuck as well.
                let tipped = veh.overturned
                    || (veh.up().y <= 0.25 && veh.spec.locomotion == ChassisLocomotion::Wheeled);
                if tipped && veh.speed_mps < 4.0 {
                    veh.bot_overturned_timer += dt;
                    if veh.bot_overturned_timer > 4.5 {
                        veh.recover_upright(&self.world);
                    }
                } else {
                    veh.bot_overturned_timer = 0.0;
                }
                if self.mission_runtime.is_none()
                    && veh.bot_reverse_timer <= 0.
                    && veh.spec.locomotion == ChassisLocomotion::Wheeled
                    && veh.grounded
                    && !veh.overturned
                    && ai::blocked_at_rest(veh, bot_inputs[vi], &self.world, &vehicles_snapshot)
                {
                    veh.bot_reverse_timer = 1.2;
                    veh.bot_stuck_timer = 0.;
                    veh.bot_path.clear();
                    veh.bot_path_timer = 0.;
                } else if veh.bot_tactic.is_none() {
                    ai::update_recovery(veh, bot_inputs[vi], ev.wall_impact_speed, dt);
                }
            }
            // mbrawl.slc PC 3510: a driver gives up on a car that cannot move after 2 s.
            if self.mission_runtime.is_none()
                && Some(veh.id) != p_vid
                && veh.occupied
                && veh.is_active()
                && drives_bot(veh.id)
                && !veh.has_forward_drive()
                && veh.speed_mps < 1.
            {
                veh.bot_dead_drive += dt;
                if veh.bot_dead_drive >= 2. {
                    if may_walk {
                        self.bots_on_foot.extend(bots_on_foot::BotOnFoot::leave(
                            veh,
                            &self.world,
                            false,
                        ));
                    }
                    veh.driver_lost |= std::mem::take(&mut veh.occupied);
                }
            } else {
                veh.bot_dead_drive = 0.;
            }
            if ev.regen_started && self.mission_runtime.is_none() {
                // +0x198 (Melee = Instant Action + Online MP), wreck, pending and ownership gates at 0x100a0629.
                // The first reservation goes out immediately (last = now - 1).
                let mut request = RegenRequest::default();
                living_positions.retain(|&(id, _)| id != veh.id);
                request.advance(
                    0.,
                    &self.world,
                    regen_team(veh.team),
                    &living_positions,
                    &mut self.spawn_rng,
                );
                if let Some(i) = request.spawn {
                    living_positions.push((veh.id, self.world.spawn_points[i].position));
                }
                veh.regen = Some(request);
                veh.tire_audio = Default::default();
                veh.wheel_wakes.fill(None);
                self.events.push(SimEvent::GateSound {
                    sound: "regen.wav".into(),
                    position: veh.position,
                });
                continue;
            }
            if ev.chip_ejection && !veh.destroyed {
                if !veh.is_player && self.mission_runtime.is_none() {
                    if may_walk {
                        self.bots_on_foot.extend(bots_on_foot::BotOnFoot::leave(
                            veh,
                            &self.world,
                            true,
                        ));
                    }
                    veh.driver_lost |= std::mem::take(&mut veh.occupied);
                }
                self.events
                    .push(SimEvent::DriverEjected { vehicle_id: veh.id });
            }
            if let Some((prop, position, damage)) = ev.contact
                && let Some(sound) = self.world.collision_sound(prop)
            {
                self.events.push(SimEvent::Impact {
                    sound,
                    position,
                    damage,
                });
            }
            if let Some((damage, position, surface)) = ev.landing {
                self.events.push(SimEvent::Impact {
                    sound: self.world.landing_sound(surface),
                    position,
                    damage,
                });
            }
            let failed = veh.internal_damage.engine_failed();
            if failed && !veh.engine_failed {
                // 0x1007d11f, 0x1007d382
                self.events.push(SimEvent::GateSound {
                    sound: "eexodama.wav".into(),
                    position: veh.position,
                });
            }
            veh.engine_failed = failed;
            veh.horn_time = if !veh.is_active() {
                0.
            } else if bot_inputs[vi].horn && veh.occupied && !veh.spec.has_siren {
                veh.horn_time.max(0.35)
            } else {
                (veh.horn_time - dt).max(0.)
            };
            if ev.brake_noise > 0 {
                self.events.push(SimEvent::BrakeDamageCue {
                    vehicle_id: veh.id,
                    volume_pct: ev.brake_noise,
                });
            }
            if ev.suspension_clunk {
                self.events
                    .push(SimEvent::SuspensionClunk { vehicle_id: veh.id });
            }
            if ev.trans_grind {
                self.events.push(SimEvent::TransmissionGrind {
                    vehicle_id: veh.id,
                    position: veh.position,
                });
            }
            self.world.drive_through(veh, &mut self.events);
        }
        // 0x100308bc: each claim also goes to the other machines.
        for v in &self.vehicles {
            if let Some(request) = &v.regen
                && let Some(marker) = request.spawn
                && request.sends > 0
                && request.since_send_ms == 0.
                && self.local_peer_id.is_some()
                && !self.remote_vehicle_ids.contains(&v.id)
            {
                self.events.push(SimEvent::SpawnClaimed {
                    vehicle_id: v.id,
                    marker: marker as u32,
                });
            }
        }
        if player_replaced {
            self.finish_player_respawn();
        }
        let mut blasts = pending.blasts;
        let gate_revision = self.world.gate_revision;
        for (sound, position) in self.world.step_gates_and_switches(dt) {
            self.events.push(SimEvent::GateSound { sound, position });
        }

        // Retail NM1: advance smooth remote vehicle & pedestrian pose interpolation/extrapolation.
        self.step_remote_pose_smoothing(dt);
        self.step_stand_ins(dt);

        self.hear_car_doors();

        // Retail NH4: track player engine on/off transition timestamp for HUD power fade.
        if let Some(pidx) = self.player_vehicle_index() {
            let cur_eng = self.vehicles[pidx].engine_powered();
            let car = &self.vehicles[pidx];
            if car.is_active() {
                let running = cur_eng && car.ignition_delay() == 0.;
                // 0x101419d9: the lamps go on blinking during a film, only without the beep.
                if self.damage_lamps.step(&car.internal_damage, running, dt) && !scene {
                    self.events.push(SimEvent::DamageAlarm);
                }
            } else {
                self.damage_lamps = Default::default();
            }
            match self.player_engine_last_state {
                Some((prev, _)) if prev == cur_eng => {}
                _ => {
                    self.player_engine_last_state = Some((cur_eng, self.sim_time));
                }
            }
        }

        // Gate solidity changes after integration. Resolve a newly active
        // overhead leaf before publishing the pose for this tick.
        if gate_revision != self.world.gate_revision {
            for v in &mut self.vehicles {
                if v.is_active() && v.spec.locomotion == vehicle::ChassisLocomotion::Wheeled {
                    v.resolve_roof(&self.world);
                }
            }
        }
        let pedestrian_cuts = self.resolve_vehicle_collisions(dt);
        // 0x10079110 credits the other actor of a fatal contact (0x100795ee), and CAR +0x88
        // then scores and blasts like any other death (0x100680b1, 0x10068489).
        for i in 0..self.vehicles.len() {
            let car = &mut self.vehicles[i];
            let potato = std::mem::take(&mut car.potato_blast);
            let crash = car.crash_death.take();
            if !potato && crash.is_none() {
                continue;
            }
            let attacker = crash.flatten();
            let position = car.position;
            // The potato's victim was scored when the fuse ran out.
            if !potato {
                self.events.push(SimEvent::VehicleDestroyed {
                    target_id: car.id,
                    attacker_id: attacker,
                    position,
                    message: format!("{} crashed and burned!", car.driver_name),
                    on_foot: false,
                });
            }
            if !self.vehicles[i].spec.is_bunker() {
                let start = self.events.len();
                weapons::death_blast(
                    position,
                    attacker,
                    &mut self.vehicles,
                    &mut self.events,
                    &mut blasts,
                );
                self.report_wreck_blast(i, start);
            }
        }
        #[cfg(test)]
        mission::wave75::trace_pairs(self);

        self.decoys
            .retain_mut(|d| d.step(dt, &self.world, self.wind));

        // These visual explosions have already dealt direct damage, or
        // belong to a cosmetic replay. Never feed them back into local splash.
        let mut visual_explosions = Vec::new();
        let mut foot_hits = Vec::new();
        let mut burning = false;
        // PEDO +0x38 queries fire before the strip manager retires it.
        if self.player_control == ControlMode::OnFoot
            && let Some(h) = weapons::fire_contact(&self.hazards, self.pedestrian.position)
        {
            foot_hits.push((0, self.pedestrian.health, Some(h.owner_vehicle_id)));
            burning = true;
            if self.pedestrian.health > 0. {
                // 0x1009561d
                self.events.push(SimEvent::MissionVo {
                    clip: "gntauv64.wav".into(),
                });
            }
        }
        let local_vid_for_ped = self.vehicles.first().map(|v| v.id).unwrap_or(1);
        // A car checks the strip in +0x38 (0x100618e7). Existing
        // attachments follow their host, ahead of newly fired rounds.
        weapons::contact_strips(
            &self.hazards,
            &mut self.vehicles,
            self.mission_runtime.as_ref(),
            self.pedestrian.script_controlled,
            &mut self.events,
        );
        for veh in &mut self.vehicles {
            if freeze && Some(veh.id) != p_vid {
                continue;
            }
            veh.threats.register_damage(&mut self.next_status_id);
            if !veh.mission_hidden && veh.regen.is_none() {
                if self.remote_vehicle_ids.contains(&veh.id) {
                    veh.tick_magma(dt);
                    veh.tick_havik(dt);
                    veh.tick_paint(dt);
                } else {
                    veh.tick_attachments(dt);
                }
            }
        }
        // Sweep pedestrians before world contact for each shot, preserving
        // projectile order even for a blast that hits a pedestrian first.
        let pedestrian_hit = |shot: &Projectile,
                              p_start: Vec3,
                              beam_end: Option<Vec3>,
                              events: &mut Vec<SimEvent>| {
            if matches!(
                shot.class,
                WeaponClass::OrbitalUplink | WeaponClass::DropperPaint
            ) {
                // Only the timed blast damages a pedestrian, and paint is for cars.
                return None;
            }
            let p_end = beam_end.unwrap_or_else(|| shot.position_after(dt));
            // Keep a hit at fraction zero when a ray starts inside an
            // obstruction. Only a stationary shell needs the point test.
            let beam = matches!(shot.class, WeaponClass::Laser | WeaponClass::Flame);
            let through = beam || shot.class == WeaponClass::Mortar;
            if beam || (shot.class != WeaponClass::AcidThrower && p_start != p_end) {
                let local = (self.player_control == ControlMode::OnFoot
                    && self.pedestrian.health > 0.
                    && shot.owner_vehicle_id != local_vid_for_ped)
                    .then_some((None, self.pedestrian.position));
                let peers = self
                    .remote_pedestrians
                    .iter()
                    .filter(|p| p.peer_id != shot.owner_vehicle_id && !p.is_dead())
                    .filter(|_| through || !shot.cosmetic)
                    .map(|p| (Some(p.peer_id), p.position));
                let (position, peer) =
                    weapons::beam_pedestrian(p_start, p_end, local.into_iter().chain(peers))?;
                if !shot.cosmetic {
                    if let Some(target_id) = peer {
                        events.push(SimEvent::VehicleHit {
                            target_id,
                            attacker_id: shot.owner_vehicle_id,
                            damage: shot.damage,
                            position,
                            weapon_class: shot.class,
                            from_handgun: shot.from_handgun,
                            person: true,
                        });
                    } else {
                        foot_hits.push((
                            events.len(),
                            ped_hit(shot.damage),
                            Some(shot.owner_vehicle_id),
                        ));
                        events.push(SimEvent::PedestrianShot {
                            position,
                            damage: shot.damage,
                        });
                    }
                }
                return Some((position, peer));
            }
            let acid = shot.class == WeaponClass::AcidThrower;
            let person_hit = |feet: Vec3| -> Option<Vec3> {
                let seg = p_end - p_start;
                if acid {
                    // A cloud, not a round.
                    let center = feet + Vec3::Y * 0.95;
                    let t = (center - p_start).dot(seg) / seg.length_squared().max(1e-6);
                    let contact = p_start + seg * t.clamp(0., 1.);
                    return (contact.distance_squared(center) <= 1.15 * 1.15).then_some(contact);
                }
                let axis = seg.normalize_or(Vec3::NEG_Y);
                weapons::body_entry(p_start, axis, seg.length(), feet)
                    .map(|entry| p_start + axis * entry)
            };
            let p_owner = shot.owner_vehicle_id;
            let p_dmg = shot.damage;
            let p_class = shot.class;
            let p_handgun = shot.from_handgun;
            let p_cosmetic = shot.cosmetic;
            let mut hit_ped = None;
            let mut struck = None;

            if self.player_control == ControlMode::OnFoot
                && self.pedestrian.health > 0.0
                && p_owner != local_vid_for_ped
            {
                if let Some(contact) = person_hit(self.pedestrian.position) {
                    hit_ped = Some(contact);
                    if !p_cosmetic && p_class != WeaponClass::AcidThrower {
                        foot_hits.push((events.len(), ped_hit(p_dmg), Some(p_owner)));
                        events.push(SimEvent::PedestrianShot {
                            position: contact,
                            damage: p_dmg,
                        });
                    }
                }
            }
            let hit_local = hit_ped.is_some();
            if !hit_local && !p_cosmetic {
                for rp in &self.remote_pedestrians {
                    if rp.peer_id == p_owner || rp.is_dead() {
                        continue;
                    }
                    if let Some(contact) = person_hit(rp.position) {
                        hit_ped = Some(contact);
                        struck = Some(rp.peer_id);
                        if p_class == WeaponClass::AcidThrower {
                            break;
                        }
                        events.push(SimEvent::VehicleHit {
                            target_id: rp.peer_id,
                            attacker_id: p_owner,
                            damage: p_dmg,
                            position: contact,
                            weapon_class: p_class,
                            from_handgun: p_handgun,
                            person: true,
                        });
                        break;
                    }
                }
            }
            hit_ped.map(|position| (position, struck))
        };
        self.launched.clear();
        if self.local_peer_id.is_some() {
            let fired = self.projectiles.iter();
            self.launched.extend(
                fired
                    .filter(|p| p.id >= first_round && !p.cosmetic)
                    .cloned(),
            );
        }
        weapons::step_with_decoys(
            dt,
            weapons::ProjectileWorld::Live {
                world: &mut self.world,
                mission: self.mission_runtime.as_mut(),
                user_scripted: self.pedestrian.script_controlled,
                emitters: &mut self.emitters,
                next_field_id: &mut self.next_field_id,
                next_status_id: &mut self.next_status_id,
            },
            &self.decoys,
            &mut self.vehicles,
            &mut self.projectiles,
            &mut self.hazards,
            &mut self.active_laser_beams,
            &mut self.events,
            pedestrian_hit,
            &mut visual_explosions,
            &mut blasts,
        );
        if let Some(i) = self.player_vehicle_index() {
            for shot in &self.projectiles {
                if shot.target_vehicle_id == p_vid {
                    match shot.class {
                        WeaponClass::RadarMissile => warnings[0] = 2,
                        WeaponClass::IrMissile => warnings[1] = 2,
                        _ => {}
                    }
                }
            }
            if !self.vehicles[i].is_active() || self.vehicles[i].threats.radar_cloak_timer > 0. {
                warnings = [0; 2];
            }
            weapons::seeker_warnings(&mut self.vehicles[i], warnings, &mut self.events);
            let car = &self.vehicles[i];
            let powered = car.is_active() && car.engine_powered() && car.ignition_delay() == 0.;
            let shields = &car.spec.shields;
            let shielded = [shields.radar_shield, shields.heat_shield];
            let on = self.seeker_lamps.step(warnings, powered, dt);
            for (on, shielded) in on.into_iter().zip(shielded) {
                if on && !scene {
                    self.events.push(SimEvent::SeekerAlarm { shielded });
                }
            }
            let burning = car.threats.fire_timer > 0. || car.threats.oil_slick_timer > 0.;
            self.alarm_tones = [warnings.contains(&2), burning].map(|a| a && powered && !scene);
        } else {
            self.seeker_lamps = Default::default();
            self.alarm_tones = [false; 2];
        }
        // PEDO +0x38 and +0x3c both precede the mission pass. Hit
        // indices merge direct rounds with blasts in dispatch order.
        let mut respawn_on_foot = pending.foot;
        let mut foot_death = None;
        // Nobody sat in the car that killed the player.
        let mut driverless = false;
        if pending.foot {
            foot_death = self.foot_death_event(local_vid_for_ped, Some(local_vid_for_ped));
        } else if self.player_control == ControlMode::OnFoot && !dead_on_foot {
            let ped_pos = self.pedestrian.position;
            self.pedestrian.collect_blasts(
                &self.events,
                0,
                &blasts,
                None,
                pedestrian_scale,
                &mut foot_hits,
            );
            for i in pedestrian_cuts {
                let v = &self.vehicles[i];
                foot_hits.push((
                    self.events.len(),
                    ped_hit(v.contact_damage_bonus * dt),
                    Some(v.id),
                ));
                self.events.push(SimEvent::GateSound {
                    sound: "wcarbcut.wav".into(),
                    position: ped_pos,
                });
            }
            let mut run_over_by = fatal_landing.flatten();
            for v in &mut self.vehicles {
                self.pedestrian.vehicle_touch(v);
                if let Some((damage, bumper)) = self.pedestrian.car_impact(v) {
                    self.events.push(if bumper {
                        SimEvent::GateSound {
                            sound: "structo.wav".into(),
                            position: ped_pos,
                        }
                    } else {
                        self.world.pedestrian_impact(ped_pos, damage)
                    });
                    if damage > 0. {
                        run_over_by = Some(v.id);
                        foot_hits.push((self.events.len(), damage, Some(v.id)));
                        self.events.push(SimEvent::HelperMessage(format!(
                            "Run over by {}!",
                            v.driver_name
                        )));
                    }
                }
            }
            // 0x100955cb: a fire on the ground kills without asking the script's protection.
            let spared = if burning {
                self.local_peer_id.is_none() && self.cheat_god_mode
            } else {
                self.user_invincible()
            };
            let death = if fatal_landing.is_some() {
                self.pedestrian.health = 0.;
                fatal_landing
            } else {
                self.pedestrian.take_hits(&mut foot_hits, spared)
            };
            if let Some(owner) = death {
                driverless = owner.is_some()
                    && owner == run_over_by
                    && self
                        .vehicles
                        .iter()
                        .any(|v| Some(v.id) == owner && !v.occupied);
                foot_death = self.foot_death_event(local_vid_for_ped, owner);
                respawn_on_foot = true;
            }
        }
        self.hurt_mission_people(0, &blasts, true);
        if self.mission_runtime.is_none() && (solo_ai || host_ai) {
            for v in &mut self.vehicles {
                if drives_bot(v.id) && !self.remote_vehicle_ids.contains(&v.id) {
                    v.retry_engine();
                }
            }
        }
        self.step_bots_on_foot(&blasts, dt);
        let before_vm = self.events.len();
        // 0x100d91a4 precedes the status list at 0x100d963f. A lethal
        // burn is visible to isDead on the following VM pass.
        if self.local_peer_id.is_none() && self.mission_runtime.is_some() {
            blasts.extend(self.step_mission_runtime(dt, any_keypress));
        }

        // 0x100796cb refreshes duration only. An intervening mission
        // order can change either controller before the next burn tick.
        for i in 0..self.vehicles.len() {
            let v = &self.vehicles[i];
            if v.threats.acid_timer > 0.
                && let Some(owner) = v.threats.acid_owner
            {
                let scripted = self
                    .vehicles
                    .iter()
                    .any(|v| v.id == owner && v.script_controlled);
                self.vehicles[i].threats.acid_rate_mult =
                    weapons::burn_multiplier(v, owner == v.id, scripted);
            }
            let v = &self.vehicles[i];
            if v.threats.fire_timer > 0.
                && let Some(owner) = v.threats.fire_owner
            {
                let driver = v.fire_driver.as_deref();
                let scripted = weapons::source_scripted(
                    driver,
                    owner,
                    &self.vehicles,
                    self.mission_runtime.as_ref(),
                    self.pedestrian.script_controlled,
                );
                self.vehicles[i].threats.fire_rate_mult =
                    weapons::burn_multiplier(v, driver.is_none() && owner == v.id, scripted);
            }
        }
        // Global newest-first order matters even across targets: the
        // first wreck can kill the next target with its own blast.
        let mut statuses = Vec::new();
        for (i, veh) in self.vehicles.iter().enumerate() {
            if veh.mission_hidden
                || veh.regen.is_some()
                || self.remote_vehicle_ids.contains(&veh.id)
            {
                continue;
            }
            let t = &veh.threats;
            if let Some(order) = t.fire_order {
                statuses.push((order, i, vehicle::DamageStatus::Fire));
            }
            if let Some(order) = t.acid_order {
                statuses.push((order, i, vehicle::DamageStatus::Acid));
            }
        }
        statuses.sort_unstable_by_key(|s| std::cmp::Reverse(s.0));
        for (_, i, kind) in statuses {
            let veh = &mut self.vehicles[i];
            if let Some(attacker_id) = vehicle::tick_status(veh, dt, kind) {
                let position = veh.position;
                self.events.push(SimEvent::VehicleDestroyed {
                    target_id: veh.id,
                    attacker_id,
                    position,
                    message: format!("{} burned up!", veh.driver_name),
                    on_foot: false,
                });
                if veh.spec.is_bunker() {
                    continue;
                }
                let start = self.events.len();
                weapons::death_blast(
                    position,
                    attacker_id,
                    &mut self.vehicles,
                    &mut self.events,
                    &mut blasts,
                );
                self.report_wreck_blast(i, start);
            }
        }
        // A status death can create a second, post-VM wave of blasts.
        if !respawn_on_foot
            && self.player_control == ControlMode::OnFoot
            && self.events.len() > before_vm
        {
            self.pedestrian.collect_blasts(
                &self.events,
                before_vm,
                &blasts,
                None,
                pedestrian_scale,
                &mut foot_hits,
            );
            if let Some(owner) = self
                .pedestrian
                .take_hits(&mut foot_hits, self.user_invincible())
            {
                foot_death = self.foot_death_event(local_vid_for_ped, owner);
                respawn_on_foot = true;
            }
        }
        self.hurt_mission_people(before_vm, &blasts, false);
        if let Some(rt) = &mut self.mission_runtime {
            rt.blast_artillery(&mut self.world, &blasts, &mut self.events);
        }
        if let Some(rt) = &self.mission_runtime {
            self.remote_pedestrians = rt.people();
        }
        for blast in blasts.iter().filter(|b| b.props) {
            if let Some(&SimEvent::Explosion {
                position, radius, ..
            }) = self.events.get(blast.event)
            {
                self.world.blast_props(
                    position,
                    blast.class,
                    blast.damage,
                    radius,
                    None,
                    &mut self.events,
                );
            }
        }
        // A peer never runs our blasts, so the splash on their body is ours to report.
        for blast in &blasts {
            let (
                Some(attacker_id),
                Some(&SimEvent::Explosion {
                    position: center,
                    radius,
                    ..
                }),
            ) = (blast.owner, self.events.get(blast.event))
            else {
                continue;
            };
            for peer in self
                .remote_pedestrians
                .iter()
                .filter(|p| !p.is_dead() && !mission::is_person(p.peer_id))
                .filter(|p| blast.struck != Some(Some(p.peer_id)))
            {
                let damage = blast.damage
                    * weapons::splash_falloff(blast.class, peer.position.distance(center), radius);
                if damage > 0. {
                    self.events.push(SimEvent::VehicleHit {
                        target_id: peer.peer_id,
                        attacker_id,
                        damage,
                        position: peer.position,
                        weapon_class: blast.class,
                        from_handgun: false,
                        person: true,
                    });
                }
            }
        }
        // BUNK +88 constructs a visual effect at 0x10052b9b, without
        // CAR's radial damage call. Keep it out of the PEDO splash pass.
        for event in &self.events {
            if let SimEvent::VehicleDestroyed {
                target_id,
                position,
                ..
            } = event
                && (self
                    .mission_runtime
                    .as_ref()
                    .and_then(|rt| rt.bunker_shooter(*target_id))
                    .is_some()
                    || self
                        .vehicles
                        .iter()
                        .any(|v| v.id == *target_id && v.spec.is_bunker()))
            {
                visual_explosions.push(SimEvent::Explosion {
                    position: *position,
                    radius: 7.5,
                    look: weapons::BlastLook::Ring,
                });
            }
        }
        self.events.extend(visual_explosions);
        let destroyed_events: Vec<_> = self
            .events
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match e {
                SimEvent::VehicleDestroyed {
                    target_id,
                    attacker_id,
                    ..
                } => Some((
                    *target_id,
                    *attacker_id,
                    modes::KillTeams {
                        on_foot: foot_death == Some(i),
                        driverless: driverless && foot_death == Some(i),
                        across: false,
                        mission: self.mission_runtime.is_some(),
                        firing: self
                            .mission_runtime
                            .as_ref()
                            .and_then(|rt| rt.firing_team(i)),
                        victim: self
                            .mission_runtime
                            .as_ref()
                            .filter(|_| foot_death == Some(i))
                            .and_then(|rt| rt.user_team),
                    },
                )),
                _ => None,
            })
            .collect();
        for (tid, aid, team) in destroyed_events {
            // N1: remote shadow victims are authoritative via peer_killed; skip local record_kill
            // so a shadow car dying locally + peer_killed arriving never double-counts the kill.
            if self.remote_vehicle_ids.contains(&tid) {
                continue;
            }
            if tid == local_vid_for_ped
                && self.player_control == ControlMode::OnFoot
                && !respawn_on_foot
                && self.mission_runtime.is_none()
            {
                // Only the parked shell died. The PEDO is still carrying.
                continue;
            }
            self.record_kill_for_team(tid, aid, team);
        }

        // Driver deaths score against the occupied vehicle, but do not
        // create a wreck, a blast or a live pedestrian. A simultaneous
        // chassis death has already scored above.
        for i in 0..self.vehicles.len() {
            let car = &mut self.vehicles[i];
            let Some(index) = car.headshot_hit.take() else {
                continue;
            };
            let Some(SimEvent::VehicleHit {
                target_id,
                attacker_id,
                ..
            }) = self.events.get(index)
            else {
                continue;
            };
            if car.destroyed || *target_id != car.id || self.remote_vehicle_ids.contains(&car.id) {
                continue;
            }
            let attacker = *attacker_id;
            let firing = self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.firing_team(index));
            self.headshot_kill(i, attacker, firing);
        }

        // The wreck retains its pre-boarding team. A pedestrian death uses USER’s team.
        if respawn_on_foot {
            self.foot_death();
        }

        // A dead walker still counts for the team and drops a trout where they lie.
        let with_dead = self.mode_runtime.mode == GameMode::CaptureTheTrout;
        let pedestrians = self.objective_pedestrians(with_dead);
        let before_mode = self.events.len();
        self.mode_runtime.remote_fuse = self.local_peer_id.is_some() && !self.mp_is_host;
        (self.mode_runtime.remote_cars).clone_from(&self.remote_vehicle_ids);
        let before_tick = self.mode_runtime.match_time;
        let expired = self.mode_runtime.step_with_pedestrians(
            dt,
            &self.world,
            &mut self.vehicles,
            &pedestrians,
            self.simtext.as_ref(),
            &mut self.events,
        );
        self.step_score_hud(before_tick, dt);
        if let Some(i) = self.player_vehicle_index()
            && self.vehicles[i].id != self.last_car.0
        {
            self.last_car = (self.vehicles[i].id, self.vehicles[i].spec.vdf_file.clone());
        }
        if expired == Some(local_vid_for_ped) && self.player_control == ControlMode::OnFoot {
            // Expiry already charged a loss. Do not score a second suicide.
            self.foot_death();
        }

        // Fuse expiry is created by the mode step, after the kill ledger.
        // Earlier localized kills have already supplied their one feed line.
        let mut eject_player = false;
        let mut new_msgs = Vec::new();
        for (index, ev) in self.events.iter().enumerate() {
            match ev {
                SimEvent::VehicleDestroyed {
                    message,
                    target_id,
                    attacker_id,
                    ..
                } if *attacker_id != Some(*target_id)
                    && (index >= before_mode || self.simtext.is_none()) =>
                {
                    new_msgs.push((message.clone(), false))
                }
                SimEvent::FeedMessage(m) => new_msgs.push((m.clone(), false)),
                SimEvent::HelperMessage(m) => new_msgs.push((m.clone(), true)),
                SimEvent::DriverEjected { vehicle_id } if Some(*vehicle_id) == p_vid => {
                    eject_player = true;
                }
                _ => {}
            }
        }
        for (message, helper) in new_msgs {
            if helper {
                self.push_helper(message);
            } else {
                self.push_feed(message);
            }
        }
        if eject_player
            && self
                .player_vehicle_index()
                .is_some_and(|i| Some(self.vehicles[i].id) == p_vid && !self.vehicles[i].destroyed)
        {
            self.force_exit_to_pedestrian();
        }

        if self
            .events
            .iter()
            .any(|e| matches!(e, SimEvent::PropBroken { .. }))
        {
            self.refresh_prop_support();
        }
        #[cfg(test)]
        mission::wave75::trace_events(self);
        for event in &self.events {
            if let SimEvent::VehicleDestroyed { target_id, .. } = event
                && self.remote_vehicle_ids.contains(target_id)
            {
                self.remote_wrecks.insert(*target_id, self.sim_time);
            }
        }
        // These were scored on arrival, so only the caller sees them.
        let mut out = std::mem::take(&mut self.net_events);
        out.extend_from_slice(&self.events);
        out
    }

    fn scope_walkers(&self) -> impl Iterator<Item = &RemotePedestrian> {
        let shown = self.local_peer_id.is_some() && self.mode_runtime.mode == GameMode::HotPotato;
        // 0x100b6353 passes over the dead.
        (self.remote_pedestrians.iter()).filter(move |p| shown && !p.is_dead())
    }

    /// Everyone the player's scope follows now. A newcomer makes it chirp (0x100b70ca).
    pub fn scope_contacts(&self) -> Option<std::collections::BTreeSet<u32>> {
        let me = &self.vehicles[self.player_vehicle_index()?];
        let near = |p| WeaponSlot::in_tracking_range(me.position, p);
        let cars = (self.vehicles.iter())
            .filter(|v| {
                v.id != me.id
                    && v.occupied
                    && v.is_active()
                    && v.engine_powered()
                    && v.threats.radar_cloak_timer <= 0.
                    && near(v.position)
            })
            .map(|v| v.id);
        let bases = (self.mode_runtime.trouts.iter())
            .filter(|t| near(t.home_pos))
            .map(|t| 9000 + t.team as u32);
        let walkers = self
            .scope_walkers()
            .filter(|p| near(p.position))
            .map(|p| p.peer_id);
        Some(cars.chain(bases).chain(walkers).collect())
    }

    /// Resolve the extended 0x100b6310 query used by the HUD and seekers.
    /// Ordinary target cycling and maintenance call 0x100b61a0 directly.
    pub fn tracking_target_position(
        &self,
        shooter_id: u32,
        target: TrackingTarget,
    ) -> Option<Vec3> {
        let vi = self
            .vehicles
            .iter()
            .position(|v| v.id == shooter_id && v.occupied && v.is_active())?;
        let shooter = &self.vehicles[vi];
        let online = self.local_peer_id.is_some();
        let position = match target {
            TrackingTarget::TroutBase(team)
                if online && self.mode_runtime.mode == GameMode::CaptureTheTrout =>
            {
                self.mode_runtime
                    .trouts
                    .iter()
                    .find(|t| t.team == team)?
                    .home_pos
            }
            TrackingTarget::Driver(id) if id != shooter_id => {
                if let Some(car) = self.vehicles.iter().find(|v| v.id == id && v.occupied) {
                    return self.valid_driver_target(vi, car).then_some(car.position);
                }
                if !online || self.mode_runtime.mode != GameMode::HotPotato {
                    return None;
                }
                if self.player_control == ControlMode::OnFoot && self.vehicles.first()?.id == id {
                    (self.pedestrian.health > 0.).then_some(self.pedestrian.position)?
                } else {
                    self.remote_pedestrians
                        .iter()
                        .find(|p| p.peer_id == id)?
                        .position
                }
            }
            _ => return None,
        };
        WeaponSlot::in_tracking_range(shooter.position, position).then_some(position)
    }

    fn valid_driver_target(&self, vi: usize, target: &VehicleState) -> bool {
        let shooter = &self.vehicles[vi];
        if shooter.id == target.id || !target.occupied || !target.is_active() {
            return false;
        }
        // 0x100b6212..0x100b62a3 compares against USER, not the target.
        // +0x38 is the parallel mount table (0x101cbdd8). The index
        // is the boolean result of comparing the selected word to 26.
        let local_team = self
            .player_vehicle_index()
            .map(|i| self.vehicles[i].team)
            .or(self.pedestrian.driver_team);
        let selected = if shooter.is_player {
            self.selected_weapon
        } else {
            0
        };
        let has_mount = self
            .vehicle_weapons
            .get(vi)
            .and_then(|slots| slots.get(usize::from(selected == 26)))
            .is_some_and(|slot| !slot.mount.is_empty());
        (local_team.is_some_and(|team| shooter.team != team) && has_mount)
            || WeaponSlot::valid_target(shooter, target)
    }

    fn bot_can_lock(&self, vi: usize, slot: &WeaponSlot, enemy: &VehicleState) -> bool {
        self.valid_driver_target(vi, enemy) && slot.seeker_aligned(&self.vehicles[vi], enemy)
    }

    fn update_bot_lock(&mut self, vi: usize, enemy: Option<&VehicleState>, dt: f32) -> bool {
        // +0x1f8 (seeker kind), not +0x228 (projectile class).
        // 0x100267d2 picks the first loaded seeker BEFORE cone testing.
        let slot = self.vehicle_weapons[vi]
            .iter()
            .take(6)
            .enumerate()
            .find(|(_, slot)| slot.class.requires_lock() && slot.ammo > 0);
        let seeker = slot.and_then(|(_, w)| {
            enemy
                .filter(|t| self.bot_can_lock(vi, w, t))
                .map(|_| w.class)
        });
        let bot = &mut self.vehicles[vi];
        if let Some((index, _)) = slot {
            bot.weapon_selection.selected = index;
        }
        let target = enemy.map(|e| e.id);
        if seeker.is_none() || seeker != bot.bot_seeker || target != bot.bot_lock_target {
            bot.bot_lock_progress = 0.;
        }
        bot.bot_seeker = seeker;
        bot.bot_lock_target = target;
        if seeker.is_some() {
            bot.bot_lock_progress = (bot.bot_lock_progress + dt * 0.5).min(1.);
        }
        bot.bot_lock_progress == 1.
    }

    fn player_target_valid(&self, car: &VehicleState) -> bool {
        if let Some(i) = self.player_vehicle_index() {
            return WeaponSlot::valid_target(&self.vehicles[i], car);
        }
        car.seeker_powered()
            && WeaponSlot::in_tracking_range(self.pedestrian.position, car.position)
    }

    /// The F3 view looks for a target first and buzzes when there is none (0x100c67f0).
    pub fn find_target_for_view(&mut self) -> bool {
        let found = self.ensure_enemy_target();
        if !found {
            self.events.push(SimEvent::TargetKey { found });
        }
        found
    }

    /// F3 explicitly requests an immediate search if the old pointer is invalid.
    pub fn ensure_enemy_target(&mut self) -> bool {
        if !(self.target_lock.targeted_vehicle_id)
            .and_then(|id| self.target_body(id))
            .is_some_and(|v| self.player_target_valid(v))
        {
            self.target_lock = TargetLockState::default();
            self.cycle_target(Some(false));
        }
        self.target_lock.targeted_vehicle_id.is_some()
    }

    // 0x100b6760 runs before validation. Loss therefore cannot switch
    // targets in the same update. View 2 has separate retry/exit times.
    fn auto_target(&mut self, dt: f32, target_view: bool) {
        self.target_view_expired = false;
        if let Some(id) = self.target_lock.targeted_vehicle_id {
            self.target_idle =
                if (self.target_body(id)).is_some_and(|v| v.team == self.player_team()) {
                    -30.
                } else {
                    0.
                };
            return;
        }
        self.target_idle += dt;
        if !target_view || self.target_idle > 1.8 {
            self.cycle_target(Some(false));
            if target_view
                && self.target_lock.targeted_vehicle_id.is_none()
                && self.target_idle > 3.
            {
                self.target_view_expired = true;
                self.target_idle = 0.;
            }
        }
    }

    /// The poetry key (0x100be1f0): Skye asks, Taurus recites and Skye thanks him. With an enemy
    /// about she says "not now". Online the key does nothing.
    pub fn recite(&mut self) {
        if self.local_peer_id.is_some() || self.speech.len() > 3 {
            return;
        }
        let team = self.player_team();
        let hunted = self.next_target(Some(false)).is_some()
            || self.target_lock.targeted_vehicle_id.is_some_and(|id| {
                self.target_body(id).is_some_and(|v| {
                    self.player_target_valid(v) && (team == 0 || v.team != 0 && v.team != team)
                })
            });
        let kinds: &[&[&str]] = if hunted {
            &[catalog::POETRY_NOT_NOW]
        } else {
            &[
                &["gnskyv35.wav"],
                catalog::RETAIL_POEMS,
                catalog::POETRY_THANKS,
            ]
        };
        let lines: Vec<String> = kinds
            .iter()
            .map(|lines| {
                self.effects_rng = self
                    .effects_rng
                    .wrapping_mul(214_013)
                    .wrapping_add(2_531_011);
                let roll = (self.effects_rng >> 16) as usize & 0x7fff;
                lines[roll % lines.len()].to_owned()
            })
            .collect();
        match &mut self.mission_runtime {
            Some(rt) => rt.queue_lines(lines),
            None => self.speech.extend(lines),
        }
    }

    /// The host started the line of the last `MissionVo` event, or failed to (0 seconds).
    pub fn voice_length(&mut self, seconds: f32) {
        match &mut self.mission_runtime {
            Some(rt) => rt.voice_length(seconds),
            None => self.speech_left = seconds.clamp(0., 120.),
        }
    }

    fn player_team(&self) -> i32 {
        self.player_vehicle_index()
            .map(|i| self.vehicles[i].team)
            .or(self.pedestrian.driver_team)
            .or_else(|| self.mission_runtime.as_ref().and_then(|rt| rt.user_team))
            .unwrap_or(1)
    }

    /// A car, or a mission's manned gun: both can be targeted.
    pub fn target_body(&self, id: u32) -> Option<&VehicleState> {
        (self.vehicles.iter())
            .find(|v| v.id == id)
            .or_else(|| self.mission_runtime.as_ref()?.bunker_shooter(id))
    }

    /// The body to aim at. A gun is aimed at where it turns (0x10092bb3), not at its foot.
    fn aimed_at(&self, id: u32) -> Option<VehicleState> {
        let mut body = self.target_body(id)?.clone();
        if let Some(pivot) = (self.mission_runtime.as_ref()).and_then(|rt| rt.gun_pivot(id)) {
            body.position = pivot;
        }
        Some(body)
    }

    /// The next target, and whether it was picked because it is the nearest.
    fn next_target(&self, friendly_only: Option<bool>) -> Option<(u32, bool)> {
        // 0x100b6f30: every search goes through manned guns too.
        let mut targets: Vec<&VehicleState> = self
            .vehicles
            .iter()
            .chain((self.mission_runtime.iter()).flat_map(MissionRuntime::targetable_bunkers))
            .collect();
        // Newcomers stay at the end.
        targets.sort_by_key(|v| {
            (self.target_order.iter().position(|&id| id == v.id)).unwrap_or(usize::MAX)
        });
        let team = self.player_team();
        // Solo FFA uses team zero for all drivers, including opponents.
        let free_for_all = self.match_team_count <= 1
            && (self.local_peer_id.is_some() || self.mission_runtime.is_none() && team == 0);
        // Without teams the original puts every player on team 1, where all are enemies (0x100b6f50).
        let friendly = |v: &VehicleState| !free_for_all && (v.team == 0 || v.team == team);
        let matches = |v: &VehicleState| friendly_only.is_none_or(|side| friendly(v) == side);
        let current = self.target_lock.targeted_vehicle_id;
        let same_side = targets.iter().any(|v| Some(v.id) == current && matches(v));
        let position = self.player_position();
        let mut past_current = false;
        let mut first = None;
        let mut nearest = None;
        let mut best = 1e10;
        // 0x100b6bc0 scans the PEDO list once. On the same side prefer
        // the next recent entry, then nearest non-recent, then wrap.
        for v in targets {
            if Some(v.id) == current {
                past_current = true;
                continue;
            }
            if !self.player_target_valid(v) || !matches(v) {
                continue;
            }
            if same_side && v.target_age <= 3. {
                first.get_or_insert(v.id);
                if past_current {
                    return Some((v.id, false));
                }
                continue;
            }
            let distance = position.distance_squared(v.position);
            if distance < best {
                nearest = Some(v.id);
                best = distance;
            }
        }
        nearest.map(|id| (id, true)).or(first.map(|id| (id, false)))
    }

    /// 0x100b5e36: the nearest one found goes to the end, or to the front if there was no target.
    fn move_in_target_order(&mut self, id: u32) {
        let guns = (self.mission_runtime.iter()).flat_map(MissionRuntime::targetable_bunkers);
        let all: Vec<u32> = self.vehicles.iter().chain(guns).map(|v| v.id).collect();
        self.target_order.retain(|k| *k != id && all.contains(k));
        for k in all {
            if k != id && !self.target_order.contains(&k) {
                self.target_order.push(k);
            }
        }
        if self.target_lock.targeted_vehicle_id.is_some() {
            self.target_order.push(id);
        } else {
            self.target_order.insert(0, id);
        }
    }

    fn cycle_target(&mut self, friendly_only: Option<bool>) -> bool {
        if let Some((id, nearest)) = self.next_target(friendly_only) {
            if nearest {
                self.move_in_target_order(id);
            }
            if let Some(v) = self.vehicles.iter_mut().find(|v| v.id == id) {
                v.target_age = 0.;
            }
            for gun in (self.mission_runtime.iter_mut()).flat_map(MissionRuntime::bunkers_mut) {
                if gun.id == id {
                    gun.target_age = 0.;
                }
            }
            self.target_lock = TargetLockState {
                targeted_vehicle_id: Some(id),
                ..Default::default()
            };
            return true;
        }
        if friendly_only == Some(true) {
            self.push_helper("No other friendly vehicles to target.".to_string());
        }
        false
    }

    fn update_target_lock(&mut self, dt: f32) {
        let Some(pidx) = self.player_vehicle_index() else {
            let id = (self.target_lock.targeted_vehicle_id)
                .filter(|&id| (self.target_body(id)).is_some_and(|v| self.player_target_valid(v)));
            self.target_lock = TargetLockState {
                targeted_vehicle_id: id,
                ..Default::default()
            };
            self.lock_seeker = None;
            return;
        };
        let pv = &self.vehicles[pidx];
        // 0x100b6883..0x100b68c3 releases the target only on failed
        // actor validation. A failed seeker test just zeroes progress.
        let Some(tgt) = (self.target_lock.targeted_vehicle_id)
            .and_then(|tid| self.aimed_at(tid))
            .filter(|v| WeaponSlot::valid_target(pv, v))
        else {
            self.target_lock = TargetLockState::default();
            self.lock_seeker = None;
            return;
        };

        // Exact DLL 0x100b6440..0x100b6940:
        // 2.0s lock ramp (+0.5/s), instant reset outside cone, 300m horizontal range, per-type IR/Radar cones,
        // and shields do NOT block lock progress (instead setting shielded=true to show targshld.tga at p=1).
        let selected = self.vehicle_weapons[pidx].get(self.selected_weapon);
        let seeker = selected.and_then(WeaponSlot::seeker).map(|s| s.0);
        if self.lock_seeker != seeker {
            self.target_lock.lock_progress = 0.0;
        }
        self.lock_seeker = seeker;
        let shield_blocked = selected.is_some_and(|w| w.shielded(&tgt));

        if selected.is_some_and(|w| w.can_lock(pv, &tgt)) {
            self.target_lock.lock_progress = (self.target_lock.lock_progress + dt * 0.5).min(1.0);
            self.target_lock.locked = self.target_lock.lock_progress >= 1.0;
            self.target_lock.shielded = self.target_lock.locked && shield_blocked;
        } else {
            self.target_lock.lock_progress = 0.0;
            self.target_lock.locked = false;
            self.target_lock.shielded = false;
        }
    }

    /// Retail particle drift in metres per second. Applied to flare
    /// positions in the sim. Smoke and other visual particles are host-side.
    pub fn particle_wind(&self) -> Vec3 {
        self.wind
    }

    /// Local police controls and output. All flags are off on foot or
    /// in an unequipped car, even if a script requested a siren there.
    pub fn player_siren(&self) -> SirenState {
        match self.player_vehicle_index().map(|i| &self.vehicles[i]) {
            Some(v) if v.spec.has_siren => SirenState {
                switch: v.siren_switch(),
                requested: v.siren_on,
                active: v.siren_active(),
            },
            _ => SirenState::default(),
        }
    }

    /// Compatibility view including Open82 controls and standings.
    pub fn hud_snapshot(&self) -> HudSnapshot {
        self.hud_snapshot_with_helpers(true)
    }

    /// Classic HUDs can omit Open82 hints without matching English prefixes
    /// or mutating the mode state used by announcers and the scoreboard.
    pub fn hud_snapshot_with_helpers(&self, show_helpers: bool) -> HudSnapshot {
        let feed = if show_helpers {
            &self.feed
        } else {
            &self.classic_feed
        };
        // Race has no other display of the lap and checkpoint.
        let mode_banner = if show_helpers
            || self.mode_runtime.match_over
            || self.mode_runtime.mode == GameMode::Race
        {
            self.mode_runtime.status_banner.clone()
        } else {
            String::new()
        };
        let p_pos = self.player_position();
        let p_yaw = self.player_yaw();
        let cos_y = p_yaw.cos();
        let sin_y = p_yaw.sin();
        // The port's own marks (the next checkpoint, the mission's goal) wait at the rim.
        let at_rim = |to: Vec3| {
            let rel = Vec2::new(to.x - p_pos.x, to.z - p_pos.z);
            let on = scope_point(rel).unwrap_or_else(|| rel.normalize_or_zero());
            [on.x * cos_y - on.y * sin_y, on.x * sin_y + on.y * cos_y]
        };

        let p_vid = match self.player_control {
            ControlMode::InVehicle(id) => Some(id),
            ControlMode::OnFoot => None,
        };

        let p_team = p_vid
            .and_then(|vid| self.vehicles.iter().find(|v| v.id == vid))
            .map(|v| v.team)
            .or_else(|| self.mission_runtime.as_ref().and_then(|rt| rt.user_team))
            .unwrap_or(1);
        let team_play = self.mission_runtime.is_none()
            && (self.mode_runtime.mode == GameMode::CaptureTheTrout
                || self.mode_runtime.team_count >= 2);
        let mut radar_blips: Vec<RadarBlip> = self
            .vehicles
            .iter()
            .filter(|v| {
                Some(v.id) != p_vid
                    && v.is_active()
                    && v.threats.radar_cloak_timer <= 0.0
                    && (v.engine_powered() || !v.occupied)
            })
            .filter_map(|v| {
                let [rel_x, rel_z] = at_rim(v.position);
                let near = WeaponSlot::in_tracking_range(p_pos, v.position);
                let map_uv = self.world.world_to_radar_uv(v.position);
                if map_uv.is_none() && !near {
                    return None;
                }
                let trout = (self.mode_runtime.trouts.iter())
                    .find(|t| t.carrier_vehicle_id == Some(v.id) && v.occupied)
                    .map(|t| trout_kind(t.team));
                let carrying_potato = self
                    .mode_runtime
                    .potato
                    .as_ref()
                    .is_some_and(|p| p.carrier_vehicle_id == Some(v.id) && v.occupied);
                Some(RadarBlip {
                    vehicle_id: v.id,
                    rel_x,
                    rel_z,
                    // 0x100b61a0 follows drivers: an empty car is on the map only.
                    on_scope: near && v.occupied,
                    map_uv,
                    kind: if !v.occupied {
                        RadarBlipKind::EmptyCar
                    } else if team_play && v.team > 0 {
                        // 0x10080e11: in a team game a dot has its own team's colour.
                        trout_kind(v.team)
                    } else if p_team != 0 && v.team == p_team {
                        RadarBlipKind::Ally
                    } else {
                        RadarBlipKind::Enemy
                    },
                    cargo: trout.or(carrying_potato.then_some(RadarBlipKind::HotPotato)),
                    flagged: trout.is_some(),
                    team: v.team,
                    occupied: v.occupied,
                    targeted: self.target_lock.targeted_vehicle_id == Some(v.id),
                })
            })
            .collect();

        // 0x100b6310 also follows the trout bases, and in an online Hot Potato whoever is on foot.
        for trout in &self.mode_runtime.trouts {
            let [rel_x, rel_z] = at_rim(trout.home_pos);
            radar_blips.push(RadarBlip {
                vehicle_id: 9000 + trout.team as u32,
                rel_x,
                rel_z,
                on_scope: WeaponSlot::in_tracking_range(p_pos, trout.home_pos),
                map_uv: (trout.at_home)
                    .then(|| self.world.world_to_radar_uv(trout.home_pos))
                    .flatten(),
                kind: trout_kind(trout.team),
                cargo: None,
                flagged: trout.at_home,
                team: trout.team,
                occupied: true,
                targeted: false,
            });
        }
        for walker in self.scope_walkers() {
            let [rel_x, rel_z] = at_rim(walker.position);
            radar_blips.push(RadarBlip {
                vehicle_id: walker.peer_id,
                rel_x,
                rel_z,
                on_scope: WeaponSlot::in_tracking_range(p_pos, walker.position),
                map_uv: None,
                kind: RadarBlipKind::Enemy,
                cargo: None,
                flagged: false,
                team: walker.team,
                occupied: true,
                targeted: self.target_lock.targeted_vehicle_id == Some(walker.peer_id),
            });
        }

        if let Some(race) = &self.mode_runtime.race
            && !race.checkpoints.is_empty()
        {
            let next_cp_idx = p_vid
                .and_then(|vid| {
                    self.mode_runtime
                        .scores
                        .iter()
                        .find(|r| r.vehicle_id == vid)
                        .map(|r| r.next_checkpoint)
                })
                .unwrap_or(0)
                % race.checkpoints.len();
            let cp = race.checkpoints[next_cp_idx];
            let [rel_x, rel_z] = at_rim(cp);
            radar_blips.push(RadarBlip {
                vehicle_id: 9500,
                rel_x,
                rel_z,
                on_scope: true,
                map_uv: self.world.world_to_radar_uv(cp),
                kind: RadarBlipKind::RaceCheckpoint,
                cargo: None,
                flagged: false,
                team: 0,
                occupied: true,
                targeted: false,
            });
        }

        if let Some(beacon) = self
            .mission_runtime
            .as_ref()
            .and_then(MissionRuntime::active_beacon)
        {
            let [rel_x, rel_z] = at_rim(beacon);
            radar_blips.push(RadarBlip {
                vehicle_id: 9600,
                rel_x,
                rel_z,
                on_scope: true,
                map_uv: self.world.world_to_radar_uv(beacon),
                kind: RadarBlipKind::MissionBeacon,
                cargo: None,
                flagged: false,
                team: 0,
                occupied: true,
                targeted: false,
            });
        }

        let carrying_trout = p_vid.is_some()
            && self
                .mode_runtime
                .trouts
                .iter()
                .any(|t| t.carrier_vehicle_id == p_vid);
        let has_hot_potato = p_vid.is_some()
            && self
                .mode_runtime
                .potato
                .as_ref()
                .is_some_and(|p| p.carrier_vehicle_id == p_vid);
        let potato_timer = self
            .mode_runtime
            .potato
            .as_ref()
            .filter(|_| has_hot_potato && !self.mode_runtime.match_over)
            .map(|p| (p.timer, p.max_timer));

        let (target_name, target_distance) = self
            .target_lock
            .targeted_vehicle_id
            .and_then(|tid| self.target_body(tid))
            .map(|t| {
                (
                    Some(t.driver_name.clone()),
                    Some(t.position.distance(p_pos)),
                )
            })
            .unwrap_or((None, None));

        let nearby_car_prompt = if show_helpers && self.player_control == ControlMode::OnFoot {
            self.push_target()
                .map(|(i, _)| format!("[X] Push {}", self.vehicles[i].spec.name))
                .or_else(|| {
                    self.entry_target()
                        .map(|i| format!("[X] Enter {}", self.vehicles[i].spec.name))
                })
        } else {
            None
        };

        let player_radar_uv = self.world.world_to_radar_uv(p_pos);
        let helpers = self
            .helper_feed_entries
            .iter()
            .filter(|_| show_helpers)
            .map(|(text, posted)| (text, HudFeedKind::Status, *posted));
        let mut feed_entries: Vec<HudFeedEntry> = helpers
            .chain(
                self.classic_feed_entries
                    .iter()
                    .map(|(text, kind, posted)| (text, *kind, *posted)),
            )
            .filter_map(|(text, kind, posted)| {
                let age_sec = (self.sim_time - posted).max(0.0);
                (age_sec < 5.0).then(|| HudFeedEntry {
                    text: text.clone(),
                    kind,
                    age_sec,
                })
            })
            .collect();
        // The screen shows the last one: the newest, and the game's own line on a tie.
        feed_entries.sort_by(|a, b| b.age_sec.total_cmp(&a.age_sec));
        let (target_max_armor, target_max_internal, target_radius_m, target_shielded) = self
            .target_lock
            .targeted_vehicle_id
            .and_then(|tid| self.target_body(tid))
            .filter(|v| !v.destroyed)
            .map(|tgt| {
                (
                    tgt.spec.max_armor,
                    tgt.spec.max_internal,
                    tgt.spec.half_width.max(tgt.spec.half_length).max(2.0),
                    self.target_lock.shielded || !tgt.spec.equipped_shield_ids.is_empty(),
                )
            })
            .unwrap_or((0.0, 0.0, 2.5, self.target_lock.shielded));
        let slot_state = |w: &weapons::WeaponSlot| -> HudWeaponState {
            HudWeaponState {
                charge_frac: w.icon_charge(),
                usable: w.icon_charge() > 0. || w.ammo > 0 || w.max_ammo == 0,
            }
        };

        if let Some(pidx) = self.player_vehicle_index() {
            let v = &self.vehicles[pidx];
            let engine_state_age_sec = self
                .player_engine_last_state
                .filter(|&(st, _)| st == v.engine_powered())
                .map(|(_, t)| (self.sim_time - t).max(0.0))
                .unwrap_or(10.0);
            let weapon_states: Vec<HudWeaponState> =
                self.vehicle_weapons[pidx].iter().map(slot_state).collect();
            let special_states: Vec<HudWeaponState> =
                self.vehicle_specials[pidx].iter().map(slot_state).collect();
            let alive = if v.destroyed { 0. } else { 1. };
            HudSnapshot {
                level_name: self.world.level_name.clone(),
                description: self.world.description.clone(),
                control_mode: self.player_control,
                vehicle_name: v.spec.name.clone(),
                speed_mph: v.shown_mph(),
                rpm: v.rpm,
                gear: v.gear,
                engine_running: v.engine_powered(),
                engine_state_age_sec,
                scope_clock: v.scope_clock,
                ignition_delay: v.ignition_delay(),
                skidding: v.skidding,
                // The potato wrecks a car without touching its armour.
                armor_frac: alive * (v.armor / v.spec.max_armor.max(1.0)).clamp(0.0, 1.0),
                internal_frac: alive * (v.internal / v.spec.max_internal.max(1.0)).clamp(0.0, 1.0),
                condition_frac: alive * v.condition_fraction(),
                max_armor: v.spec.max_armor,
                max_internal: v.spec.max_internal,
                destroyed: v.destroyed,
                respawn_pending: v.regen.is_some(),
                no_cockpit: v.spec.no_cockpit,
                internal_damage: v.internal_damage,
                damage_lamps: self.damage_lamps.lit,
                seeker_lamps: self.seeker_lamps.lit,
                threats: v.threats,
                weapons: self.vehicle_weapons[pidx].clone(),
                weapon_states,
                selected_weapon: self.selected_weapon,
                weapons_grouped: self.weapons_grouped,
                specials: self.vehicle_specials[pidx].clone(),
                special_states,
                selected_special: self.selected_special,
                equipped_shields: v
                    .spec
                    .equipped_shield_ids
                    .iter()
                    .map(|&sidx| {
                        let frac = v
                            .shield_flash_timers
                            .get(sidx as usize)
                            .copied()
                            .unwrap_or(0.0)
                            / 2.5;
                        (sidx, frac.clamp(0.0, 1.0))
                    })
                    .collect(),
                lock_state: self.target_lock.clone(),
                target_name,
                target_distance,
                target_max_armor,
                target_max_internal,
                target_radius_m,
                target_shielded,
                nearby_car_prompt,
                player_radar_uv,
                player_yaw: p_yaw,
                radar_blips,
                feed: feed.clone(),
                feed_entries,
                game_mode: self.mode_runtime.mode,
                mode_banner,
                mission_objective: self.active_mission_objective(),
                objective_rows: self
                    .mission_runtime
                    .as_ref()
                    .map_or_else(Vec::new, MissionRuntime::objective_rows),
                objective_rgb: self
                    .mission_runtime
                    .as_ref()
                    .map_or([255; 3], MissionRuntime::objective_rgb),
                carrying_trout,
                has_hot_potato,
                potato_timer,
                scores: self.mode_runtime.scores.clone(),
                score_limit: self.mode_runtime.score_limit(),
            }
        } else {
            HudSnapshot {
                level_name: self.world.level_name.clone(),
                description: self.world.description.clone(),
                control_mode: ControlMode::OnFoot,
                vehicle_name: "ON FOOT (.45 Handgun)".to_string(),
                speed_mph: Vec3::new(self.pedestrian.velocity.x, 0.0, self.pedestrian.velocity.z)
                    .length()
                    * 2.2369,
                rpm: 0.0,
                gear: 0,
                engine_running: false,
                engine_state_age_sec: 10.0,
                scope_clock: 0.,
                ignition_delay: 0.0,
                skidding: false,
                armor_frac: 0.0,
                internal_frac: (self.pedestrian.health / self.pedestrian.max_health)
                    .clamp(0.0, 1.0),
                condition_frac: (self.pedestrian.health / self.pedestrian.max_health)
                    .clamp(0.0, 1.0),
                max_armor: 0.0,
                max_internal: self.pedestrian.max_health,
                destroyed: self.pedestrian.health <= 0.0,
                respawn_pending: false,
                no_cockpit: false,
                internal_damage: InternalDamage::default(),
                damage_lamps: Default::default(),
                seeker_lamps: [false; 2],
                threats: ThreatFlags::default(),
                weapons: Vec::new(),
                weapon_states: Vec::new(),
                selected_weapon: 0,
                weapons_grouped: false,
                specials: Vec::new(),
                special_states: Vec::new(),
                selected_special: 0,
                equipped_shields: Vec::new(),
                lock_state: TargetLockState::default(),
                target_name,
                target_distance,
                target_max_armor,
                target_max_internal,
                target_radius_m,
                target_shielded,
                nearby_car_prompt,
                player_radar_uv,
                player_yaw: p_yaw,
                radar_blips,
                feed: feed.clone(),
                feed_entries,
                game_mode: self.mode_runtime.mode,
                mode_banner,
                mission_objective: self.active_mission_objective(),
                objective_rows: self
                    .mission_runtime
                    .as_ref()
                    .map_or_else(Vec::new, MissionRuntime::objective_rows),
                objective_rgb: self
                    .mission_runtime
                    .as_ref()
                    .map_or([255; 3], MissionRuntime::objective_rgb),
                carrying_trout: false,
                has_hot_potato: false,
                potato_timer,
                scores: self.mode_runtime.scores.clone(),
                score_limit: self.mode_runtime.score_limit(),
            }
        }
    }

    fn clear_shots(&mut self) {
        self.projectiles.clear();
        self.hazards.clear();
        self.decoys.clear();
    }

    fn destroy_mission_building(&mut self, prop_id: u32) {
        let Some(i) = self
            .world
            .breakables
            .iter()
            .position(|p| p.prop_id == prop_id)
        else {
            return;
        };
        self.world.break_prop(i, Vec3::ZERO, &mut self.events);
    }

    /// Scripts wait for bailed-out drivers to die, so they take the same damage as the player.
    fn hurt_mission_people(
        &mut self,
        first: usize,
        blasts: &[weapons::BlastSource],
        contact: bool,
    ) {
        let Some(rt) = &mut self.mission_runtime else {
            return;
        };
        let user_team = rt.user_team.unwrap_or(0);
        let felt = rt.hurt_people(
            &self.events,
            first,
            blasts,
            contact.then_some(&mut self.vehicles[..]),
            |at| weapons::fire_contact(&self.hazards, at).map(|h| h.owner_vehicle_id),
            |team| {
                self.damage_levels
                    .factor(self.ai_skill, false, user_team, team)
            },
        );
        for (target_id, attacker_id, damage, position) in felt {
            self.events.push(SimEvent::VehicleHit {
                target_id,
                attacker_id,
                damage,
                position,
                weapon_class: WeaponClass::Mortar,
                from_handgun: false,
                person: false,
            });
        }
    }

    fn recent_mission_attacks(&self) -> Vec<(String, String, bool)> {
        // An attack follows the current driver and the actual chassis.
        // USERcar remains the parked car after a vehicle change.
        let mut recent_attacks = Vec::new();
        if let Some(actor) = self
            .mission_runtime
            .as_ref()
            .and_then(MissionRuntime::user_attacker)
        {
            recent_attacks.push(("USER".to_owned(), actor.to_owned(), false));
        }
        let mut record_attack = |target_id, attacker_id, ram, event_index| {
            let vehicle = |id| {
                self.vehicles
                    .iter()
                    .find(|v| v.id == id)
                    .or_else(|| self.mission_runtime.as_ref()?.bunker_shooter(id))
            };
            let person = |id| self.mission_runtime.as_ref()?.person_name(id);
            if let Some(victim) = person(target_id) {
                let source = person(attacker_id)
                    .or_else(|| self.mission_runtime.as_ref()?.hit_actor(event_index))
                    .or_else(|| Some(vehicle(attacker_id)?.mission_attack_source()));
                if let Some(source) = source {
                    recent_attacks.push((victim.to_owned(), source.to_owned(), ram));
                }
                return;
            }
            if let (Some(target), Some(source)) = (vehicle(target_id), person(attacker_id)) {
                recent_attacks.push((target.mission_actor().to_owned(), source.to_owned(), ram));
                return;
            }
            let (Some(target), Some(attacker)) = (vehicle(target_id), vehicle(attacker_id)) else {
                return;
            };
            let source = self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.hit_actor(event_index))
                .unwrap_or_else(|| attacker.mission_attack_source());
            let victim = self
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.pre_respawn_actor(target_id, event_index))
                .unwrap_or_else(|| target.mission_actor());
            recent_attacks.push((victim.to_owned(), source.to_owned(), ram));
            if let Some(car) = target.mission_car.as_deref()
                && !car.eq_ignore_ascii_case(victim)
            {
                recent_attacks.push((car.to_owned(), source.to_owned(), ram));
            }
        };
        for (index, ev) in self.events.iter().enumerate() {
            match *ev {
                SimEvent::VehicleHit {
                    target_id,
                    attacker_id,
                    ..
                } => record_attack(target_id, attacker_id, false, index),
                SimEvent::VehicleCollision { a_id, b_id, .. } => {
                    record_attack(a_id, b_id, true, index);
                    record_attack(b_id, a_id, true, index);
                }
                _ => {}
            }
        }
        let driven = |id| self.vehicles.iter().any(|v| v.id == id && v.occupied);
        for &(a, b) in &self.soft_rams {
            for (target, source) in [(a, b), (b, a)] {
                if driven(source) {
                    record_attack(target, source, true, usize::MAX);
                }
            }
        }
        // 0x10095e6f: being thrown by a car counts, hurt or not.
        let thrown = self
            .mission_runtime
            .iter()
            .flat_map(|rt| rt.thrown_people());
        for (person, car) in thrown.collect::<Vec<_>>() {
            record_attack(person, car, true, usize::MAX);
        }

        recent_attacks
    }

    fn foot_death_event(&mut self, id: u32, owner: Option<u32>) -> Option<usize> {
        // USER and the parked chassis share one score row.
        if self
            .events
            .iter()
            .any(|e| matches!(e, SimEvent::VehicleDestroyed { target_id, .. } if *target_id == id))
        {
            return None;
        }
        let index = self.events.len();
        if let Some(rt) = &mut self.mission_runtime {
            rt.credit_user_death(index, owner);
        }
        self.events.push(SimEvent::VehicleDestroyed {
            target_id: id,
            attacker_id: owner,
            position: self.pedestrian.position,
            message: "You were wasted on foot!".to_string(),
            on_foot: true,
        });
        Some(index)
    }

    fn step_mission_runtime(&mut self, dt: f32, any_keypress: bool) -> Vec<weapons::BlastSource> {
        let mut blasts = Vec::new();
        let previous_control = self.player_control;
        let mut recent_attacks = self.recent_mission_attacks();
        self.soft_rams.clear();
        if let Some(rt) = &mut self.mission_runtime {
            rt.forget_throws();
        }
        if let Some(car) = self.pedestrian.rammed_by.take()
            && let Some(car) = self.vehicles.iter().find(|v| v.id == car)
        {
            let source = car.mission_attack_source().to_owned();
            recent_attacks.push(("USER".to_owned(), source, true));
        }

        // A CHIP hit can eject a scripted driver, too. Transfer the actor
        // before the VM tests isInVehicle or isDead against the old chassis.
        if let Some(rt) = &mut self.mission_runtime {
            for event in &self.events {
                if let SimEvent::DriverEjected { vehicle_id } = event
                    && let Some(car) = self.vehicles.iter_mut().find(|v| v.id == *vehicle_id)
                    && !car.is_player
                    && !car.destroyed
                {
                    rt.unseat_driver(car, &self.world, true);
                }
            }
        }
        let mut view = MissionWorldView {
            vehicles: &mut self.vehicles,
            world: &self.world,
            pedestrian: &mut self.pedestrian,
            control: &mut self.player_control,
            sim_time: self.sim_time,
            difficulty: self.ai_skill,
            any_keypress,
            potato: self.mode_runtime.potato.as_ref(),
            recent_attacks: &recent_attacks,
        };

        let Some(rt) = self.mission_runtime.as_mut() else {
            return blasts;
        };
        rt.freeze_actors = self.cheat_freeze_ai && self.local_peer_id.is_none();
        let actions = rt.step(&mut view, dt);
        let foot_shots = rt.take_foot_shots();
        for (owner, origin, dir) in foot_shots {
            let dir = self.handgun_aim(origin, dir, Vec3::Y, owner);
            let id = self.next_id;
            self.next_id += 1;
            self.projectiles
                .push(Projectile::handgun(id, owner, origin, dir));
            self.events.push(SimEvent::WeaponFired {
                vehicle_id: owner,
                class: WeaponClass::Slug,
                sound: "h45chxxx.wav".to_string(),
                position: origin,
                projectile_id: Some(id),
            });
        }
        let Some(rt) = self.mission_runtime.as_mut() else {
            return blasts;
        };
        // t17 teleports the incoming target in the handoff tick. The
        // interpreter saw its old pose before these actions were applied.
        let refresh_beacon = actions.iter().any(|action| {
            matches!(
                action,
                MissionAction::TeleportActor { .. }
                    | MissionAction::DestroyActor { .. }
                    | MissionAction::DestroyBuilding { .. }
            )
        });
        for v in &mut self.vehicles {
            rt.sync_invincibility(v);
            // 0x10023760 and 0x10024a66: hiding stops the engine, the next order starts it.
            if !v.is_player && v.occupied && !v.destroyed {
                match rt.vehicle_order(v) {
                    Some((mission::ActorOrder::Hide, _)) => {
                        v.hiding = true;
                        v.engine_running = false;
                    }
                    Some(_) => {
                        v.hiding = false;
                        v.retry_engine();
                    }
                    None => {}
                }
            }
        }
        if let Some(line) = self.verdict.take() {
            self.hold_feed(&line);
            self.verdict = Some(line);
        }
        self.sync_driver_teams();
        self.mode_runtime.sync_ambient_rows(&self.vehicles);
        if previous_control != self.player_control
            && matches!(self.player_control, ControlMode::InVehicle(_))
        {
            self.reset_boarding_controls();
        }
        for action in actions {
            match action {
                MissionAction::ObjectiveRevealed { index, text } => {
                    self.events.push(SimEvent::MissionObjective {
                        index,
                        text: text.clone(),
                        completed: false,
                    });
                    // 0x1014d2a0 shows the line for 5 s, even when it is withdrawn at once.
                    self.mission_line = Some((text.clone(), self.sim_time));
                    self.events.push(SimEvent::FeedMessage(text));
                }
                MissionAction::NoticeCleared => {
                    if let Some((line, _)) = self.mission_line.take() {
                        self.retract_feed(&line);
                    }
                }
                MissionAction::ObjectiveCompleted { index, text } => {
                    self.events.push(SimEvent::MissionObjective {
                        index,
                        text,
                        completed: true,
                    });
                }
                MissionAction::ObjectSound { sound, position } => {
                    // Use the existing positional sample channel, without blocking CB.
                    self.events.push(SimEvent::GateSound { sound, position });
                }
                MissionAction::SetLars { shooter, point } => {
                    let id = self.vehicles[shooter].id;
                    let rt = self.mission_runtime.as_mut().unwrap();
                    for (i, slot) in self.vehicle_weapons[shooter].iter().take(6).enumerate() {
                        if slot.class == WeaponClass::OrbitalUplink {
                            rt.lars_points.insert((id, i), point);
                        }
                    }
                }
                MissionAction::FireLars { shooter, target } => {
                    let car = &self.vehicles[shooter];
                    let rt = self.mission_runtime.as_mut().unwrap();
                    for (i, slot) in self.vehicle_weapons[shooter].iter_mut().take(6).enumerate() {
                        if slot.class != WeaponClass::OrbitalUplink {
                            continue;
                        }
                        // 0x101b1dd6..0x101b1e34 consumes the fixed point once.
                        let key = (car.id, i);
                        let point = rt
                            .lars_points
                            .get(&key)
                            .copied()
                            .or_else(|| target.map(|(p, v)| p + 2. * v));
                        if self.emitters.fire_aimed(
                            slot,
                            car,
                            None,
                            true,
                            &self.world,
                            &mut self.next_id,
                            &mut self.projectiles,
                            &mut self.hazards,
                            &mut self.events,
                            point,
                        ) {
                            rt.lars_points.remove(&key);
                        }
                    }
                }
                MissionAction::PlayVoiceOver { clip } => {
                    let clip = resolve_profanity_vo_clip(&clip, self.profanity_vo);
                    self.events.push(SimEvent::MissionVo { clip });
                }
                MissionAction::StopVoice => {
                    self.events.push(SimEvent::MissionVoStop);
                }
                MissionAction::TriggerGate { name } => {
                    // The script issues any positional sound separately via objFrom.
                    self.world.trigger_gate(&name);
                }
                MissionAction::ClearShots => self.clear_shots(),
                MissionAction::DestroyActor { name } => {
                    // 0x1000c49b destroys whatever body the player is in.
                    self.script_death |= name.eq_ignore_ascii_case("user")
                        && self.player_control == ControlMode::OnFoot;
                    // 0x1000c4da calls the ordinary +0x88 destruction slot.
                    self.mission_runtime.as_mut().unwrap().destroy_artillery(
                        &name,
                        &mut self.world,
                        &mut self.events,
                    );
                    for i in 0..self.vehicles.len() {
                        let v = &mut self.vehicles[i];
                        if v.matches_actor(&name) && !v.destroyed {
                            v.destroy();
                            v.armor = 0.0;
                            v.internal = 0.0;
                            if !v.mission_hidden {
                                if v.spec.is_bunker() {
                                    self.events.push(SimEvent::VehicleDestroyed {
                                        target_id: v.id,
                                        attacker_id: None,
                                        position: v.position,
                                        message: format!("{name} destroyed!"),
                                        on_foot: false,
                                    });
                                    continue;
                                }
                                weapons::death_blast(
                                    v.position,
                                    None,
                                    &mut self.vehicles,
                                    &mut self.events,
                                    &mut blasts,
                                );
                            }
                        }
                    }
                    if let Some(b) = self
                        .world
                        .breakables
                        .iter()
                        .find(|b| b.name.eq_ignore_ascii_case(&name))
                    {
                        self.destroy_mission_building(b.prop_id);
                    }
                }
                MissionAction::DestroyBuilding { prop_id } => {
                    self.destroy_mission_building(prop_id)
                }
                // The cars moved when the script said so.
                MissionAction::TeleportActor { name, .. } => {
                    if name.eq_ignore_ascii_case("user") {
                        self.clear_shots();
                    }
                }
                MissionAction::SetActorHp { name, hp_frac } => {
                    for v in &mut self.vehicles {
                        if v.matches_actor(&name) {
                            v.internal = (v.spec.max_internal * hp_frac).max(1.0);
                            v.armor = v.spec.max_armor * hp_frac;
                        }
                    }
                }
                MissionAction::MissionAnnounced(text) => {
                    // 0x1014c570 starts no clock of its own, so unless an objective's line was
                    // still up the verdict stays to the end.
                    let line = self.mission_line.take();
                    if line.is_none_or(|(_, since)| self.sim_time - since >= 5.0) {
                        self.verdict = Some(text.clone());
                    }
                    self.events.push(SimEvent::FeedMessage(text))
                }
                MissionAction::MissionSuccess => {
                    self.events.push(SimEvent::MissionResult {
                        succeeded: true,
                        quip: None,
                    });
                }
                MissionAction::MissionFailed { quip } => {
                    self.events.push(SimEvent::MissionResult {
                        succeeded: false,
                        quip,
                    });
                }
            }
        }
        if let Some(runtime) = &mut self.mission_runtime {
            let view = MissionWorldView {
                vehicles: &mut self.vehicles,
                world: &self.world,
                pedestrian: &mut self.pedestrian,
                control: &mut self.player_control,
                sim_time: self.sim_time,
                difficulty: self.ai_skill,
                any_keypress,
                potato: self.mode_runtime.potato.as_ref(),
                recent_attacks: &recent_attacks,
            };
            if refresh_beacon {
                runtime.refresh_beacon(&view);
            }
            runtime.aim_scene_camera(&view, dt);
            let pedestrian =
                (self.player_control == ControlMode::OnFoot).then_some(&self.pedestrian);
            runtime.fire_artillery(
                &self.vehicles,
                pedestrian,
                self.sim_time,
                dt,
                |shooter, slot, aim| {
                    let first = self.projectiles.len();
                    self.emitters.fire(
                        slot,
                        shooter,
                        None,
                        false,
                        &self.world,
                        &mut self.next_id,
                        &mut self.projectiles,
                        &mut self.hazards,
                        &mut self.events,
                    );
                    for shot in &mut self.projectiles[first..] {
                        aim.apply(shot);
                    }
                },
            );
        }
        blasts
    }
}

fn load_mission_runtime(
    level_name: &str,
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    catalog: &WeaponCatalog,
    enabled: bool,
) -> Option<MissionRuntime> {
    if !enabled {
        return None;
    }
    let stem = level_name
        .trim()
        .strip_suffix(".msa")
        .or_else(|| level_name.trim().strip_suffix(".MSA"))
        .unwrap_or(level_name.trim())
        .to_ascii_lowercase();
    if !(stem.starts_with("a0") || stem.starts_with('t')) {
        return None;
    }
    let slc_name = msa
        .fsm_script
        .clone()
        .unwrap_or_else(|| format!("{stem}.slc"));
    let slc_bytes = vfs.read_bytes(&slc_name).ok()?;
    let script = i82_formats::slc::SlcScript::parse(&slc_bytes).ok()?;
    let obx_name = format!("{stem}.obx");
    let mut runtime = MissionRuntime::new(script, Default::default());
    if let Ok(bytes) = vfs.read_bytes(&obx_name) {
        runtime.load_objective_rows(&decode_i82_text(&bytes));
    }
    runtime.bind_arena(&stem, msa, vfs, catalog);
    Some(runtime)
}

fn mount_group(mount: &str) -> &str {
    mount.split_once('#').map_or(mount, |(group, _)| group)
}

// The mounts of the cut vehicles are not in order, so there the first has to be named as well.
fn number_first_mounts(spec: &VehiclePhysicsSpec, slots: &mut [WeaponSlot]) {
    for slot in slots.iter_mut().filter(|_| spec.is_hidden()) {
        if ["front", "top", "top_turret"].contains(&slot.mount.to_ascii_lowercase().as_str()) {
            slot.mount.push_str("#1");
        }
    }
}

#[cfg(test)]
use weapons::fire_weapon_slot;

/// Enforce all 8 retail `.msa` `World_Data` weapon/defense restriction flags (`No_*`,
/// DLL `0x1026e224..0x1026e298`) when spawning or equipping a vehicle onto a map.
pub fn apply_map_restrictions(
    r: &i82_formats::ascii::MapWeaponRestrictions,
    spec: &mut VehiclePhysicsSpec,
    weapons: &mut Vec<WeaponSlot>,
    specials: &mut Vec<WeaponSlot>,
    contact_bonus: &mut f32,
) {
    if r.no_shields {
        spec.shields = vehicle::ShieldFlags::default();
    }
    if r.no_armor {
        spec.max_armor = spec.max_armor.min(10_000.0);
    }
    if r.no_specials {
        specials.clear();
    }
    if r.no_bumpers {
        spec.has_front_bumper = false;
        spec.has_carbide_cutters = false;
        *contact_bonus = 0.0;
    }
    weapons.retain(|w| {
        if r.no_droppers
            && matches!(
                w.class,
                WeaponClass::DropperOil
                    | WeaponClass::DropperFire
                    | WeaponClass::DropperMine
                    | WeaponClass::DropperPopUpMine
                    | WeaponClass::DropperPaint
                    | WeaponClass::DropperSmoke
            )
        {
            return false;
        }
        if r.no_mortars && w.class == WeaponClass::Mortar {
            return false;
        }
        if r.no_bumpers
            && (matches!(
                w.class,
                WeaponClass::ContactBumper | WeaponClass::ContactCutters
            ) || w.mount.to_ascii_lowercase().contains("bump"))
        {
            return false;
        }
        if r.no_energy_weapons
            && matches!(
                w.class,
                WeaponClass::Laser
                    | WeaponClass::OrbitalUplink
                    | WeaponClass::KarpoonMagma
                    | WeaponClass::KarpoonHavik
            )
        {
            return false;
        }
        if r.no_liquid_throwers
            && matches!(
                w.class,
                WeaponClass::Flame | WeaponClass::KarpoonChip | WeaponClass::AcidThrower
            )
        {
            return false;
        }
        true
    });
}

fn load_vehicle_spec_and_loadout(
    vdf_file: &str,
    vfs: &dyn VfsProvider,
    catalog: &WeaponCatalog,
    ensure_starter_kit: bool,
) -> (VehiclePhysicsSpec, Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
    load_session_vehicle(vdf_file, vfs, catalog, ensure_starter_kit, false)
}

// Shell 0x1000b52f..1000b573 disables additional non-armor shields.
// The cut acid shield is outside the shell's seven-item table.
fn limit_arena_shields(vdf: &mut i82_formats::ascii::VehicleDef) {
    let mut fitted = false;
    vdf.shields.retain(|item| {
        let name = item.name.to_ascii_lowercase();
        name.contains("armor") || name.contains("acid") || !std::mem::replace(&mut fitted, true)
    });
}

fn load_session_vehicle(
    vdf_file: &str,
    vfs: &dyn VfsProvider,
    catalog: &WeaponCatalog,
    ensure_starter_kit: bool,
    arena: bool,
) -> (VehiclePhysicsSpec, Vec<WeaponSlot>, Vec<WeaponSlot>, f32) {
    if let Ok(vdf_bytes) = vfs.read_bytes(vdf_file)
        && let Ok(mut vdf) = parse_vdf(&decode_i82_text(&vdf_bytes))
    {
        if arena {
            limit_arena_shields(&mut vdf);
        }
        let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.clone()
        } else {
            format!("{}.cdf", vdf.chassis)
        };
        if let Ok(cdf_bytes) = vfs.read_bytes(&cdf_file)
            && let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes))
        {
            let sbx_model = cdf.entity.geometry_files.first().and_then(|geom| {
                let low = geom.trim().to_ascii_lowercase();
                let sbx_name = if let Some(stem) = low.strip_suffix(".six") {
                    format!("{stem}.sbx")
                } else if low.ends_with(".sbx") {
                    low.clone()
                } else {
                    format!("{low}.sbx")
                };
                vfs.read_bytes(&sbx_name)
                    .or_else(|_| vfs.read_bytes(&low))
                    .ok()
                    .and_then(|b| i82_formats::sbx::SbxModel::parse(&b).ok())
            });
            let spec = VehiclePhysicsSpec::from_vdf_cdf_sbx(
                vdf_file,
                &vdf,
                &cdf_file,
                &cdf,
                sbx_model.as_ref(),
            );
            let (mut wpns, specs, contact_bonus) =
                catalog.build_session_loadout(&vdf, ensure_starter_kit, arena);
            number_first_mounts(&spec, &mut wpns);
            return (spec, wpns, specs, contact_bonus);
        }
    }
    let spec = VehiclePhysicsSpec::fallback_muscle();
    let dummy_vdf = i82_formats::ascii::VehicleDef {
        object_kind: i82_formats::ascii::VehicleObjectKind::Vehicle,
        variant_name: "stock".to_string(),
        cost: None,
        chassis: "colightn.cdf".to_string(),
        weight: Some(3500.0),
        top_speed: None,
        zero_to_sixty: None,
        turn: None,
        lateral: None,
        stop: None,
        armor: Some(12500),
        engine: 2,
        transmission: 2,
        suspension: 2,
        brakes: 2,
        index: None,
        stock_index: None,
        paint: None,
        weapons: Vec::new(),
        specials: Vec::new(),
        shields: Vec::new(),
        extra_fields: Vec::new(),
    };
    let (wpns, specs, contact_bonus) =
        catalog.build_session_loadout(&dummy_vdf, ensure_starter_kit, arena);
    (spec, wpns, specs, contact_bonus)
}

#[cfg(test)]
mod race_course_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle::{resolve_vehicle_pair, resolve_vehicle_pair_with_iter};
    use crate::weapons::step_projectiles_and_hazards;
    use i82_formats::ascii::parse_msa;
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    pub(super) fn load_test_session_mode(
        level: &str,
        mode: GameMode,
        bots: bool,
    ) -> Option<SimSession> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return None;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa_name = format!("{level}.msa");
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes(&msa_name).unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        Some(SimSession::from_arena_with_mode(
            &msa_name, &msa, mrm, &vfs, None, mode, bots,
        ))
    }

    #[test]
    fn a_shot_on_foot_leaves_the_gun() {
        let ped = PedestrianState {
            position: Vec3::new(5., 2., 7.),
            ..Default::default()
        };
        // Ahead of the body and on its right side, wherever it aims.
        for dir in [Vec3::Z, Vec3::X, Vec3::NEG_Z] {
            let tip = ped.muzzle(dir) - ped.position;
            assert!((tip.dot(dir) - 0.7).abs() < 1e-4);
            assert!((tip.dot(dir.cross(Vec3::Y)) - 0.12).abs() < 1e-4);
            assert!((tip.y - 1.6).abs() < 1e-4);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave104_t17_driver_cash() {
        let Some(mut sim) = load_test_session_mode("t17", GameMode::Scored, true) else {
            return;
        };
        let id = sim
            .vehicles
            .iter()
            .find(|v| v.mission_driver.as_deref() == Some("ALEXUFO"))
            .unwrap()
            .id;
        for _ in 0..2 {
            sim.record_kill(id, Some(1));
            assert_eq!(sim.mode_runtime.scores[0].cash, 1000);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave80_golf_party_scores() {
        let Some(mut sim) = load_test_session_mode("m02", GameMode::KillFest, true) else {
            return;
        };
        let vfs = LocalDirProvider::open(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82"),
        )
        .unwrap();
        let mut roster =
            i82_formats::ais::parse_ais_cfg(&vfs.read_bytes("ais00.cfg").unwrap()).unwrap();
        roster.sort_by_key(|r| r.active == 0);
        let check = |sim: &SimSession, n| {
            let expected = std::iter::once("You")
                .chain(roster.iter().take(n).map(|r| r.name.as_str()))
                .collect::<Vec<_>>();
            for rows in [&sim.mode_runtime.scores, &sim.hud_snapshot().scores] {
                assert_eq!(
                    rows.iter()
                        .map(|r| r.player_name.as_str())
                        .collect::<Vec<_>>(),
                    expected
                );
                assert!(rows.iter().all(|r| {
                    !sim.vehicles
                        .iter()
                        .find(|v| v.id == r.vehicle_id)
                        .unwrap()
                        .ambient
                }));
            }
        };
        assert_eq!(sim.vehicles.iter().filter(|v| !v.occupied).count(), 9);
        check(&sim, 6);
        sim.set_local_driver_name(" Night Writer ");
        for rows in [&sim.mode_runtime.scores, &sim.hud_snapshot().scores] {
            assert_eq!(rows[0].player_name, "Night Writer");
        }
        sim.set_local_driver_name("You");
        sim.set_solo_bot_count(3, &vfs);
        check(&sim, 3);
        sim.set_solo_bot_count(7, &vfs);
        sim.set_game_mode(GameMode::KillFest);
        check(&sim, 7);
        let cart = sim.vehicles.iter().position(|v| !v.occupied).unwrap();
        let id = sim.vehicles[cart].id;
        sim.vehicles[cart].seat_driver(false, None);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(sim.mode_runtime.scores.len(), 9);
        assert_eq!(sim.hud_snapshot().scores.last().unwrap().vehicle_id, id);
        sim.vehicles[cart].occupied = false;
        sim.step(FIXED_DT, &PlayerCommand::default());
        check(&sim, 7);
        let sync_cart = |sim: &mut SimSession, kills| {
            sim.apply_authoritative_mode_sync(
                [0; 5],
                &[],
                None,
                0.,
                false,
                None,
                &[(id, kills as i32, kills, 0, 0, 0, 0, 0, 0, 0, 0, 0)],
            );
        };
        sync_cart(&mut sim, 1);
        assert_eq!(sim.hud_snapshot().scores.last().unwrap().kills, 1);
        sync_cart(&mut sim, 0);
        check(&sim, 7);
        // A delayed shot from a vacated cart still earns credit.
        sim.record_kill(sim.vehicles[0].id, Some(id));
        sim.step(FIXED_DT, &PlayerCommand::default());
        let row = sim.mode_runtime.scores.last().unwrap();
        assert_eq!((row.vehicle_id, row.score, row.kills), (id, 1, 1));
        assert_eq!(sim.hud_snapshot().scores.len(), 9);

        // Remotes keep a participant slot while walking, even on mode reset.
        sim.upsert_remote_peer_state(
            200,
            "Guest".into(),
            0,
            "litstock.vdf".into(),
            None,
            Vec3::ZERO,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            true,
            Vec3::ZERO,
            0.,
            Vec3::ZERO,
            true,
        );
        sim.set_game_mode(GameMode::KillFest);
        assert_eq!(sim.hud_snapshot().scores.len(), 9);
        assert_eq!(sim.mode_runtime.scores.last().unwrap().player_name, "Guest");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave79_arena_rosters() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let fallback = i82_vfs::MemoryOverlayProvider::new();
        fallback.insert("ais.cfg", vfs.read_bytes("ais.cfg").unwrap());
        for (level, file, last) in [
            ("m02", "ais00.cfg", "Golfer3"),
            ("m12", "ais04.cfg", "Ping Envy"),
        ] {
            let mut sim = load_test_session_mode(level, GameMode::KillFest, true).unwrap();
            let mut roster =
                i82_formats::ais::parse_ais_cfg(&vfs.read_bytes(file).unwrap()).unwrap();
            roster.sort_by_key(|r| r.active == 0);
            let expected: Vec<_> = roster.iter().map(|e| e.name.as_str()).collect();
            let names = |sim: &SimSession| {
                sim.vehicles
                    .iter()
                    .filter(|v| v.occupied && !v.is_player)
                    .map(|v| v.driver_name.clone())
                    .collect::<Vec<_>>()
            };
            assert_eq!(names(&sim), expected[..6]);
            sim.set_solo_bot_count(7, &vfs);
            assert_eq!(names(&sim), expected);
            sim.set_local_peer_id(Some(1));
            sim.set_mp_ai_config(7, 1, true, &vfs);
            assert_eq!(names(&sim), expected);
            assert_eq!(expected[5], last);
            if level == "m02.msa" {
                assert_eq!(expected[3..6], ["Golfer1", "Golfer2", "Golfer3"]);
            }
            assert_eq!(
                roster::load(level, &fallback),
                roster::load("m10", &fallback)
            );
        }
    }

    fn load_test_session(level: &str) -> Option<SimSession> {
        load_test_session_mode(level, GameMode::KillFest, false)
    }

    pub(super) fn flat_terrain() -> MrmTerrain {
        MrmTerrain {
            version: 1,
            bounds: i82_formats::mrm::MrmBounds {
                x0: 0,
                x1: 4096,
                z0: 0,
                z1: 4096,
            },
            textures: vec![],
            tiles: vec![],
            normal_count: 0,
            normal_table: vec![],
            splines: vec![],
            spline_flags: vec![],
        }
    }

    #[test]
    fn wave54_host_bots_drive_with_peers_and_transfer_once() {
        // No installed game data needed. Empty terrain samples use the flat ground fallback.
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let terrain = flat_terrain();
        let session = || {
            SimSession::from_arena_with_mode(
                "room.msa",
                &MsaLevel::default(),
                terrain.clone(),
                &vfs,
                None,
                GameMode::KillFest,
                false,
            )
        };
        let mut host = session();
        host.set_solo_bot_count(2, &vfs);
        assert_eq!(host.vehicles.len(), 3);
        host.set_local_peer_id(Some(101));
        assert_eq!(host.vehicles.len(), 1);
        assert!(host.mp_bot_poses().is_empty());
        host.upsert_remote_vehicle(
            102,
            "Guest".into(),
            0,
            "litstock.vdf".into(),
            host.player_position() - Vec3::X * 100.0,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        host.set_mp_ai_config(1, 2, true, &vfs);
        assert_eq!(host.ai_skill, AiSkill::Hard);
        assert!(host.is_host_bot(FIRST_BOT_ID));
        assert!(!host.is_host_bot(102));
        host.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(host.vehicles[1].steer_axis, 0.0);
        assert_ne!(
            host.vehicles[2].steer_axis, 0.0,
            "host AI must drive with a guest present"
        );
        let mut guest = session();
        guest.set_local_peer_id(Some(102));
        guest.set_mp_ai_config(1, 2, false, &vfs);
        assert_eq!(guest.vehicles.len(), 1, "no speculative guest AI");
        let poses = host.mp_bot_poses();
        let pose = &poses[0];
        guest.upsert_remote_vehicle(
            pose.peer_id,
            pose.name.into(),
            pose.team,
            pose.vehicle.into(),
            Vec3::from_array(pose.pos),
            Quat::from_array(pose.rot),
            Vec3::from_array(pose.vel),
            pose.destroyed,
        );
        assert!(guest.mp_bot_poses().is_empty());
        assert_eq!(guest.remote_vehicle_ids, [FIRST_BOT_ID]);
        guest.set_mp_ai_config(1, 2, true, &vfs);
        guest.set_mp_ai_config(1, 0, true, &vfs);
        assert_eq!(guest.ai_skill, AiSkill::Easy);
        assert_eq!(guest.vehicles.len(), 2);
        assert_eq!(guest.mp_bot_poses()[0].pos, pose.pos);
        assert!(guest.remote_vehicle_ids.is_empty());
        guest.set_mp_ai_config(7, 1, true, &vfs);
        assert_eq!(guest.vehicles.len(), 8);
        guest.set_team_count(2);
        guest.set_local_team(1);
        assert_eq!(guest.vehicles.iter().filter(|v| v.team == 2).count(), 4);
        // Exercise continuous 80 Hz physics with all seven drivers active after migration.
        for mode in [GameMode::Race, GameMode::HotPotato] {
            guest.set_game_mode(mode);
            for _ in 0..80 {
                guest.step(FIXED_DT, &PlayerCommand::default());
                assert!(guest.vehicles.iter().all(|v| v.position.is_finite()
                    && v.rotation.is_finite()
                    && v.velocity.is_finite()));
            }
        }
        guest
            .mode_runtime
            .potato
            .as_mut()
            .unwrap()
            .carrier_vehicle_id = Some(FIRST_BOT_ID);
        guest.set_mp_ai_config(0, 1, true, &vfs);
        assert_eq!(guest.vehicles.len(), 1);
        assert_eq!(guest.vehicle_weapons.len(), 1);
        assert_eq!(guest.vehicle_specials.len(), 1);
        assert_eq!(guest.mode_runtime.scores.len(), 1);
        assert_eq!(
            guest
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            None, // 0x10044ffd requires two eligible holders.
        );
        host.apply_remote_bot_damage(FIRST_BOT_ID, 102, 100_000.0, None, false);
        host.apply_remote_bot_damage(FIRST_BOT_ID, 102, 100_000.0, None, false);
        assert!(host.vehicles[2].destroyed);
        assert_eq!(
            host.mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == 102)
                .unwrap()
                .kills,
            1
        );
        host.set_local_peer_id(None);
        // The bot and the guest leave with the room.
        assert_eq!(host.vehicles.len(), 1);
        assert!(!host.mp_is_host);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn vehicle_accelerates_steers_handbrakes_and_stays_grounded_on_m10() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let start_pos = sim.player_position();
        assert!(sim.vehicles.len() >= 2, "should spawn player + target cars");

        let mut cmd = PlayerCommand::default();
        cmd.vehicle.throttle = 1.0;
        for _ in 0..180 {
            sim.step(FIXED_DT, &cmd);
        }
        let p = &sim.vehicles[0];
        assert!(
            p.speed_mph() > 35.0,
            "expected >35 MPH, got {}",
            p.speed_mph()
        );
        assert!(p.position.distance(start_pos) > 30.0);
        assert!(p.gear >= 2 && p.rpm > 1500.0);

        cmd.vehicle.steer = 1.0;
        cmd.vehicle.handbrake = true;
        let yaw_before = p.yaw;
        for _ in 0..45 {
            sim.step(FIXED_DT, &cmd);
        }
        let p2 = &sim.vehicles[0];
        assert!(
            (p2.yaw - yaw_before).abs() > 0.3,
            "expected turn during drift"
        );
        assert!(
            p2.roll < 0.0,
            "turning right should lean body outward (left side down, roll < 0), got {}",
            p2.roll
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn weapons_fire_damage_and_destroy_target_vehicle() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let fwd = sim.vehicles[0].forward();
        let ppos = sim.vehicles[0].position;
        sim.vehicles[1].position = ppos + fwd * 18.0;
        sim.vehicles[1].armor = 600.0;
        sim.vehicles[1].internal = 400.0;

        let mut cmd = PlayerCommand::default();
        cmd.vehicle.fire = true;
        let mut destroyed = false;
        for _ in 0..120 {
            let evs = sim.step(FIXED_DT, &cmd);
            if evs
                .iter()
                .any(|e| matches!(e, SimEvent::VehicleDestroyed { .. }))
            {
                destroyed = true;
                break;
            }
        }
        assert!(destroyed, "target car should be destroyed by LMG fire");
        assert!(sim.vehicles[1].destroyed);
        assert_eq!(sim.mode_runtime.scores[0].kills, 1);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn pedestrian_exit_walk_and_reenter_vehicle() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let mut cmd = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        assert_eq!(sim.player_control, ControlMode::OnFoot);

        let walk_start = sim.pedestrian.position;
        cmd.toggle_exit_enter = false;
        cmd.pedestrian.move_forward = 1.0;
        for _ in 0..90 {
            sim.step(FIXED_DT, &cmd);
        }
        assert!(sim.pedestrian.position.distance(walk_start) > 1.5);
        for _ in 0..9 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }

        let door_world = sim.vehicles[0].position
            + sim.vehicles[0].rotation * sim.vehicles[0].spec.ped_door_local;
        let to_car = sim.vehicles[0].position - door_world;
        sim.pedestrian.position = door_world;
        sim.pedestrian.yaw = to_car.x.atan2(to_car.z);
        cmd.pedestrian.move_forward = 0.0;
        cmd.toggle_exit_enter = true;
        sim.step(FIXED_DT, &cmd);
        assert!(matches!(sim.player_control, ControlMode::InVehicle(_)));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn capture_the_trout_pickup_and_score_cycle() {
        let Some(mut sim) = load_test_session_mode("m10", GameMode::CaptureTheTrout, false) else {
            return;
        };
        assert_eq!(sim.mode_runtime.trouts.len(), 2);
        let red_home = sim
            .mode_runtime
            .trouts
            .iter()
            .find(|t| t.team == 2)
            .unwrap()
            .home_pos;
        let blue_home = sim
            .world
            .trout_zones
            .iter()
            .find(|z| z.team == 1)
            .unwrap()
            .position;

        sim.vehicles[0].position = red_home;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.mode_runtime
                .trouts
                .iter()
                .any(|t| t.team == 2 && t.carrier_vehicle_id == Some(sim.vehicles[0].id)),
            "player should pick up Red team's trout"
        );
        // A guest tells the host, who believes a car that may have driven on since.
        let id = sim.vehicles[0].id;
        assert_eq!(sim.touched(), Some(TOUCHED_BASE | 2));
        sim.mp_is_host = true;
        for (away, score) in [(200., 0), (100., 1)] {
            sim.vehicles[0].position = blue_home + Vec3::new(away, 30., 0.);
            sim.remote_touch(id, TOUCHED_BASE | 1);
            sim.step(FIXED_DT, &PlayerCommand::default());
            assert_eq!(sim.mode_runtime.team_scores[1], score, "{away} m away");
        }
        assert_eq!(sim.mode_runtime.team_scores[1], 1);
        assert_eq!(sim.mode_runtime.scores[0].catches, 1);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn hot_potato_handoff_and_detonation() {
        let Some(mut sim) = load_test_session_mode("m10", GameMode::HotPotato, false) else {
            return;
        };
        let p0_id = sim.vehicles[0].id;
        let p1_id = sim.vehicles[1].id;
        assert_eq!(
            sim.mode_runtime.potato.as_ref().unwrap().carrier_vehicle_id,
            Some(p0_id)
        );

        sim.vehicles[1].position = sim.vehicles[0].position + Vec3::new(1.5, 0.0, 0.0);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            sim.mode_runtime.potato.as_ref().unwrap().carrier_vehicle_id,
            Some(p1_id),
            "collision should hand off hot potato to vehicle 1"
        );

        sim.mode_runtime.potato.as_mut().unwrap().timer = 0.01;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.vehicles[1].destroyed,
            "potato expiry should destroy holder"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn loads_all_42_weapons_into_catalog() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cat = WeaponCatalog::load_from_vfs(&vfs);
        assert!(cat.get("Light_Machine_Gun").is_some());
        assert!(cat.get("IR_Missile_Launcher").is_some());
        assert!(cat.get("CHIP_Launcher").is_some());
        assert!(cat.get("Oil_Dropper").is_some());
        assert!(cat.get("Mine_Dropper").is_some());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn m01_tarmac_is_not_blocked_and_hangars_use_mesh_collision() {
        let Some(sim) = load_test_session("m01") else {
            return;
        };
        assert!(
            sim.world
                .mesh_colliders
                .iter()
                .any(|m| m.name.contains("49hngr") && !m.wall_tris.is_empty()),
            "Area 49 hangars should use per-triangle mesh collision so interiors stay open"
        );
        for b in &sim.world.box_colliders {
            assert!(
                b.half_extents.y >= 0.2,
                "flat ground tarmac decals must not create solid box walls"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn remote_peer_vehicle_swap_and_respawn_clears_destroyed_hulk() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.upsert_remote_vehicle(
            101,
            "Friend".to_string(),
            2,
            "litstock.vdf".to_string(),
            Vec3::new(1700.0, 10.0, 2100.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            true,
        );
        let peer = sim.vehicles.iter().find(|v| v.id == 101).unwrap();
        assert!(peer.destroyed);
        assert_eq!(peer.spec.vdf_file, "litstock.vdf");

        sim.upsert_remote_vehicle(
            101,
            "Friend".to_string(),
            2,
            "camstock.vdf".to_string(),
            Vec3::new(1710.0, 10.0, 2100.0),
            Quat::IDENTITY,
            Vec3::new(12.0, 0.0, 0.0),
            false,
        );
        let peer2 = sim.vehicles.iter().find(|v| v.id == 101).unwrap();
        assert!(
            !peer2.destroyed,
            "respawned peer must clear destroyed state"
        );
        assert_eq!(
            peer2.spec.vdf_file, "camstock.vdf",
            "peer vehicle vdf must update to new red car"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn m03_mall_glass_windows_are_smashable_breakables() {
        let Some(mut sim) = load_test_session("m03") else {
            return;
        };
        let win = sim
            .world
            .breakables
            .iter()
            .find(|b| b.is_window)
            .expect("m03 Mall Brawl should register breakable glass windows")
            .clone();
        let smashed = sim
            .world
            .smash_breakables_near(win.center, 1.35, Vec3::new(0.0, 0.0, 22.0));
        assert!(
            smashed
                .iter()
                .any(|(id, _, _, is_win)| *id == win.prop_id && *is_win),
            "driving into mall storefront window must smash it"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn vehicle_specs_differ_by_chassis_sbx_and_drag() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let catalog = WeaponCatalog::load_from_vfs(&vfs);
        let (lit, _, _, _) = load_vehicle_spec_and_loadout("litstock.vdf", &vfs, &catalog, true);
        let (bus, _, _, _) = load_vehicle_spec_and_loadout("busstock.vdf", &vfs, &catalog, true);
        assert!(
            bus.mass_kg > lit.mass_kg * 1.4,
            "Moth Bus ({} kg) must be much heavier than Dover Lightning ({} kg)",
            bus.mass_kg,
            lit.mass_kg
        );
        assert!(
            bus.half_length > lit.half_length + 1.0,
            "Moth Bus half_length ({}) must be longer than Lightning ({}) from .sbx bounds",
            bus.half_length,
            lit.half_length
        );
        assert!(
            bus.coef_drag > lit.coef_drag * 10.0,
            "Moth Bus drag ({}) must be much higher than Lightning ({})",
            bus.coef_drag,
            lit.coef_drag
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn benchmark_five_iconic_vehicles_against_1999_physics_expectations() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let catalog = WeaponCatalog::load_from_vfs(&vfs);
        let msa_bytes = vfs.read_bytes("m10.msa").unwrap();
        let msa = i82_formats::ascii::parse_msa(&decode_i82_text(&msa_bytes)).unwrap();
        println!("=== m10.msa surfaces ===");
        for s in &msa.surfaces {
            println!(
                "  idx={} name={} friction={} roll_res={} dmg={}",
                s.index, s.name, s.friction, s.rolling_resistance, s.damage
            );
        }
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).unwrap();
        let terrain = i82_formats::mrm::MrmTerrain::parse(&mrm_bytes).unwrap();
        let mut sim_base = SimSession::from_arena("m10.msa", &msa, terrain, &vfs, None);
        sim_base.world.box_colliders.clear();
        sim_base.world.mesh_colliders.clear();
        for tile in &mut sim_base.world.terrain.tiles {
            tile.heights.fill(1000);
            tile.normal_indices.fill(0);
        }
        if !sim_base.world.terrain.normal_table.is_empty() {
            sim_base.world.terrain.normal_table[0] = [0.0, 1.0, 0.0];
        }

        let mut max_speeds = Vec::new();
        for vdf_name in [
            "litstock.vdf",
            "fiastock.vdf",
            "copstock.vdf",
            "busstock.vdf",
            "golstock.vdf",
        ] {
            let (spec, _, _, _) = load_vehicle_spec_and_loadout(vdf_name, &vfs, &catalog, true);
            println!(
                "  SPEC {:12} r_w={:.3} cg={:?} wh_fl={:?} he=({:.2},{:.2},{:.2}) I_dyn={:?}",
                vdf_name,
                spec.wheel_radius,
                spec.cg_local,
                spec.wheel_offsets[0],
                spec.half_width,
                spec.half_height,
                spec.half_length,
                spec.inertia_dyn
            );
            let y0 = sim_base
                .world
                .sample_ground(Vec3::new(2048.0, 20.0, 1500.0))
                .height
                + spec.wheel_radius
                + 0.08;
            let spawn = Vec3::new(2048.0, y0, 1500.0);
            let rot = Quat::IDENTITY;
            let mut v = VehicleState::spawn(1, 1, "Bench", true, true, spec.clone(), spawn, rot);
            let mut t_to_60: Option<f32> = None;
            let mut max_mph = 0.0_f32;
            let dt = 1.0 / 60.0;
            for step in 0..900 {
                let t = step as f32 * dt;
                step_vehicle(
                    &mut v,
                    VehicleInput {
                        throttle: 1.0,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
                let mph = v.speed_mph();
                if mph > max_mph {
                    max_mph = mph;
                }
                if t_to_60.is_none() && mph >= 60.0 {
                    t_to_60 = Some(t);
                }
            }
            let steady_mph = v.speed_mph();
            // Cornering rollover test: accelerate to ~55 MPH (or max) then hold full steer for 3s
            let mut vc = VehicleState::spawn(2, 1, "Corner", true, true, spec.clone(), spawn, rot);
            for _ in 0..300 {
                let th = if vc.speed_mph() < 55.0 { 1.0 } else { 0.0 };
                step_vehicle(
                    &mut vc,
                    VehicleInput {
                        throttle: th,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
            }
            let entry_mph = vc.speed_mph();
            let mut max_roll_deg = 0.0_f32;
            let mut rolled_over = false;
            for _ in 0..240 {
                step_vehicle(
                    &mut vc,
                    VehicleInput {
                        throttle: 0.7,
                        steer: 1.0,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
                max_roll_deg = max_roll_deg.max(vc.roll.abs().to_degrees());
                if vc.up().y < 0.35 {
                    rolled_over = true;
                }
            }
            let mut brake_dist = 0.0_f32;
            for _ in 0..360 {
                let prev = v.position;
                step_vehicle(
                    &mut v,
                    VehicleInput {
                        brake: 1.0,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
                brake_dist += prev.distance(v.position);
                if v.speed_mps < 0.5 {
                    break;
                }
            }
            println!(
                "PHYSICS {:12} ({:<24}) max={:5.1} steady={:5.1} MPH | 0-60={:>5} | stop={:4.1}m | corner@{:4.1}MPH max_roll={:5.1}deg rolled={}",
                vdf_name,
                spec.name,
                max_mph,
                steady_mph,
                t_to_60
                    .map(|x| format!("{x:.2}s"))
                    .unwrap_or_else(|| "  n/a".into()),
                brake_dist,
                entry_mph,
                max_roll_deg,
                rolled_over
            );
            max_speeds.push((vdf_name, steady_mph));
            assert!(
                max_mph > 12.0 && max_mph < 200.0,
                "{vdf_name} max_mph={max_mph} out of realistic 1999 range"
            );
            assert!(
                !rolled_over,
                "{vdf_name} rolled over during normal cornering at {entry_mph:.1} MPH (max_roll={max_roll_deg:.1}deg)!"
            );
        }
        assert!(
            max_speeds[2].1 > max_speeds[1].1
                && max_speeds[1].1 > max_speeds[0].1
                && max_speeds[0].1 > max_speeds[4].1
                && max_speeds[3].1 > max_speeds[4].1,
            "expected Deuce Coupe > Fiarello > Lightning > Golf Cart and Bus > Golf Cart top speeds, got {max_speeds:?}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn audit_all_33_retail_vehicles_drive_and_corner_cleanly() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).unwrap();
        let catalog = WeaponCatalog::load_from_vfs(&vfs);
        let msa_bytes = vfs.read_bytes("m10.msa").unwrap();
        let msa = i82_formats::ascii::parse_msa(&decode_i82_text(&msa_bytes)).unwrap();
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).unwrap();
        let terrain = i82_formats::mrm::MrmTerrain::parse(&mrm_bytes).unwrap();
        let mut sim_base = SimSession::from_arena("m10.msa", &msa, terrain, &vfs, None);
        sim_base.world.box_colliders.clear();
        sim_base.world.mesh_colliders.clear();
        for tile in &mut sim_base.world.terrain.tiles {
            tile.heights.fill(1000);
            tile.normal_indices.fill(0);
        }
        if !sim_base.world.terrain.normal_table.is_empty() {
            sim_base.world.terrain.normal_table[0] = [0.0, 1.0, 0.0];
        }
        let Ok(carlist_bytes) = vfs.read_bytes("carlist.def") else {
            return;
        };
        let text = decode_i82_text(&carlist_bytes);
        let mut vdfs: Vec<String> = Vec::new();
        for line in text.lines() {
            for tok in line.split(|c: char| c.is_whitespace() || c == '"' || c == '=' || c == ',') {
                let low = tok.trim().to_ascii_lowercase();
                if low.ends_with(".vdf") && !vdfs.contains(&low) {
                    vdfs.push(low);
                }
            }
        }
        assert!(
            vdfs.len() >= 30,
            "expected >= 30 retail cars in carlist.def, got {}",
            vdfs.len()
        );
        let dt = FIXED_DT;
        let mut anomalies = Vec::new();
        for vdf_name in &vdfs {
            let (spec, _, _, _) = load_vehicle_spec_and_loadout(vdf_name, &vfs, &catalog, false);
            let mut pos = Vec3::new(2048.0, 0.0, 1500.0);
            pos.y = sim_base.world.sample_ground(pos).height + 0.05;
            let mut v = VehicleState::spawn(
                1,
                1,
                spec.name.clone(),
                true,
                true,
                spec.clone(),
                pos,
                Quat::IDENTITY,
            );
            let mut max_mph = 0.0_f32;
            for _ in 0..720 {
                step_vehicle(
                    &mut v,
                    VehicleInput {
                        throttle: 1.0,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
                max_mph = max_mph.max(v.speed_mph());
                if !v.position.is_finite() || !v.velocity.is_finite() {
                    anomalies.push(format!("{vdf_name}: NaN/Inf state"));
                    break;
                }
            }
            let mut vc = v.clone();
            if vc.speed_mps > 24.5 {
                vc.velocity = vc.velocity.normalize() * 24.5;
            }
            let mut max_roll_deg = 0.0_f32;
            let mut rolled = false;
            for _ in 0..240 {
                step_vehicle(
                    &mut vc,
                    VehicleInput {
                        throttle: 0.7,
                        steer: 1.0,
                        ..Default::default()
                    },
                    &sim_base.world,
                    dt,
                );
                max_roll_deg = max_roll_deg.max(vc.roll.abs().to_degrees());
                if vc.up().y < 0.35 {
                    rolled = true;
                }
            }
            println!(
                "33-CAR {:14} ({:<26}) max={:5.1} MPH | corner_roll={:5.1}deg | rolled={}",
                vdf_name, spec.name, max_mph, max_roll_deg, rolled
            );
            if !(8.0..=220.0).contains(&max_mph) {
                anomalies.push(format!("{vdf_name}: unrealistic max_mph={max_mph:.1}"));
            }
            if rolled {
                anomalies.push(format!(
                    "{vdf_name}: rolled over (max_roll={max_roll_deg:.1}deg)"
                ));
            }
        }
        assert!(
            anomalies.is_empty(),
            "33-car physics anomalies:\n{}",
            anomalies.join("\n")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave333_a_game_against_the_computer_starts_anywhere() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).unwrap();
        let text = vfs.read_bytes("m10.msa").unwrap();
        let msa = i82_formats::ascii::parse_msa(&decode_i82_text(&text)).unwrap();
        let mrm = vfs.read_bytes(&msa.terrain_file).unwrap();
        let terrain = i82_formats::mrm::MrmTerrain::parse(&mrm).unwrap();
        let mut first = std::collections::HashSet::new();
        for seed in 1..9 {
            let mut sim = SimSession::from_arena("m10.msa", &msa, terrain.clone(), &vfs, None);
            sim.set_game_mode(GameMode::KillFest);
            sim.shuffle_starts(seed * 7919);
            let cars: Vec<_> = sim.vehicles.iter().filter(|v| v.occupied).collect();
            assert!(cars.len() > 1);
            for (i, a) in cars.iter().enumerate() {
                let marker = |s: &world::SpawnPoint| {
                    s.team == 0 && s.position.with_y(0.).distance(a.position.with_y(0.)) < 0.1
                };
                assert!(sim.world.spawn_points.iter().any(marker));
                assert!(
                    cars[..i]
                        .iter()
                        .all(|b| a.position.distance(b.position) >= 4.)
                );
            }
            first.insert(cars[0].position.x.to_bits());
        }
        assert!(first.len() > 2);
    }

    #[test]
    fn audit_all_15_mp_arenas_spawn_and_simulate_cleanly() {
        let game_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).unwrap();
        let mut issues = Vec::new();
        for idx in 1..=15 {
            let level = format!("m{idx:02}.msa");
            let msa_bytes = match vfs.read_bytes(&level) {
                Ok(b) => b,
                Err(e) => {
                    issues.push(format!("{level}: missing msa ({e})"));
                    continue;
                }
            };
            let msa = i82_formats::ascii::parse_msa(&decode_i82_text(&msa_bytes)).unwrap();
            let mrm_bytes = vfs.read_bytes(&msa.terrain_file).unwrap();
            let terrain = i82_formats::mrm::MrmTerrain::parse(&mrm_bytes).unwrap();
            let mut sim = SimSession::from_arena(&level, &msa, terrain, &vfs, None);
            let p_idx = sim.player_vehicle_index().expect("player vehicle");
            let spawn_pos = sim.vehicles[p_idx].position;
            let spawn_in_water =
                sim.world.water_level > 0.01 && spawn_pos.y < sim.world.water_level;
            for _ in 0..80 {
                let mut cmd = PlayerCommand::default();
                cmd.vehicle.throttle = 0.7;
                sim.step(FIXED_DT, &cmd);
            }
            let end_v = &sim.vehicles[p_idx];
            println!(
                "ARENA {:7} ({:<26}) vehicles={} trouts={} gates={} switches={} nav={} spawn_y={:.1} water={:.1} end_mph={:.1} destroyed={}",
                level,
                msa.world.mission_description,
                sim.vehicles.len(),
                sim.mode_runtime.trouts.len(),
                sim.world.gates.len(),
                sim.world.switches.len(),
                sim.world.nav_mesh.is_some(),
                spawn_pos.y,
                sim.world.water_level,
                end_v.speed_mph(),
                end_v.destroyed,
            );
            if !end_v.position.is_finite() || !end_v.velocity.is_finite() {
                issues.push(format!("{level}: NaN/Inf after 1s drive"));
            }
            if spawn_in_water {
                issues.push(format!(
                    "{level}: player spawned underwater (y={:.1} < water={:.1})",
                    spawn_pos.y, sim.world.water_level
                ));
            }
            if end_v.destroyed {
                issues.push(format!("{level}: player destroyed within 1s of spawn"));
            }
        }
        assert!(issues.is_empty(), "MP arena issues:\n{}", issues.join("\n"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave21_fixed_roof_gun_and_special_cooldowns_and_mine_expiry() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.set_game_mode(GameMode::KillFest);
        // Mount code 2 and a turret definition are both required.
        let lmg = sim
            .catalog
            .get("Light_Machine_Gun")
            .expect("Light_Machine_Gun");
        let fixed_top = WeaponSlot::from_wdf(lmg, "Top");
        assert!(
            !fixed_top.turreted,
            "fixed roof Light_Machine_Gun must not auto-aim like a turret"
        );
        let turret_wdf = sim
            .catalog
            .by_id
            .values()
            .find(|w| w.yaw_rate.is_some())
            .expect("at least one turreted .wdf");
        assert!(!WeaponSlot::from_wdf(turret_wdf, "Top").turreted);
        let turreted_top = WeaponSlot::from_wdf(turret_wdf, "Top_Turret");
        assert!(
            turreted_top.turreted,
            "dedicated turret .wdf with Yaw_Rate must be turreted"
        );

        // N-1 & N-2 (DLL 0x101c4fed / 0x1007d900): fixed 2.5s special lockout + additive 5.0s NO2 timer
        let no2_wdf = sim
            .catalog
            .by_id
            .values()
            .find(|w| WeaponClass::classify(&w.id, &w.name) == WeaponClass::SpecialNo2)
            .expect("NO2 wdf");
        let no2_slot = WeaponSlot::from_wdf(no2_wdf, "Special");
        sim.vehicle_specials[0] = vec![no2_slot];
        sim.sim_time = 1.5;
        let cmd = PlayerCommand {
            use_special_slot: Some(0),
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        assert!(
            (sim.vehicle_specials[0][0].cooldown - 2.5).abs() < 0.05,
            "retail special lockout must be fixed 2.5s, got {}",
            sim.vehicle_specials[0][0].cooldown
        );
        assert!(
            sim.vehicles[0].no2_timer > 4.9,
            "retail NO2 timer must add 5.0s, got {}",
            sim.vehicles[0].no2_timer
        );

        // T-1 (DLL 0x10089780 / 0x101c8417): turret slews smoothly at Yaw_Rate rad/s instead of snapping
        let mut t_slot = turreted_top;
        t_slot.yaw_rate = 2.0;
        let mut target_right = sim.vehicles[0].clone();
        target_right.id = 99;
        target_right.position = sim.vehicles[0].position + sim.vehicles[0].right() * 30.0;
        weapons::step_turret_slew(&mut t_slot, &sim.vehicles[0], Some(&target_right), 0.1);
        assert!(
            (t_slot.turret_yaw.abs() - 0.2).abs() < 0.02,
            "turret should slew ~0.2 rad in 0.1s at 2.0 rad/s, got {}",
            t_slot.turret_yaw
        );

        // W-4: Expiring proximity mine detonates with Explosion event
        sim.hazards.push(Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id: 777,
            owner_vehicle_id: 1,
            kind: HazardKind::ProximityMine,
            position: Vec3::new(100.0, 5.0, 100.0),
            radius: 3.6,
            damage: 2500.0,
            remaining_life: 0.01,
            arm_delay: 0.0,
            cosmetic: false,
        });
        let evs = sim.step(0.05, &PlayerCommand::default());
        assert!(
            evs.iter().any(|e| matches!(e, SimEvent::Explosion { .. })),
            "expired ProximityMine must detonate"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave21_mp_wire_id_translation_cosmetic_no_double_damage_and_status_effects() {
        let Some(mut client) = load_test_session("m10") else {
            return;
        };
        client.set_game_mode(GameMode::HotPotato);
        client.set_local_peer_id(Some(102));
        client.upsert_remote_vehicle(
            101,
            "Host".to_string(),
            1,
            "litstock.vdf".to_string(),
            Vec3::new(2055.0, 10.0, 2050.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );

        // MP-1: Host (wire 101) holds potato -> client must see carrier=101, NOT local 1!
        client.apply_authoritative_mode_sync([0; 5], &[], Some(101), 18.5, false, None, &[]);
        assert_eq!(
            client
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            Some(101)
        );
        // Host says wire 102 (our peer_id) holds potato -> client translates 102 -> local 1!
        client.apply_authoritative_mode_sync([0; 5], &[], Some(102), 14.0, false, None, &[]);
        assert_eq!(
            client
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            Some(1)
        );
        // A guest hears of a new holder once, and only from the host.
        let said = |sim: &SimSession| sim.feed.iter().filter(|l| l.contains("potato")).count();
        let before = said(&client);
        client.apply_authoritative_mode_sync([0; 5], &[], Some(102), 13.5, false, None, &[]);
        assert_eq!(said(&client), before);
        client.mode_runtime.remote_fuse = true;
        let mut events = Vec::new();
        let cars = client.vehicles.clone();
        client
            .mode_runtime
            .localized_collision(1, 101, &cars, None, &mut events);
        let holder =
            |sim: &SimSession| sim.mode_runtime.potato.as_ref().unwrap().carrier_vehicle_id;
        assert!(events.is_empty());
        assert_eq!(holder(&client), Some(1));
        assert_eq!(client.touched(), Some(101));
        // The host decides: near cars pass it on, a stale report does nothing.
        client.mp_is_host = true;
        client.mode_runtime.remote_fuse = false;
        let (own, other) = (
            client.vehicles.iter().position(|v| v.id == 1).unwrap(),
            client.vehicles.iter().position(|v| v.id == 101).unwrap(),
        );
        client.vehicles[other].position = client.vehicles[own].position + Vec3::X * 40.;
        client.remote_potato_touch(101, 102);
        assert_eq!(holder(&client), Some(1));
        client.vehicles[other].position = client.vehicles[own].position + Vec3::X * 4.;
        client.remote_potato_touch(101, 102);
        assert_eq!(holder(&client), Some(101));
        // Outbound translation maps local 1 -> 102
        assert_eq!(client.to_wire_vid(1), 102);
        assert_eq!(client.to_wire_vid(101), 101);

        // MP-2: Cosmetic remote projectile hitting local player causes ZERO local damage
        let p_pos = client.vehicles[0].position;
        let armor_before = client.vehicles[0].armor;
        client.spawn_remote_projectile(
            101,
            p_pos + Vec3::new(0.0, 1.0, 3.0),
            Vec3::new(0.0, 0.0, -120.0),
            2000.0,
            6.0,
            "wrockfire.wav".to_string(),
            Some("rocket"),
            Some(102),
        );
        assert!(client.projectiles.last().unwrap().cosmetic);
        for _ in 0..5 {
            client.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(
            (client.vehicles[0].armor - armor_before).abs() < 1.0,
            "cosmetic replayed projectile must not double-damage victim"
        );

        // Another player's seeker lights the warning lamp before the missile is fired.
        for (seeking, lamps) in [
            (Some((102, 1)), [0, 1]),
            (Some((103, 1)), [0, 0]),
            (Some((102, 0)), [1, 0]),
            (None, [0, 0]),
        ] {
            client.set_remote_seeking(101, seeking);
            client.step(FIXED_DT, &PlayerCommand::default());
            assert_eq!(client.vehicles[0].threats.warnings, lamps, "{seeking:?}");
        }

        // One who falls silent no longer counts after a second.
        client.set_remote_seeking(101, Some((102, 1)));
        for _ in 0..82 {
            client.step(FIXED_DT, &PlayerCommand::default());
        }
        assert_eq!(client.vehicles[0].threats.warnings, [0, 0]);

        let mut probe = client.clone();
        // A MaGMA dart reported by the car's owner is known here too, and runs out.
        let magnet = |s: &SimSession| {
            let car = s.vehicles.iter().find(|v| v.id == 101).unwrap();
            (car.beacons().count(), car.threats.magma_beacon_timer)
        };
        probe.set_remote_magnet(101, Some(5.));
        assert_eq!(magnet(&probe), (1, 5.));
        probe.set_remote_magnet(101, Some(5.4));
        assert_eq!(magnet(&probe), (1, 5.), "a late report is the same dart");
        for _ in 0..410 {
            probe.step(FIXED_DT, &PlayerCommand::default());
        }
        assert_eq!(magnet(&probe).0, 0);

        // The other two darts as well, each once.
        let darts = |s: &SimSession| {
            let car = s.vehicles.iter().find(|v| v.id == 101).unwrap();
            (car.havik_count(), car.chip_ages.len())
        };
        for left in [[6., 0.], [6.2, 7.], [5.9, 7.1], [f32::NAN, 8.], [9., 0.]] {
            probe.set_remote_darts(101, Some(left));
        }
        assert_eq!(darts(&probe), (1, 1));
        let heard = probe.events.iter();
        let heard = heard.filter(|e| matches!(e, SimEvent::KarpoonHit { .. }));
        assert_eq!(heard.count(), 2);

        // So does a slide or a jump, which the owner's machine works out.
        for bits in [0b01100, 0b10000, 0] {
            probe.set_remote_wheels(101, bits);
            probe.step(FIXED_DT, &PlayerCommand::default());
            let car = probe.vehicles.iter().find(|v| v.id == 101).unwrap();
            assert_eq!(car.wire_wheels().unwrap_or(0), bits);
            assert_eq!(car.prev_wheel_comp[2] > 0., bits < 16);
        }

        let active = |s: &SimSession| s.vehicles.iter().any(|v| v.id == 101 && v.is_active());
        probe.set_remote_regen(101, true);
        assert!(!active(&probe));
        probe.set_remote_regen(101, false);
        assert!(active(&probe));

        // Our car burns out beside another player's. Only we can report that blast.
        let others = probe.vehicles.iter().find(|v| v.id == 101).unwrap();
        let (near, armor) = (others.position, others.armor + others.internal);
        probe.vehicles[0].position = near + Vec3::X * 4.;
        probe.vehicles[0].destroyed = true;
        let before = probe.events.len();
        weapons::death_blast(
            near + Vec3::X * 4.,
            Some(101),
            &mut probe.vehicles,
            &mut probe.events,
            &mut Vec::new(),
        );
        probe.report_wreck_blast(0, before);
        let reports = probe
            .events
            .iter()
            .filter(|e| matches!(e, SimEvent::WreckBlastHit { target_id: 101, attacker_id: 101, damage } if *damage > 0.))
            .count();
        assert_eq!(reports, 1);
        let others = probe.vehicles.iter().find(|v| v.id == 101).unwrap();
        assert!(others.armor + others.internal < armor);

        // MP-4: Remote 0-damage Paint/Karpoon damage packet still applies status effects
        client.apply_remote_damage(101, 0.0, Some("dropper_paint"));
        assert!(
            client.vehicles[0].threats.paint_blind_timer > 4.0,
            "remote DropperPaint damage packet must blind victim"
        );
        client.apply_remote_damage(101, 0.0, Some("karpoon_havik"));
        assert!(
            client.vehicles[0].threats.stall_timer > 4.0,
            "remote KarpoonHavik damage packet must stall victim"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave23_dll_lock_on_lars_missiles_and_succler() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.bots_enabled = false;
        // Banded L.A.R.S. falloff (64m blast -> e=8m): full <8m, 3⅓% at 16m, 0 at 48m
        assert!((weapons::lars_banded_falloff(7.9, 64.0) - 1.0).abs() < 1e-4);
        assert!((weapons::lars_banded_falloff(16.0, 64.0) - 1. / 30.).abs() < 1e-3);
        assert_eq!(weapons::lars_banded_falloff(48.0, 64.0), 0.0);
        assert!((weapons::quadratic_splash_falloff(0.0, 20.0) - 1.0).abs() < 1e-4);
        assert!((weapons::quadratic_splash_falloff(10.0, 20.0) - 0.75).abs() < 1e-4);

        // L.A.R.S. refuses to fire with no target and spends 0 ammo
        let lars_wdf = sim
            .catalog
            .by_id
            .values()
            .find(|w| WeaponClass::classify(&w.id, &w.name) == WeaponClass::OrbitalUplink)
            .expect("LARS wdf");
        let mut lars_slot = WeaponSlot::from_wdf(lars_wdf, "Top");
        let ammo_before = lars_slot.ammo;
        let mut projs = Vec::new();
        let mut haz = Vec::new();
        let mut evs = Vec::new();
        let mut nid = 100u64;
        assert!(!fire_weapon_slot(
            &mut lars_slot,
            &sim.vehicles[0],
            None,
            false,
            &sim.world,
            &mut nid,
            &mut projs,
            &mut haz,
            &mut evs,
        ));
        assert_eq!(lars_slot.ammo, ammo_before);
        assert!(projs.is_empty());

        // Lock-on takes 2.0s (not locked at 1.9s), works on shielded targets with shielded=true, and resets instantly
        let ir_wdf = sim
            .catalog
            .by_id
            .values()
            .find(|w| WeaponClass::classify(&w.id, &w.name) == WeaponClass::IrMissile)
            .expect("IR missile wdf");
        sim.vehicle_weapons[0] = vec![WeaponSlot::from_wdf(ir_wdf, "Front")];
        sim.selected_weapon = 0;
        let fwd = sim.vehicles[0].forward();
        let ppos = sim.vehicles[0].position;
        sim.vehicles[1].position = ppos + fwd * 120.0;
        sim.vehicles[1].engine_running = true;
        sim.vehicles[1].spec.shields.heat_shield = true;
        sim.target_lock = TargetLockState {
            targeted_vehicle_id: Some(sim.vehicles[1].id),
            lock_progress: 0.0,
            locked: false,
            shielded: false,
        };
        sim.update_target_lock(1.9);
        assert!(!sim.target_lock.locked, "must not lock before 2.0s");
        sim.update_target_lock(0.15);
        assert!(sim.target_lock.locked, "must lock at 2.0s");
        assert!(
            sim.target_lock.shielded,
            "locked shielded target must flag shielded=true"
        );
        // Move target behind -> instant reset to 0.0
        sim.vehicles[1].position = ppos - fwd * 120.0;
        sim.update_target_lock(0.016);
        assert_eq!(sim.target_lock.lock_progress, 0.0);

        // SuCCLeR fires along body up axis without auto-flipping an inverted car
        let suc_wdf = sim
            .catalog
            .by_id
            .values()
            .find(|w| WeaponClass::classify(&w.id, &w.name) == WeaponClass::SpecialSuccler)
            .expect("SuCCLeR wdf");
        sim.vehicle_specials[0] = vec![WeaponSlot::from_wdf(suc_wdf, "Special")];
        sim.sim_time = 1.5;
        sim.vehicles[0].rotation = Quat::from_rotation_z(std::f32::consts::PI);
        sim.vehicles[0].overturned = true;
        sim.vehicles[0].velocity = Vec3::ZERO;
        let cmd = PlayerCommand {
            use_special_slot: Some(0),
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        assert!(
            sim.vehicles[0].up().y < -0.5,
            "SuCCLeR must not auto-flip an inverted car"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave24_dll_shields_drop_missiles_and_potato_spin_and_ctt_saves() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.bots_enabled = false;
        let ppos = sim.vehicles[0].position;
        let fwd = sim.vehicles[0].forward();
        sim.vehicles[1].position = ppos + fwd * 80.0;
        sim.vehicles[1].spec.shields.heat_shield = true;
        sim.vehicles[1].spec.shields.radar_shield = true;
        sim.vehicles[1].spec.shields.fire_shield = true;
        sim.vehicles[1].spec.shields.reflect_shield = true;
        sim.vehicles[1].threats.magma_beacon_timer = 0.0;

        // 1. IR missile permanently drops homing on a heat-shielded target (0x101ad569)
        sim.projectiles.push(Projectile {
            id: 500,
            owner_vehicle_id: sim.vehicles[0].id,
            class: WeaponClass::IrMissile,
            position: ppos + Vec3::Y * 2.0,
            velocity: fwd * 40.0,
            max_speed: 100.0,
            damage: 7500.0,
            splash_radius: 18.75,
            remaining_life: 10.0,
            target_vehicle_id: Some(sim.vehicles[1].id),
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            sim.projectiles
                .iter()
                .find(|p| p.id == 500)
                .unwrap()
                .target_vehicle_id,
            None,
            "Heat shield must permanently drop IR missile tracking"
        );

        // 2. Active MaGMA beacon overrides heat shield (0x100bf830)
        sim.vehicles[1].threats.magma_beacon_timer = 10.0;
        sim.projectiles.push(Projectile {
            id: 501,
            owner_vehicle_id: sim.vehicles[0].id,
            class: WeaponClass::IrMissile,
            position: ppos + Vec3::Y * 2.0,
            velocity: fwd * 40.0,
            max_speed: 100.0,
            damage: 7500.0,
            splash_radius: 18.75,
            remaining_life: 10.0,
            target_vehicle_id: Some(sim.vehicles[1].id),
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            sim.projectiles
                .iter()
                .find(|p| p.id == 501)
                .unwrap()
                .target_vehicle_id,
            Some(sim.vehicles[1].id),
            "MaGMA beacon must override Heat shield"
        );

        // 3. Reflect-o shield blocks 100% of L.A.R.S. damage & Flame shield blocks 100% of direct Flame damage
        let armor_before = sim.vehicles[1].armor;
        sim.projectiles.clear();
        sim.projectiles.push(Projectile {
            id: 502,
            owner_vehicle_id: sim.vehicles[0].id,
            class: WeaponClass::Flame,
            position: sim.vehicles[1].position + Vec3::Y * 0.9,
            velocity: fwd * 12.0,
            max_speed: 12.0,
            damage: 500.0,
            splash_radius: 2.4,
            remaining_life: 0.5,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            (sim.vehicles[1].armor - armor_before).abs() < 1e-3,
            "Flame shield must block 100% of direct Flame damage"
        );

        // 4. Hot Potato defaults to 60s and uses DLL quadratic spin at t = T/2
        sim.set_game_mode(GameMode::HotPotato);
        let hp = sim.mode_runtime.potato.as_mut().expect("potato state");
        assert_eq!(hp.max_timer, 60.0);
        hp.timer = 30.0 + FIXED_DT;
        sim.step(FIXED_DT, &PlayerCommand::default());
        let expected_spin =
            0.75 * (std::f32::consts::TAU / 5.0) + 0.25 * (std::f32::consts::TAU * 2.0);
        assert!(
            (sim.mode_runtime.potato.as_ref().unwrap().spin_rate - expected_spin).abs() < 0.05,
            "Hot Potato spin at t=T/2 should match quadratic DLL formula"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave26_mp_no_phantom_remote_mines_respawn_resets_hp_and_non_host_kill_scored() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.set_game_mode(GameMode::KillFest);
        sim.set_local_peer_id(Some(100));
        // Add two remote peers (101 and 102)
        let ppos = sim.vehicles[0].position;
        sim.upsert_remote_vehicle(
            101,
            "PeerA".to_string(),
            0,
            "litstock.vdf".to_string(),
            ppos + Vec3::new(0.0, 0.0, 12.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        sim.upsert_remote_vehicle(
            102,
            "PeerB".to_string(),
            0,
            "litstock.vdf".to_string(),
            ppos + Vec3::new(20.0, 0.0, 12.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        // Give remote peer 101 a mine dropper and step -> must drop ZERO phantom hazards!
        if let Some(mine) = sim
            .catalog
            .by_id
            .values()
            .find(|w| WeaponClass::classify(&w.id, &w.name) == WeaponClass::DropperMine)
        {
            let idx101 = sim.vehicles.iter().position(|v| v.id == 101).unwrap();
            sim.vehicle_weapons[idx101].push(WeaponSlot::from_wdf(mine, "Rear"));
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.hazards.is_empty(),
            "remote peers and idle bots must never auto-drop phantom hazards in MP"
        );

        // M4: Remote peer respawn restores full shadow HP
        let idx101 = sim.vehicles.iter().position(|v| v.id == 101).unwrap();
        sim.vehicles[idx101].armor = 0.0;
        sim.vehicles[idx101].internal = 0.0;
        sim.vehicles[idx101].destroyed = true;
        sim.upsert_remote_vehicle(
            101,
            "PeerA".to_string(),
            0,
            "litstock.vdf".to_string(),
            ppos + Vec3::new(0.0, 0.0, 12.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        assert!(
            sim.vehicles[idx101].armor >= sim.vehicles[idx101].spec.max_armor - 1.0,
            "respawned remote peer must reset shadow armor to max"
        );

        // M3: Non-host kill (102 kills 101) is scored on host via record_remote_kill
        sim.record_remote_kill(101, Some(102));
        let row102 = sim
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == 102)
            .expect("peer 102 score row");
        assert_eq!(row102.kills, 1);
        assert_eq!(row102.score, 1);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave27_handgun_mp_damage_no_remote_carjack_and_ped_regen() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.set_local_peer_id(Some(42));
        sim.bots_enabled = false;
        let ppos = sim.vehicles[0].position;
        let fwd = sim.vehicles[0].forward();
        // R5: in-car .45 handgun carries player vehicle id (for MP damage) + from_handgun=true (for headshot rule)
        sim.upsert_remote_vehicle(
            201,
            "Remote".to_string(),
            2,
            "litstock.vdf".to_string(),
            ppos + fwd * 14.0,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        let cmd = PlayerCommand {
            fire_in_car_handgun: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &cmd);
        let hg = sim
            .projectiles
            .iter()
            .find(|p| p.from_handgun)
            .expect("handgun projectile spawned");
        assert_eq!(hg.owner_vehicle_id, sim.vehicles[0].id);

        // R6: a remote peer's car is not entered without its owner's answer
        sim.force_exit_to_pedestrian();
        let remote_pos = sim.vehicles.iter().find(|v| v.id == 201).unwrap().position;
        sim.pedestrian.position = remote_pos + Vec3::new(1.5, 0.0, 0.0);
        sim.vehicles[0].position = remote_pos + Vec3::new(80.0, 0.0, 0.0);
        let enter_cmd = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        sim.step(FIXED_DT, &enter_cmd);
        assert_eq!(
            sim.player_control,
            ControlMode::OnFoot,
            "the owner of a remote car has to turn it over first"
        );

        // The pedestrian is removed first. Boarding restores HP later.
        sim.world.regen_pads.push(world::RegenPad {
            position: sim.pedestrian.position,
            radius: 6.0,
        });
        sim.pedestrian.health = 50.0;
        let events = sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenPed { .. }))
        );
        assert_eq!(sim.pedestrian.health, 50.);
        assert!(sim.vehicles[0].regen.is_some());
        for _ in 0..123 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert_eq!(sim.pedestrian.health, sim.pedestrian.max_health);
        assert!(sim.vehicles[0].is_active());
    }

    #[test]
    fn wave85_remote_pose_preserves_custom_loadout() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        vfs.insert(
            "peer.cdf",
            "Entity_Data {\n}\nChassis_Data {\nWeight = 3500\n}",
        );
        let mut sim =
            SimSession::from_arena("room.msa", &MsaLevel::default(), flat_terrain(), &vfs, None);
        sim.catalog.by_id.insert(
            "rocket_launcher".into(),
            i82_formats::ascii::WeaponDef {
                id: "Rocket_Launcher".into(),
                max_ammo: 12,
                ..Default::default()
            },
        );
        let pose = |sim: &mut SimSession, name: &str, pos| {
            sim.upsert_remote_peer_state(
                301,
                "Peer".into(),
                2,
                name.into(),
                None,
                pos,
                Quat::IDENTITY,
                Vec3::ZERO,
                false,
                false,
                Vec3::ZERO,
                0.,
                Vec3::ZERO,
                true,
            );
        };
        pose(&mut sim, "litstock.vdf", Vec3::ZERO);
        let custom =
            "Vehicle_Data {\nChassis = peer\n}\nWeapons {\nTop {\nName = Rocket_Launcher\n}\n}";
        assert!(sim.set_remote_custom_vdf(301, custom, &vfs));
        let idx = sim.vehicles.iter().position(|v| v.id == 301).unwrap();
        sim.vehicle_weapons[idx][0].ammo = 7;
        for (name, pos) in [
            ("litstock.vdf", Vec3::X),
            ("custom_preconfig a.vdf", Vec3::Z),
        ] {
            pose(&mut sim, name, pos);
            let v = &sim.vehicles[idx];
            assert_eq!(v.position, pos);
            assert_eq!(v.spec.vdf_file, "remote_301.vdf");
            assert_eq!(v.spec.cdf_file, "peer.cdf");
            let slots = &sim.vehicle_weapons[idx];
            assert_eq!(slots.len(), 1);
            assert_eq!(slots[0].id, "Rocket_Launcher");
            assert_eq!(slots[0].ammo, 7);
        }
        pose(&mut sim, "busstock.vdf", Vec3::ONE);
        assert_eq!(sim.vehicles[idx].spec.vdf_file, "busstock.vdf");
    }

    pub(super) fn remote_vdf_fixture() -> (SimSession, i82_vfs::MemoryOverlayProvider, &'static str)
    {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        for (name, weight, armor) in [
            ("peer", 3500, 4000),
            ("bus", 9000, 12000),
            ("light", 3000, 6000),
        ] {
            vfs.insert(
                format!("{name}.cdf"),
                format!(
                    "Entity_Data {{\n}}\nChassis_Data {{\nWeight = {weight}\nArmor = {armor}\n}}"
                ),
            );
        }
        vfs.insert(
            "busstock.vdf",
            "Vehicle_Data {\nChassis = bus\n}\nWeapons {\nFront {\nName = Light_Machine_Gun\n}\n}",
        );
        vfs.insert("litstock.vdf", "Vehicle_Data {\nChassis = light\n}");
        let custom =
            "Vehicle_Data {\nChassis = peer\n}\nWeapons {\nTop {\nName = Rocket_Launcher\n}\n}";
        let mut sim =
            SimSession::from_arena("room.msa", &MsaLevel::default(), flat_terrain(), &vfs, None);
        for (id, max_ammo) in [("Rocket_Launcher", 12), ("Light_Machine_Gun", 500)] {
            sim.catalog.by_id.insert(
                id.to_ascii_lowercase(),
                i82_formats::ascii::WeaponDef {
                    id: id.into(),
                    max_ammo,
                    ..Default::default()
                },
            );
        }
        (sim, vfs, custom)
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave91_rollback_idle_floor_and_tire_loops() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let idx = sim.player_vehicle_index().unwrap();
        let car = &mut sim.vehicles[idx];
        let start = Vec3::new(2064., 10., 1520.);
        car.spec = VehiclePhysicsSpec::fallback_muscle();
        car.reset_at(start, Quat::IDENTITY);
        car.engine_running = true;
        // Free rolling, without the brake of a released pedal.
        car.on_route = true;
        let idle = VehicleInput::default();
        let toggle = VehicleInput {
            toggle_engine: true,
            ..idle
        };
        let slide = VehicleInput {
            handbrake: true,
            ..idle
        };
        let silence = vehicle::TireAudio::default();
        // The two f32 values straddle the DLL's 0.005 RPM snap.
        for steps in [40, 41] {
            let car = &mut sim.vehicles[idx];
            car.reset_at(start, Quat::IDENTITY);
            car.velocity.z = -2.;
            car.rpm = f32::from_bits(1050_f32.to_bits() + steps);
            car.wheel_skidding = [false, false, true, true];
            car.skidding = true;
            step_vehicle(car, idle, &sim.world, FIXED_DT);
            assert_eq!(car.gear, 1);
            assert_eq!(car.rpm == 1050., steps == 40);
            assert_eq!(car.wheel_skidding, [false, false, steps == 41, steps == 41]);
            assert_eq!(sim.player_tire_audio().skid.is_some(), steps == 41);
        }
        // A matching reverse spin releases. A forward rollback above
        // idle instead sustains both latches until the reference snaps.
        for speed in [-8., -2.] {
            let car = &mut sim.vehicles[idx];
            car.reset_at(start, Quat::IDENTITY);
            car.velocity.z = speed;
            // The free-rev branch retains an already engaged reverse
            // ratio. An opposed shaft is covered by wave137_free_reverse.
            car.gear = if speed < -4. { -1 } else { 1 };
            car.rpm = 1050.5;
            car.skidding = true;
            car.wheel_skidding = [false, false, true, true];
            let mut ticks = 0;
            while car.skidding {
                step_vehicle(car, idle, &sim.world, FIXED_DT);
                ticks += 1;
                assert!(ticks < 100);
            }
            assert_eq!(car.gear, if speed < -4. { -1 } else { 1 });
            assert_eq!(ticks, if speed < -4. { 1 } else { 92 });
            assert_eq!(car.tire_audio, silence);
        }
        // On a bank only the lower side is submerged. Keep the dry
        // pair's lateral skid, even when the right-front tire is wet.
        sim.world.water_level = 10.01;
        for roll in [-0.08, 0.08] {
            let car = &mut sim.vehicles[idx];
            car.reset_at(start, Quat::from_rotation_z(roll));
            car.prev_wheel_comp = [0.; 4]; // Load both sides on touchdown.
            car.velocity.x = 12.;
            step_vehicle(car, idle, &sim.world, FIXED_DT);
            assert!(car.in_water);
            assert_eq!(
                car.wheel_skidding,
                [roll > 0., roll < 0., roll > 0., roll < 0.]
            );
            assert_eq!(car.tire_audio.skid, Some(car.surface_index));
        }
        for wet in [false, true] {
            sim.world.water_level = if wet { 10.3 } else { 0. };
            for blown in [false, true] {
                let car = &mut sim.vehicles[idx];
                car.reset_at(start, Quat::IDENTITY);
                car.engine_running = true;
                car.velocity.z = -12.;
                car.wheel_blown = [blown; 4];
                car.rpm = 3000.;
                step_vehicle(car, slide, &sim.world, FIXED_DT);
                let surface = Some(car.surface_index);
                let skid = surface.filter(|_| !wet);
                assert_eq!(car.tire_audio.skid, skid);
                assert_eq!(car.wheel_skidding, [false, false, !wet, !wet]);
                assert_eq!(car.gear, -1);
                assert_eq!(car.in_water, wet);
                assert_eq!(car.tire_audio.road_noise, None);
                step_vehicle(
                    car,
                    VehicleInput {
                        handbrake: true,
                        ..toggle
                    },
                    &sim.world,
                    FIXED_DT,
                );
                assert!(!car.engine_running && car.rpm > 1050.);
                assert_eq!(car.tire_audio.skid, skid);
                assert_eq!(car.tire_audio.road_noise, surface);
                step_vehicle(car, idle, &sim.world, FIXED_DT);
                assert_eq!(car.tire_audio.skid, None);
                assert_eq!(car.tire_audio.road_noise, surface);
                step_vehicle(car, toggle, &sim.world, FIXED_DT);
                assert!(car.engine_running);
                assert_eq!(car.tire_audio, silence);
                step_vehicle(
                    car,
                    VehicleInput {
                        handbrake: true,
                        ..toggle
                    },
                    &sim.world,
                    FIXED_DT,
                );
                // A second toggle during the one-second crank is ignored.
                assert!(car.engine_running);
                assert_eq!(car.tire_audio.skid, skid);
                assert_eq!(car.tire_audio.road_noise, None);
                assert!(car.apply_damage(car.armor + car.internal + 1., 4));
                assert_eq!(car.tire_audio, silence);
                step_vehicle(car, slide, &sim.world, FIXED_DT);
                assert_eq!(car.tire_audio, silence);
                assert_eq!(sim.player_tire_audio(), silence);
            }
        }
    }

    #[test]
    fn wave90_tire_loops_follow_control() {
        let (mut sim, _, _) = remote_vdf_fixture();
        let i = sim.player_vehicle_index().unwrap();
        let cues = vehicle::TireAudio {
            skid: Some(10),
            road_noise: Some(10),
        };
        sim.vehicles[i].tire_audio = cues;
        assert_eq!(sim.player_tire_audio(), cues);
        sim.player_control = ControlMode::OnFoot;
        assert_eq!(sim.player_tire_audio(), vehicle::TireAudio::default());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave91_peer_and_bot_reconnect_generations() {
        let (_, vfs, custom) = remote_vdf_fixture();
        let peers = [100, 102, 103];
        let ids = [100, 102, 103, 1000, 1001, 1002, 1003];
        let mut allocated = std::collections::BTreeSet::new();
        let mut accepted = 0;
        let mut rejected = 0;
        let pose = |sim: &mut SimSession, id, wreck| {
            sim.upsert_remote_vehicle(
                id,
                format!("Peer{id}"),
                0,
                "litstock.vdf".into(),
                Vec3::X * id as f32,
                Quat::IDENTITY,
                Vec3::Z,
                wreck,
            );
            sim.remote_peer_generation(id).unwrap()
        };
        let loadout = |sim: &SimSession, id| {
            sim.vehicles.iter().position(|v| v.id == id).map(|i| {
                let v = &sim.vehicles[i];
                let slots = |weapons: &[WeaponSlot]| {
                    weapons
                        .iter()
                        .map(|w| (w.id.clone(), w.mount.clone(), w.ammo))
                        .collect::<Vec<_>>()
                };
                (
                    v.spec.vdf_file.clone(),
                    v.spec.cdf_file.clone(),
                    v.contact_damage_bonus,
                    slots(&sim.vehicle_weapons[i]),
                    slots(&sim.vehicle_specials[i]),
                )
            })
        };
        for level in ["m02", "m10", "m02"] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
                return;
            };
            sim.set_local_peer_id(Some(101));
            let mut live = std::collections::BTreeMap::new();
            for (round, (host, count)) in [
                (false, 4),
                (false, 2),
                (false, 3),
                (true, 3),
                (true, 1),
                (true, 4),
                (false, 2),
                (false, 4),
                (true, 2),
                (false, 3),
                (false, 4),
            ]
            .into_iter()
            .enumerate()
            {
                // One peer disconnects while another wrecks across the host change.
                let reconnect = peers[round % peers.len()];
                if round > 0 {
                    let wreck = peers[(round + 1) % peers.len()];
                    assert_eq!(pose(&mut sim, wreck, true), live[&wreck]);
                    sim.remove_remote_vehicle(reconnect);
                    live.remove(&reconnect);
                    assert_eq!(sim.remote_peer_generation(reconnect), None);
                }
                sim.set_mp_ai_config(count, 1, host, &vfs);
                for id in ids {
                    let bot = id >= FIRST_BOT_ID;
                    let absent = id >= FIRST_BOT_ID + u32::from(count);
                    assert_eq!(sim.is_host_bot(id), bot && host && !absent);
                    if absent || (bot && host) {
                        live.remove(&id);
                        assert_eq!(sim.remote_peer_generation(id), None);
                        let state = loadout(&sim, id);
                        assert_eq!(state.is_none(), absent);
                        if let Some((_, chassis, _, weapons, specials)) = state {
                            assert_ne!(chassis, "peer.cdf");
                            // The bus a bot already drives here carries no guns.
                            let armed = !weapons.is_empty() && !specials.is_empty();
                            assert!(armed || chassis == "bus.cdf");
                        }
                        continue;
                    }
                    let token = pose(&mut sim, id, false);
                    if let Some(old) = live.insert(id, token) {
                        assert_eq!(token, old);
                    } else {
                        assert!(allocated.insert(token));
                        let (_, chassis, _, weapons, specials) = loadout(&sim, id).unwrap();
                        assert!(!matches!(chassis.as_str(), "peer.cdf" | "bus.cdf"));
                        assert!(weapons.is_empty() && specials.is_empty());
                    }
                    assert!(sim.try_apply_remote_vdf_by_name_for_generation(
                        id,
                        token,
                        "busstock.vdf",
                        &vfs
                    ));
                    let stock = loadout(&sim, id).unwrap();
                    assert_eq!(stock.1, "bus.cdf");
                    assert_eq!(stock.3[0].0, "Light_Machine_Gun");
                    assert!(sim.set_remote_custom_vdf_for_generation(id, token, custom, &vfs));
                    let installed = loadout(&sim, id).unwrap();
                    assert_eq!(installed.1, "peer.cdf");
                    assert_eq!(installed.3[0].0, "Rocket_Launcher");
                    accepted += 2;
                }
                // Replay the full history, including wrong live IDs, dropped
                // slots and all prior arenas. Check both parallel slot arrays.
                for id in ids {
                    let before = loadout(&sim, id);
                    for &token in &allocated {
                        if live.get(&id) == Some(&token) {
                            continue;
                        }
                        assert!(!sim.try_apply_remote_vdf_by_name_for_generation(
                            id,
                            token,
                            "busstock.vdf",
                            &vfs
                        ));
                        assert!(!sim.set_remote_custom_vdf_for_generation(id, token, custom, &vfs));
                        rejected += 2;
                    }
                    assert_eq!(sim.remote_peer_generation(id), live.get(&id).copied());
                    assert_eq!(loadout(&sim, id), before);
                }
            }
        }
        println!(
            "allocated {} accepted {accepted} rejected {rejected}",
            allocated.len()
        );
        // Each arena allocates 13 human and 13 bot generations and
        // delivers 55 current loads in both formats.
        assert_eq!(allocated.len(), 3 * (13 + 13));
        assert_eq!((accepted, rejected), (330, 18_654));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave90_interleaved_migration_and_arena_generations() {
        let (_, vfs, custom) = remote_vdf_fixture();
        let bots = [FIRST_BOT_ID, FIRST_BOT_ID + 1];
        let peer = 301;
        let pose = |sim: &mut SimSession, id, wreck| {
            sim.upsert_remote_vehicle(
                id,
                "Shadow".into(),
                0,
                "litstock.vdf".into(),
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::X,
                wreck,
            );
            sim.remote_peer_generation(id).unwrap()
        };
        let mut tokens = std::collections::BTreeSet::new();
        let mut rejected = 0;
        for level in ["m02", "m10", "m02"] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, false) else {
                return;
            };
            sim.set_local_peer_id(Some(102));
            sim.set_mp_ai_config(2, 1, false, &vfs);
            let human = pose(&mut sim, peer, false);
            assert!(tokens.insert(human));
            for id in bots {
                assert!(tokens.insert(pose(&mut sim, id, false)));
            }
            for host in [true, false, true, false] {
                assert_eq!(pose(&mut sim, peer, true), human);
                sim.set_mp_ai_config(2, 1, host, &vfs);
                for id in bots {
                    assert_eq!(sim.is_host_bot(id), host);
                    assert_eq!(sim.remote_peer_generation(id), None);
                    if !host {
                        assert!(tokens.insert(pose(&mut sim, id, false)));
                    }
                }
                assert_eq!(pose(&mut sim, peer, false), human);
                for id in [peer, bots[0], bots[1]] {
                    let current = sim.remote_peer_generation(id);
                    let idx = sim.vehicles.iter().position(|v| v.id == id).unwrap();
                    if let Some(token) = current {
                        assert!(sim.try_apply_remote_vdf_by_name_for_generation(
                            id,
                            token,
                            "busstock.vdf",
                            &vfs
                        ));
                        assert_eq!(sim.vehicles[idx].spec.cdf_file, "bus.cdf");
                        assert!(sim.set_remote_custom_vdf_for_generation(id, token, custom, &vfs));
                        assert_eq!(sim.vehicles[idx].spec.cdf_file, "peer.cdf");
                    }
                    let spec = sim.vehicles[idx].spec.cdf_file.clone();
                    // Replay every retired load and every wrong-ID load.
                    for &token in &tokens {
                        if Some(token) == current {
                            continue;
                        }
                        assert!(!sim.try_apply_remote_vdf_by_name_for_generation(
                            id,
                            token,
                            "busstock.vdf",
                            &vfs
                        ));
                        assert!(!sim.set_remote_custom_vdf_for_generation(id, token, custom, &vfs));
                        rejected += 2;
                    }
                    assert_eq!(sim.remote_peer_generation(id), current);
                    assert_eq!(sim.vehicles[idx].spec.cdf_file, spec);
                }
            }
        }
        // Per arena one human and three generations of each bot.
        assert_eq!(tokens.len(), 21);
        // Each arena adds 3, 5, 5, 7 candidate tokens at its four
        // checkpoints, plus seven per prior arena. Of 864 attempts
        // across three IDs and two formats, 48 must succeed.
        assert_eq!(rejected, 816);
    }

    #[test]
    fn wave89_generation_across_host_migration_and_arena_replacement() {
        let (mut sim, vfs, custom) = remote_vdf_fixture();
        let id = FIRST_BOT_ID;
        let pose = |sim: &mut SimSession, wreck| {
            sim.upsert_remote_vehicle(
                id,
                "Bot".into(),
                0,
                "litstock.vdf".into(),
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::X,
                wreck,
            );
            sim.remote_peer_generation(id).unwrap()
        };
        let reject = |sim: &mut SimSession, generation| {
            assert!(!sim.try_apply_remote_vdf_by_name_for_generation(
                id,
                generation,
                "busstock.vdf",
                &vfs
            ));
            assert!(!sim.set_remote_custom_vdf_for_generation(id, generation, custom, &vfs));
        };
        sim.set_local_peer_id(Some(102));
        sim.set_mp_ai_config(1, 1, false, &vfs);
        let old = pose(&mut sim, false);
        assert_eq!(pose(&mut sim, true), old);
        assert_eq!(pose(&mut sim, false), old);
        assert!(sim.set_remote_custom_vdf_for_generation(id, old, custom, &vfs));
        sim.set_mp_ai_config(1, 1, true, &vfs);
        assert!(sim.is_host_bot(id));
        assert_eq!(sim.remote_peer_generation(id), None);
        reject(&mut sim, old);
        sim.set_mp_ai_config(1, 1, false, &vfs);
        let shadow = pose(&mut sim, false);
        reject(&mut sim, old);
        assert!(sim.try_apply_remote_vdf_by_name_for_generation(id, shadow, "busstock.vdf", &vfs));

        // The first occupant of the new arena used to get the first old token again.
        let mut replacement =
            SimSession::from_arena("next.msa", &MsaLevel::default(), flat_terrain(), &vfs, None);
        replacement.set_local_peer_id(Some(102));
        replacement.set_mp_ai_config(1, 1, false, &vfs);
        let current = pose(&mut replacement, false);
        reject(&mut replacement, old);
        reject(&mut replacement, shadow);
        assert!(replacement.set_remote_custom_vdf_for_generation(id, current, custom, &vfs));
        assert_eq!(
            replacement
                .vehicles
                .iter()
                .find(|v| v.id == id)
                .unwrap()
                .spec
                .cdf_file,
            "peer.cdf"
        );
    }

    #[test]
    fn wave88_stale_vdf_after_id_reuse() {
        let (mut sim, vfs, custom) = remote_vdf_fixture();
        let pose = |sim: &mut SimSession, wreck| {
            sim.upsert_remote_vehicle(
                301,
                "Peer".into(),
                2,
                "litstock.vdf".into(),
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::X,
                wreck,
            );
            sim.remote_peer_generation(301).unwrap()
        };
        let old = pose(&mut sim, false);
        assert_eq!(pose(&mut sim, true), old);
        assert_eq!(pose(&mut sim, false), old);
        sim.remove_remote_vehicle(301);
        assert_eq!(sim.remote_peer_generation(301), None);
        let stale = |sim: &mut SimSession| {
            assert!(!sim.try_apply_remote_vdf_by_name_for_generation(
                301,
                old,
                "litstock.vdf",
                &vfs
            ));
            assert!(!sim.set_remote_custom_vdf_for_generation(301, old, custom, &vfs));
        };
        stale(&mut sim);
        let current = pose(&mut sim, false);
        assert_ne!(old, current);
        let idx = sim.vehicles.iter().position(|v| v.id == 301).unwrap();
        stale(&mut sim);
        assert!(sim.vehicle_weapons[idx].is_empty());
        assert!(sim.try_apply_remote_vdf_by_name_for_generation(
            301,
            current,
            "busstock.vdf",
            &vfs
        ));
        sim.vehicle_weapons[idx][0].ammo = 37;
        stale(&mut sim);
        assert_eq!(sim.vehicles[idx].spec.cdf_file, "bus.cdf");
        assert_eq!(sim.vehicle_weapons[idx][0].ammo, 37);
        assert!(sim.set_remote_custom_vdf_for_generation(301, current, custom, &vfs));
        sim.vehicle_weapons[idx][0].ammo = 7;
        stale(&mut sim);
        assert_eq!(sim.vehicles[idx].spec.cdf_file, "peer.cdf");
        assert_eq!(sim.vehicle_weapons[idx][0].ammo, 7);
    }

    #[test]
    fn wave87_remote_deliveries_after_reconnect() {
        let (mut sim, vfs, custom) = remote_vdf_fixture();
        let pose = |sim: &mut SimSession, name: &str, wreck| {
            sim.upsert_remote_vehicle(
                301,
                "Peer".into(),
                2,
                name.into(),
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::X,
                wreck,
            );
            sim.vehicles.iter().position(|v| v.id == 301).unwrap()
        };
        pose(&mut sim, "litstock.vdf", false);
        assert!(sim.set_remote_custom_vdf(301, custom, &vfs));
        sim.remove_remote_vehicle(301);
        // Deliveries before the first pose must be retryable by the
        // client, without creating a shadow or attaching to another slot.
        assert!(!sim.set_remote_custom_vdf(301, custom, &vfs));
        assert!(!sim.try_apply_remote_vdf_by_name(301, "busstock.vdf", &vfs));
        assert!(!sim.vehicles.iter().any(|v| v.id == 301));
        let idx = pose(&mut sim, "busstock.vdf", false);
        assert!(sim.try_apply_remote_vdf_by_name(301, "busstock.vdf", &vfs));
        sim.vehicle_weapons[idx][0].ammo = 37;
        for stale in ["remote_301.vdf", "custom_old.vdf", " "] {
            pose(&mut sim, stale, false);
            assert_eq!(sim.vehicles[idx].spec.vdf_file, "busstock.vdf");
            assert_eq!(sim.vehicles[idx].spec.cdf_file, "bus.cdf");
            assert_eq!(sim.vehicle_weapons[idx][0].ammo, 37);
        }

        // A new stock selection can precede its VDF. Its pose must
        // immediately retire the Bus chassis and machine gun together.
        pose(&mut sim, "litstock.vdf", false);
        assert_ne!(sim.vehicles[idx].spec.cdf_file, "bus.cdf");
        assert!(sim.vehicle_weapons[idx].is_empty());
        assert!(sim.try_apply_remote_vdf_by_name(301, "litstock.vdf", &vfs));
        sim.remove_remote_vehicle(301);

        for early in [true, false] {
            if early {
                assert!(!sim.set_remote_custom_vdf(301, custom, &vfs));
            }
            let idx = pose(&mut sim, "litstock.vdf", false);
            if !early {
                assert!(sim.try_apply_remote_vdf_by_name(301, "litstock.vdf", &vfs));
            }
            assert!(sim.set_remote_custom_vdf(301, custom, &vfs));
            sim.vehicle_weapons[idx][0].ammo = 7;
            sim.vehicles[idx].armor = 23.;
            pose(&mut sim, "litstock.vdf", false);
            assert_eq!(sim.vehicles[idx].armor, 23.);
            assert_eq!(sim.vehicle_weapons[idx][0].ammo, 7);
            pose(&mut sim, "remote_301.vdf", true);
            sim.vehicles[idx].internal = 0.;
            sim.vehicles[idx].wheel_blown = [true; 4];
            pose(&mut sim, "litstock.vdf", false);
            let car = &sim.vehicles[idx];
            assert_eq!(car.spec.cdf_file, "peer.cdf");
            assert_eq!(car.spec.vdf_file, "remote_301.vdf");
            assert_eq!(car.armor, car.spec.max_armor);
            assert_eq!(car.internal, car.spec.max_internal);
            assert_eq!(car.wheel_blown, [false; 4]);
            assert_eq!(sim.vehicle_weapons[idx].len(), 1);
            assert_eq!(sim.vehicle_weapons[idx][0].id, "Rocket_Launcher");
            assert_eq!(sim.vehicle_weapons[idx][0].ammo, 12);
            sim.remove_remote_vehicle(301);
        }
    }

    #[test]
    fn wave86_remote_stock_respawn_and_reconnect() {
        let (mut sim, vfs, custom) = remote_vdf_fixture();
        let pose = |sim: &mut SimSession, id, name: &str, destroyed| {
            sim.upsert_remote_vehicle(
                id,
                "Peer".into(),
                2,
                name.into(),
                Vec3::ONE,
                Quat::IDENTITY,
                Vec3::X,
                destroyed,
            );
            sim.vehicles.iter().position(|v| v.id == id).unwrap()
        };
        let idx = pose(&mut sim, 301, "litstock.vdf", false);
        assert!(sim.set_remote_custom_vdf(301, custom, &vfs));
        sim.vehicle_weapons[idx][0].ammo = 7;
        for name in [
            "",
            "litstock.vdf",
            "custom_preconfig a.vdf",
            "remote_91.vdf",
        ] {
            pose(&mut sim, 301, name, false);
            assert_eq!(sim.vehicles[idx].spec.vdf_file, "remote_301.vdf");
            assert_eq!(sim.vehicles[idx].spec.cdf_file, "peer.cdf");
            assert_eq!(sim.vehicle_weapons[idx][0].ammo, 7);
        }
        pose(&mut sim, 301, "litstock.vdf", true);
        sim.vehicles[idx].wheel_blown = [true; 4];
        sim.vehicles[idx].armor = 0.;
        pose(&mut sim, 301, " BUSSTOCK.VDF ", false);
        // The pose can arrive before the stock file is available.
        assert_ne!(sim.vehicles[idx].spec.cdf_file, "peer.cdf");
        assert!(sim.vehicle_weapons[idx].is_empty());
        assert!(sim.try_apply_remote_vdf_by_name(301, "busstock.vdf", &vfs));
        for wreck in [false, true, false] {
            pose(&mut sim, 301, "busstock.vdf", wreck);
            let car = &sim.vehicles[idx];
            assert_eq!(car.spec.vdf_file, "busstock.vdf");
            assert_eq!(car.spec.cdf_file, "bus.cdf");
            assert_eq!(car.spec.weight_lb, 9000.);
            assert_eq!(car.armor, car.spec.max_armor);
            assert_eq!(car.wheel_blown, [false; 4]);
            assert_eq!(sim.vehicle_weapons[idx].len(), 1);
            assert_eq!(sim.vehicle_weapons[idx][0].id, "Light_Machine_Gun");
            assert_eq!(sim.vehicle_weapons[idx][0].ammo, 500);
        }
        // litstock is ambiguous in a pose. Named application is explicit.
        assert!(sim.set_remote_custom_vdf(301, custom, &vfs));
        pose(&mut sim, 301, "litstock.vdf", true);
        pose(&mut sim, 301, "litstock.vdf", false);
        assert_eq!(sim.vehicles[idx].spec.vdf_file, "remote_301.vdf");
        assert!(sim.try_apply_remote_vdf_by_name(301, "litstock.vdf", &vfs));
        // The first iteration checks the live stock switch. Rejoin
        // under both IDs with a delayed synthetic pose from the old build.
        for (id, name) in [
            (301, "litstock.vdf"),
            (301, "remote_301.vdf"),
            (302, "remote_301.vdf"),
        ] {
            let idx = pose(&mut sim, id, name, false);
            assert_eq!(sim.vehicles[idx].spec.vdf_file, "litstock.vdf");
            assert!(sim.vehicle_weapons[idx].is_empty());
            assert!(sim.try_apply_remote_vdf_by_name(id, "litstock.vdf", &vfs));
            assert_eq!(sim.vehicles[idx].spec.cdf_file, "light.cdf");
            assert_eq!(sim.vehicles[idx].armor, sim.vehicles[idx].spec.max_armor);
            assert!(sim.set_remote_custom_vdf(id, custom, &vfs));
            sim.remove_remote_vehicle(id);
            assert!(!sim.remote_vehicle_ids.contains(&id));
            assert!(!sim.vehicles.iter().any(|v| v.id == id));
            assert_eq!(sim.vehicles.len(), sim.vehicle_weapons.len());
            assert_eq!(sim.vehicles.len(), sim.vehicle_specials.len());
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave28_remote_visuals_and_cockpit_eye_alignment() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open vfs");
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena("m10.msa", &msa, mrm, &vfs, Some("litstock.vdf"));

        // M7/R9: remote vehicle visuals & per-ped anim apply and clear cleanly
        sim.upsert_remote_peer_state(
            301,
            "PeerA".to_string(),
            2,
            "busstock.vdf".to_string(),
            None,
            Vec3::new(2050.0, 10.0, 2050.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            true,
            Vec3::new(2052.0, 10.0, 2050.0),
            0.0,
            Vec3::new(4.0, 0.0, 0.0),
            true,
        );
        assert!(
            sim.try_apply_remote_vdf_by_name(301, "busstock.vdf", &vfs),
            "M8: stock VDF lookup should upgrade remote peer spec"
        );
        let rv = sim.vehicles.iter().find(|v| v.id == 301).unwrap();
        assert_eq!(rv.spec.vdf_file, "busstock.vdf");
        assert!(
            rv.spec.half_length > 3.5,
            "bus chassis half_length should exceed muscle fallback"
        );

        sim.set_remote_vehicle_visuals(301, -0.45, 0b111, 0b1010, 5);
        let rv = sim.vehicles.iter().find(|v| v.id == 301).unwrap();
        assert!((rv.steer_angle - (-0.45)).abs() < 1e-5);
        assert!(rv.braking && rv.headlights_on && rv.no2_timer > 0.0);
        assert_eq!(rv.wheel_blown, [false, true, false, true]);
        assert_eq!(
            sim.remote_pedestrians
                .iter()
                .find(|p| p.peer_id == 301)
                .unwrap()
                .anim,
            5
        );

        sim.set_remote_vehicle_visuals(301, f32::NAN, 0, 0, 0);
        let rv = sim.vehicles.iter().find(|v| v.id == 301).unwrap();
        assert_eq!(rv.steer_angle, 0.0);
        assert!(!rv.braking && !rv.headlights_on && rv.no2_timer == 0.0);
        assert_eq!(rv.wheel_blown, [false; 4]);

        // Retail's interior camera sits at H_POV and looks level, so the crosshair is on the
        // horizon when the car is.
        let catalog = WeaponCatalog::load_from_vfs(&vfs);
        for vdf_name in [
            "litstock.vdf",
            "lisstock.vdf",
            "camstock.vdf",
            "busstock.vdf",
        ] {
            let (spec, _, _, _) = load_vehicle_spec_and_loadout(vdf_name, &vfs, &catalog, false);
            assert_eq!(spec.cockpit_eye, spec.pov_local, "{vdf_name}");
            let look = spec.cockpit_look - spec.cockpit_eye;
            assert!(
                look.abs_diff_eq(crate::vehicle::COCKPIT_LOOK, 1e-4),
                "{vdf_name}: {look:?}"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave29_bots_rear_guns_laser_recharge_and_retail_race_checkpoints() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open vfs");

        // B1: m01.msa has 0 bunker driving bots (t14bnk01 / aaebnkr1 skipped)
        let m01_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m01.msa").unwrap())).unwrap();
        let m01_mrm = MrmTerrain::parse(&vfs.read_bytes(&m01_msa.terrain_file).unwrap()).unwrap();
        let m01_sim = SimSession::from_arena_with_mode(
            "m01.msa",
            &m01_msa,
            m01_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            true,
        );
        assert!(
            m01_sim.vehicles.iter().all(|v| {
                !v.spec.vdf_file.to_ascii_lowercase().contains("bnk")
                    && !v.spec.cdf_file.to_ascii_lowercase().contains("bnkr")
            }),
            "m01 must not spawn static bunker emplacements as driving bots"
        );
        // B2: KillFest bots are team 0 and target each other (not just player)
        assert!(
            m01_sim.vehicles.iter().all(|v| v.team == 0),
            "KillFest FFA vehicles should all be team 0"
        );
        if m01_sim.vehicles.len() >= 3 {
            let mut bots_only = m01_sim.vehicles.clone();
            bots_only[0].destroyed = true; // hide player so bot 1 must pick bot 2
            let (goal, allow_fire) = compute_bot_goal(
                &bots_only[1],
                &bots_only,
                &m01_sim.mode_runtime,
                &m01_sim.world,
                false,
            );
            assert!(
                goal.is_some() && allow_fire,
                "KillFest bots must target each other when FFA"
            );
        }

        // B3: CTT bot never targets a trout carried by a teammate
        let m10_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let m10_mrm = MrmTerrain::parse(&vfs.read_bytes(&m10_msa.terrain_file).unwrap()).unwrap();
        let mut ctt_sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &m10_msa,
            m10_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::CaptureTheTrout,
            true,
        );
        if let Some(mate_idx) = ctt_sim
            .vehicles
            .iter()
            .position(|v| !v.is_player && v.team == 1)
        {
            let mate_id = ctt_sim.vehicles[mate_idx].id;
            let mate_pos = ctt_sim.vehicles[mate_idx].position;
            let player_id = ctt_sim.vehicles[0].id;
            if let Some(enemy_trout) = ctt_sim.mode_runtime.trouts.iter_mut().find(|t| t.team != 1)
            {
                enemy_trout.carrier_vehicle_id = Some(player_id);
                enemy_trout.position = ctt_sim.vehicles[0].position;
                enemy_trout.at_home = false;
            }
            let (goal, _) = compute_bot_goal(
                &ctt_sim.vehicles[mate_idx],
                &ctt_sim.vehicles,
                &ctt_sim.mode_runtime,
                &ctt_sim.world,
                false,
            );
            assert_ne!(
                goal,
                Some(ctt_sim.vehicles[0].position),
                "CTT teammate bot {mate_id} at {mate_pos:?} must not chase teammate carrier"
            );
        }

        // W1: rear-mounted gun fires backward (-fwd)
        let mut rear_slot = ctt_sim.vehicle_weapons[0][0].clone();
        rear_slot.mount = "Back1".to_string();
        rear_slot.turreted = false;
        rear_slot.cooldown = 0.0;
        let shooter = ctt_sim.vehicles[0].clone();
        let mut projs = Vec::new();
        let mut haz = Vec::new();
        let mut evs = Vec::new();
        let mut nid = 999u64;
        assert!(fire_weapon_slot(
            &mut rear_slot,
            &shooter,
            None,
            false,
            &ctt_sim.world,
            &mut nid,
            &mut projs,
            &mut haz,
            &mut evs,
        ));
        assert!(
            projs[0].velocity.dot(shooter.forward()) < -10.0,
            "Back1 rear gun must fire rearward (-fwd), vel={:?}, fwd={:?}",
            projs[0].velocity,
            shooter.forward()
        );

        // 0x101a4851 adds 40 * 0.5 units/s to the 200-unit cell.
        let laser_wdf = ctt_sim.catalog.get("glaser").expect("glaser.wdf");
        let mut laser_slot = WeaponSlot::from_wdf(laser_wdf, "Top");
        assert_eq!(laser_slot.max_ammo, 200);
        laser_slot.ammo = 0;
        laser_slot.cooldown = 0.0;
        ctt_sim.vehicle_weapons[0] = vec![laser_slot];
        for _ in 0..800 {
            ctt_sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert_eq!(
            ctt_sim.vehicle_weapons[0][0].ammo, 200,
            "Cutting Laser should recharge a full cell in 10 s"
        );

        // R1: retail a01.msa loads exact 4 CheckPoint1..4 Race checkpoints in order
        let a01_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("a01.msa").unwrap())).unwrap();
        let a01_mrm = MrmTerrain::parse(&vfs.read_bytes(&a01_msa.terrain_file).unwrap()).unwrap();
        let a01_sim = SimSession::from_arena_with_mode(
            "a01.msa",
            &a01_msa,
            a01_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::Race,
            false,
        );
        assert_eq!(
            a01_sim.world.race_checkpoints.len(),
            4,
            "a01.msa should parse 4 retail CheckPoint1..4 path gates"
        );
        let race = a01_sim.mode_runtime.race.as_ref().expect("race runtime");
        assert_eq!(race.checkpoints.len(), 5);
        assert_eq!(race.checkpoints[0], Vec3::new(2800., 35., 1088.));
        assert_eq!(
            race.checkpoints[4],
            Vec3::new(2800.634, 35.883057, 1091.4395)
        );

        // WeaponClass::from_slug round-trips every variant
        for cls in [
            WeaponClass::Slug,
            WeaponClass::Cannon,
            WeaponClass::Rocket,
            WeaponClass::IrMissile,
            WeaponClass::RadarMissile,
            WeaponClass::Flame,
            WeaponClass::KarpoonChip,
            WeaponClass::KarpoonHavik,
            WeaponClass::KarpoonMagma,
            WeaponClass::DropperOil,
            WeaponClass::DropperFire,
            WeaponClass::DropperMine,
            WeaponClass::DropperPaint,
            WeaponClass::DropperSmoke,
            WeaponClass::ContactBumper,
            WeaponClass::ContactCutters,
            WeaponClass::Mortar,
            WeaponClass::Laser,
            WeaponClass::OrbitalUplink,
            WeaponClass::SpecialFlare,
            WeaponClass::SpecialChaff,
            WeaponClass::SpecialNo2,
            WeaponClass::SpecialExtinguisher,
            WeaponClass::SpecialSuccler,
            WeaponClass::Shield,
        ] {
            assert_eq!(WeaponClass::from_slug(cls.slug()), cls);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave30_zero_engine_braking_and_kill_condition_limit() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open vfs");
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );

        // P1: coasting off-throttle on level ground slows gently via drag+rolling only (no engine braking)
        let fwd = sim.vehicles[0].forward();
        sim.vehicles[0].velocity = fwd * 30.0;
        sim.vehicles[0].speed_mps = 30.0;
        sim.vehicles[0].rpm = 5200.0;
        for _ in 0..80 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(
            sim.vehicles[0].speed_mps > 22.0,
            "without retail engine braking, 1s coast from 30 m/s should stay > 22 m/s, got {:.2}",
            sim.vehicles[0].speed_mps
        );

        // M1: 5-kill condition limit ends KillFest match cleanly
        sim.set_condition_limit(5);
        sim.mode_runtime.scores[0].kills = 5;
        sim.mode_runtime.scores[0].score = 5;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.mode_runtime.match_over,
            "reaching 5 kills with condition_limit=5 must end the KillFest match"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave31_collision_20mps_shield_flash_and_mp_mode_preservation() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open vfs");

        // P1 (0x101cffc1): 15 m/s car-vs-car impact deals 0 damage; 25 m/s deals damage
        let mut a = VehicleState::spawn(
            1,
            1,
            "A",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(100.0, 1.0, 100.0),
            Quat::IDENTITY,
        );
        let mut b = VehicleState::spawn(
            2,
            2,
            "B",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(100.0, 1.0, 103.5),
            Quat::IDENTITY,
        );
        let hp0 = a.armor + a.internal;
        a.velocity = Vec3::new(0.0, 0.0, 12.0);
        b.velocity = Vec3::ZERO;
        let _ = resolve_vehicle_pair(&mut a, &mut b);
        assert!(
            ((a.armor + a.internal) - hp0).abs() < 1e-3,
            "low-speed (<=20 m/s effective) car-vs-car hit must deal 0 damage"
        );

        let mut a2 = VehicleState::spawn(
            1,
            1,
            "A",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(100.0, 1.0, 100.0),
            Quat::IDENTITY,
        );
        let mut b2 = VehicleState::spawn(
            2,
            2,
            "B",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(100.0, 1.0, 103.5),
            Quat::IDENTITY,
        );
        a2.velocity = Vec3::new(0.0, 0.0, 35.0);
        b2.velocity = Vec3::new(0.0, 0.0, -5.0);
        let _ = resolve_vehicle_pair(&mut a2, &mut b2);
        assert!(
            (a2.armor + a2.internal) < hp0,
            "high-speed (>20 m/s effective) car-vs-car hit must deal damage"
        );

        // S1: equipped shield flashes to 2.5s on block and decays over dt
        let mut sim_m10 = {
            let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
            let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
            SimSession::from_arena_with_mode(
                "m10.msa",
                &msa,
                mrm,
                &vfs,
                Some("litstock.vdf"),
                GameMode::KillFest,
                true,
            )
        };
        sim_m10.vehicles[0].spec.shields.fire_shield = true;
        sim_m10.vehicles[0].spec.equipped_shield_ids = vec![4];
        let mut evs = Vec::new();
        weapons::apply_weapon_status_effect(
            WeaponClass::Flame,
            false,
            &mut sim_m10.vehicles[0],
            &mut evs,
        );
        assert!(
            (sim_m10.vehicles[0].shield_flash_timers[4] - 2.5).abs() < 1e-4,
            "blocked flame hit must set Flame shield flash timer to 2.5s"
        );
        let snap0 = sim_m10.hud_snapshot();
        assert_eq!(snap0.equipped_shields.len(), 1);
        assert!((snap0.equipped_shields[0].1 - 1.0).abs() < 1e-3);

        // M1 & M2: requesting CTT on a no-trout map preserves requested_mode=CTT, and match options survive set_game_mode
        let a01_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("a01.msa").unwrap())).unwrap();
        let a01_mrm = MrmTerrain::parse(&vfs.read_bytes(&a01_msa.terrain_file).unwrap()).unwrap();
        let mut a01_sim = SimSession::from_arena_with_mode(
            "a01.msa",
            &a01_msa,
            a01_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            true,
        );
        a01_sim.set_match_options(10, 45);
        a01_sim.set_condition_limit(7);
        a01_sim.set_game_mode(GameMode::CaptureTheTrout);
        assert_eq!(
            a01_sim.requested_mode,
            GameMode::CaptureTheTrout,
            "M1: requested_mode must stay CTT even when current arena lacks trout zones"
        );
        assert!(
            (a01_sim.mode_runtime.time_limit_sec - 600.0).abs() < 1e-3,
            "M2: time limit must survive set_game_mode"
        );
        assert_eq!(a01_sim.mode_runtime.condition_limit, 7);

        // M7: joining MP strips solo AI bots cleanly
        assert!(sim_m10.vehicles.len() > 1);
        sim_m10.set_local_peer_id(Some(105));
        assert_eq!(
            sim_m10.vehicles.len(),
            1,
            "M7: set_local_peer_id must strip solo bots on same-arena join"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave32_transmission_caps_switches_parked_cars_and_headshot_curve() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open vfs");

        // T1 & A1: damaged transmission caps gears [4,4,2,1,0] and emits TransmissionGrind on shift
        let m10_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let m10_mrm = MrmTerrain::parse(&vfs.read_bytes(&m10_msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &m10_msa,
            m10_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );
        // Tier 3 (0.75) caps at 1st gear even at high speed
        sim.vehicles[0].internal_damage.transmission = 0.75;
        let fwd = sim.vehicles[0].forward();
        sim.vehicles[0].velocity = fwd * 35.0;
        sim.vehicles[0].speed_mps = 35.0;
        let drive = PlayerCommand {
            vehicle: VehicleInput {
                throttle: 1.0,
                ..Default::default()
            },
            ..Default::default()
        };
        sim.step(FIXED_DT, &drive);
        assert_eq!(
            sim.vehicles[0].gear, 1,
            "T1: TRANSMIS tier 3 must cap forward gear at 1st"
        );
        // Tier 4 (1.0) locks forward drive in neutral (gear 0, no drive acceleration)
        sim.vehicles[0].internal_damage.transmission = 1.0;
        sim.vehicles[0].velocity = Vec3::ZERO;
        sim.vehicles[0].speed_mps = 0.0;
        let mut saw_grind = false;
        for _ in 0..40 {
            let evs = sim.step(FIXED_DT, &drive);
            if evs
                .iter()
                .any(|e| matches!(e, SimEvent::TransmissionGrind { .. }))
            {
                saw_grind = true;
            }
        }
        assert_eq!(
            sim.vehicles[0].gear, 0,
            "T1: TRANSMIS tier 4 must lock forward drive in neutral (0)"
        );
        assert!(
            sim.vehicles[0].speed_mps < 0.5,
            "T1: neutral damaged transmission must produce no forward drive, got {:.2}",
            sim.vehicles[0].speed_mps
        );
        assert!(
            saw_grind,
            "A1: damaged transmission gear change must emit TransmissionGrind (trnsdmg.wav)"
        );

        // W1 & W2: Switch_Object requires [X] press (not proximity) and stale ped pos does not hold gate
        let m04_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m04.msa").unwrap())).unwrap();
        let m04_mrm = MrmTerrain::parse(&vfs.read_bytes(&m04_msa.terrain_file).unwrap()).unwrap();
        let mut m04 = SimSession::from_arena_with_mode(
            "m04.msa",
            &m04_msa,
            m04_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );
        if let Some(sw) = m04.world.switches.first().cloned() {
            // S1 (DLL 0x1009a4a0): driver inside car cannot flip a switch; on-foot ped within 2 m facing switch can
            m04.vehicles[0].position = sw.position + Vec3::new(1.0, 0.0, 0.0);
            let passive_evs = m04.step(FIXED_DT, &PlayerCommand::default());
            assert!(
                !passive_evs
                    .iter()
                    .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == &sw.sound)),
                "W1: walking/driving near switch must NOT fire switch without [X]"
            );
            let press_x = PlayerCommand {
                toggle_exit_enter: true,
                ..Default::default()
            };
            let car_x_evs = m04.step(FIXED_DT, &press_x);
            assert!(
                !car_x_evs
                    .iter()
                    .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == &sw.sound)),
                "S1: pressing [X] while inside vehicle must exit vehicle, NOT flip switch"
            );
            assert_eq!(m04.player_control, ControlMode::OnFoot);
            // Move parked car out of enter range so pressing [X] while facing away doesn't re-enter it
            m04.vehicles[0].position = sw.position + Vec3::new(30.0, 0.0, 0.0);
            for _ in 1..40 {
                m04.step(FIXED_DT, &Default::default());
            }
            // Position ped 1.2 m away facing AWAY -> must not flip
            m04.pedestrian.position = sw.position + sw.forward * 1.2;
            m04.pedestrian.yaw = sw.forward.x.atan2(sw.forward.z);
            let away_evs = m04.step(FIXED_DT, &press_x);
            assert!(
                !away_evs
                    .iter()
                    .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == &sw.sound)),
                "S1: on-foot ped facing away from switch must NOT flip it"
            );
            // Turn ped to face the switch within 2 m -> MUST flip
            m04.pedestrian.yaw += std::f32::consts::PI;
            for _ in 1..16 {
                let events = m04.step(FIXED_DT, &press_x);
                assert!(
                    !events
                        .iter()
                        .any(|e| matches!(e, SimEvent::GateSound { .. }))
                );
            }
            let face_evs = m04.step(FIXED_DT, &press_x);
            assert!(
                face_evs
                    .iter()
                    .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == &sw.sound)),
                "S1: on-foot ped within 2 m facing switch pressing [X] must activate it"
            );
        }
        if let Some(gate) = m04.world.gates.first().cloned() {
            // Put stale pedestrian pos right on the gate while player is InVehicle far away
            m04.player_control = ControlMode::InVehicle(m04.vehicles[0].id);
            m04.pedestrian.position = gate.position;
            m04.vehicles[0].position = gate.position + Vec3::new(200.0, 0.0, 0.0);
            m04.world.gates[0].hold_timer = None;
            m04.world.gates[0].is_open_state = false;
            m04.step(FIXED_DT, &PlayerCommand::default());
            assert_eq!(
                m04.world.gates[0].hold_timer, None,
                "W2: stale pedestrian position while InVehicle must not hold gate open"
            );
        }

        // W3: m02 spawns 9 unoccupied parked golf carts PLUS arena roster bots
        let m02_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m02.msa").unwrap())).unwrap();
        let m02_mrm = MrmTerrain::parse(&vfs.read_bytes(&m02_msa.terrain_file).unwrap()).unwrap();
        let m02 = SimSession::from_arena_with_mode(
            "m02.msa",
            &m02_msa,
            m02_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::CaptureTheTrout,
            true,
        );
        let empty_cars = m02.vehicles.iter().filter(|v| !v.occupied).count();
        let driven_bots = m02
            .vehicles
            .iter()
            .filter(|v| v.occupied && !v.is_player)
            .count();
        assert_eq!(
            empty_cars, 9,
            "W3: m02 must spawn 9 unoccupied Driver:None golf carts"
        );
        assert!(
            driven_bots >= 3,
            "W3: m02 must still spawn roster AI bots when placed cars are unoccupied, got {driven_bots}"
        );

        // Headshot chance is 0% at full armor and 10..25% once unarmored.
        let mut target = sim.vehicles[0].clone();
        target.armor = target.spec.max_armor;
        target.internal = target.spec.max_internal;
        assert_eq!(weapons::handgun_headshot_chance(&target), 0.0);
        target.armor = 0.0;
        target.internal = 1.0;
        let p_low = weapons::handgun_headshot_chance(&target);
        assert!(
            (0.10..=0.25).contains(&p_low),
            "P2: unarmored .45 headshot chance must be in 0.10..=0.25, got {p_low}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave33_skid_latch_slope_landing_laser_beam_and_ai_controls() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m05.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m05.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );

        // Settle player car on flat ground
        let p0 = sim.vehicles[0].position;
        let gy = sim.world.sample_ground(p0 + Vec3::Y * 4.0).height;
        sim.vehicles[0].position = Vec3::new(p0.x, gy + 0.15, p0.z);
        sim.vehicles[0].rotation = Quat::IDENTITY;
        sim.vehicles[0].angular_velocity = Vec3::ZERO;
        for _ in 0..40 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }

        // K1: > 5 m/s lateral slip latches all 4 grounded wheels; 4 m/s lateral does not
        sim.vehicles[0].wheel_skidding = [false; 4];
        sim.vehicles[0].velocity = Vec3::new(4.0, 0.0, 0.0);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            !sim.vehicles[0].wheel_skidding.iter().any(|&s| s),
            "K1: 4 m/s lateral velocity must NOT latch tyre skid: {:?}",
            sim.vehicles[0].wheel_skidding
        );

        sim.vehicles[0].wheel_skidding = [false; 4];
        sim.vehicles[0].velocity = Vec3::new(6.5, 0.0, 0.0);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.vehicles[0].wheel_skidding.iter().all(|&s| s),
            "K1: 6.5 m/s lateral velocity must latch all 4 wheels: {:?}",
            sim.vehicles[0].wheel_skidding
        );

        // K2: light braking with slight side slip must NOT latch; handbrake release recovers
        sim.vehicles[0].wheel_skidding = [false; 4];
        sim.vehicles[0].velocity = Vec3::new(1.5, 0.0, 8.0);
        let light_brake = PlayerCommand {
            vehicle: VehicleInput {
                brake: 0.2,
                ..Default::default()
            },
            ..Default::default()
        };
        sim.step(FIXED_DT, &light_brake);
        assert!(
            !sim.vehicles[0].wheel_skidding.iter().any(|&s| s),
            "K2: light braking with slight slip must NOT trigger friction-circle skid latch: {:?}",
            sim.vehicles[0].wheel_skidding
        );

        let hb_cmd = PlayerCommand {
            vehicle: VehicleInput {
                handbrake: true,
                ..Default::default()
            },
            ..Default::default()
        };
        sim.vehicles[0].velocity = Vec3::new(0.0, 0.0, 4.0);
        sim.step(FIXED_DT, &hb_cmd);
        assert!(
            sim.vehicles[0].wheel_skidding[2] && sim.vehicles[0].wheel_skidding[3],
            "K2: handbrake must latch rear wheels"
        );
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            !sim.vehicles[0].wheel_skidding.iter().any(|&s| s),
            "K2: releasing handbrake at low lateral slip must release rear skid latch: {:?}",
            sim.vehicles[0].wheel_skidding
        );

        // V2: Cutting Laser resolves as a persistent hitscan beam ending at the target vehicle
        // and deals exact 60 dmg per 12.5 ms tick (4800/s)
        let mut target_v = sim.vehicles[0].clone();
        target_v.id = 99;
        target_v.is_player = false;
        let t_xz = sim.vehicles[0].position + Vec3::new(0.0, 0.0, 14.0);
        let t_gy = sim.world.sample_ground(t_xz + Vec3::Y * 4.0).height;
        target_v.position = Vec3::new(t_xz.x, t_gy + 0.05, t_xz.z);
        target_v.armor = 10000.0;
        target_v.internal = 10000.0;
        target_v.spec.shields = crate::vehicle::ShieldFlags::default();
        let target_idx = sim.vehicles.len();
        sim.vehicles.push(target_v);
        sim.vehicle_weapons.push(Vec::new());
        sim.vehicle_specials.push(Vec::new());
        sim.target_lock.targeted_vehicle_id = Some(99);

        let laser_wdf = sim
            .catalog
            .by_id
            .get("glaser")
            .expect("glaser.wdf must exist")
            .clone();
        let laser_slot = WeaponSlot::from_wdf(&laser_wdf, "Top1");
        sim.vehicle_weapons[0] = vec![laser_slot];
        sim.selected_weapon = 0;
        sim.vehicles[0].rotation = Quat::IDENTITY;
        sim.vehicles[0].velocity = Vec3::ZERO;
        sim.vehicles[0].angular_velocity = Vec3::ZERO;

        let armor_before = sim.vehicles[target_idx].armor;
        let fire_cmd = PlayerCommand {
            vehicle: VehicleInput {
                fire: true,
                ..Default::default()
            },
            ..Default::default()
        };
        sim.step(FIXED_DT, &fire_cmd);
        assert!(
            sim.projectiles.is_empty(),
            "V2: Cutting Laser must not remain as a flying bolt projectile"
        );
        assert_eq!(
            sim.active_laser_beams.len(),
            1,
            "V2: Cutting Laser must spawn a persistent ActiveLaserBeam"
        );
        let beam = &sim.active_laser_beams[0];
        assert!(
            beam.hit_something,
            "V2: laser beam should report hitting the target"
        );
        let beam_len = beam.origin.distance(beam.end_point);
        assert!(
            beam_len > 8.0 && beam_len < 16.0,
            "V2: laser beam must terminate at target (~12-14m), got {beam_len:.1}m"
        );
        let dmg_dealt = armor_before - sim.vehicles[target_idx].armor;
        assert!(
            (dmg_dealt - 60.0).abs() < 1.0,
            "V2: Cutting Laser tick must deal 60 dmg (4800/s), got {dmg_dealt:.1} (target_idx={target_idx}, n_veh={}, beam={beam:?}, p0={:?}, tgt={:?})",
            sim.vehicles.len(),
            sim.vehicles[0].position,
            sim.vehicles[target_idx].position
        );

        // J1: flat high-vertical-speed landing (> 20 m/s into normal) deals exact (c-20)*c*5 damage
        sim.vehicles[0].armor = sim.vehicles[0].spec.max_armor;
        sim.vehicles[0].internal = sim.vehicles[0].spec.max_internal;
        sim.vehicles[0].grounded = false;
        sim.vehicles[0].prev_wheel_comp = [0.0; 4];
        sim.vehicles[0].air_peak_y = gy + 10.0; // < 30 m non-fatal drop
        sim.vehicles[0].position = Vec3::new(p0.x, gy + 0.04, p0.z);
        sim.vehicles[0].velocity = Vec3::new(0.0, -25.0, 0.0);
        let armor_pre_land = sim.vehicles[0].armor;
        sim.step(FIXED_DT, &PlayerCommand::default());
        // The first probe compresses the springs within their travel. Damage
        // starts on the following step, when the suspension bottoms out.
        assert_eq!(sim.vehicles[0].armor, armor_pre_land);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.vehicles[0].armor < armor_pre_land - 200.0,
            "J1: flat -25 m/s vertical landing must deal landing impact damage"
        );

        // Wave 33A: Instant Action AI skill + solo bot count control
        sim.set_ai_skill(AiSkill::Hard);
        assert_eq!(sim.ai_skill, AiSkill::Hard);
        sim.set_solo_bot_count(0, &vfs);
        let ai_after_zero = sim
            .vehicles
            .iter()
            .filter(|v| !v.is_player && v.occupied)
            .count();
        assert_eq!(
            ai_after_zero, 0,
            "set_solo_bot_count(0) must remove all solo AI bots"
        );
        sim.set_solo_bot_count(3, &vfs);
        let ai_after_three = sim
            .vehicles
            .iter()
            .filter(|v| !v.is_player && v.occupied)
            .count();
        assert_eq!(
            ai_after_three, 3,
            "set_solo_bot_count(3) must spawn 3 solo AI bots"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave34_fire_oil_droppers_blasts_death_chain_and_audio() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m05.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m05.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );

        let p0 = sim.vehicles[0].position;
        let gy = sim.world.sample_ground(p0 + Vec3::Y * 4.0).height;
        sim.vehicles[0].position = Vec3::new(p0.x, gy + 0.08, p0.z);
        sim.vehicles[0].rotation = Quat::IDENTITY;
        sim.vehicles[0].velocity = Vec3::ZERO;
        sim.vehicles[0].angular_velocity = Vec3::ZERO;
        sim.vehicles[0].spec.shields = crate::vehicle::ShieldFlags::default();

        // F1: Fire burns at 900/s for 7.0 s = 6300 total (and 0.2x = 1260 self-inflicted)
        let mut evs = Vec::new();
        weapons::ignite_vehicle(&mut sim.vehicles[0], false, false, &mut evs);
        assert!((sim.vehicles[0].threats.fire_timer - 7.0).abs() < 1e-4);
        let armor0 = sim.vehicles[0].armor;
        let ticks_7s = (7.0 / FIXED_DT).round() as usize;
        for _ in 0..ticks_7s {
            let _ = step_vehicle(
                &mut sim.vehicles[0],
                VehicleInput::default(),
                &sim.world,
                FIXED_DT,
            );
        }
        let burned = armor0 - sim.vehicles[0].armor;
        assert!(
            (burned - 6300.0).abs() < 30.0,
            "F1: 7 s burn must deal ~6300 dmg (900/s), got {burned:.1}"
        );

        // Repeated f32 subtractions leave about 35 us after 560
        // ticks. Expire the first status before testing a new attacker.
        assert!(sim.vehicles[0].threats.fire_timer > 0.);
        step_vehicle(
            &mut sim.vehicles[0],
            VehicleInput::default(),
            &sim.world,
            FIXED_DT,
        );
        assert_eq!(sim.vehicles[0].threats.fire_timer, 0.);
        sim.vehicles[0].armor = sim.vehicles[0].spec.max_armor;
        sim.vehicles[0].script_controlled = true;
        weapons::ignite_vehicle(&mut sim.vehicles[0], true, false, &mut evs);
        let armor_self = sim.vehicles[0].armor;
        for _ in 0..ticks_7s {
            let _ = step_vehicle(
                &mut sim.vehicles[0],
                VehicleInput::default(),
                &sim.world,
                FIXED_DT,
            );
        }
        let burned_self = armor_self - sim.vehicles[0].armor;
        assert!(
            (burned_self - 1260.0).abs() < 20.0,
            "F1: self-inflicted 7 s burn must deal ~1260 dmg (0.2x), got {burned_self:.1}"
        );

        // D1 & O1: Oil dropper has 14 s continuous tank (560 units @ 40/s), 1.5 m point hit
        // (1.4 m hits and sets 4.5 s rear-only oil timer; 1.6 m misses)
        let oil_wdf = sim
            .catalog
            .by_id
            .get("gdoil")
            .expect("gdoil.wdf must exist")
            .clone();
        let oil_slot = WeaponSlot::from_wdf(&oil_wdf, "Back1");
        assert_eq!(oil_slot.max_ammo, 560);
        assert_eq!(oil_slot.fire_rate, 0.25);

        sim.vehicles[0].threats.oil_slick_timer = 0.0;
        sim.hazards.clear();
        sim.hazards.push(Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id: 7001,
            owner_vehicle_id: 999,
            kind: HazardKind::OilSlick,
            position: sim.vehicles[0].position + Vec3::new(1.6, 0.0, 0.0),
            radius: 1.5,
            damage: 0.0,
            remaining_life: 15.0,
            arm_delay: 0.0,
            cosmetic: false,
        });
        step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.active_laser_beams,
            &mut evs,
        );
        assert_eq!(
            sim.vehicles[0].threats.oil_slick_timer, 0.0,
            "D1: oil trail point at 1.6 m must NOT trigger (radius 1.5 m)"
        );
        sim.hazards[0].position = sim.vehicles[0].position + Vec3::new(1.4, 0.0, 0.0);
        step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.active_laser_beams,
            &mut evs,
        );
        assert!(
            (sim.vehicles[0].threats.oil_slick_timer - 4.5).abs() < 1e-4,
            "D1/O1: oil trail point at 1.4 m must set 4.5 s oil timer, got {}",
            sim.vehicles[0].threats.oil_slick_timer
        );

        // X1 & X2: Mortar 17.5 m blast hits a vehicle at 17 m (and knocks it back per X4);
        // Cannon has 0.0 m splash so a 2.5 m near-miss deals zero damage.
        let mut neighbour = sim.vehicles[0].clone();
        neighbour.id = 88;
        neighbour.is_player = false;
        neighbour.position = sim.vehicles[0].position + Vec3::new(17.0, 0.0, 0.0);
        neighbour.velocity = Vec3::ZERO;
        neighbour.armor = 10000.0;
        neighbour.internal = 10000.0;
        let n_idx = sim.vehicles.len();
        sim.vehicles.push(neighbour);
        sim.vehicle_weapons.push(Vec::new());
        sim.vehicle_specials.push(Vec::new());

        let mortar_wdf = sim
            .catalog
            .by_id
            .get("gmortar")
            .expect("gmortar.wdf must exist")
            .clone();
        let mut mortar_slot = WeaponSlot::from_wdf(&mortar_wdf, "Top1");
        let mut nid = 8000u64;
        assert!(fire_weapon_slot(
            &mut mortar_slot,
            &sim.vehicles[0],
            None,
            false,
            &sim.world,
            &mut nid,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut evs,
        ));
        let mortar_p = sim.projectiles.pop().unwrap();
        assert!(
            (mortar_p.splash_radius - 17.5).abs() < 0.1,
            "X1: mortar blast radius must be 17.5 m (0.0025 * 7000), got {}",
            mortar_p.splash_radius
        );

        // Detonate mortar right at vehicles[0] position (17.0 m from neighbour)
        sim.projectiles.push(Projectile {
            position: sim.vehicles[0].position + Vec3::new(0.0, 0.1, 0.0),
            velocity: Vec3::new(0.0, -50.0, 0.0),
            ..mortar_p
        });
        let n_armor_before = sim.vehicles[n_idx].armor;
        step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut sim.vehicles,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut sim.active_laser_beams,
            &mut evs,
        );
        assert!(
            sim.vehicles[n_idx].armor < n_armor_before,
            "X1: mortar blast at 17 m must damage neighbour inside 17.5 m radius"
        );
        assert!(
            sim.vehicles[n_idx].velocity.x > 0.05 && sim.vehicles[n_idx].velocity.y > 0.0,
            "X4: explosion must push neighbour away and upward: {:?}",
            sim.vehicles[n_idx].velocity
        );

        let cannon_wdf = sim
            .catalog
            .by_id
            .get("gccannon")
            .expect("gccannon.wdf must exist")
            .clone();
        let mut cannon_slot = WeaponSlot::from_wdf(&cannon_wdf, "Top1");
        assert!(fire_weapon_slot(
            &mut cannon_slot,
            &sim.vehicles[0],
            None,
            false,
            &sim.world,
            &mut nid,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut evs,
        ));
        let cannon_p = sim.projectiles.pop().unwrap();
        assert_eq!(
            cannon_p.splash_radius, 0.0,
            "X2: Cannon must have 0.0 m splash (direct hit only)"
        );

        // X3: Vehicle death explosion (7.5 m, 2500 dmg) damages nearby vehicle and chains safely
        let mut chain_car = sim.vehicles[0].clone();
        chain_car.id = 89;
        chain_car.is_player = false;
        chain_car.position = sim.vehicles[n_idx].position + Vec3::new(3.0, 0.0, 0.0);
        chain_car.armor = 0.0;
        chain_car.internal = 100.0; // will die from the first death blast and trigger a chain blast!
        let c_idx = sim.vehicles.len();
        sim.vehicles.push(chain_car);
        sim.vehicle_weapons.push(Vec::new());
        sim.vehicle_specials.push(Vec::new());

        sim.vehicles[n_idx].armor = 10000.0;
        sim.vehicles[n_idx].internal = 10000.0;
        sim.vehicles[n_idx].destroyed = false;
        let n_armor_pre_death = sim.vehicles[n_idx].armor;
        evs.clear();
        weapons::trigger_vehicle_death_blast(
            sim.vehicles[n_idx].position + Vec3::new(3.0, 0.0, 0.0),
            Some(1),
            &mut sim.vehicles,
            &mut evs,
        );
        assert!(
            sim.vehicles[c_idx].destroyed,
            "X3: nearby low-HP car must be destroyed by death blast"
        );
        assert!(
            sim.vehicles[n_idx].armor < n_armor_pre_death - 1000.0,
            "X3: vehicle death blast must damage neighbour within 7.5 m"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave35_magma_surge_firex_delay_decoy_detonate_and_team_killfest() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            true,
        );

        // S1: Surge Shield blocks HaVIK only — MaGMA Karpoon still attaches!
        let mut evs = Vec::new();
        sim.vehicles[0].spec.shields.surge_shield = true;
        sim.vehicles[0].threats.stall_timer = 0.0;
        sim.vehicles[0].threats.magma_beacon_timer = 0.0;
        weapons::apply_weapon_status_effect(
            WeaponClass::KarpoonHavik,
            false,
            &mut sim.vehicles[0],
            &mut evs,
        );
        assert_eq!(
            sim.vehicles[0].threats.stall_timer, 0.0,
            "S1: Surge Shield must block HaVIK stall"
        );
        weapons::apply_weapon_status_effect(
            WeaponClass::KarpoonMagma,
            false,
            &mut sim.vehicles[0],
            &mut evs,
        );
        assert!(
            sim.vehicles[0].threats.magma_beacon_timer == 8.0,
            "S1: Surge Shield must NOT block MaGMA beacon attachment"
        );

        // S3: Fire-X extinguishes active burn after 0.5 s delay (not instantly at 0.2 s)
        sim.vehicles[0].spec.shields.fire_shield = false;
        sim.vehicles[0].threats.fire_timer = 7.0;
        sim.vehicles[0].threats.fire_x_timer = 0.5;
        for _ in 0..16 {
            // 0.20 s
            let _ = step_vehicle(
                &mut sim.vehicles[0],
                VehicleInput::default(),
                &sim.world,
                FIXED_DT,
            );
        }
        assert!(
            sim.vehicles[0].threats.fire_timer > 0.0,
            "S3: Fire-X must still be burning at 0.2 s (< 0.5 s delay)"
        );
        for _ in 0..32 {
            // +0.40 s -> 0.60 s total
            let _ = step_vehicle(
                &mut sim.vehicles[0],
                VehicleInput::default(),
                &sim.world,
                FIXED_DT,
            );
        }
        assert_eq!(
            sim.vehicles[0].threats.fire_timer, 0.0,
            "S3: Fire-X must extinguish fire once 0.5 s expires"
        );

        // S2: IR missile pulled within 8 m of a flare decoy detonates cleanly without damaging car at range
        sim.decoys.clear();
        sim.projectiles.clear();
        let decoy_pos = sim.vehicles[0].position + Vec3::new(0.0, 20.0, 60.0);
        sim.decoys.push(CountermeasureDecoy::launch(
            decoy_pos,
            Vec3::ZERO,
            true,
            &mut sim.effects_rng,
        ));
        sim.projectiles.push(Projectile {
            id: 9001,
            owner_vehicle_id: 99,
            class: WeaponClass::IrMissile,
            position: decoy_pos + Vec3::new(5.0, 0.0, 0.0), // 5 m < 8 m
            velocity: Vec3::new(-60.0, 0.0, 0.0),
            max_speed: 100.0,
            damage: 7500.0,
            splash_radius: 18.75,
            remaining_life: 5.0,
            target_vehicle_id: Some(sim.vehicles[0].id),
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        let armor_before_decoy = sim.vehicles[0].armor;
        let decoy_evs = sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            sim.projectiles.is_empty(),
            "S2: missile within 8 m of matching decoy must detonate and be removed"
        );
        assert!(
            decoy_evs
                .iter()
                .any(|e| matches!(e, SimEvent::Explosion { .. })),
            "S2: decoy detonation must emit Explosion event"
        );
        assert_eq!(
            sim.vehicles[0].armor, armor_before_decoy,
            "S2: car 60 m away must not take damage from decoy-detonated missile"
        );

        // M1: 2-4 Team Kill Fest sums team kills, subtracts -1 on friendly kill, and wins at condition_limit
        sim.set_condition_limit(2);
        sim.set_team_count(2);
        assert_eq!(sim.mode_runtime.team_count, 2);
        let p_id = sim.vehicles[0].id;
        let enemy_id = sim
            .vehicles
            .iter()
            .find(|v| v.team == 2)
            .expect("team 2 bot exists")
            .id;
        let ally_id = sim
            .vehicles
            .iter()
            .find(|v| v.id != p_id && v.team == 1)
            .map(|v| v.id);
        let vehicles_snap = sim.vehicles.clone();
        sim.mode_runtime
            .record_kill(enemy_id, Some(p_id), &vehicles_snap, None, &mut evs);
        assert_eq!(sim.mode_runtime.team_scores[1], 1);
        if let Some(aid) = ally_id {
            sim.mode_runtime
                .record_kill(aid, Some(p_id), &vehicles_snap, None, &mut evs);
            assert_eq!(
                sim.mode_runtime.team_scores[1], 0,
                "M1: friendly kill must subtract 1 from team score"
            );
            sim.mode_runtime
                .record_kill(enemy_id, Some(p_id), &vehicles_snap, None, &mut evs);
        }
        sim.mode_runtime
            .record_kill(enemy_id, Some(p_id), &vehicles_snap, None, &mut evs);
        assert_eq!(sim.mode_runtime.team_scores[1], 2);
        sim.mode_runtime
            .step(FIXED_DT, &sim.world, &mut sim.vehicles, &mut evs);
        assert!(
            sim.mode_runtime.match_over,
            "M1: Team Kill Fest must end when team score reaches condition_limit"
        );
        assert!(
            sim.mode_runtime.status_banner.contains("Blue team has won"),
            "M1: Team Kill Fest victory banner must name winning team, got: {}",
            sim.mode_runtime.status_banner
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave36_mp_single_death_count_hazard_parity_and_ffa_team_zero() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );
        sim.set_local_peer_id(Some(101));
        sim.set_local_team(0);
        assert_eq!(
            sim.vehicles[0].team, 0,
            "N2: set_local_team(0) must keep FFA team 0 instead of clamping to Blue (1)"
        );

        // N1: dying locally records 1 death; echoed peer_killed for own peer_id (101) must NOT double-count
        let p_id = sim.vehicles[0].id;
        let vehicles_snap = sim.vehicles.clone();
        let mut evs = Vec::new();
        sim.mode_runtime
            .record_kill(p_id, Some(202), &vehicles_snap, None, &mut evs);
        sim.record_remote_kill(101, Some(202));
        let self_row = sim
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == p_id)
            .expect("self score row");
        assert_eq!(
            self_row.deaths, 1,
            "N1: echoed peer_killed for self must NOT double-count death"
        );

        // N1 (shadow): remote vehicle shadow death in step() must not count; peer_killed counts once
        sim.upsert_remote_peer_state(
            202,
            "Rival".to_string(),
            0,
            "litstock.vdf".to_string(),
            None,
            sim.vehicles[0].position + Vec3::new(0.0, 0.0, 15.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::ZERO,
            0.0,
            Vec3::ZERO,
            true,
        );
        if let Some(rv) = sim.vehicles.iter_mut().find(|v| v.id == 202) {
            rv.armor = 0.0;
            rv.internal = 10.0;
        }
        sim.events.push(SimEvent::VehicleDestroyed {
            target_id: 202,
            attacker_id: Some(p_id),
            position: Vec3::ZERO,
            message: "shadow died".to_string(),
            on_foot: false,
        });
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(
            sim.mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == p_id)
                .unwrap()
                .kills,
            0,
            "N1: local shadow VehicleDestroyed must NOT increment kills before authoritative peer_killed"
        );
        sim.record_remote_kill(202, Some(101));
        assert_eq!(
            sim.mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == p_id)
                .unwrap()
                .kills,
            1,
            "N1: authoritative peer_killed for remote peer must record exactly 1 kill"
        );

        // N3 & N5: remote fire/oil trail uses 15 s life, 1.5 m radius, 120-node cap, and honors ttl_override
        sim.hazards.clear();
        sim.spawn_remote_hazard(
            202,
            HazardKind::FirePatch,
            sim.vehicles[0].position,
            1.5,
            2500.0,
        );
        assert!((sim.hazards[0].remaining_life - 15.0).abs() < 1e-4);
        assert!((sim.hazards[0].radius - 1.5).abs() < 1e-4);
        sim.spawn_remote_hazard_with_ttl(
            202,
            HazardKind::ProximityMine,
            sim.vehicles[0].position + Vec3::new(10.0, 0.0, 0.0),
            3.6,
            7500.0,
            Some(9.25),
        );
        assert!((sim.hazards[1].remaining_life - 9.25).abs() < 1e-4);
        assert_eq!(sim.hazards[1].arm_delay, 0.0);
        for k in 0..130 {
            sim.spawn_remote_hazard(
                202,
                HazardKind::OilSlick,
                sim.vehicles[0].position + Vec3::new(k as f32 * 2.0, 0.0, 0.0),
                1.5,
                0.0,
            );
        }
        let trail_count = sim
            .hazards
            .iter()
            .filter(|h| matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch))
            .count();
        assert!(
            trail_count <= 120,
            "N3: remote trail hazards must share 120-node cap, got {trail_count}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave37_m12_ctf_team_spawns_ped_combat_45_and_weapons() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();

        // A1: m12.msa has one trout zone for Team 1 AND one for Team 2 (trusting placement.team first)
        let m12_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m12.msa").unwrap())).unwrap();
        let m12_mrm = MrmTerrain::parse(&vfs.read_bytes(&m12_msa.terrain_file).unwrap()).unwrap();
        let m12_world = SimWorld::from_arena("m12.msa", &m12_msa, m12_mrm, &vfs);
        let t1_zones = m12_world.trout_zones.iter().filter(|z| z.team == 1).count();
        let t2_zones = m12_world.trout_zones.iter().filter(|z| z.team == 2).count();
        assert_eq!(t1_zones, 1, "A1: m12 must have 1 Team 1 trout zone");
        assert_eq!(t2_zones, 1, "A1: m12 must have 1 Team 2 trout zone");

        // A2: m01 CTT initial spawn AND manual respawn both pick a Team 1 spawn point (not Team 2)
        let m01_msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m01.msa").unwrap())).unwrap();
        let m01_mrm = MrmTerrain::parse(&vfs.read_bytes(&m01_msa.terrain_file).unwrap()).unwrap();
        let mut m01 = SimSession::from_arena_with_mode(
            "m01.msa",
            &m01_msa,
            m01_mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::CaptureTheTrout,
            false,
        );
        let p_pos0 = m01.vehicles[0].position;
        let spawned_on_t1 = m01.world.spawn_points.iter().any(|sp| {
            let d = sp.position - p_pos0;
            sp.team == 1 && (d.x * d.x + d.z * d.z) < 1.0
        });
        assert!(
            spawned_on_t1,
            "A2: m01 CTT Team 1 player must spawn on a Team 1 spawn point"
        );
        m01.respawn_player_vehicle();
        let p_pos1 = m01.vehicles[0].position;
        let respawned_on_t1 = m01.world.spawn_points.iter().any(|sp| {
            let d = sp.position - p_pos1;
            sp.team == 1 && (d.x * d.x + d.z * d.z) < 1.0
        });
        assert!(
            respawned_on_t1,
            "A2: m01 CTT manual respawn must pick a Team 1 spawn point"
        );

        // W1, W2, W3: Light MG uses wmacfire.wav; Cannon has 7.5 s flight; Armor under Specials skipped
        let lmg_wdf = m01.catalog.by_id.get("gmlight1").expect("gmlight1").clone();
        let lmg_slot = WeaponSlot::from_wdf(&lmg_wdf, "Front");
        assert_eq!(
            lmg_slot.firing_sound, "wmacfire.wav",
            "W1: Light MG must use wmacfire.wav"
        );
        let can_wdf = m01.catalog.by_id.get("gccannon").expect("gccannon").clone();
        let mut can_slot = WeaponSlot::from_wdf(&can_wdf, "Top1");
        let mut projs = Vec::new();
        let mut haz = Vec::new();
        let mut evs = Vec::new();
        let mut nid = 500u64;
        assert!(fire_weapon_slot(
            &mut can_slot,
            &m01.vehicles[0],
            None,
            false,
            &m01.world,
            &mut nid,
            &mut projs,
            &mut haz,
            &mut evs,
        ));
        assert!(
            (projs[0].remaining_life - 7.5).abs() < 0.05,
            "W2: Cannon flight life must be 7.5 s (750 m / 100 m/s), got {}",
            projs[0].remaining_life
        );
        let vdf_with_armor_special = parse_vdf(
            "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Specials {\n  Special1 {\n   Name = Armor\n   X = 0\n   Y = 0\n  }\n }\n}",
        )
        .unwrap();
        let (_, specs, _) = m01.catalog.build_loadout(&vdf_with_armor_special, false);
        assert!(
            specs.is_empty(),
            "W3: Armor under Specials must NOT produce a dead Shield special slot"
        );

        // P2: .45 handgun spawns damage = 10 and matches exact DLL headshot curve
        let fire_hg = PlayerCommand {
            fire_in_car_handgun: true,
            ..Default::default()
        };
        m01.step(FIXED_DT, &fire_hg);
        let hg = m01
            .projectiles
            .iter()
            .find(|p| p.from_handgun)
            .expect(".45 projectile");
        assert_eq!(
            hg.damage, 10.0,
            "P2: .45 handgun projectile damage must be 10"
        );

        // P1: Medium halves a direct hit against the on-foot driver.
        m01.force_exit_to_pedestrian();
        let hp0 = m01.pedestrian.health;
        let ped_p = m01.pedestrian.position;
        m01.projectiles.push(Projectile {
            id: 9991,
            owner_vehicle_id: 99,
            class: WeaponClass::Slug,
            position: ped_p + Vec3::Y * 0.95,
            velocity: Vec3::new(0.0, 0.0, 100.0),
            max_speed: 100.0,
            damage: 50.0,
            splash_radius: 0.0,
            remaining_life: 1.0,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        });
        m01.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            m01.pedestrian.health == hp0 - 25.,
            "P1: non-lethal direct projectile hit must reduce pedestrian health (got {})",
            m01.pedestrian.health
        );

        // P3: cannot enter car from 4 m ahead of nose; car on its side (up.y = 0.1) is NOT overturned
        let car_pos = m01.vehicles[0].position;
        let car_fwd = m01.vehicles[0].forward();
        m01.pedestrian.position = car_pos + car_fwd * 4.0;
        let press_x = PlayerCommand {
            toggle_exit_enter: true,
            ..Default::default()
        };
        m01.step(FIXED_DT, &press_x);
        assert_eq!(
            m01.player_control,
            ControlMode::OnFoot,
            "P3: ped 4 m in front of car nose must NOT enter car"
        );
        m01.vehicles[0].rotation = Quat::from_rotation_z(84.0_f32.to_radians()); // up.y ~ +0.10 (on its side)
        m01.vehicles[0].velocity = Vec3::ZERO;
        let _ = step_vehicle(
            &mut m01.vehicles[0],
            VehicleInput::default(),
            &m01.world,
            FIXED_DT,
        );
        assert!(
            !m01.vehicles[0].overturned,
            "P3: car tilted on its side (up.y > 0) must NOT be marked overturned"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave38_sbx_weapon_hardpoint_muzzles_match_chassis_length() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let catalog = WeaponCatalog::load_from_vfs(&vfs);
        assert_eq!(
            catalog
                .by_id
                .values()
                .map(|w| &w.id)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            42,
            "B1: all 42 shipped retail WDF weapons/shields/specials must load"
        );

        let (bus_spec, _, _, _) =
            load_vehicle_spec_and_loadout("busstock.vdf", &vfs, &catalog, true);
        let (lit_spec, _, _, _) =
            load_vehicle_spec_and_loadout("litstock.vdf", &vfs, &catalog, true);
        assert!(
            !bus_spec.weapon_hardpoints.is_empty(),
            "V1: busstock.vdf chassis must extract H_WEAPONS hardpoints"
        );
        assert!(
            !lit_spec.weapon_hardpoints.is_empty(),
            "V1: colightn.sbx must extract H_WEAPONS hardpoints"
        );
        let bus_front = bus_spec.muzzle_local_for_mount("Front1", false);
        let lit_front = lit_spec.muzzle_local_for_mount("Front1", false);
        assert!(
            bus_front.z > lit_front.z + 0.5,
            "V1: Bus front hardpoint (z={:.2}) must sit further forward than Lightning (z={:.2})",
            bus_front.z,
            lit_front.z
        );
        let bus_drop = bus_spec.muzzle_local_for_mount("Dropper1", false);
        assert!(
            bus_drop.z < -2.0,
            "V1: Bus dropper hardpoint must sit at rear (z={:.2})",
            bus_drop.z
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave39_pair_overlap_escalation_imported_wheels_and_low_hp_fallback() {
        // P2: pass two adds 2.9 m/s to each body in opposite directions, and the push of any
        // touch (0.4 m/s, 1.6 times, 1.4 times on this pass) comes on top.
        let spec = VehiclePhysicsSpec::fallback_muscle();
        let mut a = VehicleState::spawn(
            1,
            0,
            "A".to_string(),
            false,
            true,
            spec.clone(),
            Vec3::new(100.0, 0.5, 100.0),
            Quat::IDENTITY,
        );
        let mut b = VehicleState::spawn(
            2,
            0,
            "B".to_string(),
            true,
            false,
            spec.clone(),
            Vec3::new(100.5, 0.5, 100.0),
            Quat::IDENTITY,
        );
        a.velocity = Vec3::ZERO;
        b.velocity = Vec3::ZERO;
        let res = resolve_vehicle_pair_with_iter(&mut a, &mut b, 2);
        assert!(res.is_some(), "P2: overlapping cars must resolve");
        let rel_sep_speed = (a.velocity - b.velocity).length();
        assert!(
            (rel_sep_speed - 6.696).abs() < 0.01,
            "P2: pass 2 must add 6.696 m/s relative separation velocity, got {rel_sep_speed:.2}"
        );

        // P3: imported flags must not introduce a water penalty on dry land.
        if let Some(sim_base) = load_test_session_mode("m01", GameMode::KillFest, false) {
            let spawn_p = sim_base.player_position();
            let spawn_rot = sim_base.vehicles[0].rotation;
            let y0 = sim_base.world.sample_ground(spawn_p).height + 0.04;
            let mut intact = VehicleState::spawn(
                1,
                0,
                "Intact".to_string(),
                true,
                true,
                spec.clone(),
                Vec3::new(spawn_p.x, y0, spawn_p.z),
                spawn_rot,
            );
            let fwd = intact.forward();
            let mut blown = intact.clone();
            intact.velocity = fwd * 22.0;
            blown.velocity = fwd * 22.0;
            blown.wheel_blown = [true, true, true, true];
            for _ in 0..160 {
                step_vehicle(
                    &mut intact,
                    VehicleInput::default(),
                    &sim_base.world,
                    FIXED_DT,
                );
                step_vehicle(
                    &mut blown,
                    VehicleInput::default(),
                    &sim_base.world,
                    FIXED_DT,
                );
            }
            let spd_intact = intact.velocity.dot(fwd);
            let spd_blown = blown.velocity.dot(fwd);
            assert_eq!(spd_blown, spd_intact);
            assert_eq!(blown.angular_velocity, intact.angular_velocity);
        }

        // P4: tier-0 engine_power < 100 falls back to retail 260 hp default
        let vdf = i82_formats::ascii::parse_vdf(
            "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = test.cdf\n}",
        )
        .unwrap();
        let cdf = i82_formats::ascii::parse_cdf(
            "Chassis_Object\nEntity_Data {\n Name = Bunker\n}\nChassis_Data {\n Name = Bunker\n Weight = 3500\n Armor = 10000\n Internal = 10000\n Engine_Power = 1.0, 1.0, 1.0, 1.0\n}",
        )
        .unwrap();
        let low_hp_spec = VehiclePhysicsSpec::from_vdf_cdf("t.vdf", &vdf, "test.cdf", &cdf);
        assert!(
            (low_hp_spec.engine_power - 260.0).abs() < 0.01,
            "P4: tier-0 < 100 hp must fall back to 260 hp, got {}",
            low_hp_spec.engine_power
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave40_remote_no2_rising_edge_full_5s_boost() {
        let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, false) else {
            return;
        };
        let p = sim.player_position() + Vec3::new(15.0, 0.0, 0.0);
        sim.upsert_remote_vehicle(
            401,
            "RemoteNo2".to_string(),
            0,
            "litstock.vdf".to_string(),
            p,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        // N1: rising edge of flags & 4 grants full retail 5.0s N2O boost timer (5.0x branch)
        sim.set_remote_vehicle_visuals(401, 0.0, 0b100, 0, 0);
        let rv = sim.vehicles.iter().find(|v| v.id == 401).unwrap();
        assert!(
            (rv.no2_timer - 5.0).abs() < 0.01,
            "N1: rising edge remote N2O must start at 5.0s, got {}",
            rv.no2_timer
        );
        // Subsequent packets while N2O stays active must preserve natural decay rather than resetting to 1.0
        sim.vehicles
            .iter_mut()
            .find(|v| v.id == 401)
            .unwrap()
            .no2_timer = 3.2;
        sim.set_remote_vehicle_visuals(401, 0.0, 0b100, 0, 0);
        let rv = sim.vehicles.iter().find(|v| v.id == 401).unwrap();
        assert!(
            (rv.no2_timer - 3.2).abs() < 0.01,
            "N1: sustained remote N2O flag must preserve decaying timer (3.2s), got {}",
            rv.no2_timer
        );
        // Clearing flag clears N2O cleanly
        sim.set_remote_vehicle_visuals(401, 0.0, 0, 0, 0);
        assert_eq!(
            sim.vehicles.iter().find(|v| v.id == 401).unwrap().no2_timer,
            0.0
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave42_occupied_car_mode_parity_disconnect_and_race_victory() {
        // 1. Hot Potato ignores unoccupied parked cars on collision handoff & round-robin
        let Some(mut hp_sim) = load_test_session_mode("m02", GameMode::HotPotato, true) else {
            return;
        };
        let parked_id = hp_sim
            .vehicles
            .iter()
            .find(|v| !v.occupied)
            .map(|v| v.id)
            .expect("m02 must spawn unoccupied parked golf carts");
        let player_id = hp_sim.vehicles[0].id;
        assert_ne!(
            hp_sim
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            Some(parked_id),
            "Hot Potato must never start on a parked empty car"
        );
        hp_sim
            .mode_runtime
            .potato
            .as_mut()
            .unwrap()
            .carrier_vehicle_id = Some(player_id);
        let mut evs = Vec::new();
        hp_sim.mode_runtime.handle_vehicle_collision(
            player_id,
            parked_id,
            &hp_sim.vehicles,
            &mut evs,
        );
        assert_eq!(
            hp_sim
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            Some(player_id),
            "Hot Potato must never hand off onto an unoccupied parked car"
        );

        // 2. CTT drops Trout when carrier exits car (occupied=false) or disconnects (remove_remote_vehicle)
        let Some(mut ctt_sim) = load_test_session_mode("m10", GameMode::CaptureTheTrout, false)
        else {
            return;
        };
        let p = ctt_sim.player_position() + Vec3::new(15.0, 0.0, 0.0);
        ctt_sim.upsert_remote_vehicle(
            501,
            "RemoteRunner".to_string(),
            2,
            "litstock.vdf".to_string(),
            p,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id = Some(501);
        ctt_sim.mode_runtime.trouts[0].at_home = false;
        ctt_sim.remove_remote_vehicle(501);
        assert_eq!(
            ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id, None,
            "Disconnecting trout carrier must drop the trout immediately"
        );
        assert!(
            ctt_sim.mode_runtime.trouts[0].dropped_timer >= 4.9,
            "Dropped trout must arm retail 5.0s return timer"
        );

        // A vacant shell without a PEDO successor loses the trout
        let pid = ctt_sim.vehicles[0].id;
        ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id = Some(pid);
        ctt_sim.vehicles[0].occupied = false;
        ctt_sim
            .mode_runtime
            .step(FIXED_DT, &ctt_sim.world, &mut ctt_sim.vehicles, &mut evs);
        assert_eq!(
            ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id, None,
            "A vacant shell cannot carry a trout"
        );

        // 3. Race preserves VICTORY banner after crossing final lap checkpoint
        let Some(mut race_sim) = load_test_session_mode("a01", GameMode::Race, false) else {
            return;
        };
        race_sim.mode_runtime.race.as_mut().unwrap().total_laps = 1;
        let cp_count = race_sim
            .mode_runtime
            .race
            .as_ref()
            .unwrap()
            .checkpoints
            .len();
        let last_cp = race_sim.mode_runtime.race.as_ref().unwrap().checkpoints[cp_count - 1];
        race_sim.mode_runtime.scores[0].next_checkpoint = cp_count - 1;
        race_sim.vehicles[0].position = last_cp;
        race_sim.vehicles[0].occupied = true;
        race_sim
            .mode_runtime
            .step(FIXED_DT, &race_sim.world, &mut race_sim.vehicles, &mut evs);
        assert!(race_sim.mode_runtime.match_over);
        assert!(
            race_sim.mode_runtime.status_banner.starts_with("VICTORY"),
            "Race victory banner must not be overwritten: {}",
            race_sim.mode_runtime.status_banner
        );

        // Wave 43B (M1 + CTT neutral guard): Hot Potato stays None when all cars are unoccupied
        for v in &mut hp_sim.vehicles {
            v.occupied = false;
        }
        hp_sim
            .mode_runtime
            .step(FIXED_DT, &hp_sim.world, &mut hp_sim.vehicles, &mut evs);
        assert_eq!(
            hp_sim
                .mode_runtime
                .potato
                .as_ref()
                .unwrap()
                .carrier_vehicle_id,
            None,
            "M1: Hot Potato must not fall back onto unoccupied parked cars when all drivers are on foot"
        );

        // CTT neutral team-0 vehicle cannot pick up a trout
        let trout_pos = ctt_sim.mode_runtime.trouts[0].home_pos;
        ctt_sim.mode_runtime.trouts[0].position = trout_pos + Vec3::Y * 2.6;
        ctt_sim.mode_runtime.trouts[0].at_home = true;
        ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id = None;
        ctt_sim.vehicles[0].occupied = true;
        ctt_sim.vehicles[0].team = 0;
        ctt_sim.vehicles[0].position = trout_pos;
        ctt_sim
            .mode_runtime
            .step(FIXED_DT, &ctt_sim.world, &mut ctt_sim.vehicles, &mut evs);
        assert_eq!(
            ctt_sim.mode_runtime.trouts[0].carrier_vehicle_id, None,
            "CTT neutral team-0 vehicle must not pick up a trout"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave51_glancing_contact_across_flush_wall_panels() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let car = &mut sim.vehicles[0];
        let start = Vec3::new(2064.0, 20.0, 1520.0);
        car.reset_at(start, Quat::IDENTITY);
        car.spec.coef_drag = 0.0;
        car.spec.bbox_center.z = car.spec.cg_local.z;
        car.spec.bbox_center.x = 0.0;
        car.velocity = Vec3::new(2.0, 0.0, 25.0);
        // Airborne so that tire forces cannot hide a spurious yaw impulse.
        for z in [-5.0, 5.0] {
            sim.world.box_colliders.push(world::SolidBoxCollider {
                center: start + Vec3::new(car.spec.half_width + 0.25, 0.0, z),
                half_extents: Vec3::new(0.25, 3.0, 5.0),
                rotation: Quat::IDENTITY,
                inv_rotation: Quat::IDENTITY,
                bounding_radius_xz: 5.1,
            });
        }
        drive_ticks(car, &sim.world, VehicleInput::default(), 8);
        assert!(car.velocity.x < 0.0);
        assert!(car.angular_velocity.y.abs() < 0.005);
        assert!((car.velocity.z - 25.0).abs() < 0.01);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave51_mortar_arc_swept_impact_and_fuse() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        sim.strip_solo_bots();
        let mut slot = WeaponSlot::from_wdf(sim.catalog.get("gmortar").unwrap(), "Top1");
        let mut events = Vec::new();
        assert!(fire_weapon_slot(
            &mut slot,
            &sim.vehicles[0],
            None,
            false,
            &sim.world,
            &mut sim.next_id,
            &mut sim.projectiles,
            &mut sim.hazards,
            &mut events,
        ));
        let mut shell = sim.projectiles.pop().unwrap();
        assert_eq!(shell.remaining_life, 15.0);
        let origin = Vec3::new(2064.0, 30.0, 1520.0);
        shell.position = origin;
        shell.velocity = Vec3::new(0.0, 10.0, 75.0);
        let advance = |sim: &mut SimSession, dt| {
            let mut events = Vec::new();
            step_projectiles_and_hazards(
                dt,
                &sim.world,
                &mut sim.vehicles,
                &mut sim.projectiles,
                &mut sim.hazards,
                &mut sim.active_laser_beams,
                &mut events,
            );
            events
        };
        sim.projectiles.push(shell.clone());
        advance(&mut sim, 0.2);
        let p = &sim.projectiles[0];
        assert!((p.position.y - 32.).abs() < 0.001);
        assert!((p.velocity.y - 6.08).abs() < 0.001);
        sim.projectiles.clear();

        // A thin wall lies between endpoints. A car just beyond it must
        // receive falloff damage, never a direct hit through the wall.
        let wall = origin + Vec3::Z * 4.0;
        sim.world.box_colliders.push(world::SolidBoxCollider {
            center: wall,
            half_extents: Vec3::new(3.0, 3.0, 0.05),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 3.1,
        });
        sim.vehicles[0].reset_at(wall + Vec3::Z * 7.0, Quat::IDENTITY);
        let before = sim.vehicles[0].armor;
        sim.projectiles.push(shell.clone());
        let hits = advance(&mut sim, 0.2);
        assert!(sim.projectiles.is_empty());
        assert!(
            hits.iter()
                .any(|e| matches!(e, SimEvent::Explosion { position, .. }
            if position.z <= wall.z && position.z > wall.z - 0.5))
        );
        let damage = before - sim.vehicles[0].armor;
        assert!(damage > 0.0 && damage < shell.damage);

        // Expiry precedes movement. Remote effects follow the
        // same trajectory without applying damage a second time.
        sim.world.box_colliders.clear();
        sim.spawn_remote_projectile(
            88,
            origin,
            shell.velocity,
            shell.damage,
            shell.splash_radius,
            String::new(),
            Some("mortar"),
            None,
        );
        assert_eq!(sim.projectiles[0].remaining_life, 15.0);
        sim.projectiles[0].remaining_life = 0.04;
        let before = sim.vehicles[0].armor;
        let expiry = advance(&mut sim, 0.2);
        assert!(sim.projectiles.is_empty());
        assert_eq!(sim.vehicles[0].armor, before);
        assert!(
            expiry
                .iter()
                .any(|e| matches!(e, SimEvent::Explosion { position, .. }
            if position.distance(shell.position) < 0.001))
        );
    }

    #[test]
    fn wave107_host_reserves_separate_spawns_for_simultaneous_contacts() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let mut sim = SimSession::from_arena_with_mode(
            "empty",
            &MsaLevel::default(),
            flat_terrain(),
            &vfs,
            None,
            GameMode::KillFest,
            false,
        );
        sim.set_local_peer_id(Some(42));
        sim.set_mp_ai_config(1, 1, true, &vfs);
        for (i, car) in sim.vehicles.iter_mut().enumerate() {
            let position = Vec3::new(100. + i as f32 * 30., 0., 100.);
            car.reset_at(position, Quat::IDENTITY);
            sim.world.regen_pads.push(world::RegenPad {
                position,
                radius: 2.,
            });
            sim.world.spawn_points.push(world::SpawnPoint {
                position: position + Vec3::Z * 50.,
                rotation: Quat::IDENTITY,
                team: 0,
            });
        }
        sim.step(FIXED_DT, &PlayerCommand::default());
        let reserved = |index: usize| sim.vehicles[index].regen.as_ref().unwrap().spawn.unwrap();
        assert_ne!(reserved(0), reserved(1));
        for _ in 0..123 {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        assert!(sim.vehicles.iter().all(VehicleState::is_active));
        assert_eq!(
            sim.vehicles[0].position.distance(sim.vehicles[1].position),
            30.
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave342_the_key_waits_for_the_arm_as_well() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let cmd = PlayerCommand {
            fire_in_car_handgun: true,
            in_car_handgun_yaw: std::f32::consts::FRAC_PI_2,
            ..Default::default()
        };
        let fired = |e: &SimEvent| matches!(e, SimEvent::WeaponFired { .. });
        let wait = (0..80).position(|_| sim.step(FIXED_DT, &cmd).iter().any(fired));
        assert!(wait.is_some_and(|t| (50..60).contains(&t)), "{wait:?}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave342_the_shots_of_other_players_are_heard() {
        let Some(mut sim) = load_test_session("m01") else {
            return;
        };
        sim.set_local_peer_id(Some(42));
        sim.step(FIXED_DT, &PlayerCommand::default());
        let at = sim.vehicles[0].position + Vec3::Y * 30.;
        sim.spawn_remote_decoy(7, true, at, Vec3::ZERO);
        let prop = sim.world.breakables[0].prop_id;
        sim.hear_remote_prop_broken(prop, Vec3::X * 9., Some(0.2));
        assert!(sim.world.breakables[0].rammed);
        let heard = sim.step(FIXED_DT, &PlayerCommand::default());
        let count = |what: fn(&SimEvent) -> bool| heard.iter().filter(|e| what(e)).count();
        assert_eq!(
            count(|e| matches!(e, SimEvent::CountermeasureDeployed { .. })),
            1
        );
        let ram = |e: &SimEvent| matches!(e, SimEvent::PropBroken { rammed: true, loudness, .. } if *loudness == 0.2);
        assert_eq!(count(ram), 1);
        assert!(sim.broken_by_peer(prop));
        assert!(
            !sim.step(FIXED_DT, &PlayerCommand::default())
                .iter()
                .any(|e| {
                    matches!(
                        e,
                        SimEvent::PropBroken { .. } | SimEvent::CountermeasureDeployed { .. }
                    )
                })
        );
    }

    #[test]
    fn wave342_the_lower_number_keeps_the_spawn_point() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let (level, ground) = (MsaLevel::default(), flat_terrain());
        let mut sim = SimSession::from_arena("empty", &level, ground, &vfs, None);
        sim.set_local_peer_id(Some(42));
        sim.world.spawn_points = vec![world::SpawnPoint {
            position: Vec3::X * 200.,
            rotation: Quat::IDENTITY,
            team: 0,
        }];
        sim.vehicles[0].regen = Some(RegenRequest::default());
        let claims = |sim: &mut SimSession| {
            let events = sim.step(FIXED_DT, &PlayerCommand::default());
            let ours = |e: &&SimEvent| matches!(e, SimEvent::SpawnClaimed { marker: 0, .. });
            events.iter().filter(ours).count()
        };
        // Said at once, and not again within half a second.
        assert_eq!((claims(&mut sim), claims(&mut sim)), (1, 0));
        let sends = |sim: &SimSession| sim.vehicles[0].regen.as_ref().unwrap().sends;
        sim.spawn_claimed_elsewhere(43, 0);
        sim.spawn_claimed_elsewhere(41, 1);
        assert_eq!(sends(&sim), 1);
        sim.spawn_claimed_elsewhere(41, 0);
        assert_eq!(sends(&sim), 0);
    }

    #[test]
    fn wave107_reservation_rechecks_team_and_occupancy_before_third_send() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let mut world = SimWorld::from_arena("empty", &MsaLevel::default(), flat_terrain(), &vfs);
        let point = |x, team| world::SpawnPoint {
            position: Vec3::X * x,
            rotation: Quat::IDENTITY,
            team,
        };
        world.spawn_points = vec![point(0., 1), point(20., 0), point(40., 1)];
        let mut rng = 1;
        let mut r = RegenRequest::default();
        let mut send = |r: &mut RegenRequest, dt, occupied: &[(u32, Vec3)]| {
            r.advance(dt, &world, Some(1), occupied, &mut rng)
        };
        assert_eq!(
            send(&mut r, 0., &[(1, Vec3::ZERO), (2, Vec3::X * 40.)]),
            None
        );
        assert_eq!((r.spawn, r.sends), (None, 0));
        // Exactly four metres in 3D is free. Exactly half a second is too early.
        let cars = [(1, Vec3::Y * 4.), (2, Vec3::X * 40.)];
        send(&mut r, 0., &cars);
        assert_eq!((r.spawn, r.sends), (Some(0), 1));
        send(&mut r, 0.5, &cars);
        assert_eq!(r.sends, 1);
        send(&mut r, FIXED_DT, &cars);
        assert_eq!(r.sends, 2);
        let moved = [(1, Vec3::Y * 3.99)];
        send(&mut r, 0.501, &moved);
        assert_eq!((r.spawn, r.sends), (Some(2), 1));
        send(&mut r, 0.501, &moved);
        send(&mut r, 0.501, &moved);
        assert_eq!(send(&mut r, 0.501, &moved), Some(2));
    }

    #[test]
    fn wave107_decoy_strict_deadlines_ground_and_wind() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let mut sim =
            SimSession::from_arena("empty", &MsaLevel::default(), flat_terrain(), &vfs, None);
        let p = Vec3::new(80., 0., 80.);
        let mut rng = vehicle::RETAIL_SEED;
        let mut chaff = CountermeasureDecoy::launch(p, Vec3::ZERO, false, &mut rng);
        let mut flare = CountermeasureDecoy::launch(p - Vec3::Y, Vec3::ZERO, true, &mut rng);
        assert_eq!(flare.ttl, 4.672);
        assert!(chaff.step(10., &sim.world, Vec3::X));
        assert_eq!((chaff.position, chaff.ttl), (p, 0.));
        assert!(!chaff.step(FIXED_DT, &sim.world, Vec3::ZERO));
        assert!(flare.step(flare.ttl, &sim.world, Vec3::X));
        assert_eq!(flare.position, p - Vec3::Y + Vec3::X * 4.672);
        assert!(!flare.step(FIXED_DT, &sim.world, Vec3::ZERO));
        let mut chaff = CountermeasureDecoy::launch(p, Vec3::NEG_Y, false, &mut rng);
        assert!(chaff.step(FIXED_DT, &sim.world, Vec3::ZERO));
        assert!(chaff.ttl < 0.);
        assert!(!chaff.step(0., &sim.world, Vec3::ZERO));
        sim.world.weather = i82_formats::ascii::WeatherKind::Windy;
        sim.spawn_remote_decoy(2, true, p, Vec3::ZERO);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert_eq!(sim.decoys[0].position, p);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!((sim.wind.length() - 1.5).abs() < 1e-6);
        assert_eq!(sim.decoys[0].position, p + sim.wind * FIXED_DT);
    }

    #[test]
    fn wave107_pad_tangent_offline_dead_and_full_health() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        let mut sim =
            SimSession::from_arena("empty", &MsaLevel::default(), flat_terrain(), &vfs, None);
        let p = Vec3::new(100., 0., 100.);
        sim.world.regen_pads.push(world::RegenPad {
            position: p + Vec3::Y * 1.025,
            radius: 1.5,
        });
        assert!(sim.world.pedestrian_pad(p + 2. * Vec3::X, 0.));
        assert!(!sim.world.pedestrian_pad(p + 2.001 * Vec3::X, 0.));
        // Retail DLL 0x100a0629 (+0x198): regen pads are active in BOTH Instant Action & Online MP
        // (Melee: mission_runtime.is_none()), and inactive only in Trip/Training story missions.
        sim.vehicles[0].reset_at(p, Quat::IDENTITY);
        sim.vehicles[0].armor = 7.;
        let ia_ev = sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            ia_ev
                .iter()
                .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "regen.wav"))
        );
        assert!(sim.vehicles[0].regen.is_some());
        sim.vehicles[0].reset_at(p + Vec3::X * 30., Quat::IDENTITY);
        sim.set_local_peer_id(Some(11));
        sim.player_control = ControlMode::OnFoot;
        sim.pedestrian.position = p;
        sim.pedestrian.health = 0.;
        let events = sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenPed { .. }))
        );
        sim.player_control = ControlMode::OnFoot;
        sim.pedestrian.position = p;
        sim.pedestrian.health = sim.pedestrian.max_health;
        let events = sim.step(FIXED_DT, &PlayerCommand::default());
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenPed { .. }))
        );
        assert!(!sim.force_exit_to_pedestrian());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave51_all_arenas_regen_pads_driveable_and_replace() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let counts = [2, 2, 4, 2, 1, 2, 1, 0, 1, 1, 2, 2, 1, 4, 1];
        let mut trials = 0;
        for (idx, count) in counts.into_iter().enumerate() {
            let level = format!("m{:02}.msa", idx + 1);
            let msa = parse_msa(&decode_i82_text(&vfs.read_bytes(&level).unwrap())).unwrap();
            let terrain = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
            let mut sim = SimSession::from_arena_with_mode(
                &level,
                &msa,
                terrain,
                &vfs,
                None,
                GameMode::KillFest,
                false,
            );
            sim.strip_solo_bots();
            let ramps: Vec<_> = msa
                .objects
                .iter()
                .filter(|p| p.file.trim().eq_ignore_ascii_case("aagyrpt2.stf"))
                .collect();
            assert_eq!(ramps.len(), count, "{level}");
            assert_eq!(sim.world.regen_pads.len(), count, "{level}");
            // Each Tube is one way. Opposing or perpendicular approaches
            // are distinct MSA placements, each with its own marker.
            if level == "m02.msa" {
                // Nearer to where the first tube's path starts, though the second pad is nearer.
                let from = Vec3::new(1040.61377, 9.96, 703.71704);
                let pads = &sim.world.regen_pads;
                assert!(pads[1].position.distance(from) < pads[0].position.distance(from));
                let picked = ai::RegenApproach::nearest(&sim.regen_approaches, from);
                assert_eq!(picked, Some(pads[0].position));
            }
            for (i, ramp) in ramps.iter().enumerate() {
                let base = Vec3::from_array(ramp.position);
                let rot = placement_rotation(ramp);
                let forward = rot * Vec3::Z;
                let pad = &sim.world.regen_pads[i];
                let marker = base + rot * Vec3::new(0.0, 10.028, 9.535);
                assert!(pad.position.distance(marker) < 0.01 && pad.radius == 3.0);
                let deck = sim.world.sample_ground(marker);
                assert!(
                    deck.on_driveable_prop && (deck.height - base.y - 6.82).abs() < 0.05,
                    "{level} ramp {i} deck at {}",
                    deck.height
                );
                assert!(sim.world.is_on_regen_pad(marker.with_y(deck.height)));
                assert!(!sim.world.is_on_regen_pad(marker.with_y(base.y)));
                assert!(!sim.world.is_on_regen_pad(marker.with_y(base.y + 14.63)));
                let approach = base - forward * 21.0;
                let start = approach.with_y(sim.world.sample_ground(approach).height + 0.04);
                let lane = &sim.regen_approaches[i];
                assert_eq!(lane.waypoint(start, pad.position), Some(pad.position));
                let from_back = marker + forward * 15.0;
                assert!(
                    lane.waypoint(from_back, pad.position)
                        .unwrap()
                        .distance(start)
                        < 0.1
                );
                for mph in [15, 35, 60] {
                    sim.set_local_peer_id(Some(42));
                    let v = &mut sim.vehicles[0];
                    v.reset_at(start, rot);
                    v.velocity = forward * (mph as f32 * 0.44704);
                    v.speed_mps = v.velocity.length();
                    v.armor *= 0.25;
                    v.internal *= 0.5;
                    v.internal_damage.brakes = 0.5;
                    v.wheel_blown[2] = true;
                    v.threats.fire_timer = 10.0;
                    v.threats.fire_rate_mult = 0.2;
                    assert!(
                        !sim.vehicle_weapons[0].is_empty() && !sim.vehicle_specials[0].is_empty()
                    );
                    for slot in sim.vehicle_weapons[0]
                        .iter_mut()
                        .chain(&mut sim.vehicle_specials[0])
                    {
                        slot.ammo = 0;
                    }
                    let cmd = PlayerCommand {
                        vehicle: VehicleInput {
                            throttle: 1.0,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    // Drive through with a collision-only probe. The MP driver
                    // disappears from collision on the first intersection.
                    let mut probe = v.clone();
                    probe.reset_at(start, rot);
                    probe.velocity = v.velocity;
                    probe.speed_mps = v.speed_mps;
                    let label = format!("{level} ramp {i} at {mph} mph");
                    let mut contacts = 0;
                    for _ in 0..480 {
                        let ev = step_vehicle(&mut probe, cmd.vehicle, &sim.world, FIXED_DT);
                        assert_eq!(ev.wall_impact_speed, 0.0, "{label}");
                        assert!(probe.velocity.dot(forward) > 0.0, "{label}");
                        contacts += usize::from(ev.regen_started);
                        if (probe.position - base).dot(forward) > 18.0 {
                            break;
                        }
                    }
                    assert_eq!(contacts, 1, "{label}");
                    assert!((probe.position - base).dot(forward) > 18.0, "{label}");
                    for _ in 0..480 {
                        let events = sim.step(FIXED_DT, &cmd);
                        if events.iter().any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "regen.wav")) {
                            break;
                        }
                    }
                    let car = &sim.vehicles[0];
                    assert!(car.regen.is_some() && car.wheel_blown[2], "{label}");
                    assert_eq!(car.internal_damage.brakes, 0.5);
                    assert!(car.threats.fire_timer > 0.);
                    let mut sounds = 0;
                    for _ in 0..123 {
                        let events = sim.step(FIXED_DT, &cmd);
                        sounds += events
                            .iter()
                            .filter(|e| matches!(e, SimEvent::RegenCar { .. }))
                            .count();
                    }
                    assert_eq!(sounds, 1, "{label}");
                    assert!(sim.vehicles[0].is_active(), "{label}");
                    assert_eq!(sim.vehicles[0].wheel_blown, [false; 4], "{label}");
                    let hud = sim.hud_snapshot();
                    assert_eq!(
                        (hud.armor_frac, hud.internal_frac, hud.condition_frac),
                        (1., 1., 1.)
                    );
                    assert_eq!(hud.internal_damage.brakes, 0.);
                    assert_eq!(hud.threats.fire_timer, 0.);
                    assert!(
                        hud.weapons
                            .iter()
                            .chain(&hud.specials)
                            .all(|w| w.ammo == w.max_ammo)
                    );
                    trials += 1;
                }
            }
        }
        assert_eq!(trials, 78);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave51_regen_remote_pose_and_pedestrian_height() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.set_local_peer_id(Some(42));
        let marker = sim.world.regen_pads[0].position;
        let deck = marker.with_y(sim.world.sample_ground(marker).height);
        let below = deck - Vec3::Y * 6.82;
        assert!(!sim.world.pedestrian_pad(below, 0.));
        assert!(sim.world.pedestrian_pad(deck, 0.));
        let packet = |sim: &mut SimSession, pos| {
            sim.upsert_remote_vehicle(
                77,
                "Peer".into(),
                0,
                "litstock.vdf".into(),
                pos,
                Quat::IDENTITY,
                Vec3::NEG_X * 25.0,
                false,
            );
        };
        packet(&mut sim, below);
        sim.vehicles[1].armor = 1.0;
        packet(&mut sim, below);
        assert_eq!(sim.vehicles[1].armor, 1.0);
        packet(&mut sim, deck);
        assert!(sim.vehicles[1].regen.is_none());
        assert_eq!(sim.vehicles[1].armor, 1.0);
        assert!(
            !sim.events
                .iter()
                .any(|e| matches!(e, SimEvent::RegenCar { .. }))
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave51_regen_handbrake_holds_and_contact_requires_reentry() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.strip_solo_bots();
        let marker = sim.world.regen_pads[0].position;
        let deck = sim.world.sample_ground(marker);
        let start = marker.with_y(deck.height);
        let forward = -deck.normal.with_y(0.0).normalize();
        let rot = Quat::from_rotation_arc(Vec3::Y, deck.normal)
            * Quat::from_rotation_y(forward.x.atan2(forward.z));
        let car = &mut sim.vehicles[0];
        car.reset_at(start, rot);
        car.internal_damage.engine = 0.75;
        car.internal_damage.transmission = 0.5;
        car.internal_damage.suspension = 1.0;
        car.wheel_blown = [true; 4];
        car.threats.oil_slick_timer = 4.0;
        let park = VehicleInput {
            handbrake: true,
            ..Default::default()
        };
        assert!(step_vehicle(car, park, &sim.world, FIXED_DT).regen_started);
        assert_eq!(car.internal_damage.engine, 0.75);
        assert_eq!(car.internal_damage.transmission, 0.5);
        assert_eq!(car.internal_damage.suspension, 1.);
        assert_eq!(car.wheel_blown, [true; 4]);
        assert!(car.threats.oil_slick_timer > 0.);
        car.reset_at(start, rot);
        assert!(car.enter_regen_pad(&sim.world));
        car.armor -= 100.0;
        drive_ticks(car, &sim.world, park, 240);
        assert!(
            car.position.distance(start) < 0.3,
            "rolled to {:?}",
            car.position
        );
        assert!(car.armor < car.spec.max_armor);
        car.position += Vec3::X * 12.0;
        assert!(!car.enter_regen_pad(&sim.world));
        car.position = start;
        assert!(car.enter_regen_pad(&sim.world));
        assert!(car.armor < car.spec.max_armor);
        car.destroyed = true;
        car.armor = 0.0;
        assert!(!car.enter_regen_pad(&sim.world));
        assert_eq!(car.armor, 0.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave45_regen_pad_and_jump_ramp_physics() {
        let Some(m10) = load_test_session_mode("m10", GameMode::KillFest, false) else {
            return;
        };
        let Some(m05) = load_test_session_mode("m05", GameMode::KillFest, false) else {
            return;
        };

        struct TrialResult {
            end_pos: Vec3,
            max_fwd: f32,
            max_y: f32,
            max_vy: f32,
            air_ticks: usize,
            regen_ticks: usize,
            wall_hits: usize,
        }

        let run_drive =
            |sim_base: &SimSession, start: Vec3, target: Vec3, secs: f32| -> TrialResult {
                let mut v = sim_base.vehicles[0].clone();
                let dir = Vec3::new(target.x - start.x, 0.0, target.z - start.z).normalize();
                let yaw = dir.x.atan2(dir.z);
                let g0 = sim_base
                    .world
                    .sample_ground(Vec3::new(start.x, start.y + 5.0, start.z));
                v.position = Vec3::new(start.x, g0.height + 0.65, start.z);
                v.rotation = Quat::from_rotation_y(yaw);
                v.yaw = yaw;
                v.velocity = Vec3::ZERO;
                v.angular_velocity = Vec3::ZERO;
                v.occupied = true;
                v.engine_running = true;

                let steps = (secs / FIXED_DT) as usize;
                let mut res = TrialResult {
                    end_pos: v.position,
                    max_fwd: 0.0,
                    max_y: v.position.y,
                    max_vy: 0.0,
                    air_ticks: 0,
                    regen_ticks: 0,
                    wall_hits: 0,
                };
                for _ in 0..steps {
                    let ev = crate::vehicle::step_vehicle(
                        &mut v,
                        VehicleInput {
                            throttle: 1.0,
                            ..Default::default()
                        },
                        &sim_base.world,
                        FIXED_DT,
                    );
                    let fwd = (v.position.x - start.x) * dir.x + (v.position.z - start.z) * dir.z;
                    res.max_fwd = res.max_fwd.max(fwd);
                    res.max_y = res.max_y.max(v.position.y);
                    res.max_vy = res.max_vy.max(v.velocity.y);
                    if !v.grounded {
                        res.air_ticks += 1;
                    }
                    if sim_base.world.is_on_regen_pad(v.position) {
                        res.regen_ticks += 1;
                    }
                    if ev.wall_impact_speed > 0.0 {
                        res.wall_hits += 1;
                    }
                }
                res.end_pos = v.position;
                res
            };

        // 1. m10 regen pad (aagyrpt2 + aagyrpt1): drives all the way up, triggers regen, launches cleanly through gyro rings
        let r_m10_regen = run_drive(
            &m10,
            Vec3::new(1532.0, 10.0, 2176.7),
            Vec3::new(1480.0, 10.0, 2176.7),
            4.5,
        );
        assert_eq!(
            r_m10_regen.wall_hits, 0,
            "m10 regen pad must not slam into invisible lip/gyro wall"
        );
        assert!(
            r_m10_regen.max_fwd > 85.0 && r_m10_regen.air_ticks >= 80,
            "m10 regen pad must launch cleanly past top lip (fwd={:.1}, air={})",
            r_m10_regen.max_fwd,
            r_m10_regen.air_ticks
        );
        assert!(
            r_m10_regen.regen_ticks >= 15,
            "m10 regen pad H_REGEN 3D zone must trigger while driving up pad (ticks={})",
            r_m10_regen.regen_ticks
        );

        // 2. Contact alone never repairs armor on a parked car.
        {
            let mut v = m10.vehicles[0].clone();
            let pad = m10.world.regen_pads[0].position;
            let deck_y = m10
                .world
                .sample_ground(Vec3::new(pad.x, pad.y - 1.5, pad.z))
                .height;
            v.position = Vec3::new(pad.x, deck_y + 0.4, pad.z);
            v.velocity = Vec3::ZERO;
            v.occupied = true;
            v.engine_running = true;
            v.armor = v.spec.max_armor * 0.25;
            let before = v.armor;
            let mut contacts = 0;
            for _ in 0..80 {
                let ev = step_vehicle(
                    &mut v,
                    VehicleInput {
                        handbrake: true,
                        ..Default::default()
                    },
                    &m10.world,
                    FIXED_DT,
                );
                contacts += usize::from(ev.regen_started);
            }
            assert_eq!(contacts, 1);
            assert_eq!(v.armor, before);
        }

        // 3. m05 regen pad (aagyrpt2 + aagyrpt1): drives all the way up and launches cleanly
        let r_m05_regen = run_drive(
            &m05,
            Vec3::new(2338.0, 1.0, 2036.9),
            Vec3::new(2390.0, 1.0, 2036.9),
            4.5,
        );
        assert_eq!(
            r_m05_regen.wall_hits, 0,
            "m05 regen pad must have zero wall hits"
        );
        assert!(
            r_m05_regen.max_fwd > 85.0 && r_m05_regen.regen_ticks >= 15,
            "m05 regen pad must climb all the way and trigger regen (fwd={:.1}, regen={})",
            r_m05_regen.max_fwd,
            r_m05_regen.regen_ticks
        );

        // 4. m10 a_eramp1 (38 deg jump ramp): climbs all the way and launches well past lip (x=1761)
        let r_eramp1 = run_drive(
            &m10,
            Vec3::new(1830.0, 20.0, 2177.5),
            Vec3::new(1760.0, 20.0, 2175.0),
            4.5,
        );
        assert_eq!(
            r_eramp1.wall_hits, 0,
            "a_eramp1 must not bounce off back wall at lip"
        );
        assert!(
            // Projecting onto the inclined chassis axis gives an earlier
            // upshift on this slope. Pin the apex as well as lip clearance.
            (r_eramp1.max_y - 40.57).abs() < 0.05
                && r_eramp1.max_vy > 15.0
                && r_eramp1.end_pos.x < 1750.0,
            "a_eramp1 must launch cleanly airborne past lip (max_y={:.2}, max_vy={:.2}, end_x={:.1})",
            r_eramp1.max_y,
            r_eramp1.max_vy,
            r_eramp1.end_pos.x
        );

        // 5. m10 a_eramp5 (diagonal cliff jump ramp): launches cleanly past top lip (y=62)
        let r5_bot = Vec3::new(1608.5, 55.0, 2214.9);
        let r5_top = Vec3::new(1592.3, 62.0, 2234.0);
        let r5_dir = Vec3::new(r5_top.x - r5_bot.x, 0.0, r5_top.z - r5_bot.z).normalize();
        let r_eramp5 = run_drive(&m10, r5_bot - r5_dir * 25.0, r5_top, 4.5);
        assert_eq!(
            r_eramp5.wall_hits, 0,
            "a_eramp5 must not bounce off back wall at lip"
        );
        assert!(
            r_eramp5.max_y > 63.0 && r_eramp5.air_ticks >= 100,
            "a_eramp5 must launch airborne off cliff (max_y={:.2}, air={})",
            r_eramp5.max_y,
            r_eramp5.air_ticks
        );

        // 6. Ground-level side wall of a_eramp5 must REMAIN solid (no weakening real walls)
        let r_side_wall = run_drive(
            &m10,
            Vec3::new(1599.4, 55.0, 2191.0),
            Vec3::new(1599.4, 55.0, 2235.0),
            2.5,
        );
        assert!(
            r_side_wall.wall_hits >= 1,
            "approaching tall ramp side wall from ground level must still collide solidly"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave46_is_flipped_overlap_and_special_damage() {
        let spec = VehiclePhysicsSpec::fallback_muscle();

        // 0x101d6053 re-enters the sweep with the incremented pass number.
        for (iter, expected) in [(0, 0.64f32), (1, 3.968), (2, 6.696), (3, 10.424)] {
            let mut a = VehicleState::spawn(
                1,
                0,
                "A".to_string(),
                false,
                true,
                spec.clone(),
                Vec3::new(100.0, 0.5, 100.0),
                Quat::IDENTITY,
            );
            let mut b = VehicleState::spawn(
                2,
                0,
                "B".to_string(),
                true,
                false,
                spec.clone(),
                Vec3::new(100.5, 0.5, 100.0),
                Quat::IDENTITY,
            );
            a.velocity = Vec3::ZERO;
            b.velocity = Vec3::ZERO;
            assert!(
                resolve_vehicle_pair_with_iter(&mut a, &mut b, iter).is_some(),
                "O1: overlapping cars must resolve (iter={iter})"
            );
            // posA - posB is -X, so the kick must drive A away from B along -X
            let sep = a.velocity - b.velocity;
            assert!(
                (sep.length() - expected).abs() < 0.01 && (sep.x + expected).abs() < 0.01,
                "O1: overlap pass iter={iter} must add {expected} m/s along normalize(posA - posB), got {sep:?}"
            );
        }

        let Some(mut sim) = load_test_session("m01") else {
            return;
        };

        // The chassis orientation flag is independent of the mission speed gate.
        let hover = sim.player_position() + Vec3::Y * 50.0;
        // Unit 120 deg turn about (1,1,1): maps up to +Z with exact float math, so up.y == 0.0.
        let boundary = Quat::from_xyzw(0.5, 0.5, 0.5, 0.5);
        let edge = VehicleState::spawn(
            46,
            0,
            "edge".to_string(),
            false,
            false,
            spec.clone(),
            hover,
            boundary,
        );
        assert_eq!(
            edge.up().y,
            0.0,
            "F1 precondition: boundary pose must sit exactly on up.y == 0.0"
        );
        let poses = [
            ("upright", Quat::IDENTITY, false),
            ("roof", Quat::from_rotation_z(std::f32::consts::PI), true),
            ("exactly sideways", boundary, true),
        ];
        for (label, rot, flipped) in poses {
            for speed in [0.0f32, 18.0] {
                let mut v = VehicleState::spawn(
                    46,
                    0,
                    label.to_string(),
                    false,
                    false,
                    spec.clone(),
                    hover,
                    rot,
                );
                v.velocity = Vec3::new(speed, 0.0, 0.0);
                v.speed_mps = speed;
                let up_y = v.up().y;
                let _ = step_vehicle(&mut v, VehicleInput::default(), &sim.world, FIXED_DT);
                assert_eq!(
                    v.overturned, flipped,
                    "F1: {label} car at {speed} m/s (up.y = {up_y}) must report overturned = {flipped} (speed after step {})",
                    v.speed_mps
                );
                if speed > 4.0 {
                    assert!(
                        v.speed_mps > 4.0,
                        "F1: {label} car must still be fast after the step, got {}",
                        v.speed_mps
                    );
                }
            }
        }

        // W-M3: defensive specials ship `Damage: 0` and must not inherit the generic 400 fallback.
        for id in ["gspno2_1", "gspflar1", "gspchaf1", "gspfire1", "gspsccl1"] {
            let wdf = sim
                .catalog
                .get(id)
                .unwrap_or_else(|| panic!("W-M3: retail special {id}.wdf must load"));
            let slot = WeaponSlot::from_wdf(wdf, "Special");
            assert!(
                slot.class.is_special(),
                "W-M3: {id} must classify as a special, got {:?}",
                slot.class
            );
            assert_eq!(
                slot.damage, 0.0,
                "W-M3: {id} must keep its shipped zero damage"
            );
        }

        // F1 policy gate: the 4.5 s bot self-right timer (port policy) must not count while the
        // flipped car is still rolling fast.
        let pidx = sim.player_vehicle_index();
        let vi = (0..sim.vehicles.len())
            .find(|&i| Some(i) != pidx)
            .expect("m01 must spawn a non-player car");
        let roof = Quat::from_rotation_z(std::f32::consts::PI);
        let hover_bot = sim.vehicles[vi].position + Vec3::Y * 50.0;
        for _ in 0..400 {
            let car = &mut sim.vehicles[vi];
            car.position = hover_bot;
            car.rotation = roof;
            car.velocity = Vec3::new(18.0, 0.0, 0.0);
            sim.step(FIXED_DT, &PlayerCommand::default());
            assert_eq!(
                sim.vehicles[vi].bot_overturned_timer, 0.0,
                "F1: fast rolling flipped bot car must not start the self-right countdown"
            );
        }
        let mut self_right_tick = None;
        for tick in 0..400 {
            let car = &mut sim.vehicles[vi];
            car.position = hover_bot;
            car.rotation = roof;
            car.velocity = Vec3::ZERO;
            sim.step(FIXED_DT, &PlayerCommand::default());
            if sim.vehicles[vi].up().y > 0.0 {
                self_right_tick = Some(tick);
                break;
            }
        }
        let secs =
            self_right_tick.expect("F1: slow flipped bot car must self-right") as f32 * FIXED_DT;
        assert!(
            (4.4..4.8).contains(&secs),
            "F1: bot self-right must fire at the 4.5 s port-policy timer, got {secs:.2} s"
        );

        // The push predicate uses a strict orientation test. A car with
        // up.y == 0 takes the regular entry branch (0x1009e0de).
        sim.force_exit_to_pedestrian();
        let car = &mut sim.vehicles[0];
        car.rotation = boundary;
        car.velocity = Vec3::ZERO;
        car.speed_mps = 0.;
        car.overturned = true;
        assert_eq!(car.up().y, 0.);
        assert_eq!(sim.push_target(), None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave46_open_gate_drive_through_and_solid_side_ramps() {
        // 1. a01.msa has aaedrjp1 (driveable jump-ramp gate) and a_strge1 (swinging barn doors)
        let Some(mut a01) = load_test_session_mode("a01", GameMode::Race, false) else {
            return;
        };
        let gate_idx = a01
            .world
            .gates
            .iter()
            .position(|g| g.model_file.contains("aaedrjp1"))
            .expect("a01 must register aaedrjp1 as an interactive GateInstance");
        let door_ci = a01.world.gates[gate_idx]
            .collider_idx
            .expect("aaedrjp1 gate must link to its moving door-leaf collider");

        let gate_pos = a01.world.mesh_colliders[door_ci].center;
        // Static side jump ramps must be in a separate permanent collider from the door leaves
        let ramp_mc = a01
            .world
            .mesh_colliders
            .iter()
            .enumerate()
            .find(|(ci, mc)| *ci != door_ci && mc.name == "aaedrjp1.stf")
            .expect("aaedrjp1 static jump ramps must remain in a separate permanent MeshCollider")
            .0;
        assert!(
            !a01.world.mesh_colliders[ramp_mc].floor_tris.is_empty(),
            "aaedrjp1 static jump ramps must retain driveable floor triangles"
        );
        assert!(
            a01.world.mesh_colliders[door_ci].active,
            "aaedrjp1 door leaves must start solid when closed"
        );

        // Approach alone cannot start clip 0. The arena script names Gate1.
        a01.vehicles[0].position = gate_pos;
        a01.world.step_gates_and_switches(FIXED_DT);
        assert_eq!(a01.world.gates[gate_idx].open_progress, 0.);
        assert!(a01.world.trigger_gate("Gate1"));
        for _ in 0..80 {
            a01.world.step_gates_and_switches(FIXED_DT);
        }
        assert!((a01.world.gates[gate_idx].open_progress - 0.5).abs() < 1e-5);
        for _ in 0..80 {
            a01.world.step_gates_and_switches(FIXED_DT);
        }
        assert!(a01.world.gates[gate_idx].open_progress > 0.999);
        assert!(
            !a01.world.mesh_colliders[door_ci].active,
            "open aaedrjp1 door-leaf collider must deactivate so cars drive cleanly through"
        );
        assert!(
            a01.world.mesh_colliders[ramp_mc].active,
            "aaedrjp1 static jump ramps must remain active while the doorway is open"
        );

        // Verify horizontal collision right inside the open doorway returns None
        let ground_y = a01
            .world
            .sample_ground(Vec3::new(gate_pos.x, gate_pos.y + 3.0, gate_pos.z))
            .height;
        let open_hit = a01.world.resolve_horizontal_collision(
            Vec3::new(gate_pos.x, ground_y + 0.5, gate_pos.z),
            1.1,
            0.7,
        );
        assert!(
            open_hit.is_none(),
            "open aaedrjp1 doorway must have zero blocking collision, got {:?}",
            open_hit
        );

        // 2. m03.msa driveable mall doors (a_mldpd1) must also register as animated gates
        if let Some(m03) = load_test_session_mode("m03", GameMode::KillFest, false) {
            assert!(
                m03.world
                    .gates
                    .iter()
                    .any(|g| g.model_file.contains("a_mldpd1")),
                "m03 must register a_mldpd1 doors as interactive gates"
            );
            assert!(
                !m03.world
                    .gates
                    .iter()
                    .any(|g| g.model_file.contains("a_mldpt3")),
                "m03 static department-store building a_mldpt3 must not lift as a gate"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave47_codex_p0_physics_surface_traction_support_and_retries() {
        use crate::vehicle::saturate_longitudinal;

        let mut skid = false;
        let mut drive =
            |normal_y| saturate_longitudinal(6000.0, 5000.0, 4500.0, normal_y, &mut skid, true).0;
        assert_eq!(drive(1.0), 5000.0);
        assert_eq!(drive(1.0), 4500.0);
        assert_eq!(drive(0.0), 0.0);
        assert!(skid);
        let mut brake_skid = false;
        assert_eq!(
            saturate_longitudinal(-4000.0, 0.5, 0.3, 1.0, &mut brake_skid, false),
            (-0.5, false)
        );
        assert!(!brake_skid);

        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let hill = sim.world.sample_ground(Vec3::new(1796.0, 62.425, 1812.0));
        assert!(!hill.on_driveable_prop && (hill.normal.y - 0.836).abs() < 0.001);
        for request in [4000.0, -4000.0] {
            let mut skid = false;
            assert_eq!(
                saturate_longitudinal(request, 5000.0, 4500.0, hill.normal.y, &mut skid, true),
                (0.0, true)
            );
            assert!(skid);
        }

        // Equal-mass three-car wedge. Each sweep pushes the centre car back into
        // contact with its first neighbour, exercising all three retries.
        let car = |id, x| {
            VehicleState::spawn(
                id,
                0,
                "test",
                true,
                false,
                VehiclePhysicsSpec::fallback_muscle(),
                Vec3::new(x, 50.0, 100.0),
                Quat::IDENTITY,
            )
        };
        let mut a = car(1, 100.0);
        let mut b = car(2, 100.5);
        b.position.y += 2.0;
        assert!(resolve_vehicle_pair(&mut a, &mut b).is_none());
        b.position.y = 50.0;
        b.position.x = 103.0;
        a.spec.bbox_center.x = 1.0;
        assert!(resolve_vehicle_pair(&mut a, &mut b).is_some());
        assert!(resolve_vehicle_pair_with_iter(&mut a, &mut b, 1).is_none());
        assert!((a.velocity - Vec3::NEG_X * 0.32).length() < 1e-5);
        sim.vehicles = vec![car(1, 100.0), car(2, 101.5), car(3, 103.0)];
        sim.resolve_vehicle_collisions(FIXED_DT);
        let [left, middle, right] = sim.vehicles.as_slice() else {
            unreachable!()
        };
        assert!(left.velocity.x < -8.0 && right.velocity.x > 8.0);
        assert!(
            middle.position.x - left.position.x > 2.09
                && right.position.x - middle.position.x > 2.09
        );
        sim.vehicles = vec![car(1, 100.0), car(2, 101.5), car(3, 103.0)];
        sim.vehicles[0].velocity.x = 20.0;
        sim.vehicles[2].velocity.x = -20.0;
        sim.events.clear();
        sim.resolve_vehicle_collisions(FIXED_DT);
        let mut pairs = std::collections::HashSet::new();
        for event in &sim.events {
            if let SimEvent::VehicleCollision { a_id, b_id, .. } = event {
                assert!(pairs.insert((*a_id, *b_id)));
            }
        }

        assert_eq!(pairs.len(), 2);

        // Force a high closing speed on a retry. Its impulse is scaled but
        // neither vehicle takes a second dose of damage.
        let (mut a, mut b) = (car(1, 100.0), car(2, 101.5));
        a.velocity.x = 30.0;
        let (impact, damage_a, damage_b) =
            resolve_vehicle_pair_with_iter(&mut a, &mut b, 2).unwrap();
        assert_eq!((impact, damage_a, damage_b), (30.0, 0.0, 0.0));
        assert!((b.velocity.x - a.velocity.x - (30.4 * 1.6 * 1.4 - 30.0 + 5.8)).abs() < 0.001);

        for (level, x, z, id, friction, rr, audio) in [
            ("m02", 2040.0, 2040.0, "RF", 1.9, 0.20, "Packed-Dirt"),
            ("m13", 2040.0, 2040.0, "SW", 1.0, 6.0, "Snow"),
            ("m13", 2040.0, 2008.0, "SM", 1.0, 0.20, "Snow"),
            ("m09", 1518.0, 944.0, "VZ", 2.1, 0.01, "Paved-Road"),
            ("m01", 2488.0, 2056.0, "A_", 2.1, 0.01, "Metal"),
            ("a01", 2251.375, 1615.0, "DY", 1.7, 0.50, "Packed-Dirt"),
        ] {
            let world = load_test_session(level).unwrap().world;
            let slot = world.terrain.sample(x, z).unwrap().surface_index as usize;
            assert!(world.terrain.textures[slot].name[1..3].eq_ignore_ascii_case(id));
            let contact = world.sample_ground(Vec3::new(x, 0.0, z));
            assert_eq!(
                (contact.friction, contact.rolling_resistance),
                (friction, rr),
                "{level} {id}"
            );
            assert_eq!(
                world.surface_def(contact.surface_index).unwrap().name,
                audio
            );
            if level == "a01" {
                // Both narrow side ramps on aaedrjp1 reach a 45-degree lip
                // at Y=50. Carry entry momentum past the gate without hitting
                // the skirts bordering the deck.
                for x in [2456.84, 2432.34] {
                    let mut launch = car(1, x);
                    launch.reset_at(Vec3::new(x, 40.0, 2088.0), Quat::IDENTITY);
                    launch.velocity.z = 35.0;
                    let input = VehicleInput {
                        throttle: 1.0,
                        ..Default::default()
                    };
                    for _ in 0..80 {
                        let ev = step_vehicle(&mut launch, input, &world, FIXED_DT);
                        assert_eq!(ev.wall_impact_speed, 0.0);
                    }
                    assert!(
                        launch.position.y > 50.0 && launch.position.z > 2112.0 && !launch.grounded
                    );
                }
                // Midpoint of the first ra22_a22 cubic, still on DY.
                let z = 1624.875;
                assert_eq!(
                    world.terrain.sample(x, z).unwrap().surface_index as usize,
                    slot
                );
                let road = world.sample_ground(Vec3::new(x, 0.0, z));
                assert_eq!(
                    (road.friction, road.rolling_resistance, road.damage_per_sec),
                    (2.1, 0.01, 0.0)
                );
                let dirt = world.sample_ground(Vec3::new(2392.0, 0.0, 1816.0));
                assert_eq!((dirt.friction, dirt.rolling_resistance), (1.9, 0.03));
            }
        }

        let mine = load_test_session("m08").unwrap().world;
        assert!(
            mine.mesh_colliders
                .iter()
                .any(|m| m.name == "a_micrf1.stf" && !m.is_support)
        );
        let floor = mine.sample_ground(Vec3::new(1680.0, 47.0, 1296.0));
        assert!(!floor.on_driveable_prop && (floor.height - 1.0).abs() < 0.01);

        let mut bridge = load_test_session("m04").unwrap().world;
        let under = Vec3::new(2224.0, 57.0, 1984.0);
        let ground = bridge.sample_ground(under);
        let deck = bridge.sample_ground(under.with_y(69.0));
        assert!(!ground.on_driveable_prop && (ground.height - 40.75).abs() < 0.01);
        assert!(deck.on_driveable_prop && (deck.height - 60.75).abs() < 0.01);
        assert_eq!(
            (deck.friction, deck.rolling_resistance, deck.surface_index),
            (
                ground.friction,
                ground.rolling_resistance,
                ground.surface_index
            )
        );
        assert_eq!(deck.damage_per_sec, 0.0);
        let mut jumper = car(1, under.x);
        jumper.reset_at(under, Quat::IDENTITY);
        jumper.grounded = false;
        jumper.velocity = Vec3::Y * 10.0;
        step_vehicle(&mut jumper, VehicleInput::default(), &bridge, FIXED_DT);
        assert!(jumper.position.y <= under.y + 10.0 * FIXED_DT && !jumper.grounded);

        for _ in 0..8 {
            step_vehicle(&mut jumper, VehicleInput::default(), &bridge, FIXED_DT);
            assert!(jumper.position.y + jumper.spec.bbox_max.y <= 58.751 && !jumper.grounded);
        }
        assert!(jumper.velocity.y <= 0.0);

        // A flat inverted strike has no grounded wheels. Only the roof
        // contributes the 625 closing-speed and 1875 inverted damage terms.
        let mut roof = car(4, 2224.0);
        roof.reset_at(
            under.with_y(ground.height + roof.spec.bbox_max.y - 0.05),
            Quat::from_rotation_z(std::f32::consts::PI),
        );
        roof.grounded = false;
        roof.velocity.y = -25.0;
        let armor = roof.armor;
        step_vehicle(&mut roof, VehicleInput::default(), &bridge, FIXED_DT);
        assert!(!roof.grounded);
        assert!((armor - roof.armor - 2500.0).abs() < 0.01);

        // The horizontal collision API takes feet, so a one-metre rail
        // catches a walking pedestrian even though their head clears it.
        let feet = under.with_y(ground.height);
        bridge.box_colliders.push(world::SolidBoxCollider {
            center: feet + Vec3::new(0.0, 0.5, 0.65),
            half_extents: Vec3::new(2.0, 0.5, 0.1),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 2.1,
        });
        let mut ped = PedestrianState {
            position: feet,
            ..Default::default()
        };
        ped.step(
            PedestrianInput {
                move_forward: 1.0,
                ..Default::default()
            },
            &bridge,
            FIXED_DT,
        );
        assert!((ped.position.z - feet.z).abs() < 0.001);
    }

    // Keep the real terrain sampler, materials, chassis geometry and weapon
    // catalog. A clear test strip makes acceleration independent of scenery.
    fn wave49_test_strip() -> Option<SimSession> {
        let mut sim = load_test_session("m10")?;
        sim.world.clear_objects();
        sim.world.water_level = 0.0;
        for tile in &mut sim.world.terrain.tiles {
            tile.heights.fill(1000);
        }
        Some(sim)
    }

    fn drive_ticks(v: &mut VehicleState, world: &SimWorld, input: VehicleInput, ticks: usize) {
        for _ in 0..ticks {
            step_vehicle(v, input, world, FIXED_DT);
            assert!(v.position.is_finite() && v.velocity.is_finite() && v.rotation.is_finite());
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave295_nobody_steps_out_of_a_craft_high_up() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        for file in ["ufogen01.vdf", "helgen01.vdf"] {
            let Some(mut sim) = wave49_test_strip() else {
                return;
            };
            let vfs = LocalDirProvider::open(&dir).unwrap();
            let (spec, _, _, _) = load_vehicle_spec_and_loadout(file, &vfs, &sim.catalog, false);
            sim.cheat_freeze_ai = true;
            sim.vehicles.truncate(1);
            sim.vehicle_weapons.truncate(1);
            sim.vehicles[0].spec = spec;
            sim.vehicles[0].reset_at(Vec3::new(2064., 10., 1520.), Quat::IDENTITY);
            let run = |sim: &mut SimSession, cmd: &PlayerCommand, ticks: usize| {
                for _ in 0..ticks {
                    sim.step(FIXED_DT, cmd);
                }
            };
            let out = PlayerCommand {
                toggle_exit_enter: true,
                ..Default::default()
            };
            let mut climb = PlayerCommand::default();
            climb.vehicle.handbrake = true;
            run(&mut sim, &climb, 240);
            run(&mut sim, &out, 1);
            assert_ne!(sim.player_control, ControlMode::OnFoot, "{file} high up");
            run(&mut sim, &PlayerCommand::default(), 800);
            sim.vehicles[0].velocity = Vec3::Z * 9.;
            run(&mut sim, &out, 1);
            assert_eq!(sim.player_control, ControlMode::OnFoot, "{file} low");
            run(&mut sim, &PlayerCommand::default(), 320);
            assert!(sim.pedestrian.health > 0., "{file}");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave49_operable_hidden_disc_chassis_physics() {
        use ChassisLocomotion::{GiantRobot, HoverAircraft, TurretBunker, Wheeled};
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let (bunker, mounts, _, _) =
            load_vehicle_spec_and_loadout("t14bnk02.vdf", &vfs, &sim.catalog, false);
        let laser = mounts
            .iter()
            .find(|s| s.class == WeaponClass::Laser)
            .unwrap();
        assert_eq!(laser.mount, "Left#2");
        let high = bunker.mount_local(&laser.mount, false);
        assert_eq!(high, bunker.mount_local("Top1", false));
        assert!(high.y > bunker.mount_local("Left", false).y);
        let start = Vec3::new(2064.0, 10.0, 1520.0);
        let idle = VehicleInput::default();
        let go = VehicleInput {
            throttle: 1.0,
            ..idle
        };
        let steer = VehicleInput { steer: 1.0, ..idle };
        let lift = VehicleInput {
            handbrake: true,
            ..idle
        };
        for (file, name, kind, gun_count) in [
            ("ufogen01.vdf", "UFO", HoverAircraft, 4),
            ("helgen01.vdf", "Attack Helicopter", HoverAircraft, 4),
            ("rbtgen01.vdf", "'82rina Robot", GiantRobot, 4),
            ("t07rank.vdf", "Rank's Drill Rig", Wheeled, 4),
            ("bnkgen01.vdf", "Area 49 Bunker", TurretBunker, 2),
            ("t24bnkr.vdf", "Police Bunker", TurretBunker, 2),
        ] {
            let (spec, slots, _, _) =
                load_vehicle_spec_and_loadout(file, &vfs, &sim.catalog, false);
            assert_eq!(spec.locomotion, kind, "{file}");
            assert_eq!(spec.name, name);
            assert!(!spec.weapon_hardpoints.is_empty(), "{file}");
            let mut v = VehicleState::spawn(1, 0, name, true, true, spec, start, Quat::IDENTITY);
            drive_ticks(&mut v, &sim.world, idle, 160);
            let mut guns = 0;
            for mut slot in slots {
                let mut shots = Vec::new();
                let mut hazards = Vec::new();
                let mut events = Vec::new();
                let mut next_id = 1;
                let angles: &[f32] = if slot.turreted {
                    &[0.0, std::f32::consts::FRAC_PI_2, std::f32::consts::PI]
                } else {
                    &[0.0]
                };
                for &angle in angles {
                    slot.turret_yaw = angle;
                    slot.cooldown = 0.0;
                    assert!(fire_weapon_slot(
                        &mut slot,
                        &v,
                        None,
                        false,
                        &sim.world,
                        &mut next_id,
                        &mut shots,
                        &mut hazards,
                        &mut events
                    ));
                    if let Some(hazard) = hazards.last() {
                        assert!(
                            (v.rotation.inverse() * (hazard.position - v.position)).z
                                < v.spec.bbox_min.z
                        );
                        continue;
                    }
                    let shot = shots.last().expect("gun must launch a projectile");
                    let local = v.rotation.inverse() * (shot.position - v.position);
                    assert!(
                        local.cmplt(v.spec.bbox_min).any() || local.cmpgt(v.spec.bbox_max).any(),
                        "{file} {} fired inside the hull at {local:?}",
                        slot.mount
                    );
                    if angle == 0.0 {
                        if kind == GiantRobot {
                            let expected = if guns < 2 { 9.13 } else { 13.44 };
                            assert!((local.y - expected).abs() < 0.05, "{local:?}");
                        }
                        guns += 1;
                    }
                }
            }
            assert_eq!(guns, gun_count, "{file}");
            if kind != Wheeled {
                let mut pivot = v.clone();
                drive_ticks(&mut pivot, &sim.world, steer, 80);
                assert!(pivot.yaw < -1.0 && pivot.up().y > 0.99);
                assert!((pivot.position - start).with_y(0.0).length() < 0.01);
            }
            match kind {
                HoverAircraft => {
                    let (height, speed) = if name == "UFO" {
                        (3.0, 55.0)
                    } else {
                        (3.5, 48.0)
                    };
                    assert!((v.position.y - start.y - height).abs() < 0.05);
                    let mut under = v.clone();
                    sim.world.box_colliders.push(world::SolidBoxCollider {
                        center: start + Vec3::Y * 14.0,
                        half_extents: Vec3::new(20.0, 1.0, 20.0),
                        rotation: Quat::IDENTITY,
                        inv_rotation: Quat::IDENTITY,
                        bounding_radius_xz: 30.0,
                    });
                    drive_ticks(&mut under, &sim.world, lift, 160);
                    assert!(
                        under.position.y > v.position.y
                            && under.position.y + under.spec.bbox_max.y <= start.y + 13.0
                    );
                    sim.world.box_colliders.clear();
                    drive_ticks(&mut v, &sim.world, lift, 400);
                    assert!((v.position.y - start.y - 42.0).abs() < 0.1);
                    drive_ticks(&mut v, &sim.world, idle, 480);
                    assert!((v.position.y - start.y - height).abs() < 0.1);
                    v.no2_timer = 1.0;
                    drive_ticks(&mut v, &sim.world, go, 40);
                    assert!(v.position.y > start.y + height + 3.0 && v.pitch > 0.05);
                    drive_ticks(&mut v, &sim.world, go, 280);
                    assert!((v.speed_mps - speed).abs() < 1.0 && v.position.z > start.z + 90.0);
                    drive_ticks(&mut v, &sim.world, VehicleInput { steer: 1.0, ..go }, 32);
                    assert!(v.roll > 0.1 && v.yaw < -0.4);
                    assert!(!v.grounded && !v.skidding && !v.wheel_skidding.contains(&true));
                    v.reset_at(start, Quat::IDENTITY);
                    drive_ticks(&mut v, &sim.world, VehicleInput { brake: 1.0, ..idle }, 80);
                    assert!(v.velocity.z < -10.0 && v.gear == -1);
                }
                GiantRobot => {
                    assert!((17.5..18.5).contains(&v.spec.bbox_max.y));
                    v.rotation = Quat::from_rotation_z(2.9);
                    v.angular_velocity.z = 4.0;
                    drive_ticks(&mut v, &sim.world, go, 240);
                    assert!(v.grounded && !v.overturned && v.up().y > 0.999);
                    assert!((v.speed_mps - 24.0).abs() < 0.2 && v.position.z > start.z + 40.0);
                }
                Wheeled => {
                    assert_eq!(v.spec.engine_power, 1423.0);
                    drive_ticks(&mut v, &sim.world, go, 320);
                    assert!(v.speed_mps > 10.0 && v.position.z > start.z + 25.0);
                    drive_ticks(&mut v, &sim.world, VehicleInput { steer: 1.0, ..go }, 120);
                    assert!(v.up().y > 0.7 && !v.overturned);
                }
                TurretBunker => {
                    v.velocity = Vec3::splat(10.0);
                    drive_ticks(&mut v, &sim.world, VehicleInput { steer: 1.0, ..go }, 320);
                    assert!(v.position.distance(start) < 0.01 && v.velocity == Vec3::ZERO);
                    assert!(v.grounded && v.up().y > 0.999 && v.yaw.abs() > 0.4);
                    let mut ram = sim.vehicles[0].clone();
                    ram.reset_at(start + Vec3::X, Quat::IDENTITY);
                    ram.velocity.x = -20.0;
                    assert!(resolve_vehicle_pair_with_iter(&mut v, &mut ram, 1).is_some());
                    assert!(v.position.distance(start) < 0.01 && v.velocity == Vec3::ZERO);
                }
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave49_wheel_travel_steering_skid_and_idle_release() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let start = Vec3::new(2064.0, 10.0, 1520.0);
        let idle = VehicleInput::default();
        let mut spec = VehiclePhysicsSpec::fallback_muscle();
        spec.wheel_offsets[0].y = 0.2;
        let mut v = VehicleState::spawn(1, 0, "Test", true, true, spec, start, Quat::IDENTITY);
        assert!((v.prev_wheel_comp[0] - 0.0884).abs() < 1e-5);
        v.prev_wheel_comp.fill(0.0);
        v.reset_at(start, Quat::IDENTITY);
        assert!((v.prev_wheel_comp[0] - 0.0884).abs() < 1e-5);
        let turn = VehicleInput { steer: 1.0, ..idle };
        drive_ticks(&mut v, &sim.world, turn, 1);
        assert!((v.steer_angle.to_degrees() - 4.05).abs() < 0.001);
        drive_ticks(
            &mut v,
            &sim.world,
            VehicleInput {
                steer: -1.0,
                ..idle
            },
            1,
        );
        assert_eq!(v.steer_axis, -0.3);
        drive_ticks(
            &mut v,
            &sim.world,
            VehicleInput {
                steer_is_analog: true,
                ..idle
            },
            1,
        );
        assert_eq!(v.steer_axis, 0.0);
        drive_ticks(
            &mut v,
            &sim.world,
            VehicleInput {
                handbrake: true,
                ..idle
            },
            1,
        );
        assert!(v.wheel_skidding[2] && v.wheel_skidding[3] && !v.skidding);
        v.reset_at(start, Quat::IDENTITY);
        v.velocity.z = 2.0;
        drive_ticks(&mut v, &sim.world, VehicleInput { brake: 1.0, ..idle }, 1);
        assert_eq!(v.gear, -1);
        v.velocity.z = -2.0;
        drive_ticks(
            &mut v,
            &sim.world,
            VehicleInput {
                throttle: 1.0,
                ..idle
            },
            1,
        );
        assert_eq!(v.gear, 1);

        // A planar 10% grade through a regen zone. Check the very first
        // tick in both directions, including a rollback in forward gear.
        for tile in &mut sim.world.terrain.tiles {
            let n = tile.grid_dim as usize;
            for (i, h) in tile.heights.iter_mut().enumerate() {
                *h = 1000 + (i / n * 320 / (n - 1)) as u16;
            }
        }
        let slope = sim.world.sample_ground(start);
        assert!((slope.normal.y - 0.995).abs() < 0.001);
        let pos = start.with_y(slope.height);
        sim.world.regen_pads.push(world::RegenPad {
            position: pos,
            radius: 5.0,
        });
        v.spec = VehiclePhysicsSpec::fallback_muscle();
        v.reset_at(pos, Quat::from_rotation_x(-0.1_f32.atan()));
        drive_ticks(&mut v, &sim.world, idle, 320);
        assert!(v.position.distance(pos) < 0.05 && v.speed_mps < 0.01);
        for sign in [-1.0_f32, 1.0] {
            let mut launch = v.clone();
            let input = VehicleInput {
                throttle: sign.max(0.0),
                brake: (-sign).max(0.0),
                ..idle
            };
            drive_ticks(&mut launch, &sim.world, input, 1);
            assert!(launch.velocity.z * sign > 0.01);
            drive_ticks(&mut launch, &sim.world, input, 39);
            assert!((launch.position.z - pos.z) * sign > 0.3);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave49_wall_spin_air_arc_and_water_drag() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let start = Vec3::new(2064.0, 10.0, 1520.0);
        let idle = VehicleInput::default();
        let mut car = VehicleState::spawn(
            1,
            0,
            "Test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            start,
            Quat::IDENTITY,
        );
        car.velocity.z = 20.0;
        let mut wet = car.clone();
        drive_ticks(&mut car, &sim.world, idle, 1);
        sim.world.water_level = start.y + 0.3;
        wet.threats.fire_timer = 1.0;
        drive_ticks(&mut wet, &sim.world, idle, 1);
        assert!(wet.in_water && wet.threats.fire_timer == 1.0 - FIXED_DT);
        assert!(wet.velocity.z < car.velocity.z);

        // A free arc has no tire forces or artificial pitch damping.
        sim.world.water_level = 0.0;
        let air = start + Vec3::Y * 6.0;
        car.reset_at(air, Quat::IDENTITY);
        car.spec.coef_drag = 0.0;
        car.velocity = Vec3::new(0.0, 8.0, 20.0);
        car.angular_velocity.x = -0.2;
        drive_ticks(&mut car, &sim.world, idle, 40);
        assert!(!car.grounded && !car.skidding);
        assert!((car.position.y - air.y - 1.55).abs() < 0.05);
        assert!((car.pitch + 0.1).abs() < 0.01);
        drive_ticks(&mut car, &sim.world, idle, 240);
        assert!(car.grounded && car.up().y > 0.9 && car.velocity.y.abs() < 1.0);

        // While airborne the nose swings into a wall even with no lateral
        // CG velocity. Only an impulse at the moving contact can slow yaw.
        car.reset_at(air, Quat::IDENTITY);
        car.angular_velocity.y = 3.0;
        sim.world.box_colliders.push(world::SolidBoxCollider {
            center: air + Vec3::new(1.3, 0.7, 1.55),
            half_extents: Vec3::new(0.2, 0.7, 0.4),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 0.5,
        });
        drive_ticks(&mut car, &sim.world, idle, 1);
        assert!(car.velocity.x < -0.5 && car.angular_velocity.y < 3.0);
    }

    #[test]
    fn wave49_rig_stub_fallback_is_scoped_to_its_cdf() {
        let vdf = i82_formats::ascii::VehicleDef::default();
        let cdf = parse_cdf(
            "Entity_Data {
}
Chassis_Data {
Weight = 18800
Engine_Power = 1
Rear_Differential = 0
Springs = 0
}",
        )
        .unwrap();
        let rig = VehiclePhysicsSpec::from_vdf_cdf("t07rank.vdf", &vdf, "CXMINDR2.CDF", &cdf);
        assert_eq!(
            (rig.engine_power, rig.rear_differential, rig.springs),
            (1423.0, 5.2, 1.3)
        );
        let car = VehiclePhysicsSpec::from_vdf_cdf("car.vdf", &vdf, "car.cdf", &cdf);
        assert_eq!(car.locomotion, ChassisLocomotion::default());
        assert_eq!(car.engine_power, 260.0);
    }

    #[test]
    fn wave52_mass_split_ram_arc_and_cutter_rate() {
        let car = |id, z: f32, pounds: f32| {
            let mut spec = VehiclePhysicsSpec::fallback_muscle();
            spec.mass_kg = pounds * 0.454_545;
            VehicleState::spawn(id, 0, "test", true, true, spec, Vec3::Z * z, Quat::IDENTITY)
        };
        let mut bus = car(1, 0.0, 25000.0);
        let mut small = car(2, 5.0, 3200.0);
        bus.velocity.z = 25.0;
        let momentum = bus.spec.mass_kg * bus.velocity.z;
        let (impact, da, db) = resolve_vehicle_pair(&mut bus, &mut small).unwrap();
        assert_eq!(impact, 25.0);
        // 0x101e16d1 counts 0.4 m/s more than the cars close in with.
        assert!((small.velocity.z - bus.velocity.z - 15.64).abs() < 0.001);
        assert!(
            (bus.velocity.z * bus.spec.mass_kg + small.velocity.z * small.spec.mass_kg - momentum)
                .abs()
                < 0.1
        );
        assert!(bus.velocity.z > 20.0 && small.velocity.z > 35.0);
        assert!((da + db - 4194.05).abs() < 0.01);
        assert!((db / da - 25000.0 / 3200.0).abs() < 0.001);

        let mut ram = car(1, 0.0, 3200.0);
        ram.spec.has_front_bumper = true;
        ram.velocity.z = 25.0;
        let mut other = car(2, 5.0, 3200.0);
        let (_, da, db) = resolve_vehicle_pair(&mut ram, &mut other).unwrap();
        assert!((da - 419.4).abs() < 0.01 && (db - 6291.07).abs() < 0.01);
        for (z, pass, dt, expected) in [
            (5.0, 0, FIXED_DT, 130.0),
            (5.0, 0, FIXED_DT * 2.0, 260.0),
            (-5.0, 0, FIXED_DT, 0.0),
            (5.0, 1, FIXED_DT, 0.0),
        ] {
            let mut cutter = car(1, 0.0, 3200.0);
            cutter.spec.has_carbide_cutters = true;
            cutter.contact_damage_bonus = 10400.0;
            let mut target = car(2, z, 3200.0);
            if pass > 0 {
                let (_, da, db) =
                    resolve_vehicle_pair_with_iter(&mut cutter, &mut target, pass).unwrap();
                assert_eq!((da, db), (0., expected));
                continue;
            }
            let mut sim = SimSession::from_arena(
                "empty",
                &MsaLevel::default(),
                flat_terrain(),
                &i82_vfs::MemoryOverlayProvider::new(),
                None,
            );
            cutter.position += Vec3::splat(80.);
            target.position += Vec3::splat(80.);
            let armor = target.armor;
            sim.vehicles = vec![cutter, target];
            sim.resolve_vehicle_collisions(dt);
            let cut = sim.events.iter().any(|event| {
                matches!(
                    event,
                    SimEvent::VehicleCollision {
                        carbide_cutters: true,
                        ..
                    }
                )
            });
            assert_eq!(
                (armor - sim.vehicles[1].armor, cut),
                (expected, expected > 0.)
            );
        }

        // A banked car hit off-center must respond in all inertia axes.
        let mut tilted = car(1, 0.0, 3200.0);
        tilted.rotation = Quat::from_rotation_z(0.35);
        tilted.velocity.z = 12.0;
        let mut other = car(2, 5.0, 3200.0);
        other.position.x = 0.8;
        resolve_vehicle_pair(&mut tilted, &mut other).unwrap();
        assert!(tilted.angular_velocity.x.abs() > 0.01);
        assert!(tilted.angular_velocity.length() <= 5.001);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_fleet_inertia_steering_and_hill_starts() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for tile in &mut sim.world.terrain.tiles {
            let n = tile.grid_dim as usize;
            for (i, h) in tile.heights.iter_mut().enumerate() {
                *h = 1000 + (i / n * 640 / (n - 1)) as u16;
            }
        }
        let start = Vec3::new(
            2064.0,
            sim.world
                .sample_ground(Vec3::new(2064.0, 0.0, 1520.0))
                .height,
            1520.0,
        );
        let pitch = Quat::from_rotation_x(-0.2_f32.atan());
        for name in [
            "lnsstock.vdf",
            "palstock.vdf",
            "litstock.vdf",
            "busstock.vdf",
            "golstock.vdf",
        ] {
            let (spec, _, _, _) = load_vehicle_spec_and_loadout(name, &vfs, &sim.catalog, false);
            let ext = (spec.bbox_max - spec.bbox_min) * 0.5;
            let yaw = spec.mass_kg / 3.0 * (ext.x * ext.x + ext.z * ext.z);
            assert!((spec.inertia_dyn.y - yaw).abs() < 0.01, "{name}");
            let mut v = VehicleState::spawn(1, 0, name, true, true, spec, start, pitch);
            let gas = VehicleInput {
                throttle: 1.0,
                ..Default::default()
            };
            drive_ticks(&mut v, &sim.world, gas, 1);
            assert!(
                v.grounded && v.velocity.dot(v.forward()) > 0.0,
                "{name} on 20% grade"
            );
            v.reset_at(start, pitch);
            v.velocity = v.forward() * 60.0;
            drive_ticks(
                &mut v,
                &sim.world,
                VehicleInput {
                    steer: 1.0,
                    steer_is_analog: true,
                    ..gas
                },
                1,
            );
            assert!((v.steer_angle.to_degrees() - 4.5).abs() < 0.001, "{name}");
        }
        let spec = VehiclePhysicsSpec::fallback_muscle();
        let rated = spec.engine_power * 746.0;
        let factor = vehicle::engine_power_watts(&spec, 1050.0, 1, true) / rated;
        assert!((factor - 62.629_875).abs() < 0.001);
        assert_eq!(vehicle::engine_power_watts(&spec, 6500.0, 4, false), 0.0);
        let (bumper, _, _, bonus) =
            load_vehicle_spec_and_loadout("a49guard.vdf", &vfs, &sim.catalog, false);
        assert!(bumper.has_front_bumper && !bumper.has_carbide_cutters && bonus == 0.0);
        let (mut cutters, mut weapons, mut specials, mut rate) =
            load_vehicle_spec_and_loadout("t07a2.vdf", &vfs, &sim.catalog, false);
        assert!(!cutters.has_front_bumper && cutters.has_carbide_cutters && rate == 10400.0);
        apply_map_restrictions(
            &i82_formats::ascii::MapWeaponRestrictions {
                no_bumpers: true,
                ..Default::default()
            },
            &mut cutters,
            &mut weapons,
            &mut specials,
            &mut rate,
        );
        assert!(!cutters.has_carbide_cutters && rate == 0.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_hill_start_on_each_retail_arena_material() {
        // Interior points of 16 m MRM triangles with 27-29% uphill
        // grades. Isolate terrain and road grip from buildings and water.
        let points = [
            (1908.64, 2292.64),
            (1652.64, 1972.64),
            (1508.64, 2532.64),
            (2084.64, 1876.64),
            (2100.64, 1012.64),
            (1988.64, 1908.64),
            (1396.64, 1092.64),
            (2020.64, 1540.64),
            (2084.64, 1876.64),
            (1924.64, 2020.64),
            (2020.64, 2212.64),
            (1908.64, 2292.64),
            (2164.64, 2084.64),
            (1508.64, 2532.64),
            (1396.64, 1092.64),
        ];
        for (i, (x, z)) in points.into_iter().enumerate() {
            let level = format!("m{:02}", i + 1);
            let Some(mut sim) = load_test_session(&level) else {
                return;
            };
            sim.world.box_colliders.clear();
            sim.world.mesh_colliders.clear();
            sim.world.water_level = 0.0;
            let surface = sim.world.sample_ground(Vec3::new(x, 0.0, z));
            let up = surface.normal;
            let grade = up.with_y(0.0).length() / up.y;
            assert!((0.27..0.29).contains(&grade), "{level} grade {grade}");
            let heading = (-up.x).atan2(-up.z);
            let rotation = Quat::from_rotation_y(heading) * Quat::from_rotation_x(-grade.atan());
            let v = &mut sim.vehicles[0];
            v.reset_at(Vec3::new(x, surface.height, z), rotation);
            let uphill = v.forward();
            let gas = VehicleInput {
                throttle: 1.0,
                ..Default::default()
            };
            drive_ticks(v, &sim.world, gas, 16);
            assert!(
                v.velocity.dot(uphill) > 0.0 && v.up().dot(up) > 0.95,
                "{level} grade {grade} velocity {:?}",
                v.velocity
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_box_cap_landing_and_rotating_roof() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let top = Vec3::new(2064.0, 20.0, 1520.0);
        sim.world.box_colliders.push(world::SolidBoxCollider {
            center: top - Vec3::Y,
            half_extents: Vec3::new(6.0, 1.0, 6.0),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 8.5,
        });
        let mut v = VehicleState::spawn(
            1,
            0,
            "test",
            true,
            true,
            VehiclePhysicsSpec::fallback_muscle(),
            top + Vec3::Y * 0.22,
            Quat::IDENTITY,
        );
        v.velocity.y = -19.0;
        drive_ticks(&mut v, &sim.world, VehicleInput::default(), 1);
        assert!(v.grounded && v.position.distance(top) < 0.001 && v.velocity.y.abs() < 0.001);
        drive_ticks(&mut v, &sim.world, VehicleInput::default(), 12);
        assert!(v.position.distance(top) < 0.05 && v.up().y > 0.99);

        let underside = top.y - 2.0;
        v.reset_at(
            top.with_y(underside - v.spec.bbox_max.y - 0.01),
            Quat::IDENTITY,
        );
        v.angular_velocity.x = -2.0;
        drive_ticks(&mut v, &sim.world, VehicleInput::default(), 1);
        let nose = v.position + v.rotation * (v.spec.bbox_max - Vec3::new(0.06, 0.0, 0.08));
        assert!(nose.y <= underside + 0.001 && !v.grounded);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave296_shots_bend_towards_a_car_ahead() {
        // The stock roof rocket leaves above the roof of every ordinary car.
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        sim.cheat_freeze_ai = true;
        let slot = WeaponSlot::from_wdf(sim.catalog.get("grlfirit").unwrap(), "Top");
        assert!(slot.aim_assisted());
        let missile = WeaponSlot::from_wdf(sim.catalog.get("grlirmis").unwrap(), "Top");
        assert!(!missile.aim_assisted());
        let me = sim.vehicles[0].clone();
        let fly = |ahead: f32, side: f32| {
            let mut other = me.clone();
            other.id = 77;
            other.position += me.forward() * ahead + me.right() * side;
            let mut shots = vec![];
            assert!(crate::weapons::fire_weapon_slot(
                &mut slot.clone(),
                &me,
                Some(&other),
                false,
                &sim.world,
                &mut 1,
                &mut shots,
                &mut vec![],
                &mut vec![],
            ));
            let dir = shots[0].velocity.normalize();
            (
                dir,
                other
                    .hull_intersection(shots[0].position, dir * (ahead + 5.))
                    .is_some(),
            )
        };
        let (dir, hit) = fly(15., 0.);
        assert!(hit && dir.y < -0.02, "{dir:?}");
        // More than about 7.5 degrees aside the search finds nobody.
        let (dir, hit) = fly(15., 4.);
        assert!(!hit && dir.dot(me.forward()) > 0.99999, "{dir:?}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave296_shots_leave_the_end_of_the_barrel() {
        let Some(sim) = wave49_test_strip() else {
            return;
        };
        let mut car = sim.vehicles[0].clone();
        car.reset_at(Vec3::new(2064., 25., 1520.), Quat::from_rotation_y(0.7));
        let place = |slot: &WeaponSlot| {
            let mount = car.spec.muzzle_local_for_mount(&slot.mount, slot.turreted);
            let tip = slot.muzzle(&car, slot.bore(&car), &sim.world);
            car.rotation.inverse() * (tip - car.position) - mount
        };
        // The turret carries its barrel round.
        let (_, wdf) = sim
            .catalog
            .by_id
            .iter()
            .find(|(_, w)| {
                w.yaw_rate.is_some() && WeaponClass::classify(&w.id, &w.name) == WeaponClass::Cannon
            })
            .expect("a turreted cannon");
        let mut slot = WeaponSlot::from_wdf(wdf, "Top_Turret");
        let ahead = place(&slot);
        assert!(ahead.y > 0.3 && ahead.z > 1.5, "{ahead}");
        slot.turret_yaw = std::f32::consts::FRAC_PI_2;
        let beside = place(&slot);
        assert!((beside.y - ahead.y).abs() < 1e-4, "{beside}");
        assert!((beside.x - ahead.z).abs() < 1e-4, "{beside}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_mortar_mount_rocket_and_karpoon_launch() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model =
            i82_formats::sbx::SbxModel::parse(&vfs.read_bytes("gmortar.sbx").unwrap()).unwrap();
        let bore = model
            .world_transform(model.find_node("GMOP1_PF").unwrap())
            .z_axis
            .truncate()
            .normalize();
        assert!((bore.y.asin().to_degrees() - 44.401_57).abs() < 0.001);
        let mut shooter = sim.vehicles[0].clone();
        shooter.reset_at(Vec3::new(2064.0, 25.0, 1520.0), Quat::from_rotation_z(0.3));
        shooter.velocity = Vec3::new(4.0, 3.0, 35.0);
        for (name, class, life, expected) in [
            (
                "gmortar",
                WeaponClass::Mortar,
                15.0,
                shooter.velocity + shooter.rotation * bore * 25.0,
            ),
            (
                "grlfirit",
                WeaponClass::Rocket,
                4.0,
                shooter.forward() * 125.0,
            ),
            (
                "gchipkpo",
                WeaponClass::KarpoonChip,
                2.5,
                shooter.velocity + shooter.forward() * 60.0,
            ),
            (
                "ghakarpo",
                WeaponClass::KarpoonHavik,
                140.0 / 60.0,
                shooter.velocity + shooter.forward() * 60.0,
            ),
            (
                "gmakarpo",
                WeaponClass::KarpoonMagma,
                2.5,
                shooter.velocity + shooter.forward() * 60.0,
            ),
        ] {
            let mut slot = WeaponSlot::from_wdf(sim.catalog.get(name).unwrap(), "Top1");
            assert!(fire_weapon_slot(
                &mut slot,
                &shooter,
                None,
                false,
                &sim.world,
                &mut sim.next_id,
                &mut sim.projectiles,
                &mut sim.hazards,
                &mut sim.events
            ));
            let mut shot = sim.projectiles.pop().unwrap();
            assert_eq!(shot.class, class);
            assert!((shot.remaining_life - life).abs() < 0.001);
            assert!(
                shot.velocity.distance(expected) < 0.001,
                "{name} {:?}",
                shot.velocity
            );
            slot.cooldown *= 0.5;
            assert!((slot.recharge_fraction() - 0.5).abs() < 0.001);
            if class == WeaponClass::KarpoonChip {
                // Sweep past the driver entirely in a single update.
                shot.position = shooter.position;
                shot.velocity = Vec3::Z * 60.0;
                sim.vehicles[0].id = 500;
                sim.vehicles[0].occupied = true;
                sim.vehicles[0].spec.shields.air_freshener = false;
                sim.vehicles[0].position = shot.position + Vec3::Z * 6.0 - Vec3::Y * 0.9;
                sim.projectiles.push(shot);
                step_projectiles_and_hazards(
                    0.2,
                    &sim.world,
                    &mut sim.vehicles[..1],
                    &mut sim.projectiles,
                    &mut sim.hazards,
                    &mut sim.active_laser_beams,
                    &mut sim.events,
                );
                assert!(sim.events.iter().any(|ev| matches!(
                    ev,
                    SimEvent::KarpoonHit {
                        class: WeaponClass::KarpoonChip,
                        ..
                    }
                )));
            }
        }
    }

    #[test]
    fn wave358_a_flare_lights_up_burns_and_dies_down() {
        let mut flare = CountermeasureDecoy::launch(Vec3::ZERO, Vec3::Y, true, &mut 7);
        let life = flare.life;
        let glow = [1.0, 0.9, 0.5, 0.15, 0.0].map(|left| {
            flare.ttl = life * left;
            flare.glow()
        });
        for (glow, want) in glow.into_iter().zip([0.0, 0.5, 1.0, 0.5, 0.0]) {
            assert!((glow - want).abs() < 1e-4, "{glow} {want}");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_seeker_change_and_countermeasure_guidance() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        let ir = WeaponSlot::from_wdf(sim.catalog.get("grlirmis").unwrap(), "Front1");
        let radar = WeaponSlot::from_wdf(sim.catalog.get("grradmis").unwrap(), "Front2");
        let mut rear = radar.clone();
        rear.mount = "Back1".to_owned();
        let start = Vec3::new(2064.0, 30.0, 1520.0);
        sim.vehicles[0].reset_at(start, Quat::IDENTITY);
        let mut target = sim.vehicles[1].clone();
        target.occupied = true;
        target.reset_at(start + Vec3::new(40.0, 0.0, 100.0), Quat::IDENTITY);
        assert!(!ir.can_lock(&sim.vehicles[0], &target));
        assert!(radar.can_lock(&sim.vehicles[0], &target));
        assert!(!rear.can_lock(&sim.vehicles[0], &target));
        target.position = start - Vec3::Z * 300.0;
        assert!(!rear.can_lock(&sim.vehicles[0], &target));
        target.position.z += 0.01;
        assert!(rear.can_lock(&sim.vehicles[0], &target));
        target.position = start + Vec3::Z * 100.0;
        sim.vehicles[1] = target.clone();
        sim.vehicle_weapons[0] = vec![ir, radar];
        sim.selected_weapon = 0;
        sim.target_lock.targeted_vehicle_id = Some(target.id);
        sim.update_target_lock(2.0);
        assert!(sim.target_lock.locked);
        sim.selected_weapon = 1;
        sim.update_target_lock(0.1);
        assert!(!sim.target_lock.locked && (sim.target_lock.lock_progress - 0.05).abs() < 1e-6);

        target.spec.shields = vehicle::ShieldFlags::default();
        let mut vehicles = [target];
        let missile = Projectile {
            id: 1,
            class: WeaponClass::IrMissile,
            owner_vehicle_id: sim.vehicles[0].id,
            position: start,
            velocity: Vec3::Z,
            max_speed: 100.0,
            damage: 7500.0,
            splash_radius: 18.75,
            remaining_life: 10.0,
            target_vehicle_id: Some(vehicles[0].id),
            cosmetic: false,
            from_handgun: false,
            flight: Default::default(),
        };
        for is_flare in [true, false] {
            let mut d = CountermeasureDecoy::launch(
                start + Vec3::new(80.0, 0.0, 100.0),
                Vec3::ZERO,
                is_flare,
                &mut sim.effects_rng,
            );
            let mut p = missile.clone();
            if !is_flare {
                p.class = WeaponClass::RadarMissile;
            }
            let mut trial = |d: &CountermeasureDecoy| {
                let mut shot = p.clone();
                let burst =
                    weapons::guide_missile(&mut shot, 0.1, &mut vehicles, std::slice::from_ref(d));
                (shot, burst)
            };
            let (diverted, burst) = trial(&d);
            assert!(!burst && diverted.target_vehicle_id.is_none());
            assert!((diverted.velocity.length() - 6.0).abs() < 1e-5);
            assert!((diverted.velocity.x.atan2(diverted.velocity.z) - 0.01).abs() < 1e-5);
            d.is_flare = !is_flare;
            assert_eq!(trial(&d).0.target_vehicle_id, p.target_vehicle_id);
            d.is_flare = is_flare;
            d.position = start + Vec3::Z * 50.0;
            assert_eq!(trial(&d).0.target_vehicle_id, p.target_vehicle_id);
            d.position = start + Vec3::Z * 151.0;
            assert_eq!(trial(&d).0.target_vehicle_id, p.target_vehicle_id);
            d.position = start + Vec3::Z * 7.99;
            assert!(trial(&d).1);
        }
        let mut p = missile;
        p.target_vehicle_id = None;
        vehicles[0].threats.magma_beacon_timer = 10.0;
        vehicles[0].position = start + Vec3::Z * 301.0;
        weapons::guide_missile(&mut p, FIXED_DT, &mut vehicles, &[]);
        assert_eq!(p.target_vehicle_id, None);
        vehicles[0].position.z -= 2.0;
        weapons::guide_missile(&mut p, FIXED_DT, &mut vehicles, &[]);
        assert_eq!(p.target_vehicle_id, Some(vehicles[0].id));

        vehicles[0].position = start + Vec3::Z * 7.0;
        let before = vehicles[0].armor;
        let mut shots = vec![p];
        step_projectiles_and_hazards(
            FIXED_DT,
            &sim.world,
            &mut vehicles,
            &mut shots,
            &mut sim.hazards,
            &mut sim.active_laser_beams,
            &mut sim.events,
        );
        assert!(shots.is_empty() && vehicles[0].armor < before);

        sim.spawn_remote_decoy(99, false, start, Vec3::Y * 38.0);
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!((sim.decoys[0].ttl - (10.0 - FIXED_DT)).abs() < 1e-5);
        assert!((sim.decoys[0].velocity.y - (38.0 - (7.3 + 3. * 38.) * FIXED_DT)).abs() < 1e-5);
        let speed = sim.decoys[0].velocity.y;
        sim.step(FIXED_DT, &PlayerCommand::default());
        assert!((sim.decoys[0].velocity.y - (speed - FIXED_DT * (7.3 + 3.0 * speed))).abs() < 1e-5);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave52_droppers_sample_one_row_and_respect_vertical_clearance() {
        let Some(mut sim) = wave49_test_strip() else {
            return;
        };
        sim.strip_solo_bots();
        let start = Vec3::new(2064.0, 10.0, 1520.0);
        for name in ["gdoil", "gdfire"] {
            sim.hazards.clear();
            sim.vehicles[0].reset_at(start, Quat::IDENTITY);
            let mut slot = WeaponSlot::from_wdf(sim.catalog.get(name).unwrap(), "Dropper1");
            for z in [0.0, 1.7, 8.0] {
                sim.emitters.begin_tick(FIXED_DT);
                slot.step_cooldown(FIXED_DT);
                sim.vehicles[0].position.z = start.z + z;
                assert!(sim.emitters.fire(
                    &mut slot,
                    &sim.vehicles[0],
                    None,
                    false,
                    &sim.world,
                    &mut sim.next_id,
                    &mut sim.projectiles,
                    &mut sim.hazards,
                    &mut sim.events
                ));
            }
            assert_eq!(sim.hazards.len(), 3);
            let z = |i: usize| sim.hazards[i].position.z;
            assert!((z(1) - z(0) - 1.9).abs() < 0.001);
            assert!((z(2) - z(1) - 4.95).abs() < 0.001);
            sim.hazards.truncate(1);
            sim.hazards[0].arm_delay = 0.0;
            let pos = sim.hazards[0].position;
            sim.vehicles[0].spec.shields.fire_shield = false;
            for height in [1.5, 1.49] {
                sim.vehicles[0].position = pos + Vec3::Y * height;
                step_projectiles_and_hazards(
                    FIXED_DT,
                    &sim.world,
                    &mut sim.vehicles,
                    &mut sim.projectiles,
                    &mut sim.hazards,
                    &mut sim.active_laser_beams,
                    &mut sim.events,
                );
                let flags = &sim.vehicles[0].threats;
                assert_eq!(
                    flags.fire_timer > 0.0 || flags.oil_slick_timer > 0.0,
                    height < 1.5
                );
            }
        }
    }

    fn wave53_bot_strip() -> Option<SimSession> {
        let mut sim = wave49_test_strip()?;
        let origin = Vec3::new(2064.0, 10.0, 1520.0);
        sim.world.nav_mesh = None;
        sim.world.regen_pads.clear();
        sim.vehicles = vec![
            VehicleState::spawn(
                1,
                1,
                "Target",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                origin + Vec3::Z * 8.0,
                Quat::IDENTITY,
            ),
            VehicleState::spawn(
                2,
                2,
                "Griffin Farquar",
                true,
                false,
                VehiclePhysicsSpec::fallback_muscle(),
                origin,
                Quat::IDENTITY,
            ),
        ];
        sim.vehicle_weapons = vec![vec![], vec![]];
        sim.vehicle_specials = vec![vec![], vec![]];
        sim.bots_enabled = true;
        sim.match_team_count = 2;
        sim.set_game_mode(GameMode::KillFest);
        Some(sim)
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave263_poetry_is_a_small_scene_unless_an_enemy_is_near() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        let mut recite = |sim: &mut SimSession| {
            sim.recite();
            let mut said = Vec::new();
            for _ in 0..12 {
                for event in sim.step(FIXED_DT, &PlayerCommand::default()) {
                    if let SimEvent::MissionVo { clip } = event {
                        said.push(clip);
                        sim.voice_length(2. * FIXED_DT);
                    }
                }
            }
            said
        };
        let said = recite(&mut sim);
        assert!(matches!(&said[..], [no] if catalog::POETRY_NOT_NOW.contains(&no.as_str())));
        sim.vehicles[1].destroyed = true;
        let said = recite(&mut sim);
        assert!(
            matches!(&said[..], [ask, poem, thanks] if ask == "gnskyv35.wav"
                && catalog::RETAIL_POEMS.contains(&poem.as_str())
                && catalog::POETRY_THANKS.contains(&thanks.as_str())),
            "{said:?}"
        );
        sim.local_peer_id = Some(7);
        assert!(recite(&mut sim).is_empty());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave263_path_to_target_keeps_the_scripts_speed() {
        let mut sim = load_test_session_mode("t04", GameMode::KillFest, true).unwrap();
        let mut fastest: f32 = 0.;
        for _ in 0..80 * 60 {
            sim.step(FIXED_DT, &PlayerCommand::default());
            let rt = sim.mission_runtime.as_ref().unwrap();
            for car in sim.vehicles.iter().filter(|v| v.is_active()) {
                if let Some((_, Some(mission::Route::Direct { speed: 25. }))) =
                    rt.vehicle_order(car)
                {
                    fastest = fastest.max(car.velocity.with_y(0.).length());
                }
            }
        }
        assert!((20. ..28.).contains(&fastest), "{fastest}");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave53_bot_point_blank_fire_and_regen_seeking() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        sim.vehicle_weapons[1] = ["grlfirit", "grlirmis", "grradmis", "gmortar", "gmlight1"]
            .iter()
            .map(|name| WeaponSlot::from_wdf(sim.catalog.get(name).unwrap(), "Top1"))
            .collect();
        let ammo: Vec<_> = sim.vehicle_weapons[1].iter().map(|w| w.ammo).collect();
        sim.vehicles[1].bot_lock_target = Some(1);
        sim.vehicles[1].bot_lock_progress = 1.0;
        // Force accepted rolls. The rocket has no extra minimum blast range.
        sim.ai_gun_rng = 904946;
        let events = sim.step(FIXED_DT, &PlayerCommand::default());
        let fired: Vec<_> = events
            .iter()
            .filter_map(|e| match e {
                SimEvent::WeaponFired {
                    vehicle_id: 2,
                    class,
                    ..
                } => Some(*class),
                _ => None,
            })
            .collect();
        assert_eq!(fired, [WeaponClass::Rocket, WeaponClass::Slug]);
        assert_eq!(sim.vehicle_weapons[1][0].ammo, ammo[0] - 1);
        for (slot, before) in sim.vehicle_weapons[1].iter().zip(ammo).take(4).skip(1) {
            assert_eq!((slot.ammo, slot.cooldown), (before, 0.0));
        }
        let origin = sim.vehicles[1].position;
        let near = origin + Vec3::X * 12.0;
        for position in [origin + Vec3::Z * 60.0, near] {
            sim.world.regen_pads.push(world::RegenPad {
                position,
                radius: 3.0,
            });
        }
        sim.vehicles[1].armor = 0.49 * sim.vehicles[1].spec.max_armor;
        sim.vehicles[1].internal = 0.49 * sim.vehicles[1].spec.max_internal;
        assert!((0.35..0.5).contains(&sim.vehicles[1].condition_fraction()));
        let goal = |s: &SimSession| {
            compute_bot_goal(&s.vehicles[1], &s.vehicles, &s.mode_runtime, &s.world, true)
        };
        assert_eq!(goal(&sim), (Some(near), false));
        sim.set_game_mode(GameMode::HotPotato);
        let p = sim.mode_runtime.potato.as_mut().unwrap();
        p.carrier_vehicle_id = Some(2);
        p.timer = 7.99;
        // mpotat PC 3533 tests HP on the carrier's attack branch.
        assert_eq!(goal(&sim).0, Some(near));
        sim.mode_runtime.potato.as_mut().unwrap().timer = 8.0;
        assert_eq!(goal(&sim).0, Some(near));
        sim.vehicles[1].armor = 0.5 * sim.vehicles[1].spec.max_armor;
        sim.vehicles[1].internal = 0.5 * sim.vehicles[1].spec.max_internal;
        assert_eq!(goal(&sim), (Some(sim.vehicles[0].position), true));
        sim.vehicles[1].armor = 0.34 * sim.vehicles[1].spec.max_armor;
        sim.set_game_mode(GameMode::CaptureTheTrout);
        sim.mode_runtime.trouts[0].carrier_vehicle_id = Some(2);
        assert_ne!(goal(&sim).0, Some(near));
        sim.set_game_mode(GameMode::Race);
        sim.vehicles[1].position = near;
        sim.vehicle_weapons[1][0].ammo = 0;
        sim.step(FIXED_DT, &PlayerCommand::default());
        let car = &sim.vehicles[1];
        // Retail +0x198: Instant Action Melee activates regen pads (regen starts on pad entry;
        // HP/ammo refill finishes after the 0.8s glow & spawn reservation completes).
        assert!(car.on_regen_pad && car.regen.is_some());
        assert_eq!(car.armor, 0.34 * car.spec.max_armor);
        assert_eq!(sim.vehicle_weapons[1][0].ammo, 0);
        assert_eq!(
            compute_bot_goal(car, &sim.vehicles, &sim.mode_runtime, &sim.world, false).0,
            Some(sim.mode_runtime.race.as_ref().unwrap().checkpoints[0])
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave53_bot_rocket_lock_lob_and_mines() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        let origin = sim.vehicles[1].position;
        let fire = VehicleInput {
            fire: true,
            ..Default::default()
        };
        let shoot = |s: &mut SimSession, weapon: &str, range: f32| {
            s.ai_gun_rng = 904946;
            s.vehicles[0].position = origin + Vec3::Z * range;
            s.vehicle_weapons[1] =
                vec![WeaponSlot::from_wdf(s.catalog.get(weapon).unwrap(), "Top1")];
            let enemy = s.vehicles[0].clone();
            s.fire_bot_weapons(1, &enemy, fire, true);
            s.projectiles.pop().map(|p| p.class)
        };
        assert_eq!(shoot(&mut sim, "grlfirit", 8.), Some(WeaponClass::Rocket));
        for name in ["grlirmis", "grradmis", "gmortar"] {
            assert_eq!(shoot(&mut sim, name, 8.0), None);
        }
        sim.world.box_colliders.push(world::SolidBoxCollider {
            center: origin + Vec3::Z * 5.0,
            half_extents: Vec3::new(5.0, 10.0, 0.1),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 5.1,
        });
        // Only the USER team has the additional raised gun ray.
        assert_eq!(shoot(&mut sim, "grlfirit", 36.), Some(WeaponClass::Rocket));
        sim.vehicles[1].team = sim.vehicles[0].team;
        assert_eq!(shoot(&mut sim, "grlfirit", 36.), None);
        sim.vehicles[1].team = 2;
        for name in ["grlirmis", "grradmis", "gmortar"] {
            assert_eq!(shoot(&mut sim, name, 36.0), None);
        }
        assert_eq!(shoot(&mut sim, "gmortar", 67.0), Some(WeaponClass::Mortar));
        assert_eq!(
            sim.events
                .iter()
                .filter(|e| matches!(e, SimEvent::WeaponFired { .. }))
                .count(),
            3
        );
        sim.world.box_colliders.clear();
        assert_eq!(shoot(&mut sim, "grlfirit", 36.0), Some(WeaponClass::Rocket));
        assert_eq!(shoot(&mut sim, "gmortar", 22.0), None);
        assert_eq!(shoot(&mut sim, "gmortar", 36.0), None);
        assert_eq!(shoot(&mut sim, "gmortar", 67.0), Some(WeaponClass::Mortar));
        assert_eq!(shoot(&mut sim, "gmortar", 56.0), None);
        sim.vehicles[0].velocity = Vec3::X * 15.0;
        assert_eq!(shoot(&mut sim, "gmortar", 67.0), None);
        sim.vehicles[0].velocity = Vec3::ZERO;
        let mut teammate = sim.vehicles[1].clone();
        teammate.id = 3;
        teammate.position += Vec3::Z * 35.0 + Vec3::X * 4.0;
        sim.vehicles.push(teammate);
        assert_eq!(shoot(&mut sim, "grlfirit", 36.0), Some(WeaponClass::Rocket));
        assert_eq!(shoot(&mut sim, "gdmine", -12.0), None);
        assert!(sim.hazards.is_empty());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave300_a_driver_far_away_only_approaches() {
        for (gap, far) in [(300.0, true), (60.0, false)] {
            let Some(mut sim) = wave53_bot_strip() else {
                return;
            };
            sim.mode_runtime.mode = GameMode::KillFest;
            sim.vehicles[1].bot_aggression = Some(3);
            sim.vehicles[0].position = sim.vehicles[1].position - Vec3::Z * gap;
            let mut fastest: f32 = 0.0;
            let mut fights = false;
            for _ in 0..(6.0 / FIXED_DT) as usize {
                sim.step(FIXED_DT, &PlayerCommand::default());
                fastest = fastest.max(sim.vehicles[1].speed_mps);
                fights |= sim.vehicles[1].bot_tactic.is_some();
            }
            assert_eq!(fights, !far, "gap {gap}");
            if far {
                assert!((15.0..26.0).contains(&fastest), "{fastest}");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave300_an_empty_car_costs_no_point() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        sim.mode_runtime.mode = GameMode::KillFest;
        sim.vehicles[1].position.x += 400.0;
        for car in &sim.vehicles {
            sim.mode_runtime.insert_score_row(car);
        }
        let car = &mut sim.vehicles[0];
        car.occupied = false;
        car.velocity = car.forward() * 25.0;
        let ahead = car.position + car.forward() * 5.0;
        sim.pedestrian.position = ahead.with_y(sim.world.sample_ground(ahead).height);
        sim.pedestrian.health = sim.pedestrian.max_health;
        sim.player_control = ControlMode::OnFoot;
        for _ in 0..(4.0 / FIXED_DT) as usize {
            sim.step(FIXED_DT, &PlayerCommand::default());
        }
        let rows = &sim.mode_runtime.scores;
        let row = rows.iter().find(|r| r.vehicle_id == 1).unwrap();
        assert_eq!((row.deaths, row.score), (1, 0));
    }

    #[test]
    fn wave300_aim_help_goes_to_the_origin_of_a_car() {
        let mut car = VehicleState::spawn(
            7,
            1,
            "driver",
            true,
            false,
            VehiclePhysicsSpec::fallback_muscle(),
            Vec3::new(3.0, 4.0, 5.0),
            Quat::IDENTITY,
        );
        car.position.y = 4.0;
        assert_eq!(weapons::AimPoint::car(&car).at, car.position);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave53_bot_corner_braking_and_pin_recovery() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        let bot = &mut sim.vehicles[1];
        let turn = bot.position + Vec3::Z * 13.0;
        let goal = (Some(turn + Vec3::X * 30.0), false);
        bot.bot_path = vec![turn, goal.0.unwrap()];
        bot.speed_mps = 23.0;
        bot.velocity = Vec3::Z * bot.speed_mps;
        for skill in [AiSkill::Easy, AiSkill::Medium, AiSkill::Hard] {
            let input = ai::drive(bot, goal, None, &[], &sim.world, skill);
            assert!(input.brake > 0.0 && input.throttle == 0.0 && !input.fire);
        }
        bot.velocity = Vec3::X * 2.0;
        bot.speed_mps = 2.0;
        sim.world.box_colliders.push(world::SolidBoxCollider {
            center: bot.position + Vec3::Z * 3.0,
            half_extents: Vec3::new(6.0, 3.0, 0.2),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 6.1,
        });
        let drive = |b: &VehicleState| ai::drive(b, goal, None, &[], &sim.world, AiSkill::Medium);
        let pinned = drive(bot);
        assert!(pinned.steer.abs() > 0.5);
        for _ in 0..50 {
            ai::update_recovery(bot, pinned, 0.0, FIXED_DT);
        }
        assert!(bot.bot_reverse_timer > 0.0 && bot.bot_path.is_empty());
        assert!(drive(bot).brake > 0.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave53_self_destruct_feed_and_team_penalty_once() {
        let Some(mut sim) = wave53_bot_strip() else {
            return;
        };
        sim.record_kill(2, Some(2));
        assert!(
            matches!(sim.events.as_slice(), [SimEvent::FeedMessage(m)] if m == "Griffin Farquar was killed by their own stupidity")
        );
        let row = &sim.mode_runtime.scores[1];
        assert_eq!((row.kills, row.deaths, row.score), (0, 1, -1));
        assert_eq!(sim.mode_runtime.team_scores, [0, 0, -1, 0, 0]);
        sim.vehicles[0].team = 2;
        sim.record_kill(2, Some(1));
        assert!(
            matches!(sim.events.last(), Some(SimEvent::FeedMessage(m)) if m == "You roasted Griffin Farquar in a burning wreck")
        );
    }

    #[test]
    fn wave50_map_weapon_restrictions_enforced_in_sim() {
        let mut spec = VehiclePhysicsSpec::fallback_muscle();
        spec.has_front_bumper = true;
        spec.shields.fire_shield = true;
        spec.shields.surge_shield = true;
        spec.max_armor = 18_000.0;
        let mk = |class: WeaponClass, mount: &str| WeaponSlot {
            id: format!("{class:?}"),
            display_name: format!("{class:?}"),
            mount: mount.to_string(),
            turreted: false,
            yaw_rate: 0.0,
            pitch_rate: 0.0,
            turret_yaw: 0.0,
            turret_pitch: 0.0,
            class,
            ammo: 10,
            max_ammo: 10,
            bullet_velocity: 100.0,
            max_range: 500.0,
            fire_rate: 1.0,
            damage: 500.0,
            deviation: 0.0,
            cooldown: 0.0,
            recharge_accum: 0.0,
            firing_sound: String::new(),
            barrel: None,
            pivot: [0.0; 3],
            shots: 0,
        };
        let mut wpns = vec![
            mk(WeaponClass::Slug, "Front"),
            mk(WeaponClass::Mortar, "Top"),
            mk(WeaponClass::DropperOil, "Dropper1"),
            mk(WeaponClass::Laser, "Front"),
            mk(WeaponClass::Flame, "Front"),
            mk(WeaponClass::ContactBumper, "FrontBumper"),
        ];
        let mut specials = vec![mk(WeaponClass::SpecialNo2, "Special")];
        let mut contact = 1200.0;
        let r = i82_formats::ascii::MapWeaponRestrictions {
            no_armor: true,
            no_shields: true,
            no_specials: true,
            no_droppers: true,
            no_mortars: true,
            no_bumpers: true,
            no_energy_weapons: true,
            no_liquid_throwers: true,
        };
        apply_map_restrictions(&r, &mut spec, &mut wpns, &mut specials, &mut contact);
        assert_eq!(wpns.len(), 1);
        assert_eq!(wpns[0].class, WeaponClass::Slug);
        assert!(specials.is_empty());
        assert!(!spec.has_front_bumper);
        assert_eq!(contact, 0.0);
        assert!(!spec.shields.fire_shield && !spec.shields.surge_shield);
        assert!(spec.max_armor <= 10_000.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave304_a_handgun_round_is_drawn_to_a_driver_near_its_line() {
        let Some(mut sim) = load_test_session_mode("m10", GameMode::KillFest, true) else {
            return;
        };
        sim.vehicles.truncate(2);
        let at = sim.vehicles[0].position;
        sim.vehicles[1].occupied = true;
        let shoot = |sim: &mut SimSession, aside: f32| {
            sim.vehicles[1].position = at + Vec3::new(aside, 0., 40.);
            sim.handgun_aim(at + Vec3::Y, Vec3::Z, Vec3::Y, sim.vehicles[0].id)
        };
        assert!(shoot(&mut sim, 2.).x > 0.02);
        assert_eq!(shoot(&mut sim, 20.), Vec3::Z);
        sim.vehicles[1].occupied = false;
        assert_eq!(shoot(&mut sim, 2.), Vec3::Z);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave55_in_car_handgun_side_window_aim() {
        let Some(mut session) = load_test_session("m10") else {
            return;
        };
        let pidx = session.player_vehicle_index().expect("player car");
        session.vehicles[pidx].rotation = Quat::IDENTITY;
        session.vehicles[pidx].velocity = Vec3::ZERO;

        let fire_with_yaw = |sess: &mut SimSession, yaw: f32| -> Vec3 {
            sess.projectiles.clear();
            sess.pedestrian.handgun_cooldown = 0.0;
            sess.window_arm = (yaw.signum(), pedestrian::ARM_OUT);
            let cmd = PlayerCommand {
                fire_in_car_handgun: true,
                in_car_handgun_yaw: yaw,
                ..Default::default()
            };
            sess.step(FIXED_DT, &cmd);
            sess.projectiles
                .last()
                .expect("spawned .45 bullet")
                .velocity
                .normalize()
        };

        let fwd = fire_with_yaw(&mut session, 0.0);
        assert!(fwd.z > 0.99 && fwd.x.abs() < 0.05, "forward aim: {fwd:?}");

        let left = fire_with_yaw(&mut session, std::f32::consts::FRAC_PI_2);
        assert!(
            left.x > 0.99 && left.z.abs() < 0.05,
            "left-window aim: {left:?}"
        );

        let right = fire_with_yaw(&mut session, -std::f32::consts::FRAC_PI_2);
        assert!(
            right.x < -0.99 && right.z.abs() < 0.05,
            "right-window aim: {right:?}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave55_a01_slc_executes_first_objective() {
        let Some(mut session) = load_test_session_mode("a01", GameMode::KillFest, true) else {
            return;
        };
        assert!(
            session.mission_runtime.is_some(),
            "a01.msa must initialize MissionRuntime from a01.slc"
        );

        assert_eq!(session.player_control, ControlMode::OnFoot);

        let mut seen_vo: Vec<String> = Vec::new();
        let mut revealed: Vec<(usize, String)> = Vec::new();
        let mut completed: Vec<usize> = Vec::new();

        for _ in 0..(16 * 80) {
            let mut cmd = PlayerCommand::default();
            if revealed.iter().any(|(i, _)| *i == 1) && session.entry_target().is_none() {
                let d = session.vehicles[0].position - session.pedestrian.position;
                cmd.pedestrian.turn_yaw = (d.x.atan2(d.z) - session.pedestrian.yaw) / FIXED_DT;
                cmd.pedestrian.move_forward = 1.;
            }
            for ev in session.step(FIXED_DT, &cmd) {
                match ev {
                    SimEvent::MissionVo { clip } => seen_vo.push(clip),
                    SimEvent::MissionObjective {
                        index,
                        text,
                        completed: false,
                    } => revealed.push((index, text)),
                    SimEvent::MissionObjective {
                        index,
                        completed: true,
                        ..
                    } => completed.push(index),
                    _ => {}
                }
            }
        }

        assert!(
            seen_vo
                .iter()
                .any(|c| c.eq_ignore_ascii_case("antrav00.wav")),
            "expected Training Tape 1 intro VO antrav00.wav, saw {seen_vo:?}"
        );
        assert!(
            seen_vo
                .iter()
                .any(|c| c.eq_ignore_ascii_case("antrav01.wav")),
            "expected Training Tape 1 VO antrav01.wav, saw {seen_vo:?}"
        );
        assert!(
            revealed
                .iter()
                .any(|(i, t)| *i == 1 && t.contains("Approach the vehicle")),
            "expected Objective 1 revealed from a01.obx, saw {revealed:?}"
        );
        assert!(
            revealed
                .iter()
                .any(|(i, t)| *i == 2 && t.contains("enter the vehicle")),
            "expected Objective 2 revealed from a01.obx, saw {revealed:?}"
        );

        assert_eq!(session.entry_target(), Some(0));
        for tick in 0..(12 * 80) {
            let cmd = PlayerCommand {
                toggle_exit_enter: tick == 0,
                ..Default::default()
            };
            for ev in session.step(FIXED_DT, &cmd) {
                match ev {
                    SimEvent::MissionVo { clip } => seen_vo.push(clip),
                    SimEvent::MissionObjective {
                        index,
                        text,
                        completed: false,
                    } => revealed.push((index, text)),
                    SimEvent::MissionObjective {
                        index,
                        completed: true,
                        ..
                    } => completed.push(index),
                    _ => {}
                }
            }
        }

        assert_eq!(session.player_vehicle_index(), Some(0));
        assert!(
            completed.is_empty(),
            "unReveal only hides lines 1 and 2, completed={completed:?}"
        );
        let rows = session.hud_snapshot().objective_rows;
        assert!(
            rows.len() == 1 && rows[0].0.contains("orange cones") && !rows[0].1,
            "{rows:?}"
        );
        assert!(
            seen_vo
                .iter()
                .any(|c| c.eq_ignore_ascii_case("antrav02.wav")),
            "entering USERcar must trigger antrav02.wav, saw {seen_vo:?}"
        );
        assert!(
            revealed
                .iter()
                .any(|(i, t)| *i == 3 && t.contains("orange cones")),
            "expected Objective 3 revealed after entering car, saw {revealed:?}"
        );
        assert_eq!(
            session.hud_snapshot().mission_objective.as_deref(),
            Some("Line up with the orange cones")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave138_retail_gate_inventory_and_destruction() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mut levels = 0;
        let mut placements = 0;
        let mut selected = MsaLevel::default();
        let mut types = std::collections::HashMap::new();
        for file in vfs.list_files() {
            if !file.to_ascii_lowercase().ends_with(".msa") {
                continue;
            }
            let msa = parse_msa(&decode_i82_text(&vfs.read_bytes(&file).unwrap())).unwrap();
            levels += 1;
            placements += msa.objects.len();
            for obj in msa.objects {
                let key = obj.file.to_ascii_lowercase();
                if key.ends_with(".stf")
                    && *types.entry(key.clone()).or_insert_with(|| {
                        use i82_formats::ascii::{ObjectClass, parse_stf};
                        let data = decode_i82_text(&vfs.read_bytes(&key).unwrap());
                        matches!(
                            parse_stf(&data).unwrap().class,
                            ObjectClass::Gate | ObjectClass::Switch
                        )
                    })
                {
                    assert!(obj.extra_fields.is_empty());
                    selected.objects.push(obj);
                }
            }
        }
        assert_eq!((levels, placements), (34, 12038));
        // Only the unplaced second garage STF declares Destructible.
        let mut garage = selected
            .objects
            .iter()
            .find(|o| o.file.eq_ignore_ascii_case("a_strge1.stf"))
            .unwrap()
            .clone();
        garage.name = "test-garage".into();
        garage.file = "a_strge2.stf".into();
        selected.objects.push(garage);
        let mut world = SimWorld::from_arena("gates", &selected, flat_terrain(), &vfs);
        // Eight department stores have the GATE class and no moving leaf.
        assert_eq!((world.gates.len(), world.switches.len()), (101, 32));
        assert_eq!(world.breakables.len(), 1);
        let gate = world.gates.last().unwrap();
        let id = gate.prop_id;
        assert_eq!(id, world.breakables[0].prop_id);
        assert_eq!(world.breakables[0].hp, 25000.);
        let mut events = vec![];
        world.damage_direct_prop(id, 24999., Vec3::ZERO, &mut events);
        assert_eq!(world.breakables[0].hp, 1.);
        world.damage_direct_prop(id, 1., Vec3::ZERO, &mut events);
        assert!(world.breakables[0].broken);
        assert_eq!(events.len(), 1);
        for _ in 0..2 {
            assert!(world.trigger_gate("test-garage"));
            world.step_gates_and_switches(10.);
            assert!(world.mesh_colliders.iter().any(|m| m.prop_id == Some(id)));
            assert!(
                !world
                    .mesh_colliders
                    .iter()
                    .any(|m| m.prop_id == Some(id) && m.active)
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave55_corpus_parses_all_21_retail_slc_and_23_obx_files() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open game dir");
        let mut slc_count = 0usize;
        let mut obx_count = 0usize;
        for name in vfs.list_files() {
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".slc") {
                let bytes = vfs.read_bytes(&name).expect("read slc");
                let script = i82_formats::slc::SlcScript::parse(&bytes)
                    .unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
                assert!(
                    script.commands.len() == 135 || script.commands.len() == 136,
                    "{name}: unexpected command count {}",
                    script.commands.len()
                );
                assert!(!script.threads.is_empty());
                assert!(!script.instructions.is_empty());
                for inst in &script.instructions {
                    assert!(
                        i82_formats::slc::SlcOpcode::from_raw(inst.opcode).is_some(),
                        "{name}: unknown opcode {}",
                        inst.opcode
                    );
                }
                slc_count += 1;
            } else if lower.ends_with(".obx") {
                let bytes = vfs.read_bytes(&name).expect("read obx");
                let obx = i82_formats::slc::ObxObjectives::parse(&decode_i82_text(&bytes));
                assert!(!obx.objectives.is_empty(), "{name}: empty objectives");
                obx_count += 1;
            }
        }
        assert_eq!(slc_count, 21, "expected all 21 retail .slc files");
        assert_eq!(obx_count, 23, "expected all 23 retail .obx files");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave56_all_19_trip_and_training_arenas_spawn_and_drive() {
        let arenas = [
            "a01", "a02", "t01", "t03", "t04", "t05", "t06", "t07", "t08", "t09", "t11", "t12",
            "t14", "t16", "t17", "t21", "t23", "t24", "t25",
        ];
        let mut tested = 0usize;
        for level in arenas {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            assert!(
                sim.mission_runtime.is_some(),
                "{level}: expected MissionRuntime to load from {level}.slc"
            );
            let drive_cmd = PlayerCommand {
                vehicle: VehicleInput {
                    throttle: 0.65,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..80 {
                sim.step(FIXED_DT, &drive_cmd);
            }
            for v in &sim.vehicles {
                assert!(
                    v.position.is_finite() && v.velocity.is_finite(),
                    "{level}: non-finite vehicle state on {}",
                    v.driver_name
                );
                let gh = sim.world.sample_ground(v.position).height;
                assert!(
                    v.position.y >= gh - 8.0,
                    "{level}: vehicle {} fell below ground ({:.2} vs {:.2})",
                    v.driver_name,
                    v.position.y,
                    gh
                );
            }
            tested += 1;
        }
        assert_eq!(tested, 19);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave56_a01_mission_beacon_projects_on_radar_and_map() {
        let Some(mut sim) = load_test_session_mode("a01", GameMode::KillFest, true) else {
            return;
        };
        let idle = PlayerCommand::default();
        for _ in 0..(20 * 80) {
            sim.step(FIXED_DT, &idle);
        }
        let snap = sim.hud_snapshot();
        assert!(
            snap.radar_blips
                .iter()
                .any(|b| b.kind == RadarBlipKind::MissionBeacon && b.map_uv.is_some()),
            "expected active a01 mission beacon on radar & [M] map, got {:?}",
            snap.radar_blips
                .iter()
                .map(|b| (b.kind, b.map_uv))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave57_tunnel_and_bridge_trip_physics_audit() {
        for level in ["t07", "t08", "t09", "t23"] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let start = sim.vehicles[sim.player_vehicle_index().unwrap()].position;
            let cmd = PlayerCommand {
                vehicle: VehicleInput {
                    throttle: 0.75,
                    steer: 0.12,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..(3 * 80) {
                sim.step(FIXED_DT, &cmd);
            }
            let pv = &sim.vehicles[sim.player_vehicle_index().unwrap()];
            assert!(
                pv.position.is_finite() && pv.velocity.is_finite(),
                "{level}: non-finite player pose"
            );
            let moved = pv.position.distance(start);
            assert!(
                moved > 3.0,
                "{level}: player vehicle failed to advance cleanly (moved={moved:.2}m)"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave57_a02_and_t01_slc_mission_progression() {
        for (level, min_vo) in [("a02", 1usize), ("t01", 1usize)] {
            let Some(mut sim) = load_test_session_mode(level, GameMode::KillFest, true) else {
                return;
            };
            let car = if level == "t01" {
                "usercar.vdf"
            } else {
                "a02car.vdf"
            };
            assert_eq!(sim.vehicles[0].spec.vdf_file, car);
            let mut vo_count = 0usize;
            let mut obj_count = 0usize;
            let idle = PlayerCommand::default();
            for _ in 0..(12 * 80) {
                for ev in sim.step(FIXED_DT, &idle) {
                    match ev {
                        SimEvent::MissionVo { .. } => vo_count += 1,
                        SimEvent::MissionObjective {
                            completed: false, ..
                        } => obj_count += 1,
                        _ => {}
                    }
                }
            }
            assert!(
                vo_count >= min_vo || obj_count >= 1,
                "{level}: expected live .slc progression (vo={vo_count}, obj={obj_count})"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave60_remote_prop_break_removes_bridge_deck_support_once() {
        let Some(mut sim) = load_test_session("t09") else {
            return;
        };
        let span = sim
            .world
            .breakables
            .iter()
            .find(|b| b.name == "Bridge11")
            .unwrap();
        let id = span.prop_id;
        let mesh = sim
            .world
            .mesh_colliders
            .iter()
            .find(|m| m.prop_id == Some(id))
            .unwrap();
        let deck = mesh
            .floor_tris
            .iter()
            .max_by(|a, b| a.max_y.total_cmp(&b.max_y))
            .unwrap();
        let probe = (deck.a + deck.b + deck.c) / 3.0;
        let before = sim.world.sample_ground(probe);
        assert!(before.on_driveable_prop);
        let velocity = Vec3::X * 12.0;
        sim.apply_remote_prop_broken(id, velocity);
        sim.apply_remote_prop_broken(id, Vec3::ZERO);
        sim.apply_remote_prop_broken(u32::MAX, velocity);
        let after = sim.world.sample_ground(probe);
        assert!(after.height < before.height - 1.0, "{before:?} {after:?}");
        assert_eq!(
            sim.events
                .iter()
                .filter(|ev| matches!(ev, SimEvent::PropBroken { prop_id, .. } if *prop_id == id))
                .count(),
            1
        );
        let prop = sim
            .world
            .breakables
            .iter()
            .find(|p| p.prop_id == id)
            .unwrap();
        assert!(prop.broken && prop.hp == 0.0 && prop.impact_velocity == velocity);
        let waiting: Vec<usize> = sim
            .world
            .wrecks
            .values()
            .chain(sim.world.open_leaves.values())
            .copied()
            .collect();
        assert!(
            sim.world
                .mesh_colliders
                .iter()
                .enumerate()
                .all(|(i, m)| waiting.contains(&i) || m.active == (m.prop_id != Some(id)))
        );
        let fresh = load_test_session("t09").unwrap();
        assert_eq!(fresh.world.sample_ground(probe).height, before.height);
        // Wrecks and opened gates wait for their moment.
        let ordinary =
            |m: &&world::MeshCollider| !m.name.contains('#') || m.name.ends_with("#door");
        assert!(
            fresh
                .world
                .mesh_colliders
                .iter()
                .filter(ordinary)
                .all(|m| m.active)
        );
        assert!(fresh.world.breakables.iter().all(|p| !p.broken));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave58_t09_bridge_breakables_linked_to_slc() {
        let Some(sim) = load_test_session_mode("t09", GameMode::KillFest, true) else {
            return;
        };
        let named_breakables: Vec<&str> = sim
            .world
            .breakables
            .iter()
            .filter(|b| !b.name.is_empty())
            .map(|b| b.name.as_str())
            .collect();
        assert!(
            !named_breakables.is_empty(),
            "t09.msa must populate named BreakableProp entries for .slc objective tracking"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave58_heavy_vehicle_bumpstop_and_hill_hold() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open game dir");
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m01.msa").unwrap())).unwrap();
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).unwrap();

        for vdf in ["busstock.vdf", "semstock.vdf", "t07rank.vdf"] {
            let mrm = MrmTerrain::parse(&mrm_bytes).unwrap();
            let mut sim = SimSession::from_arena_with_mode(
                "m01.msa",
                &msa,
                mrm,
                &vfs,
                Some(vdf),
                GameMode::KillFest,
                false,
            );
            let pidx = sim.player_vehicle_index().unwrap();
            // Drop slightly from 1.2 m to test bump-stop recovery, then drive forward and hold handbrake
            sim.vehicles[pidx].position.y += 1.2;
            let drive = PlayerCommand {
                vehicle: VehicleInput {
                    throttle: 1.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..(2 * 80) {
                sim.step(FIXED_DT, &drive);
            }
            let speed_after_drive = sim.vehicles[pidx].velocity.length();
            assert!(
                speed_after_drive > 4.0 && sim.vehicles[pidx].position.is_finite(),
                "{vdf}: heavy vehicle failed bump-stop drop + drive (speed={speed_after_drive:.2})"
            );
            for _ in 0..(6 * 80) {
                let fwd_speed = sim.vehicles[pidx]
                    .velocity
                    .dot(sim.vehicles[pidx].forward());
                let stop_cmd = if fwd_speed > 0.5 {
                    PlayerCommand {
                        vehicle: VehicleInput {
                            brake: 1.0,
                            handbrake: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                } else {
                    PlayerCommand {
                        vehicle: VehicleInput {
                            handbrake: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                };
                sim.step(FIXED_DT, &stop_cmd);
            }
            let speed_after_brake = sim.vehicles[pidx].velocity.length();
            assert!(
                speed_after_brake < 1.0 && speed_after_brake < speed_after_drive * 0.2,
                "{vdf}: heavy vehicle failed to stop (before={speed_after_drive:.2}, after={speed_after_brake:.2}, dmg={:?}, skid={:?}, ground={:?})",
                sim.vehicles[pidx].internal_damage,
                sim.vehicles[pidx].wheel_skidding,
                sim.world.sample_ground(sim.vehicles[pidx].position),
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave60_shoreline_crossing_and_wake_threshold() {
        let Some(sim) = load_test_session("t09") else {
            return;
        };
        let world = &sim.world;
        let car = |pos| {
            VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                pos,
                Quat::IDENTITY,
            )
        };
        let idle = VehicleInput::default();
        let bed = Vec3::new(1616., 0., 2000.);
        let mut v = car(bed);
        drive_ticks(&mut v, world, idle, 1);
        assert!(v.in_water && v.wheel_wakes == [None; 4]);
        for (distance, wake) in [(1.99, false), (2., false), (2.01, true), (2.02, false)] {
            v.position = bed + Vec3::Z * distance;
            v.rotation = Quat::IDENTITY;
            v.velocity = Vec3::ZERO;
            drive_ticks(&mut v, world, idle, 1);
            assert!(
                v.wheel_wakes.iter().all(|p| p.is_some() == wake),
                "{distance} {:?}",
                v.wheel_wakes
            );
        }
        v.reset_at(bed + Vec3::Z * 12., Quat::IDENTITY);
        drive_ticks(&mut v, world, idle, 1);
        assert_eq!(v.wheel_wakes, [None; 4]);

        let mut v = car(Vec3::new(640., 0.95, 1971.));
        v.velocity.z = 10.;
        let mut wet = false;
        let mut wakes = 0;
        let mut edges = Vec::new();
        let mut shallow = false;
        let mut deep = false;
        for _ in 0..480 {
            drive_ticks(
                &mut v,
                world,
                VehicleInput {
                    throttle: 0.6,
                    ..idle
                },
                1,
            );
            if v.in_water != wet {
                wet = v.in_water;
                edges.push(wet);
            }
            let depth = world.water_level - world.sample_ground(v.position).height;
            shallow |= wet && (0.0..0.25).contains(&depth);
            deep |= wet && depth > 0.49;
            for p in v.wheel_wakes.into_iter().flatten() {
                assert!(wet && p.y == world.water_level);
                wakes += 1;
            }
            if v.position.z > 2012. {
                break;
            }
        }
        assert_eq!(edges, [true, false]);
        assert!(shallow && deep && wakes > 4 && v.position.z > 2012. && !v.destroyed);
        for drop in [1., 20., 31.] {
            let mut v = car(bed + Vec3::Y * drop);
            for _ in 0..300 {
                drive_ticks(&mut v, world, idle, 1);
                if v.destroyed {
                    break;
                }
            }
            assert_eq!(v.destroyed, drop > 30.);
            assert_eq!(v.armor < v.spec.max_armor, drop > 1.);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave59_snow_ice_and_water_physics_audit() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let idle = VehicleInput::default();
        let throttle = VehicleInput {
            throttle: 1.0,
            ..idle
        };
        let brake = VehicleInput { brake: 1.0, ..idle };
        let turn = VehicleInput { steer: 1.0, ..idle };
        let car = |pos| {
            VehicleState::spawn(
                1,
                1,
                "Test",
                true,
                true,
                VehiclePhysicsSpec::fallback_muscle(),
                pos,
                Quat::IDENTITY,
            )
        };

        // Same flat patch and chassis for snow, ice and asphalt. No shipped
        // MRM quadrant references SL, so remap only the material for controls.
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m13.msa").unwrap())).unwrap();
        let terrain = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let start = Vec3::new(1968.0, 50.0, 1968.0);
        let run = |world: &SimWorld, pos: Vec3, mu: f32, rr: f32| {
            let surface = world.sample_ground(pos);
            assert!((surface.height - pos.y).abs() < 0.01);
            assert_eq!((surface.friction, surface.rolling_resistance), (mu, rr));
            let mut v = car(pos);
            drive_ticks(&mut v, world, throttle, 80);
            let speed = v.velocity.z;
            assert!(speed > 3.0 && v.grounded && !v.destroyed);
            drive_ticks(&mut v, world, turn, 32);
            assert!(v.yaw.abs() > 0.01 && v.up().y > 0.85);
            drive_ticks(&mut v, world, brake, 48);
            assert!(v.velocity.length() < speed && !v.destroyed);

            // Force both axes into saturation separately at identical speeds.
            let mut sliding = car(pos);
            sliding.velocity.x = 15.0;
            let mut braking = car(pos);
            braking.velocity.z = 15.0;
            drive_ticks(&mut sliding, world, idle, 8);
            drive_ticks(&mut braking, world, brake, 8);
            (speed, braking.velocity.z, sliding.velocity.x)
        };
        let material = |id: &str, mu, rr| {
            let mut mrm = terrain.clone();
            if id != "SM" {
                for t in &mut mrm.textures {
                    t.name = format!("t{id}_test.bmp");
                }
            }
            let world = SimWorld::from_arena("m13.msa", &msa, mrm, &vfs);
            run(&world, start, mu, rr)
        };
        let snow = material("SM", 1.0, 0.2);
        let ice = material("SL", 1.0, 0.0);
        let asphalt = material("AS", 2.1, 0.01);
        for slick in [snow, ice] {
            assert!(slick.0 < asphalt.0 && slick.1 > asphalt.1 && slick.2 > asphalt.2);
        }
        // A paved road overlay covers the DY tile on t04.
        let t04 = load_test_session("t04").unwrap();
        run(&t04.world, Vec3::new(2288.0, 11.48, 1616.0), 2.1, 0.01);

        for (level, bed) in [
            ("m03", Vec3::new(2032.0, 10.0, 2032.0)),
            ("t09", Vec3::new(1616.0, 0.0, 2000.0)),
        ] {
            let mut world = load_test_session(level).unwrap().world;
            assert_eq!(world.water_level, 0.5);
            assert_eq!(world.sample_ground(bed).height, bed.y);
            if level == "m03" {
                // Even the lowest retail m03 vertex is above the waterline.
                assert!(!world.wheel_in_water(bed.with_y(0.0)));
                world.water_level = bed.y + 0.5;
            }
            let mut v = car(bed + Vec3::Y * 0.75);
            v.velocity.y = -2.0;
            let mut wet_before_contact = false;
            for _ in 0..80 {
                drive_ticks(&mut v, &world, idle, 1);
                wet_before_contact |= v.in_water && !v.grounded && v.velocity.y < 0.0;
            }
            assert!(wet_before_contact && v.in_water && v.grounded && !v.destroyed);
            assert!((v.position.y - bed.y).abs() < 0.05 && v.velocity.y.abs() < 0.2);
            assert_eq!(v.armor, v.spec.max_armor);
            v.velocity.z = 15.0;
            let mut dry = v.clone();
            drive_ticks(&mut v, &world, idle, 40);
            let mut burning = v.clone();
            burning.threats.fire_timer = 1.0;
            burning.threats.fire_rate_mult = 0.4;
            drive_ticks(&mut burning, &world, idle, 1);
            assert_eq!(burning.threats.fire_timer, 1.0 - FIXED_DT);
            assert_eq!(burning.threats.fire_rate_mult, 0.4);
            world.water_level = 0.0;
            drive_ticks(&mut dry, &world, idle, 40);
            assert!(v.in_water && !dry.in_water);
            assert_eq!(v.armor, dry.armor);
            assert!(v.velocity.z > 0.0 && v.velocity.z < dry.velocity.z);
            let speed = v.velocity.z;
            drive_ticks(&mut v, &world, throttle, 24);
            assert!(!v.in_water && v.velocity.z > speed && !v.destroyed);
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave113_regen_works_in_instant_action_and_emits_dll_glow_curve() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        assert!(
            sim.local_peer_id.is_none(),
            "Instant Action has no online peer id"
        );
        assert!(
            sim.mission_runtime.is_none(),
            "Instant Action is melee (+0x198)"
        );
        let pad = sim.world.regen_pads[0].position;
        sim.vehicles[0].position = pad;
        sim.vehicles[0].armor = 100.0;
        let cmd = PlayerCommand::default();
        let events = sim.step(FIXED_DT, &cmd);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, SimEvent::GateSound { sound, .. } if sound == "regen.wav")),
            "Instant Action regen pad must trigger regen.wav per retail +0x198"
        );
        assert!(
            sim.vehicles[0].regen.is_some(),
            "Instant Action vehicle must enter RegenRequest"
        );
        // Advance to peak glow (~0.40s = 32 ticks at 80 Hz)
        for _ in 0..31 {
            sim.step(FIXED_DT, &cmd);
        }
        let peak = sim.vehicles[0].regen_glow_fraction();
        assert!(
            peak > 0.90 && peak <= 1.0,
            "glow at 0.4s must peak near 1.0, got {peak}"
        );
        // Advance into fade-out (~0.60s)
        for _ in 0..16 {
            sim.step(FIXED_DT, &cmd);
        }
        let mid_fade = sim.vehicles[0].regen_glow_fraction();
        assert!(
            mid_fade > 0.3 && mid_fade < 0.7,
            "glow at 0.6s must fade toward 0, got {mid_fade}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave113_lost_cut_arsenal_and_nine_classic_cheats() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        // Verify synthetic Lost Features cut weapon/special slots load cleanly
        for name in [
            "Acid_Thrower",
            "Turreted_Acid_Thrower",
            "PopUp_Mine_Dropper",
            "Bouncing_Missile",
            "Smoke_Sprayer",
            "Acid-X_Special_1",
            "Radar-X_Special_1",
        ] {
            assert!(
                WeaponCatalog::lost_feature_slot(name, "Front").is_some(),
                "Lost Features cut item {name} must construct a valid WeaponSlot"
            );
        }
        // Radar-X cloak hides target from radar blips & missile lock
        sim.vehicles[1].threats.radar_cloak_timer = 8.0;
        let snap = sim.hud_snapshot();
        assert!(
            !snap
                .radar_blips
                .iter()
                .any(|b| b.vehicle_id == sim.vehicles[1].id),
            "Radar-X cloaked vehicle must vanish from radar blips"
        );
        // Acid Thrower + Acid-X Neutralizer + Acid Shielding
        sim.vehicles[0].threats.acid_timer = 7.0;
        let acid_x = WeaponCatalog::lost_feature_slot("Acid-X_Special_1", "Internal").unwrap();
        sim.vehicle_specials[0].insert(0, acid_x);
        sim.activate_special(0, 0, true);
        assert_eq!(
            sim.vehicles[0].threats.acid_timer, 0.0,
            "Acid-X must clear active acid corrosion"
        );

        // All 9 classic DLL cheat codes work offline and are blocked in online MP
        sim.vehicles[0].armor = 10.0;
        assert!(sim.apply_cheat_code("KISS").contains("KISS"));
        assert_eq!(sim.vehicles[0].armor, 10.);
        assert!(sim.apply_cheat_code("CUDDLE").contains("ON"));
        assert!(sim.cheat_god_mode);
        assert!(sim.apply_cheat_code("HUGS").contains("Teammate"));
        assert!(sim.apply_cheat_code("SYRUP").contains("ON"));
        assert!(sim.cheat_syrup);
        assert!(sim.apply_cheat_code("MRFREEZE").contains("ON"));
        assert!(sim.cheat_freeze_ai);
        assert!(sim.apply_cheat_code("CARESS").contains("CARESS"));
        assert!(sim.vehicle_weapons[0].iter().all(|s| s.ammo == s.max_ammo));
        assert!(sim.apply_cheat_code("LOVE").contains("LOVE"));
        assert!(sim.apply_cheat_code("IMLAME").contains("IMLAME"));
        assert!(sim.apply_cheat_code("NUKEME").contains("NUKEME"));

        sim.set_local_peer_id(Some(99));
        assert!(sim.apply_cheat_code("KISS").contains("disabled"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave150_remote_smoothing_and_extended_state() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.remote_smoothing_enabled = true;
        let start = sim.vehicles[0].position + Vec3::new(15.0, 0.0, 0.0);
        sim.upsert_remote_vehicle(
            55,
            "Zero".to_string(),
            0,
            "litstock.vdf".to_string(),
            start,
            Quat::IDENTITY,
            Vec3::new(10.0, 0.0, 0.0),
            false,
        );
        let next = start + Vec3::new(2.0, 0.0, 0.0);
        sim.upsert_remote_vehicle(
            55,
            "Zero".to_string(),
            0,
            "litstock.vdf".to_string(),
            next,
            Quat::IDENTITY,
            Vec3::new(10.0, 0.0, 0.0),
            false,
        );
        let pos_before_step = sim.vehicles.iter().find(|v| v.id == 55).unwrap().position;
        assert!(
            pos_before_step.distance(start) < 0.01,
            "NM1 smoothing must not hard-teleport on small packet deltas"
        );
        sim.step(FIXED_DT, &Default::default());
        let pos_after_step = sim.vehicles.iter().find(|v| v.id == 55).unwrap().position;
        assert!(
            pos_after_step.x > start.x && pos_after_step.x < next.x + 0.5,
            "NM1 smoothing should advance smoothly toward target, got {pos_after_step:?}"
        );

        let warp = start + Vec3::new(40.0, 0.0, 0.0);
        sim.upsert_remote_vehicle(
            55,
            "Zero".to_string(),
            0,
            "litstock.vdf".to_string(),
            warp,
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
        );
        assert!(
            sim.vehicles
                .iter()
                .find(|v| v.id == 55)
                .unwrap()
                .position
                .distance(warp)
                < 0.01
        );

        sim.apply_remote_peer_extended_state(
            55,
            Some(80.0),
            Some(45.0),
            Some(120.0),
            Some(100.0),
            Some(false),
            Some(0.75),
            Some(Vec3::new(0.0, 1.2, 0.0)),
            Some(0),
        );
        sim.set_remote_rpm(55, Some(4000.0));
        sim.set_remote_rpm(55, Some(f32::NAN));
        let v = sim.vehicles.iter().find(|v| v.id == 55).unwrap();
        assert!((v.armor - 45.0).abs() < 0.01);
        assert!(!v.engine_running && v.rpm == 4000.0);
        let snap = sim.hud_snapshot();
        assert!(
            !snap.radar_blips.iter().any(|b| b.vehicle_id == 55),
            "NM2 engine-off remote vehicle must disappear from radar"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn swapping_to_a_police_car_starts_its_siren() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        let vfs = LocalDirProvider::open(&dir).unwrap();
        assert!(!sim.player_siren().active);
        sim.set_player_vehicle("polstock.vdf", &vfs);
        assert!(sim.player_siren().active && sim.player_siren().switch);
        sim.set_player_vehicle("camstock.vdf", &vfs);
        assert!(!sim.player_siren().active);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave151_hud_snapshot_feed_expiry_and_weapon_states() {
        let Some(mut sim) = load_test_session("m10") else {
            return;
        };
        sim.push_feed("Taurus killed Night Writer!".to_string());
        let snap0 = sim.hud_snapshot();
        assert_eq!(snap0.feed_entries.len(), 1);
        assert!(snap0.feed_entries[0].age_sec < 0.05);
        assert_eq!(snap0.weapon_states.len(), snap0.weapons.len());
        assert!(snap0.weapon_states.iter().all(|s| s.usable));

        // Advance past retail 5.0 s NH7 expiry.
        sim.sim_time += 5.2;
        let snap_expired = sim.hud_snapshot();
        assert!(
            snap_expired.feed_entries.is_empty(),
            "NH7 feed entries must expire after 5.0 s"
        );
    }
}
