//! State carried by the retail projectile subclasses between simulation steps.
use super::{Projectile, SimWorld, WeaponClass};
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct FlightState {
    elapsed: f32,
    fuse: Option<f32>,
    motion: Motion,
    #[serde(default)]
    pub(super) beacon: Option<u64>,
    #[serde(default)]
    pub(crate) decoy: Option<u64>,
    /// Bounced off a shield: the sweep must not reach back into that car.
    #[serde(default)]
    pub(super) bounced: bool,
    /// Place of the manned gun it was launched at, which is in no list of cars.
    #[serde(default)]
    pub(crate) gun_at: Option<Vec3>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
enum Motion {
    #[default]
    Straight,
    Cannon {
        bore: Vec3,
    },
    Follow {
        height: f32,
    },
    Missile {
        right: Vec3,
        launch_time: Option<f32>,
        speed: f32,
    },
    Acid {
        jet: Vec3,
    },
    HeavySlug,
}

impl WeaponClass {
    pub(crate) fn is_round(self) -> bool {
        matches!(
            self,
            Self::Slug
                | Self::Cannon
                | Self::Mortar
                | Self::Rocket
                | Self::IrMissile
                | Self::RadarMissile
                | Self::KarpoonChip
                | Self::KarpoonHavik
                | Self::KarpoonMagma
                | Self::AcidThrower
                | Self::BouncingMissile
        )
    }
}

impl FlightState {
    // 0x101c81a9..0x101c82b1 uses the nominal WDF speed, even for
    // mortar shells and seekers that start at a different speed.
    pub(crate) fn lifetime(range: f32, speed: f32) -> f32 {
        if speed > 0.001 { range / speed } else { range }
    }

    pub(crate) fn launch(
        class: WeaponClass,
        origin: Vec3,
        bore: Vec3,
        right: Vec3,
        velocity: Vec3,
        world: &SimWorld,
    ) -> Self {
        let motion = match class {
            WeaponClass::Cannon => Motion::Cannon { bore },
            WeaponClass::Rocket
            | WeaponClass::KarpoonChip
            | WeaponClass::KarpoonHavik
            | WeaponClass::KarpoonMagma => {
                // 0x101b099b..0x101b0aaf and 0x101c3d88..0x101c3f1e
                // normalize the actual launch velocity, including the
                // carrier for darts. The height test runs only at launch.
                let support = world.sample_ground(origin);
                let speed = velocity.length();
                let dir = if speed > 0. {
                    velocity * (f32::from_bits(0x3f7f_fffe) / speed)
                } else {
                    bore
                };
                if origin.y - support.height <= 6. && dir.dot(support.normal) <= 0.3 {
                    Motion::Follow { height: origin.y }
                } else {
                    Motion::Straight
                }
            }
            WeaponClass::IrMissile | WeaponClass::RadarMissile => Motion::Missile {
                right: (right - bore * bore.dot(right)).normalize_or(Vec3::X),
                launch_time: Some(1.),
                speed: 1.,
            },
            _ => Motion::Straight,
        };
        Self {
            motion,
            ..Self::default()
        }
    }

    pub(super) fn heavy_slug() -> Self {
        Self {
            motion: Motion::HeavySlug,
            ..Self::default()
        }
    }

    // The heavy MG overrides +0xa0 (0x1019fec0). Light MG and .45 share
    // 0x101bdb50. This models the sound gate only, never a second damage hit.
    pub(super) fn ricochet(self, velocity: Vec3, normal: Vec3, draw: u32) -> bool {
        let Some(dir) = velocity.try_normalize() else {
            return false;
        };
        let dot = dir.dot(normal);
        if matches!(self.motion, Motion::HeavySlug) {
            return (-0.95..=0.).contains(&dot);
        }
        if draw.is_multiple_of(4) || !(-0.17..=0.).contains(&dot) {
            return false;
        }
        let reflected_y = dir.y - 2. * dot * normal.y;
        f64::from(reflected_y).abs() <= 0.98
    }

    /// 0x101bdb50 with the darts' limit of 0.65: the way back off a shield, unless the hit was
    /// too square, too steep or unlucky.
    pub(super) fn off_shield(velocity: Vec3, normal: Vec3, draw: u32) -> Option<Vec3> {
        let dir = velocity.try_normalize()?;
        let dot = dir.dot(normal);
        if draw.is_multiple_of(4) || !(-0.65..=0.).contains(&dot) {
            return None;
        }
        let back = dir - normal * (2. * dot);
        (back.y.abs() <= 0.98).then(|| back * velocity.length())
    }

    /// 0x1019fec0: where the spark of a heavy round flies that glanced off.
    pub(super) fn spark(self, velocity: Vec3, normal: Vec3, seed: &mut u32) -> Option<Vec3> {
        if !matches!(self.motion, Motion::HeavySlug) {
            return None;
        }
        let dir = velocity.normalize_or_zero();
        let mut way = (dir - normal * (2. * dir.dot(normal)) + Vec3::Y * 0.3) * 9.;
        if way.y > 0. {
            way.y *= 1.5;
        }
        let mut swing = || (crate::ai::crt_draw(seed) % 1000) as f32 / 500. - 1.;
        way.x += swing() * 0.7 * way.x.abs();
        way.y += swing() * 0.9 * way.x.abs();
        way.z += swing() * 0.7 * way.x.abs();
        Some(way)
    }

    pub(crate) fn acid(jet: Vec3) -> Self {
        Self {
            motion: Motion::Acid { jet },
            ..Self::default()
        }
    }

    pub(super) fn bore(self) -> Option<Vec3> {
        if let Motion::Cannon { bore } = self.motion {
            Some(bore)
        } else {
            None
        }
    }

    pub(super) fn speed(self) -> Option<f32> {
        if let Motion::Missile { speed, .. } = self.motion {
            Some(speed)
        } else {
            None
        }
    }

    pub(super) fn set_speed(&mut self, value: f32) {
        if let Motion::Missile { speed, .. } = &mut self.motion {
            *speed = value;
        }
    }

    // 0x101bd36c / 0x101ad4a6 accumulate elapsed time in a stored float.
    // Repeatedly subtracting dt from the fuse expires on a different tick.
    pub(super) fn expired(&mut self, remaining: &mut f32, dt: f32) -> bool {
        let fuse = *self.fuse.get_or_insert(*remaining);
        self.elapsed += dt;
        *remaining = (fuse - self.elapsed).max(0.);
        self.elapsed > fuse
    }

    pub(super) fn steer(
        &mut self,
        dir: Vec3,
        speed: f32,
        origin: Vec3,
        aim: Option<Vec3>,
        dt: f32,
    ) -> Vec3 {
        if let Motion::Missile {
            right, launch_time, ..
        } = &mut self.motion
        {
            // 0x101ad514..545 clears the launch latch only if the
            // final target after the whole field walk is still AFXM.
            if self.beacon.is_none()
                && let Some(time) = launch_time
                && *time >= 0.
            {
                // 0x101ad576..0x101ad8e3: decrement first, pitch about
                // local X for the first half, coast through the crossing.
                *time -= dt;
                return if *time > 0.5 {
                    rotate(dir, *right, -dt)
                } else {
                    dir
                };
            }
            *launch_time = None;
        }
        let Some(point) = aim else { return dir };
        let desired = (point - origin).normalize_or(dir);
        let dot = dir.dot(desired);
        let turn = speed * dt / 10.;
        // 0x101ad910..0x101adac7 compares the forward dot with the
        // quaternion's scalar component, i.e. cos of *half* the step.
        if dot > (0.5 * f64::from(turn)).cos() as f32 {
            // 0x101adad6..0x101adcea rebuilds the side with this sign, whatever the last turn was.
            if let Motion::Missile { right, .. } = &mut self.motion {
                *right = if desired.y < 0.99 {
                    Vec3::new(desired.z, 0., desired.x).normalize_or(Vec3::X)
                } else {
                    Vec3::X
                };
            }
            return desired;
        }
        let axis = if f64::from(dot) > -0.99 {
            let across = dir.cross(desired).normalize_or_zero();
            if let Motion::Missile { right, .. } = &mut self.motion {
                // 0x101ade79, 0x101ae0fb: the side comes from the last turn's axis, so a missile
                // that flew straight first turns away from a target on its left for one step.
                let turn = if desired.dot(*right) > 0. {
                    turn
                } else {
                    -turn
                };
                let next = rotate(dir, across, turn);
                *right = across.cross(next).normalize_or(*right);
                return next;
            }
            across
        } else {
            // 0x101ade7f..0x101adfd9 uses the local up axis, choosing
            // the sign from the target's projection on local right.
            let right = if let Motion::Missile { right, .. } = self.motion {
                right
            } else {
                Vec3::X
            };
            let up = dir.cross(right).normalize_or(Vec3::Y);
            if desired.dot(right) > 0. { up } else { -up }
        };
        let next = rotate(dir, axis, turn);
        if let Motion::Missile { right, .. } = &mut self.motion {
            *right = rotate(*right, axis, turn);
        }
        next
    }
}

fn rotate(dir: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (sin, cos) = f64::from(angle).sin_cos();
    let cos = cos as f32;
    (dir * cos + axis.cross(dir) * sin as f32 + axis * (axis.dot(dir) * (1. - cos)))
        .normalize_or(dir)
}

impl Projectile {
    // Acid's vtable +0x38 is 0x101a5dd0, distinct from the cannon.
    // 0x101a5f3a..0x101a60f8 rereads the carrier every update and
    // rotates (0,0,speed) by the projectile's original transform.
    pub(super) fn update_acid_velocity(&mut self, vehicles: &[super::VehicleState]) {
        if let Motion::Acid { jet } = self.flight.motion
            && let Some(owner) = vehicles.iter().find(|v| v.id == self.owner_vehicle_id)
        {
            self.velocity = owner.velocity + jet;
        }
    }

    pub(super) fn round_end(&mut self, world: &SimWorld, dt: f32) -> Vec3 {
        if self.class.requires_lock() {
            // Launch mode skips the 10 m terrain probe (0x101ae1d7).
            if !matches!(
                self.flight.motion,
                Motion::Missile {
                    launch_time: Some(_),
                    ..
                }
            ) {
                let speed = self
                    .flight
                    .speed()
                    .unwrap_or_else(|| self.velocity.length());
                let mut look = self.velocity.normalize_or(Vec3::Z) * 10.;
                let probe = self.position + look - Vec3::Y;
                let floor = world.sample_ground(probe).height;
                if probe.y < floor {
                    look.y = floor - self.position.y + 1.;
                    self.velocity = look.normalize_or(Vec3::Z) * speed;
                }
            }
            return self.position + self.velocity * dt;
        }
        let mut end = self.position + self.velocity * dt;
        if let Motion::Follow { height } = &mut self.flight.motion {
            // 0x101bd444..0x101bd555, 0x10103910. The filter retains
            // its previous value while the rocket flies above the band.
            let old = self.position.y;
            let floor = world.sample_ground(end.with_y(old)).height.min(old + 5.);
            if old - floor < 1.3 && dt > 0. {
                // The launch height kept here tossed a dropping roof shot back
                // over its target above 20 steps a second. Start where it is.
                *height = height.min(old);
                *height += (floor + 0.85 - *height) * (2. * dt / 0.15).min(1.);
                end.y = *height;
                self.velocity.y = ((*height - old) / dt).min(5.);
            }
        }
        end
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave301_a_glancing_heavy_round_throws_its_spark_on_and_up() {
        let flying = Vec3::new(80., -40., 0.);
        let heavy = FlightState {
            motion: Motion::HeavySlug,
            ..Default::default()
        };
        for mut seed in 0..50 {
            let way = heavy.spark(flying, Vec3::Y, &mut seed).unwrap();
            assert!(way.x > 0. && way.x < 9. * 1.7, "{way}");
            assert!(way.y > -6. && way.y < 25., "{way}");
        }
        assert!(
            FlightState::default()
                .spark(flying, Vec3::Y, &mut 1)
                .is_none()
        );
    }

    #[test]
    fn wave109_strict_fuses() {
        for (mut remaining, ticks) in [
            (1., 81),
            (2., 160),
            (4., 320),
            (7.5, 601),
            (10., 801),
            (12., 961),
        ] {
            let mut state = FlightState::default();
            for tick in 1..=ticks {
                assert_eq!(
                    state.expired(&mut remaining, crate::FIXED_DT),
                    tick == ticks,
                    "tick {tick} of {ticks}"
                );
            }
        }
    }

    #[test]
    fn wave348_a_missile_first_turns_away_from_a_target_on_its_left() {
        for (side, first) in [(0.6, 0.124_675), (-0.6, 0.124_675)] {
            let mut flight = FlightState {
                motion: Motion::Missile {
                    right: Vec3::X,
                    launch_time: None,
                    speed: 100.,
                },
                ..Default::default()
            };
            let aim = Some(Vec3::new(side, 0., 0.8) * 1000.);
            let dir = flight.steer(Vec3::Z, 100., Vec3::ZERO, aim, 1. / 80.);
            assert!((dir.x - first).abs() < 1e-5, "{side}: {dir}");
            let next = flight.steer(dir, 100., Vec3::ZERO, aim, 1. / 80.);
            assert!((next.x - dir.x) * side > 0., "{side}: {next}");
        }
    }

    #[test]
    fn wave350_a_missile_on_its_target_forgets_its_last_side() {
        let mut flight = FlightState {
            motion: Motion::Missile {
                right: Vec3::NEG_X,
                launch_time: None,
                speed: 100.,
            },
            ..Default::default()
        };
        let mut steer =
            |dir, aim: Vec3| flight.steer(dir, 100., Vec3::ZERO, Some(aim * 1000.), 1. / 80.);
        let dir = steer(Vec3::Z, Vec3::Z);
        assert_eq!(dir, Vec3::Z);
        let next = steer(dir, Vec3::new(0.6, 0., 0.8));
        assert!((next.x - 0.124_675).abs() < 1e-5, "{next}");
    }

    #[test]
    fn wave109_missile_half_step_and_terrain() {
        let mut flight = FlightState::default();
        let turn = 0.1;
        for (angle, snap) in [(0.04_f32, true), (0.075, false)] {
            let target = Vec3::new(angle.sin(), 0., angle.cos());
            let dir = flight.steer(Vec3::Z, 10., Vec3::ZERO, Some(target), turn);
            assert!((dir.x - if snap { angle.sin() } else { turn.sin() }).abs() < 1e-6);
        }
        let world = SimWorld::from_arena(
            "flat",
            &Default::default(),
            crate::tests::flat_terrain(),
            &i82_vfs::MemoryOverlayProvider::new(),
        );
        let mut shot = Projectile {
            id: 1,
            owner_vehicle_id: 2,
            class: WeaponClass::RadarMissile,
            position: Vec3::Y * 0.5,
            velocity: Vec3::Z * 10.,
            max_speed: 100.,
            damage: 1.,
            splash_radius: 0.,
            remaining_life: 1.,
            target_vehicle_id: None,
            cosmetic: false,
            from_handgun: false,
            flight,
        };
        let end = shot.round_end(&world, 0.1);
        assert!((end.y - 0.5 - 0.5 / 100.25_f32.sqrt()).abs() < 1e-6);
    }
}
