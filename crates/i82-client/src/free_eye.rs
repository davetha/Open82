//! Lost Feature: the "Free Eye View" camera. The 1999 program registers it beside F1 to F4
//! (`0x100f8200`) but gives it no key. Its orbit works; its flight forgets where it is and stays at
//! the corner of the map (`0x100c4506`), which is put right here.

use bevy::prelude::*;
use i82_sim::pedestrian::ControlMode;

use crate::ActiveSim;

/// The original moved the goals by a fixed step per picture. This is the picture rate assumed here.
const PICTURES_PER_SECOND: f32 = 30.0;
const TURN: f32 = 5.0;
const TILT: f32 = 2.5;
const MOST_TILT: f32 = 80.0;
const TRAVEL: f32 = 3.0;
const ZOOM: f32 = 0.25;

/// What the keys ask for, each -1, 0 or 1.
#[derive(Debug, Clone, Copy, Default)]
pub struct EyeKeys {
    pub left: f32,
    pub ahead: f32,
    pub up: f32,
    pub farther: f32,
}

/// A wanted value and where the view has got to (0x10103910).
#[derive(Debug, Clone, Copy, Default)]
struct Eased {
    goal: f32,
    now: f32,
}

impl Eased {
    fn at(value: f32) -> Self {
        Self {
            goal: value,
            now: value,
        }
    }

    fn step(&mut self, dt: f32, tau: f32) -> f32 {
        self.now += (self.goal - self.now) * (dt / tau).min(1.0);
        self.now
    }
}

#[derive(Debug, Clone, Default)]
pub struct FreeEye {
    /// Has taken over the view it was switched on in.
    flying: bool,
    orbit: bool,
    at: Vec3,
    yaw: Eased,
    pitch: Eased,
    travel: Eased,
    height: Eased,
    factor: Eased,
    /// Heading of the car the orbit turns with.
    behind: Option<f32>,
}

impl FreeEye {
    /// Takes off from the present view.
    fn from_view(view: &Transform) -> Self {
        let ahead = view.forward();
        Self {
            flying: true,
            orbit: false,
            at: view.translation,
            yaw: Eased::at(ahead.x.atan2(ahead.z)),
            pitch: Eased::at(0.0),
            travel: Eased::at(0.0),
            height: Eased::at(4.0),
            factor: Eased::at(2.0),
            behind: None,
        }
    }

    /// The same key again changes between flying and circling (0x100c62d0).
    pub fn other_mode(&mut self) {
        self.orbit = !self.orbit;
        self.yaw = Eased::at(if self.orbit {
            0.0
        } else {
            self.yaw.now + self.behind.take().unwrap_or(0.0)
        });
        self.pitch = Eased::at(0.0);
    }

    pub fn orbits(&self) -> bool {
        self.orbit
    }

    fn step(
        &mut self,
        keys: EyeKeys,
        dt: f32,
        subject: (Vec3, f32, f32),
        ground: impl Fn(Vec3) -> f32,
    ) -> Transform {
        let pictures = dt * PICTURES_PER_SECOND;
        self.yaw.goal += keys.left * TURN.to_radians() * pictures;
        let tilt = TILT.to_radians() * pictures;
        let most = MOST_TILT.to_radians();
        let yaw = self.yaw.step(dt, 0.2);
        let way = |yaw: f32| Vec3::new(yaw.sin(), 0.0, yaw.cos());
        if self.orbit {
            self.pitch.goal = (self.pitch.goal + keys.ahead * tilt).clamp(-most, most);
            self.factor.goal = (self.factor.goal + keys.farther * ZOOM * pictures).clamp(1.0, 40.0);
            let pitch = self.pitch.step(dt, 0.5);
            let (middle, heading, radius) = subject;
            let distance = 2.0 * self.factor.step(dt, 0.3) * radius;
            let behind = self.behind.get_or_insert(heading);
            let turn = (heading - *behind + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            *behind += turn * (4.0 * dt).min(1.0);
            let back = way(yaw + *behind) * -pitch.cos() + Vec3::Y * pitch.sin();
            let mut eye = middle + back * distance;
            // The original went through the ground here.
            eye.y = eye.y.max(ground(eye.with_y(eye.y.max(middle.y))) + 0.5);
            self.at = eye;
            return Transform::from_translation(eye).looking_at(middle, Vec3::Y);
        }
        self.pitch.goal = (self.pitch.goal - keys.farther * tilt).clamp(-most, most);
        self.height.goal = (self.height.goal + keys.up * TRAVEL * pictures).clamp(1.0, 100.0);
        self.travel.goal = keys.ahead * TRAVEL;
        let pitch = self.pitch.step(dt, 0.5);
        self.at += way(yaw) * self.travel.step(dt, 0.5) * pictures;
        let target = ground(self.at) + self.height.step(dt, 0.5);
        // Glides over a step in the ground instead of jumping up it.
        self.at.y += (target - self.at.y) * (dt / 0.2).min(1.0);
        let look = way(yaw) * pitch.cos() + Vec3::Y * pitch.sin();
        Transform::from_translation(self.at).looking_to(look, Vec3::Y)
    }
}

impl ActiveSim {
    /// Moves the free view and returns its place, or `None` if it is off.
    pub(crate) fn free_eye_view(&mut self, now: &Transform, dt: f32) -> Option<Transform> {
        let mut eye = self.free_eye.take()?;
        if !eye.flying {
            eye = FreeEye::from_view(now);
        }
        let on_foot =
            self.watching.is_none() && matches!(self.session.player_control, ControlMode::OnFoot);
        let subject = match self.followed_vehicle().filter(|_| !on_foot) {
            Some(v) => {
                let (pos, rot) = self.interpolated_vehicle_pose(v.id, v.position, v.rotation);
                let ahead = rot * Vec3::Z;
                (
                    pos + rot * v.spec.bbox_center,
                    ahead.x.atan2(ahead.z),
                    v.spec.view_radius,
                )
            }
            None => {
                let (pos, yaw) = self.interpolated_pedestrian_pose();
                (pos + Vec3::Y, yaw, 1.0)
            }
        };
        let world = &self.session.world;
        let view = eye.step(self.eye_keys, dt, subject, |p| {
            world.sample_ground(p).height
        });
        self.free_eye = Some(eye);
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: (Vec3, f32, f32) = (Vec3::new(100.0, 11.0, 200.0), 0.0, 3.0);

    fn hold(eye: &mut FreeEye, keys: EyeKeys, seconds: f32, rate: f32) -> Transform {
        let mut view = Transform::IDENTITY;
        for _ in 0..(seconds * rate) as u32 {
            view = eye.step(keys, 1.0 / rate, CAR, |_| 10.0);
        }
        view
    }

    #[test]
    fn wave327_the_free_eye_flies_on_from_where_it_was() {
        let start = Transform::from_xyz(100.0, 14.0, 180.0).looking_to(Vec3::Z, Vec3::Y);
        let ahead = EyeKeys {
            ahead: 1.0,
            ..default()
        };
        let ends = [30.0, 60.0, 144.0].map(|rate| {
            let mut eye = FreeEye::from_view(&start);
            hold(&mut eye, ahead, 2.0, rate);
            let rest = hold(&mut eye, EyeKeys::default(), 5.0, rate).translation;
            let later = hold(&mut eye, EyeKeys::default(), 1.0, rate).translation;
            assert!(rest.distance(later) < 0.1, "{rest} {later}");
            rest
        });
        for end in ends {
            // 3 m a picture for two seconds, and no way back to the corner of the map.
            assert!((end.z - 180.0 - 180.0).abs() < 8.0, "{end}");
            assert!((end.x - 100.0).abs() < 0.1 && (end.y - 14.0).abs() < 0.1);
        }
    }

    #[test]
    fn wave327_the_free_eye_circles_four_radii_behind_the_car() {
        let mut eye = FreeEye::from_view(&Transform::from_xyz(0.0, 20.0, 0.0));
        eye.other_mode();
        let view = hold(&mut eye, EyeKeys::default(), 3.0, 60.0);
        assert!(view.translation.distance(Vec3::new(100.0, 11.0, 188.0)) < 0.1);
        assert!(view.forward().dot(Vec3::Z) > 0.999);
        // Down goes no lower than the ground, and far away stops at 40 times.
        let low = EyeKeys {
            ahead: -1.0,
            farther: 1.0,
            ..default()
        };
        let view = hold(&mut eye, low, 20.0, 60.0);
        assert!(view.translation.y >= 10.5);
    }
}
