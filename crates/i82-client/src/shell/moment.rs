//! Saving in the middle of a game. The 1999 program has the writer for it (`0x1008e090`), but
//! nothing calls it. Here the moment is kept in memory until another game is started.
use std::sync::Arc;

use i82_sim::{CameraMode, SimSession};

use super::state::{LaunchSpec, ShellState};
use crate::{ActiveSim, OldRuins, PaintHits};

#[derive(Clone)]
pub struct Moment {
    level: String,
    session: Arc<SimSession>,
    cam_mode: CameraMode,
    paint_hits: PaintHits,
}

impl std::fmt::Debug for Moment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Moment({} at {:.1} s)",
            self.level, self.session.sim_time
        )
    }
}

impl Moment {
    /// Puts the kept game in place of the one a reload has just built on the same level.
    pub fn restore(&self, sim: &mut ActiveSim) {
        let fresh = std::mem::replace(&mut sim.session, (*self.session).clone());
        sim.session.world.particle_detail = fresh.world.particle_detail;
        sim.session.profanity_vo = fresh.profanity_vo;
        sim.session.bail_out_dive = fresh.bail_out_dive;
        sim.session.events.clear();
        sim.cam_mode = self.cam_mode;
        sim.paint_hits = self.paint_hits.clone();
        sim.old_ruins = OldRuins::of(&sim.session);
        sim.snapshot_previous_poses();
    }

    /// For a game started from the command line, which has no launch of its own.
    pub fn launch_spec(&self) -> LaunchSpec {
        LaunchSpec {
            level: self.level.clone(),
            mode: self.session.requested_mode,
            is_mission: self.session.mission_runtime.is_some(),
            vehicle_vdf: None,
            custom_vdf: None,
            solo_bots: None,
            ai_skill: None,
            time_limit_min: None,
            condition_limit: None,
            low_gravity: self.session.low_gravity,
            land_mines: self.session.land_mines,
            weather: self.session.lost_weather,
            custom_ai_roster: None,
        }
    }

    pub fn is_on(&self, level: &str) -> bool {
        self.level
            .eq_ignore_ascii_case(level.trim_end_matches(".msa"))
    }
}

impl ShellState {
    /// Keeps the running game, or says why it cannot.
    pub fn save_moment(&mut self, sim: Option<&ActiveSim>) -> String {
        let Some(sim) = sim else {
            return "There is no game to save.".into();
        };
        if sim.session.local_peer_id.is_some() {
            return "An online game cannot be saved.".into();
        }
        if self.match_result.is_some() || sim.session.mode_runtime.match_over {
            return "This game is over.".into();
        }
        if sim.session.awaiting_respawn() {
            return "You cannot save while you are dead.".into();
        }
        if sim.scene.playing() {
            return "You cannot save during a scene.".into();
        }
        self.moment = Some(Moment {
            level: self.active_level.clone(),
            session: Arc::new(sim.session.clone()),
            cam_mode: sim.cam_mode,
            paint_hits: sim.paint_hits.clone(),
        });
        "Saved here. It is kept until you start another game or leave Open82.".into()
    }

    /// The kept moment, if it belongs to the game that is running or has just been lost.
    pub fn usable_moment(&self) -> Option<&Moment> {
        self.moment
            .as_ref()
            .filter(|m| self.lost_features && m.is_on(&self.active_level))
    }
}
