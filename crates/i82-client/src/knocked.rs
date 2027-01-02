//! Objects a car knocks over: away from the car, tumbling, never twice the same way
//! (`0x100b1b80`, flight `0x1006cd00`).

use bevy::prelude::*;
use i82_sim::vehicle::GRAVITY;

use crate::{ActiveSim, FlyingDebris};

const LIFE: f32 = 3.0;
/// Rammed objects report their impulse as if a car of this mass had hit them.
pub const CAR_MASS: f32 = i82_sim::world::RAM_MASS_KG;

/// A piece of an exploding object, thrown outward from the middle (`0x100b258b`).
pub fn thrown_piece(out: Vec3, floor_y: f32, seed: &mut u32) -> FlyingDebris {
    use std::f32::consts::TAU;
    let scatter = Vec3::new(
        swing(seed) * 4.0,
        swing(seed).abs() * 15.0,
        swing(seed) * 4.0,
    );
    FlyingDebris {
        velocity: out * 5.0 + scatter,
        angular_velocity: Vec3::new(swing(seed), swing(seed), swing(seed)) * TAU,
        age: 0.0,
        max_age: 10.0,
        floor_y,
        emit_fire_smoke: true,
        smoke_only: true,
        travel_accum: 1.5,
    }
}

#[derive(Component, Debug, Clone, Copy)]
pub struct KnockedProp {
    velocity: Vec3,
    spin: Vec3,
    /// It turns about a point at 0.6 of its height.
    pivot: f32,
    age: f32,
    flying: bool,
}

/// -1..1
fn swing(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 16) as i16 as f32 / 32768.0
}

impl KnockedProp {
    pub fn new(impulse: Vec3, rotation: Quat, height: f32, seed: &mut u32) -> Self {
        let own = Vec3::new(swing(seed).abs(), 10.0 + 5.0 * swing(seed), swing(seed));
        Self {
            velocity: rotation * own - impulse * (0.8 / CAR_MASS),
            spin: Vec3::new(
                swing(seed) * 2.513_274,
                swing(seed) * 8.796_46,
                swing(seed) * 4.712_389,
            ),
            pivot: 0.6 * height,
            age: 0.0,
            flying: true,
        }
    }

    /// One step of the flight; false once its time is over.
    fn step(&mut self, tf: &mut Transform, ground: impl Fn(Vec3) -> f32, dt: f32) -> bool {
        self.age += dt;
        if self.age > LIFE {
            return false;
        }
        let mut at = tf.translation + tf.rotation * Vec3::Y * self.pivot;
        if self.flying {
            tf.rotation = (tf.rotation * Quat::from_scaled_axis(self.spin * dt)).normalize();
            at += self.velocity * dt - Vec3::Y * (0.5 * GRAVITY * dt * dt);
            self.velocity.y -= GRAVITY * dt;
            let floor = ground(at);
            if at.y <= floor {
                if self.velocity.y > 0.0 {
                    // The ground rises faster than it does: back the way it came.
                    self.velocity.x = -self.velocity.x;
                    self.velocity.z = -self.velocity.z;
                } else {
                    at.y = floor;
                    self.velocity.y *= -0.5;
                    self.flying = self.velocity.y >= 5.0;
                }
            }
        }
        tf.translation = at - tf.rotation * Vec3::Y * self.pivot;
        true
    }
}

pub fn step_knocked_props_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    mut props: Query<(Entity, &mut KnockedProp, &mut Transform)>,
) {
    let Some(sim) = sim else { return };
    let world = &sim.session.world;
    let dt = time.delta_secs().min(0.05);
    for (entity, mut prop, mut tf) in &mut props {
        if !prop.step(&mut tf, |at| world.sample_ground(at).height, dt) {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave277_a_rammed_object_flies_off_ahead_of_the_car() {
        let mut seed = 7;
        // The car drives along +Z, so the contact pushes it back along -Z.
        let hit = Vec3::NEG_Z * 30_000.0;
        let throws: Vec<_> = (0..40)
            .map(|_| KnockedProp::new(hit, Quat::IDENTITY, 2.0, &mut seed))
            .collect();
        for t in &throws {
            assert!((15.0..=17.0).contains(&t.velocity.z), "{t:?}");
            assert!((5.0..=15.0).contains(&t.velocity.y));
            assert!((0.0..=1.0).contains(&t.velocity.x));
        }
        assert!(throws[0].velocity != throws[1].velocity);

        let mut prop = throws[0];
        let mut tf = Transform::IDENTITY;
        let mut steps = 0;
        while prop.step(&mut tf, |_| 0.0, 0.0125) {
            steps += 1;
        }
        assert!((239..=241).contains(&steps), "{steps}");
        assert!(!prop.flying && tf.translation.z > 10.0);
    }
}
