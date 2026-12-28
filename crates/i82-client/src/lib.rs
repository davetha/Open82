use std::collections::HashMap;
use std::sync::Arc;
#[cfg(target_arch = "wasm32")]
use std::sync::Mutex;

use bevy::asset::RenderAssetUsages;
use bevy::audio::{AudioSink, AudioSource};
use bevy::camera::{CameraOutputMode, Hdr, Viewport};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
#[cfg(target_arch = "wasm32")]
use i82_audio::{
    AnnouncerEvent, event_audio_cue_with_pos_opts, level_ambient_wav, mode_announcer_vo,
};
use i82_audio::{
    EngineAudioMarker, I82AudioBank, MusicAudioMarker, SkidAudioMarker, WeaponLoopAudioMarker,
    component_damage_wav_opt, engine_wav_for_tier, ensure_level_music, hot_potato_alarm_wav,
    is_looping_weapon_wav, mode_announcement_wav, ped_footstep_wav_opt, play_one_shot,
    play_sim_events_audio, radar_warning_wav, rollover_scrape_wav, surface_roll_wav,
    surface_skid_wav, sync_engine_and_skid_audio,
};
use i82_formats::ascii::{decode_i82_text, parse_cdf, parse_msa, parse_vdf};
use i82_formats::image_fmt::{decode_bmp, decode_tga};
use i82_formats::mrm::MrmTerrain;
use i82_formats::sbx::SbxModel;
use i82_render::model::{
    HANDGUN_READY, ModelLod, composite_cockpit_radar_panel, composite_cockpit_weapons_panel,
    resolve_sbx_bytes, sample_sbx_clip, sample_sbx_clip_clamped, sample_uv_offsets,
    sample_vehicle_handgun, spawn_sbx_animated_rig, spawn_sbx_damage_shards, spawn_sbx_model,
    spawn_vehicle, spawn_vehicle_chunks, spawn_vehicle_pov_handgun, spawn_vehicle_with_opts,
    update_cockpit_gauge_mesh,
};
use i82_render::scene::spawn_arena;
use i82_render::sky::{UndergroundLightingConfig, build_distance_fog};
use i82_render::texture::TextureCache;
use i82_render::{
    AmbientPropAnimNode, AnimatedWater, ArenaRoot, BreakablePropVisual, FirstPersonPedArm,
    GateAnimNode, GatePropVisual, HandgunSide, I82RenderConfig, LoadedArenaSummary,
    SbxAnimatedNode, SbxUvAnim, SkyFollowCamera, TrafficLightLens, TrafficLightVisual,
    VehicleBrakeLight, VehicleCockpitVpit, VehicleExteriorBody, VehicleHeadlightFlare,
    VehicleMortar, VehiclePoliceLight, VehiclePovHandgunRig, VehicleRobotFoot, VehicleRobotLimb,
    VehicleRotorBlade, VehicleSteeringWheel, VehicleWeaponTurret, VehicleWheel,
};
use i82_sim::modes::GameMode;
use i82_sim::pedestrian::{ControlMode, HANDGUN_INTERVAL, PedestrianState, ROLL_DURATION};
use i82_sim::vehicle::VehicleState;
use i82_sim::weapons::{HazardKind, SimEvent, WeaponClass};
use i82_sim::{CameraMode, FIXED_DT, PlayerCommand, SimSession};
use i82_ui::{DrivingHudPlugin, HudArtwork, HudState, RearViewMirrorCamera};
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
    pub bots_enabled: bool,
    pub render_config: I82RenderConfig,
    pub window_size: (u32, u32),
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
            bots_enabled: true,
            render_config: I82RenderConfig {
                spawn_static_vehicles: false,
                ..default()
            },
            window_size: (1280, 720),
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
}

#[derive(Resource)]
pub struct ActiveSim {
    pub session: SimSession,
    pub cam_mode: CameraMode,
    pub accumulator: f32,
    pub arena_root: Entity,
    skid_tracks: HashMap<u32, SkidPair>,
    pub prev_vehicle_poses: HashMap<u32, (Vec3, Quat)>,
    pub prev_ped_pose: (Vec3, f32),
    pending_ped_input: i82_sim::pedestrian::PedestrianInput,
    pub chase_yaw: f32,
    pub chase_pitch: f32,
    pub show_scoreboard: bool,
    pub show_wireframe_map: bool,
    pub mp_status: String,
    pub pending_sbx_explosions: Vec<(Vec3, f32)>,
    pub pending_muzzle_flashes: Vec<(Vec3, Quat, u8)>,
    pub pending_sbx_props: Vec<(&'static str, Vec3, f32, f32)>,
    pub last_banner_text: String,
    pub prev_internal_damage: [f32; 4],
    pub prev_in_water: bool,
    pub last_potato_beep_time: f32,
    pub underground_blend: f32,
    pub siren_active: bool,
    pub look_yaw_offset: f32,
    handgun: PovHandgun,
    pub gamepad_input: Option<(f32, f32, f32, bool, bool, bool)>,
    pub pending_actions: Vec<String>,
    pub env_sound_timers: Vec<f32>,
    pub persisted_custom_vdf: Option<String>,
    pub persisted_vehicle_vdf: Option<String>,
    pub persisted_time_limit_min: u32,
    pub persisted_condition_limit: u32,
    pub persisted_team_count: u8,
    pub persisted_potato_timer_sec: u32,
    pub persisted_ai_skill: u8,
    pub persisted_solo_bot_count: Option<usize>,
    pub thunder_timer: f32,
    pub thunder_flash_timer: f32,
    pub thunder_sound_delay: f32,
}

impl ActiveSim {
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
        if let Some(&(prev_pos, prev_rot)) = self.prev_vehicle_poses.get(&vehicle_id) {
            (prev_pos.lerp(pos, alpha), prev_rot.slerp(rot, alpha))
        } else {
            (pos, rot)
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
    pub tire_smoke_mat: Handle<StandardMaterial>,
    pub dust_mat: Handle<StandardMaterial>,
    pub no2_mat: Handle<StandardMaterial>,
    pub skid_mat: Handle<StandardMaterial>,
    pub brass_mat: Handle<StandardMaterial>,
    pub oil_mat: Handle<StandardMaterial>,
    pub mine_mat: Handle<StandardMaterial>,
    pub explosion_mat: Handle<StandardMaterial>,
    pub shockwave_mat: Handle<StandardMaterial>,
    pub flare_mat: Handle<StandardMaterial>,
    pub chaff_mat: Handle<StandardMaterial>,
    pub lars_wave_mat: Handle<StandardMaterial>,
    pub laser_flare_mat: Handle<StandardMaterial>,
    pub chip_fx_mat: Handle<StandardMaterial>,
    pub havik_fx_mat: Handle<StandardMaterial>,
    pub water_wake_mat: Handle<StandardMaterial>,
    pub water_spray_mat: Handle<StandardMaterial>,
    pub dirt_roost_mat: Handle<StandardMaterial>,
    pub grass_roost_mat: Handle<StandardMaterial>,
    pub snow_roost_mat: Handle<StandardMaterial>,
    pub magma_trail_mat: Handle<StandardMaterial>,
    pub havik_trail_mat: Handle<StandardMaterial>,
    pub xplna_mats: [Handle<StandardMaterial>; 8],
    pub paint_spray_mat: Handle<StandardMaterial>,
    pub ir_trail_mat: Handle<StandardMaterial>,
    pub radar_trail_mat: Handle<StandardMaterial>,
    pub chip_gas_mat: Handle<StandardMaterial>,
    pub firx_mat: Handle<StandardMaterial>,
    pub rain_mat: Handle<StandardMaterial>,
    pub snow_mat: Handle<StandardMaterial>,
    pub burn_decal_mat: Handle<StandardMaterial>,
    pub bullet_spark_mat: Handle<StandardMaterial>,
    pub acid_spray_mat: Handle<StandardMaterial>,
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
        let chip_tex = load(&mut tex, images, "tfx_chip.tga").or_else(|| smoke_tex.clone());
        let havik_tex = load(&mut tex, images, "tfx_havik.tga").or_else(|| lasr_tex.clone());
        let wake_tex = load(&mut tex, images, "wfx_wake.tga")
            .or_else(|| load(&mut tex, images, "pfx_wtrail.tga"))
            .or_else(|| dust_tex.clone());
        let water_spray_tex = load(&mut tex, images, "tfx_watr.tga").or_else(|| wake_tex.clone());
        let dirt_roost_tex = load(&mut tex, images, "tfx_dirt.tga").or_else(|| dust_tex.clone());
        let grass_roost_tex = load(&mut tex, images, "tfx_gras.tga").or_else(|| dust_tex.clone());
        let snow_roost_tex = load(&mut tex, images, "tfx_snow.tga").or_else(|| dust_tex.clone());
        let magma_trail_tex = load(&mut tex, images, "tfx_mgma.tga").or_else(|| flam_tex.clone());
        let havik_trail_tex = load(&mut tex, images, "tfx_havk.tga").or_else(|| havik_tex.clone());
        let xplna_mats: [Handle<StandardMaterial>; 8] = std::array::from_fn(|i| {
            let fname = format!("xplna{:02}.tga", i + 1);
            let t = load(&mut tex, images, &fname).or_else(|| flam_tex.clone());
            materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.94, 0.80, 0.95),
                base_color_texture: t,
                emissive: LinearRgba::new(4.8, 2.2, 0.5, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        });
        let paint_tex = load(&mut tex, images, "pfxpaint.tga").or_else(|| smoke_tex.clone());
        let ir_trail_tex = load(&mut tex, images, "tfx_irm.tga").or_else(|| smoke_tex.clone());
        let radar_trail_tex = load(&mut tex, images, "tfx_radm.tga").or_else(|| smoke_tex.clone());
        let chip_gas_tex = load(&mut tex, images, "chipgas.tga").or_else(|| chip_tex.clone());
        let firx_tex = load(&mut tex, images, "pfx_firx.tga").or_else(|| smoke_tex.clone());
        let rain_tex = load(&mut tex, images, "wfx_rain.tga")
            .or_else(|| load(&mut tex, images, "pfx_rain.tga"))
            .or_else(|| dust_tex.clone());
        let snow_tex = load(&mut tex, images, "pfx_snow.tga").or_else(|| dust_tex.clone());
        let burn_decal_tex = load(&mut tex, images, "wfx_burn.tga").or_else(|| oil_tex.clone());
        let bullet_spark_tex = load(&mut tex, images, "wfx_bul1.tga").or_else(|| flam_tex.clone());
        let acid_spray_tex = load(&mut tex, images, "pfx_acid.tga").or_else(|| chip_tex.clone());
        let bul_tex = load(&mut tex, images, "mstreak3.bmp");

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
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            lars_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.96, 0.65, 0.95),
                base_color_texture: lars_tex,
                emissive: LinearRgba::new(9.5, 8.2, 3.2, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            flame_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.92, 0.72, 0.92),
                base_color_texture: flame_tex,
                emissive: LinearRgba::new(3.2, 1.6, 0.3, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            oil_fire_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.85, 0.62, 0.95),
                base_color_texture: oilfire_tex,
                emissive: LinearRgba::new(3.6, 1.2, 0.2, 1.0),
                alpha_mode: AlphaMode::Add,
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
            tire_smoke_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.74, 0.76, 0.80, 0.42),
                base_color_texture: tsmk_tex,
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
            // Authentic 1999 NO2 exhaust flame: pfx_flam.tga golden-orange-white additive sprite
            no2_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.92, 0.74, 0.95),
                base_color_texture: flam_tex.clone(),
                emissive: LinearRgba::new(4.2, 2.4, 0.55, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            skid_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.12, 0.12, 0.12, 0.65),
                base_color_texture: skid_tex,
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.95,
                unlit: true,
                double_sided: true,
                cull_mode: None,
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
            oil_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.85, 0.85, 0.95, 0.92),
                base_color_texture: oil_tex,
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.14,
                metallic: 0.35,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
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
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            shockwave_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.85, 0.60, 0.65),
                base_color_texture: shock_tex,
                emissive: LinearRgba::new(2.0, 1.2, 0.4, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            flare_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.96, 0.78, 0.96),
                base_color_texture: flare_tex,
                emissive: LinearRgba::new(6.5, 5.2, 2.2, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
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
            lars_wave_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.92, 0.65, 0.85),
                base_color_texture: lars_wave_tex,
                emissive: LinearRgba::new(7.5, 4.5, 1.2, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            laser_flare_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.35, 0.25, 0.92),
                base_color_texture: laser_flare_tex,
                emissive: LinearRgba::new(8.0, 1.6, 1.0, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            chip_fx_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.55, 1.0, 0.45, 0.88),
                base_color_texture: chip_tex,
                emissive: LinearRgba::new(1.2, 3.8, 0.9, 1.0),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            havik_fx_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.45, 0.82, 1.0, 0.92),
                base_color_texture: havik_tex,
                emissive: LinearRgba::new(2.0, 5.5, 9.0, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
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
            dirt_roost_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.76, 0.62, 0.44, 0.78),
                base_color_texture: dirt_roost_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            grass_roost_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.88, 0.94, 0.82, 0.72),
                base_color_texture: grass_roost_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            snow_roost_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.95, 0.98, 1.0, 0.84),
                base_color_texture: snow_roost_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            magma_trail_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.48, 0.16, 0.92),
                base_color_texture: magma_trail_tex,
                emissive: LinearRgba::new(5.5, 2.0, 0.4, 1.0),
                alpha_mode: AlphaMode::Add,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            havik_trail_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.45, 0.84, 1.0, 0.92),
                base_color_texture: havik_trail_tex,
                emissive: LinearRgba::new(2.2, 5.2, 8.8, 1.0),
                alpha_mode: AlphaMode::Add,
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
            ir_trail_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.85, 0.85, 0.88, 0.72),
                base_color_texture: ir_trail_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            radar_trail_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.78, 0.90, 0.75),
                base_color_texture: radar_trail_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
            chip_gas_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(0.75, 0.98, 0.32, 0.65),
                base_color_texture: chip_gas_tex,
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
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
            bullet_spark_mat: materials.add(StandardMaterial {
                base_color: Color::srgba(1.0, 0.96, 0.72, 0.95),
                base_color_texture: bullet_spark_tex,
                emissive: LinearRgba::new(7.5, 4.8, 1.4, 1.0),
                alpha_mode: AlphaMode::Add,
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
        }
    }
}

#[derive(Component)]
pub struct SimVehicleVisual {
    pub vehicle_id: u32,
    pub vdf_file: String,
    pub paint_override: Option<String>,
    pub weapon_sig: String,
    pub rendered_destroyed: bool,
}

#[derive(Component)]
pub struct VehicleHeadlight {
    pub vehicle_id: u32,
}

#[derive(Component)]
pub struct LaserBeamVisual {
    pub owner_vehicle_id: u32,
}

#[derive(Component)]
pub struct LaserImpactVisual {
    pub owner_vehicle_id: u32,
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

fn ped_animation_code(ped: &PedestrianState) -> u8 {
    if ped.swimming {
        6
    } else if ped.roll_timer > 0.0 {
        if ped.roll_dir < 0.0 { 3 } else { 4 }
    } else if !ped.grounded {
        2
    } else if ped.handgun_cooldown > 0.05 {
        5
    } else if ped.velocity.with_y(0.0).length_squared() > 0.25 * 0.25 {
        1
    } else {
        0
    }
}

impl PedRig {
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
        if self.clip != clip {
            self.clip = clip;
            self.phase = 0.0;
        }
        let rate = match motion {
            1 => speed / 4.62,
            7 => speed / 1.7,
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
    centers: [Vec3; 2],
    surfaces: [u8; 2],
    half_width: Vec3,
    distance: [f32; 2],
}

impl SkidSample {
    fn from_vehicle(
        v: &VehicleState,
        ground_at: impl Fn(Vec3) -> i82_sim::world::GroundContact,
    ) -> Option<Self> {
        if !v.skidding
            || !v.grounded
            || v.destroyed
            || v.in_water
            || v.speed_mps <= 3.0
            || v.prev_wheel_comp[2] <= 0.0
            || v.prev_wheel_comp[3] <= 0.0
        {
            return None;
        }
        let contacts = [2, 3].map(|i| {
            let mount = v.spec.wheel_offsets[i];
            let probe = v.position + v.rotation * mount.with_y(v.wheel_travel[i]);
            let ground = ground_at(probe);
            (probe.with_y(ground.height + 0.05), ground.surface_index)
        });
        // Align the tread across travel even when the chassis is sliding sideways.
        let lateral = v.velocity.cross(Vec3::Y).normalize_or(v.right());
        Some(Self {
            centers: contacts.map(|(position, _)| position),
            surfaces: contacts.map(|(_, surface)| surface),
            half_width: lateral * 0.21,
            distance: [0.0; 2],
        })
    }
}

#[derive(Default)]
struct SkidPair {
    samples: Vec<SkidSample>,
    meshes: Option<[Handle<Mesh>; 2]>,
    born: f32,
}

impl SkidPair {
    /// Returns true when the pair has new geometry to upload.
    fn push(&mut self, mut sample: SkidSample, now: f32) -> bool {
        if let Some(&last) = self.samples.last() {
            let travel = [0, 1].map(|i| sample.centers[i].distance(last.centers[i]));
            let step = travel[0].max(travel[1]);
            if sample.surfaces != last.surfaces || step > 5.0 || now - self.born >= SKID_LIFETIME {
                // A new surface or a position correction must not bridge the gap.
                self.samples.clear();
                self.meshes = None;
            } else {
                if step < 0.25 {
                    return false;
                }
                if self.samples.len() == SKID_SEGMENTS + 1 {
                    // Preserve the exact seam (including texture phase) across strips.
                    self.samples.clear();
                    self.samples.push(last);
                    self.meshes = None;
                    self.born = now;
                }
                if sample.half_width.dot(last.half_width) < 0.0 {
                    sample.half_width = -sample.half_width;
                }
                sample.distance = [0, 1].map(|i| last.distance[i] + travel[i]);
            }
        }
        if self.samples.is_empty() {
            self.born = now;
        }
        self.samples.push(sample);
        self.samples.len() > 1
    }

    fn mesh(&self, wheel: usize) -> Mesh {
        let count = self.samples.len();
        let mut positions = Vec::with_capacity(count * 2);
        let mut uvs = Vec::with_capacity(count * 2);
        let mut indices = Vec::with_capacity((count - 1) * 6);
        for (i, sample) in self.samples.iter().enumerate() {
            let center = sample.centers[wheel];
            positions.push((center - sample.half_width).to_array());
            positions.push((center + sample.half_width).to_array());
            let v = sample.distance[wheel] / 1.45;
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
            .retain(|id, _| sim.vehicles.iter().any(|v| v.id == *id));
        for vehicle in &sim.vehicles {
            let Some(sample) = SkidSample::from_vehicle(vehicle, |p| sim.world.sample_ground(p))
            else {
                self.skid_tracks.remove(&vehicle.id);
                continue;
            };
            let pair = self.skid_tracks.entry(vehicle.id).or_default();
            if !pair.push(sample, now) {
                continue;
            }
            if let Some(handles) = &pair.meshes {
                for (wheel, handle) in handles.iter().enumerate() {
                    if let Some(mut mesh) = meshes.get_mut(handle) {
                        *mesh = pair.mesh(wheel);
                    }
                }
            } else {
                pair.meshes = Some([0, 1].map(|wheel| {
                    let handle = meshes.add(pair.mesh(wheel));
                    commands.spawn((
                        SkidRibbon { born: pair.born },
                        Mesh3d(handle.clone()),
                        MeshMaterial3d(material.clone()),
                        ChildOf(self.arena_root),
                    ));
                    handle
                }));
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
    /// 0 = central rotating ra22ra22.sbx beacon, 1 = left a_ptcone.sbx pylon, 2 = right a_ptcone.sbx pylon
    pub slot: u8,
}

#[derive(Component)]
pub struct PedestrianVisual;

#[derive(Component)]
pub struct ProjectileVisual {
    pub projectile_id: u64,
}

#[derive(Component)]
pub struct HazardVisual {
    pub hazard_id: u64,
}

#[derive(Component)]
pub struct ExplosionFlash {
    pub age: f32,
    pub max_age: f32,
    pub max_radius: f32,
}

#[derive(Component)]
pub struct AnimatedXplna;

#[derive(Component)]
pub struct FlyingDebris {
    pub velocity: Vec3,
    pub angular_velocity: Vec3,
    pub age: f32,
    pub max_age: f32,
    pub floor_y: f32,
    pub emit_fire_smoke: bool,
}

#[derive(Component)]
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

pub fn build_layered_vfs(
    base: Arc<dyn VfsProvider>,
    extra_overlays: Vec<Arc<dyn VfsProvider>>,
) -> ActiveVfs {
    let user_overlay = Arc::new(MemoryOverlayProvider::new());
    let mut layers: Vec<Arc<dyn VfsProvider>> = Vec::with_capacity(extra_overlays.len() + 2);
    layers.push(user_overlay.clone());
    layers.extend(extra_overlays);
    layers.push(base);
    ActiveVfs {
        provider: Arc::new(LayeredVfs::new(layers)),
        overlay: user_overlay,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_sim_vehicle_mesh(
    commands: &mut Commands,
    parent: Entity,
    vehicle_id: u32,
    vdf_file: &str,
    cdf_override: Option<&str>,
    paint_override: Option<&str>,
    active_weapons: &[(String, String)],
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
    let vdf = parse_vdf(&decode_i82_text(&vdf_bytes)).ok()?;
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
    let entity = spawn_vehicle_with_opts(
        commands,
        Some(parent),
        tf,
        &vdf,
        &cdf,
        lod,
        paint_override,
        active_weapons,
        vfs,
        textures,
        meshes,
        materials,
        images,
    )
    .ok()?;
    let weapon_sig = active_weapons
        .iter()
        .map(|(m, n)| format!("{m}:{n}"))
        .collect::<Vec<_>>()
        .join(",");
    commands.entity(entity).insert(SimVehicleVisual {
        vehicle_id,
        vdf_file: actual_vdf.to_string(),
        paint_override: paint_override.map(|s| s.to_string()),
        weapon_sig,
        rendered_destroyed: destroyed,
    });
    if !destroyed {
        for side in [-0.62_f32, 0.62_f32] {
            commands.spawn((
                VehicleHeadlight { vehicle_id },
                SpotLight {
                    color: Color::srgb(1.0, 0.96, 0.84),
                    intensity: 0.0,
                    range: 75.0,
                    inner_angle: 0.24,
                    outer_angle: 0.56,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_xyz(side, 0.78, 2.25)
                    .looking_at(Vec3::new(side * 0.7, 0.35, 32.0), Vec3::Y),
                ChildOf(entity),
            ));
        }
    }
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
    for (team, sbx) in [(1, "a_cptflb.sbx"), (2, "a_cptflr.sbx")] {
        if let Ok(bytes) = resolve_sbx_bytes(sbx, vfs)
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

    // Retail Race mode checkpoint markers: central ra22ra22.sbx beacon + twin a_ptcone.sbx gate cones
    if let Ok(bytes) = resolve_sbx_bytes("ra22ra22.sbx", vfs)
        && let Ok(model) = SbxModel::parse(&bytes)
        && let Ok(ent) = spawn_sbx_model(
            commands,
            Some(root),
            Transform::from_xyz(0.0, -500.0, 0.0).with_scale(Vec3::splat(2.4)),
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
            .insert((RaceCheckpointVisual { slot: 0 }, Visibility::Hidden));
    }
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
            commands
                .entity(ent)
                .insert((PedestrianVisual, PedRig::default(), Visibility::Hidden));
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
            PedestrianVisual,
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

    let sim =
        SimSession::from_arena_with_mode(&msa_name, &msa, mrm, vfs, None, game_mode, bots_enabled);

    let mut textures = TextureCache::from_config(render_cfg);
    for (vi, veh) in sim.vehicles.iter().enumerate() {
        let wlist: Vec<(String, String)> = sim
            .vehicle_weapons
            .get(vi)
            .map(|slots| {
                slots
                    .iter()
                    .map(|w| (w.mount.clone(), w.id.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if spawn_sim_vehicle_mesh(
            commands,
            root,
            veh.id,
            &veh.spec.vdf_file,
            Some(&veh.spec.cdf_file),
            veh.spec.paint_override.as_deref(),
            &wlist,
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
                let span = (s.max_interval - s.min_interval).max(1.0);
                (s.min_interval.max(4.0) + ((idx as f32 * 13.7) % span)) * 0.45
            }
        })
        .collect();

    Ok((
        root,
        summary,
        fog,
        ActiveSim {
            session: sim,
            cam_mode,
            accumulator: 0.0,
            arena_root: root,
            skid_tracks: HashMap::new(),
            prev_vehicle_poses,
            prev_ped_pose,
            pending_ped_input: default(),
            chase_yaw: init_chase_yaw,
            chase_pitch: 0.174_532_92,
            show_scoreboard: false,
            show_wireframe_map: false,
            mp_status: "SOLO + BOTS".to_string(),
            pending_sbx_explosions: Vec::new(),
            pending_muzzle_flashes: Vec::new(),
            pending_sbx_props: Vec::new(),
            last_banner_text: String::new(),
            prev_internal_damage: [0.0; 4],
            prev_in_water: false,
            last_potato_beep_time: -10.0,
            underground_blend: 0.0,
            siren_active: false,
            look_yaw_offset: 0.0,
            handgun: default(),
            gamepad_input: None,
            pending_actions: Vec::new(),
            env_sound_timers: init_env_timers,
            persisted_custom_vdf: None,
            persisted_vehicle_vdf: None,
            persisted_time_limit_min: 0,
            persisted_condition_limit: 0,
            persisted_team_count: 0,
            persisted_potato_timer_sec: 60,
            persisted_ai_skill: 1,
            persisted_solo_bot_count: None,
            thunder_timer: 11.0,
            thunder_flash_timer: 0.0,
            thunder_sound_delay: -1.0,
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
) {
    *render_cfg = launch.0.render_config.clone();
    let vfx = VfxAssets::create(
        vfs.provider.as_ref(),
        &mut meshes,
        &mut materials,
        &mut images,
    );
    commands.insert_resource(vfx);
    commands.insert_resource(I82AudioBank::new());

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
            ) {
                Ok((_root, summary, fog, active_sim, art)) => {
                    clear_color.0 = fog.color;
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
        Tonemapping::AcesFitted,
        transform,
        FlyCamera {
            yaw,
            pitch,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 65.0_f32.to_radians(),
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
    if let Some(active_sim) = maybe_sim {
        let hud_snap = active_sim.session.hud_snapshot();
        commands.insert_resource(HudState {
            snapshot: hud_snap,
            cam_mode: active_sim.cam_mode,
            look_yaw_offset: active_sim.look_yaw_offset,
            fog_1999: render_cfg.authentic_1999_fog,
            muted: false,
            visible: true,
            show_scoreboard: active_sim.show_scoreboard,
            show_wireframe_map: active_sim.show_wireframe_map,
            mp_status: active_sim.mp_status.clone(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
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

pub fn chase_camera_pose_from_sim(sim_res: &ActiveSim) -> (Vec3, Vec3) {
    let sim = &sim_res.session;
    let mode = sim_res.cam_mode;
    if let Some(pidx) = sim.player_vehicle_index() {
        let v = &sim.vehicles[pidx];
        let (pos, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
        let fwd = (rot * Vec3::Z).normalize_or(Vec3::Z);
        let effective_mode = if v.destroyed && mode != CameraMode::FreeCam {
            CameraMode::Cinematic
        } else {
            mode
        };
        let (raw_pos, target) = match effective_mode {
            CameraMode::Hood => (
                pos + rot * Vec3::new(0.0, v.spec.pov_local.y + 0.28, v.spec.half_length * 0.28),
                pos + fwd * 30.0 + Vec3::Y * 1.25,
            ),
            CameraMode::Interior => {
                // K3: exact cvpitdef.sbx H_camera Position & Interest transformed through H_VPITHANDLE*.
                // Level the side/rear look vector (|look_yaw| >= 0.05 rad) so side-window views look
                // cleanly out the window instead of tilting upward into the dark roof headliner.
                let mut look_dir = v.spec.cockpit_look - v.spec.cockpit_eye;
                if sim_res.look_yaw_offset.abs() >= 0.05 {
                    look_dir.y = 0.0;
                }
                (
                    pos + rot * v.spec.cockpit_eye,
                    pos + rot
                        * (v.spec.cockpit_eye
                            + Quat::from_rotation_y(sim_res.look_yaw_offset) * look_dir),
                )
            }
            CameraMode::Target => {
                // Retail F3 Target View: camera sits behind/above player framing both player & locked target
                let tgt_pos = sim
                    .target_lock
                    .targeted_vehicle_id
                    .and_then(|tid| sim.vehicles.iter().find(|o| o.id == tid && !o.destroyed))
                    .map(|o| {
                        sim_res
                            .interpolated_vehicle_pose(o.id, o.position, o.rotation)
                            .0
                    });
                if let Some(tp) = tgt_pos {
                    let to_t = (tp - pos).normalize_or(fwd);
                    let dist = (1.6 * v.spec.bounding_radius).clamp(5.5, 9.0);
                    (pos - to_t * dist + Vec3::Y * 3.1, tp + Vec3::Y * 1.0)
                } else {
                    let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
                    (pivot - fwd * 6.0 + Vec3::Y * 2.2, pivot + fwd * 8.0)
                }
            }
            CameraMode::Cinematic => {
                let angle = sim.sim_time * 0.35 + 0.55;
                let offset = Vec3::new(angle.sin() * 11.5, 4.2, angle.cos() * 11.5);
                (pos + offset, pos + Vec3::Y * 1.1)
            }
            CameraMode::Chase | CameraMode::FreeCam => {
                // Scale chase pullback & height cleanly for long/tall/wide vehicles (Bus, Semi, UFO, Helicopter, '82rina Robot)
                // while leaving standard muscle cars unchanged.
                let span = v
                    .spec
                    .half_length
                    .max(v.spec.half_width)
                    .max(v.spec.half_height);
                let dist_base = (1.35 * v.spec.bounding_radius).clamp(3.2, 24.0);
                let pullback = (1.38 * dist_base)
                    .max(v.spec.half_length + 3.4)
                    .max(span * 2.15 + 3.5);
                let cam_lift = (0.42 * dist_base)
                    .max(v.spec.bbox_max.y * 0.55)
                    .max(v.spec.half_height * 0.95 + 1.2);
                let pivot = pos + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
                let cam_rot = Quat::from_rotation_y(sim_res.chase_yaw + sim_res.look_yaw_offset)
                    * Quat::from_rotation_x(sim_res.chase_pitch);
                let cam_fwd = (cam_rot * Vec3::Z).normalize_or(Vec3::Z);
                let p = pivot - cam_fwd * pullback + Vec3::Y * cam_lift;
                (p, pivot + cam_fwd * (6.0_f32.max(span * 1.1)))
            }
        };
        if effective_mode == CameraMode::Interior {
            (raw_pos, target)
        } else {
            let min_y = sim.world.sample_ground(raw_pos).height + 0.9;
            (
                Vec3::new(raw_pos.x, raw_pos.y.max(min_y), raw_pos.z),
                target,
            )
        }
    } else {
        let (ppos, pyaw) = sim_res.interpolated_pedestrian_pose();
        let fwd = Vec3::new(pyaw.sin(), 0.0, pyaw.cos());
        let right = fwd.cross(Vec3::Y);
        if matches!(mode, CameraMode::Interior | CameraMode::Hood) {
            let eye = ppos + Vec3::Y * 1.62 + fwd * 0.12;
            (eye, eye + fwd * 14.0)
        } else {
            let raw_pos = ppos - fwd * 4.4 + right * 0.65 + Vec3::Y * 2.2;
            let min_y = sim.world.sample_ground(raw_pos).height + 0.8;
            (
                Vec3::new(raw_pos.x, raw_pos.y.max(min_y), raw_pos.z),
                ppos + fwd * 8.0 + Vec3::Y * 1.45,
            )
        }
    }
}

pub fn chase_camera_pose(sim: &SimSession, mode: CameraMode) -> (Vec3, Vec3) {
    if let Some(pidx) = sim.player_vehicle_index() {
        let v = &sim.vehicles[pidx];
        let fwd = v.forward();
        let (raw_pos, target) = match mode {
            CameraMode::Hood => (
                v.position
                    + v.rotation
                        * Vec3::new(0.0, v.spec.pov_local.y + 0.28, v.spec.half_length * 0.28),
                v.position + fwd * 30.0 + Vec3::Y * 1.25,
            ),
            CameraMode::Interior => (
                v.position + v.rotation * v.spec.cockpit_eye,
                v.position + v.rotation * v.spec.cockpit_look,
            ),
            CameraMode::Target => {
                let tgt_pos = sim
                    .target_lock
                    .targeted_vehicle_id
                    .and_then(|tid| sim.vehicles.iter().find(|o| o.id == tid && !o.destroyed))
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
                let span = v
                    .spec
                    .half_length
                    .max(v.spec.half_width)
                    .max(v.spec.half_height);
                let dist_base = (1.35 * v.spec.bounding_radius).clamp(3.2, 24.0);
                let pullback = (1.38 * dist_base)
                    .max(v.spec.half_length + 3.4)
                    .max(span * 2.15 + 3.5);
                let cam_lift = (0.42 * dist_base)
                    .max(v.spec.bbox_max.y * 0.55)
                    .max(v.spec.half_height * 0.95 + 1.2);
                let pivot = v.position + Vec3::Y * (v.spec.half_height * 0.78 + 0.30);
                let yaw = fwd.x.atan2(fwd.z);
                let cam_rot = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(0.14);
                let cam_fwd = (cam_rot * Vec3::Z).normalize_or(Vec3::Z);
                let p = pivot - cam_fwd * pullback + Vec3::Y * cam_lift;
                (p, pivot + cam_fwd * (6.0_f32.max(span * 1.1)))
            }
        };
        if mode == CameraMode::Interior {
            return (raw_pos, target);
        }
        let min_y = sim.world.sample_ground(raw_pos).height + 0.9;
        (
            Vec3::new(raw_pos.x, raw_pos.y.max(min_y), raw_pos.z),
            target,
        )
    } else {
        let p = &sim.pedestrian;
        let fwd = Vec3::new(p.yaw.sin(), 0.0, p.yaw.cos());
        let right = fwd.cross(Vec3::Y);
        if matches!(mode, CameraMode::Interior | CameraMode::Hood) {
            let eye = p.position + Vec3::Y * 1.62 + fwd * 0.12;
            return (eye, eye + fwd * 14.0);
        }
        let raw_pos = p.position - fwd * 4.4 + right * 0.65 + Vec3::Y * 2.2;
        let min_y = sim.world.sample_ground(raw_pos).height + 0.8;
        (
            Vec3::new(raw_pos.x, raw_pos.y.max(min_y), raw_pos.z),
            p.position + fwd * 8.0 + Vec3::Y * 1.45,
        )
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
    mut engine_sinks: Query<(Entity, &mut AudioSink), With<EngineAudioMarker>>,
    mut skid_sinks: Query<
        (Entity, &mut AudioSink),
        (
            With<SkidAudioMarker>,
            Without<EngineAudioMarker>,
            Without<WeaponLoopAudioMarker>,
            Without<MusicAudioMarker>,
        ),
    >,
    mut weapon_loop_sinks: Query<
        (Entity, &mut AudioSink),
        (
            With<WeaponLoopAudioMarker>,
            Without<EngineAudioMarker>,
            Without<SkidAudioMarker>,
            Without<MusicAudioMarker>,
        ),
    >,
    mut music_sinks: Query<
        (Entity, &mut AudioSink),
        (
            With<MusicAudioMarker>,
            Without<EngineAudioMarker>,
            Without<SkidAudioMarker>,
            Without<WeaponLoopAudioMarker>,
        ),
    >,
    hud_state: Option<ResMut<HudState>>,
) {
    let Some(mut sim_res) = active_sim else {
        return;
    };

    let queued_actions = std::mem::take(&mut sim_res.pending_actions);
    let act = |name: &str| queued_actions.iter().any(|a| a == name);

    if keys.just_pressed(KeyCode::KeyC) || act("cycle_camera") {
        sim_res.cam_mode = sim_res.cam_mode.next();
    }
    // Exact retail bindings.def (0x100c6750): F1=Interior, F2=Chase, F3=Target View (auto-acquire), F4=Cinematic, F7=Hood
    if keys.just_pressed(KeyCode::F1) {
        sim_res.cam_mode = CameraMode::Interior;
    } else if keys.just_pressed(KeyCode::F2) {
        sim_res.cam_mode = CameraMode::Chase;
    } else if keys.just_pressed(KeyCode::F3) {
        if sim_res.session.ensure_enemy_target() {
            sim_res.cam_mode = CameraMode::Target;
        }
    } else if keys.just_pressed(KeyCode::F4) {
        sim_res.cam_mode = CameraMode::Cinematic;
    } else if keys.just_pressed(KeyCode::F7) {
        sim_res.cam_mode = CameraMode::Hood;
    }
    // Retail 0x100c2d40 instant Look Left (+90 deg), Right (-90 deg), Back (180 deg) snap
    sim_res.look_yaw_offset = if keys.pressed(KeyCode::KeyV) || keys.pressed(KeyCode::Numpad2) {
        std::f32::consts::PI
    } else if keys.pressed(KeyCode::BracketLeft) || keys.pressed(KeyCode::Numpad4) {
        std::f32::consts::FRAC_PI_2
    } else if keys.pressed(KeyCode::BracketRight) || keys.pressed(KeyCode::Numpad6) {
        -std::f32::consts::FRAC_PI_2
    } else {
        0.0
    };
    if keys.just_pressed(KeyCode::F5)
        || keys.just_pressed(KeyCode::KeyB)
        || keys.just_pressed(KeyCode::Delete)
        || act("scoreboard")
    {
        sim_res.show_scoreboard = !sim_res.show_scoreboard;
    }
    if keys.just_pressed(KeyCode::F6) {
        let next = sim_res.session.mode_runtime.mode.next();
        sim_res.session.set_game_mode(next);
        #[cfg(target_arch = "wasm32")]
        wasm_entry::queue_outbound_mp_json(format!(
            "{{\"type\":\"mode_changed\",\"mode\":\"{}\"}}",
            next.slug()
        ));
    }
    if keys.just_pressed(KeyCode::KeyR) || act("respawn") {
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
        if carrying_obj {
            sim_res
                .session
                .push_feed("Cannot manual respawn while carrying Trout/Hot Potato!".to_string());
        } else {
            sim_res.session.respawn_player_vehicle();
            sim_res.prev_internal_damage = [0.0; 4];
        }
    }
    if keys.just_pressed(KeyCode::KeyL) || act("headlights") {
        sim_res.session.toggle_player_headlights();
    }
    if keys.just_pressed(KeyCode::KeyP) || act("poetry") {
        // Exact 23 retail SoundType: Poem clips from i82.zfs:master.vol Poetry_Data
        const RETAIL_POEMS: &[&str] = &[
            "ep001v01.wav",
            "ep002v00.wav",
            "ep003v00.wav",
            "ep004v00.wav",
            "ep005v00.wav",
            "ep007v00.wav",
            "ep008v00.wav",
            "ep009v00.wav",
            "ep011v00.wav",
            "ep023v00.wav",
            "gnta4v10.wav",
            "gnta4v11.wav",
            "gnta4v12.wav",
            "gntauv00.wav",
            "gntauv01.wav",
            "gntauv02.wav",
            "gntauv03.wav",
            "gntauv04.wav",
            "gntauv05.wav",
            "gntauv06.wav",
            "gntauv07.wav",
            "gntauv08.wav",
            "gntauv09.wav",
        ];
        let clip = RETAIL_POEMS[((time.elapsed_secs() * 7.0) as usize) % RETAIL_POEMS.len()];
        #[cfg(target_arch = "wasm32")]
        {
            // W1: queue audio VO event only (avoid triple-play via duplicate MP poetry drain/JS keydown)
            wasm_entry::queue_audio_event_json(format!("{{\"vo\":\"{clip}\",\"vol\":0.84}}"));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if let (Some(bank), Some(audio_assets)) =
                (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
            {
                i82_audio::play_one_shot(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    audio_assets,
                    &format!("Data/VO/{clip}"),
                    0.84,
                    time.elapsed_secs(),
                    1.2,
                );
            }
        }
    }
    if keys.just_pressed(KeyCode::KeyM) || act("map") {
        sim_res.show_wireframe_map = !sim_res.show_wireframe_map;
    }
    if keys.just_pressed(KeyCode::KeyU)
        && let Some(bank) = audio_bank.as_deref_mut()
    {
        bank.muted = !bank.muted;
    }

    let in_freecam = sim_res.cam_mode == CameraMode::FreeCam;
    let mut cmd = PlayerCommand::default();
    let mut horn_pressed = false;
    let mut cycled_wpn = false;

    if !in_freecam {
        if sim_res.session.player_control != ControlMode::OnFoot {
            if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
                cmd.vehicle.throttle = 1.0;
            }
            if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
                cmd.vehicle.brake = 1.0;
            }
            let mut steer = 0.0_f32;
            if keys.pressed(KeyCode::KeyA) || keys.pressed(KeyCode::ArrowLeft) {
                steer -= 1.0;
            }
            if keys.pressed(KeyCode::KeyD) || keys.pressed(KeyCode::ArrowRight) {
                steer += 1.0;
            }
            cmd.vehicle.steer = steer;
            cmd.vehicle.handbrake = keys.pressed(KeyCode::ShiftLeft)
                || keys.pressed(KeyCode::ShiftRight)
                || keys.pressed(KeyCode::KeyZ);
            cmd.vehicle.fire =
                keys.pressed(KeyCode::Space) || mouse_buttons.pressed(MouseButton::Left);
            cmd.vehicle.use_special =
                keys.just_pressed(KeyCode::KeyE) || keys.just_pressed(KeyCode::AltRight);
            if let Some((gt, gb, gs, ghb, gfire, gspec)) = sim_res.gamepad_input {
                if gt > 0.05 {
                    cmd.vehicle.throttle = cmd.vehicle.throttle.max(gt.clamp(0.0, 1.0));
                }
                if gb > 0.05 {
                    cmd.vehicle.brake = cmd.vehicle.brake.max(gb.clamp(0.0, 1.0));
                }
                if gs.abs() > 0.05 && steer.abs() < 0.05 {
                    cmd.vehicle.steer = gs.clamp(-1.0, 1.0);
                    cmd.vehicle.steer_is_analog = true;
                }
                cmd.vehicle.handbrake |= ghb;
                cmd.vehicle.fire |= gfire;
                cmd.vehicle.use_special |= gspec;
            }
            cmd.vehicle.toggle_engine = keys.just_pressed(KeyCode::KeyI);
            cmd.cycle_weapon = keys.just_pressed(KeyCode::Tab) || act("cycle_weapon");
            cycled_wpn = cmd.cycle_weapon;
            cmd.cycle_special = keys.just_pressed(KeyCode::KeyQ) || act("cycle_special");
            cmd.toggle_group_weapons = keys.just_pressed(KeyCode::KeyG) || act("group_weapons");
            cmd.cycle_target_enemy = keys.just_pressed(KeyCode::KeyT) || act("target_enemy");
            cmd.cycle_target_friendly = keys.just_pressed(KeyCode::KeyY);
            cmd.fire_in_car_handgun = keys.pressed(KeyCode::KeyK);
            for (slot_i, kc) in [
                KeyCode::Digit1,
                KeyCode::Digit2,
                KeyCode::Digit3,
                KeyCode::Digit4,
                KeyCode::Digit5,
                KeyCode::Digit6,
            ]
            .into_iter()
            .enumerate()
            {
                if keys.pressed(kc) {
                    cmd.fire_hardpoint = Some(slot_i);
                }
            }
            for (spec_i, kc) in [
                KeyCode::Digit7,
                KeyCode::Digit8,
                KeyCode::Digit9,
                KeyCode::Digit0,
            ]
            .into_iter()
            .enumerate()
            {
                if keys.just_pressed(kc) {
                    cmd.use_special_slot = Some(spec_i);
                }
            }
            horn_pressed =
                keys.just_pressed(KeyCode::KeyH) || keys.just_pressed(KeyCode::KeyK) || act("horn");
            if horn_pressed {
                let is_cop = sim_res.session.player_vehicle_index().is_some_and(|pi| {
                    let v = &sim_res.session.vehicles[pi];
                    let l = v.spec.vdf_file.to_ascii_lowercase();
                    l.contains("pol")
                        || v.spec.name.to_ascii_lowercase().contains("cruiser")
                        || v.spec.name.to_ascii_lowercase().contains("police")
                });
                if is_cop {
                    sim_res.siren_active = !sim_res.siren_active;
                }
            }
        } else {
            if keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::ArrowUp) {
                cmd.pedestrian.move_forward += 1.0;
            }
            if keys.pressed(KeyCode::KeyS) || keys.pressed(KeyCode::ArrowDown) {
                cmd.pedestrian.move_forward -= 1.0;
            }
            let mouse_look = mouse_buttons.pressed(MouseButton::Right);
            let left = keys.pressed(KeyCode::KeyA);
            let right = keys.pressed(KeyCode::KeyD);
            if keys.pressed(KeyCode::ArrowLeft) || (left && !mouse_look) {
                cmd.pedestrian.turn_yaw += 2.4;
            }
            if keys.pressed(KeyCode::ArrowRight) || (right && !mouse_look) {
                cmd.pedestrian.turn_yaw -= 2.4;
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
            cmd.pedestrian.jump = keys.just_pressed(KeyCode::Space);
            cmd.pedestrian.roll_left =
                keys.just_pressed(KeyCode::KeyQ) || keys.just_pressed(KeyCode::Numpad7);
            cmd.pedestrian.roll_right =
                keys.just_pressed(KeyCode::KeyE) || keys.just_pressed(KeyCode::Numpad9);
            cmd.pedestrian.fire_handgun =
                mouse_buttons.pressed(MouseButton::Left) || keys.pressed(KeyCode::Enter);
            // Wave 44B: mirror analog gamepad / mobile touch controls cleanly when on foot
            if let Some((gt, gb, gs, ghb, gfire, gspec)) = sim_res.gamepad_input {
                if gt > 0.05 {
                    cmd.pedestrian.move_forward =
                        (cmd.pedestrian.move_forward + gt).clamp(-1.0, 1.0);
                }
                if gb > 0.05 {
                    cmd.pedestrian.move_forward =
                        (cmd.pedestrian.move_forward - gb).clamp(-1.0, 1.0);
                }
                if gs.abs() > 0.05 {
                    cmd.pedestrian.turn_yaw -= gs.clamp(-1.0, 1.0) * 2.4;
                }
                cmd.pedestrian.sprint |= ghb;
                cmd.pedestrian.fire_handgun |= gfire;
                cmd.pedestrian.jump |= gspec;
            }
        }
        cmd.toggle_exit_enter = keys.just_pressed(KeyCode::KeyX) || act("exit_enter");
    }

    // A render frame can be shorter than one 80 Hz tick. Latch edge
    // events until a tick consumes them and never repeat a mouse delta.
    let pending = &mut sim_res.pending_ped_input;
    pending.jump |= cmd.pedestrian.jump;
    pending.roll_left |= cmd.pedestrian.roll_left;
    pending.roll_right |= cmd.pedestrian.roll_right;
    pending.fire_handgun |= cmd.pedestrian.fire_handgun;
    pending.interact_vehicle |= cmd.toggle_exit_enter;

    let prev_mode = sim_res.session.player_control;
    let prev_locked = sim_res.session.target_lock.locked;
    sim_res.accumulator = (sim_res.accumulator + time.delta_secs()).min(0.1);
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
            sub_cmd.pedestrian.turn_yaw += pending.turn_yaw;
        } else {
            sub_cmd.toggle_exit_enter = false;
            sub_cmd.cycle_weapon = false;
            sub_cmd.cycle_special = false;
            sub_cmd.toggle_group_weapons = false;
            sub_cmd.cycle_target_enemy = false;
            sub_cmd.vehicle.use_special = false;
            sub_cmd.use_special_slot = None;
            sub_cmd.vehicle.toggle_engine = false;
            sub_cmd.pedestrian.jump = false;
            sub_cmd.pedestrian.roll_left = false;
            sub_cmd.pedestrian.roll_right = false;
        }
        let was_driving = sim_res.session.player_control != ControlMode::OnFoot;
        let evs = sim_res.session.step(FIXED_DT, &sub_cmd);
        // Observe even short airborne or slip breaks between rendered frames.
        if let Some(assets) = vfx.as_deref() {
            sim_res.step_skids(
                &mut commands,
                &mut meshes,
                &assets.skid_mat,
                time.elapsed_secs(),
            );
        }
        if was_driving && sim_res.session.player_control == ControlMode::OnFoot {
            sim_res.prev_ped_pose = (
                sim_res.session.pedestrian.position,
                sim_res.session.pedestrian.yaw,
            );
        }
        #[cfg(target_arch = "wasm32")]
        {
            let p_vid = match sim_res.session.player_control {
                ControlMode::InVehicle(id) => Some(id),
                ControlMode::OnFoot => None,
            };
            for ev in &evs {
                match ev {
                    SimEvent::WeaponFired {
                        vehicle_id,
                        sound,
                        position,
                        projectile_id,
                        ..
                    } if Some(*vehicle_id) == p_vid || sim_res.session.is_host_bot(*vehicle_id) => {
                        if let Some(pid) = projectile_id
                            && let Some(p) =
                                sim_res.session.projectiles.iter().find(|p| p.id == *pid)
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
                            wasm_entry::queue_outbound_mp_json(format!(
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
                    } if Some(*vehicle_id) == p_vid || sim_res.session.is_host_bot(*vehicle_id) => {
                        let bot_json = if sim_res.session.is_host_bot(*vehicle_id) {
                            format!(",\"bot_id\":{vehicle_id}")
                        } else {
                            ",\"bot_id\":null".to_string()
                        };
                        wasm_entry::queue_outbound_mp_json(format!(
                            "{{\"type\":\"decoy\",\"is_flare\":{is_flare},\"pos\":[{:.2},{:.2},{:.2}],\"velocity\":[{:.2},{:.2},{:.2}]{}}}",
                            position.x, position.y, position.z, velocity.x, velocity.y, velocity.z, bot_json
                        ));
                    }
                    SimEvent::HazardDropped {
                        owner_id,
                        kind,
                        position,
                        radius,
                        damage,
                    } if Some(*owner_id) == p_vid || sim_res.session.is_host_bot(*owner_id) => {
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
                        wasm_entry::queue_outbound_mp_json(format!(
                            "{{\"type\":\"drop_hazard\",\"kind\":\"{kstr}\",\"pos\":[{:.2},{:.2},{:.2}],\"radius\":{:.2},\"damage\":{:.1}{}}}",
                            position.x, position.y, position.z, radius, damage, bot_json
                        ));
                    }
                    SimEvent::VehicleHit {
                        target_id,
                        attacker_id,
                        damage,
                        weapon_class,
                        ..
                    } if (Some(*attacker_id) == p_vid
                        || sim_res.session.is_host_bot(*attacker_id))
                        && sim_res.session.remote_vehicle_ids.contains(target_id) =>
                    {
                        let bot_json = if sim_res.session.is_host_bot(*attacker_id) {
                            format!(",\"bot_id\":{attacker_id}")
                        } else {
                            ",\"bot_id\":null".to_string()
                        };
                        wasm_entry::queue_outbound_mp_json(format!(
                            "{{\"type\":\"damage\",\"target_peer_id\":{},\"amount\":{:.1},\"weapon_class\":\"{}\"{}}}",
                            target_id,
                            damage,
                            weapon_class.slug(),
                            bot_json
                        ));
                    }
                    SimEvent::VehicleDestroyed {
                        target_id,
                        attacker_id,
                        ..
                    } if Some(*target_id) == p_vid => {
                        let att_json = match attacker_id {
                            Some(aid) => {
                                format!(
                                    ",\"attacker_peer_id\":{}",
                                    sim_res.session.to_wire_vid(*aid)
                                )
                            }
                            None => String::new(),
                        };
                        wasm_entry::queue_outbound_mp_json(format!(
                            "{{\"type\":\"killed\"{att_json}}}"
                        ));
                    }
                    SimEvent::PropBroken { prop_id, .. } => {
                        let vel = sim_res
                            .session
                            .world
                            .breakables
                            .iter()
                            .find(|b| b.prop_id == *prop_id)
                            .map(|b| b.impact_velocity)
                            .unwrap_or(Vec3::new(0.0, 4.0, 14.0));
                        wasm_entry::queue_outbound_mp_json(format!(
                            "{{\"type\":\"break_prop\",\"prop_id\":{prop_id},\"velocity\":[{:.2},{:.2},{:.2}]}}",
                            vel.x, vel.y, vel.z
                        ));
                    }
                    _ => {}
                }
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
    let fired = step_events.iter().any(|ev| {
        matches!(ev,
            SimEvent::WeaponFired { vehicle_id, sound, .. } if local_handgun(*vehicle_id, sound)
        )
    });
    let (mode, look) = (sim_res.cam_mode, sim_res.look_yaw_offset);
    sim_res
        .handgun
        .advance(driver, mode, look, fired, time.delta_secs().min(0.1));

    if let Some(vfx_assets) = vfx {
        for ev in &step_events {
            match ev {
                SimEvent::Explosion { position, radius } => {
                    sim_res
                        .pending_sbx_explosions
                        .push((*position + Vec3::Y * 0.7, (*radius).max(2.5)));
                    commands.spawn((
                        ExplosionFlash {
                            age: 0.0,
                            max_age: 0.55,
                            max_radius: (*radius).max(2.5),
                        },
                        Mesh3d(vfx_assets.decal_mesh.clone()),
                        MeshMaterial3d(vfx_assets.shockwave_mat.clone()),
                        Transform::from_translation(*position + Vec3::Y * 0.22),
                        ChildOf(sim_res.arena_root),
                    ));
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
                    for k in 0..5 {
                        let a = (k as f32) * std::f32::consts::TAU / 5.0;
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
                SimEvent::VehicleDestroyed { position, .. } => {
                    sim_res
                        .pending_sbx_explosions
                        .push((*position + Vec3::Y * 0.9, 6.2));
                    commands.spawn((
                        ExplosionFlash {
                            age: 0.0,
                            max_age: 0.70,
                            max_radius: 7.0,
                        },
                        Mesh3d(vfx_assets.decal_mesh.clone()),
                        MeshMaterial3d(vfx_assets.shockwave_mat.clone()),
                        Transform::from_translation(*position + Vec3::Y * 0.25),
                        ChildOf(sim_res.arena_root),
                    ));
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
                    for k in 0..10 {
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
                SimEvent::VehicleHit {
                    position,
                    weapon_class: WeaponClass::Slug | WeaponClass::Cannon,
                    ..
                } => {
                    // Original 1999 wfx_bul1.tga metallic impact spark burst
                    for k in 0..3 {
                        let a = (k as f32) * std::f32::consts::TAU / 3.0
                            + (sim_res.session.sim_time * 13.0);
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(
                                    a.cos() * 4.5,
                                    3.2 + (k as f32) * 1.1,
                                    a.sin() * 4.5,
                                ),
                                age: 0.0,
                                max_age: 0.24,
                                start_scale: 0.48,
                                end_scale: 0.12,
                                gravity: 14.0,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_assets.bullet_spark_mat.clone()),
                            Transform::from_translation(*position + Vec3::Y * 0.25),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                SimEvent::LarsImpact { position } => {
                    commands.spawn((
                        ExplosionFlash {
                            age: 0.0,
                            max_age: 1.45,
                            max_radius: 45.0,
                        },
                        Mesh3d(vfx_assets.decal_mesh.clone()),
                        MeshMaterial3d(vfx_assets.lars_wave_mat.clone()),
                        Transform::from_translation(*position + Vec3::Y * 0.4),
                        ChildOf(sim_res.arena_root),
                    ));
                }
                SimEvent::KarpoonHit { class, position } => {
                    if *class == WeaponClass::KarpoonMagma {
                        sim_res.pending_sbx_props.push((
                            "a_magma.sbx",
                            *position + Vec3::Y * 1.5,
                            4.0,
                            1.0,
                        ));
                    }
                    if *class == WeaponClass::KarpoonChip {
                        // W1: emit retail chipgas.tga noxious gas cloud around struck vehicle
                        for k in 0..6 {
                            let a = (k as f32) * std::f32::consts::TAU / 6.0;
                            commands.spawn((
                                ParticleVfx {
                                    velocity: Vec3::new(a.cos() * 1.4, 1.1, a.sin() * 1.4),
                                    age: 0.0,
                                    max_age: 2.2,
                                    start_scale: 1.5,
                                    end_scale: 4.2,
                                    gravity: -0.25,
                                },
                                Mesh3d(vfx_assets.billboard_mesh.clone()),
                                MeshMaterial3d(vfx_assets.chip_gas_mat.clone()),
                                Transform::from_translation(*position + Vec3::Y * 1.2),
                                ChildOf(sim_res.arena_root),
                            ));
                        }
                    }
                    let mat = if *class == WeaponClass::KarpoonChip {
                        vfx_assets.chip_fx_mat.clone()
                    } else {
                        vfx_assets.havik_fx_mat.clone()
                    };
                    for k in 0..5 {
                        let a = (k as f32) * std::f32::consts::TAU / 5.0;
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(a.cos() * 2.5, 2.2, a.sin() * 2.5),
                                age: 0.0,
                                max_age: 0.95,
                                start_scale: 0.9,
                                end_scale: 2.8,
                                gravity: -0.5,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(mat.clone()),
                            Transform::from_translation(*position + Vec3::Y * 1.1),
                            ChildOf(sim_res.arena_root),
                        ));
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
                    if *is_flare {
                        sim_res
                            .pending_sbx_props
                            .push(("mflare1.sbx", *position, 2.4, 1.0));
                    }
                    for k in 0..4 {
                        let spread = (k as f32 - 1.5) * 1.4;
                        let vel =
                            *velocity + Vec3::new(spread, (k % 2) as f32 * 1.2, -spread * 0.5);
                        commands.spawn((
                            ParticleVfx {
                                velocity: vel,
                                age: 0.0,
                                max_age: if *is_flare { 2.4 } else { 2.8 },
                                start_scale: if *is_flare { 0.85 } else { 1.4 },
                                end_scale: if *is_flare { 0.35 } else { 3.6 },
                                gravity: if *is_flare { 9.5 } else { 1.8 },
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
                    ..
                } => {
                    // The POV flash is attached to the animated POF instead
                    // of spawning a machine-gun flash in front of the bumper.
                    if local_handgun(*vehicle_id, sound) && sim_res.handgun.side.is_some() {
                        continue;
                    }
                    let shooter_rot = sim_res
                        .session
                        .vehicles
                        .iter()
                        .find(|v| v.id == *vehicle_id)
                        .map(|v| v.rotation)
                        .unwrap_or(Quat::IDENTITY);
                    match class {
                        WeaponClass::Slug => {
                            sim_res
                                .pending_muzzle_flashes
                                .push((*position, shooter_rot, 0));
                            let s = ((sim_res.session.sim_time * 97.0).sin()) * 0.5 + 0.5;
                            commands.spawn((
                                ParticleVfx {
                                    velocity: Vec3::new(2.2 + s * 1.6, 3.8 + s * 1.5, -1.5),
                                    age: 0.0,
                                    max_age: 0.65,
                                    start_scale: 0.16,
                                    end_scale: 0.16,
                                    gravity: 19.6,
                                },
                                Mesh3d(vfx_assets.billboard_mesh.clone()),
                                MeshMaterial3d(vfx_assets.brass_mat.clone()),
                                Transform::from_translation(*position),
                                ChildOf(sim_res.arena_root),
                            ));
                        }
                        WeaponClass::Rocket
                        | WeaponClass::IrMissile
                        | WeaponClass::RadarMissile => {
                            sim_res
                                .pending_muzzle_flashes
                                .push((*position, shooter_rot, 1));
                        }
                        WeaponClass::Mortar => {
                            sim_res
                                .pending_muzzle_flashes
                                .push((*position, shooter_rot, 2));
                        }
                        WeaponClass::Laser => {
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
                SimEvent::VehicleCollision {
                    position,
                    carbide_cutters: true,
                    ..
                } => {
                    // W2: Carbide Kutters metal-shearing spark burst on ramming contact
                    for k in 0..8 {
                        let a = (k as f32) * std::f32::consts::TAU / 8.0;
                        commands.spawn((
                            ParticleVfx {
                                velocity: Vec3::new(
                                    a.cos() * 6.5,
                                    3.2 + (k % 3) as f32 * 1.4,
                                    a.sin() * 6.5,
                                ),
                                age: 0.0,
                                max_age: 0.42,
                                start_scale: 0.35,
                                end_scale: 0.08,
                                gravity: 15.0,
                            },
                            Mesh3d(vfx_assets.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_assets.flame_mat.clone()),
                            Transform::from_translation(*position + Vec3::Y * 0.7),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
                _ => {}
            }
        }
    }

    let active_weapon_loop_wav: Option<String> = if cmd.vehicle.fire
        && sim_res.session.player_control != ControlMode::OnFoot
        && let Some(pidx) = sim_res.session.player_vehicle_index()
        && !sim_res.session.vehicles[pidx].destroyed
    {
        let slots = &sim_res.session.vehicle_weapons[pidx];
        let sel = sim_res.session.selected_weapon;
        slots
            .get(sel)
            .filter(|w| w.ammo > 0 || w.max_ammo == 0)
            .and_then(|w| {
                let s = w.firing_sound.to_ascii_lowercase();
                if is_looping_weapon_wav(&s) {
                    Some(s)
                } else {
                    None
                }
            })
    } else {
        None
    };

    let now_secs = time.elapsed_secs();
    let frame_dt = time.delta_secs();
    let (
        eng_wav_opt,
        skid_wav_opt,
        roll_wav_opt,
        rpm_val,
        speed_val,
        grounded_val,
        eng_run_val,
        skidding_val,
        on_foot_val,
    ) = if let Some(pidx) = sim_res.session.player_vehicle_index() {
        let v = &sim_res.session.vehicles[pidx];
        let sfc_name = sim_res
            .session
            .world
            .surface_def(v.surface_index)
            .map(|s| s.name.as_str());
        let (skid_w, roll_w) = if v.in_water {
            ("twatslid.wav", "twatroll.wav")
        } else {
            (surface_skid_wav(sfc_name), surface_roll_wav(sfc_name))
        };
        (
            Some(engine_wav_for_tier(
                v.spec.engine_tier,
                v.spec.engine_sound.as_deref(),
                v.spec.engine_perf_sound.as_deref(),
            )),
            Some(skid_w.to_string()),
            Some(roll_w.to_string()),
            v.rpm,
            v.speed_mps,
            v.grounded,
            v.engine_running,
            v.skidding,
            false,
        )
    } else {
        (None, None, None, 0.0, 0.0, false, false, false, true)
    };

    // Detect mode banner announcements, internal component damage thresholds, and Hot Potato urgency beeps
    let mut extra_one_shots: Vec<(&'static str, f32, f32)> = Vec::new();
    let cur_banner = sim_res.session.mode_runtime.status_banner.clone();
    if cur_banner != sim_res.last_banner_text {
        if let Some(wav) = mode_announcement_wav(&cur_banner) {
            extra_one_shots.push((wav, 0.62, 0.85));
        }
        sim_res.last_banner_text = cur_banner;
    }
    if let Some(pidx) = sim_res.session.player_vehicle_index() {
        let (pv_id, pv_destroyed, cur_dmg) = {
            let pv = &sim_res.session.vehicles[pidx];
            (
                pv.id,
                pv.destroyed,
                [
                    pv.internal_damage.engine,
                    pv.internal_damage.transmission,
                    pv.internal_damage.suspension,
                    pv.internal_damage.brakes,
                ],
            )
        };
        let lost_audio = audio_bank.as_deref().is_some_and(|b| b.lost_features_audio);
        if !pv_destroyed {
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

        if let Some(p) = &sim_res.session.mode_runtime.potato
            && p.carrier_vehicle_id == Some(pv_id)
            && !pv_destroyed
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
        if !pv_destroyed && now_in_water && !sim_res.prev_in_water && pv.speed_mps > 3.0 {
            extra_one_shots.push(("twatimpa.wav", 0.72, 0.80));
        }
        if !pv_destroyed && pv.up().y < 0.0 && pv.speed_mps > 2.5 {
            extra_one_shots.push((rollover_scrape_wav(), 0.58, 0.55));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !pv_destroyed && pv.threats.fire_timer > 0.0 {
                extra_one_shots.push(("vfirblaz.wav", 0.55, 1.40));
            }
            if !pv_destroyed && (pv.threats.stall_timer > 0.0 || pv.internal_damage.engine >= 0.75)
            {
                extra_one_shots.push(("eexonost.wav", 0.52, 1.80));
            }
        }
        sim_res.prev_in_water = now_in_water;
        let incoming_radar = sim_res.session.projectiles.iter().any(|pr| {
            pr.target_vehicle_id == Some(pv_id)
                && matches!(pr.class, WeaponClass::RadarMissile | WeaponClass::IrMissile)
        });
        if !pv_destroyed && incoming_radar {
            extra_one_shots.push((radar_warning_wav(), 0.62, 0.45));
        }
    }

    let mut env_periodic_wavs: Vec<String> = Vec::new();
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
                *timer = es.min_interval.max(8.0) + frac * span;
                env_periodic_wavs.push(es.file.to_ascii_lowercase());
            }
        }
        // R11: Weather_Thunderstorm lightning flash + delayed bthunder.wav on m07/m15
        if sim_mut.session.world.weather == i82_formats::ascii::WeatherKind::Thunderstorm {
            sim_mut.thunder_flash_timer = (sim_mut.thunder_flash_timer - frame_dt).max(0.0);
            sim_mut.thunder_timer -= frame_dt;
            if sim_mut.thunder_timer <= 0.0 {
                let frac = ((now_secs * 11.7).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                sim_mut.thunder_timer = 9.0 + frac * 15.0;
                sim_mut.thunder_flash_timer = 0.16;
                sim_mut.thunder_sound_delay = 0.55 + frac * 1.25;
            }
            if sim_mut.thunder_sound_delay >= 0.0 {
                sim_mut.thunder_sound_delay -= frame_dt;
                if sim_mut.thunder_sound_delay < 0.0 {
                    env_periodic_wavs.push("bthunder.wav".to_string());
                }
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let (Some(bank), Some(audio_assets)) =
            (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
        {
            for wav in &env_periodic_wavs {
                i82_audio::play_one_shot(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    audio_assets,
                    wav,
                    0.28,
                    now_secs,
                    4.0,
                );
            }
        }
    }

    let listener_pos = sim_res.session.player_position();
    // Use the main view (never the rear-view mirror), including look-around
    // and orbit cameras. The previous rendered frame has already been propagated.
    let listener_right = camera.single().map_or(Vec3::NEG_X, |tf| {
        tf.right().as_vec3().with_y(0.0).normalize_or(Vec3::NEG_X)
    });
    #[cfg(target_arch = "wasm32")]
    {
        let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
        let speed_pitch = (0.62 + (rpm_val / 6500.0).clamp(0.0, 1.0) * 1.18).clamp(0.55, 1.9);
        let eng_vol = if muted || !eng_run_val || on_foot_val {
            0.0
        } else {
            (0.20 + (rpm_val / 6500.0) * 0.26) * 0.65
        };
        let skid_vol = if muted || !skidding_val || on_foot_val {
            0.0
        } else {
            0.32 * 0.65
        };
        let road_vol = if muted || !grounded_val || on_foot_val || speed_val < 1.5 {
            0.0
        } else {
            ((speed_val / 32.0).clamp(0.0, 1.0) * 0.24) * 0.65
        };
        let road_pitch = (0.72 + (speed_val / 38.0).clamp(0.0, 1.0) * 0.55).clamp(0.70, 1.35);
        let weather_ambient = match sim_res.session.world.weather {
            i82_formats::ascii::WeatherKind::Thunderstorm
            | i82_formats::ascii::WeatherKind::Raining => Some("envrain2.wav".to_string()),
            _ => None,
        };
        let msa_loop_ambient = weather_ambient.or_else(|| {
            sim_res
                .session
                .world
                .env_sounds
                .iter()
                .find(|s| s.min_interval <= 0.0 && s.max_interval <= 0.0)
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
            0.14
        };
        if !muted {
            for wav in &env_periodic_wavs {
                wasm_entry::queue_audio_event_json(format!("{{\"wav\":\"{wav}\",\"vol\":0.28}}"));
            }
        }
        let wpn_str = if muted || on_foot_val {
            ""
        } else {
            active_weapon_loop_wav.as_deref().unwrap_or("")
        };
        let siren_vol = if muted || !sim_res.siren_active || on_foot_val {
            0.0
        } else {
            0.42
        };
        let (fire_loop_vol, stall_loop_vol) = if muted || on_foot_val {
            (0.0_f32, 0.0_f32)
        } else if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let pv = &sim_res.session.vehicles[pidx];
            let f = if !pv.destroyed && pv.threats.fire_timer > 0.0 {
                0.48
            } else {
                0.0
            };
            let s = if !pv.destroyed
                && (pv.threats.stall_timer > 0.0 || pv.internal_damage.engine >= 0.75)
            {
                0.44
            } else {
                0.0
            };
            (f, s)
        } else {
            (0.0, 0.0)
        };
        let eng_name = eng_wav_opt.as_deref().unwrap_or("engxohig.wav");
        let skid_name = skid_wav_opt.as_deref().unwrap_or("tconskid.wav");
        let road_name = roll_wav_opt.as_deref().unwrap_or("tconroll.wav");
        wasm_entry::set_audio_state_json(format!(
            "{{\"engineWav\":\"{eng_name}\",\"enginePitch\":{speed_pitch:.3},\"engineVol\":{eng_vol:.3},\"skidWav\":\"{skid_name}\",\"skidVol\":{skid_vol:.3},\"roadWav\":\"{road_name}\",\"roadVol\":{road_vol:.3},\"roadPitch\":{road_pitch:.3},\"ambientWav\":\"{ambient_wav}\",\"ambientVol\":{ambient_vol:.3},\"sirenWav\":\"siren.wav\",\"sirenVol\":{siren_vol:.3},\"fireLoopWav\":\"vfirblaz.wav\",\"fireLoopVol\":{fire_loop_vol:.3},\"stallLoopWav\":\"eexonost.wav\",\"stallLoopVol\":{stall_loop_vol:.3},\"weaponLoopWav\":\"{wpn_str}\",\"muted\":{muted}}}"
        ));
        if !muted && let Some(bank) = audio_bank.as_deref_mut() {
            let lost_audio = bank.lost_features_audio;
            for ev in &step_events {
                if let Some((wav, vol, min_int, ev_pos)) =
                    event_audio_cue_with_pos_opts(ev, lost_audio)
                {
                    let (dist_scale, pan) =
                        i82_audio::event_stereo_mix(ev_pos, listener_pos, listener_right);
                    if dist_scale > 0.0 && bank.allow_one_shot(&wav, now_secs, min_int) {
                        wasm_entry::queue_audio_event_json(format!(
                            "{{\"wav\":\"{wav}\",\"vol\":{:.3},\"pan\":{pan:.3}}}",
                            (vol * 0.65 * dist_scale).clamp(0.0, 1.0)
                        ));
                    }
                }
                let vo_ev = match ev {
                    SimEvent::VehicleDestroyed { .. } => Some((AnnouncerEvent::Kill, 5.0)),
                    SimEvent::FeedMessage(m) => {
                        let low = m.to_ascii_lowercase();
                        if low.contains("victory") || low.contains("has won") {
                            Some((AnnouncerEvent::Victory, 6.0))
                        } else if low.contains("has scored with") {
                            Some((AnnouncerEvent::TroutScored, 4.0))
                        } else if low.contains("has saved") {
                            Some((AnnouncerEvent::TroutSaved, 4.0))
                        } else if low.contains("has taken") && low.contains("trout") {
                            Some((AnnouncerEvent::TroutTaken, 4.0))
                        } else if low.contains("held the hot potato too long") {
                            Some((AnnouncerEvent::HotPotatoBoom, 4.0))
                        } else if low.contains("has the hot potato") {
                            Some((AnnouncerEvent::HotPotatoPass, 4.0))
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some((aev, min_vo)) = vo_ev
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
                if bank.allow_one_shot(wav, now_secs, min_int) {
                    wasm_entry::queue_audio_event_json(format!(
                        "{{\"wav\":\"{wav}\",\"vol\":{:.3}}}",
                        (vol * 0.65).clamp(0.0, 1.0)
                    ));
                }
            }
            if horn_pressed && bank.allow_one_shot("vhorn4xx.wav", now_secs, 0.35) {
                let is_cop = sim_res.session.player_vehicle_index().is_some_and(|pi| {
                    let v = &sim_res.session.vehicles[pi];
                    let l = v.spec.vdf_file.to_ascii_lowercase();
                    l.contains("pol")
                        || v.spec.name.to_ascii_lowercase().contains("cruiser")
                        || v.spec.name.to_ascii_lowercase().contains("police")
                });
                let wav = if is_cop {
                    if sim_res.siren_active {
                        "sirenon.wav"
                    } else {
                        "sirenoff.wav"
                    }
                } else {
                    "vhorn4xx.wav"
                };
                wasm_entry::queue_audio_event_json(format!("{{\"wav\":\"{wav}\",\"vol\":0.54}}"));
            }
            if cmd.vehicle.toggle_engine {
                let (eng_on, start_wav) = sim_res
                    .session
                    .player_vehicle_index()
                    .map(|pi| {
                        let v = &sim_res.session.vehicles[pi];
                        (
                            v.engine_running,
                            v.spec
                                .start_sound
                                .as_deref()
                                .unwrap_or("elg5star.wav")
                                .to_ascii_lowercase(),
                        )
                    })
                    .unwrap_or((false, "elg5star.wav".to_string()));
                let wav = if eng_on {
                    start_wav
                } else {
                    "gearwalk.wav".to_string()
                };
                if bank.allow_one_shot(&wav, now_secs, 0.30) {
                    wasm_entry::queue_audio_event_json(format!(
                        "{{\"wav\":\"{wav}\",\"vol\":0.56}}"
                    ));
                }
            }
            if cycled_wpn && bank.allow_one_shot("wpselect.wav", now_secs, 0.12) {
                wasm_entry::queue_audio_event_json(
                    "{\"wav\":\"wpselect.wav\",\"vol\":0.40}".to_string(),
                );
            }
            if prev_mode != sim_res.session.player_control {
                let wav = if sim_res.session.player_control == ControlMode::OnFoot {
                    "poutocar.wav"
                } else {
                    "pintocar.wav"
                };
                wasm_entry::queue_audio_event_json(format!("{{\"wav\":\"{wav}\",\"vol\":0.52}}"));
            }
            if !prev_locked && sim_res.session.target_lock.locked {
                if bank.allow_one_shot("clockon3.wav", now_secs, 0.30) {
                    wasm_entry::queue_audio_event_json(
                        "{\"wav\":\"clockon3.wav\",\"vol\":0.56}".to_string(),
                    );
                }
            } else if sim_res.session.target_lock.lock_progress > 0.08
                && !sim_res.session.target_lock.locked
                && bank.allow_one_shot("clockon2.wav", now_secs, 0.42)
            {
                wasm_entry::queue_audio_event_json(
                    "{\"wav\":\"clockon2.wav\",\"vol\":0.40}".to_string(),
                );
            }
            if let Some(pidx) = sim_res.session.player_vehicle_index() {
                let pv = &sim_res.session.vehicles[pidx];
                if sim_res.session.world.is_on_regen_pad(pv.position)
                    && !pv.destroyed
                    && bank.allow_one_shot("regen.wav", now_secs, 0.85)
                {
                    wasm_entry::queue_audio_event_json(
                        "{\"wav\":\"regen.wav\",\"vol\":0.50}".to_string(),
                    );
                }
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
                        if bank.allow_one_shot(step_wav, now_secs, stride_dt) {
                            wasm_entry::queue_audio_event_json(format!(
                                "{{\"wav\":\"{step_wav}\",\"vol\":0.38}}"
                            ));
                        }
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
            skid_wav_opt.as_deref(),
            active_weapon_loop_wav.as_deref(),
            rpm_val,
            eng_run_val,
            skidding_val,
            on_foot_val,
            &mut engine_sinks,
            &mut skid_sinks,
            &mut weapon_loop_sinks,
        );
        ensure_level_music(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            sim_res.session.world.music_track,
            &mut music_sinks,
        );
        play_sim_events_audio(
            &mut commands,
            bank,
            vfs.provider.as_ref(),
            assets,
            &step_events,
            listener_pos,
            listener_right,
            now_secs,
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
        let _ = (&roll_wav_opt, speed_val, grounded_val);
        if horn_pressed {
            let is_cop = sim_res.session.player_vehicle_index().is_some_and(|pi| {
                let v = &sim_res.session.vehicles[pi];
                let l = v.spec.vdf_file.to_ascii_lowercase();
                l.contains("pol")
                    || v.spec.name.to_ascii_lowercase().contains("cruiser")
                    || v.spec.name.to_ascii_lowercase().contains("police")
            });
            let wav = if is_cop {
                "sirenon.wav"
            } else {
                "vhorn4xx.wav"
            };
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                wav,
                0.75,
                now_secs,
                0.35,
            );
        }
        if cmd.vehicle.toggle_engine {
            let (eng_on, start_wav) = sim_res
                .session
                .player_vehicle_index()
                .map(|pi| {
                    let v = &sim_res.session.vehicles[pi];
                    (
                        v.engine_running,
                        v.spec
                            .start_sound
                            .as_deref()
                            .unwrap_or("elg5star.wav")
                            .to_ascii_lowercase(),
                    )
                })
                .unwrap_or((false, "elg5star.wav".to_string()));
            let wav = if eng_on {
                start_wav
            } else {
                "gearwalk.wav".to_string()
            };
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                &wav,
                0.76,
                now_secs,
                0.30,
            );
        }
        if cycled_wpn {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                "wpselect.wav",
                0.55,
                now_secs,
                0.12,
            );
        }
        if prev_mode != sim_res.session.player_control {
            let wav = if sim_res.session.player_control == ControlMode::OnFoot {
                "poutocar.wav"
            } else {
                "pintocar.wav"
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
        if !prev_locked && sim_res.session.target_lock.locked {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                "clockon3.wav",
                0.76,
                now_secs,
                0.30,
            );
        } else if sim_res.session.target_lock.lock_progress > 0.08
            && !sim_res.session.target_lock.locked
        {
            play_one_shot(
                &mut commands,
                bank,
                vfs.provider.as_ref(),
                assets,
                "clockon2.wav",
                0.55,
                now_secs,
                0.42,
            );
        }
        if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let pv = &sim_res.session.vehicles[pidx];
            if sim_res.session.world.is_on_regen_pad(pv.position)
                && pv.speed_mps < 9.0
                && !pv.destroyed
            {
                play_one_shot(
                    &mut commands,
                    bank,
                    vfs.provider.as_ref(),
                    assets,
                    "regen.wav",
                    0.65,
                    now_secs,
                    0.85,
                );
            }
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

    let muted = audio_bank.as_deref().is_some_and(|b| b.muted);
    let snap = sim_res.session.hud_snapshot();
    if let Some(mut hud) = hud_state {
        hud.snapshot = snap;
        hud.cam_mode = sim_res.cam_mode;
        hud.fog_1999 = render_cfg.authentic_1999_fog;
        hud.muted = muted;
        hud.look_yaw_offset = sim_res.look_yaw_offset;
        hud.visible = true;
        hud.show_scoreboard = sim_res.show_scoreboard;
        hud.show_wireframe_map = sim_res.show_wireframe_map;
        hud.mp_status = sim_res.mp_status.clone();
    } else {
        commands.insert_resource(HudState {
            snapshot: snap,
            cam_mode: sim_res.cam_mode,
            look_yaw_offset: sim_res.look_yaw_offset,
            fog_1999: render_cfg.authentic_1999_fog,
            muted,
            visible: true,
            show_scoreboard: sim_res.show_scoreboard,
            show_wireframe_map: sim_res.show_wireframe_map,
            mp_status: sim_res.mp_status.clone(),
            target_screen_norm: None,
            target_offscreen_dir: None,
            target_internal_frac: 1.0,
            target_armor_frac: 1.0,
        });
    }
}

/// Retail DLL 0x101a51b2 / 0x101b2860 (V2): renders each active Cutting Laser as a persistent
/// `tfx_lasr.tga` beam spanning muzzle -> hit point plus an `lfhlaser.tga` impact flare.
#[allow(clippy::type_complexity)]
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

    let mut existing_beams: HashMap<u32, Entity> = HashMap::new();
    for (ent, bv, mut tf) in &mut beam_q {
        if let Some(b) = beams
            .iter()
            .find(|b| b.owner_vehicle_id == bv.owner_vehicle_id)
        {
            let diff = b.end_point - b.origin;
            let len = diff.length().max(0.2);
            tf.translation = (b.origin + b.end_point) * 0.5;
            tf.look_to(diff / len, Vec3::Y);
            tf.scale = Vec3::new(0.20, 0.20, len);
            existing_beams.insert(bv.owner_vehicle_id, ent);
        } else {
            commands.entity(ent).despawn();
        }
    }
    let mut existing_impacts: HashMap<u32, Entity> = HashMap::new();
    for (ent, iv, mut tf, mut vis) in &mut impact_q {
        if let Some(b) = beams
            .iter()
            .find(|b| b.owner_vehicle_id == iv.owner_vehicle_id)
        {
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
            existing_impacts.insert(iv.owner_vehicle_id, ent);
        } else {
            commands.entity(ent).despawn();
        }
    }

    for b in beams {
        if !existing_beams.contains_key(&b.owner_vehicle_id) {
            let diff = b.end_point - b.origin;
            let len = diff.length().max(0.2);
            let mut tf = Transform::from_translation((b.origin + b.end_point) * 0.5);
            tf.look_to(diff / len, Vec3::Y);
            tf.scale = Vec3::new(0.20, 0.20, len);
            commands.spawn((
                LaserBeamVisual {
                    owner_vehicle_id: b.owner_vehicle_id,
                },
                Mesh3d(vfx.unit_beam_mesh.clone()),
                MeshMaterial3d(vfx.laser_mat.clone()),
                tf,
                ChildOf(sim_res.arena_root),
            ));
        }
        if !existing_impacts.contains_key(&b.owner_vehicle_id) {
            let mut tf = Transform::from_translation(b.end_point);
            if let Some(cp) = cam_pos {
                tf.look_to((cp - b.end_point).normalize_or(Vec3::Z), Vec3::Y);
            }
            tf.scale = Vec3::splat(1.85);
            commands.spawn((
                LaserImpactVisual {
                    owner_vehicle_id: b.owner_vehicle_id,
                },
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_sim_visuals_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    vfx: Option<Res<VfxAssets>>,
    mut veh_q: Query<
        (Entity, &mut Transform, &mut SimVehicleVisual),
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
        (&ChildOf, &VehicleWheel, &mut Transform),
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
    (render_cfg, mut meshes, mut materials, mut images): (
        Option<Res<I82RenderConfig>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<Image>>,
    ),
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;

    let mut respawn_mesh: Vec<(Entity, usize, bool)> = Vec::new();
    let mut veh_entity_map: HashMap<Entity, (f32, f32, [f32; 4], [bool; 4])> = HashMap::new();
    let mut seen_vids: HashMap<u32, Entity> = HashMap::new();
    for (entity, mut tf, vis) in &mut veh_q {
        if let Some((vi, v)) = sim
            .vehicles
            .iter()
            .enumerate()
            .find(|(_, v)| v.id == vis.vehicle_id)
        {
            let (interp_pos, interp_rot) =
                sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
            tf.translation = interp_pos;
            tf.rotation = interp_rot;
            veh_entity_map.insert(
                entity,
                (v.wheel_spin, v.steer_angle, v.wheel_travel, v.wheel_blown),
            );
            seen_vids.insert(v.id, entity);
            let wsig = sim
                .vehicle_weapons
                .get(vi)
                .map(|slots| {
                    slots
                        .iter()
                        .map(|w| format!("{}:{}", w.mount, w.id))
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            if vis.rendered_destroyed != v.destroyed
                || !vis.vdf_file.eq_ignore_ascii_case(&v.spec.vdf_file)
                || vis.paint_override != v.spec.paint_override
                || vis.weapon_sig != wsig
            {
                let just_exploded = !vis.rendered_destroyed && v.destroyed;
                respawn_mesh.push((entity, vi, just_exploded));
            }
        } else {
            commands.entity(entity).despawn();
        }
    }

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
            .map(TextureCache::from_config)
            .unwrap_or_default();
        for (entity, vi, just_exploded) in respawn_mesh {
            commands.entity(entity).despawn();
            let v = &sim.vehicles[vi];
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
                    let radial = (cpos - v.position).normalize_or(Vec3::new(a.cos(), 0.6, a.sin()));
                    commands.entity(cent).insert(FlyingDebris {
                        velocity: v.velocity * 0.45
                            + radial * (9.0 + (ci % 4) as f32 * 3.5)
                            + Vec3::Y * (12.0 + (ci % 3) as f32 * 4.0),
                        angular_velocity: Vec3::new(a.cos() * 11.0, 9.0, a.sin() * 11.0),
                        age: 0.0,
                        max_age: 4.5,
                        floor_y,
                        emit_fire_smoke: true,
                    });
                }
            }
            let wlist: Vec<(String, String)> = sim
                .vehicle_weapons
                .get(vi)
                .map(|slots| {
                    slots
                        .iter()
                        .map(|w| (w.mount.clone(), w.id.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let _ = spawn_sim_vehicle_mesh(
                &mut commands,
                sim_res.arena_root,
                v.id,
                &v.spec.vdf_file,
                Some(&v.spec.cdf_file),
                v.spec.paint_override.as_deref(),
                &wlist,
                v.position,
                v.rotation,
                v.destroyed,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            );
        }
        for vi in missing_vids {
            let v = &sim.vehicles[vi];
            let wlist: Vec<(String, String)> = sim
                .vehicle_weapons
                .get(vi)
                .map(|slots| {
                    slots
                        .iter()
                        .map(|w| (w.mount.clone(), w.id.clone()))
                        .collect()
                })
                .unwrap_or_default();
            let _ = spawn_sim_vehicle_mesh(
                &mut commands,
                sim_res.arena_root,
                v.id,
                &v.spec.vdf_file,
                Some(&v.spec.cdf_file),
                v.spec.paint_override.as_deref(),
                &wlist,
                v.position,
                v.rotation,
                v.destroyed,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            );
        }
    }

    for (parent, wheel, mut wtf) in &mut wheel_q {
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
            && !trout.at_home
        {
            *vis = Visibility::Inherited;
            tf.translation = trout.position;
            tf.rotation = Quat::from_rotation_y(sim.sim_time * 2.2);
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if let Ok((mut tf, mut vis)) = potato_q.single_mut() {
        if let Some(potato) = &sim.mode_runtime.potato {
            *vis = Visibility::Inherited;
            tf.translation = potato.position;
            tf.rotation = Quat::from_rotation_y(potato.spin_angle);
        } else {
            *vis = Visibility::Hidden;
        }
    }

    if let Ok((mut ptf, mut pvis)) = ped_q.single_mut() {
        let fp_ped = sim.player_control == ControlMode::OnFoot
            && matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood);
        if sim.player_control == ControlMode::OnFoot && !fp_ped {
            *pvis = Visibility::Inherited;
            let (ppos, pyaw) = sim_res.interpolated_pedestrian_pose();
            ptf.translation = ppos;
            ptf.rotation = Quat::from_rotation_y(pyaw);
        } else {
            *pvis = Visibility::Hidden;
        }
    }

    if let Some(vfx) = vfx {
        let mut textures = TextureCache::new();
        let mut existing_proj: HashMap<u64, Entity> = HashMap::new();
        for (e, pv, mut tf) in &mut proj_q {
            if let Some(p) = sim.projectiles.iter().find(|p| p.id == pv.projectile_id) {
                tf.translation = p.position;
                let dir = p.velocity.normalize_or(Vec3::Z);
                tf.look_to(dir, Vec3::Y);
                existing_proj.insert(pv.projectile_id, e);
            } else {
                commands.entity(e).despawn();
            }
        }
        for p in &sim.projectiles {
            if existing_proj.contains_key(&p.id) {
                continue;
            }
            let mut tf = Transform::from_translation(p.position);
            tf.look_to(p.velocity.normalize_or(Vec3::Z), Vec3::Y);
            let sbx_name = match p.class {
                WeaponClass::Rocket => Some("mrlfirit.sbx"),
                // Wave 43A (A2): dedicated retail 3D IR / Radar missile meshes
                WeaponClass::IrMissile => Some("grlirmis.sbx"),
                WeaponClass::RadarMissile => Some("grradmis.sbx"),
                WeaponClass::Mortar => Some("mmortar1.sbx"),
                WeaponClass::Slug => Some("mbullet3.sbx"),
                WeaponClass::KarpoonChip
                | WeaponClass::KarpoonHavik
                | WeaponClass::KarpoonMagma => Some("mhakarpo.sbx"),
                _ => None,
            };
            let mut spawned_sbx = false;
            if let Some(name) = sbx_name
                && let Ok(bytes) = resolve_sbx_bytes(name, vfs.provider.as_ref())
                    .or_else(|_| resolve_sbx_bytes("missile1.sbx", vfs.provider.as_ref()))
                && let Ok(model) = SbxModel::parse(&bytes)
                && let Ok(ent) = spawn_sbx_model(
                    &mut commands,
                    Some(sim_res.arena_root),
                    tf,
                    &model,
                    ModelLod::All,
                    None,
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                commands.entity(ent).insert(ProjectileVisual {
                    projectile_id: p.id,
                });
                spawned_sbx = true;
            }
            if !spawned_sbx {
                let (mesh, mat) = match p.class {
                    WeaponClass::Rocket
                    | WeaponClass::IrMissile
                    | WeaponClass::RadarMissile
                    | WeaponClass::Mortar => (vfx.rocket_mesh.clone(), vfx.rocket_mat.clone()),
                    WeaponClass::Laser => (vfx.laser_beam_mesh.clone(), vfx.laser_mat.clone()),
                    WeaponClass::OrbitalUplink => {
                        tf.scale = Vec3::new(3.5, 3.5, 42.0);
                        (vfx.laser_beam_mesh.clone(), vfx.lars_mat.clone())
                    }
                    WeaponClass::Flame => (vfx.billboard_mesh.clone(), vfx.flame_mat.clone()),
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
            if existing_haz.contains_key(&h.id) {
                continue;
            }
            if h.kind == HazardKind::ProximityMine
                && let Ok(bytes) = resolve_sbx_bytes("mdmine.sbx", vfs.provider.as_ref())
                && let Ok(model) = SbxModel::parse(&bytes)
                && let Ok(ent) = spawn_sbx_model(
                    &mut commands,
                    Some(sim_res.arena_root),
                    Transform::from_translation(h.position + Vec3::Y * 0.14),
                    &model,
                    ModelLod::Lod1,
                    None,
                    vfs.provider.as_ref(),
                    &mut textures,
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
            let (mesh, mat, scale) = match h.kind {
                HazardKind::OilSlick => (
                    vfx.decal_mesh.clone(),
                    vfx.oil_mat.clone(),
                    Vec3::new(h.radius * 2.1, 1.0, h.radius * 2.1),
                ),
                HazardKind::FirePatch => (
                    vfx.decal_mesh.clone(),
                    vfx.oil_fire_mat.clone(),
                    Vec3::new(h.radius * 1.9, 1.0, h.radius * 1.9),
                ),
                HazardKind::ProximityMine => (
                    vfx.decal_mesh.clone(),
                    vfx.mine_mat.clone(),
                    Vec3::splat(0.75),
                ),
            };
            commands.spawn((
                HazardVisual { hazard_id: h.id },
                Mesh3d(mesh),
                MeshMaterial3d(mat),
                Transform::from_translation(h.position + Vec3::Y * 0.08).with_scale(scale),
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
            let t = exp.age / exp.max_age;
            let s = (0.35 + t * exp.max_radius).max(0.2);
            tf.scale = Vec3::splat(s);
        }
    }
}

#[derive(Default)]
pub struct CockpitPanelSpriteCache {
    loaded: bool,
    weapons_base: Vec<u8>,
    radar_base: Vec<u8>,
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
            let slots1: &[(u8, usize, usize)] = &[
                (0, 0, 16),
                (1, 0, 32),
                (2, 0, 80),
                (3, 64, 0),
                (4, 64, 16),
                (5, 64, 32),
                (6, 64, 80),
                (7, 64, 96),
                (8, 64, 112),
                (10, 0, 64),
                (11, 0, 48),
                (16, 0, 96),
            ];
            for &(key, x0, y0) in slots1 {
                self.weapon_icons.insert(
                    key,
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
            let slots2: &[(u8, usize, usize)] = &[
                (9, 0, 0),
                (12, 0, 16),
                (13, 0, 32),
                (14, 0, 48),
                (15, 0, 64),
            ];
            for &(key, x0, y0) in slots2 {
                self.weapon_icons.insert(
                    key,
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

fn cockpit_weapon_icon_key(class: WeaponClass) -> u8 {
    match class {
        WeaponClass::Slug => 0,
        WeaponClass::Cannon => 1,
        WeaponClass::Rocket => 2,
        WeaponClass::IrMissile => 3,
        WeaponClass::RadarMissile => 4,
        WeaponClass::Flame => 5,
        WeaponClass::DropperOil => 6,
        WeaponClass::DropperFire => 7,
        WeaponClass::DropperMine => 8,
        WeaponClass::DropperPaint => 9,
        WeaponClass::Mortar => 10,
        WeaponClass::Laser => 11,
        WeaponClass::OrbitalUplink => 12,
        WeaponClass::KarpoonChip => 13,
        WeaponClass::KarpoonHavik => 14,
        WeaponClass::KarpoonMagma => 15,
        _ => 16,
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
        (&i82_render::VehicleCockpitLamp, &mut Visibility),
        Without<i82_render::VehicleCockpitGauge>,
    >,
    mut gauge_q: Query<
        (
            &mut i82_render::VehicleCockpitGauge,
            &Mesh3d,
            &MeshMaterial3d<StandardMaterial>,
            &mut Visibility,
        ),
        Without<i82_render::VehicleCockpitLamp>,
    >,
    mut wpn_panel_q: Query<&mut i82_render::VehicleCockpitWeaponPanel>,
    rdr_panel_q: Query<&i82_render::VehicleCockpitRadarPanel>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let in_cockpit =
        sim_res.cam_mode == CameraMode::Interior && sim.player_control != ControlMode::OnFoot;
    let pv = sim.vehicles.iter().find(|v| v.is_player && !v.destroyed);
    let t = time.elapsed_secs();

    for (lamp, mut vis) in &mut lamp_q {
        if !in_cockpit {
            *vis = Visibility::Hidden;
            continue;
        }
        let Some(v) = pv else {
            *vis = Visibility::Hidden;
            continue;
        };
        let lit = match lamp.kind {
            i82_render::CockpitLampKind::Acid => v.threats.oil_slick_timer > 0.0,
            i82_render::CockpitLampKind::Fire => {
                v.threats.fire_timer > 0.0 && ((t * 6.0) as u32).is_multiple_of(2)
            }
            i82_render::CockpitLampKind::Heat => {
                v.threats.ir_lock && ((t * 8.0) as u32).is_multiple_of(2)
            }
            i82_render::CockpitLampKind::Radar => {
                v.threats.radar_lock && ((t * 8.0) as u32).is_multiple_of(2)
            }
            i82_render::CockpitLampKind::Brake => {
                let d = v.internal_damage.brakes;
                d > 0.2 && (d > 0.85 || ((t * (2.0 + d * 6.0)) as u32).is_multiple_of(2))
            }
            i82_render::CockpitLampKind::Engine => {
                let d = v.internal_damage.engine;
                d > 0.2 && (d > 0.85 || ((t * (2.0 + d * 6.0)) as u32).is_multiple_of(2))
            }
            i82_render::CockpitLampKind::Suspension => {
                let d = v.internal_damage.suspension;
                d > 0.2 && (d > 0.85 || ((t * (2.0 + d * 6.0)) as u32).is_multiple_of(2))
            }
            i82_render::CockpitLampKind::Transmission => {
                let d = v.internal_damage.transmission;
                d > 0.2 && (d > 0.85 || ((t * (2.0 + d * 6.0)) as u32).is_multiple_of(2))
            }
        };
        *vis = if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    // K2 & K4: animate cockpit damage bar (G_dammeter) and 8-segment speed/tach meters
    for (mut gauge, mesh_handle, mat_handle, mut vis) in &mut gauge_q {
        if !in_cockpit {
            continue;
        }
        let Some(v) = pv else {
            *vis = Visibility::Hidden;
            continue;
        };
        let (quant, q_frac) = match gauge.kind {
            i82_render::CockpitGaugeKind::Damage => {
                let f = v.condition_fraction().clamp(0.0, 1.0);
                let q = (f * 100.0).round() as i16;
                (q, q as f32 / 100.0)
            }
            i82_render::CockpitGaugeKind::Speed => {
                let mph = v.speed_mps * 2.236_936;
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
        *vis = if quant <= 0 {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if quant != gauge.last_quant {
            gauge.last_quant = quant;
            if let Some(mut mesh) = meshes.get_mut(&mesh_handle.0) {
                update_cockpit_gauge_mesh(&mut mesh, gauge.x_left, gauge.x_right, q_frac);
            }
            if gauge.kind == i82_render::CockpitGaugeKind::Damage
                && let Some(mut mat) = materials.get_mut(&mat_handle.0)
            {
                mat.base_color = if q_frac > 0.6 {
                    Color::srgb(0.18, 0.92, 0.25)
                } else if q_frac > 0.3 {
                    Color::srgb(0.95, 0.85, 0.14)
                } else {
                    Color::srgb(0.95, 0.18, 0.14)
                };
            }
        }
    }

    // H1: live 3D cockpit overhead G_weapons & G_Radar compositing in Interior view
    if in_cockpit && let Some(vfs) = vfs {
        cache.ensure_loaded(vfs.provider.as_ref());
        let snap = sim.hud_snapshot();

        if !wpn_panel_q.is_empty() {
            let mut sig: u64 = (snap.selected_weapon as u64)
                | ((snap.selected_special as u64) << 8)
                | ((snap.weapons_grouped as u64) << 16);
            let mut w_rows: Vec<(u8, bool, f32)> = Vec::new();
            for (idx, w) in snap.weapons.iter().take(6).enumerate() {
                let k = cockpit_weapon_icon_key(w.class);
                let sel = snap.weapons_grouped || idx == snap.selected_weapon;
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
            let blips: Vec<(f32, f32, [u8; 3], bool)> = snap
                .radar_blips
                .iter()
                .map(|b| {
                    let rgb = match b.kind {
                        i82_sim::RadarBlipKind::Ally => [64, 155, 255],
                        i82_sim::RadarBlipKind::EmptyCar => [64, 232, 92],
                        i82_sim::RadarBlipKind::TroutBlue => [50, 140, 255],
                        i82_sim::RadarBlipKind::TroutRed => [255, 58, 48],
                        i82_sim::RadarBlipKind::TroutGold => [255, 212, 40],
                        i82_sim::RadarBlipKind::TroutGrey => [205, 210, 218],
                        i82_sim::RadarBlipKind::HotPotato => [255, 160, 28],
                        i82_sim::RadarBlipKind::RaceCheckpoint => [255, 240, 48],
                        i82_sim::RadarBlipKind::Enemy => [255, 52, 42],
                    };
                    (b.rel_x, b.rel_z, rgb, b.targeted)
                })
                .collect();
            let sweep_angle = (t * 2.1).rem_euclid(std::f32::consts::TAU);
            for panel in &rdr_panel_q {
                if let Some(mut img) = images.get_mut(&panel.image)
                    && let Some(data) = img.data.as_mut()
                {
                    composite_cockpit_radar_panel(data, &cache.radar_base, sweep_angle, &blips);
                }
            }
        }
    }
}

pub fn sync_race_checkpoints_system(
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    mut cp_q: Query<(&RaceCheckpointVisual, &mut Transform, &mut Visibility)>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let Some(race) = &sim.mode_runtime.race else {
        for (_, _, mut vis) in &mut cp_q {
            *vis = Visibility::Hidden;
        }
        return;
    };
    if race.checkpoints.is_empty() {
        return;
    }
    let next_idx = sim
        .vehicles
        .iter()
        .find(|v| v.is_player)
        .and_then(|pv| {
            sim.mode_runtime
                .scores
                .iter()
                .find(|r| r.vehicle_id == pv.id)
                .map(|r| r.next_checkpoint)
        })
        .unwrap_or(0)
        % race.checkpoints.len();
    let cp = race.checkpoints[next_idx];
    let next_after = race.checkpoints[(next_idx + 1) % race.checkpoints.len()];
    let tangent = Vec3::new(next_after.x - cp.x, 0.0, next_after.z - cp.z).normalize_or(Vec3::Z);
    let right = Vec3::new(tangent.z, 0.0, -tangent.x).normalize_or(Vec3::X);
    let t = time.elapsed_secs();

    for (marker, mut tf, mut vis) in &mut cp_q {
        *vis = Visibility::Inherited;
        match marker.slot {
            0 => {
                // Floating rotating ra22ra22.sbx beacon overhead at checkpoint center
                let y = sim.world.sample_ground(cp).height + 5.0 + (t * 2.5).sin() * 0.45;
                tf.translation = Vec3::new(cp.x, y, cp.z);
                tf.rotation = Quat::from_rotation_y(t * 1.8);
            }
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

#[allow(clippy::type_complexity)]
pub fn sync_vehicle_lights_system(
    active_sim: Option<Res<ActiveSim>>,
    veh_q: Query<(Entity, &SimVehicleVisual)>,
    mut brake_light_q: Query<
        (&ChildOf, &mut Visibility),
        (With<VehicleBrakeLight>, Without<VehicleHeadlightFlare>),
    >,
    mut flare_q: Query<
        (&ChildOf, &mut Visibility),
        (With<VehicleHeadlightFlare>, Without<VehicleBrakeLight>),
    >,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let mut light_map: HashMap<Entity, (bool, bool)> = HashMap::new();
    for (ent, vis) in &veh_q {
        if let Some(v) = sim_res
            .session
            .vehicles
            .iter()
            .find(|v| v.id == vis.vehicle_id)
        {
            light_map.insert(
                ent,
                (v.braking && !v.destroyed, v.headlights_on && !v.destroyed),
            );
        }
    }
    for (parent, mut vis) in &mut brake_light_q {
        if let Some(&(braking, _)) = light_map.get(&parent.parent()) {
            *vis = if braking {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
    for (parent, mut vis) in &mut flare_q {
        if let Some(&(_, lights_on)) = light_map.get(&parent.parent()) {
            *vis = if lights_on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
    }
}

#[allow(clippy::type_complexity)]
pub fn animate_world_props_and_uvs_system(
    time: Res<Time>,
    mut prop_q: Query<
        (&SbxAnimatedNode, &mut Transform),
        (With<AmbientPropAnimNode>, Without<AnimatedWater>),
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
    for (anim, mut tf) in &mut prop_q {
        if let Some(clip) = anim.clips.first() {
            let target = sample_sbx_clip(clip, t, anim.base_transform);
            tf.translation = target.translation;
            tf.rotation = target.rotation;
            tf.scale = target.scale;
        }
    }
    for uv in &uv_q {
        if let Some(mut mat) = materials.get_mut(&uv.material_handle) {
            let offset = sample_uv_offsets(&uv.offsets, t);
            mat.uv_transform = bevy::math::Affine2::from_translation(offset);
        }
    }
    for (water, mut tf, material) in &mut water_q {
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
pub fn spawn_sbx_vfx_system(
    mut commands: Commands,
    active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(mut sim_res) = active_sim else {
        return;
    };
    if sim_res.pending_sbx_explosions.is_empty()
        && sim_res.pending_muzzle_flashes.is_empty()
        && sim_res.pending_sbx_props.is_empty()
    {
        return;
    }
    let root = sim_res.arena_root;
    let explosions = std::mem::take(&mut sim_res.pending_sbx_explosions);
    let flashes = std::mem::take(&mut sim_res.pending_muzzle_flashes);
    let extra_props = std::mem::take(&mut sim_res.pending_sbx_props);
    let mut textures = TextureCache::new();

    for (pos, radius) in explosions {
        for (model_name, max_age, scale_mul) in [
            ("exbd_fbl.sbx", 0.42_f32, 0.55_f32),
            ("exbd_cld.sbx", 0.72_f32, 0.75_f32),
            ("xblastsph.sbx", 0.36_f32, 0.48_f32),
            ("xfirsph1.sbx", 0.50_f32, 0.42_f32),
        ] {
            if let Ok(bytes) = resolve_sbx_bytes(model_name, vfs.provider.as_ref())
                && let Ok(model) = SbxModel::parse(&bytes)
                && let Ok(ent) = spawn_sbx_model(
                    &mut commands,
                    Some(root),
                    Transform::from_translation(pos).with_scale(Vec3::splat(0.45)),
                    &model,
                    ModelLod::All,
                    None,
                    vfs.provider.as_ref(),
                    &mut textures,
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )
            {
                commands.entity(ent).insert(ExplosionFlash {
                    age: 0.0,
                    max_age,
                    max_radius: (radius * scale_mul).clamp(1.2, 4.5),
                });
            }
        }
    }

    for (pos, rot, kind) in flashes {
        let model_name = match kind {
            2 => "mfcannon.sbx",
            1 => "mfrocket.sbx",
            _ => "mfmachgn.sbx",
        };
        if let Ok(bytes) = resolve_sbx_bytes(model_name, vfs.provider.as_ref())
            && let Ok(model) = SbxModel::parse(&bytes)
            && let Ok(ent) = spawn_sbx_model(
                &mut commands,
                Some(root),
                Transform::from_translation(pos).with_rotation(rot),
                &model,
                ModelLod::All,
                None,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
        {
            commands.entity(ent).insert(ExplosionFlash {
                age: 0.0,
                max_age: 0.085,
                max_radius: match kind {
                    2 => 1.85,
                    1 => 1.35,
                    _ => 0.95,
                },
            });
        }
    }

    for (model_name, pos, max_age, scale) in extra_props {
        if let Ok(bytes) = resolve_sbx_bytes(model_name, vfs.provider.as_ref())
            && let Ok(model) = SbxModel::parse(&bytes)
            && let Ok(ent) = spawn_sbx_model(
                &mut commands,
                Some(root),
                Transform::from_translation(pos),
                &model,
                ModelLod::All,
                None,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
        {
            commands.entity(ent).insert(ExplosionFlash {
                age: 0.0,
                max_age,
                max_radius: scale,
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
pub fn sync_breakable_props_system(
    mut commands: Commands,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    breakable_q: Query<(Entity, &BreakablePropVisual)>,
    mut gate_q: Query<(&GatePropVisual, &mut Transform), Without<GateAnimNode>>,
    mut gate_anim_q: Query<
        (&GateAnimNode, &SbxAnimatedNode, &mut Transform),
        Without<GatePropVisual>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    for (gp, mut tf) in &mut gate_q {
        if let Some(gate) = sim_res
            .session
            .world
            .gates
            .iter()
            .find(|g| g.prop_id == gp.prop_id)
        {
            tf.translation.y = gp.base_y + gate.open_progress * gp.lift_height;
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
            tf.translation = target.translation;
            tf.rotation = target.rotation;
            tf.scale = target.scale;
        }
    }
    let breakables = &sim_res.session.world.breakables;
    let mut textures = TextureCache::new();

    for (entity, bp) in &breakable_q {
        let Some(prop) = breakables
            .iter()
            .find(|p| p.prop_id == bp.prop_id && p.broken)
        else {
            continue;
        };

        let floor_y = sim_res.session.world.sample_ground(prop.center).height;
        let base_vel = if prop.impact_velocity.length_squared() > 4.0 {
            prop.impact_velocity
        } else {
            Vec3::new(0.0, 4.0, 14.0)
        };

        if bp.is_window
            && let Ok(bytes) = resolve_sbx_bytes(&bp.geom_file, vfs.provider.as_ref())
            && let Ok(model) = SbxModel::parse(&bytes)
            && let Ok(shards) = spawn_sbx_damage_shards(
                &mut commands,
                sim_res.arena_root,
                bp.initial_transform,
                &model,
                true,
                vfs.provider.as_ref(),
                &mut textures,
                &mut meshes,
                &mut materials,
                &mut images,
            )
            && !shards.is_empty()
        {
            commands.entity(entity).despawn();
            for (idx, (shard_ent, shard_pos)) in shards.into_iter().enumerate() {
                let h = ((bp.prop_id.wrapping_mul(31) ^ (idx as u32).wrapping_mul(17)) & 0xff)
                    as f32
                    / 255.0;
                let h2 = ((bp.prop_id.wrapping_mul(73) ^ (idx as u32).wrapping_mul(53)) & 0xff)
                    as f32
                    / 255.0;
                let radial = (shard_pos - prop.center).normalize_or(Vec3::Y);
                let vel = base_vel * (0.55 + h * 0.65)
                    + radial * (4.5 + h2 * 6.5)
                    + Vec3::Y * (4.0 + h * 6.0);
                let ang = Vec3::new(
                    (h - 0.5) * 16.0,
                    (h2 - 0.5) * 18.0,
                    ((h + h2) * 0.5 - 0.5) * 16.0,
                );
                commands.entity(shard_ent).insert(FlyingDebris {
                    velocity: vel,
                    angular_velocity: ang,
                    age: 0.0,
                    max_age: 2.6 + h * 0.8,
                    floor_y,
                    emit_fire_smoke: false,
                });
            }
            continue;
        }

        if !bp.is_window
            && let Ok(bytes) = resolve_sbx_bytes(&bp.geom_file, vfs.provider.as_ref())
            && let Ok(model) = SbxModel::parse(&bytes)
            && model.find_node("H_DEAD").is_some()
        {
            // Retail 0x100b2aa7: replace destroyed towers/trailers/structures with permanent H_DEAD ruins
            commands.entity(entity).despawn();
            let _ = spawn_sbx_model(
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
            );
            continue;
        }

        let seed = (bp.prop_id.wrapping_mul(1103515245) & 0xff) as f32 / 255.0;
        let launch_vel =
            base_vel * 0.85 + Vec3::new((seed - 0.5) * 6.0, 8.5 + seed * 4.5, (0.5 - seed) * 6.0);
        let spin = Vec3::new(
            (seed - 0.5) * 12.0 + 4.5,
            (0.5 - seed) * 10.0,
            (seed - 0.5) * 12.0,
        );
        commands
            .entity(entity)
            .remove::<BreakablePropVisual>()
            .insert(FlyingDebris {
                velocity: launch_vel,
                angular_velocity: spin,
                age: 0.0,
                max_age: 3.4,
                floor_y,
                emit_fire_smoke: false,
            });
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
    for mut rig in &mut rig_q {
        if let Some(id) = rig.peer_id {
            if let Some(rp) = sim.remote_pedestrians.iter().find(|rp| rp.peer_id == id) {
                let code = if rp.anim == 0 && !rp.grounded {
                    2
                } else {
                    rp.anim
                };
                rig.advance(code, rp.velocity, rp.yaw, dt);
            }
        } else if on_foot {
            rig.advance(ped_animation_code(ped), ped.velocity, ped.yaw, dt);
            if ped.roll_timer > 0.0 {
                rig.phase = ROLL_DURATION - ped.roll_timer;
            }
            rig.recoil = (ped.handgun_cooldown > 0.0 && ped.roll_timer <= 0.0)
                .then_some(shot * HANDGUN_INTERVAL);
        }
    }

    for (anim, mut tf) in &mut anim_q {
        let base = anim.base_transform;
        if on_foot && arms.contains(anim.rig_root) {
            // fptaurus 0 sweeps the aim, 1/2 fire sideways and 3 fires forward.
            if let Some(clip) = anim.clips.get(3) {
                *tf = sample_sbx_clip_clamped(clip, shot, base);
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
        let Some(clip) = anim.clips.get(rig.clip) else {
            continue;
        };
        *tf = match rig.clip {
            4 | 5 => sample_sbx_clip_clamped(clip, rig.phase / ROLL_DURATION, base),
            9 => {
                let flight = (8.0 * ped.jump_height / i82_sim::vehicle::GRAVITY).sqrt();
                sample_sbx_clip_clamped(clip, rig.phase / flight.max(0.01), base)
            }
            _ => sample_sbx_clip(clip, rig.phase, base),
        };
        // Apply only the recoil delta, preserving the moving arm's pose.
        // 26 is the forward shot in the second (running) aim set.
        let fire_clip = if rig.clip == 6 {
            26
        } else {
            ped_anim_code_to_clip(5)
        };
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

pub fn step_flying_debris_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    mut q: Query<(Entity, &mut FlyingDebris, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    let arena_root = active_sim.as_ref().map(|s| s.arena_root);
    let t_tick = (time.elapsed_secs() * 18.0) as u32;
    for (entity, mut debris, mut tf) in &mut q {
        debris.age += dt;
        if debris.age >= debris.max_age {
            commands.entity(entity).despawn();
            continue;
        }
        if debris.emit_fire_smoke
            && let (Some(vfx_a), Some(root)) = (vfx.as_deref(), arena_root)
            && t_tick.is_multiple_of(2)
        {
            let use_fire = debris.age < 2.2 && t_tick.is_multiple_of(4);
            commands.spawn((
                ParticleVfx {
                    velocity: Vec3::new(0.0, 2.8, 0.0),
                    age: 0.0,
                    max_age: 0.9,
                    start_scale: 0.65,
                    end_scale: 2.4,
                    gravity: -1.2,
                },
                Mesh3d(vfx_a.billboard_mesh.clone()),
                MeshMaterial3d(if use_fire {
                    vfx_a.oil_fire_mat.clone()
                } else {
                    vfx_a.smoke_mat.clone()
                }),
                Transform::from_translation(tf.translation),
                ChildOf(root),
            ));
        }
        debris.velocity.y -= 19.6 * dt;
        tf.translation += debris.velocity * dt;
        let ang_step = debris.angular_velocity * dt;
        if ang_step.length_squared() > 1e-6 {
            tf.rotation = (Quat::from_scaled_axis(ang_step) * tf.rotation).normalize();
        }
        if tf.translation.y < debris.floor_y + 0.12 {
            tf.translation.y = debris.floor_y + 0.12;
            if debris.velocity.y < -1.2 {
                debris.velocity.y = -debris.velocity.y * 0.34;
                debris.velocity.x *= 0.72;
                debris.velocity.z *= 0.72;
                debris.angular_velocity *= 0.65;
            } else {
                debris.velocity.y = 0.0;
                debris.velocity.x *= 0.85;
                debris.velocity.z *= 0.85;
                debris.angular_velocity *= 0.75;
            }
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn step_vfx_and_extras_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    mut hud_state: Option<ResMut<HudState>>,
    cam_q: Query<(&Camera, &GlobalTransform), (With<Camera3d>, Without<RearViewMirrorCamera>)>,
    mut part_q: Query<
        (
            Entity,
            &mut ParticleVfx,
            &mut Transform,
            Option<&AnimatedXplna>,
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
            Without<VehiclePoliceLight>,
        ),
    >,
    mut ext_body_q: Query<
        (&ChildOf, &mut Visibility),
        (
            With<VehicleExteriorBody>,
            Without<VehicleCockpitVpit>,
            Without<TrafficLightLens>,
            Without<VehiclePoliceLight>,
        ),
    >,
    mut traffic_light_q: Query<(&TrafficLightVisual, &mut PointLight)>,
    mut traffic_lens_q: Query<
        (&TrafficLightLens, &mut Visibility),
        (
            Without<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<VehiclePoliceLight>,
        ),
    >,
    mut police_light_q: Query<
        (&VehiclePoliceLight, &mut Visibility),
        (
            Without<VehicleCockpitVpit>,
            Without<VehicleExteriorBody>,
            Without<TrafficLightLens>,
        ),
    >,
    mut light_q: Query<(&VehicleHeadlight, &mut SpotLight)>,
    mut turret_q: Query<
        (&ChildOf, &VehicleWeaponTurret, &mut Transform),
        (Without<ParticleVfx>, Without<ScorchDecalVfx>),
    >,
    veh_vis_q: Query<(Entity, &SimVehicleVisual)>,
) {
    let dt = time.delta_secs().min(0.05);
    let cam_rot = cam_q
        .single()
        .ok()
        .map(|(_, gtf)| gtf.to_scale_rotation_translation().1)
        .unwrap_or(Quat::IDENTITY);
    for (e, mut p, mut tf, is_xplna, maybe_mat) in &mut part_q {
        p.age += dt;
        if p.age >= p.max_age {
            commands.entity(e).despawn();
            continue;
        }
        p.velocity.y -= p.gravity * dt;
        tf.translation += p.velocity * dt;
        tf.rotation = cam_rot;
        let t = (p.age / p.max_age).clamp(0.0, 0.999);
        tf.scale = Vec3::splat(p.start_scale + (p.end_scale - p.start_scale) * t);
        if is_xplna.is_some()
            && let (Some(mut mat), Some(vfx_a)) = (maybe_mat, vfx.as_deref())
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

    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;

    let show_vpit =
        sim_res.cam_mode == CameraMode::Interior && sim.player_control != ControlMode::OnFoot;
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
        *vis = if show_vpit && Some(parent.parent()) == player_veh_ent {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    for (parent, mut vis) in &mut ext_body_q {
        *vis = if show_vpit && Some(parent.parent()) == player_veh_ent {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
    // Retail m05 Vegas 36.0s traffic signal cycle: 15s Green -> 3s Yellow -> 18s Red (0x100b9124)
    for (tl, mut pl) in &mut traffic_light_q {
        let phase = (sim.sim_time + tl.phase_offset) % 36.0;
        pl.color = if phase < 15.0 {
            Color::srgb(0.15, 1.0, 0.25)
        } else if phase < 18.0 {
            Color::srgb(1.0, 0.85, 0.12)
        } else {
            Color::srgb(1.0, 0.14, 0.12)
        };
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
        *vis = if lens.signal_state == active_state {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    let red_phase = ((sim.sim_time * 6.0) as u32).is_multiple_of(2);
    for (pl, mut vis) in &mut police_light_q {
        *vis = if sim_res.siren_active && (pl.is_red == red_phase) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    for (hl, mut spot) in &mut light_q {
        let on = sim
            .vehicles
            .iter()
            .find(|v| v.id == hl.vehicle_id)
            .is_some_and(|v| v.headlights_on && !v.destroyed);
        spot.intensity = if on { 2_800_000.0 } else { 0.0 };
    }

    if let (Some(hud), Ok((camera, cam_gtf))) = (hud_state.as_deref_mut(), cam_q.single()) {
        if let Some(tid) = sim.target_lock.targeted_vehicle_id
            && let Some(tgt) = sim.vehicles.iter().find(|v| v.id == tid && !v.destroyed)
        {
            hud.target_internal_frac =
                (tgt.internal / tgt.spec.max_internal.max(1.0)).clamp(0.0, 1.0);
            hud.target_armor_frac = (tgt.armor / tgt.spec.max_armor.max(1.0)).clamp(0.0, 1.0);
            let world_pt = tgt.position + Vec3::Y * (tgt.spec.half_height * 2.0 + 0.9);
            if let Some(ndc) = camera.world_to_ndc(cam_gtf, world_pt)
                && ndc.z > 0.0
                && ndc.x.abs() <= 0.96
                && ndc.y.abs() <= 0.92
            {
                hud.target_screen_norm = Some([(ndc.x + 1.0) * 0.5, (1.0 - ndc.y) * 0.5]);
                hud.target_offscreen_dir = None;
            } else {
                let cam_local = cam_gtf.affine().inverse().transform_point3(world_pt);
                let dir = Vec2::new(cam_local.x, -cam_local.y).normalize_or(Vec2::X);
                hud.target_screen_norm = None;
                hud.target_offscreen_dir = Some([dir.x, dir.y]);
            }
        } else {
            hud.target_screen_norm = None;
            hud.target_offscreen_dir = None;
        }
    }

    // Retail T-1: rotate every vehicle's 3D turret visual from its slewed sim Yaw_Rate/Pitch_Rate angles
    for (parent, turret, mut tf) in &mut turret_q {
        if let Some((_, vis)) = veh_vis_q.iter().find(|(e, _)| *e == parent.parent())
            && let Some(vi) = sim.vehicles.iter().position(|v| v.id == vis.vehicle_id)
            && let Some(slot) = sim
                .vehicle_weapons
                .get(vi)
                .and_then(|slots| slots.get(turret.slot_index))
            && slot.turreted
        {
            tf.rotation = Quat::from_rotation_y(slot.turret_yaw)
                * Quat::from_rotation_x(-slot.turret_pitch)
                * turret.base_rotation;
        }
    }

    let tick_phase = (time.elapsed_secs() * 24.0) as u32;
    if let Some(vfx_a) = vfx
        && tick_phase.is_multiple_of(2)
    {
        // Retail missile smoke trails (0x1018a0f9 tfx_irm.tga / 0x10198582 tfx_radm.tga)
        for p in &sim.projectiles {
            if matches!(
                p.class,
                WeaponClass::IrMissile
                    | WeaponClass::RadarMissile
                    | WeaponClass::Rocket
                    | WeaponClass::KarpoonMagma
                    | WeaponClass::KarpoonHavik
            ) {
                let mat = match p.class {
                    WeaponClass::RadarMissile => vfx_a.radar_trail_mat.clone(),
                    WeaponClass::KarpoonMagma => vfx_a.magma_trail_mat.clone(),
                    WeaponClass::KarpoonHavik => vfx_a.havik_trail_mat.clone(),
                    _ => vfx_a.ir_trail_mat.clone(),
                };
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
                    MeshMaterial3d(mat),
                    Transform::from_translation(p.position).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            }
        }

        // Retail Weather_Thunderstorm (m07/m15 pfx_rain.tga) & Weather_Snowing (m13 pfx_snow.tga)
        if matches!(
            sim.world.weather,
            i82_formats::ascii::WeatherKind::Thunderstorm
                | i82_formats::ascii::WeatherKind::Raining
                | i82_formats::ascii::WeatherKind::Snowing
        ) {
            let is_snow = sim.world.weather == i82_formats::ascii::WeatherKind::Snowing;
            let focus = sim.player_position();
            let count = if is_snow { 5 } else { 8 };
            for k in 0..count {
                let seed = time.elapsed_secs() * 19.3 + k as f32 * 7.13;
                let rx = (seed * 3.7).sin() * 28.0;
                let rz = (seed * 5.3).cos() * 28.0;
                let ry = 14.0 + (seed * 2.1).sin().abs() * 12.0;
                commands.spawn((
                    ParticleVfx {
                        velocity: if is_snow {
                            Vec3::new((seed * 1.9).sin() * 1.6, -4.5, (seed * 2.7).cos() * 1.6)
                        } else {
                            Vec3::new(1.5, -28.0, 0.8)
                        },
                        gravity: 0.0,
                        age: 0.0,
                        max_age: if is_snow { 2.4 } else { 0.85 },
                        start_scale: if is_snow { 0.42 } else { 0.72 },
                        end_scale: if is_snow { 0.36 } else { 0.72 },
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(if is_snow {
                        vfx_a.snow_mat.clone()
                    } else {
                        vfx_a.rain_mat.clone()
                    }),
                    Transform::from_translation(focus + Vec3::new(rx, ry, rz))
                        .with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            }
        }

        for v in &sim.vehicles {
            if tick_phase.is_multiple_of(4)
                && let Some(track) = sim_res.skid_tracks.get(&v.id)
                && let Some(sample) = track.samples.last()
            {
                for contact in sample.centers {
                    commands.spawn((
                        ParticleVfx {
                            velocity: -v.forward() * 1.4 + Vec3::Y * 1.3,
                            age: 0.0,
                            max_age: 0.45,
                            start_scale: 0.42,
                            end_scale: 1.35,
                            gravity: -0.4,
                        },
                        Mesh3d(vfx_a.billboard_mesh.clone()),
                        MeshMaterial3d(vfx_a.tire_smoke_mat.clone()),
                        Transform::from_translation(contact + Vec3::Y * 0.16)
                            .with_rotation(cam_rot),
                        ChildOf(sim_res.arena_root),
                    ));
                }
            }
            if v.no2_timer > 0.0 && !v.destroyed {
                // Authentic twin-tailpipe NO2 exhaust flame puffs (pfx_flam.tga + pfx_smk2.tga)
                let tail_z = v.spec.bbox_min.z - 0.12;
                let exh_x = (v.spec.half_width * 0.42).clamp(0.28, 0.65);
                for side in [-exh_x, exh_x] {
                    let pipe = v.position + v.rotation * Vec3::new(side, 0.34, tail_z);
                    commands.spawn((
                        ParticleVfx {
                            velocity: -v.forward() * 6.5 + Vec3::Y * 0.25,
                            age: 0.0,
                            max_age: 0.16,
                            start_scale: 0.34,
                            end_scale: 0.62,
                            gravity: 0.0,
                        },
                        Mesh3d(vfx_a.billboard_mesh.clone()),
                        MeshMaterial3d(vfx_a.no2_mat.clone()),
                        Transform::from_translation(pipe).with_rotation(cam_rot),
                        ChildOf(sim_res.arena_root),
                    ));
                    if tick_phase.is_multiple_of(4) {
                        commands.spawn((
                            ParticleVfx {
                                velocity: -v.forward() * 3.8 + Vec3::Y * 0.85,
                                age: 0.0,
                                max_age: 0.34,
                                start_scale: 0.28,
                                end_scale: 0.88,
                                gravity: -0.3,
                            },
                            Mesh3d(vfx_a.billboard_mesh.clone()),
                            MeshMaterial3d(vfx_a.smoke_mat.clone()),
                            Transform::from_translation(pipe - v.forward() * 0.25)
                                .with_rotation(cam_rot),
                            ChildOf(sim_res.arena_root),
                        ));
                    }
                }
            }
            let cond = v.condition_fraction();
            if (v.threats.fire_timer > 0.0 || v.destroyed || cond < 0.18)
                && tick_phase.is_multiple_of(4)
            {
                let hood = v.position + v.forward() * 0.9 + Vec3::Y * 1.1;
                commands.spawn((
                    ParticleVfx {
                        velocity: Vec3::new(0.0, 3.6, 0.0),
                        age: 0.0,
                        max_age: 0.85,
                        start_scale: 0.75,
                        end_scale: 2.3,
                        gravity: -1.2,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(if tick_phase.is_multiple_of(8) {
                        vfx_a.oil_fire_mat.clone()
                    } else {
                        vfx_a.smoke_mat.clone()
                    }),
                    Transform::from_translation(hood).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            } else if cond < 0.35 && !v.destroyed && tick_phase.is_multiple_of(5) {
                // Stage 2 heavy dark smoke before hood fire
                let hood = v.position + v.forward() * 1.1 + Vec3::Y * 1.05;
                commands.spawn((
                    ParticleVfx {
                        velocity: Vec3::new(0.0, 3.0, 0.0),
                        age: 0.0,
                        max_age: 0.90,
                        start_scale: 0.68,
                        end_scale: 2.2,
                        gravity: -0.9,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(vfx_a.smoke_mat.clone()),
                    Transform::from_translation(hood).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            } else if cond < 0.60 && !v.destroyed && tick_phase.is_multiple_of(8) {
                // Stage 1 light engine smoke
                let hood = v.position + v.forward() * 1.1 + Vec3::Y * 1.0;
                commands.spawn((
                    ParticleVfx {
                        velocity: Vec3::new(0.0, 2.3, 0.0),
                        age: 0.0,
                        max_age: 0.75,
                        start_scale: 0.45,
                        end_scale: 1.55,
                        gravity: -0.7,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(vfx_a.tire_smoke_mat.clone()),
                    Transform::from_translation(hood).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            } else if v.in_water && v.speed_mps > 3.0 && tick_phase.is_multiple_of(3) {
                // Wave 43A (A2): retail tfx_watr.tga water spray + wfx_wake.tga wakes from submerged tires
                let wake_pos =
                    v.position - v.forward() * (v.spec.half_length * 0.7) + Vec3::Y * 0.35;
                let mat = if tick_phase.is_multiple_of(6) {
                    vfx_a.water_spray_mat.clone()
                } else {
                    vfx_a.water_wake_mat.clone()
                };
                commands.spawn((
                    ParticleVfx {
                        velocity: -v.velocity * 0.15 + Vec3::Y * 3.8,
                        age: 0.0,
                        max_age: 0.62,
                        start_scale: 0.65,
                        end_scale: 2.35,
                        gravity: 9.8,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(mat),
                    Transform::from_translation(wake_pos).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            } else if v.grounded && v.speed_mps > 12.0 && tick_phase.is_multiple_of(6) {
                // Wave 43A (A2): retail surface-specific wheel roost (tfx_dirt/gras/snow.tga)
                let ground = sim.world.sample_ground(v.position);
                let surf = sim
                    .world
                    .surface_def(ground.surface_index)
                    .map(|d| d.name.to_ascii_lowercase())
                    .unwrap_or_default();
                let roost_mat = if surf.contains("acid")
                    || surf.contains("toxic")
                    || surf.contains("slime")
                {
                    vfx_a.acid_spray_mat.clone()
                } else if surf.contains("snow") || surf.contains("ice") {
                    vfx_a.snow_roost_mat.clone()
                } else if surf.contains("gras") || surf.contains("turf") || surf.contains("lawn") {
                    vfx_a.grass_roost_mat.clone()
                } else if surf.contains("dirt")
                    || surf.contains("mud")
                    || surf.contains("sand")
                    || surf.contains("rock")
                    || surf.contains("grav")
                {
                    vfx_a.dirt_roost_mat.clone()
                } else {
                    vfx_a.dust_mat.clone()
                };
                let rear = v.position - v.forward() * (v.spec.half_length + 0.3) + Vec3::Y * 0.30;
                commands.spawn((
                    ParticleVfx {
                        velocity: -v.forward() * 1.8 + Vec3::Y * 1.4,
                        age: 0.0,
                        max_age: 0.55,
                        start_scale: 0.65,
                        end_scale: 2.0,
                        gravity: -0.4,
                    },
                    Mesh3d(vfx_a.billboard_mesh.clone()),
                    MeshMaterial3d(roost_mat),
                    Transform::from_translation(rear).with_rotation(cam_rot),
                    ChildOf(sim_res.arena_root),
                ));
            }
        }
        // Flickering flames on active FirePatch ground hazards using pfx_oilfire.tga
        if tick_phase.is_multiple_of(4) {
            for h in &sim.hazards {
                if h.kind == HazardKind::FirePatch {
                    let jitter = ((tick_phase as f32) * 1.7).sin() * 0.45;
                    commands.spawn((
                        ParticleVfx {
                            velocity: Vec3::new(jitter, 2.4, -jitter),
                            age: 0.0,
                            max_age: 0.55,
                            start_scale: 0.9,
                            end_scale: 1.9,
                            gravity: -0.6,
                        },
                        Mesh3d(vfx_a.billboard_mesh.clone()),
                        MeshMaterial3d(vfx_a.oil_fire_mat.clone()),
                        Transform::from_translation(h.position + Vec3::new(jitter, 0.45, -jitter))
                            .with_rotation(cam_rot),
                        ChildOf(sim_res.arena_root),
                    ));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_remote_pedestrians_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut rped_q: Query<(Entity, &RemotePedestrianVisual, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(sim_res) = active_sim else {
        return;
    };
    let sim = &sim_res.session;
    let dt = time.delta_secs().min(0.05);
    let mut seen_rpeds: HashMap<u32, Entity> = HashMap::new();
    for (ent, rp_vis, mut tf) in &mut rped_q {
        if let Some(rp) = sim
            .remote_pedestrians
            .iter()
            .find(|p| p.peer_id == rp_vis.peer_id)
        {
            tf.translation = tf
                .translation
                .lerp(rp.position, (14.0 * dt).clamp(0.15, 1.0));
            tf.rotation = tf
                .rotation
                .slerp(Quat::from_rotation_y(rp.yaw), (14.0 * dt).clamp(0.15, 1.0));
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
        let mut textures = TextureCache::new();
        let ped_models = ["skye.sbx", "dickie.sbx", "sheriff.sbx", "taurus.sbx"];
        for rp in missing_rpeds {
            let chosen = ped_models[(rp.peer_id as usize) % ped_models.len()];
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
}

pub fn camera_controller_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut query: Query<(&mut Transform, &mut FlyCamera, &mut Projection)>,
) {
    let Ok((mut tf, mut cam, mut proj)) = query.single_mut() else {
        return;
    };

    let in_interior = active_sim.as_ref().is_some_and(|s| {
        s.cam_mode == CameraMode::Interior && s.session.player_control != ControlMode::OnFoot
    });
    if let Projection::Perspective(ref mut persp) = *proj {
        let (target_near, target_fov) = if in_interior {
            (0.05_f32, 75.0_f32.to_radians())
        } else {
            (0.2_f32, 65.0_f32.to_radians())
        };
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
        let dt = time.delta_secs().min(0.05);
        if let Some(pidx) = sim_res.session.player_vehicle_index() {
            let v = &sim_res.session.vehicles[pidx];
            let (_, rot) = sim_res.interpolated_vehicle_pose(v.id, v.position, v.rotation);
            let fwd = (rot * Vec3::Z).normalize_or(Vec3::Z);
            let target_yaw = fwd.x.atan2(fwd.z);
            let dyaw = (target_yaw - sim_res.chase_yaw + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            let alpha_yaw = (dt / 0.25).clamp(0.0, 1.0);
            sim_res.chase_yaw += dyaw * alpha_yaw;

            let target_pitch = 0.174_532_92_f32;
            let alpha_pitch = (dt / 0.30).clamp(0.0, 1.0);
            sim_res.chase_pitch += (target_pitch - sim_res.chase_pitch) * alpha_pitch;
        }

        let (desired_pos, look_target) = chase_camera_pose_from_sim(sim_res);
        if matches!(sim_res.cam_mode, CameraMode::Hood | CameraMode::Interior) {
            tf.translation = desired_pos;
            *tf = Transform::from_translation(desired_pos).looking_at(look_target, Vec3::Y);
        } else {
            let pos_smooth = 1.0 - (-18.0 * dt).exp();
            tf.translation = tf.translation.lerp(desired_pos, pos_smooth);
            let look_tf =
                Transform::from_translation(tf.translation).looking_at(look_target, Vec3::Y);
            let rot_smooth = 1.0 - (-20.0 * dt).exp();
            tf.rotation = tf.rotation.slerp(look_tf.rotation, rot_smooth);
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

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_sky_to_camera(
    _time: Res<Time>,
    ug_cfg: Option<Res<UndergroundLightingConfig>>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut ambient: Option<ResMut<GlobalAmbientLight>>,
    mut sun_q: Query<&mut DirectionalLight>,
    mut cam_q: Query<
        (&Transform, Option<&mut DistanceFog>),
        (
            With<Camera3d>,
            Without<RearViewMirrorCamera>,
            Without<SkyFollowCamera>,
            Without<VehicleSteeringWheel>,
            Without<FirstPersonPedArm>,
        ),
    >,
    mut sky_q: Query<
        (&mut Transform, &SkyFollowCamera),
        (Without<VehicleSteeringWheel>, Without<FirstPersonPedArm>),
    >,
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
    for (mut tf, follow) in &mut sky_q {
        tf.translation.x = p.x;
        tf.translation.y = p.y + follow.y_offset;
        tf.translation.z = p.z;
    }

    if let Some(sim_res) = active_sim.as_deref() {
        let steer_angle = sim_res
            .session
            .player_vehicle_index()
            .map(|i| sim_res.session.vehicles[i].steer_angle)
            .unwrap_or(0.0);
        for (sw, mut stf) in &mut steer_q {
            stf.rotation = sw.base_rotation * Quat::from_rotation_z(steer_angle * 4.5);
        }
        let show_fp = sim_res.session.player_control == ControlMode::OnFoot
            && matches!(sim_res.cam_mode, CameraMode::Interior | CameraMode::Hood);
        let pspd = Vec3::new(
            sim_res.session.pedestrian.velocity.x,
            0.0,
            sim_res.session.pedestrian.velocity.z,
        )
        .length();
        let bob = if pspd > 0.5 {
            (sim_res.session.sim_time * 9.5).sin() * 0.025
        } else {
            0.0
        };
        for (mut ftf, mut fvis) in &mut fp_q {
            if show_fp {
                *fvis = Visibility::Inherited;
                let fwd = cam_tf.forward().as_vec3();
                let right = cam_tf.right().as_vec3();
                let up = cam_tf.up().as_vec3();
                // The animated muzzle is at y=1.59, z=0.74 in body space.
                ftf.translation = p - fwd * 0.12 + right * 0.02 - up * (1.66 - bob);
                ftf.rotation = cam_tf.rotation * Quat::from_rotation_y(std::f32::consts::PI);
            } else {
                *fvis = Visibility::Hidden;
            }
        }
    }

    if let Some(sim_res) = active_sim.as_deref_mut() {
        let lightning_boost = if sim_res.thunder_flash_timer > 0.0 {
            1.0
        } else {
            0.0
        };
        if let Some(cfg) = ug_cfg.as_deref()
            && cfg.enabled
        {
            // R8: altitude-band blend of ambient, sun, and fog range (not just ambient+fog color)
            let t = cfg.altitude_blend(p.y);
            sim_res.underground_blend = t;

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
                let base_amb = cfg.surface_ambient_brightness
                    + (cfg.underground_ambient_brightness - cfg.surface_ambient_brightness) * t;
                amb.brightness = base_amb + lightning_boost * 850.0 * (1.0 - t);
            }
            if let Ok(mut sun) = sun_q.single_mut() {
                sun.color = lerp_color(cfg.surface_sun_color, cfg.underground_sun_color, t);
                let base_sun = cfg.surface_sun_illuminance
                    + (cfg.underground_sun_illuminance - cfg.surface_sun_illuminance) * t;
                sun.illuminance = base_sun + lightning_boost * 18_000.0 * (1.0 - t);
            }
            if let Some(mut fog) = fog_opt {
                fog.color = lerp_color(cfg.surface_fog_color, cfg.underground_fog_color, t);
                let start = cfg.surface_fog_range.0
                    + (cfg.underground_fog_range.0 - cfg.surface_fog_range.0) * t;
                let end = cfg.surface_fog_range.1
                    + (cfg.underground_fog_range.1 - cfg.surface_fog_range.1) * t;
                fog.falloff = FogFalloff::Linear { start, end };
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
        }
    }
}

pub fn handle_viewer_hotkeys(
    keys: Res<ButtonInput<KeyCode>>,
    mut render_cfg: ResMut<I82RenderConfig>,
    mut pending: ResMut<PendingSceneReload>,
    summary: Option<Res<LoadedArenaSummary>>,
    vfs: Res<ActiveVfs>,
    mut fog_q: Query<&mut DistanceFog, With<FlyCamera>>,
) {
    if keys.just_pressed(KeyCode::KeyF) {
        render_cfg.authentic_1999_fog = !render_cfg.authentic_1999_fog;
        if let Some(sum) = &summary
            && let Ok(bytes) = vfs.provider.read_bytes(&sum.level_name)
            && let Ok(msa) = parse_msa(&decode_i82_text(&bytes))
            && let Ok(mut fog) = fog_q.single_mut()
        {
            *fog = build_distance_fog(&msa, &render_cfg);
        }
    }

    if keys.just_pressed(KeyCode::BracketRight) || keys.just_pressed(KeyCode::BracketLeft) {
        let cur = summary
            .as_ref()
            .map(|s| s.level_name.trim_end_matches(".msa").to_ascii_lowercase())
            .unwrap_or_else(|| "m10".to_string());
        let idx = SHIPPED_ARENAS.iter().position(|a| *a == cur).unwrap_or(9);
        let next_idx = if keys.just_pressed(KeyCode::BracketRight) {
            (idx + 1) % SHIPPED_ARENAS.len()
        } else {
            (idx + SHIPPED_ARENAS.len() - 1) % SHIPPED_ARENAS.len()
        };
        pending.next_level = Some(SHIPPED_ARENAS[next_idx].to_string());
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
) {
    let Some(next_level) = pending.next_level.take() else {
        return;
    };

    // M1: preserve MP identity, team, match options, custom VDF, and vehicle across arena reloads/rematches!
    let (
        preserved_cam,
        preserved_mode,
        preserved_mp,
        preserved_peer_id,
        preserved_team,
        preserved_time_limit,
        preserved_condition_limit,
        preserved_team_count,
        preserved_potato_sec,
        preserved_ai_skill,
        preserved_solo_bots,
        preserved_custom_vdf,
        preserved_vehicle_vdf,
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
                s.persisted_custom_vdf.clone(),
                s.persisted_vehicle_vdf.clone(),
            )
        })
        .unwrap_or((
            CameraMode::Chase,
            GameMode::CaptureTheTrout,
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
        ));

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
    match spawn_playable_arena(
        &mut commands,
        &next_level,
        vfs.provider.as_ref(),
        &mut meshes,
        &mut materials,
        &mut images,
        &render_cfg,
        preserved_cam,
        preserved_mode,
        spawn_bots,
    ) {
        Ok((_root, summary, fog, mut new_sim, art)) => {
            // R3: despawn the old arena ONLY after the new arena spawned successfully!
            for entity in old_roots {
                commands.entity(entity).despawn();
            }
            commands.insert_resource(fresh_vfx);
            new_sim.mp_status = preserved_mp;
            new_sim.session.set_local_peer_id(preserved_peer_id);
            new_sim.session.set_local_team(preserved_team);
            new_sim
                .session
                .set_match_options(preserved_time_limit, preserved_potato_sec);
            new_sim
                .session
                .set_condition_limit(preserved_condition_limit);
            new_sim.session.set_team_count(preserved_team_count);
            new_sim.persisted_time_limit_min = preserved_time_limit;
            new_sim.persisted_condition_limit = preserved_condition_limit;
            new_sim.persisted_team_count = preserved_team_count;
            new_sim.persisted_potato_timer_sec = preserved_potato_sec;
            new_sim.persisted_ai_skill = preserved_ai_skill;
            new_sim.persisted_solo_bot_count = preserved_solo_bots;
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
            if let Some(cnt) = preserved_solo_bots
                && preserved_peer_id.is_none()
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
            clear_color.0 = fog.color;
            if let Ok((camera, mut tf, mut fly)) = cam_q.single_mut() {
                let (cam_pos, cam_target) = chase_camera_pose(&new_sim.session, new_sim.cam_mode);
                let (new_tf, yaw, pitch) =
                    compute_camera_transform(cam_pos, cam_target, None, None);
                *tf = new_tf;
                fly.yaw = yaw;
                fly.pitch = pitch;
                // The web camera exists before any arena has been loaded.
                commands.entity(camera).insert(fog);
            }
            let snap = new_sim.session.hud_snapshot();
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
                mp_status: new_sim.mp_status.clone(),
                target_screen_norm: None,
                target_offscreen_dir: None,
                target_internal_frac: 1.0,
                target_armor_frac: 1.0,
            });
            commands.insert_resource(new_sim);
            commands.insert_resource(summary);
        }
        Err(err) => {
            error!("Failed to reload arena {next_level}: {err}");
            // M2: fail loudly on-screen & notify web shell while preserving the currently loaded arena
            let banner = format!("ARENA LOAD FAILED ({next_level}): {err}");
            if let Some(sim) = active_sim.as_deref_mut() {
                sim.session.push_feed(banner);
                if let Some(hud) = hud_state.as_deref_mut() {
                    hud.snapshot = sim.session.hud_snapshot();
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                let escaped_lvl = next_level.replace('\\', "\\\\").replace('"', "\\\"");
                let escaped_err = err.replace('\\', "\\\\").replace('"', "\\\"");
                wasm_entry::queue_outbound_mp_json(format!(
                    "{{\"type\":\"arena_error\",\"level\":\"{escaped_lvl}\",\"error\":\"{escaped_err}\"}}"
                ));
            }
        }
    }
}

#[derive(Resource)]
struct RearViewMirrorEnabled(bool);

struct RearViewMirrorPlugin;

impl Plugin for RearViewMirrorPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(RearViewMirrorEnabled(true))
            .add_systems(PostStartup, spawn_rear_view_mirror)
            .add_systems(Update, sync_rear_view_mirror.after(sync_sky_to_camera));

        // The browser handles N alongside the Options checkbox so both persist identically.
        #[cfg(not(target_arch = "wasm32"))]
        app.add_systems(
            Update,
            toggle_rear_view_mirror.before(sync_rear_view_mirror),
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn toggle_rear_view_mirror(
    keys: Res<ButtonInput<KeyCode>>,
    mut enabled: ResMut<RearViewMirrorEnabled>,
) {
    if keys.just_pressed(KeyCode::KeyN) {
        enabled.0 = !enabled.0;
    }
}

fn spawn_rear_view_mirror(mut commands: Commands, main_fog: Query<&DistanceFog, With<FlyCamera>>) {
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
        Tonemapping::AcesFitted,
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

fn rear_view_pose(sim: &ActiveSim) -> Option<Transform> {
    if sim.show_wireframe_map || !matches!(sim.cam_mode, CameraMode::Interior | CameraMode::Chase) {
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
        v.spec.bbox_min.z * 0.85,
    );
    // Vehicle forward is +Z and Bevy looks down -Z. Reflect X (and invert
    // culling above) so a car overtaking on the left stays on the left.
    Some(Transform {
        translation: pos + rot * roof,
        rotation: rot * Quat::from_rotation_x(-5.0_f32.to_radians()),
        scale: Vec3::new(-1.0, 1.0, 1.0),
    })
}

fn sync_rear_view_mirror(
    enabled: Res<RearViewMirrorEnabled>,
    sim: Option<Res<ActiveSim>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    main_fog: Query<&DistanceFog, (With<FlyCamera>, Without<RearViewMirrorCamera>)>,
    mut mirrors: Query<(&mut Camera, &mut Transform, &mut DistanceFog), With<RearViewMirrorCamera>>,
) {
    let Ok((mut camera, mut transform, mut fog)) = mirrors.single_mut() else {
        return;
    };
    // Copy the final altitude blend, including while the mirror is hidden.
    if let Ok(main) = main_fog.single() {
        fog.clone_from(main);
    }
    if enabled.0
        && let Some(pose) = sim.as_deref().and_then(rear_view_pose)
        && let Ok(window) = windows.single()
        && let Some(viewport) = rear_view_viewport(window.physical_size())
    {
        camera.viewport = Some(viewport);
        camera.is_active = true;
        *transform = pose;
    } else {
        camera.is_active = false;
        camera.viewport = None;
    }
}

/// Toggle HDR Bloom on the active 3D camera on the fly when Enhanced Lighting is toggled.
/// Classic 1999 mode (default) stays pure SDR without Bloom; Enhanced mode adds subtle
/// prefiltered glow to headlights, brake lights, police lightbars, traffic signals, lasers, NO2 & explosions.
fn sync_enhanced_camera_fx_system(
    mut commands: Commands,
    render_cfg: Res<I82RenderConfig>,
    cam_q: Query<(Entity, Option<&Bloom>), With<FlyCamera>>,
) {
    let want_bloom = render_cfg.enhanced_lighting;
    for (cam_ent, existing_bloom) in &cam_q {
        if want_bloom && existing_bloom.is_none() {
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
        } else if !want_bloom && existing_bloom.is_some() {
            commands.entity(cam_ent).remove::<(Bloom, Hdr)>();
        }
    }
}

pub fn run_interactive_app(vfs: ActiveVfs, launch: ClientLaunchConfig) {
    let (w, h) = launch.window_size;
    let mut app = App::new();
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
    .add_plugins((DrivingHudPlugin, RearViewMirrorPlugin))
    .insert_resource(vfs)
    .insert_resource(LaunchConfigRes(launch.clone()))
    .insert_resource(launch.render_config)
    .insert_resource(PendingSceneReload::default())
    .add_systems(Startup, setup_initial_scene)
    .add_systems(Update, fade_skid_ribbons.after(step_simulation_system))
    .add_systems(
        Update,
        (
            step_simulation_system.after(process_pending_reload),
            sync_sim_visuals_system.after(step_simulation_system),
            sync_laser_beams_system.after(step_simulation_system),
            sync_race_checkpoints_system.after(step_simulation_system),
            sync_cockpit_lamps_system.after(step_simulation_system),
            spawn_sbx_vfx_system.after(step_simulation_system),
            sync_vehicle_lights_system.after(sync_sim_visuals_system),
            (
                animate_pedestrian_rig_system.after(sync_remote_pedestrians_system),
                animate_mortar_rigs_system.after(sync_sim_visuals_system),
                mount_vehicle_handguns.after(sync_sim_visuals_system),
                animate_vehicle_handguns
                    .after(mount_vehicle_handguns)
                    .after(camera_controller_system),
                animate_hidden_chassis_rig_system,
            )
                .after(step_simulation_system),
            animate_world_props_and_uvs_system.after(step_simulation_system),
            sync_breakable_props_system.after(step_simulation_system),
            step_flying_debris_system.after(sync_breakable_props_system),
            step_vfx_and_extras_system.after(camera_controller_system),
            sync_remote_pedestrians_system.after(step_simulation_system),
            camera_controller_system.after(step_simulation_system),
            sync_sky_to_camera.after(camera_controller_system),
            handle_viewer_hotkeys,
            process_pending_reload.after(handle_viewer_hotkeys),
            sync_enhanced_camera_fx_system,
        ),
    );
    #[cfg(not(target_arch = "wasm32"))]
    i82_audio::register_stereo_audio(&mut app);
    app.run();
}

#[cfg(target_arch = "wasm32")]
mod wasm_entry {
    use super::*;
    use std::collections::HashSet;
    use std::sync::OnceLock;
    use wasm_bindgen::prelude::*;

    type ModeScoreSyncTuple = (u32, i32, u32, u32, u32, u32, u32, usize, i32, u32, u32, u32);

    enum WasmBridgeCmd {
        SetMode(GameMode),
        SetVehicle(String),
        ApplyCustomVdf(String),
        InvalidateOverlayAsset(String),
        SetMuted(bool),
        SetLostFeatures(bool),
        SetRearViewMirror(bool),
        SetGraphicsOptions {
            upscale_2x: bool,
            anisotropic: bool,
            lighting: bool,
            extended_fog: bool,
        },
        SetMpStatus(String),
        SetLocalPeerId(u32),
        SetLocalTeam(i32),
        SetLocalPingMs(u32),
        SetGamepadInput(f32, f32, f32, bool, bool, bool),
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
        RemoteCustomVdf {
            peer_id: u32,
            vdf_text: String,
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
    static WASM_BRIDGE_QUEUE: OnceLock<Mutex<Vec<WasmBridgeCmd>>> = OnceLock::new();
    static WASM_PLAYER_POSE_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_OUTBOUND_MP: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    static WASM_AUDIO_STATE_JSON: OnceLock<Mutex<String>> = OnceLock::new();
    static WASM_AUDIO_EVENTS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

    pub(super) fn queue_outbound_mp_json(json: String) {
        if let Some(q) = WASM_OUTBOUND_MP.get() {
            q.lock().unwrap().push(json);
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
        requested: HashSet<String>,
        stage: WasmLoadStage,
        pending_vehicle: Option<String>,
        pending_custom_vdf: Option<String>,
        pending_remote_vdfs: HashMap<u32, (String, bool)>,
        pending_broken_props: Vec<(u32, Vec3)>,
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

    fn enqueue_fetch(loader: &mut WasmAssetLoader, file_name: &str) {
        let key = file_name.trim().to_ascii_lowercase();
        // B2: allow `.aim` navmesh fetches in the browser so all 9 arenas with `.aim` meshes navigate properly
        if key.is_empty()
            || key == "user.vdf"
            || key == "none"
            || !loader.requested.insert(key.clone())
        {
            return;
        }
        let url = format!("{}/assets/file/{key}", loader.base_url);
        let queue = loader.queue.clone();
        let in_flight = loader.in_flight.clone();
        *in_flight.lock().unwrap() += 1;
        ehttp::fetch(ehttp::Request::get(url), move |resp| {
            if let Ok(r) = resp
                && r.ok
            {
                queue.lock().unwrap().push((key, r.bytes));
            }
            let mut count = in_flight.lock().unwrap();
            *count = count.saturating_sub(1);
        });
    }

    fn enqueue_level_radar(loader: &mut WasmAssetLoader, level: &str) {
        let stem = level
            .trim_end_matches(".msa")
            .trim_end_matches(".MSA")
            .to_ascii_lowercase();
        enqueue_fetch(loader, &format!("{stem}.map"));
        enqueue_fetch(loader, &format!("{stem}.tga"));
        // R7: also try fetching custom <stem>.aim navmesh for custom arenas
        enqueue_fetch(loader, &format!("{stem}.aim"));
    }

    fn wasm_start_level_fetch(mut loader: ResMut<WasmAssetLoader>) {
        let msa_name = if loader.level.to_ascii_lowercase().ends_with(".msa") {
            loader.level.clone()
        } else {
            format!("{}.msa", loader.level)
        };
        let level_copy = loader.level.clone();
        let startup_vdf = loader.pending_vehicle.clone();
        enqueue_fetch(&mut loader, &msa_name);
        if let Some(vdf) = startup_vdf {
            enqueue_fetch(&mut loader, &vdf);
        }
        enqueue_level_radar(&mut loader, &level_copy);
        for starter in [
            "terr_sq.def",
            "sfcaudio.def",
            "simtext.txt",
            "ais.cfg",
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
            "havik_fx.tga",
            "litstock.vdf",
            "camstock.vdf",
            "panstock.vdf",
            "copstock.vdf",
            "fiastock.vdf",
            "delstock.vdf",
            "polstock.vdf",
            "busstock.vdf",
            "cusstock.vdf",
            "manstock.vdf",
            "a_cptflb.sbx",
            "a_cptflr.sbx",
            "a_potato.sbx",
            "exbd_fbl.sbx",
            "exbd_cld.sbx",
            "xblastsph.sbx",
            "xfirsph1.sbx",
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
            "grlirmis.sbx",
            "grradmis.sbx",
            "missile1.sbx",
            "mmortar1.sbx",
            "anim-gmortar.sbx",
            "mbullet3.sbx",
            "mstreak3.bmp",
            "pfx_flam.tga",
            "pfx_flame.tga",
            "pfx_oilfire.tga",
            "pfx_smk2.tga",
            "pfx_tsmk.tga",
            "pfx_dust.tga",
            "pfx_case.tga",
            "skid1.tga",
            "tfx_oil.tga",
            "tfx_dirt.tga",
            "tfx_gras.tga",
            "tfx_snow.tga",
            "tfx_watr.tga",
            "wfx_wake.tga",
            "tfx_mgma.tga",
            "tfx_havk.tga",
            "missile.wav",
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
            "wfx_bul1.tga",
            "pfx_acid.tga",
            "litebeam.tga",
            "font.tga",
            "font.met",
            "lfhbrake.tga",
            "lfhtail.tga",
            "lfhhead.tga",
            "lffred.tga",
            "lffwhite.tga",
            "shadowmp.tga",
            "ra22ra22.sbx",
            "ra22ra22.tga",
            "ra22_a22.bmp",
            "a_ptcone.sbx",
            "a_pltfcn.bmp",
            "mflare1.sbx",
            "pfx_flare.tga",
            "a_chaf1.tga",
            "paintdmg.tga",
            "splat1.tga",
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
            "elg5star.wav",
            "tconskid.wav",
            "tmetskid.wav",
            "tconroll.wav",
            "tdirroll.wav",
            "bdoor49o.wav",
            "bdoor49c.wav",
            "bswitchn.wav",
            "btowfall.wav",
            "alrmshld.wav",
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
            "bthunder.wav",
            "phitvehi.wav",
            "regen.wav",
            "wgrdbnc.wav",
            "bnitro.wav",
            "succler.wav",
            "exting.wav",
            "h45chxxx.wav",
            "vhorn4xx.wav",
            "pintocar.wav",
            "poutocar.wav",
            "wpselect.wav",
            "regen.wav",
            "clockon2.wav",
            "clockon3.wav",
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
            "trnsdmg.wav",
            "esmarx.wav",
            "btover.wav",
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
        mut sun_q: Query<&mut DirectionalLight>,
        mut audio_bank: Option<ResMut<I82AudioBank>>,
        mut active_sim: Option<ResMut<ActiveSim>>,
    ) {
        if let Some(q_lock) = WASM_BRIDGE_QUEUE.get() {
            let cmds: Vec<WasmBridgeCmd> = std::mem::take(&mut *q_lock.lock().unwrap());
            for c in cmds {
                match c {
                    WasmBridgeCmd::SetMode(m) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_game_mode(m);
                        }
                    }
                    WasmBridgeCmd::SetVehicle(vdf) => {
                        let norm = vdf.trim().to_ascii_lowercase();
                        enqueue_fetch(&mut loader, &norm);
                        if let Ok(bytes) = vfs.overlay.read_bytes(&norm)
                            && let Ok(parsed) = parse_vdf(&decode_i82_text(&bytes))
                        {
                            let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                                parsed.chassis.to_ascii_lowercase()
                            } else {
                                format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                            };
                            enqueue_fetch(&mut loader, &cdf);
                            if let Some(p) = parsed.paint {
                                enqueue_fetch(&mut loader, &p);
                            }
                            if let Ok(cbytes) = vfs.overlay.read_bytes(&cdf)
                                && let Ok(cdef) = parse_cdf(&decode_i82_text(&cbytes))
                            {
                                for g in &cdef.entity.geometry_files {
                                    enqueue_fetch(
                                        &mut loader,
                                        &g.to_ascii_lowercase().replace(".six", ".sbx"),
                                    );
                                }
                            }
                        }
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_vehicle_vdf = Some(norm.clone());
                            sim.persisted_custom_vdf = None;
                        }
                        let ready_now = loader.stage == WasmLoadStage::Ready
                            && pending.next_level.is_none()
                            && *loader.in_flight.lock().unwrap() == 0
                            && vfs.overlay.exists(&norm);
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
                        if let Ok(parsed) = parse_vdf(&vdf_text) {
                            let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                                parsed.chassis.to_ascii_lowercase()
                            } else {
                                format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                            };
                            enqueue_fetch(&mut loader, &cdf);
                            if let Some(p) = &parsed.paint {
                                enqueue_fetch(&mut loader, p);
                            }
                            let applied = active_sim.as_deref_mut().is_some_and(|sim| {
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
                    WasmBridgeCmd::SetLostFeatures(enabled) => {
                        if let Some(bank) = audio_bank.as_deref_mut() {
                            bank.lost_features_audio = enabled;
                        }
                    }
                    WasmBridgeCmd::SetRearViewMirror(enabled) => mirror.0 = enabled,
                    WasmBridgeCmd::SetGraphicsOptions {
                        upscale_2x,
                        anisotropic,
                        lighting,
                        extended_fog,
                    } => {
                        let needs_reload = render_cfg.texture_upscale_2x != upscale_2x
                            || render_cfg.anisotropic_filtering != anisotropic
                            || render_cfg.enhanced_lighting != lighting;
                        render_cfg.texture_upscale_2x = upscale_2x;
                        render_cfg.anisotropic_filtering = anisotropic;
                        render_cfg.enhanced_lighting = lighting;
                        render_cfg.authentic_1999_fog = !extended_fog;
                        let _ = &mut sun_q;
                        if needs_reload && active_sim.is_some() && !loader.level.is_empty() {
                            pending.next_level = Some(loader.level.clone());
                        }
                    }
                    WasmBridgeCmd::SetMpStatus(s) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.mp_status = s;
                        }
                    }
                    WasmBridgeCmd::SetLocalPeerId(pid) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_local_peer_id(Some(pid));
                        }
                    }
                    WasmBridgeCmd::SetLocalTeam(team) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_local_team(team);
                        }
                    }
                    WasmBridgeCmd::SetLocalPingMs(ms) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_local_ping_ms(ms);
                        }
                    }
                    WasmBridgeCmd::SetGamepadInput(t, b, s, hb, fire, spec) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.gamepad_input =
                                if t > 0.01 || b > 0.01 || s.abs() > 0.01 || hb || fire || spec {
                                    Some((t, b, s, hb, fire, spec))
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
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_time_limit_min = time_limit_min;
                            sim.persisted_potato_timer_sec = potato_timer_sec;
                            sim.session
                                .set_match_options(time_limit_min, potato_timer_sec);
                        }
                    }
                    WasmBridgeCmd::SetConditionLimit(limit) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_condition_limit = limit;
                            sim.session.set_condition_limit(limit);
                        }
                    }
                    WasmBridgeCmd::SetTeamCount(tc) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_team_count = tc;
                            sim.session.set_team_count(tc);
                        }
                    }
                    WasmBridgeCmd::SetSoloAiConfig { bot_count, skill } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.persisted_ai_skill = skill;
                            sim.persisted_solo_bot_count = Some(bot_count);
                            sim.session
                                .set_ai_skill(i82_sim::modes::AiSkill::from_u8(skill));
                            sim.session
                                .set_solo_bot_count(bot_count, vfs.provider.as_ref());
                        }
                    }
                    WasmBridgeCmd::SetMpAiConfig {
                        bot_count,
                        difficulty,
                        is_host,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_mp_ai_config(
                                bot_count,
                                difficulty,
                                is_host,
                                vfs.provider.as_ref(),
                            );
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
                        enqueue_fetch(&mut loader, &veh_norm);
                        if let Some(p) = &paint {
                            enqueue_fetch(&mut loader, p);
                        }
                        if let Some(sim) = active_sim.as_deref_mut() {
                            let need_stock_spec = sim
                                .session
                                .vehicles
                                .iter()
                                .find(|v| v.id == id)
                                .is_none_or(|v| {
                                    !v.spec.vdf_file.eq_ignore_ascii_case(&veh_norm)
                                        && !v.spec.vdf_file.starts_with("remote_")
                                });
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
                            // M8: load named stock .vdf spec for remote peers, retrying after fetch if missing
                            if need_stock_spec
                                && !veh_norm.is_empty()
                                && !loader
                                    .pending_remote_vdfs
                                    .get(&id)
                                    .is_some_and(|(_, is_custom)| *is_custom)
                                && !sim.session.try_apply_remote_vdf_by_name(
                                    id,
                                    &veh_norm,
                                    vfs.provider.as_ref(),
                                )
                            {
                                loader.pending_remote_vdfs.insert(id, (veh_norm, false));
                            }
                        }
                    }
                    WasmBridgeCmd::SetPeerVisuals {
                        id,
                        steer,
                        flags,
                        wheel_blown,
                        ped_anim,
                    } => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.set_remote_vehicle_visuals(
                                id,
                                steer,
                                flags,
                                wheel_blown,
                                ped_anim,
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
                        if loader.stage == WasmLoadStage::Ready
                            && let Some(sim) = active_sim.as_deref_mut()
                        {
                            sim.session.apply_remote_prop_broken(prop_id, velocity);
                        } else {
                            // M3: defer broken_props received during async arena switch until new arena spawns
                            loader.pending_broken_props.push((prop_id, velocity));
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
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.spawn_remote_hazard_with_ttl(
                                peer_id, kind, pos, radius, damage, ttl_sec,
                            );
                        }
                    }
                    WasmBridgeCmd::RemoteCustomVdf { peer_id, vdf_text } => {
                        if let Ok(parsed) = parse_vdf(&vdf_text) {
                            let cdf = if parsed.chassis.to_ascii_lowercase().ends_with(".cdf") {
                                parsed.chassis.to_ascii_lowercase()
                            } else {
                                format!("{}.cdf", parsed.chassis.to_ascii_lowercase())
                            };
                            enqueue_fetch(&mut loader, &cdf);
                            if let Some(p) = &parsed.paint {
                                enqueue_fetch(&mut loader, p);
                            }
                        }
                        let applied = active_sim.as_deref_mut().is_some_and(|sim| {
                            sim.session.set_remote_custom_vdf(
                                peer_id,
                                &vdf_text,
                                vfs.provider.as_ref(),
                            )
                        });
                        if applied {
                            loader.pending_remote_vdfs.remove(&peer_id);
                        } else {
                            // M8: hold pending custom VDF and retry once CDF/assets arrive
                            loader.pending_remote_vdfs.insert(peer_id, (vdf_text, true));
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
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.apply_authoritative_mode_sync(
                                team_scores,
                                &trouts,
                                potato_carrier,
                                potato_timer,
                                match_over,
                                match_time,
                                &scores,
                            );
                        }
                    }
                    WasmBridgeCmd::RemovePeer(id) => {
                        if let Some(sim) = active_sim.as_deref_mut() {
                            sim.session.remove_remote_vehicle(id);
                        }
                    }
                }
            }
        }

        if let Some(sim) = active_sim.as_deref()
            && !sim.session.remote_vehicle_ids.is_empty()
            && ((sim.session.sim_time * 60.0) as u64).is_multiple_of(15)
        {
            let mr = &sim.session.mode_runtime;
            let trouts_json: Vec<serde_json::Value> = mr
                .trouts
                .iter()
                .map(|t| {
                    serde_json::json!({
                        "team": t.team,
                        "carrier": t.carrier_vehicle_id.map(|id| sim.session.to_wire_vid(id)),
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
                        "carrier": p.carrier_vehicle_id.map(|id| sim.session.to_wire_vid(id)),
                        "timer": p.timer,
                    })
                })
                .unwrap_or(serde_json::Value::Null);
            let scores_json: Vec<serde_json::Value> = mr
                .scores
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "vid": sim.session.to_wire_vid(s.vehicle_id),
                        "score": s.score,
                        "kills": s.kills,
                        "deaths": s.deaths,
                        "catches": s.catches,
                        "saves": s.saves,
                        "laps": s.laps,
                        "next_checkpoint": s.next_checkpoint,
                        "cash": s.cash,
                        "wins": s.wins,
                        "losses": s.losses,
                        "carries": s.carries,
                    })
                })
                .collect();
            let sync_pkt = serde_json::json!({
                "type": "mode_sync",
                "mode": mr.mode.slug(),
                "team_scores": mr.team_scores,
                "banner": mr.status_banner,
                "match_over": mr.match_over,
                "match_time": mr.match_time,
                "trouts": trouts_json,
                "potato": potato_json,
                "scores": scores_json,
            });
            queue_outbound_mp_json(sync_pkt.to_string());
        }

        if let Some(sim) = active_sim.as_deref()
            && let Some(pose_lock) = WASM_PLAYER_POSE_JSON.get()
        {
            let on_foot = sim.session.player_control == ControlMode::OnFoot;
            let ped = &sim.session.pedestrian;
            let (p, r, vel, destroyed, vdf, paint_str, steer, flags, wheel_blown) =
                if let Some(pidx) = sim.session.player_vehicle_index() {
                    let v = &sim.session.vehicles[pidx];
                    let f: u8 = (if v.braking { 1 } else { 0 })
                        | (if v.headlights_on { 2 } else { 0 })
                        | (if v.no2_timer > 0.0 { 4 } else { 0 });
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
                    let f: u8 = (if v.braking { 1 } else { 0 })
                        | (if v.headlights_on { 2 } else { 0 })
                        | (if v.no2_timer > 0.0 { 4 } else { 0 });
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
            let ped_anim = if on_foot { ped_animation_code(ped) } else { 0 };
            let bots_json = serde_json::to_string(&sim.session.mp_bot_poses())
                .unwrap_or_else(|_| "[]".to_string());
            let json = format!(
                "{{\"pos\":[{:.3},{:.3},{:.3}],\"rot\":[{:.4},{:.4},{:.4},{:.4}],\"vel\":[{:.3},{:.3},{:.3}],\"destroyed\":{},\"vehicle\":\"{}\",\"paint\":\"{}\",\"mode\":\"{}\",\"on_foot\":{},\"ped_pos\":[{:.3},{:.3},{:.3}],\"ped_yaw\":{:.4},\"ped_vel\":[{:.3},{:.3},{:.3}],\"ped_grounded\":{},\"steer\":{:.3},\"flags\":{},\"wheel_blown\":{},\"ped_anim\":{},\"bots\":{}}}",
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
                bots_json
            );
            *pose_lock.lock().unwrap() = json;
        }

        if let Some(lock) = WASM_NEXT_LEVEL.get()
            && let Some(new_level) = lock.lock().unwrap().take()
        {
            loader.level = new_level.clone();
            // R3: always walk FetchingMsa -> FetchingDependencies even when .msa is already in overlay
            // (so dropped/room custom maps still fetch referenced stock .stf/.sbx/.tga/sky/terrain!).
            loader.stage = WasmLoadStage::FetchingMsa;
            let msa_name = if new_level.to_ascii_lowercase().ends_with(".msa") {
                new_level.clone()
            } else {
                format!("{new_level}.msa")
            };
            enqueue_level_radar(&mut loader, &new_level);
            if !vfs.overlay.exists(&msa_name) {
                enqueue_fetch(&mut loader, &msa_name);
            }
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

        let remaining = *loader.in_flight.lock().unwrap();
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
            && let Some(vdf_text) = loader.pending_custom_vdf.take()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            sim.session
                .set_player_custom_vdf(&vdf_text, vfs.provider.as_ref());
        }
        if loader.stage == WasmLoadStage::Ready
            && pending.next_level.is_none()
            && !loader.pending_broken_props.is_empty()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            for (prop_id, velocity) in std::mem::take(&mut loader.pending_broken_props) {
                sim.session.apply_remote_prop_broken(prop_id, velocity);
            }
        }
        if loader.stage == WasmLoadStage::Ready
            && !loader.pending_remote_vdfs.is_empty()
            && let Some(sim) = active_sim.as_deref_mut()
        {
            let pending_map = std::mem::take(&mut loader.pending_remote_vdfs);
            for (pid, (payload, is_custom)) in pending_map {
                let ok = if is_custom {
                    sim.session
                        .set_remote_custom_vdf(pid, &payload, vfs.provider.as_ref())
                } else {
                    sim.session
                        .try_apply_remote_vdf_by_name(pid, &payload, vfs.provider.as_ref())
                };
                if !ok && sim.session.vehicles.iter().any(|v| v.id == pid) {
                    loader.pending_remote_vdfs.insert(pid, (payload, is_custom));
                }
            }
        }

        let msa_name = if loader.level.to_ascii_lowercase().ends_with(".msa") {
            loader.level.clone()
        } else {
            format!("{}.msa", loader.level)
        };

        match loader.stage {
            WasmLoadStage::FetchingMsa => {
                if let Ok(bytes) = vfs.overlay.read_bytes(&msa_name)
                    && let Ok(msa) = parse_msa(&decode_i82_text(&bytes))
                {
                    enqueue_fetch(&mut loader, &msa.terrain_file);
                    enqueue_fetch(&mut loader, &msa.sky.sky_texture);
                    enqueue_fetch(&mut loader, &msa.sky.horizon_texture);
                    // R7: fetch water texture, reflection_map, and custom AI navmesh referenced by .msa
                    if let Some(wt) = msa.water.texture.as_deref() {
                        enqueue_fetch(&mut loader, wt);
                    }
                    if !msa.world.reflection_map.is_empty() {
                        enqueue_fetch(&mut loader, &msa.world.reflection_map);
                    }
                    if let Some(aim) = msa.ai_mesh.as_deref() {
                        enqueue_fetch(&mut loader, aim);
                    }
                    for road in &msa.roads {
                        enqueue_fetch(&mut loader, &road.filename);
                    }
                    for obj in &msa.objects {
                        enqueue_fetch(&mut loader, &obj.file);
                    }
                    loader.stage = WasmLoadStage::FetchingDependencies;
                }
            }
            WasmLoadStage::FetchingDependencies => {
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
                        more.extend(model.referenced_textures());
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
            overlay.insert(name, bytes.to_vec());
        }
        push_bridge_cmd(WasmBridgeCmd::InvalidateOverlayAsset(name.to_string()));
    }

    #[wasm_bindgen]
    pub fn switch_arena(level: &str) {
        if let Some(lock) = WASM_NEXT_LEVEL.get() {
            *lock.lock().unwrap() = Some(level.to_string());
        }
    }

    #[wasm_bindgen]
    pub fn set_game_mode(mode: &str) {
        push_bridge_cmd(WasmBridgeCmd::SetMode(GameMode::from_str_lossy(mode)));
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
    pub fn set_lost_features_mode(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetLostFeatures(enabled));
    }

    #[wasm_bindgen]
    pub fn set_rear_view_mirror(enabled: bool) {
        push_bridge_cmd(WasmBridgeCmd::SetRearViewMirror(enabled));
    }

    #[wasm_bindgen]
    pub fn set_graphics_options(
        upscale_2x: bool,
        anisotropic: bool,
        lighting: bool,
        extended_fog: bool,
    ) {
        push_bridge_cmd(WasmBridgeCmd::SetGraphicsOptions {
            upscale_2x,
            anisotropic,
            lighting,
            extended_fog,
        });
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
    ) {
        push_bridge_cmd(WasmBridgeCmd::SetGamepadInput(
            throttle,
            brake,
            steer,
            handbrake,
            fire,
            use_special,
        ));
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
    pub fn drain_mp_events_json() -> String {
        let items = WASM_OUTBOUND_MP
            .get()
            .map(|q| std::mem::take(&mut *q.lock().unwrap()))
            .unwrap_or_default();
        format!("[{}]", items.join(","))
    }

    #[wasm_bindgen]
    pub fn get_audio_state_json() -> String {
        WASM_AUDIO_STATE_JSON
            .get()
            .map(|l| l.lock().unwrap().clone())
            .unwrap_or_default()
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
    pub fn apply_remote_custom_vdf(peer_id: u32, vdf_text: &str) {
        if !vdf_text.trim().is_empty() {
            push_bridge_cmd(WasmBridgeCmd::RemoteCustomVdf {
                peer_id,
                vdf_text: vdf_text.to_string(),
            });
        }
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

    #[wasm_bindgen(start)]
    pub fn wasm_main() {
        console_error_panic_hook::set_once();

        let level = query_param("level").unwrap_or_else(|| "m10".to_string());
        let base_url = origin_base_url();

        let overlay = Arc::new(MemoryOverlayProvider::new());
        let _ = WASM_OVERLAY.set(overlay.clone());
        let _ = WASM_NEXT_LEVEL.set(Mutex::new(None));
        let _ = WASM_BRIDGE_QUEUE.set(Mutex::new(Vec::new()));
        let _ = WASM_PLAYER_POSE_JSON.set(Mutex::new(String::new()));
        let _ = WASM_OUTBOUND_MP.set(Mutex::new(Vec::new()));
        let _ = WASM_AUDIO_STATE_JSON.set(Mutex::new(String::new()));
        let _ = WASM_AUDIO_EVENTS.set(Mutex::new(Vec::new()));

        let vfs = ActiveVfs {
            provider: overlay.clone(),
            overlay,
        };

        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: format!("Interstate '82 Web - {level}"),
                        canvas: Some("#i82-canvas".to_string()),
                        fit_canvas_to_parent: true,
                        ..default()
                    }),
                    ..default()
                })
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins((DrivingHudPlugin, RearViewMirrorPlugin))
        .insert_resource(vfs)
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
            requested: HashSet::new(),
            stage: WasmLoadStage::FetchingMsa,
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
            pending_broken_props: Vec::new(),
        })
        .add_systems(Startup, (setup_wasm_camera, wasm_start_level_fetch))
        .add_systems(Update, fade_skid_ribbons.after(step_simulation_system))
        .add_systems(
            Update,
            (
                wasm_poll_assets.before(process_pending_reload),
                step_simulation_system.after(process_pending_reload),
                sync_sim_visuals_system.after(step_simulation_system),
                sync_laser_beams_system.after(step_simulation_system),
                sync_race_checkpoints_system.after(step_simulation_system),
                sync_cockpit_lamps_system.after(step_simulation_system),
                spawn_sbx_vfx_system.after(step_simulation_system),
                sync_vehicle_lights_system.after(sync_sim_visuals_system),
                (
                    animate_pedestrian_rig_system.after(sync_remote_pedestrians_system),
                    animate_mortar_rigs_system.after(sync_sim_visuals_system),
                    mount_vehicle_handguns.after(sync_sim_visuals_system),
                    animate_vehicle_handguns
                        .after(mount_vehicle_handguns)
                        .after(camera_controller_system),
                    animate_hidden_chassis_rig_system,
                )
                    .after(step_simulation_system),
                animate_world_props_and_uvs_system.after(step_simulation_system),
                sync_breakable_props_system.after(step_simulation_system),
                step_flying_debris_system.after(sync_breakable_props_system),
                step_vfx_and_extras_system.after(camera_controller_system),
                sync_remote_pedestrians_system.after(step_simulation_system),
                camera_controller_system.after(step_simulation_system),
                sync_sky_to_camera.after(camera_controller_system),
                handle_viewer_hotkeys,
                process_pending_reload.after(handle_viewer_hotkeys),
                sync_enhanced_camera_fx_system,
            ),
        );
        app.run();
    }

    fn setup_wasm_camera(
        mut commands: Commands,
        vfs: Res<ActiveVfs>,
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
            Tonemapping::AcesFitted,
            Transform::from_xyz(0.0, 20.0, 40.0).looking_at(Vec3::ZERO, Vec3::Y),
            FlyCamera::default(),
            Projection::Perspective(PerspectiveProjection {
                fov: 65.0_f32.to_radians(),
                near: 0.2,
                far: 8000.0,
                ..default()
            }),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for _ in 0..10 {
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
            centers: [Vec3::new(0.8, 0.05, z), Vec3::new(-0.8, 0.05, z)],
            surfaces: [1, 1],
            half_width: Vec3::NEG_X * 0.21,
            distance: [0.0; 2],
        }
    }

    #[test]
    fn skid_ribbons_share_edges_and_roll_over_at_32_segments() {
        let mut pair = SkidPair::default();
        assert!(!pair.push(skid_sample(0.0), 0.0));
        for i in 1..=32 {
            assert!(pair.push(skid_sample(i as f32), 1.0));
        }
        for wheel in 0..2 {
            let mesh = pair.mesh(wheel);
            assert_eq!(mesh.count_vertices(), 66);
            let indices: Vec<_> = mesh.indices().unwrap().iter().collect();
            assert_eq!(indices.len(), 192);
            for (i, quad) in indices.chunks_exact(6).enumerate() {
                let a = i * 2;
                assert_eq!(quad, [a, a + 1, a + 2, a + 2, a + 1, a + 3]);
            }
        }
        let full = pair.mesh(0);
        assert!(pair.push(skid_sample(33.0), 2.0));
        let next = pair.mesh(0);
        assert_eq!(next.count_vertices(), 4);
        assert_eq!(next.indices().unwrap().len(), 6);
        let positions = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap() {
            VertexAttributeValues::Float32x3(values) => values.clone(),
            _ => panic!("expected 3D skid vertices"),
        };
        assert_eq!(positions(&full)[64..], positions(&next)[..2]);
        assert_eq!(pair.samples[0].distance, [32.0; 2]);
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
        let contact = SkidSample::from_vehicle(&car, ground).unwrap();
        assert_eq!(contact.centers[0].y, 4.05);
        car.skidding = false;
        assert!(SkidSample::from_vehicle(&car, ground).is_none());
        car.skidding = true;
        car.grounded = false;
        assert!(SkidSample::from_vehicle(&car, ground).is_none());
        car.grounded = true;
        car.prev_wheel_comp[2] = 0.0;
        assert!(SkidSample::from_vehicle(&car, ground).is_none());

        let mut pair = SkidPair::default();
        assert!(!pair.push(skid_sample(0.0), 0.0));
        assert!(pair.push(skid_sample(1.0), 0.1));
        assert!(!pair.push(
            SkidSample {
                surfaces: [1, 2],
                ..skid_sample(2.0)
            },
            0.2
        ));
        assert_eq!(pair.samples.len(), 1);
        assert_eq!(pair.samples[0].distance, [0.0; 2]);
    }

    #[test]
    fn skid_ribbon_fades_then_despawns_at_ten_seconds() {
        let mut pair = SkidPair::default();
        pair.push(skid_sample(0.0), 0.0);
        pair.push(skid_sample(1.0), 0.1);
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(pair.mesh(0));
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
        assert!(!pair.push(skid_sample(2.0), 10.0));
        assert_eq!(pair.samples.len(), 1);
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
    }

    #[test]
    fn independent_rig_clocks_keep_striding_during_recoil() {
        let mut local = PedRig::default();
        let mut remote = PedRig {
            peer_id: Some(1),
            ..default()
        };
        local.advance(1, Vec3::Z * 4.62, 0.0, 0.1);
        remote.advance(1, Vec3::NEG_Z * 1.7, 0.0, 0.1);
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
}
