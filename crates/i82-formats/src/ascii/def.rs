use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::Result;

use super::common::{
    parse_bool_int, parse_err, parse_f32, parse_i32, parse_tree, parse_u32, split_kv_colon,
    split_kv_eq, strip_line_comment, Node,
};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CarListDef {
    pub small: Vec<String>,
    pub medium: Vec<String>,
    pub large: Vec<String>,
    pub other: Vec<String>,
}

pub fn parse_carlist(input: &str) -> Result<CarListDef> {
    const FORMAT: &str = "carlist.def";
    let nodes = parse_tree(input, FORMAT, false)?;
    let mut def = CarListDef::default();
    let mut saw_any = false;

    for node in &nodes {
        let Node::Block {
            header, children, ..
        } = node
        else {
            continue;
        };
        let target = match header.to_ascii_lowercase().as_str() {
            "small_car" => &mut def.small,
            "medium_car" => &mut def.medium,
            "large_car" => &mut def.large,
            "other_car" => &mut def.other,
            _ => continue,
        };
        saw_any = true;
        for item in children {
            if let Node::Line { text, .. } = item {
                let s = text.trim();
                if !s.is_empty() {
                    target.push(s.to_owned());
                }
            }
        }
    }

    if !saw_any {
        return Err(parse_err(FORMAT, "no car list category blocks found"));
    }
    Ok(def)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GridSpace {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub mask: u32,
    pub filename: String,
    pub image_width: u32,
    pub image_height: u32,
    pub max_cell: u32,
    pub turreted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UpgradeTier {
    pub slot: String,
    pub name: String,
    pub internal_name: String,
    pub cost: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ChassisGridDef {
    pub chassis_size: Option<u32>,
    pub num_internal_comp: u32,
    pub chassis_image: String,
    pub spaces: Vec<GridSpace>,
    pub engine_upgrades: Vec<UpgradeTier>,
    pub transmission_upgrades: Vec<UpgradeTier>,
    pub suspension_upgrades: Vec<UpgradeTier>,
    pub brakes_upgrades: Vec<UpgradeTier>,
}

pub fn parse_chassis_grid(input: &str) -> Result<ChassisGridDef> {
    const FORMAT: &str = "cft.def";
    let nodes = parse_tree(input, FORMAT, false)?;
    let root = nodes
        .iter()
        .find_map(|n| match n {
            Node::Block {
                header, children, ..
            } if header.eq_ignore_ascii_case("Chassis_Data") => Some(children.as_slice()),
            _ => None,
        })
        .ok_or_else(|| parse_err(FORMAT, "missing Chassis_Data block"))?;

    let mut def = ChassisGridDef::default();
    for node in root {
        match node {
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_eq(text) else {
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "chassis_size" => def.chassis_size = Some(parse_u32(v, FORMAT, k)?),
                    "num_internal_comp" => def.num_internal_comp = parse_u32(v, FORMAT, k)?,
                    "chassis_image" => def.chassis_image = v.to_owned(),
                    _ => {}
                }
            }
            Node::Block {
                header, children, ..
            } => match header.to_ascii_lowercase().as_str() {
                "engine" => def.engine_upgrades = parse_upgrade_tiers(children, FORMAT)?,
                "transmission" => {
                    def.transmission_upgrades = parse_upgrade_tiers(children, FORMAT)?
                }
                "suspension" => def.suspension_upgrades = parse_upgrade_tiers(children, FORMAT)?,
                "brakes" => def.brakes_upgrades = parse_upgrade_tiers(children, FORMAT)?,
                _ => def.spaces.push(parse_grid_space(header, children, FORMAT)?),
            },
        }
    }

    Ok(def)
}

fn parse_grid_space(name: &str, children: &[Node], format: &'static str) -> Result<GridSpace> {
    let mut space = GridSpace {
        name: name.to_owned(),
        ..Default::default()
    };
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_eq(text) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "x" => space.x = parse_i32(v, format, k)?,
            "y" => space.y = parse_i32(v, format, k)?,
            "width" => space.width = parse_u32(v, format, k)?,
            "height" => space.height = parse_u32(v, format, k)?,
            "mask" => space.mask = parse_u32(v, format, k)?,
            "filename" => space.filename = v.to_owned(),
            "imagewidth" => space.image_width = parse_u32(v, format, k)?,
            "imageheight" => space.image_height = parse_u32(v, format, k)?,
            "maxcell" => space.max_cell = parse_u32(v, format, k)?,
            "turreted" => space.turreted = parse_bool_int(v, format, k)?,
            _ => {}
        }
    }
    Ok(space)
}

fn parse_upgrade_tiers(children: &[Node], format: &'static str) -> Result<Vec<UpgradeTier>> {
    let mut tiers = Vec::new();
    for node in children {
        let Node::Block {
            header,
            children: sub,
            ..
        } = node
        else {
            continue;
        };
        let mut tier = UpgradeTier {
            slot: header.clone(),
            ..Default::default()
        };
        for item in sub {
            let Node::Line { text, .. } = item else {
                continue;
            };
            let Some((k, v)) = split_kv_eq(text) else {
                continue;
            };
            match k.to_ascii_lowercase().as_str() {
                "name" => tier.name = v.to_owned(),
                "internal_name" => tier.internal_name = v.to_owned(),
                "cost" => tier.cost = parse_u32(v, format, k)?,
                _ => {}
            }
        }
        tiers.push(tier);
    }
    Ok(tiers)
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MapRadarDef {
    pub world_size: u32,
    pub offsets: [i32; 2],
}

pub fn parse_map_radar(input: &str) -> Result<MapRadarDef> {
    const FORMAT: &str = "map";
    let nodes = parse_tree(input, FORMAT, false)?;
    let root = nodes
        .iter()
        .find_map(|n| match n {
            Node::Block {
                header, children, ..
            } if header.eq_ignore_ascii_case("Map_Data") => Some(children.as_slice()),
            _ => None,
        })
        .ok_or_else(|| parse_err(FORMAT, "missing Map_Data block"))?;

    let mut world_size = None;
    let mut offsets = None;
    for node in root {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_eq(text)) else {
            continue;
        };
        if k.eq_ignore_ascii_case("Map_World_Size") {
            world_size = Some(parse_u32(v, FORMAT, k)?);
        } else if k.eq_ignore_ascii_case("Map_Offsets") {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if parts.len() != 2 {
                return Err(parse_err(
                    FORMAT,
                    format!("Map_Offsets expected 2 integers, got {v:?}"),
                ));
            }
            offsets = Some([
                parse_i32(parts[0], FORMAT, "Map_Offsets[0]")?,
                parse_i32(parts[1], FORMAT, "Map_Offsets[1]")?,
            ]);
        }
    }

    Ok(MapRadarDef {
        world_size: world_size.ok_or_else(|| parse_err(FORMAT, "missing Map_World_Size"))?,
        offsets: offsets.ok_or_else(|| parse_err(FORMAT, "missing Map_Offsets"))?,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SimTextTable {
    pub entries: HashMap<u32, String>,
}

pub fn parse_simtext(input: &str) -> Result<SimTextTable> {
    const FORMAT: &str = "simtext.txt";
    let mut entries = HashMap::new();
    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with("//") {
            continue;
        }
        let Some((id_part, rest)) = raw_line.split_once(':') else {
            return Err(parse_err(
                FORMAT,
                format!("line {line_no} missing ':' delimiter: {raw_line:?}"),
            ));
        };
        let id = parse_u32(id_part, FORMAT, "simtext id")?;
        let text = rest
            .split_once('#')
            .map_or(rest, |(before, _)| before)
            .trim_end()
            .to_owned();
        entries.insert(id, text);
    }
    Ok(SimTextTable { entries })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaintChartEntry {
    pub file_mask: String,
    pub vehicle_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PaintChart {
    pub entries: Vec<PaintChartEntry>,
}

pub fn parse_paint_chart(input: &str) -> Result<PaintChart> {
    const FORMAT: &str = "paint/chart.txt";
    let mut entries = Vec::new();
    for (idx, raw_line) in input.lines().enumerate() {
        let line_no = idx + 1;
        let line = strip_line_comment(raw_line, true).trim();
        if line.is_empty() {
            continue;
        }
        let (mask, vehicle) = if let Some((l, r)) = line.split_once('\t') {
            (l.trim(), r.trim())
        } else if let Some((l, r)) = line.split_once(char::is_whitespace) {
            (l.trim(), r.trim())
        } else {
            return Err(parse_err(
                FORMAT,
                format!("line {line_no} expected file mask and vehicle name: {line:?}"),
            ));
        };
        if mask.eq_ignore_ascii_case("File Mask")
            || (mask.eq_ignore_ascii_case("File") && vehicle.starts_with("Mask"))
        {
            continue;
        }
        entries.push(PaintChartEntry {
            file_mask: mask.to_owned(),
            vehicle_name: vehicle.to_owned(),
        });
    }
    Ok(PaintChart { entries })
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NetGameCfg {
    pub game_name: String,
    pub game_desc: String,
    pub max_players: u32,
    pub game_type: String,
    pub condition: u32,
    pub extra_fields: Vec<(String, String)>,
}

pub fn parse_netgame_cfg(input: &str) -> Result<NetGameCfg> {
    const FORMAT: &str = "netgame.cfg";
    let mut cfg = NetGameCfg::default();
    let mut saw_any = false;
    for raw_line in input.lines() {
        let line = strip_line_comment(raw_line, true).trim();
        if line.is_empty() {
            continue;
        }
        let Some((k, v)) = split_kv_eq(line) else {
            return Err(parse_err(
                FORMAT,
                format!("expected Key = Value line, got {line:?}"),
            ));
        };
        saw_any = true;
        match k.to_ascii_lowercase().as_str() {
            "game_name" => cfg.game_name = v.to_owned(),
            "game_desc" => cfg.game_desc = v.to_owned(),
            "max_players" => cfg.max_players = parse_u32(v, FORMAT, k)?,
            "game_type" => cfg.game_type = v.to_owned(),
            "condition" => cfg.condition = parse_u32(v, FORMAT, k)?,
            _ => cfg.extra_fields.push((k.to_owned(), v.to_owned())),
        }
    }
    if !saw_any {
        return Err(parse_err(FORMAT, "empty netgame.cfg"));
    }
    Ok(cfg)
}

/// Retail single-player damage difficulty multipliers from `DLevel.cfg`
/// (`i82sim.unpacked.dll` `0x100744a0` / `0x10074be0`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DifficultyScale {
    pub user_define: f32,
    pub ai_define: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DLevelCfg {
    pub easy: DifficultyScale,
    pub medium: DifficultyScale,
    pub hard: DifficultyScale,
}

impl Default for DLevelCfg {
    fn default() -> Self {
        Self {
            easy: DifficultyScale {
                user_define: 3.0,
                ai_define: 0.33,
            },
            medium: DifficultyScale {
                user_define: 1.75,
                ai_define: 0.5,
            },
            hard: DifficultyScale {
                user_define: 1.0,
                ai_define: 1.0,
            },
        }
    }
}

impl DLevelCfg {
    pub fn for_level(&self, difficulty: u8) -> DifficultyScale {
        match difficulty {
            0 => self.easy,
            1 => self.medium,
            2 => self.hard,
            _ => self.medium,
        }
    }
}

pub fn parse_dlevel_cfg(input: &str) -> Result<DLevelCfg> {
    const FORMAT: &str = "DLevel.cfg";
    let nodes = parse_tree(input, FORMAT, true)?;
    let mut cfg = DLevelCfg::default();
    let mut saw_any = false;

    for node in &nodes {
        let Node::Block {
            header, children, ..
        } = node
        else {
            continue;
        };
        let target = match header.to_ascii_lowercase().as_str() {
            "easy_level" => &mut cfg.easy,
            "medium_level" => &mut cfg.medium,
            "hard_level" => &mut cfg.hard,
            _ => continue,
        };
        saw_any = true;
        for child in children {
            let Node::Line { text, .. } = child else {
                continue;
            };
            let Some((k, v)) = split_kv_eq(text) else {
                continue;
            };
            match k.to_ascii_lowercase().as_str() {
                "user_define" => target.user_define = parse_f32(v, FORMAT, k)?,
                "ai_define" => target.ai_define = parse_f32(v, FORMAT, k)?,
                _ => {}
            }
        }
    }

    if !saw_any {
        return Err(parse_err(
            FORMAT,
            "no Easy_Level/Medium_Level/Hard_Level blocks found",
        ));
    }
    Ok(cfg)
}

/// Retail optional `subtitle.txt` audio-clip-to-caption table
/// (`i82sim.unpacked.dll` `0x1027a814`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubtitleTable {
    pub entries: HashMap<String, String>,
}

pub fn parse_subtitle_txt(input: &str) -> SubtitleTable {
    let mut entries = HashMap::new();
    let mut lines = input
        .lines()
        .map(|l| strip_line_comment(l, true).trim())
        .filter(|l| !l.is_empty());

    while let Some(key_line) = lines.next() {
        let key = key_line.trim_matches('"').to_ascii_lowercase();
        let Some(caption_line) = lines.next() else {
            break;
        };
        let caption = caption_line.trim_matches('"').to_owned();
        if !key.is_empty() && !caption.is_empty() {
            entries.insert(key, caption);
        }
    }
    SubtitleTable { entries }
}
