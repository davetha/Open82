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
