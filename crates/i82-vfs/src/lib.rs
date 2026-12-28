pub mod lzb;
pub mod provider;
pub mod where_cfg;
pub mod zfs;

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
