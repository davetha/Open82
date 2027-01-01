//! What a L.A.R.S. strike, a HaVIK dart and a MaGMA dart look like while they last.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use i82_render::VehicleShockSkin;
use i82_render::model::{ModelLod, SbxVfxPrototypeCache};
use i82_sim::SimSession;
use i82_sim::weapons::WeaponClass;
use std::collections::HashMap;
use std::f32::consts::TAU;

use crate::puffs::{Batch, PuffKind, ShotPuffs, fill, unit};
use crate::{
    ActiveSim, ActiveVfs, CameraMode, FlyCamera, I82RenderConfig, SimVehicleVisual, VfxAssets,
};

/// Warning, widening, full beam, narrowing and the last thin second (0x1018abb0).
const COLUMN_SECONDS: f32 = 8.0;
const COLUMN_POINTS: usize = 12;
const COLUMN_STEP: f32 = 30.0;
/// The strike lands after this long (`LARS_DELAY` in the sim).
const STRIKE_AT: f32 = 282.0 / 80.0;
const RING_SEGMENTS: usize = 32;
const RING_DROP: f32 = 200.0;
const RING_FALL: f32 = 150.0;
/// 0x1018a6f0 has the column white; a dart's life is 8 s (0x101b092a).
const DART_SECONDS: f32 = 8.0;
const DART_DELAY: f32 = 0.3;
const BOLT_HEIGHT: f32 = 100.0;
/// The bolt takes 8 steps per picture of its frame time; 60 Hz keeps the shape our own.
const BOLT_STEP: f32 = 1.0 / 60.0;
const BOLT_STEPS_PER_SECOND: f32 = 8.0 * 60.0;
const MAX_BRANCHES: usize = 24;
const MAGMA_EVERY: f32 = 0.3;
const MAGMA_SECONDS: f32 = 0.55;
const MAGMA_FADES: usize = 8;

/// Half the width of the L.A.R.S. beam.
pub fn beam_width(age: f32) -> f32 {
    let swell = match age {
        t if t < 1.0 => 0.0,
        t if t < 2.0 => t - 1.0,
        t if t < 6.0 => 1.0,
        t if t < 7.0 => 7.0 - t,
        _ => 0.0,
    };
    0.5 + 7.5 * swell
}

struct Column {
    shot: u64,
    foot: Vec3,
    age: f32,
    flames: f32,
}

struct Ring {
    foot: Vec3,
    age: f32,
}

impl Ring {
    /// Height above the ground, radius, half width and brightness (0x1019aed0, 0x1019b220).
    fn shape(&self) -> Option<(f32, f32, f32, f32)> {
        let landed = self.age - (RING_DROP - 1.0) / RING_FALL;
        if landed < 0.0 {
            Some((RING_DROP - RING_FALL * self.age, 20.0, 4.0, 1.0))
        } else if landed < 1.0 {
            Some((1.0, 20.0 + 75.0 * landed, 4.0 + 4.0 * landed, 1.0 - landed))
        } else {
            None
        }
    }
}

struct BoltPath {
    points: Vec<Vec3>,
    half: f32,
    /// Steps the parent had taken when this branch split off.
    begins: usize,
}

struct Bolt {
    paths: Vec<BoltPath>,
    age: f32,
}

/// 0x10188af0: falls at 60 m/s with random pushes, and is pulled back over the target.
fn trace_bolt(target: Vec3, rng: &mut u32) -> Vec<BoltPath> {
    let mut paths = vec![BoltPath {
        points: vec![target + Vec3::Y * BOLT_HEIGHT],
        half: 0.35,
        begins: 0,
    }];
    let mut next = 0;
    while next < paths.len() {
        let (half, begins) = (paths[next].half, paths[next].begins);
        let mut at = paths[next].points[0];
        let (mut speed, mut push) = (Vec3::Y * -60.0, Vec3::ZERO);
        while at.y - target.y > 10.0 {
            at += speed * BOLT_STEP;
            speed += push * BOLT_STEP;
            let near = 1.0 - (at.y - target.y) / BOLT_HEIGHT;
            let mut sideways = |off: f32, v: f32| {
                let stray = (unit(rng) - 0.5) * 333.0;
                let pull = if off.abs() > 1.0 && v * off > -10.0 {
                    near * 18.0 * v.abs().max(10.0) * unit(rng) * off.signum()
                } else {
                    0.0
                };
                stray - pull
            };
            push.x = sideways(at.x - target.x, speed.x);
            push.z = sideways(at.z - target.z, speed.z);
            paths[next].points.push(at);
            if half > 0.05 && unit(rng) < 8.0 * half * BOLT_STEP && paths.len() <= MAX_BRANCHES {
                let begins = begins + paths[next].points.len();
                paths.push(BoltPath {
                    points: vec![at],
                    half: half * 0.7,
                    begins,
                });
            }
        }
        paths[next].points.push(target);
        next += 1;
    }
    paths
}

#[derive(Resource, Default)]
pub struct Strikes {
    columns: Vec<Column>,
    rings: Vec<Ring>,
    bolts: Vec<Bolt>,
    /// Cars with a fresh HaVIK dart: where it hit, and how long ago.
    hits: Vec<(Vec3, Vec3, f32)>,
    rng: u32,
    arena: Option<Entity>,
    slots: Vec<(Handle<Mesh>, Entity)>,
}

/// A HaVIK dart hit a car.
pub fn havik(commands: &mut Commands, at: Vec3, out: Vec3) {
    commands.queue(move |world: &mut World| {
        if let Some(mut strikes) = world.get_resource_mut::<Strikes>() {
            let paths = trace_bolt(at, &mut strikes.rng);
            strikes.bolts.push(Bolt { paths, age: 0.0 });
            strikes.hits.push((at, out, 0.0));
        }
    });
}

impl Strikes {
    fn step(&mut self, sim: &SimSession, puffs: &mut ShotPuffs, dt: f32) {
        let beams = sim
            .projectiles
            .iter()
            .filter(|p| p.class == WeaponClass::OrbitalUplink);
        for p in beams {
            if !self.columns.iter().any(|c| c.shot == p.id) {
                self.columns.push(Column {
                    shot: p.id,
                    foot: p.position + p.velocity * p.remaining_life,
                    age: 0.0,
                    flames: 0.0,
                });
            }
        }
        let rng = &mut self.rng;
        let rings = &mut self.rings;
        self.columns.retain_mut(|c| {
            let before = c.age;
            let shot = sim.projectiles.iter().find(|p| p.id == c.shot);
            c.age = match shot {
                Some(p) => STRIKE_AT - p.remaining_life,
                None => (before + dt).max(STRIKE_AT),
            };
            for start in [2.0, 2.5, 3.0] {
                if before < start && c.age >= start {
                    rings.push(Ring {
                        foot: c.foot,
                        age: c.age - start,
                    });
                }
            }
            if (2.0..7.0).contains(&c.age) {
                c.flames += dt * 20.0;
                while c.flames >= 1.0 {
                    c.flames -= 1.0;
                    let (sin, cos) = (unit(rng) * TAU).sin_cos();
                    let out = 10.0 + 10.0 * unit(rng);
                    let way = Vec3::new(cos * out, unit(rng) * 10.0, sin * out);
                    puffs.add(PuffKind::Blaze, c.foot, way);
                }
            }
            c.age < COLUMN_SECONDS
        });
        self.rings.retain_mut(|r| {
            r.age += dt;
            r.shape().is_some()
        });
        self.bolts.retain_mut(|b| {
            b.age += dt;
            let shown = (b.age * BOLT_STEPS_PER_SECOND) as usize;
            shown <= b.paths[0].points.len()
        });
        // 0x101aff70: once, 65 sparks back the way the dart came.
        let rng = &mut self.rng;
        self.hits.retain_mut(|(at, out, age)| {
            *age += dt;
            if *age < DART_DELAY {
                return true;
            }
            for _ in 0..65 {
                let mut stray = |reach: f32| (unit(rng) * 2.0 - 1.0) * reach;
                let stray = Vec3::new(stray(5.0), stray(4.0), stray(5.0));
                let way = (*out + Vec3::Y * 0.3) * 6.0 + stray;
                puffs.add(PuffKind::Spark, *at, way);
            }
            false
        });
    }

    fn batches(&self, eye: Vec3) -> [Batch; 3] {
        let mut out: [Batch; 3] = std::array::from_fn(|_| Batch::default());
        for c in &self.columns {
            let points: Vec<Vec3> = (0..COLUMN_POINTS)
                .map(|i| c.foot + Vec3::Y * COLUMN_STEP * i as f32)
                .collect();
            strip(&mut out[0], &points, beam_width(c.age), c.age * 2.0, eye);
        }
        for r in &self.rings {
            let Some((up, radius, half, light)) = r.shape() else {
                continue;
            };
            let at = |i: usize, radius: f32| {
                let (sin, cos) = (i as f32 / RING_SEGMENTS as f32 * TAU).sin_cos();
                r.foot + Vec3::new(cos * radius, up, sin * radius)
            };
            let light = light.powf(2.2);
            for i in 0..RING_SEGMENTS {
                let (a, b) = (i as f32, i as f32 + 1.0);
                out[1].quad(
                    [
                        at(i, radius - half),
                        at(i, radius + half),
                        at(i + 1, radius + half),
                        at(i + 1, radius - half),
                    ],
                    [[0.0, a], [1.0, a], [1.0, b], [0.0, b]],
                    [[light, light, light, 1.0]; 4],
                );
            }
        }
        for b in &self.bolts {
            let shown = (b.age * BOLT_STEPS_PER_SECOND) as usize;
            for path in &b.paths {
                let count = shown.saturating_sub(path.begins).min(path.points.len());
                strip(&mut out[2], &path.points[..count], path.half, 0.0, eye);
            }
        }
        out
    }
}

/// A band that always turns its flat side to the camera, one picture per point.
fn strip(out: &mut Batch, points: &[Vec3], half: f32, slide: f32, eye: Vec3) {
    let edge = |i: usize| {
        let run = points[(i + 1).min(points.len() - 1)] - points[i.saturating_sub(1)];
        let side = run.cross(points[i] - eye).normalize_or(Vec3::X) * half;
        (points[i] - side, points[i] + side, i as f32 + slide)
    };
    for i in 1..points.len() {
        let (a, b) = (edge(i - 1), edge(i));
        out.quad(
            [a.0, b.0, b.1, a.1],
            [[a.2, 0.0], [b.2, 0.0], [b.2, 1.0], [a.2, 1.0]],
            [[1.0; 4]; 4],
        );
    }
}

/// Added light, for everything here.
pub fn material(picture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: picture,
        alpha_mode: AlphaMode::Add,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// Each triangle shows a third of the picture; these turn it from corner to corner
/// (0x101afdac).
pub fn skin_materials(
    picture: Option<Handle<Image>>,
    materials: &mut Assets<StandardMaterial>,
) -> [Handle<StandardMaterial>; 3] {
    [
        bevy::math::Affine2::IDENTITY,
        bevy::math::Affine2::from_cols(Vec2::new(-1.0, 1.0), Vec2::new(-1.0, 0.0), Vec2::X),
        bevy::math::Affine2::from_cols(Vec2::new(0.0, -1.0), Vec2::new(1.0, -1.0), Vec2::Y),
    ]
    .map(|uv_transform| {
        materials.add(StandardMaterial {
            uv_transform,
            ..material(picture.clone())
        })
    })
}

#[allow(clippy::too_many_arguments)]
pub fn strikes_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    mut state: ResMut<Strikes>,
    mut puffs: ResMut<ShotPuffs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Query<&mut Visibility>,
) {
    let (Some(sim), Some(vfx), Ok(cam)) = (sim, vfx, cam.single()) else {
        return;
    };
    if state.arena != Some(sim.arena_root) {
        *state = Strikes {
            arena: Some(sim.arena_root),
            rng: state.rng | 1,
            ..default()
        };
        for material in [&vfx.lars_mat, &vfx.lars_wave_mat, &vfx.lightning_mat] {
            let mut mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            );
            fill(&mut mesh, Batch::empty());
            let mesh = meshes.add(mesh);
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    NoFrustumCulling,
                    NotShadowCaster,
                    NotShadowReceiver,
                    ChildOf(sim.arena_root),
                ))
                .id();
            state.slots.push((mesh, entity));
        }
    }
    state.step(&sim.session, &mut puffs, time.delta_secs().min(0.1));
    let batches = state.batches(cam.translation());
    for (batch, (mesh, entity)) in batches.into_iter().zip(&state.slots) {
        let Ok(mut visible) = shown.get_mut(*entity) else {
            continue;
        };
        if batch.is_empty() {
            visible.set_if_neq(Visibility::Hidden);
        } else if let Some(mut mesh) = meshes.get_mut(mesh) {
            fill(&mut mesh, batch);
            visible.set_if_neq(Visibility::Inherited);
        }
    }
}

/// 0x101af830: the sparks jump to another corner of their triangle with every picture.
pub fn shock_skin_system(
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cars: Query<&SimVehicleVisual>,
    mut skins: Query<
        (
            &ChildOf,
            &mut Visibility,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        With<VehicleShockSkin>,
    >,
    mut turn: Local<(f32, usize, u32)>,
) {
    let (Some(sim), Some(vfx)) = (sim, vfx) else {
        return;
    };
    turn.0 += time.delta_secs();
    if turn.0 >= BOLT_STEP {
        turn.0 = 0.0;
        turn.1 = (turn.1 + 1 + usize::from(unit(&mut turn.2) < 0.5)) % 3;
    }
    let inside = matches!(sim.cam_mode, CameraMode::Interior | CameraMode::Hood)
        .then(|| sim.session.player_vehicle_index())
        .flatten();
    for (parent, mut visible, mut material) in &mut skins {
        let live = cars.get(parent.parent()).is_ok_and(|car| {
            let found = |v: &i82_sim::vehicle::VehicleState| v.id == car.vehicle_id;
            sim.session
                .vehicles
                .iter()
                .position(found)
                .is_some_and(|i| {
                    let left = sim.session.vehicles[i].threats.stall_timer;
                    let on = left > 0.0 && left <= DART_SECONDS - DART_DELAY;
                    on && !sim.session.vehicles[i].destroyed && inside != Some(i)
                })
        });
        if live {
            material.set_if_neq(MeshMaterial3d(vfx.havik_skin_mats[turn.1].clone()));
            visible.set_if_neq(Visibility::Inherited);
        } else {
            visible.set_if_neq(Visibility::Hidden);
        }
    }
}

/// A low wave that runs 85 m out (0x1018b7b6, height 0x1018ba18).
fn magma_scale(age: f32) -> Vec3 {
    let wide = 0.03 + 120.0 * age;
    Vec3::new(wide, wide * 0.08, wide)
}

#[derive(Component)]
pub struct MagmaRing {
    age: f32,
    drift: Vec3,
}

/// 0x101b5cd0 sends one out every 0.3 s; 0x1018b660 grows and fades it.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn magma_rings_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfs: Res<ActiveVfs>,
    cfg: Option<Res<I82RenderConfig>>,
    mut cache: ResMut<SbxVfxPrototypeCache>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut rings: Query<(Entity, &mut MagmaRing, &mut Transform)>,
    children: Query<&Children>,
    mut looks: Query<&mut MeshMaterial3d<StandardMaterial>>,
    mut sent: Local<HashMap<(u32, u64), u32>>,
    mut faded: Local<Option<[Handle<StandardMaterial>; MAGMA_FADES]>>,
) {
    let Some(sim) = sim else {
        return;
    };
    let dt = time.delta_secs();
    for (entity, mut ring, mut tf) in &mut rings {
        ring.age += dt;
        if ring.age >= MAGMA_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        tf.translation += ring.drift * dt;
        tf.scale = magma_scale(ring.age);
        let step = (ring.age / MAGMA_SECONDS * MAGMA_FADES as f32) as usize;
        for part in std::iter::once(entity).chain(children.iter_descendants(entity)) {
            let Ok(mut look) = looks.get_mut(part) else {
                continue;
            };
            let fades = faded.get_or_insert_with(|| {
                let picture = materials
                    .get(&look.0)
                    .and_then(|m| m.base_color_texture.clone());
                std::array::from_fn(|i| {
                    let left = 1.0 - (i as f32 + 0.5) / MAGMA_FADES as f32;
                    materials.add(StandardMaterial {
                        base_color: Color::WHITE.with_alpha(left * 0.8),
                        alpha_mode: AlphaMode::Blend,
                        ..material(picture.clone())
                    })
                })
            });
            look.set_if_neq(MeshMaterial3d(fades[step.min(MAGMA_FADES - 1)].clone()));
        }
    }
    let lit = cfg.is_some_and(|c| c.realism.dynamic_lights);
    sent.retain(|(car, dart), _| {
        let car = sim.session.vehicles.iter().find(|v| v.id == *car);
        car.is_some_and(|v| v.magma_darts().any(|(id, ..)| id == *dart))
    });
    for car in sim.session.vehicles.iter().filter(|v| !v.destroyed) {
        for (dart, age, at) in car.magma_darts() {
            let due = (age / MAGMA_EVERY) as u32;
            if sent.insert((car.id, dart), due) == Some(due) {
                continue;
            }
            let at = Transform::from_translation(at + Vec3::Y).with_scale(magma_scale(0.0));
            let ring = cache.spawn(
                &mut commands,
                Some(sim.arena_root),
                at,
                "a_magma.sbx",
                ModelLod::All,
                lit,
                vfs.provider.as_ref(),
                &mut meshes,
                &mut materials,
                &mut images,
            );
            if let Some(ring) = ring {
                commands.entity(ring).insert(MagmaRing {
                    age: 0.0,
                    drift: car.velocity * 0.8,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beam_widens_strikes_and_narrows() {
        let widths = [0.5, 1.5, 2.0, 5.9, 6.5, 7.5].map(beam_width);
        assert_eq!(widths, [0.5, 4.25, 8.0, 8.0, 4.25, 0.5]);
    }

    #[test]
    fn a_ring_falls_then_spreads_and_fades() {
        let at = |age| {
            Ring {
                foot: Vec3::ZERO,
                age,
            }
            .shape()
        };
        assert_eq!(at(0.0), Some((200.0, 20.0, 4.0, 1.0)));
        let (up, radius, half, light) = at(199.0 / 150.0 + 0.5).unwrap();
        assert_eq!(up, 1.0);
        assert!((radius - 57.5).abs() < 0.01 && (half - 6.0).abs() < 0.01);
        assert!((light - 0.5).abs() < 0.01);
        assert!(at(2.4).is_none());
    }

    #[test]
    fn bolts_end_on_the_target_and_branch_thinner() {
        let target = Vec3::new(40.0, 7.0, -3.0);
        for seed in 1..40 {
            let paths = trace_bolt(target, &mut { seed });
            assert!(paths.len() <= MAX_BRANCHES + 1);
            for path in &paths {
                assert_eq!(path.points.last(), Some(&target));
                assert!(path.points.len() < 130);
                let stray = path.points.iter().map(|p| (p.x - 40.0).hypot(p.z + 3.0));
                assert!(stray.fold(0.0, f32::max) < 60.0);
            }
        }
    }
}
