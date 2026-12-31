//! Branching storm lightning. Retail ships the finished class (ctor `0x1008d1d0`, step
//! `0x1008d590`) but nothing ever creates one, so Open82 only shows it with Lost Features on.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// Fall speed set by the constructor, and the 10 steps taken per frame.
const FALL: f32 = -50.0;
/// The step takes the frame time; 60 Hz keeps the shape independent of our frame rate.
const STEP: f32 = 1.0 / 60.0;
/// The class stores its path in a fixed array of 256 points.
const MAX_POINTS: usize = 256;
/// Ours: retail never bounds the branches because it never runs.
const MAX_BRANCHES: usize = 24;
const SECONDS: f32 = 0.28;

#[derive(Component)]
pub struct StormBolt {
    age: f32,
}

struct Path {
    points: Vec<Vec3>,
    width: f32,
}

/// MSVC `rand()`, which the DLL calls at `0x1020ec40`.
fn rand(seed: &mut u32) -> i32 {
    *seed = seed.wrapping_mul(214_013).wrapping_add(2_531_011);
    ((*seed >> 16) & 0x7fff) as i32
}

fn trace(start: Vec3, width: f32, floor: f32, seed: &mut u32) -> Vec<Path> {
    let mut paths = vec![Path {
        points: vec![start],
        width,
    }];
    let mut next = 0;
    while next < paths.len() {
        let width = paths[next].width;
        let mut position = paths[next].points[0];
        let mut velocity = Vec3::new(0.0, FALL, 0.0);
        let mut push = Vec3::ZERO;
        while position.y > floor && paths[next].points.len() < MAX_POINTS {
            position += velocity * STEP;
            velocity += push * STEP;
            // A fresh sideways push of up to 500 every step.
            push.x = (rand(seed) % 10_000 - 5_000) as f32 / 10.0;
            push.z = (rand(seed) % 10_000 - 5_000) as f32 / 10.0;
            paths[next].points.push(position);
            // One step in 40 starts a half-width branch.
            if rand(seed) % 40 == 4 && paths.len() <= MAX_BRANCHES {
                paths.push(Path {
                    points: vec![position],
                    width: width / 2.0,
                });
            }
        }
        next += 1;
    }
    paths
}

/// Two crossed ribbons per path, so the bolt has width from every side.
fn mesh(paths: &[Path]) -> Mesh {
    let (mut positions, mut uvs, mut indices) = (vec![], vec![], vec![]);
    for path in paths {
        for side in [Vec3::X, Vec3::Z] {
            let half = side * path.width * 0.5;
            let base = positions.len() as u32;
            for (i, &p) in path.points.iter().enumerate() {
                positions.extend([p - half, p + half]);
                // `electric.tga` glows across its width and is uniform along its length.
                uvs.extend([[0.0, 0.5], [1.0, 0.5]]);
                if i > 0 {
                    let b = base + i as u32 * 2;
                    indices.extend([b - 2, b - 1, b, b, b - 1, b + 1]);
                }
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![Vec3::Y; positions.len()])
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// Strikes the ground at `strike`. The mesh is freed with the entity.
pub fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<StandardMaterial>,
    root: Entity,
    strike: Vec3,
    mut seed: u32,
) {
    let paths = trace(Vec3::Y * 110.0, 1.6, 0.0, &mut seed);
    commands.spawn((
        StormBolt { age: 0.0 },
        Mesh3d(meshes.add(mesh(&paths))),
        MeshMaterial3d(material),
        Transform::from_translation(strike),
        NotShadowCaster,
        ChildOf(root),
    ));
}

pub fn expire_storm_bolts(
    mut commands: Commands,
    time: Res<Time>,
    mut bolts: Query<(Entity, &mut StormBolt)>,
) {
    for (entity, mut bolt) in &mut bolts {
        bolt.age += time.delta_secs();
        if bolt.age >= SECONDS {
            commands.entity(entity).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bolts_reach_the_ground_and_branch_at_half_width() {
        let mut branched = 0;
        for start in 0..40 {
            let mut seed = start;
            let paths = trace(Vec3::Y * 110.0, 1.6, 0.0, &mut seed);
            assert!(paths[0].points.last().unwrap().y <= 0.0);
            assert!(paths.len() <= MAX_BRANCHES + 1);
            for branch in &paths[1..] {
                assert!(branch.width <= 0.8);
                assert!(
                    paths
                        .iter()
                        .any(|p| p.width == branch.width * 2.0
                            && p.points.contains(&branch.points[0]))
                );
            }
            branched += usize::from(paths.len() > 1);
        }
        // 132 steps at 1 in 40 leave about 1 bolt in 28 without a branch.
        assert!(branched >= 34, "{branched}");
    }
}
