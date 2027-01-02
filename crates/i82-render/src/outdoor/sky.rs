//! One arena's sky and the light that comes from it. Sun height, haze, cloud cover and color are
//! read from the level's own `.msa` record and sky art, then the sky is rendered from physics.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_path};
use bevy::camera::Exposure;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::EnvironmentMapLight;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialPipeline, MaterialPipelineKey};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;
use i82_formats::ascii::{MsaLevel, WeatherKind};
use i82_formats::image_fmt::decode_texture_by_ext;
use i82_vfs::VfsProvider;

use super::air::Air;
use super::clouds::{self, CloudCover, CloudLight};
use super::skyline::{self, RangeLight, Ranges};
use super::{lum, smoothstep};
use crate::realism::AerialHaze;
use crate::rt_bake::linear_rgb;

const AIR_W: usize = 256;
const AIR_H: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Day,
    /// The painted sky is red or orange above the horizon, so the sun sits low.
    LowSun,
    /// Rain or snow clouds, still daylight.
    Overcast,
    /// The painted sky is nearly black under storm clouds.
    Storm,
    Night,
}

impl Mood {
    /// Lit by the sun rather than by whatever the level uses at night.
    pub fn is_day(self) -> bool {
        matches!(self, Self::Day | Self::LowSun | Self::Overcast)
    }
}

/// What the 1999 sky painting says about the weather and the hour.
#[derive(Debug, Clone)]
struct Painting {
    /// Mean linear color of each band from the zenith (first) to the horizon.
    bands: Vec<Vec3>,
    /// Brightness variation inside the bands: 0 for a plain gradient.
    contrast: f32,
}

impl Painting {
    const BANDS: usize = 24;

    fn read(name: &str, vfs: &dyn VfsProvider) -> Option<Self> {
        let image = decode_texture_by_ext(name, &vfs.read_bytes(name).ok()?).ok()?;
        let (w, h) = (image.width as usize, image.height as usize);
        if w == 0 || h < Self::BANDS {
            return None;
        }
        let mut bands = vec![Vec3::ZERO; Self::BANDS];
        let mut counts = vec![0.0_f32; Self::BANDS];
        let mut spread = 0.0;
        for y in 0..h {
            let row = &image.rgba8.as_chunks::<4>().0[y * w..(y + 1) * w];
            let mean = row
                .iter()
                .map(|&[r, g, b, _]| linear_rgb([r, g, b]))
                .sum::<Vec3>()
                / w as f32;
            let deviation = row
                .iter()
                .map(|&[r, g, b, _]| (lum(linear_rgb([r, g, b])) - lum(mean)).abs())
                .sum::<f32>()
                / w as f32;
            spread += deviation / (lum(mean) + 0.02) / h as f32;
            let band = y * Self::BANDS / h;
            bands[band] += mean;
            counts[band] += 1.0;
        }
        for (band, n) in bands.iter_mut().zip(counts) {
            *band /= n.max(1.0);
        }
        Some(Self {
            bands,
            contrast: spread,
        })
    }

    /// The retail dome maps the painting by the sine of the elevation.
    fn at(&self, dir_y: f32) -> Vec3 {
        let t = (1.0 - dir_y.clamp(0.0, 1.0)) * (Self::BANDS - 1) as f32;
        let i = (t as usize).min(Self::BANDS - 2);
        self.bands[i].lerp(self.bands[i + 1], t - i as f32)
    }

    fn mean(&self) -> Vec3 {
        self.bands.iter().sum::<Vec3>() / Self::BANDS as f32
    }

    /// How red the lower half is, 0 for a blue or grey sky and 1 for a burning one.
    fn redness(&self) -> f32 {
        let low = self.bands[Self::BANDS / 2..].iter().sum::<Vec3>();
        smoothstep(1.05, 4.0, low.x / low.z.max(1e-3))
    }
}

/// Hills of the painted horizon strip.
struct Strip {
    rock: Vec3,
    /// Share of the skyline that runs level or in long straight lines.
    flat: f32,
}

fn read_strip(msa: &MsaLevel, vfs: &dyn VfsProvider) -> Option<Strip> {
    let image = crate::sky::panorama(msa, vfs)?;
    let (w, h) = (image.width as usize, image.height as usize);
    let texels = image.rgba8.as_chunks::<4>().0;
    let tops: Vec<usize> = (0..w)
        .map(|x| (0..h).find(|y| texels[y * w + x][3] > 127).unwrap_or(h))
        .collect();
    let (mut sum, mut count) = (Vec3::ZERO, 0.0_f32);
    for (x, &top) in tops.iter().enumerate() {
        // The hills are the part between the ridge and the plain in front of them.
        for y in top + 2..(top + h / 5).min(h) {
            let [r, g, b, _] = texels[y * w + x];
            sum += linear_rgb([r, g, b]);
            count += 1.0;
        }
    }
    let straight = tops
        .windows(17)
        .filter(|t| {
            let line = |i: usize| t[0] as f32 + (t[16] as f32 - t[0] as f32) * i as f32 / 16.0;
            (0..17).all(|i| (t[i] as f32 - line(i)).abs() <= 1.0)
        })
        .count();
    (count > 0.0).then(|| Strip {
        rock: sum / count,
        flat: straight as f32 / w as f32,
    })
}

/// Everything the renderer needs from an arena's sky. Colors are linear display units, before
/// tone mapping.
pub struct ArenaSky {
    pub mood: Mood,
    pub sun_dir: Vec3,
    /// Where the disc is drawn. Lower than `sun_dir` at sunset.
    sky_sun: Vec3,
    /// How much brighter the ground is lit than the drawn sky would do on its own.
    fill: f32,
    /// Irradiance on a surface facing the sun.
    pub sun: Vec3,
    pub haze: AerialHaze,
    air: Vec<Vec3>,
    clouds: Vec<Vec4>,
    ranges: Option<Vec<Vec4>>,
    stars: f32,
    disc: Vec3,
    drift: f32,
    /// Light per unit of albedo leaving level ground.
    ground: Vec3,
}

fn air_lookup(air: &[Vec3], dir: Vec3) -> Vec3 {
    let u = (dir.z.atan2(dir.x) / TAU).rem_euclid(1.0) * AIR_W as f32 - 0.5;
    let v = (dir.y.clamp(0.0, 1.0).asin() / FRAC_PI_2).sqrt() * AIR_H as f32 - 0.5;
    let v = v.clamp(0.0, (AIR_H - 1) as f32);
    let (x, y) = (u.floor(), v as usize);
    let at = |x: f32, y: usize| {
        air[y.min(AIR_H - 1) * AIR_W + (x as isize).rem_euclid(AIR_W as isize) as usize]
    };
    let row = |y| at(x, y).lerp(at(x + 1.0, y), u - x);
    row(y).lerp(row(y + 1), v - y as f32)
}

fn air_direction(i: usize) -> Vec3 {
    let azimuth = ((i % AIR_W) as f32 + 0.5) / AIR_W as f32 * TAU;
    let v = ((i / AIR_W) as f32 + 0.5) / AIR_H as f32;
    let (s, c) = (v * v * FRAC_PI_2).sin_cos();
    Vec3::new(azimuth.cos() * c, s, azimuth.sin() * c)
}

/// Evenly spread directions above the horizon.
fn hemisphere(n: usize) -> impl Iterator<Item = Vec3> {
    (0..n).map(move |i| {
        let y = (i as f32 + 0.5) / n as f32;
        let ring = (1.0 - y * y).sqrt();
        let (s, c) = (i as f32 * 2.399_963).sin_cos();
        Vec3::new(c * ring, y, s * ring)
    })
}

/// Hue and saturation of `rgb` at luminance 1.
fn chroma(rgb: Vec3) -> Vec3 {
    rgb / lum(rgb).max(1e-4)
}

fn mood_of(msa: &MsaLevel, painting: &Painting) -> Mood {
    let bright = lum(painting.mean());
    let wet = matches!(
        msa.world.weather,
        WeatherKind::Raining | WeatherKind::Thunderstorm
    );
    if bright < 0.07 && wet {
        Mood::Storm
    } else if bright < 0.045 {
        Mood::Night
    } else if wet || msa.world.weather == WeatherKind::Snowing {
        Mood::Overcast
    } else if painting.redness() > 0.02 {
        Mood::LowSun
    } else {
        Mood::Day
    }
}

/// Where the sun stands for this level's painting. The compass direction never changes.
fn sun_direction(msa: &MsaLevel, mood: Mood, redness: f32) -> Vec3 {
    let authored =
        Vec3::from_array(msa.world.lighting.dir).normalize_or(Vec3::new(0.45, 0.78, 0.45));
    if mood != Mood::LowSun {
        return authored.with_y(authored.y.max(0.12)).normalize();
    }
    let elevation = (24.0 - 15.0 * redness).to_radians();
    let flat = Vec3::new(authored.x, 0.0, authored.z).normalize_or(Vec3::X);
    flat * elevation.cos() + Vec3::Y * elevation.sin()
}

/// Ground brightness relative to its albedo. Tuned so the lower half of the m10 frame matches
/// Classic after tone mapping.
const GROUND_LIGHT: f32 = 1.35;

/// The photographic tone curve darkens the sky next to sunlit ground more than an eye does.
const SKY_GAIN: f32 = 1.7;

/// Least light leaving average ground, so that roads, cars and enemies can be told apart.
const DARKEST_DAY: f32 = 0.10;
const DARKEST_STORM: f32 = 0.14;
const DARKEST_NIGHT: f32 = 0.03;

impl ArenaSky {
    /// `None` when the level has no readable sky painting to take its mood from.
    pub fn new(msa: &MsaLevel, vfs: &dyn VfsProvider, soil: Vec3) -> Option<Self> {
        let painting = Painting::read(&msa.sky.sky_texture, vfs)?;
        let mood = mood_of(msa, &painting);
        let redness = painting.redness();
        let sun_dir = sun_direction(msa, mood, redness);
        // The sky of a red level needs a sun near the horizon, but its light then never reaches
        // the ground between the hills. The light therefore stands a few degrees higher.
        let sky_sun = if mood == Mood::LowSun {
            let y = (6.5 - 4.0 * redness).to_radians();
            let flat = Vec3::new(sun_dir.x, 0.0, sun_dir.z).normalize_or(Vec3::X);
            flat * y.cos() + Vec3::Y * y.sin()
        } else {
            sun_dir
        };
        let seed = msa
            .terrain_file
            .bytes()
            .fold(17_u32, |h, b| h.wrapping_mul(31).wrapping_add(b.into()));
        let light = &msa.world.lighting;
        let cloudy = smoothstep(0.03, 0.40, painting.contrast);

        let dust = match mood {
            Mood::Day => 1.9,
            Mood::LowSun => 1.8 + redness,
            _ => 2.5,
        };
        // Night skies are too dark for scattered sunlight, so their painting sets the gradient.
        let (mut air, sun_above, mut sun) = if mood.is_day() {
            let model = Air::new(dust);
            let sun_dir = sky_sun;
            let mut air = vec![Vec3::ZERO; AIR_W * AIR_H];
            super::par_rows(&mut air, AIR_W, |row, line| {
                for (x, texel) in line.iter_mut().enumerate() {
                    *texel = model.sky(air_direction(row * AIR_W + x), sun_dir);
                }
            });
            (
                air,
                model.transmittance(2.5, sun_dir.y),
                model.transmittance(0.0, sun_dir.y),
            )
        } else {
            let gain = if mood == Mood::Night { 0.9 } else { 3.2 };
            let air = (0..AIR_W * AIR_H)
                .map(|i| painting.at(air_direction(i).y) * gain)
                .collect();
            let moon = linear_rgb(light.color_rgb) * light.diffuse;
            let level = lum(painting.mean()) * if mood == Mood::Night { 1.6 } else { 16.0 };
            (air, moon * level.max(0.02), Vec3::ZERO)
        };

        if mood.is_day() {
            // Lean toward the painting's own hue so each level keeps its character.
            let pull = match mood {
                // A pastel dawn is all in its colors. A burning sky is already red by itself.
                Mood::LowSun => 0.92 - 0.22 * redness,
                Mood::Overcast => 0.0,
                _ => 0.10,
            };
            for (i, texel) in air.iter_mut().enumerate() {
                let want = chroma(painting.at(air_direction(i).y)) / chroma(*texel);
                *texel *=
                    Vec3::ONE.lerp(want.clamp(Vec3::splat(0.4), Vec3::splat(2.5)), pull) * SKY_GAIN;
            }
            let want = linear_rgb(light.color_rgb);
            let want = chroma(want) / chroma(Vec3::ONE);
            let pastel = if mood == Mood::LowSun {
                1.0 - smoothstep(0.1, 0.5, redness)
            } else {
                0.0
            };
            sun = (sun * Vec3::ONE.lerp(want, 0.35)).lerp(want * lum(sun), 0.75 * pastel);
            if mood == Mood::LowSun && pastel < 1.0 {
                // Eyes adapt to a warm sun, and an orange light would erase every other color.
                sun = sun.lerp(Vec3::splat(lum(sun)), 0.45 - 0.35 * redness);
            }
        }

        let cover = match mood {
            Mood::Day | Mood::LowSun => CloudCover {
                amount: cloudy * if mood == Mood::Day { 0.46 } else { 0.50 },
                base: 1.5,
                thickness: 1.7,
                density: 22.0,
                cirrus: 0.35 + 0.45 * cloudy,
                seed,
            },
            Mood::Overcast | Mood::Storm => CloudCover {
                amount: 1.0,
                base: 0.95,
                thickness: 1.5,
                density: 9.0,
                cirrus: 0.0,
                seed,
            },
            Mood::Night => CloudCover {
                amount: cloudy.min(0.3) * 0.6,
                base: 2.2,
                thickness: 1.0,
                density: 12.0,
                cirrus: 0.4,
                seed,
            },
        };
        let mean = |f: &dyn Fn(Vec3) -> Vec3| hemisphere(512).map(f).sum::<Vec3>() / 512.0;
        let overhead = mean(&|d| air_lookup(&air, d));
        let bounce = soil * (sun * sun_dir.y / PI + overhead);
        let mut panorama = cover.panorama(
            &CloudLight {
                sun_dir: sky_sun,
                sun: sun_above,
                sky: overhead,
                ground: if mood.is_day() {
                    bounce
                } else {
                    painting.at(0.0) * 0.8
                },
            },
            |dir| air_lookup(&air, dir),
        );

        if mood == Mood::Overcast {
            // Almost no direct sun gets through a closed deck.
            sun *= 0.16;
        }
        let composed = |panorama: &[Vec4], air: &[Vec3], dir: Vec3| {
            let cloud = cloud_lookup(panorama, dir);
            air_lookup(air, dir) * cloud.w + cloud.truncate()
        };
        let mut ground = overhead;
        let mut fill = 1.0_f32;
        if mood.is_day() {
            let sky_light = hemisphere(1024)
                .map(|d| composed(&panorama, &air, d) * d.y)
                .sum::<Vec3>()
                * (2.0 / 1024.0);
            let received = lum(sun * sun_dir.y / PI + sky_light);
            let classic = light.ambient + light.diffuse * sun_dir.y.max(0.35);
            // A camera closes down for snow and opens up a little for dark forest ground.
            let albedo = lum(soil).max(0.02);
            let bright = (0.32 / albedo.max(0.32)).powf(0.65) * (0.16 / albedo).clamp(1.0, 1.5);
            let mut exposure =
                classic.clamp(0.45, 1.1) * GROUND_LIGHT * bright / received.max(1e-4);
            // A low sun leaves the ground dim. Do not burn out the sky to make up for it.
            let sky_mean = lum(mean(&|d| composed(&panorama, &air, d))) * exposure;
            let most = if mood == Mood::LowSun { 0.34 } else { 0.75 };
            fill = (sky_mean / most).clamp(1.0, 4.0);
            exposure /= (sky_mean / most).max(1.0);
            for texel in &mut air {
                *texel *= exposure;
            }
            for texel in &mut panorama {
                *texel = (texel.truncate() * exposure).extend(texel.w);
            }
            if mood == Mood::LowSun {
                // The low sun rakes across the ground and leaves most of it in shade.
                fill *= 1.5;
            }
            sun *= exposure * fill;
            ground = sun * sun_dir.y / PI + sky_light * exposure * fill;
            // Dark soil would hide the road and other cars. Light the ground, not the sky.
            let lift = (DARKEST_DAY / lum(soil * ground).max(1e-4)).clamp(1.0, 1.8);
            fill *= lift;
            sun *= lift;
            ground *= lift;
        }

        let around = |y: f32| {
            (0..64)
                .map(|i| {
                    let (s, c) = (i as f32 / 64.0 * TAU).sin_cos();
                    let dir = Vec3::new(c, y, s).normalize();
                    if mood == Mood::Overcast || mood == Mood::Storm {
                        composed(&panorama, &air, dir)
                    } else {
                        air_lookup(&air, dir)
                    }
                })
                .collect::<Vec<_>>()
        };
        let mut rim = around(if mood == Mood::Day { 0.09 } else { 0.05 });
        let toward = Vec3::new(sky_sun.x, 0.0, sky_sun.z).normalize_or(Vec3::X);
        let sunward = air_lookup(&air, (toward + Vec3::Y * 0.035).normalize());
        rim.sort_by(|a, b| lum(*a).total_cmp(&lum(*b)));
        // The darker half faces away from the sun. The glow term adds the rest.
        let fog = rim[..32].iter().sum::<Vec3>() / 32.0;
        // Dusty air scatters all colors, so distance greys more than it blues.
        let fog = fog.lerp(
            Vec3::splat(lum(fog)),
            if mood == Mood::Day { 0.30 } else { 0.0 },
        );
        // Air in front of a hill is never as bright as the whole depth of air behind it.
        let fog = fog * if mood == Mood::Day { 0.88 } else { 1.0 };
        let exponent = if mood == Mood::LowSun { 9.0 } else { 5.0 };
        let glow = if mood == Mood::LowSun {
            (sunward - fog).max(Vec3::ZERO) * 0.5
        } else {
            Vec3::ZERO
        };
        let haze = AerialHaze {
            fog,
            sun_dir,
            glow,
            exponent,
            band: 1.0,
            fog_sun: glow / sun.max(Vec3::splat(1e-3)),
            daylit: true,
            physical: true,
        };

        // City nights keep their painted strip: its lit casinos are the landmark.
        let strip = (mood != Mood::Night)
            .then(|| read_strip(msa, vfs))
            .flatten();
        let closed = matches!(mood, Mood::Overcast | Mood::Storm);
        let ranges = strip.map(|strip| {
            let sky_mean = mean(&|d| composed(&panorama, &air, d));
            let bright = lum(strip.rock);
            let rock = strip.rock * (bright * 1.5).clamp(0.12, 0.34) / bright.max(1e-3);
            let mesa = strip.rock.x > strip.rock.z * 4.0 || strip.flat > 0.6;
            info!(
                "Skyline: mesa {mesa}, level share {:.2}, rock {:.2}",
                strip.flat, strip.rock
            );
            Ranges {
                height: 1.25 + 1.35 * msa.sky.horizon_height.clamp(0.15, 0.95),
                // The strip is painted hazy blue already. The air adds its own.
                rock: rock.lerp(soil, 0.6),
                soil: soil * 0.9,
                mesa,
                snow: msa.world.weather == WeatherKind::Snowing,
                seed,
            }
            .panorama(
                &RangeLight {
                    sun_dir,
                    sun,
                    sky: sky_mean,
                    // Never clearer than the arena's own hills where the fog ends.
                    near: if closed { 0.12 } else { 0.24 },
                    clarity: if closed { 6.0 } else { 22.0 },
                },
                |dir, depth| {
                    let sunward = dir.dot(sky_sun).max(0.0).powf(exponent);
                    let near = fog + glow * sunward;
                    let depth = if closed { 0.0 } else { depth };
                    near.lerp(air_lookup(&air, dir), depth * 0.35)
                },
            )
        });

        info!(
            "Realistic Sky: {mood:?}, sun {:.0} degrees up, cloud cover {:.0}%, painting contrast {:.2}, redness {redness:.2}",
            sun_dir.y.asin().to_degrees(),
            cover.amount * 100.0,
            painting.contrast,
        );
        Some(Self {
            mood,
            sun_dir,
            sky_sun,
            fill,
            sun,
            haze,
            air,
            clouds: panorama,
            ranges,
            stars: if mood == Mood::Night { 1.0 } else { 0.0 },
            disc: match mood {
                Mood::Day | Mood::LowSun => sun * 60.0,
                Mood::Night => Vec3::new(0.95, 0.96, 1.0) * 0.8,
                _ => Vec3::ZERO,
            },
            drift: if mood == Mood::Storm { 0.012 } else { 0.006 },
            ground,
        })
    }

    /// Radiance in any direction, for reflections and ambient light. The sun's disc is left out
    /// because the directional light already stands for it.
    pub fn radiance(&self, dir: Vec3) -> Vec3 {
        let cloud = cloud_lookup(&self.clouds, dir);
        let mut rgb = air_lookup(&self.air, dir) * cloud.w + cloud.truncate();
        let elevation = dir.y.clamp(-1.0, 1.0).asin().to_degrees();
        if let Some(ranges) = &self.ranges
            && (skyline::LOW..skyline::HIGH).contains(&elevation)
        {
            let u = (dir.z.atan2(dir.x) / TAU).rem_euclid(1.0);
            let x = ((u * skyline::WIDTH as f32) as usize).min(skyline::WIDTH - 1);
            let v = (elevation - skyline::LOW) / (skyline::HIGH - skyline::LOW);
            let y = ((v * skyline::HEIGHT as f32) as usize).min(skyline::HEIGHT - 1);
            let range = ranges[y * skyline::WIDTH + x];
            rgb = rgb.lerp(range.truncate(), range.w);
        }
        let x = dir.y.max(0.0).asin() / BAND;
        let sunward = dir.dot(self.sun_dir).max(0.0).powf(self.haze.exponent);
        rgb.lerp(self.haze.fog + self.haze.glow * sunward, (-x * x).exp())
    }

    pub fn has_ranges(&self) -> bool {
        self.ranges.is_some()
    }

    pub fn fog_color(&self) -> Color {
        Color::linear_rgb(self.haze.fog.x, self.haze.fog.y, self.haze.fog.z)
    }

    /// Reflections and ambient light for the camera.
    pub(crate) fn environment(
        &self,
        msa: &MsaLevel,
        soil: Vec3,
        images: &mut Assets<Image>,
    ) -> EnvironmentMapLight {
        let floor = soil * self.ground;
        let night = self.mood == Mood::Night;
        let average = hemisphere(256).map(|d| self.radiance(d)).sum::<Vec3>() / 256.0;
        let radiance = |dir: Vec3| {
            let mut sky = self.radiance(dir);
            if night {
                // Light bounced around at night is greyer and more even than the painting, whose
                // bright horizon would otherwise wash out every glossy surface.
                sky = sky.lerp(average, 0.8);
                sky = sky.lerp(Vec3::splat(lum(sky)), 0.35);
            }
            sky.lerp(floor, (-dir.y * 8.0).clamp(0.0, 1.0))
        };
        let light = &msa.world.lighting;
        let intensity = if self.mood.is_day() {
            // The cubemap is already exposed.
            self.fill / Exposure::default().exposure()
        } else {
            // A nearly black painting still means daylight for driving, as the level's ambient
            // says, and city glow keeps night streets readable.
            let mean = hemisphere(256).map(&radiance).sum::<Vec3>() / 256.0;
            let (share, least) = match self.mood {
                Mood::Storm => (0.62, DARKEST_STORM),
                _ => (0.14, DARKEST_NIGHT),
            };
            let want = (share * (light.ambient + 0.3 * light.diffuse).clamp(0.2, 0.9))
                .max(least / lum(soil).max(0.04));
            want / lum(mean).max(1e-3) / Exposure::default().exposure()
        };
        info!(
            "Ground light: albedo {:.3}, brightness {:.3}, ambient {intensity:.0}",
            lum(soil),
            lum(floor)
        );
        crate::sky::environment_from(radiance, images, 128, intensity, 1.0)
    }

    pub fn material(&self, images: &mut Assets<Image>) -> SkyMaterial {
        let air: Vec<Vec4> = self.air.iter().map(|c| c.extend(1.0)).collect();
        let radius = if self.mood == Mood::Night {
            0.45_f32
        } else {
            0.30
        };
        let none = [Vec4::ZERO];
        let (ranges, rw, rh) = match &self.ranges {
            Some(r) => (r.as_slice(), skyline::WIDTH, skyline::HEIGHT),
            None => (none.as_slice(), 1, 1),
        };
        SkyMaterial {
            params: SkyParams {
                sun_dir: self.sky_sun.extend(radius.to_radians().cos()),
                disc: self.disc.extend(f32::from(self.mood == Mood::Night)),
                fog: self.haze.fog.extend(self.haze.exponent),
                glow: self.haze.glow.extend(BAND),
                extra: Vec4::new(
                    self.stars,
                    self.drift,
                    f32::from(self.ranges.is_some()),
                    0.0,
                ),
            },
            air: images.add(hdr_image(&air, AIR_W, AIR_H)),
            clouds: images.add(hdr_image(&self.clouds, clouds::WIDTH, clouds::HEIGHT)),
            ranges: images.add(hdr_image(ranges, rw, rh)),
        }
    }
}

/// Elevation where the ground haze thins out, in radians.
const BAND: f32 = 0.040;

fn cloud_lookup(panorama: &[Vec4], dir: Vec3) -> Vec4 {
    let u = (dir.z.atan2(dir.x) / TAU).rem_euclid(1.0) * clouds::WIDTH as f32;
    let v = clouds::elevation_row(dir.y.clamp(-1.0, 1.0).asin()) * clouds::HEIGHT as f32;
    let (x, y) = (
        (u as usize).min(clouds::WIDTH - 1),
        (v as usize).min(clouds::HEIGHT - 1),
    );
    panorama[y * clouds::WIDTH + x]
}

/// Bits of a non-negative half float. Tiny values flush to zero.
fn half(v: f32) -> u16 {
    let bits = v.clamp(0.0, 65504.0).to_bits();
    let exponent = (bits >> 23) as i32 - 112;
    if exponent <= 0 {
        0
    } else {
        ((exponent as u32) << 10 | ((bits >> 13) & 0x3ff)) as u16
    }
}

fn hdr_image(texels: &[Vec4], w: usize, h: usize) -> Image {
    let mut data = Vec::with_capacity(texels.len() * 8);
    for t in texels {
        for v in t.to_array() {
            data.extend(half(v).to_le_bytes());
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: w as u32,
            height: h as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba16Float,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct SkyParams {
    sun_dir: Vec4,
    disc: Vec4,
    fog: Vec4,
    glow: Vec4,
    extra: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct SkyMaterial {
    #[uniform(0)]
    params: SkyParams,
    #[texture(1)]
    #[sampler(2)]
    air: Handle<Image>,
    #[texture(3)]
    clouds: Handle<Image>,
    #[texture(4)]
    ranges: Handle<Image>,
}

impl Material for SkyMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("sky.wesl")).with_source("embedded"),
        )
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // Seen from inside, and mirrored in the rear-view camera.
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_vfs::LocalDirProvider;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn moods_follow_the_original_levels() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for (levels, mood) in [
            (
                "m01 m02 m03 m06 m08 m10 m11 m14 a01 a02 t03 t04 t05 t06 t07 t08",
                Mood::Day,
            ),
            ("m12 t11 t16 t17", Mood::LowSun),
            ("m13 t12", Mood::Overcast),
            ("m07 m15 t14", Mood::Storm),
            // t24 and t25 author grey daylight colors but are night levels.
            ("m04 m05 m09 t01 t09 t21 t23 t24 t25", Mood::Night),
        ] {
            for level in levels.split(' ') {
                let bytes = vfs.read_bytes(&format!("{level}.msa")).unwrap();
                let msa = parse_msa(&decode_i82_text(&bytes)).unwrap();
                let painting = Painting::read(&msa.sky.sky_texture, &vfs).unwrap();
                assert_eq!(mood_of(&msa, &painting), mood, "{level}");
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn a_sky_is_finite_and_keeps_the_compass_direction_of_the_sun() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for level in ["m10", "m12", "t14", "m05"] {
            let bytes = vfs.read_bytes(&format!("{level}.msa")).unwrap();
            let msa = parse_msa(&decode_i82_text(&bytes)).unwrap();
            let sky = ArenaSky::new(&msa, &vfs, Vec3::splat(0.25)).unwrap();
            assert!(hemisphere(500).all(|d| {
                let c = sky.radiance(d);
                c.is_finite() && c.min_element() >= 0.0
            }));
            let authored = Vec3::from_array(msa.world.lighting.dir).xz().normalize();
            assert!(
                sky.sun_dir.xz().normalize().dot(authored) > 0.999,
                "{level}"
            );
        }
    }
}
