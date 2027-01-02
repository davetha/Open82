//! Crashes bend a car's body (`0x1011d180`, `0x10129e30`): a hit pushes the body shell within
//! about 1.4 m of it inwards, each corner by 10 to 30 cm at most.

use std::collections::HashMap;

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use i82_render::VehicleBodyPanel;
use i82_sim::vehicle::PaintDentHit;

use crate::{ActiveSim, SimVehicleVisual};

#[derive(Default)]
struct Body {
    /// The panels with their undamaged shapes.
    panels: Vec<(Entity, Handle<Mesh>)>,
    hits: usize,
}

#[derive(Resource, Default)]
pub struct BentBodies {
    cars: HashMap<Entity, Body>,
    /// Bent shapes on their way to the graphics card, and for how many pictures yet.
    arriving: Vec<(Entity, Handle<Mesh>, u8)>,
}

/// How far this corner of the shell can be pushed. The original draws lots for every corner; on a
/// finely modelled body that would look like orange peel, so here the limit changes gently.
fn limit(at: Vec3) -> f32 {
    let waves = (4.1 * at.x + 3.7 * at.y + 1.).sin() + (5.3 * at.z - 2.9 * at.x + 2.).sin();
    0.2 + 0.05 * waves
}

/// Moves one corner of the undamaged body and turns its normal along.
fn bend(corner: Vec3, mut normal: Vec3, hits: &[PaintDentHit]) -> (Vec3, Vec3) {
    const REACH_SQ: f32 = 2.;
    let (far, mut moved) = (limit(corner), Vec3::ZERO);
    for hit in hits {
        let push = -hit.local_normal * hit.bend;
        let away = corner + moved - hit.local_point;
        let left = 1. - away.length_squared() / REACH_SQ;
        if moved.dot(push) < 0. || left <= 0. {
            continue;
        }
        moved = (moved + push * (0.5 * left)).clamp_length_max(far);
        normal += away * (0.5 * push.dot(normal));
    }
    (moved, normal)
}

fn bent(mesh: &Mesh, to_car: Mat4, hits: &[PaintDentHit]) -> Option<Mesh> {
    use VertexAttributeValues::Float32x3;
    let Some(Float32x3(mut spots)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION).cloned() else {
        return None;
    };
    let mut normals = match mesh.attribute(Mesh::ATTRIBUTE_NORMAL) {
        Some(Float32x3(normals)) => normals.clone(),
        _ => vec![[0., 1., 0.]; spots.len()],
    };
    let back = to_car.inverse();
    let mut touched = false;
    for (spot, normal) in spots.iter_mut().zip(&mut normals) {
        let corner = to_car.transform_point3(Vec3::from_array(*spot));
        let facing = to_car.transform_vector3(Vec3::from_array(*normal));
        let (by, turned) = bend(corner, facing, hits);
        if by != Vec3::ZERO {
            touched = true;
            *spot = back.transform_point3(corner + by).to_array();
            let turned = back.transform_vector3(turned);
            *normal = turned.normalize_or(Vec3::from_array(*normal)).to_array();
        }
    }
    touched.then(|| {
        let mut mesh = mesh.clone();
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, spots);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        mesh
    })
}

pub fn bend_car_bodies_system(
    mut commands: Commands,
    sim: Option<Res<ActiveSim>>,
    mut state: ResMut<BentBodies>,
    cars: Query<(Entity, &SimVehicleVisual)>,
    children: Query<&Children>,
    nodes: Query<(&Transform, &ChildOf)>,
    mut panels: Query<&mut Mesh3d, With<VehicleBodyPanel>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(sim) = sim else { return };
    #[cfg(not(all(feature = "raytracing", not(target_arch = "wasm32"))))]
    let _ = &mut commands;
    let state = &mut *state;
    state.arriving.retain_mut(|(panel, shape, left)| {
        *left -= 1;
        if *left == 0
            && let Ok(mut worn) = panels.get_mut(*panel)
        {
            worn.0 = shape.clone();
            // The ray tracer picks up the new shape when it has none.
            #[cfg(all(feature = "raytracing", not(target_arch = "wasm32")))]
            commands
                .entity(*panel)
                .remove::<bevy::solari::prelude::RaytracingMesh3d>();
        }
        *left > 0
    });
    state.cars.retain(|car, _| cars.contains(*car));
    for (car, visual) in &cars {
        let hits: Vec<PaintDentHit> = (sim.session.vehicles.iter())
            .find(|v| v.id == visual.vehicle_id && !v.destroyed)
            .and_then(|v| {
                let (paint, hits) = sim.paint_hits.get(&v.body_id())?;
                (*paint == v.paint_generation).then_some(hits)
            })
            .into_iter()
            .flatten()
            .filter(|hit| hit.bend > 0.)
            .copied()
            .collect();
        if hits.len() == state.cars.get(&car).map_or(0, |body| body.hits) {
            continue;
        }
        let body = state.cars.entry(car).or_default();
        if body.panels.is_empty() {
            let found = children.iter_descendants(car);
            body.panels = found
                .filter_map(|e| Some((e, panels.get(e).ok()?.0.clone())))
                .collect();
        }
        body.hits = hits.len();
        for (panel, whole) in &body.panels {
            let (mut to_car, mut at) = (Mat4::IDENTITY, *panel);
            while at != car
                && let Ok((tf, parent)) = nodes.get(at)
            {
                to_car = tf.to_matrix() * to_car;
                at = parent.parent();
            }
            let shape = meshes.get(whole).and_then(|m| bent(m, to_car, &hits));
            let shape = shape.map_or_else(|| whole.clone(), |m| meshes.add(m));
            state.arriving.retain(|(waiting, ..)| waiting != panel);
            state.arriving.push((*panel, shape, 3));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(point: Vec3, normal: Vec3, bend: f32) -> PaintDentHit {
        PaintDentHit {
            local_point: point,
            local_normal: normal,
            intensity: 1.,
            bend,
        }
    }

    #[test]
    fn wave341_a_crash_bends_the_body_inwards_and_only_so_far() {
        // 300 damage moves the spot it hits by 5 cm, and nothing beyond the root of 2 m.
        let light = [hit(Vec3::ZERO, Vec3::Z, 0.1)];
        let (by, _) = bend(Vec3::ZERO, Vec3::Z, &light);
        assert!(by.distance(-Vec3::Z * 0.05) < 1e-6);
        assert_eq!(bend(Vec3::X * 1.42, Vec3::Z, &light).0, Vec3::ZERO);

        let hard = [hit(Vec3::ZERO, Vec3::Z, 1.); 5];
        let (by, _) = bend(Vec3::ZERO, Vec3::Z, &hard);
        assert!((0.1..0.3).contains(&by.length()) && by.z < 0.);
        // Beside the spot the surface now leans towards it.
        let (_, normal) = bend(Vec3::X * 0.5, Vec3::Z, &hard[..1]);
        assert!(normal.x < 0. && normal.z > 0.);
    }
}
