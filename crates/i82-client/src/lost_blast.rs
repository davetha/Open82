//! Lost Feature: a fire ball and a cloud as models. The 1999 program can build and animate them
//! (0x10084a30, 0x10084e20) but never does.

use crate::ActiveVfs;
use bevy::camera::primitives::MeshAabb;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use i82_render::model::{ModelLod, SbxVfxPrototypeCache};

/// The original takes its time and size from a caller that does not exist, so both are ours.
const SECONDS: f32 = 0.9;
const MODELS: [(&str, f32); 2] = [("exbd_fbl.sbx", 0.55), ("exbd_cld.sbx", 0.8)];

#[derive(Component)]
pub struct LostBlast {
    age: f32,
    radius: f32,
    /// Materials of this one explosion, and the model's own radius; empty until it is built.
    fade: Vec<Handle<StandardMaterial>>,
    model_radius: f32,
}

/// Size and opacity at `t` from 0 to 1 (0x10084ec9, 0x10084f05).
fn look(t: f32) -> (f32, f32) {
    let left = 1. - t;
    (1. - left * left, if t <= 0.5 { 1. } else { 2. * left })
}

#[allow(clippy::too_many_arguments)]
pub fn spawn(
    commands: &mut Commands,
    cache: &mut SbxVfxPrototypeCache,
    arena: Entity,
    at: Vec3,
    radius: f32,
    vfs: &ActiveVfs,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) {
    for (model, share) in MODELS {
        if let Some(ball) = cache.spawn(
            commands,
            Some(arena),
            Transform::from_translation(at).with_scale(Vec3::splat(0.01)),
            model,
            ModelLod::All,
            false,
            vfs.provider.as_ref(),
            meshes,
            materials,
            images,
        ) {
            commands.entity(ball).insert(LostBlast {
                age: 0.,
                radius: radius * share,
                fade: Vec::new(),
                model_radius: 0.,
            });
        }
    }
}

pub fn update(
    time: Res<Time>,
    mut commands: Commands,
    mut blasts: Query<(Entity, &mut LostBlast, &mut Transform)>,
    children: Query<&Children>,
    parts: Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: Res<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for (entity, mut blast, mut place) in &mut blasts {
        if blast.fade.is_empty() {
            for part in std::iter::once(entity).chain(children.iter_descendants(entity)) {
                let Ok((mesh, material)) = parts.get(part) else {
                    continue;
                };
                let Some(mut own) = materials.get(&material.0).cloned() else {
                    continue;
                };
                own.alpha_mode = AlphaMode::Blend;
                own.unlit = true;
                let own = materials.add(own);
                blast.fade.push(own.clone());
                if let Some(size) = meshes.get(&mesh.0).and_then(MeshAabb::get_aabb) {
                    blast.model_radius = blast.model_radius.max(size.half_extents.max_element());
                }
                commands.entity(part).insert((
                    MeshMaterial3d(own),
                    NotShadowCaster,
                    NotShadowReceiver,
                ));
            }
        }
        blast.age += time.delta_secs();
        let t = blast.age / SECONDS;
        if t >= 1. {
            commands.entity(entity).despawn();
            continue;
        }
        let (size, alpha) = look(t);
        place.scale = Vec3::splat((size * blast.radius / blast.model_radius.max(0.01)).max(0.01));
        for material in &blast.fade {
            if let Some(mut material) = materials.get_mut(material) {
                material.base_color.set_alpha(alpha);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_grows_fast_then_fades_in_the_second_half() {
        assert_eq!(look(0.), (0., 1.));
        assert_eq!(look(0.5), (0.75, 1.));
        assert_eq!(look(0.75), (0.9375, 0.5));
        assert_eq!(look(1.), (1., 0.));
    }
}
