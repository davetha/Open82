use std::collections::BTreeMap;
use std::path::Path;

use i82_formats::ascii::{
    ChassisGridDef, MountedItem, decode_i82_text, parse_cdf, parse_chassis_grid, parse_msa,
    parse_vdf, parse_wdf,
};
use i82_vfs::VfsProvider;
use serde::{Deserialize, Serialize};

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
    /// The trip garage sells the part from this mission on, counted from 1.
    #[serde(default)]
    pub mission_available: u32,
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

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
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
    #[serde(default)]
    pub credits_lines: Vec<String>,
    #[serde(default)]
    pub lost_audio_clips: Vec<String>,
    /// Objectives and menu texts in the files that the game never shows.
    #[serde(default)]
    pub lost_texts: Vec<String>,
    #[serde(default)]
    pub mission_only_vehicles: Vec<VehicleCatalogEntry>,
}

/// The other lines of `Poetry_Data` in `master.vol`: thanks, and no time for poems.
pub const POETRY_THANKS: &[&str] = &[
    "gnskyv36.wav",
    "gnskyv37.wav",
    "gnskyv38.wav",
    "gnskyv39.wav",
    "gnskyv40.wav",
];
pub const POETRY_NOT_NOW: &[&str] = &["gnskyv41.wav", "gnskyv42.wav", "gnskyv43.wav"];

pub const RETAIL_POEMS: &[&str] = &[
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

/// Titles as the original shows them.
pub const TRIP_MISSIONS: &[(&str, &str, &str)] = &[
    (
        "t01",
        "01. Zircon Lounge",
        "Reach the Zircon Lounge and keep Skye alive.",
    ),
    (
        "t03",
        "02. The Search for Groove",
        "Clear the trailer and protect Skye.",
    ),
    ("t04", "03. Inbound Creepers", "Kill all seven Creepers."),
    (
        "t05",
        "04. Shopping Spree",
        "Shake off the Creepers and escape the mall.",
    ),
    ("t06", "05. Ambush!", "Follow a Dickie to the mine."),
    ("t07", "06. Rank's Pit", "Find Rank and finish him."),
    ("t08", "07. Boogie, Baby!", "Get out before the mine blows."),
    (
        "t09",
        "08. Stop the Flow",
        "Cut the bridge, the tunnel and the road.",
    ),
    (
        "t11",
        "09. Catch a Creeper by the Toe",
        "Kill six Creepers and take the seventh alive.",
    ),
    (
        "t12",
        "10. Fuzzy Bear",
        "Reach Skye without killing any cops.",
    ),
    (
        "t14",
        "11. Trench Run",
        "Fight down the trench and destroy the tower.",
    ),
    (
        "t16",
        "12. Area 49",
        "Search the hangars and deal with the guards.",
    ),
    (
        "t17",
        "13. Kill Solarzano",
        "Kill Solarzano, then stop the trucks.",
    ),
    ("t21", "14. Brimstone", "Make it to Highway 15."),
    (
        "t23",
        "15. Septic Journey",
        "Through the sewers, the generators and the gates to the riverbed.",
    ),
    (
        "t24",
        "16. SSS Duck Party",
        "Get to the hospital, then to the hotel.",
    ),
    ("t25", "17. Shoot dat Robot", "Destroy the robot."),
];

pub const TRAINING_MISSIONS: &[(&str, &str, &str)] = &[
    (
        "a01",
        "Tape 1: Driver's Ed",
        "Learn steering, braking, ramps, and gates.",
    ),
    (
        "a02",
        "Tape 2: Weapons & You",
        "Master primary weapons, specials, targeting, and salvage.",
    ),
];

pub const LOST_VEHICLES: &[(&str, &str, &str)] = &[
    (
        "lostbike.vdf",
        "'81 Messernacht Cut Bike",
        "Reconstructed from shipped ui565.zfs bike grids & physics",
    ),
    (
        "ufogen01.vdf",
        "Flyable Area 49 UFO",
        "Retail mission-only flying saucer with plasma pulse",
    ),
    (
        "helgen01.vdf",
        "Attack Helicopter",
        "Retail mission-only helicopter with rotor spin & rockets",
    ),
    (
        "rbtgen01.vdf",
        "'82rina Giant Boss Robot",
        "Retail mission-only boss mech with articulated stomp",
    ),
];

pub fn default_engine_tiers() -> Vec<UpgradeTierInfo> {
    vec![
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
    ]
}

pub fn default_transmission_tiers() -> Vec<UpgradeTierInfo> {
    vec![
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
    ]
}

pub fn default_suspension_tiers() -> Vec<UpgradeTierInfo> {
    vec![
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
    ]
}

pub fn default_brakes_tiers() -> Vec<UpgradeTierInfo> {
    vec![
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
    ]
}

pub fn scan_chassis_grids(vfs: &dyn VfsProvider) -> BTreeMap<String, ChassisGridDef> {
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
    match code {
        0 => "scored",
        1 => "killfest",
        2 => "potato",
        3 => "ctt",
        4 => "race",
        _ => "killfest",
    }
}

pub fn parse_igames_cfg_bytes(bytes: &[u8]) -> Vec<InstantPresetEntry> {
    let mut out = Vec::new();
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
        // Shell 0x1007fae0: a switch, then the minutes.
        let minutes = u32::from_le_bytes([tail[20], tail[21], tail[22], tail[23]]);
        let time_limit_min = if tail[19] != 0 { minutes } else { 0 };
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
                // Everyone in the list plays, next to the player (shell 0x10021a31).
                ai_bots: max_players,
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

pub fn scan_instant_presets(
    game_dir: Option<&Path>,
    vfs: &dyn VfsProvider,
) -> Vec<InstantPresetEntry> {
    if let Some(dir) = game_dir
        && let Ok(bytes) = std::fs::read(dir.join("igames.cfg"))
    {
        let parsed = parse_igames_cfg_bytes(&bytes);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    if let Ok(bytes) = vfs.read_bytes("igames.cfg") {
        let parsed = parse_igames_cfg_bytes(&bytes);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    Vec::new()
}

pub fn scan_poetry_clips(game_dir: Option<&Path>, vfs: &dyn VfsProvider) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(dir) = game_dir {
        for rel in ["Data/VO", "data/vo"] {
            let p = dir.join(rel);
            if let Ok(rd) = std::fs::read_dir(p) {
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
    }
    if out.is_empty() {
        for poem in RETAIL_POEMS {
            if vfs.exists(poem) {
                out.push((*poem).to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn scan_retail_custom_paints(game_dir: Option<&Path>) -> BTreeMap<String, Vec<String>> {
    let mut by_prefix: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let Some(dir) = game_dir else {
        return by_prefix;
    };
    for rel in ["paint", "Paint", "PAINT"] {
        let p = dir.join(rel);
        let Ok(rd) = std::fs::read_dir(&p) else {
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
            // Any name that starts with the letters of the car, as the painting guide says.
            if stem.len() > 3
                && let Some(car) = stem.get(..3)
            {
                by_prefix.entry(car.to_string()).or_default().push(low);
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

/// Cars only a mission uses, whose chassis the car list never offers: Rank's light drill.
const MISSION_ONLY_CARS: [&str; 1] = ["t07rank.vdf"];

pub fn scan_vehicles(vfs: &dyn VfsProvider, game_dir: Option<&Path>) -> Vec<VehicleCatalogEntry> {
    scan_all_vehicles(vfs, game_dir).0
}

/// The cars of `carlist.def`, and the mission-only ones.
pub fn scan_all_vehicles(
    vfs: &dyn VfsProvider,
    game_dir: Option<&Path>,
) -> (Vec<VehicleCatalogEntry>, Vec<VehicleCatalogEntry>) {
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

    let listed = entries.len();
    entries.extend(MISSION_ONLY_CARS.map(|vdf| ("Lost".to_string(), vdf.to_string())));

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
    let mut mission_only = Vec::new();
    for (i, (class, vdf_file)) in entries.into_iter().enumerate() {
        let lost = i >= listed;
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
        let prefix: String = if lost {
            cdf.chassis
                .code_name
                .clone()
                .unwrap_or_default()
                .to_ascii_lowercase()
        } else {
            vdf_file.chars().take(3).collect()
        };
        let snap_file = format!("{prefix}snap.rim");
        let grid_key = if vdf_file.starts_with("gol") || cdf_file.contains("golf") {
            "Small".to_string()
        } else if lost || class.eq_ignore_ascii_case("Other") {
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
        let mut variants = all_variants_by_cdf
            .get(&cdf_file)
            .cloned()
            .unwrap_or_default();
        let cost = if cdf.chassis.cost > 0 {
            cdf.chassis.cost.min(u64::from(u32::MAX)) as u32
        } else {
            vdf.cost.unwrap_or(0.0).max(0.0) as u32
        };
        // Its two files hold the same car.
        if lost {
            variants.truncate(1);
        }
        let list = if lost { &mut mission_only } else { &mut out };
        list.push(VehicleCatalogEntry {
            vdf: vdf_file,
            name: if lost {
                format!("[LOST] {}", cdf.chassis.name)
            } else {
                cdf.chassis.name
            },
            description: cdf.chassis.description,
            class,
            grid_key,
            chassis: cdf_file,
            cost,
            weight_lb: vdf.weight.unwrap_or(cdf.chassis.weight),
            // The VIP wagon's stock file says 15,000; its chassis and saved cars say 22,000.
            armor: if cdf.chassis.armor > 0 {
                cdf.chassis.armor
            } else {
                vdf.armor.unwrap_or(0)
            },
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
    (out, mission_only)
}

pub fn scan_weapons(vfs: &dyn VfsProvider) -> Vec<WeaponCatalogEntry> {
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
            mission_available: wdf.mission_available,
        });
    }
    out.sort_by(|a, b| {
        a.item_type
            .cmp(&b.item_type)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

pub fn scan_arenas(vfs: &dyn VfsProvider) -> Vec<ArenaInfo> {
    let mut arenas = Vec::new();
    for name in vfs.list_by_ext("msa") {
        if let Ok(arena) = read_arena(vfs, &name) {
            arenas.push(arena);
        }
    }
    arenas.sort_by(|a, b| a.id.cmp(&b.id));
    arenas
}

pub fn read_arena(vfs: &dyn VfsProvider, name: &str) -> Result<ArenaInfo, String> {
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
    let (stem, _) = name.rsplit_once('.').unwrap_or((name, ""));
    Ok(ArenaInfo {
        id: stem.to_ascii_lowercase(),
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

/// Marks the end of a page in the credits lines.
pub const CREDITS_PAGE_END: &str = "<E>";

pub fn scan_credits_lines(game_dir: Option<&Path>, vfs: &dyn VfsProvider) -> Vec<String> {
    let raw = game_dir
        .and_then(|d| {
            std::fs::read_to_string(d.join("Data/Credit.txt"))
                .or_else(|_| std::fs::read_to_string(d.join("Data/credit.txt")))
                .ok()
        })
        .or_else(|| {
            vfs.read_bytes("credit.txt")
                .or_else(|_| vfs.read_bytes("Data/Credit.txt"))
                .ok()
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        });
    let Some(text) = raw else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let mut clean = String::with_capacity(line.len());
        let mut in_tag = false;
        let trimmed_raw = line.trim();
        if trimmed_raw == "<E>" {
            out.push(CREDITS_PAGE_END.to_string());
            continue;
        }
        let mark = if trimmed_raw.contains("<p:22>") {
            "## "
        } else if trimmed_raw.contains("<p:18>") {
            "# "
        } else {
            ""
        };
        for ch in trimmed_raw.chars() {
            match ch {
                '<' => in_tag = true,
                '>' => in_tag = false,
                _ if !in_tag => clean.push(ch),
                _ => {}
            }
        }
        let s = clean.trim();
        if s.is_empty() {
            continue;
        }
        out.push(format!("{mark}{s}"));
    }
    out
}

pub fn build_garage_catalog(vfs: &dyn VfsProvider, game_dir: Option<&Path>) -> GarageCatalog {
    let (vehicles, mission_only_vehicles) = scan_all_vehicles(vfs, game_dir);
    GarageCatalog {
        vehicles,
        mission_only_vehicles,
        weapons: scan_weapons(vfs),
        grids: scan_chassis_grids(vfs),
        instant_presets: scan_instant_presets(game_dir, vfs),
        engine_tiers: default_engine_tiers(),
        transmission_tiers: default_transmission_tiers(),
        suspension_tiers: default_suspension_tiers(),
        brakes_tiers: default_brakes_tiers(),
        poetry_clips: scan_poetry_clips(game_dir, vfs),
        credits_lines: scan_credits_lines(game_dir, vfs),
        lost_audio_clips: scan_unreferenced_audio_clips(vfs),
        lost_texts: lost_texts(vfs),
    }
}

/// Sounds on the disc that no other retail file or the game code names.
const UNUSED_CLIPS: &str = "an001x05 an004x16 an005v06 an005x01 an006v11 an006v12 an006v22 an008x01 an008x11 an008x20 \
    an010v23 an012v13 an012v15 an012x07 an012x13 an012x15 an014x00 an015v06 an016v10 an016x02 \
    an017x01 an017x03 an017x05 an017x10 an020v03 an020v12 an020x04 an021x00 an021x01 an021x04 \
    an021x14 an022v12 an023x06 an023x11 an025x06 an102x05 an103x02 an103x05 an103x10 an114v18 \
    an114x06 an114x13 an116x01 an116x03 an116x06 an123v16 an123v17 an123v18 an123x04 an124x04 \
    an218v23 an218v24 an218v25 bchaincl bpowline bwolvesh carroll envdrop1 ep006v00 ep006x01 \
    ep013x00 ep014x00 gncopv04 gncopv05 gngrov04 gnskyv09 gnskyv11 gnskyx24 gntauv31 gntauv34 gntauv49 gntauv63 \
    gntaux34 gntaux50 gntaux51 gntaux57 gntaux59 gntaux63 gntaux69 gntaux88 sirenoff sirenon \
    tmudimpa tsanimpa twatimpa wfiredrp wind wlarfirb wmcan \
    a49under avegtraf blavapit brivlarg brockamb btoxicws wgrdfire";

/// Objective rows that the script of their mission never brings up, one-based.
const UNUSED_OBJECTIVES: [(&str, usize); 4] = [("t01", 2), ("t01", 3), ("t06", 2), ("t16", 4)];

pub fn unused_objectives(vfs: &dyn VfsProvider) -> Vec<String> {
    let text = |(level, row): (&str, usize)| {
        let bytes = vfs.read_bytes(&format!("{level}.obx")).ok()?;
        let all = i82_formats::ascii::decode_i82_text(&bytes);
        // The goal, and sometimes what is said when it is missed.
        let lines: Vec<String> = (all.split("Objective:").nth(row)?)
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        Some(format!("{}: {}", level.to_uppercase(), lines.join(" / ")))
    };
    UNUSED_OBJECTIVES.into_iter().filter_map(text).collect()
}

/// Everything written for the game and never shown.
pub fn lost_texts(vfs: &dyn VfsProvider) -> Vec<String> {
    let mut out = unused_objectives(vfs);
    out.extend(unused_menu_texts(vfs));
    out
}

/// Texts of `strings.ldl` that no menu shows: a title page of 1981, two Brawl maps, and what a
/// programmer typed where the parts of a car were to be explained.
fn unused_menu_texts(vfs: &dyn VfsProvider) -> Vec<String> {
    let Ok(bytes) = vfs.read_bytes("strings.ldl") else {
        return Vec::new();
    };
    let all = i82_formats::ascii::decode_i82_text(&bytes);
    let quoted = |s: &str| s.split('"').nth(1).map(|t| t.trim().to_string());
    let after = |block: &str, key: &str| {
        let at = all.find(block)?;
        quoted(&all[at + all[at..].find(key)?..])
    };
    let title: Vec<_> = ["title1", "title2", "title3"]
        .iter()
        .filter_map(|key| after("splash {", key))
        .collect();
    let maps: Vec<_> = ["brawllocale7", "brawllocale8"]
        .iter()
        .filter_map(|key| after("brawllocale7", key))
        .collect();
    let mut rant: Vec<_> = all
        .lines()
        .filter(|l| l.contains("discriptiontext") && !l.contains("discription text"))
        .filter_map(quoted)
        .collect();
    rant.dedup();
    [
        ("Title page", title, " / "),
        (
            "Names of Brawl maps that were never on the disc",
            maps,
            ", ",
        ),
        ("Help in the garage", rant, " "),
    ]
    .into_iter()
    .filter(|(_, lines, _)| !lines.is_empty())
    .map(|(what, lines, gap)| format!("{what}: {}", lines.join(gap)))
    .collect()
}

/// The Lost Vault's audio list, with the sounds nobody ever heard first.
pub fn scan_unreferenced_audio_clips(vfs: &dyn VfsProvider) -> Vec<String> {
    let unused = |clip: &String| {
        UNUSED_CLIPS
            .split_whitespace()
            .any(|name| clip.strip_suffix(".wav") == Some(name))
    };
    let mut clips: Vec<String> = vfs
        .list_by_ext("wav")
        .into_iter()
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| {
            unused(s)
                || s.starts_with("ep")
                || s.starts_with("gn")
                || s.starts_with("ta")
                || s.starts_with("sk")
                || s.starts_with("gr")
                || s.starts_with("vo")
                || s.contains("cut")
                || s.contains("unused")
                || s.contains("boss")
                || s.contains("ufo")
                || s.contains("heli")
        })
        .collect();
    clips.sort_by_key(|clip| (!unused(clip), clip.clone()));
    clips.dedup();
    clips
}
