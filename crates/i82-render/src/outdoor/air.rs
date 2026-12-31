//! Clear-sky light scattering, computed on the CPU at map load. Single scattering is integrated
//! along each ray and higher orders use the closed form from Hillaire, "A Scalable and Production
//! Ready Sky and Atmosphere Rendering Technique" (2020). Distances are kilometers and the sun's
//! irradiance above the air is 1.

use std::f32::consts::PI;

use bevy::prelude::*;

const GROUND: f32 = 6360.0;
const TOP: f32 = 6460.0;
const RAYLEIGH: Vec3 = Vec3::new(5.802e-3, 13.558e-3, 33.1e-3);
const OZONE: Vec3 = Vec3::new(0.650e-3, 1.881e-3, 0.085e-3);
const MIE: f32 = 3.996e-3;
const MIE_LOSS: f32 = 4.44e-3;
const MIE_G: f32 = 0.78;

const T_MU: usize = 256;
const T_H: usize = 32;
const M_MU: usize = 32;
const M_H: usize = 12;

struct Medium {
    rayleigh: Vec3,
    mie: f32,
    loss: Vec3,
}

/// The atmosphere of one arena. `dust` multiplies the clear-air aerosol load.
pub struct Air {
    dust: f32,
    transmittance: Vec<Vec3>,
    multiple: Vec<Vec3>,
}

/// Distance along a ray from radius `r` with zenith cosine `mu` to a sphere, if it is hit.
fn sphere(r: f32, mu: f32, radius: f32) -> Option<f32> {
    let disc = r * r * (mu * mu - 1.0) + radius * radius;
    if disc < 0.0 {
        return None;
    }
    let far = -r * mu + disc.sqrt();
    let near = -r * mu - disc.sqrt();
    if near > 0.0 {
        Some(near)
    } else {
        (far > 0.0).then_some(far)
    }
}

fn mu_to_x(mu: f32) -> f32 {
    ((mu + 0.15) / 1.15).clamp(0.0, 1.0).sqrt()
}

fn table(values: &[Vec3], w: usize, x: f32, y: f32) -> Vec3 {
    let h = values.len() / w;
    let (x, y) = (
        x.clamp(0.0, 1.0) * (w - 1) as f32,
        y.clamp(0.0, 1.0) * (h - 1) as f32,
    );
    let (x0, y0) = ((x as usize).min(w - 2), (y as usize).min(h - 2));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |x: usize, y: usize| values[y * w + x];
    at(x0, y0)
        .lerp(at(x0 + 1, y0), fx)
        .lerp(at(x0, y0 + 1).lerp(at(x0 + 1, y0 + 1), fx), fy)
}

pub fn henyey(g: f32, c: f32) -> f32 {
    (1.0 - g * g) / (4.0 * PI * (1.0 + g * g - 2.0 * g * c).max(1e-4).powf(1.5))
}

impl Air {
    pub fn new(dust: f32) -> Self {
        let mut air = Self {
            dust,
            transmittance: Vec::new(),
            multiple: Vec::new(),
        };
        air.transmittance = (0..T_MU * T_H)
            .map(|i| {
                let x = (i % T_MU) as f32 / (T_MU - 1) as f32;
                let h = ((i / T_MU) as f32 / (T_H - 1) as f32).powi(2) * (TOP - GROUND);
                air.integrate_loss(h, x * x * 1.15 - 0.15)
            })
            .collect();
        air.multiple = (0..M_MU * M_H)
            .map(|i| {
                let mu = (i % M_MU) as f32 / (M_MU - 1) as f32 * 1.2 - 0.2;
                let h = ((i / M_MU) as f32 / (M_H - 1) as f32).powi(2) * (TOP - GROUND);
                air.integrate_multiple(h, mu)
            })
            .collect();
        air
    }

    fn medium(&self, h: f32) -> Medium {
        let h = h.max(0.0);
        let rayleigh = RAYLEIGH * (-h / 8.0).exp();
        let haze = (-h / 1.2).exp() * self.dust;
        let ozone = OZONE * (1.0 - (h - 25.0).abs() / 15.0).max(0.0);
        Medium {
            rayleigh,
            mie: MIE * haze,
            loss: rayleigh + Vec3::splat(MIE_LOSS * haze) + ozone,
        }
    }

    fn integrate_loss(&self, h: f32, mu: f32) -> Vec3 {
        let r = GROUND + h.max(0.001);
        let Some(end) = sphere(r, mu, TOP) else {
            return Vec3::ONE;
        };
        const N: usize = 40;
        let mut depth = Vec3::ZERO;
        let mut last = 0.0;
        for i in 0..N {
            // Denser near the start, where the air is thickest.
            let t = end * ((i + 1) as f32 / N as f32).powi(2);
            let m = 0.5 * (t + last);
            let y = (r * r + m * m + 2.0 * r * m * mu).sqrt() - GROUND;
            // Below the horizon the planet blocks the sun. A soft edge avoids a hard terminator.
            depth += self.medium(y).loss * (t - last);
            if y < 0.0 {
                depth += Vec3::splat((t - last) * 0.5);
            }
            last = t;
        }
        (-depth).exp()
    }

    /// Share of sunlight that reaches height `h` when the sun's zenith cosine is `mu`.
    pub fn transmittance(&self, h: f32, mu: f32) -> Vec3 {
        let y = (h.max(0.0) / (TOP - GROUND)).sqrt();
        table(&self.transmittance, T_MU, mu_to_x(mu), y)
    }

    fn multiple(&self, h: f32, mu: f32) -> Vec3 {
        let y = (h.max(0.0) / (TOP - GROUND)).sqrt();
        table(&self.multiple, M_MU, (mu + 0.2) / 1.2, y)
    }

    fn integrate_multiple(&self, h: f32, mu_sun: f32) -> Vec3 {
        const DIRS: usize = 64;
        const STEPS: usize = 16;
        let r = GROUND + h.max(0.01);
        let sun = Vec3::new((1.0 - mu_sun * mu_sun).max(0.0).sqrt(), mu_sun, 0.0);
        let (mut second, mut feedback) = (Vec3::ZERO, Vec3::ZERO);
        for i in 0..DIRS {
            let y = 1.0 - (2 * i + 1) as f32 / DIRS as f32;
            let ring = (1.0 - y * y).sqrt();
            let (s, c) = (i as f32 * 2.399_963).sin_cos();
            let dir = Vec3::new(c * ring, y, s * ring);
            let ground = sphere(r, y, GROUND);
            let end = ground.or(sphere(r, y, TOP)).unwrap_or(0.0);
            let dt = end / STEPS as f32;
            let mut through = Vec3::ONE;
            for k in 0..STEPS {
                let p = Vec3::new(0.0, r, 0.0) + dir * (dt * (k as f32 + 0.5));
                let height = p.length() - GROUND;
                let m = self.medium(height);
                let scatter = m.rayleigh + Vec3::splat(m.mie);
                let step = (-m.loss * dt).exp();
                let gain = through * (Vec3::ONE - step) / m.loss.max(Vec3::splat(1e-7));
                let lit = self.transmittance(height, p.normalize().dot(sun));
                second += gain * scatter * lit / (4.0 * PI);
                feedback += gain * scatter;
                through *= step;
            }
            if ground.is_some() {
                let p = (Vec3::new(0.0, r, 0.0) + dir * end).normalize();
                let mu = p.dot(sun);
                second += through * self.transmittance(0.0, mu) * mu.max(0.0) * 0.3 / PI;
            }
        }
        second /= DIRS as f32;
        feedback /= DIRS as f32;
        second / (Vec3::ONE - feedback).max(Vec3::splat(0.1))
    }

    /// Radiance of the cloudless sky seen from the ground, without the sun's disc.
    pub fn sky(&self, dir: Vec3, sun: Vec3) -> Vec3 {
        const STEPS: usize = 36;
        let origin = Vec3::new(0.0, GROUND + 0.2, 0.0);
        let mu = dir.y.max(0.002);
        let end = sphere(origin.y, mu, TOP).unwrap_or(0.0);
        let c = dir.dot(sun);
        let rayleigh = 3.0 / (16.0 * PI) * (1.0 + c * c);
        let mie = henyey(MIE_G, c);
        let dir = Vec3::new(dir.x, mu, dir.z).normalize();
        let (mut light, mut through) = (Vec3::ZERO, Vec3::ONE);
        let mut last = 0.0;
        for i in 0..STEPS {
            let t = end * ((i + 1) as f32 / STEPS as f32).powi(2);
            let p = origin + dir * (0.5 * (t + last));
            let height = p.length() - GROUND;
            let up = p.normalize().dot(sun);
            let m = self.medium(height);
            let step = (-m.loss * (t - last)).exp();
            let gain = through * (Vec3::ONE - step) / m.loss.max(Vec3::splat(1e-7));
            let single =
                (m.rayleigh * rayleigh + Vec3::splat(m.mie * mie)) * self.transmittance(height, up);
            let many = (m.rayleigh + Vec3::splat(m.mie)) * self.multiple(height, up);
            light += gain * (single + many);
            through *= step;
            last = t;
        }
        light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_sky_is_blue_and_a_low_sun_is_red() {
        let air = Air::new(1.0);
        let noon = Vec3::new(0.41, 0.82, 0.41).normalize();
        let zenith = air.sky(Vec3::Y, noon);
        assert!(zenith.is_finite() && zenith.z > zenith.x * 2.0, "{zenith}");
        // Daylight is mostly direct: the open sky adds roughly a tenth to a third of the sun.
        let mut sky = Vec3::ZERO;
        for i in 0..256 {
            let y = (i as f32 + 0.5) / 256.0;
            let (s, c) = (i as f32 * 2.399_963).sin_cos();
            let ring = (1.0 - y * y).sqrt();
            sky += air.sky(Vec3::new(c * ring, y, s * ring), noon) * y * 2.0 * PI / 256.0;
        }
        let sun = air.transmittance(0.0, noon.y) * noon.y;
        let ratio = sky.y / sun.y;
        assert!((0.08..0.35).contains(&ratio), "sky to sun {ratio}");

        let low = air.transmittance(0.0, 5.0_f32.to_radians().sin());
        assert!(low.x > low.z * 4.0, "{low}");
        assert!(air.transmittance(0.0, -0.1).max_element() < 0.02);
    }
}
