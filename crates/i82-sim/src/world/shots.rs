//! What a shot meets on an object: the visible faces of the model (0x100eba20), each from its
//! front only (0x101330ae). Cars meet simpler boxes.

use std::sync::Arc;

use glam::{Quat, Vec3};
use i82_formats::sbx::SbxModel;

use super::{MeshTri, SimWorld, closest_point_on_triangle};

/// Parts that are not seen on an intact object up close.
const HIDDEN: [&str; 12] = [
    "H_LOD2", "H_LOD3", "H_COLL", "H_HULK", "H_CHUNK", "H_CHUNKS", "H_DAMAGE", "H_ANIM", "H_VPIT",
    "H_LIGHTS", "H_LGTC", "H_DEAD",
];

pub(super) struct ShotModel {
    faces: Vec<[Vec3; 3]>,
    center: Vec3,
    radius: f32,
}

impl ShotModel {
    pub fn new(model: &SbxModel) -> Option<Arc<Self>> {
        let hidden = |mut ni: usize| {
            for _ in 0..=model.nodes.len() {
                let node = &model.nodes[ni];
                let named = |s: &&str| node.name.eq_ignore_ascii_case(s);
                if HIDDEN.iter().any(named) || node.name.eq_ignore_ascii_case("H_DEATH") {
                    return true;
                }
                match node.parent {
                    Some(p) if p < model.nodes.len() && p != ni => ni = p,
                    _ => break,
                }
            }
            false
        };
        let mut faces = Vec::new();
        for (ni, node) in model.nodes.iter().enumerate() {
            let Some(mesh) = node.mesh.as_ref().filter(|_| !hidden(ni)) else {
                continue;
            };
            let to_model = model.world_transform(ni);
            for face in &mesh.faces {
                let corner = |i: usize| {
                    let v = mesh.vertices.get(face.vertex_indices[i] as usize)?;
                    Some(to_model.transform_point3(Vec3::from_array(*v)))
                };
                if let (Some(a), Some(b), Some(c)) = (corner(0), corner(1), corner(2))
                    && (b - a).cross(c - a).length_squared() > 1e-10
                {
                    faces.push([a, b, c]);
                }
            }
        }
        let points = || faces.iter().flatten().copied();
        let low = points().reduce(Vec3::min)?;
        let high = points().reduce(Vec3::max)?;
        let center = (low + high) * 0.5;
        let radius = points().map(|p| p.distance(center)).fold(0., f32::max);
        Some(Arc::new(Self {
            faces,
            center,
            radius,
        }))
    }
}

/// An object whose boxes are only for cars.
#[derive(Clone)]
pub(super) struct ShotBody {
    pub model: Arc<ShotModel>,
    pub position: Vec3,
    pub rotation: Quat,
    /// Windows and things that fly off, which have no solid boxes.
    pub breakaway: bool,
}

/// Where a path of `delta` from `from` meets the front of this face.
fn face_hit(from: Vec3, delta: Vec3, [a, b, c]: [Vec3; 3]) -> Option<(f32, Vec3)> {
    let normal = (b - a).cross(c - a);
    let toward = delta.dot(normal);
    if toward >= 0. {
        return None;
    }
    let t = (a - from).dot(normal) / toward;
    if !(0. ..=1.).contains(&t) {
        return None;
    }
    let point = from + delta * t;
    (point.distance_squared(closest_point_on_triangle(point, a, b, c)) < 1e-6)
        .then(|| (t, normal.normalize_or(Vec3::Y)))
}

/// The same for a face of a building, which keeps the corners in their order.
pub(super) fn hits_back(delta: Vec3, tri: &MeshTri) -> bool {
    delta.dot((tri.b - tri.a).cross(tri.c - tri.a)) >= 0.
}

impl SimWorld {
    /// The nearest object with a body of its own on the way: how far, which, and the face.
    pub(super) fn shot_body_hit(
        &self,
        from: Vec3,
        to: Vec3,
        breakaway: bool,
    ) -> Option<(f32, u32, Vec3)> {
        let delta = to - from;
        let length_sq = delta.length_squared().max(1e-12);
        let mut first: Option<(f32, u32, Vec3)> = None;
        for (&id, body) in &self.shot_bodies {
            if body.breakaway != breakaway {
                continue;
            }
            let center = body.position + body.rotation * body.model.center;
            let t = ((center - from).dot(delta) / length_sq).clamp(0., 1.);
            if (from + delta * t).distance_squared(center) > body.model.radius.powi(2) {
                continue;
            }
            let back = body.rotation.inverse();
            let (local_from, local_delta) = (back * (from - body.position), back * delta);
            let hit = (body.model.faces.iter())
                .filter_map(|&face| face_hit(local_from, local_delta, face))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(t, _)| first.is_none_or(|f| *t < f.0));
            if let Some((t, normal)) = hit
                && !self.breakables.iter().any(|p| p.prop_id == id && p.broken)
            {
                first = Some((t, id, body.rotation * normal));
            }
        }
        first
    }
}

#[cfg(test)]
impl SimWorld {
    /// An empty field for tests.
    pub(crate) fn clear_objects(&mut self) {
        self.mesh_colliders.clear();
        self.box_colliders.clear();
        self.box_props.clear();
        self.shot_bodies.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{Vec2, Vec3Swizzles};

    use crate::modes::GameMode;
    use crate::tests::load_test_session_mode;

    const CACTUS: [f32; 2] = [1806.5858, 1471.1128];
    const FENCE: [f32; 2] = [832., 640.];

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave357_shots_hit_what_is_seen() {
        // A shot across the object that stands here, in its own metres.
        let shot = |world: &SimWorld, place: [f32; 2], from: [f32; 3], to: [f32; 3]| {
            let away = |b: &ShotBody| b.position.xz().distance(place.into());
            let (&id, body) = (world.shot_bodies.iter())
                .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))
                .unwrap();
            assert!(away(body) < 0.1);
            let at = |p: [f32; 3]| body.position + body.rotation * Vec3::from_array(p);
            let hit = world.shot_body_hit(at(from), at(to), body.breakaway);
            hit.filter(|h| h.1 == id).map(|h| h.0)
        };
        let t03 = load_test_session_mode("t03", GameMode::KillFest, false).unwrap();
        let over = |x: f32, y: f32| {
            let there = shot(&t03.world, CACTUS, [x, y, -4.], [x, y, 4.]);
            let back = shot(&t03.world, CACTUS, [x, y, 4.], [x, y, -4.]);
            assert_eq!(there.is_some(), back.is_some(), "closed all round");
            // The near side stops it, not the inside of the far one.
            assert!(there.into_iter().chain(back).sum::<f32>() < 1.);
            there.is_some()
        };
        assert!(over(0.7, 3.), "the arm");
        assert!(!over(0.3, 1.), "beside the trunk");

        let t01 = load_test_session_mode("t01", GameMode::KillFest, false).unwrap();
        let over = |x: f32, y: f32| shot(&t01.world, FENCE, [x, y, -4.], [x, y, 4.]).is_some();
        assert!(over(4., 2.) && !over(4., 4.08));
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave357_road_points_lie_two_metres_apart() {
        let sim = load_test_session_mode("t12", GameMode::KillFest, true).unwrap();
        let world = &sim.world;
        let middle = |e: (Vec2, Vec2)| e.0.midpoint(e.1);
        for pair in world.road_edges.iter().flat_map(|r| r.windows(2)) {
            let step = middle(pair[0]).distance(middle(pair[1]));
            assert!((1.9..2.2).contains(&step), "{step}");
        }
    }

    #[test]
    fn wave357_a_face_stops_shots_from_the_front() {
        let face = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let p = Vec3::new(0.2, 0.2, 1.);
        let (t, normal) = face_hit(p, Vec3::Z * -2., face).unwrap();
        assert!((t - 0.5).abs() < 1e-6 && normal == Vec3::Z);
        assert!(face_hit(p - Vec3::Z * 2., Vec3::Z * 2., face).is_none());
    }
}
