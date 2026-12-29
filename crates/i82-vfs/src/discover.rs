use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const CONFIG_FILE_NAME: &str = "open82_config.json";
const ENV_GAME_DIR: &str = "OPEN82_GAME_DIR";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open82Config {
    pub game_dir: Option<PathBuf>,
}

pub fn is_valid_game_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join("i82.zfs").is_file() || dir.join("I82.ZFS").is_file() {
        return true;
    }
    std::fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            entry.path().is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|name| name.eq_ignore_ascii_case("i82.zfs"))
        })
}

pub fn normalize_game_dir(picked: &Path) -> Option<PathBuf> {
    if is_valid_game_dir(picked) {
        return Some(picked.to_path_buf());
    }
    if let Some(parent) = picked.parent() {
        if is_valid_game_dir(parent) {
            return Some(parent.to_path_buf());
        }
        if let Some(grandparent) = parent.parent()
            && is_valid_game_dir(grandparent)
        {
            return Some(grandparent.to_path_buf());
        }
    }
    if let Ok(entries) = std::fs::read_dir(picked) {
        for entry in entries.filter_map(Result::ok) {
            let p = entry.path();
            if is_valid_game_dir(&p) {
                return Some(p);
            }
        }
    }
    None
}

pub fn config_file_path() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let portable = dir.join(CONFIG_FILE_NAME);
        if portable.is_file() {
            return Some(portable);
        }
    }
    user_config_dir().map(|d| d.join(CONFIG_FILE_NAME))
}

fn user_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return Some(PathBuf::from(appdata).join("Open82"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return Some(PathBuf::from(profile).join("Open82"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return Some(
                PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("Open82"),
            );
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return Some(PathBuf::from(xdg).join("open82"));
        }
        if let Some(home) = std::env::var_os("HOME") {
            return Some(PathBuf::from(home).join(".config").join("open82"));
        }
    }
    None
}

pub fn load_config_from(path: &Path) -> Option<Open82Config> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_config_to(path: &Path, cfg: &Open82Config) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(cfg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    std::fs::write(path, json)
}

pub fn load_saved_game_dir() -> Option<PathBuf> {
    let cfg_path = config_file_path()?;
    let cfg = load_config_from(&cfg_path)?;
    let dir = cfg.game_dir?;
    normalize_game_dir(&dir)
}

pub fn save_game_dir(dir: &Path) {
    let Some(cfg_path) = config_file_path() else {
        return;
    };
    let canonical = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    let _ = save_config_to(
        &cfg_path,
        &Open82Config {
            game_dir: Some(canonical),
        },
    );
}

pub fn candidate_game_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(env_dir) = std::env::var_os(ENV_GAME_DIR)
        && !env_dir.is_empty()
    {
        out.push(PathBuf::from(env_dir));
    }
    out.push(PathBuf::from(".game-data/i82"));
    out.push(PathBuf::from("i82"));
    out.push(PathBuf::from("game-data/i82"));
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        out.push(exe_dir.join("i82"));
        out.push(exe_dir.join("game-data"));
        out.push(exe_dir.join(".game-data").join("i82"));
    }

    #[cfg(target_os = "windows")]
    {
        for drive in ["C:", "D:", "E:", "G:"] {
            for rel in [
                r"GOG Games\Interstate '82",
                r"GOG Games\Interstate 82",
                r"Program Files (x86)\GOG Galaxy\Games\Interstate '82",
                r"Program Files (x86)\GOG.com\Interstate '82",
                r"Program Files (x86)\Activision\Interstate '82",
                r"Program Files\Activision\Interstate '82",
                r"Games\Interstate '82",
                r"Games\Interstate 82",
            ] {
                out.push(PathBuf::from(format!(r"{drive}\{rel}")));
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            for rel in [
                "GOG Games/Interstate '82",
                "GOG Games/Interstate 82",
                "Games/Interstate '82",
                "Games/Interstate 82",
                "Applications/Interstate '82",
            ] {
                out.push(h.join(rel));
            }
        }
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        if let Some(home) = std::env::var_os("HOME") {
            let h = PathBuf::from(home);
            for rel in [
                "GOG Games/Interstate '82",
                "GOG Games/Interstate 82",
                "Games/Interstate '82",
                "Games/Interstate 82",
                ".local/share/open82/i82",
            ] {
                out.push(h.join(rel));
            }
        }
    }

    out
}

pub fn detect_installed_game_dir() -> Option<PathBuf> {
    candidate_game_dirs()
        .into_iter()
        .find_map(|p| normalize_game_dir(&p))
}

pub fn resolve_web_dir(explicit: Option<&Path>) -> Result<Option<PathBuf>, String> {
    if let Some(dir) = explicit {
        if !dir.is_dir() {
            return Err(format!("--web-dir {} is not a directory", dir.display()));
        }
        return Ok(Some(dir.to_path_buf()));
    }
    if Path::new("web").is_dir() {
        return Ok(Some(PathBuf::from("web")));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for candidate in [
            exe_dir.join("web"),
            exe_dir.join("../Resources/web"),
            exe_dir.join("../share/open82/web"),
        ] {
            if candidate.is_dir() {
                return Ok(Some(candidate));
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_finds_game_dir_from_root_subfolder_and_parent() {
        let base =
            std::env::temp_dir().join(format!("open82_discover_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let i82_dir = base.join("Interstate82");
        let sub = i82_dir.join("Data").join("Shell");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(i82_dir.join("I82.ZFS"), b"ZFS3").unwrap();

        assert!(is_valid_game_dir(&i82_dir));
        assert_eq!(
            normalize_game_dir(&i82_dir).as_deref(),
            Some(i82_dir.as_path())
        );
        assert_eq!(normalize_game_dir(&sub).as_deref(), Some(i82_dir.as_path()));
        assert_eq!(
            normalize_game_dir(&base).as_deref(),
            Some(i82_dir.as_path())
        );

        let cfg_path = base.join("open82_config.json");
        save_config_to(
            &cfg_path,
            &Open82Config {
                game_dir: Some(i82_dir.clone()),
            },
        )
        .unwrap();
        let loaded = load_config_from(&cfg_path).unwrap();
        assert_eq!(loaded.game_dir.as_deref(), Some(i82_dir.as_path()));

        let _ = std::fs::remove_dir_all(&base);
    }
}
