pub mod mp;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Query, ws::WebSocketUpgrade};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, extract::State};
use i82_formats::ascii::{
    ChassisGridDef, MountedItem, decode_i82_text, parse_cdf, parse_chassis_grid, parse_msa,
    parse_vdf, parse_wdf,
};
use i82_formats::image_fmt::{RimfPixelFormat, decode_bmp, decode_tga, parse_rimf};
use i82_vfs::{LocalDirProvider, VfsError, VfsIndex, VfsProvider, ZfsArchive, sha256_hex};
use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;

use crate::mp::MpHub;

const INDEX_CACHE_CONTROL: &str = "public, max-age=60";
const FILE_CACHE_CONTROL: &str = "public, max-age=31536000, immutable";
const I82_TEXT: &str = "text/plain; charset=windows-1252";
const CONTENT_TYPES: &[(&str, &str)] = &[
    ("msa", I82_TEXT),
    ("stf", I82_TEXT),
    ("cdf", I82_TEXT),
    ("vdf", I82_TEXT),
    ("wdf", I82_TEXT),
    ("def", I82_TEXT),
    ("map", I82_TEXT),
    ("slc", I82_TEXT),
    ("cfg", I82_TEXT),
    ("txt", I82_TEXT),
    ("bmp", "image/bmp"),
    ("tga", "image/x-tga"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
];

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub game_dir: PathBuf,
    pub bind: String,
    pub serve_assets: bool,
    pub compute_hashes: bool,
    pub web_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArenaInfo {
    pub id: String,
    pub file: String,
    pub description: String,
    pub terrain_file: String,
    pub music_track: Option<u32>,
    pub instant_action: bool,
    pub underground: bool,
    pub spawns: usize,
    pub ctf_bases: usize,
    pub regen_pads: usize,
    pub is_custom: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleVariantEntry {
    pub vdf: String,
    pub variant_name: String,
    pub cost: u32,
    pub engine: u32,
    pub transmission: u32,
    pub suspension: u32,
    pub brakes: u32,
    pub paint: Option<String>,
    pub weapons: Vec<MountedItem>,
    pub specials: Vec<MountedItem>,
    pub shields: Vec<MountedItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VehicleCatalogEntry {
    pub vdf: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub class: String,
    pub grid_key: String,
    pub chassis: String,
    pub cost: u32,
    pub weight_lb: f32,
    pub armor: u32,
    pub internal: u32,
    pub engine_power: f32,
    pub engine_power_tiers: Vec<f32>,
    pub coef_drag: f32,
    pub snap_file: String,
    pub silhouette_file: String,
    pub paints: Vec<String>,
    #[serde(default)]
    pub custom_paints: Vec<String>,
    pub weapons: Vec<String>,
    pub variants: Vec<VehicleVariantEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeaponCatalogEntry {
    pub id: String,
    pub file_stem: String,
    pub name: String,
    pub manuf: String,
    pub description: String,
    pub kind: String,
    pub mount_point: String,
    pub width: u32,
    pub height: u32,
    pub mask: u32,
    pub item_type: u32,
    pub turreted: bool,
    pub sprite_file: String,
    pub image_width: u32,
    pub image_height: u32,
    pub damage: u32,
    pub ammo: u32,
    pub armor_points: u32,
    pub cost: u32,
    pub weight: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstantPresetEntry {
    pub name: String,
    pub description: String,
    pub arena: String,
    pub mode: String,
    pub max_players: u32,
    pub ai_bots: u32,
    pub condition_limit: u32,
    pub time_limit_min: u32,
    pub ais_file: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpgradeTierInfo {
    pub name: String,
    pub cost: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GarageCatalog {
    pub vehicles: Vec<VehicleCatalogEntry>,
    pub weapons: Vec<WeaponCatalogEntry>,
    pub grids: BTreeMap<String, ChassisGridDef>,
    pub instant_presets: Vec<InstantPresetEntry>,
    pub engine_tiers: Vec<UpgradeTierInfo>,
    pub transmission_tiers: Vec<UpgradeTierInfo>,
    pub suspension_tiers: Vec<UpgradeTierInfo>,
    pub brakes_tiers: Vec<UpgradeTierInfo>,
    pub poetry_clips: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub vfs: Arc<LocalDirProvider>,
    pub index: Arc<VfsIndex>,
    pub arenas: Arc<Vec<ArenaInfo>>,
    pub vehicles: Arc<Vec<VehicleCatalogEntry>>,
    pub weapons: Arc<Vec<WeaponCatalogEntry>>,
    pub grids: Arc<BTreeMap<String, ChassisGridDef>>,
    pub instant_presets: Arc<Vec<InstantPresetEntry>>,
    pub poetry_clips: Arc<Vec<String>>,
    pub ui565: Option<Arc<ZfsArchive>>,
    pub game_dir: PathBuf,
    pub mp: Arc<MpHub>,
}

impl AppState {
    /// An `.msa` that fails to parse is reported on stderr and left out of the
    /// arena list; the file itself stays downloadable through `/assets/file/`.
    pub fn load(game_dir: impl AsRef<Path>, compute_hashes: bool) -> i82_vfs::VfsResult<Self> {
        let game_dir = game_dir.as_ref().to_path_buf();
        let vfs = Arc::new(LocalDirProvider::open(&game_dir)?);
        let index = Arc::new(vfs.build_index(compute_hashes)?);
        let arenas = Arc::new(scan_arenas(&vfs));
        let vehicles = Arc::new(scan_vehicles(&vfs, &game_dir));
        let weapons = Arc::new(scan_weapons(&vfs));
        let grids = Arc::new(scan_chassis_grids(&vfs));
        let instant_presets = Arc::new(scan_instant_presets(&game_dir));
        let poetry_clips = Arc::new(scan_poetry_clips(&game_dir));
        let ui565 = open_ui565_archive(&game_dir).map(Arc::new);
        let mut chassis_classes = std::collections::HashMap::new();
        for v in vehicles.iter() {
            let cls = if v.grid_key.is_empty() {
                v.class.clone()
            } else {
                v.grid_key.clone()
            };
            let cdf_low = v.chassis.to_ascii_lowercase();
            let stem = cdf_low.trim_end_matches(".cdf").to_string();
            chassis_classes.insert(cdf_low, cls.clone());
            chassis_classes.insert(stem, cls);
        }
        let mp = MpHub::with_vfs(chassis_classes, vfs.as_ref());
        Ok(Self {
            vfs,
            index,
            arenas,
            vehicles,
            weapons,
            grids,
            instant_presets,
            poetry_clips,
            ui565,
            game_dir,
            mp,
        })
    }
}

fn scan_chassis_grids(vfs: &LocalDirProvider) -> BTreeMap<String, ChassisGridDef> {
    let mut map = BTreeMap::new();
    for (key, file) in [
        ("Small", "cftsml00.def"),
        ("Medium", "cftmed00.def"),
        ("Large", "cftlrg00.def"),
        ("Other", "cftbus00.def"),
    ] {
        if let Ok(bytes) = vfs.read_bytes(file)
            && let Ok(grid) = parse_chassis_grid(&decode_i82_text(&bytes))
        {
            map.insert(key.to_string(), grid);
        }
    }
    map
}

fn decode_cstr(slice: &[u8]) -> String {
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

fn game_type_byte_to_mode(code: u8) -> &'static str {
    // Retail strings.ldl gametype0..4: 0=Scored, 1=Kill Fest, 2=Hot Potato, 3=Capture-the-Trout, 4=Race
    match code {
        0 => "scored",
        1 => "killfest",
        2 => "potato",
        3 => "ctt",
        4 => "race",
        _ => "killfest",
    }
}

fn parse_igames_cfg_bytes(bytes: &[u8]) -> Vec<InstantPresetEntry> {
    let mut out = Vec::new();
    // Exact Activision ANet dp_session_t (95 bytes, magic 0x5f) + 1-byte userFieldLen + I'82 userField payload.
    let mut off = 0usize;
    while off + 96 <= bytes.len() && bytes[off] == 0x5f {
        let user_len = bytes[off + 95] as usize;
        let rec_end = off + 96 + user_len;
        if rec_end > bytes.len() {
            break;
        }
        let rec = &bytes[off..rec_end];
        let hdr_max_players = rec[17] as u32;
        let name = decode_cstr(&rec[23..95]);
        let user = &rec[96..];
        let Some(desc_nul) = user.iter().position(|&b| b == 0) else {
            break;
        };
        let description = String::from_utf8_lossy(&user[..desc_nul])
            .trim()
            .to_string();
        let tail = &user[desc_nul + 1..];
        if tail.len() < 52 {
            break;
        }
        let mode = game_type_byte_to_mode(tail[0]).to_string();
        let max_players = u32::from_le_bytes([tail[5], tail[6], tail[7], tail[8]])
            .max(hdr_max_players)
            .clamp(2, 8);
        let condition_limit = u32::from_le_bytes([tail[9], tail[10], tail[11], tail[12]]);
        let time_limit_min = u32::from_le_bytes([tail[13], tail[14], tail[15], tail[16]]);
        let arena_raw = decode_cstr(&tail[47..]).to_ascii_lowercase();
        let arena = arena_raw.trim_end_matches(".msa").to_string();
        if !name.is_empty() && !arena.is_empty() {
            let idx = out.len();
            out.push(InstantPresetEntry {
                name,
                description,
                arena,
                mode,
                max_players,
                ai_bots: max_players.saturating_sub(1),
                condition_limit,
                time_limit_min,
                ais_file: format!("ais{idx:02}.cfg"),
            });
        }
        off = rec_end;
    }
    if !out.is_empty() {
        return out;
    }
    // Fallback for non-binary custom igames.cfg files.
    let mut strings: Vec<String> = Vec::new();
    let mut cur = Vec::new();
    for &b in bytes {
        if (0x20..=0x7e).contains(&b) {
            cur.push(b);
        } else {
            if cur.len() >= 5 {
                let s = String::from_utf8_lossy(&cur).trim().to_string();
                if !s.is_empty() {
                    strings.push(s);
                }
            }
            cur.clear();
        }
    }
    let mut i = 0;
    while i + 2 < strings.len() {
        if strings[i + 2].to_ascii_lowercase().ends_with(".msa") {
            let arena = strings[i + 2]
                .to_ascii_lowercase()
                .trim_end_matches(".msa")
                .to_string();
            let idx = out.len();
            out.push(InstantPresetEntry {
                name: strings[i].clone(),
                description: strings[i + 1].clone(),
                arena,
                mode: "killfest".to_string(),
                max_players: 4,
                ai_bots: 3,
                condition_limit: 0,
                time_limit_min: 0,
                ais_file: format!("ais{idx:02}.cfg"),
            });
            i += 3;
        } else {
            i += 1;
        }
    }
    out
}

fn scan_instant_presets(game_dir: &Path) -> Vec<InstantPresetEntry> {
    let cfg_path = game_dir.join("igames.cfg");
    match std::fs::read(&cfg_path) {
        Ok(bytes) => parse_igames_cfg_bytes(&bytes),
        Err(_) => Vec::new(),
    }
}

fn scan_poetry_clips(game_dir: &Path) -> Vec<String> {
    // Exact 23 retail SoundType: Poem entries from i82.zfs:master.vol Poetry_Data
    const RETAIL_POEMS: &[&str] = &[
        "ep001v01.wav",
        "ep002v00.wav",
        "ep003v00.wav",
        "ep004v00.wav",
        "ep005v00.wav",
        "ep007v00.wav",
        "ep008v00.wav",
        "ep009v00.wav",
        "ep011v00.wav",
        "ep023v00.wav",
        "gnta4v10.wav",
        "gnta4v11.wav",
        "gnta4v12.wav",
        "gntauv00.wav",
        "gntauv01.wav",
        "gntauv02.wav",
        "gntauv03.wav",
        "gntauv04.wav",
        "gntauv05.wav",
        "gntauv06.wav",
        "gntauv07.wav",
        "gntauv08.wav",
        "gntauv09.wav",
    ];
    let mut out = Vec::new();
    for rel in ["Data/VO", "data/vo"] {
        let dir = game_dir.join(rel);
        if let Ok(rd) = std::fs::read_dir(dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().to_string();
                let low = name.to_ascii_lowercase();
                if RETAIL_POEMS.contains(&low.as_str()) {
                    out.push(name);
                }
            }
            break;
        }
    }
    out.sort();
    out
}

fn open_ui565_archive(game_dir: &Path) -> Option<ZfsArchive> {
    for rel in [
        "Data/Shell/ui565.zfs",
        "data/shell/ui565.zfs",
        "Data/Shell/UI565.ZFS",
        "ui565.zfs",
    ] {
        let candidate = game_dir.join(rel);
        if candidate.is_file()
            && let Ok(archive) = ZfsArchive::open(&candidate)
        {
            return Some(archive);
        }
    }
    None
}

/// Scans retail `paint/*.tga` custom paintjobs (indexed by 3-letter `paint/chart.txt` chassis
/// prefix, e.g. `lit` -> `["lit01.tga", "lit02.tga", "lit03.tga"]`).
fn scan_retail_custom_paints(game_dir: &Path) -> BTreeMap<String, Vec<String>> {
    let mut by_prefix: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for rel in ["paint", "Paint", "PAINT"] {
        let dir = game_dir.join(rel);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for ent in rd.flatten() {
            if !ent.file_type().is_ok_and(|ft| ft.is_file()) {
                continue;
            }
            let low = ent.file_name().to_string_lossy().to_ascii_lowercase();
            let Some(stem) = low.strip_suffix(".tga") else {
                continue;
            };
            if stem.len() > 3 && stem[3..].bytes().all(|b| b.is_ascii_digit()) {
                by_prefix
                    .entry(stem[..3].to_string())
                    .or_default()
                    .push(low);
            }
        }
        break;
    }
    for list in by_prefix.values_mut() {
        list.sort();
        list.dedup();
    }
    by_prefix
}

fn scan_vehicles(vfs: &LocalDirProvider, game_dir: &Path) -> Vec<VehicleCatalogEntry> {
    let retail_custom_paints = scan_retail_custom_paints(game_dir);
    let mut entries: Vec<(String, String)> = Vec::new();
    if let Ok(bytes) = vfs.read_bytes("carlist.def") {
        let txt = decode_i82_text(&bytes);
        let mut current_class = "Other".to_string();
        for raw_line in txt.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with("//") {
                continue;
            }
            if let Some(cls) = line.strip_suffix('{') {
                let clean = cls.trim().replace("_Car", "");
                if !clean.is_empty() {
                    current_class = clean;
                }
            } else if line.to_ascii_lowercase().ends_with(".vdf") {
                entries.push((current_class.clone(), line.to_ascii_lowercase()));
            }
        }
    }

    let mut all_variants_by_cdf: BTreeMap<String, Vec<VehicleVariantEntry>> = BTreeMap::new();
    for file in vfs.list_by_ext("vdf") {
        let Ok(bytes) = vfs.read_bytes(&file) else {
            continue;
        };
        let Ok(vdf) = parse_vdf(&decode_i82_text(&bytes)) else {
            continue;
        };
        let cdf_key = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.to_ascii_lowercase()
        } else {
            format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
        };
        let low_file = file.to_ascii_lowercase();
        let vname = if vdf.variant_name.trim().is_empty() {
            low_file.trim_end_matches(".vdf").to_string()
        } else {
            vdf.variant_name.trim().to_string()
        };
        all_variants_by_cdf
            .entry(cdf_key)
            .or_default()
            .push(VehicleVariantEntry {
                vdf: low_file,
                variant_name: vname,
                cost: vdf.cost.unwrap_or(0.0).max(0.0) as u32,
                engine: vdf.engine,
                transmission: vdf.transmission,
                suspension: vdf.suspension,
                brakes: vdf.brakes,
                paint: vdf.paint,
                weapons: vdf.weapons,
                specials: vdf.specials,
                shields: vdf.shields,
            });
    }
    for list in all_variants_by_cdf.values_mut() {
        list.sort_by(|a, b| {
            let rank = |v: &VehicleVariantEntry| {
                if v.variant_name.eq_ignore_ascii_case("stock") {
                    0
                } else if v.variant_name.to_ascii_lowercase().starts_with("preconfig") {
                    1
                } else {
                    2
                }
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.variant_name.cmp(&b.variant_name))
        });
    }

    let mut out = Vec::new();
    for (class, vdf_file) in entries {
        let Ok(vdf_bytes) = vfs.read_bytes(&vdf_file) else {
            continue;
        };
        let Ok(vdf) = parse_vdf(&decode_i82_text(&vdf_bytes)) else {
            continue;
        };
        let cdf_file = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
            vdf.chassis.to_ascii_lowercase()
        } else {
            format!("{}.cdf", vdf.chassis.to_ascii_lowercase())
        };
        let Ok(cdf_bytes) = vfs.read_bytes(&cdf_file) else {
            continue;
        };
        let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes)) else {
            continue;
        };
        let prefix: String = vdf_file.chars().take(3).collect();
        let snap_file = format!("{prefix}snap.rim");
        let grid_key = if vdf_file.starts_with("gol") || cdf_file.contains("golf") {
            "Small".to_string()
        } else if class.eq_ignore_ascii_case("Other") {
            "Other".to_string()
        } else {
            class.clone()
        };
        let silhouette_file = if grid_key.eq_ignore_ascii_case("Other") {
            "svcwcr04.rim".to_string()
        } else {
            "svcwcr01.rim".to_string()
        };
        let mut paints = Vec::new();
        if let Some(p) = &cdf.chassis.stock_paint {
            paints.push(p.file.clone());
        }
        for p in &cdf.chassis.alt_paints {
            paints.push(p.file.clone());
        }
        let custom_paints = retail_custom_paints
            .get(&prefix)
            .cloned()
            .unwrap_or_default();
        let weapons = vdf.weapons.iter().map(|w| w.name.clone()).collect();
        let variants = all_variants_by_cdf
            .get(&cdf_file)
            .cloned()
            .unwrap_or_default();
        let cost = if cdf.chassis.cost > 0 {
            cdf.chassis.cost.min(u64::from(u32::MAX)) as u32
        } else {
            vdf.cost.unwrap_or(0.0).max(0.0) as u32
        };
        out.push(VehicleCatalogEntry {
            vdf: vdf_file,
            name: cdf.chassis.name,
            description: cdf.chassis.description,
            class,
            grid_key,
            chassis: cdf_file,
            cost,
            weight_lb: vdf.weight.unwrap_or(cdf.chassis.weight),
            armor: vdf.armor.unwrap_or(cdf.chassis.armor),
            internal: cdf.chassis.internal,
            engine_power: *cdf.chassis.engine_power.first().unwrap_or(&260.0),
            engine_power_tiers: cdf.chassis.engine_power.clone(),
            coef_drag: *cdf.chassis.coef_drag.first().unwrap_or(&6.0),
            snap_file,
            silhouette_file,
            paints,
            custom_paints,
            weapons,
            variants,
        });
    }
    out
}

fn scan_weapons(vfs: &LocalDirProvider) -> Vec<WeaponCatalogEntry> {
    let mut out = Vec::new();
    for file in vfs.list_by_ext("wdf") {
        let Ok(bytes) = vfs.read_bytes(&file) else {
            continue;
        };
        let Ok(wdf) = parse_wdf(&decode_i82_text(&bytes)) else {
            continue;
        };
        let file_stem = file
            .trim_end_matches(".wdf")
            .trim_end_matches(".WDF")
            .to_ascii_lowercase();
        let mount_point = wdf.mount_point.clone().unwrap_or_else(|| {
            if wdf.item_type == 1 {
                "Special".to_string()
            } else if wdf.item_type == 2 {
                "Shield".to_string()
            } else if wdf.yaw_rate.is_some() {
                "Turret".to_string()
            } else {
                "Weapon".to_string()
            }
        });
        let sprite_stem = wdf
            .icon_filename
            .trim()
            .to_ascii_lowercase()
            .trim_end_matches(".bmp")
            .trim_end_matches(".tga")
            .trim_end_matches(".rim")
            .to_string();
        let sprite_file = if sprite_stem.is_empty() {
            format!("{file_stem}.rim")
        } else {
            format!("{sprite_stem}.rim")
        };
        out.push(WeaponCatalogEntry {
            id: wdf.id,
            file_stem,
            name: wdf.name,
            manuf: wdf.manuf,
            description: wdf.description,
            kind: wdf.kind,
            mount_point,
            width: wdf.width.max(1),
            height: wdf.height.max(1),
            mask: wdf.mask,
            item_type: wdf.item_type,
            turreted: wdf.yaw_rate.is_some(),
            sprite_file,
            image_width: wdf.image_width,
            image_height: wdf.image_height,
            damage: wdf.damages.max(0.0) as u32,
            ammo: wdf.max_ammo.max(0) as u32,
            armor_points: wdf.armor_points.unwrap_or(0),
            cost: wdf.price,
            weight: wdf.weight.max(0.0) as u32,
        });
    }
    out.sort_by(|a, b| {
        a.item_type
            .cmp(&b.item_type)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn scan_arenas(vfs: &LocalDirProvider) -> Vec<ArenaInfo> {
    let mut arenas = Vec::new();
    for name in vfs.list_by_ext("msa") {
        match read_arena(vfs, &name) {
            Ok(arena) => arenas.push(arena),
            Err(err) => eprintln!("warning: skipping arena {name}: {err}"),
        }
    }
    arenas
}

fn read_arena(vfs: &LocalDirProvider, name: &str) -> Result<ArenaInfo, String> {
    let bytes = vfs.read_bytes(name).map_err(|err| err.to_string())?;
    let level = parse_msa(&decode_i82_text(&bytes)).map_err(|err| err.to_string())?;
    let placed = |class: &str| {
        level
            .objects
            .iter()
            .filter(|object| object.file.to_ascii_lowercase().contains(class))
            .count()
    };
    let is_custom = vfs
        .entry_info(name)
        .is_some_and(|info| info.source.to_ascii_lowercase().starts_with("addon/"));
    Ok(ArenaInfo {
        id: arena_id(name),
        file: name.to_string(),
        description: level.world.mission_description,
        terrain_file: level.terrain_file,
        music_track: level.music_track,
        instant_action: level.world.instant_action,
        underground: level.world.underground,
        spawns: placed("spawn"),
        ctf_bases: placed("ctfba"),
        regen_pads: placed("gyrpt"),
        is_custom,
    })
}

fn arena_id(file: &str) -> String {
    let (stem, _) = file.rsplit_once('.').unwrap_or((file, ""));
    stem.to_ascii_lowercase()
}

pub fn build_router(state: AppState, serve_assets: bool, web_dir: Option<&Path>) -> Router {
    let health = Router::new()
        .route("/health", get(health))
        .with_state((state.clone(), serve_assets));

    let ws_routes = Router::new()
        .route("/ws", get(ws_upgrade))
        .route("/api/rooms", get(list_rooms).post(create_room))
        .route(
            "/api/rooms/{room}/mods/{*name}",
            post(upload_room_mod)
                .get(download_room_mod)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .with_state(state.clone());

    let mut compressible = Router::new()
        .route("/api/arenas", get(list_arenas))
        .route("/api/vehicles", get(list_vehicles))
        .route("/api/weapons", get(list_weapons))
        .route("/api/garage", get(get_garage_catalog))
        .route("/api/vo/poetry", get(list_poetry_clips));
    if serve_assets {
        compressible = compressible
            .route("/assets/index.json", get(asset_index))
            .route("/assets/file/{*name}", get(asset_file))
            .route("/assets/ui/{*name}", get(asset_ui_png))
            .route("/assets/vo/{*name}", get(asset_vo_file));
    }
    let compressible = compressible
        .layer(CompressionLayer::new())
        .with_state(state.clone());

    let mut router = health.merge(ws_routes).merge(compressible);

    if serve_assets {
        let raw = Router::new().nest_service("/assets/raw", ServeDir::new(&state.game_dir));
        router = router.merge(raw);
    }

    if let Some(web_dir) = web_dir.filter(|dir| dir.is_dir()) {
        router = router.fallback_service(ServeDir::new(web_dir));
    }

    router.layer(CorsLayer::permissive())
}

async fn health(State((state, assets_hosted)): State<(AppState, bool)>) -> Json<HealthReport> {
    Json(HealthReport {
        status: "ok",
        assets_hosted,
        arenas: state.arenas.len(),
        vfs_entries: state.index.entries.len(),
    })
}

#[derive(Serialize)]
struct HealthReport {
    status: &'static str,
    assets_hosted: bool,
    arenas: usize,
    vfs_entries: usize,
}

async fn list_arenas(State(state): State<AppState>) -> Response {
    json_response(state.arenas.as_ref(), None)
}

async fn list_vehicles(State(state): State<AppState>) -> Response {
    json_response(state.vehicles.as_ref(), None)
}

async fn list_weapons(State(state): State<AppState>) -> Response {
    json_response(state.weapons.as_ref(), None)
}

async fn list_poetry_clips(State(state): State<AppState>) -> Response {
    json_response(state.poetry_clips.as_ref(), None)
}

async fn get_garage_catalog(State(state): State<AppState>) -> Response {
    let catalog = GarageCatalog {
        vehicles: state.vehicles.as_ref().clone(),
        weapons: state.weapons.as_ref().clone(),
        grids: state.grids.as_ref().clone(),
        instant_presets: state.instant_presets.as_ref().clone(),
        engine_tiers: vec![
            UpgradeTierInfo {
                name: "Stock".into(),
                cost: 0,
            },
            UpgradeTierInfo {
                name: "Intake/Header".into(),
                cost: 495,
            },
            UpgradeTierInfo {
                name: "Cam/HEI Ignition".into(),
                cost: 1495,
            },
            UpgradeTierInfo {
                name: "Heads/Cylinder Bore".into(),
                cost: 2995,
            },
        ],
        transmission_tiers: vec![
            UpgradeTierInfo {
                name: "Stock".into(),
                cost: 0,
            },
            UpgradeTierInfo {
                name: "Transmission Cooler".into(),
                cost: 495,
            },
            UpgradeTierInfo {
                name: "Shift Kit".into(),
                cost: 1495,
            },
            UpgradeTierInfo {
                name: "Torque Converter".into(),
                cost: 2995,
            },
        ],
        suspension_tiers: vec![
            UpgradeTierInfo {
                name: "Stock".into(),
                cost: 0,
            },
            UpgradeTierInfo {
                name: "Custom Springs".into(),
                cost: 495,
            },
            UpgradeTierInfo {
                name: "Rally Shocks".into(),
                cost: 1495,
            },
        ],
        brakes_tiers: vec![
            UpgradeTierInfo {
                name: "Stock".into(),
                cost: 0,
            },
            UpgradeTierInfo {
                name: "Vented Discs".into(),
                cost: 295,
            },
            UpgradeTierInfo {
                name: "ABS".into(),
                cost: 895,
            },
        ],
        poetry_clips: state.poetry_clips.as_ref().clone(),
    };
    json_response(&catalog, None)
}

async fn upload_room_mod(
    State(state): State<AppState>,
    headers: axum::http::HeaderMap,
    axum::extract::Path((room, name)): axum::extract::Path<(String, String)>,
    body: Bytes,
) -> Response {
    // M6: require active peer mod_token from Welcome before allowing room mod uploads/overwrites
    let token = headers
        .get("x-i82-mod-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !state.mp.verify_mod_token(&room, token).await {
        return (
            StatusCode::FORBIDDEN,
            "missing or invalid room mod upload token\n",
        )
            .into_response();
    }
    let clean_name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    // R4: never allow a room mod upload to overwrite a stock base-VFS asset!
    if !clean_name.is_empty() && state.vfs.exists(&clean_name) {
        return (
            StatusCode::FORBIDDEN,
            format!("cannot override stock game asset: {clean_name}\n"),
        )
            .into_response();
    }
    let bytes = body.to_vec();
    let hash = sha256_hex(&bytes);
    match state.mp.store_room_mod(&room, &name, hash, bytes).await {
        Ok(meta) => json_response(&meta, None),
        Err(msg) => (StatusCode::BAD_REQUEST, format!("{msg}\n")).into_response(),
    }
}

async fn download_room_mod(
    State(state): State<AppState>,
    axum::extract::Path((room, name)): axum::extract::Path<(String, String)>,
) -> Response {
    match state.mp.get_room_mod(&room, &name).await {
        Some(bytes) => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, content_type_for(&name))],
            bytes,
        )
            .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            format!("room mod not found: {name}\n"),
        )
            .into_response(),
    }
}

async fn asset_vo_file(
    State(state): State<AppState>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Response {
    let clean = name.rsplit(['/', '\\']).next().unwrap_or("").trim();
    if clean.is_empty() || clean.contains("..") {
        return (StatusCode::BAD_REQUEST, "invalid vo name\n").into_response();
    }
    let game_dir = state.game_dir.clone();
    let vfs = state.vfs.clone();
    let target = clean.to_ascii_lowercase();
    let found = tokio::task::spawn_blocking(move || -> Option<Vec<u8>> {
        for rel in ["Data/VO", "data/vo"] {
            let dir = game_dir.join(rel);
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for ent in rd.flatten() {
                    if ent
                        .file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&target)
                    {
                        return std::fs::read(ent.path()).ok();
                    }
                }
            }
        }
        // Wave 66B: retail Trip scripts (t03/t23) invoke `playSound` on wav.zfs SFX cues
        // (`btowfall.wav`, `bdoor49o.wav`, `bguardbk.wav`, `brobsera.wav`, `balarmsb.wav`, etc.)
        // routed through MissionVo -> `/assets/vo/{name}`. Fall back to VFS when absent from Data/VO.
        vfs.read_bytes(&target).ok()
    })
    .await;
    match found {
        Ok(Some(raw_bytes)) => {
            let bytes = transcode_ima_adpcm_to_pcm16(&raw_bytes).unwrap_or(raw_bytes);
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "audio/wav"),
                    (header::CACHE_CONTROL, FILE_CACHE_CONTROL),
                ],
                bytes,
            )
                .into_response()
        }
        _ => (StatusCode::NOT_FOUND, format!("vo not found: {clean}\n")).into_response(),
    }
}

fn transcode_ima_adpcm_to_pcm16(wav: &[u8]) -> Option<Vec<u8>> {
    if wav.len() < 44 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut fmt_tag = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut block_align = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let sz = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().ok()?) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(sz).min(wav.len());
        if id == b"fmt " && body_end - body_start >= 16 {
            let b = &wav[body_start..body_end];
            fmt_tag = u16::from_le_bytes([b[0], b[1]]);
            channels = u16::from_le_bytes([b[2], b[3]]);
            sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            block_align = u16::from_le_bytes([b[12], b[13]]);
        } else if id == b"data" {
            data_slice = Some(&wav[body_start..body_end]);
        }
        pos = body_end + (sz & 1);
    }

    if fmt_tag != 17 || channels != 1 || block_align < 4 || sample_rate == 0 {
        return None;
    }
    let data = data_slice?;

    const INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];
    const STEP_TABLE: [i32; 89] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60,
        66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371,
        408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878,
        2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845,
        8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086,
        29794, 32767,
    ];

    let ba = block_align as usize;
    let mut pcm: Vec<i16> = Vec::with_capacity((data.len() / ba) * ((ba - 4) * 2 + 1));
    let mut off = 0usize;
    while off + 4 <= data.len() {
        let block_end = (off + ba).min(data.len());
        let mut pred = i16::from_le_bytes([data[off], data[off + 1]]) as i32;
        let mut step_idx = (data[off + 2] as i32).clamp(0, 88);
        pcm.push(pred as i16);
        for &byte in &data[off + 4..block_end] {
            for nib in [byte & 0x0f, byte >> 4] {
                let step = STEP_TABLE[step_idx as usize];
                let mut diff = step >> 3;
                if (nib & 1) != 0 {
                    diff += step >> 2;
                }
                if (nib & 2) != 0 {
                    diff += step >> 1;
                }
                if (nib & 4) != 0 {
                    diff += step;
                }
                if (nib & 8) != 0 {
                    pred -= diff;
                } else {
                    pred += diff;
                }
                pred = pred.clamp(-32768, 32767);
                step_idx = (step_idx + INDEX_TABLE[nib as usize]).clamp(0, 88);
                pcm.push(pred as i16);
            }
        }
        off += ba;
    }

    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    Some(out)
}

async fn list_rooms(State(state): State<AppState>) -> Response {
    let rooms = state.mp.list_rooms().await;
    json_response(&rooms, None)
}

async fn create_room(
    State(state): State<AppState>,
    Json(req): Json<mp::CreateRoomRequest>,
) -> Response {
    match state.mp.create_room(req).await {
        Ok(room) => json_response(&room, None),
        Err(msg) => (StatusCode::BAD_REQUEST, format!("{msg}\n")).into_response(),
    }
}

async fn ws_upgrade(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    let hub = state.mp.clone();
    ws.on_upgrade(move |socket| hub.handle_socket(socket))
}

async fn asset_index(State(state): State<AppState>) -> Response {
    json_response(state.index.as_ref(), Some(INDEX_CACHE_CONTROL))
}

fn json_response<T: Serialize>(value: &T, cache_control: Option<&'static str>) -> Response {
    let body = match serde_json::to_vec(value) {
        Ok(body) => body,
        Err(err) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("failed to encode the JSON response: {err}\n"),
            )
                .into_response();
        }
    };
    let mut response = ([(header::CONTENT_TYPE, "application/json")], body).into_response();
    if let Some(cache_control) = cache_control {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static(cache_control),
        );
    }
    response
}

async fn asset_file(
    State(state): State<AppState>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> Response {
    let vfs = state.vfs.clone();
    let lookup = name.clone();
    match tokio::task::spawn_blocking(move || vfs.read_bytes(&lookup)).await {
        Ok(Ok(bytes)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, content_type_for(&name)),
                (header::CACHE_CONTROL, FILE_CACHE_CONTROL),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(VfsError::NotFound(_))) => {
            (StatusCode::NOT_FOUND, format!("asset not found: {name}\n")).into_response()
        }
        Ok(Err(err)) => read_failed(&name, &err),
        Err(err) => read_failed(&name, &err),
    }
}

#[derive(Debug, Deserialize, Default)]
struct UiAssetQuery {
    #[serde(default)]
    opaque: bool,
}

fn read_shell_file(game_dir: &Path, filename: &str) -> Option<Vec<u8>> {
    if filename.is_empty()
        || filename.contains("..")
        || filename.contains('/')
        || filename.contains('\\')
    {
        return None;
    }
    for rel in ["Data/Shell", "data/shell"] {
        let dir = game_dir.join(rel);
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for ent in rd.flatten() {
                if ent
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(filename)
                {
                    return std::fs::read(ent.path()).ok();
                }
            }
        }
    }
    None
}

async fn asset_ui_png(
    State(state): State<AppState>,
    axum::extract::Path(name): axum::extract::Path<String>,
    Query(query): Query<UiAssetQuery>,
) -> Response {
    let lookup = name.trim().to_ascii_lowercase();
    if lookup.is_empty() || lookup.contains("..") || lookup.contains('/') || lookup.contains('\\') {
        return (
            StatusCode::NOT_FOUND,
            format!("ui asset unavailable: {name}\n"),
        )
            .into_response();
    }
    let ui565 = state.ui565.clone();
    let vfs = state.vfs.clone();
    let game_dir = state.game_dir.clone();
    let force_opaque = query.opaque;

    let result = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, StatusCode> {
        let mut shell_black_key = false;
        let mut decoded = if lookup.ends_with(".rim") {
            let Some(archive) = ui565 else {
                return Err(StatusCode::NOT_FOUND);
            };
            let raw = archive.read_bytes(&lookup).map_err(|e| match e {
                VfsError::NotFound(_) => StatusCode::NOT_FOUND,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            })?;
            parse_rimf(&raw, RimfPixelFormat::Rgb565)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        } else if lookup.ends_with(".bmp") {
            if let Ok(raw) = vfs.read_bytes(&lookup) {
                decode_bmp(&raw).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else if let Some(archive) = ui565
                && let Ok(raw) = archive.read_bytes(&lookup.replace(".bmp", ".rim"))
            {
                parse_rimf(&raw, RimfPixelFormat::Rgb565)
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else {
                return Err(StatusCode::NOT_FOUND);
            }
        } else if lookup.ends_with(".tga") {
            if let Ok(raw) = vfs.read_bytes(&lookup) {
                if lookup == "spointr0.tga"
                    || vfs.entry_info(&lookup).is_some_and(|info| {
                        info.source.to_ascii_lowercase().starts_with("data/shell/")
                    })
                {
                    shell_black_key = true;
                }
                decode_tga(&raw).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else if let Some(raw) = read_shell_file(&game_dir, &lookup) {
                shell_black_key = true;
                decode_tga(&raw).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else if let Some(archive) = ui565
                && let Ok(raw) = archive.read_bytes(&lookup.replace(".tga", ".rim"))
            {
                parse_rimf(&raw, RimfPixelFormat::Rgb565)
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
            } else {
                return Err(StatusCode::NOT_FOUND);
            }
        } else {
            return Err(StatusCode::NOT_FOUND);
        };

        if force_opaque {
            for px in decoded.rgba8.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        } else if lookup.ends_with(".rim") {
            for px in decoded.rgba8.as_chunks_mut::<4>().0 {
                // Strip both RGB565 pure magenta (#FF00FF) and light-pink void key (0xFC1F = 255,130,255)
                if px[0] >= 244 && px[2] >= 244 && (px[1] <= 12 || (122..=138).contains(&px[1])) {
                    px[3] = 0;
                }
            }
        } else if shell_black_key
            && decoded
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .all(|px| px[3] == 255)
        {
            for px in decoded.rgba8.as_chunks_mut::<4>().0 {
                if px[0] == 0 && px[1] == 0 && px[2] == 0 {
                    px[3] = 0;
                }
            }
        }

        let mut png_bytes = Vec::new();
        let encoder = PngEncoder::new(&mut png_bytes);
        encoder
            .write_image(
                &decoded.rgba8,
                decoded.width,
                decoded.height,
                ColorType::Rgba8.into(),
            )
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        Ok(png_bytes)
    })
    .await;

    match result {
        Ok(Ok(bytes)) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/png"),
                (header::CACHE_CONTROL, FILE_CACHE_CONTROL),
            ],
            bytes,
        )
            .into_response(),
        Ok(Err(status)) => (status, format!("ui asset unavailable: {name}\n")).into_response(),
        Err(err) => read_failed(&name, &err),
    }
}

fn read_failed(name: &str, err: impl std::fmt::Display) -> Response {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        format!("failed to read asset {name}: {err}\n"),
    )
        .into_response()
}

fn content_type_for(name: &str) -> &'static str {
    let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    CONTENT_TYPES
        .iter()
        .find(|(candidate, _)| extension.eq_ignore_ascii_case(candidate))
        .map_or("application/octet-stream", |(_, content_type)| content_type)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read as _;
    use std::net::SocketAddr;
    use std::path::PathBuf;
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    use i82_vfs::{HttpRangeProvider, VfsIndex, VfsProvider, encode_lzb_stored, sha256_hex};
    use serde_json::{Value, json};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    const IO_TIMEOUT: Duration = Duration::from_secs(30);

    const BASE_ARENA: &str = "Base Arena";
    const ADDON_ARENA: &str = "Addon Override";
    const CUSTOM_ARENA: &str = "My Custom Arena";
    const ADDON_OBJECTS: &[&str] = &[
        "a_spawn.stf",
        "a_spawn.stf",
        "a_ctfba1.stf",
        "a_ctfba2.stf",
        "aagyrpt1.stf",
    ];

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            static NEXT_ID: AtomicU64 = AtomicU64::new(0);
            let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("i82-server-test-{tag}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct TempGame {
        dir: TempDir,
        game_dir: PathBuf,
    }

    impl TempGame {
        fn new() -> Self {
            let dir = TempDir::new("game");
            let game_dir = dir.path.join("game");
            fs::create_dir_all(game_dir.join("addon")).unwrap();
            fs::create_dir_all(game_dir.join("paint")).unwrap();
            write_test_zfs(
                &game_dir.join("i82.zfs"),
                &[
                    (
                        "m01.msa",
                        arena_text("ZFS Arena", "m01.MRM", &[]).as_bytes(),
                    ),
                    ("colightn.sbx", b"SBX-zfs-colightn"),
                    ("m03.mrm", b"MRM-zfs-m03"),
                ],
            );
            fs::write(
                game_dir.join("m10.msa"),
                arena_text(BASE_ARENA, "m10.MRM", &[]),
            )
            .unwrap();
            fs::write(
                game_dir.join("addon/m10.msa"),
                arena_text(ADDON_ARENA, "m10.MRM", ADDON_OBJECTS),
            )
            .unwrap();
            fs::write(
                game_dir.join("addon/myarena.msa"),
                arena_text(CUSTOM_ARENA, "myarena.MRM", &["a_spawn.stf"]),
            )
            .unwrap();
            fs::write(
                game_dir.join("addon/myarena.mr~"),
                encode_lzb_stored(b"MRM-myarena"),
            )
            .unwrap();
            fs::write(game_dir.join("paint/car01.tga"), b"TGA-paint-car01").unwrap();
            Self { dir, game_dir }
        }
    }

    fn arena_text(description: &str, terrain: &str, objects: &[&str]) -> String {
        let mut text = format!(
            "World_Data {{\n\tMission_Description: \"{description}\"\n\tInstant_Action: 1\n\tUnderground: 0\n}}\nTerrain_File {{\n\tFile: {terrain}\n}}\n"
        );
        for file in objects {
            text.push_str(&format!(
                "Object_Header {{\n\tFile: {file}\n\tTeam: 1\n}}\n"
            ));
        }
        text
    }

    fn write_test_zfs(path: &Path, files: &[(&str, &[u8])]) {
        const NAME_LEN: usize = 16;
        const HEADER_SIZE: u32 = 0x1C;
        let per_block = files.len().max(1) as u32;
        let mut out = b"ZFS3".to_vec();
        for field in [
            1u32,
            NAME_LEN as u32,
            per_block,
            files.len() as u32,
            0,
            HEADER_SIZE,
        ] {
            out.extend_from_slice(&field.to_le_bytes());
        }

        let mut data_offset = HEADER_SIZE as usize + 4 + files.len() * (NAME_LEN + 20);
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut data = Vec::new();
        for (dir_index, (name, bytes)) in files.iter().enumerate() {
            let mut name_field = [0u8; NAME_LEN];
            name_field[..name.len()].copy_from_slice(name.as_bytes());
            out.extend_from_slice(&name_field);
            for field in [
                data_offset as u32,
                dir_index as u32,
                bytes.len() as u32,
                0,
                0,
            ] {
                out.extend_from_slice(&field.to_le_bytes());
            }
            data_offset += bytes.len();
            data.extend_from_slice(bytes);
        }
        out.extend_from_slice(&data);
        fs::write(path, out).unwrap();
    }

    fn real_game_dir() -> Option<PathBuf> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        dir.is_dir().then_some(dir)
    }

    static REAL_GAME: LazyLock<Option<AppState>> = LazyLock::new(|| {
        let dir = real_game_dir()?;
        Some(AppState::load(&dir, false).expect("open the real game data"))
    });

    fn real_game() -> Option<AppState> {
        let state = REAL_GAME.as_ref().cloned();
        if state.is_none() {
            eprintln!("skipping: no game data in .game-data/i82");
        }
        state
    }

    struct TestServer {
        addr: SocketAddr,
    }

    impl TestServer {
        async fn start(state: AppState, serve_assets: bool, web_dir: Option<&Path>) -> Self {
            let app = build_router(state, serve_assets, web_dir);
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .expect("bind the test server");
            let addr = listener.local_addr().expect("test server address");
            tokio::spawn(async move {
                if let Err(err) = axum::serve(listener, app).await {
                    panic!("test server stopped: {err}");
                }
            });
            Self { addr }
        }

        fn url(&self) -> String {
            format!("http://{}", self.addr)
        }
    }

    struct RawResponse {
        status: u16,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl RawResponse {
        fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.as_str())
        }

        fn json(&self) -> Value {
            serde_json::from_slice(&self.body).unwrap_or_else(|err| {
                panic!(
                    "body is not JSON ({}): {err}",
                    String::from_utf8_lossy(&self.body)
                )
            })
        }
    }

    async fn send(addr: SocketAddr, request: &str) -> RawResponse {
        let mut stream = tokio::net::TcpStream::connect(addr)
            .await
            .expect("connect to the test server");
        stream
            .write_all(request.as_bytes())
            .await
            .expect("write the request");
        let mut raw = Vec::new();
        tokio::time::timeout(IO_TIMEOUT, stream.read_to_end(&mut raw))
            .await
            .expect("timed out waiting for the HTTP response")
            .expect("read the response");
        parse_response(&raw)
    }

    fn parse_response(raw: &[u8]) -> RawResponse {
        let head_end = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("HTTP header terminator");
        let head = String::from_utf8_lossy(&raw[..head_end]).into_owned();
        let mut lines = head.split("\r\n");
        let status_line = lines.next().expect("status line");
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|code| code.parse().ok())
            .unwrap_or_else(|| panic!("malformed status line {status_line:?}"));
        let headers: Vec<(String, String)> = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(key, value)| (key.trim().to_string(), value.trim().to_string()))
            .collect();
        let chunked = headers.iter().any(|(key, value)| {
            key.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
        });
        let body = raw[head_end + 4..].to_vec();
        RawResponse {
            status,
            headers,
            body: if chunked { decode_chunked(&body) } else { body },
        }
    }

    fn decode_chunked(body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut rest = body;
        loop {
            let line_end = rest
                .windows(2)
                .position(|window| window == b"\r\n")
                .expect("chunk size line");
            let size = usize::from_str_radix(
                std::str::from_utf8(&rest[..line_end])
                    .expect("chunk size")
                    .trim(),
                16,
            )
            .expect("hex chunk size");
            rest = &rest[line_end + 2..];
            if size == 0 {
                return out;
            }
            out.extend_from_slice(&rest[..size]);
            rest = &rest[size + 2..];
        }
    }

    fn request(method: &str, target: &str, headers: &[(&str, &str)], addr: SocketAddr) -> String {
        let mut request =
            format!("{method} {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        request
    }

    async fn get(addr: SocketAddr, target: &str) -> RawResponse {
        get_with(addr, target, &[]).await
    }

    async fn get_with(addr: SocketAddr, target: &str, headers: &[(&str, &str)]) -> RawResponse {
        send(addr, &request("GET", target, headers, addr)).await
    }

    async fn ranged_get(
        addr: SocketAddr,
        target: &'static str,
        range: &'static str,
    ) -> RawResponse {
        get_with(addr, target, &[("Range", range)]).await
    }

    async fn blocking<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> T {
        tokio::task::spawn_blocking(job)
            .await
            .expect("blocking job panicked")
    }

    #[tokio::test]
    async fn temp_game_dir_serves_index_arenas_and_overlay_assets() {
        let fixture = TempGame::new();
        let state = AppState::load(&fixture.game_dir, true).expect("load the temp game dir");
        let server = TestServer::start(state.clone(), true, None).await;

        let res = get(server.addr, "/assets/index.json").await;
        assert_eq!(res.status, 200);
        assert_eq!(res.header("content-type"), Some("application/json"));
        assert_eq!(res.header("cache-control"), Some("public, max-age=60"));
        let index: VfsIndex = serde_json::from_slice(&res.body).expect("index.json decodes");
        assert_eq!(index.version, VfsIndex::CURRENT_VERSION);
        assert_eq!(index, *state.index);
        let entry = |name: &str| {
            index
                .find(name)
                .unwrap_or_else(|| panic!("{name} is missing from the index"))
        };
        assert_eq!(entry("m10.msa").source, "addon/m10.msa");
        assert_eq!(entry("myarena.msa").source, "addon/myarena.msa");
        assert_eq!(entry("myarena.mr~").source, "addon/myarena.mr~");
        assert_eq!(entry("m01.msa").source, "i82.zfs");
        assert_eq!(entry("car01.tga").source, "paint/car01.tga");
        assert!(index.entries.iter().all(|entry| entry.sha256.is_some()));
        assert_eq!(
            entry("m10.msa").sha256,
            Some(sha256_hex(
                arena_text(ADDON_ARENA, "m10.MRM", ADDON_OBJECTS).as_bytes()
            ))
        );

        let health = get(server.addr, "/health").await;
        assert_eq!(
            health.json(),
            json!({
                "status": "ok",
                "assets_hosted": true,
                "arenas": 3,
                "vfs_entries": index.entries.len(),
            })
        );

        let res = get(server.addr, "/api/arenas").await;
        assert_eq!(res.status, 200);
        let arenas: Vec<ArenaInfo> = serde_json::from_slice(&res.body).expect("arena list decodes");
        let ids: Vec<&str> = arenas.iter().map(|arena| arena.id.as_str()).collect();
        assert_eq!(ids, ["m01", "m10", "myarena"]);
        let arena = |id: &str| {
            arenas
                .iter()
                .find(|arena| arena.id == id)
                .unwrap_or_else(|| panic!("{id} is not listed"))
        };
        assert_eq!(arena("m01").file, "m01.msa");
        assert_eq!(arena("m01").description, "ZFS Arena");
        assert!(!arena("m01").is_custom);
        assert_eq!(arena("m10").file, "m10.msa");
        assert_eq!(arena("m10").description, ADDON_ARENA);
        assert_eq!(arena("m10").terrain_file, "m10.MRM");
        assert!(arena("m10").is_custom);
        assert!(arena("m10").instant_action);
        assert!(!arena("m10").underground);
        assert_eq!(
            (
                arena("m10").spawns,
                arena("m10").ctf_bases,
                arena("m10").regen_pads
            ),
            (2, 2, 1)
        );
        assert_eq!(arena("myarena").description, CUSTOM_ARENA);
        assert!(arena("myarena").is_custom);
        assert_eq!(
            (
                arena("myarena").spawns,
                arena("myarena").ctf_bases,
                arena("myarena").regen_pads
            ),
            (1, 0, 0)
        );

        let overridden = get(server.addr, "/assets/file/m10.msa").await;
        assert_eq!(overridden.status, 200);
        assert_eq!(
            overridden.body,
            arena_text(ADDON_ARENA, "m10.MRM", ADDON_OBJECTS).as_bytes()
        );
        assert_eq!(
            overridden.header("content-type"),
            Some("text/plain; charset=windows-1252")
        );
        assert_eq!(
            overridden.header("cache-control"),
            Some("public, max-age=31536000, immutable")
        );
        let raw = get(server.addr, "/assets/raw/m10.msa").await;
        assert_eq!(raw.status, 200);
        assert_eq!(raw.body, arena_text(BASE_ARENA, "m10.MRM", &[]).as_bytes());

        let member = get(server.addr, "/assets/file/COLIGHTN.SBX").await;
        assert_eq!(member.status, 200);
        assert_eq!(
            member.header("content-type"),
            Some("application/octet-stream")
        );
        assert_eq!(member.body, b"SBX-zfs-colightn");
        let zfs_arena = get(server.addr, "/assets/file/m01.msa").await;
        assert_eq!(
            zfs_arena.body,
            arena_text("ZFS Arena", "m01.MRM", &[]).as_bytes()
        );
        let paint = get(server.addr, "/assets/file/car01.tga").await;
        assert_eq!(paint.header("content-type"), Some("image/x-tga"));
        assert_eq!(paint.body, b"TGA-paint-car01");

        let terrain = get(server.addr, "/assets/file/myarena.mrm").await;
        assert_eq!(terrain.status, 200);
        assert_eq!(terrain.body, b"MRM-myarena");
        let compressed = get(server.addr, "/assets/file/myarena.mr~").await;
        assert_eq!(compressed.body, encode_lzb_stored(b"MRM-myarena"));
        assert_ne!(terrain.body, compressed.body);
        assert_eq!(
            get(server.addr, "/assets/file/missing.bin").await.status,
            404
        );

        let reads = blocking(move || {
            let provider = HttpRangeProvider::connect_server_index(server.url())
                .expect("connect to the server index");
            [
                "m10.msa",
                "MYARENA.MRM",
                "myarena.mr~",
                "m01.msa",
                "colightn.sbx",
            ]
            .map(|name| {
                provider
                    .read_bytes(name)
                    .unwrap_or_else(|err| panic!("read {name}: {err}"))
            })
        })
        .await;
        assert_eq!(
            reads[0],
            arena_text(ADDON_ARENA, "m10.MRM", ADDON_OBJECTS).as_bytes()
        );
        assert_eq!(reads[1], b"MRM-myarena");
        assert_eq!(reads[2], encode_lzb_stored(b"MRM-myarena"));
        assert_eq!(reads[3], arena_text("ZFS Arena", "m01.MRM", &[]).as_bytes());
        assert_eq!(reads[4], b"SBX-zfs-colightn");
    }

    #[tokio::test]
    async fn raw_route_serves_partial_content_ranges() {
        let fixture = TempGame::new();
        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state, true, None).await;
        let base = arena_text(BASE_ARENA, "m10.MRM", &[]);
        let bytes = base.as_bytes();
        let len = bytes.len() as u64;

        let whole = get(server.addr, "/assets/raw/m10.msa").await;
        assert_eq!(whole.status, 200);
        assert_eq!(whole.header("accept-ranges"), Some("bytes"));
        assert_eq!(
            whole.header("content-length"),
            Some(len.to_string().as_str())
        );
        assert_eq!(whole.body, bytes);

        let bounded = ranged_get(server.addr, "/assets/raw/m10.msa", "bytes=2-5").await;
        assert_eq!(bounded.status, 206);
        assert_eq!(bounded.header("accept-ranges"), Some("bytes"));
        assert_eq!(
            bounded.header("content-range"),
            Some(format!("bytes 2-5/{len}").as_str())
        );
        assert_eq!(bounded.header("content-length"), Some("4"));
        assert_eq!(bounded.body, &bytes[2..6]);

        let open_ended = ranged_get(server.addr, "/assets/raw/m10.msa", "bytes=6-").await;
        assert_eq!(open_ended.status, 206);
        assert_eq!(
            open_ended.header("content-range"),
            Some(format!("bytes 6-{}/{len}", len - 1).as_str())
        );
        assert_eq!(open_ended.body, &bytes[6..]);

        let suffix = ranged_get(server.addr, "/assets/raw/m10.msa", "bytes=-3").await;
        assert_eq!(suffix.status, 206);
        assert_eq!(
            suffix.header("content-range"),
            Some(format!("bytes {}-{}/{len}", len - 3, len - 1).as_str())
        );
        assert_eq!(suffix.body, &bytes[len as usize - 3..]);

        let unsatisfiable = ranged_get(server.addr, "/assets/raw/m10.msa", "bytes=999999-").await;
        assert_eq!(unsatisfiable.status, 416);
        assert_eq!(
            unsatisfiable.header("content-range"),
            Some(format!("bytes */{len}").as_str())
        );

        let head = send(
            server.addr,
            &request(
                "HEAD",
                "/assets/raw/m10.msa",
                &[("Range", "bytes=0-3")],
                server.addr,
            ),
        )
        .await;
        assert_eq!(head.status, 206);
        assert_eq!(head.header("content-length"), Some("4"));
        assert!(head.body.is_empty());

        assert_eq!(
            get(server.addr, "/assets/raw/missing.bin").await.status,
            404
        );
        assert_eq!(get(server.addr, "/assets/raw").await.status, 404);
    }

    #[tokio::test]
    async fn path_traversal_is_rejected() {
        let fixture = TempGame::new();
        let secret = b"top-secret-outside-the-game-dir";
        fs::write(fixture.dir.path.join("secret.txt"), secret).unwrap();
        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state, true, None).await;

        let inside = get(server.addr, "/assets/raw/m10.msa").await;
        assert_eq!(inside.status, 200, "the raw route itself must work");

        for target in [
            "/assets/raw/../secret.txt",
            "/assets/raw/../../secret.txt",
            "/assets/raw/addon/../../secret.txt",
            "/assets/raw/%2e%2e/secret.txt",
            "/assets/raw/..%2fsecret.txt",
            "/assets/raw/..%5csecret.txt",
            "/assets/raw//secret.txt",
            "/assets/raw/../../etc/passwd",
            "/assets/raw/%2e%2e%2f%2e%2e%2fetc%2fpasswd",
        ] {
            let res = get(server.addr, target).await;
            assert_eq!(res.status, 404, "{target}");
            assert!(
                !res.body
                    .windows(secret.len())
                    .any(|window| window == secret),
                "{target} leaked the file next to the game dir"
            );
        }
        for target in [
            "/assets/file/../secret.txt",
            "/assets/file/../../etc/passwd",
            "/assets/file/%2e%2e/secret.txt",
        ] {
            assert_eq!(get(server.addr, target).await.status, 404, "{target}");
        }
    }

    #[tokio::test]
    async fn no_assets_mode_exposes_only_health_and_arenas() {
        let fixture = TempGame::new();
        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state.clone(), false, None).await;

        let health = get(server.addr, "/health").await;
        assert_eq!(
            health.json(),
            json!({
                "status": "ok",
                "assets_hosted": false,
                "arenas": 3,
                "vfs_entries": state.index.entries.len(),
            })
        );
        let arenas = get(server.addr, "/api/arenas").await;
        assert_eq!(arenas.status, 200);
        assert_eq!(
            serde_json::from_slice::<Vec<ArenaInfo>>(&arenas.body)
                .unwrap()
                .len(),
            3
        );

        for target in [
            "/assets/index.json",
            "/assets/file/m10.msa",
            "/assets/raw/m10.msa",
        ] {
            assert_eq!(get(server.addr, target).await.status, 404, "{target}");
        }
    }

    #[tokio::test]
    async fn cors_and_compression_apply_without_touching_range_bytes() {
        let fixture = TempGame::new();
        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state, true, None).await;
        let bytes = arena_text(BASE_ARENA, "m10.MRM", &[]).into_bytes();

        let plain = get(server.addr, "/api/arenas").await;
        assert_eq!(plain.header("content-encoding"), None);
        let zipped = get_with(
            server.addr,
            "/api/arenas",
            &[
                ("Origin", "http://localhost:5173"),
                ("Accept-Encoding", "gzip"),
            ],
        )
        .await;
        assert_eq!(zipped.status, 200);
        assert_eq!(zipped.header("content-encoding"), Some("gzip"));
        assert_eq!(zipped.header("access-control-allow-origin"), Some("*"));
        let vary = zipped
            .header("vary")
            .unwrap_or_default()
            .to_ascii_lowercase();
        assert!(vary.contains("accept-encoding"), "vary: {vary}");

        let preflight = send(
            server.addr,
            &request(
                "OPTIONS",
                "/api/arenas",
                &[
                    ("Origin", "http://localhost:5173"),
                    ("Access-Control-Request-Method", "GET"),
                ],
                server.addr,
            ),
        )
        .await;
        assert_eq!(preflight.status, 200);
        assert_eq!(preflight.header("access-control-allow-origin"), Some("*"));
        let file = get_with(
            server.addr,
            "/assets/file/m10.msa",
            &[("Origin", "http://localhost:5173")],
        )
        .await;
        assert_eq!(file.header("access-control-allow-origin"), Some("*"));

        let ranged = get_with(
            server.addr,
            "/assets/raw/m10.msa",
            &[("Range", "bytes=4-9"), ("Accept-Encoding", "gzip")],
        )
        .await;
        assert_eq!(ranged.status, 206);
        assert_eq!(
            ranged.header("content-encoding"),
            None,
            "ranges must stay byte-exact"
        );
        assert_eq!(ranged.body, &bytes[4..10]);
    }

    #[tokio::test]
    async fn web_dir_is_served_as_a_fallback() {
        let web = TempDir::new("web");
        fs::create_dir_all(web.path.join("pkg")).unwrap();
        let index_html = b"<!doctype html><title>i82 shell</title>";
        let app_js = b"export const shell = true;";
        fs::write(web.path.join("index.html"), index_html).unwrap();
        fs::write(web.path.join("pkg/app.js"), app_js).unwrap();
        let fixture = TempGame::new();
        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state.clone(), true, Some(&web.path)).await;

        let index = get(server.addr, "/").await;
        assert_eq!(index.status, 200);
        assert_eq!(index.body, index_html);
        assert!(
            index
                .header("content-type")
                .unwrap()
                .starts_with("text/html")
        );
        let script = get(server.addr, "/pkg/app.js").await;
        assert_eq!(script.body, app_js);
        assert_eq!(get(server.addr, "/missing.js").await.status, 404);
        assert_eq!(
            get(server.addr, "/health").await.status,
            200,
            "API routes win over the fallback"
        );
        assert_eq!(
            get(server.addr, "/assets/file/m10.msa").await.status,
            200,
            "asset routes win over the fallback"
        );

        let missing = TestServer::start(state, true, Some(&web.path.join("absent"))).await;
        assert_eq!(get(missing.addr, "/").await.status, 404);
    }

    #[tokio::test]
    async fn real_game_health_and_arena_list() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state.clone(), true, None).await;

        let health = get(server.addr, "/health").await;
        assert_eq!(health.status, 200);
        assert_eq!(
            health.json(),
            json!({
                "status": "ok",
                "assets_hosted": true,
                "arenas": 34,
                "vfs_entries": state.index.entries.len(),
            })
        );

        let res = get(server.addr, "/api/arenas").await;
        assert_eq!(res.status, 200);
        assert_eq!(res.header("content-type"), Some("application/json"));
        let arenas: Vec<ArenaInfo> = serde_json::from_slice(&res.body).expect("arena list decodes");
        assert_eq!(arenas.len(), 34, "all shipped arenas are listed");
        assert!(arenas.iter().all(|arena| !arena.is_custom));
        let ids: Vec<&str> = arenas.iter().map(|arena| arena.id.as_str()).collect();
        for mission in (1..=15).map(|n| format!("m{n:02}")) {
            assert!(ids.contains(&mission.as_str()), "{mission} is not listed");
        }
        assert_eq!(ids, {
            let mut sorted = ids.clone();
            sorted.sort_by_key(|id| id.to_ascii_lowercase());
            sorted
        });

        let arena = |id: &str| {
            arenas
                .iter()
                .find(|arena| arena.id == id)
                .unwrap_or_else(|| panic!("{id} is not listed"))
        };
        let m10 = arena("m10");
        assert_eq!(m10.file, "m10.msa");
        assert_eq!(m10.description, "Circle of Death");
        assert_eq!(m10.terrain_file, "m10.MRM");
        assert_eq!((m10.spawns, m10.ctf_bases, m10.regen_pads), (30, 2, 2));
        assert!(!m10.instant_action && !m10.underground);
        assert!(arena("m05").instant_action);
        assert!(arena("m01").underground);
        assert_eq!(arena("a01").description, "Commence head punching");
        assert_eq!(arena("t05").description, "Shopping Spree");
    }

    #[tokio::test]
    async fn real_game_index_json_matches_vfs_index() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state.clone(), true, None).await;

        let res = get(server.addr, "/assets/index.json").await;
        assert_eq!(res.status, 200);
        assert_eq!(res.header("content-type"), Some("application/json"));
        assert_eq!(res.header("cache-control"), Some("public, max-age=60"));
        let index: VfsIndex = serde_json::from_slice(&res.body).expect("index.json decodes");
        assert_eq!(index.version, VfsIndex::CURRENT_VERSION);
        assert_eq!(index, *state.index);
        assert!(index.entries.iter().all(|entry| entry.sha256.is_none()));
    }

    #[tokio::test]
    async fn real_game_server_index_provider_reads_assets() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state.clone(), true, None).await;
        let names = ["m10.msa", "m10.mrm", "colightn.sbx"];

        let msa = get(server.addr, "/assets/file/m10.msa").await;
        assert_eq!(msa.status, 200);
        assert_eq!(
            msa.header("content-type"),
            Some("text/plain; charset=windows-1252")
        );
        assert_eq!(
            msa.header("cache-control"),
            Some("public, max-age=31536000, immutable")
        );
        assert_eq!(msa.body, state.vfs.read_bytes("m10.msa").unwrap());
        let upper = get(server.addr, "/assets/file/M10.MRM").await;
        assert_eq!(upper.status, 200, "lookups are case-insensitive");
        assert_eq!(upper.body, state.vfs.read_bytes("m10.mrm").unwrap());
        let mesh = get(server.addr, "/assets/file/colightn.sbx").await;
        assert_eq!(
            mesh.header("content-type"),
            Some("application/octet-stream")
        );
        assert_eq!(mesh.body, state.vfs.read_bytes("colightn.sbx").unwrap());
        let texture = get(server.addr, "/assets/file/colightn.tga").await;
        assert_eq!(texture.status, 200);
        assert_eq!(texture.header("content-type"), Some("image/x-tga"));
        assert_eq!(
            get(server.addr, "/assets/file/no-such-asset.bin")
                .await
                .status,
            404
        );

        let url = server.url();
        let reads = blocking(move || {
            let provider =
                HttpRangeProvider::connect_server_index(url).expect("connect to the server index");
            let sources = ["m10.msa", "m10.mrm", "colightn.sbx"]
                .map(|name| provider.entry_info(name).expect("entry info").source);
            let reads = names.map(|name| {
                provider
                    .read_bytes(name)
                    .unwrap_or_else(|err| panic!("read {name}: {err}"))
            });
            let missing = provider.read_bytes("no-such-asset.bin");
            (sources, reads, missing.is_err())
        })
        .await;
        assert_eq!(reads.0, ["i82.zfs", "mrm.zfs", "i82.zfs"]);
        for (name, served) in names.iter().zip(&reads.1) {
            assert!(!served.is_empty(), "{name}");
            assert_eq!(
                served,
                &state.vfs.read_bytes(name).unwrap(),
                "{name} differs from the local VFS"
            );
        }
        assert!(reads.2);
    }

    #[tokio::test]
    async fn real_game_static_dir_provider_reads_through_partial_content() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state.clone(), true, None).await;
        let zfs_path = state.game_dir.join("i82.zfs");
        let len = fs::metadata(&zfs_path).unwrap().len();
        let mut file = fs::File::open(&zfs_path).unwrap();
        let mut head = vec![0u8; 64];
        file.read_exact(&mut head).unwrap();

        let bounded = ranged_get(server.addr, "/assets/raw/i82.zfs", "bytes=0-63").await;
        assert_eq!(bounded.status, 206);
        assert_eq!(bounded.header("accept-ranges"), Some("bytes"));
        assert_eq!(
            bounded.header("content-range"),
            Some(format!("bytes 0-63/{len}").as_str())
        );
        assert_eq!(bounded.header("content-length"), Some("64"));
        assert_eq!(bounded.body, head);

        let open_ended = ranged_get(server.addr, "/assets/raw/i82.zfs", "bytes=16-").await;
        assert_eq!(open_ended.status, 206);
        assert_eq!(
            open_ended.header("content-range"),
            Some(format!("bytes 16-{}/{len}", len - 1).as_str())
        );
        let unsatisfiable =
            ranged_get(server.addr, "/assets/raw/i82.zfs", "bytes=999999999999-").await;
        assert_eq!(unsatisfiable.status, 416);

        let url = format!("{}/assets/raw", server.url());
        let reads = blocking(move || {
            let provider = HttpRangeProvider::connect_static_dir_with_archives(url, &["i82.zfs"])
                .expect("connect to the static dir");
            let source = provider.entry_info("m10.msa").expect("entry info").source;
            let msa = provider
                .read_bytes("m10.msa")
                .expect("read m10.msa over HTTP ranges");
            let mesh = provider
                .read_bytes("colightn.sbx")
                .expect("read colightn.sbx over HTTP ranges");
            (source, msa, mesh)
        })
        .await;
        assert_eq!(reads.0, "i82.zfs");
        assert_eq!(reads.1, state.vfs.read_bytes("m10.msa").unwrap());
        assert_eq!(reads.2, state.vfs.read_bytes("colightn.sbx").unwrap());

        let where_file = fs::read(state.game_dir.join("where")).unwrap();
        let whole = get(server.addr, "/assets/raw/where").await;
        assert_eq!(whole.status, 200);
        assert_eq!(whole.header("accept-ranges"), Some("bytes"));
        assert_eq!(whole.body, where_file);
    }

    fn make_test_tga_24bpp(width: u16, height: u16, rgb_pixels_top_down: &[[u8; 3]]) -> Vec<u8> {
        let mut out = vec![0u8; 18];
        out[2] = 2; // uncompressed true-color
        out[12..14].copy_from_slice(&width.to_le_bytes());
        out[14..16].copy_from_slice(&height.to_le_bytes());
        out[16] = 24;
        out[17] = 0x20; // top-left origin
        for &[r, g, b] in rgb_pixels_top_down {
            out.extend_from_slice(&[b, g, r]);
        }
        out
    }

    #[tokio::test]
    async fn ui_route_serves_shell_tga_cursor_as_rgba_png() {
        let fixture = TempGame::new();
        let shell_dir = fixture.game_dir.join("Data/Shell");
        fs::create_dir_all(&shell_dir).unwrap();
        let cursor_tga =
            make_test_tga_24bpp(2, 2, &[[255, 220, 140], [0, 0, 0], [80, 70, 50], [0, 0, 0]]);
        fs::write(shell_dir.join("spointr0.tga"), &cursor_tga).unwrap();

        let state = AppState::load(&fixture.game_dir, false).unwrap();
        let server = TestServer::start(state, true, None).await;

        for path in ["/assets/ui/spointr0.tga", "/assets/ui/Spointr0.TGA"] {
            let res = get(server.addr, path).await;
            assert_eq!(res.status, 200, "{path}");
            assert_eq!(res.header("content-type"), Some("image/png"), "{path}");
            assert!(
                res.body.starts_with(b"\x89PNG\r\n\x1a\n"),
                "{path} must return valid PNG bytes"
            );
            let img = image::load_from_memory(&res.body)
                .expect("decode cursor PNG")
                .to_rgba8();
            assert_eq!(img.dimensions(), (2, 2));
            assert_eq!(img.get_pixel(0, 0).0, [255, 220, 140, 255]);
            assert_eq!(img.get_pixel(1, 0).0[3], 0, "black key must be transparent");
            assert_eq!(img.get_pixel(0, 1).0, [80, 70, 50, 255]);
            assert_eq!(img.get_pixel(1, 1).0[3], 0, "black key must be transparent");
        }

        assert_eq!(
            get(server.addr, "/assets/ui/../spointr0.tga").await.status,
            404
        );
    }

    #[tokio::test]
    async fn real_game_serves_spointr0_cursor_png() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state, true, None).await;

        let res = get(server.addr, "/assets/ui/spointr0.tga").await;
        assert_eq!(res.status, 200);
        assert_eq!(res.header("content-type"), Some("image/png"));
        assert!(res.body.starts_with(b"\x89PNG\r\n\x1a\n"));

        let img = image::load_from_memory(&res.body)
            .expect("decode real spointr0.tga PNG")
            .to_rgba8();
        assert_eq!(img.dimensions(), (16, 16));
        assert_eq!(
            img.get_pixel(0, 0).0[3],
            255,
            "pointer tip at (0,0) must be opaque"
        );
        assert_eq!(
            img.get_pixel(15, 0).0[3],
            0,
            "black background corner at (15,0) must be transparent"
        );
    }

    #[tokio::test]
    async fn wave66_vo_endpoint_serves_data_vo_and_wav_zfs_mission_sfx() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state, true, None).await;

        // Data/VO IMA ADPCM clip transcoded to PCM16 WAV:
        let vo = get(server.addr, "/assets/vo/antrav00.wav").await;
        assert_eq!(vo.status, 200);
        assert_eq!(vo.header("content-type"), Some("audio/wav"));
        assert!(vo.body.starts_with(b"RIFF") && vo.body.len() > 44);
        assert_eq!(u16::from_le_bytes([vo.body[20], vo.body[21]]), 1);

        // Retail t03/t23 `.slc` wav.zfs SFX clip routed through MissionVo -> `/assets/vo/`:
        for sfx in [
            "btowfall.wav",
            "bdoor49o.wav",
            "brobsera.wav",
            "balarmsb.wav",
        ] {
            let res = get(server.addr, &format!("/assets/vo/{sfx}")).await;
            assert_eq!(
                res.status, 200,
                "mission sfx {sfx} must resolve via /assets/vo/"
            );
            assert_eq!(res.header("content-type"), Some("audio/wav"));
            assert!(res.body.starts_with(b"RIFF") && res.body.len() > 44);
        }
    }

    #[test]
    fn wave78_retail_igames_cfg_binary_presets_match_exact_disc_fields() {
        let Some(state) = real_game() else {
            return;
        };
        let presets = state.instant_presets.as_ref();
        assert_eq!(presets.len(), 7, "retail igames.cfg ships 7 presets");
        let expected = [
            ("Golf Party", "m02", "killfest", 6, 5, 5),
            ("City Dat Neva Creeps", "m05", "killfest", 4, 3, 6),
            ("Clown Town", "m06", "killfest", 4, 3, 10),
            ("Fecal Infraction", "m09", "killfest", 4, 3, 8),
            ("Bad Area", "m12", "killfest", 6, 5, 6),
            ("Desert Hills Mall", "m14", "killfest", 5, 4, 10),
            ("Construction Junction", "m15", "killfest", 5, 4, 8),
        ];
        for (idx, (p, &(name, arena, mode, max_p, bots, limit))) in
            presets.iter().zip(expected.iter()).enumerate()
        {
            assert_eq!(p.name, name);
            assert_eq!(p.arena, arena);
            assert_eq!(p.mode, mode);
            assert_eq!(p.max_players, max_p);
            assert_eq!(p.ai_bots, bots);
            assert_eq!(p.condition_limit, limit);
            assert_eq!(p.ais_file, format!("ais{idx:02}.cfg"));
            assert!(!p.description.is_empty());
        }
    }

    #[test]
    fn wave83_garage_exposes_all_64_retail_paint_dir_custom_skins() {
        let Some(state) = real_game() else {
            return;
        };
        let total_custom: usize = state.vehicles.iter().map(|v| v.custom_paints.len()).sum();
        assert_eq!(
            total_custom, 64,
            "all 64 official retail paint/*.tga skins from paint/chart.txt must map to the 33 chassis"
        );
        let lit = state
            .vehicles
            .iter()
            .find(|v| v.vdf == "litstock.vdf")
            .expect("Lightning in garage");
        assert_eq!(
            lit.custom_paints,
            vec!["lit01.tga", "lit02.tga", "lit03.tga"],
            "Lightning must expose retail lit01..03.tga custom paints"
        );
        let bus = state
            .vehicles
            .iter()
            .find(|v| v.vdf == "busstock.vdf")
            .expect("Bus in garage");
        assert_eq!(bus.custom_paints, vec!["bus01.tga", "bus02.tga"]);
    }

    #[tokio::test]
    async fn wave102_retail_loading_screen_assets_serve_exact_dimensions() {
        let Some(state) = real_game() else {
            return;
        };
        let server = TestServer::start(state, true, None).await;
        for (asset, dims) in [
            ("logload1.bmp", (256, 256)),
            ("logload2.bmp", (256, 256)),
            ("redbar.tga", (16, 16)),
        ] {
            let res = get(server.addr, &format!("/assets/ui/{asset}")).await;
            assert_eq!(res.status, 200, "loading asset {asset} must serve 200 OK");
            assert_eq!(res.header("content-type"), Some("image/png"));
            assert!(res.body.starts_with(b"\x89PNG\r\n\x1a\n"));
            let img = image::load_from_memory(&res.body)
                .unwrap_or_else(|e| panic!("decode {asset} PNG: {e}"))
                .to_rgba8();
            assert_eq!(img.dimensions(), dims, "dimensions mismatch for {asset}");
        }
    }
}
