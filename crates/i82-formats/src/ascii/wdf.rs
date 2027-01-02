use serde::{Deserialize, Serialize};

use crate::Result;

use super::common::{
    Node, parse_err, parse_f32, parse_i32, parse_tree, parse_u32, split_kv_colon, split_kv_eq,
};

const FORMAT: &str = "wdf";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WeaponDef {
    pub id: String,
    pub kind: String,
    pub max_ammo: i32,
    pub bullet_velocity: f32,
    pub max_range: f32,
    pub fire_rate: f32,
    pub damages: f32,
    pub firing_sound: String,
    pub fire_deviation: f32,
    pub mission_available: u32,
    pub manuf: String,
    pub name: String,
    pub cockpit_name: String,
    pub description: String,
    pub weight: f32,
    pub price: u32,
    pub width: u32,
    pub height: u32,
    pub mask: u32,
    pub index: u32,
    pub item_type: u32,
    pub icon_filename: String,
    pub image_width: u32,
    pub image_height: u32,
    pub geometry_files: Vec<String>,
    /// Where shots leave the model built in, on the roof and turreted: its `_PF` nodes, filled
    /// in when the model is at hand.
    #[serde(default)]
    pub firing_points: [Option<[f32; 3]>; 3],
    /// The joint its turret turns about, filled in with them.
    #[serde(default)]
    pub turret_pivot: [f32; 3],
    pub armor_points: Option<u32>,
    pub yaw_rate: Option<f32>,
    pub pitch_rate: Option<f32>,
    pub mount_point: Option<String>,
    pub extra_fields: Vec<(String, String)>,
}

pub fn parse_wdf(input: &str) -> Result<WeaponDef> {
    let nodes = parse_tree(input, FORMAT, false)?;
    let root = nodes
        .iter()
        .find_map(|n| match n {
            Node::Block {
                header, children, ..
            } => Some((header.as_str(), children.as_slice())),
            Node::Line { .. } => None,
        })
        .ok_or_else(|| parse_err(FORMAT, "missing top-level weapon definition block"))?;

    let (header, children) = root;
    let mut header_parts = header.splitn(2, char::is_whitespace);
    let kind = header_parts.next().unwrap_or("").trim().to_owned();
    let id = header_parts.next().unwrap_or("").trim().to_owned();
    if kind.is_empty() || id.is_empty() {
        return Err(parse_err(
            FORMAT,
            format!("invalid weapon header {header:?}"),
        ));
    }

    let mut def = WeaponDef {
        id,
        kind,
        ..Default::default()
    };

    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } if header.eq_ignore_ascii_case("Geometry_File")
                || header.eq_ignore_ascii_case("Geometry_Files") =>
            {
                for item in sub {
                    if let Node::Line { text, .. } = item {
                        let s = text.trim();
                        if !s.is_empty() {
                            def.geometry_files.push(s.to_owned());
                        }
                    }
                }
            }
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_eq(text)) else {
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "max_ammo" => def.max_ammo = parse_i32(v, FORMAT, k)?,
                    "bullet_velocity" => def.bullet_velocity = parse_f32(v, FORMAT, k)?,
                    "max_range" => def.max_range = parse_f32(v, FORMAT, k)?,
                    "fire_rate" => def.fire_rate = parse_f32(v, FORMAT, k)?,
                    "damages" => def.damages = parse_f32(v, FORMAT, k)?,
                    "firing_sound" => def.firing_sound = v.to_owned(),
                    "fire_deviation" => def.fire_deviation = parse_f32(v, FORMAT, k)?,
                    "mission_available" => def.mission_available = parse_u32(v, FORMAT, k)?,
                    "manuf" => def.manuf = v.to_owned(),
                    "name" => def.name = v.to_owned(),
                    "weapon_cockpit_name" | "cockpit_name" => def.cockpit_name = v.to_owned(),
                    "description" => def.description = v.to_owned(),
                    "weight" => def.weight = parse_f32(v, FORMAT, k)?,
                    "price" => def.price = parse_u32(v, FORMAT, k)?,
                    "width" => def.width = parse_u32(v, FORMAT, k)?,
                    "height" => def.height = parse_u32(v, FORMAT, k)?,
                    "mask" => def.mask = parse_u32(v, FORMAT, k)?,
                    "index" => def.index = parse_u32(v, FORMAT, k)?,
                    "type" => def.item_type = parse_u32(v, FORMAT, k)?,
                    "filename" => def.icon_filename = v.to_owned(),
                    "imagewidth" => def.image_width = parse_u32(v, FORMAT, k)?,
                    "imageheight" => def.image_height = parse_u32(v, FORMAT, k)?,
                    "armor_points" => def.armor_points = Some(parse_u32(v, FORMAT, k)?),
                    "yaw_rate" => def.yaw_rate = Some(parse_f32(v, FORMAT, k)?),
                    "pitch_rate" => def.pitch_rate = Some(parse_f32(v, FORMAT, k)?),
                    "mount_point" => def.mount_point = Some(v.to_owned()),
                    _ => def.extra_fields.push((k.to_owned(), v.to_owned())),
                }
            }
            Node::Block { .. } => {}
        }
    }

    Ok(def)
}
