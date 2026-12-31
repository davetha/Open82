//! Round tyres and rims with real depth, turned from the original wheel's size and side art.

use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use crate::mesh::Tri;
use crate::paint::{Field, Rgba, enlarge_art, luminance, normal_map};
use crate::{Kind, Part, RemasterError, Result, Texture};

const SPOKES: usize = 120;
const RINGS: usize = 26;
const TYRE_STEPS: usize = 72;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelShape {
    pub radius: f32,
    /// Lateral extent, along the axle.
    pub low: f32,
    pub high: f32,
    /// +1 when the outside faces +X.
    pub side: f32,
    /// Side art lookup: `uv = center + y * down + z * across`.
    center: Vec2,
    along_y: Vec2,
    along_z: Vec2,
    material: u16,
}

impl WheelShape {
    /// SBX material of the side art.
    pub fn material(&self) -> u16 {
        self.material
    }

    fn uv(&self, y: f32, z: f32) -> Vec2 {
        self.center + self.along_y * y + self.along_z * z
    }
}

/// Measures the wheel and fits its side art to the axle.
pub fn measure(tris: &[Tri], left: bool) -> Result<WheelShape> {
    let bad = |why: &str| Err(RemasterError::Unsuitable(format!("wheel: {why}")));
    let side = if left { 1.0 } else { -1.0 };
    let points = || tris.iter().flat_map(|t| t.c.map(|c| c.pos));
    let radius = points()
        .map(|p| Vec2::new(p.y, p.z).length())
        .fold(0.0, f32::max);
    let low = points().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let high = points().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    if !(0.1..3.0).contains(&radius) || !(0.02..3.0).contains(&(high - low)) {
        return bad("unusual size");
    }
    let bottom = points().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let front = points().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max);
    if bottom > -radius * 0.8 || front < radius * 0.8 {
        return bad("not centered on its axle");
    }
    // The outside is the face whose art covers the most area.
    let mut sums = std::collections::HashMap::<u16, f32>::new();
    let outer: Vec<&Tri> = tris
        .iter()
        .filter(|t| {
            let [a, b, c] = t.c.map(|c| c.pos);
            let n = (b - a).cross(c - a);
            n.x * side > n.length() * 0.7
        })
        .collect();
    for t in &outer {
        let [a, b, c] = t.c.map(|c| c.pos);
        *sums.entry(t.material).or_default() += (b - a).cross(c - a).length();
    }
    let Some((&material, _)) = sums
        .iter()
        .max_by(|a, b| a.1.total_cmp(b.1).then(a.0.cmp(b.0)))
    else {
        return bad("no outer face");
    };
    let (mut n, mut m, mut r) = (0.0_f64, [[0.0_f64; 3]; 3], [[0.0_f64; 3]; 2]);
    for c in outer
        .iter()
        .filter(|t| t.material == material)
        .flat_map(|t| t.c)
    {
        let row = [1.0, f64::from(c.pos.y), f64::from(c.pos.z)];
        for i in 0..3 {
            for j in 0..3 {
                m[i][j] += row[i] * row[j];
            }
            r[0][i] += row[i] * f64::from(c.uv.x);
            r[1][i] += row[i] * f64::from(c.uv.y);
        }
        n += 1.0;
    }
    let (Some(u), Some(v)) = (solve3(m, r[0]), solve3(m, r[1])) else {
        return bad("side art cannot be fitted");
    };
    let shape = WheelShape {
        radius,
        low,
        high,
        side,
        center: Vec2::new(u[0] as f32, v[0] as f32),
        along_y: Vec2::new(u[1] as f32, v[1] as f32),
        along_z: Vec2::new(u[2] as f32, v[2] as f32),
        material,
    };
    let error: f32 = outer
        .iter()
        .filter(|t| t.material == material)
        .flat_map(|t| t.c)
        .map(|c| shape.uv(c.pos.y, c.pos.z).distance(c.uv))
        .sum();
    if error / n as f32 > 0.06 || shape.along_y.length() < 1e-3 || shape.along_z.length() < 1e-3 {
        return bad("side art is not a flat disc");
    }
    Ok(shape)
}

fn solve3(m: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let m = glam::DMat3::from_cols_array_2d(&m);
    (m.determinant().abs() > 1e-12).then(|| (m.inverse() * glam::DVec3::from_array(r)).to_array())
}

/// Brightness of the side art around the axle.
struct Disc {
    /// Rim edge as a share of the wheel radius.
    rim: f32,
    /// How deep dark areas are cut, in meters.
    cut: f32,
    dark: f32,
    bright: f32,
    lum: Field,
}

fn read_disc(shape: &WheelShape, art: &Rgba) -> Disc {
    let lum = Field::new(
        art.w,
        art.h,
        art.px.iter().map(|p| luminance(*p)).collect(),
        true,
    );
    let color = |c: usize| Field::new(art.w, art.h, art.px.iter().map(|p| p[c]).collect(), true);
    let (red, blue) = (color(0), color(2));
    let ring = |share: f32| -> (f32, f32, f32) {
        let mut v: Vec<f32> = Vec::with_capacity(64);
        let mut chroma = 0.0;
        for i in 0..64 {
            let a = i as f32 / 64.0 * TAU;
            let r = share * shape.radius;
            let uv = shape.uv(a.cos() * r, a.sin() * r);
            v.push(lum.sample(uv));
            chroma += (red.sample(uv) - blue.sample(uv)).abs() / 64.0;
        }
        let mean = v.iter().sum::<f32>() / 64.0;
        let var = v.iter().map(|l| (l - mean).powi(2)).sum::<f32>() / 64.0;
        (mean, var.sqrt(), chroma)
    };
    // Rubber is dark and grey. The rim starts at the outermost ring that is not.
    let rim = (30..88)
        .rev()
        .map(|i| i as f32 / 100.0)
        .find(|&s| {
            let (mean, _, chroma) = ring(s);
            mean > 0.21 || chroma > 0.12
        })
        .unwrap_or(0.62)
        .clamp(0.42, 0.86);
    let mut all = Vec::new();
    let mut uneven = 0.0_f32;
    for i in 2..20 {
        let share = rim * i as f32 / 20.0;
        let (_, spread, _) = ring(share);
        uneven = uneven.max(spread);
        for k in 0..64 {
            let a = k as f32 / 64.0 * TAU;
            let r = share * shape.radius;
            all.push(lum.sample(shape.uv(a.cos() * r, a.sin() * r)));
        }
    }
    all.sort_by(f32::total_cmp);
    let at = |s: f32| all[((all.len() - 1) as f32 * s) as usize];
    let width = shape.high - shape.low;
    // Rings mean a pressed steel disc, uneven rings mean spokes with holes between them.
    let cut = if uneven > 0.10 {
        (width * 0.24).min(0.075)
    } else {
        (width * 0.06).min(0.018)
    };
    Disc {
        rim,
        cut,
        dark: at(0.08),
        bright: at(0.85).max(at(0.08) + 0.05),
        lum,
    }
}

struct Grid {
    pos: Vec<Vec3>,
    uv: Vec<Vec2>,
    cols: usize,
}

impl Grid {
    /// `outside`: rows run away from the axle on the +X side, or towards it on the other.
    fn part(self, name: &str, kind: Kind, material: u16, outside: bool) -> Part {
        let rows = self.pos.len() / self.cols;
        let mut indices = Vec::with_capacity(rows * self.cols * 6);
        for r in 0..rows - 1 {
            for c in 0..self.cols - 1 {
                let i = (r * self.cols + c) as u32;
                let (a, b, d, e) = (i, i + 1, i + self.cols as u32, i + self.cols as u32 + 1);
                let quad = if outside {
                    [a, d, b, b, d, e]
                } else {
                    [a, b, d, b, e, d]
                };
                indices.extend(quad);
            }
        }
        let mut normals = vec![Vec3::ZERO; self.pos.len()];
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| self.pos[i as usize]);
            let n = (b - a).cross(c - a);
            for i in t {
                normals[*i as usize] += n;
            }
        }
        // First and last column are the same points.
        for r in 0..rows {
            let (a, b) = (r * self.cols, r * self.cols + self.cols - 1);
            let sum = normals[a] + normals[b];
            (normals[a], normals[b]) = (sum, sum);
        }
        Part {
            name: name.into(),
            node: None,
            kind,
            material,
            tint: [255; 3],
            positions: self.pos.iter().map(|p| p.to_array()).collect(),
            normals: normals
                .iter()
                .map(|n| n.normalize_or(Vec3::X).to_array())
                .collect(),
            uvs: self.uv.iter().map(|u| u.to_array()).collect(),
            indices,
            skin: None,
        }
    }
}

/// Builds one wheel in the frame of its original. The first part is the rim, the second the tyre.
pub fn build(shape: &WheelShape, art: &Rgba, tread_material: u16) -> Vec<Part> {
    let disc = read_disc(shape, art);
    let r = shape.radius;
    let rim = disc.rim * r;
    let half = (shape.high - shape.low) * 0.5;
    let mid = (shape.high + shape.low) * 0.5;
    let at = |radius: f32, out: f32, a: f32| {
        Vec3::new(mid + out * shape.side, a.cos() * radius, a.sin() * radius)
    };

    // Tyre: outer bead, bulging sidewall, shoulder, grooved tread, and the same inwards.
    let wall = r - rim;
    let mut line: Vec<(f32, f32)> = vec![
        (rim * 0.995, half * 0.70),
        (rim * 1.0, half * 0.84),
        (rim + wall * 0.08, half * 0.90),
        (rim + wall * 0.20, half * 0.945),
        (rim + wall * 0.26, half * 0.965),
        (rim + wall * 0.30, half * 0.985),
        (rim + wall * 0.42, half * 0.998),
        (rim + wall * 0.55, half * 0.99),
        (rim + wall * 0.68, half * 0.965),
        (rim + wall * 0.80, half * 0.925),
        (rim + wall * 0.90, half * 0.865),
        (rim + wall * 0.96, half * 0.80),
        (r * 0.996, half * 0.74),
    ];
    let depth = (wall * 0.10).min(0.012);
    for (center, width) in [(0.52, 0.045), (0.18, 0.055)] {
        for (out, d) in [
            (width, 0.0),
            (width * 0.6, 1.0),
            (-width * 0.6, 1.0),
            (-width, 0.0),
        ] {
            line.push((r - depth * d, half * (center + out)));
        }
    }
    let mirror: Vec<(f32, f32)> = line.iter().rev().map(|(r, x)| (*r, -x)).collect();
    line.extend(mirror);
    let mut tyre = Grid {
        pos: Vec::new(),
        uv: Vec::new(),
        cols: TYRE_STEPS + 1,
    };
    for (radius, out) in &line {
        // The sheet maps width to V: tread in the middle half, walls outside of it.
        let v = if *radius > r * 0.985 - depth {
            0.5 - out / half * 0.25 / 0.74
        } else {
            let wall = ((radius - rim) / wall).clamp(0.0, 1.0) * 0.24;
            if *out > 0.0 { wall } else { 1.0 - wall }
        };
        for c in 0..=TYRE_STEPS {
            let a = c as f32 / TYRE_STEPS as f32 * TAU;
            tyre.pos.push(at(*radius, *out, a));
            tyre.uv
                .push(Vec2::new(c as f32 / TYRE_STEPS as f32 * 24.0, v));
        }
    }

    // Rim: rolled lip, barrel, then the face pushed in where the art is dark.
    let face = rim * 0.88;
    let floor = half * 0.42;
    let mut rows: Vec<(f32, f32, bool)> = vec![
        (rim * 1.005, half * 0.66, false),
        (rim * 1.005, half * 0.83, false),
        (rim * 0.995, half * 0.875, false),
        (rim * 0.975, half * 0.885, false),
        (rim * 0.955, half * 0.87, false),
        (rim * 0.94, half * 0.82, false),
        (rim * 0.925, half * 0.60, false),
    ];
    for i in 0..=RINGS {
        let share = 1.0 - i as f32 / RINGS as f32;
        let dome = half * 0.20 * (1.0 - share * share);
        rows.push((face * share, floor + dome, true));
    }
    let soft = disc.lum.blur(usize::from(art.w > 48));
    let mut wheel = Grid {
        pos: Vec::new(),
        uv: Vec::new(),
        cols: SPOKES + 1,
    };
    for (radius, out, on_face) in rows {
        for c in 0..=SPOKES {
            let a = (c % SPOKES) as f32 / SPOKES as f32 * TAU;
            let uv = shape.uv(a.cos() * radius, a.sin() * radius);
            let mut x = out;
            if on_face {
                let level = (soft.sample(uv) - disc.dark) / (disc.bright - disc.dark);
                let level = level.clamp(0.0, 1.0);
                // Steep sides: a hole is a hole, not a dent.
                let level = level * level * (3.0 - 2.0 * level);
                let rejoin = ((face - radius) / (face * 0.05)).clamp(0.0, 1.0);
                x -= disc.cut * (1.0 - level) * rejoin;
            }
            wheel.pos.push(at(radius, x, a));
            wheel.uv.push(uv);
        }
    }
    // Close the back so daylight never shows through.
    let mut back = Grid {
        pos: Vec::new(),
        uv: Vec::new(),
        cols: SPOKES / 4 + 1,
    };
    for radius in [rim * 1.01, 0.0] {
        for c in 0..=SPOKES / 4 {
            let a = c as f32 / (SPOKES / 4) as f32 * TAU;
            back.pos.push(at(radius, -half * 0.55, a));
            back.uv.push(Vec2::new(0.0, 0.02));
        }
    }
    let out = shape.side > 0.0;
    vec![
        wheel.part("rim", Kind::Rim, shape.material, !out),
        tyre.part("tyre", Kind::Tyre, tread_material, out),
        back.part("back", Kind::Tyre, tread_material, out),
    ]
}

/// Sharp rim color, normal and roughness/metal maps from the 64-texel side art.
pub fn rim_maps(name: &str, art: &Rgba) -> [Texture; 3] {
    let scale = (512 / art.w.max(1)).clamp(1, 8);
    let first = enlarge_art(art, if scale >= 8 { 4 } else { scale }, true);
    let big = if scale >= 8 {
        enlarge_art(&first, 2, true)
    } else {
        first
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let step = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let (mut color, mut orm) = (Vec::new(), Vec::new());
    let mut height = Vec::with_capacity(big.px.len());
    for p in &big.px {
        let lum = luminance(*p);
        let chroma = p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]);
        let grey = 1.0 - step(0.08, 0.2, chroma);
        let metal = step(0.18, 0.42, lum) * grey;
        for c in p.iter().take(3) {
            // Bare metal is bright; the painted shading on it only dims the mirror image.
            color.push(byte(c * (1.0 - metal) + (0.55 + 0.45 * c) * 0.9 * metal));
        }
        color.push(255);
        let rough = 0.55 - 0.37 * metal - 0.2 * (1.0 - grey);
        orm.extend([255, byte(rough), byte(metal), 255]);
        height.push(lum * 0.004);
    }
    let (w, h) = (big.w, big.h);
    let height = Field::new(w, h, height, true).blur(1);
    let texture = |suffix: &str, srgb: bool, rgba8: Vec<u8>| Texture {
        name: format!("{name}#{suffix}"),
        width: w as u32,
        height: h as u32,
        srgb,
        rgba8,
    };
    [
        texture("color", true, color),
        texture("normal", false, normal_map(&height, 0.85 / w as f32)),
        texture("orm", false, orm),
    ]
}

/// One repeat of tyre rubber: tread blocks in the middle half, lettering-like ribs on the walls.
pub fn tyre_maps() -> [Texture; 3] {
    const N: usize = 256;
    let mut height = Vec::with_capacity(N * N);
    let (mut color, mut orm) = (Vec::new(), Vec::new());
    for y in 0..N {
        for x in 0..N {
            let (u, v) = (x as f32 / N as f32, y as f32 / N as f32);
            let across = (v - 0.5).abs() / 0.25;
            let tread = v > 0.25 && v < 0.75;
            let (mut h, mut worn) = (0.0_f32, 0.0);
            if tread {
                // Two slanted cuts per repeat, offset between the ribs.
                let rib = (across * 3.0).floor();
                let slant = u * 2.0 + across * 0.55 * (v - 0.5).signum() + rib * 0.33;
                let cut = (slant.fract() - 0.5).abs() * 2.0;
                h = if cut < 0.16 && rib < 3.0 { -1.0 } else { 0.0 };
                let sipe = ((slant * 3.0).fract() - 0.5).abs() * 2.0;
                if sipe < 0.10 {
                    h = h.min(-0.45);
                }
                worn = 1.0;
            } else {
                let wall = (v.min(1.0 - v) / 0.24).clamp(0.0, 1.0);
                if wall > 0.80 && (u * 8.0).fract() < 0.32 {
                    h = -0.5;
                }
                if (0.30..0.33).contains(&wall) || (0.72..0.75).contains(&wall) {
                    h = 0.5;
                }
            }
            height.push(h * 0.0035);
            let noise = ((x * 73 + y * 179 + x * y * 7) % 251) as f32 / 251.0;
            let shade = 0.115 + 0.03 * worn + 0.012 * noise + if h < -0.4 { -0.05 } else { 0.0 };
            let c = (shade * 255.0) as u8;
            color.extend([c, c, (shade * 250.0) as u8, 255]);
            let rough = if tread { 0.92 } else { 0.72 };
            let ao = if h < -0.9 { 0.35 } else { 1.0 };
            orm.extend([(ao * 255.0) as u8, (rough * 255.0) as u8, 0, 255]);
        }
    }
    let height = Field::new(N, N, height, true).blur(1);
    let texture = |suffix: &str, srgb: bool, rgba8: Vec<u8>| Texture {
        name: format!("tyre#{suffix}"),
        width: N as u32,
        height: N as u32,
        srgb,
        rgba8,
    };
    [
        texture("color", true, color),
        texture("normal", false, normal_map(&height, 0.0011)),
        texture("orm", false, orm),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Corner;

    fn prism(sides: usize, left: bool) -> Vec<Tri> {
        let side = if left { 1.0 } else { -1.0 };
        let rim = |i: usize, x: f32| {
            let a = i as f32 / sides as f32 * TAU;
            let p = Vec3::new(x, a.cos() * 0.4, a.sin() * 0.4);
            Corner {
                pos: p,
                uv: Vec2::new(0.5 + p.z * 1.2, 0.5 - p.y * 1.2),
            }
        };
        let hub = Corner {
            pos: Vec3::new(0.3 * side, 0.0, 0.0),
            uv: Vec2::splat(0.5),
        };
        let mut out = Vec::new();
        for i in 0..sides {
            let (a, b) = (rim(i, 0.3 * side), rim(i + 1, 0.3 * side));
            let (c, d) = (rim(i, 0.0), rim(i + 1, 0.0));
            let (a, b, c, d) = if left { (a, b, c, d) } else { (b, a, d, c) };
            out.push(Tri {
                c: [hub, a, b],
                material: 1,
            });
            out.push(Tri {
                c: [a, c, b],
                material: 0,
            });
            out.push(Tri {
                c: [b, c, d],
                material: 0,
            });
        }
        out
    }

    #[test]
    fn a_twelve_sided_wheel_becomes_round_at_the_same_size() {
        for left in [true, false] {
            let shape = measure(&prism(12, left), left).unwrap();
            assert!((shape.radius - 0.4).abs() < 1e-4);
            let art = Rgba {
                w: 64,
                h: 64,
                px: vec![[0.5, 0.5, 0.5, 1.0]; 64 * 64],
            };
            let parts = build(&shape, &art, 0);
            let reach = |p: &Part| {
                p.positions
                    .iter()
                    .map(|p| Vec2::new(p[1], p[2]).length())
                    .fold(0.0, f32::max)
            };
            assert!(
                (reach(&parts[1]) - 0.4).abs() < 0.004,
                "{}",
                reach(&parts[1])
            );
            // The rim faces outwards.
            let out: f32 = parts[0].normals.iter().map(|n| n[0]).sum();
            assert_eq!(out > 0.0, left);
            let x = parts.iter().flat_map(|p| &p.positions).map(|p| p[0].abs());
            assert!(x.fold(0.0, f32::max) <= 0.301);
        }
    }
}
