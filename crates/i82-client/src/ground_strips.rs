//! Oil and fire dropper trails. Retail draws both as one textured strip
//! (`0x101a9210` fire, `0x101b9ce0` oil); fire adds GrdFir flames on top.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use i82_sim::weapons::{Hazard, HazardKind};
use i82_sim::world::SimWorld;

use crate::{ActiveSim, FlyCamera, VfxAssets};

const HALF_WIDTH: f32 = 1.7;
const CLEARANCE: f32 = 0.09;
/// 16 rows make 15 cells before retail starts another strip (0x101a88fa).
const MAX_CELLS: usize = 15;
/// 0x10233764 / 0x10234554: the last five seconds fade out.
const FADE_SECONDS: f32 = 5.0;
pub const FADE_STEPS: usize = 16;
/// 0x10233780: new flames per second for each fire cell.
const FLAME_RATE: f32 = 3.5;
const FLAME_SECONDS: f32 = 1.0;
const FLAME_SIZE: Vec2 = Vec2::new(2.0, 1.5);

#[derive(Component)]
pub struct GroundStripVisual {
    first: u64,
    last: u64,
    fade: usize,
}

#[derive(Component)]
pub struct GroundFlame {
    base: Vec3,
    age: f32,
}

struct Strip<'a> {
    cells: Vec<&'a Hazard>,
}

impl Strip<'_> {
    fn first(&self) -> &Hazard {
        self.cells[0]
    }

    fn last(&self) -> &Hazard {
        self.cells[self.cells.len() - 1]
    }

    fn accepts(&self, h: &Hazard) -> bool {
        let last = self.last();
        if (last.owner_vehicle_id, last.kind, last.cosmetic)
            != (h.owner_vehicle_id, h.kind, h.cosmetic)
            || self.cells.len() >= MAX_CELLS
        {
            return false;
        }
        // Cells of a local strip share one clock. Peers send bare centers,
        // so those are joined by distance.
        if h.cosmetic {
            last.position.distance_squared(h.position) < 4.5 * 4.5
        } else {
            last.fire_strip == h.fire_strip && (last.remaining_life - h.remaining_life).abs() < 1e-3
        }
    }

    /// Row midpoints, one more than there are cells.
    fn rows(&self, heading: Vec3) -> Vec<Vec3> {
        let c: Vec<Vec3> = self.cells.iter().map(|h| h.position).collect();
        if c.len() == 1 {
            return vec![c[0] - heading * 0.95, c[0] + heading * 0.95];
        }
        let mut rows: Vec<Vec3> = c.windows(2).map(|w| (w[0] + w[1]) * 0.5).collect();
        rows.insert(0, c[0] * 2.0 - rows[0]);
        rows.push(c[c.len() - 1] * 2.0 - rows[rows.len() - 1]);
        rows
    }
}

fn strips(hazards: &[Hazard]) -> Vec<Strip<'_>> {
    let mut out: Vec<Strip> = Vec::new();
    for h in hazards
        .iter()
        .filter(|h| matches!(h.kind, HazardKind::OilSlick | HazardKind::FirePatch))
    {
        match out.iter_mut().rev().find(|s| s.accepts(h)) {
            Some(s) => s.cells.push(h),
            None => out.push(Strip { cells: vec![h] }),
        }
    }
    out
}

/// Left and right ground points of every row.
fn edges(world: &SimWorld, rows: &[Vec3]) -> Vec<[Vec3; 2]> {
    (0..rows.len())
        .map(|i| {
            let along = rows[(i + 1).min(rows.len() - 1)] - rows[i.saturating_sub(1)];
            let side = Vec3::Y.cross(along).normalize_or(Vec3::X) * HALF_WIDTH;
            [rows[i] + side, rows[i] - side]
                .map(|p| p.with_y(world.sample_ground(p).height + CLEARANCE))
        })
        .collect()
}

/// `tile + 4 * turn` for one cell (0x101a83f5, 0x101a910d). Tiles 0 and 3
/// are the rounded ends of tfx_oil.tga, 1 and 2 the middles.
fn cell_code(id: u64, first: bool, last: bool) -> usize {
    let r = (id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as usize;
    match (first, last) {
        (true, _) => [8, 12, 3, 7][r & 3],
        (_, true) => [11, 15, 0, 4][r & 3],
        _ => 1 + ((r >> 2) & 1) + 4 * (r & 3),
    }
}

/// UVs for start-left, end-left, end-right, start-right (0x101a99c3..0x101a9e9b).
fn cell_uvs(code: usize) -> [[f32; 2]; 4] {
    let (u0, v0) = ((code & 1) as f32 * 0.5, ((code >> 1) & 1) as f32 * 0.5);
    let turn = code >> 2;
    let (left, right) = if turn & 1 == 0 {
        (0.0, 0.5)
    } else {
        (0.5, 0.0)
    };
    let (start, end) = if turn & 2 == 0 {
        (0.5, 0.0)
    } else {
        (0.0, 0.5)
    };
    [(left, start), (left, end), (right, end), (right, start)].map(|(u, v)| {
        // Half a pixel in, or the next tile's clear edge shows as a crack between two cells.
        let inside = |at: f32| 0.25 + (at - 0.25) * 31.0 / 32.0;
        [u0 + inside(u), v0 + inside(v)]
    })
}

fn strip_mesh(strip: &Strip, edges: &[[Vec3; 2]]) -> Mesh {
    let n = strip.cells.len();
    let (mut pos, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new());
    for (i, h) in strip.cells.iter().enumerate() {
        let base = pos.len() as u32;
        let ([l0, r0], [l1, r1]) = (edges[i], edges[i + 1]);
        pos.extend([l0, l1, r1, r0].map(|p| p.to_array()));
        uv.extend(cell_uvs(cell_code(h.id, i == 0, i + 1 == n)));
        idx.extend([0, 1, 2, 0, 2, 3].map(|k| base + k));
    }
    let normals = vec![[0.0, 1.0, 0.0]; pos.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
    .with_inserted_indices(Indices::U32(idx))
}

fn fade_step(life: f32) -> usize {
    let alpha = (life / FADE_SECONDS).clamp(0.0, 1.0);
    ((alpha * FADE_STEPS as f32).ceil() as usize).clamp(1, FADE_STEPS) - 1
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync_ground_strips_system(
    mut commands: Commands,
    time: Res<Time>,
    active_sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut strip_q: Query<(
        Entity,
        &mut GroundStripVisual,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut flame_q: Query<
        (
            Entity,
            &mut GroundFlame,
            &mut Transform,
            &mut MeshMaterial3d<StandardMaterial>,
        ),
        (Without<GroundStripVisual>, Without<FlyCamera>),
    >,
    cam_q: Query<&GlobalTransform, With<FlyCamera>>,
    mut rng: Local<u32>,
) {
    let (Some(sim_res), Some(vfx)) = (active_sim, vfx) else {
        return;
    };
    let sim = &sim_res.session;
    let dt = time.delta_secs().min(0.1);
    let cam_rot = cam_q
        .iter()
        .next()
        .map_or(Quat::IDENTITY, |g| g.to_scale_rotation_translation().1);
    let flame_pose = |base: Vec3| {
        Transform::from_translation(base + cam_rot * Vec3::Y * (FLAME_SIZE.y * 0.5))
            .with_rotation(cam_rot)
            .with_scale(FLAME_SIZE.extend(1.0))
    };
    for (entity, mut flame, mut tf, mut mat) in &mut flame_q {
        flame.age += dt;
        if flame.age >= FLAME_SECONDS {
            commands.entity(entity).despawn();
            continue;
        }
        *tf = flame_pose(flame.base);
        let frame = &vfx.grdfir_mats[((flame.age / FLAME_SECONDS * 16.0) as usize).min(15)];
        if mat.0 != *frame {
            mat.0 = frame.clone();
        }
    }

    let mut random = || {
        *rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*rng >> 16) as f32 / 65535.0
    };
    let live = strips(&sim.hazards);
    let mut drawn = vec![false; live.len()];
    for (entity, mut visual, mut mat) in &mut strip_q {
        let slot = live
            .iter()
            .position(|s| (s.first().id, s.last().id) == (visual.first, visual.last));
        let Some(slot) = slot else {
            commands.entity(entity).despawn();
            continue;
        };
        drawn[slot] = true;
        let fade = fade_step(live[slot].first().remaining_life);
        if visual.fade != fade {
            visual.fade = fade;
            mat.0 = vfx.oil_strip_mats[fade].clone();
        }
    }
    for (strip, drawn) in live.iter().zip(drawn) {
        let first = strip.first();
        let burning = first.kind == HazardKind::FirePatch;
        if drawn && !burning {
            continue;
        }
        let heading = sim
            .vehicles
            .iter()
            .find(|v| v.id == first.owner_vehicle_id)
            .map_or(Vec3::Z, |v| v.forward().with_y(0.0).normalize_or(Vec3::Z));
        let edges = edges(&sim.world, &strip.rows(heading));
        if !drawn {
            let fade = fade_step(first.remaining_life);
            commands.spawn((
                GroundStripVisual {
                    first: first.id,
                    last: strip.last().id,
                    fade,
                },
                Mesh3d(meshes.add(strip_mesh(strip, &edges))),
                MeshMaterial3d(vfx.oil_strip_mats[fade].clone()),
                Transform::IDENTITY,
                NotShadowCaster,
                ChildOf(sim_res.arena_root),
            ));
        }
        if !burning {
            continue;
        }
        let rate = FLAME_RATE * (first.remaining_life / FADE_SECONDS).clamp(0.0, 1.0);
        for pair in edges.windows(2) {
            if rate * dt < random() {
                continue;
            }
            // 0x101aa085..0x101aa479: inner 60% of the cell.
            let (along, across) = (random(), 0.2 + 0.6 * random());
            let left = pair[0][0].lerp(pair[1][0], along);
            let right = pair[0][1].lerp(pair[1][1], along);
            let base = left.lerp(right, across);
            commands.spawn((
                GroundFlame { base, age: 0.0 },
                Mesh3d(vfx.billboard_mesh.clone()),
                MeshMaterial3d(vfx.grdfir_mats[0].clone()),
                flame_pose(base),
                NotShadowCaster,
                ChildOf(sim_res.arena_root),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(id: u64, z: f32, life: f32) -> Hazard {
        Hazard {
            fire_strip: None,
            mine_sensor_is_driver: false,
            source_driver: None,
            id,
            owner_vehicle_id: 1,
            kind: HazardKind::OilSlick,
            position: Vec3::new(0.0, 0.0, z),
            radius: 1.5,
            damage: 0.0,
            remaining_life: life,
            arm_delay: 0.0,
            cosmetic: false,
        }
    }

    #[test]
    fn cells_on_one_clock_make_one_strip() {
        let hazards = [
            cell(1, 0.0, 12.0),
            cell(2, 2.0, 12.0),
            cell(3, 4.0, 12.0),
            cell(4, 6.0, 15.0),
        ];
        let live = strips(&hazards);
        let sizes: Vec<_> = live.iter().map(|s| s.cells.len()).collect();
        assert_eq!(sizes, [3, 1]);
        let rows: Vec<_> = live[0].rows(Vec3::Z).iter().map(|r| r.z).collect();
        assert_eq!(rows, [-1.0, 1.0, 3.0, 5.0]);
    }

    #[test]
    fn rounded_ends_point_outwards() {
        // Tile 0 has its tip at v = 0, tile 3 at v = 1.
        let tip = |code: usize| if code & 3 == 0 { 0.0 } else { 1.0 };
        for id in 0..32 {
            let code = cell_code(id, true, false);
            let uv = cell_uvs(code);
            assert_eq!([uv[0][1].round(), uv[3][1].round()], [tip(code); 2]);
            let code = cell_code(id, false, true);
            let uv = cell_uvs(code);
            assert_eq!([uv[1][1].round(), uv[2][1].round()], [tip(code); 2]);
            assert!(matches!(cell_code(id, false, false) & 3, 1 | 2));
        }
    }

    #[test]
    fn strip_fades_over_its_last_five_seconds() {
        assert_eq!(fade_step(15.0), FADE_STEPS - 1);
        assert_eq!(fade_step(5.0), FADE_STEPS - 1);
        assert_eq!(fade_step(2.5), FADE_STEPS / 2 - 1);
        assert_eq!(fade_step(0.0), 0);
    }
}
