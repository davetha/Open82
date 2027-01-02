pub mod art;
pub mod drag;
pub mod garage;
pub mod moment;
pub mod net;
pub mod own_cars;
pub mod paint;
pub mod save;
pub mod saved_games;
pub mod standings;
pub mod state;
pub mod trip;
pub mod ui;

use bevy::app::AppExit;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use i82_audio::I82AudioBank;
use i82_render::I82RenderConfig;
use i82_render::realism::RealismOptions;
use i82_sim::catalog::{build_garage_catalog, scan_arenas, scan_unreferenced_audio_clips};
use i82_sim::modes::GameMode;
use i82_ui::{HudDisplayOptions, HudState, LensFlareOverlayState};

use crate::pad_map::{JOBS, PadMap, button_name};
use crate::shell::art::ShellArtCache;
use crate::shell::garage::{PartDrop, grid_for_vehicle, weapons_with_lost};
use crate::shell::net::{LobbyPeerInfo, NetEvent, ShellNetClient, default_server_base_url};
use crate::shell::state::{
    ALL_GAME_MODES, ArenaResultRow, DropdownId, GraphicsPreset, HOST_BUDGETS, HOST_POTATO_TIMES,
    HOST_TIMES, KEYBIND_LABELS, LOST_AUDIO_PER_PAGE, LOST_WEATHERS, LaunchSpec, MatchResultSummary,
    ONLINE_GAME_MODES, SCORE_LIMITS, ShellCatalogRes, ShellPersistedSettings, ShellScreen,
    ShellState, TextFieldId, TripSlotUse, WEIGHT_CLASS_LIMITS, is_lost_rule, lost_weather_index,
    next_campaign_mission, set_keybind, trip_place_after,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::shell::ui::PickedFor;
use crate::shell::ui::{
    CreditsLine, PadMenu, PendingShellActions, ShellAction, ShellScroll, credits_pages,
    rebuild_shell_ui_system, shell_pointer_hit_test_system, shell_scroll_system, spawn_shell_root,
};
use crate::{
    ActiveSim, ActiveVfs, KeyBindings, LaunchConfigRes, PendingSceneReload, RearViewMirrorEnabled,
};

pub struct DynaDyneShellPlugin;

/// Marker component for the 164-second retail `credits.wav` playback entity so it stops
/// cleanly on leaving Credits and never stacks across repeated visits (P3-3).
#[derive(Component)]
pub struct CreditsAudioMarker;

impl Plugin for DynaDyneShellPlugin {
    fn build(&self, app: &mut App) {
        let base_url = default_server_base_url();
        app.init_resource::<ShellCatalogRes>()
            .init_resource::<PendingShellActions>()
            .insert_resource(I82AudioBank::new())
            .insert_resource(ShellArtCache::new(base_url.clone()))
            .insert_resource(ShellNetClient::new(base_url))
            .init_resource::<ShellScroll>()
            .init_resource::<PadMenu>()
            .init_resource::<drag::GarageDrag>()
            .add_systems(Startup, setup_shell_system)
            .add_systems(
                PostUpdate,
                shell_scroll_system.before(bevy::ui::UiSystems::Layout),
            )
            .add_systems(
                Update,
                (
                    shell_net_and_art_poll_system,
                    shell_input_system,
                    (shell_pointer_hit_test_system, ui::pad_frame_system).chain(),
                    drag::garage_drag_system,
                    lost_keys_system,
                    shell_button_system,
                    sync_credits_audio_system,
                    turn_credits_system,
                    rebuild_shell_ui_system,
                )
                    .chain(),
            );
    }
}

/// The tune of the credits and its length. 0x1000ebc3: after the last mission of the trip they
/// open with the newscast instead (`engagesound` of the credits box).
fn credits_tune(ending: bool) -> (&'static str, f32) {
    if ending {
        ("end.wav", 223.3)
    } else {
        ("credits.wav", 164.5)
    }
}

/// The page of the credits after `secs`, and how bright it is. 0x10005d10: every page fades in
/// and out in even steps. Its clock counted redraws, so the tune sets the pace here.
fn credits_at(secs: f32, tune: f32, pages: usize) -> (usize, f32) {
    let last = pages.max(1) as f32 - 0.5;
    let turn = (secs / tune * pages as f32).min(last);
    (turn as usize, 1.0 - (turn.fract() * 2.0 - 1.0).abs())
}

fn turn_credits_system(
    time: Res<Time>,
    mut shell: Option<ResMut<ShellState>>,
    catalog: Res<ShellCatalogRes>,
    mut texts: Query<&mut TextColor, With<CreditsLine>>,
    mut secs: Local<f32>,
) {
    let Some(shell) = shell.as_mut() else { return };
    if !shell.open || shell.screen != ShellScreen::Credits {
        if *secs > 0.0 {
            *secs = 0.0;
            shell.credits_page = 0;
            shell.credits_by_hand = false;
            shell.trip_ending = false;
        }
        return;
    }
    *secs += time.delta_secs().min(0.1);
    let mut bright = 1.0;
    if !shell.credits_by_hand {
        let pages = credits_pages(shell, &catalog.garage.credits_lines).len();
        let page;
        (page, bright) = credits_at(*secs, credits_tune(shell.trip_ending).1, pages);
        if page != shell.credits_page {
            shell.credits_page = page;
            shell.dirty = true;
        }
    }
    for mut color in &mut texts {
        color.0.set_alpha(bright);
    }
}

/// Manages single-instance `credits.wav` playback on both native desktop and WebAssembly:
/// starts once when entering Credits, tracks live mute/volume changes, and stops immediately
/// upon navigating away or closing the shell (P3-3).
#[allow(clippy::too_many_arguments)]
fn sync_credits_audio_system(
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables, unused_mut))] mut commands: Commands,
    shell: Option<Res<ShellState>>,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables, unused_mut))] mut audio_bank: Option<
        ResMut<I82AudioBank>,
    >,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables, unused_mut))]
    mut audio_assets: Option<ResMut<Assets<AudioSource>>>,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] vfs: Res<ActiveVfs>,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables, unused_mut))]
    mut credits_sinks: Query<(Entity, Option<&mut AudioSink>), With<CreditsAudioMarker>>,
    mut was_on_credits: Local<bool>,
) {
    let on_credits = shell
        .as_deref()
        .is_some_and(|s| s.open && s.screen == ShellScreen::Credits);
    if on_credits && !*was_on_credits {
        *was_on_credits = true;
        let (tune, _) = credits_tune(shell.as_deref().is_some_and(|s| s.trip_ending));
        #[cfg(target_arch = "wasm32")]
        {
            crate::wasm_push_audio_event(tune, 0.65);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            for (entity, _) in credits_sinks.iter() {
                commands.entity(entity).despawn();
            }
            if let (Some(bank), Some(assets)) =
                (audio_bank.as_deref_mut(), audio_assets.as_deref_mut())
                && let Some(handle) = bank.load_or_get(tune, vfs.provider.as_ref(), assets)
            {
                let vol = if bank.muted {
                    0.0
                } else {
                    (bank.music_volume * 1.4).clamp(0.0, 1.0)
                };
                let mut settings = PlaybackSettings::DESPAWN;
                settings.volume = bevy::audio::Volume::Linear(vol);
                commands.spawn((AudioPlayer::new(handle), settings, CreditsAudioMarker));
            }
        }
    } else if !on_credits && *was_on_credits {
        *was_on_credits = false;
        #[cfg(target_arch = "wasm32")]
        {
            crate::wasm_push_stop_credits_event();
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            for (entity, _) in credits_sinks.iter() {
                commands.entity(entity).despawn();
            }
        }
    } else if on_credits {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(bank) = audio_bank.as_deref() {
            let vol = if bank.muted {
                0.0
            } else {
                (bank.music_volume * 1.4).clamp(0.0, 1.0)
            };
            for (_, sink_opt) in credits_sinks.iter_mut() {
                if let Some(mut sink) = sink_opt {
                    sink.set_volume(bevy::audio::Volume::Linear(vol));
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn setup_shell_system(
    mut commands: Commands,
    vfs: Res<ActiveVfs>,
    launch: Option<Res<LaunchConfigRes>>,
    mut images: ResMut<Assets<Image>>,
    mut art: ResMut<ShellArtCache>,
    mut catalog: ResMut<ShellCatalogRes>,
    mut net: ResMut<ShellNetClient>,
    mut render_cfg: ResMut<I82RenderConfig>,
    mut hud_opts: Option<ResMut<HudDisplayOptions>>,
    mut mirror: Option<ResMut<RearViewMirrorEnabled>>,
    mut lens_flare: Option<ResMut<LensFlareOverlayState>>,
    mut audio_bank: Option<ResMut<I82AudioBank>>,
    existing_state: Option<Res<ShellState>>,
) {
    let (start_in_menu, initial_level, initial_mode, game_dir, keybindings) =
        if let Some(l) = launch.as_deref() {
            (
                l.0.start_in_menu,
                l.0.level.clone(),
                l.0.initial_game_mode,
                l.0.resolved_game_dir.clone(),
                l.0.initial_keybindings.clone(),
            )
        } else {
            (
                true,
                "m10".to_string(),
                GameMode::KillFest,
                None,
                KeyBindings::default(),
            )
        };

    let gd_ref = game_dir.as_deref();
    let local_garage = build_garage_catalog(vfs.provider.as_ref(), gd_ref);
    let local_arenas = scan_arenas(vfs.provider.as_ref());
    let local_clips = scan_unreferenced_audio_clips(vfs.provider.as_ref());
    if !local_garage.vehicles.is_empty() || !local_arenas.is_empty() {
        catalog.garage = local_garage;
        catalog.arenas = local_arenas;
        catalog.lost_audio_clips = local_clips;
        catalog.loaded = true;
    } else {
        net.fetch_remote_catalog();
    }

    #[cfg(target_arch = "wasm32")]
    {
        catalog.own_paints = paint::restore(&vfs.overlay);
    }
    art.preload_core(vfs.provider.as_ref(), &mut images);
    let bg_img = art
        .ensure("smannbg.rim", vfs.provider.as_ref(), &mut images)
        .unwrap_or_default();

    let mut state = existing_state.map(|s| s.clone()).unwrap_or_else(|| {
        ShellState::new(
            start_in_menu,
            initial_level,
            initial_mode,
            game_dir,
            keybindings,
        )
    });

    // The original looked for this file to hand out endless trip money (shell 0x1001bdc0).
    if let Some(dir) = &state.game_dir {
        state.credit_file = dir.join("zz_creditline.cfg").exists();
    }
    let mut has_explicit_variant = false;
    if let Some(saved) = ShellPersistedSettings::load(state.game_dir.as_ref()) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(url) = saved.server_base_url.as_deref()
            && !url.trim().is_empty()
        {
            net.server_base_url = url.trim().to_string();
        }
        apply_saved_graphics(&saved, &mut render_cfg);
        if let Some(ho) = hud_opts.as_deref_mut() {
            ho.show_helper_banners = saved.show_helper_banners;
        }
        if let Some(m) = mirror.as_deref_mut() {
            m.0 = saved.mirror_enabled;
        }
        if let Some(lf) = lens_flare.as_deref_mut() {
            lf.enabled = saved.lens_flares;
        }
        if let Some(bank) = audio_bank.as_deref_mut() {
            bank.sfx_volume = saved.sfx_volume.clamp(0.0, 1.0);
            bank.speech_volume = (saved.speech_volume.unwrap_or(saved.sfx_volume)).clamp(0.0, 1.0);
            bank.music_volume = saved.music_volume.clamp(0.0, 1.0);
            bank.muted = saved.muted;
            bank.lost_features_audio = saved.lost_features;
        }
        state.profanity_vo = saved.profanity_vo;
        state.subtitles_enabled = saved.subtitles_enabled;
        state.bot_thoughts = saved.bot_thoughts;
        state.night_shine = saved.night_shine;
        state.credit_line = saved.credit_line;
        state.bail_out_dive = saved.bail_out_dive;
        state.chase_distance = saved.chase_distance.clamp(0.6, 4.0);
        state.particle_detail = saved.particle_detail.clamp(0.25, 1.0);
        if let Some(lobby) = saved.lobby.clone() {
            lobby.restore(&mut state);
        }
        has_explicit_variant = restore_player(&mut state, saved);
    }

    if !catalog.garage.vehicles.is_empty() && state.garage.placements.is_empty() {
        restore_or_default_vehicle(&mut state, &catalog, has_explicit_variant);
    }

    let start_open = state.open;
    commands.insert_resource(state);
    spawn_shell_root(&mut commands, start_open, bg_img);
}

/// Also called before the first arena is built, so `--level` starts with the saved look.
pub(crate) fn apply_saved_graphics(saved: &ShellPersistedSettings, cfg: &mut I82RenderConfig) {
    // Only command-line graphics flags can have changed this before the menu exists, and
    // they win over the saved choice.
    if GraphicsPreset::from_config(cfg) == GraphicsPreset::Classic1999 && cfg.realism.bits() == 0 {
        saved.graphics_preset_enum().apply(cfg);
        cfg.realism = i82_render::RealismOptions::from_bits(saved.realism_bits);
        cfg.authentic_1999_fog = saved.fog_1999;
    }
    cfg.long_view |= saved.long_view;
    cfg.car_shine = saved.car_shine;
    cfg.water_reflections = saved.water_reflections;
}

/// Campaign, car, name and controls. Returns whether a car variant was saved.
fn restore_player(state: &mut ShellState, saved: ShellPersistedSettings) -> bool {
    if !saved.player_name.trim().is_empty() {
        state.player_name = saved.player_name;
    }
    if let Some(keys) = saved.keybindings_json.as_deref() {
        state.keybindings.apply_json(keys);
    }
    state.pad_map = PadMap::from_saved(&saved.pad_map);
    state.mouse_steering = saved.mouse_steering;
    state.lost_features = saved.lost_features;
    state.completed_missions = saved.completed_missions;
    state.last_trip_mission = saved.last_trip_mission;
    state.trip_skill = saved.trip_skill.unwrap_or(1).min(2);
    state.trip_cash = saved.trip_cash;
    state.trip_car = saved.trip_car;
    state.trip_checkpoints = saved.trip_checkpoints;
    for (own, slot) in state.trip_save_slots.iter_mut().zip(saved.trip_save_slots) {
        *own = slot;
    }
    state.garage.paint = saved.paint;
    state.saved_custom_vdf = saved.custom_vdf;
    state.own_cars = saved.own_cars;
    state.saved_games = saved.saved_games;
    state.standings = saved.standings;
    let Some(vdf) = saved.vehicle_vdf.filter(|v| !v.is_empty()) else {
        return false;
    };
    state.garage.vehicle_vdf = vdf;
    if let Some(variant) = saved.variant_idx {
        state.garage.variant_idx = variant;
    }
    saved.variant_idx.is_some()
}

/// Replaces the player's progress on this device with a save file's.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn import_save(
    shell: &mut ShellState,
    catalog: &ShellCatalogRes,
    sim: Option<&mut ActiveSim>,
    text: &str,
) -> Result<(), String> {
    let file = save::parse(text)?;
    let mut own = ShellPersistedSettings::load(shell.game_dir.as_ref()).unwrap_or_default();
    save::merge(&mut own, file);
    own.save(shell.game_dir.as_ref())?;
    shell.trip_save_slots = std::array::from_fn(|_| None);
    shell.keybindings = KeyBindings::default();
    let explicit_variant = restore_player(shell, own);
    if !catalog.garage.vehicles.is_empty() {
        restore_or_default_vehicle(shell, catalog, explicit_variant);
    }
    if let Some(sim) = sim {
        sim.keybindings = shell.keybindings.clone();
    }
    shell.status_message = Some("Save file imported.".into());
    shell.dirty = true;
    Ok(())
}

fn restore_or_default_vehicle(
    state: &mut ShellState,
    catalog: &ShellCatalogRes,
    has_explicit_variant: bool,
) {
    let vehicles = state.available_vehicles(catalog);
    if let Some((i, car)) = vehicles
        .iter()
        .enumerate()
        .find(|(_, v)| v.vdf.eq_ignore_ascii_case(&state.garage.vehicle_vdf))
    {
        state.ia_vehicle_idx = i;
        let saved_var = state.garage.variant_idx;
        let saved_paint = state.garage.paint.clone();
        state
            .garage
            .load_vehicle(car, &catalog.garage, state.lost_features);
        // Loading the default again would take its starter kit off.
        if has_explicit_variant
            && saved_var < state.variant_count(car)
            && saved_var != state.garage.variant_idx
            && let Err(e) = state.load_garage_variant(car, saved_var, catalog)
        {
            state.status_message = Some(format!("Your own car was not loaded: {e}"));
        }
        if saved_paint.is_some() {
            state.garage.paint = saved_paint;
        }
        if let Some(build) = state.saved_custom_vdf.take() {
            let mut garage = state.garage.clone();
            match garage.load_from_vdf_text(
                &build,
                std::slice::from_ref(car),
                &catalog.garage,
                state.lost_features,
            ) {
                Ok(_) => {
                    garage.variant_idx = state.garage.variant_idx;
                    state.garage = garage;
                }
                Err(e) => {
                    state.status_message = Some(format!("Your custom car was not loaded: {e}"))
                }
            }
        }
    } else {
        state.select_default_vehicle(catalog);
    }
}

#[allow(clippy::too_many_arguments)]
fn persist_shell_settings(
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
    render_cfg: &I82RenderConfig,
    hud_opts: Option<&HudDisplayOptions>,
    mirror: Option<&RearViewMirrorEnabled>,
    lens_flare: Option<&LensFlareOverlayState>,
    audio_bank: Option<&I82AudioBank>,
) -> Result<(), String> {
    // The trip garage borrows the editor; the free car is what these settings keep.
    let garage = shell
        .trip_garage
        .as_ref()
        .map_or(&shell.garage, |t| &t.free);
    let settings = ShellPersistedSettings {
        player_name: shell.player_name.clone(),
        server_base_url: Some(net.server_base_url.clone()),
        graphics_preset: ShellPersistedSettings::preset_to_u8(GraphicsPreset::from_config(
            render_cfg,
        )),
        realism_bits: render_cfg.realism.bits(),
        fog_1999: render_cfg.authentic_1999_fog,
        long_view: render_cfg.long_view,
        car_shine: render_cfg.car_shine,
        water_reflections: render_cfg.water_reflections,
        lens_flares: lens_flare.is_none_or(|l| l.enabled),
        mirror_enabled: mirror.is_some_and(|m| m.0),
        show_helper_banners: hud_opts.is_some_and(|h| h.show_helper_banners),
        sfx_volume: audio_bank.map_or(0.65, |b| b.sfx_volume),
        speech_volume: audio_bank.map(|b| b.speech_volume),
        music_volume: audio_bank.map_or(0.30, |b| b.music_volume),
        muted: audio_bank.is_some_and(|b| b.muted),
        lost_features: shell.lost_features,
        profanity_vo: shell.profanity_vo,
        subtitles_enabled: shell.subtitles_enabled,
        bot_thoughts: shell.bot_thoughts,
        night_shine: shell.night_shine,
        credit_line: shell.credit_line,
        pad_map: shell.pad_map.buttons().to_vec(),
        bail_out_dive: shell.bail_out_dive,
        mouse_steering: shell.mouse_steering,
        chase_distance: shell.chase_distance,
        particle_detail: shell.particle_detail,
        vehicle_vdf: Some(garage.vehicle_vdf.clone()).filter(|v| !v.is_empty()),
        variant_idx: Some(garage.variant_idx),
        paint: garage.paint.clone(),
        keybindings_json: Some(shell.keybindings.to_json()),
        completed_missions: shell.completed_missions.clone(),
        last_trip_mission: shell.last_trip_mission.clone(),
        trip_skill: Some(shell.trip_skill),
        trip_save_slots: shell.trip_save_slots.to_vec(),
        trip_cash: shell.trip_cash,
        trip_car: shell.trip_car.clone(),
        trip_checkpoints: shell.trip_checkpoints.clone(),
        lobby: Some(state::LobbyChoices::of(shell)),
        custom_vdf: if let Some(trip) = &shell.trip_garage {
            trip.free_text.clone()
        } else if catalog.loaded {
            (shell.garage.dirty_custom_vdf).then(|| shell.current_loadout(catalog).1)
        } else {
            shell.saved_custom_vdf.clone()
        },
        own_cars: shell.own_cars.clone(),
        saved_games: shell.saved_games.clone(),
        standings: shell.standings.clone(),
    };
    settings.save(shell.game_dir.as_ref())
}

fn cycle_mp_chat_channel(shell: &mut ShellState, net: &ShellNetClient) {
    let others: Vec<_> = net
        .peers
        .iter()
        .filter(|p| Some(p.peer_id) != net.local_peer_id)
        .collect();
    if shell.mp_chat_channel == 2 && !others.is_empty() {
        if shell.mp_whisper_peer_idx + 1 < others.len() {
            shell.mp_whisper_peer_idx += 1;
        } else {
            shell.mp_chat_channel = 0;
            shell.mp_whisper_peer_idx = 0;
        }
    } else {
        shell.mp_chat_channel = (shell.mp_chat_channel + 1) % 3;
        if shell.mp_chat_channel == 2 && others.is_empty() {
            shell.mp_chat_channel = 0;
        }
        shell.mp_whisper_peer_idx = 0;
    }
}

fn send_mp_chat_message(shell: &mut ShellState, net: &ShellNetClient) {
    if shell.chat_input.trim().is_empty() {
        return;
    }
    let txt = std::mem::take(&mut shell.chat_input);
    let pkt = match shell.mp_chat_channel {
        1 => serde_json::json!({
            "type": "chat",
            "text": txt,
            "channel": "team",
        }),
        2 => {
            let others: Vec<_> = net
                .peers
                .iter()
                .filter(|p| Some(p.peer_id) != net.local_peer_id)
                .collect();
            let target = others
                .get(shell.mp_whisper_peer_idx % others.len().max(1))
                .map(|p| (p.peer_id, p.name.clone()));
            serde_json::json!({
                "type": "chat",
                "text": txt,
                "channel": "whisper",
                "target_peer_id": target.as_ref().map(|t| t.0),
                "target_name": target.as_ref().map(|t| t.1.as_str()),
            })
        }
        _ => serde_json::json!({
            "type": "chat",
            "text": txt,
            "channel": "all",
        }),
    };
    net.send_ws_json(pkt.to_string());
}

#[allow(clippy::too_many_arguments)]
fn shell_input_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut kb_events: MessageReader<KeyboardInput>,
    mut shell: Option<ResMut<ShellState>>,
    mut net: ResMut<ShellNetClient>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    mut hud_state: Option<ResMut<HudState>>,
) {
    let Some(shell) = shell.as_deref_mut() else {
        return;
    };

    if let Some(bind_id) = shell.rebinding_key {
        for ev in kb_events.read() {
            if ev.state != ButtonState::Pressed {
                continue;
            }
            if ev.key_code == KeyCode::Escape {
                shell.rebinding_key = None;
                shell.dirty = true;
                break;
            }
            if crate::keycode_to_name(ev.key_code).is_none() {
                shell.status_message = Some("That key cannot be used.".to_string());
                shell.dirty = true;
                continue;
            }
            let swapped = set_keybind(&mut shell.keybindings, bind_id, ev.key_code);
            if let Some(sim) = active_sim.as_deref_mut() {
                sim.keybindings = shell.keybindings.clone();
            }
            let unsaved = store_keybindings(shell);
            let bind_label = KEYBIND_LABELS
                .iter()
                .find(|&&(id, _)| id == bind_id)
                .map(|&(_, lbl)| lbl)
                .unwrap_or(bind_id);
            shell.status_message = Some(if let Some(problem) = unsaved {
                problem
            } else if let Some(other) = swapped {
                let key = crate::key_label(ev.key_code);
                format!("Bound {bind_label} to {key} (swapped with {other})")
            } else {
                format!("Bound {bind_label} to {}", crate::key_label(ev.key_code))
            });
            shell.rebinding_key = None;
            shell.dirty = true;
            break;
        }
        return;
    }

    if shell.open && shell.focused_field.is_some() {
        for ev in kb_events.read() {
            if ev.state != ButtonState::Pressed {
                continue;
            }
            match &ev.logical_key {
                Key::Escape => {
                    shell.focused_field = None;
                    shell.dirty = true;
                }
                Key::Enter => {
                    let field = shell.focused_field.take();
                    if field == Some(TextFieldId::ChatInput) && !shell.chat_input.trim().is_empty()
                    {
                        send_mp_chat_message(shell, &net);
                    } else if field == Some(TextFieldId::CheatCode)
                        && !shell.cheat_input.trim().is_empty()
                    {
                        let code = std::mem::take(&mut shell.cheat_input)
                            .trim()
                            .to_ascii_uppercase();
                        if let Some(sim) = active_sim.as_deref_mut() {
                            let res = crate::type_cheat(&mut sim.session, &code);
                            shell.status_message = Some(res);
                        } else {
                            shell.status_message =
                                Some(format!("Launch a mission first to apply [{code}]"));
                        }
                    }
                    shell.dirty = true;
                }
                Key::Tab => {
                    let screen_fields: &[TextFieldId] = match shell.screen {
                        ShellScreen::Multiplayer => &[
                            TextFieldId::PlayerName,
                            TextFieldId::ServerUrl,
                            TextFieldId::JoinPassword,
                            TextFieldId::ChatInput,
                        ],
                        ShellScreen::HostMp => &[
                            TextFieldId::HostRoomName,
                            TextFieldId::HostPassword,
                            TextFieldId::HostRoomDesc,
                        ],
                        ShellScreen::Options => &[TextFieldId::CheatCode],
                        ShellScreen::Garage => &[TextFieldId::CarName],
                        ShellScreen::InstantAction => &[TextFieldId::GameName],
                        _ => &[],
                    };
                    if let Some(cur) = shell.focused_field
                        && let Some(pos) = screen_fields.iter().position(|&f| f == cur)
                    {
                        shell.focused_field = Some(screen_fields[(pos + 1) % screen_fields.len()]);
                        shell.dirty = true;
                    }
                }
                Key::Backspace => {
                    if let Some(buf) = shell.focused_text_mut(&mut net.server_base_url) {
                        buf.pop();
                        shell.dirty = true;
                    }
                }
                Key::Space => {
                    let limit = shell.focused_text_limit();
                    if let Some(buf) = shell.focused_text_mut(&mut net.server_base_url)
                        && buf.chars().count() < limit
                    {
                        buf.push(' ');
                        shell.dirty = true;
                    }
                }
                Key::Character(ch) => {
                    let limit = shell.focused_text_limit();
                    if let Some(buf) = shell.focused_text_mut(&mut net.server_base_url) {
                        for c in ch.chars() {
                            if !c.is_control() && buf.chars().count() < limit {
                                buf.push(c);
                            }
                        }
                        shell.dirty = true;
                    }
                }
                _ => {}
            }
        }
        return;
    }

    if !shell.open && shell.ingame_chat_open {
        for ev in kb_events.read() {
            if ev.state != ButtonState::Pressed {
                continue;
            }
            match &ev.logical_key {
                Key::Escape => {
                    shell.ingame_chat_open = false;
                    shell.chat_input.clear();
                    shell.dirty = true;
                }
                Key::Tab => {
                    cycle_mp_chat_channel(shell, &net);
                    shell.dirty = true;
                }
                Key::Enter => {
                    send_mp_chat_message(shell, &net);
                    shell.ingame_chat_open = false;
                    shell.dirty = true;
                }
                Key::Backspace => {
                    shell.chat_input.pop();
                    shell.dirty = true;
                }
                Key::Space => {
                    if shell.chat_input.len() < 120 {
                        shell.chat_input.push(' ');
                        shell.dirty = true;
                    }
                }
                Key::Character(ch) => {
                    for c in ch.chars() {
                        if !c.is_control() && shell.chat_input.len() < 120 {
                            shell.chat_input.push(c);
                        }
                    }
                    shell.dirty = true;
                }
                _ => {}
            }
        }
        return;
    }

    let mut esc_pressed = false;
    // The original's readme has a stuck player type NUKEME in the Escape menu.
    let capture_live_cheats = (!shell.open || shell.has_launched_game)
        && !shell.ingame_chat_open
        && shell.loading_level.is_none();
    for ev in kb_events.read() {
        if ev.state != ButtonState::Pressed || ev.repeat {
            continue;
        }
        if ev.key_code == KeyCode::Escape {
            esc_pressed = true;
            shell.live_cheat_buf.clear();
            continue;
        }
        if capture_live_cheats
            && let Some(ch) = live_cheat_ascii_letter(&ev.logical_key, ev.key_code)
        {
            // 0x100f41b0 knows no time limit between two keys.
            shell.live_cheat_buf.push(ch);
            if shell.live_cheat_buf.len() > 16 {
                let keep_from = shell.live_cheat_buf.len() - 16;
                shell.live_cheat_buf.drain(..keep_from);
            }
            if let Some(code) = i82_sim::match_cheat_code_suffix(&shell.live_cheat_buf) {
                shell.live_cheat_buf.clear();
                if let Some(sim) = active_sim.as_deref_mut() {
                    let res = crate::type_cheat(&mut sim.session, code);
                    shell.status_message = Some(res);
                    shell.dirty = true;
                }
            }
        }
    }

    if !shell.open
        && shell.loading_level.is_none()
        && net.ws_connected
        && (keys.just_pressed(shell.keybindings.chat)
            || keys.just_pressed(shell.keybindings.team_chat))
    {
        shell.mp_chat_channel = u8::from(keys.just_pressed(shell.keybindings.team_chat));
        shell.ingame_chat_open = true;
        shell.chat_input.clear();
        shell.dirty = true;
        return;
    }

    if esc_pressed || keys.just_pressed(KeyCode::Escape) {
        shell.escape_or_skip(active_sim.as_deref_mut());
    }
    if let Some(hud) = hud_state.as_deref_mut() {
        let scene = active_sim.as_deref().is_some_and(|s| s.scene.playing());
        hud.visible = !shell.open && !scene;
        hud.scene = !shell.open && scene;
    }
}

fn live_cheat_ascii_letter(logical_key: &Key, key_code: KeyCode) -> Option<char> {
    if let Key::Character(ch) = logical_key {
        let mut chars = ch.chars();
        if let (Some(c), None) = (chars.next(), chars.next())
            && c.is_ascii_alphanumeric()
        {
            return Some(c.to_ascii_uppercase());
        }
    }
    match key_code {
        KeyCode::KeyA => Some('A'),
        KeyCode::KeyB => Some('B'),
        KeyCode::KeyC => Some('C'),
        KeyCode::KeyD => Some('D'),
        KeyCode::KeyE => Some('E'),
        KeyCode::KeyF => Some('F'),
        KeyCode::KeyG => Some('G'),
        KeyCode::KeyH => Some('H'),
        KeyCode::KeyI => Some('I'),
        KeyCode::KeyJ => Some('J'),
        KeyCode::KeyK => Some('K'),
        KeyCode::KeyL => Some('L'),
        KeyCode::KeyM => Some('M'),
        KeyCode::KeyN => Some('N'),
        KeyCode::KeyO => Some('O'),
        KeyCode::KeyP => Some('P'),
        KeyCode::KeyQ => Some('Q'),
        KeyCode::KeyR => Some('R'),
        KeyCode::KeyS => Some('S'),
        KeyCode::KeyT => Some('T'),
        KeyCode::KeyU => Some('U'),
        KeyCode::KeyV => Some('V'),
        KeyCode::KeyW => Some('W'),
        KeyCode::KeyX => Some('X'),
        KeyCode::KeyY => Some('Y'),
        KeyCode::KeyZ => Some('Z'),
        _ => None,
    }
}

const UNNAMED_PLAYER: &str = "This player has no name. Please give this player a name.";

fn leave_multiplayer(net: &mut ShellNetClient, active_sim: Option<&mut ActiveSim>) {
    net.disconnect_ws();
    if let Some(sim) = active_sim {
        sim.session.set_local_peer_id(None);
        sim.session.set_local_driver_name("You");
        sim.mp_status = "SOLO + BOTS".to_string();
    }
}

/// An option that changes the level's materials waits for the next load, so it never costs a
/// match. Returns a note saying so.
fn from_next_load(
    shell: &ShellState,
    net: &ShellNetClient,
    sim: Option<&ActiveSim>,
) -> &'static str {
    if !shell.has_launched_game {
        ""
    } else if net.ws_connected || sim.is_some_and(|s| s.session.mission_runtime.is_some()) {
        " (complete from the next level you load)"
    } else {
        " (complete after RESTART or from the next level)"
    }
}

fn queue_launch_spec(shell: &mut ShellState, pending: &mut PendingSceneReload, spec: LaunchSpec) {
    let clean = spec
        .level
        .trim()
        .trim_end_matches(".msa")
        .to_ascii_lowercase();
    shell.load_generation = shell.load_generation.wrapping_add(1);
    shell.active_level = clean.clone();
    shell.active_mode = spec.mode;
    shell.has_launched_game = true;
    shell.open = false;
    shell.loading_level = Some(clean.clone());
    shell.loading_progress = 0.08;
    shell.loading_error = None;
    shell.match_result = None;
    shell.prev_match_over = false;
    shell.focused_field = None;
    shell.dirty = true;

    pending.next_mode = Some(spec.mode);
    if spec.is_mission {
        let car = shell.trip_launch_car(&clean).cloned();
        pending.clear_vehicle_vdf = true;
        pending.next_vehicle_vdf = car.as_ref().map(|c| c.vdf.clone());
        pending.clear_custom_vdf = true;
        pending.next_custom_vdf = car.map(|c| c.text);
        pending.next_solo_bots = None;
        pending.next_ai_skill = Some(shell.trip_skill);
        pending.next_time_limit_min = Some(0);
        pending.next_condition_limit = Some(0);
        pending.next_low_gravity = Some(false);
        pending.next_land_mines = Some(false);
        pending.next_weather = Some(Default::default());
        pending.clear_custom_ai_roster = true;
        pending.next_custom_ai_roster = None;
    } else {
        pending.clear_vehicle_vdf = spec.vehicle_vdf.is_none();
        pending.next_vehicle_vdf = spec.vehicle_vdf.clone();
        if let Some(cv) = spec.custom_vdf.clone() {
            pending.next_custom_vdf = Some(cv);
            pending.clear_custom_vdf = false;
        } else {
            pending.next_custom_vdf = None;
            pending.clear_custom_vdf = true;
        }
        pending.next_solo_bots = spec.solo_bots;
        pending.next_ai_skill = spec.ai_skill;
        if let Some(tl) = spec.time_limit_min {
            pending.next_time_limit_min = Some(tl);
        }
        pending.next_low_gravity = Some(spec.low_gravity);
        pending.next_land_mines = Some(spec.land_mines);
        pending.next_weather = Some(spec.weather);
        if let Some(cl) = spec.condition_limit {
            pending.next_condition_limit = Some(cl);
        }
        if let Some(roster) = spec.custom_ai_roster.clone() {
            pending.next_custom_ai_roster = Some(roster);
            pending.clear_custom_ai_roster = false;
        } else {
            pending.next_custom_ai_roster = None;
            pending.clear_custom_ai_roster = true;
        }
    }
    // Only trying the same game again keeps its saved moment.
    let other_game = shell
        .last_launch
        .as_ref()
        .is_some_and(|l| l.mode != spec.mode || l.is_mission != spec.is_mission);
    if other_game || shell.moment.as_ref().is_some_and(|m| !m.is_on(&spec.level)) {
        shell.moment = None;
    }
    pending.next_moment = None;
    shell.last_launch = Some(spec);

    #[cfg(target_arch = "wasm32")]
    {
        crate::wasm_request_level_switch(&clean);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        pending.next_level = Some(clean);
    }
}

/// Writes the key bindings to the game folder. Gives the message to show if that failed.
fn store_keybindings(shell: &ShellState) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = &shell.game_dir {
        let path = dir.join("bindings_open82.json");
        if let Err(e) = shell.keybindings.save_to_file(&path) {
            return Some(format!(
                "Could not save your keys to {}: {e}",
                path.display()
            ));
        }
    }
    // The saved settings win at the next start, so they must know the new keys too.
    let mut saved = ShellPersistedSettings::load(shell.game_dir.as_ref())?;
    saved.keybindings_json = Some(shell.keybindings.to_json());
    saved.save(shell.game_dir.as_ref()).err()
}

/// Puts a picked picture on the car in the garage and keeps it for later.
fn import_paint(
    shell: &mut ShellState,
    catalog: &mut ShellCatalogRes,
    net: &mut ShellNetClient,
    vfs: &ActiveVfs,
    art: &mut ShellArtCache,
    file: &str,
    bytes: &[u8],
) {
    let car = shell.current_vehicle(catalog).vdf;
    shell.status_message = Some(
        match paint::import(file, bytes, car.get(..3).unwrap_or("car")) {
            Ok((mut name, tga)) => {
                let mut stock = catalog.garage.vehicles.iter().flat_map(|v| &v.paints);
                let taken =
                    stock.any(|p| p.eq_ignore_ascii_case(&name)) || vfs.provider.exists(&name);
                if taken && !catalog.is_own_paint(&name) {
                    // The game's own paint of that name stays what it is.
                    name.insert_str(3, "my");
                }
                let kept = paint::keep(&name, &tga, shell.game_dir.as_ref());
                vfs.overlay.insert(name.clone(), tga);
                net.paints.forget(&name);
                art.forget(&name);
                if !catalog.is_own_paint(&name) {
                    catalog.own_paints.push(name.clone());
                }
                shell.garage.paint = Some(name.clone());
                shell.garage.dirty_custom_vdf = true;
                match kept {
                    Ok(()) => format!("Applied paint: {name}"),
                    Err(e) => format!("Applied paint: {name}. It is gone at the next start: {e}"),
                }
            }
            Err(why) => why,
        },
    );
    shell.dirty = true;
}

/// The name under which the other players get this car's paint, sending the picture if needed.
fn paint_for_others(
    net: &mut ShellNetClient,
    catalog: &ShellCatalogRes,
    vfs: &dyn i82_vfs::VfsProvider,
    paint: &str,
) -> Option<String> {
    let shared = net.paints.shared_name(paint, catalog, vfs)?;
    if let (Some(url), Some(token)) = (net.room_files_url(), net.resume_token.clone()) {
        net.paints.send(paint, &shared, &url, &token, vfs);
    }
    Some(shared)
}

#[allow(clippy::too_many_arguments)]
fn queue_arena_launch(
    shell: &mut ShellState,
    pending: &mut PendingSceneReload,
    level: &str,
    mode: GameMode,
    vehicle_vdf: Option<String>,
    custom_vdf: Option<String>,
    solo_bots: Option<usize>,
    ai_skill: Option<u8>,
) {
    let is_mission = vehicle_vdf.is_none() && custom_vdf.is_none() && solo_bots.is_none();
    queue_launch_spec(
        shell,
        pending,
        LaunchSpec {
            level: level.to_string(),
            mode,
            is_mission,
            vehicle_vdf,
            custom_vdf,
            solo_bots,
            ai_skill,
            time_limit_min: None,
            condition_limit: None,
            low_gravity: false,
            land_mines: false,
            weather: Default::default(),
            custom_ai_roster: None,
        },
    );
}

fn build_join_packet_json(
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    room_id: &str,
    arena: &str,
    mode: &str,
) -> String {
    let (car_vdf, vdf_text) = shell.current_loadout(catalog);
    let pw = if !shell.join_password.trim().is_empty() {
        Some(shell.join_password.trim().to_string())
    } else {
        None
    };
    serde_json::json!({
        "type": "join",
        "room": room_id,
        "name": shell.player_name,
        "arena": arena,
        "mode": mode,
        "vehicle": car_vdf,
        "custom_vdf": Some(vdf_text),
        "paint": shell.garage.paint,
        "password": pw,
        "client_version": "open82-0.2.0",
    })
    .to_string()
}

/// Shell 0x100040ad: one of three at random, the same within one second.
fn fit_sound(now_secs: f32) -> &'static str {
    use std::hash::BuildHasher;
    let pick = bevy::platform::hash::FixedHasher.hash_one(now_secs as u32);
    ["fit0.wav", "fit1.wav", "fit2.wav"][(pick % 3) as usize]
}

/// Shell 0x10066cd4: each button sound has one voice, and a press while it sounds is not heard twice.
fn button_voice_free(wav: &str, now_secs: f32) -> bool {
    thread_local!(static ENDS: std::cell::Cell<[f32; 3]> = const { std::cell::Cell::new([0.; 3]) });
    let (voice, length) = match wav {
        "btover.wav" => (0, 0.023),
        "btclick.wav" => (1, 0.151),
        "listclick.wav" => (2, 0.179),
        _ => return true,
    };
    let mut ends = ENDS.get();
    let free = now_secs >= ends[voice];
    if free {
        ends[voice] = now_secs + length;
        ENDS.set(ends);
    }
    free
}

#[allow(clippy::too_many_arguments)]
fn play_shell_sfx(
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] commands: &mut Commands,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] audio_bank: Option<
        &mut I82AudioBank,
    >,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] audio_assets: Option<
        &mut Assets<AudioSource>,
    >,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] vfs: &dyn i82_vfs::VfsProvider,
    now_secs: f32,
    wav: &str,
    vol: f32,
) {
    if !button_voice_free(wav, now_secs) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        crate::wasm_push_audio_event(wav, vol);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(bank), Some(assets)) = (audio_bank, audio_assets) {
        let saved_sfx = bank.sfx_volume;
        bank.sfx_volume = 1.0;
        i82_audio::play_one_shot(commands, bank, vfs, assets, wav, vol, now_secs, 0.03);
        bank.sfx_volume = saved_sfx;
    }
}

/// Why the rules of the room we are in refuse the car in the garage.
fn own_car_refused(
    shell: &ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
) -> Option<String> {
    let car = shell.current_vehicle(catalog);
    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
    let totals = (shell.garage).compute_totals(&car, &catalog.garage, shell.lost_features);
    let errs = garage::room_rule_violations(
        &car,
        &totals,
        &shell.garage.placements,
        &all_weapons,
        net.room_max_value,
        &net.room_max_weight_class,
        &net.room_restrict_flags,
    );
    (!errs.is_empty()).then(|| format!("ROOM RULE: {}", errs.join(" | ")))
}

/// Puts the first car into the garage that the room lets in, this model before the others.
fn take_allowed_car(
    shell: &mut ShellState,
    catalog: &ShellCatalogRes,
    net: &ShellNetClient,
) -> Option<String> {
    let before = shell.garage.clone();
    let mut cars = vec![shell.current_vehicle(catalog)];
    cars.extend(shell.available_vehicles(catalog));
    for car in cars {
        (shell.garage).load_vehicle(&car, &catalog.garage, shell.lost_features);
        if own_car_refused(shell, catalog, net).is_none() {
            return Some(car.name);
        }
    }
    shell.garage = before;
    None
}

/// Keys of Lost Features that only work alone: save here, go back to it, and slow motion.
fn lost_keys_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut clock: ResMut<Time<Virtual>>,
    shell: Option<Res<ShellState>>,
    sim: Option<Res<ActiveSim>>,
    mut actions: ResMut<PendingShellActions>,
    mut slow: Local<bool>,
) {
    let (Some(shell), Some(sim)) = (shell, sim) else {
        return;
    };
    let may = shell.lost_features && sim.session.local_peer_id.is_none();
    // The sheet of a lost mission offers the saved moment too.
    let sheet = shell.open && shell.match_result.is_some() && shell.focused_field.is_none();
    if may && (sheet || !shell.open) && !shell.ingame_chat_open {
        *slow ^= !sheet && keys.just_pressed(sim.keybindings.slow_motion);
        for (key, action) in [
            (KeyCode::F6, ShellAction::SaveMoment),
            (KeyCode::F8, ShellAction::LoadMoment),
        ] {
            if (!sheet || key == KeyCode::F8)
                && keys.just_pressed(key)
                && !sim.keybindings.uses(key)
            {
                actions.actions.push(action);
            }
        }
    }
    *slow &= may;
    // The original then counted 5 ms for every picture, a third of the time at 60 a second.
    let speed = if *slow && !shell.open { 0.3 } else { 1.0 };
    if clock.relative_speed() != speed {
        clock.set_relative_speed(speed);
    }
}

/// The pause key's sounds (`0x100d7f01`, refused online `0x100d7ebe`), and the clock of all smoke,
/// rain and flying pieces: it stands still with the game, but runs for a menu opened over it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pause_key_system(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut clock: ResMut<Time<Virtual>>,
    shell: Option<Res<ShellState>>,
    sim: Option<Res<ActiveSim>>,
    mut bank: Option<ResMut<I82AudioBank>>,
    mut assets: Option<ResMut<Assets<AudioSource>>>,
    vfs: Res<ActiveVfs>,
    mut was_frozen: Local<bool>,
) {
    let menu = shell.as_deref().is_some_and(|s| s.open);
    let typing = menu || shell.as_deref().is_some_and(|s| s.ingame_chat_open);
    let frozen = sim.as_deref().is_some_and(|s| s.frozen);
    let hold = frozen && !menu;
    if clock.is_paused() != hold {
        if hold {
            clock.pause();
        } else {
            clock.unpause();
        }
    }
    let refused = !typing
        && sim.as_deref().is_some_and(|s| {
            s.session.local_peer_id.is_some() && keys.just_pressed(s.keybindings.pause)
        });
    if std::mem::replace(&mut *was_frozen, frozen) != frozen || refused {
        play_shell_sfx(
            &mut commands,
            bank.as_deref_mut(),
            assets.as_deref_mut(),
            vfs.provider.as_ref(),
            // A little later than the sound of the key that stopped the clock.
            clock.elapsed_secs() + if frozen { 0.0 } else { 0.05 },
            if refused {
                "notfit.wav"
            } else {
                "bswitchn.wav"
            },
            0.65,
        );
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn shell_button_system(
    mut commands: Commands,
    time: Res<Time>,
    mut shell: Option<ResMut<ShellState>>,
    mut pending_actions: ResMut<PendingShellActions>,
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))] mut catalog: ResMut<ShellCatalogRes>,
    mut net: ResMut<ShellNetClient>,
    mut pending: ResMut<PendingSceneReload>,
    mut render_cfg: ResMut<I82RenderConfig>,
    (mut hud_opts, mut mirror, mut lens_flare, mut dbg_overlay): (
        Option<ResMut<HudDisplayOptions>>,
        Option<ResMut<RearViewMirrorEnabled>>,
        Option<ResMut<LensFlareOverlayState>>,
        Option<ResMut<crate::DebugOverlayState>>,
    ),
    mut audio_bank: Option<ResMut<I82AudioBank>>,
    mut audio_assets: Option<ResMut<Assets<AudioSource>>>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    #[cfg(not(target_arch = "wasm32"))] mut art: ResMut<ShellArtCache>,
    mut exit: MessageWriter<AppExit>,
) {
    if let (Some(sim), Some(shell)) = (active_sim.as_deref_mut(), shell.as_deref_mut())
        && std::mem::take(&mut sim.chase_distance_chosen)
    {
        shell.chase_distance = sim.chase_distance;
        if let Err(err) = persist_shell_settings(
            shell,
            &catalog,
            &net,
            &render_cfg,
            hud_opts.as_deref(),
            mirror.as_deref(),
            lens_flare.as_deref(),
            audio_bank.as_deref(),
        ) {
            sim.session
                .push_feed(format!("The view distance was not saved: {err}"));
        }
    }
    let now_secs = time.elapsed_secs();
    // The pause menu has its own sounds (0x10148362, 0x101488e5).
    let paused = shell.as_deref().is_some_and(|s| s.in_pause_menu());
    if std::mem::replace(&mut pending_actions.was_paused, paused) != paused && paused {
        play_shell_sfx(
            &mut commands,
            audio_bank.as_deref_mut(),
            audio_assets.as_deref_mut(),
            vfs.provider.as_ref(),
            now_secs,
            "bswitchn.wav",
            0.65,
        );
    }
    if pending_actions.hover_entered {
        pending_actions.hover_entered = false;
        if shell.as_deref().is_some_and(|s| s.open) {
            play_shell_sfx(
                &mut commands,
                audio_bank.as_deref_mut(),
                audio_assets.as_deref_mut(),
                vfs.provider.as_ref(),
                now_secs,
                if paused { "wpselect.wav" } else { "btover.wav" },
                if paused { 0.65 } else { 1.0 },
            );
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dialog) = &pending_actions.dialog {
        use std::sync::mpsc::TryRecvError;
        let answer = dialog.lock().unwrap().try_recv();
        match answer {
            Ok(action) => {
                pending_actions.dialog = None;
                pending_actions.actions.extend(action);
            }
            Err(TryRecvError::Disconnected) => {
                pending_actions.dialog = None;
                if let Some(shell) = shell.as_deref_mut() {
                    shell.status_message = Some("The file window could not be opened.".into());
                    shell.dirty = true;
                }
            }
            Err(TryRecvError::Empty) => {}
        }
    }
    let actions: Vec<ShellAction> = pending_actions.actions.drain(..).collect();
    if actions.is_empty() {
        return;
    }
    let Some(shell) = shell.as_deref_mut() else {
        return;
    };
    // Only the keys for a saved moment work without the menu.
    let keyed = |a: &ShellAction| matches!(a, ShellAction::SaveMoment | ShellAction::LoadMoment);
    if !shell.open && !actions.iter().all(keyed) {
        return;
    }

    let skip_default_click = matches!(
        actions.first(),
        Some(
            ShellAction::GarageClickCell(..)
                | ShellAction::GarageClickBayCell(..)
                | ShellAction::GarageAutoPlaceSelected
                | ShellAction::GarageDropPart { .. }
                | ShellAction::GarageSelectPart(..)
                | ShellAction::ToggleDropdown(..)
                | ShellAction::SelectDropdownOption(..)
                | ShellAction::CloseDropdown
        )
    );
    if !skip_default_click {
        play_shell_sfx(
            &mut commands,
            audio_bank.as_deref_mut(),
            audio_assets.as_deref_mut(),
            vfs.provider.as_ref(),
            now_secs,
            if paused {
                "bswitchn.wav"
            } else {
                "btclick.wav"
            },
            0.65,
        );
    }

    for action in actions {
        if !matches!(action, ShellAction::FocusField(_)) {
            shell.focused_field = None;
        }
        if let Some(saved) = ShellPersistedSettings::changed_elsewhere() {
            shell.adopt_progress(saved);
        }
        let confirmed = shell.trip_confirm.take();
        let slot_use = match action {
            ShellAction::TripSaveToSlot(idx) => Some((TripSlotUse::Save, idx)),
            ShellAction::TripLoadFromSlot(idx) => Some((TripSlotUse::Load, idx)),
            ShellAction::NewTrip => Some((TripSlotUse::New, 0)),
            _ => None,
        };
        if let Some((kind, idx)) = slot_use
            && confirmed != slot_use
            && let Some(warning) = shell.trip_slot_warning(kind, idx)
        {
            shell.trip_confirm = slot_use;
            shell.status_message = Some(warning);
            shell.dirty = true;
            continue;
        }
        if shell.trip_garage.is_some()
            && !matches!(shell.screen, ShellScreen::Garage | ShellScreen::Repaint)
        {
            shell.close_trip_garage(&catalog, false);
        }
        let trip_build = shell.trip_garage.is_some().then(|| shell.garage.clone());
        if trip_build.is_some()
            && matches!(
                action,
                ShellAction::GarageCycleVariant(_)
                    | ShellAction::ChassisSelectVehicle(_)
                    | ShellAction::GarageRestoreStock
                    | ShellAction::GarageLoadVdf
                    | ShellAction::GarageEquipAndDrive
                    | ShellAction::Nav(ShellScreen::Chassis)
            )
        {
            shell.status_message =
                Some("On the trip you keep the car you finished the last mission in.".into());
            shell.dirty = true;
            continue;
        }
        let discard_ok = std::mem::take(&mut shell.discard_confirm);
        let delete_ok = shell.delete_confirm.take();
        let keys_ok = shell.keys_confirm.take();
        let all_keys = match action {
            ShellAction::OptionsResetKeybinds => Some(false),
            ShellAction::OptionsRetailKeybinds => Some(true),
            _ => None,
        };
        if all_keys.is_some() && keys_ok != all_keys {
            // The button itself asks: a message bar would push it from under the pointer.
            shell.keys_confirm = all_keys;
            shell.dirty = true;
            continue;
        }
        if matches!(
            action,
            ShellAction::GarageCycleVariant(_)
                | ShellAction::ChassisSelectVehicle(_)
                | ShellAction::GarageRestoreStock
        ) && shell.garage.dirty_custom_vdf
            && !discard_ok
        {
            shell.discard_confirm = true;
            shell.status_message =
                Some("This car has unsaved changes. Press again to discard them.".to_string());
            shell.dirty = true;
            continue;
        }
        if matches!(action, ShellAction::TripGarageLeave(false))
            && !discard_ok
            && shell.trip_car_changed(&catalog)
        {
            shell.discard_confirm = true;
            shell.status_message =
                Some("Exit without saving changes? Press again to leave.".to_string());
            shell.dirty = true;
            continue;
        }
        // Solo games used to start inside the room: mission scripts then never ran.
        let alone = matches!(action, ShellAction::ResumeOrQuickDrive)
            && !shell.has_launched_game
            && shell.match_result.is_none();
        if net.ws_connected
            && (alone
                || matches!(
                    action,
                    ShellAction::NewTrip
                        | ShellAction::LaunchTrip(_)
                        | ShellAction::TripLoadFromSlot(_)
                        | ShellAction::LaunchTraining(_)
                        | ShellAction::LaunchInstantPreset(_)
                        | ShellAction::LaunchInstantAction
                        | ShellAction::LostLaunchVehicle(_)
                        | ShellAction::LostLaunchOrphanVault
                ))
        {
            leave_multiplayer(&mut net, active_sim.as_deref_mut());
        }
        match action {
            ShellAction::Nav(screen) => {
                if !matches!(screen, ShellScreen::Garage) {
                    shell.changing_setup = false;
                }
                let in_garage = matches!(
                    shell.screen,
                    ShellScreen::Garage | ShellScreen::Chassis | ShellScreen::Repaint
                );
                if screen == ShellScreen::Garage && (!in_garage || shell.garage_snapshot.is_none())
                {
                    shell.garage_snapshot = Some(shell.garage.clone());
                }
                shell.screen = screen;
                shell.open_dropdown = None;
                shell.dropdown_page = 0;
                shell.status_message = None;
                if screen == ShellScreen::Multiplayer && !net.ws_connected {
                    net.fetch_rooms();
                }
                shell.dirty = true;
            }
            ShellAction::ResumeOrQuickDrive => {
                if shell.match_result.is_some() {
                    // That game is over, so there is nothing to go back to.
                    shell.screen = ShellScreen::MatchResult;
                    shell.dirty = true;
                } else if shell.has_launched_game && active_sim.is_some() {
                    shell.open = false;
                    shell.dirty = true;
                } else {
                    let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                    let lvl = shell.active_level.clone();
                    let mode = shell.active_mode;
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        &lvl,
                        mode,
                        Some(car_vdf),
                        Some(vdf_text),
                        Some(shell.ia_bots),
                        Some(shell.ia_skill),
                    );
                }
            }
            ShellAction::RestartCurrent => {
                if net.ws_connected {
                    if net.is_host() {
                        net.send_ws_json(
                            serde_json::json!({ "type": "restart_match" }).to_string(),
                        );
                        shell.open = false;
                    } else {
                        shell.status_message =
                            Some("Only the host can restart an online match".into());
                    }
                    shell.dirty = true;
                } else if let Some(spec) = shell.last_launch.clone() {
                    queue_launch_spec(shell, &mut pending, spec);
                } else {
                    let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                    let lvl = shell.active_level.clone();
                    let mode = shell.active_mode;
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        &lvl,
                        mode,
                        Some(car_vdf),
                        Some(vdf_text),
                        Some(shell.ia_bots),
                        Some(shell.ia_skill),
                    );
                }
            }
            ShellAction::SaveMoment => {
                let note = shell.save_moment(active_sim.as_deref());
                if !shell.open
                    && let Some(sim) = active_sim.as_deref_mut()
                {
                    sim.session.push_feed(note.clone());
                }
                shell.status_message = Some(note);
                shell.dirty = true;
            }
            ShellAction::LoadMoment => {
                if let Some(moment) = shell.usable_moment().cloned()
                    && !net.ws_connected
                {
                    let spec = shell
                        .last_launch
                        .clone()
                        .unwrap_or_else(|| moment.launch_spec());
                    queue_launch_spec(shell, &mut pending, spec);
                    pending.next_moment = Some(moment);
                } else if let Some(sim) = active_sim.as_deref_mut() {
                    sim.session.push_feed("There is no saved game here.".into());
                }
            }
            ShellAction::ExitToMainMenu => {
                leave_multiplayer(&mut net, active_sim.as_deref_mut());
                shell.has_launched_game = false;
                shell.screen = ShellScreen::Main;
                shell.dirty = true;
            }
            ShellAction::NewTrip => {
                // Training tapes are recorded in the same list and stay.
                shell
                    .completed_missions
                    .retain(|m| !m.to_ascii_lowercase().starts_with('t'));
                shell.last_trip_mission = Some("t01".into());
                shell.trip_cash = 0;
                shell.trip_car = None;
                shell.trip_checkpoints.clear();
                queue_arena_launch(
                    shell,
                    &mut pending,
                    "t01",
                    GameMode::KillFest,
                    None,
                    None,
                    None,
                    None,
                );
            }
            ShellAction::LaunchTrip(code) => {
                queue_arena_launch(
                    shell,
                    &mut pending,
                    code,
                    GameMode::KillFest,
                    None,
                    None,
                    None,
                    None,
                );
            }
            ShellAction::TripSaveToSlot(idx) => {
                let cur_mission = shell.trip_place();
                let (cash, car) = (shell.trip_cash, shell.trip_car.clone());
                let checkpoints = shell.trip_checkpoints.clone();
                if let Some(slot) = shell.trip_save_slots.get_mut(idx) {
                    *slot = Some(crate::shell::state::TripSaveSlot {
                        mission: cur_mission.clone(),
                        completed: shell.completed_missions.clone(),
                        cash,
                        car,
                        checkpoints,
                    });
                    shell.status_message = Some(format!(
                        "Saved Trip progress ({}, {}/17 cleared) to Slot {}",
                        cur_mission.to_ascii_uppercase(),
                        crate::shell::state::trip_cleared(&shell.completed_missions),
                        idx + 1
                    ));
                    shell.dirty = true;
                }
            }
            ShellAction::TripDeleteSlot(idx) => {
                if delete_ok == Some(idx) {
                    if let Some(slot) = shell.trip_save_slots.get_mut(idx) {
                        *slot = None;
                    }
                    shell.status_message = Some(format!("Slot {} deleted.", idx + 1));
                } else {
                    shell.delete_confirm = Some(idx);
                    shell.status_message =
                        Some(format!("Press DEL again to delete Slot {}.", idx + 1));
                }
                shell.dirty = true;
            }
            ShellAction::TripLoadFromSlot(idx) => {
                if let Some(Some(slot)) = shell.trip_save_slots.get(idx).cloned() {
                    shell.completed_missions = slot.completed;
                    shell.last_trip_mission = Some(slot.mission.clone());
                    shell.trip_cash = slot.cash;
                    shell.trip_car = slot.car;
                    shell.trip_checkpoints = slot.checkpoints;
                    // The manual has you change the car now, before you drive on.
                    shell.has_launched_game = false;
                    shell.match_result = None;
                    shell.status_message = Some(format!(
                        "Loaded Slot {}. Change your car, or pick {} to drive on.",
                        idx + 1,
                        slot.mission.to_ascii_uppercase()
                    ));
                    shell.dirty = true;
                }
            }
            // The page takes over, after the settings below are stored.
            #[cfg(target_arch = "wasm32")]
            ShellAction::ExportSave => crate::wasm_entry::request_save_file(true),
            #[cfg(target_arch = "wasm32")]
            ShellAction::ImportSave => crate::wasm_entry::request_save_file(false),
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::ExportSave | ShellAction::ImportSave => {}
            ShellAction::LaunchTraining(code) => {
                queue_arena_launch(
                    shell,
                    &mut pending,
                    code,
                    GameMode::KillFest,
                    None,
                    None,
                    None,
                    None,
                );
            }
            ShellAction::LaunchInstantPreset(idx) => {
                if let Some(p) = catalog.garage.instant_presets.get(idx).cloned() {
                    let mode = GameMode::from_str_lossy(&p.mode);
                    let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                    queue_launch_spec(
                        shell,
                        &mut pending,
                        LaunchSpec {
                            level: p.arena,
                            mode,
                            is_mission: false,
                            vehicle_vdf: Some(car_vdf),
                            custom_vdf: Some(vdf_text),
                            solo_bots: Some(p.ai_bots as usize),
                            ai_skill: Some(shell.ia_skill),
                            time_limit_min: Some(p.time_limit_min),
                            condition_limit: Some(p.condition_limit),
                            low_gravity: shell.ia_low_gravity && shell.lost_features,
                            land_mines: shell.ia_land_mines && shell.lost_features,
                            weather: shell.ia_lost_weather(),
                            custom_ai_roster: None,
                        },
                    );
                }
            }
            ShellAction::LaunchInstantAction => {
                let arenas = shell.available_arenas(&catalog);
                let arena = arenas
                    .get(shell.ia_arena_idx % arenas.len().max(1))
                    .map(|a| a.0.clone())
                    .unwrap_or_else(|| "m10".to_string());
                let mode = ALL_GAME_MODES[shell.ia_mode_idx % ALL_GAME_MODES.len()];
                let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                let roster = shell.ia_use_custom_roster.then(|| {
                    shell
                        .ia_custom_roster
                        .iter()
                        .take(shell.ia_bots)
                        .cloned()
                        .collect()
                });
                queue_launch_spec(
                    shell,
                    &mut pending,
                    LaunchSpec {
                        level: arena,
                        mode,
                        is_mission: false,
                        vehicle_vdf: Some(car_vdf),
                        custom_vdf: Some(vdf_text),
                        solo_bots: Some(shell.ia_bots),
                        ai_skill: Some(shell.ia_skill),
                        time_limit_min: Some(shell.ia_time_limit_min),
                        condition_limit: Some(shell.ia_condition_limit),
                        low_gravity: shell.ia_low_gravity && shell.lost_features,
                        land_mines: shell.ia_land_mines && shell.lost_features,
                        weather: shell.ia_lost_weather(),
                        custom_ai_roster: roster,
                    },
                );
            }
            ShellAction::CycleIaArena(d) => {
                let len = shell.available_arenas(&catalog).len().max(1);
                shell.ia_arena_idx =
                    (shell.ia_arena_idx as i32 + d).rem_euclid(len as i32) as usize;
                shell.dirty = true;
            }
            ShellAction::CycleIaMode(d) => {
                let len = ALL_GAME_MODES.len();
                shell.ia_mode_idx = (shell.ia_mode_idx as i32 + d).rem_euclid(len as i32) as usize;
                shell.dirty = true;
            }
            ShellAction::CycleIaVehicle(d) => {
                let vehicles = shell.available_vehicles(&catalog);
                let len = vehicles.len().max(1);
                shell.ia_vehicle_idx =
                    (shell.ia_vehicle_idx as i32 + d).rem_euclid(len as i32) as usize;
                if let Some(v) = vehicles.get(shell.ia_vehicle_idx) {
                    shell
                        .garage
                        .load_vehicle(v, &catalog.garage, shell.lost_features);
                }
                shell.dirty = true;
            }
            ShellAction::CycleIaBots(d) => {
                shell.ia_bots = (shell.ia_bots as i32 + d).clamp(0, 7) as usize;
                shell.dirty = true;
            }
            ShellAction::CycleIaSkill(d) => {
                shell.ia_skill = (shell.ia_skill as i32 + d).rem_euclid(3) as u8;
                shell.dirty = true;
            }
            ShellAction::CycleIaTime(d) => {
                shell.ia_time_limit_min = (shell.ia_time_limit_min as i32 + d).clamp(0, 999) as u32;
                shell.dirty = true;
            }
            ShellAction::CycleIaCondition(d) => {
                shell.ia_condition_limit =
                    (shell.ia_condition_limit as i32 + d).clamp(0, 999) as u32;
                shell.dirty = true;
            }
            ShellAction::ToggleIaLowGravity => {
                shell.ia_low_gravity = !shell.ia_low_gravity;
                shell.dirty = true;
            }
            ShellAction::ToggleIaLandMines => {
                shell.ia_land_mines = !shell.ia_land_mines;
                shell.dirty = true;
            }
            ShellAction::CycleIaWeather => {
                shell.ia_weather = (shell.ia_weather + 1) % LOST_WEATHERS.len();
                shell.dirty = true;
            }
            ShellAction::HostCycleWeather => {
                let next =
                    (lost_weather_index(&shell.host_restrict_flags) + 1) % LOST_WEATHERS.len();
                shell
                    .host_restrict_flags
                    .retain(|f| !f.starts_with("weather_"));
                let flag = LOST_WEATHERS[next].1;
                if !flag.is_empty() {
                    shell.host_restrict_flags.push(flag.to_string());
                }
                shell.dirty = true;
            }
            ShellAction::ToggleIaCustomRoster => {
                shell.ia_use_custom_roster = !shell.ia_use_custom_roster;
                shell.dirty = true;
            }
            ShellAction::CycleCustomBotLevel(idx, d) => {
                if let Some(bot) = shell.ia_custom_roster.get_mut(idx) {
                    bot.aggression = (bot.aggression as i32 + d).rem_euclid(5) as u8;
                    shell.dirty = true;
                }
            }
            ShellAction::CycleCustomBotVehicle(idx) => {
                let vehicles = shell.available_vehicles(&catalog);
                if !vehicles.is_empty()
                    && let Some(bot) = shell.ia_custom_roster.get_mut(idx)
                {
                    let cur = vehicles
                        .iter()
                        .position(|v| v.vdf.eq_ignore_ascii_case(&bot.vdf_file))
                        .unwrap_or(0);
                    let next = &vehicles[(cur + 1) % vehicles.len()];
                    bot.vdf_file = next.vdf.clone();
                    shell.status_message =
                        Some(format!("Bot {} ({}) car: {}", idx + 1, bot.name, next.name));
                    shell.dirty = true;
                }
            }
            ShellAction::CycleCustomBotTeam(idx) => {
                let last = shell.last_custom_bot_team();
                let shown = shell.custom_bot_teams().get(idx).copied().unwrap_or(0);
                if let Some(bot) = shell.ia_custom_roster.get_mut(idx) {
                    bot.team = if shown >= last { 1 } else { shown + 1 };
                    shell.dirty = true;
                }
            }
            ShellAction::FocusField(field) => {
                shell.open_dropdown = None;
                shell.focused_field = Some(field);
                shell.dirty = true;
            }
            ShellAction::ToggleDropdown(id) => {
                shell.focused_field = None;
                if shell.open_dropdown == Some(id) {
                    shell.open_dropdown = None;
                    shell.dropdown_page = 0;
                } else {
                    shell.open_dropdown = Some(id);
                    shell.dropdown_page = 0;
                }
                play_shell_sfx(
                    &mut commands,
                    audio_bank.as_deref_mut(),
                    audio_assets.as_deref_mut(),
                    vfs.provider.as_ref(),
                    now_secs,
                    "listclick.wav",
                    0.75,
                );
                shell.dirty = true;
            }
            ShellAction::CloseDropdown => {
                shell.open_dropdown = None;
                shell.dropdown_page = 0;
                shell.dirty = true;
            }
            ShellAction::DropdownPage(page) => {
                shell.dropdown_page = page;
                shell.dirty = true;
            }
            ShellAction::SelectDropdownOption(id, idx) => {
                match id {
                    DropdownId::IaArena => {
                        let len = shell.available_arenas(&catalog).len().max(1);
                        shell.ia_arena_idx = idx.min(len - 1);
                    }
                    DropdownId::IaMode => {
                        shell.ia_mode_idx = idx.min(ALL_GAME_MODES.len() - 1);
                    }
                    DropdownId::IaVehicle => {
                        let vehicles = shell.available_vehicles(&catalog);
                        if !vehicles.is_empty() {
                            shell.ia_vehicle_idx = idx.min(vehicles.len() - 1);
                            if let Some(v) = vehicles.get(shell.ia_vehicle_idx) {
                                shell
                                    .garage
                                    .load_vehicle(v, &catalog.garage, shell.lost_features);
                            }
                        }
                    }
                    DropdownId::IaBots => {
                        shell.ia_bots = idx.min(8);
                    }
                    DropdownId::IaSkill => {
                        shell.ia_skill = (idx as u8).min(2);
                    }
                    DropdownId::IaTime => {
                        shell.ia_time_limit_min = HOST_TIMES[idx.min(HOST_TIMES.len() - 1)];
                    }
                    DropdownId::IaCondition => {
                        shell.ia_condition_limit = SCORE_LIMITS[idx.min(SCORE_LIMITS.len() - 1)];
                    }
                    DropdownId::HostArena => {
                        let len = shell.available_arenas(&catalog).len().max(1);
                        shell.host_arena_idx = idx.min(len - 1);
                    }
                    DropdownId::HostMode => {
                        shell.host_mode_idx = idx.min(ONLINE_GAME_MODES.len() - 1);
                    }
                    DropdownId::HostMaxPlayers => {
                        const MAXP: [usize; 4] = [2, 4, 6, 8];
                        shell.host_max_players = MAXP[idx.min(MAXP.len() - 1)];
                    }
                    DropdownId::HostBots => {
                        shell.host_ai_bots = (idx as u8).min(8);
                    }
                    DropdownId::HostSkill => {
                        shell.host_ai_skill = (idx as u8).min(2);
                    }
                    DropdownId::HostWeight => {
                        shell.host_max_weight_idx = idx.min(WEIGHT_CLASS_LIMITS.len() - 1);
                    }
                    DropdownId::HostBudget => {
                        shell.host_max_value = HOST_BUDGETS[idx.min(HOST_BUDGETS.len() - 1)];
                    }
                    DropdownId::HostTime => {
                        shell.host_time_limit_min = HOST_TIMES[idx.min(HOST_TIMES.len() - 1)];
                    }
                    DropdownId::HostCondition => {
                        shell.host_condition_limit = SCORE_LIMITS[idx.min(SCORE_LIMITS.len() - 1)];
                    }
                    DropdownId::HostPotato => {
                        shell.host_potato_timer_sec =
                            HOST_POTATO_TIMES[idx.min(HOST_POTATO_TIMES.len() - 1)];
                    }
                }
                shell.open_dropdown = None;
                shell.dropdown_page = 0;
                play_shell_sfx(
                    &mut commands,
                    audio_bank.as_deref_mut(),
                    audio_assets.as_deref_mut(),
                    vfs.provider.as_ref(),
                    now_secs,
                    "listclick.wav",
                    0.8,
                );
                shell.dirty = true;
            }
            ShellAction::MpRefreshRooms => {
                shell.mp_room_page = 0;
                net.fetch_rooms();
                shell.dirty = true;
            }
            ShellAction::MpRoomPageDelta(d) => {
                let pages = net.rooms.len().div_ceil(8).max(1) as i32;
                shell.mp_room_page = (shell.mp_room_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            // Retail strings.ldl `badplayersetup/unnamed`.
            ShellAction::MpJoinRoom { .. } | ShellAction::HostCreateAndJoin
                if shell.player_name.trim().is_empty() =>
            {
                shell.status_message = Some(UNNAMED_PLAYER.to_string());
                shell.dirty = true;
            }
            ShellAction::MpJoinRoom {
                room_id,
                arena,
                mode,
            } => {
                let pkt = build_join_packet_json(shell, &catalog, &room_id, &arena, &mode);
                net.connect_ws(pkt);
                shell.status_message = Some(format!("Connecting to room '{room_id}'..."));
                shell.dirty = true;
            }
            ShellAction::MpLeaveRoom => {
                leave_multiplayer(&mut net, active_sim.as_deref_mut());
                shell.status_message = Some("Left multiplayer room.".to_string());
                shell.dirty = true;
            }
            ShellAction::MpToggleReady => {
                if !net.local_ready
                    && let Some(why) = own_car_refused(&shell, &catalog, &net)
                {
                    shell.status_message = Some(why);
                    shell.dirty = true;
                    continue;
                }
                net.local_ready = !net.local_ready;
                net.send_ws_json(
                    serde_json::json!({ "type": "set_ready", "ready": net.local_ready })
                        .to_string(),
                );
                shell.dirty = true;
            }
            ShellAction::MpCycleTeam => {
                let teams = net.team_count();
                if teams < 2 {
                    shell.status_message = Some("There are no teams in this game.".to_string());
                } else {
                    net.local_team = net.local_team.max(0) % teams + 1;
                    net.send_ws_json(
                        serde_json::json!({ "type": "set_team", "team": net.local_team })
                            .to_string(),
                    );
                }
                shell.dirty = true;
            }
            ShellAction::MpLaunchMatch => {
                // A new choice starts the match by itself.
                if let Some((arena, mode)) = net.next_match.take() {
                    net.send_match(&arena, &mode);
                } else {
                    net.send_ws_json(serde_json::json!({ "type": "launch_match" }).to_string());
                }
            }
            ShellAction::MpCycleChatChannel => {
                cycle_mp_chat_channel(shell, &net);
                shell.dirty = true;
            }
            ShellAction::MpSendChat => {
                if !shell.chat_input.trim().is_empty() {
                    send_mp_chat_message(shell, &net);
                    shell.dirty = true;
                }
            }
            ShellAction::MpKickPeer(pid) => {
                if net.is_host() {
                    net.send_ws_json(
                        serde_json::json!({ "type": "kick_peer", "target_peer_id": pid })
                            .to_string(),
                    );
                    let peer = net.peers.iter().find(|p| p.peer_id == pid);
                    let name = peer.map_or("the player", |p| p.name.as_str());
                    shell.status_message = Some(format!("Asked the server to remove {name}"));
                    shell.dirty = true;
                }
            }
            ShellAction::MpHostCycleArena(d) => {
                let (arena, mode) = net.chosen_match();
                let arenas = shell.available_arenas(&catalog);
                let now = arenas
                    .iter()
                    .position(|(id, _)| id.eq_ignore_ascii_case(&arena))
                    .unwrap_or(0);
                let next = (now as i32 + d).rem_euclid(arenas.len().max(1) as i32) as usize;
                if let Some((next, _)) = arenas.get(next) {
                    net.choose_match(next.clone(), mode);
                    shell.dirty = true;
                }
            }
            ShellAction::MpHostCycleMode(d) => {
                let (arena, mode) = net.chosen_match();
                let now = ONLINE_GAME_MODES
                    .iter()
                    .position(|m| m.slug().eq_ignore_ascii_case(&mode))
                    .unwrap_or(0);
                let next = (now as i32 + d).rem_euclid(ONLINE_GAME_MODES.len() as i32) as usize;
                net.choose_match(arena, ONLINE_GAME_MODES[next].slug().to_string());
                shell.dirty = true;
            }
            ShellAction::MpStartLocalServer => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let msg =
                        crate::shell::net::launch_local_server_binary(shell.game_dir.as_ref());
                    shell.status_message = Some(msg);
                    net.server_base_url = "http://127.0.0.1:8080".to_string();
                    net.fetch_rooms();
                    shell.dirty = true;
                }
            }
            ShellAction::HostCycleArena(d) => {
                let len = shell.available_arenas(&catalog).len().max(1);
                shell.host_arena_idx =
                    (shell.host_arena_idx as i32 + d).rem_euclid(len as i32) as usize;
                shell.dirty = true;
            }
            ShellAction::HostCycleMode(d) => {
                let len = ONLINE_GAME_MODES.len();
                shell.host_mode_idx =
                    (shell.host_mode_idx as i32 + d).rem_euclid(len as i32) as usize;
                shell.dirty = true;
            }
            ShellAction::HostCycleMaxPlayers(d) => {
                shell.host_max_players = (shell.host_max_players as i32 + d).clamp(2, 8) as usize;
                shell.dirty = true;
            }
            ShellAction::HostCycleBots(d) => {
                shell.host_ai_bots = (shell.host_ai_bots as i32 + d).clamp(0, 7) as u8;
                shell.dirty = true;
            }
            ShellAction::HostCycleSkill(d) => {
                shell.host_ai_skill = (shell.host_ai_skill as i32 + d).rem_euclid(3) as u8;
                shell.dirty = true;
            }
            ShellAction::HostCycleWeightClass(d) => {
                let len = WEIGHT_CLASS_LIMITS.len() as i32;
                shell.host_max_weight_idx =
                    (shell.host_max_weight_idx as i32 + d).rem_euclid(len) as usize;
                shell.dirty = true;
            }
            ShellAction::HostCycleMaxValue(d) => {
                shell.host_max_value = (shell.host_max_value as i32 + d).clamp(0, 150_000) as u32;
                shell.dirty = true;
            }
            ShellAction::HostToggleRestrict(flag) => {
                if let Some(pos) = shell.host_restrict_flags.iter().position(|f| f == flag) {
                    shell.host_restrict_flags.remove(pos);
                } else {
                    shell.host_restrict_flags.push(flag.to_string());
                }
                shell.dirty = true;
            }
            ShellAction::HostCycleTeams => {
                shell.host_team_count = match shell.host_team_count {
                    0 | 1 => 2,
                    2 | 3 => shell.host_team_count + 1,
                    _ => 0,
                };
                shell.dirty = true;
            }
            ShellAction::HostToggleSyncLaunch => {
                shell.host_sync_launch = !shell.host_sync_launch;
                shell.dirty = true;
            }
            ShellAction::HostToggleAutoRespawn => {
                shell.host_auto_respawn = !shell.host_auto_respawn;
                shell.dirty = true;
            }
            ShellAction::MpChangeSetup => {
                let (arena, mode) = net.chosen_match();
                let arenas = shell.available_arenas(&catalog);
                let place = arenas.iter().position(|a| a.0.eq_ignore_ascii_case(&arena));
                shell.host_arena_idx = place.unwrap_or(0);
                let mode = GameMode::from_str_lossy(&mode);
                let place = ONLINE_GAME_MODES.iter().position(|m| *m == mode);
                shell.host_mode_idx = place.unwrap_or(0);
                shell.host_max_players = net.room_max_players;
                shell.host_ai_bots = net.room_ai_bots;
                shell.host_ai_skill = net.room_ai_difficulty;
                shell.host_time_limit_min = net.room_time_limit_min;
                shell.host_condition_limit = net.room_condition_limit;
                shell.host_potato_timer_sec = net.room_potato_timer_sec;
                let class = &net.room_max_weight_class;
                let place = WEIGHT_CLASS_LIMITS.iter().position(|w| w.0 == class);
                shell.host_max_weight_idx = place.unwrap_or(0);
                shell.host_max_value = net.room_max_value;
                shell.host_restrict_flags = net.room_host_flags.clone();
                shell.host_sync_launch = net.sync_launch;
                shell.host_team_count = net.room_team_count;
                shell.host_auto_respawn = net.room_auto_respawn;
                shell.changing_setup = true;
                shell.screen = ShellScreen::HostMp;
                shell.dirty = true;
            }
            ShellAction::HostCreateAndJoin => {
                let arenas = shell.available_arenas(&catalog);
                let arena = arenas
                    .get(shell.host_arena_idx % arenas.len().max(1))
                    .map(|a| a.0.clone())
                    .unwrap_or_else(|| "m10".to_string());
                let mode = ONLINE_GAME_MODES[shell.host_mode_idx % ONLINE_GAME_MODES.len()].slug();
                let max_weight_class =
                    WEIGHT_CLASS_LIMITS[shell.host_max_weight_idx % WEIGHT_CLASS_LIMITS.len()].0;
                // These buttons are only shown with Lost Features on.
                let mut rules = shell.host_restrict_flags.clone();
                rules.retain(|f| !is_lost_rule(f) || shell.lost_features);
                if shell.changing_setup {
                    net.next_match = None;
                    net.send_ws_json(
                        serde_json::json!({
                            "type": "set_match",
                            "arena": arena,
                            "mode": mode,
                            "ai_bots": shell.host_ai_bots,
                            "ai_difficulty": shell.host_ai_skill,
                            "team_count": shell.host_team_count,
                            "sync_launch": shell.host_sync_launch,
                            "setup": {
                                "max_players": shell.host_max_players,
                                "time_limit_min": shell.host_time_limit_min,
                                "condition_limit": shell.host_condition_limit,
                                "potato_timer_sec": shell.host_potato_timer_sec,
                                "max_value": shell.host_max_value,
                                "max_weight_class": max_weight_class,
                                "host_flags": rules,
                                "auto_respawn": shell.host_auto_respawn,
                            },
                        })
                        .to_string(),
                    );
                    shell.screen = ShellScreen::Multiplayer;
                    shell.dirty = true;
                    continue;
                }
                let body = serde_json::json!({
                    "name": shell.host_room_name,
                    "description": shell.host_room_desc,
                    "arena": arena,
                    "mode": mode,
                    "max_players": shell.host_max_players,
                    "ai_bots": shell.host_ai_bots,
                    "ai_difficulty": shell.host_ai_skill,
                    "time_limit_min": shell.host_time_limit_min,
                    "condition_limit": shell.host_condition_limit,
                    "team_count": shell.host_team_count,
                    "potato_timer_sec": shell.host_potato_timer_sec,
                    "max_weight_class": max_weight_class,
                    "max_value": shell.host_max_value,
                    "restrict_flags": rules,
                    "password": shell.host_password.trim(),
                    "sync_launch": shell.host_sync_launch,
                    "auto_respawn": shell.host_auto_respawn,
                    "host": shell.player_name,
                });
                net.create_room(body.to_string());
                shell.status_message = Some("Creating multiplayer room...".to_string());
                shell.screen = ShellScreen::Multiplayer;
                shell.dirty = true;
            }
            ShellAction::GarageSelectSpace(idx) => {
                shell.garage.active_space_idx = idx;
                shell.garage.part_page = 0;
                // P1-17: keep selected part aligned with the active bay's compatible parts
                let car = shell.current_vehicle(&catalog);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(space) = grid.spaces.get(idx)
                {
                    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                    if let Some((widx, _)) = all_weapons.iter().enumerate().find(|(_, w)| {
                        w.item_type == u32::from(shell.garage.part_filter.min(2))
                            && shell.part_on_sale(w)
                            && crate::shell::garage::part_allowed_in_space(w, space)
                    }) {
                        shell.garage.selected_part_idx = widx;
                    }
                }
                shell.dirty = true;
            }
            ShellAction::GarageSetPartFilter(f) => {
                shell.garage.part_filter = f;
                shell.garage.part_page = 0;
                if f < 3 {
                    let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                    if let Some((idx, _)) = all_weapons
                        .iter()
                        .enumerate()
                        .find(|(_, w)| w.item_type == u32::from(f) && shell.part_on_sale(w))
                    {
                        shell.garage.selected_part_idx = idx;
                    }
                }
                shell.dirty = true;
            }
            ShellAction::GarageSelectPart(idx) => {
                shell.garage.selected_part_idx = idx;
                play_shell_sfx(
                    &mut commands,
                    audio_bank.as_deref_mut(),
                    audio_assets.as_deref_mut(),
                    vfs.provider.as_ref(),
                    now_secs,
                    "listclick.wav",
                    0.75,
                );
                shell.dirty = true;
            }
            ShellAction::GaragePartPage(d) => {
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                let count = all_weapons
                    .iter()
                    .filter(|w| {
                        w.item_type == u32::from(shell.garage.part_filter.min(2))
                            && shell.part_on_sale(w)
                    })
                    .count();
                let pages = count.div_ceil(6).max(1) as i32;
                shell.garage.part_page =
                    (shell.garage.part_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            ShellAction::GarageCycleVariant(d) => {
                let car = shell.current_vehicle(&catalog);
                let len = shell.variant_count(&car) as i32;
                if len > 0 {
                    let next = (shell.garage.variant_idx as i32 + d).rem_euclid(len) as usize;
                    shell.status_message =
                        Some(match shell.load_garage_variant(&car, next, &catalog) {
                            Ok(name) => format!("Loaded variant: {name}"),
                            Err(e) => format!("This car was not loaded: {e}"),
                        });
                    shell.dirty = true;
                }
            }
            ShellAction::GarageKeepOwn => {
                shell.status_message = Some(match shell.keep_own_car(&catalog) {
                    Ok(name) => format!("Kept as {name}."),
                    Err(why) => why,
                });
                shell.dirty = true;
            }
            ShellAction::IaSaveGame => {
                let said = shell.save_game_setup(&catalog);
                shell.status_message = Some(said);
                shell.focused_field = None;
                shell.dirty = true;
            }
            ShellAction::IaLoadGame(i) => {
                if let Some(said) = shell.load_game_setup(i, &catalog) {
                    shell.status_message = Some(said);
                    // What was loaded shows at the top.
                    shell.scroll_resets += 1;
                }
                shell.dirty = true;
            }
            ShellAction::IaDeleteGame(i) => {
                let key = Some(1000 + i);
                if let Some(name) = shell.saved_games.get(i).map(|g| g.name.clone()) {
                    shell.status_message = Some(if delete_ok == key {
                        shell.saved_games.remove(i);
                        format!("{name} deleted.")
                    } else {
                        shell.delete_confirm = key;
                        format!("Press again to delete {name}.")
                    });
                }
                shell.dirty = true;
            }
            ShellAction::GarageDeleteOwn => {
                let chosen = Some(shell.garage.variant_idx);
                if delete_ok != chosen {
                    shell.delete_confirm = chosen;
                    shell.status_message = Some(format!(
                        "Press again to delete {}.",
                        shell.garage.variant_name
                    ));
                } else if let Some(name) = shell.delete_own_car(&catalog) {
                    shell.status_message = Some(format!("{name} deleted."));
                }
                shell.dirty = true;
            }
            ShellAction::GarageClickCell(x, y) => {
                let bay_idx = shell.garage.active_space_idx;
                let car = shell.current_vehicle(&catalog);
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(sp) = grid.spaces.get(bay_idx)
                {
                    if shell.garage.remove_at(&sp.name, x, y, &all_weapons) {
                        play_shell_sfx(
                            &mut commands,
                            audio_bank.as_deref_mut(),
                            audio_assets.as_deref_mut(),
                            vfs.provider.as_ref(),
                            now_secs,
                            "listclick.wav",
                            0.8,
                        );
                        shell.status_message = Some(format!("Removed part at ({x},{y})"));
                    } else if let Some(wp) = all_weapons.get(shell.garage.selected_part_idx) {
                        if shell.garage.try_place_under_click(
                            &grid.spaces,
                            sp,
                            wp,
                            x,
                            y,
                            &all_weapons,
                        ) {
                            let fit_wav = fit_sound(now_secs);
                            play_shell_sfx(
                                &mut commands,
                                audio_bank.as_deref_mut(),
                                audio_assets.as_deref_mut(),
                                vfs.provider.as_ref(),
                                now_secs,
                                fit_wav,
                                0.85,
                            );
                            shell.status_message =
                                Some(format!("Mounted {} in {}", wp.name, sp.name));
                        } else {
                            play_shell_sfx(
                                &mut commands,
                                audio_bank.as_deref_mut(),
                                audio_assets.as_deref_mut(),
                                vfs.provider.as_ref(),
                                now_secs,
                                "notfit.wav",
                                0.85,
                            );
                            shell.status_message = Some(format!(
                                "Cannot mount {} at ({x},{y}) in {}",
                                wp.name, sp.name
                            ));
                        }
                    }
                    shell.dirty = true;
                }
            }
            ShellAction::GarageClickBayCell(bay_idx, x, y) => {
                shell.garage.active_space_idx = bay_idx;
                let car = shell.current_vehicle(&catalog);
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(sp) = grid.spaces.get(bay_idx)
                {
                    if shell.garage.remove_at(&sp.name, x, y, &all_weapons) {
                        play_shell_sfx(
                            &mut commands,
                            audio_bank.as_deref_mut(),
                            audio_assets.as_deref_mut(),
                            vfs.provider.as_ref(),
                            now_secs,
                            "listclick.wav",
                            0.8,
                        );
                        shell.status_message = Some(format!("Removed part from {}", sp.name));
                    } else if let Some(wp) = all_weapons.get(shell.garage.selected_part_idx) {
                        if shell.garage.try_place_under_click(
                            &grid.spaces,
                            sp,
                            wp,
                            x,
                            y,
                            &all_weapons,
                        ) {
                            let fit_wav = fit_sound(now_secs);
                            play_shell_sfx(
                                &mut commands,
                                audio_bank.as_deref_mut(),
                                audio_assets.as_deref_mut(),
                                vfs.provider.as_ref(),
                                now_secs,
                                fit_wav,
                                0.85,
                            );
                            shell.status_message =
                                Some(format!("Mounted {} in {}", wp.name, sp.name));
                        } else {
                            play_shell_sfx(
                                &mut commands,
                                audio_bank.as_deref_mut(),
                                audio_assets.as_deref_mut(),
                                vfs.provider.as_ref(),
                                now_secs,
                                "notfit.wav",
                                0.85,
                            );
                            shell.status_message = Some(format!(
                                "{} does not fit at ({x},{y}) in {}",
                                wp.name, sp.name
                            ));
                        }
                    }
                    shell.dirty = true;
                }
            }
            ShellAction::GarageAutoPlaceSelected => {
                let car = shell.current_vehicle(&catalog);
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(wp) = all_weapons.get(shell.garage.selected_part_idx)
                {
                    let mut mounted_in = None;
                    for sp in &grid.spaces {
                        if shell
                            .garage
                            .try_auto_place_in_grid(&grid.spaces, sp, wp, &all_weapons)
                        {
                            mounted_in = Some(sp.name.clone());
                            break;
                        }
                    }
                    if let Some(bname) = mounted_in {
                        play_shell_sfx(
                            &mut commands,
                            audio_bank.as_deref_mut(),
                            audio_assets.as_deref_mut(),
                            vfs.provider.as_ref(),
                            now_secs,
                            fit_sound(now_secs),
                            0.85,
                        );
                        shell.status_message = Some(format!("Mounted {} in {bname}", wp.name));
                    } else {
                        play_shell_sfx(
                            &mut commands,
                            audio_bank.as_deref_mut(),
                            audio_assets.as_deref_mut(),
                            vfs.provider.as_ref(),
                            now_secs,
                            "notfit.wav",
                            0.85,
                        );
                        shell.status_message = Some(format!("No open legal bay for {}", wp.name));
                    }
                    shell.dirty = true;
                }
            }
            ShellAction::GarageClearSpace => {
                let car = shell.current_vehicle(&catalog);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(sp) = grid.spaces.get(shell.garage.active_space_idx)
                {
                    shell
                        .garage
                        .placements
                        .retain(|p| !p.space_name.eq_ignore_ascii_case(&sp.name));
                    shell.garage.dirty_custom_vdf = true;
                    shell.dirty = true;
                }
            }
            ShellAction::GarageToggleCarInfo => {
                shell.car_info = !shell.car_info;
                shell.dirty = true;
            }
            ShellAction::GarageTogglePartInfo => {
                shell.part_info = !shell.part_info;
                shell.dirty = true;
            }
            ShellAction::GarageRestoreStock => {
                let car = shell.current_vehicle(&catalog);
                shell
                    .garage
                    .load_vehicle(&car, &catalog.garage, shell.lost_features);
                shell.status_message = Some(format!("Restored {} stock loadout.", car.name));
                shell.dirty = true;
            }
            ShellAction::GarageRevert => {
                if let Some(snap) = shell.garage_snapshot.clone() {
                    shell.garage = snap;
                    let vdf = shell.garage.vehicle_vdf.clone();
                    if let Some(i) = shell
                        .available_vehicles(&catalog)
                        .iter()
                        .position(|v| v.vdf.eq_ignore_ascii_case(&vdf))
                    {
                        shell.ia_vehicle_idx = i;
                    }
                    shell.status_message = Some("Reverted unsaved Garage changes.".to_string());
                    shell.dirty = true;
                }
            }
            ShellAction::GarageSaveVdf => {
                let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                let stem = car_vdf.trim_end_matches(".vdf");
                let filename = format!("{stem}_custom.vdf");
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Save Custom Interstate '82 Vehicle (.vdf)")
                        .set_file_name(&filename)
                        .add_filter("Vehicle Definition", &["vdf"]);
                    let what = PickedFor::SaveVdf {
                        filename,
                        text: vdf_text,
                    };
                    pending_actions.ask(what, move || dialog.save_file());
                }
                #[cfg(target_arch = "wasm32")]
                {
                    let payload = serde_json::json!({
                        "action": "download_vdf",
                        "filename": filename,
                        "content": vdf_text,
                    });
                    crate::wasm_request_host_action(&payload.to_string());
                    shell.status_message = Some(format!("Exported {filename} (.vdf)"));
                }
                shell.dirty = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::SaveVdf { filename, text }, path) => {
                match std::fs::write(&path, text.as_bytes()) {
                    Ok(()) => {
                        vfs.overlay.insert(&filename, text.into_bytes());
                        shell.status_message =
                            Some(format!("Saved custom VDF to {}", path.display()));
                    }
                    Err(e) => shell.status_message = Some(format!("Save VDF failed: {e}")),
                }
                shell.dirty = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::LoadVdf, path) => {
                match std::fs::read_to_string(&path) {
                    Ok(txt) => {
                        let vehicles = shell.available_vehicles(&catalog);
                        match shell.garage.load_from_vdf_text(
                            &txt,
                            &vehicles,
                            &catalog.garage,
                            shell.lost_features,
                        ) {
                            Ok((vidx, cname)) => {
                                shell.ia_vehicle_idx = vidx;
                                shell.status_message = Some(format!(
                                    "Loaded {} with {} part(s) from {}",
                                    cname,
                                    shell.garage.placements.len(),
                                    path.file_name()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("custom.vdf")
                                ));
                            }
                            Err(e) => {
                                shell.status_message = Some(format!("Load .VDF failed: {e}"));
                            }
                        }
                    }
                    Err(e) => {
                        shell.status_message = Some(format!("Read .VDF failed: {e}"));
                    }
                }
                shell.dirty = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::GameFolder, dir) => {
                let count = mount_i82_dir_into_overlay(&dir, &vfs.overlay, 0);
                catalog.arenas = scan_arenas(vfs.provider.as_ref());
                catalog.garage = build_garage_catalog(vfs.provider.as_ref(), Some(&dir));
                shell.game_dir = Some(dir.clone());
                shell.status_message = Some(format!(
                    "Mounted {} ({count} game/archive files)",
                    dir.display()
                ));
                shell.dirty = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::CustomMap, file) => {
                if let Ok(bytes) = std::fs::read(&file)
                    && let Some(name) = file.file_name().and_then(|n| n.to_str())
                {
                    vfs.overlay.insert(name, bytes);
                    if let Some(parent) = file.parent()
                        && let Ok(rd) = std::fs::read_dir(parent)
                    {
                        for ent in rd.flatten() {
                            let p = ent.path();
                            if p.is_file()
                                && let Some(en) = p.file_name().and_then(|n| n.to_str())
                                && is_i82_asset_filename(en)
                                && let Ok(b) = std::fs::read(&p)
                            {
                                vfs.overlay.insert_or_mount_zfs(en, b);
                            }
                        }
                    }
                    catalog.arenas = scan_arenas(vfs.provider.as_ref());
                    let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        name,
                        GameMode::KillFest,
                        Some(car_vdf),
                        Some(vdf_text),
                        Some(shell.ia_bots),
                        Some(shell.ia_skill),
                    );
                }
            }
            ShellAction::GarageDropPart {
                part,
                from,
                corners,
                under,
                off_car,
            } => {
                let car = shell.current_vehicle(&catalog);
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                if let Some(grid) = grid_for_vehicle(&catalog.garage, &car)
                    && let Some(wp) = all_weapons.get(part)
                {
                    let drop = shell.garage.drop_part(
                        &grid.spaces,
                        wp,
                        from,
                        &corners,
                        under,
                        off_car,
                        &all_weapons,
                    );
                    let (sound, message) = match drop {
                        PartDrop::Mounted(bay) => {
                            shell.garage.active_space_idx = bay;
                            let space = &grid.spaces[bay].name;
                            (
                                fit_sound(now_secs),
                                format!("Mounted {} in {space}", wp.name),
                            )
                        }
                        PartDrop::Removed => ("listclick.wav", format!("Removed {}", wp.name)),
                        PartDrop::NoFit => {
                            ("notfit.wav", format!("{} does not fit there", wp.name))
                        }
                        PartDrop::Nothing => continue,
                    };
                    play_shell_sfx(
                        &mut commands,
                        audio_bank.as_deref_mut(),
                        audio_assets.as_deref_mut(),
                        vfs.provider.as_ref(),
                        now_secs,
                        sound,
                        0.85,
                    );
                    shell.status_message = Some(message);
                    shell.dirty = true;
                }
            }
            ShellAction::GarageLoadVdf => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Load Custom Interstate '82 Vehicle (.vdf)")
                        .add_filter("Vehicle Definition", &["vdf", "VDF"]);
                    pending_actions.ask(PickedFor::LoadVdf, move || dialog.pick_file());
                }
                #[cfg(target_arch = "wasm32")]
                {
                    crate::wasm_request_host_action("pick_vdf");
                    shell.status_message = Some("Opening .VDF file picker...".to_string());
                }
                shell.dirty = true;
            }
            ShellAction::GarageCycleUpgrade(kind, d) => {
                let max_tier = match kind {
                    0 => catalog.garage.engine_tiers.len().saturating_sub(1),
                    1 => catalog.garage.transmission_tiers.len().saturating_sub(1),
                    2 => catalog.garage.suspension_tiers.len().saturating_sub(1),
                    _ => catalog.garage.brakes_tiers.len().saturating_sub(1),
                } as i32;
                let target = match kind {
                    0 => &mut shell.garage.engine,
                    1 => &mut shell.garage.transmission,
                    2 => &mut shell.garage.suspension,
                    _ => &mut shell.garage.brakes,
                };
                *target = (*target as i32 + d).clamp(0, max_tier.max(0)) as u32;
                let car = shell.current_vehicle(&catalog);
                let all_weapons = weapons_with_lost(&catalog.garage, shell.lost_features);
                // Shell 0x10034b4b: what the upgrade pushes out is only sold once it is paid for.
                let refused = (trip_build.as_ref())
                    .is_some_and(|before| shell.trip_refusal(before, &catalog).is_some());
                if !refused && let Some(grid) = grid_for_vehicle(&catalog.garage, &car) {
                    let removed = shell
                        .garage
                        .evict_locked_internal_parts(&grid.spaces, &all_weapons);
                    if !removed.is_empty() {
                        shell.status_message =
                            Some(format!("No room left for: {}.", removed.join(", ")));
                    }
                }
                shell.garage.dirty_custom_vdf = true;
                shell.dirty = true;
            }
            ShellAction::CreditsPage(d) => {
                let pages = credits_pages(shell, &catalog.garage.credits_lines)
                    .len()
                    .max(1) as i32;
                shell.credits_page = (shell.credits_page as i32 + d).rem_euclid(pages) as usize;
                shell.credits_by_hand = true;
                shell.dirty = true;
            }
            ShellAction::GarageEquipAndDrive => {
                if shell.has_launched_game
                    && active_sim
                        .as_deref()
                        .is_some_and(|s| s.session.mission_runtime.is_some())
                {
                    shell.status_message = Some(if shell.match_result.is_some() {
                        "The mission is over. Start a new game to drive this car.".to_string()
                    } else {
                        "You can't change cars during a mission.".to_string()
                    });
                    shell.dirty = true;
                    continue;
                }
                // Enforce all active multiplayer room rules (budget, weight class, weapon bans)
                // using the single shared `room_rule_violations` validator (Wave 210).
                if net.ws_connected
                    && let Some(why) = own_car_refused(&shell, &catalog, &net)
                {
                    shell.status_message = Some(why);
                    shell.dirty = true;
                    continue;
                }
                // The match takes the car when it starts; driving now would leave the others waiting.
                if net.ws_connected && (!shell.has_launched_game || shell.game_over()) {
                    let (vehicle, custom_vdf) = shell.current_loadout(&catalog);
                    net.send_ws_json(
                        serde_json::json!({
                            "type": "set_car",
                            "vehicle": vehicle,
                            "custom_vdf": custom_vdf,
                            "paint": shell.garage.paint,
                        })
                        .to_string(),
                    );
                    shell.screen = ShellScreen::Multiplayer;
                    shell.status_message =
                        Some("Your car is ready. The match starts from this room.".to_string());
                    shell.dirty = true;
                    continue;
                }
                let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                if shell.has_launched_game
                    && net.ws_connected
                    && let Some(sim) = active_sim.as_deref_mut()
                    && sim.session.mode_runtime.match_time > 15.0
                    && !sim.session.mode_runtime.match_over
                {
                    sim.next_build = Some(vdf_text);
                    sim.session
                        .push_helper("You get your new car at your next respawn.".to_string());
                    shell.open = false;
                    shell.dirty = true;
                    continue;
                }
                if shell.has_launched_game && active_sim.is_some() {
                    #[cfg(target_arch = "wasm32")]
                    {
                        // Wave 209 (P1-18): always route mid-game WebAssembly Garage/Paint/Chassis
                        // equips through `wasm_apply_custom_vdf` so missing `.cdf`/`.sbx`/`.tga`
                        // paint assets fetch on demand and hot-swap in place without reloading the arena.
                        crate::wasm_apply_custom_vdf(&vdf_text);
                        shell.open = false;
                        shell.dirty = true;
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    if let Some(sim) = active_sim.as_deref_mut() {
                        if sim
                            .session
                            .set_player_custom_vdf(&vdf_text, vfs.provider.as_ref())
                        {
                            sim.persisted_custom_vdf = Some(vdf_text);
                            shell.open = false;
                            shell.dirty = true;
                        } else {
                            let lvl = shell.active_level.clone();
                            let mode = shell.active_mode;
                            queue_arena_launch(
                                shell,
                                &mut pending,
                                &lvl,
                                mode,
                                Some(car_vdf),
                                Some(vdf_text),
                                Some(shell.ia_bots),
                                Some(shell.ia_skill),
                            );
                        }
                    }
                } else {
                    let lvl = shell.active_level.clone();
                    let mode = shell.active_mode;
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        &lvl,
                        mode,
                        Some(car_vdf),
                        Some(vdf_text),
                        Some(shell.ia_bots),
                        Some(shell.ia_skill),
                    );
                }
            }
            ShellAction::ChassisSetClassFilter(idx) => {
                shell.garage.chassis_class_filter = idx;
                shell.garage.chassis_page = 0;
                shell.dirty = true;
            }
            ShellAction::ChassisPage(d) => {
                let classes = ["All", "Small", "Medium", "Large", "Other", "Lost"];
                let wanted = classes
                    .get(shell.garage.chassis_class_filter)
                    .copied()
                    .unwrap_or("All");
                let count = shell
                    .available_vehicles(&catalog)
                    .iter()
                    .filter(|v| wanted == "All" || v.class.eq_ignore_ascii_case(wanted))
                    .count();
                let pages = count.div_ceil(10).max(1) as i32;
                shell.garage.chassis_page =
                    (shell.garage.chassis_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            ShellAction::ChassisSelectVehicle(vdf) => {
                let vehicles = shell.available_vehicles(&catalog);
                if let Some((i, car)) = vehicles
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.vdf.eq_ignore_ascii_case(&vdf))
                {
                    shell.ia_vehicle_idx = i;
                    shell
                        .garage
                        .load_vehicle(car, &catalog.garage, shell.lost_features);
                    shell.status_message = Some(format!("Selected chassis: {}", car.name));
                    shell.dirty = true;
                }
            }
            ShellAction::RepaintSelect(paint) => {
                shell.garage.paint = Some(paint.clone());
                shell.garage.dirty_custom_vdf = true;
                shell.status_message = Some(format!("Applied paint: {paint}"));
                shell.dirty = true;
            }
            ShellAction::RepaintExport => {
                let car = shell.current_vehicle(&catalog);
                let paint = shell.garage.paint.clone().or(car.paints.first().cloned());
                let found = paint.and_then(|p| Some((vfs.provider.read_bytes(&p).ok()?, p)));
                if let Some((bytes, paint)) = found {
                    let stem = paint.rsplit_once('.').map_or(paint.as_str(), |(s, _)| s);
                    let filename = format!("{stem}_mine.tga");
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let dialog = rfd::FileDialog::new()
                            .set_title("Save Paint Job (.tga)")
                            .set_file_name(&filename)
                            .add_filter("Picture", &["tga"]);
                        pending_actions
                            .ask(PickedFor::SavePaint(bytes), move || dialog.save_file());
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let payload = serde_json::json!({
                            "action": "download_paint",
                            "filename": filename,
                            "content": bytes.iter().map(|&b| char::from(b)).collect::<String>(),
                        });
                        crate::wasm_request_host_action(&payload.to_string());
                        shell.status_message = Some(format!("Exported {filename}"));
                    }
                } else {
                    shell.status_message = Some("This paint could not be read.".to_string());
                }
                shell.dirty = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::SavePaint(bytes), path) => {
                shell.status_message = Some(match std::fs::write(&path, bytes) {
                    Ok(()) => format!("Saved the paint to {}", path.display()),
                    Err(e) => format!("Saving the paint failed: {e}"),
                });
                shell.dirty = true;
            }
            ShellAction::RepaintImport => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Import Paint Job (256 x 256 pixels)")
                        .add_filter("Picture", &["tga", "TGA", "bmp", "BMP"]);
                    pending_actions.ask(PickedFor::Paint, move || dialog.pick_file());
                }
                #[cfg(target_arch = "wasm32")]
                crate::wasm_request_host_action("pick_paint");
            }
            #[cfg(not(target_arch = "wasm32"))]
            ShellAction::FilePicked(PickedFor::Paint, path) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        import_paint(shell, &mut catalog, &mut net, &vfs, &mut art, &file, &bytes);
                    }
                    Err(e) => {
                        shell.status_message = Some(format!("{file} could not be read: {e}"));
                        shell.dirty = true;
                    }
                }
            }
            ShellAction::LostToggleCredit => {
                shell.credit_line = !shell.has_credit();
                shell.credit_file = false;
                shell.dirty = true;
            }
            ShellAction::LostToggleNightShine => {
                shell.night_shine = !shell.night_shine;
                shell.dirty = true;
            }
            ShellAction::LostToggleThoughts => {
                shell.bot_thoughts = !shell.bot_thoughts;
                shell.dirty = true;
            }
            ShellAction::LostToggleMaster => {
                // The lists below change length, and the choices are positions in them.
                let before = shell.available_arenas(&catalog);
                shell.lost_features = !shell.lost_features;
                let arenas = shell.available_arenas(&catalog);
                let moved = |idx: usize| {
                    let id = &before.get(idx)?.0;
                    arenas.iter().position(|(a, _)| a.eq_ignore_ascii_case(id))
                };
                shell.ia_arena_idx = moved(shell.ia_arena_idx).unwrap_or(0);
                shell.host_arena_idx = moved(shell.host_arena_idx).unwrap_or(0);
                let vehicles = shell.available_vehicles(&catalog);
                match vehicles
                    .iter()
                    .position(|v| v.vdf.eq_ignore_ascii_case(&shell.garage.vehicle_vdf))
                {
                    Some(i) => shell.ia_vehicle_idx = i,
                    None => shell.select_default_vehicle(&catalog),
                }
                if let Some(bank) = audio_bank.as_deref_mut() {
                    bank.lost_features_audio = shell.lost_features;
                }
                shell.status_message = Some(if shell.lost_features {
                    "Lost Features unlocked across Garage, Chassis, Instant Action & Audio!"
                        .to_string()
                } else {
                    "Lost Features OFF (strict 1:1 retail stock mode).".to_string()
                });
                shell.dirty = true;
            }
            ShellAction::LostLaunchVehicle(vdf) => {
                // Borrowed for this drive only: the switch and the garage stay as they are.
                let switch = std::mem::replace(&mut shell.lost_features, true);
                let (picked, own) = (shell.ia_vehicle_idx, shell.garage.clone());
                let vehicles = shell.available_vehicles(&catalog);
                if let Some((i, car)) = vehicles
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.vdf.eq_ignore_ascii_case(vdf))
                {
                    shell.ia_vehicle_idx = i;
                    shell
                        .garage
                        .load_vehicle(car, &catalog.garage, shell.lost_features);
                }
                let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                if !switch {
                    shell.lost_features = false;
                    shell.ia_vehicle_idx = picked;
                    shell.garage = own;
                }
                queue_arena_launch(
                    shell,
                    &mut pending,
                    "m10",
                    GameMode::KillFest,
                    Some(car_vdf),
                    Some(vdf_text),
                    Some(2),
                    Some(1),
                );
            }
            ShellAction::LostLaunchOrphanVault => {
                // Borrowed for this drive only: the switch and the garage stay as they are.
                let switch = std::mem::replace(&mut shell.lost_features, true);
                let (picked, own) = (shell.ia_vehicle_idx, shell.garage.clone());
                let vehicles = shell.available_vehicles(&catalog);
                if let Some((i, car)) = vehicles
                    .iter()
                    .enumerate()
                    .find(|(_, v)| v.vdf.eq_ignore_ascii_case("lostbike.vdf"))
                {
                    shell.ia_vehicle_idx = i;
                    shell
                        .garage
                        .load_vehicle(car, &catalog.garage, shell.lost_features);
                }
                let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                if !switch {
                    shell.lost_features = false;
                    shell.ia_vehicle_idx = picked;
                    shell.garage = own;
                }
                queue_arena_launch(
                    shell,
                    &mut pending,
                    "m07a",
                    GameMode::KillFest,
                    Some(car_vdf),
                    Some(vdf_text),
                    Some(0),
                    Some(1),
                );
            }
            ShellAction::LostPlayAudioClip(clip) => {
                shell.status_message = Some(format!("Playing lost audio clip: {clip}"));
                play_shell_sfx(
                    &mut commands,
                    audio_bank.as_deref_mut(),
                    audio_assets.as_deref_mut(),
                    vfs.provider.as_ref(),
                    now_secs,
                    &clip,
                    0.85,
                );
                shell.dirty = true;
            }
            ShellAction::LostAudioPage(d) => {
                let pages = catalog
                    .lost_audio_clips
                    .len()
                    .div_ceil(LOST_AUDIO_PER_PAGE)
                    .max(1) as i32;
                shell.lost_audio_page =
                    (shell.lost_audio_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            ShellAction::LostArtPage(d) => {
                let pages = ui::LOST_ART.len() as i32;
                shell.lost_art_page = (shell.lost_art_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            ShellAction::SoundtrackOpen => {
                shell.options_tab = ui::SOUNDTRACK_TAB;
                shell.screen = ShellScreen::Options;
                shell.dirty = true;
            }
            ShellAction::SoundtrackPlay(track) => {
                let file = format!("track{track:02}.ogg");
                shell.soundtrack = if shell.soundtrack == Some(track) {
                    None
                } else if cfg!(target_arch = "wasm32") || vfs.provider.exists(&file) {
                    Some(track)
                } else {
                    shell.status_message =
                        Some(format!("{file} is not in the game folder (MUSIC)"));
                    None
                };
                shell.dirty = true;
            }
            ShellAction::OptionsSetTab(t) => {
                shell.options_tab = t;
                shell.rebinding_pad = None;
                shell.dirty = true;
            }
            ShellAction::OptionsCyclePreset => {
                let next = GraphicsPreset::from_config(&render_cfg).next();
                next.apply(&mut render_cfg);
                if next == GraphicsPreset::Classic1999 {
                    render_cfg.car_shine = true;
                    render_cfg.water_reflections = true;
                    shell.particle_detail = 1.0;
                    if let Some(flare) = lens_flare.as_deref_mut() {
                        flare.enabled = true;
                    }
                    if let Some(sim) = active_sim.as_deref_mut() {
                        sim.session.world.particle_detail = 1.0;
                    }
                }
                let later = from_next_load(shell, &net, active_sim.as_deref());
                shell.status_message = Some(format!("Graphics preset: {}{later}", next.label()));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleRealism(bits) => {
                let toggled = render_cfg.realism.bits() ^ bits;
                render_cfg.realism = RealismOptions::from_bits(toggled);
                let later = from_next_load(shell, &net, active_sim.as_deref());
                if !later.is_empty() {
                    shell.status_message = Some(format!("Realism changed{later}"));
                }
                shell.dirty = true;
            }
            ShellAction::OptionsToggleFog => {
                render_cfg.authentic_1999_fog = !render_cfg.authentic_1999_fog;
                shell.status_message = Some(format!(
                    "Authentic 1999 Fog: {}",
                    if render_cfg.authentic_1999_fog {
                        "ON"
                    } else {
                        "OFF"
                    }
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleLongView => {
                render_cfg.long_view = !render_cfg.long_view;
                shell.dirty = true;
            }
            ShellAction::OptionsToggleMirror => {
                if let Some(m) = mirror.as_deref_mut() {
                    m.0 = !m.0;
                }
                shell.dirty = true;
            }
            ShellAction::OptionsToggleCarShine => {
                render_cfg.car_shine = !render_cfg.car_shine;
                let later = from_next_load(shell, &net, active_sim.as_deref());
                shell.status_message = Some(format!(
                    "Vehicle Shine: {}{later}",
                    if render_cfg.car_shine { "ON" } else { "OFF" }
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleWaterReflections => {
                render_cfg.water_reflections = !render_cfg.water_reflections;
                shell.dirty = true;
            }
            ShellAction::OptionsToggleLensFlares => {
                if let Some(lf) = lens_flare.as_deref_mut() {
                    lf.enabled = !lf.enabled;
                }
                shell.dirty = true;
            }
            ShellAction::OptionsToggleHudHelpers => {
                if let Some(h) = hud_opts.as_deref_mut() {
                    h.show_helper_banners = !h.show_helper_banners;
                }
                shell.dirty = true;
            }
            ShellAction::OptionsToggleMute => {
                if let Some(b) = audio_bank.as_deref_mut() {
                    b.muted = !b.muted;
                }
                shell.dirty = true;
            }
            ShellAction::OptionsCycleSfxVol(delta) => {
                if let Some(b) = audio_bank.as_deref_mut() {
                    let pct = ((b.sfx_volume * 100.0).round() as i32 + delta).clamp(0, 100);
                    b.sfx_volume = pct as f32 / 100.0;
                    shell.status_message = Some(format!("SFX Volume: {pct}%"));
                }
                shell.dirty = true;
            }
            ShellAction::OptionsCycleSpeechVol(delta) => {
                if let Some(b) = audio_bank.as_deref_mut() {
                    let pct = ((b.speech_volume * 100.0).round() as i32 + delta).clamp(0, 100);
                    b.speech_volume = pct as f32 / 100.0;
                    shell.status_message = Some(format!("Speech Volume: {pct}%"));
                }
                shell.dirty = true;
            }
            ShellAction::OptionsCycleMusicVol(delta) => {
                if let Some(b) = audio_bank.as_deref_mut() {
                    let pct = ((b.music_volume * 100.0).round() as i32 + delta).clamp(0, 100);
                    b.music_volume = pct as f32 / 100.0;
                    shell.status_message = Some(format!("Music Volume: {pct}%"));
                }
                shell.dirty = true;
            }
            ShellAction::OptionsToggleProfanityVo => {
                shell.profanity_vo = !shell.profanity_vo;
                if let Some(sim) = active_sim.as_deref_mut() {
                    sim.session.profanity_vo = shell.profanity_vo;
                }
                shell.status_message = Some(format!(
                    "Uncut speech: {}",
                    if shell.profanity_vo { "ON" } else { "OFF" }
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsCycleTripSkill(d) => {
                shell.trip_skill = (shell.trip_skill as i32 + d).rem_euclid(3) as u8;
                shell.dirty = true;
            }
            ShellAction::OptionsToggleSubtitles => {
                shell.subtitles_enabled = !shell.subtitles_enabled;
                shell.status_message = Some(format!(
                    "Mission Subtitles / Captions: {}",
                    if shell.subtitles_enabled { "ON" } else { "OFF" }
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleBailOutDive => {
                shell.bail_out_dive = !shell.bail_out_dive;
                if let Some(sim) = active_sim.as_deref_mut() {
                    sim.session.bail_out_dive = shell.bail_out_dive;
                }
                shell.status_message = Some(format!(
                    "Bail-Out Dive: {}",
                    if shell.bail_out_dive { "ON" } else { "OFF" }
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleMouseSteering => {
                shell.mouse_steering = !shell.mouse_steering;
                shell.status_message = Some(
                    if shell.mouse_steering {
                        "Mouse Steering: ON. Move the mouse to steer, hold it still to go straight."
                    } else {
                        "Mouse Steering: OFF"
                    }
                    .into(),
                );
                shell.dirty = true;
            }
            ShellAction::OptionsCycleParticleDetail => {
                shell.particle_detail = if shell.particle_detail > 0.75 {
                    0.50
                } else if shell.particle_detail > 0.35 {
                    0.25
                } else {
                    1.0
                };
                if let Some(sim) = active_sim.as_deref_mut() {
                    sim.session.world.particle_detail = shell.particle_detail;
                }
                shell.status_message = Some(format!(
                    "Particle Detail: {}%",
                    (shell.particle_detail * 100.0).round() as u32
                ));
                shell.dirty = true;
            }
            ShellAction::OptionsToggleDebugOverlay => {
                if let Some(dbg) = dbg_overlay.as_deref_mut() {
                    dbg.enabled = !dbg.enabled;
                    shell.status_message = Some(format!(
                        "Debug Overlay [F9]: {}",
                        if dbg.enabled { "ON" } else { "OFF" }
                    ));
                } else {
                    #[cfg(target_arch = "wasm32")]
                    crate::wasm_request_host_action("toggle_debug");
                    shell.status_message = Some("Toggled Debug Overlay [F9].".into());
                }
                shell.dirty = true;
            }
            ShellAction::OptionsTestPoetry => {
                if !catalog.garage.poetry_clips.is_empty() {
                    let idx = shell.poetry_idx % catalog.garage.poetry_clips.len();
                    let clip = catalog.garage.poetry_clips[idx].clone();
                    shell.poetry_idx = (idx + 1) % catalog.garage.poetry_clips.len();
                    shell.status_message = Some(format!(
                        "Playing Taurus poetry #{}/{}: {clip}",
                        idx + 1,
                        catalog.garage.poetry_clips.len()
                    ));
                    #[cfg(target_arch = "wasm32")]
                    crate::wasm_push_vo_event(&clip, 0.85);
                    #[cfg(not(target_arch = "wasm32"))]
                    let speech = audio_bank.as_deref().map_or(0.65, |b| b.speech_volume);
                    #[cfg(not(target_arch = "wasm32"))]
                    play_shell_sfx(
                        &mut commands,
                        audio_bank.as_deref_mut(),
                        audio_assets.as_deref_mut(),
                        vfs.provider.as_ref(),
                        now_secs,
                        &format!("Data/VO/{clip}"),
                        0.85 * speech,
                    );
                } else {
                    shell.status_message = Some("Playing Taurus poetry [P]".to_string());
                }
                shell.dirty = true;
            }
            ShellAction::OptionsStartRebind(id) => {
                shell.rebinding_key = Some(id);
                shell.dirty = true;
            }
            ShellAction::OptionsStartPadRebind(job) => {
                shell.rebinding_pad = Some(job);
                shell.dirty = true;
            }
            ShellAction::OptionsAssignPad(button) => {
                // Start cancels, like Escape does for the keys.
                if let Some(job) = shell.rebinding_pad.take()
                    && usize::from(button) != crate::pad_map::START
                {
                    let other = shell.pad_map.assign(job, button);
                    let label = |job| JOBS.iter().find(|j| j.0 == job).map(|j| j.1);
                    let done = format!(
                        "{} is now on {}",
                        label(job).unwrap_or("That"),
                        button_name(button)
                    );
                    shell.status_message = Some(match other.and_then(label) {
                        Some(other) => format!("{done} (swapped with {other})"),
                        None => done,
                    });
                }
                shell.dirty = true;
            }
            ShellAction::OptionsResetPad => {
                shell.pad_map = PadMap::default();
                shell.rebinding_pad = None;
                shell.status_message = Some("Controller buttons are back to normal.".into());
                shell.dirty = true;
            }
            ShellAction::OptionsResetKeybinds => {
                shell.keybindings = KeyBindings::default();
                if let Some(sim) = active_sim.as_deref_mut() {
                    sim.keybindings = shell.keybindings.clone();
                }
                let unsaved = store_keybindings(shell);
                shell.status_message =
                    Some(unsaved.unwrap_or("Reset all 43 key bindings to WASD defaults.".into()));
                shell.dirty = true;
            }
            ShellAction::OptionsRetailKeybinds => {
                shell.keybindings = KeyBindings::retail_1999();
                if let Some(sim) = active_sim.as_deref_mut() {
                    sim.keybindings = shell.keybindings.clone();
                }
                let unsaved = store_keybindings(shell);
                shell.status_message = Some(
                    unsaved
                        .unwrap_or("Loaded 1999 Retail Numpad + Arrow Look key bindings.".into()),
                );
                shell.dirty = true;
            }
            ShellAction::OptionsKeybindPage(d) => {
                let pages = KEYBIND_LABELS.len().div_ceil(14).max(1) as i32;
                shell.keybind_page = (shell.keybind_page as i32 + d).rem_euclid(pages) as usize;
                shell.dirty = true;
            }
            ShellAction::OptionsApplyCheat => {
                let code = std::mem::take(&mut shell.cheat_input)
                    .trim()
                    .to_ascii_uppercase();
                if !code.is_empty() {
                    if let Some(sim) = active_sim.as_deref_mut() {
                        let res = crate::type_cheat(&mut sim.session, &code);
                        shell.status_message = Some(res);
                    } else {
                        shell.status_message =
                            Some(format!("Start a mission first to apply [{code}]"));
                    }
                    shell.dirty = true;
                }
            }
            ShellAction::PickLocalFolder => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Select Interstate '82 Game Folder or Addon Mod Dir");
                    pending_actions.ask(PickedFor::GameFolder, move || dialog.pick_folder());
                }
                #[cfg(target_arch = "wasm32")]
                {
                    crate::wasm_request_host_action("pick_folder");
                    shell.status_message = Some("Opening browser folder picker...".to_string());
                    shell.dirty = true;
                }
            }
            ShellAction::PickCustomMap => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let dialog = rfd::FileDialog::new()
                        .set_title("Select Custom Interstate '82 .msa Map")
                        .add_filter("Interstate '82 Arena", &["msa", "MSA"]);
                    pending_actions.ask(PickedFor::CustomMap, move || dialog.pick_file());
                }
                #[cfg(target_arch = "wasm32")]
                {
                    crate::wasm_request_host_action("pick_msa");
                    shell.status_message = Some("Opening custom .msa file picker...".to_string());
                    shell.dirty = true;
                }
            }
            ShellAction::ResultNextMission => {
                if let Some(next) = next_campaign_mission(&shell.active_level) {
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        next,
                        GameMode::KillFest,
                        None,
                        None,
                        None,
                        None,
                    );
                } else {
                    shell.trip_ending = i82_sim::catalog::TRIP_MISSIONS
                        .last()
                        .is_some_and(|m| m.0.eq_ignore_ascii_case(&shell.active_level));
                    shell.screen = ShellScreen::Credits;
                    shell.dirty = true;
                }
            }
            ShellAction::ResultRematch => {
                if net.ws_connected && net.is_host() {
                    net.send_ws_json(serde_json::json!({ "type": "restart_match" }).to_string());
                    shell.open = false;
                    shell.dirty = true;
                } else if net.ws_connected {
                    shell.status_message = Some("Only the host can restart an online match".into());
                    shell.dirty = true;
                } else if let Some(spec) = shell.last_launch.clone() {
                    queue_launch_spec(shell, &mut pending, spec);
                } else {
                    let (car_vdf, vdf_text) = shell.current_loadout(&catalog);
                    let lvl = shell.active_level.clone();
                    let mode = shell.active_mode;
                    queue_arena_launch(
                        shell,
                        &mut pending,
                        &lvl,
                        mode,
                        Some(car_vdf),
                        Some(vdf_text),
                        Some(shell.ia_bots),
                        Some(shell.ia_skill),
                    );
                }
            }
            ShellAction::TripCustomize => shell.open_trip_garage(&catalog),
            ShellAction::TripGarageLeave(buy) => shell.close_trip_garage(&catalog, buy),
            ShellAction::QuitApp if discard_ok => {
                exit.write(AppExit::Success);
            }
            ShellAction::QuitApp => {
                shell.discard_confirm = true;
                shell.status_message = Some(
                    "Are you sure you want to exit Interstate '82? Press again to exit.".into(),
                );
                shell.dirty = true;
            }
        }
        if let Some(before) = trip_build
            && let Some(why) = shell.trip_refusal(&before, &catalog)
        {
            shell.garage = before;
            shell.status_message = Some(why.into());
            shell.dirty = true;
        }
        if shell.trip_garage.is_some()
            && !matches!(shell.screen, ShellScreen::Garage | ShellScreen::Repaint)
        {
            shell.close_trip_garage(&catalog, false);
        }
        if let Err(err) = persist_shell_settings(
            shell,
            &catalog,
            &net,
            &render_cfg,
            hud_opts.as_deref(),
            mirror.as_deref(),
            lens_flare.as_deref(),
            audio_bank.as_deref(),
        ) {
            shell.status_message = Some(err);
            shell.dirty = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn shell_net_and_art_poll_system(
    time: Res<Time>,
    mut images: ResMut<Assets<Image>>,
    mut art: ResMut<ShellArtCache>,
    mut catalog: ResMut<ShellCatalogRes>,
    mut net: ResMut<ShellNetClient>,
    mut shell: Option<ResMut<ShellState>>,
    mut pending: ResMut<PendingSceneReload>,
    mut active_sim: Option<ResMut<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    mut catalog_retry: Local<(Option<f32>, u32)>,
) {
    if let Some(wait) = catalog_retry.0.as_mut() {
        *wait -= time.delta_secs();
        if shell
            .as_ref()
            .is_some_and(|s| s.screen == ShellScreen::Garage)
        {
            *wait = wait.min(1.0);
        }
        if *wait <= 0.0 {
            catalog_retry.0 = None;
            net.fetch_remote_catalog();
        }
    }
    if art.poll_async_uploads(&mut images)
        && let Some(sh) = shell.as_deref_mut()
    {
        sh.dirty = true;
    }

    net.paints.take_arrived(&vfs.overlay);
    #[cfg(target_arch = "wasm32")]
    if let Some(sh) = shell.as_deref_mut()
        && let Some((file, bytes)) = crate::wasm_take_imported_paint()
    {
        import_paint(sh, &mut catalog, &mut net, &vfs, &mut art, &file, &bytes);
    }

    net.rejoin_when_due(time.elapsed_secs_f64());
    let events = net.drain_events();
    if !events.is_empty() {
        for ev in events {
            match ev {
                NetEvent::RoomsLoaded(rooms) => {
                    net.rooms = rooms;
                    net.rooms_loading = false;
                    net.last_error = None;
                }
                NetEvent::RoomsError(err) => {
                    net.rooms_loading = false;
                    net.last_error = Some(err);
                }
                NetEvent::RoomCreated { room_id, name } => {
                    if let Some(sh) = shell.as_deref_mut() {
                        // Your own room asks for its password like any other.
                        sh.join_password = sh.host_password.trim().to_string();
                        let arenas = sh.available_arenas(&catalog);
                        let arena = arenas
                            .get(sh.host_arena_idx % arenas.len().max(1))
                            .map(|a| a.0.clone())
                            .unwrap_or_else(|| "m10".to_string());
                        let mode =
                            ONLINE_GAME_MODES[sh.host_mode_idx % ONLINE_GAME_MODES.len()].slug();
                        let pkt = build_join_packet_json(sh, &catalog, &room_id, &arena, mode);
                        net.connect_ws(pkt);
                        sh.status_message = Some(format!("Created & joining room '{name}'"));
                    }
                }
                NetEvent::RoomCreateError(err) => {
                    net.last_error = Some(err.clone());
                    if let Some(sh) = shell.as_deref_mut() {
                        sh.status_message = Some(format!("Create room failed: {err}"));
                    }
                }
                NetEvent::CatalogLoaded(cat) => {
                    if !cat.lost_audio_clips.is_empty() && catalog.lost_audio_clips.is_empty() {
                        catalog.lost_audio_clips = cat.lost_audio_clips.clone();
                    }
                    catalog.garage = *cat;
                    catalog.loaded = true;
                    if let Some(sh) = shell.as_deref_mut()
                        && sh.garage.placements.is_empty()
                    {
                        let has_explicit = ShellPersistedSettings::load(sh.game_dir.as_ref())
                            .and_then(|s| s.variant_idx)
                            .is_some();
                        restore_or_default_vehicle(sh, &catalog, has_explicit);
                    }
                }
                NetEvent::CatalogError(err) => {
                    // Both lists can fail at once; one retry asks for both again.
                    if catalog_retry.0.is_none() {
                        catalog_retry.1 += 1;
                        catalog_retry.0 = Some((3.0 * catalog_retry.1 as f32).min(30.0));
                    }
                    let err = format!("{err}. Trying again...");
                    net.last_error = Some(err.clone());
                    if let Some(sh) = shell.as_deref_mut() {
                        sh.status_message = Some(err);
                    }
                }
                NetEvent::ArenasLoaded(arenas) => {
                    catalog.arenas = arenas;
                }
                NetEvent::WsOpened => {
                    net.ws_connected = true;
                }
                NetEvent::WsClosed(reason) => {
                    let rejoin = net.plan_rejoin(time.elapsed_secs_f64());
                    let reason = net.refused.take().unwrap_or(reason);
                    if net.local_peer_id.is_some()
                        && let Some(sim) = active_sim.as_deref_mut()
                    {
                        let line = if rejoin.is_some() {
                            "Connection lost. Joining again...".to_string()
                        } else {
                            format!("Connection to the other players lost: {reason}")
                        };
                        sim.session.push_feed(line);
                    }
                    leave_multiplayer(&mut net, active_sim.as_deref_mut());
                    if rejoin.is_some()
                        && let Some(sim) = active_sim.as_deref_mut()
                    {
                        sim.mp_status = "CONNECTION LOST, JOINING AGAIN".to_string();
                    }
                    net.last_error = Some(reason.clone());
                    if let Some(sh) = shell.as_deref_mut() {
                        let again = if rejoin.is_some() {
                            " Joining again..."
                        } else {
                            ""
                        };
                        sh.status_message = Some(format!("MP disconnected: {reason}{again}"));
                    }
                    net.rejoin = rejoin;
                }
                NetEvent::WsMessage(raw) => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&raw) {
                        handle_ws_packet(
                            &v,
                            time.elapsed_secs_f64(),
                            &mut net,
                            shell.as_deref_mut(),
                            &catalog,
                            &mut pending,
                            active_sim.as_deref_mut(),
                            vfs.provider.as_ref(),
                        );
                    }
                }
            }
        }
        if let Some(sh) = shell.as_deref_mut() {
            sh.dirty = true;
        }
    }

    #[cfg(target_arch = "wasm32")]
    if let Some((fname, txt)) = crate::wasm_take_imported_vdf()
        && let Some(sh) = shell.as_deref_mut()
    {
        let vehicles = sh.available_vehicles(&catalog);
        match sh
            .garage
            .load_from_vdf_text(&txt, &vehicles, &catalog.garage, sh.lost_features)
        {
            Ok((vidx, cname)) => {
                sh.ia_vehicle_idx = vidx;
                sh.status_message = Some(format!(
                    "Loaded {cname} with {} part(s) from {fname}",
                    sh.garage.placements.len()
                ));
            }
            Err(e) => {
                sh.status_message = Some(format!("Load {fname} failed: {e}"));
            }
        }
        sh.dirty = true;
    }

    #[cfg(target_arch = "wasm32")]
    if let Some(map_name) = crate::wasm_take_custom_map_launch()
        && let Some(sh) = shell.as_deref_mut()
    {
        catalog.arenas = scan_arenas(vfs.provider.as_ref());
        let (car_vdf, vdf_text) = sh.current_loadout(&catalog);
        queue_arena_launch(
            sh,
            &mut pending,
            &map_name,
            sh.active_mode,
            Some(car_vdf),
            Some(vdf_text),
            Some(sh.ia_bots),
            Some(sh.ia_skill),
        );
    }

    if let Some(sh) = shell.as_deref_mut()
        && sh.loading_level.is_some()
    {
        #[cfg(target_arch = "wasm32")]
        {
            let p = crate::wasm_loading_progress();
            if (p - sh.loading_progress).abs() > 0.01 {
                sh.loading_progress = p.max(sh.loading_progress);
                sh.dirty = true;
            }
        }
    }

    // The loader clears `loading_level` itself, so the new session carries its own flag.
    if let (Some(sh), Some(sim)) = (shell.as_deref_mut(), active_sim.as_deref_mut())
        && sim.fresh
        && pending.next_level.is_none()
    {
        sim.fresh = false;
        sim.chase_distance = sh.chase_distance;
        #[cfg(target_arch = "wasm32")]
        if let n @ 1.. = crate::wasm_failed_downloads() {
            sim.session.push_feed(format!(
                "{n} files failed to download. Launch again to retry them."
            ));
        }
        sh.prev_match_over = sim.session.mode_runtime.match_over;
        sh.dirty = true;
        if sim.session.mission_runtime.is_some() {
            sim.session
                .set_trip_cash(sh.trip_launch_cash(&sh.active_level));
        } else if !sh.player_name.trim().is_empty() {
            sim.session.set_local_driver_name(&sh.player_name);
        }
        if let Some(pid) = net.local_peer_id {
            net.in_match = true;
            sim.session.set_local_peer_id(Some(pid));
            sim.session.set_local_driver_name(&sh.player_name);
            sim.mp_status = format!("MP: {}", net.current_room_name);
            sim.session.mp_auto_respawn = net.room_auto_respawn;
            sim.session
                .set_match_options(net.room_time_limit_min, net.room_potato_timer_sec);
            sim.session.set_condition_limit(net.room_condition_limit);
            sim.session.set_team_count(net.room_team_count);
            sim.session.set_low_gravity(net.room_low_gravity());
            sim.session.set_lost_weather(net.room_weather());
            crate::apply_local_team_and_relocate(&mut sim.session, net.local_team);
            sim.session
                .place_for_match(net.place_in_room(), net.place_in_team());
            sim.session.set_mp_ai_config(
                net.room_ai_bots,
                net.room_ai_difficulty,
                net.is_host(),
                vfs.provider.as_ref(),
            );
        }
        if let Some(wounds) = net.wounds.take()
            && let Some(i) = sim.session.player_vehicle_index()
        {
            sim.session.vehicles[i].suffer(wounds);
        }
        for prop_id in net.pending_broken_props.drain(..) {
            sim.session.apply_remote_prop_broken(prop_id, Vec3::ZERO);
            sim.old_ruins.props.insert(prop_id);
        }
        for (prop_id, hurt) in net.pending_hurt_props.drain(..) {
            sim.session.hear_prop_hurt(prop_id, hurt);
        }
        for (owner, kind, pos, radius, damage, life) in net.pending_hazards.drain(..) {
            sim.session
                .spawn_remote_hazard_with_ttl(owner, kind, pos, radius, damage, life);
        }
        let pending_vdfs: Vec<(u32, String)> = net.pending_remote_custom_vdfs.drain().collect();
        for (peer_id, vdf_text) in pending_vdfs {
            let _ = sim
                .session
                .set_remote_custom_vdf(peer_id, &vdf_text, vfs.provider.as_ref());
        }
    }

    if let Some((succeeded, quip)) = crate::take_mission_result()
        && let Some(sh) = shell.as_deref_mut()
    {
        let next = next_campaign_mission(&sh.active_level);
        let mut pay = None;
        if succeeded {
            // Going back into it would pay for the mission twice.
            sh.moment = None;
            if let Some(saved) = ShellPersistedSettings::changed_elsewhere() {
                sh.adopt_progress(saved);
            }
            let code = sh.active_level.to_ascii_lowercase();
            if !sh
                .completed_missions
                .iter()
                .any(|m| m.eq_ignore_ascii_case(&code))
            {
                sh.completed_missions.push(code);
            }
            if let Some(sim) = active_sim.as_deref() {
                pay = sh.bank_mission(&sim.session, vfs.provider.as_ref(), &catalog);
            }
            sh.last_trip_mission =
                trip_place_after(sh.last_trip_mission.as_deref(), &sh.active_level);
            if pay.is_some() {
                sh.keep_trip_checkpoint();
            }
            let mut saved = ShellPersistedSettings::load(sh.game_dir.as_ref()).unwrap_or_default();
            saved.completed_missions = sh.completed_missions.clone();
            saved.last_trip_mission = sh.last_trip_mission.clone();
            saved.trip_cash = sh.trip_cash;
            saved.trip_car = sh.trip_car.clone();
            saved.trip_checkpoints = sh.trip_checkpoints.clone();
            if let Err(err) = saved.save(sh.game_dir.as_ref()) {
                sh.status_message = Some(err);
            }
        }
        sh.match_result = Some(MatchResultSummary::Mission {
            level: sh.active_level.clone(),
            succeeded,
            quip,
            pay,
            next_level: next,
        });
        // A training tape leads back to the choice of tapes (shell 0x1000eea0).
        sh.screen = if matches!(sh.active_level.to_ascii_lowercase().as_str(), "a01" | "a02") {
            ShellScreen::Training
        } else {
            ShellScreen::MatchResult
        };
        sh.open = true;
        sh.dirty = true;
    }

    if let (Some(sh), Some(sim)) = (shell.as_deref_mut(), active_sim.as_deref())
        && sh.loading_level.is_none()
    {
        // An online level can replace a finished mission without a launch from this menu.
        if net.ws_connected
            && sim.session.mission_runtime.is_none()
            && matches!(sh.match_result, Some(MatchResultSummary::Mission { .. }))
        {
            sh.match_result = None;
        }
        // The next online match has begun.
        if matches!(
            sh.match_result,
            Some(MatchResultSummary::Arena { is_mp: true, .. })
        ) && !sim.session.mode_runtime.match_over
        {
            sh.match_result = None;
            if sh.screen == ShellScreen::MatchResult {
                sh.screen = ShellScreen::Main;
                sh.open = false;
            }
            sh.dirty = true;
        }
        // Retail 0x100d8768..0x100d9881: honor the 20.0 s post-match celebration window
        // (skippable anytime with [Enter]) by opening MatchResult on `match_exit_due()`.
        let exit_due = sim.session.mission_runtime.is_none()
            && (sim.results_now || sim.session.mode_runtime.match_exit_due());
        if exit_due && !sh.prev_match_over {
            let rows = build_arena_result_rows(&sim.session);
            let me = sh.player_name.trim().to_string();
            standings::record(&mut sh.standings, &rows, &me);
            sh.match_result = Some(MatchResultSummary::Arena {
                level: sh.active_level.clone(),
                mode_label: sim.session.mode_runtime.mode.label().to_string(),
                banner: sim.session.mode_runtime.status_banner.clone(),
                rows,
                is_mp: net.ws_connected,
            });
            sh.screen = ShellScreen::MatchResult;
            sh.open = true;
            sh.dirty = true;
        }
        sh.prev_match_over = exit_due;
    }

    let outbound_packets = crate::drain_outbound_mp_json();
    if net.ws_connected {
        for raw in outbound_packets {
            net.send_ws_json(raw);
        }
    }

    // P3-1: Automatically expire status toast banners after 4.5 seconds so stale notices
    // never linger permanently across menus (re-arms whenever status_message changes).
    if let Some(sh) = shell.as_deref_mut() {
        if sh.open
            && sh.screen == ShellScreen::Main
            && let Some(note) = state::UNREADABLE
                .lock()
                .expect("unreadable settings")
                .take()
        {
            sh.status_message = Some(note);
            sh.dirty = true;
        }
        if sh.status_message != sh.last_status_message {
            sh.last_status_message = sh.status_message.clone();
            // Long enough to read: about 15 characters a second.
            sh.status_message_ttl = (sh.status_message.as_ref())
                .map_or(0., |said| (said.chars().count() as f32 / 15.).max(4.5));
        } else if sh.status_message.is_some() {
            sh.status_message_ttl -= time.delta_secs();
            if sh.status_message_ttl <= 0.0 {
                sh.status_message = None;
                sh.last_status_message = None;
                sh.status_message_ttl = 0.0;
                sh.dirty = true;
            }
        }
    }

    if net.ws_connected {
        net.rtt_ping_accum += time.delta_secs();
        if net.rtt_ping_accum >= 3.0 {
            net.rtt_ping_accum = 0.0;
            let now_ms = (time.elapsed_secs_f64() * 1000.0) as u64;
            net.send_ws_json(serde_json::json!({ "type": "ping", "ts_ms": now_ms }).to_string());
        }
    }

    // Each player's shots count on everybody's copy of a window.
    net.hurt_accum += time.delta_secs();
    if net.ws_connected
        && net.in_match
        && net.hurt_accum >= 0.2
        && pending.next_level.is_none()
        && shell.as_ref().is_none_or(|sh| sh.loading_level.is_none())
        && let Some(sim) = active_sim.as_deref_mut()
        && !sim.session.world.prop_hurts.is_empty()
    {
        net.hurt_accum = 0.0;
        let props: Vec<(u32, f32)> = sim.session.world.prop_hurts.drain().collect();
        for part in props.chunks(64) {
            net.send_ws_json(serde_json::json!({"type": "hurt_props", "props": part}).to_string());
        }
    }

    if net.ws_connected
        && net.in_match
        && pending.next_level.is_none()
        && shell.as_ref().is_none_or(|sh| sh.loading_level.is_none())
        && let Some(sim) = active_sim.as_deref()
        && let Some((pidx, player)) = sim
            .session
            .player_vehicle_index()
            .and_then(|i| sim.session.vehicles.get(i).map(|v| (i, v)))
            .or_else(|| sim.session.vehicles.first().map(|v| (0, v)))
    {
        net.state_send_accum += time.delta_secs();
        if net.state_send_accum >= 0.05 && !net.upload_is_behind() {
            net.state_send_accum = 0.0;
            let pos = player.position;
            let rot = player.rotation;
            let vel = player.velocity;
            let on_foot = sim.session.player_control == i82_sim::pedestrian::ControlMode::OnFoot;
            let ped = &sim.session.pedestrian;
            let flags = player.wire_flags();
            let bots = if net.is_host() {
                sim.session.mp_bot_poses()
            } else {
                Vec::new()
            };
            // Parked cars stand still, so they need not go out twenty times a second.
            net.parked_accum += 0.05;
            let parked = net.is_host().then(|| sim.session.mp_parked_poses());
            let parked = parked.filter(|cars| {
                let moves = |v: [f32; 3]| Vec3::from(v).length_squared() > 0.01;
                net.parked_accum >= 0.5 || cars.iter().any(|c| moves(c.vel))
            });
            if parked.is_some() {
                net.parked_accum = 0.0;
            }
            let turret_yaw = sim
                .session
                .vehicle_weapons
                .get(pidx)
                .and_then(|ws| ws.iter().find(|w| w.turreted).map(|w| w.turret_yaw))
                .unwrap_or(0.0);
            let wheel_blown: u8 = player
                .wheel_blown
                .iter()
                .enumerate()
                .fold(0u8, |acc, (i, &b)| acc | if b { 1 << i } else { 0 });
            let ped_anim = ped.wire_anim();
            let own_paint = player.spec.paint_override.as_deref().unwrap_or_default();
            let shared = paint_for_others(&mut net, &catalog, vfs.provider.as_ref(), own_paint);
            // P1-19 + Wave 202: Only attach the full multi-KB custom_vdf payload when it changed,
            // when room peer membership changed, or every 5 seconds as a lightweight keepalive.
            // Transitioning Some(_) -> None sends Some("") (explicit clear token per mp.rs Wave 86B).
            net.vdf_keepalive_accum += 0.05;
            // Other players must not see this player's own build on a car borrowed in the arena.
            let custom_vdf = sim
                .persisted_custom_vdf
                .as_deref()
                .filter(|_| player.own_build)
                .or(player.build_text.as_deref());
            let renamed = shared
                .as_deref()
                .and_then(|name| Some(custom_vdf?.replace(own_paint, name)));
            let custom_vdf = renamed.as_deref().or(custom_vdf);
            let (custom_vdf_wire, sent_update) = next_outbound_custom_vdf(
                custom_vdf,
                net.last_sent_custom_vdf.as_deref(),
                net.peers.len(),
                net.last_sent_vdf_peer_count,
                net.vdf_keepalive_accum,
            );
            if sent_update {
                net.last_sent_custom_vdf = custom_vdf.map(str::to_owned);
                net.last_sent_vdf_peer_count = net.peers.len();
                net.vdf_keepalive_accum = 0.0;
            }
            let pkt = serde_json::json!({
                "type": "state",
                "pos": [pos.x, pos.y, pos.z],
                "rot": [rot.x, rot.y, rot.z, rot.w],
                "vel": [vel.x, vel.y, vel.z],
                "destroyed": player.destroyed,
                "vehicle": player.spec.vdf_file,
                "custom_vdf": custom_vdf_wire,
                "paint": shared.as_deref().unwrap_or(own_paint),
                "on_foot": on_foot,
                "ped_pos": [ped.position.x, ped.position.y, ped.position.z],
                "ped_yaw": ped.yaw,
                "ped_vel": [ped.velocity.x, ped.velocity.y, ped.velocity.z],
                "ped_grounded": ped.grounded,
                "ped_anim": ped_anim,
                "steer": player.steer_angle,
                "flags": flags,
                "wheel_blown": wheel_blown,
                "ping_ms": net.last_rtt_ms,
                "health": player.internal,
                "armor": player.armor,
                "max_armor": player.spec.max_armor,
                "max_internal": player.spec.max_internal,
                "engine_running": player.engine_running,
                "rpm": player.rpm.round(),
                "turret_yaw": turret_yaw,
                "turrets": sim.session.turret_angles(player.id),
                "ang_vel": [player.angular_velocity.x, player.angular_velocity.y, player.angular_velocity.z],
                "selected_weapon": sim.session.selected_weapon.min(255) as u8,
                "seeking": sim.session.player_seeking(),
                "magnet": sim.session.player_magnet(),
                "darts": sim.session.player_darts(),
                "wheels": player.wire_wheels(),
                "regen": player.is_regenerating().then_some(true),
                "touched": sim.session.touched(),
                "parked": parked,
                "bots": bots,
            });
            net.send_ws_json(pkt.to_string());
        }
        net.ping_accum += time.delta_secs();
        if net.ping_accum >= 0.25 {
            net.ping_accum = 0.0;
            if net.is_host() && !sim.session.remote_vehicle_ids.is_empty() {
                net.send_ws_json(crate::build_mode_sync_packet_json(&sim.session));
            }
        }
    }
}

fn ask_for_paint(
    net: &mut ShellNetClient,
    file: &serde_json::Value,
    vfs: &dyn i82_vfs::VfsProvider,
) {
    if let Some(name) = file.get("name").and_then(|n| n.as_str())
        && let Some(url) = net.room_files_url()
    {
        net.paints.ask_for(name, &url, vfs);
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_ws_packet(
    v: &serde_json::Value,
    elapsed_secs: f64,
    net: &mut ShellNetClient,
    shell: Option<&mut ShellState>,
    catalog: &ShellCatalogRes,
    pending: &mut PendingSceneReload,
    active_sim: Option<&mut ActiveSim>,
    vfs: &dyn i82_vfs::VfsProvider,
) {
    let ty = v.get("type").and_then(|s| s.as_str()).unwrap_or("");
    let loading = pending.next_level.is_some()
        || shell.as_ref().is_some_and(|sh| sh.loading_level.is_some())
        || active_sim.as_ref().is_none_or(|sim| sim.fresh);
    match ty {
        "welcome" => {
            let token = v.get("mod_token").and_then(|t| t.as_str());
            net.resume_token = token.map(str::to_string);
            let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let hpid = v.get("host_peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let room = v
                .get("room")
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .to_string();
            let room_name = v
                .get("room_name")
                .and_then(|s| s.as_str())
                .unwrap_or(&room)
                .to_string();
            let arena = v
                .get("arena")
                .and_then(|s| s.as_str())
                .unwrap_or("m10")
                .to_string();
            let mode_str = v
                .get("mode")
                .and_then(|s| s.as_str())
                .unwrap_or("ctt")
                .to_string();
            let sync_launch = v
                .get("sync_launch")
                .and_then(|b| b.as_bool())
                .unwrap_or(false);
            let team = v.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let ai_bots = v.get("ai_bots").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
            let ai_difficulty = v.get("ai_difficulty").and_then(|x| x.as_u64()).unwrap_or(1) as u8;
            let team_count = v.get("team_count").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
            let restrict_flags: Vec<String> = v
                .get("restrict_flags")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();

            net.local_peer_id = Some(pid);
            net.in_match = false;
            // A line that drops must not be a free repair.
            net.wounds = net
                .rejoin
                .take()
                .and(active_sim.as_deref())
                .and_then(|sim| {
                    let i = sim.session.player_vehicle_index()?;
                    sim.session.vehicles[i].wounds()
                });
            net.host_peer_id = Some(hpid);
            net.current_room_id = Some(room);
            net.paints.enter_room();
            for file in v
                .get("mods")
                .and_then(|m| m.as_array())
                .into_iter()
                .flatten()
            {
                ask_for_paint(net, file, vfs);
            }
            net.current_room_name = room_name.clone();
            net.current_arena = arena.clone();
            net.current_mode = mode_str.clone();
            net.room_ai_bots = ai_bots;
            net.room_ai_difficulty = ai_difficulty;
            net.room_team_count = team_count;
            net.room_restrict_flags = restrict_flags;
            net.take_setup(v);
            net.sync_launch = sync_launch;
            net.local_team = team;
            net.peers.clear();
            net.pending_remote_custom_vdfs.clear();
            if let Some(arr) = v.get("peers").and_then(|a| a.as_array()) {
                for p in arr {
                    let info = parse_lobby_peer(p);
                    if let Some(cv) = p.get("custom_vdf").and_then(|s| s.as_str())
                        && !cv.trim().is_empty()
                    {
                        net.pending_remote_custom_vdfs
                            .insert(info.peer_id, cv.to_string());
                    }
                    net.peers.push(info);
                }
            }
            net.pending_broken_props.clear();
            if let Some(arr) = v.get("broken_props").and_then(|a| a.as_array()) {
                for bp in arr {
                    if let Some(id) = bp.as_u64() {
                        net.pending_broken_props.push(id as u32);
                    }
                }
            }
            net.pending_hurt_props = json_hurts(v.get("hurt_props"));
            net.pending_hazards.clear();
            if let Some(arr) = v.get("active_hazards").and_then(|a| a.as_array()) {
                for h in arr {
                    net.keep_hazard(h, json_f32(h, "remaining_life_sec"));
                }
            }
            let player_name = shell.as_deref().map(|sh| sh.player_name.clone());
            if let Some(sh) = shell {
                sh.status_message = Some(format!(
                    "Joined room '{room_name}' ({} / {})",
                    state::level_title(&arena),
                    ui::mode_name(&mode_str)
                ));
                // Back in a synchronized match that is still running.
                let launched = v.get("launched").and_then(|b| b.as_bool()) == Some(true);
                if !sync_launch || launched {
                    let mode = GameMode::from_str_lossy(&mode_str);
                    let (car_vdf, vdf_text) = sh.current_loadout(catalog);
                    queue_arena_launch(
                        sh,
                        pending,
                        &arena,
                        mode,
                        Some(car_vdf),
                        Some(vdf_text),
                        None,
                        None,
                    );
                }
            }
            if let Some(sim) = active_sim {
                sim.session.set_local_peer_id(Some(pid));
                if let Some(name) = player_name {
                    sim.session.set_local_driver_name(&name);
                }
                sim.mp_status = format!("MP: {room_name}");
                sim.session.mp_auto_respawn = net.room_auto_respawn;
                sim.session
                    .set_match_options(net.room_time_limit_min, net.room_potato_timer_sec);
                sim.session.set_condition_limit(net.room_condition_limit);
                sim.session.set_team_count(net.room_team_count);
                sim.session.set_low_gravity(net.room_low_gravity());
                sim.session.set_lost_weather(net.room_weather());
                crate::apply_local_team_and_relocate(&mut sim.session, net.local_team);
                sim.session
                    .place_for_match(net.place_in_room(), net.place_in_team());
                sim.session
                    .set_mp_ai_config(ai_bots, ai_difficulty, net.is_host(), vfs);
            }
        }
        "mod_available" => {
            if let Some(file) = v.get("mod_file") {
                ask_for_paint(net, file, vfs);
            }
        }
        "peer_joined" => {
            if let Some(p) = v.get("peer") {
                let info = parse_lobby_peer(p);
                let mut active_sim = active_sim;
                if let Some(old) = v.get("resumes").and_then(|x| x.as_u64())
                    && let Some(sim) = active_sim.as_deref_mut()
                {
                    sim.session.resume_player(old as u32, info.peer_id);
                }
                take_remote_car(net, active_sim.as_deref_mut(), p, info.peer_id, vfs);
                net.peers.retain(|x| x.peer_id != info.peer_id);
                net.announce(active_sim, format!("{} entered the game", info.name));
                net.peers.push(info);
            }
        }
        "kicked" => {
            let pid = v.get("peer_id").and_then(|x| x.as_u64()).map(|x| x as u32);
            if pid.is_some() && pid == net.local_peer_id {
                net.refused = Some("You were removed from the game by the host".to_string());
            }
        }
        "peer_left" => {
            let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let name = net.peers.iter().find(|x| x.peer_id == pid);
            let line = name.map(|p| format!("{} left the game", p.name));
            net.peers.retain(|x| x.peer_id != pid);
            let mut active_sim = active_sim;
            if let Some(sim) = active_sim.as_deref_mut() {
                sim.session.remove_remote_vehicle(pid);
            }
            if let Some(line) = line {
                net.announce(active_sim, line);
            }
        }
        "peer_car_changed" => {
            if let Some(p) = v.get("peer") {
                let info = parse_lobby_peer(p);
                if net.local_peer_id != Some(info.peer_id) {
                    take_remote_car(net, active_sim, p, info.peer_id, vfs);
                }
                if let Some(row) = net.peers.iter_mut().find(|x| x.peer_id == info.peer_id) {
                    *row = info;
                }
            }
        }
        "peer_ready_changed" => {
            let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let ready = v.get("ready").and_then(|b| b.as_bool()).unwrap_or(false);
            if let Some(p) = net.peers.iter_mut().find(|x| x.peer_id == pid) {
                p.ready = ready;
            }
        }
        "peer_team_changed" => {
            let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let team = v.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            if let Some(p) = net.peers.iter_mut().find(|x| x.peer_id == pid) {
                p.team = team;
            }
            if net.local_peer_id == Some(pid) {
                net.local_team = team;
                if let Some(sim) = active_sim {
                    // A fresh car at the new base is only for the start; later it would be a
                    // free repair.
                    if sim.session.mode_runtime.match_time < 15. {
                        crate::apply_local_team_and_relocate(&mut sim.session, team);
                    } else {
                        sim.session.set_local_team(team);
                    }
                }
            }
        }
        "host_changed" => {
            net.host_peer_id = v
                .get("host_peer_id")
                .and_then(|x| x.as_u64())
                .map(|x| x as u32);
            let mut active_sim = active_sim;
            if let Some(sim) = active_sim.as_deref_mut() {
                sim.session.set_mp_ai_config(
                    net.room_ai_bots,
                    net.room_ai_difficulty,
                    net.is_host(),
                    vfs,
                );
            }
            if net.is_host() {
                net.announce(active_sim, "You have become the host of this game".into());
            }
            // The results page now offers this player a rematch.
            if let Some(shell) = shell {
                shell.dirty = true;
            }
        }
        "pong" => {
            let sent_ms = v.get("ts_ms").and_then(|x| x.as_u64()).unwrap_or(0);
            let now_ms = (elapsed_secs * 1000.0) as u64;
            let rtt = now_ms.saturating_sub(sent_ms).min(9999) as u32;
            net.last_rtt_ms = rtt;
            if let Some(sim) = active_sim {
                sim.session.set_local_ping_ms(rtt);
            }
            if let Some(my_id) = net.local_peer_id
                && let Some(me) = net.peers.iter_mut().find(|p| p.peer_id == my_id)
            {
                me.ping_ms = rtt;
            }
        }
        "chat" => {
            let from = v
                .get("from")
                .or_else(|| v.get("from_name"))
                .and_then(|s| s.as_str())
                .unwrap_or("Player");
            let text = v.get("text").and_then(|s| s.as_str()).unwrap_or("");
            let chan = v.get("channel").and_then(|s| s.as_str()).unwrap_or("all");
            let to = v.get("to").and_then(|s| s.as_str());
            let line = match chan {
                "team" => format!("[TEAM] {from}: {text}"),
                "whisper" => match to {
                    Some(target) if !target.is_empty() => {
                        format!("[WHISPER {from}->{target}]: {text}")
                    }
                    _ => format!("[WHISPER] {from}: {text}"),
                },
                _ => format!("{from}: {text}"),
            };
            net.chat_log.push(line.clone());
            if net.chat_log.len() > 64 {
                net.chat_log.remove(0);
            }
            if let Some(sim) = active_sim {
                sim.session.push_feed(line);
            }
            if let Some(shell) = shell.filter(|s| s.screen == ShellScreen::MatchResult) {
                shell.dirty = true;
            }
        }
        "match_launched" | "match_restarted" | "match_changed" => {
            let arena = v
                .get("arena")
                .and_then(|s| s.as_str())
                .unwrap_or(&net.current_arena)
                .to_string();
            let mode_str = v
                .get("mode")
                .and_then(|s| s.as_str())
                .unwrap_or(&net.current_mode)
                .to_string();
            if let Some(ab) = v.get("ai_bots").and_then(|x| x.as_u64()) {
                net.room_ai_bots = ab as u8;
            }
            if let Some(ad) = v.get("ai_difficulty").and_then(|x| x.as_u64()) {
                net.room_ai_difficulty = ad as u8;
            }
            if let Some(sl) = v.get("sync_launch").and_then(|b| b.as_bool()) {
                net.sync_launch = sl;
            }
            if let Some(tc) = v.get("team_count").and_then(|x| x.as_u64()) {
                net.room_team_count = tc as u8;
            }
            if let Some(flags) = v.get("restrict_flags").and_then(|a| a.as_array()) {
                net.room_restrict_flags = flags
                    .iter()
                    .filter_map(|f| f.as_str().map(str::to_string))
                    .collect();
            }
            let changed = v.get("setup").is_some_and(|setup| net.take_setup(setup));
            let mut active_sim = active_sim;
            if changed && !net.is_host() {
                net.announce(
                    active_sim.as_deref_mut(),
                    "Attention! Host changed game setup".into(),
                );
            }
            let should_launch = ty != "match_changed" || !net.sync_launch;
            // New limits count for the cars that are in the room already, too.
            let mut shell = shell;
            if let Some(sh) = shell.as_deref_mut()
                && let Some(why) = own_car_refused(sh, catalog, net)
            {
                let other = should_launch.then(|| take_allowed_car(sh, catalog, net));
                let line = match other.flatten() {
                    Some(name) => format!("{why}. You drive the {name} instead."),
                    None => format!("{why}. Pick another car."),
                };
                net.announce(active_sim, line);
            }
            // Those belong to the game that was running when we joined.
            if should_launch || arena != net.current_arena {
                net.pending_broken_props.clear();
                net.pending_hurt_props.clear();
                net.pending_hazards.clear();
            }
            net.current_arena = arena.clone();
            net.current_mode = mode_str.clone();
            net.next_match = None;
            net.local_ready = false;
            for p in &mut net.peers {
                p.ready = false;
            }
            if should_launch && let Some(sh) = shell {
                let mode = GameMode::from_str_lossy(&mode_str);
                let (car_vdf, vdf_text) = sh.current_loadout(catalog);
                queue_arena_launch(
                    sh,
                    pending,
                    &arena,
                    mode,
                    Some(car_vdf),
                    Some(vdf_text),
                    None,
                    None,
                );
            }
        }
        "peer_state" => {
            if let Some(p) = v.get("peer")
                && let Some(sim) = active_sim
            {
                let pid = p.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if Some(pid) != net.local_peer_id {
                    let name = p
                        .get("name")
                        .and_then(|s| s.as_str())
                        .unwrap_or("Peer")
                        .to_string();
                    let team = p.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                    let vehicle = p
                        .get("vehicle")
                        .and_then(|s| s.as_str())
                        .unwrap_or("litstock.vdf")
                        .to_string();
                    let paint = p
                        .get("paint")
                        .map(|s| s.as_str().unwrap_or_default().to_owned());
                    let pos = json_vec3(p.get("pos"));
                    let rot = json_quat(p.get("rot"));
                    let vel = json_vec3(p.get("vel"));
                    let destroyed = p
                        .get("destroyed")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(false);
                    let on_foot = p.get("on_foot").and_then(|b| b.as_bool()).unwrap_or(false);
                    if sim.session.is_stale_state(pid, on_foot) {
                        return;
                    }
                    let ped_pos = json_vec3(p.get("ped_pos"));
                    let ped_yaw = p.get("ped_yaw").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    let ped_vel = json_vec3(p.get("ped_vel"));
                    let ped_grounded = p
                        .get("ped_grounded")
                        .and_then(|b| b.as_bool())
                        .unwrap_or(true);
                    sim.session.remote_smoothing_enabled = true;
                    sim.session.upsert_remote_peer_state(
                        pid,
                        name,
                        team,
                        vehicle.clone(),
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
                    match p.get("custom_vdf").and_then(|s| s.as_str()) {
                        Some(cv) if !cv.trim().is_empty() => {
                            if !sim.session.set_remote_custom_vdf(pid, cv, vfs) {
                                #[cfg(target_arch = "wasm32")]
                                crate::wasm_queue_remote_peer_vdf(pid, cv.to_string(), true);
                            }
                        }
                        Some(_) => {
                            // Explicit empty string ("") from server Wave 86B: peer cleared custom VDF.
                            #[cfg(target_arch = "wasm32")]
                            crate::wasm_queue_remote_peer_vdf(pid, vehicle.clone(), false);
                            let _ = sim.session.try_apply_remote_vdf_by_name(pid, &vehicle, vfs);
                        }
                        None => {
                            // Stripped unchanged 20 Hz pose tick: never clear an active custom VDF!
                            if !crate::is_synthetic_runtime_vdf(&vehicle) {
                                let _ =
                                    sim.session.try_apply_remote_vdf_by_name(pid, &vehicle, vfs);
                            }
                        }
                    }
                    crate::sync_remote_score_vehicle_name(&mut sim.session, pid);
                    if let Some(pm) = p.get("ping_ms").and_then(|x| x.as_u64())
                        && let Some(lp) = net.peers.iter_mut().find(|x| x.peer_id == pid)
                    {
                        lp.ping_ms = pm as u32;
                        sim.session.set_ping_ms(pid, pm as u32);
                    }
                    let steer = p.get("steer").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    let flags = p.get("flags").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
                    let wb = p.get("wheel_blown").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
                    let panim = p.get("ped_anim").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
                    sim.session
                        .set_remote_vehicle_visuals(pid, steer, flags, wb, panim);
                    sim.session.set_remote_rpm(pid, json_f32(p, "rpm"));
                    // Before the one yaw that stands for all guns.
                    sim.session.set_remote_turrets(pid, json_turrets(p));
                    sim.session.apply_remote_peer_extended_state(
                        pid,
                        p.get("health").and_then(|x| x.as_f64()).map(|x| x as f32),
                        p.get("armor").and_then(|x| x.as_f64()).map(|x| x as f32),
                        p.get("max_armor")
                            .and_then(|x| x.as_f64())
                            .map(|x| x as f32),
                        p.get("max_internal")
                            .and_then(|x| x.as_f64())
                            .map(|x| x as f32),
                        p.get("engine_running").and_then(|x| x.as_bool()),
                        p.get("turret_yaw")
                            .and_then(|x| x.as_f64())
                            .map(|x| x as f32),
                        p.get("ang_vel").map(|av| json_vec3(Some(av))),
                        p.get("selected_weapon")
                            .and_then(|x| x.as_u64())
                            .map(|x| x as u8),
                    );
                    sim.session.set_remote_seeking(pid, json_seeking(p));
                    sim.session.set_remote_magnet(pid, json_f32(p, "magnet"));
                    sim.session.set_remote_darts(pid, json_darts(p));
                    sim.session.set_remote_wheels(pid, json_wheels(p));
                    let regen = p.get("regen").and_then(|b| b.as_bool());
                    sim.session.set_remote_regen(pid, regen == Some(true));
                    if let Some(id) = p.get("touched").and_then(|x| x.as_u64()) {
                        sim.session.remote_touch(pid, id as u32);
                    }
                    if !net.is_host()
                        && let Some(cars) = p.get("parked").and_then(|c| c.as_array())
                    {
                        apply_parked_cars(&mut sim.session, cars, vfs);
                    }
                    if !net.is_host()
                        && let Some(bots) =
                            v.get("bots").or(p.get("bots")).and_then(|b| b.as_array())
                    {
                        apply_host_bots(&mut sim.session, bots, vfs);
                    }
                }
            }
        }
        "peer_fired" => {
            if let Some(sim) = active_sim {
                let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if Some(pid) != net.local_peer_id && !sim.session.is_host_bot(pid) {
                    let origin = json_vec3(v.get("origin"));
                    let velocity = json_vec3(v.get("velocity"));
                    let damage = v.get("damage").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    let splash = v.get("splash").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    let sound = v
                        .get("sound")
                        .and_then(|s| s.as_str())
                        .unwrap_or("")
                        .to_string();
                    let wcls = v.get("weapon_class").and_then(|s| s.as_str());
                    let tgt = v
                        .get("target_peer_id")
                        .and_then(|x| x.as_u64())
                        .map(|x| x as u32);
                    sim.session.spawn_remote_projectile(
                        pid, origin, velocity, damage, splash, sound, wcls, tgt,
                    );
                }
            }
        }
        "peer_dropped_hazard" => {
            if loading {
                // The level that is still loading gets them when it starts.
                net.keep_hazard(v, json_f32(v, "life"));
            } else if let Some(sim) = active_sim {
                let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if Some(pid) != net.local_peer_id && !sim.session.is_host_bot(pid) {
                    let kind = match v.get("kind").and_then(|s| s.as_str()).unwrap_or("oil") {
                        "fire" => i82_sim::weapons::HazardKind::FirePatch,
                        "mine" => i82_sim::weapons::HazardKind::ProximityMine,
                        _ => i82_sim::weapons::HazardKind::OilSlick,
                    };
                    let pos = json_vec3(v.get("pos"));
                    let radius = v.get("radius").and_then(|x| x.as_f64()).unwrap_or(3.0) as f32;
                    let damage = v.get("damage").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                    sim.session.spawn_remote_hazard_with_ttl(
                        pid,
                        kind,
                        pos,
                        radius,
                        damage,
                        json_f32(v, "life"),
                    );
                }
            }
        }
        "peer_decoy" => {
            if let Some(sim) = active_sim {
                let pid = v.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                if Some(pid) != net.local_peer_id && !sim.session.is_host_bot(pid) {
                    let is_flare = v.get("is_flare").and_then(|b| b.as_bool()).unwrap_or(true);
                    let pos = json_vec3(v.get("pos"));
                    let vel = json_vec3(v.get("velocity"));
                    sim.session.spawn_remote_decoy(pid, is_flare, pos, vel);
                }
            }
        }
        kind @ ("car_wanted" | "car_taken") => {
            let id = |k: &str| v.get(k).and_then(|x| x.as_u64()).map(|x| x as u32);
            if let Some(sim) = active_sim
                && let (Some(peer), Some(car)) = (id("peer_id"), id("car_id"))
            {
                let s = &mut sim.session;
                let (by, local) = (s.from_wire_vid(peer), s.from_wire_vid(car));
                if kind == "car_wanted" {
                    let granted = s.answer_car_request(by, local, json_load(&v));
                    let load = s.car_load(local).filter(|_| granted);
                    net.send_ws_json(
                        serde_json::json!({"type": "take_car", "car_id": car, "by": peer, "granted": granted, "load": load})
                            .to_string(),
                    );
                } else if s.vehicles.iter().any(|v| v.id == local) {
                    s.car_answered(
                        by,
                        local,
                        v.get("granted").and_then(|b| b.as_bool()) == Some(true),
                        json_load(&v),
                    );
                }
            }
        }
        "spawn_claimed" => {
            let id = |k: &str| v.get(k).and_then(|x| x.as_u64()).map(|x| x as u32);
            if let Some(sim) = active_sim
                && let (Some(car), Some(marker)) = (id("car_id"), id("marker"))
            {
                sim.session.spawn_claimed_elsewhere(car, marker as usize);
            }
        }
        "prop_broken" => {
            let prop_id = v.get("prop_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if loading {
                net.pending_broken_props.push(prop_id);
            } else if let Some(sim) = active_sim {
                let vel = json_vec3(v.get("velocity"));
                let ram = v.get("ram").and_then(|x| x.as_f64()).map(|x| x as f32);
                sim.session.hear_remote_prop_broken(prop_id, vel, ram);
            }
        }
        "props_hurt" => {
            let hurts = json_hurts(v.get("props"));
            if loading {
                net.pending_hurt_props.extend(hurts);
            } else if let Some(sim) = active_sim {
                for (id, hurt) in hurts {
                    sim.session.hear_prop_hurt(id, hurt);
                }
            }
        }
        "peer_killed" => {
            if let Some(sim) = active_sim {
                let victim = v
                    .get("victim_peer_id")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0) as u32;
                let attacker = v
                    .get("attacker_peer_id")
                    .and_then(|x| x.as_u64())
                    .map(|x| x as u32);
                sim.session.record_remote_kill(victim, attacker);
            }
        }
        "mode_sync" => {
            if let Some(sim) = active_sim {
                let from = v
                    .get("from_peer_id")
                    .and_then(|x| x.as_u64())
                    .map(|x| x as u32);
                if from != net.local_peer_id {
                    apply_mode_sync(&mut sim.session, v);
                }
            }
        }
        "error" => {
            let msg = v
                .get("message")
                .and_then(|s| s.as_str())
                .unwrap_or("Multiplayer server rejected request")
                .to_string();
            net.last_error = Some(msg.clone());
            if v.get("fatal").and_then(|f| f.as_bool()) == Some(true) {
                net.refused = Some(msg.clone());
            }
            if let Some(sh) = shell {
                sh.status_message = Some(msg);
                sh.dirty = true;
            }
        }
        "peer_damaged" => {
            if let Some(sim) = active_sim {
                let from = v.get("from_peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
                let target = v
                    .get("target_peer_id")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0) as u32;
                let amount = v.get("amount").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
                let wcls = v.get("weapon_class").and_then(|s| s.as_str()).unwrap_or("");
                let on_foot = v.get("on_foot").and_then(|b| b.as_bool());
                let (parked, person) = (on_foot == Some(false), on_foot == Some(true));
                let push = v
                    .get("push")
                    .and_then(|p| serde_json::from_value::<[f32; 3]>(p.clone()).ok())
                    .map(Vec3::from);
                if let Some(push) = push {
                    if Some(target) == net.local_peer_id {
                        sim.session.apply_remote_push(None, push);
                    } else if target >= 1000 && net.is_host() {
                        sim.session.apply_remote_push(Some(target), push);
                    }
                }
                if let Some(lit_by) = v.get("wreck_of").and_then(|x| x.as_u64()) {
                    let bot = (target >= 1000 && net.is_host()).then_some(target);
                    if bot.is_some() || Some(target) == net.local_peer_id {
                        sim.session
                            .apply_remote_wreck_blast(bot, lit_by as u32, amount);
                    }
                } else if Some(target) == net.local_peer_id && parked {
                    sim.session
                        .apply_remote_parked_damage(from, amount, Some(wcls));
                } else if Some(target) == net.local_peer_id {
                    sim.session.apply_remote_damage(from, amount, Some(wcls));
                } else if target >= 1000 && net.is_host() {
                    sim.session
                        .apply_remote_bot_damage(target, from, amount, Some(wcls), person);
                }
            }
        }
        _ => {}
    }
}

/// Shows the computer drivers which the host steers.
fn apply_host_bots(
    session: &mut i82_sim::SimSession,
    bots: &[serde_json::Value],
    vfs: &dyn i82_vfs::VfsProvider,
) {
    for b in bots {
        let bid = b.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        if bid == 0 {
            continue;
        }
        let bname = b
            .get("name")
            .and_then(|s| s.as_str())
            .unwrap_or("Bot")
            .to_string();
        let bteam = b.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
        let bveh = b
            .get("vehicle")
            .and_then(|s| s.as_str())
            .unwrap_or("litstock.vdf")
            .to_string();
        let bpos = json_vec3(b.get("pos"));
        let brot = json_quat(b.get("rot"));
        let bvel = json_vec3(b.get("vel"));
        let bdest = b
            .get("destroyed")
            .and_then(|x| x.as_bool())
            .unwrap_or(false);
        let walker: Option<i82_sim::BotWalker> = b
            .get("walker")
            .and_then(|w| serde_json::from_value(w.clone()).ok());
        let foot = walker.as_ref();
        session.upsert_remote_peer_state(
            bid,
            bname,
            bteam,
            bveh.clone(),
            None,
            bpos,
            brot,
            bvel,
            bdest,
            foot.is_some(),
            foot.map_or(Vec3::ZERO, |w| w.pos.into()),
            foot.map_or(0.0, |w| w.yaw),
            foot.map_or(Vec3::ZERO, |w| w.vel.into()),
            foot.is_none_or(|w| !w.airborne),
        );
        let _ = session.try_apply_remote_vdf_by_name(bid, &bveh, vfs);
        crate::sync_remote_score_vehicle_name(session, bid);
        let bsteer = b.get("steer").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
        let bflags = b.get("flags").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        let bwb = b.get("wheel_blown").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        session.set_remote_vehicle_visuals(bid, bsteer, bflags, bwb, foot.map_or(0, |w| w.anim));
        session.set_remote_walker(bid, walker);
        session.set_remote_turrets(bid, json_turrets(b));
        session.set_remote_seeking(bid, json_seeking(b));
        session.set_remote_magnet(bid, json_f32(b, "magnet"));
        session.set_remote_darts(bid, json_darts(b));
        session.set_remote_wheels(bid, json_wheels(b));
        session.set_remote_rpm(bid, json_f32(b, "rpm"));
        session.apply_remote_peer_extended_state(
            bid,
            json_f32(b, "health"),
            json_f32(b, "armor"),
            None,
            None,
            None,
            None,
            None,
            None,
        );
    }
}

fn json_load(v: &serde_json::Value) -> Option<i82_sim::CarLoad> {
    serde_json::from_value(v.get("load")?.clone()).ok()
}

/// Yaw and pitch of each turret; `None` from a client that does not send them.
fn json_turrets(v: &serde_json::Value) -> Option<Vec<[f32; 2]>> {
    serde_json::from_value(v.get("turrets")?.clone()).ok()
}

fn json_hurts(v: Option<&serde_json::Value>) -> Vec<(u32, f32)> {
    v.and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// Shows the empty cars of the map, which the host keeps.
fn apply_parked_cars(
    session: &mut i82_sim::SimSession,
    cars: &[serde_json::Value],
    vfs: &dyn i82_vfs::VfsProvider,
) {
    let text = |c: &serde_json::Value, key: &str| {
        let value = c.get(key).and_then(|s| s.as_str());
        value.unwrap_or_default().to_string()
    };
    let mut ids = Vec::new();
    for c in cars {
        let id = c.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
        let vehicle = text(c, "vehicle");
        session.upsert_parked_car(
            id,
            text(c, "name"),
            vehicle.clone(),
            json_vec3(c.get("pos")),
            json_quat(c.get("rot")),
            json_vec3(c.get("vel")),
            c.get("destroyed").and_then(|x| x.as_bool()) == Some(true),
        );
        let _ = session.try_apply_remote_vdf_by_name(id, &vehicle, vfs);
        let flags = c.get("flags").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        let blown = c.get("wheel_blown").and_then(|x| x.as_u64()).unwrap_or(0) as u8;
        session.set_remote_vehicle_visuals(id, 0.0, flags, blown, 0);
        ids.push(id);
    }
    session.keep_parked_cars(&ids);
}

fn json_wheels(v: &serde_json::Value) -> u8 {
    v.get("wheels").and_then(|x| x.as_u64()).unwrap_or(0) as u8
}

fn json_f32(v: &serde_json::Value, key: &str) -> Option<f32> {
    v.get(key)?.as_f64().map(|x| x as f32)
}

fn json_darts(state: &serde_json::Value) -> Option<[f32; 2]> {
    serde_json::from_value(state.get("darts")?.clone()).ok()
}

fn json_seeking(state: &serde_json::Value) -> Option<i82_sim::Seeking> {
    serde_json::from_value(state.get("seeking")?.clone()).ok()
}

/// Takes over the host's scores, clock and match end.
fn apply_mode_sync(session: &mut i82_sim::SimSession, v: &serde_json::Value) {
    let mut team_scores = [0i32; 5];
    if let Some(arr) = v.get("team_scores").and_then(|a| a.as_array()) {
        for (i, val) in arr.iter().take(5).enumerate() {
            team_scores[i] = val.as_i64().unwrap_or(0) as i32;
        }
    }
    let mut trouts = Vec::new();
    if let Some(arr) = v.get("trouts").and_then(|a| a.as_array()) {
        for t in arr {
            let team = t.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let carrier = t.get("carrier").and_then(|x| x.as_u64()).map(|x| x as u32);
            let p = json_vec3(t.get("pos"));
            let at_home = t.get("at_home").and_then(|b| b.as_bool()).unwrap_or(true);
            trouts.push((team, carrier, [p.x, p.y, p.z], at_home));
        }
    }
    let potato_carrier = v
        .get("potato")
        .and_then(|p| p.get("carrier"))
        .and_then(|x| x.as_u64())
        .map(|x| x as u32);
    let potato_timer = v
        .get("potato")
        .and_then(|p| p.get("timer"))
        .and_then(|x| x.as_f64())
        .unwrap_or(0.0) as f32;
    let match_over = v
        .get("match_over")
        .and_then(|b| b.as_bool())
        .unwrap_or(false);
    let match_time = v
        .get("match_time")
        .and_then(|x| x.as_f64())
        .map(|x| x as f32);
    let mut scores = Vec::new();
    if let Some(arr) = v.get("scores").and_then(|a| a.as_array()) {
        for s in arr {
            let vid = s.get("vid").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            if s.get("gone").and_then(|x| x.as_bool()) == Some(true) {
                let text = |key| s.get(key).and_then(|x| x.as_str()).unwrap_or("");
                let team = s.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
                session.apply_departed_player(vid, text("name"), text("vehicle"), team);
            }
            let sc = s.get("score").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let kills = s.get("kills").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let deaths = s.get("deaths").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let catches = s.get("catches").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let saves = s.get("saves").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let laps = s.get("laps").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let cp = s
                .get("next_checkpoint")
                .and_then(|x| x.as_u64())
                .unwrap_or(0) as usize;
            let cash = s.get("cash").and_then(|x| x.as_i64()).unwrap_or(0) as i32;
            let wins = s.get("wins").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let losses = s.get("losses").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            let carries = s.get("carries").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            scores.push((
                vid, sc, kills, deaths, catches, saves, laps, cp, cash, wins, losses, carries,
            ));
        }
    }
    let kept = session.apply_authoritative_mode_sync(
        team_scores,
        &trouts,
        potato_carrier,
        potato_timer,
        match_over,
        match_time,
        &scores,
    );
    for s in v
        .get("scores")
        .and_then(|a| a.as_array())
        .into_iter()
        .flatten()
    {
        if let (Some(vid), Some(lap)) = (
            s.get("vid").and_then(|x| x.as_u64()),
            s.get("last_lap_secs").and_then(|x| x.as_f64()),
        ) && !kept.contains(&session.from_wire_vid(vid as u32))
        {
            let id = session.from_wire_vid(vid as u32);
            let rows = &mut session.mode_runtime.scores;
            if let Some(row) = rows.iter_mut().find(|r| r.vehicle_id == id) {
                row.last_lap_secs = lap as f32;
                if let Some(start) = s.get("lap_start").and_then(|x| x.as_f64()) {
                    row.lap_start_time = start as f32;
                }
            }
            if let (Some(race), Some(secs)) = (
                &mut session.mode_runtime.race,
                s.get("race_secs").and_then(|x| x.as_f64()),
            ) {
                race.completed_lap_secs.insert(id, secs as f32);
            }
        }
        // A late joiner has not seen the others' whole time.
        if let (Some(vid), Some(time)) = (
            s.get("vid").and_then(|x| x.as_u64()),
            s.get("time_in_game").and_then(|x| x.as_f64()),
        ) {
            let id = session.from_wire_vid(vid as u32);
            let rows = &mut session.mode_runtime.scores;
            if let Some(row) = rows.iter_mut().find(|r| r.vehicle_id == id) {
                row.time_in_game = time as f32;
            }
        }
        let get = |key| s.get(key).and_then(|x| x.as_i64());
        if let (Some(vid), Some(kills), Some(saves)) = (
            s.get("vid").and_then(|x| x.as_u64()),
            get("net_kills"),
            get("net_saves"),
        ) {
            session.apply_net_counts(vid as u32, kills as i32, saves as i32);
        }
    }
    if match_over {
        // Results open 20 s after the end, on the host's clock.
        let mr = &mut session.mode_runtime;
        let due = v.get("match_exit_due").and_then(|b| b.as_bool()) == Some(true);
        mr.match_exit_deadline = v
            .get("match_exit_remaining_sec")
            .and_then(|x| x.as_f64())
            .map(|left| f64::from(mr.match_time) + if due { -1. } else { left });
        if let Some(banner) = v.get("banner").and_then(|s| s.as_str()) {
            mr.status_banner = banner.to_string();
        }
        if let Some(end) = v
            .get("result")
            .and_then(|r| serde_json::from_value(r.clone()).ok())
        {
            session.apply_match_end(end);
        }
    }
}

fn take_remote_car(
    net: &mut ShellNetClient,
    active_sim: Option<&mut ActiveSim>,
    peer: &serde_json::Value,
    peer_id: u32,
    vfs: &dyn i82_vfs::VfsProvider,
) {
    net.pending_remote_custom_vdfs.remove(&peer_id);
    let text = peer.get("custom_vdf").and_then(|s| s.as_str());
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return;
    };
    if let Some(sim) = active_sim {
        let _ = sim.session.set_remote_custom_vdf(peer_id, text, vfs);
    } else {
        net.pending_remote_custom_vdfs
            .insert(peer_id, text.to_string());
    }
}

fn parse_lobby_peer(p: &serde_json::Value) -> LobbyPeerInfo {
    LobbyPeerInfo {
        peer_id: p.get("peer_id").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
        name: p
            .get("name")
            .and_then(|s| s.as_str())
            .unwrap_or("Driver")
            .to_string(),
        team: p.get("team").and_then(|x| x.as_i64()).unwrap_or(0) as i32,
        vehicle: p
            .get("vehicle")
            .and_then(|s| s.as_str())
            .unwrap_or("litstock.vdf")
            .to_string(),
        chassis: p
            .get("custom_vdf")
            .and_then(|s| s.as_str())
            .and_then(|text| i82_formats::ascii::parse_vdf(text).ok())
            .map(|car| car.chassis),
        ready: p.get("ready").and_then(|b| b.as_bool()).unwrap_or(false),
        ping_ms: p.get("ping_ms").and_then(|x| x.as_u64()).unwrap_or(0) as u32,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn is_i82_asset_filename(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    const EXTS: &[&str] = &[
        ".msa", ".mrm", ".mr~", ".stf", ".sbx", ".six", ".vdf", ".cdf", ".wdf", ".def", ".txt",
        ".cfg", ".rim", ".tga", ".bmp", ".wav", ".zfs", ".vol", ".ldl", ".slc",
    ];
    EXTS.iter().any(|ext| low.ends_with(ext))
}

#[cfg(not(target_arch = "wasm32"))]
fn mount_i82_dir_into_overlay(
    dir: &std::path::Path,
    overlay: &i82_vfs::MemoryOverlayProvider,
    depth: usize,
) -> usize {
    if depth > 4 {
        return 0;
    }
    let mut count = 0usize;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if p.is_dir() {
                count += mount_i82_dir_into_overlay(&p, overlay, depth + 1);
            } else if p.is_file()
                && let Some(name) = p.file_name().and_then(|n| n.to_str())
                && is_i82_asset_filename(name)
                && let Ok(bytes) = std::fs::read(&p)
            {
                count += overlay.insert_or_mount_zfs(name, bytes);
            }
        }
    }
    count
}

/// For the waiting room, where a free-for-all has team 0.
pub(crate) fn room_team_name(team: i32) -> &'static str {
    if team == 0 {
        "no team"
    } else {
        team_color_name(team)
    }
}

pub(crate) fn team_color_name(team: i32) -> &'static str {
    match team {
        2 => "Red",
        3 => "Gold",
        4 => "Grey",
        _ => "Blue",
    }
}

fn build_arena_result_rows(session: &i82_sim::SimSession) -> Vec<ArenaResultRow> {
    let mr = &session.mode_runtime;
    let mut rows: Vec<ArenaResultRow> = mr
        .scores
        .iter()
        .filter(|s| {
            // Parked arena cars do not count (result.ldl). Somebody on foot does.
            session
                .vehicles
                .iter()
                .find(|v| v.id == s.vehicle_id)
                .is_none_or(|v| v.occupied || v.is_player || !v.ambient)
        })
        .map(|s| {
            let (net_kills, net_saves) = mr.net_kills_and_saves(s);
            let score = || ("SCORE", s.score.to_string());
            // Scored has no NET column, so here as in its own line in play (0x100451e0).
            let kills = match mr.mode {
                // So has Trout: its own kills cell can fall below zero.
                GameMode::Scored | GameMode::CaptureTheTrout => net_kills,
                _ => s.kills as i32,
            };
            let fights = [
                ("KILLS", kills.to_string()),
                ("DEATHS", s.deaths.to_string()),
            ];
            let (mut stats, sort_primary, sort_secondary) = match mr.mode {
                GameMode::CaptureTheTrout => (
                    vec![
                        ("CATCHES", s.catches.to_string()),
                        ("SAVES", s.saves.to_string()),
                        ("NET", format!("{net_saves:+}")),
                    ],
                    s.score,
                    s.catches as i32,
                ),
                GameMode::Race => (
                    vec![
                        ("LAPS", s.laps.to_string()),
                        ("CHECKPOINT", s.next_checkpoint.to_string()),
                        (
                            "LAST LAP",
                            if s.last_lap_secs > 0.01 {
                                format!("{:.1} s", s.last_lap_secs)
                            } else {
                                "-".to_string()
                            },
                        ),
                    ],
                    s.laps as i32,
                    s.next_checkpoint as i32,
                ),
                GameMode::Scored => (
                    vec![("CASH", format!("${}", s.cash)), score()],
                    s.cash,
                    s.kills as i32,
                ),
                GameMode::HotPotato => (
                    vec![
                        score(),
                        ("CARRIES", s.carries.to_string()),
                        ("WINS", s.wins.to_string()),
                        ("LOSSES", s.losses.to_string()),
                    ],
                    s.score,
                    s.wins as i32,
                ),
                GameMode::KillFest => (
                    // The score is this same number.
                    vec![
                        ("NET", format!("{net_kills:+}")),
                        // 0x10044c5b: since the player joined.
                        ("TIME", i82_ui::time_in_game(s.time_in_game)),
                    ],
                    s.score,
                    s.kills as i32,
                ),
            };
            // Hot Potato never counts a death (0x1004158b), LOSSES says it.
            if mr.mode == GameMode::HotPotato {
                stats.extend(fights.into_iter().take(1));
            } else if mr.mode != GameMode::Race {
                stats.extend(fights);
            }
            let team = mr.team_total(s.team).map(|points| (s.team, points));
            // 0x10098ca2 (shell): in every game with teams.
            if team.is_some() {
                stats.insert(0, ("TEAM", team_color_name(s.team).to_string()));
            }
            ArenaResultRow {
                player_name: s.player_name.clone(),
                vehicle_name: s.vehicle_name.clone(),
                stats,
                sort_primary,
                sort_secondary,
                team,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        // The winning team stands on top.
        let side = |r: &ArenaResultRow| r.team.map_or((0, 0), |(team, points)| (-points, team));
        side(a)
            .cmp(&side(b))
            .then_with(|| b.sort_primary.cmp(&a.sort_primary))
            .then_with(|| b.sort_secondary.cmp(&a.sort_secondary))
            // Everybody numbers the cars differently, so only the name gives one order for all.
            .then_with(|| a.player_name.cmp(&b.player_name))
    });
    rows
}

fn next_outbound_custom_vdf<'a>(
    current: Option<&'a str>,
    last_sent: Option<&str>,
    peer_count: usize,
    last_peer_count: usize,
    keepalive_accum: f32,
) -> (Option<&'a str>, bool) {
    if current != last_sent {
        let wire = match current {
            Some(v) => Some(v),
            None => Some(""),
        };
        (wire, true)
    } else if peer_count != last_peer_count || keepalive_accum >= 5.0 {
        (current, true)
    } else {
        (None, false)
    }
}

fn json_vec3(v: Option<&serde_json::Value>) -> Vec3 {
    let Some(arr) = v.and_then(|a| a.as_array()) else {
        return Vec3::ZERO;
    };
    Vec3::new(
        arr.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        arr.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        arr.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
    )
}

fn json_quat(v: Option<&serde_json::Value>) -> Quat {
    let Some(arr) = v.and_then(|a| a.as_array()) else {
        return Quat::IDENTITY;
    };
    Quat::from_xyzw(
        arr.first().and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        arr.get(1).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        arr.get(2).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
        arr.get(3).and_then(|x| x.as_f64()).unwrap_or(1.0) as f32,
    )
    .normalize()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn melee(vfs: &i82_vfs::LocalDirProvider) -> i82_sim::SimSession {
        use i82_vfs::VfsProvider;
        let text = i82_formats::ascii::decode_i82_text(&vfs.read_bytes("m10.msa").unwrap());
        let msa = i82_formats::ascii::parse_msa(&text).unwrap();
        let bytes = vfs.read_bytes(&msa.terrain_file).unwrap();
        let terrain = i82_formats::mrm::MrmTerrain::parse(&bytes).unwrap();
        i82_sim::SimSession::from_arena_with_mode(
            "m10",
            &msa,
            terrain,
            vfs,
            None,
            GameMode::KillFest,
            false,
        )
    }

    /// Feeds the host's own packets to a joining player's game.
    #[test]
    fn a_button_sound_has_one_voice() {
        assert!(super::button_voice_free("btclick.wav", 10.0));
        assert!(!super::button_voice_free("btclick.wav", 10.08));
        assert!(super::button_voice_free("listclick.wav", 10.08));
        assert!(super::button_voice_free("btclick.wav", 10.16));
        assert!(super::button_voice_free("notfit.wav", 10.16));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn joiners_see_target_and_finish_with_the_hosts_bots() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        let vfs = i82_vfs::LocalDirProvider::open(dir).unwrap();
        let mut host = melee(&vfs);
        host.set_local_peer_id(Some(100));
        host.set_mp_ai_config(2, 1, true, &vfs);
        let mut guest = melee(&vfs);
        guest.set_local_peer_id(Some(101));
        guest.set_mp_ai_config(2, 1, false, &vfs);

        let bots = serde_json::to_value(host.mp_bot_poses()).unwrap();
        let bots = bots.as_array().unwrap();
        assert_eq!(bots.len(), 2);
        apply_host_bots(&mut guest, bots, &vfs);
        for b in bots {
            let id = b["peer_id"].as_u64().unwrap() as u32;
            assert!(guest.vehicles.iter().any(|v| v.id == id), "bot {id}");
        }

        // The host's word on a bot's health replaces what this machine worked out.
        let hurt = bots[0]["peer_id"].as_u64().unwrap() as u32;
        let hit = |s: &mut i82_sim::SimSession| {
            let car = s.vehicles.iter_mut().find(|v| v.id == hurt).unwrap();
            car.armor = 123.;
        };
        hit(&mut host);
        let sent = serde_json::to_value(host.mp_bot_poses()).unwrap();
        apply_host_bots(&mut guest, sent.as_array().unwrap(), &vfs);
        let seen = guest.vehicles.iter().find(|v| v.id == hurt).unwrap();
        assert_eq!(seen.armor, 123.);

        // A bot on foot leaves an empty car and walks as a person, until it drives again.
        let mut walking = bots.clone();
        walking[0]["walker"] =
            serde_json::json!({"pos": [1, 2, 3], "yaw": 0.5, "vel": [0, 0, 5], "anim": 1});
        apply_host_bots(&mut guest, &walking, &vfs);
        let id = bots[0]["peer_id"].as_u64().unwrap() as u32;
        let person = &guest.remote_pedestrians[0];
        assert_eq!((person.peer_id, person.anim), (id, 1));
        assert!(guest.vehicles.iter().any(|v| v.id == id && !v.occupied));
        apply_host_bots(&mut guest, bots, &vfs);
        assert!(guest.remote_pedestrians.is_empty());

        // Without teams everybody is an enemy.
        let at = guest.vehicles[0].position;
        for v in guest.vehicles.iter_mut().skip(1) {
            v.position = at + Vec3::new(20., 0., 0.);
            v.engine_running = true;
        }
        assert!(guest.ensure_enemy_target());

        let sync = |over: bool, due: bool, left: Option<f64>| {
            serde_json::json!({
                "team_scores": [0, 0, 0, 0, 0], "trouts": [], "scores": [],
                "banner": "Someone won", "match_time": 60.0,
                "match_over": over, "match_exit_due": due, "match_exit_remaining_sec": left,
            })
        };
        apply_mode_sync(&mut guest, &sync(false, false, None));
        assert!(!guest.mode_runtime.match_exit_due());
        apply_mode_sync(&mut guest, &sync(true, false, Some(20.)));
        assert!(!guest.mode_runtime.match_exit_due(), "20 s of celebration");
        assert_eq!(guest.mode_runtime.status_banner, "Someone won");
        apply_mode_sync(&mut guest, &sync(true, true, Some(0.)));
        assert!(guest.mode_runtime.match_exit_due());

        // Somebody who joins late still learns how long the finished laps took.
        for sim in [&mut host, &mut guest] {
            sim.set_game_mode(i82_sim::modes::GameMode::Race);
        }
        let own = host.vehicles[0].id;
        let race = host.mode_runtime.race.as_mut().unwrap();
        race.completed_lap_secs.insert(own, 130.);
        let packet = crate::build_mode_sync_packet_json(&host);
        apply_mode_sync(&mut guest, &serde_json::from_str(&packet).unwrap());
        let race = guest.mode_runtime.race.as_ref().unwrap();
        assert_eq!(race.completed_lap_secs.get(&100), Some(&130.));
    }

    #[test]
    fn every_bindable_key_survives_saving() {
        for key in [KeyCode::Insert, KeyCode::CapsLock, KeyCode::NumpadMultiply] {
            let mut kb = KeyBindings::default();
            set_keybind(&mut kb, "horn", key);
            let mut loaded = KeyBindings::default();
            loaded.apply_json(&kb.to_json());
            assert_eq!(loaded.horn, key);
        }
    }

    #[test]
    fn wave302_credits_fade_in_out_and_stay_on_the_last_page() {
        assert_eq!(credits_at(0.0, 164.5, 34), (0, 0.0));
        let half = 164.5 / 68.0;
        let (page, bright) = credits_at(half, 164.5, 34);
        assert!(page == 0 && bright > 0.99);
        let (page, bright) = credits_at(half * 2.01, 164.5, 34);
        assert!(page == 1 && bright < 0.05);
        assert_eq!(credits_at(9000.0, 164.5, 34), (33, 1.0));
        assert_eq!(credits_at(1.0, 164.5, 0).0, 0);
    }

    #[test]
    fn wave188_credits_audio_spawns_once_and_despawns_on_leave() {
        let overlay = i82_vfs::MemoryOverlayProvider::new();
        // Minimal valid 44-byte PCM WAV for credits.wav
        let mut wav = Vec::with_capacity(48);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&40u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&22050u32.to_le_bytes());
        wav.extend_from_slice(&44100u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&4u32.to_le_bytes());
        wav.extend_from_slice(&[0u8; 4]);
        overlay.insert("credits.wav", wav);

        let mut app = App::new();
        let overlay = Arc::new(overlay);
        app.insert_resource(ActiveVfs {
            provider: overlay.clone(),
            overlay,
        });
        app.insert_resource(Assets::<AudioSource>::default());
        app.insert_resource(I82AudioBank::default());
        let mut shell = ShellState::new(
            true,
            "m10".to_string(),
            GameMode::KillFest,
            None,
            KeyBindings::default(),
        );
        shell.screen = ShellScreen::Main;
        app.insert_resource(shell);
        app.add_systems(Update, sync_credits_audio_system);

        // On Main Menu: zero credits audio entities
        app.update();
        let count_menu = app
            .world_mut()
            .query_filtered::<Entity, With<CreditsAudioMarker>>()
            .iter(app.world())
            .count();
        assert_eq!(count_menu, 0);

        // Enter Credits: exactly one tagged entity spawns, even across multiple ticks
        app.world_mut().resource_mut::<ShellState>().screen = ShellScreen::Credits;
        app.update();
        app.update();
        let count_credits = app
            .world_mut()
            .query_filtered::<Entity, With<CreditsAudioMarker>>()
            .iter(app.world())
            .count();
        assert_eq!(
            count_credits, 1,
            "credits.wav must spawn once and never stack"
        );

        // Leave Credits: despawns immediately
        app.world_mut().resource_mut::<ShellState>().screen = ShellScreen::Main;
        app.update();
        let count_after = app
            .world_mut()
            .query_filtered::<Entity, With<CreditsAudioMarker>>()
            .iter(app.world())
            .count();
        assert_eq!(
            count_after, 0,
            "credits.wav must stop immediately on leaving Credits"
        );

        // After the last mission the newscast is asked for, which this disc lacks.
        let mut shell = app.world_mut().resource_mut::<ShellState>();
        shell.trip_ending = true;
        shell.screen = ShellScreen::Credits;
        app.update();
        let mut playing = app.world_mut().query::<&CreditsAudioMarker>();
        assert_eq!(playing.iter(app.world()).count(), 0);
    }

    #[test]
    fn wave202_mp_custom_vdf_wire_distinguishes_unchanged_from_explicit_clear() {
        let vdf = "Vehicle_Object\nVehicle_Data { Variant_Name = Custom }";
        // Initial custom VDF send
        assert_eq!(
            next_outbound_custom_vdf(Some(vdf), None, 2, 2, 0.05),
            (Some(vdf), true)
        );
        // Unchanged 20 Hz tick strips payload cleanly
        assert_eq!(
            next_outbound_custom_vdf(Some(vdf), Some(vdf), 2, 2, 0.10),
            (None, false)
        );
        // New peer joined -> re-attaches custom VDF
        assert_eq!(
            next_outbound_custom_vdf(Some(vdf), Some(vdf), 3, 2, 0.10),
            (Some(vdf), true)
        );
        // Switching back to stock car (Some -> None) emits explicit "" clear token
        assert_eq!(
            next_outbound_custom_vdf(None, Some(vdf), 3, 3, 0.10),
            (Some(""), true)
        );
        // Subsequent stock ticks stay stripped (None)
        assert_eq!(
            next_outbound_custom_vdf(None, None, 3, 3, 0.10),
            (None, false)
        );
    }

    #[test]
    fn wave208_arena_result_rows_exclude_parked_cars_and_format_all_5_modes() {
        let terrain = i82_formats::mrm::MrmTerrain {
            version: 1,
            bounds: i82_formats::mrm::MrmBounds {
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
        let overlay = i82_vfs::MemoryOverlayProvider::new();
        for (mode, expected_token) in [
            (GameMode::KillFest, "NET"),
            (GameMode::CaptureTheTrout, "CATCHES"),
            (GameMode::HotPotato, "CARRIES"),
            (GameMode::Scored, "CASH"),
            (GameMode::Race, "LAPS"),
        ] {
            let mut sim = i82_sim::SimSession::from_arena_with_mode(
                "flat",
                &Default::default(),
                terrain.clone(),
                &overlay,
                None,
                mode,
                true,
            );
            sim.mode_runtime.mode = mode;
            // Mark vehicle 1 (if present) as unmanned parked car so it must be excluded
            if sim.vehicles.len() > 1 {
                sim.vehicles[1].occupied = false;
            }
            let occupied_count = sim.vehicles.iter().filter(|v| v.occupied).count();
            let rows = build_arena_result_rows(&sim);
            assert_eq!(
                rows.len(),
                occupied_count,
                "mode {mode:?} must exclude unmanned parked cars"
            );
            assert!(
                rows.iter()
                    .all(|r| r.stats.iter().any(|(title, _)| *title == expected_token)),
                "mode {mode:?} result row must contain '{expected_token}', got {:?}",
                rows
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn asset_filename_filter_accepts_compressed_mr_tilde_terrains() {
        assert!(is_i82_asset_filename("custom.mrm"));
        assert!(is_i82_asset_filename("custom.mr~"));
        assert!(is_i82_asset_filename("CUSTOM.MR~"));
    }
}
