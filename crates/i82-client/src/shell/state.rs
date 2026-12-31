use std::path::PathBuf;

use bevy::prelude::*;
use i82_render::I82RenderConfig;
use i82_render::realism::RealismOptions;
use i82_sim::CustomBotConfig;
use i82_sim::catalog::{ArenaInfo, GarageCatalog};
use i82_sim::modes::GameMode;

use crate::KeyBindings;
use crate::shell::garage::{GarageEditorState, vehicles_with_lost};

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
    pub custom_ai_roster: Option<Vec<CustomBotConfig>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaResultRow {
    pub player_name: String,
    pub vehicle_name: String,
    pub stats_text: String,
    pub sort_primary: i32,
    pub sort_secondary: i32,
}

#[derive(Debug, Clone)]
pub enum MatchResultSummary {
    Mission {
        level: String,
        succeeded: bool,
        quip: Option<String>,
        next_level: Option<&'static str>,
    },
    Arena {
        level: String,
        mode_label: String,
        banner: String,
        rows: Vec<ArenaResultRow>,
        is_mp: bool,
        is_host: bool,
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
}

pub const WEIGHT_CLASS_LIMITS: &[(&str, &str)] = &[
    ("", "Any Class"),
    ("motorcycle", "Motorcycles"),
    ("small", "Small / Compact"),
    ("medium", "Medium / Mid-Size"),
    ("large", "Large / Full-Size"),
];

pub const LOST_AUDIO_PER_PAGE: usize = 7;

pub const RETAIL_RESTRICT_FLAGS: &[(&str, &str)] = &[
    ("no_specials", "No Specials"),
    ("no_droppers", "No Droppers"),
    ("no_mortars", "No Mortars"),
    ("no_shields", "No Shields"),
    ("no_armor", "No Armor"),
    ("no_bumpers", "No Bumpers"),
    ("no_missiles", "No Missiles"),
    ("no_energy_weapons", "No Energy"),
    ("no_liquid_throwers", "No Liquid/Flame"),
    ("no_slug", "No Slug/MG"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsPreset {
    Classic1999,
    EnhancedV4,
    PhotorealV5,
}

impl GraphicsPreset {
    pub fn from_config(cfg: &I82RenderConfig) -> Self {
        if cfg.realism.bits() != 0 {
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
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct TripSaveSlot {
    pub mission: String,
    pub completed: Vec<String>,
}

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
    pub ia_custom_roster: Vec<CustomBotConfig>,
    pub ia_use_custom_roster: bool,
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
    pub host_auto_respawn: bool,
    pub mp_chat_channel: u8,
    pub mp_whisper_peer_idx: usize,
    pub ingame_chat_open: bool,
    pub chat_input: String,
    pub cheat_input: String,
    pub live_cheat_buf: String,
    pub live_cheat_last_key_sec: f32,
    pub focused_field: Option<TextFieldId>,
    pub open_dropdown: Option<DropdownId>,
    pub dropdown_page: usize,
    pub rebinding_key: Option<&'static str>,
    pub options_tab: u8,
    pub lost_features: bool,
    pub lost_audio_page: usize,
    pub mp_room_page: usize,
    pub credits_page: usize,
    pub keybind_page: usize,
    pub garage: GarageEditorState,
    pub garage_snapshot: Option<GarageEditorState>,
    pub completed_missions: Vec<String>,
    pub last_trip_mission: Option<String>,
    pub trip_save_slots: [Option<TripSaveSlot>; 6],
    pub profanity_vo: bool,
    pub subtitles_enabled: bool,
    pub poetry_idx: usize,
    pub bail_out_dive: bool,
    pub particle_detail: f32,
    pub keybindings: KeyBindings,
    pub status_message: Option<String>,
    pub status_message_ttl: f32,
    pub last_status_message: Option<String>,
    pub loading_level: Option<String>,
    pub loading_progress: f32,
    pub loading_error: Option<String>,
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
            ia_condition_limit: 0,
            ia_custom_roster: vec![
                CustomBotConfig {
                    name: "Skeeter".into(),
                    vdf_file: "vanstock.vdf".into(),
                    team: 0,
                    aggression: 2,
                },
                CustomBotConfig {
                    name: "Groove".into(),
                    vdf_file: "fiasport.vdf".into(),
                    team: 0,
                    aggression: 3,
                },
                CustomBotConfig {
                    name: "Creeper".into(),
                    vdf_file: "shvstock.vdf".into(),
                    team: 0,
                    aggression: 4,
                },
            ],
            ia_use_custom_roster: false,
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
            host_auto_respawn: false,
            mp_chat_channel: 0,
            mp_whisper_peer_idx: 0,
            ingame_chat_open: false,
            chat_input: String::new(),
            cheat_input: String::new(),
            live_cheat_buf: String::new(),
            live_cheat_last_key_sec: 0.0,
            focused_field: None,
            open_dropdown: None,
            dropdown_page: 0,
            rebinding_key: None,
            options_tab: 0,
            lost_features: false,
            lost_audio_page: 0,
            mp_room_page: 0,
            credits_page: 0,
            keybind_page: 0,
            garage: GarageEditorState::default(),
            garage_snapshot: None,
            completed_missions: Vec::new(),
            last_trip_mission: None,
            trip_save_slots: std::array::from_fn(|_| None),
            profanity_vo: false,
            subtitles_enabled: true,
            poetry_idx: 0,
            bail_out_dive: true,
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
            loading_progress: if !start_in_menu && cfg!(target_arch = "wasm32") {
                0.08
            } else {
                0.0
            },
            loading_error: None,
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
                        format!("{} - {}", a.id, a.description.trim())
                    };
                    (a.id.clone(), lbl)
                })
                .collect()
        } else {
            STOCK_MP_ARENAS
                .iter()
                .map(|(id, desc)| ((*id).to_string(), format!("{id} - {desc}")))
                .collect()
        };
        if self.lost_features && !out.iter().any(|(id, _)| id.eq_ignore_ascii_case("m07a")) {
            out.push((
                "m07a".to_string(),
                "m07a - Lost Construction (Orphan Vault)".to_string(),
            ));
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

    pub fn handle_escape(&mut self) {
        if self.ingame_chat_open {
            self.ingame_chat_open = false;
            self.chat_input.clear();
            self.dirty = true;
            return;
        }
        if self.rebinding_key.is_some() {
            self.rebinding_key = None;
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
        } else if self.screen != ShellScreen::Main {
            self.screen = ShellScreen::Main;
            self.dirty = true;
        } else if self.has_launched_game {
            self.open = false;
            self.dirty = true;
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
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_one() -> f32 {
    1.0
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ShellPersistedSettings {
    pub player_name: String,
    #[serde(default)]
    pub server_base_url: Option<String>,
    pub graphics_preset: u8,
    pub realism_bits: u32,
    pub fog_1999: bool,
    pub car_shine: bool,
    pub water_reflections: bool,
    pub lens_flares: bool,
    pub mirror_enabled: bool,
    pub show_helper_banners: bool,
    pub sfx_volume: f32,
    pub music_volume: f32,
    pub muted: bool,
    pub lost_features: bool,
    #[serde(default)]
    pub profanity_vo: bool,
    #[serde(default = "default_true")]
    pub subtitles_enabled: bool,
    #[serde(default = "default_true")]
    pub bail_out_dive: bool,
    #[serde(default = "default_one")]
    pub particle_detail: f32,
    #[serde(default)]
    pub vehicle_vdf: Option<String>,
    #[serde(default)]
    pub variant_idx: Option<usize>,
    #[serde(default)]
    pub paint: Option<String>,
    #[serde(default)]
    pub keybindings_json: Option<String>,
    #[serde(default)]
    pub completed_missions: Vec<String>,
    #[serde(default)]
    pub last_trip_mission: Option<String>,
    #[serde(default)]
    pub trip_save_slots: Vec<Option<TripSaveSlot>>,
}

impl ShellPersistedSettings {
    #[cfg(target_arch = "wasm32")]
    const STORAGE_KEY: &'static str = "open82_settings_v1";

    #[cfg(not(target_arch = "wasm32"))]
    fn native_path(game_dir: Option<&PathBuf>) -> Option<PathBuf> {
        if let Some(dir) = game_dir {
            return Some(dir.join("open82_settings.json"));
        }
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .map(|h| h.join(".config").join("open82").join("settings.json"))
    }

    pub fn load(game_dir: Option<&PathBuf>) -> Option<Self> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = game_dir;
            let raw = web_sys::window()
                .and_then(|w| w.local_storage().ok().flatten())
                .and_then(|s| s.get_item(Self::STORAGE_KEY).ok().flatten())?;
            serde_json::from_str(&raw).ok()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = Self::native_path(game_dir)?;
            let raw = std::fs::read_to_string(path).ok()?;
            serde_json::from_str(&raw).ok()
        }
    }

    pub fn save(&self, game_dir: Option<&PathBuf>) {
        let Ok(raw) = serde_json::to_string_pretty(self) else {
            return;
        };
        #[cfg(target_arch = "wasm32")]
        {
            let _ = game_dir;
            if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
            {
                let _ = storage.set_item(Self::STORAGE_KEY, &raw);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let Some(path) = Self::native_path(game_dir) {
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(path, raw);
            }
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
        assert_eq!(r99_parsed.use_special, KeyCode::ControlLeft);

        // Wave 194: 6-slot Trip Campaign save/load serialization roundtrip
        let slot = TripSaveSlot {
            mission: "t06".to_string(),
            completed: vec!["t01".into(), "t03".into(), "t04".into(), "t05".into()],
        };
        let raw = serde_json::to_string(&slot).unwrap();
        let back: TripSaveSlot = serde_json::from_str(&raw).unwrap();
        assert_eq!(back, slot);
    }
}
