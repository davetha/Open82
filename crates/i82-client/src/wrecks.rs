//! What a destroyed car leaves behind. In the original the wreck is an object of its own for
//! 15 seconds (`0x10068690`), so it still burns there after its driver is back in a new car.

use crate::SimVehicleVisual;
use bevy::prelude::*;
use i82_render::{MountedWeapon, VehicleExteriorBody, VehicleWeaponTurret, VehicleWheel};

use crate::{ActiveSim, FlyCamera, FlyingDebris};

const WRECK_SECONDS: f32 = 15.0;
const FIRE_EVERY: f32 = 0.3;

#[derive(Component)]
pub struct LeftWreck {
    age: f32,
    next_fire: f32,
    seed: u32,
}

/// The burnt body of a car whose driver is still dead. It jumps up, turns a little and comes to
/// rest with its own zero height on the ground (`0x10068690`, `0x1006cd00`).
pub struct Wreck {
    pub died: f32,
    now: f32,
    height: f32,
    climb: f32,
    spin: Vec3,
    turn: Quat,
    /// The turn of the car itself when it blew up; later pushes still turn the wreck.
    car_turn: Quat,
}

impl Wreck {
    pub fn new(died: f32, v: &i82_sim::vehicle::VehicleState) -> Self {
        let seed = v.id.wrapping_mul(31) ^ (died * 80.0) as u32;
        let rand =
            |shift: u32| ((seed.wrapping_mul(2_654_435_761) >> shift) & 0xff) as f32 / 127.5 - 1.0;
        Self {
            died,
            now: died,
            height: v.position.y,
            climb: v.velocity.y + 5.0,
            spin: Vec3::new(rand(0), rand(8), rand(16)) * 0.628_319,
            turn: v.rotation,
            car_turn: v.rotation,
        }
    }

    pub fn place(&mut self, now: f32, at: Vec3, car: Quat, floor: f32) -> Transform {
        let dt = (now - self.now).clamp(0.0, 0.1);
        self.now = now;
        if self.spin != Vec3::ZERO {
            self.height += (self.climb - 9.8 * dt) * dt;
            self.climb -= 19.6 * dt;
            self.turn = (Quat::from_scaled_axis(self.spin * dt) * self.turn).normalize();
            if self.height <= floor {
                self.climb *= -0.5;
                if self.climb < 5.0 {
                    self.spin = Vec3::ZERO;
                }
            }
        }
        if self.spin == Vec3::ZERO || self.height < floor {
            self.height = floor;
        }
        let yaw = (car * self.car_turn.inverse()).to_euler(EulerRot::YXZ).0;
        Transform::from_translation(at.with_y(self.height))
            .with_rotation(Quat::from_rotation_y(yaw) * self.turn)
    }
}

/// A wreck nobody saw blow up just lies on the ground.
pub fn lying(at: Vec3, turn: Quat, floor: f32) -> Transform {
    Transform::from_translation(at.with_y(at.y.max(floor))).with_rotation(turn)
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
            smoke_only: false,
            travel_accum: 1.5,
        },
    ));
}

/// 0x101cc370, 0x101c91a0: every mounted weapon flies off for 10 seconds, without fire.
/// Has to be called before the old model is despawned.
pub fn throw_weapons(
    commands: &mut Commands,
    model: Entity,
    arena: Entity,
    (car, speed, id): (Transform, Vec3, u32),
    floor_y: f32,
) {
    commands.queue(move |world: &mut World| {
        let parts: Vec<Entity> = (world.get::<Children>(model).into_iter().flatten().copied())
            .filter(|&part| world.get::<MountedWeapon>(part).is_some())
            .collect();
        for (k, part) in parts.into_iter().enumerate() {
            let seed = id.wrapping_mul(31) ^ (k as u32 + 11).wrapping_mul(7919);
            let rand = |shift: u32| ((seed.wrapping_mul(1_664_525) >> shift) & 0xff) as f32 / 255.0;
            let on_car = world.get::<Transform>(part).copied().unwrap_or_default();
            let at = car * on_car;
            let out = (at.translation - car.translation).normalize_or(Vec3::Y);
            let side = car.rotation * Vec3::X * (rand(16) - 0.5) * 10.0;
            world
                .entity_mut(part)
                .remove::<(VehicleWeaponTurret, VehicleExteriorBody)>()
                .insert((
                    at,
                    Visibility::Inherited,
                    ChildOf(arena),
                    FlyingDebris {
                        velocity: speed + out * 5.0 + side + Vec3::Y * (rand(8) * 20.0),
                        angular_velocity: (Vec3::new(rand(4), rand(12), rand(20)) - 0.5)
                            * std::f32::consts::TAU,
                        age: 0.0,
                        max_age: 10.0,
                        floor_y,
                        emit_fire_smoke: false,
                        smoke_only: false,
                        travel_accum: 0.0,
                    },
                ));
        }
    });
}

/// One burst of fire on a wreck; each flame later makes its own black smoke (`0x10185ea0`).
/// Close by it is six puffs a burst at full detail, 200 m away two (`0x10084480`).
pub fn wreck_fire(
    commands: &mut Commands,
    sim: &i82_sim::SimSession,
    at: &Transform,
    eye: Vec3,
    seed: u32,
) {
    let detail = sim.world.particle_detail.clamp(0.0, 1.0);
    let most = 0.5 * detail + 0.5;
    let share = (1.0 - (eye.distance(at.translation) - 100.0 * most) / 200.0) * most;
    let wind = sim.particle_wind();
    for k in 0..(4.0 * share).round().max(0.0) as u32 {
        let seed = seed.wrapping_add(k * 977).wrapping_mul(1_664_525);
        let part = |shift: u32| ((seed >> shift) & 0xff) as f32 / 255.0 - 0.5;
        let pos = at.translation + Vec3::new(part(24) * 2.0, 0.85 + part(16) * 0.5, part(8) * 2.0);
        crate::puffs::fire(commands, pos, Vec3::Y * 2.0 + wind * 0.25);
    }
}

pub fn left_wrecks_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    mut wrecks: Query<(Entity, &Transform, &mut LeftWreck)>,
) {
    let Some(sim) = sim else {
        return;
    };
    let eye = cam.iter().next().map_or(Vec3::ZERO, |c| c.translation());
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
            wreck_fire(&mut commands, &sim.session, tf, eye, wreck.seed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave333_a_wreck_jumps_and_rests_on_the_ground() {
        let mut wreck = Wreck {
            died: 0.0,
            now: 0.0,
            height: 3.0,
            climb: 5.0,
            spin: Vec3::new(0.1, 0.5, -0.2),
            turn: Quat::IDENTITY,
            car_turn: Quat::IDENTITY,
        };
        let mut top = 0.0f32;
        for i in 1..240 {
            let sunk = Vec3::new(0.0, 2.3, 0.0);
            let tf = wreck.place(i as f32 / 60.0, sunk, Quat::IDENTITY, 3.0);
            assert!(tf.translation.y >= 3.0);
            top = top.max(tf.translation.y);
        }
        assert!((top - 3.64).abs() < 0.05, "{top}");
        let tf = wreck.place(4.1, Vec3::ZERO, Quat::from_rotation_y(0.7), 3.0);
        assert_eq!(tf.translation.y, 3.0);
        let lean = (tf.rotation * Vec3::Y).angle_between(Vec3::Y);
        assert!(lean > 0.05 && lean < 0.3, "{lean}");
    }
}
