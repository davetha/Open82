//! Objects without a wreck model fall in on themselves when they are destroyed (`0x101819c0`):
//! every corner above one metre drops to a rubble height of its own while the heap turns black.

use std::collections::HashMap;

use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use i82_sim::vehicle::GRAVITY;

/// By then everything has come down; the original never stops looking.
const SETTLED: f32 = 12.0;
/// The heap is black after this time (`0x10182ff6`).
const CHARRED: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
struct Corner {
    at: Vec3,
    /// One of the six fields it falls with, `None` once it lies.
    field: Option<usize>,
}

/// A sixth of the ground plan. Only long objects use more than the first.
#[derive(Clone, Copy, Debug, Default)]
struct Field {
    start: f32,
    speed: Vec3,
}

#[derive(Component, Debug)]
pub struct Rubble {
    corners: Vec<Corner>,
    /// Which corner each mesh vertex belongs to.
    vertex_corner: Vec<u32>,
    fields: [Field; 6],
    tall: bool,
    age: f32,
    seed: u32,
    /// The way to the ground for a part that hung above it, in the part's own space.
    drop: Vec3,
}

/// -1..1
fn swing(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 16) as i16 as f32 / 32768.0
}

const FALL_SPEED: f32 = 19.6 * 0.8;

impl Rubble {
    /// Both in the object's own space: `hit` is the side the blow came from, `at` the place, if known.
    pub fn new(positions: &[[f32; 3]], hit: Vec3, at: Option<Vec3>, mut seed: u32) -> Self {
        // Faces have their own copies of a shared corner, which must stay together.
        let mut known: HashMap<[i32; 3], u32> = HashMap::new();
        let mut corners = Vec::new();
        let mut vertex_corner = Vec::with_capacity(positions.len());
        for &p in positions {
            let key = p.map(|v| (v * 200.0).round() as i32);
            vertex_corner.push(*known.entry(key).or_insert_with(|| {
                corners.push(Corner {
                    at: Vec3::from(p),
                    field: None,
                });
                corners.len() as u32 - 1
            }));
        }
        let high = |c: &Corner| c.at.y > 1.0;
        let (lo, hi) = corners
            .iter()
            .filter(|c| high(c))
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), c| {
                (lo.min(c.at), hi.max(c.at))
            });
        let size = (hi - lo).max(Vec3::ZERO);
        // 0x10181e40
        let tower = size.y > size.x && size.y > size.z;
        let long = !tower && size.z > size.y;
        let mut fields = [Field::default(); 6];
        let middle = (lo + hi) * 0.5;
        let place = |at: Vec3| -> usize {
            let row = ((at.z - lo.z) / (size.z / 3.0).max(0.01)).clamp(0.0, 2.0) as usize;
            row * 2 + usize::from(at.x > middle.x)
        };
        if long {
            // 0x10181f80: it starts to give way at the corner that was hit.
            let first = place(at.unwrap_or(middle + hit * size));
            for (i, field) in fields.iter_mut().enumerate() {
                let away = (i % 2).abs_diff(first % 2) + (i / 2).abs_diff(first / 2);
                field.start = away as f32 / 4.0 * 3.0;
                let mut pace = |reach: f32| reach * (0.2 + 0.1 * swing(&mut seed));
                let inward = Vec3::new(pace(size.x * 0.5), 0.0, pace(size.z / 3.0));
                let sides = Vec3::new(
                    if i % 2 == 0 { 1.0 } else { -1.0 },
                    0.0,
                    1.0 - (i / 2) as f32,
                );
                field.speed = inward * sides / (3.0 - field.start).max(0.75);
            }
        }
        for corner in &mut corners {
            if high(corner) {
                corner.field = Some(if long { place(corner.at) } else { 0 });
            }
        }
        Self {
            corners,
            vertex_corner,
            fields,
            tall: size.y > 10.0,
            age: 0.0,
            seed,
            drop: Vec3::ZERO,
        }
    }

    fn step(&mut self, dt: f32) {
        for corner in &mut self.corners {
            let Some(field) = corner.field.map(|f| &self.fields[f]) else {
                continue;
            };
            let chance = swing(&mut self.seed);
            let rest = if self.tall {
                4.87 + 2.8 * chance
            } else {
                1.87 + 0.8 * chance
            };
            if self.age < field.start || corner.at.y <= rest {
                continue;
            }
            corner.at += field.speed * dt;
            if corner.at.y <= rest {
                corner.at.y = rest;
                corner.field = None;
            }
        }
        for field in &mut self.fields {
            if self.age >= field.start {
                field.speed.y -= 0.5 * GRAVITY * dt;
            }
        }
        self.age += dt;
    }

    /// 0x101830bd: high parts come down as a whole at a steady speed.
    fn fallen(&self) -> Vec3 {
        self.drop.clamp_length_max(FALL_SPEED * self.age)
    }

    /// What is left of the colour (`0x10182fed`).
    fn shade(&self) -> f32 {
        0.7 * (1.0 - self.age / CHARRED).max(0.0)
    }

    fn positions(&self) -> Vec<[f32; 3]> {
        self.vertex_corner
            .iter()
            .map(|&i| self.corners[i as usize].at.to_array())
            .collect()
    }
}

/// Turns a freshly spawned copy of the object into falling rubble.
pub fn crumble(
    commands: &mut Commands,
    meshes: &Assets<Mesh>,
    part: (Entity, &Handle<Mesh>),
    hit: Vec3,
    at: Option<Vec3>,
    drop: Vec3,
    seed: u32,
) {
    let (entity, mesh) = part;
    let Some(VertexAttributeValues::Float32x3(positions)) = meshes
        .get(mesh)
        .and_then(|m| m.attribute(Mesh::ATTRIBUTE_POSITION))
    else {
        warn!("rubble: a part without corner positions stays as it is");
        return;
    };
    commands.entity(entity).insert((
        Rubble {
            drop,
            ..Rubble::new(positions, hit, at, seed)
        },
        NoFrustumCulling,
    ));
}

pub fn step_rubble_system(
    mut commands: Commands,
    time: Res<Time>,
    mut heaps: Query<(
        Entity,
        &mut Rubble,
        &mut Transform,
        &Mesh3d,
        &MeshMaterial3d<StandardMaterial>,
    )>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut heap, mut place, mesh, material) in &mut heaps {
        heap.step(dt);
        place.translation = heap.fallen();
        if let Some(mut mesh) = meshes.get_mut(&mesh.0) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, heap.positions());
        }
        if heap.age - dt < CHARRED
            && let Some(mut material) = materials.get_mut(&material.0)
        {
            let s = heap.shade();
            let alpha = material.base_color.alpha();
            material.base_color = Color::linear_rgba(s, s, s, alpha);
        }
        if heap.age > SETTLED {
            commands.entity(entity).remove::<Rubble>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fence(length: f32, height: f32) -> Vec<[f32; 3]> {
        let mut all = Vec::new();
        for i in 0..=12 {
            let z = length * (i as f32 / 12.0 - 0.5);
            for y in [0.0, height] {
                // Two faces share every corner.
                all.extend([[0.1, y, z], [0.1, y, z]]);
            }
        }
        all
    }

    #[test]
    fn wave280_a_destroyed_fence_sinks_into_a_black_heap() {
        let before = fence(12.0, 4.0);
        let mut heap = Rubble::new(&before, Vec3::NEG_Z, None, 5);
        let mut last = heap.positions();
        for _ in 0..(SETTLED * 60.0) as usize {
            heap.step(1.0 / 60.0);
            let now = heap.positions();
            assert!(now.iter().zip(&last).all(|(a, b)| a[1] <= b[1] + 1e-4));
            last = now;
        }
        for (was, now) in before.iter().zip(&last) {
            if was[1] == 0.0 {
                assert_eq!(was, now);
            } else {
                assert!((1.0..=2.7).contains(&now[1]), "{now:?}");
            }
        }
        assert!(last.chunks(2).all(|pair| pair[0] == pair[1]));
        assert_eq!(heap.shade(), 0.0);
    }

    #[test]
    fn a_part_that_hung_in_the_air_comes_down_to_the_ground_and_stays() {
        let mut heap = Rubble::new(&fence(2.0, 1.0), Vec3::X, None, 5);
        heap.drop = Vec3::NEG_Y * 4.5;
        heap.step(0.1);
        assert!((heap.fallen().y + 1.568).abs() < 1e-3);
        (0..60).for_each(|_| heap.step(0.05));
        assert_eq!(heap.fallen(), heap.drop);
    }

    #[test]
    fn wave280_a_long_object_gives_way_where_it_was_hit_first() {
        let mut heap = Rubble::new(&fence(12.0, 4.0), Vec3::NEG_Z, None, 5);
        for _ in 0..30 {
            heap.step(1.0 / 60.0);
        }
        let now = heap.positions();
        assert!(now[2][1] < 4.0 && now[now.len() - 1][1] == 4.0);
        // The same side, but shot at the far end.
        let far = Some(Vec3::new(0.0, 2.0, 12.0));
        let mut heap = Rubble::new(&fence(12.0, 4.0), Vec3::NEG_Z, far, 5);
        for _ in 0..30 {
            heap.step(1.0 / 60.0);
        }
        let now = heap.positions();
        assert!(now[2][1] == 4.0 && now[now.len() - 1][1] < 4.0);
    }
}
