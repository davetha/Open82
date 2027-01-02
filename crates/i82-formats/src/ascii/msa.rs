use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::Result;

use super::common::{
    Node, parse_bool_int, parse_err, parse_f32, parse_i32, parse_rgb_u8, parse_tree, parse_u8,
    parse_u32, parse_vec3_line, split_kv_any, split_kv_colon, unquote,
};

const FORMAT: &str = "msa";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FogConfig {
    pub min: f32,
    pub max: f32,
    pub intensity: f32,
    pub color_rgba: [u8; 4],
    pub altitude: f32,
}

impl Default for FogConfig {
    fn default() -> Self {
        // A level that does not name a strength gets the whole fog.
        Self {
            min: 0.0,
            max: 0.0,
            intensity: 1.0,
            color_rgba: [0; 4],
            altitude: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LightConfig {
    pub ambient: f32,
    pub diffuse: f32,
    pub dir: [f32; 3],
    pub color_rgb: [u8; 3],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WeatherKind {
    #[default]
    None,
    Raining,
    Thunderstorm,
    Snowing,
    Windy,
    Bugs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MapWeaponRestrictions {
    pub no_armor: bool,
    pub no_shields: bool,
    pub no_specials: bool,
    pub no_droppers: bool,
    pub no_mortars: bool,
    pub no_bumpers: bool,
    pub no_energy_weapons: bool,
    pub no_liquid_throwers: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WorldData {
    pub mission_description: String,
    pub instant_action: bool,
    pub underground: bool,
    pub weather: WeatherKind,
    pub fog: FogConfig,
    pub underground_fog: FogConfig,
    pub lighting: LightConfig,
    pub underground_lighting: LightConfig,
    pub clipping_plane: f32,
    pub underground_clipping_plane: f32,
    pub reflections: bool,
    pub reflection_map: String,
    pub underground_reflection_map: String,
    #[serde(default)]
    pub restrictions: MapWeaponRestrictions,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct WaterFile {
    pub alpha: u8,
    pub tidal_rate: f32,
    pub anim_rate: f32,
    pub level: f32,
    pub texture: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SkyConfig {
    pub sky_texture: String,
    pub horizon_texture: String,
    pub horizon_height: f32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SurfaceDef {
    pub name: String,
    pub index: u32,
    pub color: [u8; 3],
    pub friction: f32,
    pub rolling_resistance: f32,
    pub roughness: f32,
    pub visual_quality: u32,
    pub damage: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvSound {
    pub file: String,
    pub min_interval: f32,
    pub max_interval: f32,
}

mod serde_vec3_4 {
    use glam::Vec3;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &[Vec3; 4], s: S) -> Result<S::Ok, S::Error> {
        let arr: [[f32; 3]; 4] = [
            v[0].to_array(),
            v[1].to_array(),
            v[2].to_array(),
            v[3].to_array(),
        ];
        arr.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[Vec3; 4], D::Error> {
        let arr = <[[f32; 3]; 4]>::deserialize(d)?;
        Ok([
            Vec3::from_array(arr[0]),
            Vec3::from_array(arr[1]),
            Vec3::from_array(arr[2]),
            Vec3::from_array(arr[3]),
        ])
    }
}

mod serde_vec3_2 {
    use glam::Vec3;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(v: &[Vec3; 2], s: S) -> Result<S::Ok, S::Error> {
        let arr: [[f32; 3]; 2] = [v[0].to_array(), v[1].to_array()];
        arr.serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[Vec3; 2], D::Error> {
        let arr = <[[f32; 3]; 2]>::deserialize(d)?;
        Ok([Vec3::from_array(arr[0]), Vec3::from_array(arr[1])])
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum RoadSegment {
    Curved(#[serde(with = "serde_vec3_4")] [Vec3; 4]),
    Straight(#[serde(with = "serde_vec3_2")] [Vec3; 2]),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RoadDef {
    pub name: String,
    pub filename: String,
    pub lanes: u32,
    pub segments: Vec<RoadSegment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StickySound {
    pub file: String,
    pub min_interval: f32,
    pub max_interval: f32,
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ObjectPlacement {
    pub transform: [[f32; 3]; 3],
    pub position: [f32; 3],
    pub file: String,
    pub driver: Option<String>,
    pub driver_id: Option<String>,
    pub name: String,
    pub team: i32,
    pub extra_fields: Vec<(String, String)>,
}

impl ObjectPlacement {
    /// Parses retail `Sticky_Sound <file> <min_interval> <max_interval> <radius>`
    /// directives attached to `.msa` `Object_Header` blocks (e.g. `t05.msa` `littled.wav`).
    pub fn sticky_sounds(&self) -> Vec<StickySound> {
        self.extra_fields
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("Sticky_Sound"))
            .filter_map(|(_, v)| {
                let mut parts = v.split_whitespace();
                let file = parts.next()?.trim().trim_matches('"');
                if file.is_empty() {
                    return None;
                }
                let min_interval = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let max_interval = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(0.0);
                let radius = parts
                    .next()
                    .and_then(|s| s.parse::<f32>().ok())
                    .unwrap_or(35.0)
                    .max(1.0);
                Some(StickySound {
                    file: file.to_owned(),
                    min_interval,
                    max_interval,
                    radius,
                })
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightObject {
    pub transform: [[f32; 3]; 3],
    pub position: [f32; 3],
    pub color_rgb: [u8; 3],
    pub radius: f32,
    pub distance: f32,
    pub prelight: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PathDef {
    pub name: String,
    pub segments: Vec<RoadSegment>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MsaLevel {
    pub world: WorldData,
    pub water: WaterFile,
    pub sky: SkyConfig,
    pub surfaces: Vec<SurfaceDef>,
    pub terrain_file: String,
    pub music_track: Option<u32>,
    pub env_sounds: Vec<EnvSound>,
    pub ai_mesh: Option<String>,
    pub fsm_script: Option<String>,
    pub roads: Vec<RoadDef>,
    pub user: Option<ObjectPlacement>,
    pub objects: Vec<ObjectPlacement>,
    pub lights: Vec<LightObject>,
    pub paths: Vec<PathDef>,
}

pub fn parse_msa(input: &str) -> Result<MsaLevel> {
    let nodes = parse_tree(input, FORMAT, true)?;
    let mut level = MsaLevel::default();
    let mut saw_world_or_terrain = false;

    for node in &nodes {
        let Node::Block {
            header, children, ..
        } = node
        else {
            continue;
        };
        let head = header.split_whitespace().next().unwrap_or("");
        if head.eq_ignore_ascii_case("World_Data") {
            level.world = parse_world_data(children)?;
            saw_world_or_terrain = true;
        } else if head.eq_ignore_ascii_case("Water_File") {
            level.water = parse_water_file(children)?;
        } else if head.eq_ignore_ascii_case("Sky") {
            level.sky = parse_sky(children)?;
        } else if head.eq_ignore_ascii_case("Surfaces") {
            level.surfaces = parse_surfaces(children)?;
        } else if head.eq_ignore_ascii_case("Terrain_File") {
            level.terrain_file = parse_terrain_file(children)?;
            saw_world_or_terrain = true;
        } else if head.eq_ignore_ascii_case("Audio_Data") {
            parse_audio_data(children, &mut level.music_track, &mut level.env_sounds)?;
        } else if head.eq_ignore_ascii_case("AI_Mesh") {
            level.ai_mesh = parse_ai_mesh(children);
        } else if head.eq_ignore_ascii_case("Finite_State_Machine") {
            for child in children {
                if let Node::Line { text, .. } = child {
                    let s = unquote(text);
                    if !s.is_empty() {
                        level.fsm_script = Some(s.to_owned());
                        break;
                    }
                }
            }
        } else if head.eq_ignore_ascii_case("Road") {
            level.roads.push(parse_road(children)?);
        } else if head.eq_ignore_ascii_case("Path") {
            level.paths.push(parse_path(children)?);
        } else if head.eq_ignore_ascii_case("User_Header") {
            level.user = Some(parse_object_placement(children)?);
        } else if head.eq_ignore_ascii_case("Object_Header") {
            level.objects.push(parse_object_placement(children)?);
        } else if head.eq_ignore_ascii_case("Light_Object_Header") {
            level.lights.push(parse_light_object(children)?);
        }
    }

    if !saw_world_or_terrain {
        return Err(parse_err(
            FORMAT,
            "missing World_Data and Terrain_File blocks",
        ));
    }

    Ok(level)
}

fn parse_world_data(children: &[Node]) -> Result<WorldData> {
    let mut world = WorldData::default();
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        match text.trim().to_ascii_lowercase().as_str() {
            "weather_thunderstorm" => {
                world.weather = WeatherKind::Thunderstorm;
                continue;
            }
            "weather_snowing" => {
                world.weather = WeatherKind::Snowing;
                continue;
            }
            "weather_raining" => {
                world.weather = WeatherKind::Raining;
                continue;
            }
            "weather_windy" => {
                world.weather = WeatherKind::Windy;
                continue;
            }
            "weather_bugs" => {
                world.weather = WeatherKind::Bugs;
                continue;
            }
            "no_armor" => {
                world.restrictions.no_armor = true;
                continue;
            }
            "no_shields" => {
                world.restrictions.no_shields = true;
                continue;
            }
            "no_specials" => {
                world.restrictions.no_specials = true;
                continue;
            }
            "no_droppers" => {
                world.restrictions.no_droppers = true;
                continue;
            }
            "no_mortars" => {
                world.restrictions.no_mortars = true;
                continue;
            }
            "no_bumpers" => {
                world.restrictions.no_bumpers = true;
                continue;
            }
            "no_energy_weapons" => {
                world.restrictions.no_energy_weapons = true;
                continue;
            }
            "no_liquid_throwers" => {
                world.restrictions.no_liquid_throwers = true;
                continue;
            }
            _ => {}
        }
        let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "mission_description" => world.mission_description = unquote(v).to_owned(),
            "instant_action" => world.instant_action = parse_bool_int(v, FORMAT, k)?,
            "underground" => world.underground = parse_bool_int(v, FORMAT, k)?,
            "fog_min" => world.fog.min = parse_f32(v, FORMAT, k)?,
            "fog_max" => world.fog.max = parse_f32(v, FORMAT, k)?,
            "fog_intensity" => world.fog.intensity = parse_f32(v, FORMAT, k)?,
            "fog_red" => world.fog.color_rgba[0] = parse_u8(v, FORMAT, k)?,
            "fog_green" => world.fog.color_rgba[1] = parse_u8(v, FORMAT, k)?,
            "fog_blue" => world.fog.color_rgba[2] = parse_u8(v, FORMAT, k)?,
            "fog_alpha" => world.fog.color_rgba[3] = parse_u8(v, FORMAT, k)?,
            "fog_altitude" => world.fog.altitude = parse_f32(v, FORMAT, k)?,
            "underground_fog_min" => world.underground_fog.min = parse_f32(v, FORMAT, k)?,
            "underground_fog_max" => world.underground_fog.max = parse_f32(v, FORMAT, k)?,
            "underground_fog_intensity" => {
                world.underground_fog.intensity = parse_f32(v, FORMAT, k)?
            }
            "underground_fog_red" => world.underground_fog.color_rgba[0] = parse_u8(v, FORMAT, k)?,
            "underground_fog_green" => {
                world.underground_fog.color_rgba[1] = parse_u8(v, FORMAT, k)?
            }
            "underground_fog_blue" => world.underground_fog.color_rgba[2] = parse_u8(v, FORMAT, k)?,
            "underground_fog_alpha" => {
                world.underground_fog.color_rgba[3] = parse_u8(v, FORMAT, k)?
            }
            "underground_fog_altitude" => world.underground_fog.altitude = parse_f32(v, FORMAT, k)?,
            "light_ambiant" | "light_ambient" => world.lighting.ambient = parse_f32(v, FORMAT, k)?,
            "light_diffuse" => world.lighting.diffuse = parse_f32(v, FORMAT, k)?,
            "light_x" => world.lighting.dir[0] = parse_f32(v, FORMAT, k)?,
            "light_y" => world.lighting.dir[1] = parse_f32(v, FORMAT, k)?,
            "light_z" => world.lighting.dir[2] = parse_f32(v, FORMAT, k)?,
            "light_red" => world.lighting.color_rgb[0] = parse_u8(v, FORMAT, k)?,
            "light_green" => world.lighting.color_rgb[1] = parse_u8(v, FORMAT, k)?,
            "light_blue" => world.lighting.color_rgb[2] = parse_u8(v, FORMAT, k)?,
            "underground_light_ambiant" | "underground_light_ambient" => {
                world.underground_lighting.ambient = parse_f32(v, FORMAT, k)?
            }
            "underground_light_diffuse" => {
                world.underground_lighting.diffuse = parse_f32(v, FORMAT, k)?
            }
            "underground_light_x" => world.underground_lighting.dir[0] = parse_f32(v, FORMAT, k)?,
            "underground_light_y" => world.underground_lighting.dir[1] = parse_f32(v, FORMAT, k)?,
            "underground_light_z" => world.underground_lighting.dir[2] = parse_f32(v, FORMAT, k)?,
            "underground_light_red" => {
                world.underground_lighting.color_rgb[0] = parse_u8(v, FORMAT, k)?
            }
            "underground_light_green" => {
                world.underground_lighting.color_rgb[1] = parse_u8(v, FORMAT, k)?
            }
            "underground_light_blue" => {
                world.underground_lighting.color_rgb[2] = parse_u8(v, FORMAT, k)?
            }
            "clipping_plane" => world.clipping_plane = parse_f32(v, FORMAT, k)?,
            "underground_clipping_plane" => {
                world.underground_clipping_plane = parse_f32(v, FORMAT, k)?
            }
            "reflections" => world.reflections = parse_bool_int(v, FORMAT, k)?,
            "reflection_map" => world.reflection_map = unquote(v).to_owned(),
            "underground_reflection_map" => {
                world.underground_reflection_map = unquote(v).to_owned()
            }
            "no_armor" => world.restrictions.no_armor = parse_bool_int(v, FORMAT, k)?,
            "no_shields" => world.restrictions.no_shields = parse_bool_int(v, FORMAT, k)?,
            "no_specials" => world.restrictions.no_specials = parse_bool_int(v, FORMAT, k)?,
            "no_droppers" => world.restrictions.no_droppers = parse_bool_int(v, FORMAT, k)?,
            "no_mortars" => world.restrictions.no_mortars = parse_bool_int(v, FORMAT, k)?,
            "no_bumpers" => world.restrictions.no_bumpers = parse_bool_int(v, FORMAT, k)?,
            "no_energy_weapons" => {
                world.restrictions.no_energy_weapons = parse_bool_int(v, FORMAT, k)?
            }
            "no_liquid_throwers" => {
                world.restrictions.no_liquid_throwers = parse_bool_int(v, FORMAT, k)?
            }
            _ => {}
        }
    }
    Ok(world)
}

fn parse_water_file(children: &[Node]) -> Result<WaterFile> {
    let mut water = WaterFile::default();
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "water_alpha" | "alpha" => water.alpha = parse_u8(v, FORMAT, k)?,
            "water_tidal_rate" | "tidal_rate" => water.tidal_rate = parse_f32(v, FORMAT, k)?,
            "water_anim_rate" | "anim_rate" => water.anim_rate = parse_f32(v, FORMAT, k)?,
            "water_level" | "level" => water.level = parse_f32(v, FORMAT, k)?,
            "water_texture" | "texture" | "file" => {
                let s = unquote(v);
                if !s.is_empty() {
                    water.texture = Some(s.to_owned());
                }
            }
            _ => {}
        }
    }
    Ok(water)
}

fn parse_sky(children: &[Node]) -> Result<SkyConfig> {
    let mut sky = SkyConfig::default();
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
            continue;
        };
        match k.to_ascii_lowercase().as_str() {
            "sky_texture" => sky.sky_texture = unquote(v).to_owned(),
            "horizon_texture" => sky.horizon_texture = unquote(v).to_owned(),
            "horizon_height" => sky.horizon_height = parse_f32(v, FORMAT, k)?,
            _ => {}
        }
    }
    Ok(sky)
}

fn parse_surfaces(children: &[Node]) -> Result<Vec<SurfaceDef>> {
    let mut surfaces = Vec::new();
    for node in children {
        let Node::Block {
            header,
            children: sub,
            ..
        } = node
        else {
            continue;
        };
        let name = if let Some((k, v)) = split_kv_colon(header) {
            if k.eq_ignore_ascii_case("Name") {
                unquote(v).to_owned()
            } else {
                header.clone()
            }
        } else {
            header.clone()
        };
        let mut surf = SurfaceDef {
            name,
            ..Default::default()
        };
        for item in sub {
            let Node::Line { text, .. } = item else {
                continue;
            };
            let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
                continue;
            };
            match k.to_ascii_lowercase().as_str() {
                "index" => surf.index = parse_u32(v, FORMAT, k)?,
                "color" => surf.color = parse_rgb_u8(v, FORMAT, k)?,
                "friction" => surf.friction = parse_f32(v, FORMAT, k)?,
                "rolling_resistance" => surf.rolling_resistance = parse_f32(v, FORMAT, k)?,
                "roughness" => surf.roughness = parse_f32(v, FORMAT, k)?,
                "visual_quality" => surf.visual_quality = parse_u32(v, FORMAT, k)?,
                "damage" => surf.damage = parse_u32(v, FORMAT, k)?,
                _ => {}
            }
        }
        surfaces.push(surf);
    }
    Ok(surfaces)
}

fn parse_terrain_file(children: &[Node]) -> Result<String> {
    for node in children {
        if let Node::Line { text, .. } = node {
            if let Some((k, v)) = split_kv_colon(text) {
                if k.eq_ignore_ascii_case("File") {
                    return Ok(unquote(v).to_owned());
                }
            } else if !text.is_empty() {
                return Ok(unquote(text).to_owned());
            }
        }
    }
    Err(parse_err(FORMAT, "Terrain_File block missing File entry"))
}

fn parse_audio_data(
    children: &[Node],
    music_track: &mut Option<u32>,
    env_sounds: &mut Vec<EnvSound>,
) -> Result<()> {
    for node in children {
        let Node::Line { text, .. } = node else {
            continue;
        };
        let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
            continue;
        };
        if k.eq_ignore_ascii_case("Music_Track") {
            *music_track = Some(parse_u32(v, FORMAT, k)?);
        } else if k.eq_ignore_ascii_case("Global_Env_Sound") {
            let parts: Vec<&str> = v.split_whitespace().collect();
            if parts.len() >= 3 {
                env_sounds.push(EnvSound {
                    file: parts[0].to_owned(),
                    min_interval: parse_f32(parts[1], FORMAT, "Global_Env_Sound.min")?,
                    max_interval: parse_f32(parts[2], FORMAT, "Global_Env_Sound.max")?,
                });
            }
        }
    }
    Ok(())
}

fn parse_ai_mesh(children: &[Node]) -> Option<String> {
    for node in children {
        if let Node::Line { text, .. } = node
            && let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text))
            && k.eq_ignore_ascii_case("file")
        {
            let s = unquote(v);
            if !s.is_empty() {
                return Some(s.to_owned());
            }
        }
    }
    None
}

fn parse_position_points(children: &[Node], field: &str) -> Result<Vec<Vec3>> {
    let mut pts = Vec::new();
    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } if header.eq_ignore_ascii_case("Position") => {
                for item in sub {
                    if let Node::Line { text, .. } = item {
                        pts.push(parse_vec3_line(text, FORMAT, field)?);
                    }
                }
            }
            Node::Line { text, .. } => {
                pts.push(parse_vec3_line(text, FORMAT, field)?);
            }
            Node::Block { .. } => {}
        }
    }
    Ok(pts)
}

fn parse_segment_block(header: &str, children: &[Node]) -> Result<Option<RoadSegment>> {
    if header.eq_ignore_ascii_case("Curved") {
        let pts = parse_position_points(children, "Curved.Position")?;
        if pts.len() != 4 {
            return Err(parse_err(
                FORMAT,
                format!(
                    "Curved segment expected 4 control points, got {}",
                    pts.len()
                ),
            ));
        }
        Ok(Some(RoadSegment::Curved([pts[0], pts[1], pts[2], pts[3]])))
    } else if header.eq_ignore_ascii_case("Straight") {
        let pts = parse_position_points(children, "Straight.Position")?;
        if pts.len() != 2 {
            return Err(parse_err(
                FORMAT,
                format!("Straight segment expected 2 points, got {}", pts.len()),
            ));
        }
        Ok(Some(RoadSegment::Straight([pts[0], pts[1]])))
    } else {
        Ok(None)
    }
}

fn parse_road(children: &[Node]) -> Result<RoadDef> {
    let mut road = RoadDef::default();
    for node in children {
        match node {
            Node::Line { text, .. } => {
                if let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) {
                    match k.to_ascii_lowercase().as_str() {
                        "name" => road.name = unquote(v).to_owned(),
                        "filename" => road.filename = unquote(v).to_owned(),
                        "lanes" => road.lanes = parse_u32(v, FORMAT, k)?,
                        _ => {}
                    }
                }
            }
            Node::Block {
                header,
                children: sub,
                ..
            } => {
                if let Some(seg) = parse_segment_block(header, sub)? {
                    road.segments.push(seg);
                }
            }
        }
    }
    Ok(road)
}

fn parse_path(children: &[Node]) -> Result<PathDef> {
    let mut path = PathDef::default();
    for node in children {
        match node {
            Node::Line { text, .. } => {
                if let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text))
                    && k.eq_ignore_ascii_case("Name")
                {
                    path.name = unquote(v).to_owned();
                }
            }
            Node::Block {
                header,
                children: sub,
                ..
            } => {
                if let Some(seg) = parse_segment_block(header, sub)? {
                    path.segments.push(seg);
                }
            }
        }
    }
    Ok(path)
}

fn parse_transform(children: &[Node]) -> Result<([[f32; 3]; 3], [f32; 3])> {
    let mut rows = Vec::with_capacity(4);
    for node in children {
        if let Node::Line { text, .. } = node {
            rows.push(parse_vec3_line(text, FORMAT, "Transform")?.to_array());
        }
    }
    if rows.len() != 4 {
        return Err(parse_err(
            FORMAT,
            format!("Transform block expected 4 rows, got {}", rows.len()),
        ));
    }
    Ok(([rows[0], rows[1], rows[2]], rows[3]))
}

fn parse_opt_none(v: &str) -> Option<String> {
    let s = unquote(v);
    if s.is_empty() || s.eq_ignore_ascii_case("None") {
        None
    } else {
        Some(s.to_owned())
    }
}

fn parse_object_placement(children: &[Node]) -> Result<ObjectPlacement> {
    let mut transform = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut position = [0.0; 3];
    let mut file = String::new();
    let mut driver = None;
    let mut driver_id = None;
    let mut name = String::new();
    let mut team = 0;
    let mut extra_fields = Vec::new();

    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } if header.eq_ignore_ascii_case("Transform") => {
                let (m, p) = parse_transform(sub)?;
                transform = m;
                position = p;
            }
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "file" => file = unquote(v).to_owned(),
                    "driver" => driver = parse_opt_none(v),
                    "driver_id" => driver_id = parse_opt_none(v),
                    "name" => name = unquote(v).to_owned(),
                    "team" => team = parse_i32(v, FORMAT, k)?,
                    _ => extra_fields.push((k.to_owned(), v.to_owned())),
                }
            }
            Node::Block { .. } => {}
        }
    }

    Ok(ObjectPlacement {
        transform,
        position,
        file,
        driver,
        driver_id,
        name,
        team,
        extra_fields,
    })
}

fn parse_light_object(children: &[Node]) -> Result<LightObject> {
    let mut transform = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let mut position = [0.0; 3];
    let mut color_rgb = [0u8; 3];
    let mut radius = 0.0f32;
    let mut distance = 0.0f32;
    let mut prelight = false;

    for node in children {
        match node {
            Node::Block {
                header,
                children: sub,
                ..
            } if header.eq_ignore_ascii_case("Transform") => {
                let (m, p) = parse_transform(sub)?;
                transform = m;
                position = p;
            }
            Node::Line { text, .. } => {
                let Some((k, v)) = split_kv_colon(text).or_else(|| split_kv_any(text)) else {
                    continue;
                };
                match k.to_ascii_lowercase().as_str() {
                    "light_red" => color_rgb[0] = parse_u8(v, FORMAT, k)?,
                    "light_green" => color_rgb[1] = parse_u8(v, FORMAT, k)?,
                    "light_blue" => color_rgb[2] = parse_u8(v, FORMAT, k)?,
                    "light_radius" => radius = parse_f32(v, FORMAT, k)?,
                    "light_distance" => distance = parse_f32(v, FORMAT, k)?,
                    "prelight" => prelight = parse_bool_int(v, FORMAT, k)?,
                    _ => {}
                }
            }
            Node::Block { .. } => {}
        }
    }

    Ok(LightObject {
        transform,
        position,
        color_rgb,
        radius,
        distance,
        prelight,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_retail_no_weapon_restriction_flags() {
        let src = r#"
World_Data {
    Mission_Description: "Custom Restricted Arena"
    No_Armor
    No_Shields: 1
    No_Specials: 0
    No_Droppers
    No_Mortars: 1
    No_Bumpers: 1
    No_Energy_Weapons
    No_Liquid_Throwers: 1
}
Terrain_File {
    test.mrm
}
"#;
        let lvl = parse_msa(src).expect("parse restricted msa");
        let r = lvl.world.restrictions;
        assert!(r.no_armor);
        assert!(r.no_shields);
        assert!(!r.no_specials);
        assert!(r.no_droppers);
        assert!(r.no_mortars);
        assert!(r.no_bumpers);
        assert!(r.no_energy_weapons);
        assert!(r.no_liquid_throwers);
    }
}
