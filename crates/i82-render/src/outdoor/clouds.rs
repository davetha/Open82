//! Volumetric clouds marched once at map load into a panorama. The shapes come from tileable
//! Perlin-Worley noise and the light from a short march toward the sun, after Schneider, "The
//! Real-Time Volumetric Cloudscapes of Horizon Zero Dawn" (2015).

use std::sync::OnceLock;

use bevy::prelude::*;

use super::air::henyey;
use super::{hash3, par_rows, smoothstep};

const BASE: usize = 96;
const DETAIL: usize = 32;
const WEATHER: usize = 256;
/// Kilometers covered by one repeat of the weather map.
const WEATHER_SPAN: f32 = 34.0;
const EARTH: f32 = 6360.0;

/// Panorama size. Rows are spaced by [`row_elevation`].
pub const WIDTH: usize = 4096;
pub const HEIGHT: usize = 896;

/// What kind of clouds an arena has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudCover {
    /// Share of the sky covered, 0 to 1.
    pub amount: f32,
    /// Kilometers above the ground.
    pub base: f32,
    pub thickness: f32,
    /// Extinction per kilometer at full density.
    pub density: f32,
    /// High ice clouds, 0 to 1.
    pub cirrus: f32,
    pub seed: u32,
}

/// Light on the clouds in display units.
#[derive(Debug, Clone, Copy)]
pub struct CloudLight {
    pub sun_dir: Vec3,
    pub sun: Vec3,
    pub sky: Vec3,
    pub ground: Vec3,
}

struct Noise {
    base: Vec<f32>,
    detail: Vec<f32>,
    weather: Vec<f32>,
}

fn worley(p: Vec3, cells: i32, seed: u32) -> f32 {
    let q = p * cells as f32;
    let cell = q.floor().as_ivec3();
    let mut best = 9.0_f32;
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                let c = cell + IVec3::new(x, y, z);
                let h = hash3(c.rem_euclid(IVec3::splat(cells)), seed);
                best = best.min((c.as_vec3() + h).distance_squared(q));
            }
        }
    }
    1.0 - best.sqrt().min(1.0)
}

fn gradient(p: Vec3, cells: i32, seed: u32) -> f32 {
    let q = p * cells as f32;
    let cell = q.floor();
    let f = q - cell;
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let corner = |x: i32, y: i32, z: i32| {
        let o = IVec3::new(x, y, z);
        let g = hash3((cell.as_ivec3() + o).rem_euclid(IVec3::splat(cells)), seed) * 2.0 - 1.0;
        g.dot(f - o.as_vec3())
    };
    let row = |y, z| corner(0, y, z).lerp(corner(1, y, z), u.x);
    let face = |z| row(0, z).lerp(row(1, z), u.y);
    face(0).lerp(face(1), u.z)
}

fn remap(v: f32, a: f32, b: f32) -> f32 {
    ((v - a) / (b - a).max(1e-4)).clamp(0.0, 1.0)
}

impl Noise {
    fn get() -> &'static Self {
        static NOISE: OnceLock<Noise> = OnceLock::new();
        NOISE.get_or_init(Self::build)
    }

    fn build() -> Self {
        let mut base = vec![0.0; BASE * BASE * BASE];
        par_rows(&mut base, BASE, |row, out| {
            for (x, v) in out.iter_mut().enumerate() {
                let p = Vec3::new(x as f32, (row % BASE) as f32, (row / BASE) as f32) / BASE as f32;
                let perlin = (0..5).fold(0.0, |s, o| {
                    s + gradient(p, 4 << o, 7 + o) * 0.5_f32.powi(o as i32)
                }) * 0.75
                    + 0.5;
                let cells =
                    worley(p, 4, 31) * 0.625 + worley(p, 8, 32) * 0.25 + worley(p, 16, 33) * 0.125;
                // Billows from the cells, connected by the smooth noise.
                *v = remap(perlin, cells - 1.0, 1.0) * 0.55 + cells * 0.45;
            }
        });
        let mut detail = vec![0.0; DETAIL * DETAIL * DETAIL];
        par_rows(&mut detail, DETAIL, |row, out| {
            for (x, v) in out.iter_mut().enumerate() {
                let p = Vec3::new(x as f32, (row % DETAIL) as f32, (row / DETAIL) as f32)
                    / DETAIL as f32;
                *v = worley(p, 3, 41) * 0.6 + worley(p, 6, 42) * 0.28 + worley(p, 11, 43) * 0.12;
            }
        });
        let mut weather = vec![0.0; WEATHER * WEATHER];
        par_rows(&mut weather, WEATHER, |row, out| {
            for (x, v) in out.iter_mut().enumerate() {
                let p = Vec3::new(x as f32, 0.0, row as f32) / WEATHER as f32;
                *v = (0..4).fold(0.0, |s, o| {
                    s + gradient(p + Vec3::Y * 0.37, 6 << o, 51 + o) * 0.55_f32.powi(o as i32)
                }) * 0.85
                    + 0.5;
            }
        });
        Self {
            base,
            detail,
            weather,
        }
    }
}

/// Trilinear lookup that repeats in all three axes.
fn cube(data: &[f32], n: usize, p: Vec3) -> f32 {
    let q = (p - p.floor()) * n as f32;
    let i = [q.x as usize % n, q.y as usize % n, q.z as usize % n];
    let f = q - q.floor();
    let j = i.map(|v| (v + 1) % n);
    let at = |x: usize, y: usize, z: usize| data[(z * n + y) * n + x];
    let row = |y, z| at(i[0], y, z) + (at(j[0], y, z) - at(i[0], y, z)) * f.x;
    let face = |z| {
        let a = row(i[1], z);
        a + (row(j[1], z) - a) * f.y
    };
    let a = face(i[2]);
    a + (face(j[2]) - a) * f.z
}

fn sheet(data: &[f32], n: usize, p: Vec2) -> f32 {
    let q = (p - p.floor()) * n as f32;
    let (x, y) = (q.x as usize % n, q.y as usize % n);
    let (x1, y1) = ((x + 1) % n, (y + 1) % n);
    let (fx, fy) = (q.x.fract(), q.y.fract());
    let a = data[y * n + x] + (data[y * n + x1] - data[y * n + x]) * fx;
    let b = data[y1 * n + x] + (data[y1 * n + x1] - data[y1 * n + x]) * fx;
    a + (b - a) * fy
}

/// Rows crowd toward the horizon, where a driver looks.
pub fn row_elevation(v: f32) -> f32 {
    v.clamp(0.0, 1.0).powf(1.5) * std::f32::consts::FRAC_PI_2
}

pub fn elevation_row(elevation: f32) -> f32 {
    (elevation.max(0.0) / std::f32::consts::FRAC_PI_2).powf(1.0 / 1.5)
}

/// Height above the ground after `t` kilometers along a ray, on the curved Earth.
fn altitude(dir_y: f32, t: f32) -> f32 {
    ((EARTH * EARTH + t * t + 2.0 * EARTH * t * dir_y).sqrt()) - EARTH
}

fn reach(dir_y: f32, height: f32) -> f32 {
    let b = EARTH * dir_y;
    -b + (b * b + 2.0 * EARTH * height + height * height).sqrt()
}

impl CloudCover {
    fn offset(&self) -> Vec2 {
        let h = hash3(IVec3::new(self.seed as i32, 3, 7), 99);
        Vec2::new(h.x, h.y)
    }

    fn sample(&self, noise: &Noise, p: Vec3, offset: Vec2, fine: bool) -> f32 {
        let h = (p.y - self.base) / self.thickness;
        if !(0.0..=1.0).contains(&h) {
            return 0.0;
        }
        let w = sheet(&noise.weather, WEATHER, p.xz() / WEATHER_SPAN + offset);
        // Where the weather map is high the clouds are both denser and taller.
        let local = remap(w, 0.86 - self.amount * 0.80, 1.02 - self.amount * 0.52);
        if local <= 0.0 {
            return 0.0;
        }
        let top = 0.30 + 0.70 * local;
        let shape = smoothstep(0.0, 0.07, h) * (1.0 - smoothstep(top * 0.45, top, h));
        let q = Vec3::new(p.x + offset.x * 40.0, p.y * 1.15, p.z + offset.y * 40.0);
        let body = cube(&noise.base, BASE, q / 3.9);
        let d = remap(body * shape, 0.62 - 0.34 * local, 0.92 - 0.22 * local);
        if d <= 0.0 || !fine {
            return d * local.sqrt();
        }
        let wisps = cube(&noise.detail, DETAIL, q / 1.05) * 0.55
            + cube(&noise.detail, DETAIL, q / 0.37) * 0.45;
        // Ragged at the base, cauliflower on top.
        let bite = if h < 0.18 { wisps } else { 1.0 - wisps };
        remap(d, bite * 0.80 * (1.0 - d * 0.6), 1.0) * local.sqrt()
    }

    /// `(radiance, transmittance)` along one ray. `haze` is the clear sky behind the clouds.
    fn march(&self, noise: &Noise, dir: Vec3, light: &CloudLight, haze: Vec3) -> (Vec3, f32) {
        let offset = self.offset();
        let mut color = Vec3::ZERO;
        let mut through = 1.0_f32;
        let c = dir.dot(light.sun_dir);
        let start = reach(dir.y, self.base);
        let end = reach(dir.y, self.base + self.thickness).min(start + 26.0);
        if self.amount > 0.01 && start < 90.0 {
            // Fewer steps far away, where a pixel covers more cloud.
            let fine = (0.032 + start * 0.0022).min((end - start) / 24.0);
            let mut t = start + fine * hash3((dir * 4096.0).as_ivec3(), 5).x;
            let mut empty = 0;
            let mut depth_sum = Vec2::ZERO;
            while t < end && through > 0.02 {
                let p = Vec3::new(dir.x * t, altitude(dir.y, t), dir.z * t);
                let d = self.sample(noise, p, offset, true);
                if d <= 0.003 {
                    empty += 1;
                    t += if empty > 4 { fine * 2.6 } else { fine };
                    continue;
                }
                if empty > 4 {
                    // Step back in after a long stride so edges stay sharp.
                    t -= fine * 1.6;
                    empty = 0;
                    continue;
                }
                empty = 0;
                let mut toward_sun = 0.0;
                let mut last = 0.0;
                for reach in [0.05, 0.13, 0.28, 0.55, 1.05, 1.9] {
                    let mid = 0.5 * (last + reach);
                    let q = p + light.sun_dir * mid;
                    toward_sun += self.sample(noise, q, offset, mid < 0.3) * (reach - last);
                    last = reach;
                }
                let tau = toward_sun * self.density;
                // Octaves of ever softer scattering stand in for the many bounces that
                // make real clouds white.
                let mut glow = 0.0;
                let (mut a, mut b, mut g) = (1.0_f32, 1.0_f32, 1.0_f32);
                for _ in 0..5 {
                    let phase = henyey(0.80 * g, c) * 0.65 + henyey(-0.22 * g, c) * 0.35;
                    glow += a * (-tau * b).exp() * phase;
                    a *= 0.80;
                    b *= 0.30;
                    g *= 0.55;
                }
                let h = ((p.y - self.base) / self.thickness).clamp(0.0, 1.0);
                let ambient = light.sky * (0.45 + 0.65 * h) + light.ground * (0.60 * (1.0 - h));
                let source = light.sun * glow + ambient * (0.45 + 0.55 * (-d * 1.5).exp());
                let step = (-d * self.density * fine).exp();
                color += source * (through * (1.0 - step));
                depth_sum += Vec2::new(t, 1.0) * (through * (1.0 - step));
                through *= step;
                t += fine;
            }
            // Distant clouds sink into the same air as everything else.
            if depth_sum.y > 0.0 {
                let air = (-(depth_sum.x / depth_sum.y) / 38.0).exp();
                let cover = 1.0 - through;
                color = color * air + haze * (cover * (1.0 - air));
            }
        }
        if self.cirrus > 0.0 && through > 0.02 {
            let t = reach(dir.y, 8.5);
            let p = Vec2::new(dir.x, dir.z) * t / 60.0 + offset;
            let warp = sheet(&noise.weather, WEATHER, p * 0.6) - 0.5;
            let streak = Vec2::new(p.x * 0.5 + p.y * 0.16, p.y * 1.5 - p.x * 0.48) + warp * 0.10;
            let a = sheet(&noise.weather, WEATHER, streak);
            let b = sheet(&noise.weather, WEATHER, streak * Vec2::new(2.3, 5.1) + 0.31);
            let patch = smoothstep(0.50, 0.85, sheet(&noise.weather, WEATHER, p * 0.8 + 0.4));
            let veil = smoothstep(0.40, 1.05, a * 0.62 + b * 0.42) * patch * self.cirrus * 0.55;
            let phase = henyey(0.72, c) * 0.55 + 0.055;
            let air = (-t / 70.0).exp();
            let ice = light.sun * phase * 1.5 + light.sky * 0.8;
            let ice = ice * air + haze * (1.0 - air);
            color += ice * (through * veil);
            through *= 1.0 - veil;
        }
        (color, through)
    }

    /// The panorama as `(red, green, blue, transmittance)` rows, horizon first.
    pub fn panorama(&self, light: &CloudLight, haze: impl Fn(Vec3) -> Vec3 + Sync) -> Vec<Vec4> {
        let noise = Noise::get();
        let mut out = vec![Vec4::W; WIDTH * HEIGHT];
        par_rows(&mut out, WIDTH, |row, line| {
            let elevation = row_elevation((row as f32 + 0.5) / HEIGHT as f32);
            let (y, ring) = elevation.sin_cos();
            for (x, texel) in line.iter_mut().enumerate() {
                let azimuth = (x as f32 + 0.5) / WIDTH as f32 * std::f32::consts::TAU;
                let (s, c) = azimuth.sin_cos();
                let dir = Vec3::new(c * ring, y.max(0.004), s * ring);
                let (color, through) = self.march(noise, dir, light, haze(dir));
                *texel = color.extend(through);
            }
        });
        out
    }
}
