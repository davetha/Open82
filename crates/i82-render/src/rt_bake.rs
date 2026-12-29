//! Single-threaded, map-load lighting. The grid uses MRM cells, so each DDA
//! interval crosses at most two terrain triangles. Nothing survives on the GPU
//! except the resulting vertex colors.

use bevy::math::Vec3;
use i82_formats::ascii::MsaLevel;
use i82_formats::mrm::{GRID_TILES, HEIGHT_SCALE, MrmTerrain, TILE_SIZE};

const AO_RADIUS: f32 = 32.0;
const BIAS: f32 = 0.08;

#[derive(Clone, Copy, Debug)]
pub struct StaticProp {
    pub min: Vec3,
    pub max: Vec3,
    /// Linear RGB from an emissive material or its window lightmap.
    pub emission: Vec3,
}

impl StaticProp {
    fn hit(self, origin: Vec3, inv: Vec3) -> Option<f32> {
        let mut near = 0.0_f32;
        let mut far = f32::INFINITY;
        for axis in 0..3 {
            // Zero is the parallel-axis sentinel. A ray exactly on either
            // slab boundary is inside, without ever evaluating 0 * infinity.
            if inv[axis] == 0.0 {
                if origin[axis] < self.min[axis] || origin[axis] > self.max[axis] {
                    return None;
                }
                continue;
            }
            let a = (self.min[axis] - origin[axis]) * inv[axis];
            let b = (self.max[axis] - origin[axis]) * inv[axis];
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        (far >= near).then_some(near)
    }
}

struct Emitter {
    min: Vec3,
    max: Vec3,
    color: Vec3,
    inv_range_sq: f32,
}

#[derive(Default, Clone)]
struct Cell {
    heights: [f32; 4],
    diagonal: bool,
    top: f32,
    nearby_top: f32,
    props: Vec<usize>,
    emitters: Vec<usize>,
}

impl Cell {
    // Reflect X for the alternate diagonal, reducing both cases to a split
    // along u == v. Each half is a plane, just as in MrmTerrain::sample.
    fn height(&self, u: f32, v: f32) -> f32 {
        let [a, b, c, d] = self.heights;
        let (u, a, b, c, d) = if self.diagonal {
            (u, a, b, c, d)
        } else {
            (1.0 - u, b, a, d, c)
        };
        if u >= v {
            a + (b - a) * u + (d - b) * v
        } else {
            a + (c - a) * v + (d - c) * u
        }
    }

    fn terrain_hit(&self, start: Vec3, end: Vec3) -> Option<f32> {
        let gap = |p: Vec3| p.y - self.height(p.x, p.z);
        let side = |p: Vec3| {
            if self.diagonal {
                p.x - p.z
            } else {
                1.0 - p.x - p.z
            }
        };
        let mut g0 = gap(start);
        if g0 <= 0.0 {
            return Some(0.0);
        }
        let mut t = 0.0;
        let (a, b) = (side(start), side(end));
        if a * b < 0.0 {
            t = a / (a - b);
            let g = gap(start.lerp(end, t));
            if g <= 0.0 {
                return Some(t * g0 / (g0 - g));
            }
            g0 = g;
        }
        let g1 = gap(end);
        (g1 <= 0.0).then(|| t + (1.0 - t) * g0 / (g0 - g1))
    }
}

pub struct ArenaRtBaker {
    cells: Vec<Cell>,
    width: usize,
    step: f32,
    top: f32,
    props: Vec<StaticProp>,
    emitters: Vec<Emitter>,
    sun: Vec3,
    bounce: Vec3,
    sky: Vec3,
}

impl ArenaRtBaker {
    /// `ground` is the area-weighted linear albedo of the shipped tile palette.
    pub fn new(msa: &MsaLevel, terrain: &MrmTerrain, props: Vec<StaticProp>, ground: Vec3) -> Self {
        // All retail MRM grids use 3x3 samples per tile.
        let n = terrain
            .tiles
            .first()
            .map_or(2, |t| usize::from(t.grid_dim).clamp(2, 5) - 1);
        let width = n * GRID_TILES;
        let step = TILE_SIZE / n as f32;
        let mut cells = vec![Cell::default(); width * width];
        for (i, tile) in terrain
            .tiles
            .iter()
            .take(GRID_TILES * GRID_TILES)
            .enumerate()
        {
            if tile.grid_dim as usize != n + 1 || tile.heights.len() < (n + 1).pow(2) {
                continue;
            }
            for z in 0..n {
                for x in 0..n {
                    let k = z * (n + 1) + x;
                    let cell =
                        &mut cells[(i / GRID_TILES * n + z) * width + i % GRID_TILES * n + x];
                    cell.heights = [k, k + 1, k + n + 1, k + n + 2]
                        .map(|j| tile.heights[j] as f32 * HEIGHT_SCALE);
                    cell.diagonal = tile.diagonal_mask & (1 << (z * n + x)) != 0;
                    cell.top = cell.heights.into_iter().fold(0.0, f32::max);
                }
            }
        }
        let mut emitters = Vec::new();
        let index = |x: f32| ((x / step) as usize).min(width - 1);
        for (i, prop) in props.iter().enumerate() {
            for z in index(prop.min.z)..=index(prop.max.z) {
                for x in index(prop.min.x)..=index(prop.max.x) {
                    let cell = &mut cells[z * width + x];
                    cell.props.push(i);
                    cell.top = cell.top.max(prop.max.y);
                }
            }
            if prop.emission.max_element() > 0.0 {
                emitters.push(Emitter {
                    min: prop.min,
                    max: prop.max,
                    color: prop.emission,
                    inv_range_sq: 1.0 / 22.0_f32.powi(2),
                });
            }
        }
        for light in &msa.lights {
            let p = Vec3::from_array(light.position);
            if p.is_finite() && light.color_rgb != [0; 3] {
                emitters.push(Emitter {
                    min: p,
                    max: p,
                    color: linear_rgb(light.color_rgb),
                    inv_range_sq: light
                        .radius
                        .max(light.distance)
                        .clamp(8.0, 64.0)
                        .powi(2)
                        .recip(),
                });
            }
        }
        for (i, emitter) in emitters.iter().enumerate() {
            let radius = emitter.inv_range_sq.sqrt().recip();
            for z in index(emitter.min.z - radius)..=index(emitter.max.z + radius) {
                for x in index(emitter.min.x - radius)..=index(emitter.max.x + radius) {
                    cells[z * width + x].emitters.push(i);
                }
            }
        }

        // Conservative neighborhood bound. On the large flat expanses of
        // retail arenas it can reject an entire hemisphere in one comparison.
        let radius = (AO_RADIUS / step).ceil() as usize;
        let mut top = 0.0_f32;
        for z in 0..width {
            for x in 0..width {
                let mut nearby = 0.0_f32;
                for row in z.saturating_sub(radius)..=(z + radius).min(width - 1) {
                    let offset = row * width;
                    for cell in &cells
                        [offset + x.saturating_sub(radius)..=offset + (x + radius).min(width - 1)]
                    {
                        nearby = nearby.max(cell.top);
                    }
                }
                cells[z * width + x].nearby_top = nearby;
                top = top.max(nearby);
            }
        }
        let light = &msa.world.lighting;
        let sky = linear_rgb(light.color_rgb);
        let fog = msa.world.fog.color_rgba;
        let fog = linear_rgb([fog[0], fog[1], fog[2]]);
        Self {
            cells,
            width,
            step,
            top,
            props,
            emitters,
            sun: Vec3::from_array(light.dir).normalize_or(Vec3::Y),
            bounce: tint(ground * sky.lerp(fog, 0.16)),
            sky: tint(sky.lerp(fog, 0.35)),
        }
    }

    pub(crate) fn cells_per_tile(&self) -> usize {
        self.width / GRID_TILES
    }

    pub(crate) fn cell_data(&self, i: usize) -> ([f32; 4], bool, bool) {
        let cell = &self.cells[i];
        (cell.heights, cell.diagonal, !cell.props.is_empty())
    }

    fn trace(&self, origin: Vec3, dir: Vec3, limit: f32) -> Option<f32> {
        let inv = dir.map(|d| if d.abs() < 1e-8 { 0.0 } else { d.recip() });
        let axis = |p: f32, r: f32| {
            let i = ((p / self.step) as i32).clamp(0, self.width as i32 - 1);
            if r == 0.0 {
                return (i, 0, f32::INFINITY);
            }
            let positive = r > 0.0;
            let edge = (i + i32::from(positive)) as f32 * self.step;
            (i, if positive { 1 } else { -1 }, ((edge - p) * r).max(0.0))
        };
        let (mut x, dx, mut next_x) = axis(origin.x, inv.x);
        let (mut z, dz, mut next_z) = axis(origin.z, inv.z);
        let mut start = 0.0;
        while (x as usize) < self.width && (z as usize) < self.width && start < limit {
            let end = next_x.min(next_z).min(limit);
            let low = origin.y + dir.y * if dir.y >= 0.0 { start } else { end };
            if low > self.top {
                break;
            }
            let cell = &self.cells[z as usize * self.width + x as usize];
            if low <= cell.top {
                let mut closest = f32::INFINITY;
                for &i in &cell.props {
                    if let Some(t) = self.props[i].hit(origin, inv) {
                        closest = closest.min(t);
                    }
                }
                let local = |t| {
                    let p: Vec3 = origin + dir * t;
                    Vec3::new(p.x / self.step - x as f32, p.y, p.z / self.step - z as f32)
                };
                if let Some(t) = cell.terrain_hit(local(start), local(end)) {
                    closest = closest.min(start + (end - start) * t);
                }
                if closest <= end {
                    return Some(closest);
                }
            }
            start = end;
            if next_x <= end {
                x += dx;
                next_x += self.step * inv.x.abs();
            }
            if next_z <= end {
                z += dz;
                next_z += self.step * inv.z.abs();
            }
        }
        None
    }

    fn visibility(&self, p: Vec3, n: Vec3) -> (f32, f32, Vec3) {
        let x = ((p.x / self.step) as usize).min(self.width - 1);
        let z = ((p.z / self.step) as usize).min(self.width - 1);
        let cell = &self.cells[z * self.width + x];
        // A smoothed midpoint can be slightly below the original MRM plane.
        let ground = cell.height(p.x / self.step - x as f32, p.z / self.step - z as f32);
        let origin = p.with_y(p.y.max(ground) + BIAS);
        let clear = origin.y > cell.nearby_top;
        let sun = if clear && origin.y + AO_RADIUS * self.sun.y >= self.top {
            1.0
        } else {
            self.trace(origin, self.sun, TILE_SIZE * GRID_TILES as f32 * 2.0)
                .map_or(1.0, |d| 0.42 + 0.58 * d / (d + 110.0))
        };

        let mut sky = 1.0;
        if !clear || n.y < 0.96 {
            // Two staggered rings about the smooth normal. Reuse the local
            // tangent frame, avoiding trigonometry or a PRNG per vertex.
            let u = Vec3::new(n.y, -n.x, 0.0).normalize_or(Vec3::X);
            let v = u.cross(n);
            let low = n * 0.32;
            let high = n * 0.8;
            let a = u * 0.94741756;
            let b = v * 0.94741756;
            let c = (u + v) * 0.42426407;
            let d = (u - v) * 0.42426407;
            for dir in [
                low + a,
                low - a,
                low + b,
                low - b,
                high + c,
                high - c,
                high + d,
                high - d,
            ] {
                if let Some(distance) = self.trace(origin, dir, AO_RADIUS) {
                    let r = distance / AO_RADIUS;
                    sky -= (1.0 - r * r) * 0.125;
                }
            }
        }

        let mut emission = Vec3::ZERO;
        for &i in &cell.emitters {
            let e = &self.emitters[i];
            let d2 = p.distance_squared(p.clamp(e.min, e.max));
            emission += e.color * (1.0 - d2 * e.inv_range_sq).max(0.0).powi(2);
        }
        (sun, sky.clamp(0.0, 1.0), emission.min(Vec3::ONE))
    }

    pub fn sample_vertex_color(&self, pos: Vec3, normal: Vec3, is_road: bool) -> [f32; 4] {
        let (sun, sky, emission) = self.visibility(pos, normal.normalize_or(Vec3::Y));
        let direct = sun * (0.56 + 0.44 * sky);
        // Blocked rays return a fraction of the light scattered by nearby
        // ground. Open sky supplies more of the fill in cast shadows.
        let indirect = self.bounce.lerp(self.sky, 0.35 * sky) * ((1.0 - direct) * 0.19);
        let soil = if is_road {
            1.0
        } else {
            1.0 + 0.07 * value_noise(pos.x / 43.0, pos.z / 43.0)
        };
        let rgb = (Vec3::splat(direct) + indirect + emission * 0.16) * soil;
        rgb.extend(1.0).to_array()
    }
}

fn tint(rgb: Vec3) -> Vec3 {
    rgb / rgb.max_element().max(0.001)
}

pub(crate) fn linear_rgb([r, g, b]: [u8; 3]) -> Vec3 {
    let c = bevy::color::Color::srgb_u8(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

fn value_noise(x: f32, z: f32) -> f32 {
    let hash = |i: i32, j: i32| {
        let mut h = (i as u32).wrapping_mul(0x9e3779b1) ^ (j as u32).wrapping_mul(0x85ebca77);
        h = (h ^ (h >> 16)).wrapping_mul(0x7feb352d);
        (h ^ (h >> 15)) as f32 * (2.0 / u32::MAX as f32) - 1.0
    };
    let (i, j) = (x.floor() as i32, z.floor() as i32);
    let fade = |f: f32| f * f * (3.0 - 2.0 * f);
    let u = fade(x - i as f32);
    let v = fade(z - j as f32);
    let row = |j| hash(i, j) * (1.0 - u) + hash(i + 1, j) * u;
    row(j) * (1.0 - v) + row(j + 1) * v
}

#[cfg(test)]
pub(crate) fn test_terrain() -> MrmTerrain {
    use i82_formats::mrm::{MrmBounds, MrmTile};
    MrmTerrain {
        version: 3,
        bounds: MrmBounds {
            x0: 0,
            z0: 0,
            x1: 4096,
            z1: 4096,
        },
        textures: vec![],
        tiles: vec![MrmTile {
            x0: 0,
            z0: 0,
            x1: 32,
            z1: 32,
            detail_level: 1,
            grid_dim: 3,
            step: 16,
            heights: vec![0; 9],
            normal_indices: vec![0; 9],
            diagonal_mask: 0,
            tex_flip_u: 0,
            tex_flip_v: 0,
            tex_rotations: [0; 4],
            texture_indices: [0; 4],
            extra_flags: 0,
            bounding_center: [16.0, 0.0, 16.0],
            bounding_radius: 24.0,
        }],
        normal_count: 0,
        normal_table: vec![],
        splines: vec![],
        spline_flags: vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bake(terrain: &MrmTerrain, props: Vec<StaticProp>) -> ArenaRtBaker {
        let mut msa = MsaLevel::default();
        msa.world.lighting.dir = [0.5, 1.0, 0.0];
        msa.world.lighting.color_rgb = [255, 255, 255];
        ArenaRtBaker::new(&msa, terrain, props, Vec3::new(0.7, 0.42, 0.18))
    }

    #[test]
    fn flat_ground_has_full_sun_and_sky_and_bounded_deterministic_noise() {
        let baker = bake(&test_terrain(), vec![]);
        let mut previous = 0.0;
        let mut changed = false;
        for x in 0..=512 {
            let p = Vec3::new(x as f32 * 8.0, 0.0, 16.0);
            let (sun, sky, glow) = baker.visibility(p, Vec3::Y);
            assert_eq!((sun, sky, glow), (1.0, 1.0, Vec3::ZERO));
            let sample = baker.sample_vertex_color(p, Vec3::Y, false);
            assert_eq!(sample, baker.sample_vertex_color(p, Vec3::Y, false));
            assert!((0.93..=1.07).contains(&sample[0]));
            assert_eq!(baker.sample_vertex_color(p, Vec3::Y, true), [1.0; 4]);
            changed |= x > 0 && previous != sample[0];
            previous = sample[0];
        }
        assert!(changed);
    }

    #[test]
    fn bridge_and_steep_valley_block_sun_and_sky_but_return_ground_tint() {
        let p = Vec3::new(16.0, 0.0, 16.0);
        let mut terrain = test_terrain();
        let deck = StaticProp {
            min: Vec3::new(2.0, 3.0, 2.0),
            max: Vec3::new(30.0, 4.0, 30.0),
            emission: Vec3::ZERO,
        };
        let bridge = bake(&terrain, vec![deck]);
        terrain.tiles[0].heights.fill(6400);
        terrain.tiles[0].heights[4] = 0;
        for baker in [bridge, bake(&terrain, vec![])] {
            let (sun, sky, _) = baker.visibility(p, Vec3::Y);
            assert!((0.42..0.65).contains(&sun), "sun={sun}");
            assert!((0.0..0.65).contains(&sky), "sky={sky}");
            let [r, g, b, a] = baker.sample_vertex_color(p, Vec3::Y, false);
            assert!(r < 0.65 && r > g && g > b && b > 0.0 && a == 1.0);
        }
    }

    #[test]
    fn dda_finds_diagonal_ridge_and_nearest_parallel_slab_across_cells() {
        let mut terrain = test_terrain();
        terrain.tiles[0].heights[1] = 1000;
        terrain.tiles[0].heights[3] = 1000;
        let diag = Vec3::new(1.0, 0.0, 1.0).normalize();
        let origin = Vec3::Y * 5.0;
        let distance = bake(&terrain, vec![]).trace(origin, diag, 20.0).unwrap();
        assert!((distance - 32.0_f32.sqrt()).abs() < 1e-4);
        terrain.tiles[0].diagonal_mask = 1;
        assert_eq!(bake(&terrain, vec![]).trace(origin, diag, 20.0), None);

        let wall = |x| StaticProp {
            min: Vec3::new(x, 1.0, 8.0),
            max: Vec3::new(x + 1.0, 6.0, 16.0),
            emission: Vec3::X,
        };
        let baker = bake(&test_terrain(), vec![wall(45.0), wall(40.0)]);
        let origin = Vec3::new(1.0, 3.0, 8.0);
        assert_eq!(baker.trace(origin, Vec3::X, 38.0), None);
        assert_eq!(baker.trace(origin, Vec3::X, 45.0), Some(39.0));
        assert_eq!(baker.trace(origin.with_z(16.0), Vec3::X, 45.0), Some(39.0));
        assert_eq!(baker.trace(origin.with_z(7.0), Vec3::X, 45.0), None);
        let [r, g, b, _] = baker.sample_vertex_color(origin.with_x(33.0), Vec3::Y, true);
        assert!(r > g && r > b);
    }
}
