//! Smoke, glow and paint left behind by shots. The original makes each trail from single
//! camera-facing puffs (`0x1018eaf0`, one case per kind); only the rocket has a ribbon
//! (`0x101987a0`). All puffs of a kind share one mesh, so a full screen costs few draws.

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use i82_sim::weapons::WeaponClass;
use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};

use crate::{ActiveSim, FlyCamera, VfxAssets};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PuffKind {
    /// Type 0x0d, `pfx_flame.tga`.
    Missile,
    /// Type 0x07, `pfx_smk2.tga`.
    Shell,
    /// Types 0x24..0x26, `tfx_chip/havk/mgma.bmp`.
    Chip,
    Havik,
    Magma,
    /// Type 0x1b, `pfxpaint.tga`.
    Paint,
    /// Type 0x17, `a_chaf1.tga`.
    Chaff,
}

const KINDS: usize = 7;
/// Mesh slot of the rocket ribbon, after one slot per puff kind.
const RIBBON: usize = KINDS;
const MAX_PUFFS: usize = 6000;
/// 0x10198a68..0x10198c5b.
const RIBBON_SECONDS: f32 = 1.0;
const RIBBON_V: f32 = 0.125;
const RIBBON_U_PER_METRE: f32 = 0.2;
const RIBBON_STEP: f32 = 0.5;

fn trail_of(class: WeaponClass) -> Option<(PuffKind, f32)> {
    Some(match class {
        WeaponClass::IrMissile | WeaponClass::RadarMissile | WeaponClass::BouncingMissile => {
            (PuffKind::Missile, 0.5)
        }
        WeaponClass::Mortar => (PuffKind::Shell, 1.0),
        WeaponClass::KarpoonChip => (PuffKind::Chip, 0.5),
        WeaponClass::KarpoonHavik => (PuffKind::Havik, 0.5),
        WeaponClass::KarpoonMagma => (PuffKind::Magma, 0.5),
        _ => return None,
    })
}

#[derive(Clone, Debug)]
struct Puff {
    kind: PuffKind,
    pos: Vec3,
    vel: Vec3,
    accel: Vec3,
    age: f32,
    life: f32,
    turn: f32,
    spin: f32,
}

impl Puff {
    fn new(kind: PuffKind, pos: Vec3, vel: Vec3, rng: &mut u32) -> Self {
        let r = unit(rng);
        let life = match kind {
            PuffKind::Missile => 1.0 + 0.3 * r,
            PuffKind::Shell => 3.0 + 2.0 * r,
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => 1.0 + 2.0 * r,
            PuffKind::Paint => 3.0 + 4.0 * r,
            PuffKind::Chaff => 5.0,
        };
        let (vel, accel) = match kind {
            PuffKind::Paint => {
                let vel = vel + Vec3::Y * (4.0 / life);
                (vel, -vel / life)
            }
            PuffKind::Chaff => (vel, -vel),
            _ => (vel, Vec3::ZERO),
        };
        let spins = kind != PuffKind::Missile;
        Self {
            kind,
            pos,
            vel,
            accel,
            age: 0.0,
            life,
            turn: if spins { unit(rng) * TAU } else { 0.0 },
            spin: if spins { unit(rng) * 4.0 - 2.0 } else { 0.0 },
        }
    }

    fn step(&mut self, dt: f32) -> bool {
        self.age += dt;
        self.pos += self.vel * dt;
        let next = self.vel + self.accel * dt;
        // The brake only stops a puff, it never throws it back.
        self.vel = if next.dot(self.vel) > 0.0 {
            next
        } else {
            Vec3::ZERO
        };
        if self.kind == PuffKind::Chaff {
            self.pos.y -= 0.25 * ((self.age * self.age) - (self.age - dt).powi(2));
        }
        self.turn += self.spin * dt;
        self.age < self.life
    }

    /// Full width in metres.
    fn size(&self) -> f32 {
        let (t, k) = (self.age, self.age / self.life);
        match self.kind {
            PuffKind::Missile => 0.4 + 1.2 * t,
            PuffKind::Shell => 1.25 + 0.75 * t,
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => 1.5 * (PI * k).sin().max(0.0),
            PuffKind::Paint => 0.5 + 7.5 * (k - 0.5 * k * k),
            PuffKind::Chaff => 0.5 + 1.1 * t,
        }
    }

    /// 0x101958ce: fade in over the first part, then fade with the remaining life.
    fn alpha(&self) -> f32 {
        let (fade_in, fade_out) = match self.kind {
            PuffKind::Missile => (0.2, 1.0),
            PuffKind::Shell => (0.5, 1.0),
            PuffKind::Chip | PuffKind::Havik | PuffKind::Magma => (0.2, 0.2),
            PuffKind::Paint => (0.0, 1.0),
            PuffKind::Chaff => (0.0, 0.25),
        };
        let k = self.age / self.life;
        if k < fade_in {
            k / fade_in
        } else {
            ((1.0 - k) / fade_out).clamp(0.0, 1.0)
        }
    }
}

fn unit(rng: &mut u32) -> f32 {
    *rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    ((*rng >> 16) as f32) / 65_536.0
}

#[derive(Default)]
struct Ribbon {
    points: VecDeque<(Vec3, f32, f32)>,
    live: bool,
}

impl Ribbon {
    fn extend(&mut self, to: Vec3) {
        let u = match self.points.back() {
            Some(&(last, _, _)) if last.distance_squared(to) < RIBBON_STEP * RIBBON_STEP => return,
            Some(&(last, _, u)) => u + last.distance(to) * RIBBON_U_PER_METRE,
            None => 0.0,
        };
        self.points.push_back((to, 0.0, u));
    }

    fn step(&mut self, dt: f32) -> bool {
        for p in &mut self.points {
            p.1 += dt;
        }
        while self.points.front().is_some_and(|p| p.1 >= RIBBON_SECONDS) {
            self.points.pop_front();
        }
        self.live || self.points.len() > 1
    }
}

fn ribbon_alpha(t: f32) -> f32 {
    if t < 0.05 {
        t * 20.0
    } else if t > 0.5 {
        1.0 - (t - 0.5) * 2.0
    } else {
        1.0
    }
}

#[derive(Default)]
struct Batch {
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    color: Vec<[f32; 4]>,
    index: Vec<u32>,
}

impl Batch {
    fn quad(&mut self, corners: [Vec3; 4], uv: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        let base = self.pos.len() as u32;
        self.pos.extend(corners.map(|c| c.to_array()));
        self.uv.extend(uv);
        self.color.extend(colors);
        self.index.extend([0, 1, 2, 0, 2, 3].map(|i: u32| base + i));
    }
}

#[derive(Resource)]
pub struct ShotPuffs {
    puffs: Vec<Puff>,
    ribbons: HashMap<u64, Ribbon>,
    /// Where each shot last dropped a puff.
    last: HashMap<u64, Vec3>,
    burst_chaff: HashMap<usize, f32>,
    rng: u32,
    arena: Option<Entity>,
    slots: Vec<(Handle<Mesh>, Entity)>,
}

impl Default for ShotPuffs {
    fn default() -> Self {
        Self {
            puffs: Vec::new(),
            ribbons: HashMap::new(),
            last: HashMap::new(),
            burst_chaff: HashMap::new(),
            rng: 0x1982_0d07,
            arena: None,
            slots: Vec::new(),
        }
    }
}

impl ShotPuffs {
    fn add(&mut self, kind: PuffKind, pos: Vec3, vel: Vec3) {
        if self.puffs.len() < MAX_PUFFS {
            let puff = Puff::new(kind, pos, vel, &mut self.rng);
            self.puffs.push(puff);
        }
    }

    /// One puff every `step` metres, however far the shot went since the last frame.
    fn lay(&mut self, id: u64, kind: PuffKind, step: f32, to: Vec3) {
        let mut at = *self.last.entry(id).or_insert(to);
        let way = to - at;
        let count = (way.length() / step) as usize;
        let hop = way.normalize_or_zero() * step;
        for _ in 0..count.min(400) {
            at += hop;
            self.add(kind, at, Vec3::ZERO);
        }
        self.last.insert(id, at);
    }

    fn feed(&mut self, sim: &i82_sim::SimSession) {
        for p in &sim.projectiles {
            if p.class == WeaponClass::DropperPaint {
                if self.last.insert(p.id, p.position).is_none() {
                    self.add(PuffKind::Paint, p.position, p.velocity);
                }
            } else if p.class == WeaponClass::Rocket {
                self.ribbons.entry(p.id).or_default().extend(p.position);
            } else if let Some((kind, step)) = trail_of(p.class) {
                self.lay(p.id, kind, step, p.position);
            }
        }
        let alive = |id: &u64| sim.projectiles.iter().any(|p| p.id == *id);
        self.last.retain(|id, _| alive(id));
        for (id, r) in &mut self.ribbons {
            r.live = alive(id);
        }
        // 0x101a2370: the canister bursts once, when it starts to fall.
        for (slot, d) in sim.decoys.iter().enumerate().filter(|(_, d)| !d.is_flare) {
            let fresh = self.burst_chaff.get(&slot).is_none_or(|ttl| d.ttl > *ttl);
            if d.velocity.y >= 0.0 || !fresh {
                continue;
            }
            self.burst_chaff.insert(slot, d.ttl);
            for _ in 0..59 {
                let (way, speed) = (unit(&mut self.rng) * TAU, unit(&mut self.rng) * 4.2);
                let up = unit(&mut self.rng) * 2.0;
                let vel = Vec3::new(way.cos() * speed, up, way.sin() * speed);
                self.add(PuffKind::Chaff, d.position, vel);
            }
        }
        self.burst_chaff.retain(|slot, ttl| {
            let same = sim
                .decoys
                .get(*slot)
                .filter(|d| !d.is_flare && d.ttl <= *ttl);
            same.inspect(|d| *ttl = d.ttl).is_some()
        });
    }

    fn step(&mut self, dt: f32) {
        self.puffs.retain_mut(|p| p.step(dt));
        self.ribbons.retain(|_, r| r.step(dt));
    }

    fn batches(&self, eye: Vec3, right: Vec3, up: Vec3) -> [Batch; KINDS + 1] {
        let mut out: [Batch; KINDS + 1] = std::array::from_fn(|_| Batch::default());
        for p in &self.puffs {
            let half = p.size() * 0.5;
            let (s, c) = p.turn.sin_cos();
            let (x, y) = ((right * c + up * s) * half, (up * c - right * s) * half);
            let shade = if p.kind == PuffKind::Shell { 0.74 } else { 1.0 };
            out[p.kind as usize].quad(
                [p.pos - x - y, p.pos + x - y, p.pos + x + y, p.pos - x + y],
                [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
                [[shade, shade, shade, p.alpha()]; 4],
            );
        }
        for r in self.ribbons.values() {
            let pts = &r.points;
            let edge = |i: usize| {
                let (at, t, u) = pts[i];
                let run = pts[(i + 1).min(pts.len() - 1)].0 - pts[i.saturating_sub(1)].0;
                let side = run.cross(at - eye).normalize_or(Vec3::Y) * (0.2 + 0.25 * t);
                (at - side, at + side, u, ribbon_alpha(t))
            };
            for i in 1..pts.len() {
                let (a, b) = (edge(i - 1), edge(i));
                let (ca, cb) = ([1.0, 1.0, 1.0, a.3], [1.0, 1.0, 1.0, b.3]);
                out[RIBBON].quad(
                    [a.0, b.0, b.1, a.1],
                    [[a.2, RIBBON_V], [b.2, RIBBON_V], [b.2, 0.0], [a.2, 0.0]],
                    [ca, cb, cb, ca],
                );
            }
        }
        out
    }
}

pub fn shot_puffs_system(
    mut commands: Commands,
    time: Res<Time>,
    sim: Option<Res<ActiveSim>>,
    vfx: Option<Res<VfxAssets>>,
    cam: Query<&GlobalTransform, With<FlyCamera>>,
    mut state: ResMut<ShotPuffs>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Query<&mut Visibility>,
) {
    let (Some(sim), Some(vfx)) = (sim, vfx) else {
        return;
    };
    if state.arena != Some(sim.arena_root) {
        *state = ShotPuffs {
            arena: Some(sim.arena_root),
            ..default()
        };
        for material in vfx.puff_mats.iter().cloned() {
            let mut mesh = Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            );
            // One empty triangle, because Bevy warns about meshes without any.
            fill(
                &mut mesh,
                Batch {
                    pos: vec![[0.0; 3]; 3],
                    uv: vec![[0.0; 2]; 3],
                    color: vec![[0.0; 4]; 3],
                    index: vec![0, 0, 0],
                },
            );
            let mesh = meshes.add(mesh);
            let entity = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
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
    let Ok(cam) = cam.single() else {
        return;
    };
    state.step(time.delta_secs().min(0.1));
    state.feed(&sim.session);
    let batches = state.batches(cam.translation(), cam.right().into(), cam.up().into());
    for (batch, (mesh, entity)) in batches.into_iter().zip(&state.slots) {
        let Ok(mut visible) = shown.get_mut(*entity) else {
            continue;
        };
        if batch.index.is_empty() {
            visible.set_if_neq(Visibility::Hidden);
        } else if let Some(mut mesh) = meshes.get_mut(mesh) {
            fill(&mut mesh, batch);
            visible.set_if_neq(Visibility::Inherited);
        }
    }
}

fn fill(mesh: &mut Mesh, batch: Batch) {
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0f32, 1.0, 0.0]; batch.pos.len()],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, batch.pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, batch.uv);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, batch.color);
    mesh.insert_indices(Indices::U32(batch.index));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fast_missile_leaves_an_even_row_of_puffs() {
        let mut s = ShotPuffs::default();
        s.lay(1, PuffKind::Missile, 0.5, Vec3::ZERO);
        s.lay(1, PuffKind::Missile, 0.5, Vec3::X * 2.6);
        s.lay(1, PuffKind::Missile, 0.5, Vec3::X * 3.1);
        let xs: Vec<f32> = s.puffs.iter().map(|p| p.pos.x).collect();
        assert_eq!(xs, [0.5, 1.0, 1.5, 2.0, 2.5, 3.0]);
    }

    #[test]
    fn puffs_grow_fade_and_end() {
        let mut rng = 7;
        let mut p = Puff::new(PuffKind::Missile, Vec3::ZERO, Vec3::ZERO, &mut rng);
        assert!((1.0..=1.3).contains(&p.life) && p.alpha() == 0.0);
        let mut steps = 0;
        while p.step(0.05) {
            assert!(p.size() > 0.4 && (0.0..=1.0).contains(&p.alpha()));
            steps += 1;
        }
        assert!((19..=26).contains(&steps), "{steps}");
    }

    #[test]
    fn paint_slows_to_a_stop_without_turning_back() {
        let mut rng = 7;
        let mut p = Puff::new(PuffKind::Paint, Vec3::ZERO, Vec3::X * 8.0, &mut rng);
        let mut x = 0.0;
        while p.step(0.05) {
            assert!(p.pos.x >= x);
            x = p.pos.x;
        }
        assert!((p.size() - 4.25).abs() < 0.1, "{}", p.size());
    }
}
