use glam::Vec3;
use serde::Serialize;

use crate::{FormatError, Result};

pub const GRID_TILES: usize = 128;
pub const TILE_SIZE: f32 = 32.0;
pub const HEIGHT_SCALE: f32 = 0.01;
pub const NORMAL_TABLE_LEN: usize = 255;

const SURFACE_TEXTURE_ENTRY_SIZE: usize = 0x80;
const QUADS_PER_TILE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct MrmBounds {
    pub x0: i32,
    pub x1: i32,
    pub z0: i32,
    pub z1: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MrmSurfaceTexture {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MrmTile {
    pub x0: i32,
    pub z0: i32,
    pub x1: i32,
    pub z1: i32,
    pub detail_level: u8,
    pub grid_dim: u8,
    pub step: u32,
    pub heights: Vec<u16>,
    pub normal_indices: Vec<u16>,
    pub diagonal_mask: u16,
    pub tex_flip_u: u8,
    pub tex_flip_v: u8,
    pub tex_rotations: [u8; 4],
    pub texture_indices: [i32; 4],
    pub extra_flags: u32,
    pub bounding_center: [f32; 3],
    pub bounding_radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct MrmSample {
    pub height: f32,
    pub normal: [f32; 3],
    pub surface_index: u8,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MrmSpline {
    pub points: Vec<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MrmTerrain {
    pub version: u32,
    pub bounds: MrmBounds,
    pub textures: Vec<MrmSurfaceTexture>,
    pub tiles: Vec<MrmTile>,
    pub normal_count: u32,
    pub normal_table: Vec<[f32; 3]>,
    pub splines: Vec<MrmSpline>,
    pub spline_flags: Vec<i32>,
}

struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn remaining(&self) -> &'a [u8] {
        &self.data[self.pos..]
    }

    fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or(FormatError::UnexpectedEof {
                offset: self.pos,
                needed: len,
                len: self.data.len(),
            })?;
        if end > self.data.len() {
            return Err(FormatError::UnexpectedEof {
                offset: self.pos,
                needed: len,
                len: self.data.len(),
            });
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_fourcc(&mut self) -> Result<[u8; 4]> {
        let b = self.read_bytes(4)?;
        Ok([b[0], b[1], b[2], b[3]])
    }

    fn read_u16(&mut self) -> Result<u16> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_i32(&mut self) -> Result<i32> {
        let b = self.read_bytes(4)?;
        Ok(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32(&mut self) -> Result<f32> {
        let b = self.read_bytes(4)?;
        Ok(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f64(&mut self) -> Result<f64> {
        let b = self.read_bytes(8)?;
        Ok(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}

fn fourcc_display(tag: [u8; 4]) -> String {
    tag.iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

fn parse_cstr(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| b as char).collect()
}

fn parse_splines(tail: &[u8], version: u32) -> Result<(Vec<MrmSpline>, Vec<i32>)> {
    let text = std::str::from_utf8(tail).map_err(|err| FormatError::Parse {
        format: "mrm",
        message: format!("invalid UTF-8 in trailing spline section: {err}"),
    })?;
    let mut tokens = text.split_ascii_whitespace();

    fn next_token<'a>(it: &mut std::str::SplitAsciiWhitespace<'a>, field: &str) -> Result<&'a str> {
        it.next().ok_or_else(|| FormatError::Parse {
            format: "mrm",
            message: format!("unexpected EOF reading {field} in spline section"),
        })
    }

    let spline_count: usize = next_token(&mut tokens, "spline_count")?
        .parse()
        .map_err(|err| FormatError::Parse {
            format: "mrm",
            message: format!("invalid spline_count: {err}"),
        })?;

    let mut splines = Vec::with_capacity(spline_count);
    for s in 0..spline_count {
        let point_count: usize =
            next_token(&mut tokens, "point_count")?
                .parse()
                .map_err(|err| FormatError::Parse {
                    format: "mrm",
                    message: format!("invalid point_count for spline {s}: {err}"),
                })?;
        let mut points = Vec::with_capacity(point_count);
        for p in 0..point_count {
            let x: f32 = next_token(&mut tokens, "spline x")?
                .parse()
                .map_err(|err| FormatError::Parse {
                    format: "mrm",
                    message: format!("invalid x at spline {s} point {p}: {err}"),
                })?;
            let y: f32 = next_token(&mut tokens, "spline y")?
                .parse()
                .map_err(|err| FormatError::Parse {
                    format: "mrm",
                    message: format!("invalid y at spline {s} point {p}: {err}"),
                })?;
            let z: f32 = next_token(&mut tokens, "spline z")?
                .parse()
                .map_err(|err| FormatError::Parse {
                    format: "mrm",
                    message: format!("invalid z at spline {s} point {p}: {err}"),
                })?;
            points.push([x, y, z]);
        }
        splines.push(MrmSpline { points });
    }

    let mut spline_flags = Vec::new();
    if version >= 3 {
        let flag_count: usize = next_token(&mut tokens, "spline_flag_count")?
            .parse()
            .map_err(|err| FormatError::Parse {
                format: "mrm",
                message: format!("invalid spline_flag_count: {err}"),
            })?;
        spline_flags.reserve(flag_count);
        for i in 0..flag_count {
            let v: i32 = next_token(&mut tokens, "spline flag")?
                .parse()
                .map_err(|err| FormatError::Parse {
                    format: "mrm",
                    message: format!("invalid spline flag {i}: {err}"),
                })?;
            spline_flags.push(v);
        }
    }

    if let Some(extra) = tokens.next() {
        return Err(FormatError::Parse {
            format: "mrm",
            message: format!("unexpected trailing token in spline section: {extra:?}"),
        });
    }

    Ok((splines, spline_flags))
}

impl MrmTerrain {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut cur = Cursor::new(data);

        let magic = cur.read_fourcc()?;
        let version = match &magic {
            b"ZONV" => cur.read_u32()?,
            b"ZONE" => 0,
            _ => {
                return Err(FormatError::InvalidMagic {
                    expected: "ZONV or ZONE".to_string(),
                    actual: fourcc_display(magic),
                });
            }
        };

        if version > 3 {
            return Err(FormatError::UnsupportedVersion {
                format: "mrm",
                version,
            });
        }

        let _header_chunk_size = cur.read_u32()?;
        let texture_count = cur.read_u32()? as usize;

        let mut textures = Vec::with_capacity(texture_count);
        for _ in 0..texture_count {
            let entry = cur.read_bytes(SURFACE_TEXTURE_ENTRY_SIZE)?;
            textures.push(MrmSurfaceTexture {
                name: parse_cstr(entry),
            });
        }

        let zone_magic = cur.read_fourcc()?;
        if &zone_magic != b"ZONE" {
            return Err(FormatError::InvalidMagic {
                expected: "ZONE".to_string(),
                actual: fourcc_display(zone_magic),
            });
        }
        let _zone_chunk_size = cur.read_u32()?;
        let bounds = MrmBounds {
            x0: cur.read_i32()?,
            x1: cur.read_i32()?,
            z0: cur.read_i32()?,
            z1: cur.read_i32()?,
        };

        let tile_count = GRID_TILES * GRID_TILES;
        let mut tiles = Vec::with_capacity(tile_count);

        for tz in 0..GRID_TILES {
            for tx in 0..GRID_TILES {
                let tile_magic = cur.read_fourcc()?;
                if &tile_magic != b"CLHM" {
                    return Err(FormatError::InvalidMagic {
                        expected: "CLHM".to_string(),
                        actual: fourcc_display(tile_magic),
                    });
                }
                let _tile_chunk_size = cur.read_u32()?;

                let z0 = cur.read_i32()?;
                let x0 = cur.read_i32()?;
                let z1 = cur.read_i32()?;
                let x1 = cur.read_i32()?;

                for _ in 0..6 {
                    let _ = cur.read_i32()?;
                }

                let detail_level = cur.read_i32()? as u8;
                let num_verts = cur.read_u32()? as usize;
                let grid_dim_x = cur.read_u32()?;
                let grid_dim_z = cur.read_u32()?;
                if grid_dim_x < 2 || grid_dim_x != grid_dim_z {
                    return Err(FormatError::Parse {
                        format: "mrm",
                        message: format!(
                            "invalid tile grid_dim ({grid_dim_x}x{grid_dim_z}) at ({tx}, {tz})"
                        ),
                    });
                }
                let grid_dim = grid_dim_x as u8;
                let expected_verts = (grid_dim as usize) * (grid_dim as usize);
                if num_verts != expected_verts {
                    return Err(FormatError::Parse {
                        format: "mrm",
                        message: format!(
                            "tile ({tx}, {tz}) vertex count mismatch: header={num_verts}, expected={expected_verts}"
                        ),
                    });
                }

                let _flags_raw = cur.read_u32()?;
                let step = cur.read_u32()?;
                let _scale_u = cur.read_f32()?;
                let tex_flip_u = (cur.read_u32()? & 0x0f) as u8;
                let tex_flip_v = (cur.read_u32()? & 0x0f) as u8;
                let tex_rotations = cur.read_u32()?.to_le_bytes();
                let _inv_step = cur.read_f32()?;
                let extra_flags = if version >= 3 { cur.read_u32()? } else { 0 };

                let bx = cur.read_f64()? as f32;
                let by = cur.read_f64()? as f32;
                let bz = cur.read_f64()? as f32;
                let br = cur.read_f64()? as f32;

                let mut heights = Vec::with_capacity(expected_verts);
                for _ in 0..expected_verts {
                    heights.push(cur.read_u16()?);
                }

                let mut normal_indices = Vec::with_capacity(expected_verts);
                for _ in 0..expected_verts {
                    normal_indices.push(cur.read_u16()?);
                }

                let diagonal_mask = if version > 0 { cur.read_u16()? } else { 0 };

                tiles.push(MrmTile {
                    x0,
                    z0,
                    x1,
                    z1,
                    detail_level,
                    grid_dim,
                    step,
                    heights,
                    normal_indices,
                    diagonal_mask,
                    tex_flip_u,
                    tex_flip_v,
                    tex_rotations,
                    texture_indices: [0; QUADS_PER_TILE],
                    extra_flags,
                    bounding_center: [bx, by, bz],
                    bounding_radius: br,
                });
            }
        }

        for tile in &mut tiles {
            for slot in &mut tile.texture_indices {
                *slot = cur.read_i32()?;
            }
        }

        let normal_count = cur.read_u32()?;
        let mut normal_table = Vec::with_capacity(NORMAL_TABLE_LEN);
        for _ in 0..NORMAL_TABLE_LEN {
            let nx = cur.read_f32()?;
            let ny = cur.read_f32()?;
            let nz = cur.read_f32()?;
            normal_table.push([nx, ny, nz]);
        }

        let (splines, spline_flags) = if version >= 2 {
            parse_splines(cur.remaining(), version)?
        } else {
            if !cur.remaining().is_empty() {
                return Err(FormatError::Parse {
                    format: "mrm",
                    message: format!(
                        "{} unexpected trailing bytes after normal table in version {version}",
                        cur.remaining().len()
                    ),
                });
            }
            (Vec::new(), Vec::new())
        };

        Ok(Self {
            version,
            bounds,
            textures,
            tiles,
            normal_count,
            normal_table,
            splines,
            spline_flags,
        })
    }

    pub fn tile_at(&self, tx: usize, tz: usize) -> Option<&MrmTile> {
        if tx >= GRID_TILES || tz >= GRID_TILES {
            return None;
        }
        self.tiles.get(tz * GRID_TILES + tx)
    }

    pub fn surface_textures(&self) -> &[MrmSurfaceTexture] {
        &self.textures
    }

    pub fn sample(&self, world_x: f32, world_z: f32) -> Option<MrmSample> {
        if !world_x.is_finite() || !world_z.is_finite() {
            return None;
        }
        let min_x = self.bounds.x0 as f32;
        let max_x = self.bounds.x1 as f32;
        let min_z = self.bounds.z0 as f32;
        let max_z = self.bounds.z1 as f32;

        if world_x < min_x || world_x > max_x || world_z < min_z || world_z > max_z {
            return None;
        }

        let tx = (((world_x - min_x) / TILE_SIZE).floor() as isize)
            .clamp(0, (GRID_TILES - 1) as isize) as usize;
        let tz = (((world_z - min_z) / TILE_SIZE).floor() as isize)
            .clamp(0, (GRID_TILES - 1) as isize) as usize;

        let tile = self.tile_at(tx, tz)?;
        let grid_dim = tile.grid_dim as usize;
        let cells = grid_dim.checked_sub(1)?;
        if cells == 0 {
            return None;
        }

        let step = if tile.step > 0 {
            tile.step as f32
        } else {
            TILE_SIZE / (cells as f32)
        };

        let tile_x0 = min_x + (tx as f32) * TILE_SIZE;
        let tile_z0 = min_z + (tz as f32) * TILE_SIZE;
        let lx = (world_x - tile_x0).clamp(0.0, TILE_SIZE);
        let lz = (world_z - tile_z0).clamp(0.0, TILE_SIZE);

        let cx = ((lx / step).floor() as usize).min(cells - 1);
        let cz = ((lz / step).floor() as usize).min(cells - 1);

        let x0 = tile_x0 + (cx as f32) * step;
        let z0 = tile_z0 + (cz as f32) * step;
        let x1 = x0 + step;
        let z1 = z0 + step;

        let idx = cz * grid_dim + cx;
        let h00 = (tile.heights[idx] as f32) * HEIGHT_SCALE;
        let h10 = (tile.heights[idx + 1] as f32) * HEIGHT_SCALE;
        let h01 = (tile.heights[idx + grid_dim] as f32) * HEIGHT_SCALE;
        let h11 = (tile.heights[idx + grid_dim + 1] as f32) * HEIGHT_SCALE;

        let p00 = Vec3::new(x0, h00, z0);
        let p10 = Vec3::new(x1, h10, z0);
        let p01 = Vec3::new(x0, h01, z1);
        let p11 = Vec3::new(x1, h11, z1);

        let cell_idx = cz * cells + cx;
        let split_bit = ((tile.diagonal_mask >> cell_idx) & 1) != 0;

        let (a, b, c) = if !split_bit {
            if (world_x + world_z) < (x1 + z0) {
                (p01, p10, p00)
            } else {
                (p01, p11, p10)
            }
        } else if (world_x - world_z) < (x0 - z0) {
            (p01, p11, p00)
        } else {
            (p11, p10, p00)
        };

        let normal = (b - a).cross(c - a).normalize();
        let d = -normal.dot(a);
        let height = -(normal.x * world_x + normal.z * world_z + d) / normal.y;

        let qx = usize::from(lx >= TILE_SIZE * 0.5);
        let qz = usize::from(lz >= TILE_SIZE * 0.5);
        let quad_idx = qz * 2 + qx;
        let surface_index = tile.texture_indices[quad_idx].clamp(0, u8::MAX as i32) as u8;

        Some(MrmSample {
            height,
            normal: normal.to_array(),
            surface_index,
        })
    }

    pub fn sample_height(&self, world_x: f32, world_z: f32) -> Option<f32> {
        self.sample(world_x, world_z).map(|s| s.height)
    }

    /// World XZ corners `[min_x, min_z, max_x, max_z]` of the tiles with a vertex below `level`,
    /// joined along X. The original draws water on these only (0x100e4f20, 0x100e4529).
    pub fn wet_strips(&self, level: f32) -> Vec<[f32; 4]> {
        let wet = |tx, tz| {
            self.tile_at(tx, tz).is_some_and(|tile| {
                tile.heights
                    .iter()
                    .any(|&h| f32::from(h) * HEIGHT_SCALE < level)
            })
        };
        let (x0, z0) = (self.bounds.x0 as f32, self.bounds.z0 as f32);
        let mut strips = Vec::new();
        for tz in 0..GRID_TILES {
            let mut tx = 0;
            while tx < GRID_TILES {
                let start = tx;
                while tx < GRID_TILES && wet(tx, tz) {
                    tx += 1;
                }
                if tx > start {
                    strips.push([
                        x0 + start as f32 * TILE_SIZE,
                        z0 + tz as f32 * TILE_SIZE,
                        x0 + tx as f32 * TILE_SIZE,
                        z0 + (tz + 1) as f32 * TILE_SIZE,
                    ]);
                }
                tx += 1;
            }
        }
        strips
    }

    /// World XZ corners `[min_x, min_z, max_x, max_z]` of every terrain block that has
    /// ground below `level`, i.e. where a water plane at `level` can be seen.
    pub fn blocks_below(&self, level: f32) -> Vec<[f32; 4]> {
        const BLOCK: f32 = 64.0;
        let mut blocks = std::collections::BTreeSet::new();
        for tz in 0..GRID_TILES {
            for tx in 0..GRID_TILES {
                let Some(tile) = self.tile_at(tx, tz) else {
                    continue;
                };
                let dim = tile.grid_dim as usize;
                if dim < 2 {
                    continue;
                }
                let step = TILE_SIZE / (dim - 1) as f32;
                for (i, &h) in tile.heights.iter().enumerate().take(dim * dim) {
                    if h as f32 * HEIGHT_SCALE >= level {
                        continue;
                    }
                    // A low vertex wets every cell that touches it.
                    let x = tx as f32 * TILE_SIZE + (i % dim) as f32 * step;
                    let z = tz as f32 * TILE_SIZE + (i / dim) as f32 * step;
                    for (dx, dz) in [(-step, -step), (step, -step), (-step, step), (step, step)] {
                        let block = |v: f32| (v.max(0.0) / BLOCK).floor() as i32;
                        blocks.insert((block(z + dz * 0.99), block(x + dx * 0.99)));
                    }
                }
            }
        }
        let (x0, z0) = (self.bounds.x0 as f32, self.bounds.z0 as f32);
        blocks
            .into_iter()
            .map(|(bz, bx)| {
                let (x, z) = (x0 + bx as f32 * BLOCK, z0 + bz as f32 * BLOCK);
                [x, z, x + BLOCK, z + BLOCK]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};

    fn game_data_path(rel: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../.game-data/i82")
            .join(rel)
    }

    fn read_zfs3(path: &Path) -> HashMap<String, Vec<u8>> {
        let data = std::fs::read(path).expect("failed to read ZFS3 archive");
        assert!(data.len() >= 28 && &data[0..4] == b"ZFS3");
        let files_per_block = u32::from_le_bytes(data[12..16].try_into().unwrap()) as usize;
        let first_block = u32::from_le_bytes(data[24..28].try_into().unwrap()) as usize;

        let mut entries = HashMap::new();
        let mut block_off = first_block;
        while block_off != 0 && block_off < data.len() {
            let next_block =
                u32::from_le_bytes(data[block_off..block_off + 4].try_into().unwrap()) as usize;
            let mut off = block_off + 4;
            for _ in 0..files_per_block {
                if off + 36 > data.len() {
                    break;
                }
                let raw_name = &data[off..off + 16];
                let nul = raw_name.iter().position(|&b| b == 0).unwrap_or(16);
                let name: String = raw_name[..nul].iter().map(|&b| b as char).collect();
                let file_off =
                    u32::from_le_bytes(data[off + 16..off + 20].try_into().unwrap()) as usize;
                let file_size =
                    u32::from_le_bytes(data[off + 24..off + 28].try_into().unwrap()) as usize;
                off += 36;
                if !name.is_empty() && file_size > 0 && file_off > 0 {
                    entries.insert(name, data[file_off..file_off + file_size].to_vec());
                }
            }
            block_off = next_block;
        }
        entries
    }

    fn extract_msa_object_positions(msa_text: &str) -> Vec<(f32, f32, f32)> {
        let mut positions = Vec::new();
        let mut lines = msa_text.lines();
        while let Some(line) = lines.next() {
            if line.trim() == "Object_Header {" {
                for sub in lines.by_ref() {
                    if sub.trim() == "Transform {" {
                        let _r0 = lines.next();
                        let _r1 = lines.next();
                        let _r2 = lines.next();
                        if let Some(pos_line) = lines.next() {
                            let vals: Vec<f32> = pos_line
                                .split(';')
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .filter_map(|s| s.parse::<f32>().ok())
                                .collect();
                            if vals.len() == 3 {
                                positions.push((vals[0], vals[1], vals[2]));
                            }
                        }
                        break;
                    }
                }
            }
        }
        positions
    }

    #[test]
    fn diagonal_split_bit_changes_center_height() {
        let mut tile = MrmTile {
            x0: 0,
            z0: 0,
            x1: 32,
            z1: 32,
            detail_level: 1,
            grid_dim: 3,
            step: 16,
            heights: vec![0, 1000, 0, 1000, 0, 0, 0, 0, 0],
            normal_indices: vec![0; 9],
            diagonal_mask: 0,
            tex_flip_u: 0,
            tex_flip_v: 0,
            tex_rotations: [0; 4],
            texture_indices: [2, 3, 4, 5],
            extra_flags: 0,
            bounding_center: [16.0, 0.0, 16.0],
            bounding_radius: 24.0,
        };

        let mut tiles = vec![tile.clone(); GRID_TILES * GRID_TILES];
        let mut terrain = MrmTerrain {
            version: 3,
            bounds: MrmBounds {
                x0: 0,
                x1: 4096,
                z0: 0,
                z1: 4096,
            },
            textures: vec![],
            tiles: tiles.clone(),
            normal_count: 0,
            normal_table: vec![],
            splines: vec![],
            spline_flags: vec![],
        };

        let s0 = terrain.sample(8.0, 8.0).unwrap();
        assert!((s0.height - 10.0).abs() < 1e-4, "got {}", s0.height);
        assert!(s0.normal[1] > 0.0);
        assert_eq!(s0.surface_index, 2);

        // Every tile of this map is low; raised ones interrupt the strip of their row.
        assert_eq!(terrain.wet_strips(0.0), Vec::<[f32; 4]>::new());
        for tx in [3, 4] {
            terrain.tiles[tx].heights = vec![50; 9];
        }
        let strips = terrain.wet_strips(0.5);
        assert_eq!(strips.len(), GRID_TILES + 1);
        assert_eq!(strips[0], [0.0, 0.0, 96.0, 32.0]);
        assert_eq!(strips[1], [160.0, 0.0, 4096.0, 32.0]);

        tile.diagonal_mask = 1;
        tiles[0] = tile;
        terrain.tiles = tiles;
        let s1 = terrain.sample(8.0, 8.0).unwrap();
        assert!(s1.height.abs() < 1e-4, "got {}", s1.height);
        assert!(s1.normal[1] > 0.0);

        assert!(terrain.sample(-0.1, 0.0).is_none());
        assert!(terrain.sample(4096.1, 0.0).is_none());
        assert!(terrain.sample(f32::NAN, 0.0).is_none());
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_35_shipped_mrm_files_to_eof() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let mrm_zfs = game_data_path("mrm.zfs");
        if !mrm_zfs.exists() {
            return;
        }
        let entries = read_zfs3(&mrm_zfs);
        assert_eq!(entries.len(), 35, "expected 35 .mrm files in mrm.zfs");

        let mut v0_count = 0usize;
        let mut v3_count = 0usize;
        for (name, bytes) in &entries {
            let terrain =
                MrmTerrain::parse(bytes).unwrap_or_else(|e| panic!("failed to parse {name}: {e}"));
            assert_eq!(terrain.tiles.len(), GRID_TILES * GRID_TILES);
            assert_eq!(terrain.normal_table.len(), NORMAL_TABLE_LEN);
            assert!(!terrain.surface_textures().is_empty());
            assert_eq!(
                terrain.bounds,
                MrmBounds {
                    x0: 0,
                    x1: 4096,
                    z0: 0,
                    z1: 4096
                }
            );
            match terrain.version {
                0 => v0_count += 1,
                3 => v3_count += 1,
                v => panic!("unexpected version {v} in {name}"),
            }

            let sample = terrain
                .sample(2048.5, 2048.5)
                .expect("center sample must succeed");
            assert!(sample.height.is_finite());
            assert!(sample.normal[1] > 0.0);
            assert!((sample.surface_index as usize) < terrain.surface_textures().len());
        }
        assert_eq!(v0_count, 1);
        assert_eq!(v3_count, 34);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn m01_and_m10_object_positions_match_terrain_height() {
        let data = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.game-data/i82");
        assert!(std::path::Path::new(data).exists(), "needs the game files");
        let mrm_zfs = game_data_path("mrm.zfs");
        let i82_zfs = game_data_path("i82.zfs");
        if !mrm_zfs.exists() || !i82_zfs.exists() {
            return;
        }
        let mrms = read_zfs3(&mrm_zfs);
        let i82 = read_zfs3(&i82_zfs);

        for (map, min_exact_ratio) in [("m01", 0.90f32), ("m10", 0.90f32)] {
            let terrain = MrmTerrain::parse(&mrms[&format!("{map}.mrm")])
                .unwrap_or_else(|e| panic!("failed to parse {map}.mrm: {e}"));
            let msa_bytes = &i82[&format!("{map}.msa")];
            let msa_text = String::from_utf8_lossy(msa_bytes);
            let positions = extract_msa_object_positions(&msa_text);
            assert!(!positions.is_empty(), "{map}.msa should have objects");

            let mut exact_matches = 0usize;
            for (x, y, z) in &positions {
                let s = terrain
                    .sample(*x, *z)
                    .unwrap_or_else(|| panic!("{map} object ({x}, {y}, {z}) out of bounds"));
                assert!(s.normal[1] > 0.0);
                if (*y - s.height).abs() < 0.05 {
                    exact_matches += 1;
                }
            }
            let ratio = (exact_matches as f32) / (positions.len() as f32);
            assert!(
                ratio >= min_exact_ratio,
                "{map}: only {exact_matches}/{} ({:.1}%) objects within 0.05m of terrain height",
                positions.len(),
                ratio * 100.0
            );
        }
    }
}
