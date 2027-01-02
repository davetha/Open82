//! Dragging parts between the garage list and the car's bays, as the 1999 manual describes.

use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform};
use bevy::window::PrimaryWindow;

use crate::ActiveVfs;
use crate::shell::art::ShellArtCache;
use crate::shell::garage::{grid_for_vehicle, weapons_with_lost};
use crate::shell::state::{ShellCatalogRes, ShellScreen, ShellState};
use crate::shell::ui::{PendingShellActions, ShellAction, ShellScrollBody, ShellUiRoot, TAP_SLOP};

pub type BayCell = (usize, u32, u32);

#[derive(Resource, Default)]
pub struct GarageDrag {
    press: Option<Press>,
}

struct Press {
    start: Vec2,
    at: Vec2,
    touch: Option<u64>,
    /// The bay square under the press, for a plain click.
    cell: Option<BayCell>,
    part: Option<usize>,
    /// Where the part was gripped, as a fraction of its size.
    grip: Vec2,
    ghost: Option<Entity>,
}

/// A press on a bay square becomes a click or a drag only once the pointer moves or lets go.
#[allow(clippy::too_many_arguments)]
pub fn garage_drag_system(
    mut commands: Commands,
    shell: Option<ResMut<ShellState>>,
    catalog: Res<ShellCatalogRes>,
    vfs: Res<ActiveVfs>,
    mouse: Res<ButtonInput<MouseButton>>,
    touches: Res<Touches>,
    window_q: Query<&Window, With<PrimaryWindow>>,
    mut drag: ResMut<GarageDrag>,
    mut pending: ResMut<PendingShellActions>,
    mut art: ResMut<ShellArtCache>,
    mut images: ResMut<Assets<Image>>,
    root: Query<(Entity, &ComputedNode), With<ShellUiRoot>>,
    scroll_body: Query<(), With<ShellScrollBody>>,
    buttons: Query<(&ComputedNode, &UiGlobalTransform, &ShellAction)>,
    mut ghosts: Query<&mut Node>,
) {
    let (Some(mut shell), Ok(win), Ok((root, root_node))) =
        (shell, window_q.single(), root.single())
    else {
        return;
    };
    // The phone layout scrolls with the finger, so parts are tapped there.
    let usable = shell.open
        && shell.screen == ShellScreen::Garage
        && shell.open_dropdown.is_none()
        && scroll_body.is_empty();
    if !usable {
        if let Some(ghost) = drag.press.take().and_then(|p| p.ghost) {
            commands.entity(ghost).despawn();
            shell.dragged_from = None;
        }
        return;
    }
    let scale = win.scale_factor();
    let hit = |at: Vec2| {
        buttons
            .iter()
            .filter(move |(node, tf, _)| node.contains_point(**tf, at))
            .map(|(_, _, action)| action)
    };
    let cell_at = |at: Vec2| {
        hit(at).find_map(|action| match action {
            ShellAction::GarageClickBayCell(b, x, y) => Some((*b, *x, *y)),
            _ => None,
        })
    };
    let weapons = || weapons_with_lost(&catalog.garage, shell.lost_features);

    let touched = touches.iter_just_pressed().next();
    let pressed = touched.map(|t| t.position() * scale).or_else(|| {
        win.physical_cursor_position()
            .filter(|_| mouse.just_pressed(MouseButton::Left))
    });
    if let Some(at) = pressed
        && drag.press.is_none()
    {
        let cell = cell_at(at);
        let mut part = hit(at).find_map(|action| match action {
            ShellAction::GarageSelectPart(i) => Some(*i),
            _ => None,
        });
        let mut grip = Vec2::splat(0.5);
        if let Some((bay, x, y)) = cell
            && let Some(grid) = grid_for_vehicle(&catalog.garage, &shell.current_vehicle(&catalog))
            && let Some(space) = grid.spaces.get(bay)
        {
            let weapons = weapons();
            if let Some(placed) = shell.garage.part_at(&space.name, x, y, &weapons) {
                part = weapons
                    .iter()
                    .position(|w| w.id.eq_ignore_ascii_case(&placed.part_id));
                if let Some(w) = part.map(|i| &weapons[i]) {
                    grip = Vec2::new((x - placed.x) as f32 + 0.5, (y - placed.y) as f32 + 0.5)
                        / Vec2::new(w.width.max(1) as f32, w.height.max(1) as f32);
                }
            }
        }
        if cell.is_some() || part.is_some() {
            drag.press = Some(Press {
                start: at,
                at,
                touch: touched.map(|t| t.id()),
                cell,
                part,
                grip,
                ghost: None,
            });
        }
    }

    let Some(press) = drag.press.as_mut() else {
        return;
    };
    let (now, released) = match press.touch {
        Some(id) => (
            touches
                .get_pressed(id)
                .or_else(|| touches.get_released(id))
                .map(|t| t.position() * scale),
            touches.get_pressed(id).is_none(),
        ),
        None => (
            win.physical_cursor_position(),
            !mouse.pressed(MouseButton::Left),
        ),
    };
    press.at = now.unwrap_or(press.at);
    let moved = press.ghost.is_some() || press.at.distance(press.start) > TAP_SLOP * scale;

    let square = buttons
        .iter()
        .find(|(_, _, action)| matches!(action, ShellAction::GarageClickBayCell(..)))
        .map(|(node, _, _)| node.size().x)
        .unwrap_or(0.0);
    let picture = press.part.filter(|_| moved && square > 0.0).and_then(|i| {
        let weapon = weapons().into_iter().nth(i)?;
        let size = Vec2::new(weapon.width as f32, weapon.height as f32) * square;
        Some((size, weapon.sprite_file))
    });
    if let Some((size, file)) = picture {
        let corner = press.at - size * press.grip;
        if released {
            let bays = bounds_of_bays(&buttons);
            // i82shell 0x10003f00: the nearest row and column first, then the ones on the other
            // side of the corner, rows before columns.
            const SIDES: [f32; 3] = [0.5, 0.01, 0.99];
            let corners: Vec<_> = SIDES
                .iter()
                .flat_map(|x| SIDES.map(|y| corner + Vec2::new(*x, y) * square))
                .filter_map(cell_at)
                .collect();
            pending.actions.push(ShellAction::GarageDropPart {
                part: press.part.unwrap_or_default(),
                from: press.cell,
                corners,
                under: cell_at(press.at),
                off_car: !bays.contains(press.at),
            });
        } else {
            let to_ui = root_node.inverse_scale_factor();
            let (left, top) = (Val::Px(corner.x * to_ui), Val::Px(corner.y * to_ui));
            if let Some(mut node) = press.ghost.and_then(|g| ghosts.get_mut(g).ok()) {
                (node.left, node.top) = (left, top);
            } else if press.ghost.is_none()
                && let Some(image) = art.ensure(&file, vfs.provider.as_ref(), &mut images)
            {
                shell.dragged_from = press.cell;
                // Lights up the bays that take this part.
                if press.cell.is_some()
                    && let Some(part) = press.part
                {
                    pending.actions.push(ShellAction::GarageSelectPart(part));
                }
                let ghost = commands
                    .spawn((
                        ChildOf(root),
                        ImageNode {
                            image,
                            color: Color::srgba(1.0, 1.0, 1.0, 0.85),
                            image_mode: NodeImageMode::Stretch,
                            ..default()
                        },
                        GlobalZIndex(240),
                        Node {
                            position_type: PositionType::Absolute,
                            left,
                            top,
                            width: Val::Px(size.x * to_ui),
                            height: Val::Px(size.y * to_ui),
                            ..default()
                        },
                    ))
                    .id();
                press.ghost = Some(ghost);
            }
        }
    } else if released
        && !moved
        && let Some((bay, x, y)) = press.cell
    {
        pending
            .actions
            .push(ShellAction::GarageClickBayCell(bay, x, y));
    }
    if released && let Some(ghost) = drag.press.take().and_then(|p| p.ghost) {
        commands.entity(ghost).despawn();
        shell.dragged_from = None;
        shell.dirty = true;
    }
}

fn bounds_of_bays(buttons: &Query<(&ComputedNode, &UiGlobalTransform, &ShellAction)>) -> Rect {
    buttons
        .iter()
        .filter(|(_, _, action)| matches!(action, ShellAction::GarageClickBayCell(..)))
        .map(|(node, tf, _)| Rect::from_center_size(tf.translation, node.size()))
        .reduce(|a, b| a.union(b))
        .unwrap_or_default()
}
