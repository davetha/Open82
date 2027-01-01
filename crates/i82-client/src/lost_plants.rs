//! Lost Feature: plants on open ground. The options text still has a "Vegetation" switch, and
//! every ground type names a bush model (`Scrounge: ns_dbs01-10` in `terr_sq.def`), but the 1999
//! program never places one. Where they stand is ours; they block nothing.

use crate::{ActiveSim, ActiveVfs};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use i82_audio::I82AudioBank;
use i82_render::model::{ModelLod, SbxVfxPrototypeCache};

const CELL: f32 = 12.;
/// Cells around the camera, about 110 m.
const REACH: i32 = 9;
/// How deep a full-size bush sits in the ground. Model 10 stands on a stem too thin to see.
fn sink(model: u8) -> f32 {
    if model == 10 { 0.45 } else { 0.1 }
}

/// The twigs are thinner than a far texel, so the usual cut of 0.45 would erase whole bushes.
const ALPHA_CUT: f32 = 0.22;

#[derive(Component)]
pub struct Plant;

/// The materials belong to the plant models alone and are shared by all copies.
pub fn keep_thin_twigs(
    plants: Query<&Children, Added<Plant>>,
    parts: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    for part in plants.iter().flatten() {
        let Ok(material) = parts.get(*part) else {
            continue;
        };
        let thin = materials
            .get(&material.0)
            .is_some_and(|m| m.alpha_mode != AlphaMode::Mask(ALPHA_CUT));
        if thin && let Some(mut material) = materials.get_mut(&material.0) {
            material.alpha_mode = AlphaMode::Mask(ALPHA_CUT);
        }
    }
}

/// What stands in a cell: nothing, or a plant.
type Field = HashMap<IVec2, Option<Entity>>;

/// Four numbers from 0 to 1, always the same for one cell.
fn dice(cell: IVec2) -> [f32; 4] {
    let mut h =
        (cell.x as u32).wrapping_mul(0x9e37_79b1) ^ (cell.y as u32).wrapping_mul(0x85eb_ca77);
    std::array::from_fn(|_| {
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
        h = h.wrapping_add(0x9e37_79b9);
        (h >> 8) as f32 / 0x0100_0000 as f32
    })
}

/// A plant's place in its cell, its turn and its size; thickets and bare patches alternate.
fn plant_in(cell: IVec2) -> Option<(Vec2, f32, f32)> {
    let [chance, x, z, turn] = dice(cell);
    let [patch, ..] = dice(cell.div_euclid(IVec2::splat(5)) + IVec2::splat(7919));
    (chance < 0.1 + 0.4 * patch * patch).then(|| {
        let at = (cell.as_vec2() + Vec2::new(x, z)) * CELL;
        (
            at,
            turn * std::f32::consts::TAU,
            0.7 + 0.6 * (x * 7.3).fract(),
        )
    })
}

#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    sim: Option<Res<ActiveSim>>,
    bank: Option<Res<I82AudioBank>>,
    vfs: Res<ActiveVfs>,
    cache: Option<ResMut<SbxVfxPrototypeCache>>,
    camera: Query<&GlobalTransform, crate::MainViewFilter>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut field: Local<(Option<Entity>, Field)>,
) {
    let (root, plants) = &mut *field;
    let (Some(sim), Some(mut cache), Some(eye)) = (sim, cache, camera.iter().next()) else {
        plants.clear();
        *root = None;
        return;
    };
    // A new level takes the old plants with it.
    if *root != Some(sim.arena_root) {
        plants.clear();
        *root = Some(sim.arena_root);
    }
    if !bank.is_some_and(|b| b.lost_features_audio) {
        for plant in plants.drain().filter_map(|(_, plant)| plant) {
            commands.entity(plant).try_despawn();
        }
        return;
    }
    let eye = eye.translation();
    let here = (Vec2::new(eye.x, eye.z) / CELL).floor().as_ivec2();
    let inside = |cell: IVec2, reach: i32| (cell - here).length_squared() <= reach * reach;
    plants.retain(|cell, plant| {
        let keep = inside(*cell, REACH + 2);
        if let Some(plant) = plant.filter(|_| !keep) {
            commands.entity(plant).try_despawn();
        }
        keep
    });
    for x in -REACH..=REACH {
        for z in -REACH..=REACH {
            let cell = here + IVec2::new(x, z);
            if !inside(cell, REACH) || plants.contains_key(&cell) {
                continue;
            }
            let plant = plant_in(cell).and_then(|(at, turn, size)| {
                let (spot, model) = sim.session.world.plant_spot(at)?;
                let plant = cache.spawn(
                    &mut commands,
                    Some(sim.arena_root),
                    Transform::from_translation(spot - Vec3::Y * sink(model) * size)
                        .with_rotation(Quat::from_rotation_y(turn))
                        .with_scale(Vec3::splat(size)),
                    &format!("ns_dbs{model:02}.sbx"),
                    ModelLod::Lod1,
                    false,
                    vfs.provider.as_ref(),
                    &mut meshes,
                    &mut materials,
                    &mut images,
                )?;
                commands.entity(plant).insert(Plant);
                Some(plant)
            });
            plants.insert(cell, plant);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plants_are_the_same_every_time_and_not_too_many() {
        let cells = || (-50..50).flat_map(|x| (-50..50).map(move |z| IVec2::new(x, z)));
        let count = cells().filter(|c| plant_in(*c).is_some()).count();
        assert!((1_500..3_500).contains(&count), "{count}");
        for cell in cells() {
            assert_eq!(plant_in(cell), plant_in(cell));
            if let Some((at, _, size)) = plant_in(cell) {
                assert_eq!((at / CELL).floor().as_ivec2(), cell);
                assert!((0.7..=1.3).contains(&size));
            }
        }
    }
}
