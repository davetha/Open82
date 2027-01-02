use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use i82_formats::ascii::{MsaLevel, RoadDef, RoadSegment};
use i82_formats::mrm::{GRID_TILES, HEIGHT_SCALE, MrmTerrain, MrmTile, TILE_SIZE};
use i82_vfs::VfsProvider;

use crate::realism::{SurfaceClass, flip_tangent_handedness};
use crate::rt_bake::ArenaRtBaker;
use crate::texture::{TextureCache, TextureRole};
use crate::{I82RenderConfig, RenderResult, half_diagonal, hidden_beyond};

#[derive(Debug, Default)]
pub struct TerrainSpawnStats {
    pub chunk_count: usize,
    pub triangle_count: usize,
    pub road_count: usize,
    pub water_spawned: bool,
}

#[derive(Default)]
struct MeshAccumulator {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    indices: Vec<u32>,
}

impl MeshAccumulator {
    #[allow(clippy::too_many_arguments)]
    fn push_triangle(
        &mut self,
        p0: Vec3,
        n0: Vec3,
        uv0: [f32; 2],
        p1: Vec3,
        n1: Vec3,
        uv1: [f32; 2],
        p2: Vec3,
        n2: Vec3,
        uv2: [f32; 2],
    ) {
        let base = self.positions.len() as u32;
        self.positions.push(p0.to_array());
        self.positions.push(p1.to_array());
        self.positions.push(p2.to_array());
        self.normals.push(n0.to_array());
        self.normals.push(n1.to_array());
        self.normals.push(n2.to_array());
        self.uvs.push(uv0);
        self.uvs.push(uv1);
        self.uvs.push(uv2);
        self.indices.push(base);
        self.indices.push(base + 1);
        self.indices.push(base + 2);
    }

    fn into_mesh<const SMOOTH_TERRAIN: bool>(self) -> Mesh {
        let mut tangents = vec![[1.0f32, 0.0, 0.0, 1.0]; self.positions.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            let p0 = Vec3::from_array(self.positions[i0]);
            let p1 = Vec3::from_array(self.positions[i1]);
            let p2 = Vec3::from_array(self.positions[i2]);
            let uv0 = Vec2::from_array(self.uvs[i0]);
            let uv1 = Vec2::from_array(self.uvs[i1]);
            let uv2 = Vec2::from_array(self.uvs[i2]);
            let e1 = p1 - p0;
            let e2 = p2 - p0;
            let duv1 = uv1 - uv0;
            let duv2 = uv2 - uv0;
            let det = duv1.x * duv2.y - duv1.y * duv2.x;
            let raw_t = if det.abs() > 1e-6 {
                (e1 * duv2.y - e2 * duv1.y) / det
            } else {
                Vec3::X
            };
            let raw_b = if det.abs() > 1e-6 {
                (e2 * duv1.x - e1 * duv2.x) / det
            } else {
                Vec3::Z
            };
            for idx in [i0, i1, i2] {
                let n = Vec3::from_array(self.normals[idx]).normalize_or(Vec3::Y);
                // On MRM ground each triangle shares a planar XZ UV mapping.
                // Derive its slope from the shared vertex normal instead of
                // either face's height delta so the diagonal has one frame.
                let raw_t = if SMOOTH_TERRAIN && n.y.abs() > 1e-4 {
                    Vec3::new(raw_t.x, -(raw_t.x * n.x + raw_t.z * n.z) / n.y, raw_t.z)
                } else {
                    raw_t
                };
                let t = (raw_t - n * n.dot(raw_t)).normalize_or_zero();
                let t = if t.length_squared() > 0.25 {
                    t
                } else {
                    let fallback = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Z };
                    (fallback - n * n.dot(fallback)).normalize_or(Vec3::X)
                };
                let w = if n.cross(t).dot(raw_b) < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                tangents[idx] = [t.x, t.y, t.z, w];
            }
        }
        self.with_tangents(tangents)
    }

    fn with_tangents(self, tangents: Vec<[f32; 4]>) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_indices(Indices::U32(self.indices))
    }

    fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

fn transform_quad_uv(u: f32, v: f32, flip_u: bool, flip_v: bool, rot: u8) -> [f32; 2] {
    let mut u = if flip_u { 1.0 - u } else { u };
    let mut v = if flip_v { 1.0 - v } else { v };
    // Verified against m01/m02/m06/m10/m13 blend-tile seams (Wave 24C audit: m13 seam error 75.1 -> 23.3)
    match rot & 3 {
        1 => {
            let nu = v;
            let nv = 1.0 - u;
            u = nu;
            v = nv;
        }
        2 => {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        3 => {
            let nu = 1.0 - v;
            let nv = u;
            u = nu;
            v = nv;
        }
        _ => {}
    }
    [u, v]
}

fn lookup_normal(mrm: &MrmTerrain, idx: u16) -> Vec3 {
    mrm.normal_table
        .get(idx as usize)
        .map(|n| Vec3::from_array(*n).normalize_or(Vec3::Y))
        .unwrap_or(Vec3::Y)
}

fn build_terrain_chunk_buckets(
    mrm: &MrmTerrain,
    tx0: usize,
    tz0: usize,
    chunk_tiles: usize,
) -> (BTreeMap<i32, MeshAccumulator>, f32) {
    let mut buckets: BTreeMap<i32, MeshAccumulator> = BTreeMap::new();
    let mut min_y = f32::INFINITY;

    let tx_end = (tx0 + chunk_tiles).min(GRID_TILES);
    let tz_end = (tz0 + chunk_tiles).min(GRID_TILES);

    for tz in tz0..tz_end {
        for tx in tx0..tx_end {
            let Some(tile) = mrm.tile_at(tx, tz) else {
                continue;
            };
            let dim = tile.grid_dim as usize;
            if dim < 2 || tile.heights.len() < dim * dim {
                continue;
            }
            let cells = dim - 1;
            let step = if tile.step > 0 {
                tile.step as f32
            } else {
                TILE_SIZE / cells as f32
            };
            let base_x = tx as f32 * TILE_SIZE;
            let base_z = tz as f32 * TILE_SIZE;

            for cz in 0..cells {
                for cx in 0..cells {
                    let i00 = cz * dim + cx;
                    let i10 = cz * dim + (cx + 1);
                    let i01 = (cz + 1) * dim + cx;
                    let i11 = (cz + 1) * dim + (cx + 1);

                    let y00 = tile.heights[i00] as f32 * HEIGHT_SCALE;
                    let y10 = tile.heights[i10] as f32 * HEIGHT_SCALE;
                    let y01 = tile.heights[i01] as f32 * HEIGHT_SCALE;
                    let y11 = tile.heights[i11] as f32 * HEIGHT_SCALE;
                    min_y = min_y.min(y00).min(y10).min(y01).min(y11);

                    let x0 = base_x + cx as f32 * step;
                    let x1 = x0 + step;
                    let z0 = base_z + cz as f32 * step;
                    let z1 = z0 + step;

                    let p00 = Vec3::new(x0, y00, z0);
                    let p10 = Vec3::new(x1, y10, z0);
                    let p01 = Vec3::new(x0, y01, z1);
                    let p11 = Vec3::new(x1, y11, z1);

                    let n00 = tile
                        .normal_indices
                        .get(i00)
                        .map_or(Vec3::Y, |&i| lookup_normal(mrm, i));
                    let n10 = tile
                        .normal_indices
                        .get(i10)
                        .map_or(Vec3::Y, |&i| lookup_normal(mrm, i));
                    let n01 = tile
                        .normal_indices
                        .get(i01)
                        .map_or(Vec3::Y, |&i| lookup_normal(mrm, i));
                    let n11 = tile
                        .normal_indices
                        .get(i11)
                        .map_or(Vec3::Y, |&i| lookup_normal(mrm, i));

                    let quad_idx = ((cz * 2) / cells).min(1) * 2 + ((cx * 2) / cells).min(1);
                    let tex_idx = tile.texture_indices[quad_idx];
                    let flip_u = ((tile.tex_flip_u >> quad_idx) & 1) != 0;
                    let flip_v = ((tile.tex_flip_v >> quad_idx) & 1) != 0;
                    let rot = tile.tex_rotations[quad_idx];

                    let uv00 = transform_quad_uv(0.0, 0.0, flip_u, flip_v, rot);
                    let uv10 = transform_quad_uv(1.0, 0.0, flip_u, flip_v, rot);
                    let uv01 = transform_quad_uv(0.0, 1.0, flip_u, flip_v, rot);
                    let uv11 = transform_quad_uv(1.0, 1.0, flip_u, flip_v, rot);

                    let diag_bit = ((tile.diagonal_mask >> (cz * cells + cx)) & 1) != 0;
                    let acc = buckets.entry(tex_idx).or_default();

                    if !diag_bit {
                        acc.push_triangle(p00, n00, uv00, p01, n01, uv01, p10, n10, uv10);
                        acc.push_triangle(p10, n10, uv10, p01, n01, uv01, p11, n11, uv11);
                    } else {
                        acc.push_triangle(p00, n00, uv00, p01, n01, uv01, p11, n11, uv11);
                        acc.push_triangle(p00, n00, uv00, p11, n11, uv11, p10, n10, uv10);
                    }
                }
            }
        }
    }

    (buckets, min_y)
}

fn eval_cubic_bezier(p: &[Vec3; 4], t: f32) -> Vec3 {
    let u = 1.0 - t;
    p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
}

pub(crate) fn road_samples(seg: &RoadSegment) -> Vec<Vec3> {
    match seg {
        RoadSegment::Curved(ctrl) => {
            let chord = (ctrl[1] - ctrl[0]).length()
                + (ctrl[2] - ctrl[1]).length()
                + (ctrl[3] - ctrl[2]).length();
            let steps = ((chord / 1.25).ceil() as usize).clamp(16, 256);
            (0..=steps)
                .map(|i| eval_cubic_bezier(ctrl, i as f32 / steps as f32))
                .collect()
        }
        RoadSegment::Straight(pts) => {
            let len = (pts[1] - pts[0]).length();
            let steps = ((len / 1.25).ceil() as usize).clamp(4, 256);
            (0..=steps)
                .map(|i| pts[0].lerp(pts[1], i as f32 / steps as f32))
                .collect()
        }
    }
}

fn build_road_mesh(road: &RoadDef, mrm: &MrmTerrain) -> Option<Mesh> {
    // Retail DLL 0x100a5975: full road width is lanes * 5.0 m
    let half_width = (road.lanes.max(1) as f32 * 5.0) * 0.5;
    let width = half_width * 2.0;
    const CROSS_STEPS: usize = 8; // 8 cross-width strips hug banked slopes & tile diagonals
    const ROAD_CLEARANCE_Y: f32 = 0.04;
    type RoadSample = (Vec3, Vec3, f32);
    type RoadRow = (Vec<RoadSample>, f32);
    let mut acc = MeshAccumulator::default();

    for seg in &road.segments {
        let samples = road_samples(seg);

        if samples.len() < 2 {
            continue;
        }

        let mut arc_len = 0.0_f32;
        let mut prev_row: Option<RoadRow> = None;

        for i in 0..samples.len() {
            let p = samples[i];
            if i > 0 {
                let d = p - samples[i - 1];
                arc_len += (d.x * d.x + d.z * d.z).sqrt();
            }
            let tangent = if i == 0 {
                samples[1] - samples[0]
            } else if i + 1 == samples.len() {
                samples[i] - samples[i - 1]
            } else {
                samples[i + 1] - samples[i - 1]
            };
            let horiz = Vec3::new(tangent.x, 0.0, tangent.z);
            if horiz.length_squared() < 1e-6 {
                continue;
            }
            let dir = horiz.normalize();
            let right = Vec3::new(-dir.z, 0.0, dir.x);
            let v_coord = arc_len / width.max(1.0);

            let mut row: Vec<RoadSample> = Vec::with_capacity(CROSS_STEPS + 1);
            for k in 0..=CROSS_STEPS {
                let u = k as f32 / CROSS_STEPS as f32;
                let offset = (u * 2.0 - 1.0) * half_width;
                let sp = p + right * offset;
                let sy = mrm.sample_height(sp.x, sp.z).unwrap_or(sp.y) + ROAD_CLEARANCE_Y;
                let sn = mrm
                    .sample(sp.x, sp.z)
                    .map(|s| Vec3::from_array(s.normal))
                    .unwrap_or(Vec3::Y);
                row.push((Vec3::new(sp.x, sy, sp.z), sn, u));
            }

            if let Some((ref prow, pv)) = prev_row {
                for k in 0..CROSS_STEPS {
                    let (pl, pln, ul) = prow[k];
                    let (pr, prn, ur) = prow[k + 1];
                    let (cl, cln, _) = row[k];
                    let (cr, crn, _) = row[k + 1];
                    let mid_xz = (pl + pr + cl + cr) * 0.25;
                    let mid_gh = mrm
                        .sample_height(mid_xz.x, mid_xz.z)
                        .unwrap_or(mid_xz.y - ROAD_CLEARANCE_Y);
                    let mid_y = mid_gh + ROAD_CLEARANCE_Y;
                    let push_up = |acc: &mut MeshAccumulator,
                                   a: Vec3,
                                   an: Vec3,
                                   auv: [f32; 2],
                                   b: Vec3,
                                   bn: Vec3,
                                   buv: [f32; 2],
                                   c: Vec3,
                                   cn: Vec3,
                                   cuv: [f32; 2]| {
                        if (b - a).cross(c - a).y >= 0.0 {
                            acc.push_triangle(a, an, auv, b, bn, buv, c, cn, cuv);
                        } else {
                            acc.push_triangle(a, an, auv, c, cn, cuv, b, bn, buv);
                        }
                    };
                    // Wave 215: when a terrain ridge/diagonal bulges above a road quad's planar
                    // midpoint (e.g. hilly curves on m08 Rank's Pit), split the quad at its exact
                    // terrain-hugging center so zero ground triangles poke through the road surface
                    // while every vertex stays locked to exact +0.04 m clearance.
                    if mid_y > mid_xz.y + 0.003 {
                        let mid = Vec3::new(mid_xz.x, mid_y, mid_xz.z);
                        let mid_n = mrm
                            .sample(mid.x, mid.z)
                            .map(|s| Vec3::from_array(s.normal))
                            .unwrap_or(Vec3::Y);
                        let mid_uv = [(ul + ur) * 0.5, (pv + v_coord) * 0.5];
                        push_up(
                            &mut acc,
                            pl,
                            pln,
                            [ul, pv],
                            cl,
                            cln,
                            [ul, v_coord],
                            mid,
                            mid_n,
                            mid_uv,
                        );
                        push_up(
                            &mut acc,
                            cl,
                            cln,
                            [ul, v_coord],
                            cr,
                            crn,
                            [ur, v_coord],
                            mid,
                            mid_n,
                            mid_uv,
                        );
                        push_up(
                            &mut acc,
                            cr,
                            crn,
                            [ur, v_coord],
                            pr,
                            prn,
                            [ur, pv],
                            mid,
                            mid_n,
                            mid_uv,
                        );
                        push_up(
                            &mut acc,
                            pr,
                            prn,
                            [ur, pv],
                            pl,
                            pln,
                            [ul, pv],
                            mid,
                            mid_n,
                            mid_uv,
                        );
                    } else {
                        push_up(
                            &mut acc,
                            pl,
                            pln,
                            [ul, pv],
                            cl,
                            cln,
                            [ul, v_coord],
                            pr,
                            prn,
                            [ur, pv],
                        );
                        push_up(
                            &mut acc,
                            pr,
                            prn,
                            [ur, pv],
                            cl,
                            cln,
                            [ul, v_coord],
                            cr,
                            crn,
                            [ur, v_coord],
                        );
                    }
                }
            }
            prev_row = Some((row, v_coord));
        }
    }

    if acc.indices.is_empty() {
        None
    } else {
        Some(acc.into_mesh::<false>())
    }
}

#[derive(Clone, Copy, PartialEq)]
struct GroundFinish {
    roughness: f32,
    reflectance: f32,
    relief: f32,
}

impl GroundFinish {
    const PAVED: Self = Self {
        roughness: 0.58,
        reflectance: 0.38,
        relief: 1.65,
    };
    const EARTH: Self = Self {
        roughness: 0.82,
        reflectance: 0.23,
        relief: 2.6,
    };
    const ICE: Self = Self {
        roughness: 0.35,
        reflectance: 0.46,
        relief: 1.3,
    };
    // Fresh snow scatters light. Any gloss puts a white glare on every slope.
    const SNOW: Self = Self {
        roughness: 0.78,
        reflectance: 0.28,
        relief: 1.3,
    };

    fn from_texture(name: &str, road: bool) -> Self {
        // Retail terr_sq.def IDs occupy bytes 1..3 in MRM names. Road
        // splines have a separate second-letter code (as in i82-sim).
        let name = name.rsplit(['/', '\\']).next().unwrap_or(name).as_bytes();
        if road {
            return match name.get(1).map(u8::to_ascii_uppercase) {
                Some(b'D' | b'G' | b'T') => Self {
                    relief: 2.0,
                    ..Self::EARTH
                },
                _ => Self::PAVED,
            };
        }
        let Some(&[a, b]) = name.get(1..3) else {
            return Self::EARTH;
        };
        match &[a.to_ascii_uppercase(), b.to_ascii_uppercase()] {
            b"AS" | b"AC" | b"VZ" | b"MR" | b"C_" | b"A_" => Self::PAVED,
            b"SL" => Self::ICE,
            b"SB" | b"SF" | b"SM" | b"SN" | b"SR" | b"SS" | b"SW" => Self::SNOW,
            _ => Self::EARTH,
        }
    }
}

// The same winding and diagonal apply to both the normal accumulation and
// the index buffer. Four children preserve the original split exactly when
// their midpoints are locked to the parent triangles.
fn quad_indices(base: usize, stride: usize, diagonal: bool) -> [usize; 6] {
    let (a, b, c, d) = (base, base + 1, base + stride, base + stride + 1);
    if diagonal {
        [a, c, d, a, d, b]
    } else {
        [a, c, b, b, c, d]
    }
}

/// Maximum vertical smoothing offset (in meters) allowed between the subdivided
/// visual terrain mesh and the exact retail `.mrm` physics triangle surface.
/// Keeping this <= 0.08 m (well under tire sidewall height) preserves smooth
/// hill rounding and 2x2 area-weighted normals while making it impossible for
/// visual ground to bulge through roads, cliff rims, wheels, or pedestrians.
const MAX_SMOOTH_HEIGHT_OFFSET: f32 = 0.08;
/// Height range (meters) within a single 16 m MRM cell above which the cell
/// and its immediate rim neighbors are locked to exact `.mrm` heights.
const CLIFF_LOCK_DELTA: f32 = 4.0;
/// Diagonal non-planarity threshold (meters) above which a cell center stays
/// locked to the retail `.mrm` diagonal edge so visual dirt never bridges over
/// a sharp crater/ramp crease.
const DIAGONAL_CREASE_LOCK_DELTA: f32 = 0.25;

fn cubic_midpoint(a: f32, b: f32, c: f32, d: f32) -> f32 {
    // Catmull-Rom at t = 1/2.
    (9.0 * (b + c) - (a + d)) * (1.0 / 16.0)
}

struct BakedBucket {
    mesh: MeshAccumulator,
    tangents: Vec<[f32; 4]>,
    colors: Vec<[f32; 4]>,
}

impl BakedBucket {
    fn with_capacity(cells: usize) -> Self {
        let vertices = cells * 9;
        Self {
            mesh: MeshAccumulator {
                positions: Vec::with_capacity(vertices),
                normals: Vec::with_capacity(vertices),
                uvs: Vec::with_capacity(vertices),
                indices: Vec::with_capacity(cells * 24),
            },
            tangents: Vec::with_capacity(vertices),
            colors: Vec::with_capacity(vertices),
        }
    }

    fn into_mesh(self, include_vertex_colors: bool) -> Mesh {
        let mut mesh = self.mesh.with_tangents(self.tangents);
        if include_vertex_colors {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        }
        mesh
    }
}

struct SmoothTerrain {
    cells: usize,
    stride: usize,
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    min_y: f32,
}

impl SmoothTerrain {
    fn new(msa: &MsaLevel, mrm: &MrmTerrain, baker: &ArenaRtBaker) -> Self {
        let cells = baker.cells_per_tile();
        let width = GRID_TILES * cells;
        let stride = width * 2 + 1;
        let step = TILE_SIZE / cells as f32;
        let mut positions = vec![Vec3::ZERO; stride * stride];
        let mut locked = vec![false; stride * stride];
        let mut road_vertex = vec![false; stride * stride];
        let mut road_cells = vec![false; width * width];
        let mut road_margin_cells = vec![false; width * width];
        let mut cliff_cells = vec![false; width * width];

        // Mark the full width of each retail spline (including the gaps
        // between consecutive 2 m samples), even on unpaved dirt tracks.
        // Also lock a +2 m shoulder margin so terrain right beside a curb can
        // never bulge over the 0.04 m road overlay.
        for road in &msa.roads {
            let radius = road.lanes.max(1) as f32 * 2.5;
            let margin_radius = radius + 2.0;
            let cell = |x: f32| ((x / step) as usize).min(width - 1);
            for segment in &road.segments {
                for pair in road_samples(segment).windows(2) {
                    let lo = pair[0].min(pair[1]);
                    let hi = pair[0].max(pair[1]);
                    for z in cell(lo.z - radius)..=cell(hi.z + radius) {
                        for x in cell(lo.x - radius)..=cell(hi.x + radius) {
                            road_cells[z * width + x] = true;
                        }
                    }
                    for z in cell(lo.z - margin_radius)..=cell(hi.z + margin_radius) {
                        for x in cell(lo.x - margin_radius)..=cell(hi.x + margin_radius) {
                            road_margin_cells[z * width + x] = true;
                        }
                    }
                }
            }
        }

        let paved: Vec<_> = mrm
            .textures
            .iter()
            .map(|t| GroundFinish::from_texture(&t.name, false) == GroundFinish::PAVED)
            .collect();
        let mut min_y = f32::INFINITY;
        for z in 0..width {
            for x in 0..width {
                let Some(tile) = mrm.tile_at(x / cells, z / cells) else {
                    continue;
                };
                let i = z * width + x;
                let (h, _, has_prop) = baker.cell_data(i);
                let base = (z * stride + x) * 2;
                for (index, y) in [base, base + 2, base + stride * 2, base + stride * 2 + 2]
                    .into_iter()
                    .zip(h)
                {
                    positions[index].y = y;
                }
                let lo = h.into_iter().fold(f32::INFINITY, f32::min);
                let hi = h.into_iter().fold(f32::NEG_INFINITY, f32::max);
                min_y = min_y.min(lo);
                if hi - lo > CLIFF_LOCK_DELTA {
                    cliff_cells[i] = true;
                }
                let quad = (z % cells * 2 / cells) * 2 + x % cells * 2 / cells;
                let road = road_cells[i]
                    || paved
                        .get(tile.texture_indices[quad] as usize)
                        .copied()
                        .unwrap_or(false);
                // Clamping a constant patch always yields the same height.
                if hi == lo
                    || road
                    || road_margin_cells[i]
                    || has_prop
                    || hi - lo > CLIFF_LOCK_DELTA
                {
                    for row in [base, base + stride, base + stride * 2] {
                        for j in row..row + 3 {
                            locked[j] = true;
                            road_vertex[j] |= road;
                        }
                    }
                }
            }
        }

        // Lock the immediate 1-cell rim around steep cliffs/craters (such as
        // Circle of Death's central pit on m10) so Catmull-Rom taps never
        // bulge upward on the flat/sloped rim adjacent to a cliff drop.
        for z in 0..width {
            for x in 0..width {
                if !cliff_cells[z * width + x] {
                    continue;
                }
                let z0 = z.saturating_sub(1);
                let z1 = (z + 1).min(width - 1);
                let x0 = x.saturating_sub(1);
                let x1 = (x + 1).min(width - 1);
                for nz in z0..=z1 {
                    for nx in x0..=x1 {
                        let base = (nz * stride + nx) * 2;
                        for row in [base, base + stride, base + stride * 2] {
                            locked[row..row + 3].fill(true);
                        }
                    }
                }
            }
        }

        // One grid for the whole arena: the adjacent cell sees the same
        // midpoint even when only one of the two cells is locked.
        for z in 0..stride {
            Self::subdivide_row(&mut positions, &locked, baker, z, stride, step);
        }
        let mut normals = vec![Vec3::ZERO; stride * stride];
        for z in 0..width * 2 {
            Self::accumulate_row(&positions, &mut normals, baker, z, stride);
        }
        let mut colors = Vec::with_capacity(positions.len());
        for (i, normal) in normals.iter_mut().enumerate() {
            *normal = normal.normalize_or(Vec3::Y);
            colors.push(baker.sample_vertex_color(positions[i], *normal, road_vertex[i]));
        }
        Self {
            cells,
            stride,
            positions,
            normals,
            colors,
            min_y,
        }
    }

    // Keep the hot row and cell loops separate on WASM. This allows the VM
    // to tier them up during the very first map load.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn subdivide_row(
        positions: &mut [Vec3],
        locked: &[bool],
        baker: &ArenaRtBaker,
        z: usize,
        stride: usize,
        step: f32,
    ) {
        let width = stride / 2;
        for x in 0..stride {
            let i = z * stride + x;
            let (odd_x, odd_z) = (!x.is_multiple_of(2), !z.is_multiple_of(2));
            let y = if !odd_x && !odd_z {
                positions[i].y
            } else {
                let delta = match (odd_x, odd_z) {
                    (true, true) => {
                        if baker.cell_data(z / 2 * width + x / 2).1 {
                            stride + 1
                        } else {
                            stride - 1
                        }
                    }
                    (true, false) => 1,
                    _ => stride,
                };
                let y0 = positions[i - delta].y;
                let y1 = positions[i + delta].y;
                let linear_y = (y0 + y1) * 0.5;
                let diagonal_crease = odd_x && odd_z && {
                    let other_delta = if delta == stride + 1 {
                        stride - 1
                    } else {
                        stride + 1
                    };
                    let other_y =
                        (positions[i - other_delta].y + positions[i + other_delta].y) * 0.5;
                    (linear_y - other_y).abs() > DIAGONAL_CREASE_LOCK_DELTA
                };
                if locked[i] || diagonal_crease {
                    linear_y
                } else {
                    let at = |dx: isize, dz: isize| {
                        let xx = x.saturating_add_signed(dx).min(stride - 1);
                        let zz = z.saturating_add_signed(dz).min(stride - 1);
                        positions[zz * stride + xx].y
                    };
                    let row = |dz| {
                        if odd_x {
                            cubic_midpoint(at(-3, dz), at(-1, dz), at(1, dz), at(3, dz))
                        } else {
                            at(0, dz)
                        }
                    };
                    let height = if odd_z {
                        cubic_midpoint(row(-3), row(-1), row(1), row(3))
                    } else {
                        row(0)
                    };
                    height.clamp(y0.min(y1), y0.max(y1)).clamp(
                        linear_y - MAX_SMOOTH_HEIGHT_OFFSET,
                        linear_y + MAX_SMOOTH_HEIGHT_OFFSET,
                    )
                }
            };
            positions[i] = Vec3::new(x as f32 * step * 0.5, y, z as f32 * step * 0.5);
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn accumulate_row(
        positions: &[Vec3],
        normals: &mut [Vec3],
        baker: &ArenaRtBaker,
        z: usize,
        stride: usize,
    ) {
        let width = stride / 2;
        for x in 0..width * 2 {
            let diag = baker.cell_data(z / 2 * width + x / 2).1;
            let indices = quad_indices(z * stride + x, stride, diag);
            for &[a, b, c] in indices.as_chunks::<3>().0 {
                // Keep the cross product unnormalized to weight by area.
                let face = (positions[b] - positions[a]).cross(positions[c] - positions[a]);
                normals[a] += face;
                normals[b] += face;
                normals[c] += face;
            }
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn prepare_mesh_heap(&self) {
        // On the first arena, growing WASM memory separately for hundreds of
        // chunk buffers can take longer than the entire bake. Ask dlmalloc for
        // their combined capacity once, then immediately return the untouched
        // block for reuse by the individual Bevy Vecs. This is only a hint:
        // fragmented heaps can still satisfy the smaller allocations.
        static FIRST_ARENA: std::sync::Once = std::sync::Once::new();
        FIRST_ARENA.call_once(|| {
            let cells = (GRID_TILES * self.cells).pow(2);
            let vertex_bytes = size_of::<[f32; 3 + 3 + 2 + 4 + 4]>();
            let bytes = cells * (9 * vertex_bytes + 24 * size_of::<u32>());
            let mut block = Vec::<u8>::new();
            if block.try_reserve_exact(bytes).is_ok() {
                drop(std::hint::black_box(block));
            }
        });
    }

    fn chunk(
        &self,
        mrm: &MrmTerrain,
        tx: usize,
        tz: usize,
        size: usize,
    ) -> BTreeMap<i32, BakedBucket> {
        // Group first to allocate each output buffer exactly once. Growing
        // six Vecs per material repeatedly is costly on a cold WASM heap.
        let mut groups = BTreeMap::<i32, Vec<_>>::new();
        let n = self.cells;
        for z in tz..(tz + size).min(GRID_TILES) {
            for x in tx..(tx + size).min(GRID_TILES) {
                let Some(tile) = mrm.tile_at(x, z) else {
                    continue;
                };
                for cz in 0..n {
                    for cx in 0..n {
                        let quad = cz * 2 / n * 2 + cx * 2 / n;
                        let group = groups.entry(tile.texture_indices[quad]).or_default();
                        let start = ((z * n + cz) * self.stride + x * n + cx) * 2;
                        group.push((tile, quad, cz * n + cx, start));
                    }
                }
            }
        }
        groups
            .into_iter()
            .map(|(texture, group)| {
                let mut bucket = BakedBucket::with_capacity(group.len());
                for (tile, quad, cell, start) in group {
                    self.write_cell(&mut bucket, tile, quad, cell, start);
                }
                (texture, bucket)
            })
            .collect()
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn write_cell(
        &self,
        bucket: &mut BakedBucket,
        tile: &MrmTile,
        quad: usize,
        cell: usize,
        start: usize,
    ) {
        let base = bucket.mesh.positions.len();
        let diag = tile.diagonal_mask & (1 << (cell)) != 0;
        let flip_u = tile.tex_flip_u & (1 << quad) != 0;
        let flip_v = tile.tex_flip_v & (1 << quad) != 0;
        let uv = |u, v| transform_quad_uv(u, v, flip_u, flip_v, tile.tex_rotations[quad]);
        // The UV transform is orthogonal. Its first row gives the
        // XZ direction of increasing U, shared by all eight triangles.
        let du = uv(0.0, 0.0)[0];
        let tx = uv(1.0, 0.0)[0] - du;
        let tz = uv(0.0, 1.0)[0] - du;
        let hand = if flip_u ^ flip_v { 1.0 } else { -1.0 };
        // Keep nine indexed vertices per original UV island.
        for v in 0..3 {
            for u in 0..3 {
                let i = start + v * self.stride + u;
                bucket.mesh.positions.push(self.positions[i].to_array());
                let n = self.normals[i];
                bucket.mesh.normals.push(n.to_array());
                bucket.colors.push(self.colors[i]);
                bucket.mesh.uvs.push(uv(u as f32 * 0.5, v as f32 * 0.5));
                let tangent =
                    Vec3::new(tx * n.y, -tx * n.x - tz * n.z, tz * n.y).normalize_or(Vec3::X);
                bucket.tangents.push(tangent.extend(hand).to_array());
            }
        }
        for child in [0, 1, 3, 4] {
            bucket
                .mesh
                .indices
                .extend(quad_indices(base + child, 3, diag).map(|i| i as u32));
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_terrain_and_roads(
    commands: &mut Commands,
    parent: Entity,
    msa: &MsaLevel,
    mrm: &MrmTerrain,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cfg: &I82RenderConfig,
) -> RenderResult<TerrainSpawnStats> {
    let baker = cfg.raytraced_bake.then(|| {
        let props = crate::scene::collect_static_props(
            msa,
            vfs,
            &mut Default::default(),
            &mut Default::default(),
        );
        ArenaRtBaker::new(
            msa,
            mrm,
            props,
            crate::sky::ground_albedo(msa, Some(mrm), vfs),
        )
    });
    spawn_terrain_with_baker(
        commands,
        parent,
        msa,
        mrm,
        vfs,
        textures,
        meshes,
        materials,
        images,
        cfg,
        baker.as_ref(),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_terrain_with_baker(
    commands: &mut Commands,
    parent: Entity,
    msa: &MsaLevel,
    mrm: &MrmTerrain,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cfg: &I82RenderConfig,
    baker: Option<&ArenaRtBaker>,
) -> RenderResult<TerrainSpawnStats> {
    let mut stats = TerrainSpawnStats::default();

    // Terrain material plus whether its meshes need the parallax tangent convention.
    let mut terrain_mats: Vec<(Handle<StandardMaterial>, bool)> =
        Vec::with_capacity(mrm.textures.len());
    let textured_relief = cfg.enhanced_lighting || cfg.realism.pbr_materials;
    for tex in &mrm.textures {
        let base_tex = textures
            .load(&tex.name, TextureRole::Terrain, vfs, images)
            .map(|(h, _)| h);
        let finish = if textured_relief {
            GroundFinish::from_texture(&tex.name, false)
        } else {
            // Retail R3: Classic terrain is pure diffuse (reflectance 0.0, roughness 1.0) so
            // `.msa` reflection cubemaps shine strictly on vehicles.
            GroundFinish {
                roughness: 1.0,
                reflectance: 0.0,
                relief: 0.0,
            }
        };
        let normal_tex =
            textures.load_normal_map(&tex.name, TextureRole::Terrain, finish.relief, vfs, images);
        let mut mat = StandardMaterial {
            base_color: if base_tex.is_some() {
                Color::WHITE
            } else {
                Color::srgb(0.62, 0.54, 0.42)
            },
            base_color_texture: base_tex,
            normal_map_texture: normal_tex,
            perceptual_roughness: finish.roughness,
            reflectance: finish.reflectance,
            metallic: 0.0,
            ..default()
        };
        let flip = textures
            .load_surface_maps(
                &tex.name,
                TextureRole::Terrain,
                SurfaceClass::from_ground(&tex.name, false),
                vfs,
                images,
            )
            .is_some_and(|maps| maps.apply(&mut mat));
        terrain_mats.push((materials.add(mat), flip));
    }
    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.54, 0.42),
        perceptual_roughness: if textured_relief { 0.92 } else { 1.0 },
        reflectance: if textured_relief { 0.1 } else { 0.0 },
        metallic: 0.0,
        ..default()
    });

    let chunk_tiles = cfg.terrain_chunk_tiles.clamp(4, GRID_TILES);
    let mut min_terrain_y = f32::INFINITY;

    let smooth = baker.map(|b| SmoothTerrain::new(msa, mrm, b));
    #[cfg(target_arch = "wasm32")]
    if let Some(grid) = &smooth {
        grid.prepare_mesh_heap();
    }
    let (_, fog_max, clip_plane) = crate::effective_fog_range(&msa.world, cfg);
    let terrain_vis_end = fog_max.max(clip_plane) * cfg.realism.reach() * crate::side_reach(cfg);
    let mut fine_ground = crate::outdoor::surface::GroundArt::for_arena(cfg, &msa.world);
    let skins: Vec<_> = mrm
        .textures
        .iter()
        .map(|t| fine_ground.as_mut()?.skin(&t.name, None, vfs, images))
        .collect();
    let fading = crate::ground_fade::FadingGround::for_arena(&msa.world, cfg);
    let mut tz = 0;
    while tz < GRID_TILES {
        let mut tx = 0;
        while tx < GRID_TILES {
            let mut spawn_bucket = |tex_idx: i32, mut mesh: Mesh, tris: usize| {
                stats.triangle_count += tris;
                let (mat_handle, flip) = if tex_idx >= 0 && (tex_idx as usize) < terrain_mats.len()
                {
                    terrain_mats[tex_idx as usize].clone()
                } else {
                    (fallback_mat.clone(), false)
                };
                if flip {
                    flip_tangent_handedness(&mut mesh);
                }
                let half = match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
                    Some(VertexAttributeValues::Float32x3(p)) => half_diagonal(p.iter().copied()),
                    _ => 0.0,
                };
                let mesh_handle = meshes.add(mesh);
                let mut chunk = commands.spawn((
                    Mesh3d(mesh_handle),
                    MeshMaterial3d(mat_handle),
                    Transform::IDENTITY,
                    hidden_beyond(terrain_vis_end, half),
                    ChildOf(parent),
                ));
                if let Some(fading) = fading {
                    chunk.insert(fading);
                }
                if let Some(Some(skin)) = usize::try_from(tex_idx).ok().and_then(|i| skins.get(i)) {
                    chunk.insert(skin.clone());
                }
            };
            if let Some(grid) = &smooth {
                let buckets = grid.chunk(mrm, tx, tz, chunk_tiles);
                min_terrain_y = min_terrain_y.min(grid.min_y);
                stats.chunk_count += usize::from(!buckets.is_empty());
                for (tex_idx, bucket) in buckets {
                    let tris = bucket.mesh.triangle_count();
                    spawn_bucket(tex_idx, bucket.into_mesh(!cfg.hardware_raytracing), tris);
                }
            } else {
                let (buckets, chunk_min_y) = build_terrain_chunk_buckets(mrm, tx, tz, chunk_tiles);
                min_terrain_y = min_terrain_y.min(chunk_min_y);
                stats.chunk_count += usize::from(!buckets.is_empty());
                for (tex_idx, acc) in buckets {
                    let tris = acc.triangle_count();
                    if tris > 0 {
                        let mesh = if textured_relief {
                            acc.into_mesh::<true>()
                        } else {
                            acc.into_mesh::<false>()
                        };
                        spawn_bucket(tex_idx, mesh, tris);
                    }
                }
            }
            tx += chunk_tiles;
        }
        tz += chunk_tiles;
    }

    let mut road_mat_cache: std::collections::HashMap<String, (Handle<StandardMaterial>, bool)> =
        std::collections::HashMap::new();
    for road in &msa.roads {
        let Some(mut road_mesh) = build_road_mesh(road, mrm) else {
            continue;
        };
        let road_key = road.filename.to_ascii_lowercase();
        let (mat, flip) = if let Some(cached) = road_mat_cache.get(&road_key) {
            cached.clone()
        } else {
            let finish = if textured_relief {
                GroundFinish::from_texture(&road.filename, true)
            } else {
                GroundFinish {
                    roughness: 1.0,
                    reflectance: 0.0,
                    relief: 0.0,
                }
            };
            let role = if textures.world_filtering() {
                TextureRole::Road
            } else {
                TextureRole::Terrain
            };
            let road_tex = textures
                .load(&road.filename, role, vfs, images)
                .map(|(h, _)| h);
            let road_normal =
                textures.load_normal_map(&road.filename, role, finish.relief, vfs, images);
            let mut mat = StandardMaterial {
                base_color: if road_tex.is_some() {
                    Color::WHITE
                } else {
                    Color::srgb(0.24, 0.24, 0.26)
                },
                base_color_texture: road_tex,
                normal_map_texture: road_normal,
                perceptual_roughness: finish.roughness,
                reflectance: finish.reflectance,
                metallic: 0.0,
                ..default()
            };
            let flip = textures
                .load_surface_maps(
                    &road.filename,
                    role,
                    SurfaceClass::from_ground(&road.filename, true),
                    vfs,
                    images,
                )
                .is_some_and(|maps| maps.apply(&mut mat));
            let entry = (materials.add(mat), flip);
            road_mat_cache.insert(road_key, entry.clone());
            entry
        };
        if flip {
            flip_tangent_handedness(&mut road_mesh);
        }
        let mut road_ent = commands.spawn((
            Mesh3d(meshes.add(road_mesh)),
            MeshMaterial3d(mat),
            Transform::IDENTITY,
            ChildOf(parent),
        ));
        if !cfg.hardware_raytracing {
            road_ent.insert(NotShadowCaster);
        }
        if let Some(fading) = fading {
            road_ent.insert(fading.road());
        }
        if let Some(art) = &mut fine_ground
            && let Some(skin) = art.skin(
                &road.filename,
                Some(road.lanes.max(1) as f32 * 5.0),
                vfs,
                images,
            )
        {
            road_ent.insert(skin);
        }
        stats.road_count += 1;
    }

    // Water surface is spawned once by scene::spawn_arena with AnimatedWater UV scroll
    // (avoiding duplicate coplanar Z-fighting planes at y = msa.water.level).
    stats.water_spawned = msa.water.texture.is_some()
        || msa.water.level > 0.01
        || (min_terrain_y.is_finite() && min_terrain_y < msa.water.level - 0.05);

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    fn smooth_grid_uses_cubic_heights_area_normals_and_indexed_uv_islands() {
        let mut terrain = crate::rt_bake::test_terrain();
        terrain.tiles[0].heights = vec![0, 200, 300, 0, 200, 300, 0, 200, 300];
        terrain.tiles[0].tex_flip_u = 1;
        terrain.tiles[0].tex_rotations[0] = 1;
        terrain.tiles[0].diagonal_mask = 1;
        let mut neighbor = terrain.tiles[0].clone();
        neighbor.heights.fill(300);
        terrain.tiles.push(neighbor);
        let msa = MsaLevel::default();
        let baker = ArenaRtBaker::new(&msa, &terrain, vec![], Vec3::ONE);
        let grid = SmoothTerrain::new(&msa, &terrain, &baker);
        let i = grid.stride + 1;
        // Exact cubic midpoints (0.9375 and 2.58 clamped by MAX_SMOOTH_HEIGHT_OFFSET=0.08)
        assert!((grid.positions[i].y - 0.9375).abs() < 1e-5);
        assert!((grid.positions[i + 2].y - 2.58).abs() < 1e-5);
        assert!((grid.normals[i] - Vec3::new(-0.125, 1.0, 0.0).normalize()).length() < 1e-5);
        let bucket = grid.chunk(&terrain, 0, 0, 1).remove(&0).unwrap();
        assert_eq!(bucket.mesh.positions.len(), 36);
        assert_eq!(bucket.mesh.triangle_count(), 32);
        assert_eq!(&bucket.mesh.indices[..6], &[0, 3, 4, 0, 4, 1]);
        assert_eq!(&bucket.mesh.indices[24..30], &[9, 12, 10, 10, 12, 13]);
        assert_eq!(bucket.mesh.uvs[0], [0.0, 0.0]);
        assert_eq!(bucket.mesh.uvs[4], [0.5, 0.5]);
        for (a, b) in [(2, 9), (5, 12), (8, 15)] {
            assert_eq!(bucket.mesh.positions[a], bucket.mesh.positions[b]);
            assert_eq!(bucket.mesh.normals[a], bucket.mesh.normals[b]);
            assert_eq!(bucket.colors[a], bucket.colors[b]);
        }
        let mesh = bucket.into_mesh(true);
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("missing RT colors")
        };
        assert_eq!(colors.len(), 36);
        assert!(colors.iter().flatten().all(|c| c.is_finite()));
        let Some(VertexAttributeValues::Float32x4(tangents)) =
            mesh.attribute(Mesh::ATTRIBUTE_TANGENT)
        else {
            panic!("missing RT tangents")
        };
        assert!(tangents.iter().flatten().all(|c| c.is_finite()));
        assert_eq!(tangents[0][3], 1.0);
        assert_eq!(tangents[9][3], -1.0);
        let classic = build_terrain_chunk_buckets(&terrain, 0, 0, 1)
            .0
            .remove(&0)
            .unwrap()
            .into_mesh::<false>();
        assert_eq!(classic.count_vertices(), 24);
        assert!(classic.attribute(Mesh::ATTRIBUTE_COLOR).is_none());
    }

    #[test]
    fn spline_and_cliff_locks_follow_the_retail_diagonal_without_cracks() {
        let mut terrain = crate::rt_bake::test_terrain();
        let mut msa = MsaLevel::default();
        msa.roads.push(RoadDef {
            lanes: 1,
            segments: vec![RoadSegment::Straight([
                Vec3::new(2.0, 0.0, 8.0),
                Vec3::new(10.0, 0.0, 8.0),
            ])],
            ..default()
        });
        terrain.tiles[0].heights = vec![0, 400, 0, 400, 0, 1200, 0, 0, 0];
        for diagonal in [0, 3] {
            terrain.tiles[0].diagonal_mask = diagonal;
            let baker = ArenaRtBaker::new(&msa, &terrain, vec![], Vec3::ONE);
            let grid = SmoothTerrain::new(&msa, &terrain, &baker);
            for z in 0..3 {
                for x in 0..4 {
                    let p = grid.positions[z * grid.stride + x];
                    let original = terrain.sample_height(p.x, p.z).unwrap();
                    assert!((p.y - original).abs() < 1e-4, "{p:?} vs {original}");
                }
            }
        }
    }

    #[test]
    fn retail_ground_finishes_distinguish_snow_asphalt_and_dirt() {
        assert_eq!(
            GroundFinish::from_texture("tsw_sw00.bmp", false).roughness,
            0.78
        );
        assert_eq!(
            GroundFinish::from_texture("LVZ4LNRD.BMP", false).roughness,
            0.58
        );
        assert_eq!(
            GroundFinish::from_texture("tkyddy00.bmp", false).relief,
            2.6
        );
        assert_eq!(
            GroundFinish::from_texture("ra42_a42.bmp", true).roughness,
            0.58
        );
        assert_eq!(
            GroundFinish::from_texture("rd22_d22.bmp", true).roughness,
            0.82
        );
    }

    #[test]
    fn terrain_tangents_match_across_nonplanar_diagonal_and_mirrored_uvs() {
        let n = Vec3::new(-0.3, 1.0, 0.2).normalize();
        for flip in [false, true] {
            for rotation in 0..4 {
                let uv = |u, v| transform_quad_uv(u, v, flip, false, rotation);
                let mut acc = MeshAccumulator::default();
                acc.push_triangle(
                    Vec3::ZERO,
                    n,
                    uv(0.0, 0.0),
                    Vec3::Z,
                    n,
                    uv(0.0, 1.0),
                    Vec3::X,
                    n,
                    uv(1.0, 0.0),
                );
                acc.push_triangle(
                    Vec3::X,
                    n,
                    uv(1.0, 0.0),
                    Vec3::Z,
                    n,
                    uv(0.0, 1.0),
                    Vec3::ONE,
                    n,
                    uv(1.0, 1.0),
                );
                let mesh = acc.into_mesh::<true>();
                let Some(bevy::mesh::VertexAttributeValues::Float32x4(t)) =
                    mesh.attribute(Mesh::ATTRIBUTE_TANGENT)
                else {
                    panic!("missing terrain tangents")
                };
                assert_eq!(t[2], t[3]);
                assert_eq!(t[1], t[4]);
                assert_eq!(t[0][3], if flip { 1.0 } else { -1.0 });
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn terrain_triangles_have_upward_ccw_winding() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let mrm = MrmTerrain::parse(&vfs.read_bytes("m10.mrm").unwrap()).unwrap();
        let msa = parse_msa(&decode_i82_text(&vfs.read_bytes("m10.msa").unwrap())).unwrap();

        let (buckets, _) = build_terrain_chunk_buckets(&mrm, 48, 64, 16);
        assert!(!buckets.is_empty());
        for acc in buckets.values() {
            for tri in acc.indices.as_chunks::<3>().0 {
                let a = Vec3::from_array(acc.positions[tri[0] as usize]);
                let b = Vec3::from_array(acc.positions[tri[1] as usize]);
                let c = Vec3::from_array(acc.positions[tri[2] as usize]);
                let normal = (b - a).cross(c - a);
                assert!(normal.y > 0.0, "expected +Y normal, got {normal:?}");
            }
        }

        let road_mesh = build_road_mesh(&msa.roads[0], &mrm).expect("m10 road mesh");
        assert!(road_mesh.count_vertices() > 20);
        // Every road vertex must hug terrain at exact clearance (+0.04m), and >=98% of
        // triangles must stay within [-0.15, +0.20]m at their centroids (no floating bridges).
        if let (Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)), Some(Indices::U32(idx))) = (
            road_mesh.attribute(Mesh::ATTRIBUTE_POSITION),
            road_mesh.indices(),
        ) {
            for p in pos {
                if let Some(gh) = mrm.sample_height(p[0], p[2]) {
                    let lift = p[1] - gh;
                    assert!(
                        (0.035..=0.045).contains(&lift),
                        "m10 road vertex detached at ({:.1},{:.1}): lift={lift:.4}m",
                        p[0],
                        p[2]
                    );
                }
            }
            let mut total = 0usize;
            let mut tight = 0usize;
            for tri in idx.chunks_exact(3) {
                let c = (Vec3::from_array(pos[tri[0] as usize])
                    + Vec3::from_array(pos[tri[1] as usize])
                    + Vec3::from_array(pos[tri[2] as usize]))
                    / 3.0;
                if let Some(gh) = mrm.sample_height(c.x, c.z) {
                    total += 1;
                    let lift = c.y - gh;
                    if (-0.15..=0.20).contains(&lift) {
                        tight += 1;
                    }
                }
            }
            let frac = tight as f32 / total.max(1) as f32;
            assert!(
                frac >= 0.98,
                "expected >=98% of m10 road triangles to hug terrain tightly, got {:.1}% ({tight}/{total})",
                frac * 100.0
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn smooth_terrain_never_bulges_above_m10_physics_surface() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for arena in ["m10", "m05", "m01"] {
            let mrm = MrmTerrain::parse(&vfs.read_bytes(&format!("{arena}.mrm")).unwrap()).unwrap();
            let msa = parse_msa(&decode_i82_text(
                &vfs.read_bytes(&format!("{arena}.msa")).unwrap(),
            ))
            .unwrap();
            let props = crate::scene::collect_static_props(
                &msa,
                &vfs,
                &mut Default::default(),
                &mut Default::default(),
            );
            let baker = ArenaRtBaker::new(
                &msa,
                &mrm,
                props,
                crate::sky::ground_albedo(&msa, Some(&mrm), &vfs),
            );
            let grid = SmoothTerrain::new(&msa, &mrm, &baker);
            let mut max_pos = 0.0_f32;
            let mut max_neg = 0.0_f32;
            for p in &grid.positions {
                if let Some(orig) = mrm.sample_height(p.x, p.z) {
                    let delta = p.y - orig;
                    max_pos = max_pos.max(delta);
                    max_neg = max_neg.min(delta);
                    assert!(
                        delta.abs() <= MAX_SMOOTH_HEIGHT_OFFSET + 1e-3,
                        "{arena}: smooth terrain vertex at ({:.1}, {:.1}) deviates by {delta:+.4}m from MRM physics surface ({orig:.2}m vs {:.2}m)",
                        p.x,
                        p.z,
                        p.y
                    );
                }
            }
            assert!(
                max_pos <= MAX_SMOOTH_HEIGHT_OFFSET + 1e-3
                    && max_neg >= -(MAX_SMOOTH_HEIGHT_OFFSET + 1e-3),
                "{arena}: unexpected deviation range [{max_neg:+.4}, {max_pos:+.4}]"
            );
        }
    }
}
