//! Makes a level's detailed models on a background thread, so the loading screen can count them
//! instead of freezing on the menu.

use bevy::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
pub use desktop::*;

#[derive(Resource, Default)]
pub struct Preload {
    /// The level must not spawn yet.
    hold: bool,
    /// Frames a level without detailed models has waited, so the loading screen is drawn first.
    #[cfg(not(target_arch = "wasm32"))]
    waited: u8,
    #[cfg(not(target_arch = "wasm32"))]
    run: Option<desktop::Run>,
}

pub fn ready(preload: Option<Res<Preload>>) -> bool {
    preload.is_none_or(|p| !p.hold)
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use std::sync::Arc;
    use std::sync::atomic::Ordering;
    use std::thread::JoinHandle;
    use std::time::Duration;

    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_formats::mrm::MrmTerrain;
    use i82_render::remaster::{self, Progress};
    use i82_render::{I82RenderConfig, RealismOptions};
    use i82_sim::{CustomBotConfig, SimSession, modes::GameMode};
    use i82_vfs::VfsProvider;

    use super::*;
    use crate::shell::state::ShellState;
    use crate::{ActiveVfs, ClientLaunchConfig, PendingSceneReload};

    pub struct Run {
        level: String,
        progress: Arc<Progress>,
        thread: Option<JoinHandle<()>>,
        shown: String,
        /// Frames since it finished, so the last message is on screen before the level spawns.
        settled: u8,
    }

    /// What decides which vehicles a level needs.
    #[derive(Default)]
    struct Lineup {
        mode: Option<GameMode>,
        bots: bool,
        vehicle: Option<String>,
        custom_vdf: Option<String>,
        solo_bots: Option<usize>,
        roster: Option<Vec<CustomBotConfig>>,
    }

    fn wanted(cfg: &I82RenderConfig) -> Option<RealismOptions> {
        let r = &cfg.realism;
        let any = r.detailed_cars || r.detailed_buildings || r.detailed_peds;
        (any && !cfg.hardware_raytracing).then(|| *r)
    }

    fn work(
        level: &str,
        lineup: &Lineup,
        wanted: RealismOptions,
        vfs: &dyn VfsProvider,
        progress: &Progress,
    ) -> Result<(), String> {
        let name = format!(
            "{}.msa",
            level.trim().to_ascii_lowercase().trim_end_matches(".msa")
        );
        let bytes = vfs.read_bytes(&name).map_err(|e| e.to_string())?;
        let msa = parse_msa(&decode_i82_text(&bytes)).map_err(|e| e.to_string())?;
        let ground = vfs
            .read_bytes(&msa.terrain_file)
            .map_err(|e| e.to_string())?;
        let ground = MrmTerrain::parse(&ground).map_err(|e| e.to_string())?;
        // A session that is only asked for its cars.
        let mode = lineup.mode.unwrap_or(GameMode::KillFest);
        let mut sim =
            SimSession::from_arena_with_mode(&name, &msa, ground, vfs, None, mode, lineup.bots);
        if let Some(roster) = &lineup.roster {
            sim.set_custom_ai_roster(roster, vfs);
        } else if let Some(count) = lineup.solo_bots {
            sim.set_solo_bot_count(count, vfs);
        }
        if let Some(text) = &lineup.custom_vdf {
            sim.set_player_custom_vdf(text, vfs);
        } else if let Some(vdf) = &lineup.vehicle {
            sim.set_player_vehicle(vdf, vfs);
        }
        let cars: Vec<_> = sim
            .vehicles
            .iter()
            .map(|v| {
                (
                    v.spec.vdf_file.clone(),
                    v.spec.cdf_file.clone(),
                    v.spec.paint_override.clone(),
                )
            })
            .collect();
        remaster::preload(
            &msa,
            &cars,
            &["taurus.sbx", "fptaurus.sbx"],
            wanted,
            vfs,
            progress,
        );
        Ok(())
    }

    fn start(
        level: String,
        lineup: Lineup,
        wanted: RealismOptions,
        vfs: Arc<dyn VfsProvider>,
    ) -> Run {
        let progress = Arc::new(Progress::default());
        let (shared, name) = (progress.clone(), level.clone());
        let thread = std::thread::spawn(move || {
            if let Err(why) = work(&name, &lineup, wanted, vfs.as_ref(), &shared) {
                warn!("Detailed models of {name} are made while it loads: {why}");
            }
        });
        Run {
            level,
            progress,
            thread: Some(thread),
            shown: String::new(),
            settled: 0,
        }
    }

    impl Run {
        fn note(&self) -> (String, f32) {
            let of = |n: &std::sync::atomic::AtomicUsize| n.load(Ordering::Relaxed);
            let p = &self.progress;
            let (done, total) = (of(&p.done), of(&p.total));
            let note = if total == 0 {
                "Looking up what this level needs...".to_string()
            } else if done == total {
                "Starting the level...".to_string()
            } else if of(&p.built) > 0 {
                format!("Building detailed models, first time only: {done} of {total}")
            } else {
                format!("Loading detailed models: {done} of {total}")
            };
            (note, done as f32 / total.max(1) as f32)
        }

        fn finish(&mut self) {
            if let Some(thread) = self.thread.take()
                && thread.join().is_err()
            {
                error!("Building detailed models for {} crashed", self.level);
            }
        }
    }

    /// Holds a queued level back until its detailed models are in memory.
    pub fn preload_models_system(
        mut preload: ResMut<Preload>,
        pending: Res<PendingSceneReload>,
        cfg: Res<I82RenderConfig>,
        vfs: Res<ActiveVfs>,
        mut shell: Option<ResMut<ShellState>>,
    ) {
        if let Some(sh) = shell.as_deref_mut().filter(|s| s.loading_settle > 0) {
            sh.loading_settle -= 1;
            if sh.loading_settle == 0 && pending.next_level.is_none() {
                sh.loading_level = None;
                sh.dirty = true;
            }
        }
        let next = pending.next_level.as_ref().zip(wanted(&cfg));
        let stale = |r: &Run| next.as_ref().is_none_or(|(level, _)| **level != r.level);
        if preload.run.as_ref().is_some_and(stale)
            && let Some(mut old) = preload.run.take()
        {
            old.progress.cancel.store(true, Ordering::Relaxed);
            old.finish();
            remaster::preload_done(&old.progress);
        }
        let Some((level, wanted)) = next else {
            let launching = pending.next_level.is_some();
            if let Some(sh) = shell.as_deref_mut() {
                if sh.loading_note.is_some() {
                    sh.loading_note = None;
                }
                if launching && preload.waited < 4 {
                    preload.waited += 1;
                    preload.hold = true;
                    sh.open = true;
                    return;
                }
                if launching {
                    sh.open = false;
                }
            }
            preload.waited = 0;
            preload.hold = false;
            return;
        };
        preload.waited = 0;
        let run = preload.run.get_or_insert_with(|| {
            let lineup = Lineup {
                mode: pending.next_mode,
                bots: true,
                vehicle: pending.next_vehicle_vdf.clone(),
                custom_vdf: pending.next_custom_vdf.clone(),
                solo_bots: pending.next_solo_bots,
                roster: pending.next_custom_ai_roster.clone(),
            };
            start(level.clone(), lineup, wanted, vfs.provider.clone())
        });
        let (note, share) = run.note();
        if run.shown != note
            && let Some(sh) = shell.as_deref_mut()
        {
            sh.loading_level = Some(level.clone());
            sh.loading_progress = 0.06 + 0.9 * share;
            sh.loading_note = Some(note.clone());
            // An open menu pauses the old level; the loading screen covers the menu.
            sh.open = true;
            sh.dirty = true;
            run.shown = note;
        }
        if run.thread.as_ref().is_none_or(|t| t.is_finished()) {
            run.finish();
            run.settled += 1;
        }
        let hold = run.settled < 4;
        if !hold && let Some(sh) = shell.as_deref_mut() {
            sh.open = false;
        }
        preload.hold = hold;
    }

    /// The same for a level given on the command line, which spawns before there is a window.
    pub fn preload_in_terminal(vfs: &ActiveVfs, launch: &ClientLaunchConfig) -> Preload {
        if launch.start_in_menu || launch.vehicle_showcase.is_some() {
            return Preload::default();
        }
        let lineup = Lineup {
            mode: Some(launch.initial_game_mode),
            bots: launch.bots_enabled,
            ..default()
        };
        let Some(wanted) = wanted(&launch.render_config) else {
            return Preload::default();
        };
        let mut run = start(launch.level.clone(), lineup, wanted, vfs.provider.clone());
        while run.thread.as_ref().is_some_and(|t| !t.is_finished()) {
            let (note, _) = run.note();
            if note != run.shown {
                println!("{}: {note}", run.level);
                run.shown = note;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        run.finish();
        for name in remaster::stats().failed {
            println!("Keeps its original look: {name}");
        }
        Preload {
            hold: false,
            waited: 0,
            run: Some(run),
        }
    }
}
