//! Scripted camera shots (0x100120c0..0x100132c4). Script distances are centimetres, angles are
//! hundredths of a degree.

use glam::{EulerRot, Mat3, Quat, Vec3};

#[derive(Debug, Clone, Copy)]
pub(super) enum Eye {
    /// Actor and an offset in its own axes.
    Actor(i32, Vec3),
    /// Path, height above the ground and speed. Below 5 cm the path's own height counts.
    Path(usize, f32, f32),
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Aim {
    Actor(i32, Vec3),
    Angles(Quat),
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Shot {
    Plain(Eye, Aim),
    /// camF12: from behind the first actor towards the second, by distance and height.
    Pair(i32, i32, f32, f32),
}

impl Shot {
    pub fn parse(name: &str, arg: impl Fn(usize) -> i32) -> Option<Self> {
        let cm = |i| arg(i) as f32 * 0.01;
        let offset = |i| Vec3::new(cm(i), cm(i + 1), cm(i + 2));
        let actor = || Eye::Actor(arg(0), offset(1));
        let path = |speed| Eye::Path(usize::try_from(arg(0)).unwrap_or(usize::MAX), cm(1), speed);
        // Pitch, yaw, roll in the script (0x10103fb0).
        let angles = |i| {
            let turn = |i| (-0.01 * (arg(i) % 36_000) as f32).to_radians();
            Aim::Angles(Quat::from_euler(
                EulerRot::YXZ,
                turn(i + 2),
                turn(i),
                turn(i + 1),
            ))
        };
        let at = |i| Aim::Actor(arg(i), Vec3::ZERO);
        let beside = |i: usize| Aim::Actor(arg(i), offset(i + 1));
        Some(match name {
            "camObjObj" => Self::Plain(actor(), at(4)),
            "camObjObjDisp" => Self::Plain(actor(), beside(4)),
            "camObjDir" => Self::Plain(actor(), angles(4)),
            "camPosObj" => Self::Plain(path(0.), at(2)),
            "camPosObjDisp" => Self::Plain(path(0.), beside(2)),
            "camPosDir" => Self::Plain(path(0.), angles(2)),
            "camTransObj" => Self::Plain(path(cm(2)), at(3)),
            "camTransObjDisp" => Self::Plain(path(cm(2)), beside(3)),
            "camTransDir" => Self::Plain(path(cm(2)), angles(3)),
            "camF12" => Self::Pair(arg(0), arg(1), cm(2), cm(3)),
            _ => return None,
        })
    }
}

/// Ride along a path. The camera eases towards a point that moves at the given speed.
#[derive(Debug, Clone, Copy)]
struct Ride {
    path: usize,
    turned: bool,
    leg: usize,
    along: f32,
    target: Vec3,
    eased: Vec3,
    /// Passes since the end. The script reads "arrived" one pass later than in the original.
    over: u8,
}

#[derive(Debug, Clone, Default)]
pub(super) struct SceneCamera {
    pub issued: Option<Shot>,
    pub pose: Option<(Vec3, Quat)>,
    pub number: u32,
    site: Option<(usize, usize)>,
    ride: Option<Ride>,
}

fn facing(direction: Vec3) -> Quat {
    let forward = direction.normalize_or(Vec3::Z);
    let side = Vec3::Y.cross(forward).normalize_or(Vec3::X);
    Quat::from_mat3(&Mat3::from_cols(side, forward.cross(side), forward))
}

impl SceneCamera {
    /// Commands are repeated every pass to follow something. Another place in the script is a cut.
    pub fn issue(&mut self, shot: Shot, site: (usize, usize)) {
        if self.site != Some(site) {
            self.site = Some(site);
            self.number = self.number.wrapping_add(1);
        }
        self.issued = Some(shot);
    }

    /// Returns whether a ride has reached the end of its path.
    pub fn aim<'a>(
        &mut self,
        shot: &Shot,
        path: impl Fn(usize) -> Option<&'a [[f32; 3]]>,
        actor: impl Fn(i32) -> Option<(Vec3, Quat)>,
        ground: impl Fn(f32, f32) -> Option<f32>,
        dt: f32,
    ) -> bool {
        let lift = |eye: Vec3, by: f32| match ground(eye.x, eye.z) {
            Some(y) => eye.with_y(eye.y.max(y + by)),
            None => eye,
        };
        match *shot {
            Shot::Pair(a, b, distance, height) => {
                self.ride = None;
                let (Some((a, _)), Some((b, _))) = (actor(a), actor(b)) else {
                    return true;
                };
                let base = a + Vec3::Y * (height - 2.);
                let away = (base - b).normalize_or(Vec3::NEG_Z);
                let eye = base + Vec3::Y * 2. + away * distance;
                self.pose = Some((lift(eye, 0.5), facing(-away)));
                true
            }
            Shot::Plain(Eye::Actor(id, offset), aim) => {
                self.ride = None;
                let Some((position, rotation)) = actor(id) else {
                    return true;
                };
                let eye = position + rotation * offset;
                let look = match aim {
                    Aim::Angles(turn) => Some(rotation * turn),
                    Aim::Actor(id, beside) => actor(id).map(|(p, r)| facing(p + r * beside - eye)),
                };
                if let Some(look) = look {
                    self.pose = Some((lift(eye, 0.5), look));
                }
                true
            }
            Shot::Plain(Eye::Path(id, height, speed), aim) => {
                let Some(points) = path(id).filter(|p| !p.is_empty()) else {
                    return true;
                };
                let point = |i: usize| Vec3::from_array(points[i.min(points.len() - 1)]);
                let turned = matches!(aim, Aim::Angles(_));
                let mut ride = self
                    .ride
                    .filter(|r| (r.path, r.turned) == (id, turned) && r.over < 2)
                    .unwrap_or(Ride {
                        path: id,
                        turned,
                        leg: 0,
                        along: 0.,
                        target: point(0),
                        eased: point(0),
                        over: 0,
                    });
                if ride.over > 0 {
                    ride.over += 1;
                    self.ride = Some(ride);
                    return true;
                }
                if ride.along > 1. {
                    if points.len() <= ride.leg + 2 {
                        ride.over = 1;
                        self.ride = Some(ride);
                        return true;
                    }
                    ride.leg += 1;
                    ride.along %= 1.;
                    ride.target = point(ride.leg).lerp(point(ride.leg + 1), ride.along);
                }
                let mut eye = ride.eased;
                if height >= 0.05 {
                    eye.y = ground(eye.x, eye.z).map_or(eye.y, |y| y) + height;
                }
                let look = match aim {
                    Aim::Angles(turn) => Some(turn),
                    Aim::Actor(id, beside) => actor(id).map(|(p, r)| facing(p + r * beside - eye)),
                };
                if let Some(look) = look {
                    self.pose = Some((eye, look));
                }
                // 0.3 of the way per frame in the original, taken as 30 frames a second.
                ride.eased = ride.eased.lerp(ride.target, 1. - 0.7_f32.powf(dt * 30.));
                let leg = point(ride.leg + 1) - point(ride.leg);
                let flat = leg.with_y(0.).length();
                // A leg without length is over at once.
                let step = if flat > 1e-3 { speed * dt / flat } else { 1.1 };
                if speed > 0. {
                    ride.along += step;
                    ride.target += leg * step;
                }
                self.ride = Some(ride);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aim(cam: &mut SceneCamera, shot: Shot, path: &[[f32; 3]]) -> bool {
        cam.aim(
            &shot,
            |_| Some(path),
            |id| {
                let p = Vec3::new(id as f32 * 100., 10., 0.);
                Some((p, Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)))
            },
            |_, _| Some(0.),
            1. / 60.,
        )
    }

    #[test]
    fn offsets_are_centimetres_in_the_actors_axes() {
        let mut cam = SceneCamera::default();
        let args = [0, 0, 200, 500, 1];
        let shot = Shot::parse("camObjObj", |i| args[i]).unwrap();
        assert!(aim(&mut cam, shot, &[]));
        let (eye, look) = cam.pose.unwrap();
        // 5 m ahead of a car that faces +X, looking at the car at x = 100.
        assert!(eye.distance(Vec3::new(5., 12., 0.)) < 1e-3);
        let want = (Vec3::new(100., 10., 0.) - eye).normalize();
        assert!((look * Vec3::Z).distance(want) < 1e-3);
    }

    #[test]
    fn a_ride_ends_after_its_length_at_the_given_speed() {
        let mut cam = SceneCamera::default();
        let args = [0, 300, 1000, 1];
        let shot = Shot::parse("camTransObj", |i| args[i]).unwrap();
        let path = [[0., 50., 0.], [20., 50., 0.], [30., 50., 0.]];
        let mut frames = 0;
        while !aim(&mut cam, shot, &path) {
            frames += 1;
            assert_eq!(cam.pose.unwrap().0.y, 3.);
        }
        assert!((179..185).contains(&frames), "{frames}");
        assert!(cam.pose.unwrap().0.x > 28.);
    }
}
