use serde::{Deserialize, Serialize};

use crate::Result;

pub use super::common::EntityData;
use super::common::{
    Node, parse_entity_data, parse_err, parse_f32, parse_tree, split_kv_any, split_kv_eq,
};

const FORMAT: &str = "stf";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ObjectClass {
    Structure,
    Gate,
    CtfBase,
    CtfFlag,
    HotPotato,
    Regen,
    Pedestrian,
    Switch,
    TrafficLight,
    AspenTree,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PedestrianData {
    pub name: String,
    pub walk_speed: f32,
    pub jog_speed: f32,
    pub run_speed: f32,
    pub jump_height: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectDef {
    pub class: ObjectClass,
    pub entity: EntityData,
    pub bsp_collision: bool,
    pub driveable: bool,
    pub window: bool,
    pub breakaway: bool,
    pub destructible: bool,
    pub explodes: bool,
    pub hit_points: Option<f32>,
    pub breakaway_sound: Option<String>,
    pub death_sound: Option<String>,
    pub open_sound: Option<String>,
    pub close_sound: Option<String>,
    pub trigger_radius: Option<f32>,
    pub pedestrian: Option<PedestrianData>,
    pub extra_properties: Vec<(String, String)>,
}

impl ObjectDef {
    /// 0x1000c4da runs an object's death without asking whether weapons can hurt it, so a mission
    /// script can also bring down a named structure that has a wreck but no damage flags.
    pub fn is_script_breakable(&self, name: &str, model: &crate::sbx::SbxModel) -> bool {
        let name = name.trim();
        self.class == ObjectClass::Structure
            && self.bsp_collision
            && !(self.window || self.breakaway || self.destructible || self.explodes)
            && !name.is_empty()
            && !name.eq_ignore_ascii_case("untitled")
            && !name.eq_ignore_ascii_case("none")
            && model.find_node("H_DEAD").is_some()
    }
}

pub fn parse_stf(input: &str) -> Result<ObjectDef> {
    let nodes = parse_tree(input, FORMAT, false)?;
    let mut class = None;
    let mut entity = None;
    let mut bsp_collision = false;
    let mut driveable = false;
    let mut window = false;
    let mut breakaway = false;
    let mut destructible = false;
    let mut explodes = false;
    let mut hit_points = None;
    let mut breakaway_sound = None;
    let mut death_sound = None;
    let mut open_sound = None;
    let mut close_sound = None;
    let mut trigger_radius = None;
    let mut pedestrian = None;
    let mut extra_properties = Vec::new();

    for node in &nodes {
        match node {
            Node::Line { text, .. } => {
                if class.is_none() && !text.is_empty() {
                    class = Some(parse_object_class(text));
                }
            }
            Node::Block {
                header, children, ..
            } => {
                if header.eq_ignore_ascii_case("Entity_Data") {
                    entity = Some(parse_entity_data(children, FORMAT)?);
                } else if header.eq_ignore_ascii_case("Pedestrian_Data") {
                    pedestrian = Some(parse_pedestrian_data(children)?);
                } else if header.eq_ignore_ascii_case("Regen_Data") {
                    for item in children {
                        if let Node::Line { text, .. } = item
                            && let Some((k, v)) = split_kv_eq(text).or_else(|| split_kv_any(text))
                        {
                            if k.eq_ignore_ascii_case("Trigger_Radius") {
                                trigger_radius = Some(parse_f32(v, FORMAT, k)?);
                            } else {
                                extra_properties.push((k.to_owned(), v.to_owned()));
                            }
                        }
                    }
                } else {
                    for item in children {
                        let Node::Line { text, .. } = item else {
                            continue;
                        };
                        if text.eq_ignore_ascii_case("BSP_Collision") {
                            bsp_collision = true;
                        } else if text.eq_ignore_ascii_case("Driveable") {
                            driveable = true;
                        } else if text.eq_ignore_ascii_case("Window") {
                            window = true;
                        } else if text.eq_ignore_ascii_case("Breakaway") {
                            breakaway = true;
                        } else if text.eq_ignore_ascii_case("Destructible") {
                            destructible = true;
                        } else if text.eq_ignore_ascii_case("Explodes") {
                            explodes = true;
                        } else if let Some((k, v)) = split_kv_eq(text) {
                            if k.eq_ignore_ascii_case("Trigger_Radius") {
                                trigger_radius = Some(parse_f32(v, FORMAT, k)?);
                            } else if k.eq_ignore_ascii_case("Hit_Points") {
                                hit_points = Some(parse_f32(v, FORMAT, k)?);
                            } else if k.eq_ignore_ascii_case("Death_Sound") {
                                death_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Breakaway_Sound") {
                                breakaway_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Open_Sound") {
                                open_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Close_Sound") {
                                close_sound = Some(v.to_owned());
                            } else {
                                extra_properties.push((k.to_owned(), v.to_owned()));
                            }
                        } else if let Some((k, v)) = split_kv_any(text) {
                            if k.eq_ignore_ascii_case("Hit_Points") {
                                if let Ok(hp) = parse_f32(v, FORMAT, k) {
                                    hit_points = Some(hp);
                                }
                            } else if k.eq_ignore_ascii_case("Death_Sound") {
                                death_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Breakaway_Sound") {
                                breakaway_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Open_Sound") {
                                open_sound = Some(v.to_owned());
                            } else if k.eq_ignore_ascii_case("Close_Sound") {
                                close_sound = Some(v.to_owned());
                            }
                            extra_properties.push((k.to_owned(), v.to_owned()));
                        } else if !text.is_empty() {
                            extra_properties.push((text.clone(), String::new()));
                        }
                    }
                }
            }
        }
    }

    let class = class.ok_or_else(|| parse_err(FORMAT, "missing object class header"))?;
    let entity = entity.ok_or_else(|| parse_err(FORMAT, "missing Entity_Data block"))?;

    Ok(ObjectDef {
        class,
        entity,
        bsp_collision,
        driveable,
        window,
        breakaway,
        destructible,
        explodes,
        hit_points,
        breakaway_sound,
        death_sound,
        open_sound,
        close_sound,
        trigger_radius,
        pedestrian,
        extra_properties,
    })
}

fn parse_object_class(token: &str) -> ObjectClass {
    match token.trim().to_ascii_lowercase().as_str() {
        "structure_object" => ObjectClass::Structure,
        "gate_object" => ObjectClass::Gate,
        "ctf_base_object" => ObjectClass::CtfBase,
        "ctf_flag_object" => ObjectClass::CtfFlag,
        "hot_potato_object" => ObjectClass::HotPotato,
        "regen_object" => ObjectClass::Regen,
        "pedestrian_object" => ObjectClass::Pedestrian,
        "switch_object" => ObjectClass::Switch,
        "traffic_light" | "traffic_light_object" => ObjectClass::TrafficLight,
        "aspen_tree_object" => ObjectClass::AspenTree,
        _ => ObjectClass::Other(token.trim().to_owned()),
    }
}

fn parse_pedestrian_data(children: &[Node]) -> Result<PedestrianData> {
    let mut ped = PedestrianData::default();
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_eq(text).or_else(|| split_kv_any(text)) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "name" => ped.name = v.to_owned(),
            "walk_speed" => ped.walk_speed = parse_f32(v, FORMAT, k)?,
            "jog_speed" => ped.jog_speed = parse_f32(v, FORMAT, k)?,
            "run_speed" => ped.run_speed = parse_f32(v, FORMAT, k)?,
            "jump_height" => ped.jump_height = parse_f32(v, FORMAT, k)?,
            _ => {}
        }
    }
    Ok(ped)
}
