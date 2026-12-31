//! One-file cache in the player's cache folder: magic, JSON header, then raw arrays.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::{Kind, Model, Part, RemasterError, Result, Skin, Texture};

const MAGIC: &[u8; 8] = b"I82RMST4";

#[derive(Serialize, Deserialize)]
struct Header {
    parts: Vec<PartHeader>,
    textures: Vec<TextureHeader>,
}

#[derive(Serialize, Deserialize)]
struct PartHeader {
    name: String,
    node: Option<u32>,
    kind: Kind,
    material: u16,
    tint: [u8; 3],
    vertices: usize,
    indices: usize,
    joint_nodes: Option<Vec<u32>>,
    inverse_bind: Vec<[f32; 16]>,
}

#[derive(Serialize, Deserialize)]
struct TextureHeader {
    name: String,
    width: u32,
    height: u32,
    srgb: bool,
}

/// `$XDG_CACHE_HOME/open82/remaster`, or the platform's equivalent.
pub fn default_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| {
            let home = PathBuf::from(std::env::var_os("HOME")?);
            Some(if cfg!(target_os = "macos") {
                home.join("Library/Caches")
            } else {
                home.join(".cache")
            })
        })?;
    Some(base.join("open82").join("remaster"))
}

/// Loads `key` from `dir`, or runs `build` and stores its result.
///
/// An unreadable cache file is rebuilt; a failed write is returned beside the model so the
/// caller can log it.
pub fn load_or_build(
    dir: &Path,
    key: &str,
    build: impl FnOnce() -> Result<Model>,
) -> Result<(Model, CacheOutcome)> {
    let path = dir.join(format!("{key}.i82r"));
    if let Ok(bytes) = std::fs::read(&path)
        && let Ok(bytes) = unpack(&bytes)
        && let Ok(model) = decode(&bytes)
    {
        // Marks it as used, so `prune` drops the models of levels nobody plays first.
        if let Ok(file) = std::fs::File::options().append(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        return Ok((model, CacheOutcome::Hit));
    }
    let model = build()?;
    model.validate()?;
    let outcome = match write(&path, &model) {
        Ok(()) => CacheOutcome::Built,
        Err(e) => CacheOutcome::NotStored(e.to_string()),
    };
    Ok((model, outcome))
}

/// Files and bytes removed by [`prune`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Pruned {
    pub outdated: usize,
    pub over_limit: usize,
    pub bytes: u64,
}

/// Deletes generated files without `tag` in their name (older generators), then the longest
/// unused ones until the folder is within `limit` bytes. Other files are left alone.
pub fn prune(dir: &Path, tag: &str, limit: u64) -> std::io::Result<Pruned> {
    let mut gone = Pruned::default();
    let mut kept = Vec::new();
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(gone),
        entries => entries?,
    };
    for entry in entries {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "i82r") {
            continue;
        }
        let info = std::fs::metadata(&path)?;
        let current = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().contains(tag));
        if current {
            kept.push((info.modified()?, info.len(), path));
        } else {
            std::fs::remove_file(&path)?;
            gone.outdated += 1;
            gone.bytes += info.len();
        }
    }
    kept.sort();
    let mut total: u64 = kept.iter().map(|k| k.1).sum();
    for (_, len, path) in kept {
        if total <= limit {
            break;
        }
        std::fs::remove_file(&path)?;
        total -= len;
        gone.over_limit += 1;
        gone.bytes += len;
    }
    Ok(gone)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheOutcome {
    Hit,
    Built,
    NotStored(String),
}

/// Generated maps shrink about tenfold, and one level needs hundreds of megabytes of them.
fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    out.write_all(bytes)?;
    Ok(out.finish()?)
}

fn unpack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::ZlibDecoder::new(bytes).read_to_end(&mut out)?;
    Ok(out)
}

fn write(path: &Path, model: &Model) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Rename so a crash or a second client never leaves a half-written file behind.
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    std::fs::write(&tmp, pack(&encode(model)?)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

pub fn encode(model: &Model) -> Result<Vec<u8>> {
    let header = Header {
        parts: model
            .parts
            .iter()
            .map(|p| PartHeader {
                name: p.name.clone(),
                node: p.node,
                kind: p.kind,
                material: p.material,
                tint: p.tint,
                vertices: p.positions.len(),
                indices: p.indices.len(),
                joint_nodes: p.skin.as_ref().map(|s| s.nodes.clone()),
                inverse_bind: p
                    .skin
                    .as_ref()
                    .map(|s| s.inverse_bind.clone())
                    .unwrap_or_default(),
            })
            .collect(),
        textures: model
            .textures
            .iter()
            .map(|t| TextureHeader {
                name: t.name.clone(),
                width: t.width,
                height: t.height,
                srgb: t.srgb,
            })
            .collect(),
    };
    let json = serde_json::to_vec(&header)?;
    let mut out = MAGIC.to_vec();
    out.extend((json.len() as u32).to_le_bytes());
    out.extend(json);
    let mut floats = |v: &mut dyn Iterator<Item = f32>| {
        for f in v {
            out.extend(f.to_le_bytes());
        }
    };
    for p in &model.parts {
        floats(&mut p.positions.iter().flatten().copied());
        floats(&mut p.normals.iter().flatten().copied());
        floats(&mut p.uvs.iter().flatten().copied());
        if let Some(s) = &p.skin {
            floats(&mut s.weights.iter().flatten().copied());
        }
    }
    for p in &model.parts {
        out.extend(p.indices.iter().flat_map(|i| i.to_le_bytes()));
        if let Some(s) = &p.skin {
            out.extend(s.joints.iter().flatten().flat_map(|j| j.to_le_bytes()));
        }
    }
    for t in &model.textures {
        out.extend(&t.rgba8);
    }
    Ok(out)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| RemasterError::Unsuitable("cache file is truncated".into()))?;
        self.0 = tail;
        Ok(head)
    }

    fn vecs<const N: usize>(&mut self, n: usize) -> Result<Vec<[f32; N]>> {
        let bytes = self.take(n * N * 4)?;
        let floats: Vec<f32> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        Ok(floats.as_chunks::<N>().0.to_vec())
    }
}

pub fn decode(bytes: &[u8]) -> Result<Model> {
    let mut r = Reader(bytes);
    if r.take(8)? != MAGIC {
        return Err(RemasterError::Unsuitable("not a remaster cache".into()));
    }
    let len = r.take(4)?;
    let len = u32::from_le_bytes([len[0], len[1], len[2], len[3]]) as usize;
    let header: Header = serde_json::from_slice(r.take(len)?)?;
    let mut parts = Vec::with_capacity(header.parts.len());
    for h in &header.parts {
        let n = h.vertices;
        parts.push(Part {
            name: h.name.clone(),
            node: h.node,
            kind: h.kind,
            material: h.material,
            tint: h.tint,
            positions: r.vecs(n)?,
            normals: r.vecs(n)?,
            uvs: r.vecs(n)?,
            indices: Vec::new(),
            skin: match &h.joint_nodes {
                Some(names) => Some(Skin {
                    nodes: names.clone(),
                    inverse_bind: h.inverse_bind.clone(),
                    joints: Vec::new(),
                    weights: r.vecs(n)?,
                }),
                None => None,
            },
        });
    }
    for (h, p) in header.parts.iter().zip(&mut parts) {
        p.indices = r
            .take(h.indices * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        if let Some(s) = &mut p.skin {
            s.joints = r
                .take(h.vertices * 8)?
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| std::array::from_fn(|i| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]])))
                .collect();
        }
    }
    let mut textures = Vec::with_capacity(header.textures.len());
    for t in header.textures {
        textures.push(Texture {
            rgba8: r.take(t.width as usize * t.height as usize * 4)?.to_vec(),
            name: t.name,
            width: t.width,
            height: t.height,
            srgb: t.srgb,
        });
    }
    let model = Model { parts, textures };
    model.validate()?;
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Model {
        Model {
            parts: vec![Part {
                name: "tri".into(),
                node: Some(3),
                kind: Kind::Glass,
                material: 0,
                tint: [9, 8, 7],
                positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: vec![[0.0, 0.0, 1.0]; 3],
                uvs: vec![[0.0; 2], [1.0, 0.0], [0.0, 1.0]],
                indices: vec![0, 1, 2],
                skin: Some(Skin {
                    nodes: vec![4, 5],
                    inverse_bind: vec![[0.1; 16]; 2],
                    joints: vec![[0, 1, 0, 0]; 3],
                    weights: vec![[0.25, 0.75, 0.0, 0.0]; 3],
                }),
            }],
            textures: vec![Texture {
                name: "t".into(),
                width: 1,
                height: 2,
                srgb: true,
                rgba8: vec![1, 2, 3, 4, 5, 6, 7, 8],
            }],
        }
    }

    #[test]
    fn a_model_survives_the_cache_and_truncation_is_an_error() {
        let model = sample();
        let bytes = encode(&model).unwrap();
        assert_eq!(decode(&bytes).unwrap(), model);
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
    }

    #[test]
    fn a_corrupt_cache_file_is_rebuilt_and_an_invalid_model_is_refused() {
        let dir = std::env::temp_dir().join(format!("i82r-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("k.i82r"), b"junk").unwrap();
        let (_, first) = load_or_build(&dir, "k", || Ok(sample())).unwrap();
        assert_eq!(first, CacheOutcome::Built);
        let (got, second) = load_or_build(&dir, "k", || panic!("must come from cache")).unwrap();
        assert_eq!((got, second), (sample(), CacheOutcome::Hit));
        let mut broken = sample();
        broken.parts[0].indices[0] = 9;
        assert!(load_or_build(&dir, "other", || Ok(broken)).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pruning_drops_old_generators_then_the_longest_unused() {
        let dir = std::env::temp_dir().join(format!("i82-prune-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, age) in [
            ("a-v1-x.i82r", 0),
            ("b-v2-x.i82r", 90),
            ("c-v2-x.i82r", 5),
            ("notes.txt", 99),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, [0; 100]).unwrap();
            let when = SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options()
                .append(true)
                .open(&path)
                .unwrap()
                .set_modified(when)
                .unwrap();
        }
        let gone = prune(&dir, "-v2-", 150).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            gone,
            Pruned {
                outdated: 1,
                over_limit: 1,
                bytes: 200
            }
        );
        assert_eq!(left, ["c-v2-x.i82r", "notes.txt"]);
    }
}
