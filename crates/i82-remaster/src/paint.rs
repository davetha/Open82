//! Reads a painted 1999 car sheet and works out what each part of it is made of: glass, chrome,
//! rubber, paint and the thin dark lines that stand for gaps between panels.

use std::collections::HashMap;

use glam::{Vec2, Vec3};

use crate::Texture;

/// Fine texels per original texel.
pub const SCALE: usize = 4;

#[derive(Debug, Clone, Default)]
pub struct Rgba {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[f32; 4]>,
}

impl Rgba {
    pub fn new(w: u32, h: u32, bytes: &[u8]) -> Self {
        let px = bytes.as_chunks::<4>().0;
        Self {
            w: w as usize,
            h: h as usize,
            px: px.iter().map(|p| p.map(|c| f32::from(c) / 255.0)).collect(),
        }
    }
}

pub fn luminance(p: [f32; 4]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

/// One channel of texture-space data.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub v: Vec<f32>,
    /// Repeats at the borders instead of stopping there.
    pub wrap: bool,
}

impl Field {
    pub fn new(w: usize, h: usize, v: Vec<f32>, wrap: bool) -> Self {
        Self { w, h, v, wrap }
    }

    pub fn at(&self, x: isize, y: isize) -> f32 {
        let (w, h) = (self.w as isize, self.h as isize);
        let (x, y) = if self.wrap {
            (x.rem_euclid(w), y.rem_euclid(h))
        } else {
            (x.clamp(0, w - 1), y.clamp(0, h - 1))
        };
        self.v[(y * w + x) as usize]
    }

    /// Bilinear lookup in texture coordinates.
    pub fn sample(&self, uv: Vec2) -> f32 {
        let x = uv.x * self.w as f32 - 0.5;
        let y = uv.y * self.h as f32 - 0.5;
        let (fx, fy) = (x.floor(), y.floor());
        let (tx, ty) = (x - fx, y - fy);
        let (x, y) = (fx as isize, fy as isize);
        let top = self.at(x, y) * (1.0 - tx) + self.at(x + 1, y) * tx;
        let low = self.at(x, y + 1) * (1.0 - tx) + self.at(x + 1, y + 1) * tx;
        top * (1.0 - ty) + low * ty
    }

    /// Cubic B-spline enlargement: blurry, but its contours are smooth curves without steps.
    pub fn enlarge(&self, scale: usize) -> Self {
        let row = |src: &Self, vertical: bool| {
            let (w, h) = if vertical {
                (src.w, src.h * scale)
            } else {
                (src.w * scale, src.h)
            };
            let mut v = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let i = if vertical { y } else { x };
                    let s = (i as f32 + 0.5) / scale as f32 - 0.5;
                    let base = s.floor();
                    let t = s - base;
                    let k = [
                        (1.0 - t).powi(3) / 6.0,
                        (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
                        (-3.0 * t * t * t + 3.0 * t * t + 3.0 * t + 1.0) / 6.0,
                        t * t * t / 6.0,
                    ];
                    let base = base as isize;
                    let sum: f32 = (0..4)
                        .map(|n| {
                            let at = base + n as isize - 1;
                            k[n] * if vertical {
                                src.at(x as isize, at)
                            } else {
                                src.at(at, y as isize)
                            }
                        })
                        .sum();
                    v.push(sum);
                }
            }
            Self::new(w, h, v, src.wrap)
        };
        row(&row(self, false), true)
    }

    pub fn blur(&self, radius: usize) -> Self {
        let r = radius as isize;
        let norm = 1.0 / (2 * r + 1) as f32;
        let mut mid = vec![0.0; self.v.len()];
        for y in 0..self.h as isize {
            let mut sum: f32 = (-r..=r).map(|x| self.at(x, y)).sum();
            for x in 0..self.w as isize {
                mid[y as usize * self.w + x as usize] = sum * norm;
                sum += self.at(x + r + 1, y) - self.at(x - r, y);
            }
        }
        let mid = Self::new(self.w, self.h, mid, self.wrap);
        let mut out = vec![0.0; self.v.len()];
        for x in 0..self.w as isize {
            let mut sum: f32 = (-r..=r).map(|y| mid.at(x, y)).sum();
            for y in 0..self.h as isize {
                out[y as usize * self.w + x as usize] = sum * norm;
                sum += mid.at(x, y + r + 1) - mid.at(x, y - r);
            }
        }
        Self::new(self.w, self.h, out, self.wrap)
    }
}

/// Enlarges art made of flat colors and outlines. The smooth enlargement is pulled back to
/// sharp borders by letting each side of an edge grow towards it.
pub fn enlarge_art(src: &Rgba, scale: usize, wrap: bool) -> Rgba {
    let channel = |c: usize| {
        let v = src.px.iter().map(|p| p[c]).collect();
        Field::new(src.w, src.h, v, wrap).enlarge(scale)
    };
    let ch: [Field; 4] = std::array::from_fn(channel);
    let (w, h) = (src.w * scale, src.h * scale);
    let mut px: Vec<[f32; 4]> = (0..w * h)
        .map(|i| std::array::from_fn(|c| ch[c].v[i]))
        .collect();
    let steps = scale / 2 + 1;
    for _ in 0..steps {
        let lum = Field::new(w, h, px.iter().map(|p| luminance(*p)).collect(), wrap);
        let soft = lum.blur(1);
        let mut next = px.clone();
        for y in 0..h as isize {
            for x in 0..w as isize {
                let mid = soft.at(x, y);
                let bend =
                    soft.at(x - 1, y) + soft.at(x + 1, y) + soft.at(x, y - 1) + soft.at(x, y + 1)
                        - 4.0 * mid;
                // Below this the area is flat or a soft gradient, which must stay soft.
                if bend.abs() < 0.004 {
                    continue;
                }
                let (mut best, mut at) = (lum.at(x, y), (x, y));
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let v = lum.at(x + dx, y + dy);
                    if (bend > 0.0 && v < best) || (bend < 0.0 && v > best) {
                        (best, at) = (v, (x + dx, y + dy));
                    }
                }
                let wrapped = |i: isize, n: usize| {
                    if wrap {
                        i.rem_euclid(n as isize) as usize
                    } else {
                        i.clamp(0, n as isize - 1) as usize
                    }
                };
                next[y as usize * w + x as usize] = px[wrapped(at.1, h) * w + wrapped(at.0, w)];
            }
        }
        px = next;
    }
    Rgba { w, h, px }
}

/// Connected areas (4 neighbours) of `keep`, largest index = number of areas.
pub fn components(keep: &[bool], w: usize, h: usize) -> (Vec<u32>, usize) {
    let mut id = vec![0u32; keep.len()];
    let mut count = 0;
    let mut stack = Vec::new();
    for s in 0..keep.len() {
        if !keep[s] || id[s] != 0 {
            continue;
        }
        count += 1;
        id[s] = count;
        stack.push(s);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if keep[j] && id[j] == 0 {
                    id[j] = count;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
    }
    (id, count as usize)
}

/// A body triangle as the paint sheet sees it.
#[derive(Debug, Clone, Copy)]
pub struct Painted {
    pub pos: [Vec3; 3],
    pub uv: [Vec2; 3],
}

/// Where each texel of the sheet ends up on the car.
struct Layout {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    covered: Vec<bool>,
    /// Meters per original texel.
    scale: f32,
    low: f32,
    high: f32,
}

fn layout(w: usize, h: usize, tris: &[Painted]) -> Layout {
    let mut out = Layout {
        pos: vec![Vec3::ZERO; w * h],
        normal: vec![Vec3::ZERO; w * h],
        covered: vec![false; w * h],
        scale: 0.02,
        low: f32::INFINITY,
        high: f32::NEG_INFINITY,
    };
    let (mut world, mut texels) = (0.0, 0.0);
    for t in tris {
        let q = t.uv.map(|uv| uv * Vec2::new(w as f32, h as f32));
        let cross = (t.pos[1] - t.pos[0]).cross(t.pos[2] - t.pos[0]);
        let area = (q[1] - q[0]).perp_dot(q[2] - q[0]);
        world += cross.length();
        texels += area.abs();
        for p in t.pos {
            out.low = out.low.min(p.y);
            out.high = out.high.max(p.y);
        }
        if area.abs() < 1e-6
            || !q
                .iter()
                .all(|p| p.is_finite() && p.abs().max_element() < 1e5)
        {
            continue;
        }
        let normal = cross.normalize_or_zero();
        let lo = q[0].min(q[1]).min(q[2]).floor().as_ivec2();
        let hi = q[0].max(q[1]).max(q[2]).ceil().as_ivec2();
        if (hi - lo).max_element() > 4 * w.max(h) as i32 {
            continue;
        }
        for y in lo.y..hi.y {
            for x in lo.x..hi.x {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let b = (p - q[0]).perp_dot(q[2] - q[0]) / area;
                let c = (q[1] - q[0]).perp_dot(p - q[0]) / area;
                if b < -0.02 || c < -0.02 || b + c > 1.02 {
                    continue;
                }
                let i = y.rem_euclid(h as i32) as usize * w + x.rem_euclid(w as i32) as usize;
                out.pos[i] = t.pos[0] * (1.0 - b - c) + t.pos[1] * b + t.pos[2] * c;
                out.normal[i] = normal;
                out.covered[i] = true;
            }
        }
    }
    if texels > 0.0 {
        out.scale = (world / texels).sqrt();
    }
    out
}

/// Soft masks. The 0.5 line is the border.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintSheet {
    pub glass: Field,
    /// Chrome, rubber and dark openings: everything without a clear coat.
    pub trim: Field,
    pub arches: Vec<Arch>,
    /// Size of the original sheet.
    pub texels: Vec2,
    /// Base color, normal and occlusion/roughness/metallic maps.
    pub maps: [Texture; 3],
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn colorful(p: [f32; 4]) -> (f32, f32) {
    let max = p[0].max(p[1]).max(p[2]);
    (max, max - p[0].min(p[1]).min(p[2]))
}

fn find_glass(src: &Rgba, map: &Layout) -> Vec<bool> {
    let (w, h) = (src.w, src.h);
    let belt = map.low + (map.high - map.low) * 0.52;
    let covered = map.covered.iter().filter(|c| **c).count().max(1);
    let mut out = vec![false; w * h];
    // Tinted panes are near black; a few cars have blue or teal ones.
    let dark = |p: [f32; 4]| {
        let (max, chroma) = colorful(p);
        max < 0.34 && chroma < 0.11
    };
    let blue = |p: [f32; 4]| {
        let (max, chroma) = colorful(p);
        chroma > 0.25 && max < 0.85 && p[2] > p[0] + 0.2 && p[1] > p[0] + 0.08
    };
    // How much of the sheet may have the color before it must be the paint itself.
    let tests: [(&dyn Fn([f32; 4]) -> bool, f32); 2] = [(&dark, 0.55), (&blue, 0.25)];
    for (test, common) in tests {
        let keep: Vec<bool> = (0..w * h)
            .map(|i| map.covered[i] && map.pos[i].y > belt && test(src.px[i]))
            .collect();
        let same: usize = (0..w * h)
            .filter(|&i| map.covered[i] && test(src.px[i]))
            .count();
        let (id, count) = components(&keep, w, h);
        let mut stats = vec![(0usize, Vec3::ZERO, 0.0f32, [w, h, 0, 0]); count + 1];
        for (i, &c) in id.iter().enumerate() {
            if c != 0 {
                let s = &mut stats[c as usize];
                s.0 += 1;
                s.1 += map.normal[i];
                s.2 += src.px[i][3];
                let (x, y) = (i % w, i / w);
                s.3 = [s.3[0].min(x), s.3[1].min(y), s.3[2].max(x), s.3[3].max(y)];
            }
        }
        let glass: Vec<bool> = stats
            .iter()
            .map(|(n, normal, shine, b)| {
                let area = *n as f32;
                let frame =
                    ((b[2] + 1).saturating_sub(b[0]) * (b[3] + 1).saturating_sub(b[1])) as f32;
                let thin = (b[2] + 1)
                    .saturating_sub(b[0])
                    .min((b[3] + 1).saturating_sub(b[1]))
                    < 4;
                *n >= (w * h / 1300).max(12)
                    && !thin
                    && area < covered as f32 * 0.22
                    && area > frame * 0.38
                    && normal.y / area.max(1.0) < 0.90
                    && shine / area.max(1.0) > 0.03
                    && (same as f32) < covered as f32 * common + area
            })
            .collect();
        for (i, &c) in id.iter().enumerate() {
            out[i] |= c != 0 && glass[c as usize];
        }
    }
    out
}

/// Thin lines darker than anything around them.
fn find_gaps(src: &Rgba, skip: &[bool]) -> Vec<bool> {
    let (w, h) = (src.w, src.h);
    let lum = Field::new(w, h, src.px.iter().map(|p| luminance(*p)).collect(), false);
    let mut keep = vec![false; w * h];
    let mut window = Vec::with_capacity(121);
    for y in 0..h as isize {
        for x in 0..w as isize {
            let i = y as usize * w + x as usize;
            if skip[i] {
                continue;
            }
            let here = lum.at(x, y);
            let mut ridge = 0.0_f32;
            for (dx, dy) in [(1, 0), (0, 1), (1, 1), (1, -1)] {
                for d in [2, 3] {
                    let side = lum
                        .at(x + dx * d, y + dy * d)
                        .min(lum.at(x - dx * d, y - dy * d));
                    ridge = ridge.max(side - here);
                }
            }
            if ridge < 0.025 || ridge < (here + ridge) * 0.14 {
                continue;
            }
            window.clear();
            for dy in -5..=5 {
                for dx in -5..=5 {
                    window.push(lum.at(x + dx, y + dy));
                }
            }
            // A stripe's gap is as bright as the paint. A real gap is darker than most of it.
            let quarter = window.len() * 3 / 10;
            let (_, low, _) = window.select_nth_unstable_by(quarter, f32::total_cmp);
            keep[i] = here < *low * 0.93;
        }
    }
    let (id, count) = components(&keep, w, h);
    let mut size = vec![0; count + 1];
    for &c in &id {
        size[c as usize] += 1;
    }
    id.iter()
        .map(|&c| c != 0 && size[c as usize] >= 7)
        .collect()
}

fn soft(mask: &[bool], w: usize, h: usize) -> Field {
    let v = mask.iter().map(|m| f32::from(u8::from(*m))).collect();
    Field::new(w, h, v, false)
}

/// Height in meters to a tangent-space normal map.
pub fn normal_map(height: &Field, texel: f32) -> Vec<u8> {
    let mut out = Vec::with_capacity(height.v.len() * 4);
    for y in 0..height.h as isize {
        for x in 0..height.w as isize {
            let dx = (height.at(x + 1, y) - height.at(x - 1, y)) / (2.0 * texel);
            let dy = (height.at(x, y + 1) - height.at(x, y - 1)) / (2.0 * texel);
            let n = Vec3::new(-dx, dy, 1.0).normalize();
            out.extend([n.x, n.y, n.z].map(|v| (v * 127.5 + 127.5) as u8));
            out.push(255);
        }
    }
    out
}

/// Round opening around one wheel, in the car's space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arch {
    pub center: Vec3,
    pub radius: f32,
}

impl Arch {
    /// Meters inside the opening. Below the axle it runs straight down.
    pub fn depth(&self, p: Vec3) -> f32 {
        if p.x * self.center.x <= 0.0 || p.y > self.center.y + self.radius * 1.5 {
            return -1.0;
        }
        let up = (p.y - self.center.y).max(0.0);
        self.radius - Vec2::new(p.z - self.center.z, up).length()
    }
}

/// Fits circles to the ragged black arches drawn around the wheels (axle position, y = radius).
fn find_arches(black: &[bool], map: &Layout, wheels: &[Vec3]) -> Vec<Arch> {
    const BINS: usize = 24;
    let mut out = Vec::new();
    for w in wheels {
        let mut far = [None::<(f32, Vec2)>; BINS];
        for i in (0..black.len()).filter(|&i| black[i]) {
            let p = map.pos[i];
            let d = Vec2::new(p.z - w.z, p.y - w.y);
            let r = d.length();
            if p.x * w.x <= 0.0 || d.y < 0.0 || r > w.y * 1.95 || r < w.y * 0.6 {
                continue;
            }
            let bin = (d.y.atan2(d.x) / std::f32::consts::PI * BINS as f32) as usize;
            let slot = &mut far[bin.min(BINS - 1)];
            if slot.is_none_or(|(old, _)| r > old) {
                *slot = Some((r, d));
            }
        }
        // Black up to the search limit means black bodywork: the drawn arch cannot be seen there.
        let edge: Vec<Vec2> = far
            .iter()
            .flatten()
            .filter(|f| f.0 < w.y * 1.8)
            .map(|f| f.1)
            .collect();
        if far.iter().flatten().count() >= BINS / 2 && edge.len() < BINS / 2 {
            out.push(Arch {
                center: *w,
                radius: w.y * 1.13,
            });
            continue;
        }
        if edge.len() < BINS / 2 {
            continue;
        }
        // The arch is level with the axle, so only its position along the car and size are fitted.
        let miss = |x: f32, r: f32| -> f32 {
            let off = |p: &Vec2| {
                ((*p - Vec2::new(x, 0.0)).length() - r)
                    .abs()
                    .min(0.12 * w.y)
            };
            edge.iter().map(off).sum::<f32>() / edge.len() as f32
        };
        let steps = |n: i32| (-n..=n).map(move |i| i as f32 / n as f32);
        let best = steps(12)
            .flat_map(|x| steps(32).map(move |r| (x * 0.3 * w.y, (1.36 + 0.36 * r) * w.y)))
            .min_by(|a, b| miss(a.0, a.1).total_cmp(&miss(b.0, b.1)));
        if let Some((x, r)) = best.filter(|b| miss(b.0, b.1) < 0.10 * w.y) {
            out.push(Arch {
                center: *w + Vec3::Z * x,
                radius: r.max(w.y * 1.04),
            });
        }
    }
    out
}

/// Lowest point of the bodywork's upper side over a wheel, measured from its axle. Hoods can be
/// lower in the middle than at the fender.
fn fender_height(map: &Layout, arch: &Arch) -> f32 {
    let c = arch.center;
    let mut top = HashMap::new();
    for p in map
        .pos
        .iter()
        .zip(&map.covered)
        .filter(|p| *p.1)
        .map(|p| *p.0)
    {
        let (along, across) = ((p.z - c.z) / arch.radius, p.x / c.x);
        if along.abs() < 0.8 && (0.2..1.1).contains(&across) {
            let bin = ((along * 4.0).round() as i32, (across * 6.0).round() as i32);
            let y = top.entry(bin).or_insert(f32::NEG_INFINITY);
            *y = y.max(p.y - c.y);
        }
    }
    // Lower tops belong to bumpers and floors, not to a panel over the wheel.
    let tops = top.into_values().filter(|t| *t > c.y * 0.8);
    tops.fold(f32::INFINITY, f32::min)
}

/// Replaces the masked texels with the nearest color outside the mask.
fn fill_from_sides(art: &mut Rgba, mut hole: Vec<bool>) {
    let (w, h) = (art.w, art.h);
    for _ in 0..w.max(h) {
        let mut found = Vec::new();
        for i in (0..w * h).filter(|&i| hole[i]) {
            let (x, y) = (i % w, i / w);
            let near = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then_some(i + 1),
                (y > 0).then(|| i.wrapping_sub(w)),
                (y + 1 < h).then_some(i + w),
            ];
            let good: Vec<_> = near.into_iter().flatten().filter(|&j| !hole[j]).collect();
            if !good.is_empty() {
                let sum = |c: usize| good.iter().map(|&j| art.px[j][c]).sum::<f32>();
                found.push((i, std::array::from_fn(|c| sum(c) / good.len() as f32)));
            }
        }
        if found.is_empty() {
            return;
        }
        for (i, p) in found {
            art.px[i] = p;
            hole[i] = false;
        }
    }
}

pub fn read_sheet(name: &str, src: &Rgba, tris: &[Painted], wheels: &[Vec3]) -> PaintSheet {
    let (w, h) = (src.w, src.h);
    let map = layout(w, h, tris);
    let black: Vec<bool> = (0..w * h)
        .map(|i| map.covered[i] && colorful(src.px[i]).0 < 0.09)
        .collect();
    let mut arches = find_arches(&black, &map, wheels);
    for a in &mut arches {
        // On black paint the fit can grow over the fender, which would cut a hole in the hood.
        a.radius = a.radius.min(fender_height(&map, a) - 0.05);
    }
    // The opening is real now, so the black drawn around it must not stay on the panel.
    let mut clean = src.clone();
    let near = |i: usize| {
        let p = map.pos[i];
        arches.iter().any(|a| a.depth(p) > -0.35 * a.center.y)
    };
    let around = |i: usize| {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        (-2..=2).any(|dy| {
            (-2..=2).any(|dx| {
                let (x, y) = (x + dx, y + dy);
                (0..w as isize).contains(&x)
                    && (0..h as isize).contains(&y)
                    && black[y as usize * w + x as usize]
            })
        })
    };
    let hole = (0..w * h)
        .map(|i| map.covered[i] && near(i) && around(i))
        .collect();
    fill_from_sides(&mut clean, hole);
    let src = &clean;
    let mut shine: Vec<f32> = (0..w * h)
        .filter(|&i| map.covered[i])
        .map(|i| src.px[i][3])
        .collect();
    shine.sort_by(f32::total_cmp);
    let body_shine = shine.get(shine.len() / 2).copied().unwrap_or(0.25);
    let masked = shine
        .first()
        .zip(shine.last())
        .is_some_and(|(a, b)| b - a > 0.05);

    let glass = find_glass(src, &map);
    let chrome = |p: [f32; 4]| {
        let (max, chroma) = colorful(p);
        masked && p[3] > (body_shine + 0.25).max(0.6) && max > 0.38 && chroma < 0.16
    };
    // On a black car nothing tells rubber from paint.
    let mut light: Vec<f32> = (0..w * h)
        .filter(|&i| map.covered[i])
        .map(|i| colorful(src.px[i]).0)
        .collect();
    light.sort_by(f32::total_cmp);
    let dark_car = light.get(light.len() / 2).is_none_or(|v| *v < 0.2);
    let rubber = |p: [f32; 4]| masked && colorful(p).0 < 0.16 && p[3] < body_shine * 0.5;
    let rubber_share = (0..w * h)
        .filter(|&i| map.covered[i] && !glass[i] && rubber(src.px[i]))
        .count();
    // More than seals and grilles need: this is black paint.
    let black_paint = dark_car || rubber_share * 100 > light.len() * 9;
    let trim_seed: Vec<bool> = (0..w * h)
        .map(|i| {
            let p = src.px[i];
            !glass[i] && (chrome(p) || (!black_paint && rubber(p)))
        })
        .collect();
    let trim = {
        let blur = soft(&trim_seed, w, h).blur(1);
        let keep: Vec<bool> = blur.v.iter().map(|v| *v > 0.5).collect();
        let (id, count) = components(&keep, w, h);
        let mut size = vec![0; count + 1];
        for &c in &id {
            size[c as usize] += 1;
        }
        let keep: Vec<bool> = id
            .iter()
            .map(|&c| c != 0 && size[c as usize] >= 24)
            .collect();
        keep
    };
    let skip: Vec<bool> = (0..w * h)
        .map(|i| glass[i] || trim[i] || !map.covered[i])
        .collect();
    let gaps = find_gaps(src, &skip);

    let art = enlarge_art(src, SCALE, false);
    let (fw, fh) = (art.w, art.h);
    let glass = soft(&glass, w, h).blur(1);
    let trim = soft(&trim, w, h).blur(1);
    let fine_glass = glass.enlarge(SCALE);
    let fine_gap = soft(&gaps, w, h).enlarge(SCALE);
    let fine_trim = soft(&trim_seed, w, h).enlarge(SCALE);
    let lum = Field::new(
        fw,
        fh,
        art.px.iter().map(|p| luminance(*p)).collect(),
        false,
    );
    let lum = lum.blur(1);

    let texel = map.scale / SCALE as f32;
    let mut height = vec![0.0; fw * fh];
    let mut color = Vec::with_capacity(fw * fh * 4);
    let mut orm = Vec::with_capacity(fw * fh * 4);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for i in 0..fw * fh {
        let p = art.px[i];
        let pane = smoothstep(0.42, 0.58, fine_glass.v[i]);
        let gap = smoothstep(0.38, 0.72, fine_gap.v[i]) * (1.0 - pane);
        let part = smoothstep(0.35, 0.65, fine_trim.v[i]) * (1.0 - pane);
        // The rubber seal around a pane.
        let seal = smoothstep(0.18, 0.34, fine_glass.v[i]) * (1.0 - pane);
        let (max, chroma) = colorful(p);
        let is_chrome = if masked {
            smoothstep(body_shine + 0.2, body_shine + 0.45, p[3])
                * smoothstep(0.25, 0.5, max)
                * (1.0 - smoothstep(0.12, 0.25, chroma))
        } else {
            0.0
        };
        height[i] = -0.007 * gap - 0.004 * pane - 0.003 * seal + 0.012 * part * lum.v[i];
        let dull = if black_paint && max < 0.16 {
            0.0
        } else {
            1.0 - smoothstep(0.0, (body_shine * 0.6).max(0.04), p[3])
        };
        let rough = 0.42 + 0.4 * dull * f32::from(u8::from(masked));
        let rough = rough + (0.10 - rough) * is_chrome;
        let rough = (rough + (0.8 - rough) * (gap.max(seal * 0.7))) * (1.0 - pane) + 0.03 * pane;
        let metal = is_chrome * (1.0 - gap);
        let shade = (1.0 - 0.75 * gap) * (1.0 - 0.6 * seal * (1.0 - is_chrome));
        for (c, v) in p.iter().enumerate().take(3) {
            // Metal takes its color from what it mirrors, so drop most of the painted shading.
            let v = v + (0.82 - v) * 0.45 * is_chrome;
            let tint = [0.045, 0.052, 0.055][c];
            color.push(byte(v * shade * (1.0 - pane) + tint * pane));
        }
        color.push(255);
        let ao = 1.0 - 0.8 * gap - 0.3 * seal;
        orm.extend([byte(ao), byte(rough), byte(metal), 255]);
    }
    let height = Field::new(fw, fh, height, false).blur(1);
    let texture = |suffix: &str, srgb: bool, rgba8: Vec<u8>| Texture {
        name: format!("{name}#{suffix}"),
        width: fw as u32,
        height: fh as u32,
        srgb,
        rgba8,
    };
    PaintSheet {
        maps: [
            texture("color", true, color),
            texture("normal", false, normal_map(&height, texel)),
            texture("orm", false, orm),
        ],
        glass: fine_glass,
        trim: trim.enlarge(SCALE),
        arches,
        texels: Vec2::new(w as f32, h as f32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarging_keeps_flat_colors_and_sharpens_borders() {
        let px = (0..16 * 16)
            .map(|i| {
                if i % 16 < 8 {
                    [0.2, 0.2, 0.2, 1.0]
                } else {
                    [0.8, 0.8, 0.8, 1.0]
                }
            })
            .collect();
        let big = enlarge_art(&Rgba { w: 16, h: 16, px }, 4, false);
        let row = &big.px[32 * 64..33 * 64];
        assert!((row[4][0] - 0.2).abs() < 0.01 && (row[60][0] - 0.8).abs() < 0.01);
        let soft = row.iter().filter(|p| (0.3..0.7).contains(&p[0])).count();
        assert!(soft <= 3, "{soft} blurred texels");
    }

    #[test]
    fn a_dark_line_is_a_gap_and_a_stripe_is_not() {
        let mut px = vec![[0.1, 0.3, 0.5, 1.0]; 64 * 64];
        for y in 0..64 {
            px[y * 64 + 20] = [0.02, 0.06, 0.1, 1.0];
            for x in 40..46 {
                px[y * 64 + x] = [1.0; 4];
            }
            px[y * 64 + 48] = [1.0; 4];
        }
        let gaps = find_gaps(&Rgba { w: 64, h: 64, px }, &vec![false; 64 * 64]);
        assert!(gaps[30 * 64 + 20]);
        assert!((35..64).all(|x| !gaps[30 * 64 + x]));
    }
}
