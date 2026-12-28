use serde::{Deserialize, Serialize};

use crate::Result;

use super::common::{Node, parse_err, parse_f32, parse_i32, parse_tree, parse_u32, split_kv_eq};

const FORMAT: &str = "vdf";

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VehicleObjectKind {
    #[default]
    Vehicle,
    Bunker,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MountedItem {
    pub mount: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub extra_fields: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct VehicleDef {
    pub object_kind: VehicleObjectKind,
    pub variant_name: String,
    pub cost: Option<f32>,
    pub chassis: String,
    pub weight: Option<f32>,
    pub top_speed: Option<f32>,
    pub zero_to_sixty: Option<f32>,
    pub turn: Option<f32>,
    pub lateral: Option<f32>,
    pub stop: Option<f32>,
    pub armor: Option<u32>,
    pub engine: u32,
    pub transmission: u32,
    pub suspension: u32,
    pub brakes: u32,
    pub index: Option<i32>,
    pub stock_index: Option<i32>,
    pub paint: Option<String>,
    pub weapons: Vec<MountedItem>,
    pub specials: Vec<MountedItem>,
    pub shields: Vec<MountedItem>,
    pub extra_fields: Vec<(String, String)>,
}

pub fn parse_vdf(input: &str) -> Result<VehicleDef> {
    let nodes = parse_tree(input, FORMAT, false)?;
    let mut def = VehicleDef::default();
    let mut saw_vehicle_data = false;

    for node in &nodes {
        match node {
            Node::Line { text, .. } => {
                if text.eq_ignore_ascii_case("Vehicle_Object") {
                    def.object_kind = VehicleObjectKind::Vehicle;
                } else if text.eq_ignore_ascii_case("Bunker_Object") {
                    def.object_kind = VehicleObjectKind::Bunker;
                } else if !text.is_empty() && !saw_vehicle_data {
                    def.object_kind = VehicleObjectKind::Other(text.clone());
                }
            }
            Node::Block {
                header, children, ..
            } => {
                if header.eq_ignore_ascii_case("Vehicle_Data") {
                    saw_vehicle_data = true;
                    parse_vehicle_data_children(children, &mut def)?;
                } else if saw_vehicle_data && header.eq_ignore_ascii_case("Weapons") {
                    parse_mount_section(children, &mut def.weapons)?;
                } else if saw_vehicle_data && header.eq_ignore_ascii_case("Specials") {
                    parse_mount_section(children, &mut def.specials)?;
                } else if saw_vehicle_data && header.eq_ignore_ascii_case("Shields") {
                    parse_mount_section(children, &mut def.shields)?;
                }
            }
        }
    }

    if !saw_vehicle_data {
        return Err(parse_err(FORMAT, "missing Vehicle_Data block"));
    }

    Ok(def)
}

fn parse_vehicle_data_children(children: &[Node], def: &mut VehicleDef) -> Result<()> {
    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } => {
                if header.eq_ignore_ascii_case("Weapons") {
                    parse_mount_section(sub, &mut def.weapons)?;
                } else if header.eq_ignore_ascii_case("Specials") {
                    parse_mount_section(sub, &mut def.specials)?;
                } else if header.eq_ignore_ascii_case("Shields") {
                    parse_mount_section(sub, &mut def.shields)?;
                }
            }
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_eq(text) else {
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "variant_name" => def.variant_name = v.to_owned(),
                    "cost" => def.cost = Some(parse_f32(v, FORMAT, k)?),
                    "chassis" => def.chassis = v.to_owned(),
                    "weight" => def.weight = Some(parse_f32(v, FORMAT, k)?),
                    "topspeed" => def.top_speed = Some(parse_f32(v, FORMAT, k)?),
                    "zerotosixty" => def.zero_to_sixty = Some(parse_f32(v, FORMAT, k)?),
                    "turn" => def.turn = Some(parse_f32(v, FORMAT, k)?),
                    "lateral" => def.lateral = Some(parse_f32(v, FORMAT, k)?),
                    "stop" => def.stop = Some(parse_f32(v, FORMAT, k)?),
                    "armor" => def.armor = Some(parse_u32(v, FORMAT, k)?),
                    "engine" => def.engine = parse_u32(v, FORMAT, k)?,
                    "transmission" => def.transmission = parse_u32(v, FORMAT, k)?,
                    "suspension" => def.suspension = parse_u32(v, FORMAT, k)?,
                    "brakes" => def.brakes = parse_u32(v, FORMAT, k)?,
                    "index" => def.index = Some(parse_i32(v, FORMAT, k)?),
                    "stock_index" => def.stock_index = Some(parse_i32(v, FORMAT, k)?),
                    "paint" => def.paint = Some(v.to_owned()),
                    _ => def.extra_fields.push((k.to_owned(), v.to_owned())),
                }
            }
        }
    }
    Ok(())
}

fn parse_mount_section(children: &[Node], out: &mut Vec<MountedItem>) -> Result<()> {
    for node in children {
        let Node::Block {
            header,
            children: sub,
            ..
        } = node
        else {
            continue;
        };
        let mut name = String::new();
        let mut x = 0i32;
        let mut y = 0i32;
        let mut extra_fields = Vec::new();

        for item in sub {
            let Node::Line { text, .. } = item else {
                continue;
            };
            let Some((k, v)) = split_kv_eq(text) else {
                continue;
            };
            match k.to_ascii_lowercase().as_str() {
                "name" => name = v.to_owned(),
                "x" => x = parse_i32(v, FORMAT, k)?,
                "y" => y = parse_i32(v, FORMAT, k)?,
                _ => extra_fields.push((k.to_owned(), v.to_owned())),
            }
        }

        out.push(MountedItem {
            mount: header.clone(),
            name,
            x,
            y,
            extra_fields,
        });
    }
    Ok(())
}
