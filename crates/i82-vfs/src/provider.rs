use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::lzb::decompress_lzb;
use crate::where_cfg::WhereConfig;
use crate::zfs::{ZfsArchive, ZfsEntry};

pub const STANDARD_ZFS_ARCHIVES: &[&str] = &[
    "Data/Shell/ui555.zfs",
    "Data/Shell/ui565.zfs",
    "i82.zfs",
    "mrm.zfs",
    "bmp.zfs",
    "tga.zfs",
    "wav.zfs",
];

const EXTRA_LOOSE_DIRS: &[&str] = &["MUSIC", "Bindings"];

#[derive(Debug, Error)]
pub enum VfsError {
    #[error("asset not found: {0}")]
    NotFound(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid ZFS archive: {0}")]
    InvalidZfs(String),
    #[error("unsupported compression: {0}")]
    UnsupportedCompression(String),
    #[error("invalid LZB stream: {0}")]
    InvalidLzb(String),
    #[error("invalid VFS root directory: {0}")]
    InvalidRoot(String),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("HTTP error: {0}")]
    Http(String),
}

pub type VfsResult<T> = Result<T, VfsError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfsEntryInfo {
    pub name: String,
    pub source: String,
    pub size: u64,
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VfsIndex {
    pub version: u32,
    pub entries: Vec<VfsEntryInfo>,
}

impl VfsIndex {
    pub const CURRENT_VERSION: u32 = 1;

    pub fn new(entries: Vec<VfsEntryInfo>) -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            entries,
        }
    }

    pub fn find(&self, name: &str) -> Option<&VfsEntryInfo> {
        let key = normalize_lookup_key(name);
        self.entries
            .iter()
            .find(|entry| normalize_lookup_key(&entry.name) == key)
    }
}

pub trait VfsProvider: Send + Sync {
    fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>>;
    fn exists(&self, name: &str) -> bool;
    fn list_files(&self) -> Vec<String>;
    fn list_by_ext(&self, ext: &str) -> Vec<String>;
    fn entry_info(&self, name: &str) -> Option<VfsEntryInfo>;
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn normalize_lookup_key(name: &str) -> String {
    let mut s = name.trim().replace('\\', "/");
    while let Some(stripped) = s.strip_prefix("./") {
        s = stripped.to_string();
    }
    s.trim_start_matches('/').to_ascii_lowercase()
}

pub(crate) fn normalize_ext_filter(ext: &str) -> String {
    ext.trim().trim_start_matches('.').to_ascii_lowercase()
}

pub(crate) fn has_extension(name: &str, ext_lower: &str) -> bool {
    if ext_lower.is_empty() {
        return false;
    }
    let Some((_, file_ext)) = name.rsplit_once('.') else {
        return false;
    };
    file_ext.eq_ignore_ascii_case(ext_lower)
}

pub(crate) fn mr_tilde_sibling(name: &str) -> Option<String> {
    if name.len() >= 4 && name[name.len() - 4..].eq_ignore_ascii_case(".mrm") {
        let stem = &name[..name.len() - 4];
        Some(format!("{stem}.mr~"))
    } else {
        None
    }
}

#[derive(Debug, Clone)]
enum LocalEntrySource {
    Zfs {
        archive_index: usize,
        entry: ZfsEntry,
        archive_label: String,
    },
    LooseFile {
        path: PathBuf,
        rel_path: String,
        size: u64,
    },
}

#[derive(Debug, Clone)]
struct LocalEntry {
    name: String,
    priority: u8,
    source: LocalEntrySource,
}

impl LocalEntry {
    fn size(&self) -> u64 {
        match &self.source {
            LocalEntrySource::Zfs { entry, .. } => u64::from(entry.size),
            LocalEntrySource::LooseFile { size, .. } => *size,
        }
    }

    fn source_label(&self) -> String {
        match &self.source {
            LocalEntrySource::Zfs { archive_label, .. } => archive_label.clone(),
            LocalEntrySource::LooseFile { rel_path, .. } => rel_path.clone(),
        }
    }

    fn to_info(&self, sha256: Option<String>) -> VfsEntryInfo {
        VfsEntryInfo {
            name: self.name.clone(),
            source: self.source_label(),
            size: self.size(),
            sha256,
        }
    }
}

#[derive(Debug)]
pub struct LocalDirProvider {
    root: PathBuf,
    where_config: WhereConfig,
    archives: Vec<ZfsArchive>,
    entries: HashMap<String, LocalEntry>,
    rel_entries: HashMap<String, LocalEntry>,
}

impl LocalDirProvider {
    const PRIORITY_ZFS: u8 = 0;
    const PRIORITY_LOOSE: u8 = 1;
    const PRIORITY_ADDON: u8 = 2;

    pub fn open(root: impl AsRef<Path>) -> VfsResult<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.is_dir() {
            return Err(VfsError::InvalidRoot(format!(
                "path is not an existing directory: {}",
                root.display()
            )));
        }

        let where_config = match resolve_path_case_insensitive(&root, "where") {
            Some(where_path) if where_path.is_file() => WhereConfig::from_file(where_path)?,
            _ => WhereConfig::default_i82(),
        };

        let mut archives = Vec::new();
        let mut entries: HashMap<String, LocalEntry> = HashMap::new();
        let mut rel_entries: HashMap<String, LocalEntry> = HashMap::new();

        for &rel_archive in STANDARD_ZFS_ARCHIVES {
            if let Some(archive_path) = resolve_path_case_insensitive(&root, rel_archive)
                && archive_path.is_file()
            {
                let archive = ZfsArchive::open(&archive_path)?;
                let archive_index = archives.len();
                let archive_label = rel_archive.to_string();
                for zfs_entry in archive.directory().entries() {
                    let key = zfs_entry.name.to_ascii_lowercase();
                    let local = LocalEntry {
                        name: zfs_entry.name.clone(),
                        priority: Self::PRIORITY_ZFS,
                        source: LocalEntrySource::Zfs {
                            archive_index,
                            entry: zfs_entry.clone(),
                            archive_label: archive_label.clone(),
                        },
                    };
                    // t12fuzzrunner.vd is a complete car the game never found, for want of one letter.
                    if key.ends_with(".vd") {
                        let mut renamed = local.clone();
                        renamed.name.push('f');
                        entries.entry(format!("{key}f")).or_insert(renamed);
                    }
                    entries.insert(key, local);
                }
                archives.push(archive);
            }
        }

        index_dir_files(
            &root,
            "",
            Self::PRIORITY_LOOSE,
            false,
            &mut entries,
            &mut rel_entries,
        )?;

        let mut base_dirs: Vec<String> = where_config
            .all_dirs()
            .into_iter()
            .filter(|dir| !dir.is_empty() && !is_addon_dir(dir))
            .collect();
        for &extra in EXTRA_LOOSE_DIRS {
            if !base_dirs
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(extra))
            {
                base_dirs.push(extra.to_string());
            }
        }

        for rel_dir in &base_dirs {
            if let Some(disk_dir) = resolve_path_case_insensitive(&root, rel_dir)
                && disk_dir.is_dir()
            {
                let rel_prefix = normalized_rel_path(&root, &disk_dir);
                index_dir_files(
                    &disk_dir,
                    &rel_prefix,
                    Self::PRIORITY_LOOSE,
                    false,
                    &mut entries,
                    &mut rel_entries,
                )?;
            }
        }

        if let Some(addon_dir) = resolve_path_case_insensitive(&root, "addon")
            && addon_dir.is_dir()
        {
            let rel_prefix = normalized_rel_path(&root, &addon_dir);
            index_dir_files(
                &addon_dir,
                &rel_prefix,
                Self::PRIORITY_ADDON,
                true,
                &mut entries,
                &mut rel_entries,
            )?;
        }

        Ok(Self {
            root,
            where_config,
            archives,
            entries,
            rel_entries,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn where_config(&self) -> &WhereConfig {
        &self.where_config
    }

    pub fn archives(&self) -> &[ZfsArchive] {
        &self.archives
    }

    pub fn read_zfs_member_bytes(
        &self,
        archive_index: usize,
        entry: &ZfsEntry,
    ) -> VfsResult<Vec<u8>> {
        let archive = self.archives.get(archive_index).ok_or_else(|| {
            VfsError::InvalidZfs(format!("archive index {archive_index} out of bounds"))
        })?;
        archive.read_entry(entry)
    }

    pub fn build_index(&self, compute_hashes: bool) -> VfsResult<VfsIndex> {
        let mut keys: Vec<&String> = self.entries.keys().collect();
        keys.sort();

        let mut list = Vec::with_capacity(keys.len());
        for key in keys {
            let entry = &self.entries[key];
            let hash = if compute_hashes {
                let bytes = self.read_local_entry_raw(entry)?;
                Some(sha256_hex(&bytes))
            } else {
                None
            };
            list.push(entry.to_info(hash));
        }

        Ok(VfsIndex::new(list))
    }

    fn lookup_raw(&self, normalized_key: &str) -> Option<&LocalEntry> {
        if normalized_key.contains('/') {
            self.rel_entries.get(normalized_key).or_else(|| {
                normalized_key
                    .rsplit_once('/')
                    .and_then(|(_, base)| self.entries.get(base))
            })
        } else {
            self.entries.get(normalized_key)
        }
    }

    fn resolve_entry(&self, name: &str) -> Option<(&LocalEntry, bool)> {
        let key = normalize_lookup_key(name);
        let direct = self.lookup_raw(&key);

        if let Some(compressed_key) = mr_tilde_sibling(&key) {
            let compressed = self.lookup_raw(&compressed_key);
            return match (direct, compressed) {
                (Some(d), Some(c)) if c.priority > d.priority => Some((c, true)),
                (Some(d), _) => Some((d, false)),
                (None, Some(c)) => Some((c, true)),
                (None, None) => None,
            };
        }

        direct.map(|entry| (entry, false))
    }

    fn read_local_entry_raw(&self, entry: &LocalEntry) -> VfsResult<Vec<u8>> {
        match &entry.source {
            LocalEntrySource::Zfs {
                archive_index,
                entry: zfs_entry,
                ..
            } => self.read_zfs_member_bytes(*archive_index, zfs_entry),
            LocalEntrySource::LooseFile { path, .. } => Ok(fs::read(path)?),
        }
    }
}

impl VfsProvider for LocalDirProvider {
    fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>> {
        let (entry, needs_decompress) = self
            .resolve_entry(name)
            .ok_or_else(|| VfsError::NotFound(name.to_string()))?;
        let raw = self.read_local_entry_raw(entry)?;
        if needs_decompress {
            decompress_lzb(&raw)
        } else {
            Ok(raw)
        }
    }

    fn exists(&self, name: &str) -> bool {
        self.resolve_entry(name).is_some()
    }

    fn list_files(&self) -> Vec<String> {
        let mut names: Vec<String> = self.entries.values().map(|e| e.name.clone()).collect();
        names.sort_by_key(|a| a.to_ascii_lowercase());
        names
    }

    fn list_by_ext(&self, ext: &str) -> Vec<String> {
        let ext_lower = normalize_ext_filter(ext);
        let mut names: Vec<String> = self
            .entries
            .values()
            .filter(|e| has_extension(&e.name, &ext_lower))
            .map(|e| e.name.clone())
            .collect();
        names.sort_by_key(|a| a.to_ascii_lowercase());
        names
    }

    fn entry_info(&self, name: &str) -> Option<VfsEntryInfo> {
        let (entry, _) = self.resolve_entry(name)?;
        Some(entry.to_info(None))
    }
}

fn is_addon_dir(rel_dir: &str) -> bool {
    rel_dir.eq_ignore_ascii_case("addon") || rel_dir.to_ascii_lowercase().starts_with("addon/")
}

fn resolve_path_case_insensitive(root: &Path, rel: &str) -> Option<PathBuf> {
    let mut current = root.to_path_buf();
    for component in rel
        .split(['/', '\\'])
        .filter(|c| !c.is_empty() && *c != ".")
    {
        let direct = current.join(component);
        if direct.exists() {
            current = direct;
            continue;
        }
        let read_dir = fs::read_dir(&current).ok()?;
        let mut matched = None;
        for dir_entry in read_dir.flatten() {
            if let Some(file_name) = dir_entry.file_name().to_str()
                && file_name.eq_ignore_ascii_case(component)
            {
                matched = Some(dir_entry.path());
                break;
            }
        }
        current = matched?;
    }
    Some(current)
}

fn normalized_rel_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn index_dir_files(
    dir: &Path,
    rel_prefix: &str,
    priority: u8,
    recursive: bool,
    entries: &mut HashMap<String, LocalEntry>,
    rel_entries: &mut HashMap<String, LocalEntry>,
) -> VfsResult<()> {
    let mut dir_entries: Vec<_> = fs::read_dir(dir)?.filter_map(Result::ok).collect();
    dir_entries.sort_by_key(|e| e.file_name());

    for dir_entry in dir_entries {
        let path = dir_entry.path();
        let file_type = dir_entry.file_type()?;
        let file_name = dir_entry.file_name().to_string_lossy().into_owned();
        let rel_path = if rel_prefix.is_empty() {
            file_name.clone()
        } else {
            format!("{rel_prefix}/{file_name}")
        };

        if file_type.is_dir() {
            if recursive {
                index_dir_files(&path, &rel_path, priority, true, entries, rel_entries)?;
            }
            continue;
        }

        if !file_type.is_file() || has_extension(&file_name, "zfs") {
            continue;
        }

        let size = dir_entry.metadata()?.len();
        let local = LocalEntry {
            name: file_name.clone(),
            priority,
            source: LocalEntrySource::LooseFile {
                path,
                rel_path: rel_path.clone(),
                size,
            },
        };

        let rel_key = rel_path.to_ascii_lowercase();
        if rel_entries
            .get(&rel_key)
            .is_none_or(|existing| priority >= existing.priority)
        {
            rel_entries.insert(rel_key, local.clone());
        }

        let flat_key = file_name.to_ascii_lowercase();
        if entries
            .get(&flat_key)
            .is_none_or(|existing| priority >= existing.priority)
        {
            entries.insert(flat_key, local);
        }
    }

    Ok(())
}

#[derive(Debug, Clone)]
struct MemoryEntry {
    name: String,
    bytes: Vec<u8>,
}

#[derive(Debug, Default)]
pub struct MemoryOverlayProvider {
    entries: RwLock<HashMap<String, MemoryEntry>>,
}

impl MemoryOverlayProvider {
    pub fn new() -> Self {
        Self::default()
    }

    /// Evicts stale `.mrm` / `.mr~` terrain buffers other than `keep_key` to keep 32-bit
    /// WebAssembly linear memory bounded across arena switches (Wave 220).
    pub fn evict_other_terrains(&self, keep_key: &str) -> usize {
        let keep = normalize_lookup_key(keep_key);
        let keep_alt = mr_tilde_sibling(&keep);
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        let before = guard.len();
        guard.retain(|k, _| {
            if k == &keep || keep_alt.as_deref() == Some(k.as_str()) {
                return true;
            }
            !(k.ends_with(".mrm") || k.ends_with(".mr~"))
        });
        before.saturating_sub(guard.len())
    }

    pub fn insert(&self, name: impl Into<String>, bytes: impl Into<Vec<u8>>) {
        let name = name.into();
        let key = normalize_lookup_key(&name);
        let entry = MemoryEntry {
            name,
            bytes: bytes.into(),
        };
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        guard.insert(key, entry);
    }

    /// Inserts a single file, or if `name` ends with `.zfs` (case-insensitive) and parses as a
    /// valid Interstate '82 ZFS archive, unpacks every member entry directly into the overlay.
    /// Returns the number of mounted files.
    pub fn insert_or_mount_zfs(&self, name: &str, bytes: Vec<u8>) -> usize {
        if name.trim().to_ascii_lowercase().ends_with(".zfs") {
            let mut cursor = std::io::Cursor::new(&bytes);
            if let Ok(dir) = crate::zfs::ZfsDirectory::parse_from_reader(&mut cursor) {
                let mut mounted = 0usize;
                for entry in dir.entries() {
                    if let Ok(member_bytes) = dir.read_entry_from_reader(&mut cursor, entry) {
                        self.insert(entry.name.clone(), member_bytes);
                        mounted += 1;
                    }
                }
                if mounted > 0 {
                    return mounted;
                }
            }
        }
        self.insert(name.to_string(), bytes);
        1
    }

    pub fn remove(&self, name: &str) -> Option<Vec<u8>> {
        let key = normalize_lookup_key(name);
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        guard.remove(&key).map(|e| e.bytes)
    }

    pub fn clear(&self) {
        let mut guard = self.entries.write().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }

    pub fn len(&self) -> usize {
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        guard.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn manifest_sha256(&self) -> BTreeMap<String, String> {
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        let mut manifest = BTreeMap::new();
        for entry in guard.values() {
            manifest.insert(entry.name.clone(), sha256_hex(&entry.bytes));
        }
        manifest
    }
}

impl VfsProvider for MemoryOverlayProvider {
    fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>> {
        let key = normalize_lookup_key(name);
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.get(&key) {
            return Ok(entry.bytes.clone());
        }
        if let Some(compressed_key) = mr_tilde_sibling(&key)
            && let Some(entry) = guard.get(&compressed_key)
        {
            return decompress_lzb(&entry.bytes);
        }
        Err(VfsError::NotFound(name.to_string()))
    }

    fn exists(&self, name: &str) -> bool {
        let key = normalize_lookup_key(name);
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        if guard.contains_key(&key) {
            return true;
        }
        if let Some(compressed_key) = mr_tilde_sibling(&key) {
            return guard.contains_key(&compressed_key);
        }
        false
    }

    fn list_files(&self) -> Vec<String> {
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = guard.values().map(|e| e.name.clone()).collect();
        names.sort_by_key(|a| a.to_ascii_lowercase());
        names
    }

    fn list_by_ext(&self, ext: &str) -> Vec<String> {
        let ext_lower = normalize_ext_filter(ext);
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        let mut names: Vec<String> = guard
            .values()
            .filter(|e| has_extension(&e.name, &ext_lower))
            .map(|e| e.name.clone())
            .collect();
        names.sort_by_key(|a| a.to_ascii_lowercase());
        names
    }

    fn entry_info(&self, name: &str) -> Option<VfsEntryInfo> {
        let key = normalize_lookup_key(name);
        let guard = self.entries.read().unwrap_or_else(|e| e.into_inner());
        let entry = guard.get(&key).or_else(|| {
            mr_tilde_sibling(&key).and_then(|compressed_key| guard.get(&compressed_key))
        })?;
        Some(VfsEntryInfo {
            name: entry.name.clone(),
            source: "memory".to_string(),
            size: entry.bytes.len() as u64,
            sha256: Some(sha256_hex(&entry.bytes)),
        })
    }
}

#[derive(Default)]
pub struct LayeredVfs {
    layers: Vec<Arc<dyn VfsProvider>>,
}

impl LayeredVfs {
    pub fn new(layers: Vec<Arc<dyn VfsProvider>>) -> Self {
        Self { layers }
    }

    pub fn push_layer(&mut self, layer: Arc<dyn VfsProvider>) {
        self.layers.push(layer);
    }

    pub fn prepend_layer(&mut self, layer: Arc<dyn VfsProvider>) {
        self.layers.insert(0, layer);
    }

    pub fn layers(&self) -> &[Arc<dyn VfsProvider>] {
        &self.layers
    }
}

impl VfsProvider for LayeredVfs {
    fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>> {
        let compressed_name = mr_tilde_sibling(name);
        for layer in &self.layers {
            match layer.read_bytes(name) {
                Ok(bytes) => return Ok(bytes),
                Err(VfsError::NotFound(_)) => {
                    if let Some(ref mr_tilde) = compressed_name {
                        match layer.read_bytes(mr_tilde) {
                            Ok(raw) => return decompress_lzb(&raw),
                            Err(VfsError::NotFound(_)) => continue,
                            Err(err) => return Err(err),
                        }
                    }
                }
                Err(err) => return Err(err),
            }
        }
        Err(VfsError::NotFound(name.to_string()))
    }

    fn exists(&self, name: &str) -> bool {
        let compressed_name = mr_tilde_sibling(name);
        self.layers.iter().any(|layer| {
            layer.exists(name)
                || compressed_name
                    .as_deref()
                    .is_some_and(|mr_tilde| layer.exists(mr_tilde))
        })
    }

    fn list_files(&self) -> Vec<String> {
        let mut seen: HashMap<String, String> = HashMap::new();
        for layer in &self.layers {
            for name in layer.list_files() {
                seen.entry(name.to_ascii_lowercase()).or_insert(name);
            }
        }
        let mut out: Vec<String> = seen.into_values().collect();
        out.sort_by_key(|a| a.to_ascii_lowercase());
        out
    }

    fn list_by_ext(&self, ext: &str) -> Vec<String> {
        let mut seen: HashMap<String, String> = HashMap::new();
        for layer in &self.layers {
            for name in layer.list_by_ext(ext) {
                seen.entry(name.to_ascii_lowercase()).or_insert(name);
            }
        }
        let mut out: Vec<String> = seen.into_values().collect();
        out.sort_by_key(|a| a.to_ascii_lowercase());
        out
    }

    fn entry_info(&self, name: &str) -> Option<VfsEntryInfo> {
        let compressed_name = mr_tilde_sibling(name);
        for layer in &self.layers {
            if let Some(info) = layer.entry_info(name) {
                return Some(info);
            }
            if let Some(ref mr_tilde) = compressed_name
                && let Some(info) = layer.entry_info(mr_tilde)
            {
                return Some(info);
            }
        }
        None
    }
}

#[cfg(feature = "http")]
mod http {
    use std::collections::HashMap;
    #[cfg(not(target_arch = "wasm32"))]
    use std::collections::HashSet;

    use crate::lzb::decompress_lzb;
    #[cfg(not(target_arch = "wasm32"))]
    use crate::zfs::{ZFS_HEADER_SIZE, ZfsHeader};
    use crate::zfs::{ZfsDirectory, ZfsEntry, ZfsKind};

    #[cfg(not(target_arch = "wasm32"))]
    use super::STANDARD_ZFS_ARCHIVES;
    use super::{
        VfsEntryInfo, VfsError, VfsIndex, VfsProvider, VfsResult, has_extension, mr_tilde_sibling,
        normalize_ext_filter, normalize_lookup_key,
    };

    #[derive(Debug, Clone)]
    pub struct RemoteReadPlan {
        pub kind: RemoteReadKind,
        pub decompress_lzb: bool,
    }

    #[derive(Debug, Clone)]
    pub enum RemoteReadKind {
        FullResponse,
        ByteRange {
            expected_start: u64,
            expected_len: usize,
        },
        Empty,
    }

    #[derive(Debug, Clone)]
    struct RemoteZfsArchive {
        rel_path: String,
        url: String,
        directory: ZfsDirectory,
    }

    #[derive(Debug, Clone)]
    enum RemoteStaticSource {
        Zfs {
            archive_index: usize,
            entry: ZfsEntry,
        },
        LooseFile {
            rel_path: String,
            url: String,
            size: u64,
        },
    }

    #[derive(Debug, Clone)]
    struct RemoteStaticEntry {
        name: String,
        priority: u8,
        source: RemoteStaticSource,
    }

    #[derive(Debug, Clone)]
    enum HttpMode {
        ServerIndex {
            base_url: String,
            index: VfsIndex,
            by_name: HashMap<String, usize>,
        },
        StaticDir {
            base_url: String,
            archives: Vec<RemoteZfsArchive>,
            entries: HashMap<String, RemoteStaticEntry>,
        },
    }

    #[derive(Debug, Clone)]
    pub struct HttpRangeProvider {
        mode: HttpMode,
    }

    impl HttpRangeProvider {
        pub fn build_index_request(base_url: &str) -> ehttp::Request {
            let base = base_url.trim_end_matches('/');
            ehttp::Request::get(format!("{base}/assets/index.json"))
        }

        pub fn build_asset_file_request(base_url: &str, name: &str) -> ehttp::Request {
            let base = base_url.trim_end_matches('/');
            let encoded = encode_url_path(name);
            ehttp::Request::get(format!("{base}/assets/file/{encoded}"))
        }

        pub fn build_get_request(url: &str) -> ehttp::Request {
            ehttp::Request::get(url)
        }

        pub fn build_range_request(url: &str, start: u64, end_inclusive: u64) -> ehttp::Request {
            ehttp::Request::get(url).with_header("Range", format!("bytes={start}-{end_inclusive}"))
        }

        pub fn parse_range_response(
            response: &ehttp::Response,
            expected_start: u64,
            expected_len: usize,
        ) -> VfsResult<Vec<u8>> {
            if expected_len == 0 {
                return Ok(Vec::new());
            }

            if response.status == 404 {
                return Err(VfsError::NotFound(response.url.clone()));
            }
            if !response.ok {
                return Err(VfsError::Http(format!(
                    "HTTP {} {} for {}",
                    response.status, response.status_text, response.url
                )));
            }

            if response.status == 206 {
                if response.bytes.len() < expected_len {
                    return Err(VfsError::Http(format!(
                        "short 206 Partial Content for {}: expected {expected_len} bytes, got {}",
                        response.url,
                        response.bytes.len()
                    )));
                }
                return Ok(response.bytes[..expected_len].to_vec());
            }

            let start = expected_start as usize;
            let end = start
                .checked_add(expected_len)
                .ok_or_else(|| VfsError::Http("range slice overflow".into()))?;
            if end > response.bytes.len() {
                return Err(VfsError::Http(format!(
                    "response for {} too short for range {start}..{end} (got {} bytes)",
                    response.url,
                    response.bytes.len()
                )));
            }
            Ok(response.bytes[start..end].to_vec())
        }

        pub fn from_server_index(base_url: impl Into<String>, index: VfsIndex) -> Self {
            let base_url = base_url.into().trim_end_matches('/').to_string();
            let mut by_name = HashMap::with_capacity(index.entries.len());
            for (i, entry) in index.entries.iter().enumerate() {
                by_name.insert(normalize_lookup_key(&entry.name), i);
            }
            Self {
                mode: HttpMode::ServerIndex {
                    base_url,
                    index,
                    by_name,
                },
            }
        }

        pub fn from_static_directories(
            base_url: impl Into<String>,
            archives: Vec<(String, ZfsDirectory)>,
            loose_files: Vec<(String, String, u64)>,
        ) -> Self {
            let base_url = base_url.into().trim_end_matches('/').to_string();
            let mut remote_archives = Vec::with_capacity(archives.len());
            let mut entries = HashMap::new();

            for (rel_path, directory) in archives {
                let archive_index = remote_archives.len();
                let url = format!("{base_url}/{}", encode_url_path(&rel_path));
                for zfs_entry in directory.entries() {
                    let key = normalize_lookup_key(&zfs_entry.name);
                    entries.insert(
                        key,
                        RemoteStaticEntry {
                            name: zfs_entry.name.clone(),
                            priority: 0,
                            source: RemoteStaticSource::Zfs {
                                archive_index,
                                entry: zfs_entry.clone(),
                            },
                        },
                    );
                }
                remote_archives.push(RemoteZfsArchive {
                    rel_path,
                    url,
                    directory,
                });
            }

            for (name, rel_path, size) in loose_files {
                let priority = if rel_path.to_ascii_lowercase().starts_with("addon/") {
                    2
                } else {
                    1
                };
                let url = format!("{base_url}/{}", encode_url_path(&rel_path));
                let key = normalize_lookup_key(&name);
                if entries
                    .get(&key)
                    .is_none_or(|existing: &RemoteStaticEntry| priority >= existing.priority)
                {
                    entries.insert(
                        key,
                        RemoteStaticEntry {
                            name,
                            priority,
                            source: RemoteStaticSource::LooseFile {
                                rel_path,
                                url,
                                size,
                            },
                        },
                    );
                }
            }

            Self {
                mode: HttpMode::StaticDir {
                    base_url,
                    archives: remote_archives,
                    entries,
                },
            }
        }

        pub fn base_url(&self) -> &str {
            match &self.mode {
                HttpMode::ServerIndex { base_url, .. } | HttpMode::StaticDir { base_url, .. } => {
                    base_url
                }
            }
        }

        #[cfg(not(target_arch = "wasm32"))]
        pub fn connect_server_index(base_url: impl Into<String>) -> VfsResult<Self> {
            let base_url = base_url.into();
            let req = Self::build_index_request(&base_url);
            let resp = ehttp::fetch_blocking(&req).map_err(VfsError::Http)?;
            if resp.status == 404 {
                return Err(VfsError::NotFound(resp.url));
            }
            if !resp.ok {
                return Err(VfsError::Http(format!(
                    "HTTP {} {} fetching {}",
                    resp.status, resp.status_text, resp.url
                )));
            }
            let index: VfsIndex = serde_json::from_slice(&resp.bytes)?;
            Ok(Self::from_server_index(base_url, index))
        }

        #[cfg(not(target_arch = "wasm32"))]
        pub fn connect_static_dir(base_url: impl Into<String>) -> VfsResult<Self> {
            Self::connect_static_dir_with_archives(base_url, STANDARD_ZFS_ARCHIVES)
        }

        #[cfg(not(target_arch = "wasm32"))]
        pub fn connect_static_dir_with_archives(
            base_url: impl Into<String>,
            archive_paths: &[&str],
        ) -> VfsResult<Self> {
            let base_url = base_url.into().trim_end_matches('/').to_string();
            let mut archives = Vec::new();

            for &rel_path in archive_paths {
                let url = format!("{base_url}/{}", encode_url_path(rel_path));
                match fetch_remote_zfs_directory_blocking(&url) {
                    Ok(dir) => archives.push((rel_path.to_string(), dir)),
                    Err(VfsError::NotFound(_)) => continue,
                    Err(err) => return Err(err),
                }
            }

            if archives.is_empty() {
                return Err(VfsError::NotFound(format!(
                    "no ZFS archives found under {base_url}"
                )));
            }

            Ok(Self::from_static_directories(
                base_url,
                archives,
                Vec::new(),
            ))
        }

        pub fn prepare_read(
            &self,
            name: &str,
        ) -> VfsResult<(Option<ehttp::Request>, RemoteReadPlan)> {
            let key = normalize_lookup_key(name);
            match &self.mode {
                HttpMode::ServerIndex {
                    base_url,
                    index,
                    by_name,
                } => {
                    let (entry_idx, decompress) = if let Some(&idx) = by_name.get(&key) {
                        (idx, false)
                    } else if let Some(mr_tilde) = mr_tilde_sibling(&key)
                        && let Some(&idx) = by_name.get(&mr_tilde)
                    {
                        (idx, true)
                    } else {
                        return Err(VfsError::NotFound(name.to_string()));
                    };

                    let entry = &index.entries[entry_idx];
                    let req = Self::build_asset_file_request(base_url, &entry.name);
                    Ok((
                        Some(req),
                        RemoteReadPlan {
                            kind: RemoteReadKind::FullResponse,
                            decompress_lzb: decompress,
                        },
                    ))
                }
                HttpMode::StaticDir {
                    archives, entries, ..
                } => {
                    let (entry, decompress) = resolve_static_entry(entries, &key)
                        .ok_or_else(|| VfsError::NotFound(name.to_string()))?;
                    match &entry.source {
                        RemoteStaticSource::Zfs {
                            archive_index,
                            entry: zfs_entry,
                        } => {
                            let archive = &archives[*archive_index];
                            if archive.directory.header.kind == ZfsKind::Zfsf {
                                return Err(VfsError::UnsupportedCompression(
                                    "ZFSF LZO-compressed archive member extraction is not implemented"
                                        .into(),
                                ));
                            }
                            if zfs_entry.size == 0 {
                                return Ok((
                                    None,
                                    RemoteReadPlan {
                                        kind: RemoteReadKind::Empty,
                                        decompress_lzb: decompress,
                                    },
                                ));
                            }
                            let start = u64::from(zfs_entry.offset);
                            let len = zfs_entry.size as usize;
                            let end_inclusive = start + (len as u64) - 1;
                            let req = Self::build_range_request(&archive.url, start, end_inclusive);
                            Ok((
                                Some(req),
                                RemoteReadPlan {
                                    kind: RemoteReadKind::ByteRange {
                                        expected_start: start,
                                        expected_len: len,
                                    },
                                    decompress_lzb: decompress,
                                },
                            ))
                        }
                        RemoteStaticSource::LooseFile { url, .. } => Ok((
                            Some(Self::build_get_request(url)),
                            RemoteReadPlan {
                                kind: RemoteReadKind::FullResponse,
                                decompress_lzb: decompress,
                            },
                        )),
                    }
                }
            }
        }

        pub fn finish_read(
            plan: &RemoteReadPlan,
            response: Option<&ehttp::Response>,
        ) -> VfsResult<Vec<u8>> {
            let raw = match (&plan.kind, response) {
                (RemoteReadKind::Empty, _) => Vec::new(),
                (RemoteReadKind::FullResponse, Some(resp)) => {
                    if resp.status == 404 {
                        return Err(VfsError::NotFound(resp.url.clone()));
                    }
                    if !resp.ok {
                        return Err(VfsError::Http(format!(
                            "HTTP {} {} for {}",
                            resp.status, resp.status_text, resp.url
                        )));
                    }
                    resp.bytes.clone()
                }
                (
                    RemoteReadKind::ByteRange {
                        expected_start,
                        expected_len,
                    },
                    Some(resp),
                ) => Self::parse_range_response(resp, *expected_start, *expected_len)?,
                (_, None) => {
                    return Err(VfsError::Http(
                        "missing HTTP response for non-empty read plan".into(),
                    ));
                }
            };

            if plan.decompress_lzb {
                decompress_lzb(&raw)
            } else {
                Ok(raw)
            }
        }
    }

    impl VfsProvider for HttpRangeProvider {
        fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>> {
            let (request, plan) = self.prepare_read(name)?;
            match request {
                None => Self::finish_read(&plan, None),
                Some(req) => {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let resp = ehttp::fetch_blocking(&req).map_err(VfsError::Http)?;
                        Self::finish_read(&plan, Some(&resp))
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let _ = req;
                        Err(VfsError::Http(
                            "blocking HTTP reads are unavailable on wasm32; use prepare_read with ehttp::fetch_async and finish_read".into(),
                        ))
                    }
                }
            }
        }

        fn exists(&self, name: &str) -> bool {
            let key = normalize_lookup_key(name);
            match &self.mode {
                HttpMode::ServerIndex { by_name, .. } => {
                    by_name.contains_key(&key)
                        || mr_tilde_sibling(&key).is_some_and(|mr| by_name.contains_key(&mr))
                }
                HttpMode::StaticDir { entries, .. } => {
                    resolve_static_entry(entries, &key).is_some()
                }
            }
        }

        fn list_files(&self) -> Vec<String> {
            let mut names: Vec<String> = match &self.mode {
                HttpMode::ServerIndex { index, .. } => {
                    index.entries.iter().map(|e| e.name.clone()).collect()
                }
                HttpMode::StaticDir { entries, .. } => {
                    entries.values().map(|e| e.name.clone()).collect()
                }
            };
            names.sort_by_key(|a| a.to_ascii_lowercase());
            names
        }

        fn list_by_ext(&self, ext: &str) -> Vec<String> {
            let ext_lower = normalize_ext_filter(ext);
            self.list_files()
                .into_iter()
                .filter(|name| has_extension(name, &ext_lower))
                .collect()
        }

        fn entry_info(&self, name: &str) -> Option<VfsEntryInfo> {
            let key = normalize_lookup_key(name);
            match &self.mode {
                HttpMode::ServerIndex { index, by_name, .. } => {
                    let idx = by_name.get(&key).copied().or_else(|| {
                        mr_tilde_sibling(&key).and_then(|mr| by_name.get(&mr).copied())
                    })?;
                    Some(index.entries[idx].clone())
                }
                HttpMode::StaticDir {
                    archives, entries, ..
                } => {
                    let (entry, _) = resolve_static_entry(entries, &key)?;
                    let (source, size) = match &entry.source {
                        RemoteStaticSource::Zfs {
                            archive_index,
                            entry: zfs_entry,
                        } => (
                            archives[*archive_index].rel_path.clone(),
                            u64::from(zfs_entry.size),
                        ),
                        RemoteStaticSource::LooseFile { rel_path, size, .. } => {
                            (rel_path.clone(), *size)
                        }
                    };
                    Some(VfsEntryInfo {
                        name: entry.name.clone(),
                        source,
                        size,
                        sha256: None,
                    })
                }
            }
        }
    }

    fn resolve_static_entry<'a>(
        entries: &'a HashMap<String, RemoteStaticEntry>,
        key: &str,
    ) -> Option<(&'a RemoteStaticEntry, bool)> {
        let direct = entries.get(key);
        if let Some(mr_tilde) = mr_tilde_sibling(key) {
            let compressed = entries.get(&mr_tilde);
            return match (direct, compressed) {
                (Some(d), Some(c)) if c.priority > d.priority => Some((c, true)),
                (Some(d), _) => Some((d, false)),
                (None, Some(c)) => Some((c, true)),
                (None, None) => None,
            };
        }
        direct.map(|e| (e, false))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn fetch_remote_zfs_directory_blocking(url: &str) -> VfsResult<ZfsDirectory> {
        let hdr_req = HttpRangeProvider::build_range_request(url, 0, (ZFS_HEADER_SIZE - 1) as u64);
        let hdr_resp = ehttp::fetch_blocking(&hdr_req).map_err(VfsError::Http)?;
        let hdr_bytes = HttpRangeProvider::parse_range_response(&hdr_resp, 0, ZFS_HEADER_SIZE)?;
        let mut header = ZfsHeader::parse(&hdr_bytes)?;
        let total = header.file_count as usize;
        if total == 0 {
            return Ok(ZfsDirectory::from_parts(header, Vec::new()));
        }

        let mut entries = Vec::with_capacity(total);
        let mut block_offset = header.first_block_offset;
        let mut visited = HashSet::new();
        let mut first_block = true;

        while entries.len() < total {
            if block_offset == 0 {
                return Err(VfsError::InvalidZfs(format!(
                    "remote ZFS block chain ended early after {} of {total} entries",
                    entries.len()
                )));
            }
            if !visited.insert(block_offset) {
                return Err(VfsError::InvalidZfs(format!(
                    "cyclic remote ZFS block chain at offset {block_offset}"
                )));
            }

            let remaining = total - entries.len();
            let count_in_block = remaining.min(header.entries_per_block as usize);
            let needed = header
                .block_byte_size_for(count_in_block)
                .ok_or_else(|| VfsError::InvalidZfs("ZFS block size overflow".into()))?;
            let start = u64::from(block_offset);
            let end_inclusive = start + (needed as u64) - 1;
            let req = HttpRangeProvider::build_range_request(url, start, end_inclusive);
            let resp = ehttp::fetch_blocking(&req).map_err(VfsError::Http)?;
            let block_bytes = HttpRangeProvider::parse_range_response(&resp, start, needed)?;
            let (next_block, mut block_entries) =
                ZfsDirectory::parse_block(&header, &block_bytes, remaining)?;
            if first_block {
                header.next_block_offset = next_block;
                first_block = false;
            }
            entries.append(&mut block_entries);
            block_offset = next_block;
        }

        Ok(ZfsDirectory::from_parts(header, entries))
    }

    fn encode_url_path(path: &str) -> String {
        let mut out = String::with_capacity(path.len());
        for segment in path.trim_start_matches('/').split('/') {
            if !out.is_empty() {
                out.push('/');
            }
            for byte in segment.as_bytes() {
                let is_unreserved =
                    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
                if is_unreserved {
                    out.push(*byte as char);
                } else {
                    use std::fmt::Write as _;
                    let _ = write!(out, "%{byte:02X}");
                }
            }
        }
        out
    }
}

#[cfg(feature = "http")]
pub use http::{HttpRangeProvider, RemoteReadKind, RemoteReadPlan};
