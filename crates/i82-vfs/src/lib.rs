#[cfg(not(target_arch = "wasm32"))]
pub mod discover;
pub mod lzb;
pub mod provider;
pub mod where_cfg;
pub mod zfs;

#[cfg(not(target_arch = "wasm32"))]
pub use discover::{
    Open82Config, candidate_game_dirs, config_file_path, detect_installed_game_dir,
    is_valid_game_dir, load_config_from, load_saved_game_dir, normalize_game_dir, resolve_web_dir,
    save_config_to, save_game_dir,
};

pub use lzb::{
    DEFAULT_MAX_LZB_OUTPUT, decompress_lzb, decompress_lzb_with_limit, encode_lzb_stored,
};
#[cfg(feature = "http")]
pub use provider::{HttpRangeProvider, RemoteReadKind, RemoteReadPlan};
pub use provider::{
    LayeredVfs, LocalDirProvider, MemoryOverlayProvider, STANDARD_ZFS_ARCHIVES, VfsEntryInfo,
    VfsError, VfsIndex, VfsProvider, VfsResult, sha256_hex,
};
pub use where_cfg::WhereConfig;
pub use zfs::{
    ZFS_FIRST_BLOCK_ENTRIES_OFFSET, ZFS_HEADER_SIZE, ZFS3_MAGIC, ZFSF_MAGIC, ZfsArchive,
    ZfsDirectory, ZfsEntry, ZfsHeader, ZfsKind,
};

#[cfg(test)]
mod tests;
