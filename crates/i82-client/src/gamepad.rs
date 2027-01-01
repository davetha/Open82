//! Desktop controllers, with the same layout as the browser's `pollPhysicalGamepad`.

use std::time::Duration;

use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;

use crate::ActiveSim;
use crate::shell::state::ShellState;
use crate::shell::ui::PadMenu;

const STICK_DEADZONE: f32 = 0.12;

/// Buttons that trigger a game action once per press.
const ACTIONS: [(GamepadButton, &str); 6] = [
    (GamepadButton::RightThumb, "target_enemy"),
    (GamepadButton::North, "exit_enter"),
    (GamepadButton::DPadRight, "cycle_weapon"),
    (GamepadButton::DPadLeft, "cycle_special"),
    (GamepadButton::DPadUp, "cycle_camera"),
    (GamepadButton::DPadDown, "horn"),
];

/// The same pad buttons while Back is held. Back on its own shows the scores.
const WITH_BACK: [(GamepadButton, &str); 6] = [
    (GamepadButton::West, "respawn"),
    (GamepadButton::DPadUp, "map"),
    (GamepadButton::DPadDown, "headlights"),
    (GamepadButton::DPadLeft, "group_weapons"),
    (GamepadButton::DPadRight, "target_friendly"),
    (GamepadButton::North, "poetry"),
];

const MENU_STEPS: [(GamepadButton, Vec2); 4] = [
    (GamepadButton::DPadUp, Vec2::NEG_Y),
    (GamepadButton::DPadDown, Vec2::Y),
    (GamepadButton::DPadLeft, Vec2::NEG_X),
    (GamepadButton::DPadRight, Vec2::X),
];

/// `(gas, brake, steer, handbrake, fire, special, steer is analog)`, or `None` at rest.
fn driving_input(pad: &Gamepad) -> Option<(f32, f32, f32, bool, bool, bool, bool)> {
    let level = |b| pad.get(b).unwrap_or(0.0).clamp(0.0, 1.0);
    let gas = level(GamepadButton::RightTrigger2);
    let brake = level(GamepadButton::LeftTrigger2);
    let stick = pad.get(GamepadAxis::LeftStickX).unwrap_or(0.0);
    let steer = if stick.abs() < STICK_DEADZONE {
        0.0
    } else {
        stick.clamp(-1.0, 1.0)
    };
    let handbrake = pad.pressed(GamepadButton::West);
    let fire = pad.any_pressed([GamepadButton::South, GamepadButton::RightTrigger]);
    let special = pad.any_pressed([GamepadButton::East, GamepadButton::LeftTrigger]);
    (gas > 0.01 || brake > 0.01 || steer != 0.0 || handbrake || fire || special).then_some((
        gas,
        brake,
        steer,
        handbrake,
        fire,
        special,
        steer != 0.0,
    ))
}

pub fn read_gamepads(
    pads: Query<(Entity, &Gamepad)>,
    mut shell: Option<ResMut<ShellState>>,
    mut sim: Option<ResMut<ActiveSim>>,
    mut menu: ResMut<PadMenu>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
    mut was_driving: Local<bool>,
    mut back_used: Local<bool>,
) {
    if let Some(shell) = shell.as_deref_mut()
        && pads
            .iter()
            .any(|(_, p)| p.just_pressed(GamepadButton::Start))
    {
        shell.escape_or_skip(sim.as_deref_mut());
    }
    if let Some(shell) = shell.as_deref_mut().filter(|s| s.open) {
        for (_, pad) in &pads {
            if let Some((_, step)) = MENU_STEPS.iter().find(|(b, _)| pad.just_pressed(*b)) {
                menu.step = Some(*step);
            }
            menu.press |= pad.just_pressed(GamepadButton::South);
            if pad.just_pressed(GamepadButton::East) {
                shell.handle_escape();
            }
        }
    }
    let Some(mut sim) = sim else {
        return;
    };
    let shake = sim.rumble.take();
    let menu_open = shell.as_deref().is_some_and(|s| s.open);
    let input = pads
        .iter()
        .find_map(|(_, p)| driving_input(p))
        .filter(|_| !menu_open);
    if input.is_some() || *was_driving {
        *was_driving = input.is_some();
        sim.gamepad_input = input;
    }
    let look = |axis| {
        pads.iter()
            .filter_map(|(_, p)| p.get(axis))
            .find(|v| v.abs() > 0.3)
            .filter(|_| !menu_open)
            .unwrap_or(0.0)
    };
    sim.gamepad_look = (
        look(GamepadAxis::RightStickX),
        look(GamepadAxis::RightStickY),
    );
    for (entity, pad) in &pads {
        if !menu_open {
            let back = pad.pressed(GamepadButton::Select);
            let actions = if back { &WITH_BACK[..] } else { &ACTIONS[..] };
            if pad.just_pressed(GamepadButton::Select) {
                *back_used = false;
            }
            for &(button, action) in actions {
                if pad.just_pressed(button) {
                    *back_used |= back;
                    sim.pending_actions.push(action.to_string());
                }
            }
            if pad.just_released(GamepadButton::Select) && !*back_used {
                sim.pending_actions.push("scoreboard".to_string());
            }
        }
        if let Some((strong_motor, weak_motor, ms)) = shake {
            rumble.write(GamepadRumbleRequest::Add {
                duration: Duration::from_millis(u64::from(ms.clamp(40, 800))),
                intensity: GamepadRumbleIntensity {
                    strong_motor,
                    weak_motor,
                },
                gamepad: entity,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_input_matches_the_browser_layout() {
        let mut pad = Gamepad::default();
        assert_eq!(driving_input(&pad), None);
        pad.analog_mut().set(GamepadAxis::LeftStickX, 0.05);
        assert_eq!(driving_input(&pad), None, "stick drift");
        pad.analog_mut().set(GamepadAxis::LeftStickX, -0.5);
        pad.analog_mut().set(GamepadButton::RightTrigger2, 0.75);
        pad.digital_mut().press(GamepadButton::South);
        pad.digital_mut().press(GamepadButton::LeftTrigger);
        assert_eq!(
            driving_input(&pad),
            Some((0.75, 0.0, -0.5, false, true, true, true))
        );
    }
}
