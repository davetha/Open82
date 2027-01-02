//! What a destroyed car leaves behind. In the original the wreck is an object of its own for
//! 15 seconds (`0x10068690`), so it still burns there after its driver is back in a new car.

use std::collections::HashMap;

use crate::SimVehicleVisual;
use bevy::prelude::*;
use i82_render::{MountedGun, MountedWeapon, VehicleExteriorBody, VehicleWheel};

use crate::{ActiveSim, FlyCamera, FlyingDebris};

const WRECK_SECONDS: f32 = 15.0;
const FIRE_EVERY: f32 = 0.3;

#[derive(Component)]
pub struct LeftWreck {
    flight: Option<Wreck>,
    age: f32,
    next_fire: f32,
    seed: u32,
}

/// The burnt body of a car. From the moment it blows up it goes its own way: it takes the speed
/// of the car, jumps, turns a little and comes to rest with its own zero height on the ground
/// (`0x10068690`, `0x1006cd00`).
#[derive(Clone)]
pub struct Wreck {
    pub died: f32,
    now: f32,
    at: Vec3,
    speed: Vec3,
    spin: Vec3,
    turn: Quat,
    resting: bool,
}

impl Wreck {
    pub fn new(died: f32, v: &i82_sim::vehicle::VehicleState) -> Self {
        let seed = v.id.wrapping_mul(31) ^ (died * 80.0) as u32;
        let rand =
            |shift: u32| ((seed.wrapping_mul(2_654_435_761) >> shift) & 0xff) as f32 / 127.5 - 1.0;
        Self {
            died,
            now: died,
            at: v.position,
            speed: v.velocity + Vec3::Y * 5.0,
            spin: Vec3::new(rand(0), rand(8), rand(16)) * 0.628_319,
            turn: v.rotation,
            resting: false,
        }
    }

    pub fn place(&mut self, now: f32, floor: impl Fn(Vec3) -> f32) -> Transform {
        let mut left = (now - self.now).clamp(0.0, 0.5);
        self.now = now;
        while left > 0.0 && !self.resting {
            let dt = left.min(0.02);
            left -= dt;
            self.turn = (Quat::from_scaled_axis(self.spin * dt) * self.turn).normalize();
            self.at += (self.speed - Vec3::Y * 9.8 * dt) * dt;
            self.speed.y -= 19.6 * dt;
            let ground = floor(self.at);
            if self.at.y > ground {
                continue;
            }
            if self.speed.y > 0.0 {
                // 0x1006cf59: a hillside turns it back.
                (self.speed.x, self.speed.z) = (-self.speed.x, -self.speed.z);
                continue;
            }
            self.at.y = ground;
            self.speed.y *= -0.5;
            self.resting = self.speed.y < 5.0;
        }
        Transform::from_translation(self.at).with_rotation(self.turn)
    }
}

pub fn floor(sim: &i82_sim::SimSession, at: Vec3) -> f32 {
    // This looks up to 1.5 m above the point itself (0x100e1684).
    sim.world.sample_ground(at).height
}

/// A wreck nobody saw blow up just lies on the ground.
pub fn lying(at: Vec3, turn: Quat, floor: f32) -> Transform {
    Transform::from_translation(at.with_y(at.y.max(floor))).with_rotation(turn)
}

/// Cuts the old model loose from its car, which is alive again somewhere else.
pub fn leave_wreck(
    commands: &mut Commands,
    wreck: Entity,
    vehicle: u32,
    flight: Wreck,
    dead_for: f32,
) {
    if dead_for >= WRECK_SECONDS {
        commands.entity(wreck).despawn();
        return;
    }
    commands
        .entity(wreck)
        .remove::<SimVehicleVisual>()
        .insert(LeftWreck {
            flight: Some(flight),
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
    // 0x10068a34: sideways, up and a little along the car as it lies, also upside down. The
    // original divides a 15-bit number by 65535, so the first two reach half of 10 and 15.
    let out = Vec3::new(
        wheel.base_pos.x.signum() * part(16) * 5.0,
        part(8) * 7.5,
        part(0) * 2.0 - 1.0,
    );
    let spin = Vec3::new(part(4), part(12), part(20)) * 2.0 - 1.0;
    commands.entity(entity).remove::<VehicleWheel>().insert((
        car * *tf,
        ChildOf(arena),
        FlyingDebris {
            velocity: speed + car.rotation * out,
            angular_velocity: spin * std::f32::consts::TAU,
            age: 0.0,
            max_age: 5.0,
            floor_y,
            emit_fire_smoke: true,
            smoke_only: false,
            travel_accum: 1.5,
        },
    ));
}

/// 0x101cc370, 0x101c91a0: every mounted weapon flies off for 10 seconds, without fire and
/// without the speed of the car (0x101c92b1).
/// Has to be called before the old model is despawned.
pub fn throw_weapons(
    commands: &mut Commands,
    model: Entity,
    arena: Entity,
    (car, id): (Transform, u32),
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
            let scatter = Vec3::new(rand(16) * 10.0 - 5.0, rand(8) * 10.0, rand(0) * 10.0 - 5.0);
            world
                .entity_mut(part)
                .remove::<(MountedGun, VehicleExteriorBody)>()
                .insert((
                    at,
                    Visibility::Inherited,
                    ChildOf(arena),
                    FlyingDebris {
                        velocity: out * 5.0 + scatter,
                        angular_velocity: (Vec3::new(rand(4), rand(12), rand(20)) * 2.0 - 1.0)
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
    for k in 0..(4.0 * share).round().max(0.0) as u32 {
        let seed = seed.wrapping_add(k * 977).wrapping_mul(1_664_525);
        let part = |shift: u32| ((seed >> shift) & 0xff) as f32 / 255.0 - 0.5;
        let pos = at.translation + Vec3::new(part(24) * 2.0, 0.85 + part(16) * 0.5, part(8) * 2.0);
        crate::puffs::fire(commands, pos, Vec3::Y * 2.0);
    }
}

pub fn left_wrecks_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    mut wrecks: Query<(Entity, &mut Transform, &mut LeftWreck)>,
    dead: Query<(&Transform, &SimVehicleVisual), Without<LeftWreck>>,
    mut burning: Local<HashMap<u32, (f32, f32)>>,
) {
    let Some(sim) = sim else {
        return;
    };
    let eye = cam.iter().next().map_or(Vec3::ZERO, |c| c.translation());
    for (entity, mut tf, mut wreck) in &mut wrecks {
        if let Some(flight) = &mut wreck.flight {
            *tf = flight.place(sim.session.sim_time, |at| floor(&sim.session, at));
        }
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
            wreck_fire(&mut commands, &sim.session, &tf, eye, wreck.seed);
        }
    }
    // 0x10185ea0: the wreck of somebody who is still dead burns for up to 20 s.
    for (tf, car) in &dead {
        let of_car =
            |v: &&i82_sim::vehicle::VehicleState| v.id == car.vehicle_id && !v.mission_hidden;
        let Some(v) = sim.session.vehicles.iter().find(of_car) else {
            continue;
        };
        if !v.destroyed {
            burning.remove(&v.id);
            continue;
        }
        let (age, next) = burning.entry(v.id).or_insert((0.0, FIRE_EVERY));
        *age += time.delta_secs();
        *next -= time.delta_secs();
        if *age <= 20.0 && *next <= 0.0 {
            *next += FIRE_EVERY;
            let seed = v.id.wrapping_mul(7919) ^ ((*age * 30.0) as u32).wrapping_mul(131);
            wreck_fire(&mut commands, &sim.session, tf, eye, seed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wreck(speed: Vec3) -> Wreck {
        Wreck {
            died: 0.0,
            now: 0.0,
            at: Vec3::Y * 3.0,
            speed,
            spin: Vec3::new(0.1, 0.5, -0.2),
            turn: Quat::IDENTITY,
            resting: false,
        }
    }

    #[test]
    fn wave336_a_wreck_flies_on_and_rests_on_the_ground() {
        let mut wreck = wreck(Vec3::new(0.0, 5.0, 20.0));
        let mut top = 0.0f32;
        let mut tf = Transform::IDENTITY;
        for i in 1..240 {
            tf = wreck.place(i as f32 / 60.0, |_| 3.0);
            assert!(tf.translation.y >= 3.0);
            top = top.max(tf.translation.y);
        }
        assert!((top - 3.64).abs() < 0.05, "{top}");
        // Half a second in the air at 20 m/s, then it stops dead.
        assert!((tf.translation.z - 10.2).abs() < 0.5, "{tf:?}");
        let lean = (tf.rotation * Vec3::Y).angle_between(Vec3::Y);
        assert!(lean > 0.05 && lean < 0.3, "{lean}");
        assert_eq!(wreck.place(9.0, |_| 7.0), tf);
    }

    #[test]
    fn wave336_a_wreck_turns_back_on_a_hillside() {
        let mut wreck = wreck(Vec3::new(0.0, 5.0, 20.0));
        let mut tf = Transform::IDENTITY;
        for i in 1..240 {
            tf = wreck.place(i as f32 / 60.0, |at| if at.z > 2.0 { 30.0 } else { 3.0 });
        }
        assert!(tf.translation.z < 0.0 && tf.translation.y == 3.0, "{tf:?}");
    }
}
