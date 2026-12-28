use std::collections::BTreeMap;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use i82_formats::ascii::{MsaLevel, RoadDef, RoadSegment};
use i82_formats::mrm::{GRID_TILES, HEIGHT_SCALE, MrmTerrain, TILE_SIZE};
use i82_vfs::VfsProvider;

use crate::texture::{TextureCache, TextureRole};
use crate::{I82RenderConfig, RenderResult};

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

fn build_road_mesh(road: &RoadDef, mrm: &MrmTerrain) -> Option<Mesh> {
    // Retail DLL 0x100a5975: full road width is lanes * 5.0 m
    let half_width = (road.lanes.max(1) as f32 * 5.0) * 0.5;
    let width = half_width * 2.0;
    const CROSS_STEPS: usize = 4; // 4 cross-width strips hug banked slopes & tile diagonals
    const ROAD_CLEARANCE_Y: f32 = 0.04;
    type RoadSample = (Vec3, Vec3, f32);
    type RoadRow = (Vec<RoadSample>, f32);
    let mut acc = MeshAccumulator::default();

    for seg in &road.segments {
        let samples: Vec<Vec3> = match seg {
            RoadSegment::Curved(ctrl) => {
                let chord = (ctrl[1] - ctrl[0]).length()
                    + (ctrl[2] - ctrl[1]).length()
                    + (ctrl[3] - ctrl[2]).length();
                let steps = ((chord / 2.0).ceil() as usize).clamp(16, 192);
                (0..=steps)
                    .map(|i| eval_cubic_bezier(ctrl, i as f32 / steps as f32))
                    .collect()
            }
            RoadSegment::Straight(pts) => {
                let len = (pts[1] - pts[0]).length();
                let steps = ((len / 2.0).ceil() as usize).clamp(4, 192);
                (0..=steps)
                    .map(|i| pts[0].lerp(pts[1], i as f32 / steps as f32))
                    .collect()
            }
        };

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
                    let tri_n = (cl - pl).cross(pr - pl);
                    if tri_n.y >= 0.0 {
                        acc.push_triangle(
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
                        acc.push_triangle(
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
                    } else {
                        acc.push_triangle(
                            pl,
                            pln,
                            [ul, pv],
                            pr,
                            prn,
                            [ur, pv],
                            cl,
                            cln,
                            [ul, v_coord],
                        );
                        acc.push_triangle(
                            pr,
                            prn,
                            [ur, pv],
                            cr,
                            crn,
                            [ur, v_coord],
                            cl,
                            cln,
                            [ul, v_coord],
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

#[derive(Clone, Copy)]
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
    const SNOW: Self = Self {
        roughness: 0.35,
        reflectance: 0.46,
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
            b"SB" | b"SF" | b"SL" | b"SM" | b"SN" | b"SR" | b"SS" | b"SW" => Self::SNOW,
            _ => Self::EARTH,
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
    let mut stats = TerrainSpawnStats::default();

    let mut terrain_mats: Vec<Handle<StandardMaterial>> = Vec::with_capacity(mrm.textures.len());
    for tex in &mrm.textures {
        let base_tex = textures
            .load(&tex.name, TextureRole::Terrain, vfs, images)
            .map(|(h, _)| h);
        let finish = if cfg.enhanced_lighting {
            GroundFinish::from_texture(&tex.name, false)
        } else {
            GroundFinish {
                roughness: 0.92,
                reflectance: 0.1,
                relief: 0.0,
            }
        };
        let normal_tex =
            textures.load_normal_map(&tex.name, TextureRole::Terrain, finish.relief, vfs, images);
        let mat = materials.add(StandardMaterial {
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
        });
        terrain_mats.push(mat);
    }
    let fallback_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.54, 0.42),
        perceptual_roughness: 0.92,
        reflectance: 0.1,
        metallic: 0.0,
        ..default()
    });

    let chunk_tiles = cfg.terrain_chunk_tiles.clamp(4, GRID_TILES);
    let mut min_terrain_y = f32::INFINITY;

    let mut tz = 0;
    while tz < GRID_TILES {
        let mut tx = 0;
        while tx < GRID_TILES {
            let (buckets, chunk_min_y) = build_terrain_chunk_buckets(mrm, tx, tz, chunk_tiles);
            min_terrain_y = min_terrain_y.min(chunk_min_y);
            if !buckets.is_empty() {
                stats.chunk_count += 1;
            }
            for (tex_idx, acc) in buckets {
                let tris = acc.triangle_count();
                if tris == 0 {
                    continue;
                }
                stats.triangle_count += tris;
                let mesh_handle = meshes.add(if cfg.enhanced_lighting {
                    acc.into_mesh::<true>()
                } else {
                    acc.into_mesh::<false>()
                });
                let mat_handle = if tex_idx >= 0 && (tex_idx as usize) < terrain_mats.len() {
                    terrain_mats[tex_idx as usize].clone()
                } else {
                    fallback_mat.clone()
                };
                commands.spawn((
                    Mesh3d(mesh_handle),
                    MeshMaterial3d(mat_handle),
                    Transform::IDENTITY,
                    ChildOf(parent),
                ));
            }
            tx += chunk_tiles;
        }
        tz += chunk_tiles;
    }

    for road in &msa.roads {
        let Some(road_mesh) = build_road_mesh(road, mrm) else {
            continue;
        };
        let finish = if cfg.enhanced_lighting {
            GroundFinish::from_texture(&road.filename, true)
        } else {
            GroundFinish {
                roughness: 0.85,
                reflectance: 0.15,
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
        let mat = materials.add(StandardMaterial {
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
        });
        commands.spawn((
            Mesh3d(meshes.add(road_mesh)),
            MeshMaterial3d(mat),
            NotShadowCaster,
            Transform::IDENTITY,
            ChildOf(parent),
        ));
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
    fn retail_ground_finishes_distinguish_snow_asphalt_and_dirt() {
        assert_eq!(
            GroundFinish::from_texture("tsw_sw00.bmp", false).roughness,
            0.35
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
}
