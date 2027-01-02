use std::path::PathBuf;

use bevy::prelude::*;
use i82_formats::ascii::WeatherKind;
use i82_render::I82RenderConfig;
use i82_render::realism::RealismOptions;
use i82_sim::CustomBotConfig;
use i82_sim::catalog::{ArenaInfo, GarageCatalog};
use i82_sim::modes::GameMode;

use crate::KeyBindings;
use crate::pad_map::PadMap;
use crate::shell::garage::{GarageEditorState, vehicles_with_lost};
use crate::shell::trip::{TripCar, TripGarage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellScreen {
    #[default]
    Main,
    Trip,
    Training,
    InstantAction,
    Multiplayer,
    HostMp,
    Garage,
    Chassis,
    Repaint,
    LostFeatures,
    Open82Extras,
    Options,
    Credits,
    MatchResult,
    Standings,
}

#[derive(Debug, Clone)]
pub struct LaunchSpec {
    pub level: String,
    pub mode: GameMode,
    pub is_mission: bool,
    pub vehicle_vdf: Option<String>,
    pub custom_vdf: Option<String>,
    pub solo_bots: Option<usize>,
    pub ai_skill: Option<u8>,
    pub time_limit_min: Option<u32>,
    pub condition_limit: Option<u32>,
    pub low_gravity: bool,
    pub land_mines: bool,
    pub weather: WeatherKind,
    pub custom_ai_roster: Option<Vec<CustomBotConfig>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaResultRow {
    pub player_name: String,
    pub vehicle_name: String,
    /// Column title and value, in the order shown.
    pub stats: Vec<(&'static str, String)>,
    pub sort_primary: i32,
    pub sort_secondary: i32,
    /// The team's number and points, in games with teams.
    pub team: Option<(i32, i32)>,
}

impl ArenaResultRow {
    pub fn ties_with(&self, other: &Self) -> bool {
        let key = |r: &Self| (r.team.map(|t| t.1), r.sort_primary, r.sort_secondary);
        key(self) == key(other)
    }

    /// How a team game went between these two; None for two of the same team.
    pub fn against(&self, other: &Self) -> Option<std::cmp::Ordering> {
        match (self.team, other.team) {
            (Some(a), Some(b)) => (a.0 != b.0).then(|| a.1.cmp(&b.1)),
            _ => Some(
                (self.sort_primary, self.sort_secondary)
                    .cmp(&(other.sort_primary, other.sort_secondary)),
            ),
        }
    }
}

#[derive(Debug, Clone)]
pub enum MatchResultSummary {
    Mission {
        level: String,
        succeeded: bool,
        quip: Option<String>,
        /// What the mission paid, when it counts for the trip.
        pay: Option<i64>,
        next_level: Option<&'static str>,
    },
    Arena {
        level: String,
        mode_label: String,
        banner: String,
        rows: Vec<ArenaResultRow>,
        is_mp: bool,
    },
}

pub fn next_campaign_mission(level: &str) -> Option<&'static str> {
    let low = level.trim().trim_end_matches(".msa").to_ascii_lowercase();
    if low == "a01" {
        return Some("a02");
    }
    let trip = i82_sim::catalog::TRIP_MISSIONS;
    for (i, &(code, _, _)) in trip.iter().enumerate() {
        if code.eq_ignore_ascii_case(&low) {
            return trip.get(i + 1).map(|t| t.0);
        }
    }
    None
}

/// Trip missions only; the training tapes are recorded in the same list.
pub fn trip_cleared(completed: &[String]) -> usize {
    i82_sim::catalog::TRIP_MISSIONS
        .iter()
        .filter(|m| completed.iter().any(|c| c.eq_ignore_ascii_case(m.0)))
        .count()
}

/// Where the trip stands after finishing `level`. Training tapes do not count, and replaying an
/// early mission does not move it back.
pub fn trip_place_after(current: Option<&str>, level: &str) -> Option<String> {
    let trip = i82_sim::catalog::TRIP_MISSIONS;
    let place = |code: &str| trip.iter().position(|m| m.0.eq_ignore_ascii_case(code));
    let current_place = current.and_then(place);
    let Some(done) = place(level.trim().trim_end_matches(".msa")) else {
        return current.map(str::to_string);
    };
    if current_place.is_some_and(|i| i > done) {
        return current.map(str::to_string);
    }
    // The last mission has nothing after it; an empty place would mean "not started".
    trip.get(done + 1).or(trip.last()).map(|m| m.0.to_string())
}

#[cfg(test)]
#[test]
fn wave245_trip_place_never_moves_back() {
    let after = |now, level| trip_place_after(now, level);
    assert_eq!(after(Some("t08"), "a01").as_deref(), Some("t08"));
    assert_eq!(after(Some("t08"), "t03").as_deref(), Some("t08"));
    assert_eq!(after(Some("t08"), "t08").as_deref(), Some("t09"));
    assert_eq!(after(None, "t01").as_deref(), Some("t03"));
    assert_eq!(after(Some("t25"), "t25").as_deref(), Some("t25"));
    assert_eq!(after(Some("t25"), "t01").as_deref(), Some("t25"));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TripSlotUse {
    Save,
    Load,
    /// Starting over, which uses no slot.
    New,
}

impl ShellState {
    pub fn trip_place(&self) -> String {
        self.last_trip_mission.clone().unwrap_or_else(|| {
            let level = self.active_level.to_ascii_lowercase();
            if level.starts_with('t') {
                level
            } else {
                "t01".to_string()
            }
        })
    }

    /// What using this slot would throw away, if anything.
    pub fn trip_slot_warning(&self, action: TripSlotUse, idx: usize) -> Option<String> {
        let has =
            |list: &[String], code: &String| list.iter().any(|m| m.eq_ignore_ascii_case(code));
        let kept = || {
            self.trip_save_slots
                .iter()
                .flatten()
                .any(|s| self.completed_missions.iter().all(|m| has(&s.completed, m)))
        };
        if action == TripSlotUse::New {
            let cleared = trip_cleared(&self.completed_missions);
            return (cleared > 0 && !kept()).then(|| {
                format!(
                    "Your progress ({}, {cleared}/17 cleared) is not in any slot. Press NEW TRIP again to drop it.",
                    self.trip_place().to_ascii_uppercase(),
                )
            });
        }
        let slot = self.trip_save_slots.get(idx)?.as_ref()?;
        match action {
            TripSlotUse::Save => (slot.mission != self.trip_place()
                || !slot.completed.iter().all(|m| has(&self.completed_missions, m)))
            .then(|| {
                format!(
                    "Slot {} holds {} ({}/17 cleared). Press SAVE again to replace it.",
                    idx + 1,
                    slot.mission.to_ascii_uppercase(),
                    trip_cleared(&slot.completed)
                )
            }),
            TripSlotUse::New => None,
            TripSlotUse::Load => (!kept()).then(|| {
                format!(
                    "Your progress ({}, {}/17 cleared) is not in any slot. Press LOAD again to drop it.",
                    self.trip_place().to_ascii_uppercase(),
                    trip_cleared(&self.completed_missions)
                )
            }),
        }
    }

    /// Takes over campaign progress that another browser tab stored since we last did.
    pub fn adopt_progress(&mut self, saved: ShellPersistedSettings) {
        self.completed_missions = saved.completed_missions;
        self.last_trip_mission = saved.last_trip_mission;
        self.trip_cash = saved.trip_cash;
        self.trip_car = saved.trip_car;
        self.trip_checkpoints = saved.trip_checkpoints;
        self.trip_save_slots = std::array::from_fn(|_| None);
        for (own, slot) in self.trip_save_slots.iter_mut().zip(saved.trip_save_slots) {
            *own = slot;
        }
        self.dirty = true;
    }
}

#[cfg(test)]
#[test]
fn wave247_slot_buttons_warn_before_losing_progress() {
    let mut shell = ShellState::new(
        true,
        "m10".into(),
        GameMode::KillFest,
        None,
        KeyBindings::default(),
    );
    shell.completed_missions = vec!["t01".into(), "t03".into()];
    shell.last_trip_mission = Some("t04".into());
    assert!(shell.trip_slot_warning(TripSlotUse::Save, 0).is_none());
    let slot = |mission: &str, done: &[&str]| {
        Some(TripSaveSlot {
            mission: mission.into(),
            completed: done.iter().map(|m| m.to_string()).collect(),
            ..Default::default()
        })
    };
    shell.trip_save_slots[0] = slot("t03", &["t01"]);
    assert!(shell.trip_slot_warning(TripSlotUse::Save, 0).is_some());
    assert!(shell.trip_slot_warning(TripSlotUse::Load, 0).is_some());
    shell.trip_save_slots[1] = slot("t04", &["t01", "t03"]);
    assert!(shell.trip_slot_warning(TripSlotUse::Save, 1).is_none());
    assert!(shell.trip_slot_warning(TripSlotUse::Load, 0).is_none());
    // Starting over only warns while the progress is nowhere else.
    assert!(shell.trip_slot_warning(TripSlotUse::New, 0).is_none());
    shell.trip_save_slots[1] = None;
    assert!(shell.trip_slot_warning(TripSlotUse::New, 0).is_some());
    shell.completed_missions = vec!["a01".into()];
    assert!(shell.trip_slot_warning(TripSlotUse::New, 0).is_none());
}

#[cfg(test)]
#[test]
fn wave321_the_picked_track_plays_only_in_the_menu() {
    let mut shell = ShellState::new(
        true,
        "m10".into(),
        GameMode::KillFest,
        None,
        KeyBindings::default(),
    );
    let level = (Some(5), true);
    assert_eq!(crate::music_with_menu(Some(&shell), level), level);
    shell.soundtrack = Some(7);
    assert_eq!(
        crate::music_with_menu(Some(&shell), level),
        (Some(7), false)
    );
    shell.open = false;
    assert_eq!(crate::music_with_menu(Some(&shell), level), level);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropdownId {
    IaArena,
    IaMode,
    IaVehicle,
    IaBots,
    IaSkill,
    IaTime,
    IaCondition,
    HostArena,
    HostMode,
    HostMaxPlayers,
    HostBots,
    HostSkill,
    HostWeight,
    HostBudget,
    HostTime,
    HostCondition,
    HostPotato,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFieldId {
    PlayerName,
    ServerUrl,
    HostRoomName,
    HostRoomDesc,
    HostPassword,
    JoinPassword,
    ChatInput,
    CheatCode,
    CarName,
    GameName,
}

/// The host types these in the original: $4,000-$80,000, 1-999 minutes and up to 300 seconds
/// (shell 0x10095d72, 0x100972e7).
pub const HOST_BUDGETS: [u32; 16] = [
    0, 4_000, 5_000, 6_000, 7_500, 10_000, 12_500, 15_000, 17_500, 20_000, 25_000, 30_000, 40_000,
    50_000, 60_000, 80_000,
];
/// The original's editor goes up to 999 in single steps (shell 0x1009cb30).
pub const SCORE_LIMITS: [u32; 16] = [0, 1, 2, 3, 5, 10, 15, 20, 25, 30, 40, 50, 75, 100, 250, 999];
pub const HOST_TIMES: [u32; 16] = [0, 1, 2, 3, 5, 10, 15, 20, 25, 30, 45, 60, 90, 120, 240, 999];
pub const HOST_POTATO_TIMES: [u32; 16] = [
    15, 30, 45, 60, 75, 90, 105, 120, 135, 150, 165, 180, 210, 240, 270, 300,
];

pub const WEIGHT_CLASS_LIMITS: &[(&str, &str)] = &[
    ("", "Any Class"),
    ("motorcycle", "Motorcycles"),
    ("small", "Small / Compact"),
    ("medium", "Medium / Mid-Size"),
    ("large", "Large / Full-Size"),
];

pub const LOST_AUDIO_PER_PAGE: usize = 7;

pub const RETAIL_RESTRICT_FLAGS: &[(&str, &str)] = &[
    ("no_weapons", "No Weapons"),
    ("no_specials", "No Specials"),
    ("no_droppers", "No Droppers"),
    ("no_mortars", "No Mortars"),
    ("no_shields", "No Shields"),
    ("no_armor", "No Armor"),
    ("no_bumpers", "No Bumpers"),
    ("no_missiles", "No Rockets/Missiles"),
    ("no_energy_weapons", "No Energy"),
    ("no_liquid_throwers", "No Liquid/Flame"),
    ("no_slug", "No Slug/MG"),
];

/// Room rule for the Lost Features low-gravity arenas. It travels with the
/// restriction flags, which the server already sends to every player.
pub const LOW_GRAVITY_FLAG: &str = "low_gravity";

/// The Lost Features weathers, with the room rule that carries each one.
pub const LOST_WEATHERS: &[(WeatherKind, &str, &str)] = &[
    (WeatherKind::None, "", "MAP DEFAULT"),
    (WeatherKind::Raining, "weather_rain", "RAIN"),
    (WeatherKind::Thunderstorm, "weather_storm", "THUNDERSTORM"),
    (WeatherKind::Snowing, "weather_snow", "SNOW"),
    (WeatherKind::Windy, "weather_wind", "WIND"),
    (WeatherKind::Bugs, "weather_bugs", "BUGS"),
];

pub fn lost_weather_index(flags: &[String]) -> usize {
    LOST_WEATHERS
        .iter()
        .position(|(_, flag, _)| flags.iter().any(|f| f == flag))
        .unwrap_or(0)
}

/// Rules that only exist while Lost Features are on.
pub fn is_lost_rule(flag: &str) -> bool {
    flag == LOW_GRAVITY_FLAG || flag.starts_with("weather_")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsPreset {
    Classic1999,
    EnhancedV4,
    PhotorealV5,
}

impl GraphicsPreset {
    pub fn from_config(cfg: &I82RenderConfig) -> Self {
        // Single extras on top of the 1999 look do not make it Enhanced.
        if cfg.realism.bits() != 0 && cfg.enhanced_lighting {
            Self::PhotorealV5
        } else if cfg.enhanced_lighting
            || cfg.texture_upscale_2x
            || cfg.raytraced_bake
            || cfg.mesh_subdivision
        {
            Self::EnhancedV4
        } else {
            Self::Classic1999
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Classic1999 => "Classic 1999 (1:1 Default)",
            Self::EnhancedV4 => "Enhanced Graphics v4",
            Self::PhotorealV5 => "Enhanced Graphics v5 (Photoreal)",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Classic1999 => "1999",
            Self::EnhancedV4 => "V4",
            Self::PhotorealV5 => "V5",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Classic1999 => Self::EnhancedV4,
            Self::EnhancedV4 => Self::PhotorealV5,
            Self::PhotorealV5 => Self::Classic1999,
        }
    }

    pub fn apply(self, cfg: &mut I82RenderConfig) {
        match self {
            Self::Classic1999 => {
                cfg.authentic_1999_fog = true;
                cfg.texture_upscale_2x = false;
                cfg.anisotropic_filtering = false;
                cfg.enhanced_lighting = false;
                cfg.raytraced_bake = false;
                cfg.mesh_subdivision = false;
                cfg.ultra_post_fx = false;
                cfg.realism = RealismOptions::default();
            }
            Self::EnhancedV4 => {
                cfg.authentic_1999_fog = false;
                cfg.texture_upscale_2x = true;
                cfg.anisotropic_filtering = true;
                cfg.enhanced_lighting = true;
                cfg.raytraced_bake = true;
                cfg.mesh_subdivision = true;
                cfg.ultra_post_fx = true;
                cfg.realism = RealismOptions::default();
            }
            Self::PhotorealV5 => {
                cfg.authentic_1999_fog = false;
                cfg.texture_upscale_2x = true;
                cfg.anisotropic_filtering = true;
                cfg.enhanced_lighting = true;
                cfg.raytraced_bake = true;
                cfg.mesh_subdivision = true;
                cfg.ultra_post_fx = true;
                cfg.realism = RealismOptions::photoreal();
            }
        }
    }
}

/// Cash is never paid online (0x10042092), so a Scored room could not be won.
pub const ONLINE_GAME_MODES: &[GameMode] = &[
    GameMode::KillFest,
    GameMode::CaptureTheTrout,
    GameMode::HotPotato,
    GameMode::Race,
];

pub const ALL_GAME_MODES: &[GameMode] = &[
    GameMode::KillFest,
    GameMode::CaptureTheTrout,
    GameMode::HotPotato,
    GameMode::Scored,
    GameMode::Race,
];

pub const STOCK_MP_ARENAS: &[(&str, &str)] = &[
    ("m10", "Circle of Death"),
    ("m05", "Vegas, Baby"),
    ("m03", "Mall Brawl"),
    ("m01", "Area 49 Brawl"),
    ("m02", "Country Club"),
    ("m04", "Urban Riverbed"),
    ("m06", "Circus Brawl"),
    ("m07", "Construction Site"),
    ("m08", "Rank's Pit"),
    ("m09", "Action Sewers"),
    ("m11", "3 the Hard Way"),
    ("m12", "Area 49 Surface"),
    ("m13", "On High"),
    ("m14", "Action Mall"),
    ("m15", "Action Construction"),
];

/// The name a level goes by in the menus; its file name if it has none.
pub fn level_title(code: &str) -> String {
    let story = i82_sim::catalog::TRIP_MISSIONS
        .iter()
        .chain(i82_sim::catalog::TRAINING_MISSIONS)
        .map(|m| (m.0, m.1));
    story
        .chain(STOCK_MP_ARENAS.iter().copied())
        .find(|(c, _)| c.eq_ignore_ascii_case(code))
        .map_or_else(|| code.to_ascii_uppercase(), |(_, name)| name.to_string())
}

pub const KEYBIND_LABELS: &[(&str, &str)] = &[
    ("accelerate", "Accelerate"),
    ("brake", "Brake / Reverse"),
    ("steer_left", "Steer Left"),
    ("steer_right", "Steer Right"),
    ("handbrake", "Handbrake"),
    ("fire", "Fire Weapon"),
    ("use_special", "Use Special"),
    ("cycle_weapon", "Next Weapon"),
    ("cycle_special", "Next Special"),
    ("group_weapons", "Group All Weapons"),
    ("target_enemy", "Target Enemy"),
    ("target_friendly", "Target Friendly"),
    ("handgun", "Fire Handgun"),
    ("horn", "Horn"),
    ("exit_enter", "Exit / Enter Vehicle"),
    ("map", "Toggle Radar Map"),
    ("start_engine", "Ignition On/Off"),
    ("headlights", "Headlights"),
    ("poetry", "Play Taurus Poetry"),
    ("respawn", "Respawn"),
    ("mute_audio", "Mute Audio"),
    ("ped_roll_left", "Ped Roll Left"),
    ("ped_roll_right", "Ped Roll Right"),
    ("hp1", "Weapon Slot 1"),
    ("hp2", "Weapon Slot 2"),
    ("hp3", "Weapon Slot 3"),
    ("hp4", "Weapon Slot 4"),
    ("hp5", "Weapon Slot 5"),
    ("hp6", "Weapon Slot 6"),
    ("sp1", "Special Slot 1"),
    ("sp2", "Special Slot 2"),
    ("sp3", "Special Slot 3"),
    ("sp4", "Special Slot 4"),
    ("sp5", "Special Slot 5"),
    ("view_interior", "Interior View"),
    ("view_chase", "Chase View"),
    ("view_target", "Target View"),
    ("view_cinematic", "Cinematic View"),
    ("look_left", "Look Left"),
    ("look_right", "Look Right"),
    ("look_back", "Look Back"),
    ("show_scores", "Scoreboard"),
    ("chat", "In-Game Chat"),
    ("team_chat", "Team Chat"),
    ("binoculars", "Binoculars (Lost Features)"),
    ("view_next", "View Next Car (Lost Features)"),
    ("view_last", "View Last Car (Lost Features)"),
    ("view_farther", "Chase View Farther (Lost Features)"),
    ("view_nearer", "Chase View Nearer (Lost Features)"),
    ("pause", "Pause"),
    ("slow_motion", "Slow Motion (Lost Features)"),
];

pub fn get_keybind(kb: &KeyBindings, id: &str) -> KeyCode {
    match id {
        "accelerate" => kb.accelerate,
        "brake" => kb.brake,
        "steer_left" => kb.steer_left,
        "steer_right" => kb.steer_right,
        "handbrake" => kb.handbrake,
        "fire" => kb.fire,
        "use_special" => kb.use_special,
        "cycle_weapon" => kb.cycle_weapon,
        "cycle_special" => kb.cycle_special,
        "group_weapons" => kb.group_weapons,
        "target_enemy" => kb.target_enemy,
        "target_friendly" => kb.target_friendly,
        "handgun" => kb.handgun,
        "horn" => kb.horn,
        "exit_enter" => kb.exit_enter,
        "map" => kb.map,
        "start_engine" => kb.start_engine,
        "headlights" => kb.headlights,
        "poetry" => kb.poetry,
        "respawn" => kb.respawn,
        "mute_audio" => kb.mute_audio,
        "ped_roll_left" => kb.ped_roll_left,
        "ped_roll_right" => kb.ped_roll_right,
        "hp1" => kb.hardpoints[0],
        "hp2" => kb.hardpoints[1],
        "hp3" => kb.hardpoints[2],
        "hp4" => kb.hardpoints[3],
        "hp5" => kb.hardpoints[4],
        "hp6" => kb.hardpoints[5],
        "sp1" => kb.specials[0],
        "sp2" => kb.specials[1],
        "sp3" => kb.specials[2],
        "sp4" => kb.specials[3],
        "sp5" => kb.specials[4],
        "view_interior" => kb.view_interior,
        "view_chase" => kb.view_chase,
        "view_target" => kb.view_target,
        "view_cinematic" => kb.view_cinematic,
        "look_left" => kb.look_left,
        "look_right" => kb.look_right,
        "look_back" => kb.look_back,
        "show_scores" => kb.show_scores,
        "chat" => kb.chat,
        "team_chat" => kb.team_chat,
        "binoculars" => kb.binoculars,
        "view_next" => kb.view_next,
        "view_last" => kb.view_last,
        "view_farther" => kb.view_farther,
        "view_nearer" => kb.view_nearer,
        "pause" => kb.pause,
        "slow_motion" => kb.slow_motion,
        _ => KeyCode::Unidentified(bevy::input::keyboard::NativeKeyCode::Unidentified),
    }
}

fn assign_keybind_raw(kb: &mut KeyBindings, id: &str, code: KeyCode) {
    match id {
        "accelerate" => kb.accelerate = code,
        "brake" => kb.brake = code,
        "steer_left" => kb.steer_left = code,
        "steer_right" => kb.steer_right = code,
        "handbrake" => kb.handbrake = code,
        "fire" => kb.fire = code,
        "use_special" => kb.use_special = code,
        "cycle_weapon" => kb.cycle_weapon = code,
        "cycle_special" => kb.cycle_special = code,
        "group_weapons" => kb.group_weapons = code,
        "target_enemy" => kb.target_enemy = code,
        "target_friendly" => kb.target_friendly = code,
        "handgun" => kb.handgun = code,
        "horn" => kb.horn = code,
        "exit_enter" => kb.exit_enter = code,
        "map" => kb.map = code,
        "start_engine" => kb.start_engine = code,
        "headlights" => kb.headlights = code,
        "poetry" => kb.poetry = code,
        "respawn" => kb.respawn = code,
        "mute_audio" => kb.mute_audio = code,
        "ped_roll_left" => kb.ped_roll_left = code,
        "ped_roll_right" => kb.ped_roll_right = code,
        "hp1" => kb.hardpoints[0] = code,
        "hp2" => kb.hardpoints[1] = code,
        "hp3" => kb.hardpoints[2] = code,
        "hp4" => kb.hardpoints[3] = code,
        "hp5" => kb.hardpoints[4] = code,
        "hp6" => kb.hardpoints[5] = code,
        "sp1" => kb.specials[0] = code,
        "sp2" => kb.specials[1] = code,
        "sp3" => kb.specials[2] = code,
        "sp4" => kb.specials[3] = code,
        "sp5" => kb.specials[4] = code,
        "view_interior" => kb.view_interior = code,
        "view_chase" => kb.view_chase = code,
        "view_target" => kb.view_target = code,
        "view_cinematic" => kb.view_cinematic = code,
        "look_left" => kb.look_left = code,
        "look_right" => kb.look_right = code,
        "look_back" => kb.look_back = code,
        "show_scores" => kb.show_scores = code,
        "chat" => kb.chat = code,
        "team_chat" => kb.team_chat = code,
        "binoculars" => kb.binoculars = code,
        "view_next" => kb.view_next = code,
        "view_last" => kb.view_last = code,
        "view_farther" => kb.view_farther = code,
        "view_nearer" => kb.view_nearer = code,
        "pause" => kb.pause = code,
        "slow_motion" => kb.slow_motion = code,
        _ => {}
    }
}

/// Binds `id` to `code`, automatically swapping the previous key into any conflicting action
/// so two controls never silently double-bind (P3-7). Returns the conflicting action's label.
pub fn set_keybind(kb: &mut KeyBindings, id: &str, code: KeyCode) -> Option<&'static str> {
    let old_code = get_keybind(kb, id);
    let conflict = KEYBIND_LABELS
        .iter()
        .find(|&&(other_id, _)| other_id != id && get_keybind(kb, other_id) == code)
        .copied();
    assign_keybind_raw(kb, id, code);
    if let Some((other_id, other_label)) = conflict {
        assign_keybind_raw(kb, other_id, old_code);
        Some(other_label)
    } else {
        None
    }
}

#[derive(Resource, Default, Clone)]
pub struct ShellCatalogRes {
    pub garage: GarageCatalog,
    pub arenas: Vec<ArenaInfo>,
    pub lost_audio_clips: Vec<String>,
    pub loaded: bool,
    /// Paints brought in since the lists above were made.
    pub own_paints: Vec<String>,
}

impl ShellCatalogRes {
    /// Whether this is a picture from the paint folder, which other players may not have.
    pub fn is_own_paint(&self, name: &str) -> bool {
        let same = |p: &String| p.eq_ignore_ascii_case(name);
        self.own_paints.iter().any(same)
            || self
                .garage
                .vehicles
                .iter()
                .any(|v| v.custom_paints.iter().any(same))
    }

    /// The car's name as the garage shows it; the file name for one it lacks.
    /// A car built in the garage goes by its chassis.
    pub fn car_name_or_chassis<'a>(&'a self, vdf: &'a str, chassis: Option<&str>) -> &'a str {
        let built = chassis.and_then(|c| {
            let mut cars = self.garage.vehicles.iter();
            cars.find(|v| v.chassis.eq_ignore_ascii_case(c))
        });
        built.map_or_else(|| self.car_name(vdf), |v| v.name.as_str())
    }

    pub fn car_name<'a>(&'a self, vdf: &'a str) -> &'a str {
        self.garage
            .vehicles
            .iter()
            .find(|v| v.vdf.eq_ignore_ascii_case(vdf))
            .map_or(vdf, |v| v.name.as_str())
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TripSaveSlot {
    pub mission: String,
    pub completed: Vec<String>,
    pub cash: u32,
    pub car: Option<TripCar>,
    /// How each mission of this playthrough began, for replaying it. Empty inside a checkpoint.
    pub checkpoints: Vec<TripSaveSlot>,
}

pub const LOADING_SETTLE_FRAMES: u8 = 20;

#[derive(Resource, Debug, Clone)]
pub struct ShellState {
    pub open: bool,
    pub has_launched_game: bool,
    pub screen: ShellScreen,
    pub active_level: String,
    pub active_mode: GameMode,
    pub player_name: String,
    pub ia_arena_idx: usize,
    pub ia_mode_idx: usize,
    pub ia_vehicle_idx: usize,
    pub ia_bots: usize,
    pub ia_skill: u8,
    pub ia_time_limit_min: u32,
    pub ia_condition_limit: u32,
    pub ia_low_gravity: bool,
    pub ia_land_mines: bool,
    /// Index into [`LOST_WEATHERS`].
    pub ia_weather: usize,
    pub ia_custom_roster: Vec<CustomBotConfig>,
    pub ia_use_custom_roster: bool,
    /// The host's form is open for the running room, not for a new one.
    pub changing_setup: bool,
    pub host_room_name: String,
    pub host_room_desc: String,
    pub host_password: String,
    pub join_password: String,
    pub host_arena_idx: usize,
    pub host_mode_idx: usize,
    pub host_max_players: usize,
    pub host_ai_bots: u8,
    pub host_ai_skill: u8,
    pub host_time_limit_min: u32,
    pub host_condition_limit: u32,
    pub host_potato_timer_sec: u32,
    pub host_max_weight_idx: usize,
    pub host_max_value: u32,
    pub host_restrict_flags: Vec<String>,
    pub host_sync_launch: bool,
    /// Kill Fest teams: 0 for everyone against everyone, or 2 to 4.
    pub host_team_count: u8,
    /// Driver Level for the trip: 0 low, 1 medium, 2 high.
    pub trip_skill: u8,
    pub host_auto_respawn: bool,
    pub mp_chat_channel: u8,
    pub mp_whisper_peer_idx: usize,
    pub ingame_chat_open: bool,
    pub chat_input: String,
    pub cheat_input: String,
    pub live_cheat_buf: String,
    pub focused_field: Option<TextFieldId>,
    pub open_dropdown: Option<DropdownId>,
    pub dropdown_page: usize,
    pub rebinding_key: Option<&'static str>,
    pub pad_map: PadMap,
    /// The job that waits for a controller button.
    pub rebinding_pad: Option<u8>,
    pub options_tab: u8,
    /// Music track (2 to 11) playing in the menu from the soundtrack list.
    pub soundtrack: Option<u32>,
    pub lost_features: bool,
    pub lost_audio_page: usize,
    pub lost_art_page: usize,
    pub mp_room_page: usize,
    pub credits_page: usize,
    /// The credits follow the last mission of the trip.
    pub trip_ending: bool,
    /// The player turned a page of the credits, so they stop turning by themselves.
    pub credits_by_hand: bool,
    pub keybind_page: usize,
    pub garage: GarageEditorState,
    pub garage_snapshot: Option<GarageEditorState>,
    /// The player's own build from the settings, until the car list has loaded.
    pub saved_custom_vdf: Option<String>,
    pub own_cars: Vec<super::own_cars::OwnCar>,
    /// The game saved in the middle.
    pub moment: Option<super::moment::Moment>,
    pub saved_games: Vec<super::saved_games::SavedGame>,
    /// Counts up whenever the open screen should scroll back to its top.
    pub scroll_resets: u32,
    /// The name typed for the next one.
    pub saved_game_name: String,
    pub standings: Vec<super::standings::Standing>,
    pub completed_missions: Vec<String>,
    pub last_trip_mission: Option<String>,
    pub trip_save_slots: [Option<TripSaveSlot>; 6],
    pub trip_cash: u32,
    pub trip_car: Option<TripCar>,
    /// Cash and car at each mission reached, for replaying it.
    pub trip_checkpoints: Vec<TripSaveSlot>,
    pub trip_garage: Option<TripGarage>,
    /// A save slot button that would throw progress away, waiting for a second press.
    pub trip_confirm: Option<(TripSlotUse, usize)>,
    /// The next press may throw away unsaved garage changes.
    pub discard_confirm: bool,
    /// Replacing all keys asks first. True = with the keys of 1999.
    pub keys_confirm: Option<bool>,
    /// The saved trip, or the own car in the garage, that goes when DELETE is pressed again.
    pub delete_confirm: Option<usize>,
    /// The bay square a mounted part is being dragged from.
    pub dragged_from: Option<crate::shell::drag::BayCell>,
    /// The garage shows the maker's text for the selected part.
    pub part_info: bool,
    /// Garage: show the whole description of the car instead.
    pub car_info: bool,
    pub profanity_vo: bool,
    pub subtitles_enabled: bool,
    /// Lost Feature: shows each bot's plan next to its name.
    pub bot_thoughts: bool,
    /// Lost Feature: the unused night reflection on car paint.
    pub night_shine: bool,
    /// Lost Feature: the developers' endless trip money.
    pub credit_line: bool,
    /// The developers' file for it is there. Counts for this run only and is never saved.
    pub credit_file: bool,
    pub poetry_idx: usize,
    pub bail_out_dive: bool,
    pub mouse_steering: bool,
    /// Lost Feature: how far back the chase view stays.
    pub chase_distance: f32,
    pub particle_detail: f32,
    pub keybindings: KeyBindings,
    pub status_message: Option<String>,
    pub status_message_ttl: f32,
    pub last_status_message: Option<String>,
    pub loading_level: Option<String>,
    pub loading_progress: f32,
    /// Frames the loading screen still covers a level that has just been built.
    pub loading_settle: u8,
    pub loading_error: Option<String>,
    /// What the loading screen is busy with, below its bar.
    pub loading_note: Option<String>,
    pub load_generation: u64,
    pub completed_load_generation: u64,
    pub last_launch: Option<LaunchSpec>,
    pub last_viewport_layout: Option<(bool, bool)>,
    pub match_result: Option<MatchResultSummary>,
    pub prev_match_over: bool,
    pub game_dir: Option<PathBuf>,
    pub dirty: bool,
}

impl ShellState {
    /// Capture the Trout only has a Blue and a Red base to bring a trout to.
    pub fn last_custom_bot_team(&self) -> i32 {
        match ALL_GAME_MODES[self.ia_mode_idx % ALL_GAME_MODES.len()] {
            GameMode::CaptureTheTrout => 2,
            GameMode::HotPotato => 0,
            _ => 4,
        }
    }

    /// The sides the custom drivers will play on, 0 without teams.
    pub fn custom_bot_teams(&self) -> Vec<i32> {
        let mode = ALL_GAME_MODES[self.ia_mode_idx % ALL_GAME_MODES.len()];
        let taking_part = self.ia_custom_roster.len().min(self.ia_bots);
        i82_sim::custom_teams(mode, &self.ia_custom_roster[..taking_part])
    }

    pub fn ia_lost_weather(&self) -> WeatherKind {
        if self.lost_features {
            LOST_WEATHERS[self.ia_weather % LOST_WEATHERS.len()].0
        } else {
            WeatherKind::None
        }
    }

    pub fn new(
        start_in_menu: bool,
        initial_level: String,
        initial_mode: GameMode,
        game_dir: Option<PathBuf>,
        keybindings: KeyBindings,
    ) -> Self {
        Self {
            open: start_in_menu,
            has_launched_game: !start_in_menu,
            screen: ShellScreen::Main,
            active_level: initial_level.clone(),
            active_mode: initial_mode,
            player_name: "Taurus".to_string(),
            ia_arena_idx: 0,
            ia_mode_idx: 0,
            ia_vehicle_idx: 0,
            ia_bots: 3,
            ia_skill: 1,
            ia_time_limit_min: 0,
            ia_low_gravity: false,
            ia_land_mines: false,
            ia_weather: 0,
            ia_condition_limit: 0,
            ia_custom_roster: full_roster(Vec::new()),
            ia_use_custom_roster: false,
            changing_setup: false,
            host_room_name: "Open82 Arena".to_string(),
            host_room_desc: "Cross-play Desktop & Web room".to_string(),
            host_password: String::new(),
            join_password: String::new(),
            host_arena_idx: 0,
            host_mode_idx: 1,
            host_max_players: 8,
            host_ai_bots: 3,
            host_ai_skill: 1,
            host_time_limit_min: 10,
            host_condition_limit: 0,
            host_potato_timer_sec: 45,
            host_max_weight_idx: 0,
            host_max_value: 0,
            host_restrict_flags: Vec::new(),
            host_sync_launch: false,
            host_team_count: 0,
            trip_skill: 1,
            host_auto_respawn: false,
            mp_chat_channel: 0,
            mp_whisper_peer_idx: 0,
            ingame_chat_open: false,
            chat_input: String::new(),
            cheat_input: String::new(),
            live_cheat_buf: String::new(),
            focused_field: None,
            open_dropdown: None,
            dropdown_page: 0,
            rebinding_key: None,
            pad_map: PadMap::default(),
            rebinding_pad: None,
            options_tab: 0,
            soundtrack: None,
            lost_features: false,
            lost_audio_page: 0,
            lost_art_page: 0,
            mp_room_page: 0,
            credits_page: 0,
            trip_ending: false,
            credits_by_hand: false,
            keybind_page: 0,
            garage: GarageEditorState::default(),
            garage_snapshot: None,
            saved_custom_vdf: None,
            moment: None,
            saved_games: Vec::new(),
            scroll_resets: 0,
            saved_game_name: String::new(),
            own_cars: Vec::new(),
            standings: Vec::new(),
            trip_confirm: None,
            discard_confirm: false,
            keys_confirm: None,
            delete_confirm: None,
            dragged_from: None,
            part_info: false,
            car_info: false,
            completed_missions: Vec::new(),
            last_trip_mission: None,
            trip_save_slots: std::array::from_fn(|_| None),
            trip_cash: 0,
            trip_car: None,
            trip_checkpoints: Vec::new(),
            trip_garage: None,
            profanity_vo: false,
            subtitles_enabled: true,
            bot_thoughts: false,
            night_shine: false,
            credit_file: false,
            credit_line: false,
            poetry_idx: 0,
            bail_out_dive: false,
            mouse_steering: false,
            chase_distance: 1.0,
            particle_detail: 1.0,
            keybindings,
            status_message: None,
            status_message_ttl: 0.0,
            last_status_message: None,
            loading_level: if !start_in_menu && cfg!(target_arch = "wasm32") {
                Some(initial_level.clone())
            } else {
                None
            },
            loading_settle: 0,
            loading_progress: if !start_in_menu && cfg!(target_arch = "wasm32") {
                0.08
            } else {
                0.0
            },
            loading_error: None,
            loading_note: None,
            load_generation: 0,
            completed_load_generation: 0,
            last_launch: None,
            last_viewport_layout: None,
            match_result: None,
            prev_match_over: false,
            game_dir,
            dirty: true,
        }
    }

    pub fn available_arenas(&self, catalog: &ShellCatalogRes) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = if !catalog.arenas.is_empty() {
            let mut items: Vec<&ArenaInfo> = catalog
                .arenas
                .iter()
                .filter(|a| self.lost_features || !a.id.eq_ignore_ascii_case("m07a"))
                .collect();
            items.sort_by_key(|a| {
                let low = a.id.to_ascii_lowercase();
                let group = if low == "m10" {
                    0u8
                } else if low.starts_with('m') {
                    1
                } else if low.starts_with('a') {
                    2
                } else if low.starts_with('t') {
                    3
                } else {
                    4
                };
                (group, low)
            });
            items
                .into_iter()
                .map(|a| {
                    let lbl = if a.description.trim().is_empty() {
                        a.id.clone()
                    } else {
                        a.description.trim().to_string()
                    };
                    (a.id.clone(), lbl)
                })
                .collect()
        } else {
            STOCK_MP_ARENAS
                .iter()
                .map(|(id, desc)| ((*id).to_string(), (*desc).to_string()))
                .collect()
        };
        if self.lost_features && !out.iter().any(|(id, _)| id.eq_ignore_ascii_case("m07a")) {
            out.push((
                "m07a".to_string(),
                "Lost Construction (Orphan Vault)".to_string(),
            ));
        }
        // The code only where two arenas share a name.
        let names: Vec<String> = out.iter().map(|(_, name)| name.clone()).collect();
        for (id, name) in &mut out {
            if names.iter().filter(|n| *n == name).count() > 1 {
                *name = format!("{name} ({id})");
            }
        }
        out
    }

    pub fn select_default_vehicle(&mut self, catalog: &ShellCatalogRes) {
        let vehicles = self.available_vehicles(catalog);
        if let Some((idx, car)) = vehicles
            .iter()
            .enumerate()
            .find(|(_, v)| v.vdf.eq_ignore_ascii_case("litstock.vdf"))
            .or_else(|| vehicles.first().map(|v| (0, v)))
        {
            self.ia_vehicle_idx = idx;
            self.garage
                .load_vehicle(car, &catalog.garage, self.lost_features);
        }
    }

    pub fn current_loadout(&self, catalog: &ShellCatalogRes) -> (String, String) {
        let car = self.current_vehicle(catalog);
        let all = self.available_vehicles(catalog);
        let vdf_text = self
            .garage
            .build_vdf_text(&car, &all, &catalog.garage, self.lost_features);
        (car.vdf, vdf_text)
    }

    pub fn available_vehicles(
        &self,
        catalog: &ShellCatalogRes,
    ) -> Vec<i82_sim::catalog::VehicleCatalogEntry> {
        vehicles_with_lost(&catalog.garage, self.lost_features)
    }

    pub fn current_vehicle(
        &self,
        catalog: &ShellCatalogRes,
    ) -> i82_sim::catalog::VehicleCatalogEntry {
        let list = self.available_vehicles(catalog);
        list.iter()
            .find(|v| v.vdf.eq_ignore_ascii_case(&self.garage.vehicle_vdf))
            .cloned()
            .unwrap_or_else(|| list[0].clone())
    }

    pub fn escape_or_skip(&mut self, sim: Option<&mut crate::ActiveSim>) {
        if self.open || self.ingame_chat_open || !sim.is_some_and(|s| s.scene.escape()) {
            self.handle_escape();
        }
    }

    pub fn handle_escape(&mut self) {
        if self.ingame_chat_open {
            self.ingame_chat_open = false;
            self.chat_input.clear();
            self.dirty = true;
            return;
        }
        if self.rebinding_key.take().is_some() || self.rebinding_pad.take().is_some() {
            self.dirty = true;
            return;
        }
        if self.open_dropdown.is_some() {
            self.open_dropdown = None;
            self.dropdown_page = 0;
            self.dirty = true;
            return;
        }
        if self.focused_field.is_some() {
            self.focused_field = None;
            self.dirty = true;
            return;
        }
        if !self.open {
            self.open = true;
            self.screen = ShellScreen::Main;
            self.dirty = true;
        } else if self.trip_garage.is_some() {
            // Like CANCEL.
            self.leave_trip_garage();
            self.status_message = None;
        } else if self.screen == ShellScreen::Standings && self.game_over() {
            // That is where its button is.
            self.screen = ShellScreen::MatchResult;
            self.dirty = true;
        } else if self.screen != ShellScreen::Main {
            self.screen = ShellScreen::Main;
            self.dirty = true;
        } else if self.game_over() {
            self.screen = ShellScreen::MatchResult;
            self.dirty = true;
        } else if self.has_launched_game {
            self.open = false;
            self.dirty = true;
        }
    }

    /// The page that Escape opens in a running game.
    pub fn in_pause_menu(&self) -> bool {
        self.open && self.screen == ShellScreen::Main && self.has_launched_game && !self.game_over()
    }

    /// A finished game: its results can be looked at, but it can't be resumed.
    pub fn game_over(&self) -> bool {
        self.has_launched_game && self.match_result.is_some()
    }

    /// The host starts the next online match with "Rematch".
    pub fn online_game_over(&self) -> bool {
        self.game_over()
            && matches!(
                self.match_result,
                Some(MatchResultSummary::Arena { is_mp: true, .. })
            )
    }

    /// The server keeps the first 32 characters of a name.
    pub fn focused_text_limit(&self) -> usize {
        match self.focused_field {
            Some(TextFieldId::PlayerName) => 32,
            Some(TextFieldId::CarName) => super::own_cars::MAX_NAME,
            Some(TextFieldId::GameName) => super::saved_games::MAX_NAME,
            _ => 80,
        }
    }

    pub fn focused_text_mut<'a>(
        &'a mut self,
        server_url: &'a mut String,
    ) -> Option<&'a mut String> {
        match self.focused_field? {
            TextFieldId::PlayerName => Some(&mut self.player_name),
            TextFieldId::ServerUrl => Some(server_url),
            TextFieldId::HostRoomName => Some(&mut self.host_room_name),
            TextFieldId::HostRoomDesc => Some(&mut self.host_room_desc),
            TextFieldId::HostPassword => Some(&mut self.host_password),
            TextFieldId::JoinPassword => Some(&mut self.join_password),
            TextFieldId::ChatInput => Some(&mut self.chat_input),
            TextFieldId::CheatCode => Some(&mut self.cheat_input),
            TextFieldId::CarName => Some(&mut self.garage.variant_name),
            TextFieldId::GameName => Some(&mut self.saved_game_name),
        }
    }
}

fn default_player_name() -> String {
    "Taurus".to_string()
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

fn default_sfx_volume() -> f32 {
    0.65
}

fn default_music_volume() -> f32 {
    0.30
}

fn deserialize_or_with<'de, T, D>(
    deserializer: D,
    default_fn: impl FnOnce() -> T,
) -> Result<T, D::Error>
where
    T: serde::de::DeserializeOwned,
    D: serde::Deserializer<'de>,
{
    let value = <serde_json::Value as serde::Deserialize>::deserialize(deserializer)?;
    match T::deserialize(value) {
        Ok(parsed) => Ok(parsed),
        Err(err) => {
            warn!("Invalid settings field value, falling back to default: {err}");
            Ok(default_fn())
        }
    }
}

fn deserialize_or_default<'de, T, D>(deserializer: D) -> Result<T, D::Error>
where
    T: serde::de::DeserializeOwned + Default,
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, T::default)
}

fn deserialize_or_player_name<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, default_player_name)
}

fn deserialize_or_true<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, default_true)
}

fn deserialize_or_one<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, default_one)
}

fn deserialize_or_sfx_volume<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, default_sfx_volume)
}

fn deserialize_or_music_volume<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    deserialize_or_with(deserializer, default_music_volume)
}

/// As many drivers as a match can have. The list had only three once.
pub fn full_roster(mut roster: Vec<CustomBotConfig>) -> Vec<CustomBotConfig> {
    let all = [
        ("Skeeter", "vanstock.vdf", 2),
        ("Groove", "fiastock.vdf", 3),
        ("Creeper", "shvstock.vdf", 4),
        ("Boogie", "camstock.vdf", 2),
        ("Shades", "panstock.vdf", 3),
        ("Hustler", "delstock.vdf", 1),
        ("Stardust", "cusstock.vdf", 2),
    ];
    // Saved by version 352; the game has no such car.
    for bot in roster.iter_mut().filter(|b| b.vdf_file == "fiasport.vdf") {
        bot.vdf_file = "fiastock.vdf".into();
    }
    for (name, vdf, aggression) in all.into_iter().skip(roster.len()) {
        roster.push(CustomBotConfig {
            name: name.into(),
            vdf_file: vdf.into(),
            team: 0,
            aggression,
        });
    }
    roster
}

/// The last Instant Action and Host choices. Room passwords are left out on purpose.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct LobbyChoices {
    ia_arena_idx: usize,
    ia_mode_idx: usize,
    ia_bots: usize,
    ia_skill: u8,
    ia_time_limit_min: u32,
    ia_condition_limit: u32,
    ia_low_gravity: bool,
    ia_land_mines: bool,
    ia_weather: usize,
    ia_custom_roster: Vec<CustomBotConfig>,
    ia_use_custom_roster: bool,
    host_room_name: String,
    host_room_desc: String,
    host_arena_idx: usize,
    host_mode_idx: usize,
    host_max_players: usize,
    host_ai_bots: u8,
    host_ai_skill: u8,
    host_time_limit_min: u32,
    host_condition_limit: u32,
    host_potato_timer_sec: u32,
    host_max_weight_idx: usize,
    host_max_value: u32,
    host_restrict_flags: Vec<String>,
    host_sync_launch: bool,
    host_team_count: u8,
    host_auto_respawn: bool,
}

impl Default for LobbyChoices {
    fn default() -> Self {
        Self::of(&ShellState::new(
            true,
            "m10".into(),
            GameMode::KillFest,
            None,
            KeyBindings::default(),
        ))
    }
}

impl LobbyChoices {
    pub fn of(shell: &ShellState) -> Self {
        Self {
            ia_arena_idx: shell.ia_arena_idx,
            ia_mode_idx: shell.ia_mode_idx,
            ia_bots: shell.ia_bots,
            ia_skill: shell.ia_skill,
            ia_time_limit_min: shell.ia_time_limit_min,
            ia_condition_limit: shell.ia_condition_limit,
            ia_low_gravity: shell.ia_low_gravity,
            ia_land_mines: shell.ia_land_mines,
            ia_weather: shell.ia_weather,
            ia_custom_roster: shell.ia_custom_roster.clone(),
            ia_use_custom_roster: shell.ia_use_custom_roster,
            host_room_name: shell.host_room_name.clone(),
            host_room_desc: shell.host_room_desc.clone(),
            host_arena_idx: shell.host_arena_idx,
            host_mode_idx: shell.host_mode_idx,
            host_max_players: shell.host_max_players,
            host_ai_bots: shell.host_ai_bots,
            host_ai_skill: shell.host_ai_skill,
            host_time_limit_min: shell.host_time_limit_min,
            host_condition_limit: shell.host_condition_limit,
            host_potato_timer_sec: shell.host_potato_timer_sec,
            host_max_weight_idx: shell.host_max_weight_idx,
            host_max_value: shell.host_max_value,
            host_restrict_flags: shell.host_restrict_flags.clone(),
            host_sync_launch: shell.host_sync_launch,
            host_team_count: shell.host_team_count,
            host_auto_respawn: shell.host_auto_respawn,
        }
    }

    pub fn restore(self, shell: &mut ShellState) {
        shell.ia_arena_idx = self.ia_arena_idx;
        shell.ia_mode_idx = self.ia_mode_idx;
        shell.ia_bots = self.ia_bots;
        shell.ia_skill = self.ia_skill;
        shell.ia_time_limit_min = self.ia_time_limit_min;
        shell.ia_condition_limit = self.ia_condition_limit;
        shell.ia_low_gravity = self.ia_low_gravity;
        shell.ia_land_mines = self.ia_land_mines;
        shell.ia_weather = self.ia_weather;
        shell.ia_custom_roster = full_roster(self.ia_custom_roster);
        shell.ia_use_custom_roster = self.ia_use_custom_roster;
        shell.host_room_name = self.host_room_name;
        shell.host_room_desc = self.host_room_desc;
        shell.host_arena_idx = self.host_arena_idx;
        shell.host_mode_idx = self.host_mode_idx;
        shell.host_max_players = self.host_max_players;
        shell.host_ai_bots = self.host_ai_bots;
        shell.host_ai_skill = self.host_ai_skill;
        shell.host_time_limit_min = self.host_time_limit_min;
        shell.host_condition_limit = self.host_condition_limit;
        shell.host_potato_timer_sec = self.host_potato_timer_sec;
        shell.host_max_weight_idx = self.host_max_weight_idx;
        shell.host_max_value = self.host_max_value;
        shell.host_restrict_flags = self.host_restrict_flags;
        shell.host_sync_launch = self.host_sync_launch;
        shell.host_team_count = self.host_team_count;
        shell.host_auto_respawn = self.host_auto_respawn;
        shell.ia_bots = shell.ia_bots.min(7);
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ShellPersistedSettings {
    #[serde(deserialize_with = "deserialize_or_player_name")]
    pub player_name: String,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub server_base_url: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub graphics_preset: u8,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub realism_bits: u32,
    #[serde(deserialize_with = "deserialize_or_true")]
    pub fog_1999: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub long_view: bool,
    #[serde(deserialize_with = "deserialize_or_true")]
    pub car_shine: bool,
    #[serde(deserialize_with = "deserialize_or_true")]
    pub water_reflections: bool,
    #[serde(deserialize_with = "deserialize_or_true")]
    pub lens_flares: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub mirror_enabled: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub show_helper_banners: bool,
    #[serde(deserialize_with = "deserialize_or_sfx_volume")]
    pub sfx_volume: f32,
    /// Missing in older files, where speech followed the sound effects.
    #[serde(deserialize_with = "deserialize_or_default")]
    pub speech_volume: Option<f32>,
    #[serde(deserialize_with = "deserialize_or_music_volume")]
    pub music_volume: f32,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub muted: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub lost_features: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub profanity_vo: bool,
    #[serde(deserialize_with = "deserialize_or_true")]
    pub subtitles_enabled: bool,
    /// Lost Feature: shows each bot's plan next to its name.
    #[serde(deserialize_with = "deserialize_or_default")]
    pub bot_thoughts: bool,
    /// Lost Feature: the unused night reflection on car paint.
    #[serde(deserialize_with = "deserialize_or_default")]
    pub night_shine: bool,
    /// Lost Feature: the developers' endless trip money.
    #[serde(deserialize_with = "deserialize_or_default")]
    pub credit_line: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub pad_map: Vec<u8>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub bail_out_dive: bool,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub mouse_steering: bool,
    #[serde(deserialize_with = "deserialize_or_one")]
    pub chase_distance: f32,
    #[serde(deserialize_with = "deserialize_or_one")]
    pub particle_detail: f32,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub vehicle_vdf: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub variant_idx: Option<usize>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub paint: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub keybindings_json: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub completed_missions: Vec<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub last_trip_mission: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub trip_skill: Option<u8>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub trip_save_slots: Vec<Option<TripSaveSlot>>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub trip_cash: u32,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub trip_car: Option<TripCar>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub trip_checkpoints: Vec<TripSaveSlot>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub lobby: Option<LobbyChoices>,
    /// The car built in the garage, when it is not one of the stock variants.
    #[serde(deserialize_with = "deserialize_or_default")]
    pub custom_vdf: Option<String>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub own_cars: Vec<super::own_cars::OwnCar>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub saved_games: Vec<super::saved_games::SavedGame>,
    #[serde(deserialize_with = "deserialize_or_default")]
    pub standings: Vec<super::standings::Standing>,
}

impl Default for ShellPersistedSettings {
    fn default() -> Self {
        Self {
            player_name: default_player_name(),
            server_base_url: None,
            graphics_preset: 0,
            realism_bits: 0,
            fog_1999: true,
            long_view: false,
            car_shine: true,
            water_reflections: true,
            lens_flares: true,
            mirror_enabled: false,
            show_helper_banners: false,
            sfx_volume: default_sfx_volume(),
            speech_volume: None,
            music_volume: default_music_volume(),
            muted: false,
            lost_features: false,
            profanity_vo: false,
            subtitles_enabled: true,
            bot_thoughts: false,
            night_shine: false,
            credit_line: false,
            pad_map: Vec::new(),
            bail_out_dive: false,
            mouse_steering: false,
            chase_distance: 1.0,
            particle_detail: 1.0,
            vehicle_vdf: None,
            variant_idx: None,
            paint: None,
            keybindings_json: None,
            completed_missions: Vec::new(),
            last_trip_mission: None,
            trip_skill: None,
            trip_save_slots: Vec::new(),
            trip_cash: 0,
            trip_car: None,
            trip_checkpoints: Vec::new(),
            lobby: None,
            custom_vdf: None,
            own_cars: Vec::new(),
            saved_games: Vec::new(),
            standings: Vec::new(),
        }
    }
}

/// The settings text this tab last read at the start, or wrote.
#[cfg(target_arch = "wasm32")]
static LAST_STORED: std::sync::Mutex<Option<Option<String>>> = std::sync::Mutex::new(None);

/// What to tell the player after the settings file could not be read.
pub static UNREADABLE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

impl ShellPersistedSettings {
    #[cfg(target_arch = "wasm32")]
    const STORAGE_KEY: &'static str = "open82_settings_v1";

    #[cfg(target_arch = "wasm32")]
    fn stored_text() -> Option<String> {
        let storage = web_sys::window().and_then(|w| w.local_storage().ok().flatten())?;
        storage.get_item(Self::STORAGE_KEY).ok().flatten()
    }

    /// The settings another tab of this browser has stored since we last read or wrote them.
    #[cfg(target_arch = "wasm32")]
    pub fn changed_elsewhere() -> Option<Self> {
        let now = Self::stored_text()?;
        let mut last = LAST_STORED.lock().expect("last stored");
        if last.as_ref().is_none_or(|l| l.as_ref() == Some(&now)) {
            return None;
        }
        let other = serde_json::from_str(&now).ok()?;
        *last = Some(Some(now));
        Some(other)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn changed_elsewhere() -> Option<Self> {
        None
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn native_path(game_dir: Option<&PathBuf>) -> Option<PathBuf> {
        if let Some(dir) = game_dir {
            return Some(dir.join("open82_settings.json"));
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join(".config").join("open82").join("settings.json"))
    }

    /// Keeps a copy of a file that cannot be read, once however often it is read.
    #[cfg(not(target_arch = "wasm32"))]
    fn backup_corrupt_file(path: &std::path::Path, bytes: &[u8]) {
        use std::io::Write;
        let say = |kept: &std::path::Path| {
            *UNREADABLE.lock().expect("unreadable settings") = Some(format!(
                "Your settings could not be read, so these are the defaults. The old file was kept as {}.",
                kept.file_name().unwrap_or_default().to_string_lossy()
            ));
        };
        for attempt in 0u32..10_000 {
            let mut candidate = path.as_os_str().to_os_string();
            if attempt == 0 {
                candidate.push(".corrupt");
            } else {
                candidate.push(format!(".corrupt.{attempt}"));
            }
            let candidate = PathBuf::from(candidate);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(mut file) => {
                    if let Err(err) = file.write_all(bytes) {
                        error!(
                            "Failed to write corrupt settings backup {}: {err}",
                            candidate.display()
                        );
                    } else {
                        error!(
                            "Preserved unreadable settings copy at {}",
                            candidate.display()
                        );
                        say(&candidate);
                    }
                    return;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                    if std::fs::read(&candidate).is_ok_and(|old| old == bytes) {
                        say(&candidate);
                        return;
                    }
                }
                Err(err) => {
                    error!(
                        "Failed to create corrupt settings backup {}: {err}",
                        candidate.display()
                    );
                    return;
                }
            }
        }
        error!(
            "Failed to find free corrupt settings backup filename next to {}",
            path.display()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        use std::sync::atomic::{AtomicU64, Ordering};

        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let mut tmp_path = None;
        let mut tmp_file = None;
        for _ in 0..1000 {
            let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
            let mut candidate = path.as_os_str().to_os_string();
            candidate.push(format!(".tmp.{pid}.{seq}"));
            let candidate = PathBuf::from(candidate);
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
            {
                Ok(f) => {
                    tmp_path = Some(candidate);
                    tmp_file = Some(f);
                    break;
                }
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err),
            }
        }
        let (Some(tmp_path), Some(mut file)) = (tmp_path, tmp_file) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "could not allocate temporary settings file",
            ));
        };
        let write_res = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        if let Err(err) = write_res {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        if let Err(err) = std::fs::rename(&tmp_path, path) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    pub fn load(game_dir: Option<&PathBuf>) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = game_dir;
            let storage = web_sys::window().and_then(|w| w.local_storage().ok().flatten())?;
            let raw = Self::stored_text();
            LAST_STORED
                .lock()
                .expect("last stored")
                .get_or_insert_with(|| raw.clone());
            let raw = raw?;
            match serde_json::from_str(&raw) {
                Ok(settings) => Some(settings),
                Err(err) => {
                    error!("Failed to parse settings from {}: {err}", Self::STORAGE_KEY);
                    let corrupt_key = format!("{}.corrupt", Self::STORAGE_KEY);
                    if let Err(backup_err) = storage.set_item(&corrupt_key, &raw) {
                        error!(
                            "Failed to preserve corrupt settings in {corrupt_key}: {backup_err:?}"
                        );
                    }
                    *UNREADABLE.lock().expect("unreadable settings") = Some(
                        "Your settings could not be read, so these are the defaults. \
                         The browser still keeps the old ones."
                            .into(),
                    );
                    None
                }
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = Self::native_path(game_dir)?;
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => return None,
                Err(err) => {
                    error!("Failed to read settings {}: {err}", path.display());
                    return None;
                }
            };
            match serde_json::from_slice(&bytes) {
                Ok(settings) => Some(settings),
                Err(err) => {
                    error!("Failed to parse settings {}: {err}", path.display());
                    Self::backup_corrupt_file(&path, &bytes);
                    None
                }
            }
        }
    }

    /// Stores everything. The error is a message for the player.
    pub fn save(&self, game_dir: Option<&PathBuf>) -> Result<(), String> {
        let result = self.store(game_dir);
        if let Err(err) = &result {
            error!("Failed to save settings: {err}");
        }
        result.map_err(|err| format!("Your progress and settings could not be saved: {err}"))
    }

    fn store(&self, game_dir: Option<&PathBuf>) -> Result<(), String> {
        let raw = serde_json::to_string_pretty(self).map_err(|err| err.to_string())?;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = game_dir;
            let storage = web_sys::window()
                .and_then(|w| w.local_storage().ok().flatten())
                .ok_or("this browser blocks storage for this page")?;
            storage
                .set_item(Self::STORAGE_KEY, &raw)
                .map_err(|_| "this browser's storage is full or blocked")?;
            *LAST_STORED.lock().expect("last stored") = Some(Some(raw));
            Ok(())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = Self::native_path(game_dir).ok_or("no home folder to save in")?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|err| format!("{}: {err}", parent.display()))?;
            }
            Self::write_atomic(&path, raw.as_bytes())
                .map_err(|err| format!("{}: {err}", path.display()))
        }
    }

    pub fn graphics_preset_enum(&self) -> GraphicsPreset {
        match self.graphics_preset {
            1 => GraphicsPreset::EnhancedV4,
            2 => GraphicsPreset::PhotorealV5,
            _ => GraphicsPreset::Classic1999,
        }
    }

    pub fn preset_to_u8(p: GraphicsPreset) -> u8 {
        match p {
            GraphicsPreset::Classic1999 => 0,
            GraphicsPreset::EnhancedV4 => 1,
            GraphicsPreset::PhotorealV5 => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave162_unified_shell_escape_and_presets() {
        let mut st = ShellState::new(
            true,
            "m10".into(),
            GameMode::KillFest,
            None,
            KeyBindings::default(),
        );
        assert!(st.open);
        assert!(!st.has_launched_game);
        st.handle_escape();
        assert!(st.open);

        st.screen = ShellScreen::Garage;
        st.handle_escape();
        assert!(st.open);
        assert_eq!(st.screen, ShellScreen::Main);

        st.has_launched_game = true;
        st.open = false;
        st.handle_escape();
        assert!(st.open);
        st.handle_escape();
        assert!(!st.open);

        // The ranking opened from a finished match leads back to it.
        st.open = true;
        st.screen = ShellScreen::Standings;
        st.match_result = Some(MatchResultSummary::Arena {
            level: "m10".into(),
            mode_label: String::new(),
            banner: String::new(),
            rows: vec![],
            is_mp: true,
        });
        st.handle_escape();
        assert_eq!(st.screen, ShellScreen::MatchResult);
        st.match_result = None;

        let mut cfg = I82RenderConfig::default();
        assert_eq!(
            GraphicsPreset::from_config(&cfg),
            GraphicsPreset::Classic1999
        );
        GraphicsPreset::PhotorealV5.apply(&mut cfg);
        assert!(cfg.ultra_post_fx);
        assert_eq!(
            GraphicsPreset::from_config(&cfg),
            GraphicsPreset::PhotorealV5
        );
        assert_ne!(cfg.realism.bits(), 0);
        GraphicsPreset::Classic1999.apply(&mut cfg);
        assert!(!cfg.ultra_post_fx);
        assert!(cfg.authentic_1999_fog);
        assert_eq!(cfg.realism.bits(), 0);
        GraphicsPreset::EnhancedV4.apply(&mut cfg);
        assert!(cfg.ultra_post_fx);
        assert_eq!(
            GraphicsPreset::from_config(&cfg),
            GraphicsPreset::EnhancedV4
        );
        GraphicsPreset::Classic1999.apply(&mut cfg);
        assert!(!cfg.ultra_post_fx);

        // P3-7 & P3-8: rebinding to an occupied key swaps cleanly, and chat is rebindable
        let mut kb = KeyBindings::default();
        assert_eq!(kb.chat, KeyCode::PageDown);
        let swapped = set_keybind(&mut kb, "chat", KeyCode::KeyH);
        assert_eq!(swapped, Some("Horn"));
        assert_eq!(kb.chat, KeyCode::KeyH);
        assert_eq!(kb.horn, KeyCode::PageDown);
        let roundtrip_json = kb.to_json();
        let mut parsed = KeyBindings::default();
        parsed.apply_json(&roundtrip_json);
        assert_eq!(parsed.chat, KeyCode::KeyH);

        // Wave 192: Retail 1999 Numpad preset roundtrip
        let r99 = KeyBindings::retail_1999();
        assert_eq!(r99.accelerate, KeyCode::Numpad8);
        assert_eq!(r99.look_left, KeyCode::ArrowLeft);
        assert_eq!(r99.chat, KeyCode::PageDown);
        let mut r99_parsed = KeyBindings::default();
        r99_parsed.apply_json(&r99.to_json());
        assert_eq!(r99_parsed.accelerate, KeyCode::Numpad8);
        // bindings.def: "Special Use" Right Alt, "Special Cycle" Right Shift, "Start Engine" S.
        assert_eq!(r99_parsed.use_special, KeyCode::AltRight);
        assert_eq!(r99_parsed.cycle_special, KeyCode::ShiftRight);
        assert_eq!(r99_parsed.cycle_weapon, KeyCode::Enter);
        assert_eq!(r99_parsed.start_engine, KeyCode::KeyS);
        assert_eq!(r99_parsed.handbrake, KeyCode::KeyZ);

        // Wave 194: 6-slot Trip Campaign save/load serialization roundtrip
        let slot = TripSaveSlot {
            mission: "t06".to_string(),
            completed: vec!["t01".into(), "t03".into(), "t04".into(), "t05".into()],
            ..Default::default()
        };
        let raw = serde_json::to_string(&slot).unwrap();
        let back: TripSaveSlot = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, slot);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn make_temp_settings_dir(tag: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "open82_settings_test_{tag}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn settings_load_missing_file_is_none_without_corrupt_backup() {
        let dir = make_temp_settings_dir("missing");
        assert!(ShellPersistedSettings::load(Some(&dir)).is_none());
        let entries: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert!(entries.is_empty(), "missing settings must create no files");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn settings_atomic_save_and_corrupt_backup_preserve_damaged_files() {
        let dir = make_temp_settings_dir("corrupt");
        let settings_path = dir.join("open82_settings.json");

        let initial = ShellPersistedSettings {
            player_name: "Skeeter".to_string(),
            completed_missions: vec!["t01".into(), "t02".into()],
            ..Default::default()
        };
        initial.save(Some(&dir)).expect("saved");
        let blocked = settings_path.join("not-a-folder");
        assert!(initial.save(Some(&blocked)).is_err());

        let loaded = ShellPersistedSettings::load(Some(&dir)).expect("valid save must load");
        assert_eq!(loaded.player_name, "Skeeter");
        assert_eq!(loaded.completed_missions, vec!["t01", "t02"]);
        // Atomic save must not leave behind temp files.
        let names: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .collect();
        assert_eq!(names, vec!["open82_settings.json"]);

        // First corrupt load copies damaged content to `<file>.corrupt`.
        let damaged_a = b"{ \"completed_missions\": [\"t01\"";
        std::fs::write(&settings_path, damaged_a).unwrap();
        assert!(ShellPersistedSettings::load(Some(&dir)).is_none());
        let corrupt_0 = dir.join("open82_settings.json.corrupt");
        assert_eq!(std::fs::read(&corrupt_0).unwrap(), damaged_a);

        // The same damaged file read twice is kept once.
        assert!(ShellPersistedSettings::load(Some(&dir)).is_none());
        assert!(!dir.join("open82_settings.json.corrupt.1").exists());
        let said = UNREADABLE.lock().unwrap().clone().unwrap();
        assert!(said.ends_with("open82_settings.json.corrupt."), "{said}");

        // Second corrupt load must not overwrite `.corrupt`; it creates `.corrupt.1`.
        let damaged_b = b"not valid json at all";
        std::fs::write(&settings_path, damaged_b).unwrap();
        assert!(ShellPersistedSettings::load(Some(&dir)).is_none());
        let corrupt_1 = dir.join("open82_settings.json.corrupt.1");
        assert_eq!(std::fs::read(&corrupt_0).unwrap(), damaged_a);
        assert_eq!(std::fs::read(&corrupt_1).unwrap(), damaged_b);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn settings_load_survives_unknown_missing_and_single_bad_field() {
        let dir = make_temp_settings_dir("partial");
        let settings_path = dir.join("open82_settings.json");
        let partial_json = r#"{
            "player_name": "Stampede",
            "sfx_volume": "loud",
            "graphics_preset": "ultra_invalid",
            "unknown_future_flag": true,
            "completed_missions": ["t01", "t02", "t03"],
            "trip_save_slots": [{ "mission": "t04", "completed": ["t01", "t02", "t03"] }]
        }"#;
        std::fs::write(&settings_path, partial_json).unwrap();

        let loaded = ShellPersistedSettings::load(Some(&dir))
            .expect("partial/unknown/single-bad-field JSON must still load");
        assert_eq!(loaded.player_name, "Stampede");
        assert_eq!(loaded.completed_missions, vec!["t01", "t02", "t03"]);
        assert_eq!(loaded.trip_save_slots.len(), 1);
        assert_eq!(loaded.trip_save_slots[0].as_ref().unwrap().mission, "t04");
        // Bad fields fall back to their defaults instead of discarding campaign progress.
        assert!((loaded.sfx_volume - 0.65).abs() < 1e-6);
        assert_eq!(loaded.graphics_preset, 0);
        assert!(loaded.fog_1999);
        assert!(!dir.join("open82_settings.json.corrupt").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
