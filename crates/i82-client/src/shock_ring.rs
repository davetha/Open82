//! The flat ring that runs out from an explosion (0x1019a600, kind 1).

use crate::{ActiveSim, VfxAssets};
use bevy::asset::RenderAssetUsages;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

const SECONDS: f32 = 0.5;
const START_RADIUS: f32 = 10.;
const SPEED: f32 = 25.;
const SEGMENTS: u32 = 16;
pub const FADES: usize = 8;

#[derive(Component, Default)]
pub struct ShockRing {
    age: f32,
}

/// A ring of radius 1. Its half width grows from 1 to 2 m while the radius goes from 10 to
/// 22.5 m, so a tenth of the radius is right all the way.
pub fn mesh() -> Mesh {
    let (mut positions, mut uvs, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..=SEGMENTS {
        let (sin, cos) = (i as f32 / SEGMENTS as f32 * std::f32::consts::TAU).sin_cos();
        for (radius, u) in [(0.9, 0.), (1.1, 1.)] {
            positions.push([cos * radius, 0., sin * radius]);
            uvs.push([u, i as f32]);
        }
        if i < SEGMENTS {
            let a = i * 2;
            indices.extend([a, a + 2, a + 1, a + 1, a + 2, a + 3]);
        }
    }
    let normals = vec![[0., 1., 0.]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}

/// The ring's brightness falls evenly to nothing.
pub fn materials(
    picture: Option<Handle<Image>>,
    materials: &mut Assets<StandardMaterial>,
) -> [Handle<StandardMaterial>; FADES] {
    std::array::from_fn(|i| {
        let light = 1. - i as f32 / FADES as f32;
        materials.add(StandardMaterial {
            base_color: Color::srgb(light, light, light),
            base_color_texture: picture.clone(),
            alpha_mode: AlphaMode::Add,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            ..default()
        })
    })
}

pub fn spawn(commands: &mut Commands, assets: &VfxAssets, arena: Entity, at: Vec3) {
    commands.spawn((
        ShockRing::default(),
        Mesh3d(assets.ring_mesh.clone()),
        MeshMaterial3d(assets.ring_mats[0].clone()),
        Transform::from_translation(at + Vec3::Y).with_scale(Vec3::splat(START_RADIUS)),
        NotShadowCaster,
        NotShadowReceiver,
        ChildOf(arena),
    ));
}

pub fn update(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    assets: Option<Res<VfxAssets>>,
    mut rings: Query<(
        Entity,
        &mut ShockRing,
        &mut Transform,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
) {
    let (Some(assets), Some(_)) = (assets, sim) else {
        return;
    };
    for (entity, mut ring, mut tf, mut material) in &mut rings {
        ring.age += time.delta_secs();
        if ring.age >= SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        tf.scale = Vec3::splat(START_RADIUS + SPEED * ring.age);
        let fade = (ring.age / SECONDS * FADES as f32) as usize;
        material.0 = assets.ring_mats[fade.min(FADES - 1)].clone();
    }
}
