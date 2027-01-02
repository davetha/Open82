//! Enhanced Graphics v5 ("Photoreal"): opt-in realism layers that work only on the original
//! 1999 textures, `.msa` lighting and weather records. Nothing here ships replacement art, and
//! every option defaults to `false`. See `docs/ENHANCED_GRAPHICS_V5_RESEARCH.md`.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::camera::Exposure;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{DistanceFog, FogFalloff, ParallaxMappingMethod};
use bevy::post_process::effect_stack::{ChromaticAberration, Vignette};
use bevy::prelude::*;
use bevy::render::view::{ColorGrading, ColorGradingGlobal, ColorGradingSection};
use i82_formats::ascii::{MsaLevel, WeatherKind};

use crate::night::Pavement;
use crate::rt_bake::linear_rgb;

/// Opt-in Enhanced Graphics v5 layers. `default()` is all-off (strict Classic 1999).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RealismOptions {
    /// Per-texel roughness/metallic/cavity-AO derived from each original texture and its
    /// authored material code, with normal-variance (Toksvig) roughness mips.
    pub pbr_materials: bool,
    /// Parallax-occlusion depth maps derived from the original ground and wall textures.
    pub parallax_relief: bool,
    /// Metallic flake micro-normals under a smooth clearcoat, masked by the paint TGA alpha.
    pub paint_flake: bool,
    /// Rain arenas darken and gloss ground, props and cars.
    pub wet_surfaces: bool,
    /// Per-channel aerial perspective plus a sun-aligned Mie glow shared by fog and sky.
    pub aerial_haze: bool,
    /// Pooled lights for explosions, muzzle flashes, missiles and fires; HDR lamps and neon.
    pub dynamic_lights: bool,
    /// Filmic color grade, vignette and slight lens fringing.
    pub cinematic_grade: bool,
    /// Desktop: neon, lit windows and street lamps light the night arenas around them.
    pub neon_lights: bool,
    /// Desktop: wet, reflective streets in every night arena, rain or not. Looks only, never grip.
    /// Rainy arenas get them from `neon_lights` alone, so no preset or group turns this on.
    pub wet_streets: bool,
    /// Desktop: temporal anti-aliasing.
    pub temporal_aa: bool,
    /// Desktop: a physically based sky, volumetric clouds and distant ranges, with sunlight,
    /// ambient light, reflections, haze and exposure taken from them.
    pub real_sky: bool,
    /// Desktop: ground at a natural scale, without visible tiles, from the original textures.
    pub fine_ground: bool,
    /// Desktop: grass, dry shrubs and stones. They have no collision.
    pub ground_cover: bool,
    /// Desktop: smooth car bodies, round wheels, separate glass and chrome, built from the
    /// original models at load. Looks only: physics and hits keep the original meshes.
    pub detailed_cars: bool,
    /// Desktop: windows, sills and ledges with real depth on original building fronts.
    pub detailed_buildings: bool,
    /// Desktop: one smooth skinned body per pedestrian instead of separate boxes.
    pub detailed_peds: bool,
}

impl RealismOptions {
    /// Flags in bridge bit order (bit 0 first). `web/app.js` `GFX_V5` mirrors this order.
    fn flags(&mut self) -> [&mut bool; 16] {
        [
            &mut self.pbr_materials,
            &mut self.parallax_relief,
            &mut self.paint_flake,
            &mut self.wet_surfaces,
            &mut self.aerial_haze,
            &mut self.dynamic_lights,
            &mut self.cinematic_grade,
            &mut self.neon_lights,
            &mut self.wet_streets,
            &mut self.temporal_aa,
            &mut self.real_sky,
            &mut self.fine_ground,
            &mut self.ground_cover,
            &mut self.detailed_cars,
            &mut self.detailed_buildings,
            &mut self.detailed_peds,
        ]
    }

    /// Bridge bit of each entry in [`Self::flags`]. The generated models start at bit 20.
    const BITS: [u32; 16] = [
        1,
        1 << 1,
        1 << 2,
        1 << 3,
        1 << 4,
        1 << 5,
        1 << 6,
        1 << 7,
        1 << 8,
        1 << 9,
        1 << 10,
        1 << 11,
        1 << 12,
        1 << 20,
        1 << 21,
        1 << 22,
    ];

    /// The Photoreal set. It runs everywhere, browser included.
    const ALL: u32 = 0x7f;
    /// Layers that need the desktop build. No preset includes them.
    pub const DESKTOP_ONLY: u32 = 0x1f80 | Self::MODELS;
    /// The `models` group: detailed cars, buildings and pedestrians.
    pub const MODELS: u32 = 0x70_0000;
    /// The `night` group: neon lighting on dry roads, plus temporal anti-aliasing.
    const NIGHT: u32 = 0x280;
    const TEMPORAL_AA: u32 = 0x200;
    /// The `world` group: sky, ground and ground cover, plus temporal anti-aliasing.
    const WORLD: u32 = 0x1e00;
    /// Command-line names in bridge bit order.
    pub const NAMES: [&'static str; 16] = [
        "pbr",
        "parallax",
        "flake",
        "wet",
        "haze",
        "lights",
        "grade",
        "neon",
        "wetstreets",
        "taa",
        "sky",
        "ground",
        "cover",
        "cars",
        "buildings",
        "peds",
    ];

    pub fn from_bits(bits: u32) -> Self {
        let mut out = Self::default();
        for (flag, bit) in out.flags().into_iter().zip(Self::BITS) {
            *flag = bits & bit != 0;
        }
        out
    }

    pub fn bits(mut self) -> u32 {
        self.flags()
            .into_iter()
            .zip(Self::BITS)
            .fold(0, |bits, (flag, bit)| if *flag { bits | bit } else { bits })
    }

    /// Every preset layer. All of them run on both WebGL2 and native.
    pub fn photoreal() -> Self {
        Self::from_bits(Self::ALL)
    }

    /// The layers that also run in the browser.
    pub fn portable(self) -> Self {
        Self::from_bits(self.bits() & Self::ALL)
    }

    /// Parse a comma-separated list of [`Self::NAMES`], `all` (Photoreal), `night`, `world` or
    /// `models`.
    pub fn parse_list(list: &str) -> Result<Self, String> {
        let mut bits = 0;
        for name in list.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if name.eq_ignore_ascii_case("all") {
                bits |= Self::ALL;
            } else if name.eq_ignore_ascii_case("night") {
                bits |= Self::NIGHT;
            } else if name.eq_ignore_ascii_case("world") {
                bits |= Self::WORLD;
            } else if name.eq_ignore_ascii_case("models") {
                bits |= Self::MODELS;
            } else if let Some(i) = Self::NAMES
                .iter()
                .position(|n| n.eq_ignore_ascii_case(name))
            {
                bits |= Self::BITS[i];
            } else {
                return Err(format!(
                    "unknown layer '{name}' (expected all, night, world, models, {})",
                    Self::NAMES.join(", ")
                ));
            }
        }
        Ok(Self::from_bits(bits))
    }

    /// True when switching to `next` changes load-time textures, meshes or materials. The
    /// camera-only color grade and temporal anti-aliasing apply live.
    pub fn needs_reload(self, next: Self) -> bool {
        let baked = |o: Self| o.bits() & !(0x40 | Self::TEMPORAL_AA);
        baked(self) != baked(next)
    }

    /// Draw distance as a multiple of the fog end. Exponential haze needs some room to close.
    pub(crate) fn reach(self) -> f32 {
        if self.aerial_haze || self.real_sky {
            1.45
        } else {
            1.05
        }
    }

    pub(crate) fn wants_surface_maps(self, wetness: f32) -> bool {
        self.pbr_materials || self.parallax_relief || (self.wet_surfaces && wetness > 0.0)
    }
}

/// Surface water in `[0, 1]` for an arena's authored `.msa` weather.
pub fn weather_wetness(weather: WeatherKind) -> f32 {
    match weather {
        WeatherKind::Raining | WeatherKind::Thunderstorm => 1.0,
        WeatherKind::Snowing => 0.3,
        _ => 0.0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceClass {
    Asphalt,
    Concrete,
    Masonry,
    Polished,
    Wood,
    Metal,
    Earth,
    Sand,
    Rock,
    Grass,
    Snow,
    Ice,
    /// Vegas tower fronts: matte wall with smooth window panes.
    Facade,
    Generic,
}

impl SurfaceClass {
    /// Retail `terr_sq.def` surface IDs occupy bytes 1..3 of MRM texture names. Road splines
    /// use a separate second-letter code.
    pub fn from_ground(name: &str, road: bool) -> Self {
        let upper = file_stem(name).to_ascii_uppercase();
        let bytes = upper.as_bytes();
        if road {
            return match bytes.get(1) {
                Some(b'D' | b'T') => Self::Earth,
                Some(b'G') => Self::Sand,
                _ => Self::Asphalt,
            };
        }
        match bytes.get(1..3).unwrap_or_default() {
            b"AS" | b"AC" | b"VZ" => Self::Asphalt,
            b"C_" => Self::Concrete,
            b"MR" | b"HW" => Self::Polished,
            b"A_" | b"14" => Self::Metal,
            b"GY" | b"KY" | b"SH" | b"YD" | b"YL" => Self::Sand,
            b"FT" | b"ST" | b"MY" => Self::Rock,
            b"FG" | b"FW" | b"RF" | b"GR" | b"GW" | b"GB" => Self::Grass,
            b"SB" | b"SF" | b"SM" | b"SN" | b"SR" | b"SS" | b"SW" => Self::Snow,
            b"SL" => Self::Ice,
            _ => Self::Earth,
        }
    }

    /// Retail prop textures are named `<set>_<material><detail><n>`: `a_wdblu1` is wood,
    /// `a_stafz1` steel, `la_brwl1` a brick wall, `lu_cc10` concrete.
    pub fn from_prop(name: &str) -> Self {
        let stem = file_stem(name).to_ascii_lowercase();
        if ["brk", "brck", "brwl", "blk", "ccbk", "msn"]
            .iter()
            .any(|s| stem.contains(s))
        {
            return Self::Masonry;
        }
        if ["pipe", "tnk", "drum", "crrg", "stl"]
            .iter()
            .any(|s| stem.contains(s))
        {
            return Self::Metal;
        }
        let code = stem.split_once('_').map_or("", |(_, rest)| rest);
        match code.as_bytes().get(..2).unwrap_or_default() {
            b"br" | b"ms" | b"ti" => Self::Masonry,
            b"cc" | b"cm" | b"wa" | b"tn" => Self::Concrete,
            b"wd" | b"wo" => Self::Wood,
            b"st" | b"mg" | b"pi" | b"ve" => Self::Metal,
            b"rk" => Self::Rock,
            b"mr" => Self::Polished,
            b"lf" | b"cf" => Self::Facade,
            _ => Self::Generic,
        }
    }

    pub fn profile(self) -> SurfaceProfile {
        let p = |roughness, metallic, reflectance, cavity, depth_uv, film| SurfaceProfile {
            roughness,
            metallic,
            reflectance,
            cavity,
            depth_uv,
            film,
        };
        // depth_uv is a fraction of the texture. Ground quads are 16 m, so 0.005 is 8 cm.
        // Keeping it physically small keeps far-field parallax below one pixel.
        match self {
            Self::Asphalt => p(0.80, 0.0, 0.32, 0.55, 0.0016, 0.80),
            Self::Concrete => p(0.76, 0.0, 0.34, 0.60, 0.0040, 0.60),
            Self::Masonry => p(0.84, 0.0, 0.30, 0.90, 0.0120, 0.35),
            Self::Polished => p(0.34, 0.0, 0.50, 0.30, 0.0, 0.85),
            Self::Wood => p(0.72, 0.0, 0.32, 0.70, 0.0060, 0.30),
            Self::Metal => p(0.50, 0.38, 0.50, 0.55, 0.0040, 0.60),
            Self::Earth => p(0.90, 0.0, 0.22, 0.80, 0.0050, 0.15),
            Self::Sand => p(0.86, 0.0, 0.25, 0.65, 0.0040, 0.12),
            Self::Rock => p(0.80, 0.0, 0.32, 0.90, 0.0070, 0.35),
            Self::Grass => p(0.88, 0.0, 0.24, 0.75, 0.0050, 0.20),
            Self::Snow => p(0.78, 0.0, 0.28, 0.45, 0.0040, 0.0),
            Self::Ice => p(0.16, 0.0, 0.50, 0.20, 0.0, 0.40),
            Self::Facade => p(0.66, 0.0, 0.45, 0.50, 0.0, 0.45),
            Self::Generic => p(0.72, 0.0, 0.38, 0.60, 0.0, 0.35),
        }
    }

    /// Bright and dark detail both read as real bumps on loose or natural ground. On paved,
    /// painted and built surfaces only the dark (or minority-tone) cracks and joints recess, so
    /// lane stripes and lettering stay flush.
    fn recess_only(self) -> bool {
        !matches!(
            self,
            Self::Earth | Self::Sand | Self::Rock | Self::Grass | Self::Snow
        )
    }
}

fn file_stem(name: &str) -> &str {
    let file = name.trim().rsplit(['/', '\\']).next().unwrap_or(name);
    file.split('.').next().unwrap_or(file)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceProfile {
    pub roughness: f32,
    pub metallic: f32,
    pub reflectance: f32,
    /// Cavity occlusion strength.
    pub cavity: f32,
    /// Parallax depth as a fraction of the texture (0 = flat).
    pub depth_uv: f32,
    /// How much standing water film the surface holds when fully wet.
    pub film: f32,
}

/// Wet-surface response after Lagarde, "Water drop 3b" (2013): porous dielectrics darken because
/// water traps light inside the pores, and the film smooths the surface. Returns
/// `(albedo_scale, roughness)`.
pub fn wet_response(roughness: f32, metallic: f32, wetness: f32) -> (f32, f32) {
    let wetness = wetness.clamp(0.0, 1.0);
    let porosity = ((roughness - 0.5) / 0.4).clamp(0.0, 1.0) * (1.0 - metallic.clamp(0.0, 1.0));
    // The retail art already bakes in shading, so stop well short of the paper's 0.2 floor.
    let albedo = 1.0 - wetness * porosity * 0.40;
    // Loose ground soaks the water up, so it darkens more than it shines.
    let wet = (roughness * (0.62 + 0.14 * porosity)).max(0.08);
    (albedo, roughness + (wet - roughness) * wetness)
}

/// Texel-space surface data. `orm` is glTF-ordered RGBA8 (occlusion, roughness, metallic) and
/// `depth` is R8 with 0 at the surface and 255 at the deepest cavity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceTexels {
    pub width: usize,
    pub height: usize,
    pub orm: Vec<u8>,
    pub depth: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct SurfaceTiling {
    pub repeat_u: bool,
    pub repeat_v: bool,
    /// Taper relief to zero at every border. MRM quads rotate and mirror their tiles, so rays
    /// must never march out of one tile into another.
    pub pin_all_edges: bool,
}

fn wrap(i: isize, n: usize, repeat: bool) -> usize {
    if repeat {
        i.rem_euclid(n as isize) as usize
    } else {
        i.clamp(0, n as isize - 1) as usize
    }
}

/// Separable box blur in O(texels), honoring each axis' wrap mode.
fn box_blur(src: &[f32], w: usize, h: usize, r: usize, tiling: SurfaceTiling) -> Vec<f32> {
    let r = r as isize;
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut rows = vec![0.0; src.len()];
    for (line, out) in src.chunks_exact(w).zip(rows.chunks_exact_mut(w)) {
        let at = |x: isize| line[wrap(x, w, tiling.repeat_u)];
        let mut sum: f32 = (-r..=r).map(at).sum();
        for (x, o) in out.iter_mut().enumerate() {
            *o = sum * norm;
            sum += at(x as isize + r + 1) - at(x as isize - r);
        }
    }
    let row = |y: isize| {
        let y = wrap(y, h, tiling.repeat_v) * w;
        &rows[y..y + w]
    };
    let mut sums = vec![0.0; w];
    for y in -r..=r {
        for (s, v) in sums.iter_mut().zip(row(y)) {
            *s += v;
        }
    }
    let mut out = vec![0.0; src.len()];
    for (y, line) in out.chunks_exact_mut(w).enumerate() {
        let (add, sub) = (row(y as isize + r + 1), row(y as isize - r));
        for x in 0..w {
            line[x] = sums[x] * norm;
            sums[x] += add[x] - sub[x];
        }
    }
    out
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Derive height, cavity occlusion, roughness and metalness from one original texture.
pub fn synthesize_surface(
    width: u32,
    height: u32,
    rgba: &[u8],
    class: SurfaceClass,
    tiling: SurfaceTiling,
    wetness: f32,
) -> Option<SurfaceTexels> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h)?.checked_mul(4)? != rgba.len() {
        return None;
    }
    let pixels = rgba.as_chunks::<4>().0;
    let lum: Vec<f32> = pixels
        .iter()
        .map(|&[r, g, b, _]| (0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32) / 255.0)
        .collect();
    let size = w.min(h);
    // Remove broad baked shading and paint colors, leaving brick/crack/pebble-scale structure.
    let broad = box_blur(&lum, w, h, (size / 14).max(2), tiling);
    let fine = box_blur(&lum, w, h, (size / 128).max(1), tiling);
    let mut band: Vec<f32> = fine.iter().zip(&broad).map(|(f, b)| f - b).collect();
    let n = band.len() as f32;
    let sigma = (band.iter().map(|b| b * b).sum::<f32>() / n).sqrt();
    // The floor keeps nearly flat textures flat instead of amplifying 8-bit noise.
    let scale = 1.0 / (2.2 * sigma.max(0.025));
    let recess = class.recess_only();
    // Mortar is the minority tone whether it is lighter or darker than the brick.
    let flip = class == SurfaceClass::Masonry && band.iter().map(|b| b * b * b).sum::<f32>() > 0.0;
    for b in &mut band {
        let z = (*b * if flip { -scale } else { scale }).clamp(-1.0, 1.0);
        *b = if recess {
            1.0 + z.min(0.0)
        } else {
            0.5 + 0.5 * z
        };
    }
    let relief = band;
    let surrounding = box_blur(&relief, w, h, (size / 40).max(2), tiling);

    let profile = class.profile();
    let border = (size as f32 * 0.04).max(1.0);
    let edge = |i: usize, len: usize| ((i.min(len - 1 - i)) as f32 / border).min(1.0);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut orm = vec![255; rgba.len()];
    let mut depth = vec![0; w * h];
    let texels = orm.as_chunks_mut::<4>().0;
    for y in 0..h {
        let pin_v = if tiling.pin_all_edges || !tiling.repeat_v {
            edge(y, h)
        } else {
            1.0
        };
        for x in 0..w {
            let i = y * w + x;
            let [r, g, b, a] = pixels[i].map(|c| c as f32 / 255.0);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let sat = if max > 1e-4 { (max - min) / max } else { 0.0 };
            let height = relief[i];
            let cavity = (surrounding[i] - height).clamp(0.0, 1.0);
            let grit = (lum[i] - fine[i]).abs();

            let mut rough = profile.roughness + 0.30 * cavity + 0.6 * grit;
            let mut metal = profile.metallic;
            match class {
                // Worn paint stripes and polished tire tracks are smoother than aggregate.
                SurfaceClass::Asphalt | SurfaceClass::Concrete => {
                    rough -= 0.16 * smoothstep(0.55, 0.8, lum[i]) * (1.0 - sat);
                }
                // Rust is a matte warm oxide. Bare edges are brighter and more metallic.
                SurfaceClass::Metal => {
                    let warm = if r > g && g >= b { sat } else { 0.0 };
                    let rust = smoothstep(0.22, 0.5, warm);
                    let worn = smoothstep(0.55, 0.85, lum[i]) * (1.0 - rust);
                    rough += rust * (0.90 - rough) - 0.14 * worn;
                    metal = (metal + 0.25 * worn) * (1.0 - 0.9 * rust);
                }
                // Window panes are the dark, featureless texels of a tower front.
                SurfaceClass::Facade => {
                    let pane = smoothstep(0.38, 0.2, lum[i]) * smoothstep(0.10, 0.03, grit);
                    rough += (0.18 - rough) * pane;
                }
                _ => {}
            }
            rough = rough.clamp(0.08, 0.98);
            if wetness > 0.0 {
                // Water runs off the high points and collects in the cavities.
                let local = wetness * (0.65 + 0.35 * (1.0 - height)).clamp(0.0, 1.0);
                rough = wet_response(rough, metal, local).1;
            }
            let ao = 1.0 - profile.cavity * (1.6 * cavity).min(1.0);
            texels[i] = [byte(ao), byte(rough), byte(metal), 255];

            let pin_u = if tiling.pin_all_edges || !tiling.repeat_u {
                edge(x, w)
            } else {
                1.0
            };
            let solid = if a > 0.99 { 1.0 } else { 0.0 };
            depth[i] = byte((1.0 - height) * pin_u * pin_v * solid);
        }
    }
    Some(SurfaceTexels {
        width: w,
        height: h,
        orm,
        depth,
    })
}

/// Halve both axes with a box filter, for the browser's texture budget.
pub(crate) fn halve_rgba(w: usize, h: usize, rgba: &[u8]) -> (usize, usize, Vec<u8>) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let src = rgba.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(nw * nh * 4);
    for y in 0..nh {
        for x in 0..nw {
            let (x0, y0) = (x * 2, y * 2);
            let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
            let taps = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| src[y * w + x]);
            for ch in 0..4 {
                out.push((taps.iter().map(|p| p[ch] as u32).sum::<u32>().div_ceil(4)) as u8);
            }
        }
    }
    (nw, nh, out)
}

/// Toksvig (2005): the shortening of an averaged normal is the slope variance a mip hides.
/// Folding it into roughness stops distant bumps from collapsing into mirror sparkle.
pub fn toksvig_roughness(roughness: f32, mean_normal_length: f32) -> f32 {
    let len = mean_normal_length.clamp(0.05, 1.0);
    let alpha2 = roughness.clamp(0.045, 1.0).powi(4);
    let power = (2.0 / alpha2 - 2.0).max(0.0);
    let widened = power * len / (len + power * (1.0 - len));
    (2.0 / (widened + 2.0)).sqrt().sqrt().clamp(roughness, 1.0)
}

/// Append a tightly packed mip chain to a level-zero ORM buffer. Returns the level count.
/// `normals` is the matching level-zero normal map when one exists.
pub fn append_orm_mips(w: usize, h: usize, orm: &mut Vec<u8>, normals: Option<&[u8]>) -> u32 {
    let levels = w.max(h).ilog2() + 1;
    let mut plain: Vec<Vec3> = orm
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32))
        .collect();
    let mut bumps: Option<Vec<Vec3>> = normals.filter(|n| n.len() == w * h * 4).map(|n| {
        n.as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                (Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) - Vec3::splat(127.5))
                    .normalize_or(Vec3::Z)
            })
            .collect()
    });
    let halve = |src: &[Vec3], w: usize, h: usize| -> Vec<Vec3> {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut out = Vec::with_capacity(nw * nh);
        for y in 0..nh {
            let (y0, y1) = (y * 2, (y * 2 + 1).min(h - 1));
            for x in 0..nw {
                let (x0, x1) = (x * 2, (x * 2 + 1).min(w - 1));
                out.push(
                    (src[y0 * w + x0] + src[y0 * w + x1] + src[y1 * w + x0] + src[y1 * w + x1])
                        * 0.25,
                );
            }
        }
        out
    };
    let (mut lw, mut lh) = (w, h);
    for _ in 1..levels {
        plain = halve(&plain, lw, lh);
        if let Some(b) = &mut bumps {
            *b = halve(b, lw, lh);
        }
        (lw, lh) = ((lw / 2).max(1), (lh / 2).max(1));
        for (i, p) in plain.iter().enumerate() {
            let rough = match &bumps {
                Some(b) => toksvig_roughness(p.y / 255.0, b[i].length()) * 255.0,
                None => p.y,
            };
            orm.extend([p.x, rough, p.z].map(|v| (v + 0.5) as u8));
            orm.push(255);
        }
    }
    levels
}

/// Tilt painted-panel normals by a per-texel random flake. Bevy shades clearcoat with the
/// geometric normal, so the coat stays glassy over the sparkling base, like real metallic paint.
/// `shine` is the retail paint alpha: 0 is rubber or trim and values above 0.72 are chrome.
pub fn add_paint_flakes(
    w: usize,
    h: usize,
    normals: &mut [u8],
    paint: &[u8],
    shine: Option<(usize, usize, &[u8])>,
) {
    let texels = paint.as_chunks::<4>().0;
    for (i, px) in normals
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
        .take(w * h)
    {
        let amount = match shine {
            Some((sw, sh, mask)) if sw > 0 && sh > 0 => {
                let (x, y) = (i % w * sw / w, i / w * sh / h);
                let s = mask.get(y * sw + x).copied().unwrap_or(0) as f32 / 255.0;
                smoothstep(0.06, 0.22, s) * (1.0 - smoothstep(0.55, 0.72, s))
            }
            _ => 0.6,
        };
        // The 1999 paint sheets include windows and grilles as dark neutral texels.
        let [r, g, b] = texels.get(i).map_or([0.0; 3], |p| {
            [p[0], p[1], p[2]].map(|c| f32::from(c) / 255.0)
        });
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let amount = amount * smoothstep(0.42, 0.62, max).max(smoothstep(0.10, 0.22, max - min));
        if amount <= 0.0 {
            continue;
        }
        let mut v = (i as u32).wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
        v = (v ^ (v >> 15)).wrapping_mul(0x2c1b_3c6d);
        v = (v ^ (v >> 12)).wrapping_mul(0x297a_2d39);
        v ^= v >> 15;
        // Roughly a third of the texels hold a visible flake.
        if v & 0xff > 88 {
            continue;
        }
        let angle = ((v >> 8) & 0xfff) as f32 / 4096.0 * TAU;
        let tilt = 0.20 * amount * (((v >> 20) & 0xff) as f32 / 255.0).sqrt();
        let n = (Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) - Vec3::splat(127.5)) / 127.5;
        let n = (n + Vec3::new(angle.cos(), angle.sin(), 0.0) * tilt).normalize_or(Vec3::Z) * 127.5
            + Vec3::splat(127.5);
        *px = [n.x as u8, n.y as u8, n.z as u8, 255];
    }
}

/// GPU handles for one surface plus the constants needed to finish its material.
#[derive(Debug, Clone)]
pub struct SurfaceMaps {
    /// Absent when only parallax is enabled, so relief never changes the authored gloss.
    pub orm: Option<Handle<Image>>,
    pub depth: Option<Handle<Image>>,
    pub profile: SurfaceProfile,
    pub wetness: f32,
    /// Set on pavement whose night finish is already in `orm`.
    pub pavement: Option<Pavement>,
}

impl SurfaceMaps {
    /// Returns whether the mesh needs [`flip_tangent_handedness`].
    pub fn apply(&self, mat: &mut StandardMaterial) -> bool {
        if self.orm.is_some() {
            mat.metallic_roughness_texture = self.orm.clone();
            mat.occlusion_texture = self.orm.clone();
            mat.perceptual_roughness = 1.0;
            mat.metallic = 1.0;
            mat.reflectance = self.profile.reflectance;
        }
        if let Some(pavement) = self.pavement {
            pavement.apply(mat);
        } else if self.wetness > 0.0 {
            let p = self.profile;
            let (albedo, _) = wet_response(p.roughness, p.metallic, self.wetness);
            let c = mat.base_color.to_linear();
            mat.base_color =
                LinearRgba::new(c.red * albedo, c.green * albedo, c.blue * albedo, c.alpha).into();
            // The water film is its own smooth dielectric layer over the rough ground.
            mat.clearcoat = mat.clearcoat.max(p.film * self.wetness);
            // Smooth only where it can stand: on soil and rough rock it breaks up.
            let broken = ((p.roughness - 0.5) / 0.4).clamp(0.0, 1.0);
            mat.clearcoat_perceptual_roughness = 0.16 + 0.44 * broken * broken;
        }
        let Some(depth) = &self.depth else {
            return false;
        };
        mat.depth_map = Some(depth.clone());
        mat.parallax_depth_scale = self.profile.depth_uv;
        mat.parallax_mapping_method = ParallaxMappingMethod::Occlusion;
        mat.max_parallax_layer_count = if cfg!(target_arch = "wasm32") {
            8.0
        } else {
            20.0
        };
        mat.flip_normal_map_y = true;
        true
    }
}

/// Our tangent frames point the bitangent along +V, but Bevy's parallax shader assumes the glTF
/// convention (-V). Meshes with a depth map negate the handedness, and `flip_normal_map_y` on
/// the material cancels that for the normal map.
pub fn flip_tangent_handedness(mesh: &mut Mesh) {
    if let Some(VertexAttributeValues::Float32x4(tangents)) =
        mesh.attribute_mut(Mesh::ATTRIBUTE_TANGENT)
    {
        for t in tangents {
            t[3] = -t[3];
        }
    }
}

/// Shared description of an arena's air, so fogged geometry and the sky haze shell agree.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct AerialHaze {
    pub fog: Vec3,
    pub sun_dir: Vec3,
    /// Linear radiance added when looking straight at the sun.
    pub glow: Vec3,
    /// Mie lobe width. A low sun gives a tighter, stronger aureole.
    pub exponent: f32,
    /// Opacity of the haze band at eye level.
    pub band: f32,
    /// `glow` divided by the sun's exposed radiance, which the fog shader multiplies back in.
    pub fog_sun: Vec3,
    /// False for black night and storm fog, which keeps the authored 1999 linear ramp.
    pub daylit: bool,
    /// Matched to the realistic sky: clear up close and solid just before geometry is culled.
    pub physical: bool,
}

/// Optical depth at the authored fog end: 9% of an object's light survives.
const HAZE_DENSITY: f32 = 2.4;
/// Square root of the optical depth at the authored fog end under the realistic sky, which leaves
/// about 24% of an object's light there.
const CLEAR_AIR: f32 = 1.20;
/// Tunnel fog is black and scatters nothing back, so it must stay thin.
const TUNNEL_DENSITY: f32 = 0.8;
/// Blue scatters out of the beam faster than red.
const HAZE_SPECTRUM: Vec3 = Vec3::new(0.86, 1.0, 1.2);

impl AerialHaze {
    /// `sun_illuminance` is the lux of the scene's directional light.
    pub fn new(msa: &MsaLevel, color: Color, sun_illuminance: f32) -> Self {
        let light = &msa.world.lighting;
        let fog = color.to_linear();
        let fog = Vec3::new(fog.red, fog.green, fog.blue);
        let sun_dir = Vec3::from_array(light.dir).normalize_or(Vec3::new(0.41, 0.82, 0.41));
        let day = Self::daylight(color);
        let warm = Vec3::new(1.0, 0.86, 0.66);
        let low_sun = 1.0 - smoothstep(0.15, 0.85, sun_dir.y);
        let sun = linear_rgb(light.color_rgb);
        let glow = sun * warm * (day * light.diffuse.clamp(0.0, 1.0) * (0.35 + 0.35 * low_sun));
        let lit = sun * (sun_illuminance.max(1.0) * Exposure::default().exposure());
        Self {
            fog,
            sun_dir,
            glow,
            fog_sun: glow / lit.max(Vec3::splat(1e-4)),
            exponent: 3.0 + 9.0 * low_sun,
            band: 0.25 + 0.5 * day,
            daylit: Self::is_daylit(color),
            physical: false,
        }
    }

    /// Night and storm arenas have near-black fog. Their air must stay dark.
    fn daylight(fog: Color) -> f32 {
        smoothstep(0.015, 0.16, fog.to_linear().luminance())
    }

    pub(crate) fn is_daylit(fog: Color) -> bool {
        Self::daylight(fog) > 0.25
    }

    fn lobe(&self, dir: Vec3) -> f32 {
        dir.dot(self.sun_dir).max(0.0).powf(self.exponent)
    }

    /// Per-channel exponential falloff replacing the 1999 linear ramp.
    pub fn falloff(end: f32, density: f32) -> FogFalloff {
        let k = HAZE_SPECTRUM * (density / end.max(50.0));
        FogFalloff::Atmospheric {
            extinction: k,
            inscattering: k,
        }
    }

    /// Convert a 1999 linear fog. `underground` in `[0, 1]` removes the sun glow in tunnels.
    pub fn apply_to_fog(&self, fog: &mut DistanceFog, underground: f32) {
        let underground = underground.clamp(0.0, 1.0);
        if self.physical
            && let FogFalloff::Linear { end, .. } = fog.falloff
        {
            let density = CLEAR_AIR + (TUNNEL_DENSITY - CLEAR_AIR) * underground;
            fog.falloff = FogFalloff::ExponentialSquared {
                density: density / end.max(50.0),
            };
            // Our own haze has to hide the end of the ground, whatever the level's strength.
            fog.color.set_alpha(1.0);
        } else if self.daylit
            && let FogFalloff::Linear { end, .. } = fog.falloff
        {
            let density = HAZE_DENSITY + (TUNNEL_DENSITY - HAZE_DENSITY) * underground;
            fog.falloff = Self::falloff(end, density);
            fog.color.set_alpha(1.0);
        }
        let c = self.fog_sun * (1.0 - underground);
        fog.directional_light_color = LinearRgba::new(c.x, c.y, c.z, 1.0).into();
        fog.directional_light_exponent = self.exponent;
    }

    /// Premultiplied `(radiance, coverage)` of the sky shell in one direction.
    pub fn shell(&self, dir: Vec3) -> [f32; 4] {
        let elevation = dir.y.clamp(-1.0, 1.0).asin();
        let band = self.band * (-(elevation.max(0.0) / 0.055)).exp();
        // Above the haze layer the aureole thins out but never vanishes around the sun.
        let air = 0.35 + 0.65 * (-(elevation.max(0.0) / 0.45)).exp();
        let rgb = self.fog * band + self.glow * (self.lobe(dir) * air);
        [rgb.x, rgb.y, rgb.z, band]
    }

    /// Camera-centered inward shell. Rings bunch up near the horizon where haze changes fastest.
    pub fn shell_mesh(&self, radius: f32) -> Mesh {
        const DEGREES: [f32; 18] = [
            -20.0, -8.0, -3.0, -1.0, 0.0, 0.75, 1.5, 2.5, 4.0, 6.0, 9.0, 13.0, 19.0, 28.0, 40.0,
            54.0, 70.0, 90.0,
        ];
        const SECTORS: usize = 72;
        let count = DEGREES.len() * (SECTORS + 1);
        let mut positions = Vec::with_capacity(count);
        let mut colors = Vec::with_capacity(count);
        for deg in DEGREES {
            let (sin, cos) = (deg / 90.0 * FRAC_PI_2).sin_cos();
            for s in 0..=SECTORS {
                let (sz, sx) = (s as f32 / SECTORS as f32 * TAU).sin_cos();
                let dir = Vec3::new(sx * cos, sin, sz * cos);
                positions.push((dir * radius).to_array());
                colors.push(self.shell(dir));
            }
        }
        let stride = SECTORS as u32 + 1;
        let mut indices = Vec::with_capacity((DEGREES.len() - 1) * SECTORS * 6);
        for r in 0..DEGREES.len() as u32 - 1 {
            for s in 0..SECTORS as u32 {
                let a = r * stride + s;
                let b = a + stride;
                indices.extend([a, a + 1, b, a + 1, b + 1, b]);
            }
        }
        let normals = vec![[0.0, 1.0, 0.0]; count];
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
    }
}

/// Equivalent `(start, end)` for shaders that only know the 1999 linear ramp.
pub fn linear_fog_range(falloff: &FogFalloff) -> Option<(f32, f32)> {
    match falloff {
        FogFalloff::Linear { start, end } => Some((*start, *end)),
        FogFalloff::Atmospheric { extinction, .. } if extinction.y > 0.0 => {
            let end = HAZE_DENSITY / extinction.y;
            Some((end * 0.12, end))
        }
        FogFalloff::ExponentialSquared { density } if *density > 0.0 => {
            let end = CLEAR_AIR / density;
            Some((end * 0.25, end))
        }
        _ => None,
    }
}

/// Post stack for `cinematic_grade`. All three run on WebGL2 (16-byte aligned uniforms).
pub fn cinematic_components() -> (ColorGrading, Vignette, ChromaticAberration) {
    // Bevy switches sections at hard luminance thresholds, which posterizes smooth ground.
    // One shared section keeps the curve continuous.
    let curve = ColorGradingSection {
        saturation: 1.02,
        // Not `contrast`: that takes 0.015 off everything and left shaded ground at night black.
        gain: 1.03,
        ..default()
    };
    (
        ColorGrading {
            global: ColorGradingGlobal {
                exposure: 0.14,
                post_saturation: 1.04,
                ..default()
            },
            shadows: curve,
            midtones: curve,
            highlights: curve,
        },
        Vignette {
            intensity: 0.22,
            radius: 1.0,
            smoothness: 1.6,
            ..default()
        },
        ChromaticAberration {
            intensity: 0.0035,
            max_samples: 6,
            ..default()
        },
    )
}

/// One candidate for the pooled dynamic lights. `color` is linear, `intensity` is in lumens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DynamicLightSource {
    pub position: Vec3,
    pub color: Vec3,
    pub intensity: f32,
    pub range: f32,
}

/// Pool size. The browser keeps this small because every light costs fragment time in WebGL2's
/// uniform-buffer clusters.
pub const DYNAMIC_LIGHT_SLOTS: usize = if cfg!(target_arch = "wasm32") { 6 } else { 16 };

/// Keep the sources that matter most to the camera, strongest first. Sources within 2.5 m of a
/// stronger one are dropped so a single fire strip cannot use up the pool.
pub fn select_dynamic_lights(sources: &mut Vec<DynamicLightSource>, camera: Vec3, slots: usize) {
    let score =
        |s: &DynamicLightSource| s.intensity / (s.position.distance_squared(camera) + 100.0);
    sources.retain(|s| {
        s.position.is_finite() && s.intensity.is_finite() && s.intensity > 1.0 && s.range > 0.0
    });
    sources.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let mut kept: Vec<DynamicLightSource> = Vec::with_capacity(slots);
    for s in sources.drain(..) {
        if kept.len() == slots {
            break;
        }
        if kept
            .iter()
            .all(|k| k.position.distance_squared(s.position) > 2.5 * 2.5)
        {
            kept.push(s);
        }
    }
    *sources = kept;
}

/// Deterministic fire flicker in `[0.7, 1.0]`.
pub fn fire_flicker(seed: u32, seconds: f32) -> f32 {
    let phase = seed as f32 * 1.618;
    let wave = (seconds * 11.3 + phase).sin() * 0.5
        + (seconds * 23.7 + phase * 2.3).sin() * 0.3
        + (seconds * 5.1 + phase * 0.7).sin() * 0.2;
    0.85 + 0.15 * wave
}

/// Scale an unlit lamp color past 1.0 so bloom responds. Bevy ignores `emissive` on unlit
/// materials, so the original flare quads never exceed display white without this.
pub fn hdr_lamp(color: Color, gain: f32) -> Color {
    let c = color.to_linear();
    LinearRgba::new(c.red * gain, c.green * gain, c.blue * gain, c.alpha).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::I82RenderConfig;
    use crate::texture::{TextureCache, TextureRole};
    use i82_formats::ascii::{decode_i82_text, parse_msa};
    use i82_formats::mrm::MrmTerrain;
    use i82_vfs::{LocalDirProvider, VfsProvider};
    use std::path::Path;

    const TILED: SurfaceTiling = SurfaceTiling {
        repeat_u: true,
        repeat_v: true,
        pin_all_edges: false,
    };
    const CLASSES: [SurfaceClass; 14] = [
        SurfaceClass::Asphalt,
        SurfaceClass::Concrete,
        SurfaceClass::Masonry,
        SurfaceClass::Polished,
        SurfaceClass::Wood,
        SurfaceClass::Metal,
        SurfaceClass::Earth,
        SurfaceClass::Sand,
        SurfaceClass::Rock,
        SurfaceClass::Grass,
        SurfaceClass::Snow,
        SurfaceClass::Ice,
        SurfaceClass::Facade,
        SurfaceClass::Generic,
    ];

    fn retail() -> Option<LocalDirProvider> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        dir.is_dir()
            .then(|| LocalDirProvider::open(&dir).expect("open retail data"))
    }

    fn arena(vfs: &dyn VfsProvider, level: &str) -> MsaLevel {
        parse_msa(&decode_i82_text(
            &vfs.read_bytes(&format!("{level}.msa")).unwrap(),
        ))
        .unwrap()
    }

    /// Light 16x16 bricks separated by dark (or light) two-texel mortar.
    fn bricks(brick: u8, mortar: u8) -> Vec<u8> {
        (0..64 * 64)
            .flat_map(|i| {
                let (x, y) = (i % 64, i / 64);
                let v = if x % 16 < 2 || y % 16 < 2 {
                    mortar
                } else {
                    brick
                };
                [v, v, v, 255]
            })
            .collect()
    }

    #[test]
    fn every_layer_is_off_by_default_and_in_classic() {
        let cfg = I82RenderConfig::default();
        assert_eq!(cfg.realism, RealismOptions::default());
        assert_eq!(cfg.realism.bits(), 0);
        let cache = TextureCache::for_arena(&cfg, WeatherKind::Thunderstorm);
        assert_eq!(cache.wetness, 0.0);
        assert!(!cache.world_filtering());
        assert!(!cache.realism.wants_surface_maps(cache.wetness));
    }

    #[test]
    fn option_bits_round_trip_in_bridge_order() {
        for n in 0..1u32 << 16 {
            // The generated models sit at bits 20 to 22.
            let bits = (n & 0x1fff) | (n >> 13) << 20;
            assert_eq!(RealismOptions::from_bits(bits).bits(), bits);
        }
        // web/app.js GFX_V5 relies on this order.
        let one = |i: u32| RealismOptions::from_bits(1 << i);
        assert!(one(0).pbr_materials && one(1).parallax_relief && one(2).paint_flake);
        assert!(one(3).wet_surfaces && one(4).aerial_haze && one(5).dynamic_lights);
        assert!(one(6).cinematic_grade);
        assert!(one(7).neon_lights && one(8).wet_streets && one(9).temporal_aa);
        let night = RealismOptions::parse_list("night").unwrap();
        // Wet streets on a dry level must always be a deliberate choice.
        assert_eq!(night.bits(), one(7).bits() | one(9).bits());
        assert!(one(10).real_sky && one(11).fine_ground && one(12).ground_cover);
        let world = RealismOptions::parse_list("world").unwrap();
        assert_eq!(world.bits(), 0b1111 << 9);
        assert_eq!(world.portable(), RealismOptions::default());
        assert!((10..13).all(|i| RealismOptions::default().needs_reload(one(i))));
        assert_eq!(night.portable(), RealismOptions::default());
        assert_eq!(one(8).portable(), RealismOptions::default());
        let preset = RealismOptions::photoreal().bits();
        assert_eq!(preset & RealismOptions::DESKTOP_ONLY, 0);
        assert_eq!(RealismOptions::photoreal().bits(), RealismOptions::ALL);
        for (i, name) in RealismOptions::NAMES.iter().enumerate() {
            let bit = if i < 13 { i } else { i + 7 };
            assert_eq!(RealismOptions::parse_list(name).unwrap(), one(bit as u32));
        }
        let models = RealismOptions::parse_list("models").unwrap();
        assert!(one(20).detailed_cars && one(21).detailed_buildings && one(22).detailed_peds);
        assert_eq!(models.bits(), RealismOptions::MODELS);
        assert_eq!(models.portable(), RealismOptions::default());
        assert!(!models.wants_surface_maps(0.0));
        assert_eq!(
            RealismOptions::parse_list("all").unwrap(),
            RealismOptions::photoreal()
        );
        assert!(RealismOptions::parse_list("pbr,nope").is_err());
        // Only the camera grade applies without reloading the arena.
        let classic = RealismOptions::default();
        assert!(!classic.needs_reload(one(6)) && !classic.needs_reload(one(9)));
        assert!(classic.needs_reload(one(7)) && classic.needs_reload(one(8)));
        assert!((0..6).all(|i| classic.needs_reload(one(i))));
    }

    #[test]
    fn retail_codes_map_to_surface_classes() {
        for (name, road, class) in [
            ("tas_as00.bmp", false, SurfaceClass::Asphalt),
            ("LVZ4LNRD.BMP", false, SurfaceClass::Asphalt),
            ("tsw_sw00.bmp", false, SurfaceClass::Snow),
            ("tkyddy00.bmp", false, SurfaceClass::Sand),
            ("tfg_fg00.bmp", false, SurfaceClass::Grass),
            ("", false, SurfaceClass::Earth),
            ("ra42_a42.bmp", true, SurfaceClass::Asphalt),
            ("rd22_d22.bmp", true, SurfaceClass::Earth),
        ] {
            assert_eq!(SurfaceClass::from_ground(name, road), class, "{name}");
        }
        for (name, class) in [
            ("a_wdblu1.bmp", SurfaceClass::Wood),
            ("a_stafz1.bmp", SurfaceClass::Metal),
            ("la_brwl1.bmp", SurfaceClass::Masonry),
            ("lu_cc10.bmp", SurfaceClass::Concrete),
            ("mystery.bmp", SurfaceClass::Generic),
            ("\u{e9}_\u{e9}", SurfaceClass::Generic),
        ] {
            assert_eq!(SurfaceClass::from_prop(name), class, "{name}");
        }
    }

    #[test]
    fn mortar_recesses_whether_darker_or_lighter_than_the_brick() {
        for (brick, mortar) in [(180, 60), (70, 200)] {
            let s = synthesize_surface(
                64,
                64,
                &bricks(brick, mortar),
                SurfaceClass::Masonry,
                TILED,
                0.0,
            )
            .unwrap();
            let (joint, face) = (s.depth[8 * 64], s.depth[8 * 64 + 8]);
            assert!(joint > face.saturating_add(80), "{joint} vs {face}");
            let ao = |i: usize| s.orm[i * 4];
            assert!(ao(8 * 64) < ao(8 * 64 + 8), "joints must be occluded");
        }
    }

    #[test]
    fn painted_stripes_stay_flush_and_flat_art_stays_flat() {
        let mut road = vec![70_u8; 64 * 64 * 4];
        for (i, px) in road.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = if (30..34).contains(&(i % 64)) {
                230
            } else {
                70
            };
            *px = [v, v, v, 255];
        }
        let s = synthesize_surface(64, 64, &road, SurfaceClass::Asphalt, TILED, 0.0).unwrap();
        assert_eq!(s.depth[32 * 64 + 32], 0, "lane paint must not sink or rise");
        assert!(s.orm[(32 * 64 + 32) * 4 + 1] < s.orm[(32 * 64 + 4) * 4 + 1]);

        let flat = vec![128_u8; 32 * 32 * 4];
        let s = synthesize_surface(32, 32, &flat, SurfaceClass::Rock, TILED, 0.0).unwrap();
        assert!(s.depth.iter().all(|d| *d == s.depth[0]));
        assert!(s.orm.as_chunks::<4>().0.iter().all(|p| p[0] == 255));
    }

    #[test]
    fn synthesis_is_deterministic_and_total_on_odd_inputs() {
        let noise: Vec<u8> = (0..37 * 5 * 4_u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        for class in CLASSES {
            for wet in [0.0, 1.0] {
                let a = synthesize_surface(37, 5, &noise, class, TILED, wet).unwrap();
                let b = synthesize_surface(37, 5, &noise, class, TILED, wet).unwrap();
                assert_eq!(a, b);
                assert_eq!((a.orm.len(), a.depth.len()), (37 * 5 * 4, 37 * 5));
            }
            assert!(synthesize_surface(1, 1, &[9; 4], class, TILED, 1.0).is_some());
        }
        assert!(synthesize_surface(0, 4, &[], SurfaceClass::Rock, TILED, 0.0).is_none());
        assert!(synthesize_surface(4, 4, &[0; 5], SurfaceClass::Rock, TILED, 0.0).is_none());
    }

    #[test]
    fn terrain_relief_is_pinned_at_every_tile_border() {
        let tiling = SurfaceTiling {
            pin_all_edges: true,
            ..TILED
        };
        let s = synthesize_surface(64, 64, &bricks(180, 60), SurfaceClass::Masonry, tiling, 0.0)
            .unwrap();
        for i in 0..64 {
            for t in [i, 63 * 64 + i, i * 64, i * 64 + 63] {
                assert_eq!(s.depth[t], 0);
            }
        }
        assert!(s.depth.iter().any(|d| *d > 100));
    }

    #[test]
    fn water_darkens_porous_surfaces_and_always_adds_gloss() {
        for class in CLASSES {
            let p = class.profile();
            assert_eq!(
                wet_response(p.roughness, p.metallic, 0.0),
                (1.0, p.roughness)
            );
            let mut last = (1.0, p.roughness);
            for wet in [0.25, 0.5, 1.0] {
                let now = wet_response(p.roughness, p.metallic, wet);
                assert!(now.0 <= last.0 && now.1 < last.1, "{class:?}");
                assert!((0.5..=1.0).contains(&now.0) && now.1 >= 0.08);
                last = now;
            }
        }
        assert!(wet_response(0.9, 0.0, 1.0).0 < wet_response(0.9, 1.0, 1.0).0);
        assert_eq!(weather_wetness(WeatherKind::Thunderstorm), 1.0);
        assert_eq!(weather_wetness(WeatherKind::None), 0.0);
        assert_eq!(weather_wetness(WeatherKind::Windy), 0.0);
    }

    #[test]
    fn toksvig_mips_gain_roughness_only_where_normals_disagree() {
        assert!((toksvig_roughness(0.4, 1.0) - 0.4).abs() < 1e-4);
        assert!(toksvig_roughness(0.4, 0.9) > 0.45);
        assert!(toksvig_roughness(0.05, 0.0).is_finite());

        let base = [255, 100, 0, 255].repeat(8 * 4);
        let flat = [128, 128, 255, 255].repeat(8 * 4);
        let bumpy: Vec<u8> = (0..8 * 4)
            .flat_map(|i| {
                if i % 2 == 0 {
                    [40, 128, 220, 255]
                } else {
                    [215, 128, 220, 255]
                }
            })
            .collect();
        let mip1 = |normals: Option<&[u8]>| {
            let mut data = base.clone();
            assert_eq!(append_orm_mips(8, 4, &mut data, normals), 4);
            assert_eq!(data.len(), (32 + 8 + 2 + 1) * 4);
            [data[128], data[129], data[130]]
        };
        assert_eq!(mip1(None), [255, 100, 0], "ORM is not a normal vector");
        assert!(mip1(Some(&flat))[1].abs_diff(100) <= 2);
        assert!(mip1(Some(&bumpy))[1] > 130);
    }

    #[test]
    fn flakes_skip_rubber_chrome_and_painted_glass() {
        let run = |shine: u8, paint: [u8; 4]| {
            let mut n = [128, 128, 255, 255].repeat(32 * 32);
            let mask = vec![shine; 16 * 16];
            let paint = paint.repeat(32 * 32);
            add_paint_flakes(32, 32, &mut n, &paint, Some((16, 16, &mask)));
            let px = n.as_chunks::<4>().0;
            assert!(px.iter().all(|p| p[2] > 200), "flakes must stay shallow");
            px.iter().filter(|p| p[2] < 254).count()
        };
        let red = [200, 30, 30, 255];
        assert!((200..600).contains(&run(100, red)));
        assert_eq!(run(0, red), 0, "rubber");
        assert_eq!(run(255, red), 0, "chrome");
        assert_eq!(run(100, [60, 62, 64, 255]), 0, "glass");
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn haze_is_finite_on_every_reference_arena_and_leaves_night_fog_linear() {
        let Some(vfs) = retail() else { return };
        for (level, daylit) in [("m10", true), ("m05", false), ("m01", true), ("m07", false)] {
            let msa = arena(&vfs, level);
            let mut fog = crate::sky::build_distance_fog(&msa, &I82RenderConfig::default());
            let before = linear_fog_range(&fog.falloff).unwrap();
            let haze = AerialHaze::new(&msa, fog.color, 14_000.0);
            assert_eq!(haze.daylit, daylit, "{level}");
            haze.apply_to_fog(&mut fog, 0.0);
            assert_eq!(
                matches!(fog.falloff, FogFalloff::Atmospheric { .. }),
                daylit
            );
            let after = linear_fog_range(&fog.falloff).unwrap();
            assert!(
                (after.1 - before.1).abs() < 1.0,
                "{level}: water fog must match"
            );
            for deg in -20..=90 {
                let e = (deg as f32).to_radians();
                for az in 0..16 {
                    let (s, c) = (az as f32 / 16.0 * TAU).sin_cos();
                    let v = haze.shell(Vec3::new(c * e.cos(), e.sin(), s * e.cos()));
                    assert!(v.iter().all(|x| x.is_finite() && (0.0..=2.0).contains(x)));
                }
            }
            if !daylit {
                assert!(
                    haze.glow.max_element() < 0.05,
                    "{level}: no sun haze at night"
                );
            }
            let tunnel = |t| {
                let mut f = DistanceFog::default();
                haze.apply_to_fog(&mut f, t);
                f.directional_light_color.to_linear().red
            };
            assert_eq!(tunnel(1.0), 0.0);
            assert!(tunnel(0.0) >= tunnel(0.5));
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_ground_textures_produce_valid_gpu_maps_in_reference_arenas() {
        let Some(vfs) = retail() else { return };
        let cfg = I82RenderConfig {
            realism: RealismOptions::photoreal(),
            ..default()
        };
        for level in ["m10", "m05", "m01", "m07"] {
            let msa = arena(&vfs, level);
            let mrm = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
            let mut images = Assets::<Image>::default();
            let mut cache = TextureCache::for_arena(&cfg, msa.world.weather);
            assert_eq!(cache.wetness, if level == "m07" { 1.0 } else { 0.0 });
            assert!(!mrm.textures.is_empty());
            for tex in &mrm.textures {
                let class = SurfaceClass::from_ground(&tex.name, false);
                let role = TextureRole::Terrain;
                let maps = cache
                    .load_surface_maps(&tex.name, role, class, &vfs, &mut images)
                    .unwrap_or_else(|| panic!("{level}: {}", tex.name));
                let orm = images.get(maps.orm.as_ref().unwrap()).unwrap();
                let (w, h) = (orm.width() as usize, orm.height() as usize);
                let texels: usize = (0..orm.texture_descriptor.mip_level_count)
                    .map(|l| (w >> l).max(1) * (h >> l).max(1))
                    .sum();
                let data = orm.data.as_ref().unwrap();
                assert_eq!(data.len(), texels * 4);
                assert!(
                    data.as_chunks::<4>()
                        .0
                        .iter()
                        .all(|p| p[1] >= 20 && p[0] >= 25)
                );
                if let Some(depth) = &maps.depth {
                    let depth = images.get(depth).unwrap();
                    assert_eq!(depth.data.as_ref().unwrap().len(), w * h);
                }
                let mut mat = StandardMaterial::default();
                assert_eq!(maps.apply(&mut mat), mat.depth_map.is_some());
                assert_eq!(mat.flip_normal_map_y, mat.depth_map.is_some());
                assert_eq!(mat.clearcoat > 0.0, level == "m07");
            }
        }
    }

    #[test]
    fn grade_is_continuous_across_luminance_sections() {
        let (grade, vignette, fringe) = cinematic_components();
        // Bevy switches sections at hard thresholds, so different values would posterize.
        for other in [&grade.shadows, &grade.highlights] {
            assert_eq!(grade.midtones.saturation, other.saturation);
            assert_eq!(grade.midtones.contrast, other.contrast);
            assert_eq!(grade.midtones.gain, other.gain);
        }
        assert!(vignette.intensity <= 0.3 && fringe.intensity <= 0.01);
    }

    #[test]
    fn light_pool_keeps_the_strongest_separated_sources() {
        let at = |x: f32, intensity: f32| DynamicLightSource {
            position: Vec3::X * x,
            color: Vec3::ONE,
            intensity,
            range: 10.0,
        };
        let mut s = vec![
            at(5.0, 1e5),
            at(6.0, 2e5),
            at(900.0, 2e5),
            at(20.0, 5e5),
            at(1.0, f32::NAN),
            at(f32::INFINITY, 1e9),
            at(3.0, 0.0),
        ];
        select_dynamic_lights(&mut s, Vec3::ZERO, 2);
        let xs: Vec<f32> = s.iter().map(|s| s.position.x).collect();
        assert_eq!(xs, [6.0, 20.0]);
        for seed in 0..50 {
            let f = fire_flicker(seed, seed as f32 * 3.7);
            assert!((0.69..=1.001).contains(&f));
        }
    }

    #[test]
    fn halving_averages_and_survives_thin_images() {
        let (w, h, out) = halve_rgba(4, 1, &[0, 0, 0, 0, 100, 100, 100, 100].repeat(2));
        assert_eq!((w, h, out), (2, 1, vec![50; 8]));
        assert_eq!(halve_rgba(1, 1, &[7; 4]), (1, 1, vec![7; 4]));
    }
}
