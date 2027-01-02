//! Drops on the screen in rain, storms, wind and bugs: retail particle 40 (`0x100c9a83`,
//! `0x1019376d`), a 16 px `pfx_drop.tga` that fades out over about two seconds.

use bevy::prelude::*;

use i82_render::sky::UndergroundLightingConfig;

use crate::{ActiveSim, FlyCamera, VfxAssets};

/// Ours: retail has no limit, but a fast car would fill the UI tree.
const MAX_DROPS: usize = 120;

#[derive(Component)]
pub struct ScreenDrop {
    age: f32,
    life: f32,
}

fn alpha(age: f32, life: f32) -> f32 {
    ((life - age) / (life * 0.25)).clamp(0.0, 1.0)
}

pub fn screen_drops_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<ResMut<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    underground: Option<Res<UndergroundLightingConfig>>,
    eye: Query<&GlobalTransform, With<FlyCamera>>,
    mut drops: Query<(Entity, &mut ScreenDrop, &mut ImageNode)>,
) {
    let mut live = 0;
    for (entity, mut drop, mut image) in &mut drops {
        drop.age += time.delta_secs();
        if drop.age >= drop.life {
            commands.entity(entity).despawn();
        } else {
            live += 1;
            image.color.set_alpha(alpha(drop.age, drop.life));
        }
    }
    let Some(mut sim) = sim else { return };
    if sim.session.screen_drops.is_empty() {
        return;
    }
    let fresh = std::mem::take(&mut sim.session.screen_drops);
    if let Ok(eye) = eye.single()
        && crate::weather::out_of_the_rain(
            &sim.session.world,
            underground.as_deref(),
            eye.translation(),
        )
    {
        return;
    }
    let Some(texture) = vfx.and_then(|v| v.screen_drop_tex.clone()) else {
        return;
    };
    let mut rng = time.elapsed().subsec_nanos();
    for at in fresh.into_iter().take(MAX_DROPS.saturating_sub(live)) {
        commands.spawn((
            ScreenDrop {
                age: 0.0,
                life: 1.5 + crate::puffs::unit(&mut rng),
            },
            ImageNode::new(texture.clone()),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(at.x * 100.0),
                top: Val::Percent(at.y * 100.0),
                width: Val::Px(16.0),
                height: Val::Px(16.0),
                ..default()
            },
            // Behind the HUD.
            GlobalZIndex(-10),
            Pickable::IGNORE,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drops_fade_over_the_last_quarter_of_their_life() {
        assert_eq!(alpha(0.0, 2.0), 1.0);
        assert_eq!(alpha(1.25, 2.0), 1.0);
        assert_eq!(alpha(1.75, 2.0), 0.5);
        assert_eq!(alpha(2.0, 2.0), 0.0);
    }
}
