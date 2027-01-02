type MissionResultCell = std::sync::Mutex<Option<(bool, Option<String>)>>;
static SHARED_OUTBOUND_MP: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> =
    std::sync::OnceLock::new();
static SHARED_MISSION_RESULT: std::sync::OnceLock<MissionResultCell> = std::sync::OnceLock::new();

pub(crate) fn push_mission_result(succeeded: bool, quip: Option<String>) {
    *SHARED_MISSION_RESULT
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap() = Some((succeeded, quip));
}

pub(crate) fn take_mission_result() -> Option<(bool, Option<String>)> {
    SHARED_MISSION_RESULT
        .get()
        .and_then(|l| l.lock().unwrap().take())
}

/// Takes a mission's end out of the events, which the next physics step would throw away.
pub(crate) fn drain_immediate_mission_results(session: &mut SimSession) {
    session.events.retain(|ev| {
        if let SimEvent::MissionResult { succeeded, quip } = ev {
            push_mission_result(*succeeded, quip.clone());
            return false;
        }
        true
    });
}

/// IMLAME ends the mission between two physics steps.
pub(crate) fn type_cheat(session: &mut SimSession, code: &str) -> String {
    let answer = session.apply_cheat_code(code);
    drain_immediate_mission_results(session);
    answer
}

pub(crate) fn queue_outbound_mp_json(json: String) {
    SHARED_OUTBOUND_MP
        .get_or_init(|| std::sync::Mutex::new(Vec::new()))
        .lock()
        .unwrap()
        .push(json);
}

pub(crate) fn drain_outbound_mp_json() -> Vec<String> {
    let Some(q) = SHARED_OUTBOUND_MP.get() else {
        return Vec::new();
    };
    std::mem::take(&mut *q.lock().unwrap())
}

pub(crate) fn build_mode_sync_packet_json(session: &SimSession) -> String {
    let mr = &session.mode_runtime;
    let trouts_json: Vec<serde_json::Value> = mr
        .trouts
        .iter()
        .map(|t| {
            serde_json::json!({
                "team": t.team,
                "carrier": t.carrier_vehicle_id.map(|id| session.to_wire_vid(id)),
                "pos": [t.position.x, t.position.y, t.position.z],
                "at_home": t.at_home,
            })
        })
        .collect();
    let potato_json = mr
        .potato
        .as_ref()
        .map(|p| {
            serde_json::json!({
                "carrier": p.carrier_vehicle_id.map(|id| session.to_wire_vid(id)),
                "timer": p.timer,
            })
        })
        .unwrap_or(serde_json::Value::Null);
    let scores_json: Vec<serde_json::Value> = mr
        .scores
        .iter()
        .map(|s| {
            let (net_kills, net_saves) = mr.net_kills_and_saves(s);
            // A late joiner knows nothing else about somebody who already left.
            let (name, vehicle) = if s.disconnected {
                (s.player_name.as_str(), s.vehicle_name.as_str())
            } else {
                ("", "")
            };
            serde_json::json!({
                "vid": session.to_wire_vid(s.vehicle_id),
                "name": name,
                "vehicle": vehicle,
                "team": s.team,
                "gone": s.disconnected,
                "score": s.score,
                "kills": s.kills,
                "net_kills": net_kills,
                "deaths": s.deaths,
                "catches": s.catches,
                "saves": s.saves,
                "net_saves": net_saves,
                "laps": s.laps,
                "next_checkpoint": s.next_checkpoint,
                "last_lap_secs": s.last_lap_secs,
                "race_secs": mr.race.as_ref().and_then(|r| r.completed_lap_secs.get(&s.vehicle_id)),
                "lap_start": s.lap_start_time,
                "cash": s.cash,
                "wins": s.wins,
                "losses": s.losses,
                "carries": s.carries,
                "time_in_game": s.time_in_game,
            })
        })
        .collect();
    let remaining_sec = mr
        .match_exit_deadline
        .map(|d| (d - f64::from(mr.match_time)).max(0.0));
    let result = mr.result.clone().filter(|_| mr.match_over).map(|mut end| {
        end.vehicle_id = session.to_wire_vid(end.vehicle_id);
        end
    });
    serde_json::json!({
        "type": "mode_sync",
        "result": result,
        "mode": mr.mode.slug(),
        "team_count": mr.team_count,
        "team_scores": mr.team_scores,
        "banner": mr.status_banner,
        "match_over": mr.match_over,
        "match_exit_due": mr.match_exit_due(),
        "match_exit_remaining_sec": remaining_sec,
        "match_time": mr.match_time,
        "trouts": trouts_json,
        "potato": potato_json,
        "scores": scores_json,
    })
    .to_string()
}

pub mod base_signs;
mod bends;
mod free_eye;
#[cfg(not(target_arch = "wasm32"))]
mod gamepad;
pub mod ground_strips;
pub mod knocked;
mod lost_blast;
mod lost_plants;
mod mouse_keys;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_dialog;
pub mod pad_map;
pub mod preload;
pub mod puffs;
pub mod rubble;
pub mod scene;
pub mod screen_drops;
pub mod shell;
mod shock_ring;
pub mod storm_bolt;
pub mod strikes;
mod weather;
pub mod wrecks;

use std::collections::HashMap;
#[cfg(any(target_arch = "wasm32", test))]
use std::collections::HashSet;
use std::sync::Arc;
#[cfg(target_arch = "wasm32")]
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
use bevy::anti_alias::fxaa::Fxaa;
use bevy::asset::RenderAssetUsages;
use bevy::audio::{AudioSink, AudioSource};
#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
use bevy::camera::CameraMainTextureUsages;
use bevy::camera::CameraProjection;
use bevy::camera::primitives::Frustum;
use bevy::camera::{CameraOutputMode, Hdr, Viewport};
#[cfg(not(target_arch = "wasm32"))]
use bevy::core_pipeline::prepass::{
    DeferredPrepass, DepthPrepass, MotionVectorPrepass, NormalPrepass,
};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::light::EnvironmentMapLight;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
#[cfg(not(target_arch = "wasm32"))]
use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceReflections};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::post_process::effect_stack::{ChromaticAberration, Vignette};
#[cfg(not(target_arch = "wasm32"))]
use bevy::post_process::motion_blur::MotionBlur;
use bevy::prelude::*;
#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
use bevy::render::render_resource::TextureUsages;
use bevy::render::view::ColorGrading;
use bevy::shape::ViewFrustum;
#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
use bevy::solari::{
    pathtracer::{Pathtracer, PathtracingPlugin},
    prelude::{RaytracingMesh3d, SolariLighting, SolariPlugins},
};
#[cfg(target_arch = "wasm32")]
use i82_audio::mode_announcer_vo;
use i82_audio::{
    EngineAudioMarker, I82AudioBank, MusicAudioMarker, NativeWorldLoopMarker, RoadNoiseAudioMarker,
    SkidAudioMarker, StickyAudioMarker, TireLoopMix, WeaponLoopAudioMarker,
    component_damage_wav_opt, engine_wav_for_tier, ensure_level_music, hot_potato_alarm_wav,
    is_looping_weapon_wav, level_ambient_wav, mode_announcement_wav, ped_footstep_wav_opt,
    play_one_shot, resolve_tire_loop_mix, rollover_scrape_wav, select_sticky_loop,
    sync_engine_and_skid_audio, sync_sticky_audio,
};
#[cfg(not(target_arch = "wasm32"))]
use i82_audio::{WorldLoopVoice, sync_native_world_loops};
use i82_formats::ascii::{decode_i82_text, parse_cdf, parse_msa, parse_vdf};
use i82_formats::image_fmt::{decode_bmp, decode_tga};
use i82_formats::mrm::MrmTerrain;
use i82_formats::sbx::SbxModel;
use i82_render::model::{
    HANDGUN_READY, ModelLod, ShardKind, composite_cockpit_radar_panel,
    composite_cockpit_weapons_panel, composite_cockpit_windshield, resolve_sbx_bytes,
    sample_sbx_clip, sample_sbx_clip_clamped, sample_uv_offsets, sample_vehicle_handgun,
    sbx_clip_duration, spawn_sbx_animated_rig, spawn_sbx_damage_shards, spawn_sbx_model,
    spawn_sbx_model_opts, spawn_vehicle, spawn_vehicle_chunks, spawn_vehicle_pov_handgun,
    spawn_vehicle_with_cockpit_opt, spawn_vehicle_with_lod, update_cockpit_gauge_mesh,
};
use i82_render::realism::{
    AerialHaze, DYNAMIC_LIGHT_SLOTS, DynamicLightSource, cinematic_components, fire_flicker,
    linear_fog_range, select_dynamic_lights,
};
use i82_render::scene::spawn_arena;
use i82_render::sky::{UndergroundLightingConfig, blend_light, build_distance_fog};
use i82_render::texture::TextureCache;
use i82_render::{
    AmbientPropAnimNode, AnimatedWater, ArenaRoot, ArenaSkyEnvironmentMap, BreakablePropVisual,
    BunkerTurret, BunkerVisual, FirstPersonPedArm, GateAnimNode, GatePropVisual, HandgunSide,
    I82RenderConfig, LampKind, LoadedArenaSummary, MissionActorVisual, PlanarWaterMaterial,
    PlanarWaterPlugin, PlanarWaterUniform, RetailReflectionEnvironmentMap, SbxAnimatedNode,
    SbxEyeSocket, SbxUvAnim, SkyFollowCamera, StreetLampGlow, SwitchAnimNode, TrafficLightLens,
    TrafficLightVisual, VehicleCockpitVpit, VehicleExteriorBody, VehicleHeadlightProjector,
    VehicleLamp, VehicleMortar, VehiclePaintMesh, VehiclePaintSurface, VehiclePovHandgunRig,
    VehicleRobotFoot, VehicleRobotLimb, VehicleRotorBlade, VehicleSteeringWheel, VehicleWheel,
    WaterBlocks, WaterReflectionCamera, WaterReflectionTarget, build_opaque_paint_image_from_rgba,
    compute_reflected_camera_transform, create_water_reflection_target, decode_raw_rgba_for_paint,
    main_camera_render_layers, raycast_bdy_paint_uv, spawn_water_reflection_camera,
    stamp_paint_damage_rgba, water_surface_render_layers,
};
use i82_sim::modes::GameMode;
use i82_sim::pedestrian::{ControlMode, HANDGUN_INTERVAL, ROLL_DURATION};
use i82_sim::vehicle::VehicleState;
use i82_sim::weapons::{BlastLook, HazardKind, SimEvent, WeaponClass};
use i82_sim::{CameraMode, FIXED_DT, PlayerCommand, SimSession};
use i82_ui::{
    DrivingHudPlugin, HudArtwork, HudState, LensFlareOverlayState, MAX_LAMP_FLARES,
    RearViewMirrorCamera, RetailHudOverlays, WorldNameLabel, WorldNameLabels,
    retail_weapon_icon_slot, world_label_font_size, world_label_team_color,
};
use i82_vfs::{LayeredVfs, MemoryOverlayProvider, VfsProvider};

pub const SHIPPED_ARENAS: &[&str] = &[
    "m01", "m02", "m03", "m04", "m05", "m06", "m07", "m08", "m09", "m10", "m11", "m12", "m13",
    "m14", "m15",
];

#[derive(Debug, Clone)]
pub struct CameraOverride {
    pub pos: Vec3,
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

#[derive(Debug, Clone)]
pub struct ClientLaunchConfig {
    pub level: String,
    pub vehicle_showcase: Option<String>,
    pub camera_override: Option<CameraOverride>,
    pub look_at: Option<Vec3>,
    pub initial_camera_mode: CameraMode,
    pub initial_game_mode: GameMode,
    pub initial_keybindings: KeyBindings,
    pub bots_enabled: bool,
    pub render_config: I82RenderConfig,
    pub window_size: (u32, u32),
    pub start_in_menu: bool,
    pub debug_overlay: bool,
    pub resolved_game_dir: Option<std::path::PathBuf>,
}

impl Default for ClientLaunchConfig {
    fn default() -> Self {
        Self {
            level: "m10".to_string(),
            vehicle_showcase: None,
            camera_override: None,
            look_at: None,
            initial_camera_mode: CameraMode::Chase,
            initial_game_mode: GameMode::CaptureTheTrout,
            initial_keybindings: KeyBindings::default(),
            bots_enabled: true,
            render_config: I82RenderConfig {
                spawn_static_vehicles: false,
                ..default()
            },
            window_size: (1280, 720),
            start_in_menu: false,
            debug_overlay: false,
            resolved_game_dir: None,
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct DebugOverlayState {
    pub enabled: bool,
    pub fps_ema: f32,
}

impl Default for DebugOverlayState {
    fn default() -> Self {
        Self {
            enabled: false,
            fps_ema: 60.0,
        }
    }
}

#[derive(Component)]
pub struct DebugOverlayRoot;

#[derive(Component)]
pub struct DebugOverlayText;

#[allow(clippy::too_many_arguments)]
pub fn sync_debug_overlay_system(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut dbg: ResMut<DebugOverlayState>,
    active_sim: Option<Res<ActiveSim>>,
    render_cfg: Res<I82RenderConfig>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    mut root_q: Query<(Entity, &mut Visibility), With<DebugOverlayRoot>>,
    mut text_q: Query<&mut Text, With<DebugOverlayText>>,
) {
    if keys.just_pressed(KeyCode::F9) {
        dbg.enabled = !dbg.enabled;
    }
    let dt = time.delta_secs();
    if dt > 0.0001 {
        let inst_fps = (1.0 / dt).clamp(1.0, 999.0);
        dbg.fps_ema = dbg.fps_ema * 0.90 + inst_fps * 0.10;
    }

    if !dbg.enabled {
        for (_, mut vis) in &mut root_q {
            *vis = Visibility::Hidden;
        }
        return;
    }

    let preset = crate::shell::state::GraphicsPreset::from_config(&render_cfg).short_label();
    let backend = if cfg!(target_arch = "wasm32") {
        "WASM/WebGL2"
    } else if render_cfg.hardware_raytracing {
        "Native/Vulkan-RT"
    } else {
        "Native/WGPU"
    };
    let status_line = shell
        .as_deref()
        .and_then(|s| s.loading_error.as_deref().or(s.status_message.as_deref()))
        .unwrap_or("OK");
    let sim_line = if let Some(sim) = active_sim.as_deref() {
        let mode = sim.session.mode_runtime.mode.label();
        let veh_count = sim.session.vehicles.len();
        if let Some(pidx) = sim.session.player_vehicle_index() {
            let v = &sim.session.vehicles[pidx];
            let mph = v.velocity.length() * 2.23694;
            format!(
                "Arena: {} | Mode: {mode} | Cam: {:?}\nCar: {} ({:.1} MPH, gnd={})\nVehicles: {veh_count} | SimTime: {:.1}s\n{}",
                sim.session.world.level_name,
                sim.cam_mode,
                v.spec.vdf_file,
                mph,
                v.grounded,
                sim.session.sim_time,
                v.telemetry(),
            )
        } else {
            let p = &sim.session.pedestrian;
            format!(
                "Arena: {} | Mode: {mode} | Cam: {:?}\nOn Foot (gnd={}) | Pos: ({:.1}, {:.1}, {:.1})\nVehicles: {veh_count} | SimTime: {:.1}s",
                sim.session.world.level_name,
                sim.cam_mode,
                p.grounded,
                p.position.x,
                p.position.y,
                p.position.z,
                sim.session.sim_time
            )
        }
    } else {
        let menu = shell
            .as_deref()
            .map(|s| format!("{:?}", s.screen))
            .unwrap_or_else(|| "Boot".to_string());
        format!("Arena: none (Menu: {menu})")
    };
    let frame_ms = if dbg.fps_ema > 0.1 {
        1000.0 / dbg.fps_ema
    } else {
        0.0
    };
    let body = format!(
        "OPEN82 DEBUG [F9 toggle] | {backend} | GFX: {preset}\nFPS: {:.1} ({:.1} ms)\n{sim_line}\nStatus: {status_line}",
        dbg.fps_ema, frame_ms
    );

    if root_q.is_empty() {
        commands
            .spawn((
                DebugOverlayRoot,
                GlobalZIndex(999),
                BackgroundColor(Color::srgba(0.02, 0.04, 0.08, 0.84)),
                BorderColor::all(Color::srgba(0.32, 0.90, 0.56, 0.85)),
                Node {
                    position_type: PositionType::Absolute,
                    top: Val::Px(8.0),
                    left: Val::Px(176.0),
                    padding: UiRect::axes(Val::Px(10.0), Val::Px(7.0)),
                    border: UiRect::all(Val::Px(1.0)),
                    ..default()
                },
            ))
            .with_children(|p| {
                p.spawn((
                    DebugOverlayText,
                    Text::new(body),
                    TextFont {
                        font_size: FontSize::Px(11.5),
                        ..default()
                    },
                    TextColor(Color::srgb(0.55, 0.98, 0.68)),
                ));
            });
    } else {
        for (_, mut vis) in &mut root_q {
            *vis = Visibility::Visible;
        }
        for mut txt in &mut text_q {
            txt.0 = body.clone();
        }
    }
}

#[derive(Resource, Clone)]
pub struct ActiveVfs {
    pub provider: Arc<dyn VfsProvider>,
    pub overlay: Arc<MemoryOverlayProvider>,
}

#[derive(Resource, Clone)]
pub struct LaunchConfigRes(pub ClientLaunchConfig);

#[derive(Resource, Default)]
pub struct PendingSceneReload {
    pub next_level: Option<String>,
    pub next_mode: Option<GameMode>,
    pub next_vehicle_vdf: Option<String>,
    pub clear_vehicle_vdf: bool,
    pub next_custom_vdf: Option<String>,
    pub clear_custom_vdf: bool,
    pub next_solo_bots: Option<usize>,
    pub next_ai_skill: Option<u8>,
    pub next_time_limit_min: Option<u32>,
    pub next_condition_limit: Option<u32>,
    pub next_low_gravity: Option<bool>,
    pub next_land_mines: Option<bool>,
    pub next_weather: Option<i82_formats::ascii::WeatherKind>,
    pub next_custom_ai_roster: Option<Vec<i82_sim::CustomBotConfig>>,
    pub clear_custom_ai_roster: bool,
    /// A game saved in the middle, to go on with once its level stands again.
    pub next_moment: Option<shell::moment::Moment>,
}

/// Cutting lasers and flame throwers work on every tick. Ten `fire` and `damage` messages a
/// second carry the same, and the damage is added up in between. Laser flares are capped too.
#[derive(Debug, Default, Clone)]
pub struct StreamMpCoalescer {
    last_fire_sent: HashMap<(u32, WeaponClass), f32>,
    last_flare_spawned: HashMap<u32, f32>,
    /// Damage so far with the times of the first and the last hit.
    pending_damage: Vec<(StreamHit, f32, f32, f32)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamHit {
    pub attacker_id: u32,
    pub target_id: u32,
    pub class: WeaponClass,
    pub is_bot: bool,
    pub person: bool,
}

impl StreamMpCoalescer {
    pub const MP_INTERVAL_SECS: f32 = 0.10;
    pub const FLARE_INTERVAL_SECS: f32 = 0.08;
    const IDLE_FLUSH_SECS: f32 = 0.025;

    pub fn is_stream(class: WeaponClass) -> bool {
        matches!(class, WeaponClass::Laser | WeaponClass::Flame)
    }

    /// Every mount of a car that fires in the same tick gets through.
    pub fn allow_fire(&mut self, vehicle_id: u32, class: WeaponClass, sim_time: f32) -> bool {
        let key = (vehicle_id, class);
        if let Some(&prev) = self.last_fire_sent.get(&key)
            && sim_time > prev
            && (sim_time - prev) < Self::MP_INTERVAL_SECS - 1e-4
        {
            return false;
        }
        self.last_fire_sent.insert(key, sim_time);
        true
    }

    pub fn allow_flare(&mut self, vehicle_id: u32, sim_time: f32) -> bool {
        if let Some(&prev) = self.last_flare_spawned.get(&vehicle_id)
            && sim_time >= prev
            && (sim_time - prev) < Self::FLARE_INTERVAL_SECS - 1e-4
        {
            return false;
        }
        self.last_flare_spawned.insert(vehicle_id, sim_time);
        true
    }

    pub fn record_damage(&mut self, hit: StreamHit, damage: f32, sim_time: f32) {
        if damage <= 0.0 {
            return;
        }
        if let Some(e) = self.pending_damage.iter_mut().find(|e| e.0 == hit) {
            e.1 += damage;
            e.3 = sim_time;
        } else {
            self.pending_damage.push((hit, damage, sim_time, sim_time));
        }
    }

    /// Hits whose 0.1 s are over, or that stopped more than two ticks ago.
    pub fn flush_due_damage(&mut self, sim_time: f32) -> Vec<(StreamHit, f32)> {
        let mut out = Vec::new();
        self.pending_damage.retain(|&(hit, damage, first, last)| {
            let due = sim_time < first
                || sim_time - first >= Self::MP_INTERVAL_SECS - 1e-4
                || sim_time - last >= Self::IDLE_FLUSH_SECS;
            if due {
                out.push((hit, damage));
            }
            !due
        });
        out
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What was already in ruins when this session began, in a saved game or a running match. It is
/// drawn that way, without blowing up again.
#[derive(Default)]
pub struct OldRuins {
    pub props: std::collections::HashSet<u32>,
    cars: std::collections::HashSet<u32>,
    until: f32,
}

impl OldRuins {
    pub fn of(session: &SimSession) -> Self {
        let broken = session.world.breakables.iter().filter(|p| p.broken);
        let wrecks = session.vehicles.iter().filter(|v| v.destroyed);
        Self {
            props: broken.map(|p| p.prop_id).collect(),
            cars: wrecks.map(|v| v.id).collect(),
            until: session.sim_time + 1.0,
        }
    }

    fn holds_car(&self, id: u32, now: f32) -> bool {
        now < self.until && self.cars.contains(&id)
    }
}

/// The marks on each car since its last new paint, with that paint's number.
pub type PaintHits = HashMap<u32, (u32, Vec<i82_sim::vehicle::PaintDentHit>)>;

#[derive(Resource)]
pub struct ActiveSim {
    pub session: SimSession,
    pub old_ruins: OldRuins,
    pub paint_hits: PaintHits,
    /// Set by a load until the shell has given the room's rules to this session.
    pub fresh: bool,
    /// Enter was pressed on the finished match: show the results now.
    pub results_now: bool,
    /// Set while the mouse steers.
    pub mouse_steer: Option<f32>,
    /// Held still by the pause key.
    pub frozen: bool,
    pub cam_mode: CameraMode,
    /// Which of the four F4 views is showing.
    pub cinematic_view: u8,
    /// F3 pressed again: from the target back at the own car.
    pub target_view_swapped: bool,
    /// Which way round the target view was last drawn.
    pub target_view_drawn: Option<bool>,
    pub from_above: f32,
    /// Lost Feature: looking ahead through the binoculars.
    pub binoculars: bool,
    /// The eyes of the walking figure, from its feet and facing ahead.
    pub ped_eye: Option<Vec3>,
    /// How far the gun arm of the walking player is turned: 1 to the left, -1 to the right.
    pub ped_arm: f32,
    /// How far the chase view has swung round the walking player.
    pub ped_look: Option<f32>,
    /// Lost Feature: the car the view follows instead of the player's own.
    pub watching: Option<u32>,
    /// Lost Feature: how far back the chase view stands, 1 being the original's distance.
    pub chase_distance: f32,
    /// How long the gun of the first-person view has been falling.
    arm_dead_secs: f32,
    /// Lost Feature: the view nobody could switch on.
    pub free_eye: Option<free_eye::FreeEye>,
    /// Where the burnt body of the player's own car is, as long as the player is dead.
    own_wreck: Option<Vec3>,
    eye_keys: free_eye::EyeKeys,
    /// The player has just let go of a distance key.
    pub chase_distance_chosen: bool,
    /// How long the own car has been lying on its roof.
    pub on_roof_for: f32,
    /// The scores were opened for the finished match.
    scores_at_end: bool,
    /// Heading of the view that circles the car when a match is over.
    pub match_end_yaw: f32,
    pub accumulator: f32,
    pub arena_root: Entity,
    skid_tracks: HashMap<(u32, usize), SkidStrip>,
    pub prev_vehicle_poses: HashMap<u32, (Vec3, Quat)>,
    pub prev_ped_pose: (Vec3, f32),
    pending_ped_input: i82_sim::pedestrian::PedestrianInput,
    pub chase_yaw: f32,
    /// How far the chase camera is from the car, which only grows bit by bit.
    chase_reach: Option<f32>,
    pub chase_pitch: f32,
    pub show_scoreboard: bool,
    pub show_wireframe_map: bool,
    pub mp_status: String,
    pub pending_sbx_explosions: Vec<(Vec3, f32)>,
    /// Looping guns of others, with the time and the place of their last shot.
    gun_loops: HashMap<(u32, String), (f32, Vec3)>,
    pub pending_muzzle_flashes: Vec<(Vec3, Quat, u8)>,
    pub pending_water_wakes: Vec<(Vec3, Vec3)>,
    /// Wave 142A/B (R2): vehicle-local `paintdmg.tga` hit queue captured per fixed sim step.
    pub pending_paint_dents: Vec<(u32, i82_sim::vehicle::PaintDentHit)>,
    /// Wave 142A/B (H4): periodic 30 s retail score ticker string captured per fixed sim step.
    pub pending_score_ticker: Option<String>,
    pub last_banner_text: String,
    pub prev_internal_damage: [f32; 4],
    pub respawn_armed_until: f32,
    pad_special_held: bool,
    /// Seconds spent dead while waiting for the player to ask for a respawn.
    dead_for: f32,
    pub prev_in_water: bool,
    /// Lap and next checkpoint of the player.
    pub prev_race_gate: Option<(u32, usize)>,
    pub prev_contacts: Option<std::collections::BTreeSet<u32>>,
    pub prev_player_ignition: Option<(u32, bool, f32)>,
    pub prev_player_siren_active: bool,
    pub cranking_active: bool,
    pub last_potato_beep_time: f32,
    pub underground_blend: f32,
    pub look_yaw_offset: f32,
    /// Where the driver's head has turned to: F1 follows the keys with a delay.
    pub cockpit_look: f32,
    handgun: PovHandgun,
    pub gamepad_input: Option<(f32, f32, f32, bool, bool, bool, bool)>,
    /// Right stick as `(x, y)`, y up.
    pub gamepad_look: (f32, f32),
    /// Controller shake wanted by the last tick: strong motor, weak motor, milliseconds.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) rumble: Option<(f32, f32, u32)>,
    /// Eased keyboard `[throttle, brake]`, see [`ease_key_pedal`].
    pub key_pedals: [f32; 2],
    pub pending_actions: Vec<String>,
    pub env_sound_timers: Vec<f32>,
    /// Positional looping `.msa` `Object_Header` `Sticky_Sound` emitters (`(pos, wav, radius)`).
    pub sticky_sounds: Vec<(Vec3, String, f32)>,
    pub persisted_custom_vdf: Option<String>,
    /// The car equipped during an online match, for the next respawn.
    pub next_build: Option<String>,
    pub persisted_vehicle_vdf: Option<String>,
    pub persisted_time_limit_min: u32,
    pub persisted_condition_limit: u32,
    pub persisted_team_count: u8,
    pub persisted_potato_timer_sec: u32,
    pub persisted_ai_skill: u8,
    pub persisted_solo_bot_count: Option<usize>,
    pub persisted_custom_ai_roster: Option<Vec<i82_sim::CustomBotConfig>>,
    pub thunder_timer: f32,
    pub thunder_flash_timer: f32,
    pub thunder_sound_delay: f32,
    pub keybindings: KeyBindings,
    pub scene: scene::Scene,
    pub subtitles: i82_formats::ascii::SubtitleTable,
    pub stream_mp: StreamMpCoalescer,
}

#[derive(Debug, Clone)]
pub struct KeyBindings {
    pub accelerate: KeyCode,
    pub brake: KeyCode,
    pub steer_left: KeyCode,
    pub steer_right: KeyCode,
    pub handbrake: KeyCode,
    pub fire: KeyCode,
    pub use_special: KeyCode,
    pub cycle_weapon: KeyCode,
    pub cycle_special: KeyCode,
    pub group_weapons: KeyCode,
    pub target_enemy: KeyCode,
    pub target_friendly: KeyCode,
    pub handgun: KeyCode,
    pub horn: KeyCode,
    pub exit_enter: KeyCode,
    pub map: KeyCode,
    pub start_engine: KeyCode,
    pub headlights: KeyCode,
    pub poetry: KeyCode,
    pub respawn: KeyCode,
    pub mute_audio: KeyCode,
    pub ped_roll_left: KeyCode,
    pub ped_roll_right: KeyCode,
    pub hardpoints: [KeyCode; 6],
    pub specials: [KeyCode; 5],
    pub view_interior: KeyCode,
    pub view_chase: KeyCode,
    pub view_target: KeyCode,
    pub view_cinematic: KeyCode,
    pub look_left: KeyCode,
    pub look_right: KeyCode,
    pub look_back: KeyCode,
    pub show_scores: KeyCode,
    pub chat: KeyCode,
    pub team_chat: KeyCode,
    /// Named in the original's key list, but it did nothing there.
    pub binoculars: KeyCode,
    /// "View Next Entity", "View Last Entity" and "Track Distance Plus"/"Minus": programmed in 1999
    /// (0x100c415b, 0x100f812a), but left out of its key list.
    pub view_next: KeyCode,
    pub view_last: KeyCode,
    pub view_farther: KeyCode,
    pub view_nearer: KeyCode,
    /// Stands still without a menu, alone only (0x100d7e9a).
    pub pause: KeyCode,
    /// "Shift LOD Down" and "Up" (0x100d91d4) had no key in 1999. One key does both here.
    pub slow_motion: KeyCode,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self {
            accelerate: KeyCode::KeyW,
            brake: KeyCode::KeyS,
            steer_left: KeyCode::KeyA,
            steer_right: KeyCode::KeyD,
            handbrake: KeyCode::ShiftLeft,
            fire: KeyCode::Space,
            use_special: KeyCode::KeyE,
            cycle_weapon: KeyCode::Tab,
            cycle_special: KeyCode::KeyQ,
            group_weapons: KeyCode::KeyG,
            target_enemy: KeyCode::KeyT,
            target_friendly: KeyCode::KeyY,
            handgun: KeyCode::KeyK,
            horn: KeyCode::KeyH,
            exit_enter: KeyCode::KeyX,
            map: KeyCode::KeyM,
            start_engine: KeyCode::KeyI,
            headlights: KeyCode::KeyL,
            poetry: KeyCode::KeyP,
            respawn: KeyCode::KeyR,
            mute_audio: KeyCode::KeyU,
            ped_roll_left: KeyCode::Numpad7,
            ped_roll_right: KeyCode::Numpad9,
            hardpoints: [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
            ],
            specials: [
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
                KeyCode::Digit0,
                KeyCode::Minus,
            ],
            view_interior: KeyCode::F1,
            view_chase: KeyCode::F2,
            view_target: KeyCode::F3,
            view_cinematic: KeyCode::F4,
            look_left: KeyCode::BracketLeft,
            look_right: KeyCode::BracketRight,
            look_back: KeyCode::KeyV,
            show_scores: KeyCode::Delete,
            chat: KeyCode::PageDown,
            team_chat: KeyCode::End,
            binoculars: KeyCode::KeyO,
            view_next: KeyCode::Period,
            view_last: KeyCode::Comma,
            view_farther: KeyCode::NumpadAdd,
            view_nearer: KeyCode::NumpadSubtract,
            pause: KeyCode::Pause,
            slow_motion: KeyCode::Backslash,
        }
    }
}

impl KeyBindings {
    /// Retail 1999 `bindings.def` Numpad driving preset (Numpad 8/2/4/6 drive, Arrows look,
    /// Space fires, Right Alt uses and Right Shift cycles specials, Z handbrake, S ignition).
    pub fn retail_1999() -> Self {
        Self {
            accelerate: KeyCode::Numpad8,
            brake: KeyCode::Numpad2,
            steer_left: KeyCode::Numpad4,
            steer_right: KeyCode::Numpad6,
            handbrake: KeyCode::KeyZ,
            fire: KeyCode::Space,
            use_special: KeyCode::AltRight,
            cycle_weapon: KeyCode::Enter,
            cycle_special: KeyCode::ShiftRight,
            group_weapons: KeyCode::KeyG,
            target_enemy: KeyCode::KeyE,
            target_friendly: KeyCode::KeyF,
            handgun: KeyCode::KeyK,
            horn: KeyCode::KeyH,
            exit_enter: KeyCode::KeyX,
            map: KeyCode::KeyM,
            start_engine: KeyCode::KeyS,
            headlights: KeyCode::KeyL,
            poetry: KeyCode::KeyP,
            respawn: KeyCode::KeyR,
            mute_audio: KeyCode::KeyU,
            ped_roll_left: KeyCode::Numpad7,
            ped_roll_right: KeyCode::Numpad9,
            hardpoints: [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
            ],
            specials: [
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
                KeyCode::Digit0,
                KeyCode::Minus,
            ],
            view_interior: KeyCode::F1,
            view_chase: KeyCode::F2,
            view_target: KeyCode::F3,
            view_cinematic: KeyCode::F4,
            look_left: KeyCode::ArrowLeft,
            look_right: KeyCode::ArrowRight,
            look_back: KeyCode::ArrowDown,
            show_scores: KeyCode::Delete,
            chat: KeyCode::PageDown,
            team_chat: KeyCode::End,
            binoculars: KeyCode::KeyO,
            view_next: KeyCode::Period,
            view_last: KeyCode::Comma,
            view_farther: KeyCode::NumpadAdd,
            view_nearer: KeyCode::NumpadSubtract,
            pause: KeyCode::Pause,
            slow_motion: KeyCode::Backslash,
        }
    }
}

macro_rules! key_names {
    ($($key:ident)*) => {
        pub fn parse_keycode_name(code: &str) -> Option<KeyCode> {
            match code.trim() {
                $(stringify!($key) => Some(KeyCode::$key),)*
                _ => None,
            }
        }

        /// `None` for a key which cannot be saved, and so cannot be bound.
        pub fn keycode_to_name(code: KeyCode) -> Option<&'static str> {
            match code {
                $(KeyCode::$key => Some(stringify!($key)),)*
                _ => None,
            }
        }
    };
}

key_names! {
    KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR
    KeyS KeyT KeyU KeyV KeyW KeyX KeyY KeyZ Space Tab Enter ShiftLeft ShiftRight ControlLeft
    ControlRight AltLeft AltRight ArrowUp ArrowDown ArrowLeft ArrowRight BracketLeft
    BracketRight Numpad0 Numpad1 Numpad2 Numpad3 Numpad4 Numpad5 Numpad6 Numpad7 Numpad8 Numpad9
    NumpadEnter NumpadAdd NumpadSubtract NumpadDecimal Semicolon Quote Comma Period Slash
    Backslash Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 Minus Equal
    F1 F2 F3 F4 F5 F6 F7 Delete End PageDown Escape F8 F9 F10 F11 F12 Insert Home PageUp
    Backspace CapsLock NumLock ScrollLock Pause PrintScreen NumpadMultiply NumpadDivide
    F21 F22 F23 F24 NumpadEqual NumpadComma Backquote IntlBackslash SuperLeft SuperRight ContextMenu
}

/// What is printed on the key: "W", "Left Shift", "Up Arrow".
pub fn key_label(code: KeyCode) -> String {
    if let Some(button) = mouse_keys::label(code) {
        return button.into();
    }
    let name = format!("{code:?}");
    let plain = name.trim_start_matches("Key").trim_start_matches("Digit");
    for side in ["Left", "Right"] {
        if let Some(key) = plain.strip_suffix(side)
            && matches!(key, "Shift" | "Control" | "Alt" | "Super" | "Bracket")
        {
            return format!("{side} {key}");
        }
    }
    if let Some(way) = plain.strip_prefix("Arrow") {
        return format!("{way} Arrow");
    }
    let mut out = String::new();
    for c in plain.chars() {
        let joins = out
            .chars()
            .last()
            .is_none_or(|p| p.is_uppercase() || p.is_ascii_digit());
        if (c.is_uppercase() || c.is_ascii_digit()) && !joins && !out.ends_with(' ') {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

impl KeyBindings {
    pub fn apply_json(&mut self, json: &str) {
        let get = |key: &str| -> Option<KeyCode> {
            let needle = format!("\"{key}\"");
            let pos = json.find(&needle)?;
            let rest = &json[pos + needle.len()..];
            let colon = rest.find(':')?;
            let after_colon = rest[colon + 1..].trim_start();
            let quoted = after_colon.strip_prefix('"')?;
            let end = quoted.find('"')?;
            parse_keycode_name(&quoted[..end])
        };
        if let Some(k) = get("accelerate") {
            self.accelerate = k;
        }
        if let Some(k) = get("brake") {
            self.brake = k;
        }
        if let Some(k) = get("steer_left") {
            self.steer_left = k;
        }
        if let Some(k) = get("steer_right") {
            self.steer_right = k;
        }
        if let Some(k) = get("handbrake") {
            self.handbrake = k;
        }
        if let Some(k) = get("fire") {
            self.fire = k;
        }
        if let Some(k) = get("use_special") {
            self.use_special = k;
        }
        if let Some(k) = get("cycle_weapon") {
            self.cycle_weapon = k;
        }
        if let Some(k) = get("cycle_special") {
            self.cycle_special = k;
        }
        if let Some(k) = get("group_weapons") {
            self.group_weapons = k;
        }
        if let Some(k) = get("target_enemy") {
            self.target_enemy = k;
        }
        if let Some(k) = get("target_friendly") {
            self.target_friendly = k;
        }
        if let Some(k) = get("handgun") {
            self.handgun = k;
        }
        if let Some(k) = get("horn") {
            self.horn = k;
        }
        if let Some(k) = get("exit_enter") {
            self.exit_enter = k;
        }
        if let Some(k) = get("map") {
            self.map = k;
        }
        if let Some(k) = get("start_engine") {
            self.start_engine = k;
        }
        if let Some(k) = get("headlights") {
            self.headlights = k;
        }
        if let Some(k) = get("poetry") {
            self.poetry = k;
        }
        if let Some(k) = get("respawn") {
            self.respawn = k;
        }
        if let Some(k) = get("mute_audio") {
            self.mute_audio = k;
        }
        if let Some(k) = get("ped_roll_left") {
            self.ped_roll_left = k;
        }
        if let Some(k) = get("ped_roll_right") {
            self.ped_roll_right = k;
        }
        for (i, name) in [
            "hardpoint_1",
            "hardpoint_2",
            "hardpoint_3",
            "hardpoint_4",
            "hardpoint_5",
            "hardpoint_6",
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(k) = get(name) {
                self.hardpoints[i] = k;
            }
        }
        for (i, name) in [
            "special_1",
            "special_2",
            "special_3",
            "special_4",
            "special_5",
        ]
        .into_iter()
        .enumerate()
        {
            if let Some(k) = get(name) {
                self.specials[i] = k;
            }
        }
        if let Some(k) = get("view_interior") {
            self.view_interior = k;
        }
        if let Some(k) = get("view_chase") {
            self.view_chase = k;
        }
        if let Some(k) = get("view_target") {
            self.view_target = k;
        }
        if let Some(k) = get("view_cinematic") {
            self.view_cinematic = k;
        }
        if let Some(k) = get("look_left") {
            self.look_left = k;
        }
        if let Some(k) = get("look_right") {
            self.look_right = k;
        }
        if let Some(k) = get("look_back") {
            self.look_back = k;
        }
        if let Some(k) = get("show_scores") {
            self.show_scores = k;
        }
        if let Some(k) = get("chat") {
            self.chat = k;
        }
        if let Some(k) = get("team_chat") {
            self.team_chat = k;
        }
        if let Some(k) = get("binoculars") {
            self.binoculars = k;
        }
        if let Some(k) = get("view_next") {
            self.view_next = k;
        }
        if let Some(k) = get("view_last") {
            self.view_last = k;
        }
        if let Some(k) = get("view_farther") {
            self.view_farther = k;
        }
        if let Some(k) = get("view_nearer") {
            self.view_nearer = k;
        }
        if let Some(k) = get("pause") {
            self.pause = k;
        }
        if let Some(k) = get("slow_motion") {
            self.slow_motion = k;
        }
    }

    pub fn to_json(&self) -> String {
        let f = |k: KeyCode| keycode_to_name(k).unwrap_or("KeyW");
        format!(
            "{{\n  \"accelerate\": \"{}\",\n  \"brake\": \"{}\",\n  \"steer_left\": \"{}\",\n  \"steer_right\": \"{}\",\n  \"handbrake\": \"{}\",\n  \"fire\": \"{}\",\n  \"use_special\": \"{}\",\n  \"cycle_weapon\": \"{}\",\n  \"cycle_special\": \"{}\",\n  \"group_weapons\": \"{}\",\n  \"target_enemy\": \"{}\",\n  \"target_friendly\": \"{}\",\n  \"handgun\": \"{}\",\n  \"horn\": \"{}\",\n  \"exit_enter\": \"{}\",\n  \"map\": \"{}\",\n  \"start_engine\": \"{}\",\n  \"headlights\": \"{}\",\n  \"poetry\": \"{}\",\n  \"respawn\": \"{}\",\n  \"mute_audio\": \"{}\",\n  \"ped_roll_left\": \"{}\",\n  \"ped_roll_right\": \"{}\",\n  \"hardpoint_1\": \"{}\",\n  \"hardpoint_2\": \"{}\",\n  \"hardpoint_3\": \"{}\",\n  \"hardpoint_4\": \"{}\",\n  \"hardpoint_5\": \"{}\",\n  \"hardpoint_6\": \"{}\",\n  \"special_1\": \"{}\",\n  \"special_2\": \"{}\",\n  \"special_3\": \"{}\",\n  \"special_4\": \"{}\",\n  \"special_5\": \"{}\",\n  \"view_interior\": \"{}\",\n  \"view_chase\": \"{}\",\n  \"view_target\": \"{}\",\n  \"view_cinematic\": \"{}\",\n  \"look_left\": \"{}\",\n  \"look_right\": \"{}\",\n  \"look_back\": \"{}\",\n  \"show_scores\": \"{}\",\n  \"chat\": \"{}\",\n  \"team_chat\": \"{}\",\n  \"binoculars\": \"{}\",\n  \"view_next\": \"{}\",\n  \"view_last\": \"{}\",\n  \"view_farther\": \"{}\",\n  \"view_nearer\": \"{}\",\n  \"pause\": \"{}\",\n  \"slow_motion\": \"{}\"\n}}\n",
            f(self.accelerate),
            f(self.brake),
            f(self.steer_left),
            f(self.steer_right),
            f(self.handbrake),
            f(self.fire),
            f(self.use_special),
            f(self.cycle_weapon),
            f(self.cycle_special),
            f(self.group_weapons),
            f(self.target_enemy),
            f(self.target_friendly),
            f(self.handgun),
            f(self.horn),
            f(self.exit_enter),
            f(self.map),
            f(self.start_engine),
            f(self.headlights),
            f(self.poetry),
            f(self.respawn),
            f(self.mute_audio),
            f(self.ped_roll_left),
            f(self.ped_roll_right),
            f(self.hardpoints[0]),
            f(self.hardpoints[1]),
            f(self.hardpoints[2]),
            f(self.hardpoints[3]),
            f(self.hardpoints[4]),
            f(self.hardpoints[5]),
            f(self.specials[0]),
            f(self.specials[1]),
            f(self.specials[2]),
            f(self.specials[3]),
            f(self.specials[4]),
            f(self.view_interior),
            f(self.view_chase),
            f(self.view_target),
            f(self.view_cinematic),
            f(self.look_left),
            f(self.look_right),
            f(self.look_back),
            f(self.show_scores),
            f(self.chat),
            f(self.team_chat),
            f(self.binoculars),
            f(self.view_next),
            f(self.view_last),
            f(self.view_farther),
            f(self.view_nearer),
            f(self.pause),
            f(self.slow_motion),
        )
    }

    /// Whether any action is on this key.
    pub fn uses(&self, code: KeyCode) -> bool {
        keycode_to_name(code).is_some_and(|name| self.to_json().contains(&format!(": \"{name}\"")))
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_from_file(path: &std::path::Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let mut kb = Self::default();
        kb.apply_json(&text);
        Some(kb)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn save_to_file(&self, path: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(path, self.to_json())
    }
}

/// The manual explains this; the original never says it in play.
const ROOF_HINT: &str = "On your roof? Get out, walk to the door and press the same key again.";
const RESPAWN_HINT: &str = "Press FIRE to get back in the fight.";

/// Keeps a remote peer or MP bot's scoreboard `vehicle_name` in sync with its loaded
/// `VehiclePhysicsSpec.name` after late-arriving stock/custom `.vdf` + `.cdf` assets resolve.
pub(crate) fn sync_remote_score_vehicle_name(session: &mut SimSession, vehicle_id: u32) {
    let Some(name) = session
        .vehicles
        .iter()
        .find(|v| v.id == vehicle_id)
        .map(|v| v.spec.name.trim())
        .filter(|n| !n.is_empty())
        .map(str::to_string)
    else {
        return;
    };
    if let Some(row) = session
        .mode_runtime
        .scores
        .iter_mut()
        .find(|r| r.vehicle_id == vehicle_id)
    {
        row.vehicle_name = name;
    }
}

/// Retail `simtext.txt` #92: local and remote players running around on foot show `"None"` in
/// the scoreboard Vehicle column (handling both solo vehicle ID `1` and MP `local_peer_id`).
pub(crate) fn apply_on_foot_scoreboard_labels(
    snap: &mut i82_sim::HudSnapshot,
    remote_peds: &[i82_sim::pedestrian::RemotePedestrian],
    local_peer_id: Option<u32>,
) {
    let local_on_foot = snap.control_mode == ControlMode::OnFoot;
    if remote_peds.is_empty() && !local_on_foot {
        return;
    }
    for row in &mut snap.scores {
        let is_local_on_foot =
            local_on_foot && (row.vehicle_id == 1 || local_peer_id == Some(row.vehicle_id));
        if is_local_on_foot || remote_peds.iter().any(|rp| rp.peer_id == row.vehicle_id) {
            row.vehicle_name = "None".to_string();
        }
    }
}

/// Deferred remote peer VDF payload tagged with both the server's monotonic connection epoch
/// (`conn_gen`) and `SimSession`'s local remote-peer generation (`sim_gen`, Wave 89B).
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Clone, Debug)]
pub(crate) struct PendingRemoteVdf {
    pub payload: String,
    pub is_custom: bool,
    pub conn_gen: u64,
    pub sim_gen: Option<u64>,
}

/// Advances the monotonic high-water connection generation for `peer_id`.
///
/// Returns `false` when `conn_gen != 0` is strictly older than the peer's latest known
/// generation (rejecting stale delayed callbacks from a prior connection that reused `peer_id`).
/// When `conn_gen` advances strictly forward, any deferred custom/stock VDF state from an older
/// generation is purged immediately.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn advance_peer_conn_gen(
    peer_id: u32,
    conn_gen: u64,
    peer_conn_gens: &mut HashMap<u32, u64>,
    pending_remote_vdfs: &mut HashMap<u32, PendingRemoteVdf>,
    custom_vdf_peers: &mut HashSet<u32>,
) -> bool {
    if conn_gen == 0 {
        return true;
    }
    let current = peer_conn_gens.get(&peer_id).copied().unwrap_or(0);
    if conn_gen < current {
        return false;
    }
    if conn_gen > current {
        peer_conn_gens.insert(peer_id, conn_gen);
        custom_vdf_peers.remove(&peer_id);
        if pending_remote_vdfs
            .get(&peer_id)
            .is_some_and(|e| e.conn_gen < conn_gen)
        {
            pending_remote_vdfs.remove(&peer_id);
        }
    }
    true
}

/// Purges stale deferred remote VDF retries for promoted host-owned MP bots (`1000..`) on
/// host migration so local AI bots are never overwritten or stuck in a per-frame retry loop.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn prune_promoted_bot_retries(
    bot_count: u8,
    is_host: bool,
    pending_remote_vdfs: &mut HashMap<u32, PendingRemoteVdf>,
    pending_mp_peers: &mut HashMap<u32, PendingRemotePeer>,
) {
    if !is_host {
        return;
    }
    let max_bot_id = 1000u32 + u32::from(bot_count);
    pending_remote_vdfs.retain(|&pid, _| !(1000..max_bot_id).contains(&pid));
    pending_mp_peers.retain(|&pid, _| !(1000..max_bot_id).contains(&pid));
}

/// Drops deferred retries that were bound to a previous arena's `SimSession` (`sim_gen.is_some()`),
/// keeping unbound retries (`sim_gen: None`) that arrived while the new arena was already loading.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn prune_old_arena_bound_retries(
    pending_remote_vdfs: &mut HashMap<u32, PendingRemoteVdf>,
) {
    pending_remote_vdfs.retain(|_, e| e.sim_gen.is_none());
}

/// Drains deferred remote peer VDF payloads (custom inline text or stock `.vdf` names) into
/// `session` once their `.vdf`/`.cdf` dependencies exist in `vfs`.
///
/// Out-of-order & connection-epoch reconnect safety (Waves 87B + 88B):
/// - Any deferred payload whose `conn_gen` is strictly older than `peer_conn_gens[pid]` is
///   dropped immediately so stale same-ID deliveries after reconnect cannot clobber the new peer.
/// - If a `RemoteCustomVdf` arrives *before* the peer's first `UpsertPeer`, retaining it while
///   `custom_vdf_peers.contains(&pid)` prevents dropping the build before the peer spawns.
/// - Any stale stock entry `(vdf, false)` for a peer currently in `custom_vdf_peers` is skipped
///   instead of clobbering the peer's custom loadout.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn drain_pending_remote_vdfs<F>(
    session: &mut SimSession,
    vfs: &dyn i82_vfs::VfsProvider,
    pending_remote_vdfs: &mut HashMap<u32, PendingRemoteVdf>,
    custom_vdf_peers: &HashSet<u32>,
    peer_conn_gens: &HashMap<u32, u64>,
    pending_mp_peers: &HashMap<u32, PendingRemotePeer>,
    mut stock_deps_ready: F,
) where
    F: FnMut(&str) -> bool,
{
    if pending_remote_vdfs.is_empty() {
        return;
    }
    if session.catalog.by_id.len() < 42 {
        session.catalog = i82_sim::weapons::WeaponCatalog::load_from_vfs(vfs);
    }
    let pending_map = std::mem::take(pending_remote_vdfs);
    for (pid, entry) in pending_map {
        let cur_gen = peer_conn_gens.get(&pid).copied().unwrap_or(0);
        if entry.conn_gen != 0 && cur_gen != 0 && entry.conn_gen < cur_gen {
            continue;
        }
        if !entry.is_custom && custom_vdf_peers.contains(&pid) {
            continue;
        }
        let current_sim_gen = session.remote_peer_generation(pid);
        if let Some(expected_sim_gen) = entry.sim_gen
            && current_sim_gen != Some(expected_sim_gen)
        {
            // Wave 89B: peer was removed, promoted to a host bot, or replaced by a new
            // SimSession generation since this retry was queued — discard stale callback.
            continue;
        }
        let ok = if let Some(sim_gen) = entry.sim_gen.or(current_sim_gen) {
            if entry.is_custom {
                let cdf_ready = parse_vdf(&entry.payload)
                    .map(|p| {
                        let cdf = if p.chassis.to_ascii_lowercase().ends_with(".cdf") {
                            p.chassis.to_ascii_lowercase()
                        } else {
                            format!("{}.cdf", p.chassis.to_ascii_lowercase())
                        };
                        vfs.exists(&cdf)
                    })
                    .unwrap_or(true);
                cdf_ready
                    && session.set_remote_custom_vdf_for_generation(
                        pid,
                        sim_gen,
                        &entry.payload,
                        vfs,
                    )
            } else {
                stock_deps_ready(&entry.payload)
                    && session.try_apply_remote_vdf_by_name_for_generation(
                        pid,
                        sim_gen,
                        &entry.payload,
                        vfs,
                    )
            }
        } else {
            false
        };
        if ok {
            sync_remote_score_vehicle_name(session, pid);
        } else if current_sim_gen.is_some()
            || pending_mp_peers.contains_key(&pid)
            || (entry.is_custom
                && custom_vdf_peers.contains(&pid)
                && !session.vehicles.iter().any(|v| v.id == pid))
        {
            pending_remote_vdfs.insert(pid, entry);
        }
    }
}

/// Synthetic in-memory VDF names generated by `i82-sim` for inline Garage / remote peer
/// custom loadouts (`custom_*.vdf`, `remote_*.vdf`); their real `.cdf`/`.sbx`/paint deps
/// are fetched directly from the parsed VDF text rather than `/assets/file/<synthetic>`.
pub(crate) fn is_synthetic_runtime_vdf(name: &str) -> bool {
    let key = name.trim().to_ascii_lowercase();
    key.ends_with(".vdf") && (key.starts_with("custom_") || key.starts_with("remote_"))
}

/// Unshipped 1999 retail asset filenames referenced by retail `.msa`/`.vdf`/`.cdf`/`.stf`
/// files that were never shipped in `i82.zfs`/`wav.zfs`:
/// - `bdesertc.wav` (`m06.msa`, `t11.msa` `Global_Env_Sound`)
/// - `aseweram.wav` (`t23.msa` `Global_Env_Sound`)
/// - `cccameo1.tga` (`t09crp04.vdf` paint; chassis falls back to `cccameon.tga`)
/// - `ctpanam1.tga` (`t09crp05.vdf` paint; chassis falls back to `ctpanamn.tga`)
/// - `bvpitdef.sbx` (`cheliufo.cdf`, `chelicop1.cdf`, `aaebnkr1.cdf` cut cockpit)
/// - `a_mitnt2.sbx` (`a_mitnt2.stf` cut prop geometry)
///
/// Skipping them prevents spurious browser HTTP 404s without synthesizing fake assets.
pub(crate) fn is_unshipped_retail_asset(file: &str) -> bool {
    matches!(
        file.trim().to_ascii_lowercase().as_str(),
        "bdesertc.wav"
            | "aseweram.wav"
            | "cccameo1.tga"
            | "ctpanam1.tga"
            | "bvpitdef.sbx"
            | "a_mitnt2.sbx"
    )
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) type ModeScoreSyncTuple = (u32, i32, u32, u32, u32, u32, u32, usize, i32, u32, u32, u32);

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) struct PendingRemotePeer {
    pub id: u32,
    pub name: String,
    pub team: i32,
    pub vehicle: String,
    pub paint: Option<String>,
    pub pos: Vec3,
    pub rot: Quat,
    pub vel: Vec3,
    pub destroyed: bool,
    pub on_foot: bool,
    pub ped_pos: Vec3,
    pub ped_yaw: f32,
    pub ped_vel: Vec3,
    pub ped_grounded: bool,
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) struct PendingRemoteHazard {
    pub peer_id: u32,
    pub kind: i82_sim::weapons::HazardKind,
    pub pos: Vec3,
    pub radius: f32,
    pub damage: f32,
    pub ttl_sec: Option<f32>,
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) struct PendingModeSync {
    pub team_scores: [i32; 5],
    pub trouts: Vec<(i32, Option<u32>, [f32; 3], bool)>,
    pub potato_carrier: Option<u32>,
    pub potato_timer: f32,
    pub match_over: bool,
    pub match_time: Option<f32>,
    pub scores: Vec<ModeScoreSyncTuple>,
}

/// Buffers multiplayer `Welcome` / `peer_state` / `mode_sync` / room-option bridge commands
/// that arrive while WASM is downloading or reloading an arena (`stage != Ready`,
/// `pending.next_level.is_some()`, or `active_sim.is_none()`), then replays them in exact
/// dependency order onto the freshly spawned `ActiveSim` on its first ready frame.
#[cfg(any(target_arch = "wasm32", test))]
#[derive(Default)]
pub(crate) struct PendingMpWelcomeBuffer {
    pub local_peer_id: Option<u32>,
    pub local_team: Option<i32>,
    pub mp_status: Option<String>,
    pub mode: Option<GameMode>,
    pub match_options: Option<(u32, u32)>,
    pub condition_limit: Option<u32>,
    pub team_count: Option<u8>,
    pub mp_ai_config: Option<(u8, u8, bool)>,
    pub solo_ai_config: Option<(usize, u8)>,
    pub custom_ai_roster: Option<Vec<i82_sim::CustomBotConfig>>,
    pub difficulty_level: Option<u8>,
    pub peers: HashMap<u32, PendingRemotePeer>,
    pub peer_visuals: HashMap<u32, (f32, u8, u8, u8)>,
    pub broken_props: Vec<(u32, Vec3)>,
    pub hazards: Vec<PendingRemoteHazard>,
    pub mode_sync: Option<PendingModeSync>,
}

#[cfg(any(target_arch = "wasm32", test))]
impl PendingMpWelcomeBuffer {
    pub(crate) fn is_empty(&self) -> bool {
        self.local_peer_id.is_none()
            && self.local_team.is_none()
            && self.mp_status.is_none()
            && self.mode.is_none()
            && self.match_options.is_none()
            && self.condition_limit.is_none()
            && self.team_count.is_none()
            && self.mp_ai_config.is_none()
            && self.solo_ai_config.is_none()
            && self.custom_ai_roster.is_none()
            && self.difficulty_level.is_none()
            && self.peers.is_empty()
            && self.peer_visuals.is_empty()
            && self.broken_props.is_empty()
            && self.hazards.is_empty()
            && self.mode_sync.is_none()
    }

    /// Clears arena-scoped deferred state (`broken_props`, `hazards`, `mode_sync`) when a new
    /// arena switch starts while keeping room-level peer/config state intact.
    pub(crate) fn on_arena_switch(&mut self) {
        self.broken_props.clear();
        self.hazards.clear();
        self.mode_sync = None;
    }

    /// Clears room-scoped peer/hazard/sync state when leaving multiplayer (`peer_id == 0`).
    pub(crate) fn on_leave_mp(&mut self) {
        self.peers.clear();
        self.peer_visuals.clear();
        self.broken_props.clear();
        self.hazards.clear();
        self.mode_sync = None;
        self.mp_ai_config = None;
    }

    pub(crate) fn remove_peer(&mut self, id: u32) {
        self.peers.remove(&id);
        self.peer_visuals.remove(&id);
    }

    /// Replays buffered MP room settings, remote peers/bots, visuals, broken props, hazards,
    /// and authoritative mode sync onto `sim`, returning any `(peer_id, vdf_name)` pairs whose
    /// stock VDF still needs async WASM download.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn flush_into(
        &mut self,
        sim: &mut ActiveSim,
        vfs: &dyn i82_vfs::VfsProvider,
        pending_remote_vdfs: &HashMap<u32, PendingRemoteVdf>,
        custom_vdf_peers: &HashSet<u32>,
    ) -> Vec<(u32, String)> {
        if let Some(status) = self.mp_status.take() {
            sim.mp_status = status;
        }
        if let Some((time_limit_min, potato_timer_sec)) = self.match_options {
            sim.persisted_time_limit_min = time_limit_min;
            sim.persisted_potato_timer_sec = potato_timer_sec;
        }
        if let Some(limit) = self.condition_limit {
            sim.persisted_condition_limit = limit;
        }
        if let Some(tc) = self.team_count {
            sim.persisted_team_count = tc;
        }
        if let Some((bot_count, skill)) = self.solo_ai_config {
            sim.persisted_ai_skill = skill;
            sim.persisted_solo_bot_count = Some(bot_count);
            sim.persisted_custom_ai_roster = None;
        }
        if let Some(ref roster) = self.custom_ai_roster {
            sim.persisted_custom_ai_roster = Some(roster.clone());
            sim.persisted_solo_bot_count = None;
        }
        if let Some(skill) = self.difficulty_level {
            sim.persisted_ai_skill = skill;
        }
        self.flush_into_session(&mut sim.session, vfs, pending_remote_vdfs, custom_vdf_peers)
    }

    pub(crate) fn flush_into_session(
        &mut self,
        session: &mut SimSession,
        vfs: &dyn i82_vfs::VfsProvider,
        pending_remote_vdfs: &HashMap<u32, PendingRemoteVdf>,
        custom_vdf_peers: &HashSet<u32>,
    ) -> Vec<(u32, String)> {
        if let Some(pid) = self.local_peer_id.take() {
            session.set_local_peer_id(Some(pid));
        }
        self.mp_status.take();
        if let Some(m) = self.mode.take()
            && session.mode_runtime.mode != m
        {
            session.set_game_mode(m);
        }
        if let Some((time_limit_min, potato_timer_sec)) = self.match_options.take() {
            session.set_match_options(time_limit_min, potato_timer_sec);
        }
        if let Some(limit) = self.condition_limit.take() {
            session.set_condition_limit(limit);
        }
        if let Some(tc) = self.team_count.take()
            && session.mission_runtime.is_none()
        {
            session.set_team_count(tc);
        }
        if let Some(team) = self.local_team.take() {
            apply_local_team_and_relocate(session, team);
        }
        if let Some((bot_count, difficulty, is_host)) = self.mp_ai_config.take() {
            session.set_mp_ai_config(bot_count, difficulty, is_host, vfs);
        }
        if let Some((bot_count, skill)) = self.solo_ai_config.take() {
            session.set_ai_skill(i82_sim::modes::AiSkill::from_u8(skill));
            if session.mission_runtime.is_none() {
                session.set_solo_bot_count(bot_count, vfs);
            }
        }
        if let Some(roster) = self.custom_ai_roster.take()
            && session.mission_runtime.is_none()
        {
            session.set_custom_ai_roster(&roster, vfs);
        }
        if let Some(skill) = self.difficulty_level.take() {
            session.set_ai_skill(i82_sim::modes::AiSkill::from_u8(skill));
        }

        let mut missing_stock_vdfs = Vec::new();
        let mut peer_ids: Vec<u32> = self.peers.keys().copied().collect();
        peer_ids.sort_unstable();
        for id in peer_ids {
            if let Some(p) = self.peers.remove(&id) {
                let veh_norm = p.vehicle.trim().to_ascii_lowercase();
                let is_custom_guarded = custom_vdf_peers.contains(&p.id)
                    || pending_remote_vdfs.get(&p.id).is_some_and(|e| e.is_custom);
                let need_stock_spec = !veh_norm.is_empty()
                    && !is_synthetic_runtime_vdf(&veh_norm)
                    && !is_custom_guarded
                    && session
                        .vehicles
                        .iter()
                        .find(|v| v.id == p.id)
                        .is_none_or(|v| !v.spec.vdf_file.eq_ignore_ascii_case(&veh_norm));
                session.upsert_remote_peer_state(
                    p.id,
                    p.name,
                    p.team,
                    p.vehicle,
                    p.paint,
                    p.pos,
                    p.rot,
                    p.vel,
                    p.destroyed,
                    p.on_foot,
                    p.ped_pos,
                    p.ped_yaw,
                    p.ped_vel,
                    p.ped_grounded,
                );
                if need_stock_spec {
                    if session.try_apply_remote_vdf_by_name(p.id, &veh_norm, vfs) {
                        sync_remote_score_vehicle_name(session, p.id);
                    } else {
                        missing_stock_vdfs.push((p.id, veh_norm));
                    }
                }
            }
        }
        let mut vis_ids: Vec<u32> = self.peer_visuals.keys().copied().collect();
        vis_ids.sort_unstable();
        for id in vis_ids {
            if let Some((steer, flags, wheel_blown, ped_anim)) = self.peer_visuals.remove(&id) {
                session.set_remote_vehicle_visuals(id, steer, flags, wheel_blown, ped_anim);
            }
        }
        for (prop_id, velocity) in std::mem::take(&mut self.broken_props) {
            session.apply_remote_prop_broken(prop_id, velocity);
        }
        for h in std::mem::take(&mut self.hazards) {
            session.spawn_remote_hazard_with_ttl(
                h.peer_id, h.kind, h.pos, h.radius, h.damage, h.ttl_sec,
            );
        }
        if let Some(ms) = self.mode_sync.take() {
            session.apply_authoritative_mode_sync(
                ms.team_scores,
                &ms.trouts,
                ms.potato_carrier,
                ms.potato_timer,
                ms.match_over,
                ms.match_time,
                &ms.scores,
            );
        }
        missing_stock_vdfs
    }
}

/// Returns true when switching modes on a solo Training/Trip arena (`a01`, `a02`, `t*`) crosses
/// between `GameMode::Race` (in-vehicle Race, no `MissionRuntime`) and a scripted mission mode,
/// requiring an arena reload so mission actors, objectives, and on-foot vs in-vehicle spawns match.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn mode_switch_requires_mission_reload(
    level_name: &str,
    was_mission_active: bool,
    from_mode: GameMode,
    to_mode: GameMode,
    in_multiplayer: bool,
) -> bool {
    if in_multiplayer || from_mode == to_mode {
        return false;
    }
    let stem = level_name
        .trim()
        .strip_suffix(".msa")
        .or_else(|| level_name.trim().strip_suffix(".MSA"))
        .unwrap_or(level_name.trim())
        .to_ascii_lowercase();
    let is_mission_arena = stem.starts_with("a0")
        || (stem.starts_with('t') && stem.as_bytes().get(1).is_some_and(u8::is_ascii_digit));
    if !is_mission_arena {
        return false;
    }
    from_mode == GameMode::Race || to_mode == GameMode::Race || was_mission_active
}

pub fn mission_beacon_dist_m(sim: &SimSession) -> Option<f32> {
    let beacon = sim.active_mission_beacon()?;
    let origin = match sim.player_control {
        ControlMode::OnFoot => sim.pedestrian.position,
        ControlMode::InVehicle(_) => sim
            .player_vehicle_index()
            .map(|i| sim.vehicles[i].position)
            .unwrap_or(sim.pedestrian.position),
    };
    Some((beacon.x - origin.x).hypot(beacon.z - origin.z))
}

pub(crate) fn apply_local_team_and_relocate(session: &mut SimSession, team: i32) {
    let prev_team = session
        .player_vehicle_index()
        .map(|i| session.vehicles[i].team);
    session.set_local_team(team);
    let next_team = session
        .player_vehicle_index()
        .map(|i| session.vehicles[i].team);
    let is_team_mode = session.mode_runtime.mode == GameMode::CaptureTheTrout
        || (matches!(
            session.mode_runtime.mode,
            GameMode::KillFest | GameMode::Scored
        ) && session.mode_runtime.team_count >= 2);
    if is_team_mode
        && session.mission_runtime.is_none()
        && prev_team.is_some()
        && prev_team != next_team
    {
        session.respawn_player_vehicle();
    }
}

impl ActiveSim {
    /// The arms of the first-person view cannot punch, so the swing is shown from behind.
    fn seen_from_outside(&self) -> bool {
        self.session.player_control == ControlMode::OnFoot
            && self.session.pedestrian.anim_state == i82_sim::PedAnimState::Punch
    }

    /// The views that count as sitting in the car (0x100c4440): the one under the nose is among
    /// them.
    fn from_inside(&self) -> bool {
        matches!(self.cam_mode, CameraMode::Interior | CameraMode::Hood)
            || (self.cam_mode == CameraMode::Cinematic
                && self.cinematic_view == 2
                && self.session.player_control != ControlMode::OnFoot)
    }

    /// The car the chase view follows.
    fn followed_vehicle(&self) -> Option<&i82_sim::vehicle::VehicleState> {
        let cars = &self.session.vehicles;
        match self.watching {
            Some(id) => cars.iter().find(|v| v.id == id),
            None => self.session.player_vehicle_index().map(|i| &cars[i]),
        }
    }

    /// Steps through the living cars; the player's own view comes between the last and the first.
    fn watch_next(&mut self, step: isize) {
        let own = self
            .session
            .player_vehicle_index()
            .map(|i| self.session.vehicles[i].id);
        let others: Vec<u32> = (self.session.vehicles.iter())
            .filter(|v| !v.destroyed && !v.mission_hidden && Some(v.id) != own)
            .map(|v| v.id)
            .collect();
        let now = (self.watching).and_then(|id| others.iter().position(|o| *o == id));
        let places = others.len() as isize + 1;
        let next = (now.map_or(0, |i| i as isize + 1) + step).rem_euclid(places);
        self.watching = (next > 0).then(|| others[next as usize - 1]);
        self.binoculars = false;
        self.cam_mode = CameraMode::Chase;
        if let Some(name) = self
            .watching
            .and(self.followed_vehicle())
            // A mission's drivers only have the script's names, such as "Groovecar".
            .map(|v| match self.session.mission_runtime {
                Some(_) => v.spec.name.clone(),
                None => v.driver_name.clone(),
            })
        {
            self.session.push_feed(name);
        }
    }

    pub fn snapshot_previous_poses(&mut self) {
        self.prev_vehicle_poses.clear();
        for v in &self.session.vehicles {
            self.prev_vehicle_poses
                .insert(v.id, (v.position, v.rotation));
        }
        self.prev_ped_pose = (
            self.session.pedestrian.position,
            self.session.pedestrian.yaw,
        );
    }

    pub fn interp_alpha(&self) -> f32 {
        (self.accumulator / FIXED_DT).clamp(0.0, 1.0)
    }

    pub fn interpolated_vehicle_pose(&self, vehicle_id: u32, pos: Vec3, rot: Quat) -> (Vec3, Quat) {
        let alpha = self.interp_alpha();
        if let Some(&(prev_pos, prev_rot)) = self.prev_vehicle_poses.get(&vehicle_id)
            && prev_pos.distance_squared(pos) <= 25.0
        {
            (prev_pos.lerp(pos, alpha), prev_rot.slerp(rot, alpha))
        } else {
            (pos, rot)
        }
    }

    /// After every step: the scene's camera, and the lines to speak.
    pub fn follow_scene(&mut self, events: &[SimEvent]) {
        if let Some(rt) = &self.session.mission_runtime {
            self.scene.after_step(rt, &mut self.cam_mode, FIXED_DT);
        }
        for ev in events {
            match ev {
                SimEvent::MissionVo { clip } => self.scene.say(Some(clip)),
                SimEvent::MissionVoStop => self.scene.say(None),
                _ => {}
            }
        }
    }

    pub fn interpolated_pedestrian_pose(&self) -> (Vec3, f32) {
        let alpha = self.interp_alpha();
        let (prev_pos, prev_yaw) = self.prev_ped_pose;
        let cur_pos = self.session.pedestrian.position;
        let cur_yaw = self.session.pedestrian.yaw;
        let dyaw = (cur_yaw - prev_yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        (prev_pos.lerp(cur_pos, alpha), prev_yaw + dyaw * alpha)
    }
}

#[derive(Resource)]
pub struct VfxAssets {
    pub billboard_mesh: Handle<Mesh>,
    pub decal_mesh: Handle<Mesh>,
    pub slug_mesh: Handle<Mesh>,
    pub rocket_mesh: Handle<Mesh>,
    pub laser_beam_mesh: Handle<Mesh>,
    pub unit_beam_mesh: Handle<Mesh>,
    pub slug_mat: Handle<StandardMaterial>,
    pub rocket_mat: Handle<StandardMaterial>,
    pub laser_mat: Handle<StandardMaterial>,
    pub lars_mat: Handle<StandardMaterial>,
    pub flame_mat: Handle<StandardMaterial>,
    pub oil_fire_mat: Handle<StandardMaterial>,
    pub smoke_mat: Handle<StandardMaterial>,
    pub dust_mat: Handle<StandardMaterial>,
    /// Retail 16-frame animated NO2 exhaust flame sequence (`GrdFir01.bmp..GrdFir16.bmp`,
    /// DLL `0x10184290`, 25 fps / 0.04 s per frame, additive blend).
    pub grdfir_mats: [Handle<StandardMaterial>; 16],
    /// Retail DLL `0x10185ea0` (R8): 8 alpha-bucket `pfx_oilfire.tga` & `pfx_smk2.tga` RGB(32,32,32)
    /// materials for smooth 20% fade-in / 80% fade-out flying-chunk fire columns and burning hulks.
    pub oil_fire_fade_mats: [Handle<StandardMaterial>; 8],
    /// Retail DLL `0x10061980` (R8): 8 grayscale `pfx_smk2.tga` tints (`RGB = trunc(510 * cond)`)
    /// for living damaged vehicles (`0 < cond < 0.5`, emitted every `0.2 s` at headlight midpoint).
    pub skid_mat: Handle<StandardMaterial>,
    pub brass_mat: Handle<StandardMaterial>,
    /// Oil and fire trails (`tfx_oil.tga`), faintest first.
    pub oil_strip_mats: [Handle<StandardMaterial>; ground_strips::FADE_STEPS],
    pub mine_mat: Handle<StandardMaterial>,
    pub explosion_mat: Handle<StandardMaterial>,
    pub ring_mesh: Handle<Mesh>,
    pub ring_mats: [Handle<StandardMaterial>; shock_ring::FADES],
    pub flare_mat: Handle<StandardMaterial>,
    pub chaff_mat: Handle<StandardMaterial>,
    /// One per `puffs::PuffKind`, then the rocket ribbon.
    pub puff_mats: [Handle<StandardMaterial>; puffs::SLOTS],
    pub puff_rects: puffs::PuffRects,
    pub lars_wave_mat: Handle<StandardMaterial>,
    pub laser_flare_mat: Handle<StandardMaterial>,
    /// `havik_fx.tga` in three places.
    pub havik_skin_mats: [Handle<StandardMaterial>; 3],
    pub water_wake_mat: Handle<StandardMaterial>,
    pub water_spray_mat: Handle<StandardMaterial>,
    pub leaf_burst_mat: Handle<StandardMaterial>,
    pub xplna_mats: [Handle<StandardMaterial>; 8],
    pub paint_spray_mat: Handle<StandardMaterial>,
    pub chip_gas_tex: Option<Handle<Image>>,
    pub firx_mat: Handle<StandardMaterial>,
    pub rain_mat: Handle<StandardMaterial>,
    /// Retail `wfx_rain.tga` (DLL `0x1019cb20`, `arg2 == 0`): 0.4 s expanding water raindrop ripple.
    pub rain_ripple_mat: Handle<StandardMaterial>,
    pub snow_mat: Handle<StandardMaterial>,
    pub bug_mat: Handle<StandardMaterial>,
    pub screen_drop_tex: Option<Handle<Image>>,
    pub burn_decal_mat: Handle<StandardMaterial>,
    pub acid_spray_mat: Handle<StandardMaterial>,
    pub acid_boil_mat: Handle<StandardMaterial>,
    /// Retail `lightning.tga` (DLL `0x1018866b` / `0x101af470`): HaVIK Karpoon sky-to-car bolt.
    pub lightning_mat: Handle<StandardMaterial>,
    /// Retail `electric.tga` (DLL `0x1008d281` / `0x1018738c`): Thunderstorm vertical arc streak.
    pub electric_mat: Handle<StandardMaterial>,
}

impl VfxAssets {
    pub fn create(
        vfs: &dyn VfsProvider,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> Self {
        let mut tex = TextureCache::new();
        let load = |cache: &mut TextureCache,
                    imgs: &mut Assets<Image>,
                    name: &str|
         -> Option<Handle<Image>> {
            cache
                .load(name, i82_render::texture::TextureRole::Prop, vfs, imgs)
                .map(|(h, _)| h)
        };

        let flam_tex = load(&mut tex, images, "pfx_flam.tga");
        let flame_tex = load(&mut tex, images, "pfx_flame.tga").or_else(|| flam_tex.clone());
        let oilfire_tex = load(&mut tex, images, "pfx_oilfire.tga").or_else(|| flame_tex.clone());
        let smoke_tex = load(&mut tex, images, "pfx_smk2.tga");
        let tsmk_tex = load(&mut tex, images, "pfx_tsmk.tga").or_else(|| smoke_tex.clone());
        let dust_tex = load(&mut tex, images, "pfx_dust.tga");
        let case_tex = load(&mut tex, images, "pfx_case.tga");
        let skid_tex = load(&mut tex, images, "skid1.tga");
        let oil_tex = load(&mut tex, images, "tfx_oil.tga");
        let shock_tex = load(&mut tex, images, "shockwav.tga");
        let lasr_tex = load(&mut tex, images, "tfx_lasr.tga");
        let lars_tex = load(&mut tex, images, "tfx_lars.tga").or_else(|| lasr_tex.clone());
        let flare_tex = load(&mut tex, images, "pfx_flare.tga").or_else(|| flam_tex.clone());
        let chaff_tex = load(&mut tex, images, "a_chaf1.tga");
        let lars_wave_tex = load(&mut tex, images, "lars_wav.tga").or_else(|| shock_tex.clone());
        let laser_flare_tex = load(&mut tex, images, "lfhlaser.tga").or_else(|| lasr_tex.clone());
        // Retail DLL 0x1018db0a..0x1018db4b loads tfx_chip.bmp, tfx_havk.bmp, tfx_mgma.bmp
        // for Karpoon trails, and 0x10198832 loads trails.tga for rocket/mortar flight trails.
        let chip_tex = load(&mut tex, images, "tfx_chip.bmp")
            .or_else(|| load(&mut tex, images, "tfx_chip.tga"))
            .or_else(|| smoke_tex.clone());
        let havik_tex = load(&mut tex, images, "tfx_havk.bmp")
            .or_else(|| load(&mut tex, images, "tfx_havik.tga"))
            .or_else(|| lasr_tex.clone());
        let havik_skin_tex = load(&mut tex, images, "havik_fx.tga");
        // The original asks for a `lightning.tga` that is not on the disc.
        let electric_tex = load(&mut tex, images, "electric.tga").or_else(|| havik_tex.clone());
        let lightning_tex =
            load(&mut tex, images, "lightning.tga").or_else(|| electric_tex.clone());
        let wake_tex = load(&mut tex, images, "wfx_wake.tga")
            .or_else(|| load(&mut tex, images, "pfx_wtrail.tga"))
            .or_else(|| dust_tex.clone());
        let water_spray_tex = load(&mut tex, images, "tfx_watr.tga").or_else(|| wake_tex.clone());
        let water_spry_tex =
            load(&mut tex, images, "tfx_spry.tga").or_else(|| water_spray_tex.clone());
        let water_drop_tex =
            load(&mut tex, images, "pfx_drop.tga").or_else(|| water_spry_tex.clone());
        let dirt_roost_tex = load(&mut tex, images, "tfx_dirt.tga").or_else(|| dust_tex.clone());
        let light_dirt_roost_tex =
            load(&mut tex, images, "tfx_ldrt.tga").or_else(|| dirt_roost_tex.clone());
        let grass_roost_tex = load(&mut tex, images, "tfx_gras.tga").or_else(|| dust_tex.clone());
        let leaf_burst_tex =
            load(&mut tex, images, "pfx_leaf.tga").or_else(|| grass_roost_tex.clone());
        let snow_roost_tex = load(&mut tex, images, "tfx_snow.tga").or_else(|| dust_tex.clone());
        let magma_trail_tex = load(&mut tex, images, "tfx_mgma.bmp")
            .or_else(|| load(&mut tex, images, "tfx_mgma.tga"))
            .or_else(|| flam_tex.clone());
        let havik_trail_tex = load(&mut tex, images, "tfx_havk.bmp")
            .or_else(|| load(&mut tex, images, "tfx_havk.tga"))
            .or_else(|| havik_tex.clone());
        let trail_ribbon_tex = load(&mut tex, images, "trails.tga").or_else(|| smoke_tex.clone());
        let xplna_mats: [Handle<StandardMaterial>; 8] = std::array::from_fn(|i| {
            let fname = format!("xplna{:02}.tga", i + 1);
            let t = load(&mut tex, images, &fname).or_else(|| flam_tex.clone());
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.94, 0.80, 0.95),
                base_color_texture: t,
                emissive: LinearRgba::new(4.8, 2.2, 0.5, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        // 0x101b9d6d..0x101b9da6: plain white vertices, only alpha changes.
        let oil_strip_mats = std::array::from_fn(|i| {
            materials.add(StandardMaterial {
                base_color: Color::WHITE
                    .with_alpha((i + 1) as f32 / ground_strips::FADE_STEPS as f32),
                base_color_texture: oil_tex.clone(),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                depth_bias: GROUND_MARK_BIAS,
                ..default()
            })
        });
        // Fog turns the black around an added picture into light: far flames became white dashes.
        let grdfir_mats: [Handle<StandardMaterial>; 16] = std::array::from_fn(|i| {
            let fname = format!("grdfir{:02}.bmp", i + 1);
            let t = load(&mut tex, images, &fname).or_else(|| flam_tex.clone());
            // Or the bright foot of the flames shows through as a line above their tips.
            if let Some(mut picture) = t.as_ref().and_then(|t| images.get_mut(t))
                && let bevy::image::ImageSampler::Descriptor(d) = &mut picture.sampler
            {
                d.address_mode_v = bevy::image::ImageAddressMode::ClampToEdge;
            }
            materials.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: t,
                emissive: LinearRgba::new(2.2, 1.45, 0.65, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        let paint_tex = load(&mut tex, images, "pfxpaint.tga").or_else(|| smoke_tex.clone());
        let chip_gas_tex = load(&mut tex, images, "chipgas.tga");
        let firx_tex = load(&mut tex, images, "pfx_firx.tga").or_else(|| smoke_tex.clone());
        let rain_tex = load(&mut tex, images, "pfx_rain.tga").or_else(|| dust_tex.clone());
        let rain_ripple_tex = load(&mut tex, images, "wfx_rain.tga").or_else(|| wake_tex.clone());
        let snow_tex = load(&mut tex, images, "pfx_snow.tga").or_else(|| dust_tex.clone());
        let burn_decal_tex = load(&mut tex, images, "wfx_burn.tga").or_else(|| oil_tex.clone());
        let fire_tex = oilfire_tex
            .as_ref()
            .and_then(|h| images.get(h).cloned())
            .map(|mut image| {
                puffs::soften_edge(&mut image);
                images.add(image)
            });
        let frames: Vec<Image> = (1..=puffs::CAR_FLAME_FRAMES)
            .filter_map(|i| {
                let picture = load(&mut tex, images, &format!("xplna{i:02}.tga"))?;
                images.get(&picture).cloned()
            })
            .collect();
        let car_flame_tex = (frames.len() == puffs::CAR_FLAME_FRAMES)
            .then(|| puffs::side_by_side(&frames))
            .flatten()
            .map(|sheet| images.add(sheet))
            .or_else(|| fire_tex.clone());
        let puff_mats = [
            (flame_tex.clone(), AlphaMode::Blend),
            (smoke_tex.clone(), AlphaMode::Blend),
            (chip_tex.clone(), AlphaMode::Add),
            (havik_trail_tex, AlphaMode::Add),
            (magma_trail_tex, AlphaMode::Add),
            (paint_tex.clone(), AlphaMode::Blend),
            (chaff_tex.clone(), AlphaMode::Blend),
            (smoke_tex.clone(), AlphaMode::Blend),
            (smoke_tex.clone(), AlphaMode::Blend),
            (fire_tex.clone(), AlphaMode::Blend),
            (flare_tex.clone(), AlphaMode::Add),
            (dust_tex.clone(), AlphaMode::Blend),
            (flame_tex.clone(), AlphaMode::Add),
            (flame_tex.clone(), AlphaMode::Add),
            (car_flame_tex, AlphaMode::Blend),
            (flame_tex.clone(), AlphaMode::Add),
            (dust_tex.clone(), AlphaMode::Blend),
            (smoke_tex.clone(), AlphaMode::Blend),
            (smoke_tex.clone(), AlphaMode::Blend),
            (flame_tex.clone(), AlphaMode::Blend),
            (flare_tex.clone(), AlphaMode::Add),
            (dust_tex.clone(), AlphaMode::Blend),
            (tsmk_tex.clone(), AlphaMode::Blend),
            (water_spray_tex.clone(), AlphaMode::Blend),
            (dirt_roost_tex.clone(), AlphaMode::Blend),
            (light_dirt_roost_tex.clone(), AlphaMode::Blend),
            (snow_roost_tex.clone(), AlphaMode::Blend),
            (water_spry_tex.clone(), AlphaMode::Blend),
            (grass_roost_tex.clone(), AlphaMode::Blend),
            (leaf_burst_tex.clone(), AlphaMode::Blend),
            (trail_ribbon_tex, AlphaMode::Blend),
            (None, AlphaMode::Blend),
        ];
        let covering = std::array::from_fn(|kind| {
            let (picture, mode) = &puff_mats[kind];
            (*mode == AlphaMode::Blend).then(|| images.get(picture.as_ref()?))?
        });
        let (sheet, puff_rects) = puffs::shared_sheet(&covering)
            .map_or((None, [None; puffs::KINDS]), |(image, rects)| {
                (Some(images.add(image)), rects)
            });
        let mut puff_mats = puff_mats;
        puff_mats[puffs::SHARED].0 = sheet;
        let mut slot = 0;
        let puff_mats = puff_mats.map(|(picture, alpha_mode)| {
            let kind = slot;
            slot += 1;
            materials.add(StandardMaterial {
                base_color: puffs::tint(kind),
                base_color_texture: picture,
                fog_enabled: alpha_mode != AlphaMode::Add,
                alpha_mode,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        let acid_spray_tex = load(&mut tex, images, "pfx_acid.tga").or_else(|| chip_tex.clone());
        let acid_boil_tex =
            load(&mut tex, images, "pfx_boil.tga").or_else(|| acid_spray_tex.clone());
        let bul_tex = load(&mut tex, images, "mstreak3.bmp");
        let oil_fire_fade_mats = std::array::from_fn(|bucket| {
            let alpha = ((bucket + 1) as f32 / 8.0).clamp(0.08, 1.0);
            materials.add(StandardMaterial {
                // The picture has a black heart; added light would leave a hollow ring.
                base_color: Color::WHITE.with_alpha(alpha),
                base_color_texture: fire_tex.clone(),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });

        Self {
            billboard_mesh: meshes.add(Rectangle::new(1.0, 1.0)),
            decal_mesh: meshes.add(Plane3d::default().mesh().size(1.0, 1.0)),
            slug_mesh: meshes.add(Cuboid::new(0.08, 0.08, 1.65)),
            rocket_mesh: meshes.add(Cuboid::new(0.20, 0.20, 1.25)),
            laser_beam_mesh: meshes.add(Cuboid::new(0.16, 0.16, 4.5)),
            unit_beam_mesh: meshes.add(Cuboid::new(1.0, 1.0, 1.0)),
            slug_mat: materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.94, 0.48),
                base_color_texture: bul_tex,
                emissive: LinearRgba::new(6.0, 4.2, 1.0, 1.0),
                unlit: true,
                ..default()
            }),
            rocket_mat: materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.65, 0.25),
                emissive: LinearRgba::new(5.0, 2.0, 0.4, 1.0),
                unlit: true,
                ..default()
            }),
            laser_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.25, 0.20, 0.95),
                base_color_texture: lasr_tex,
                emissive: LinearRgba::new(9.0, 1.2, 0.8, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            lars_mat: materials.add(strikes::material(lars_tex)),
            flame_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.92, 0.72, 0.92),
                base_color_texture: flame_tex,
                emissive: LinearRgba::new(3.2, 1.6, 0.3, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            oil_fire_mat: materials.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: fire_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            smoke_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.24, 0.24, 0.26, 0.62),
                base_color_texture: smoke_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            dust_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.84, 0.74, 0.58, 0.45),
                base_color_texture: dust_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            grdfir_mats,
            oil_fire_fade_mats,
            skid_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.12, 0.12, 0.12, 0.65),
                base_color_texture: skid_tex,
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.95,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                depth_bias: GROUND_MARK_BIAS,
                ..default()
            }),
            brass_mat: materials.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: case_tex,
                alpha_mode: AlphaMode::Mask(0.35),
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            oil_strip_mats,
            mine_mat: materials.add(StandardMaterial {
                base_color: Color::srgb(0.72, 0.22, 0.18),
                metallic: 0.6,
                perceptual_roughness: 0.35,
                ..default()
            }),
            explosion_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.88, 0.58, 0.95),
                base_color_texture: flam_tex,
                emissive: LinearRgba::new(5.5, 2.5, 0.4, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            ring_mesh: meshes.add(shock_ring::mesh()),
            ring_mats: shock_ring::materials(shock_tex, materials),
            flare_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.96, 0.78, 0.96),
                base_color_texture: flare_tex,
                emissive: LinearRgba::new(6.5, 5.2, 2.2, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            puff_mats,
            puff_rects,
            chaff_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.92, 0.96, 1.0, 0.92),
                base_color_texture: chaff_tex,
                emissive: LinearRgba::new(1.2, 1.3, 1.5, 1.0),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            lars_wave_mat: materials.add(strikes::material(lars_wave_tex)),
            laser_flare_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.35, 0.25, 0.92),
                base_color_texture: laser_flare_tex,
                emissive: LinearRgba::new(8.0, 1.6, 1.0, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            havik_skin_mats: strikes::skin_materials(havik_skin_tex, materials),
            water_wake_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.86, 0.94, 1.0, 0.78),
                base_color_texture: wake_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            water_spray_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.88, 0.96, 1.0, 0.82),
                base_color_texture: water_spray_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            // No bug art shipped, so these are leaf sprites tinted nearly black.
            bug_mat: materials.add(StandardMaterial {
                base_color: Color::srgb(0.05, 0.06, 0.02),
                base_color_texture: leaf_burst_tex.clone(),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            screen_drop_tex: water_drop_tex,
            leaf_burst_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.90, 0.96, 0.84, 0.86),
                base_color_texture: leaf_burst_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            xplna_mats,
            paint_spray_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.95, 0.28, 0.82, 0.90),
                base_color_texture: paint_tex,
                emissive: LinearRgba::new(1.1, 0.3, 0.9, 1.0),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            chip_gas_tex,
            firx_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.94, 0.98, 1.0, 0.78),
                base_color_texture: firx_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            rain_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.76, 0.84, 0.95, 0.62),
                base_color_texture: rain_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            rain_ripple_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.84, 0.92, 1.0, 0.72),
                base_color_texture: rain_ripple_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            snow_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.96, 0.98, 1.0, 0.84),
                base_color_texture: snow_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            burn_decal_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.92, 0.88, 0.84, 0.85),
                base_color_texture: burn_decal_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            acid_spray_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.92, 1.0, 0.88, 0.72),
                base_color_texture: acid_spray_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            acid_boil_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.75, 1.0, 0.65, 0.82),
                base_color_texture: acid_boil_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            lightning_mat: materials.add(strikes::material(lightning_tex)),
            electric_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.84, 0.93, 1.0, 0.96),
                base_color_texture: electric_tex,
                emissive: LinearRgba::new(5.5, 8.0, 12.0, 1.0),
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
        }
    }
}

#[derive(Component)]
pub struct SimVehicleVisual {
    pub vehicle_id: u32,
    pub vdf_file: String,
    pub cdf_file: String,
    pub paint_override: Option<String>,
    pub paint_loaded: bool,
    pub weapon_sig: String,
    pub rendered_destroyed: bool,
    pub has_cockpit: bool,
    /// `VehicleState::body_id` of what is shown, set by the system that keeps the models.
    pub body: Option<u32>,
}

fn paint_override_ready_in_vfs(paint_override: Option<&str>, vfs: &dyn VfsProvider) -> bool {
    match paint_override.map(str::trim).filter(|p| !p.is_empty()) {
        None => true,
        Some(p) if is_unshipped_retail_asset(p) => true,
        Some(p) => vfs.exists(p),
    }
}

#[derive(Component)]
pub struct LaserBeamVisual {
    pub beam_index: usize,
}

#[derive(Component)]
pub struct LaserImpactVisual {
    pub beam_index: usize,
}

#[derive(Component)]
pub struct RemotePedestrianVisual {
    pub peer_id: u32,
}

#[derive(Component, Default)]
pub struct PedRig {
    pub peer_id: Option<u32>,
    pub phase: f32,
    clip: usize,
    recoil: Option<f32>,
    override_duration: Option<f32>,
    /// What another player's machine said last, and for how long.
    code: u8,
    code_time: f32,
}

/// The cut swing goes half to the left. Turning the body right while it lasts brings the fist to
/// the front.
fn punch_turn(time: f32) -> f32 {
    let t = (time / 0.25).min((1.533 - time) / 0.35).clamp(0., 1.);
    -0.9 * t * t * (3. - 2. * t)
}

// i82sim 0x100990e0 dispatches through the table at 0x1026eec8.
// Forward 6 duplicates 0. Clip 3 is a side-on transition, 20 an aim sweep.
// The port uses a tucked airborne pose (9) and a slow gait in deep water.
pub fn ped_anim_code_to_clip(code: u8) -> usize {
    match code {
        1 => 6,
        2 => 9,
        3 => 4,
        4 => 5,
        5 => 23,
        7 => 7,
        _ => 15,
    }
}

impl PedRig {
    /// One of the states with a clip of its own, `time` seconds in.
    fn pose(&mut self, state: i82_sim::PedAnimState, time: f32) {
        let Some((clip, duration)) = state.clip() else {
            return;
        };
        let time = if state.repeats() {
            time % duration
        } else {
            time.min(duration)
        };
        self.clip = clip;
        self.phase = if state.backwards() {
            duration - time
        } else {
            time
        };
        self.override_duration = Some(duration);
        self.recoil = None;
    }

    fn advance(&mut self, code: u8, velocity: Vec3, yaw: f32, dt: f32) {
        let speed = velocity.with_y(0.0).length();
        let backward = velocity.dot(Vec3::new(yaw.sin(), 0.0, yaw.cos())) < -0.25;
        let motion = match code {
            2..=4 => code,
            _ if speed <= 0.25 => 0,
            _ if backward => 7,
            _ => 1,
        };
        let clip = ped_anim_code_to_clip(motion);
        self.override_duration = None;
        if self.clip != clip {
            self.clip = clip;
            self.phase = 0.0;
        }
        let rate = match motion {
            // What the clips cover by themselves.
            1 => speed / 4.32,
            7 => speed / 1.03,
            _ => 1.0,
        };
        self.phase += dt * rate;
        self.recoil = (code == 5).then(|| self.recoil.map_or(0.0, |t| (t + dt) % HANDGUN_INTERVAL));
    }
}

#[derive(Component)]
pub struct ParticleVfx {
    pub velocity: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub start_scale: f32,
    pub end_scale: f32,
    pub gravity: f32,
}

/// The bonnet view keeps clear of the ground. On a car's roof the bonnet is lower than that
/// height, and a lifted eye would sit inside the floor pan.
fn hood_eye(world: &i82_sim::world::SimWorld, rot: Quat, eye: Vec3) -> Vec3 {
    let clear = if (rot * Vec3::Y).y > 0.0 { 0.9 } else { 0.15 };
    eye.with_y(eye.y.max(world.sample_ground(eye).height + clear))
}

/// Bursts of rain, snow or acid spray per second.
const VFX_BURSTS: f64 = 30.0;

/// The bursts due since the last frame, so that a fast screen gets no denser rain.
fn vfx_bursts(done: &mut u64, now: f64) -> std::ops::Range<u64> {
    let end = (now.max(0.0) * VFX_BURSTS) as u64;
    let start = (*done).clamp(end.saturating_sub(3), end);
    *done = end;
    start..end
}

/// Marker for spinning billboard particles (e.g. ejected brass shell casings, R10).
#[derive(Component)]
pub struct SpinningParticle {
    pub rate: f32,
    pub phase: f32,
}

#[derive(Component)]
pub struct ScorchDecalVfx {
    pub age: f32,
    pub max_age: f32,
}

// Retail 0x100a8970 / 0x100cc246. A full ribbon has 33 shared cross-sections.
const SKID_SEGMENTS: usize = 32;
const SKID_LIFETIME: f32 = 10.0;
const SKID_FADE: f32 = 2.0;

#[derive(Component)]
struct SkidRibbon {
    born: f32,
}

#[derive(Clone, Copy)]
struct SkidSample {
    center: Vec3,
    surface: u8,
    half_width: Vec3,
    distance: f32,
}

impl SkidSample {
    /// 0x100cc090: every tyre that slides on dry ground leaves a mark of its own.
    fn from_wheel(
        v: &VehicleState,
        wheel: usize,
        ground_at: impl Fn(Vec3) -> i82_sim::world::GroundContact,
    ) -> Option<Self> {
        let single = rides_on_one_track(v);
        // One mark for both wheels of a motorcycle's axle.
        if !v.grounded || v.destroyed || v.in_water || (single && wheel % 2 == 1) {
            return None;
        }
        let wheel = (wheel..=wheel + usize::from(single)).find(|&i| marks_ground(v, i))?;
        let mut mount = v.spec.wheel_offsets[wheel];
        if single {
            mount.x = 0.0;
        }
        let probe = v.position + v.rotation * mount.with_y(v.wheel_travel[wheel]);
        let ground = ground_at(probe);
        // Align the tread across travel even when the chassis is sliding sideways.
        let lateral = v.velocity.cross(ground.normal).normalize_or(v.right());
        Some(Self {
            // Above the crossings, which are lifted 5 cm, and below oil and fire.
            center: probe.with_y(ground.height + 0.07),
            surface: ground.surface_index,
            half_width: lateral * 0.2,
            distance: 0.0,
        })
    }
}

pub(crate) fn marks_ground(v: &VehicleState, wheel: usize) -> bool {
    v.wheel_slides(wheel) && v.prev_wheel_comp[wheel] > 0.0
}

/// The cut motorcycle borrows the four wheels of a car, and is narrower than any of them.
/// The player's own goes by the name of a custom car.
pub(crate) fn rides_on_one_track(v: &VehicleState) -> bool {
    v.spec.no_cockpit && v.spec.half_width <= 0.5
}

#[derive(Default)]
struct SkidStrip {
    samples: Vec<SkidSample>,
    mesh: Option<Handle<Mesh>>,
    born: f32,
}

impl SkidStrip {
    /// Returns true when the strip has new geometry to upload.
    fn push(&mut self, mut sample: SkidSample, now: f32) -> bool {
        if let Some(&last) = self.samples.last() {
            let step = (sample.center - last.center).with_y(0.0).length();
            if sample.surface != last.surface || step > 5.0 || now - self.born >= SKID_LIFETIME {
                // A new surface or a position correction must not bridge the gap.
                self.samples.clear();
                self.mesh = None;
            } else {
                if step < 0.4 {
                    return false;
                }
                if self.samples.len() == SKID_SEGMENTS + 1 {
                    // Preserve the exact seam (including texture phase) across strips.
                    self.samples.clear();
                    self.samples.push(last);
                    self.mesh = None;
                    self.born = now;
                }
                if sample.half_width.dot(last.half_width) < 0.0 {
                    sample.half_width = -sample.half_width;
                }
                sample.distance = last.distance + step;
            }
        }
        if self.samples.is_empty() {
            self.born = now;
        }
        self.samples.push(sample);
        self.samples.len() > 1
    }

    fn mesh(&self) -> Mesh {
        let count = self.samples.len();
        let mut positions = Vec::with_capacity(count * 2);
        let mut uvs = Vec::with_capacity(count * 2);
        let mut indices = Vec::with_capacity((count - 1) * 6);
        for (i, sample) in self.samples.iter().enumerate() {
            let center = sample.center;
            positions.push((center - sample.half_width).to_array());
            positions.push((center + sample.half_width).to_array());
            let v = sample.distance / 1.45;
            uvs.extend([[0.0, v], [1.0, v]]);
            if i > 0 {
                let a = (2 * i - 2) as u16;
                indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
            }
        }
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![Vec3::Y.to_array(); count * 2])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0_f32; 4]; count * 2])
        .with_inserted_indices(Indices::U16(indices))
    }
}

impl ActiveSim {
    fn step_skids(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        material: &Handle<StandardMaterial>,
        now: f32,
    ) {
        let sim = &self.session;
        self.skid_tracks
            .retain(|(id, _), _| sim.vehicles.iter().any(|v| v.id == *id));
        for (vehicle, wheel) in (sim.vehicles.iter()).flat_map(|v| (0..4).map(move |i| (v, i))) {
            let key = (vehicle.id, wheel);
            let Some(sample) =
                SkidSample::from_wheel(vehicle, wheel, |p| sim.world.sample_ground(p))
            else {
                self.skid_tracks.remove(&key);
                continue;
            };
            let strip = self.skid_tracks.entry(key).or_default();
            // Not straight through a crest or across a ditch between two pictures.
            if let Some(last) = strip.samples.last()
                && last.center.distance(sample.center) > 0.6
            {
                let middle = last.center.midpoint(sample.center);
                let ground = sim.world.sample_ground(middle).height + 0.07;
                if (ground - middle.y).abs() > 0.15 {
                    strip.samples.clear();
                    strip.mesh = None;
                }
            }
            if !strip.push(sample, now) {
                continue;
            }
            if let Some(handle) = &strip.mesh {
                if let Some(mut mesh) = meshes.get_mut(handle) {
                    *mesh = strip.mesh();
                }
            } else {
                let handle = meshes.add(strip.mesh());
                commands.spawn((
                    SkidRibbon { born: strip.born },
                    Mesh3d(handle.clone()),
                    MeshMaterial3d(material.clone()),
                    ChildOf(self.arena_root),
                ));
                strip.mesh = Some(handle);
            }
        }
    }
}

fn skid_opacity(age: f32) -> f32 {
    let t = ((SKID_LIFETIME - age) / SKID_FADE).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fade_skid_ribbons(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    ribbons: Query<(Entity, &SkidRibbon, &Mesh3d)>,
) {
    for (entity, ribbon, handle) in &ribbons {
        let age = time.elapsed_secs() - ribbon.born;
        if age >= SKID_LIFETIME {
            commands.entity(entity).despawn();
        } else if age > SKID_LIFETIME - SKID_FADE
            && let Some(mut mesh) = meshes.get_mut(&handle.0)
            && let Some(VertexAttributeValues::Float32x4(colors)) =
                mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
        {
            colors.fill([1.0, 1.0, 1.0, skid_opacity(age)]);
        }
    }
}

#[derive(Component)]
pub struct TroutVisual {
    pub team: i32,
}

#[derive(Component)]
pub struct HotPotatoVisual;

#[derive(Component)]
pub struct RaceCheckpointVisual {
    /// 1 = left a_ptcone.sbx pylon, 2 = right a_ptcone.sbx pylon
    pub slot: u8,
}

#[derive(Component)]
pub struct PedestrianVisual(&'static str);

#[derive(Component)]
pub struct ProjectileVisual {
    pub projectile_id: u64,
}

#[derive(Component)]
pub struct HazardVisual {
    pub hazard_id: u64,
}

#[derive(Component)]
pub struct DecoyVisual {
    pub slot_index: usize,
    pub is_flare: bool,
}

#[derive(Component)]
pub struct ExplosionFlash {
    pub age: f32,
    pub max_age: f32,
}

#[derive(Component)]
pub struct AnimatedXplna;

/// Retail DLL `0x10068594..0x10068636` / `0x101915ea` (R8): 16 radial explosion parents
/// (speed 8 m/s, 0.5 s lifetime, decel `-v0 / T`, spawning `pfx_oilfire.tga` every 0.1 s).
#[derive(Component, Clone, Copy)]
pub struct RadialExplosionParentVfx {
    pub initial_velocity: Vec3,
    pub emit_accum: f32,
}

fn retail_fire_column_fade_bucket(t: f32) -> usize {
    let alpha = if t < 0.2 {
        (t / 0.2).clamp(0.0, 1.0)
    } else {
        ((1.0 - t) / 0.8).clamp(0.0, 1.0)
    };
    ((alpha * 7.99) as usize).min(7)
}

#[derive(Component)]
pub struct FlyingDebris {
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub floor_y: f32,
    pub emit_fire_smoke: bool,
    /// Pieces of an object trail smoke, those of a car burn.
    pub smoke_only: bool,
    pub travel_accum: f32,
}

#[derive(Component)]
// Without it the engine may measure from the mirror's camera, and no building casts a shadow.
#[require(bevy::camera::ShadowLodOrigin)]
pub struct FlyCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub move_speed: f32,
    pub fast_multiplier: f32,
    pub look_sensitivity: f32,
}

impl Default for FlyCamera {
    fn default() -> Self {
        Self {
            yaw: 0.0,
            pitch: -0.25,
            move_speed: 65.0,
            fast_multiplier: 3.5,
            look_sensitivity: 0.0035,
        }
    }
}

pub fn client_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

const LOST_BIKE_VDF_TEXT: &str = "\
Vehicle_Object\r\n\
Vehicle_Data {\r\n\
\tVariant_Name = Cut Bike Prototype\r\n\
\tCost = 18175.00\r\n\
\tChassis = cshiva.cdf\r\n\
\tWeight = 1950\r\n\
\tTopSpeed = 0\r\n\
\tZeroToSixty = 0.00\r\n\
\tTurn = 0\r\n\
\tLateral = 0.00\r\n\
\tStop = 0\r\n\
\tArmor = 6500\r\n\
\tEngine = 2\r\n\
\tTransmission = 2\r\n\
\tSuspension = 0\r\n\
\tBrakes = 0\r\n\
\tIndex = 0\r\n\
\tStock_Index = 0\r\n\
\tWeapons {\r\n\
\t\tFront {\r\n\
\t\t\tName = Light_Machine_Gun\r\n\
\t\t\tX = 0\r\n\
\t\t\tY = 0\r\n\
\t\t}\r\n\
\t\tBack1 {\r\n\
\t\t\tName = Rocket_Launcher\r\n\
\t\t\tX = 0\r\n\
\t\t\tY = 0\r\n\
\t\t}\r\n\
\t}\r\n\
\tSpecials {\r\n\
\t\tFront {\r\n\
\t\t\tName = NO2_Special_1\r\n\
\t\t\tX = 0\r\n\
\t\t\tY = 2\r\n\
\t\t}\r\n\
\t}\r\n\
\tShields {\r\n\
\t}\r\n\
}\r\n";

const LOST_GRLIRMIT_WDF_TEXT: &str = "\
Weapon_Name Turreted_IR_Missile_Launcher\r\n\
{\r\n\
\tMax_Ammo: 10\r\n\
\tBullet_Velocity: 100\r\n\
\tMax_Range: 1000\r\n\
\tFire_Rate: .5\r\n\
\tDamages: 7500\r\n\
\tFiring_Sound: wlmgun.wav\r\n\
\tFire_Deviation: 0.1\r\n\
\tYaw_Rate: 2.0\r\n\
\tPitch_Rate: 2.0\r\n\
\tMission_Available: 1\r\n\
\tManuf: Lockwell Global\r\n\
\tName: Turreted AIM-nein IR Missile\r\n\
\tWeapon_Cockpit_Name: grlirmit\r\n\
\tWeight: 2600\r\n\
\tPrice: 4295\r\n\
\tWidth: 3\r\n\
\tHeight: 4\r\n\
\tMask: 1073610752\r\n\
\tIndex: 9\r\n\
\tType: 0\r\n\
\tFileName: grlirmit.bmp\r\n\
\tImageWidth: 67\r\n\
\tImageHeight: 89\r\n\
\tGeometry_File\r\n\
\t{\r\n\
\t\tgmaim9.six\r\n\
\t}\r\n\
}\r\n";

const LOST_GRRADMIT_WDF_TEXT: &str = "\
Weapon_Name Turreted_Radar_Missile_Launcher\r\n\
{\r\n\
\tMax_Ammo: 8\r\n\
\tBullet_Velocity: 100\r\n\
\tMax_Range: 1200\r\n\
\tFire_Rate: .5\r\n\
\tDamages: 10000\r\n\
\tFiring_Sound: wlmgun.wav\r\n\
\tFire_Deviation: 0.1\r\n\
\tYaw_Rate: 2.0\r\n\
\tPitch_Rate: 2.0\r\n\
\tMission_Available: 10\r\n\
\tManuf: 4U Propulsion\r\n\
\tName: Turreted Dr. Radar Missile\r\n\
\tWeapon_Cockpit_Name: grradmit\r\n\
\tWeight: 4800\r\n\
\tPrice: 8495\r\n\
\tWidth: 4\r\n\
\tHeight: 4\r\n\
\tMask: 536805376\r\n\
\tIndex: 11\r\n\
\tType: 0\r\n\
\tFileName: grradmit.bmp\r\n\
\tImageWidth: 89\r\n\
\tImageHeight: 89\r\n\
\tGeometry_File\r\n\
\t{\r\n\
\t\tgmdrrdr.six\r\n\
\t}\r\n\
}\r\n";

/// `(model, metres right of spawn, metres ahead, height)`. Each spot is flat, reachable ground
/// clear of retail objects, spawns and the other exhibits; the ground climbs past 80 m ahead.
/// The 51 m wide jet fits nowhere nearby, so it hangs overhead; the 550 m bridge spans the
/// east wall with its four piers in the rock.
const LOST_MUSEUM_LAYOUT: &[(&str, f32, f32, f32)] = &[
    ("mfcannon", 15.0, -35.0, 9.0),
    ("ped_arm1", 7.0, -16.0, 6.8),
    ("sd16txc00", 23.0, -34.0, 7.2),
    ("a_frzro1", 14.0, 80.0, 36.0),
    ("a_bmdno1", 22.0, 70.0, 5.4),
    ("a_swsts1", -1.0, 52.0, 5.4),
    ("a_mlstrt", 18.0, 9.0, 5.4),
    ("a_49tnst", -179.0, -50.0, 0.1),
    ("ref-road", 86.0, 0.0, 5.4),
    ("a_49swl1", 41.0, -58.0, 12.9),
    ("sdcfrb00", 43.0, -34.0, 5.8),
    ("sdcfrr00", 43.0, -42.0, 7.1),
    ("a_strtn1", -25.0, -79.0, 22.9),
    ("a_trlog1", -5.0, 62.0, 5.4),
    ("lost_pin", 45.0, -50.0, 8.1),
    ("a_pcypt1", 7.0, -26.0, 6.9),
    ("lvasgn05", 56.0, 23.0, 5.4),
    ("a_wsign1", 39.0, 64.0, 5.4),
    ("a_micry1", 0.0, 73.0, 5.4),
    ("aabngsgn", 51.0, 52.0, 5.4),
    // Second hall: the yard over the hill behind the start, signs beside an avenue.
    ("sdgnexit", -7.0, -203.0, 5.3),
    ("sdgnramp", -2.0, -203.0, 5.3),
    ("sdgnmerg", 12.0, -203.0, 5.3),
    ("sdgnyeld", 17.0, -203.0, 5.3),
    ("sdgnpede", -7.0, -212.0, 5.3),
    ("sdgnxrod", -2.0, -212.0, 5.3),
    ("sdgnsdrd", 12.0, -212.0, 5.3),
    ("sdgndeto", 17.0, -212.0, 5.3),
    ("sdgnarwl", -7.0, -221.0, 5.3),
    ("sdgnarwr", -2.0, -221.0, 5.3),
    ("sdgn2hed", 12.0, -221.0, 5.3),
    ("sdgnfwex", 17.0, -221.0, 5.3),
    ("sd01rail", -7.0, -230.0, 5.3),
    ("sd01tsnl", -2.0, -230.0, 5.3),
    ("sd01tsnr", 12.0, -230.0, 5.3),
    ("sd06lwm1", 17.0, -230.0, 5.3),
    ("sd11clam", -7.0, -239.0, 5.3),
    ("sd11thrl", -2.0, -239.0, 5.3),
    ("sd16redx", 12.0, -239.0, 5.3),
    ("sd16surf", 17.0, -239.0, 5.3),
    ("a_49cmbn", -7.0, -248.0, 5.3),
    ("a_49cmc1", -2.0, -248.0, 5.3),
    ("a_49cmp1", 12.0, -248.0, 5.3),
    ("a_crsgn1", 17.0, -248.0, 5.3),
    ("a_mlmnq4", -7.0, -256.0, 5.3),
    ("a_newsp1", -2.0, -256.0, 5.3),
    ("a_cbsky1", 12.0, -256.0, 5.3),
    ("a_llsky1", 17.0, -256.0, 5.3),
    ("sd06115n", 18.0, -262.0, 5.3),
    ("sd06ramp", 13.0, -272.0, 5.3),
    ("a_ogfnc1", 6.0, -282.0, 5.3),
    ("a_micry2", 17.0, -282.0, 5.3),
    ("lvasgn19", 6.0, -290.0, 5.3),
    ("sd0656ex", 5.0, -304.0, 5.3),
    ("sd06515w", 30.0, -304.0, 5.3),
    ("sd23bbd7", 44.0, -306.0, 5.3),
    ("mlssgn14", -24.0, -318.0, 1.5),
    ("mlssgn20", -4.0, -318.0, 1.5),
    // Made to hang from a ceiling. It reaches 24 m down, to just above the signs before it.
    ("sd23bbd0", 0.0, -330.0, 41.3),
    ("a_pinet2", 42.0, -255.0, 5.3),
    ("lost_101", -2.0, -194.0, 5.3),
    ("lost_280", 12.0, -194.0, 5.3),
    ("lost_inn", 36.0, -198.0, 5.3),
    ("lost_bkk", 27.0, -182.0, 5.85),
    ("lost_hos", 5.0, -194.0, 5.3),
];

/// Sign pictures no model uses, hung on the retail signs of the same shape:
/// `(new model, retail model, pictures to swap)`.
const LOST_SIGN_FACES: &[(&str, &str, &[(&str, &str)])] = &[
    (
        "lost_101",
        "sdgnstop",
        &[
            ("s_stgn01.tga", "sg_101frt.tga"),
            ("ststbkg8.tga", "sg_101bck.tga"),
        ],
    ),
    (
        "lost_280",
        "sdgnstop",
        &[
            ("s_stgn01.tga", "sg_280frn.tga"),
            ("ststbkg8.tga", "sg_280bck.tga"),
        ],
    ),
    ("lost_inn", "lvasgn07", &[("lv_plsff.bmp", "lv_plsbv.bmp")]),
    ("lost_bkk", "lvasgn10", &[("lv_plsff.bmp", "lv_plsbv.bmp")]),
    ("lost_hos", "sdgndntr", &[("s_stgn07.bmp", "lv_plshs.bmp")]),
];

/// The model with other pictures; names in it end with a zero byte, so their length may change.
fn swap_sbx_pictures(model: &[u8], swaps: &[(&str, &str)]) -> Vec<u8> {
    let mut out = Vec::with_capacity(model.len() + 8);
    let mut rest = model;
    while !rest.is_empty() {
        let swap = swaps.iter().find(|(from, _)| {
            rest.get(..from.len())
                .is_some_and(|n| n.eq_ignore_ascii_case(from.as_bytes()))
                && rest.get(from.len()) == Some(&0)
        });
        let taken = match swap {
            Some((from, to)) => {
                out.extend_from_slice(to.as_bytes());
                from.len()
            }
            None => {
                out.push(rest[0]);
                1
            }
        };
        rest = &rest[taken..];
    }
    out
}

/// A TGA of the picture that is clear where the picture is black.
fn cut_black_out(image: &i82_formats::image_fmt::DecodedImage) -> Vec<u8> {
    let [w, h] = [image.width, image.height].map(|n| (n as u16).to_le_bytes());
    let mut out = vec![
        0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, w[0], w[1], h[0], h[1], 32, 0x28,
    ];
    for px in image.rgba8.chunks_exact(4) {
        let seen = px[..3].iter().any(|&c| c > 12);
        out.extend([px[2], px[1], px[0], if seen { 255 } else { 0 }]);
    }
    out
}

/// Registers the synthetic Lost Features Vault static overlay files (`lostbike.vdf`,
/// cut turreted missile `.wdf`s, and the `lost_orph*.stf` museum props)
/// so both Native Desktop and Web WASM have full 1:1 Lost Vault support.
pub fn register_lost_features_static_overlays(overlay: &MemoryOverlayProvider) {
    if !overlay.exists("lostbike.vdf") {
        overlay.insert("lostbike.vdf", LOST_BIKE_VDF_TEXT.as_bytes().to_vec());
    }
    if !overlay.exists("grlirmit.wdf") {
        overlay.insert("grlirmit.wdf", LOST_GRLIRMIT_WDF_TEXT.as_bytes().to_vec());
    }
    if !overlay.exists("grradmit.wdf") {
        overlay.insert("grradmit.wdf", LOST_GRRADMIT_WDF_TEXT.as_bytes().to_vec());
    }
    for (idx, &(stem, _, _, _)) in LOST_MUSEUM_LAYOUT.iter().enumerate() {
        let stf_name = format!("lost_orph{idx}.stf");
        if !overlay.exists(&stf_name) {
            // Without BSP_Collision each exhibit is one solid box, 550 m long for `ref-road`.
            let stf_text = format!(
                "Structure_Object\r\nEntity_Data {{\r\n\tGeometry_Files {{\r\n\t\tMax_Radius = 40.0\r\n\t\t{stem}.six\r\n\t}}\r\n\tSurface_Audio_Type\tConcrete\r\n}}\r\nStructure_Data {{\r\n\tBSP_Collision\r\n}}\r\n"
            );
            overlay.insert(&stf_name, stf_text.into_bytes());
        }
    }
}

/// Synthesizes `m07a.msa` (pointing at the unshipped 35th retail terrain `m07a.mrm` plus
/// the unplaced retail `.sbx` museum models) along with
/// `m07a.map` and `m07a.tga` cloned from retail `m07` whenever `m07.msa` is available.
pub fn synthesize_m07a_overlay_from_m07(
    base: &dyn VfsProvider,
    overlay: &MemoryOverlayProvider,
) -> bool {
    register_lost_features_static_overlays(overlay);
    if overlay.exists("m07a.msa") {
        return true;
    }
    let Ok(m07_bytes) = base.read_bytes("m07.msa") else {
        return false;
    };
    let text = decode_i82_text(&m07_bytes);
    let mut patched = String::with_capacity(text.len() + 4096);
    for line in text.lines() {
        let trimmed = line.trim();
        let low = trimmed.to_ascii_lowercase();
        if low.starts_with("file:") && low.contains("m07.mrm") {
            patched.push_str(
                &line
                    .replace("m07.mrm", "m07a.mrm")
                    .replace("M07.MRM", "m07a.mrm"),
            );
            patched.push_str("\r\n");
        } else if low.starts_with("terrain_file:") {
            patched.push_str("Terrain_File: m07a.mrm\r\n");
        } else if low.starts_with("mission_description:") {
            patched.push_str(
                "Mission_Description: \"Lost Terrain: Construction Site Alt (m07a.mrm) + Orphan Vault\"\r\n",
            );
        } else if low.starts_with("sky_texture:") {
            // The cut storm sky of mission 7.
            patched.push_str("\tSky_Texture:\tht07sk00.bmp\r\n");
        } else if low.starts_with("horizon_texture:") {
            patched.push_str("\tHorizon_Texture:\tht07sl00.tga\r\n");
        } else if let Some((name, tone)) = [("red", 57), ("green", 45), ("blue", 29)]
            .into_iter()
            .find(|(name, _)| low.starts_with(&format!("fog_{name}:")))
        {
            // The ground fades into the foot of those hills, not into the night of mission 7.
            patched.push_str(&format!("\tFog_{name}:\t{tone}\r\n"));
        } else {
            patched.push_str(line);
            patched.push_str("\r\n");
        }
    }
    for &(new, retail, swaps) in LOST_SIGN_FACES {
        match base.read_bytes(&format!("{retail}.sbx")) {
            Ok(model) => overlay.insert(&format!("{new}.sbx"), swap_sbx_pictures(&model, swaps)),
            Err(e) => warn!("Lost Features: no {retail}.sbx, {new} stays away: {e}"),
        }
    }
    // Its picture has a black sheet around the tree and nothing that cuts it out.
    match (
        base.read_bytes("a_pinet1.sbx"),
        base.read_bytes("atwdpnt1.bmp"),
    ) {
        (Ok(model), Ok(tree)) => match i82_formats::image_fmt::decode_bmp(&tree) {
            Ok(tree) => {
                let swaps = [("atwdpnt1.bmp", "lost_pin.tga")];
                overlay.insert("lost_pin.sbx", swap_sbx_pictures(&model, &swaps));
                overlay.insert("lost_pin.tga", cut_black_out(&tree));
            }
            Err(e) => warn!("Lost Features: atwdpnt1.bmp: {e}"),
        },
        _ => warn!("Lost Features: the lost pine stays away"),
    }
    let spawn_x = 1126.72f32;
    let spawn_z = 959.77f32;
    for (idx, &(stem, lane, ahead, py)) in LOST_MUSEUM_LAYOUT.iter().enumerate() {
        if stem.starts_with("lost_") && !overlay.exists(&format!("{stem}.sbx")) {
            continue;
        }
        let px = spawn_x + lane;
        let pz = spawn_z + ahead;
        // One hung from a ceiling; the others would show the avenue their backs.
        let (x, y, z) = match stem {
            "sd23bbd0" => (-1.0, -1.0, 1.0),
            "lost_inn" | "lost_bkk" => (-1.0, 1.0, -1.0),
            _ => (1.0, 1.0, 1.0),
        };
        patched.push_str(&format!(
            "\r\nObject_Header {{\r\n\tTransform {{\r\n\t\t{x:.6}; 0.000000; 0.000000;\r\n\t\t0.000000; {y:.6}; 0.000000;\r\n\t\t0.000000; 0.000000; {z:.6};\r\n\t\t{px:.4}; {py:.4}; {pz:.4};\r\n\t}}\r\n\tFile: lost_orph{idx}.stf\r\n\tDriver: None\r\n\tDriver_ID: None\r\n\tName: LostVault_{stem}\r\n\tTeam: 0\r\n}}\r\n"
        ));
    }
    overlay.insert("m07a.msa", patched.into_bytes());
    for ext in ["map", "tga"] {
        let dst = format!("m07a.{ext}");
        if !overlay.exists(&dst)
            && let Ok(raw) = base.read_bytes(&format!("m07.{ext}"))
        {
            overlay.insert(&dst, raw);
        }
    }
    true
}

pub fn build_layered_vfs(
    base: Arc<dyn VfsProvider>,
    extra_overlays: Vec<Arc<dyn VfsProvider>>,
) -> ActiveVfs {
    let user_overlay = Arc::new(MemoryOverlayProvider::new());
    register_lost_features_static_overlays(&user_overlay);
    let _ = synthesize_m07a_overlay_from_m07(base.as_ref(), &user_overlay);
    let mut layers: Vec<Arc<dyn VfsProvider>> = Vec::with_capacity(extra_overlays.len() + 2);
    layers.push(user_overlay.clone());
    layers.extend(extra_overlays);
    layers.push(base);
    ActiveVfs {
        provider: Arc::new(LayeredVfs::new(layers)),
        overlay: user_overlay,
    }
}

/// Mount and name of everything a car shows on the outside. Bumpers fire nothing, so they are
/// not among the weapons; they come last to leave the numbers of the turrets alone.
fn visible_weapons(sim: &SimSession, vi: usize) -> Vec<(String, String)> {
    let slots = sim.vehicle_weapons.get(vi).into_iter().flatten();
    let spec = &sim.vehicles[vi].spec;
    let bumpers = [
        (spec.has_front_bumper, "Structo_Bumper"),
        (spec.has_carbide_cutters, "Carbide_Cutters"),
    ];
    slots
        .map(|w| (w.mount.clone(), w.id.clone()))
        .chain(
            (bumpers.into_iter().filter(|(fitted, _)| *fitted))
                .map(|(_, name)| ("Bumper".to_string(), name.to_string())),
        )
        .collect()
}

fn weapon_signature(weapons: &[(String, String)]) -> String {
    let parts: Vec<String> = weapons.iter().map(|(m, n)| format!("{m}:{n}")).collect();
    parts.join(",")
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sim_vehicle_mesh(
    commands: &mut Commands,
    parent: Entity,
    vehicle_id: u32,
    vdf_file: &str,
    variant_hint: &str,
    cdf_override: Option<&str>,
    paint_override: Option<&str>,
    active_weapons: &[(String, String)],
    include_cockpit: bool,
    pos: Vec3,
    rot: Quat,
    destroyed: bool,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> Option<Entity> {
    let tf = Transform::from_translation(pos).with_rotation(rot);
    let actual_vdf = if vdf_file.eq_ignore_ascii_case("user.vdf") {
        "litstock.vdf"
    } else {
        vdf_file
    };
    let vdf_bytes = vfs
        .read_bytes(actual_vdf)
        .or_else(|_| vfs.read_bytes("litstock.vdf"))
        .ok()?;
    let mut vdf = parse_vdf(&decode_i82_text(&vdf_bytes)).ok()?;
    let vdf_low = vdf_file.to_ascii_lowercase();
    let hint_low = variant_hint.to_ascii_lowercase();
    if vdf_low.contains("cut bike")
        || vdf_low.contains("cut motorcycle")
        || hint_low.contains("cut bike")
        || hint_low.contains("cut motorcycle")
    {
        vdf.variant_name = "Cut Bike Prototype".to_string();
    }
    let cdf_name = cdf_override.map(|s| s.to_string()).unwrap_or_else(|| {
        if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.clone()
        } else {
            format!("{}.cdf", vdf.chassis)
        }
    });
    let cdf_bytes = vfs.read_bytes(&cdf_name).ok()?;
    let cdf = parse_cdf(&decode_i82_text(&cdf_bytes)).ok()?;
    let lod = if destroyed {
        ModelLod::Hulk
    } else {
        ModelLod::Lod1
    };
    let entity = spawn_vehicle_with_cockpit_opt(
        commands,
        Some(parent),
        tf,
        &vdf,
        &cdf,
        lod,
        paint_override,
        active_weapons,
        include_cockpit,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .ok()?;
    let weapon_sig = weapon_signature(active_weapons);
    commands.entity(entity).insert(SimVehicleVisual {
        vehicle_id,
        vdf_file: actual_vdf.to_string(),
        cdf_file: cdf_name.to_ascii_lowercase(),
        paint_override: paint_override.map(|s| s.to_string()),
        paint_loaded: paint_override_ready_in_vfs(paint_override, vfs),
        weapon_sig,
        rendered_destroyed: destroyed,
        has_cockpit: include_cockpit && !destroyed,
        body: None,
    });
    Some(entity)
}

#[allow(clippy::too_many_arguments)]
fn spawn_mode_prop_visuals(
    commands: &mut Commands,
    root: Entity,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    for team in 1..=4 {
        if let Some(model) = i82_render::scene::trout_model(team, vfs)
            && let Ok(ent) = spawn_sbx_model(
                commands,
                Some(root),
                Transform::from_xyz(0.0, -500.0, 0.0),
                &model,
                ModelLod::Lod1,
                None,
                vfs,
                textures,
                meshes,
                materials,
                images,
            )
        {
            commands
                .entity(ent)
                .insert((TroutVisual { team }, Visibility::Hidden));
        }
    }

    if let Ok(bytes) = resolve_sbx_bytes("a_potato.sbx", vfs)
        && let Ok(model) = SbxModel::parse(&bytes)
        && let Ok(ent) = spawn_sbx_model(
            commands,
            Some(root),
            Transform::from_xyz(0.0, -500.0, 0.0),
            &model,
            ModelLod::Lod1,
            None,
            vfs,
            textures,
            meshes,
            materials,
            images,
        )
    {
        commands
            .entity(ent)
            .insert((HotPotatoVisual, Visibility::Hidden));
    }

    // Two cones make the gate of the next race checkpoint.
    if let Ok(bytes) = resolve_sbx_bytes("a_ptcone.sbx", vfs)
        && let Ok(model) = SbxModel::parse(&bytes)
    {
        for slot in [1u8, 2u8] {
            if let Ok(ent) = spawn_sbx_model(
                commands,
                Some(root),
                Transform::from_xyz(0.0, -500.0, 0.0).with_scale(Vec3::splat(2.8)),
                &model,
                ModelLod::Lod1,
                None,
                vfs,
                textures,
                meshes,
                materials,
                images,
            ) {
                commands
                    .entity(ent)
                    .insert((RaceCheckpointVisual { slot }, Visibility::Hidden));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_pedestrian_visual(
    commands: &mut Commands,
    parent: Entity,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> Entity {
    for ped_sbx in ["taurus.sbx", "skye.sbx", "dickie.sbx", "sheriff.sbx"] {
        if let Ok(bytes) = vfs.read_bytes(ped_sbx)
            && let Ok(model) = SbxModel::parse(&bytes)
            && let Ok(ent) = spawn_sbx_animated_rig(
                commands,
                Some(parent),
                Transform::default(),
                &model,
                ModelLod::Lod1,
                vfs,
                textures,
                meshes,
                materials,
                images,
            )
        {
            commands.entity(ent).insert((
                PedestrianVisual(ped_sbx),
                PedRig::default(),
                Visibility::Hidden,
            ));
            // Also spawn first-person Taurus arm + .45 handgun (fptaurus.sbx)
            if let Ok(fp_bytes) = vfs.read_bytes("fptaurus.sbx")
                && let Ok(fp_model) = SbxModel::parse(&fp_bytes)
                && let Ok(fp_ent) = spawn_sbx_animated_rig(
                    commands,
                    Some(parent),
                    Transform::default(),
                    &fp_model,
                    ModelLod::Lod1,
                    vfs,
                    textures,
                    meshes,
                    materials,
                    images,
                )
            {
                commands
                    .entity(fp_ent)
                    .insert((FirstPersonPedArm, Visibility::Hidden));
            }
            return ent;
        }
    }

    let jacket_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.14, 0.12, 0.16),
        perceptual_roughness: 0.72,
        ..default()
    });
    let jeans_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.30, 0.56),
        perceptual_roughness: 0.85,
        ..default()
    });
    let skin_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.88, 0.72, 0.58),
        perceptual_roughness: 0.65,
        ..default()
    });
    let shades_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.08),
        metallic: 0.7,
        perceptual_roughness: 0.18,
        ..default()
    });
    let gun_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.28, 0.28, 0.32),
        metallic: 0.85,
        perceptual_roughness: 0.35,
        ..default()
    });

    let leg_mesh = meshes.add(Cuboid::new(0.20, 0.80, 0.22));
    let torso_mesh = meshes.add(Cuboid::new(0.48, 0.64, 0.26));
    let arm_mesh = meshes.add(Cuboid::new(0.15, 0.54, 0.16));
    let head_mesh = meshes.add(Sphere::new(0.16));
    let shades_mesh = meshes.add(Cuboid::new(0.24, 0.07, 0.10));
    let gun_mesh = meshes.add(Cuboid::new(0.06, 0.10, 0.28));

    let root = commands
        .spawn((
            PedestrianVisual("taurus.sbx"),
            Transform::default(),
            Visibility::Hidden,
            ChildOf(parent),
        ))
        .id();

    commands.spawn((
        Mesh3d(leg_mesh.clone()),
        MeshMaterial3d(jeans_mat.clone()),
        Transform::from_xyz(-0.13, 0.40, 0.0),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(leg_mesh),
        MeshMaterial3d(jeans_mat),
        Transform::from_xyz(0.13, 0.40, 0.0),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(torso_mesh),
        MeshMaterial3d(jacket_mat.clone()),
        Transform::from_xyz(0.0, 1.12, 0.0),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(arm_mesh.clone()),
        MeshMaterial3d(jacket_mat.clone()),
        Transform::from_xyz(-0.33, 1.08, 0.0),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(arm_mesh),
        MeshMaterial3d(jacket_mat),
        Transform::from_xyz(0.32, 1.14, 0.20).with_rotation(Quat::from_rotation_x(-1.15)),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(gun_mesh),
        MeshMaterial3d(gun_mat),
        Transform::from_xyz(0.32, 1.24, 0.52),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(head_mesh),
        MeshMaterial3d(skin_mat),
        Transform::from_xyz(0.0, 1.62, 0.0),
        ChildOf(root),
    ));
    commands.spawn((
        Mesh3d(shades_mesh),
        MeshMaterial3d(shades_mat),
        Transform::from_xyz(0.0, 1.64, 0.13),
        ChildOf(root),
    ));
    root
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_playable_arena(
    commands: &mut Commands,
    level_name: &str,
    vfs: &dyn VfsProvider,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    render_cfg: &I82RenderConfig,
    cam_mode: CameraMode,
    game_mode: GameMode,
    bots_enabled: bool,
    scripts: bool,
) -> Result<
    (
        Entity,
        LoadedArenaSummary,
        DistanceFog,
        ActiveSim,
        HudArtwork,
    ),
    String,
> {
    let mut sim_render_cfg = render_cfg.clone();
    sim_render_cfg.spawn_static_vehicles = false;

    let (root, mut summary, fog) = spawn_arena(
        commands,
        level_name,
        vfs,
        meshes,
        materials,
        images,
        &sim_render_cfg,
    )
    .map_err(|e| e.to_string())?;

    let msa_name = if level_name.to_ascii_lowercase().ends_with(".msa") {
        level_name.to_string()
    } else {
        format!("{level_name}.msa")
    };
    let msa_bytes = vfs.read_bytes(&msa_name).map_err(|e| e.to_string())?;
    let msa = parse_msa(&decode_i82_text(&msa_bytes)).map_err(|e| e.to_string())?;
    let mrm_bytes = vfs
        .read_bytes(&msa.terrain_file)
        .map_err(|e| e.to_string())?;
    let mrm = MrmTerrain::parse(&mrm_bytes).map_err(|e| e.to_string())?;

    let sim = SimSession::from_arena_scripted(
        &msa_name,
        &msa,
        mrm,
        vfs,
        None,
        game_mode,
        bots_enabled,
        scripts && bots_enabled,
    );

    let mut textures = TextureCache::for_arena(render_cfg, msa.world.weather);
    let initial_player_vid = sim.player_vehicle_index().map(|i| sim.vehicles[i].id);
    for (vi, veh) in sim.vehicles.iter().enumerate() {
        let wlist = visible_weapons(&sim, vi);
        if spawn_sim_vehicle_mesh(
            commands,
            root,
            veh.id,
            &veh.spec.vdf_file,
            &veh.spec.name,
            Some(&veh.spec.cdf_file),
            veh.spec.paint_override.as_deref(),
            &wlist,
            Some(veh.id) == initial_player_vid,
            veh.position,
            veh.rotation,
            veh.destroyed,
            vfs,
            &mut textures,
            meshes,
            materials,
            images,
        )
        .is_some()
        {
            summary.vehicles_spawned += 1;
        }
    }
    spawn_mode_prop_visuals(
        commands,
        root,
        vfs,
        &mut textures,
        meshes,
        materials,
        images,
    );
    spawn_pedestrian_visual(
        commands,
        root,
        vfs,
        &mut textures,
        meshes,
        materials,
        images,
    );

    let artwork = HudArtwork::load_for_level(&msa_name, vfs, images);

    let prev_vehicle_poses = sim
        .vehicles
        .iter()
        .map(|v| (v.id, (v.position, v.rotation)))
        .collect();
    let prev_ped_pose = (sim.pedestrian.position, sim.pedestrian.yaw);
    let init_chase_yaw = sim
        .player_vehicle_index()
        .map(|i| {
            let f = sim.vehicles[i].forward();
            f.x.atan2(f.z)
        })
        .unwrap_or(0.0);

    let init_env_timers: Vec<f32> = sim
        .world
        .env_sounds
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            if s.max_interval <= 0.0 {
                0.0
            } else {
                // The first wait is drawn like all the others (0x101f0f20).
                let span = (s.max_interval - s.min_interval).max(1.0);
                s.min_interval + ((idx as f32 + 1.0) * 13.7) % span
            }
        })
        .collect();

    let sticky_sounds: Vec<(Vec3, String, f32)> = msa
        .objects
        .iter()
        .flat_map(|obj| {
            let pos = Vec3::from_array(obj.position);
            obj.sticky_sounds()
                .into_iter()
                .filter(|ss| ss.max_interval <= 0.0 && !is_unshipped_retail_asset(&ss.file))
                .map(move |ss| (pos, ss.file.to_ascii_lowercase(), ss.radius))
        })
        .collect();

    let mut sim = sim;
    if let Some(rt) = sim.mission_runtime.as_mut() {
        rt.present_scenes();
    }
    let init_player_ignition = sim.player_vehicle_index().map(|pi| {
        let v = &sim.vehicles[pi];
        (v.id, v.engine_running, v.ignition_delay())
    });
    let init_player_siren_active = sim.player_siren().active;

    Ok((
        root,
        summary,
        fog,
        ActiveSim {
            session: sim,
            fresh: true,
            results_now: false,
            mouse_steer: None,
            frozen: false,
            cam_mode,
            accumulator: 0.0,
            arena_root: root,
            skid_tracks: HashMap::new(),
            prev_vehicle_poses,
            prev_ped_pose,
            pending_ped_input: default(),
            chase_yaw: init_chase_yaw,
            chase_reach: None,
            chase_pitch: 0.174_532_92,
            show_scoreboard: false,
            show_wireframe_map: false,
            mp_status: "SOLO + BOTS".to_string(),
            pending_sbx_explosions: Vec::new(),
            gun_loops: HashMap::new(),
            pending_muzzle_flashes: Vec::new(),
            pending_water_wakes: Vec::new(),
            pending_paint_dents: Vec::new(),
            pending_score_ticker: None,
            last_banner_text: String::new(),
            prev_internal_damage: [0.0; 4],
            respawn_armed_until: 0.0,
            pad_special_held: false,
            dead_for: 0.0,
            prev_in_water: false,
            prev_race_gate: None,
            prev_contacts: None,
            prev_player_ignition: init_player_ignition,
            prev_player_siren_active: init_player_siren_active,
            cranking_active: false,
            last_potato_beep_time: -10.0,
            underground_blend: 0.0,
            look_yaw_offset: 0.0,
            cockpit_look: 0.0,
            cinematic_view: 0,
            target_view_swapped: false,
            target_view_drawn: None,
            from_above: 0.0,
            binoculars: false,
            ped_eye: None,
            ped_arm: 0.0,
            ped_look: None,
            watching: None,
            chase_distance: 1.0,
            arm_dead_secs: 0.0,
            free_eye: None,
            own_wreck: None,
            eye_keys: default(),
            chase_distance_chosen: false,
            on_roof_for: 0.0,
            scores_at_end: false,
            old_ruins: OldRuins::default(),
            paint_hits: PaintHits::default(),
            match_end_yaw: 0.0,
            handgun: default(),
            gamepad_input: None,
            gamepad_look: (0.0, 0.0),
            #[cfg(not(target_arch = "wasm32"))]
            rumble: None,
            key_pedals: [0.0; 2],
            pending_actions: Vec::new(),
            env_sound_timers: init_env_timers,
            sticky_sounds,
            persisted_custom_vdf: None,
            next_build: None,
            persisted_vehicle_vdf: None,
            persisted_time_limit_min: 0,
            persisted_condition_limit: 0,
            persisted_team_count: 0,
            persisted_potato_timer_sec: 60,
            persisted_ai_skill: 1,
            persisted_solo_bot_count: None,
            persisted_custom_ai_roster: None,
            thunder_timer: 11.0,
            thunder_flash_timer: 0.0,
            thunder_sound_delay: -1.0,
            keybindings: KeyBindings::default(),
            scene: scene::Scene::default(),
            subtitles: if vfs.exists("subtitle.txt") {
                vfs.read_bytes("subtitle.txt")
                    .ok()
                    .map(|b| {
                        i82_formats::ascii::parse_subtitle_txt(
                            &i82_formats::ascii::decode_i82_text(&b),
                        )
                    })
                    .unwrap_or_default()
            } else {
                Default::default()
            },
            stream_mp: StreamMpCoalescer::default(),
        },
        artwork,
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn setup_initial_scene(
    mut commands: Commands,
    vfs: Res<ActiveVfs>,
    launch: Res<LaunchConfigRes>,
    mut render_cfg: ResMut<I82RenderConfig>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut clear_color: ResMut<ClearColor>,
    audio_bank: Option<ResMut<I82AudioBank>>,
) {
    *render_cfg = launch.0.render_config.clone();
    if let Some(saved) =
        crate::shell::state::ShellPersistedSettings::load(launch.0.resolved_game_dir.as_ref())
    {
        crate::shell::apply_saved_graphics(&saved, &mut render_cfg);
    }
    let vfx = VfxAssets::create(
        vfs.provider.as_ref(),
        &mut meshes,
        &mut materials,
        &mut images,
    );
    commands.insert_resource(vfx);
    // The menu's startup may already have put the saved volumes in the bank.
    if let Some(mut bank) = audio_bank {
        bank.load_vol_overrides(vfs.provider.as_ref(), &launch.0.level);
    } else {
        let mut bank = I82AudioBank::new();
        bank.load_vol_overrides(vfs.provider.as_ref(), &launch.0.level);
        commands.insert_resource(bank);
    }

    let (cam_pos, cam_target, fog, summary, maybe_sim, maybe_art) =
        if let Some(vdf_name) = &launch.0.vehicle_showcase {
            let (p, t, f, s) = spawn_vehicle_showcase(
                &mut commands,
                vdf_name,
                vfs.provider.as_ref(),
                &mut meshes,
                &mut materials,
                &mut images,
                &mut clear_color,
            );
            (p, t, f, s, None, None)
        } else if launch.0.start_in_menu {
            clear_color.0 = Color::srgb(0.02, 0.04, 0.08);
            (
                Vec3::new(0.0, 20.0, 40.0),
                Vec3::ZERO,
                None,
                LoadedArenaSummary {
                    level_name: launch.0.level.clone(),
                    description: "DynaDyne 8200 Main Menu".to_string(),
                    ..default()
                },
                None,
                None,
            )
        } else {
            match spawn_playable_arena(
                &mut commands,
                &launch.0.level,
                vfs.provider.as_ref(),
                &mut meshes,
                &mut materials,
                &mut images,
                &render_cfg,
                launch.0.initial_camera_mode,
                launch.0.initial_game_mode,
                launch.0.bots_enabled,
                true,
            ) {
                Ok((_root, summary, fog, mut active_sim, art)) => {
                    clear_color.0 = fog.color;
                    if !launch.0.bots_enabled && active_sim.session.mission_runtime.is_none() {
                        // `--no-bots` also means the drivers the map places.
                        (active_sim.session).set_solo_bot_count(0, vfs.provider.as_ref());
                    }
                    let (p, t) = chase_camera_pose(&active_sim.session, active_sim.cam_mode);
                    (p, t, Some(fog), summary, Some(active_sim), Some(art))
                }
                Err(err) => {
                    error!("Failed to load arena {}: {err}", launch.0.level);
                    (
                        Vec3::new(0.0, 20.0, 40.0),
                        Vec3::ZERO,
                        None,
                        LoadedArenaSummary {
                            level_name: launch.0.level.clone(),
                            description: format!("Load error: {err}"),
                            ..default()
                        },
                        None,
                        None,
                    )
                }
            }
        };

    let (transform, yaw, pitch) = compute_camera_transform(
        cam_pos,
        cam_target,
        launch.0.camera_override.as_ref(),
        launch.0.look_at,
    );

    let mut cam = commands.spawn((
        Camera3d::default(),
        IsDefaultUiCamera,
        i82_render::tonemapping_for_config(&render_cfg),
        i82_render::deband_dither_for_config(&render_cfg),
        transform,
        FlyCamera {
            yaw,
            pitch,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: RETAIL_VERTICAL_FOV,
            near: 0.2,
            far: 8000.0,
            ..default()
        }),
    ));
    if let Some(fog_comp) = fog {
        cam.insert(fog_comp);
    }

    if let Some(art) = maybe_art {
        commands.insert_resource(art);
    }
    if let Some(mut active_sim) = maybe_sim {
        active_sim.keybindings = launch.0.initial_keybindings.clone();
        let hud_snap = active_sim.session.hud_snapshot_with_helpers(false);
        let beacon_dist = mission_beacon_dist_m(&active_sim.session);
        let mission_notification = active_sim
            .session
            .mission_runtime
            .as_ref()
            .and_then(|rt| rt.notification_text().map(ToOwned::to_owned));
        commands.insert_resource(HudState {
            snapshot: hud_snap,
            cam_mode: active_sim.cam_mode,
            look_yaw_offset: active_sim.look_yaw_offset,
            fog_1999: render_cfg.authentic_1999_fog,
            muted: false,
            visible: true,
            show_scoreboard: active_sim.show_scoreboard,
            show_wireframe_map: active_sim.show_wireframe_map,
            touch_buttons: false,
            mp_status: active_sim.mp_status.clone(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: beacon_dist,
            mission_notification,
            scene: false,
            lost_features: false,
            is_scripted_mission: active_sim.session.mission_runtime.is_some()
                && active_sim.session.mode_runtime.mode != GameMode::Race,
        });
        commands.insert_resource(active_sim);
    }
    commands.insert_resource(summary);
}

pub fn spawn_vehicle_showcase(
    commands: &mut Commands,
    vdf_name: &str,
    vfs: &dyn VfsProvider,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    clear_color: &mut ClearColor,
) -> (Vec3, Vec3, Option<DistanceFog>, LoadedArenaSummary) {
    clear_color.0 = Color::srgb(0.16, 0.19, 0.25);

    let root = commands
        .spawn((ArenaRoot, Transform::default(), Visibility::default()))
        .id();

    commands.spawn((
        DirectionalLight {
            illuminance: 14_000.0,
            shadow_maps_enabled: false,
            color: Color::srgb(1.0, 0.96, 0.90),
            ..default()
        },
        Transform::from_xyz(14.0, 20.0, 12.0).looking_at(Vec3::ZERO, Vec3::Y),
        ChildOf(root),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 4_500.0,
            shadow_maps_enabled: false,
            color: Color::srgb(0.75, 0.85, 1.0),
            ..default()
        },
        Transform::from_xyz(-12.0, 8.0, -14.0).looking_at(Vec3::ZERO, Vec3::Y),
        ChildOf(root),
    ));

    commands.insert_resource(GlobalAmbientLight {
        color: Color::srgb(0.85, 0.88, 0.95),
        brightness: 420.0,
        ..default()
    });

    let floor_mesh = meshes.add(Plane3d::default().mesh().size(80.0, 80.0));
    let floor_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.24, 0.25, 0.27),
        perceptual_roughness: 0.88,
        metallic: 0.05,
        ..default()
    });
    commands.spawn((
        Mesh3d(floor_mesh),
        MeshMaterial3d(floor_mat),
        Transform::from_xyz(0.0, 0.0, 0.0),
        ChildOf(root),
    ));

    let vdf_file = if vdf_name.to_ascii_lowercase().ends_with(".vdf") {
        vdf_name.to_string()
    } else {
        format!("{vdf_name}.vdf")
    };

    let mut summary = LoadedArenaSummary {
        level_name: vdf_file.clone(),
        description: format!("Vehicle Showcase: {vdf_file}"),
        default_camera_pos: [4.8, 2.3, 5.6],
        default_camera_target: [0.0, 0.95, 0.0],
        ..default()
    };

    let mut textures = TextureCache::new();
    match vfs.read_bytes(&vdf_file) {
        Ok(vdf_bytes) => match parse_vdf(&decode_i82_text(&vdf_bytes)) {
            Ok(vdf) => {
                let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    vdf.chassis.clone()
                } else {
                    format!("{}.cdf", vdf.chassis)
                };
                match vfs.read_bytes(&cdf_file) {
                    Ok(cdf_bytes) => match parse_cdf(&decode_i82_text(&cdf_bytes)) {
                        Ok(cdf) => {
                            summary.description =
                                format!("{} ({})", cdf.chassis.name, vdf.variant_name);
                            if let Err(err) = spawn_vehicle(
                                commands,
                                Some(root),
                                Transform::from_xyz(0.0, 0.0, 0.0),
                                &vdf,
                                &cdf,
                                vfs,
                                &mut textures,
                                meshes,
                                materials,
                                images,
                            ) {
                                error!("Failed to spawn showcase vehicle {vdf_file}: {err}");
                            } else {
                                summary.vehicles_spawned = 1;
                            }
                        }
                        Err(err) => error!("Failed to parse {cdf_file}: {err}"),
                    },
                    Err(err) => error!("Failed to read {cdf_file}: {err}"),
                }
            }
            Err(err) => error!("Failed to parse {vdf_file}: {err}"),
        },
        Err(err) => error!("Failed to read {vdf_file}: {err}"),
    }
    summary.missing_assets = textures.missing;

    (
        Vec3::from_array(summary.default_camera_pos),
        Vec3::from_array(summary.default_camera_target),
        None,
        summary,
    )
}

pub fn compute_camera_transform(
    default_pos: Vec3,
    default_target: Vec3,
    override_cam: Option<&CameraOverride>,
    look_at: Option<Vec3>,
) -> (Transform, f32, f32) {
    if let Some(ov) = override_cam {
        if let Some(target) = look_at {
            let tf = Transform::from_translation(ov.pos).looking_at(target, Vec3::Y);
            let (yaw, pitch, _) = tf.rotation.to_euler(EulerRot::YXZ);
            return (tf, yaw, pitch);
        }
        let yaw = ov.yaw_deg.to_radians();
        let pitch = ov.pitch_deg.to_radians();
        let tf = Transform::from_translation(ov.pos).with_rotation(Quat::from_euler(
            EulerRot::YXZ,
            yaw,
            pitch,
            0.0,
        ));
        return (tf, yaw, pitch);
    }

    let target = look_at.unwrap_or(default_target);
    let tf = Transform::from_translation(default_pos).looking_at(target, Vec3::Y);
    let (yaw, pitch, _) = tf.rotation.to_euler(EulerRot::YXZ);
    (tf, yaw, pitch)
}

/// Pull a third-person chase camera forward along `pivot -> desired` if a solid wall,
/// building, or low canopy (such as the `a02` mobile-home awning) obstructs the sightline,
/// and avoid snapping the camera up onto overhead roofs above the vehicle.
pub fn clamp_camera_against_world(
    world: &i82_sim::world::SimWorld,
    pivot: Vec3,
    desired: Vec3,
) -> Vec3 {
    let delta = desired - pivot;
    let dist = delta.length();
    let mut best = desired;
    let low_off = Vec3::Y * -0.65;
    if dist > 1.5 {
        // Exact retail two-sided solid/mesh/canopy raycast along both the center sightline and a
        // lower frustum ray (-0.65m Y) so ledges, awnings, and canopies right beneath the
        // camera lens (e.g. a02 mobile home awning behind spawn) cannot occlude the car body.
        // Both rays start at the pivot: 0.65 m lower is at deck height on ramps, where the ray
        // hits the ramp under the car and collapses the camera into the chassis.
        let hit_center = world.camera_ray_fraction(pivot, desired);
        let hit_lower = world.camera_ray_fraction(pivot, desired + low_off);
        let earliest = match (hit_center, hit_lower) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some(hit_t) = earliest {
            let safe_t = (hit_t - 0.65 / dist).clamp(0.18, 1.0);
            best = pivot + delta * safe_t;
        }
        let sub_delta = best - pivot;
        const STEPS: usize = 16;
        // A wall already touched beside the car does not hide it: only one the arm runs into
        // shortens it, or the camera jumps onto the roof for a picture.
        let mut last_clear = None;
        for i in 4..=STEPS {
            let t = i as f32 / STEPS as f32;
            let sample = pivot + sub_delta * t;
            if world
                .resolve_horizontal_collision(sample, 0.45, 0.85)
                .is_none()
            {
                last_clear = Some(sample);
            } else if let Some(clear) = last_clear {
                best = clear;
                break;
            }
        }
    }
    let ground = world.sample_ground(best).height;
    let floor_y = if ground <= pivot.y + 1.25 {
        ground
    } else {
        world
            .terrain
            .sample_height(best.x, best.z)
            .unwrap_or(pivot.y - 1.5)
    };
    // The view from behind the heels is meant to be that low.
    let above = (desired.y - pivot.y + 1.0).clamp(0.3, 0.9);
    let clamped = Vec3::new(best.x, best.y.max(floor_y + above), best.z);
    // Shorten the drop with the arm so the re-check stays on the same sightline.
    let low_off = low_off * ((clamped - pivot).length() / dist.max(0.01)).min(1.0);
    let post_hit = match (
        world.camera_ray_fraction(pivot, clamped),
        world.camera_ray_fraction(pivot, clamped + low_off),
    ) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    if let Some(hit_t) = post_hit {
        let cd = clamped - pivot;
        let cdist = cd.length().max(0.01);
        let safe_t = (hit_t - 0.65 / cdist).clamp(0.15, 1.0);
        keep_off_walls(world, pivot, pivot + cd * safe_t)
    } else {
        keep_off_walls(world, pivot, clamped)
    }
}

/// Tunnel walls lean over the road: a picture corner beside them would look out of the mine.
fn keep_off_walls(world: &i82_sim::world::SimWorld, pivot: Vec3, eye: Vec3) -> Vec3 {
    const ROOM: f32 = 0.6;
    let side = (eye - pivot).cross(Vec3::Y).normalize_or_zero();
    [side, -side].iter().fold(eye, |kept, &dir| {
        match world.camera_ray_fraction(eye, eye + dir * ROOM) {
            Some(t) => kept - dir * ROOM * (1.0 - t),
            None => kept,
        }
    })
}

/// How much of the sky above is shut out by a tunnel or a hall, 0 to 1.
fn roof_over(world: &i82_sim::world::SimWorld, eye: Vec3) -> f32 {
    let up = [(0., 0.), (3., 0.), (-3., 0.), (0., 3.), (0., -3.)].map(|(x, z)| {
        let to = eye + Vec3::new(x * 2.0, 40.0, z * 2.0);
        f32::from(world.camera_ray_fraction(eye, to).is_some())
    });
    up.iter().sum::<f32>() / up.len() as f32
}

/// How far outside the car's box the camera is; below zero it is inside.
fn clear_of_car(
    spec: &i82_sim::vehicle::VehiclePhysicsSpec,
    pos: Vec3,
    rot: Quat,
    eye: Vec3,
) -> f32 {
    let p = rot.inverse() * (eye - pos);
    (spec.bbox_min - p).max(p - spec.bbox_max).max_element()
}

fn inside_car(
    spec: &i82_sim::vehicle::VehiclePhysicsSpec,
    pos: Vec3,
    rot: Quat,
    eye: Vec3,
) -> bool {
    clear_of_car(spec, pos, rot, eye) <= 0.3
}

/// How much of the view from above is left (0 to 1). It comes at once, stays while the camera
/// would still be close to the car, and then glides back, so a wall cannot make it flicker.
fn from_above_left(left: f32, clear: f32, dt: f32) -> f32 {
    if clear <= 0.3 || (left > 0.0 && clear < 1.5) {
        1.0 + 0.5 / 0.4
    } else {
        (left - dt / 0.4).max(0.0)
    }
}

/// A car leaning on a rock has no room behind it for the camera: the steepest arm that is needed
/// to get clear, looking down at the car.
fn view_from_above(
    world: &i82_sim::world::SimWorld,
    spec: &i82_sim::vehicle::VehiclePhysicsSpec,
    pos: Vec3,
    rot: Quat,
    behind: Vec3,
) -> (Vec3, Vec3) {
    let middle = pos + rot * spec.bbox_center;
    let ground = (world.terrain.sample_height(middle.x, middle.z)).unwrap_or(middle.y);
    let from = middle.with_y(middle.y.max(ground + 0.5));
    let length = behind.distance(middle).max(4.0);
    let back = (behind - middle).with_y(0.0).normalize_or(Vec3::NEG_Z);
    let arm = |degrees: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let to = from + (back * cos + Vec3::Y * sin) * length;
        let free = world.camera_ray_fraction(from, to).unwrap_or(1.0);
        from.lerp(to, (free - 0.5 / length).max(0.0))
    };
    let roomy = |eye: &Vec3| eye.distance(from) >= 3.5 && !inside_car(spec, pos, rot, *eye);
    let eye = [35.0, 50.0, 65.0]
        .into_iter()
        .map(arm)
        .find(roomy)
        .unwrap_or(from + (back * 0.1 + Vec3::Y) * length);
    (eye, middle)
}

/// Far behind the car, a rise in the ground can stand in the way: stops the camera in front of it.
fn in_front_of_hills(world: &i82_sim::world::SimWorld, pivot: Vec3, eye: Vec3) -> Vec3 {
    let steps = pivot.distance(eye).ceil().max(1.0) as i32;
    let at = |i: i32| pivot.lerp(eye, i as f32 / steps as f32);
    let hidden = |p: Vec3| (world.terrain.sample_height(p.x, p.z)).is_some_and(|h| h > p.y);
    // The first metres belong to the car, which may stand against a slope.
    (3..=steps)
        .find(|&i| hidden(at(i)))
        .map_or(eye, |i| at(i - 1))
}

/// Chase view of `0x100c2dd0`, checked against the live game: from the middle of the car, back
/// along a 10 degree downward line and up a little, looking parallel to that line.
fn retail_chase_view(
    spec: &i82_sim::vehicle::VehiclePhysicsSpec,
    pos: Vec3,
    rot: Quat,
    yaw: f32,
    pitch: f32,
) -> (Vec3, Vec3) {
    let d = (1.5 * spec.view_radius).min(5.5);
    // Our own oversized bodies (UFO, helicopter, robot) would otherwise swallow the camera.
    let back = (1.57 * d)
        .max(spec.half_length + 2.0)
        .max(3.0 * spec.half_height)
        .max(2.0 * spec.half_width);
    let pivot = pos + rot * spec.bbox_center;
    let look = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::Z;
    let eye = pivot - look * back + Vec3::Y * (0.5 * d);
    (eye, look)
}

/// On-foot chase view measured in the running 1999 game: 2.11 m behind, 2.16 m up, pitched
/// down 10 degrees. Retail ignores vehicles here, so a car never moves the camera.
fn ped_chase_camera(world: &i82_sim::world::SimWorld, ppos: Vec3, fwd: Vec3) -> (Vec3, Vec3) {
    let pos = clamp_camera_against_world(
        world,
        ppos + Vec3::Y * 1.45,
        ppos - fwd * 2.109 + Vec3::Y * 2.156,
    );
    (pos, pos + fwd * 10.0 - Vec3::Y * 1.763)
}

/// 1 for a look to the left, -1 to the right, 0 ahead or behind.
fn side_look(offset: f32) -> f32 {
    if (offset.abs() - std::f32::consts::FRAC_PI_2).abs() < 0.1 {
        offset.signum()
    } else {
        0.0
    }
}

/// Whether a camera stands so close to a person that it would look out from inside the body.
fn too_close_to_see(eye: Vec3, feet: Vec3) -> bool {
    let spine = feet + Vec3::Y * (eye.y - feet.y).clamp(0.3, 1.8);
    eye.distance(spine) < 0.45
}

/// Target view of `0x100c3750`: behind one car, facing the other. The odd aim, from below the
/// near car and then tipped down by that angle, is the original's.
fn target_view(near: Vec3, far: Vec3, radius: f32) -> (Vec3, Vec3) {
    let d = radius.min(7.0) * if radius < 1.1 { 1.5 } else { 1.0 };
    let back = 2.5 * if radius < 1.1 { 1.5 } else { 1.0 };
    let to = (far - (near - Vec3::Y * back * radius)).normalize_or(Vec3::Z);
    let look =
        Quat::from_rotation_y(to.x.atan2(to.z)) * Quat::from_rotation_x(to.y.asin()) * Vec3::Z;
    (near - look * 2.5 * d + Vec3::Y * 0.8 * d, look)
}

/// 0x100c3a60: nobody is looked at from behind the other car at more than 150 m.
fn swapped_view_in_reach(sim: &SimSession) -> bool {
    let middle = |v: &VehicleState| v.position + v.rotation * v.spec.bbox_center;
    let other = (sim.target_lock.targeted_vehicle_id).and_then(|id| sim.target_body(id));
    let own = match sim.player_vehicle_index() {
        Some(i) => middle(&sim.vehicles[i]),
        None => sim.pedestrian.position + PERSON_MIDDLE,
    };
    other.is_some_and(|other| own.distance_squared(middle(other)) <= 150. * 150.)
}

/// Match over, results not yet open: `0x100d87f3` circles the car.
fn match_end_view_active(sim: &SimSession) -> bool {
    let mr = &sim.mode_runtime;
    mr.match_over && !mr.match_exit_due() && sim.mission_runtime.is_none()
}

/// `0x100c5470`: 15 degrees down, 4.08 radii back.
fn match_end_view(sim: &SimSession, pivot: Vec3, radius: f32, yaw: f32) -> (Vec3, Vec3) {
    let look = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(0.2618) * Vec3::Z;
    let eye = clamp_camera_against_world(&sim.world, pivot, pivot - look * 4.08 * radius);
    (eye, eye + look)
}

/// The view the HUD goes by. The original shows gauges and radar only to a living driver, and
/// not in the circling, fixed or reversed views (`0x101408f0`).
fn hud_view(sim: &ActiveSim) -> CameraMode {
    let on_foot = sim.session.player_control == ControlMode::OnFoot;
    let wrecked = !on_foot && sim.session.awaiting_respawn();
    match sim.cam_mode {
        _ if wrecked
            || sim.binoculars
            || sim.watching.is_some()
            || sim.free_eye.is_some()
            || match_end_view_active(&sim.session) =>
        {
            CameraMode::Cinematic
        }
        CameraMode::Target if sim.target_view_swapped => CameraMode::Cinematic,
        mode => mode,
    }
}

/// The chase camera's distance after `dt`, on its way from `old` to `far`.
fn eased_reach(old: f32, far: f32, dt: f32) -> f32 {
    far.min(old + (far - old) * (15.0 * dt).min(1.0))
}

/// The four F4 cameras, fixed to the car (0x10059264): past the left front wheel, back past
/// the left rear wheel, under the nose, and straight down from above.
fn cinematic_view(
    spec: &i82_sim::vehicle::VehiclePhysicsSpec,
    pos: Vec3,
    rot: Quat,
    view: u8,
) -> (Vec3, Vec3) {
    let [front, _, rear, _] = spec.wheel_offsets;
    let flies = spec.locomotion == i82_sim::vehicle::ChassisLocomotion::HoverAircraft;
    let (at, dir) = match view {
        // No wheels to look past: beside the hull, ahead and back, and from below the nose.
        0 | 1 if flies => {
            let back = if view == 0 { -1. } else { 1. };
            let at = Vec3::new(
                spec.bbox_max.x + 1.2,
                spec.bbox_center.y,
                spec.half_length * 0.9 * back,
            );
            (at, Vec3::new(-0.35, 0., -back))
        }
        2 if flies => (
            Vec3::new(0., spec.bbox_min.y - 0.3, spec.bbox_max.z),
            Vec3::Z,
        ),
        0 => (Vec3::new(front.x + 1., 0.6, front.z - 1.), Vec3::Z),
        1 => (Vec3::new(rear.x + 1., 0.6, rear.z + 1.), Vec3::NEG_Z),
        2 => (Vec3::new(0., 0.34, front.z - 0.2), Vec3::Z),
        _ => {
            // 0x100c5271. North stays up on the screen, whichever way the car faces.
            let pivot = pos + rot * spec.bbox_center;
            let height = (20. * spec.view_radius).min(50.);
            return (pivot + Vec3::new(0., height, -0.2), pivot);
        }
    };
    let eye = pos + rot * at;
    (eye, eye + rot * dir * 10.)
}

/// Half the size of a person, for the cameras that go by it.
const PERSON_RADIUS: f32 = 1.0;
const PERSON_MIDDLE: Vec3 = Vec3::new(0., 0.9, 0.);

/// The same key on foot (0x1009219e): past the left shoulder, from ahead looking back, low
/// behind the heels, and from above.
fn cinematic_view_on_foot(feet: Vec3, yaw: f32, view: u8) -> (Vec3, Vec3) {
    let (at, turn, pitch) = match view {
        0 => (Vec3::new(1.5, 1., -2.), 0., 0.),
        1 => (Vec3::new(0., 2.5, 2.5), std::f32::consts::PI, 0.376_99),
        2 => (Vec3::new(0., 0.34, -1.4), 0., 0.),
        _ => {
            let middle = feet + PERSON_MIDDLE;
            return (middle + Vec3::new(0., 20. * PERSON_RADIUS, -0.2), middle);
        }
    };
    let eye = feet + Quat::from_rotation_y(yaw) * at;
    let look = Quat::from_rotation_y(yaw + turn) * Quat::from_rotation_x(pitch) * Vec3::Z;
    (eye, eye + look * 10.)
}

/// 0x100c6e99: the view from above keeps 15 m over a roof, however high it is.
fn above_roofs(world: &i82_sim::world::SimWorld, eye: Vec3, target: Vec3) -> Vec3 {
    let high = target + Vec3::Y * 300.;
    let roof = world
        .camera_ray_fraction(high, target)
        .map(|f| high.y - 300. * f);
    eye.with_y(roof.map_or(eye.y, |y| eye.y.max(y + 15.)))
}

/// `clear` becomes the room between the car and a camera behind it, see `from_above_left`.
fn chase_camera_pose_from_sim(sim_res: &ActiveSim, clear: &mut f32) -> (Vec3, Vec3) {
    let sim = &sim_res.session;
    // Away from the car's middle by the player's own factor, but never into a wall.
    let mut chase = |v: &i82_sim::vehicle::VehicleState, pos: Vec3, rot: Quat| {
        let (eye, look) =
            retail_chase_view(&v.spec, pos, rot, sim_res.chase_yaw, sim_res.chase_pitch);
        let middle = pos + rot * v.spec.bbox_center;
        let mut eye = middle + (eye - middle) * sim_res.chase_distance;
        if sim_res.chase_distance > 1.0 || sim_res.watching.is_some() {
            let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
            eye = in_front_of_hills(&sim.world, pivot, eye);
        }
        let raw = eye;
        let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
        let eye = clamp_camera_against_world(&sim.world, pivot, raw);
        *clear = clear_of_car(&v.spec, pos, rot, eye);
        let share = from_above_left(sim_res.from_above, *clear, 0.0).min(1.0);
        if share > 0.0 {
            let above = view_from_above(&sim.world, &v.spec, pos, rot, raw);
            return (eye.lerp(above.0, share), (eye + look).lerp(above.1, share));
        }
        (eye, eye + look)
    };
    if let Some(v) = sim_res.watching.and(sim_res.followed_vehicle()) {
        let (pos, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
        return chase(v, pos, rot);
    }
    let mode = if sim_res.seen_from_outside() {
        CameraMode::Chase
    } else {
        sim_res.cam_mode
    };
    if let Some(pidx) = sim.player_vehicle_index() {
        let v = &sim.vehicles[pidx];
        let (pos, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
        // The dead watch their wreck.
        let pos = sim_res.own_wreck.filter(|_| v.destroyed).unwrap_or(pos);
        let fwd = (rot * Vec3::Z).normalize_or(Vec3::Z);
        if match_end_view_active(sim) && mode != CameraMode::FreeCam {
            let pivot = pos + rot * v.spec.bbox_center;
            return match_end_view(sim, pivot, v.spec.view_radius, sim_res.match_end_yaw);
        }
        if sim_res.binoculars && mode != CameraMode::FreeCam {
            let flat = fwd.with_y(0.0).normalize_or(Vec3::Z);
            let eye = pos + Vec3::Y * (v.spec.half_height + 0.9) + flat * 0.3;
            return (
                eye,
                eye + Quat::from_rotation_y(sim_res.look_yaw_offset) * flat,
            );
        }
        if mode == CameraMode::Cinematic {
            let (eye, target) = cinematic_view(&v.spec, pos, rot, sim_res.cinematic_view);
            if sim_res.cinematic_view < 3 {
                // A wreck has sunk, which would put the eye under the ground.
                let ground = (v.destroyed).then(|| sim.world.sample_ground(pos + Vec3::Y).height);
                let up = ground.map_or(0., |y| (y + 0.4 - eye.y).max(0.));
                return (eye + Vec3::Y * up, target + Vec3::Y * up);
            }
            return (above_roofs(&sim.world, eye, target), target);
        }
        let (raw_pos, target) = match mode {
            CameraMode::Hood => {
                let ahead = Quat::from_rotation_y(sim_res.cockpit_look) * Vec3::Z * 30.0;
                let mut eye = hood_mount(&v.spec);
                // Aside and behind are the cab and the roof, so look over them and their guns.
                let turned = (sim_res.cockpit_look.abs() / 0.8).min(1.0);
                eye.y += (v.spec.bbox_max.y + 0.8 - eye.y).max(0.0) * turned;
                (pos + rot * eye, pos + rot * (eye + ahead))
            }
            CameraMode::Interior => {
                let look_dir = v.spec.cockpit_look - v.spec.cockpit_eye;
                (
                    pos + rot * v.spec.cockpit_eye,
                    pos + rot
                        * (v.spec.cockpit_eye
                            + Quat::from_rotation_y(sim_res.cockpit_look) * look_dir),
                )
            }
            CameraMode::Target => {
                let other = sim
                    .target_lock
                    .targeted_vehicle_id
                    .and_then(|tid| sim.target_body(tid))
                    .filter(|o| !o.destroyed);
                if let Some(o) = other {
                    let (opos, orot) =
                        sim_res.interpolated_vehicle_pose(o.id, o.position, o.rotation);
                    let here = pos + rot * v.spec.bbox_center;
                    let there = opos + orot * o.spec.bbox_center;
                    let (near, (eye, look)) = if sim_res.target_view_swapped {
                        (there, target_view(there, here, o.spec.view_radius))
                    } else {
                        (here, target_view(here, there, v.spec.view_radius))
                    };
                    let eye = clamp_camera_against_world(&sim.world, near, eye);
                    return (eye, eye + look);
                }
                let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
                (pivot - fwd * 6.0 + Vec3::Y * 2.2, pivot + fwd * 8.0)
            }
            CameraMode::Chase | CameraMode::FreeCam | CameraMode::Cinematic => {
                return chase(v, pos, rot);
            }
        };
        if mode == CameraMode::Interior {
            (raw_pos, target)
        } else if mode == CameraMode::Hood {
            let eye = hood_eye(&sim.world, rot, raw_pos);
            (eye, eye + target - raw_pos)
        } else {
            let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
            let eye = clamp_camera_against_world(&sim.world, pivot, raw_pos);
            (eye, target)
        }
    } else {
        let (ppos, pyaw) = sim_res.interpolated_pedestrian_pose();
        let fwd = Vec3::new(pyaw.sin(), 0.0, pyaw.cos());
        if match_end_view_active(sim) && mode != CameraMode::FreeCam {
            return match_end_view(sim, ppos + Vec3::Y * 0.9, 1.0, sim_res.match_end_yaw);
        }
        if sim_res.binoculars || matches!(mode, CameraMode::Interior | CameraMode::Hood) {
            let dead = sim.pedestrian.health <= 0.0;
            // The glasses are held out past the gun.
            let eye = if sim_res.binoculars {
                ppos + Vec3::Y * if dead { 0.35 } else { 1.62 } + fwd
            } else if dead {
                ppos + Vec3::Y * 0.35 + fwd * 0.12
            } else {
                // 0x10097fd0: the eye moves with the head, but the horizon stays level.
                let eye = sim_res.ped_eye.unwrap_or(Vec3::new(0.0, 1.62, 0.12));
                let eye = ppos + Quat::from_rotation_y(pyaw) * eye;
                clamp_camera_against_world(&sim.world, ppos + Vec3::Y * 1.2, eye)
            };
            let turn = match sim_res.binoculars {
                true => sim_res.look_yaw_offset,
                false => sim_res.ped_arm * std::f32::consts::FRAC_PI_2,
            };
            (eye, eye + Quat::from_rotation_y(turn) * fwd * 14.0)
        } else if mode == CameraMode::Cinematic {
            let (eye, target) = cinematic_view_on_foot(ppos, pyaw, sim_res.cinematic_view);
            if sim_res.cinematic_view < 3 {
                let clear = clamp_camera_against_world(&sim.world, ppos + PERSON_MIDDLE, eye);
                (clear, clear + (target - eye))
            } else {
                (above_roofs(&sim.world, eye, target), target)
            }
        } else if mode == CameraMode::Target
            && let Some(other) = (sim.target_lock.targeted_vehicle_id)
                .and_then(|id| sim.target_body(id))
                .filter(|o| !o.destroyed)
        {
            let (at, turn) =
                sim_res.interpolated_vehicle_pose(other.id, other.position, other.rotation);
            let here = ppos + PERSON_MIDDLE;
            let there = at + turn * other.spec.bbox_center;
            let (near, (eye, look)) = if sim_res.target_view_swapped {
                (there, target_view(there, here, other.spec.view_radius))
            } else {
                (here, target_view(here, there, PERSON_RADIUS))
            };
            let eye = clamp_camera_against_world(&sim.world, near, eye);
            (eye, eye + look)
        } else {
            let yaw = (sim_res.ped_look).unwrap_or(pyaw + sim_res.look_yaw_offset);
            let fwd = Quat::from_rotation_y(yaw) * Vec3::Z;
            ped_chase_camera(&sim.world, ppos, fwd)
        }
    }
}

fn hood_mount(spec: &i82_sim::vehicle::VehiclePhysicsSpec) -> Vec3 {
    // The mast of the helicopter stands in the usual place.
    let flies = spec.locomotion == i82_sim::vehicle::ChassisLocomotion::HoverAircraft;
    let ahead = spec.half_length * if flies { 0.65 } else { 0.28 };
    // In a bus the driver sits further ahead than that and there is no hood to look over.
    if !flies && spec.pov_local.z > ahead {
        return Vec3::new(0.0, spec.pov_local.y, spec.bbox_max.z + 0.1);
    }
    Vec3::new(0.0, spec.pov_local.y + 0.28, ahead)
}

pub fn chase_camera_pose(sim: &SimSession, mode: CameraMode) -> (Vec3, Vec3) {
    if let Some(pidx) = sim.player_vehicle_index() {
        let v = &sim.vehicles[pidx];
        let fwd = v.forward();
        let (raw_pos, target) = match mode {
            CameraMode::Hood => (
                v.position + v.rotation * hood_mount(&v.spec),
                v.position + v.rotation * (hood_mount(&v.spec) + Vec3::Z * 30.0),
            ),
            CameraMode::Interior => (
                v.position + v.rotation * v.spec.cockpit_eye,
                v.position + v.rotation * v.spec.cockpit_look,
            ),
            CameraMode::Target => {
                let tgt_pos = sim
                    .target_lock
                    .targeted_vehicle_id
                    .and_then(|tid| sim.target_body(tid))
                    .filter(|o| !o.destroyed)
                    .map(|o| o.position);
                if let Some(tp) = tgt_pos {
                    let to_t = (tp - v.position).normalize_or(fwd);
                    (v.position - to_t * 6.5 + Vec3::Y * 3.1, tp + Vec3::Y * 1.0)
                } else {
                    (
                        v.position - fwd * 6.0 + Vec3::Y * 2.5,
                        v.position + fwd * 8.0,
                    )
                }
            }
            CameraMode::Cinematic => {
                let angle = sim.sim_time * 0.35 + 0.55;
                let offset = Vec3::new(angle.sin() * 11.5, 4.2, angle.cos() * 11.5);
                (v.position + offset, v.position + Vec3::Y * 1.1)
            }
            CameraMode::Chase | CameraMode::FreeCam => {
                let yaw = fwd.x.atan2(fwd.z);
                let (eye, look) =
                    retail_chase_view(&v.spec, v.position, v.rotation, yaw, 0.174_532_92);
                (eye, eye + look)
            }
        };
        if mode == CameraMode::Interior {
            return (raw_pos, target);
        }
        if mode == CameraMode::Hood {
            return (hood_eye(&sim.world, v.rotation, raw_pos), target);
        }
        let pivot = v.position + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
        let eye = clamp_camera_against_world(&sim.world, pivot, raw_pos);
        if matches!(mode, CameraMode::Chase | CameraMode::FreeCam) {
            (eye, eye + (target - raw_pos))
        } else {
            (eye, target)
        }
    } else {
        let p = &sim.pedestrian;
        let fwd = Vec3::new(p.yaw.sin(), 0.0, p.yaw.cos());
        if matches!(mode, CameraMode::Interior | CameraMode::Hood) {
            let eye = p.position + Vec3::Y * 1.62 + fwd * 0.12;
            return (eye, eye + fwd * 14.0);
        }
        ped_chase_camera(&sim.world, p.position, fwd)
    }
}

/// The steady sound of an arena: 80, but rain only 10 (0x100d69af, 0x100c95b3).
fn ambient_volume(session: &SimSession) -> f32 {
    if session.world.weather_loop().is_some() {
        10.0 / 127.0
    } else {
        i82_audio::RETAIL_DEFAULT_VOL
    }
}

pub(crate) fn compute_player_tire_loop_mix(
    session: &SimSession,
    bank: Option<&I82AudioBank>,
) -> TireLoopMix {
    let tire_audio = session.player_tire_audio();
    let in_water = session
        .player_vehicle_index()
        .is_some_and(|i| session.vehicles[i].in_water);
    let muted = bank.is_some_and(|b| b.muted);
    // The page applies the volume slider itself.
    let sfx_volume = bank
        .filter(|_| cfg!(not(target_arch = "wasm32")))
        .map_or(0.65, |b| b.sfx_volume);
    let mut mix = resolve_tire_loop_mix(tire_audio, in_water, muted, sfx_volume, |idx| {
        session.world.surface_def(idx).map(|s| s.name.as_str())
    });
    if let Some(bank) = bank {
        if let Some(wav) = mix.skid_wav {
            mix.skid_vol = (mix.skid_vol * bank.volume_scale(wav)).clamp(0.0, 1.0);
        }
        if let Some(wav) = mix.road_wav {
            mix.road_vol = (mix.road_vol * bank.volume_scale(wav)).clamp(0.0, 1.0);
        }
    }
    mix
}

/// A car equipped during an online match arrives with the next respawn. Swapping it on the spot
/// would be a free repair.
pub fn hand_over_next_build_system(
    active_sim: Option<ResMut<ActiveSim>>,
    #[cfg(not(target_arch = "wasm32"))] vfs: Res<ActiveVfs>,
    mut was_waiting: Local<bool>,
) {
    let Some(mut sim) = active_sim else {
        return;
    };
    let waiting = sim.session.awaiting_respawn();
    let back = std::mem::replace(&mut *was_waiting, waiting) && !waiting;
    if !back {
        return;
    }
    let Some(text) = sim.next_build.take() else {
        return;
    };
    #[cfg(target_arch = "wasm32")]
    wasm_apply_custom_vdf(&text);
    #[cfg(not(target_arch = "wasm32"))]
    if sim
        .session
        .set_player_custom_vdf(&text, vfs.provider.as_ref())
    {
        sim.persisted_custom_vdf = Some(text);
    } else {
        sim.session
            .push_helper("Your new car could not be loaded.".to_string());
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_simulation_system(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    render_cfg: Res<I82RenderConfig>,
    (vfx, mut meshes, camera): (
        Option<Res<VfxAssets>>,
        ResMut<Assets<Mesh>>,
        Query<&GlobalTransform, With<FlyCamera>>,
    ),
    mut audio_bank: Option<ResMut<I82AudioBank>>,
    mut audio_assets: Option<ResMut<Assets<AudioSource>>>,
    (
        mut engine_sinks,
        mut skid_sinks,
        mut road_noise_sinks,
        mut sticky_sinks,
        mut weapon_loop_sinks,
        mut music_sinks,
        mut world_loop_sinks,
    ): (
        Query<
            (Entity, Option<&mut AudioSink>),
            (With<EngineAudioMarker>, Without<NativeWorldLoopMarker>),
        >,
        Query<
            (Entity, Option<&mut AudioSink>),
            (
                With<SkidAudioMarker>,
                Without<EngineAudioMarker>,
                Without<RoadNoiseAudioMarker>,
                Without<StickyAudioMarker>,
                Without<WeaponLoopAudioMarker>,
                Without<MusicAudioMarker>,
                Without<NativeWorldLoopMarker>,
            ),
        >,
        Query<
            (Entity, Option<&mut AudioSink>),
            (
                With<RoadNoiseAudioMarker>,
                Without<EngineAudioMarker>,
                Without<SkidAudioMarker>,
                Without<StickyAudioMarker>,
                Without<WeaponLoopAudioMarker>,
                Without<MusicAudioMarker>,
                Without<NativeWorldLoopMarker>,
            ),
        >,
        Query<
            (Entity, Option<&mut AudioSink>),
            (
                With<StickyAudioMarker>,
                Without<EngineAudioMarker>,
                Without<SkidAudioMarker>,
                Without<RoadNoiseAudioMarker>,
                Without<WeaponLoopAudioMarker>,
                Without<MusicAudioMarker>,
                Without<NativeWorldLoopMarker>,
            ),
        >,
        Query<
            (Entity, Option<&mut AudioSink>),
            (
                With<WeaponLoopAudioMarker>,
                Without<EngineAudioMarker>,
                Without<SkidAudioMarker>,
                Without<RoadNoiseAudioMarker>,
                Without<StickyAudioMarker>,
                Without<MusicAudioMarker>,
                Without<NativeWorldLoopMarker>,
            ),
        >,
        Query<
            (Entity, Option<&mut AudioSink>),
            (
                With<MusicAudioMarker>,
                Without<EngineAudioMarker>,
                Without<SkidAudioMarker>,
                Without<RoadNoiseAudioMarker>,
                Without<StickyAudioMarker>,
                Without<WeaponLoopAudioMarker>,
                Without<NativeWorldLoopMarker>,
            ),
        >,
        Query<
            (Entity, &NativeWorldLoopMarker, Option<&mut AudioSink>),
            (
                Without<EngineAudioMarker>,
                Without<SkidAudioMarker>,
                Without<RoadNoiseAudioMarker>,
                Without<StickyAudioMarker>,
                Without<WeaponLoopAudioMarker>,
                Without<MusicAudioMarker>,
            ),
        >,
    ),
    (hud_state, hud_opts, shell_state, touches, mut touched): (
        Option<ResMut<HudState>>,
        Option<Res<i82_ui::HudDisplayOptions>>,
        Option<Res<crate::shell::state::ShellState>>,
        Res<Touches>,
        // A finger has been on the screen, so the hint names a tap instead of a key.
        Local<bool>,
    ),
) {
    *touched |= touches.any_just_pressed();
    let Some(mut sim_res) = active_sim else {
        #[cfg(target_arch = "wasm32")]
        {
            let bank_music_vol = audio_bank.as_deref().map_or(0.30, |b| b.music_volume);
            let bank_sfx_vol = audio_bank.as_deref().map_or(0.65, |b| b.sfx_volume);
            let speech_vol = audio_bank.as_deref().map_or(0.65, |b| b.speech_volume);
            let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
            let (track, paused) = music_with_menu(shell_state.as_deref(), (None, true));
            let track = track.unwrap_or(0);
            wasm_entry::set_audio_state_json(format!(
                "{{\"engineWav\":\"\",\"enginePitch\":1.0,\"engineVol\":0.0,\"skidWav\":\"\",\"skidVol\":0.0,\"roadWav\":\"\",\"roadVol\":0.0,\"roadPitch\":1.0,\"ambientWav\":\"\",\"ambientVol\":0.0,\"stickyWav\":\"\",\"stickyVol\":0.0,\"sirenWav\":\"siren.wav\",\"sirenVol\":0.0,\"fireLoopWav\":\"vfirblaz.wav\",\"fireLoopVol\":0.0,\"weaponLoopWav\":\"\",\"weaponLoopVol\":0.0,\"musicTrack\":{track},\"musicPaused\":{paused},\"musicVol\":{bank_music_vol:.3},\"sfxVol\":{bank_sfx_vol:.3},\"speechVol\":{speech_vol:.3},\"muted\":{muted},\"voices\":[]}}"
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let (Some(bank), Some(assets)) = (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
        {
            let (track, paused) = music_with_menu(shell_state.as_deref(), (None, true));
            bank.music_paused = paused;
            if track.is_some() {
                ensure_level_music(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    assets,
                    track,
                    &mut music_sinks,
                );
            } else {
                for (_, sink) in music_sinks.iter_mut() {
                    if let Some(sink) = sink {
                        sink.pause();
                    }
                }
            }
        }
        return;
    };
    let menu_open = shell_state.as_deref().is_some_and(|s| s.open);
    let alone = sim_res.session.local_peer_id.is_none();
    if !menu_open && keys.just_pressed(sim_res.keybindings.pause) {
        sim_res.frozen = !sim_res.frozen;
    }
    sim_res.frozen &= alone;
    if alone && (menu_open || sim_res.frozen) {
        // P1-24: Silence active vehicle/world/weapon loops while paused in solo menu, and
        // immediately propagate live Music/SFX volume and Master Mute changes from Options.
        #[cfg(not(target_arch = "wasm32"))]
        {
            for (_, sink_opt) in engine_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            for (_, sink_opt) in skid_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            for (_, sink_opt) in road_noise_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            for (_, sink_opt) in sticky_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            for (_, sink_opt) in weapon_loop_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            for (_, _, sink_opt) in world_loop_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(0.0));
                }
            }
            if let (Some(bank), Some(assets)) =
                (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
            {
                bank.loops_silenced();
                let (effective_music_track, mission_music_paused) = music_with_menu(
                    shell_state.as_deref(),
                    resolve_mission_music_state(
                        sim_res.session.world.music_track,
                        sim_res
                            .session
                            .mission_runtime
                            .as_ref()
                            .map(|rt| &rt.presentation),
                    ),
                );
                bank.music_paused = mission_music_paused;
                ensure_level_music(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    assets,
                    effective_music_track,
                    &mut music_sinks,
                );
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let (music_track_opt, mission_music_paused) = music_with_menu(
                shell_state.as_deref(),
                resolve_mission_music_state(
                    sim_res.session.world.music_track,
                    sim_res
                        .session
                        .mission_runtime
                        .as_ref()
                        .map(|rt| &rt.presentation),
                ),
            );
            let music_track_val = music_track_opt.unwrap_or(0);
            let bank_music_vol = audio_bank.as_deref().map_or(0.30, |b| b.music_volume);
            let bank_sfx_vol = audio_bank.as_deref().map_or(0.65, |b| b.sfx_volume);
            let speech_vol = audio_bank.as_deref().map_or(0.65, |b| b.speech_volume);
            let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
            wasm_entry::set_audio_state_json(format!(
                "{{\"engineWav\":\"\",\"enginePitch\":1.0,\"engineVol\":0.0,\"skidWav\":\"\",\"skidVol\":0.0,\"roadWav\":\"\",\"roadVol\":0.0,\"roadPitch\":1.0,\"ambientWav\":\"\",\"ambientVol\":0.0,\"stickyWav\":\"\",\"stickyVol\":0.0,\"sirenWav\":\"siren.wav\",\"sirenVol\":0.0,\"fireLoopWav\":\"vfirblaz.wav\",\"fireLoopVol\":0.0,\"weaponLoopWav\":\"\",\"weaponLoopVol\":0.0,\"musicTrack\":{music_track_val},\"musicPaused\":{mission_music_paused},\"musicVol\":{bank_music_vol:.3},\"sfxVol\":{bank_sfx_vol:.3},\"speechVol\":{speech_vol:.3},\"muted\":{muted},\"voices\":[]}}"
            ));
        }
        return;
    }
    let typing_chat = menu_open || shell_state.as_deref().is_some_and(|s| s.ingame_chat_open);
    let empty_keys = ButtonInput::<KeyCode>::default();
    let keys: &ButtonInput<KeyCode> = if typing_chat { &empty_keys } else { &keys };

    let queued_actions = std::mem::take(&mut sim_res.pending_actions);
    let act = |name: &str| queued_actions.iter().any(|a| a == name);

    let kb = sim_res.keybindings.clone();
    let fly_key = keys.just_pressed(KeyCode::KeyC) && keys.any_pressed([KeyCode::AltLeft]);
    if fly_key {
        sim_res.cam_mode = if sim_res.cam_mode == CameraMode::FreeCam {
            CameraMode::Chase
        } else {
            CameraMode::FreeCam
        };
    } else if keys.just_pressed(KeyCode::KeyC) || act("cycle_camera") {
        sim_res.cam_mode = match (sim_res.session.player_control, sim_res.cam_mode) {
            // On foot only these two views differ.
            (ControlMode::OnFoot, CameraMode::Interior | CameraMode::Hood) => CameraMode::Chase,
            (ControlMode::OnFoot, _) => CameraMode::Interior,
            (_, mode) => mode.next(),
        };
    }
    // Exact retail bindings.def (0x100c6750): rebindable Interior/Chase/Target/Cinematic views + F7 Hood
    if keys.just_pressed(kb.view_interior) {
        sim_res.cam_mode = CameraMode::Interior;
    } else if keys.just_pressed(kb.view_chase) {
        sim_res.cam_mode = CameraMode::Chase;
    } else if keys.just_pressed(kb.view_target) {
        if sim_res.session.find_target_for_view() {
            sim_res.target_view_swapped =
                sim_res.cam_mode == CameraMode::Target && !sim_res.target_view_swapped;
            sim_res.cam_mode = CameraMode::Target;
        }
    } else if keys.just_pressed(kb.view_cinematic) {
        // 0x100c3990: pressing it again steps to the next view.
        if sim_res.cam_mode == CameraMode::Cinematic {
            sim_res.cinematic_view = (sim_res.cinematic_view + 1) % 4;
        }
        sim_res.cam_mode = CameraMode::Cinematic;
    } else if keys.just_pressed(KeyCode::F7) {
        sim_res.cam_mode = CameraMode::Hood;
    }
    sim_res.target_view_swapped &= swapped_view_in_reach(&sim_res.session);
    let lost = audio_bank.as_deref().is_some_and(|b| b.lost_features_audio);
    if keys.just_pressed(kb.binoculars) && lost {
        sim_res.binoculars = !sim_res.binoculars;
    }
    sim_res.binoculars &= lost && !sim_res.session.awaiting_respawn();
    // The original, too, only lets a single player look at others (0x100c4186).
    let may_watch = lost
        && sim_res.session.local_peer_id.is_none()
        && !sim_res.session.awaiting_respawn()
        && !sim_res.scene.playing();
    let step =
        isize::from(keys.just_pressed(kb.view_next)) - isize::from(keys.just_pressed(kb.view_last));
    if may_watch && step != 0 {
        sim_res.watch_next(step);
    }
    if !may_watch
        || sim_res.binoculars
        || sim_res.cam_mode != CameraMode::Chase
        || sim_res
            .followed_vehicle()
            .is_none_or(|v| v.destroyed || v.mission_hidden)
    {
        sim_res.watching = None;
    }
    let zoom = f32::from(keys.pressed(kb.view_farther)) - f32::from(keys.pressed(kb.view_nearer));
    if keys.just_pressed(KeyCode::F10) && !kb.uses(KeyCode::F10) && may_watch {
        sim_res.cam_mode = CameraMode::Chase;
        sim_res.binoculars = false;
        let hint = match &mut sim_res.free_eye {
            Some(eye) => {
                eye.other_mode();
                if eye.orbits() {
                    "Free Eye: circling. Arrows, + and -. F2 ends it."
                } else {
                    "Free Eye: flying. Arrows, + and -, Page Up, Home. F2 ends it."
                }
            }
            None => {
                sim_res.free_eye = Some(default());
                "Free Eye: flying. Arrows, + and -, Page Up, Home. F10 circles, F2 ends it."
            }
        };
        sim_res.session.push_feed(hint.to_string());
    }
    if !may_watch || sim_res.cam_mode != CameraMode::Chase || keys.just_pressed(kb.view_chase) {
        sim_res.free_eye = None;
    }
    // These keys steer the view, not the car.
    let without_arrows;
    let keys = if sim_res.free_eye.is_some() {
        let held = |plus, minus| f32::from(keys.pressed(plus)) - f32::from(keys.pressed(minus));
        sim_res.eye_keys = free_eye::EyeKeys {
            left: held(KeyCode::ArrowLeft, KeyCode::ArrowRight),
            ahead: held(KeyCode::ArrowUp, KeyCode::ArrowDown),
            up: held(KeyCode::PageUp, KeyCode::Home),
            farther: zoom,
        };
        let mut rest = keys.clone();
        for key in [
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::PageUp,
            KeyCode::Home,
            kb.view_farther,
            kb.view_nearer,
        ] {
            rest.reset(key);
        }
        without_arrows = rest;
        &without_arrows
    } else {
        keys
    };
    let zoom = f32::from(keys.pressed(kb.view_farther)) - f32::from(keys.pressed(kb.view_nearer));
    sim_res.chase_distance = if lost {
        (sim_res.chase_distance * (zoom * time.delta_secs().min(0.1)).exp()).clamp(0.6, 4.0)
    } else {
        1.0
    };
    sim_res.chase_distance_chosen |=
        lost && (keys.just_released(kb.view_farther) || keys.just_released(kb.view_nearer));
    // Retail U3 (`bindings.def`): when retail Numpad driving is active, free Arrow keys for
    // Look Left / Look Right / Look Back instead of hard-wiring them to steer/brake.
    let retail_numpad_driving = kb.accelerate == KeyCode::Numpad8
        || kb.steer_left == KeyCode::Numpad4
        || kb.steer_right == KeyCode::Numpad6;
    // Retail 0x100c2d40..0x100c2dbf: snapped side look (+90° left / -90° right) wins over simultaneous Look Back (180°).
    let (look_x, look_y) = sim_res.gamepad_look;
    sim_res.look_yaw_offset = resolve_snapped_look_yaw(
        look_x < -0.5
            || keys.pressed(kb.look_left)
            || (retail_numpad_driving && keys.pressed(KeyCode::ArrowLeft)),
        look_x > 0.5
            || keys.pressed(kb.look_right)
            || (retail_numpad_driving && keys.pressed(KeyCode::ArrowRight)),
        look_y < -0.5
            || keys.pressed(kb.look_back)
            || (retail_numpad_driving && keys.pressed(KeyCode::ArrowDown)),
    );
    // 0x10103910: every step takes its share of what is left, over 0.2 seconds.
    let left = sim_res.look_yaw_offset - sim_res.cockpit_look;
    sim_res.cockpit_look += left * (time.delta_secs() / 0.2).min(1.0);
    let dt = time.delta_secs().min(0.1);
    // 0x1009792d: the arm takes half a second to the side, but a shot has it there at once.
    let side = side_look(sim_res.look_yaw_offset);
    let shooting = sim_res.session.pedestrian.handgun_cooldown > 0.0;
    sim_res.ped_arm = if shooting && side != 0.0 {
        side
    } else {
        sim_res.ped_arm + (side - sim_res.ped_arm).clamp(-2.0 * dt, 2.0 * dt)
    };
    // A trip mission has no scores to show.
    if sim_res.session.mission_runtime.is_none()
        && (keys.just_pressed(KeyCode::F5)
            || keys.just_pressed(KeyCode::KeyB)
            || keys.just_pressed(kb.show_scores)
            || act("scoreboard"))
    {
        sim_res.show_scoreboard = !sim_res.show_scoreboard;
        // Map and scores are one setting in the original (0x1005f767), so one replaces the other.
        sim_res.show_wireframe_map = false;
    }
    if keys.just_pressed(kb.respawn) || act("respawn") {
        let carrying_obj = sim_res.session.player_vehicle_index().is_some_and(|pidx| {
            let pv = &sim_res.session.vehicles[pidx];
            !pv.destroyed
                && (sim_res
                    .session
                    .mode_runtime
                    .trouts
                    .iter()
                    .any(|t| t.carrier_vehicle_id == Some(pv.id))
                    || sim_res
                        .session
                        .mode_runtime
                        .potato
                        .as_ref()
                        .is_some_and(|p| p.carrier_vehicle_id == Some(pv.id)))
        });
        if sim_res.session.mission_runtime.is_some() {
            sim_res
                .session
                .push_feed("Arena respawn is Melee-only (use ESC -> Restart Mission).".to_string());
        } else if sim_res.session.local_peer_id.is_some() {
            // Online a plain respawn would be a free repair, so this is the original's
            // NUKEME code, which costs a kill. Ask twice: the phone button is easy to brush.
            let now = sim_res.session.sim_time;
            if sim_res.session.awaiting_respawn() {
                sim_res.session.request_respawn();
            } else if now < sim_res.respawn_armed_until {
                sim_res.respawn_armed_until = 0.0;
                sim_res.session.apply_cheat_code("NUKEME");
                sim_res.session.request_respawn();
            } else {
                sim_res.respawn_armed_until = now + 3.0;
                sim_res.session.push_feed(
                    "Stuck? Press RESPAWN again to start over. It costs you a kill.".to_string(),
                );
            }
        } else if carrying_obj {
            sim_res
                .session
                .push_feed("Cannot manual respawn while carrying Trout/Hot Potato!".to_string());
        } else {
            sim_res.session.respawn_player_vehicle();
            sim_res.prev_internal_damage = [0.0; 4];
        }
    }
    if keys.just_pressed(kb.headlights) || act("headlights") {
        sim_res.session.toggle_player_headlights();
        // 0x1006a45a: with the engine off only the switch is heard, and only from inside.
        if sim_res.from_inside() {
            sim_res.session.click_dead_light_switch();
        }
    }
    if keys.just_pressed(kb.poetry) || act("poetry") {
        sim_res.session.recite();
    }
    if keys.just_pressed(kb.map) || act("map") {
        sim_res.show_wireframe_map = !sim_res.show_wireframe_map;
        sim_res.show_scoreboard = false;
    }
    if keys.just_pressed(kb.mute_audio)
        && let Some(bank) = audio_bank.as_deref_mut()
    {
        bank.muted = !bank.muted;
    }

    let in_freecam = sim_res.cam_mode == CameraMode::FreeCam;
    let mut cmd = PlayerCommand::default();
    let player_inactive_or_pending = match sim_res.session.player_control {
        ControlMode::OnFoot => sim_res.session.pedestrian.health <= 0.0,
        ControlMode::InVehicle(_) => sim_res
            .session
            .player_vehicle_index()
            .is_some_and(|pi| !sim_res.session.vehicles[pi].is_active()),
    };

    // A thumb resting on the button must not spend a charge every few seconds.
    let pad_special = sim_res.gamepad_input.is_some_and(|g| g.5);
    let pad_special_pressed = pad_special && !sim_res.pad_special_held;
    sim_res.pad_special_held = pad_special;
    if sim_res.session.mission_runtime.is_none()
        && !sim_res.session.mp_auto_respawn
        && !sim_res.session.mode_runtime.match_over
        && sim_res.session.awaiting_respawn()
    {
        let before = sim_res.dead_for;
        sim_res.dead_for += time.delta_secs();
        if before < 2.0 && sim_res.dead_for >= 2.0 {
            sim_res.session.push_feed(RESPAWN_HINT.to_string());
        }
        sim_res.session.hold_feed(RESPAWN_HINT);
        // 0x10141c9c: the scores open by themselves, and close with the new car.
        let online = sim_res.session.local_peer_id.is_some();
        if online && before < 3.0 && sim_res.dead_for >= 3.0 {
            sim_res.show_scoreboard = true;
            sim_res.show_wireframe_map = false;
        }
    } else {
        if sim_res.dead_for >= 3.0 && sim_res.session.local_peer_id.is_some() {
            sim_res.show_scoreboard = false;
        }
        if sim_res.dead_for >= 2.0 {
            sim_res.session.retract_feed(RESPAWN_HINT);
        }
        sim_res.dead_for = 0.0;
    }
    let on_roof = sim_res.session.player_vehicle_index().is_some_and(|i| {
        let v = &sim_res.session.vehicles[i];
        v.is_active() && v.up().y < 0.0 && v.velocity.length() < 1.0
    });
    let before = sim_res.on_roof_for;
    sim_res.on_roof_for = if on_roof {
        before + time.delta_secs()
    } else {
        0.0
    };
    if before < 4.0 && sim_res.on_roof_for >= 4.0 {
        sim_res.session.push_feed(ROOF_HINT.to_string());
    }
    // 0x100d86d0: online the scores come up when the match is over.
    let over = sim_res.session.mode_runtime.match_over;
    if over != sim_res.scores_at_end && sim_res.session.local_peer_id.is_some() {
        sim_res.scores_at_end = over;
        sim_res.show_scoreboard = over;
        sim_res.show_wireframe_map = false;
    }
    if player_inactive_or_pending || sim_res.session.player_control == ControlMode::OnFoot {
        sim_res.key_pedals = [0.0; 2];
    }
    if !in_freecam {
        if sim_res.session.player_control != ControlMode::OnFoot {
            let fire_held = keys.pressed(kb.fire)
                || mouse_buttons.pressed(MouseButton::Left)
                || sim_res.gamepad_input.is_some_and(|g| g.4);
            if player_inactive_or_pending {
                // Wave 136B: suppress driving controls while wrecked/pending, forwarding only Weapon Fire
                // so manual Melee respawn requests trigger via DLL 0x100d808b..0x100d813e.
                cmd.vehicle.fire = fire_held;
            } else {
                let gas_held = keys.pressed(kb.accelerate)
                    || (!retail_numpad_driving && keys.pressed(KeyCode::ArrowUp))
                    || keys.pressed(KeyCode::Numpad8);
                let brake_held = keys.pressed(kb.brake)
                    || (!retail_numpad_driving && keys.pressed(KeyCode::ArrowDown))
                    || keys.pressed(KeyCode::Numpad2);
                for (pedal, held) in sim_res.key_pedals.iter_mut().zip([gas_held, brake_held]) {
                    *pedal = ease_key_pedal(*pedal, held, time.delta_secs());
                }
                [cmd.vehicle.throttle, cmd.vehicle.brake] = sim_res.key_pedals;
                let mut steer = 0.0_f32;
                if keys.pressed(kb.steer_left)
                    || (!retail_numpad_driving && keys.pressed(KeyCode::ArrowLeft))
                    || keys.pressed(KeyCode::Numpad4)
                {
                    steer -= 1.0;
                }
                if keys.pressed(kb.steer_right)
                    || (!retail_numpad_driving && keys.pressed(KeyCode::ArrowRight))
                    || keys.pressed(KeyCode::Numpad6)
                {
                    steer += 1.0;
                }
                let (resolved_steer, steer_is_analog) =
                    match resolve_vehicle_steer_input(steer, sim_res.gamepad_input) {
                        (0.0, false) if sim_res.mouse_steer.is_some() => {
                            (sim_res.mouse_steer.unwrap_or_default(), true)
                        }
                        other => other,
                    };
                cmd.vehicle.steer = resolved_steer;
                cmd.vehicle.steer_is_analog = steer_is_analog;
                cmd.vehicle.handbrake = keys.pressed(kb.handbrake)
                    || (!retail_numpad_driving && keys.pressed(KeyCode::ShiftRight))
                    || keys.pressed(KeyCode::KeyZ);
                cmd.vehicle.fire = fire_held;
                cmd.vehicle.use_special =
                    keys.just_pressed(kb.use_special) || keys.just_pressed(KeyCode::AltRight);
                if let Some((gt, gb, _gs, ghb, _gfire, _gspec, _analog)) = sim_res.gamepad_input {
                    if gt > 0.05 {
                        cmd.vehicle.throttle = cmd.vehicle.throttle.max(gt.clamp(0.0, 1.0));
                    }
                    if gb > 0.05 {
                        cmd.vehicle.brake = cmd.vehicle.brake.max(gb.clamp(0.0, 1.0));
                    }
                    cmd.vehicle.handbrake |= ghb;
                    cmd.vehicle.use_special |= pad_special_pressed;
                }
                // Touch and pad have no starter key, so their gas also cranks a stalled engine.
                let pad_gas = sim_res.gamepad_input.is_some_and(|g| g.0 > 0.05);
                let stalled = sim_res.session.player_vehicle_index().is_some_and(|i| {
                    let v = &sim_res.session.vehicles[i];
                    !v.engine_running && v.ignition_delay() <= 0.0
                });
                cmd.vehicle.toggle_engine = keys.just_pressed(kb.start_engine)
                    || act("start_engine")
                    || (pad_gas && stalled);
                cmd.cycle_weapon = keys.just_pressed(kb.cycle_weapon) || act("cycle_weapon");
                cmd.cycle_special = keys.just_pressed(kb.cycle_special) || act("cycle_special");
                cmd.toggle_group_weapons =
                    keys.just_pressed(kb.group_weapons) || act("group_weapons");
                cmd.cycle_target_enemy = keys.just_pressed(kb.target_enemy) || act("target_enemy");
                cmd.cycle_target_friendly =
                    keys.just_pressed(kb.target_friendly) || act("target_friendly");
                // On a pad, A while looking out of the side window is the pistol.
                let pad_handgun = look_x.abs() > 0.5 && sim_res.gamepad_input.is_some_and(|g| g.4);
                // 0x1007bd00: the pistol only comes out of a side window.
                let aside = (sim_res.look_yaw_offset.abs() - std::f32::consts::FRAC_PI_2).abs();
                cmd.fire_in_car_handgun = (keys.pressed(kb.handgun) || pad_handgun) && aside < 1e-5;
                cmd.vehicle.fire &= !pad_handgun;
                cmd.in_car_handgun_yaw = sim_res.look_yaw_offset;
                cmd.target_view = sim_res.cam_mode == CameraMode::Target;
                for (slot_i, kc) in kb.hardpoints.into_iter().enumerate() {
                    if keys.pressed(kc) {
                        cmd.fire_hardpoints |= 1u8 << slot_i;
                    }
                }
                for (spec_i, kc) in kb.specials.into_iter().enumerate() {
                    if keys.just_pressed(kc) {
                        cmd.use_special_slot = Some(spec_i);
                    }
                }
                let horn_action = act("horn");
                cmd.vehicle.horn = keys.pressed(kb.horn) || horn_action;
            }
        } else {
            // 0x10094f4e: the key of the first hardpoint fires the pistol too.
            let ped_fire_held = keys.pressed(kb.fire)
                || keys.pressed(kb.hardpoints[0])
                || mouse_buttons.pressed(MouseButton::Left)
                || keys.pressed(KeyCode::Enter)
                || sim_res.gamepad_input.is_some_and(|g| g.4);
            if player_inactive_or_pending {
                // Wave 136B: dead on-foot player forwards Weapon Fire for Melee respawn request.
                cmd.pedestrian.fire_handgun = ped_fire_held;
            } else {
                cmd.in_car_handgun_yaw = sim_res.look_yaw_offset;
                // With the original's keys the arrows look about.
                let arrow = |key| !retail_numpad_driving && keys.pressed(key);
                if keys.pressed(kb.accelerate)
                    || arrow(KeyCode::ArrowUp)
                    || keys.pressed(KeyCode::Numpad8)
                {
                    cmd.pedestrian.move_forward += 1.0;
                }
                if keys.pressed(kb.brake)
                    || arrow(KeyCode::ArrowDown)
                    || keys.pressed(KeyCode::Numpad2)
                {
                    cmd.pedestrian.move_forward -= 1.0;
                }
                // 0x100986e2, 0x1009882c
                const TURN: f32 = 4.0;
                // Unless the key page gave the right button something else to do.
                let mouse_look =
                    mouse_buttons.pressed(MouseButton::Right) && !kb.uses(KeyCode::F21);
                let left = keys.pressed(kb.steer_left);
                let right = keys.pressed(kb.steer_right);
                if arrow(KeyCode::ArrowLeft)
                    || keys.pressed(KeyCode::Numpad4)
                    || (left && !mouse_look)
                {
                    cmd.pedestrian.turn_yaw += TURN;
                }
                if arrow(KeyCode::ArrowRight)
                    || keys.pressed(KeyCode::Numpad6)
                    || (right && !mouse_look)
                {
                    cmd.pedestrian.turn_yaw -= TURN;
                }
                if mouse_look {
                    cmd.pedestrian.strafe = (right as i8 - left as i8) as f32;
                    // Mouse deltas are already integrated over a render frame.
                    sim_res.pending_ped_input.turn_yaw -= mouse_motion.delta.x * 0.0035 / FIXED_DT;
                }
                cmd.pedestrian.walk =
                    keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
                cmd.pedestrian.sprint =
                    keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
                // Space fires, so our own extra jump only uses it when fire sits on another key.
                cmd.pedestrian.jump = keys.just_pressed(KeyCode::KeyJ)
                    || (kb.fire != KeyCode::Space && keys.just_pressed(KeyCode::Space));
                cmd.pedestrian.roll_left = keys.just_pressed(KeyCode::KeyQ)
                    || keys.just_pressed(kb.ped_roll_left)
                    || act("roll_left")
                    || act("cycle_special");
                cmd.pedestrian.roll_right = keys.just_pressed(KeyCode::KeyE)
                    || keys.just_pressed(kb.ped_roll_right)
                    || act("roll_right")
                    || act("cycle_weapon");
                cmd.pedestrian.fire_handgun = ped_fire_held;
                // Lost Feature: the horn has nothing else to do on foot.
                cmd.pedestrian.punch = lost && (keys.just_pressed(kb.horn) || act("horn"));
                // Wave 44B: mirror analog gamepad / mobile touch controls cleanly when on foot
                if let Some((gt, gb, gs, ghb, _gfire, _gspec, _analog)) = sim_res.gamepad_input {
                    if gt > 0.05 {
                        cmd.pedestrian.move_forward =
                            (cmd.pedestrian.move_forward + gt).clamp(-1.0, 1.0);
                    }
                    if gb > 0.05 {
                        cmd.pedestrian.move_forward =
                            (cmd.pedestrian.move_forward - gb).clamp(-1.0, 1.0);
                    }
                    if gs.abs() > 0.05 {
                        cmd.pedestrian.turn_yaw -= gs.clamp(-1.0, 1.0) * TURN;
                    }
                    cmd.pedestrian.sprint |= ghb;
                    cmd.pedestrian.jump |= pad_special_pressed;
                }
                let speed = sim_res.session.pedestrian.velocity.with_y(0.0).length();
                cmd.pedestrian.move_forward = whole_steps(cmd.pedestrian.move_forward, speed > 1.0);
            }
        }
        if !player_inactive_or_pending {
            cmd.toggle_exit_enter = keys.just_pressed(kb.exit_enter) || act("exit_enter");
        }
    }

    // A render frame can be shorter than one 80 Hz tick. Latch edge
    // events until a tick consumes them and never repeat a mouse delta.
    let pending = &mut sim_res.pending_ped_input;
    pending.jump |= cmd.pedestrian.jump;
    pending.roll_left |= cmd.pedestrian.roll_left;
    pending.roll_right |= cmd.pedestrian.roll_right;
    pending.fire_handgun |= cmd.pedestrian.fire_handgun;
    pending.interact_vehicle |= cmd.toggle_exit_enter;
    pending.punch |= cmd.pedestrian.punch;

    let over = sim_res.session.mode_runtime.match_over;
    sim_res.results_now = over
        && (sim_res.results_now
            || touches.any_just_pressed()
            || (!typing_chat && keys.just_pressed(KeyCode::Enter)));
    let fire_button = sim_res.gamepad_input.is_some_and(|g| g.4);
    sim_res.scene.other_keys(
        keys.just_pressed(KeyCode::Space) || keys.just_pressed(KeyCode::Enter),
        fire_button,
    );
    let prev_mode = sim_res.session.player_control;
    // Coming back to life opens no door.
    let was_dead = sim_res.session.awaiting_respawn();
    // Cap WebAssembly fixed-step accumulator to 6 ticks (0.075s = 13.3 FPS floor) so normal
    // 15–60 FPS WebGL2 frames never truncate real elapsed time or stall sub-tick interpolation,
    // while still preventing runaway catch-up spirals after tab switches or GC pauses.
    let max_accum = if cfg!(target_arch = "wasm32") {
        FIXED_DT * 6.0
    } else {
        0.1
    };
    sim_res.accumulator = (sim_res.accumulator + time.delta_secs()).min(max_accum);
    let mut step_events: Vec<SimEvent> = Vec::new();
    let mut first_substep = true;
    while sim_res.accumulator >= FIXED_DT {
        sim_res.snapshot_previous_poses();
        let mut sub_cmd = cmd.clone();
        if first_substep {
            let pending = std::mem::take(&mut sim_res.pending_ped_input);
            sub_cmd.toggle_exit_enter = pending.interact_vehicle;
            sub_cmd.pedestrian.jump = pending.jump;
            sub_cmd.pedestrian.roll_left = pending.roll_left;
            sub_cmd.pedestrian.roll_right = pending.roll_right;
            sub_cmd.pedestrian.fire_handgun = pending.fire_handgun;
            sub_cmd.pedestrian.punch = pending.punch;
            sub_cmd.pedestrian.turn_yaw += pending.turn_yaw;
        } else {
            sub_cmd.toggle_exit_enter = false;
            sub_cmd.cycle_weapon = false;
            sub_cmd.cycle_special = false;
            sub_cmd.toggle_group_weapons = false;
            sub_cmd.cycle_target_enemy = false;
            sub_cmd.cycle_target_friendly = false;
            sub_cmd.vehicle.use_special = false;
            sub_cmd.use_special_slot = None;
            sub_cmd.vehicle.toggle_engine = false;
            sub_cmd.pedestrian.jump = false;
            sub_cmd.pedestrian.roll_left = false;
            sub_cmd.pedestrian.roll_right = false;
        }
        sub_cmd.skip_scene = sim_res.scene.skipping();
        let was_driving = sim_res.session.player_control != ControlMode::OnFoot;
        let evs = sim_res.session.step(FIXED_DT, &sub_cmd);
        // Wave 142A/B host hooks: capture single-step score ticker & paint dents after EVERY step.
        if let Some(ticker) = sim_res.session.score_ticker.as_deref() {
            sim_res.pending_score_ticker = Some(ticker.to_string());
        }
        {
            let sim_mut = &mut *sim_res;
            for v in &sim_mut.session.vehicles {
                for &hit in &v.paint_dents {
                    let (paint, hits) = sim_mut.paint_hits.entry(v.body_id()).or_default();
                    if *paint != v.paint_generation {
                        *paint = v.paint_generation;
                        hits.clear();
                    }
                    if hits.len() < if hit.bend > 0. { 600 } else { 400 } {
                        hits.push(hit);
                    }
                    if sim_mut.pending_paint_dents.len() < 64 {
                        sim_mut.pending_paint_dents.push((v.id, hit));
                    }
                }
            }
        }
        if sim_res.session.target_view_expired {
            sim_res.session.target_view_expired = false;
            if sim_res.cam_mode == CameraMode::Target {
                sim_res.cam_mode = CameraMode::Chase;
            }
        }
        sim_res.follow_scene(&evs);
        // Observe even short airborne or slip breaks between rendered frames.
        if let Some(assets) = vfx.as_deref() {
            sim_res.step_skids(
                &mut commands,
                &mut meshes,
                &assets.skid_mat,
                time.elapsed_secs(),
            );
        }
        {
            let sim_mut = &mut *sim_res;
            for v in &sim_mut.session.vehicles {
                if !v.mission_hidden {
                    for wake in v.wheel_wakes.into_iter().flatten() {
                        if sim_mut.pending_water_wakes.len() < 32 {
                            sim_mut.pending_water_wakes.push((wake, v.velocity));
                        }
                    }
                }
            }
        }
        if was_driving && sim_res.session.player_control == ControlMode::OnFoot {
            sim_res.prev_ped_pose = (
                sim_res.session.pedestrian.position,
                sim_res.session.pedestrian.yaw,
            );
        }
        {
            let p_vid = match sim_res.session.player_control {
                ControlMode::InVehicle(id) => Some(id),
                ControlMode::OnFoot => None,
            };
            // On foot the player still shoots and scores under the parked car's id.
            let own_vid = p_vid.or_else(|| sim_res.session.vehicles.first().map(|v| v.id));
            let sim_now = sim_res.session.sim_time;
            {
                let mut rumble_strong: f32 = 0.0;
                let mut rumble_weak: f32 = 0.0;
                let mut rumble_ms: u32 = 0;
                let player_pos = sim_res
                    .session
                    .player_vehicle_index()
                    .map(|i| sim_res.session.vehicles[i].position)
                    .unwrap_or(sim_res.session.pedestrian.position);
                for ev in &evs {
                    match ev {
                        SimEvent::WeaponFired {
                            vehicle_id, class, ..
                        } if Some(*vehicle_id) == own_vid => {
                            let (s, w, ms) = match class {
                                WeaponClass::Cannon | WeaponClass::Mortar => (0.55, 0.35, 110),
                                WeaponClass::Rocket
                                | WeaponClass::BouncingMissile
                                | WeaponClass::IrMissile
                                | WeaponClass::RadarMissile => (0.38, 0.45, 95),
                                WeaponClass::Laser | WeaponClass::Flame => (0.12, 0.25, 55),
                                _ => (0.15, 0.30, 50),
                            };
                            rumble_strong = rumble_strong.max(s);
                            rumble_weak = rumble_weak.max(w);
                            rumble_ms = rumble_ms.max(ms);
                        }
                        SimEvent::VehicleCollision {
                            a_id,
                            b_id,
                            impact_speed,
                            ..
                        } if Some(*a_id) == p_vid || Some(*b_id) == p_vid => {
                            let mag = ((*impact_speed - 3.0) / 28.0).clamp(0.15, 1.0);
                            rumble_strong = rumble_strong.max(mag);
                            rumble_weak = rumble_weak.max(mag * 0.65);
                            rumble_ms = rumble_ms.max(180);
                        }
                        SimEvent::VehicleHit {
                            target_id, damage, ..
                        } if Some(*target_id) == p_vid => {
                            let mag = (*damage / 600.0).clamp(0.22, 0.95);
                            rumble_strong = rumble_strong.max(mag);
                            rumble_weak = rumble_weak.max(mag * 0.8);
                            rumble_ms = rumble_ms.max(140);
                        }
                        // A wall, or a hard landing.
                        SimEvent::Impact {
                            position, damage, ..
                        } if p_vid.is_some()
                            && *damage > 20.0
                            && position.distance(player_pos) < 5.0 =>
                        {
                            let mag = (*damage / 600.0).clamp(0.2, 1.0);
                            rumble_strong = rumble_strong.max(mag);
                            rumble_weak = rumble_weak.max(mag * 0.65);
                            rumble_ms = rumble_ms.max(160);
                        }
                        SimEvent::PedestrianShot { damage, .. } => {
                            let mag = (*damage / 600.0).clamp(0.35, 0.95);
                            rumble_strong = rumble_strong.max(mag);
                            rumble_weak = rumble_weak.max(mag * 0.8);
                            rumble_ms = rumble_ms.max(140);
                        }
                        SimEvent::PedestrianRammed { position, .. }
                            if p_vid.is_none() && position.distance(player_pos) < 4.0 =>
                        {
                            rumble_strong = 1.0;
                            rumble_weak = 0.85;
                            rumble_ms = rumble_ms.max(300);
                        }
                        SimEvent::Explosion {
                            position, radius, ..
                        } => {
                            let dist = position.distance(player_pos);
                            let reach = radius.max(18.0) * 1.4;
                            if dist < reach {
                                let mag = (1.0 - dist / reach).clamp(0.18, 1.0);
                                rumble_strong = rumble_strong.max(mag);
                                rumble_weak = rumble_weak.max(mag * 0.7);
                                rumble_ms = rumble_ms.max(220);
                            }
                        }
                        SimEvent::VehicleDestroyed { target_id, .. }
                            if Some(*target_id) == p_vid =>
                        {
                            rumble_strong = 1.0;
                            rumble_weak = 0.85;
                            rumble_ms = rumble_ms.max(360);
                        }
                        _ => {}
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                if rumble_ms > 0 {
                    sim_res.rumble = Some((rumble_strong, rumble_weak, rumble_ms));
                }
                #[cfg(target_arch = "wasm32")]
                if rumble_ms > 0 {
                    wasm_entry::request_host_action(&format!(
                        "{{\"action\":\"gamepad_rumble\",\"strong\":{:.2},\"weak\":{:.2},\"ms\":{}}}",
                        rumble_strong, rumble_weak, rumble_ms
                    ));
                }
            }
            for ev in &evs {
                match ev {
                    SimEvent::WeaponFired {
                        vehicle_id,
                        class,
                        sound,
                        position,
                        projectile_id,
                        ..
                    } if Some(*vehicle_id) == own_vid
                        || sim_res.session.is_host_bot(*vehicle_id) =>
                    {
                        if StreamMpCoalescer::is_stream(*class)
                            && !sim_res.stream_mp.allow_fire(*vehicle_id, *class, sim_now)
                        {
                            continue;
                        }
                        if let Some(pid) = projectile_id
                            && let Some(p) =
                                sim_res.session.launched.iter().find(|p| p.id == *pid)
                        {
                            let tgt_json = match p.target_vehicle_id {
                                Some(tid) => {
                                    format!(
                                        ",\"target_peer_id\":{}",
                                        sim_res.session.to_wire_vid(tid)
                                    )
                                }
                                None => String::new(),
                            };
                            let bot_json = if sim_res.session.is_host_bot(*vehicle_id) {
                                format!(",\"bot_id\":{vehicle_id}")
                            } else {
                                ",\"bot_id\":null".to_string()
                            };
                            queue_outbound_mp_json(format!(
                                "{{\"type\":\"fire\",\"origin\":[{:.2},{:.2},{:.2}],\"velocity\":[{:.2},{:.2},{:.2}],\"damage\":{:.1},\"splash\":{:.1},\"sound\":\"{}\",\"weapon_class\":\"{}\"{}{}}}",
                                position.x,
                                position.y,
                                position.z,
                                p.velocity.x,
                                p.velocity.y,
                                p.velocity.z,
                                p.damage,
                                p.splash_radius,
                                sound,
                                p.class.slug(),
                                tgt_json,
                                bot_json
                            ));
                        }
                    }
                    SimEvent::CountermeasureDeployed {
                        vehicle_id,
                        is_flare,
                        position,
                        velocity,
                    } if Some(*vehicle_id) == own_vid
                        || sim_res.session.is_host_bot(*vehicle_id) =>
                    {
                        let bot_json = if sim_res.session.is_host_bot(*vehicle_id) {
                            format!(",\"bot_id\":{vehicle_id}")
                        } else {
                            ",\"bot_id\":null".to_string()
                        };
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"decoy\",\"is_flare\":{is_flare},\"pos\":[{:.2},{:.2},{:.2}],\"velocity\":[{:.2},{:.2},{:.2}]{}}}",
                            position.x,
                            position.y,
                            position.z,
                            velocity.x,
                            velocity.y,
                            velocity.z,
                            bot_json
                        ));
                    }
                    SimEvent::HazardDropped {
                        owner_id,
                        kind,
                        position,
                        radius,
                        damage,
                        life,
                    } if Some(*owner_id) == own_vid || sim_res.session.is_host_bot(*owner_id) => {
                        let kstr = match kind {
                            HazardKind::OilSlick => "oil",
                            HazardKind::FirePatch => "fire",
                            HazardKind::ProximityMine => "mine",
                        };
                        let bot_json = if sim_res.session.is_host_bot(*owner_id) {
                            format!(",\"bot_id\":{owner_id}")
                        } else {
                            ",\"bot_id\":null".to_string()
                        };
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"drop_hazard\",\"kind\":\"{kstr}\",\"pos\":[{:.2},{:.2},{:.2}],\"radius\":{:.2},\"damage\":{:.1},\"life\":{life:.2}{}}}",
                            position.x, position.y, position.z, radius, damage, bot_json
                        ));
                    }
                    SimEvent::VehicleHit {
                        target_id,
                        attacker_id,
                        damage,
                        weapon_class,
                        from_handgun,
                        person,
                        ..
                    } if (Some(*attacker_id) == own_vid
                        || sim_res.session.is_host_bot(*attacker_id))
                        && sim_res.session.remote_vehicle_ids.contains(target_id) =>
                    {
                        let is_bot = sim_res.session.is_host_bot(*attacker_id);
                        if StreamMpCoalescer::is_stream(*weapon_class) {
                            sim_res.stream_mp.record_damage(
                                StreamHit {
                                    attacker_id: *attacker_id,
                                    target_id: *target_id,
                                    class: *weapon_class,
                                    is_bot,
                                    person: *person,
                                },
                                *damage,
                                sim_now,
                            );
                            continue;
                        }
                        let bot_json = if is_bot {
                            format!(",\"bot_id\":{attacker_id}")
                        } else {
                            ",\"bot_id\":null".to_string()
                        };
                        let push = (!*person)
                            .then(|| sim_res.session.take_net_push(*target_id))
                            .flatten()
                            .map(|p| format!(",\"push\":[{:.1},{:.1},{:.1}]", p.x, p.y, p.z))
                            .unwrap_or_default();
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"damage\",\"target_peer_id\":{},\"amount\":{:.1},\"on_foot\":{person},\"weapon_class\":\"{}\"{}{push}}}",
                            target_id,
                            damage,
                            if *from_handgun {
                                i82_sim::weapons::HANDGUN_SLUG
                            } else {
                                weapon_class.slug()
                            },
                            bot_json
                        ));
                    }
                    SimEvent::WreckBlastHit {
                        target_id,
                        attacker_id,
                        damage,
                    } => {
                        let push = sim_res
                            .session
                            .take_net_push(*target_id)
                            .map(|p| format!(",\"push\":[{:.1},{:.1},{:.1}]", p.x, p.y, p.z))
                            .unwrap_or_default();
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"damage\",\"target_peer_id\":{target_id},\"amount\":{damage:.1},\"on_foot\":false,\"weapon_class\":\"{}\",\"wreck_of\":{attacker_id}{push}}}",
                            WeaponClass::Rocket.slug()
                        ));
                    }
                    SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        on_foot,
                        ..
                    } if Some(*target_id) == own_vid
                        && (*on_foot || p_vid.is_some())
                        && !evs.iter().any(|e| {
                            matches!(e, SimEvent::PotatoDetonated { vehicle_id } if vehicle_id == target_id)
                        }) =>
                    {
                        let att_json = match attacker_id {
                            Some(aid) => {
                                format!(
                                    ",\"attacker_peer_id\":{}",
                                    sim_res.session.to_wire_vid(*aid)
                                )
                            }
                            None => String::new(),
                        };
                        queue_outbound_mp_json(format!("{{\"type\":\"killed\"{att_json}}}"));
                    }
                    SimEvent::PotatoDetonated { vehicle_id }
                        if sim_res.session.remote_vehicle_ids.contains(vehicle_id) =>
                    {
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"damage\",\"target_peer_id\":{},\"amount\":1.0,\"weapon_class\":\"{}\",\"bot_id\":null}}",
                            vehicle_id,
                            i82_sim::weapons::POTATO_SLUG
                        ));
                    }
                    SimEvent::DriverKilled {
                        vehicle_id,
                        attacker_id,
                    } if Some(*vehicle_id) == own_vid => {
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"killed\",\"attacker_peer_id\":{}}}",
                            sim_res.session.to_wire_vid(*attacker_id)
                        ));
                    }
                    SimEvent::MissionResult { succeeded, quip } => {
                        push_mission_result(*succeeded, quip.clone());
                    }
                    SimEvent::SpawnClaimed { vehicle_id, marker } => {
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"claim_spawn\",\"car_id\":{},\"marker\":{marker}}}",
                            sim_res.session.to_wire_vid(*vehicle_id)
                        ));
                    }
                    SimEvent::CarWanted { car_id } => {
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"take_car\",\"car_id\":{},\"load\":{}}}",
                            sim_res.session.to_wire_vid(*car_id),
                            serde_json::json!(own_vid.and_then(|id| sim_res.session.car_load(id)))
                        ));
                    }
                    SimEvent::PropBroken {
                        prop_id,
                        loudness,
                        rammed,
                        ..
                    } if !sim_res.session.broken_by_peer(*prop_id) =>
                    {
                        let vel = sim_res
                            .session
                            .world
                            .breakables
                            .iter()
                            .find(|b| b.prop_id == *prop_id)
                            .map(|b| b.impact_velocity)
                            .unwrap_or(Vec3::ZERO);
                        queue_outbound_mp_json(format!(
                            "{{\"type\":\"break_prop\",\"prop_id\":{prop_id},\"velocity\":[{:.4},{:.4},{:.4}]{}}}",
                            vel.x,
                            vel.y,
                            vel.z,
                            if *rammed {
                                format!(",\"ram\":{loudness:.3}")
                            } else {
                                String::new()
                            }
                        ));
                    }
                    _ => {}
                }
            }
            for (hit, damage) in sim_res.stream_mp.flush_due_damage(sim_now) {
                let bot_json = if hit.is_bot {
                    format!(",\"bot_id\":{}", hit.attacker_id)
                } else {
                    ",\"bot_id\":null".to_string()
                };
                queue_outbound_mp_json(format!(
                    "{{\"type\":\"damage\",\"target_peer_id\":{},\"amount\":{damage:.1},\"on_foot\":{},\"weapon_class\":\"{}\"{bot_json}}}",
                    hit.target_id,
                    hit.person,
                    hit.class.slug(),
                ));
            }
        }
        step_events.extend(evs);
        sim_res.accumulator -= FIXED_DT;
        first_substep = false;
    }

    let driver = sim_res
        .session
        .player_vehicle_index()
        .map(|i| &sim_res.session.vehicles[i])
        .filter(|v| !v.destroyed)
        .map(|v| v.id);
    let local_handgun = |vehicle_id: u32, sound: &str| {
        Some(vehicle_id) == driver && sound.eq_ignore_ascii_case("h45chxxx.wav")
    };
    let now = time.elapsed_secs();
    for ev in &step_events {
        if let SimEvent::WeaponFired {
            vehicle_id,
            sound,
            position,
            ..
        } = ev
            && is_looping_weapon_wav(sound)
        {
            sim_res
                .gun_loops
                .insert((*vehicle_id, sound.to_ascii_lowercase()), (now, *position));
        }
    }
    // Guns fire at least every 0.2 s; streams from other players arrive ten times a second.
    sim_res
        .gun_loops
        .retain(|_, (last, _)| now - *last < GUN_LOOP_HOLD_SECS);
    let fired = step_events.iter().any(|ev| {
        matches!(ev,
            SimEvent::WeaponFired { vehicle_id, sound, .. } if local_handgun(*vehicle_id, sound)
        )
    });
    let (mode, look) = (sim_res.cam_mode, sim_res.look_yaw_offset);
    sim_res
        .handgun
        .advance(driver, mode, look, fired, time.delta_secs().min(0.1));

    if let Some(vfx_assets) = vfx.as_deref() {
        for ev in &step_events {
            match ev {
                SimEvent::Explosion {
                    look: BlastLook::Unseen,
                    ..
                } => {}
                SimEvent::Explosion {
                    position,
                    radius,
                    look,
                } => {
                    // A car's own explosion is drawn with its `VehicleDestroyed`.
                    if step_events.iter().any(|e| {
                        matches!(e, SimEvent::VehicleDestroyed { position: at, on_foot: false, .. } if at == position)
                    }) {
                        continue;
                    }
                    sim_res
                        .pending_sbx_explosions
                        .push((*position + Vec3::Y * 0.7, (*radius).max(2.5)));
                    if *look == BlastLook::Ring {
                        shock_ring::spawn(&mut commands, vfx_assets, sim_res.arena_root, *position);
                    }
                    // Wave 43A (A2): retail 8-frame xplna01..08.tga animated explosion billboard
                    commands.spawn((
                        ParticleVfx {
                            velocity: Vec3::new(0.0, 1.2, 0.0),
                            age: 0.0,
                            max_age: 0.56,
                            start_scale: 1.6,
                            end_scale: (*radius * 1.15).clamp(3.2, 9.5),
                            gravity: 0.0,
                        },
                        AnimatedXplna,
                        Mesh3d(vfx_assets.billboard_mesh.clone()),
                        MeshMaterial3d(vfx_assets.xplna_mats[0].clone()),
                        Transform::from_translation(*position + Vec3::Y * 1.6),
                        ChildOf(sim_res.arena_root),
                    ));
                    // Retail-orphan wfx_burn.tga ground scorch decal (enabled in Lost Features mod)
                    if audio_bank.as_deref().is_some_and(|b| b.lost_features_audio) {
                        let scorch_y = sim_res.session.world.sample_ground(*position).height + 0.06;
                        let scorch_sz = (*radius * 0.55).clamp(2.4, 7.5);
                        commands.spawn((
                            ScorchDecalVfx {
                                age: 0.0,
                                max_age: 24.0,
                            },
                            Mesh3d(vfx_assets.decal_mesh.clone()),
                            MeshMaterial3d(vfx_assets.burn_decal_mat.clone()),
                            Transform::from_translation(Vec3::new(
                                position.x, scorch_y, position.z,
                            ))
                            .with_scale(Vec3::splat(scorch_sz)),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                    let puff_count = if render_cfg.enhanced_lighting { 5 } else { 2 };
                    for k in 0..puff_count {
                        let a = (k as f32) * std::f32::consts::TAU / (puff_count as f32);
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(
                                    a.cos() * 2.5,
                                    2.5 + (k % 3) as f32 * 1.4,
                                    a.sin() * 2.5,
                                ),
                                age: 0.0,
                                max_age: 0.65,
                                start_scale: 1.4,
                                end_scale: (*radius * 0.95).clamp(2.4, 5.5),
                                gravity: -0.8,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(if k % 2 == 0 {
                                vfx_assets.explosion_mat.clone()
                            } else {
                                vfx_assets.smoke_mat.clone()
                            }),
                            Transform::from_translation(*position + Vec3::Y * 0.8),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                SimEvent::VehicleDestroyed {
                    position,
                    on_foot: false,
                    ..
                } => {
                    sim_res
                        .pending_sbx_explosions
                        .push((*position + Vec3::Y * 0.9, 6.2));
                    shock_ring::spawn(&mut commands, vfx_assets, sim_res.arena_root, *position);
                    // The original has neither this fire picture nor the rising puffs below.
                    if render_cfg.enhanced_lighting {
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(0.0, 1.4, 0.0),
                                age: 0.0,
                                max_age: 0.64,
                                start_scale: 2.2,
                                end_scale: 9.0,
                                gravity: 0.0,
                            },
                            AnimatedXplna,
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_assets.xplna_mats[0].clone()),
                            Transform::from_translation(*position + Vec3::Y * 2.2),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                    // Retail DLL 0x10068594..0x10068636 (R8): 16 radial fire-burst parents spaced
                    // every 22.5 deg in XZ (speed 8 m/s, 0.5 s lifetime, decel -v0/T) emitting
                    // pfx_oilfire.tga fire columns every 0.1 s.
                    for k in 0..16u32 {
                        let angle = (k as f32) * (std::f32::consts::TAU / 16.0);
                        let v0 = Vec3::new(angle.cos() * 8.0, 0.0, angle.sin() * 8.0);
                        commands.spawn((
                            ParticleVfx {
                                velocity: v0,
                                age: 0.0,
                                max_age: 0.5,
                                start_scale: 1.2,
                                end_scale: 2.4,
                                gravity: 0.0,
                            },
                            RadialExplosionParentVfx {
                                initial_velocity: v0,
                                emit_accum: 0.1,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_assets.oil_fire_fade_mats[0].clone()),
                            Transform::from_translation(*position + Vec3::Y * 1.1),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                    if audio_bank.as_deref().is_some_and(|b| b.lost_features_audio) {
                        let scorch_y = sim_res.session.world.sample_ground(*position).height + 0.07;
                        commands.spawn((
                            ScorchDecalVfx {
                                age: 0.0,
                                max_age: 30.0,
                            },
                            Mesh3d(vfx_assets.decal_mesh.clone()),
                            MeshMaterial3d(vfx_assets.burn_decal_mat.clone()),
                            Transform::from_translation(Vec3::new(
                                position.x, scorch_y, position.z,
                            ))
                            .with_scale(Vec3::splat(5.8)),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                    let puffs = if render_cfg.enhanced_lighting { 10 } else { 0 };
                    for k in 0..puffs {
                        let a = (k as f32) * std::f32::consts::TAU / 10.0;
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(
                                    a.cos() * 4.2,
                                    5.2 + (k % 3) as f32 * 2.2,
                                    a.sin() * 4.2,
                                ),
                                age: 0.0,
                                max_age: 1.35,
                                start_scale: 1.8,
                                end_scale: 5.2,
                                gravity: -1.4,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(if k % 2 == 0 {
                                vfx_assets.oil_fire_mat.clone()
                            } else {
                                vfx_assets.smoke_mat.clone()
                            }),
                            Transform::from_translation(*position + Vec3::Y * 1.1),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                SimEvent::HeavySpark { position, velocity } => {
                    puffs::spark(&mut commands, *position, *velocity);
                }
                SimEvent::BulletDust { position } => {
                    puffs::bullet_dust(&mut commands, *position);
                }
                SimEvent::VehicleCollision {
                    a_id,
                    b_id,
                    impact_speed,
                    position,
                    damage,
                    ..
                } if *impact_speed > 5.0 => {
                    let cars = &sim_res.session.vehicles;
                    let car = |id: &u32| cars.iter().find(|v| v.id == *id);
                    if let (Some(a), Some(b)) = (car(a_id), car(b_id)) {
                        let normal = (b.position - a.position).with_y(0.0).normalize_or(Vec3::X);
                        let drift = (a.velocity + b.velocity) * 0.45;
                        let at = *position + Vec3::Y * 0.5;
                        puffs::crash_sparks(&mut commands, at, normal, drift, *damage);
                    }
                }
                // A hard landing reports the middle of the car and strikes none.
                SimEvent::Impact {
                    position, damage, ..
                } if *damage > 0.0 => {
                    let near = |v: &&i82_sim::vehicle::VehicleState| {
                        (0.01..64.0).contains(&v.position.distance_squared(*position))
                    };
                    if let Some(car) = sim_res.session.vehicles.iter().find(near) {
                        let normal = (*position - car.position).with_y(0.0).normalize_or(Vec3::X);
                        let drift = car.velocity - normal * car.velocity.dot(normal) * 1.1;
                        puffs::crash_sparks(&mut commands, *position, normal, drift, *damage);
                    }
                }
                SimEvent::LarsImpact { position } => {
                    sim_res.pending_sbx_explosions.push((*position, 18.0));
                }
                SimEvent::KarpoonHit { class, position } => {
                    let hit = sim_res.session.vehicles.iter().min_by(|a, b| {
                        let gap = |v: &VehicleState| v.position.distance_squared(*position);
                        gap(a).total_cmp(&gap(b))
                    });
                    match (class, hit) {
                        (WeaponClass::KarpoonChip, Some(car)) => {
                            puffs::chip_gas(&mut commands, car.id);
                        }
                        (WeaponClass::KarpoonHavik, Some(car)) => {
                            let out = (*position - car.position).with_y(0.0).normalize_or_zero();
                            strikes::havik(&mut commands, *position, out);
                        }
                        _ => {}
                    }
                }
                SimEvent::PaintSplat { position } => {
                    for k in 0..6 {
                        let a = (k as f32) * std::f32::consts::TAU / 6.0;
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(a.cos() * 3.2, 2.0, a.sin() * 3.2),
                                age: 0.0,
                                max_age: 1.15,
                                start_scale: 1.1,
                                end_scale: 3.4,
                                gravity: 1.2,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_assets.paint_spray_mat.clone()),
                            Transform::from_translation(*position + Vec3::Y * 0.9),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                SimEvent::CountermeasureDeployed {
                    is_flare,
                    position,
                    velocity,
                    ..
                } => {
                    // Live 3D `mflare1.sbx` and billowing `a_chaf1.tga` trajectories are driven
                    // by `sync_decoy_visuals_system` directly from `sim.decoys` (Wave 107A DLL
                    // integrators); emit a brief muzzle/launch puff at deployment.
                    for k in 0..2 {
                        let spread = (k as f32 - 0.5) * 1.1;
                        let vel = *velocity * 0.25 + Vec3::new(spread, 1.2, -spread * 0.5);
                        commands.spawn((
                            ParticleVfx {
                                velocity: vel,
                                age: 0.0,
                                max_age: 0.45,
                                start_scale: if *is_flare { 0.65 } else { 0.9 },
                                end_scale: if *is_flare { 0.20 } else { 1.8 },
                                gravity: 0.0,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(if *is_flare {
                                vfx_assets.flare_mat.clone()
                            } else {
                                vfx_assets.chaff_mat.clone()
                            }),
                            Transform::from_translation(*position),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                SimEvent::WeaponFired {
                    vehicle_id,
                    class,
                    position,
                    sound,
                    projectile_id,
                    ..
                } => {
                    // The POV flash is attached to the animated POF instead
                    // of spawning a machine-gun flash in front of the bumper.
                    if local_handgun(*vehicle_id, sound) && sim_res.handgun.side.is_some() {
                        continue;
                    }
                    // Someone on foot faces their own way, not the parked car's.
                    let session = &sim_res.session;
                    let on_foot = if session.player_control == ControlMode::OnFoot
                        && session
                            .vehicles
                            .first()
                            .is_some_and(|v| v.id == *vehicle_id)
                    {
                        Some(session.pedestrian.yaw)
                    } else {
                        session
                            .remote_pedestrians
                            .iter()
                            .find(|p| p.peer_id == *vehicle_id)
                            .map(|p| p.yaw)
                    };
                    let shooter_rot = on_foot
                        .map(Quat::from_rotation_y)
                        .or_else(|| {
                            session
                                .vehicles
                                .iter()
                                .find(|v| v.id == *vehicle_id)
                                .map(|v| v.rotation)
                        })
                        .unwrap_or(Quat::IDENTITY);
                    // The flash points the way the shot goes, also out of a turret, and is turned
                    // at random (0x1018c6a0).
                    let shot = projectile_id
                        .and_then(|id| session.projectiles.iter().find(|p| p.id == id))
                        .and_then(|p| p.velocity.try_normalize());
                    let turned = (session.sim_time * 7919.0).rem_euclid(std::f32::consts::TAU);
                    let flash_rot = shot
                        .map_or(shooter_rot, |d| Quat::from_rotation_arc(Vec3::Z, d))
                        * Quat::from_rotation_z(turned);
                    // 0x101bf62a: the rocket launcher on a turret names no flash.
                    let on_turret = session
                        .vehicles
                        .iter()
                        .position(|v| v.id == *vehicle_id)
                        .and_then(|i| session.vehicle_weapons.get(i))
                        .is_some_and(|slots| {
                            let mut guns = slots.iter().filter(|s| s.class == *class);
                            guns.next().is_some_and(|s| s.turreted) && guns.all(|s| s.turreted)
                        });
                    // The round may have hit already, so ask the gun (0x101c0e3c).
                    let fast = (session.gun_near(*vehicle_id, *class, *position))
                        .is_some_and(|gun| gun.bullet_velocity > 200.0);
                    if *class == WeaponClass::SpecialSuccler {
                        puffs::jump_jets(&mut commands, *vehicle_id);
                    }
                    if on_foot.is_none() {
                        puffs::muzzle(&mut commands, *class, *position);
                    }
                    match class {
                        WeaponClass::Slug | WeaponClass::Cannon => {
                            // From the driver's seat the large flash of a gun on the own roof
                            // would fill the windscreen.
                            let inside = Some(*vehicle_id) == driver
                                && sim_res.cam_mode == CameraMode::Interior;
                            let kind = match class {
                                WeaponClass::Slug => 0,
                                _ if inside => 3,
                                _ => 2,
                            };
                            sim_res
                                .pending_muzzle_flashes
                                .push((*position, flash_rot, kind));
                            // Only the guns on a car throw brass.
                            if on_foot.is_some() {
                                continue;
                            }
                            let s1 = (sim_res.session.sim_time * 97.0).sin();
                            let s2 = (sim_res.session.sim_time * 173.3).cos();
                            // 0x101c8b00: thrown at 5 m/s along the gun's `_POE` node, sideways and
                            // 30 degrees up. Light, heavy and cannon are puffs 0x11, 0x12 and 0x13.
                            let local_eject = Quat::from_rotation_z(30f32.to_radians())
                                * Vec3::new(5.0 + s1 * 0.8, s2 * 0.6, s1 * s2 * 0.4);
                            // How far the `_POE` node lies behind the muzzle, longer guns outside.
                            let (size, back) = match class {
                                WeaponClass::Cannon => (0.30, 1.9),
                                _ if fast => (0.20, 0.95),
                                _ => (0.15, 1.45),
                            };
                            let gun_rot = shot.map_or(shooter_rot, |d| {
                                let d = shooter_rot.inverse() * d;
                                shooter_rot * Quat::from_rotation_y(d.x.atan2(d.z))
                            });
                            let port = *position - gun_rot * Vec3::new(0.0, -0.1, back);
                            commands.spawn((
                                ParticleVfx {
                                    velocity: gun_rot * local_eject,
                                    age: 0.0,
                                    max_age: 2.0,
                                    start_scale: size,
                                    end_scale: size,
                                    gravity: 19.6,
                                },
                                SpinningParticle {
                                    rate: 11.0 + s1 * 6.5,
                                    phase: s2 * std::f32::consts::TAU,
                                },
                                Mesh3d(vfx_assets.billboard_mesh.clone()),
                                MeshMaterial3d(vfx_assets.brass_mat.clone()),
                                Transform::from_translation(port),
                                ChildOf(sim_res.arena_root),
                            ));
                        }
                        // 0x101beb98..0x101bf532: only machine guns and rockets name a flash.
                        WeaponClass::Rocket => {
                            sim_res.pending_muzzle_flashes.push((
                                *position,
                                flash_rot,
                                if on_turret { 3 } else { 1 },
                            ));
                        }
                        WeaponClass::BouncingMissile
                        | WeaponClass::IrMissile
                        | WeaponClass::RadarMissile
                        | WeaponClass::Mortar => {
                            sim_res
                                .pending_muzzle_flashes
                                .push((*position, shooter_rot, 3));
                        }
                        WeaponClass::Laser => {
                            let flare_now = sim_res.session.sim_time;
                            if sim_res.stream_mp.allow_flare(*vehicle_id, flare_now) {
                                commands.spawn((
                                    ParticleVfx {
                                        velocity: Vec3::ZERO,
                                        age: 0.0,
                                        max_age: 0.14,
                                        start_scale: 0.9,
                                        end_scale: 1.5,
                                        gravity: 0.0,
                                    },
                                    Mesh3d(vfx_assets.billboard_mesh.clone()),
                                    MeshMaterial3d(vfx_assets.laser_flare_mat.clone()),
                                    Transform::from_translation(*position),
                                    ChildOf(sim_res.arena_root),
                                ));
                            }
                        }
                        WeaponClass::AcidThrower => {
                            // Lost Features cut gacthro.rim Acid Thrower: emit original pfx_acid.tga stream
                            let fwd = shot.unwrap_or(shooter_rot * Vec3::Z);
                            let side = fwd.cross(Vec3::Y).normalize_or_zero();
                            for k in 0..6 {
                                let spread = (k as f32 - 2.5) * 0.45;
                                commands.spawn((
                                    ParticleVfx {
                                        velocity: fwd * (14.0 + k as f32 * 2.2)
                                            + side * spread
                                            + Vec3::Y * (1.2 + (k % 2) as f32 * 0.6),
                                        age: 0.0,
                                        max_age: 0.75,
                                        start_scale: 0.75,
                                        end_scale: 2.2,
                                        gravity: 5.5,
                                    },
                                    Mesh3d(vfx_assets.billboard_mesh.clone()),
                                    MeshMaterial3d(vfx_assets.acid_spray_mat.clone()),
                                    Transform::from_translation(*position + fwd * 0.6),
                                    ChildOf(sim_res.arena_root),
                                ));
                            }
                        }
                        WeaponClass::DropperSmoke => {
                            // The cut Smoke_Sprayer (gdsmoke.rim): one puff a shot.
                            puffs::steam(&mut commands, *position);
                        }
                        WeaponClass::SpecialAcidX => {
                            // Lost Features cut Acid-X (gspacid1/2.rim): pfx_boil.tga neutralizing mist ring
                            for k in 0..10 {
                                let a = (k as f32) * std::f32::consts::TAU / 10.0;
                                commands.spawn((
                                    ParticleVfx {
                                        velocity: Vec3::new(a.cos() * 2.6, 1.8, a.sin() * 2.6),
                                        age: 0.0,
                                        max_age: 1.1,
                                        start_scale: 0.9,
                                        end_scale: 2.8,
                                        gravity: -0.35,
                                    },
                                    Mesh3d(vfx_assets.billboard_mesh.clone()),
                                    MeshMaterial3d(vfx_assets.acid_boil_mat.clone()),
                                    Transform::from_translation(
                                        *position + Vec3::new(a.cos() * 1.1, 0.9, a.sin() * 1.1),
                                    ),
                                    ChildOf(sim_res.arena_root),
                                ));
                            }
                        }
                        WeaponClass::SpecialExtinguisher => {
                            // W1: emit retail pfx_firx.tga extinguisher mist cloud around vehicle
                            for k in 0..10 {
                                let a = (k as f32) * std::f32::consts::TAU / 10.0;
                                let ring = 1.1 + ((k % 2) as f32) * 0.65;
                                commands.spawn((
                                    ParticleVfx {
                                        velocity: Vec3::new(
                                            a.cos() * 2.6,
                                            1.4 + (k % 3) as f32 * 0.5,
                                            a.sin() * 2.6,
                                        ),
                                        age: 0.0,
                                        max_age: 1.15,
                                        start_scale: 1.0,
                                        end_scale: 3.1,
                                        gravity: -0.4,
                                    },
                                    Mesh3d(vfx_assets.billboard_mesh.clone()),
                                    MeshMaterial3d(vfx_assets.firx_mat.clone()),
                                    Transform::from_translation(
                                        *position + Vec3::new(a.cos() * ring, 0.9, a.sin() * ring),
                                    ),
                                    ChildOf(sim_res.arena_root),
                                ));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    let side_view_primary =
        (cmd.in_car_handgun_yaw.abs() - std::f32::consts::FRAC_PI_2).abs() < 1e-5;
    let primary_vehicle_fire = cmd.vehicle.fire && !side_view_primary;
    let mut active_weapon_loop_wavs: Vec<String> = Vec::new();
    if (primary_vehicle_fire || cmd.fire_hardpoints != 0)
        && sim_res.session.player_control != ControlMode::OnFoot
        && let Some(pidx) = sim_res.session.player_vehicle_index()
        && sim_res.session.vehicles[pidx].is_active()
    {
        let slots = &sim_res.session.vehicle_weapons[pidx];
        let sel = sim_res.session.selected_weapon;
        let active_mask = (if primary_vehicle_fire {
            i82_sim::weapons::linked_weapon_mask(slots, sel, sim_res.session.weapons_grouped)
        } else {
            0
        }) | cmd.fire_hardpoints;
        for (idx, w) in slots.iter().enumerate() {
            if idx < 8 && (active_mask & (1u8 << idx)) != 0 && (w.ammo > 0 || w.max_ammo == 0) {
                let s = w.firing_sound.to_ascii_lowercase();
                if is_looping_weapon_wav(&s) && !active_weapon_loop_wavs.contains(&s) {
                    active_weapon_loop_wavs.push(s);
                }
            }
        }
    }
    // The last round of a magazine is heard too.
    if sim_res.session.player_control != ControlMode::OnFoot {
        for (id, wav) in sim_res.gun_loops.keys() {
            if Some(*id) == driver && !active_weapon_loop_wavs.contains(wav) {
                active_weapon_loop_wavs.push(wav.clone());
            }
        }
    }
    let active_weapon_loop_wav: Option<String> = active_weapon_loop_wavs.first().cloned();
    let local_player_vid: Option<u32> = sim_res
        .session
        .player_vehicle_index()
        .map(|i| sim_res.session.vehicles[i].id);

    let (cur_player_ignition, cur_start_sound, cur_is_active) =
        if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let v = &sim_res.session.vehicles[pidx];
            (
                Some((v.id, v.engine_running, v.ignition_delay())),
                v.spec.start_sound.as_deref().map(str::to_string),
                v.is_active(),
            )
        } else {
            (None, None, false)
        };
    let cur_player_siren = sim_res.session.player_siren();
    // The original has no sound for the switch itself.
    let siren_toggle_wav = if audio_bank.as_deref().is_some_and(|b| b.lost_features_audio)
        && cur_player_siren.active != sim_res.prev_player_siren_active
    {
        Some(resolve_horn_or_siren_wav(true, cur_player_siren.active))
    } else {
        None
    };
    sim_res.prev_player_siren_active = cur_player_siren.active;
    let ignition_transition_wav = resolve_ignition_transition_wav(
        sim_res.prev_player_ignition,
        cur_player_ignition,
        cur_start_sound.as_deref(),
    );
    // Wave 138B: distinguish starter cranking from timed police siren delays sharing +0xf0.
    let started_crank = matches!(
        ignition_transition_wav.as_deref(),
        Some(w) if w != "gearwalk.wav"
    );
    if started_crank {
        sim_res.cranking_active = true;
    } else if !cur_is_active || cur_player_ignition.is_none_or(|(_, _, delay)| delay <= 0.0) {
        sim_res.cranking_active = false;
    }
    sim_res.prev_player_ignition = cur_player_ignition;

    let now_secs = time.elapsed_secs();
    let frame_dt = time.delta_secs();
    let tire_mix = compute_player_tire_loop_mix(&sim_res.session, audio_bank.as_deref());
    let (eng_wav_opt, rpm_val, eng_run_val, on_foot_val) =
        if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let v = &sim_res.session.vehicles[pidx];
            if player_engine_loop_active(v) && !v.spec.silent_engine() {
                (
                    Some(engine_wav_for_tier(
                        v.spec.engine_tier,
                        v.spec.engine_sound.as_deref(),
                        v.spec.engine_perf_sound.as_deref(),
                    )),
                    v.rpm,
                    true,
                    false,
                )
            } else {
                (None, 0.0, false, false)
            }
        } else {
            (None, 0.0, false, true)
        };

    // Detect mode banner announcements, internal component damage thresholds, and Hot Potato urgency beeps
    let mut extra_one_shots: Vec<(&'static str, f32, f32)> = Vec::new();
    let cur_banner = sim_res.session.mode_runtime.status_banner.clone();
    if cur_banner != sim_res.last_banner_text {
        // The original has no sound for these lines.
        if audio_bank.as_deref().is_some_and(|b| b.lost_features_audio)
            && let Some(wav) = mode_announcement_wav(&cur_banner)
        {
            extra_one_shots.push((wav, 0.62, 0.85));
        }
        sim_res.last_banner_text = cur_banner;
    }
    if let Some(pidx) = sim_res.session.player_vehicle_index() {
        let (pv_id, pv_inactive, cur_dmg) = {
            let pv = &sim_res.session.vehicles[pidx];
            (
                pv.id,
                !pv.is_active(),
                [
                    pv.internal_damage.engine,
                    pv.internal_damage.transmission,
                    pv.internal_damage.suspension,
                    pv.internal_damage.brakes,
                ],
            )
        };
        let lost_audio = audio_bank.as_deref().is_some_and(|b| b.lost_features_audio);
        if !pv_inactive {
            for (part_idx, &next_d) in cur_dmg.iter().enumerate() {
                let prev_d = sim_res.prev_internal_damage[part_idx];
                let crossed = (prev_d < 0.35 && next_d >= 0.35)
                    || (prev_d < 0.68 && next_d >= 0.68)
                    || (prev_d < 0.98 && next_d >= 0.98);
                if crossed && let Some(wav) = component_damage_wav_opt(part_idx, lost_audio) {
                    extra_one_shots.push((wav, 0.68, 0.45));
                }
            }
        }
        sim_res.prev_internal_damage = cur_dmg;

        // The original has no beep here (ckalarm1.wav is its damage and checkpoint alarm).
        if lost_audio
            && let Some(p) = &sim_res.session.mode_runtime.potato
            && p.carrier_vehicle_id == Some(pv_id)
            && !pv_inactive
            && p.timer > 0.0
            && p.timer < 12.0
        {
            let beep_interval = (p.timer * 0.11).clamp(0.20, 1.05);
            if now_secs - sim_res.last_potato_beep_time >= beep_interval {
                sim_res.last_potato_beep_time = now_secs;
                extra_one_shots.push((hot_potato_alarm_wav(), 0.56, 0.15));
            }
        }
        let pv = &sim_res.session.vehicles[pidx];
        let now_in_water = pv.in_water;
        // The splash itself is the original's (0x100cb610), its sound is not.
        if lost_audio
            && !pv_inactive
            && now_in_water
            && !sim_res.prev_in_water
            && pv.velocity.length_squared() > 4.0
        {
            extra_one_shots.push(("twatimpa.wav", 0.72, 0.80));
        }
        // The original is silent here; the sliding noise is ours.
        if lost_audio && !pv_inactive && pv.up().y < 0.0 && pv.speed_mps > 2.5 {
            extra_one_shots.push((rollover_scrape_wav(), 0.58, 0.55));
        }
        // 0x1004a61b: a race sounds the alarm at every checkpoint you pass.
        let gate = sim_res
            .session
            .mode_runtime
            .race
            .as_ref()
            .and_then(|_| {
                sim_res
                    .session
                    .mode_runtime
                    .scores
                    .iter()
                    .find(|r| r.vehicle_id == pv_id)
            })
            .map(|r| (r.laps, r.next_checkpoint));
        if gate > sim_res.prev_race_gate && sim_res.prev_race_gate.is_some() {
            extra_one_shots.push(("ckalarm1.wav", i82_audio::RETAIL_DEFAULT_VOL, 0.0));
        }
        sim_res.prev_race_gate = gate;
        sim_res.prev_in_water = now_in_water;
        // 0x1014e09c: the scope chirps once for whoever comes into its range.
        let contacts = sim_res.session.scope_contacts();
        if let (Some(now), Some(before)) = (&contacts, &sim_res.prev_contacts)
            && sim_res.session.vehicles[pidx].engine_running
            && !pv_inactive
            && !now.is_subset(before)
        {
            extra_one_shots.push((
                i82_audio::radar_contact_wav(),
                i82_audio::RETAIL_DEFAULT_VOL,
                0.0,
            ));
        }
        sim_res.prev_contacts = contacts;
    }

    // File, volume, speed.
    let mut env_periodic_wavs: Vec<(String, f32, f32)> = Vec::new();
    {
        let sim_mut = &mut *sim_res;
        for (idx, timer) in sim_mut.env_sound_timers.iter_mut().enumerate() {
            let Some(es) = sim_mut.session.world.env_sounds.get(idx) else {
                break;
            };
            if es.max_interval <= 0.0 {
                continue;
            }
            *timer -= frame_dt;
            if *timer <= 0.0 {
                let span = (es.max_interval - es.min_interval).max(1.0);
                let frac =
                    ((now_secs * 17.31 + idx as f32 * 5.7).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                *timer = es.min_interval + frac * span;
                if !is_unshipped_retail_asset(&es.file) {
                    env_periodic_wavs.push((
                        es.file.to_ascii_lowercase(),
                        i82_audio::RETAIL_DEFAULT_VOL,
                        i82_audio::random_speed(now_secs),
                    ));
                }
            }
        }
        // R11: Weather_Thunderstorm lightning flash + delayed bthunder.wav on m07/m15
        if sim_mut.session.world.weather == i82_formats::ascii::WeatherKind::Thunderstorm {
            sim_mut.thunder_flash_timer = (sim_mut.thunder_flash_timer - frame_dt).max(0.0);
            sim_mut.thunder_timer -= frame_dt;
            if sim_mut.thunder_timer <= 0.0 {
                let frac = ((now_secs * 11.7).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                sim_mut.thunder_timer = 10.0 + frac * 10.0;
                sim_mut.thunder_flash_timer = 0.16;
                sim_mut.thunder_sound_delay = 0.55 + frac * 1.25;
                // Retail never shows a bolt here; the finished one is a lost feature.
                let lost_features = audio_bank.as_deref().is_some_and(|b| b.lost_features_audio);
                if let Some(vfx_assets) = vfx.as_deref().filter(|_| lost_features) {
                    let origin = sim_mut
                        .session
                        .player_vehicle_index()
                        .map(|i| sim_mut.session.vehicles[i].position)
                        .unwrap_or(sim_mut.session.pedestrian.position);
                    let angle = now_secs * 1.9;
                    let mut strike =
                        origin + Vec3::new(angle.cos() * 115.0, 0.0, angle.sin() * 115.0);
                    strike.y = sim_mut.session.world.sample_ground(strike).height;
                    storm_bolt::spawn(
                        &mut commands,
                        &mut meshes,
                        vfx_assets.electric_mat.clone(),
                        sim_mut.arena_root,
                        strike,
                        now_secs.to_bits(),
                    );
                }
            }
            if sim_mut.thunder_sound_delay >= 0.0 {
                sim_mut.thunder_sound_delay -= frame_dt;
                if sim_mut.thunder_sound_delay < 0.0 {
                    // 0x100c9696
                    env_periodic_wavs.push(("bthunder.wav".to_string(), 75.0 / 127.0, 1.0));
                }
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let (Some(bank), Some(audio_assets)) =
            (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
        {
            for (wav, vol, speed) in &env_periodic_wavs {
                i82_audio::play_one_shot_at(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    audio_assets,
                    wav,
                    *vol,
                    *speed,
                    now_secs,
                    4.0,
                );
            }
        }
    }

    let listener_pos = sim_res
        .scene
        .camera(1.)
        // The free eye hears what is around it, not around the car.
        .or_else(|| {
            let eye = camera.single().ok()?.compute_transform();
            sim_res.free_eye.is_some().then_some(eye)
        })
        .map_or_else(|| sim_res.session.player_position(), |c| c.translation);
    let sticky_muted = audio_bank.as_deref().is_some_and(|b| b.muted);
    #[cfg(target_arch = "wasm32")]
    let sticky_sfx_scale = 1.0;
    #[cfg(not(target_arch = "wasm32"))]
    let sticky_sfx_scale = audio_bank.as_deref().map_or(0.65, |b| b.sfx_volume);
    let (sticky_wav_opt, sticky_vol_raw) = select_sticky_loop(
        listener_pos,
        &sim_res.sticky_sounds,
        sticky_muted,
        0.52 * sticky_sfx_scale,
    );
    let sticky_vol = sticky_wav_opt.map_or(0.0, |w| {
        let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(w));
        (sticky_vol_raw * mix).clamp(0.0, 1.0)
    });
    // Use the main view (never the rear-view mirror), including look-around
    // and orbit cameras. The previous rendered frame has already been propagated.
    let listener_right = camera.single().map_or(Vec3::NEG_X, |tf| {
        tf.right().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_X)
    });
    #[cfg(target_arch = "wasm32")]
    {
        let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
        let speed_pitch = i82_audio::retail_engine_pitch(rpm_val);
        let eng_vol = if muted || !eng_run_val || on_foot_val {
            0.0
        } else {
            i82_audio::RETAIL_ENGINE_BASE_VOL * 0.65
        };
        let skid_vol = tire_mix.skid_vol;
        let road_vol = tire_mix.road_vol;
        let road_pitch = tire_mix.road_pitch;
        let weather_ambient = sim_res.session.world.weather_loop().map(str::to_string);
        let msa_loop_ambient = weather_ambient.or_else(|| {
            sim_res
                .session
                .world
                .env_sounds
                .iter()
                .find(|s| {
                    s.min_interval <= 0.0
                        && s.max_interval <= 0.0
                        && !is_unshipped_retail_asset(&s.file)
                })
                .map(|s| s.file.to_ascii_lowercase())
        });
        let ambient_wav_owned = msa_loop_ambient.unwrap_or_else(|| {
            level_ambient_wav(&sim_res.session.world.level_name)
                .unwrap_or("")
                .to_string()
        });
        let ambient_wav = ambient_wav_owned.as_str();
        let ambient_vol = if muted || ambient_wav.is_empty() {
            0.0
        } else {
            0.65 * ambient_volume(&sim_res.session)
        };
        if !muted {
            for (wav, vol, speed) in &env_periodic_wavs {
                let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(wav));
                let vol = (vol * 0.65 * mix).clamp(0.0, 1.0);
                wasm_entry::queue_audio_event_json(format!(
                    "{{\"wav\":\"{wav}\",\"vol\":{vol:.3},\"rate\":{speed:.2}}}"
                ));
            }
        }
        let wpn_str = if muted || on_foot_val {
            ""
        } else {
            active_weapon_loop_wav.as_deref().unwrap_or("")
        };
        let wpn_loop_vol = if wpn_str.is_empty() {
            0.0
        } else {
            let mix = audio_bank
                .as_deref()
                .map_or(1.0, |b| b.volume_scale(wpn_str));
            (0.42 * mix).clamp(0.0, 1.0)
        };
        let siren_vol = if muted {
            0.0
        } else if cur_player_siren.active {
            0.42
        } else {
            0.0
        };
        let fire_loop_vol = if muted || on_foot_val {
            0.0_f32
        } else if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let pv = &sim_res.session.vehicles[pidx];
            if pv.is_active() && pv.threats.fire_timer > 0.0 {
                0.48
            } else {
                0.0
            }
        } else {
            0.0
        };
        // Retail NA1/NA2/NA7: build per-car positional looping voices (extra linked local guns,
        // other cars' running engines, per-car sirens, fire, and stall loops).
        let mut voices_buf: Vec<(String, String, f32, f32, f32)> = Vec::new();
        if !muted {
            if !on_foot_val {
                for (extra_i, extra_wav) in active_weapon_loop_wavs.iter().skip(1).enumerate() {
                    let mix = audio_bank
                        .as_deref()
                        .map_or(1.0, |b| b.volume_scale(extra_wav));
                    voices_buf.push((
                        format!("local_wpn_{extra_i}"),
                        extra_wav.clone(),
                        1.0,
                        (0.42 * mix).clamp(0.0, 1.0),
                        0.0,
                    ));
                }
            }
            for v in &sim_res.session.vehicles {
                if Some(v.id) == local_player_vid {
                    continue;
                }
                if v.is_active() && v.engine_running && !v.spec.silent_engine() {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        15.0,
                        100.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        let ewav = engine_wav_for_tier(
                            v.spec.engine_tier,
                            v.spec.engine_sound.as_deref(),
                            v.spec.engine_perf_sound.as_deref(),
                        );
                        let pitch = i82_audio::retail_engine_pitch(v.rpm);
                        let vol = (i82_audio::RETAIL_ENGINE_BASE_VOL * 0.65 * gain).clamp(0.0, 1.0);
                        voices_buf.push((format!("eng_{}", v.id), ewav, pitch, vol, pan));
                    }
                }
                if v.siren_active() {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        6.0,
                        64.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        voices_buf.push((
                            format!("siren_{}", v.id),
                            "siren.wav".to_string(),
                            1.0,
                            (0.42 * gain).clamp(0.0, 1.0),
                            pan,
                        ));
                    }
                }
                if v.is_active() && v.threats.fire_timer > 0.0 {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        5.0,
                        100.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        voices_buf.push((
                            format!("fire_{}", v.id),
                            "vfirblaz.wav".to_string(),
                            1.0,
                            (0.45 * gain).clamp(0.0, 1.0),
                            pan,
                        ));
                    }
                }
            }
            for (key, wav, gain, pan) in car_noises(&sim_res.session, listener_pos, listener_right)
            {
                let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(wav));
                voices_buf.push((key, wav.to_string(), 1.0, (gain * mix).clamp(0.0, 1.0), pan));
            }
            for (key, wav, gain, pan) in gun_noises(&sim_res, listener_pos, listener_right) {
                let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(&wav));
                voices_buf.push((key, wav, 1.0, (gain * 0.65 * mix).clamp(0.0, 1.0), pan));
            }
            // The levels above are for the usual setting of the effects slider.
            let master = audio_bank.as_deref().map_or(0.65, |b| b.sfx_volume) / 0.65;
            for voice in &mut voices_buf {
                voice.3 = (voice.3 * master).clamp(0.0, 1.0);
            }
            voices_buf.sort_by(|a, b| b.3.total_cmp(&a.3));
            voices_buf.truncate(12);
            if let Some(wav) = lock_tone(&sim_res.session) {
                let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(wav));
                voices_buf.push((
                    "lock".to_string(),
                    wav.to_string(),
                    1.0,
                    0.5 * mix * master,
                    0.0,
                ));
            }
            for (key, wav) in alarm_tones(&sim_res) {
                let mix = audio_bank.as_deref().map_or(1.0, |b| b.volume_scale(wav));
                voices_buf.push((
                    key.to_string(),
                    wav.to_string(),
                    1.0,
                    0.5 * mix * master,
                    0.0,
                ));
            }
        }
        let mut voices_json = String::from("[");
        for (i, (id, wav, pitch, vol, pan)) in voices_buf.iter().enumerate() {
            if i > 0 {
                voices_json.push(',');
            }
            voices_json.push_str(&format!(
                "{{\"id\":\"{id}\",\"wav\":\"{wav}\",\"pitch\":{pitch:.3},\"vol\":{vol:.3},\"pan\":{pan:.3}}}"
            ));
        }
        voices_json.push(']');
        let eng_name = eng_wav_opt.as_deref().unwrap_or("engxohig.wav");
        let skid_name = tire_mix.skid_wav.unwrap_or("");
        let road_name = tire_mix.road_wav.unwrap_or("");
        let sticky_name = sticky_wav_opt.unwrap_or("");
        let amb_mix = audio_bank
            .as_deref()
            .map_or(1.0, |b| b.volume_scale(ambient_wav));
        let ambient_vol_mixed = (ambient_vol * amb_mix).clamp(0.0, 1.0);
        let (music_track_opt, mission_music_paused) = music_with_menu(
            shell_state.as_deref(),
            resolve_mission_music_state(
                sim_res.session.world.music_track,
                sim_res
                    .session
                    .mission_runtime
                    .as_ref()
                    .map(|rt| &rt.presentation),
            ),
        );
        let music_track_val = music_track_opt.unwrap_or(0);
        let bank_music_vol = audio_bank.as_deref().map_or(0.30, |b| b.music_volume);
        let bank_sfx_vol = audio_bank.as_deref().map_or(0.65, |b| b.sfx_volume);
        let speech_vol = audio_bank.as_deref().map_or(0.65, |b| b.speech_volume);
        wasm_entry::set_audio_state_json(format!(
            "{{\"engineWav\":\"{eng_name}\",\"enginePitch\":{speed_pitch:.3},\"engineVol\":{eng_vol:.3},\"skidWav\":\"{skid_name}\",\"skidVol\":{skid_vol:.3},\"roadWav\":\"{road_name}\",\"roadVol\":{road_vol:.3},\"roadPitch\":{road_pitch:.3},\"ambientWav\":\"{ambient_wav}\",\"ambientVol\":{ambient_vol_mixed:.3},\"stickyWav\":\"{sticky_name}\",\"stickyVol\":{sticky_vol:.3},\"sirenWav\":\"siren.wav\",\"sirenVol\":{siren_vol:.3},\"fireLoopWav\":\"vfirblaz.wav\",\"fireLoopVol\":{fire_loop_vol:.3},\"weaponLoopWav\":\"{wpn_str}\",\"weaponLoopVol\":{wpn_loop_vol:.3},\"musicTrack\":{music_track_val},\"musicPaused\":{mission_music_paused},\"musicVol\":{bank_music_vol:.3},\"sfxVol\":{bank_sfx_vol:.3},\"speechVol\":{speech_vol:.3},\"muted\":{muted},\"voices\":{voices_json}}}"
        ));
        if !muted && let Some(bank) = audio_bank.as_deref_mut() {
            let lost_audio = bank.lost_features_audio;
            for ev in &step_events {
                if let Some((wav, vol, min_int, ev_pos)) =
                    i82_audio::event_audio_cue_with_pos_opts_for(ev, lost_audio, local_player_vid)
                {
                    let (dist_scale, pan) = i82_audio::event_stereo_mix_for(
                        ev,
                        &wav,
                        ev_pos,
                        listener_pos,
                        listener_right,
                    );
                    let rate = i82_audio::event_speed(ev, &wav, now_secs);
                    if dist_scale > 0.0
                        && !is_looping_weapon_wav(&wav)
                        && bank.allow_copy(&wav, ev_pos, now_secs, min_int, rate)
                    {
                        let vol_mix = bank.volume_scale(&wav);
                        wasm_entry::queue_audio_event_json(format!(
                            "{{\"wav\":\"{wav}\",\"vol\":{:.3},\"pan\":{pan:.3},\"rate\":{rate:.2}}}",
                            (vol * 0.65 * dist_scale * vol_mix).clamp(0.0, 1.0)
                        ));
                    }
                }
                if lost_audio
                    && let Some((aev, min_vo)) = i82_audio::announcer_event_for_sim_event(ev)
                    && bank.allow_one_shot("__cb_radio_vo__", now_secs, min_vo)
                {
                    let seed = (now_secs * 100.0) as u32;
                    let clip = mode_announcer_vo(aev, seed);
                    wasm_entry::queue_audio_event_json(format!(
                        "{{\"vo\":\"{clip}\",\"vol\":0.78}}"
                    ));
                }
            }
            for &(wav, vol, min_int) in &extra_one_shots {
                queue_wasm_one_shot(bank, wav, vol * 0.65, now_secs, min_int);
            }
            if let Some(wav) = siren_toggle_wav {
                queue_wasm_one_shot(bank, wav, 0.54, now_secs, 0.20);
            }
            if let Some(wav) = ignition_transition_wav.as_deref() {
                // 0x1007c7ff: as loud as the running engine.
                let vol = i82_audio::RETAIL_ENGINE_BASE_VOL * 0.65;
                queue_wasm_one_shot(bank, wav, vol, now_secs, 0.30);
            }
            if prev_mode != sim_res.session.player_control && !was_dead {
                // Retail DLL 0x10056d48/0x10069c1d (CAR +75c = pintocar.wav on exit) &
                // 0x10091b97/0x1009a012 (PEDO +754 = poutocar.wav on boarding).
                let wav = if sim_res.session.player_control == ControlMode::OnFoot {
                    "pintocar.wav"
                } else {
                    "poutocar.wav"
                };
                queue_wasm_one_shot(bank, wav, 0.52, now_secs, 0.15);
            }
            if sim_res.session.player_control == ControlMode::OnFoot
                && sim_res.session.pedestrian.grounded
            {
                let pspd = Vec3::new(
                    sim_res.session.pedestrian.velocity.x,
                    0.0,
                    sim_res.session.pedestrian.velocity.z,
                )
                .length();
                if pspd > 0.6 {
                    let sfc = sim_res
                        .session
                        .world
                        .sample_ground(sim_res.session.pedestrian.position)
                        .surface_index;
                    let sname = sim_res
                        .session
                        .world
                        .surfaces
                        .get(sfc as usize)
                        .map(|s| s.name.as_str());
                    if let Some(step_wav) = ped_footstep_wav_opt(sname, bank.lost_features_audio) {
                        let stride_dt = if pspd > 5.5 { 0.28 } else { 0.42 };
                        queue_wasm_one_shot(bank, step_wav, 0.38, now_secs, stride_dt);
                    }
                }
            }
        }
    }

    if let (Some(bank), Some(assets)) = (audio_bank.as_deref_mut(), audio_assets.as_deref_mut()) {
        sync_engine_and_skid_audio(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            frame_dt,
            eng_wav_opt.as_deref(),
            tire_mix,
            active_weapon_loop_wav.as_deref(),
            rpm_val,
            eng_run_val,
            on_foot_val,
            &mut engine_sinks,
            &mut skid_sinks,
            &mut road_noise_sinks,
            &mut weapon_loop_sinks,
        );
        sync_sticky_audio(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            sticky_wav_opt,
            sticky_vol,
            &mut sticky_sinks,
        );
        #[cfg(not(target_arch = "wasm32"))]
        {
            let weather_ambient = sim_res.session.world.weather_loop().map(str::to_string);
            let msa_loop_ambient = weather_ambient.or_else(|| {
                sim_res
                    .session
                    .world
                    .env_sounds
                    .iter()
                    .find(|s| {
                        s.min_interval <= 0.0
                            && s.max_interval <= 0.0
                            && !is_unshipped_retail_asset(&s.file)
                    })
                    .map(|s| s.file.to_ascii_lowercase())
            });
            let ambient_wav = msa_loop_ambient.unwrap_or_else(|| {
                level_ambient_wav(&sim_res.session.world.level_name)
                    .unwrap_or("")
                    .to_string()
            });
            let ambient_vol = ambient_volume(&sim_res.session);
            let mut native_loops: Vec<WorldLoopVoice> = Vec::new();
            if !ambient_wav.is_empty() {
                native_loops.push(WorldLoopVoice {
                    key: "ambient".to_string(),
                    wav: ambient_wav,
                    pitch: 1.0,
                    vol: ambient_vol,
                    pan: None,
                });
            }
            if cur_player_siren.active {
                native_loops.push(WorldLoopVoice {
                    key: "siren_local".to_string(),
                    wav: "siren.wav".to_string(),
                    pitch: 1.0,
                    vol: 0.42,
                    pan: None,
                });
            }
            if !on_foot_val {
                for (extra_i, extra_wav) in active_weapon_loop_wavs.iter().skip(1).enumerate() {
                    native_loops.push(WorldLoopVoice {
                        key: format!("local_wpn_{extra_i}"),
                        wav: extra_wav.clone(),
                        pitch: 1.0,
                        vol: 0.42,
                        pan: None,
                    });
                }
                if let Some(pidx) = sim_res.session.player_vehicle_index() {
                    let pv = &sim_res.session.vehicles[pidx];
                    if pv.is_active() && pv.threats.fire_timer > 0.0 {
                        native_loops.push(WorldLoopVoice {
                            key: "fire_local".to_string(),
                            wav: "vfirblaz.wav".to_string(),
                            pitch: 1.0,
                            vol: 0.48,
                            pan: None,
                        });
                    }
                }
            }
            for v in &sim_res.session.vehicles {
                if Some(v.id) == local_player_vid {
                    continue;
                }
                if v.is_active() && v.engine_running && !v.spec.silent_engine() {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        15.0,
                        100.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        let ewav = engine_wav_for_tier(
                            v.spec.engine_tier,
                            v.spec.engine_sound.as_deref(),
                            v.spec.engine_perf_sound.as_deref(),
                        );
                        native_loops.push(WorldLoopVoice {
                            key: format!("eng_{}", v.id),
                            wav: ewav,
                            pitch: i82_audio::retail_engine_pitch(v.rpm),
                            vol: (i82_audio::RETAIL_ENGINE_BASE_VOL * gain).clamp(0.0, 1.0),
                            pan: Some(pan),
                        });
                    }
                }
                if v.siren_active() {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        6.0,
                        64.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        native_loops.push(WorldLoopVoice {
                            key: format!("siren_{}", v.id),
                            wav: "siren.wav".to_string(),
                            pitch: 1.0,
                            vol: (0.42 * gain).clamp(0.0, 1.0),
                            pan: Some(pan),
                        });
                    }
                }
                if v.is_active() && v.threats.fire_timer > 0.0 {
                    let (gain, pan) = i82_audio::positional_stereo_mix(
                        v.position,
                        5.0,
                        100.0,
                        listener_pos,
                        listener_right,
                    );
                    if gain > 0.015 {
                        native_loops.push(WorldLoopVoice {
                            key: format!("fire_{}", v.id),
                            wav: "vfirblaz.wav".to_string(),
                            pitch: 1.0,
                            vol: (0.45 * gain).clamp(0.0, 1.0),
                            pan: Some(pan),
                        });
                    }
                }
            }
            for (key, wav, vol, pan) in car_noises(&sim_res.session, listener_pos, listener_right) {
                native_loops.push(WorldLoopVoice {
                    key,
                    wav: wav.to_string(),
                    pitch: 1.0,
                    vol,
                    pan: Some(pan),
                });
            }
            for (key, wav, vol, pan) in gun_noises(&sim_res, listener_pos, listener_right) {
                native_loops.push(WorldLoopVoice {
                    key,
                    wav,
                    pitch: 1.0,
                    vol,
                    pan: Some(pan),
                });
            }
            native_loops.sort_by(|a, b| b.vol.total_cmp(&a.vol));
            if let Some(wav) = lock_tone(&sim_res.session) {
                let tone = WorldLoopVoice {
                    key: "lock".to_string(),
                    wav: wav.to_string(),
                    pitch: 1.0,
                    vol: 0.6,
                    pan: None,
                };
                native_loops.insert(0, tone);
            }
            for (key, wav) in alarm_tones(&sim_res) {
                let tone = WorldLoopVoice {
                    key: key.to_string(),
                    wav: wav.to_string(),
                    pitch: 1.0,
                    vol: 0.6,
                    pan: None,
                };
                native_loops.insert(0, tone);
            }
            sync_native_world_loops(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                &native_loops,
                &mut world_loop_sinks,
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = &mut world_loop_sinks;
        }
        let (effective_music_track, mission_music_paused) = music_with_menu(
            shell_state.as_deref(),
            resolve_mission_music_state(
                sim_res.session.world.music_track,
                sim_res
                    .session
                    .mission_runtime
                    .as_ref()
                    .map(|rt| &rt.presentation),
            ),
        );
        bank.music_paused = mission_music_paused;
        ensure_level_music(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            effective_music_track,
            &mut music_sinks,
        );
        i82_audio::play_sim_events_audio_for(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            &step_events,
            listener_pos,
            listener_right,
            now_secs,
            local_player_vid,
        );
        for &(wav, vol, min_int) in &extra_one_shots {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                wav,
                vol,
                now_secs,
                min_int,
            );
        }
        if let Some(wav) = siren_toggle_wav {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                wav,
                0.75,
                now_secs,
                0.20,
            );
        }
        if let Some(wav) = ignition_transition_wav.as_deref() {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                wav,
                // 0x1007c7ff: as loud as the running engine.
                i82_audio::RETAIL_ENGINE_BASE_VOL,
                now_secs,
                0.30,
            );
        }
        if prev_mode != sim_res.session.player_control && !was_dead {
            // Retail DLL 0x10056d48/0x10069c1d (CAR +75c = pintocar.wav on exit) &
            // 0x10091b97/0x1009a012 (PEDO +754 = poutocar.wav on boarding).
            let wav = if sim_res.session.player_control == ControlMode::OnFoot {
                "pintocar.wav"
            } else {
                "poutocar.wav"
            };
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                wav,
                0.75,
                now_secs,
                0.15,
            );
        }
        if sim_res.session.player_control == ControlMode::OnFoot
            && sim_res.session.pedestrian.grounded
        {
            let pspd = Vec3::new(
                sim_res.session.pedestrian.velocity.x,
                0.0,
                sim_res.session.pedestrian.velocity.z,
            )
            .length();
            if pspd > 0.6 {
                let sfc = sim_res
                    .session
                    .world
                    .sample_ground(sim_res.session.pedestrian.position)
                    .surface_index;
                let sname = sim_res
                    .session
                    .world
                    .surfaces
                    .get(sfc as usize)
                    .map(|s| s.name.as_str());
                if let Some(step_wav) = ped_footstep_wav_opt(sname, bank.lost_features_audio) {
                    let stride_dt = if pspd > 5.5 { 0.28 } else { 0.42 };
                    play_one_shot(
                        &mut commands,
                        bank,
                        vfs.provider.as_ref(),
                        assets,
                        step_wav,
                        0.45,
                        now_secs,
                        stride_dt,
                    );
                }
            }
        }
    }

    // P1-21: Emit authentic retail subtitle.txt captions on BOTH Native Desktop and WebAssembly
    // whenever Mission Subtitles are enabled (even if audio is muted or AudioPlugin is disabled).
    if shell_state.as_deref().is_none_or(|s| s.subtitles_enabled)
        && !sim_res.subtitles.entries.is_empty()
    {
        for ev in &step_events {
            if let SimEvent::MissionVo { clip } = ev {
                let key = clip
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(clip)
                    .trim()
                    .to_ascii_lowercase();
                if let Some(caption) = sim_res.subtitles.entries.get(&key).cloned() {
                    sim_res.session.push_feed(caption);
                }
            }
        }
    }

    let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
    let show_helpers = hud_opts.as_deref().is_some_and(|o| o.show_helper_banners);
    let mut snap = sim_res.session.hud_snapshot_with_helpers(show_helpers);
    // Wave 138B: timed police siren transitions share +0xf0 with the starter; don't show START on a running car.
    if !sim_res.cranking_active && snap.engine_running {
        snap.ignition_delay = 0.0;
    }
    // Wave 103B: during the retail 20.0 s post-match celebration window (DLL 0x100d8768..0x100d9881),
    // show the countdown until result.ldl opens and hint that [Enter] skips straight to results.
    let mr = &sim_res.session.mode_runtime;
    if mr.match_over && !mr.match_exit_due() {
        let rem = mr
            .match_exit_deadline
            .map(|d| (d - f64::from(mr.match_time)).ceil().max(1.0) as u32)
            .unwrap_or(0);
        if rem > 0 {
            // The winner already stands in the message line above.
            let skip = if *touched { "Tap" } else { "Enter" };
            snap.mode_banner = format!("Results in {rem}s [{skip}]");
        }
    }
    apply_on_foot_scoreboard_labels(
        &mut snap,
        &sim_res.session.remote_pedestrians,
        sim_res.session.local_peer_id,
    );
    let beacon_dist = mission_beacon_dist_m(&sim_res.session);
    let mission_notification = sim_res
        .session
        .mission_runtime
        .as_ref()
        .and_then(|rt| rt.notification_text().map(ToOwned::to_owned));
    let is_scripted_mission = sim_res.session.mission_runtime.is_some()
        && sim_res.session.mode_runtime.mode != GameMode::Race;
    if let Some(mut hud) = hud_state {
        hud.snapshot = snap;
        hud.cam_mode = hud_view(&sim_res);
        hud.fog_1999 = render_cfg.authentic_1999_fog;
        hud.muted = muted;
        hud.look_yaw_offset = head_turn(&sim_res);
        hud.scene = sim_res.scene.playing();
        hud.visible = !hud.scene;
        hud.show_scoreboard = sim_res.show_scoreboard;
        hud.show_wireframe_map = sim_res.show_wireframe_map;
        hud.touch_buttons = touch_buttons_shown();
        hud.lost_features = audio_bank.as_deref().is_some_and(|b| b.lost_features_audio);
        hud.mp_status = sim_res.mp_status.clone();
        hud.mission_beacon_dist_m = beacon_dist;
        hud.mission_notification = mission_notification;
        hud.is_scripted_mission = is_scripted_mission;
    } else {
        commands.insert_resource(HudState {
            snapshot: snap,
            cam_mode: hud_view(&sim_res),
            look_yaw_offset: head_turn(&sim_res),
            fog_1999: render_cfg.authentic_1999_fog,
            muted,
            scene: sim_res.scene.playing(),
            lost_features: false,
            visible: !sim_res.scene.playing(),
            show_scoreboard: sim_res.show_scoreboard,
            show_wireframe_map: sim_res.show_wireframe_map,
            touch_buttons: touch_buttons_shown(),
            mp_status: sim_res.mp_status.clone(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
            mission_beacon_dist_m: beacon_dist,
            mission_notification,
            is_scripted_mission,
        });
    }
}

/// Retail DLL 0x101a51b2 / 0x101b2860 (V2): renders each active Cutting Laser as a persistent
/// `tfx_lasr.tga` beam spanning muzzle -> hit point plus an `lfhlaser.tga` impact flare.
#[allow(clippy::type_complexity)]
/// Compute live 3D transform for a Flare (`mflare1.sbx`) or Chaff (`a_chaf1.tga`) decoy
/// synced directly to `SimSession::decoys` (Wave 107A DLL integrators).
///
/// Retail DLL 0x101a2359..0x101a244e: chaff rises tightly as a canister (`vy >= 0`) and
/// blossoms into a broad radar-jamming cloud once descending (`vy < 0`).
fn decoy_visual_transform(
    decoy: &i82_sim::CountermeasureDecoy,
    cam_pos: Option<Vec3>,
    elapsed_secs: f32,
) -> Transform {
    if decoy.is_flare {
        let dir = decoy.velocity.normalize_or_zero();
        let rot = if dir.length_squared() > 1e-4 {
            Transform::from_translation(decoy.position)
                .looking_to(dir, Vec3::Y)
                .rotation
                * Quat::from_rotation_z(elapsed_secs * 6.0)
        } else {
            Quat::from_rotation_y(elapsed_secs * 4.0)
        };
        let pulse = 0.85 + 0.15 * (elapsed_secs * 18.0).sin().abs();
        Transform::from_translation(decoy.position)
            .with_rotation(rot)
            .with_scale(Vec3::splat(pulse))
    } else {
        let burst = if decoy.velocity.y < 0.0 {
            let age_after_peak = (10.0 - decoy.ttl).clamp(0.0, 10.0);
            (2.4 + age_after_peak * 0.22).min(4.2)
        } else {
            0.95
        };
        let mut tf = Transform::from_translation(decoy.position).with_scale(Vec3::splat(burst));
        if let Some(cp) = cam_pos {
            tf.look_at(cp, Vec3::Y);
        }
        tf
    }
}

/// Retail NO2 twin-exhaust 4.0 m flame-ribbon system (`i82sim.unpacked.dll`
/// `0x100599d0..0x10059f40` placement, `0x10184290..0x10185138` emitter & ribbons,
/// `0x10061245..0x100612d0` `Engine::IsNO2Active` toggle).
pub const NO2_JET_LENGTH_M: f32 = 4.0;
pub const NO2_FRAME_DT_SECS: f32 = 0.04;
pub const NO2_ANIM_DURATION_SECS: f32 = 0.64;
pub const NO2_SPAWN_INTERVAL_SECS: f32 = 0.025;

/// Compute the two retail local-space NO2 exhaust emitter positions for a vehicle
/// (`0x10059aa0..0x10059f3c`): interpolate 20% and 80% between `GNR1` and `GNR2`
/// under `H_WEAPONS`, lowered 0.20 m along local up, falling back to symmetric
/// rear tailpipes when a chassis lacks `GNR1`/`GNR2`.
pub fn no2_emitter_local_offsets(spec: &i82_sim::vehicle::VehiclePhysicsSpec) -> [Vec3; 2] {
    let find_gnr = |suffix: &str| -> Option<Vec3> {
        spec.weapon_hardpoints
            .iter()
            .find(|(name, _)| name == suffix || name.ends_with(&format!("_{suffix}")))
            .map(|(_, pos)| *pos)
    };
    if let (Some(p1), Some(p2)) = (find_gnr("gnr1"), find_gnr("gnr2")) {
        let delta = p2 - p1;
        let base = p1 - Vec3::Y * 0.20 + delta * 0.20;
        let second = base + delta * 0.60;
        return [base, second];
    }
    let tail_z = spec.bbox_min.z - 0.08;
    let exh_x = (spec.half_width * 0.42).clamp(0.28, 0.65);
    [
        Vec3::new(-exh_x, 0.34, tail_z),
        Vec3::new(exh_x, 0.34, tail_z),
    ]
}

#[derive(Debug, Clone)]
pub struct No2FlameRibbon {
    pub vehicle_id: u32,
    pub emitter_idx: u8,
    pub t0: f32,
    pub t1: f32,
    pub v0: f32,
    pub v1: f32,
    pub w0: f32,
    pub w1: f32,
    pub rad0: f32,
    pub rad1: f32,
    pub age: f32,
}

impl No2FlameRibbon {
    pub fn frame_index(&self) -> usize {
        ((self.age / NO2_FRAME_DT_SECS).floor() as usize).min(15)
    }

    fn step(&mut self, dt: f32, rng: &mut u32) -> bool {
        self.t1 += dt * self.v1;
        if self.t1 > 1.0 {
            return false;
        }
        self.t0 += dt * self.v0;
        if self.t0 > 1.0 {
            return false;
        }
        self.age += dt;
        if self.age >= NO2_ANIM_DURATION_SECS {
            return false;
        }
        // DLL 0x10183855..0x101838f6: rad = max(0.08, 3.0 * t^2 * (1.0 + 0.3 * jitter))
        let jitter = no2_rand_signed(rng);
        let scale = 1.0 + 0.3 * jitter;
        self.rad0 = (3.0 * self.t0 * self.t0 * scale).max(0.08);
        self.rad1 = (3.0 * self.t1 * self.t1 * scale).max(0.08);
        true
    }

    /// Build the exact 4 world-space quad vertices (`0x101839a0..0x10184239`) along
    /// the 4.0 m emitter spine `(origin, jet_dir)`.
    pub fn quad_vertices(&self, origin: Vec3, jet_dir: Vec3) -> [Vec3; 4] {
        let p0 = origin + jet_dir * (self.t0 * NO2_JET_LENGTH_M);
        let p1 = origin + jet_dir * (self.t1 * NO2_JET_LENGTH_M);
        let seg = (p1 - p0).normalize_or(jet_dir);
        let side = seg.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = Vec3::Y;
        let off0 = up * (self.rad0 * (1.0 - self.w0.abs())) + side * (self.rad0 * self.w0);
        let off1 = up * (self.rad1 * (1.0 - self.w1.abs())) + side * (self.rad1 * self.w1);
        [p0, p0 + off0, p1 + off1, p1]
    }
}

#[derive(Debug, Clone)]
struct No2EmitterClock {
    accum: f32,
    sign: f32,
}

impl Default for No2EmitterClock {
    fn default() -> Self {
        Self {
            accum: 0.0,
            sign: 1.0,
        }
    }
}

#[derive(Resource, Debug, Clone)]
pub struct No2FlameState {
    clocks: HashMap<(u32, u8), No2EmitterClock>,
    pub ribbons: Vec<No2FlameRibbon>,
    rng: u32,
    batch_arena_root: Option<Entity>,
    batch_meshes: Vec<Handle<Mesh>>,
    batch_entities: Vec<Entity>,
}

impl Default for No2FlameState {
    fn default() -> Self {
        Self {
            clocks: HashMap::new(),
            ribbons: Vec::new(),
            rng: 0x1982_4e4f,
            batch_arena_root: None,
            batch_meshes: Vec::new(),
            batch_entities: Vec::new(),
        }
    }
}

fn no2_rand_u16(state: &mut u32) -> u16 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*state >> 16) as u16
}

fn no2_rand_signed(state: &mut u32) -> f32 {
    (no2_rand_u16(state) as i16 as f32) / 33_000.0
}

impl No2FlameState {
    pub fn step_vehicles(&mut self, vehicles: &[VehicleState], dt: f32) {
        let clamped_dt = dt.clamp(0.0, 1.0);
        if clamped_dt <= 0.0 {
            return;
        }
        // Advance existing ribbons and drop expired or dead-vehicle ribbons.
        let mut rng = self.rng;
        self.ribbons.retain_mut(|r| {
            let alive = vehicles
                .iter()
                .any(|v| v.id == r.vehicle_id && !v.destroyed);
            alive && r.step(clamped_dt, &mut rng)
        });

        // Emit new ribbons at 40 Hz (0.025 s) per tailpipe while NO2 is active (0x10184b88).
        for v in vehicles {
            let active = v.no2_timer > 0.0 && !v.destroyed;
            for emitter_idx in 0u8..2u8 {
                let clock = self.clocks.entry((v.id, emitter_idx)).or_default();
                if !active {
                    clock.accum = 0.0;
                    continue;
                }
                clock.accum += clamped_dt;
                let mut spawned_this_step = 0usize;
                while clock.accum > 0.0 && spawned_this_step < 12 {
                    clock.accum -= NO2_SPAWN_INTERVAL_SECS;
                    spawned_this_step += 1;
                    let r1 = no2_rand_signed(&mut rng);
                    let r2 = ((no2_rand_u16(&mut rng) as f32) * 0.55 / 33_000.0).clamp(0.0, 1.0);
                    let sign = clock.sign;
                    clock.sign = -clock.sign;
                    let (t0, t1, v0, v1, w0, w1) = if r1 > 0.0 {
                        (
                            0.0,
                            0.1,
                            1.0 + 0.3 * r1,
                            1.1 + 0.4 * r1,
                            sign * 0.01,
                            sign * r2,
                        )
                    } else {
                        (
                            0.1,
                            0.0,
                            1.1 + 0.4 * r1,
                            1.0 + 0.3 * r1,
                            sign * r2,
                            sign * 0.01,
                        )
                    };
                    let mut ribbon = No2FlameRibbon {
                        vehicle_id: v.id,
                        emitter_idx,
                        t0,
                        t1,
                        v0,
                        v1,
                        w0,
                        w1,
                        rad0: 0.08,
                        rad1: 0.08,
                        age: 0.0,
                    };
                    let pre_dt = clock.accum.max(0.0);
                    if ribbon.step(pre_dt, &mut rng) {
                        self.ribbons.push(ribbon);
                    }
                }
            }
        }
        self.rng = rng;
        self.clocks
            .retain(|(vid, _), _| vehicles.iter().any(|v| v.id == *vid));
    }
}

#[derive(Component)]
pub struct No2FlameBatch;

pub fn sync_no2_flames_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    mut state: ResMut<No2FlameState>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut vis_q: Query<&mut Visibility, With<No2FlameBatch>>,
) {
    let (Some(sim_res), Some(vfx_a)) = (active_sim, vfx) else {
        return;
    };

    // Rebuild the 16 pooled frame-batch entities whenever the arena reloads.
    if state.batch_arena_root != Some(sim_res.arena_root) || state.batch_meshes.len() != 16 {
        state.batch_meshes.clear();
        state.batch_entities.clear();
        state.ribbons.clear();
        state.clocks.clear();
        state.batch_arena_root = Some(sim_res.arena_root);
        for frame in 0..16 {
            let mut mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            );
            // Seed one zero-area degenerate triangle so Bevy's mesh allocator does not warn
            // about empty meshes while NO2 is inactive.
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3]);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3]);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; 3]);
            mesh.insert_indices(Indices::U32(vec![0, 0, 0]));
            let mesh_h = meshes.add(mesh);
            let ent = commands
                .spawn((
                    No2FlameBatch,
                    Mesh3d(mesh_h.clone()),
                    MeshMaterial3d(vfx_a.grdfir_mats[frame].clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    ChildOf(sim_res.arena_root),
                ))
                .id();
            state.batch_meshes.push(mesh_h);
            state.batch_entities.push(ent);
        }
    }

    let dt = time.delta_secs().min(0.1);
    let sim = &sim_res.session;
    state.step_vehicles(&sim.vehicles, dt);

    // Precompute live emitter world origin + rearward jet direction per vehicle.
    let mut emitters: HashMap<u32, ([Vec3; 2], Vec3)> = HashMap::new();
    for v in &sim.vehicles {
        if v.destroyed {
            continue;
        }
        let local = no2_emitter_local_offsets(&v.spec);
        let p0 = v.position + v.rotation * local[0];
        let p1 = v.position + v.rotation * local[1];
        emitters.insert(v.id, ([p0, p1], -v.forward()));
    }

    let mut buckets_pos: [Vec<[f32; 3]>; 16] = std::array::from_fn(|_| Vec::new());
    let mut buckets_uv: [Vec<[f32; 2]>; 16] = std::array::from_fn(|_| Vec::new());
    let mut buckets_idx: [Vec<u32>; 16] = std::array::from_fn(|_| Vec::new());

    for r in &state.ribbons {
        let Some((origins, jet_dir)) = emitters.get(&r.vehicle_id) else {
            continue;
        };
        let origin = origins[(r.emitter_idx as usize).min(1)];
        let verts = r.quad_vertices(origin, *jet_dir);
        let f = r.frame_index();
        let base = buckets_pos[f].len() as u32;
        for v in verts {
            buckets_pos[f].push(v.to_array());
        }
        // DLL 0x10184074..0x101841f6: V=1 along spine (v0, v3), V=0 at flame tips (v1, v2)
        buckets_uv[f].extend_from_slice(&[[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
        buckets_idx[f].extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    // A flame thrower is the same effect, bent along its jet (0x10185450).
    for flame in sim.flame_ribbons() {
        let mut radius = |t: f32| {
            let jitter = no2_rand_signed(&mut state.rng);
            (3.0 * t * t * (1.0 + 0.3 * jitter)).max(0.08)
        };
        let [p0, p1] = flame.ends;
        let side = (p1 - p0)
            .normalize_or(Vec3::Z)
            .cross(Vec3::Y)
            .normalize_or(Vec3::X);
        let tip = |rad: f32, w: f32| (Vec3::Y * (1.0 - w.abs()) + side * w) * rad;
        let verts = [
            p0,
            p0 + tip(radius(flame.reach[0]), flame.lean[0]),
            p1 + tip(radius(flame.reach[1]), flame.lean[1]),
            p1,
        ];
        let f = ((flame.age / NO2_FRAME_DT_SECS) as usize).min(15);
        let base = buckets_pos[f].len() as u32;
        buckets_pos[f].extend(verts.map(|v| v.to_array()));
        buckets_uv[f].extend_from_slice(&[[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]);
        buckets_idx[f].extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    for frame in 0..16 {
        let has_quads = !buckets_idx[frame].is_empty();
        let want_vis = if has_quads {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if let Some(ent) = state.batch_entities.get(frame).copied()
            && let Ok(mut vis) = vis_q.get_mut(ent)
        {
            vis.set_if_neq(want_vis);
        }
        if has_quads && let Some(mut mesh) = meshes.get_mut(&state.batch_meshes[frame]) {
            let n = buckets_pos[frame].len();
            mesh.insert_attribute(
                Mesh::ATTRIBUTE_POSITION,
                std::mem::take(&mut buckets_pos[frame]),
            );
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, std::mem::take(&mut buckets_uv[frame]));
            mesh.insert_indices(Indices::U32(std::mem::take(&mut buckets_idx[frame])));
        }
    }
}

/// Keeps live 3D `mflare1.sbx` flare meshes and billowing `a_chaf1.tga` chaff bursts locked
/// to `SimSession::decoys` for their full DLL lifetimes.
#[allow(clippy::too_many_arguments)]
pub fn sync_decoy_visuals_system(
    mut commands: Commands,
    time: Res<Time>,
    sim_res: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    vfx_assets: Option<Res<VfxAssets>>,
    render_cfg: Option<Res<I82RenderConfig>>,
    mut vfx_cache: Option<ResMut<i82_render::model::SbxVfxPrototypeCache>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    cam_q: Query<&GlobalTransform, With<FlyCamera>>,
    mut decoy_q: Query<(Entity, &DecoyVisual, &mut Transform)>,
) {
    let (Some(sim_res), Some(vfx)) = (sim_res.as_deref(), vfx_assets.as_deref()) else {
        return;
    };
    let cam_pos = cam_q.iter().next().map(GlobalTransform::translation);
    let elapsed = time.elapsed_secs();
    let decoys = &sim_res.session.decoys;

    let mut matched: HashMap<(usize, bool), Entity> = HashMap::new();
    for (ent, dv, mut tf) in &mut decoy_q {
        if let Some(d) = decoys.get(dv.slot_index)
            && d.is_flare == dv.is_flare
        {
            *tf = decoy_visual_transform(d, cam_pos, elapsed);
            matched.insert((dv.slot_index, dv.is_flare), ent);
        } else {
            commands.entity(ent).despawn();
        }
    }

    let lit = render_cfg.is_some_and(|c| c.realism.dynamic_lights);
    let mut fallback_cache = i82_render::model::SbxVfxPrototypeCache::default();
    let cache = vfx_cache.as_deref_mut().unwrap_or(&mut fallback_cache);
    for (idx, d) in decoys.iter().enumerate() {
        if matched.contains_key(&(idx, d.is_flare)) {
            continue;
        }
        let tf = decoy_visual_transform(d, cam_pos, elapsed);
        if d.is_flare
            && let Some(ent) = cache.spawn(
                &mut commands,
                Some(sim_res.arena_root),
                tf,
                "mflare1.sbx",
                ModelLod::All,
                lit,
                vfs.provider.as_ref(),
                &mut meshes,
                &mut materials,
                &mut images,
            )
        {
            commands.entity(ent).insert(DecoyVisual {
                slot_index: idx,
                is_flare: true,
            });
            continue;
        }
        commands.spawn((
            DecoyVisual {
                slot_index: idx,
                is_flare: d.is_flare,
            },
            Mesh3d(vfx.billboard_mesh.clone()),
            MeshMaterial3d(if d.is_flare {
                vfx.flare_mat.clone()
            } else {
                vfx.chaff_mat.clone()
            }),
            tf,
            ChildOf(sim_res.arena_root),
        ));
    }
}

pub fn sync_laser_beams_system(
    mut commands: Commands,
    active_sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cam_q: Query<&GlobalTransform, With<FlyCamera>>,
    mut beam_q: Query<(Entity, &LaserBeamVisual, &mut Transform), Without<LaserImpactVisual>>,
    mut impact_q: Query<
        (Entity, &LaserImpactVisual, &mut Transform, &mut Visibility),
        Without<LaserBeamVisual>,
    >,
) {
    let (Some(sim_res), Some(vfx)) = (active_sim, vfx) else {
        return;
    };
    let beams = &sim_res.session.active_laser_beams;
    let cam_pos = cam_q.iter().next().map(|g| g.translation());

    let mut existing_beams: HashMap<usize, Entity> = HashMap::new();
    for (ent, bv, mut tf) in &mut beam_q {
        if let Some(b) = beams.get(bv.beam_index) {
            let diff = b.end_point - b.origin;
            let len = diff.length().max(0.2);
            tf.translation = (b.origin + b.end_point) * 0.5;
            tf.look_to(diff / len, Vec3::Y);
            tf.scale = Vec3::new(0.12, 0.12, len);
            existing_beams.insert(bv.beam_index, ent);
        } else {
            commands.entity(ent).despawn();
        }
    }
    let mut existing_impacts: HashMap<usize, Entity> = HashMap::new();
    for (ent, iv, mut tf, mut vis) in &mut impact_q {
        if let Some(b) = beams.get(iv.beam_index) {
            tf.translation = b.end_point;
            if let Some(cp) = cam_pos {
                let to_cam = (cp - b.end_point).normalize_or(Vec3::Z);
                tf.look_to(to_cam, Vec3::Y);
            }
            tf.scale = Vec3::splat(1.85);
            *vis = if b.hit_something {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            existing_impacts.insert(iv.beam_index, ent);
        } else {
            commands.entity(ent).despawn();
        }
    }

    for (beam_index, b) in beams.iter().enumerate() {
        if !existing_beams.contains_key(&beam_index) {
            let diff = b.end_point - b.origin;
            let len = diff.length().max(0.2);
            let mut tf = Transform::from_translation((b.origin + b.end_point) * 0.5);
            tf.look_to(diff / len, Vec3::Y);
            tf.scale = Vec3::new(0.12, 0.12, len);
            commands.spawn((
                LaserBeamVisual { beam_index },
                Mesh3d(vfx.unit_beam_mesh.clone()),
                MeshMaterial3d(vfx.laser_mat.clone()),
                tf,
                ChildOf(sim_res.arena_root),
            ));
        }
        if !existing_impacts.contains_key(&beam_index) {
            let mut tf = Transform::from_translation(b.end_point);
            if let Some(cp) = cam_pos {
                tf.look_to((cp - b.end_point).normalize_or(Vec3::Z), Vec3::Y);
            }
            tf.scale = Vec3::splat(1.85);
            commands.spawn((
                LaserImpactVisual { beam_index },
                Mesh3d(vfx.billboard_mesh.clone()),
                MeshMaterial3d(vfx.laser_flare_mat.clone()),
                tf,
                if b.hit_something {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                },
                ChildOf(sim_res.arena_root),
            ));
        }
    }
}

/// 0x1019f230: a round's model flies along its own +Z. The streak of a bullet starts at the gun
/// and reaches forward from there.
fn flight_pose(p: &i82_sim::weapons::Projectile) -> Transform {
    Transform::from_translation(p.position).looking_to(-p.velocity.normalize_or(Vec3::Z), Vec3::Y)
}

/// 0x100d6258: the world loader deletes the bases unless the trout are in play.
pub fn show_trout_bases_system(
    sim: Option<Res<ActiveSim>>,
    mut bases: Query<(&i82_render::TroutBaseVisual, &mut Visibility)>,
) {
    let Some(sim) = sim else { return };
    let playing = sim.session.mode_runtime.mode == GameMode::CaptureTheTrout;
    for (base, mut visibility) in &mut bases {
        visibility.set_if_neq(if playing && base.team <= 2 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_sim_visuals_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    vfx: Option<Res<VfxAssets>>,
    mut veh_q: Query<
        (
            Entity,
            &mut Transform,
            &mut Visibility,
            &mut SimVehicleVisual,
        ),
        (
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut wheel_q: Query<
        (Entity, &ChildOf, &VehicleWheel, &mut Transform),
        (
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut trout_q: Query<
        (&TroutVisual, &mut Transform, &mut Visibility),
        (
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut potato_q: Query<
        (&mut Transform, &mut Visibility),
        (
            With<HotPotatoVisual>,
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
        ),
    >,
    mut ped_q: Query<
        (&mut Transform, &mut Visibility),
        (
            With<PedestrianVisual>,
            Without<SimVehicleVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut proj_q: Query<
        (Entity, &ProjectileVisual, &mut Transform),
        (
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<HazardVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut haz_q: Query<
        (Entity, &HazardVisual, &mut Transform),
        (
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<ExplosionFlash>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    mut exp_q: Query<
        (Entity, &mut ExplosionFlash, &mut Transform),
        (
            Without<SimVehicleVisual>,
            Without<PedestrianVisual>,
            Without<ProjectileVisual>,
            Without<HazardVisual>,
            Without<VehicleWheel>,
            Without<TroutVisual>,
            Without<HotPotatoVisual>,
        ),
    >,
    (
        cam_q,
        render_cfg,
        mut vfx_cache,
        mut meshes,
        mut materials,
        mut images,
        mut died_at,
        mut invisible,
    ): (
        Query<&GlobalTransform, With<FlyCamera>>,
        Option<Res<I82RenderConfig>>,
        Option<ResMut<i82_render::model::SbxVfxPrototypeCache>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<Image>>,
        Local<HashMap<u32, wrecks::Wreck>>,
        Local<HashMap<u32, f32>>,
    ),
) {
    let Some(mut sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    // A death from the last game must not leave a wreck in this one, whose clock started again.
    died_at.retain(|_, wreck| wreck.died <= sim.sim_time);

    let mut own_wreck = None;
    let own_car = sim.player_vehicle_index().map(|i| sim.vehicles[i].id);
    let inside =
        sim_res.cam_mode == CameraMode::Interior && sim.player_control != ControlMode::OnFoot;
    let mut respawn_mesh: Vec<(Entity, usize, bool)> = Vec::new();
    let mut veh_entity_map: HashMap<Entity, (f32, f32, [f32; 4], [bool; 4])> = HashMap::new();
    let mut seen_vids: HashMap<u32, Entity> = HashMap::new();
    for (entity, mut tf, mut visibility, mut vis) in &mut veh_q {
        if let Some((vi, v)) = sim
            .vehicles
            .iter()
            .enumerate()
            .find(|(_, v)| v.id == vis.vehicle_id)
        {
            if vis.rendered_destroyed && !v.destroyed {
                // Leave the wreck where it lies; the car gets a new model below.
                respawn_mesh.push((entity, vi, false));
                seen_vids.insert(v.id, entity);
                continue;
            }
            // The dashboard hangs on the car, so it stays for the one who sits inside.
            let gone = v.regen_glow_alone() && !(inside && v.is_player);
            visibility.set_if_neq(if v.mission_hidden || gone {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
            let (interp_pos, interp_rot) =
                sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
            *tf = if v.destroyed {
                let floor = |at| wrecks::floor(sim, at);
                match died_at.get_mut(&v.id) {
                    Some(wreck) => wreck.place(sim.sim_time, floor),
                    None => wrecks::lying(interp_pos, interp_rot, floor(interp_pos)),
                }
            } else {
                Transform::from_translation(interp_pos).with_rotation(interp_rot)
            };
            if v.destroyed && Some(v.id) == own_car {
                own_wreck = Some(tf.translation);
            }
            veh_entity_map.insert(
                entity,
                (v.wheel_spin, v.steer_angle, v.wheel_travel, v.wheel_blown),
            );
            seen_vids.insert(v.id, entity);
            // Two drivers swapped cars that may look the same: the dents belong to the car.
            let swapped = vis.body.is_some_and(|body| body != v.body_id());
            if vis.body.is_none() {
                vis.body = Some(v.body_id());
            }
            let wsig = weapon_signature(&visible_weapons(sim, vi));
            let paint_now_ready = !vis.paint_loaded
                && paint_override_ready_in_vfs(
                    v.spec.paint_override.as_deref(),
                    vfs.provider.as_ref(),
                );
            let needs_player_cockpit = !v.destroyed
                && matches!(sim.player_control, ControlMode::InVehicle(pid) if pid == v.id)
                && !vis.has_cockpit;
            if vis.rendered_destroyed != v.destroyed
                || !vis.vdf_file.eq_ignore_ascii_case(&v.spec.vdf_file)
                || !vis.cdf_file.eq_ignore_ascii_case(&v.spec.cdf_file)
                || vis.paint_override != v.spec.paint_override
                || paint_now_ready
                || vis.weapon_sig != wsig
                || needs_player_cockpit
                || swapped
            {
                let just_exploded = !vis.rendered_destroyed
                    && v.destroyed
                    && !sim_res.old_ruins.holds_car(v.id, sim.sim_time);
                respawn_mesh.push((entity, vi, just_exploded));
            }
        } else {
            commands.entity(entity).despawn();
        }
    }

    let mut no_model: Vec<usize> = Vec::new();
    let missing_vids: Vec<usize> = sim
        .vehicles
        .iter()
        .enumerate()
        .filter(|(_, v)| !seen_vids.contains_key(&v.id))
        .map(|(i, _)| i)
        .collect();
    if !missing_vids.is_empty() || !respawn_mesh.is_empty() {
        let mut textures = render_cfg
            .as_deref()
            .map(|cfg| TextureCache::for_arena(cfg, sim.world.weather))
            .unwrap_or_default();
        for (entity, vi, just_exploded) in respawn_mesh {
            let v = &sim.vehicles[vi];
            if !v.destroyed
                && let Some(died) = died_at.remove(&v.id)
            {
                let dead_for = sim.sim_time - died.died;
                wrecks::leave_wreck(&mut commands, entity, v.id, died, dead_for);
            } else {
                if just_exploded {
                    died_at.insert(v.id, wrecks::Wreck::new(sim.sim_time, v));
                    let car = Transform::from_translation(v.position).with_rotation(v.rotation);
                    let floor = sim.world.sample_ground(v.position).height;
                    for (we, parent, wheel, wtf) in &wheel_q {
                        if parent.parent() == entity {
                            wrecks::throw_wheel(
                                &mut commands,
                                sim_res.arena_root,
                                (we, wheel, wtf),
                                (car, v.velocity, v.id),
                                floor,
                            );
                        }
                    }
                    wrecks::throw_weapons(
                        &mut commands,
                        entity,
                        sim_res.arena_root,
                        (car, v.id),
                        floor,
                    );
                }
                commands.entity(entity).despawn();
            }
            if just_exploded
                && let Ok(cdf_bytes) = vfs.provider.read_bytes(&v.spec.cdf_file)
                && let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes))
                && let Ok(chunks) = spawn_vehicle_chunks(
                    &mut commands,
                    sim_res.arena_root,
                    Transform::from_translation(v.position).with_rotation(v.rotation),
                    &cdf,
                    v.spec.paint_override.as_deref(),
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                let floor_y = sim.world.sample_ground(v.position).height;
                for (ci, (cent, cpos)) in chunks.into_iter().enumerate() {
                    let a = (ci as f32) * 1.37 + v.id as f32;
                    let roll = (v.id.wrapping_mul(31) ^ (ci as u32 + 1).wrapping_mul(7919))
                        .wrapping_mul(1_664_525);
                    let scatter = |shift: u32| ((roll >> shift) & 0xff) as f32 / 127.5 - 1.0;
                    // 0x1006934d: the panel's place on the car, whichever way the car points.
                    let radial = (v.rotation.conjugate() * (cpos - v.position))
                        .normalize_or(Vec3::new(a.cos(), 0.6, a.sin()));
                    // Retail 0x1006923b..0x10069453: 10s lifetime, full parent velocity,
                    // ~5 m/s radial direction + upward scatter up to 15 m/s + spin up to 2π rad/s.
                    commands.entity(cent).insert(FlyingDebris {
                        velocity: v.velocity
                            + radial * 5.0
                            + Vec3::new(
                                scatter(0) * 4.0,
                                scatter(8).abs() * 15.0,
                                scatter(16) * 4.0,
                            ),
                        angular_velocity: Vec3::new(
                            a.cos() * std::f32::consts::TAU,
                            scatter(20) * std::f32::consts::TAU,
                            a.sin() * std::f32::consts::TAU,
                        ),
                        age: 0.0,
                        max_age: 10.0,
                        floor_y,
                        emit_fire_smoke: true,
                        smoke_only: false,
                        travel_accum: 1.5,
                    });
                }
            }
            let wlist = visible_weapons(sim, vi);
            let is_player_veh =
                matches!(sim.player_control, ControlMode::InVehicle(pid) if pid == v.id);
            let model = spawn_sim_vehicle_mesh(
                &mut commands,
                sim_res.arena_root,
                v.id,
                &v.spec.vdf_file,
                &v.spec.name,
                Some(&v.spec.cdf_file),
                v.spec.paint_override.as_deref(),
                &wlist,
                is_player_veh,
                v.position,
                v.rotation,
                v.destroyed,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if model.is_none() {
                no_model.push(vi);
            }
        }
        for vi in missing_vids {
            let v = &sim.vehicles[vi];
            let wlist = visible_weapons(sim, vi);
            let is_player_veh =
                matches!(sim.player_control, ControlMode::InVehicle(pid) if pid == v.id);
            let model = spawn_sim_vehicle_mesh(
                &mut commands,
                sim_res.arena_root,
                v.id,
                &v.spec.vdf_file,
                &v.spec.name,
                Some(&v.spec.cdf_file),
                v.spec.paint_override.as_deref(),
                &wlist,
                is_player_veh,
                v.position,
                v.rotation,
                v.destroyed,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if model.is_none() {
                no_model.push(vi);
            }
        }
    }
    // In the browser a file may still be on its way, so wait before complaining, and do it once.
    let now = sim.sim_time;
    let mut complaints = Vec::new();
    invisible
        .retain(|id, since| now >= *since && no_model.iter().any(|&vi| sim.vehicles[vi].id == *id));
    for &vi in &no_model {
        let v = &sim.vehicles[vi];
        let since = invisible.entry(v.id).or_insert(now);
        if since.is_finite() && now - *since > 10. {
            *since = f32::NEG_INFINITY;
            error!("No model for {}: {}", v.spec.name, v.spec.vdf_file);
            complaints.push(format!("{}: its model could not be loaded.", v.spec.name));
        }
    }

    for (_, parent, wheel, mut wtf) in &mut wheel_q {
        if let Some(&(spin, steer, travel, blown)) = veh_entity_map.get(&parent.parent()) {
            let wi = wheel.wheel_index.min(3);
            let steer_q = if wheel.is_front {
                Quat::from_rotation_y(-steer)
            } else {
                Quat::IDENTITY
            };
            let spin_q = Quat::from_rotation_x(spin);
            let wobble_q = if blown[wi] {
                Quat::from_rotation_z((spin * 2.0).sin() * 0.14)
            } else {
                Quat::IDENTITY
            };
            wtf.rotation = steer_q * wobble_q * spin_q * wheel.base_rotation;
            let dy = travel[wi] - if blown[wi] { 0.14 } else { 0.0 };
            wtf.translation = wheel.base_pos + Vec3::Y * dy;
            wtf.scale = if blown[wi] {
                Vec3::new(0.88, 0.68, 0.68)
            } else {
                Vec3::ONE
            };
        }
    }

    for (tv, mut tf, mut vis) in &mut trout_q {
        if let Some(trout) = sim.mode_runtime.trouts.iter().find(|t| t.team == tv.team)
            && (trout.at_home || trout.carrier_vehicle_id.is_some())
        {
            // One fish per team, on its base or on the car that took it (0x10078399).
            vis.set_if_neq(Visibility::Inherited);
            tf.translation = trout.position;
            tf.rotation = Quat::from_rotation_y(sim.sim_time * 2.2);
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }

    if let Ok((mut tf, mut vis)) = potato_q.single_mut() {
        if let Some(potato) = &sim.mode_runtime.potato
            && potato.carrier_vehicle_id.is_some()
        {
            vis.set_if_neq(Visibility::Inherited);
            tf.translation = potato.position;
            tf.rotation = Quat::from_rotation_y(potato.spin_angle);
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }

    if let Ok((mut ptf, mut pvis)) = ped_q.single_mut() {
        let collapsing = sim.pedestrian.anim_state == i82_sim::PedAnimState::Collapse;
        let fp_ped = sim.player_control == ControlMode::OnFoot
            && !collapsing
            && !match_end_view_active(sim)
            && !sim_res.seen_from_outside()
            && matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood);
        // With the back to a wall the camera comes to rest inside the body.
        let inside = cam_q
            .iter()
            .any(|eye| too_close_to_see(eye.translation(), sim.pedestrian.position));
        if sim.player_control == ControlMode::OnFoot && !fp_ped && inside {
            pvis.set_if_neq(Visibility::Hidden);
        } else if sim.player_control == ControlMode::OnFoot && !fp_ped {
            pvis.set_if_neq(Visibility::Inherited);
            let (ppos, pyaw) = sim_res.interpolated_pedestrian_pose();
            ptf.translation = ppos;
            let turn = match sim.pedestrian.anim_state {
                i82_sim::PedAnimState::Punch => punch_turn(sim.pedestrian.anim_time),
                _ => 0.,
            };
            ptf.rotation = Quat::from_rotation_y(pyaw + turn);
            if collapsing {
                // A body on a hillside lies along the slope, not inside it.
                let up = sim.world.sample_ground(ppos).normal;
                ptf.rotation = Quat::from_rotation_arc(Vec3::Y, up) * ptf.rotation;
            }
        } else {
            pvis.set_if_neq(Visibility::Hidden);
        }
    }

    if let Some(vfx) = vfx {
        let lit = render_cfg
            .as_deref()
            .is_some_and(|c| c.realism.dynamic_lights);
        let mut fallback_cache = i82_render::model::SbxVfxPrototypeCache::default();
        let cache = vfx_cache.as_deref_mut().unwrap_or(&mut fallback_cache);
        let mut existing_proj: HashMap<u64, Entity> = HashMap::new();
        for (e, pv, mut tf) in &mut proj_q {
            if let Some(p) = sim.projectiles.iter().find(|p| p.id == pv.projectile_id) {
                *tf = flight_pose(p);
                existing_proj.insert(pv.projectile_id, e);
            } else {
                commands.entity(e).despawn();
            }
        }
        for p in &sim.projectiles {
            // Flames are ribbons (`sync_no2_flames_system`), paint is puffs (`puffs`), and the
            // L.A.R.S. beam stands still (`strikes`).
            if existing_proj.contains_key(&p.id)
                || matches!(
                    p.class,
                    WeaponClass::Flame | WeaponClass::DropperPaint | WeaponClass::OrbitalUplink
                )
            {
                continue;
            }
            let mut tf = flight_pose(p);
            let sbx_name = match p.class {
                WeaponClass::Rocket => Some("mrlfirit.sbx"),
                // Retail DLL (`i82sim.unpacked.dll` string table): in-flight IR & Radar
                // missiles use `missile1.sbx` (Body + Fins_Tail + Fins_Head + mrckflam.tga);
                // `grlirmis.wdf`/`grradmis.wdf` mount `gmaim9.sbx`/`gmdrrdr.sbx` on the hull.
                WeaponClass::IrMissile
                | WeaponClass::RadarMissile
                | WeaponClass::BouncingMissile => Some("missile1.sbx"),
                WeaponClass::Mortar => Some("mmortar1.sbx"),
                // Retail Weapon Class 3 (`0x1019ebc0`): Homekeeper Cannon fires 3D `a_can1.sbx` shell.
                WeaponClass::Cannon => Some("a_can1.sbx"),
                WeaponClass::Slug => Some("mbullet3.sbx"),
                WeaponClass::KarpoonChip
                | WeaponClass::KarpoonHavik
                | WeaponClass::KarpoonMagma => Some("mhakarpo.sbx"),
                _ => None,
            };
            let mut spawned_sbx = false;
            if let Some(name) = sbx_name
                && let Some(ent) = cache
                    .spawn(
                        &mut commands,
                        Some(sim_res.arena_root),
                        tf,
                        name,
                        ModelLod::All,
                        lit,
                        vfs.provider.as_ref(),
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                    .or_else(|| {
                        cache.spawn(
                            &mut commands,
                            Some(sim_res.arena_root),
                            tf,
                            "missile1.sbx",
                            ModelLod::All,
                            lit,
                            vfs.provider.as_ref(),
                            &mut meshes,
                            &mut materials,
                            &mut images,
                        )
                    })
            {
                commands.entity(ent).insert(ProjectileVisual {
                    projectile_id: p.id,
                });
                spawned_sbx = true;
            }
            if !spawned_sbx {
                let (mesh, mat) = match p.class {
                    WeaponClass::Rocket
                    | WeaponClass::BouncingMissile
                    | WeaponClass::IrMissile
                    | WeaponClass::RadarMissile
                    | WeaponClass::Mortar => (vfx.rocket_mesh.clone(), vfx.rocket_mat.clone()),
                    WeaponClass::Laser => (vfx.laser_beam_mesh.clone(), vfx.laser_mat.clone()),
                    WeaponClass::AcidThrower => {
                        tf.scale = Vec3::splat(1.15);
                        (vfx.billboard_mesh.clone(), vfx.acid_spray_mat.clone())
                    }
                    _ => (vfx.slug_mesh.clone(), vfx.slug_mat.clone()),
                };
                commands.spawn((
                    ProjectileVisual {
                        projectile_id: p.id,
                    },
                    Mesh3d(mesh),
                    MeshMaterial3d(mat),
                    tf,
                    ChildOf(sim_res.arena_root),
                ));
            }
        }

        let mut existing_haz: HashMap<u64, Entity> = HashMap::new();
        for (e, hv, mut tf) in &mut haz_q {
            if let Some(h) = sim.hazards.iter().find(|h| h.id == hv.hazard_id) {
                tf.translation = h.position + Vec3::Y * 0.08;
                existing_haz.insert(hv.hazard_id, e);
            } else {
                commands.entity(e).despawn();
            }
        }
        for h in &sim.hazards {
            // Trails are drawn by `sync_ground_strips_system`.
            if h.kind != HazardKind::ProximityMine || existing_haz.contains_key(&h.id) {
                continue;
            }
            if h.kind == HazardKind::ProximityMine
                && let Some(ent) = cache.spawn(
                    &mut commands,
                    Some(sim_res.arena_root),
                    // A map mine is bigger: it has to be seen from a moving car.
                    Transform::from_translation(h.position + Vec3::Y * 0.14).with_scale(
                        Vec3::splat(match h.owner_vehicle_id {
                            i82_sim::weapons::LAND_MINE_OWNER => 2.5,
                            _ => 1.0,
                        }),
                    ),
                    "mdmine.sbx",
                    ModelLod::Lod1,
                    lit,
                    vfs.provider.as_ref(),
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                commands
                    .entity(ent)
                    .insert(HazardVisual { hazard_id: h.id });
                continue;
            }
            commands.spawn((
                HazardVisual { hazard_id: h.id },
                Mesh3d(vfx.decal_mesh.clone()),
                MeshMaterial3d(vfx.mine_mat.clone()),
                Transform::from_translation(h.position + Vec3::Y * 0.08)
                    .with_scale(Vec3::splat(0.75)),
                ChildOf(sim_res.arena_root),
            ));
        }
    }

    let dt = time.delta_secs();
    for (e, mut exp, mut tf) in &mut exp_q {
        exp.age += dt;
        if exp.age >= exp.max_age {
            commands.entity(e).despawn();
        } else {
            // 0x1018c370 shows the flash in the size it was made.
            let t = exp.age / exp.max_age;
            tf.scale = Vec3::splat(0.7 + 0.3 * t);
        }
    }
    sim_res.own_wreck = own_wreck;
    for line in complaints {
        sim_res.session.push_alert_feed(line);
    }
}

#[derive(Default)]
pub struct CockpitPanelSpriteCache {
    loaded: bool,
    weapons_base: Vec<u8>,
    radar_base: Vec<u8>,
    windshield_base: Vec<u8>,
    windshield_splat: Vec<u8>,
    weapon_icons: HashMap<u8, (Vec<u8>, usize, usize)>,
    special_icons: HashMap<u8, (Vec<u8>, usize, usize)>,
}

impl CockpitPanelSpriteCache {
    fn ensure_loaded(&mut self, vfs: &dyn VfsProvider) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        if let Ok(b) = vfs.read_bytes("zsoctwea.bmp")
            && let Ok(d) = decode_bmp(&b)
            && d.width == 128
            && d.height == 128
        {
            self.weapons_base = d.rgba8;
        }
        if let Ok(b) = vfs.read_bytes("zr8dt001.tga")
            && let Ok(d) = decode_tga(&b)
            && d.width == 64
            && d.height == 64
        {
            self.radar_base = d.rgba8;
        }
        if let Ok(b) = vfs.read_bytes("vp_wndsh.tga")
            && let Ok(d) = decode_tga(&b)
            && d.width == 64
            && d.height == 64
        {
            self.windshield_base = d.rgba8;
        }
        if let Ok(b) = vfs.read_bytes("splat1.tga")
            && let Ok(d) = decode_tga(&b)
            && d.width == 16
            && d.height == 16
        {
            self.windshield_splat = d.rgba8;
        }
        let crop_bmp = |rgba: &[u8], sw: usize, sh: usize, rect: [usize; 4]| -> Vec<u8> {
            let [x0, y0, cw, ch] = rect;
            let mut out = vec![0u8; cw * ch * 4];
            for y in 0..ch {
                let sy = y0 + y;
                if sy >= sh {
                    break;
                }
                for x in 0..cw {
                    let sx = x0 + x;
                    if sx >= sw {
                        break;
                    }
                    let si = (sy * sw + sx) * 4;
                    let di = (y * cw + x) * 4;
                    let r = rgba[si];
                    let g = rgba[si + 1];
                    let b = rgba[si + 2];
                    let is_key = (r < 12 && g < 12 && b < 12) || (r > 240 && g < 16 && b > 240);
                    out[di] = r;
                    out[di + 1] = g;
                    out[di + 2] = b;
                    out[di + 3] = if is_key { 0 } else { 255 };
                }
            }
            out
        };
        if let Ok(b1) = vfs.read_bytes("wpnicon1.bmp")
            && let Ok(d1) = decode_bmp(&b1)
        {
            for slot in 0..16u8 {
                let x0 = ((slot / 8) as usize) * 64;
                let y0 = ((slot % 8) as usize) * 16;
                self.weapon_icons.insert(
                    slot,
                    (
                        crop_bmp(
                            &d1.rgba8,
                            d1.width as usize,
                            d1.height as usize,
                            [x0, y0, 64, 16],
                        ),
                        64,
                        16,
                    ),
                );
            }
        }
        if let Ok(b2) = vfs.read_bytes("wpnicon2.bmp")
            && let Ok(d2) = decode_bmp(&b2)
        {
            for slot in 16..=26u8 {
                let local = slot - 16;
                let x0 = ((local / 8) as usize) * 64;
                let y0 = ((local % 8) as usize) * 16;
                self.weapon_icons.insert(
                    slot,
                    (
                        crop_bmp(
                            &d2.rgba8,
                            d2.width as usize,
                            d2.height as usize,
                            [x0, y0, 64, 16],
                        ),
                        64,
                        16,
                    ),
                );
            }
        }
        if let Ok(bs) = vfs.read_bytes("shldicon.bmp")
            && let Ok(ds) = decode_bmp(&bs)
        {
            for idx in 0..5u8 {
                let y0 = (idx as usize) * 25;
                self.special_icons.insert(
                    idx,
                    (
                        crop_bmp(
                            &ds.rgba8,
                            ds.width as usize,
                            ds.height as usize,
                            [64, y0, 64, 24],
                        ),
                        64,
                        24,
                    ),
                );
            }
        }
    }
}

fn cockpit_special_icon_key(class: WeaponClass) -> u8 {
    // Exact shldicon.bmp right-column row order (top to bottom): SuCCLeR, Chaff, Flare, Fire-X, N2O
    match class {
        WeaponClass::SpecialSuccler => 0,
        WeaponClass::SpecialChaff => 1,
        WeaponClass::SpecialFlare => 2,
        WeaponClass::SpecialExtinguisher => 3,
        WeaponClass::SpecialNo2 => 4,
        _ => 4,
    }
}

/// Compute horizontal turn direction (`-1` left, `+1` right, `0` centered ahead)
/// for the `cvpitdef.sbx` `G_ARROW` (`pvpgarrw.bmp`) cockpit dashboard indicator.
pub fn cockpit_arrow_direction(
    player_pos: Vec3,
    player_right: Vec3,
    player_forward: Vec3,
    target_pos: Vec3,
) -> i8 {
    let delta = Vec3::new(
        target_pos.x - player_pos.x,
        0.0,
        target_pos.z - player_pos.z,
    );
    let dist = delta.length();
    if dist < 1.0 {
        return 0;
    }
    let dir = delta / dist;
    let right_dot = dir.dot(Vec3::new(player_right.x, 0.0, player_right.z).normalize_or(Vec3::X));
    let fwd_dot = dir.dot(Vec3::new(player_forward.x, 0.0, player_forward.z).normalize_or(Vec3::Z));
    // Centered within ±8.6° directly ahead -> hide arrow; behind or off-axis -> point toward shorter turn.
    if fwd_dot > 0.0 && right_dot.abs() < 0.15 {
        0
    } else if right_dot >= 0.0 {
        1
    } else {
        -1
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn sync_cockpit_lamps_system(
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Option<Res<ActiveVfs>>,
    mut cache: Local<CockpitPanelSpriteCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut lamp_q: Query<
        (
            &i82_render::VehicleCockpitLamp,
            &MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        (
            Without<i82_render::VehicleCockpitReadout>,
            Without<i82_render::VehicleCockpitGauge>,
            Without<i82_render::VehicleCockpitArrow>,
        ),
    >,
    mut gauge_q: Query<
        (
            &mut i82_render::VehicleCockpitGauge,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        (
            Without<i82_render::VehicleCockpitLamp>,
            Without<i82_render::VehicleCockpitArrow>,
        ),
    >,
    mut arrow_q: Query<
        (
            &i82_render::VehicleCockpitArrow,
            &MeshMaterial3d<StandardMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        (
            Without<i82_render::VehicleCockpitLamp>,
            Without<i82_render::VehicleCockpitGauge>,
        ),
    >,
    mut readout_q: Query<
        (
            &i82_render::VehicleCockpitReadout,
            &mut MeshMaterial3d<StandardMaterial>,
            &mut Transform,
            &mut Visibility,
        ),
        (
            Without<i82_render::VehicleCockpitLamp>,
            Without<i82_render::VehicleCockpitGauge>,
            Without<i82_render::VehicleCockpitArrow>,
        ),
    >,
    mut wpn_panel_q: Query<&mut i82_render::VehicleCockpitWeaponPanel>,
    rdr_panel_q: Query<&i82_render::VehicleCockpitRadarPanel>,
    mut wnd_panel_q: Query<&mut i82_render::VehicleCockpitWindshield>,
    render_cfg: Res<I82RenderConfig>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let in_cockpit = sim_res.cam_mode == CameraMode::Interior
        && sim.player_control != ControlMode::OnFoot
        && !match_end_view_active(sim);
    let pv = sim.vehicles.iter().find(|v| v.is_player && !v.destroyed);
    let t = time.elapsed_secs();
    let damage = sim.damage_lamps();
    let seeker = sim.seeker_lamps();

    for (lamp, mat_handle, mut vis) in &mut lamp_q {
        if !in_cockpit {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let Some(v) = pv.filter(|v| v.is_active()) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let lit = match lamp.kind {
            i82_render::CockpitLampKind::Acid => {
                v.threats.acid_timer > 0.0 || v.threats.oil_slick_timer > 0.0
            }
            i82_render::CockpitLampKind::Fire => v.threats.fire_timer > 0.0,
            i82_render::CockpitLampKind::Heat => v.threats.ir_lock && seeker[1],
            i82_render::CockpitLampKind::Radar => v.threats.radar_lock && seeker[0],
            i82_render::CockpitLampKind::Transmission => damage[0],
            i82_render::CockpitLampKind::Engine => damage[1],
            i82_render::CockpitLampKind::Suspension => damage[2],
            i82_render::CockpitLampKind::Brake => damage[3],
        };
        // Preview shots of this cockpit show idle damage lamps dark red and idle threat lamps
        // dark yellow. The pictures are grey, the colour comes from here (0x101417e1).
        vis.set_if_neq(Visibility::Inherited);
        use i82_render::CockpitLampKind as Lamp;
        // Orange behind the matching shield. The film tone of the newer looks would turn
        // the original's shade into the red of a missile on its way.
        let toned = render_cfg.enhanced_lighting || render_cfg.hardware_raytracing;
        let orange = if toned { 0.52 } else { 0.251 };
        let locking = |shielded| Color::srgb(1.0, if shielded { orange } else { 1.0 }, 0.0);
        let color = match lamp.kind {
            Lamp::Heat if lit && v.threats.warnings[1] < 2 => locking(v.spec.shields.heat_shield),
            Lamp::Radar if lit && v.threats.warnings[0] < 2 => locking(v.spec.shields.radar_shield),
            _ if lit => Color::srgb(1.0, 0.0, 0.0),
            Lamp::Acid | Lamp::Fire | Lamp::Heat | Lamp::Radar => Color::srgb(0.5, 0.45, 0.0),
            _ => Color::srgb(0.55, 0.0, 0.03),
        };
        if materials
            .get(&mat_handle.0)
            .is_some_and(|m| !m.unlit || m.base_color != color)
            && let Some(mut mat) = materials.get_mut(&mat_handle.0)
        {
            mat.unlit = true;
            mat.base_color = color;
        }
    }

    for (readout, mut mat, mut tf, mut vis) in &mut readout_q {
        let Some(v) = pv.filter(|_| in_cockpit) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (value, place) = match readout.kind {
            i82_render::CockpitReadoutKind::Mph(p) => (v.shown_mph(), p),
            i82_render::CockpitReadoutKind::Rpm(p) => ((v.rpm.round() / 100.0).floor(), p),
            i82_render::CockpitReadoutKind::Internal => {
                let total = (v.spec.max_internal + v.spec.max_armor).max(1.0);
                let share = (v.internal / total).clamp(0.0, 1.0);
                if share > 0.0 {
                    vis.set_if_neq(Visibility::Inherited);
                    let x =
                        i82_render::COCKPIT_BAR_LEFT - i82_render::COCKPIT_BAR_WIDTH * share * 0.5;
                    if tf.scale.x != share {
                        tf.scale.x = share;
                        tf.translation.x = x;
                    }
                } else {
                    vis.set_if_neq(Visibility::Hidden);
                }
                continue;
            }
        };
        let shown = value.abs().round() as u32 / 10_u32.pow(place);
        if shown == 0 && place > 0 {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        vis.set_if_neq(Visibility::Inherited);
        if let Some(digit) = readout.digits.get((shown % 10) as usize)
            && mat.0 != *digit
        {
            mat.0 = digit.clone();
        }
    }

    // K2 & K4: animate cockpit damage bar (G_dammeter) and 8-segment speed/tach meters
    for (mut gauge, mesh_handle, mat_handle, mut vis) in &mut gauge_q {
        if !in_cockpit {
            continue;
        }
        let Some(v) = pv else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (quant, q_frac) = match gauge.kind {
            i82_render::CockpitGaugeKind::Damage => {
                let total = (v.spec.max_internal + v.spec.max_armor).max(1.0);
                let f = ((v.internal + v.armor) / total).clamp(0.0, 1.0);
                let q = (f * 100.0).round() as i16;
                (q, q as f32 / 100.0)
            }
            i82_render::CockpitGaugeKind::Speed => {
                let mph = v.shown_mph();
                let f = (mph / 160.0).clamp(0.0, 1.0);
                let q = (f * 8.0).round() as i16;
                (q, q as f32 / 8.0)
            }
            i82_render::CockpitGaugeKind::Tachometer => {
                let f = (v.rpm / 6500.0).clamp(0.0, 1.0);
                let q = (f * 8.0).round() as i16;
                (q, q as f32 / 8.0)
            }
        };
        vis.set_if_neq(if quant <= 0 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        if quant != gauge.last_quant {
            gauge.last_quant = quant;
            if let Some(mut mesh) = meshes.get_mut(&mesh_handle.0) {
                update_cockpit_gauge_mesh(&mut mesh, gauge.x_left, gauge.x_right, q_frac);
            }
            if gauge.kind == i82_render::CockpitGaugeKind::Damage
                && let Some(mut mat) = materials.get_mut(&mat_handle.0)
            {
                mat.base_color = Color::srgb(0.18, 0.92, 0.25);
            }
        }
    }

    // H1: live 3D cockpit overhead G_weapons & G_Radar compositing in Interior view
    if in_cockpit && let Some(vfs) = vfs {
        cache.ensure_loaded(vfs.provider.as_ref());
        let snap = sim.hud_snapshot();

        if !wpn_panel_q.is_empty() {
            let linked_mask = i82_sim::weapons::linked_weapon_mask(
                &snap.weapons,
                snap.selected_weapon,
                snap.weapons_grouped,
            );
            let mut sig: u64 = (snap.selected_weapon as u64)
                | ((snap.selected_special as u64) << 8)
                | ((linked_mask as u64) << 16);
            let mut w_rows: Vec<(u8, bool, f32)> = Vec::new();
            for (idx, w) in snap.weapons.iter().take(6).enumerate() {
                let k = retail_weapon_icon_slot(w);
                let sel = idx == snap.selected_weapon || (linked_mask & (1u8 << idx)) != 0;
                let af = w.ammo_fraction();
                sig = sig
                    .wrapping_mul(31)
                    .wrapping_add(((k as u64) << 8) | ((af * 16.0) as u64) | ((sel as u64) << 16));
                w_rows.push((k, sel, af));
            }
            let mut s_rows: Vec<(u8, bool, f32)> = Vec::new();
            for (idx, s) in snap.specials.iter().take(6).enumerate() {
                let k = cockpit_special_icon_key(s.class);
                let sel = idx == snap.selected_special;
                let af = s.ammo_fraction();
                sig = sig
                    .wrapping_mul(31)
                    .wrapping_add(((k as u64) << 8) | ((af * 16.0) as u64) | ((sel as u64) << 16));
                s_rows.push((k, sel, af));
            }
            for mut panel in &mut wpn_panel_q {
                if panel.last_sig != sig {
                    panel.last_sig = sig;
                    if let Some(mut img) = images.get_mut(&panel.image)
                        && let Some(data) = img.data.as_mut()
                    {
                        composite_cockpit_weapons_panel(
                            data,
                            &cache.weapons_base,
                            &cache.weapon_icons,
                            &cache.special_icons,
                            &w_rows,
                            &s_rows,
                        );
                    }
                }
            }
        }

        if !rdr_panel_q.is_empty() {
            let fade = i82_ui::radar_fade(&snap);
            let frames = i82_ui::radar_frames(&snap);
            let blink = ((t * 4.0) as u32).is_multiple_of(2);
            let blips: Vec<(f32, f32, [u8; 3], Option<[u8; 3]>)> = (snap.radar_blips.iter())
                .filter(|b| b.on_scope && fade > 0.02)
                .map(|b| {
                    let flag = (b.flagged && blink).then(|| b.cargo.unwrap_or(b.kind).rgb());
                    let frame = (flag.or(b.targeted.then_some([255, 255, 0]))).filter(|_| frames);
                    (b.rel_x, b.rel_z, b.kind.rgb(), frame)
                })
                .collect();
            let beam = snap.engine_running || snap.engine_state_age_sec < 0.5;
            let sweep_angle = beam.then_some(snap.scope_clock * std::f32::consts::TAU / 5.0);
            for panel in &rdr_panel_q {
                if let Some(mut img) = images.get_mut(&panel.image)
                    && let Some(data) = img.data.as_mut()
                {
                    composite_cockpit_radar_panel(data, &cache.radar_base, sweep_angle, &blips);
                }
            }
        }

        // Wave 113B: retail 3D cockpit Windshield paint splatter (vp_wndsh.tga + splat1.tga,
        // DLL 0x1018cc05 / 0x100be054) matching paint_blind_timer fade curve.
        if !wnd_panel_q.is_empty() {
            let painted = pv.filter(|v| v.threats.paint_blind_timer > 0.0);
            let marks = painted.map_or(&[][..], |v| &v.paint_marks);
            let faded = painted.map_or(0, |v| v.paint_faded());
            let newest = marks
                .last()
                .map_or(0, |m| i16::from(m[0]) ^ i16::from(m[1]) << 1);
            // Repaint when a mark is added or the paint fades one of 64 steps further.
            let quant = (marks.len() as i16) << 8 | i16::from(faded / 4) << 2 ^ newest;
            for mut panel in &mut wnd_panel_q {
                if panel.last_quant != quant {
                    panel.last_quant = quant;
                    if let Some(mut img) = images.get_mut(&panel.image)
                        && let Some(data) = img.data.as_mut()
                    {
                        composite_cockpit_windshield(
                            data,
                            &cache.windshield_base,
                            &cache.windshield_splat,
                            marks
                                .iter()
                                .map(|m| [m[0], m[1], m[2].saturating_add(faded)]),
                        );
                    }
                }
            }
        }
    }

    // Wave 112B: animate retail cvpitdef.sbx G_ARROW (pvpgarrw.bmp) dashboard directional chevrons
    // toward the active locked target, scripted mission beacon, or next Race checkpoint.
    let arrow_target: Option<Vec3> = sim
        .target_lock
        .targeted_vehicle_id
        .and_then(|tid| sim.target_body(tid))
        .filter(|v| !v.destroyed)
        .map(|v| v.position)
        .or_else(|| sim.active_mission_beacon())
        .or_else(|| {
            let race = sim.mode_runtime.race.as_ref()?;
            if race.checkpoints.is_empty() {
                return None;
            }
            let pid = pv.map(|v| v.id)?;
            let idx = sim
                .mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == pid)
                .map(|r| r.next_checkpoint)
                .unwrap_or(0)
                % race.checkpoints.len();
            Some(race.checkpoints[idx])
        });
    for (arrow, mat_handle, mut tf, mut vis) in &mut arrow_q {
        let dir = if in_cockpit && let (Some(v), Some(tgt)) = (pv, arrow_target) {
            cockpit_arrow_direction(v.position, v.right(), v.forward(), tgt)
        } else {
            0
        };
        // Without a target the glass is black; the dashboard has a hole behind it.
        vis.set_if_neq(Visibility::Inherited);
        let glass = if dir == 0 { Color::BLACK } else { Color::WHITE };
        if materials
            .get(&mat_handle.0)
            .is_some_and(|m| m.base_color != glass)
            && let Some(mut mat) = materials.get_mut(&mat_handle.0)
        {
            mat.base_color = glass;
        }
        if dir != 0 {
            tf.scale.x = arrow.base_scale.x.abs() * f32::from(dir);
            if let Some(mut mat) = materials.get_mut(&mat_handle.0) {
                let scroll = (t * 1.8).fract();
                mat.uv_transform = bevy::math::Affine2::from_translation(Vec2::new(-scroll, 0.0));
            }
        }
    }
}

/// Retail `WHEEL` (`0x100c9ff8` `whl_side.tga` / `0x100ca01a` `whl_edge.bmp`) blown-wheel
/// material swap: replaces intact tire sidewall/tread materials with shredded rim textures when
/// `wheel_blown[i]` is set and restores intact tires automatically after regen or respawn.
pub fn sync_blown_wheel_materials_system(
    active_sim: Option<Res<ActiveSim>>,
    veh_vis_q: Query<(Entity, &SimVehicleVisual)>,
    wheel_q: Query<(Entity, &ChildOf, &VehicleWheel)>,
    mut rim_q: Query<(
        &mut i82_render::VehicleWheelRimMesh,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let mut veh_blown: HashMap<Entity, [bool; 4]> = HashMap::new();
    for (ent, vis) in &veh_vis_q {
        if let Some(v) = sim.vehicles.iter().find(|v| v.id == vis.vehicle_id) {
            veh_blown.insert(ent, v.wheel_blown);
        }
    }
    let mut wheel_is_blown: HashMap<Entity, bool> = HashMap::new();
    for (w_ent, parent, wheel) in &wheel_q {
        if let Some(arr) = veh_blown.get(&parent.parent()) {
            wheel_is_blown.insert(w_ent, arr[wheel.wheel_index.min(3)]);
        }
    }
    for (mut rim, mut mat3d) in &mut rim_q {
        let Some(&blown) = wheel_is_blown.get(&rim.wheel_entity) else {
            continue;
        };
        if rim.is_blown != blown {
            rim.is_blown = blown;
            mat3d.0 = if blown {
                rim.blown_mat.clone()
            } else {
                rim.intact_mat.clone()
            };
        }
    }
}

/// The lamp a walker carries: 20 m, 90 degree cone (0x100926b8). One light, made on first use.
pub fn sync_hand_light_system(
    mut commands: Commands,
    active_sim: Option<Res<ActiveSim>>,
    mut light: Local<Option<Entity>>,
    mut light_q: Query<(&mut Transform, &mut Visibility), With<HandLight>>,
) {
    let walker = active_sim.as_deref().and_then(|sim| {
        let ped = &sim.session.pedestrian;
        let on =
            sim.session.player_control == ControlMode::OnFoot && ped.light_on && ped.health > 0.;
        on.then(|| {
            let hand = ped.position + Vec3::Y * 1.2;
            let ahead = Quat::from_rotation_y(ped.yaw) * Vec3::Z;
            Transform::from_translation(hand + ahead * 0.5).looking_to(ahead, Vec3::Y)
        })
    });
    if let Some((mut transform, mut visible)) = light.and_then(|e| light_q.get_mut(e).ok()) {
        if let Some(at) = walker {
            transform.set_if_neq(at);
        }
        visible.set_if_neq(if walker.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    } else if let Some(at) = walker {
        *light = Some(
            commands
                .spawn((
                    HandLight,
                    SpotLight {
                        intensity: 600_000.0,
                        range: 20.0,
                        inner_angle: 30.0_f32.to_radians(),
                        outer_angle: 45.0_f32.to_radians(),
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    at,
                ))
                .id(),
        );
    }
}

#[derive(Component)]
pub struct HandLight;

/// The colour a car flashes in for 2.5 s after a shield stopped a hit (0x1005d125, 0x101cb160).
/// The missile shields have none.
fn shield_tint(v: &i82_sim::vehicle::VehicleState) -> Vec3 {
    const DIM: f32 = 63. / 255.;
    let colors = [
        (4, Vec3::new(1., DIM, DIM)),
        (2, Vec3::new(DIM, 1., DIM)),
        (5, Vec3::new(DIM, DIM, 1.)),
        (6, Vec3::ONE),
    ];
    colors
        .into_iter()
        .map(|(shield, color)| {
            let left = (v.shield_flash_timers[shield] / 2.5).clamp(0., 1.);
            color * (191. * left).trunc() / 255.
        })
        .sum()
}

/// Retail `CAR::Render` (`0x10055ff3..0x10056119` -> `0x10055360`) additive BDY glow shell
/// pulsed in RGB `(255, 207, 239)` over `0.8 s` (`0.0..0.4 s` ramp up, `0.4..0.8 s` fade down)
/// whenever a vehicle enters a `Regen_Object` pad.
pub fn sync_regen_glow_system(
    active_sim: Option<Res<ActiveSim>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    veh_vis_q: Query<(Entity, &SimVehicleVisual)>,
    mut glow_q: Query<(&ChildOf, &i82_render::VehicleRegenGlow, &mut Visibility)>,
    mut light_q: Query<(&mut PointLight, &mut Visibility), Without<i82_render::VehicleRegenGlow>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let inside =
        sim_res.cam_mode == CameraMode::Interior && sim.player_control != ControlMode::OnFoot;
    let ent_to_vid: HashMap<Entity, u32> =
        veh_vis_q.iter().map(|(e, v)| (e, v.vehicle_id)).collect();
    for (parent, glow, mut vis) in &mut glow_q {
        let car = ent_to_vid
            .get(&parent.parent())
            .and_then(|vid| sim.vehicles.iter().find(|v| v.id == *vid));
        let frac = car.map_or(0., |v| v.regen_glow_fraction());
        // Nobody sees the outside of the car they sit in.
        let own = inside && car.is_some_and(|v| v.is_player);
        let shields =
            (car.filter(|v| !own && !v.regen_glow_alone())).map_or(Vec3::ZERO, shield_tint);
        if frac > 0.001 || shields != Vec3::ZERO {
            // The glow goes on when the car inside it is gone.
            vis.set_if_neq(if own {
                Visibility::Hidden
            } else {
                Visibility::Visible
            });
            if let Some(mut mat) = materials.get_mut(&glow.material) {
                // 0x10056098: alpha and red and green follow the pulse, blue stays full.
                let (red, green) = (207.0 / 255.0 * frac, 239.0 / 255.0 * frac);
                let glow = Vec3::new(red, green, 1.) * frac + shields;
                mat.base_color = Color::srgb(glow.x, glow.y, glow.z);
            }
            if let Ok((mut pl, mut lvis)) = light_q.get_mut(glow.light) {
                let intensity = 180_000.0 * frac;
                if pl.intensity != intensity {
                    pl.intensity = intensity;
                }
                lvis.set_if_neq(if frac > 0.001 {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                });
            }
        } else {
            vis.set_if_neq(Visibility::Hidden);
            if let Ok((mut pl, mut lvis)) = light_q.get_mut(glow.light) {
                if pl.intensity != 0.0 {
                    pl.intensity = 0.0;
                }
                lvis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The page shows its row of touch buttons along the top edge.
fn touch_buttons_shown() -> bool {
    #[cfg(target_arch = "wasm32")]
    return wasm_entry::WASM_TOUCH_BUTTONS.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(target_arch = "wasm32"))]
    false
}

/// The gate the player has to drive to, and the one after it.
fn next_race_gate(sim: &SimSession) -> Option<(Vec3, Vec3)> {
    let gates = &sim.mode_runtime.race.as_ref()?.checkpoints;
    let player = sim.vehicles.iter().find(|v| v.is_player);
    let row = player.and_then(|v| {
        let scores = &sim.mode_runtime.scores;
        scores.iter().find(|r| r.vehicle_id == v.id)
    });
    let next = row.map_or(0, |r| r.next_checkpoint);
    let gate = |i: usize| gates.get(i % gates.len().max(1)).copied();
    gate(next).zip(gate(next + 1))
}

/// Where a point lies on the screen, -1 to 1 each way, and whether it can be seen there.
/// 0x10153ee0: one behind the camera goes to one side of the screen.
fn place_in_view(camera: &Camera, cam: &GlobalTransform, at: Vec3) -> (f32, f32, bool) {
    let view = cam.affine().inverse().transform_point3(at);
    let lens = camera.clip_from_view();
    let deep = view.z.abs().max(0.01);
    let mut x = view.x * lens.x_axis.x / deep;
    let y = view.y * lens.y_axis.y / deep;
    if view.z > 0.0 {
        x = if x < 0.0 { -1.0 } else { 1.0 };
    }
    (x, y, view.z < 0.0 && x.abs() <= 1.0 && y.abs() <= 1.0)
}

pub fn sync_race_checkpoints_system(
    active_sim: Option<Res<ActiveSim>>,
    mut cp_q: Query<(&RaceCheckpointVisual, &mut Transform, &mut Visibility)>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let Some((cp, next_after)) = next_race_gate(sim) else {
        for (_, _, mut vis) in &mut cp_q {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    let tangent = Vec3::new(next_after.x - cp.x, 0.0, next_after.z - cp.z).normalize_or(Vec3::Z);
    let right = Vec3::new(tangent.z, 0.0, -tangent.x).normalize_or(Vec3::X);

    for (marker, mut tf, mut vis) in &mut cp_q {
        *vis = Visibility::Inherited;
        match marker.slot {
            1 => {
                let p = cp - right * 7.5;
                let y = sim.world.sample_ground(p).height;
                tf.translation = Vec3::new(p.x, y, p.z);
                tf.rotation = Quat::IDENTITY;
            }
            _ => {
                let p = cp + right * 7.5;
                let y = sim.world.sample_ground(p).height;
                tf.translation = Vec3::new(p.x, y, p.z);
                tf.rotation = Quat::IDENTITY;
            }
        }
    }
}

/// Retail lamp glows (`0x1008c510`): size on screen follows distance, brightness follows the
/// angle to the camera, and they end between 72 and 88 m.
#[allow(clippy::type_complexity)]
pub fn sync_vehicle_lights_system(
    active_sim: Option<Res<ActiveSim>>,
    mut flare: Option<ResMut<LensFlareOverlayState>>,
    cam_q: Query<
        (&Camera, &GlobalTransform),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
        ),
    >,
    veh_q: Query<(&SimVehicleVisual, &GlobalTransform)>,
    mut lamps: Query<
        (
            &ChildOf,
            &VehicleLamp,
            &mut Transform,
            &mut Visibility,
            &mut Mesh3d,
        ),
        Without<Camera3d>,
    >,
) {
    if let Some(flare) = flare.as_deref_mut() {
        flare.lamps.clear();
    }
    let (Some(sim_res), Ok((camera, cam_gtf))) = (active_sim, cam_q.single()) else {
        return;
    };
    let sim = &sim_res.session;
    let by_id: HashMap<_, _> = sim.vehicles.iter().map(|v| (v.id, v)).collect();
    // One turn takes 0.8 s, and the blue lamp points away from the red one (0x1006a9ef).
    let (sin, cos) = (sim.sim_time * 7.85).sin_cos();
    let siren = Vec3::new(cos, 0.0, sin);
    let (_, cam_rot, cam_pos) = cam_gtf.to_scale_rotation_translation();
    for (parent, lamp, mut tf, mut vis, mut mesh) in &mut lamps {
        let glow = veh_q.get(parent.parent()).ok().and_then(|(visual, car)| {
            let v = by_id.get(&visual.vehicle_id)?;
            let (lit, facing) = match lamp.kind {
                LampKind::Headlight | LampKind::Tail => (v.headlights_lit(), lamp.facing),
                LampKind::Brake => (v.brake_lamps_lit(), lamp.facing),
                LampKind::SirenRed => (v.siren_active(), siren),
                LampKind::SirenBlue => (v.siren_active(), -siren),
            };
            let (_, car_rot, _) = car.to_scale_rotation_translation();
            let pos = car.transform_point(lamp.anchor);
            let to_cam = cam_pos - pos;
            let depth = -(to_cam.dot(cam_gtf.forward().into()));
            if !lit || !(2.0..88.0).contains(&depth) {
                return None;
            }
            let straight = (car_rot * facing).dot(to_cam.normalize_or_zero());
            let shine = straight * ((88.0 - depth) / 16.0).min(1.0);
            // The only car lamps with a ghost picture (0x10057819, 0x10057940).
            if lamp.kind == LampKind::Headlight
                && let Some(flare) = flare.as_deref_mut()
            {
                add_lamp_flare(flare, sim, camera, cam_gtf, pos, straight, Some(v.id));
            }
            (shine > 0.0).then_some((car, car_rot, pos, to_cam, shine))
        });
        let Some((car, car_rot, pos, to_cam, shine)) = glow else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let levels = lamp.quads.len();
        let quad = &lamp.quads[((shine * levels as f32) as usize).min(levels - 1)];
        if mesh.0 != *quad {
            mesh.0 = quad.clone();
        }
        // Half a meter nearer and smaller to match, so the bodywork does not cut the glow.
        let near = 0.5 / to_cam.length();
        let ndc_x = camera
            .world_to_ndc(cam_gtf, pos)
            .map_or(0.0, |p| p.x.clamp(-1.0, 1.0));
        let roll = Quat::from_rotation_z(-ndc_x * std::f32::consts::PI);
        tf.translation = car.affine().inverse().transform_point3(pos + to_cam * near);
        tf.rotation = car_rot.inverse() * cam_rot * roll;
        tf.scale = Vec3::splat(lamp.kind.size() * (1.0 - near));
    }
}

/// Street lamps glow to all sides and end between 72 and 88 m, like the lamps of cars.
#[allow(clippy::type_complexity)]
pub fn sync_street_lamps_system(
    active_sim: Option<Res<ActiveSim>>,
    mut frame: Local<usize>,
    cam_q: Query<
        &GlobalTransform,
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
        ),
    >,
    parents: Query<&GlobalTransform>,
    mut lamps: Query<
        (
            &ChildOf,
            &mut StreetLampGlow,
            &mut Transform,
            &mut Visibility,
            &mut Mesh3d,
        ),
        Without<Camera3d>,
    >,
) {
    let (Some(sim), Ok(cam)) = (active_sim, cam_q.single()) else {
        return;
    };
    let world = &sim.session.world;
    *frame += 1;
    let (_, cam_rot, cam_pos) = cam.to_scale_rotation_translation();
    for (i, (parent, mut lamp, mut tf, mut vis, mut mesh)) in lamps.iter_mut().enumerate() {
        let Ok(base) = parents.get(parent.parent()) else {
            continue;
        };
        let pos = base.transform_point(lamp.anchor);
        let to_cam = cam_pos - pos;
        let depth = -to_cam.dot(cam.forward().into());
        if !(2.0..88.0).contains(&depth) {
            vis.set_if_neq(Visibility::Hidden);
            lamp.seen = false;
            continue;
        }
        // The sight line stops short of the lamp's own post. Every fourth frame is enough.
        if (*frame + i).is_multiple_of(4) {
            let end = pos + to_cam * (1.0 / to_cam.length()).min(1.0);
            lamp.seen = world.solid_ray_fraction(cam_pos, end).is_none()
                && (1..=6).all(|step| {
                    let p = cam_pos.lerp(end, step as f32 / 7.0);
                    p.y >= world.sample_ground(p).height
                });
        }
        if !lamp.seen {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        vis.set_if_neq(Visibility::Inherited);
        let shine = ((88.0 - depth) / 16.0).min(1.0);
        let levels = lamp.quads.len();
        let quad = &lamp.quads[((shine * levels as f32) as usize).min(levels - 1)];
        if mesh.0 != *quad {
            mesh.0 = quad.clone();
        }
        // A meter nearer and smaller to match, so the lamp itself does not cut the glow.
        let near = 1.0 / to_cam.length().max(2.0);
        tf.translation = base
            .affine()
            .inverse()
            .transform_point3(pos + to_cam * near);
        tf.rotation = base.rotation().inverse() * cam_rot;
        tf.scale = Vec3::splat(10.0 * (1.0 - near));
    }
}

#[allow(clippy::type_complexity)]
pub fn animate_world_props_and_uvs_system(
    time: Res<Time>,
    render_cfg: Res<I82RenderConfig>,
    mut prop_q: Query<
        (&SbxAnimatedNode, &AmbientPropAnimNode, &mut Transform),
        Without<AnimatedWater>,
    >,
    uv_q: Query<&SbxUvAnim>,
    mut water_q: Query<
        (
            &AnimatedWater,
            &mut Transform,
            &MeshMaterial3d<StandardMaterial>,
        ),
        Without<AmbientPropAnimNode>,
    >,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let t = time.elapsed_secs();
    let cfg_changed = render_cfg.is_changed();
    for (anim, ambient, mut tf) in &mut prop_q {
        if let Some(clip) = anim
            .clips
            .get(ambient.clip_index)
            .or_else(|| anim.clips.first())
        {
            let target = sample_sbx_clip(clip, t, anim.base_transform);
            tf.translation = target.translation;
            tf.rotation = target.rotation;
            tf.scale = target.scale;
        }
    }
    for uv in &uv_q {
        let offset = sample_uv_offsets(&uv.offsets, t);
        let needs_update = materials
            .get(&uv.material_handle)
            .is_some_and(|m| (m.uv_transform.translation - offset).length_squared() > 1e-6);
        if needs_update && let Some(mut mat) = materials.get_mut(&uv.material_handle) {
            mat.uv_transform = bevy::math::Affine2::from_translation(offset);
        }
    }
    for (water, mut tf, material) in &mut water_q {
        if cfg_changed && let Some(mut mat) = materials.get_mut(&material.0) {
            i82_render::apply_water_reflection_material(
                &mut mat,
                water.enhanced,
                render_cfg.water_reflections,
            );
        }
        if !water.enhanced {
            continue;
        }
        let (height, offset) = water.sample(t);
        if water.tidal_rate != 0.0 {
            tf.translation.y = height;
        }
        if water.anim_rate != 0.0
            && let Some(mut mat) = materials.get_mut(&material.0)
        {
            // Preserve the material's world-space tiling and normal map.
            mat.uv_transform.translation = offset;
        }
    }
}

#[derive(Default)]
struct PovHandgun {
    driver: Option<u32>,
    side: Option<HandgunSide>,
    draw: f32,
    shot_age: Option<f32>,
}

impl PovHandgun {
    const DRAW_ON_FIRE: f32 = 0.075;
    const RECOIL: f32 = HANDGUN_INTERVAL - Self::DRAW_ON_FIRE;

    fn advance(&mut self, driver: Option<u32>, mode: CameraMode, look: f32, fired: bool, dt: f32) {
        // 0x1007bd00 gates the side axis on the local vehicle. Look-back
        // is a separate binding and must never count as a left-window shot.
        let window = if look > 0.5 {
            Some(HandgunSide::Left)
        } else if look < -0.5 {
            Some(HandgunSide::Right)
        } else {
            None
        };
        let pov_view =
            mode == CameraMode::Interior || (mode == CameraMode::Chase && window.is_some());
        if driver.is_none() || look.abs() > std::f32::consts::FRAC_PI_2 || !pov_view {
            *self = default();
            return;
        }
        if driver != self.driver {
            *self = Self {
                driver,
                ..default()
            };
        }
        // Retail states 1–4/5–8 are draw, holster, ready and fire for
        // left/right. The port also allows firing forward with K.
        let desired = if fired {
            Some(window.unwrap_or(HandgunSide::Right))
        } else if mode == CameraMode::Interior || self.shot_age.is_some() {
            window
        } else {
            None
        };
        if let Some(side) = desired
            && self.side != Some(side)
        {
            self.side = Some(side);
            self.draw = 0.0;
            self.shot_age = None;
        }
        if fired {
            self.shot_age = Some(0.0);
        }
        if let Some(age) = &mut self.shot_age {
            // K can fire before the normal 20-frame draw finishes. Compress
            // the remaining draw so even a tap gets a full kick and recovery.
            if self.draw < 1.0 {
                self.draw = (self.draw + dt / Self::DRAW_ON_FIRE).min(1.0);
            } else if !fired {
                *age += dt;
                // Hold the recovered pose for the rest of the cooldown
                // so sustained fire never starts holstering between shots.
                if *age >= HANDGUN_INTERVAL {
                    self.shot_age = None;
                }
            }
        } else if desired.is_some() {
            self.draw = (self.draw + dt / HANDGUN_READY).min(1.0);
        } else {
            self.draw = (self.draw - dt / HANDGUN_READY).max(0.0);
            if self.draw == 0.0 {
                self.side = None;
            }
        }
    }
}

#[derive(Component)]
struct HandgunFlash(HandgunSide);

#[allow(clippy::too_many_arguments)]
fn mount_vehicle_handguns(
    mut commands: Commands,
    active: Option<Res<ActiveSim>>,
    vehicles: Query<(Entity, &SimVehicleVisual)>,
    rigs: Query<Entity, With<VehiclePovHandgunRig>>,
    mut mounted: Local<Option<Entity>>,
    vfs: Res<ActiveVfs>,
    config: Res<I82RenderConfig>,
    vfx: Option<Res<VfxAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let driver = active.as_ref().and_then(|active| {
        let sim = &active.session;
        let v = &sim.vehicles[sim.player_vehicle_index()?];
        let (entity, _) = vehicles
            .iter()
            .find(|(_, visual)| visual.vehicle_id == v.id && !visual.rendered_destroyed)?;
        Some((entity, v.spec.cockpit_eye))
    });
    if *mounted == driver.map(|(entity, _)| entity) {
        return;
    }
    for entity in &rigs {
        commands.entity(entity).despawn();
    }
    *mounted = driver.map(|(entity, _)| entity);
    let Some((vehicle, eye)) = driver else { return };
    let mut textures = TextureCache::from_config(&config);
    for side in [HandgunSide::Left, HandgunSide::Right] {
        if let Ok(pof) = spawn_vehicle_pov_handgun(
            &mut commands,
            vehicle,
            eye,
            side,
            vfs.provider.as_ref(),
            &mut textures,
            &mut meshes,
            &mut materials,
            &mut images,
        ) && let Some(vfx) = &vfx
        {
            commands.spawn((
                HandgunFlash(side),
                Mesh3d(vfx.billboard_mesh.clone()),
                MeshMaterial3d(vfx.flare_mat.clone()),
                Transform::from_scale(Vec3::splat(0.14)),
                Visibility::Hidden,
                ChildOf(pof),
            ));
        }
    }
}

#[allow(clippy::type_complexity)]
fn animate_vehicle_handguns(
    active: Option<Res<ActiveSim>>,
    camera: Query<
        &Transform,
        (
            With<FlyCamera>,
            Without<VehiclePovHandgunRig>,
            Without<SbxAnimatedNode>,
        ),
    >,
    mut rigs: Query<(
        Entity,
        &VehiclePovHandgunRig,
        &mut Visibility,
        &mut Transform,
    )>,
    mut flashes: Query<(&HandgunFlash, &mut Visibility), Without<VehiclePovHandgunRig>>,
    mut nodes: Query<(&SbxAnimatedNode, &mut Transform), Without<VehiclePovHandgunRig>>,
) {
    let Some(active) = active else { return };
    let state = &active.handgun;
    let mut visible = None;
    for (root, rig, mut vis, mut tf) in &mut rigs {
        if Some(rig.side) != state.side {
            *vis = Visibility::Hidden;
            continue;
        }
        let Some(idx) = active.session.player_vehicle_index() else {
            continue;
        };
        let v = &active.session.vehicles[idx];
        // 0x1007bb40 copies the car basis but substitutes the camera
        // translation. Keep the arm a car child even for a chase side shot.
        tf.translation = v.spec.cockpit_eye;
        // As near as the cockpit, or its door would cover the arm.
        tf.scale = Vec3::splat(if active.cam_mode == CameraMode::Interior {
            i82_render::COCKPIT_SHRINK
        } else {
            1.0
        });
        if active.cam_mode == CameraMode::Chase
            && let Ok(cam) = camera.single()
        {
            let (pos, rot) = active.interpolated_vehicle_pose(v.id, v.position, v.rotation);
            tf.translation = rot.inverse() * (cam.translation - pos);
        }
        // The drawn SBX muzzles point along +X (left) and -X (right).
        let window_yaw = match rig.side {
            HandgunSide::Left => std::f32::consts::FRAC_PI_2,
            HandgunSide::Right => -std::f32::consts::FRAC_PI_2,
        };
        tf.rotation = Quat::from_rotation_y(active.look_yaw_offset - window_yaw);
        *vis = Visibility::Inherited;
        visible = Some(root);
    }
    for (flash, mut vis) in &mut flashes {
        *vis = if state.side == Some(flash.0)
            && state.draw >= 1.0
            && state.shot_age.is_some_and(|age| age <= 0.065)
        {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let Some(root) = visible else { return };
    let recoil = (state.shot_age.unwrap_or_default() / PovHandgun::RECOIL).min(1.0);
    for (node, mut tf) in &mut nodes {
        if node.rig_root == root {
            *tf = sample_vehicle_handgun(node, state.draw, recoil);
        }
    }
}

fn animate_mortar_rigs_system(
    active_sim: Option<Res<ActiveSim>>,
    mounts: Query<(&VehicleMortar, &ChildOf)>,
    vehicles: Query<&SimVehicleVisual>,
    mut nodes: Query<(&SbxAnimatedNode, &mut Transform), Without<AmbientPropAnimNode>>,
) {
    let Some(active) = active_sim else { return };
    if mounts.is_empty() {
        return;
    }
    let sim = &active.session;
    for (anim, mut tf) in &mut nodes {
        let Ok((mount, parent)) = mounts.get(anim.rig_root) else {
            continue;
        };
        if let Some(clip) = anim.clips.first()
            && (clip.positions.len() > 1 || clip.rotations.len() > 1)
            && let Ok(visual) = vehicles.get(parent.parent())
            && let Some(index) = sim.vehicles.iter().position(|v| v.id == visual.vehicle_id)
            && let Some(slot) = sim
                .vehicle_weapons
                .get(index)
                .and_then(|s| s.get(mount.slot_index))
            && slot.class == WeaponClass::Mortar
        {
            // One cycle per actual shot, including bots and duplicate mortars.
            // At rest hold the loaded last key instead of looping the clip.
            *tf = sample_sbx_clip_clamped(clip, slot.recharge_fraction(), anim.base_transform);
        }
    }
}

#[allow(clippy::too_many_arguments)]
/// Enhanced Graphics v5 `dynamic_lights`: a short light pulse that feeds the shared pool.
#[derive(Component, Debug, Clone, Copy)]
pub struct TransientLight {
    age: f32,
    max_age: f32,
    peak: DynamicLightSource,
}

impl TransientLight {
    fn explosion(pos: Vec3, radius: f32) -> Self {
        let size = radius.clamp(1.5, 12.0);
        Self {
            age: 0.0,
            max_age: 0.55 + size * 0.03,
            peak: DynamicLightSource {
                position: pos + Vec3::Y * 1.4,
                color: Vec3::new(1.0, 0.46, 0.14),
                intensity: 2_600_000.0 * size,
                range: 18.0 + size * 3.5,
            },
        }
    }

    fn muzzle(pos: Vec3, rot: Quat, kind: u8) -> Self {
        let intensity = match kind {
            2 => 3_600_000.0,
            1 | 3 => 2_400_000.0,
            _ => 900_000.0,
        };
        Self {
            age: 0.0,
            max_age: 0.085,
            peak: DynamicLightSource {
                // Clear the barrel so the car's own hood is not lit from inside.
                position: pos + rot * Vec3::Z * 0.8,
                color: Vec3::new(1.0, 0.72, 0.36),
                intensity,
                range: 16.0,
            },
        }
    }

    /// Fast rise and quadratic decay, or `None` once finished.
    fn sample(&self) -> Option<DynamicLightSource> {
        let t = self.age / self.max_age;
        (t < 1.0).then(|| DynamicLightSource {
            intensity: self.peak.intensity * (1.0 - t).powi(2),
            // The fireball cools from yellow-white to deep orange.
            color: self.peak.color.lerp(Vec3::new(1.0, 0.28, 0.06), t),
            ..self.peak
        })
    }
}

/// Pool entity for [`sync_dynamic_lights_system`].
#[derive(Component)]
pub struct PooledDynamicLight;

/// Lumens of a flare in the newer presets. It soon hangs 30 m up.
const FLARE_INTENSITY: f32 = 8_000_000.0;

/// 0x10193bf2: a flare lights 50 m round it. The colours are screen values.
fn flare_lights(sim: &SimSession, intensity: f32) -> impl Iterator<Item = DynamicLightSource> {
    sim.decoys.iter().filter(|d| d.is_flare).map(move |d| {
        let c = Vec3::new(200.0, 166.0, 128.0) / 255.0 * d.glow();
        let c = Color::srgb(c.x, c.y, c.z).to_linear();
        DynamicLightSource {
            position: d.position,
            color: c.to_vec3(),
            intensity,
            range: 50.0,
        }
    })
}

/// Steady light sources the simulation already tracks.
fn sim_light_sources(
    sim: &SimSession,
    hulk_age: &HashMap<u32, f32>,
    now: f32,
    out: &mut Vec<DynamicLightSource>,
) {
    let fire = Vec3::new(1.0, 0.42, 0.10);
    for p in sim.projectiles.iter().filter(|p| p.remaining_life > 0.0) {
        let (color, intensity, range) = match p.class {
            WeaponClass::Rocket
            | WeaponClass::BouncingMissile
            | WeaponClass::IrMissile
            | WeaponClass::RadarMissile
            | WeaponClass::Mortar => (Vec3::new(1.0, 0.62, 0.28), 700_000.0, 18.0),
            WeaponClass::KarpoonMagma => (fire, 350_000.0, 12.0),
            _ => continue,
        };
        out.push(DynamicLightSource {
            position: p.position,
            color,
            intensity,
            range,
        });
    }
    out.extend(flare_lights(sim, FLARE_INTENSITY));
    // A flame thrower's jet is no projectile.
    for (jet, position) in sim.flame_cores().enumerate() {
        out.push(DynamicLightSource {
            // Higher and weaker, or the sand right under the jet turns white.
            position: position + Vec3::Y * 0.5,
            color: fire,
            intensity: 150_000.0 * fire_flicker(jet as u32, now * 2.0),
            range: 12.0,
        });
    }
    for h in sim
        .hazards
        .iter()
        .filter(|h| h.kind == HazardKind::FirePatch)
    {
        out.push(DynamicLightSource {
            position: h.position + Vec3::Y * 0.9,
            color: fire,
            intensity: 650_000.0 * fire_flicker(h.id as u32, now),
            range: 10.0 + h.radius,
        });
    }
    for v in &sim.vehicles {
        if v.destroyed {
            // Hulks burn for 20 s in retail (0x10185ea0). Fade over the last 4 s.
            let age = hulk_age.get(&v.id).copied().unwrap_or(20.0);
            out.push(DynamicLightSource {
                position: v.position + Vec3::Y * 1.9,
                color: fire,
                intensity: 1_500_000.0
                    * ((20.0 - age) / 4.0).clamp(0.0, 1.0)
                    * fire_flicker(v.id, now),
                range: 22.0,
            });
            continue;
        }
        if v.no2_timer > 0.0 {
            out.push(DynamicLightSource {
                position: v.position - v.forward() * 2.9 + Vec3::Y * 0.6,
                color: Vec3::new(0.45, 0.62, 1.0),
                intensity: 900_000.0 * fire_flicker(v.id, now * 2.0),
                range: 12.0,
            });
        }
        if v.threats.fire_timer > 0.0 {
            out.push(DynamicLightSource {
                position: v.position + v.forward() * 0.9 + Vec3::Y * 1.7,
                color: fire,
                intensity: 500_000.0 * fire_flicker(v.id, now),
                range: 12.0,
            });
        }
        if v.brake_lamps_lit() {
            // It casts no shadow: from above, the roof of the wheel arch stays dark.
            out.push(DynamicLightSource {
                position: v.position - v.forward() * 3.5 + Vec3::Y * 1.3,
                color: Vec3::new(1.0, 0.05, 0.02),
                intensity: 30_000.0,
                range: 7.0,
            });
        }
    }
}

type MainViewFilter = (
    With<Camera3d>,
    Without<RearViewMirrorCamera>,
    Without<WaterReflectionCamera>,
    Without<PooledDynamicLight>,
);

/// Enhanced Graphics v5: assign the most visible fires, blasts, flashes and motors to a small
/// fixed pool of unshadowed point lights (WebGL2 has a hard clustered-light budget).
#[allow(clippy::too_many_arguments)]
pub fn sync_dynamic_lights_system(
    mut commands: Commands,
    time: Res<Time>,
    render_cfg: Res<I82RenderConfig>,
    active_sim: Option<Res<ActiveSim>>,
    cam_q: Query<&GlobalTransform, MainViewFilter>,
    mut transient_q: Query<(Entity, &mut TransientLight)>,
    mut pool_q: Query<
        (Entity, &mut PointLight, &mut Transform, &mut Visibility),
        With<PooledDynamicLight>,
    >,
    mut hulk_age: Local<HashMap<u32, f32>>,
) {
    let mut sources: Vec<DynamicLightSource> = Vec::new();
    for (entity, mut light) in &mut transient_q {
        // Sample before aging so even a one-frame muzzle flash is seen at full strength.
        match light.sample() {
            Some(source) => sources.push(source),
            None => commands.entity(entity).despawn(),
        }
        light.age += time.delta_secs();
    }
    // Without these lights only flares shine, as in the original. Solari only samples emissive
    // meshes and the sun, so pooled lights would do nothing there.
    let retail = !render_cfg.enhanced_lighting && !render_cfg.hardware_raytracing;
    let mut wanted = DYNAMIC_LIGHT_SLOTS;
    if !render_cfg.realism.dynamic_lights || render_cfg.hardware_raytracing {
        sources.clear();
        if let Some(sim) = active_sim.as_deref()
            && !render_cfg.hardware_raytracing
        {
            let lamp = i82_render::headlight::RETAIL_LAMP_INTENSITY;
            let intensity = if retail { lamp } else { FLARE_INTENSITY };
            sources.extend(flare_lights(&sim.session, intensity));
        }
        wanted = sources.len().min(4);
        for (entity, ..) in pool_q.iter().skip(wanted) {
            commands.entity(entity).despawn();
        }
        if wanted == 0 {
            return;
        }
    }
    let Some(cam) = cam_q.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    if let Some(sim_res) = active_sim.as_deref()
        && wanted == DYNAMIC_LIGHT_SLOTS
    {
        let sim = &sim_res.session;
        hulk_age.retain(|id, _| sim.vehicles.iter().any(|v| v.id == *id && v.destroyed));
        for v in sim.vehicles.iter().filter(|v| v.destroyed) {
            *hulk_age.entry(v.id).or_insert(0.0) += time.delta_secs();
        }
        sim_light_sources(sim, &hulk_age, time.elapsed_secs(), &mut sources);
    }
    select_dynamic_lights(&mut sources, cam, wanted);

    let mut slots = 0;
    let mut next = sources.into_iter();
    for (_, mut light, mut tf, mut vis) in &mut pool_q {
        slots += 1;
        if let Some(s) = next.next() {
            light.color = Color::linear_rgb(s.color.x, s.color.y, s.color.z);
            light.intensity = s.intensity;
            light.range = s.range;
            tf.translation = s.position;
            *vis = Visibility::Visible;
        } else {
            *vis = Visibility::Hidden;
        }
    }
    for _ in slots..wanted {
        commands.spawn((
            PooledDynamicLight,
            PointLight {
                intensity: 0.0,
                radius: if retail {
                    i82_render::headlight::RETAIL_LAMP_MARK
                } else {
                    0.0
                },
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sbx_vfx_system(
    mut commands: Commands,
    active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut vfx_cache: Option<ResMut<i82_render::model::SbxVfxPrototypeCache>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    render_cfg: Option<Res<I82RenderConfig>>,
    audio_bank: Option<Res<I82AudioBank>>,
) {
    let Some(mut sim_res) = active_sim else {
        return;
    };
    let lost = audio_bank.is_some_and(|b| b.lost_features_audio);
    if sim_res.pending_sbx_explosions.is_empty() && sim_res.pending_muzzle_flashes.is_empty() {
        return;
    }
    let root = sim_res.arena_root;
    let explosions = std::mem::take(&mut sim_res.pending_sbx_explosions);
    let flashes = std::mem::take(&mut sim_res.pending_muzzle_flashes);
    let lit = render_cfg.is_some_and(|c| c.realism.dynamic_lights);
    let mut fallback_cache = i82_render::model::SbxVfxPrototypeCache::default();
    let cache = vfx_cache.as_deref_mut().unwrap_or(&mut fallback_cache);

    for (pos, radius) in explosions {
        // The original starts no ball models, and does not name `xblastsph` or `xfirsph1` at all.
        if lost && radius < 15. {
            lost_blast::spawn(
                &mut commands,
                cache,
                root,
                pos,
                radius.min(8.),
                &vfs,
                &mut meshes,
                &mut materials,
                &mut images,
            );
        }
        if lost && radius >= 4. {
            puffs::embers(&mut commands, pos);
        }
        if lit {
            commands.spawn((TransientLight::explosion(pos, radius), ChildOf(root)));
        }
    }

    for (pos, rot, kind) in flashes {
        if lit {
            commands.spawn((TransientLight::muzzle(pos, rot, kind), ChildOf(root)));
        }
        let model_name = match kind {
            // On the disc, but no weapon uses it.
            2 if lost => "mfcannon.sbx",
            2 | 3 => continue,
            1 => "mfrocket.sbx",
            _ => "mfmachgn.sbx",
        };
        if let Some(ent) = cache.spawn(
            &mut commands,
            Some(root),
            Transform::from_translation(pos).with_rotation(rot),
            model_name,
            ModelLod::All,
            lit,
            vfs.provider.as_ref(),
            &mut meshes,
            &mut materials,
            &mut images,
        ) {
            commands.entity(ent).insert(ExplosionFlash {
                age: 0.0,
                max_age: 0.085,
            });
        }
    }
}

/// Spin tandem rotors on hidden disc aircraft (`aavhrcg1.sbx` UFO & `aavhrcg2.sbx` Attack Helicopter)
/// and animate hip/shoulder walk stride on `'82rina` Giant Boss Robot (`crobot.sbx`).
#[allow(clippy::type_complexity)]
fn animate_hidden_chassis_rig_system(
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    parents_q: Query<&ChildOf>,
    veh_vis_q: Query<&SimVehicleVisual>,
    mut rotor_q: Query<(&ChildOf, &VehicleRotorBlade, &mut Transform), Without<VehicleRobotLimb>>,
    mut drill_q: Query<
        (&i82_render::VehicleDrill, &mut Transform),
        (
            Without<VehicleRotorBlade>,
            Without<VehicleRobotLimb>,
            Without<VehicleRobotFoot>,
        ),
    >,
    mut limb_q: Query<
        (&ChildOf, &mut VehicleRobotLimb, &mut Transform),
        Without<VehicleRotorBlade>,
    >,
    mut foot_q: Query<
        (&ChildOf, &mut Transform),
        (
            With<VehicleRobotFoot>,
            Without<VehicleRobotLimb>,
            Without<VehicleRotorBlade>,
        ),
    >,
) {
    let t = time.elapsed_secs();
    let resolve_vehicle = |start: Entity| -> Option<u32> {
        let mut cur = start;
        loop {
            if let Ok(v) = veh_vis_q.get(cur) {
                return Some(v.vehicle_id);
            }
            cur = parents_q.get(cur).ok()?.parent();
        }
    };

    for (drill, mut tf) in &mut drill_q {
        *tf = drill.pose(t);
    }
    for (parent, blade, mut tf) in &mut rotor_q {
        let alive = active_sim
            .as_deref()
            .and_then(|s| {
                let vid = resolve_vehicle(parent.parent())?;
                s.session
                    .vehicles
                    .iter()
                    .find(|v| v.id == vid)
                    .map(|v| !v.destroyed)
            })
            .unwrap_or(true);
        if alive {
            tf.rotation = blade.base_rotation * Quat::from_rotation_y(t * blade.speed);
        }
    }

    for (parent, mut limb, mut tf) in &mut limb_q {
        let speed = active_sim
            .as_deref()
            .and_then(|s| {
                let vid = resolve_vehicle(parent.parent())?;
                s.session
                    .vehicles
                    .iter()
                    .find(|v| v.id == vid && !v.destroyed)
                    .map(|v| (v.rotation * Vec3::Z).dot(v.velocity))
            })
            .unwrap_or(0.0);
        let moving = speed.abs();
        let stride_amp = (moving / 12.0).clamp(0.0, 1.0) * if limb.is_arm { 0.32 } else { 0.42 };
        let idle_sway = if limb.is_arm { 0.035 } else { 0.0 };
        // Integrate the signed rate. Multiplying elapsed time by a changing
        // speed made the whole robot jump to another pose on acceleration.
        let rate = (3.2 + (moving * 0.14).min(3.5)) * speed.signum();
        if moving > 0.01 {
            limb.phase = (limb.phase + time.delta_secs() * rate).rem_euclid(std::f32::consts::TAU);
        }
        let sign = if limb.is_left ^ limb.is_arm {
            1.0
        } else {
            -1.0
        };
        let pitch = (limb.phase.sin() * stride_amp + (t * 1.4).sin() * idle_sway) * sign;
        tf.rotation = limb.base_rotation * Quat::from_rotation_x(pitch);
    }
    for (parent, mut tf) in &mut foot_q {
        if let Ok((_, _, leg)) = limb_q.get(parent.parent()) {
            tf.rotation = leg.rotation.inverse();
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_bunker_visuals_system(
    mut commands: Commands,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    render_cfg: Option<Res<I82RenderConfig>>,
    bunker_q: Query<(Entity, &BunkerVisual)>,
    mut turret_q: Query<(Entity, &BunkerTurret, &mut Transform)>,
    parents_q: Query<&ChildOf>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let states = sim_res.session.bunker_visual_states();
    if states.is_empty() {
        return;
    }
    let state_map: HashMap<u32, ([f32; 2], bool)> = states
        .into_iter()
        .map(|(prop_id, aim, dead)| (prop_id, (aim, dead)))
        .collect();
    let mut textures: Option<TextureCache> = None;

    for (turret, part, mut tf) in &mut turret_q {
        let bunker = (parents_q.iter_ancestors(turret)).find_map(|up| bunker_q.get(up).ok());
        let Some((_, bv)) = bunker else {
            continue;
        };
        let Some(&([yaw, pitch], false)) = state_map.get(&bv.prop_id) else {
            continue;
        };
        let rotation = match part {
            BunkerTurret::Turntable => {
                bv.initial_transform.rotation.inverse() * Quat::from_rotation_y(yaw)
            }
            BunkerTurret::Arms => Quat::from_rotation_x(-pitch),
        };
        // A write marks the gun as moved, which costs time every frame.
        if tf.rotation != rotation {
            tf.rotation = rotation;
        }
    }
    for (entity, bv) in &bunker_q {
        let Some(&(_, is_dead)) = state_map.get(&bv.prop_id) else {
            continue;
        };
        if is_dead != bv.rendered_destroyed {
            let cache = textures.get_or_insert_with(|| {
                render_cfg
                    .as_deref()
                    .map(|cfg| TextureCache::for_arena(cfg, sim_res.session.world.weather))
                    .unwrap_or_default()
            });
            let hulk_tf = bv.initial_transform;
            let target_lod = if is_dead {
                ModelLod::Hulk
            } else {
                ModelLod::Lod1
            };
            if is_dead {
                let floor = sim_res.session.world.sample_ground(hulk_tf.translation);
                wrecks::throw_weapons(
                    &mut commands,
                    entity,
                    sim_res.arena_root,
                    (hulk_tf, bv.prop_id),
                    floor.height,
                );
            }
            commands.entity(entity).despawn();
            if let Ok(vdf_bytes) = vfs.provider.read_bytes(&bv.vdf_file)
                && let Ok(vdf) = parse_vdf(&decode_i82_text(&vdf_bytes))
                && let Ok(cdf_bytes) = vfs.provider.read_bytes(&bv.cdf_file)
                && let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes))
            {
                if let Ok(hulk_ent) = spawn_vehicle_with_lod(
                    &mut commands,
                    Some(sim_res.arena_root),
                    hulk_tf,
                    &vdf,
                    &cdf,
                    target_lod,
                    vfs.provider.as_ref(),
                    cache,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                ) {
                    commands.entity(hulk_ent).insert(BunkerVisual {
                        prop_id: bv.prop_id,
                        vdf_file: bv.vdf_file.clone(),
                        cdf_file: bv.cdf_file.clone(),
                        initial_transform: hulk_tf,
                        rendered_destroyed: is_dead,
                    });
                }
                if is_dead
                    && let Ok(chunks) = spawn_vehicle_chunks(
                        &mut commands,
                        sim_res.arena_root,
                        hulk_tf,
                        &cdf,
                        None,
                        vfs.provider.as_ref(),
                        cache,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                {
                    let floor_y = sim_res
                        .session
                        .world
                        .sample_ground(hulk_tf.translation)
                        .height;
                    for (idx, (chunk_ent, chunk_pos)) in chunks.into_iter().enumerate() {
                        let h = ((bv.prop_id.wrapping_mul(37) ^ (idx as u32).wrapping_mul(19))
                            & 0xff) as f32
                            / 255.0;
                        let radial = (chunk_pos - hulk_tf.translation).normalize_or(Vec3::Y);
                        commands.entity(chunk_ent).insert(FlyingDebris {
                            velocity: radial * (6.0 + h * 8.0) + Vec3::Y * (7.5 + h * 7.0),
                            angular_velocity: Vec3::new(
                                (h - 0.5) * 14.0,
                                (0.5 - h) * 12.0,
                                (h - 0.5) * 14.0,
                            ),
                            age: 0.0,
                            // 0x10052e1d
                            max_age: 10.0,
                            floor_y,
                            emit_fire_smoke: true,
                            smoke_only: false,
                            travel_accum: 1.5,
                        });
                    }
                }
            }
        }
    }
}

/// Retail `setAnimation` (`0x1000df0f` -> `0x1010e180`): resolve `(clip_index, looping)` for a
/// mission actor animation pair stored in `MissionPresentation::animations`.
/// Negative or out-of-range clip indices return `None`.
pub fn resolve_mission_actor_animation_clip(
    presentation: Option<&i82_sim::mission::MissionPresentation>,
    actor_id: i32,
    clip_count: usize,
) -> Option<(usize, bool)> {
    let &(clip_raw, flags) = presentation?.animations.get(&actor_id)?;
    let clip_idx = usize::try_from(clip_raw).ok()?;
    if clip_idx >= clip_count {
        return None;
    }
    // Retail mode 0 loops; non-zero flags (e.g. one-shot / reverse) clamp at clip bounds.
    Some((clip_idx, flags == 0))
}

#[allow(clippy::type_complexity)]
pub fn sync_mission_actors_system(
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    mut commands: Commands,
    placed: Query<(Entity, &MissionActorVisual)>,
    vehicles_q: Query<(Entity, &SimVehicleVisual)>,
    mut anim_q: Query<
        (&SbxAnimatedNode, &mut Transform),
        (
            Without<AmbientPropAnimNode>,
            Without<GateAnimNode>,
            Without<SwitchAnimNode>,
            Without<VehiclePovHandgunRig>,
        ),
    >,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let Some(rt) = sim_res.session.mission_runtime.as_ref() else {
        return;
    };
    // The level file's figure stands still for ever: a person the script moves has its own rig.
    for (figure, actor) in &placed {
        if rt.is_person(&actor.name) {
            commands.entity(figure).despawn();
        }
    }
    if rt.presentation.animations.is_empty() {
        return;
    }
    let t = time.elapsed_secs();
    for (anim, mut tf) in &mut anim_q {
        let Ok((_, vv)) = vehicles_q.get(anim.rig_root) else {
            continue;
        };
        let Some((clip_idx, looping)) = resolve_mission_actor_animation_clip(
            Some(&rt.presentation),
            vv.vehicle_id as i32,
            anim.clips.len(),
        ) else {
            continue;
        };
        let Some(clip) = anim.clips.get(clip_idx) else {
            continue;
        };
        let target = if looping {
            sample_sbx_clip(clip, t, anim.base_transform)
        } else {
            let dur = clip.duration.max(1e-4);
            sample_sbx_clip_clamped(clip, (t / dur).clamp(0.0, 1.0), anim.base_transform)
        };
        *tf = target;
    }
}

/// Advance a retail `Switch_Object` clip-0 lever progress (`0x100b5480`).
/// Retail plays clip 0 forward (`flags=0`, `0.0 -> 1.0`) when `is_open_state == true`
/// and reverses clip 0 (`flags=8`, `1.0 -> 0.0`) when `is_open_state == false`.
pub fn advance_switch_anim_progress(
    current: f32,
    is_open_state: bool,
    clip_duration_secs: f32,
    dt: f32,
) -> f32 {
    let clamped = current.clamp(0.0, 1.0);
    if dt <= 0.0 {
        return clamped;
    }
    let duration = if clip_duration_secs > 1e-4 {
        clip_duration_secs
    } else {
        0.35
    };
    let step = dt / duration;
    if is_open_state {
        (clamped + step).min(1.0)
    } else {
        (clamped - step).max(0.0)
    }
}

fn arena_textures(
    cfg: Option<&I82RenderConfig>,
    weather: i82_formats::ascii::WeatherKind,
) -> TextureCache {
    cfg.map(|cfg| TextureCache::for_arena(cfg, weather))
        .unwrap_or_default()
}

/// A broken tower or hangar part that is still falling.
#[derive(Component)]
pub struct CollapsingProp {
    age: f32,
    duration: f32,
    wreck: SbxModel,
    transform: Transform,
    is_window: bool,
}

/// Length of the longest clip under `H_ANIM`, or zero when nothing there moves.
fn collapse_duration(model: &SbxModel) -> f32 {
    use i82_formats::sbx::SbxNodeAnim;
    let falls = |mut ni: usize| {
        for _ in 0..=model.nodes.len() {
            if model.nodes[ni].name.eq_ignore_ascii_case("H_ANIM") {
                return true;
            }
            match model.nodes[ni].parent {
                Some(p) if p < model.nodes.len() && p != ni => ni = p,
                _ => break,
            }
        }
        false
    };
    (0..model.nodes.len())
        .filter(|&ni| !model.nodes[ni].animations.is_empty() && falls(ni))
        .flat_map(|ni| &model.nodes[ni].animations)
        .filter_map(|a| match a {
            SbxNodeAnim::Transform { duration, .. } => Some(*duration),
            SbxNodeAnim::VertexMorph { .. } => None,
        })
        .fold(0.0, f32::max)
}

/// Which way along its own depth the glass of a breaking window flies: positive, negative or zero.
fn shatter_side(model: &SbxModel) -> f32 {
    model
        .nodes
        .iter()
        .flat_map(|n| &n.animations)
        .filter_map(|a| match a {
            i82_formats::sbx::SbxNodeAnim::Transform { positions, .. } => {
                Some(positions.last()?.value[2] - positions.first()?.value[2])
            }
            _ => None,
        })
        .sum()
}

#[allow(clippy::too_many_arguments)]
pub fn collapse_props_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut falling: Query<(Entity, &mut CollapsingProp)>,
    mut nodes: Query<(&SbxAnimatedNode, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    render_cfg: Option<Res<I82RenderConfig>>,
) {
    let Some(sim_res) = active_sim.filter(|_| !falling.is_empty()) else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    for (root, mut prop) in &mut falling {
        prop.age += dt;
        if prop.age >= prop.duration {
            commands.entity(root).despawn();
            if let Err(e) = spawn_sbx_model_opts(
                &mut commands,
                Some(sim_res.arena_root),
                prop.transform,
                &prop.wreck,
                ModelLod::Dead,
                None,
                prop.is_window,
                vfs.provider.as_ref(),
                &mut arena_textures(render_cfg.as_deref(), sim_res.session.world.weather),
                &mut meshes,
                &mut materials,
                &mut images,
            ) {
                warn!("wreck model failed to load: {e}");
            }
            continue;
        }
        for (anim, mut tf) in nodes.iter_mut().filter(|(a, _)| a.rig_root == root) {
            if let Some(clip) = anim.clips.first() {
                let length = sbx_clip_duration(clip).max(1e-3);
                *tf = sample_sbx_clip_clamped(clip, prop.age / length, anim.base_transform);
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_breakable_props_system(
    mut commands: Commands,
    mut throws: Local<u32>,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    breakable_q: Query<(Entity, &BreakablePropVisual)>,
    mut gate_q: Query<
        (&GatePropVisual, &mut Transform),
        (Without<GateAnimNode>, Without<SwitchAnimNode>),
    >,
    mut gate_anim_q: Query<
        (&GateAnimNode, &SbxAnimatedNode, &mut Transform),
        (Without<GatePropVisual>, Without<SwitchAnimNode>),
    >,
    mut switch_anim_q: Query<
        (&mut SwitchAnimNode, &SbxAnimatedNode, &mut Transform),
        (Without<GatePropVisual>, Without<GateAnimNode>),
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    render_cfg: Option<Res<I82RenderConfig>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let dt = time.delta_secs().min(0.1);
    for (gp, mut tf) in &mut gate_q {
        if let Some(gate) = sim_res
            .session
            .world
            .gates
            .iter()
            .find(|g| g.prop_id == gp.prop_id)
        {
            let y = gp.base_y + gate.open_progress * gp.lift_height;
            if tf.translation.y != y {
                tf.translation.y = y;
            }
        }
    }
    for (ga, anim, mut tf) in &mut gate_anim_q {
        if let Some(gate) = sim_res
            .session
            .world
            .gates
            .iter()
            .find(|g| g.prop_id == ga.prop_id)
            && let Some(clip) = anim.clips.first()
        {
            let target = sample_sbx_clip_clamped(clip, gate.open_progress, anim.base_transform);
            tf.set_if_neq(target);
        }
    }
    for (mut sa, anim, mut tf) in &mut switch_anim_q {
        if let Some(sw) = sim_res
            .session
            .world
            .switches
            .iter()
            .find(|s| s.prop_id == sa.prop_id)
            && let Some(clip) = anim.clips.first()
        {
            sa.progress = advance_switch_anim_progress(
                sa.progress,
                sw.is_open_state,
                sbx_clip_duration(clip),
                dt,
            );
            let target = sample_sbx_clip_clamped(clip, sa.progress, anim.base_transform);
            tf.set_if_neq(target);
        }
    }
    let breakables = &sim_res.session.world.breakables;
    let mut textures = arena_textures(render_cfg.as_deref(), sim_res.session.world.weather);

    for (entity, bp) in &breakable_q {
        let Some(prop) = breakables
            .iter()
            .find(|p| p.prop_id == bp.prop_id && p.broken)
        else {
            continue;
        };
        if sim_res.old_ruins.props.contains(&bp.prop_id) {
            commands.entity(entity).despawn();
            if !bp.is_window
                && let Ok(bytes) = resolve_sbx_bytes(&bp.geom_file, vfs.provider.as_ref())
                && let Ok(model) = SbxModel::parse(&bytes)
                && model.find_node("H_DEAD").is_some()
                && let Err(e) = spawn_sbx_model(
                    &mut commands,
                    Some(sim_res.arena_root),
                    bp.initial_transform,
                    &model,
                    ModelLod::Dead,
                    None,
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                warn!("ruin of {}: {e}", bp.geom_file);
            }
            continue;
        }

        let floor_y = sim_res.session.world.sample_ground(prop.center).height;

        let rammed = prop.rammed;
        let model = resolve_sbx_bytes(&bp.geom_file, vfs.provider.as_ref())
            .and_then(|bytes| Ok(SbxModel::parse(&bytes)?));
        let model = match model {
            Ok(model) => model,
            Err(e) => {
                warn!("destroyed object {}: {e}", bp.geom_file);
                commands.entity(entity).remove::<BreakablePropVisual>();
                continue;
            }
        };
        let mut placed = bp.initial_transform;
        if bp.is_window
            && shatter_side(&model) * (placed.rotation.inverse() * prop.impact_velocity).z > 0.0
        {
            // The glass falls away from the car (0x100b28df mirrors the same axis).
            placed.scale.z = -placed.scale.z;
        }
        let mut pieces = |commands: &mut Commands, kind| {
            spawn_sbx_damage_shards(
                commands,
                sim_res.arena_root,
                bp.initial_transform,
                &model,
                kind,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            .unwrap_or_else(|e| {
                warn!("pieces of {}: {e}", bp.geom_file);
                Vec::new()
            })
        };
        if !rammed && !bp.is_window {
            let inverse = bp.initial_transform.to_matrix().inverse();
            for piece in pieces(&mut commands, ShardKind::Chunk) {
                let out = inverse.transform_point3(piece.at).normalize_or_zero();
                commands.entity(piece.root).insert(knocked::thrown_piece(
                    out,
                    floor_y,
                    &mut throws,
                ));
            }
        }
        if model.find_node("H_DEAD").is_some() || bp.is_window {
            // Retail 0x100b2aa7: replace destroyed towers/trailers/structures with permanent H_DEAD
            // ruins, after playing the H_ANIM fall (0x100b28df) when there is one.
            commands.entity(entity).despawn();
            let duration = collapse_duration(&model);
            if duration > 0.0
                && let Ok(root) = spawn_sbx_model_opts(
                    &mut commands,
                    Some(sim_res.arena_root),
                    placed,
                    &model,
                    ModelLod::Collapse,
                    None,
                    bp.is_window,
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                commands.entity(root).insert(CollapsingProp {
                    age: 0.0,
                    duration,
                    wreck: model,
                    transform: placed,
                    is_window: bp.is_window,
                });
                continue;
            }
            let _ = spawn_sbx_model_opts(
                &mut commands,
                Some(sim_res.arena_root),
                placed,
                &model,
                ModelLod::Dead,
                None,
                bp.is_window,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            );
            continue;
        }

        if rammed {
            commands
                .entity(entity)
                .remove::<BreakablePropVisual>()
                .insert(knocked::KnockedProp::new(
                    prop.impact_velocity,
                    bp.initial_transform.rotation,
                    prop.half_extents.y * 2.0,
                    &mut throws,
                ));
            continue;
        }

        let heap = pieces(&mut commands, ShardKind::Whole);
        if heap.is_empty() {
            commands.entity(entity).remove::<BreakablePropVisual>();
            continue;
        }
        commands.entity(entity).despawn();
        let hit = -(bp.initial_transform.rotation.inverse() * prop.impact_velocity)
            .normalize_or(Vec3::ONE);
        let at = (sim_res.session.world.prop_contacts.get(&bp.prop_id)).map(|p| {
            bp.initial_transform
                .to_matrix()
                .inverse()
                .transform_point3(*p)
        });
        let parts = heap
            .iter()
            .flat_map(|piece| piece.parts.iter().map(move |part| (piece, part)));
        for (i, (piece, part)) in parts.enumerate() {
            let above = piece.at.y - sim_res.session.world.sample_ground(piece.at).height;
            rubble::crumble(
                &mut commands,
                &meshes,
                (part.0, &part.1),
                hit,
                at,
                piece.down * above.max(0.0),
                bp.prop_id.wrapping_mul(31) ^ i as u32,
            );
        }
    }
}

pub fn animate_pedestrian_rig_system(
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    mut rig_q: Query<&mut PedRig>,
    arms: Query<(), With<FirstPersonPedArm>>,
    mut anim_q: Query<(&SbxAnimatedNode, &mut Transform), Without<AmbientPropAnimNode>>,
) {
    let Some(sim_res) = active_sim else { return };
    let sim = &sim_res.session;
    let on_foot = sim.player_control == ControlMode::OnFoot;
    if !on_foot && sim.remote_pedestrians.is_empty() {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    let ped = &sim.pedestrian;
    let shot = (1.0 - ped.handgun_cooldown / HANDGUN_INTERVAL).clamp(0.0, 1.0);
    let side = side_look(sim_res.look_yaw_offset) as i8;
    let own_eyes = matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood);
    for mut rig in &mut rig_q {
        if let Some(id) = rig.peer_id {
            if let Some(rp) = sim.remote_pedestrians.iter().find(|rp| rp.peer_id == id) {
                if rig.code != rp.anim {
                    (rig.code, rig.code_time) = (rp.anim, 0.);
                }
                rig.code_time += dt;
                if rp.is_dead()
                    && let Some((clip, duration)) = i82_sim::PedAnimState::Collapse.clip()
                {
                    if rig.clip != clip {
                        (rig.clip, rig.phase) = (clip, 0.0);
                    }
                    let end = if rp.grounded {
                        duration
                    } else {
                        duration * 0.5
                    };
                    rig.phase = (rig.phase + dt).min(end);
                    rig.override_duration = Some(duration);
                    rig.recoil = None;
                    continue;
                }
                if let Some(state) = i82_sim::PedAnimState::from_wire(rp.anim) {
                    let time = rig.code_time;
                    rig.pose(state, time);
                    continue;
                }
                let code = if rp.anim == 0 && !rp.grounded {
                    2
                } else {
                    rp.anim
                };
                rig.advance(code, rp.velocity, rp.yaw, dt);
            }
        } else if on_foot {
            let (state, time) = ped.shown();
            if state.clip().is_some() {
                rig.pose(state, time);
            } else {
                rig.advance(ped.wire_anim(), ped.velocity, ped.yaw, dt);
                if ped.roll_timer > 0.0 {
                    rig.phase = ROLL_DURATION - ped.roll_timer;
                }
                rig.recoil = (ped.handgun_cooldown > 0.0 && ped.roll_timer <= 0.0)
                    .then_some(shot * HANDGUN_INTERVAL);
            }
        }
    }

    for (anim, mut tf) in &mut anim_q {
        let base = anim.base_transform;
        if on_foot && arms.contains(anim.rig_root) {
            // fptaurus 0 sweeps the aim, 1/2 fire sideways and 3 fires forward.
            let (clip, at) = match (ped.handgun_cooldown > 0.0, side) {
                (true, 0) => (3, shot),
                (true, 1) => (1, shot),
                (true, _) => (2, shot),
                _ => (0, (1.0 + sim_res.ped_arm) * 0.5),
            };
            if let Some(clip) = anim.clips.get(clip) {
                *tf = sample_sbx_clip_clamped(clip, at, base);
            }
            continue;
        }
        // Only a pedestrian root owns a PedRig. Gates and ambient rigs
        // always keep their own clocks even with remote players present.
        let Ok(rig) = rig_q.get(anim.rig_root) else {
            continue;
        };
        if rig.peer_id.is_none() && !on_foot {
            continue;
        }
        // Standing, a shot is clip 23 for the whole body; the idle loop swings its arms about.
        // Running, clip 26 moves only the gun arm and the legs keep going.
        let shot_clip = rig.recoil.and_then(|elapsed| match rig.clip {
            15 | 6 if rig.peer_id.is_none() && side != 0 => match (rig.clip, side) {
                (15, 1) => Some((22, elapsed)),
                (15, _) => Some((24, elapsed)),
                (_, 1) if anim.handgun_joint => Some((25, elapsed)),
                _ if anim.handgun_joint => Some((27, elapsed)),
                _ => None,
            },
            15 => Some((ped_anim_code_to_clip(5), elapsed)),
            6 if anim.handgun_joint => Some((26, elapsed)),
            _ => None,
        });
        // 0x10097da1: clip 20 takes the arm and the head from one side to the other. Seen through
        // the player's own eyes only the separate arm turns (0x10097e60).
        if shot_clip.is_none()
            && !own_eyes
            && rig.peer_id.is_none()
            && sim_res.ped_arm != 0.0
            && (anim.handgun_joint || anim.neck_joint)
            && let Some(sweep) = anim.clips.get(20)
        {
            *tf = sample_sbx_clip_clamped(sweep, (1.0 + sim_res.ped_arm) * 0.5, base);
            continue;
        }
        if let Some((shot_clip, elapsed)) = shot_clip
            && let Some(clip) = anim.clips.get(shot_clip)
        {
            *tf = sample_sbx_clip_clamped(clip, elapsed / HANDGUN_INTERVAL, base);
            continue;
        }
        let Some(clip) = anim.clips.get(rig.clip) else {
            continue;
        };
        *tf = if let Some(dur) = rig.override_duration {
            sample_sbx_clip_clamped(clip, (rig.phase / dur.max(0.01)).clamp(0.0, 1.0), base)
        } else {
            match rig.clip {
                4 | 5 => sample_sbx_clip_clamped(clip, rig.phase / ROLL_DURATION, base),
                9 => {
                    let flight = (8.0 * ped.jump_height / i82_sim::vehicle::GRAVITY).sqrt();
                    sample_sbx_clip_clamped(clip, rig.phase / flight.max(0.01), base)
                }
                _ => sample_sbx_clip(clip, rig.phase, base),
            }
        };
        // Walking backwards, rolling and jumping: only the recoil, on top of the moving arm.
        let fire_clip = ped_anim_code_to_clip(5);
        if anim.handgun_joint
            && let Some(elapsed) = rig.recoil
            && let Some(fire) = anim.clips.get(fire_clip)
            && let Some(&(_, rest)) = fire.rotations.first()
        {
            let fired = sample_sbx_clip_clamped(fire, elapsed / HANDGUN_INTERVAL, base);
            tf.rotation = (tf.rotation * rest.inverse() * fired.rotation).normalize();
        }
    }
}

/// Notes where the head of the player's own figure is for the view from its eyes.
pub fn follow_ped_eye_system(
    active_sim: Option<ResMut<ActiveSim>>,
    sockets: Query<(Entity, &SbxEyeSocket)>,
    rigs: Query<&PedRig>,
    nodes: Query<(&Transform, &ChildOf)>,
) {
    let Some(mut sim) = active_sim else { return };
    if sim.session.player_control != ControlMode::OnFoot {
        return;
    }
    let own = sockets
        .iter()
        .find(|(_, s)| rigs.get(s.rig_root).is_ok_and(|r| r.peer_id.is_none()));
    let Some((mut node, socket)) = own else {
        return;
    };
    let mut eye = Vec3::ZERO;
    while node != socket.rig_root {
        let Ok((tf, parent)) = nodes.get(node) else {
            return;
        };
        eye = tf.transform_point(eye);
        node = parent.parent();
    }
    sim.ped_eye = Some(eye);
}

pub fn step_flying_debris_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    mut q: Query<(Entity, &mut FlyingDebris, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut debris, mut tf) in &mut q {
        debris.age += dt;
        if debris.age >= debris.max_age {
            commands.entity(entity).despawn();
            continue;
        }
        let prev_pos = tf.translation;
        let step_y = debris.velocity.y * dt - 0.5 * 19.6 * dt * dt;
        debris.velocity.y -= 19.6 * dt;
        tf.translation.x += debris.velocity.x * dt;
        tf.translation.y += step_y;
        tf.translation.z += debris.velocity.z * dt;
        let ang_step = debris.angular_velocity * dt;
        if ang_step.length_squared() > 1e-6 {
            tf.rotation = (Quat::from_scaled_axis(ang_step) * tf.rotation).normalize();
        }
        // 0x1006cf1e: the ground is looked up anew below every piece, or it floats beside a hill.
        if debris.velocity != Vec3::ZERO
            && let Some(sim) = &sim
        {
            debris.floor_y = wrecks::floor(&sim.session, tf.translation);
        }
        if tf.translation.y < debris.floor_y + 0.12 && debris.velocity.y > 0.0 {
            // 0x1006cf57: a hillside turns it back.
            (debris.velocity.x, debris.velocity.z) = (-debris.velocity.x, -debris.velocity.z);
        } else if tf.translation.y < debris.floor_y + 0.12 {
            tf.translation.y = debris.floor_y + 0.12;
            // Retail 0x1006cf2f..0x1006d038: multiply vertical speed by -0.5; halt movement and
            // switch chunk emitter to residual smoke-only (0x1006d02e -> 0x1006d340) below 5.0 m/s.
            let rebound_y = -debris.velocity.y * 0.5;
            if rebound_y >= 5.0 {
                debris.velocity.y = rebound_y;
            } else {
                debris.velocity = Vec3::ZERO;
                debris.angular_velocity = Vec3::ZERO;
                debris.emit_fire_smoke = false;
            }
        }
        if debris.emit_fire_smoke {
            // Retail DLL 0x1006c934 / 0x10185ea0 (R8): emit one pfx_oilfire.tga puff per 1.5 m
            // of accumulated chunk travel (2.0 +- 0.5 s life, 1.2 -> 2.4 m, vy = 2, ay = 0).
            // 0x10186254: nothing for less than a centimetre, and each puff sits on the path.
            let moved = (tf.translation - prev_pos).length();
            if moved >= 0.01 {
                debris.travel_accum += moved;
            }
            let mut emitted = 0u32;
            while moved >= 0.01 && debris.travel_accum >= 1.5 && emitted < 3 {
                debris.travel_accum -= 1.5;
                emitted += 1;
                let back = (debris.travel_accum / moved).min(1.0);
                let at = tf.translation.lerp(prev_pos, back);
                let puff = if debris.smoke_only {
                    crate::puffs::soot
                } else {
                    crate::puffs::fire
                };
                puff(&mut commands, at, Vec3::Y * 2.0);
            }
        }
    }
}

/// Retail DLL `0x100c08d0` / `0x10096330` / `0x10075f30` (M1): project floating 3D name labels
/// over multiplayer/melee vehicles, on-foot pedestrians, and Capture the Trout team bases.
#[allow(clippy::type_complexity)]
/// How large a car's bounding sphere is on the screen, in HUD pixels (`0x10153c40`).
fn projected_radius_px(camera: &Camera, cam: &GlobalTransform, at: Vec3, radius: f32) -> f32 {
    let depth = (at - cam.translation()).dot(cam.forward().into()).max(0.1);
    let view = camera
        .logical_viewport_size()
        .unwrap_or(Vec2::new(1280.0, 720.0));
    let ui = i82_ui::retail_hud_ui_scale(view.x, view.y).max(0.38);
    let focal = view.y * 0.5 * camera.clip_from_view().y_axis.y;
    (focal * radius / (depth * ui)).clamp(23.0, 150.0)
}

pub fn sync_world_name_labels_system(
    active_sim: Option<Res<ActiveSim>>,
    mut world_labels: Option<ResMut<WorldNameLabels>>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    cam_q: Query<
        (&Camera, &GlobalTransform),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
        ),
    >,
) {
    let Some(wl) = world_labels.as_deref_mut() else {
        return;
    };
    wl.labels.clear();
    let (Some(sim_res), Ok((camera, cam_gtf))) = (active_sim, cam_q.single()) else {
        return;
    };
    let sim = &sim_res.session;
    let show_names = sim.mission_runtime.is_none() && sim_res.free_eye.is_none();
    if !show_names {
        return;
    }
    let cam_pos = cam_gtf.translation();
    let mut entries: Vec<(f32, WorldNameLabel)> = Vec::new();
    let thoughts = shell.is_some_and(|s| s.bot_thoughts);
    let local_veh_id = sim.player_vehicle_index().map(|i| sim.vehicles[i].id);
    let hide_local = sim_res.cam_mode == CameraMode::Chase || sim_res.from_inside();
    for v in &sim.vehicles {
        if hide_local && Some(v.id) == local_veh_id {
            continue;
        }
        let Some(label) = sim.world_label_for_vehicle(v.id) else {
            continue;
        };
        let world_pt = v.position + v.rotation * v.spec.bbox_center;
        let xz_dist = Vec2::new(world_pt.x - cam_pos.x, world_pt.z - cam_pos.z).length();
        if xz_dist >= 300.0 {
            continue;
        }
        let dist = (world_pt - cam_pos).length();
        if let Some(ndc) = camera.world_to_ndc(cam_gtf, world_pt)
            && ndc.z > 0.0
            && ndc.x.abs() <= 0.96
            && ndc.y.abs() <= 0.92
            && (label.at_near_plane || !sim.label_hidden(cam_pos, world_pt))
        {
            entries.push((
                dist,
                WorldNameLabel {
                    text: match sim.bot_thought(v.id).filter(|_| thoughts) {
                        Some(plan) => format!("{}  {plan}", label.text),
                        None => label.text.to_string(),
                    },
                    screen_norm: [(ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5],
                    color: world_label_team_color(label.palette_index),
                    font_size: world_label_font_size(dist),
                    // 0x100c0bba: the text stands on this line above the car's middle.
                    y_offset_px: -(2.0
                        + 0.5333
                            * projected_radius_px(camera, cam_gtf, world_pt, v.spec.view_radius)),
                },
            ));
        }
    }
    for rp in &sim.remote_pedestrians {
        let Some(label) = sim.world_label_for_pedestrian(rp.peer_id) else {
            continue;
        };
        let world_pt = rp.position + Vec3::Y * 2.45;
        let xz_dist = Vec2::new(world_pt.x - cam_pos.x, world_pt.z - cam_pos.z).length();
        if xz_dist >= 300.0 {
            continue;
        }
        let dist = (world_pt - cam_pos).length();
        if let Some(ndc) = camera.world_to_ndc(cam_gtf, world_pt)
            && ndc.z > 0.0
            && ndc.x.abs() <= 0.96
            && ndc.y.abs() <= 0.92
        {
            entries.push((
                dist,
                WorldNameLabel {
                    text: label.text.to_string(),
                    screen_norm: [(ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5],
                    color: world_label_team_color(label.palette_index),
                    font_size: world_label_font_size(dist),
                    y_offset_px: 0.0,
                },
            ));
        }
    }
    for base in &sim.world.trout_zones {
        let Some(label) = sim.world_label_for_base(base.team) else {
            continue;
        };
        let world_pt = base.position + Vec3::Y * 6.5;
        let dist = (world_pt - cam_pos).length();
        if dist > 380.0 {
            continue;
        }
        if let Some(ndc) = camera.world_to_ndc(cam_gtf, world_pt)
            && ndc.z > 0.0
            && ndc.x.abs() <= 0.96
            && ndc.y.abs() <= 0.92
        {
            entries.push((
                dist,
                WorldNameLabel {
                    text: label.text.to_string(),
                    screen_norm: [(ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5],
                    color: world_label_team_color(label.palette_index),
                    font_size: world_label_font_size(dist * 0.75),
                    y_offset_px: 0.0,
                },
            ));
        }
    }
    entries.sort_by(|a, b| a.0.total_cmp(&b.0));
    wl.labels = entries.into_iter().take(16).map(|(_, l)| l).collect();
}

/// Whether a car stands between the two points. One that `from` is inside of does not count.
fn crosses_car(v: &VehicleState, from: Vec3, to: Vec3) -> bool {
    let inverse = v.rotation.inverse();
    let (a, b) = (inverse * (from - v.position), inverse * (to - v.position));
    let half = Vec3::new(v.spec.half_width, v.spec.half_height, v.spec.half_length);
    let inside = |p: Vec3| p.abs().cmplt(half).all();
    !inside(a) && (1..20).any(|i| inside(a.lerp(b, i as f32 / 20.0)))
}

/// A lamp less than 32 m ahead of the camera throws lens ghosts, at full strength up to 16 m
/// (`0x1008ca9d..0x1008cb12`). `straight` is how squarely the lamp faces the camera.
fn add_lamp_flare(
    flare: &mut LensFlareOverlayState,
    session: &SimSession,
    camera: &Camera,
    cam_gtf: &GlobalTransform,
    lamp: Vec3,
    straight: f32,
    own_car: Option<u32>,
) {
    let cam = cam_gtf.translation();
    let depth = (lamp - cam).dot(cam_gtf.forward().into());
    if straight <= 0.0 || !(2.0..32.0).contains(&depth) {
        return;
    }
    let Some(ndc) = camera.world_to_ndc(cam_gtf, lamp) else {
        return;
    };
    if ndc.x.abs() > 1.0 || ndc.y.abs() > 1.0 {
        return;
    }
    let hidden = session.world.solid_ray_fraction(cam, lamp).is_some()
        || (1..=6).any(|step| {
            let p = cam.lerp(lamp, step as f32 / 7.0);
            p.y < session.world.sample_ground(p).height
        })
        || session
            .vehicles
            .iter()
            .any(|v| Some(v.id) != own_car && v.is_active() && crosses_car(v, cam, lamp));
    if !hidden {
        let at = [(ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5];
        flare
            .lamps
            .push((at, straight * ((32.0 - depth) / 16.0).min(1.0)));
    }
}

/// The ghosts of the lamps near the camera, and those of the sun in Enhanced graphics.
#[allow(clippy::type_complexity)]
pub fn sync_lens_flare_overlay_system(
    active_sim: Option<Res<ActiveSim>>,
    mut flare: Option<ResMut<LensFlareOverlayState>>,
    cam_q: Query<
        (&Camera, &GlobalTransform),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
        ),
    >,
    sun_q: Query<(&DirectionalLight, &GlobalTransform)>,
    street_lamps: Query<(&GlobalTransform, &StreetLampGlow, &ViewVisibility)>,
    render_cfg: Res<I82RenderConfig>,
) {
    let Some(flare) = flare.as_deref_mut() else {
        return;
    };
    flare.sun_screen_norm = None;
    flare.intensity = 0.0;
    if !flare.enabled {
        flare.lamps.clear();
        return;
    }
    let (Some(sim_res), Ok((camera, cam_gtf))) = (active_sim, cam_q.single()) else {
        return;
    };
    let cam_pos = cam_gtf.translation();
    let cam_fwd = cam_gtf.forward().as_vec3().normalize_or_zero();

    // 0x1010c868: street lamps throw them as headlights do, traffic lights do not.
    for (glow, lamp, vis) in &street_lamps {
        if lamp.seen && vis.get() {
            let pos = glow.translation();
            add_lamp_flare(flare, &sim_res.session, camera, cam_gtf, pos, 1.0, None);
        }
    }
    flare.lamps.sort_by(|a, b| b.1.total_cmp(&a.1));
    flare.lamps.truncate(MAX_LAMP_FLARES);

    // The original gives the sun no flare.
    if !render_cfg.enhanced_lighting {
        return;
    }
    // Pick the brightest directional light (the arena sun).
    let Some((sun_light, sun_gtf)) = sun_q
        .iter()
        .max_by(|a, b| a.0.illuminance.total_cmp(&b.0.illuminance))
    else {
        return;
    };
    // Retail NR1/R5: Classic 1999 sun illuminance sits around 1,200..2,670 lux (Enhanced ~8,000..18,000).
    if sun_light.illuminance < 900.0 {
        return;
    }
    let to_sun = sun_gtf.back().as_vec3().normalize_or_zero();
    if to_sun.y < 0.03 {
        return;
    }
    let align = cam_fwd.dot(to_sun);
    if align < 0.35 {
        return;
    }
    // Retail R5: march along the sightline toward the sun checking BOTH terrain height and
    // solid buildings/bridges so mountains, hangars, and overhangs occlude the sun flare.
    for step in 1..=16 {
        let dist = if step <= 6 {
            step as f32 * 14.0
        } else {
            84.0 + (step - 6) as f32 * 42.0
        };
        let sample_pt = cam_pos + to_sun * dist;
        let ground = sim_res.session.world.sample_ground(sample_pt);
        if sample_pt.y < ground.height + 0.5 {
            return;
        }
        if step <= 8
            && sim_res
                .session
                .world
                .resolve_horizontal_collision(sample_pt, 0.35, 0.7)
                .is_some()
        {
            return;
        }
    }
    let far_sun = cam_pos + to_sun * 4000.0;
    let Some(ndc) = camera.world_to_ndc(cam_gtf, far_sun) else {
        return;
    };
    if ndc.z <= 0.0 || ndc.x.abs() > 1.12 || ndc.y.abs() > 1.12 {
        return;
    }
    let sx = (ndc.x + 1.0) * 0.5;
    let sy = (1.0 - ndc.y) * 0.5;
    // Retail DLL 0x1008cae1..0x1008cb12: intensity ramps down smoothly away from screen center.
    let edge_dist = ((sx - 0.5).hypot(sy - 0.5) / 0.72).clamp(0.0, 1.0);
    let edge_fade = (1.0 - edge_dist * 0.65).clamp(0.0, 1.0);
    let daylight = if sun_light.illuminance <= 7000.0 {
        ((sun_light.illuminance - 1350.0) / 2700.0).clamp(0.0, 1.0)
    } else {
        ((sun_light.illuminance - 3500.0) / 14000.0).clamp(0.0, 1.0)
    };
    flare.sun_screen_norm = Some([sx, sy]);
    flare.intensity =
        (((align - 0.35) / 0.65).clamp(0.0, 1.0) * edge_fade * daylight).clamp(0.0, 1.0);
}

/// Per-vehicle mutable CPU+GPU paint buffer for retail `paintdmg.tga` dent stamping (`0x1006b6b0`, R2).
pub struct VehiclePaintCanvas {
    pub paint_name: String,
    pub width: u32,
    pub height: u32,
    pub base_rgba: Vec<u8>,
    pub current_rgba: Vec<u8>,
    pub image_handle: Handle<Image>,
    pub material_handle: Handle<StandardMaterial>,
    pub applied_generation: u32,
    pub dirty_dents: u32,
}

/// Resource storing the decoded retail `paintdmg.tga` 32x32 stamp and active per-vehicle paint canvases.
#[derive(Resource, Default)]
pub struct VehiclePaintDamageState {
    pub stamp_loaded: bool,
    pub stamp_w: usize,
    pub stamp_h: usize,
    pub stamp_rgba: Vec<u8>,
    pub canvases: HashMap<Entity, VehiclePaintCanvas>,
    /// New materials on their way to the graphics card, and for how many pictures yet. A body
    /// that got one at once would be missing from the next picture.
    arriving: Vec<(Entity, Handle<StandardMaterial>, u8)>,
}

impl VehiclePaintDamageState {
    pub fn ensure_stamp_loaded(&mut self, vfs: &dyn VfsProvider) -> bool {
        if self.stamp_loaded {
            return !self.stamp_rgba.is_empty();
        }
        self.stamp_loaded = true;
        if let Some((w, h, rgba)) = decode_raw_rgba_for_paint("paintdmg.tga", vfs) {
            self.stamp_w = w as usize;
            self.stamp_h = h as usize;
            self.stamp_rgba = rgba;
        }
        !self.stamp_rgba.is_empty()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stamp_vehicle_entity(
        &mut self,
        veh_entity: Entity,
        surface: &VehiclePaintSurface,
        paint_generation: u32,
        local_point: Vec3,
        local_normal: Vec3,
        anisotropic: bool,
        vfs: &dyn VfsProvider,
        children_q: &Query<&Children>,
        paint_mesh_q: &mut Query<&mut MeshMaterial3d<StandardMaterial>, With<VehiclePaintMesh>>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> bool {
        if !self.ensure_stamp_loaded(vfs) {
            return false;
        }
        let Some([u, v]) = raycast_bdy_paint_uv(&surface.bdy_triangles, local_point, local_normal)
        else {
            return false;
        };

        // Ensure this vehicle entity owns a cloned paint material + image canvas.
        if let std::collections::hash_map::Entry::Vacant(slot) = self.canvases.entry(veh_entity) {
            let Some((w, h, mut base_rgba)) = decode_raw_rgba_for_paint(&surface.paint_name, vfs)
            else {
                return false;
            };
            // Find the existing StandardMaterial on any painted body child to clone its PBR settings.
            let mut template_mat: Option<StandardMaterial> = None;
            let mut stack = vec![veh_entity];
            let mut painted_entities = Vec::new();
            while let Some(e) = stack.pop() {
                if let Ok(mat_ref) = paint_mesh_q.get(e) {
                    painted_entities.push(e);
                    if template_mat.is_none()
                        && let Some(m) = materials.get(&mat_ref.0)
                    {
                        template_mat = Some(m.clone());
                    }
                }
                if let Ok(kids) = children_q.get(e) {
                    for kid in kids.iter() {
                        stack.push(kid);
                    }
                }
            }
            if painted_entities.is_empty() {
                return false;
            }
            // The raw sheet still has the black arches that a detailed car cuts out for real.
            if let Some(sheet) = &surface.detailed_sheet
                && sheet.len() == base_rgba.len()
            {
                // Alpha stays: it tells the stamp which pixels are paint and which are chrome.
                for (to, from) in base_rgba.chunks_exact_mut(4).zip(sheet.chunks_exact(4)) {
                    to[..3].copy_from_slice(&from[..3]);
                }
            }
            let img = build_opaque_paint_image_from_rgba(w, h, &base_rgba, anisotropic);
            let img_h = images.add(img);
            let mut cloned_mat = template_mat.unwrap_or_else(|| StandardMaterial {
                base_color: Color::WHITE,
                ..default()
            });
            cloned_mat.base_color_texture = Some(img_h.clone());
            let mat_h = materials.add(cloned_mat);
            self.arriving
                .extend((painted_entities.into_iter()).map(|e| (e, mat_h.clone(), 3)));
            slot.insert(VehiclePaintCanvas {
                paint_name: surface.paint_name.clone(),
                width: w,
                height: h,
                current_rgba: base_rgba.clone(),
                base_rgba,
                image_handle: img_h,
                material_handle: mat_h,
                applied_generation: paint_generation,
                dirty_dents: 0,
            });
        }

        let Some(canvas) = self.canvases.get_mut(&veh_entity) else {
            return false;
        };
        let changed = stamp_paint_damage_rgba(
            &mut canvas.current_rgba,
            canvas.width as usize,
            canvas.height as usize,
            &self.stamp_rgba,
            self.stamp_w,
            self.stamp_h,
            u,
            v,
        );
        if changed {
            canvas.dirty_dents = canvas.dirty_dents.saturating_add(1);
            if let Some(mut img) = images.get_mut(&canvas.image_handle) {
                *img = build_opaque_paint_image_from_rgba(
                    canvas.width,
                    canvas.height,
                    &canvas.current_rgba,
                    anisotropic,
                );
            }
        }
        changed
    }

    pub fn reset_if_generation_changed(
        &mut self,
        veh_entity: Entity,
        paint_generation: u32,
        anisotropic: bool,
        images: &mut Assets<Image>,
    ) {
        let Some(canvas) = self.canvases.get_mut(&veh_entity) else {
            return;
        };
        if canvas.applied_generation == paint_generation {
            return;
        }
        canvas.applied_generation = paint_generation;
        if canvas.dirty_dents > 0 {
            canvas.current_rgba.copy_from_slice(&canvas.base_rgba);
            canvas.dirty_dents = 0;
            if let Some(mut img) = images.get_mut(&canvas.image_handle) {
                *img = build_opaque_paint_image_from_rgba(
                    canvas.width,
                    canvas.height,
                    &canvas.current_rgba,
                    anisotropic,
                );
            }
        }
    }
}

/// Active timer state for periodic `H4` score ticker and `H5` SALVAGE cash banners.
#[derive(Resource, Default)]
pub struct RetailHudOverlayTimers {
    pub score_ticker_text: String,
    pub score_ticker_timer: f32,
}

fn unpack_argb_color(argb: u32) -> Color {
    let a = ((argb >> 24) & 0xff) as u8;
    let r = ((argb >> 16) & 0xff) as u8;
    let g = ((argb >> 8) & 0xff) as u8;
    let b = (argb & 0xff) as u8;
    Color::srgba_u8(r, g, b, a)
}

/// Wave 142A/B (H4/H5): feeds the periodic 30s retail score ticker and live animated Scored-mode
/// `SALVAGE` / `BAD FORM` / `TOTAL` cash banner from `SimSession` into `i82_ui::RetailHudOverlays`.
pub fn sync_retail_hud_overlays_system(
    time: Res<Time>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut timers: Option<ResMut<RetailHudOverlayTimers>>,
    mut overlays: Option<ResMut<RetailHudOverlays>>,
) {
    let (Some(sim_res), Some(timers), Some(overlays)) = (
        active_sim.as_deref_mut(),
        timers.as_deref_mut(),
        overlays.as_deref_mut(),
    ) else {
        return;
    };
    if let Some(ticker) = sim_res.pending_score_ticker.take() {
        timers.score_ticker_text = ticker;
        timers.score_ticker_timer = 8.0;
    } else if timers.score_ticker_timer > 0.0 {
        timers.score_ticker_timer = (timers.score_ticker_timer - time.delta_secs()).max(0.0);
    }
    overlays.score_ticker =
        if timers.score_ticker_timer > 0.0 && !timers.score_ticker_text.is_empty() {
            Some(timers.score_ticker_text.clone())
        } else {
            None
        };

    if let Some(sh) = sim_res.session.salvage_hud() {
        let color = unpack_argb_color(sh.argb);
        let label = sh.label.trim().to_string();
        let amount = sh.amount.trim().to_string();
        overlays.salvage_banner = Some((format!("{label}  {amount}"), color));
        overlays.salvage_label = (!label.is_empty()).then_some(label);
        overlays.salvage_amount = (!amount.is_empty()).then_some(amount);
        overlays.salvage_color = color;
    } else {
        overlays.salvage_banner = None;
        overlays.salvage_label = None;
        overlays.salvage_amount = None;
    }
}

/// Wave 142A/B (R2): consumes per-step `PaintDentHit` records from `SimSession` and stamps
/// retail `paintdmg.tga` dents onto each vehicle's private paint canvas (`0x1006b6b0`, `0x1017d520`),
/// restoring pristine paint whenever `paint_generation` increments (respawn/regen/model swap).
#[allow(clippy::too_many_arguments)]
pub fn sync_vehicle_paint_damage_system(
    mut active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    render_cfg: Res<I82RenderConfig>,
    mut paint_damage: Option<ResMut<VehiclePaintDamageState>>,
    veh_q: Query<(Entity, &SimVehicleVisual, Option<&VehiclePaintSurface>)>,
    children_q: Query<&Children>,
    mut paint_mesh_q: Query<&mut MeshMaterial3d<StandardMaterial>, With<VehiclePaintMesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let (Some(sim_res), Some(paint_damage)) =
        (active_sim.as_deref_mut(), paint_damage.as_deref_mut())
    else {
        return;
    };
    paint_damage.arriving.retain_mut(|(part, material, left)| {
        *left -= 1;
        if *left == 0
            && let Ok(mut worn) = paint_mesh_q.get_mut(*part)
        {
            worn.0 = material.clone();
        }
        *left > 0
    });
    let mut pending = std::mem::take(&mut sim_res.pending_paint_dents);
    let mut live_entities: HashMap<u32, (Entity, Option<&VehiclePaintSurface>)> = HashMap::new();
    for (ent, vis, surf) in &veh_q {
        live_entities.insert(vis.vehicle_id, (ent, surf));
    }
    // Prune canvases for despawned/rebuilt vehicle entities or changed paint names.
    paint_damage.canvases.retain(|ent, canvas| {
        veh_q.get(*ent).is_ok_and(|(_, _, surf)| {
            surf.is_some_and(|s| s.paint_name.eq_ignore_ascii_case(&canvas.paint_name))
        })
    });

    let aniso = render_cfg.anisotropic_filtering;
    for v in &sim_res.session.vehicles {
        if let Some(&(ent, _)) = live_entities.get(&v.id) {
            paint_damage.reset_if_generation_changed(ent, v.paint_generation, aniso, &mut images);
            // A model built anew, by a load or for another gun, gets its old marks back.
            if !v.destroyed
                && !paint_damage.canvases.contains_key(&ent)
                && let Some((paint, hits)) = sim_res.paint_hits.get(&v.body_id())
                && *paint == v.paint_generation
            {
                pending.retain(|(id, _)| *id != v.id);
                pending.extend(hits.iter().map(|hit| (v.id, *hit)));
            }
        }
    }

    if pending.is_empty() {
        return;
    }
    for (veh_id, hit) in pending {
        let Some(&(ent, Some(surface))) = live_entities.get(&veh_id) else {
            continue;
        };
        let paint_gen = sim_res
            .session
            .vehicles
            .iter()
            .find(|v| v.id == veh_id)
            .map(|v| v.paint_generation)
            .unwrap_or(0);
        paint_damage.stamp_vehicle_entity(
            ent,
            surface,
            paint_gen,
            hit.local_point,
            hit.local_normal,
            aniso,
            vfs.provider.as_ref(),
            &children_q,
            &mut paint_mesh_q,
            &mut materials,
            &mut images,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_vfx_and_extras_system(
    mut commands: Commands,
    (time, active_sim, vfx, mut hud_state, mut target_overlay, mut bursts_done): (
        Res<Time>,
        Option<ResMut<ActiveSim>>,
        Option<Res<VfxAssets>>,
        Option<ResMut<HudState>>,
        Option<ResMut<i82_ui::RetailTargetOverlay>>,
        Local<u64>,
    ),
    cam_q: Query<
        (&Camera, &GlobalTransform),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
        ),
    >,
    mut part_q: Query<
        (
            Entity,
            &mut ParticleVfx,
            &mut Transform,
            Option<&AnimatedXplna>,
            Option<&SpinningParticle>,
            Option<&mut RadialExplosionParentVfx>,
            Option<&mut MeshMaterial3d<StandardMaterial>>,
        ),
        Without<ScorchDecalVfx>,
    >,
    mut scorch_q: Query<(Entity, &mut ScorchDecalVfx), Without<ParticleVfx>>,
    mut vpit_q: Query<
        (&ChildOf, &mut Visibility),
        (
            With<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<TrafficLightLens>,
        ),
    >,
    mut ext_body_q: Query<
        (&ChildOf, &mut Visibility),
        (
            With<VehicleExteriorBody>,
            Without<VehicleCockpitVpit>,
            Without<TrafficLightLens>,
        ),
    >,
    mut traffic_light_q: Query<
        (
            &TrafficLightVisual,
            &mut PointLight,
            &GlobalTransform,
            &mut Visibility,
        ),
        (
            Without<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<TrafficLightLens>,
            Without<VehicleHeadlightProjector>,
        ),
    >,
    mut traffic_lens_q: Query<
        (&TrafficLightLens, &mut Visibility),
        (
            Without<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<TrafficLightVisual>,
            Without<VehicleHeadlightProjector>,
        ),
    >,
    mut light_q: Query<
        (&ChildOf, &mut SpotLight, &mut Visibility),
        (
            With<VehicleHeadlightProjector>,
            Without<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<TrafficLightLens>,
            Without<TrafficLightVisual>,
        ),
    >,
    mut turret_q: Query<
        (Entity, &ChildOf, &mut i82_render::MountedGun),
        (Without<ParticleVfx>, Without<ScorchDecalVfx>),
    >,
    mut gun_part_q: Query<
        (&i82_render::GunPart, &mut Transform),
        (Without<ParticleVfx>, Without<ScorchDecalVfx>),
    >,
    veh_vis_q: Query<(Entity, &SimVehicleVisual)>,
) {
    let dt = time.delta_secs().min(0.05);
    let (cam_rot, cam_pos) = cam_q
        .single()
        .ok()
        .map(|(_, gtf)| {
            let (_, r, t) = gtf.to_scale_rotation_translation();
            (r, t)
        })
        .unwrap_or((Quat::IDENTITY, Vec3::ZERO));
    // Wave 220: enforce a hard global ParticleVfx cap (160 on WebGL2 wasm32, 480 on Native) so
    // long 12-car firefights on Vegas/t01 never balloon draw calls or exhaust browser memory.
    let max_particles: usize = if cfg!(target_arch = "wasm32") {
        160
    } else {
        480
    };
    let mut live_particles: usize = 0;
    for (e, mut p, mut tf, is_xplna, spin, maybe_radial, mut maybe_mat) in &mut part_q {
        p.age += dt;
        if p.age >= p.max_age || live_particles >= max_particles {
            commands.entity(e).despawn();
            continue;
        }
        live_particles += 1;
        if let Some(ref radial) = maybe_radial {
            let max_age = p.max_age.max(0.01);
            p.velocity -= (radial.initial_velocity / max_age) * dt;
        }
        p.velocity.y -= p.gravity * dt;
        tf.translation += p.velocity * dt;
        tf.rotation = if let Some(sp) = spin {
            cam_rot * Quat::from_rotation_z(sp.phase + p.age * sp.rate)
        } else {
            cam_rot
        };
        let t = (p.age / p.max_age).clamp(0.0, 0.999);
        tf.scale = Vec3::splat(p.start_scale + (p.end_scale - p.start_scale) * t);
        if let (Some(mut radial), Some(mat), Some(vfx_a)) =
            (maybe_radial, maybe_mat.as_mut(), vfx.as_deref())
        {
            mat.0 = vfx_a.oil_fire_fade_mats[retail_fire_column_fade_bucket(t)].clone();
            radial.emit_accum += dt;
            if radial.emit_accum >= 0.1 {
                radial.emit_accum -= 0.1;
                crate::puffs::fire(&mut commands, tf.translation, Vec3::Y * 2.0);
            }
        } else if is_xplna.is_some()
            && let (Some(mat), Some(vfx_a)) = (maybe_mat.as_mut(), vfx.as_deref())
        {
            let frame = ((t * 8.0) as usize).min(7);
            mat.0 = vfx_a.xplna_mats[frame].clone();
        }
    }
    for (e, mut scorch) in &mut scorch_q {
        scorch.age += dt;
        if scorch.age >= scorch.max_age {
            commands.entity(e).despawn();
        }
    }

    let Some(mut sim_res) = active_sim else {
        return;
    };
    let pending_wakes = std::mem::take(&mut sim_res.pending_water_wakes);
    let sim = &sim_res.session;

    let show_vpit = sim_res.cam_mode == CameraMode::Interior
        && sim.player_control != ControlMode::OnFoot
        && !match_end_view_active(sim);
    let player_veh_ent = sim
        .player_vehicle_index()
        .map(|i| sim.vehicles[i].id)
        .and_then(|pid| {
            veh_vis_q
                .iter()
                .find(|(_, v)| v.vehicle_id == pid)
                .map(|(e, _)| e)
        });
    for (parent, mut vis) in &mut vpit_q {
        vis.set_if_neq(if show_vpit && Some(parent.parent()) == player_veh_ent {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    for (parent, mut vis) in &mut ext_body_q {
        vis.set_if_neq(if show_vpit && Some(parent.parent()) == player_veh_ent {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    // Retail m05 Vegas 36.0s traffic signal cycle: 15s Green -> 3s Yellow -> 18s Red (0x100b9124).
    // Wave 220/224: cull distant (>65m) traffic-signal PointLights and avoid spurious Changed
    // writes when neither visibility nor signal color changed this frame.
    const TRAFFIC_LIGHT_CULL_DIST_SQ: f32 = 65.0 * 65.0;
    for (tl, mut pl, gtf, mut lvis) in &mut traffic_light_q {
        let near = gtf.translation().distance_squared(cam_pos) <= TRAFFIC_LIGHT_CULL_DIST_SQ;
        lvis.set_if_neq(if near {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        if !near {
            continue;
        }
        let phase = (sim.sim_time + tl.phase_offset) % 36.0;
        let want_color = if phase < 15.0 {
            Color::srgb(0.15, 1.0, 0.25)
        } else if phase < 18.0 {
            Color::srgb(1.0, 0.85, 0.12)
        } else {
            Color::srgb(1.0, 0.14, 0.12)
        };
        if pl.color != want_color {
            pl.color = want_color;
        }
    }
    for (lens, mut vis) in &mut traffic_lens_q {
        let phase = (sim.sim_time + lens.phase_offset) % 36.0;
        let active_state: u8 = if phase < 15.0 {
            0
        } else if phase < 18.0 {
            1
        } else {
            2
        };
        vis.set_if_neq(if lens.signal_state == active_state {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let local_veh_id = sim.player_vehicle_index().map(|i| sim.vehicles[i].id);
    for (parent, mut spot, mut svis) in &mut light_q {
        // Retail DLL 0x1006a63e / 0x1006a767 / 0x10110018 (R4): projected beam at SBX HLGTL is
        // active ONLY on the local player vehicle when v.headlights_lit() is true; when switched
        // off, each 50 ms take 8, 10 and 12 times dt of what is left of red, green and blue.
        // Wave 220/224: hide inactive SpotLights and only mark Changed when values move.
        let on = veh_vis_q.get(parent.parent()).ok().is_some_and(|(_, sv)| {
            Some(sv.vehicle_id) == local_veh_id
                && sim
                    .vehicles
                    .iter()
                    .find(|v| v.id == sv.vehicle_id)
                    .is_some_and(|v| v.headlights_lit())
        });
        if on {
            if spot.color != Color::WHITE {
                spot.color = Color::WHITE;
            }
            if spot.intensity != i82_render::headlight::BEAM_INTENSITY {
                spot.intensity = i82_render::headlight::BEAM_INTENSITY;
            }
            svis.set_if_neq(Visibility::Inherited);
        } else if spot.intensity > 0.0 {
            let mut rgb = spot.color.to_srgba().to_vec3();
            let mut rest = dt;
            while rest > 0.0 {
                let step = rest.min(0.05);
                rgb *= 1.0 - step * Vec3::new(8.0, 10.0, 12.0);
                rest -= step;
            }
            if rgb.max_element() < 2.0 / 255.0 {
                spot.color = Color::WHITE;
                spot.intensity = 0.0;
                svis.set_if_neq(Visibility::Hidden);
            } else {
                spot.color = Color::srgb(rgb.x, rgb.y, rgb.z);
                svis.set_if_neq(Visibility::Inherited);
            }
        } else {
            svis.set_if_neq(Visibility::Hidden);
        }
    }

    if let (Some(hud), Ok((camera, cam_gtf))) = (hud_state.as_deref_mut(), cam_q.single()) {
        // Neither a scripted scene nor the free eye shows a target, nor do the dead have one.
        let watched = sim_res.scene.playing()
            || sim.awaiting_respawn()
            || sim_res.free_eye.is_some()
            || hud.show_scoreboard
            || hud.show_wireframe_map;
        if let Some(tid) = sim.target_lock.targeted_vehicle_id
            && let Some(tgt) = sim.target_body(tid).filter(|v| !v.destroyed && !watched)
        {
            hud.target_internal_frac =
                (tgt.internal / tgt.spec.max_internal.max(1.0)).clamp(0.0, 1.0);
            hud.target_armor_frac = (tgt.armor / tgt.spec.max_armor.max(1.0)).clamp(0.0, 1.0);
            // Retail 0x10153b6e projects the body's bounding sphere.
            let world_pt = tgt.position + tgt.rotation * tgt.spec.bbox_center;
            let (x, y, seen) = place_in_view(camera, cam_gtf, world_pt);
            if seen {
                hud.target_screen_norm = Some([(x + 1.0) * 0.5, (1.0 - y) * 0.5]);
                hud.target_offscreen_dir = None;
                // Retail NH5 (`0x10153c40..0x10153ed8`): projected box radius clamped 23..150 px,
                // normalized by UiScale so high-DPI / 1080p viewports do not double-scale.
                let proj_r = projected_radius_px(camera, cam_gtf, world_pt, tgt.spec.view_radius);
                if let Some(tov) = target_overlay.as_deref_mut() {
                    tov.projected_radius_px = proj_r;
                    tov.label_y_offset_px = -(16.0 + 0.5333 * proj_r);
                }
            } else {
                hud.target_screen_norm = None;
                hud.target_offscreen_dir = Some([x.clamp(-1.0, 1.0), (-y).clamp(-1.0, 1.0)]);
                if let Some(tov) = target_overlay.as_deref_mut() {
                    tov.projected_radius_px = 0.0;
                }
            }
        } else {
            hud.target_screen_norm = None;
            hud.target_offscreen_dir = None;
            if let Some(tov) = target_overlay.as_deref_mut() {
                tov.projected_radius_px = 0.0;
            }
        }
        // Ours: in a race the arrow shows the way to the next gate.
        if !watched && let Some((gate, _)) = next_race_gate(sim) {
            let (x, y, seen) = place_in_view(camera, cam_gtf, gate);
            hud.target_offscreen_dir = (!seen).then(|| [x.clamp(-1.0, 1.0), (-y).clamp(-1.0, 1.0)]);
        }
    }

    // Retail T-1: turrets follow their slewed yaw and pitch, and every shot starts the gun's own
    // animation again.
    let mut posed: HashMap<Entity, (f32, Quat)> = HashMap::new();
    for (gun_entity, parent, mut gun) in &mut turret_q {
        let Some(slot) = (veh_vis_q.get(parent.parent()).ok())
            .and_then(|(_, vis)| sim.vehicles.iter().position(|v| v.id == vis.vehicle_id))
            .and_then(|i| sim.vehicle_weapons.get(i)?.get(gun.slot_index))
        else {
            continue;
        };
        gun.since += dt;
        if gun
            .shots
            .replace(slot.shots)
            .is_some_and(|n| n != slot.shots)
        {
            gun.since = 0.0;
        }
        let turn = if slot.turreted {
            let turn =
                Quat::from_rotation_y(slot.turret_yaw) * Quat::from_rotation_x(-slot.turret_pitch);
            gun.base_rotation.inverse() * turn * gun.base_rotation
        } else {
            Quat::IDENTITY
        };
        if slot.turreted || gun.since < 10.0 {
            posed.insert(gun_entity, (gun.since, turn));
        }
    }
    for (part, mut tf) in &mut gun_part_q {
        if let Some(&(since, turn)) = posed.get(&part.gun) {
            tf.set_if_neq(part.pose(since, turn));
        }
    }

    let bursts = vfx_bursts(&mut bursts_done, time.elapsed_secs_f64());
    if let Some(vfx_a) = vfx
        && !bursts.is_empty()
    {
        let burst = bursts.start as u32;
        // Missile, mortar, rocket and karpoon trails are in `puffs`.
        for p in &sim.projectiles {
            if p.class == WeaponClass::AcidThrower {
                commands.spawn((
                    ParticleVfx {
                        velocity: Vec3::new(0.0, 0.5, 0.0),
                        gravity: -0.4,
                        age: 0.0,
                        max_age: 0.55,
                        start_scale: 0.65,
                        end_scale: 2.35,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(vfx_a.acid_spray_mat.clone()),
                    Transform::from_translation(p.position).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            }
        }

        // 0x1019cb20 (`arg2 == 0`): rings where rain hits water. The drops are in `weather`.
        if weather::is_rain(sim.world.weather) && sim.world.water_level > 0.01 {
            let focus = sim.player_position();
            for (batch, k) in bursts.clone().flat_map(|b| (0..2).map(move |k| (b, k))) {
                let seed = (batch as f64 / VFX_BURSTS * 19.3) as f32 + k as f32 * 7.13;
                let out = Vec2::new((seed * 3.7).sin(), (seed * 5.3).cos()) * 21.0;
                let water_y = sim.world.water_level;
                let at = Vec3::new(focus.x + out.x, water_y + 0.06, focus.z + out.y);
                if sim.world.sample_ground(at).height <= water_y + 0.15 {
                    commands.spawn((
                        ParticleVfx {
                            velocity: Vec3::ZERO,
                            gravity: 0.0,
                            age: 0.0,
                            max_age: 0.4,
                            start_scale: 0.25,
                            end_scale: 1.15,
                        },
                        Mesh3d(vfx_a.decal_mesh.clone()),
                        MeshMaterial3d(vfx_a.rain_ripple_mat.clone()),
                        Transform::from_translation(at),
                        ChildOf(sim_res.arena_root),
                    ));
                }
            }
        }

        // Retail never drew these two, so the look is ours: blown leaves and dust, and a swarm.
        let windy = sim.world.weather == i82_formats::ascii::WeatherKind::Windy;
        if windy || sim.world.weather == i82_formats::ascii::WeatherKind::Bugs {
            let focus = sim.player_position();
            let gust = sim.wind.normalize_or(Vec3::X);
            for k in 0..3 {
                let seed = time.elapsed_secs() * 19.3 + k as f32 * 7.13;
                let spread = Vec3::new(
                    (seed * 3.7).sin() * 24.0,
                    0.4 + (seed * 2.1).sin().abs() * 5.0,
                    (seed * 5.3).cos() * 24.0,
                );
                let (velocity, age, scale, mat) = if windy {
                    let dust = k == 0;
                    (
                        gust * 17.0 + Vec3::Y * (seed * 1.3).sin(),
                        1.4,
                        if dust { 1.6 } else { 0.3 },
                        if dust {
                            vfx_a.dust_mat.clone()
                        } else {
                            vfx_a.leaf_burst_mat.clone()
                        },
                    )
                } else {
                    let drift = Vec3::new((seed * 1.9).sin(), 0.2, (seed * 2.7).cos());
                    (drift * 2.2, 1.8, 0.13, vfx_a.bug_mat.clone())
                };
                commands.spawn((
                    ParticleVfx {
                        velocity,
                        gravity: 0.0,
                        age: 0.0,
                        max_age: age,
                        start_scale: scale,
                        end_scale: scale,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(mat),
                    Transform::from_translation(focus + spread - velocity * age * 0.4)
                        .with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            }
        }

        for (idx, (wake_pos, veh_vel)) in pending_wakes.into_iter().enumerate() {
            // Retail DLL 0x100cb610 / 0x1019cd34: spawn per-wheel water wakes & spray on the water plane.
            let mat = if (idx as u32 + burst).is_multiple_of(2) {
                vfx_a.water_spray_mat.clone()
            } else {
                vfx_a.water_wake_mat.clone()
            };
            commands.spawn((
                ParticleVfx {
                    velocity: -veh_vel * 0.12 + Vec3::Y * 3.2,
                    age: 0.0,
                    max_age: 0.58,
                    start_scale: 0.55,
                    end_scale: 2.05,
                    gravity: 9.8,
                },
                Mesh3d(vfx_a.billboard_mesh.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(wake_pos + Vec3::Y * 0.15).with_rotation(cam_rot),
                ChildOf(sim_res.arena_root),
            ));
        }
    }
}

/// The person a player is on foot: by team, else one of the same four (shell `0x10021925`,
/// `0x10021aff`). The original draws lots there; the player's number looks alike to everybody.
fn player_figure(team: i32, peer_id: u32) -> &'static str {
    let figures = ["taurus.sbx", "dickie.sbx", "contra.sbx", "sss.sbx"];
    let by_team = usize::try_from(team - 1).ok().and_then(|i| figures.get(i));
    by_team.unwrap_or(&figures[peer_id as usize % figures.len()])
}

/// Seconds a dead person lies there, also when they are back in the game by then (`0x10099562`).
const BODY_TIME: f32 = 15.0;

/// A dead person's figure, and how long it has been lying there.
#[derive(Component, Default)]
pub struct FallenBody(f32);

#[derive(Debug, PartialEq)]
enum BodyFate {
    Lies,
    Hidden,
    /// The person lives again elsewhere. This figure stays as the body, a new one follows them.
    LeftBehind,
    Gone,
}

fn body_fate(still_dead: bool, age: f32) -> BodyFate {
    match (still_dead, age < BODY_TIME) {
        (true, true) => BodyFate::Lies,
        (true, false) => BodyFate::Hidden,
        (false, true) => BodyFate::LeftBehind,
        (false, false) => BodyFate::Gone,
    }
}

/// Bodies whose owner has moved on.
pub fn clear_fallen_bodies_system(
    mut commands: Commands,
    time: Res<Time>,
    mut bodies: Query<(Entity, &mut FallenBody), Without<RemotePedestrianVisual>>,
) {
    for (ent, mut body) in &mut bodies {
        body.0 += time.delta_secs();
        if body.0 >= BODY_TIME {
            commands.entity(ent).despawn();
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_remote_pedestrians_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut rped_q: Query<(
        Entity,
        &RemotePedestrianVisual,
        &mut Transform,
        Option<&mut FallenBody>,
    )>,
    mut own_q: Query<(Entity, &mut PedestrianVisual)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    render_cfg: Option<Res<I82RenderConfig>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let dt = time.delta_secs().min(0.05);
    let mut seen_rpeds: HashMap<u32, Entity> = HashMap::new();
    for (ent, rp_vis, mut tf, body) in &mut rped_q {
        let person = sim
            .remote_pedestrians
            .iter()
            .find(|p| p.peer_id == rp_vis.peer_id);
        let dead = person.is_some_and(|p| p.is_dead());
        match body {
            Some(mut body) => {
                body.0 += time.delta_secs();
                match body_fate(dead, body.0) {
                    BodyFate::Lies => {}
                    BodyFate::Hidden => {
                        commands.entity(ent).insert(Visibility::Hidden);
                    }
                    BodyFate::LeftBehind => {
                        commands
                            .entity(ent)
                            .remove::<(RemotePedestrianVisual, PedRig)>();
                        continue;
                    }
                    BodyFate::Gone => {
                        commands.entity(ent).despawn();
                        continue;
                    }
                }
            }
            None if dead => {
                commands.entity(ent).insert(FallenBody::default());
            }
            None => {}
        }
        if let Some(rp) = person {
            tf.translation = tf
                .translation
                .lerp(rp.position, (14.0 * dt).clamp(0.15, 1.0));
            let swings = rp.anim == i82_sim::PedAnimState::Punch as u8;
            let facing = Quat::from_rotation_y(rp.yaw + if swings { punch_turn(0.5) } else { 0. });
            // A body on a hillside lies along the slope.
            let facing = if dead {
                let up = sim.world.sample_ground(rp.position).normal;
                Quat::from_rotation_arc(Vec3::Y, up) * facing
            } else {
                facing
            };
            tf.rotation = tf.rotation.slerp(facing, (14.0 * dt).clamp(0.15, 1.0));
            seen_rpeds.insert(rp.peer_id, ent);
        } else {
            commands.entity(ent).despawn();
        }
    }
    let missing_rpeds: Vec<_> = sim
        .remote_pedestrians
        .iter()
        .filter(|p| !seen_rpeds.contains_key(&p.peer_id))
        .collect();
    if !missing_rpeds.is_empty() {
        let mut textures = arena_textures(render_cfg.as_deref(), sim_res.session.world.weather);
        for rp in missing_rpeds {
            let chosen = rp
                .model
                .as_deref()
                .unwrap_or_else(|| player_figure(rp.team, rp.peer_id));
            if let Ok(bytes) = vfs.provider.read_bytes(chosen)
                && let Ok(model) = SbxModel::parse(&bytes)
                && let Ok(ent) = spawn_sbx_animated_rig(
                    &mut commands,
                    Some(sim_res.arena_root),
                    Transform::from_translation(rp.position)
                        .with_rotation(Quat::from_rotation_y(rp.yaw)),
                    &model,
                    ModelLod::Lod1,
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                commands.entity(ent).insert((
                    RemotePedestrianVisual {
                        peer_id: rp.peer_id,
                    },
                    PedRig {
                        peer_id: Some(rp.peer_id),
                        ..default()
                    },
                ));
            }
        }
    }
    // Missions are about Taurus. Elsewhere the player is the person the others see.
    if sim.mission_runtime.is_none()
        && let Ok((old, mut shown)) = own_q.single_mut()
    {
        let car = sim.vehicles.iter().find(|v| v.is_player);
        let figure = player_figure(
            car.map_or(0, |v| v.team),
            sim.local_peer_id.unwrap_or_default(),
        );
        // Nobody changes clothes because the connection is gone.
        let known = sim.local_peer_id.is_some() || car.is_some_and(|v| v.team > 0);
        if known && shown.0 != figure {
            shown.0 = figure;
            let mut textures = arena_textures(render_cfg.as_deref(), sim.world.weather);
            let spawned = vfs
                .provider
                .read_bytes(figure)
                .map_err(|e| e.to_string())
                .and_then(|b| SbxModel::parse(&b).map_err(|e| e.to_string()))
                .and_then(|model| {
                    spawn_sbx_animated_rig(
                        &mut commands,
                        Some(sim_res.arena_root),
                        Transform::default(),
                        &model,
                        ModelLod::Lod1,
                        vfs.provider.as_ref(),
                        &mut textures,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                    )
                    .map_err(|e| e.to_string())
                });
            match spawned {
                Ok(ent) => {
                    commands.entity(ent).insert((
                        PedestrianVisual(figure),
                        PedRig::default(),
                        Visibility::Hidden,
                    ));
                    commands.entity(old).despawn();
                }
                Err(err) => warn!("No figure {figure} for the player: {err}"),
            }
        }
    }
}

/// Draws marks on the ground before the smoke above them, whatever was spawned first.
const GROUND_MARK_BIAS: f32 = -500.0;

/// Retail's 90 degree view (`0x100c2948`) on its 4:3 screen. Wider windows show more at the sides.
const RETAIL_VERTICAL_FOV: f32 = 1.287_002_2;

pub fn resolve_camera_fov_rad(mission_fov_degrees: Option<f32>) -> f32 {
    resolve_camera_fov_rad_for_aspect(mission_fov_degrees, 1.0)
}

/// Retail 0x10169cb0..0x10169d27: `camSetFOV` supplies horizontal degrees; convert to Bevy's
/// vertical FOV via `2 * atan(tan(horizontal / 2) / aspect)` with invalid-projection guards.
pub fn resolve_camera_fov_rad_for_aspect(
    mission_fov_degrees: Option<f32>,
    aspect_ratio: f32,
) -> f32 {
    if let Some(deg) = mission_fov_degrees
        && deg.is_finite()
        && deg > 0.0
    {
        let h_rad = deg.clamp(10.0, 120.0).to_radians();
        let aspect = if aspect_ratio.is_finite() && aspect_ratio > 0.1 {
            aspect_ratio
        } else {
            1.0
        };
        return (2.0 * ((h_rad * 0.5).tan() / aspect).atan()).clamp(0.1, 2.6);
    }
    RETAIL_VERTICAL_FOV
}

/// Films are framed for 4:3: a phone held upright sees at least 55 degrees across, up to 95 down.
fn film_fov_on_tall_window(vertical: f32, aspect: f32) -> f32 {
    if !(0.1..1.0).contains(&aspect) {
        return vertical;
    }
    let wide = 2.0 * ((27.5_f32.to_radians()).tan() / aspect).atan();
    vertical.max(wide.min(95.0_f32.to_radians()))
}

/// The track picked in the menu's soundtrack list plays there instead of the level's own music.
pub fn music_with_menu(
    shell: Option<&crate::shell::state::ShellState>,
    level: (Option<u32>, bool),
) -> (Option<u32>, bool) {
    match shell.filter(|s| s.open).and_then(|s| s.soundtrack) {
        Some(track) => (Some(track), false),
        None => level,
    }
}

pub fn resolve_mission_music_state(
    world_music_track: Option<u32>,
    presentation: Option<&i82_sim::mission::MissionPresentation>,
) -> (Option<u32>, bool) {
    let Some(pres) = presentation else {
        return (world_music_track, world_music_track == Some(0));
    };
    let track = pres
        .music_track
        .and_then(|t| u32::try_from(t).ok())
        .filter(|&t| (2..=11).contains(&t))
        .or(world_music_track);
    // Track 0 is how the training levels ask for no music.
    (track, pres.music_paused || track == Some(0))
}

pub fn camera_controller_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut query: Query<(&mut Transform, &mut FlyCamera, &mut Projection)>,
    mut last_car: Local<Option<(u32, Vec3, bool)>>,
) {
    let Ok((mut tf, mut cam, mut proj)) = query.single_mut() else {
        return;
    };

    let in_interior = active_sim.as_ref().is_some_and(|s| {
        s.cam_mode == CameraMode::Interior && s.session.player_control != ControlMode::OnFoot
    });
    let film = active_sim
        .as_ref()
        .filter(|s| s.cam_mode != CameraMode::FreeCam)
        .and_then(|s| s.session.mission_runtime.as_ref())
        .filter(|rt| rt.is_scripted_camera_active());
    let scripted_film = film.is_some();
    let mission_fov_degrees = film.and_then(|rt| rt.presentation.camera_fov_degrees);
    if let Projection::Perspective(ref mut persp) = *proj {
        let target_near = if in_interior { 0.05_f32 } else { 0.2_f32 };
        let mut target_fov =
            resolve_camera_fov_rad_for_aspect(mission_fov_degrees, persp.aspect_ratio);
        if scripted_film && mission_fov_degrees.is_none() {
            target_fov = film_fov_on_tall_window(target_fov, persp.aspect_ratio);
        }
        if in_interior && !scripted_film {
            let widen = i82_ui::cockpit_widening(persp.aspect_ratio);
            target_fov = 2.0 * ((target_fov * 0.5).tan() * widen).atan();
        }
        if !scripted_film && active_sim.as_ref().is_some_and(|s| s.binoculars) {
            target_fov *= 0.2;
        }
        if (persp.near - target_near).abs() > 1e-4 {
            persp.near = target_near;
        }
        if (persp.fov - target_fov).abs() > 1e-4 {
            persp.fov = target_fov;
        }
    }

    if let Some(ref mut sim_res) = active_sim
        && sim_res.cam_mode != CameraMode::FreeCam
    {
        let dt = time.delta_secs().min(0.1);
        if let Some(v) = sim_res.followed_vehicle().cloned() {
            let (_, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
            let fwd = (rot * Vec3::Z).normalize_or(Vec3::Z);
            // Looking aside or back swings the camera around the car (0x100c2dd0).
            let target_yaw = fwd.x.atan2(fwd.z) + sim_res.look_yaw_offset;
            let dyaw = (target_yaw - sim_res.chase_yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            // Frame-rate independent exponential yaw/pitch damping (matches retail 0x100c2de6).
            // A car that was put somewhere else starts with the view behind it, or a wall at its
            // old side pushes the camera inside.
            let moved = last_car.is_some_and(|(id, at, wrecked)| {
                id != v.id
                    || (wrecked && !v.destroyed)
                    || at.distance(v.position) > 5.0 + 100.0 * dt
            });
            *last_car = Some((v.id, v.position, v.destroyed));
            if moved {
                sim_res.chase_reach = None;
                sim_res.from_above = 0.0;
            }
            let alpha_yaw = if moved { 1.0 } else { 1.0 - (-dt / 0.25).exp() };
            sim_res.chase_yaw += dyaw * alpha_yaw;

            let target_pitch = 0.174_532_92_f32;
            let alpha_pitch = 1.0 - (-dt / 0.30).exp();
            sim_res.chase_pitch += (target_pitch - sim_res.chase_pitch) * alpha_pitch;
            sim_res.ped_look = None;
        } else if sim_res.cam_mode == CameraMode::Chase {
            // 0x100c8ea9: behind a walker too the view swings after the turning body.
            let want = sim_res.interpolated_pedestrian_pose().1 + sim_res.look_yaw_offset;
            let old = sim_res.ped_look.unwrap_or(want);
            let left = (want - old + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            sim_res.ped_look = Some(old + left * (1.0 - (-dt / 0.25).exp()));
        } else {
            sim_res.ped_look = None;
        }

        if match_end_view_active(&sim_res.session) {
            let turn = (0.663_225 * dt).min(0.628_318_5);
            sim_res.match_end_yaw = (sim_res.match_end_yaw + turn) % std::f32::consts::TAU;
        }

        if let Some(view) = sim_res.scene.camera(sim_res.interp_alpha()) {
            *tf = view;
            (cam.yaw, cam.pitch, _) = tf.rotation.to_euler(EulerRot::YXZ);
            return;
        }

        if let Some(view) = sim_res.free_eye_view(&tf, dt) {
            *tf = view;
            (cam.yaw, cam.pitch, _) = tf.rotation.to_euler(EulerRot::YXZ);
            return;
        }

        let mut clear = f32::INFINITY;
        let (mut desired_pos, mut look_target) = chase_camera_pose_from_sim(sim_res, &mut clear);
        // 0x100c7c61: behind a wall that ends, the camera moves back out instead of jumping. It
        // still comes closer at once, where the original looks through the wall for a moment.
        let chased = sim_res
            .followed_vehicle()
            .filter(|_| sim_res.cam_mode == CameraMode::Chase)
            .map(|v| {
                let (pos, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
                pos + rot * v.spec.bbox_center
            });
        sim_res.chase_reach = chased.map(|middle| {
            let far = desired_pos.distance(middle);
            let reach = (sim_res.chase_reach).map_or(far, |old| eased_reach(old, far, dt));
            let nearer = (desired_pos - middle) * (reach / far.max(0.01) - 1.0);
            desired_pos += nearer;
            look_target += nearer;
            reach
        });
        sim_res.from_above = from_above_left(sim_res.from_above, clear, dt);
        // Lock camera translation directly to the interpolated vehicle pivot (matching retail
        // 0x100c2de6). Exponentially lagging world-space camera translation behind a moving car
        // creates a speed- and dt-dependent rubber-band gap that jerks the vehicle up/down and
        // fore/aft whenever browser frame times vary.
        // 0x100c30e0: the cockpit camera banks and rolls with the car.
        let in_cockpit = matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood)
            && !sim_res.binoculars
            && !sim_res.seen_from_outside()
            && !match_end_view_active(&sim_res.session);
        let up = (sim_res.followed_vehicle())
            .filter(|_| in_cockpit && sim_res.watching.is_none())
            .map_or(Vec3::Y, |v| {
                sim_res
                    .interpolated_vehicle_pose(v.id, v.position, v.rotation)
                    .1
                    * Vec3::Y
            });
        let desired_tf = Transform::from_translation(desired_pos).looking_at(look_target, up);
        let target = sim_res.cam_mode == CameraMode::Target;
        let drawn = target.then_some(sim_res.target_view_swapped);
        // 0x100c8ced: swapping the two cars looks the other way at once.
        let turned =
            drawn.is_some() && (sim_res.target_view_drawn).is_some_and(|old| Some(old) != drawn);
        sim_res.target_view_drawn = drawn;
        if target {
            tf.translation = desired_pos;
            let rot_smooth = if turned {
                1.0
            } else {
                1.0 - (-18.0 * dt).exp()
            };
            tf.rotation = tf.rotation.slerp(desired_tf.rotation, rot_smooth);
        } else {
            *tf = desired_tf;
        }
        let (yaw, pitch, _) = tf.rotation.to_euler(EulerRot::YXZ);
        cam.yaw = yaw;
        cam.pitch = pitch;
        return;
    }

    if mouse_buttons.pressed(MouseButton::Right) {
        let delta = mouse_motion.delta;
        cam.yaw -= delta.x * cam.look_sensitivity;
        cam.pitch = (cam.pitch - delta.y * cam.look_sensitivity).clamp(-1.54, 1.54);
    }

    let key_turn = 1.6 * time.delta_secs();
    if keys.pressed(KeyCode::ArrowLeft) {
        cam.yaw += key_turn;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        cam.yaw -= key_turn;
    }
    if keys.pressed(KeyCode::ArrowUp) {
        cam.pitch = (cam.pitch + key_turn).clamp(-1.54, 1.54);
    }
    if keys.pressed(KeyCode::ArrowDown) {
        cam.pitch = (cam.pitch - key_turn).clamp(-1.54, 1.54);
    }

    tf.rotation = Quat::from_euler(EulerRot::YXZ, cam.yaw, cam.pitch, 0.0);

    let mut dir = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        dir += *tf.forward();
    }
    if keys.pressed(KeyCode::KeyS) {
        dir -= *tf.forward();
    }
    if keys.pressed(KeyCode::KeyD) {
        dir += *tf.right();
    }
    if keys.pressed(KeyCode::KeyA) {
        dir -= *tf.right();
    }
    if keys.pressed(KeyCode::KeyE) || keys.pressed(KeyCode::Space) {
        dir += Vec3::Y;
    }
    if keys.pressed(KeyCode::KeyQ) || keys.pressed(KeyCode::ControlLeft) {
        dir -= Vec3::Y;
    }

    if dir.length_squared() > 0.0 {
        let speed = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
            cam.move_speed * cam.fast_multiplier
        } else {
            cam.move_speed
        };
        tf.translation += dir.normalize() * speed * time.delta_secs();
    }
}

/// How much roof is over the camera, 0 to 1, fading as it drives in and out.
#[derive(Resource, Default)]
pub struct RoofFade(f32);

/// Window glass, flames and beams throw no black shadow.
fn glass_casts_no_shadow_system(
    mut commands: Commands,
    materials: Res<Assets<StandardMaterial>>,
    added: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>),
        (
            Added<MeshMaterial3d<StandardMaterial>>,
            Without<bevy::light::NotShadowCaster>,
        ),
    >,
) {
    for (entity, material) in &added {
        if (materials.get(&material.0)).is_some_and(|m| {
            matches!(
                m.alpha_mode,
                AlphaMode::Blend | AlphaMode::Add | AlphaMode::Premultiplied
            )
        }) {
            commands
                .entity(entity)
                .try_insert(bevy::light::NotShadowCaster);
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_sky_to_camera(
    time: Res<Time>,
    ug_cfg: Option<Res<UndergroundLightingConfig>>,
    haze: Option<Res<AerialHaze>>,
    roof: Option<Res<RoofFade>>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut ambient: Option<ResMut<GlobalAmbientLight>>,
    mut sun_q: Query<&mut DirectionalLight>,
    mut cam_q: Query<
        (&Transform, Option<&mut DistanceFog>),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<WaterReflectionCamera>,
            Without<SkyFollowCamera>,
            Without<VehicleSteeringWheel>,
            Without<FirstPersonPedArm>,
        ),
    >,
    mut sky_q: Query<
        (&mut Transform, &SkyFollowCamera, &mut Visibility),
        (Without<VehicleSteeringWheel>, Without<FirstPersonPedArm>),
    >,
    mut viewers: Query<&mut Camera, With<Camera3d>>,
    mut steer_q: Query<
        (&VehicleSteeringWheel, &mut Transform),
        (Without<SkyFollowCamera>, Without<FirstPersonPedArm>),
    >,
    mut fp_q: Query<
        (&mut Transform, &mut Visibility),
        (
            With<FirstPersonPedArm>,
            Without<SkyFollowCamera>,
            Without<VehicleSteeringWheel>,
        ),
    >,
) {
    let Ok((cam_tf, fog_opt)) = cam_q.single_mut() else {
        return;
    };
    let p = cam_tf.translation;
    // 0x1019c005: below the underground height there is no sky or skyline, only black.
    let buried = ug_cfg
        .as_deref()
        .is_some_and(|c| c.altitude_blend(p.y) >= 1.0);
    for (mut tf, follow, mut visible) in &mut sky_q {
        tf.translation.x = p.x;
        tf.translation.y = p.y + follow.y_offset;
        tf.translation.z = p.z;
        visible.set_if_neq(if buried {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
    for mut camera in &mut viewers {
        let dark = matches!(camera.clear_color, ClearColorConfig::Custom(Color::BLACK));
        if buried != dark && (buried || !matches!(camera.clear_color, ClearColorConfig::Default)) {
            camera.clear_color = if buried {
                ClearColorConfig::Custom(Color::BLACK)
            } else {
                ClearColorConfig::Default
            };
        }
    }

    if let Some(sim_res) = active_sim.as_deref_mut() {
        let steer_angle = sim_res
            .session
            .player_vehicle_index()
            .map(|i| sim_res.session.vehicles[i].steer_angle)
            .unwrap_or(0.0);
        for (sw, mut stf) in &mut steer_q {
            stf.rotation = sw.base_rotation * Quat::from_rotation_z(steer_angle * 4.5);
        }
        let show_fp = sim_res.session.player_control == ControlMode::OnFoot
            && !sim_res.seen_from_outside()
            && matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood);
        let (feet, yaw) = sim_res.interpolated_pedestrian_pose();
        // 0x1009686f: the gun drops out of a dead man's sight.
        let dead = (show_fp && sim_res.session.pedestrian.health <= 0.0).then(|| {
            let t = sim_res.arm_dead_secs + time.delta_secs();
            sim_res.arm_dead_secs = t;
            0.06 + 1.5 * t * t
        });
        if dead.is_none() {
            sim_res.arm_dead_secs = 0.0;
        }
        for (mut ftf, mut fvis) in &mut fp_q {
            if show_fp {
                *fvis = Visibility::Inherited;
                // The arm belongs to the body, whose head moves and looks aside.
                ftf.translation = feet - Vec3::Y * dead.unwrap_or(0.0);
                ftf.rotation = Quat::from_rotation_y(yaw);
            } else {
                *fvis = Visibility::Hidden;
            }
        }
    }

    if let Some(sim_res) = active_sim.as_deref_mut() {
        // 0x101109b9: lightning lights every side of everything blue-white, for single frames.
        let retail_flash = ug_cfg
            .as_deref()
            .filter(|c| !c.filmed)
            .is_some_and(|c| sim_res.session.storm_flash() && c.altitude_blend(p.y) < 1.0);
        let filmed = ug_cfg.as_deref().is_none_or(|c| c.filmed);
        let lightning_boost = if filmed && sim_res.thunder_flash_timer > 0.0 {
            1.0
        } else {
            0.0
        };
        let roof = roof.map_or(0.0, |r| r.0);
        if let Some(cfg) = ug_cfg.as_deref()
            && cfg.enabled
        {
            // R8: altitude-band blend of ambient, sun, and fog range (not just ambient+fog color)
            let t = cfg.altitude_blend(p.y);
            sim_res.underground_blend = t;
            let (surface_sun, surface_ambient) = cfg.surface_light(roof);

            let lerp_color = |a: Color, b: Color, f: f32| -> Color {
                let ca = a.to_srgba();
                let cb = b.to_srgba();
                Color::srgba(
                    ca.red + (cb.red - ca.red) * f,
                    ca.green + (cb.green - ca.green) * f,
                    ca.blue + (cb.blue - ca.blue) * f,
                    1.0,
                )
            };
            if let Some(amb) = ambient.as_deref_mut() {
                amb.color = lerp_color(cfg.surface_ambient_color, cfg.underground_ambient_color, t);
                let base_amb = blend_light(
                    surface_ambient,
                    cfg.underground_ambient_brightness,
                    t,
                    cfg.filmed,
                );
                amb.brightness = base_amb + lightning_boost * 850.0 * (1.0 - t);
            }
            if let Ok(mut sun) = sun_q.single_mut() {
                sun.color = lerp_color(cfg.surface_sun_color, cfg.underground_sun_color, t);
                let base_sun =
                    blend_light(surface_sun, cfg.underground_sun_illuminance, t, cfg.filmed);
                sun.illuminance = base_sun + lightning_boost * 18_000.0 * (1.0 - t);
            }
            if let Some(mut fog) = fog_opt {
                let (above, below) = cfg.fog_strength;
                fog.color = lerp_color(cfg.surface_fog_color, cfg.underground_fog_color, t)
                    .with_alpha(above + (below - above) * t);
                let start = cfg.surface_fog_range.0
                    + (cfg.underground_fog_range.0 - cfg.surface_fog_range.0) * t;
                let end = cfg.surface_fog_range.1
                    + (cfg.underground_fog_range.1 - cfg.surface_fog_range.1) * t;
                fog.falloff = FogFalloff::Linear { start, end };
                if let Some(haze) = haze.as_deref() {
                    haze.apply_to_fog(&mut fog, t);
                }
            }
        } else if lightning_boost > 0.0 {
            if let Some(amb) = ambient.as_deref_mut() {
                amb.brightness = 1400.0;
            }
            if let Ok(mut sun) = sun_q.single_mut() {
                sun.illuminance = 28_000.0;
            }
        } else if sim_res.session.world.weather == i82_formats::ascii::WeatherKind::Thunderstorm
            && let Some(cfg) = ug_cfg.as_deref()
        {
            if let Some(amb) = ambient.as_deref_mut() {
                amb.brightness = cfg.surface_ambient_brightness;
            }
            if let Ok(mut sun) = sun_q.single_mut() {
                sun.illuminance = cfg.surface_sun_illuminance;
            }
        } else if let Some(cfg) = ug_cfg.as_deref().filter(|c| c.balance != (1.0, 1.0)) {
            let (surface_sun, surface_ambient) = cfg.surface_light(roof);
            if let Some(amb) = ambient.as_deref_mut()
                && amb.brightness != surface_ambient
            {
                amb.brightness = surface_ambient;
            }
            // The fill light from the other side casts no shadow and stays as it is.
            for mut sun in &mut sun_q {
                if sun.shadow_maps_enabled && sun.illuminance != surface_sun {
                    sun.illuminance = surface_sun;
                }
            }
        }
        if let Some(amb) = ambient.as_deref_mut() {
            if retail_flash {
                amb.color = Color::srgb(0.8, 0.8, 1.0);
                amb.brightness = i82_render::headlight::RETAIL_FULL_AMBIENT;
                for mut sun in &mut sun_q {
                    sun.illuminance = 0.0;
                }
            } else if let Some(cfg) = ug_cfg.as_deref().filter(|c| !c.filmed && !c.enabled)
                && sim_res.session.world.weather == i82_formats::ascii::WeatherKind::Thunderstorm
                && amb.color != cfg.surface_ambient_color
            {
                amb.color = cfg.surface_ambient_color;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn process_pending_reload(
    mut commands: Commands,
    mut pending: ResMut<PendingSceneReload>,
    vfs: Res<ActiveVfs>,
    render_cfg: Res<I82RenderConfig>,
    arena_roots: Query<Entity, With<ArenaRoot>>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut hud_state: Option<ResMut<HudState>>,
    mut cam_q: Query<(Entity, &mut Transform, &mut FlyCamera)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut clear_color: ResMut<ClearColor>,
    mut audio_bank: Option<ResMut<I82AudioBank>>,
    mut shell_state: Option<ResMut<crate::shell::state::ShellState>>,
    mut vfx_cache: Option<ResMut<i82_render::model::SbxVfxPrototypeCache>>,
) {
    let Some(next_level) = pending.next_level.take() else {
        return;
    };
    let moment = pending.next_moment.take();
    if let Some(cache) = vfx_cache.as_deref_mut() {
        cache.clear();
    }

    // M1: preserve MP identity, team, match options, custom VDF, and vehicle across arena reloads/rematches!
    let (
        preserved_cam,
        mut preserved_mode,
        preserved_mp,
        preserved_peer_id,
        preserved_team,
        mut preserved_time_limit,
        mut preserved_condition_limit,
        preserved_team_count,
        preserved_potato_sec,
        mut preserved_ai_skill,
        mut preserved_solo_bots,
        mut preserved_custom_vdf,
        mut preserved_vehicle_vdf,
    ) = active_sim
        .as_ref()
        .map(|s| {
            let team = s
                .session
                .player_vehicle_index()
                .map(|i| s.session.vehicles[i].team)
                .unwrap_or(1);
            (
                s.cam_mode,
                s.session.requested_mode,
                s.mp_status.clone(),
                s.session.local_peer_id,
                team,
                s.persisted_time_limit_min,
                s.persisted_condition_limit,
                s.persisted_team_count,
                s.persisted_potato_timer_sec,
                s.persisted_ai_skill,
                s.persisted_solo_bot_count,
                s.next_build
                    .clone()
                    .or_else(|| s.persisted_custom_vdf.clone()),
                s.persisted_vehicle_vdf.clone(),
            )
        })
        .unwrap_or_else(|| {
            let low = next_level.to_ascii_lowercase();
            let is_mission_arena = (low.starts_with('t') || low.starts_with('a'))
                && low.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
            #[cfg(target_arch = "wasm32")]
            let initial_mode =
                wasm_entry::initial_mode_override(&next_level).unwrap_or(if is_mission_arena {
                    GameMode::KillFest
                } else {
                    GameMode::CaptureTheTrout
                });
            #[cfg(not(target_arch = "wasm32"))]
            let initial_mode = if is_mission_arena {
                GameMode::KillFest
            } else {
                GameMode::CaptureTheTrout
            };
            (
                CameraMode::Chase,
                initial_mode,
                "SOLO + BOTS".to_string(),
                None,
                1,
                0,
                0,
                0,
                60,
                1,
                None,
                None,
                None,
            )
        });

    let mut preserved_custom_roster = active_sim
        .as_ref()
        .and_then(|s| s.persisted_custom_ai_roster.clone());
    if let Some(m) = pending.next_mode.take() {
        preserved_mode = m;
    }
    if pending.clear_vehicle_vdf {
        pending.clear_vehicle_vdf = false;
        preserved_vehicle_vdf = None;
    }
    if let Some(v) = pending.next_vehicle_vdf.take() {
        preserved_vehicle_vdf = Some(v);
    }
    if pending.clear_custom_vdf {
        pending.clear_custom_vdf = false;
        preserved_custom_vdf = None;
    }
    if let Some(cv) = pending.next_custom_vdf.take() {
        preserved_custom_vdf = Some(cv);
    }
    if let Some(bots) = pending.next_solo_bots.take() {
        preserved_solo_bots = Some(bots);
    }
    if let Some(sk) = pending.next_ai_skill.take() {
        preserved_ai_skill = sk;
    }
    if let Some(tl) = pending.next_time_limit_min.take() {
        preserved_time_limit = tl;
    }
    if let Some(cl) = pending.next_condition_limit.take() {
        preserved_condition_limit = cl;
    }
    let low_gravity = pending
        .next_low_gravity
        .take()
        .unwrap_or_else(|| active_sim.as_ref().is_some_and(|s| s.session.low_gravity));
    let land_mines = pending
        .next_land_mines
        .take()
        .unwrap_or_else(|| active_sim.as_ref().is_some_and(|s| s.session.land_mines));
    let lost_weather = pending.next_weather.take().unwrap_or_else(|| {
        active_sim
            .as_ref()
            .map_or_else(Default::default, |s| s.session.lost_weather)
    });
    if pending.clear_custom_ai_roster {
        pending.clear_custom_ai_roster = false;
        preserved_custom_roster = None;
    }
    if let Some(roster) = pending.next_custom_ai_roster.take() {
        preserved_custom_roster = Some(roster);
    }
    let preserved_keybindings = active_sim
        .as_ref()
        .map(|s| s.keybindings.clone())
        .or_else(|| shell_state.as_ref().map(|s| s.keybindings.clone()))
        .unwrap_or_default();
    let preserved_particle_detail = active_sim
        .as_ref()
        .map(|s| s.session.world.particle_detail)
        .unwrap_or(1.0);
    let preserved_auto_respawn = active_sim
        .as_ref()
        .map(|s| s.session.mp_auto_respawn)
        .unwrap_or(false);
    let preserved_profanity_vo = active_sim
        .as_ref()
        .map(|s| s.session.profanity_vo)
        .unwrap_or_else(|| shell_state.as_deref().is_some_and(|sh| sh.profanity_vo));

    let (preserved_mp_ai_bots, preserved_mp_ai_difficulty, preserved_mp_is_host) = active_sim
        .as_ref()
        .map(|s| {
            (
                s.session.mp_ai_bots,
                s.session.mp_ai_difficulty,
                s.session.mp_is_host,
            )
        })
        .unwrap_or((0, 1, false));

    let old_roots: Vec<Entity> = arena_roots.iter().collect();

    // Rebuild VfxAssets now that VFS/WASM overlay has the real 1999 VFX .tga/.sbx textures
    let fresh_vfx = VfxAssets::create(
        vfs.provider.as_ref(),
        &mut meshes,
        &mut materials,
        &mut images,
    );

    let spawn_bots = preserved_peer_id.is_none();
    // An Instant Action game on a story map is not that story.
    let scripts = !shell_state
        .as_deref()
        .and_then(|s| s.last_launch.as_ref())
        .is_some_and(|l| {
            !l.is_mission
                && l.level
                    .trim_end_matches(".msa")
                    .eq_ignore_ascii_case(next_level.trim_end_matches(".msa"))
        });
    #[cfg(target_arch = "wasm32")]
    wasm_entry::write_last_stage(&format!("spawn_arena_start:{next_level}"));
    let lost = shell_state.as_deref().is_some_and(|s| s.lost_features);
    let signposted = (lost && preserved_mode == GameMode::CaptureTheTrout)
        .then(|| base_signs::with_signs(&next_level, &vfs.provider))
        .flatten();
    match spawn_playable_arena(
        &mut commands,
        &next_level,
        signposted.as_ref().unwrap_or(&vfs.provider).as_ref(),
        &mut meshes,
        &mut materials,
        &mut images,
        &render_cfg,
        preserved_cam,
        preserved_mode,
        spawn_bots,
        scripts,
    ) {
        Ok((_root, summary, fog, mut new_sim, art)) => {
            #[cfg(target_arch = "wasm32")]
            wasm_entry::write_last_stage(&format!("spawn_arena_done:{next_level}"));
            // R3: despawn the old arena ONLY after the new arena spawned successfully!
            for entity in old_roots {
                commands.entity(entity).despawn();
            }
            commands.insert_resource(fresh_vfx);
            new_sim.mp_status = preserved_mp;
            new_sim.keybindings = preserved_keybindings;
            new_sim.session.world.particle_detail = shell_state
                .as_deref()
                .map_or(preserved_particle_detail, |s| s.particle_detail);
            new_sim.session.mp_auto_respawn = preserved_auto_respawn;
            if shell_state.as_deref().is_some_and(|s| s.lost_features)
                && let Some(rt) = new_sim.session.mission_runtime.as_mut()
            {
                rt.restore_cut_scenes(&next_level);
            }
            new_sim.session.profanity_vo = shell_state
                .as_deref()
                .map_or(preserved_profanity_vo, |s| s.profanity_vo);
            if let Some(sh) = shell_state.as_deref() {
                new_sim.session.bail_out_dive = sh.bail_out_dive;
            }
            new_sim.session.set_low_gravity(low_gravity);
            new_sim.session.set_land_mines(land_mines);
            new_sim.session.set_lost_weather(lost_weather);
            new_sim.session.set_local_peer_id(preserved_peer_id);
            new_sim
                .session
                .set_match_options(preserved_time_limit, preserved_potato_sec);
            new_sim
                .session
                .set_condition_limit(preserved_condition_limit);
            if new_sim.session.mission_runtime.is_none()
                && preserved_team_count != new_sim.session.match_team_count
            {
                new_sim.session.set_team_count(preserved_team_count);
            }
            // The team of the last match means nothing to a new solo game, and a mission has its own.
            if preserved_peer_id.is_some() {
                apply_local_team_and_relocate(&mut new_sim.session, preserved_team);
            } else if new_sim.session.mission_runtime.is_none() {
                let sides = new_sim.session.mode_runtime.mode == GameMode::CaptureTheTrout
                    || new_sim.session.mode_runtime.team_count >= 2;
                // The bots are dealt out around a player on Blue.
                apply_local_team_and_relocate(&mut new_sim.session, i32::from(sides));
            }
            new_sim.persisted_time_limit_min = preserved_time_limit;
            new_sim.persisted_condition_limit = preserved_condition_limit;
            new_sim.persisted_team_count = preserved_team_count;
            new_sim.persisted_potato_timer_sec = preserved_potato_sec;
            new_sim.persisted_ai_skill = preserved_ai_skill;
            new_sim.persisted_solo_bot_count = preserved_solo_bots;
            new_sim.persisted_custom_ai_roster = preserved_custom_roster.clone();
            new_sim
                .session
                .set_ai_skill(i82_sim::modes::AiSkill::from_u8(preserved_ai_skill));
            if preserved_peer_id.is_some() {
                new_sim.session.set_mp_ai_config(
                    preserved_mp_ai_bots,
                    preserved_mp_ai_difficulty,
                    preserved_mp_is_host,
                    vfs.provider.as_ref(),
                );
            }
            if let Some(ref roster) = preserved_custom_roster
                && preserved_peer_id.is_none()
                && new_sim.session.mission_runtime.is_none()
            {
                new_sim
                    .session
                    .set_custom_ai_roster(roster, vfs.provider.as_ref());
            } else if let Some(cnt) = preserved_solo_bots
                && preserved_peer_id.is_none()
                && new_sim.session.mission_runtime.is_none()
            {
                new_sim
                    .session
                    .set_solo_bot_count(cnt, vfs.provider.as_ref());
            }
            if let Some(ref custom_vdf) = preserved_custom_vdf {
                new_sim
                    .session
                    .set_player_custom_vdf(custom_vdf, vfs.provider.as_ref());
                new_sim.persisted_custom_vdf = Some(custom_vdf.clone());
            } else if let Some(ref vdf) = preserved_vehicle_vdf {
                new_sim
                    .session
                    .set_player_vehicle(vdf, vfs.provider.as_ref());
                new_sim.persisted_vehicle_vdf = Some(vdf.clone());
            }
            // The museum's halls are laid out around its start.
            if !next_level.to_ascii_lowercase().starts_with("m07a") {
                use std::hash::BuildHasher;
                let now = bevy::platform::time::Instant::now();
                let seed = bevy::platform::hash::FixedHasher.hash_one(now);
                new_sim.session.shuffle_starts(seed as u32);
            }
            if let Some(moment) = moment
                && preserved_peer_id.is_none()
                && moment.is_on(&next_level)
            {
                moment.restore(&mut new_sim);
            }
            clear_color.0 = fog.color;
            if let Ok((camera, mut tf, mut fly)) = cam_q.single_mut() {
                let (cam_pos, cam_target) = chase_camera_pose(&new_sim.session, new_sim.cam_mode);
                let (new_tf, yaw, pitch) =
                    compute_camera_transform(cam_pos, cam_target, None, None);
                *tf = new_tf;
                fly.yaw = yaw;
                fly.pitch = pitch;
                // The web camera exists before any arena has been loaded.
                commands.entity(camera).insert((
                    fog,
                    i82_render::tonemapping_for_config(&render_cfg),
                    i82_render::deband_dither_for_config(&render_cfg),
                ));
            }
            let snap = new_sim.session.hud_snapshot_with_helpers(false);
            let beacon_dist = mission_beacon_dist_m(&new_sim.session);
            let mission_notification = new_sim
                .session
                .mission_runtime
                .as_ref()
                .and_then(|rt| rt.notification_text().map(ToOwned::to_owned));
            commands.insert_resource(art);
            commands.insert_resource(HudState {
                snapshot: snap,
                cam_mode: new_sim.cam_mode,
                look_yaw_offset: new_sim.look_yaw_offset,
                fog_1999: render_cfg.authentic_1999_fog,
                muted: false,
                visible: true,
                show_scoreboard: new_sim.show_scoreboard,
                show_wireframe_map: new_sim.show_wireframe_map,
                touch_buttons: false,
                mp_status: new_sim.mp_status.clone(),
                target_screen_norm: None,
                target_offscreen_dir: None,
                target_internal_frac: 1.0,
                target_armor_frac: 1.0,
                mission_beacon_dist_m: beacon_dist,
                mission_notification,
                scene: false,
                lost_features: false,
                is_scripted_mission: new_sim.session.mission_runtime.is_some()
                    && new_sim.session.mode_runtime.mode != GameMode::Race,
            });
            if let Some(bank) = audio_bank.as_deref_mut() {
                bank.load_vol_overrides(vfs.provider.as_ref(), &next_level);
            }
            if let Some(sh) = shell_state.as_deref_mut() {
                sh.completed_load_generation = sh.load_generation;
                // The desktop keeps the loading screen over the first, half-drawn frames.
                if cfg!(target_arch = "wasm32") {
                    sh.loading_level = None;
                } else {
                    sh.loading_settle = crate::shell::state::LOADING_SETTLE_FRAMES;
                }
                sh.loading_progress = 1.0;
                sh.loading_error = None;
                // The finished game is still there for the rest of this frame. Its result must
                // not come up, or count, a second time.
                sh.prev_match_over = true;
                sh.dirty = true;
            }
            commands.insert_resource(new_sim);
            commands.insert_resource(summary);
        }
        Err(err) => {
            error!("Failed to reload arena {next_level}: {err}");
            // M2: fail loudly on-screen & notify shell while preserving the currently loaded arena
            let banner = format!("ARENA LOAD FAILED ({next_level}): {err}");
            if let Some(sh) = shell_state.as_deref_mut() {
                sh.completed_load_generation = sh.load_generation;
                sh.loading_level = None;
                sh.loading_progress = 0.0;
                sh.loading_error = Some(banner.clone());
                sh.status_message = Some(banner.clone());
                sh.open = true;
                sh.dirty = true;
            }
            if let Some(sim) = active_sim.as_deref_mut() {
                sim.session.push_feed(banner);
                if let Some(hud) = hud_state.as_deref_mut() {
                    hud.snapshot = sim.session.hud_snapshot();
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                wasm_entry::write_last_stage(&format!("arena_error:{next_level}"));
            }
        }
    }
}

#[derive(Resource, Default)]
pub struct RearViewMirrorEnabled(pub bool);

struct RearViewMirrorPlugin;

impl Plugin for RearViewMirrorPlugin {
    fn build(&self, app: &mut App) {
        // Retail 1999 Interstate '82 leaves RearViewMirror unimplemented/off (0x1006eea4);
        // keep OFF by default for 1:1 HUD parity, toggleable anytime with [N] / Options.
        app.insert_resource(RearViewMirrorEnabled(false))
            .add_systems(PostStartup, spawn_rear_view_mirror)
            .add_systems(Update, sync_rear_view_mirror.after(sync_sky_to_camera))
            .add_systems(Update, (light_rear_view_mirror, light_water_reflections));

        // The browser handles N alongside the Options checkbox so both persist identically.
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(
            Update,
            toggle_rear_view_mirror.before(sync_rear_view_mirror),
        );
    }
}

/// Without storage buffers (WebGL2) Bevy gives every mesh its own metadata buffer and
/// rebuilds all their bind groups each frame, a third of the browser frame in Vegas.
/// Rerun that system only when a buffer it binds has been replaced.
struct MeshBindGroupCachePlugin;

impl Plugin for MeshBindGroupCachePlugin {
    fn build(&self, _app: &mut App) {}

    // Runs after every plugin has set up, so Bevy's own copy is there to replace.
    fn cleanup(&self, app: &mut App) {
        use bevy::ecs::schedule::ScheduleCleanupPolicy;
        use bevy::pbr::prepare_mesh_bind_groups;
        use bevy::render::{Render, RenderApp, RenderSystems};
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        let removed = render_app.remove_systems_in_set(
            Render,
            prepare_mesh_bind_groups,
            ScheduleCleanupPolicy::RemoveSystemsOnly,
        );
        match removed {
            Ok(1) => {
                render_app.add_systems(
                    Render,
                    prepare_mesh_bind_groups
                        .in_set(RenderSystems::PrepareBindGroups)
                        .run_if(mesh_bind_group_buffers_changed),
                );
            }
            other => warn!("mesh bind group cache is off, frame rate will be lower: {other:?}"),
        }
    }
}

fn mesh_bind_group_buffers_changed(
    instances: Option<
        Res<
            bevy::render::batching::no_gpu_preprocessing::BatchedInstanceBuffer<
                bevy::pbr::MeshUniform,
            >,
        >,
    >,
    skins: Res<bevy::pbr::SkinUniforms>,
    morphs: Res<bevy::pbr::MorphUniforms>,
    allocator: Res<bevy::render::mesh::allocator::MeshAllocator>,
    built: Option<Res<bevy::pbr::MeshBindGroups>>,
    mut last_key: Local<Option<u64>>,
) -> bool {
    use bevy::render::render_resource::BindingResource;
    use std::hash::{Hash, Hasher};
    let Some(BindingResource::Buffer(instance)) =
        instances.as_deref().and_then(|b| b.instance_data_binding())
    else {
        return true;
    };
    if built.is_none() || morphs.current_buffer.buffer().is_some() {
        return true;
    }
    let mut h = std::hash::DefaultHasher::new();
    instance.buffer.hash(&mut h);
    (instance.offset, instance.size).hash(&mut h);
    skins.current_buffer.id().hash(&mut h);
    skins.prev_buffer.id().hash(&mut h);
    for slab in allocator.metadata_slabs() {
        slab.hash(&mut h);
        allocator.buffer_for_slab(slab).map(|b| b.id()).hash(&mut h);
    }
    let key = Some(h.finish());
    std::mem::replace(&mut *last_key, key) != key
}

/// Retail DLL `0x1016a9c0..0x1016ab07` (R1): half-resolution mirrored planar reflection camera
/// reflected across `y = AnimatedWater::base_y` and sampled by `PlanarWaterMaterial`.
struct PlanarWaterReflectionPlugin;

impl Plugin for PlanarWaterReflectionPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(PlanarWaterPlugin)
            .add_systems(PostStartup, spawn_planar_water_reflection_system)
            .add_systems(
                Update,
                (
                    sync_planar_water_reflection_system.after(sync_sky_to_camera),
                    sync_camera_tonemapping_system,
                ),
            );
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn sync_camera_tonemapping_system(
    render_cfg: Res<I82RenderConfig>,
    mut shown: Local<Option<bool>>,
    summary: Option<Res<LoadedArenaSummary>>,
    vfs: Option<Res<ActiveVfs>>,
    haze: Option<Res<AerialHaze>>,
    mut ug_cfg: Option<ResMut<UndergroundLightingConfig>>,
    mut hud_state: Option<ResMut<HudState>>,
    mut cams: Query<
        (
            &mut Tonemapping,
            Option<&mut bevy::core_pipeline::tonemapping::DebandDither>,
            Option<&mut DistanceFog>,
        ),
        (
            Or<(With<FlyCamera>, With<RearViewMirrorCamera>)>,
            Without<WaterReflectionCamera>,
        ),
    >,
) {
    // The curve belongs to the light the level was loaded with.
    let filmed = ug_cfg.as_deref().map_or(
        render_cfg.enhanced_lighting || render_cfg.hardware_raytracing,
        |ug| ug.filmed,
    );
    if !render_cfg.is_changed() && *shown == Some(filmed) {
        return;
    }
    *shown = Some(filmed);
    let lit = I82RenderConfig {
        enhanced_lighting: filmed,
        hardware_raytracing: false,
        ..render_cfg.clone()
    };
    let desired = i82_render::tonemapping_for_config(&lit);
    let desired_dither = i82_render::deband_dither_for_config(&lit);
    let updated_fog = summary
        .as_deref()
        .zip(vfs.as_deref())
        .and_then(|(sum, vfs)| vfs.provider.read_bytes(&sum.level_name).ok())
        .and_then(|bytes| parse_msa(&decode_i82_text(&bytes)).ok())
        .map(|msa| {
            let mut fog = build_distance_fog(&msa, &render_cfg);
            if let Some(haze) = haze.as_deref() {
                haze.apply_to_fog(&mut fog, 0.0);
            }
            fog
        });
    if let (Some(fog), Some(ug)) = (&updated_fog, ug_cfg.as_deref_mut())
        && let FogFalloff::Linear { start, end } = fog.falloff
    {
        ug.surface_fog_range = (start, end);
    }
    if let Some(hud) = hud_state.as_deref_mut() {
        hud.fog_1999 = render_cfg.authentic_1999_fog;
    }
    for (mut tm, dither, fog_opt) in &mut cams {
        *tm = desired;
        if let Some(mut d) = dither {
            *d = desired_dither;
        }
        if let (Some(new_fog), Some(mut cam_fog)) = (&updated_fog, fog_opt) {
            cam_fog.falloff = new_fog.falloff.clone();
            cam_fog.color = new_fog.color;
        }
    }
}

#[allow(clippy::type_complexity)]
fn spawn_planar_water_reflection_system(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    main_cams: Query<Entity, Or<(With<FlyCamera>, With<RearViewMirrorCamera>)>>,
) {
    let target_img = create_water_reflection_target(&mut images);
    spawn_water_reflection_camera(&mut commands, target_img.clone());
    commands.insert_resource(WaterReflectionTarget { image: target_img });
    for ent in &main_cams {
        commands.entity(ent).insert(main_camera_render_layers());
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn sync_planar_water_reflection_system(
    mut commands: Commands,
    (time, render_cfg, target): (
        Res<Time>,
        Res<I82RenderConfig>,
        Option<Res<WaterReflectionTarget>>,
    ),
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut water_mats: ResMut<Assets<PlanarWaterMaterial>>,
    main_cam_q: Query<
        (
            Entity,
            &GlobalTransform,
            &Projection,
            Option<&DistanceFog>,
            Option<&bevy::camera::visibility::RenderLayers>,
        ),
        (
            With<FlyCamera>,
            Without<WaterReflectionCamera>,
            Without<RearViewMirrorCamera>,
        ),
    >,
    mut refl_cam_q: Query<
        (
            &mut Camera,
            &mut Transform,
            &mut Projection,
            Option<&mut DistanceFog>,
        ),
        (With<WaterReflectionCamera>, Without<FlyCamera>),
    >,
    unupgraded_water_q: Query<
        (Entity, &AnimatedWater, &MeshMaterial3d<StandardMaterial>),
        Without<MeshMaterial3d<PlanarWaterMaterial>>,
    >,
    mut planar_water_q: Query<(
        &AnimatedWater,
        &WaterBlocks,
        &MeshMaterial3d<PlanarWaterMaterial>,
    )>,
) {
    let Some(target) = target else {
        return;
    };
    let Ok((main_ent, main_gtf, main_proj, main_fog, main_layers)) = main_cam_q.single() else {
        return;
    };
    if main_layers.is_none() {
        commands
            .entity(main_ent)
            .insert(main_camera_render_layers());
    }

    // Upgrade newly spawned StandardMaterial water planes to PlanarWaterMaterial on layer 1
    // so WaterReflectionCamera (layer 0) never reflects the water plane back into itself.
    for (ent, water, std_handle) in &unupgraded_water_q {
        if let Some(std_mat) = std_mats.get(&std_handle.0) {
            let base_rgba = std_mat.base_color.to_linear();
            let repeats = water.repeats();
            let planar_handle = water_mats.add(PlanarWaterMaterial {
                params: PlanarWaterUniform {
                    refl_view_proj: Mat4::IDENTITY,
                    uv_scale_offset: Vec4::new(repeats, repeats, 0.0, 0.0),
                    tint_alpha: Vec4::new(
                        base_rgba.red,
                        base_rgba.green,
                        base_rgba.blue,
                        base_rgba.alpha,
                    ),
                    fog_color_start: Vec4::new(0.45, 0.55, 0.65, 180.0),
                    fog_end_refl_strength: Vec4::new(500.0, 0.0, 0.0, 0.0),
                },
                water_texture: std_mat.base_color_texture.clone(),
                reflection_texture: Some(target.image.clone()),
            });
            commands
                .entity(ent)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert((MeshMaterial3d(planar_handle), water_surface_render_layers()));
        }
    }

    let Ok((mut refl_cam, mut refl_tf, mut refl_proj, refl_fog)) = refl_cam_q.single_mut() else {
        return;
    };
    let Some((first_water, water_blocks, _)) = planar_water_q.iter().next() else {
        refl_cam.is_active = false;
        return;
    };

    let cam_y = main_gtf.translation().y;
    let want_refl = render_cfg.water_reflections
        && !render_cfg.hardware_raytracing
        && cam_y > first_water.base_y + 0.12
        && cam_y < first_water.base_y + 110.0
        // The mirror view redraws the whole scene, so skip it when no water shows.
        && water_blocks.in_view(
            &Frustum(ViewFrustum::from_clip_from_world(
                &(main_proj.get_clip_from_view() * main_gtf.to_matrix().inverse()),
            )),
            main_gtf.translation(),
            first_water.base_y,
            main_fog
                .and_then(|f| linear_fog_range(&f.falloff))
                .map_or(f32::INFINITY, |(_, end)| end),
        );
    refl_cam.is_active = want_refl;

    let mut refl_vp = Mat4::IDENTITY;
    if want_refl {
        let next_tf = compute_reflected_camera_transform(main_gtf, first_water.base_y);
        *refl_tf = next_tf;
        if let Projection::Perspective(ref mp) = *main_proj {
            let mut rp = mp.clone();
            rp.aspect_ratio = i82_render::water::WATER_REFLECTION_WIDTH as f32
                / i82_render::water::WATER_REFLECTION_HEIGHT as f32;
            refl_vp = rp.get_clip_from_view() * next_tf.to_matrix().inverse();
            *refl_proj = Projection::Perspective(rp);
        }
        if let (Some(mf), Some(mut rf)) = (main_fog, refl_fog) {
            rf.clone_from(mf);
        }
    }

    let (fog_rgb, fog_start, fog_end) = match main_fog {
        Some(f) => {
            let lin = f.color.to_linear();
            let (s, e) = linear_fog_range(&f.falloff).unwrap_or((180.0, 600.0));
            (Vec3::new(lin.red, lin.green, lin.blue), s, e)
        }
        None => (Vec3::new(0.45, 0.55, 0.65), 180.0, 600.0),
    };
    let t = time.elapsed_secs();
    let refl_strength = if want_refl { 1.0 } else { 0.0 };
    let enhanced_flag = if render_cfg.enhanced_lighting {
        1.0
    } else {
        0.0
    };
    for (water, _, mat_handle) in &mut planar_water_q {
        if let Some(mut mat) = water_mats.get_mut(&mat_handle.0) {
            let (_, uv_off) = water.sample(t);
            let rep = water.repeats();
            mat.params.refl_view_proj = refl_vp;
            mat.params.uv_scale_offset = Vec4::new(rep, rep, uv_off.x, uv_off.y);
            mat.params.fog_color_start = Vec4::new(fog_rgb.x, fog_rgb.y, fog_rgb.z, fog_start);
            mat.params.fog_end_refl_strength = Vec4::new(fog_end, refl_strength, t, enhanced_flag);
        }
    }
    let _ = &mut std_mats;
}

#[cfg(not(target_arch = "wasm32"))]
fn toggle_rear_view_mirror(
    keys: Res<ButtonInput<KeyCode>>,
    mut enabled: ResMut<RearViewMirrorEnabled>,
    shell: Option<Res<crate::shell::state::ShellState>>,
) {
    let typing = shell.is_some_and(|s| s.open || s.ingame_chat_open);
    if keys.just_pressed(KeyCode::KeyN) && !typing {
        enabled.0 = !enabled.0;
    }
}

fn spawn_rear_view_mirror(
    mut commands: Commands,
    render_cfg: Option<Res<I82RenderConfig>>,
    main_fog: Query<&DistanceFog, With<FlyCamera>>,
) {
    let tonemapping = render_cfg
        .as_deref()
        .map(i82_render::tonemapping_for_config)
        .unwrap_or(Tonemapping::None);
    let deband_dither = render_cfg
        .as_deref()
        .map(i82_render::deband_dither_for_config)
        .unwrap_or(bevy::core_pipeline::tonemapping::DebandDither::Disabled);
    commands.spawn((
        RearViewMirrorCamera,
        Camera3d::default(),
        Camera {
            order: 1,
            is_active: false,
            invert_culling: true,
            clear_color: ClearColorConfig::Default,
            // Clear the mirror pass to the arena sky, but retain the main view outside the blit.
            output_mode: CameraOutputMode::Write {
                blend_state: None,
                clear_color: ClearColorConfig::None,
            },
            ..default()
        },
        Msaa::Off,
        tonemapping,
        deband_dither,
        main_fog.single().cloned().unwrap_or_default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 27.0_f32.to_radians(),
            near: 0.15,
            far: 8000.0,
            ..default()
        }),
    ));
}

// Retail accepts the config token but discards its value (0x1006eea4). Use a
// 4:1 inset, capped by height so it stays clear of the road on ultrawide screens.
fn rear_view_viewport(size: UVec2) -> Option<Viewport> {
    let height = (size.x / 12).min(size.y / 7);
    if height < 8 {
        return None;
    }
    let width = height * 4;
    Some(Viewport {
        physical_position: UVec2::new((size.x - width) / 2, (size.y / 40).max(4)),
        physical_size: UVec2::new(width, height),
        ..default()
    })
}

/// In Interior (F1) 3D cockpit view, cvpitdef.sbx places the live 3D `G_Radar`
/// on the upper-left, `G_weapons` in the upper-center visor and the warning lamps in the bar
/// to the right of it; the mirror goes into the corner below that bar.
fn rear_view_viewport_for_mode(size: UVec2, cam_mode: CameraMode) -> Option<Viewport> {
    if cam_mode != CameraMode::Interior || size.y == 0 {
        return rear_view_viewport(size);
    }
    // On an upright phone the dashboard fills only the middle of the picture.
    let widen = i82_ui::cockpit_widening(size.x as f32 / size.y as f32);
    let cabin = (size.y as f32 / widen) as u32;
    let height = (size.x / 15).min(cabin / 8);
    if height < 8 {
        return None;
    }
    let width = height * 4;
    let margin = (size.x / 40).max(8);
    // The visor keeps its size against the height of the picture.
    let x = (size.x / 2 + cabin / 4).min(size.x.saturating_sub(width + margin));
    Some(Viewport {
        physical_position: UVec2::new(x, (size.y - cabin) / 2 + cabin * 29 / 200),
        physical_size: UVec2::new(width, height),
        ..default()
    })
}

fn rear_view_pose(sim: &ActiveSim) -> Option<Transform> {
    if sim.show_wireframe_map
        || sim.scene.playing()
        || !matches!(sim.cam_mode, CameraMode::Interior | CameraMode::Chase)
        // It hangs in front of the windscreen, not wherever the driver looks.
        || (sim.cam_mode == CameraMode::Interior && sim.look_yaw_offset.abs() > 0.05)
    {
        return None;
    }
    let v = &sim.session.vehicles[sim.session.player_vehicle_index()?];
    if v.destroyed {
        return None;
    }
    let (pos, rot) = sim.interpolated_vehicle_pose(v.id, v.position, v.rotation);
    let roof = Vec3::new(
        0.0,
        v.spec.bbox_max.y.max(v.spec.cockpit_eye.y) + 0.18,
        // The tail boom of Rank's drill would fill the whole picture.
        if v.spec.cdf_file.eq_ignore_ascii_case("cxmindr2.cdf") {
            v.spec.bbox_min.z - 7.0
        } else {
            v.spec.bbox_min.z * 0.85
        },
    );
    // Vehicle forward is +Z and Bevy looks down -Z. Reflect X (and invert
    // culling above) so a car overtaking on the left stays on the left.
    Some(Transform {
        translation: pos + rot * roof,
        rotation: rot * Quat::from_rotation_x(-5.0_f32.to_radians()),
        scale: Vec3::new(-1.0, 1.0, 1.0),
    })
}

/// The realistic sky keeps its ambient light in the environment map, so the mirror needs it too.
fn light_rear_view_mirror(
    mut commands: Commands,
    cfg: Option<Res<I82RenderConfig>>,
    sky: Option<Res<ArenaSkyEnvironmentMap>>,
    mirrors: Query<(Entity, Option<&EnvironmentMapLight>), With<RearViewMirrorCamera>>,
) {
    let want = sky.filter(|_| cfg.is_some_and(|c| c.realism.real_sky));
    for (mirror, lit) in &mirrors {
        match (&want, lit) {
            (Some(sky), _) if lit.is_none() || sky.is_changed() => {
                commands.entity(mirror).insert(sky.env_map.clone());
            }
            (None, Some(_)) => {
                commands.entity(mirror).remove::<EnvironmentMapLight>();
            }
            _ => {}
        }
    }
}

/// With the sky light of the main view, the water's mirror view draws with the same shaders. Without
/// it every browser stood still for seconds to build them when the first water came into sight.
fn light_water_reflections(
    mut commands: Commands,
    main: Query<Option<&EnvironmentMapLight>, (With<FlyCamera>, Without<WaterReflectionCamera>)>,
    mirrors: Query<(Entity, Option<&EnvironmentMapLight>), With<WaterReflectionCamera>>,
) {
    let Ok(want) = main.single() else {
        return;
    };
    let look = |l: &EnvironmentMapLight| (l.specular_map.id(), l.diffuse_map.id(), l.intensity);
    for (mirror, lit) in &mirrors {
        match want {
            Some(sky) if lit.map(look) != Some(look(sky)) => {
                commands.entity(mirror).insert(sky.clone());
            }
            None if lit.is_some() => {
                commands.entity(mirror).remove::<EnvironmentMapLight>();
            }
            _ => {}
        }
    }
}

fn sync_rear_view_mirror(
    enabled: Res<RearViewMirrorEnabled>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    sim: Option<Res<ActiveSim>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    main_fog: Query<&DistanceFog, (With<FlyCamera>, Without<RearViewMirrorCamera>)>,
    hud: Option<Res<HudState>>,
    mut mirrors: Query<(&mut Camera, &mut Transform, &mut DistanceFog), With<RearViewMirrorCamera>>,
) {
    let Ok((mut camera, mut transform, mut fog)) = mirrors.single_mut() else {
        return;
    };
    // Copy the final altitude blend, including while the mirror is hidden.
    if let Ok(main) = main_fog.single() {
        fog.clone_from(main);
    }
    // It is drawn over everything, so also over the pause menu.
    if enabled.0
        && !shell.is_some_and(|s| s.open)
        && let Some(sim) = sim.as_deref()
        && let Some(pose) = rear_view_pose(sim)
        && let Ok(window) = windows.single()
        && hud_view(sim) != CameraMode::Cinematic
        // Without the dashboard the weapon list hangs where that view puts the mirror.
        && let bare = hud.is_some_and(|h| h.snapshot.no_cockpit)
        && let Some(viewport) = rear_view_viewport_for_mode(
            window.physical_size(),
            if bare { CameraMode::Chase } else { sim.cam_mode },
        )
    {
        camera.viewport = Some(viewport);
        camera.is_active = true;
        *transform = pose;
    } else {
        camera.is_active = false;
        camera.viewport = None;
    }
}

/// Night levels keep their dark tones under the film curve, in the main view and the mirror.
fn sync_night_exposure_system(
    render_cfg: Res<I82RenderConfig>,
    lighting: Option<Res<UndergroundLightingConfig>>,
    mut commands: Commands,
    cameras: Query<(Entity, Option<&ColorGrading>, Has<Vignette>), MainOrMirror>,
) {
    let (gamma, lift) =
        lighting.map_or((1., 0.), |l| i82_render::night::night_lift(&render_cfg, &l));
    for (camera, grading, graded) in &cameras {
        let graded = if graded {
            cinematic_components().0
        } else {
            ColorGrading::default()
        };
        let want = graded.global.exposure + lift;
        if grading.map_or(0., |g| g.global.exposure) != want {
            let mut graded = graded;
            graded.global.exposure = want;
            for section in graded.all_sections_mut() {
                section.gamma = gamma;
            }
            commands.entity(camera).insert(graded);
        }
    }
}

type MainOrMirror = Or<(With<FlyCamera>, With<RearViewMirrorCamera>)>;

/// Toggle Enhanced Graphics v4 post-FX (HDR Bloom, FXAA, native-resolution CAS sharpening,
/// per-arena sky IBL cubemap reflections) and Native Desktop ULTRA effects (SSAO, SSR,
/// Contact Shadows, Motion Blur) on the active 3D camera.
/// Classic 1999 mode (default) stays pure SDR with zero post-FX overhead.
#[allow(clippy::type_complexity)]
fn sync_enhanced_camera_fx_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    mut roofed: ResMut<RoofFade>,
    render_cfg: Res<I82RenderConfig>,
    sky_ibl: Option<Res<ArenaSkyEnvironmentMap>>,
    retail_refl: Option<Res<RetailReflectionEnvironmentMap>>,
    underground: Option<Res<i82_render::sky::UndergroundLightingConfig>>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    cam_q: Query<
        (
            Entity,
            &GlobalTransform,
            Option<&Bloom>,
            Option<&Fxaa>,
            Option<&EnvironmentMapLight>,
            Has<Vignette>,
        ),
        With<FlyCamera>,
    >,
) {
    let want_enhanced =
        (render_cfg.enhanced_lighting || render_cfg.raytraced_bake || render_cfg.ultra_post_fx)
            && underground.as_deref().is_none_or(|lit| lit.filmed);
    let ibl_changed = sky_ibl.as_ref().is_some_and(|r| r.is_changed())
        || retail_refl.as_ref().is_some_and(|r| r.is_changed());
    for (cam_ent, cam_gtf, existing_bloom, existing_fxaa, existing_ibl, graded) in &cam_q {
        if render_cfg.realism.cinematic_grade && !graded {
            commands.entity(cam_ent).insert(cinematic_components());
        } else if !render_cfg.realism.cinematic_grade && graded {
            commands
                .entity(cam_ent)
                .remove::<(Vignette, ChromaticAberration)>()
                .insert(ColorGrading::default());
        }
        if want_enhanced {
            if existing_bloom.is_none() {
                commands.entity(cam_ent).insert(Bloom {
                    intensity: 0.16,
                    low_frequency_boost: 0.55,
                    prefilter: BloomPrefilter {
                        threshold: 0.85,
                        threshold_softness: 0.35,
                    },
                    composite_mode: BloomCompositeMode::Additive,
                    ..Bloom::NATURAL
                });
            }
            if existing_fxaa.is_none() && !render_cfg.hardware_raytracing {
                commands.entity(cam_ent).insert(Fxaa::default());
                // Bevy 0.20's CAS uniform is 4 bytes (requires native/WebGPU
                // BUFFER_BINDINGS_NOT_16_BYTE_ALIGNED, rejected by WebGL2).
                #[cfg(not(target_arch = "wasm32"))]
                commands.entity(cam_ent).insert(ContrastAdaptiveSharpening {
                    enabled: true,
                    sharpening_strength: 0.45,
                    denoise: false,
                });
            } else if render_cfg.hardware_raytracing && existing_bloom.is_none() {
                #[cfg(not(target_arch = "wasm32"))]
                commands.entity(cam_ent).insert(ContrastAdaptiveSharpening {
                    enabled: true,
                    sharpening_strength: 0.20,
                    denoise: true,
                });
            }
            if let Some(ibl) = sky_ibl.as_deref() {
                // No sky light gets down into the mines and hangars.
                let buried = (underground.as_deref())
                    .map_or(0.0, |u| u.altitude_blend(cam_gtf.translation().y));
                let roof = sim.as_deref().map_or(0.0, |sim| {
                    roof_over(&sim.session.world, cam_gtf.translation())
                });
                let fade = 1.0 - (-time.delta_secs() / 0.35).exp();
                roofed.0 += (roof - roofed.0) * if ibl_changed { 1.0 } else { fade };
                let intensity = ibl.env_map.intensity * (1.0 - 0.9 * buried.max(0.8 * roofed.0));
                if ibl_changed
                    || existing_ibl
                        .is_none_or(|now| (now.intensity - intensity).abs() > 0.01 * intensity)
                {
                    commands.entity(cam_ent).insert(EnvironmentMapLight {
                        intensity,
                        ..ibl.env_map.clone()
                    });
                }
            }
        } else {
            if existing_bloom.is_some() {
                commands.entity(cam_ent).remove::<(Bloom, Hdr)>();
            }
            if existing_fxaa.is_some() {
                commands.entity(cam_ent).remove::<Fxaa>();
                #[cfg(not(target_arch = "wasm32"))]
                commands
                    .entity(cam_ent)
                    .remove::<ContrastAdaptiveSharpening>();
            }
            // R3/U6: attach retail arena Reflection_Map / Underground_Reflection_Map specular cubemap
            // in Classic 1999 mode when Car Shine is enabled so vehicle paint shine masks and chrome
            // reflect the arena.
            if render_cfg.car_shine
                && let Some(refl) = retail_refl.as_deref()
            {
                let is_ug = underground
                    .as_deref()
                    .is_some_and(|u| u.enabled && u.altitude_blend(cam_gtf.translation().y) > 0.5);
                let desired = if is_ug {
                    refl.underground_env_map
                        .as_ref()
                        .unwrap_or(&refl.surface_env_map)
                } else {
                    (refl.night_env_map.as_ref())
                        .filter(|_| shell.as_deref().is_some_and(|s| s.night_shine))
                        .unwrap_or(&refl.surface_env_map)
                };
                let needs_update = existing_ibl
                    .is_none_or(|cur| cur.specular_map != desired.specular_map)
                    || ibl_changed
                    || render_cfg.is_changed();
                if needs_update {
                    commands.entity(cam_ent).insert(desired.clone());
                }
            } else if existing_ibl.is_some() {
                commands.entity(cam_ent).remove::<EnvironmentMapLight>();
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            #[cfg(feature = "raytracing")]
            let use_hw_rt = render_cfg.hardware_raytracing;
            #[cfg(not(feature = "raytracing"))]
            let use_hw_rt = false;

            #[cfg(feature = "raytracing")]
            if use_hw_rt && (existing_bloom.is_none() || render_cfg.is_changed()) {
                let mut ec = commands.entity(cam_ent);
                ec.insert((
                    Msaa::Off,
                    CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                ));
                if render_cfg.pathtracer {
                    ec.insert(Pathtracer::default());
                } else {
                    ec.insert(i82_solari_lighting());
                }
            }

            if render_cfg.ultra_post_fx && !use_hw_rt {
                if existing_bloom.is_none() || render_cfg.is_changed() {
                    commands.entity(cam_ent).insert((
                        Msaa::Off,
                        // No screen-space reflections: they need deferred materials, which only
                        // the wet streets have, and turned car paint and rock into mirrors.
                        ScreenSpaceAmbientOcclusion::default(),
                        ContactShadows::default(),
                        MotionBlur {
                            shutter_angle: 0.30,
                            samples: 4,
                        },
                    ));
                }
            } else if render_cfg.is_changed() {
                commands.entity(cam_ent).remove::<(
                    ScreenSpaceAmbientOcclusion,
                    ScreenSpaceReflections,
                    ContactShadows,
                    MotionBlur,
                )>();
                // The effects bring these along, and Bevy leaves them behind.
                if !use_hw_rt && render_cfg.realism.bits() == 0 {
                    commands
                        .entity(cam_ent)
                        .remove::<(
                            DepthPrepass,
                            NormalPrepass,
                            MotionVectorPrepass,
                            DeferredPrepass,
                        )>()
                        .insert(Msaa::default());
                }
            }
        }
    }
}

#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
type PendingRtMeshQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Mesh3d,
        &'static MeshMaterial3d<StandardMaterial>,
    ),
    (
        Without<RaytracingMesh3d>,
        Without<bevy::light::NotShadowCaster>,
    ),
>;

/// Attaches `RaytracingMesh3d` to all newly spawned opaque, lit, shadow-casting `Mesh3d`
/// entities so Bevy Solari builds hardware BLAS/TLAS entries for the arena, vehicles, peds,
/// and buildings. Transparent/unlit/road-decal meshes remain in raster only.
#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
pub fn sync_raytracing_meshes_system(
    mut commands: Commands,
    render_cfg: Res<I82RenderConfig>,
    materials: Res<Assets<StandardMaterial>>,
    query: PendingRtMeshQuery<'_, '_>,
) {
    if !render_cfg.hardware_raytracing {
        return;
    }
    for (entity, mesh, mat_handle) in &query {
        let Some(mat) = materials.get(&mat_handle.0) else {
            continue;
        };
        if mat.unlit || !matches!(mat.alpha_mode, AlphaMode::Opaque) {
            continue;
        }
        let mut ec = commands.entity(entity);
        ec.insert(RaytracingMesh3d(mesh.0.clone()));
        if render_cfg.pathtracer {
            ec.remove::<Mesh3d>();
        }
    }
}

/// Builds the default Solari ReSTIR DI+GI lighting component tuned for large outdoor Interstate '82 arenas.
#[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
pub fn i82_solari_lighting() -> SolariLighting {
    SolariLighting {
        restir: true,
        confidence_weight_cap: 32.0,
        primary_di_samples: 32,
        secondary_di_samples: 16,
        max_bounces: 2,
        world_cache_max_temporal_samples: 64.0,
        world_cache_direct_light_sample_count: 64,
        world_cache_max_gi_ray_distance: 100.0,
        world_cache_position_base_cell_size: 0.25,
        ..default()
    }
}

pub fn run_interactive_app(vfs: ActiveVfs, launch: ClientLaunchConfig) {
    #[cfg(not(target_arch = "wasm32"))]
    let made_ahead = preload::preload_in_terminal(&vfs, &launch);
    let (w, h) = launch.window_size;
    let mut app = App::new();
    let hw_rt = launch.render_config.hardware_raytracing;
    let hw_pt = launch.render_config.pathtracer;
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!("Interstate '82 - {}", launch.level),
            resolution: bevy::window::WindowResolution::new(w, h),
            #[cfg(target_arch = "wasm32")]
            canvas: Some("#i82-canvas".to_string()),
            #[cfg(target_arch = "wasm32")]
            fit_canvas_to_parent: true,
            ..default()
        }),
        ..default()
    }))
    .add_plugins(mouse_keys::plugin)
    .add_plugins((
        DrivingHudPlugin,
        RearViewMirrorPlugin,
        PlanarWaterReflectionPlugin,
        i82_render::ground_fade::GroundFadePlugin,
        i82_render::headlight::HeadlightPlugin,
        i82_render::night::NightFxPlugin,
        i82_render::outdoor::OutdoorPlugin,
        MeshBindGroupCachePlugin,
        crate::shell::DynaDyneShellPlugin,
    ));
    #[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
    if hw_rt {
        app.add_plugins(SolariPlugins);
        if hw_pt {
            app.add_plugins(PathtracingPlugin);
        }
        app.add_systems(Update, sync_raytracing_meshes_system);
    }
    let _ = (hw_rt, hw_pt);
    app.insert_resource(vfs)
        .insert_resource(LaunchConfigRes(launch.clone()))
        .insert_resource(DebugOverlayState {
            enabled: launch.debug_overlay,
            ..default()
        })
        .insert_resource(launch.render_config)
        .insert_resource(PendingSceneReload::default())
        .init_resource::<No2FlameState>()
        .init_resource::<puffs::ShotPuffs>()
        .init_resource::<weather::Weather>()
        .init_resource::<strikes::Strikes>()
        .init_resource::<i82_render::model::SbxVfxPrototypeCache>()
        .add_systems(Startup, setup_initial_scene)
        .add_systems(
            Update,
            (
                fade_skid_ribbons.after(step_simulation_system),
                sync_no2_flames_system.after(step_simulation_system),
                puffs::shot_puffs_system.after(sync_sim_visuals_system),
                wrecks::left_wrecks_system.after(sync_sim_visuals_system),
                show_trout_bases_system.after(sync_sim_visuals_system),
                ground_strips::sync_ground_strips_system.after(step_simulation_system),
                storm_bolt::expire_storm_bolts,
                screen_drops::screen_drops_system.after(step_simulation_system),
                puffs::gas_haze_system.after(step_simulation_system),
                sync_decoy_visuals_system.after(step_simulation_system),
                sync_debug_overlay_system,
            ),
        )
        .add_systems(
            Update,
            (
                step_simulation_system.after(process_pending_reload),
                sync_sim_visuals_system.after(step_simulation_system),
                sync_laser_beams_system.after(step_simulation_system),
                sync_race_checkpoints_system.after(step_simulation_system),
                (
                    sync_cockpit_lamps_system.after(step_simulation_system),
                    sync_regen_glow_system.after(sync_sim_visuals_system),
                    sync_hand_light_system.after(step_simulation_system),
                    sync_blown_wheel_materials_system.after(sync_sim_visuals_system),
                ),
                (
                    spawn_sbx_vfx_system.after(step_simulation_system),
                    sync_dynamic_lights_system.after(spawn_sbx_vfx_system),
                ),
                (sync_vehicle_lights_system, sync_street_lamps_system)
                    .after(sync_sim_visuals_system),
                (
                    (animate_pedestrian_rig_system, follow_ped_eye_system)
                        .chain()
                        .after(sync_remote_pedestrians_system),
                    animate_mortar_rigs_system.after(sync_sim_visuals_system),
                    mount_vehicle_handguns.after(sync_sim_visuals_system),
                    animate_vehicle_handguns
                        .after(mount_vehicle_handguns)
                        .after(camera_controller_system),
                    animate_hidden_chassis_rig_system,
                )
                    .after(step_simulation_system),
                animate_world_props_and_uvs_system.after(step_simulation_system),
                sync_bunker_visuals_system.after(step_simulation_system),
                sync_mission_actors_system.after(step_simulation_system),
                (sync_breakable_props_system, collapse_props_system)
                    .chain()
                    .after(step_simulation_system),
                (
                    step_flying_debris_system,
                    knocked::step_knocked_props_system,
                    rubble::step_rubble_system,
                )
                    .after(sync_breakable_props_system),
                step_vfx_and_extras_system.after(camera_controller_system),
                (sync_remote_pedestrians_system, clear_fallen_bodies_system)
                    .chain()
                    .after(step_simulation_system),
                camera_controller_system.after(step_simulation_system),
                sync_sky_to_camera.after(camera_controller_system),
                process_pending_reload.run_if(preload::ready),
                (sync_enhanced_camera_fx_system, sync_night_exposure_system).chain(),
                glass_casts_no_shadow_system,
            ),
        )
        .init_resource::<VehiclePaintDamageState>()
        .init_resource::<bends::BentBodies>()
        .init_resource::<RoofFade>()
        .init_resource::<RetailHudOverlayTimers>()
        .add_systems(
            Update,
            (
                scene::mission_voice_system.after(step_simulation_system),
                shock_ring::update.after(step_simulation_system),
                lost_blast::update.after(step_simulation_system),
                (lost_plants::update, lost_plants::keep_thin_twigs)
                    .chain()
                    .after(camera_controller_system),
                (
                    strikes::strikes_system.before(puffs::shot_puffs_system),
                    weather::weather_system,
                    strikes::shock_skin_system.after(sync_sim_visuals_system),
                    strikes::magma_rings_system,
                )
                    .after(step_simulation_system),
                hand_over_next_build_system.after(step_simulation_system),
                sync_world_name_labels_system.after(camera_controller_system),
                sync_lens_flare_overlay_system
                    .after(camera_controller_system)
                    .after(sync_vehicle_lights_system),
                sync_retail_hud_overlays_system.after(step_simulation_system),
                sync_vehicle_paint_damage_system.after(sync_sim_visuals_system),
                bends::bend_car_bodies_system.after(sync_sim_visuals_system),
            ),
        );
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.insert_resource(made_ahead).add_systems(
            Update,
            (
                gamepad::read_gamepads.before(step_simulation_system),
                mouse_keys::mouse_steering_system.before(step_simulation_system),
                shell::pause_key_system.after(step_simulation_system),
                preload::preload_models_system.before(process_pending_reload),
            ),
        );
        i82_audio::register_stereo_audio(&mut app);
    }
    app.run();
}

/// Wave 103B: Build a JSON snapshot of the active match results (for both solo Instant Action
/// and Multiplayer) exposing retail DLL `ModeRuntime::match_exit_due()` (20.0 s celebration delay
/// at `0x100d8768..0x100d9881`) and excluding unoccupied parked cars.
#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn build_match_result_json(session: &SimSession) -> String {
    let mr = &session.mode_runtime;
    let remaining_sec = mr
        .match_exit_deadline
        .map(|d| (d - f64::from(mr.match_time)).max(0.0));
    let scores_json: Vec<serde_json::Value> = mr
        .scores
        .iter()
        .filter(|s| {
            session
                .vehicles
                .iter()
                .find(|v| v.id == s.vehicle_id)
                .is_none_or(|v| v.occupied)
        })
        .map(|s| {
            let (net_kills, net_saves) = mr.net_kills_and_saves(s);
            serde_json::json!({
                "vid": session.to_wire_vid(s.vehicle_id),
                "player_name": s.player_name,
                "vehicle_name": s.vehicle_name,
                "team": s.team,
                "score": s.score,
                "kills": s.kills,
                "net_kills": net_kills,
                "deaths": s.deaths,
                "catches": s.catches,
                "saves": s.saves,
                "net_saves": net_saves,
                "laps": s.laps,
                "next_checkpoint": s.next_checkpoint,
                "last_lap_secs": s.last_lap_secs,
                "cash": s.cash,
                "wins": s.wins,
                "losses": s.losses,
                "carries": s.carries,
                "time_in_game": s.time_in_game,
                "ping_ms": s.ping_ms,
            })
        })
        .collect();
    serde_json::json!({
        "mode": mr.mode.slug(),
        "banner": mr.status_banner,
        "match_over": mr.match_over,
        "match_exit_due": mr.match_exit_due(),
        "match_exit_remaining_sec": remaining_sec,
        "match_time": mr.match_time,
        "team_count": mr.team_count,
        "condition_limit": mr.condition_limit,
        "team_scores": mr.team_scores,
        "scores": scores_json,
    })
    .to_string()
}

#[cfg(target_arch = "wasm32")]
mod wasm_entry {
    use super::*;
    use std::collections::HashSet;
    use std::sync::OnceLock;
    use wasm_bindgen::prelude::*;

    use super::ModeScoreSyncTuple;
    use i82_render::RealismOptions;

    enum WasmBridgeCmd {
        SetMode(GameMode),
        SetVehicle(String),
        ApplyCustomVdf(String),
        InvalidateOverlayAsset(String),
        SetMuted(bool),
        SetKeybindings(String),
        SetLostFeatures(bool),
        SetProfanityVo(bool),
        SetBailOutDive(bool),
        ApplyCheat(String),
        EndMissionIncomplete,
        SetRearViewMirror(bool),
        SetLensFlares(bool),
        SetCarShine(bool),
        SetWaterReflections(bool),
        SetHudHelpers(bool),
        SetGraphicsOptions {
            upscale_2x: bool,
            anisotropic: bool,
            lighting: bool,
            extended_fog: bool,
            raytraced_bake: bool,
            mesh_subdivision: bool,
            ultra_post_fx: bool,
            realism: RealismOptions,
        },
        SetParticleDetail(f32),
        SetAutoRespawn(bool),
        SetMpStatus(String),
        SetLocalPeerId(u32),
        SetLocalTeam(i32),
        SetLocalPingMs(u32),
        SetGamepadInput(f32, f32, f32, bool, bool, bool, bool),
        SetGamepadLook(f32, f32),
        TriggerAction(String),
        SetMatchOptions {
            time_limit_min: u32,
            potato_timer_sec: u32,
        },
        SetConditionLimit(u32),
        SetTeamCount(u8),
        SetSoloAiConfig {
            bot_count: usize,
            skill: u8,
        },
        SetCustomAiRoster(Vec<i82_sim::CustomBotConfig>),
        SetDifficultyLevel(u8),
        SetMpAiConfig {
            bot_count: u8,
            difficulty: u8,
            is_host: bool,
        },
        RemoteBotDamage {
            target_id: u32,
            attacker_id: u32,
            amount: f32,
            weapon_class: Option<String>,
        },
        UpsertPeer {
            id: u32,
            name: String,
            team: i32,
            vehicle: String,
            paint: Option<String>,
            pos: Vec3,
            rot: Quat,
            vel: Vec3,
            destroyed: bool,
            on_foot: bool,
            ped_pos: Vec3,
            ped_yaw: f32,
            ped_vel: Vec3,
            ped_grounded: bool,
        },
        SetPeerVisuals {
            id: u32,
            steer: f32,
            flags: u8,
            wheel_blown: u8,
            ped_anim: u8,
        },
        SetPeerExtendedState {
            id: u32,
            health: Option<f32>,
            armor: Option<f32>,
            max_armor: Option<f32>,
            max_internal: Option<f32>,
            engine_running: Option<bool>,
            turret_yaw: Option<f32>,
            ang_vel: Option<Vec3>,
            selected_weapon: Option<u8>,
        },
        RemoteFire {
            peer_id: u32,
            origin: Vec3,
            velocity: Vec3,
            damage: f32,
            splash: f32,
            sound: String,
            weapon_class: Option<String>,
            target_peer_id: Option<u32>,
        },
        RemoteDamage {
            from_peer_id: u32,
            amount: f32,
            weapon_class: Option<String>,
        },
        RemoteKill {
            victim_peer_id: u32,
            attacker_peer_id: Option<u32>,
        },
        RemoteDecoy {
            peer_id: u32,
            is_flare: bool,
            pos: Vec3,
            velocity: Vec3,
        },
        RemoteBreakProp {
            prop_id: u32,
            velocity: Vec3,
        },
        RemoteHazard {
            peer_id: u32,
            kind: HazardKind,
            pos: Vec3,
            radius: f32,
            damage: f32,
            ttl_sec: Option<f32>,
        },
        SetPeerConnGen {
            peer_id: u32,
            conn_gen: u64,
        },
        RemoteCustomVdf {
            peer_id: u32,
            conn_gen: u64,
            vdf_text: String,
        },
        ClearRemoteCustomVdf {
            peer_id: u32,
            conn_gen: u64,
        },
        RemoteModeSync {
            team_scores: [i32; 5],
            trouts: Vec<(i32, Option<u32>, [f32; 3], bool)>,
            potato_carrier: Option<u32>,
            potato_timer: f32,
            match_over: bool,
            match_time: Option<f32>,
            scores: Vec<ModeScoreSyncTuple>,
        },
        RemovePeer(u32),
    }

    static WASM_OVERLAY: OnceLock<Arc<MemoryOverlayProvider>> = OnceLock::new();
    static WASM_NEXT_LEVEL: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    static WASM_REQUESTED_MODE: OnceLock<Mutex<Option<GameMode>>> = OnceLock::new();
    static WASM_BRIDGE_QUEUE: OnceLock<Mutex<Vec<WasmBridgeCmd>>> = OnceLock::new();
    static WASM_PLAYER_POSE_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_MATCH_RESULT_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_AUDIO_STATE_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_DEBUG_INFO_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_AUDIO_EVENTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    static WASM_SHELL_HOST_ACTIONS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    static WASM_IMPORTED_VDF: OnceLock<Mutex<Option<(String, String)>>> = OnceLock::new();
    static WASM_CUSTOM_MAP_LAUNCH: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    static WASM_SHELL_MENU_OPEN: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(true);
    static WASM_OPEN_MENU_REQUEST: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    /// The pad button that was pressed in a menu, plus one.
    static WASM_MENU_PAD: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static PAD_MAP: Mutex<Vec<u8>> = Mutex::new(Vec::new());
    static WASM_ESCAPE_REQUEST: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    pub(super) static WASM_TOUCH_BUTTONS: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static WASM_TOUCH_STATE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    static WASM_CHAT_REQUEST: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static WASM_REFRESH_CATALOG_REQUEST: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
    static WASM_LOAD_PROGRESS_PCT: std::sync::atomic::AtomicU32 =
        std::sync::atomic::AtomicU32::new(0);

    pub(crate) fn request_level_switch(level: &str) {
        WASM_LOAD_PROGRESS_PCT.store(6, std::sync::atomic::Ordering::Relaxed);
        if let Some(lock) = WASM_NEXT_LEVEL.get() {
            *lock.lock().unwrap() = Some(level.to_string());
        }
    }

    pub(crate) fn loading_progress_frac() -> f32 {
        (WASM_LOAD_PROGRESS_PCT.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0)
            .clamp(0.0, 1.0)
    }

    pub(crate) fn request_host_action(action: &str) {
        if let Some(q) = WASM_SHELL_HOST_ACTIONS.get() {
            q.lock().unwrap().push(action.to_string());
        }
    }

    #[wasm_bindgen]
    pub fn drain_shell_host_actions() -> String {
        let Some(q) = WASM_SHELL_HOST_ACTIONS.get() else {
            return "[]".to_string();
        };
        let list: Vec<String> = q.lock().unwrap().drain(..).collect();
        serde_json::to_string(&list).unwrap_or_else(|_| "[]".to_string())
    }

    #[wasm_bindgen]
    pub fn import_shell_vdf(filename: &str, content: &str) {
        let slot = WASM_IMPORTED_VDF.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap() = Some((filename.to_string(), content.to_string()));
    }

    static IMPORTED_PAINT: Mutex<Option<(String, Vec<u8>)>> = Mutex::new(None);

    #[wasm_bindgen]
    pub fn import_shell_paint(filename: &str, bytes: &[u8]) {
        *IMPORTED_PAINT.lock().unwrap() = Some((filename.to_string(), bytes.to_vec()));
    }

    pub(crate) fn take_imported_paint() -> Option<(String, Vec<u8>)> {
        IMPORTED_PAINT.lock().unwrap().take()
    }

    pub(crate) fn take_imported_vdf() -> Option<(String, String)> {
        WASM_IMPORTED_VDF
            .get()
            .and_then(|m| m.lock().unwrap().take())
    }

    #[wasm_bindgen]
    pub fn launch_custom_map(level: &str) {
        let slot = WASM_CUSTOM_MAP_LAUNCH.get_or_init(|| Mutex::new(None));
        *slot.lock().unwrap() = Some(level.to_string());
    }

    pub(crate) fn take_custom_map_launch() -> Option<String> {
        WASM_CUSTOM_MAP_LAUNCH
            .get()
            .and_then(|m| m.lock().unwrap().take())
    }

    /// 1 = the player wants to export, 2 = import.
    static SAVE_REQUEST: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    static SAVE_FILE: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

    pub(crate) fn request_save_file(export: bool) {
        let request = if export { 1 } else { 2 };
        SAVE_REQUEST.store(request, std::sync::atomic::Ordering::Relaxed);
    }

    #[wasm_bindgen]
    pub fn take_save_request() -> u8 {
        SAVE_REQUEST.swap(0, std::sync::atomic::Ordering::Relaxed)
    }

    #[wasm_bindgen]
    pub fn export_save() -> Option<String> {
        use crate::shell::{save, state::ShellPersistedSettings};
        ShellPersistedSettings::load(None).map(|s| save::export(&s))
    }

    /// What importing this file would replace, to ask the player. Fails on any other file.
    #[wasm_bindgen]
    pub fn describe_save(text: &str) -> Result<String, JsValue> {
        use crate::shell::{save, state::ShellPersistedSettings};
        let file = save::parse(text).map_err(|e| JsValue::from_str(&e))?;
        let own = ShellPersistedSettings::load(None).unwrap_or_default();
        Ok(format!(
            "In this file: {}.\nIn this browser: {}.",
            save::describe(&file),
            save::describe(&own)
        ))
    }

    #[wasm_bindgen]
    pub fn import_save(text: String) {
        *SAVE_FILE.lock().expect("save file") = Some(text);
    }

    static VOICE_LENGTH: std::sync::Mutex<Option<(u32, f32)>> = std::sync::Mutex::new(None);
    static VOICE_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

    /// The page says how long a mission line takes, 0 if it cannot play it.
    #[wasm_bindgen]
    pub fn report_voice_length(line: u32, seconds: f32) {
        *VOICE_LENGTH.lock().expect("voice length") = Some((line, seconds));
    }

    pub(crate) fn take_voice_length() -> Option<(u32, f32)> {
        VOICE_LENGTH.lock().expect("voice length").take()
    }

    pub(crate) fn next_voice_id() -> u32 {
        VOICE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
    }

    #[wasm_bindgen]
    pub fn is_shell_menu_open() -> bool {
        WASM_SHELL_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed)
    }

    #[wasm_bindgen]
    pub fn open_shell_menu() {
        WASM_OPEN_MENU_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// The real button for each job of `pad_map::JOBS`.
    #[wasm_bindgen]
    pub fn pad_map() -> Vec<u8> {
        PAD_MAP.lock().expect("pad map").clone()
    }

    /// Any button pressed while a menu is open, numbered as in the standard gamepad.
    #[wasm_bindgen]
    pub fn menu_pad(button: u32) {
        WASM_MENU_PAD.store(button + 1, std::sync::atomic::Ordering::Relaxed);
    }

    #[wasm_bindgen]
    pub fn press_shell_escape() {
        WASM_ESCAPE_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// What the phone controls should offer: 1 = a text box waits for letters,
    /// 2 = on foot, 4 = in a multiplayer room.
    #[wasm_bindgen]
    pub fn touch_state() -> u32 {
        WASM_TOUCH_STATE.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Messages start below the touch buttons once the page shows them.
    #[wasm_bindgen]
    pub fn set_touch_buttons(shown: bool) {
        WASM_TOUCH_BUTTONS.store(shown, std::sync::atomic::Ordering::Relaxed);
    }

    #[wasm_bindgen]
    pub fn open_ingame_chat() {
        WASM_CHAT_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    #[wasm_bindgen]
    pub fn refresh_shell_catalog() {
        WASM_REFRESH_CATALOG_REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn sync_wasm_shell_flags_system(
        mut shell: Option<ResMut<super::shell::state::ShellState>>,
        mut catalog: Option<ResMut<super::shell::state::ShellCatalogRes>>,
        vfs: Res<ActiveVfs>,
        mut sim: Option<ResMut<ActiveSim>>,
        mut pad_menu: ResMut<super::shell::ui::PadMenu>,
        mut shell_actions: ResMut<super::shell::ui::PendingShellActions>,
    ) {
        if let Some(sh) = shell.as_deref_mut() {
            let on_foot = sim
                .as_deref()
                .is_some_and(|s| s.session.player_control == ControlMode::OnFoot);
            let online = sim
                .as_deref()
                .is_some_and(|s| s.session.local_peer_id.is_some());
            if WASM_CHAT_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed)
                && online
                && !sh.open
                && !sh.ingame_chat_open
            {
                sh.mp_chat_channel = 0;
                sh.ingame_chat_open = true;
                sh.chat_input.clear();
                sh.dirty = true;
            }
            let typing = if sh.open {
                sh.focused_field.is_some()
            } else {
                sh.ingame_chat_open
            };
            WASM_TOUCH_STATE.store(
                u32::from(typing)
                    | u32::from(on_foot) << 1
                    | u32::from(online) << 2
                    | u32::from(sh.ingame_chat_open && !sh.open) << 3,
                std::sync::atomic::Ordering::Relaxed,
            );
            if WASM_OPEN_MENU_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed) {
                sh.open = true;
                sh.screen = super::shell::state::ShellScreen::Main;
                sh.dirty = true;
            }
            if WASM_ESCAPE_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed) {
                sh.escape_or_skip(sim.as_deref_mut());
            }
            match WASM_MENU_PAD.swap(0, std::sync::atomic::Ordering::Relaxed) {
                0 => {}
                n if sh.rebinding_pad.is_some() => {
                    let assign = super::shell::ui::ShellAction::OptionsAssignPad(n as u8 - 1);
                    shell_actions.actions.push(assign);
                }
                1 => pad_menu.press = true,
                2 => sh.handle_escape(),
                13 => pad_menu.step = Some(Vec2::NEG_Y),
                14 => pad_menu.step = Some(Vec2::Y),
                15 => pad_menu.step = Some(Vec2::NEG_X),
                16 => pad_menu.step = Some(Vec2::X),
                _ => {}
            }
            let file = SAVE_FILE.lock().expect("save file").take();
            if let (Some(file), Some(cat)) = (file, catalog.as_deref())
                && let Err(err) = crate::shell::import_save(sh, cat, sim.as_deref_mut(), &file)
            {
                error!("Save file not imported: {err}");
                sh.status_message = Some(err);
                sh.dirty = true;
            }
            if WASM_REFRESH_CATALOG_REQUEST.swap(false, std::sync::atomic::Ordering::Relaxed)
                && let Some(cat) = catalog.as_deref_mut()
            {
                let g = i82_sim::catalog::build_garage_catalog(vfs.provider.as_ref(), None);
                let a = i82_sim::catalog::scan_arenas(vfs.provider.as_ref());
                let c = i82_sim::catalog::scan_unreferenced_audio_clips(vfs.provider.as_ref());
                if !g.vehicles.is_empty() {
                    cat.garage = g;
                }
                if !a.is_empty() {
                    cat.arenas = a;
                }
                if !c.is_empty() {
                    cat.lost_audio_clips = c;
                }
                cat.loaded = true;
                sh.status_message = Some(format!(
                    "Local folder mounted ({} arenas, {} vehicles)",
                    cat.arenas.len(),
                    cat.garage.vehicles.len()
                ));
                sh.dirty = true;
            }
            WASM_SHELL_MENU_OPEN.store(sh.open, std::sync::atomic::Ordering::Relaxed);
            let mut map = PAD_MAP.lock().expect("pad map");
            if map[..] != sh.pad_map.buttons()[..] {
                *map = sh.pad_map.buttons().to_vec();
            }
        }
    }

    pub(super) fn set_audio_state_json(json: String) {
        if let Some(lock) = WASM_AUDIO_STATE_JSON.get() {
            *lock.lock().unwrap() = json;
        }
    }

    pub(super) fn queue_audio_event_json(json: String) {
        if let Some(q) = WASM_AUDIO_EVENTS.get() {
            q.lock().unwrap().push(json);
        }
    }

    type AssetQueue = Arc<Mutex<Vec<(String, Vec<u8>)>>>;

    #[derive(Resource)]
    struct WasmAssetLoader {
        base_url: String,
        level: String,
        queue: AssetQueue,
        in_flight: Arc<Mutex<usize>>,
        pending_fetches: Arc<Mutex<std::collections::VecDeque<String>>>,
        requested: HashSet<String>,
        stage: WasmLoadStage,
        pending_vehicle: Option<String>,
        pending_custom_vdf: Option<String>,
        pending_remote_vdfs: HashMap<u32, super::PendingRemoteVdf>,
        custom_vdf_peers: HashSet<u32>,
        peer_conn_gens: HashMap<u32, u64>,
        pending_mp: super::PendingMpWelcomeBuffer,
        pending_auto_respawn: Option<bool>,
        pending_profanity_vo: Option<bool>,
        pending_bail_out_dive: Option<bool>,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum WasmLoadStage {
        FetchingMsa,
        FetchingDependencies,
        Ready,
    }

    fn query_param(name: &str) -> Option<String> {
        let window = web_sys::window()?;
        let search = window.location().search().ok()?;
        let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
        params.get(name).filter(|s| !s.trim().is_empty())
    }

    fn origin_base_url() -> String {
        if let Some(explicit) = query_param("assets") {
            return explicit.trim_end_matches('/').to_string();
        }
        web_sys::window()
            .and_then(|w| w.location().origin().ok())
            .unwrap_or_default()
    }

    const MAX_CONCURRENT_WASM_FETCHES: usize = 16;
    const MAX_FETCH_TRIES: u8 = 4;
    /// Failed attempts per file. A file that reached the limit is asked for again on the next launch.
    static WASM_FETCH_TRIES: Mutex<std::collections::BTreeMap<String, u8>> =
        Mutex::new(std::collections::BTreeMap::new());

    pub(crate) fn failed_downloads() -> usize {
        let tries = WASM_FETCH_TRIES.lock().unwrap();
        tries.values().filter(|&&n| n >= MAX_FETCH_TRIES).count()
    }

    fn pump_pending_fetches_shared(
        base_url: String,
        queue: AssetQueue,
        in_flight: Arc<Mutex<usize>>,
        pending_fetches: Arc<Mutex<std::collections::VecDeque<String>>>,
    ) {
        loop {
            let key = {
                let mut count = in_flight.lock().unwrap();
                if *count >= MAX_CONCURRENT_WASM_FETCHES {
                    break;
                }
                let Some(next) = pending_fetches.lock().unwrap().pop_front() else {
                    break;
                };
                *count += 1;
                next
            };
            let url = format!("{base_url}/assets/file/{key}");
            let base_next = base_url.clone();
            let queue_next = queue.clone();
            let in_flight_next = in_flight.clone();
            let pending_next = pending_fetches.clone();
            ehttp::fetch(ehttp::Request::get(url), move |resp| {
                match resp {
                    Ok(r) if r.ok => {
                        WASM_FETCH_TRIES.lock().unwrap().remove(&key);
                        queue_next.lock().unwrap().push((key, r.bytes));
                    }
                    // The server answered: this file does not exist.
                    Ok(r) if (400..500).contains(&r.status) && r.status != 429 => {}
                    _ => {
                        let mut tries = WASM_FETCH_TRIES.lock().unwrap();
                        let count = tries.entry(key.clone()).or_insert(0);
                        *count += 1;
                        if *count < MAX_FETCH_TRIES {
                            pending_next.lock().unwrap().push_back(key);
                        } else {
                            warn!("Download failed {count} times: {key}");
                        }
                    }
                }
                {
                    let mut count = in_flight_next.lock().unwrap();
                    *count = count.saturating_sub(1);
                }
                pump_pending_fetches_shared(base_next, queue_next, in_flight_next, pending_next);
            });
        }
    }

    fn pump_pending_fetches(loader: &WasmAssetLoader) {
        pump_pending_fetches_shared(
            loader.base_url.clone(),
            loader.queue.clone(),
            loader.in_flight.clone(),
            loader.pending_fetches.clone(),
        );
    }

    fn enqueue_fetch(loader: &mut WasmAssetLoader, file_name: &str) {
        let key = file_name.trim().to_ascii_lowercase();
        // B2: allow `.aim` navmesh fetches in the browser so all 9 arenas with `.aim` meshes navigate properly.
        // Wave 197: skip `.wav`/`.ogg` in WASM overlay prefetch because Bevy AudioPlugin is disabled on
        // wasm32 and `web/app.js` streams audio lazily on demand via `/assets/file/<wav>` (saves 160+
        // boot HTTP requests and tens of MB of unused WASM heap RAM).
        if key.is_empty()
            || key == "user.vdf"
            || key == "none"
            || key.ends_with(".wav")
            || key.ends_with(".ogg")
            || super::is_synthetic_runtime_vdf(&key)
            || super::is_unshipped_retail_asset(&key)
            // Comes from the room, not from the game files.
            || crate::shell::paint::is_shared_name(&key)
            || !loader.requested.insert(key.clone())
        {
            return;
        }
        // Serve overlay files (custom mods, Lost Features Vault m07a/lost_orph*.stf) locally
        // so their .sbx/.tga/.bmp dependency walk runs without firing bogus HTTP 404s.
        if let Some(overlay) = WASM_OVERLAY.get()
            && let Ok(bytes) = overlay.read_bytes(&key)
        {
            loader.queue.lock().unwrap().push((key, bytes));
            return;
        }
        loader.pending_fetches.lock().unwrap().push_back(key);
        pump_pending_fetches(loader);
    }

    /// Enqueues a stock `.vdf` and its `.cdf` / `.sbx` / wheel / paint dependencies when absent,
    /// returning `true` once both the `.vdf` and `.cdf` are already present in `vfs`.
    fn enqueue_stock_vdf_deps(
        loader: &mut WasmAssetLoader,
        vfs: &dyn i82_vfs::VfsProvider,
        vdf_name: &str,
    ) -> bool {
        let norm = vdf_name.trim().to_ascii_lowercase();
        if norm.is_empty() || super::is_synthetic_runtime_vdf(&norm) {
            return false;
        }
        let Ok(vbytes) = vfs.read_bytes(&norm) else {
            enqueue_fetch(loader, &norm);
            return false;
        };
        let Ok(parsed) = parse_vdf(&decode_i82_text(&vbytes)) else {
            return false;
        };
        let variant_low = parsed.variant_name.to_ascii_lowercase();
        if variant_low.contains("cut bike") || variant_low.contains("cut motorcycle") {
            for asset in ["ccelpasn.sbx", "comp2.tga", "wm41_s01.tga", "tirerub.bmp"] {
                if !vfs.exists(asset) {
                    enqueue_fetch(loader, asset);
                }
            }
        }
        if let Some(p) = &parsed.paint
            && !vfs.exists(p)
        {
            enqueue_fetch(loader, p);
        }
        let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
            parsed.chassis.to_ascii_lowercase()
        } else {
            format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
        };
        let Ok(cbytes) = vfs.read_bytes(&cdf) else {
            enqueue_fetch(loader, &cdf);
            return false;
        };
        if let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes)) {
            for g in &cdef.entity.geometry_files {
                let sbx = g.to_ascii_lowercase().replace(".six", ".sbx");
                if !vfs.exists(&sbx) {
                    enqueue_fetch(loader, &sbx);
                }
            }
            for w in &cdef.chassis.wheels {
                let sbx = w.to_ascii_lowercase().replace(".six", ".sbx");
                if !vfs.exists(&sbx) {
                    enqueue_fetch(loader, &sbx);
                }
            }
            if let Some(p) = &cdef.chassis.stock_paint
                && !vfs.exists(&p.file)
            {
                enqueue_fetch(loader, &p.file);
            }
        }
        true
    }

    fn enqueue_level_radar(
        loader: &mut WasmAssetLoader,
        overlay: Option<&MemoryOverlayProvider>,
        level: &str,
    ) {
        let stem = level
            .trim_end_matches(".msa")
            .trim_end_matches(".MSA")
            .to_ascii_lowercase();
        let mut fetch_if_missing = |name: String| {
            if overlay.is_some_and(|ov| ov.exists(&name)) {
                return;
            }
            enqueue_fetch(loader, &name);
        };
        fetch_if_missing(format!("{stem}.map"));
        fetch_if_missing(format!("{stem}.tga"));
        // Note: `.aim` navmeshes are fetched from `msa.ai_mesh` during `FetchingMsa`
        // (1:1 match across all 17 retail navmesh arenas and custom maps declaring `AI_Mesh`),
        // avoiding spurious 404s on the 17 arenas without an `.aim` file.
        if stem.starts_with("a0") || stem.starts_with('t') {
            fetch_if_missing(format!("{stem}.slc"));
            fetch_if_missing(format!("{stem}.obx"));
        }
        if matches!(stem.as_str(), "t01" | "t03" | "t06" | "t07" | "t16" | "t23") {
            fetch_if_missing(format!("{stem}.vol"));
        }
    }

    // No server has an `m07a.msa`: the client builds the arena from these m07 files.
    const M07A_SOURCES: [&str; 3] = ["m07.msa", "m07.map", "m07.tga"];

    fn enqueue_m07a_sources(loader: &mut WasmAssetLoader) {
        for file in M07A_SOURCES {
            enqueue_fetch(loader, file);
        }
    }

    fn wasm_start_level_fetch(mut loader: ResMut<WasmAssetLoader>) {
        if loader.stage == WasmLoadStage::FetchingMsa {
            let msa_name = if loader.level.to_ascii_lowercase().ends_with(".msa") {
                loader.level.clone()
            } else {
                format!("{}.msa", loader.level)
            };
            let level_copy = loader.level.clone();
            let startup_vdf = loader.pending_vehicle.clone();
            if level_copy.eq_ignore_ascii_case("m07a") {
                enqueue_m07a_sources(&mut loader);
            } else {
                enqueue_fetch(&mut loader, &msa_name);
                enqueue_level_radar(&mut loader, None, &level_copy);
            }
            if let Some(vdf) = startup_vdf {
                enqueue_fetch(&mut loader, &vdf);
            }
        }
        for starter in [
            "terr_sq.def",
            "ldm_sq.def",
            "sfcaudio.def",
            "entaudio.def",
            "carlist.def",
            "simtext.txt",
            "master.vol",
            "DLevel.cfg",
            "ais.cfg",
            "ais00.cfg",
            "ais01.cfg",
            "ais02.cfg",
            "ais03.cfg",
            "ais04.cfg",
            "ais05.cfg",
            "ais06.cfg",
            "mhakarpo.sbx",
            "fptaurus.sbx",
            "l_vshtta.sbx",
            "r_vshtta.sbx",
            "tua_arm1.bmp",
            "gun_v_pit.bmp",
            "gun_v_pit.tga",
            "a_magma.sbx",
            "mfcannon.sbx",
            "lfhlaser.tga",
            "lars_wav.tga",
            "tfx_chip.tga",
            "tfx_havik.tga",
            "lightning.tga",
            "electric.tga",
            "textbg.tga",
            "textbg2.tga",
            "havik_fx.tga",
            "litstock.vdf",
            "camstock.vdf",
            "panstock.vdf",
            "copstock.vdf",
            "a_cptflb.sbx",
            "a_cptflr.sbx",
            "a_potato.sbx",
            "xplna01.tga",
            "xplna02.tga",
            "xplna03.tga",
            "xplna04.tga",
            "xplna05.tga",
            "xplna06.tga",
            "xplna07.tga",
            "xplna08.tga",
            "a_sph1.tga",
            "a_sph2.tga",
            "mfmachgn.sbx",
            "mfrocket.sbx",
            "muzzle.tga",
            "muzzle1.tga",
            "mdmine.sbx",
            "mrlfirit.sbx",
            "missile1.sbx",
            "mmortar1.sbx",
            "a_can1.sbx",
            "whl_side.tga",
            "whl_edge.bmp",
            "dplights.bmp",
            "dp_wosth.bmp",
            "anim-gmortar.sbx",
            "mbullet3.sbx",
            "mstreak3.bmp",
            "pfx_flam.tga",
            "pfx_flame.tga",
            "grdfir01.bmp",
            "grdfir02.bmp",
            "grdfir03.bmp",
            "grdfir04.bmp",
            "grdfir05.bmp",
            "grdfir06.bmp",
            "grdfir07.bmp",
            "grdfir08.bmp",
            "grdfir09.bmp",
            "grdfir10.bmp",
            "grdfir11.bmp",
            "grdfir12.bmp",
            "grdfir13.bmp",
            "grdfir14.bmp",
            "grdfir15.bmp",
            "grdfir16.bmp",
            "pfx_oilfire.tga",
            "pfx_smk2.tga",
            "pfx_tsmk.tga",
            "pfx_dust.tga",
            "pfx_case.tga",
            "skid1.tga",
            "tfx_oil.tga",
            "tfx_dirt.tga",
            "tfx_ldrt.tga",
            "tfx_gras.tga",
            "pfx_leaf.tga",
            "tfx_snow.tga",
            "tfx_watr.tga",
            "tfx_spry.tga",
            "pfx_drop.tga",
            "wfx_wake.tga",
            "tfx_mgma.tga",
            "tfx_havk.tga",
            "wmisfire.wav",
            "ckalarm1.wav",
            "eexodama.wav",
            "wmcan.wav",
            "gearwalk.wav",
            "shockwav.tga",
            "tfx_lasr.tga",
            "tfx_lars.tga",
            "tfx_irm.tga",
            "tfx_radm.tga",
            "chipgas.tga",
            "pfx_firx.tga",
            "wfx_rain.tga",
            "pfx_rain.tga",
            "pfx_snow.tga",
            "wfx_burn.tga",
            "pfx_acid.tga",
            "litebeam.tga",
            "hg44sa1.bmp",
            "font.tga",
            "font.met",
            "lfhbrake.tga",
            "lfhtail.tga",
            "lfhhead.tga",
            "lffred.tga",
            "lffwhite.tga",
            "shadowmp.tga",
            "ra22_a22.bmp",
            "a_ptcone.sbx",
            "a_pltfcn.bmp",
            "mflare1.sbx",
            "pfx_flare.tga",
            "a_chaf1.tga",
            "paintdmg.tga",
            "splat1.tga",
            "vp_wndsh.tga",
            "pfx_acid.tga",
            "pfx_boil.tga",
            "trails.tga",
            "tfx_chip.bmp",
            "tfx_havk.bmp",
            "tfx_mgma.bmp",
            "ccelpasn.sbx",
            "comp2.tga",
            "wm41_s01.tga",
            "tirerub.bmp",
            "targshld.tga",
            "taurus.sbx",
            "skye.sbx",
            "dickie.sbx",
            "sheriff.sbx",
            "no_map.tga",
            "userblip.tga",
            "reticle.tga",
            "lockgraf.tga",
            "target_t.tga",
            "t_rect3.tga",
            "t_arrow.tga",
            "life_bar.bmp",
            "zlogtmtr.tga",
            "zr8dt001.tga",
            "zr8dt002.tga",
            "wpselect.tga",
            "chckm_on.tga",
            "chckmoff.tga",
            "wpnicon1.bmp",
            "wpnicon2.bmp",
            "shldicon.bmp",
            "zsoctwea.bmp",
            "zlogtfn0.tga",
            "zlogtfn1.tga",
            "zlogtfn2.tga",
            "zlogtfn3.tga",
            "zlogtfn4.tga",
            "zlogtfn5.tga",
            "zlogtfn6.tga",
            "zlogtfn7.tga",
            "zlogtfn8.tga",
            "zlogtfn9.tga",
            "trout.tga",
            "pvpgdngn.bmp",
            "pvpgdtrs.bmp",
            "pvpgdsps.bmp",
            "pvpgdbrk.bmp",
            "pvpgafir.bmp",
            "pvpgacid.bmp",
            "pvpgheat.bmp",
            "pvpgrdr.bmp",
            // B1 (PARITY_AUDIT_WAVE37.md P0): prefetch ALL 42 shipped retail `.wdf` definitions so
            // every weapon, turret, bumper, cutter, dropper, karpoon, shield, and special works in browser!
            "garmor.wdf",
            "gbumper.wdf",
            "gcarbide.wdf",
            "gccannon.wdf",
            "gccannot.wdf",
            "gchipkpo.wdf",
            "gdfire.wdf",
            "gdmine.wdf",
            "gdoil.wdf",
            "gdpspray.wdf",
            "gflthro.wdf",
            "gflthrot.wdf",
            "ghakarpo.wdf",
            "glaser.wdf",
            "glasert.wdf",
            "gmakarpo.wdf",
            "gmheavy1.wdf",
            "gmheavyt.wdf",
            "gmlight1.wdf",
            "gmlightt.wdf",
            "gmortar.wdf",
            "grlfirit.wdf",
            "grlfirtt.wdf",
            "grlirmis.wdf",
            "grradmis.wdf",
            "gsheatms.wdf",
            "gshenrgy.wdf",
            "gshflame.wdf",
            "gshlctro.wdf",
            "gshpress.wdf",
            "gshradrm.wdf",
            "gspchaf1.wdf",
            "gspchaf2.wdf",
            "gspfire1.wdf",
            "gspfire2.wdf",
            "gspflar1.wdf",
            "gspflar2.wdf",
            "gspno2_1.wdf",
            "gspno2_2.wdf",
            "gspsccl1.wdf",
            "gspsccl2.wdf",
            "guplink.wdf",
            "engxohig.wav",
            "eimarx.wav",
            "eufo.wav",
            "elg5star.wav",
            "shield.wav",
            "tconskid.wav",
            "tmetskid.wav",
            "tconroll.wav",
            "tdirroll.wav",
            "bdoor49o.wav",
            "bdoor49c.wav",
            "bswitchn.wav",
            "btowfall.wav",
            "ckradar0.wav",
            "carroll.wav",
            "wkarhit.wav",
            "wkarhav2.wav",
            "chiphiss.wav",
            "wpaispla.wav",
            "wlarfira.wav",
            "wlarfirb.wav",
            "wlarfirc.wav",
            "tsanroll.wav",
            "tmetroll.wav",
            "tmudroll.wav",
            "twatroll.wav",
            "tsnoroll.wav",
            "ticeroll.wav",
            "wlmgun.wav",
            "wrockfire.wav",
            "wmisfire.wav",
            "wflamthr.wav",
            "wcutlase.wav",
            "wmortarx.wav",
            "wcanfire.wav",
            "wrockfire.wav",
            "wmacfire.wav",
            "wlarfira.wav",
            "wcarbcut.wav",
            "wsmodrop.wav",
            "wmgr1.wav",
            "tmetskid.wav",
            "tsanslid.wav",
            "tdirslid.wav",
            "tmudslid.wav",
            "twatslid.wav",
            "tsnoslid.wav",
            "ticeslid.wav",
            "tconskid.wav",
            "pconwalk.wav",
            "pdirwalk.wav",
            "psanwalk.wav",
            "pmudwalk.wav",
            "pwatwalk.wav",
            "psnowalk.wav",
            "wminedrp.wav",
            "wkarfire.wav",
            "xplosion.wav",
            "cardeath.wav",
            "vcrashlt.wav",
            "tconimpa.wav",
            "rockhit.wav",
            "tmudimpa.wav",
            "tsanimpa.wav",
            "tsnoimpa.wav",
            "bhawkcry.wav",
            "bplaneov.wav",
            "envrain2.wav",
            "wind.wav",
            "bthunder.wav",
            "phitvehi.wav",
            "regen.wav",
            "wgrdbnc.wav",
            "bnitro.wav",
            "succler.wav",
            "exting.wav",
            "mortar.wav",
            "wpaidrop.wav",
            "h45chxxx.wav",
            "vhorn4xx.wav",
            "pintocar.wav",
            "poutocar.wav",
            "wpselect.wav",
            "regen.wav",
            "clockon2.wav",
            "clockon3.wav",
            "alrmshld.wav",
            "gearwalk.wav",
            "pfx_wtrail.tga",
            "pfxpaint.tga",
            "twatroll.wav",
            "twatslid.wav",
            "twatimpa.wav",
            "vfirblaz.wav",
            "eexonost.wav",
            "cough.wav",
            "structo.wav",
            "whacfire.wav",
            "esmarx.wav",
            "btover.wav",
            "bswitchn.wav",
            "sirenon.wav",
            "sirenoff.wav",
            "siren.wav",
            "fit0.wav",
            "fit1.wav",
            "fit2.wav",
            "notfit.wav",
            "listclick.wav",
            "ricochet.wav",
            "phitvehi.wav",
            "magping.wav",
            "wfiredrp.wav",
            "btclick.wav",
            "wpnclick.wav",
            "bglasslg.wav",
            "bglassmd.wav",
            "bgantatt.wav",
            "bcactusx.wav",
            "btoysdes.wav",
            "bchainlk.wav",
        ] {
            enqueue_fetch(&mut loader, starter);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn wasm_poll_assets(
        mut loader: ResMut<WasmAssetLoader>,
        vfs: Res<ActiveVfs>,
        mut pending: ResMut<PendingSceneReload>,
        mut render_cfg: ResMut<I82RenderConfig>,
        mut mirror: ResMut<RearViewMirrorEnabled>,
        mut lens_flare: Option<ResMut<LensFlareOverlayState>>,
        mut hud_opts: Option<ResMut<i82_ui::HudDisplayOptions>>,
        mut sun_q: Query<&mut DirectionalLight>,
        mut audio_bank: Option<ResMut<I82AudioBank>>,
        mut active_sim: Option<ResMut<ActiveSim>>,
        mut shell_state: Option<ResMut<crate::shell::state::ShellState>>,
    ) {
        // Process arena switches / rematches BEFORE draining bridge commands so same-tick
        // Welcome.broken_props defer cleanly into the newly loading arena instead of hitting
        // the old arena and getting lost on respawn.
        if let Some(lock) = WASM_NEXT_LEVEL.get()
            && let Some(new_level) = lock.lock().unwrap().take()
        {
            loader.level = new_level.clone();
            loader.pending_mp.on_arena_switch();
            // R3: always walk FetchingMsa -> FetchingDependencies even when .msa is already in overlay
            // (so dropped/room custom maps still fetch referenced stock .stf/.sbx/.tga/sky/terrain!).
            loader.stage = WasmLoadStage::FetchingMsa;
            let gone = std::mem::take(&mut *WASM_FETCH_TRIES.lock().unwrap());
            for (name, tries) in gone {
                if tries >= MAX_FETCH_TRIES {
                    loader.requested.remove(&name);
                }
            }
            let msa_name = if new_level.to_ascii_lowercase().ends_with(".msa") {
                new_level.clone()
            } else {
                format!("{new_level}.msa")
            };
            if new_level.eq_ignore_ascii_case("m07a") {
                super::register_lost_features_static_overlays(&vfs.overlay);
                if let Some(ov) = WASM_OVERLAY.get() {
                    super::register_lost_features_static_overlays(ov);
                }
                if !vfs.overlay.exists("m07a.msa") {
                    enqueue_m07a_sources(&mut loader);
                }
            } else {
                enqueue_level_radar(&mut loader, Some(&vfs.overlay), &new_level);
                if !vfs.overlay.exists(&msa_name) {
                    enqueue_fetch(&mut loader, &msa_name);
                }
            }
            if let Some(ref vdf_name) = pending.next_vehicle_vdf {
                enqueue_fetch(&mut loader, vdf_name);
            }
            if let Some(ref custom_vdf) = pending.next_custom_vdf
                && let Ok(parsed) = parse_vdf(custom_vdf)
            {
                let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    parsed.chassis
                } else {
                    format!("{}.cdf", parsed.chassis)
                };
                enqueue_fetch(&mut loader, &cdf);
                if let Some(p) = parsed.paint {
                    enqueue_fetch(&mut loader, &p);
                }
            }
        }

        let sim_ready = loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && active_sim.is_some();
        if sim_ready
            && let Some(auto_respawn) = loader.pending_auto_respawn.take()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            sim.session.mp_auto_respawn = auto_respawn;
        }
        if sim_ready
            && let Some(profanity) = loader.pending_profanity_vo.take()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            sim.session.profanity_vo = profanity;
        }
        if sim_ready
            && let Some(dive) = loader.pending_bail_out_dive.take()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            sim.session.bail_out_dive = dive;
        }
        if sim_ready
            && !loader.pending_mp.is_empty()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let loader_mut = &mut *loader;
            let missing_vdfs = loader_mut.pending_mp.flush_into(
                sim,
                vfs.provider.as_ref(),
                &loader_mut.pending_remote_vdfs,
                &loader_mut.custom_vdf_peers,
            );
            for (pid, vdf_name) in missing_vdfs {
                let conn_gen = loader_mut.peer_conn_gens.get(&pid).copied().unwrap_or(0);
                let sim_gen = sim.session.remote_peer_generation(pid);
                loader_mut.pending_remote_vdfs.insert(
                    pid,
                    super::PendingRemoteVdf {
                        payload: vdf_name,
                        is_custom: false,
                        conn_gen,
                        sim_gen,
                    },
                );
            }
        }

        if let Some(q_lock) = WASM_BRIDGE_QUEUE.get() {
            let cmds: Vec<WasmBridgeCmd> = std::mem::take(&mut *q_lock.lock().unwrap());
            for c in cmds {
                let sim_is_ready = loader.stage == WasmLoadStage::Ready
                    && pending.next_level.is_none()
                    && active_sim.is_some();
                match c {
                    WasmBridgeCmd::SetMode(m) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            if sim.session.mode_runtime.mode != m {
                                let from_mode = sim.session.mode_runtime.mode;
                                let was_mission = sim.session.mission_runtime.is_some();
                                let level = sim.session.world.level_name.clone();
                                let in_mp = sim.session.local_peer_id.is_some();
                                sim.session.set_game_mode(m);
                                if super::mode_switch_requires_mission_reload(
                                    &level,
                                    was_mission,
                                    from_mode,
                                    m,
                                    in_mp,
                                ) {
                                    pending.next_level = Some(level);
                                }
                            }
                        } else {
                            loader.pending_mp.mode = Some(m);
                        }
                    }
                    WasmBridgeCmd::SetVehicle(vdf) => {
                        let norm = vdf.trim().to_ascii_lowercase();
                        loader.pending_custom_vdf = None;
                        let deps_ready =
                            enqueue_stock_vdf_deps(&mut loader, vfs.provider.as_ref(), &norm);
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_vehicle_vdf = Some(norm.clone());
                            sim.persisted_custom_vdf = None;
                        }
                        let ready_now = loader.stage == WasmLoadStage::Ready
                            && pending.next_level.is_none()
                            && *loader.in_flight.lock().unwrap() == 0
                            && deps_ready;
                        if ready_now && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.catalog = i82_sim::weapons::WeaponCatalog::load_from_vfs(
                                vfs.provider.as_ref(),
                            );
                            sim.session.set_player_vehicle(&norm, vfs.provider.as_ref());
                        } else {
                            loader.pending_vehicle = Some(norm);
                        }
                    }
                    WasmBridgeCmd::ApplyCustomVdf(vdf_text) => {
                        loader.pending_vehicle = None;
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_vehicle_vdf = None;
                            sim.persisted_custom_vdf = Some(vdf_text.clone());
                        }
                        if let Ok(parsed) = parse_vdf(&vdf_text) {
                            let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                                parsed.chassis.to_ascii_lowercase()
                            } else {
                                format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                            };
                            let mut waiting_for_assets = false;
                            let variant_low = parsed.variant_name.to_ascii_lowercase();
                            if variant_low.contains("cut bike")
                                || variant_low.contains("cut motorcycle")
                            {
                                for asset in
                                    ["ccelpasn.sbx", "comp2.tga", "wm41_s01.tga", "tirerub.bmp"]
                                {
                                    if !vfs.provider.exists(asset) {
                                        enqueue_fetch(&mut loader, asset);
                                        waiting_for_assets = true;
                                    }
                                }
                            }
                            if !vfs.provider.exists(&cdf) {
                                enqueue_fetch(&mut loader, &cdf);
                                waiting_for_assets = true;
                            } else if let Ok(cbytes) = vfs.provider.read_bytes(&cdf)
                                && let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes))
                            {
                                for g in &cdef.entity.geometry_files {
                                    let sbx = g.to_ascii_lowercase().replace(".six", ".sbx");
                                    if !vfs.provider.exists(&sbx) {
                                        enqueue_fetch(&mut loader, &sbx);
                                        waiting_for_assets = true;
                                    }
                                }
                            }
                            if let Some(p) = &parsed.paint
                                && !paint_override_ready_in_vfs(Some(p), vfs.provider.as_ref())
                            {
                                enqueue_fetch(&mut loader, p);
                                waiting_for_assets = true;
                            }
                            let applied = sim_is_ready
                                && !waiting_for_assets
                                && *loader.in_flight.lock().unwrap() == 0
                                && loader.pending_fetches.lock().unwrap().is_empty()
                                && active_sim.as_deref_mut().is_some_and(|sim| {
                                    sim.session.catalog =
                                        i82_sim::weapons::WeaponCatalog::load_from_vfs(
                                            vfs.provider.as_ref(),
                                        );
                                    sim.persisted_custom_vdf = Some(vdf_text.clone());
                                    sim.session
                                        .set_player_custom_vdf(&vdf_text, vfs.provider.as_ref())
                                });
                            if !applied {
                                loader.pending_custom_vdf = Some(vdf_text);
                            }
                        }
                    }
                    WasmBridgeCmd::InvalidateOverlayAsset(name) => {
                        // M5: clear fetch/audio caches on re-dropped mod files and refresh WDF catalog
                        let key = name.trim().to_ascii_lowercase();
                        loader.requested.remove(&key);
                        if let Some(bank) = audio_bank.as_deref_mut() {
                            bank.clear_missing();
                        }
                        if key.ends_with(".wdf")
                            && let Some(sim) = active_sim.as_deref_mut()
                        {
                            sim.session.catalog = i82_sim::weapons::WeaponCatalog::load_from_vfs(
                                vfs.provider.as_ref(),
                            );
                        }
                    }
                    WasmBridgeCmd::SetMuted(muted) => {
                        if let Some(bank) = audio_bank.as_deref_mut() {
                            bank.muted = muted;
                        }
                    }
                    WasmBridgeCmd::SetKeybindings(json) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.keybindings.apply_json(&json);
                        }
                    }
                    WasmBridgeCmd::SetLostFeatures(enabled) => {
                        if let Some(bank) = audio_bank.as_deref_mut() {
                            bank.lost_features_audio = enabled;
                        }
                    }
                    WasmBridgeCmd::SetProfanityVo(enabled) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.profanity_vo = enabled;
                        } else {
                            loader.pending_profanity_vo = Some(enabled);
                        }
                    }
                    WasmBridgeCmd::SetBailOutDive(enabled) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.bail_out_dive = enabled;
                        } else {
                            loader.pending_bail_out_dive = Some(enabled);
                        }
                    }
                    WasmBridgeCmd::ApplyCheat(code) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            let _ = type_cheat(&mut sim.session, &code);
                        }
                    }
                    WasmBridgeCmd::EndMissionIncomplete => {
                        if let Some(sim) = active_sim.as_deref_mut()
                            && sim.session.end_mission_incomplete()
                        {
                            drain_immediate_mission_results(&mut sim.session);
                        }
                    }
                    WasmBridgeCmd::SetRearViewMirror(enabled) => mirror.0 = enabled,
                    WasmBridgeCmd::SetLensFlares(enabled) => {
                        if let Some(lf) = lens_flare.as_deref_mut() {
                            lf.enabled = enabled;
                        }
                    }
                    WasmBridgeCmd::SetCarShine(enabled) => {
                        render_cfg.car_shine = enabled;
                    }
                    WasmBridgeCmd::SetWaterReflections(enabled) => {
                        render_cfg.water_reflections = enabled;
                    }
                    WasmBridgeCmd::SetHudHelpers(enabled) => {
                        if let Some(opts) = hud_opts.as_deref_mut() {
                            opts.show_helper_banners = enabled;
                        }
                    }
                    WasmBridgeCmd::SetGraphicsOptions {
                        upscale_2x,
                        anisotropic,
                        lighting,
                        extended_fog,
                        raytraced_bake,
                        mesh_subdivision,
                        ultra_post_fx,
                        realism,
                    } => {
                        let needs_reload = render_cfg.texture_upscale_2x != upscale_2x
                            || render_cfg.anisotropic_filtering != anisotropic
                            || render_cfg.enhanced_lighting != lighting
                            || render_cfg.raytraced_bake != raytraced_bake
                            || render_cfg.mesh_subdivision != mesh_subdivision
                            || render_cfg.realism.needs_reload(realism);
                        render_cfg.realism = realism;
                        render_cfg.texture_upscale_2x = upscale_2x;
                        render_cfg.anisotropic_filtering = anisotropic;
                        render_cfg.enhanced_lighting = lighting;
                        render_cfg.authentic_1999_fog = !extended_fog;
                        render_cfg.raytraced_bake = raytraced_bake;
                        render_cfg.mesh_subdivision = mesh_subdivision;
                        render_cfg.ultra_post_fx = ultra_post_fx;
                        let _ = &mut sun_q;
                        if needs_reload && active_sim.is_some() && !loader.level.is_empty() {
                            pending.next_level = Some(loader.level.clone());
                        }
                    }
                    WasmBridgeCmd::SetParticleDetail(detail) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.world.particle_detail = detail.clamp(0.0, 1.0);
                        }
                    }
                    WasmBridgeCmd::SetAutoRespawn(enabled) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.mp_auto_respawn = enabled;
                        } else {
                            loader.pending_auto_respawn = Some(enabled);
                        }
                    }
                    WasmBridgeCmd::SetMpStatus(s) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.mp_status = s;
                        } else {
                            loader.pending_mp.mp_status = Some(s);
                        }
                    }
                    WasmBridgeCmd::SetLocalPeerId(pid) => {
                        if pid == 0 {
                            loader.pending_mp.on_leave_mp();
                            loader.pending_remote_vdfs.clear();
                            loader.custom_vdf_peers.clear();
                            loader.peer_conn_gens.clear();
                        }
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_local_peer_id(Some(pid));
                        } else {
                            loader.pending_mp.local_peer_id = Some(pid);
                        }
                    }
                    WasmBridgeCmd::SetLocalTeam(team) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            apply_local_team_and_relocate(&mut sim.session, team);
                        } else {
                            loader.pending_mp.local_team = Some(team);
                        }
                    }
                    WasmBridgeCmd::SetLocalPingMs(ms) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_local_ping_ms(ms);
                        }
                    }
                    WasmBridgeCmd::SetGamepadLook(x, y) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.gamepad_look = (x, y);
                        }
                    }
                    WasmBridgeCmd::SetGamepadInput(t, b, s, hb, fire, spec, analog_steer) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.gamepad_input = if t > 0.01
                                || b > 0.01
                                || s.abs() > 0.01
                                || hb
                                || fire
                                || spec
                                || analog_steer
                            {
                                Some((t, b, s, hb, fire, spec, analog_steer))
                            } else {
                                None
                            };
                        }
                    }
                    WasmBridgeCmd::TriggerAction(act) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.pending_actions.push(act);
                        }
                    }
                    WasmBridgeCmd::SetMatchOptions {
                        time_limit_min,
                        potato_timer_sec,
                    } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_time_limit_min = time_limit_min;
                            sim.persisted_potato_timer_sec = potato_timer_sec;
                            sim.session
                                .set_match_options(time_limit_min, potato_timer_sec);
                        } else {
                            loader.pending_mp.match_options =
                                Some((time_limit_min, potato_timer_sec));
                        }
                    }
                    WasmBridgeCmd::SetConditionLimit(limit) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_condition_limit = limit;
                            sim.session.set_condition_limit(limit);
                        } else {
                            loader.pending_mp.condition_limit = Some(limit);
                        }
                    }
                    WasmBridgeCmd::SetTeamCount(tc) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_team_count = tc;
                            if sim.session.mission_runtime.is_none() {
                                sim.session.set_team_count(tc);
                            }
                        } else {
                            loader.pending_mp.team_count = Some(tc);
                        }
                    }
                    WasmBridgeCmd::SetSoloAiConfig { bot_count, skill } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_ai_skill = skill;
                            sim.persisted_solo_bot_count = Some(bot_count);
                            sim.persisted_custom_ai_roster = None;
                            sim.session
                                .set_ai_skill(i82_sim::modes::AiSkill::from_u8(skill));
                            if sim.session.mission_runtime.is_none() {
                                sim.session
                                    .set_solo_bot_count(bot_count, vfs.provider.as_ref());
                            }
                        } else {
                            loader.pending_mp.solo_ai_config = Some((bot_count, skill));
                            loader.pending_mp.custom_ai_roster = None;
                        }
                    }
                    WasmBridgeCmd::SetCustomAiRoster(roster) => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_custom_ai_roster = Some(roster.clone());
                            sim.persisted_solo_bot_count = None;
                            if sim.session.mission_runtime.is_none() {
                                sim.session
                                    .set_custom_ai_roster(&roster, vfs.provider.as_ref());
                            }
                        } else {
                            loader.pending_mp.custom_ai_roster = Some(roster);
                            loader.pending_mp.solo_ai_config = None;
                        }
                    }
                    WasmBridgeCmd::SetDifficultyLevel(skill) => {
                        let clamped = skill.min(2);
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_ai_skill = clamped;
                            sim.session
                                .set_ai_skill(i82_sim::modes::AiSkill::from_u8(clamped));
                        } else {
                            loader.pending_mp.difficulty_level = Some(clamped);
                        }
                    }
                    WasmBridgeCmd::SetMpAiConfig {
                        bot_count,
                        difficulty,
                        is_host,
                    } => {
                        {
                            let loader_mut = &mut *loader;
                            super::prune_promoted_bot_retries(
                                bot_count,
                                is_host,
                                &mut loader_mut.pending_remote_vdfs,
                                &mut loader_mut.pending_mp.peers,
                            );
                        }
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_mp_ai_config(
                                bot_count,
                                difficulty,
                                is_host,
                                vfs.provider.as_ref(),
                            );
                        } else {
                            loader.pending_mp.mp_ai_config = Some((bot_count, difficulty, is_host));
                        }
                    }
                    WasmBridgeCmd::RemoteBotDamage {
                        target_id,
                        attacker_id,
                        amount,
                        weapon_class,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.apply_remote_bot_damage(
                                target_id,
                                attacker_id,
                                amount,
                                weapon_class.as_deref(),
                                false,
                            );
                        }
                    }
                    WasmBridgeCmd::UpsertPeer {
                        id,
                        name,
                        team,
                        vehicle,
                        paint,
                        pos,
                        rot,
                        vel,
                        destroyed,
                        on_foot,
                        ped_pos,
                        ped_yaw,
                        ped_vel,
                        ped_grounded,
                    } => {
                        let veh_norm = vehicle.trim().to_ascii_lowercase();
                        let stock_deps_ready = if !loader.custom_vdf_peers.contains(&id)
                            && !loader
                                .pending_remote_vdfs
                                .get(&id)
                                .is_some_and(|e| e.is_custom)
                        {
                            enqueue_stock_vdf_deps(&mut loader, vfs.provider.as_ref(), &veh_norm)
                        } else {
                            false
                        };
                        if let Some(p) = &paint {
                            enqueue_fetch(&mut loader, p);
                        }
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            let is_custom_guarded = loader.custom_vdf_peers.contains(&id)
                                || loader
                                    .pending_remote_vdfs
                                    .get(&id)
                                    .is_some_and(|e| e.is_custom);
                            let need_stock_spec = !veh_norm.is_empty()
                                && !super::is_synthetic_runtime_vdf(&veh_norm)
                                && !is_custom_guarded
                                && sim.session.vehicles.iter().find(|v| v.id == id).is_none_or(
                                    |v| !v.spec.vdf_file.eq_ignore_ascii_case(&veh_norm),
                                );
                            sim.session.remote_smoothing_enabled = true;
                            sim.session.upsert_remote_peer_state(
                                id,
                                name,
                                team,
                                vehicle,
                                paint,
                                pos,
                                rot,
                                vel,
                                destroyed,
                                on_foot,
                                ped_pos,
                                ped_yaw,
                                ped_vel,
                                ped_grounded,
                            );
                            // M8 + Wave 86B: load named stock .vdf spec for remote peers (including
                            // explicit custom-to-stock switches after ClearRemoteCustomVdf), retrying
                            // after async .vdf/.cdf/.sbx fetch if missing.
                            if need_stock_spec {
                                if stock_deps_ready
                                    && sim.session.try_apply_remote_vdf_by_name(
                                        id,
                                        &veh_norm,
                                        vfs.provider.as_ref(),
                                    )
                                {
                                    super::sync_remote_score_vehicle_name(&mut sim.session, id);
                                } else {
                                    let conn_gen =
                                        loader.peer_conn_gens.get(&id).copied().unwrap_or(0);
                                    let sim_gen = sim.session.remote_peer_generation(id);
                                    loader.pending_remote_vdfs.insert(
                                        id,
                                        super::PendingRemoteVdf {
                                            payload: veh_norm,
                                            is_custom: false,
                                            conn_gen,
                                            sim_gen,
                                        },
                                    );
                                }
                            }
                        } else {
                            // Wave 81B: defer peers/MP-bots arriving during startup or async arena switch
                            // so Guest's newly spawned arena immediately shows Host + peers + bots on Frame 1.
                            loader.pending_mp.peers.insert(
                                id,
                                super::PendingRemotePeer {
                                    id,
                                    name,
                                    team,
                                    vehicle,
                                    paint,
                                    pos,
                                    rot,
                                    vel,
                                    destroyed,
                                    on_foot,
                                    ped_pos,
                                    ped_yaw,
                                    ped_vel,
                                    ped_grounded,
                                },
                            );
                        }
                    }
                    WasmBridgeCmd::SetPeerVisuals {
                        id,
                        steer,
                        flags,
                        wheel_blown,
                        ped_anim,
                    } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_remote_vehicle_visuals(
                                id,
                                steer,
                                flags,
                                wheel_blown,
                                ped_anim,
                            );
                        } else {
                            loader
                                .pending_mp
                                .peer_visuals
                                .insert(id, (steer, flags, wheel_blown, ped_anim));
                        }
                    }
                    WasmBridgeCmd::SetPeerExtendedState {
                        id,
                        health,
                        armor,
                        max_armor,
                        max_internal,
                        engine_running,
                        turret_yaw,
                        ang_vel,
                        selected_weapon,
                    } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.apply_remote_peer_extended_state(
                                id,
                                health,
                                armor,
                                max_armor,
                                max_internal,
                                engine_running,
                                turret_yaw,
                                ang_vel,
                                selected_weapon,
                            );
                        }
                    }
                    WasmBridgeCmd::RemoteFire {
                        peer_id,
                        origin,
                        velocity,
                        damage,
                        splash,
                        sound,
                        weapon_class,
                        target_peer_id,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.spawn_remote_projectile(
                                peer_id,
                                origin,
                                velocity,
                                damage,
                                splash,
                                sound,
                                weapon_class.as_deref(),
                                target_peer_id,
                            );
                        }
                    }
                    WasmBridgeCmd::RemoteDamage {
                        from_peer_id,
                        amount,
                        weapon_class,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.apply_remote_damage(
                                from_peer_id,
                                amount,
                                weapon_class.as_deref(),
                            );
                        }
                    }
                    WasmBridgeCmd::RemoteKill {
                        victim_peer_id,
                        attacker_peer_id,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session
                                .record_remote_kill(victim_peer_id, attacker_peer_id);
                        }
                    }
                    WasmBridgeCmd::RemoteDecoy {
                        peer_id,
                        is_flare,
                        pos,
                        velocity,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session
                                .spawn_remote_decoy(peer_id, is_flare, pos, velocity);
                        }
                    }
                    WasmBridgeCmd::RemoteBreakProp { prop_id, velocity } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.hear_remote_prop_broken(prop_id, velocity, None);
                        } else {
                            // M3: defer broken_props received during async arena switch until new arena spawns
                            loader.pending_mp.broken_props.push((prop_id, velocity));
                        }
                    }
                    WasmBridgeCmd::RemoteHazard {
                        peer_id,
                        kind,
                        pos,
                        radius,
                        damage,
                        ttl_sec,
                    } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.spawn_remote_hazard_with_ttl(
                                peer_id, kind, pos, radius, damage, ttl_sec,
                            );
                        } else {
                            loader.pending_mp.hazards.push(super::PendingRemoteHazard {
                                peer_id,
                                kind,
                                pos,
                                radius,
                                damage,
                                ttl_sec,
                            });
                        }
                    }
                    WasmBridgeCmd::SetPeerConnGen { peer_id, conn_gen } => {
                        let loader_mut = &mut *loader;
                        super::advance_peer_conn_gen(
                            peer_id,
                            conn_gen,
                            &mut loader_mut.peer_conn_gens,
                            &mut loader_mut.pending_remote_vdfs,
                            &mut loader_mut.custom_vdf_peers,
                        );
                    }
                    WasmBridgeCmd::RemoteCustomVdf {
                        peer_id,
                        conn_gen,
                        vdf_text,
                    } => {
                        let accepted = {
                            let loader_mut = &mut *loader;
                            super::advance_peer_conn_gen(
                                peer_id,
                                conn_gen,
                                &mut loader_mut.peer_conn_gens,
                                &mut loader_mut.pending_remote_vdfs,
                                &mut loader_mut.custom_vdf_peers,
                            )
                        };
                        if !accepted {
                            continue;
                        }
                        loader.custom_vdf_peers.insert(peer_id);
                        let mut waiting_for_cdf = false;
                        if let Ok(parsed) = parse_vdf(&vdf_text) {
                            let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                                parsed.chassis.to_ascii_lowercase()
                            } else {
                                format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                            };
                            if !vfs.provider.exists(&cdf) {
                                enqueue_fetch(&mut loader, &cdf);
                                waiting_for_cdf = true;
                            } else if let Ok(cbytes) = vfs.provider.read_bytes(&cdf)
                                && let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes))
                            {
                                for g in &cdef.entity.geometry_files {
                                    let sbx = g.to_ascii_lowercase().replace(".six", ".sbx");
                                    if !vfs.provider.exists(&sbx) {
                                        enqueue_fetch(&mut loader, &sbx);
                                    }
                                }
                            }
                            if let Some(p) = &parsed.paint {
                                enqueue_fetch(&mut loader, p);
                            }
                        }
                        let applied = sim_is_ready
                            && !waiting_for_cdf
                            && active_sim.as_deref_mut().is_some_and(|sim| {
                                if sim.session.catalog.by_id.len() < 42 {
                                    sim.session.catalog =
                                        i82_sim::weapons::WeaponCatalog::load_from_vfs(
                                            vfs.provider.as_ref(),
                                        );
                                }
                                let ok = sim.session.set_remote_custom_vdf(
                                    peer_id,
                                    &vdf_text,
                                    vfs.provider.as_ref(),
                                );
                                if ok {
                                    super::sync_remote_score_vehicle_name(
                                        &mut sim.session,
                                        peer_id,
                                    );
                                }
                                ok
                            });
                        if applied {
                            loader.pending_remote_vdfs.remove(&peer_id);
                        } else {
                            // M8: hold pending custom VDF and retry once arena & CDF/assets arrive
                            let effective_gen = if conn_gen != 0 {
                                conn_gen
                            } else {
                                loader.peer_conn_gens.get(&peer_id).copied().unwrap_or(0)
                            };
                            let sim_gen = if sim_is_ready {
                                active_sim
                                    .as_deref()
                                    .and_then(|s| s.session.remote_peer_generation(peer_id))
                            } else {
                                None
                            };
                            loader.pending_remote_vdfs.insert(
                                peer_id,
                                super::PendingRemoteVdf {
                                    payload: vdf_text,
                                    is_custom: true,
                                    conn_gen: effective_gen,
                                    sim_gen,
                                },
                            );
                        }
                    }
                    WasmBridgeCmd::ClearRemoteCustomVdf { peer_id, conn_gen } => {
                        let accepted = {
                            let loader_mut = &mut *loader;
                            super::advance_peer_conn_gen(
                                peer_id,
                                conn_gen,
                                &mut loader_mut.peer_conn_gens,
                                &mut loader_mut.pending_remote_vdfs,
                                &mut loader_mut.custom_vdf_peers,
                            )
                        };
                        if !accepted {
                            continue;
                        }
                        loader.custom_vdf_peers.remove(&peer_id);
                        if loader
                            .pending_remote_vdfs
                            .get(&peer_id)
                            .is_some_and(|e| e.is_custom)
                        {
                            loader.pending_remote_vdfs.remove(&peer_id);
                        }
                    }
                    WasmBridgeCmd::RemoteModeSync {
                        team_scores,
                        trouts,
                        potato_carrier,
                        potato_timer,
                        match_over,
                        match_time,
                        scores,
                    } => {
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.apply_authoritative_mode_sync(
                                team_scores,
                                &trouts,
                                potato_carrier,
                                potato_timer,
                                match_over,
                                match_time,
                                &scores,
                            );
                        } else {
                            loader.pending_mp.mode_sync = Some(super::PendingModeSync {
                                team_scores,
                                trouts,
                                potato_carrier,
                                potato_timer,
                                match_over,
                                match_time,
                                scores,
                            });
                        }
                    }
                    WasmBridgeCmd::RemovePeer(id) => {
                        loader.pending_mp.remove_peer(id);
                        loader.pending_remote_vdfs.remove(&id);
                        loader.custom_vdf_peers.remove(&id);
                        if sim_is_ready && let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.remove_remote_vehicle(id);
                        }
                    }
                }
            }
        }

        if let Some(sim) = active_sim.as_deref()
            && let Some(res_lock) = WASM_MATCH_RESULT_JSON.get()
            && (sim.session.mode_runtime.match_over
                || ((sim.session.sim_time * 60.0) as u64).is_multiple_of(15))
        {
            *res_lock.lock().unwrap() = super::build_match_result_json(&sim.session);
        }

        if let Some(sim) = active_sim.as_deref()
            && let Some(pose_lock) = WASM_PLAYER_POSE_JSON.get()
        {
            let on_foot = sim.session.player_control == ControlMode::OnFoot;
            let ped = &sim.session.pedestrian;
            let (p, r, vel, destroyed, vdf, paint_str, steer, flags, wheel_blown) =
                if let Some(pidx) = sim.session.player_vehicle_index() {
                    let v = &sim.session.vehicles[pidx];
                    let f = v.wire_flags();
                    let mut wb: u8 = 0;
                    for (wi, &b) in v.wheel_blown.iter().enumerate() {
                        if b {
                            wb |= 1 << wi;
                        }
                    }
                    (
                        v.position,
                        v.rotation,
                        v.velocity,
                        v.destroyed,
                        v.spec.vdf_file.as_str(),
                        v.spec.paint_override.as_deref().unwrap_or(""),
                        v.steer_angle,
                        f,
                        wb,
                    )
                } else if let Some(v) = sim.session.vehicles.first() {
                    let f = v.wire_flags();
                    let mut wb: u8 = 0;
                    for (wi, &b) in v.wheel_blown.iter().enumerate() {
                        if b {
                            wb |= 1 << wi;
                        }
                    }
                    (
                        v.position,
                        v.rotation,
                        v.velocity,
                        v.destroyed,
                        v.spec.vdf_file.as_str(),
                        v.spec.paint_override.as_deref().unwrap_or(""),
                        v.steer_angle,
                        f,
                        wb,
                    )
                } else {
                    (
                        ped.position,
                        Quat::IDENTITY,
                        Vec3::ZERO,
                        false,
                        "litstock.vdf",
                        "",
                        0.0,
                        0,
                        0,
                    )
                };
            let ped_anim = if on_foot { ped.wire_anim() } else { 0 };
            let ext_v = sim
                .session
                .player_vehicle_index()
                .and_then(|i| sim.session.vehicles.get(i))
                .or_else(|| sim.session.vehicles.first());
            let (
                ext_health,
                ext_armor,
                ext_max_armor,
                ext_max_internal,
                ext_engine,
                ext_ang,
                ext_turret,
                ext_sel,
            ) = if let Some(v) = ext_v {
                let vidx = sim
                    .session
                    .vehicles
                    .iter()
                    .position(|c| c.id == v.id)
                    .unwrap_or(0);
                let ty = sim
                    .session
                    .vehicle_weapons
                    .get(vidx)
                    .and_then(|ws| ws.iter().find(|w| w.turreted).map(|w| w.turret_yaw))
                    .unwrap_or(0.0);
                (
                    v.internal,
                    v.armor,
                    v.spec.max_armor,
                    v.spec.max_internal,
                    v.engine_running,
                    v.angular_velocity,
                    ty,
                    sim.session.selected_weapon.min(255) as u8,
                )
            } else {
                (100.0, 0.0, 100.0, 100.0, false, Vec3::ZERO, 0.0, 0u8)
            };
            let bots_json = serde_json::to_string(&sim.session.mp_bot_poses())
                .unwrap_or_else(|_| "[]".to_string());
            let json = format!(
                "{{\"pos\":[{:.3},{:.3},{:.3}],\"rot\":[{:.4},{:.4},{:.4},{:.4}],\"vel\":[{:.3},{:.3},{:.3}],\"destroyed\":{},\"vehicle\":\"{}\",\"paint\":\"{}\",\"mode\":\"{}\",\"on_foot\":{},\"ped_pos\":[{:.3},{:.3},{:.3}],\"ped_yaw\":{:.4},\"ped_vel\":[{:.3},{:.3},{:.3}],\"ped_grounded\":{},\"steer\":{:.3},\"flags\":{},\"wheel_blown\":{},\"ped_anim\":{},\"health\":{:.2},\"armor\":{:.2},\"max_armor\":{:.2},\"max_internal\":{:.2},\"engine_running\":{},\"turret_yaw\":{:.4},\"ang_vel\":[{:.3},{:.3},{:.3}],\"selected_weapon\":{},\"bots\":{}}}",
                p.x,
                p.y,
                p.z,
                r.x,
                r.y,
                r.z,
                r.w,
                vel.x,
                vel.y,
                vel.z,
                destroyed,
                vdf,
                paint_str,
                sim.session.mode_runtime.mode.slug(),
                on_foot,
                ped.position.x,
                ped.position.y,
                ped.position.z,
                ped.yaw,
                ped.velocity.x,
                ped.velocity.y,
                ped.velocity.z,
                ped.grounded,
                steer,
                flags,
                wheel_blown,
                ped_anim,
                ext_health,
                ext_armor,
                ext_max_armor,
                ext_max_internal,
                ext_engine,
                ext_turret,
                ext_ang.x,
                ext_ang.y,
                ext_ang.z,
                ext_sel,
                bots_json
            );
            *pose_lock.lock().unwrap() = json;
        }

        let arrived: Vec<(String, Vec<u8>)> = {
            let mut q = loader.queue.lock().unwrap();
            std::mem::take(&mut *q)
        };
        let mut arrived_names: Vec<String> = Vec::new();
        let mut got_audio = false;
        for (name, bytes) in arrived {
            if name.ends_with(".wav") || name.ends_with(".ogg") {
                got_audio = true;
            }
            arrived_names.push(name.clone());
            vfs.overlay.insert(name, bytes);
        }
        if got_audio && let Some(bank) = audio_bank.as_deref_mut() {
            bank.clear_missing();
        }
        if !arrived_names.is_empty() {
            let mut more = Vec::new();
            for name in &arrived_names {
                if name.ends_with(".vdf")
                    && let Ok(bytes) = vfs.overlay.read_bytes(name)
                    && let Ok(vdf) = parse_vdf(&decode_i82_text(&bytes))
                {
                    let cdf = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                        vdf.chassis
                    } else {
                        format!("{}.cdf", vdf.chassis)
                    };
                    more.push(cdf);
                    if let Some(p) = vdf.paint {
                        more.push(p);
                    }
                } else if name.ends_with(".cdf")
                    && let Ok(bytes) = vfs.overlay.read_bytes(name)
                    && let Ok(cdf) = parse_cdf(&decode_i82_text(&bytes))
                {
                    for g in &cdf.entity.geometry_files {
                        more.push(g.to_ascii_lowercase().replace(".six", ".sbx"));
                    }
                    for w in &cdf.chassis.wheels {
                        more.push(w.to_ascii_lowercase().replace(".six", ".sbx"));
                    }
                    if let Some(p) = cdf.chassis.stock_paint {
                        more.push(p.file);
                    }
                    if let Some(snd) = cdf.chassis.engine_stock {
                        more.push(snd);
                    }
                } else if name.ends_with(".stf")
                    && let Ok(bytes) = vfs.overlay.read_bytes(name)
                    && let Ok(stf) = i82_formats::ascii::parse_stf(&decode_i82_text(&bytes))
                {
                    for geom in &stf.entity.geometry_files {
                        more.push(geom.to_ascii_lowercase().replace(".six", ".sbx"));
                    }
                } else if (name.ends_with(".mrm") || name.ends_with(".mr~"))
                    && let Ok(raw_bytes) = vfs.overlay.read_bytes(name)
                {
                    let mrm_bytes: Option<Vec<u8>> = if name.ends_with(".mr~") {
                        i82_vfs::lzb::decompress_lzb(&raw_bytes).ok()
                    } else {
                        Some(raw_bytes)
                    };
                    if let Some(bytes) = mrm_bytes
                        && let Ok(mrm) = MrmTerrain::parse(&bytes)
                    {
                        for tex in &mrm.textures {
                            more.push(tex.name.clone());
                        }
                    }
                } else if name.ends_with(".sbx")
                    && let Ok(bytes) = vfs.overlay.read_bytes(name)
                    && let Ok(model) = SbxModel::parse(&bytes)
                {
                    more.extend(model.referenced_textures());
                }
            }
            for dep in more {
                enqueue_fetch(&mut loader, &dep);
            }
        }

        // Wave 199: parse the arena `.msa` immediately on arrival (overlapping `.mrm`/`.stf`/sky
        // fetches with the starter pack instead of serializing behind all starter downloads).
        let msa_name_early = if loader.level.to_ascii_lowercase().ends_with(".msa") {
            loader.level.clone()
        } else {
            format!("{}.msa", loader.level)
        };
        if loader.stage == WasmLoadStage::FetchingMsa {
            super::prune_old_arena_bound_retries(&mut loader.pending_remote_vdfs);
            if msa_name_early.eq_ignore_ascii_case("m07a.msa")
                && !vfs.overlay.exists("m07a.msa")
                && M07A_SOURCES.iter().all(|f| vfs.overlay.exists(f))
            {
                let _ = super::synthesize_m07a_overlay_from_m07(vfs.overlay.as_ref(), &vfs.overlay);
                if let Some(ov) = WASM_OVERLAY.get() {
                    let _ = super::synthesize_m07a_overlay_from_m07(vfs.overlay.as_ref(), ov);
                }
            }
            if let Ok(bytes) = vfs.overlay.read_bytes(&msa_name_early)
                && let Ok(msa) = parse_msa(&decode_i82_text(&bytes))
            {
                // Wave 220: evict previous arenas' multi-MB `.mrm`/`.mr~` terrain buffers before
                // fetching the new arena's terrain to keep 32-bit WASM linear memory lean.
                vfs.overlay.evict_other_terrains(&msa.terrain_file);
                if let Some(ov) = WASM_OVERLAY.get() {
                    ov.evict_other_terrains(&msa.terrain_file);
                }
                enqueue_fetch(&mut loader, &msa.terrain_file);
                enqueue_fetch(&mut loader, &msa.sky.sky_texture);
                enqueue_fetch(&mut loader, &msa.sky.horizon_texture);
                if let Some(wt) = msa.water.texture.as_deref() {
                    enqueue_fetch(&mut loader, wt);
                }
                if !msa.world.reflection_map.is_empty() {
                    enqueue_fetch(&mut loader, &msa.world.reflection_map);
                }
                if !msa.world.underground_reflection_map.is_empty() {
                    enqueue_fetch(&mut loader, &msa.world.underground_reflection_map);
                }
                if let Some(aim) = msa.ai_mesh.as_deref() {
                    enqueue_fetch(&mut loader, aim);
                }
                for road in &msa.roads {
                    enqueue_fetch(&mut loader, &road.filename);
                }
                for obj in &msa.objects {
                    enqueue_fetch(&mut loader, &obj.file);
                    // Mission drivers can get out, and then need a body.
                    if let Some(driver) = obj.driver.as_deref() {
                        enqueue_fetch(&mut loader, driver);
                    }
                }
                if shell_state.as_deref().is_some_and(|s| s.lost_features)
                    && msa
                        .objects
                        .iter()
                        .any(|o| o.file.to_ascii_lowercase().contains("ctfba"))
                {
                    for sign in crate::base_signs::FILES {
                        enqueue_fetch(&mut loader, sign);
                    }
                }
                let stem_low = msa_name_early
                    .trim_end_matches(".msa")
                    .trim_end_matches(".MSA")
                    .to_ascii_lowercase();
                // The drivers of every arena, also those of the general `ais.cfg`.
                if stem_low.starts_with('m') {
                    for va in [
                        "vaL_X999.vdf",
                        "vaLal999.vdf",
                        "vaLer999.vdf",
                        "vaLle999.vdf",
                        "vaLom999.vdf",
                        "vaLon998.vdf",
                        "vaLon999.vdf",
                        "vaLup998.vdf",
                        "vaLup999.vdf",
                        "vaMAm998.vdf",
                        "vaM_J999.vdf",
                        "vaMeo999.vdf",
                        "vaMna999.vdf",
                        "vaMno999.vdf",
                        "vaMra998.vdf",
                        "vaMta998.vdf",
                        "vaOan999.vdf",
                        "vaOen999.vdf",
                        "vaOer995.vdf",
                        "vaOer996.vdf",
                        "vaOer997.vdf",
                        "vaOer998.vdf",
                        "vaOer999.vdf",
                        "vaS0x999.vdf",
                        "vaS3s999.vdf",
                        "vaSBs999.vdf",
                        "vaSau999.vdf",
                        "vaSht999.vdf",
                        "vaSny999.vdf",
                        "vaSpe999.vdf",
                    ] {
                        enqueue_fetch(&mut loader, va);
                    }
                }
                loader.stage = WasmLoadStage::FetchingDependencies;
            }
        }

        pump_pending_fetches(&loader);
        let remaining =
            *loader.in_flight.lock().unwrap() + loader.pending_fetches.lock().unwrap().len();
        {
            if loader.stage != WasmLoadStage::Ready {
                let cur_total = loader.requested.len().max(1);
                let cur_done = cur_total.saturating_sub(remaining);
                let pct = ((cur_done as f32 / cur_total as f32) * 86.0).round() as u32 + 6;
                let prev = WASM_LOAD_PROGRESS_PCT.load(std::sync::atomic::Ordering::Relaxed);
                if pct > prev {
                    WASM_LOAD_PROGRESS_PCT.store(pct.min(95), std::sync::atomic::Ordering::Relaxed);
                }
            }
            let stage_str = match loader.stage {
                WasmLoadStage::FetchingMsa => "FetchingMsa",
                WasmLoadStage::FetchingDependencies => "FetchingDeps",
                WasmLoadStage::Ready => "Ready",
            };
            let (mode_str, veh_count, sim_t) =
                active_sim.as_deref().map_or(("Menu", 0usize, 0.0f32), |s| {
                    (
                        s.session.mode_runtime.mode.slug(),
                        s.session.vehicles.len(),
                        s.session.sim_time,
                    )
                });
            let preset =
                crate::shell::state::GraphicsPreset::from_config(&render_cfg).short_label();
            let menu_open = WASM_SHELL_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed);
            let dbg_json = format!(
                "{{\"stage\":\"{stage_str}\",\"level\":\"{}\",\"in_flight\":{remaining},\"requested\":{},\"mode\":\"{mode_str}\",\"vehicles\":{veh_count},\"sim_time\":{sim_t:.1},\"gfx\":\"{preset}\",\"menu_open\":{menu_open}}}",
                loader.level,
                loader.requested.len(),
            );
            let lock = WASM_DEBUG_INFO_JSON.get_or_init(|| Mutex::new(String::new()));
            *lock.lock().unwrap() = dbg_json;
        }
        if remaining > 0 {
            return;
        }
        if loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && let Some(vdf) = loader.pending_vehicle.clone()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let mut missing_deps = Vec::new();
            if !vfs.overlay.exists(&vdf) && !loader.requested.contains(&vdf) {
                missing_deps.push(vdf.clone());
            } else if let Ok(bytes) = vfs.overlay.read_bytes(&vdf)
                && let Ok(parsed) = parse_vdf(&decode_i82_text(&bytes))
            {
                let cdf_name = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    parsed.chassis.to_ascii_lowercase()
                } else {
                    format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                };
                if let Some(p) = &parsed.paint {
                    let pn = p.trim().to_ascii_lowercase();
                    if !pn.is_empty()
                        && !is_unshipped_retail_asset(&pn)
                        && !vfs.overlay.exists(&pn)
                        && !loader.requested.contains(&pn)
                    {
                        missing_deps.push(pn);
                    }
                }
                if !vfs.overlay.exists(&cdf_name) && !loader.requested.contains(&cdf_name) {
                    missing_deps.push(cdf_name.clone());
                } else if let Ok(cbytes) = vfs.overlay.read_bytes(&cdf_name)
                    && let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes))
                {
                    for g in &cdef.entity.geometry_files {
                        let sbx = g.to_ascii_lowercase().replace(".six", ".sbx");
                        if !vfs.overlay.exists(&sbx) && !loader.requested.contains(&sbx) {
                            missing_deps.push(sbx);
                        }
                    }
                }
            }
            if !missing_deps.is_empty() {
                for dep in missing_deps {
                    enqueue_fetch(&mut loader, &dep);
                }
                return;
            }
            loader.pending_vehicle = None;
            sim.persisted_vehicle_vdf = Some(vdf.clone());
            sim.session.set_player_vehicle(&vdf, vfs.provider.as_ref());
        }
        if loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && let Some(vdf_text) = loader.pending_custom_vdf.clone()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let mut missing_deps = Vec::new();
            if let Ok(parsed) = parse_vdf(&vdf_text) {
                let variant_low = parsed.variant_name.to_ascii_lowercase();
                if variant_low.contains("cut bike") || variant_low.contains("cut motorcycle") {
                    for asset in ["ccelpasn.sbx", "comp2.tga", "wm41_s01.tga", "tirerub.bmp"] {
                        if !vfs.overlay.exists(asset) && !loader.requested.contains(asset) {
                            missing_deps.push(asset.to_string());
                        }
                    }
                }
                let cdf_name = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    parsed.chassis.to_ascii_lowercase()
                } else {
                    format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                };
                if !vfs.overlay.exists(&cdf_name) && !loader.requested.contains(&cdf_name) {
                    missing_deps.push(cdf_name.clone());
                } else if let Ok(cbytes) = vfs.overlay.read_bytes(&cdf_name)
                    && let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes))
                {
                    for g in &cdef.entity.geometry_files {
                        let sbx = g.to_ascii_lowercase().replace(".six", ".sbx");
                        if !vfs.overlay.exists(&sbx) && !loader.requested.contains(&sbx) {
                            missing_deps.push(sbx);
                        }
                    }
                }
                if let Some(p) = &parsed.paint {
                    let pn = p.trim().to_ascii_lowercase();
                    if !pn.is_empty()
                        && !is_unshipped_retail_asset(&pn)
                        && !vfs.overlay.exists(&pn)
                        && !loader.requested.contains(&pn)
                    {
                        missing_deps.push(pn);
                    }
                }
            }
            if !missing_deps.is_empty() {
                for dep in missing_deps {
                    enqueue_fetch(&mut loader, &dep);
                }
                return;
            }
            loader.pending_custom_vdf = None;
            sim.session.catalog =
                i82_sim::weapons::WeaponCatalog::load_from_vfs(vfs.provider.as_ref());
            sim.persisted_custom_vdf = Some(vdf_text.clone());
            sim.session
                .set_player_custom_vdf(&vdf_text, vfs.provider.as_ref());
        }
        if loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && !loader.pending_mp.is_empty()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let loader_mut = &mut *loader;
            let missing_vdfs = loader_mut.pending_mp.flush_into(
                sim,
                vfs.provider.as_ref(),
                &loader_mut.pending_remote_vdfs,
                &loader_mut.custom_vdf_peers,
            );
            for (pid, vdf_name) in missing_vdfs {
                let conn_gen = loader_mut.peer_conn_gens.get(&pid).copied().unwrap_or(0);
                let sim_gen = sim.session.remote_peer_generation(pid);
                loader_mut.pending_remote_vdfs.insert(
                    pid,
                    super::PendingRemoteVdf {
                        payload: vdf_name,
                        is_custom: false,
                        conn_gen,
                        sim_gen,
                    },
                );
            }
        }
        if loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && !loader.pending_remote_vdfs.is_empty()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let mut pending_remote = std::mem::take(&mut loader.pending_remote_vdfs);
            let custom_peers = std::mem::take(&mut loader.custom_vdf_peers);
            let peer_gens = std::mem::take(&mut loader.peer_conn_gens);
            let pending_mp_peers = std::mem::take(&mut loader.pending_mp.peers);
            super::drain_pending_remote_vdfs(
                &mut sim.session,
                vfs.provider.as_ref(),
                &mut pending_remote,
                &custom_peers,
                &peer_gens,
                &pending_mp_peers,
                |vdf_name| enqueue_stock_vdf_deps(&mut loader, vfs.provider.as_ref(), vdf_name),
            );
            loader.pending_mp.peers = pending_mp_peers;
            loader.peer_conn_gens = peer_gens;
            loader.custom_vdf_peers = custom_peers;
            loader.pending_remote_vdfs = pending_remote;
        }

        let msa_name = if loader.level.to_ascii_lowercase().ends_with(".msa") {
            loader.level.clone()
        } else {
            format!("{}.msa", loader.level)
        };

        match loader.stage {
            WasmLoadStage::FetchingMsa => {
                // Wave 200 (P0-7): All fetches finished (`remaining == 0`) yet the target `.msa`
                // still did not arrive or failed to parse (404 or corrupt custom map). Recover
                // cleanly back to the DynaDyne 8200 menu with a clear error banner instead of
                // spinning forever on the Loading Screen.
                loader.stage = WasmLoadStage::Ready;
                WASM_LOAD_PROGRESS_PCT.store(100, std::sync::atomic::Ordering::Relaxed);
                let msg =
                    format!("Failed to load arena '{msa_name}' (missing 404 or invalid .msa file)");
                write_last_stage(&format!("load_error:{msa_name}"));
                if let Some(sh) = shell_state.as_deref_mut() {
                    sh.loading_level = None;
                    sh.loading_error = Some(msg.clone());
                    sh.status_message = Some(msg);
                    sh.open = true;
                    sh.dirty = true;
                }
            }
            WasmLoadStage::FetchingDependencies => {
                let cur_in_flight = *loader.in_flight.lock().unwrap()
                    + loader.pending_fetches.lock().unwrap().len();
                let cur_total = loader.requested.len().max(1);
                let cur_done = cur_total.saturating_sub(cur_in_flight);
                let pct = ((cur_done as f32 / cur_total as f32) * 86.0).round() as u32 + 6;
                let prev = WASM_LOAD_PROGRESS_PCT.load(std::sync::atomic::Ordering::Relaxed);
                if pct > prev {
                    WASM_LOAD_PROGRESS_PCT.store(pct.min(95), std::sync::atomic::Ordering::Relaxed);
                }
                let mut more = Vec::new();
                for name in vfs.overlay.list_files() {
                    if (name.ends_with(".mrm") || name.ends_with(".mr~"))
                        && let Ok(raw_bytes) = vfs.overlay.read_bytes(&name)
                    {
                        // M4: decompress LZB `.mr~` terrain overlays before collecting texture deps
                        let mrm_bytes: Option<Vec<u8>> = if name.ends_with(".mr~") {
                            i82_vfs::lzb::decompress_lzb(&raw_bytes).ok()
                        } else {
                            Some(raw_bytes)
                        };
                        if let Some(bytes) = mrm_bytes
                            && let Ok(mrm) = MrmTerrain::parse(&bytes)
                        {
                            for tex in &mrm.textures {
                                more.push(tex.name.clone());
                            }
                        }
                    } else if name.ends_with(".stf")
                        && let Ok(bytes) = vfs.overlay.read_bytes(&name)
                        && let Ok(stf) = i82_formats::ascii::parse_stf(&decode_i82_text(&bytes))
                    {
                        for geom in &stf.entity.geometry_files {
                            more.push(geom.to_ascii_lowercase().replace(".six", ".sbx"));
                        }
                    } else if name.ends_with(".vdf")
                        && let Ok(bytes) = vfs.overlay.read_bytes(&name)
                        && let Ok(vdf) = parse_vdf(&decode_i82_text(&bytes))
                    {
                        let cdf = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                            vdf.chassis
                        } else {
                            format!("{}.cdf", vdf.chassis)
                        };
                        more.push(cdf);
                        if let Some(p) = vdf.paint {
                            more.push(p);
                        }
                    } else if name.ends_with(".cdf")
                        && let Ok(bytes) = vfs.overlay.read_bytes(&name)
                        && let Ok(cdf) = parse_cdf(&decode_i82_text(&bytes))
                    {
                        for g in &cdf.entity.geometry_files {
                            more.push(g.to_ascii_lowercase().replace(".six", ".sbx"));
                        }
                        for w in &cdf.chassis.wheels {
                            more.push(w.to_ascii_lowercase().replace(".six", ".sbx"));
                        }
                        if let Some(p) = cdf.chassis.stock_paint {
                            more.push(p.file);
                        }
                        if let Some(snd) = cdf.chassis.engine_stock {
                            more.push(snd);
                        }
                        if let Some(snd) = cdf.chassis.engine_performance {
                            more.push(snd);
                        }
                        if let Some(snd) = cdf.chassis.engine_start {
                            more.push(snd);
                        }
                        if let Some(snd) = cdf.chassis.engine_stop {
                            more.push(snd);
                        }
                    } else if name.ends_with(".wdf")
                        && let Ok(bytes) = vfs.overlay.read_bytes(&name)
                        && let Ok(wdf) = i82_formats::ascii::parse_wdf(&decode_i82_text(&bytes))
                    {
                        for g in &wdf.geometry_files {
                            more.push(g.to_ascii_lowercase().replace(".six", ".sbx"));
                        }
                        if !wdf.firing_sound.trim().is_empty() {
                            more.push(wdf.firing_sound);
                        }
                    } else if name.ends_with(".sbx")
                        && let Ok(bytes) = vfs.overlay.read_bytes(&name)
                        && let Ok(model) = SbxModel::parse(&bytes)
                    {
                        for tex in model.referenced_textures() {
                            if let Some((tga, light)) = i82_render::vegas_facade_lightmap(&tex) {
                                more.push(tga.to_string());
                                more.push(light.to_string());
                            }
                            more.push(tex);
                        }
                    }
                }
                let before = loader.requested.len();
                for dep in more {
                    enqueue_fetch(&mut loader, &dep);
                }
                if loader.requested.len() == before {
                    loader.stage = WasmLoadStage::Ready;
                    pending.next_level = Some(msa_name);
                }
            }
            WasmLoadStage::Ready => {}
        }
    }

    fn push_bridge_cmd(cmd: WasmBridgeCmd) {
        if let Some(q) = WASM_BRIDGE_QUEUE.get() {
            q.lock().unwrap().push(cmd);
        }
    }

    #[wasm_bindgen]
    pub fn load_overlay_file(name: &str, bytes: &[u8]) {
        if let Some(overlay) = WASM_OVERLAY.get() {
            overlay.insert_or_mount_zfs(name, bytes.to_vec());
        }
        push_bridge_cmd(WasmBridgeCmd::InvalidateOverlayAsset(name.to_string()));
    }

    /// Reads an asset from the mounted local overlay (including members unpacked from `.zfs`
    /// archives such as `wav.zfs`) so browser audio works without a backend server.
    #[wasm_bindgen]
    pub fn read_overlay_file(name: &str) -> Option<Vec<u8>> {
        WASM_OVERLAY.get()?.read_bytes(name).ok()
    }

    #[wasm_bindgen]
    pub fn switch_arena(level: &str) {
        if let Some(lock) = WASM_NEXT_LEVEL.get() {
            *lock.lock().unwrap() = Some(level.to_string());
        }
    }

    #[wasm_bindgen]
    pub fn set_game_mode(mode: &str) {
        let parsed = GameMode::from_str_lossy(mode);
        let lock = WASM_REQUESTED_MODE.get_or_init(|| Mutex::new(None));
        *lock.lock().unwrap() = Some(parsed);
        push_bridge_cmd(WasmBridgeCmd::SetMode(parsed));
    }

    #[wasm_bindgen]
    pub fn set_player_vehicle(vdf: &str) {
        push_bridge_cmd(WasmBridgeCmd::SetVehicle(vdf.to_string()));
    }

    #[wasm_bindgen]
    pub fn apply_custom_vdf(vdf_text: &str) {
        push_bridge_cmd(WasmBridgeCmd::ApplyCustomVdf(vdf_text.to_string()));
    }

    #[wasm_bindgen]
    pub fn apply_remote_prop_broken(prop_id: u32, vx: f32, vy: f32, vz: f32) {
        push_bridge_cmd(WasmBridgeCmd::RemoteBreakProp {
            prop_id,
            velocity: Vec3::new(vx, vy, vz),
        });
    }

    #[wasm_bindgen]
    pub fn set_audio_muted(muted: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetMuted(muted));
    }

    #[wasm_bindgen]
    pub fn set_keybindings_json(json: &str) {
        push_bridge_cmd(WasmBridgeCmd::SetKeybindings(json.to_string()));
    }

    #[wasm_bindgen]
    pub fn set_lost_features_mode(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetLostFeatures(enabled));
    }

    #[wasm_bindgen]
    pub fn set_profanity_vo(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetProfanityVo(enabled));
    }

    #[wasm_bindgen]
    pub fn set_bail_out_dive(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetBailOutDive(enabled));
    }

    #[wasm_bindgen]
    pub fn apply_cheat_code(code: &str) -> String {
        let norm = code.trim().to_ascii_uppercase();
        push_bridge_cmd(WasmBridgeCmd::ApplyCheat(norm.clone()));
        format!("DLL cheat [{norm}] queued!")
    }

    #[wasm_bindgen]
    pub fn end_mission_incomplete() {
        push_bridge_cmd(WasmBridgeCmd::EndMissionIncomplete);
    }

    #[wasm_bindgen]
    pub fn set_rear_view_mirror(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetRearViewMirror(enabled));
    }

    #[wasm_bindgen]
    pub fn set_lens_flares(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetLensFlares(enabled));
    }

    #[wasm_bindgen]
    pub fn set_car_shine(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetCarShine(enabled));
    }

    #[wasm_bindgen]
    pub fn set_water_reflections(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetWaterReflections(enabled));
    }

    #[wasm_bindgen]
    pub fn set_hud_helpers(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetHudHelpers(enabled));
    }

    /// `realism` is the Enhanced v5 layer mask in `RealismOptions` bit order. Omitted means off.
    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn set_graphics_options(
        upscale_2x: bool,
        anisotropic: bool,
        lighting: bool,
        extended_fog: bool,
        raytraced_bake: Option<bool>,
        mesh_subdivision: Option<bool>,
        ultra_post_fx: Option<bool>,
        realism: Option<u32>,
    ) {
        push_bridge_cmd(WasmBridgeCmd::SetGraphicsOptions {
            upscale_2x,
            anisotropic,
            lighting,
            extended_fog,
            raytraced_bake: raytraced_bake.unwrap_or(lighting),
            mesh_subdivision: mesh_subdivision.unwrap_or(lighting),
            ultra_post_fx: ultra_post_fx.unwrap_or(false),
            realism: RealismOptions::from_bits(realism.unwrap_or(0)),
        });
    }

    #[wasm_bindgen]
    pub fn set_particle_detail(detail: f32) {
        push_bridge_cmd(WasmBridgeCmd::SetParticleDetail(detail));
    }

    #[wasm_bindgen]
    pub fn set_auto_respawn(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetAutoRespawn(enabled));
    }

    #[wasm_bindgen]
    pub fn set_mp_status(status: &str) {
        push_bridge_cmd(WasmBridgeCmd::SetMpStatus(status.to_string()));
    }

    #[wasm_bindgen]
    pub fn set_local_team(team: i32) {
        push_bridge_cmd(WasmBridgeCmd::SetLocalTeam(team));
    }

    #[wasm_bindgen]
    pub fn set_local_ping_ms(ms: u32) {
        push_bridge_cmd(WasmBridgeCmd::SetLocalPingMs(ms));
    }

    #[wasm_bindgen]
    pub fn set_gamepad_input(
        throttle: f32,
        brake: f32,
        steer: f32,
        handbrake: bool,
        fire: bool,
        use_special: bool,
        analog_steer: Option<bool>,
    ) {
        let analog = analog_steer.unwrap_or_else(|| steer.abs() > 0.05);
        push_bridge_cmd(WasmBridgeCmd::SetGamepadInput(
            throttle,
            brake,
            steer,
            handbrake,
            fire,
            use_special,
            analog,
        ));
    }

    /// Right stick, y up.
    #[wasm_bindgen]
    pub fn set_gamepad_look(x: f32, y: f32) {
        push_bridge_cmd(WasmBridgeCmd::SetGamepadLook(x, y));
    }

    #[wasm_bindgen]
    pub fn trigger_action(action: &str) {
        let trimmed = action.trim();
        if !trimmed.is_empty() {
            push_bridge_cmd(WasmBridgeCmd::TriggerAction(trimmed.to_string()));
        }
    }

    #[wasm_bindgen]
    pub fn set_match_options(time_limit_min: u32, potato_timer_sec: u32) {
        push_bridge_cmd(WasmBridgeCmd::SetMatchOptions {
            time_limit_min,
            potato_timer_sec,
        });
    }

    #[wasm_bindgen]
    pub fn set_condition_limit(condition_limit: u32) {
        push_bridge_cmd(WasmBridgeCmd::SetConditionLimit(condition_limit));
    }

    #[wasm_bindgen]
    pub fn set_team_count(team_count: u8) {
        push_bridge_cmd(WasmBridgeCmd::SetTeamCount(team_count));
    }

    #[wasm_bindgen]
    pub fn set_solo_ai_config(bot_count: u32, skill: u8) {
        push_bridge_cmd(WasmBridgeCmd::SetSoloAiConfig {
            bot_count: bot_count as usize,
            skill,
        });
    }

    #[wasm_bindgen]
    pub fn set_custom_ai_roster_json(json: &str) {
        if let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(json)
        {
            let roster = items
                .into_iter()
                .take(7)
                .filter_map(|v| {
                    let obj = v.as_object()?;
                    let name = obj.get("name")?.as_str()?.trim().to_string();
                    let vdf_file = obj.get("vdf_file")?.as_str()?.trim().to_string();
                    if vdf_file.is_empty() {
                        return None;
                    }
                    let team = obj
                        .get("team")
                        .and_then(|t| t.as_i64())
                        .unwrap_or(0)
                        .clamp(0, 4) as i32;
                    let aggression = obj
                        .get("aggression")
                        .and_then(|a| a.as_u64())
                        .unwrap_or(2)
                        .min(4) as u8;
                    Some(i82_sim::CustomBotConfig {
                        name,
                        vdf_file,
                        team,
                        aggression,
                    })
                })
                .collect();
            push_bridge_cmd(WasmBridgeCmd::SetCustomAiRoster(roster));
        }
    }

    #[wasm_bindgen]
    pub fn set_difficulty_level(skill: u8) {
        push_bridge_cmd(WasmBridgeCmd::SetDifficultyLevel(skill.min(2)));
    }

    #[wasm_bindgen]
    pub fn set_mp_ai_config(bot_count: u8, difficulty: u8, is_host: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetMpAiConfig {
            bot_count,
            difficulty,
            is_host,
        });
    }

    #[wasm_bindgen]
    pub fn get_player_pose_json() -> String {
        WASM_PLAYER_POSE_JSON
            .get()
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
    }

    #[wasm_bindgen]
    pub fn get_match_result_json() -> String {
        WASM_MATCH_RESULT_JSON
            .get()
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
    }

    #[wasm_bindgen]
    pub fn get_audio_state_json() -> String {
        WASM_AUDIO_STATE_JSON
            .get()
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
    }

    #[wasm_bindgen]
    pub fn get_debug_info_json() -> String {
        WASM_DEBUG_INFO_JSON
            .get()
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
    }

    pub(crate) fn write_last_stage(stage: &str) {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.set_item("open82_last_stage", stage);
        }
    }

    pub(crate) fn queue_remote_peer_vdf_fetch(peer_id: u32, payload: String, is_custom: bool) {
        if is_custom {
            push_bridge_cmd(WasmBridgeCmd::RemoteCustomVdf {
                peer_id,
                conn_gen: 0,
                vdf_text: payload,
            });
        } else {
            push_bridge_cmd(WasmBridgeCmd::ClearRemoteCustomVdf {
                peer_id,
                conn_gen: 0,
            });
        }
    }

    #[wasm_bindgen]
    pub fn drain_audio_events_json() -> String {
        let items = WASM_AUDIO_EVENTS
            .get()
            .map(|q| std::mem::take(&mut *q.lock().unwrap()))
            .unwrap_or_default();
        format!("[{}]", items.join(","))
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_remote_peer(
        id: u32,
        name: &str,
        team: i32,
        vehicle: &str,
        paint: &str,
        px: f32,
        py: f32,
        pz: f32,
        rx: f32,
        ry: f32,
        rz: f32,
        rw: f32,
        vx: f32,
        vy: f32,
        vz: f32,
        destroyed: bool,
        on_foot: bool,
        ped_x: f32,
        ped_y: f32,
        ped_z: f32,
        ped_yaw: f32,
        ped_vx: f32,
        ped_vy: f32,
        ped_vz: f32,
        ped_grounded: bool,
    ) {
        push_bridge_cmd(WasmBridgeCmd::UpsertPeer {
            id,
            name: name.to_string(),
            team,
            vehicle: vehicle.to_string(),
            paint: if paint.trim().is_empty() {
                None
            } else {
                Some(paint.trim().to_ascii_lowercase())
            },
            pos: Vec3::new(px, py, pz),
            rot: Quat::from_xyzw(rx, ry, rz, rw).normalize(),
            vel: Vec3::new(vx, vy, vz),
            destroyed,
            on_foot,
            ped_pos: Vec3::new(ped_x, ped_y, ped_z),
            ped_yaw,
            ped_vel: Vec3::new(ped_vx, ped_vy, ped_vz),
            ped_grounded,
        });
    }

    #[wasm_bindgen]
    pub fn set_remote_peer_visuals(id: u32, steer: f32, flags: u8, wheel_blown: u8, ped_anim: u8) {
        push_bridge_cmd(WasmBridgeCmd::SetPeerVisuals {
            id,
            steer,
            flags,
            wheel_blown,
            ped_anim,
        });
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn set_remote_peer_extended_state(
        id: u32,
        health: f32,
        armor: f32,
        max_armor: f32,
        max_internal: f32,
        engine_running: i32,
        turret_yaw: f32,
        ax: f32,
        ay: f32,
        az: f32,
        selected_weapon: i32,
    ) {
        push_bridge_cmd(WasmBridgeCmd::SetPeerExtendedState {
            id,
            health: (health >= 0.0 && health.is_finite()).then_some(health),
            armor: (armor >= 0.0 && armor.is_finite()).then_some(armor),
            max_armor: (max_armor > 0.0 && max_armor.is_finite()).then_some(max_armor),
            max_internal: (max_internal > 0.0 && max_internal.is_finite()).then_some(max_internal),
            engine_running: match engine_running {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            },
            turret_yaw: turret_yaw.is_finite().then_some(turret_yaw),
            ang_vel: (ax.is_finite() && ay.is_finite() && az.is_finite())
                .then_some(Vec3::new(ax, ay, az)),
            selected_weapon: (0..=255)
                .contains(&selected_weapon)
                .then_some(selected_weapon as u8),
        });
    }

    #[wasm_bindgen]
    pub fn set_mp_peer_id(peer_id: u32) {
        push_bridge_cmd(WasmBridgeCmd::SetLocalPeerId(peer_id));
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_fire(
        peer_id: u32,
        ox: f32,
        oy: f32,
        oz: f32,
        vx: f32,
        vy: f32,
        vz: f32,
        damage: f32,
        splash: f32,
        sound: &str,
        weapon_class: &str,
        target_peer_id: u32,
    ) {
        push_bridge_cmd(WasmBridgeCmd::RemoteFire {
            peer_id,
            origin: Vec3::new(ox, oy, oz),
            velocity: Vec3::new(vx, vy, vz),
            damage,
            splash,
            sound: sound.to_string(),
            weapon_class: if weapon_class.trim().is_empty() {
                None
            } else {
                Some(weapon_class.to_string())
            },
            target_peer_id: if target_peer_id > 0 {
                Some(target_peer_id)
            } else {
                None
            },
        });
    }

    #[wasm_bindgen]
    pub fn apply_remote_damage(from_peer_id: u32, amount: f32, weapon_class: &str) {
        push_bridge_cmd(WasmBridgeCmd::RemoteDamage {
            from_peer_id,
            amount,
            weapon_class: if weapon_class.trim().is_empty() {
                None
            } else {
                Some(weapon_class.to_string())
            },
        });
    }

    #[wasm_bindgen]
    pub fn apply_remote_bot_damage(
        target_id: u32,
        attacker_id: u32,
        amount: f32,
        weapon_class: &str,
    ) {
        push_bridge_cmd(WasmBridgeCmd::RemoteBotDamage {
            target_id,
            attacker_id,
            amount,
            weapon_class: if weapon_class.trim().is_empty() {
                None
            } else {
                Some(weapon_class.to_string())
            },
        });
    }

    #[wasm_bindgen]
    pub fn apply_remote_kill(victim_peer_id: u32, attacker_peer_id: u32) {
        push_bridge_cmd(WasmBridgeCmd::RemoteKill {
            victim_peer_id,
            attacker_peer_id: if attacker_peer_id > 0 {
                Some(attacker_peer_id)
            } else {
                None
            },
        });
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_decoy(
        peer_id: u32,
        is_flare: bool,
        px: f32,
        py: f32,
        pz: f32,
        vx: f32,
        vy: f32,
        vz: f32,
    ) {
        push_bridge_cmd(WasmBridgeCmd::RemoteDecoy {
            peer_id,
            is_flare,
            pos: Vec3::new(px, py, pz),
            velocity: Vec3::new(vx, vy, vz),
        });
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_hazard(
        peer_id: u32,
        kind: &str,
        x: f32,
        y: f32,
        z: f32,
        radius: f32,
        damage: f32,
    ) {
        let hk = match kind.to_ascii_lowercase().as_str() {
            "fire" => HazardKind::FirePatch,
            "mine" => HazardKind::ProximityMine,
            _ => HazardKind::OilSlick,
        };
        push_bridge_cmd(WasmBridgeCmd::RemoteHazard {
            peer_id,
            kind: hk,
            pos: Vec3::new(x, y, z),
            radius,
            damage,
            ttl_sec: None,
        });
    }

    #[wasm_bindgen]
    #[allow(clippy::too_many_arguments)]
    pub fn apply_remote_hazard_with_ttl(
        peer_id: u32,
        kind: &str,
        x: f32,
        y: f32,
        z: f32,
        radius: f32,
        damage: f32,
        ttl_sec: f32,
    ) {
        let hk = match kind.to_ascii_lowercase().as_str() {
            "fire" => HazardKind::FirePatch,
            "mine" => HazardKind::ProximityMine,
            _ => HazardKind::OilSlick,
        };
        push_bridge_cmd(WasmBridgeCmd::RemoteHazard {
            peer_id,
            kind: hk,
            pos: Vec3::new(x, y, z),
            radius,
            damage,
            ttl_sec: (ttl_sec > 0.0).then_some(ttl_sec),
        });
    }

    #[wasm_bindgen]
    pub fn set_remote_peer_conn_gen(peer_id: u32, conn_gen: f64) {
        let gen_u64 = if conn_gen.is_finite() && conn_gen > 0.0 {
            conn_gen as u64
        } else {
            0
        };
        push_bridge_cmd(WasmBridgeCmd::SetPeerConnGen {
            peer_id,
            conn_gen: gen_u64,
        });
    }

    #[wasm_bindgen]
    pub fn apply_remote_custom_vdf(peer_id: u32, vdf_text: &str) {
        if !vdf_text.trim().is_empty() {
            push_bridge_cmd(WasmBridgeCmd::RemoteCustomVdf {
                peer_id,
                conn_gen: 0,
                vdf_text: vdf_text.to_string(),
            });
        }
    }

    #[wasm_bindgen]
    pub fn apply_remote_custom_vdf_gen(peer_id: u32, conn_gen: f64, vdf_text: &str) {
        if !vdf_text.trim().is_empty() {
            let gen_u64 = if conn_gen.is_finite() && conn_gen > 0.0 {
                conn_gen as u64
            } else {
                0
            };
            push_bridge_cmd(WasmBridgeCmd::RemoteCustomVdf {
                peer_id,
                conn_gen: gen_u64,
                vdf_text: vdf_text.to_string(),
            });
        }
    }

    #[wasm_bindgen]
    pub fn clear_remote_custom_vdf(peer_id: u32) {
        push_bridge_cmd(WasmBridgeCmd::ClearRemoteCustomVdf {
            peer_id,
            conn_gen: 0,
        });
    }

    #[wasm_bindgen]
    pub fn clear_remote_custom_vdf_gen(peer_id: u32, conn_gen: f64) {
        let gen_u64 = if conn_gen.is_finite() && conn_gen > 0.0 {
            conn_gen as u64
        } else {
            0
        };
        push_bridge_cmd(WasmBridgeCmd::ClearRemoteCustomVdf {
            peer_id,
            conn_gen: gen_u64,
        });
    }

    #[wasm_bindgen]
    pub fn apply_mode_sync_json(json_str: &str) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(json_str) {
            let mut team_scores = [0i32; 5];
            if let Some(arr) = v.get("team_scores").and_then(|x| x.as_array()) {
                for (i, val) in arr.iter().take(5).enumerate() {
                    team_scores[i] = val.as_i64().unwrap_or(0) as i32;
                }
            }
            let mut trouts = Vec::new();
            if let Some(arr) = v.get("trouts").and_then(|x| x.as_array()) {
                for t in arr {
                    let team = t.get("team").and_then(|x| x.as_i64()).unwrap_or(1) as i32;
                    let carrier = t.get("carrier").and_then(|x| x.as_u64()).map(|u| u as u32);
                    let pos = t
                        .get("pos")
                        .and_then(|x| x.as_array())
                        .map(|a| {
                            [
                                a.first().and_then(|n| n.as_f64()).unwrap_or(0.0) as f32,
                                a.get(1).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32,
                                a.get(2).and_then(|n| n.as_f64()).unwrap_or(0.0) as f32,
                            ]
                        })
                        .unwrap_or([0.0; 3]);
                    let at_home = t.get("at_home").and_then(|x| x.as_bool()).unwrap_or(true);
                    trouts.push((team, carrier, pos, at_home));
                }
            }
            let potato_carrier = v
                .get("potato")
                .and_then(|p| p.get("carrier"))
                .and_then(|x| x.as_u64())
                .map(|u| u as u32);
            let potato_timer = v
                .get("potato")
                .and_then(|p| p.get("timer"))
                .and_then(|x| x.as_f64())
                .unwrap_or(25.0) as f32;
            let match_over = v
                .get("match_over")
                .and_then(|x| x.as_bool())
                .unwrap_or(false);
            let match_time = v
                .get("match_time")
                .and_then(|x| x.as_f64())
                .map(|f| f as f32);
            let mut scores = Vec::new();
            if let Some(arr) = v.get("scores").and_then(|x| x.as_array()) {
                for s in arr {
                    scores.push((
                        s.get("vid").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("score").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                        s.get("kills").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("deaths").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("catches").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("saves").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("laps").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("next_checkpoint")
                            .and_then(|x| x.as_u64())
                            .unwrap_or(0) as usize,
                        s.get("cash").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
                        s.get("wins").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("losses").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                        s.get("carries").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
                    ));
                }
            }
            push_bridge_cmd(WasmBridgeCmd::RemoteModeSync {
                team_scores,
                trouts,
                potato_carrier,
                potato_timer,
                match_over,
                match_time,
                scores,
            });
        }
    }

    #[wasm_bindgen]
    pub fn remove_remote_peer(id: u32) {
        push_bridge_cmd(WasmBridgeCmd::RemovePeer(id));
    }

    pub(super) fn initial_mode_override(_level: &str) -> Option<GameMode> {
        if let Some(lock) = WASM_REQUESTED_MODE.get()
            && let Some(m) = *lock.lock().unwrap()
        {
            return Some(m);
        }
        query_param("mode").map(|m| GameMode::from_str_lossy(&m))
    }

    #[wasm_bindgen(start)]
    pub fn wasm_main() {
        console_error_panic_hook::set_once();

        let explicit_level = query_param("level").or_else(|| query_param("arena"));
        let start_in_menu = explicit_level.is_none();
        let level = explicit_level.unwrap_or_else(|| "m10".to_string());
        let base_url = origin_base_url();

        let overlay = Arc::new(MemoryOverlayProvider::new());
        super::register_lost_features_static_overlays(&overlay);
        let _ = WASM_OVERLAY.set(overlay.clone());
        let _ = WASM_NEXT_LEVEL.set(Mutex::new(None));
        let _ = WASM_BRIDGE_QUEUE.set(Mutex::new(Vec::new()));
        let _ = WASM_PLAYER_POSE_JSON.set(Mutex::new(String::new()));
        let _ = WASM_MATCH_RESULT_JSON.set(Mutex::new(String::new()));
        let _ = WASM_AUDIO_STATE_JSON.set(Mutex::new(String::new()));
        let _ = WASM_AUDIO_EVENTS.set(Mutex::new(Vec::new()));
        let _ = WASM_SHELL_HOST_ACTIONS.set(Mutex::new(Vec::new()));

        let vfs = ActiveVfs {
            provider: overlay.clone(),
            overlay,
        };

        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: format!("Open82 - Interstate '82 ({level})"),
                        canvas: Some("#i82-canvas".to_string()),
                        fit_canvas_to_parent: true,
                        ..default()
                    }),
                    ..default()
                })
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins(crate::mouse_keys::plugin)
        .add_plugins((
            DrivingHudPlugin,
            RearViewMirrorPlugin,
            PlanarWaterReflectionPlugin,
            i82_render::ground_fade::GroundFadePlugin,
            i82_render::headlight::HeadlightPlugin,
            i82_render::night::NightFxPlugin,
            i82_render::outdoor::OutdoorPlugin,
            MeshBindGroupCachePlugin,
            crate::shell::DynaDyneShellPlugin,
        ))
        .insert_resource(vfs)
        .insert_resource(LaunchConfigRes(ClientLaunchConfig {
            level: level.clone(),
            start_in_menu,
            ..default()
        }))
        .insert_resource(I82RenderConfig {
            spawn_static_vehicles: false,
            ..default()
        })
        .insert_resource(PendingSceneReload::default())
        .insert_resource(I82AudioBank::new())
        .insert_resource(WasmAssetLoader {
            base_url,
            level,
            queue: Arc::new(Mutex::new(Vec::new())),
            in_flight: Arc::new(Mutex::new(0)),
            pending_fetches: Arc::new(Mutex::new(std::collections::VecDeque::new())),
            requested: HashSet::new(),
            stage: if start_in_menu {
                WasmLoadStage::Ready
            } else {
                WasmLoadStage::FetchingMsa
            },
            pending_vehicle: query_param("vehicle").map(|v| {
                let low = v.trim().to_ascii_lowercase();
                if low.ends_with(".vdf") {
                    low
                } else {
                    format!("{low}.vdf")
                }
            }),
            pending_custom_vdf: None,
            pending_remote_vdfs: HashMap::new(),
            custom_vdf_peers: HashSet::new(),
            peer_conn_gens: HashMap::new(),
            pending_mp: super::PendingMpWelcomeBuffer::default(),
            pending_auto_respawn: None,
            pending_profanity_vo: None,
            pending_bail_out_dive: None,
        })
        .init_resource::<No2FlameState>()
        .init_resource::<puffs::ShotPuffs>()
        .init_resource::<weather::Weather>()
        .init_resource::<strikes::Strikes>()
        .init_resource::<i82_render::model::SbxVfxPrototypeCache>()
        .add_systems(Startup, (setup_wasm_camera, wasm_start_level_fetch))
        .add_systems(
            Update,
            (
                sync_wasm_shell_flags_system,
                fade_skid_ribbons.after(step_simulation_system),
                sync_no2_flames_system.after(step_simulation_system),
                puffs::shot_puffs_system.after(sync_sim_visuals_system),
                wrecks::left_wrecks_system.after(sync_sim_visuals_system),
                show_trout_bases_system.after(sync_sim_visuals_system),
                ground_strips::sync_ground_strips_system.after(step_simulation_system),
                storm_bolt::expire_storm_bolts,
                screen_drops::screen_drops_system.after(step_simulation_system),
                puffs::gas_haze_system.after(step_simulation_system),
                sync_decoy_visuals_system.after(step_simulation_system),
                sync_mission_actors_system.after(step_simulation_system),
            ),
        )
        .add_systems(
            Update,
            (
                wasm_poll_assets.before(process_pending_reload),
                step_simulation_system.after(process_pending_reload),
                sync_sim_visuals_system.after(step_simulation_system),
                sync_laser_beams_system.after(step_simulation_system),
                sync_race_checkpoints_system.after(step_simulation_system),
                (
                    sync_cockpit_lamps_system.after(step_simulation_system),
                    sync_regen_glow_system.after(sync_sim_visuals_system),
                    sync_hand_light_system.after(step_simulation_system),
                    sync_blown_wheel_materials_system.after(sync_sim_visuals_system),
                ),
                (
                    spawn_sbx_vfx_system.after(step_simulation_system),
                    sync_dynamic_lights_system.after(spawn_sbx_vfx_system),
                ),
                (sync_vehicle_lights_system, sync_street_lamps_system)
                    .after(sync_sim_visuals_system),
                (
                    (animate_pedestrian_rig_system, follow_ped_eye_system)
                        .chain()
                        .after(sync_remote_pedestrians_system),
                    animate_mortar_rigs_system.after(sync_sim_visuals_system),
                    mount_vehicle_handguns.after(sync_sim_visuals_system),
                    animate_vehicle_handguns
                        .after(mount_vehicle_handguns)
                        .after(camera_controller_system),
                    animate_hidden_chassis_rig_system,
                )
                    .after(step_simulation_system),
                animate_world_props_and_uvs_system.after(step_simulation_system),
                sync_bunker_visuals_system.after(step_simulation_system),
                (sync_breakable_props_system, collapse_props_system)
                    .chain()
                    .after(step_simulation_system),
                (
                    step_flying_debris_system,
                    knocked::step_knocked_props_system,
                    rubble::step_rubble_system,
                )
                    .after(sync_breakable_props_system),
                step_vfx_and_extras_system.after(camera_controller_system),
                (sync_remote_pedestrians_system, clear_fallen_bodies_system)
                    .chain()
                    .after(step_simulation_system),
                camera_controller_system.after(step_simulation_system),
                sync_sky_to_camera.after(camera_controller_system),
                process_pending_reload,
                (sync_enhanced_camera_fx_system, sync_night_exposure_system).chain(),
                glass_casts_no_shadow_system,
            ),
        )
        .init_resource::<VehiclePaintDamageState>()
        .init_resource::<bends::BentBodies>()
        .init_resource::<RoofFade>()
        .init_resource::<RetailHudOverlayTimers>()
        .add_systems(
            Update,
            (
                scene::mission_voice_system.after(step_simulation_system),
                shock_ring::update.after(step_simulation_system),
                lost_blast::update.after(step_simulation_system),
                (lost_plants::update, lost_plants::keep_thin_twigs)
                    .chain()
                    .after(camera_controller_system),
                (
                    strikes::strikes_system.before(puffs::shot_puffs_system),
                    weather::weather_system,
                    strikes::shock_skin_system.after(sync_sim_visuals_system),
                    strikes::magma_rings_system,
                )
                    .after(step_simulation_system),
                hand_over_next_build_system.after(step_simulation_system),
                sync_world_name_labels_system.after(camera_controller_system),
                sync_lens_flare_overlay_system
                    .after(camera_controller_system)
                    .after(sync_vehicle_lights_system),
                sync_retail_hud_overlays_system.after(step_simulation_system),
                sync_vehicle_paint_damage_system.after(sync_sim_visuals_system),
                bends::bend_car_bodies_system.after(sync_sim_visuals_system),
            ),
        );
        app.run();
    }

    fn setup_wasm_camera(
        mut commands: Commands,
        vfs: Res<ActiveVfs>,
        render_cfg: Res<I82RenderConfig>,
        mut meshes: ResMut<Assets<Mesh>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
        mut images: ResMut<Assets<Image>>,
    ) {
        let vfx = VfxAssets::create(
            vfs.provider.as_ref(),
            &mut meshes,
            &mut materials,
            &mut images,
        );
        commands.insert_resource(vfx);
        commands.spawn((
            Camera3d::default(),
            IsDefaultUiCamera,
            i82_render::tonemapping_for_config(&render_cfg),
            i82_render::deband_dither_for_config(&render_cfg),
            Transform::from_xyz(0.0, 20.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y),
            FlyCamera::default(),
            // A coarser light grid: the default costs about 0.5 ms a frame in the browser.
            bevy::light::cluster::ClusterConfig::FixedZ {
                total: 768,
                z_slices: 12,
                z_config: default(),
                dynamic_resizing: true,
            },
            Projection::Perspective(PerspectiveProjection {
                fov: RETAIL_VERTICAL_FOV,
                near: 0.2,
                far: 8000.0,
                ..default()
            }),
        ));
    }
}

/// Retail horn / police siren toggle cue shared across native and WASM audio paths.
fn resolve_horn_or_siren_wav(is_cop: bool, siren_active: bool) -> &'static str {
    if is_cop {
        if siren_active {
            "sirenon.wav"
        } else {
            "sirenoff.wav"
        }
    } else {
        "vhorn4xx.wav"
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_request_level_switch(level: &str) {
    wasm_entry::request_level_switch(level);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_failed_downloads() -> usize {
    wasm_entry::failed_downloads()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_loading_progress() -> f32 {
    wasm_entry::loading_progress_frac()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_push_audio_event(wav: &str, vol: f32) {
    let v = vol.clamp(0.0, 1.0);
    wasm_entry::queue_audio_event_json(format!("{{\"wav\":\"{wav}\",\"vol\":{v:.3}}}"));
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_push_stop_credits_event() {
    wasm_entry::queue_audio_event_json("{\"stopCredits\":true}".to_string());
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_push_vo_event(vo: &str, vol: f32) {
    let v = vol.clamp(0.0, 1.0);
    wasm_entry::queue_audio_event_json(format!("{{\"vo\":\"{vo}\",\"vol\":{v:.3}}}"));
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_request_host_action(action: &str) {
    wasm_entry::request_host_action(action);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_take_imported_vdf() -> Option<(String, String)> {
    wasm_entry::take_imported_vdf()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_take_imported_paint() -> Option<(String, Vec<u8>)> {
    wasm_entry::take_imported_paint()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_take_custom_map_launch() -> Option<String> {
    wasm_entry::take_custom_map_launch()
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_queue_remote_peer_vdf(peer_id: u32, payload: String, is_custom: bool) {
    wasm_entry::queue_remote_peer_vdf_fetch(peer_id, payload, is_custom);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn wasm_apply_custom_vdf(vdf_text: &str) {
    wasm_entry::apply_custom_vdf(vdf_text);
}

#[cfg(target_arch = "wasm32")]
fn queue_wasm_one_shot(
    bank: &mut I82AudioBank,
    wav: &str,
    base_vol: f32,
    now_secs: f32,
    min_interval: f32,
) {
    if bank.allow_one_shot(wav, now_secs, min_interval) {
        let vol = (base_vol * bank.volume_scale(wav)).clamp(0.0, 1.0);
        let rate = i82_audio::one_shot_speed(wav, now_secs);
        wasm_entry::queue_audio_event_json(format!(
            "{{\"wav\":\"{wav}\",\"vol\":{vol:.3},\"rate\":{rate:.2}}}"
        ));
    }
}

/// 0x10098746, 0x10098813: on foot a stick pressed half way starts a run, a third of the way keeps
/// it going, and there is only one speed.
fn whole_steps(stick: f32, running: bool) -> f32 {
    if stick > if running { 0.3 } else { 0.5 } {
        1.0
    } else if stick < -0.5 {
        -1.0
    } else {
        0.0
    }
}

fn resolve_snapped_look_yaw(look_left: bool, look_right: bool, look_back: bool) -> f32 {
    let side_axis = (look_left as i8 - look_right as i8) as f32;
    if side_axis > 0.5 {
        std::f32::consts::FRAC_PI_2
    } else if side_axis < -0.5 {
        -std::f32::consts::FRAC_PI_2
    } else if look_back {
        std::f32::consts::PI
    } else {
        0.0
    }
}

/// Keyboard pedal travel measured from the retail exe: a press jumps to 0.4 and reaches
/// the floor in 0.3 s; a release falls twice as fast and cuts out below 0.4.
fn ease_key_pedal(pedal: f32, held: bool, dt: f32) -> f32 {
    if held {
        return (pedal.max(0.4) + 2.0 * dt).min(1.0);
    }
    let eased = pedal - 4.0 * dt;
    if eased < 0.4 { 0.0 } else { eased }
}

fn resolve_vehicle_steer_input(
    digital_steer: f32,
    gamepad: Option<(f32, f32, f32, bool, bool, bool, bool)>,
) -> (f32, bool) {
    if digital_steer.abs() >= 0.05 {
        return (digital_steer, false);
    }
    if let Some((_, _, gs, _, _, _, analog)) = gamepad
        && (analog || gs.abs() > 0.05)
    {
        return (gs.clamp(-1.0, 1.0), true);
    }
    (digital_steer, false)
}

/// 0x10153590: one tone while locking, another once locked.
/// How far the view looks aside.
fn head_turn(sim: &ActiveSim) -> f32 {
    let fixed = matches!(sim.cam_mode, CameraMode::Interior | CameraMode::Hood);
    if fixed && sim.session.player_control != ControlMode::OnFoot {
        sim.cockpit_look
    } else {
        sim.look_yaw_offset
    }
}

/// Alarms that sound for as long as they last (0x1014947f), as (voice, sound).
fn alarm_tones(sim: &ActiveSim) -> Vec<(&'static str, &'static str)> {
    let names = [("missile", "clockon3.wav"), ("burning", "ckalarm1.wav")];
    let on = sim.session.alarm_tones();
    names
        .into_iter()
        .zip(on)
        .filter_map(|(n, on)| on.then_some(n))
        .collect()
}

fn lock_tone(sim: &SimSession) -> Option<&'static str> {
    let car = &sim.vehicles[sim.player_vehicle_index()?];
    if !car.is_active() {
        return None;
    }
    if sim.target_lock.locked {
        Some("clockon3.wav")
    } else {
        (sim.target_lock.lock_progress > 0.0).then_some("clockon2.wav")
    }
}

/// Horns and attached darts on every car, as (voice, sound, gain, pan).
const GUN_LOOP_HOLD_SECS: f32 = 0.25;

/// Guns of other cars that sound for as long as they fire.
fn gun_noises(sim: &ActiveSim, ear: Vec3, right: Vec3) -> Vec<(String, String, f32, f32)> {
    let mut out = Vec::new();
    let session = &sim.session;
    let own = (session.player_vehicle_index()).map(|i| session.vehicles[i].id);
    for ((id, wav), (_, fired_at)) in sim.gun_loops.iter().filter(|g| Some(g.0.0) != own) {
        let place = sim
            .session
            .vehicles
            .iter()
            .find(|v| v.id == *id)
            .map_or(*fired_at, |v| v.position);
        let range = i82_audio::SampleDistances::for_wav(wav);
        let (gain, pan) =
            i82_audio::positional_stereo_mix(place, range.min_dist, range.max_dist, ear, right);
        if gain > 0.015 {
            out.push((format!("{wav}_{id}"), wav.clone(), 0.72 * gain, pan));
        }
    }
    // A loop obeys the limit of two copies like any sound (0x101eefae).
    out.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
    let mut copies: HashMap<String, u8> = HashMap::new();
    out.retain(|(_, wav, ..)| {
        let n = copies.entry(wav.clone()).or_default();
        *n += 1;
        *n <= 2
    });
    out
}

fn car_noises(sim: &SimSession, ear: Vec3, right: Vec3) -> Vec<(String, &'static str, f32, f32)> {
    let mut out = Vec::new();
    for v in &sim.vehicles {
        let horn = (!v.destroyed && v.horn_time > 0.0).then_some("vhorn4xx.wav");
        for wav in horn.into_iter().chain(v.dart_sounds()) {
            let mut range = i82_audio::SampleDistances::for_wav(wav);
            if wav == "vfirblaz.wav" {
                // 0x10083f46
                range.min_dist = 5.0;
            }
            let (gain, pan) = i82_audio::positional_stereo_mix(
                v.position,
                range.min_dist,
                range.max_dist,
                ear,
                right,
            );
            if gain > 0.015 {
                out.push((format!("{wav}_{}", v.id), wav, 0.54 * gain, pan));
            }
        }
    }
    out
}

fn player_engine_loop_active(v: &i82_sim::vehicle::VehicleState) -> bool {
    v.engine_running && v.is_active()
}

fn resolve_ignition_transition_wav(
    prev: Option<(u32, bool, f32)>,
    cur: Option<(u32, bool, f32)>,
    start_sound: Option<&str>,
) -> Option<String> {
    let (cid, run, delay) = cur?;
    let was_cranking = prev.is_some_and(|(pid, _, pdel)| pid == cid && pdel > 0.0);
    let was_running = prev.is_some_and(|(pid, prun, _)| pid == cid && prun);
    // Wave 138B: only treat a rising +0xf0 delay as a starter crank when the engine was OFF;
    // timed police siren transitions on an already-running car also write +0xf0 (0.5/1.0 s).
    if delay > 0.0 && !was_cranking && !was_running {
        if run {
            return Some(start_sound.unwrap_or("elg5star.wav").to_ascii_lowercase());
        }
        // 0x1007d84a
        return Some("eexonost.wav".to_string());
    }
    if was_running && !run && delay <= 0.0 {
        return Some("gearwalk.wav".to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bullet_flies_with_its_streak_ahead() {
        let velocity = Vec3::new(30.0, 5.0, -40.0);
        let round = i82_sim::weapons::Projectile {
            id: 1,
            owner_vehicle_id: 1,
            class: WeaponClass::Slug,
            position: Vec3::ONE,
            velocity,
            max_speed: 100.0,
            damage: 10.0,
            splash_radius: 0.0,
            remaining_life: 1.5,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: true,
            flight: Default::default(),
        };
        let pose = flight_pose(&round);
        assert_eq!(pose.translation, Vec3::ONE);
        assert!((pose.rotation * Vec3::Z).dot(velocity.normalize()) > 0.999);
    }

    #[test]
    fn vehicle_handgun_switches_sides_fires_and_holsters_only_for_the_driver() {
        use std::f32::consts::{FRAC_PI_2, PI};
        let mut arm = PovHandgun::default();
        let car = Some(7);
        let cockpit = CameraMode::Interior;
        arm.advance(car, cockpit, 0.0, false, 0.05);
        assert_eq!(arm.side, None);
        arm.advance(car, cockpit, FRAC_PI_2, false, 0.05);
        assert_eq!(arm.side, Some(HandgunSide::Left));
        assert!(arm.draw > 0.0 && arm.draw < 1.0);
        arm.advance(car, cockpit, FRAC_PI_2, true, 0.08);
        assert!(arm.shot_age.is_some());
        arm.advance(car, cockpit, -FRAC_PI_2, false, 0.05);
        assert_eq!(arm.side, Some(HandgunSide::Right));
        assert!(arm.shot_age.is_none());
        arm.advance(car, cockpit, PI, true, 0.05);
        assert_eq!(arm.side, None);
        arm.advance(car, cockpit, 0.0, true, 0.05);
        assert_eq!(arm.side, Some(HandgunSide::Right));
        // Wave 110A: DLL HANDGUN_INTERVAL is 0.45 s (clip 23), so 12 x 0.05 s ticks
        // finish the compressed draw + recoil hold and enter holstering (0 < draw < 1).
        for _ in 0..12 {
            arm.advance(car, cockpit, 0.0, false, 0.05);
        }
        assert!(arm.shot_age.is_none() && arm.draw > 0.0 && arm.draw < 1.0);
        for _ in 0..14 {
            arm.advance(car, cockpit, 0.0, false, 0.05);
        }
        assert_eq!(arm.side, None);
        arm.advance(car, CameraMode::Chase, 0.0, true, 0.05);
        assert_eq!(arm.side, None);
        arm.advance(car, CameraMode::Chase, FRAC_PI_2, true, 0.05);
        assert_eq!(arm.side, Some(HandgunSide::Left));
        arm.advance(None, cockpit, FRAC_PI_2, true, 0.05);
        assert_eq!(arm.side, None);
    }

    #[test]
    fn mirror_starts_with_arena_fog_and_tracks_changes_while_hidden() {
        let mut app = App::new();
        app.insert_resource(RearViewMirrorEnabled(false))
            .add_systems(PostStartup, spawn_rear_view_mirror);
        let night = Color::srgb(0.02, 0.03, 0.08);
        let main = app
            .world_mut()
            .spawn((
                FlyCamera::default(),
                DistanceFog {
                    color: night,
                    ..default()
                },
            ))
            .id();
        app.update();
        let mut mirrors = app
            .world_mut()
            .query_filtered::<Entity, With<RearViewMirrorCamera>>();
        let mirror = mirrors.single(app.world()).unwrap();
        assert_eq!(app.world().get::<DistanceFog>(mirror).unwrap().color, night);

        app.add_systems(Update, sync_rear_view_mirror);
        app.world_mut().entity_mut(main).insert(DistanceFog {
            color: Color::BLACK,
            falloff: FogFalloff::Linear {
                start: 3.0,
                end: 45.0,
            },
            ..default()
        });
        app.update();
        let fog = app.world().get::<DistanceFog>(mirror).unwrap();
        assert_eq!(fog.color, Color::BLACK);
        assert!(matches!(
            fog.falloff,
            FogFalloff::Linear {
                start: 3.0,
                end: 45.0
            }
        ));
    }

    fn skid_sample(z: f32) -> SkidSample {
        SkidSample {
            center: Vec3::new(0.8, 0.05, z),
            surface: 1,
            half_width: Vec3::NEG_X * 0.2,
            distance: 0.0,
        }
    }

    #[test]
    fn skid_ribbons_share_edges_and_roll_over_at_32_segments() {
        let mut strip = SkidStrip::default();
        assert!(!strip.push(skid_sample(0.0), 0.0));
        for i in 1..=32 {
            assert!(strip.push(skid_sample(i as f32), 1.0));
        }
        let mesh = strip.mesh();
        assert_eq!(mesh.count_vertices(), 66);
        let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
        assert_eq!(indices.len(), 192);
        for (i, quad) in indices.as_chunks::<6>().0.iter().enumerate() {
            let a = i * 2;
            assert_eq!(*quad, [a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
        let full = strip.mesh();
        assert!(strip.push(skid_sample(33.0), 2.0));
        let next = strip.mesh();
        assert_eq!(next.count_vertices(), 4);
        assert_eq!(next.indices().unwrap().len(), 6);
        let positions = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() {
            VertexAttributeValues::Float32x3(values) => values.clone(),
            _ => panic!("expected 3D skid vertices"),
        };
        assert_eq!(positions(&full)[64..], positions(&next)[..2]);
        assert_eq!(strip.samples[0].distance, 32.0);
    }

    #[test]
    fn skid_contact_breaks_on_lost_slip_airborne_wheels_and_new_surfaces() {
        let mut car = VehicleState::spawn(
            1,
            1,
            "driver",
            true,
            true,
            i82_sim::vehicle::VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        let ground = |_| i82_sim::world::GroundContact {
            height: 4.0,
            ..default()
        };
        car.speed_mps = 20.0;
        car.skidding = true;
        let marks = |car: &VehicleState| {
            [0, 1, 2, 3].map(|w| SkidSample::from_wheel(car, w, ground).is_some())
        };
        // Of a car from the net only the sum is known.
        assert_eq!(marks(&car), [false, false, true, true]);
        let contact = SkidSample::from_wheel(&car, 2, ground).unwrap();
        assert_eq!(contact.center.y, 4.07);
        // One front tyre alone marks the road where it is.
        car.skidding = false;
        car.wheel_skidding = [true, false, false, false];
        assert_eq!(marks(&car), [true, false, false, false]);
        car.grounded = false;
        assert_eq!(marks(&car), [false; 4]);
        car.grounded = true;
        car.prev_wheel_comp[0] = 0.0;
        assert_eq!(marks(&car), [false; 4]);

        let mut strip = SkidStrip::default();
        assert!(!strip.push(skid_sample(0.0), 0.0));
        assert!(strip.push(skid_sample(1.0), 0.1));
        assert!(!strip.push(
            SkidSample {
                surface: 2,
                ..skid_sample(2.0)
            },
            0.2
        ));
        assert_eq!(strip.samples.len(), 1);
        assert_eq!(strip.samples[0].distance, 0.0);
    }

    #[test]
    fn skid_ribbon_fades_then_despawns_at_ten_seconds() {
        let mut strip = SkidStrip::default();
        strip.push(skid_sample(0.0), 0.0);
        strip.push(skid_sample(1.0), 0.1);
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(strip.mesh());
        let mut app = App::new();
        app.insert_resource(meshes)
            .insert_resource(Time::<()>::default())
            .add_systems(Update, fade_skid_ribbons);
        let entity = app
            .world_mut()
            .spawn((SkidRibbon { born: 0.0 }, Mesh3d(handle.clone())))
            .id();
        for (seconds, alpha) in [(8, 1.0), (9, 0.5), (10, 0.0)] {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_to(std::time::Duration::from_secs(seconds));
            app.update();
            if seconds == 10 {
                assert!(app.world().get::<SkidRibbon>(entity).is_none());
            } else {
                let mesh = app.world().resource::<Assets<Mesh>>().get(&handle).unwrap();
                let Some(VertexAttributeValues::Float32x4(colors)) =
                    mesh.attribute(Mesh::ATTRIBUTE_COLOR)
                else {
                    panic!("missing skid opacity");
                };
                assert!(colors.iter().all(|color| color[3] == alpha));
            }
        }
        assert!(!strip.push(skid_sample(2.0), 10.0));
        assert_eq!(strip.samples.len(), 1);
    }

    #[test]
    fn mirror_viewport_stays_centered_and_in_bounds() {
        for (w, h) in [
            (640, 480),
            (1920, 1080),
            (3440, 1440),
            (393, 852),
            (852, 393),
        ] {
            let vp = rear_view_viewport(UVec2::new(w, h)).unwrap();
            let pos = vp.physical_position;
            let size = vp.physical_size;
            assert_eq!(size.x, 4 * size.y);
            assert!(size.x <= w / 3 && size.y <= h / 7);
            assert!((2 * pos.x + size.x).abs_diff(w) <= 1);
            assert!(pos.y >= 4 && pos.y + size.y < h);
        }
        assert!(rear_view_viewport(UVec2::ZERO).is_none());

        // Wave 76: Interior 3D cockpit places the mirror in the right overhead visor bay,
        // leaving the center 3D G_weapons display unobstructed.
        for (w, h) in [(1280, 720), (1920, 1080), (3440, 1440)] {
            let vp = rear_view_viewport_for_mode(UVec2::new(w, h), CameraMode::Interior).unwrap();
            assert_eq!(vp.physical_size.x, 4 * vp.physical_size.y);
            assert!(vp.physical_position.x >= w / 2 + h * 24 / 100);
            assert!(vp.physical_position.y > h * 14 / 100);
            assert!(vp.physical_position.x + vp.physical_size.x < w);
            assert!(vp.physical_position.y + vp.physical_size.y < h);
        }
    }

    #[test]
    fn wave295_rain_does_not_depend_on_the_picture_rate() {
        for fps in [30., 60., 144., 240.] {
            let frames = (fps * 10.) as u32;
            let mut done = 0;
            let made: usize = (1..=frames)
                .map(|n| vfx_bursts(&mut done, f64::from(n) / fps).count())
                .sum();
            assert!((299..=301).contains(&made), "{fps}: {made}");
        }
    }

    #[test]
    fn wave331_the_chase_camera_backs_out_but_closes_in_at_once() {
        assert_eq!(eased_reach(8., 4., 1. / 60.), 4.);
        assert_eq!(eased_reach(4., 8., 1. / 60.), 5.);
        assert_eq!(eased_reach(4., 8., 0.1), 8.);
    }

    #[test]
    fn wave331_a_half_pressed_stick_keeps_a_run_but_does_not_start_one() {
        assert_eq!(whole_steps(0.4, false), 0.0);
        assert_eq!(whole_steps(0.6, false), 1.0);
        assert_eq!(whole_steps(0.4, true), 1.0);
        assert_eq!(whole_steps(0.2, true), 0.0);
        assert_eq!(whole_steps(-0.4, true), 0.0);
        assert_eq!(whole_steps(-0.6, false), -1.0);
    }

    #[test]
    fn wave292_bodies_lie_for_fifteen_seconds() {
        assert_eq!(body_fate(true, 14.), BodyFate::Lies);
        assert_eq!(body_fate(false, 4.), BodyFate::LeftBehind);
        assert_eq!(body_fate(true, 15.), BodyFate::Hidden);
        assert_eq!(body_fate(false, 20.), BodyFate::Gone);
    }

    #[test]
    fn independent_rig_clocks_keep_striding_during_recoil() {
        let mut local = PedRig::default();
        let mut remote = PedRig {
            peer_id: Some(1),
            ..default()
        };
        local.advance(1, Vec3::Z * 4.62, 0.0, 0.1);
        remote.advance(1, Vec3::NEG_Z * 1.03, 0.0, 0.1);
        assert_eq!((local.clip, remote.clip), (6, 7));
        local.advance(5, Vec3::Z * 4.62, 0.0, 0.1);
        assert!(local.recoil.is_some() && local.phase > remote.phase);
        assert_eq!(local.clip, 6);
        remote.advance(3, Vec3::X * 8.6, 0.0, 0.01);
        assert_eq!(remote.clip, 4);
        assert!(remote.phase < 0.02 && remote.recoil.is_none());
        remote.advance(6, Vec3::ZERO, 0.0, 0.01);
        assert_eq!(remote.clip, 15);
    }

    #[test]
    fn wave59_keybindings_json_roundtrip_and_file_persistence() {
        let kb = KeyBindings {
            accelerate: KeyCode::ArrowUp,
            fire: KeyCode::KeyF,
            exit_enter: KeyCode::KeyE,
            map: KeyCode::Tab,
            ..Default::default()
        };
        let json = kb.to_json();
        let mut parsed = KeyBindings::default();
        parsed.apply_json(&json);
        assert_eq!(parsed.accelerate, KeyCode::ArrowUp);
        assert_eq!(parsed.fire, KeyCode::KeyF);
        assert_eq!(parsed.exit_enter, KeyCode::KeyE);
        assert_eq!(parsed.map, KeyCode::Tab);

        // Retail bindings.def Numpad driving/combat keys round-trip cleanly.
        let numpad_kb = KeyBindings {
            accelerate: KeyCode::Numpad8,
            brake: KeyCode::Numpad2,
            steer_left: KeyCode::Numpad4,
            steer_right: KeyCode::Numpad6,
            cycle_weapon: KeyCode::NumpadEnter,
            ..Default::default()
        };
        let mut parsed_np = KeyBindings::default();
        parsed_np.apply_json(&numpad_kb.to_json());
        assert_eq!(parsed_np.accelerate, KeyCode::Numpad8);
        assert_eq!(parsed_np.brake, KeyCode::Numpad2);
        assert_eq!(parsed_np.steer_left, KeyCode::Numpad4);
        assert_eq!(parsed_np.steer_right, KeyCode::Numpad6);
        assert_eq!(parsed_np.cycle_weapon, KeyCode::NumpadEnter);

        #[cfg(not(target_arch = "wasm32"))]
        {
            let tmp = std::env::temp_dir().join("open82_wave59_bindings_test.json");
            kb.save_to_file(&tmp).expect("save bindings_open82.json");
            let loaded = KeyBindings::load_from_file(&tmp).expect("load bindings_open82.json");
            let _ = std::fs::remove_file(&tmp);
            assert_eq!(loaded.accelerate, KeyCode::ArrowUp);
            assert_eq!(loaded.fire, KeyCode::KeyF);
            assert_eq!(loaded.exit_enter, KeyCode::KeyE);
            assert_eq!(loaded.map, KeyCode::Tab);
        }
    }

    #[test]
    fn every_key_in_the_list_is_saved_and_read_back() {
        use crate::shell::state::{KEYBIND_LABELS, get_keybind, set_keybind};
        for (id, _) in KEYBIND_LABELS {
            let mut kb = KeyBindings::default();
            set_keybind(&mut kb, id, KeyCode::Backquote);
            let mut read = KeyBindings::default();
            read.apply_json(&kb.to_json());
            assert_eq!(get_keybind(&read, id), KeyCode::Backquote, "{id}");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn mall_windows_bring_their_own_shatter_animation() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&dir).unwrap();
        for n in 1..=4 {
            let model = resolve_sbx_bytes(&format!("a_mlgwl{n}.six"), &vfs).unwrap();
            let model = SbxModel::parse(&model).unwrap();
            assert!((0.9..1.6).contains(&collapse_duration(&model)), "{n}");
            // Authored to fall against the impulse, which points at the car.
            assert!(shatter_side(&model) < 0.0, "{n}: {}", shatter_side(&model));
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn a_far_chase_camera_stays_in_front_of_a_hill() {
        use i82_formats::mrm::MrmTerrain;
        use i82_sim::modes::GameMode;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&dir).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            None,
            GameMode::KillFest,
            true,
        );
        let world = &sim.world;
        let height = |p: Vec3| world.terrain.sample_height(p.x, p.z);
        let clear = |a: Vec3, b: Vec3| {
            (12..=40).all(|i| {
                let p = a.lerp(b, i as f32 / 40.);
                height(p).is_none_or(|h| h <= p.y + 0.3)
            })
        };
        let mut shortened = 0;
        for car in &sim.vehicles {
            let pivot = car.position + Vec3::Y * 1.2;
            for turn in 0..16 {
                let away = Quat::from_rotation_y(turn as f32 * 0.39) * Vec3::new(0., 4., 26.);
                let eye = in_front_of_hills(world, pivot, pivot + away);
                assert!(clear(pivot, eye));
                shortened += i32::from(eye != pivot + away);
            }
        }
        assert!(shortened > 0, "no hill was tried");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave226_chase_camera_does_not_collapse_on_m10_ramps() {
        use i82_formats::mrm::MrmTerrain;
        use i82_sim::modes::GameMode;

        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).unwrap();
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
        let pidx = sim.player_vehicle_index().unwrap();
        let ramps: Vec<_> = sim
            .world
            .mesh_colliders
            .iter()
            .filter(|m| m.is_support && m.max_y - m.min_y > 8.0 && !m.floor_tris.is_empty())
            .map(|m| {
                let mid = |t: &i82_sim::world::MeshTri| (t.a + t.b + t.c) / 3.0;
                let by_y = |a: &Vec3, b: &Vec3| a.y.total_cmp(&b.y);
                let lo = m.floor_tris.iter().map(mid).min_by(by_y).unwrap();
                let hi = m.floor_tris.iter().map(mid).max_by(by_y).unwrap();
                (m.name.clone(), lo, hi)
            })
            .collect();
        assert!(!ramps.is_empty(), "m10 must have driveable ramps");
        let mut bad = Vec::new();
        for (name, lo, hi) in ramps {
            let dir = Vec3::new(hi.x - lo.x, 0.0, hi.z - lo.z).normalize_or(Vec3::Z);
            for (speed, side) in [20.0, 30.0, 40.0]
                .into_iter()
                .flat_map(|speed| [-4.0, 0.0, 4.0].map(|side| (speed, side)))
            {
                let mut start = lo - dir * 20.0 + dir.cross(Vec3::Y) * side;
                start.y = sim.world.sample_ground(start + Vec3::Y * 4.0).height + 1.0;
                let v = &mut sim.vehicles[pidx];
                v.position = start;
                v.rotation = Quat::from_rotation_y(dir.x.atan2(dir.z));
                v.velocity = dir * speed;
                // A skirt brushed for less than a tenth of a second is no collapse.
                let mut near = Vec::new();
                for tick in 0..150 {
                    let _ = sim.step(FIXED_DT, &PlayerCommand::default());
                    let v = &sim.vehicles[pidx];
                    let pivot = v.position + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
                    let (cam, _) = chase_camera_pose(&sim, CameraMode::Chase);
                    let arm = cam - pivot;
                    // A blocked centre sightline is a real obstruction and may pull the camera in.
                    let clear = sim
                        .world
                        .camera_ray_fraction(pivot, pivot + arm.normalize_or_zero() * 6.5)
                        .is_none();
                    if arm.length() < 1.4 && clear {
                        near.push(format!(
                            "{name} speed {speed} side {side} tick {tick}: {:.2} m at {:?}",
                            arm.length(),
                            v.position
                        ));
                    } else {
                        near.clear();
                    }
                    if near.len() >= 8 {
                        bad.append(&mut near);
                    }
                }
            }
        }
        assert!(bad.is_empty(), "camera collapsed:\n{}", bad.join("\n"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave68_chase_camera_pulls_in_front_of_obstructing_wall_and_a02_canopy() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        use i82_formats::mrm::{MrmBounds, MrmTerrain};
        use i82_sim::world::{SimWorld, SolidBoxCollider};

        let terrain = MrmTerrain {
            version: 1,
            bounds: MrmBounds {
                x0: 0,
                z0: 0,
                x1: 4096,
                z1: 4096,
            },
            textures: vec![],
            tiles: vec![],
            normal_count: 0,
            normal_table: vec![],
            splines: vec![],
            spline_flags: vec![],
        };
        let mut world = SimWorld::from_arena(
            "flat",
            &Default::default(),
            terrain,
            &MemoryOverlayProvider::new(),
        );
        // Solid wall 4 m behind the car along -Z, extending from y=0..6 m.
        world.box_colliders.push(SolidBoxCollider {
            center: Vec3::new(100.0, 3.0, 96.0),
            half_extents: Vec3::new(6.0, 3.0, 0.6),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 6.1,
        });
        let pivot = Vec3::new(100.0, 1.5, 100.0);
        let desired = Vec3::new(100.0, 3.0, 91.5);
        let clamped = clamp_camera_against_world(&world, pivot, desired);
        assert!(
            clamped.z > 96.6,
            "chase camera must pull strictly in front of the obstructing wall at z=96.6, got {clamped:?}"
        );

        // A wall the car scrapes along pushes the camera no further than its own width.
        world.box_colliders[0] = SolidBoxCollider {
            center: Vec3::new(101.0, 3.0, 100.0),
            half_extents: Vec3::new(0.7, 3.0, 40.0),
            rotation: Quat::IDENTITY,
            inv_rotation: Quat::IDENTITY,
            bounding_radius_xz: 40.1,
        };
        let beside = clamp_camera_against_world(&world, pivot, desired);
        assert!(
            beside.distance(desired) < 0.35 && beside.z == desired.z,
            "pulled in to {beside:?}"
        );

        // If local game data is available, verify a02's spawn camera clears the awning behind spawn.
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if game_dir.exists()
            && let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir)
            && let Ok(msa_bytes) = vfs.read_bytes("a02.msa")
            && let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes))
            && let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file)
            && let Ok(mrm) = MrmTerrain::parse(&mrm_bytes)
        {
            let sim = SimSession::from_arena_with_mode(
                "a02.msa",
                &msa,
                mrm,
                &vfs,
                Some("a02car.vdf"),
                i82_sim::modes::GameMode::KillFest,
                true,
            );
            let v = &sim.vehicles[0];
            let pivot = v.position + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
            let (clamped, _) = chase_camera_pose(&sim, CameraMode::Chase);
            assert!(
                sim.world.camera_ray_fraction(pivot, clamped).is_none(),
                "a02 clamped chase camera center sightline must not cross canopy/awning geometry"
            );
            let low_off = Vec3::Y * -0.65;
            assert!(
                sim.world
                    .camera_ray_fraction(pivot + low_off, clamped + low_off)
                    .is_none(),
                "a02 clamped chase camera lower frustum ray must not cross mobile home awning"
            );
            assert!(
                sim.world
                    .resolve_horizontal_collision(clamped, 0.45, 0.85)
                    .is_none(),
                "a02 clamped chase camera eye must not lie inside any building/canopy collider"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave68_client_t17_camera_host_replay_and_live_teleport_beacon() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("t17.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut sim = SimSession::from_arena_with_mode(
            "t17.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            true,
        );
        sim.mission_runtime
            .as_mut()
            .expect("t17 mission runtime")
            .present_scenes();
        let mut scene = scene::Scene::default();
        let mut mode = CameraMode::Interior;
        let (mut scenes, mut shots) = (0, 0);
        let mut saw_beacon = false;
        let ufo_idx = sim.vehicles.iter().position(|v| {
            v.mission_driver.as_deref() == Some("ALEXUFO")
                || v.spec.name.eq_ignore_ascii_case("ALEXUFO")
        });
        for t in 0..12_000 {
            let mut cmd = i82_sim::PlayerCommand::default();
            // t17 starts on foot; once the intro allows boarding, walk to vehicles[0] and tap [X]
            // near the door so the script launches the Solarzano UFO encounter and reveals Objective 1.
            if sim.player_control == ControlMode::OnFoot && scenes > 0 {
                let d = (sim.vehicles[0].position - sim.pedestrian.position).with_y(0.0);
                cmd.pedestrian.turn_yaw = (d.x.atan2(d.z) - sim.pedestrian.yaw) / i82_sim::FIXED_DT;
                cmd.pedestrian.move_forward = if d.length() > 2.2 { 1.0 } else { 0.0 };
                cmd.pedestrian.sprint = true;
                cmd.toggle_exit_enter = d.length() < 4.5 && t % 8 == 0;
            }
            let events = sim.step(i82_sim::FIXED_DT, &cmd);
            let rt = sim.mission_runtime.as_mut().unwrap();
            if events
                .iter()
                .any(|e| matches!(e, SimEvent::MissionVo { .. }))
            {
                rt.voice_length(0.5);
            }
            let before = scene.playing();
            scene.after_step(rt, &mut mode, i82_sim::FIXED_DT);
            if scene.playing() {
                assert_eq!(mode, CameraMode::Chase);
            } else if before {
                assert_eq!(mode, CameraMode::Interior);
                scenes += 1;
            }
            shots += usize::from(scene.camera(1.).is_some());
            if let Some(beacon) = sim.active_mission_beacon() {
                saw_beacon = true;
                assert!(beacon.length() > 10.0 && beacon.is_finite());
                if let Some(ui) = ufo_idx {
                    assert!(
                        beacon.distance(sim.vehicles[ui].position) < 25.0,
                        "t17 initial mission beacon must track live ALEXUFO target position"
                    );
                }
                if scenes > 0 && sim.player_control != ControlMode::OnFoot {
                    break;
                }
            }
        }
        assert!(
            scenes > 0 && shots > 80,
            "the t17 intro must show its camera and end by itself"
        );
        assert!(
            sim.player_control != ControlMode::OnFoot,
            "Taurus must walk over and board vehicles[0] during t17 replay"
        );
        assert!(
            saw_beacon,
            "t17 must expose a live active mission beacon tracking ALEXUFO after boarding"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave71_unshipped_retail_assets_guarded_and_all_other_msa_deps_exist_in_vfs() {
        assert!(is_unshipped_retail_asset("bdesertc.wav"));
        assert!(is_unshipped_retail_asset("ASEWERAM.WAV"));
        assert!(is_unshipped_retail_asset("cccameo1.tga"));
        assert!(is_unshipped_retail_asset("ctpanam1.tga"));
        assert!(is_unshipped_retail_asset("bvpitdef.sbx"));
        assert!(is_unshipped_retail_asset("a_mitnt2.sbx"));
        assert!(!is_unshipped_retail_asset("adesertd.wav"));

        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let mut checked_arenas = 0usize;
        let mut checked_env_sounds = 0usize;
        for name in vfs.list_files() {
            if !name.to_ascii_lowercase().ends_with(".msa") {
                continue;
            }
            let Ok(bytes) = vfs.read_bytes(&name) else {
                continue;
            };
            let Ok(msa) = parse_msa(&decode_i82_text(&bytes)) else {
                continue;
            };
            checked_arenas += 1;
            for es in &msa.env_sounds {
                let file = es.file.trim();
                if file.is_empty() || is_unshipped_retail_asset(file) {
                    continue;
                }
                assert!(
                    vfs.exists(file),
                    "Wave 71B: retail {name} env_sound {file} missing from VFS (would 404 in browser)"
                );
                checked_env_sounds += 1;
            }
        }
        assert!(
            checked_arenas >= 34,
            "expected >= 34 retail .msa arenas, checked {checked_arenas}"
        );
        assert!(
            checked_env_sounds >= 10,
            "expected >= 10 shipped .msa env_sounds verified, checked {checked_env_sounds}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave74_race_restart_and_return_to_tape1_reload_parity() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        // Switching a01 between Race and KillFest in solo requires a clean reload so
        // MissionRuntime + on-foot spawn match the target mode; m10 and MP rooms do not.
        assert!(mode_switch_requires_mission_reload(
            "a01.msa",
            false,
            GameMode::Race,
            GameMode::KillFest,
            false
        ));
        assert!(mode_switch_requires_mission_reload(
            "a01.msa",
            true,
            GameMode::KillFest,
            GameMode::Race,
            false
        ));
        assert!(!mode_switch_requires_mission_reload(
            "a01.msa",
            false,
            GameMode::Race,
            GameMode::Race,
            false
        ));
        assert!(!mode_switch_requires_mission_reload(
            "m10.msa",
            false,
            GameMode::Race,
            GameMode::KillFest,
            false
        ));
        assert!(!mode_switch_requires_mission_reload(
            "a01.msa",
            false,
            GameMode::Race,
            GameMode::KillFest,
            true
        ));

        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("a01.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm_race1) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let Ok(mrm_race2) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let Ok(mrm_tape1) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };

        // 1) Initial a01 Race session: in vehicle, Race runtime active, no MissionRuntime.
        let mut race_sim = SimSession::from_arena_with_mode(
            "a01.msa",
            &msa,
            mrm_race1,
            &vfs,
            None,
            GameMode::Race,
            true,
        );
        assert!(race_sim.mission_runtime.is_none());
        assert!(race_sim.mode_runtime.race.is_some());
        assert!(matches!(race_sim.player_control, ControlMode::InVehicle(_)));
        for _ in 0..40 {
            let _ = race_sim.step(FIXED_DT, &PlayerCommand::default());
        }

        // 2) Restart Race on a01: fresh Race runtime, still InVehicle, still no MissionRuntime.
        let restarted = SimSession::from_arena_with_mode(
            "a01.msa",
            &msa,
            mrm_race2,
            &vfs,
            None,
            GameMode::Race,
            true,
        );
        assert!(restarted.mission_runtime.is_none());
        assert!(restarted.mode_runtime.race.is_some());
        assert!(matches!(
            restarted.player_control,
            ControlMode::InVehicle(_)
        ));
        assert_eq!(restarted.sim_time, 0.0);

        // 3) Return to Training Tape 1 (a01 KillFest): MissionRuntime restored & OnFoot beside USERcar.
        let tape1 = SimSession::from_arena_with_mode(
            "a01.msa",
            &msa,
            mrm_tape1,
            &vfs,
            None,
            GameMode::KillFest,
            true,
        );
        assert!(tape1.mission_runtime.is_some());
        assert!(tape1.mode_runtime.race.is_none());
        assert_eq!(tape1.player_control, ControlMode::OnFoot);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn the_chase_camera_stays_out_of_a_car_that_leans_on_a_rock() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("t12.msa").unwrap())).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            None,
            GameMode::KillFest,
            true,
        );
        let spec = &sim.vehicles[0].spec;
        let (mut hidden, mut total) = (0, 0);
        for i in 0..40 * 40 * 8 {
            let at = Vec3::new(
                1600.0 + (i % 40) as f32 * 2.0,
                0.0,
                1580.0 + (i / 40 % 40) as f32 * 2.0,
            );
            let Some(height) = sim.world.terrain.sample_height(at.x, at.z) else {
                continue;
            };
            let ground = sim.world.sample_ground(at.with_y(height + 1.0));
            let heading = (i / 1600) as f32 * std::f32::consts::FRAC_PI_4;
            let rot =
                Quat::from_rotation_arc(Vec3::Y, ground.normal) * Quat::from_rotation_y(heading);
            let pos = at.with_y(height + 0.1);
            let (raw, _) = retail_chase_view(
                spec,
                pos,
                rot,
                {
                    let f = rot * Vec3::Z;
                    f.x.atan2(f.z)
                },
                0.1745,
            );
            let pivot = pos + Vec3::Y * (spec.half_height * 0.78 + 0.30);
            let eye = clamp_camera_against_world(&sim.world, pivot, raw);
            total += 1;
            if inside_car(spec, pos, rot, eye) {
                hidden += 1;
                let (eye, target) = view_from_above(&sim.world, spec, pos, rot, raw);
                assert!(!inside_car(spec, pos, rot, eye), "{pos} {heading}");
                assert!(eye.distance(target) > 3.0, "{pos} {heading}");
            }
        }
        println!("CAMERA {hidden} of {total}");
        assert!(hidden > 0);
    }

    #[test]
    fn a_wall_cannot_make_the_view_from_above_flicker() {
        let mut left = 0.0;
        left = from_above_left(left, 0.5, 0.01);
        assert_eq!(left, 0.0, "close is not enough to start it");
        for clear in [0.2, 0.9, 0.2, 1.4, 5.0, 0.2, 5.0] {
            left = from_above_left(left, clear, 0.05);
            assert!(left >= 1.0, "{clear}");
        }
        for _ in 0..20 {
            left = from_above_left(left, 5.0, 0.05);
        }
        assert_eq!(left, 0.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave195_all_34_retail_arenas_spawn_stable_with_clear_camera() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let arenas = i82_sim::catalog::scan_arenas(&vfs);
        assert!(
            arenas.len() >= 34,
            "expected all 34 retail arenas, found {}",
            arenas.len()
        );
        let low_off = Vec3::Y * -0.65;
        let mut anomalies = Vec::new();
        for arena in &arenas {
            let msa_name = format!("{}.msa", arena.id);
            let Ok(msa_bytes) = vfs.read_bytes(&msa_name) else {
                anomalies.push(format!("{msa_name}: missing msa"));
                continue;
            };
            let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
                anomalies.push(format!("{msa_name}: msa parse error"));
                continue;
            };
            let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
                anomalies.push(format!("{msa_name}: missing mrm {}", msa.terrain_file));
                continue;
            };
            let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
                anomalies.push(format!("{msa_name}: mrm parse error"));
                continue;
            };
            let mut sim = SimSession::from_arena_with_mode(
                &msa_name,
                &msa,
                mrm,
                &vfs,
                None,
                GameMode::KillFest,
                true,
            );
            let (cam_pos, cam_target) = chase_camera_pose(&sim, CameraMode::Chase);
            if !cam_pos.is_finite() || !cam_target.is_finite() {
                anomalies.push(format!("{msa_name}: non-finite chase camera"));
            }
            let pivot = if let Some(pidx) = sim.player_vehicle_index() {
                let v = &sim.vehicles[pidx];
                v.position + Vec3::Y * (v.spec.half_height * 0.78 + 0.30)
            } else {
                sim.pedestrian.position + Vec3::Y * 1.45
            };
            if let Some(hit) = sim.world.camera_ray_fraction(pivot, cam_pos) {
                anomalies.push(format!(
                    "{msa_name}: center camera ray blocked at t={hit:.3}"
                ));
            }
            if let Some(hit) = sim
                .world
                .camera_ray_fraction(pivot + low_off, cam_pos + low_off)
            {
                anomalies.push(format!(
                    "{msa_name}: lower camera ray blocked at t={hit:.3}"
                ));
            }
            if sim.player_vehicle_index().is_none()
                && let Some(v) = sim.vehicles.iter().find(|v| {
                    let p = v.rotation.inverse() * (cam_pos - v.position);
                    p.cmpge(v.spec.bbox_min).all() && p.cmple(v.spec.bbox_max).all()
                })
            {
                anomalies.push(format!(
                    "{msa_name}: on-foot spawn camera inside {}",
                    v.spec.name
                ));
            }
            for _ in 0..60 {
                let _ = sim.step(FIXED_DT, &PlayerCommand::default());
            }
            let ppos = sim.player_position();
            if !ppos.is_finite() {
                anomalies.push(format!("{msa_name}: non-finite player pos after 60 ticks"));
                continue;
            }
            if let Some(th) = sim.world.terrain.sample_height(ppos.x, ppos.z)
                && ppos.y < th - 25.0
            {
                anomalies.push(format!(
                    "{msa_name}: player fell below terrain (y={:.1} vs terrain={th:.1})",
                    ppos.y
                ));
            }
        }
        assert!(
            anomalies.is_empty(),
            "Retail 34-arena audit anomalies:\n{}",
            anomalies.join("\n")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave200_all_19_trip_and_training_missions_run_slc_vm_120_ticks_cleanly() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        const MISSIONS: &[&str] = &[
            "a01", "a02", "t01", "t03", "t04", "t05", "t06", "t07", "t08", "t09", "t11", "t12",
            "t14", "t16", "t17", "t21", "t23", "t24", "t25",
        ];
        let mut anomalies = Vec::new();
        for &code in MISSIONS {
            let msa_name = format!("{code}.msa");
            let Ok(msa_bytes) = vfs.read_bytes(&msa_name) else {
                anomalies.push(format!("{code}: missing {msa_name}"));
                continue;
            };
            let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
                anomalies.push(format!("{code}: msa parse error"));
                continue;
            };
            let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
                anomalies.push(format!("{code}: missing {}", msa.terrain_file));
                continue;
            };
            let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
                anomalies.push(format!("{code}: mrm parse error"));
                continue;
            };
            let mut sim = SimSession::from_arena_with_mode(
                &msa_name,
                &msa,
                mrm,
                &vfs,
                None,
                GameMode::KillFest,
                true,
            );
            if sim.mission_runtime.is_none() {
                anomalies.push(format!("{code}: MissionRuntime failed to initialize"));
                continue;
            }
            for _ in 0..120 {
                let _ = sim.step(FIXED_DT, &PlayerCommand::default());
            }
            if !sim.player_position().is_finite() {
                anomalies.push(format!("{code}: non-finite player pos after 120 SLC ticks"));
            }
            for v in &sim.vehicles {
                if !v.position.is_finite() || !v.velocity.is_finite() {
                    anomalies.push(format!(
                        "{code}: non-finite vehicle {} after 120 ticks",
                        v.spec.name
                    ));
                }
            }
        }
        assert!(
            anomalies.is_empty(),
            "Retail 19-mission SLC VM audit anomalies:\n{}",
            anomalies.join("\n")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave201_all_42_retail_wdfs_load_mount_and_fire_cleanly() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let garage = i82_sim::catalog::build_garage_catalog(&vfs, Some(&game_dir));
        assert!(
            garage.weapons.len() >= 42,
            "expected all 42 shipped retail .wdf items, got {}",
            garage.weapons.len()
        );
        let Ok(msa_bytes) = vfs.read_bytes("m10.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            true,
        );
        let mut anomalies = Vec::new();
        let lightning = garage
            .vehicles
            .iter()
            .find(|v| v.vdf.eq_ignore_ascii_case("litstock.vdf"))
            .unwrap_or(&garage.vehicles[0]);
        for w in &garage.weapons {
            let wdf_name = format!("{}.wdf", w.file_stem);
            if !vfs.exists(&wdf_name) {
                anomalies.push(format!("{wdf_name}: missing from VFS"));
                continue;
            }
            let mut editor = crate::shell::garage::GarageEditorState::default();
            editor.load_vehicle(lightning, &garage, false);
            editor.placements.clear();
            let space_name = match w.item_type {
                0 => "FrontSpace",
                1 => "IntSpace1",
                _ => "IntSpace1",
            };
            editor.placements.push(crate::shell::garage::PlacedPart {
                space_name: space_name.to_string(),
                part_id: w.id.clone(),
                x: 0,
                y: 0,
            });
            let vdf_text = editor.build_vdf_text(lightning, &garage.vehicles, &garage, false);
            if !sim.set_player_custom_vdf(&vdf_text, &vfs) {
                anomalies.push(format!("{wdf_name}: set_player_custom_vdf returned false"));
                continue;
            }
            let cmd = PlayerCommand {
                vehicle: i82_sim::vehicle::VehicleInput {
                    throttle: 0.4,
                    fire: true,
                    use_special: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            for _ in 0..12 {
                let _ = sim.step(FIXED_DT, &cmd);
            }
            if !sim.player_position().is_finite() {
                anomalies.push(format!("{wdf_name}: non-finite player pos after firing"));
            }
            for p in &sim.projectiles {
                if !p.position.is_finite() || !p.velocity.is_finite() {
                    anomalies.push(format!("{wdf_name}: non-finite projectile"));
                }
            }
            for h in &sim.hazards {
                if !h.position.is_finite() {
                    anomalies.push(format!("{wdf_name}: non-finite hazard"));
                }
            }
        }
        assert!(
            anomalies.is_empty(),
            "Retail 42-.wdf weapon/special audit anomalies:\n{}",
            anomalies.join("\n")
        );
    }

    #[test]
    fn wave77_paint_loaded_tracks_late_vfs_arrival() {
        let overlay = i82_vfs::MemoryOverlayProvider::new();
        assert!(paint_override_ready_in_vfs(None, &overlay));
        assert!(paint_override_ready_in_vfs(Some(""), &overlay));
        assert!(
            paint_override_ready_in_vfs(Some("cccameo1.tga"), &overlay),
            "unshipped retail paint refs must not loop waiting forever"
        );
        assert!(
            !paint_override_ready_in_vfs(Some("colight2.tga"), &overlay),
            "alt paint not yet downloaded must report not ready so visuals re-mesh on arrival"
        );
        overlay.insert("colight2.tga", vec![0u8; 32]);
        assert!(paint_override_ready_in_vfs(Some("colight2.tga"), &overlay));
    }

    #[test]
    fn wave81_synthetic_vdf_names_skip_http_fetch() {
        assert!(is_synthetic_runtime_vdf("custom_preconfig a.vdf"));
        assert!(is_synthetic_runtime_vdf("CUSTOM_MYCAR.VDF"));
        assert!(is_synthetic_runtime_vdf("remote_107.vdf"));
        assert!(!is_synthetic_runtime_vdf("litstock.vdf"));
        assert!(!is_synthetic_runtime_vdf("cusstock.vdf"));
        assert!(!is_synthetic_runtime_vdf("custom_map.msa"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave81_pending_mp_welcome_buffer_replays_peers_and_bots_after_arena_switch() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            true,
        );

        let mut buf = PendingMpWelcomeBuffer {
            local_peer_id: Some(101),
            local_team: Some(0),
            team_count: Some(0),
            mp_ai_config: Some((2, 1, false)),
            mp_status: Some("MP: Wave81 Golf MP (2 | 12ms)".to_string()),
            ..Default::default()
        };
        buf.peers.insert(
            100,
            PendingRemotePeer {
                id: 100,
                name: "HostDriver".to_string(),
                team: 0,
                vehicle: "custom_preconfig a.vdf".to_string(),
                paint: None,
                pos: Vec3::new(2040.0, 20.0, 2040.0),
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::new(2040.0, 20.0, 2040.0),
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        buf.peers.insert(
            1001,
            PendingRemotePeer {
                id: 1001,
                name: "Stubbs".to_string(),
                team: 0,
                vehicle: "litstock.vdf".to_string(),
                paint: None,
                pos: Vec3::new(2060.0, 20.0, 2040.0),
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::new(2060.0, 20.0, 2040.0),
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        buf.peers.insert(
            102,
            PendingRemotePeer {
                id: 102,
                name: "Leaver".to_string(),
                team: 0,
                vehicle: "litstock.vdf".to_string(),
                paint: None,
                pos: Vec3::ZERO,
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::ZERO,
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        buf.remove_peer(102);
        buf.peer_visuals.insert(100, (0.0, 8, 0, 0));

        let missing = buf.flush_into_session(&mut session, &vfs, &HashMap::new(), &HashSet::new());
        assert!(buf.is_empty());
        assert!(
            missing.is_empty(),
            "synthetic custom_preconfig a.vdf must not queue a stock HTTP VDF fetch: {missing:?}"
        );
        assert_eq!(session.local_peer_id, Some(101));
        let snap = session.hud_snapshot();
        let names: Vec<&str> = snap.scores.iter().map(|r| r.player_name.as_str()).collect();
        assert!(
            names.contains(&"HostDriver"),
            "Host missing from Guest scoreboard: {names:?}"
        );
        assert!(
            names.contains(&"Stubbs"),
            "MP Bot missing from Guest scoreboard: {names:?}"
        );
        assert!(
            !names.contains(&"Leaver"),
            "Removed peer ghost-spawned: {names:?}"
        );
        assert!(
            !names.iter().any(|n| n.contains("Greens-Queen")),
            "Parked golf cart leaked into Guest scoreboard: {names:?}"
        );
        assert!(
            session
                .vehicles
                .iter()
                .find(|v| v.id == 100)
                .is_some_and(|v| v.siren_active() && v.siren_on),
            "buffered peer visual siren flag must activate siren_active() and siren_on on flush"
        );
    }

    #[test]
    fn wave81_pending_mp_welcome_buffer_clears_on_leave_and_arena_switch() {
        let mut buf = PendingMpWelcomeBuffer::default();
        buf.peers.insert(
            1,
            PendingRemotePeer {
                id: 1,
                name: "Host".to_string(),
                team: 0,
                vehicle: "litstock.vdf".to_string(),
                paint: None,
                pos: Vec3::ZERO,
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::ZERO,
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        buf.broken_props.push((7, Vec3::Y));
        buf.hazards.push(PendingRemoteHazard {
            peer_id: 1,
            kind: i82_sim::weapons::HazardKind::OilSlick,
            pos: Vec3::ZERO,
            radius: 3.0,
            damage: 0.0,
            ttl_sec: Some(10.0),
        });
        buf.on_arena_switch();
        assert!(buf.broken_props.is_empty());
        assert!(buf.hazards.is_empty());
        assert!(buf.peers.contains_key(&1));

        buf.on_leave_mp();
        assert!(buf.peers.is_empty());
        assert!(buf.peer_visuals.is_empty());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave82_remote_vdf_updates_scoreboard_vehicle_name_and_cdf_remesh_trigger() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));

        // Simulate Guest upserting two MP bots before their stock VDF/CDF assets finish downloading:
        // initial upsert falls back to clightng.cdf / Lightning display name while storing vdf_file.
        session.upsert_remote_peer_state(
            1000,
            "Stubbs".to_string(),
            0,
            "clystock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        session.upsert_remote_peer_state(
            1001,
            "The A Group".to_string(),
            0,
            "panstock.vdf".to_string(),
            None,
            Vec3::new(2060.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2060.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        let initial_cdf_stubbs = session
            .vehicles
            .iter()
            .find(|v| v.id == 1000)
            .expect("Stubbs vehicle")
            .spec
            .cdf_file
            .clone();

        // Once stock VDF+CDF arrive, apply & sync scoreboard names.
        assert!(session.try_apply_remote_vdf_by_name(1000, "clystock.vdf", &vfs));
        sync_remote_score_vehicle_name(&mut session, 1000);
        assert!(session.try_apply_remote_vdf_by_name(1001, "panstock.vdf", &vfs));
        sync_remote_score_vehicle_name(&mut session, 1001);

        let updated_cdf_stubbs = session
            .vehicles
            .iter()
            .find(|v| v.id == 1000)
            .expect("Stubbs vehicle")
            .spec
            .cdf_file
            .clone();
        assert_ne!(
            initial_cdf_stubbs.to_ascii_lowercase(),
            updated_cdf_stubbs.to_ascii_lowercase(),
            "late VDF/CDF load must change cdf_file so SimVehicleVisual triggers 3D re-mesh"
        );

        let snap = session.hud_snapshot();
        let stubbs_row = snap
            .scores
            .iter()
            .find(|r| r.player_name == "Stubbs")
            .expect("Stubbs row");
        let agroup_row = snap
            .scores
            .iter()
            .find(|r| r.player_name == "The A Group")
            .expect("The A Group row");
        assert!(
            stubbs_row.vehicle_name.contains("Clydesdale"),
            "Stubbs scoreboard vehicle_name must update to Phaedra Clydesdale, got {:?}",
            stubbs_row.vehicle_name
        );
        assert!(
            agroup_row.vehicle_name.contains("Pan Am"),
            "The A Group scoreboard vehicle_name must update to Potomac Pan Am, got {:?}",
            agroup_row.vehicle_name
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave85_custom_vdf_peers_guard_prevents_stock_vdf_weapon_clobber() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));

        let custom_vdf = "\
Vehicle_Object
Vehicle_Data {
\tVariant_Name = Preconfig A
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t\tTop {
\t\t\tName = Heavy_Machine_Gun
\t\t\tX = 2
\t\t\tY = 1
\t\t}
\t}
}";
        let mut custom_peers = HashSet::new();
        custom_peers.insert(100);
        let mut buf = PendingMpWelcomeBuffer::default();
        buf.peers.insert(
            100,
            PendingRemotePeer {
                id: 100,
                name: "GrantHost".to_string(),
                team: 0,
                vehicle: "litstock.vdf".to_string(),
                paint: Some("lit02.tga".to_string()),
                pos: Vec3::new(2040.0, 20.0, 2040.0),
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::new(2040.0, 20.0, 2040.0),
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        let missing = buf.flush_into_session(&mut session, &vfs, &HashMap::new(), &custom_peers);
        assert!(
            missing.is_empty(),
            "peer in custom_vdf_peers must not queue stock litstock.vdf overwrite: {missing:?}"
        );
        assert!(session.set_remote_custom_vdf(100, custom_vdf, &vfs));
        let host_idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("host vehicle");
        assert_eq!(
            session.vehicle_weapons[host_idx].len(),
            2,
            "Host's custom roof weapons must remain mounted on Guest"
        );
        assert_eq!(
            session.vehicles[host_idx].spec.paint_override.as_deref(),
            Some("lit02.tga")
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave86_custom_to_stock_peer_switch_replaces_remote_vdf_after_clear() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));

        let custom_vdf = "\
Vehicle_Object
Vehicle_Data {
\tVariant_Name = Preconfig A
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t\tTop {
\t\t\tName = Heavy_Machine_Gun
\t\t\tX = 2
\t\t\tY = 1
\t\t}
\t}
}";
        // Start Host with custom Lightning + lit02.tga + 2 roof weapons
        let mut custom_peers = HashSet::new();
        custom_peers.insert(100);
        let mut buf = PendingMpWelcomeBuffer::default();
        buf.peers.insert(
            100,
            PendingRemotePeer {
                id: 100,
                name: "GrantHost".to_string(),
                team: 0,
                vehicle: "litstock.vdf".to_string(),
                paint: Some("lit02.tga".to_string()),
                pos: Vec3::new(2040.0, 20.0, 2040.0),
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::new(2040.0, 20.0, 2040.0),
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        buf.flush_into_session(&mut session, &vfs, &HashMap::new(), &custom_peers);
        assert!(session.set_remote_custom_vdf(100, custom_vdf, &vfs));
        let host_idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("host vehicle");
        assert_eq!(session.vehicles[host_idx].spec.cdf_file, "colightn.cdf");
        assert_eq!(
            session.vehicles[host_idx].spec.paint_override.as_deref(),
            Some("lit02.tga")
        );
        assert_eq!(session.vehicle_weapons[host_idx].len(), 2);

        // Now Host switches to stock Bus (ClearRemoteCustomVdf removes 100 from custom_peers)
        custom_peers.clear();
        let mut stock_buf = PendingMpWelcomeBuffer::default();
        stock_buf.peers.insert(
            100,
            PendingRemotePeer {
                id: 100,
                name: "GrantHost".to_string(),
                team: 0,
                vehicle: "busstock.vdf".to_string(),
                paint: None,
                pos: Vec3::new(2040.0, 20.0, 2040.0),
                rot: Quat::IDENTITY,
                vel: Vec3::ZERO,
                destroyed: false,
                on_foot: false,
                ped_pos: Vec3::new(2040.0, 20.0, 2040.0),
                ped_yaw: 0.0,
                ped_vel: Vec3::ZERO,
                ped_grounded: true,
            },
        );
        let missing =
            stock_buf.flush_into_session(&mut session, &vfs, &HashMap::new(), &custom_peers);
        assert!(missing.is_empty(), "busstock.vdf exists in retail VFS");
        let host_idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("host vehicle");
        assert_eq!(session.vehicles[host_idx].spec.vdf_file, "busstock.vdf");
        assert_eq!(session.vehicles[host_idx].spec.cdf_file, "cxbusn.cdf");
        assert_eq!(
            session.vehicles[host_idx].spec.paint_override, None,
            "stale lit02.tga paint must be cleared on stock switch"
        );
        assert_eq!(session.vehicles[host_idx].spec.name, "'82 Moth Dudehauler");
        let row = session
            .mode_runtime
            .scores
            .iter()
            .find(|r| r.vehicle_id == 100)
            .expect("host score row");
        assert_eq!(row.vehicle_name, "'82 Moth Dudehauler");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave87_out_of_order_custom_vdf_and_remote_on_foot_scoreboard_label() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));

        let custom_vdf = "\
Vehicle_Object
Vehicle_Data {
\tVariant_Name = Preconfig A
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t\tTop {
\t\t\tName = Heavy_Machine_Gun
\t\t\tX = 2
\t\t\tY = 1
\t\t}
\t}
}";
        // 1) Out-of-order: RemoteCustomVdf arrives BEFORE peer 100's first UpsertPeer.
        let mut custom_peers = HashSet::new();
        custom_peers.insert(100);
        let mut peer_gens: HashMap<u32, u64> = HashMap::new();
        peer_gens.insert(100, 1);
        let mut pending_remote: HashMap<u32, PendingRemoteVdf> = HashMap::new();
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: custom_vdf.to_string(),
                is_custom: true,
                conn_gen: 1,
                sim_gen: None,
            },
        );
        let empty_mp_peers: HashMap<u32, PendingRemotePeer> = HashMap::new();

        drain_pending_remote_vdfs(
            &mut session,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &empty_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(
            pending_remote.contains_key(&100),
            "out-of-order RemoteCustomVdf arriving before UpsertPeer must not be dropped"
        );

        // 2) Now UpsertPeer spawns peer 100 on foot, then drain mounts custom VDF cleanly.
        session.upsert_remote_peer_state(
            100,
            "GrantHost".to_string(),
            0,
            "litstock.vdf".to_string(),
            Some("lit02.tga".to_string()),
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            true,
            Vec3::new(2042.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        drain_pending_remote_vdfs(
            &mut session,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &empty_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.is_empty());
        let host_idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("host vehicle");
        assert_eq!(session.vehicle_weapons[host_idx].len(), 2);
        assert_eq!(
            session.vehicles[host_idx].spec.paint_override.as_deref(),
            Some("lit02.tga")
        );

        // Retail simtext.txt #92: remote on-foot peer shows "None" in scoreboard Vehicle column.
        let mut snap = session.hud_snapshot();
        apply_on_foot_scoreboard_labels(
            &mut snap,
            &session.remote_pedestrians,
            session.local_peer_id,
        );
        let on_foot_row = snap
            .scores
            .iter()
            .find(|r| r.vehicle_id == 100)
            .expect("peer 100 score row");
        assert_eq!(on_foot_row.vehicle_name, "None");

        // 3) Peer 100 disconnects and reconnects in stock busstock.vdf (conn_gen advances to 2).
        session.remove_remote_vehicle(100);
        assert!(advance_peer_conn_gen(
            100,
            2,
            &mut peer_gens,
            &mut pending_remote,
            &mut custom_peers,
        ));
        session.upsert_remote_peer_state(
            100,
            "GrantHost".to_string(),
            0,
            "busstock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: "busstock.vdf".to_string(),
                is_custom: false,
                conn_gen: 2,
                sim_gen: session.remote_peer_generation(100),
            },
        );
        drain_pending_remote_vdfs(
            &mut session,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &empty_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.is_empty());
        let host_idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("reconnected host vehicle");
        assert_eq!(session.vehicles[host_idx].spec.cdf_file, "cxbusn.cdf");
        assert_eq!(session.vehicles[host_idx].spec.paint_override, None);
        let mut snap2 = session.hud_snapshot();
        apply_on_foot_scoreboard_labels(
            &mut snap2,
            &session.remote_pedestrians,
            session.local_peer_id,
        );
        let in_bus_row = snap2
            .scores
            .iter()
            .find(|r| r.vehicle_id == 100)
            .expect("reconnected score row");
        assert_eq!(in_bus_row.vehicle_name, "'82 Moth Dudehauler");

        // Wave 94B: local MP player stepping on foot also shows "None" (#92).
        assert!(session.force_exit_to_pedestrian());
        let mut snap3 = session.hud_snapshot();
        apply_on_foot_scoreboard_labels(
            &mut snap3,
            &session.remote_pedestrians,
            session.local_peer_id,
        );
        let local_on_foot_row = snap3
            .scores
            .iter()
            .find(|r| r.vehicle_id == 1 || Some(r.vehicle_id) == session.local_peer_id)
            .expect("local MP score row");
        assert_eq!(local_on_foot_row.vehicle_name, "None");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave88_stale_same_id_vdf_callback_from_prior_conn_gen_is_rejected() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));

        let stale_custom_vdf = "\
Vehicle_Object
Vehicle_Data {
\tVariant_Name = Stale Old Connection
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t}
}";
        let mut peer_gens: HashMap<u32, u64> = HashMap::new();
        let mut pending_remote: HashMap<u32, PendingRemoteVdf> = HashMap::new();
        let mut custom_peers: HashSet<u32> = HashSet::new();
        let empty_mp_peers: HashMap<u32, PendingRemotePeer> = HashMap::new();

        // Connection gen 10 queues a custom VDF, then peer 100 reconnects under gen 11 as stock Bus.
        assert!(advance_peer_conn_gen(
            100,
            10,
            &mut peer_gens,
            &mut pending_remote,
            &mut custom_peers,
        ));
        custom_peers.insert(100);
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: stale_custom_vdf.to_string(),
                is_custom: true,
                conn_gen: 10,
                sim_gen: None,
            },
        );

        // New connection on same peer_id 100 with gen 11 immediately purges gen 10 state.
        assert!(advance_peer_conn_gen(
            100,
            11,
            &mut peer_gens,
            &mut pending_remote,
            &mut custom_peers,
        ));
        assert!(pending_remote.is_empty());
        assert!(!custom_peers.contains(&100));

        session.upsert_remote_peer_state(
            100,
            "BusRejoin".to_string(),
            0,
            "busstock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        assert!(session.try_apply_remote_vdf_by_name(100, "busstock.vdf", &vfs));

        // Stale delayed callback from gen 10 must be rejected both at advance_peer_conn_gen
        // and inside drain_pending_remote_vdfs!
        assert!(!advance_peer_conn_gen(
            100,
            10,
            &mut peer_gens,
            &mut pending_remote,
            &mut custom_peers,
        ));
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: stale_custom_vdf.to_string(),
                is_custom: true,
                conn_gen: 10,
                sim_gen: None,
            },
        );
        drain_pending_remote_vdfs(
            &mut session,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &empty_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(
            pending_remote.is_empty(),
            "stale gen 10 entry must be dropped"
        );
        let idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("peer 100 vehicle");
        assert_eq!(session.vehicles[idx].spec.cdf_file, "cxbusn.cdf");
        assert_eq!(session.vehicles[idx].spec.paint_override, None);
        assert!(session.vehicle_weapons[idx].is_empty());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave89_sim_generation_mismatch_and_retail_surface_vfx_textures() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        // 1) All 4 DLL-verified retail particle textures (0x1018da5b..0x1018db70) exist in VFS
        for tex in [
            "tfx_ldrt.tga",
            "tfx_spry.tga",
            "pfx_leaf.tga",
            "pfx_drop.tga",
        ] {
            assert!(
                vfs.exists(tex),
                "retail DLL particle texture {tex} must exist in VFS"
            );
        }

        // 2) SimSession remote_peer_generation mismatch drops stale client retry even if conn_gen==0
        let Ok(msa_bytes) = vfs.read_bytes("m02.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m02.msa",
            &msa,
            mrm,
            &vfs,
            None,
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        session.set_local_peer_id(Some(101));
        session.upsert_remote_peer_state(
            100,
            "OldPeer".to_string(),
            0,
            "litstock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        let old_sim_gen = session
            .remote_peer_generation(100)
            .expect("peer 100 initial sim_gen");

        // Remove & respawn peer 100 with stock Bus -> new sim_gen
        session.remove_remote_vehicle(100);
        session.upsert_remote_peer_state(
            100,
            "NewPeer".to_string(),
            0,
            "busstock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        let new_sim_gen = session
            .remote_peer_generation(100)
            .expect("peer 100 replacement sim_gen");
        assert_ne!(old_sim_gen, new_sim_gen);
        assert!(session.try_apply_remote_vdf_by_name_for_generation(
            100,
            new_sim_gen,
            "busstock.vdf",
            &vfs
        ));

        let custom_vdf = "\
Vehicle_Object
Vehicle_Data {
\tChassis = colightn.cdf
\tPaint = lit02.tga
}";
        let mut pending_remote: HashMap<u32, PendingRemoteVdf> = HashMap::new();
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: custom_vdf.to_string(),
                is_custom: true,
                conn_gen: 0,
                sim_gen: Some(old_sim_gen),
            },
        );
        let mut custom_peers = HashSet::new();
        custom_peers.insert(100);
        drain_pending_remote_vdfs(
            &mut session,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &HashMap::new(),
            &HashMap::new(),
            |name| vfs.exists(name),
        );
        assert!(
            pending_remote.is_empty(),
            "stale sim_gen retry must be dropped instead of clobbering replacement Bus"
        );
        let idx = session
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("peer 100 vehicle");
        assert_eq!(session.vehicles[idx].spec.cdf_file, "cxbusn.cdf");
        assert_eq!(session.vehicles[idx].spec.paint_override, None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave90_simultaneous_host_migration_and_arena_change_retry_safety() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let make_session = |level: &str| -> Option<SimSession> {
            let msa_bytes = vfs.read_bytes(level).ok()?;
            let msa = parse_msa(&decode_i82_text(&msa_bytes)).ok()?;
            let mrm_bytes = vfs.read_bytes(&msa.terrain_file).ok()?;
            let mrm = MrmTerrain::parse(&mrm_bytes).ok()?;
            let mut s = SimSession::from_arena_with_mode(
                level,
                &msa,
                mrm,
                &vfs,
                None,
                i82_sim::modes::GameMode::KillFest,
                false,
            );
            s.set_local_peer_id(Some(101));
            Some(s)
        };
        let Some(mut arena1) = make_session("m02.msa") else {
            return;
        };
        let Some(mut arena2) = make_session("m10.msa") else {
            return;
        };

        // Arena 1 (m02): guest sees remote peer 100 + remote bot 1000.
        arena1.upsert_remote_peer_state(
            100,
            "HostA".to_string(),
            0,
            "litstock.vdf".to_string(),
            None,
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        arena1.upsert_remote_peer_state(
            1000,
            "Stubbs".to_string(),
            0,
            "clystock.vdf".to_string(),
            None,
            Vec3::new(2055.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2055.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        let old_peer_gen = arena1.remote_peer_generation(100).unwrap();
        let old_bot_gen = arena1.remote_peer_generation(1000).unwrap();

        let mut peer_gens: HashMap<u32, u64> = HashMap::new();
        peer_gens.insert(100, 5);
        let mut custom_peers: HashSet<u32> = HashSet::new();
        custom_peers.insert(100);
        let mut pending_remote: HashMap<u32, PendingRemoteVdf> = HashMap::new();
        pending_remote.insert(
            1000,
            PendingRemoteVdf {
                payload: "busstock.vdf".to_string(),
                is_custom: false,
                conn_gen: 0,
                sim_gen: Some(old_bot_gen),
            },
        );
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: "Vehicle_Object\nVehicle_Data {\n\tChassis = colightn.cdf\n\tPaint = lit02.tga\n}".to_string(),
                is_custom: true,
                conn_gen: 5,
                sim_gen: Some(old_peer_gen),
            },
        );

        // 1) Host migration promotes bot 1000 to a local host-owned AI bot in arena1.
        arena1.set_mp_ai_config(1, 1, true, &vfs);
        let mut pending_mp_peers: HashMap<u32, PendingRemotePeer> = HashMap::new();
        prune_promoted_bot_retries(1, true, &mut pending_remote, &mut pending_mp_peers);
        assert!(
            !pending_remote.contains_key(&1000),
            "promoted host bot 1000 must be pruned from remote VDF retries"
        );
        // Even if an unbound stale stock retry arrives for promoted bot 1000, drain must drop it
        // instead of looping forever while bot 1000 lives in arena1.vehicles as a local bot.
        pending_remote.insert(
            1000,
            PendingRemoteVdf {
                payload: "busstock.vdf".to_string(),
                is_custom: false,
                conn_gen: 0,
                sim_gen: None,
            },
        );
        drain_pending_remote_vdfs(
            &mut arena1,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(
            !pending_remote.contains_key(&1000),
            "promoted host bot must not remain stuck in pending_remote_vdfs"
        );

        // 2) Simultaneous arena change (m02 -> m10): old arena-bound retries are pruned, while a
        //    replayed custom VDF queued during reload (sim_gen: None) binds cleanly to arena2.
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: "Vehicle_Object\nVehicle_Data {\n\tChassis = cbus.cdf\n}".to_string(),
                is_custom: true,
                conn_gen: 5,
                sim_gen: Some(old_peer_gen),
            },
        );
        prune_old_arena_bound_retries(&mut pending_remote);
        assert!(
            pending_remote.is_empty(),
            "old-arena sim_gen retries must be pruned on arena reload"
        );

        // Replay arrives while m10 is loading (sim_gen: None, conn_gen: 5).
        let replay_vdf = "\
Vehicle_Object
Vehicle_Data {
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t}
}";
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: replay_vdf.to_string(),
                is_custom: true,
                conn_gen: 5,
                sim_gen: None,
            },
        );
        arena2.upsert_remote_peer_state(
            100,
            "HostA".to_string(),
            0,
            "litstock.vdf".to_string(),
            Some("lit02.tga".to_string()),
            Vec3::new(2040.0, 20.0, 2040.0),
            Quat::IDENTITY,
            Vec3::ZERO,
            false,
            false,
            Vec3::new(2040.0, 20.0, 2040.0),
            0.0,
            Vec3::ZERO,
            true,
        );
        let new_peer_gen = arena2.remote_peer_generation(100).unwrap();
        assert_ne!(
            old_peer_gen, new_peer_gen,
            "Wave 89A process-wide token must not alias across m02 -> m10 replacement"
        );
        drain_pending_remote_vdfs(
            &mut arena2,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.is_empty());
        let idx = arena2
            .vehicles
            .iter()
            .position(|v| v.id == 100)
            .expect("peer 100 in m10");
        assert_eq!(arena2.vehicles[idx].spec.cdf_file, "colightn.cdf");
        assert_eq!(
            arena2.vehicles[idx].spec.paint_override.as_deref(),
            Some("lit02.tga")
        );
        assert_eq!(arena2.vehicle_weapons[idx].len(), 1);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave91_player_tire_loop_mix_tracks_dll_skid_and_road_noise_independently() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.is_dir() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m10.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        let mut bank = I82AudioBank::new();

        // Find concrete ("Paved-Road") and ice ("Ice") surface indices in m10.
        let concrete_idx = sim
            .world
            .surfaces
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case("Paved-Road"))
            .expect("Paved-Road surface") as u8;
        let ice_idx = sim
            .world
            .surfaces
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case("Ice"))
            .expect("Ice surface") as u8;

        let pidx = sim.player_vehicle_index().expect("player vehicle");
        {
            let v = &mut sim.vehicles[pidx];
            v.velocity = Vec3::new(0.0, 0.0, 18.0);
            v.speed_mps = 18.0;
            v.grounded = true;
            v.skidding = true;
            v.surface_index = concrete_idx;
            v.in_water = false;
            // Null/missing WHRF tile -> TireAudio::default() silences BOTH cues despite stale fields.
            v.tire_audio = i82_sim::vehicle::TireAudio::default();
        }
        let null_tile = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(null_tile.skid_wav, None);
        assert_eq!(null_tile.skid_vol, 0.0);
        assert_eq!(null_tile.road_wav, None);
        assert_eq!(null_tile.road_vol, 0.0);

        // Engine-off coasting >3 m/s on Ice without skidding -> RoadNoise only.
        sim.vehicles[pidx].tire_audio = i82_sim::vehicle::TireAudio {
            skid: None,
            road_noise: Some(ice_idx),
        };
        let coast_ice = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(coast_ice.skid_wav, None);
        assert_eq!(coast_ice.skid_vol, 0.0);
        assert_eq!(coast_ice.road_wav, Some("ticeroll.wav"));
        assert!(coast_ice.road_vol > 0.05);

        // Simultaneous Skid + RoadNoise over OL Concrete (mapped to Paved-Road).
        sim.vehicles[pidx].tire_audio = i82_sim::vehicle::TireAudio {
            skid: Some(concrete_idx),
            road_noise: Some(concrete_idx),
        };
        let both_ol = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(both_ol.skid_wav, Some("tconskid.wav"));
        assert!(both_ol.skid_vol > 0.2);
        assert_eq!(both_ol.road_wav, Some("tconroll.wav"));
        assert!(both_ol.road_vol > 0.05);

        // Water overlay swaps both active cues to water loops.
        sim.vehicles[pidx].in_water = true;
        let both_water = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(both_water.skid_wav, Some("twatslid.wav"));
        assert_eq!(both_water.road_wav, Some("twatroll.wav"));
        sim.vehicles[pidx].in_water = false;

        // Bank .vol override scales the matching loop volume.
        bank.sound_volumes.insert("tconroll.wav".to_string(), 0.5);
        let scaled = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert!((scaled.road_vol - both_ol.road_vol * 0.5).abs() < 1e-5);
        assert!((scaled.skid_vol - both_ol.skid_vol).abs() < 1e-5);

        // Muting silences both loops cleanly.
        bank.muted = true;
        let muted = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(muted.skid_wav, None);
        assert_eq!(muted.road_wav, None);
        bank.muted = false;

        // Stepping on foot silences both continuous tire cues via SimSession::player_tire_audio().
        assert!(sim.force_exit_to_pedestrian());
        let on_foot = compute_player_tire_loop_mix(&sim, Some(&bank));
        assert_eq!(on_foot.skid_wav, None);
        assert_eq!(on_foot.skid_vol, 0.0);
        assert_eq!(on_foot.road_wav, None);
        assert_eq!(on_foot.road_vol, 0.0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave92_multi_peer_delayed_retries_across_reconnects_migrations_and_arenas() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let make_session = |level: &str| -> Option<SimSession> {
            let msa_bytes = vfs.read_bytes(level).ok()?;
            let msa = parse_msa(&decode_i82_text(&msa_bytes)).ok()?;
            let mrm_bytes = vfs.read_bytes(&msa.terrain_file).ok()?;
            let mrm = MrmTerrain::parse(&mrm_bytes).ok()?;
            let mut s = SimSession::from_arena_with_mode(
                level,
                &msa,
                mrm,
                &vfs,
                Some("litstock.vdf"),
                i82_sim::modes::GameMode::KillFest,
                false,
            );
            s.set_local_peer_id(Some(101));
            Some(s)
        };
        let Some(mut m02_a) = make_session("m02.msa") else {
            return;
        };
        let Some(mut m10) = make_session("m10.msa") else {
            return;
        };
        let Some(mut m02_b) = make_session("m02.msa") else {
            return;
        };

        let custom_bus_vdf = "\
Vehicle_Object
Vehicle_Data {
\tChassis = cxbusn.cdf
\tWeapons {
\t\tTop {
\t\t\tName = Heavy_Machine_Gun
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t}
}";
        let custom_lit_vdf = "\
Vehicle_Object
Vehicle_Data {
\tChassis = colightn.cdf
\tPaint = lit02.tga
\tWeapons {
\t\tTop {
\t\t\tName = Rocket_Launcher
\t\t\tX = 0
\t\t\tY = 1
\t\t}
\t}
}";

        let spawn_remote = |s: &mut SimSession, pid: u32, name: &str, vdf: &str, x: f32| {
            s.upsert_remote_peer_state(
                pid,
                name.to_string(),
                0,
                vdf.to_string(),
                None,
                Vec3::new(x, 20.0, 2040.0),
                Quat::IDENTITY,
                Vec3::ZERO,
                false,
                false,
                Vec3::new(x, 20.0, 2040.0),
                0.0,
                Vec3::ZERO,
                true,
            );
        };

        // Arena 1 (m02): 3 remote humans (100, 102, 103) + 4 MP bot shadows (1000..=1003).
        for (pid, name, vdf, x) in [
            (100u32, "Peer100", "litstock.vdf", 2020.0f32),
            (102, "Peer102", "clystock.vdf", 2030.0),
            (103, "Peer103", "pacstock.vdf", 2040.0),
            (1000, "Bot0", "clystock.vdf", 2050.0),
            (1001, "Bot1", "pacstock.vdf", 2060.0),
            (1002, "Bot2", "litstock.vdf", 2070.0),
            (1003, "Bot3", "clystock.vdf", 2080.0),
        ] {
            spawn_remote(&mut m02_a, pid, name, vdf, x);
        }

        let mut pending_remote: HashMap<u32, PendingRemoteVdf> = HashMap::new();
        let mut pending_mp_peers: HashMap<u32, PendingRemotePeer> = HashMap::new();
        let mut custom_peers: HashSet<u32> = HashSet::new();
        let mut peer_gens: HashMap<u32, u64> = HashMap::from([
            (100, 1),
            (102, 1),
            (103, 1),
            (1000, 1),
            (1001, 1),
            (1002, 1),
            (1003, 1),
        ]);

        let gen100_a = m02_a.remote_peer_generation(100).unwrap();
        let gen102_a = m02_a.remote_peer_generation(102).unwrap();
        let gen103_a = m02_a.remote_peer_generation(103).unwrap();

        // Peer 100 disconnects & rejoins with conn_gen=2, new sim_gen; stale conn_gen=1 custom Bus
        // retry must be rejected and dropped without altering the rejoined stock Lightning.
        m02_a.remove_remote_vehicle(100);
        assert!(m02_a.remote_peer_generation(100).is_none());
        spawn_remote(&mut m02_a, 100, "Peer100", "litstock.vdf", 2022.0);
        let gen100_rejoin = m02_a.remote_peer_generation(100).unwrap();
        assert_ne!(gen100_a, gen100_rejoin);
        peer_gens.insert(100, 2);
        pending_remote.insert(
            100,
            PendingRemoteVdf {
                payload: custom_bus_vdf.to_string(),
                is_custom: true,
                conn_gen: 1,
                sim_gen: Some(gen100_a),
            },
        );
        // Peer 102 switches to custom Bus (current conn_gen=1, sim_gen=gen102_a).
        custom_peers.insert(102);
        pending_remote.insert(
            102,
            PendingRemoteVdf {
                payload: custom_bus_vdf.to_string(),
                is_custom: true,
                conn_gen: 1,
                sim_gen: Some(gen102_a),
            },
        );
        // Peer 103 has a delayed stock VDF delivery for gen103_a.
        pending_remote.insert(
            103,
            PendingRemoteVdf {
                payload: "busstock.vdf".to_string(),
                is_custom: false,
                conn_gen: 1,
                sim_gen: Some(gen103_a),
            },
        );
        // Queue retries for all 4 shadow bots before simultaneous host migration promotes them.
        for bot_id in 1000..=1003u32 {
            let bgen = m02_a.remote_peer_generation(bot_id).unwrap();
            pending_remote.insert(
                bot_id,
                PendingRemoteVdf {
                    payload: "litstock.vdf".to_string(),
                    is_custom: false,
                    conn_gen: 1,
                    sim_gen: Some(bgen),
                },
            );
        }

        // Local client becomes host with 4 bots -> all promoted bot retries must be pruned.
        m02_a.set_mp_ai_config(4, 1, true, &vfs);
        prune_promoted_bot_retries(4, true, &mut pending_remote, &mut pending_mp_peers);
        for bot_id in 1000..=1003u32 {
            assert!(!pending_remote.contains_key(&bot_id));
        }

        // Drain once -> stale peer 100 dropped, peer 102 becomes custom Bus, peer 103 stock applied.
        drain_pending_remote_vdfs(
            &mut m02_a,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.is_empty());
        let p100 = m02_a.vehicles.iter().find(|v| v.id == 100).unwrap();
        assert_eq!(p100.spec.cdf_file, "colightn.cdf");
        let p102_idx = m02_a.vehicles.iter().position(|v| v.id == 102).unwrap();
        assert_eq!(m02_a.vehicles[p102_idx].spec.cdf_file, "cxbusn.cdf");
        assert_eq!(m02_a.vehicle_weapons[p102_idx].len(), 1);
        let p103 = m02_a.vehicles.iter().find(|v| v.id == 103).unwrap();
        assert_eq!(p103.spec.cdf_file, "cxbusn.cdf");

        // Arena switch m02 -> m10: bound retries from m02 are pruned while unbound m10-arrival
        // retries survive and bind to m10's fresh non-aliasing sim_gen.
        pending_remote.insert(
            102,
            PendingRemoteVdf {
                payload: custom_lit_vdf.to_string(),
                is_custom: true,
                conn_gen: 1,
                sim_gen: Some(gen102_a),
            },
        );
        prune_old_arena_bound_retries(&mut pending_remote);
        assert!(pending_remote.is_empty());

        // Peer 103 upgrades to custom Lightning in m10 via unbound retry arriving before UpsertPeer.
        custom_peers.insert(103);
        peer_gens.insert(103, 2);
        pending_remote.insert(
            103,
            PendingRemoteVdf {
                payload: custom_lit_vdf.to_string(),
                is_custom: true,
                conn_gen: 2,
                sim_gen: None,
            },
        );
        // Drain before UpsertPeer -> retained because custom_vdf_peers contains 103.
        drain_pending_remote_vdfs(
            &mut m10,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.contains_key(&103));

        spawn_remote(&mut m10, 103, "Peer103", "pacstock.vdf", 2040.0);
        let gen103_m10 = m10.remote_peer_generation(103).unwrap();
        assert_ne!(gen103_a, gen103_m10);
        drain_pending_remote_vdfs(
            &mut m10,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(pending_remote.is_empty());
        let p103_m10 = m10.vehicles.iter().find(|v| v.id == 103).unwrap();
        assert_eq!(p103_m10.spec.cdf_file, "colightn.cdf");
        assert_eq!(p103_m10.spec.paint_override.as_deref(), Some("lit02.tga"));

        // Arena switch m10 -> m02_b: verify m10-bound sim_gen cannot match m02_b even on same map!
        spawn_remote(&mut m02_b, 103, "Peer103", "clystock.vdf", 2040.0);
        let gen103_m02b = m02_b.remote_peer_generation(103).unwrap();
        assert_ne!(gen103_m10, gen103_m02b);
        assert_ne!(gen103_a, gen103_m02b);
        pending_remote.insert(
            103,
            PendingRemoteVdf {
                payload: custom_bus_vdf.to_string(),
                is_custom: true,
                conn_gen: 2,
                sim_gen: Some(gen103_m10),
            },
        );
        drain_pending_remote_vdfs(
            &mut m02_b,
            &vfs,
            &mut pending_remote,
            &custom_peers,
            &peer_gens,
            &pending_mp_peers,
            |name| vfs.exists(name),
        );
        assert!(
            pending_remote.is_empty(),
            "stale m10-bound retry must be dropped on m02_b without re-queueing"
        );
        let p103_m02b = m02_b.vehicles.iter().find(|v| v.id == 103).unwrap();
        assert_ne!(
            p103_m02b.spec.cdf_file, "cxbusn.cdf",
            "stale m10 custom Bus must not overwrite Peer103 on m02_b"
        );
        assert_eq!(
            p103_m02b.spec.cdf_file, "colightn.cdf",
            "Peer103 on m02_b must retain its initial chassis without stale Bus bleed"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave93_t05_sticky_sound_attenuates_over_35m_radius_and_exists_in_vfs() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let msa_bytes = vfs.read_bytes("t05.msa").expect("read t05.msa");
        let msa = parse_msa(&decode_i82_text(&msa_bytes)).expect("parse t05.msa");
        let sticky_sources: Vec<(Vec3, String, f32)> = msa
            .objects
            .iter()
            .flat_map(|obj| {
                let pos = Vec3::from_array(obj.position);
                obj.sticky_sounds()
                    .into_iter()
                    .filter(|ss| ss.max_interval <= 0.0 && !is_unshipped_retail_asset(&ss.file))
                    .map(move |ss| (pos, ss.file.to_ascii_lowercase(), ss.radius))
            })
            .collect();
        assert_eq!(sticky_sources.len(), 1);
        let (pos, ref wav, radius) = sticky_sources[0];
        assert_eq!(wav, "littled.wav");
        assert!((radius - 35.0).abs() < 1e-4);
        assert!(vfs.exists(wav), "littled.wav must exist in wav.zfs");

        let (near_wav, near_vol) = select_sticky_loop(pos, &sticky_sources, false, 0.52 * 0.65);
        assert_eq!(near_wav, Some("littled.wav"));
        assert!(near_vol > 0.30);

        let (far_wav, far_vol) = select_sticky_loop(
            pos + Vec3::new(radius + 1.0, 0.0, 0.0),
            &sticky_sources,
            false,
            0.52 * 0.65,
        );
        assert_eq!(far_wav, None);
        assert_eq!(far_vol, 0.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave95_native_mixer_captures_exact_tire_handles_across_wet_carjack_swap_wreck_and_respawn() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let msa_bytes = vfs.read_bytes("m10.msa").expect("read m10.msa");
        let msa = parse_msa(&decode_i82_text(&msa_bytes)).expect("parse m10.msa");
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).expect("read m10 mrm");
        let mrm = MrmTerrain::parse(&mrm_bytes).expect("parse m10 mrm");
        let mut sim = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            i82_sim::modes::GameMode::KillFest,
            false,
        );
        let concrete_idx = sim
            .world
            .surfaces
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case("Paved-Road"))
            .expect("Paved-Road") as u8;
        let dirt_idx = sim
            .world
            .surfaces
            .iter()
            .position(|s| s.name.to_ascii_lowercase().contains("dirt"))
            .expect("Dirt surface") as u8;
        let ice_idx = sim
            .world
            .surfaces
            .iter()
            .position(|s| s.name.eq_ignore_ascii_case("Ice"))
            .expect("Ice") as u8;

        let mut world = World::new();
        world.insert_resource(I82AudioBank::new());
        world.insert_resource(Assets::<AudioSource>::default());

        type MixerState<'w, 's> = bevy::ecs::system::SystemState<(
            Commands<'w, 's>,
            ResMut<'w, I82AudioBank>,
            ResMut<'w, Assets<AudioSource>>,
            Query<'w, 's, (Entity, Option<&'static mut AudioSink>), With<EngineAudioMarker>>,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<SkidAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<RoadNoiseAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<WeaponLoopAudioMarker>,
                ),
            >,
            Query<
                'w,
                's,
                (Entity, Option<&'static mut AudioSink>),
                (
                    With<WeaponLoopAudioMarker>,
                    Without<EngineAudioMarker>,
                    Without<SkidAudioMarker>,
                    Without<RoadNoiseAudioMarker>,
                ),
            >,
        )>;

        let sync_once = |world: &mut World, session: &SimSession| {
            let mix = {
                let bank = world.resource::<I82AudioBank>();
                compute_player_tire_loop_mix(session, Some(bank))
            };
            let (rpm, eng_run, on_foot) = session
                .player_vehicle_index()
                .map(|i| {
                    (
                        session.vehicles[i].rpm,
                        session.vehicles[i].engine_running,
                        false,
                    )
                })
                .unwrap_or((0.0, false, true));
            let mut state: MixerState = bevy::ecs::system::SystemState::new(world);
            let (mut commands, mut bank, mut assets, mut eng_q, mut skid_q, mut road_q, mut wpn_q) =
                state.get_mut(world).expect("mixer state");
            sync_engine_and_skid_audio(
                &mut commands,
                &mut bank,
                &vfs,
                &mut assets,
                1.0 / 60.0,
                Some("engxohig.wav"),
                mix,
                None,
                rpm,
                eng_run,
                on_foot,
                &mut eng_q,
                &mut skid_q,
                &mut road_q,
                &mut wpn_q,
            );
            state.apply(world);
        };

        let capture_handles =
            |world: &mut World| -> (Vec<Handle<AudioSource>>, Vec<Handle<AudioSource>>) {
                let skids = world
                    .query_filtered::<&AudioPlayer<AudioSource>, With<SkidAudioMarker>>()
                    .iter(world)
                    .map(|p| p.0.clone())
                    .collect();
                let roads = world
                    .query_filtered::<&AudioPlayer<AudioSource>, With<RoadNoiseAudioMarker>>()
                    .iter(world)
                    .map(|p| p.0.clone())
                    .collect();
                (skids, roads)
            };
        let expected_handle = |world: &World, wav: &str| -> Handle<AudioSource> {
            world
                .resource::<I82AudioBank>()
                .sources
                .get(wav)
                .cloned()
                .unwrap_or_else(|| panic!("expected cached handle for {wav}"))
        };

        // 1. Engine-off handbrake skid on Dirt -> simultaneous tdirslid + tdirroll (1+1 entities).
        let pidx = sim.player_vehicle_index().expect("player vehicle");
        {
            let v = &mut sim.vehicles[pidx];
            v.engine_running = false;
            v.velocity = Vec3::new(0.0, 0.0, 12.0);
            v.speed_mps = 12.0;
            v.in_water = false;
            v.tire_audio = i82_sim::vehicle::TireAudio {
                skid: Some(dirt_idx),
                road_noise: Some(dirt_idx),
            };
        }
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert_eq!(skids, vec![expected_handle(&world, "tdirslid.wav")]);
        assert_eq!(roads, vec![expected_handle(&world, "tdirroll.wav")]);

        // 2. Rapid Dirt -> Ice material swap during active slide -> immediate swap, zero duplicate entities.
        sim.vehicles[pidx].tire_audio = i82_sim::vehicle::TireAudio {
            skid: Some(ice_idx),
            road_noise: Some(ice_idx),
        };
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert_eq!(skids, vec![expected_handle(&world, "ticeslid.wav")]);
        assert_eq!(roads, vec![expected_handle(&world, "ticeroll.wav")]);

        // 3. Exit on foot (wet carjack exit) -> both loop entities despawned (0+0).
        assert!(sim.force_exit_to_pedestrian());
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert!(skids.is_empty(), "on-foot must despawn SkidAudioMarker");
        assert!(
            roads.is_empty(),
            "on-foot must despawn RoadNoiseAudioMarker"
        );

        // 4. Re-enter vehicle with ignition ON skidding on Concrete -> Skid only, 0 RoadNoise.
        sim.player_control = ControlMode::InVehicle(sim.vehicles[pidx].id);
        {
            let v = &mut sim.vehicles[pidx];
            v.engine_running = true;
            v.tire_audio = i82_sim::vehicle::TireAudio {
                skid: Some(concrete_idx),
                road_noise: None,
            };
        }
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert_eq!(skids, vec![expected_handle(&world, "tconskid.wav")]);
        assert!(roads.is_empty());

        // 5. Enter water while skidding & coasting engine-off -> twatslid + twatroll.
        {
            let v = &mut sim.vehicles[pidx];
            v.engine_running = false;
            v.in_water = true;
            v.tire_audio = i82_sim::vehicle::TireAudio {
                skid: Some(dirt_idx),
                road_noise: Some(dirt_idx),
            };
        }
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert_eq!(skids, vec![expected_handle(&world, "twatslid.wav")]);
        assert_eq!(roads, vec![expected_handle(&world, "twatroll.wav")]);

        // 6. Wreck clears TireAudio -> 0 Skid + 0 RoadNoise entities immediately.
        {
            let v = &mut sim.vehicles[pidx];
            v.destroyed = true;
            v.tire_audio = i82_sim::vehicle::TireAudio::default();
        }
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert!(skids.is_empty(), "wreck must despawn SkidAudioMarker");
        assert!(roads.is_empty(), "wreck must despawn RoadNoiseAudioMarker");

        // 7. Manual respawn onto wet slope -> silent while airborne, then Water RoadNoise only.
        {
            let v = &mut sim.vehicles[pidx];
            v.destroyed = false;
            v.in_water = true;
            v.tire_audio = i82_sim::vehicle::TireAudio {
                skid: None,
                road_noise: Some(dirt_idx),
            };
        }
        sync_once(&mut world, &sim);
        let (skids, roads) = capture_handles(&mut world);
        assert!(skids.is_empty());
        assert_eq!(roads, vec![expected_handle(&world, "twatroll.wav")]);
    }

    #[test]
    fn keys_are_shown_by_what_is_printed_on_them() {
        let all = [
            (KeyCode::KeyW, "W"),
            (KeyCode::Digit4, "4"),
            (KeyCode::F11, "F11"),
            (KeyCode::ShiftLeft, "Left Shift"),
            (KeyCode::ArrowUp, "Up Arrow"),
            (KeyCode::PageDown, "Page Down"),
            (KeyCode::Numpad5, "Numpad 5"),
            (KeyCode::NumpadAdd, "Numpad Add"),
        ];
        for (code, label) in all {
            assert_eq!(key_label(code), label);
        }
    }

    #[test]
    fn wave99_stream_mp_coalescer_throttles_80hz_packets_and_preserves_exact_damage() {
        let mut coalescer = StreamMpCoalescer::default();
        let mut fire_packets = 0usize;
        let mut flare_spawns = 0usize;
        let mut damage_packets = 0usize;
        let mut total_damage = 0.0_f32;
        let hit = StreamHit {
            attacker_id: 1,
            target_id: 2,
            class: WeaponClass::Flame,
            is_bot: false,
            person: false,
        };

        // One second at 80 Hz, 60 damage a tick. Two mounts fire in every tick.
        for tick in 0..80 {
            let t = (tick as f32) * (1.0 / 80.0);
            if coalescer.allow_fire(1, WeaponClass::Flame, t) {
                fire_packets += 1;
                assert!(coalescer.allow_fire(1, WeaponClass::Flame, t));
            }
            if coalescer.allow_flare(1, t) {
                flare_spawns += 1;
            }
            coalescer.record_damage(hit, 60.0, t);
            for (from, damage) in coalescer.flush_due_damage(t) {
                assert_eq!(from, hit);
                damage_packets += 1;
                total_damage += damage;
            }
        }
        // Three idle ticks after the trigger is released the rest goes out.
        for (from, damage) in coalescer.flush_due_damage(1.0 + 3.0 / 80.0) {
            assert_eq!(from, hit);
            damage_packets += 1;
            total_damage += damage;
        }

        assert!(
            (9..=11).contains(&fire_packets),
            "80 Hz laser fire must throttle to ~10 Hz MP packets, got {fire_packets}"
        );
        assert!(
            (11..=14).contains(&flare_spawns),
            "80 Hz laser flare must cap to ~12 Hz billboards, got {flare_spawns}"
        );
        assert!(
            (9..=11).contains(&damage_packets),
            "80 Hz laser damage must coalesce to ~10 Hz MP packets, got {damage_packets}"
        );
        assert!(
            (total_damage - 4800.0).abs() < 1e-3,
            "coalescing must preserve exact 4800 dmg/s total, got {total_damage}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave100_retail_lightning_electric_and_textbg_assets_exist_in_vfs() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.exists() {
            return;
        }
        let vfs = i82_vfs::LocalDirProvider::open(&dir).expect("retail VFS");
        for name in ["lightning.tga", "electric.tga", "textbg.tga", "textbg2.tga"] {
            assert!(
                vfs.exists(name),
                "retail asset {name} must exist in tga.zfs"
            );
        }
        let mut meshes = Assets::<Mesh>::default();
        let mut materials = Assets::<StandardMaterial>::default();
        let mut images = Assets::<Image>::default();
        let vfx = VfxAssets::create(&vfs, &mut meshes, &mut materials, &mut images);
        assert!(
            materials
                .get(&vfx.lightning_mat)
                .and_then(|m| m.base_color_texture.as_ref())
                .is_some(),
            "lightning_mat must bind retail lightning.tga"
        );
        assert!(
            materials
                .get(&vfx.electric_mat)
                .and_then(|m| m.base_color_texture.as_ref())
                .is_some(),
            "electric_mat must bind retail electric.tga"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave103_match_result_json_tracks_retail_20s_exit_deadline_and_excludes_parked_cars() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let msa_bytes = vfs.read_bytes("m10.msa").expect("read m10.msa");
        let msa = parse_msa(&decode_i82_text(&msa_bytes)).expect("parse m10.msa");
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).expect("read m10 mrm");
        let mrm = MrmTerrain::parse(&mrm_bytes).expect("parse m10 mrm");
        let mut session = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::HotPotato,
            true,
        );
        assert!(!session.vehicles.is_empty());
        // Mark the second vehicle as an unoccupied parked car to verify scoreboard/result exclusion.
        if session.vehicles.len() >= 2 {
            session.vehicles[1].occupied = false;
        }
        let parked_id = session.vehicles.get(1).map(|v| v.id);

        // Latch match_over at t = 10.0 s with retail 20.0 s exit deadline (30.0 s).
        session.mode_runtime.match_over = true;
        session.mode_runtime.match_time = 30.0;
        session.mode_runtime.match_exit_deadline = Some(30.0);
        session.mode_runtime.status_banner = "VICTORY!".to_string();

        // At exact equality (30.0 == 30.0), retail 0x100d9829 requires strictly greater -> not due yet.
        let at_eq: serde_json::Value =
            serde_json::from_str(&build_match_result_json(&session)).expect("valid json");
        assert_eq!(at_eq["match_over"].as_bool(), Some(true));
        assert_eq!(at_eq["match_exit_due"].as_bool(), Some(false));
        assert_eq!(at_eq["mode"].as_str(), Some("potato"));
        let scores = at_eq["scores"].as_array().expect("scores array");
        assert!(!scores.is_empty());
        if let Some(pid) = parked_id {
            let wire_pid = session.to_wire_vid(pid);
            assert!(
                scores
                    .iter()
                    .all(|row| row["vid"].as_u64() != Some(u64::from(wire_pid))),
                "unoccupied parked car vid={wire_pid} must be excluded from match results"
            );
        }

        // One step past the 20.0 s deadline -> match_exit_due flips to true.
        session.mode_runtime.match_time = 30.025;
        let past: serde_json::Value =
            serde_json::from_str(&build_match_result_json(&session)).expect("valid json");
        assert_eq!(past["match_exit_due"].as_bool(), Some(true));
        assert_eq!(past["match_exit_remaining_sec"].as_f64(), Some(0.0));
        // Wave 104B: verify signed net_kills / net_saves fields are emitted on every result row.
        let first_row = &past["scores"][0];
        assert!(first_row["net_kills"].is_i64(), "net_kills must be present");
        assert!(first_row["net_saves"].is_i64(), "net_saves must be present");
    }

    #[test]
    fn wave107_horn_and_police_siren_toggle_wav_matches_retail() {
        assert_eq!(resolve_horn_or_siren_wav(false, false), "vhorn4xx.wav");
        assert_eq!(resolve_horn_or_siren_wav(false, true), "vhorn4xx.wav");
        assert_eq!(resolve_horn_or_siren_wav(true, true), "sirenon.wav");
        assert_eq!(resolve_horn_or_siren_wav(true, false), "sirenoff.wav");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave108_decoy_visual_transform_tracks_flare_velocity_and_chaff_descent_burst() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let msa_bytes = vfs.read_bytes("m10.msa").expect("read m10.msa");
        let msa = parse_msa(&decode_i82_text(&msa_bytes)).expect("parse m10.msa");
        let mrm_bytes = vfs.read_bytes(&msa.terrain_file).expect("read m10 mrm");
        let mrm = MrmTerrain::parse(&mrm_bytes).expect("parse m10 mrm");
        let mut session = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            Some("litstock.vdf"),
            GameMode::KillFest,
            false,
        );
        session.spawn_remote_decoy(
            1,
            true,
            Vec3::new(10.0, 60.0, 20.0),
            Vec3::new(0.0, 15.0, 12.0),
        );
        session.spawn_remote_decoy(
            1,
            false,
            Vec3::new(-5.0, 60.0, 8.0),
            Vec3::new(0.0, 38.0, 0.0),
        );
        assert_eq!(session.decoys.len(), 2);

        let flare_tf = decoy_visual_transform(&session.decoys[0], Some(Vec3::ZERO), 0.25);
        assert_eq!(flare_tf.translation, Vec3::new(10.0, 60.0, 20.0));
        assert!(flare_tf.scale.x >= 0.84 && flare_tf.scale.x <= 1.01);

        let chaff_rising = decoy_visual_transform(&session.decoys[1], Some(Vec3::ZERO), 0.25);
        assert_eq!(chaff_rising.translation, Vec3::new(-5.0, 60.0, 8.0));
        assert!(
            chaff_rising.scale.x < 1.2,
            "rising chaff canister should stay compact before descent burst, got {}",
            chaff_rising.scale.x
        );

        // Step chaff past apex until vertical velocity turns negative -> visual burst expands.
        for _ in 0..160 {
            let _ = session.step(i82_sim::FIXED_DT, &i82_sim::PlayerCommand::default());
        }
        let chaff = session
            .decoys
            .iter()
            .find(|d| !d.is_flare)
            .expect("chaff remains live past apex");
        assert!(
            chaff.velocity.y < 0.0,
            "chaff should be descending after apex"
        );
        let chaff_burst = decoy_visual_transform(chaff, Some(Vec3::ZERO), 2.0);
        assert!(
            chaff_burst.scale.x >= 2.4,
            "descending chaff should blossom into full burst cloud, got {}",
            chaff_burst.scale.x
        );
    }

    #[test]
    fn wave110_switch_anim_progress_advances_forward_and_reverses_per_retail_0x100b5480() {
        // Closed at rest stays clamped at 0.0.
        assert_eq!(advance_switch_anim_progress(0.0, false, 0.5, 0.1), 0.0);
        // Zero dt preserves current progress without NaN/drift.
        assert_eq!(advance_switch_anim_progress(0.4, true, 0.5, 0.0), 0.4);
        // Flipping ON plays clip 0 forward (0.0 -> 1.0) over clip duration.
        let p1 = advance_switch_anim_progress(0.0, true, 0.5, 0.25);
        assert!((p1 - 0.5).abs() < 1e-5);
        let p2 = advance_switch_anim_progress(p1, true, 0.5, 0.5);
        assert_eq!(p2, 1.0);
        // Flipping OFF plays clip 0 in reverse (flags=8: 1.0 -> 0.0).
        let p3 = advance_switch_anim_progress(p2, false, 0.5, 0.125);
        assert!((p3 - 0.75).abs() < 1e-5);
        let p4 = advance_switch_anim_progress(p3, false, 0.5, 1.0);
        assert_eq!(p4, 0.0);
        // Degenerate zero-duration clip uses bounded fallback instead of inf/NaN.
        let p5 = advance_switch_anim_progress(0.0, true, 0.0, 0.175);
        assert!((p5 - 0.5).abs() < 1e-5);
    }

    #[test]
    fn wave110_rear_view_mirror_defaults_off_matching_retail_1999() {
        assert!(!RearViewMirrorEnabled::default().0);
    }

    #[test]
    fn wave110_no2_flames_match_retail_grdfir_ribbons_and_gnr_offsets() {
        let mut spec = i82_sim::vehicle::VehiclePhysicsSpec::fallback_muscle();
        spec.weapon_hardpoints = vec![
            ("col_gnr1".to_string(), Vec3::new(-0.8, 0.7, -2.1)),
            ("col_gnr2".to_string(), Vec3::new(0.8, 0.7, -2.1)),
        ];
        let [e0, e1] = no2_emitter_local_offsets(&spec);
        // Retail 0x10059c3b..0x10059ee0: P1 - 0.2*Y + 0.2*(P2-P1) and + 0.8*(P2-P1)
        assert!((e0 - Vec3::new(-0.48, 0.5, -2.1)).length() < 1e-5);
        assert!((e1 - Vec3::new(0.48, 0.5, -2.1)).length() < 1e-5);

        let mut v = VehicleState::spawn(1, 0, "Test", true, true, spec, Vec3::ZERO, Quat::IDENTITY);
        v.no2_timer = 5.0;
        let mut flames = No2FlameState::default();
        // Step 0.25 s at 40 Hz spawn cadence -> 10 spawns per pipe across 2 pipes (20 ribbons)
        for _ in 0..10 {
            flames.step_vehicles(std::slice::from_ref(&v), 0.025);
        }
        assert!(
            flames.ribbons.len() >= 16,
            "expected twin-pipe 40 Hz NO2 ribbon stream, got {}",
            flames.ribbons.len()
        );
        assert!(
            flames.ribbons.iter().any(|r| r.emitter_idx == 0)
                && flames.ribbons.iter().any(|r| r.emitter_idx == 1),
            "both GNR1 and GNR2 tailpipe emitters must spawn ribbons"
        );
        // Frame index advances across 16 GrdFir01..16.bmp frames at 0.04 s/frame.
        let max_frame = flames
            .ribbons
            .iter()
            .map(No2FlameRibbon::frame_index)
            .max()
            .unwrap_or(0);
        assert!(
            max_frame >= 5,
            "ribbons should animate through GrdFir frames, max_frame={max_frame}"
        );
        let q = flames.ribbons[0].quad_vertices(Vec3::ZERO, -Vec3::Z);
        assert!(q[0].z <= 0.0 && q[3].z <= 0.0);
        assert!(q[1].y > q[0].y || (q[1].x - q[0].x).abs() > 1e-3);

        // Turn NO2 off and advance past 0.64 s -> all ribbons expire cleanly.
        v.no2_timer = 0.0;
        for _ in 0..40 {
            flames.step_vehicles(std::slice::from_ref(&v), 0.025);
        }
        assert!(
            flames.ribbons.is_empty(),
            "all NO2 ribbons must expire within 0.64 s after boost ends"
        );
    }

    #[test]
    fn wave112_cockpit_arrow_direction_points_left_right_or_centered() {
        let origin = Vec3::ZERO;
        let right = Vec3::X;
        let fwd = Vec3::Z;
        // Straight ahead within deadzone -> centered (0)
        assert_eq!(
            cockpit_arrow_direction(origin, right, fwd, Vec3::new(0.5, 0.0, 40.0)),
            0
        );
        // To the right -> +1
        assert_eq!(
            cockpit_arrow_direction(origin, right, fwd, Vec3::new(20.0, 0.0, 20.0)),
            1
        );
        // To the left -> -1
        assert_eq!(
            cockpit_arrow_direction(origin, right, fwd, Vec3::new(-20.0, 0.0, 20.0)),
            -1
        );
        // Directly behind -> non-zero turn cue
        assert_ne!(
            cockpit_arrow_direction(origin, right, fwd, Vec3::new(0.0, 0.0, -30.0)),
            0
        );
        // Very close (< 1 m) -> hidden (0)
        assert_eq!(
            cockpit_arrow_direction(origin, right, fwd, Vec3::new(0.3, 0.0, 0.3)),
            0
        );
    }

    #[test]
    fn wave124_mission_presentation_fov_and_music_resolution() {
        assert_eq!(resolve_mission_music_state(Some(0), None), (Some(0), true));
        assert!((resolve_camera_fov_rad(None) - RETAIL_VERTICAL_FOV).abs() < 1e-5);
        assert!((resolve_camera_fov_rad(Some(45.0)) - 45.0_f32.to_radians()).abs() < 1e-5);
        assert!((resolve_camera_fov_rad(Some(15.0)) - 15.0_f32.to_radians()).abs() < 1e-5);
        assert!((resolve_camera_fov_rad(Some(5.0)) - 10.0_f32.to_radians()).abs() < 1e-5);
        assert!((resolve_camera_fov_rad(Some(180.0)) - 120.0_f32.to_radians()).abs() < 1e-5);
        assert!((resolve_camera_fov_rad(Some(f32::NAN)) - RETAIL_VERTICAL_FOV).abs() < 1e-5);

        let mut pres = i82_sim::mission::MissionPresentation::default();
        assert_eq!(
            resolve_mission_music_state(Some(5), Some(&pres)),
            (Some(5), false)
        );
        pres.music_track = Some(9);
        pres.music_paused = true;
        assert_eq!(
            resolve_mission_music_state(Some(5), Some(&pres)),
            (Some(9), true)
        );
        pres.music_track = Some(99);
        assert_eq!(
            resolve_mission_music_state(Some(5), Some(&pres)),
            (Some(5), true)
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave128_mp_team_assignment_relocates_to_team_base_spawn() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !game_dir.exists() {
            return;
        }
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&game_dir) else {
            return;
        };
        let Ok(msa_bytes) = vfs.read_bytes("m10.msa") else {
            return;
        };
        let Ok(msa) = parse_msa(&decode_i82_text(&msa_bytes)) else {
            return;
        };
        let Ok(mrm_bytes) = vfs.read_bytes(&msa.terrain_file) else {
            return;
        };
        let Ok(mrm) = MrmTerrain::parse(&mrm_bytes) else {
            return;
        };
        let mut session = SimSession::from_arena_with_mode(
            "m10.msa",
            &msa,
            mrm,
            &vfs,
            None,
            GameMode::CaptureTheTrout,
            true,
        );
        let pidx = session.player_vehicle_index().unwrap();
        assert_eq!(session.vehicles[pidx].team, 1);
        let blue_spawn = session.vehicles[pidx].position;

        apply_local_team_and_relocate(&mut session, 1);
        assert_eq!(session.vehicles[pidx].position, blue_spawn);

        apply_local_team_and_relocate(&mut session, 2);
        assert_eq!(session.vehicles[pidx].team, 2);
        assert!(
            session.vehicles[pidx].position.distance(blue_spawn) > 10.0,
            "Red player must relocate to Red team spawn rather than overlapping Blue base"
        );
    }

    #[test]
    fn wave136_centered_analog_steer_and_inactive_engine_suppression() {
        // Centered analog stick (gs == 0.0, analog == true) must preserve steer_is_analog = true.
        assert_eq!(
            resolve_vehicle_steer_input(0.0, Some((0.0, 0.0, 0.0, false, false, false, true))),
            (0.0, true)
        );
        // Active keyboard digital steering overrides analog mode.
        assert_eq!(
            resolve_vehicle_steer_input(-1.0, Some((0.0, 0.0, 0.0, false, false, false, true))),
            (-1.0, false)
        );
        // No analog input stays digital.
        assert_eq!(resolve_vehicle_steer_input(0.0, None), (0.0, false));

        // Engine audio loop must suppress when vehicle is wrecked or pending replacement.
        let mut veh = i82_sim::vehicle::VehicleState::spawn(
            1,
            1,
            "Taurus",
            true,
            true,
            i82_sim::vehicle::VehiclePhysicsSpec::fallback_muscle(),
            Vec3::ZERO,
            Quat::IDENTITY,
        );
        veh.engine_running = true;
        assert!(player_engine_loop_active(&veh));
        veh.destroyed = true;
        assert!(!player_engine_loop_active(&veh));
        veh.destroyed = false;
        veh.mission_hidden = true;
        assert!(!player_engine_loop_active(&veh));
    }

    #[test]
    fn wave137_ignition_transition_cues_and_crank_engine_suppression() {
        assert_eq!(
            resolve_ignition_transition_wav(None, Some((1, true, 0.0)), Some("esmarx.wav")),
            None
        );
        assert_eq!(
            resolve_ignition_transition_wav(
                Some((1, false, 0.0)),
                Some((1, true, 1.0)),
                Some("ESMARX.WAV"),
            ),
            Some("esmarx.wav".to_string())
        );
        // Wave 138B: timed police siren delay (0.5/1.0 s) on an already-running car must NOT re-trigger starter audio.
        assert_eq!(
            resolve_ignition_transition_wav(
                Some((1, true, 0.0)),
                Some((1, true, 0.5)),
                Some("elg5star.wav"),
            ),
            None
        );
        assert_eq!(
            resolve_ignition_transition_wav(
                Some((1, true, 1.0)),
                Some((1, true, 0.8)),
                Some("ESMARX.WAV"),
            ),
            None
        );
        assert_eq!(
            resolve_ignition_transition_wav(
                Some((1, false, 0.0)),
                Some((1, false, 3.0)),
                Some("elg5star.wav"),
            ),
            Some("eexonost.wav".to_string())
        );
        assert_eq!(
            resolve_ignition_transition_wav(
                Some((1, true, 0.0)),
                Some((1, false, 0.0)),
                Some("elg5star.wav"),
            ),
            Some("gearwalk.wav".to_string())
        );
    }

    /// Camera offset from the car's origin read from the running 1999 game (stock Dover).
    #[test]
    fn chase_view_matches_live_retail_measurement() {
        let mut spec = i82_sim::vehicle::VehiclePhysicsSpec::fallback_muscle();
        spec.view_radius = 2.914;
        spec.bbox_center = Vec3::new(0.0, 0.929, 0.0);
        let yaw = 0.5;
        let rot = Quat::from_rotation_y(yaw);
        let (eye, look) = retail_chase_view(&spec, Vec3::ZERO, rot, yaw, 10f32.to_radians());
        assert!((eye.xz().length() - 6.759).abs() < 0.01 && (eye.y - 4.306).abs() < 0.01);
        assert!((look.y + 0.1736).abs() < 1e-3);
    }

    #[test]
    fn wave139_snapped_look_priority_and_horizontal_fov_conversion() {
        // Retail 0x100c2d40..0x100c2dbf: side look (+90°/-90°) overrides simultaneous back (180°).
        assert!(
            (resolve_snapped_look_yaw(true, false, true) - std::f32::consts::FRAC_PI_2).abs()
                < 1e-6
        );
        assert!(
            (resolve_snapped_look_yaw(false, true, true) + std::f32::consts::FRAC_PI_2).abs()
                < 1e-6
        );
        // Simultaneous opposing left+right cancels to neutral axis, letting back apply if held, else 0.
        assert!((resolve_snapped_look_yaw(true, true, false)).abs() < 1e-6);
        assert!((resolve_snapped_look_yaw(true, true, true) - std::f32::consts::PI).abs() < 1e-6);
        assert!((resolve_snapped_look_yaw(false, false, true) - std::f32::consts::PI).abs() < 1e-6);

        // Retail 0x10169cb0..0x10169d27: horizontal camSetFOV converts to vertical FOV for 16:9.
        let aspect = 16.0_f32 / 9.0;
        let expected_v = 2.0 * ((90.0_f32.to_radians() * 0.5).tan() / aspect).atan();
        assert!((resolve_camera_fov_rad_for_aspect(Some(90.0), aspect) - expected_v).abs() < 1e-5);
        assert_eq!(
            film_fov_on_tall_window(RETAIL_VERTICAL_FOV, aspect),
            RETAIL_VERTICAL_FOV
        );
        let tall = film_fov_on_tall_window(RETAIL_VERTICAL_FOV, 390.0 / 844.0);
        assert!((tall - 95.0_f32.to_radians()).abs() < 1e-5);
        // Non-positive or NaN horizontal FOV falls back to safe default projection.
        assert!(
            (resolve_camera_fov_rad_for_aspect(Some(-10.0), aspect) - RETAIL_VERTICAL_FOV).abs()
                < 1e-5
        );
        assert!(
            (resolve_camera_fov_rad_for_aspect(Some(0.0), aspect) - RETAIL_VERTICAL_FOV).abs()
                < 1e-5
        );
    }

    #[test]
    fn wave140_mission_actor_animation_resolution() {
        let mut pres = i82_sim::mission::MissionPresentation::default();
        assert_eq!(
            resolve_mission_actor_animation_clip(Some(&pres), 7, 3),
            None
        );
        pres.animations.insert(7, (1, 0));
        assert_eq!(
            resolve_mission_actor_animation_clip(Some(&pres), 7, 3),
            Some((1, true))
        );
        pres.animations.insert(7, (2, 1));
        assert_eq!(
            resolve_mission_actor_animation_clip(Some(&pres), 7, 3),
            Some((2, false))
        );
        pres.animations.insert(7, (5, 0));
        assert_eq!(
            resolve_mission_actor_animation_clip(Some(&pres), 7, 3),
            None
        );
        pres.animations.insert(7, (-1, 0));
        assert_eq!(
            resolve_mission_actor_animation_clip(Some(&pres), 7, 3),
            None
        );
    }

    #[test]
    fn dynamic_light_pool_follows_blasts_and_disappears_when_disabled() {
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(I82RenderConfig::default())
            .add_systems(Update, sync_dynamic_lights_system);
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::default()));
        app.world_mut()
            .spawn(TransientLight::explosion(Vec3::new(4.0, 0.0, 0.0), 6.0));
        app.world_mut()
            .spawn(TransientLight::muzzle(Vec3::ZERO, Quat::IDENTITY, 2));
        let lit = |app: &mut App| {
            app.world_mut()
                .query_filtered::<(&PointLight, &Visibility), With<PooledDynamicLight>>()
                .iter(app.world())
                .map(|(l, v)| (l.intensity, *v == Visibility::Visible))
                .collect::<Vec<_>>()
        };
        let step = |app: &mut App, secs: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_secs_f32(secs));
            app.update();
        };
        step(&mut app, 0.01);
        assert!(lit(&mut app).is_empty(), "Classic must not add lights");

        app.world_mut()
            .resource_mut::<I82RenderConfig>()
            .realism
            .dynamic_lights = true;
        step(&mut app, 0.0);
        step(&mut app, 0.0);
        let pool = lit(&mut app);
        assert_eq!(pool.len(), DYNAMIC_LIGHT_SLOTS);
        assert_eq!(pool.iter().filter(|(_, visible)| *visible).count(), 2);
        assert!(pool.iter().any(|(i, visible)| *visible && *i > 1e6));

        // Both pulses end, their entities are removed, and the pool goes dark but stays allocated.
        for _ in 0..4 {
            step(&mut app, 0.5);
        }
        let pool = lit(&mut app);
        assert_eq!(pool.len(), DYNAMIC_LIGHT_SLOTS);
        assert!(pool.iter().all(|(_, visible)| !visible));
        let mut q = app.world_mut().query::<&TransientLight>();
        assert_eq!(q.iter(app.world()).count(), 0);

        app.world_mut()
            .resource_mut::<I82RenderConfig>()
            .realism
            .dynamic_lights = false;
        step(&mut app, 0.0);
        assert!(lit(&mut app).is_empty());
    }

    #[test]
    fn key_pedal_follows_the_recorded_retail_ramp() {
        // (seconds held or released, pedal) from the launch and hbrake recordings.
        let run = |mut pedal: f32, held, seconds: f32| {
            for _ in 0..(seconds * 1000.0).round() as usize {
                pedal = ease_key_pedal(pedal, held, 0.001);
            }
            pedal
        };
        for (t, want) in [(0.043, 0.478), (0.143, 0.678), (0.246, 0.884), (0.304, 1.0)] {
            assert!((run(0.0, true, t) - want).abs() < 0.015, "{t}");
        }
        for (t, want) in [(0.030, 0.880), (0.101, 0.596), (0.135, 0.460), (0.152, 0.0)] {
            assert!((run(1.0, false, t) - want).abs() < 0.015, "{t}");
        }
    }

    #[test]
    fn wave182_lost_features_vault_synthesizes_m07a_and_20_orphan_stfs() {
        let base = MemoryOverlayProvider::new();
        base.insert(
            "m07.msa",
            b"Mission_Header {\r\n\tMission_Description: \"Construction Site\"\r\n\tTerrain_File {\r\n\t\tFile: m07.mrm\r\n\t}\r\n}\r\n"
                .to_vec(),
        );
        base.insert("m07.map", b"map-data".to_vec());
        base.insert("m07.tga", b"tga-data".to_vec());

        let overlay = MemoryOverlayProvider::new();
        assert!(synthesize_m07a_overlay_from_m07(&base, &overlay));
        assert!(overlay.exists("lostbike.vdf"));
        assert!(overlay.exists("grlirmit.wdf"));
        assert!(overlay.exists("grradmit.wdf"));
        assert!(overlay.exists("m07a.map"));
        assert!(overlay.exists("m07a.tga"));
        for idx in 0..LOST_MUSEUM_LAYOUT.len() {
            assert!(overlay.exists(&format!("lost_orph{idx}.stf")));
        }
        let msa_bytes = overlay.read_bytes("m07a.msa").expect("m07a.msa exists");
        let msa_txt = String::from_utf8(msa_bytes).expect("utf8 m07a.msa");
        assert!(msa_txt.contains("m07a.mrm"));
        assert!(msa_txt.contains("LostVault_mfcannon"));
        assert!(msa_txt.contains("LostVault_aabngsgn"));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave326_lost_signs_are_whole_models_with_their_own_pictures() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        let terrain =
            i82_formats::mrm::MrmTerrain::parse(&vfs.read_bytes("m07a.mrm").unwrap()).unwrap();
        for (new, retail, swaps) in LOST_SIGN_FACES {
            let model = vfs.read_bytes(&format!("{retail}.sbx")).unwrap();
            let model = i82_formats::sbx::SbxModel::parse(&swap_sbx_pictures(&model, swaps))
                .unwrap_or_else(|e| panic!("{new}: {e}"));
            for (from, to) in *swaps {
                let has = |n: &str| {
                    (model.materials.iter()).any(|m| {
                        m.texture_name
                            .as_deref()
                            .is_some_and(|t| t.eq_ignore_ascii_case(n))
                    })
                };
                assert!(has(to) && !has(from), "{new} {to}");
                assert!(vfs.read_bytes(to).is_ok(), "{to}");
            }
            let &(_, lane, ahead, y) =
                (LOST_MUSEUM_LAYOUT.iter().find(|e| e.0 == *new)).expect("it has a place");
            let ground = terrain
                .sample_height(1126.72 + lane, 959.77 + ahead)
                .expect("on the map");
            let foot = (model.nodes.iter())
                .filter_map(|n| Some((n.local_transform, n.mesh.as_ref()?)))
                .flat_map(|(t, m)| {
                    (m.vertices.iter())
                        .map(move |v| v[0] * t[0][1] + v[1] * t[1][1] + v[2] * t[2][1] + t[3][1])
                })
                .map(|v| y + v)
                .fold(f32::MAX, f32::min);
            assert!(
                (foot - ground).abs() < 0.6,
                "{new}: foot {foot}, ground {ground}"
            );
        }
    }

    #[test]
    fn wave224_gameplay_update_systems_initialize_without_b0001_conflicts() {
        let mut world = World::new();
        let mut schedule = Schedule::default();
        schedule.add_systems((
            sync_sim_visuals_system,
            sync_no2_flames_system,
            puffs::shot_puffs_system,
            ground_strips::sync_ground_strips_system,
            sync_decoy_visuals_system,
            sync_cockpit_lamps_system,
            sync_regen_glow_system,
            sync_hand_light_system,
            sync_blown_wheel_materials_system,
            (sync_vehicle_lights_system, sync_street_lamps_system),
            animate_world_props_and_uvs_system,
            step_vfx_and_extras_system,
            sync_world_name_labels_system,
            sync_retail_hud_overlays_system,
            sync_vehicle_paint_damage_system,
            spawn_sbx_vfx_system,
            sync_dynamic_lights_system,
        ));
        schedule
            .initialize(&mut world)
            .expect("gameplay systems must have zero Bevy B0001 query conflicts");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn outdoor_layers_never_reach_the_simulation() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let Ok(vfs) = i82_vfs::LocalDirProvider::open(&dir) else {
            return;
        };
        // Red sunset m12 is the level whose drawn sun moves the most.
        for level in ["m10", "m12"] {
            let run = |layers: &str| {
                let cfg = I82RenderConfig {
                    enhanced_lighting: !layers.is_empty(),
                    raytraced_bake: !layers.is_empty(),
                    realism: i82_render::RealismOptions::parse_list(layers).unwrap(),
                    ..default()
                };
                let mut world = World::new();
                let (_, _, _, mut sim, _) = spawn_playable_arena(
                    &mut world.commands(),
                    level,
                    &vfs,
                    &mut Assets::default(),
                    &mut Assets::default(),
                    &mut Assets::default(),
                    &cfg,
                    CameraMode::Chase,
                    GameMode::KillFest,
                    true,
                    true,
                )
                .unwrap();
                world.flush();
                let mut trace = Vec::new();
                for tick in 0..600 {
                    let cmd = PlayerCommand {
                        vehicle: i82_sim::vehicle::VehicleInput {
                            throttle: 1.0,
                            steer: ((tick / 90) % 3) as f32 - 1.0,
                            fire: tick % 40 < 20,
                            ..default()
                        },
                        ..default()
                    };
                    let events = sim.session.step(FIXED_DT, &cmd);
                    trace.push(format!("{events:?}"));
                    for v in &sim.session.vehicles {
                        trace.push(format!("{:?} {:?} {:?}", v.id, v.position, v.rotation));
                    }
                }
                trace
            };
            let (plain, full) = (run(""), run("all,world"));
            assert!(plain.len() > 600);
            assert!(
                plain == full,
                "{level}: the outdoor layers changed the simulation"
            );
        }
    }

    /// Loads a level the way the game does, drives and shoots, and records everything the
    /// simulation produces. Detailed models must not change one digit of it.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn detailed_models_leave_the_simulation_identical() {
        let game_dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(&game_dir).expect("the game files");
        let play = |layers: &str| {
            let config = I82RenderConfig {
                realism: i82_render::RealismOptions::parse_list(layers).unwrap(),
                ..default()
            };
            let mut world = World::new();
            world.init_resource::<Assets<bevy::mesh::skinning::SkinnedMeshInverseBindposes>>();
            let mut queue = bevy::ecs::world::CommandQueue::default();
            let (_, _, _, mut active, _) = spawn_playable_arena(
                &mut Commands::new(&mut queue, &world),
                "t03",
                &vfs,
                &mut Assets::default(),
                &mut Assets::default(),
                &mut Assets::default(),
                &config,
                CameraMode::Chase,
                GameMode::KillFest,
                true,
                true,
            )
            .unwrap();
            queue.apply(&mut world);
            let people = world
                .query::<&bevy::mesh::skinning::SkinnedMesh>()
                .iter(&world)
                .count();
            let meshes = world.query::<&Mesh3d>().iter(&world).count();
            let sim = &mut active.session;
            let mut log = Vec::new();
            for tick in 0..300 {
                let cmd = PlayerCommand {
                    vehicle: i82_sim::vehicle::VehicleInput {
                        throttle: 1.0,
                        steer: (tick as f32 * 0.05).sin(),
                        fire: tick % 40 < 20,
                        ..default()
                    },
                    ..default()
                };
                let events = sim.step(FIXED_DT, &cmd);
                log.push(format!(
                    "{events:?} {:?} {:?}",
                    sim.vehicles, sim.pedestrian
                ));
            }
            // Walls and props stop shots at the same places.
            let from = sim.player_position() + Vec3::Y;
            for i in 0..720 {
                let (s, c) = (i as f32 / 720.0 * std::f32::consts::TAU).sin_cos();
                let hit = sim
                    .world
                    .solid_ray_fraction(from, from + Vec3::new(s, 0.0, c) * 400.0);
                log.push(format!("{hit:?}"));
            }
            (log, people, meshes)
        };
        let ((off, no_people, few), (on, people, many)) = (play("all"), play("all,models"));
        assert_eq!(no_people, 0);
        assert!(people > 0 && many > few, "the layers did not run");
        for (i, (a, b)) in off.iter().zip(&on).enumerate() {
            assert!(a == b, "record {i} differs");
        }
        assert_eq!(off.len(), on.len());
    }

    #[test]
    fn wave264_target_view_looks_over_the_near_car_at_the_far_one() {
        let (near, far) = (Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.0, 30.0));
        let (eye, look) = target_view(near, far, 2.8);
        assert!(eye.z < -6.0 && eye.z > -7.1, "{eye}");
        assert!(eye.y > 3.5 && look.y < 0.0 && look.z > 0.9, "{eye} {look}");
        // Pressed again: from the other car back at the own one.
        let (eye, look) = target_view(far, near, 2.8);
        assert!(eye.z > 36.0 && look.z < -0.9, "{eye} {look}");
    }
}

#[cfg(test)]
#[test]
fn wave343_the_fixed_views_on_foot_show_the_walker() {
    let feet = Vec3::new(100., 5., 200.);
    for yaw in [0., 1.2] {
        for view in [1, 3] {
            let (eye, target) = cinematic_view_on_foot(feet, yaw, view);
            let to_chest = (feet + Vec3::Y * 1.3 - eye).normalize();
            assert!((target - eye).normalize().dot(to_chest) > 0.97, "{view}");
        }
        // The other two look the walker's way, from behind.
        let ahead = Quat::from_rotation_y(yaw) * Vec3::Z;
        for view in [0, 2] {
            let (eye, target) = cinematic_view_on_foot(feet, yaw, view);
            assert!((target - eye).normalize().dot(ahead) > 0.99);
            assert!((eye - feet).dot(ahead) < -1.);
        }
    }
}
