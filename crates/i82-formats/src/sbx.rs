use glam::Mat4;
use serde::Serialize;

use crate::{FormatError, Result};

const FORMAT_NAME: &str = "sbx";

pub const MIN_VERSION: u32 = 3;
pub const MAX_VERSION: u32 = 9;

pub const HEADER_FLAG_NODE_ANIM: u32 = 0x01;
pub const HEADER_FLAG_MATERIAL_ANIM: u32 = 0x02;
pub const HEADER_FLAG_VERTEX_MORPH: u32 = 0x04;

pub const MAT_FLAG_ALPHA_TEST: u32 = 0x0000_0001;
pub const MAT_FLAG_TWO_SIDED: u32 = 0x0000_0004;
pub const MAT_FLAG_ADDITIVE: u32 = 0x0000_0100;
pub const MAT_FLAG_CLAMP: u32 = 0x0000_0200;
pub const MAT_FLAG_ENV_MAP: u32 = 0x0000_0800;
pub const MAT_FLAG_UNLIT: u32 = 0x0008_0000;

#[derive(Debug, Clone, Serialize)]
pub struct SbxModel {
    pub version: u32,
    pub header_flags: u32,
    pub materials: Vec<SbxMaterial>,
    pub nodes: Vec<SbxNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxMaterial {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub specular: [f32; 3],
    pub power: f32,
    pub reflectivity: f32,
    pub texture_name: Option<String>,
    pub flags: u32,
    pub uv_animations: Vec<SbxMaterialAnim>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxMaterialAnim {
    pub id: u32,
    pub param1: f32,
    pub param2: f32,
    pub keyframes: Vec<SbxMaterialAnimKey>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxMaterialAnimKey {
    pub time: f32,
    pub value: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxNode {
    pub name: String,
    pub parent: Option<usize>,
    pub next_sibling: Option<usize>,
    pub first_child: Option<usize>,
    /// Direct3D row-vector 4x4 local transform (rows 0..2 = basis axes, row 3 = `[tx, ty, tz, 1.0]`).
    pub local_transform: [[f32; 4]; 4],
    pub mesh: Option<SbxMesh>,
    pub bsp: Option<SbxBspTree>,
    pub animations: Vec<SbxNodeAnim>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxMesh {
    pub vertices: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub vertex_colors: Vec<[u8; 3]>,
    pub faces: Vec<SbxFace>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxFace {
    pub material_index: u16,
    pub vertex_indices: [u16; 3],
    pub normal_indices: [u16; 3],
    pub uv_indices: [u32; 3],
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxBspTree {
    pub nodes: Vec<SbxBspNode>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxBspNode {
    pub front: Option<usize>,
    pub back: Option<usize>,
    pub face_indices: Vec<u16>,
}

#[derive(Debug, Clone, Serialize)]
pub enum SbxNodeAnim {
    Transform {
        id: u32,
        duration: f32,
        rotations: Vec<SbxQuatKey>,
        positions: Vec<SbxVec3Key>,
        scales: Vec<SbxVec3Key>,
    },
    VertexMorph {
        id: u32,
        duration: f32,
        frames: Vec<SbxMorphFrame>,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxQuatKey {
    pub time: f32,
    pub value: [f32; 4],
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxVec3Key {
    pub time: f32,
    pub value: [f32; 3],
}

#[derive(Debug, Clone, Serialize)]
pub struct SbxMorphFrame {
    pub time: f32,
    pub vertices: Vec<[f32; 3]>,
}

impl SbxMesh {
    pub fn triangulate(&self) -> Vec<u32> {
        let mut indices = Vec::with_capacity(self.faces.len() * 3);
        for face in &self.faces {
            indices.push(u32::from(face.vertex_indices[0]));
            indices.push(u32::from(face.vertex_indices[1]));
            indices.push(u32::from(face.vertex_indices[2]));
        }
        indices
    }

    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let mut iter = self.vertices.iter();
        let first = *iter.next()?;
        let mut min = first;
        let mut max = first;
        for v in iter {
            for axis in 0..3 {
                if v[axis] < min[axis] {
                    min[axis] = v[axis];
                }
                if v[axis] > max[axis] {
                    max[axis] = v[axis];
                }
            }
        }
        Some((min, max))
    }
}

impl SbxModel {
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut cur = Reader::new(data);

        let version = cur.read_u32()?;
        if !(MIN_VERSION..=MAX_VERSION).contains(&version) {
            return Err(FormatError::UnsupportedVersion {
                format: FORMAT_NAME,
                version,
            });
        }

        let num_materials = cur.read_u32()? as usize;
        let num_nodes = cur.read_u32()? as usize;
        let header_flags = if version >= 5 { cur.read_u32()? } else { 0 };

        let mut materials = Vec::with_capacity(num_materials.min(1024));
        for _ in 0..num_materials {
            materials.push(parse_material(&mut cur, version)?);
        }

        let mut nodes = Vec::with_capacity(num_nodes.min(4096));
        let is_morph = (header_flags & HEADER_FLAG_VERTEX_MORPH) != 0;
        for node_idx in 0..num_nodes {
            nodes.push(parse_node(
                &mut cur,
                version,
                is_morph,
                num_materials,
                num_nodes,
                node_idx,
            )?);
        }

        if cur.remaining() != 0 {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "trailing bytes after parsing {} nodes: {} bytes remaining at offset {}",
                    num_nodes,
                    cur.remaining(),
                    cur.offset()
                ),
            });
        }

        Ok(Self {
            version,
            header_flags,
            materials,
            nodes,
        })
    }

    /// Composes local transforms along the scene-graph ancestor chain (`first_child`/`next_sibling`
    /// with `parent` fallback) into a column-major `glam::Mat4` matching D3D row-vector order.
    pub fn world_transform(&self, node_idx: usize) -> Mat4 {
        if node_idx >= self.nodes.len() {
            return Mat4::IDENTITY;
        }

        let scene_parents = self.scene_graph_parents();
        let mut world = Mat4::IDENTITY;
        let mut cur = Some(node_idx);
        let mut visited = vec![false; self.nodes.len()];

        while let Some(idx) = cur {
            if idx >= self.nodes.len() || visited[idx] {
                break;
            }
            visited[idx] = true;
            let local = Mat4::from_cols_array_2d(&self.nodes[idx].local_transform);
            world = local * world;
            cur = scene_parents[idx].or(self.nodes[idx].parent);
        }

        world
    }

    pub fn find_node(&self, name_ci: &str) -> Option<usize> {
        self.nodes
            .iter()
            .position(|node| node.name.eq_ignore_ascii_case(name_ci))
    }

    pub fn referenced_textures(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for mat in &self.materials {
            if let Some(tex) = &mat.texture_name
                && !out.iter().any(|seen| seen.eq_ignore_ascii_case(tex))
            {
                out.push(tex.clone());
            }
        }
        out
    }

    pub fn total_vertices(&self) -> usize {
        self.nodes
            .iter()
            .filter_map(|n| n.mesh.as_ref())
            .map(|m| m.vertices.len())
            .sum()
    }

    pub fn total_triangles(&self) -> usize {
        self.nodes
            .iter()
            .filter_map(|n| n.mesh.as_ref())
            .map(|m| m.faces.len())
            .sum()
    }

    pub fn has_bsp(&self) -> bool {
        self.nodes.iter().any(|n| n.bsp.is_some())
    }

    pub fn total_bsp_nodes(&self) -> usize {
        self.nodes
            .iter()
            .filter_map(|n| n.bsp.as_ref())
            .map(|b| b.nodes.len())
            .sum()
    }

    pub fn children(&self, node_idx: usize) -> Vec<usize> {
        let mut result = Vec::new();
        let Some(node) = self.nodes.get(node_idx) else {
            return result;
        };
        let mut cur = node.first_child;
        let mut visited = vec![false; self.nodes.len()];
        while let Some(idx) = cur {
            if idx >= self.nodes.len() || visited[idx] {
                break;
            }
            visited[idx] = true;
            result.push(idx);
            cur = self.nodes[idx].next_sibling;
        }
        result
    }

    pub fn scene_graph_parents(&self) -> Vec<Option<usize>> {
        let mut parents = vec![None; self.nodes.len()];
        for (parent_idx, node) in self.nodes.iter().enumerate() {
            let mut cur = node.first_child;
            let mut steps = 0;
            while let Some(child_idx) = cur {
                if child_idx >= self.nodes.len() || steps >= self.nodes.len() {
                    break;
                }
                if parents[child_idx].is_none() {
                    parents[child_idx] = Some(parent_idx);
                }
                cur = self.nodes[child_idx].next_sibling;
                steps += 1;
            }
        }
        parents
    }
}

fn parse_material(cur: &mut Reader<'_>, version: u32) -> Result<SbxMaterial> {
    let ambient = cur.read_vec3_finite("material ambient")?;
    let diffuse = cur.read_vec3_finite("material diffuse")?;
    let specular = cur.read_vec3_finite("material specular")?;
    let power = cur.read_f32_finite("material power")?;
    let reflectivity = if version >= 6 {
        cur.read_f32_finite("material reflectivity")?
    } else {
        0.0
    };

    let raw_tex = cur.read_cstr()?;
    let trimmed = raw_tex.trim();
    let texture_name = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };

    let flags = cur.read_u32()?;

    let mut uv_animations = Vec::new();
    if version >= 4 {
        let num_uv_anims = cur.read_u32()? as usize;
        uv_animations.reserve(num_uv_anims.min(64));
        for _ in 0..num_uv_anims {
            let id = cur.read_u32()?;
            let param1 = cur.read_f32_finite("material anim param1")?;
            let param2 = cur.read_f32_finite("material anim param2")?;
            let num_keys = cur.read_nonneg_i16("material anim keyframe count")?;
            let mut keyframes = Vec::with_capacity(num_keys);
            for _ in 0..num_keys {
                let time = cur.read_f32_finite("material anim key time")?;
                let value = cur.read_vec4_finite("material anim key value")?;
                keyframes.push(SbxMaterialAnimKey { time, value });
            }
            uv_animations.push(SbxMaterialAnim {
                id,
                param1,
                param2,
                keyframes,
            });
        }
    }

    Ok(SbxMaterial {
        ambient,
        diffuse,
        specular,
        power,
        reflectivity,
        texture_name,
        flags,
        uv_animations,
    })
}

fn parse_node(
    cur: &mut Reader<'_>,
    version: u32,
    is_morph: bool,
    num_materials: usize,
    num_nodes: usize,
    node_idx: usize,
) -> Result<SbxNode> {
    let name = cur.read_cstr()?;
    let parent = cur.read_opt_index("node parent", num_nodes)?;
    let next_sibling = cur.read_opt_index("node next_sibling", num_nodes)?;
    let first_child = cur.read_opt_index("node first_child", num_nodes)?;

    let mut local_transform = [[0.0f32; 4]; 4];
    for row in &mut local_transform {
        *row = cur.read_vec4_finite("node local_transform")?;
    }

    let num_vertices = cur.read_nonneg_i16("node vertex count")?;
    let num_normals = cur.read_nonneg_i16("node normal count")?;
    let num_uvs = cur.read_nonneg_i16("node uv count")?;
    let num_vertex_colors = if version >= 9 {
        cur.read_nonneg_i16("node vertex color count")?
    } else {
        0
    };
    let num_faces = cur.read_nonneg_i16("node face count")?;
    let num_bsp_nodes = if version >= 8 {
        cur.read_nonneg_i16("node bsp node count")?
    } else {
        0
    };
    let num_animations = cur.read_nonneg_i16("node animation count")?;

    let mut vertices = Vec::with_capacity(num_vertices);
    for _ in 0..num_vertices {
        vertices.push(cur.read_vec3_finite("mesh vertex")?);
    }

    let mut normals = Vec::with_capacity(num_normals);
    for _ in 0..num_normals {
        normals.push(cur.read_vec3_finite("mesh normal")?);
    }

    let mut uvs = Vec::with_capacity(num_uvs);
    for _ in 0..num_uvs {
        uvs.push(cur.read_vec2_finite("mesh uv")?);
    }

    let mut vertex_colors = Vec::with_capacity(num_vertex_colors);
    for _ in 0..num_vertex_colors {
        vertex_colors.push(cur.read_rgb()?);
    }

    let mut faces = Vec::with_capacity(num_faces);
    for face_idx in 0..num_faces {
        let raw_mat = cur.read_i16()?;
        if raw_mat < 0 || (raw_mat as usize) >= num_materials {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "node {} ({:?}) face {} has out-of-range material index {} (materials: {})",
                    node_idx, name, face_idx, raw_mat, num_materials
                ),
            });
        }
        let v0 = cur.read_u16()?;
        let v1 = cur.read_u16()?;
        let v2 = cur.read_u16()?;
        let vertex_indices = [v0, v1, v2];
        for &vi in &vertex_indices {
            if usize::from(vi) >= vertices.len() {
                return Err(FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!(
                        "node {} ({:?}) face {} has out-of-range vertex index {} (vertices: {})",
                        node_idx,
                        name,
                        face_idx,
                        vi,
                        vertices.len()
                    ),
                });
            }
            if !normals.is_empty() && usize::from(vi) >= normals.len() {
                return Err(FormatError::Parse {
                    format: FORMAT_NAME,
                    message: format!(
                        "node {} ({:?}) face {} has out-of-range normal index {} (normals: {})",
                        node_idx,
                        name,
                        face_idx,
                        vi,
                        normals.len()
                    ),
                });
            }
        }
        let base_uv = (face_idx as u32) * 3;
        let uv_indices = [base_uv, base_uv + 1, base_uv + 2];
        if !uvs.is_empty() && (base_uv as usize + 2) >= uvs.len() {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "node {} ({:?}) face {} requires UV index {} (uvs: {})",
                    node_idx,
                    name,
                    face_idx,
                    base_uv + 2,
                    uvs.len()
                ),
            });
        }
        faces.push(SbxFace {
            material_index: raw_mat as u16,
            vertex_indices,
            normal_indices: vertex_indices,
            uv_indices,
        });
    }

    let bsp = if num_bsp_nodes > 0 {
        let mut bsp_nodes = Vec::with_capacity(num_bsp_nodes);
        for bsp_idx in 0..num_bsp_nodes {
            let front = cur.read_opt_index("bsp front child", num_bsp_nodes)?;
            let back = cur.read_opt_index("bsp back child", num_bsp_nodes)?;
            let count = cur.read_nonneg_i16("bsp face index count")?;
            let mut face_indices = Vec::with_capacity(count);
            for _ in 0..count {
                let fi = cur.read_i16()?;
                if fi < 0 || (fi as usize) >= num_faces {
                    return Err(FormatError::Parse {
                        format: FORMAT_NAME,
                        message: format!(
                            "node {} ({:?}) bsp[{}] has out-of-range face index {} (faces: {})",
                            node_idx, name, bsp_idx, fi, num_faces
                        ),
                    });
                }
                face_indices.push(fi as u16);
            }
            bsp_nodes.push(SbxBspNode {
                front,
                back,
                face_indices,
            });
        }
        Some(SbxBspTree { nodes: bsp_nodes })
    } else {
        None
    };

    let mut animations = Vec::with_capacity(num_animations);
    for _ in 0..num_animations {
        if is_morph {
            let id = cur.read_u32()?;
            let duration = cur.read_f32_finite("morph anim duration")?;
            let num_frames = cur.read_nonneg_i16("morph anim frame count")?;
            let mut frames = Vec::with_capacity(num_frames);
            for _ in 0..num_frames {
                let time = cur.read_f32_finite("morph frame time")?;
                let frame_verts = cur.read_u32()? as usize;
                let mut verts = Vec::with_capacity(frame_verts.min(65536));
                for _ in 0..frame_verts {
                    verts.push(cur.read_vec3_finite("morph frame vertex")?);
                }
                frames.push(SbxMorphFrame {
                    time,
                    vertices: verts,
                });
            }
            animations.push(SbxNodeAnim::VertexMorph {
                id,
                duration,
                frames,
            });
        } else {
            let id = cur.read_u32()?;
            let duration = cur.read_f32_finite("node anim duration")?;
            let num_rot = cur.read_nonneg_i16("node anim rotation count")?;
            let num_scale = cur.read_nonneg_i16("node anim scale count")?;
            let num_pos = cur.read_nonneg_i16("node anim position count")?;

            // i82sim.dll (0x1013e78c) skips reading key arrays unless all three counts are non-zero.
            let (rotations, positions, scales) = if num_rot > 0 && num_scale > 0 && num_pos > 0 {
                let mut rotations = Vec::with_capacity(num_rot);
                for _ in 0..num_rot {
                    let time = cur.read_f32_finite("rot key time")?;
                    let value = cur.read_vec4_finite("rot key quat")?;
                    rotations.push(SbxQuatKey { time, value });
                }
                let mut scales = Vec::with_capacity(num_scale);
                for _ in 0..num_scale {
                    let time = cur.read_f32_finite("scale key time")?;
                    let value = cur.read_vec3_finite("scale key vec3")?;
                    scales.push(SbxVec3Key { time, value });
                }
                let mut positions = Vec::with_capacity(num_pos);
                for _ in 0..num_pos {
                    let time = cur.read_f32_finite("pos key time")?;
                    let value = cur.read_vec3_finite("pos key vec3")?;
                    positions.push(SbxVec3Key { time, value });
                }
                (rotations, positions, scales)
            } else {
                (Vec::new(), Vec::new(), Vec::new())
            };

            animations.push(SbxNodeAnim::Transform {
                id,
                duration,
                rotations,
                positions,
                scales,
            });
        }
    }

    let has_geometry = !vertices.is_empty()
        || !normals.is_empty()
        || !uvs.is_empty()
        || !vertex_colors.is_empty()
        || !faces.is_empty();

    let mesh = if has_geometry {
        Some(SbxMesh {
            vertices,
            normals,
            uvs,
            vertex_colors,
            faces,
        })
    } else {
        None
    };

    Ok(SbxNode {
        name,
        parent,
        next_sibling,
        first_child,
        local_transform,
        mesh,
        bsp,
        animations,
    })
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn offset(&self) -> usize {
        self.pos
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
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

    fn read_u16(&mut self) -> Result<u16> {
        let b = self.read_bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn read_i16(&mut self) -> Result<i16> {
        let b = self.read_bytes(2)?;
        Ok(i16::from_le_bytes([b[0], b[1]]))
    }

    fn read_u32(&mut self) -> Result<u32> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_f32_finite(&mut self, field: &str) -> Result<f32> {
        let offset = self.pos;
        let b = self.read_bytes(4)?;
        let val = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if !val.is_finite() {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!("non-finite float ({val}) in {field} at offset {offset}"),
            });
        }
        Ok(val)
    }

    fn read_vec2_finite(&mut self, field: &str) -> Result<[f32; 2]> {
        Ok([self.read_f32_finite(field)?, self.read_f32_finite(field)?])
    }

    fn read_vec3_finite(&mut self, field: &str) -> Result<[f32; 3]> {
        Ok([
            self.read_f32_finite(field)?,
            self.read_f32_finite(field)?,
            self.read_f32_finite(field)?,
        ])
    }

    fn read_vec4_finite(&mut self, field: &str) -> Result<[f32; 4]> {
        Ok([
            self.read_f32_finite(field)?,
            self.read_f32_finite(field)?,
            self.read_f32_finite(field)?,
            self.read_f32_finite(field)?,
        ])
    }

    fn read_rgb(&mut self) -> Result<[u8; 3]> {
        let b = self.read_bytes(3)?;
        Ok([b[0], b[1], b[2]])
    }

    fn read_nonneg_i16(&mut self, field: &str) -> Result<usize> {
        let offset = self.pos;
        let val = self.read_i16()?;
        if val < 0 {
            return Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!("negative {field} ({val}) at offset {offset}"),
            });
        }
        Ok(val as usize)
    }

    fn read_opt_index(&mut self, field: &str, limit: usize) -> Result<Option<usize>> {
        let offset = self.pos;
        let raw = self.read_i16()?;
        if raw == -1 {
            Ok(None)
        } else if raw >= 0 && (raw as usize) < limit {
            Ok(Some(raw as usize))
        } else {
            Err(FormatError::Parse {
                format: FORMAT_NAME,
                message: format!(
                    "out-of-range {field} index {raw} (limit {limit}) at offset {offset}"
                ),
            })
        }
    }

    fn read_cstr(&mut self) -> Result<String> {
        let start = self.pos;
        let rel_end =
            self.data[start..]
                .iter()
                .position(|&b| b == 0)
                .ok_or(FormatError::UnexpectedEof {
                    offset: start,
                    needed: 1,
                    len: self.data.len(),
                })?;
        let raw = &self.data[start..start + rel_end];
        self.pos = start + rel_end + 1;
        Ok(String::from_utf8_lossy(raw).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    fn zfs_path() -> PathBuf {
        let cwd = Path::new(".game-data/i82/i82.zfs");
        if cwd.exists() {
            return cwd.to_path_buf();
        }
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82/i82.zfs")
    }

    fn read_zfs_sbx_entries(path: &Path) -> BTreeMap<String, Vec<u8>> {
        let archive = fs::read(path).expect("read i82.zfs");
        assert!(archive.len() >= 28 && &archive[0..4] == b"ZFS3");
        let files_per_block = u32::from_le_bytes(archive[12..16].try_into().unwrap()) as usize;
        let mut block_offset = u32::from_le_bytes(archive[24..28].try_into().unwrap()) as usize;

        let mut out = BTreeMap::new();
        while block_offset != 0 {
            let next_offset =
                u32::from_le_bytes(archive[block_offset..block_offset + 4].try_into().unwrap())
                    as usize;
            let mut rec_pos = block_offset + 4;
            for _ in 0..files_per_block {
                if rec_pos + 36 > archive.len() {
                    break;
                }
                let rec = &archive[rec_pos..rec_pos + 36];
                rec_pos += 36;
                if rec[0] == 0 {
                    continue;
                }
                let name_end = rec[..16].iter().position(|&b| b == 0).unwrap_or(16);
                let name = String::from_utf8_lossy(&rec[..name_end]).to_ascii_lowercase();
                if !name.ends_with(".sbx") {
                    continue;
                }
                let offset = u32::from_le_bytes(rec[16..20].try_into().unwrap()) as usize;
                let size = u32::from_le_bytes(rec[24..28].try_into().unwrap()) as usize;
                out.insert(name, archive[offset..offset + size].to_vec());
            }
            block_offset = next_offset;
        }
        out
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn parse_all_corpus_sbx_files_zero_errors_exact_eof() {
        let path = zfs_path();
        assert!(
            path.exists(),
            "missing corpus archive at {}",
            path.display()
        );
        let sbx_files = read_zfs_sbx_entries(&path);
        assert_eq!(
            sbx_files.len(),
            608,
            "expected all 608 .sbx files in i82.zfs"
        );

        let mut version_counts: BTreeMap<u32, usize> = BTreeMap::new();
        let mut total_meshes = 0usize;
        let mut total_bsp_models = 0usize;
        let mut total_morph_models = 0usize;
        let mut total_uv_anim_models = 0usize;
        let mut total_vcol_models = 0usize;

        for (name, bytes) in &sbx_files {
            let model = SbxModel::parse(bytes)
                .unwrap_or_else(|e| panic!("failed to parse {name} ({} bytes): {e}", bytes.len()));

            *version_counts.entry(model.version).or_insert(0) += 1;
            if model.has_bsp() {
                total_bsp_models += 1;
            }
            if model.materials.iter().any(|m| !m.uv_animations.is_empty()) {
                total_uv_anim_models += 1;
            }
            if model.nodes.iter().any(|n| {
                n.animations
                    .iter()
                    .any(|a| matches!(a, SbxNodeAnim::VertexMorph { .. }))
            }) {
                total_morph_models += 1;
            }
            if model
                .nodes
                .iter()
                .any(|n| n.mesh.as_ref().is_some_and(|m| !m.vertex_colors.is_empty()))
            {
                total_vcol_models += 1;
            }

            for (ni, node) in model.nodes.iter().enumerate() {
                let world = model.world_transform(ni);
                assert!(
                    world.is_finite(),
                    "{name}: non-finite world_transform on node {ni} ({})",
                    node.name
                );

                if let Some(mesh) = &node.mesh {
                    total_meshes += 1;
                    let tris = mesh.triangulate();
                    assert_eq!(tris.len(), mesh.faces.len() * 3);
                    for &idx in &tris {
                        assert!((idx as usize) < mesh.vertices.len());
                    }
                    for face in &mesh.faces {
                        assert!(usize::from(face.material_index) < model.materials.len());
                        for &n_idx in &face.normal_indices {
                            if !mesh.normals.is_empty() {
                                assert!(usize::from(n_idx) < mesh.normals.len());
                            }
                        }
                        for &u_idx in &face.uv_indices {
                            if !mesh.uvs.is_empty() {
                                assert!((u_idx as usize) < mesh.uvs.len());
                            }
                        }
                    }
                    for v in &mesh.vertices {
                        assert!(v.iter().all(|c| c.is_finite()));
                    }
                    for n in &mesh.normals {
                        assert!(n.iter().all(|c| c.is_finite()));
                    }
                    for uv in &mesh.uvs {
                        assert!(uv.iter().all(|c| c.is_finite()));
                    }
                }

                if let Some(bsp) = &node.bsp {
                    let face_count = node.mesh.as_ref().map_or(0, |m| m.faces.len());
                    for bn in &bsp.nodes {
                        if let Some(f) = bn.front {
                            assert!(f < bsp.nodes.len());
                        }
                        if let Some(b) = bn.back {
                            assert!(b < bsp.nodes.len());
                        }
                        for &fi in &bn.face_indices {
                            assert!(usize::from(fi) < face_count);
                        }
                    }
                }
            }
        }

        assert_eq!(version_counts.get(&3), Some(&20));
        assert_eq!(version_counts.get(&6), Some(&70));
        assert_eq!(version_counts.get(&7), Some(&7));
        assert_eq!(version_counts.get(&8), Some(&242));
        assert_eq!(version_counts.get(&9), Some(&269));
        assert_eq!(total_bsp_models, 499);
        assert_eq!(total_morph_models, 1);
        assert_eq!(total_uv_anim_models, 30);
        assert_eq!(total_vcol_models, 136);
        assert!(total_meshes > 0);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn structural_checks_key_models() {
        let sbx_files = read_zfs_sbx_entries(&zfs_path());

        let colightn = SbxModel::parse(&sbx_files["colightn.sbx"]).unwrap();
        assert_eq!(colightn.version, 9);
        assert_eq!(colightn.header_flags, 0);
        assert_eq!(colightn.materials.len(), 4);
        assert_eq!(colightn.nodes.len(), 51);
        for required in ["ROOT", "H_LOD1", "H_HULK", "H_WHEELS", "H_WEAPONS", "H_POV"] {
            assert!(
                colightn.find_node(required).is_some(),
                "colightn.sbx missing node {required}"
            );
        }
        let pov_idx = colightn.find_node("h_pov").unwrap();
        let pov_pos = colightn.world_transform(pov_idx).w_axis;
        assert!((pov_pos.x - 0.415).abs() < 0.01);
        assert!((pov_pos.y - 1.277).abs() < 0.01);
        assert!((pov_pos.z - 0.077).abs() < 0.01);
        assert_eq!(
            colightn.referenced_textures(),
            vec!["colightn.tga", "carhulk.bmp", "cunder01.bmp"]
        );
        assert!(colightn.total_vertices() > 0);
        assert!(colightn.total_triangles() > 0);

        let potato = SbxModel::parse(&sbx_files["a_potato.sbx"]).unwrap();
        assert_eq!(potato.version, 9);
        assert_eq!(potato.materials.len(), 1);
        assert_eq!(potato.nodes.len(), 7);
        assert_eq!(potato.referenced_textures(), vec!["a_vaptoe.bmp"]);
        assert!(potato.has_bsp());
        assert!(potato.find_node("Potatoe").is_some());

        let tndr = SbxModel::parse(&sbx_files["aa49tndr.sbx"]).unwrap();
        assert_eq!(tndr.version, 8);
        assert_eq!(tndr.header_flags, HEADER_FLAG_NODE_ANIM);
        assert_eq!(tndr.materials.len(), 3);
        assert_eq!(tndr.nodes.len(), 12);
        assert!(tndr.has_bsp());
        assert_eq!(tndr.total_bsp_nodes(), 31);
        let dr1 = &tndr.nodes[tndr.find_node("dr1").unwrap()];
        assert_eq!(dr1.bsp.as_ref().unwrap().nodes.len(), 9);
        assert_eq!(dr1.animations.len(), 1);

        let contra = SbxModel::parse(&sbx_files["contra.sbx"]).unwrap();
        assert_eq!(contra.version, 8);
        assert_eq!(contra.materials.len(), 3);
        assert_eq!(contra.nodes.len(), 79);
        let head_idx = contra.find_node("HEAD").unwrap();
        let head_y = contra.world_transform(head_idx).w_axis.y;
        assert!(
            (1.5..=2.0).contains(&head_y),
            "expected human head height ~1.7m, got {head_y}"
        );
        assert_eq!(contra.nodes[0].animations.len(), 28);

        let swl = SbxModel::parse(&sbx_files["a_49swl1.sbx"]).unwrap();
        assert_eq!(swl.version, 8);
        assert_eq!(swl.header_flags, HEADER_FLAG_VERTEX_MORPH);
        assert_eq!(swl.nodes.len(), 1);
        match &swl.nodes[0].animations[0] {
            SbxNodeAnim::VertexMorph { frames, .. } => {
                assert_eq!(frames.len(), 60);
                assert_eq!(frames[0].vertices.len(), 146);
            }
            other => panic!("expected VertexMorph, got {other:?}"),
        }

        let garmor = SbxModel::parse(&sbx_files["garmor.sbx"]).unwrap();
        assert_eq!(garmor.version, 3);
        assert_eq!(garmor.header_flags, 0);
        assert_eq!(garmor.materials.len(), 2);
        assert_eq!(garmor.nodes.len(), 15);
        assert!(!garmor.has_bsp());

        let mindrl = SbxModel::parse(&sbx_files["cxmindrl.sbx"]).unwrap();
        assert_eq!(mindrl.version, 9);
        assert_eq!(
            mindrl.header_flags,
            HEADER_FLAG_NODE_ANIM | HEADER_FLAG_MATERIAL_ANIM
        );
        assert!(mindrl.materials.iter().any(|m| !m.uv_animations.is_empty()));
    }

    #[test]
    fn rejects_invalid_and_trailing_data() {
        let mut bad_ver = Vec::new();
        bad_ver.extend_from_slice(&2u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        bad_ver.extend_from_slice(&0u32.to_le_bytes());
        assert!(matches!(
            SbxModel::parse(&bad_ver),
            Err(FormatError::UnsupportedVersion {
                format: "sbx",
                version: 2
            })
        ));

        let mut minimal = Vec::new();
        minimal.extend_from_slice(&9u32.to_le_bytes());
        minimal.extend_from_slice(&0u32.to_le_bytes());
        minimal.extend_from_slice(&0u32.to_le_bytes());
        minimal.extend_from_slice(&0u32.to_le_bytes());
        assert!(SbxModel::parse(&minimal).is_ok());

        let mut with_trailing = minimal.clone();
        with_trailing.push(0xAA);
        assert!(matches!(
            SbxModel::parse(&with_trailing),
            Err(FormatError::Parse { format: "sbx", .. })
        ));

        assert!(matches!(
            SbxModel::parse(&minimal[..8]),
            Err(FormatError::UnexpectedEof { .. })
        ));
    }
}
