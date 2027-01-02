//! Detailed display models (desktop). `i82-remaster` builds them from the original files; this
//! module caches them on disk and on the graphics card and hands them to the spawn code.
//!
//! Only entities with a mesh are ever made here. The simulation never sees these models.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Once};
use std::time::Instant;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::camera::visibility::VisibilityRange;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use i82_formats::image_fmt::decode_texture_by_ext;
use i82_formats::sbx::{SbxMaterial, SbxModel};
use i82_remaster::building::{self, Surface};
use i82_remaster::cache::{self, CacheOutcome};
use i82_remaster::paint::Rgba;
use i82_remaster::{GENERATOR_VERSION, Kind, Model, Part, RemasterError, Texture, car, ped, wheel};
use i82_vfs::VfsProvider;

use crate::model::{
    ModelLod, resolve_sbx_bytes, safe_transform_from_mat4, should_render_node,
    vegas_facade_lightmap,
};
use crate::night::NeonArtCache;
use crate::texture::{TextureCache, TextureRole, build_mipmapped_rgba8_image};
use crate::{VehicleBodyPanel, VehiclePaintMesh, VehicleWheelRimMesh};

/// Detailed models are drawn up to this far away; the original takes over beyond it.
pub const CAR_RANGE: f32 = 48.0;

#[derive(Debug, Clone)]
pub struct Piece {
    pub node: Option<u32>,
    pub kind: Kind,
    pub material: u16,
    pub mesh: Handle<Mesh>,
}

#[derive(Debug, Clone, Default)]
pub struct Loaded {
    pub pieces: Vec<Piece>,
    /// Color, normal, occlusion/roughness/metal.
    pub maps: Option<[Handle<Image>; 3]>,
    /// Color map at the size of the shipped art.
    pub sheet: Option<Arc<Vec<u8>>>,
}

#[derive(Default)]
struct Store {
    /// `None` marks a model that failed and keeps its original look.
    ready: HashMap<String, (Option<Arc<Loaded>>, u64)>,
    clock: u64,
    stats: Stats,
    /// Made by [`preload`], waiting for the level to ask for them.
    fresh: HashMap<String, Option<Model>>,
    preloading: bool,
    /// Wall textures already logged as keeping their painted windows.
    flat: std::collections::HashSet<String>,
}

/// What [`preload`] has done so far, for the loading screen.
#[derive(Debug, Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    /// How many were not in the disk cache.
    pub built: AtomicUsize,
    pub cancel: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub built: usize,
    pub from_disk: usize,
    pub failed: Vec<String>,
    pub seconds: f32,
}

static STORE: LazyLock<Mutex<Store>> = LazyLock::new(Mutex::default);

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn stats() -> Stats {
    store().stats.clone()
}

/// Everything a generator reads from a model, so a changed mod file gets a new cache entry.
fn fingerprint(model: &SbxModel) -> String {
    let mut bytes = Vec::new();
    for node in &model.nodes {
        bytes.extend(node.name.as_bytes());
        for v in node.local_transform.iter().flatten() {
            bytes.extend(v.to_le_bytes());
        }
        let Some(mesh) = &node.mesh else { continue };
        for v in mesh
            .vertices
            .iter()
            .flatten()
            .chain(mesh.uvs.iter().flatten())
        {
            bytes.extend(v.to_le_bytes());
        }
        for f in &mesh.faces {
            bytes.extend(f.material_index.to_le_bytes());
            bytes.extend(f.vertex_indices.iter().flat_map(|i| i.to_le_bytes()));
            bytes.extend(f.uv_indices.iter().flat_map(|i| i.to_le_bytes()));
        }
    }
    for m in &model.materials {
        bytes.extend(m.texture_name.as_deref().unwrap_or("-").as_bytes());
        bytes.extend(m.flags.to_le_bytes());
    }
    i82_vfs::sha256_hex(&bytes)
}

fn read_art(name: &str, vfs: &dyn VfsProvider) -> Result<(Rgba, String), RemasterError> {
    let key = name.trim().replace('\\', "/").to_ascii_lowercase();
    let bytes = vfs
        .read_bytes(&key)
        .or_else(|_| vfs.read_bytes(&format!("paint/{key}")))
        .map_err(|_| RemasterError::Missing(key.clone()))?;
    let art = decode_texture_by_ext(&key, &bytes)?;
    Ok((
        Rgba::new(art.width, art.height, &art.rgba8),
        i82_vfs::sha256_hex(&bytes),
    ))
}

/// The disk cache stays below this size. A level needs about 100 MB.
const CACHE_LIMIT: u64 = 1500 << 20;

fn prune_cache() {
    let Some(dir) = cache::default_dir() else {
        return;
    };
    match cache::prune(&dir, &format!("-v{GENERATOR_VERSION}-"), CACHE_LIMIT) {
        Ok(gone) if gone.bytes > 0 => info!(
            "Detailed model cache: removed {} files of older versions and {} unused ones \
             over the {} MB limit, {} MB in total",
            gone.outdated,
            gone.over_limit,
            CACHE_LIMIT >> 20,
            gone.bytes >> 20
        ),
        Ok(_) => {}
        Err(why) => warn!("Detailed model cache could not be cleaned: {why}"),
    }
}

/// Loads one generated model from the disk cache or builds it, and logs what happened.
pub(crate) fn load_or_build(
    label: &str,
    sources: &str,
    build: impl FnOnce() -> Result<Model, RemasterError>,
) -> Option<Model> {
    static CLEAN: Once = Once::new();
    CLEAN.call_once(prune_cache);
    let start = Instant::now();
    let hash = i82_vfs::sha256_hex(format!("v{GENERATOR_VERSION}|{sources}").as_bytes());
    let safe: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let key = format!("{safe}-v{GENERATOR_VERSION}-{}", &hash[..20]);
    if let Some(made) = store().fresh.remove(&key) {
        return made;
    }
    let result = match cache::default_dir() {
        Some(dir) => cache::load_or_build(&dir, &key, build),
        None => build().and_then(|m| {
            m.validate()?;
            Ok((m, CacheOutcome::NotStored("no cache folder".into())))
        }),
    };
    let seconds = start.elapsed().as_secs_f32();
    let mut store = store();
    store.stats.seconds += seconds;
    let made = match result {
        Ok((model, outcome)) => {
            match outcome {
                CacheOutcome::Hit => store.stats.from_disk += 1,
                CacheOutcome::Built => store.stats.built += 1,
                CacheOutcome::NotStored(why) => {
                    store.stats.built += 1;
                    warn!("Detailed model {label} is not cached: {why}");
                }
            }
            debug!(
                "Detailed model {label}: {} triangles, {seconds:.2} s",
                model.triangle_count()
            );
            Some(model)
        }
        Err(why) => {
            warn!("Detailed model {label} keeps its original look: {why}");
            store.stats.failed.push(format!("{label}: {why}"));
            None
        }
    };
    if store.preloading {
        store.fresh.insert(key, made);
        return None;
    }
    made
}

/// Keeps uploaded models across respawns and level changes. Unused ones make room for new ones.
fn cached(
    key: String,
    images: &Assets<Image>,
    meshes: &Assets<Mesh>,
) -> Result<Option<Arc<Loaded>>, String> {
    let mut store = store();
    store.clock += 1;
    let now = store.clock;
    if let Some((found, used)) = store.ready.get_mut(&key) {
        let alive = found.as_ref().is_none_or(|l| {
            l.pieces.iter().all(|p| meshes.contains(&p.mesh))
                && l.maps.iter().flatten().all(|h| images.contains(h))
        });
        if alive {
            *used = now;
            return Ok(found.clone());
        }
    }
    Err(key)
}

fn remember(key: String, loaded: Option<Arc<Loaded>>) -> Option<Arc<Loaded>> {
    const KEEP: usize = 48;
    let mut store = store();
    let now = store.clock;
    store.ready.insert(key, (loaded.clone(), now));
    while store.ready.len() > KEEP {
        let Some(oldest) = store
            .ready
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        store.ready.remove(&oldest);
    }
    loaded
}

/// Tangents follow the texture directions, averaged per vertex.
pub fn tangents(part: &Part) -> Vec<[f32; 4]> {
    let mut sum = vec![(Vec3::ZERO, Vec3::ZERO); part.positions.len()];
    for t in part.indices.as_chunks::<3>().0 {
        let p = t.map(|i| Vec3::from_array(part.positions[i as usize]));
        let uv = t.map(|i| Vec2::from_array(part.uvs[i as usize]));
        let (e1, e2) = (p[1] - p[0], p[2] - p[0]);
        let (d1, d2) = (uv[1] - uv[0], uv[2] - uv[0]);
        let det = d1.perp_dot(d2);
        if det.abs() < 1e-12 {
            continue;
        }
        let area = e1.cross(e2).length();
        let tan = ((e1 * d2.y - e2 * d1.y) / det).normalize_or_zero() * area;
        let bit = ((e2 * d1.x - e1 * d2.x) / det).normalize_or_zero() * area;
        for i in t {
            sum[*i as usize].0 += tan;
            sum[*i as usize].1 += bit;
        }
    }
    sum.iter()
        .zip(&part.normals)
        .map(|((tan, bit), n)| {
            let n = Vec3::from_array(*n);
            let t = (*tan - n * n.dot(*tan)).normalize_or(n.any_orthonormal_vector());
            let w = if n.cross(t).dot(*bit) < 0.0 {
                -1.0
            } else {
                1.0
            };
            t.extend(w).to_array()
        })
        .collect()
}

pub fn to_mesh(part: &Part) -> Mesh {
    let tangents = tangents(part);
    Mesh::new(
        PrimitiveTopology::TriangleList,
        // Crashes bend a copy of it.
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, part.positions.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, part.normals.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, part.uvs.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
    .with_inserted_indices(Indices::U32(part.indices.clone()))
}

pub fn to_image(t: Texture) -> Image {
    let format = if t.srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    build_mipmapped_rgba8_image(t.width, t.height, t.rgba8, format, sampler)
}

fn upload(model: Model, meshes: &mut Assets<Mesh>, images: &mut Assets<Image>) -> Loaded {
    let pieces = model
        .parts
        .iter()
        .map(|p| Piece {
            node: p.node,
            kind: p.kind,
            material: p.material,
            mesh: meshes.add(to_mesh(p)),
        })
        .collect();
    let sheet = model.textures.first().map(|t| Arc::new(shipped_size(t)));
    let maps: Vec<Handle<Image>> = model
        .textures
        .into_iter()
        .map(|t| images.add(to_image(t)))
        .collect();
    Loaded {
        pieces,
        maps: maps.try_into().ok(),
        sheet,
    }
}

fn shipped_size(t: &i82_remaster::Texture) -> Vec<u8> {
    use i82_remaster::paint::SCALE;
    let from = t.width as usize;
    let (w, h) = (from / SCALE, t.height as usize / SCALE);
    let mean = |i: usize| {
        let (x, y, c) = (i / 4 % w * SCALE, i / 4 / w * SCALE, i % 4);
        let block = (0..SCALE * SCALE)
            .map(|k| u32::from(t.rgba8[((y + k / SCALE) * from + x + k % SCALE) * 4 + c]));
        (block.sum::<u32>() / (SCALE * SCALE) as u32) as u8
    };
    (0..w * h * 4).map(mean).collect()
}

/// SBX materials that show the paint sheet, exactly as `spawn_sbx_model_opts` decides it.
pub fn painted_materials(model: &SbxModel) -> Vec<bool> {
    model
        .materials
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let name = m.texture_name.as_deref().unwrap_or_default();
            i == 0 || name.to_ascii_lowercase().ends_with(".tga")
        })
        .collect()
}

pub fn generate_body(
    model: &SbxModel,
    paint: Option<(&str, &Rgba)>,
) -> Result<Model, RemasterError> {
    let nodes: Vec<usize> = (0..model.nodes.len())
        .filter(|&i| should_render_node(model, i, ModelLod::Lod1))
        .collect();
    let body = car::build_body(model, &nodes, &painted_materials(model), paint)?;
    Ok(Model {
        parts: body.parts,
        textures: body.sheet.map(|s| s.maps.to_vec()).unwrap_or_default(),
    })
}

/// [`generate_body`] with the paint looked up by name.
pub fn generate_car(
    model: &SbxModel,
    paint: Option<&str>,
    vfs: &dyn VfsProvider,
) -> Result<Model, RemasterError> {
    let art = paint.and_then(|p| Some((p, read_art(p, vfs).ok()?.0)));
    generate_body(model, art.as_ref().map(|(name, art)| (*name, art)))
}

/// Label, source key and paint art of a detailed body.
fn body_source(
    model: &SbxModel,
    paint: &str,
    vfs: &dyn VfsProvider,
) -> (String, String, Option<Rgba>) {
    // Name files after the body so the log and the cache folder can be read by people.
    let name = model
        .nodes
        .iter()
        .find(|n| n.mesh.is_some())
        .map_or("body", |n| n.name.as_str());
    let art = read_art(paint, vfs);
    let art_hash = art.as_ref().map_or("none", |a| a.1.as_str());
    let source = format!("car|{}|{paint}|{art_hash}", fingerprint(model));
    let label = format!("car_{name}_{paint}");
    (label, source, art.ok().map(|a| a.0))
}

/// The detailed body for one chassis in one paint job.
pub fn car_body(
    model: &SbxModel,
    paint: &str,
    vfs: &dyn VfsProvider,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
) -> Option<Arc<Loaded>> {
    let (label, source, art) = body_source(model, paint, vfs);
    let key = match cached(source, images, meshes) {
        Ok(found) => return found,
        Err(key) => key,
    };
    let built = load_or_build(&label, &key, || {
        generate_body(model, art.as_ref().map(|a| (paint, a)))
    });
    remember(key, built.map(|m| Arc::new(upload(m, meshes, images))))
}

/// Triangles of one wheel in the frame the renderer spins it in.
fn wheel_tris(model: &SbxModel, left: bool) -> Vec<i82_remaster::mesh::Tri> {
    (0..model.nodes.len())
        .filter(|&i| should_render_node(model, i, ModelLod::Wheel { left }))
        .flat_map(|i| {
            let mut at = safe_transform_from_mat4(model.world_transform(i));
            at.translation = Vec3::ZERO;
            car::node_tris(model, i, at.to_matrix())
        })
        .collect()
}

pub fn generate_wheel(
    model: &SbxModel,
    left: bool,
    vfs: &dyn VfsProvider,
) -> Result<Model, RemasterError> {
    let tris = wheel_tris(model, left);
    let shape = wheel::measure(&tris, left)?;
    let side = shape.material();
    let name = model
        .materials
        .get(side as usize)
        .and_then(|m| m.texture_name.clone())
        .ok_or_else(|| RemasterError::Unsuitable("wheel: no side art".into()))?;
    let (art, _) = read_art(&name, vfs)?;
    let tread = tris
        .iter()
        .map(|t| t.material)
        .find(|m| *m != side)
        .unwrap_or(side);
    Ok(Model {
        parts: wheel::build(&shape, &art, tread),
        textures: wheel::rim_maps(&name, &art).to_vec(),
    })
}

/// Label and source key of a detailed wheel.
fn wheel_source(model: &SbxModel, left: bool, vfs: &dyn VfsProvider) -> (String, String) {
    let art = model
        .materials
        .iter()
        .filter_map(|m| m.texture_name.as_deref())
        .map(|n| read_art(n, vfs).map_or_else(|_| "none".into(), |a| a.1))
        .collect::<String>();
    let source = format!("wheel|{left}|{}|{art}", fingerprint(model));
    let name = model
        .materials
        .iter()
        .filter_map(|m| m.texture_name.as_deref())
        .next_back()
        .unwrap_or("wheel");
    let side = if left { "left" } else { "right" };
    (format!("wheel_{name}_{side}"), source)
}

pub fn car_wheel(
    model: &SbxModel,
    left: bool,
    vfs: &dyn VfsProvider,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
) -> Option<Arc<Loaded>> {
    let (label, source) = wheel_source(model, left, vfs);
    let key = match cached(source, images, meshes) {
        Ok(found) => return found,
        Err(key) => key,
    };
    let built = load_or_build(&label, &key, || generate_wheel(model, left, vfs));
    remember(key, built.map(|m| Arc::new(upload(m, meshes, images))))
}

/// Rubber maps shared by every tyre.
pub fn tyre_maps(images: &mut Assets<Image>, meshes: &Assets<Mesh>) -> Option<[Handle<Image>; 3]> {
    let key = match cached("tyre".into(), images, meshes) {
        Ok(found) => return found?.maps.clone(),
        Err(key) => key,
    };
    let maps = wheel::tyre_maps().map(|t| images.add(to_image(t)));
    let loaded = Loaded {
        pieces: Vec::new(),
        maps: Some(maps),
        sheet: None,
    };
    remember(key, Some(Arc::new(loaded)))?.maps.clone()
}

/// The three maps on a plain material.
pub fn mapped(maps: &[Handle<Image>; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(maps[0].clone()),
        normal_map_texture: Some(maps[1].clone()),
        metallic_roughness_texture: Some(maps[2].clone()),
        occlusion_texture: Some(maps[2].clone()),
        perceptual_roughness: 1.0,
        metallic: 1.0,
        ..default()
    }
}

/// Colored base with a soft sheen under a very thin clear coat for the sun. The arena sky maps
/// are so bright that a normal coat turned dark blue cars white and black ones brown.
pub(crate) fn paint_look(
    original: &Handle<StandardMaterial>,
    materials: &mut Assets<StandardMaterial>,
) -> Handle<StandardMaterial> {
    let mut look = materials.get(original).cloned().unwrap_or_default();
    look.reflectance = 0.5;
    look.clearcoat = 0.06;
    look.clearcoat_perceptual_roughness = 0.12;
    materials.add(look)
}

/// Whether a spawn wears the sheet of a detailed car.
pub(crate) fn wears_detailed_paint(paint: Option<&str>, textures: &TextureCache) -> bool {
    paint.is_some_and(|p| {
        let key = p.trim().replace('\\', "/").to_ascii_lowercase();
        textures.detailed_paints.contains(&key)
    })
}

/// Tinted automotive glass. It is opaque: the originals have no interior to look at.
pub fn car_glass() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.030, 0.036, 0.038),
        perceptual_roughness: 0.045,
        reflectance: 0.5,
        ..default()
    }
}

/// Draw distance of the original next to a detailed twin.
pub fn beyond_detail() -> VisibilityRange {
    VisibilityRange {
        start_margin: CAR_RANGE..CAR_RANGE,
        end_margin: f32::INFINITY..f32::INFINITY,
        use_aabb: false,
    }
}

pub fn within_detail() -> VisibilityRange {
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: CAR_RANGE..CAR_RANGE,
        use_aabb: false,
    }
}

/// The detailed body or wheel for a vehicle spawn, or `None` when the option is off, the model
/// is not a car part or its generation failed.
pub(crate) fn vehicle_pieces(
    model: &SbxModel,
    lod: ModelLod,
    paint: Option<&str>,
    vfs: &dyn VfsProvider,
    textures: &mut TextureCache,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
) -> Option<Arc<Loaded>> {
    if !textures.realism.detailed_cars || textures.hardware_raytracing {
        return None;
    }
    match (lod, paint) {
        (ModelLod::Wheel { left }, _) => car_wheel(model, left, vfs, meshes, images),
        (ModelLod::Lod1, Some(paint)) => {
            let body = car_body(model, paint, vfs, meshes, images)?;
            // The far model uses the same sheet, so the switch between them does not show.
            if let Some([color, normal, orm]) = &body.maps {
                let key = paint.trim().replace('\\', "/").to_ascii_lowercase();
                textures.detailed_paints.insert(key.clone());
                let key = (key, TextureRole::VehiclePaint);
                textures.handles.insert(key.clone(), (color.clone(), false));
                textures.normal_handles.insert(key.clone(), normal.clone());
                textures.roughness_handles.insert(key, orm.clone());
            }
            Some(body)
        }
        _ => None,
    }
}

impl Loaded {
    /// Spawns the detailed twin of one original node and material. False if there is none.
    pub(crate) fn spawn_node(
        &self,
        commands: &mut Commands,
        (node, material): (usize, u16),
        body: bool,
        at: Transform,
        parent: Entity,
        original: &Handle<StandardMaterial>,
        materials: &mut Assets<StandardMaterial>,
    ) -> bool {
        let mut found = false;
        for piece in &self.pieces {
            if piece.node != Some(node as u32) || piece.material != material {
                continue;
            }
            found = true;
            let look = match piece.kind {
                Kind::Glass => materials.add(car_glass()),
                Kind::Liner => materials.add(StandardMaterial {
                    base_color: Color::srgb(0.035, 0.034, 0.033),
                    perceptual_roughness: 0.95,
                    reflectance: 0.1,
                    ..default()
                }),
                Kind::Paint => paint_look(original, materials),
                Kind::Trim => {
                    // Chrome and rubber carry no clear coat.
                    let mut look = materials.get(original).cloned().unwrap_or_default();
                    look.clearcoat = 0.0;
                    look.reflectance = 0.45;
                    materials.add(look)
                }
                _ => original.clone(),
            };
            let mut twin = commands.spawn((
                Mesh3d(piece.mesh.clone()),
                MeshMaterial3d(look),
                at,
                within_detail(),
                ChildOf(parent),
            ));
            if piece.kind == Kind::Paint {
                twin.insert(VehiclePaintMesh);
            }
            if body {
                twin.insert(VehicleBodyPanel);
            }
        }
        found
    }

    pub(crate) fn spawn_wheel(
        &self,
        commands: &mut Commands,
        wheel: Entity,
        (blown_side, blown_edge): &(Handle<StandardMaterial>, Handle<StandardMaterial>),
        meshes: &Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) {
        for piece in &self.pieces {
            let (maps, blown) = match piece.kind {
                Kind::Rim => (self.maps.clone(), blown_side),
                _ => (tyre_maps(images, meshes), blown_edge),
            };
            let intact = materials.add(maps.as_ref().map(mapped).unwrap_or_default());
            commands.spawn((
                Mesh3d(piece.mesh.clone()),
                MeshMaterial3d(intact.clone()),
                Transform::IDENTITY,
                within_detail(),
                VehicleWheelRimMesh {
                    wheel_entity: wheel,
                    intact_mat: intact,
                    blown_mat: blown.clone(),
                    is_blown: false,
                },
                ChildOf(wheel),
            ));
        }
    }
}

// Buildings

/// Added to a building's own size: how far its windows have real depth.
const BUILDING_RANGE: f32 = 110.0;

/// The detailed twin of one building model, shared by all its placements in a level.
pub struct Building {
    pieces: Vec<(Handle<Mesh>, Handle<StandardMaterial>)>,
    range: f32,
}

/// Generated buildings and wall maps of the level being loaded.
#[derive(Default)]
pub struct BuildingCache {
    models: HashMap<String, Option<Arc<Building>>>,
    walls: HashMap<String, Option<[Handle<Image>; 3]>>,
    glass: Option<Handle<StandardMaterial>>,
    /// Finished by [`BuildingCache::prepare`], waiting for their first placement.
    ready_models: HashMap<String, Option<Shell>>,
    ready_walls: HashMap<String, Option<[Image; 3]>>,
}

/// A generated building before it is on the graphics card.
struct Shell {
    pieces: Vec<(Kind, u16, Mesh)>,
    frame: Option<Mesh>,
    range: f32,
}

fn building_tris(model: &SbxModel) -> Vec<i82_remaster::mesh::Tri> {
    (0..model.nodes.len())
        .filter(|&i| should_render_node(model, i, ModelLod::Lod1))
        .flat_map(|i| car::node_tris(model, i, model.world_transform(i)))
        .collect()
}

/// Window mask that some Vegas facades ship as the alpha of a second file.
fn facade_cutout(name: &str, art: &Rgba, vfs: &dyn VfsProvider) -> Option<Vec<bool>> {
    let (twin, _) = vegas_facade_lightmap(name)?;
    let (twin, _) = read_art(twin, vfs).ok()?;
    let mask: Vec<bool> = twin.px.iter().map(|p| p[3] < 0.85).collect();
    let share = mask.iter().filter(|m| **m).count() * 100 / mask.len().max(1);
    ((twin.w, twin.h) == (art.w, art.h) && (3..80).contains(&share)).then_some(mask)
}

/// Art, detected windows and file hash of a wall texture.
pub fn wall_art(name: &str, vfs: &dyn VfsProvider) -> Option<(Rgba, Vec<building::Pane>, String)> {
    let (art, hash) = read_art(name, vfs).ok()?;
    let (panes, ragged) = building::find_panes(&art, facade_cutout(name, &art, vfs).as_deref());
    if panes.is_empty() && ragged > 0 && store().flat.insert(name.to_ascii_lowercase()) {
        info!("detailed buildings: {name} keeps its flat windows, {ragged} have no clean edge");
    }
    Some((art, panes, hash))
}

/// Materials that are signs, neon or lamps and must keep their original faces.
pub fn sign_materials(
    model: &SbxModel,
    art: &mut NeonArtCache,
    vfs: &dyn VfsProvider,
) -> Vec<bool> {
    use i82_formats::sbx::{MAT_FLAG_ADDITIVE, MAT_FLAG_UNLIT};
    let glows = |m: &SbxMaterial| m.flags & (MAT_FLAG_ADDITIVE | MAT_FLAG_UNLIT) != 0;
    // Road and shop signs without a glow flag, and the jet wreck, can only be told by name.
    let named = |m: &SbxMaterial| {
        let name = m
            .texture_name
            .as_deref()
            .unwrap_or_default()
            .to_ascii_lowercase();
        [
            "s_st", "sg_", "s_wd", "lv_ng", "lm_ng", "st0", "st2", "bb", "cb", "a_st747",
        ]
        .iter()
        .any(|p| name.starts_with(p))
    };
    model
        .materials
        .iter()
        .map(|m| named(m) || (glows(m) && !art.is_unlit_wall(m, vfs)))
        .collect()
}

/// What each material of a building shows. `self_lit` marks signs and neon.
fn surfaces(model: &SbxModel, self_lit: &[bool], vfs: &dyn VfsProvider) -> Vec<Surface> {
    use i82_formats::sbx::MAT_FLAG_ALPHA_TEST;
    let one = |(i, m): (usize, &SbxMaterial)| {
        let art = m
            .texture_name
            .as_deref()
            .and_then(|name| wall_art(name, vfs));
        let odd = m.flags & MAT_FLAG_ALPHA_TEST != 0;
        match art {
            Some((art, panes, _)) => {
                // Trusses, fences and vehicles: what is behind the holes is not a room.
                let open = art.px.iter().filter(|p| p[3] < 0.5).count() * 50 > art.px.len();
                let holes = open || panes.is_empty() && art.px.iter().any(|p| p[3] < 0.9);
                Surface {
                    keep: odd || holes || self_lit.get(i).copied().unwrap_or(false),
                    panes,
                    art,
                }
            }
            None => Surface {
                keep: true,
                ..Surface::default()
            },
        }
    };
    let mut all: Vec<Surface> = model.materials.iter().enumerate().map(one).collect();
    building::match_frames(&mut all);
    all
}

pub fn is_building(model: &SbxModel, signs: &[bool]) -> bool {
    !crate::model::sbx_has_vehicle_or_cockpit_nodes(model)
        && building::is_building(&building_tris(model), signs)
}

/// `None` if the model is a prop rather than a building.
pub fn generate_building(
    model: &SbxModel,
    self_lit: &[bool],
    vfs: &dyn VfsProvider,
) -> Option<Result<Model, RemasterError>> {
    let tris = building_tris(model);
    building::is_building(&tris, self_lit).then(|| {
        Ok(Model {
            parts: building::build_building(&tris, &surfaces(model, self_lit, vfs))?,
            textures: Vec::new(),
        })
    })
}

pub fn generate_wall_maps(name: &str, vfs: &dyn VfsProvider) -> Result<Model, RemasterError> {
    let (art, panes, _) =
        wall_art(name, vfs).ok_or_else(|| RemasterError::Missing(name.to_string()))?;
    Ok(Model {
        parts: Vec::new(),
        textures: building::facade_maps(name, &art, &panes).to_vec(),
    })
}

/// All tinted trim of a building in one mesh, colored per vertex.
fn frame_mesh(parts: &[Part]) -> Option<Mesh> {
    let mut all = Part::default();
    let mut colors = Vec::new();
    for p in parts.iter().filter(|p| p.kind == Kind::Frame) {
        let first = all.positions.len() as u32;
        all.positions.extend(&p.positions);
        all.normals.extend(&p.normals);
        all.uvs.extend(&p.uvs);
        all.indices.extend(p.indices.iter().map(|i| i + first));
        let [r, g, b] = p.tint;
        let color = Color::srgb_u8(r, g, b).to_linear().to_f32_array();
        colors.resize(all.positions.len(), color);
    }
    (!all.indices.is_empty())
        .then(|| to_mesh(&all).with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors))
}

/// Builds or loads one building. `None` if it is a prop or failed; a failure is logged.
fn building_shell(
    geom: &str,
    model: &SbxModel,
    signs: &[bool],
    vfs: &dyn VfsProvider,
) -> Option<Shell> {
    let tris = building_tris(model);
    if !building::is_building(&tris, signs) {
        return None;
    }
    let art: String = model
        .materials
        .iter()
        .filter_map(|m| m.texture_name.as_deref())
        .map(|n| read_art(n, vfs).map_or_else(|_| "none".into(), |a| a.1))
        .collect();
    let source = format!("building|{}|{signs:?}|{art}", fingerprint(model));
    let made = load_or_build(&format!("building_{geom}"), &source, || {
        generate_building(model, signs, vfs)
            .unwrap_or_else(|| Err(RemasterError::Unsuitable("not a building".into())))
    })?;
    let half = crate::half_diagonal(tris.iter().flat_map(|t| t.c.map(|c| c.pos.to_array())));
    let solid = made.parts.iter().filter(|p| p.kind != Kind::Frame);
    Some(Shell {
        pieces: solid.map(|p| (p.kind, p.material, to_mesh(p))).collect(),
        frame: frame_mesh(&made.parts),
        // Bevy keeps one table row per distinct range, so round to a few values.
        range: BUILDING_RANGE + (half / 20.0).ceil() * 20.0,
    })
}

fn wall_model(key: &str, vfs: &dyn VfsProvider) -> Option<Model> {
    let (_, hash) = read_art(key, vfs).ok()?;
    let source = format!("wall|{key}|{hash}");
    load_or_build(&format!("wall_{key}"), &source, || {
        generate_wall_maps(key, vfs)
    })
}

fn wall_images(key: &str, vfs: &dyn VfsProvider) -> Option<[Image; 3]> {
    let model = wall_model(key, vfs)?;
    let maps: Vec<Image> = model.textures.into_iter().map(to_image).collect();
    maps.try_into().ok()
}

/// Runs `work` over `items` on a few threads.
fn spread<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    // One core stays free for the loading screen.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 9) - 1);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(item) =
                    items.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let result = work(item);
                    done.lock().unwrap_or_else(|e| e.into_inner()).push(result);
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(|e| e.into_inner())
}

impl BuildingCache {
    /// Generates everything a level needs on several cores, before its props are placed.
    pub(crate) fn prepare(
        &mut self,
        models: &[(&String, &SbxModel)],
        vfs: &dyn VfsProvider,
        textures: &mut TextureCache,
    ) {
        let start = Instant::now();
        let (jobs, walls) = Self::list(models, vfs, &mut textures.neon);
        self.ready_models = spread(&jobs, |(geom, model, signs)| {
            (geom.clone(), building_shell(geom, model, signs, vfs))
        })
        .into_iter()
        .collect();
        self.ready_walls = spread(&walls, |name| (name.clone(), wall_images(name, vfs)))
            .into_iter()
            .collect();
        info!(
            "Detailed buildings: {} models and {} wall textures ready in {:.1} s",
            jobs.len(),
            walls.len(),
            start.elapsed().as_secs_f32()
        );
    }

    /// The buildings among `models` with their sign materials, and their wall textures.
    fn list<'a>(
        models: &[(&String, &'a SbxModel)],
        vfs: &dyn VfsProvider,
        neon: &mut NeonArtCache,
    ) -> (Vec<(String, &'a SbxModel, Vec<bool>)>, Vec<String>) {
        let mut walls = Vec::new();
        let mut jobs = Vec::new();
        for (geom, model) in models {
            let signs = sign_materials(model, neon, vfs);
            if !is_building(model, &signs) {
                continue;
            }
            for (m, _) in model
                .materials
                .iter()
                .zip(&signs)
                .filter(|(_, sign)| !**sign)
            {
                walls.extend(m.texture_name.as_ref().map(|n| n.to_ascii_lowercase()));
            }
            jobs.push((geom.to_string(), *model, signs));
        }
        walls.sort();
        walls.dedup();
        (jobs, walls)
    }

    fn wall(
        &mut self,
        name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<[Handle<Image>; 3]> {
        let key = name.to_ascii_lowercase();
        if let Some(found) = self.walls.get(&key) {
            return found.clone();
        }
        let made = self
            .ready_walls
            .remove(&key)
            .unwrap_or_else(|| wall_images(&key, vfs));
        let made = made.map(|maps| maps.map(|m| images.add(m)));
        self.walls.insert(key, made.clone());
        made
    }

    /// One material for every window: reflective, with a sheet of rooms behind it.
    fn glass(
        &mut self,
        night: bool,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) -> Handle<StandardMaterial> {
        let made = self.glass.get_or_insert_with(|| {
            let [color, light] = building::room_maps().map(|t| images.add(to_image(t)));
            materials.add(StandardMaterial {
                base_color_texture: Some(color),
                emissive: if night {
                    LinearRgba::rgb(1.7, 1.55, 1.4)
                } else {
                    LinearRgba::BLACK
                },
                emissive_texture: night.then_some(light),
                perceptual_roughness: 0.08,
                reflectance: 0.5,
                ..default()
            })
        });
        made.clone()
    }

    /// `looks` are the original materials in SBX order.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn building(
        &mut self,
        geom: &str,
        model: &SbxModel,
        looks: &[Handle<StandardMaterial>],
        vfs: &dyn VfsProvider,
        textures: &mut TextureCache,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
    ) {
        let shell = self.ready_models.remove(geom).unwrap_or_else(|| {
            let signs = sign_materials(model, &mut textures.neon, vfs);
            building_shell(geom, model, &signs, vfs)
        });
        let Some(shell) = shell else {
            self.models.insert(geom.to_string(), None);
            return;
        };
        let mut pieces = Vec::new();
        let unused = if textures.night {
            Kind::Glass
        } else {
            Kind::Pane
        };
        for (kind, material, mesh) in shell.pieces {
            if kind == unused {
                continue;
            }
            let look = match (kind, looks.get(material as usize)) {
                (Kind::Pane, _) => self.glass(textures.night, materials, images),
                (_, None) => continue,
                (Kind::Wall | Kind::Glass, Some(original)) => {
                    let name = model.materials[material as usize].texture_name.as_deref();
                    match name.and_then(|n| self.wall(n, vfs, images)) {
                        Some([color, normal, orm]) => {
                            let mut look = materials.get(original).cloned().unwrap_or_default();
                            look.base_color_texture = Some(color);
                            look.depth_map = None;
                            if kind == Kind::Glass {
                                look.normal_map_texture = None;
                                look.metallic_roughness_texture = None;
                                look.occlusion_texture = None;
                                look.perceptual_roughness = 0.07;
                                look.reflectance = 0.5;
                                look.metallic = 0.0;
                                pieces.push((meshes.add(mesh), materials.add(look)));
                                continue;
                            }
                            look.normal_map_texture = Some(normal);
                            look.metallic_roughness_texture = Some(orm.clone());
                            look.occlusion_texture = Some(orm);
                            look.perceptual_roughness = 1.0;
                            look.metallic = 1.0;
                            materials.add(look)
                        }
                        None => original.clone(),
                    }
                }
                (_, Some(original)) => original.clone(),
            };
            pieces.push((meshes.add(mesh), look));
        }
        if let Some(mesh) = shell.frame {
            let look = materials.add(StandardMaterial {
                perceptual_roughness: 0.8,
                reflectance: 0.3,
                ..default()
            });
            pieces.push((meshes.add(mesh), look));
        }
        let range = shell.range;
        self.models
            .insert(geom.to_string(), Some(Arc::new(Building { pieces, range })));
    }

    pub(crate) fn has(&self, geom: &str) -> bool {
        matches!(self.ready_models.get(geom), Some(Some(_))) || self.get(geom).is_some()
    }

    pub(crate) fn get(&self, geom: &str) -> Option<Arc<Building>> {
        self.models.get(geom).cloned().flatten()
    }
}

impl Building {
    pub(crate) fn spawn(&self, commands: &mut Commands, root: Entity) {
        for (mesh, look) in &self.pieces {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(look.clone()),
                Transform::IDENTITY,
                VisibilityRange {
                    start_margin: 0.0..0.0,
                    end_margin: self.range..self.range,
                    use_aabb: false,
                },
                ChildOf(root),
            ));
        }
    }

    /// Draw distance of the original beside its detailed twin. `end` is where fog hides it.
    pub(crate) fn beyond(&self, end: Option<f32>) -> VisibilityRange {
        let end = end.map_or(f32::INFINITY, |e| {
            ((e / 64.0).ceil() * 64.0).max(self.range)
        });
        VisibilityRange {
            start_margin: self.range..self.range,
            end_margin: end..end,
            use_aabb: false,
        }
    }
}

// People

/// Beyond this a person is a few pixels wide and the original looks the same.
const PERSON_RANGE: f32 = 40.0;

pub fn is_person(model: &SbxModel) -> bool {
    ped::is_person(model)
}

pub fn generate_person(model: &SbxModel, vfs: &dyn VfsProvider) -> Result<Model, RemasterError> {
    let nodes: Vec<usize> = (0..model.nodes.len())
        .filter(|&i| should_render_node(model, i, ModelLod::Lod1))
        .collect();
    let parts = ped::build_person(model, &nodes)?;
    let mut textures = Vec::new();
    for p in &parts {
        let name = model
            .materials
            .get(p.material as usize)
            .and_then(|m| m.texture_name.as_deref())
            .ok_or_else(|| RemasterError::Unsuitable("person without a texture".into()))?;
        let (art, _) = read_art(name, vfs)?;
        let shiny = art.px.iter().any(|p| p[3] < 0.5);
        textures.extend(ped::person_maps(name, &art, shiny));
    }
    Ok(Model { parts, textures })
}

/// Skinned meshes with their look, joints and inverse rest poses.
pub(crate) struct Person {
    parts: Vec<(Handle<Mesh>, Handle<StandardMaterial>, Vec<u32>, Vec<Mat4>)>,
}

/// The detailed body for a pedestrian rig, or `None` if the option is off or it failed.
pub(crate) fn person(
    model: &SbxModel,
    vfs: &dyn VfsProvider,
    textures: &TextureCache,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
) -> Option<Person> {
    if !textures.realism.detailed_peds || textures.hardware_raytracing || !is_person(model) {
        return None;
    }
    let made = person_model(model, vfs)?;
    let mut maps = made.textures.into_iter().map(|t| images.add(to_image(t)));
    let mut parts = Vec::new();
    for p in &made.parts {
        let maps = [maps.next()?, maps.next()?, maps.next()?];
        let skin = p.skin.as_ref()?;
        let look = materials.add(StandardMaterial {
            metallic: 0.0,
            reflectance: 0.35,
            ..mapped(&maps)
        });
        let mesh = to_mesh(p)
            .with_inserted_attribute(
                Mesh::ATTRIBUTE_JOINT_INDEX,
                VertexAttributeValues::Uint16x4(skin.joints.clone()),
            )
            .with_inserted_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, skin.weights.clone());
        let rest: Vec<Mat4> = skin
            .inverse_bind
            .iter()
            .map(Mat4::from_cols_array)
            .collect();
        parts.push((meshes.add(mesh), look, skin.nodes.clone(), rest));
    }
    Some(Person { parts })
}

fn person_model(model: &SbxModel, vfs: &dyn VfsProvider) -> Option<Model> {
    let art: String = model
        .materials
        .iter()
        .filter_map(|m| m.texture_name.as_deref())
        .map(|n| read_art(n, vfs).map_or_else(|_| "none".into(), |a| a.1))
        .collect();
    let name = model
        .materials
        .first()
        .and_then(|m| m.texture_name.as_deref())
        .unwrap_or("person");
    let source = format!("person|{}|{art}", fingerprint(model));
    load_or_build(&format!("person_{name}"), &source, || {
        generate_person(model, vfs)
    })
}

impl Person {
    /// `nodes` are the rig's entities in SBX order. The skin follows them.
    pub(crate) fn spawn(&self, commands: &mut Commands, root: Entity, nodes: &[Entity]) {
        for (mesh, look, joints, rest) in &self.parts {
            let skin = commands
                .spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(look.clone()),
                    // The rest pose bounds do not cover a person who dives or falls.
                    NoFrustumCulling,
                    Transform::IDENTITY,
                    VisibilityRange {
                        start_margin: 0.0..0.0,
                        end_margin: PERSON_RANGE..PERSON_RANGE,
                        use_aabb: false,
                    },
                    ChildOf(root),
                ))
                .id();
            let joints: Vec<Entity> = joints.iter().map(|j| nodes[*j as usize]).collect();
            let rest = rest.clone();
            // The spawn functions have no access to the pose assets, so add them when applied.
            commands.queue(move |world: &mut World| {
                let Some(mut poses) =
                    world.get_resource_mut::<Assets<SkinnedMeshInverseBindposes>>()
                else {
                    error!("Detailed person has no skinning support in this app");
                    return;
                };
                let inverse_bindposes = poses.add(SkinnedMeshInverseBindposes::from(rest));
                if let Ok(mut skin) = world.get_entity_mut(skin) {
                    skin.insert(SkinnedMesh {
                        inverse_bindposes,
                        joints,
                    });
                }
            });
        }
    }
}

/// Draw distance of the original limbs beside the detailed person.
pub(crate) fn beyond_person() -> VisibilityRange {
    VisibilityRange {
        start_margin: PERSON_RANGE..PERSON_RANGE,
        end_margin: f32::INFINITY..f32::INFINITY,
        use_aabb: false,
    }
}

/// One vehicle of a level: its VDF, chassis file and special paint.
pub type VehicleFiles = (String, String, Option<String>);

/// Makes the detailed models of a level ahead of its spawn code, on several threads. They are
/// kept in memory until [`preload_done`]. Anything not listed here is made while spawning.
pub fn preload(
    msa: &i82_formats::ascii::MsaLevel,
    vehicles: &[VehicleFiles],
    people: &[&str],
    wanted: crate::RealismOptions,
    vfs: &dyn VfsProvider,
    progress: &Progress,
) {
    let load = |name: &str| SbxModel::parse(&resolve_sbx_bytes(name, vfs).ok()?).ok();
    let known = |source: &str| store().ready.contains_key(source);
    {
        let mut store = store();
        store.fresh.clear();
        store.preloading = true;
    }
    let models = if wanted.detailed_buildings {
        crate::scene::placed_models(msa, vfs)
    } else {
        HashMap::new()
    };
    let models: Vec<_> = models
        .iter()
        .filter_map(|(k, m)| Some((k, m.as_ref()?)))
        .collect();
    let (buildings, walls) = BuildingCache::list(&models, vfs, &mut NeonArtCache::default());
    let mut jobs: Vec<Box<dyn Fn() + Send + Sync + '_>> = Vec::new();
    for (geom, model, signs) in &buildings {
        jobs.push(Box::new(move || {
            drop(building_shell(geom, model, signs, vfs))
        }));
    }
    for name in &walls {
        jobs.push(Box::new(move || drop(wall_model(name, vfs))));
    }
    if wanted.detailed_peds {
        for model in people.iter().filter_map(|n| load(n)).filter(is_person) {
            jobs.push(Box::new(move || drop(person_model(&model, vfs))));
        }
    }
    let mut listed = std::collections::HashSet::new();
    for (vdf, cdf, paint) in vehicles.iter().filter(|_| wanted.detailed_cars) {
        use i82_formats::ascii::{decode_i82_text, parse_cdf, parse_vdf};
        let text = |name: &str| Some(decode_i82_text(&vfs.read_bytes(name).ok()?));
        let Some(cdf) = text(cdf).and_then(|t| parse_cdf(&t).ok()) else {
            continue;
        };
        let vdf_paint = text(vdf)
            .and_then(|t| parse_vdf(&t).ok())
            .and_then(|v| v.paint);
        let paint = paint
            .clone()
            .or(vdf_paint)
            .or(cdf.chassis.stock_paint.map(|p| p.file));
        if let (Some(model), Some(paint)) = (
            cdf.entity.geometry_files.first().and_then(|g| load(g)),
            paint,
        ) {
            let (label, source, art) = body_source(&model, &paint, vfs);
            if !known(&source) && listed.insert(source.clone()) {
                jobs.push(Box::new(move || {
                    let art = art.as_ref().map(|a| (paint.as_str(), a));
                    load_or_build(&label, &source, || generate_body(&model, art));
                }));
            }
        }
        for left in [true, false] {
            let Some(model) = cdf.chassis.wheels.first().and_then(|g| load(g)) else {
                break;
            };
            let (label, source) = wheel_source(&model, left, vfs);
            if !known(&source) && listed.insert(source.clone()) {
                jobs.push(Box::new(move || {
                    load_or_build(&label, &source, || generate_wheel(&model, left, vfs));
                }));
            }
        }
    }
    let before = stats().built;
    progress.total.store(jobs.len(), Ordering::Relaxed);
    spread(&jobs, |job| {
        if !progress.cancel.load(Ordering::Relaxed) {
            job();
        }
        progress
            .built
            .store(stats().built - before, Ordering::Relaxed);
        progress.done.fetch_add(1, Ordering::Relaxed);
    });
    store().preloading = false;
}

/// Call after the level has spawned: frees what it did not use and trims the disk cache.
pub fn preload_done(progress: &Progress) {
    let unused = std::mem::take(&mut store().fresh).len();
    info!(
        "Detailed models: {} ready before the level started, {} of them new, {unused} unused",
        progress.done.load(Ordering::Relaxed),
        progress.built.load(Ordering::Relaxed),
    );
    prune_cache();
}
