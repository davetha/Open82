//! Building fronts: windows and doors drawn in the texture become real recesses with frames and
//! sills, and roof edges get a cornice. Footprint, height and signs stay where they were.

use std::collections::{BTreeMap, HashMap};

use glam::{Vec2, Vec3};

use crate::mesh::Tri;
use crate::paint::{Field, Rgba, components, enlarge_art, normal_map};
use crate::{Kind, Part, RemasterError, Result, Texture};

/// Triangle budget for one building.
pub const BUILDING_TRIS: usize = 70_000;

/// One window or door in texture coordinates, `lo` to `hi`, inside one tile.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    pub lo: Vec2,
    pub hi: Vec2,
    /// Glazing bars between its panes of glass.
    pub bars: Vec<(Vec2, Vec2)>,
    /// Where a drawn post and rail cross the glass, as a share of its width and height.
    pub cross: [Option<f32>; 2],
    /// Color of its painted frame, or of the wall around it.
    pub frame: [f32; 3],
}

/// How the generator should treat one SBX material.
#[derive(Debug, Clone, Default)]
pub struct Surface {
    pub panes: Vec<Pane>,
    /// The wall art, for the color of ledges.
    pub art: Rgba,
    /// Signs, neon, cutouts and glass keep their original faces.
    pub keep: bool,
}

/// Fronts of one building with similar frames get exactly the same frame color.
pub fn match_frames(surfaces: &mut [Surface]) {
    let mut done: Vec<[f32; 3]> = Vec::new();
    for s in surfaces.iter_mut().filter(|s| !s.panes.is_empty()) {
        let own: [f32; 3] =
            std::array::from_fn(|c| middle(s.panes.iter().map(|p| p.frame[c]).collect()));
        // Red and gold shop fronts side by side are meant to differ.
        let color = match done.iter().find(|d| apart(**d, own) < 0.25) {
            Some(same) => *same,
            None => {
                done.push(own);
                own
            }
        };
        s.panes.iter_mut().for_each(|p| p.frame = color);
    }
}

pub(crate) fn lum(p: &[f32; 4]) -> f32 {
    p[0] * 0.3 + p[1] * 0.59 + p[2] * 0.11
}

impl Surface {
    /// Average color along a line of the wall art.
    fn color(&self, a: Vec2, b: Vec2) -> [f32; 3] {
        let (w, h) = (self.art.w, self.art.h);
        if w * h == 0 {
            return [0.6; 3];
        }
        let mut sum = [0.0; 3];
        for i in 0..16 {
            let uv = a.lerp(b, (i as f32 + 0.5) / 16.0);
            let x = ((uv.x.rem_euclid(1.0) * w as f32) as usize).min(w - 1);
            let y = ((uv.y.rem_euclid(1.0) * h as f32) as usize).min(h - 1);
            for (s, v) in sum.iter_mut().zip(self.art.px[y * w + x]) {
                *s += v / 16.0;
            }
        }
        sum
    }
}

/// Rectangles that are clearly darker (or bluer) than the wall around them. `cutout` is the exact
/// window mask some facades ship with. Also returns how many were dropped for ragged edges.
pub fn find_panes(art: &Rgba, cutout: Option<&[bool]>) -> (Vec<Pane>, usize) {
    let (w, h) = (art.w, art.h);
    // Nobody paints a window on something that thin.
    if w < 16 || h < 16 || w.max(h) > w.min(h) * 4 {
        return (Vec::new(), 0);
    }
    let light: Vec<f32> = art.px.iter().map(lum).collect();
    let blue: Vec<f32> = art
        .px
        .iter()
        .map(|p| 0.5 - (p[2] - p[0].max(p[1] * 0.92)))
        .collect();
    // (score, x0, y0, x1, y1), end exclusive.
    let mut found: Vec<(f32, [usize; 4])> = Vec::new();
    let mut look = |value: &[f32], keep: &[bool], exact: bool| {
        let (id, count) = components(keep, w, h);
        let mut boxes = vec![(0usize, 0.0f32, [w, h, 0, 0]); count + 1];
        for (i, &c) in id.iter().enumerate().filter(|(_, c)| **c != 0) {
            let b = &mut boxes[c as usize];
            let (x, y) = (i % w, i / w);
            b.0 += 1;
            b.1 += value[i];
            b.2 = [
                b.2[0].min(x),
                b.2[1].min(y),
                b.2[2].max(x + 1),
                b.2[3].max(y + 1),
            ];
        }
        for (n, sum, b) in boxes.into_iter().skip(1) {
            let (bw, bh) = (b[2] - b[0], b[3] - b[1]);
            let (area, fill) = (bw * bh, n as f32 / (bw * bh) as f32);
            let small = bw.min(bh) < (w.min(h) / 14).max(4);
            if small
                || fill < 0.74
                || area * 100 > w * h * 72
                || bw * 100 > w * 92
                || bh * 100 > h * 92
                || bw.max(bh) > bw.min(bh) * 7
            {
                continue;
            }
            if exact {
                found.push((10.0 + area as f32, b));
                continue;
            }
            let inside = sum / n as f32;
            let mean = |c: usize| {
                let cells = (b[1]..b[3]).flat_map(|y| (b[0]..b[2]).map(move |x| y * w + x));
                cells.map(|i| art.px[i][c]).sum::<f32>() / area as f32
            };
            let [r, g, b_] = [mean(0), mean(1), mean(2)];
            // Glass is dark, gray or blue. Red and green fields are signs and tiles.
            let warm = r.max(g) - b_.min(r).min(g);
            if warm > 0.2 && r.max(g) > b_ + 0.12 || r.max(g).max(b_) > 0.72 && b_ < r + 0.15 {
                continue;
            }
            // Every side needs a lighter border. A shadow or a stain fades out on one side.
            let mut weakest = f32::INFINITY;
            let side = |cells: &mut dyn Iterator<Item = (isize, isize)>| {
                let (mut s, mut n) = (0.0, 0);
                for (x, y) in cells {
                    let x = x.rem_euclid(w as isize) as usize;
                    let y = y.rem_euclid(h as isize) as usize;
                    s += value[y * w + x];
                    n += 1;
                }
                s / n.max(1) as f32
            };
            let [x0, y0, x1, y1] = b.map(|v| v as isize);
            for d in [
                side(&mut (y0..y1).flat_map(|y| [(x0 - 2, y), (x0 - 1, y)])),
                side(&mut (y0..y1).flat_map(|y| [(x1, y), (x1 + 1, y)])),
                side(&mut (x0..x1).flat_map(|x| [(x, y0 - 2), (x, y0 - 1)])),
                side(&mut (x0..x1).flat_map(|x| [(x, y1), (x, y1 + 1)])),
            ] {
                weakest = weakest.min(d - inside);
            }
            if weakest > 0.085 {
                found.push((weakest * fill * fill * (area as f32).sqrt(), b));
            }
        }
    };
    if let Some(mask) = cutout {
        look(&light, mask, true);
    } else {
        for value in [&light, &blue] {
            let mut sorted = value.clone();
            sorted.sort_by(f32::total_cmp);
            let mut last = -1.0;
            for step in 1..26 {
                let limit = sorted[(sorted.len() - 1) * step * 3 / 100];
                if limit - last < 0.012 {
                    continue;
                }
                last = limit;
                let keep: Vec<bool> = value.iter().map(|v| *v <= limit).collect();
                look(value, &keep, false);
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<[usize; 4]> = Vec::new();
    for (_, b) in found {
        let clear = |o: &[usize; 4]| b[0] >= o[2] || o[0] >= b[2] || b[1] >= o[3] || o[1] >= b[3];
        if out.iter().all(clear) {
            out.push(b);
        }
    }
    // Windows repeat in size or fill a good part of the wall. Loose dark spots are stones or dirt.
    if cutout.is_none() {
        let all = out.clone();
        out.retain(|a| {
            let size = |b: &[usize; 4]| (b[2] - b[0], b[3] - b[1]);
            let (aw, ah) = size(a);
            let twin = all.iter().any(|b| {
                let (bw, bh) = size(b);
                let row = a[1].abs_diff(b[1]) <= 1 || a[0].abs_diff(b[0]) <= 1;
                b != a && row && aw.abs_diff(bw) <= 1 && ah.abs_diff(bh) <= 1
            });
            let share = aw * ah * 1000 / (w * h);
            share >= 28 || (twin && share >= 9 && aw.min(ah) * 3 >= aw.max(ah))
        });
    }
    // A dozen small dark spots is a pattern such as brick, not a row of windows.
    if out.len() > 16 {
        return (Vec::new(), 0);
    }
    let size = Vec2::new(w as f32, h as f32);
    out.sort();
    let mut found = group(&out, (w.min(h) / 12).max(4));
    let all = found.len();
    if cutout.is_none() {
        let before: Vec<Rect> = found.iter().map(|f| f.0).collect();
        for (b, bars) in &mut found {
            if bars.is_empty() {
                // Twice: a drop shadow can hide one side of the frame from the first pass.
                *b = trim_frame(art, trim_frame(art, *b, true), false);
            }
        }
        let clean: Vec<bool> = found
            .iter()
            .map(|(b, _)| crisp(art, b) && looks_like_glass(art, b))
            .collect();
        let mut i = 0;
        found.retain(|_| {
            i += 1;
            // One of a pair must not stay flat because of a stain beside it.
            let a = before[i - 1];
            let twin = |(b, ok): (&Rect, &bool)| {
                *ok && (a[1].abs_diff(b[1]) <= 2 || a[0].abs_diff(b[0]) <= 2)
                    && (a[2] - a[0]).abs_diff(b[2] - b[0]) <= 2
                    && (a[3] - a[1]).abs_diff(b[3] - b[1]) <= 2
            };
            before.iter().zip(&clean).any(twin)
        });
    }
    let ragged = all - found.len();
    // A front with a few recessed windows among flat ones looks worse than the original.
    if ragged > found.len() {
        return (Vec::new(), ragged);
    }
    let panes = found
        .into_iter()
        .map(|(b, bars)| {
            let mut around: [Vec<f32>; 3] = Default::default();
            for y in b[1] as isize - 2..b[3] as isize + 2 {
                for x in b[0] as isize - 2..b[2] as isize + 2 {
                    let hole = (b[0] as isize..b[2] as isize).contains(&x)
                        && (b[1] as isize..b[3] as isize).contains(&y);
                    if !hole {
                        let p = texel(art, x, y);
                        around.iter_mut().zip(p).for_each(|(a, v)| a.push(v));
                    }
                }
            }
            Pane {
                lo: Vec2::new(b[0] as f32, b[1] as f32) / size,
                hi: Vec2::new(b[2] as f32, b[3] as f32) / size,
                cross: if cutout.is_none() && bars.is_empty() {
                    [0, 1].map(|k| drawn_bar(art, &b, k))
                } else {
                    [None; 2]
                },
                frame: around.map(middle),
                bars: bars
                    .into_iter()
                    .map(|b| {
                        let at = |x: usize, y: usize| Vec2::new(x as f32, y as f32) / size;
                        (at(b[0], b[1]), at(b[2], b[3]))
                    })
                    .collect(),
            }
        })
        .collect();
    (panes, ragged)
}

fn texel(art: &Rgba, x: isize, y: isize) -> [f32; 3] {
    let x = x.rem_euclid(art.w as isize) as usize;
    let p = art.px[y.rem_euclid(art.h as isize) as usize * art.w + x];
    [p[0], p[1], p[2]]
}

fn middle(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.5)
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

/// Texels of the line `depth` texels inside `side` (left, top, right, bottom); negative is outside.
/// Corners are left out: frames meet there.
fn line(art: &Rgba, b: &Rect, side: usize, depth: isize) -> Vec<[f32; 3]> {
    let k = side % 2;
    let at = if side < 2 {
        b[side] as isize + depth
    } else {
        b[side] as isize - 1 - depth
    };
    let (lo, hi) = (b[1 - k], b[3 - k]);
    let skip = (hi - lo) / 5;
    (lo + skip..hi - skip)
        .map(|v| {
            if k == 0 {
                texel(art, at, v as isize)
            } else {
                texel(art, v as isize, at)
            }
        })
        .collect()
}

fn line_color(line: &[[f32; 3]]) -> [f32; 3] {
    std::array::from_fn(|c| middle(line.iter().map(|p| p[c]).collect()))
}

/// Dark outlines and shadows around a painted frame join up with the glass, which leaves the frame
/// inside the window. Moves each edge to where the glass starts: all sides of a `whole` frame, or
/// single ones that clearly show its color.
fn trim_frame(art: &Rgba, b: Rect, whole: bool) -> Rect {
    let depth = |side: usize| -> Option<usize> {
        let k = side % 2;
        let reach = ((b[k + 2] - b[k]) * 19 / 100).max(2);
        let colors: Vec<_> = (0..reach as isize + 2)
            .map(|d| line_color(&line(art, &b, side, d)))
            .collect();
        (0..reach).rev().find(|&d| {
            let own = line(art, &b, side, d as isize);
            let even = own.iter().filter(|p| apart(**p, colors[d]) < 0.13).count();
            let glass = colors[d + 1..].iter().take(2);
            // Shadow, frame, glass: more changes than that are louvres or a striped curtain.
            let changes = colors[..d + 2].windows(2);
            let changes = changes.filter(|c| apart(c[0], c[1]) > 0.13).count();
            changes <= 3
                && even * 10 >= own.len() * 7
                && glass.map(|g| apart(*g, colors[d])).fold(0.0, f32::max) > 0.13
        })
    };
    let depths = [0, 1, 2, 3].map(depth);
    // A blind or a transom shows on one side. A frame goes around, or goes on outside the window.
    let around: Vec<[f32; 3]> = (0..4)
        .flat_map(|side| (1..5).map(move |d| (side, d)))
        .map(|(side, d)| line_color(&line(art, &b, side, -d)))
        .collect();
    let all = whole && depths.iter().all(Option::is_some);
    let clean = crisp(art, &b);
    let cut = |side: usize| match depths[side] {
        Some(d) if all => d + 1,
        Some(d) if d < 2 && clean && framed(art, &b, side, d, &around) => d + 1,
        _ => 0,
    };
    let [l, t, r, d] = [0, 1, 2, 3].map(cut);
    [b[0] + l, b[1] + t, b[2] - r, b[3] - d]
}

/// Whether a line of texels inside a window has the color of the frame `around` it, and not that
/// of the glass.
fn framed(art: &Rgba, b: &Rect, side: usize, d: usize, around: &[[f32; 3]]) -> bool {
    let color = line_color(&line(art, b, side, d as isize));
    let glass = line_color(&line(art, b, side, d as isize + 3));
    apart(color, glass) > 0.3 && around.iter().any(|a| apart(*a, color) < 0.09)
}

/// Tells windows from lettering, posters, and planks or bricks between lighter joints.
fn looks_like_glass(art: &Rgba, b: &Rect) -> bool {
    let inside: Vec<[f32; 3]> = (b[1]..b[3])
        .flat_map(|y| (b[0]..b[2]).map(move |x| (x, y)))
        .map(|(x, y)| texel(art, x as isize, y as isize))
        .collect();
    let own = line_color(&inside);
    let spread = inside.iter().map(|p| apart(*p, own)).sum::<f32>() / inside.len() as f32;
    let red = inside
        .iter()
        .filter(|p| p[0] - p[1].max(p[2]) > 0.2)
        .count();
    let beyond: Vec<[f32; 3]> = (0..4)
        .flat_map(|side| (3..7).flat_map(move |d| line(art, b, side, -d)))
        .collect();
    // A whole side in bright green or teal is a painted container.
    let whole = inside.len() * 100 > art.w * art.h * 55;
    let painted = whole && own[1] > 0.35 && own[1] > own[2] - 0.02;
    !painted
        && spread < 0.2
        && red * 100 < inside.len() * 16
        && apart(own, line_color(&beyond)) > 0.045
}

/// Whether every side is a straight painted edge. Signs, stains and rubble are not.
fn crisp(art: &Rgba, b: &Rect) -> bool {
    b[2] - b[0] >= 3
        && b[3] - b[1] >= 3
        && (0..4).all(|side| {
            let rows = [-2, -1, 0, 1].map(|d| line(art, b, side, d));
            let n = rows[0].len();
            let step = |i: usize| {
                let far =
                    |o: usize| apart(rows[o][i], rows[2][i]).max(apart(rows[o][i], rows[3][i]));
                far(0).max(far(1)) > 0.09
            };
            (0..n).filter(|&i| step(i)).count() * 100 >= n * 72
        })
}

/// A post (`k` = 0) or rail (`k` = 1) drawn across the middle of the glass.
fn drawn_bar(art: &Rgba, b: &Rect, k: usize) -> Option<f32> {
    let long = b[k + 2] - b[k];
    if long < 7 {
        return None;
    }
    let colors: Vec<_> = (0..long as isize)
        .map(|d| line_color(&line(art, b, k, d)))
        .collect();
    let stands_out = |d: usize| {
        let off = (long / 7).max(2);
        apart(colors[d], colors[d - off]).min(apart(colors[d], colors[(d + off).min(long - 1)]))
    };
    let (best, d) = (long * 3 / 10..=long * 7 / 10)
        .filter(|d| *d >= (long / 7).max(2))
        .map(|d| (stands_out(d), d))
        .max_by(|a, b| a.0.total_cmp(&b.0))?;
    (best > 0.09).then(|| {
        // Two texels wide bars have their middle on the line between them.
        let wide = d + 1 < long && stands_out(d + 1) > best * 0.6;
        (d as f32 + if wide { 1.0 } else { 0.5 }) / long as f32
    })
}

type Rect = [usize; 4];

/// Panes with only a thin bar between them are one window. Returns its bounds and the bars.
fn group(panes: &[Rect], gap: usize) -> Vec<(Rect, Vec<Rect>)> {
    // The strip between two panes that face each other along x or y.
    let between = |a: &Rect, b: &Rect| -> Option<Rect> {
        [0, 1].into_iter().find_map(|k| {
            let o = 1 - k;
            let (lo, hi) = (a[o].max(b[o]), a[o + 2].min(b[o + 2]));
            let long = (a[o + 2] - a[o]).min(b[o + 2] - b[o]);
            (a[k + 2] <= b[k] && b[k] - a[k + 2] <= gap && hi > lo && (hi - lo) * 10 >= long * 8)
                .then(|| {
                    let mut r = [0; 4];
                    (r[k], r[k + 2], r[o], r[o + 2]) = (a[k + 2], b[k], lo, hi);
                    r
                })
        })
    };
    let mut id: Vec<usize> = (0..panes.len()).collect();
    let mut bars = Vec::new();
    for (i, a) in panes.iter().enumerate() {
        for (j, b) in panes.iter().enumerate() {
            if let Some(bar) = between(a, b) {
                bars.push((i, bar));
                let (from, to) = (id[j], id[i]);
                id.iter_mut().filter(|v| **v == from).for_each(|v| *v = to);
            }
        }
    }
    let mut out: Vec<(Rect, Vec<Rect>)> = Vec::new();
    for g in 0..panes.len() {
        let mine: Vec<&Rect> = panes
            .iter()
            .zip(&id)
            .filter(|(_, v)| **v == g)
            .map(|p| p.0)
            .collect();
        let Some(first) = mine.first() else { continue };
        let all = mine.iter().fold(**first, |a, b| {
            [
                a[0].min(b[0]),
                a[1].min(b[1]),
                a[2].max(b[2]),
                a[3].max(b[3]),
            ]
        });
        let covered: usize = mine.iter().map(|b| (b[2] - b[0]) * (b[3] - b[1])).sum();
        // An L-shaped group would recess the wall in its corner.
        if covered * 100 >= (all[2] - all[0]) * (all[3] - all[1]) * 55 {
            let bars = bars
                .iter()
                .filter(|(i, _)| id[*i] == g)
                .map(|b| b.1)
                .collect();
            out.push((all, bars));
        } else {
            out.extend(mine.into_iter().map(|b| (*b, Vec::new())));
        }
    }
    // Overlapping bounds would cut the wall twice.
    let clash = |a: &Rect, b: &Rect| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
    let mixed = (0..out.len()).any(|i| (0..i).any(|j| clash(&out[i].0, &out[j].0)));
    if mixed {
        return panes.iter().map(|b| (*b, Vec::new())).collect();
    }
    out
}

pub(crate) fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ (z as u32).wrapping_mul(0xC2B2_AE3D);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise that repeats every `cells`.
pub(crate) fn noise(x: f32, y: f32, cells: i32, seed: i32) -> f32 {
    let (x, y) = (x * cells as f32, y * cells as f32);
    let (fx, fy) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, ty) = (ease(x - fx), ease(y - fy));
    let at = |dx: i32, dy: i32| {
        let wrap = |v: f32, d: i32| (v as i32 + d).rem_euclid(cells);
        hash(wrap(fx, dx), wrap(fy, dy), seed)
    };
    let top = at(0, 0) + (at(1, 0) - at(0, 0)) * tx;
    let low = at(0, 1) + (at(1, 1) - at(0, 1)) * tx;
    top + (low - top) * ty
}

/// Sharper wall art with plaster grain, dirt below the sills and matching normal and roughness.
pub fn facade_maps(name: &str, art: &Rgba, panes: &[Pane]) -> [Texture; 3] {
    let scale = (512 / art.w.max(art.h)).clamp(1, 8);
    let big = if scale > 1 {
        enlarge_art(art, scale, true)
    } else {
        art.clone()
    };
    let (w, h) = (big.w, big.h);
    let grain = |i: usize| {
        let (u, v) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let fine = noise(u, v, 128, 1) * 0.6 + noise(u, v, 256, 2) * 0.4;
        let broad = noise(u, v, 5, 3) * 0.6 + noise(u, v, 17, 4) * 0.4;
        // Rain carries dirt down from the ends of a sill.
        let mut dirt = 0.0_f32;
        for p in panes {
            let below = v - p.hi.y;
            if u > p.lo.x && u < p.hi.x && (0.0..0.28).contains(&below) {
                let streak = noise(u, 0.5, 48, 5) * noise(u, 0.5, 19, 6);
                dirt = dirt.max(streak * (1.0 - below / 0.28));
            }
        }
        (fine - 0.5, broad - 0.5, dirt)
    };
    let light = Field::new(w, h, big.px.iter().map(lum).collect(), true).blur(1);
    let base = light.blur(scale * 2);
    let mut height = vec![0.0; w * h];
    let mut color = Vec::with_capacity(w * h * 4);
    let mut orm = Vec::with_capacity(w * h * 4);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    for (i, p) in big.px.iter().enumerate() {
        let (fine, broad, dirt) = grain(i);
        let relief = (light.v[i] - base.v[i]).clamp(-0.2, 0.2);
        height[i] = relief * 0.05 + fine * 0.0035;
        let shade = (1.0 + fine * 0.10 + broad * 0.14) * (1.0 - 0.45 * dirt);
        color.extend([p[0], p[1], p[2]].map(|v| byte(v * shade)));
        color.push(255);
        let ao = 1.0 - (-relief * 2.5).clamp(0.0, 0.45);
        orm.extend([byte(ao), byte(0.84 + broad * 0.12), 0, 255]);
    }
    let height = Field::new(w, h, height, true);
    let texture = |suffix: &str, srgb, rgba8| Texture {
        name: format!("{name}#{suffix}"),
        width: w as u32,
        height: h as u32,
        srgb,
        rgba8,
    };
    [
        texture("color", true, color),
        // Facade tiles are around 4 m wide.
        texture("normal", false, normal_map(&height, 4.0 / w as f32)),
        texture("orm", false, orm),
    ]
}

/// Cells along each side of the room sheet. The last row holds shops.
pub const ROOMS: usize = 4;

/// What can be seen through the windows: rooms with curtains, blinds and lamps, and shops with
/// shelves. Returns the glass color and the light that shines out at night.
pub fn room_maps() -> [Texture; 2] {
    const CELL: usize = 160;
    let size = ROOMS * CELL;
    let mut color = vec![255u8; size * size * 4];
    let mut glow = color.clone();
    for (i, (color, glow)) in color
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(glow.as_chunks_mut::<4>().0)
        .enumerate()
    {
        let (px, py) = (i % size, i / size);
        let cell = (py / CELL * ROOMS + px / CELL) as i32;
        let x = ((px % CELL) as f32 + 0.5) / CELL as f32;
        let y = ((py % CELL) as f32 + 0.5) / CELL as f32;
        let light = if cell as usize >= ROOMS * (ROOMS - 1) {
            shop(cell, x, y)
        } else {
            room(cell, x, y)
        };
        for c in 0..3 {
            // Seen by day a room is just a dark shape behind the glass.
            let day = [0.030, 0.036, 0.040][c] + light[c] * 0.10;
            color[c] = (day.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
            glow[c] = (light[c].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8;
        }
    }
    [("rooms#color", color), ("rooms#light", glow)].map(|(name, rgba8)| Texture {
        name: name.into(),
        width: size as u32,
        height: size as u32,
        srgb: true,
        rgba8,
    })
}

/// Distance from the middle of the far wall: below 1 is that wall, above are sides and floor.
fn box_view(x: f32, y: f32, back: f32) -> (f32, f32, f32) {
    let (dx, dy) = ((x - 0.5) / 0.5, (y - 0.48) / 0.52);
    (dx.abs().max(dy.abs()) / back, dx, dy)
}

fn room(cell: i32, x: f32, y: f32) -> [f32; 3] {
    let roll = |n: i32| hash(cell, n, 77);
    let warm = Vec3::new(1.0, 0.66, 0.34).lerp(Vec3::new(0.95, 0.92, 0.80), roll(1));
    let paint = Vec3::new(0.80, 0.72, 0.60).lerp(Vec3::new(0.62, 0.70, 0.72), roll(2));
    let (d, dx, dy) = box_view(x, y, 0.58);
    let mut c = paint;
    if d > 1.0 {
        let side = if dy.abs() > dx.abs() {
            if dy < 0.0 { 1.05 } else { 0.28 }
        } else {
            0.62
        };
        c *= side * (1.0 - 0.35 * (d - 1.0));
    }
    let lamp = Vec2::new(0.25 + 0.5 * roll(3), 0.2 + 0.25 * roll(4));
    let near = Vec2::new(x, y).distance(lamp);
    c *= 0.30 + 0.95 * (-near * near * 9.0).exp();
    if near < 0.045 {
        c = Vec3::splat(1.6);
    }
    // Furniture against the far wall, a picture above it.
    let left = 0.24 + 0.2 * roll(5);
    if y > 0.60 && y < 0.80 && x > left && x < left + 0.32 {
        c = Vec3::new(0.10, 0.07, 0.05) * (1.0 + (y < 0.62) as u8 as f32);
    }
    let art = Vec2::new(0.42 + 0.2 * roll(6), 0.42);
    if (x - art.x).abs() < 0.055 && (y - art.y).abs() < 0.07 {
        c *= 0.45;
    }
    let cloth = |c: Vec3, fold: f32| c * 0.35 + Vec3::new(0.5, 0.42, 0.3) * (0.25 + 0.25 * fold);
    if roll(7) < 0.62 {
        let open = 0.10 + 0.30 * roll(8);
        let edge = x.min(1.0 - x) + 0.02 * (y * 5.0).sin();
        if edge < open {
            c = cloth(c, (x * 95.0 + (y * 3.0).sin()).sin() * 0.5 + 0.5);
        }
    } else if y < 0.25 + 0.65 * roll(9) {
        c = cloth(c, ((y * 150.0).sin() > -0.2) as u8 as f32);
    }
    // About a third of the rooms are empty at any time.
    let power = [0.02, 0.05, 0.28, 0.55, 0.8, 1.0][((roll(10) * 6.0) as usize).min(5)];
    let power = if cell == 0 { 0.02 } else { power };
    (c * warm * power).to_array()
}

fn shop(cell: i32, x: f32, y: f32) -> [f32; 3] {
    let (d, dx, dy) = box_view(x, y, 0.72);
    let mut c = Vec3::new(0.78, 0.80, 0.76);
    if d > 1.0 {
        c *= if dy.abs() > dx.abs() {
            if dy < 0.0 { 0.9 } else { 0.42 }
        } else {
            0.6
        };
        // Tube lights run towards the back.
        if dy < 0.0 && (dx / dy.abs() * 2.0).fract().abs() < 0.16 {
            c = Vec3::splat(1.3);
        }
    } else if y > 0.34 {
        // Shelves full of boxes in shop colors.
        let row = ((y - 0.34) * 11.0).floor();
        let within = ((y - 0.34) * 11.0).fract();
        let slot = (x * 34.0 + row * 7.3).floor() as i32;
        let pick = |n| hash(cell * 31 + slot, row as i32, n);
        let tall = 0.25 + 0.4 * pick(1);
        c = if within > 0.9 {
            Vec3::splat(0.55)
        } else if within > tall {
            Vec3::splat(0.10 + 0.25 * pick(5))
                .lerp(Vec3::new(pick(2), pick(3), pick(4)) * 0.4, 0.45)
        } else {
            Vec3::splat(0.16)
        };
    }
    // The counter in front hides the lowest part.
    if y > 0.80 && x > 0.15 + 0.3 * hash(cell, 1, 5) {
        c = Vec3::new(0.16, 0.12, 0.09);
    }
    (c * Vec3::new(0.95, 1.0, 0.92) * (0.22 + 0.25 * hash(cell, 2, 5))).to_array()
}

/// Whether a model is large and solid enough to be a building. `signs[m]` marks materials that
/// are no walls.
pub fn is_building(tris: &[Tri], signs: &[bool]) -> bool {
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let mut wall = 0.0;
    for t in tris {
        let [a, b, c] = t.c.map(|c| c.pos);
        lo = lo.min(a.min(b).min(c));
        hi = hi.max(a.max(b).max(c));
        let n = (b - a).cross(c - a);
        let sign = signs.get(t.material as usize).copied().unwrap_or(true);
        if !sign && n.y.abs() < n.length() * 0.3 {
            wall += n.length() * 0.5;
        }
    }
    let size = hi - lo;
    size.is_finite() && size.y > 2.8 && size.x.min(size.z) > 2.5 && wall > 40.0
}

#[derive(Clone, Copy)]
struct Point {
    pos: Vec3,
    normal: Vec3,
    uv: Vec2,
}

/// One flat wall triangle and its texture mapping.
struct Wall {
    c: [Point; 3],
    n: Vec3,
    /// Meters per texture tile.
    size: Vec2,
    /// Texture directions: which of u/v is up in the world, and its sign.
    down: (usize, f32),
}

impl Wall {
    fn new(tri: &Tri, normals: [Vec3; 3]) -> Option<Self> {
        let [a, b, c] = tri.c;
        let n = (b.pos - a.pos).cross(c.pos - a.pos).try_normalize()?;
        let (d1, d2) = (b.uv - a.uv, c.uv - a.uv);
        let det = d1.perp_dot(d2);
        if det.abs() < 1e-7 {
            return None;
        }
        let (e1, e2) = (b.pos - a.pos, c.pos - a.pos);
        let du = (e1 * d2.y - e2 * d1.y) / det;
        let dv = (e2 * d1.x - e1 * d2.x) / det;
        let size = Vec2::new(du.length(), dv.length());
        // Sheared or stretched mapping has no rectangles to cut.
        if size.min_element() < 0.4
            || size.max_element() > 60.0
            || du.dot(dv).abs() > size.x * size.y * 0.12
        {
            return None;
        }
        let down = if dv.y.abs() / size.y >= du.y.abs() / size.x {
            (1, -dv.y.signum())
        } else {
            (0, -du.y.signum())
        };
        let mut k = 0;
        Some(Self {
            c: tri.c.map(|c| {
                k += 1;
                Point {
                    pos: c.pos,
                    normal: normals[k - 1],
                    uv: c.uv,
                }
            }),
            n,
            size,
            down,
        })
    }

    fn at(&self, uv: Vec2) -> Point {
        let [a, b, c] = self.c;
        let (d1, d2, p) = (b.uv - a.uv, c.uv - a.uv, uv - a.uv);
        let det = d1.perp_dot(d2);
        let (s, t) = (p.perp_dot(d2) / det, d1.perp_dot(p) / det);
        let mix = |a: Vec3, b: Vec3, c: Vec3| a + (b - a) * s + (c - a) * t;
        Point {
            pos: mix(a.pos, b.pos, c.pos),
            normal: mix(a.normal, b.normal, c.normal).normalize_or(self.n),
            uv,
        }
    }

    /// The part of the triangle inside a texture rectangle.
    fn clip(&self, lo: Vec2, hi: Vec2) -> Vec<Vec2> {
        let mut poly: Vec<Vec2> = self.c.map(|c| c.uv).to_vec();
        for (axis, limit, sign) in [
            (0, lo.x, 1.0),
            (0, hi.x, -1.0),
            (1, lo.y, 1.0),
            (1, hi.y, -1.0),
        ] {
            let side = |p: Vec2| (p[axis] - limit) * sign;
            let mut next = Vec::with_capacity(poly.len() + 1);
            for i in 0..poly.len() {
                let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
                let (a, b) = (side(p), side(q));
                if a >= 0.0 {
                    next.push(p);
                }
                if (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0) {
                    // Not `lerp`: it rounds the axis both share, and the recess loses that side.
                    let mut cut = p + (q - p) * (a / (a - b));
                    cut[axis] = limit;
                    next.push(cut);
                }
            }
            poly = next;
        }
        poly.dedup_by(|a, b| a.distance_squared(*b) < 1e-12);
        if poly.len() > 2 { poly } else { Vec::new() }
    }
}

type Key = (Kind, u16, [u8; 3]);

#[derive(Default)]
struct Out {
    parts: BTreeMap<(u8, u16, [u8; 3]), Part>,
    tris: usize,
}

impl Out {
    fn part(&mut self, (kind, material, tint): Key) -> &mut Part {
        self.parts
            .entry((kind as u8, material, tint))
            .or_insert_with(|| Part {
                name: format!("{kind:?}"),
                kind,
                material,
                tint,
                ..Part::default()
            })
    }

    fn poly(&mut self, key: Key, points: &[Point]) {
        let part = self.part(key);
        let first = part.positions.len() as u32;
        for p in points {
            part.positions.push(p.pos.to_array());
            part.normals.push(p.normal.to_array());
            part.uvs.push(p.uv.to_array());
        }
        for i in 1..points.len() as u32 - 1 {
            part.indices.extend([first, first + i, first + i + 1]);
        }
        self.tris += points.len() - 2;
    }

    /// Moves the wall inside `lo..hi` from depth `from` to `to` (outwards is positive) and closes
    /// the sides. Edges made by the triangle's own border stay open for its neighbour.
    fn slab(
        &mut self,
        wall: &Wall,
        (lo, hi): (Vec2, Vec2),
        (from, to): (f32, f32),
        face: Key,
        side: Key,
    ) {
        let poly = wall.clip(lo, hi);
        if poly.is_empty() {
            return;
        }
        let shift = |uv: Vec2, d: f32| {
            let p = wall.at(uv);
            Point {
                pos: p.pos + wall.n * d,
                ..p
            }
        };
        let top: Vec<Point> = poly.iter().map(|p| shift(*p, to)).collect();
        self.poly(face, &top);
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let on = |axis: usize, v: f32| p[axis] == v && q[axis] == v;
            if on(0, lo.x) || on(0, hi.x) || on(1, lo.y) || on(1, hi.y) {
                let quad = [shift(p, from), shift(q, from), shift(q, to), shift(p, to)];
                let edge = quad[1].pos - quad[0].pos;
                let normal = edge.cross(quad[2].pos - quad[1].pos).normalize_or(wall.n);
                self.poly(side, &quad.map(|q| Point { normal, ..q }));
            }
        }
    }
}

fn tint(c: [f32; 3], k: f32) -> [u8; 3] {
    c.map(|v| ((v * k).clamp(0.0, 1.0) * 15.0).round() as u8 * 17)
}

/// Normals shared across shallow corners, so round towers stay round.
fn corner_normals(tris: &[Tri]) -> Vec<[Vec3; 3]> {
    let key = |p: Vec3| (p * 200.0).round().as_ivec3().to_array();
    let face: Vec<Vec3> = tris
        .iter()
        .map(|t| (t.c[1].pos - t.c[0].pos).cross(t.c[2].pos - t.c[0].pos))
        .collect();
    let mut around: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for c in t.c {
            around.entry(key(c.pos)).or_default().push(i);
        }
    }
    tris.iter()
        .zip(&face)
        .map(|(t, n)| {
            let own = n.normalize_or_zero();
            t.c.map(|c| {
                around[&key(c.pos)]
                    .iter()
                    .filter(|&&i| face[i].normalize_or_zero().dot(own) > 0.8)
                    .map(|&i| face[i])
                    .sum::<Vec3>()
                    .normalize_or(own)
            })
        })
        .collect()
}

/// `surfaces[m]` describes SBX material `m`. All output is in model space.
pub fn build_building(tris: &[Tri], surfaces: &[Surface]) -> Result<Vec<Part>> {
    // Towers have thousands of windows. They lose sills first, then frames, then the
    // depth of windows high above the street.
    for detail in (0..4).rev() {
        if let Some(parts) = build_at(tris, surfaces, detail)? {
            return Ok(parts);
        }
    }
    Err(RemasterError::Unsuitable(format!(
        "over {BUILDING_TRIS} triangles"
    )))
}

/// `None` if the result is over the triangle budget.
fn build_at(tris: &[Tri], surfaces: &[Surface], detail: u8) -> Result<Option<Vec<Part>>> {
    let none = Surface {
        keep: true,
        ..Surface::default()
    };
    let surface = |m: u16| surfaces.get(m as usize).unwrap_or(&none);
    let (mut lo, mut hi) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in tris.iter().flat_map(|t| t.c) {
        lo = lo.min(p.pos);
        hi = hi.max(p.pos);
    }
    let normals = corner_normals(tris);
    let mut out = Out::default();
    let mut windows = 0;
    for (tri, normals) in tris.iter().zip(&normals) {
        let m = tri.material;
        let s = surface(m);
        let kind = if s.keep { Kind::Original } else { Kind::Wall };
        let wall = Wall::new(tri, *normals)
            .filter(|w| !s.keep && !s.panes.is_empty() && w.n.y.abs() < 0.3);
        let Some(wall) = wall else {
            let mut k = 0;
            let points = tri.c.map(|c| {
                k += 1;
                Point {
                    pos: c.pos,
                    normal: normals[k - 1],
                    uv: c.uv,
                }
            });
            out.poly((kind, m, [255; 3]), &points);
            continue;
        };
        windows += cut_wall(&wall, m, s, (lo.y, detail), &mut out);
        if out.tris > BUILDING_TRIS {
            return Ok(None);
        }
    }
    let ledges = cornice(tris, &surface, lo.y, hi.y, &mut out);
    if windows == 0 && ledges == 0 && !surfaces.iter().any(|s| !s.keep) {
        return Err(RemasterError::Unsuitable("nothing to improve".into()));
    }
    Ok(Some(
        out.parts
            .into_values()
            .filter(|p| !p.indices.is_empty())
            .collect(),
    ))
}

fn cut_wall(wall: &Wall, m: u16, s: &Surface, (ground, detail): (f32, u8), out: &mut Out) -> usize {
    let uv = wall.c.map(|c| c.uv);
    let first = uv[0].min(uv[1]).min(uv[2]);
    let last = uv[0].max(uv[1]).max(uv[2]);
    // Hides rounding: a wall that ends exactly on a tile must not start another one.
    let (t0, t1) = ((first + 1e-4).floor(), (last - 1e-4).ceil());
    let whole = (Kind::Wall, m, [255; 3]);
    let panes: Vec<(&Pane, Vec2)> = s
        .panes
        .iter()
        .map(|p| (p, (p.hi - p.lo) * wall.size))
        // Windows are between a hand and a shop front in size. Anything else is decoration.
        .filter(|(_, size)| size.min_element() > 0.28 && size.max_element() < 9.0)
        .collect();
    if panes.is_empty() || (t1 - t0).x * (t1 - t0).y > 4000.0 {
        out.poly(whole, &wall.c);
        return 0;
    }
    let mut count = 0;
    // One strip per run of rows with the same windows keeps the wall itself cheap.
    let mut rows: Vec<f32> = panes
        .iter()
        .flat_map(|(p, _)| [p.lo.y, p.hi.y])
        .chain([0.0, 1.0])
        .collect();
    rows.sort_by(f32::total_cmp);
    rows.dedup();
    // Without an own recess a window still shows its art and its light.
    let flat = |ty: f32| {
        let middle = wall.at(Vec2::new((first.x + last.x) * 0.5, ty + 0.5)).pos.y;
        detail == 0 && wall.down.0 == 1 && middle > ground + 22.0
    };
    let mut ty = t0.y;
    while ty < t1.y {
        for r in rows.windows(2) {
            let mid = (r[0] + r[1]) * 0.5;
            let mut holes: Vec<(f32, f32)> = panes
                .iter()
                .filter(|(p, _)| p.lo.y < mid && p.hi.y > mid && !flat(ty))
                .map(|(p, _)| (p.lo.x, p.hi.x))
                .collect();
            holes.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut strip = |x0: f32, x1: f32| {
                let poly = wall.clip(Vec2::new(x0, ty + r[0]), Vec2::new(x1, ty + r[1]));
                if !poly.is_empty() {
                    let points: Vec<Point> = poly.iter().map(|p| wall.at(*p)).collect();
                    out.poly(whole, &points);
                }
            };
            if holes.is_empty() {
                strip(first.x - 1.0, last.x + 1.0);
                continue;
            }
            let mut tx = t0.x - 1.0;
            while tx < t1.x + 1.0 {
                for (i, h) in holes.iter().enumerate() {
                    let next = holes.get(i + 1).map_or(1.0 + holes[0].0, |n| n.0);
                    strip(tx + h.1, tx + next);
                }
                tx += 1.0;
            }
        }
        ty += 1.0;
    }
    let mut ty = t0.y;
    while ty < t1.y {
        let mut tx = if flat(ty) { t1.x } else { t0.x };
        while tx < t1.x {
            for (i, (p, size)) in panes.iter().enumerate() {
                let tile = Vec2::new(tx, ty);
                count += usize::from(window(
                    wall,
                    m,
                    p,
                    *size,
                    tile,
                    i as i32,
                    (ground, detail),
                    &panes,
                    out,
                ));
            }
            tx += 1.0;
        }
        ty += 1.0;
    }
    count
}

#[allow(clippy::too_many_arguments)]
fn window(
    wall: &Wall,
    m: u16,
    p: &Pane,
    size: Vec2,
    tile: Vec2,
    index: i32,
    (ground, detail): (f32, u8),
    all: &[(&Pane, Vec2)],
    out: &mut Out,
) -> bool {
    let (lo, hi) = (tile + p.lo, tile + p.hi);
    if wall.clip(lo, hi).is_empty() {
        return false;
    }
    let depth = (size.min_element() * 0.13).clamp(0.07, 0.24);
    let spot = wall.at((lo + hi) * 0.5).pos;
    let place = (spot * 4.0).round().as_ivec3();
    let pick = hash(place.x, place.y, place.z + index);
    let street = spot.y < ground + 3.2 && size.x.max(size.y) > 1.7;
    let rows = ROOMS as i32 - 1;
    if size.min_element() < 0.75 {
        // Vents and cellar openings are not rooms: they keep their art and only get depth.
        let reveal = (Kind::Frame, m, tint(p.frame, 0.72));
        let art = (Kind::Wall, m, [255; 3]);
        out.slab(wall, (lo, hi), (0.0, -depth * 0.6), art, reveal);
        return true;
    }
    let cell = if street {
        Vec2::new((pick * ROOMS as f32).floor(), rows as f32)
    } else {
        let n = (pick * (rows * ROOMS as i32) as f32) as i32;
        Vec2::new((n % ROOMS as i32) as f32, (n / ROOMS as i32) as f32)
    };
    let first_pane = out.part((Kind::Pane, 0, [255; 3])).uvs.len();
    let reveal = (Kind::Frame, m, tint(p.frame, 0.72));
    let frame = (Kind::Frame, m, tint(p.frame, 0.95));
    out.slab(
        wall,
        (lo, hi),
        (0.0, -depth),
        (Kind::Pane, 0, [255; 3]),
        reveal,
    );
    // By day the painted glass looks better than a dark room, so both versions exist.
    let sheet = wall.clip(lo, hi).into_iter().map(|uv| {
        let p = wall.at(uv);
        Point {
            pos: p.pos - wall.n * depth,
            ..p
        }
    });
    let sheet: Vec<Point> = sheet.collect();
    out.poly((Kind::Glass, m, [255; 3]), &sheet);
    out.tris -= sheet.len() - 2;
    // Point the new pane at its room, upright whichever way the wall art runs.
    let (axis, sign) = wall.down;
    let pane = out.part((Kind::Pane, 0, [255; 3]));
    for uv in &mut pane.uvs[first_pane..] {
        let p = (Vec2::from_array(*uv) - lo) / (hi - lo);
        let down = if sign > 0.0 { p[axis] } else { 1.0 - p[axis] };
        let local = Vec2::new(p[1 - axis], down).clamp(Vec2::splat(0.01), Vec2::splat(0.99));
        *uv = ((cell + local) / ROOMS as f32).to_array();
    }
    if detail < 2 {
        return true;
    }
    let bar = Vec2::splat((size.min_element() * 0.05).clamp(0.025, 0.07)) / wall.size;
    let (from, to) = (-depth, -depth * 0.55);
    let inner = (lo + bar, hi - bar);
    // Bars keep their painted look, so they use the wall texture.
    for (a, b) in &p.bars {
        out.slab(
            wall,
            (tile + *a, tile + *b),
            (from, to),
            (Kind::Wall, m, [255; 3]),
            frame,
        );
    }
    for r in [
        (lo, Vec2::new(hi.x, inner.0.y)),
        (Vec2::new(lo.x, inner.1.y), hi),
        (Vec2::new(lo.x, inner.0.y), Vec2::new(inner.0.x, inner.1.y)),
        (Vec2::new(inner.1.x, inner.0.y), Vec2::new(hi.x, inner.1.y)),
    ] {
        out.slab(wall, r, (from, to), frame, frame);
    }
    let half = bar * 0.5;
    for k in 0..2 {
        if let Some(at) = p.cross[k] {
            let (mut a, mut b) = inner;
            let mid = lo[k] + (hi[k] - lo[k]) * at;
            (a[k], b[k]) = (mid - half[k], mid + half[k]);
            out.slab(wall, (a, b), (from, to), frame, frame);
        }
    }
    // The sill goes on whichever texture side is lowest in the world.
    let other = 1 - axis;
    let mut low = (lo + hi) * 0.5;
    low[axis] = if sign > 0.0 { hi[axis] } else { lo[axis] };
    let sill = 0.09 / wall.size[axis];
    let gap = 0.30 / wall.size[axis];
    let crowded = all.iter().any(|(o, _)| {
        let beside = o.lo[other] < p.hi[other] && o.hi[other] > p.lo[other];
        let away = if sign > 0.0 {
            o.lo[axis] - p.hi[axis]
        } else {
            p.lo[axis] - o.hi[axis]
        };
        !std::ptr::eq(*o, p) && beside && (0.0..gap).contains(&away)
    });
    if crowded || detail < 3 || wall.at(low).pos.y < ground + 0.35 {
        return true;
    }
    let mut a = lo;
    let mut b = hi;
    let side = 0.06 / wall.size[other];
    a[other] -= side;
    b[other] += side;
    (a[axis], b[axis]) = if sign > 0.0 {
        (hi[axis], hi[axis] + sill)
    } else {
        (lo[axis] - sill, lo[axis])
    };
    let stone = (Kind::Frame, m, tint(p.frame, 1.05));
    out.slab(wall, (a, b), (0.0, 0.085), stone, stone);
    true
}

/// A stepped ledge along the top edges of outer walls.
fn cornice<'a>(
    tris: &[Tri],
    surface: &impl Fn(u16) -> &'a Surface,
    ground: f32,
    top: f32,
    out: &mut Out,
) -> usize {
    let key = |p: Vec3| (p * 50.0).round().as_ivec3().to_array();
    let normal = |t: &Tri| {
        (t.c[1].pos - t.c[0].pos)
            .cross(t.c[2].pos - t.c[0].pos)
            .normalize_or_zero()
    };
    let flat: Vec<Vec3> = tris.iter().map(normal).collect();
    let mut shared: HashMap<[[i32; 3]; 2], Vec<usize>> = HashMap::new();
    let edge_key = |a: Vec3, b: Vec3| {
        let mut k = [key(a), key(b)];
        k.sort_unstable();
        k
    };
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let e = edge_key(t.c[k].pos, t.c[(k + 1) % 3].pos);
            shared.entry(e).or_default().push(i);
        }
    }
    let k = ((top - ground) / 9.0).clamp(0.55, 1.5);
    let mut made = 0;
    for (i, t) in tris.iter().enumerate() {
        let (n, s) = (flat[i], surface(t.material));
        if n.y.abs() > 0.2 || s.keep {
            continue;
        }
        for e in 0..3 {
            let (a, b, c) = (t.c[e].pos, t.c[(e + 1) % 3].pos, t.c[(e + 2) % 3].pos);
            let along = b - a;
            let long = along.length();
            if long < 1.8 || along.y.abs() > long * 0.02 || a.y < ground + 2.6 || c.y > a.y - 1.2 {
                continue;
            }
            let more_wall = shared[&edge_key(a, b)]
                .iter()
                .any(|&j| j != i && flat[j].y.abs() < 0.5);
            let middle = (a + b) * 0.5 + Vec3::Y * 0.12;
            let covered = more_wall
                || tris.iter().enumerate().any(|(j, o)| {
                    j != i
                        && flat[j].y.abs() < 0.5
                        && near_face(middle, &o.c.map(|c| c.pos), flat[j])
                });
            if covered {
                continue;
            }
            let dir = along / long;
            // Just below the edge, where the wall color is what the ledge sits on.
            let below = (0.3 / (a - c).dot(Vec3::Y).max(0.3)).min(1.0);
            let uv = |k: usize| t.c[k].uv.lerp(t.c[(e + 2) % 3].uv, below);
            let color = tint(s.color(uv(e), uv((e + 1) % 3)), 0.98);
            for (y0, y1, deep) in [(-0.42, -0.16, 0.09), (-0.16, 0.05, 0.20)] {
                let deep = deep * k;
                let (p, q) = (a - dir * deep, b + dir * deep);
                let at = |p: Vec3, y: f32, d: f32| p + Vec3::Y * (y * k) + n * d;
                let faces = [
                    [
                        at(p, y0, deep),
                        at(q, y0, deep),
                        at(q, y1, deep),
                        at(p, y1, deep),
                    ],
                    [
                        at(p, y1, deep),
                        at(q, y1, deep),
                        at(q, y1, -0.12),
                        at(p, y1, -0.12),
                    ],
                    [
                        at(q, y0, deep),
                        at(p, y0, deep),
                        at(p, y0, 0.0),
                        at(q, y0, 0.0),
                    ],
                    [
                        at(q, y0, deep),
                        at(q, y0, 0.0),
                        at(q, y1, 0.0),
                        at(q, y1, deep),
                    ],
                    [
                        at(p, y0, 0.0),
                        at(p, y0, deep),
                        at(p, y1, deep),
                        at(p, y1, 0.0),
                    ],
                ];
                for f in faces {
                    let mut normal = (f[1] - f[0]).cross(f[2] - f[0]).normalize_or_zero();
                    let mut f = f;
                    // Edge direction depends on the source winding; make every side face out.
                    let center = (at(p, (y0 + y1) * 0.5, deep * 0.5)
                        + at(q, (y0 + y1) * 0.5, deep * 0.5))
                        * 0.5;
                    if normal.dot((f[0] + f[2]) * 0.5 - center) < 0.0 {
                        f.reverse();
                        normal = -normal;
                    }
                    let points = f.map(|pos| Point {
                        pos,
                        normal,
                        uv: Vec2::ZERO,
                    });
                    out.poly((Kind::Frame, t.material, color), &points);
                }
            }
            made += 1;
        }
    }
    made
}

/// Whether a face passes within 5 cm of a point.
fn near_face(p: Vec3, t: &[Vec3; 3], n: Vec3) -> bool {
    (p - t[0]).dot(n).abs() < 0.05
        && (0..3).all(|k| (t[(k + 1) % 3] - t[k]).cross(p - t[k]).dot(n) > -1e-3)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Corner;

    fn art() -> Rgba {
        let px = (0..64 * 64)
            .map(|i| {
                let (x, y) = (i % 64, i / 64);
                let pane = (10..26).contains(&x) || (36..52).contains(&x);
                let v = if pane && (12..40).contains(&y) {
                    0.15
                } else {
                    0.7
                };
                [v, v, v, 1.0]
            })
            .collect();
        Rgba { w: 64, h: 64, px }
    }

    /// A 16 x 8 m wall showing the art 4 x 2 times, facing +Z.
    fn wall() -> Vec<Tri> {
        let c = |x: f32, y: f32| Corner {
            pos: Vec3::new(x, y, 0.0),
            uv: Vec2::new(x / 4.0, -y / 4.0),
        };
        let q = [c(0.0, 0.0), c(16.0, 0.0), c(16.0, 8.0), c(0.0, 8.0)];
        vec![
            Tri {
                c: [q[0], q[1], q[2]],
                material: 0,
            },
            Tri {
                c: [q[0], q[2], q[3]],
                material: 0,
            },
        ]
    }

    #[test]
    fn drawn_windows_are_found_and_plain_walls_have_none() {
        let (panes, _) = find_panes(&art(), None);
        assert_eq!(panes.len(), 2);
        assert!(panes[0].bars.is_empty());
        assert_eq!(panes[0].lo, Vec2::new(10.0, 12.0) / 64.0);
        assert_eq!(panes[0].hi, Vec2::new(26.0, 40.0) / 64.0);
        let plain = Rgba {
            w: 64,
            h: 64,
            px: vec![[0.5, 0.5, 0.5, 1.0]; 64 * 64],
        };
        assert!(find_panes(&plain, None).0.is_empty());
    }

    #[test]
    fn a_painted_frame_is_not_part_of_the_glass() {
        let mut art = art();
        // Shadow, frame and glass of the left window, as shipped fronts paint them.
        for (b, v) in [
            ([8, 10, 30, 44], 0.1),
            ([10, 12, 28, 42], 0.55),
            ([12, 14, 26, 40], 0.15),
        ] {
            for y in b[1]..b[3] {
                for x in b[0]..b[2] {
                    art.px[y * 64 + x] = [v, v, v, 1.0];
                }
            }
        }
        let (panes, _) = find_panes(&art, None);
        let left = panes.iter().find(|p| p.lo.x < 0.3).unwrap();
        assert_eq!(left.lo * 64.0, Vec2::new(12.0, 14.0));
        assert_eq!(left.hi * 64.0, Vec2::new(26.0, 40.0));
        assert!((left.frame[0] - 0.55).abs() < 0.01);
    }

    #[test]
    fn a_frame_left_on_one_side_of_the_glass_is_cut_off() {
        let mut art = art();
        for y in 10..42 {
            // A light frame around the glass, but its right side is inside a drop shadow.
            for x in 8..30 {
                let glass = (10..24).contains(&x) && (12..40).contains(&y);
                let v = [0.55, 0.15, 0.1][usize::from(glass) + 2 * usize::from(x > 25)];
                art.px[y * 64 + x] = [v, v, v, 1.0];
            }
        }
        let b = trim_frame(&art, [10, 12, 26, 40], false);
        assert_eq!(b, [10, 12, 24, 40]);
        // A blind does not have the color of the frame.
        for y in 12..16 {
            for x in 10..26 {
                art.px[y * 64 + x] = [0.4, 0.5, 0.3, 1.0];
            }
        }
        assert_eq!(trim_frame(&art, [10, 12, 26, 40], false)[1], 12);
    }

    #[test]
    fn every_recess_has_all_of_its_sides() {
        let tris = wall();
        for i in 0..200 {
            let r = |k: i32| hash(i, k, 77);
            let lo = Vec2::new(r(0) * 3.0, -1.9 + r(1) * 1.2);
            let hi = lo + Vec2::new(0.05 + r(2) * 0.5, 0.05 + r(3) * 0.5);
            let mut found = [0.0; 4];
            for w in tris.iter().filter_map(|t| Wall::new(t, [Vec3::Z; 3])) {
                let poly = w.clip(lo, hi);
                for i in 0..poly.len() {
                    let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
                    let sides = [(0, lo.x), (1, lo.y), (0, hi.x), (1, hi.y)];
                    for (f, (axis, v)) in found.iter_mut().zip(sides) {
                        if p[axis] == v && q[axis] == v {
                            *f += p.distance(q);
                        }
                    }
                }
            }
            let size = hi - lo;
            for (f, want) in found.iter().zip([size.y, size.x, size.y, size.x]) {
                assert!((f - want).abs() < 1e-3, "{lo} {hi} {found:?}");
            }
        }
    }

    #[test]
    fn panes_beside_each_other_are_one_window_with_bars() {
        let grid = [
            [2, 2, 10, 10],
            [12, 2, 20, 10],
            [2, 12, 10, 20],
            [12, 12, 20, 20],
        ];
        let made = group(&grid, 4);
        assert_eq!(made.len(), 1);
        assert_eq!((made[0].0, made[0].1.len()), ([2, 2, 20, 20], 4));
        assert_eq!(group(&[[2, 2, 10, 10], [30, 2, 38, 10]], 4).len(), 2);
    }

    #[test]
    fn cut_walls_keep_their_area_and_every_window_is_recessed() {
        let art = art();
        let surface = Surface {
            panes: find_panes(&art, None).0,
            art,
            keep: false,
        };
        let parts = build_building(&wall(), &[surface]).unwrap();
        let area = |kind: Kind| -> f32 {
            parts
                .iter()
                .filter(|p| p.kind == kind)
                .flat_map(|p| p.indices.as_chunks::<3>().0.iter().map(move |t| (p, t)))
                .map(|(p, t)| {
                    let [a, b, c] = t.map(|i| Vec3::from_array(p.positions[i as usize]));
                    let n = (b - a).cross(c - a);
                    assert!(n.z >= -1e-5, "a wall face points inwards");
                    n.length() * 0.5
                })
                .sum()
        };
        let glass = 16.0 * 1.0 * 1.75;
        assert!(
            (area(Kind::Pane) - glass).abs() < 0.01,
            "{}",
            area(Kind::Pane)
        );
        assert!(
            (area(Kind::Wall) - (128.0 - glass)).abs() < 0.01,
            "{}",
            area(Kind::Wall)
        );
        let panes = parts.iter().filter(|p| p.kind == Kind::Pane);
        assert!(panes.flat_map(|p| &p.positions).all(|p| p[2] < -0.05));
    }
}
