use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::provider::VfsResult;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WhereConfig {
    entries: BTreeMap<String, Vec<String>>,
}

impl WhereConfig {
    pub fn parse(text: &str) -> Self {
        let mut entries: BTreeMap<String, Vec<String>> = BTreeMap::new();

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty()
                || line.starts_with('#')
                || line.starts_with("//")
                || line.starts_with(';')
            {
                continue;
            }

            let Some((raw_ext, raw_dirs)) = line.split_once('=') else {
                continue;
            };

            let ext = normalize_ext(raw_ext);
            if ext.is_empty() {
                continue;
            }

            let dirs = entries.entry(ext).or_default();
            for segment in raw_dirs.split(';') {
                if let Some(norm) = normalize_rel_dir(segment)
                    && !dirs
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(&norm))
                {
                    dirs.push(norm);
                }
            }
        }

        Self { entries }
    }

    pub fn from_file(path: impl AsRef<Path>) -> VfsResult<Self> {
        let text = fs::read_to_string(path)?;
        Ok(Self::parse(&text))
    }

    pub fn default_i82() -> Self {
        Self::parse(DEFAULT_WHERE_CONFIG)
    }

    pub fn dirs_for_ext(&self, ext: &str) -> Option<&[String]> {
        let key = normalize_ext(ext);
        self.entries.get(&key).map(Vec::as_slice)
    }

    pub fn all_dirs(&self) -> Vec<String> {
        let mut dirs = Vec::new();
        for list in self.entries.values() {
            for dir in list {
                if !dirs
                    .iter()
                    .any(|existing: &String| existing.eq_ignore_ascii_case(dir))
                {
                    dirs.push(dir.clone());
                }
            }
        }
        dirs
    }

    pub fn extensions(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    pub fn entries(&self) -> &BTreeMap<String, Vec<String>> {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn normalize_ext(raw: &str) -> String {
    raw.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn normalize_rel_dir(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut path = trimmed.replace('\\', "/");
    while let Some(stripped) = path.strip_prefix("./") {
        path = stripped.to_string();
    }
    let path = path.trim_start_matches('/').trim_end_matches('/');
    if path.is_empty() || path == "." {
        Some(String::new())
    } else {
        Some(path.to_string())
    }
}

const DEFAULT_WHERE_CONFIG: &str = "\
aim = .\\data;.\\addon
avi = .\\data;.\\addon
bmp = .\\data;.\\data\\shell;.\\data\\shell\\nsassets;.\\paint;.\\addon
cdf = .\\data;.\\addon
cfg = .\\data;.\\addon
def = .\\data;.\\addon
fnt = .\\data;.\\addon
fsm = .\\data;.\\addon
h8u = .\\data;.\\addon
ixp = .\\data;.\\addon
jpg = .\\data;.\\paint;.\\paint\\cache;.\\addon
ldl = .\\data\\shell\\ldl;.\\addon
lmf = .\\data;.\\addon
map = .\\data;.\\addon
met = .\\data;.\\addon
mrm = .\\data;.\\addon
mr~ = .\\data;.\\addon
msa = .\\data;.\\addon
obx = .\\data;.\\addon
ppm = .\\data;.\\addon
sav = .\\save;.\\addon
sbx = .\\data;.\\addon
six = .\\data;.\\addon
slc = .\\data;.\\addon
stf = .\\data;.\\addon
tga = .\\data;.\\paint;.\\paint\\cache;.\\data\\shell;.\\addon
txt = .\\data;.\\data\\shell;.\\addon
vdf = .\\data;.\\variant;.\\addon
vol = .\\data;.\\addon
wav = .\\data;.\\data\\vo;.\\addon
wdf = .\\data;.\\addon
wld = .\\data;.\\addon
x = .\\data;.\\addon
";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_paths_crlf_and_deduplicates_extensions() {
        let sample = "\
# comment\r\n\
MSA = .\\data;.\\addon\r\n\
bmp = .\\data;.\\data\\shell;.\\paint;.\\addon\r\n\
met = .\\data;.\\addon\r\n\
met = .\\data;.\\addon;.\\extra\r\n\
mr~ = .\\data;.\\addon\r\n\
";
        let cfg = WhereConfig::parse(sample);
        assert_eq!(
            cfg.dirs_for_ext("msa"),
            Some(&["data".to_string(), "addon".to_string()][..])
        );
        assert_eq!(
            cfg.dirs_for_ext(".MSA"),
            Some(&["data".to_string(), "addon".to_string()][..])
        );
        assert_eq!(
            cfg.dirs_for_ext("bmp"),
            Some(
                &[
                    "data".to_string(),
                    "data/shell".to_string(),
                    "paint".to_string(),
                    "addon".to_string()
                ][..]
            )
        );
        assert_eq!(
            cfg.dirs_for_ext("met"),
            Some(&["data".to_string(), "addon".to_string(), "extra".to_string()][..])
        );
        assert_eq!(
            cfg.dirs_for_ext("mr~"),
            Some(&["data".to_string(), "addon".to_string()][..])
        );
    }

    #[test]
    fn default_config_includes_core_extensions() {
        let cfg = WhereConfig::default_i82();
        assert!(cfg.dirs_for_ext("mrm").is_some());
        assert!(cfg.dirs_for_ext("mr~").is_some());
        assert!(cfg.dirs_for_ext("vdf").is_some());
        assert!(cfg.dirs_for_ext("wav").is_some());
        assert!(cfg.all_dirs().iter().any(|d| d == "addon"));
    }
}
