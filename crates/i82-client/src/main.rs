#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::Duration;

    use bevy::anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening;
    use bevy::anti_alias::fxaa::Fxaa;
    use bevy::asset::RenderAssetUsages;
    #[cfg(feature = "raytracing")]
    use bevy::camera::CameraMainTextureUsages;
    use bevy::camera::RenderTarget;
    use bevy::pbr::{ContactShadows, ScreenSpaceAmbientOcclusion, ScreenSpaceReflections};
    use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
    use bevy::prelude::*;
    use bevy::render::RenderPlugin;
    use bevy::render::render_resource::TextureFormat;
    #[cfg(feature = "raytracing")]
    use bevy::render::render_resource::TextureUsages;
    use bevy::render::renderer::RenderDevice;
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    #[cfg(feature = "raytracing")]
    use bevy::solari::{
        pathtracer::{Pathtracer, PathtracingPlugin},
        prelude::SolariPlugins,
    };
    use bevy::time::TimeUpdateStrategy;
    use bevy::window::ExitCondition;
    use bevy::winit::WinitPlugin;
    use clap::{Parser, ValueEnum};
    use i82_client::{
        ActiveSim, ActiveVfs, CameraOverride, ClientLaunchConfig, KeyBindings, LaunchConfigRes,
        No2FlameState, VfxAssets, animate_pedestrian_rig_system, build_layered_vfs,
        chase_camera_pose, collapse_props_system, compute_camera_transform, mission_beacon_dist_m,
        run_interactive_app, spawn_playable_arena, spawn_vehicle_showcase,
        step_flying_debris_system, step_vfx_and_extras_system, sync_breakable_props_system,
        sync_cockpit_lamps_system, sync_decoy_visuals_system, sync_dynamic_lights_system,
        sync_mission_actors_system, sync_no2_flames_system, sync_race_checkpoints_system,
        sync_sim_visuals_system, sync_sky_to_camera,
    };
    #[cfg(feature = "raytracing")]
    use i82_client::{i82_solari_lighting, sync_raytracing_meshes_system};
    use i82_render::realism::{RealismOptions, cinematic_components};
    use i82_render::{ArenaSkyEnvironmentMap, I82RenderConfig, RetailReflectionEnvironmentMap};
    use i82_sim::modes::GameMode;
    use i82_sim::{CameraMode, FIXED_DT, PlayerCommand};
    use i82_ui::{DrivingHudPlugin, HudState};
    use i82_vfs::{
        HttpRangeProvider, LocalDirProvider, MemoryOverlayProvider, VfsProvider,
        detect_installed_game_dir, load_saved_game_dir, normalize_game_dir, save_game_dir,
    };

    #[derive(Debug, Clone, Copy, ValueEnum)]
    enum CliMode {
        Drive,
        Hood,
        Interior,
        Ped,
        Fly,
    }

    #[derive(Debug, Parser)]
    #[command(
        name = "i82-client",
        about = "Interstate '82 Playable Client & Headless Screenshot CLI"
    )]
    struct Cli {
        #[arg(long)]
        game_dir: Option<PathBuf>,

        #[arg(long)]
        pick_dir: bool,

        #[arg(long)]
        no_picker: bool,

        #[arg(long)]
        assets_url: Option<String>,

        #[arg(long)]
        addon: Vec<PathBuf>,

        #[arg(long, default_value = "m10")]
        level: String,

        #[arg(long)]
        vehicle: Option<String>,

        #[arg(long)]
        player_vdf: Option<String>,

        #[arg(long)]
        screenshot: Option<PathBuf>,

        #[arg(long, value_parser = parse_cam)]
        cam: Option<CameraOverride>,

        #[arg(long, value_parser = parse_vec3)]
        look_at: Option<Vec3>,

        #[arg(long, value_enum, default_value = "drive")]
        mode: CliMode,

        #[arg(long, default_value = "ctt", value_parser = parse_game_mode)]
        game_mode: GameMode,

        #[arg(long)]
        scoreboard: bool,

        #[arg(long)]
        no_bots: bool,

        #[arg(long, default_value_t = 0)]
        sim_steps: u32,

        #[arg(long)]
        fire: bool,

        #[arg(long)]
        no2: bool,

        #[arg(long)]
        destroy_target: bool,

        #[arg(long)]
        smash_window: bool,

        #[arg(long)]
        headlights: bool,

        #[arg(long, default_value = "1280x720", value_parser = parse_size)]
        size: (u32, u32),

        #[arg(long)]
        authentic_fog: bool,

        /// Doubles the enhanced modes' view distance.
        #[arg(long)]
        long_view: bool,

        #[arg(long)]
        enhanced_graphics: bool,

        /// Native Desktop ULTRA preset (Enhanced Graphics v4 + real-time SSAO, Screen-Space
        /// Reflections, Contact Shadows, and Motion Blur).
        #[arg(long)]
        ultra_graphics: bool,
        /// Enhanced v5 (Photoreal): Enhanced v4 plus every realism layer, from the original art
        #[arg(long, default_value_t = false)]
        photoreal_graphics: bool,
        /// Pick Enhanced v5 layers: all or a list of pbr,parallax,flake,wet,haze,lights,grade.
        /// Add night (or neon,taa) for neon lighting and temporal anti-aliasing. wetstreets makes
        /// every night street wet; without it only rainy levels are. Add world (or sky,ground,cover)
        /// for a physically based sky with matching light, natural ground and plants. Add models (or
        /// cars,buildings,peds) for detailed models generated from the original files
        /// (overrides the --photoreal-graphics set; Enhanced v4 switches stay separate)
        #[arg(long, value_name = "LAYERS", value_parser = RealismOptions::parse_list)]
        realism: Option<RealismOptions>,

        /// Native Desktop Hardware Ray Tracing via Bevy Solari (ReSTIR DI+GI + hardware shadows,
        /// requires `--features raytracing` and a Vulkan/DX12/Metal ray-query GPU).
        #[arg(long)]
        ray_tracing: bool,

        /// Native Desktop Progressive Unbiased Hardware Path Tracer via Bevy Solari Pathtracer
        /// (implies `--ray-tracing`, requires `--features raytracing`).
        #[arg(long)]
        pathtracer: bool,

        /// Warmup / path-tracer sample frames rendered before capturing each frame.
        #[arg(long)]
        spp: Option<u32>,

        /// Record a headless PNG frame sequence (`frame_00000.png`..) to this directory for video encoding.
        #[arg(long)]
        record_dir: Option<PathBuf>,

        /// Number of video frames to capture when `--record-dir` is set.
        #[arg(long, default_value_t = 120)]
        record_frames: u32,

        /// Target video FPS when `--record-dir` is set (controls sim advancement per frame).
        #[arg(long, default_value_t = 30)]
        record_fps: u32,

        /// Smoothly orbit the camera around the hero vehicle/pedestrian during `--record-dir` capture.
        #[arg(long)]
        record_orbit: bool,

        #[arg(long)]
        markers: bool,

        #[arg(long)]
        menu: bool,

        /// Show the live onscreen diagnostic/FPS debug overlay (also toggleable in-game via F9).
        #[arg(long)]
        debug_overlay: bool,
    }

    fn parse_game_mode(s: &str) -> Result<GameMode, String> {
        GameMode::parse(s)
            .ok_or_else(|| "expected ctt, potato, killfest, scored or race".to_string())
    }

    fn parse_size(s: &str) -> Result<(u32, u32), String> {
        let (w, h) = s
            .split_once(['x', 'X'])
            .ok_or_else(|| format!("expected WxH size, got {s}"))?;
        let width: u32 = w.parse().map_err(|_| format!("invalid width {w}"))?;
        let height: u32 = h.parse().map_err(|_| format!("invalid height {h}"))?;
        if width == 0 || height == 0 {
            return Err("width and height must be positive".to_string());
        }
        Ok((width, height))
    }

    fn parse_vec3(s: &str) -> Result<Vec3, String> {
        let parts: Vec<f32> = s
            .split(',')
            .map(|p| p.trim().parse::<f32>())
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| format!("invalid Vec3 {s}: {e}"))?;
        if parts.len() != 3 {
            return Err(format!("expected x,y,z (3 floats), got {s}"));
        }
        Ok(Vec3::new(parts[0], parts[1], parts[2]))
    }

    fn parse_cam(s: &str) -> Result<CameraOverride, String> {
        let parts: Vec<f32> = s
            .split(',')
            .map(|p| p.trim().parse::<f32>())
            .collect::<std::result::Result<_, _>>()
            .map_err(|e| format!("invalid camera spec {s}: {e}"))?;
        match parts.len() {
            3 => Ok(CameraOverride {
                pos: Vec3::new(parts[0], parts[1], parts[2]),
                yaw_deg: 0.0,
                pitch_deg: -15.0,
            }),
            5 => Ok(CameraOverride {
                pos: Vec3::new(parts[0], parts[1], parts[2]),
                yaw_deg: parts[3],
                pitch_deg: parts[4],
            }),
            _ => Err(format!(
                "expected x,y,z or x,y,z,yaw_deg,pitch_deg, got {s}"
            )),
        }
    }

    fn load_addon_overlay(paths: &[PathBuf]) -> Result<Vec<Arc<dyn VfsProvider>>, String> {
        let mut out: Vec<Arc<dyn VfsProvider>> = Vec::new();
        for path in paths {
            if path.is_dir() {
                let overlay = Arc::new(MemoryOverlayProvider::new());
                collect_dir_into_overlay(path, &overlay)?;
                out.push(overlay);
            } else if path.is_file() {
                let overlay = Arc::new(MemoryOverlayProvider::new());
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| format!("invalid file name {}", path.display()))?;
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                overlay.insert(name, bytes);
                out.push(overlay);
            } else {
                return Err(format!("addon path not found: {}", path.display()));
            }
        }
        Ok(out)
    }

    fn collect_dir_into_overlay(dir: &Path, overlay: &MemoryOverlayProvider) -> Result<(), String> {
        for entry in std::fs::read_dir(dir)
            .map_err(|e| format!("failed to read {}: {e}", dir.display()))?
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if path.is_dir() {
                collect_dir_into_overlay(&path, overlay)?;
            } else if path.is_file()
                && let Some(name) = path.file_name().and_then(|s| s.to_str())
            {
                let bytes = std::fs::read(&path)
                    .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
                overlay.insert(name, bytes);
            }
        }
        Ok(())
    }

    fn pick_game_dir_interactive(initial: Option<&Path>) -> Result<PathBuf, String> {
        loop {
            let mut dialog = rfd::FileDialog::new()
                .set_title("Open82 - Select your Interstate '82 folder (containing i82.zfs)");
            if let Some(dir) = initial
                && dir.is_dir()
            {
                dialog = dialog.set_directory(dir);
            }
            let Some(picked) = i82_client::native_dialog::with_runtime(|| dialog.pick_folder())
            else {
                return Err(
                    "No Interstate '82 folder selected. Run again and select the folder containing i82.zfs (or pass --game-dir <path>).".to_string()
                );
            };
            if let Some(valid) = normalize_game_dir(&picked) {
                save_game_dir(&valid);
                return Ok(valid);
            }
            let retry = i82_client::native_dialog::with_runtime(|| {
                rfd::MessageDialog::new()
                .set_title("Open82 - Interstate '82 Files Not Found")
                .set_level(rfd::MessageLevel::Warning)
                .set_description(format!(
                    "Could not find i82.zfs inside:\n{}\n\nPlease select your extracted Interstate '82 installation folder (such as your GOG Games\\Interstate '82 directory).",
                    picked.display()
                ))
                .set_buttons(rfd::MessageButtons::OkCancel)
                .show()
            });
            if retry != rfd::MessageDialogResult::Ok {
                return Err(format!(
                    "i82.zfs not found in selected folder {}",
                    picked.display()
                ));
            }
        }
    }

    fn resolve_local_game_dir(cli: &Cli) -> Result<PathBuf, String> {
        if let Some(explicit) = &cli.game_dir {
            if let Some(valid) = normalize_game_dir(explicit) {
                save_game_dir(&valid);
                return Ok(valid);
            }
            return Ok(explicit.clone());
        }
        let saved = load_saved_game_dir();
        if !cli.pick_dir {
            if let Some(dir) = saved {
                return Ok(dir);
            }
            if let Some(dir) = detect_installed_game_dir() {
                save_game_dir(&dir);
                return Ok(dir);
            }
        }
        if cli.screenshot.is_none() && cli.record_dir.is_none() && !cli.no_picker {
            return pick_game_dir_interactive(saved.as_deref());
        }
        Ok(PathBuf::from(".game-data/i82"))
    }

    fn open_base_vfs(cli: &Cli) -> Result<(Arc<dyn VfsProvider>, Option<PathBuf>), String> {
        if let Some(url) = &cli.assets_url {
            let http = HttpRangeProvider::connect_server_index(url)
                .map_err(|e| format!("failed to connect to hosted assets {url}: {e}"))?;
            return Ok((Arc::new(http), None));
        }

        let dir = resolve_local_game_dir(cli)?;
        let local = LocalDirProvider::open(&dir)
            .map_err(|e| format!("failed to open extracted game dir {}: {e}", dir.display()))?;
        Ok((Arc::new(local), Some(dir)))
    }

    #[derive(Clone)]
    enum OffscreenTarget {
        Single(PathBuf),
        Sequence {
            dir: PathBuf,
            frames: u32,
            fps: u32,
            orbit: bool,
        },
    }

    #[allow(clippy::too_many_arguments)]
    fn render_offscreen_output(
        vfs: ActiveVfs,
        launch: ClientLaunchConfig,
        output: OffscreenTarget,
        mode: CliMode,
        sim_steps: u32,
        fire: bool,
        use_no2: bool,
        destroy_target: bool,
        smash_window: bool,
        headlights: bool,
        show_scoreboard: bool,
        player_vdf: Option<String>,
        spp_override: Option<u32>,
    ) -> Result<(), String> {
        match &output {
            OffscreenTarget::Single(out_path) => {
                if let Some(parent) = out_path.parent()
                    && !parent.as_os_str().is_empty()
                {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
                }
            }
            OffscreenTarget::Sequence { dir, .. } => {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("failed to create {}: {e}", dir.display()))?;
            }
        }

        let (width, height) = launch.window_size;
        let hw_rt = launch.render_config.hardware_raytracing;
        let hw_pt = launch.render_config.pathtracer;

        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .disable::<WinitPlugin>()
                .disable::<bevy::audio::AudioPlugin>(),
        )
        .add_plugins((
            DrivingHudPlugin,
            i82_render::ground_fade::GroundFadePlugin,
            i82_render::headlight::HeadlightPlugin,
            i82_render::night::NightFxPlugin,
            i82_render::outdoor::OutdoorPlugin,
        ));
        if launch.start_in_menu {
            app.add_plugins(i82_client::shell::DynaDyneShellPlugin);
        }
        #[cfg(feature = "raytracing")]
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
            .insert_resource(i82_client::DebugOverlayState {
                enabled: launch.debug_overlay,
                ..default()
            })
            .insert_resource(launch.render_config.clone())
            .insert_resource(i82_client::PendingSceneReload::default())
            .init_resource::<No2FlameState>()
            .init_resource::<i82_render::model::SbxVfxPrototypeCache>()
            .add_systems(
                Update,
                (
                    i82_client::sync_debug_overlay_system,
                    sync_sim_visuals_system,
                    sync_no2_flames_system.after(sync_sim_visuals_system),
                    i82_client::ground_strips::sync_ground_strips_system,
                    sync_decoy_visuals_system.after(sync_sim_visuals_system),
                    sync_cockpit_lamps_system.after(sync_sim_visuals_system),
                    (
                        sync_race_checkpoints_system,
                        i82_client::show_trout_bases_system.after(sync_sim_visuals_system),
                    ),
                    animate_pedestrian_rig_system,
                    sync_mission_actors_system,
                    (sync_breakable_props_system, collapse_props_system).chain(),
                    (
                        step_flying_debris_system,
                        i82_client::knocked::step_knocked_props_system,
                        i82_client::rubble::step_rubble_system,
                    )
                        .after(sync_breakable_props_system),
                    step_vfx_and_extras_system.after(sync_sim_visuals_system),
                    (sync_sky_to_camera, i82_client::sync_hearing_limit).chain(),
                    sync_dynamic_lights_system.after(sync_sim_visuals_system),
                    i82_client::sync_vehicle_lights_system.after(sync_sim_visuals_system),
                ),
            );

        app.finish();
        app.cleanup();

        let mut sub_apps = std::mem::take(app.sub_apps_mut());

        let target_handle = {
            let mut target =
                Image::new_target_texture(width, height, TextureFormat::Rgba8UnormSrgb, None);
            target.asset_usage = RenderAssetUsages::RENDER_WORLD;
            sub_apps
                .main
                .world_mut()
                .resource_mut::<Assets<Image>>()
                .add(target)
        };

        {
            let world = sub_apps.main.world_mut();
            let vfs_arc = world.resource::<ActiveVfs>().provider.clone();
            let render_cfg = world.resource::<I82RenderConfig>().clone();
            let launch_cfg = world.resource::<LaunchConfigRes>().0.clone();

            let mut scene_info = None;
            let mut vfx_out = None;
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        vfx_out = Some(VfxAssets::create(
                            vfs_arc.as_ref(),
                            &mut meshes,
                            &mut materials,
                            &mut images,
                        ));
                        world.resource_scope(|world, mut clear_color: Mut<ClearColor>| {
                            let mut commands = world.commands();
                            if let Some(vdf_name) = &launch_cfg.vehicle_showcase {
                                let (p, t, f, s) = spawn_vehicle_showcase(
                                    &mut commands,
                                    vdf_name,
                                    vfs_arc.as_ref(),
                                    &mut meshes,
                                    &mut materials,
                                    &mut images,
                                    &mut clear_color,
                                );
                                scene_info = Some(Ok((p, t, f, s, None, None)));
                            } else {
                                let res = spawn_playable_arena(
                                    &mut commands,
                                    &launch_cfg.level,
                                    vfs_arc.as_ref(),
                                    &mut meshes,
                                    &mut materials,
                                    &mut images,
                                    &render_cfg,
                                    launch_cfg.initial_camera_mode,
                                    launch_cfg.initial_game_mode,
                                    launch_cfg.bots_enabled,
                                    true,
                                )
                                .map(
                                    |(_, summary, fog, sim, art)| {
                                        clear_color.0 = fog.color;
                                        (
                                            Vec3::from_array(summary.default_camera_pos),
                                            Vec3::from_array(summary.default_camera_target),
                                            Some(fog),
                                            summary,
                                            Some(sim),
                                            Some(art),
                                        )
                                    },
                                );
                                scene_info = Some(res);
                            }
                        });
                    });
                });
            });
            if let Some(vfx) = vfx_out {
                world.insert_resource(vfx);
            }
            world.flush();

            let (mut cam_pos, mut cam_target, fog, summary, maybe_sim, maybe_art) = scene_info
                .expect("scene setup ran")
                .map_err(|e| format!("failed to spawn scene: {e}"))?;

            if let Some(art) = maybe_art {
                world.insert_resource(art);
            }

            if let Some(mut active_sim) = maybe_sim {
                if let Some(pvdf) = player_vdf.as_deref() {
                    active_sim
                        .session
                        .set_player_vehicle(pvdf, vfs_arc.as_ref());
                }
                if headlights && let Some(v) = active_sim.session.vehicles.first_mut() {
                    v.headlights_on = true;
                }
                active_sim.show_scoreboard = show_scoreboard;
                if smash_window
                    && let Some(win) = active_sim
                        .session
                        .world
                        .breakables
                        .iter()
                        .find(|b| b.is_window)
                        .cloned()
                {
                    let approach = (win.rotation * Vec3::Z).normalize_or(Vec3::Z);
                    let car_pos = win.center - approach * 4.5;
                    let g = active_sim.session.world.sample_ground(car_pos);
                    let car_rot = Quat::from_rotation_y(approach.x.atan2(approach.z));
                    active_sim.session.vehicles[0]
                        .reset_at(Vec3::new(car_pos.x, g.height + 0.08, car_pos.z), car_rot);
                    active_sim.session.vehicles[0].velocity = approach * 22.0;
                    active_sim.session.world.smash_breakables_near(
                        win.center,
                        2.0,
                        approach * 24.0,
                    );
                }
                if destroy_target && active_sim.session.vehicles.len() > 1 {
                    let fwd = active_sim.session.vehicles[0].forward();
                    let ppos = active_sim.session.vehicles[0].position;
                    let target_pos = ppos + fwd * 22.0;
                    let g = active_sim.session.world.sample_ground(target_pos);
                    active_sim.session.vehicles[1].position =
                        Vec3::new(target_pos.x, g.height + 0.04, target_pos.z);
                    active_sim.session.vehicles[1].armor = 500.0;
                    active_sim.session.vehicles[1].internal = 400.0;
                }

                if matches!(mode, CliMode::Ped) {
                    active_sim.session.force_exit_to_pedestrian();
                    let mut pcmd = PlayerCommand::default();
                    pcmd.pedestrian.move_forward = 1.0;
                    for _ in 0..sim_steps.max(12) {
                        active_sim.session.step(FIXED_DT, &pcmd);
                    }
                    if fire {
                        let mut fcmd = PlayerCommand::default();
                        fcmd.pedestrian.fire_handgun = true;
                        active_sim.session.step(FIXED_DT, &fcmd);
                    }
                } else {
                    for step_idx in 0..sim_steps {
                        let mut cmd = PlayerCommand::default();
                        cmd.vehicle.throttle = 1.0;
                        if use_no2 && step_idx == 10 {
                            cmd.vehicle.use_special = true;
                        }
                        if fire && step_idx + 24 >= sim_steps {
                            cmd.vehicle.fire = true;
                        }
                        active_sim.session.step(FIXED_DT, &cmd);
                    }
                }
                active_sim.snapshot_previous_poses();

                if launch_cfg.camera_override.is_none() && !matches!(mode, CliMode::Fly) {
                    let (p, t) = chase_camera_pose(&active_sim.session, active_sim.cam_mode);
                    cam_pos = p;
                    cam_target = t;
                }

                let snap = active_sim.session.hud_snapshot();
                let beacon_dist = mission_beacon_dist_m(&active_sim.session);
                let mission_notification = active_sim
                    .session
                    .mission_runtime
                    .as_ref()
                    .and_then(|rt| rt.notification_text().map(ToOwned::to_owned));
                world.insert_resource(HudState {
                    snapshot: snap,
                    cam_mode: active_sim.cam_mode,
                    look_yaw_offset: active_sim.look_yaw_offset,
                    fog_1999: render_cfg.authentic_1999_fog,
                    muted: false,
                    visible: !matches!(mode, CliMode::Fly) || launch_cfg.camera_override.is_none(),
                    show_scoreboard: active_sim.show_scoreboard,
                    show_wireframe_map: active_sim.show_wireframe_map,
                    touch_buttons: false,
                    mp_status: active_sim.mp_status.clone(),
                    target_screen_norm: None,
                    target_offscreen_dir: None,
                    target_internal_frac: 1.0,
                    target_armor_frac: 1.0,
                    mission_beacon_dist_m: beacon_dist,
                    scene: false,
                    lost_features: false,
                    mission_notification,
                    is_scripted_mission: active_sim.session.mission_runtime.is_some()
                        && active_sim.session.mode_runtime.mode != GameMode::Race,
                });
                world.insert_resource(active_sim);
            }

            let output_label = match &output {
                OffscreenTarget::Single(p) => p.display().to_string(),
                OffscreenTarget::Sequence { dir, frames, .. } => {
                    format!("{} ({frames} frames)", dir.display())
                }
            };
            println!(
                "Rendering '{}' ({}) -> {output_label} ({width}x{height}, hw_rt={hw_rt}, pathtracer={hw_pt}): chunks={} tris={} objs={} cars={} ctf_bases={}",
                summary.level_name,
                summary.description,
                summary.terrain_chunks,
                summary.terrain_triangles,
                summary.static_objects_spawned,
                summary.vehicles_spawned,
                summary.ctf_bases
            );

            let (transform, _, _) = compute_camera_transform(
                cam_pos,
                cam_target,
                launch_cfg.camera_override.as_ref(),
                launch_cfg.look_at,
            );

            let (cam_fov, cam_near) = if matches!(mode, CliMode::Interior) {
                (i82_client::resolve_camera_fov_rad(None), 0.05)
            } else {
                (i82_client::resolve_camera_fov_rad(None), 0.2)
            };
            let sky_ibl = world
                .get_resource::<ArenaSkyEnvironmentMap>()
                .map(|r| r.env_map.clone())
                .or_else(|| {
                    world
                        .get_resource::<RetailReflectionEnvironmentMap>()
                        .map(|r| r.surface_env_map.clone())
                });
            let mut cam = world.spawn((
                Camera3d::default(),
                IsDefaultUiCamera,
                i82_render::tonemapping_for_config(&render_cfg),
                i82_render::deband_dither_for_config(&render_cfg),
                RenderTarget::Image(target_handle.clone().into()),
                transform,
                Projection::Perspective(PerspectiveProjection {
                    fov: cam_fov,
                    near: cam_near,
                    far: 8000.0,
                    ..default()
                }),
            ));
            if let Some(fog_comp) = fog {
                cam.insert(fog_comp);
            }
            if render_cfg.enhanced_lighting
                || render_cfg.raytraced_bake
                || render_cfg.ultra_post_fx
                || render_cfg.hardware_raytracing
            {
                cam.insert(Bloom {
                    intensity: 0.16,
                    low_frequency_boost: 0.55,
                    prefilter: BloomPrefilter {
                        threshold: 0.85,
                        threshold_softness: 0.35,
                    },
                    composite_mode: BloomCompositeMode::Additive,
                    ..Bloom::NATURAL
                });
                if !render_cfg.hardware_raytracing {
                    cam.insert((
                        Fxaa::default(),
                        ContrastAdaptiveSharpening {
                            enabled: true,
                            sharpening_strength: 0.45,
                            denoise: false,
                        },
                    ));
                } else {
                    cam.insert(ContrastAdaptiveSharpening {
                        enabled: true,
                        sharpening_strength: 0.20,
                        denoise: true,
                    });
                }
                if let Some(env_map) = sky_ibl {
                    cam.insert(env_map);
                }
            }
            if render_cfg.realism.cinematic_grade {
                cam.insert(cinematic_components());
            }
            #[cfg(feature = "raytracing")]
            if render_cfg.hardware_raytracing {
                cam.insert((
                    Msaa::Off,
                    CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
                ));
                if render_cfg.pathtracer {
                    cam.insert(Pathtracer::default());
                } else {
                    cam.insert(i82_solari_lighting());
                }
            }
            if render_cfg.ultra_post_fx && !render_cfg.hardware_raytracing {
                cam.insert((
                    Msaa::Off,
                    ScreenSpaceAmbientOcclusion::default(),
                    ScreenSpaceReflections::default(),
                    ContactShadows::default(),
                ));
            }
        }

        let pump = |sub_apps: &mut bevy::app::SubApps| {
            sub_apps.update();
            let device = sub_apps.main.world().resource::<RenderDevice>();
            let _ = device
                .wgpu_device()
                .poll(bevy::render::render_resource::PollType::Wait {
                    submission_index: None,
                    timeout: None,
                });
        };

        let capture_one =
            |sub_apps: &mut bevy::app::SubApps, out_path: PathBuf| -> Result<(), String> {
                if out_path.is_file() {
                    let _ = std::fs::remove_file(&out_path);
                }
                let out_check = out_path.clone();
                sub_apps
                    .main
                    .world_mut()
                    .spawn(Screenshot::image(target_handle.clone()))
                    .observe(save_to_disk(out_path));

                for _ in 0..24 {
                    pump(sub_apps);
                    if out_check.is_file() {
                        break;
                    }
                }

                if !out_check.is_file() {
                    return Err(format!(
                        "screenshot file was not written to {}",
                        out_check.display()
                    ));
                }
                Ok(())
            };

        let warmup_frames = spp_override.unwrap_or(if hw_pt {
            32
        } else if hw_rt {
            16
        } else {
            3
        });
        for _ in 0..warmup_frames.max(3) {
            pump(&mut sub_apps);
        }

        match output {
            OffscreenTarget::Single(out_path) => capture_one(&mut sub_apps, out_path),
            OffscreenTarget::Sequence {
                dir,
                frames,
                fps,
                orbit,
            } => {
                let fps = fps.max(1);
                let sim_dt_per_frame = 1.0 / fps as f32;
                let substeps = ((sim_dt_per_frame / FIXED_DT).round() as u32).max(1);
                // Legs, smoke and rain follow the video's clock, not the time a frame takes to render.
                let set_clock = |sub_apps: &mut bevy::app::SubApps, secs: f32| {
                    let step = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(secs));
                    sub_apps.main.insert_resource(step);
                };
                let base_orbit_center: Vec3 = sub_apps
                    .main
                    .world()
                    .get_resource::<ActiveSim>()
                    .and_then(|s| {
                        s.session
                            .vehicles
                            .first()
                            .map(|v| v.position + Vec3::Y * 1.1)
                    })
                    .unwrap_or(Vec3::new(0.0, 1.2, 0.0));
                let settle_ticks = spp_override
                    .unwrap_or(if hw_pt {
                        12
                    } else if hw_rt {
                        2
                    } else {
                        1
                    })
                    .max(1);

                for frame_idx in 0..frames {
                    if orbit {
                        let t = frame_idx as f32 / frames.max(1) as f32;
                        let angle = t * std::f32::consts::TAU;
                        let radius = 8.2 + (angle * 2.0).sin() * 1.1;
                        let elev = 2.6 + (angle).sin() * 0.8;
                        let pos = base_orbit_center
                            + Vec3::new(angle.sin() * radius, elev, angle.cos() * radius);
                        let world = sub_apps.main.world_mut();
                        let mut q = world.query_filtered::<&mut Transform, With<Camera3d>>();
                        for mut tf in q.iter_mut(world) {
                            *tf = Transform::from_translation(pos)
                                .looking_at(base_orbit_center, Vec3::Y);
                        }
                        #[cfg(feature = "raytracing")]
                        if hw_pt {
                            let mut pq = world.query::<&mut Pathtracer>();
                            for mut pt in pq.iter_mut(world) {
                                pt.reset = true;
                            }
                        }
                    } else {
                        let world = sub_apps.main.world_mut();
                        let mut new_cam_pose = None;
                        if let Some(mut active_sim) = world.get_resource_mut::<ActiveSim>() {
                            for s in 0..substeps {
                                let mut cmd = PlayerCommand::default();
                                if matches!(mode, CliMode::Ped) {
                                    cmd.pedestrian.move_forward = 1.0;
                                    if fire && frame_idx % 8 == 0 && s == 0 {
                                        cmd.pedestrian.fire_handgun = true;
                                    }
                                } else {
                                    cmd.vehicle.throttle = 1.0;
                                    // Gentle cinematic weaving so wheels turn & sun reflections sweep across fenders
                                    let phase = (frame_idx as f32 / fps as f32) * 0.85;
                                    cmd.vehicle.steer = (phase.sin() * 0.22).clamp(-0.35, 0.35);
                                    if use_no2 && frame_idx == 15 && s == 0 {
                                        cmd.vehicle.use_special = true;
                                    }
                                    if fire && frame_idx >= 30 && frame_idx % 4 == 0 {
                                        cmd.vehicle.fire = true;
                                    }
                                }
                                let events = active_sim.session.step(FIXED_DT, &cmd);
                                active_sim.follow_scene(&events);
                            }
                            active_sim.snapshot_previous_poses();
                            if !matches!(mode, CliMode::Fly) {
                                new_cam_pose =
                                    Some(active_sim.scene.camera(1.).unwrap_or_else(|| {
                                        let (eye, target) = chase_camera_pose(
                                            &active_sim.session,
                                            active_sim.cam_mode,
                                        );
                                        Transform::from_translation(eye).looking_at(target, Vec3::Y)
                                    }));
                            }
                        }
                        if let Some(pose) = new_cam_pose {
                            let mut q = world.query_filtered::<&mut Transform, With<Camera3d>>();
                            for mut tf in q.iter_mut(world) {
                                *tf = pose;
                            }
                        }
                        if let Some(active_sim) = world.get_resource::<ActiveSim>() {
                            let snap = active_sim.session.hud_snapshot();
                            let beacon_dist = mission_beacon_dist_m(&active_sim.session);
                            let cam_mode = active_sim.cam_mode;
                            let scene = active_sim.scene.playing();
                            if let Some(mut hud) = world.get_resource_mut::<HudState>() {
                                hud.snapshot = snap;
                                hud.cam_mode = cam_mode;
                                hud.scene = scene;
                                hud.visible = !scene;
                                hud.mission_beacon_dist_m = beacon_dist;
                            }
                        }
                    }

                    set_clock(&mut sub_apps, substeps as f32 * FIXED_DT);
                    for _ in 0..settle_ticks {
                        pump(&mut sub_apps);
                        set_clock(&mut sub_apps, 0.0);
                    }
                    let frame_path = dir.join(format!("frame_{frame_idx:05}.png"));
                    capture_one(&mut sub_apps, frame_path)?;
                    if frame_idx == 0 || (frame_idx + 1) % 15 == 0 || frame_idx + 1 == frames {
                        println!("  recorded frame {}/{frames}", frame_idx + 1);
                    }
                }
                Ok(())
            }
        }
    }

    pub fn run() -> Result<(), String> {
        let cli = Cli::parse();
        let hw_pt = cli.pathtracer;
        let hw_rt = cli.ray_tracing || hw_pt;
        #[cfg(not(feature = "raytracing"))]
        if hw_rt {
            return Err(
                "Hardware ray tracing requires building with `--features raytracing` (e.g. `cargo run --release --features raytracing -- --ray-tracing`).".to_string(),
            );
        }

        let interactive = cli.screenshot.is_none() && cli.record_dir.is_none() && !cli.no_picker;
        let (base, resolved_game_dir) = match open_base_vfs(&cli) {
            Ok(v) => v,
            Err(err) => {
                if interactive {
                    i82_client::native_dialog::with_runtime(|| {
                        rfd::MessageDialog::new()
                            .set_title("Open82 - Unable to Start")
                            .set_level(rfd::MessageLevel::Error)
                            .set_description(&err)
                            .set_buttons(rfd::MessageButtons::Ok)
                            .show()
                    });
                }
                return Err(err);
            }
        };
        let addons = load_addon_overlay(&cli.addon)?;
        let vfs = build_layered_vfs(base, addons);

        let initial_camera_mode = match cli.mode {
            CliMode::Drive | CliMode::Ped => CameraMode::Chase,
            CliMode::Hood => CameraMode::Hood,
            CliMode::Interior => CameraMode::Interior,
            CliMode::Fly => CameraMode::FreeCam,
        };

        let initial_keybindings = resolved_game_dir
            .as_ref()
            .and_then(|dir| KeyBindings::load_from_file(&dir.join("bindings_open82.json")))
            .unwrap_or_default();

        let explicit_arena_flag = std::env::args().any(|a| {
            a == "--level"
                || a.starts_with("--level=")
                || a == "--vehicle"
                || a.starts_with("--vehicle=")
                || a == "--screenshot"
                || a.starts_with("--screenshot=")
                || a == "--record-dir"
                || a.starts_with("--record-dir=")
        });
        let start_in_menu = cli.menu || !explicit_arena_flag;

        let photoreal = cli.photoreal_graphics;
        let enhanced = cli.enhanced_graphics || cli.ultra_graphics || hw_rt || photoreal;
        let launch = ClientLaunchConfig {
            level: cli.level,
            vehicle_showcase: cli.vehicle,
            camera_override: cli.cam,
            look_at: cli.look_at,
            initial_camera_mode,
            initial_game_mode: cli.game_mode,
            initial_keybindings,
            bots_enabled: !cli.no_bots,
            render_config: I82RenderConfig {
                // The Classic 1999 preset is what the menu shows without an enhanced flag.
                authentic_1999_fog: cli.authentic_fog || !enhanced,
                long_view: cli.long_view,
                show_markers: cli.markers,
                spawn_static_vehicles: false,
                texture_upscale_2x: enhanced,
                anisotropic_filtering: enhanced,
                enhanced_lighting: enhanced,
                raytraced_bake: enhanced,
                mesh_subdivision: enhanced,
                ultra_post_fx: cli.ultra_graphics && !hw_rt,
                hardware_raytracing: hw_rt,
                pathtracer: hw_pt,
                realism: cli.realism.unwrap_or(if photoreal {
                    RealismOptions::photoreal()
                } else {
                    RealismOptions::default()
                }),
                ..default()
            },
            window_size: cli.size,
            start_in_menu,
            debug_overlay: cli.debug_overlay,
            resolved_game_dir,
        };

        let offscreen = if let Some(dir) = cli.record_dir {
            Some(OffscreenTarget::Sequence {
                dir,
                frames: cli.record_frames,
                fps: cli.record_fps,
                orbit: cli.record_orbit,
            })
        } else {
            cli.screenshot.map(OffscreenTarget::Single)
        };

        if let Some(output) = offscreen {
            render_offscreen_output(
                vfs,
                launch,
                output,
                cli.mode,
                cli.sim_steps,
                cli.fire,
                cli.no2,
                cli.destroy_target,
                cli.smash_window,
                cli.headlights,
                cli.scoreboard,
                cli.player_vdf,
                cli.spp,
            )
        } else {
            run_interactive_app(vfs, launch);
            Ok(())
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    if let Err(err) = native::run() {
        eprintln!("error: {err}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(target_arch = "wasm32")]
fn main() {}
