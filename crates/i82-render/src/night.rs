//! Opt-in night layers: neon, lit windows and street lamps as real lights, wet streets
//! in the rain (or always, by choice), and temporal anti-aliasing. Every light comes from the original textures, meshes
//! and `.sbx` lamp nodes at map load. All three are desktop only and default to off.

use std::collections::HashMap;

use bevy::prelude::*;
use i82_formats::ascii::{ObjectDef, WeatherKind, WorldData};
use i82_formats::image_fmt::{DecodedImage, decode_texture_by_ext};
use i82_formats::sbx::{MAT_FLAG_ADDITIVE, MAT_FLAG_UNLIT, SbxMaterial, SbxModel};
use i82_vfs::VfsProvider;

use crate::model::{ModelLod, should_render_node, vegas_facade_lightmap};
use crate::realism::{AerialHaze, SurfaceClass};
use crate::rt_bake::linear_rgb;
use crate::sky::UndergroundLightingConfig;
use crate::{ArenaSkyEnvironmentMap, I82RenderConfig};

/// Lights switched on at once. The rest wait, faded out, until the camera comes closer.
pub const NIGHT_LIGHT_BUDGET: usize = 144;
/// Emissive faces are cut into pieces no longer than this before they are clustered.
const PATCH_SIZE: f32 = 7.0;
/// Neighbouring patches of similar color within this distance become one light.
const MERGE_RADIUS: f32 = 7.5;
/// Lumens per square meter of a texel shown at display white (a Lambertian emitter at Bevy's
/// default exposure), times the gain a night exposure would add.
const LUMENS_PER_M2: f32 = std::f32::consts::PI * 998.0 * 75.0;
/// Illuminance where a light is cut off, a little under one step of an 8-bit display on asphalt.
const CUTOFF_LUX: f32 = 150.0;

/// How one self-lit texture behaves at night, judged only from its texels.
#[derive(Debug, Clone, Default)]
pub struct NeonArt {
    width: usize,
    height: usize,
    /// Linear light given off by each texel. Painted walls and backgrounds are black.
    glow: Vec<Vec3>,
    /// Share of the texture that glows.
    coverage: f32,
    /// Neon tubes, bulbs or a lit sign, as opposed to a painted wall.
    pub is_sign: bool,
}

/// Glowing texels are saturated and bright, or nearly white. Masonry and paint are neither.
fn glow_weight(rgb: [f32; 3]) -> f32 {
    let ramp = |a: f32, b: f32, x: f32| ((x - a) / (b - a)).clamp(0.0, 1.0);
    let max = rgb[0].max(rgb[1]).max(rgb[2]);
    let min = rgb[0].min(rgb[1]).min(rgb[2]);
    let tube = ramp(0.45, 0.75, max) * ramp(0.28, 0.52, max - min);
    tube.max(ramp(0.80, 0.95, min))
}

impl NeonArt {
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Self {
        let texels = rgba.as_chunks::<4>().0;
        let count = texels.len().max(1) as f32;
        let (mut coverage, mut sum, mut sum_sq) = (0.0, 0.0, 0.0);
        let glow = texels
            .iter()
            .map(|&[r, g, b, a]| {
                let c = [r, g, b].map(|v| f32::from(v) / 255.0);
                let max = c[0].max(c[1]).max(c[2]);
                let weight = glow_weight(c) * f32::from(a) / 255.0;
                coverage += weight / count;
                sum += max / count;
                sum_sq += max * max / count;
                linear_rgb([r, g, b]) * weight
            })
            .collect();
        // A sign has bright strokes on something darker. A red wall is bright but uniform.
        let contrast = (sum_sq - sum * sum).max(0.0).sqrt();
        Self {
            width: width as usize,
            height: height as usize,
            glow,
            coverage,
            is_sign: coverage >= 0.05 && contrast >= 0.22,
        }
    }

    /// Light from a Vegas facade: the window lightmap seen through the facade's alpha cutouts.
    fn from_windows(facade: &DecodedImage, light: &DecodedImage) -> Option<Self> {
        let (w, h) = (facade.width as usize, facade.height as usize);
        let (lw, lh) = (light.width as usize, light.height as usize);
        if !facade.has_alpha || w * h == 0 || lw * lh == 0 {
            return None;
        }
        let lights = light.rgba8.as_chunks::<4>().0;
        let glow = facade.rgba8.as_chunks::<4>().0.iter().enumerate();
        Some(Self {
            width: w,
            height: h,
            glow: glow
                .map(|(i, px)| {
                    let [r, g, b, _] = lights[(i / w % lh) * lw + i % w % lw];
                    linear_rgb([r, g, b]) * (1.0 - f32::from(px[3]) / 255.0)
                })
                .collect(),
            coverage: 0.0,
            is_sign: false,
        })
    }

    fn sample(&self, uv: Vec2) -> Vec3 {
        let index = |t: f32, n: usize| ((t.rem_euclid(1.0) * n as f32) as usize).min(n - 1);
        if self.glow.is_empty() {
            return Vec3::ZERO;
        }
        self.glow[index(uv.y, self.height) * self.width + index(uv.x, self.width)]
    }
}

/// Decoded once per arena and shared by the materials and the light derivation.
#[derive(Debug, Default)]
pub struct NeonArtCache {
    textures: HashMap<String, Option<NeonArt>>,
}

impl NeonArtCache {
    fn get(&mut self, name: &str, vfs: &dyn VfsProvider) -> Option<&NeonArt> {
        let key = name.trim().to_ascii_lowercase();
        self.textures
            .entry(key)
            .or_insert_with_key(|key| {
                let decode = |n: &str| decode_texture_by_ext(n, &vfs.read_bytes(n).ok()?).ok();
                if let Some((facade, light)) = vegas_facade_lightmap(key) {
                    return NeonArt::from_windows(&decode(facade)?, &decode(light)?);
                }
                let image = decode(key)?;
                Some(NeonArt::from_rgba(image.width, image.height, &image.rgba8))
            })
            .as_ref()
    }

    /// True for a neon tube, bulb row or lit sign.
    pub fn is_sign(&mut self, mat: &SbxMaterial, vfs: &dyn VfsProvider) -> bool {
        if let Some(name) = mat.texture_name.as_deref() {
            self.get(name, vfs);
        }
        self.is_known_sign(mat)
    }

    /// [`Self::is_sign`] for art that is already decoded.
    pub(crate) fn is_known_sign(&self, mat: &SbxMaterial) -> bool {
        // The additive bit already marks authored neon, so less contrast is enough there.
        let additive = mat.flags & MAT_FLAG_ADDITIVE != 0;
        (additive || mat.flags & MAT_FLAG_UNLIT != 0)
            && mat
                .texture_name
                .as_deref()
                .and_then(|name| self.textures.get(&name.trim().to_ascii_lowercase()))
                .and_then(Option::as_ref)
                .is_some_and(|art| art.is_sign || (additive && art.coverage >= 0.15))
    }

    /// Vegas walls ship as unlit art, so no light can reach them. Those become ordinary lit
    /// walls. Signs and additive art keep glowing on their own.
    pub fn is_unlit_wall(&mut self, mat: &SbxMaterial, vfs: &dyn VfsProvider) -> bool {
        mat.flags & MAT_FLAG_UNLIT != 0
            && mat.flags & MAT_FLAG_ADDITIVE == 0
            && mat.texture_name.is_some()
            && !self.is_sign(mat, vfs)
    }
}

/// Untextured white lamp glass glows. Everything else keeps its own look.
pub(crate) fn light_lamp_glass(out: &mut StandardMaterial, mat: &SbxMaterial) {
    if mat.texture_name.is_none() && mat.diffuse.iter().all(|c| *c >= 0.95) {
        out.emissive = LinearRgba::rgb(6.0, 5.8, 5.2);
    }
}

/// A level with this many buildings full of lit windows is a city. Desert and canyon nights
/// still need their moonlight to be playable, however many tunnel lamps they have.
const CITY_BUILDINGS: usize = 12;

/// In a lit city the neon is the brightest thing on the street, so moonlight steps back. It
/// stays strong enough to show the road and other cars where there is no neon. The level is
/// fixed because t24 and t25 author grey light, which Enhanced takes for day and dims already.
fn set_city_moonlight(world: &mut World, root: Entity) {
    const MOON_LUX: f32 = 3_600.0;
    const SKY: f32 = 0.65;
    let mut suns = world.query::<(&mut DirectionalLight, &ChildOf)>();
    let mut ours: Vec<_> = suns
        .iter_mut(world)
        .filter(|(_, c)| c.parent() == root)
        .map(|(sun, _)| sun)
        .collect();
    let brightest = ours.iter().fold(0.0_f32, |max, s| max.max(s.illuminance));
    if brightest > 0.0 {
        for sun in &mut ours {
            sun.illuminance *= MOON_LUX / brightest;
        }
    }
    // The client restores the sun from here when the player leaves a tunnel.
    if let Some(mut lighting) = world.get_resource_mut::<UndergroundLightingConfig>() {
        lighting.surface_sun_illuminance = MOON_LUX;
    }
    if let Some(mut sky) = world.get_resource_mut::<ArenaSkyEnvironmentMap>() {
        sky.env_map.intensity *= SKY;
    }
}

/// Neon lighting applies: the option is on, it is night, and raster lights are in use.
pub(crate) fn lights_arena(cfg: &I82RenderConfig, world: &WorldData) -> bool {
    cfg.realism.neon_lights && !cfg.hardware_raytracing && is_night(world)
}

fn mat_color(mat: &SbxMaterial) -> Color {
    let [r, g, b] = mat.diffuse.map(|c| c.clamp(0.0, 1.0));
    if r + g + b < 0.05 {
        Color::WHITE
    } else {
        Color::srgb(r, g, b)
    }
}

/// The window lightmap is a sheet of single bright dots, which reads as confetti up close.
/// Average the dots into soft panes, some rooms bright and some nearly dark.
pub(crate) fn light_rooms(light: &mut DecodedImage) {
    const ROOM: usize = 16;
    const INCANDESCENT: Vec3 = Vec3::new(1.15, 0.80, 0.52);
    let (w, h) = (light.width as usize, light.height as usize);
    let (cols, rows) = (w.div_ceil(ROOM), h.div_ceil(ROOM));
    if cols * rows == 0 {
        return;
    }
    let mut rooms = vec![(Vec3::ZERO, 0.0_f32); cols * rows];
    for (i, px) in light.rgba8.as_chunks::<4>().0.iter().enumerate() {
        let room = &mut rooms[(i / w / ROOM) * cols + i % w / ROOM];
        room.0 += linear_rgb([px[0], px[1], px[2]]);
        room.1 += 1.0;
    }
    let rooms: Vec<Vec3> = rooms
        .iter()
        .enumerate()
        .map(|(i, (sum, count))| {
            let roll = (i as u32).wrapping_mul(0x9e37_79b1) >> 24;
            INCANDESCENT * sum / count.max(1.0) * (0.25 + 2.0 * (roll as f32 / 255.0).powi(2))
        })
        .collect();
    for (i, px) in light.rgba8.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let at = |n: usize| (n as f32 + 0.5) / ROOM as f32 - 0.5;
        let (x, y) = (at(i % w), at(i / w));
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (fx, fy) = (ease(x - x.floor()), ease(y - y.floor()));
        let room = |dx: isize, dy: isize| {
            let col = (x.floor() as isize + dx).rem_euclid(cols as isize) as usize;
            let row = (y.floor() as isize + dy).rem_euclid(rows as isize) as usize;
            rooms[row * cols + col]
        };
        let top = room(0, 0).lerp(room(1, 0), fx);
        let glow = top.lerp(room(0, 1).lerp(room(1, 1), fx), fy).min(Vec3::ONE);
        let [r, g, b, _] = Color::linear_rgb(glow.x, glow.y, glow.z)
            .to_srgba()
            .to_u8_array();
        (px[0], px[1], px[2]) = (r, g, b);
    }
}

/// A piece of glowing surface. `flux` is linear radiance times area.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Patch {
    position: Vec3,
    normal: Vec3,
    flux: Vec3,
    area: f32,
}

/// A street lamp's authored light cone.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Lamp {
    position: Vec3,
    direction: Vec3,
    angle: f32,
    reach: f32,
    color: Vec3,
}

#[derive(Debug, Default, Clone)]
struct ModelLights {
    patches: Vec<Patch>,
    lamps: Vec<Lamp>,
    lit_windows: bool,
}

/// Split a triangle until its edges fit in [`PATCH_SIZE`], then average its glow.
fn split_face(p: [Vec3; 3], uv: [Vec2; 3], art: &NeonArt, tint: Vec3, out: &mut Vec<Patch>) {
    let edge = |i: usize| p[i].distance_squared(p[(i + 1) % 3]);
    let long = (0..3)
        .max_by(|a, b| edge(*a).total_cmp(&edge(*b)))
        .unwrap_or(0);
    if edge(long) > PATCH_SIZE * PATCH_SIZE {
        let (a, b, c) = (long, (long + 1) % 3, (long + 2) % 3);
        let mid = (p[a].midpoint(p[b]), uv[a].midpoint(uv[b]));
        split_face([p[a], mid.0, p[c]], [uv[a], mid.1, uv[c]], art, tint, out);
        split_face([mid.0, p[b], p[c]], [mid.1, uv[b], uv[c]], art, tint, out);
        return;
    }
    const N: usize = 6;
    let (mut glow, mut center, mut weight) = (Vec3::ZERO, Vec3::ZERO, 0.0);
    for i in 0..N {
        for j in 0..N - i {
            let u = (i as f32 + 1.0 / 3.0) / N as f32;
            let v = (j as f32 + 1.0 / 3.0) / N as f32;
            let w = 1.0 - u - v;
            let light = art.sample(uv[0] * w + uv[1] * u + uv[2] * v);
            let strength = light.element_sum();
            glow += light;
            center += (p[0] * w + p[1] * u + p[2] * v) * strength;
            weight += strength;
        }
    }
    let cross = (p[1] - p[0]).cross(p[2] - p[0]);
    let area = cross.length() * 0.5;
    if weight <= 0.0 || area < 1e-3 {
        return;
    }
    out.push(Patch {
        position: center / weight,
        normal: cross.normalize_or_zero(),
        flux: glow / (N * (N + 1) / 2) as f32 * area * tint,
        area,
    });
}

/// Where a street lamp shines from, in the space of its model.
pub(crate) fn lamp_heads(model: &SbxModel) -> impl Iterator<Item = Vec3> + '_ {
    model.nodes.iter().enumerate().filter_map(|(i, node)| {
        let mesh = node.mesh.as_ref()?;
        if !node.name.eq_ignore_ascii_case("h_lgtc") {
            return None;
        }
        let world = model.world_transform(i);
        let cone: Vec<Vec3> = mesh
            .vertices
            .iter()
            .map(|p| world.transform_point3(Vec3::from_array(*p)))
            .collect();
        lamp_from_cone(&cone, [1.0; 3]).map(|l| l.position)
    })
}

/// Retail lamps carry an `H_Lights/h_lgtc` cone that we do not draw. Its apex, axis and
/// opening are exactly the light the level's artists wanted.
fn lamp_from_cone(vertices: &[Vec3], color: [f32; 3]) -> Option<Lamp> {
    let top = vertices.iter().map(|v| v.y).reduce(f32::max)?;
    let low = vertices.iter().map(|v| v.y).reduce(f32::min)?;
    let height = top - low;
    if height < 1.0 {
        return None;
    }
    let mean = |keep: &dyn Fn(&Vec3) -> bool| {
        let picked: Vec<Vec3> = vertices.iter().copied().filter(|v| keep(v)).collect();
        picked.iter().sum::<Vec3>() / picked.len() as f32
    };
    // The apex is the end with the smaller spread. Every shipped cone opens downwards.
    let apex = mean(&|v| v.y > top - height * 0.05);
    let base = mean(&|v| v.y < low + height * 0.05);
    let radius = vertices
        .iter()
        .filter(|v| v.y < low + height * 0.05)
        .map(|v| v.distance(base))
        .fold(0.0, f32::max);
    let axis = base - apex;
    let color = linear_rgb(color.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8));
    (radius > 0.1).then(|| Lamp {
        position: apex,
        direction: axis.normalize_or(Vec3::NEG_Y),
        angle: (radius / axis.length()).atan(),
        reach: axis.length(),
        color,
    })
}

fn model_lights(model: &SbxModel, art: &mut NeonArtCache, vfs: &dyn VfsProvider) -> ModelLights {
    let mut out = ModelLights::default();
    for (i, node) in model.nodes.iter().enumerate() {
        let Some(mesh) = &node.mesh else { continue };
        let world = model.world_transform(i);
        let point = |v: u16| {
            mesh.vertices
                .get(v as usize)
                .map(|p| world.transform_point3(Vec3::from_array(*p)))
        };
        if node.name.eq_ignore_ascii_case("h_lgtc") {
            let vertices: Vec<Vec3> = (0..mesh.vertices.len() as u16).filter_map(point).collect();
            let color = mesh
                .faces
                .first()
                .and_then(|f| model.materials.get(f.material_index as usize))
                .map_or([1.0; 3], |m| m.diffuse);
            out.lamps.extend(lamp_from_cone(&vertices, color));
            continue;
        }
        if !should_render_node(model, i, ModelLod::Lod1) {
            continue;
        }
        for face in &mesh.faces {
            let Some(mat) = model.materials.get(face.material_index as usize) else {
                continue;
            };
            let Some(name) = mat.texture_name.as_deref() else {
                continue;
            };
            let windows = vegas_facade_lightmap(name).is_some();
            if !windows && !art.is_sign(mat, vfs) {
                continue;
            }
            let Some(art) = art.get(name, vfs) else {
                continue;
            };
            out.lit_windows |= windows;
            let uv = |i: u32| mesh.uvs.get(i as usize).map(|uv| Vec2::from_array(*uv));
            let [a, b, c] = face.vertex_indices.map(point);
            let [ua, ub, uc] = face.uv_indices.map(uv);
            if let (Some(a), Some(b), Some(c), Some(ua), Some(ub), Some(uc)) = (a, b, c, ua, ub, uc)
                && a.is_finite()
                && b.is_finite()
                && c.is_finite()
            {
                let tint = mat_color(mat).to_linear();
                let tint = Vec3::new(tint.red, tint.green, tint.blue);
                // Windows are dimmer than tubes: most of what is behind the glass is a room.
                let tint = if windows { tint * 0.15 } else { tint };
                split_face([a, b, c], [ua, ub, uc], art, tint, &mut out.patches);
            }
        }
    }
    out
}

fn combine(a: Patch, b: Patch) -> Patch {
    let (wa, wb) = (a.flux.element_sum(), b.flux.element_sum());
    let total = (wa + wb).max(1e-9);
    Patch {
        position: (a.position * wa + b.position * wb) / total,
        normal: (a.normal * wa + b.normal * wb) / total,
        flux: a.flux + b.flux,
        area: a.area + b.area,
    }
}

/// Strongest first, with position as a tie break so every load gives the same lights.
fn sort_patches(patches: &mut [Patch]) {
    patches.sort_by(|a, b| {
        let key = |p: &Patch| p.flux.element_sum();
        key(b)
            .total_cmp(&key(a))
            .then(a.position.x.total_cmp(&b.position.x))
            .then(a.position.y.total_cmp(&b.position.y))
            .then(a.position.z.total_cmp(&b.position.z))
    });
}

/// Merge patches greedily, strongest first, keeping differently colored neighbours apart so a
/// red and a blue sign do not become one magenta light.
fn merge_patches(patches: &[Patch]) -> Vec<Patch> {
    // A grid pass first keeps the greedy pass cheap on whole casino fronts.
    let mut grid: HashMap<([i32; 3], [bool; 3]), Patch> = HashMap::new();
    for p in patches {
        let cell = (p.position / (MERGE_RADIUS * 0.5)).floor().as_ivec3();
        let hue = p.flux / p.flux.max_element().max(1e-6);
        grid.entry((cell.to_array(), hue.to_array().map(|c| c > 0.45)))
            .and_modify(|g| *g = combine(*g, *p))
            .or_insert(*p);
    }
    let mut cells: Vec<Patch> = grid.into_values().collect();
    sort_patches(&mut cells);
    let mut kept: Vec<Patch> = Vec::new();
    for p in cells {
        let near = kept.iter_mut().find(|k| {
            let d2 = k.position.distance_squared(p.position);
            let alike = k.flux.normalize_or_zero().dot(p.flux.normalize_or_zero());
            d2 < 4.0 || (d2 < MERGE_RADIUS * MERGE_RADIUS && alike > 0.85)
        });
        match near {
            Some(k) => *k = combine(*k, p),
            None => kept.push(p),
        }
    }
    sort_patches(&mut kept);
    kept
}

/// A derived light at full strength. [`budget_night_lights`] fades it with distance.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct NightLight {
    /// Lumens before fading.
    pub intensity: f32,
    pub range: f32,
}

fn patch_light(p: &Patch) -> Option<(PointLight, Transform, NightLight)> {
    let peak = p.flux.max_element();
    // Soft limit: a casino front must not burn out the street in front of it.
    let raw = peak * LUMENS_PER_M2;
    let intensity = raw / (1.0 + raw / 18_000_000.0);
    // Anything weaker is a stray bright texel, not a lamp.
    if intensity < 120_000.0 {
        return None;
    }
    let range = (intensity / (4.0 * std::f32::consts::PI * CUTOFF_LUX))
        .sqrt()
        .clamp(6.0, 60.0);
    // Two-sided signs cancel their normals and stay centered. Wall signs step off the wall.
    let size = p.area.sqrt();
    let position = p.position + p.normal * (1.6 + 0.4 * size).min(5.0);
    let c = p.flux / peak;
    Some((
        PointLight {
            color: Color::linear_rgb(c.x, c.y, c.z),
            intensity,
            range,
            // A wide source keeps its glint on wet asphalt soft, like the sign it stands for.
            radius: (size * 0.35).clamp(0.3, 2.0),
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(position),
        NightLight { intensity, range },
    ))
}

fn lamp_light(lamp: &Lamp) -> (SpotLight, Transform, NightLight) {
    let (intensity, range) = (38_000_000.0, (lamp.reach * 2.6).clamp(12.0, 45.0));
    let up = if lamp.direction.y.abs() > 0.9 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    (
        SpotLight {
            color: Color::linear_rgb(lamp.color.x, lamp.color.y, lamp.color.z),
            intensity,
            range,
            radius: 0.35,
            // The authored cone is where the pool looks solid. Let the edge fall off outside it.
            outer_angle: (lamp.angle * 2.2).clamp(0.2, 1.25),
            inner_angle: lamp.angle * 0.5,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_translation(lamp.position).looking_to(lamp.direction, up),
        NightLight { intensity, range },
    )
}

/// True where the sky is dark enough for artificial light to matter.
pub fn is_night(world: &WorldData) -> bool {
    let [r, g, b, _] = world.fog.color_rgba;
    !AerialHaze::is_daylit(Color::srgb_u8(r, g, b))
}

/// Gamma and extra exposure in stops for night levels. The film curve presses the dark tones of
/// the 1999 night pictures to about a sixth, while their neon option brings light of its own.
/// The pair doubles the dark ground and leaves a car's paint (linear 0.3) as it was.
pub fn night_lift(cfg: &I82RenderConfig, lighting: &UndergroundLightingConfig) -> (f32, f32) {
    let night = !AerialHaze::is_daylit(lighting.surface_fog_color);
    if lighting.filmed && night && !cfg.realism.neon_lights {
        (1.34, -0.44)
    } else {
        (1.0, 0.0)
    }
}

/// Collects the glowing parts of every placed prop, then spawns them as lights.
#[derive(Default)]
pub(crate) struct NightLightBuilder {
    models: HashMap<String, ModelLights>,
    patches: Vec<Patch>,
    lamps: Vec<Lamp>,
    owned: Vec<(Entity, Vec<Patch>, Vec<Lamp>)>,
    lit_buildings: usize,
}

impl NightLightBuilder {
    /// Says why when the options are on but this arena or renderer cannot use them.
    pub fn new(cfg: &I82RenderConfig, level: &str, world: &WorldData) -> Self {
        let layers = cfg.realism;
        if (layers.neon_lights || layers.wet_streets) && cfg.hardware_raytracing {
            warn!(
                "Neon Lighting and Wet Streets are off: hardware ray tracing has its own lights."
            );
        } else if (layers.neon_lights || layers.wet_streets) && !is_night(world) {
            info!("{level} is a daylight arena, so Neon Lighting and Wet Streets do nothing here.");
        }
        Self::default()
    }

    /// `owner` is the prop's entity when it can be knocked over, so its light dies with it.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        geom: &str,
        model: &SbxModel,
        def: &ObjectDef,
        placed: Transform,
        owner: Option<Entity>,
        art: &mut NeonArtCache,
        vfs: &dyn VfsProvider,
    ) {
        if def.window {
            return;
        }
        let lights = self
            .models
            .entry(geom.to_ascii_lowercase())
            .or_insert_with(|| model_lights(model, art, vfs));
        self.lit_buildings += usize::from(lights.lit_windows);
        if let Some(owner) = owner {
            if !(lights.patches.is_empty() && lights.lamps.is_empty()) {
                let merged = merge_patches(&lights.patches);
                self.owned.push((owner, merged, lights.lamps.clone()));
            }
            return;
        }
        let world = placed.to_matrix();
        let scale = placed.scale.abs().max_element();
        self.patches.extend(lights.patches.iter().map(|p| Patch {
            position: world.transform_point3(p.position),
            normal: placed.rotation * p.normal,
            flux: p.flux * scale * scale,
            area: p.area * scale * scale,
        }));
        self.lamps.extend(lights.lamps.iter().map(|l| Lamp {
            position: world.transform_point3(l.position),
            direction: placed.rotation * l.direction,
            reach: l.reach * scale,
            ..*l
        }));
    }

    /// Returns the number of lights spawned.
    pub fn spawn(self, commands: &mut Commands, root: Entity) -> usize {
        let (mut count, lamp_count) = (0, self.lamps.len());
        let city = self.lit_buildings >= CITY_BUILDINGS;
        let world = (root, merge_patches(&self.patches), self.lamps);
        for (parent, patches, lamps) in std::iter::once(world).chain(self.owned) {
            for light in patches.iter().filter_map(patch_light) {
                commands.spawn((light, ChildOf(parent)));
                count += 1;
            }
            for lamp in &lamps {
                commands.spawn((lamp_light(lamp), ChildOf(parent)));
                count += 1;
            }
        }
        info!(
            "Neon Lighting: {count} lights from the level's own signs, windows and lamps ({lamp_count} street lamps, city: {city})"
        );
        if city {
            commands.queue(move |world: &mut World| set_city_moonlight(world, root));
        }
        count
    }
}

/// Strength in `[0, 1]` for each light: full when near, zero past `reach`, and never more than
/// `budget` above zero. Lights ease in and out instead of popping when the ranking changes.
fn budget_weights(scores: &[f32], distances: &[f32], reach: f32, budget: usize) -> Vec<f32> {
    let mut ranked = scores.to_vec();
    let cut = if ranked.len() > budget {
        *ranked
            .select_nth_unstable_by(budget, |a, b| b.total_cmp(a))
            .1
    } else {
        0.0
    };
    scores
        .iter()
        .zip(distances)
        .map(|(score, distance)| {
            let near = ((reach - distance) / (reach * 0.2)).clamp(0.0, 1.0);
            let rank = if cut > 0.0 {
                ((score / cut - 1.0) / 0.35).clamp(0.0, 1.0)
            } else {
                1.0
            };
            near * rank
        })
        .collect()
}

type NightLightQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static NightLight,
        &'static GlobalTransform,
        &'static mut Visibility,
        Option<&'static mut PointLight>,
        Option<&'static mut SpotLight>,
    ),
>;

fn budget_night_lights(
    camera: Query<&GlobalTransform, (With<Camera3d>, With<IsDefaultUiCamera>)>,
    fog: Query<&DistanceFog, With<IsDefaultUiCamera>>,
    mut lights: NightLightQuery,
) {
    let Some(eye) = camera.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    // Past the fog a light cannot be seen, so it only costs time.
    let reach = fog
        .iter()
        .next()
        .and_then(|f| crate::realism::linear_fog_range(&f.falloff))
        .map_or(320.0, |(_, end)| end.clamp(120.0, 420.0));
    let (mut scores, mut distances) = (Vec::new(), Vec::new());
    for (light, at, ..) in &lights {
        let d = at.translation().distance(eye);
        distances.push(d);
        scores.push(light.intensity / (d * d + 900.0));
    }
    let weights = budget_weights(&scores, &distances, reach, NIGHT_LIGHT_BUDGET);
    for ((light, _, mut visibility, point, spot), weight) in (&mut lights).into_iter().zip(weights)
    {
        let shown = if weight > 0.0 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(shown);
        // Rounding keeps a parked camera from re-uploading every light each frame.
        let lumens = (light.intensity * weight / 512.0).round() * 512.0;
        if let Some(mut p) = point
            && p.intensity != lumens
        {
            p.intensity = lumens;
        }
        if let Some(mut s) = spot
            && s.intensity != lumens
        {
            s.intensity = lumens;
        }
    }
}

/// How streets look in a night arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pavement {
    /// Rough asphalt and rougher concrete. Neon falls on it as soft pools of color.
    Dry,
    /// Damp, with patchy puddles that mirror the signs.
    Wet,
}

/// Whether the loaded arena has wet streets, which decides if the camera renders reflections.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WetArena(pub bool);

impl From<Option<Pavement>> for WetArena {
    fn from(pavement: Option<Pavement>) -> Self {
        Self(pavement == Some(Pavement::Wet))
    }
}

impl Pavement {
    /// Wet where the level's own weather is rain, or everywhere with Wet Streets (Always).
    pub(crate) fn for_arena(cfg: &I82RenderConfig, world: &WorldData) -> Option<Self> {
        let rain = matches!(
            world.weather,
            WeatherKind::Raining | WeatherKind::Thunderstorm
        );
        if cfg.hardware_raytracing || !is_night(world) {
            None
        } else if cfg.realism.wet_streets || (cfg.realism.neon_lights && rain) {
            Some(Self::Wet)
        } else {
            cfg.realism.neon_lights.then_some(Self::Dry)
        }
    }

    pub(crate) fn apply(self, mat: &mut StandardMaterial) {
        if self == Self::Wet {
            // Soaked asphalt is darker because water traps light in its pores.
            let c = mat.base_color.to_linear() * 0.72;
            mat.base_color = c.with_alpha(1.0).into();
            mat.reflectance = 0.5;
        } else {
            mat.reflectance = 0.35;
        }
    }

    /// Write this finish into a dry `(occlusion, roughness, metallic)` map. Puddles go in the
    /// base layer because screen-space reflections do not look at the clearcoat.
    pub(crate) fn finish(
        self,
        class: SurfaceClass,
        w: usize,
        h: usize,
        orm: &mut [u8],
        depth: &mut [u8],
        pinned: bool,
    ) {
        // Tires polish a road. Pavement stays rougher.
        let floor = match class {
            SurfaceClass::Concrete => 0.88,
            SurfaceClass::Polished => 0.55,
            _ => 0.76,
        };
        let texels = orm.as_chunks_mut::<4>().0.iter_mut().zip(depth);
        for (i, (px, depth)) in texels.enumerate() {
            let mut rough = f32::from(px[1]) / 255.0;
            if class == SurfaceClass::Asphalt {
                // Polished enough to show a streak of neon, which the sun would turn to foil.
                rough = (rough - 0.34).max(0.0);
            }
            let dry = floor + (1.0 - floor) * rough;
            let (rough, water) = match self {
                Self::Dry => (dry, 0.0),
                Self::Wet => {
                    let water = puddle(i % w, i / w, w, h, pinned);
                    let damp = dry * 0.72;
                    (damp + (0.09 - damp) * water, water)
                }
            };
            px[1] = (rough * 255.0 + 0.5) as u8;
            px[0] = (f32::from(px[0]) + (255.0 - f32::from(px[0])) * water) as u8;
            *depth = (f32::from(*depth) * (1.0 - water)) as u8;
        }
    }

    /// The generated relief is tuned for sunlight. Low neon would turn it into ripples. Water
    /// fills it completely.
    pub(crate) fn smooth_normals(self, w: usize, h: usize, normals: &mut [u8], pinned: bool) {
        for (i, px) in normals.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let water = match self {
                Self::Dry => 0.0,
                Self::Wet => puddle(i % w, i / w, w, h, pinned),
            };
            let keep = 0.38 * (1.0 - 0.95 * water);
            let n = Vec3::new(f32::from(px[0]), f32::from(px[1]), f32::from(px[2])) - 127.5;
            let n = Vec3::new(n.x * keep, n.y * keep, n.z.max(1.0)).normalize_or(Vec3::Z);
            let n = n * 127.5 + 127.5;
            (px[0], px[1], px[2]) = (n.x as u8, n.y as u8, n.z as u8);
        }
    }
}

pub(crate) fn is_paved(class: SurfaceClass) -> bool {
    matches!(
        class,
        SurfaceClass::Asphalt | SurfaceClass::Concrete | SurfaceClass::Polished
    )
}

/// Standing water in `[0, 1]`. The noise repeats with the tile. `pinned` tiles are rotated by
/// the terrain, so their puddles stop short of the border.
pub(crate) fn puddle(x: usize, y: usize, w: usize, h: usize, pinned: bool) -> f32 {
    let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
    let octave = |cells: i32, seed: u32| {
        let hash = |i: i32, j: i32| {
            let (i, j) = (i.rem_euclid(cells) as u32, j.rem_euclid(cells) as u32);
            let mut n = i.wrapping_mul(0x9e37_79b1) ^ j.wrapping_mul(0x85eb_ca77) ^ seed;
            n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
            n = (n ^ (n >> 12)).wrapping_mul(0x297a_2d39);
            (n ^ (n >> 15)) as f32 / u32::MAX as f32
        };
        let (fx, fy) = (u * cells as f32, v * cells as f32);
        let (i, j) = (fx.floor() as i32, fy.floor() as i32);
        let ease = |t: f32| t * t * (3.0 - 2.0 * t);
        let (tx, ty) = (ease(fx - i as f32), ease(fy - j as f32));
        let row = |j| hash(i, j) * (1.0 - tx) + hash(i + 1, j) * tx;
        row(j) * (1.0 - ty) + row(j + 1) * ty
    };
    let level = octave(4, 0x51) * 0.6 + octave(9, 0xa7) * 0.28 + octave(23, 0x1f) * 0.12;
    let t = ((level - 0.56) / 0.12).clamp(0.0, 1.0);
    let water = t * t * (3.0 - 2.0 * t);
    if !pinned {
        return water;
    }
    let edge = u.min(1.0 - u).min(v).min(1.0 - v);
    water * (edge / 0.07).clamp(0.0, 1.0)
}

/// Night lights, street reflections and temporal anti-aliasing for every client build.
pub struct NightFxPlugin;

impl Plugin for NightFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, budget_night_lights);
        #[cfg(not(target_arch = "wasm32"))]
        app.add_plugins(desktop::plugin);
        #[cfg(target_arch = "wasm32")]
        app.add_systems(PreUpdate, drop_desktop_layers);
    }
}

/// The browser has no deferred pass, storage-buffer light lists or motion vectors.
#[cfg(target_arch = "wasm32")]
fn drop_desktop_layers(mut cfg: ResMut<I82RenderConfig>) {
    let kept = cfg.realism.portable();
    if kept != cfg.realism {
        warn!(
            "Neon Lighting, Wet Streets, Temporal AA, Realistic Sky, Fine Ground, Ground Cover and \
             Detailed Cars, Buildings and People need the desktop build. Turned off."
        );
        cfg.realism = kept;
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod desktop {
    use bevy::anti_alias::fxaa::Fxaa;
    use bevy::anti_alias::taa::TemporalAntiAliasing;
    use bevy::core_pipeline::prepass::{DeferredPrepass, DepthPrepass, MotionVectorPrepass};
    use bevy::material::OpaqueRendererMethod;
    use bevy::pbr::{
        MeshPipelineKey, ScreenSpaceReflections, ViewKeyPrepassCache,
        check_prepass_views_need_specialization,
    };
    use bevy::prelude::*;
    use bevy::render::camera::{MipBias, TemporalJitter};
    use bevy::render::view::ExtractedView;
    use bevy::render::{Render, RenderApp, RenderSystems};

    use super::WetArena;
    use crate::I82RenderConfig;

    pub fn plugin(app: &mut App) {
        app.add_systems(
            PostUpdate,
            (sync_deferred_materials, sync_street_reflections, sync_taa),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render.add_systems(
                Render,
                (
                    unmark_mirrored_prepasses.before(check_prepass_views_need_specialization),
                    mark_mirrored_prepasses.after(check_prepass_views_need_specialization),
                )
                    .in_set(RenderSystems::PrepareAssets),
            );
        }
    }

    /// Bevy's reflections only see deferred surfaces. Materials come from many places, so this
    /// switches them in one spot instead of at every spawn site.
    fn sync_deferred_materials(
        wet: Option<Res<WetArena>>,
        mut events: MessageReader<AssetEvent<StandardMaterial>>,
        mut materials: ResMut<Assets<StandardMaterial>>,
        mut was_on: Local<bool>,
    ) {
        let on = wet.is_some_and(|w| w.0);
        if !on && !*was_on {
            events.clear();
            return;
        }
        let ids: Vec<_> = if on == *was_on {
            events
                .read()
                .filter_map(|e| match e {
                    AssetEvent::Added { id } | AssetEvent::Modified { id } => Some(*id),
                    _ => None,
                })
                .collect()
        } else {
            events.clear();
            materials.ids().collect()
        };
        *was_on = on;
        for id in ids {
            let Some(mat) = materials.get(id) else {
                continue;
            };
            // The G-buffer has no clearcoat, so car paint stays forward to keep its shine.
            let solid = matches!(mat.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_))
                && mat.clearcoat == 0.0;
            let method = if on && solid {
                OpaqueRendererMethod::Deferred
            } else {
                OpaqueRendererMethod::Auto
            };
            if mat.opaque_render_method == method {
                continue;
            }
            if let Some(mut mat) = materials.get_mut(id) {
                mat.opaque_render_method = method;
                if mat.unlit {
                    // The reflection pass ignores `unlit`. Without this, neon and sky would
                    // pick up reflections. Nothing else reads these on an unlit material.
                    mat.perceptual_roughness = 1.0;
                    mat.reflectance = 0.0;
                    mat.metallic = 0.0;
                }
            }
        }
    }

    /// Long, fine steps: a street reflection runs far along the ground at a shallow angle.
    fn street_ssr() -> ScreenSpaceReflections {
        ScreenSpaceReflections {
            min_perceptual_roughness: 0.0..0.0,
            max_perceptual_roughness: 0.24..0.44,
            thickness: 1.2,
            linear_steps: 40,
            linear_march_exponent: 1.4,
            bisection_steps: 6,
            use_secant: true,
            edge_fadeout: 0.0..0.06,
        }
    }

    type ReflectingCamera = (
        Entity,
        &'static Msaa,
        Has<DeferredPrepass>,
        Has<IsDefaultUiCamera>,
        Option<&'static ScreenSpaceReflections>,
    );

    /// Every 3D camera needs the deferred pass or deferred surfaces vanish from it (mirror and
    /// water views included). Only the player's view pays for the reflections.
    fn sync_street_reflections(
        mut commands: Commands,
        cfg: Res<I82RenderConfig>,
        wet: Option<Res<WetArena>>,
        cameras: Query<ReflectingCamera, With<Camera3d>>,
        mut was_on: Local<bool>,
    ) {
        let on = wet.is_some_and(|w| w.0);
        for (camera, msaa, deferred, main, ssr) in &cameras {
            if on {
                if !deferred {
                    let prepasses = (DepthPrepass, DeferredPrepass);
                    commands.entity(camera).insert(prepasses);
                }
                if main && *msaa != Msaa::Off {
                    commands.entity(camera).insert(Msaa::Off);
                }
                if main && ssr.is_none_or(|s| s.linear_steps != street_ssr().linear_steps) {
                    commands.entity(camera).insert(street_ssr());
                }
            } else if *was_on {
                let mut camera = commands.entity(camera);
                camera.remove::<(ScreenSpaceReflections, DeferredPrepass)>();
                if cfg.ultra_post_fx && main {
                    // The effects look after their own prepasses.
                } else if !main {
                    camera.remove::<DepthPrepass>();
                } else if !cfg.realism.temporal_aa {
                    camera.remove::<DepthPrepass>().insert(Msaa::default());
                }
            }
        }
        *was_on = on;
    }

    /// Bevy 0.20.1 ignores `invert_culling` in its depth and deferred passes, which drew the
    /// rear-view mirror inside out. This adds the missing flag to mirrored views.
    fn mark_mirrored_prepasses(
        mut keys: ResMut<ViewKeyPrepassCache>,
        views: Query<&ExtractedView>,
    ) {
        for view in views.iter().filter(|v| v.invert_culling) {
            if let Some(key) = keys.get_mut(&view.retained_view_entity) {
                *key |= MeshPipelineKey::INVERT_CULLING;
            }
        }
    }

    /// Bevy compares these keys with last frame's. An unexpected flag would make it rebuild the
    /// mirror's pipelines every frame, so it is taken off again first.
    fn unmark_mirrored_prepasses(mut keys: ResMut<ViewKeyPrepassCache>) {
        for key in keys.values_mut() {
            key.remove(MeshPipelineKey::INVERT_CULLING);
        }
    }

    type AntiAliasedCamera = (
        Entity,
        &'static GlobalTransform,
        Option<&'static mut TemporalAntiAliasing>,
        Option<&'static mut Fxaa>,
    );

    /// A jump this long in one frame is a cut or a respawn, not driving.
    const CUT_DISTANCE: f32 = 12.0;

    fn sync_taa(
        mut commands: Commands,
        cfg: Res<I82RenderConfig>,
        wet: Option<Res<WetArena>>,
        mut cameras: Query<AntiAliasedCamera, (With<Camera3d>, With<IsDefaultUiCamera>)>,
        mut last: Local<Option<(Vec3, Vec3)>>,
    ) {
        // Solari brings its own temporal filter.
        let on = cfg.realism.temporal_aa && !cfg.hardware_raytracing;
        if cfg.is_changed() && cfg.realism.temporal_aa && !on {
            warn!("Temporal AA is off: hardware ray tracing uses its own pipeline.");
        }
        for (camera, at, taa, fxaa) in &mut cameras {
            if let Some(mut fxaa) = fxaa
                && fxaa.enabled == on
            {
                // Blurring an already resolved image only loses detail.
                fxaa.enabled = !on;
            }
            let pose = (at.translation(), at.forward().as_vec3());
            let cut = last.is_some_and(|(pos, look)| {
                pos.distance_squared(pose.0) > CUT_DISTANCE * CUT_DISTANCE || look.dot(pose.1) < 0.5
            });
            *last = Some(pose);
            match taa {
                Some(mut taa) if on => {
                    if cut {
                        taa.reset = true;
                    }
                }
                None if on => {
                    commands
                        .entity(camera)
                        .insert((TemporalAntiAliasing::default(), Msaa::Off));
                }
                Some(_) => {
                    let mut camera = commands.entity(camera);
                    camera.remove::<(TemporalAntiAliasing, TemporalJitter, MipBias)>();
                    // Ultra and wet streets still need the prepasses and a single sample.
                    if !cfg.ultra_post_fx {
                        camera.remove::<MotionVectorPrepass>();
                        if !wet.as_ref().is_some_and(|w| w.0) {
                            camera.remove::<DepthPrepass>().insert(Msaa::default());
                        }
                    }
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realism::RealismOptions;
    use i82_formats::ascii::{decode_i82_text, parse_msa, parse_stf};
    use i82_vfs::LocalDirProvider;

    /// A `w`x`h` texture from a color per texel.
    fn art(w: u32, h: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> NeonArt {
        let rgba: Vec<u8> = (0..w * h)
            .flat_map(|i| {
                let [r, g, b] = color(i % w, i / w);
                [r, g, b, 255]
            })
            .collect();
        NeonArt::from_rgba(w, h, &rgba)
    }

    fn patch(x: f32, flux: Vec3) -> Patch {
        Patch {
            position: Vec3::new(x, 5.0, 0.0),
            normal: Vec3::Z,
            flux,
            area: 4.0,
        }
    }

    #[test]
    fn neon_strokes_are_signs_but_painted_walls_are_not() {
        let stroke = |bright: [u8; 3]| {
            art(
                32,
                32,
                move |x, _| if x % 8 < 2 { bright } else { [8, 4, 10] },
            )
        };
        for tube in [
            [255, 20, 20],
            [20, 250, 60],
            [240, 30, 240],
            [250, 250, 250],
        ] {
            assert!(stroke(tube).is_sign, "{tube:?}");
        }
        assert!(
            !art(32, 32, |_, _| [220, 30, 30]).is_sign,
            "plain red paint"
        );
        assert!(
            !art(32, 32, |x, _| [100 + (x as u8 % 4) * 20; 3]).is_sign,
            "masonry"
        );
        assert!(!stroke([120, 110, 100]).is_sign, "dull trim");
    }

    #[test]
    fn faces_split_into_small_patches_and_keep_their_flux() {
        let white = art(4, 4, |_, _| [255; 3]);
        let mut out = Vec::new();
        let p = [Vec3::ZERO, Vec3::X * 40.0, Vec3::new(0.0, 20.0, 0.0)];
        split_face(
            p,
            [Vec2::ZERO, Vec2::X, Vec2::Y],
            &white,
            Vec3::ONE,
            &mut out,
        );
        assert!(out.len() > 20);
        let area: f32 = out.iter().map(|p| p.area).sum();
        let flux: Vec3 = out.iter().map(|p| p.flux).sum();
        assert!((area - 400.0).abs() < 0.5, "{area}");
        assert!(
            (flux - Vec3::splat(400.0)).abs().max_element() < 1.0,
            "{flux}"
        );
        assert!(out.iter().all(|p| p.normal.distance(Vec3::Z) < 1e-4));
    }

    #[test]
    fn merging_joins_like_colors_keeps_unlike_ones_and_ignores_input_order() {
        let (red, blue) = (Vec3::new(5.0, 0.1, 0.1), Vec3::new(0.1, 0.1, 5.0));
        let mut patches = vec![
            patch(0.0, red),
            patch(3.0, red),
            patch(4.0, blue),
            patch(60.0, red),
        ];
        let merged = merge_patches(&patches);
        assert_eq!(merged.len(), 3, "{merged:?}");
        assert_eq!(merged[0].flux, red * 2.0);
        patches.reverse();
        assert_eq!(merge_patches(&patches), merged);
    }

    #[test]
    fn lamp_cone_gives_position_direction_and_opening() {
        let mut cone = vec![Vec3::new(2.0, 17.0, 1.0)];
        cone.extend((0..8).map(|i| {
            let a = i as f32 * std::f32::consts::FRAC_PI_4;
            Vec3::new(2.0 + 8.0 * a.cos(), 1.0, 1.0 + 8.0 * a.sin())
        }));
        let lamp = lamp_from_cone(&cone, [1.0, 1.0, 0.8]).unwrap();
        assert!(lamp.position.distance(cone[0]) < 1e-3);
        assert!(lamp.direction.distance(Vec3::NEG_Y) < 1e-3);
        assert!((lamp.angle - 0.5_f32.atan()).abs() < 1e-3);
        let (_, at, _) = lamp_light(&lamp);
        assert!(at.forward().distance(Vec3::NEG_Y) < 1e-3);
        assert!(lamp_from_cone(&[Vec3::ZERO; 3], [1.0; 3]).is_none());
        assert!(lamp_from_cone(&[], [1.0; 3]).is_none());
    }

    #[test]
    fn budget_keeps_the_strongest_and_fades_near_the_cut_and_the_fog() {
        let scores: Vec<f32> = (1..=50).map(|i| i as f32).collect();
        let near = vec![1.0; 50];
        let w = budget_weights(&scores, &near, 100.0, 10);
        assert!(w.iter().filter(|w| **w > 0.0).count() <= 10);
        assert_eq!(w[0], 0.0);
        assert!(w[41] > 0.0 && w[41] < w[49]);
        // Under budget everything near is at full strength and everything in the fog is off.
        assert_eq!(
            budget_weights(&[1.0, 2.0], &[10.0, 100.0], 100.0, 10),
            [1.0, 0.0]
        );
        assert!(budget_weights(&[], &[], 100.0, 10).is_empty());
    }

    #[test]
    fn puddles_are_patchy_tile_and_stay_off_pinned_borders() {
        let n = 128;
        let mask: Vec<f32> = (0..n * n)
            .map(|i| puddle(i % n, i / n, n, n, false))
            .collect();
        let share = mask.iter().sum::<f32>() / mask.len() as f32;
        assert!((0.05..0.35).contains(&share), "{share}");
        for i in 0..n {
            let seam = mask[i * n] - mask[i * n + n - 1];
            assert!(seam.abs() < 0.35, "seam at {i}");
            assert!(puddle(i, 0, n, n, true) < 0.1 && puddle(0, i, n, n, true) < 0.1);
        }
    }

    #[test]
    fn dry_streets_are_rough_and_only_puddles_are_mirrors() {
        let n = 128;
        let finish = |pavement: Pavement, class| {
            let mut orm = [200, 118, 0, 255].repeat(n * n);
            let mut depth = vec![255; n * n];
            pavement.finish(class, n, n, &mut orm, &mut depth, false);
            let rough: Vec<f32> = orm.chunks(4).map(|p| f32::from(p[1]) / 255.0).collect();
            (rough, depth)
        };
        let (road, depth) = finish(Pavement::Dry, SurfaceClass::Asphalt);
        let (walk, _) = finish(Pavement::Dry, SurfaceClass::Concrete);
        assert!(road.iter().all(|r| *r > 0.75) && depth.iter().all(|d| *d == 255));
        assert!(walk[0] > road[0] + 0.05);
        let (wet, depth) = finish(Pavement::Wet, SurfaceClass::Asphalt);
        for (i, rough) in wet.iter().enumerate() {
            match puddle(i % n, i / n, n, n, false) {
                w if w > 0.99 => assert!(*rough < 0.11 && depth[i] < 4),
                w if w < 0.01 => assert!((0.5..0.75).contains(rough) && depth[i] > 250),
                _ => {}
            }
        }
    }

    #[test]
    fn dry_levels_stay_dry_unless_wet_streets_is_picked() {
        let mut night = WorldData::default();
        night.fog.color_rgba = [30, 15, 30, 255];
        let mut day = night.clone();
        day.fog.color_rgba = [180, 170, 150, 255];
        let mut rain = night.clone();
        rain.weather = WeatherKind::Raining;
        let with = |list: &str| I82RenderConfig {
            realism: RealismOptions::parse_list(list).unwrap(),
            ultra_post_fx: true,
            ..default()
        };
        let classic = I82RenderConfig::default();
        for world in [&night, &day, &rain] {
            assert!(!lights_arena(&classic, world));
            assert_eq!(Pavement::for_arena(&classic, world), None);
            assert_eq!(Pavement::for_arena(&with("all"), world), None);
        }
        let mut cfg = with("all,night");
        assert!(lights_arena(&cfg, &night) && !lights_arena(&cfg, &day));
        assert_eq!(Pavement::for_arena(&cfg, &night), Some(Pavement::Dry));
        assert_eq!(Pavement::for_arena(&cfg, &rain), Some(Pavement::Wet));
        assert_eq!(Pavement::for_arena(&cfg, &day), None);
        let always = with("wetstreets");
        assert_eq!(Pavement::for_arena(&always, &night), Some(Pavement::Wet));
        assert_eq!(Pavement::for_arena(&always, &day), None);
        cfg.hardware_raytracing = true;
        assert!(!lights_arena(&cfg, &night));
        assert_eq!(Pavement::for_arena(&cfg, &rain), None);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_vegas_yields_signs_walls_and_lamps() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).expect("open retail data");
        let text = |name: &str| decode_i82_text(&vfs.read_bytes(name).unwrap());
        let msa = parse_msa(&text("t01.msa")).unwrap();
        assert!(is_night(&msa.world));
        let mut cache = NeonArtCache::default();
        let mat = |name: &str, flags: u32| SbxMaterial {
            texture_name: Some(name.into()),
            flags,
            ambient: [1.0; 3],
            diffuse: [1.0; 3],
            specular: [1.0; 3],
            power: Default::default(),
            reflectivity: Default::default(),
            uv_animations: Default::default(),
        };
        for wall in ["lv_adrfr.bmp", "lv_vayel.bmp", "lv_lfac21.bmp"] {
            assert!(
                cache.is_unlit_wall(&mat(wall, MAT_FLAG_UNLIT), &vfs),
                "{wall}"
            );
        }
        for sign in ["lv_ng003.bmp", "lv_ngzir.bmp", "lv_ngjes.bmp"] {
            assert!(cache.is_sign(&mat(sign, MAT_FLAG_UNLIT), &vfs), "{sign}");
        }
        let mut builder = NightLightBuilder::default();
        for placed in msa
            .objects
            .iter()
            .filter(|o| o.file.to_ascii_lowercase().ends_with(".stf"))
        {
            let Ok(bytes) = vfs.read_bytes(&placed.file) else {
                continue;
            };
            let Ok(def) = parse_stf(&decode_i82_text(&bytes)) else {
                continue;
            };
            let Some(geom) = def.entity.geometry_files.first() else {
                continue;
            };
            let Ok(bytes) = crate::model::resolve_sbx_bytes(geom, &vfs) else {
                continue;
            };
            let Ok(model) = SbxModel::parse(&bytes) else {
                continue;
            };
            let at = crate::scene::placement_to_transform(placed);
            builder.add(geom, &model, &def, at, None, &mut cache, &vfs);
        }
        let merged = merge_patches(&builder.patches);
        let lights: Vec<_> = merged.iter().filter_map(patch_light).collect();
        assert!(lights.len() > 200 && lights.len() < 6000);
        assert!(builder.lamps.len() > 20);
        assert!(builder.lit_buildings >= CITY_BUILDINGS);
        for (light, at, _) in &lights {
            assert!(light.intensity.is_finite() && light.intensity > 0.0);
            assert!(light.range.is_finite() && at.translation.is_finite());
        }
        assert!(
            builder
                .lamps
                .iter()
                .all(|l| l.direction.y < -0.7 && l.reach > 2.0)
        );
    }

    #[test]
    fn every_neon_city_gets_the_same_moonlight_and_keeps_its_fill_ratio() {
        for authored in [1_650.0, 9_000.0] {
            let mut world = World::new();
            let root = world.spawn_empty().id();
            let mut light = |illuminance, parent| {
                let sun = DirectionalLight {
                    illuminance,
                    ..default()
                };
                world.spawn((sun, ChildOf(parent))).id()
            };
            let (moon, fill) = (light(authored, root), light(authored * 0.18, root));
            let elsewhere = world.spawn_empty().id();
            let other = world
                .spawn((DirectionalLight::default(), ChildOf(elsewhere)))
                .id();
            set_city_moonlight(&mut world, root);
            let lux = |e| world.get::<DirectionalLight>(e).unwrap().illuminance;
            assert!((lux(moon) - 3_600.0).abs() < 1.0);
            assert!((lux(fill) - 648.0).abs() < 1.0);
            assert_eq!(lux(other), DirectionalLight::default().illuminance);
        }
    }
}
