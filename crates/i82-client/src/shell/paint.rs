//! Own paint jobs: bringing a picture in, and showing it to the other players of a room.
//!
//! A picture goes to the room's file store under a name made from its contents, so two players
//! can use the same file name and nobody can put a file in the place of another.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use bevy::platform::time::Instant;
use bevy::prelude::*;
use i82_formats::image_fmt::{decode_texture_by_ext, decode_tga};
use i82_vfs::{MemoryOverlayProvider, VfsProvider, sha256_hex};

use super::state::ShellCatalogRes;

const SIDE: u32 = 256;
/// A 256x256 picture with four bytes a pixel, a header and some notes.
const MAX_BYTES: usize = 300_000;
const HASH_LEN: usize = 16;
#[cfg(target_arch = "wasm32")]
const STORE_PREFIX: &str = "open82_paint_";

/// Seconds until a failed transfer is tried again, and how often that happens.
const RETRY_SECS: u64 = 5;
const MAX_TRIES: u32 = 6;

/// A finished transfer: the name, and the picture if this was a download that worked.
type Arrived = Arc<Mutex<Vec<(String, Option<Vec<u8>>)>>>;

#[derive(Default)]
pub struct PaintShare {
    /// File name here and the name the others know it by; `None` if the file is no good.
    names: HashMap<String, Option<String>>,
    /// Files of this room that were sent or asked for.
    done: HashSet<String>,
    arrived: Arrived,
    /// How often each transfer failed, and when the last time was.
    failed: HashMap<String, (u32, Instant)>,
}

/// `lit_0123456789abcdef.tga`
pub fn is_shared_name(name: &str) -> bool {
    name.strip_suffix(".tga").is_some_and(|stem| {
        stem.len() == 4 + HASH_LEN
            && stem.as_bytes()[3] == b'_'
            && stem.as_bytes()[..3]
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            && stem.as_bytes()[4..]
                .iter()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

fn hash_of(bytes: &[u8]) -> String {
    sha256_hex(bytes)[..HASH_LEN].to_string()
}

fn is_paint(bytes: &[u8]) -> bool {
    bytes.len() <= MAX_BYTES
        // The size in the header first: a small file can claim to be enormous.
        && bytes.get(12..16) == Some(&[0, 1, 0, 1])
        && decode_tga(bytes).is_ok_and(|p| (p.width, p.height) == (SIDE, SIDE))
}

impl PaintShare {
    /// A new room knows none of our files.
    pub fn enter_room(&mut self) {
        self.done.clear();
        self.failed.clear();
        self.arrived.lock().expect("paints").clear();
    }

    /// A file here was replaced.
    pub fn forget(&mut self, name: &str) {
        self.names.remove(name);
    }

    /// The name the others know our picture by, or `None` for a paint of the game.
    pub fn shared_name(
        &mut self,
        paint: &str,
        catalog: &ShellCatalogRes,
        vfs: &dyn VfsProvider,
    ) -> Option<String> {
        if !catalog.is_own_paint(paint) {
            return None;
        }
        if let Some(known) = self.names.get(paint) {
            return known.clone();
        }
        // Not loaded yet in a browser: ask again next time.
        let bytes = vfs.read_bytes(paint).ok()?;
        let shared = if is_paint(&bytes) {
            paint
                .get(..3)
                .map(|car| format!("{}_{}.tga", car.to_ascii_lowercase(), hash_of(&bytes)))
                .filter(|name| is_shared_name(name))
        } else {
            warn!("{paint} is not a 256x256 .tga picture, so other players will not see it");
            None
        };
        self.names.insert(paint.to_string(), shared.clone());
        shared
    }

    /// Sends the picture once per room. `url` is the room's file store.
    pub fn send(
        &mut self,
        paint: &str,
        shared: &str,
        url: &str,
        token: &str,
        vfs: &dyn VfsProvider,
    ) {
        if self.done.contains(shared) {
            return;
        }
        let Ok(bytes) = vfs.read_bytes(paint) else {
            return;
        };
        self.done.insert(shared.to_string());
        let mut req = ehttp::Request::post(format!("{url}/{shared}"), bytes);
        req.headers = ehttp::Headers::new(&[
            ("Accept", "*/*"),
            ("Content-Type", "application/octet-stream"),
            ("x-i82-mod-token", token),
        ]);
        let (paint, shared, arrived) =
            (paint.to_string(), shared.to_string(), self.arrived.clone());
        ehttp::fetch(req, move |res| {
            let why = match res {
                Ok(r) if r.ok => return info!("Other players can now see {paint}"),
                Ok(r) => format!("HTTP {}", r.status),
                Err(err) => err,
            };
            warn!("{paint} could not be sent: {why}");
            arrived.lock().expect("paints").push((shared, None));
        });
    }

    /// Gets a picture that another player sent to the room.
    pub fn ask_for(&mut self, name: &str, url: &str, vfs: &dyn VfsProvider) {
        if !is_shared_name(name) || vfs.exists(name) || !self.done.insert(name.to_string()) {
            return;
        }
        let (arrived, name) = (self.arrived.clone(), name.to_string());
        ehttp::fetch(ehttp::Request::get(format!("{url}/{name}")), move |res| {
            let bytes = match res {
                Ok(r) if r.ok => Some(r.bytes),
                Ok(r) => {
                    warn!("Paint {name} of another player: HTTP {}", r.status);
                    None
                }
                Err(err) => {
                    warn!("Paint {name} of another player: {err}");
                    None
                }
            };
            arrived.lock().expect("paints").push((name, bytes));
        });
    }

    /// Cars that wait for these pictures put them on by themselves.
    pub fn take_arrived(&mut self, overlay: &MemoryOverlayProvider) {
        for (name, bytes) in self.arrived.lock().expect("paints").drain(..) {
            match bytes {
                Some(bytes) if is_paint(&bytes) && name[4..].starts_with(&hash_of(&bytes)) => {
                    overlay.insert(name, bytes);
                    continue;
                }
                Some(_) => warn!("Paint {name} of another player is damaged"),
                None => {}
            }
            let (tries, at) = self.failed.entry(name).or_insert((0, Instant::now()));
            (*tries, *at) = (*tries + 1, Instant::now());
        }
        for (name, (tries, at)) in &mut self.failed {
            if *tries < MAX_TRIES && at.elapsed().as_secs() >= RETRY_SECS {
                *at = Instant::now();
                self.done.remove(name);
            }
        }
    }
}

/// Turns a picked file into a paint for the car with these three letters: its name and the .tga.
pub fn import(file: &str, bytes: &[u8], car: &str) -> Result<(String, Vec<u8>), String> {
    const BAD: &str = "This is not a valid paint job file. It must be a .tga or .bmp picture of 256 by 256 pixels.";
    let low = file.trim().to_ascii_lowercase();
    let (stem, ext) = low.rsplit_once('.').ok_or(BAD)?;
    if !matches!(ext, "tga" | "bmp") || bytes.len() > 4 * MAX_BYTES {
        return Err(BAD.into());
    }
    let picture = decode_texture_by_ext(&low, bytes).map_err(|_| BAD)?;
    if (picture.width, picture.height) != (SIDE, SIDE) {
        return Err(format!(
            "{BAD} This one is {} by {}.",
            picture.width, picture.height
        ));
    }
    let clean: String = stem
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let rest = clean.strip_prefix(car).unwrap_or(&clean);
    let rest = if rest.is_empty() { "own" } else { rest };
    let name = format!("{car}{}.tga", &rest[..rest.len().min(20)]);
    let tga = if ext == "tga" && is_paint(bytes) {
        bytes.to_vec()
    } else {
        encode_tga(&picture.rgba8, picture.has_alpha)
    };
    Ok((name, tga))
}

fn encode_tga(rgba: &[u8], alpha: bool) -> Vec<u8> {
    let (bits, flags) = if alpha { (32, 0x28) } else { (24, 0x20) };
    // Uncompressed colour, first row on top.
    let mut out = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, bits, flags];
    for [r, g, b, a] in rgba.as_chunks::<4>().0 {
        out.extend_from_slice(&[*b, *g, *r]);
        if alpha {
            out.push(*a);
        }
    }
    out
}

/// Keeps an imported paint for the next start.
#[cfg(not(target_arch = "wasm32"))]
pub fn keep(name: &str, bytes: &[u8], game_dir: Option<&std::path::PathBuf>) -> Result<(), String> {
    let dir = game_dir.ok_or("there is no game folder")?;
    let folder = ["paint", "Paint", "PAINT"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_dir())
        .unwrap_or_else(|| dir.join("paint"));
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    std::fs::write(folder.join(name), bytes).map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

/// One character per byte, as browser storage holds text only.
#[cfg(target_arch = "wasm32")]
pub fn keep(name: &str, bytes: &[u8], _: Option<&std::path::PathBuf>) -> Result<(), String> {
    let text: String = bytes.iter().map(|&b| char::from(b)).collect();
    storage()
        .ok_or("this browser blocks storage for this page")?
        .set_item(&format!("{STORE_PREFIX}{name}"), &text)
        .map_err(|_| "this browser's storage is full".to_string())
}

/// The paints imported earlier in this browser.
#[cfg(target_arch = "wasm32")]
pub fn restore(overlay: &MemoryOverlayProvider) -> Vec<String> {
    let Some(store) = storage() else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for i in 0..store.length().unwrap_or(0) {
        let Some(key) = store.key(i).ok().flatten() else {
            continue;
        };
        let Some(name) = key.strip_prefix(STORE_PREFIX) else {
            continue;
        };
        if let Some(text) = store.get_item(&key).ok().flatten() {
            let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
            if is_paint(&bytes) {
                overlay.insert(name, bytes);
                names.push(name.to_string());
            } else {
                warn!("The stored paint {name} is damaged");
            }
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Vec<u8> {
        (0..SIDE * SIDE)
            .flat_map(|i| [i as u8, (i >> 8) as u8, 7, 255])
            .collect()
    }

    #[test]
    fn a_picture_becomes_a_paint_of_the_car() {
        let tga = encode_tga(&picture(), false);
        assert!(is_paint(&tga));
        assert_eq!(decode_tga(&tga).unwrap().rgba8, picture());
        let (name, bytes) = import("My Flame!.TGA", &tga, "lit").unwrap();
        assert_eq!((name.as_str(), &bytes), ("litmyflame.tga", &tga));
        assert_eq!(import("lit07.tga", &tga, "lit").unwrap().0, "lit07.tga");
        assert!(import("lit07.png", &tga, "lit").is_err());
        assert!(import("lit07.tga", &tga[..900], "lit").is_err());
    }

    #[test]
    fn a_shared_paint_arrives_only_undamaged() {
        let tga = encode_tga(&picture(), false);
        let overlay = MemoryOverlayProvider::new();
        overlay.insert("litflame.tga", tga.clone());
        let catalog = ShellCatalogRes {
            own_paints: vec!["litflame.tga".into()],
            ..Default::default()
        };
        let mut share = PaintShare::default();
        assert_eq!(share.shared_name("lit01.tga", &catalog, &overlay), None);
        let name = share
            .shared_name("litflame.tga", &catalog, &overlay)
            .unwrap();
        assert!(is_shared_name(&name), "{name}");
        for bad in ["litstock.tga", "lit_0123.tga", "../_0123456789abcdef.tga"] {
            assert!(!is_shared_name(bad));
        }

        let other = MemoryOverlayProvider::new();
        let mut broken = tga.clone();
        broken[500] ^= 1;
        share
            .arrived
            .lock()
            .unwrap()
            .push((name.clone(), Some(broken)));
        share.take_arrived(&other);
        assert!(!other.exists(&name));
        // It is asked for again after a while.
        share.done.insert(name.clone());
        share.take_arrived(&other);
        assert!(share.done.contains(&name));
        share.failed.get_mut(&name).unwrap().1 -= std::time::Duration::from_secs(RETRY_SECS);
        share.take_arrived(&other);
        assert!(!share.done.contains(&name));
        share
            .arrived
            .lock()
            .unwrap()
            .push((name.clone(), Some(tga)));
        share.take_arrived(&other);
        assert!(other.exists(&name));
    }
}
