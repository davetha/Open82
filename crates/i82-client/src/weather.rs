//! Rain and snow: a fixed number of drops in a box around what the camera sees up to 15 m ahead.
//! A drop that leaves the box comes back on the other side (0x1018e050, 0x101952f5).

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use i82_formats::ascii::WeatherKind;
use i82_render::sky::UndergroundLightingConfig;

use crate::puffs::{Batch, fill, unit};
use crate::{ActiveSim, FlyCamera, VfxAssets};

const DEPTH: f32 = 15.0;

pub fn is_rain(weather: WeatherKind) -> bool {
    matches!(weather, WeatherKind::Raining | WeatherKind::Thunderstorm)
}

/// 0x100c9806..0x100c98d3
fn drop_count(weather: WeatherKind, detail: f32) -> usize {
    let (base, more) = match weather {
        WeatherKind::Raining => (100.0, 300.0),
        WeatherKind::Thunderstorm => (150.0, 650.0),
        WeatherKind::Snowing => (150.0, 350.0),
        _ => return 0,
    };
    (base + more * detail.clamp(0.0, 1.0)) as usize
}

struct Drop {
    pos: Vec3,
    speed: f32,
    phase: f32,
}

#[derive(Resource, Default)]
pub struct Weather {
    arena: Option<Entity>,
    drops: Vec<Drop>,
    shown: Option<(Handle<Mesh>, Entity)>,
    rng: u32,
}

/// The box around the eye and the far corners of its view.
fn view_box(eye: &GlobalTransform, lens: &Projection) -> (Vec3, Vec3) {
    let (tall, wide) = match lens {
        Projection::Perspective(p) => ((p.fov * 0.5).tan(), (p.fov * 0.5).tan() * p.aspect_ratio),
        _ => (1.0, 1.0),
    };
    let (mut low, mut high) = (eye.translation(), eye.translation());
    for (x, y) in [(-wide, -tall), (wide, -tall), (-wide, tall), (wide, tall)] {
        let corner = eye.transform_point(Vec3::new(x, y, -1.0) * DEPTH);
        low = low.min(corner);
        high = high.max(corner);
    }
    // 0x1018e2a2: every side is 30 m long, out from its end at the eye.
    let ahead = eye.forward();
    for axis in 0..3 {
        if ahead[axis] >= 0.0 {
            high[axis] = low[axis] + 2.0 * DEPTH;
        } else {
            low[axis] = high[axis] - 2.0 * DEPTH;
        }
    }
    (low, high)
}

fn wrap(pos: Vec3, low: Vec3, high: Vec3) -> Vec3 {
    let size = (high - low).max(Vec3::splat(0.01));
    low + (pos - low).rem_euclid(size)
}

/// Nothing falls from the sky down in the mines and sewers, nor under a wide roof.
pub fn out_of_the_rain(
    world: &i82_sim::world::SimWorld,
    underground: Option<&UndergroundLightingConfig>,
    eye: Vec3,
) -> bool {
    underground.is_some_and(|u| u.altitude_blend(eye.y) > 0.5) || crate::roof_over(world, eye) > 0.9
}

pub fn weather_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    underground: Option<Res<UndergroundLightingConfig>>,
    cam: Query<(&GlobalTransform, &Projection), With<FlyCamera>>,
    mut state: ResMut<Weather>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let (Some(sim), Some(vfx), Ok((eye, lens))) = (sim, vfx, cam.single()) else {
        return;
    };
    let state = &mut *state;
    if state.arena != Some(sim.arena_root) {
        *state = Weather {
            arena: Some(sim.arena_root),
            rng: 0x1982_0c31,
            ..default()
        };
    }
    let world = &sim.session.world;
    let buried = out_of_the_rain(world, underground.as_deref(), eye.translation());
    let count = match buried {
        true => 0,
        false => drop_count(world.weather, world.particle_detail),
    };
    if count == 0 {
        if let Some((_, entity)) = state.shown.take() {
            commands.entity(entity).try_despawn();
        }
        return;
    }
    let snow = !is_rain(world.weather);
    let (low, high) = view_box(eye, lens);
    state.drops.truncate(count);
    while state.drops.len() < count {
        let rng = &mut state.rng;
        let at = Vec3::new(unit(rng), unit(rng), unit(rng));
        // 0x1018ec63, 0x1018ee5f
        let speed = if snow {
            2.0 + 3.0 * unit(rng)
        } else {
            30.0 + 5.0 * unit(rng)
        };
        state.drops.push(Drop {
            pos: low + at * (high - low),
            speed,
            phase: unit(rng) * std::f32::consts::TAU,
        });
    }
    let (dt, now) = (time.delta_secs().min(0.1), time.elapsed_secs_wrapped());
    let (from, right, up) = (eye.translation(), eye.right() * 0.25, eye.up() * 0.25);
    let mut batch = Batch::default();
    for d in &mut state.drops {
        let mut vel = Vec3::Y * -d.speed;
        if snow {
            let (x, z) = (now + d.phase).sin_cos();
            vel += Vec3::new(x, 0.0, z) * 0.75;
        }
        d.pos = wrap(d.pos + vel * dt, low, high);
        // The picture of a rain drop lies on its side.
        let (x, y, uv) = if snow {
            let upright = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
            (right, up, upright)
        } else {
            // A streak 0.05 m wide and 4 m long.
            let side = Vec3::Y.cross(d.pos - from).normalize_or(Vec3::X);
            let lying = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
            (side * 0.025, Vec3::Y * 2.0, lying)
        };
        batch.quad(
            [d.pos - x - y, d.pos + x - y, d.pos + x + y, d.pos - x + y],
            uv,
            [[1.0; 4]; 4],
        );
    }
    if let Some((mesh, _)) = &state.shown {
        if let Some(mut mesh) = meshes.get_mut(mesh) {
            fill(&mut mesh, batch);
        }
        return;
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    fill(&mut mesh, batch);
    let mesh = meshes.add(mesh);
    let material = if snow { &vfx.snow_mat } else { &vfx.rain_mat };
    let entity = commands
        .spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::IDENTITY,
            NoFrustumCulling,
            NotShadowCaster,
            NotShadowReceiver,
            ChildOf(sim.arena_root),
        ))
        .id();
    state.shown = Some((mesh, entity));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_original_number_of_drops() {
        assert_eq!(drop_count(WeatherKind::Raining, 1.0), 400);
        assert_eq!(drop_count(WeatherKind::Thunderstorm, 1.0), 800);
        assert_eq!(drop_count(WeatherKind::Snowing, 0.0), 150);
        assert_eq!(drop_count(WeatherKind::Bugs, 1.0), 0);
    }

    #[test]
    fn a_drop_comes_back_on_the_other_side() {
        let (low, high) = (Vec3::splat(10.0), Vec3::splat(20.0));
        let at = wrap(Vec3::new(9.0, 21.0, 15.0), low, high);
        assert!(at.abs_diff_eq(Vec3::new(19.0, 11.0, 15.0), 1e-4));
    }
}
