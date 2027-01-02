use std::collections::HashMap;

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use i82_formats::ascii::{
    MsaLevel, ObjectClass, ObjectDef, ObjectPlacement, decode_i82_text, parse_cdf, parse_msa,
    parse_stf, parse_vdf,
};
use i82_formats::mrm::MrmTerrain;
use i82_formats::sbx::{MAT_FLAG_ADDITIVE, MAT_FLAG_UNLIT, SbxModel};
use i82_vfs::VfsProvider;

use crate::headlight::{RETAIL_LAMP_INTENSITY, RETAIL_LAMP_MARK};
use crate::model::{
    ModelLod, StaticSbxPrototypeCache, resolve_sbx_bytes, safe_transform_from_mat4,
    sbx_has_moving_animation, spawn_sbx_ambient_prop_clip, spawn_sbx_gate_prop,
    spawn_sbx_switch_prop, spawn_static_sbx_cached, spawn_vehicle,
};
use crate::realism::AerialHaze;
use crate::rt_bake::{ArenaRtBaker, StaticProp};
use crate::sky::{
    arena_environment, build_distance_fog, ground_albedo, retail_reflection_environments,
    spawn_haze_shell, spawn_sky_with_fog, texture_average,
};
use crate::terrain::spawn_terrain_with_baker;
use crate::texture::{TextureCache, TextureRole};
use crate::{
    AnimatedWater, ArenaRoot, BreakablePropVisual, BunkerVisual, GatePropVisual, I82RenderConfig,
    LoadedArenaSummary, RenderResult, TrafficLightLens, TrafficLightVisual, WaterBlocks,
};

struct TrafficLightLensAssets {
    quad: Handle<Mesh>,
    green: Handle<StandardMaterial>,
    yellow: Handle<StandardMaterial>,
    red: Handle<StandardMaterial>,
}

const TRAFFIC_LIGHT_LENS_SPECS: [(&str, &str, u8, Vec3); 6] = [
    ("null1", "cube5", 2, Vec3::new(-8.43, 13.52, 0.21)),
    ("null1", "cube5_2", 1, Vec3::new(-8.43, 12.70, 0.21)),
    ("null1", "cube5_1", 0, Vec3::new(-8.43, 11.90, 0.21)),
    ("null2", "cube5_3", 2, Vec3::new(-12.70, 13.50, 0.21)),
    ("null2", "cube5_6", 1, Vec3::new(-12.70, 12.69, 0.21)),
    ("null2", "cube5_4", 0, Vec3::new(-12.70, 11.89, 0.21)),
];

fn traffic_light_lens_position(
    model: &SbxModel,
    head_name: &str,
    lens_name: &str,
    fallback: Vec3,
) -> Vec3 {
    let found_idx = model
        .find_node(head_name)
        .and_then(|head_idx| {
            model
                .children(head_idx)
                .into_iter()
                .find(|&ci| model.nodes[ci].name.eq_ignore_ascii_case(lens_name))
        })
        .or_else(|| model.find_node(lens_name));

    if let Some(idx) = found_idx {
        let pos = model.world_transform(idx).w_axis.truncate();
        if pos.is_finite() {
            return pos;
        }
    }
    fallback
}

pub fn ctf_base_team(file_low: &str, placement_team: i32) -> u8 {
    // Retail A1: trust explicit placement_team (1..=4) first (fixes m12.msa where ctfba1 is Team 2 and ctfba2 is Team 1)
    if (1..=4).contains(&placement_team) {
        placement_team as u8
    } else if file_low.contains("ctfba2") {
        2
    } else if file_low.contains("ctfba3") {
        3
    } else if file_low.contains("ctfba4") {
        4
    } else {
        1
    }
}

/// The fish of a team. Gold and grey have no model of their own.
pub fn trout_model(team: i32, vfs: &dyn VfsProvider) -> Option<SbxModel> {
    let (file, tint) = match team {
        2 => ("a_cptflr.sbx", None),
        3 => ("a_cptflb.sbx", Some([1.0, 0.85, 0.18])),
        4 => ("a_cptflb.sbx", Some([0.75, 0.78, 0.82])),
        _ => ("a_cptflb.sbx", None),
    };
    let mut model = SbxModel::parse(&resolve_sbx_bytes(file, vfs).ok()?).ok()?;
    if let Some(rgb) = tint {
        tint_sbx_model(&mut model, rgb);
    }
    Some(model)
}

fn tint_sbx_model(model: &mut SbxModel, rgb: [f32; 3]) {
    for mat in &mut model.materials {
        mat.diffuse = rgb;
    }
    for node in &mut model.nodes {
        if let Some(mesh) = &mut node.mesh
            && !mesh.vertex_colors.is_empty()
        {
            mesh.vertex_colors.fill([255, 255, 255]);
        }
    }
}

pub fn placement_to_transform(placement: &ObjectPlacement) -> Transform {
    let r0 = Vec3::from_array(placement.transform[0]);
    let r1 = Vec3::from_array(placement.transform[1]);
    let r2 = Vec3::from_array(placement.transform[2]);
    let pos = Vec3::from_array(placement.position);
    let mat = Mat4::from_cols(
        r0.extend(0.0),
        r1.extend(0.0),
        r2.extend(0.0),
        pos.extend(1.0),
    );
    safe_transform_from_mat4(mat)
}

fn cached_stf<'a>(
    cache: &'a mut HashMap<String, Option<ObjectDef>>,
    name: &str,
    vfs: &dyn VfsProvider,
) -> Option<&'a ObjectDef> {
    if !cache.contains_key(name) {
        let parsed = vfs
            .read_bytes(name)
            .ok()
            .and_then(|b| parse_stf(&decode_i82_text(&b)).ok());
        cache.insert(name.to_owned(), parsed);
    }
    cache.get(name)?.as_ref()
}

/// Models of all props placed in a level, by file name.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn placed_models(
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
) -> HashMap<String, Option<SbxModel>> {
    let (mut props, mut models) = (HashMap::new(), HashMap::new());
    for placement in &msa.objects {
        let file = placement.file.trim().to_ascii_lowercase();
        if file.ends_with(".stf")
            && let Some(stf) = cached_stf(&mut props, &file, vfs)
            && !stf.window
            && let Some(geom) = stf.entity.geometry_files.first()
        {
            cached_model(&mut models, geom, vfs);
        }
    }
    models
}

/// Unplaced retail tunnels in the Lost Vault whose walls only face inwards. No shipped level
/// uses them; without a back face you hit a solid wall you cannot see.
const VAULT_OPEN_SHELLS: [&str; 2] = ["a_swsts1", "a_49tnst"];

fn cached_model<'a>(
    cache: &'a mut HashMap<String, Option<SbxModel>>,
    geom: &str,
    vfs: &dyn VfsProvider,
) -> Option<&'a SbxModel> {
    let key = geom.trim().to_ascii_lowercase();
    let open_shell = VAULT_OPEN_SHELLS.contains(&key.trim_end_matches(".six"));
    cache
        .entry(key)
        .or_insert_with(|| {
            resolve_sbx_bytes(geom, vfs)
                .ok()
                .and_then(|b| SbxModel::parse(&b).ok())
                .map(|mut model| {
                    if open_shell {
                        for mat in &mut model.materials {
                            mat.flags |= i82_formats::sbx::MAT_FLAG_TWO_SIDED;
                        }
                    }
                    model
                })
        })
        .as_ref()
}

pub(crate) fn collect_static_props(
    msa: &MsaLevel,
    vfs: &dyn VfsProvider,
    definitions: &mut HashMap<String, Option<ObjectDef>>,
    models: &mut HashMap<String, Option<SbxModel>>,
) -> Vec<StaticProp> {
    let mut props = Vec::new();
    let mut palette = HashMap::new();
    for placement in &msa.objects {
        let name = placement.file.trim().to_ascii_lowercase();
        if !name.ends_with(".stf")
            || ["spawn", "marker", "invis"]
                .iter()
                .any(|s| name.contains(s))
        {
            continue;
        }
        let Some(def) = cached_stf(definitions, &name, vfs) else {
            continue;
        };
        if def.window
            || !matches!(
                def.class,
                ObjectClass::Structure | ObjectClass::TrafficLight | ObjectClass::AspenTree
            )
        {
            continue;
        }
        let Some(model) = def
            .entity
            .geometry_files
            .first()
            .and_then(|g| cached_model(models, g, vfs))
        else {
            continue;
        };
        let world = placement_to_transform(placement).to_matrix();
        let emissions: Vec<_> = model
            .materials
            .iter()
            .map(|mat| {
                let Some(tex) = mat.texture_name.as_deref() else {
                    return Vec3::ZERO;
                };
                let source = if let Some((_, lights)) = crate::vegas_facade_lightmap(tex) {
                    lights
                } else if mat.flags & (MAT_FLAG_ADDITIVE | MAT_FLAG_UNLIT) != 0 {
                    tex
                } else {
                    return Vec3::ZERO;
                };
                let rgb = *palette
                    .entry(source.to_owned())
                    .or_insert_with(|| texture_average(source, vfs).unwrap_or_default());
                rgb / rgb.max_element().max(0.2)
            })
            .collect();
        // Keep separate bounds for decks, piers, and lamp arms instead of
        // filling all the air beneath a bridge with a single solid box.
        for (i, node) in model.nodes.iter().enumerate() {
            let Some(mesh) = &node.mesh else { continue };
            if mesh.faces.is_empty() || !crate::model::should_render_node(model, i, ModelLod::Lod1)
            {
                continue;
            }
            let transform = world * safe_transform_from_mat4(model.world_transform(i)).to_matrix();
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for &vertex in &mesh.vertices {
                let p = transform.transform_point3(Vec3::from_array(vertex));
                min = min.min(p);
                max = max.max(p);
            }
            if !min.is_finite() || !max.is_finite() || (max - min).max_element() < 2.0 {
                continue;
            }
            let emission = mesh
                .faces
                .iter()
                .filter_map(|face| emissions.get(face.material_index as usize))
                .copied()
                .fold(Vec3::ZERO, Vec3::max);
            props.push(StaticProp { min, max, emission });
        }
    }
    props
}

/// One flat quad per strip, in world coordinates. Texture coordinates run once over the map.
fn water_surface_mesh(strips: &[[f32; 4]]) -> Mesh {
    let mut positions = Vec::with_capacity(strips.len() * 4);
    let mut indices = Vec::with_capacity(strips.len() * 6);
    for &[x0, z0, x1, z1] in strips {
        let i = positions.len() as u32;
        positions.extend([[x0, 0.0, z0], [x1, 0.0, z0], [x0, 0.0, z1], [x1, 0.0, z1]]);
        indices.extend([i, i + 2, i + 1, i + 1, i + 2, i + 3]);
    }
    let uvs: Vec<[f32; 2]> = positions
        .iter()
        .map(|p| [p[0] / AnimatedWater::SPAN, p[2] / AnimatedWater::SPAN])
        .collect();
    let normals = vec![[0.0, 1.0, 0.0]; positions.len()];
    Mesh::new(
        bevy::mesh::PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(bevy::mesh::Indices::U32(indices))
}

/// Every flat model the levels use: road crossings (`ra22xa22.stf`, `ra22_d22.stf`), ragged road
/// ends (`rtr_aa22.stf`) and the concrete pads of Area 49.
fn lies_on_the_ground(file: &str) -> bool {
    let b = file.as_bytes();
    let road = |p: &[u8]| {
        p[0] == b'r' && p[1].is_ascii_lowercase() && p[2..4].iter().all(u8::is_ascii_digit)
    };
    let crossing = b.len() == 12
        && road(b)
        && (b[4].is_ascii_lowercase() || b[4] == b'_')
        && b[5].is_ascii_lowercase()
        && b[6..8].iter().all(u8::is_ascii_digit);
    crossing
        || file.starts_with("rtr_")
        || file.starts_with("a_49hlp1")
        || file.starts_with("a_49tmc1")
}

#[allow(clippy::too_many_arguments)]
pub fn spawn_arena(
    commands: &mut Commands,
    level_name: &str,
    vfs: &dyn VfsProvider,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cfg: &I82RenderConfig,
) -> RenderResult<(Entity, LoadedArenaSummary, DistanceFog)> {
    let msa_name = if level_name.to_ascii_lowercase().ends_with(".msa") {
        level_name.to_string()
    } else {
        format!("{level_name}.msa")
    };
    let msa_bytes = vfs.read_bytes(&msa_name)?;
    let mut msa = parse_msa(&decode_i82_text(&msa_bytes))?;

    let mrm_bytes = vfs.read_bytes(&msa.terrain_file)?;
    let mrm = MrmTerrain::parse(&mrm_bytes)?;

    let root = commands
        .spawn((ArenaRoot, Transform::default(), Visibility::default()))
        .id();

    let mut textures = TextureCache::for_arena(cfg, msa.world.weather);
    textures.neon_lights = crate::night::lights_arena(cfg, &msa.world);
    textures.night = crate::night::is_night(&msa.world);
    textures.pavement = crate::night::Pavement::for_arena(cfg, &msa.world);
    commands.insert_resource(crate::night::WetArena::from(textures.pavement));
    let mut street_lamps: Option<Option<crate::model::StreetLampArt>> = None;
    let mut night_lights = crate::night::NightLightBuilder::new(cfg, &msa_name, &msa.world);

    let mut stf_cache = HashMap::new();
    let mut sbx_cache = HashMap::new();
    let soil =
        (cfg.raytraced_bake || cfg.enhanced_lighting).then(|| ground_albedo(&msa, Some(&mrm), vfs));
    let real_sky = crate::outdoor::sky_for_arena(cfg, &msa_name, &msa, vfs, soil);
    if let Some(sky) = &real_sky {
        // Render-side copy only: shadows and baked light follow the sun that is drawn.
        msa.world.lighting.dir = sky.sun_dir.to_array();
    }
    let mut fog = build_distance_fog(&msa, cfg);
    let mut surface_fog = None;
    if let Some(retail_refl) = retail_reflection_environments(&msa, vfs, images) {
        commands.insert_resource(retail_refl);
    } else {
        commands.remove_resource::<crate::RetailReflectionEnvironmentMap>();
    }
    let baker = if let Some(ground) = soil {
        let (env_map, tint) = match &real_sky {
            Some(sky) => (sky.environment(&msa, ground, images), Some(sky.fog_color())),
            None => arena_environment(&msa, vfs, images, ground, cfg.hardware_raytracing),
        };
        commands.insert_resource(crate::ArenaSkyEnvironmentMap { env_map });
        if let Some(color) = tint {
            fog.color = color.with_alpha(fog.color.alpha());
            surface_fog = tint;
        }
        cfg.raytraced_bake.then(|| {
            let props = collect_static_props(&msa, vfs, &mut stf_cache, &mut sbx_cache);
            ArenaRtBaker::new(&msa, &mrm, props, ground)
        })
    } else {
        // Arena reloads reuse the same world.
        commands.remove_resource::<crate::ArenaSkyEnvironmentMap>();
        None
    };
    commands.insert_resource(crate::ArenaFogReach::new(&msa.world, cfg));
    let terrain_stats = spawn_terrain_with_baker(
        commands,
        root,
        &msa,
        &mrm,
        vfs,
        &mut textures,
        meshes,
        materials,
        images,
        cfg,
        baker.as_ref(),
    )?;
    drop(baker);
    let mut props = || collect_static_props(&msa, vfs, &mut stf_cache, &mut sbx_cache);
    let shelters = real_sky
        .as_ref()
        .filter(|sky| sky.mood.is_day())
        .and_then(|_| crate::outdoor::Shelters::new(&props()));
    match shelters {
        Some(shelters) => commands.insert_resource(shelters),
        None => commands.remove_resource::<crate::outdoor::Shelters>(),
    }
    match crate::outdoor::plants::CoverField::for_arena(cfg, &msa, &mrm, vfs, props, root) {
        Some(field) => commands.insert_resource(field),
        None => commands.remove_resource::<crate::outdoor::plants::CoverField>(),
    }

    let sun_illuminance = spawn_sky_with_fog(
        commands,
        root,
        &msa,
        vfs,
        &mut textures,
        meshes,
        materials,
        images,
        cfg,
        surface_fog,
        real_sky.as_ref(),
    )?;
    if let Some(sky) = real_sky {
        sky.haze.apply_to_fog(&mut fog, 0.0);
        commands.insert_resource(sky.haze);
    } else if cfg.realism.aerial_haze {
        let haze = AerialHaze::new(&msa, fog.color, sun_illuminance);
        haze.apply_to_fog(&mut fog, 0.0);
        spawn_haze_shell(commands, root, &haze, meshes, materials);
        commands.insert_resource(haze);
    } else {
        commands.remove_resource::<AerialHaze>();
    }

    // Retail A1 (PARITY_AUDIT_WAVE34.md): spawn `.msa` `Light_Object_Header` point lights
    // (m04: 102, m09: 102, t23: 103, t08: 9). Deduplicate tight clusters within 8 m and cap
    // unshadowed lights (16 on WebGL2 CPU-clustered wasm32, 128 on Native) so dark tunnels glow
    // without crushing WebGL2 fragment/cluster performance (Wave 220).
    let filmed = cfg.enhanced_lighting || cfg.hardware_raytracing;
    let max_arena_point_lights: usize = if cfg!(target_arch = "wasm32") {
        // Classic's lamps reach less far, so few of them meet in one place.
        if filmed { 16 } else { 48 }
    } else {
        128
    };
    let mut placed_lights: Vec<Vec3> = Vec::with_capacity(max_arena_point_lights);
    for light in &msa.lights {
        if placed_lights.len() >= max_arena_point_lights {
            break;
        }
        let pos = Vec3::from_array(light.position);
        // One light of t25 reaches 40 cm, which the widening below would turn into a floodlight.
        let unseen = light.radius.max(light.distance) < 1.0;
        if !pos.is_finite() || light.color_rgb == [0, 0, 0] || unseen {
            continue;
        }
        let range = if cfg.enhanced_lighting {
            light.radius.max(light.distance).clamp(25.0, 90.0)
        } else {
            light.radius.max(light.distance)
        };
        if placed_lights
            .iter()
            .any(|p| p.distance_squared(pos) < 8.0 * 8.0)
        {
            continue;
        }
        placed_lights.push(pos);
        let (intensity, radius) = if filmed {
            (140_000.0, 0.0)
        } else {
            (RETAIL_LAMP_INTENSITY, RETAIL_LAMP_MARK)
        };
        commands.spawn((
            PointLight {
                color: Color::srgb_u8(light.color_rgb[0], light.color_rgb[1], light.color_rgb[2]),
                intensity,
                range,
                radius,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(pos),
            ChildOf(root),
        ));
    }

    let mut summary = LoadedArenaSummary {
        level_name: msa_name,
        description: msa.world.mission_description.clone(),
        terrain_file: msa.terrain_file.clone(),
        terrain_chunks: terrain_stats.chunk_count,
        terrain_triangles: terrain_stats.triangle_count,
        road_meshes: terrain_stats.road_count,
        lights_spawned: placed_lights.len(),
        ..default()
    };

    let (_, fog_max, clip_plane) = crate::effective_fog_range(&msa.world, cfg);
    let prop_vis_max = fog_max.max(clip_plane) * cfg.realism.reach() * crate::side_reach(cfg);
    let breakable_vis_end = if cfg!(target_arch = "wasm32") {
        prop_vis_max.min(380.0)
    } else {
        prop_vis_max + 60.0
    };
    let traffic_lens_vis = VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: 220.0..220.0,
        use_aabb: false,
    };
    let mut traffic_lens_assets: Option<TrafficLightLensAssets> = None;
    let mut static_prop_cache = StaticSbxPrototypeCache::default();
    #[cfg(not(target_arch = "wasm32"))]
    if textures.realism.detailed_buildings && !textures.hardware_raytracing {
        sbx_cache.extend(placed_models(&msa, vfs));
        let models: Vec<_> = sbx_cache
            .iter()
            .filter_map(|(k, m)| Some((k, m.as_ref()?)))
            .collect();
        static_prop_cache
            .detailed
            .prepare(&models, vfs, &mut textures);
    }

    let mut ctf_positions: Vec<Vec3> = Vec::new();
    let mut obj_positions: Vec<Vec3> = Vec::new();

    for (placement_idx, placement) in msa.objects.iter().enumerate() {
        let file_low = placement.file.trim().to_ascii_lowercase();
        let mut tf = placement_to_transform(placement);
        // These lie exactly at ground height and would flicker in and out of it. A little above the
        // roads, which are lifted too.
        if lies_on_the_ground(&file_low) {
            tf.translation.y += 0.05;
        }

        if file_low.contains("spawn") {
            summary.spawn_points += 1;
            if !cfg.show_markers {
                continue;
            }
        }
        if file_low.contains("ctfba") {
            summary.ctf_bases += 1;
            ctf_positions.push(tf.translation);
        }
        if file_low.contains("gyrpt") {
            summary.regen_pads += 1;
        }

        if file_low.ends_with(".stf") {
            // Wave 65B: on-foot Trip/Training starts (a01, t04, t17, t25) place `taurus.stf` with
            // `Name: user`/`USER` as the player pedestrian spawn marker. Skip spawning a frozen static
            // statue in playable mode so only the live animated `PedestrianVisual` renders.
            if !cfg.spawn_static_vehicles
                && file_low == "taurus.stf"
                && placement.name.trim().eq_ignore_ascii_case("user")
            {
                continue;
            }
            if let Some(stf_def) = cached_stf(&mut stf_cache, &file_low, vfs)
                && let Some(geom) = stf_def.entity.geometry_files.first()
                && let Some(model) = cached_model(&mut sbx_cache, geom, vfs)
            {
                let is_animated_gate = stf_def.class == ObjectClass::Gate
                    && !stf_def.window
                    && sbx_has_moving_animation(model);
                let is_animated_switch = stf_def.class == ObjectClass::Switch
                    && !stf_def.window
                    && sbx_has_moving_animation(model);
                let is_node_animated_prop = !stf_def.window
                    && !is_animated_gate
                    && !is_animated_switch
                    && (model.header_flags & i82_formats::sbx::HEADER_FLAG_NODE_ANIM) != 0
                    && model.nodes.iter().any(|n| !n.animations.is_empty())
                    // Many houses carry a clip that never moves them.
                    && !(static_prop_cache.has_detail(geom) && !sbx_has_moving_animation(model));
                let trimmed_name = placement.name.trim();
                let is_named_actor = !trimmed_name.is_empty()
                    && !trimmed_name.eq_ignore_ascii_case("untitled")
                    && !trimmed_name.eq_ignore_ascii_case("none");
                let is_breakable_prop = stf_def.window
                    || stf_def.breakaway
                    || stf_def.destructible
                    || stf_def.explodes
                    || stf_def.is_script_breakable(trimmed_name, model);
                let base_team = (stf_def.class == ObjectClass::CtfBase)
                    .then(|| ctf_base_team(&file_low, placement.team));
                let allow_world_batch = !is_named_actor
                    && !is_breakable_prop
                    && base_team.is_none()
                    && stf_def.class != ObjectClass::Gate
                    && stf_def.class != ObjectClass::Switch
                    && stf_def.class != ObjectClass::TrafficLight;
                let spawn_res: RenderResult<Option<Entity>> = if is_animated_gate {
                    spawn_sbx_gate_prop(
                        commands,
                        Some(root),
                        tf,
                        model,
                        ModelLod::Lod1,
                        placement_idx as u32,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                    )
                    .map(Some)
                } else if is_animated_switch {
                    spawn_sbx_switch_prop(
                        commands,
                        Some(root),
                        tf,
                        model,
                        ModelLod::Lod1,
                        placement_idx as u32,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                    )
                    .map(Some)
                } else if is_node_animated_prop {
                    // Pedestrian NPC rigs (skye/dickie/sheriff/sss) store standing idle on clip 15,
                    // whereas clip 0 is forward run/walk. Play idle so stationary NPCs do not run
                    // in place on a treadmill.
                    let ambient_clip = if stf_def.class == ObjectClass::Pedestrian {
                        15
                    } else {
                        0
                    };
                    spawn_sbx_ambient_prop_clip(
                        commands,
                        Some(root),
                        tf,
                        model,
                        ModelLod::Lod1,
                        ambient_clip,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                    )
                    .map(Some)
                } else {
                    let vis_end = if is_breakable_prop {
                        breakable_vis_end
                    } else {
                        prop_vis_max
                    };
                    let vis_distance = (!allow_world_batch && !is_named_actor).then_some(vis_end);
                    spawn_static_sbx_cached(
                        commands,
                        Some(root),
                        tf,
                        geom,
                        model,
                        stf_def.window,
                        allow_world_batch,
                        vis_distance,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                        &mut static_prop_cache,
                    )
                };
                if let Ok(maybe_ent) = spawn_res {
                    if textures.neon_lights {
                        let owner = maybe_ent
                            .filter(|_| is_breakable_prop || is_named_actor || base_team.is_some());
                        let neon = &mut textures.neon;
                        night_lights.add(geom, model, stf_def, tf, owner, neon, vfs);
                    }
                    for head in crate::night::lamp_heads(model) {
                        let art = street_lamps.get_or_insert_with(|| {
                            crate::model::StreetLampArt::new(
                                vfs,
                                &mut textures,
                                meshes,
                                materials,
                                images,
                            )
                        });
                        let (parent, at) = match maybe_ent {
                            Some(e) if is_breakable_prop || is_named_actor => (e, head),
                            _ => (root, tf.transform_point(head)),
                        };
                        if let Some(art) = art {
                            art.spawn(commands, parent, at);
                        }
                    }
                    if let Some(ent) = maybe_ent {
                        if is_named_actor {
                            commands.entity(ent).insert(crate::MissionActorVisual {
                                name: trimmed_name.to_string(),
                            });
                        }
                        if let Some(team) = base_team {
                            commands.entity(ent).insert(crate::TroutBaseVisual { team });
                        }
                        if is_breakable_prop {
                            commands.entity(ent).insert(BreakablePropVisual {
                                prop_id: placement_idx as u32,
                                is_window: stf_def.window,
                                geom_file: geom.clone(),
                                initial_transform: tf,
                            });
                        }
                        if stf_def.class == ObjectClass::Gate
                            && !stf_def.driveable
                            && !is_animated_gate
                            && !file_low.contains("mldpt")
                        {
                            commands.entity(ent).insert(GatePropVisual {
                                prop_id: placement_idx as u32,
                                base_y: tf.translation.y,
                                lift_height: 5.5,
                            });
                        }
                        if stf_def.class == ObjectClass::TrafficLight {
                            let fwd = tf.rotation * Vec3::Z;
                            // 0x100bad2f, 0x100ba918: those facing along X start green.
                            let phase_offset = if fwd.x.abs() > fwd.z.abs() { 0.0 } else { 18.0 };
                            commands.spawn((
                                PointLight {
                                    color: Color::srgb(0.15, 1.0, 0.25),
                                    intensity: 180_000.0,
                                    range: 22.0,
                                    shadow_maps_enabled: false,
                                    ..default()
                                },
                                Transform::from_xyz(0.0, 5.2, 0.0),
                                TrafficLightVisual { phase_offset },
                                ChildOf(ent),
                            ));

                            let lens_assets = traffic_lens_assets.get_or_insert_with(|| {
                                let flare_tex = textures
                                    .load("lffwhite.tga", TextureRole::Prop, vfs, images)
                                    .or_else(|| {
                                        textures.load("lfhhead.tga", TextureRole::Prop, vfs, images)
                                    })
                                    .map(|(h, _)| h);
                                let red_flare_tex = textures
                                    .load("lffred.tga", TextureRole::Prop, vfs, images)
                                    .map(|(h, _)| h)
                                    .or_else(|| flare_tex.clone());
                                let quad = meshes.add(Rectangle::new(0.95, 0.95));
                                let make_mat = |base: Color,
                                                emissive: LinearRgba,
                                                tex: Option<Handle<Image>>| {
                                    StandardMaterial {
                                        base_color: base,
                                        base_color_texture: tex,
                                        emissive,
                                        alpha_mode: AlphaMode::Add,
                                        unlit: true,
                                        double_sided: true,
                                        cull_mode: None,
                                        ..default()
                                    }
                                };
                                TrafficLightLensAssets {
                                    quad,
                                    green: materials.add(make_mat(
                                        Color::srgba(0.15, 1.0, 0.28, 0.95),
                                        LinearRgba::rgb(0.45, 3.0, 0.85),
                                        flare_tex.clone(),
                                    )),
                                    yellow: materials.add(make_mat(
                                        Color::srgba(1.0, 0.85, 0.15, 0.95),
                                        LinearRgba::rgb(3.0, 2.55, 0.45),
                                        flare_tex,
                                    )),
                                    red: materials.add(make_mat(
                                        Color::srgba(1.0, 0.24, 0.20, 0.96),
                                        LinearRgba::rgb(3.2, 0.55, 0.45),
                                        red_flare_tex,
                                    )),
                                }
                            });

                            let initial_active = if phase_offset < 15.0 {
                                0
                            } else if phase_offset < 18.0 {
                                1
                            } else {
                                2
                            };

                            for &(head_name, lens_name, signal_state, fallback) in
                                &TRAFFIC_LIGHT_LENS_SPECS
                            {
                                let pos = traffic_light_lens_position(
                                    model, head_name, lens_name, fallback,
                                );
                                let mat = match signal_state {
                                    0 => lens_assets.green.clone(),
                                    1 => lens_assets.yellow.clone(),
                                    _ => lens_assets.red.clone(),
                                };
                                let vis = if signal_state == initial_active {
                                    Visibility::Inherited
                                } else {
                                    Visibility::Hidden
                                };
                                commands.spawn((
                                    TrafficLightLens {
                                        phase_offset,
                                        signal_state,
                                    },
                                    Mesh3d(lens_assets.quad.clone()),
                                    MeshMaterial3d(mat),
                                    Transform::from_translation(pos + Vec3::Z * 0.08),
                                    vis,
                                    traffic_lens_vis.clone(),
                                    ChildOf(ent),
                                ));
                            }
                        }
                    }
                    summary.static_objects_spawned += 1;
                    obj_positions.push(tf.translation);
                }
            }
        } else if file_low.ends_with(".vdf")
            && (cfg.spawn_static_vehicles
                || file_low.contains("bnk")
                || file_low.contains("bunker"))
        {
            let is_bunker = file_low.contains("bnk") || file_low.contains("bunker");
            let actual_vdf = if file_low == "user.vdf" {
                "litstock.vdf"
            } else {
                file_low.as_str()
            };
            if let Ok(vdf_bytes) = vfs.read_bytes(actual_vdf)
                && let Ok(vdf) = parse_vdf(&decode_i82_text(&vdf_bytes))
            {
                let cdf_name = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    vdf.chassis.clone()
                } else {
                    format!("{}.cdf", vdf.chassis)
                };
                if let Ok(cdf_bytes) = vfs.read_bytes(&cdf_name)
                    && let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes))
                    && let Ok(ent) = spawn_vehicle(
                        commands,
                        Some(root),
                        tf,
                        &vdf,
                        &cdf,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                    )
                {
                    if is_bunker {
                        commands.entity(ent).insert(BunkerVisual {
                            prop_id: placement_idx as u32,
                            vdf_file: actual_vdf.to_string(),
                            cdf_file: cdf_name.to_ascii_lowercase(),
                            initial_transform: tf,
                            rendered_destroyed: false,
                        });
                    }
                    summary.vehicles_spawned += 1;
                    obj_positions.push(tf.translation);
                }
            }
        }
    }

    if textures.neon_lights {
        summary.lights_spawned += night_lights.spawn(commands, root);
    }
    static_prop_cache.flush_world_batches(
        commands,
        root,
        meshes,
        textures.hardware_raytracing,
        prop_vis_max,
    );

    let mut hero_focus: Option<(Vec3, Vec3)> = None;
    if let Some(user) = &msa.user {
        let tf = placement_to_transform(user);
        if cfg.spawn_static_vehicles {
            let actual_vdf = if user.file.eq_ignore_ascii_case("user.vdf") {
                "litstock.vdf"
            } else {
                user.file.as_str()
            };
            if let Ok(vdf_bytes) = vfs.read_bytes(actual_vdf)
                && let Ok(vdf) = parse_vdf(&decode_i82_text(&vdf_bytes))
            {
                let cdf_name = if vdf.chassis.to_ascii_lowercase().ends_with(".cdf") {
                    vdf.chassis.clone()
                } else {
                    format!("{}.cdf", vdf.chassis)
                };
                if let Ok(cdf_bytes) = vfs.read_bytes(&cdf_name)
                    && let Ok(cdf) = parse_cdf(&decode_i82_text(&cdf_bytes))
                    && spawn_vehicle(
                        commands,
                        Some(root),
                        tf,
                        &vdf,
                        &cdf,
                        vfs,
                        &mut textures,
                        meshes,
                        materials,
                        images,
                    )
                    .is_ok()
                {
                    summary.vehicles_spawned += 1;
                }
            }
        }
        let fwd = (tf.rotation * Vec3::Z).normalize_or(Vec3::Z);
        hero_focus = Some((tf.translation, fwd));
    }

    let wet = mrm.wet_strips(msa.water.level);
    if !wet.is_empty() {
        let motion = AnimatedWater {
            base_y: msa.water.level,
            anim_rate: msa.water.anim_rate,
            tidal_rate: msa.water.tidal_rate,
            enhanced: cfg.enhanced_lighting,
        };
        // Retail DLL 0x100e5d11..0x100e5d20 (string 0x10270228): water tiles use `hg44sa1.bmp`
        // when the .msa does not specify an explicit water texture (never the vehicle env map).
        let water_tex_name = msa
            .water
            .texture
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("hg44sa1.bmp");
        let water_role = if textures.world_filtering() {
            TextureRole::Water
        } else {
            TextureRole::Terrain
        };
        let water_tex = textures
            .load(water_tex_name, water_role, vfs, images)
            .map(|(h, _)| h);
        let water_normal = textures.load_normal_map(water_tex_name, water_role, 1.15, vfs, images);
        let alpha = f32::from(msa.water.alpha) / 255.0;
        let base_color = if cfg.enhanced_lighting {
            let [fr, fg, fb, _] = msa.world.fog.color_rgba;
            let sky_tint = Vec3::new(
                f32::from(fr) / 255.0,
                f32::from(fg) / 255.0,
                f32::from(fb) / 255.0,
            );
            let base_water = Vec3::new(0.28, 0.46, 0.56).lerp(sky_tint, 0.24);
            Color::srgba(base_water.x, base_water.y, base_water.z, alpha)
        } else {
            // Retail R1 (`0x100e4540`): untinted water surface vertex color `0x7f7f7f7f`.
            Color::srgba(1.0, 1.0, 1.0, alpha)
        };
        let mut water_std = StandardMaterial {
            base_color,
            base_color_texture: water_tex,
            normal_map_texture: water_normal,
            uv_transform: bevy::math::Affine2::from_scale(Vec2::splat(motion.repeats())),
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        };
        crate::apply_water_reflection_material(
            &mut water_std,
            cfg.enhanced_lighting,
            cfg.water_reflections,
        );
        let water_mat = materials.add(water_std);
        let mut water_mesh = water_surface_mesh(&wet);
        let vcount = water_mesh.count_vertices();
        // Plane3d maps V to +Z, while +Y cross +X is -Z.
        let handedness = if cfg.enhanced_lighting { -1.0 } else { 1.0 };
        water_mesh.insert_attribute(
            Mesh::ATTRIBUTE_TANGENT,
            vec![[1.0f32, 0.0, 0.0, handedness]; vcount],
        );
        let mut water = commands.spawn((
            motion,
            WaterBlocks(mrm.blocks_below(msa.water.level)),
            Mesh3d(meshes.add(water_mesh)),
            MeshMaterial3d(water_mat),
            Transform::from_xyz(0.0, motion.base_y, 0.0),
            ChildOf(root),
        ));
        if cfg.enhanced_lighting {
            water.insert(bevy::light::NotShadowCaster);
        }
    }

    let centroid = if !obj_positions.is_empty() {
        obj_positions.iter().copied().sum::<Vec3>() / obj_positions.len() as f32
    } else if !ctf_positions.is_empty() {
        ctf_positions.iter().copied().sum::<Vec3>() / ctf_positions.len() as f32
    } else {
        let h = mrm.sample_height(2048.0, 2048.0).unwrap_or(10.0);
        Vec3::new(2048.0, h, 2048.0)
    };

    let (cam_pos, cam_target) = if let Some((hero_pos, _)) = hero_focus {
        let to_center = Vec3::new(centroid.x - hero_pos.x, 0.0, centroid.z - hero_pos.z);
        let view_dir = if to_center.length_squared() > 4.0 {
            to_center.normalize()
        } else {
            Vec3::new(0.7, 0.0, 0.7).normalize()
        };
        let target = hero_pos.lerp(centroid, 0.35) + Vec3::new(0.0, 4.0, 0.0);
        let pos = hero_pos - view_dir * 34.0 + Vec3::new(0.0, 20.0, 0.0);
        let min_y = mrm.sample_height(pos.x, pos.z).unwrap_or(pos.y) + 6.0;
        (Vec3::new(pos.x, pos.y.max(min_y), pos.z), target)
    } else {
        let pos = centroid + Vec3::new(45.0, 32.0, 45.0);
        let min_y = mrm.sample_height(pos.x, pos.z).unwrap_or(pos.y) + 12.0;
        (
            Vec3::new(pos.x, pos.y.max(min_y), pos.z),
            centroid + Vec3::Y * 4.0,
        )
    };

    summary.default_camera_pos = cam_pos.to_array();
    summary.default_camera_target = cam_target.to_array();
    summary.missing_assets = textures.missing;

    Ok((root, summary, fog))
}

#[cfg(test)]
mod tests {
    use super::*;
    use i82_vfs::LocalDirProvider;
    use std::path::Path;

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn retail_rt_bake_and_headless_spawn_are_deterministic() {
        use bevy::mesh::VertexAttributeValues;
        use std::time::Instant;

        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cfg = I82RenderConfig {
            raytraced_bake: true,
            ..default()
        };

        // Collect only direct terrain children. Their immutable color stream
        // includes every split UV island, in deterministic chunk order.
        let colors = |world: &mut World, root: Entity, meshes: &Assets<Mesh>| {
            let mut out = Vec::new();
            let mut ground = world.query_filtered::<(&Mesh3d, &ChildOf), (
                Without<crate::SkyFollowCamera>,
                Without<crate::StreetLampGlow>,
            )>();
            for (handle, parent) in ground.iter(world) {
                if parent.parent() == root
                    && let Some(VertexAttributeValues::Float32x4(rgb)) = meshes
                        .get(&handle.0)
                        .unwrap()
                        .attribute(Mesh::ATTRIBUTE_COLOR)
                {
                    out.extend_from_slice(rgb);
                }
            }
            out
        };
        for level in ["m10", "m05"] {
            let msa = parse_msa(&decode_i82_text(
                &vfs.read_bytes(&format!("{level}.msa")).unwrap(),
            ))
            .unwrap();
            let terrain = MrmTerrain::parse(&vfs.read_bytes(&msa.terrain_file).unwrap()).unwrap();
            let (reference, elapsed) = {
                let mut world = World::new();
                let root = world.spawn_empty().id();
                let mut meshes = Assets::default();
                let start = Instant::now();
                let props =
                    collect_static_props(&msa, &vfs, &mut HashMap::new(), &mut HashMap::new());
                assert!(!props.is_empty());
                if level == "m05" {
                    assert!(props.iter().any(|p| p.emission.max_element() > 0.0));
                }
                let ground = ground_albedo(&msa, Some(&terrain), &vfs);
                let baker = ArenaRtBaker::new(&msa, &terrain, props, ground);
                let stats = spawn_terrain_with_baker(
                    &mut world.commands(),
                    root,
                    &msa,
                    &terrain,
                    &vfs,
                    &mut TextureCache::from_config(&cfg),
                    &mut meshes,
                    &mut Assets::default(),
                    &mut Assets::default(),
                    &cfg,
                    Some(&baker),
                )
                .unwrap();
                world.flush();
                let elapsed = start.elapsed();
                assert_eq!(stats.triangle_count, 524_288);
                (colors(&mut world, root, &meshes), elapsed)
            };
            let mut world = World::new();
            let mut images = Assets::default();
            let mut meshes = Assets::default();
            let mut materials = Assets::default();
            let start = Instant::now();
            let (root, summary, fog) = spawn_arena(
                &mut world.commands(),
                level,
                &vfs,
                &mut meshes,
                &mut materials,
                &mut images,
                &cfg,
            )
            .unwrap();
            world.flush();
            let full = start.elapsed();
            eprintln!(
                "{level} RT + terrain + roads {elapsed:?}, full headless spawn including RT {full:?}"
            );
            assert_eq!(summary.terrain_triangles, 524_288);
            assert_eq!(summary.road_meshes, msa.roads.len());
            assert!(summary.static_objects_spawned > 0);
            let env = &world.resource::<crate::ArenaSkyEnvironmentMap>().env_map;
            assert!(images.contains(&env.specular_map) && images.contains(&env.diffuse_map));
            assert_eq!(
                world
                    .resource::<crate::sky::UndergroundLightingConfig>()
                    .surface_fog_color,
                fog.color.with_alpha(1.0)
            );
            let original = build_distance_fog(&msa, &I82RenderConfig::default());
            assert_ne!(original.color.to_linear(), fog.color.to_linear());
            let actual = colors(&mut world, root, &meshes);
            assert_eq!(actual.len(), 589_824);
            assert!(
                actual == reference,
                "{level}: RT colors changed between bakes"
            );
            assert!(
                actual
                    .iter()
                    .all(|c| c.iter().all(|v| v.is_finite() && *v > 0.0))
            );
            assert!(actual.iter().any(|c| c[0] < 0.65));

            let (_, classic, fog) = spawn_arena(
                &mut world.commands(),
                level,
                &vfs,
                &mut meshes,
                &mut materials,
                &mut images,
                &I82RenderConfig::default(),
            )
            .unwrap();
            world.flush();
            assert_eq!(classic.terrain_triangles, 131_072);
            assert_eq!(fog.color, original.color);
            assert!(!world.contains_resource::<crate::ArenaSkyEnvironmentMap>());
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn enhanced_lighting_alone_matches_horizon_and_preserves_black_tunnels() {
        use crate::sky::UndergroundLightingConfig;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cfg = I82RenderConfig {
            enhanced_lighting: true,
            ..default()
        };
        for level in ["m01", "m09"] {
            let mut world = World::new();
            let mut images = Assets::default();
            let msa = parse_msa(&decode_i82_text(
                &vfs.read_bytes(&format!("{level}.msa")).unwrap(),
            ))
            .unwrap();
            let original = UndergroundLightingConfig::from_msa(&msa);
            let (_, summary, fog) = spawn_arena(
                &mut world.commands(),
                level,
                &vfs,
                &mut Assets::default(),
                &mut Assets::default(),
                &mut images,
                &cfg,
            )
            .unwrap();
            world.flush();
            assert_eq!(summary.terrain_triangles, 131_072);
            assert!(world.contains_resource::<crate::ArenaSkyEnvironmentMap>());
            let lighting = world.resource::<UndergroundLightingConfig>();
            assert!(lighting.enabled);
            assert_eq!(
                lighting.underground_fog_color,
                original.underground_fog_color
            );
            assert_eq!(
                lighting.underground_fog_color.to_linear(),
                Color::BLACK.to_linear()
            );
            // Both levels ask for half the fog above ground and none below.
            assert_eq!(lighting.fog_strength, (0.5, 0.0));
            assert_eq!(fog.color.alpha(), 0.5);
            let color = fog.color.with_alpha(1.0);
            assert_eq!(lighting.surface_fog_color, color);
            assert_eq!(original.surface_fog_color == color, level == "m09");
        }
    }

    #[test]
    fn water_keeps_retail_level_and_scales_enhanced_drift_by_map_rate() {
        let mut water = AnimatedWater {
            base_y: 0.5,
            anim_rate: 2.0,
            tidal_rate: 0.0,
            enhanced: false,
        };
        assert_eq!(water.sample(13.5), (0.5, Vec2::ZERO));
        water.enhanced = true;
        for rate in [0.2, 0.3, 2.0] {
            water.anim_rate = rate;
            let (y, uv) = water.sample(4.0);
            assert_eq!(y, 0.5);
            assert!((uv.x - 4.0 * rate * 96.0 / 4096.0).abs() < 1e-6);
            assert!(
                (water.sample(1000.0).1.x - (1000.0 * rate * 96.0 / 4096.0).fract()).abs() < 1e-5
            );
        }
        water.anim_rate = 0.0;
        water.tidal_rate = std::f32::consts::FRAC_PI_2;
        let (y, uv) = water.sample(1.0);
        assert!((y - 0.56).abs() < 1e-6);
        assert_eq!(uv, Vec2::ZERO);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn mortar_rigs_attach_to_their_slots_and_reload_once() {
        use crate::model::{sample_sbx_clip_clamped, spawn_vehicle_with_opts};
        use crate::{SbxAnimatedNode, VehicleMortar};

        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let vdf = parse_vdf(&decode_i82_text(&vfs.read_bytes("t03card2.vdf").unwrap())).unwrap();
        let cdf = parse_cdf(&decode_i82_text(&vfs.read_bytes("cpreliab.cdf").unwrap())).unwrap();
        let body = SbxModel::parse(&vfs.read_bytes("cpreliab.sbx").unwrap()).unwrap();
        let mut world = World::new();
        let car = spawn_vehicle_with_opts(
            &mut world.commands(),
            None,
            Transform::IDENTITY,
            &vdf,
            &cdf,
            ModelLod::Lod1,
            None,
            &[
                ("Front2".into(), "Mortar".into()),
                ("Top".into(), "Mortar".into()),
            ],
            &vfs,
            &mut TextureCache::new(),
            &mut Assets::default(),
            &mut Assets::default(),
            &mut Assets::default(),
        )
        .unwrap();
        world.flush();
        let mut seen = [false; 2];
        let mut mounts = world.query::<(Entity, &VehicleMortar, &ChildOf, &Transform)>();
        let mut mesh_parents = world.query_filtered::<&ChildOf, With<Mesh3d>>();
        for (root, mount, parent, tf) in mounts.iter(&world) {
            assert_eq!(parent.parent(), car);
            let (hardpoint, keys) = [("CPR_GNF2", 35), ("CPR_GNT1", 70)][mount.slot_index];
            let expected = body.world_transform(body.find_node(hardpoint).unwrap());
            assert!(tf.translation.distance(expected.w_axis.truncate()) < 1e-5);
            // The v9 file contains both tubes. Inspect the rendered branch.
            let tube = mesh_parents
                .iter(&world)
                .filter_map(|p| world.get::<SbxAnimatedNode>(p.parent()))
                .find(|node| node.rig_root == root && node.clips[0].positions.len() == keys)
                .unwrap();
            let pose = |t| sample_sbx_clip_clamped(&tube.clips[0], t, tube.base_transform);
            assert!(pose(0.5).translation.z < pose(1.0).translation.z - 0.2);
            assert_eq!(pose(1.5).translation, pose(1.0).translation);
            seen[mount.slot_index] = true;
        }
        assert_eq!(seen, [true, true]);
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave341_a_lost_missile_launcher_turns_on_its_stand() {
        use crate::GunPart;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        for name in ["gmaim9.sbx", "gmdrrdr.sbx"] {
            let model = SbxModel::parse(&vfs.read_bytes(name).unwrap()).unwrap();
            let lod = ModelLod::WeaponTurret;
            let turns = |joint: &str| {
                let i = model.nodes.iter().position(|n| n.name == joint).unwrap();
                GunPart::new(&model, i, lod, Entity::PLACEHOLDER).is_some_and(|part| {
                    let pose = |yaw| part.pose(f32::INFINITY, Quat::from_rotation_y(yaw));
                    pose(0.0).rotation != pose(1.0).rotation
                })
            };
            assert!(
                turns("GSRP11GN1") && turns("GSRP11MS") && !turns("GSRP11BS"),
                "{name}"
            );
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn a_cannon_kicks_back_and_its_turret_turns_on_a_fixed_stand() {
        use crate::GunPart;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let model = SbxModel::parse(&vfs.read_bytes("gccannon.sbx").unwrap()).unwrap();
        let (ahead, aside) = (Quat::IDENTITY, Quat::from_rotation_y(1.2));
        let (mut kicks, mut stands, mut turns) = (0, 0, 0);
        for lod in [ModelLod::WeaponInternal, ModelLod::WeaponTurret] {
            for i in 0..model.nodes.len() {
                if !crate::model::should_render_node(&model, i, lod) {
                    continue;
                }
                let at = model.world_transform(i).w_axis.truncate();
                let Some(part) = GunPart::new(&model, i, lod, Entity::PLACEHOLDER) else {
                    stands += usize::from(lod == ModelLod::WeaponTurret);
                    continue;
                };
                let rest = part.pose(f32::INFINITY, ahead);
                assert!(rest.translation.distance(at) < 0.02, "{rest:?} {at}");
                let shot = part.pose(0.133, ahead);
                kicks += usize::from(shot.translation.z < at.z - 0.25);
                turns += usize::from(part.pose(f32::INFINITY, aside).rotation != rest.rotation);
            }
        }
        assert!(
            kicks >= 2 && stands >= 1 && turns >= 1,
            "{kicks} {stands} {turns}"
        );
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn spawn_arena_m10_and_m01_headless() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cfg = I82RenderConfig::default();

        for level in ["m10", "m01"] {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());

            let mut summary_out = None;
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        let mut commands = world.commands();
                        let (_, summary, _) = spawn_arena(
                            &mut commands,
                            level,
                            &vfs,
                            &mut meshes,
                            &mut materials,
                            &mut images,
                            &cfg,
                        )
                        .expect("spawn_arena should succeed");
                        summary_out = Some(summary);
                    });
                });
            });
            world.flush();
            let sum = summary_out.unwrap();
            assert!(sum.terrain_chunks > 0);
            assert!(sum.terrain_triangles > 10_000);
            assert!(sum.static_objects_spawned > 0);
            assert!(sum.ctf_bases >= 2);
            let ambient_nodes = world
                .query::<(&crate::SbxAnimatedNode, &crate::AmbientPropAnimNode)>()
                .iter(&world)
                .count();
            assert!(
                ambient_nodes > 0,
                "{level}: expected node-animated arena props to carry AmbientPropAnimNode"
            );
            let uv_anims = world.query::<&crate::SbxUvAnim>().iter(&world).count();
            assert!(
                uv_anims > 0,
                "{level}: expected UV-animated arena submeshes to carry SbxUvAnim"
            );
            let ug_cfg = world
                .get_resource::<crate::sky::UndergroundLightingConfig>()
                .expect("spawn_arena should insert UndergroundLightingConfig resource")
                .clone();
            if level == "m01" {
                let water_planes = world.query::<&AnimatedWater>().iter(&world).count();
                // Its lowest ground is above the water level, so the original draws none.
                assert_eq!(water_planes, 0, "m01 has no wet ground");
                assert!(ug_cfg.enabled, "m01 should enable underground lighting");
                assert!((ug_cfg.ceiling_y - 120.0).abs() < 0.01);
            } else {
                assert_eq!(world.query::<&AnimatedWater>().iter(&world).count(), 0);
                assert!(
                    !ug_cfg.enabled,
                    "{level} should not enable underground lighting"
                );
            }
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn spawn_arena_m05_tags_traffic_lights_and_m02_tints_four_ctf_bases() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cfg = I82RenderConfig::default();

        // m05 Vegas: 29 TrafficLightVisual entities split across N/S (0.0) and E/W (18.0)
        {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());

            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        let mut commands = world.commands();
                        spawn_arena(
                            &mut commands,
                            "m05",
                            &vfs,
                            &mut meshes,
                            &mut materials,
                            &mut images,
                            &cfg,
                        )
                        .expect("spawn_arena m05 should succeed");
                    });
                });
            });
            world.flush();

            let lights: Vec<f32> = world
                .query::<&TrafficLightVisual>()
                .iter(&world)
                .map(|t| t.phase_offset)
                .collect();
            assert_eq!(
                lights.len(),
                29,
                "m05.msa has 29 aastplt1.stf traffic lights"
            );
            assert!(lights.iter().any(|&p| (p - 0.0).abs() < 1e-4));
            assert!(lights.iter().any(|&p| (p - 18.0).abs() < 1e-4));

            let lenses: Vec<TrafficLightLens> = world
                .query::<&TrafficLightLens>()
                .iter(&world)
                .copied()
                .collect();
            assert_eq!(
                lenses.len(),
                29 * 6,
                "m05.msa should spawn 29 * 6 = 174 TrafficLightLens flare entities"
            );
            assert_eq!(lenses.iter().filter(|l| l.signal_state == 0).count(), 58);
            assert_eq!(lenses.iter().filter(|l| l.signal_state == 1).count(), 58);
            assert_eq!(lenses.iter().filter(|l| l.signal_state == 2).count(), 58);
            assert!(lenses.iter().any(|l| (l.phase_offset - 0.0).abs() < 1e-4));
            assert!(lenses.iter().any(|l| (l.phase_offset - 18.0).abs() < 1e-4));
        }

        // m02 4-Team CTF: 4 bases including distinct Gold and Grey tinted trout materials
        {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());

            let mut summary_out = None;
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        let mut commands = world.commands();
                        let (_, summary, _) = spawn_arena(
                            &mut commands,
                            "m02",
                            &vfs,
                            &mut meshes,
                            &mut materials,
                            &mut images,
                            &cfg,
                        )
                        .expect("spawn_arena m02 should succeed");
                        summary_out = Some(summary);
                    });
                });
            });
            world.flush();
            assert_eq!(summary_out.unwrap().ctf_bases, 4);

            for (team, rgb) in [(3, [1.0, 0.85, 0.18]), (4, [0.75, 0.78, 0.82])] {
                let fish = trout_model(team, &vfs).expect("a fish for every team");
                assert!(fish.materials.iter().all(|m| m.diffuse == rgb));
            }
        }

        // Wave 62: t14 Trench Run must spawn all 41 visible BunkerVisual emplacements even when
        // spawn_static_vehicles is false (playable client mode).
        {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());
            let playable_cfg = I82RenderConfig {
                spawn_static_vehicles: false,
                ..Default::default()
            };
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        let mut commands = world.commands();
                        spawn_arena(
                            &mut commands,
                            "t14",
                            &vfs,
                            &mut meshes,
                            &mut materials,
                            &mut images,
                            &playable_cfg,
                        )
                        .expect("spawn_arena t14 should succeed");
                    });
                });
            });
            world.flush();
            let bunker_count = world.query::<&BunkerVisual>().iter(&world).count();
            assert_eq!(
                bunker_count, 42,
                "t14.msa must spawn all 42 visible BunkerVisual emplacements in playable mode"
            );
        }

        // Wave 65B: t04.msa NPC pedestrians like Skye (`skye.stf`) animate on standing idle clip
        // 15 rather than clip 0 walk/run, while `msa.user` (`taurus.stf`) is not duplicated as a
        // static mesh in playable mode.
        {
            let mut world = World::new();
            world.insert_resource(Assets::<Mesh>::default());
            world.insert_resource(Assets::<StandardMaterial>::default());
            world.insert_resource(Assets::<Image>::default());
            let test_cfg = I82RenderConfig {
                spawn_static_vehicles: false,
                ..Default::default()
            };
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                        let mut commands = world.commands();
                        spawn_arena(
                            &mut commands,
                            "t04",
                            &vfs,
                            &mut meshes,
                            &mut materials,
                            &mut images,
                            &test_cfg,
                        )
                        .expect("spawn_arena t04 should succeed");
                    });
                });
            });
            world.flush();
            let npc_idle_nodes = world
                .query::<&crate::AmbientPropAnimNode>()
                .iter(&world)
                .filter(|n| n.clip_index == 15)
                .count();
            assert!(
                npc_idle_nodes > 0,
                "t04.msa Skye NPC must animate on pedestrian idle clip 15 rather than clip 0 walk"
            );
            let has_skye_actor = world
                .query::<&crate::MissionActorVisual>()
                .iter(&world)
                .any(|a| a.name.eq_ignore_ascii_case("skye"));
            assert!(
                has_skye_actor,
                "Wave 72B: named t04.msa prop Skye must carry MissionActorVisual"
            );
        }
    }

    fn spawn_test_arena(
        level: &str,
        vfs: &LocalDirProvider,
        cfg: &I82RenderConfig,
    ) -> (World, DistanceFog) {
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        world.insert_resource(Assets::<Image>::default());
        let fog = world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut materials: Mut<Assets<StandardMaterial>>| {
                world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                    let mut commands = world.commands();
                    spawn_arena(
                        &mut commands,
                        level,
                        vfs,
                        &mut meshes,
                        &mut materials,
                        &mut images,
                        cfg,
                    )
                    .expect("spawn arena")
                    .2
                })
            })
        });
        world.flush();
        (world, fog)
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn photoreal_layers_stay_out_of_classic_and_reach_retail_arenas() {
        use bevy::pbr::FogFalloff;
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let photoreal = I82RenderConfig {
            realism: crate::RealismOptions::photoreal(),
            ..default()
        };
        for level in ["m10", "m05", "m01"] {
            let (mut world, fog) = spawn_test_arena(level, &vfs, &I82RenderConfig::default());
            // Lamp glows are over-bright on purpose, to match retail's blend on screen colors.
            let lamps: Vec<_> = world
                .query_filtered::<&MeshMaterial3d<StandardMaterial>, Or<(
                    With<crate::VehicleLamp>,
                    With<crate::StreetLampGlow>,
                )>>()
                .iter(&world)
                .map(|m| m.0.id())
                .collect();
            assert!(!world.contains_resource::<AerialHaze>());
            assert!(matches!(fog.falloff, FogFalloff::Linear { .. }));
            for (id, m) in world.resource::<Assets<StandardMaterial>>().iter() {
                assert!(m.depth_map.is_none() && m.occlusion_texture.is_none());
                assert!(!m.flip_normal_map_y && m.clearcoat == 0.0);
                // Only the ridgelines, which come before everything.
                assert!(m.depth_bias == 0.0 || m.depth_bias <= -60_000.0);
                assert!(
                    lamps.contains(&id) || m.base_color.to_linear().red <= 1.0,
                    "Classic colors stay in SDR"
                );
            }

            let (mut world, _) = spawn_test_arena(level, &vfs, &photoreal);
            assert!(world.contains_resource::<AerialHaze>());
            let mut relief = 0;
            let mut q = world.query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>();
            for (mesh, mat) in q.iter(&world) {
                let mat = world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&mat.0)
                    .unwrap();
                if mat.depth_map.is_none() {
                    assert!(!mat.flip_normal_map_y);
                    continue;
                }
                relief += 1;
                // Parallax needs tangents and never touches cutouts or unlit art.
                let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
                assert!(mesh.contains_attribute(Mesh::ATTRIBUTE_TANGENT));
                assert!(mat.flip_normal_map_y && !mat.unlit);
                assert_eq!(mat.alpha_mode, AlphaMode::Opaque);
                assert!((0.001..=0.02).contains(&mat.parallax_depth_scale));
            }
            assert!(relief > 20, "{level}: only {relief} relief meshes");
        }
    }

    #[test]
    #[cfg_attr(no_game_data, ignore = "needs the game files")]
    fn wave221_vegas_static_prop_cache_deduplicates_meshes_materials_and_lightmaps() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.game-data/i82");
        if !dir.is_dir() {
            return;
        }
        let vfs = LocalDirProvider::open(&dir).unwrap();
        let cfg = I82RenderConfig {
            spawn_static_vehicles: false,
            ..default()
        };
        let (mut world, _) = spawn_test_arena("t01.msa", &vfs, &cfg);
        let mesh_assets = world.resource::<Assets<Mesh>>().len();
        let mat_assets = world.resource::<Assets<StandardMaterial>>().len();
        let img_assets = world.resource::<Assets<Image>>().len();
        let submesh_entities = world.query::<&Mesh3d>().iter(&world).count();
        eprintln!(
            "t01.msa: entities={submesh_entities} -> unique meshes={mesh_assets}, mats={mat_assets}, images={img_assets}"
        );
        // Wave 221-222: prototype sharing + adaptive 256m spatial-chunk batching slashes t01
        // from 3,761 unshared Mesh3d draw calls / GPU meshes down to <1,500 draw calls and
        // <800 unique GPU meshes with <450 shared StandardMaterials.
        assert!(
            submesh_entities < 1500,
            "expected adaptive 256m spatial-chunk batching on t01 to stay <1500 draw calls, got {submesh_entities}"
        );
        assert!(
            mesh_assets < 850,
            "expected adaptive singleton-sharing + batching on t01 to keep unique meshes <850, got {mesh_assets}"
        );
        assert!(
            mat_assets < 450,
            "expected shared StandardMaterials on t01 to stay compact (<450), got {mat_assets}"
        );
    }
}
