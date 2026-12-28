use serde::{Deserialize, Serialize};

use crate::Result;

pub use super::common::EntityData;
use super::common::{
    Node, parse_entity_data, parse_err, parse_f32, parse_f32_list, parse_i32, parse_tree,
    parse_u32, parse_u64, split_kv_eq,
};

const FORMAT: &str = "cdf";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PaintOption {
    pub file: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BBoxOffsets {
    pub front: Option<f32>,
    pub rear: Option<f32>,
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub top: Option<f32>,
    pub bottom: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ChassisData {
    pub chassis_type: String,
    pub vehicle_group: u32,
    pub name: String,
    pub code_name: Option<String>,
    pub cost: u64,
    pub description: String,
    pub armor: u32,
    pub internal: u32,
    pub weight: f32,
    pub mass: Option<f32>,
    pub burnout: Option<i32>,
    pub siren: bool,
    pub wheels_lod: Option<i32>,
    pub coef_drag: Vec<f32>,
    pub engine_power: Vec<f32>,
    pub rear_differential: Vec<f32>,
    pub brakes_force: Vec<f32>,
    pub tire_friction: Vec<f32>,
    pub tire_skid_friction: Vec<f32>,
    pub springs: Vec<f32>,
    pub cg_offset: Vec<f32>,
    pub engine_start: Option<String>,
    pub engine_stop: Option<String>,
    pub engine_stock: Option<String>,
    pub engine_performance: Option<String>,
    pub stock_paint: Option<PaintOption>,
    pub alt_paints: Vec<PaintOption>,
    pub vehicle_image: Option<String>,
    pub wheels: Vec<String>,
    pub bbox_offsets: Option<BBoxOffsets>,
    pub extra_fields: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChassisDef {
    pub entity: EntityData,
    pub chassis: ChassisData,
}

pub fn parse_cdf(input: &str) -> Result<ChassisDef> {
    let nodes = parse_tree(input, FORMAT, false)?;
    let mut entity = None;
    let mut chassis = None;

    for node in &nodes {
        let Node::Block {
            header, children, ..
        } = node
        else {
            continue;
        };
        if header.eq_ignore_ascii_case("Entity_Data") {
            entity = Some(parse_entity_data(children, FORMAT)?);
        } else if header.eq_ignore_ascii_case("Chassis_Data") {
            chassis = Some(parse_chassis_data(children)?);
        }
    }

    let entity = entity.ok_or_else(|| parse_err(FORMAT, "missing Entity_Data block"))?;
    let chassis = chassis.ok_or_else(|| parse_err(FORMAT, "missing Chassis_Data block"))?;
    Ok(ChassisDef { entity, chassis })
}

fn parse_paint_option(v: &str) -> PaintOption {
    let mut parts = v.trim().splitn(2, char::is_whitespace);
    let file = parts.next().unwrap_or("").trim().to_owned();
    let display_name = parts
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    PaintOption { file, display_name }
}

fn parse_bbox_offsets(children: &[Node]) -> Result<BBoxOffsets> {
    let mut bbox = BBoxOffsets::default();
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_eq(text) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "front_offset" => bbox.front = Some(parse_f32(v, FORMAT, k)?),
            "rear_offset" => bbox.rear = Some(parse_f32(v, FORMAT, k)?),
            "left_offset" => bbox.left = Some(parse_f32(v, FORMAT, k)?),
            "right_offset" => bbox.right = Some(parse_f32(v, FORMAT, k)?),
            "top_offset" => bbox.top = Some(parse_f32(v, FORMAT, k)?),
            "bottom_offset" => bbox.bottom = Some(parse_f32(v, FORMAT, k)?),
            _ => {}
        }
    }
    Ok(bbox)
}

fn parse_chassis_data(children: &[Node]) -> Result<ChassisData> {
    let mut data = ChassisData::default();

    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } => {
                if header.eq_ignore_ascii_case("Wheels") {
                    for item in sub {
                        if let Node::Line { text, .. } = item {
                            let s = text.trim();
                            if !s.is_empty() {
                                data.wheels.push(s.to_owned());
                            }
                        }
                    }
                } else if header.eq_ignore_ascii_case("BBox_Offsets") {
                    data.bbox_offsets = Some(parse_bbox_offsets(sub)?);
                }
            }
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_eq(text) else {
                    if text.eq_ignore_ascii_case("siren") {
                        data.siren = true;
                    } else if !text.is_empty() {
                        data.extra_fields.push((text.clone(), String::new()));
                    }
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "chassis_type" => data.chassis_type = v.to_owned(),
                    "vehicle_group" => data.vehicle_group = parse_u32(v, FORMAT, k)?,
                    "name" => data.name = v.to_owned(),
                    "code_name" => data.code_name = Some(v.to_owned()),
                    "cost" => data.cost = parse_u64(v, FORMAT, k)?,
                    "description" => data.description = v.to_owned(),
                    "armor" => data.armor = parse_u32(v, FORMAT, k)?,
                    "internal" => data.internal = parse_u32(v, FORMAT, k)?,
                    "weight" => data.weight = parse_f32(v, FORMAT, k)?,
                    "mass" => data.mass = Some(parse_f32(v, FORMAT, k)?),
                    "burnout" => data.burnout = Some(parse_i32(v, FORMAT, k)?),
                    "wheels_lod" => data.wheels_lod = Some(parse_i32(v, FORMAT, k)?),
                    "coef_drag" => data.coef_drag = parse_f32_list(v, FORMAT, k)?,
                    "engine_power" => data.engine_power = parse_f32_list(v, FORMAT, k)?,
                    "rear_differential" => data.rear_differential = parse_f32_list(v, FORMAT, k)?,
                    "brakes_force" => data.brakes_force = parse_f32_list(v, FORMAT, k)?,
                    "tire_friction" => data.tire_friction = parse_f32_list(v, FORMAT, k)?,
                    "tire_skid_friction" => data.tire_skid_friction = parse_f32_list(v, FORMAT, k)?,
                    "springs" => data.springs = parse_f32_list(v, FORMAT, k)?,
                    "cg_offset" => data.cg_offset = parse_f32_list(v, FORMAT, k)?,
                    "engine_start" => data.engine_start = Some(v.to_owned()),
                    "engine_stop" => data.engine_stop = Some(v.to_owned()),
                    "engine_stock" => data.engine_stock = Some(v.to_owned()),
                    "engine_performance" => data.engine_performance = Some(v.to_owned()),
                    "stock_paint" => data.stock_paint = Some(parse_paint_option(v)),
                    key if key.starts_with("alt") && key.ends_with("_paint") => {
                        data.alt_paints.push(parse_paint_option(v));
                    }
                    "vehicle_image" => data.vehicle_image = Some(v.to_owned()),
                    _ => data.extra_fields.push((k.to_owned(), v.to_owned())),
                }
            }
        }
    }

    Ok(data)
}
