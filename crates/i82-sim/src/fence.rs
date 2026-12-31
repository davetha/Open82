//! Invisible one-way arena fences: the polygons at the end of every `.MRM`
//! (0x101ceb50, reached only for the local player's car and walker).

use glam::{Vec2, Vec3};
use i82_formats::mrm::MrmSpline;

/// 0x101cea20 builds a spring of 12 and damping of 3·√12, both per kilogram.
const SPRING: f32 = 12.;
const DAMPING: f32 = 10.392_305;
const MAX_CONTACTS: usize = 4;
/// Respawns and car swaps move the player further than this in one tick.
const TELEPORT: f32 = 10.;

#[derive(Debug, Clone)]
struct Contact {
    edge: (usize, usize),
    depth: f32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ArenaFence {
    body: Option<u32>,
    last: Vec3,
    /// Last place clear of every fence, so a corner cannot be used to slip out.
    clear: Vec3,
    contacts: Vec<Contact>,
}

/// Start, end and inward normal of one side. Zero-length sides have none.
fn side(fence: &MrmSpline, i: usize) -> Option<(Vec2, Vec2, Vec2)> {
    let at = |p: [f32; 3]| Vec2::new(p[0], p[2]);
    let b = at(*fence.points.get(i)?);
    let a = at(fence.points[(i + fence.points.len() - 1) % fence.points.len()]);
    let d = b - a;
    Some((a, b, Vec2::new(-d.y, d.x).try_normalize()?))
}

impl ArenaFence {
    /// Follows one body (a vehicle id, or `None` on foot). While it is past a
    /// fence, returns the acceleration that pushes it back.
    pub(crate) fn track(
        &mut self,
        fences: &[MrmSpline],
        body: Option<u32>,
        pos: Vec3,
        dt: f32,
    ) -> Option<Vec3> {
        if self.body != body || self.last.distance(pos) > TELEPORT || dt <= 0. {
            *self = Self {
                body,
                last: pos,
                clear: pos,
                contacts: Vec::new(),
            };
            return None;
        }
        let mut from = self.last;
        let step = Vec2::new(pos.x - from.x, pos.z - from.z);
        self.last = pos;
        let now = Vec2::new(pos.x, pos.z);
        let mut accel = Vec2::ZERO;
        let mut touched = false;
        let mut push = |normal: Vec2, depth: f32, before: f32| {
            accel += normal * (SPRING * depth + DAMPING * (depth - before) / dt);
            touched = true;
        };

        let held = !self.contacts.is_empty();
        self.contacts.retain_mut(|c| {
            let Some((_, b, normal)) = side(&fences[c.edge.0], c.edge.1) else {
                return false;
            };
            let depth = -normal.dot(now - b);
            if depth <= 0. {
                return false;
            }
            push(normal, depth, c.depth);
            c.depth = depth;
            true
        });
        if held && self.contacts.is_empty() {
            from = self.clear;
        }

        let from = Vec2::new(from.x, from.z);
        if from != now {
            for (f, fence) in fences.iter().enumerate() {
                for i in 0..fence.points.len() {
                    if self.contacts.len() == MAX_CONTACTS {
                        break;
                    }
                    let Some((a, b, normal)) = side(fence, i) else {
                        continue;
                    };
                    let depth = -normal.dot(now - b);
                    let path = (now - from).perp();
                    if depth <= 0.
                        || normal.dot(from - b) < 0.
                        || path.dot(a - now) * path.dot(b - now) > 0.
                        || self.contacts.iter().any(|c| c.edge == (f, i))
                    {
                        continue;
                    }
                    // Retail starts from zero depth, which would fling a car caught far
                    // behind a corner. A plain crossing gives the same result here.
                    let before = depth + normal.dot(step).min(0.);
                    push(normal, depth, before.max(0.));
                    self.contacts.push(Contact {
                        edge: (f, i),
                        depth,
                    });
                }
            }
        }
        if self.contacts.is_empty() {
            self.clear = pos;
        }
        touched.then(|| Vec3::new(accel.x, 0., accel.y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<MrmSpline> {
        vec![MrmSpline {
            points: vec![
                [0., 0., 0.],
                [100., 0., 0.],
                [100., 0., 100.],
                [0., 0., 100.],
            ],
        }]
    }

    fn drive(fences: &[MrmSpline], mut pos: Vec3, mut vel: Vec3) -> (Vec3, f32) {
        let mut fence = ArenaFence::default();
        let mut far = pos.x;
        for _ in 0..600 {
            if let Some(a) = fence.track(fences, Some(1), pos, 1. / 60.) {
                vel += a / 60.;
            }
            pos += vel / 60.;
            far = far.max(pos.x);
        }
        (pos, far)
    }

    #[test]
    fn a_car_leaving_the_arena_is_stopped_and_pushed_back() {
        let (pos, far) = drive(&square(), Vec3::new(80., 0., 50.), Vec3::X * 30.);
        assert!(far > 101. && far < 104., "furthest {far}");
        assert!(pos.x < 100.5, "came back to {}", pos.x);
    }

    #[test]
    fn slipping_round_a_corner_is_caught_without_a_fling() {
        // Past one side near its end, a car can run beyond the next one until it steers back.
        let (square, mut fence) = (square(), ArenaFence::default());
        let (mut pos, mut vel) = (Vec3::new(80., 0., 75.), Vec3::new(30., 0., 29.5));
        let (mut far, mut fastest) = (0_f32, 0_f32);
        for _ in 0..900 {
            if let Some(a) = fence.track(&square, Some(1), pos, 1. / 60.) {
                vel += a / 60.;
            }
            vel.x = (vel.x - 3. / 60.).max(if pos.x < 90. { 0. } else { -5. });
            pos += vel / 60.;
            far = far.max(pos.z);
            fastest = fastest.max(vel.length());
        }
        assert!(far > 105., "ran past the corner: {far}");
        assert!(pos.x < 100.5 && pos.z < 100.5, "{pos}");
        assert!(fastest < 80., "{fastest}");
    }

    #[test]
    fn fences_are_one_way_and_ignore_teleports() {
        let (pos, _) = drive(&square(), Vec3::new(-20., 0., 50.), Vec3::X * 5.);
        assert!((pos.x - 30.).abs() < 0.1, "entering is free: {}", pos.x);
        let mut fence = ArenaFence::default();
        let square = square();
        assert!(
            fence
                .track(&square, Some(1), Vec3::new(50., 0., 50.), 0.1)
                .is_none()
        );
        assert!(
            fence
                .track(&square, Some(1), Vec3::new(150., 0., 50.), 0.1)
                .is_none()
        );
        assert!(
            fence
                .track(&square, Some(1), Vec3::new(151., 0., 50.), 0.1)
                .is_none()
        );
    }
}
