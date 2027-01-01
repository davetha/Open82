//! Scripted mission scenes: their camera, skipping them, and their spoken lines.

use bevy::prelude::*;
use i82_audio::I82AudioBank;
use i82_sim::{CameraMode, mission::MissionRuntime};

use crate::ActiveSim;
#[cfg(not(target_arch = "wasm32"))]
use crate::shell::state::ShellState;

/// Scripts poll the skip key, not always on every tick.
const SKIP_HOLD: f32 = 0.25;

type View = (Vec3, Quat, u32);

#[derive(Debug)]
pub struct Scene {
    playing: bool,
    view: Option<View>,
    previous: Option<View>,
    /// The player's own view, put back after the scene (0x100c6200).
    own_view: Option<CameraMode>,
    skip_left: f32,
    escape_used: bool,
    fire_was_held: bool,
    /// Lines to start; `None` stops the current one.
    voice: Vec<Option<String>>,
    #[cfg(target_arch = "wasm32")]
    voice_id: u32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            playing: false,
            view: None,
            previous: None,
            own_view: None,
            skip_left: 0.,
            escape_used: false,
            // A player who is already firing when a mission starts does not mean to skip.
            fire_was_held: true,
            // A line of the previous mission may still be playing.
            voice: vec![None],
            #[cfg(target_arch = "wasm32")]
            voice_id: 0,
        }
    }
}

impl Scene {
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// The Escape key skips a scene first. Where that has no effect, a second press opens the menu.
    pub fn escape(&mut self) -> bool {
        if !self.playing || self.escape_used {
            return false;
        }
        self.escape_used = true;
        self.skip_left = SKIP_HOLD;
        true
    }

    /// Space, Enter and the fire button skip too. The original only takes Escape.
    pub fn other_keys(&mut self, pressed: bool, fire_held: bool) {
        let was_held = std::mem::replace(&mut self.fire_was_held, fire_held);
        let fire = fire_held && !was_held;
        if self.playing && (pressed || fire) {
            self.skip_left = SKIP_HOLD;
        }
    }

    pub fn skipping(&self) -> bool {
        self.skip_left > 0.
    }

    pub fn after_step(&mut self, runtime: &MissionRuntime, mode: &mut CameraMode, dt: f32) {
        self.playing = runtime.scene_playing();
        self.previous = self.view;
        self.view = runtime.scene_view();
        self.skip_left = (self.skip_left - dt).max(0.);
        if self.playing {
            if *mode != CameraMode::FreeCam {
                self.own_view.get_or_insert(*mode);
                *mode = CameraMode::Chase;
            }
        } else {
            self.skip_left = 0.;
            self.escape_used = false;
            if let Some(own) = self.own_view.take() {
                *mode = own;
            }
        }
    }

    pub fn camera(&self, alpha: f32) -> Option<Transform> {
        let (mut eye, mut look, shot) = self.view?;
        if let Some((from, turn, _)) = self.previous.filter(|p| p.2 == shot) {
            eye = from.lerp(eye, alpha);
            look = turn.slerp(look, alpha);
        }
        Some(Transform::from_translation(eye).looking_to(look * Vec3::Z, look * Vec3::Y))
    }

    pub fn say(&mut self, clip: Option<&str>) {
        self.voice.push(clip.map(str::to_owned));
    }
}

/// Plays the mission's lines and tells the script how long each one takes.
#[cfg(not(target_arch = "wasm32"))]
pub fn mission_voice_system(
    mut commands: Commands,
    sim: Option<ResMut<ActiveSim>>,
    shell: Option<Res<ShellState>>,
    vfs: Res<crate::ActiveVfs>,
    bank: Option<ResMut<I82AudioBank>>,
    assets: Option<ResMut<Assets<AudioSource>>>,
    speaking: Query<(Entity, Option<&AudioSink>), With<i82_audio::MissionVoice>>,
) {
    let Some(mut sim) = sim else {
        speaking
            .iter()
            .for_each(|(entity, _)| commands.entity(entity).despawn());
        return;
    };
    let paused = shell.is_some_and(|s| s.open) && sim.session.local_peer_id.is_none();
    for (_, sink) in &speaking {
        match sink {
            Some(sink) if paused && !sink.is_paused() => sink.pause(),
            Some(sink) if !paused && sink.is_paused() => sink.play(),
            _ => {}
        }
    }
    if sim.scene.voice.is_empty() {
        return;
    }
    let requests = std::mem::take(&mut sim.scene.voice);
    speaking
        .iter()
        .for_each(|(entity, _)| commands.entity(entity).despawn());
    // Only the last line of a frame can still be the current one.
    let Some(Some(clip)) = requests.last() else {
        return;
    };
    let seconds = match (bank, assets) {
        (Some(mut bank), Some(mut assets)) => i82_audio::play_mission_voice(
            &mut commands,
            &mut bank,
            vfs.provider.as_ref(),
            &mut assets,
            clip,
        ),
        _ => i82_audio::mission_voice_seconds(vfs.provider.as_ref(), clip),
    };
    if let Some(runtime) = sim.session.mission_runtime.as_mut() {
        runtime.voice_length(seconds);
    }
}

/// The page plays the lines and reports their length by number.
#[cfg(target_arch = "wasm32")]
pub fn mission_voice_system(sim: Option<ResMut<ActiveSim>>, bank: Option<Res<I82AudioBank>>) {
    use crate::wasm_entry;
    let Some(mut sim) = sim else {
        return;
    };
    let reported = wasm_entry::take_voice_length();
    if let Some((id, seconds)) = reported
        && id == sim.scene.voice_id
        && sim.scene.voice.is_empty()
        && let Some(runtime) = sim.session.mission_runtime.as_mut()
    {
        runtime.voice_length(seconds);
    }
    let volume = if bank.is_some_and(|b| b.muted) {
        0.
    } else {
        0.84
    };
    for line in std::mem::take(&mut sim.scene.voice) {
        match line {
            Some(clip) => {
                sim.scene.voice_id = wasm_entry::next_voice_id();
                let id = sim.scene.voice_id;
                wasm_entry::queue_audio_event_json(format!(
                    "{{\"line\":{id},\"vo\":\"{clip}\",\"vol\":{volume}}}"
                ));
            }
            None => wasm_entry::queue_audio_event_json("{\"stopLine\":true}".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_skips_a_scene_once_and_then_opens_the_menu() {
        let mut scene = Scene::default();
        assert!(!scene.escape());
        scene.playing = true;
        assert!(scene.escape() && scene.skipping());
        assert!(!scene.escape());
    }

    #[test]
    fn holding_fire_into_a_scene_does_not_skip_it() {
        let mut scene = Scene::default();
        scene.playing = true;
        scene.other_keys(false, true);
        assert!(!scene.skipping());
        scene.other_keys(false, false);
        scene.other_keys(false, true);
        assert!(scene.skipping());
    }

    #[test]
    fn the_camera_glides_within_a_shot_and_cuts_between_shots() {
        let mut scene = Scene::default();
        let at = |x, shot| Some((Vec3::new(x, 5., 0.), Quat::IDENTITY, shot));
        (scene.previous, scene.view) = (at(0., 1), at(2., 1));
        let camera = scene.camera(0.5).unwrap();
        assert_eq!(camera.translation.x, 1.);
        assert!(camera.forward().distance(Vec3::Z) < 1e-5);
        scene.view = at(9., 2);
        assert_eq!(scene.camera(0.5).unwrap().translation.x, 9.);
    }
}
