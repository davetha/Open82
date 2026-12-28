use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::provider::{VfsError, VfsResult};

pub const ZFS3_MAGIC: [u8; 4] = *b"ZFS3";
pub const ZFSF_MAGIC: [u8; 4] = *b"ZFSF";
pub const ZFS_HEADER_SIZE: usize = 0x1C;
pub const ZFS_FIRST_BLOCK_ENTRIES_OFFSET: usize = 0x20;
const ENTRY_META_SIZE: usize = 20;
const MAX_NAME_LEN: u32 = 256;
const MAX_ENTRIES_PER_BLOCK: u32 = 65_536;
const MAX_FILE_COUNT: u32 = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZfsKind {
    Zfs3,
    Zfsf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZfsHeader {
    pub magic: [u8; 4],
    pub kind: ZfsKind,
    pub version: u32,
    pub name_len: u32,
    pub entries_per_block: u32,
    pub file_count: u32,
    pub reserved: u32,
    pub first_block_offset: u32,
    pub next_block_offset: u32,
}

impl ZfsHeader {
    pub fn parse(bytes: &[u8]) -> VfsResult<Self> {
        if bytes.len() < ZFS_HEADER_SIZE {
            return Err(VfsError::InvalidZfs(format!(
                "truncated ZFS header: expected at least {ZFS_HEADER_SIZE} bytes, got {}",
                bytes.len()
            )));
        }

        let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
        let kind = match magic {
            ZFS3_MAGIC => ZfsKind::Zfs3,
            ZFSF_MAGIC => ZfsKind::Zfsf,
            _ => {
                return Err(VfsError::InvalidZfs(format!(
                    "unrecognized ZFS magic: {magic:?}"
                )));
            }
        };

        let version = read_u32_le(bytes, 4);
        let name_len = read_u32_le(bytes, 8);
        let entries_per_block = read_u32_le(bytes, 12);
        let file_count = read_u32_le(bytes, 16);
        let reserved = read_u32_le(bytes, 20);
        let first_block_offset = read_u32_le(bytes, 24);
        let next_block_offset = if bytes.len() >= ZFS_FIRST_BLOCK_ENTRIES_OFFSET {
            read_u32_le(bytes, 28)
        } else {
            0
        };

        if name_len == 0 || name_len > MAX_NAME_LEN {
            return Err(VfsError::InvalidZfs(format!(
                "invalid ZFS name_len: {name_len}"
            )));
        }
        if entries_per_block == 0 || entries_per_block > MAX_ENTRIES_PER_BLOCK {
            return Err(VfsError::InvalidZfs(format!(
                "invalid ZFS entries_per_block: {entries_per_block}"
            )));
        }
        if file_count > MAX_FILE_COUNT {
            return Err(VfsError::InvalidZfs(format!(
                "unreasonable ZFS file_count: {file_count}"
            )));
        }
        if file_count > 0 && (first_block_offset as usize) < ZFS_HEADER_SIZE {
            return Err(VfsError::InvalidZfs(format!(
                "invalid ZFS first_block_offset: {first_block_offset}"
            )));
        }

        Ok(Self {
            magic,
            kind,
            version,
            name_len,
            entries_per_block,
            file_count,
            reserved,
            first_block_offset,
            next_block_offset,
        })
    }

    pub fn entry_size(&self) -> usize {
        self.name_len as usize + ENTRY_META_SIZE
    }

    pub fn block_byte_size_for(&self, entry_count: usize) -> Option<usize> {
        entry_count
            .checked_mul(self.entry_size())
            .and_then(|n| n.checked_add(4))
    }

    pub fn full_block_byte_size(&self) -> Option<usize> {
        self.block_byte_size_for(self.entries_per_block as usize)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZfsEntry {
    pub name: String,
    pub offset: u32,
    pub dir_index: u32,
    pub size: u32,
    pub timestamp: u32,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZfsDirectory {
    pub header: ZfsHeader,
    pub entries: Vec<ZfsEntry>,
    index: HashMap<String, usize>,
}

impl ZfsDirectory {
    pub fn from_parts(header: ZfsHeader, entries: Vec<ZfsEntry>) -> Self {
        let mut index = HashMap::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            index.insert(entry.name.to_ascii_lowercase(), i);
        }
        Self {
            header,
            entries,
            index,
        }
    }

    pub fn parse_block(
        header: &ZfsHeader,
        block_bytes: &[u8],
        remaining: usize,
    ) -> VfsResult<(u32, Vec<ZfsEntry>)> {
        let count_in_block = remaining.min(header.entries_per_block as usize);
        let needed = header
            .block_byte_size_for(count_in_block)
            .ok_or_else(|| VfsError::InvalidZfs("ZFS directory block size overflow".into()))?;
        if block_bytes.len() < needed {
            return Err(VfsError::InvalidZfs(format!(
                "truncated ZFS directory block: expected {needed} bytes, got {}",
                block_bytes.len()
            )));
        }

        let next_block_offset = read_u32_le(block_bytes, 0);
        let entry_size = header.entry_size();
        let name_len = header.name_len as usize;
        let mut out = Vec::with_capacity(count_in_block);

        for i in 0..count_in_block {
            let base = 4 + i * entry_size;
            let raw_name = &block_bytes[base..base + name_len];
            let name = decode_latin1_nul(raw_name);
            let meta_base = base + name_len;
            let offset = read_u32_le(block_bytes, meta_base);
            let dir_index = read_u32_le(block_bytes, meta_base + 4);
            let size = read_u32_le(block_bytes, meta_base + 8);
            let timestamp = read_u32_le(block_bytes, meta_base + 12);
            let flags = read_u32_le(block_bytes, meta_base + 16);

            out.push(ZfsEntry {
                name,
                offset,
                dir_index,
                size,
                timestamp,
                flags,
            });
        }

        Ok((next_block_offset, out))
    }

    pub fn parse_from_slice(data: &[u8]) -> VfsResult<Self> {
        let mut header = ZfsHeader::parse(data)?;
        let total = header.file_count as usize;
        if total == 0 {
            return Ok(Self::from_parts(header, Vec::new()));
        }

        let mut entries = Vec::with_capacity(total);
        let mut block_offset = header.first_block_offset;
        let mut visited = HashSet::new();
        let mut first_block = true;

        while entries.len() < total {
            if block_offset == 0 {
                return Err(VfsError::InvalidZfs(format!(
                    "ZFS directory block chain ended early after {} of {total} entries",
                    entries.len()
                )));
            }
            if !visited.insert(block_offset) {
                return Err(VfsError::InvalidZfs(format!(
                    "cyclic ZFS directory block chain at offset {block_offset}"
                )));
            }

            let start = block_offset as usize;
            let remaining = total - entries.len();
            let count_in_block = remaining.min(header.entries_per_block as usize);
            let needed = header
                .block_byte_size_for(count_in_block)
                .ok_or_else(|| VfsError::InvalidZfs("ZFS directory block size overflow".into()))?;
            let end = start
                .checked_add(needed)
                .ok_or_else(|| VfsError::InvalidZfs("ZFS block offset overflow".into()))?;
            if end > data.len() {
                return Err(VfsError::InvalidZfs(format!(
                    "ZFS directory block at {start}..{end} exceeds archive length {}",
                    data.len()
                )));
            }

            let (next_block, mut block_entries) =
                Self::parse_block(&header, &data[start..end], remaining)?;
            if first_block {
                header.next_block_offset = next_block;
                first_block = false;
            }
            entries.append(&mut block_entries);
            block_offset = next_block;
        }

        Ok(Self::from_parts(header, entries))
    }

    pub fn parse_from_reader<R: Read + Seek>(reader: &mut R) -> VfsResult<Self> {
        reader.seek(SeekFrom::Start(0))?;
        let mut hdr_buf = [0u8; ZFS_HEADER_SIZE];
        reader.read_exact(&mut hdr_buf).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                VfsError::InvalidZfs("truncated ZFS header".into())
            } else {
                VfsError::Io(e)
            }
        })?;

        let mut header = ZfsHeader::parse(&hdr_buf)?;
        let total = header.file_count as usize;
        if total == 0 {
            return Ok(Self::from_parts(header, Vec::new()));
        }

        let mut entries = Vec::with_capacity(total);
        let mut block_offset = header.first_block_offset;
        let mut visited = HashSet::new();
        let mut first_block = true;
        let mut block_buf = Vec::new();

        while entries.len() < total {
            if block_offset == 0 {
                return Err(VfsError::InvalidZfs(format!(
                    "ZFS directory block chain ended early after {} of {total} entries",
                    entries.len()
                )));
            }
            if !visited.insert(block_offset) {
                return Err(VfsError::InvalidZfs(format!(
                    "cyclic ZFS directory block chain at offset {block_offset}"
                )));
            }

            let remaining = total - entries.len();
            let count_in_block = remaining.min(header.entries_per_block as usize);
            let needed = header
                .block_byte_size_for(count_in_block)
                .ok_or_else(|| VfsError::InvalidZfs("ZFS directory block size overflow".into()))?;

            reader.seek(SeekFrom::Start(u64::from(block_offset)))?;
            block_buf.resize(needed, 0);
            reader.read_exact(&mut block_buf).map_err(|e| {
                if e.kind() == std::io::ErrorKind::UnexpectedEof {
                    VfsError::InvalidZfs(format!(
                        "truncated ZFS directory block at offset {block_offset}"
                    ))
                } else {
                    VfsError::Io(e)
                }
            })?;

            let (next_block, mut block_entries) =
                Self::parse_block(&header, &block_buf, remaining)?;
            if first_block {
                header.next_block_offset = next_block;
                first_block = false;
            }
            entries.append(&mut block_entries);
            block_offset = next_block;
        }

        Ok(Self::from_parts(header, entries))
    }

    pub fn entries(&self) -> &[ZfsEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&ZfsEntry> {
        self.index
            .get(&name.to_ascii_lowercase())
            .map(|&idx| &self.entries[idx])
    }

    pub fn read_entry_from_slice(&self, data: &[u8], entry: &ZfsEntry) -> VfsResult<Vec<u8>> {
        self.ensure_readable_kind()?;
        let start = entry.offset as usize;
        let end = start
            .checked_add(entry.size as usize)
            .ok_or_else(|| VfsError::InvalidZfs("ZFS entry range overflow".into()))?;
        if end > data.len() {
            return Err(VfsError::InvalidZfs(format!(
                "ZFS entry '{}' range {start}..{end} exceeds archive size {}",
                entry.name,
                data.len()
            )));
        }
        Ok(data[start..end].to_vec())
    }

    pub fn read_entry_from_reader<R: Read + Seek>(
        &self,
        reader: &mut R,
        entry: &ZfsEntry,
    ) -> VfsResult<Vec<u8>> {
        self.ensure_readable_kind()?;
        reader.seek(SeekFrom::Start(u64::from(entry.offset)))?;
        let mut buf = vec![0u8; entry.size as usize];
        reader.read_exact(&mut buf).map_err(|e| {
            if e.kind() == std::io::ErrorKind::UnexpectedEof {
                VfsError::InvalidZfs(format!(
                    "truncated ZFS member '{}' at offset {} (size {})",
                    entry.name, entry.offset, entry.size
                ))
            } else {
                VfsError::Io(e)
            }
        })?;
        Ok(buf)
    }

    fn ensure_readable_kind(&self) -> VfsResult<()> {
        match self.header.kind {
            ZfsKind::Zfs3 => Ok(()),
            ZfsKind::Zfsf => Err(VfsError::UnsupportedCompression(
                "ZFSF LZO-compressed archive member extraction is not implemented".into(),
            )),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ZfsArchive {
    path: PathBuf,
    directory: ZfsDirectory,
}

impl ZfsArchive {
    pub fn open(path: impl AsRef<Path>) -> VfsResult<Self> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path)?;
        let directory = ZfsDirectory::parse_from_reader(&mut file)?;
        Ok(Self { path, directory })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn directory(&self) -> &ZfsDirectory {
        &self.directory
    }

    pub fn get(&self, name: &str) -> Option<&ZfsEntry> {
        self.directory.get(name)
    }

    pub fn read_entry(&self, entry: &ZfsEntry) -> VfsResult<Vec<u8>> {
        let mut file = File::open(&self.path)?;
        self.directory.read_entry_from_reader(&mut file, entry)
    }

    pub fn read_bytes(&self, name: &str) -> VfsResult<Vec<u8>> {
        let entry = self
            .directory
            .get(name)
            .ok_or_else(|| VfsError::NotFound(name.to_string()))?;
        self.read_entry(entry)
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn decode_latin1_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    bytes[..end].iter().map(|&b| b as char).collect()
}

#[cfg(test)]
pub(crate) fn build_test_zfs(
    magic: [u8; 4],
    entries_per_block: u32,
    files: &[(&str, &[u8])],
) -> Vec<u8> {
    let name_len = 16usize;
    let entry_size = name_len + ENTRY_META_SIZE;
    let per_block = entries_per_block.max(1) as usize;
    let block_size = 4 + per_block * entry_size;
    let num_blocks = if files.is_empty() {
        1
    } else {
        files.len().div_ceil(per_block)
    };

    let mut out = Vec::new();
    out.extend_from_slice(&magic);
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(name_len as u32).to_le_bytes());
    out.extend_from_slice(&(per_block as u32).to_le_bytes());
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(ZFS_HEADER_SIZE as u32).to_le_bytes());

    let mut block_offsets = Vec::with_capacity(num_blocks);
    let mut data_offsets = Vec::with_capacity(files.len());
    let mut cursor = ZFS_HEADER_SIZE;

    for block_idx in 0..num_blocks {
        block_offsets.push(cursor as u32);
        cursor += block_size;
        let start = block_idx * per_block;
        let end = (start + per_block).min(files.len());
        for (_, data) in &files[start..end] {
            data_offsets.push(cursor as u32);
            cursor += data.len();
        }
    }

    for block_idx in 0..num_blocks {
        let next_off = block_offsets.get(block_idx + 1).copied().unwrap_or(0);
        out.extend_from_slice(&next_off.to_le_bytes());
        let start = block_idx * per_block;
        let end = (start + per_block).min(files.len());
        for slot in 0..per_block {
            if start + slot < end {
                let idx = start + slot;
                let (name, data) = files[idx];
                let mut name_buf = [0u8; 16];
                let raw = name.as_bytes();
                let copy_len = raw.len().min(16);
                name_buf[..copy_len].copy_from_slice(&raw[..copy_len]);
                out.extend_from_slice(&name_buf);
                out.extend_from_slice(&data_offsets[idx].to_le_bytes());
                out.extend_from_slice(&(idx as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&940_998_322u32.to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
            } else {
                out.extend_from_slice(&vec![0u8; entry_size]);
            }
        }
        for (_, data) in &files[start..end] {
            out.extend_from_slice(data);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn parse_multi_block_zfs3_slice_and_reader() {
        let raw = build_test_zfs(
            ZFS3_MAGIC,
            2,
            &[
                ("alpha.txt", b"hello"),
                ("BETA.BIN", b"\x01\x02\x03\x04"),
                ("gamma.vdf", b"vehicle-def"),
                ("delta.cfg", b"k=v"),
                ("eps.mrm", b"terrain-data"),
            ],
        );

        let dir_slice = ZfsDirectory::parse_from_slice(&raw).unwrap();
        let mut cursor = Cursor::new(&raw);
        let dir_reader = ZfsDirectory::parse_from_reader(&mut cursor).unwrap();

        assert_eq!(dir_slice, dir_reader);
        assert_eq!(dir_slice.header.kind, ZfsKind::Zfs3);
        assert_eq!(dir_slice.len(), 5);
        assert_eq!(dir_slice.entries[0].name, "alpha.txt");
        assert_eq!(dir_slice.entries[4].name, "eps.mrm");

        let beta = dir_slice.get("beta.bin").unwrap();
        assert_eq!(
            dir_slice.read_entry_from_slice(&raw, beta).unwrap(),
            b"\x01\x02\x03\x04"
        );
        assert_eq!(
            dir_reader
                .read_entry_from_reader(&mut cursor, beta)
                .unwrap(),
            b"\x01\x02\x03\x04"
        );
    }

    #[test]
    fn zfsf_parses_directory_and_reports_unsupported_compression() {
        let raw = build_test_zfs(ZFSF_MAGIC, 4, &[("test.bin", b"compressed")]);
        let dir = ZfsDirectory::parse_from_slice(&raw).unwrap();
        assert_eq!(dir.header.kind, ZfsKind::Zfsf);
        assert_eq!(dir.len(), 1);
        let entry = dir.get("TEST.BIN").unwrap();
        let err = dir.read_entry_from_slice(&raw, entry).unwrap_err();
        assert!(matches!(err, VfsError::UnsupportedCompression(_)));
    }

    #[test]
    fn rejects_invalid_magic_and_cycles() {
        assert!(matches!(
            ZfsDirectory::parse_from_slice(b"NOPE"),
            Err(VfsError::InvalidZfs(_))
        ));

        let mut raw = build_test_zfs(ZFS3_MAGIC, 1, &[("a.bin", b"1"), ("b.bin", b"2")]);
        raw[0x1C..0x20].copy_from_slice(&(ZFS_HEADER_SIZE as u32).to_le_bytes());
        assert!(matches!(
            ZfsDirectory::parse_from_slice(&raw),
            Err(VfsError::InvalidZfs(_))
        ));
    }
}
