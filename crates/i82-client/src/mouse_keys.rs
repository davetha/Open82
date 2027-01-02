//! The 1999 key screen took mouse buttons too. Here they arrive as keys no keyboard sends.
//! The left button always fires, so that a menu click can never lose it.
use bevy::input::keyboard::{Key, KeyboardInput, NativeKey};
use bevy::input::mouse::MouseButtonInput;
use bevy::prelude::*;

fn stands_for(button: MouseButton) -> Option<KeyCode> {
    match button {
        MouseButton::Right => Some(KeyCode::F21),
        MouseButton::Middle => Some(KeyCode::F22),
        // In a browser these two leave the page.
        #[cfg(not(target_arch = "wasm32"))]
        MouseButton::Back => Some(KeyCode::F23),
        #[cfg(not(target_arch = "wasm32"))]
        MouseButton::Forward => Some(KeyCode::F24),
        _ => None,
    }
}

pub fn label(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::F21 => "Right Mouse",
        KeyCode::F22 => "Middle Mouse",
        KeyCode::F23 => "Mouse Back",
        KeyCode::F24 => "Mouse Forward",
        _ => return None,
    })
}

/// Runs before Bevy reads the keyboard, which then treats them as any other key.
pub fn mouse_buttons_as_keys(
    mut clicks: MessageReader<MouseButtonInput>,
    mut keys: MessageWriter<KeyboardInput>,
) {
    for click in clicks.read() {
        if let Some(key_code) = stands_for(click.button) {
            keys.write(KeyboardInput {
                key_code,
                logical_key: Key::Unidentified(NativeKey::Unidentified),
                state: click.state,
                text: None,
                repeat: false,
                window: click.window,
            });
        }
    }
}

/// 0x100fd917: fifty counts in one picture are full lock, and a mouse at rest steers straight.
/// The original ran at about thirty pictures a second, so the counts are taken over that time.
#[cfg(any(not(target_arch = "wasm32"), test))]
#[derive(Default)]
pub struct Wheel {
    counts: f32,
    time: f32,
    steer: f32,
    /// For how long the mouse has been still.
    idle: f32,
}

#[cfg(any(not(target_arch = "wasm32"), test))]
impl Wheel {
    fn turn(&mut self, counts: f32, dt: f32) -> Option<f32> {
        const PICTURE: f32 = 1. / 30.;
        self.counts += counts;
        self.time += dt;
        self.idle = if counts == 0. { self.idle + dt } else { 0. };
        if self.time >= PICTURE {
            let pictures = (self.time / PICTURE).max(1.);
            self.steer = (self.counts / pictures / 50.).clamp(-1., 1.);
            (self.counts, self.time) = (0., 0.);
        }
        // Then the keys ramp as usual.
        (self.idle < 0.25).then_some(self.steer)
    }
}

/// Holds the pointer in the window while it steers, and lets it go for every menu.
#[cfg(not(target_arch = "wasm32"))]
pub fn mouse_steering_system(
    time: Res<Time>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    shell: Option<Res<crate::shell::state::ShellState>>,
    sim: Option<ResMut<crate::ActiveSim>>,
    window: Option<
        Single<(&Window, &mut bevy::window::CursorOptions), With<bevy::window::PrimaryWindow>>,
    >,
    mut wheel: Local<Wheel>,
) {
    let (Some(shell), Some(mut sim), Some(window)) = (shell, sim, window) else {
        return;
    };
    let (window, mut cursor) = window.into_inner();
    let driving = sim.session.player_control != i82_sim::pedestrian::ControlMode::OnFoot
        && !sim.session.awaiting_respawn()
        && !sim.session.mode_runtime.match_over;
    let busy = shell.open || shell.ingame_chat_open || sim.show_wireframe_map || sim.frozen;
    let steers = shell.mouse_steering && !busy && window.focused && driving;
    let grab = if steers {
        bevy::window::CursorGrabMode::Locked
    } else {
        bevy::window::CursorGrabMode::None
    };
    if cursor.grab_mode != grab {
        cursor.grab_mode = grab;
        cursor.visible = !steers;
        *wheel = Wheel {
            idle: 1.,
            ..default()
        };
    }
    let steer = if steers {
        wheel.turn(motion.delta.x, time.delta_secs())
    } else {
        None
    };
    if sim.mouse_steer != steer {
        sim.mouse_steer = steer;
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(
        PreUpdate,
        mouse_buttons_as_keys.before(bevy::input::InputSystems),
    );
}

#[test]
fn a_mouse_button_works_as_a_key() {
    use bevy::input::ButtonState;
    let mut app = App::new();
    app.add_plugins((bevy::input::InputPlugin, plugin));
    let window = app.world_mut().spawn_empty().id();
    let click = |app: &mut App, button, state| {
        app.world_mut().write_message(MouseButtonInput {
            button,
            state,
            window,
        });
        app.update();
        app.world().resource::<ButtonInput<KeyCode>>().clone()
    };
    let keys = click(&mut app, MouseButton::Left, ButtonState::Pressed);
    assert_eq!(keys.get_pressed().count(), 0);
    let keys = click(&mut app, MouseButton::Right, ButtonState::Pressed);
    assert!(keys.just_pressed(KeyCode::F21));
    let keys = click(&mut app, MouseButton::Right, ButtonState::Released);
    assert!(!keys.pressed(KeyCode::F21));
    for code in [KeyCode::F21, KeyCode::F22, KeyCode::F23, KeyCode::F24] {
        assert!(label(code).is_some());
        assert!(crate::keycode_to_name(code).is_some());
    }
}

#[test]
fn fifty_counts_a_picture_are_full_lock() {
    for fps in [30., 120.] {
        let mut wheel = Wheel::default();
        let mut steer = None;
        for _ in 0..fps as i32 {
            steer = wheel.turn(25. * 30. / fps, 1. / fps);
        }
        assert!((steer.unwrap() - 0.5).abs() < 0.01, "{fps}: {steer:?}");
        for _ in 0..(fps * 0.1) as i32 {
            steer = wheel.turn(0., 1. / fps);
        }
        assert_eq!(steer, Some(0.));
        for _ in 0..(fps * 0.3) as i32 {
            steer = wheel.turn(0., 1. / fps);
        }
        assert_eq!(steer, None);
    }
}
