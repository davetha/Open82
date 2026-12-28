#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    use bevy::asset::RenderAssetUsages;
    use bevy::camera::RenderTarget;
    use bevy::core_pipeline::tonemapping::Tonemapping;
    use bevy::prelude::*;
    use bevy::render::RenderPlugin;
    use bevy::render::render_resource::TextureFormat;
    use bevy::render::renderer::RenderDevice;
    use bevy::render::view::screenshot::{Screenshot, save_to_disk};
    use bevy::window::ExitCondition;
    use bevy::winit::WinitPlugin;
    use clap::{Parser, ValueEnum};
    use i82_client::{
        ActiveVfs, CameraOverride, ClientLaunchConfig, LaunchConfigRes, VfxAssets,
        animate_pedestrian_rig_system, build_layered_vfs, chase_camera_pose,
        compute_camera_transform, run_interactive_app, spawn_playable_arena,
        spawn_vehicle_showcase, step_flying_debris_system, step_vfx_and_extras_system,
        sync_breakable_props_system, sync_cockpit_lamps_system, sync_race_checkpoints_system,
        sync_sim_visuals_system, sync_sky_to_camera,
    };
    use i82_render::I82RenderConfig;
    use i82_sim::modes::GameMode;
    use i82_sim::{CameraMode, FIXED_DT, PlayerCommand};
    use i82_ui::{DrivingHudPlugin, HudState};
    use i82_vfs::{HttpRangeProvider, LocalDirProvider, MemoryOverlayProvider, VfsProvider};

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

        #[arg(long, default_value = "ctt")]
        game_mode: String,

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

        #[arg(long)]
        enhanced_graphics: bool,

        #[arg(long)]
        markers: bool,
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

    fn open_base_vfs(cli: &Cli) -> Result<Arc<dyn VfsProvider>, String> {
        if let Some(url) = &cli.assets_url {
            let http = HttpRangeProvider::connect_server_index(url)
                .map_err(|e| format!("failed to connect to hosted assets {url}: {e}"))?;
            return Ok(Arc::new(http));
        }

        let dir = cli
            .game_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from(".game-data/i82"));
        let local = LocalDirProvider::open(&dir)
            .map_err(|e| format!("failed to open extracted game dir {}: {e}", dir.display()))?;
        Ok(Arc::new(local))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_offscreen_screenshot(
        vfs: ActiveVfs,
        launch: ClientLaunchConfig,
        out_path: PathBuf,
        mode: CliMode,
        sim_steps: u32,
        fire: bool,
        use_no2: bool,
        destroy_target: bool,
        smash_window: bool,
        headlights: bool,
        show_scoreboard: bool,
        player_vdf: Option<String>,
    ) -> Result<(), String> {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("failed to create {}: {e}", parent.display()))?;
        }

        let (width, height) = launch.window_size;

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
        .add_plugins(DrivingHudPlugin)
        .insert_resource(vfs)
        .insert_resource(LaunchConfigRes(launch.clone()))
        .insert_resource(launch.render_config.clone())
        .add_systems(
            Update,
            (
                sync_sim_visuals_system,
                sync_cockpit_lamps_system.after(sync_sim_visuals_system),
                sync_race_checkpoints_system,
                animate_pedestrian_rig_system,
                sync_breakable_props_system,
                step_flying_debris_system.after(sync_breakable_props_system),
                step_vfx_and_extras_system.after(sync_sim_visuals_system),
                sync_sky_to_camera,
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
                world.insert_resource(HudState {
                    snapshot: snap,
                    cam_mode: active_sim.cam_mode,
                    look_yaw_offset: active_sim.look_yaw_offset,
                    fog_1999: render_cfg.authentic_1999_fog,
                    muted: false,
                    visible: !matches!(mode, CliMode::Fly) || launch_cfg.camera_override.is_none(),
                    show_scoreboard: active_sim.show_scoreboard,
                    show_wireframe_map: active_sim.show_wireframe_map,
                    mp_status: active_sim.mp_status.clone(),
                    target_screen_norm: None,
                    target_offscreen_dir: None,
                    target_internal_frac: 1.0,
                    target_armor_frac: 1.0,
                });
                world.insert_resource(active_sim);
            }

            println!(
                "Rendering '{}' ({}) -> {} ({width}x{height}): chunks={} tris={} objs={} cars={} ctf_bases={}",
                summary.level_name,
                summary.description,
                out_path.display(),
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
                (75.0_f32.to_radians(), 0.05)
            } else {
                (65.0_f32.to_radians(), 0.2)
            };
            let mut cam = world.spawn((
                Camera3d::default(),
                IsDefaultUiCamera,
                Tonemapping::AcesFitted,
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

        pump(&mut sub_apps);
        pump(&mut sub_apps);
        pump(&mut sub_apps);

        if out_path.is_file() {
            let _ = std::fs::remove_file(&out_path);
        }
        let out_check = out_path.clone();
        sub_apps
            .main
            .world_mut()
            .spawn(Screenshot::image(target_handle))
            .observe(save_to_disk(out_path));

        for _ in 0..24 {
            pump(&mut sub_apps);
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
    }

    pub fn run() -> Result<(), String> {
        let cli = Cli::parse();
        let base = open_base_vfs(&cli)?;
        let addons = load_addon_overlay(&cli.addon)?;
        let vfs = build_layered_vfs(base, addons);

        let initial_camera_mode = match cli.mode {
            CliMode::Drive | CliMode::Ped => CameraMode::Chase,
            CliMode::Hood => CameraMode::Hood,
            CliMode::Interior => CameraMode::Interior,
            CliMode::Fly => CameraMode::FreeCam,
        };

        let launch = ClientLaunchConfig {
            level: cli.level,
            vehicle_showcase: cli.vehicle,
            camera_override: cli.cam,
            look_at: cli.look_at,
            initial_camera_mode,
            initial_game_mode: GameMode::from_str_lossy(&cli.game_mode),
            bots_enabled: !cli.no_bots,
            render_config: I82RenderConfig {
                authentic_1999_fog: cli.authentic_fog,
                show_markers: cli.markers,
                spawn_static_vehicles: false,
                texture_upscale_2x: cli.enhanced_graphics,
                anisotropic_filtering: cli.enhanced_graphics,
                enhanced_lighting: cli.enhanced_graphics,
                ..default()
            },
            window_size: cli.size,
        };

        if let Some(out_path) = cli.screenshot {
            render_offscreen_screenshot(
                vfs,
                launch,
                out_path,
                cli.mode,
                cli.sim_steps,
                cli.fire,
                cli.no2,
                cli.destroy_target,
                cli.smash_window,
                cli.headlights,
                cli.scoreboard,
                cli.player_vdf,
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
