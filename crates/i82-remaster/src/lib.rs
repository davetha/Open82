//! Builds higher-detail display models from the original meshes and textures.
//!
//! Everything here is visual only. The simulation keeps reading the original files, so a
//! generated model must never be handed to collision, damage or netcode.

pub mod building;
pub mod cache;
pub mod car;
pub mod mesh;
pub mod paint;
pub mod ped;
pub mod wheel;

use serde::{Deserialize, Serialize};

/// Part of every cache key. Bump it whenever any generator's output changes.
pub const GENERATOR_VERSION: u32 = 4;

#[derive(Debug, thiserror::Error)]
pub enum RemasterError {
    #[error("missing source file {0}")]
    Missing(String),
    #[error("{0}")]
    Unsuitable(String),
    #[error(transparent)]
    Format(#[from] i82_formats::FormatError),
    #[error("cache: {0}")]
    Io(#[from] std::io::Error),
    #[error("cache header: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, RemasterError>;

/// What a generated surface is made of. The renderer picks the material from this.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    /// Shows its original SBX material unchanged.
    #[default]
    Original,
    Paint,
    Glass,
    Trim,
    /// Dark inside of a wheel arch.
    Liner,
    Rim,
    Tyre,
    /// Building wall with generated maps.
    Wall,
    /// Window glass. `tint` is how bright the room behind it is.
    Pane,
    /// Skin and clothes of a person.
    Body,
    /// Plain painted or stone detail in the color `tint`.
    Frame,
}

/// Game axes: +X left, +Y up, +Z forward, meters. Triangles are counter-clockwise from outside.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub name: String,
    /// Original node whose local frame the vertices are in. `None` means model space.
    pub node: Option<u32>,
    pub kind: Kind,
    /// Original SBX material.
    pub material: u16,
    /// sRGB multiplier. Only some kinds use it.
    pub tint: [u8; 3],
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub skin: Option<Skin>,
}

/// Binds vertices (model space, in the pose of `inverse_bind`) to the original rig's own nodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skin {
    pub nodes: Vec<u32>,
    /// Column-major, one per node.
    pub inverse_bind: Vec<[f32; 16]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Color textures are sRGB; normal and ORM maps are linear.
    pub srgb: bool,
    pub rgba8: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Model {
    pub parts: Vec<Part>,
    pub textures: Vec<Texture>,
}

impl Model {
    pub fn triangle_count(&self) -> usize {
        self.parts.iter().map(|p| p.indices.len() / 3).sum()
    }

    /// Rejects anything the renderer could not draw, so a bad generation falls back visibly.
    pub fn validate(&self) -> Result<()> {
        let bad = |what: &str, name: &str| {
            Err(RemasterError::Unsuitable(format!(
                "generated model: {what} in {name}"
            )))
        };
        if self.parts.is_empty() && self.textures.is_empty() {
            return bad("nothing", "model");
        }
        for p in &self.parts {
            let n = p.positions.len();
            if n == 0 || p.indices.is_empty() || !p.indices.len().is_multiple_of(3) {
                return bad("empty mesh", &p.name);
            }
            if p.normals.len() != n || p.uvs.len() != n {
                return bad("attribute length mismatch", &p.name);
            }
            if p.indices.iter().any(|&i| i as usize >= n) {
                return bad("index out of range", &p.name);
            }
            if !p.positions.iter().flatten().all(|v| v.is_finite())
                || !p.normals.iter().flatten().all(|v| v.is_finite())
                || !p.uvs.iter().flatten().all(|v| v.is_finite())
            {
                return bad("non-finite vertex", &p.name);
            }
            if let Some(s) = &p.skin
                && (s.joints.len() != n
                    || s.weights.len() != n
                    || s.inverse_bind.len() != s.nodes.len()
                    || !s.inverse_bind.iter().flatten().all(|v| v.is_finite())
                    || s.joints
                        .iter()
                        .flatten()
                        .any(|&j| j as usize >= s.nodes.len()))
            {
                return bad("bad skin", &p.name);
            }
        }
        for t in &self.textures {
            if t.rgba8.len() != t.width as usize * t.height as usize * 4 || t.rgba8.is_empty() {
                return bad("bad texture size", &t.name);
            }
        }
        Ok(())
    }
}
