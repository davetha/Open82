//! Grass, dry shrubs and stones grown around the driver. They are display only: nothing here has
//! collision, so everything stays low enough that driving through it looks right.

use std::collections::HashMap;
use std::f32::consts::TAU;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_path};
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use bevy::ui::IsDefaultUiCamera;
use i82_formats::ascii::MsaLevel;
use i82_formats::mrm::{GRID_TILES, MrmTerrain, TILE_SIZE};
use i82_vfs::VfsProvider;

use super::surface::{Ground, Relief, classify, mean_color, relief_for, tile_codes};
use super::{hash3, lum, smoothstep};
use crate::rt_bake::StaticProp;

/// Meters along one side of a cell.
const CELL: f32 = 16.0;
const QUAD: f32 = TILE_SIZE / 2.0;
const GRASS_REACH: f32 = 58.0;
const SHRUB_REACH: f32 = 125.0;
const STONE_REACH: f32 = 75.0;
/// Shrubs nearer than this have every leaf.
const CLOSE: f32 = 40.0;
/// Tallest plant and stone in meters. A car must be able to pass over them believably.
const TALLEST_PLANT: f32 = 0.62;
const TALLEST_STONE: f32 = 0.20;
/// Clear strip beside a road in meters.
const SHOULDER: f32 = 0.9;

#[derive(Clone, Copy)]
struct Soil {
    relief: Relief,
    color: Vec3,
}

/// Where things may grow in one arena.
#[derive(Resource)]
pub(crate) struct CoverField {
    mrm: MrmTerrain,
    /// Two by two entries per terrain tile. `None` for paving and artwork.
    soil: Vec<Option<Soil>>,
    /// One bit per square meter under a road or a building.
    blocked: Vec<u64>,
    water: f32,
    snowing: bool,
    root: Entity,
    /// Made on the first frame, where its asset store is within reach.
    looks: Option<[Handle<CoverMaterial>; 4]>,
    cells: HashMap<(IVec2, Kind), Option<Entity>>,
    filled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) enum Kind {
    Grass,
    /// Full shrubs.
    Shrubs,
    /// Shrubs with fewer, larger leaves.
    FarShrubs,
    Stones,
    /// Soft contact shadows under the larger stones.
    Shade,
}

impl Kind {
    const ALL: [Self; 5] = [
        Self::Grass,
        Self::Shrubs,
        Self::FarShrubs,
        Self::Stones,
        Self::Shade,
    ];

    /// Index into [`CoverField::looks`] and [`REACHES`].
    fn look(self) -> usize {
        match self {
            Self::Grass => 0,
            Self::Shrubs | Self::FarShrubs => 1,
            Self::Stones => 2,
            Self::Shade => 3,
        }
    }
}

const REACHES: [f32; 4] = [GRASS_REACH, SHRUB_REACH, STONE_REACH, STONE_REACH];

const BLOCK_SIDE: usize = (GRID_TILES as f32 * TILE_SIZE) as usize;

#[derive(Clone, Copy, Debug, ShaderType)]
struct CoverParams {
    focus: Vec4,
    wind: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CoverExtension {
    #[uniform(100)]
    params: CoverParams,
}

pub type CoverMaterial = ExtendedMaterial<StandardMaterial, CoverExtension>;

impl MaterialExtension for CoverExtension {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("cover.wesl")).with_source("embedded"),
        )
    }

    fn prepass_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }

    fn deferred_vertex_shader() -> ShaderRef {
        Self::vertex_shader()
    }
}

#[derive(Default)]
struct Shape {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// Way to the root in x and z.
    flat: Vec<[f32; 2]>,
    /// Way to the root in y, then sway.
    rise: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Shape {
    fn vertex(&mut self, p: Vec3, n: Vec3, root: Vec3, sway: f32, color: Vec3) -> u32 {
        self.positions.push(p.to_array());
        self.normals.push(n.normalize_or(Vec3::Y).to_array());
        let stem = root - p;
        self.flat.push([stem.x, stem.z]);
        self.rise.push([stem.y, sway]);
        self.colors.push(color.extend(1.0).to_array());
        self.positions.len() as u32 - 1
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.flat)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, self.rise)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }

    /// One curved blade: three triangles from root to tip.
    fn blade(&mut self, root: Vec3, lean: Vec2, height: f32, width: f32, color: Vec3) {
        let across = Vec3::new(-lean.y, 0.0, lean.x).normalize_or(Vec3::X) * width * 0.5;
        let bend = Vec3::new(lean.x, 0.0, lean.y);
        // Lit mostly from above, like the ground it stands on, so a field shades evenly.
        let n = (Vec3::Y * 1.6 + bend).normalize();
        let mid = root + Vec3::Y * height * 0.58 + bend * height * 0.28;
        let tip = root + Vec3::Y * height * (1.0 - 0.35 * lean.length_squared()) + bend * height;
        let dark = color * 0.42;
        let i = self.vertex(root - across, n, root, 0.0, dark);
        self.vertex(root + across, n, root, 0.0, dark);
        self.vertex(mid - across * 0.8, n, root, height * 0.35, color * 0.85);
        self.vertex(mid + across * 0.8, n, root, height * 0.35, color * 0.85);
        self.vertex(tip, n, root, height, color * 1.15);
        self.indices
            .extend([0, 1, 2, 2, 1, 3, 2, 3, 4].map(|k| i + k));
    }

    fn leaf(&mut self, at: Vec3, root: Vec3, along: Vec3, side: Vec3, n: Vec3, color: Vec3) {
        let sway = (at.y - root.y) * 0.5;
        let low = |p: Vec3| p.with_y(p.y.min(root.y + TALLEST_PLANT));
        let i = self.vertex(low(at), n, root, sway, color * 0.75);
        self.vertex(low(at + along * 0.5 + side), n, root, sway, color);
        self.vertex(low(at + along), n, root, sway, color * 1.15);
        self.vertex(low(at + along * 0.5 - side), n, root, sway, color);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|k| i + k));
    }

    fn shrub(&mut self, root: Vec3, size: f32, color: Vec3, wood: Vec3, seed: i32, full: bool) {
        let twigs = if full { 16 } else { 8 };
        let leaves = if full { 15 } else { 5 };
        let (long, wide) = if full { (0.055, 0.011) } else { (0.16, 0.045) };
        for t in 0..twigs {
            let h = hash3(IVec3::new(seed, t, 0), 700);
            let angle = (t as f32 + h.x) / twigs as f32 * TAU * 2.62;
            let spread = 0.25 + 0.95 * h.y;
            let out = Vec3::new(angle.cos() * spread, 1.0, angle.sin() * spread).normalize();
            let reach = size * (0.72 + 0.38 * h.z);
            let tip = root + out * reach;
            self.blade_twig(root, tip, size * 0.022, wood);
            for l in 0..leaves {
                let k = hash3(IVec3::new(seed, t, l + 1), 701);
                let j = hash3(IVec3::new(seed, t, l + 1), 702);
                let along = 0.30 + 0.72 * (l as f32 + k.x) / leaves as f32;
                let puff = Vec3::new(j.x - 0.5, (j.y - 0.4) * 0.8, j.z - 0.5) * size * 0.42;
                let at = root + out * reach * along + puff;
                let at = at.with_y(at.y.clamp(root.y + 0.02, root.y + TALLEST_PLANT - 0.06));
                let a = k.y * TAU;
                let dir = (out * 0.8 + Vec3::new(a.cos(), k.z - 0.3, a.sin())).normalize();
                let side = dir
                    .cross(Vec3::new(j.y - 0.5, 1.0, j.x - 0.5))
                    .normalize_or(Vec3::X);
                // Leaves face away from the middle of the bush, which rounds its shading.
                let middle = root + Vec3::Y * size * 0.25;
                let n = (at - middle).normalize_or(Vec3::Y) + Vec3::Y * 0.55;
                let deep = smoothstep(0.1, 0.8, at.distance(middle) / size);
                let tint = color * (0.42 + 0.68 * deep) * (0.82 + 0.36 * j.x);
                let scale = size / 0.42 * (0.7 + 0.6 * k.x);
                self.leaf(at, root, dir * long * scale, side * wide * scale, n, tint);
            }
        }
    }

    fn blade_twig(&mut self, root: Vec3, tip: Vec3, width: f32, color: Vec3) {
        let side = (tip - root).cross(Vec3::Y).normalize_or(Vec3::X) * width * 0.5;
        let sway = (tip.y - root.y) * 0.4;
        let i = self.vertex(root - side, Vec3::Y, root, 0.0, color * 0.5);
        self.vertex(root + side, Vec3::Y, root, 0.0, color * 0.5);
        self.vertex(tip, Vec3::Y, root, sway, color);
        self.indices.extend([0, 1, 2].map(|k| i + k));
    }

    fn stone(&mut self, root: Vec3, up: Vec3, radius: f32, color: Vec3, seed: i32) {
        let (points, faces) = ball();
        let spin = Quat::from_rotation_arc(Vec3::Y, up)
            * Quat::from_rotation_y(hash3(IVec3::new(seed, 0, 0), 710).x * TAU);
        let k = hash3(IVec3::new(seed, 1, 0), 710);
        let stretch = Vec3::new(1.0 + 0.35 * k.x, 0.58 + 0.22 * k.y, 0.78 + 0.3 * k.z);
        // Cut by a few planes: broken rock has flat faces and dull edges.
        let cuts: Vec<(Vec3, f32)> = (0..11)
            .map(|i| {
                let h = hash3(IVec3::new(seed, 2, i), 711);
                let d = (h * 2.0 - 1.0).normalize_or(Vec3::Y);
                (d, 0.46 + 0.36 * hash3(IVec3::new(seed, 3, i), 712).x)
            })
            .collect();
        let shaped: Vec<Vec3> = points
            .iter()
            .map(|&p| {
                let mut p = p;
                for &(d, at) in &cuts {
                    let over = p.dot(d) - at;
                    if over > 0.0 {
                        p -= d * over * 0.94;
                    }
                }
                let height = (p * stretch * radius).y.min(TALLEST_STONE / 0.72);
                root + spin * ((p * stretch * radius).with_y(height) - Vec3::Y * radius * 0.10)
            })
            .collect();
        for face in &faces {
            let [a, b, c] = face.map(|i| shaped[i]);
            let n = (b - a).cross(c - a).normalize_or(Vec3::Y);
            let h = hash3(
                face[0..3]
                    .iter()
                    .fold(IVec3::splat(seed), |s, &i| s + i as i32),
                713,
            );
            let i = self.positions.len() as u32;
            for p in [a, b, c] {
                // Partly smoothed, so facets show without looking cut from paper.
                let round = (p - root).normalize_or(up);
                let low = smoothstep(-0.02, radius * 0.45, (p - root).dot(up));
                let shade = (0.55 + 0.45 * low) * (0.92 + 0.16 * h.x);
                self.vertex(p, n * 0.85 + round * 0.15, root, 0.0, color * shade);
            }
            self.indices.extend([i, i + 1, i + 2]);
        }
    }
}

/// A sphere of 80 triangles.
fn ball() -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let g = 1.618_034;
    let mut points: Vec<Vec3> = [
        (-1.0, g, 0.0),
        (1.0, g, 0.0),
        (-1.0, -g, 0.0),
        (1.0, -g, 0.0),
        (0.0, -1.0, g),
        (0.0, 1.0, g),
        (0.0, -1.0, -g),
        (0.0, 1.0, -g),
        (g, 0.0, -1.0),
        (g, 0.0, 1.0),
        (-g, 0.0, -1.0),
        (-g, 0.0, 1.0),
    ]
    .map(|(x, y, z)| Vec3::new(x, y, z).normalize())
    .to_vec();
    let faces = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut out = Vec::with_capacity(80);
    let mut middle = |a: usize, b: usize| {
        let p = (points[a] + points[b]).normalize();
        points.push(p);
        points.len() - 1
    };
    for [a, b, c] in faces {
        let (ab, bc, ca) = (middle(a, b), middle(b, c), middle(c, a));
        out.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
    }
    (points, out)
}

/// Patchiness in `[0, 1]`: plants gather where their neighbors do.
fn patch(p: Vec2, scale: f32, seed: u32) -> f32 {
    let q = p / scale;
    let cell = q.floor();
    let f = q - cell;
    let u = f * f * (3.0 - 2.0 * f);
    let at = |x: f32, y: f32| hash3((cell + Vec2::new(x, y)).as_ivec2().extend(5), seed).x;
    let a = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * u.x;
    let b = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * u.x;
    a + (b - a) * u.y
}

struct Spot {
    at: Vec3,
    normal: Vec3,
    soil: Soil,
}

impl CoverField {
    /// `None` with a warning when the arena cannot use it.
    pub(crate) fn for_arena(
        cfg: &crate::I82RenderConfig,
        msa: &MsaLevel,
        mrm: &MrmTerrain,
        vfs: &dyn VfsProvider,
        props: impl FnOnce() -> Vec<StaticProp>,
        root: Entity,
    ) -> Option<Self> {
        if !cfg.realism.ground_cover {
            return None;
        }
        let off = |why: &str| warn!("Ground Cover is off: {why}.");
        if let Some(why) = super::unsupported(cfg) {
            off(why);
            return None;
        }
        let field = Self::new(msa, mrm, vfs, &props(), root);
        let open = field.soil.iter().filter(|s| s.is_some()).count();
        info!(
            "Ground Cover: {}% of the map is open ground",
            open * 100 / field.soil.len()
        );
        if open == 0 {
            off("this level has no open ground");
            return None;
        }
        Some(field)
    }

    fn new(
        msa: &MsaLevel,
        mrm: &MrmTerrain,
        vfs: &dyn VfsProvider,
        props: &[StaticProp],
        root: Entity,
    ) -> Self {
        let kinds: Vec<Option<Soil>> = mrm
            .textures
            .iter()
            .map(|t| {
                let mean = mean_color(&t.name, vfs)?;
                let Ground::Natural(_) = classify(&t.name, false, mean) else {
                    return None;
                };
                let class = crate::realism::SurfaceClass::from_ground(&t.name, false);
                // The two sides of a transition grow different things. The mix averages them.
                tile_codes(&t.name)?;
                Some(Soil {
                    relief: relief_for(class, mean),
                    color: mean,
                })
            })
            .collect();
        let side = GRID_TILES * 2;
        let mut soil = vec![None; side * side];
        for (i, slot) in soil.iter_mut().enumerate() {
            let (x, z) = (i % side, i / side);
            if let Some(tile) = mrm.tile_at(x / 2, z / 2) {
                let texture = tile.texture_indices[z % 2 * 2 + x % 2];
                *slot = usize::try_from(texture).ok().and_then(|t| *kinds.get(t)?);
            }
        }
        let mut field = Self {
            mrm: mrm.clone(),
            soil,
            blocked: vec![0; BLOCK_SIDE * BLOCK_SIDE / 64],
            water: msa.water.level,
            snowing: msa.world.weather == i82_formats::ascii::WeatherKind::Snowing,
            root,
            looks: None,
            cells: HashMap::new(),
            filled: false,
        };
        for road in &msa.roads {
            let half = road.lanes.max(1) as f32 * 2.5 + SHOULDER;
            for segment in &road.segments {
                for pair in crate::terrain::road_samples(segment).windows(2) {
                    let steps = pair[0].distance(pair[1]).ceil().max(1.0);
                    for i in 0..=steps as usize {
                        let p = pair[0].lerp(pair[1], i as f32 / steps).xz();
                        field.block(p - half, p + half, |c| c.distance(p) <= half + 0.75);
                    }
                }
            }
        }
        for prop in props {
            let (min, max) = (prop.min, prop.max);
            let ground = field
                .mrm
                .sample_height((min.x + max.x) / 2.0, (min.z + max.z) / 2.0)
                .unwrap_or(min.y);
            // A deck high above keeps its ground, anything lower does not.
            if min.y < ground + 2.5 && (max - min).xz().max_element() < 400.0 {
                field.block(min.xz() - 0.4, max.xz() + 0.4, |_| true);
            }
        }
        field
    }

    fn block(&mut self, min: Vec2, max: Vec2, inside: impl Fn(Vec2) -> bool) {
        let side = BLOCK_SIDE as i32 - 1;
        for z in (min.y.floor() as i32).max(0)..=(max.y.floor() as i32).min(side) {
            for x in (min.x.floor() as i32).max(0)..=(max.x.floor() as i32).min(side) {
                if inside(Vec2::new(x as f32 + 0.5, z as f32 + 0.5)) {
                    let i = z as usize * BLOCK_SIDE + x as usize;
                    self.blocked[i / 64] |= 1 << (i % 64);
                }
            }
        }
    }

    /// Open, dry, natural ground at a point, or `None`.
    fn spot(&self, p: Vec2) -> Option<Spot> {
        let (x, z) = (p.x.floor() as isize, p.y.floor() as isize);
        if x < 0 || z < 0 || x >= BLOCK_SIDE as isize || z >= BLOCK_SIDE as isize {
            return None;
        }
        let i = z as usize * BLOCK_SIDE + x as usize;
        if self.blocked[i / 64] >> (i % 64) & 1 == 1 {
            return None;
        }
        let soil = self.soil[(p.y / QUAD) as usize * GRID_TILES * 2 + (p.x / QUAD) as usize]?;
        let height = self.mrm.sample_height(p.x, p.y)?;
        if height < self.water + 0.15 {
            return None;
        }
        let at = |dx: f32, dz: f32| self.mrm.sample_height(p.x + dx, p.y + dz).unwrap_or(height);
        let normal = Vec3::new(
            at(-0.5, 0.0) - at(0.5, 0.0),
            1.0,
            at(0.0, -0.5) - at(0.0, 0.5),
        );
        Some(Spot {
            at: Vec3::new(p.x, height, p.y),
            normal: normal.normalize(),
            soil,
        })
    }

    fn grow(&self, cell: IVec2, kind: Kind) -> Option<Shape> {
        let corner = cell.as_vec2() * CELL;
        let mut shape = Shape::default();
        let tries = match kind {
            Kind::Grass => 2300,
            Kind::Shrubs | Kind::FarShrubs => 40,
            Kind::Stones | Kind::Shade => 70,
        };
        // Both shrub kinds draw the same numbers, so a bush keeps its place as it nears.
        let salt = match kind {
            Kind::Grass => 800,
            Kind::Stones | Kind::Shade => 820,
            _ => 810,
        };
        for i in 0..tries {
            let h = hash3(IVec3::new(cell.x, cell.y, i), salt);
            let k = hash3(IVec3::new(cell.x, cell.y, i), salt + 1);
            let p = corner + h.xy() * CELL;
            let Some(spot) = self.spot(p) else {
                continue;
            };
            let seed = (k.x * 1e6) as i32;
            let soil = spot.soil;
            let steep = 1.0 - spot.normal.y;
            match kind {
                Kind::Grass => {
                    let thick = patch(p, 9.0, 830) * 0.6 + patch(p, 2.6, 831) * 0.4;
                    let (share, height, dry) = match soil.relief {
                        Relief::Turf => (0.30 + 1.1 * thick, 0.17, 0.35),
                        Relief::Gravel => (smoothstep(0.40, 0.80, thick) * 0.45, 0.21, 0.85),
                        Relief::Sand => (smoothstep(0.38, 0.76, thick) * 0.42, 0.24, 0.92),
                        _ => (0.0, 0.0, 0.0),
                    };
                    if h.z > share * (1.0 - smoothstep(0.10, 0.28, steep)) {
                        continue;
                    }
                    let straw = Vec3::new(0.40, 0.30, 0.13);
                    let green =
                        Vec3::new(soil.color.x * 1.35, soil.color.y * 1.75, soil.color.z * 0.9);
                    let color = green.lerp(
                        straw * (0.42 + 0.75 * lum(soil.color)),
                        dry * (0.6 + 0.4 * k.y),
                    );
                    let blades = 6 + (k.z * 7.0) as i32;
                    let size = height * (0.65 + 0.8 * k.y);
                    for b in 0..blades {
                        let j = hash3(IVec3::new(seed, b, 0), 832);
                        let l = hash3(IVec3::new(seed, b, 1), 832);
                        let a = (b as f32 + j.x) / blades as f32 * TAU;
                        let out = Vec2::from_angle(a);
                        let root = spot.at + Vec3::new(out.x, 0.0, out.y) * (0.012 + 0.05 * l.x);
                        self.leafy(
                            &mut shape,
                            root,
                            out * (0.2 + 0.65 * j.y),
                            size * (0.6 + 0.6 * j.z),
                            color * (0.8 + 0.4 * l.y),
                        );
                    }
                }
                Kind::Shrubs | Kind::FarShrubs => {
                    let thick = patch(p, 31.0, 840) * 0.55 + patch(p, 9.0, 841) * 0.45;
                    let share = match soil.relief {
                        Relief::Turf => 0.10,
                        Relief::Gravel => smoothstep(0.26, 0.72, thick) * 0.72,
                        Relief::Sand => smoothstep(0.28, 0.74, thick) * 0.60,
                        Relief::Snow => smoothstep(0.55, 0.85, thick) * 0.22,
                        _ => 0.0,
                    };
                    if h.z > share || steep > 0.24 {
                        continue;
                    }
                    let sage = Vec3::new(0.155, 0.165, 0.085);
                    let brown = Vec3::new(0.20, 0.135, 0.065);
                    let dead = if self.snowing {
                        1.0
                    } else {
                        smoothstep(0.35, 0.9, k.y)
                    };
                    let color = sage.lerp(brown, dead).lerp(soil.color, 0.18);
                    let size = 0.24 + 0.42 * k.z * k.z;
                    let root = spot.at - Vec3::Y * 0.02;
                    let wood = Vec3::new(0.11, 0.075, 0.045);
                    shape.shrub(root, size, color, wood, seed, kind == Kind::Shrubs);
                }
                Kind::Stones | Kind::Shade => {
                    let thick = patch(p, 13.0, 850) * 0.5 + patch(p, 4.0, 851) * 0.5;
                    let share = match soil.relief {
                        Relief::Turf => 0.05,
                        Relief::Snow => 0.12 * thick,
                        _ => smoothstep(0.30, 0.85, thick + steep * 0.7) * 0.9,
                    };
                    if h.z > share || steep > 0.42 {
                        continue;
                    }
                    let radius = 0.035 + 0.17 * k.y.powi(4);
                    if kind == Kind::Shade {
                        // Pebbles are too small for their shadow to show.
                        if radius > 0.055 {
                            self.shade(&mut shape, spot.at, radius * 2.0);
                        }
                        continue;
                    }
                    let grey = Vec3::splat(lum(soil.color));
                    let color = soil.color.lerp(grey, 0.25) * (0.42 + 0.42 * k.z);
                    shape.stone(spot.at, spot.normal, radius, color, seed);
                }
            }
        }
        (!shape.indices.is_empty()).then_some(shape)
    }

    /// A dark disc that follows the ground and fades out toward its rim.
    fn shade(&self, shape: &mut Shape, at: Vec3, radius: f32) {
        const RIM: u32 = 9;
        let i = shape.positions.len() as u32;
        for k in 0..=RIM {
            let out = Vec2::from_angle(k as f32 / RIM as f32 * TAU) * radius;
            let (p, dark) = if k == 0 {
                (at, 0.62)
            } else {
                (at + Vec3::new(out.x, 0.0, out.y), 0.0)
            };
            let y = self.mrm.sample_height(p.x, p.z).unwrap_or(at.y) + 0.012;
            shape.vertex(p.with_y(y), Vec3::Y, at, 0.0, Vec3::ZERO);
            if let Some(color) = shape.colors.last_mut() {
                color[3] = dark;
            }
            if k > 0 {
                shape.indices.extend([i, i + 1 + k % RIM, i + k]);
            }
        }
    }

    fn leafy(&self, shape: &mut Shape, root: Vec3, lean: Vec2, height: f32, color: Vec3) {
        // The root sits a little below the ground so slopes leave no gap.
        let root = root.with_y(self.mrm.sample_height(root.x, root.z).unwrap_or(root.y) - 0.01);
        shape.blade(
            root,
            lean,
            height.min(TALLEST_PLANT),
            0.007 + height * 0.026,
            color,
        );
    }
}

/// Meters between a cell and the eye on the ground plane.
fn cell_distance(cell: IVec2, eye: Vec2) -> f32 {
    let min = cell.as_vec2() * CELL;
    (eye - eye.clamp(min, min + CELL)).length()
}

fn wanted(cell: IVec2, kind: Kind, eye: Vec2) -> bool {
    let d = cell_distance(cell, eye);
    match kind {
        Kind::Grass => d < GRASS_REACH,
        Kind::Shrubs => d < CLOSE,
        Kind::FarShrubs => (CLOSE..SHRUB_REACH).contains(&d),
        Kind::Stones | Kind::Shade => d < STONE_REACH,
    }
}

/// Follow the player's camera. The first fill happens at once, later ones a few cells a frame.
pub(super) fn grow_cover(
    mut commands: Commands,
    field: Option<ResMut<CoverField>>,
    cameras: Query<&GlobalTransform, (With<Camera3d>, With<IsDefaultUiCamera>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut covers: ResMut<Assets<CoverMaterial>>,
) {
    let (Some(mut field), Some(camera)) = (field, cameras.iter().next()) else {
        return;
    };
    if commands.get_entity(field.root).is_err() {
        commands.remove_resource::<CoverField>();
        return;
    }
    let eye = camera.translation();
    let at = eye.xz();
    let looks = field
        .looks
        .get_or_insert_with(|| {
            let leaf = StandardMaterial {
                perceptual_roughness: 0.82,
                reflectance: 0.22,
                cull_mode: None,
                ..default()
            };
            let stone = StandardMaterial {
                perceptual_roughness: 0.88,
                reflectance: 0.3,
                ..default()
            };
            let shade = StandardMaterial {
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 4.0,
                ..default()
            };
            let mut reach = REACHES.into_iter();
            [leaf.clone(), leaf, stone, shade].map(|base| {
                covers.add(CoverMaterial {
                    base,
                    extension: CoverExtension {
                        params: CoverParams {
                            focus: eye.extend(reach.next().unwrap_or(SHRUB_REACH)),
                            wind: Vec4::new(0.8, 0.6, 0.16, 0.0),
                        },
                    },
                })
            })
        })
        .clone();
    for (look, reach) in looks.iter().zip(REACHES) {
        if let Some(mut material) = covers.get_mut(look)
            && material.extension.params.focus.truncate() != eye
        {
            material.extension.params.focus = eye.extend(reach);
        }
    }
    let first = !field.filled;
    field.cells.retain(|(cell, kind), entity| {
        // Some slack keeps a cell on the border from being rebuilt again and again.
        let near = at + (cell.as_vec2() * CELL + CELL / 2.0 - at).clamp_length_max(6.0);
        let keep = wanted(*cell, *kind, at) || wanted(*cell, *kind, near);
        if !keep && let Some(entity) = entity {
            commands.entity(*entity).despawn();
        }
        keep
    });
    let middle = (at / CELL).floor().as_ivec2();
    let reach = (SHRUB_REACH / CELL).ceil() as i32;
    let mut missing = Vec::new();
    for z in -reach..=reach {
        for x in -reach..=reach {
            let cell = middle + IVec2::new(x, z);
            for kind in Kind::ALL {
                if wanted(cell, kind, at) && !field.cells.contains_key(&(cell, kind)) {
                    missing.push((cell_distance(cell, at), cell, kind));
                }
            }
        }
    }
    missing.sort_by(|a, b| a.0.total_cmp(&b.0));
    if !first {
        // Grass cells are the heaviest to build and upload, so they come one at a time.
        let mut grass = 0;
        missing.retain(|(_, _, kind)| {
            grass += usize::from(*kind == Kind::Grass);
            *kind != Kind::Grass || grass == 1
        });
        missing.truncate(3);
    }
    let (count, start) = (missing.len(), bevy::platform::time::Instant::now());
    let mut shapes: Vec<Option<Shape>> = Vec::new();
    shapes.resize_with(missing.len(), || None);
    super::par_rows(&mut shapes, 1, |i, out| {
        out[0] = field.grow(missing[i].1, missing[i].2);
    });
    for ((_, cell, kind), shape) in missing.into_iter().zip(shapes) {
        let entity = shape.map(|shape| {
            let mesh = Mesh3d(meshes.add(shape.mesh()));
            let mut plant = commands.spawn((mesh, Transform::IDENTITY, ChildOf(field.root)));
            plant.insert(MeshMaterial3d(looks[kind.look()].clone()));
            if kind != Kind::Shrubs {
                plant.insert(NotShadowCaster);
            }
            plant.id()
        });
        field.cells.insert((cell, kind), entity);
    }
    if first {
        info!("Ground Cover: grew {count} cells in {:?}", start.elapsed());
    }
    field.filled = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_vfs::LocalDirProvider;

    fn field(level: &str) -> Option<(MsaLevel, CoverField)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return None;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let bytes = vfs.read_bytes(&format!("{level}.msa")).unwrap();
        let msa = parse_msa(&decode_i82_text(&bytes)).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
        let props = crate::scene::collect_static_props(
            &msa,
            &vfs,
            &mut Default::default(),
            &mut Default::default(),
        );
        let field = CoverField::new(&msa, &mrm, &vfs, &props, Entity::PLACEHOLDER);
        Some((msa, field))
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn nothing_grows_on_roads_and_nothing_stands_taller_than_a_car_can_hide() {
        for level in ["m10", "t11", "t06", "m13"] {
            let Some((msa, field)) = field(level) else {
                return;
            };
            let mut plants = 0;
            for road in &msa.roads {
                let half = road.lanes.max(1) as f32 * 2.5;
                for segment in &road.segments {
                    let samples = crate::terrain::road_samples(segment);
                    for p in &samples {
                        assert!(field.spot(p.xz()).is_none(), "{level}: plants on a road");
                    }
                    let cell = (samples[0].xz() / CELL).floor().as_ivec2();
                    for kind in Kind::ALL {
                        let Some(shape) = field.grow(cell, kind) else {
                            continue;
                        };
                        for (p, (flat, rise)) in shape
                            .positions
                            .iter()
                            .zip(shape.flat.iter().zip(&shape.rise))
                        {
                            let root = Vec2::new(p[0] + flat[0], p[2] + flat[1]);
                            for q in &samples {
                                assert!(q.xz().distance(root) > half, "{level} {kind:?}");
                            }
                            let limit = if kind == Kind::Stones { 0.35 } else { 0.75 };
                            assert!(-rise[0] <= limit, "{level} {kind:?} {}", -rise[0]);
                        }
                        plants += 1;
                    }
                }
            }
            assert!(plants > 0 || msa.roads.is_empty(), "{level} is bare");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn the_same_place_always_grows_the_same_things() {
        let (Some((_, a)), Some((_, b))) = (field("m10"), field("m10")) else {
            return;
        };
        let cell = IVec2::new(126, 139);
        for kind in [Kind::Grass, Kind::Shrubs, Kind::Stones] {
            let of = |f: &CoverField| f.grow(cell, kind).map(|s| s.positions);
            assert_eq!(of(&a), of(&b));
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn city_paving_stays_bare() {
        let Some((_, field)) = field("t25") else {
            return;
        };
        // t25 is a Vegas block: nearly every tile is painted concrete.
        let open = field.soil.iter().filter(|s| s.is_some()).count();
        assert!(open * 20 < field.soil.len());
    }
}
