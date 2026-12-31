//! Opt-in outdoor layers for the desktop: a physically based sky with matching light, finer
//! ground, and ground cover. All of it is generated at map load from the original level files.

mod air;
mod clouds;
pub(crate) mod plants;
mod shelter;
pub mod sky;
mod skyline;
pub(crate) mod surface;

use bevy::asset::embedded_asset;
use bevy::prelude::*;
use bevy::tasks::ComputeTaskPool;
use i82_formats::ascii::MsaLevel;
use i82_vfs::VfsProvider;

use crate::I82RenderConfig;

pub(crate) use shelter::Shelters;
pub use sky::{ArenaSky, Mood, SkyMaterial};

/// Why none of the outdoor layers can run with these settings.
pub(crate) fn unsupported(cfg: &I82RenderConfig) -> Option<&'static str> {
    if cfg!(target_arch = "wasm32") {
        Some("it needs the desktop build")
    } else if cfg.hardware_raytracing {
        Some("hardware ray tracing has its own sky, lights and materials")
    } else if !cfg.enhanced_lighting {
        Some("it needs Enhanced lighting")
    } else {
        None
    }
}

/// The arena's sky, or `None` with the reason in the log when the layer cannot run here.
pub(crate) fn sky_for_arena(
    cfg: &I82RenderConfig,
    level: &str,
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    soil: Option<Vec3>,
) -> Option<ArenaSky> {
    if !cfg.realism.real_sky {
        return None;
    }
    let off = |why: &str| warn!("Realistic Sky is off on {level}: {why}. Using the 1999 sky.");
    if let Some(why) = unsupported(cfg) {
        off(why);
        return None;
    }
    let soil = soil?;
    let sky = ArenaSky::new(msa, vfs, soil);
    if sky.is_none() {
        off("the level's sky texture is missing or unreadable");
    }
    sky
}

/// The sky material waiting to be put on the dome of the arena being spawned.
#[derive(Component)]
pub(crate) struct PendingSky(pub SkyMaterial);

pub struct OutdoorPlugin;

impl Plugin for OutdoorPlugin {
    fn build(&self, app: &mut App) {
        // The browser cannot run these shaders, and [`unsupported`] keeps the layers off there.
        if cfg!(target_arch = "wasm32") {
            return;
        }
        embedded_asset!(app, "sky.wesl");
        embedded_asset!(app, "cover.wesl");
        embedded_asset!(app, "ground.wesl");
        embedded_asset!(app, "ground_prepass.wesl");
        app.add_plugins((
            MaterialPlugin::<SkyMaterial>::default(),
            MaterialPlugin::<surface::GroundMaterial>::default(),
            MaterialPlugin::<plants::CoverMaterial>::default(),
        ))
        .add_systems(
            PostUpdate,
            (
                attach_sky,
                surface::swap_ground,
                plants::grow_cover,
                shelter::adapt,
            ),
        );
    }
}

fn attach_sky(
    mut commands: Commands,
    pending: Query<(Entity, &PendingSky)>,
    mut materials: ResMut<Assets<SkyMaterial>>,
) {
    for (entity, sky) in &pending {
        commands
            .entity(entity)
            .remove::<PendingSky>()
            .insert(MeshMaterial3d(materials.add(sky.0.clone())));
    }
}

pub(crate) fn lum(c: Vec3) -> f32 {
    c.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

pub(crate) fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Three repeatable random numbers in `[0, 1)` for a grid cell.
pub(crate) fn hash3(c: IVec3, seed: u32) -> Vec3 {
    let mut v = [
        (c.x as u32).wrapping_add(seed.wrapping_mul(0x9e37_79b9)),
        c.y as u32,
        c.z as u32,
    ]
    .map(|v| v.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    // pcg3d, from Jarzynski and Olano, "Hash Functions for GPU Rendering" (2020).
    for round in 0..2 {
        v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
        v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
        v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
        if round == 0 {
            v = v.map(|v| v ^ (v >> 16));
        }
    }
    Vec3::from_array(v.map(|v| (v >> 8) as f32 / 16_777_216.0))
}

/// Fill `out` one row of `width` items at a time on every core.
pub(crate) fn par_rows<T: Send>(out: &mut [T], width: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    let pool = ComputeTaskPool::get_or_init(Default::default);
    let rows = out.len() / width;
    // Small batches even out rows that take very different amounts of work.
    let batch = rows.div_ceil(pool.thread_num() * 8).max(1);
    pool.scope(|scope| {
        for (i, chunk) in out.chunks_mut(width * batch).enumerate() {
            let f = &f;
            scope.spawn(async move {
                for (j, row) in chunk.chunks_mut(width).enumerate() {
                    f(i * batch + j, row);
                }
            });
        }
    });
}
