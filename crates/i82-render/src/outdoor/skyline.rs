//! Distant ranges beyond the playable map, generated and lit at map load. They replace the
//! painted 1999 horizon strip but take their size and rock color from it.

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::{hash3, par_rows, smoothstep};

pub const WIDTH: usize = 4096;
pub const HEIGHT: usize = 288;
/// Elevations of the first and last row in degrees.
pub const LOW: f32 = -1.0;
pub const HIGH: f32 = 14.0;

/// Kilometers from the arena's center to the nearest and the farthest hills.
const START: f32 = 4.3;
const END: f32 = 27.0;

#[derive(Debug, Clone, Copy)]
pub struct Ranges {
    /// Kilometers from the plain to the highest peaks.
    pub height: f32,
    pub rock: Vec3,
    /// Color of the gentle lower slopes.
    pub soil: Vec3,
    /// Flat-topped mesas instead of peaks.
    pub mesa: bool,
    pub snow: bool,
    pub seed: u32,
}

pub struct RangeLight {
    pub sun_dir: Vec3,
    /// Irradiance of the sun on a surface facing it.
    pub sun: Vec3,
    /// Mean radiance of the sky.
    pub sky: Vec3,
    /// Share of a hill's own light left where the ranges begin.
    pub near: f32,
    /// Kilometers for the air to hide 63% of what is left beyond that.
    pub clarity: f32,
}

fn noise(p: Vec2, seed: u32) -> f32 {
    let cell = p.floor();
    let f = p - cell;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let corner = |x: f32, y: f32| {
        let o = Vec2::new(x, y);
        let c = (cell + o).as_ivec2();
        let g = hash3(IVec3::new(c.x, c.y, 0), seed).xy() * 2.0 - 1.0;
        g.dot(f - o)
    };
    let a = corner(0.0, 0.0).lerp(corner(1.0, 0.0), u.x);
    a.lerp(corner(0.0, 1.0).lerp(corner(1.0, 1.0), u.x), u.y) * 1.5
}

impl Ranges {
    /// Kilometers above the plain at a point given in kilometers from the arena's center.
    fn ground(&self, p: Vec2, octaves: u32) -> f32 {
        let far = p.length();
        let rise = smoothstep(4.2, 8.0, far);
        if rise <= 0.0 {
            return 0.0;
        }
        let place = noise(p / 11.0, self.seed) * 0.5 + 0.55;
        if self.mesa {
            let edge =
                noise(p / 1.9, self.seed + 5) * 0.11 + noise(p / 0.55, self.seed + 6) * 0.035;
            let gully = noise(p / 0.21, self.seed + 7) * 0.018;
            let n = place + edge + gully;
            let bench = smoothstep(0.42, 0.56, n) * 0.38;
            let cap = smoothstep(0.585, 0.615, n) * 0.52;
            let crown = smoothstep(0.76, 0.785, n) * 0.22;
            let rough = noise(p / 0.35, self.seed + 8) * 0.012;
            return (bench + cap + crown + rough).max(0.0) * self.height * rise;
        }
        let (mut sum, mut size, mut weight, mut q) = (0.0, 0.56, 1.0_f32, p / 5.6);
        for o in 0..octaves {
            let ridge = 1.0 - noise(q, self.seed + 11 + o).abs() * 1.45;
            let ridge = ridge.max(0.0).powi(2);
            sum += ridge * size * weight;
            // Detail gathers on the ridges and leaves the valleys smooth, as erosion does.
            weight = (ridge * 1.6).clamp(0.0, 1.0);
            size *= 0.46;
            q = Vec2::new(q.x * 1.62 + q.y * 1.21, q.y * 1.62 - q.x * 1.21) + 3.7;
        }
        (sum * place - 0.10).max(0.0) * self.height * rise * 1.25
    }

    fn shade(&self, p: Vec2, y: f32, light: &RangeLight) -> Vec3 {
        let e = 0.022 + p.length() * 0.0014;
        let dx = self.ground(p + Vec2::X * e, 8) - self.ground(p - Vec2::X * e, 8);
        let dz = self.ground(p + Vec2::Y * e, 8) - self.ground(p - Vec2::Y * e, 8);
        let n = Vec3::new(-dx, 2.0 * e, -dz).normalize();
        let mut lit = n.dot(light.sun_dir).max(0.0);
        if lit > 0.0 {
            let flat = light.sun_dir.xz();
            let slope = light.sun_dir.y / flat.length().max(0.05);
            for t in [0.08, 0.18, 0.35, 0.65, 1.1, 1.8, 2.9, 4.5] {
                let over = self.ground(p + flat.normalize_or_zero() * t, 5) - (y + slope * t);
                lit *= 1.0 - smoothstep(-0.004, 0.03, over);
            }
        }
        let grain = noise(p / 0.16, self.seed + 21) * 0.5 + noise(p / 0.05, self.seed + 22) * 0.3;
        let steep = smoothstep(0.93, 0.74, n.y + grain * 0.06);
        let mut albedo = self.soil.lerp(self.rock, steep) * (1.0 + grain * 0.28);
        if self.mesa {
            // Sediment beds run level across every cliff.
            let bed = noise(Vec2::new(y * 26.0, 0.3), self.seed + 23);
            albedo *= 1.0 + 0.34 * bed * steep;
        }
        if self.snow {
            let cover = smoothstep(0.62, 0.80, n.y + grain * 0.12);
            albedo = albedo.lerp(Vec3::new(0.80, 0.83, 0.88), cover);
        }
        let open = 0.55 + 0.45 * n.y;
        albedo
            * (light.sun * lit / std::f32::consts::PI
                + light.sky * open
                + light.sun * light.sun_dir.y * self.soil * 0.10 * (1.0 - n.y))
    }

    /// `(radiance, coverage)` panorama. `haze` is the color of the air in front of a hill in this
    /// direction, at a depth from 0 for the nearest range to 1 for the farthest.
    pub fn panorama(
        &self,
        light: &RangeLight,
        haze: impl Fn(Vec3, f32) -> Vec3 + Sync,
    ) -> Vec<Vec4> {
        // Columns first: each one walks outward and keeps only what rises above it.
        let mut columns = vec![Vec4::ZERO; WIDTH * HEIGHT];
        par_rows(&mut columns, HEIGHT, |x, column| {
            let (s, c) = ((x as f32 + 0.5) / WIDTH as f32 * TAU).sin_cos();
            let out = Vec2::new(c, s);
            let dir = Vec3::new(c, 0.03, s).normalize();
            let (front, back) = (haze(dir, 0.0), haze(dir, 1.0));
            let mut top = 0.0_f32;
            let mut far = START;
            while far < END {
                let p = out * far;
                let y = self.ground(p, 8);
                let elevation = (y / far - far / 12720.0).atan().to_degrees();
                let row = ((elevation - LOW) / (HIGH - LOW) * HEIGHT as f32).min(HEIGHT as f32);
                if row > top {
                    let seen = light.near * (-(far - START) / light.clarity).exp();
                    let air = front.lerp(back, (far - START) / (END - START));
                    let color = self.shade(p, y, light) * seen + air * (1.0 - seen);
                    let first = top as usize;
                    let last = (row.ceil() as usize).min(HEIGHT);
                    for (i, texel) in column.iter_mut().enumerate().take(last).skip(first) {
                        let cover = (row - i as f32).min(1.0);
                        if texel.w < cover {
                            // Blend across the partly covered texel of the ridge in front.
                            let old = texel.w;
                            let mixed = texel.truncate() * old + color * (cover - old);
                            *texel = (mixed / cover).extend(cover);
                        }
                    }
                    top = row;
                }
                far += 0.012 + far * 0.0016;
            }
        });
        let mut rows = vec![Vec4::ZERO; WIDTH * HEIGHT];
        par_rows(&mut rows, WIDTH, |y, line| {
            for (x, texel) in line.iter_mut().enumerate() {
                *texel = columns[x * HEIGHT + y];
                // Empty texels keep a neighbor's color so filtering cannot darken the ridge.
                if texel.w <= 0.0 {
                    let below = columns[x * HEIGHT + y.saturating_sub(1)];
                    *texel = below.truncate().extend(0.0);
                }
            }
        });
        rows
    }
}
