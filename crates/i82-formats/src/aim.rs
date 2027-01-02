use std::cmp::Ordering;
use std::collections::BinaryHeap;

use serde::{Deserialize, Serialize};

use crate::{FormatError, Result};

const FORMAT_NAME: &str = "aim";
const AIM_MAGIC: &[u8; 10] = b"version:2\0";
const VERTEX_STRIDE: usize = 12;
const TRI_RECORD_SIZE: usize = 100;
const EXPECTED_NUM_EDGES: u32 = 3;

const MIN_TRAVERSAL_COST: f32 = 0.5;
const MAX_TRAVERSAL_COST: f32 = 8.0;

const SAME_LAYER_Y_THRESHOLD: f32 = 4.0;
const SAME_LAYER_Y_WEIGHT: f32 = 1.5;
const CROSS_LAYER_Y_WEIGHT: f32 = 4.0;
const CROSS_LAYER_PENALTY: f32 = 64.0;

const SIMPLIFY_MAX_DEVIATION_SQ: f32 = 0.5 * 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AimEdge {
    pub v_start: u32,
    pub v_end: u32,
    pub neighbor_tri: i32,
    pub edge_flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AimTri {
    pub tri_flags: u32,
    pub normal: [f32; 3],
    pub plane_d: f32,
    pub centroid: [f32; 3],
    pub verts: [u32; 3],
    pub edges: [AimEdge; 3],
    pub traversal_cost: f32,
}

#[derive(Debug, Clone)]
struct SpatialGrid {
    min_x: f32,
    min_z: f32,
    cell_size: f32,
    cols: usize,
    rows: usize,
    buckets: Vec<Vec<u32>>,
}

impl SpatialGrid {
    fn build(vertices: &[[f32; 3]], tris: &[AimTri]) -> Self {
        if tris.is_empty() || vertices.is_empty() {
            return Self {
                min_x: 0.0,
                min_z: 0.0,
                cell_size: 32.0,
                cols: 0,
                rows: 0,
                buckets: Vec::new(),
            };
        }

        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_z = f32::INFINITY;
        let mut max_z = f32::NEG_INFINITY;

        for tri in tris {
            for &vi in &tri.verts {
                let v = vertices[vi as usize];
                min_x = min_x.min(v[0]);
                max_x = max_x.max(v[0]);
                min_z = min_z.min(v[2]);
                max_z = max_z.max(v[2]);
            }
        }

        if !min_x.is_finite() || !max_x.is_finite() || !min_z.is_finite() || !max_z.is_finite() {
            return Self {
                min_x: 0.0,
                min_z: 0.0,
                cell_size: 32.0,
                cols: 0,
                rows: 0,
                buckets: Vec::new(),
            };
        }

        let span_x = (max_x - min_x).max(1.0);
        let span_z = (max_z - min_z).max(1.0);
        let cell_size = (span_x.max(span_z) / 64.0).clamp(16.0, 64.0);
        let cols = ((span_x / cell_size).ceil() as usize).clamp(1, 128);
        let rows = ((span_z / cell_size).ceil() as usize).clamp(1, 128);
        let mut buckets = vec![Vec::new(); cols * rows];

        for (tri_idx, tri) in tris.iter().enumerate() {
            let v0 = vertices[tri.verts[0] as usize];
            let v1 = vertices[tri.verts[1] as usize];
            let v2 = vertices[tri.verts[2] as usize];

            let t_min_x = v0[0].min(v1[0]).min(v2[0]);
            let t_max_x = v0[0].max(v1[0]).max(v2[0]);
            let t_min_z = v0[2].min(v1[2]).min(v2[2]);
            let t_max_z = v0[2].max(v1[2]).max(v2[2]);

            let cx0 = cell_coord(t_min_x, min_x, cell_size, cols);
            let cx1 = cell_coord(t_max_x, min_x, cell_size, cols);
            let cz0 = cell_coord(t_min_z, min_z, cell_size, rows);
            let cz1 = cell_coord(t_max_z, min_z, cell_size, rows);

            let tri_u32 = tri_idx as u32;
            for cz in cz0..=cz1 {
                let row_base = cz * cols;
                for cx in cx0..=cx1 {
                    buckets[row_base + cx].push(tri_u32);
                }
            }
        }

        Self {
            min_x,
            min_z,
            cell_size,
            cols,
            rows,
            buckets,
        }
    }

    fn is_empty(&self) -> bool {
        self.cols == 0 || self.rows == 0 || self.buckets.is_empty()
    }

    fn cell_for_pos(&self, x: f32, z: f32) -> (usize, usize) {
        (
            cell_coord(x, self.min_x, self.cell_size, self.cols),
            cell_coord(z, self.min_z, self.cell_size, self.rows),
        )
    }

    fn min_dist_sq_outside_ring(&self, x: f32, z: f32, cx: usize, cz: usize, radius: usize) -> f32 {
        let mut min_axis = f32::INFINITY;

        if cx > radius {
            let left_edge = self.min_x + (cx - radius) as f32 * self.cell_size;
            min_axis = min_axis.min((x - left_edge).max(0.0));
        }
        if cx + radius + 1 < self.cols {
            let right_edge = self.min_x + (cx + radius + 1) as f32 * self.cell_size;
            min_axis = min_axis.min((right_edge - x).max(0.0));
        }
        if cz > radius {
            let top_edge = self.min_z + (cz - radius) as f32 * self.cell_size;
            min_axis = min_axis.min((z - top_edge).max(0.0));
        }
        if cz + radius + 1 < self.rows {
            let bottom_edge = self.min_z + (cz + radius + 1) as f32 * self.cell_size;
            min_axis = min_axis.min((bottom_edge - z).max(0.0));
        }

        if min_axis.is_finite() {
            min_axis * min_axis
        } else {
            f32::INFINITY
        }
    }
}

#[derive(Debug, Clone)]
pub struct AimNavMesh {
    pub vertices: Vec<[f32; 3]>,
    pub tris: Vec<AimTri>,
    grid: SpatialGrid,
    min_cost_factor: f32,
}

impl AimNavMesh {
    /// Parses a 1999 Interstate '82 `version:2` `.aim` 3D navigation mesh.
    ///
    /// Rejects invalid headers, truncated records, invalid edge counts,
    /// out-of-bounds vertex/neighbor references, and trailing garbage bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < AIM_MAGIC.len() {
            return Err(FormatError::UnexpectedEof {
                offset: 0,
                needed: AIM_MAGIC.len(),
                len: bytes.len(),
            });
        }
        if &bytes[..AIM_MAGIC.len()] != AIM_MAGIC {
            return Err(FormatError::InvalidMagic {
                expected: "version:2\\0".to_string(),
                actual: String::from_utf8_lossy(&bytes[..AIM_MAGIC.len()]).into_owned(),
            });
        }

        let mut offset = AIM_MAGIC.len();
        let n_verts = read_u32_le(bytes, &mut offset)? as usize;

        let verts_byte_len =
            n_verts
                .checked_mul(VERTEX_STRIDE)
                .ok_or_else(|| FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!("vertex count overflow: {n_verts}"),
                })?;
        let tris_count_offset =
            offset
                .checked_add(verts_byte_len)
                .ok_or_else(|| FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!("vertex table offset overflow for {n_verts} vertices"),
                })?;
        if tris_count_offset > bytes.len() {
            return Err(FormatError::UnexpectedEof {
                offset,
                needed: verts_byte_len,
                len: bytes.len(),
            });
        }

        let mut vertices = Vec::with_capacity(n_verts);
        for _ in 0..n_verts {
            let x = read_f32_le_unchecked(bytes, offset);
            let y = read_f32_le_unchecked(bytes, offset + 4);
            let z = read_f32_le_unchecked(bytes, offset + 8);
            vertices.push([x, y, z]);
            offset += VERTEX_STRIDE;
        }

        let n_tris = read_u32_le(bytes, &mut offset)? as usize;
        let tris_byte_len =
            n_tris
                .checked_mul(TRI_RECORD_SIZE)
                .ok_or_else(|| FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!("triangle count overflow: {n_tris}"),
                })?;
        let expected_len = offset
            .checked_add(tris_byte_len)
            .ok_or_else(|| FormatError::Parse {
                format: FORMAT_NAME,
                message: format!("triangle table offset overflow for {n_tris} triangles"),
            })?;

        if bytes.len() < expected_len {
            return Err(FormatError::UnexpectedEof {
                offset,
                needed: tris_byte_len,
                len: bytes.len(),
            });
        }
        if bytes.len() > expected_len {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "trailing garbage: expected {expected_len} bytes, got {}",
                    bytes.len()
                ),
            });
        }

        let n_verts_u32 = n_verts as u32;
        let mut tris = Vec::with_capacity(n_tris);
        let mut min_cost_factor = 1.0_f32;

        for tri_idx in 0..n_tris {
            let rec = &bytes[offset..offset + TRI_RECORD_SIZE];
            offset += TRI_RECORD_SIZE;

            let num_edges = read_u32_le_unchecked(rec, 0x00);
            if num_edges != EXPECTED_NUM_EDGES {
                return Err(FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!(
                        "triangle {tri_idx} has unsupported num_edges={num_edges} (expected {EXPECTED_NUM_EDGES})"
                    ),
                });
            }

            let tri_flags = read_u32_le_unchecked(rec, 0x04);
            let normal = [
                read_f32_le_unchecked(rec, 0x08),
                read_f32_le_unchecked(rec, 0x0C),
                read_f32_le_unchecked(rec, 0x10),
            ];
            let plane_d = read_f32_le_unchecked(rec, 0x14);
            let centroid = [
                read_f32_le_unchecked(rec, 0x18),
                read_f32_le_unchecked(rec, 0x1C),
                read_f32_le_unchecked(rec, 0x20),
            ];
            let verts = [
                read_u32_le_unchecked(rec, 0x24),
                read_u32_le_unchecked(rec, 0x28),
                read_u32_le_unchecked(rec, 0x2C),
            ];
            for (slot, &vi) in verts.iter().enumerate() {
                if vi >= n_verts_u32 {
                    return Err(FormatError::Parse {
                        format: FORMAT_NAME,
                        message: format!(
                            "triangle {tri_idx} vertex[{slot}]={vi} out of bounds (n_verts={n_verts})"
                        ),
                    });
                }
            }

            let mut edges = [AimEdge {
                v_start: 0,
                v_end: 0,
                neighbor_tri: -1,
                edge_flags: 0,
            }; 3];
            for (e_idx, edge_out) in edges.iter_mut().enumerate() {
                let eo = 0x30 + e_idx * 16;
                let v_start = read_u32_le_unchecked(rec, eo);
                let v_end = read_u32_le_unchecked(rec, eo + 4);
                let neighbor_tri = read_i32_le_unchecked(rec, eo + 8);
                let edge_flags = read_u32_le_unchecked(rec, eo + 12);

                if v_start >= n_verts_u32 || v_end >= n_verts_u32 {
                    return Err(FormatError::Parse {
                        format: FORMAT_NAME,
                        message: format!(
                            "triangle {tri_idx} edge[{e_idx}] vertices ({v_start}, {v_end}) out of bounds (n_verts={n_verts})"
                        ),
                    });
                }
                if neighbor_tri < -1 || (neighbor_tri >= 0 && (neighbor_tri as usize) >= n_tris) {
                    return Err(FormatError::Parse {
                        format: FORMAT_NAME,
                        message: format!(
                            "triangle {tri_idx} edge[{e_idx}] neighbor_tri={neighbor_tri} out of bounds (n_tris={n_tris})"
                        ),
                    });
                }

                *edge_out = AimEdge {
                    v_start,
                    v_end,
                    neighbor_tri,
                    edge_flags,
                };
            }

            let traversal_cost = read_f32_le_unchecked(rec, 0x60);
            min_cost_factor = min_cost_factor.min(effective_traversal_cost(traversal_cost));

            tris.push(AimTri {
                tri_flags,
                normal,
                plane_d,
                centroid,
                verts,
                edges,
                traversal_cost,
            });
        }

        let grid = SpatialGrid::build(&vertices, &tris);
        Ok(Self {
            vertices,
            tris,
            grid,
            min_cost_factor,
        })
    }

    /// The triangles that may lie over or under a place on the map.
    pub fn tris_near(&self, x: f32, z: f32) -> impl Iterator<Item = usize> {
        let cell = (!self.grid.is_empty()).then(|| {
            let (cx, cz) = self.grid.cell_for_pos(x, z);
            self.grid.buckets[cz * self.grid.cols + cx].iter()
        });
        cell.into_iter().flatten().map(|&i| i as usize)
    }

    /// The triangle above or below `pos`, as at `0x10017a20`, else the nearest one. The mesh of
    /// m03 lies metres under the ground, where the nearest in space is uphill and behind.
    fn tri_under(&self, pos: [f32; 3]) -> Option<usize> {
        const GAP: f32 = 10.0;
        let gap = |i: usize| {
            let [a, b, c] = self.tris[i].verts.map(|v| self.vertices[v as usize]);
            let side = |p: [f32; 3], q: [f32; 3]| {
                (q[0] - p[0]) * (pos[2] - p[2]) - (q[2] - p[2]) * (pos[0] - p[0])
            };
            let (wa, wb, wc) = (side(b, c), side(c, a), side(a, b));
            let all = wa + wb + wc;
            let inside =
                (wa >= 0.0 && wb >= 0.0 && wc >= 0.0) || (wa <= 0.0 && wb <= 0.0 && wc <= 0.0);
            (inside && all != 0.0)
                .then(|| ((wa * a[1] + wb * b[1] + wc * c[1]) / all - pos[1]).abs())
        };
        self.tris_near(pos[0], pos[2])
            .filter_map(|i| Some((i, gap(i)?)))
            .filter(|&(_, gap)| gap < GAP)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
            .or_else(|| self.find_nearest_tri(pos))
    }

    /// Finds the nearest navigation triangle to `pos`, preferring triangles on the
    /// matching Y layer so multi-level tunnels/bridges (`m01`, `m04`, `m09`) resolve
    /// to the vehicle's actual floor rather than an overhead or subterranean layer.
    pub fn find_nearest_tri(&self, pos: [f32; 3]) -> Option<usize> {
        if self.tris.is_empty() {
            return None;
        }
        if !pos[0].is_finite() || !pos[1].is_finite() || !pos[2].is_finite() {
            return None;
        }

        if self.grid.is_empty() {
            return self.find_nearest_tri_linear(pos);
        }

        let (cx, cz) = self.grid.cell_for_pos(pos[0], pos[2]);
        let max_radius = self.grid.cols.max(self.grid.rows);

        let mut best_tri: Option<usize> = None;
        let mut best_score = f32::INFINITY;

        for radius in 0..max_radius {
            let x0 = cx.saturating_sub(radius);
            let x1 = (cx + radius).min(self.grid.cols - 1);
            let z0 = cz.saturating_sub(radius);
            let z1 = (cz + radius).min(self.grid.rows - 1);

            if radius == 0 {
                self.scan_bucket(
                    cz * self.grid.cols + cx,
                    pos,
                    &mut best_tri,
                    &mut best_score,
                );
            } else {
                if cz >= radius {
                    let row_base = z0 * self.grid.cols;
                    for x in x0..=x1 {
                        self.scan_bucket(row_base + x, pos, &mut best_tri, &mut best_score);
                    }
                }
                if cz + radius < self.grid.rows {
                    let row_base = z1 * self.grid.cols;
                    for x in x0..=x1 {
                        self.scan_bucket(row_base + x, pos, &mut best_tri, &mut best_score);
                    }
                }
                let inner_z0 = if cz >= radius { z0 + 1 } else { z0 };
                let inner_z1 = if cz + radius < self.grid.rows {
                    z1.saturating_sub(1)
                } else {
                    z1
                };
                if inner_z0 <= inner_z1 {
                    if cx >= radius {
                        for z in inner_z0..=inner_z1 {
                            self.scan_bucket(
                                z * self.grid.cols + x0,
                                pos,
                                &mut best_tri,
                                &mut best_score,
                            );
                        }
                    }
                    if cx + radius < self.grid.cols {
                        for z in inner_z0..=inner_z1 {
                            self.scan_bucket(
                                z * self.grid.cols + x1,
                                pos,
                                &mut best_tri,
                                &mut best_score,
                            );
                        }
                    }
                }
            }

            if best_tri.is_some() {
                let min_outside_sq = self
                    .grid
                    .min_dist_sq_outside_ring(pos[0], pos[2], cx, cz, radius);
                if min_outside_sq >= best_score {
                    break;
                }
            }
        }

        best_tri.or_else(|| self.find_nearest_tri_linear(pos))
    }

    /// Computes a smoothed waypoint path `[start, ..., goal]` over connected navmesh
    /// triangles using A* weighted by `euclidean_dist * traversal_cost.clamp(0.5, 8.0)`.
    ///
    /// Returns an empty `Vec` if the navmesh is empty, endpoints are invalid, no connected
    /// path exists, or `max_expansions` is exhausted before reaching the goal triangle.
    pub fn find_path(
        &self,
        start: [f32; 3],
        goal: [f32; 3],
        max_expansions: usize,
    ) -> Vec<[f32; 3]> {
        let Some(start_tri) = self.tri_under(start) else {
            return Vec::new();
        };
        let Some(goal_tri) = self.tri_under(goal) else {
            return Vec::new();
        };

        if start_tri == goal_tri {
            return vec![start, goal];
        }
        if max_expansions == 0 {
            return Vec::new();
        }

        let n_tris = self.tris.len();
        let goal_centroid = self.tris[goal_tri].centroid;

        let mut g_score = vec![f32::INFINITY; n_tris];
        let mut came_from = vec![u32::MAX; n_tris];
        let mut open = BinaryHeap::new();

        g_score[start_tri] = 0.0;
        let start_h = dist3(self.tris[start_tri].centroid, goal_centroid) * self.min_cost_factor;
        open.push(AStarNode {
            f_score: start_h,
            g_score: 0.0,
            tri: start_tri,
        });

        let mut expansions = 0usize;
        let mut reached = false;

        while let Some(current) = open.pop() {
            if current.g_score > g_score[current.tri] {
                continue;
            }
            if current.tri == goal_tri {
                reached = true;
                break;
            }
            if expansions >= max_expansions {
                break;
            }
            expansions += 1;

            let cur_tri = &self.tris[current.tri];
            let cur_centroid = cur_tri.centroid;

            for edge in &cur_tri.edges {
                if edge.neighbor_tri < 0 {
                    continue;
                }
                let next_idx = edge.neighbor_tri as usize;
                let next_tri = &self.tris[next_idx];
                let step_dist = dist3(cur_centroid, next_tri.centroid);
                let step_cost = step_dist * effective_traversal_cost(next_tri.traversal_cost);
                let tentative_g = current.g_score + step_cost;

                if tentative_g < g_score[next_idx] {
                    g_score[next_idx] = tentative_g;
                    came_from[next_idx] = current.tri as u32;
                    let h = dist3(next_tri.centroid, goal_centroid) * self.min_cost_factor;
                    open.push(AStarNode {
                        f_score: tentative_g + h,
                        g_score: tentative_g,
                        tri: next_idx,
                    });
                }
            }
        }

        if !reached {
            return Vec::new();
        }

        let mut tri_chain = Vec::new();
        let mut cursor = goal_tri;
        tri_chain.push(cursor);
        while cursor != start_tri {
            let prev = came_from[cursor];
            if prev == u32::MAX {
                return Vec::new();
            }
            cursor = prev as usize;
            tri_chain.push(cursor);
        }
        tri_chain.reverse();

        let mut raw_waypoints = Vec::with_capacity(tri_chain.len() + 2);
        raw_waypoints.push(start);
        for &tri_idx in &tri_chain {
            let c = self.tris[tri_idx].centroid;
            if dist3_sq(*raw_waypoints.last().unwrap(), c) > 1e-4 {
                raw_waypoints.push(c);
            }
        }
        if dist3_sq(*raw_waypoints.last().unwrap(), goal) > 1e-4 {
            raw_waypoints.push(goal);
        } else if let Some(last) = raw_waypoints.last_mut() {
            *last = goal;
        }

        smooth_waypoints(&raw_waypoints)
    }

    #[inline]
    fn scan_bucket(
        &self,
        bucket_idx: usize,
        pos: [f32; 3],
        best_tri: &mut Option<usize>,
        best_score: &mut f32,
    ) {
        for &tri_u32 in &self.grid.buckets[bucket_idx] {
            let tri_idx = tri_u32 as usize;
            let score = self.score_tri_for_pos(tri_idx, pos);
            if score < *best_score {
                *best_score = score;
                *best_tri = Some(tri_idx);
            }
        }
    }

    fn find_nearest_tri_linear(&self, pos: [f32; 3]) -> Option<usize> {
        let mut best_tri = None;
        let mut best_score = f32::INFINITY;
        for tri_idx in 0..self.tris.len() {
            let score = self.score_tri_for_pos(tri_idx, pos);
            if score < best_score {
                best_score = score;
                best_tri = Some(tri_idx);
            }
        }
        best_tri
    }

    #[inline]
    fn score_tri_for_pos(&self, tri_idx: usize, pos: [f32; 3]) -> f32 {
        let tri = &self.tris[tri_idx];
        let a = self.vertices[tri.verts[0] as usize];
        let b = self.vertices[tri.verts[1] as usize];
        let c = self.vertices[tri.verts[2] as usize];

        let closest = closest_point_on_triangle(pos, a, b, c);
        let dx = closest[0] - pos[0];
        let dz = closest[2] - pos[2];
        let dxz_sq = dx * dx + dz * dz;
        let dy = (closest[1] - pos[1]).abs();

        if dy <= SAME_LAYER_Y_THRESHOLD {
            let wy = dy * SAME_LAYER_Y_WEIGHT;
            dxz_sq + wy * wy
        } else {
            let wy = dy * CROSS_LAYER_Y_WEIGHT;
            dxz_sq + wy * wy + CROSS_LAYER_PENALTY
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct AStarNode {
    f_score: f32,
    g_score: f32,
    tri: usize,
}

impl PartialEq for AStarNode {
    fn eq(&self, other: &Self) -> bool {
        self.tri == other.tri && self.f_score.to_bits() == other.f_score.to_bits()
    }
}

impl Eq for AStarNode {}

impl Ord for AStarNode {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f_score
            .total_cmp(&self.f_score)
            .then_with(|| self.g_score.total_cmp(&other.g_score))
            .then_with(|| other.tri.cmp(&self.tri))
    }
}

impl PartialOrd for AStarNode {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[inline]
fn effective_traversal_cost(raw: f32) -> f32 {
    if raw.is_finite() {
        raw.clamp(MIN_TRAVERSAL_COST, MAX_TRAVERSAL_COST)
    } else {
        1.0
    }
}

#[inline]
fn cell_coord(val: f32, min_val: f32, cell_size: f32, max_cells: usize) -> usize {
    if max_cells == 0 {
        return 0;
    }
    let idx = ((val - min_val) / cell_size).floor();
    if idx <= 0.0 {
        0
    } else if idx as usize >= max_cells {
        max_cells - 1
    } else {
        idx as usize
    }
}

#[inline]
fn dist3_sq(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    let dz = b[2] - a[2];
    dx * dx + dy * dy + dz * dz
}

#[inline]
fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    dist3_sq(a, b).sqrt()
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn closest_point_on_triangle(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> [f32; 3] {
    let ab = sub3(b, a);
    let ac = sub3(c, a);
    let ap = sub3(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }

    let bp = sub3(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }

    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let denom = d1 - d3;
        let v = if denom.abs() > 1e-12 { d1 / denom } else { 0.0 };
        return [a[0] + v * ab[0], a[1] + v * ab[1], a[2] + v * ab[2]];
    }

    let cp = sub3(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }

    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let denom = d2 - d6;
        let w = if denom.abs() > 1e-12 { d2 / denom } else { 0.0 };
        return [a[0] + w * ac[0], a[1] + w * ac[1], a[2] + w * ac[2]];
    }

    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let denom = (d4 - d3) + (d5 - d6);
        let w = if denom.abs() > 1e-12 {
            (d4 - d3) / denom
        } else {
            0.0
        };
        return [
            b[0] + w * (c[0] - b[0]),
            b[1] + w * (c[1] - b[1]),
            b[2] + w * (c[2] - b[2]),
        ];
    }

    let sum = va + vb + vc;
    if sum.abs() <= 1e-12 {
        return a;
    }
    let denom = 1.0 / sum;
    let v = vb * denom;
    let w = vc * denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

fn smooth_waypoints(raw: &[[f32; 3]]) -> Vec<[f32; 3]> {
    if raw.len() <= 2 {
        return raw.to_vec();
    }

    let mut filtered = Vec::with_capacity(raw.len());
    filtered.push(raw[0]);
    for i in 1..raw.len() - 1 {
        let prev = raw[i - 1];
        let cur = raw[i];
        let next = raw[i + 1];
        filtered.push([
            0.25 * prev[0] + 0.5 * cur[0] + 0.25 * next[0],
            0.25 * prev[1] + 0.5 * cur[1] + 0.25 * next[1],
            0.25 * prev[2] + 0.5 * cur[2] + 0.25 * next[2],
        ]);
    }
    filtered.push(*raw.last().unwrap());

    let mut out = Vec::with_capacity(filtered.len());
    let mut anchor = 0usize;
    out.push(filtered[anchor]);

    while anchor + 1 < filtered.len() {
        let mut furthest = anchor + 1;
        for candidate in (anchor + 2)..filtered.len() {
            let a = filtered[anchor];
            let b = filtered[candidate];
            let mut within_tol = true;
            for &mid in &filtered[(anchor + 1)..candidate] {
                if point_to_segment_dist_sq(mid, a, b) > SIMPLIFY_MAX_DEVIATION_SQ {
                    within_tol = false;
                    break;
                }
            }
            if within_tol {
                furthest = candidate;
            } else {
                break;
            }
        }
        anchor = furthest;
        out.push(filtered[anchor]);
    }

    out
}

fn point_to_segment_dist_sq(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> f32 {
    let ab = sub3(b, a);
    let ap = sub3(p, a);
    let len_sq = dot3(ab, ab);
    if len_sq <= 1e-12 {
        return dist3_sq(p, a);
    }
    let t = (dot3(ap, ab) / len_sq).clamp(0.0, 1.0);
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t, a[2] + ab[2] * t];
    dist3_sq(p, proj)
}

fn read_u32_le(bytes: &[u8], offset: &mut usize) -> Result<u32> {
    let end = offset.checked_add(4).ok_or(FormatError::UnexpectedEof {
        offset: *offset,
        needed: 4,
        len: bytes.len(),
    })?;
    if end > bytes.len() {
        return Err(FormatError::UnexpectedEof {
            offset: *offset,
            needed: 4,
            len: bytes.len(),
        });
    }
    let val = u32::from_le_bytes(bytes[*offset..end].try_into().unwrap());
    *offset = end;
    Ok(val)
}

#[inline]
fn read_u32_le_unchecked(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[inline]
fn read_i32_le_unchecked(bytes: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[inline]
fn read_f32_le_unchecked(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    use super::*;

    fn zfs_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/i82.zfs")
    }

    fn read_zfs_aim_entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
        let archive = fs::read(path).expect("read i82.zfs");
        assert!(archive.len() >= 28 && &archive[0..4] == b"ZFS3");
        let files_per_block = u32::from_le_bytes(archive[12..16].try_into().unwrap()) as usize;
        let mut block_offset = u32::from_le_bytes(archive[24..28].try_into().unwrap()) as usize;

        let mut out = BTreeMap::new();
        while block_offset != 0 {
            let next_offset =
                u32::from_le_bytes(archive[block_offset..block_offset + 4].try_into().unwrap())
                    as usize;
            let mut rec_pos = block_offset + 4;
            for _ in 0..files_per_block {
                if rec_pos + 36 > archive.len() {
                    break;
                }
                let rec = &archive[rec_pos..rec_pos + 36];
                rec_pos += 36;
                if rec[0] == 0 {
                    continue;
                }
                let name_end = rec[..16].iter().position(|&b| b == 0).unwrap_or(16);
                let name = String::from_utf8_lossy(&rec[..name_end]).to_ascii_lowercase();
                if !name.ends_with(".aim") {
                    continue;
                }
                let offset = u32::from_le_bytes(rec[16..20].try_into().unwrap()) as usize;
                let size = u32::from_le_bytes(rec[24..28].try_into().unwrap()) as usize;
                out.insert(name, archive[offset..offset + size].to_vec());
            }
            block_offset = next_offset;
        }
        out
    }

    fn build_synthetic_aim(
        vertices: &[[f32; 3]],
        tris: &[(u32, [u32; 3], [i32; 3], f32)],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(AIM_MAGIC);
        out.extend_from_slice(&(vertices.len() as u32).to_le_bytes());
        for v in vertices {
            for c in v {
                out.extend_from_slice(&c.to_le_bytes());
            }
        }
        out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
        for &(num_edges, v_idx, neighbors, cost) in tris {
            let a = vertices[v_idx[0] as usize];
            let b = vertices[v_idx[1] as usize];
            let c = vertices[v_idx[2] as usize];
            let centroid = [
                (a[0] + b[0] + c[0]) / 3.0,
                (a[1] + b[1] + c[1]) / 3.0,
                (a[2] + b[2] + c[2]) / 3.0,
            ];
            out.extend_from_slice(&num_edges.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&0.0f32.to_le_bytes());
            out.extend_from_slice(&1.0f32.to_le_bytes());
            out.extend_from_slice(&0.0f32.to_le_bytes());
            out.extend_from_slice(&(-a[1]).to_le_bytes());
            for comp in centroid {
                out.extend_from_slice(&comp.to_le_bytes());
            }
            for vi in v_idx {
                out.extend_from_slice(&vi.to_le_bytes());
            }
            let edge_verts = [
                (v_idx[0], v_idx[1]),
                (v_idx[1], v_idx[2]),
                (v_idx[2], v_idx[0]),
            ];
            for e in 0..3 {
                out.extend_from_slice(&edge_verts[e].0.to_le_bytes());
                out.extend_from_slice(&edge_verts[e].1.to_le_bytes());
                out.extend_from_slice(&neighbors[e].to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
            }
            out.extend_from_slice(&cost.to_le_bytes());
        }
        out
    }

    #[test]
    fn reject_malformed_header_truncated_and_trailing_garbage() {
        assert!(matches!(
            AimNavMesh::parse(b"version:2"),
            Err(FormatError::UnexpectedEof { .. })
        ));

        assert!(matches!(
            AimNavMesh::parse(b"version:1\0\0\0\0\0\0\0\0\0"),
            Err(FormatError::InvalidMagic { .. })
        ));

        let valid = build_synthetic_aim(
            &[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
            &[(3, [0, 1, 2], [-1, -1, -1], 1.0)],
        );
        let parsed = AimNavMesh::parse(&valid).expect("valid synthetic aim");
        assert_eq!(parsed.vertices.len(), 3);
        assert_eq!(parsed.tris.len(), 1);

        assert!(matches!(
            AimNavMesh::parse(&valid[..12]),
            Err(FormatError::UnexpectedEof { .. })
        ));
        assert!(matches!(
            AimNavMesh::parse(&valid[..valid.len() - 1]),
            Err(FormatError::UnexpectedEof { .. })
        ));

        let mut with_trailing = valid.clone();
        with_trailing.push(0xAA);
        assert!(matches!(
            AimNavMesh::parse(&with_trailing),
            Err(FormatError::Parse { .. })
        ));

        let bad_edges = build_synthetic_aim(
            &[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
            &[(4, [0, 1, 2], [-1, -1, -1], 1.0)],
        );
        assert!(matches!(
            AimNavMesh::parse(&bad_edges),
            Err(FormatError::Parse { .. })
        ));

        let bad_neighbor = build_synthetic_aim(
            &[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 10.0]],
            &[(3, [0, 1, 2], [5, -1, -1], 1.0)],
        );
        assert!(matches!(
            AimNavMesh::parse(&bad_neighbor),
            Err(FormatError::Parse { .. })
        ));
    }

    #[test]
    fn nearest_tri_prefers_matching_y_layer() {
        let bytes = build_synthetic_aim(
            &[
                [0.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                [0.0, 0.0, 20.0],
                [0.0, 30.0, 0.0],
                [20.0, 30.0, 0.0],
                [0.0, 30.0, 20.0],
            ],
            &[
                (3, [0, 1, 2], [-1, -1, -1], 1.0),
                (3, [3, 4, 5], [-1, -1, -1], 1.0),
            ],
        );
        let nav = AimNavMesh::parse(&bytes).expect("parse stacked layers");
        assert_eq!(nav.find_nearest_tri([4.0, 1.0, 4.0]), Some(0));
        assert_eq!(nav.find_nearest_tri([4.0, 29.0, 4.0]), Some(1));
        assert_eq!(nav.find_nearest_tri([4.0, 31.5, 4.0]), Some(1));
        assert!(
            nav.find_path([4.0, 1.0, 4.0], [4.0, 29.0, 4.0], 64)
                .is_empty()
        );
    }

    #[test]
    fn find_path_handles_nan_cost_and_expansion_budget() {
        let bytes = build_synthetic_aim(
            &[
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 0.0, 10.0],
                [10.0, 0.0, 10.0],
                [20.0, 0.0, 0.0],
                [20.0, 0.0, 10.0],
            ],
            &[
                (3, [0, 1, 2], [-1, 1, -1], 1.0),
                (3, [1, 3, 2], [2, -1, 0], f32::NAN),
                (3, [1, 4, 3], [-1, 3, 1], 2.0),
                (3, [4, 5, 3], [-1, -1, 2], 1.0),
            ],
        );
        let nav = AimNavMesh::parse(&bytes).expect("parse synthetic strip");
        let start = nav.tris[0].centroid;
        let goal = nav.tris[3].centroid;

        assert!(nav.find_path(start, goal, 1).is_empty());
        let path = nav.find_path(start, goal, 32);
        assert!(path.len() >= 2);
        assert_eq!(path[0], start);
        assert_eq!(*path.last().unwrap(), goal);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_corpus_aim_files_exact_eof() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let path = zfs_path();
        if !path.is_file() {
            return;
        }
        let aim_files = read_zfs_aim_entries(&path);
        assert_eq!(aim_files.len(), 17, "expected all 17 .aim files in i82.zfs");

        let expected_mp = [
            ("m01.aim", 7455usize, 10760usize),
            ("m03.aim", 4837, 6769),
            ("m04.aim", 6665, 9691),
            ("m05.aim", 3334, 4473),
            ("m07.aim", 2195, 3550),
            ("m09.aim", 488, 747),
            ("m12.aim", 5723, 8542),
            ("m14.aim", 4744, 6439),
            ("m15.aim", 2196, 3551),
        ];

        for (name, data) in &aim_files {
            let nav =
                AimNavMesh::parse(data).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert!(!nav.vertices.is_empty(), "{name} had no vertices");
            assert!(!nav.tris.is_empty(), "{name} had no triangles");
            let expected_bytes = AIM_MAGIC.len()
                + 4
                + nav.vertices.len() * VERTEX_STRIDE
                + 4
                + nav.tris.len() * TRI_RECORD_SIZE;
            assert_eq!(
                data.len(),
                expected_bytes,
                "{name} did not parse to exact EOF"
            );

            if let Some(&(_, exp_v, exp_t)) = expected_mp.iter().find(|&&(n, _, _)| n == name) {
                assert_eq!(nav.vertices.len(), exp_v, "{name} vertex count mismatch");
                assert_eq!(nav.tris.len(), exp_t, "{name} triangle count mismatch");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn find_path_on_m01_and_m03_distant_centroids() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let path = zfs_path();
        if !path.is_file() {
            return;
        }
        let aim_files = read_zfs_aim_entries(&path);

        for name in ["m01.aim", "m03.aim"] {
            let data = aim_files
                .get(name)
                .unwrap_or_else(|| panic!("missing {name} in i82.zfs"));
            let nav = AimNavMesh::parse(data).expect("parse aim");

            let (start_idx, _) = nav
                .tris
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| a.centroid[0].total_cmp(&b.centroid[0]))
                .unwrap();
            let (goal_idx, _) = nav
                .tris
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.centroid[0].total_cmp(&b.centroid[0]))
                .unwrap();

            let start = nav.tris[start_idx].centroid;
            let goal = nav.tris[goal_idx].centroid;
            let straight_dist = dist3(start, goal);
            assert!(
                straight_dist > 500.0,
                "{name} endpoints should be distant (got {straight_dist:.1} m)"
            );

            assert_eq!(nav.find_nearest_tri(start), Some(start_idx));
            assert_eq!(nav.find_nearest_tri(goal), Some(goal_idx));

            let t0 = Instant::now();
            let waypoints = nav.find_path(start, goal, nav.tris.len());
            let elapsed = t0.elapsed();

            assert!(
                waypoints.len() >= 3,
                "{name} expected multi-waypoint path, got {} points",
                waypoints.len()
            );
            assert_eq!(waypoints[0], start, "{name} path must begin at start");
            assert_eq!(
                *waypoints.last().unwrap(),
                goal,
                "{name} path must end at goal"
            );
            assert!(
                elapsed.as_millis() < 2000,
                "{name} pathfinding too slow: {elapsed:?}"
            );

            let mut total_len = 0.0f32;
            for pair in waypoints.windows(2) {
                let seg = dist3(pair[0], pair[1]);
                assert!(seg.is_finite() && seg > 0.0, "{name} invalid segment {seg}");
                total_len += seg;
            }
            assert!(
                total_len >= straight_dist - 1e-2,
                "{name} path length {total_len:.1} shorter than Euclidean distance {straight_dist:.1}"
            );
        }
    }
}
