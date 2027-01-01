//! What a destroyed car leaves behind. In the original the wreck is an object of its own for
//! 15 seconds (`0x10068690`), so it still burns there after its driver is back in a new car.

use crate::SimVehicleVisual;
use bevy::prelude::*;
use i82_render::VehicleWheel;

use crate::{ActiveSim, FlyCamera, FlyingDebris, ParticleVfx, RetailFireColumnVfx, VfxAssets};

const WRECK_SECONDS: f32 = 15.0;
const FIRE_EVERY: f32 = 0.3;

#[derive(Component)]
pub struct LeftWreck {
    age: f32,
    next_fire: f32,
    seed: u32,
}

/// Cuts the old model loose from its car, which is alive again somewhere else.
pub fn leave_wreck(commands: &mut Commands, wreck: Entity, vehicle: u32, dead_for: f32) {
    if dead_for >= WRECK_SECONDS {
        commands.entity(wreck).despawn();
        return;
    }
    commands
        .entity(wreck)
        .remove::<SimVehicleVisual>()
        .insert(LeftWreck {
            age: dead_for,
            next_fire: FIRE_EVERY,
            seed: vehicle.wrapping_mul(7919),
        });
}

/// 0x10068a18: all four wheels fly off for 5 seconds.
pub fn throw_wheel(
    commands: &mut Commands,
    arena: Entity,
    (entity, wheel, tf): (Entity, &VehicleWheel, &Transform),
    (car, speed, id): (Transform, Vec3, u32),
    floor_y: f32,
) {
    let seed = id.wrapping_mul(31) ^ (wheel.wheel_index as u32 + 1).wrapping_mul(7919);
    let part = |shift: u32| ((seed.wrapping_mul(1_664_525) >> shift) & 0xff) as f32 / 255.0;
    let out = (car.rotation * Vec3::X * wheel.base_pos.x).normalize_or(Vec3::X);
    commands.entity(entity).remove::<VehicleWheel>().insert((
        car * *tf,
        ChildOf(arena),
        FlyingDebris {
            velocity: speed + out * (part(16) * 10.0) + Vec3::Y * (part(8) * 15.0),
            angular_velocity: Vec3::new(part(4), part(12) - 0.5, part(20) - 0.5)
                * std::f32::consts::TAU,
            age: 0.0,
            max_age: 5.0,
            floor_y,
            emit_fire_smoke: true,
            travel_accum: 1.5,
            puff_seed: seed,
        },
    ));
}

/// One burst of fire on a wreck; each flame later makes its own black smoke (`0x10185ea0`).
pub fn wreck_fire(
    commands: &mut Commands,
    sim: &ActiveSim,
    vfx: &VfxAssets,
    at: &Transform,
    view: Quat,
    seed: u32,
) {
    let detail = sim.session.world.particle_detail.clamp(0.25, 1.0);
    let wind = sim.session.particle_wind();
    for k in 0..((detail * 4.0).round() as u32).clamp(1, 4) {
        let seed = seed.wrapping_add(k * 977);
        let side = ((seed & 0xff) as f32 / 255.0 - 0.5) * 1.9;
        let along = (((seed >> 8) & 0xff) as f32 / 255.0 - 0.5) * 2.8;
        let max_age = 2.0 + (((seed >> 16) % 1000) as f32 - 500.0) * 0.001;
        let pos = at.translation + at.right() * side + at.forward() * along + Vec3::Y * 0.85;
        commands.spawn((
            ParticleVfx {
                velocity: Vec3::Y * 2.0 + wind * 0.25,
                age: 0.0,
                max_age,
                start_scale: 1.2,
                end_scale: 2.4,
                gravity: 0.0,
            },
            RetailFireColumnVfx {
                is_smoke: false,
                spawned_smoke: false,
                seed,
            },
            Mesh3d(vfx.billboard_mesh.clone()),
            MeshMaterial3d(vfx.oil_fire_fade_mats[0].clone()),
            Transform::from_translation(pos).with_rotation(view),
            ChildOf(sim.arena_root),
        ));
    }
}

pub fn left_wrecks_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    mut wrecks: Query<(Entity, &Transform, &mut LeftWreck)>,
) {
    let (Some(sim), Some(vfx)) = (sim, vfx) else {
        return;
    };
    let view = cam.iter().next().map_or(Quat::IDENTITY, |c| c.rotation());
    for (entity, tf, mut wreck) in &mut wrecks {
        wreck.age += time.delta_secs();
        wreck.next_fire -= time.delta_secs();
        if wreck.age >= WRECK_SECONDS {
            commands.entity(entity).despawn();
        } else if wreck.next_fire <= 0.0 {
            wreck.next_fire += FIRE_EVERY;
            wreck.seed = wreck
                .seed
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            wreck_fire(&mut commands, &sim, &vfx, tf, view, wreck.seed);
        }
    }
}
