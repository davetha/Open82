//! Desktop controllers, with the same layout as the browser's `pollPhysicalGamepad`.

use std::time::Duration;

use bevy::input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;

use crate::ActiveSim;
use crate::pad_map::PadMap;
use crate::shell::state::ShellState;
use crate::shell::ui::{PadMenu, PendingShellActions, ShellAction};

const STICK_DEADZONE: f32 = 0.12;

/// Bevy's buttons in the order of `pad_map`.
const BUTTONS: [GamepadButton; 16] = [
    GamepadButton::South,
    GamepadButton::East,
    GamepadButton::West,
    GamepadButton::North,
    GamepadButton::LeftTrigger,
    GamepadButton::RightTrigger,
    GamepadButton::LeftTrigger2,
    GamepadButton::RightTrigger2,
    GamepadButton::Select,
    GamepadButton::Start,
    GamepadButton::LeftThumb,
    GamepadButton::RightThumb,
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

/// Jobs (see `pad_map::JOBS`) that trigger a game action once per press.
const ACTIONS: [(u8, &str); 6] = [
    (11, "target_enemy"),
    (3, "exit_enter"),
    (15, "cycle_weapon"),
    (14, "cycle_special"),
    (12, "cycle_camera"),
    (13, "horn"),
];

/// The same jobs while Back is held. Back on its own shows the scores.
const WITH_BACK: [(u8, &str); 7] = [
    (2, "respawn"),
    (12, "map"),
    (13, "headlights"),
    (14, "group_weapons"),
    (15, "target_friendly"),
    (3, "poetry"),
    (11, "start_engine"),
];

const MENU_STEPS: [(GamepadButton, Vec2); 4] = [
    (GamepadButton::DPadUp, Vec2::NEG_Y),
    (GamepadButton::DPadDown, Vec2::Y),
    (GamepadButton::DPadLeft, Vec2::NEG_X),
    (GamepadButton::DPadRight, Vec2::X),
];

/// `(gas, brake, steer, handbrake, fire, special, steer is analog)`, or `None` at rest.
fn driving_input(pad: &Gamepad, map: &PadMap) -> Option<(f32, f32, f32, bool, bool, bool, bool)> {
    let held = |job| pad.pressed(BUTTONS[usize::from(map.button(job))]);
    let level = |job| match pad.get(BUTTONS[usize::from(map.button(job))]) {
        Some(v) if v != 0.0 => v.clamp(0.0, 1.0),
        _ => f32::from(u8::from(held(job))),
    };
    let gas = level(7);
    let brake = level(6);
    let stick = pad.get(GamepadAxis::LeftStickX).unwrap_or(0.0);
    let steer = if stick.abs() < STICK_DEADZONE {
        0.0
    } else {
        stick.clamp(-1.0, 1.0)
    };
    let handbrake = held(2);
    let fire = held(0) || held(5);
    let special = held(1) || held(4);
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
    mut shell_actions: ResMut<PendingShellActions>,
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
    let map = shell.as_deref().map(|s| s.pad_map).unwrap_or_default();
    if let Some(shell) = shell.as_deref_mut().filter(|s| s.open) {
        for (_, pad) in &pads {
            if shell.rebinding_pad.is_some() {
                let pressed = BUTTONS.iter().position(|b| pad.just_pressed(*b));
                shell_actions
                    .actions
                    .extend(pressed.map(|b| ShellAction::OptionsAssignPad(b as u8)));
                continue;
            }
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
        .find_map(|(_, p)| driving_input(p, &map))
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
            let button = |job| BUTTONS[usize::from(map.button(job))];
            let back = pad.pressed(button(8));
            let actions = if back { &WITH_BACK[..] } else { &ACTIONS[..] };
            if pad.just_pressed(button(8)) {
                *back_used = false;
            }
            for &(job, action) in actions {
                if pad.just_pressed(button(job)) {
                    *back_used |= back;
                    sim.pending_actions.push(action.to_string());
                }
            }
            if pad.just_released(button(8)) && !*back_used {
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
        let mut map = PadMap::default();
        assert_eq!(driving_input(&pad, &map), None);
        pad.analog_mut().set(GamepadAxis::LeftStickX, 0.05);
        assert_eq!(driving_input(&pad, &map), None, "stick drift");
        pad.analog_mut().set(GamepadAxis::LeftStickX, -0.5);
        pad.analog_mut().set(GamepadButton::RightTrigger2, 0.75);
        pad.digital_mut().press(GamepadButton::South);
        pad.digital_mut().press(GamepadButton::LeftTrigger);
        assert_eq!(
            driving_input(&pad, &map),
            Some((0.75, 0.0, -0.5, false, true, true, true))
        );
        // Gas on A and fire on the trigger.
        map.assign(7, 0);
        assert_eq!(
            driving_input(&pad, &map),
            Some((1.0, 0.0, -0.5, false, false, true, true))
        );
        pad.digital_mut().press(GamepadButton::RightTrigger2);
        assert!(driving_input(&pad, &map).is_some_and(|i| i.4));
    }
}
