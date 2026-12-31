//! Pedestrians: the rigid boxes of the original rig are fused into one rounded, skinned body.
//! Every vertex stays tied to the original nodes, so poses and timing are the original ones.

use glam::{Mat4, Quat, Vec2, Vec3};
use i82_formats::sbx::SbxModel;

use crate::building::{lum, noise};
use crate::car::{check, node_tris};
use crate::mesh::{Corner, Smooth, SmoothCorner, SmoothOptions, Tri, silhouette_error, smooth};
use crate::paint::{Field, Rgba, SCALE, enlarge_art, normal_map};
use crate::{Kind, Part, RemasterError, Result, Skin, Texture};

/// Neighbouring body parts, child first. The child's own node sits at their joint.
const JOINTS: [(&str, &str); 14] = [
    ("rfoot", "rlleg"),
    ("lfoot", "llleg"),
    ("rlleg", "ruleg"),
    ("llleg", "luleg"),
    ("ruleg", "hips"),
    ("luleg", "hips"),
    ("chest", "hips"),
    ("head", "chest"),
    ("ruarm", "chest"),
    ("luarm", "chest"),
    ("rlarm", "ruarm"),
    ("llarm", "luarm"),
    ("rhand", "rlarm"),
    ("lhand", "llarm"),
];

fn limb(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    name.strip_prefix("ped1_").map(str::to_string)
}

/// Whether the model is one of the shipped people: a rig of named body parts.
pub fn is_person(model: &SbxModel) -> bool {
    let has = |part: &str| {
        let mut nodes = model.nodes.iter().filter(|n| n.mesh.is_some());
        nodes.any(|n| limb(&n.name).as_deref() == Some(part))
    };
    ["chest", "head", "hips", "ruarm", "luleg"]
        .into_iter()
        .all(has)
}

/// Body parts that become one closed surface. The others touch it at a collar, cuff or shoe.
const TORSO: [&str; 10] = [
    "chest", "hips", "ruarm", "luarm", "rlarm", "llarm", "ruleg", "luleg", "rlleg", "llleg",
];

/// Joints straightened for skinning, parents first: the part, where its far joint is, and the
/// direction it should point (x is mirrored for the right side). The shipped rest pose is a
/// running stride with arms against the chest, where one surface would grow together.
const STRAIGHT: [(&str, &str, Vec3); 8] = [
    ("ruleg", "rlleg", Vec3::new(0.05, -1.0, 0.0)),
    ("luleg", "llleg", Vec3::new(0.05, -1.0, 0.0)),
    ("rlleg", "rfoot", Vec3::new(0.05, -1.0, 0.0)),
    ("llleg", "lfoot", Vec3::new(0.05, -1.0, 0.0)),
    ("ruarm", "rlarm", Vec3::new(0.62, -0.78, 0.0)),
    ("luarm", "llarm", Vec3::new(0.62, -0.78, 0.0)),
    ("rlarm", "rhand", Vec3::new(0.62, -0.78, 0.0)),
    ("llarm", "lhand", Vec3::new(0.62, -0.78, 0.0)),
];

struct Limb {
    node: usize,
    name: Option<String>,
    /// Straightened pose.
    bind: Mat4,
    rest: Mat4,
    tris: Vec<Tri>,
    faces: Vec<Face>,
}

impl Limb {
    fn is(&self, names: &[&str]) -> bool {
        self.name.as_deref().is_some_and(|n| names.contains(&n))
    }
    /// Distance outside the part; zero inside.
    fn reach(&self, p: Vec3) -> f32 {
        let d = self
            .faces
            .iter()
            .map(|f| f.closest(p).0)
            .fold(f32::INFINITY, f32::min)
            .sqrt();
        // No limb is thick enough to hide a surface point deeper than this.
        if d < 0.1 && winding(&self.faces, p) > 0.5 {
            0.0
        } else {
            d
        }
    }
}

/// `nodes` are the drawn nodes. Output is one skinned mesh per material.
pub fn build_person(model: &SbxModel, nodes: &[usize]) -> Result<Vec<Part>> {
    // Slim figures lose too much of their outline at full rounding.
    let mut last = Err(RemasterError::Unsuitable("person not built".into()));
    for gentle in [1.0, 0.65, 0.4] {
        last = build_rounded(model, nodes, gentle);
        if last.is_ok() {
            break;
        }
    }
    last
}

fn build_rounded(model: &SbxModel, nodes: &[usize], gentle: f32) -> Result<Vec<Part>> {
    let mut limbs = Vec::new();
    for &n in nodes {
        let tris = node_tris(model, n, Mat4::IDENTITY);
        if !tris.is_empty() {
            let rest = model.world_transform(n);
            let name = limb(&model.nodes[n].name);
            let new = |name, tris| Limb {
                node: n,
                name,
                bind: rest,
                rest,
                tris,
                faces: Vec::new(),
            };
            if name.as_deref().is_some_and(|n| n.ends_with("hand")) {
                let (hand, held) = held_item(tris);
                if !held.is_empty() {
                    limbs.push(new(name.as_ref().map(|n| format!("{n}:held")), held));
                }
                limbs.push(new(name, hand));
            } else {
                limbs.push(new(name, tris));
            }
        }
    }
    let find = |limbs: &[Limb], name: &str| limbs.iter().position(|l| l.is(&[name]));
    let (Some(chest), Some(_)) = (find(&limbs, "chest"), find(&limbs, "hips")) else {
        return Err(RemasterError::Unsuitable("person without a torso".into()));
    };
    straighten(&mut limbs, chest);
    for l in &mut limbs {
        l.faces = l.tris.iter().filter_map(|t| Face::new(t, l.bind)).collect();
    }
    let near: Vec<Vec<usize>> = (0..limbs.len())
        .map(|i| {
            let mut out = vec![i];
            for (child, parent) in JOINTS {
                if limbs[i].is(&[child]) {
                    out.extend(find(&limbs, parent));
                } else if limbs[i].is(&[parent]) {
                    out.extend(find(&limbs, child));
                }
            }
            out
        })
        .collect();

    let mut skinned = Vec::new();
    let torso: Vec<usize> = (0..limbs.len()).filter(|&i| limbs[i].is(&TORSO)).collect();
    skinned.extend(fuse(
        &limbs,
        &torso,
        &near,
        0.0165 * gentle.max(0.8),
        0.017 * gentle,
    )?);
    for i in 0..limbs.len() {
        if limbs[i].is(&TORSO) {
            continue;
        }
        if limbs[i]
            .name
            .as_deref()
            .is_some_and(|n| n.ends_with("foot") || n.ends_with("hand"))
        {
            skinned.extend(fuse(&limbs, &[i], &near, 0.009, 0.0075)?);
            continue;
        }
        let head = limbs[i].is(&["head"]);
        let posed: Vec<Tri> = limbs[i]
            .tris
            .iter()
            .map(|t| Tri {
                c: t.c.map(|c| Corner {
                    pos: limbs[i].bind.transform_point3(c.pos),
                    ..c
                }),
                ..*t
            })
            .collect();
        let made = if head {
            smooth(&posed, &HEAD, |_| {})?
        } else {
            // Props such as badges and collars are drawn as they are.
            let flat = |t: &Tri| {
                let n = (t.c[1].pos - t.c[0].pos)
                    .cross(t.c[2].pos - t.c[0].pos)
                    .normalize_or(Vec3::Y);
                t.c.map(|c| SmoothCorner {
                    pos: c.pos,
                    normal: n,
                    uv: c.uv,
                })
            };
            Smooth {
                tris: posed.iter().map(flat).collect(),
                material: posed.iter().map(|t| t.material).collect(),
            }
        };
        if head {
            check("head", &posed, &made, 0.4, 0.14)?;
        }
        for (t, m) in made.tris.iter().zip(&made.material) {
            let c = t.map(|c| {
                let w = if head {
                    weights(&limbs, &near, &[i], c.pos)
                } else {
                    vec![(i, 1.0)]
                };
                (c, w)
            });
            skinned.push((c, *m));
        }
    }

    // Judge the skinning itself: put the figure back into the shipped running pose.
    let moved: Vec<Mat4> = limbs.iter().map(|l| l.rest * l.bind.inverse()).collect();
    let was = |pose: fn(&Limb) -> Mat4| -> Vec<[Vec3; 3]> {
        let posed = |l: &Limb| {
            l.tris
                .iter()
                .map(|t| t.c.map(|c| pose(l).transform_point3(c.pos)))
                .collect::<Vec<_>>()
        };
        limbs.iter().flat_map(posed).collect()
    };
    let still: Vec<[Vec3; 3]> = skinned
        .iter()
        .map(|t| [0, 1, 2].map(|k| t.0[k].0.pos))
        .collect();
    let back = |c: &Skinned| {
        c.1.iter()
            .map(|(i, w)| moved[*i].transform_point3(c.0.pos) * *w)
            .sum::<Vec3>()
    };
    let running: Vec<[Vec3; 3]> = skinned
        .iter()
        .map(|t| [0, 1, 2].map(|k| back(&t.0[k])))
        .collect();
    for (pose, a, b) in [
        ("standing", was(|l| l.bind), still),
        ("running", was(|l| l.rest), running),
    ] {
        let outline = silhouette_error(&a, &b);
        if outline > 0.15 {
            return Err(RemasterError::Unsuitable(format!(
                "{pose} figure differs by {:.0}%",
                outline * 100.0
            )));
        }
    }
    Ok(collect(&limbs, &skinned))
}

const HEAD: SmoothOptions = SmoothOptions {
    edge: 0.014,
    max_tris: 2_800,
    crease_deg: 100.0,
    corner_deg: 110.0,
    smooth_len: 0.030,
    anchor_area: 0.0012,
    bevel: 0.004,
    max_offset: 0.012,
};

type Skinned = (SmoothCorner, Vec<(usize, f32)>);

/// Splits a hand from the gun it holds. They share edges, but all sides of a gun reuse one strip
/// of the texture while the two halves of a hand have their own.
fn held_item(tris: Vec<Tri>) -> (Vec<Tri>, Vec<Tri>) {
    let faces: Vec<Face> = tris
        .iter()
        .filter_map(|t| Face::new(t, Mat4::IDENTITY))
        .collect();
    if faces.len() != tris.len() {
        return (tris, Vec::new());
    }
    let charts = charts(&faces);
    let bounds = |c: &Vec<usize>| {
        let uv = c.iter().flat_map(|&f| faces[f].uv);
        uv.fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(a, b), p| {
            (a.min(p), b.max(p))
        })
    };
    let overlap = |a: &Vec<usize>, b: &Vec<usize>| {
        let ((a0, a1), (b0, b1)) = (bounds(a), bounds(b));
        a0.cmplt(b1).all() && b0.cmplt(a1).all()
    };
    let shared = |c: &&Vec<usize>| charts.iter().filter(|o| overlap(c, o)).count() >= 4;
    let held: Vec<usize> = charts.iter().filter(shared).flatten().copied().collect();
    if held.len() + 12 > tris.len() {
        return (tris, Vec::new());
    }
    let (a, b): (Vec<_>, Vec<_>) = tris
        .into_iter()
        .enumerate()
        .partition(|t| !held.contains(&t.0));
    (
        a.into_iter().map(|t| t.1).collect(),
        b.into_iter().map(|t| t.1).collect(),
    )
}

fn straighten(limbs: &mut [Limb], chest: usize) {
    let find = |limbs: &[Limb], name: &str| limbs.iter().position(|l| l.is(&[name]));
    let middle = limbs[chest].rest.w_axis.x;
    for (name, far, towards) in STRAIGHT {
        let Some(i) = find(limbs, name) else { continue };
        let at = limbs[i].bind.w_axis.truncate();
        // Without a next joint, use the middle of the part.
        let end = find(limbs, far).map_or_else(
            || {
                let all: Vec<Vec3> = limbs[i]
                    .tris
                    .iter()
                    .flat_map(|t| t.c)
                    .map(|c| c.pos)
                    .collect();
                limbs[i]
                    .bind
                    .transform_point3(all.iter().sum::<Vec3>() / all.len().max(1) as f32)
            },
            |f| limbs[f].bind.w_axis.truncate(),
        );
        let side = if limbs[i].rest.w_axis.x < middle {
            -1.0
        } else {
            1.0
        };
        let towards = Vec3::new(towards.x * side, towards.y, towards.z).normalize();
        let turn = Quat::from_rotation_arc((end - at).normalize_or(towards), towards);
        let turn = Mat4::from_translation(at) * Mat4::from_quat(turn) * Mat4::from_translation(-at);
        // Everything further out moves along.
        let mut chain = vec![name];
        while let Some((child, _)) = JOINTS
            .iter()
            .find(|j| chain.contains(&j.1) && !chain.contains(&j.0))
        {
            chain.push(child);
        }
        let follows = |l: &Limb| {
            let name = l.name.as_deref().map(|n| n.trim_end_matches(":held"));
            name.is_some_and(|n| chain.contains(&n))
        };
        for l in limbs.iter_mut().filter(|l| follows(l)) {
            l.bind = turn * l.bind;
        }
    }
}

#[derive(Clone, Copy)]
struct Face {
    p: [Vec3; 3],
    uv: [Vec2; 3],
    normal: Vec3,
    material: u16,
}

impl Face {
    fn new(t: &Tri, pose: Mat4) -> Option<Self> {
        let p = t.c.map(|c| pose.transform_point3(c.pos));
        let normal = (p[1] - p[0]).cross(p[2] - p[0]).try_normalize()?;
        Some(Self {
            p,
            uv: t.c.map(|c| c.uv),
            normal,
            material: t.material,
        })
    }

    /// Squared distance and barycentric place of the closest point (Ericson 5.1.5).
    fn closest(&self, p: Vec3) -> (f32, Vec3) {
        let [a, b, c] = self.p;
        let (ab, ac, ap) = (b - a, c - a, p - a);
        let (d1, d2) = (ab.dot(ap), ac.dot(ap));
        let (d3, d4) = (ab.dot(p - b), ac.dot(p - b));
        let (d5, d6) = (ab.dot(p - c), ac.dot(p - c));
        let (vc, vb, va) = (d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4);
        let w = if d1 <= 0.0 && d2 <= 0.0 {
            Vec3::X
        } else if d3 >= 0.0 && d4 <= d3 {
            Vec3::Y
        } else if d6 >= 0.0 && d5 <= d6 {
            Vec3::Z
        } else if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            Vec3::new(1.0 - v, v, 0.0)
        } else if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let v = d2 / (d2 - d6);
            Vec3::new(1.0 - v, 0.0, v)
        } else if va <= 0.0 && d4 >= d3 && d5 >= d6 {
            let v = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            Vec3::new(0.0, 1.0 - v, v)
        } else {
            let sum = va + vb + vc;
            Vec3::new(va, vb, vc) / sum
        };
        ((a * w.x + b * w.y + c * w.z).distance_squared(p), w)
    }

    fn uv_at(&self, w: Vec3) -> Vec2 {
        self.uv[0] * w.x + self.uv[1] * w.y + self.uv[2] * w.z
    }

    /// Texture place of `p` if the triangle went on forever.
    fn uv_beyond(&self, p: Vec3) -> Vec2 {
        let (ab, ac, ap) = (self.p[1] - self.p[0], self.p[2] - self.p[0], p - self.p[0]);
        let (aa, bb, cc) = (ab.dot(ab), ab.dot(ac), ac.dot(ac));
        let d = (aa * cc - bb * bb).max(1e-12);
        let v = (cc * ap.dot(ab) - bb * ap.dot(ac)) / d;
        let w = (aa * ap.dot(ac) - bb * ap.dot(ab)) / d;
        self.uv_at(Vec3::new(1.0 - v - w, v, w))
    }
}

/// How many times the faces wrap around `p`. Unlike ray tests it forgives small gaps.
fn winding(faces: &[Face], p: Vec3) -> f32 {
    let mut sum = 0.0;
    for f in faces {
        let [a, b, c] = f.p.map(|q| q - p);
        let (la, lb, lc) = (a.length(), b.length(), c.length());
        let den = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
        sum += a.dot(b.cross(c)).atan2(den);
    }
    sum / std::f32::consts::TAU
}

/// Signed distance on a regular grid, negative inside.
struct Grid {
    lo: Vec3,
    cell: f32,
    n: [usize; 3],
    v: Vec<f32>,
}

impl Grid {
    fn at(&self, i: [usize; 3]) -> usize {
        i[0] + self.n[0] * (i[1] + self.n[1] * i[2])
    }

    fn build(shapes: &[(&[Face], f32)], cell: f32, margin: f32) -> Self {
        let bounds = |f: &[Face]| {
            f.iter()
                .flat_map(|f| f.p)
                .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(a, b), p| {
                    (a.min(p), b.max(p))
                })
        };
        let all = shapes.iter().map(|s| bounds(s.0));
        let (lo, hi) = all.fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |a, b| {
            (a.0.min(b.0), a.1.max(b.1))
        });
        let lo = lo - Vec3::splat(margin + cell);
        let n = ((hi + Vec3::splat(margin + cell) - lo) / cell)
            .ceil()
            .as_uvec3()
            .to_array()
            .map(|n| n as usize + 1);
        let mut out = Self {
            lo,
            cell,
            n,
            v: vec![margin; n[0] * n[1] * n[2]],
        };
        for &(s, inset) in shapes {
            let (a, b) = bounds(s);
            let a = ((a - margin - lo) / cell)
                .floor()
                .max(Vec3::ZERO)
                .as_uvec3()
                .to_array()
                .map(|v| v as usize);
            let b = ((b + margin - lo) / cell)
                .ceil()
                .as_uvec3()
                .to_array()
                .map(|v| v as usize);
            for z in a[2]..=b[2].min(n[2] - 1) {
                for y in a[1]..=b[1].min(n[1] - 1) {
                    let (mut last, mut within) = (0.0, false);
                    for x in a[0]..=b[0].min(n[0] - 1) {
                        let p = lo + Vec3::new(x as f32, y as f32, z as f32) * cell;
                        let mut d = s
                            .iter()
                            .map(|f| f.closest(p).0)
                            .fold(f32::INFINITY, f32::min)
                            .sqrt();
                        // The side can only change where the last step could reach the surface.
                        if last <= cell * 1.01 {
                            within = winding(s, p) > 0.5;
                        }
                        last = d;
                        if within {
                            d = -d;
                        }
                        let k = out.at([x, y, z]);
                        out.v[k] = out.v[k].min(d + inset);
                    }
                }
            }
        }
        out
    }

    fn blur(&mut self, sigma: f32) {
        let r = (sigma * 2.5 / self.cell).ceil() as i32;
        let kernel: Vec<f32> = (-r..=r)
            .map(|i| (-0.5 * (i as f32 * self.cell / sigma).powi(2)).exp())
            .collect();
        let sum: f32 = kernel.iter().sum();
        for axis in 0..3 {
            let step = [1, self.n[0], self.n[0] * self.n[1]][axis];
            let old = self.v.clone();
            for (k, v) in self.v.iter_mut().enumerate() {
                let i = (k / step % self.n[axis]) as i32;
                let pick = |d: i32| {
                    let j = (i + d).clamp(0, self.n[axis] as i32 - 1);
                    old[(k as i64 + i64::from(j - i) * step as i64) as usize]
                };
                *v = kernel
                    .iter()
                    .zip(-r..=r)
                    .map(|(w, d)| w * pick(d))
                    .sum::<f32>()
                    / sum;
            }
        }
    }

    /// Moves the surface until it holds the old volume.
    fn keep_volume(&mut self, inside: usize) {
        let (mut lo, mut hi) = (-0.01_f32, 0.02_f32);
        for _ in 0..18 {
            let mid = f32::midpoint(lo, hi);
            if self.v.iter().filter(|v| **v < mid).count() < inside {
                lo = mid
            } else {
                hi = mid
            }
        }
        self.v.iter_mut().for_each(|v| *v -= hi);
    }

    fn sample(&self, p: Vec3) -> f32 {
        let q = (p - self.lo) / self.cell;
        let top = Vec3::from_array(self.n.map(|n| n as f32 - 1.001));
        let q = q.clamp(Vec3::ZERO, top);
        let (i, f) = (
            q.floor().as_uvec3().to_array().map(|v| v as usize),
            q.fract(),
        );
        let mut sum = 0.0;
        for c in 0..8 {
            let o = [c & 1, c >> 1 & 1, c >> 2];
            let w: f32 = (0..3)
                .map(|a| if o[a] == 1 { f[a] } else { 1.0 - f[a] })
                .product();
            sum += w * self.v[self.at([i[0] + o[0], i[1] + o[1], i[2] + o[2]])];
        }
        sum
    }

    fn slope(&self, p: Vec3) -> Vec3 {
        let h = self.cell;
        let d = |a: Vec3| self.sample(p + a * h) - self.sample(p - a * h);
        Vec3::new(d(Vec3::X), d(Vec3::Y), d(Vec3::Z)) / (2.0 * h)
    }

    /// Surface nets: one vertex per cell the surface crosses, one quad per crossed grid edge.
    fn surface(&self) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let mut id = vec![u32::MAX; self.v.len()];
        let mut pos = Vec::new();
        for z in 0..self.n[2] - 1 {
            for y in 0..self.n[1] - 1 {
                for x in 0..self.n[0] - 1 {
                    let corner = |c: usize| [x + (c & 1), y + (c >> 1 & 1), z + (c >> 2)];
                    let v: [f32; 8] = std::array::from_fn(|c| self.v[self.at(corner(c))]);
                    let (mut sum, mut count) = (Vec3::ZERO, 0.0);
                    for a in 0..8 {
                        for b in [1, 2, 4] {
                            if a & b == 0 && (v[a] < 0.0) != (v[a | b] < 0.0) {
                                let place =
                                    |c: usize| Vec3::from_array(corner(c).map(|v| v as f32));
                                sum += place(a).lerp(place(a | b), v[a] / (v[a] - v[a | b]));
                                count += 1.0;
                            }
                        }
                    }
                    if count > 0.0 {
                        let mut p = self.lo + sum / count * self.cell;
                        for _ in 0..2 {
                            let g = self.slope(p);
                            p -= (g * self.sample(p) / g.length_squared().max(0.2))
                                .clamp_length_max(self.cell * 0.4);
                        }
                        id[self.at([x, y, z])] = pos.len() as u32;
                        pos.push(p);
                    }
                }
            }
        }
        let mut tris = Vec::new();
        let step = [1, self.n[0], self.n[0] * self.n[1]];
        for z in 1..self.n[2] - 1 {
            for y in 1..self.n[1] - 1 {
                for x in 1..self.n[0] - 1 {
                    let g = self.at([x, y, z]);
                    for a in 0..3 {
                        let (s, e) = (self.v[g] < 0.0, self.v[g + step[a]] < 0.0);
                        if s == e {
                            continue;
                        }
                        let (b, c) = (step[(a + 1) % 3], step[(a + 2) % 3]);
                        let mut q = [g - b - c, g - c, g, g - b].map(|k| id[k]);
                        if e {
                            q.reverse();
                        }
                        let at = q.map(|i| pos[i as usize]);
                        if at[0].distance_squared(at[2]) < at[1].distance_squared(at[3]) {
                            tris.extend([[q[0], q[1], q[2]], [q[0], q[2], q[3]]]);
                        } else {
                            tris.extend([[q[1], q[2], q[3]], [q[1], q[3], q[0]]]);
                        }
                    }
                }
            }
        }
        (pos, tris)
    }
}

/// Joins `which` limbs into one rounded surface that carries their texture and bends with them.
fn fuse(
    limbs: &[Limb],
    which: &[usize],
    near: &[Vec<usize>],
    cell: f32,
    round: f32,
) -> Result<Vec<([Skinned; 3], u16)>> {
    let mut shapes: Vec<(&[Face], f32)> =
        which.iter().map(|&i| (&limbs[i].faces[..], 0.0)).collect();
    // The surface runs on just inside the parts it touches. Otherwise it would round off before
    // the wrist, the ankle or the grip of a gun and leave a gap.
    let touches = |i: usize| {
        let held = limbs[i]
            .name
            .as_deref()
            .and_then(|n| n.strip_suffix(":held"));
        let ends = limbs[i].is(&["rhand", "lhand", "rfoot", "lfoot"])
            || which
                .iter()
                .any(|&w| limbs[w].is(&["rhand", "lhand", "rfoot", "lfoot"]));
        which
            .iter()
            .any(|&w| (ends && near[w].contains(&i)) || held.is_some_and(|h| limbs[w].is(&[h])))
    };
    let support: Vec<usize> = (0..limbs.len())
        .filter(|i| !which.contains(i) && touches(*i))
        .collect();
    shapes.extend(support.iter().map(|&i| (&limbs[i].faces[..], 0.005)));
    let mut grid = Grid::build(&shapes, cell, round * 2.5 + cell * 2.0);
    let inside = grid.v.iter().filter(|v| **v < 0.0).count();
    if inside < 30 {
        return Err(RemasterError::Unsuitable(format!(
            "{} is not a closed shape",
            limbs[which[0]].name.as_deref().unwrap_or("part")
        )));
    }
    // A blur eats thin wrists more than thighs. Give back what a second blur would take, which
    // restores the girth of each limb and still leaves the corners round.
    grid.blur(round);
    let once = grid.v.clone();
    grid.blur(round);
    grid.v
        .iter_mut()
        .zip(once)
        .for_each(|(v, o)| *v = 2.0 * o - *v);
    grid.keep_volume(inside);
    let (pos, mut tris) = grid.surface();
    if !support.is_empty() {
        let own: Vec<bool> = pos
            .iter()
            .map(|p| which.iter().any(|&i| limbs[i].reach(*p) < 0.018))
            .collect();
        tris.retain(|t| t.iter().any(|&i| own[i as usize]));
    }
    let normals: Vec<Vec3> = pos
        .iter()
        .map(|p| grid.slope(*p).normalize_or(Vec3::Y))
        .collect();

    // Faces buried in a neighbour (the caps of a limb) must not lend their texture.
    let mut faces = Vec::new();
    for &i in which {
        let hidden = |p: Vec3| {
            which
                .iter()
                .any(|&o| o != i && winding(&limbs[o].faces, p) > 0.5)
        };
        let shows = |f: &&Face| {
            let mid = (f.p[0] + f.p[1] + f.p[2]) / 3.0;
            !(hidden(mid) && f.p.iter().all(|p| hidden(p.lerp(mid, 0.1))))
        };
        faces.extend(limbs[i].faces.iter().filter(shows).copied());
    }
    let charts = charts(&faces);
    // A face looking the other way is further than it seems.
    let find = |chart: &[usize], p: Vec3, n: Vec3| {
        chart
            .iter()
            .map(|&f| {
                let (d, w) = faces[f].closest(p);
                (d.sqrt() + 0.014 * (1.0 - n.dot(faces[f].normal)), f, w)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap_or((f32::INFINITY, 0, Vec3::X))
    };
    let far: Vec<Vec<f32>> = pos
        .iter()
        .zip(&normals)
        .map(|(p, n)| charts.iter().map(|c| find(c, *p, *n).0).collect())
        .collect();
    let label: Vec<usize> = far
        .iter()
        .map(|d| {
            (0..d.len())
                .min_by(|a, b| d[*a].total_cmp(&d[*b]))
                .unwrap_or(0)
        })
        .collect();
    let bends = smooth_weights(
        limbs.len(),
        &tris,
        pos.iter()
            .map(|p| weights(limbs, near, which, *p))
            .collect(),
    );

    let mut out = Vec::new();
    let mut emit = |chart: usize, c: [Skinned; 3]| {
        let mid = (c[0].0.pos + c[1].0.pos + c[2].0.pos) / 3.0;
        let normal = (c[0].0.normal + c[1].0.normal + c[2].0.normal).normalize_or(Vec3::Y);
        let (_, home, _) = find(&charts[chart], mid, normal);
        let mut c = c;
        for v in &mut c {
            let (_, f, w) = find(&charts[chart], v.0.pos, v.0.normal);
            v.0.uv = faces[f].uv_at(w);
        }
        // Corners on both sides of a wrap-around seam would smear the whole sheet over it.
        let size = |a: Vec2, b: Vec2, c: Vec2| a.distance(b).max(b.distance(c)).max(c.distance(a));
        let beyond = c.each_ref().map(|v| faces[home].uv_beyond(v.0.pos));
        if size(c[0].0.uv, c[1].0.uv, c[2].0.uv)
            > 2.5 * size(beyond[0], beyond[1], beyond[2]) + 0.004
        {
            for (v, uv) in c.iter_mut().zip(beyond) {
                v.0.uv = uv;
            }
        }
        out.push((c, faces[home].material));
    };
    let vertex = |i: u32| -> Skinned {
        let i = i as usize;
        (
            SmoothCorner {
                pos: pos[i],
                normal: normals[i],
                uv: Vec2::ZERO,
            },
            bends[i].clone(),
        )
    };
    // Where two charts meet, cut the triangle on the line equally far from both.
    let cut = |a: u32, b: u32| -> Skinned {
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        let (la, lb) = (label[a as usize], label[b as usize]);
        let (fa, fb) = (&far[a as usize], &far[b as usize]);
        let (da, db) = ((fa[lb] - fa[la]).max(0.0), (fb[la] - fb[lb]).max(0.0));
        mix(
            &vertex(a),
            &vertex(b),
            (da / (da + db).max(1e-9)).clamp(0.04, 0.96),
        )
    };
    for t in &tris {
        let l = t.map(|i| label[i as usize]);
        if l[0] == l[1] && l[1] == l[2] {
            emit(l[0], t.map(vertex));
        } else if let Some(k) = (0..3).find(|&k| l[(k + 1) % 3] == l[(k + 2) % 3]) {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let (ab, ac) = (cut(a, b), cut(a, c));
            emit(l[k], [vertex(a), ab.clone(), ac.clone()]);
            emit(l[(k + 1) % 3], [ab.clone(), vertex(b), vertex(c)]);
            emit(l[(k + 1) % 3], [ab, vertex(c), ac]);
        } else {
            let mid = mix(
                &mix(&vertex(t[0]), &vertex(t[1]), 0.5),
                &vertex(t[2]),
                1.0 / 3.0,
            );
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                emit(l[k], [vertex(a), cut(a, b), mid.clone()]);
                emit(l[k], [vertex(a), mid.clone(), cut(c, a)]);
            }
        }
    }
    Ok(out)
}

fn mix(a: &Skinned, b: &Skinned, t: f32) -> Skinned {
    let mut w =
        a.1.iter()
            .map(|(i, w)| (*i, w * (1.0 - t)))
            .collect::<Vec<_>>();
    for (i, v) in &b.1 {
        match w.iter_mut().find(|o| o.0 == *i) {
            Some(o) => o.1 += v * t,
            None => w.push((*i, v * t)),
        }
    }
    (a.0.lerp(b.0, t), w)
}

/// Faces joined by edges that are also joined in the texture.
fn charts(faces: &[Face]) -> Vec<Vec<usize>> {
    let key = |f: &Face, k: usize| {
        let (p, uv) = (
            (f.p[k] * 1000.0).round().as_ivec3(),
            (f.uv[k] * 1000.0).round().as_ivec2(),
        );
        (f.material, p.to_array(), uv.to_array())
    };
    let mut group: Vec<usize> = (0..faces.len()).collect();
    let mut edges = std::collections::HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (key(f, k), key(f, (k + 1) % 3));
            let o = *edges
                .entry(if a < b { (a, b) } else { (b, a) })
                .or_insert(i);
            let (from, to) = (group[i], group[o]);
            group
                .iter_mut()
                .filter(|g| **g == from)
                .for_each(|g| *g = to);
        }
    }
    let mut out = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    for (i, g) in group.into_iter().enumerate() {
        out.entry(g).or_default().push(i);
    }
    out.into_values().collect()
}

/// How much each limb pulls a point: the ones it lies in or near, and only direct neighbours.
fn weights(limbs: &[Limb], near: &[Vec<usize>], own: &[usize], p: Vec3) -> Vec<(usize, f32)> {
    let first = own
        .iter()
        .map(|&i| {
            (
                i,
                if own.len() == 1 {
                    0.0
                } else {
                    limbs[i].reach(p)
                },
            )
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(own[0], |v| v.0);
    let pull = |i: usize| {
        (
            i,
            (-0.5 * (limbs[i].reach(p) / 0.02).powi(2)).exp() + if i == first { 1e-4 } else { 0.0 },
        )
    };
    normalized(near[first].iter().map(|&i| pull(i)).collect())
}

fn normalized(mut w: Vec<(usize, f32)>) -> Vec<(usize, f32)> {
    w.sort_by(|a, b| b.1.total_cmp(&a.1));
    w.truncate(4);
    let sum: f32 = w.iter().map(|w| w.1).sum();
    w.iter_mut().for_each(|w| w.1 /= sum);
    w
}

/// Averages with the neighbours a few times, so a bend spreads like cloth and flesh.
fn smooth_weights(
    limbs: usize,
    tris: &[[u32; 3]],
    start: Vec<Vec<(usize, f32)>>,
) -> Vec<Vec<(usize, f32)>> {
    let mut w = vec![vec![0.0_f32; limbs]; start.len()];
    for (w, s) in w.iter_mut().zip(&start) {
        for (i, v) in s {
            w[*i] = *v;
        }
    }
    for _ in 0..4 {
        let mut sum = w.clone();
        let mut count = vec![1.0_f32; w.len()];
        for t in tris {
            for k in 0..3 {
                let (a, b) = (t[k] as usize, t[(k + 1) % 3] as usize);
                for (to, from) in [(a, b), (b, a)] {
                    sum[to].iter_mut().zip(&w[from]).for_each(|(s, v)| *s += v);
                    count[to] += 1.0;
                }
            }
        }
        for ((w, s), c) in w.iter_mut().zip(sum).zip(count) {
            w.iter_mut().zip(s).for_each(|(w, s)| *w = s / c);
        }
    }
    w.into_iter()
        .map(|w| normalized(w.into_iter().enumerate().filter(|w| w.1 > 0.002).collect()))
        .collect()
}

fn collect(limbs: &[Limb], tris: &[([Skinned; 3], u16)]) -> Vec<Part> {
    let mut out =
        std::collections::BTreeMap::<u16, (Part, std::collections::HashMap<[u32; 8], u32>)>::new();
    for (t, m) in tris {
        let (part, seen) = out.entry(*m).or_insert_with(|| {
            let skin = Skin {
                nodes: limbs.iter().map(|l| l.node as u32).collect(),
                inverse_bind: limbs
                    .iter()
                    .map(|l| l.bind.inverse().to_cols_array())
                    .collect(),
                ..Skin::default()
            };
            let part = Part {
                name: "person".into(),
                kind: Kind::Body,
                material: *m,
                skin: Some(skin),
                ..Part::default()
            };
            (part, Default::default())
        });
        for (c, w) in t {
            let (p, n, uv) = (c.pos.to_array(), c.normal.to_array(), c.uv.to_array());
            let key = [p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1]].map(f32::to_bits);
            let next = part.positions.len() as u32;
            let i = *seen.entry(key).or_insert(next);
            part.indices.push(i);
            if i < next {
                continue;
            }
            part.positions.push(p);
            part.normals.push(n);
            part.uvs.push(uv);
            if let Some(s) = &mut part.skin {
                let w = normalized(w.clone());
                s.joints
                    .push(std::array::from_fn(|k| w.get(k).map_or(0, |w| w.0 as u16)));
                s.weights
                    .push(std::array::from_fn(|k| w.get(k).map_or(0.0, |w| w.1)));
            }
        }
    }
    out.into_values().map(|p| p.0).collect()
}

/// Color, normal and roughness for clothes, skin, hair and dark glasses. `shiny` is the alpha
/// mask some heads carry for their glasses.
pub fn person_maps(name: &str, art: &Rgba, shiny: bool) -> [Texture; 3] {
    let big = enlarge_art(art, SCALE, false);
    let (w, h) = (big.w, big.h);
    let light = Field::new(w, h, big.px.iter().map(lum).collect(), false).blur(1);
    let base = light.blur(SCALE * 3);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut height = vec![0.0; w * h];
    let (mut color, mut orm) = (Vec::with_capacity(w * h * 4), Vec::with_capacity(w * h * 4));
    for (i, p) in big.px.iter().enumerate() {
        let (x, y) = (i % w, i / w);
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let ease = |a: f32, b: f32, v: f32| {
            let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // Skin is orange to brown: red above green above blue.
        let skin =
            ease(0.04, 0.10, p[0] - p[1]) * ease(0.02, 0.07, p[1] - p[2]) * ease(0.18, 0.30, p[0]);
        let glasses = if shiny { ease(0.4, 0.6, p[3]) } else { 0.0 };
        let fine = noise(u, v, (w / 3) as i32, 11) - 0.5;
        // Woven cloth: threads over and under each other.
        let weave = ((x as f32 * 1.57).sin() * (y as f32 * 1.57).sin()) * 0.5;
        let relief = (light.v[i] - base.v[i]).clamp(-0.25, 0.25);
        let cloth = (1.0 - skin) * (1.0 - glasses);
        height[i] = relief * (0.016 * cloth + 0.007 * skin)
            + 0.00015 * weave * cloth
            + 0.0005 * fine * skin;
        // The originals have shading painted in at full strength; real light adds its own.
        let flat = 1.0 + 0.35 * (-relief).clamp(0.0, 0.2) * 2.0;
        let shade = flat * (1.0 + fine * 0.05);
        for v in &p[..3] {
            color.push(byte(v * shade * (1.0 - glasses) + 0.012 * glasses));
        }
        color.push(255);
        let ao = 1.0 - (-relief * 1.6).clamp(0.0, 0.35);
        let rough = 0.88 * cloth + (0.52 + fine * 0.12) * skin + 0.08 * glasses;
        orm.extend([byte(ao), byte(rough), 0, 255]);
    }
    let height = Field::new(w, h, height, false);
    let texture = |suffix: &str, srgb, rgba8| Texture {
        name: format!("{name}#{suffix}"),
        width: w as u32,
        height: h as u32,
        srgb,
        rgba8,
    };
    [
        texture("color", true, color),
        // A body sheet spans about 2 m.
        texture("normal", false, normal_map(&height, 2.0 / w as f32)),
        texture("orm", false, orm),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_part_names_map_to_joints() {
        assert_eq!(limb("ped1_RULEG").as_deref(), Some("ruleg"));
        assert_eq!(limb("jnt18"), None);
        // A child may bend with only one parent.
        for (i, a) in JOINTS.iter().enumerate() {
            assert!(JOINTS[..i].iter().all(|b| a.0 != b.0));
        }
    }

    #[test]
    fn two_boxes_fuse_into_one_closed_round_limb_that_bends_at_the_joint() {
        let limb = |name: &str, y: f32| {
            let pose = Mat4::from_translation(Vec3::new(0.0, y, 0.0));
            let tris: Vec<Tri> = crate::mesh::tests::cube()
                .iter()
                .map(|t| Tri {
                    c: t.c.map(|c| Corner {
                        pos: c.pos * Vec3::new(0.06, 0.2, 0.06),
                        ..c
                    }),
                    ..*t
                })
                .collect();
            let faces = tris.iter().filter_map(|t| Face::new(t, pose)).collect();
            Limb {
                node: 0,
                name: Some(name.into()),
                bind: pose,
                rest: pose,
                tris,
                faces,
            }
        };
        let limbs = [limb("ruleg", 0.0), limb("rlleg", -0.36)];
        let near = [vec![0, 1], vec![1, 0]];
        let made = fuse(&limbs, &[0, 1], &near, 0.015, 0.017).unwrap();
        let tris: Vec<[Vec3; 3]> = made
            .iter()
            .map(|t| [0, 1, 2].map(|k| t.0[k].0.pos))
            .collect();
        assert!(crate::mesh::open_edge_length(tris.iter().copied()) < 0.01);
        let volume: f32 = tris.iter().map(|t| t[0].dot(t[1].cross(t[2])) / 6.0).sum();
        // 12 x 12 x 76 cm, wound outwards.
        assert!((volume - 0.01094).abs() < 0.0009, "{volume}");
        for (c, w) in made.iter().flat_map(|t| &t.0) {
            assert!((w.iter().map(|w| w.1).sum::<f32>() - 1.0).abs() < 1e-3);
            let thigh = w.iter().find(|w| w.0 == 0).map_or(0.0, |w| w.1);
            assert!(c.pos.y < 0.0 || thigh > 0.98);
            assert!(c.pos.y > -0.36 || thigh < 0.02);
        }
    }
}
