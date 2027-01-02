use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::extract::ws::{CloseFrame, Message, WebSocket};
use i82_formats::ascii::{MapWeaponRestrictions, decode_i82_text, parse_msa};
use i82_sim::catalog::{
    VehicleCatalogEntry, default_brakes_tiers, default_engine_tiers, default_suspension_tiers,
    default_transmission_tiers, scan_weapons,
};
use i82_sim::{FIRST_PARKED_ID, MAX_PARKED, is_parked_id};
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, RwLock, broadcast, watch};

const MAX_ROOM_MOD_BYTES: usize = 32 * 1024 * 1024;
/// Unjoined non-persistent rooms expire after this long so unauthenticated creates cannot wedge
/// the 64-room cap.
const IDLE_ROOM_TTL: Duration = Duration::from_secs(120);

/// Inbound JSON packet budget per WebSocket connection: one token per packet, refilled at this
/// many tokens per second. Sized from what the real client sends: 20 Hz `State` plus `Ping` and
/// `ModeSync` is about 25/s, every weapon adds a `Fire` per shot (15/s for a heavy machine gun)
/// and every hit on a remote peer adds a `Damage`, so four heavy guns landing everything peak
/// near 150/s. A scripted flood is cut back to this rate once the burst is spent.
const PACKET_REFILL_PER_SEC: f64 = 300.0;
/// ...up to this burst (two seconds of refill), which absorbs `BreakProp` salvoes and the like.
const PACKET_BURST: f64 = 600.0;
/// Non-fatal warnings a rate-limited socket receives before its drops go quiet.
const RATE_LIMIT_WARNINGS: u32 = 3;
/// Broken props remembered per room, mirroring the 120-hazard cap.
const MAX_BROKEN_PROPS: usize = 4096;
/// Things one packet may report as damaged.
const MAX_HURTS: usize = 64;
/// Turrets one car may report.
const MAX_TURRETS: usize = 16;
/// Ceilings for the attacker-authoritative combat numbers (retail tops out at 70000, L.A.R.S.).
const MAX_DAMAGE_AMOUNT: f32 = 100_000.0;
const MAX_FIRE_SPLASH: f32 = 80.0;
const MIN_HAZARD_RADIUS: f32 = 0.5;
const MAX_HAZARD_RADIUS: f32 = 25.0;
const MAX_HAZARD_DAMAGE: f32 = 25_000.0;
const HEARTBEAT: std::time::Duration = std::time::Duration::from_secs(5);
/// A peer which answers no ping for this long is dropped, so a lost host cannot freeze a game.
const PEER_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// Players who left a room and may still come back to their score.
const MAX_DEPARTED: usize = 16;
/// WebSocket close status sent to a kicked socket: 1008, policy violation.
const KICKED_CLOSE_CODE: u16 = 1008;
/// Sent to a socket whose join was refused, with the reason.
const REFUSED_CLOSE_CODE: u16 = 4003;

/// Key, name, description, arena and mode of the rooms which are always open.
const OFFICIAL_ROOMS: [(&str, &str, &str, &str, &str); 3] = [
    (
        "official-circle-trout",
        "Circle of Death - Trout",
        "Official 24/7 Capture the Trout lobby in the Circle of Death.",
        "m10",
        "ctt",
    ),
    (
        "official-mall-killfest",
        "Mall Brawl - Kill Fest",
        "Official 24/7 plate-glass demolition derby in Desert Hills Mall.",
        "m03",
        "killfest",
    ),
    (
        "official-vegas-potato",
        "Vegas Strip - Hot Potato",
        "Official 24/7 Hot Potato showdown on Las Vegas Strip.",
        "m05",
        "potato",
    ),
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BotPose {
    pub peer_id: u32,
    pub name: String,
    pub team: i32,
    pub vehicle: String,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub vel: [f32; 3],
    pub destroyed: bool,
    pub steer: f32,
    pub flags: u8,
    pub wheel_blown: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeking: Option<(u32, u8)>,
    /// Seconds left on the newest MaGMA dart in this car.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnet: Option<f32>,
    /// The same for the newest HaVIK and CHIP darts, 0 for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub darts: Option<[f32; 2]>,
    /// Sliding wheels (bits 0-3) and a car in the air (bit 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheels: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<f32>,
    /// Yaw and pitch of every turret.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turrets: Vec<[f32; 2]>,
    /// Set while the driver is out of the car.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub walker: Option<i82_sim::BotWalker>,
}

impl BotPose {
    fn valid_for_slot(&self, slot: usize) -> bool {
        self.peer_id == FIRST_BOT_ID + slot as u32 && self.valid()
    }

    fn valid(&self) -> bool {
        self.name.len() <= 128
            && (0..=4).contains(&self.team)
            && self.vehicle.len() <= 64
            && self.vehicle.ends_with(".vdf")
            && self
                .vehicle
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
            && all_finite(self.pos)
            && all_finite(self.vel)
            && (0.9..=1.1).contains(&self.rot.iter().map(|v| v * v).sum::<f32>())
            && self.steer.is_finite()
            && self.rpm.is_none_or(|v| (0.0..=9999.0).contains(&v))
            && [self.armor, self.health]
                .into_iter()
                .flatten()
                .all(|v| (0.0..=1e7).contains(&v))
            && self.turrets.len() <= MAX_TURRETS
            && self.turrets.iter().flatten().all(|a| a.is_finite())
            && self
                .walker
                .as_ref()
                .is_none_or(|w| all_finite(w.pos) && all_finite(w.vel) && w.yaw.is_finite())
    }
}

pub const MP_PROTOCOL_VERSION: &str = "open82-0.2.0";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MpBotSpec {
    pub name: String,
    pub vdf_file: String,
    #[serde(default)]
    pub team: i32,
    #[serde(default)]
    pub aggression: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtendedPeerState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub armor: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_armor: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_internal: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine_running: Option<bool>,
    /// What the engine sounds like, which the speed does not tell (0x100c2135).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rpm: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turret_yaw: Option<f32>,
    /// Yaw and pitch of every turret.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub turrets: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ang_vel: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_weapon: Option<u8>,
    /// Whom this player's missile seeker is locking onto, and the lamp it lights there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seeking: Option<(u32, u8)>,
    /// Seconds left on the newest MaGMA dart in this car.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magnet: Option<f32>,
    /// The same for the newest HaVIK and CHIP darts, 0 for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub darts: Option<[f32; 2]>,
    /// Sliding wheels (bits 0-3) and a car in the air (bit 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wheels: Option<u8>,
    /// The car is being replaced on a pad.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regen: Option<bool>,
    /// The car this player's own machine saw them touch while one of the two held the potato.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touched: Option<u32>,
    /// The host's empty cars of the map, whenever one moves and now and then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parked: Option<Vec<BotPose>>,
}

fn valid_parked_cars(cars: &[BotPose]) -> bool {
    cars.len() <= MAX_PARKED as usize && cars.iter().all(|c| is_parked_id(c.peer_id) && c.valid())
}

impl ExtendedPeerState {
    pub fn sanitize(&mut self) {
        if self.rpm.is_some_and(|v| !(0.0..=9999.0).contains(&v)) {
            self.rpm = None;
        }
        if self.health.is_some_and(|v| !v.is_finite() || v < 0.0) {
            self.health = None;
        }
        if self.armor.is_some_and(|v| !v.is_finite() || v < 0.0) {
            self.armor = None;
        }
        if self.max_armor.is_some_and(|v| !v.is_finite() || v <= 0.0) {
            self.max_armor = None;
        }
        if self
            .max_internal
            .is_some_and(|v| !v.is_finite() || v <= 0.0)
        {
            self.max_internal = None;
        }
        if self.turrets.len() > MAX_TURRETS || !self.turrets.iter().flatten().all(|a| a.is_finite())
        {
            self.turrets.clear();
        }
        if self.turret_yaw.is_some_and(|v| !v.is_finite()) {
            self.turret_yaw = None;
        }
        if self
            .ang_vel
            .is_some_and(|v| !v.iter().all(|x| x.is_finite()))
        {
            self.ang_vel = None;
        }
    }
}

fn sanitize_custom_bots(bots: Vec<MpBotSpec>, max_bots: usize) -> Vec<MpBotSpec> {
    bots.into_iter()
        .take(max_bots.min(MAX_BOTS as usize))
        .map(|mut b| {
            b.name = b.name.trim().chars().take(32).collect();
            if b.name.is_empty() {
                b.name = "AI Driver".to_string();
            }
            b.vdf_file = b.vdf_file.trim().to_ascii_lowercase();
            if b.vdf_file.is_empty() || !b.vdf_file.ends_with(".vdf") {
                b.vdf_file = "litstock.vdf".to_string();
            }
            b.team = b.team.clamp(0, 4);
            b.aggression = b.aggression.min(4);
            b
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerPose {
    pub peer_id: u32,
    pub name: String,
    pub team: i32,
    pub vehicle: String,
    #[serde(default)]
    pub custom_vdf: Option<String>,
    #[serde(default)]
    pub paint: Option<String>,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub vel: [f32; 3],
    pub destroyed: bool,
    #[serde(default)]
    pub on_foot: bool,
    #[serde(default)]
    pub ped_pos: [f32; 3],
    #[serde(default)]
    pub ped_yaw: f32,
    #[serde(default)]
    pub ped_vel: [f32; 3],
    #[serde(default)]
    pub ped_grounded: bool,
    #[serde(default)]
    pub ping_ms: u32,
    #[serde(default)]
    pub ready: bool,
    #[serde(default)]
    pub steer: f32,
    #[serde(default)]
    pub flags: u8,
    #[serde(default)]
    pub wheel_blown: u8,
    #[serde(default)]
    pub ped_anim: u8,
    /// Monotonic server-assigned connection epoch (Wave 88B) so clients reject stale delayed
    /// VDF callbacks from a prior connection even if a `peer_id` is reused.
    #[serde(default)]
    pub conn_gen: u64,
    #[serde(flatten)]
    pub ext: ExtendedPeerState,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomModMeta {
    pub name: String,
    pub sha256: String,
    pub size: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateRoomRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub password: String,
    pub arena: String,
    pub mode: String,
    #[serde(default = "default_max_players")]
    pub max_players: usize,
    #[serde(default)]
    pub ai_bots: u8,
    #[serde(default = "default_ai_difficulty")]
    pub ai_difficulty: u8,
    #[serde(default)]
    pub time_limit_min: u32,
    #[serde(default)]
    pub condition_limit: u32,
    #[serde(default)]
    pub team_count: u8,
    #[serde(default = "default_potato_timer")]
    pub potato_timer_sec: u32,
    #[serde(default)]
    pub max_value: u32,
    #[serde(default)]
    pub max_weight_class: String,
    #[serde(default)]
    pub restrict_flags: Vec<String>,
    #[serde(default)]
    pub auto_respawn: bool,
    #[serde(default)]
    pub sync_launch: bool,
    #[serde(default)]
    pub custom_bots: Vec<MpBotSpec>,
    #[serde(default)]
    pub host: String,
}

fn default_ai_difficulty() -> u8 {
    1
}

// Human peer IDs are allocated globally, not just within a room.
const FIRST_BOT_ID: u32 = 1000;
const MAX_BOTS: u8 = 7;

fn available_bots(max_players: usize, humans: usize) -> u8 {
    max_players
        .saturating_sub(humans.max(1))
        .min(MAX_BOTS as usize) as u8
}

fn default_max_players() -> usize {
    8
}

fn default_potato_timer() -> u32 {
    25
}

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModeScoreEntry {
    #[serde(default, alias = "vehicle_id")]
    pub vid: u32,
    #[serde(default, alias = "player_name")]
    pub name: String,
    #[serde(default)]
    pub team: i32,
    #[serde(default)]
    pub score: i32,
    #[serde(default)]
    pub kills: u32,
    #[serde(default)]
    pub net_kills: Option<i32>,
    #[serde(default)]
    pub deaths: u32,
    #[serde(default)]
    pub catches: u32,
    #[serde(default)]
    pub saves: u32,
    #[serde(default)]
    pub net_saves: Option<i32>,
    #[serde(default)]
    pub laps: u32,
    #[serde(default)]
    pub next_checkpoint: usize,
    #[serde(default)]
    pub last_lap_secs: f32,
    /// All finished laps together, and the host's clock at the start of the running one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub race_secs: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lap_start: Option<f32>,
    /// Missing from older hosts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_in_game: Option<f32>,
    #[serde(default)]
    pub cash: i32,
    #[serde(default)]
    pub wins: u32,
    #[serde(default)]
    pub losses: u32,
    #[serde(default)]
    pub carries: u32,
    #[serde(default)]
    pub ping_ms: u32,
    /// This player left; the name and car are for people who join later.
    #[serde(default)]
    pub gone: bool,
    #[serde(default)]
    pub vehicle: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientPacket {
    Join {
        room: String,
        #[serde(default)]
        room_name: Option<String>,
        #[serde(default)]
        description: Option<String>,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        max_players: Option<usize>,
        name: String,
        arena: String,
        mode: String,
        vehicle: String,
        #[serde(default)]
        custom_vdf: Option<String>,
        #[serde(default)]
        paint: Option<String>,
        #[serde(default)]
        client_version: Option<String>,
        /// The `mod_token` of the connection this player lost.
        #[serde(default)]
        resume: Option<String>,
    },
    State {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bots: Vec<BotPose>,
        pos: [f32; 3],
        rot: [f32; 4],
        vel: [f32; 3],
        destroyed: bool,
        #[serde(default)]
        vehicle: Option<String>,
        #[serde(default)]
        custom_vdf: Option<String>,
        #[serde(default)]
        paint: Option<String>,
        #[serde(default)]
        on_foot: bool,
        #[serde(default)]
        ped_pos: [f32; 3],
        #[serde(default)]
        ped_yaw: f32,
        #[serde(default)]
        ped_vel: [f32; 3],
        #[serde(default)]
        ped_grounded: bool,
        #[serde(default)]
        ping_ms: u32,
        #[serde(default)]
        steer: f32,
        #[serde(default)]
        flags: u8,
        #[serde(default)]
        wheel_blown: u8,
        #[serde(default)]
        ped_anim: u8,
        #[serde(flatten)]
        ext: ExtendedPeerState,
    },
    Fire {
        #[serde(default)]
        bot_id: Option<u32>,
        origin: [f32; 3],
        velocity: [f32; 3],
        damage: f32,
        splash: f32,
        sound: String,
        #[serde(default)]
        weapon_class: Option<String>,
        #[serde(default)]
        target_peer_id: Option<u32>,
    },
    DropHazard {
        #[serde(default)]
        bot_id: Option<u32>,
        kind: String,
        pos: [f32; 3],
        radius: f32,
        damage: f32,
        /// Seconds left. A row added to a running trail ends with the trail.
        #[serde(default)]
        life: Option<f32>,
    },
    Decoy {
        #[serde(default)]
        bot_id: Option<u32>,
        is_flare: bool,
        pos: [f32; 3],
        velocity: [f32; 3],
    },
    Damage {
        #[serde(default)]
        bot_id: Option<u32>,
        target_peer_id: u32,
        amount: f32,
        #[serde(default)]
        weapon_class: Option<String>,
        /// True for the person on foot, false for their car.
        #[serde(default)]
        on_foot: Option<bool>,
        /// The impulse of a cannon or blast, which the car's owner applies.
        #[serde(default)]
        push: Option<[f32; 3]>,
        /// The sender's own wreck blew up. Who set it alight, or 0 for nobody.
        #[serde(default)]
        wreck_of: Option<u32>,
    },
    Killed {
        #[serde(default)]
        attacker_peer_id: Option<u32>,
    },
    BreakProp {
        prop_id: u32,
        velocity: [f32; 3],
        /// How loud a car hit it. Missing for a shot or a blast.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ram: Option<f32>,
    },
    ModeSync {
        mode: String,
        team_scores: [i32; 5],
        #[serde(default)]
        team_count: u8,
        banner: String,
        #[serde(default)]
        match_over: bool,
        #[serde(default)]
        match_exit_due: Option<bool>,
        #[serde(default)]
        match_exit_remaining_sec: Option<f64>,
        #[serde(default)]
        match_time: Option<f32>,
        #[serde(default)]
        trouts: serde_json::Value,
        #[serde(default)]
        potato: serde_json::Value,
        #[serde(default)]
        result: serde_json::Value,
        #[serde(default, deserialize_with = "deserialize_null_default")]
        scores: Vec<ModeScoreEntry>,
    },
    SetMatch {
        #[serde(default)]
        ai_bots: u8,
        #[serde(default = "default_ai_difficulty")]
        ai_difficulty: u8,
        arena: String,
        mode: String,
        #[serde(default)]
        team_count: Option<u8>,
        #[serde(default)]
        sync_launch: Option<bool>,
        #[serde(default)]
        custom_bots: Option<Vec<MpBotSpec>>,
        /// "Change Setup": the rest of the host's form.
        #[serde(default)]
        setup: Option<MatchSetup>,
    },
    RestartMatch,
    Ping {
        ts_ms: u64,
    },
    /// On foot at the door of somebody's car (`by` absent), or the owner's answer to `by`.
    TakeCar {
        car_id: u32,
        #[serde(default)]
        by: Option<u32>,
        #[serde(default)]
        granted: bool,
        /// The car's ammunition and damage: with a question the walker's own, else `car_id`'s.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        load: Option<i82_sim::CarLoad>,
    },
    /// Damage done to scenery that still stands, since the last such packet.
    HurtProps {
        props: Vec<(u32, f32)>,
    },
    /// The spawn marker one of the sender's drivers is about to appear at.
    ClaimSpawn {
        car_id: u32,
        marker: u32,
    },
    SetTeam {
        team: i32,
    },
    SetReady {
        ready: bool,
    },
    /// A car picked in the waiting room, where nobody sends `State`.
    SetCar {
        vehicle: String,
        #[serde(default)]
        custom_vdf: Option<String>,
        #[serde(default)]
        paint: Option<String>,
    },
    KickPeer {
        target_peer_id: u32,
    },
    LaunchMatch,
    Chat {
        text: String,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        target_peer_id: Option<u32>,
        #[serde(default)]
        target_name: Option<String>,
    },
}

/// What the host's form holds besides arena, mode, teams and bots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MatchSetup {
    pub max_players: usize,
    pub time_limit_min: u32,
    pub condition_limit: u32,
    pub potato_timer_sec: u32,
    pub max_value: u32,
    pub max_weight_class: String,
    /// The host's own rules; the arena may add more.
    pub host_flags: Vec<String>,
    pub auto_respawn: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveHazardSnap {
    pub peer_id: u32,
    pub kind: String,
    pub pos: [f32; 3],
    pub radius: f32,
    pub damage: f32,
    pub remaining_life_sec: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerPacket {
    SpawnClaimed {
        car_id: u32,
        marker: u32,
    },
    CarWanted {
        peer_id: u32,
        car_id: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        load: Option<i82_sim::CarLoad>,
    },
    CarTaken {
        peer_id: u32,
        car_id: u32,
        granted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        load: Option<i82_sim::CarLoad>,
    },
    PropsHurt {
        props: Vec<(u32, f32)>,
    },
    Welcome {
        #[serde(default)]
        ai_bots: u8,
        #[serde(default = "default_ai_difficulty")]
        ai_difficulty: u8,
        peer_id: u32,
        host_peer_id: u32,
        room: String,
        room_name: String,
        #[serde(default = "default_max_players")]
        max_players: usize,
        arena: String,
        mode: String,
        team: i32,
        #[serde(default)]
        team_count: u8,
        time_limit_min: u32,
        #[serde(default)]
        condition_limit: u32,
        potato_timer_sec: u32,
        #[serde(default)]
        max_value: u32,
        #[serde(default)]
        max_weight_class: String,
        #[serde(default)]
        restrict_flags: Vec<String>,
        #[serde(default)]
        auto_respawn: bool,
        #[serde(default)]
        sync_launch: bool,
        /// A synchronized match is running: this player comes back to it.
        #[serde(default)]
        launched: bool,
        #[serde(default)]
        host_flags: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        custom_bots: Vec<MpBotSpec>,
        peers: Vec<PeerPose>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bots: Vec<BotPose>,
        broken_props: Vec<u32>,
        #[serde(default)]
        hurt_props: Vec<(u32, f32)>,
        #[serde(default)]
        active_hazards: Vec<ActiveHazardSnap>,
        mods: Vec<RoomModMeta>,
        #[serde(default)]
        mod_token: String,
    },
    HostChanged {
        host_peer_id: u32,
    },
    Error {
        message: String,
        #[serde(default)]
        fatal: bool,
    },
    PeerJoined {
        peer: PeerPose,
        /// The id this player had before their connection broke.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resumes: Option<u32>,
    },
    PeerState {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bots: Vec<BotPose>,
        peer: PeerPose,
    },
    PeerTeamChanged {
        peer_id: u32,
        team: i32,
    },
    PeerReadyChanged {
        peer_id: u32,
        ready: bool,
    },
    PeerCarChanged {
        peer: PeerPose,
    },
    PeerFired {
        peer_id: u32,
        origin: [f32; 3],
        velocity: [f32; 3],
        damage: f32,
        splash: f32,
        sound: String,
        #[serde(default)]
        weapon_class: Option<String>,
        #[serde(default)]
        target_peer_id: Option<u32>,
    },
    PeerDroppedHazard {
        peer_id: u32,
        kind: String,
        pos: [f32; 3],
        radius: f32,
        damage: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        life: Option<f32>,
    },
    PeerDecoy {
        peer_id: u32,
        is_flare: bool,
        pos: [f32; 3],
        velocity: [f32; 3],
    },
    PeerDamaged {
        from_peer_id: u32,
        target_peer_id: u32,
        amount: f32,
        #[serde(default)]
        weapon_class: Option<String>,
        #[serde(default)]
        on_foot: Option<bool>,
        #[serde(default)]
        push: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wreck_of: Option<u32>,
    },
    PeerKilled {
        victim_peer_id: u32,
        #[serde(default)]
        attacker_peer_id: Option<u32>,
    },
    PropBroken {
        peer_id: u32,
        prop_id: u32,
        velocity: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ram: Option<f32>,
    },
    ModeSync {
        from_peer_id: u32,
        #[serde(default)]
        restrict_flags: Vec<String>,
        mode: String,
        team_scores: [i32; 5],
        #[serde(default)]
        team_count: u8,
        banner: String,
        #[serde(default)]
        match_over: bool,
        #[serde(default)]
        match_exit_due: Option<bool>,
        #[serde(default)]
        match_exit_remaining_sec: Option<f64>,
        #[serde(default)]
        match_time: Option<f32>,
        #[serde(default)]
        trouts: serde_json::Value,
        #[serde(default)]
        potato: serde_json::Value,
        #[serde(default)]
        result: serde_json::Value,
        #[serde(default, deserialize_with = "deserialize_null_default")]
        scores: Vec<ModeScoreEntry>,
    },
    ModAvailable {
        #[serde(default)]
        restrict_flags: Vec<String>,
        mod_file: RoomModMeta,
    },
    PeerLeft {
        peer_id: u32,
    },
    MatchChanged {
        #[serde(default)]
        ai_bots: u8,
        #[serde(default = "default_ai_difficulty")]
        ai_difficulty: u8,
        #[serde(default)]
        restrict_flags: Vec<String>,
        arena: String,
        mode: String,
        #[serde(default)]
        team_count: u8,
        #[serde(default)]
        sync_launch: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        custom_bots: Vec<MpBotSpec>,
        #[serde(default)]
        setup: Option<MatchSetup>,
    },
    MatchRestarted {
        by_peer_id: u32,
        arena: String,
        mode: String,
        #[serde(default)]
        team_count: u8,
    },
    MatchLaunched {
        by_peer_id: u32,
        arena: String,
        mode: String,
        #[serde(default)]
        team_count: u8,
    },
    Pong {
        ts_ms: u64,
    },
    Kicked {
        peer_id: u32,
        reason: String,
    },
    Chat {
        from: String,
        text: String,
        #[serde(default)]
        channel: String,
        #[serde(default)]
        team: i32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoomSummary {
    pub room: String,
    pub name: String,
    pub description: String,
    pub host: String,
    pub arena: String,
    pub mode: String,
    pub players: usize,
    pub max_players: usize,
    #[serde(default)]
    pub ai_bots: u8,
    #[serde(default = "default_ai_difficulty")]
    pub ai_difficulty: u8,
    pub time_limit_min: u32,
    #[serde(default)]
    pub condition_limit: u32,
    #[serde(default)]
    pub team_count: u8,
    pub potato_timer_sec: u32,
    #[serde(default)]
    pub max_value: u32,
    #[serde(default)]
    pub max_weight_class: String,
    #[serde(default)]
    pub restrict_flags: Vec<String>,
    #[serde(default)]
    pub auto_respawn: bool,
    #[serde(default)]
    pub sync_launch: bool,
    #[serde(default)]
    pub launched: bool,
    pub persistent: bool,
    pub has_password: bool,
    pub mods: usize,
}

#[derive(Debug)]
struct StoredMod {
    map_rules: Option<MapWeaponRestrictions>,
    meta: RoomModMeta,
    bytes: Vec<u8>,
}

#[derive(Debug, Clone)]
struct StoredHazard {
    peer_id: u32,
    kind: String,
    pos: [f32; 3],
    radius: f32,
    damage: f32,
    expires_at: std::time::Instant,
}

/// Hot Potato never waits for a player to ask for the next car (shell 0x100952a0).
fn always_respawns(mode: &str) -> bool {
    mode.eq_ignore_ascii_case("potato")
}

// The original also allows teams in Scored (shell 0x10095d90).
fn has_team_choice(mode: &str) -> bool {
    mode.eq_ignore_ascii_case("killfest") || mode.eq_ignore_ascii_case("scored")
}

fn effective_team_count(mode: &str, team_count: u8) -> usize {
    if mode.eq_ignore_ascii_case("ctt") {
        2
    } else if has_team_choice(mode) && team_count >= 2 {
        (team_count as usize).clamp(2, 4)
    } else {
        0
    }
}

#[derive(Debug)]
struct RoomState {
    display_name: String,
    description: String,
    host: String,
    password: String,
    max_players: usize,
    ai_bots: u8,
    ai_difficulty: u8,
    time_limit_min: u32,
    condition_limit: u32,
    team_count: u8,
    potato_timer_sec: u32,
    max_value: u32,
    max_weight_class: String,
    // Recompute from these on each map switch, including overlapping host/map flags.
    host_flags: Vec<String>,
    restrict_flags: Vec<String>,
    auto_respawn: bool,
    sync_launch: bool,
    /// A synchronized match is running, so nobody new gets in (1999 readme, line 455).
    launched: bool,
    custom_bots: Vec<MpBotSpec>,
    persistent: bool,
    arena: String,
    mode: String,
    host_peer_id: Option<u32>,
    peers: HashMap<u32, PeerPose>,
    peer_tokens: HashMap<u32, String>,
    /// Token, id and team of players who left, so one who comes back gets their score again.
    departed: Vec<(String, u32, i32)>,
    broken_props: HashSet<u32>,
    /// Damage so far to scenery that still stands.
    hurt_props: HashMap<u32, f32>,
    /// Until then news of broken scenery is still about the match before.
    fresh_scenery: Option<Instant>,
    /// Who has asked for which car and has no answer yet.
    car_wanted: HashMap<u32, u32>,
    active_hazards: Vec<StoredHazard>,
    latest_mode_sync: Option<String>,
    bot_poses: Vec<BotPose>,
    mods: HashMap<String, StoredMod>,
    mod_total_bytes: usize,
    /// When a non-persistent room became empty; cleared while any peer is present.
    empty_since: Option<Instant>,
    tx: broadcast::Sender<RoomMessage>,
}

/// Who a room broadcast is addressed to. Every socket in a room shares one channel, so this is
/// what keeps e.g. team chat off the wire of an opposing team's socket.
#[derive(Debug, Clone)]
enum Audience {
    Room,
    Peers(Vec<u32>),
}

/// One serialized `ServerPacket` on a room's channel.
#[derive(Debug, Clone)]
struct RoomMessage {
    json: String,
    audience: Audience,
}

impl RoomMessage {
    fn to_room(json: String) -> Self {
        Self {
            json,
            audience: Audience::Room,
        }
    }

    fn to_peers(json: String, peers: Vec<u32>) -> Self {
        Self {
            json,
            audience: Audience::Peers(peers),
        }
    }

    fn delivers_to(&self, peer_id: u32) -> bool {
        match &self.audience {
            Audience::Room => true,
            Audience::Peers(peers) => peers.contains(&peer_id),
        }
    }
}

fn normalize_weight_class(input: &str) -> String {
    match input.trim().to_ascii_lowercase().as_str() {
        "bike" | "motorcycle" | "motorcycles" => "motorcycle".to_string(),
        "small" | "light" | "compact" => "light".to_string(),
        "medium" | "mid-size" => "medium".to_string(),
        "large" | "heavy" | "full-size" => "heavy".to_string(),
        "other" | "bus" | "super_heavy" | "super-heavy" => "bus".to_string(),
        "any" => "any".to_string(),
        _ => String::new(),
    }
}

fn weight_class_rank(cls: &str) -> u8 {
    match cls {
        "motorcycle" => 1,
        "light" => 2,
        "medium" => 3,
        "heavy" => 4,
        "bus" => 5,
        _ => u8::MAX,
    }
}

fn classify_vdf_weight_class(
    def: &i82_formats::ascii::VehicleDef,
    chassis_classes: Option<&HashMap<String, String>>,
) -> String {
    let raw_chassis = def.chassis.trim().to_ascii_lowercase();
    let stem = raw_chassis.trim_end_matches(".cdf");
    if let Some(map) = chassis_classes
        && let Some(cls) = map
            .get(&raw_chassis)
            .or_else(|| map.get(stem))
            .or_else(|| map.get(&format!("{stem}.cdf")))
    {
        let norm = normalize_weight_class(cls);
        if !norm.is_empty() && norm != "any" {
            return norm;
        }
    }
    if stem.contains("bike") || stem.contains("cce_bik") {
        return "motorcycle".to_string();
    }
    if stem.contains("bus")
        || stem.contains("semi")
        || stem.contains("6x6")
        || stem.contains("tank")
        || stem.contains("ufo")
        || stem.contains("heli")
        || stem.contains("bnkr")
    {
        return "bus".to_string();
    }
    if stem.contains("golf")
        || stem.contains("mower")
        || stem.contains("bug")
        || stem.contains("beet")
        || stem.contains("mini")
        || stem.contains("trike")
    {
        return "light".to_string();
    }
    match def.weight {
        Some(w) if w <= 2700.0 => "light".to_string(),
        Some(w) if w <= 3400.0 => "medium".to_string(),
        Some(w) if w <= 6500.0 => "heavy".to_string(),
        Some(_) => "bus".to_string(),
        None => "medium".to_string(),
    }
}

fn is_armor_item_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.contains("armor") || low.contains("plate")
}

fn is_special_weapon(mount: &str, name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    !is_armor_item_name(&low)
        && (mount.eq_ignore_ascii_case("special")
            || low.starts_with("gsp")
            || [
                "flare",
                "chaff",
                "no2",
                "n02",
                "nitro",
                "extinguish",
                "fire_x",
                "fire-x",
                "succl",
                "sccl",
            ]
            .iter()
            .any(|id| low.contains(id)))
}

fn is_shield_item_name(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    (low.contains("shield") || low.contains("freshen")) && !is_armor_item_name(&low)
}

fn normalize_restrict_flags(flags: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in flags {
        let f = raw.trim().to_ascii_lowercase();
        if !f.is_empty() && !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

fn map_filename(arena: &str) -> String {
    let key = arena.trim().to_ascii_lowercase();
    if key.ends_with(".msa") {
        key
    } else {
        format!("{key}.msa")
    }
}

fn merged_flags(host: &[String], rules: MapWeaponRestrictions) -> Vec<String> {
    let mut flags = host.to_vec();
    for (enabled, flag) in [
        (rules.no_armor, "no_armor"),
        (rules.no_shields, "no_shields"),
        (rules.no_specials, "no_specials"),
        (rules.no_droppers, "no_droppers"),
        (rules.no_mortars, "no_mortars"),
        (rules.no_bumpers, "no_bumpers"),
        (rules.no_energy_weapons, "no_energy_weapons"),
        (rules.no_liquid_throwers, "no_liquid_throwers"),
    ] {
        if enabled && !flags.iter().any(|f| f == flag) {
            flags.push(flag.to_owned());
        }
    }
    flags
}

/// How long a message from before a restart can still be on its way.
const OLD_NEWS: Duration = Duration::from_secs(1);

impl RoomState {
    /// Passes a walker's question to the car's owner, and the owner's answer to everybody.
    fn take_car(
        &mut self,
        sender: u32,
        car_id: u32,
        by: Option<u32>,
        granted: bool,
        load: Option<i82_sim::CarLoad>,
    ) {
        let load = load.filter(i82_sim::CarLoad::valid);
        let bot = (car_id >= FIRST_BOT_ID && !self.peers.contains_key(&car_id)).then_some(car_id);
        let Some(by) = by else {
            let owner = if bot.is_some() {
                self.host_peer_id
                    .filter(|&h| self.combat_source(h, bot).is_some())
            } else {
                Some(car_id).filter(|id| self.peers.contains_key(id))
            };
            if let Some(owner) = owner.filter(|&o| o != sender)
                && let Ok(j) = serde_json::to_string(&ServerPacket::CarWanted {
                    peer_id: sender,
                    car_id,
                    load,
                })
            {
                self.car_wanted.insert(sender, car_id);
                let _ = self.tx.send(RoomMessage::to_peers(j, vec![owner]));
            }
            return;
        };
        // The owner keeps the car ready until it hears, so a refused answer goes back to it.
        if self.combat_source(sender, bot) != Some(car_id) {
            return;
        }
        let valid = self.car_wanted.get(&by) == Some(&car_id);
        if let Ok(j) = serde_json::to_string(&ServerPacket::CarTaken {
            peer_id: by,
            car_id,
            granted: granted && valid,
            load: load.filter(|_| valid),
        }) {
            let _ = self.tx.send(if valid {
                self.car_wanted.remove(&by);
                RoomMessage::to_room(j)
            } else {
                RoomMessage::to_peers(j, vec![sender])
            });
        }
    }

    fn is_old_news(&self) -> bool {
        self.fresh_scenery
            .is_some_and(|until| Instant::now() < until)
    }

    /// Adds up what several players do to one thing, for the others and for late joiners.
    fn hurt(&mut self, sender: u32, mut props: Vec<(u32, f32)>) {
        if self.is_old_news() {
            return;
        }
        props.truncate(MAX_HURTS);
        props.retain(|(id, hurt)| {
            (0.0..=1e6).contains(hurt)
                && !self.broken_props.contains(id)
                && (self.hurt_props.len() < MAX_BROKEN_PROPS || self.hurt_props.contains_key(id))
        });
        for &(id, hurt) in &props {
            *self.hurt_props.entry(id).or_default() += hurt;
        }
        let others: Vec<u32> = (self.peers.keys().copied())
            .filter(|&p| p != sender)
            .collect();
        if !props.is_empty()
            && let Ok(j) = serde_json::to_string(&ServerPacket::PropsHurt { props })
        {
            let _ = self.tx.send(RoomMessage::to_peers(j, others));
        }
    }

    fn claim_spawn(&self, sender: u32, car_id: u32, marker: u32) {
        let bot = (car_id != sender).then_some(car_id);
        let others: Vec<u32> = (self.peers.keys().copied())
            .filter(|&p| p != sender)
            .collect();
        if self.combat_source(sender, bot) == Some(car_id)
            && let Ok(j) = serde_json::to_string(&ServerPacket::SpawnClaimed { car_id, marker })
        {
            let _ = self.tx.send(RoomMessage::to_peers(j, others));
        }
    }

    fn combat_source(&self, peer_id: u32, bot_id: Option<u32>) -> Option<u32> {
        match bot_id {
            None => Some(peer_id),
            Some(id)
                if self.host_peer_id == Some(peer_id)
                    && (is_parked_id(id)
                        || (FIRST_BOT_ID..FIRST_BOT_ID + u32::from(self.ai_bots))
                            .contains(&id)) =>
            {
                Some(id)
            }
            _ => None,
        }
    }

    fn allows_weapon(&self, class: Option<&str>) -> bool {
        let Some(class) = class else { return true };
        let low = class.trim().to_ascii_lowercase();
        !self.restrict_flags.iter().any(|flag| match flag.as_str() {
            "no_mortars" => low == "mortar",
            "no_energy_weapons" => matches!(
                low.as_str(),
                "laser" | "orbital_uplink" | "karpoon_magma" | "karpoon_havik"
            ),
            "no_liquid_throwers" => matches!(low.as_str(), "flame" | "karpoon_chip"),
            "no_droppers" => low.starts_with("dropper_"),
            "no_bumpers" => matches!(low.as_str(), "bumper" | "cutters"),
            "no_specials" => matches!(
                low.as_str(),
                "flare" | "chaff" | "no2" | "extinguisher" | "succler"
            ),
            _ => false,
        })
    }
}

#[cfg(test)]
fn validate_custom_vdf_for_room(custom_vdf: Option<&str>, room: &RoomState) -> Result<(), String> {
    validate_custom_vdf_for_room_with_classes(custom_vdf, room, None)
}

fn validate_custom_vdf_for_room_with_classes(
    custom_vdf: Option<&str>,
    room: &RoomState,
    chassis_classes: Option<&HashMap<String, String>>,
) -> Result<(), String> {
    let Some(raw) = custom_vdf.filter(|s| !s.trim().is_empty()) else {
        return Ok(());
    };
    if raw.len() > 8192 {
        return Err("Custom vehicle VDF exceeds 8192 bytes".to_string());
    }
    // Retail M6 (`simtext.txt` #112): exact retail invalid-vehicle message without parser jargon.
    let def = i82_formats::ascii::parse_vdf(raw.trim())
        .map_err(|_| "You were booted for having an invalid vehicle!".to_string())?;
    if def.chassis.trim().is_empty() {
        return Err("You were booted for having an invalid vehicle!".to_string());
    }

    if room.max_value > 0
        && let Some(cost) = def.cost
        && cost > room.max_value as f32 + 0.01
    {
        return Err(format!(
            "You have an illegal vehicle! Vehicle value (${cost:.0}) exceeds room limit (${})",
            room.max_value
        ));
    }

    // G2: enforce room max_weight_class server-side using retail carlist/grid class
    let max_cls = normalize_weight_class(&room.max_weight_class);
    if !max_cls.is_empty() && max_cls != "any" {
        let veh_cls = classify_vdf_weight_class(&def, chassis_classes);
        if weight_class_rank(&veh_cls) > weight_class_rank(&max_cls) {
            return Err(format!(
                "You have an illegal vehicle! Vehicle weight class ({veh_cls}) exceeds room limit ({max_cls})"
            ));
        }
    }

    // G1 + M9: retail readme cap — at most 1 non-armor shield (scan Shields {} and legacy Weapons {})
    // and 2 specials (G5: Armor placed under Specials {} in retail files is excluded)
    let shield_count = def
        .shields
        .iter()
        .filter(|s| !is_armor_item_name(&s.name))
        .count()
        + def
            .weapons
            .iter()
            .filter(|w| is_shield_item_name(&w.name))
            .count();
    if shield_count > 1 {
        return Err(format!(
            "You have an illegal vehicle! Vehicle exceeds retail limit of 1 shield ({shield_count} mounted)"
        ));
    }
    let special_count = def
        .specials
        .iter()
        .filter(|s| !is_armor_item_name(&s.name))
        .count()
        + def
            .weapons
            .iter()
            .filter(|w| is_special_weapon(&w.mount, &w.name))
            .count();
    if special_count > 2 {
        return Err(format!(
            "You have an illegal vehicle! Vehicle exceeds retail limit of 2 specials ({special_count} mounted)"
        ));
    }

    // The garage never puts two parts on one square, so such a file was edited by hand.
    // Only the giant robot really carries its guns that way.
    let robot = def.chassis.trim().eq_ignore_ascii_case("crobot.cdf");
    let mut squares = std::collections::HashSet::new();
    for part in def.weapons.iter().chain(&def.specials).chain(&def.shields) {
        if !robot && !squares.insert((part.mount.trim().to_ascii_lowercase(), part.x, part.y)) {
            return Err(format!(
                "You have an illegal vehicle! {} shares a square with another part",
                part.name
            ));
        }
    }

    for flag in &room.restrict_flags {
        match flag.trim().to_ascii_lowercase().as_str() {
            "no_specials" => {
                if let Some(sp) = def.specials.iter().find(|s| !is_armor_item_name(&s.name)) {
                    return Err(format!(
                        "Vehicle violates room rule no_specials ({})",
                        sp.name
                    ));
                }
                if let Some(w) = def
                    .weapons
                    .iter()
                    .find(|w| is_special_weapon(&w.mount, &w.name))
                {
                    return Err(format!(
                        "Vehicle violates room rule no_specials ({})",
                        w.name
                    ));
                }
            }
            "no_missiles" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let low = w.name.to_ascii_lowercase();
                    // The original's readme: mortars are in the rocket/missile family.
                    ["missile", "rocket", "mortar", "aim-nein", "dr. radar"]
                        .iter()
                        .any(|n| low.contains(n))
                }) {
                    return Err(format!(
                        "Vehicle violates room rule no_missiles ({})",
                        w.name
                    ));
                }
            }
            "no_droppers" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let mount_low = w.mount.to_ascii_lowercase();
                    let low = w.name.to_ascii_lowercase();
                    mount_low.contains("dropper")
                        || low.contains("dropper")
                        || low == "gdfire"
                        || low.contains("fire_drop")
                        || low.contains("oil")
                        || low.contains("mine")
                        || low.contains("lava")
                        || low.contains("paint")
                        || low.contains("spray")
                }) {
                    return Err(format!(
                        "Vehicle violates room rule no_droppers ({})",
                        w.name
                    ));
                }
            }
            "no_mortars" | "no_liquid_throwers" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let low = w.name.to_ascii_lowercase();
                    if flag == "no_mortars" {
                        low.contains("mortar")
                    } else {
                        low.contains("flame")
                            || low.contains("fire-fry")
                            || low.contains("chip")
                            || low.starts_with("gflthro")
                    }
                }) {
                    return Err(format!("Vehicle violates room rule {flag} ({})", w.name));
                }
            }
            "no_lasers" | "no_energy_weapons" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let low = w.name.to_ascii_lowercase();
                    low.contains("laser")
                        || low.contains("uplink")
                        || low.contains("l.a.r.s")
                        || low.contains("lars")
                        || (flag == "no_energy_weapons"
                            && (low.contains("magma")
                                || low.contains("havik")
                                || matches!(low.as_str(), "ghakarpo" | "gmakarpo")))
                }) {
                    return Err(format!("Vehicle violates room rule {flag} ({})", w.name));
                }
            }
            "no_weapons" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let m = w.mount.to_ascii_lowercase();
                    !m.contains("special")
                        && !is_armor_item_name(&w.name)
                        && !is_shield_item_name(&w.name)
                }) {
                    return Err(format!(
                        "Vehicle violates room rule no_weapons ({})",
                        w.name
                    ));
                }
            }
            "no_armor" => {
                if def.armor.is_some_and(|armor| armor > 10_000) {
                    return Err(
                        "Vehicle violates room rule no_armor (armor exceeds 10000)".to_string()
                    );
                }
                if let Some(item) = def
                    .shields
                    .iter()
                    .chain(def.specials.iter())
                    .chain(def.weapons.iter())
                    .find(|w| is_armor_item_name(&w.name))
                {
                    return Err(format!(
                        "Vehicle violates room rule no_armor ({})",
                        item.name
                    ));
                }
            }
            "no_shields" => {
                if let Some(s) = def.shields.iter().find(|s| !is_armor_item_name(&s.name)) {
                    return Err(format!(
                        "Vehicle violates room rule no_shields ({})",
                        s.name
                    ));
                }
                if let Some(w) = def.weapons.iter().find(|w| is_shield_item_name(&w.name)) {
                    return Err(format!(
                        "Vehicle violates room rule no_shields ({})",
                        w.name
                    ));
                }
            }
            "no_slug" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let low = w.name.to_ascii_lowercase();
                    low.contains("machine")
                        || low.contains("gatling")
                        || low.contains("cannon")
                        || low.contains("mg")
                        || low.contains("auto")
                        || low.contains("slug")
                        || low.contains("homekeeper")
                }) {
                    return Err(format!("Vehicle violates room rule no_slug ({})", w.name));
                }
            }
            "no_flame_mortar" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let low = w.name.to_ascii_lowercase();
                    low.contains("flame") || low.contains("fire-fry") || low.contains("mortar")
                }) {
                    return Err(format!(
                        "Vehicle violates room rule no_flame_mortar ({})",
                        w.name
                    ));
                }
            }
            "no_bumpers" => {
                if let Some(w) = def.weapons.iter().find(|w| {
                    let m = w.mount.to_ascii_lowercase();
                    let low = w.name.to_ascii_lowercase();
                    m.contains("bumper")
                        || low.contains("bumper")
                        || low.contains("ram")
                        || low.contains("cutter")
                        || low.contains("carbide")
                }) {
                    return Err(format!(
                        "Vehicle violates room rule no_bumpers ({})",
                        w.name
                    ));
                }
            }
            _ => {}
        }
    }

    Ok(())
}

/// Numbers a name that somebody in the room already has.
fn free_name(name: String, room: &RoomState) -> String {
    let taken = |n: &str| room.peers.values().any(|p| p.name.eq_ignore_ascii_case(n));
    if !taken(&name) {
        return name;
    }
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|n| !taken(n))
        .expect("a room has few players")
}

fn slugify_room_key(input: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in input.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "custom-game".to_string()
    } else {
        trimmed
    }
}

/// Token bucket metering one socket's inbound JSON packets.
#[derive(Debug)]
struct PacketRateLimiter {
    tokens: f64,
    updated: Instant,
    dropped: u32,
}

impl PacketRateLimiter {
    fn new(now: Instant) -> Self {
        Self {
            tokens: PACKET_BURST,
            updated: now,
            dropped: 0,
        }
    }

    /// Refills for the time since the last call, then charges one token. Returns `false` (and
    /// counts a drop) when less than one token is available.
    fn admit(&mut self, now: Instant) -> bool {
        self.tokens = (self.tokens
            + now.saturating_duration_since(self.updated).as_secs_f64() * PACKET_REFILL_PER_SEC)
            .min(PACKET_BURST);
        self.updated = now;
        if self.tokens < 1.0 {
            self.dropped = self.dropped.saturating_add(1);
            false
        } else {
            self.tokens -= 1.0;
            true
        }
    }
}

/// Drops a client packet that would poison other peers' state, or bounds its numbers in place.
///
/// JSON carries no NaN, so a non-finite value reaching here is an infinity from an overflowing
/// exponent such as `1e40`.
fn sanitize_client_packet(mut packet: ClientPacket) -> Option<ClientPacket> {
    match &mut packet {
        // Negative damage would heal the target on every peer that applies it.
        ClientPacket::Damage { amount, push, .. } => {
            if !amount.is_finite() || *amount < 0.0 || push.is_some_and(|p| !all_finite(p)) {
                return None;
            }
            *amount = amount.min(MAX_DAMAGE_AMOUNT);
        }
        ClientPacket::Fire {
            origin,
            velocity,
            damage,
            splash,
            ..
        } => {
            if !all_finite(*origin) || !all_finite(*velocity) {
                return None;
            }
            *damage = damage.clamp(0.0, MAX_DAMAGE_AMOUNT);
            *splash = splash.clamp(0.0, MAX_FIRE_SPLASH);
        }
        ClientPacket::DropHazard {
            pos,
            radius,
            damage,
            life,
            ..
        } => {
            if !all_finite(*pos) {
                return None;
            }
            *life = life.filter(|s| s.is_finite()).map(|s| s.clamp(0.1, 28.0));
            *radius = radius.clamp(MIN_HAZARD_RADIUS, MAX_HAZARD_RADIUS);
            *damage = damage.clamp(0.0, MAX_HAZARD_DAMAGE);
        }
        ClientPacket::Decoy { pos, velocity, .. } => {
            if !all_finite(*pos) || !all_finite(*velocity) {
                return None;
            }
        }
        ClientPacket::State {
            pos,
            rot,
            vel,
            ped_pos,
            ped_yaw,
            ped_vel,
            ext,
            ..
        } => {
            if !all_finite(*pos)
                || !all_finite(*rot)
                || !all_finite(*vel)
                || !ped_yaw.is_finite()
                || !all_finite(*ped_pos)
                || !all_finite(*ped_vel)
            {
                return None;
            }
            ext.sanitize();
        }
        _ => {}
    }
    Some(packet)
}

fn all_finite(values: impl IntoIterator<Item = f32>) -> bool {
    values.into_iter().all(f32::is_finite)
}

/// Sizes and prices from the game files. Without them only the car's own text can be checked.
#[derive(Debug, Default)]
struct PartRules {
    /// By id, file stem and name, in lower case.
    parts: HashMap<String, PartShape>,
    /// Cheapest car on each chassis file.
    cars: HashMap<String, u32>,
}

#[derive(Debug, Clone, Copy)]
struct PartShape {
    width: u32,
    height: u32,
    mask: u32,
    cost: u32,
}

impl PartRules {
    fn load(vfs: &dyn VfsProvider, vehicles: &[VehicleCatalogEntry]) -> Self {
        let mut rules = Self::default();
        for part in scan_weapons(vfs) {
            let shape = PartShape {
                width: part.width,
                height: part.height,
                mask: part.mask,
                cost: part.cost,
            };
            for key in [part.id, part.file_stem, part.name] {
                let key = key.trim().to_ascii_lowercase();
                rules.parts.entry(key).or_insert(shape);
            }
        }
        for car in vehicles {
            let chassis = car.chassis.trim().to_ascii_lowercase();
            let price = rules.cars.entry(chassis).or_insert(car.cost);
            *price = car.cost.min(*price);
        }
        rules
    }

    /// Refuses parts that lie over each other, and cars worth more than their text claims.
    fn check(&self, custom_vdf: Option<&str>, room: &RoomState) -> Result<(), String> {
        let Some(def) = custom_vdf.and_then(|raw| i82_formats::ascii::parse_vdf(raw.trim()).ok())
        else {
            return Ok(());
        };
        let chassis = def.chassis.trim().to_ascii_lowercase();
        let mut worth = self.cars.get(&chassis).copied().unwrap_or(0);
        for (tiers, fitted) in [
            (default_engine_tiers(), def.engine),
            (default_transmission_tiers(), def.transmission),
            (default_suspension_tiers(), def.suspension),
            (default_brakes_tiers(), def.brakes),
        ] {
            worth += tiers.get(fitted as usize).map_or(0, |t| t.cost);
        }
        let mut squares = HashSet::new();
        for part in def.weapons.iter().chain(&def.specials).chain(&def.shields) {
            let Some(shape) = self.parts.get(&part.name.trim().to_ascii_lowercase()) else {
                continue;
            };
            worth = worth.saturating_add(shape.cost);
            let mount = part.mount.trim().to_ascii_lowercase();
            for i in 0..(shape.width * shape.height).min(32) {
                if shape.mask != 0 && (shape.mask >> (31 - i)) & 1 == 0 {
                    continue;
                }
                let x = i64::from(part.x) + i64::from(i % shape.width);
                let y = i64::from(part.y) + i64::from(i / shape.width);
                // Only the giant robot really carries its guns on top of each other.
                if !squares.insert((mount.clone(), x, y)) && chassis != "crobot.cdf" {
                    return Err(format!(
                        "You have an illegal vehicle! {} lies over another part",
                        part.name
                    ));
                }
            }
        }
        if room.max_value > 0 && worth > room.max_value {
            return Err(format!(
                "You have an illegal vehicle! Vehicle value (${worth}) exceeds room limit (${})",
                room.max_value
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Default)]
pub struct MpHub {
    next_peer_id: AtomicU32,
    next_conn_gen: AtomicU64,
    rooms: RwLock<HashMap<String, RoomState>>,
    map_rules: HashMap<String, MapWeaponRestrictions>,
    chassis_classes: HashMap<String, String>,
    part_rules: PartRules,
    /// Close signal per live socket, keyed by peer id and raised by `KickPeer`. An entry exists
    /// for exactly as long as that socket's task runs.
    kick_signals: Mutex<HashMap<u32, watch::Sender<bool>>>,
}

impl MpHub {
    pub fn new() -> Arc<Self> {
        Self::with_chassis_classes(HashMap::new())
    }

    pub fn with_chassis_classes(chassis_classes: HashMap<String, String>) -> Arc<Self> {
        Self::with_maps(chassis_classes, HashMap::new(), PartRules::default())
    }

    pub fn with_vfs(
        chassis_classes: HashMap<String, String>,
        vfs: &dyn VfsProvider,
        vehicles: &[VehicleCatalogEntry],
    ) -> Arc<Self> {
        let maps = vfs
            .list_by_ext("msa")
            .into_iter()
            .filter_map(|name| {
                let bytes = vfs.read_bytes(&name).ok()?;
                let level = parse_msa(&decode_i82_text(&bytes)).ok()?;
                Some((map_filename(&name), level.world.restrictions))
            })
            .collect();
        Self::with_maps(chassis_classes, maps, PartRules::load(vfs, vehicles))
    }

    fn with_maps(
        chassis_classes: HashMap<String, String>,
        map_rules: HashMap<String, MapWeaponRestrictions>,
        part_rules: PartRules,
    ) -> Arc<Self> {
        let mut initial = HashMap::new();
        for (id, name, desc, arena, mode) in OFFICIAL_ROOMS {
            let (tx, _) = broadcast::channel(256);
            initial.insert(
                id.to_string(),
                RoomState {
                    display_name: name.to_string(),
                    description: desc.to_string(),
                    host: "DynaDyne Dedicated".to_string(),
                    password: String::new(),
                    max_players: 8,
                    time_limit_min: 0,
                    condition_limit: 0,
                    team_count: 0,
                    ai_bots: 0,
                    ai_difficulty: 1,
                    potato_timer_sec: 25,
                    max_value: 0,
                    max_weight_class: String::new(),
                    host_flags: Vec::new(),
                    restrict_flags: merged_flags(
                        &[],
                        map_rules
                            .get(&map_filename(arena))
                            .copied()
                            .unwrap_or_default(),
                    ),
                    auto_respawn: false,
                    sync_launch: false,
                    launched: false,
                    custom_bots: Vec::new(),
                    persistent: true,
                    arena: arena.to_string(),
                    mode: mode.to_string(),
                    host_peer_id: None,
                    peers: HashMap::new(),
                    peer_tokens: HashMap::new(),
                    departed: Vec::new(),
                    broken_props: HashSet::new(),
                    hurt_props: HashMap::new(),
                    fresh_scenery: None,
                    car_wanted: HashMap::new(),
                    active_hazards: Vec::new(),
                    latest_mode_sync: None,
                    bot_poses: Vec::new(),
                    mods: HashMap::new(),
                    mod_total_bytes: 0,
                    empty_since: None,
                    tx,
                },
            );
        }

        Arc::new(Self {
            next_peer_id: AtomicU32::new(100),
            next_conn_gen: AtomicU64::new(1),
            rooms: RwLock::new(initial),
            map_rules,
            chassis_classes,
            part_rules,
            kick_signals: Mutex::new(HashMap::new()),
        })
    }

    fn check_car(&self, custom_vdf: Option<&str>, room: &RoomState) -> Result<(), String> {
        validate_custom_vdf_for_room_with_classes(custom_vdf, room, Some(&self.chassis_classes))?;
        self.part_rules.check(custom_vdf, room)
    }

    fn refresh_map_rules(&self, room: &mut RoomState) {
        let name = map_filename(&room.arena);
        // The room overlay wins over server assets, just like the client's VFS.
        let rules = room
            .mods
            .get(&name)
            .and_then(|m| m.map_rules)
            .or_else(|| self.map_rules.get(&name).copied())
            .unwrap_or_default();
        let flags = merged_flags(&room.host_flags, rules);
        if flags != room.restrict_flags {
            room.restrict_flags = flags;
            room.latest_mode_sync = None;
            if rules.no_droppers {
                room.active_hazards.clear();
            }
        }
        // Late joiners must not receive a build that the map or the new limits reject.
        let invalid: Vec<_> = room
            .peers
            .values()
            .filter(|peer| self.check_car(peer.custom_vdf.as_deref(), room).is_err())
            .map(|peer| peer.peer_id)
            .collect();
        for id in invalid {
            if let Some(peer) = room.peers.get_mut(&id) {
                peer.custom_vdf = None;
            }
        }
    }

    fn prune_idle_rooms(rooms: &mut HashMap<String, RoomState>, now: Instant) {
        rooms.retain(|_, r| {
            r.persistent
                || !r.peers.is_empty()
                || r.empty_since
                    .is_none_or(|since| now.saturating_duration_since(since) < IDLE_ROOM_TTL)
        });
    }

    pub async fn list_rooms(&self) -> Vec<RoomSummary> {
        self.list_rooms_at(Instant::now()).await
    }

    async fn list_rooms_at(&self, now: Instant) -> Vec<RoomSummary> {
        let mut rooms = self.rooms.write().await;
        Self::prune_idle_rooms(&mut rooms, now);
        let mut out: Vec<RoomSummary> = rooms
            .iter()
            .map(|(id, r)| RoomSummary {
                room: id.clone(),
                name: r.display_name.clone(),
                description: r.description.clone(),
                host: r.host.clone(),
                arena: r.arena.clone(),
                mode: r.mode.clone(),
                players: r.peers.len(),
                max_players: r.max_players,
                time_limit_min: r.time_limit_min,
                condition_limit: r.condition_limit,
                team_count: r.team_count,
                ai_bots: r.ai_bots,
                ai_difficulty: r.ai_difficulty,
                potato_timer_sec: r.potato_timer_sec,
                max_value: r.max_value,
                max_weight_class: r.max_weight_class.clone(),
                restrict_flags: r.restrict_flags.clone(),
                auto_respawn: r.auto_respawn,
                sync_launch: r.sync_launch,
                launched: r.launched,
                persistent: r.persistent,
                has_password: !r.password.is_empty(),
                mods: r.mods.len(),
            })
            .collect();
        out.sort_by(|a, b| {
            b.players
                .cmp(&a.players)
                .then_with(|| b.persistent.cmp(&a.persistent))
                .then_with(|| a.name.cmp(&b.name))
        });
        out
    }

    pub async fn create_room(&self, req: CreateRoomRequest) -> Result<RoomSummary, &'static str> {
        self.create_room_at(req, Instant::now()).await
    }

    async fn create_room_at(
        &self,
        req: CreateRoomRequest,
        now: Instant,
    ) -> Result<RoomSummary, &'static str> {
        let display_name = req.name.trim().to_string();
        if display_name.is_empty() {
            return Err("game name is required");
        }
        let base_key = slugify_room_key(&display_name);
        let mut rooms = self.rooms.write().await;
        Self::prune_idle_rooms(&mut rooms, now);
        if rooms.len() >= 64 {
            return Err("room limit reached (max 64 active rooms)");
        }
        let mut room_key = base_key.clone();
        let mut suffix = 2u32;
        while rooms.contains_key(&room_key) {
            room_key = format!("{base_key}-{suffix}");
            suffix += 1;
        }
        let arena = if req.arena.trim().is_empty() {
            "m10".to_string()
        } else {
            req.arena.trim().to_ascii_lowercase()
        };
        let mode = if req.mode.trim().is_empty() {
            "ctt".to_string()
        } else {
            req.mode.trim().to_ascii_lowercase()
        };
        let max_players = req.max_players.clamp(2, 8);
        let custom_bots =
            sanitize_custom_bots(req.custom_bots, available_bots(max_players, 0) as usize);
        let ai_bots = if !custom_bots.is_empty() {
            custom_bots.len() as u8
        } else {
            req.ai_bots.min(available_bots(max_players, 0))
        };
        let ai_difficulty = req.ai_difficulty.min(2);
        let time_limit_min = req.time_limit_min.min(999);
        let condition_limit = req.condition_limit.min(999);
        let team_count = if has_team_choice(&mode) && req.team_count >= 2 {
            req.team_count.clamp(2, 4)
        } else {
            0
        };
        let potato_timer_sec = req.potato_timer_sec.clamp(15, 300);
        let max_value = req.max_value;
        let auto_respawn = req.auto_respawn || always_respawns(&mode);
        let max_weight_class = normalize_weight_class(&req.max_weight_class);
        let host_flags = normalize_restrict_flags(req.restrict_flags);
        let restrict_flags = merged_flags(
            &host_flags,
            self.map_rules
                .get(&map_filename(&arena))
                .copied()
                .unwrap_or_default(),
        );
        let host = if req.host.trim().is_empty() {
            "Player Host".to_string()
        } else {
            req.host.trim().to_string()
        };
        let password = req.password.trim().to_string();
        let description = req.description.trim().to_string();
        let (tx, _) = broadcast::channel(256);
        let summary = RoomSummary {
            room: room_key.clone(),
            name: display_name.clone(),
            description: description.clone(),
            host: host.clone(),
            arena: arena.clone(),
            mode: mode.clone(),
            players: 0,
            max_players,
            ai_bots,
            ai_difficulty,
            time_limit_min,
            condition_limit,
            team_count,
            potato_timer_sec,
            max_value,
            max_weight_class: max_weight_class.clone(),
            restrict_flags: restrict_flags.clone(),
            auto_respawn,
            sync_launch: req.sync_launch,
            launched: false,
            persistent: false,
            has_password: !password.is_empty(),
            mods: 0,
        };
        rooms.insert(
            room_key,
            RoomState {
                display_name,
                description,
                host,
                password,
                max_players,
                ai_bots,
                ai_difficulty,
                time_limit_min,
                condition_limit,
                team_count,
                potato_timer_sec,
                max_value,
                max_weight_class,
                host_flags,
                restrict_flags,
                auto_respawn,
                sync_launch: req.sync_launch,
                launched: false,
                custom_bots,
                persistent: false,
                arena,
                mode,
                host_peer_id: None,
                peers: HashMap::new(),
                peer_tokens: HashMap::new(),
                departed: Vec::new(),
                broken_props: HashSet::new(),
                hurt_props: HashMap::new(),
                fresh_scenery: None,
                car_wanted: HashMap::new(),
                active_hazards: Vec::new(),
                latest_mode_sync: None,
                bot_poses: Vec::new(),
                mods: HashMap::new(),
                mod_total_bytes: 0,
                empty_since: Some(now),
                tx,
            },
        );
        Ok(summary)
    }

    /// Closes the connection that still holds this token.
    async fn drop_stale_connection(&self, room_key: &str, token: &str) {
        let old = self.rooms.read().await.get(room_key).and_then(|r| {
            let mut tokens = r.peer_tokens.iter();
            tokens.find(|(_, t)| *t == token).map(|(id, _)| *id)
        });
        if let Some(old) = old {
            if let Some(kick) = self.kick_signals.lock().await.get(&old) {
                kick.send_replace(true);
            }
            self.remove_peer_from_room(room_key, old).await;
        }
    }

    pub async fn remove_peer_from_room(&self, room_key: &str, peer_id: u32) {
        let mut rooms = self.rooms.write().await;
        if let Some(r) = rooms.get_mut(room_key) {
            // `KickPeer` removes a kicked peer here and its own socket cleanup calls in again
            // afterwards: only the call that finds the peer announces the departure.
            let gone = r.peers.remove(&peer_id);
            r.car_wanted.remove(&peer_id);
            let was_present = gone.is_some();
            if let Some((token, peer)) = r.peer_tokens.remove(&peer_id).zip(gone) {
                r.departed.push((token, peer_id, peer.team));
                let extra = r.departed.len().saturating_sub(MAX_DEPARTED);
                r.departed.drain(..extra);
            }
            if was_present && let Ok(j) = serde_json::to_string(&ServerPacket::PeerLeft { peer_id })
            {
                let _ = r.tx.send(RoomMessage::to_room(j));
            }
            if r.peers.is_empty() {
                r.launched = false;
                r.departed.clear();
                r.host_peer_id = None;
                r.latest_mode_sync = None;
                if r.persistent {
                    r.bot_poses.clear();
                    r.ai_bots = 0;
                    r.ai_difficulty = default_ai_difficulty();
                    r.broken_props.clear();
                    r.hurt_props.clear();
                    r.active_hazards.clear();
                    r.mods.clear();
                    r.mod_total_bytes = 0;
                    r.custom_bots.clear();
                    if let Some(&(_, _, _, arena, mode)) =
                        OFFICIAL_ROOMS.iter().find(|o| o.0 == room_key)
                    {
                        r.arena = arena.to_string();
                        r.mode = mode.to_string();
                        r.team_count = 0;
                        r.sync_launch = false;
                        r.host_flags.clear();
                        self.refresh_map_rules(r);
                    }
                } else {
                    rooms.remove(room_key);
                }
            } else if r.host_peer_id == Some(peer_id) {
                let next_host = r.peers.keys().copied().min();
                r.host_peer_id = next_host;
                if let Some(hid) = next_host {
                    if let Some(p) = r.peers.get(&hid) {
                        r.host = p.name.clone();
                    }
                    if let Ok(j) =
                        serde_json::to_string(&ServerPacket::HostChanged { host_peer_id: hid })
                    {
                        let _ = r.tx.send(RoomMessage::to_room(j));
                    }
                }
            }
        }
    }

    pub async fn verify_mod_token(&self, room: &str, token: &str) -> bool {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return false;
        }
        let room_key = room.trim().to_ascii_lowercase();
        let rooms = self.rooms.read().await;
        rooms
            .get(&room_key)
            .is_some_and(|r| r.peer_tokens.values().any(|t| t == trimmed))
    }

    pub async fn store_room_mod(
        &self,
        room: &str,
        name: &str,
        sha256: String,
        bytes: Vec<u8>,
    ) -> Result<RoomModMeta, &'static str> {
        let clean_name = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        if clean_name.is_empty() || clean_name.contains("..") {
            return Err("invalid mod filename");
        }
        let room_key = room.trim().to_ascii_lowercase();
        if room_key.is_empty() {
            return Err("invalid room");
        }
        if bytes.len() > MAX_ROOM_MOD_BYTES {
            return Err("room mod quota exceeded");
        }
        // Parse once, outside the rooms lock, including uploads for a future SetMatch.
        let map_rules = if clean_name.ends_with(".msa") {
            Some(
                parse_msa(&decode_i82_text(&bytes))
                    .map_err(|_| "invalid arena file")?
                    .world
                    .restrictions,
            )
        } else {
            None
        };
        let mut rooms = self.rooms.write().await;
        let Some(r) = rooms.get_mut(&room_key) else {
            return Err("room not found");
        };
        let prev_size = r.mods.get(&clean_name).map_or(0, |m| m.bytes.len());
        let next_total = r.mod_total_bytes.saturating_sub(prev_size) + bytes.len();
        if next_total > MAX_ROOM_MOD_BYTES {
            return Err("room mod quota exceeded");
        }
        r.mod_total_bytes = next_total;
        let meta = RoomModMeta {
            name: clean_name.clone(),
            sha256,
            size: bytes.len(),
        };
        r.mods.insert(
            clean_name,
            StoredMod {
                map_rules,
                meta: meta.clone(),
                bytes,
            },
        );
        if map_rules.is_some() && meta.name == map_filename(&r.arena) {
            self.refresh_map_rules(r);
        }
        if let Ok(j) = serde_json::to_string(&ServerPacket::ModAvailable {
            restrict_flags: r.restrict_flags.clone(),
            mod_file: meta.clone(),
        }) {
            let _ = r.tx.send(RoomMessage::to_room(j));
        }
        Ok(meta)
    }

    pub async fn get_room_mod(&self, room: &str, name: &str) -> Option<Vec<u8>> {
        let clean_name = name.trim().to_ascii_lowercase();
        let room_key = room.trim().to_ascii_lowercase();
        let rooms = self.rooms.read().await;
        rooms
            .get(&room_key)?
            .mods
            .get(&clean_name)
            .map(|m| m.bytes.clone())
    }

    pub async fn handle_socket(self: Arc<Self>, mut socket: WebSocket) {
        let peer_id = loop {
            let id = self.next_peer_id.fetch_add(1, Ordering::Relaxed);
            if id > 1 && !(FIRST_BOT_ID..FIRST_PARKED_ID + MAX_PARKED).contains(&id) {
                break id;
            }
        };
        let (kick_tx, mut kick_rx) = watch::channel(false);
        self.kick_signals.lock().await.insert(peer_id, kick_tx);
        let mut joined_room: Option<String> = None;
        let mut rx: Option<broadcast::Receiver<RoomMessage>> = None;
        let mut limiter = PacketRateLimiter::new(Instant::now());
        let mut logged_invalid_packet = false;
        // Browsers and tungstenite answer pings themselves, even while a game loads or its tab is
        // hidden, so silence means the connection is gone.
        let mut heartbeat = tokio::time::interval(HEARTBEAT);
        let mut last_heard = Instant::now();

        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if last_heard.elapsed() > PEER_TIMEOUT {
                        eprintln!("[mp] peer {peer_id} timed out");
                        break;
                    }
                    if socket.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
                incoming = socket.recv() => {
                    let Some(Ok(msg)) = incoming else {
                        break;
                    };
                    last_heard = Instant::now();
                    let Message::Text(text) = msg else {
                        if matches!(msg, Message::Close(_)) {
                            break;
                        }
                        continue;
                    };
                    if !limiter.admit(Instant::now()) {
                        if limiter.dropped == 1 {
                            eprintln!(
                                "[mp] peer {peer_id} exceeded the inbound packet rate limit; dropping excess packets"
                            );
                        }
                        // A bounded heads-up, then quiet: warnings must not become an amplifier.
                        if limiter.dropped <= RATE_LIMIT_WARNINGS {
                            let warn_json = serde_json::to_string(&ServerPacket::Error {
                                message: "Rate limit exceeded: packets are being dropped".to_string(),
                                fatal: false,
                            })
                            .unwrap_or_default();
                            if socket.send(Message::Text(warn_json.into())).await.is_err() {
                                break;
                            }
                        }
                        continue;
                    }
                    let Ok(packet) = serde_json::from_str::<ClientPacket>(&text) else {
                        continue;
                    };
                    let Some(packet) = sanitize_client_packet(packet) else {
                        if !logged_invalid_packet {
                            logged_invalid_packet = true;
                            eprintln!(
                                "[mp] peer {peer_id} sent a packet with an invalid numeric payload; dropped (further drops from this peer are not logged)"
                            );
                        }
                        continue;
                    };
                    match packet {
                        ClientPacket::Join {
                            room,
                            room_name,
                            description,
                            password,
                            max_players,
                            name,
                            arena,
                            mode,
                            vehicle,
                            custom_vdf,
                            paint,
                            client_version,
                            resume,
                        } => {
                            // One room per socket. Accepting a second Join left this peer behind in
                            // its first room as a ghost that counted toward the player cap and, as
                            // host, never spoke again.
                            if joined_room.is_some() {
                                let err_json = serde_json::to_string(&ServerPacket::Error {
                                    message: "Already joined a room; disconnect before joining another"
                                        .to_string(),
                                    fatal: false,
                                })
                                .unwrap_or_default();
                                if socket.send(Message::Text(err_json.into())).await.is_err() {
                                    break;
                                }
                                continue;
                            }
                            let room_key = if room.trim().is_empty() {
                                "official-circle-trout".to_string()
                            } else {
                                room.trim().to_ascii_lowercase()
                            };
                            // The old connection may not have timed out yet.
                            let resume = resume.filter(|t| !t.is_empty());
                            if let Some(token) = &resume {
                                self.drop_stale_connection(&room_key, token).await;
                            }
                            let join_res: Result<(String, Option<String>, broadcast::Receiver<RoomMessage>), String> = {
                                let now = Instant::now();
                                let mut rooms = self.rooms.write().await;
                                Self::prune_idle_rooms(&mut rooms, now);
                                let display_name = room_name
                                    .filter(|s| !s.trim().is_empty())
                                    .unwrap_or_else(|| room.trim().to_string());
                                let driver_name = if name.trim().is_empty() {
                                    format!("Driver-{peer_id}")
                                } else {
                                    name.trim().chars().take(32).collect()
                                };
                                let supplied_pw = password.unwrap_or_default().trim().to_string();
                                // M6: enforce the same 64-room cap on implicit Join room creation
                                if let Some(ver) = client_version.as_deref().map(str::trim).filter(|v| !v.is_empty())
                                    && ver != MP_PROTOCOL_VERSION
                                {
                                    // Retail M6 (`simtext.txt` #116)
                                    Err("You do not have the same version of I82 as the host!".to_string())
                                } else if !rooms.contains_key(&room_key) && rooms.len() >= 64 {
                                    Err("Too many active rooms on server".to_string())
                                } else {
                                let r = rooms.entry(room_key.clone()).or_insert_with(|| {
                                    let (tx, _) = broadcast::channel(256);
                                    RoomState {
                                        display_name: if display_name.is_empty() {
                                            room_key.clone()
                                        } else {
                                            display_name
                                        },
                                        description: description
                                            .unwrap_or_default()
                                            .trim()
                                            .to_string(),
                                        host: driver_name.clone(),
                                        password: supplied_pw.clone(),
                                        max_players: max_players.unwrap_or(8).clamp(2, 8),
                                        time_limit_min: 0,
                                        condition_limit: 0,
                                        team_count: 0,
                                        ai_bots: 0,
                                        ai_difficulty: 1,
                                        potato_timer_sec: 25,
                                        max_value: 0,
                                        max_weight_class: String::new(),
                                        host_flags: Vec::new(),
                                        restrict_flags: merged_flags(&[], self.map_rules.get(&map_filename(&arena)).copied().unwrap_or_default()),
                                        auto_respawn: false,
                                        sync_launch: false,
                                        launched: false,
                                        custom_bots: Vec::new(),
                                        persistent: false,
                                        arena: arena.clone(),
                                        mode: mode.clone(),
                                        host_peer_id: None,
                                        peers: HashMap::new(),
                                        peer_tokens: HashMap::new(),
                                        departed: Vec::new(),
                                        broken_props: HashSet::new(),
                                        hurt_props: HashMap::new(),
                                        fresh_scenery: None,
                                        car_wanted: HashMap::new(),
                                        active_hazards: Vec::new(),
                                        latest_mode_sync: None,
                                        bot_poses: Vec::new(),
                                        mods: HashMap::new(),
                                        mod_total_bytes: 0,
                                        empty_since: Some(now),
                                        tx,
                                    }
                                });

                                if !r.password.is_empty() && r.password != supplied_pw {
                                    Err("You entered the wrong password. Please try again.".to_string())
                                } else if r.launched
                                    && !resume.as_ref().is_some_and(|t| {
                                        r.departed.iter().any(|d| d.0 == *t)
                                    })
                                {
                                    Err("This game has started without you. Please wait for it to end.".to_string())
                                } else if r.peers.len() + usize::from(r.ai_bots) >= r.max_players {
                                    Err(format!(
                                        "This game is full ({}/{}). Please choose a different game to join.",
                                        r.peers.len() + usize::from(r.ai_bots),
                                        r.max_players
                                    ))
                                } else if let Err(reason) =
                                    self.check_car(custom_vdf.as_deref(), r)
                                {
                                    Err(reason)
                                } else {
                                    // M6 + N2: CTT (2 teams) and Team Kill Fest (2-4 teams) assign balanced teams; FFA uses team 0
                                    let tc = effective_team_count(&r.mode, r.team_count);
                                    let returning = resume
                                        .and_then(|t| r.departed.iter().position(|d| d.0 == t))
                                        .map(|i| r.departed.remove(i));
                                    let old_team = returning
                                        .as_ref()
                                        .map(|d| d.2)
                                        .filter(|t| (1..=tc as i32).contains(t));
                                    let team = if let Some(team) = old_team.filter(|_| tc >= 2) {
                                        team
                                    } else if tc >= 2 {
                                        // Retail readme: the team with the fewest players.
                                        (1..=tc as i32)
                                            .min_by_key(|t| {
                                                r.peers.values().filter(|p| p.team == *t).count()
                                            })
                                            .unwrap_or(1)
                                    } else {
                                        0
                                    };
                                    let pose = PeerPose {
                                        peer_id,
                                        name: free_name(driver_name, r),
                                        team,
                                        vehicle: if vehicle.trim().is_empty() {
                                            "litstock.vdf".to_string()
                                        } else {
                                            vehicle.trim().to_ascii_lowercase()
                                        },
                                        custom_vdf: custom_vdf.filter(|v| !v.trim().is_empty()),
                                        paint: paint.filter(|p| !p.trim().is_empty()),
                                        pos: [2048.0, 10.0, 2048.0],
                                        rot: [0.0, 0.0, 0.0, 1.0],
                                        vel: [0.0, 0.0, 0.0],
                                        destroyed: false,
                                        on_foot: false,
                                        ped_pos: [2048.0, 10.0, 2048.0],
                                        ped_yaw: 0.0,
                                        ped_vel: [0.0, 0.0, 0.0],
                                        ped_grounded: true,
                                        ping_ms: 0,
                                        ready: false,
                                        steer: 0.0,
                                        flags: 0,
                                        wheel_blown: 0,
                                        ped_anim: 0,
                                        conn_gen: self
                                            .next_conn_gen
                                            .fetch_add(1, Ordering::Relaxed),
                                        ext: ExtendedPeerState::default(),
                                    };
                                    let existing: Vec<PeerPose> = r.peers.values().cloned().collect();
                                    let broken_props: Vec<u32> = r.broken_props.iter().copied().collect();
                                    let hurt_props: Vec<(u32, f32)> = r.hurt_props.iter().map(|(&id, &hurt)| (id, hurt)).collect();
                                    // N5: prune expired hazards and include live hazards with remaining TTL for late joiners
                                    let now = std::time::Instant::now();
                                    r.active_hazards.retain(|h| h.expires_at > now);
                                    let active_hazards: Vec<ActiveHazardSnap> = r
                                        .active_hazards
                                        .iter()
                                        .map(|h| ActiveHazardSnap {
                                            peer_id: h.peer_id,
                                            kind: h.kind.clone(),
                                            pos: h.pos,
                                            radius: h.radius,
                                            damage: h.damage,
                                            remaining_life_sec: h
                                                .expires_at
                                                .saturating_duration_since(now)
                                                .as_secs_f32(),
                                        })
                                        .collect();
                                    let mods: Vec<RoomModMeta> = r.mods.values().map(|m| m.meta.clone()).collect();
                                    let latest_sync = r.latest_mode_sync.clone();
                                    if r.host_peer_id.is_none() {
                                        r.host_peer_id = Some(peer_id);
                                    }
                                    let host_peer_id = r.host_peer_id.unwrap_or(peer_id);
                                    let mod_token = {
                                        let nanos = std::time::SystemTime::now()
                                            .duration_since(std::time::UNIX_EPOCH)
                                            .map(|d| d.as_nanos())
                                            .unwrap_or(0);
                                        format!("i82m_{peer_id}_{:x}", nanos ^ ((peer_id as u128) << 64))
                                    };
                                    r.peers.insert(peer_id, pose.clone());
                                    r.empty_since = None;
                                    r.peer_tokens.insert(peer_id, mod_token.clone());
                                    if let Ok(j) = serde_json::to_string(&ServerPacket::PeerJoined {
                                        peer: pose,
                                        resumes: returning.map(|d| d.1),
                                    }) {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                    let welcome = ServerPacket::Welcome {
                                        peer_id,
                                        host_peer_id,
                                        room: room_key.clone(),
                                        room_name: r.display_name.clone(),
                                        max_players: r.max_players,
                                        arena: r.arena.clone(),
                                        mode: r.mode.clone(),
                                        team,
                                        team_count: r.team_count,
                                        time_limit_min: r.time_limit_min,
                                        condition_limit: r.condition_limit,
                                        ai_bots: r.ai_bots,
                                        ai_difficulty: r.ai_difficulty,
                                        potato_timer_sec: r.potato_timer_sec,
                                        max_value: r.max_value,
                                        max_weight_class: r.max_weight_class.clone(),
                                        restrict_flags: r.restrict_flags.clone(),
                                        auto_respawn: r.auto_respawn,
                                        sync_launch: r.sync_launch,
                                        launched: r.launched,
                                        host_flags: r.host_flags.clone(),
                                        custom_bots: r.custom_bots.clone(),
                                        peers: existing,
                                        bots: r.bot_poses.clone(),
                                        broken_props,
                                        hurt_props,
                                        active_hazards,
                                        mods,
                                        mod_token,
                                    };
                                    Ok((serde_json::to_string(&welcome).unwrap_or_default(), latest_sync, r.tx.subscribe()))
                                }
                                }
                            };
                            match join_res {
                                Ok((welcome_json, latest_sync, new_rx)) => {
                                    joined_room = Some(room_key);
                                    rx = Some(new_rx);
                                    if socket.send(Message::Text(welcome_json.into())).await.is_err() {
                                        break;
                                    }
                                    if let Some(sync_json) = latest_sync
                                        && socket.send(Message::Text(sync_json.into())).await.is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(err_msg) => {
                                    // A close reason may hold 123 bytes.
                                    let short: String = err_msg.chars().take(40).collect();
                                    let err_json = serde_json::to_string(&ServerPacket::Error {
                                        message: err_msg,
                                        fatal: true,
                                    })
                                    .unwrap_or_default();
                                    let _ = socket.send(Message::Text(err_json.into())).await;
                                    let _ = socket
                                        .send(Message::Close(Some(CloseFrame {
                                            code: REFUSED_CLOSE_CODE,
                                            reason: short.into(),
                                        })))
                                        .await;
                                    break;
                                }
                            }
                        }
                        ClientPacket::State {
                            bots,
                            pos,
                            rot,
                            vel,
                            destroyed,
                            vehicle,
                            custom_vdf,
                            paint,
                            on_foot,
                            ped_pos,
                            ped_yaw,
                            ped_vel,
                            ped_grounded,
                            ping_ms,
                            steer,
                            flags,
                            wheel_blown,
                            ped_anim,
                            ext,
                        } => {
                            if let Some(rk) = &joined_room {
                                let rejection = {
                                    let mut rooms = self.rooms.write().await;
                                    if let Some(r) = rooms.get_mut(rk) {
                                        let explicit_clear_vdf = custom_vdf
                                            .as_deref()
                                            .is_some_and(|v| v.trim().is_empty());
                                        let sanitized_vdf = custom_vdf
                                            .filter(|v| !v.trim().is_empty());
                                        if let Err(reason) =
                                            self.check_car(sanitized_vdf.as_deref(), r)
                                        {
                                            Some(reason)
                                        } else if let Some(peer) = r.peers.get_mut(&peer_id) {
                                            peer.pos = pos;
                                            peer.rot = rot;
                                            peer.vel = vel;
                                            peer.destroyed = destroyed;
                                            peer.on_foot = on_foot;
                                            peer.ped_pos = ped_pos;
                                            peer.ped_yaw = ped_yaw;
                                            peer.ped_vel = ped_vel;
                                            peer.ped_grounded = ped_grounded;
                                            peer.ping_ms = ping_ms;
                                            peer.steer = if steer.is_finite() {
                                                steer.clamp(-1.0, 1.0)
                                            } else {
                                                0.0
                                            };
                                            peer.flags = flags;
                                            peer.wheel_blown = wheel_blown & 0x0F;
                                            peer.ped_anim = ped_anim;
                                            peer.ext = ext;
                                            peer.ext.parked = (peer.ext.parked.take()).filter(|cars| {
                                                r.host_peer_id == Some(peer_id) && valid_parked_cars(cars)
                                            });
                                            let mut switched_to_other_stock = false;
                                            if let Some(v) = vehicle
                                                && !v.trim().is_empty()
                                            {
                                                let norm = v.trim().to_ascii_lowercase();
                                                let synthetic = norm.starts_with("custom_")
                                                    || norm.starts_with("remote_");
                                                if sanitized_vdf.is_none()
                                                    && peer.custom_vdf.is_some()
                                                    && !synthetic
                                                    && !norm.eq_ignore_ascii_case(&peer.vehicle)
                                                {
                                                    switched_to_other_stock = true;
                                                }
                                                peer.vehicle = norm;
                                            }
                                            let cleared_vdf = explicit_clear_vdf
                                                || switched_to_other_stock;
                                            if let Some(ref vdf_txt) = sanitized_vdf {
                                                peer.custom_vdf = Some(vdf_txt.clone());
                                            } else if cleared_vdf {
                                                peer.custom_vdf = None;
                                            }
                                            if let Some(p) = paint {
                                                let trimmed = p.trim();
                                                peer.paint =
                                                    (!trimmed.is_empty()).then(|| trimmed.to_string());
                                            } else if cleared_vdf {
                                                peer.paint = None;
                                            }
                                            // N4: strip unchanged custom_vdf from 20 Hz PeerState broadcasts
                                            // (full VDF stays stored on room.peers for Welcome to late-joiners).
                                            // Wave 86B: broadcast Some("") when a peer clears their custom VDF
                                            // so connected peers drop custom_vdf_peers and swap to the stock VDF.
                                            let mut bcast_peer = peer.clone();
                                            // The host alone supplies poses. Keep bots outside the socket roster,
                                            // ready checks, mod tokens and host election.
                                            let bots = if r.host_peer_id == Some(peer_id)
                                                && bots.len() == usize::from(r.ai_bots)
                                                && bots.iter().enumerate().all(|(slot, bot)| bot.valid_for_slot(slot))
                                            {
                                                // Late joiners need the score rows before the cached ModeSync.
                                                r.bot_poses.clone_from(&bots);
                                                bots
                                            } else {
                                                Vec::new()
                                            };
                                            bcast_peer.custom_vdf = if cleared_vdf {
                                                Some(String::new())
                                            } else {
                                                sanitized_vdf
                                            };
                                            if let Ok(j) = serde_json::to_string(
                                                &ServerPacket::PeerState { peer: bcast_peer, bots },
                                            ) {
                                                let _ = r.tx.send(RoomMessage::to_room(j));
                                            }
                                            None
                                        } else {
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                };
                                if let Some(err_msg) = rejection {
                                    let err_json = serde_json::to_string(&ServerPacket::Error {
                                        message: err_msg,
                                        fatal: false,
                                    })
                                    .unwrap_or_default();
                                    if socket.send(Message::Text(err_json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        ClientPacket::Fire {
                            bot_id,
                            origin,
                            velocity,
                            damage,
                            splash,
                            sound,
                            weapon_class,
                            target_peer_id,
                        } => {
                            if let Some(rk) = &joined_room {
                                let rooms = self.rooms.read().await;
                                if let Some(r) = rooms.get(rk)
                                    && let Some(peer_id) = r.combat_source(peer_id, bot_id)
                                    && r.allows_weapon(weapon_class.as_deref())
                                    && let Ok(j) = serde_json::to_string(&ServerPacket::PeerFired {
                                        peer_id,
                                        origin,
                                        velocity,
                                        damage,
                                        splash,
                                        sound,
                                        weapon_class,
                                        target_peer_id,
                                    })
                                {
                                    let _ = r.tx.send(RoomMessage::to_room(j));
                                }
                            }
                        }
                        ClientPacket::DropHazard { bot_id, kind, pos, radius, damage, life } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk)
                                    && let Some(peer_id) = r.combat_source(peer_id, bot_id)
                                    && !r.restrict_flags.iter().any(|f| f == "no_droppers") {
                                    // N3 & N5: record active hazards with exact retail lifetime for late joiners
                                    let now = std::time::Instant::now();
                                    r.active_hazards.retain(|h| h.expires_at > now);
                                    let is_mine = kind.eq_ignore_ascii_case("mine");
                                    let ttl_secs = life.unwrap_or(if is_mine { 28.0 } else { 15.0 });
                                    if r.active_hazards.len() >= 120 {
                                        r.active_hazards.remove(0);
                                    }
                                    r.active_hazards.push(StoredHazard {
                                        peer_id,
                                        kind: kind.clone(),
                                        pos,
                                        radius,
                                        damage,
                                        expires_at: now + std::time::Duration::from_secs_f32(ttl_secs),
                                    });
                                    if let Ok(j) = serde_json::to_string(&ServerPacket::PeerDroppedHazard {
                                        peer_id,
                                        kind,
                                        pos,
                                        radius,
                                        damage,
                                        life,
                                    }) {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                }
                            }
                        }
                        ClientPacket::Decoy {
                            bot_id,
                            is_flare,
                            pos,
                            velocity,
                        } => {
                            if let Some(rk) = &joined_room {
                                let rooms = self.rooms.read().await;
                                if let Some(r) = rooms.get(rk)
                                    && let Some(peer_id) = r.combat_source(peer_id, bot_id)
                                    && !r.restrict_flags.iter().any(|f| f == "no_specials")
                                    && let Ok(j) = serde_json::to_string(&ServerPacket::PeerDecoy {
                                        peer_id,
                                        is_flare,
                                        pos,
                                        velocity,
                                    })
                                {
                                    let _ = r.tx.send(RoomMessage::to_room(j));
                                }
                            }
                        }
                        ClientPacket::Damage {
                            bot_id,
                            target_peer_id,
                            amount,
                            weapon_class,
                            on_foot,
                            push,
                            wreck_of,
                        } => {
                            if let Some(rk) = &joined_room {
                                let rooms = self.rooms.read().await;
                                if let Some(r) = rooms.get(rk)
                                    && let Some(peer_id) = r.combat_source(peer_id, bot_id)
                                    && r.allows_weapon(weapon_class.as_deref())
                                    && let Ok(j) = serde_json::to_string(&ServerPacket::PeerDamaged {
                                        from_peer_id: peer_id,
                                        target_peer_id,
                                        amount,
                                        weapon_class,
                                        on_foot,
                                        push,
                                        wreck_of,
                                    })
                                {
                                    let _ = r.tx.send(RoomMessage::to_room(j));
                                }
                            }
                        }
                        ClientPacket::Killed { attacker_peer_id } => {
                            if let Some(rk) = &joined_room {
                                let rooms = self.rooms.read().await;
                                if let Some(r) = rooms.get(rk)
                                    && let Ok(j) = serde_json::to_string(&ServerPacket::PeerKilled {
                                        victim_peer_id: peer_id,
                                        attacker_peer_id,
                                    })
                                {
                                    let _ = r.tx.send(RoomMessage::to_room(j));
                                }
                            }
                        }
                        ClientPacket::BreakProp { prop_id, velocity, ram } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk) {
                                    // Only a prop newly added to a set under the cap is relayed: a
                                    // full set takes no more ids and a repeat is not announced twice.
                                    r.hurt_props.remove(&prop_id);
                                    if !r.is_old_news()
                                        && r.broken_props.len() < MAX_BROKEN_PROPS
                                        && r.broken_props.insert(prop_id)
                                        && let Ok(j) = serde_json::to_string(&ServerPacket::PropBroken {
                                            peer_id,
                                            prop_id,
                                            velocity,
                                            ram,
                                        })
                                    {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                }
                            }
                        }
                        ClientPacket::HurtProps { props } => {
                            if let Some(rk) = &joined_room
                                && let Some(r) = self.rooms.write().await.get_mut(rk)
                            {
                                r.hurt(peer_id, props);
                            }
                        }
                        ClientPacket::ClaimSpawn { car_id, marker } => {
                            if let Some(rk) = &joined_room
                                && let Some(r) = self.rooms.read().await.get(rk)
                            {
                                r.claim_spawn(peer_id, car_id, marker);
                            }
                        }
                        ClientPacket::TakeCar {
                            car_id,
                            by,
                            granted,
                            load,
                        } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk) {
                                    r.take_car(peer_id, car_id, by, granted, load);
                                }
                            }
                        }
                        ClientPacket::ModeSync {
                            mode,
                            team_scores,
                            team_count,
                            banner,
                            match_over,
                            match_exit_due,
                            match_exit_remaining_sec,
                            match_time,
                            trouts,
                            potato,
                            result,
                            scores,
                        } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk)
                                    && r.host_peer_id == Some(peer_id)
                                    && let Ok(j) = serde_json::to_string(&ServerPacket::ModeSync {
                                        restrict_flags: r.restrict_flags.clone(),
                                        from_peer_id: peer_id,
                                        mode,
                                        team_scores,
                                        team_count: if team_count >= 2 {
                                            team_count.clamp(2, 4)
                                        } else {
                                            r.team_count
                                        },
                                        banner,
                                        match_over,
                                        match_exit_due,
                                        match_exit_remaining_sec,
                                        match_time,
                                        trouts,
                                        potato,
                                        result,
                                        scores,
                                    })
                                {
                                    if match_over {
                                        r.launched = false;
                                    }
                                    r.latest_mode_sync = Some(j.clone());
                                    let _ = r.tx.send(RoomMessage::to_room(j));
                                }
                            }
                        }
                        ClientPacket::SetMatch {
                            ai_bots,
                            ai_difficulty,
                            arena,
                            mode,
                            team_count,
                            sync_launch,
                            custom_bots,
                            setup,
                        } => {
                            if let Some(rk) = &joined_room {
                                let rejected = {
                                    let mut rooms = self.rooms.write().await;
                                    if let Some(r) = rooms.get_mut(rk) {
                                        if r.host_peer_id != Some(peer_id) {
                                            true
                                        } else {
                                            let prev_tc = effective_team_count(&r.mode, r.team_count);
                                            let next_team_count = match team_count {
                                                Some(tc) if has_team_choice(&mode) && tc >= 2 => {
                                                    tc.clamp(2, 4)
                                                }
                                                Some(_) => 0,
                                                None if has_team_choice(&mode) => {
                                                    r.team_count
                                                }
                                                None => 0,
                                            };
                                            let next_tc = effective_team_count(&mode, next_team_count);
                                            // Without a common start everybody loads the scene now.
                                            let now = !sync_launch.unwrap_or(r.sync_launch);
                                            if now {
                                                r.fresh_scenery = Some(Instant::now() + OLD_NEWS);
                                            }
                                            if now || r.arena != arena {
                                                r.broken_props.clear();
                                                r.hurt_props.clear();
                                                r.active_hazards.clear();
                                                r.car_wanted.clear();
                                                r.bot_poses.clear();
                                            }
                                            r.latest_mode_sync = None;
                                            r.launched = false;
                                            // Ready was said to the old setup.
                                            for peer in r.peers.values_mut() {
                                                peer.ready = false;
                                            }
                                            r.arena = arena.clone();
                                            if let Some(setup) = setup {
                                                r.max_players =
                                                    setup.max_players.clamp(r.peers.len().max(2), 8);
                                                r.time_limit_min = setup.time_limit_min.min(999);
                                                r.condition_limit = setup.condition_limit.min(999);
                                                r.potato_timer_sec =
                                                    setup.potato_timer_sec.clamp(15, 300);
                                                r.max_value = setup.max_value;
                                                r.max_weight_class =
                                                    normalize_weight_class(&setup.max_weight_class);
                                                r.host_flags =
                                                    normalize_restrict_flags(setup.host_flags);
                                                r.auto_respawn = setup.auto_respawn;
                                            }
                                            self.refresh_map_rules(r);
                                            r.mode = mode.clone();
                                            r.auto_respawn |= always_respawns(&mode);
                                            r.team_count = next_team_count;
                                            if let Some(sl) = sync_launch {
                                                r.sync_launch = sl;
                                            }
                                            if let Some(cb) = custom_bots {
                                                let max_b = available_bots(r.max_players, r.peers.len()) as usize;
                                                r.custom_bots = sanitize_custom_bots(cb, max_b);
                                                r.ai_bots = if !r.custom_bots.is_empty() {
                                                    r.custom_bots.len() as u8
                                                } else {
                                                    ai_bots.min(available_bots(r.max_players, r.peers.len()))
                                                };
                                            } else {
                                                r.ai_bots = ai_bots.min(available_bots(r.max_players, r.peers.len()));
                                            }
                                            r.ai_difficulty = ai_difficulty.min(2);
                                            r.bot_poses.truncate(usize::from(r.ai_bots));
                                            // M4 + N2: reassign peer teams when team count changes
                                            if prev_tc != next_tc {
                                                let mut pids: Vec<u32> =
                                                    r.peers.keys().copied().collect();
                                                pids.sort_unstable();
                                                for (idx, pid) in pids.into_iter().enumerate() {
                                                    let new_team = if next_tc >= 2 {
                                                        (idx % next_tc) as i32 + 1
                                                    } else {
                                                        0
                                                    };
                                                    if let Some(p) = r.peers.get_mut(&pid) {
                                                        p.team = new_team;
                                                    }
                                                    if let Ok(tj) = serde_json::to_string(
                                                        &ServerPacket::PeerTeamChanged {
                                                            peer_id: pid,
                                                            team: new_team,
                                                        },
                                                    ) {
                                                        let _ = r.tx.send(RoomMessage::to_room(tj));
                                                    }
                                                }
                                            }
                                            if let Ok(j) = serde_json::to_string(
                                                &ServerPacket::MatchChanged {
                                                    ai_bots: r.ai_bots,
                                                    ai_difficulty: r.ai_difficulty,
                                                    restrict_flags: r.restrict_flags.clone(),
                                                    arena,
                                                    mode,
                                                    team_count: r.team_count,
                                                    sync_launch: r.sync_launch,
                                                    custom_bots: r.custom_bots.clone(),
                                                    setup: Some(MatchSetup {
                                                        max_players: r.max_players,
                                                        time_limit_min: r.time_limit_min,
                                                        condition_limit: r.condition_limit,
                                                        potato_timer_sec: r.potato_timer_sec,
                                                        max_value: r.max_value,
                                                        max_weight_class: r
                                                            .max_weight_class
                                                            .clone(),
                                                        host_flags: r.host_flags.clone(),
                                                        auto_respawn: r.auto_respawn,
                                                    }),
                                                },
                                            ) {
                                                let _ = r.tx.send(RoomMessage::to_room(j));
                                            }
                                            false
                                        }
                                    } else {
                                        false
                                    }
                                };
                                if rejected {
                                    let err_json = serde_json::to_string(&ServerPacket::Error {
                                        message: "Only the room host can change match settings"
                                            .to_string(),
                                        fatal: false,
                                    })
                                    .unwrap_or_default();
                                    if socket.send(Message::Text(err_json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        ClientPacket::Ping { ts_ms } => {
                            if let Ok(pong_json) =
                                serde_json::to_string(&ServerPacket::Pong { ts_ms })
                                && socket.send(Message::Text(pong_json.into())).await.is_err()
                            {
                                break;
                            }
                        }
                        ClientPacket::RestartMatch => {
                            if let Some(rk) = &joined_room {
                                let rejected = {
                                    let mut rooms = self.rooms.write().await;
                                    if let Some(r) = rooms.get_mut(rk) {
                                        if r.host_peer_id != Some(peer_id) {
                                            true
                                        } else {
                                            r.broken_props.clear();
                                            r.hurt_props.clear();
                                            r.fresh_scenery = Some(Instant::now() + OLD_NEWS);
                                            r.active_hazards.clear();
                                            r.car_wanted.clear();
                                            r.bot_poses.clear();
                                            r.latest_mode_sync = None;
                                            r.launched = r.sync_launch;
                                            for peer in r.peers.values_mut() {
                                                peer.destroyed = false;
                                                peer.on_foot = false;
                                                peer.ready = false;
                                            }
                                            if let Ok(j) = serde_json::to_string(
                                                &ServerPacket::MatchRestarted {
                                                    by_peer_id: peer_id,
                                                    arena: r.arena.clone(),
                                                    mode: r.mode.clone(),
                                                    team_count: r.team_count,
                                                },
                                            ) {
                                                let _ = r.tx.send(RoomMessage::to_room(j));
                                            }
                                            false
                                        }
                                    } else {
                                        false
                                    }
                                };
                                if rejected {
                                    let err_json = serde_json::to_string(&ServerPacket::Error {
                                        message: "Only the room host can restart the match"
                                            .to_string(),
                                        fatal: false,
                                    })
                                    .unwrap_or_default();
                                    if socket.send(Message::Text(err_json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        ClientPacket::SetTeam { team } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk)
                                    && let teams = effective_team_count(&r.mode, r.team_count)
                                    && let team = team.clamp(teams.min(1) as i32, teams as i32)
                                    && let Some(peer) = r.peers.get_mut(&peer_id)
                                {
                                    peer.team = team;
                                    if let Ok(j) = serde_json::to_string(
                                        &ServerPacket::PeerTeamChanged { peer_id, team },
                                    ) {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                }
                            }
                        }
                        ClientPacket::SetCar {
                            vehicle,
                            custom_vdf,
                            paint,
                        } => {
                            let given = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
                            let (custom_vdf, paint) = (given(custom_vdf), given(paint));
                            let mut refused = None;
                            if let Some(rk) = &joined_room
                                && let Some(r) = self.rooms.write().await.get_mut(rk)
                            {
                                if let Err(why) = self.check_car(custom_vdf.as_deref(), r) {
                                    refused = Some(why);
                                } else if let Some(peer) = r.peers.get_mut(&peer_id) {
                                    if !vehicle.trim().is_empty() {
                                        peer.vehicle = vehicle.trim().to_ascii_lowercase();
                                    }
                                    peer.custom_vdf = custom_vdf;
                                    peer.paint = paint.map(|p| p.trim().to_string());
                                    let peer = peer.clone();
                                    if let Ok(j) =
                                        serde_json::to_string(&ServerPacket::PeerCarChanged { peer })
                                    {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                }
                            }
                            if let Some(message) = refused {
                                let err_json = serde_json::to_string(&ServerPacket::Error {
                                    message,
                                    fatal: false,
                                })
                                .unwrap_or_default();
                                if socket.send(Message::Text(err_json.into())).await.is_err() {
                                    break;
                                }
                            }
                        }
                        ClientPacket::SetReady { ready } => {
                            if let Some(rk) = &joined_room {
                                let mut rooms = self.rooms.write().await;
                                if let Some(r) = rooms.get_mut(rk)
                                    && let Some(peer) = r.peers.get_mut(&peer_id)
                                {
                                    peer.ready = ready;
                                    if let Ok(j) = serde_json::to_string(
                                        &ServerPacket::PeerReadyChanged { peer_id, ready },
                                    ) {
                                        let _ = r.tx.send(RoomMessage::to_room(j));
                                    }
                                }
                            }
                        }
                        ClientPacket::LaunchMatch => {
                            if let Some(rk) = &joined_room {
                                let reject_msg: Option<String> = {
                                    let mut rooms = self.rooms.write().await;
                                    if let Some(r) = rooms.get_mut(rk) {
                                        // A host who launches is ready.
                                        let waiting: Vec<_> = r
                                            .peers
                                            .iter()
                                            .filter(|&(id, p)| *id != peer_id && !p.ready)
                                            .map(|(_, p)| p.name.as_str())
                                            .collect();
                                        if r.host_peer_id != Some(peer_id) {
                                            Some("Only the room host can launch the match".to_string())
                                        } else if r.sync_launch && !waiting.is_empty()
                                        {
                                            Some(format!("Not ready yet: {}", waiting.join(", ")))
                                        } else {
                                            r.broken_props.clear();
                                            r.hurt_props.clear();
                                            r.fresh_scenery = Some(Instant::now() + OLD_NEWS);
                                            r.active_hazards.clear();
                                            r.car_wanted.clear();
                                            r.bot_poses.clear();
                                            r.latest_mode_sync = None;
                                            r.launched = r.sync_launch;
                                            for peer in r.peers.values_mut() {
                                                peer.destroyed = false;
                                                peer.on_foot = false;
                                                peer.ready = false;
                                            }
                                            if let Ok(j) = serde_json::to_string(
                                                &ServerPacket::MatchLaunched {
                                                    by_peer_id: peer_id,
                                                    arena: r.arena.clone(),
                                                    mode: r.mode.clone(),
                                                    team_count: r.team_count,
                                                },
                                            ) {
                                                let _ = r.tx.send(RoomMessage::to_room(j));
                                            }
                                            None
                                        }
                                    } else {
                                        None
                                    }
                                };
                                if let Some(msg) = reject_msg {
                                    let err_json = serde_json::to_string(&ServerPacket::Error {
                                        message: msg,
                                        fatal: false,
                                    })
                                    .unwrap_or_default();
                                    if socket.send(Message::Text(err_json.into())).await.is_err() {
                                        break;
                                    }
                                }
                            }
                        }
                        ClientPacket::KickPeer { target_peer_id } => {
                            if let Some(rk) = &joined_room
                                && target_peer_id != peer_id
                            {
                                let authorized = {
                                    let rooms = self.rooms.read().await;
                                    rooms.get(rk).is_some_and(|r| {
                                        let authorized = r.host_peer_id == Some(peer_id)
                                            && r.peers.contains_key(&target_peer_id);
                                        if authorized
                                            && let Ok(j) = serde_json::to_string(&ServerPacket::Kicked {
                                                peer_id: target_peer_id,
                                                reason: "The host has kicked you from the game."
                                                    .to_string(),
                                            })
                                        {
                                            let _ = r.tx.send(RoomMessage::to_room(j));
                                        }
                                        authorized
                                    })
                                };
                                if authorized {
                                    // `Kicked` is on the target's queue already: its socket task
                                    // drains that queue and then closes the connection.
                                    if let Some(kick) =
                                        self.kick_signals.lock().await.get(&target_peer_id)
                                    {
                                        kick.send_replace(true);
                                    }
                                    self.remove_peer_from_room(rk, target_peer_id).await;
                                    // Nobody keeps a seat for the kicked.
                                    if let Some(r) = self.rooms.write().await.get_mut(rk) {
                                        r.departed.retain(|d| d.1 != target_peer_id);
                                    }
                                }
                            }
                        }
                        ClientPacket::Chat {
                            text,
                            channel,
                            target_peer_id,
                            target_name,
                        } => {
                            if let Some(rk) = &joined_room {
                                let clean_text: String = text.trim().chars().take(300).collect();
                                if clean_text.is_empty() {
                                    continue;
                                }
                                let is_whisper = channel
                                    .as_deref()
                                    .is_some_and(|c| c.eq_ignore_ascii_case("whisper"));
                                let is_team = !is_whisper
                                    && channel
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case("team"));
                                let rooms = self.rooms.read().await;
                                if let Some(r) = rooms.get(rk)
                                    && let Some(sender) = r.peers.get(&peer_id)
                                {
                                    if is_whisper {
                                        let target = target_peer_id
                                            .and_then(|tid| r.peers.get(&tid).map(|p| (tid, p)))
                                            .or_else(|| {
                                                let needle = target_name
                                                    .as_deref()
                                                    .map(str::trim)
                                                    .filter(|s| !s.is_empty())?;
                                                r.peers
                                                    .iter()
                                                    .find(|(_, p)| {
                                                        p.name.eq_ignore_ascii_case(needle)
                                                    })
                                                    .or_else(|| {
                                                        let low = needle.to_ascii_lowercase();
                                                        r.peers.iter().find(|(_, p)| {
                                                            p.name
                                                                .to_ascii_lowercase()
                                                                .starts_with(&low)
                                                        })
                                                    })
                                                    .map(|(id, p)| (*id, p))
                                            });
                                        if let Some((tid, recipient)) = target {
                                            if let Ok(j) = serde_json::to_string(&ServerPacket::Chat {
                                                from: sender.name.clone(),
                                                text: clean_text,
                                                channel: "whisper".to_string(),
                                                team: sender.team,
                                                to: Some(recipient.name.clone()),
                                            }) {
                                                let mut targets = vec![peer_id];
                                                if tid != peer_id {
                                                    targets.push(tid);
                                                }
                                                let _ = r.tx.send(RoomMessage::to_peers(j, targets));
                                            }
                                        } else if let Ok(err) =
                                            serde_json::to_string(&ServerPacket::Error {
                                                message: "Whisper target not found in room."
                                                    .to_string(),
                                                fatal: false,
                                            })
                                        {
                                            let _ =
                                                r.tx.send(RoomMessage::to_peers(err, vec![peer_id]));
                                        }
                                    } else if let Ok(j) =
                                        serde_json::to_string(&ServerPacket::Chat {
                                            from: sender.name.clone(),
                                            text: clean_text,
                                            channel: if is_team { "team" } else { "all" }
                                                .to_string(),
                                            team: sender.team,
                                            to: None,
                                        })
                                    {
                                        // Team chat is addressed to the sender's team by the room's own
                                        // team records, so no other socket ever gets it on the wire.
                                        let message = if is_team {
                                            let teammates: Vec<u32> = r
                                                .peers
                                                .iter()
                                                .filter(|(_, peer)| peer.team == sender.team)
                                                .map(|(id, _)| *id)
                                                .collect();
                                            RoomMessage::to_peers(j, teammates)
                                        } else {
                                            RoomMessage::to_room(j)
                                        };
                                        let _ = r.tx.send(message);
                                    }
                                }
                            }
                        }
                    }
                }
                bcast = async {
                    match rx.as_mut() {
                        Some(r) => loop {
                            match r.recv().await {
                                Ok(msg) => break Some(msg),
                                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                                    eprintln!(
                                        "[mp] peer {peer_id} broadcast receiver lagged by {skipped} messages"
                                    );
                                }
                                Err(broadcast::error::RecvError::Closed) => break None,
                            }
                        },
                        None => std::future::pending().await,
                    }
                } => {
                    if let Some(msg) = bcast
                        && msg.delivers_to(peer_id)
                        && socket.send(Message::Text(msg.json.into())).await.is_err()
                    {
                        break;
                    }
                }
                _ = kick_rx.changed() => {
                    // `KickPeer` broadcasts `Kicked` on the room channel before raising this
                    // signal, so it is already queued for this socket. Forward what has queued, in
                    // order, then close the connection from this side whatever the client does.
                    if let Some(r) = rx.as_mut() {
                        loop {
                            match r.try_recv() {
                                Ok(msg) => {
                                    let deliver = msg.delivers_to(peer_id);
                                    if deliver
                                        && socket
                                            .send(Message::Text(msg.json.into()))
                                            .await
                                            .is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(broadcast::error::TryRecvError::Lagged(_)) => {}
                                Err(broadcast::error::TryRecvError::Empty) => break,
                                Err(broadcast::error::TryRecvError::Closed) => break,
                            }
                        }
                    }
                    let _ = socket
                        .send(Message::Close(Some(CloseFrame {
                            code: KICKED_CLOSE_CODE,
                            reason: "Kicked by the host".into(),
                        })))
                        .await;
                    break;
                }
            }
        }

        if let Some(rk) = joined_room {
            self.remove_peer_from_room(&rk, peer_id).await;
        }
        self.kick_signals.lock().await.remove(&peer_id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        Router,
        extract::{State, ws::WebSocketUpgrade},
        response::Response,
        routing::get,
    };
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[tokio::test]
    async fn persistent_rooms_stay_open_and_user_created_rooms_close_at_zero_players() {
        let hub = MpHub::new();
        let initial = hub.list_rooms().await;
        assert_eq!(initial.len(), 3, "expected 3 pre-created official lobbies");
        assert!(initial.iter().all(|r| r.persistent && r.players == 0));

        let created = hub
            .create_room(CreateRoomRequest {
                name: "Dave's Desert Chaos".to_string(),
                description: "Custom rules".to_string(),
                password: "82".to_string(),
                arena: "m05".to_string(),
                mode: "killfest".to_string(),
                max_players: 6,
                time_limit_min: 10,
                condition_limit: 0,
                team_count: 0,
                ai_bots: 0,
                ai_difficulty: 1,
                potato_timer_sec: 25,
                max_value: 0,
                max_weight_class: String::new(),
                restrict_flags: Vec::new(),
                auto_respawn: false,
                sync_launch: false,
                custom_bots: Vec::new(),
                host: "Dave".to_string(),
            })
            .await
            .expect("create room");
        assert!(!created.persistent);
        assert!(created.has_password);
        assert_eq!(created.name, "Dave's Desert Chaos");

        let after_create = hub.list_rooms().await;
        assert_eq!(after_create.len(), 4);

        // An official room forgets what its last host changed.
        hub.rooms
            .write()
            .await
            .get_mut("official-circle-trout")
            .expect("official room")
            .arena = "m05".to_string();
        hub.remove_peer_from_room("official-circle-trout", 101)
            .await;
        assert!(
            hub.list_rooms()
                .await
                .iter()
                .any(|r| r.room == "official-circle-trout" && r.arena == "m10")
        );

        hub.remove_peer_from_room(&created.room, 102).await;
        assert!(
            !hub.list_rooms()
                .await
                .iter()
                .any(|r| r.room == created.room),
            "player-created game should auto-close when 0 players remain"
        );
    }

    #[test]
    fn wave7_mp_packets_roundtrip() {
        let fire_no_class: ClientPacket = serde_json::from_str(
            r#"{"type":"fire","origin":[1,2,3],"velocity":[4,5,6],"damage":10,"splash":0,"sound":"wlmgun.wav"}"#,
        )
        .expect("fire without weapon_class should deserialize");
        match fire_no_class {
            ClientPacket::Fire { weapon_class, .. } => assert_eq!(weapon_class, None),
            other => panic!("unexpected packet: {other:?}"),
        }

        let fire_with_class: ClientPacket = serde_json::from_str(
            r#"{"type":"fire","origin":[1,2,3],"velocity":[4,5,6],"damage":10,"splash":4.5,"sound":"wcanfire.wav","weapon_class":"Cannon"}"#,
        )
        .expect("fire with weapon_class should deserialize");
        match fire_with_class {
            ClientPacket::Fire { weapon_class, .. } => {
                assert_eq!(weapon_class.as_deref(), Some("Cannon"));
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let set_team: ClientPacket =
            serde_json::from_str(r#"{"type":"set_team","team":2}"#).expect("set_team");
        assert!(matches!(set_team, ClientPacket::SetTeam { team: 2 }));

        let welcome = ServerPacket::Welcome {
            launched: false,
            host_flags: Vec::new(),
            bots: Vec::new(),
            max_players: 8,
            peer_id: 1,
            host_peer_id: 1,
            room: "r".into(),
            room_name: "R".into(),
            arena: "m10".into(),
            mode: "potato".into(),
            team: 1,
            team_count: 0,
            time_limit_min: 15,
            condition_limit: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 30,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: vec![],
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
            peers: vec![],
            broken_props: vec![],
            hurt_props: vec![],
            active_hazards: vec![],
            mods: vec![],
            mod_token: String::new(),
        };
        let v: serde_json::Value = serde_json::to_value(&welcome).expect("serialize welcome");
        assert_eq!(v["time_limit_min"], 15);
        assert_eq!(v["potato_timer_sec"], 30);

        let team_changed = ServerPacket::PeerTeamChanged {
            peer_id: 7,
            team: 3,
        };
        let tv: serde_json::Value =
            serde_json::to_value(&team_changed).expect("serialize peer_team_changed");
        assert_eq!(tv["type"], "peer_team_changed");
        assert_eq!(tv["peer_id"], 7);
        assert_eq!(tv["team"], 3);
    }

    #[test]
    fn wave11b_restart_match_and_extended_mode_sync_roundtrip() {
        let restart_json =
            serde_json::to_string(&ClientPacket::RestartMatch).expect("serialize restart_match");
        assert_eq!(restart_json, r#"{"type":"restart_match"}"#);
        let restart_de: ClientPacket =
            serde_json::from_str(&restart_json).expect("deserialize restart_match");
        assert!(matches!(restart_de, ClientPacket::RestartMatch));

        let restarted = ServerPacket::MatchRestarted {
            by_peer_id: 100,
            arena: "m10".to_string(),
            mode: "race".to_string(),
            team_count: 0,
        };
        let restarted_json = serde_json::to_string(&restarted).expect("serialize match_restarted");
        let restarted_de: ServerPacket =
            serde_json::from_str(&restarted_json).expect("deserialize match_restarted");
        match restarted_de {
            ServerPacket::MatchRestarted {
                by_peer_id,
                arena,
                mode,
                ..
            } => {
                assert_eq!(by_peer_id, 100);
                assert_eq!(arena, "m10");
                assert_eq!(mode, "race");
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let extended_entry = ModeScoreEntry {
            vid: 101,
            name: "Stubbs".to_string(),
            team: 3,
            score: 4200,
            kills: 5,
            net_kills: Some(-1),
            deaths: 1,
            catches: 2,
            saves: 3,
            net_saves: Some(-2),
            laps: 3,
            next_checkpoint: 4,
            last_lap_secs: 41.25,
            race_secs: Some(130.5),
            lap_start: Some(140.25),
            time_in_game: Some(75.5),
            cash: 18500,
            wins: 2,
            losses: 0,
            carries: 4,
            ping_ms: 0,
            gone: true,
            vehicle: "Lightning".to_string(),
        };
        let mode_sync = ClientPacket::ModeSync {
            mode: "race".to_string(),
            team_scores: [0, 2, 1, 3, 0],
            team_count: 0,
            banner: "MATCH OVER | Stubbs wins!".to_string(),
            match_over: true,
            match_exit_due: Some(false),
            match_exit_remaining_sec: Some(14.5),
            match_time: Some(123.5),
            trouts: serde_json::json!([]),
            potato: serde_json::Value::Null,
            result: serde_json::Value::Null,
            scores: vec![extended_entry.clone()],
        };
        let mode_sync_json =
            serde_json::to_string(&mode_sync).expect("serialize extended mode_sync");
        let mode_sync_de: ClientPacket =
            serde_json::from_str(&mode_sync_json).expect("deserialize extended mode_sync");
        match mode_sync_de {
            ClientPacket::ModeSync {
                mode,
                team_scores,
                banner,
                match_over,
                match_exit_due,
                match_exit_remaining_sec,
                scores,
                ..
            } => {
                assert_eq!(mode, "race");
                assert_eq!(team_scores, [0, 2, 1, 3, 0]);
                assert_eq!(banner, "MATCH OVER | Stubbs wins!");
                assert!(match_over);
                assert_eq!(match_exit_due, Some(false));
                assert_eq!(match_exit_remaining_sec, Some(14.5));
                assert_eq!(scores, vec![extended_entry.clone()]);
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let srv_sync = ServerPacket::ModeSync {
            restrict_flags: Vec::new(),
            from_peer_id: 100,
            mode: "scored".to_string(),
            team_scores: [0, 0, 0, 0, 0],
            team_count: 0,
            banner: "MATCH OVER".to_string(),
            match_over: true,
            match_exit_due: Some(true),
            match_exit_remaining_sec: Some(0.0),
            match_time: Some(240.0),
            trouts: serde_json::Value::Null,
            potato: serde_json::Value::Null,
            result: serde_json::Value::Null,
            scores: vec![extended_entry.clone()],
        };
        let srv_sync_json = serde_json::to_string(&srv_sync).expect("serialize server mode_sync");
        let srv_sync_de: ServerPacket =
            serde_json::from_str(&srv_sync_json).expect("deserialize server mode_sync");
        match srv_sync_de {
            ServerPacket::ModeSync {
                from_peer_id,
                match_over,
                match_exit_due,
                match_exit_remaining_sec,
                scores,
                ..
            } => {
                assert_eq!(from_peer_id, 100);
                assert!(match_over);
                assert_eq!(match_exit_due, Some(true));
                assert_eq!(match_exit_remaining_sec, Some(0.0));
                assert_eq!(scores, vec![extended_entry]);
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        // Backwards compatibility: legacy client packet without match_over or extended score fields
        let legacy_client: ClientPacket = serde_json::from_str(
            r#"{"type":"mode_sync","mode":"ctt","team_scores":[0,3,2,0,0],"banner":"CTT","trouts":[],"potato":null,"scores":[{"vid":7,"score":300,"kills":4,"deaths":2,"catches":1,"saves":2}]}"#,
        )
        .expect("legacy mode_sync should deserialize");
        match legacy_client {
            ClientPacket::ModeSync {
                match_over, scores, ..
            } => {
                assert!(!match_over);
                assert_eq!(scores.len(), 1);
                assert_eq!(scores[0].vid, 7);
                assert_eq!(scores[0].score, 300);
                assert_eq!(scores[0].laps, 0);
                assert_eq!(scores[0].next_checkpoint, 0);
                assert_eq!(scores[0].cash, 0);
                assert_eq!(scores[0].wins, 0);
                assert_eq!(scores[0].losses, 0);
                assert_eq!(scores[0].carries, 0);
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        // Backwards compatibility: null scores field
        let null_scores: ClientPacket = serde_json::from_str(
            r#"{"type":"mode_sync","mode":"killfest","team_scores":[0,0,0,0,0],"banner":"","scores":null}"#,
        )
        .expect("mode_sync with null scores should deserialize");
        match null_scores {
            ClientPacket::ModeSync {
                match_over, scores, ..
            } => {
                assert!(!match_over);
                assert!(scores.is_empty());
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[tokio::test]
    async fn wave13b_room_restrictions_roundtrip() {
        let welcome = ServerPacket::Welcome {
            launched: false,
            host_flags: Vec::new(),
            bots: Vec::new(),
            max_players: 8,
            peer_id: 101,
            host_peer_id: 100,
            room: "desert-cap".to_string(),
            room_name: "Desert Cap".to_string(),
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            team: 1,
            team_count: 0,
            time_limit_min: 10,
            condition_limit: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 25,
            max_value: 10_000,
            max_weight_class: "medium".to_string(),
            restrict_flags: vec![
                "no_missiles".to_string(),
                "no_droppers".to_string(),
                "no_specials".to_string(),
            ],
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
            peers: vec![],
            broken_props: vec![],
            hurt_props: vec![],
            active_hazards: vec![],
            mods: vec![],
            mod_token: String::new(),
        };
        let welcome_json = serde_json::to_string(&welcome).expect("serialize welcome");
        let welcome_de: ServerPacket =
            serde_json::from_str(&welcome_json).expect("deserialize welcome");
        match welcome_de {
            ServerPacket::Welcome {
                max_value,
                max_weight_class,
                restrict_flags,
                ..
            } => {
                assert_eq!(max_value, 10_000);
                assert_eq!(max_weight_class, "medium");
                assert_eq!(
                    restrict_flags,
                    vec!["no_missiles", "no_droppers", "no_specials"]
                );
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let summary = RoomSummary {
            launched: false,
            room: "desert-cap".to_string(),
            name: "Desert Cap".to_string(),
            description: "Compact & mid-size only".to_string(),
            host: "Taurus".to_string(),
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            players: 2,
            max_players: 8,
            time_limit_min: 10,
            condition_limit: 0,
            team_count: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 25,
            max_value: 6_000,
            max_weight_class: "light".to_string(),
            restrict_flags: vec!["no_missiles".to_string(), "no_lasers".to_string()],
            auto_respawn: false,
            sync_launch: false,
            persistent: false,
            has_password: false,
            mods: 0,
        };
        let summary_json = serde_json::to_string(&summary).expect("serialize room summary");
        let summary_de: RoomSummary =
            serde_json::from_str(&summary_json).expect("deserialize room summary");
        assert_eq!(summary_de.max_value, 6_000);
        assert_eq!(summary_de.max_weight_class, "light");
        assert_eq!(summary_de.restrict_flags, vec!["no_missiles", "no_lasers"]);

        // Backwards compatibility: legacy payloads without restriction fields deserialize cleanly
        let legacy_welcome: ServerPacket = serde_json::from_str(
            r#"{"type":"welcome","peer_id":1,"host_peer_id":1,"room":"r","room_name":"R","arena":"m10","mode":"ctt","team":1,"time_limit_min":0,"potato_timer_sec":25,"peers":[],"broken_props":[],"mods":[]}"#,
        )
        .expect("legacy welcome should deserialize");
        match legacy_welcome {
            ServerPacket::Welcome {
                ai_bots: 0,
                ai_difficulty: 1,
                max_value,
                max_weight_class,
                restrict_flags,
                ..
            } => {
                assert_eq!(max_value, 0);
                assert!(max_weight_class.is_empty());
                assert!(restrict_flags.is_empty());
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        let legacy_summary: RoomSummary = serde_json::from_str(
            r#"{"room":"r","name":"R","description":"","host":"H","arena":"m10","mode":"ctt","players":0,"max_players":8,"time_limit_min":0,"potato_timer_sec":25,"persistent":true,"has_password":false,"mods":0}"#,
        )
        .expect("legacy room summary should deserialize");
        assert_eq!(
            (legacy_summary.ai_bots, legacy_summary.ai_difficulty),
            (0, 1)
        );
        assert_eq!(legacy_summary.max_value, 0);
        assert!(legacy_summary.max_weight_class.is_empty());
        assert!(legacy_summary.restrict_flags.is_empty());

        let legacy_create: CreateRoomRequest =
            serde_json::from_str(r#"{"name":"Old Client Room","arena":"m03","mode":"killfest"}"#)
                .expect("legacy create room request should deserialize");
        assert_eq!((legacy_create.ai_bots, legacy_create.ai_difficulty), (0, 1));
        assert_eq!(legacy_create.max_value, 0);
        assert!(legacy_create.max_weight_class.is_empty());
        assert!(legacy_create.restrict_flags.is_empty());

        let hub = MpHub::new();
        let created = hub
            .create_room(CreateRoomRequest {
                name: "Stock Class Shootout".to_string(),
                description: "Light chassis cap".to_string(),
                password: String::new(),
                arena: "m03".to_string(),
                mode: "killfest".to_string(),
                max_players: 8,
                time_limit_min: 15,
                condition_limit: 5,
                team_count: 0,
                ai_bots: 0,
                ai_difficulty: 1,
                potato_timer_sec: 25,
                max_value: 18_000,
                max_weight_class: "Heavy".to_string(),
                restrict_flags: vec![
                    "No_Missiles".to_string(),
                    "no_droppers".to_string(),
                    "no_missiles".to_string(),
                ],
                auto_respawn: true,
                sync_launch: false,
                custom_bots: Vec::new(),
                host: "Skeeter".to_string(),
            })
            .await
            .expect("create restricted room");
        assert!(created.auto_respawn);
        assert_eq!(created.max_value, 18_000);
        assert_eq!(created.max_weight_class, "heavy");
        assert_eq!(created.restrict_flags, vec!["no_missiles", "no_droppers"]);
        let listed = hub
            .list_rooms()
            .await
            .into_iter()
            .find(|r| r.room == created.room)
            .expect("room listed");
        assert_eq!(listed.max_value, 18_000);
        assert_eq!(listed.max_weight_class, "heavy");
        assert_eq!(listed.restrict_flags, vec!["no_missiles", "no_droppers"]);
    }

    #[test]
    fn wave15b_ping_ms_roundtrip_and_room_vdf_validation() {
        // 1. ping_ms round-trip across PeerPose, ClientPacket::State, and ModeScoreEntry
        let state_pkt = ClientPacket::State {
            bots: Vec::new(),
            pos: [1.0, 2.0, 3.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [10.0, 0.0, 0.0],
            destroyed: false,
            vehicle: Some("litstock.vdf".to_string()),
            custom_vdf: None,
            paint: None,
            on_foot: false,
            ped_pos: [0.0; 3],
            ped_yaw: 0.0,
            ped_vel: [0.0; 3],
            ped_grounded: true,
            ping_ms: 42,
            steer: 0.0,
            flags: 0,
            wheel_blown: 0,
            ped_anim: 0,
            ext: ExtendedPeerState::default(),
        };
        let state_json = serde_json::to_string(&state_pkt).expect("serialize state");
        let state_de: ClientPacket = serde_json::from_str(&state_json).expect("deserialize state");
        match state_de {
            ClientPacket::State { ping_ms, .. } => assert_eq!(ping_ms, 42),
            other => panic!("unexpected packet: {other:?}"),
        }

        let legacy_state: ClientPacket = serde_json::from_str(
            r#"{"type":"state","pos":[0,0,0],"rot":[0,0,0,1],"vel":[0,0,0],"destroyed":false}"#,
        )
        .expect("legacy state without ping_ms should deserialize");
        match legacy_state {
            ClientPacket::State { ping_ms, .. } => assert_eq!(ping_ms, 0),
            other => panic!("unexpected packet: {other:?}"),
        }

        let pose = PeerPose {
            peer_id: 101,
            name: "Taurus".to_string(),
            team: 1,
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: None,
            paint: None,
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [0.0; 3],
            destroyed: false,
            on_foot: false,
            ped_pos: [0.0; 3],
            ped_yaw: 0.0,
            ped_vel: [0.0; 3],
            ped_grounded: true,
            ping_ms: 37,
            ready: false,
            steer: 0.0,
            flags: 0,
            wheel_blown: 0,
            ped_anim: 0,
            conn_gen: 1,
            ext: ExtendedPeerState::default(),
        };
        let pose_de: PeerPose =
            serde_json::from_str(&serde_json::to_string(&pose).expect("serialize pose"))
                .expect("deserialize pose");
        assert_eq!(pose_de.ping_ms, 37);

        let score = ModeScoreEntry {
            vid: 101,
            name: "Taurus".to_string(),
            ping_ms: 55,
            ..Default::default()
        };
        let score_de: ModeScoreEntry =
            serde_json::from_str(&serde_json::to_string(&score).expect("serialize score"))
                .expect("deserialize score");
        assert_eq!(score_de.ping_ms, 55);

        // 2. Server-side custom VDF restriction validation
        let (tx, _) = broadcast::channel(8);
        let room = RoomState {
            display_name: "Restricted Arena".to_string(),
            description: String::new(),
            host: "Host".to_string(),
            password: String::new(),
            max_players: 8,
            time_limit_min: 10,
            condition_limit: 0,
            team_count: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 25,
            max_value: 10_000,
            max_weight_class: String::new(),
            host_flags: Vec::new(),
            restrict_flags: vec![
                "no_missiles".to_string(),
                "no_droppers".to_string(),
                "no_specials".to_string(),
                "no_lasers".to_string(),
            ],
            auto_respawn: false,
            sync_launch: false,
            launched: false,
            custom_bots: Vec::new(),
            persistent: false,
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            host_peer_id: None,
            peers: HashMap::new(),
            peer_tokens: HashMap::new(),
            departed: Vec::new(),
            broken_props: HashSet::new(),
            hurt_props: HashMap::new(),
            fresh_scenery: None,
            car_wanted: HashMap::new(),
            active_hazards: Vec::new(),
            latest_mode_sync: None,
            bot_poses: Vec::new(),
            mods: HashMap::new(),
            mod_total_bytes: 0,
            empty_since: None,
            tx,
        };

        let legal_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = StreetLegal
    Cost = 8500.00
    Chassis = colightn.cdf
    Weapons {
        Hood {
            Name = 50_Cal_MG
            X = 0
            Y = 0
        }
    }
    Specials {
    }
    Shields {
    }
}";
        assert!(
            validate_custom_vdf_for_room(Some(legal_vdf), &room).is_ok(),
            "legal vehicle under max_value and without banned parts should pass"
        );
        let gun =
            "Hood {\n            Name = 50_Cal_MG\n            X = 0\n            Y = 0\n        }";
        let stacked = legal_vdf.replace(gun, &format!("{gun}\n        {gun}"));
        assert_ne!(stacked, legal_vdf);
        let err = validate_custom_vdf_for_room(Some(&stacked), &room).unwrap_err();
        assert!(err.contains("shares a square"), "{err}");
        assert!(validate_custom_vdf_for_room(None, &room).is_ok());

        let missile_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = MissileBoat
    Cost = 8500.00
    Chassis = colightn.cdf
    Weapons {
        Top {
            Name = IR_Missile_Launcher
            X = 0
            Y = 0
        }
    }
    Specials {
    }
}";
        let err = validate_custom_vdf_for_room(Some(missile_vdf), &room)
            .expect_err("no_missiles should reject IR_Missile_Launcher");
        assert!(err.contains("no_missiles"), "unexpected error: {err}");

        let dropper_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = OilSlicker
    Cost = 8500.00
    Chassis = colightn.cdf
    Weapons {
        Dropper1 {
            Name = Oil_Dropper
            X = 0
            Y = 0
        }
    }
}";
        let err = validate_custom_vdf_for_room(Some(dropper_vdf), &room)
            .expect_err("no_droppers should reject Oil_Dropper");
        assert!(err.contains("no_droppers"), "unexpected error: {err}");

        let special_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = NitroCar
    Cost = 8500.00
    Chassis = colightn.cdf
    Specials {
        Special1 {
            Name = NO2
            X = 0
            Y = 0
        }
    }
}";
        let err = validate_custom_vdf_for_room(Some(special_vdf), &room)
            .expect_err("no_specials should reject NO2");
        assert!(err.contains("no_specials"), "unexpected error: {err}");

        let laser_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = LaserRig
    Cost = 8500.00
    Chassis = colightn.cdf
    Weapons {
        Top {
            Name = Cutting_Laser
            X = 0
            Y = 0
        }
    }
}";
        let err = validate_custom_vdf_for_room(Some(laser_vdf), &room)
            .expect_err("no_lasers should reject Cutting_Laser");
        assert!(err.contains("no_lasers"), "unexpected error: {err}");

        let pricey_vdf = "\
Vehicle_Object
Vehicle_Data {
    Variant_Name = LuxuryRig
    Cost = 14500.00
    Chassis = colightn.cdf
    Weapons {
    }
}";
        let err = validate_custom_vdf_for_room(Some(pricey_vdf), &room)
            .expect_err("max_value should reject Cost > 10000");
        assert!(
            err.contains("exceeds room limit"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn wave18a_ready_and_launch_match_roundtrip() {
        // 1. ClientPacket::SetReady round-trip
        let set_ready_json = serde_json::to_string(&ClientPacket::SetReady { ready: true })
            .expect("serialize set_ready");
        assert_eq!(set_ready_json, r#"{"type":"set_ready","ready":true}"#);
        let set_ready_de: ClientPacket =
            serde_json::from_str(&set_ready_json).expect("deserialize set_ready");
        assert!(matches!(
            set_ready_de,
            ClientPacket::SetReady { ready: true }
        ));

        let set_unready_de: ClientPacket =
            serde_json::from_str(r#"{"type":"set_ready","ready":false}"#)
                .expect("deserialize set_ready false");
        assert!(matches!(
            set_unready_de,
            ClientPacket::SetReady { ready: false }
        ));

        // 2. ServerPacket::PeerReadyChanged round-trip
        let ready_changed = ServerPacket::PeerReadyChanged {
            peer_id: 105,
            ready: true,
        };
        let ready_changed_json =
            serde_json::to_string(&ready_changed).expect("serialize peer_ready_changed");
        let ready_changed_val: serde_json::Value =
            serde_json::from_str(&ready_changed_json).expect("parse peer_ready_changed");
        assert_eq!(ready_changed_val["type"], "peer_ready_changed");
        assert_eq!(ready_changed_val["peer_id"], 105);
        assert_eq!(ready_changed_val["ready"], true);
        let ready_changed_de: ServerPacket =
            serde_json::from_str(&ready_changed_json).expect("deserialize peer_ready_changed");
        assert!(matches!(
            ready_changed_de,
            ServerPacket::PeerReadyChanged {
                peer_id: 105,
                ready: true
            }
        ));

        // 3. ClientPacket::LaunchMatch round-trip
        let launch_json =
            serde_json::to_string(&ClientPacket::LaunchMatch).expect("serialize launch_match");
        assert_eq!(launch_json, r#"{"type":"launch_match"}"#);
        let launch_de: ClientPacket =
            serde_json::from_str(&launch_json).expect("deserialize launch_match");
        assert!(matches!(launch_de, ClientPacket::LaunchMatch));

        // 4. ServerPacket::MatchLaunched round-trip
        let launched = ServerPacket::MatchLaunched {
            by_peer_id: 100,
            arena: "m10".to_string(),
            mode: "ctt".to_string(),
            team_count: 0,
        };
        let launched_json = serde_json::to_string(&launched).expect("serialize match_launched");
        let launched_val: serde_json::Value =
            serde_json::from_str(&launched_json).expect("parse match_launched");
        assert_eq!(launched_val["type"], "match_launched");
        assert_eq!(launched_val["by_peer_id"], 100);
        assert_eq!(launched_val["arena"], "m10");
        assert_eq!(launched_val["mode"], "ctt");
        let launched_de: ServerPacket =
            serde_json::from_str(&launched_json).expect("deserialize match_launched");
        match launched_de {
            ServerPacket::MatchLaunched {
                by_peer_id,
                arena,
                mode,
                ..
            } => {
                assert_eq!(by_peer_id, 100);
                assert_eq!(arena, "m10");
                assert_eq!(mode, "ctt");
            }
            other => panic!("unexpected packet: {other:?}"),
        }

        // 5. PeerPose with ready: true round-trip
        let pose = PeerPose {
            peer_id: 108,
            name: "Skeeter".to_string(),
            team: 2,
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: None,
            paint: None,
            pos: [10.0, 2.0, 30.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [0.0, 0.0, 0.0],
            destroyed: false,
            on_foot: false,
            ped_pos: [0.0; 3],
            ped_yaw: 0.0,
            ped_vel: [0.0; 3],
            ped_grounded: true,
            ping_ms: 24,
            ready: true,
            steer: -0.35,
            flags: 5,
            wheel_blown: 0b0101,
            ped_anim: 1,
            conn_gen: 2,
            ext: ExtendedPeerState::default(),
        };
        let pose_json = serde_json::to_string(&pose).expect("serialize peer pose");
        let pose_de: PeerPose = serde_json::from_str(&pose_json).expect("deserialize peer pose");
        assert!(pose_de.ready);
        assert_eq!(pose_de.peer_id, 108);
        assert!((pose_de.steer - (-0.35)).abs() < 1e-5);
        assert_eq!(pose_de.flags, 5);
        assert_eq!(pose_de.wheel_blown, 0b0101);
        assert_eq!(pose_de.ped_anim, 1);

        // 6. Backwards compatibility: legacy PeerPose & State JSON without new visual fields
        let legacy_pose: PeerPose = serde_json::from_str(
            r#"{"peer_id":77,"name":"Taurus","team":1,"vehicle":"litstock.vdf","pos":[1,2,3],"rot":[0,0,0,1],"vel":[0,0,0],"destroyed":false}"#,
        )
        .expect("legacy PeerPose without ready should deserialize");
        assert!(!legacy_pose.ready);
        assert_eq!(legacy_pose.peer_id, 77);
        assert_eq!(legacy_pose.name, "Taurus");
        assert_eq!(legacy_pose.steer, 0.0);
        assert_eq!(legacy_pose.flags, 0);
        assert_eq!(legacy_pose.wheel_blown, 0);
        assert_eq!(legacy_pose.ped_anim, 0);

        let legacy_state: ClientPacket = serde_json::from_str(
            r#"{"type":"state","pos":[1,2,3],"rot":[0,0,0,1],"vel":[0,0,0],"destroyed":false}"#,
        )
        .expect("legacy ClientPacket::State should deserialize");
        match legacy_state {
            ClientPacket::State {
                steer,
                flags,
                wheel_blown,
                ped_anim,
                ..
            } => {
                assert_eq!(steer, 0.0);
                assert_eq!(flags, 0);
                assert_eq!(wheel_blown, 0);
                assert_eq!(ped_anim, 0);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn wave21_all_retail_editgame_room_restrictions_enforced() {
        let make_room = |flags: Vec<&str>| RoomState {
            display_name: "Test".to_string(),
            description: String::new(),
            host: "Host".to_string(),
            password: String::new(),
            max_players: 8,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 25,
            max_value: 0,
            max_weight_class: String::new(),
            host_flags: Vec::new(),
            restrict_flags: flags.into_iter().map(str::to_string).collect(),
            auto_respawn: false,
            sync_launch: false,
            launched: false,
            custom_bots: Vec::new(),
            persistent: false,
            arena: "m10".to_string(),
            mode: "ctt".to_string(),
            host_peer_id: Some(100),
            peers: HashMap::new(),
            peer_tokens: HashMap::new(),
            departed: Vec::new(),
            broken_props: HashSet::new(),
            hurt_props: HashMap::new(),
            fresh_scenery: None,
            car_wanted: HashMap::new(),
            active_hazards: Vec::new(),
            latest_mode_sync: None,
            bot_poses: Vec::new(),
            mods: HashMap::new(),
            mod_total_bytes: 0,
            empty_since: None,
            tx: broadcast::channel(8).0,
        };
        let lmg_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Weapons {\n  Top {\n   Name = Light_Machine_Gun\n   X = 0\n   Y = 0\n  }\n }\n}";
        assert!(validate_custom_vdf_for_room(Some(lmg_vdf), &make_room(vec!["no_slug"])).is_err());
        assert!(
            validate_custom_vdf_for_room(Some(lmg_vdf), &make_room(vec!["no_weapons"])).is_err()
        );
        for name in ["Fire-Rite_Rocket", "Mortar"] {
            let vdf = lmg_vdf.replace("Light_Machine_Gun", name);
            assert!(
                validate_custom_vdf_for_room(Some(&vdf), &make_room(vec!["no_missiles"])).is_err(),
                "{name}"
            );
        }
        let bumper_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Weapons {\n  FrontBumper {\n   Name = Structo_Bumper\n   X = 0\n   Y = 0\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room(Some(bumper_vdf), &make_room(vec!["no_bumpers"])).is_err()
        );
        let shield_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Weapons {\n  Shield {\n   Name = Fire_Shield\n   X = 0\n   Y = 0\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room(Some(shield_vdf), &make_room(vec!["no_shields"])).is_err()
        );
        let flame_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Weapons {\n  Front {\n   Name = Fire-Fry_Flamethrower\n   X = 0\n   Y = 0\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room(Some(flame_vdf), &make_room(vec!["no_flame_mortar"]))
                .is_err()
        );
        // M9: retail cap of 1 shield (armor excluded) and 2 specials
        let two_shields_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Weapons {\n  S1 {\n   Name = Fire_Shield\n   X = 0\n   Y = 0\n  }\n  S2 {\n   Name = Heat_Shield\n   X = 1\n   Y = 0\n  }\n }\n}";
        assert!(validate_custom_vdf_for_room(Some(two_shields_vdf), &make_room(vec![])).is_err());
        let three_specials_vdf = "Vehicle_Object\nVehicle_Data {\n Variant_Name = T\n Chassis = colightn.cdf\n Specials {\n  A {\n   Name = NO2\n  }\n  B {\n   Name = SuCCLeR\n  }\n  C {\n   Name = Flare\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room(Some(three_specials_vdf), &make_room(vec![])).is_err()
        );
    }

    #[tokio::test]
    async fn wave31_mod_token_auth_kick_and_team_chat_roundtrip() {
        let hub = MpHub::new();
        assert!(
            !hub.verify_mod_token("official-circle-trout", "").await,
            "empty mod token must be rejected"
        );
        assert!(
            !hub.verify_mod_token("official-circle-trout", "bogus_tok")
                .await,
            "unknown mod token must be rejected"
        );
        {
            let mut rooms = hub.rooms.write().await;
            rooms
                .get_mut("official-circle-trout")
                .unwrap()
                .peer_tokens
                .insert(101, "valid_tok_101".to_string());
        }
        assert!(
            hub.verify_mod_token("official-circle-trout", "valid_tok_101")
                .await
        );
        hub.remove_peer_from_room("official-circle-trout", 101)
            .await;
        assert!(
            !hub.verify_mod_token("official-circle-trout", "valid_tok_101")
                .await,
            "mod token must be revoked when peer leaves"
        );

        let kick: ClientPacket =
            serde_json::from_str(r#"{"type":"kick_peer","target_peer_id":102}"#).expect("kick");
        assert!(matches!(
            kick,
            ClientPacket::KickPeer {
                target_peer_id: 102
            }
        ));
        let team_chat: ClientPacket =
            serde_json::from_str(r#"{"type":"chat","text":"cover me","channel":"team"}"#)
                .expect("team chat");
        assert!(matches!(
            team_chat,
            ClientPacket::Chat {
                channel: Some(ref c),
                ..
            } if c == "team"
        ));
    }

    #[tokio::test]
    async fn wave36_team_killfest_room_and_late_join_hazards() {
        let hub = MpHub::new();
        let created = hub
            .create_room(CreateRoomRequest {
                name: "4-Team Kill Fest".to_string(),
                description: "Team slaughter".to_string(),
                password: String::new(),
                arena: "m03".to_string(),
                mode: "killfest".to_string(),
                max_players: 8,
                time_limit_min: 10,
                condition_limit: 20,
                team_count: 4,
                ai_bots: 0,
                ai_difficulty: 1,
                potato_timer_sec: 60,
                max_value: 0,
                max_weight_class: String::new(),
                restrict_flags: Vec::new(),
                auto_respawn: false,
                sync_launch: false,
                custom_bots: Vec::new(),
                host: "Taurus".to_string(),
            })
            .await
            .expect("create team killfest room");
        assert_eq!(created.team_count, 4);
        assert_eq!(effective_team_count("killfest", 4), 4);
        assert_eq!(effective_team_count("killfest", 0), 0);
        assert_eq!(effective_team_count("ctt", 0), 2);

        let snap = ActiveHazardSnap {
            peer_id: 101,
            kind: "mine".to_string(),
            pos: [100.0, 2.0, 200.0],
            radius: 3.6,
            damage: 7500.0,
            remaining_life_sec: 19.5,
        };
        let welcome = ServerPacket::Welcome {
            launched: false,
            host_flags: Vec::new(),
            bots: Vec::new(),
            max_players: 8,
            peer_id: 102,
            host_peer_id: 101,
            room: created.room.clone(),
            room_name: created.name.clone(),
            arena: "m03".to_string(),
            mode: "killfest".to_string(),
            team: 2,
            team_count: 4,
            time_limit_min: 10,
            condition_limit: 20,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 60,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: vec![],
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
            peers: vec![],
            broken_props: vec![],
            hurt_props: vec![],
            active_hazards: vec![snap.clone()],
            mods: vec![],
            mod_token: String::new(),
        };
        let j = serde_json::to_string(&welcome).unwrap();
        let de: ServerPacket = serde_json::from_str(&j).unwrap();
        match de {
            ServerPacket::Welcome {
                team_count,
                active_hazards,
                ..
            } => {
                assert_eq!(team_count, 4);
                assert_eq!(active_hazards, vec![snap]);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn wave39_vdf_shields_block_weight_class_malformed_and_armor_specials() {
        let make_room = |max_weight_class: &str, flags: Vec<&str>| RoomState {
            display_name: "Wave39".to_string(),
            description: String::new(),
            host: "Host".to_string(),
            password: String::new(),
            max_players: 8,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            ai_bots: 0,
            ai_difficulty: 1,
            potato_timer_sec: 25,
            max_value: 0,
            max_weight_class: max_weight_class.to_string(),
            host_flags: Vec::new(),
            restrict_flags: flags.into_iter().map(str::to_string).collect(),
            auto_respawn: false,
            sync_launch: false,
            launched: false,
            custom_bots: Vec::new(),
            persistent: false,
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            host_peer_id: Some(100),
            peers: HashMap::new(),
            peer_tokens: HashMap::new(),
            departed: Vec::new(),
            broken_props: HashSet::new(),
            hurt_props: HashMap::new(),
            fresh_scenery: None,
            car_wanted: HashMap::new(),
            active_hazards: Vec::new(),
            latest_mode_sync: None,
            bot_poses: Vec::new(),
            mods: HashMap::new(),
            mod_total_bytes: 0,
            empty_since: None,
            tx: broadcast::channel(8).0,
        };
        let mut classes = HashMap::new();
        classes.insert("colightn.cdf".to_string(), "Large".to_string());
        classes.insert("ccgolf.cdf".to_string(), "Small".to_string());
        classes.insert("cbus.cdf".to_string(), "Other".to_string());

        // G1: two shields inside Shields {} must be rejected
        let two_shields = "Vehicle_Object\nVehicle_Data {\n Variant_Name = S2\n Chassis = colightn.cdf\n Shields {\n  IntSpace3 {\n   Name = Heat_Shielding\n  }\n  Back2 {\n   Name = Radar_Shielding\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(two_shields),
                &make_room("", vec![]),
                Some(&classes)
            )
            .is_err(),
            "G1: 2 shields in Shields {{}} must fail retail 1-shield cap"
        );

        // G1: no_shields catches Shields {}
        let one_shield = "Vehicle_Object\nVehicle_Data {\n Variant_Name = S1\n Chassis = colightn.cdf\n Shields {\n  IntSpace3 {\n   Name = Heat_Shielding\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(one_shield),
                &make_room("", vec!["no_shields"]),
                Some(&classes)
            )
            .is_err(),
            "G1: no_shields must reject Heat_Shielding in Shields {{}}"
        );

        // G1: no_armor catches Armor in Shields {} and Specials {}
        let armor_in_shields = "Vehicle_Object\nVehicle_Data {\n Variant_Name = A1\n Chassis = colightn.cdf\n Shields {\n  Top {\n   Name = Armor\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(armor_in_shields),
                &make_room("", vec!["no_armor"]),
                Some(&classes)
            )
            .is_err(),
            "G1: no_armor must reject Armor in Shields {{}}"
        );
        // Armor alone in Shields {} is NOT a shield (retail 1-shield cap allows Armor + 1 real shield)
        let armor_plus_shield = "Vehicle_Object\nVehicle_Data {\n Variant_Name = AS\n Chassis = colightn.cdf\n Shields {\n  Top {\n   Name = Armor\n  }\n  IntSpace3 {\n   Name = Heat_Shielding\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(armor_plus_shield),
                &make_room("", vec![]),
                Some(&classes)
            )
            .is_ok(),
            "G1: Armor + 1 real shield in Shields {{}} must be allowed"
        );

        // G2: max_weight_class enforced server-side
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(one_shield),
                &make_room("light", vec![]),
                Some(&classes)
            )
            .is_err(),
            "G2: Large chassis must be rejected in light-only room"
        );
        let golf_vdf =
            "Vehicle_Object\nVehicle_Data {\n Variant_Name = G\n Chassis = ccgolf.cdf\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(golf_vdf),
                &make_room("light", vec![]),
                Some(&classes)
            )
            .is_ok(),
            "G2: Small chassis must pass light-only room"
        );

        // G3: malformed VDF fails loudly
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some("not a valid vdf {{{{ broken"),
                &make_room("", vec![]),
                Some(&classes)
            )
            .is_err(),
            "G3: malformed VDF must return Err"
        );

        // G5: retail-shaped VDF with 2 specials + Armor under Specials {} must pass
        let retail_armor_specials = "Vehicle_Object\nVehicle_Data {\n Variant_Name = R\n Chassis = colightn.cdf\n Specials {\n  Top {\n   Name = Armor\n  }\n  Back1 {\n   Name = NO2_Special_1\n  }\n  Top {\n   Name = SuCCLeR_Special_2\n   X = 2\n  }\n }\n}";
        assert!(
            validate_custom_vdf_for_room_with_classes(
                Some(retail_armor_specials),
                &make_room("", vec![]),
                Some(&classes)
            )
            .is_ok(),
            "G5: Armor under Specials {{}} must not count toward 2-special cap"
        );
    }

    #[tokio::test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    async fn wave260_part_rules_take_every_shipped_car_and_no_stacked_guns() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(dir).expect("the game files");
        let vehicles = i82_sim::catalog::scan_vehicles(&vfs, Some(dir.as_ref()));
        let hub = MpHub::with_vfs(HashMap::new(), &vfs, &vehicles);
        let mut rooms = hub.rooms.write().await;
        let room = rooms.get_mut("official-circle-trout").unwrap();
        let mut shipped: Vec<_> = vehicles
            .iter()
            .flat_map(|v| {
                v.variants
                    .iter()
                    .map(|x| x.vdf.clone())
                    .chain([v.vdf.clone()])
            })
            .collect();
        shipped.sort();
        shipped.dedup();
        assert!(shipped.len() > 60, "{}", shipped.len());
        let mut refused = Vec::new();
        for file in &shipped {
            let text = decode_i82_text(&vfs.read_bytes(file).unwrap()).to_string();
            if let Err(e) = hub.part_rules.check(Some(&text), room) {
                refused.push(format!("{file}: {e}"));
            }
        }
        assert!(refused.is_empty(), "{refused:#?}");

        let car = |x: u32| {
            format!(
                "Vehicle_Object\nVehicle_Data {{\n Cost = 1.00\n Chassis = colightn.cdf\n Weapons {{\n  \
                 Top {{\n   Name = Rocket_Launcher\n   X = 0\n   Y = 0\n  }}\n  \
                 Top {{\n   Name = Rocket_Launcher\n   X = {x}\n   Y = 0\n  }}\n }}\n}}"
            )
        };
        let stacked = hub.part_rules.check(Some(&car(1)), room).unwrap_err();
        assert!(stacked.contains("lies over"), "{stacked}");
        assert_eq!(hub.part_rules.check(Some(&car(8)), room), Ok(()));
        room.max_value = 15_000;
        let pricey = hub.part_rules.check(Some(&car(8)), room).unwrap_err();
        assert!(pricey.contains("exceeds room limit"), "{pricey}");
    }

    #[tokio::test]
    async fn wave53_retail_map_rules_and_custom_vdf_classes() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        vfs.insert("M10.MSA", b"World_Data {\nNo_Armor\nNo_Shields\nNo_Specials\nNo_Droppers\nNo_Mortars\nNo_Bumpers\nNo_Energy_Weapons\nNo_Liquid_Throwers: 1\n}".to_vec());
        let hub = MpHub::with_vfs(HashMap::new(), &vfs, &[]);
        let rooms = hub.rooms.read().await;
        let room = &rooms["official-circle-trout"];
        assert_eq!(room.restrict_flags.len(), 8);
        for (flag, section, name) in [
            ("no_armor", "Shields", "Armor"),
            ("no_shields", "Shields", "Heat_Shielding"),
            ("no_specials", "Specials", "NO2"),
            ("no_specials", "Weapons", "Chaff"),
            ("no_droppers", "Weapons", "Oil_Dropper"),
            ("no_mortars", "Weapons", "Mortar"),
            ("no_bumpers", "Weapons", "Structo_Bumper"),
            ("no_energy_weapons", "Weapons", "Cutting_Laser"),
            ("no_energy_weapons", "Weapons", "Karpoon_HaVIK"),
            ("no_liquid_throwers", "Weapons", "Fire-Fry_Flamethrower"),
            ("no_liquid_throwers", "Weapons", "Karpoon_CHIP"),
        ] {
            let build = format!(
                "Vehicle_Data {{\n Chassis = colightn.cdf\n {section} {{\n  Top {{\n   Name = {name}\n  }}\n }}\n}}"
            );
            let error = validate_custom_vdf_for_room(Some(&build), room).unwrap_err();
            assert!(error.contains(flag), "{name}: {error}");
        }
        assert!(!room.allows_weapon(Some("mortar")));
        assert!(room.allows_weapon(Some("cannon")));
    }

    #[tokio::test]
    async fn wave53_map_overlays_set_match_and_late_join_rules() {
        let vfs = i82_vfs::MemoryOverlayProvider::new();
        vfs.insert(
            "m10.msa",
            b"World_Data {\nNo_Mortars\nNo_Shields\n}".to_vec(),
        );
        let hub = MpHub::with_vfs(HashMap::new(), &vfs, &[]);
        let req = serde_json::from_str(r#"{"name":"wave53","arena":"M10.msa","mode":"killfest","restrict_flags":["NO_SHIELDS","no_slug"]}"#).unwrap();
        let created = hub.create_room(req).await.unwrap();
        assert_eq!(
            created.restrict_flags,
            ["no_shields", "no_slug", "no_mortars"]
        );
        let (addr, server) = serve(hub.clone()).await;
        let mut host = Client::connect(addr).await;
        join(&mut host, &created.room, "killfest", "Host").await;
        hub.store_room_mod(
            &created.room,
            "Custom.MSA",
            String::new(),
            b"World_Data {\nNo_Energy_Weapons\n}".to_vec(),
        )
        .await
        .unwrap();
        host.send(&ClientPacket::SetMatch {
            ai_bots: 0,
            ai_difficulty: 1,
            arena: "CUSTOM".into(),
            mode: "killfest".into(),
            team_count: None,
            sync_launch: None,
            custom_bots: None,
            setup: None,
        })
        .await;
        host.expect("map switch", |p| matches!(p, ServerPacket::MatchChanged { restrict_flags, .. } if restrict_flags == &["no_shields", "no_slug", "no_energy_weapons"])).await;
        hub.store_room_mod(
            &created.room,
            "custom.msa",
            String::new(),
            b"World_Data {\nNo_Liquid_Throwers\nNo_Energy_Weapons: 0\n}".to_vec(),
        )
        .await
        .unwrap();
        let expected = ["no_shields", "no_slug", "no_liquid_throwers"];
        host.send(&mode_sync("killfest")).await;
        host.expect("updated host sync", |p| matches!(p, ServerPacket::ModeSync { restrict_flags, .. } if restrict_flags == &expected)).await;
        let mut guest = Client::connect(addr).await;
        guest
            .send(&join_packet(&created.room, "killfest", "Guest"))
            .await;
        guest.expect("late welcome", |p| matches!(p, ServerPacket::Welcome { restrict_flags, .. } if restrict_flags == &expected)).await;
        guest.expect("cached sync", |p| matches!(p, ServerPacket::ModeSync { restrict_flags, .. } if restrict_flags == &expected)).await;
        let mut implicit = Client::connect(addr).await;
        implicit
            .send(&join_packet("implicit", "ctt", "Other"))
            .await;
        implicit.expect("implicit welcome", |p| matches!(p, ServerPacket::Welcome { restrict_flags, .. } if restrict_flags == &["no_shields", "no_mortars"])).await;
        server.abort();
    }

    #[tokio::test]
    async fn wave54_host_bot_slots_late_join_and_handoff() {
        let hub = MpHub::new();
        // Allocate across the bot ID range, even on a busy long-lived server.
        hub.next_peer_id.store(FIRST_BOT_ID - 1, Ordering::Relaxed);
        let req = serde_json::from_str(r#"{"name":"AI test","arena":"m10","mode":"killfest","max_players":3,"ai_bots":99,"ai_difficulty":99}"#).unwrap();
        let room = hub.create_room(req).await.unwrap();
        assert_eq!((room.ai_bots, room.ai_difficulty), (2, 2));
        let (addr, server) = serve(hub.clone()).await;
        let mut host = Client::connect(addr).await;
        let (host_id, _) = join(&mut host, &room.room, "killfest", "Host").await;
        assert_eq!(host_id, FIRST_BOT_ID - 1);
        let mut full = Client::connect(addr).await;
        full.send(&join_packet(&room.room, "killfest", "Full"))
            .await;
        full.expect(
            "bots occupy slots",
            |p| matches!(p, ServerPacket::Error { message, .. } if message.contains("full")),
        )
        .await;

        let change = |ai_bots| ClientPacket::SetMatch {
            arena: "m10".into(),
            mode: "killfest".into(),
            team_count: None,
            ai_bots,
            ai_difficulty: 0,
            sync_launch: None,
            custom_bots: None,
            setup: None,
        };
        let one_easy = |p: &ServerPacket| {
            matches!(
                p,
                ServerPacket::MatchChanged {
                    ai_bots: 1,
                    ai_difficulty: 0,
                    ..
                }
            )
        };
        host.send(&change(1)).await;
        host.expect("one easy bot", one_easy).await;
        let mut guest = Client::connect(addr).await;
        guest
            .send(&join_packet(&room.room, "killfest", "Guest"))
            .await;
        let guest_id = FIRST_PARKED_ID + MAX_PARKED + 1;
        guest
            .expect("late bot settings", |p| {
                matches!(p, ServerPacket::Welcome { peer_id, ai_bots: 1, ai_difficulty: 0, max_players: 3, .. } if *peer_id == guest_id)
            })
            .await;
        guest.send(&change(0)).await;
        guest
            .expect("host only", |p| {
                matches!(p, ServerPacket::Error { fatal: false, .. })
            })
            .await;
        host.send(&change(7)).await;
        guest.expect("two humans leave one slot", one_easy).await;
        let mut packet = valid_state_packet();
        if let ClientPacket::State { bots, ext, .. } = &mut packet {
            bots.push(BotPose {
                peer_id: FIRST_BOT_ID,
                name: "Driver".into(),
                vehicle: "camstock.vdf".into(),
                team: 0,
                pos: [2.0; 3],
                vel: [0.0; 3],
                rot: [0.0, 0.0, 0.0, 1.0],
                destroyed: false,
                steer: 0.0,
                flags: 0,
                wheel_blown: 0,
                seeking: None,
                magnet: None,
                darts: None,
                wheels: None,
                rpm: None,
                armor: Some(1200.0),
                health: None,
                turrets: vec![],
                walker: None,
            });
            let mut car = bots[0].clone();
            car.peer_id = FIRST_PARKED_ID;
            ext.parked = Some(vec![car]);
        }
        guest.send(&packet).await;
        host.expect("guest cannot publish bot poses", |p| matches!(p, ServerPacket::PeerState { peer, bots } if peer.peer_id == guest_id && bots.is_empty() && peer.ext.parked.is_none())).await;
        host.send(&packet).await;
        guest.expect("bot pose", |p| matches!(p, ServerPacket::PeerState { bots, peer } if bots.len() == 1 && bots[0].peer_id == FIRST_BOT_ID && peer.ext.parked.as_ref().is_some_and(|c| c.len() == 1))).await;
        // A parked car is no computer driver's.
        if let ClientPacket::State { ext, .. } = &mut packet {
            ext.parked.as_mut().unwrap()[0].peer_id = FIRST_BOT_ID;
        }
        host.send(&packet).await;
        guest.expect("bad parked car", |p| matches!(p, ServerPacket::PeerState { bots, peer } if bots.len() == 1 && peer.ext.parked.is_none())).await;
        {
            let rooms = hub.rooms.read().await;
            let active = &rooms[&room.room];
            assert_eq!(active.combat_source(guest_id, Some(FIRST_BOT_ID)), None);
            assert_eq!(active.combat_source(guest_id, Some(FIRST_PARKED_ID)), None);
            assert!(
                active
                    .combat_source(host_id, Some(FIRST_PARKED_ID))
                    .is_some()
            );
            assert_eq!(active.combat_source(host_id, Some(FIRST_BOT_ID + 1)), None);
            assert_eq!(
                active.combat_source(host_id, Some(FIRST_BOT_ID)),
                Some(FIRST_BOT_ID)
            );
        }
        // Wave 342: a claim counts for the sender's own drivers only.
        for car_id in [host_id, guest_id] {
            guest
                .send(&ClientPacket::ClaimSpawn { car_id, marker: 7 })
                .await;
        }
        host.expect("spawn claim", |p| match p {
            ServerPacket::SpawnClaimed { car_id, marker } => {
                assert_eq!((*car_id, *marker), (guest_id, 7));
                true
            }
            _ => false,
        })
        .await;
        // Wave 278: only the owner can turn a car over, and only to somebody who asked for it.
        let take = |car_id, by, granted| ClientPacket::TakeCar {
            car_id,
            by,
            granted,
            load: None,
        };
        host.send(&take(host_id, Some(guest_id), true)).await;
        guest.send(&take(guest_id, None, false)).await;
        for car in [FIRST_BOT_ID, host_id] {
            guest.send(&take(car, None, false)).await;
            host.expect("request", |p| matches!(p, ServerPacket::CarWanted { peer_id, car_id, .. } if (*peer_id, *car_id) == (guest_id, car))).await;
            guest.send(&take(car, Some(guest_id), true)).await;
            host.send(&take(car, Some(guest_id), car == host_id)).await;
            guest
                .expect("answer", |p| match p {
                    ServerPacket::CarTaken {
                        peer_id,
                        car_id,
                        granted,
                        ..
                    } => {
                        assert_eq!(
                            (*peer_id, *car_id, *granted),
                            (guest_id, car, car == host_id)
                        );
                        true
                    }
                    _ => false,
                })
                .await;
        }
        drop(host);
        guest.expect("host migration", |p| matches!(p, ServerPacket::HostChanged { host_peer_id } if *host_peer_id == guest_id)).await;
        let listed = hub
            .list_rooms()
            .await
            .into_iter()
            .find(|r| r.room == room.room)
            .unwrap();
        assert_eq!(
            (listed.players, listed.ai_bots, listed.ai_difficulty),
            (1, 1, 0)
        );
        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "killfest", "Late"))
            .await;
        late.expect("preserved settings and last host pose", |p| {
            matches!(p, ServerPacket::Welcome { host_peer_id, ai_bots: 1, ai_difficulty: 0, bots, .. }
                if *host_peer_id == guest_id && bots.len() == 1 && bots[0].pos == [2.0; 3])
        }).await;
        guest
            .send_text(r#"{"type":"set_match","arena":"m10","mode":"killfest"}"#)
            .await;
        late.expect("legacy host defaults", |p| {
            matches!(
                p,
                ServerPacket::MatchChanged {
                    ai_bots: 0,
                    ai_difficulty: 1,
                    ..
                }
            )
        })
        .await;
        server.abort();
    }

    // Loopback WebSocket harness -----------------------------------------------------------------
    //
    // Drives `MpHub::handle_socket` through the real axum upgrade path. The client implements only
    // the RFC 6455 framing these tests need, so they require no WebSocket client dependency.

    /// Upper bound on any single wait for the server to act.
    const WAIT: Duration = Duration::from_secs(10);

    /// Minimal HTTP/1.1 upgrade request; the key is the RFC 6455 example nonce.
    const UPGRADE_REQUEST: &[u8] =
        b"GET /ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
          Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";

    async fn ws_route(State(hub): State<Arc<MpHub>>, ws: WebSocketUpgrade) -> Response {
        ws.on_upgrade(move |socket| hub.handle_socket(socket))
    }

    /// Serves `hub` on an ephemeral loopback port. Abort the returned task once done.
    async fn serve(hub: Arc<MpHub>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind the loopback mp server");
        let addr = listener.local_addr().expect("loopback mp server address");
        let app = Router::new().route("/ws", get(ws_route)).with_state(hub);
        let server = tokio::spawn(async move {
            if let Err(err) = axum::serve(listener, app).await {
                panic!("loopback mp server stopped: {err}");
            }
        });
        (addr, server)
    }

    /// How the server ended a connection.
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum ClosedBy {
        /// A close frame from the server, carrying its status code.
        Frame(u16),
        /// The TCP stream ended without a close frame.
        Eof,
    }

    /// One WebSocket connection to the loopback server.
    struct Client {
        stream: tokio::net::TcpStream,
        inbound: Vec<u8>,
        close: Option<ClosedBy>,
    }

    impl Client {
        async fn connect(addr: std::net::SocketAddr) -> Self {
            let mut stream = tokio::net::TcpStream::connect(addr)
                .await
                .expect("connect to the loopback mp server");
            stream
                .write_all(UPGRADE_REQUEST)
                .await
                .expect("write the upgrade request");
            let mut response = Vec::new();
            let headers_end = loop {
                if let Some(at) = response.windows(4).position(|w| w == b"\r\n\r\n") {
                    break at;
                }
                let mut chunk = [0u8; 1024];
                let n = stream
                    .read(&mut chunk)
                    .await
                    .expect("read the upgrade response");
                assert!(
                    n > 0,
                    "server closed before completing the WebSocket upgrade"
                );
                response.extend_from_slice(&chunk[..n]);
                assert!(response.len() < 16 * 1024, "upgrade response too large");
            };
            let status = String::from_utf8_lossy(&response[..headers_end]).to_string();
            assert!(
                status.starts_with("HTTP/1.1 101"),
                "upgrade refused: {status}"
            );
            Self {
                stream,
                inbound: response[headers_end + 4..].to_vec(),
                close: None,
            }
        }

        async fn send(&mut self, packet: &ClientPacket) {
            let json = serde_json::to_string(packet).expect("serialize the client packet");
            self.send_text(&json).await;
        }

        /// Writes one masked text frame (client frames must be masked).
        async fn send_text(&mut self, text: &str) {
            const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];
            let payload = text.as_bytes();
            let mut frame = vec![0x81];
            match payload.len() {
                len @ 0..=125 => frame.push(0x80 | len as u8),
                len @ 126..=65_535 => {
                    frame.push(0x80 | 126);
                    frame.extend_from_slice(&(len as u16).to_be_bytes());
                }
                len => {
                    frame.push(0x80 | 127);
                    frame.extend_from_slice(&(len as u64).to_be_bytes());
                }
            }
            frame.extend_from_slice(&MASK);
            frame.extend(
                payload
                    .iter()
                    .enumerate()
                    .map(|(i, byte)| byte ^ MASK[i % 4]),
            );
            self.stream
                .write_all(&frame)
                .await
                .expect("write a text frame");
        }

        /// Pops the next complete frame from the buffer as `(opcode, payload)`.
        fn take_frame(&mut self) -> Option<(u8, Vec<u8>)> {
            let b = &self.inbound;
            if b.len() < 2 {
                return None;
            }
            assert_eq!(b[0] & 0x80, 0x80, "server sent a fragmented frame");
            assert_eq!(b[1] & 0x80, 0, "server frames must not be masked");
            let (len, header) = match b[1] & 0x7F {
                len @ 0..=125 => (usize::from(len), 2),
                126 if b.len() >= 4 => (usize::from(u16::from_be_bytes([b[2], b[3]])), 4),
                127 if b.len() >= 10 => {
                    let len = u64::from_be_bytes([b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9]]);
                    (usize::try_from(len).expect("frame length fits usize"), 10)
                }
                _ => return None,
            };
            if b.len() < header + len {
                return None;
            }
            let opcode = b[0] & 0x0F;
            let payload = self.inbound[header..header + len].to_vec();
            self.inbound.drain(..header + len);
            Some((opcode, payload))
        }

        /// Reads the next server packet, or `None` once the server has ended the connection
        /// (how it did is recorded in `close`).
        async fn read(&mut self) -> Option<ServerPacket> {
            if self.close.is_some() {
                return None;
            }
            loop {
                if let Some((opcode, payload)) = self.take_frame() {
                    if opcode == 0x9 {
                        // An empty masked pong, as browsers send by themselves.
                        let pong = [0x8A, 0x80, 0, 0, 0, 0];
                        self.stream.write_all(&pong).await.expect("write a pong");
                        continue;
                    }
                    return match opcode {
                        0x1 => {
                            let text =
                                String::from_utf8(payload).expect("server text frame is UTF-8");
                            Some(serde_json::from_str(&text).unwrap_or_else(|err| {
                                panic!("unparsable server frame {text}: {err}")
                            }))
                        }
                        0x8 => {
                            let code = match payload.get(..2) {
                                Some(bytes) => u16::from_be_bytes([bytes[0], bytes[1]]),
                                None => 1005,
                            };
                            self.close = Some(ClosedBy::Frame(code));
                            None
                        }
                        other => panic!("unexpected server frame opcode {other}"),
                    };
                }
                let mut chunk = [0u8; 16 * 1024];
                let ended = match self.stream.read(&mut chunk).await {
                    Ok(0) => Some(ClosedBy::Eof),
                    Ok(n) => {
                        self.inbound.extend_from_slice(&chunk[..n]);
                        None
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => {
                        Some(ClosedBy::Eof)
                    }
                    Err(err) => panic!("read a server frame: {err}"),
                };
                if let Some(how) = ended {
                    self.close = Some(how);
                    return None;
                }
            }
        }

        /// Reads until `done` matches. Every packet seen is appended to `seen`; returns whether
        /// the server produced a match before it closed the socket or `wait` elapsed.
        async fn read_until(
            &mut self,
            wait: Duration,
            seen: &mut Vec<ServerPacket>,
            done: impl Fn(&ServerPacket) -> bool,
        ) -> bool {
            tokio::time::timeout(wait, async {
                loop {
                    match self.read().await {
                        Some(packet) => {
                            let hit = done(&packet);
                            seen.push(packet);
                            if hit {
                                return true;
                            }
                        }
                        None => return false,
                    }
                }
            })
            .await
            .unwrap_or(false)
        }

        /// Reads until `done` matches and returns every packet seen, the match included.
        async fn expect(
            &mut self,
            what: &str,
            done: impl Fn(&ServerPacket) -> bool,
        ) -> Vec<ServerPacket> {
            let mut seen = Vec::new();
            let hit = self.read_until(WAIT, &mut seen, done).await;
            assert!(hit, "server never sent {what}; packets seen: {seen:?}");
            seen
        }

        /// Reads until the server ends the connection; returns the packets seen on the way and how.
        async fn expect_closed(&mut self, after: &str) -> (Vec<ServerPacket>, ClosedBy) {
            let mut seen = Vec::new();
            let open = self.read_until(WAIT, &mut seen, |_| false).await;
            assert!(
                !open,
                "server kept the socket open after {after}; packets seen: {seen:?}"
            );
            let how = self
                .close
                .expect("the close is recorded once read reports it");
            (seen, how)
        }

        /// Waits for the server to drop the TCP connection after its close frame. A socket task
        /// gives up its room membership before that happens, so anything it still had to broadcast
        /// is already on the room channel once this returns.
        async fn expect_eof(&mut self) {
            let dropped = tokio::time::timeout(WAIT, async {
                assert!(
                    self.inbound.is_empty(),
                    "server sent data after its close frame"
                );
                match self.stream.read(&mut [0u8; 1024]).await {
                    Ok(0) => true,
                    Ok(n) => panic!("server sent {n} bytes after its close frame"),
                    Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => true,
                    Err(err) => panic!("read after the close frame: {err}"),
                }
            })
            .await
            .unwrap_or(false);
            assert!(
                dropped,
                "server still holds the connection open after its close frame"
            );
            self.close = Some(ClosedBy::Eof);
        }
    }

    fn join_packet(room: &str, mode: &str, name: &str) -> ClientPacket {
        ClientPacket::Join {
            room: room.to_string(),
            room_name: None,
            description: None,
            password: None,
            max_players: None,
            name: name.to_string(),
            arena: "m10".to_string(),
            mode: mode.to_string(),
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: None,
            paint: None,
            client_version: None,
            resume: None,
        }
    }

    /// Joins `room` and returns the Welcome's `(peer_id, team)`.
    async fn join(client: &mut Client, room: &str, mode: &str, name: &str) -> (u32, i32) {
        client.send(&join_packet(room, mode, name)).await;
        match client
            .expect("welcome", |p| matches!(p, ServerPacket::Welcome { .. }))
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { peer_id, team, .. }) => (peer_id, team),
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[tokio::test]
    async fn the_second_player_with_a_name_gets_a_number() {
        let hub = MpHub::new();
        let (addr, _server) = serve(hub.clone()).await;
        let mut a = Client::connect(addr).await;
        let mut b = Client::connect(addr).await;
        join(&mut a, "names", "KillFest", "Taurus").await;
        join(&mut b, "names", "KillFest", "taurus").await;
        a.expect(
            "numbered name",
            |p| matches!(p, ServerPacket::PeerJoined { peer, .. } if peer.name == "taurus (2)"),
        )
        .await;
    }

    fn mode_sync(mode: &str) -> ClientPacket {
        ClientPacket::ModeSync {
            mode: mode.to_string(),
            team_scores: [0; 5],
            team_count: 0,
            banner: String::new(),
            match_over: false,
            match_exit_due: None,
            match_exit_remaining_sec: None,
            match_time: None,
            trouts: serde_json::Value::Null,
            potato: serde_json::Value::Null,
            result: serde_json::Value::Null,
            scores: Vec::new(),
        }
    }

    fn valid_state_packet() -> ClientPacket {
        ClientPacket::State {
            bots: Vec::new(),
            pos: [1.0, 2.0, 3.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [0.0, 0.0, 10.0],
            destroyed: false,
            vehicle: None,
            custom_vdf: None,
            paint: None,
            on_foot: false,
            ped_pos: [0.0; 3],
            ped_yaw: 0.0,
            ped_vel: [0.0; 3],
            ped_grounded: true,
            ping_ms: 20,
            steer: 0.0,
            flags: 0,
            wheel_blown: 0,
            ped_anim: 0,
            ext: ExtendedPeerState::default(),
        }
    }

    fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
        ids.sort_unstable();
        ids
    }

    fn members(room: &RoomState) -> Vec<u32> {
        sorted(room.peers.keys().copied().collect())
    }

    /// Matches any chat packet, whatever its channel, that carries one of `texts`.
    fn carries_text(p: &ServerPacket, texts: &[&str]) -> bool {
        matches!(p, ServerPacket::Chat { text, .. } if texts.contains(&text.as_str()))
    }

    /// Matches the chat packet carrying exactly `text`.
    fn is_chat(text: &str) -> impl Fn(&ServerPacket) -> bool + '_ {
        move |p| matches!(p, ServerPacket::Chat { text: seen, .. } if seen == text)
    }

    #[test]
    fn wave46_packet_sanitizer_and_token_bucket_math() {
        let sanitized = |packet: ClientPacket| {
            sanitize_client_packet(packet).expect("packet passes validation")
        };
        let dropped = |packet: ClientPacket| {
            assert!(
                sanitize_client_packet(packet).is_none(),
                "packet must be dropped"
            );
        };

        // Damage: nothing negative or non-finite reaches a peer; large amounts are capped.
        let damage = |amount: f32| ClientPacket::Damage {
            bot_id: None,
            target_peer_id: 7,
            amount,
            weapon_class: None,
            on_foot: None,
            push: None,
            wreck_of: None,
        };
        for amount in [-50.0, -0.01, f32::NAN, f32::NEG_INFINITY, f32::INFINITY] {
            dropped(damage(amount));
        }
        for (sent, kept) in [(0.0, 0.0), (12.5, 12.5), (f32::MAX, MAX_DAMAGE_AMOUNT)] {
            match sanitized(damage(sent)) {
                ClientPacket::Damage { amount, .. } => assert_eq!(amount, kept),
                other => panic!("unexpected packet: {other:?}"),
            }
        }

        // Fire: a non-finite origin or velocity is dropped; damage and splash are bounded.
        let fire =
            |origin: [f32; 3], velocity: [f32; 3], damage: f32, splash: f32| ClientPacket::Fire {
                bot_id: None,
                origin,
                velocity,
                damage,
                splash,
                sound: "wlmgun.wav".to_string(),
                weapon_class: None,
                target_peer_id: None,
            };
        dropped(fire([f32::NAN, 0.0, 0.0], [0.0; 3], 10.0, 0.0));
        dropped(fire([0.0; 3], [0.0, f32::INFINITY, 0.0], 10.0, 0.0));
        for (damage, splash, kept) in [
            (f32::INFINITY, -5.0, (MAX_DAMAGE_AMOUNT, 0.0)),
            (-25.0, f32::MAX, (0.0, MAX_FIRE_SPLASH)),
            (2600.0, 6.5, (2600.0, 6.5)),
        ] {
            match sanitized(fire([0.0; 3], [0.0; 3], damage, splash)) {
                ClientPacket::Fire { damage, splash, .. } => assert_eq!((damage, splash), kept),
                other => panic!("unexpected packet: {other:?}"),
            }
        }

        // DropHazard: a non-finite position is dropped; radius and damage are bounded.
        let hazard = |pos: [f32; 3], radius: f32, damage: f32| ClientPacket::DropHazard {
            bot_id: None,
            kind: "mine".to_string(),
            pos,
            radius,
            damage,
            life: None,
        };
        dropped(hazard([0.0, f32::NEG_INFINITY, 0.0], 3.6, 7500.0));
        for (radius, damage, kept) in [
            (
                f32::INFINITY,
                f32::INFINITY,
                (MAX_HAZARD_RADIUS, MAX_HAZARD_DAMAGE),
            ),
            (f32::NEG_INFINITY, -5.0, (MIN_HAZARD_RADIUS, 0.0)),
            (3.6, 7500.0, (3.6, 7500.0)),
        ] {
            match sanitized(hazard([0.0; 3], radius, damage)) {
                ClientPacket::DropHazard { radius, damage, .. } => {
                    assert_eq!((radius, damage), kept)
                }
                other => panic!("unexpected packet: {other:?}"),
            }
        }

        // Decoy: a non-finite position or velocity is dropped.
        let decoy = |pos: [f32; 3], velocity: [f32; 3]| ClientPacket::Decoy {
            bot_id: None,
            is_flare: true,
            pos,
            velocity,
        };
        dropped(decoy([0.0; 3], [0.0, 0.0, f32::NAN]));
        dropped(decoy([f32::INFINITY, 0.0, 0.0], [0.0; 3]));
        assert!(matches!(
            sanitized(decoy([0.0; 3], [0.0; 3])),
            ClientPacket::Decoy { .. }
        ));

        // State: one non-finite value anywhere in position, rotation or velocity drops it.
        let finite = valid_state_packet();
        assert!(matches!(
            sanitized(finite.clone()),
            ClientPacket::State { .. }
        ));
        type StateFields<'a> = (
            &'a mut [f32; 3],
            &'a mut [f32; 4],
            &'a mut [f32; 3],
            &'a mut [f32; 3],
            &'a mut f32,
            &'a mut [f32; 3],
        );
        let corruptions: [fn(StateFields<'_>); 6] = [
            |f| f.0[0] = f32::NAN,          // pos
            |f| f.1[3] = f32::NEG_INFINITY, // rot
            |f| f.2[1] = f32::INFINITY,     // vel
            |f| f.3[2] = f32::NAN,          // ped_pos
            |f| *f.4 = f32::INFINITY,       // ped_yaw
            |f| f.5[0] = f32::NEG_INFINITY, // ped_vel
        ];
        for corrupt in corruptions {
            let mut packet = finite.clone();
            match &mut packet {
                ClientPacket::State {
                    pos,
                    rot,
                    vel,
                    ped_pos,
                    ped_yaw,
                    ped_vel,
                    ..
                } => corrupt((pos, rot, vel, ped_pos, ped_yaw, ped_vel)),
                other => panic!("unexpected packet: {other:?}"),
            }
            dropped(packet);
        }

        // Token bucket: the burst is admitted in full, then only what the refill adds.
        let t0 = Instant::now();
        let at = |secs: u64| {
            t0.checked_add(Duration::from_secs(secs))
                .expect("instant in range")
        };
        let admitted = |limiter: &mut PacketRateLimiter, now: Instant, packets: usize| {
            (0..packets).filter(|_| limiter.admit(now)).count()
        };
        let mut limiter = PacketRateLimiter::new(at(0));
        assert_eq!(admitted(&mut limiter, at(0), 1_000), PACKET_BURST as usize);
        assert_eq!(limiter.dropped, 1_000 - PACKET_BURST as u32);
        assert_eq!(
            admitted(&mut limiter, at(1), 1_000),
            PACKET_REFILL_PER_SEC as usize
        );
        assert_eq!(admitted(&mut limiter, at(60), 1_000), PACKET_BURST as usize);

        // Ten seconds of the heaviest traffic an honest client produces (one packet per sim event
        // from its 50 ms send loop): 20 Hz State, 4 Hz ModeSync, a Ping every 2 s, one Fire per
        // shot of four heavy machine guns at 15 shots/s and one Damage per hit on a remote peer.
        // None of it is throttled.
        let mut limiter = PacketRateLimiter::new(at(0));
        let mut sent = 0;
        for frame in 0..600u32 {
            let now = at(0) + Duration::from_micros(16_667) * frame;
            sent += admitted(
                &mut limiter,
                now,
                usize::from(frame % 3 == 0)
                    + 2
                    + usize::from(frame % 15 == 0)
                    + usize::from(frame % 120 == 0),
            );
        }
        assert_eq!((sent, limiter.dropped), (1_445, 0));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wave290_the_room_sees_a_car_picked_while_waiting() {
        let (addr, server) = serve(MpHub::new()).await;
        let mut host = Client::connect(addr).await;
        join(&mut host, "wave290", "killfest", "Host").await;
        let mut guest = Client::connect(addr).await;
        let (guest_id, _) = join(&mut guest, "wave290", "killfest", "Guest").await;
        let build = "Vehicle_Object\nVehicle_Data {\n\tChassis = ponphaed.cdf\n}";
        for car in [Some(build.to_string()), None] {
            guest
                .send(&ClientPacket::SetCar {
                    vehicle: "ponstock.vdf".into(),
                    custom_vdf: car.clone(),
                    paint: None,
                })
                .await;
            host.expect("the guest's new car", |p| {
                matches!(p, ServerPacket::PeerCarChanged { peer } if peer.peer_id == guest_id
                    && peer.vehicle == "ponstock.vdf" && peer.custom_vdf == car)
            })
            .await;
        }
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wave294_launch_names_who_is_not_ready() {
        let hub = MpHub::new();
        let (addr, server) = serve(hub.clone()).await;
        let mut host = Client::connect(addr).await;
        join(&mut host, "wave294", "killfest", "Host").await;
        let mut guest = Client::connect(addr).await;
        join(&mut guest, "wave294", "killfest", "Guest").await;
        for room in hub.rooms.write().await.values_mut() {
            room.sync_launch = true;
        }
        host.send(&ClientPacket::LaunchMatch).await;
        host.expect("the one it waits for", |p| {
            matches!(p, ServerPacket::Error { message, fatal: false } if message == "Not ready yet: Guest")
        })
        .await;
        guest.send(&ClientPacket::SetReady { ready: true }).await;
        host.expect("the guest is ready", |p| {
            matches!(p, ServerPacket::PeerReadyChanged { ready: true, .. })
        })
        .await;
        host.send(&ClientPacket::LaunchMatch).await;
        host.expect("the start", |p| {
            matches!(p, ServerPacket::MatchLaunched { .. })
        })
        .await;
        server.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn wave46_mp_hardening_ghost_join_kick_damage_clamp_team_chat_and_caps() {
        let hub = MpHub::new();
        let (addr, server) = serve(hub.clone()).await;
        const ROOM: &str = "wave46-hardening";
        let is_ready = |peer_id: u32, ready: bool| {
            move |p: &ServerPacket| {
                matches!(p, ServerPacket::PeerReadyChanged { peer_id: seen, ready: seen_ready }
                    if *seen == peer_id && *seen_ready == ready)
            }
        };
        let is_peer_state = |peer_id: u32| move |p: &ServerPacket| matches!(p, ServerPacket::PeerState { peer, .. } if peer.peer_id == peer_id);
        let is_peer_left = |peer_id: u32| move |p: &ServerPacket| matches!(p, ServerPacket::PeerLeft { peer_id: left } if *left == peer_id);
        let is_kicked = |peer_id: u32| move |p: &ServerPacket| matches!(p, ServerPacket::Kicked { peer_id: kicked, .. } if *kicked == peer_id);

        // 1. A second Join on a socket that already holds a room is refused and leaves no ghost
        //    behind in that room: it keeps a live host whose mode sync still reaches the others.
        let mut taurus = Client::connect(addr).await;
        let (host_id, host_team) = join(&mut taurus, ROOM, "ctt", "Taurus").await;
        let mut skeeter = Client::connect(addr).await;
        let (guest_id, guest_team) = join(&mut skeeter, ROOM, "ctt", "Skeeter").await;
        assert_ne!(
            host_team, guest_team,
            "CTT puts the second joiner on the other team"
        );

        taurus
            .send(&join_packet("wave46-elsewhere", "ctt", "Taurus"))
            .await;
        match taurus
            .expect("rejection of the duplicate Join", |p| {
                matches!(p, ServerPacket::Error { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Error { message, fatal }) => {
                assert!(
                    !fatal,
                    "a duplicate Join must not end the session already in progress"
                );
                assert!(
                    message.to_ascii_lowercase().contains("already joined"),
                    "unexpected message: {message}"
                );
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        {
            let rooms = hub.rooms.read().await;
            assert!(
                !rooms.contains_key("wave46-elsewhere"),
                "the refused Join must not create a room"
            );
            assert_eq!(members(&rooms[ROOM]), sorted(vec![host_id, guest_id]));
            assert_eq!(rooms[ROOM].host_peer_id, Some(host_id));
        }
        taurus.send(&mode_sync("ctt")).await;
        for member in [&mut taurus, &mut skeeter] {
            member
                .expect("host mode sync after the refused Join", |p| {
                    matches!(p, ServerPacket::ModeSync { from_peer_id, .. } if *from_peer_id == host_id)
                })
                .await;
        }

        // 2. Team chat is addressed server-side to the sender's team, by the room's own team
        //    records; plain chat still reaches everyone.
        let mut pixley = Client::connect(addr).await;
        let (ally_id, ally_team) = join(&mut pixley, ROOM, "ctt", "Pixley").await;
        assert_eq!(
            ally_team, host_team,
            "CTT puts the third joiner back on the first team"
        );
        let chat = |text: &str, channel: &str| ClientPacket::Chat {
            text: text.to_string(),
            channel: Some(channel.to_string()),
            target_peer_id: None,
            target_name: None,
        };
        // However the channel is spelled, the text itself must stay off the other team's wire.
        let alpha_secrets = ["alpha one", "alpha two"];

        for (text, channel) in [("alpha one", "team"), ("alpha two", "TEAM")] {
            taurus.send(&chat(text, channel)).await;
            for teammate in [&mut taurus, &mut pixley] {
                teammate.expect("own-team chat", is_chat(text)).await;
            }
        }
        taurus.send(&chat("alpha to all", "all")).await;
        for member in [&mut taurus, &mut pixley] {
            member.expect("public chat", is_chat("alpha to all")).await;
        }
        let seen = skeeter.expect("public chat", is_chat("alpha to all")).await;
        assert!(
            !seen.iter().any(|p| carries_text(p, &alpha_secrets)),
            "team chat reached the opposing team's socket: {seen:?}"
        );

        pixley
            .send(&ClientPacket::SetTeam { team: guest_team })
            .await;
        for member in [&mut taurus, &mut pixley, &mut skeeter] {
            member
                .expect("team change broadcast", |p| {
                    matches!(p, ServerPacket::PeerTeamChanged { peer_id, team }
                        if *peer_id == ally_id && *team == guest_team)
                })
                .await;
        }
        skeeter.send(&chat("bravo one", "team")).await;
        for teammate in [&mut skeeter, &mut pixley] {
            teammate
                .expect("team chat after the team switch", is_chat("bravo one"))
                .await;
        }
        skeeter.send(&chat("bravo to all", "all")).await;
        // Taurus is now the one peer off the sender's team.
        let seen = taurus.expect("public chat", is_chat("bravo to all")).await;
        assert!(
            !seen.iter().any(|p| carries_text(p, &["bravo one"])),
            "team chat reached a socket off the sender's team: {seen:?}"
        );
        for member in [&mut skeeter, &mut pixley] {
            member.expect("public chat", is_chat("bravo to all")).await;
        }

        // 3. Combat numbers are validated and clamped before any other socket sees them.
        let damage = |amount: f32| ClientPacket::Damage {
            bot_id: None,
            target_peer_id: guest_id,
            amount,
            weapon_class: None,
            on_foot: None,
            push: None,
            wreck_of: None,
        };
        let fire = |damage: f32, splash: f32| ClientPacket::Fire {
            bot_id: None,
            origin: [1.0, 2.0, 3.0],
            velocity: [0.0, 0.0, 100.0],
            damage,
            splash,
            sound: "wlmgun.wav".to_string(),
            weapon_class: None,
            target_peer_id: None,
        };
        let hazard = |kind: &str, radius: f32, damage: f32| ClientPacket::DropHazard {
            bot_id: None,
            kind: kind.to_string(),
            pos: [10.0, 1.0, 20.0],
            radius,
            damage,
            life: None,
        };
        // `1e40` overflows an f32 to an infinity.
        taurus.send(&damage(-50.0)).await; // would heal the target
        taurus
            .send_text(&format!(
                r#"{{"type":"damage","target_peer_id":{guest_id},"amount":1e40}}"#
            ))
            .await;
        taurus.send(&damage(250_000.0)).await;
        taurus.send(&damage(12.5)).await;
        taurus
            .send_text(
                r#"{"type":"fire","origin":[1e40,2,3],"velocity":[0,0,100],"damage":5,"splash":0,"sound":"wlmgun.wav"}"#,
            )
            .await;
        taurus
            .send_text(
                r#"{"type":"fire","origin":[1,2,3],"velocity":[0,0,1e40],"damage":5,"splash":0,"sound":"wlmgun.wav"}"#,
            )
            .await;
        taurus.send(&fire(1.0e9, 500.0)).await;
        taurus.send(&fire(-25.0, -3.0)).await;
        taurus
            .send_text(
                r#"{"type":"drop_hazard","kind":"mine","pos":[1e40,1,20],"radius":3.6,"damage":7500}"#,
            )
            .await;
        taurus.send(&hazard("mine", 999.0, 1.0e9)).await;
        taurus.send(&hazard("oil", 0.01, -5.0)).await;
        taurus
            .send_text(r#"{"type":"decoy","is_flare":true,"pos":[1e40,2,3],"velocity":[0,0,5]}"#)
            .await;
        taurus
            .send_text(r#"{"type":"decoy","is_flare":true,"pos":[1,2,3],"velocity":[0,0,1e40]}"#)
            .await;
        taurus
            .send_text(
                r#"{"type":"state","pos":[1e40,10,2048],"rot":[0,0,0,1],"vel":[0,0,0],"destroyed":false}"#,
            )
            .await;
        taurus.send(&ClientPacket::SetReady { ready: true }).await;
        let combat = |p: &ServerPacket| match p {
            ServerPacket::PeerDamaged { amount, .. } => {
                Some(("damage".to_string(), [*amount, 0.0]))
            }
            ServerPacket::PeerFired { damage, splash, .. } => {
                Some(("fire".to_string(), [*damage, *splash]))
            }
            ServerPacket::PeerDroppedHazard {
                kind,
                radius,
                damage,
                ..
            } => Some((kind.clone(), [*radius, *damage])),
            _ => None,
        };
        for member in [&mut taurus, &mut skeeter, &mut pixley] {
            let seen = member
                .expect(
                    "ready echo after the combat packets",
                    is_ready(host_id, true),
                )
                .await;
            let relayed: Vec<(String, [f32; 2])> = seen.iter().filter_map(combat).collect();
            let kinds: Vec<&str> = relayed.iter().map(|(kind, _)| kind.as_str()).collect();
            let numbers: Vec<[f32; 2]> = relayed.iter().map(|(_, values)| *values).collect();
            assert_eq!(
                kinds,
                ["damage", "damage", "fire", "fire", "mine", "oil"],
                "only bounded combat packets are relayed: {seen:?}"
            );
            assert_eq!(
                numbers,
                [
                    [100_000.0, 0.0],
                    [12.5, 0.0],
                    [100_000.0, 80.0],
                    [0.0, 0.0],
                    [25.0, 25_000.0],
                    [0.5, 0.0],
                ]
            );
            assert_eq!(
                seen.len(),
                relayed.len() + 1,
                "unexpected extra packets: {seen:?}"
            );
        }
        {
            let rooms = hub.rooms.read().await;
            let room = &rooms[ROOM];
            assert_eq!(
                room.peers[&host_id].pos,
                [2048.0, 10.0, 2048.0],
                "a State with a non-finite position is dropped, not stored"
            );
            let hazards: Vec<(&str, f32, f32)> = room
                .active_hazards
                .iter()
                .map(|h| (h.kind.as_str(), h.radius, h.damage))
                .collect();
            assert_eq!(hazards, [("mine", 25.0, 25_000.0), ("oil", 0.5, 0.0)]);
        }
        taurus.send(&valid_state_packet()).await;
        for member in [&mut taurus, &mut skeeter, &mut pixley] {
            match member
                .expect("valid state relayed", is_peer_state(host_id))
                .await
                .last()
            {
                Some(ServerPacket::PeerState { peer, .. }) => assert_eq!(peer.pos, [1.0, 2.0, 3.0]),
                other => panic!("unexpected packet: {other:?}"),
            }
        }

        // 4. broken_props is capped per room and never re-announces an id it already holds,
        //    whether or not the set is full yet.
        hub.rooms
            .write()
            .await
            .get_mut(ROOM)
            .expect("room")
            .broken_props
            .extend(0..MAX_BROKEN_PROPS as u32 - 4);
        let last = MAX_BROKEN_PROPS as u32 - 1;
        for prop_id in [
            7,
            last - 3,
            last - 3,
            last - 2,
            last - 1,
            last,
            last + 1,
            last,
        ] {
            taurus
                .send(&ClientPacket::BreakProp {
                    prop_id,
                    velocity: [0.0, 4.0, 14.0],
                    ram: None,
                })
                .await;
        }
        taurus.send(&ClientPacket::SetReady { ready: false }).await;
        for member in [&mut taurus, &mut skeeter, &mut pixley] {
            let seen = member
                .expect("ready echo after the prop breaks", is_ready(host_id, false))
                .await;
            let relayed: Vec<u32> = seen
                .iter()
                .filter_map(|p| match p {
                    ServerPacket::PropBroken { prop_id, .. } => Some(*prop_id),
                    _ => None,
                })
                .collect();
            assert_eq!(
                relayed,
                [last - 3, last - 2, last - 1, last],
                "repeats and ids past the cap are not relayed: {seen:?}"
            );
        }
        {
            let rooms = hub.rooms.read().await;
            let room = &rooms[ROOM];
            assert_eq!(room.broken_props.len(), MAX_BROKEN_PROPS);
            assert!(room.broken_props.contains(&last) && !room.broken_props.contains(&(last + 1)));
        }

        // 5. KickPeer is host-only, and a real kick ends the target's connection on the server
        //    side after delivering `Kicked`.
        pixley
            .send(&ClientPacket::KickPeer {
                target_peer_id: host_id,
            })
            .await;
        pixley.send(&ClientPacket::SetReady { ready: true }).await;
        for member in [&mut taurus, &mut skeeter, &mut pixley] {
            let seen = member
                .expect(
                    "ready echo after a non-host kick attempt",
                    is_ready(ally_id, true),
                )
                .await;
            assert!(
                !seen
                    .iter()
                    .any(|p| matches!(p, ServerPacket::Kicked { .. })),
                "a non-host kick must be ignored: {seen:?}"
            );
        }

        taurus
            .send(&ClientPacket::KickPeer {
                target_peer_id: guest_id,
            })
            .await;
        for member in [&mut taurus, &mut pixley] {
            let seen = member
                .expect("departure of the kicked peer", is_peer_left(guest_id))
                .await;
            let kicked_at = seen
                .iter()
                .position(
                    |p| matches!(p, ServerPacket::Kicked { peer_id, .. } if *peer_id == guest_id),
                )
                .expect("the room hears about the kick");
            assert!(
                kicked_at < seen.len() - 1,
                "Kicked precedes PeerLeft on the room stream: {seen:?}"
            );
        }
        skeeter
            .expect("the kicked packet", is_kicked(guest_id))
            .await;
        let (_, how) = skeeter.expect_closed("the kick").await;
        assert_eq!(
            how,
            ClosedBy::Frame(KICKED_CLOSE_CODE),
            "the server itself must close the kicked socket with a policy close frame"
        );
        skeeter.expect_eof().await;
        {
            let rooms = hub.rooms.read().await;
            assert_eq!(members(&rooms[ROOM]), sorted(vec![ally_id, host_id]));
            assert!(
                !rooms[ROOM].peer_tokens.contains_key(&guest_id),
                "a kicked peer loses its room mod token"
            );
        }
        assert_eq!(
            hub.list_rooms()
                .await
                .iter()
                .find(|r| r.room == ROOM)
                .expect("room listed")
                .players,
            2
        );
        // The kicked socket's own teardown finds nothing left to remove and stays quiet.
        taurus.send(&ClientPacket::SetReady { ready: true }).await;
        for member in [&mut taurus, &mut pixley] {
            let seen = member
                .expect(
                    "ready echo after the kicked socket finished",
                    is_ready(host_id, true),
                )
                .await;
            assert!(
                !seen.iter().any(is_peer_left(guest_id)),
                "the kicked peer's departure was announced twice: {seen:?}"
            );
        }

        // 6. A sustained flood on one socket is cut to the refill rate while the socket stays up.
        const FLOOD: u64 = 20_000;
        const SENTINEL: u64 = u64::MAX;
        let mut flooder = Client::connect(addr).await;
        let started = Instant::now();
        for ts_ms in 0..FLOOD {
            flooder.send(&ClientPacket::Ping { ts_ms }).await;
        }
        let mut answered = Vec::new();
        let mut sentinel_answered = false;
        for _ in 0..40 {
            flooder.send(&ClientPacket::Ping { ts_ms: SENTINEL }).await;
            sentinel_answered = flooder
                .read_until(
                    Duration::from_millis(250),
                    &mut answered,
                    |p| matches!(p, ServerPacket::Pong { ts_ms } if *ts_ms == SENTINEL),
                )
                .await;
            if sentinel_answered {
                break;
            }
        }
        assert!(
            sentinel_answered,
            "a throttled socket must stay connected and be served again once its budget refills: {answered:?}"
        );
        let elapsed = started.elapsed().as_secs_f64();
        let pongs: Vec<u64> = answered
            .iter()
            .filter_map(|p| match p {
                ServerPacket::Pong { ts_ms } if *ts_ms < FLOOD => Some(*ts_ms),
                _ => None,
            })
            .collect();
        let admitted = pongs.len();
        let warnings = answered
            .iter()
            .filter(
                |p| matches!(p, ServerPacket::Error { message, .. } if message.contains("Rate limit")),
            )
            .count();
        let burst = PACKET_BURST as usize;
        assert_eq!(
            &pongs[..burst],
            (0..PACKET_BURST as u64).collect::<Vec<u64>>(),
            "the burst is answered in full and in order"
        );
        assert!(
            admitted < FLOOD as usize,
            "{admitted} of {FLOOD} flood pings were relayed in {elapsed:.3}s"
        );
        assert!(
            (admitted as f64) <= PACKET_BURST + PACKET_REFILL_PER_SEC * elapsed + 1.0,
            "more packets relayed than the bucket can hold: {admitted} in {elapsed:.3}s"
        );
        assert_eq!(
            warnings, RATE_LIMIT_WARNINGS as usize,
            "the first drops are reported, then the server stays quiet"
        );

        // 7. A late joiner is told about the capped prop set and the peers that remain.
        let mut newcomer = Client::connect(addr).await;
        newcomer.send(&join_packet(ROOM, "ctt", "Newcomer")).await;
        match newcomer
            .expect("late joiner welcome", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome {
                broken_props,
                peers,
                ..
            }) => {
                assert_eq!(broken_props.len(), MAX_BROKEN_PROPS);
                assert_eq!(peers.len(), 2);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
        server.abort();
    }

    #[tokio::test]
    async fn wave59_mp_rematch_preserves_ai_bots_and_clears_state() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"Rematch Bot Room","arena":"m10","mode":"killfest","max_players":4,"ai_bots":2,"ai_difficulty":2}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut host = Client::connect(addr).await;
        let (host_id, _) = join(&mut host, &room.room, "killfest", "Host").await;
        let mut guest = Client::connect(addr).await;
        let (_guest_id, _) = join(&mut guest, &room.room, "killfest", "Guest").await;

        // Publish bot poses & break a prop before rematch.
        let mut state_pkt = valid_state_packet();
        if let ClientPacket::State { bots, .. } = &mut state_pkt {
            for offset in 0..2 {
                bots.push(BotPose {
                    peer_id: FIRST_BOT_ID + offset,
                    name: format!("Bot {}", offset + 1),
                    vehicle: "camstock.vdf".into(),
                    team: 0,
                    pos: [10.0 + offset as f32, 0.0, 5.0],
                    vel: [0.0; 3],
                    rot: [0.0, 0.0, 0.0, 1.0],
                    destroyed: false,
                    steer: 0.0,
                    flags: 0,
                    wheel_blown: 0,
                    seeking: None,
                    magnet: None,
                    darts: None,
                    wheels: None,
                    rpm: None,
                    armor: Some(1200.0),
                    health: None,
                    turrets: vec![],
                    walker: None,
                });
            }
        }
        host.send(&state_pkt).await;
        guest
            .expect(
                "initial bot poses relayed",
                |p| matches!(p, ServerPacket::PeerState { bots, .. } if bots.len() == 2),
            )
            .await;

        // Guest cannot trigger RestartMatch.
        guest.send(&ClientPacket::RestartMatch).await;
        guest
            .expect("guest restart rejected", |p| {
                matches!(p, ServerPacket::Error { fatal: false, message } if message.contains("host"))
            })
            .await;

        // Host restarts match: clears bot_poses/ready while keeping ai_bots=2 & ai_difficulty=2.
        host.send(&ClientPacket::RestartMatch).await;
        guest
            .expect("match_restarted broadcast", |p| {
                matches!(
                    p,
                    ServerPacket::MatchRestarted { by_peer_id, arena, mode, .. }
                        if *by_peer_id == host_id && arena == "m10" && mode == "killfest"
                )
            })
            .await;

        {
            let rooms = hub.rooms.read().await;
            let active = &rooms[&room.room];
            assert_eq!(active.ai_bots, 2);
            assert_eq!(active.ai_difficulty, 2);
            assert!(active.bot_poses.is_empty());
            assert!(active.broken_props.is_empty());
            assert!(active.active_hazards.is_empty());
            assert!(active.peers.values().all(|p| !p.ready));
        }

        server.abort();
    }

    #[tokio::test]
    async fn wave60_mp_prop_broken_late_join_and_rematch_restore() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"Bridge Sync Room","arena":"t09","mode":"killfest","max_players":4}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut host = Client::connect(addr).await;
        let (_host_id, _) = join(&mut host, &room.room, "killfest", "Host").await;
        let mut peer = Client::connect(addr).await;
        let (_peer_id, _) = join(&mut peer, &room.room, "killfest", "Peer").await;

        // Host breaks bridge span prop 42; peer receives broadcast once even if repeated.
        let break_pkt = ClientPacket::BreakProp {
            prop_id: 42,
            velocity: [0.0, 4.0, 12.0],
            ram: Some(0.25),
        };
        host.send(&break_pkt).await;
        host.send(&break_pkt).await;
        peer.expect("bridge prop_broken relayed", |p| {
            matches!(p, ServerPacket::PropBroken { prop_id: 42, ram: Some(r), .. } if *r == 0.25)
        })
        .await;

        // Two players each crack a window; whoever comes later sees it cracked by both.
        host.send(&ClientPacket::HurtProps {
            props: vec![(43, 60.0), (42, 5.0), (44, f32::MAX)],
        })
        .await;
        peer.expect(
            "the host's share",
            |p| matches!(p, ServerPacket::PropsHurt { props } if props == &[(43, 60.0)]),
        )
        .await;
        peer.send(&ClientPacket::HurtProps {
            props: vec![(43, 30.0)],
        })
        .await;
        host.expect(
            "the peer's share",
            |p| matches!(p, ServerPacket::PropsHurt { props } if props == &[(43, 30.0)]),
        )
        .await;

        // Late joiner gets prop 42 in Welcome.broken_props.
        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "killfest", "LateJoiner"))
            .await;
        match late
            .expect("late joiner welcome", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome {
                broken_props,
                hurt_props,
                ..
            }) => {
                assert_eq!(broken_props, vec![42]);
                assert_eq!(hurt_props, vec![(43, 90.0)]);
            }
            other => panic!("unexpected welcome: {other:?}"),
        }

        // Host rematch clears broken_props so a new joiner sees an intact bridge again.
        host.send(&ClientPacket::RestartMatch).await;
        late.expect("match_restarted received", |p| {
            matches!(p, ServerPacket::MatchRestarted { .. })
        })
        .await;

        let mut fresh = Client::connect(addr).await;
        fresh
            .send(&join_packet(&room.room, "killfest", "FreshJoiner"))
            .await;
        match fresh
            .expect("fresh joiner welcome after rematch", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { broken_props, .. }) => {
                assert!(broken_props.is_empty());
            }
            other => panic!("unexpected welcome after rematch: {other:?}"),
        }

        server.abort();
    }

    #[tokio::test]
    async fn wave65_siren_flag_bit3_relayed_to_peers_and_late_joiners() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"Siren Sync Room","arena":"m10","mode":"killfest","max_players":4}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut cop = Client::connect(addr).await;
        let (cop_id, _) = join(&mut cop, &room.room, "killfest", "Officer").await;
        let mut peer = Client::connect(addr).await;
        let (_peer_id, _) = join(&mut peer, &room.room, "killfest", "Driver").await;

        let mut pkt = valid_state_packet();
        if let ClientPacket::State { flags, .. } = &mut pkt {
            *flags = 2 | 8; // headlights + siren bit 3
        }
        cop.send(&pkt).await;

        peer.expect("peer receives siren bit 3", |p| {
            matches!(p, ServerPacket::PeerState { peer, .. } if peer.peer_id == cop_id && (peer.flags & 8) != 0 && (peer.flags & 2) != 0)
        })
        .await;

        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "killfest", "LateCop"))
            .await;
        match late
            .expect("late joiner welcome includes siren bit 3", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { peers, .. }) => {
                let officer = peers.iter().find(|p| p.peer_id == cop_id).unwrap();
                assert_eq!(officer.flags, 10);
            }
            other => panic!("unexpected welcome: {other:?}"),
        }

        server.abort();
    }

    #[tokio::test]
    async fn wave67_same_tick_salvo_prop_breaks_and_late_join_snapshot() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"Salvo Collapse Room","arena":"t09","mode":"killfest","max_players":4}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut p1 = Client::connect(addr).await;
        let (_p1_id, _) = join(&mut p1, &room.room, "killfest", "P1").await;
        let mut p2 = Client::connect(addr).await;
        let (_p2_id, _) = join(&mut p2, &room.room, "killfest", "P2").await;

        // Burst overlapping/adjacent bridge span breaks from both peers back-to-back, including
        // duplicate prop 101 to verify server deduplication & complete late-join snapshots.
        p1.send(&ClientPacket::BreakProp {
            prop_id: 101,
            velocity: [1.0, 2.0, 3.0],
            ram: None,
        })
        .await;
        p2.send(&ClientPacket::BreakProp {
            prop_id: 102,
            velocity: [4.0, 5.0, 6.0],
            ram: None,
        })
        .await;
        p2.send(&ClientPacket::BreakProp {
            prop_id: 101,
            velocity: [9.0, 9.0, 9.0],
            ram: None,
        })
        .await;
        p1.send(&ClientPacket::BreakProp {
            prop_id: 103,
            velocity: [0.0, 3.0, 0.0],
            ram: None,
        })
        .await;

        p2.expect("final salvo break 103 relayed", |p| {
            matches!(p, ServerPacket::PropBroken { prop_id: 103, .. })
        })
        .await;

        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "killfest", "LateSalvo"))
            .await;
        match late
            .expect(
                "late joiner welcome carries deduplicated salvo snapshot",
                |p| matches!(p, ServerPacket::Welcome { .. }),
            )
            .await
            .pop()
        {
            Some(ServerPacket::Welcome {
                mut broken_props, ..
            }) => {
                broken_props.sort_unstable();
                assert_eq!(broken_props, vec![101, 102, 103]);
            }
            other => panic!("unexpected welcome: {other:?}"),
        }

        // Rematch clears the entire salvo snapshot cleanly.
        p1.send(&ClientPacket::RestartMatch).await;
        late.expect("rematch broadcast", |p| {
            matches!(p, ServerPacket::MatchRestarted { .. })
        })
        .await;
        let mut after = Client::connect(addr).await;
        after
            .send(&join_packet(&room.room, "killfest", "AfterRematch"))
            .await;
        match after
            .expect("post-rematch welcome has empty broken_props", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { broken_props, .. }) => {
                assert!(broken_props.is_empty());
            }
            other => panic!("unexpected welcome after rematch: {other:?}"),
        }

        server.abort();
    }

    #[tokio::test]
    async fn wave274_a_started_match_is_closed_and_the_setup_can_change() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"Closed","arena":"m10","mode":"killfest","max_players":4,"sync_launch":true}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap().room;
        let (addr, server) = serve(hub.clone()).await;
        let mut host = Client::connect(addr).await;
        join(&mut host, &room, "killfest", "Host").await;
        let mut guest = Client::connect(addr).await;
        guest.send(&join_packet(&room, "killfest", "Guest")).await;
        let welcome = |p: &ServerPacket| matches!(p, ServerPacket::Welcome { .. });
        let token = match guest.expect("welcome", welcome).await.pop() {
            Some(ServerPacket::Welcome { mod_token, .. }) => mod_token,
            other => panic!("{other:?}"),
        };
        host.send(&ClientPacket::SetReady { ready: true }).await;
        guest.send(&ClientPacket::SetReady { ready: true }).await;
        host.expect(
            "both ready",
            |p| matches!(p, ServerPacket::PeerReadyChanged { peer_id, .. } if *peer_id > 2),
        )
        .await;
        host.send(&ClientPacket::LaunchMatch).await;
        let launched = |p: &ServerPacket| matches!(p, ServerPacket::MatchLaunched { .. });
        guest.expect("launch", launched).await;

        // Nobody new gets in, but a dropped player comes back into the running match.
        let refused = |p: &ServerPacket| matches!(p, ServerPacket::Error { fatal: true, .. });
        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room, "killfest", "Late")).await;
        late.expect("refusal", refused).await;
        drop(guest);
        let mut again = Client::connect(addr).await;
        let mut back = join_packet(&room, "killfest", "Guest");
        if let ClientPacket::Join { resume, .. } = &mut back {
            *resume = Some(token);
        }
        again.send(&back).await;
        again
            .expect("return", |p| {
                matches!(p, ServerPacket::Welcome { launched: true, .. })
            })
            .await;

        // A new setup reaches everybody and opens the room again.
        host.send(
            &serde_json::from_str(
                r#"{"type":"set_match","arena":"m10","mode":"killfest","setup":{"max_players":6,
                "time_limit_min":25,"condition_limit":9,"potato_timer_sec":1,"max_value":50000,
                "max_weight_class":"","host_flags":["no_mortars"],"auto_respawn":true}}"#,
            )
            .unwrap(),
        )
        .await;
        again
            .expect("new setup", |p| {
                matches!(p, ServerPacket::MatchChanged { setup: Some(s), restrict_flags, .. }
                    if s.time_limit_min == 25 && s.potato_timer_sec == 15 && s.max_players == 6
                        && s.auto_respawn && restrict_flags == &["no_mortars"])
            })
            .await;
        assert!(
            hub.rooms.read().await[&room]
                .peers
                .values()
                .all(|p| !p.ready)
        );
        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room, "killfest", "Late")).await;
        let late_id = match late.expect("open again", welcome).await.pop() {
            Some(ServerPacket::Welcome { peer_id, .. }) => peer_id,
            other => panic!("{other:?}"),
        };
        let kick = ClientPacket::KickPeer {
            target_peer_id: late_id,
        };
        host.send(&kick).await;
        let gone = |p: &ServerPacket| matches!(p, ServerPacket::PeerLeft { .. });
        again.expect("kicked", gone).await;
        host.send(&ClientPacket::SetReady { ready: true }).await;
        let ready = |p: &ServerPacket| matches!(p, ServerPacket::PeerReadyChanged { .. });
        again.expect("handled after the kick", ready).await;
        let rooms = hub.rooms.read().await;
        assert!(rooms[&room].departed.iter().all(|d| d.1 != late_id));
        drop(rooms);
        server.abort();
    }

    #[tokio::test]
    async fn wave74_mp_race_restart_and_mode_switch_host_flow() {
        let hub = MpHub::new();
        let req = serde_json::from_str(
            r#"{"name":"A01 Race Host Flow","arena":"a01","mode":"race","max_players":4,"condition_limit":3}"#,
        )
        .unwrap();
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut host = Client::connect(addr).await;
        let (_host_id, _) = join(&mut host, &room.room, "race", "RaceHost").await;
        let mut guest = Client::connect(addr).await;
        let (_guest_id, _) = join(&mut guest, &room.room, "race", "RaceGuest").await;

        // 1) Host restarts the a01 Race match -> guest receives MatchRestarted on a01/race.
        host.send(&ClientPacket::RestartMatch).await;
        guest
            .expect("guest receives a01 race restart", |p| {
                matches!(
                    p,
                    ServerPacket::MatchRestarted { arena, mode, .. }
                        if arena == "a01" && mode == "race"
                )
            })
            .await;

        // 2) Host switches a01 from Race to KillFest -> guest & late joiner both see killfest.
        host.send(&ClientPacket::SetMatch {
            arena: "a01".to_string(),
            mode: "killfest".to_string(),
            team_count: Some(0),
            ai_bots: 0,
            ai_difficulty: 1,
            sync_launch: None,
            custom_bots: None,
            setup: None,
        })
        .await;
        guest
            .expect("guest receives switch from race to killfest", |p| {
                matches!(
                    p,
                    ServerPacket::MatchChanged { arena, mode, .. }
                        if arena == "a01" && mode == "killfest"
                )
            })
            .await;

        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "race", "LateRacer"))
            .await;
        match late
            .expect("late joiner welcome reflects updated killfest mode", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { arena, mode, .. }) => {
                assert_eq!(arena, "a01");
                assert_eq!(mode, "killfest");
            }
            other => panic!("unexpected welcome: {other:?}"),
        }

        // 3) Host switches back to Race and launches -> guest & late joiner launch into a01/race.
        host.send(&ClientPacket::SetMatch {
            arena: "a01".to_string(),
            mode: "race".to_string(),
            team_count: Some(0),
            ai_bots: 0,
            ai_difficulty: 1,
            sync_launch: None,
            custom_bots: None,
            setup: None,
        })
        .await;
        guest
            .expect("guest receives switch back to race", |p| {
                matches!(
                    p,
                    ServerPacket::MatchChanged { arena, mode, .. }
                        if arena == "a01" && mode == "race"
                )
            })
            .await;

        host.send(&ClientPacket::LaunchMatch).await;
        late.expect("late joiner receives race MatchLaunched", |p| {
            matches!(
                p,
                ServerPacket::MatchLaunched { arena, mode, .. }
                    if arena == "a01" && mode == "race"
            )
        })
        .await;

        server.abort();
    }

    #[tokio::test]
    async fn wave86_custom_to_stock_state_clears_stored_vdf_and_notifies_peers_and_late_joiners() {
        let hub = MpHub::new();
        let req = CreateRoomRequest {
            name: "Wave86 Stock Switch".to_string(),
            description: String::new(),
            password: String::new(),
            arena: "m02".to_string(),
            mode: "killfest".to_string(),
            max_players: 4,
            ai_bots: 0,
            ai_difficulty: 1,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            potato_timer_sec: 60,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: Vec::new(),
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
            host: "Host".to_string(),
        };
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let custom_vdf =
            "Vehicle_Object\nVehicle_Data {\n\tChassis = colightn.cdf\n\tPaint = lit02.tga\n}"
                .to_string();

        let mut host = Client::connect(addr).await;
        host.send(&ClientPacket::Join {
            room: room.room.clone(),
            room_name: None,
            description: None,
            password: None,
            max_players: None,
            name: "GrantHost".to_string(),
            arena: "m02".to_string(),
            mode: "killfest".to_string(),
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: Some(custom_vdf.clone()),
            paint: Some("lit02.tga".to_string()),
            client_version: None,
            resume: None,
        })
        .await;
        let host_id = match host
            .expect("host welcome", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { peer_id, .. }) => peer_id,
            other => panic!("unexpected host welcome: {other:?}"),
        };

        let mut guest = Client::connect(addr).await;
        let (_guest_id, _) = join(&mut guest, &room.room, "killfest", "Guest").await;

        // Host explicitly switches from custom Lightning (lit02.tga) to stock Bus.
        host.send(&ClientPacket::State {
            bots: Vec::new(),
            pos: [2040.0, 20.0, 2040.0],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [0.0, 0.0, 0.0],
            destroyed: false,
            vehicle: Some("busstock.vdf".to_string()),
            custom_vdf: Some(String::new()),
            paint: Some(String::new()),
            on_foot: false,
            ped_pos: [2040.0, 20.0, 2040.0],
            ped_yaw: 0.0,
            ped_vel: [0.0, 0.0, 0.0],
            ped_grounded: true,
            ping_ms: 10,
            steer: 0.0,
            flags: 0,
            wheel_blown: 0,
            ped_anim: 0,
            ext: ExtendedPeerState::default(),
        })
        .await;

        guest
            .expect(
                "guest receives explicit empty custom_vdf sentinel on stock switch",
                |p| {
                    matches!(
                        p,
                        ServerPacket::PeerState { peer, .. }
                            if peer.peer_id == host_id
                                && peer.vehicle == "busstock.vdf"
                                && peer.custom_vdf.as_deref() == Some("")
                                && peer.paint.is_none()
                    )
                },
            )
            .await;

        // A late joiner must see Host in busstock.vdf with NO stale custom_vdf or lit02.tga paint.
        let mut late = Client::connect(addr).await;
        late.send(&join_packet(&room.room, "killfest", "LateJoiner"))
            .await;
        match late
            .expect("late joiner welcome", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop()
        {
            Some(ServerPacket::Welcome { peers, .. }) => {
                let h = peers
                    .iter()
                    .find(|p| p.peer_id == host_id)
                    .expect("host in late welcome");
                assert_eq!(h.vehicle, "busstock.vdf");
                assert_eq!(
                    h.custom_vdf, None,
                    "stale custom_vdf must be cleared on server"
                );
                assert_eq!(
                    h.paint, None,
                    "stale lit02.tga paint must be cleared on server"
                );
            }
            other => panic!("unexpected late welcome: {other:?}"),
        }

        server.abort();
    }

    #[tokio::test]
    async fn a_lost_player_is_announced_as_the_same_one_and_the_old_line_is_closed() {
        let hub = MpHub::new();
        let (addr, server) = serve(hub.clone()).await;
        const ROOM: &str = "official-circle-trout";
        let mut watcher = Client::connect(addr).await;
        join(&mut watcher, ROOM, "ctt", "Watcher").await;
        let mut line = Client::connect(addr).await;
        line.send(&join_packet(ROOM, "ctt", "Lost")).await;
        let welcome = line
            .expect("welcome", |p| matches!(p, ServerPacket::Welcome { .. }))
            .await
            .pop();
        let Some(ServerPacket::Welcome {
            peer_id: old,
            team,
            mod_token,
            ..
        }) = welcome
        else {
            panic!("no welcome");
        };

        // The old line is still open: the server has not noticed yet.
        let mut again = Client::connect(addr).await;
        let mut packet = join_packet(ROOM, "ctt", "Lost");
        if let ClientPacket::Join { resume, .. } = &mut packet {
            *resume = Some(mod_token);
        }
        again.send(&packet).await;
        watcher
            .expect(
                "the old one leaves",
                |p| matches!(p, ServerPacket::PeerLeft { peer_id } if *peer_id == old),
            )
            .await;
        let joined = watcher
            .expect("the same player", |p| {
                matches!(p, ServerPacket::PeerJoined { .. })
            })
            .await
            .pop();
        let Some(ServerPacket::PeerJoined { peer, resumes }) = joined else {
            panic!("nobody joined");
        };
        assert_eq!((resumes, peer.team), (Some(old), team));
        assert_ne!(peer.peer_id, old);

        // A made-up token gives nothing.
        let mut stranger = Client::connect(addr).await;
        let mut packet = join_packet(ROOM, "ctt", "Stranger");
        if let ClientPacket::Join { resume, .. } = &mut packet {
            *resume = Some("i82m_1_0".to_string());
        }
        stranger.send(&packet).await;
        let joined = watcher
            .expect(
                "a stranger",
                |p| matches!(p, ServerPacket::PeerJoined { peer, .. } if peer.name == "Stranger"),
            )
            .await
            .pop();
        assert!(matches!(
            joined,
            Some(ServerPacket::PeerJoined { resumes: None, .. })
        ));
        server.abort();
    }

    #[tokio::test]
    async fn wave88_peer_pose_carries_monotonic_conn_gen_across_rejoins() {
        let hub = MpHub::new();
        let req = CreateRoomRequest {
            name: "Wave88 ConnGen".to_string(),
            description: String::new(),
            password: String::new(),
            arena: "m02".to_string(),
            mode: "killfest".to_string(),
            max_players: 4,
            ai_bots: 0,
            ai_difficulty: 1,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            potato_timer_sec: 60,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: Vec::new(),
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
            host: "Observer".to_string(),
        };
        let room = hub.create_room(req).await.unwrap();
        let (addr, server) = serve(hub.clone()).await;

        let mut obs = Client::connect(addr).await;
        let (_obs_id, _) = join(&mut obs, &room.room, "killfest", "Observer").await;

        // First join of DriverA gets conn_gen g1.
        let mut p1 = Client::connect(addr).await;
        let (id1, _) = join(&mut p1, &room.room, "killfest", "DriverA").await;
        let g1 = match obs
            .expect(
                "observer sees first join conn_gen",
                |p| matches!(p, ServerPacket::PeerJoined { peer, .. } if peer.peer_id == id1),
            )
            .await
            .pop()
        {
            Some(ServerPacket::PeerJoined { peer, .. }) => peer.conn_gen,
            other => panic!("unexpected packet: {other:?}"),
        };
        assert!(g1 > 0, "conn_gen must be non-zero");

        // Disconnect DriverA, force next_peer_id back so the same peer_id is reused on rejoin.
        drop(p1);
        obs.expect(
            "observer sees peer left",
            |p| matches!(p, ServerPacket::PeerLeft { peer_id } if *peer_id == id1),
        )
        .await;
        hub.next_peer_id.store(id1, Ordering::Relaxed);

        let mut p2 = Client::connect(addr).await;
        let (id2, _) = join(&mut p2, &room.room, "killfest", "DriverA").await;
        assert_eq!(id2, id1, "rejoined client reuses same peer_id");
        let g2 = match obs
            .expect(
                "observer sees second join conn_gen",
                |p| matches!(p, ServerPacket::PeerJoined { peer, .. } if peer.peer_id == id2),
            )
            .await
            .pop()
        {
            Some(ServerPacket::PeerJoined { peer, .. }) => peer.conn_gen,
            other => panic!("unexpected packet: {other:?}"),
        };
        assert!(
            g2 > g1,
            "rejoin with same peer_id must receive strictly higher conn_gen: g1={g1}, g2={g2}"
        );

        server.abort();
    }

    #[tokio::test]
    async fn wave142_whisper_chat_is_private_to_sender_and_recipient() {
        let hub = MpHub::new();
        let room = hub
            .create_room(CreateRoomRequest {
                name: "Whisper Test".to_string(),
                description: String::new(),
                password: String::new(),
                arena: "m10".to_string(),
                mode: "killfest".to_string(),
                max_players: 8,
                ai_bots: 0,
                ai_difficulty: 1,
                time_limit_min: 0,
                condition_limit: 0,
                team_count: 0,
                potato_timer_sec: 30,
                max_value: 0,
                max_weight_class: String::new(),
                restrict_flags: Vec::new(),
                auto_respawn: false,
                sync_launch: false,
                custom_bots: Vec::new(),
                host: "Alice".to_string(),
            })
            .await
            .expect("create room");
        let (addr, server) = serve(hub.clone()).await;

        let mut alice = Client::connect(addr).await;
        let (_, _) = join(&mut alice, &room.room, "killfest", "Alice").await;
        let mut bob = Client::connect(addr).await;
        let (_, _) = join(&mut bob, &room.room, "killfest", "Bob").await;
        let mut eve = Client::connect(addr).await;
        let (_, _) = join(&mut eve, &room.room, "killfest", "Eve").await;

        alice
            .send(&ClientPacket::Chat {
                text: "secret rendezvous".to_string(),
                channel: Some("whisper".to_string()),
                target_peer_id: None,
                target_name: Some("Bob".to_string()),
            })
            .await;

        let is_secret = |p: &ServerPacket| {
            matches!(
                p,
                ServerPacket::Chat {
                    from,
                    text,
                    channel,
                    to: Some(to_name),
                    ..
                } if from == "Alice" && text == "secret rendezvous" && channel == "whisper" && to_name == "Bob"
            )
        };
        alice.expect("alice sees own whisper echo", is_secret).await;
        bob.expect("bob receives private whisper", is_secret).await;

        // Eve sends a public sentinel so we confirm Eve never saw the private whisper before it.
        alice
            .send(&ClientPacket::Chat {
                text: "public hello".to_string(),
                channel: Some("all".to_string()),
                target_peer_id: None,
                target_name: None,
            })
            .await;
        let eve_pkts = eve
            .expect(
                "eve sees public chat only",
                |p| matches!(p, ServerPacket::Chat { text, .. } if text == "public hello"),
            )
            .await;
        assert!(
            !eve_pkts.iter().any(is_secret),
            "eavesdropper Eve must never receive Alice->Bob private whisper"
        );

        server.abort();
    }

    #[tokio::test]
    async fn wave150_extended_state_sync_launch_custom_bots_and_version_check() {
        let hub = MpHub::new();
        let summary = hub
            .create_room(CreateRoomRequest {
                name: "Sync Match".to_string(),
                description: "M4+M5 test".to_string(),
                password: String::new(),
                arena: "m10".to_string(),
                mode: "killfest".to_string(),
                max_players: 4,
                ai_bots: 0,
                ai_difficulty: 2,
                time_limit_min: 10,
                condition_limit: 5,
                team_count: 0,
                potato_timer_sec: 30,
                max_value: 0,
                max_weight_class: String::new(),
                restrict_flags: Vec::new(),
                auto_respawn: false,
                sync_launch: true,
                custom_bots: vec![MpBotSpec {
                    name: "Night Writer".to_string(),
                    vdf_file: "litstock.vdf".to_string(),
                    team: 1,
                    aggression: 4,
                }],
                host: "Host".to_string(),
            })
            .await
            .expect("create sync room");
        assert!(summary.sync_launch);
        assert_eq!(summary.ai_bots, 1);

        // Legacy State JSON without NM2 fields deserializes cleanly.
        let legacy: ClientPacket = serde_json::from_str(
            r#"{"type":"state","pos":[1,2,3],"rot":[0,0,0,1],"vel":[0,0,0],"destroyed":false}"#,
        )
        .expect("legacy state");
        match legacy {
            ClientPacket::State { ext, .. } => assert_eq!(ext, ExtendedPeerState::default()),
            other => panic!("unexpected: {other:?}"),
        }

        // NM2 extended state fields round-trip flat on the wire.
        let extended: ClientPacket = serde_json::from_str(
            r#"{"type":"state","pos":[1,2,3],"rot":[0,0,0,1],"vel":[5,0,0],"destroyed":false,"health":75.5,"armor":40.0,"engine_running":false,"turret_yaw":1.25,"ang_vel":[0,0.5,0],"selected_weapon":2}"#,
        )
        .expect("extended state");
        match extended {
            ClientPacket::State { ext, .. } => {
                assert_eq!(ext.health, Some(75.5));
                assert_eq!(ext.armor, Some(40.0));
                assert_eq!(ext.engine_running, Some(false));
                assert_eq!(ext.turret_yaw, Some(1.25));
                assert_eq!(ext.ang_vel, Some([0.0, 0.5, 0.0]));
                assert_eq!(ext.selected_weapon, Some(2));
            }
            other => panic!("unexpected: {other:?}"),
        }

        let app = axum::Router::new().route(
            "/ws",
            axum::routing::get({
                let h = hub.clone();
                move |ws: WebSocketUpgrade| async move {
                    ws.on_upgrade(move |s| async move { h.handle_socket(s).await })
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

        // M6: mismatched client_version is rejected with retail simtext #115 wording.
        let mut bad = Client::connect(addr).await;
        bad.send(&ClientPacket::Join {
            room: summary.room.clone(),
            room_name: None,
            description: None,
            password: None,
            max_players: None,
            name: "BadVer".to_string(),
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: None,
            paint: None,
            client_version: Some("open82-0.0.1".to_string()),
            resume: None,
        })
        .await;
        let err = bad
            .expect("version mismatch error", |p| {
                matches!(p, ServerPacket::Error { fatal: true, .. })
            })
            .await
            .pop();
        match err {
            Some(ServerPacket::Error { message, .. }) => {
                assert_eq!(
                    message,
                    "You do not have the same version of I82 as the host!"
                );
            }
            other => panic!("unexpected: {other:?}"),
        }

        // M5: Synchronize Launch waits for the other players, not for the host who launches.
        let mut host = Client::connect(addr).await;
        host.send(&ClientPacket::Join {
            room: summary.room.clone(),
            room_name: None,
            description: None,
            password: None,
            max_players: None,
            name: "Host".to_string(),
            arena: "m10".to_string(),
            mode: "killfest".to_string(),
            vehicle: "litstock.vdf".to_string(),
            custom_vdf: None,
            paint: None,
            client_version: Some(MP_PROTOCOL_VERSION.to_string()),
            resume: None,
        })
        .await;
        let w = host
            .expect("host welcome", |p| {
                matches!(p, ServerPacket::Welcome { .. })
            })
            .await
            .pop();
        match w {
            Some(ServerPacket::Welcome {
                sync_launch,
                custom_bots,
                ..
            }) => {
                assert!(sync_launch);
                assert_eq!(custom_bots.len(), 1);
                assert_eq!(custom_bots[0].aggression, 4);
            }
            other => panic!("unexpected: {other:?}"),
        }

        // Launching counts as the host's own Ready; wave294 tests the hold for others.
        host.send(&ClientPacket::LaunchMatch).await;
        host.expect("launched", |p| {
            matches!(p, ServerPacket::MatchLaunched { .. })
        })
        .await;

        server.abort();
    }

    #[test]
    fn wave179_weight_class_normalization_includes_motorcycle_and_retail_order() {
        assert_eq!(normalize_weight_class("motorcycle"), "motorcycle");
        assert_eq!(normalize_weight_class("bike"), "motorcycle");
        assert_eq!(normalize_weight_class("small"), "light");
        assert_eq!(normalize_weight_class("large"), "heavy");
        assert_eq!(normalize_weight_class("other"), "bus");
        assert!(weight_class_rank("motorcycle") < weight_class_rank("light"));
        assert!(weight_class_rank("light") < weight_class_rank("medium"));
        assert!(weight_class_rank("medium") < weight_class_rank("heavy"));
        assert!(weight_class_rank("heavy") < weight_class_rank("bus"));
    }

    #[tokio::test]
    async fn idle_empty_rooms_expire_after_two_minutes_without_touching_persistent_or_occupied() {
        let hub = MpHub::new();
        let t0 = Instant::now();
        let make_req = |name: &str| CreateRoomRequest {
            name: name.to_string(),
            description: String::new(),
            host: "Host".to_string(),
            arena: "m10".to_string(),
            mode: "ctt".to_string(),
            password: String::new(),
            max_players: 8,
            ai_bots: 0,
            ai_difficulty: 1,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            potato_timer_sec: 25,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: Vec::new(),
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
        };

        let idle = hub.create_room_at(make_req("Idle Room"), t0).await.unwrap();
        let occupied = hub
            .create_room_at(make_req("Occupied Room"), t0)
            .await
            .unwrap();
        {
            let mut rooms = hub.rooms.write().await;
            let r = rooms.get_mut(&occupied.room).unwrap();
            r.peers.insert(
                42,
                PeerPose {
                    peer_id: 42,
                    name: "Driver".to_string(),
                    team: 0,
                    vehicle: "litstock.vdf".to_string(),
                    custom_vdf: None,
                    paint: None,
                    pos: [0.0; 3],
                    rot: [0.0, 0.0, 0.0, 1.0],
                    vel: [0.0; 3],
                    destroyed: false,
                    on_foot: false,
                    ped_pos: [0.0; 3],
                    ped_yaw: 0.0,
                    ped_vel: [0.0; 3],
                    ped_grounded: true,
                    ping_ms: 0,
                    ready: false,
                    steer: 0.0,
                    flags: 0,
                    wheel_blown: 0,
                    ped_anim: 0,
                    conn_gen: 1,
                    ext: ExtendedPeerState::default(),
                },
            );
            r.empty_since = None;
        }

        // Before 2 minutes, the unjoined room stays listed.
        let before = hub.list_rooms_at(t0 + Duration::from_secs(119)).await;
        assert!(before.iter().any(|r| r.room == idle.room));
        assert!(before.iter().any(|r| r.room == occupied.room));

        // At 2 minutes, the idle non-persistent room is dropped; persistent and occupied stay.
        let after = hub.list_rooms_at(t0 + Duration::from_secs(120)).await;
        assert!(!after.iter().any(|r| r.room == idle.room));
        assert!(after.iter().any(|r| r.room == occupied.room));
        assert_eq!(after.iter().filter(|r| r.persistent).count(), 3);
    }

    #[tokio::test]
    async fn create_room_reaps_idle_rooms_to_prevent_64_room_lockout() {
        let hub = MpHub::new();
        let t0 = Instant::now();
        let make_req = |i: usize| CreateRoomRequest {
            name: format!("Spam Room {i}"),
            description: String::new(),
            host: "Spammer".to_string(),
            arena: "m10".to_string(),
            mode: "ctt".to_string(),
            password: String::new(),
            max_players: 8,
            ai_bots: 0,
            ai_difficulty: 1,
            time_limit_min: 0,
            condition_limit: 0,
            team_count: 0,
            potato_timer_sec: 25,
            max_value: 0,
            max_weight_class: String::new(),
            restrict_flags: Vec::new(),
            auto_respawn: false,
            sync_launch: false,
            custom_bots: Vec::new(),
        };

        // 3 persistent official rooms + 61 created rooms hits the 64-room cap.
        for i in 0..61 {
            hub.create_room_at(make_req(i), t0)
                .await
                .expect("should fill up to 64 rooms");
        }
        assert!(hub.create_room_at(make_req(61), t0).await.is_err());

        // Once the 61 unjoined rooms age past 2 minutes, create_room reaps them lazily.
        let fresh = hub
            .create_room_at(make_req(62), t0 + Duration::from_secs(120))
            .await
            .expect("expired idle rooms should free capacity");
        let rooms = hub.list_rooms_at(t0 + Duration::from_secs(120)).await;
        assert_eq!(rooms.len(), 4);
        assert!(rooms.iter().any(|r| r.room == fresh.room));
    }
}
