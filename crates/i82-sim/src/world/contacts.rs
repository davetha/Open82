//! Chassis edge intersections for structure contacts.
use super::{BreakableProp, SimWorld, box_interval, box_normal, closest_point_on_triangle};
use crate::vehicle::{
    VehicleState, angular_response, closing_speed, collision_arm, contact_direction,
    contact_velocity,
};
use glam::{Quat, Vec3};

// The 12 segment pairs at 0x101e8cf8..0x101ea7e9, expressed in
// scrape_corners' X/Z/Y bit order instead of the collider's corner order.
const EDGES: [(usize, usize); 12] = [
    (0, 1),
    (0, 2),
    (0, 4),
    (2, 6),
    (6, 4),
    (7, 6),
    (7, 5),
    (7, 3),
    (3, 1),
    (5, 1),
    (5, 4),
    (3, 2),
];

#[derive(Default)]
struct Contacts(Vec<(Vec3, Vec3, u32)>);

impl Contacts {
    // 0x101e5e80: keep the first normal and accumulate points, not normals.
    fn add(&mut self, normal: Vec3, point: Vec3) {
        if let Some((_, sum, count)) = self.0.iter_mut().find(|(n, ..)| n.dot(normal) > 0.99) {
            *sum += point;
            *count += 1;
        } else if self.0.len() < 32 {
            self.0.push((normal, point, 1));
        }
    }

    fn box_edges(&mut self, corners: &[Vec3; 8], center: Vec3, inv: Quat, half: Vec3) {
        let local = corners.map(|p| inv * (p - center));
        for (a, b) in EDGES {
            let delta = local[b] - local[a];
            let Some((enter, exit)) = box_interval(local[a], delta, half) else {
                continue;
            };
            let mut first = None;
            for t in [enter, exit] {
                if !(0. ..=1.).contains(&t) {
                    continue;
                }
                let point = corners[a].lerp(corners[b], t);
                // The return ray contributes only a distinct second hit.
                if first.is_some_and(|p: Vec3| point.distance_squared(p) <= 0.05) {
                    continue;
                }
                let normal = inv.inverse() * box_normal(local[a] + delta * t, half);
                self.add(normal, point);
                first = Some(point);
            }
        }
    }

    fn faces(mut self, origin: Vec3) -> impl Iterator<Item = (Vec3, Vec3)> {
        let mut normal_sum = Vec3::ZERO;
        let mut point_sum = Vec3::ZERO;
        let mut total = 0;
        for &(normal, points, count) in &self.0 {
            normal_sum += normal;
            point_sum += points;
            total += count;
        }
        // 0x101e7c9e: opposing groups nearly cancel. Use the direction
        // from their combined centroid to the moving body's origin.
        if total != 0 && normal_sum.length_squared() < 0.05 {
            let point = point_sum / total as f32;
            self.0.clear();
            self.add(contact_direction(origin - point), point);
        }
        self.0
            .into_iter()
            .map(|(n, sum, count)| (n, sum / count as f32))
    }
}

// 0x101da040..0x101dcc94 handles box contacts separately from the
// BSP edge rays. A narrow post can fit between both chassis side edges.
// Approximate the winning contact with the least-overlap separating axis
// and the midpoint of the shared interval on the other faces.
fn box_contact(
    car: &VehicleState,
    corners: &[Vec3; 8],
    prop: &BreakableProp,
) -> Option<(Vec3, Vec3)> {
    let center = (corners[0] + corners[7]) * 0.5;
    let offset = center - prop.center;
    let axes = [Vec3::X, Vec3::Y, Vec3::Z];
    let body = axes.map(|a| car.rotation * a);
    let other = axes.map(|a| prop.rotation * a);
    let half = (car.rotation.inverse() * (corners[7] - corners[0])).abs() * 0.5;
    let radius = |basis: [Vec3; 3], extents: Vec3, n: Vec3| {
        Vec3::from_array(basis.map(|a| a.dot(n).abs())).dot(extents)
    };
    let mut depth = f32::INFINITY;
    let mut normal = Vec3::ZERO;
    for n in body
        .into_iter()
        .chain(other)
        .chain(body.into_iter().flat_map(|a| other.map(|b| a.cross(b))))
    {
        if n.length_squared() < 1e-8 {
            continue;
        }
        let n = n.normalize();
        let separation = offset.dot(n);
        let overlap =
            radius(body, half, n) + radius(other, prop.half_extents, n) - separation.abs();
        if overlap <= 0. {
            return None;
        }
        if overlap < depth {
            depth = overlap;
            normal = n * separation.signum();
        }
    }
    let mut point = center;
    for (i, axis) in body.into_iter().enumerate() {
        let d = -offset.dot(axis);
        let r = radius(other, prop.half_extents, axis);
        point += axis * (0.5 * ((d - r).max(-half[i]) + (d + r).min(half[i])));
    }
    Some((normal, point))
}

impl SimWorld {
    // Retain the solver's winning placement and penetration correction.
    // Refine its lever and face using the corresponding edge intersections.
    pub(crate) fn structure_contact(
        &self,
        id: u32,
        origin: Vec3,
        corners: &[Vec3; 8],
        outward: Vec3,
    ) -> Option<(Vec3, Vec3)> {
        let mut hits = Contacts::default();
        if let Some(boxes) = self.breakable_boxes.get(&id) {
            for b in boxes {
                hits.box_edges(corners, b.center, b.inv_rotation, b.half_extents);
            }
        }
        for mesh in self
            .mesh_colliders
            .iter()
            .filter(|m| m.active && m.prop_id == Some(id))
        {
            for tri in &mesh.wall_tris {
                let n = if outward.dot(tri.normal) < 0. {
                    -tri.normal
                } else {
                    tri.normal
                };
                for (a, b) in EDGES {
                    let delta = corners[b] - corners[a];
                    let denom = delta.dot(n);
                    if denom.abs() < 1e-6 {
                        continue;
                    }
                    let t = (tri.a - corners[a]).dot(n) / denom;
                    if (0. ..=1.).contains(&t) {
                        let p = corners[a] + delta * t;
                        if p.distance_squared(closest_point_on_triangle(p, tri.a, tri.b, tri.c))
                            < 1e-6
                        {
                            hits.add(n, p);
                        }
                    }
                }
            }
        }
        hits.faces(origin).find(|(n, _)| n.dot(outward) > 0.99)
    }

    pub(crate) fn drive_through(&mut self, car: &VehicleState, events: &mut Vec<crate::SimEvent>) {
        if !car.is_active() {
            return;
        }
        let mut corners = None;
        let center = car.position + car.rotation * car.spec.bbox_center;
        for index in 0..self.breakables.len() {
            let prop = &self.breakables[index];
            if prop.broken
                || prop.weapon_only
                || center.distance_squared(prop.center)
                    > (car.spec.bounding_radius + prop.half_extents.length()).powi(2)
            {
                continue;
            }
            let corners = corners.get_or_insert_with(|| car.chassis_corners());
            let mut hits = Contacts::default();
            let bsp = self
                .bsp_breakaways
                .get(prop.prop_id as usize)
                .copied()
                .unwrap_or(prop.is_window);
            let (bias, restitution) = if bsp {
                hits.box_edges(corners, prop.center, prop.inv_rotation, prop.half_extents);
                (0.15, 0.2)
            } else {
                // 0x101dd146 and 0x101dd1b8 overwrite the ordinary values.
                if let Some((normal, point)) = box_contact(car, corners, prop) {
                    hits.add(normal, point);
                }
                (0.4, 0.5)
            };
            for (normal, point) in hits.faces(car.position) {
                // 0x101e8755..0x101e889f. The temporary contact computes J
                // for +0x108 and is freed without entering the wall solver.
                let speed = contact_velocity(car, point).dot(normal) - bias;
                if speed >= 0. || normal == Vec3::ZERO {
                    continue;
                }
                let arm = collision_arm(car, point);
                let dw = angular_response(car, arm, normal);
                let j = (1. + restitution) * closing_speed(speed)
                    / (car.spec.mass_kg.recip() + arm.cross(normal).dot(dw));
                let hit = normal * (j * super::RAM_MASS_KG / car.spec.mass_kg);
                let window = prop.is_window;
                if self.break_prop(index, hit, events).is_some()
                    && !window
                    && let Some(crate::SimEvent::PropBroken {
                        loudness, rammed, ..
                    }) = events.last_mut()
                {
                    // 0x1022f428, in 127ths
                    *loudness = (j.abs() / 250.).min(127.) / 127.;
                    *rammed = true;
                }
                break;
            }
        }
    }
}
