//! Turns a coarse 1999 triangle mesh into a dense, smoothly curved one with crisp edges.
//!
//! The original corners are anchors: a thin-plate surface is stretched over them, sharp edges
//! stay edges (as curves), and every edge gets a small rounded bevel to catch the light.

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use crate::{RemasterError, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    pub pos: Vec3,
    pub uv: Vec2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tri {
    pub c: [Corner; 3],
    pub material: u16,
}

#[derive(Debug, Clone, Copy)]
pub struct SmoothOptions {
    /// Longest edge after subdivision, in meters.
    pub edge: f32,
    /// Triangle cap. The edge length grows until the result fits.
    pub max_tris: usize,
    /// Faces meeting at more than this angle keep a sharp edge between them.
    pub crease_deg: f32,
    /// A sharp line that turns more than this keeps its corner.
    pub corner_deg: f32,
    /// Distance over which bends are smoothed out.
    pub smooth_len: f32,
    /// How strongly the original corners hold their place, as an area in square meters.
    pub anchor_area: f32,
    /// Bevel width along sharp edges. Zero disables it.
    pub bevel: f32,
    /// Hard limit on how far any point may leave the original surface.
    pub max_offset: f32,
}

/// Indexed mesh with shared positions and per-corner texture coordinates.
#[derive(Debug, Clone, Default)]
pub struct Work {
    pub pos: Vec<Vec3>,
    /// Vertex is one of the original corners.
    pub anchor: Vec<bool>,
    pub tris: Vec<[u32; 3]>,
    pub uvs: Vec<[Vec2; 3]>,
    pub material: Vec<u16>,
}

type Edge = (u32, u32);

fn edge(a: u32, b: u32) -> Edge {
    (a.min(b), a.max(b))
}

const WELD: f32 = 0.0015;

/// Merges corners closer than [`WELD`], checking neighbour cells so grid borders never split one.
fn weld_point(
    grid: &mut HashMap<[i32; 3], Vec<u32>>,
    pos: &mut Vec<Vec3>,
    p: Vec3,
    tolerance: f32,
) -> u32 {
    let cell = |v: Vec3| (v / (tolerance * 2.0)).floor().as_ivec3().to_array();
    let base = cell(p);
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let key = [base[0] + dx, base[1] + dy, base[2] + dz];
                let near = grid.get(&key).into_iter().flatten();
                for &i in near {
                    if pos[i as usize].distance_squared(p) <= tolerance * tolerance {
                        return i;
                    }
                }
            }
        }
    }
    let id = pos.len() as u32;
    pos.push(p);
    grid.entry(base).or_default().push(id);
    id
}

impl Work {
    pub fn weld(tris: &[Tri]) -> Self {
        let mut grid = HashMap::new();
        let mut out = Self::default();
        let mut seen = std::collections::HashSet::new();
        for t in tris {
            let v =
                t.c.map(|c| weld_point(&mut grid, &mut out.pos, c.pos, WELD));
            if v[0] == v[1] || v[1] == v[2] || v[2] == v[0] {
                continue;
            }
            // Some meshes repeat a face. A second copy would only flicker.
            let least = (0..3).min_by_key(|&i| v[i]).unwrap_or(0);
            if !seen.insert([v[least], v[(least + 1) % 3], v[(least + 2) % 3]]) {
                continue;
            }
            out.tris.push(v);
            out.uvs.push(t.c.map(|c| c.uv));
            out.material.push(t.material);
        }
        out.anchor = vec![true; out.pos.len()];
        out
    }

    pub fn face_cross(&self, t: usize) -> Vec3 {
        let [a, b, c] = self.tris[t].map(|i| self.pos[i as usize]);
        (b - a).cross(c - a)
    }

    fn edges(&self) -> HashMap<Edge, Vec<u32>> {
        let mut map: HashMap<Edge, Vec<u32>> = HashMap::with_capacity(self.tris.len() * 2);
        for (t, v) in self.tris.iter().enumerate() {
            for i in 0..3 {
                map.entry(edge(v[i], v[(i + 1) % 3]))
                    .or_default()
                    .push(t as u32);
            }
        }
        map
    }

    /// Splits open edges at corners that lie on them, so smoothing cannot tear the mesh there.
    fn heal_t_junctions(&mut self) {
        for _ in 0..6 {
            let edges = self.edges();
            let mut open: Vec<Edge> = edges
                .iter()
                .filter(|(_, f)| f.len() == 1)
                .map(|(e, _)| *e)
                .collect();
            open.sort_unstable();
            let mut rim: Vec<u32> = open.iter().flat_map(|e| [e.0, e.1]).collect();
            rim.sort_unstable();
            rim.dedup();
            let mut split: HashMap<Edge, (u32, f32)> = HashMap::new();
            for &(a, b) in &open {
                let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
                let d = pb - pa;
                let len2 = d.length_squared();
                let best = rim
                    .iter()
                    .filter(|&&v| v != a && v != b)
                    .filter_map(|&v| {
                        let p = self.pos[v as usize];
                        let t = (p - pa).dot(d) / len2.max(1e-12);
                        let near = (pa + d * t).distance_squared(p) < 0.004 * 0.004;
                        (t > 0.001 && t < 0.999 && near).then_some((v, t))
                    })
                    .min_by(|x, y| (x.1 - 0.5).abs().total_cmp(&(y.1 - 0.5).abs()));
                if let Some(hit) = best {
                    split.insert((a, b), hit);
                }
            }
            if split.is_empty() {
                return;
            }
            self.split_edges(|e| split.get(&e).copied());
        }
    }

    /// Cuts triangles at the given point on each edge: `f(edge) = (vertex, t from the lower id)`.
    fn split_edges(&mut self, f: impl Fn(Edge) -> Option<(u32, f32)>) {
        let n = self.tris.len();
        let mut tris = Vec::with_capacity(n * 2);
        let mut uvs = Vec::with_capacity(n * 2);
        let mut mats = Vec::with_capacity(n * 2);
        for i in 0..n {
            let (v, uv, m) = (self.tris[i], self.uvs[i], self.material[i]);
            let cut: [Option<(u32, Vec2)>; 3] = std::array::from_fn(|k| {
                let (a, b) = (v[k], v[(k + 1) % 3]);
                f(edge(a, b)).map(|(id, t)| {
                    let t = if a < b { t } else { 1.0 - t };
                    (id, uv[k].lerp(uv[(k + 1) % 3], t))
                })
            });
            let mut put = |c: [(u32, Vec2); 3]| {
                let ids = c.map(|c| c.0);
                if ids[0] != ids[1] && ids[1] != ids[2] && ids[2] != ids[0] {
                    tris.push(ids);
                    uvs.push(c.map(|c| c.1));
                    mats.push(m);
                }
            };
            let corner = |k: usize| (v[k % 3], uv[k % 3]);
            match cut.iter().flatten().count() {
                0 => put([corner(0), corner(1), corner(2)]),
                1 => {
                    let k = cut.iter().position(Option::is_some).unwrap_or(0);
                    if let Some(mid) = cut[k] {
                        put([corner(k), mid, corner(k + 2)]);
                        put([mid, corner(k + 1), corner(k + 2)]);
                    }
                }
                2 => {
                    // `k` is the uncut edge; the corner opposite to it is cut off.
                    let k = cut.iter().position(Option::is_none).unwrap_or(0);
                    if let (Some(p), Some(q)) = (cut[(k + 1) % 3], cut[(k + 2) % 3]) {
                        put([p, corner(k + 2), q]);
                        let at = |id: u32| self.pos[id as usize];
                        let d0 = at(v[k]).distance_squared(at(p.0));
                        let d1 = at(v[(k + 1) % 3]).distance_squared(at(q.0));
                        if d0 < d1 {
                            put([corner(k), corner(k + 1), p]);
                            put([corner(k), p, q]);
                        } else {
                            put([corner(k), corner(k + 1), q]);
                            put([corner(k + 1), p, q]);
                        }
                    }
                }
                _ => {
                    if let [Some(p), Some(q), Some(r)] = cut {
                        put([corner(0), p, r]);
                        put([p, corner(1), q]);
                        put([r, q, corner(2)]);
                        put([p, q, r]);
                    }
                }
            }
        }
        self.tris = tris;
        self.uvs = uvs;
        self.material = mats;
    }

    fn subdivide(&mut self, max_edge: f32, creases: &mut HashMap<Edge, f32>) {
        for _ in 0..8 {
            let mut keys: Vec<Edge> = self.edges().into_keys().collect();
            keys.sort_unstable();
            let mut mids: HashMap<Edge, (u32, f32)> = HashMap::new();
            for (a, b) in keys {
                let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
                if pa.distance_squared(pb) > max_edge * max_edge {
                    let id = self.pos.len() as u32;
                    self.pos.push(pa.midpoint(pb));
                    self.anchor.push(false);
                    mids.insert((a, b), (id, 0.5));
                    if let Some(angle) = creases.remove(&(a, b)) {
                        creases.insert(edge(a, id), angle);
                        creases.insert(edge(id, b), angle);
                    }
                }
            }
            if mids.is_empty() {
                return;
            }
            self.split_edges(|e| mids.get(&e).copied());
        }
    }

    /// Sharp, open and non-manifold edges with the angle between their faces in degrees.
    fn find_creases(&self, crease_deg: f32) -> HashMap<Edge, f32> {
        let mut out = HashMap::new();
        for (e, faces) in self.edges() {
            let angle = match faces[..] {
                [a, b] => {
                    // Faces wound against each other are two sides of one sheet, not a fold.
                    let dir = |t: u32| {
                        let v = self.tris[t as usize];
                        (0..3).any(|i| v[i] == e.0 && v[(i + 1) % 3] == e.1)
                    };
                    if dir(a) == dir(b) {
                        180.0
                    } else {
                        let n = |t: u32| self.face_cross(t as usize).normalize_or_zero();
                        n(a).dot(n(b)).clamp(-1.0, 1.0).acos().to_degrees()
                    }
                }
                _ => 180.0,
            };
            if angle > crease_deg {
                out.insert(e, angle);
            }
        }
        out
    }

    /// Minimizes bending while the original corners and, weakly, the flat faces hold it in place.
    fn fair(&mut self, creases: &HashMap<Edge, f32>, o: &SmoothOptions) {
        let n = self.pos.len();
        let start = self.pos.clone();
        let mut along: Vec<Vec<u32>> = vec![Vec::new(); n];
        for &(a, b) in creases.keys() {
            along[a as usize].push(b);
            along[b as usize].push(a);
        }
        let mut fixed = vec![false; n];
        // Row i holds the weights of the discrete bending term at vertex i.
        let mut rows: Vec<Vec<(u32, f64)>> = vec![Vec::new(); n];
        let mut area = vec![0.0_f64; n];
        for (t, v) in self.tris.iter().enumerate() {
            let a = f64::from(self.face_cross(t).length()) / 6.0;
            for i in v {
                area[*i as usize] += a;
            }
        }
        let corner_cos = o.corner_deg.to_radians().cos();
        for i in 0..n {
            match along[i][..] {
                [] => {}
                [a, b] => {
                    let p = start[i];
                    let (da, db) = (p - start[a as usize], start[b as usize] - p);
                    if self.anchor[i]
                        && da.normalize_or_zero().dot(db.normalize_or_zero()) < corner_cos
                    {
                        fixed[i] = true;
                    } else {
                        let (la, lb) = (
                            f64::from(da.length()).max(1e-4),
                            f64::from(db.length()).max(1e-4),
                        );
                        let s = 2.0 / (la + lb);
                        rows[i] = vec![(a, s / la), (b, s / lb), (i as u32, -s / la - s / lb)];
                    }
                }
                _ => fixed[i] = true,
            }
        }
        // Mean value weights: no pull at all inside a flat face, whatever its triangulation.
        let mut ring: Vec<HashMap<u32, f64>> = vec![HashMap::new(); n];
        for v in &self.tris {
            for k in 0..3 {
                let (i, j, l) = (v[k], v[(k + 1) % 3], v[(k + 2) % 3]);
                if fixed[i as usize] || !along[i as usize].is_empty() {
                    continue;
                }
                let (a, b) = (
                    start[j as usize] - start[i as usize],
                    start[l as usize] - start[i as usize],
                );
                let half = f64::from(a.angle_between(b)) * 0.5;
                let tan = if half.is_finite() {
                    half.tan().min(20.0)
                } else {
                    0.0
                };
                for (at, d) in [(j, a), (l, b)] {
                    *ring[i as usize].entry(at).or_default() +=
                        tan / f64::from(d.length()).max(1e-4);
                }
            }
        }
        for (i, ring) in ring.into_iter().enumerate() {
            if ring.is_empty() {
                continue;
            }
            let mut ring: Vec<(u32, f64)> = ring.into_iter().collect();
            ring.sort_unstable_by_key(|r| r.0);
            let sum: f64 = ring.iter().map(|r| r.1).sum();
            let h2 = ring
                .iter()
                .map(|r| f64::from(start[i].distance_squared(start[r.0 as usize])) * r.1)
                .sum::<f64>()
                / sum.max(1e-9);
            let s = 4.0 / (h2.max(1e-6) * sum.max(1e-9));
            rows[i] = ring.iter().map(|r| (r.0, r.1 * s)).collect();
            rows[i].push((i as u32, -s * sum));
        }
        let stiff = f64::from(o.smooth_len).powi(4);
        let weight: Vec<f64> = (0..n)
            .map(|i| {
                if fixed[i] {
                    1e9
                } else if self.anchor[i] {
                    area[i] + f64::from(o.anchor_area)
                } else {
                    area[i]
                }
                .max(1e-7)
            })
            .collect();
        let mut diag: Vec<f64> = weight.clone();
        for (i, row) in rows.iter().enumerate() {
            for &(j, w) in row {
                diag[j as usize] += area[i] * stiff * w * w;
            }
        }
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..n {
                out[i] = weight[i] * x[i];
            }
            for (i, row) in rows.iter().enumerate() {
                let bend: f64 = row.iter().map(|&(j, w)| w * x[j as usize]).sum();
                let bend = bend * area[i] * stiff;
                for &(j, w) in row {
                    out[j as usize] += w * bend;
                }
            }
        };
        for axis in 0..3 {
            let x0: Vec<f64> = start.iter().map(|p| f64::from(p[axis])).collect();
            let b: Vec<f64> = x0.iter().zip(&weight).map(|(x, w)| x * w).collect();
            let x = conjugate_gradient(&apply, &b, x0, &diag);
            for (p, v) in self.pos.iter_mut().zip(x) {
                p[axis] = v as f32;
            }
        }
        for (p, s) in self.pos.iter_mut().zip(&start) {
            *p = *s + (*p - *s).clamp_length_max(o.max_offset);
        }
    }

    /// Adds a narrow strip on both sides of each sharp edge and rounds the edge itself off.
    fn bevel(&mut self, creases: &mut HashMap<Edge, f32>, width: f32) {
        let mut on = vec![false; self.pos.len()];
        for (e, angle) in creases.iter() {
            if *angle < 150.0 {
                on[e.0 as usize] = true;
                on[e.1 as usize] = true;
            }
        }
        let mut cuts: HashMap<Edge, (u32, f32)> = HashMap::new();
        let mut keys: Vec<Edge> = self.edges().into_keys().collect();
        keys.sort_unstable();
        for (a, b) in keys {
            // An edge between two sharp lines is left alone: there is no room for a strip.
            if on[a as usize] == on[b as usize] || creases.contains_key(&(a, b)) {
                continue;
            }
            let (pa, pb) = (self.pos[a as usize], self.pos[b as usize]);
            let len = pa.distance(pb);
            if len < width * 1.6 {
                continue;
            }
            let t = if on[a as usize] {
                width / len
            } else {
                1.0 - width / len
            };
            let id = self.pos.len() as u32;
            self.pos.push(pa.lerp(pb, t));
            self.anchor.push(false);
            cuts.insert((a, b), (id, t));
        }
        let mut pull = vec![(Vec3::ZERO, 0.0_f32); self.pos.len()];
        for (&(a, b), &(id, _)) in &cuts {
            let v = if on[a as usize] { a } else { b } as usize;
            pull[v].0 += self.pos[id as usize];
            pull[v].1 += 1.0;
        }
        self.split_edges(|e| cuts.get(&e).copied());
        for (v, (sum, count)) in pull.into_iter().enumerate() {
            if count > 1.0 {
                self.pos[v] = self.pos[v].lerp(sum / count, 0.3);
            }
        }
        // The rounded edges now shade smoothly from one side to the other.
        creases.retain(|_, angle| *angle >= 110.0);
    }

    /// One normal per corner, averaged over the faces reachable without crossing a sharp edge.
    pub fn corner_normals(&self, creases: &HashMap<Edge, f32>) -> Vec<[Vec3; 3]> {
        let edges = self.edges();
        let mut fan: Vec<Vec<(u32, u8)>> = vec![Vec::new(); self.pos.len()];
        for (t, v) in self.tris.iter().enumerate() {
            for (k, i) in v.iter().enumerate() {
                fan[*i as usize].push((t as u32, k as u8));
            }
        }
        let mut out = vec![[Vec3::ZERO; 3]; self.tris.len()];
        for (v, fan) in fan.iter().enumerate() {
            let mut done = vec![false; fan.len()];
            for s in 0..fan.len() {
                if done[s] {
                    continue;
                }
                done[s] = true;
                let mut group = vec![s];
                let mut at = 0;
                while at < group.len() {
                    let (t, k) = fan[group[at]];
                    at += 1;
                    let tri = self.tris[t as usize];
                    for other in [tri[(k as usize + 1) % 3], tri[(k as usize + 2) % 3]] {
                        let e = edge(v as u32, other);
                        if creases.contains_key(&e) {
                            continue;
                        }
                        for &n in edges.get(&e).into_iter().flatten() {
                            if let Some(i) = fan.iter().position(|f| f.0 == n)
                                && !done[i]
                            {
                                done[i] = true;
                                group.push(i);
                            }
                        }
                    }
                }
                let mut sum = Vec3::ZERO;
                for &g in &group {
                    let (t, k) = fan[g];
                    let tri = self.tris[t as usize].map(|i| self.pos[i as usize]);
                    let k = k as usize;
                    let (a, b) = (tri[(k + 1) % 3] - tri[k], tri[(k + 2) % 3] - tri[k]);
                    let angle = a.angle_between(b);
                    if angle.is_finite() {
                        // Large neighbours win, so a bevel strip does not tilt the panel's light.
                        let cross = a.cross(b);
                        sum += cross.normalize_or_zero() * angle * cross.length().sqrt();
                    }
                }
                let unit = sum.normalize_or_zero();
                for &g in &group {
                    let (t, k) = fan[g];
                    out[t as usize][k as usize] = if unit == Vec3::ZERO {
                        self.face_cross(t as usize).normalize_or(Vec3::Y)
                    } else {
                        unit
                    };
                }
            }
        }
        out
    }
}

fn conjugate_gradient(
    apply: &impl Fn(&[f64], &mut [f64]),
    b: &[f64],
    mut x: Vec<f64>,
    diag: &[f64],
) -> Vec<f64> {
    let n = b.len();
    let mut ap = vec![0.0; n];
    apply(&x, &mut ap);
    let mut r: Vec<f64> = b.iter().zip(&ap).map(|(b, a)| b - a).collect();
    let mut z: Vec<f64> = r.iter().zip(diag).map(|(r, d)| r / d).collect();
    let mut p = z.clone();
    let mut rz: f64 = r.iter().zip(&z).map(|(r, z)| r * z).sum();
    let goal = rz * 1e-10;
    for _ in 0..400 {
        if rz <= goal || rz <= 0.0 {
            break;
        }
        apply(&p, &mut ap);
        let pap: f64 = p.iter().zip(&ap).map(|(p, a)| p * a).sum();
        if pap <= 0.0 {
            break;
        }
        let alpha = rz / pap;
        for i in 0..n {
            x[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
            z[i] = r[i] / diag[i];
        }
        let next: f64 = r.iter().zip(&z).map(|(r, z)| r * z).sum();
        let beta = next / rz;
        rz = next;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
    }
    x
}

/// Finished triangles with shading normals, ready to be split by surface kind.
#[derive(Debug, Clone, Default)]
pub struct Smooth {
    pub tris: Vec<[SmoothCorner; 3]>,
    pub material: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmoothCorner {
    pub pos: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
}

impl SmoothCorner {
    /// Exact at the middle: both ways round give the same point.
    pub fn lerp(self, o: Self, t: f32) -> Self {
        Self {
            pos: if t == 0.5 {
                self.pos.midpoint(o.pos)
            } else {
                self.pos.lerp(o.pos, t)
            },
            normal: self.normal.lerp(o.normal, t).normalize_or(self.normal),
            uv: self.uv.lerp(o.uv, t),
        }
    }
}

/// `adjust` runs on the smoothed positions before bevels are cut.
pub fn smooth(tris: &[Tri], o: &SmoothOptions, adjust: impl Fn(&mut Work)) -> Result<Smooth> {
    let mut work = Work::weld(tris);
    if work.tris.is_empty() {
        return Err(RemasterError::Unsuitable("mesh has no faces".into()));
    }
    work.heal_t_junctions();
    let mut creases = work.find_creases(o.crease_deg);
    let area: f32 = (0..work.tris.len())
        .map(|t| work.face_cross(t).length() * 0.5)
        .sum();
    // Equilateral triangles of edge e cover 0.43 e^2. Bevels and slivers need room as well.
    let fit = (area / (0.18 * o.max_tris as f32)).sqrt();
    work.subdivide(o.edge.max(fit), &mut creases);
    work.fair(&creases, o);
    adjust(&mut work);
    if o.bevel > 0.0 {
        work.bevel(&mut creases, o.bevel);
    }
    if work.tris.len() > o.max_tris * 4 + 6000 {
        return Err(RemasterError::Unsuitable(format!(
            "{} triangles is over the limit",
            work.tris.len()
        )));
    }
    let normals = work.corner_normals(&creases);
    Ok(Smooth {
        tris: (0..work.tris.len())
            .map(|t| {
                std::array::from_fn(|k| SmoothCorner {
                    pos: work.pos[work.tris[t][k] as usize],
                    normal: normals[t][k],
                    uv: work.uvs[t][k],
                })
            })
            .collect(),
        material: work.material,
    })
}

/// Cuts triangles along the zero line of `field` and returns (field > 0, the rest).
pub fn split_by(tris: &[[SmoothCorner; 3]], field: impl Fn(&SmoothCorner) -> f32) -> Split {
    let mut out = Split::default();
    let (inside, outside) = (&mut out.inside, &mut out.outside);
    for t in tris {
        let f = [field(&t[0]), field(&t[1]), field(&t[2])];
        let count = f.iter().filter(|v| **v > 0.0).count();
        if count == 0 || count == 3 {
            if count == 3 {
                &mut *inside
            } else {
                &mut *outside
            }
            .push(*t);
            continue;
        }
        // `k` is the corner alone on its side.
        let k = (0..3).find(|&k| (f[k] > 0.0) == (count == 1)).unwrap_or(0);
        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let cut = |x: usize| (f[k] / (f[k] - f[x])).clamp(0.02, 0.98);
        let ab = a.lerp(b, cut((k + 1) % 3));
        let ac = a.lerp(c, cut((k + 2) % 3));
        let (alone, pair) = if count == 1 {
            (&mut *inside, &mut *outside)
        } else {
            (&mut *outside, &mut *inside)
        };
        alone.push([a, ab, ac]);
        pair.push([ab, b, c]);
        pair.push([ab, c, ac]);
        // Seen from the front, the inside lies to the left of the border.
        out.border
            .push(if count == 1 { [ab, ac] } else { [ac, ab] });
    }
    out
}

type Tris = Vec<[SmoothCorner; 3]>;

#[derive(Debug, Clone, Default)]
pub struct Split {
    pub inside: Tris,
    pub outside: Tris,
    pub border: Vec<[SmoothCorner; 2]>,
}

/// Splits triangles that the zero line of `field` crosses until they are finer than `limit`
/// (in the units of `size`), so the cut follows the drawn curve. Neighbours are split alike.
pub fn refine_along(
    tris: Vec<[SmoothCorner; 3]>,
    field: impl Fn(&SmoothCorner) -> f32,
    size: impl Fn(&SmoothCorner, &SmoothCorner) -> f32,
    limit: f32,
) -> Vec<[SmoothCorner; 3]> {
    // An edge is split if the line passes near it. Both its triangles reach the same answer.
    let cross = |a: &SmoothCorner, b: &SmoothCorner| {
        if size(a, b) <= limit {
            return false;
        }
        let steps = (size(a, b) / limit).ceil().clamp(2.0, 24.0) as usize;
        let sign = field(a) > 0.0;
        (1..=steps).any(|i| (field(&a.lerp(*b, i as f32 / steps as f32)) > 0.0) != sign)
    };
    let mut todo = tris;
    let mut done = Vec::with_capacity(todo.len() * 2);
    for _ in 0..7 {
        let mut next = Vec::new();
        for t in todo.drain(..) {
            let cut: [bool; 3] = std::array::from_fn(|k| {
                let (a, b) = (&t[k], &t[(k + 1) % 3]);
                // Always walk an edge the same way so rounding cannot tear neighbours apart.
                let key = |c: &SmoothCorner| c.pos.to_array().map(f32::to_bits);
                if key(a) < key(b) {
                    cross(a, b)
                } else {
                    cross(b, a)
                }
            });
            let mid = |k: usize| t[k].lerp(t[(k + 1) % 3], 0.5);
            match cut.iter().filter(|c| **c).count() {
                0 => done.push(t),
                1 => {
                    let k = cut.iter().position(|c| *c).unwrap_or(0);
                    next.push([t[k], mid(k), t[(k + 2) % 3]]);
                    next.push([mid(k), t[(k + 1) % 3], t[(k + 2) % 3]]);
                }
                2 => {
                    let k = cut.iter().position(|c| !*c).unwrap_or(0);
                    let (p, q) = (mid((k + 1) % 3), mid((k + 2) % 3));
                    next.push([p, t[(k + 2) % 3], q]);
                    next.push([t[k], t[(k + 1) % 3], p]);
                    next.push([t[k], p, q]);
                }
                _ => {
                    let m = [mid(0), mid(1), mid(2)];
                    next.push([t[0], m[0], m[2]]);
                    next.push([m[0], t[1], m[1]]);
                    next.push([m[2], m[1], t[2]]);
                    next.push(m);
                }
            }
        }
        if next.is_empty() {
            break;
        }
        todo = next;
    }
    done.extend(todo);
    done
}

/// Largest gap between two silhouettes along the axes: the share of covered cells that differ.
pub fn silhouette_error(before: &[[Vec3; 3]], after: &[[Vec3; 3]]) -> f32 {
    let mut lo = Vec3::INFINITY;
    let mut hi = Vec3::NEG_INFINITY;
    for p in before.iter().chain(after).flatten() {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let size = hi - lo;
    let mut worst = 0.0_f32;
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        let scale = 95.0 / size[u].max(size[v]).max(1e-3);
        let paint = |tris: &[[Vec3; 3]]| {
            let mut grid = vec![false; 96 * 96];
            for t in tris {
                let q = t.map(|p| Vec2::new((p[u] - lo[u]) * scale, (p[v] - lo[v]) * scale));
                fill(&q, &mut grid);
            }
            grid
        };
        let (a, b) = (paint(before), paint(after));
        let (mut diff, mut all) = (0, 0);
        for (a, b) in a.iter().zip(&b) {
            diff += usize::from(a != b);
            all += usize::from(*a);
        }
        // Thin parts are one or two cells wide in some views, where rounding alone differs.
        if all > 150 {
            worst = worst.max(diff as f32 / all as f32);
        }
    }
    worst
}

fn fill(q: &[Vec2; 3], grid: &mut [bool]) {
    let lo = q[0].min(q[1]).min(q[2]).floor().max(Vec2::ZERO);
    let hi = q[0].max(q[1]).max(q[2]).ceil().min(Vec2::splat(95.0));
    let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
    if area.abs() < 1e-9 {
        return;
    }
    for y in lo.y as usize..=hi.y as usize {
        for x in lo.x as usize..=hi.x as usize {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let side = |a: Vec2, b: Vec2| (b - a).perp_dot(p - a) * area.signum();
            if side(q[0], q[1]) >= 0.0 && side(q[1], q[2]) >= 0.0 && side(q[2], q[0]) >= 0.0 {
                grid[y * 96 + x] = true;
            }
        }
    }
}

/// Length of open edges, after welding. More than the original had means a tear.
pub fn open_edge_length(tris: impl Iterator<Item = [Vec3; 3]>) -> f32 {
    let mut grid = HashMap::new();
    let mut pos = Vec::new();
    let mut count: HashMap<Edge, u32> = HashMap::new();
    for t in tris {
        let v = t.map(|p| weld_point(&mut grid, &mut pos, p, 0.0004));
        for i in 0..3 {
            if v[i] != v[(i + 1) % 3] {
                *count.entry(edge(v[i], v[(i + 1) % 3])).or_default() += 1;
            }
        }
    }
    count
        .iter()
        .filter(|(_, n)| **n == 1)
        .map(|(e, _)| pos[e.0 as usize].distance(pos[e.1 as usize]))
        .sum()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A box from -1 to 1 with outward winding.
    pub(crate) fn cube() -> Vec<Tri> {
        let mut out = Vec::new();
        for axis in 0..3 {
            for side in [-1.0_f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = side;
                let u = Vec3::from_array(std::array::from_fn(|i| {
                    f32::from(u8::from(i == (axis + 1) % 3))
                }));
                let v = n.cross(u);
                let p = |a: f32, b: f32| Corner {
                    pos: n + u * a + v * b,
                    uv: Vec2::new(a, b),
                };
                let q = [p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)];
                for c in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    out.push(Tri { c, material: 0 });
                }
            }
        }
        out
    }

    fn options() -> SmoothOptions {
        SmoothOptions {
            edge: 0.25,
            max_tris: 20_000,
            crease_deg: 45.0,
            corner_deg: 50.0,
            smooth_len: 0.3,
            anchor_area: 0.5,
            bevel: 0.03,
            max_offset: 0.2,
        }
    }

    #[test]
    fn a_box_keeps_its_shape_and_only_its_edges_round() {
        let out = smooth(&cube(), &options(), |_| {}).unwrap();
        let after: Vec<_> = out.tris.iter().map(|t| t.map(|c| c.pos)).collect();
        assert!(
            after
                .iter()
                .flatten()
                .all(|p| p.abs().max_element() < 1.0001)
        );
        assert!(open_edge_length(after.iter().copied()) < 1e-3, "watertight");
        let flat = out
            .tris
            .iter()
            .flatten()
            .filter(|c| c.pos.abs().max_element() > 0.9999 && c.normal.abs().max_element() > 0.999)
            .count();
        assert!(flat * 2 > out.tris.len(), "faces stay flat: {flat}");
    }

    #[test]
    fn a_coarse_cylinder_becomes_round() {
        let ring = |i: usize| {
            let a = i as f32 / 10.0 * std::f32::consts::TAU;
            Vec2::new(a.cos(), a.sin())
        };
        let mut tris = Vec::new();
        for i in 0..10 {
            for z in 0..3 {
                let p = |k: usize, dz: usize| Corner {
                    pos: Vec3::new(ring(k).x, ring(k).y, (z + dz) as f32),
                    uv: Vec2::ZERO,
                };
                for c in [
                    [p(i, 0), p(i + 1, 0), p(i + 1, 1)],
                    [p(i, 0), p(i + 1, 1), p(i, 1)],
                ] {
                    tris.push(Tri { c, material: 0 });
                }
            }
        }
        let out = smooth(&tris, &options(), |_| {}).unwrap();
        let radii = out
            .tris
            .iter()
            .flatten()
            .filter(|c| (1.0..2.0).contains(&c.pos.z));
        let lowest = radii.map(|c| c.pos.truncate().length()).fold(9.0, f32::min);
        // The flat faces come as close as 0.951.
        assert!(lowest > 0.97, "{lowest}");
    }

    #[test]
    fn a_split_covers_the_same_area() {
        let out = smooth(&cube(), &options(), |_| {}).unwrap();
        let area = |t: &[[SmoothCorner; 3]]| -> f32 {
            t.iter()
                .map(|t| (t[1].pos - t[0].pos).cross(t[2].pos - t[0].pos).length() * 0.5)
                .sum()
        };
        let split = split_by(&out.tris, |c| c.pos.x + 0.13 * c.pos.y);
        let (a, b) = (split.inside, split.outside);
        assert!(!a.is_empty() && !b.is_empty());
        assert!((area(&a) + area(&b) - area(&out.tris)).abs() < 0.01);
    }
}
