pub mod ground_fade;
pub mod headlight;
pub mod model;
pub mod night;
pub mod outdoor;
pub mod realism;
#[cfg(not(target_arch = "wasm32"))]
pub mod remaster;
pub mod rt_bake;
pub mod scene;
pub mod sky;
pub mod terrain;
pub mod texture;
pub mod water;

pub use model::{
    COCKPIT_SHRINK, composite_vegas_facade_lightmap, extract_bdy_uv_triangles,
    raycast_bdy_paint_uv, vegas_facade_lightmap,
};
pub use realism::{RealismOptions, weather_wetness};
pub use texture::{
    build_opaque_paint_image_from_rgba, decode_raw_rgba_for_paint, stamp_paint_damage_rgba,
};
pub use water::{
    PlanarWaterMaterial, PlanarWaterPlugin, PlanarWaterUniform, WaterReflectionCamera,
    WaterReflectionTarget, compute_reflected_camera_transform, create_water_reflection_target,
    main_camera_render_layers, reflection_camera_render_layers, spawn_water_reflection_camera,
    water_surface_render_layers,
};

use bevy::camera::primitives::{Aabb, Frustum};
use bevy::camera::visibility::VisibilityRange;
use bevy::light::EnvironmentMapLight;
use bevy::prelude::*;
use serde::Serialize;
use thiserror::Error;

use crate::model::ModelLod;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("VFS error: {0}")]
    Vfs(#[from] i82_vfs::VfsError),
    #[error("format error: {0}")]
    Format(#[from] i82_formats::FormatError),
    #[error("missing asset: {0}")]
    MissingAsset(String),
}

pub type RenderResult<T> = std::result::Result<T, RenderError>;

#[derive(Debug, Clone, Resource)]
pub struct I82RenderConfig {
    pub fog_scale: f32,
    pub clip_scale: f32,
    pub authentic_1999_fog: bool,
    /// Doubles the extended view distance. No effect while `authentic_1999_fog` is on.
    pub long_view: bool,
    pub show_markers: bool,
    pub terrain_chunk_tiles: usize,
    pub spawn_static_vehicles: bool,
    /// Optional Enhanced Graphics: runtime 2x EPX edge-preserving upscaling + detail sharpening
    /// applied to original 1999 textures at load time (default `false` = strict Classic 1999).
    pub texture_upscale_2x: bool,
    /// Optional Enhanced Graphics: 16x anisotropic texture filtering on terrain/roads/props/cars
    /// (default `false` = Classic 1999 bilinear).
    pub anisotropic_filtering: bool,
    /// Optional Enhanced Graphics: directional sun shadow maps, glossy metallic car clearcoat,
    /// and subtle HDR bloom on flames/headlights/lasers/explosions (default `false` = Classic 1999).
    pub enhanced_lighting: bool,
    /// Optional Enhanced Graphics v4: map-load CPU ray-traced sun shadows, hemisphere RTAO,
    /// 1-bounce indirect GI, 2x2 smooth terrain subdivision, anti-tiling variation, and per-arena
    /// sky reflection IBL cubemap (default `false` = strict Classic 1999).
    pub raytraced_bake: bool,
    /// Optional Enhanced Graphics v4: crease-aware Loop/PN mesh subdivision smoothing boxy 1999
    /// pedestrians, wheels, and curved vehicle fenders while locking hard creases (default `false`).
    pub mesh_subdivision: bool,
    /// Optional Native-Desktop ULTRA mode: real-time SSAO, Screen-Space Reflections (SSR),
    /// Contact Shadows, Auto-Exposure, and speed-sensitive Motion Blur (default `false`).
    pub ultra_post_fx: bool,
    /// Optional Native-Desktop Hardware Ray Tracing (`--features raytracing` / Bevy Solari):
    /// builds 48-byte BLAS-compatible meshes without vertex color attributes, disables shadow
    /// maps in favor of hardware `VK_KHR_ray_query` ReSTIR DI+GI shadows & multi-bounce GI.
    pub hardware_raytracing: bool,
    /// Optional Native-Desktop progressive unbiased hardware path tracer (`PathtracingPlugin`,
    /// implies `hardware_raytracing`).
    pub pathtracer: bool,
    /// Retail 1999 `Car Shine` option (`strings.ldl` / R3): enables per-arena `Reflection_Map`
    /// and `Underground_Reflection_Map` specular shine on vehicle paint & chrome (default `true`).
    pub car_shine: bool,
    /// Retail 1999 `Water Reflections` option (`strings.ldl` / R1): enables reflective sky/env
    /// specular sheen on arena water surfaces (default `true`).
    pub water_reflections: bool,
    /// Optional Enhanced Graphics v5 (Photoreal) layers (default all `false` = Classic 1999).
    pub realism: RealismOptions,
}

impl Default for I82RenderConfig {
    fn default() -> Self {
        Self {
            fog_scale: 2.5,
            clip_scale: 3.5,
            // Retail R7: Classic 1999 uses each arena's authentic Fog_Min/Max/Clipping_Plane by default.
            authentic_1999_fog: true,
            long_view: false,
            show_markers: false,
            terrain_chunk_tiles: 32,
            spawn_static_vehicles: true,
            texture_upscale_2x: false,
            anisotropic_filtering: false,
            enhanced_lighting: false,
            raytraced_bake: false,
            mesh_subdivision: false,
            ultra_post_fx: false,
            hardware_raytracing: false,
            pathtracer: false,
            car_shine: true,
            water_reflections: true,
            realism: RealismOptions::default(),
        }
    }
}

/// Retail NR1: Classic 1999 uses fixed-function linear gamma lighting with no filmic curve
/// (`Tonemapping::None`), while Enhanced / Hardware RT modes use `Tonemapping::AcesFitted`.
pub fn tonemapping_for_config(
    cfg: &I82RenderConfig,
) -> bevy::core_pipeline::tonemapping::Tonemapping {
    // The same test as the light levels in `UndergroundLightingConfig`: the curve needs bright light.
    if cfg.enhanced_lighting || cfg.hardware_raytracing {
        bevy::core_pipeline::tonemapping::Tonemapping::AcesFitted
    } else {
        bevy::core_pipeline::tonemapping::Tonemapping::None
    }
}

/// Matching `DebandDither` setting so Classic 1999 (`Tonemapping::None`) never emits Bevy's
/// `DebandDither::Enabled has no effect` warning on Native Vulkan or WebGL2.
pub fn deband_dither_for_config(
    cfg: &I82RenderConfig,
) -> bevy::core_pipeline::tonemapping::DebandDither {
    if matches!(
        tonemapping_for_config(cfg),
        bevy::core_pipeline::tonemapping::Tonemapping::None
    ) {
        bevy::core_pipeline::tonemapping::DebandDither::Disabled
    } else {
        bevy::core_pipeline::tonemapping::DebandDither::Enabled
    }
}

/// Applies retail `Water Reflections` (`R1`/`U6`) specular/roughness response to a water material.
pub fn apply_water_reflection_material(
    mat: &mut StandardMaterial,
    enhanced: bool,
    reflections: bool,
) {
    if reflections {
        mat.perceptual_roughness = if enhanced { 0.09 } else { 0.05 };
        mat.metallic = if enhanced { 0.14 } else { 0.80 };
        mat.reflectance = if enhanced { 0.72 } else { 0.94 };
    } else {
        mat.perceptual_roughness = 0.88;
        mat.metallic = 0.0;
        mat.reflectance = 0.12;
    }
}

/// Per-arena sky reflection IBL cubemap synthesized at map load from the arena's actual 1999
/// sky dome + `htXXsl00.tga` horizon panorama + sun/ground bounce colors.
#[derive(Clone, Resource)]
pub struct ArenaSkyEnvironmentMap {
    pub env_map: EnvironmentMapLight,
}

/// Retail 1999 `.msa` `Reflection_Map` & `Underground_Reflection_Map` specular
/// environment maps (`lvenv.bmp`, `a49agenv.bmp`, `a49ugenv.bmp`, `envtest1.tga`,
/// `envtest2.bmp`, `rainenv.bmp`, `swrenv.bmp`, `minenv.bmp`) attached in Classic
/// 1999 mode so 32-bit vehicle paint shine masks and `MAT_FLAG_ENV_MAP` chrome
/// reflect the real arena reflection texture without altering diffuse lighting (R3).
#[derive(Clone, Resource)]
pub struct RetailReflectionEnvironmentMap {
    pub surface_env_map: EnvironmentMapLight,
    pub underground_env_map: Option<EnvironmentMapLight>,
    /// Lost Feature: `nghtenv1.bmp` is on the disc, but no 1999 map names it.
    pub night_env_map: Option<EnvironmentMapLight>,
}

#[derive(Debug, Clone, Default, Resource, Serialize)]
pub struct LoadedArenaSummary {
    pub level_name: String,
    pub description: String,
    pub terrain_file: String,
    pub terrain_chunks: usize,
    pub terrain_triangles: usize,
    pub road_meshes: usize,
    pub static_objects_spawned: usize,
    pub vehicles_spawned: usize,
    pub lights_spawned: usize,
    pub spawn_points: usize,
    pub ctf_bases: usize,
    pub regen_pads: usize,
    pub missing_assets: Vec<String>,
    pub default_camera_pos: [f32; 3],
    pub default_camera_target: [f32; 3],
}

#[derive(Component)]
pub struct ArenaRoot;

#[derive(Component)]
pub struct ArenaFogTag;

#[derive(Component, Debug, Clone, Copy)]
pub struct SkyFollowCamera {
    pub y_offset: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleWheel {
    pub is_front: bool,
    pub wheel_index: usize,
    pub base_pos: Vec3,
    pub base_rotation: Quat,
}

/// Retail `WHEEL` (`0x100c9ff8` `whl_side.tga` / `0x100ca01a` `whl_edge.bmp`) blown-rim material
/// swap attached to each wheel submesh spawned under a `VehicleWheel` entity.
#[derive(Component, Debug, Clone)]
pub struct VehicleWheelRimMesh {
    pub wheel_entity: Entity,
    pub intact_mat: Handle<StandardMaterial>,
    pub blown_mat: Handle<StandardMaterial>,
    pub is_blown: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LampKind {
    Headlight,
    Tail,
    Brake,
    SirenRed,
    SirenBlue,
}

impl LampKind {
    /// Width of the glow in meters (`0x1008b7db`, `0x10057889`, `0x10057d72`).
    pub fn size(self) -> f32 {
        match self {
            Self::Headlight => 2.0,
            Self::Tail | Self::Brake => 1.0,
            Self::SirenRed | Self::SirenBlue => 4.0,
        }
    }
}

/// Retail lamp glow (`0x1008c510`): faces the camera and shines brightest straight ahead of the
/// lamp. The client picks the brightness and position every frame.
#[derive(Component, Debug, Clone)]
pub struct VehicleLamp {
    pub kind: LampKind,
    /// Lamp position and direction in vehicle space.
    pub anchor: Vec3,
    pub facing: Vec3,
    /// One meter quads from dim to full brightness.
    pub quads: std::sync::Arc<[Handle<Mesh>]>,
}

/// The 10 m glow of a street lamp (`0x1010c9b0`), at the tip of the cone in its model. It
/// shines the same to all sides, day and night, and hides behind walls.
#[derive(Component, Debug, Clone)]
pub struct StreetLampGlow {
    pub anchor: Vec3,
    pub quads: std::sync::Arc<[Handle<Mesh>]>,
    /// Nothing solid stands between the lamp and the camera.
    pub seen: bool,
}

/// Retail DLL `0x10057668` / `0x10113bba` (R4): single white projected headlight `SpotLight`
/// anchored at the chassis SBX `HLGTL` node origin (`+X` left, `+Z` forward), active on the
/// local player vehicle when `v.headlights_lit()` is true.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleHeadlightProjector;

/// One vehicle-local triangle + paint UV from the `BDY` LOD1 mesh for retail `paintdmg.tga`
/// dent stamping (`0x1006b6b0` -> `0x100eba20`, R2).
#[derive(Debug, Clone, Copy)]
pub struct BdyUvTriangle {
    pub p0: Vec3,
    pub p1: Vec3,
    pub p2: Vec3,
    pub uv0: [f32; 2],
    pub uv1: [f32; 2],
    pub uv2: [f32; 2],
}

/// Marker placed on every painted body submesh child so `i82-client` can swap it to a per-vehicle
/// dentable paint material when `paintdmg.tga` impacts occur (R2).
#[derive(Component, Debug, Clone, Copy)]
pub struct VehiclePaintMesh;

/// Every piece of a car's body shell, glass included. Crashes bend it (`0x1011d180`).
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleBodyPanel;

/// Attached to each vehicle root spawned by `spawn_vehicle_with_opts` carrying the original paint
/// texture name and `BDY` triangle/UV lookup table for dynamic `paintdmg.tga` dent stamping (R2).
#[derive(Component, Debug, Clone)]
pub struct VehiclePaintSurface {
    pub paint_name: String,
    pub bdy_triangles: std::sync::Arc<Vec<BdyUvTriangle>>,
    /// RGBA sheet of a detailed car at the shipped size. Dents are stamped on it.
    pub detailed_sheet: Option<std::sync::Arc<Vec<u8>>>,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleCockpitVpit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CockpitLampKind {
    Acid,
    Fire,
    Heat,
    Radar,
    Brake,
    Engine,
    Suspension,
    Transmission,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleCockpitLamp {
    pub kind: CockpitLampKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CockpitGaugeKind {
    Damage,
    Speed,
    Tachometer,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleCockpitGauge {
    pub kind: CockpitGaugeKind,
    pub x_left: f32,
    pub x_right: f32,
    pub last_quant: i16,
}

/// A live part of the dash that cvpitdef.sbx has no node for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CockpitReadoutKind {
    /// Digit of the speed or RPM readout, by power of ten.
    Mph(u32),
    Rpm(u32),
    /// Yellow start of the damage bar.
    Internal,
}

#[derive(Component, Debug, Clone)]
pub struct VehicleCockpitReadout {
    pub kind: CockpitReadoutKind,
    /// Materials for 0 to 9. Empty for the bar.
    pub digits: std::sync::Arc<[Handle<StandardMaterial>]>,
}

/// Screen-left end and width of the dash damage bar.
pub const COCKPIT_BAR_LEFT: f32 = 0.918;
pub const COCKPIT_BAR_WIDTH: f32 = 0.744;

#[derive(Component, Debug, Clone)]
pub struct VehicleCockpitWeaponPanel {
    pub image: Handle<Image>,
    pub last_sig: u64,
}

#[derive(Component, Debug, Clone)]
pub struct VehicleCockpitRadarPanel {
    pub image: Handle<Image>,
}

/// Retail `cvpitdef.sbx` `G_ARROW` (`pvpgarrw.bmp`) 3D dashboard directional chevron indicator.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleCockpitArrow {
    pub base_scale: Vec3,
}

/// Retail `cvpitdef.sbx` `Windshield` (`vp_wndsh.tga` + `splat1.tga` paint splatter, DLL `0x1018cc05`).
#[derive(Component, Debug, Clone)]
pub struct VehicleCockpitWindshield {
    pub image: Handle<Image>,
    pub last_quant: i16,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleExteriorBody;

/// Retail `CAR::Render` (`0x10055ff3..0x10056119` -> `0x10055360`) additive glowing `"BDY"` shell
/// pulsed over `0.8 s` in RGB `(255, 207, 239)` when driving onto a `Regen_Object` pad.
#[derive(Component, Debug, Clone)]
pub struct VehicleRegenGlow {
    pub material: Handle<StandardMaterial>,
    pub light: Entity,
}

/// The body drawn once more, a tenth larger, with sparks over every triangle while a HaVIK dart
/// sticks in the car (0x101af830). Hidden otherwise.
#[derive(Component, Debug, Clone)]
pub struct VehicleShockSkin {
    /// The body's triangles in the car's own space, wound outwards.
    pub faces: Vec<[Vec3; 3]>,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleSteeringWheel {
    pub base_rotation: Quat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandgunSide {
    Left,
    Right,
}

/// Root of one of the two vehicle POV .45 rigs, separate from the exterior body.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehiclePovHandgunRig {
    pub side: HandgunSide,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct FirstPersonPedArm;

/// A weapon that sits on a car and flies off when the car blows up.
#[derive(Component)]
pub struct MountedWeapon;

/// The gun in one of a car's weapon slots, with the time since its last shot.
#[derive(Component, Debug, Clone, Copy)]
pub struct MountedGun {
    pub slot_index: usize,
    pub base_rotation: Quat,
    pub shots: Option<u32>,
    pub since: f32,
}

impl MountedGun {
    pub fn new(slot_index: usize, base_rotation: Quat) -> Self {
        Self {
            slot_index,
            base_rotation,
            shots: None,
            since: f32::INFINITY,
        }
    }
}

/// A piece of such a gun that kicks back (0x101c208e) or turns on its stand (0x100894e7).
#[derive(Component, Debug, Clone)]
pub struct GunPart {
    pub gun: Entity,
    /// From the mount inwards: where each joint sits and how it moves on a shot.
    joints: Vec<(Transform, Option<SbxAnimClip>)>,
    /// The joint the gun turns about, if the piece turns at all.
    pivot: Option<Vec3>,
}

/// The joint a turret turns about: 0x101c8325 takes a name ending in GN. The lost missile
/// launchers number theirs (GSRP11GN1).
fn is_gun(name: &str) -> bool {
    (name
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .to_ascii_uppercase())
    .ends_with("GN")
}

impl GunPart {
    pub(crate) fn new(
        model: &i82_formats::sbx::SbxModel,
        node: usize,
        lod: ModelLod,
        gun: Entity,
    ) -> Option<Self> {
        if !matches!(
            lod,
            ModelLod::WeaponTurret | ModelLod::WeaponTop | ModelLod::WeaponInternal
        ) {
            return None;
        }
        let parents = model.scene_graph_parents();
        let mut joints = Vec::new();
        let mut stand = None;
        let mut next = Some(node);
        while let Some(i) = next.filter(|_| joints.len() < model.nodes.len()) {
            let here = &model.nodes[i];
            if is_gun(&here.name) {
                stand = Some(model.world_transform(i).w_axis.truncate());
            }
            let base =
                model::safe_transform_from_mat4(model::mat4_from_d3d_rows(&here.local_transform));
            let clip = (model::sbx_clips(here, base).into_iter().next())
                .filter(|c| c.positions.len() > 1 || c.rotations.len() > 1);
            joints.push((base, clip));
            next = parents[i].or(here.parent);
        }
        joints.reverse();
        let turns = lod == ModelLod::WeaponTurret;
        // A turret without such a joint turns as a whole; with one, the stand stays put.
        let jointed = (model.nodes.iter().enumerate())
            .any(|(i, n)| is_gun(&n.name) && model::should_render_node(model, i, lod));
        let pivot = stand.or((!jointed).then_some(Vec3::ZERO)).filter(|_| turns);
        (pivot.is_some() || joints.iter().any(|(_, clip)| clip.is_some())).then_some(Self {
            gun,
            joints,
            pivot,
        })
    }

    pub fn recoils(&self) -> bool {
        self.joints.iter().any(|(_, clip)| clip.is_some())
    }

    /// Where the piece sits on its mount `since` seconds after a shot, turned by `turn`.
    pub fn pose(&self, since: f32, turn: Quat) -> Transform {
        let mut at = Mat4::IDENTITY;
        for (base, clip) in &self.joints {
            let local = clip.as_ref().map_or(*base, |clip| {
                let length = model::sbx_clip_duration(clip).max(1e-3);
                model::sample_sbx_clip_clamped(clip, since / length, *base)
            });
            at *= local.to_matrix();
        }
        if let Some(pivot) = self.pivot {
            at = Mat4::from_translation(pivot)
                * Mat4::from_quat(turn)
                * Mat4::from_translation(-pivot)
                * at;
        }
        model::safe_transform_from_mat4(at)
    }
}

/// Root of a mortar SBX rig, parented to the firing vehicle.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleMortar {
    pub slot_index: usize,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleRotorBlade {
    pub speed: f32,
    pub base_rotation: Quat,
}

/// The drill on Rank's car, which turns from the start and for ever (0x1013ebb7).
#[derive(Component, Debug, Clone)]
pub struct VehicleDrill {
    pub holder: Mat4,
    pub base: Transform,
    pub clip: SbxAnimClip,
}

impl VehicleDrill {
    pub fn pose(&self, seconds: f32) -> Transform {
        let local = model::sample_sbx_clip(&self.clip, seconds, self.base);
        model::safe_transform_from_mat4(self.holder * local.to_matrix())
    }
}

/// The turntable of a bunker, or the arms on it that hold the guns. The carriage stands still.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BunkerTurret {
    Turntable,
    Arms,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleRobotFoot;

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleRobotLimb {
    pub phase: f32,
    pub is_left: bool,
    pub is_arm: bool,
    pub base_rotation: Quat,
}

#[derive(Component, Debug, Clone)]
pub struct BreakablePropVisual {
    pub prop_id: u32,
    pub is_window: bool,
    pub geom_file: String,
    pub initial_transform: Transform,
}

/// A team's base, which only stands in Capture the Trout.
#[derive(Component, Debug, Clone, Copy)]
pub struct TroutBaseVisual {
    pub team: u8,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct GatePropVisual {
    pub prop_id: u32,
    pub base_y: f32,
    pub lift_height: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct GateAnimNode {
    pub prop_id: u32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct SwitchAnimNode {
    pub prop_id: u32,
    pub progress: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct TrafficLightVisual {
    pub phase_offset: f32,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct TrafficLightLens {
    pub phase_offset: f32,
    pub signal_state: u8,
}

#[derive(Debug, Clone)]
pub struct SbxAnimClip {
    pub duration: f32,
    pub rotations: Vec<(f32, Quat)>,
    pub positions: Vec<(f32, Vec3)>,
    pub scales: Vec<(f32, Vec3)>,
}

/// Where a figure looks from: the `H_POV` node on its head.
#[derive(Component, Debug, Clone, Copy)]
pub struct SbxEyeSocket {
    pub rig_root: Entity,
}

#[derive(Component, Debug, Clone)]
pub struct SbxAnimatedNode {
    pub rig_root: Entity,
    pub handgun_joint: bool,
    pub neck_joint: bool,
    pub clips: Vec<SbxAnimClip>,
    pub base_transform: Transform,
}

#[derive(Component, Debug, Clone)]
pub struct BunkerVisual {
    pub prop_id: u32,
    pub vdf_file: String,
    pub cdf_file: String,
    pub initial_transform: Transform,
    pub rendered_destroyed: bool,
}

#[derive(Component, Debug, Clone)]
pub struct MissionActorVisual {
    pub name: String,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AmbientPropAnimNode {
    pub clip_index: usize,
}

#[derive(Component, Debug, Clone)]
pub struct SbxUvAnim {
    pub offsets: Vec<(f32, Vec2)>,
    pub material_handle: Handle<StandardMaterial>,
}

#[derive(Component, Debug, Clone, Copy)]
pub struct AnimatedWater {
    pub base_y: f32,
    pub anim_rate: f32,
    pub tidal_rate: f32,
    pub enhanced: bool,
}

/// Terrain blocks `[min_x, min_z, max_x, max_z]` where the water plane is above ground.
/// Most arenas have a water level but no visible water at all.
#[derive(Component, Debug, Clone, Default)]
pub struct WaterBlocks(pub Vec<[f32; 4]>);

impl WaterBlocks {
    /// Whether any open water at height `y` is inside the view and nearer than `max_dist`.
    pub fn in_view(&self, frustum: &Frustum, eye: Vec3, y: f32, max_dist: f32) -> bool {
        self.0.iter().any(|&[x0, z0, x1, z1]| {
            let nearest = Vec2::new(eye.x.clamp(x0, x1), eye.z.clamp(z0, z1));
            nearest.distance_squared(eye.xz()) <= max_dist * max_dist
                && frustum.intersects_obb(
                    &Aabb::from_min_max(Vec3::new(x0, y - 0.1, z0), Vec3::new(x1, y + 0.1, z1)),
                    &bevy::math::Affine3A::IDENTITY,
                    true,
                    false,
                )
        })
    }
}

impl AnimatedWater {
    // 0x100d3b48 retains level. Both rate parsers use the same scratch float
    // (0x100d3b85, 0x100d3ba2). The four objects at 0x100564e8 are wheels.
    // Enhanced-only interpretation: drift in m/s, tide in radians/s with
    // the old 6 cm displacement limit. All retail maps have zero tide.
    pub fn sample(&self, seconds: f32) -> (f32, Vec2) {
        if !self.enhanced {
            return (self.base_y, Vec2::ZERO);
        }
        let y = self.base_y + 0.06 * (seconds * self.tidal_rate).sin();
        let drift = seconds * self.anim_rate / Self::SPAN * self.repeats();
        (y, Vec2::new(drift.rem_euclid(1.0), 0.0))
    }

    pub const SPAN: f32 = 4096.0;

    pub fn repeats(&self) -> f32 {
        if self.enhanced { 96.0 } else { 64.0 }
    }
}

pub fn effective_fog_range(
    world: &i82_formats::ascii::WorldData,
    cfg: &I82RenderConfig,
) -> (f32, f32, f32) {
    let fog = &world.fog;
    let base_clip = world.clipping_plane.max(150.0);
    let base_min = fog.min.max(10.0);
    let base_max = fog.max.max(base_min + 20.0);

    if cfg.authentic_1999_fog {
        (base_min, base_max, base_clip)
    } else {
        let reach = if cfg.long_view { 2.0 } else { 1.0 };
        (
            base_min * cfg.fog_scale * reach,
            base_max * cfg.fog_scale * reach,
            base_clip * cfg.clip_scale * reach,
        )
    }
}

/// Classic fog is flat, so at the sides of a wide picture things show from further away than the
/// fog's end: how much further.
pub(crate) fn side_reach(cfg: &I82RenderConfig) -> f32 {
    if cfg.enhanced_lighting || cfg.hardware_raytracing {
        1.0
    } else {
        1.5
    }
}

/// Culling distance of a mesh that disappears with the fog, kept so a live fog change can redo it.
#[derive(Component, Clone, Copy, Debug)]
pub struct FogCulled {
    distance: f32,
    half_diagonal: f32,
}

/// Hides a mesh once its nearest edge is past `distance`.
pub(crate) fn hidden_beyond(distance: f32, half_diagonal: f32) -> (VisibilityRange, FogCulled) {
    (
        cull_range(distance, half_diagonal),
        FogCulled {
            distance,
            half_diagonal,
        },
    )
}

/// Bevy measures to the center of the bounds, so half their diagonal is added.
fn cull_range(distance: f32, half_diagonal: f32) -> VisibilityRange {
    // Bevy keeps one table row per distinct range, so round up to a few values.
    let end = ((distance + half_diagonal) / 64.0).ceil() * 64.0;
    VisibilityRange {
        start_margin: 0.0..0.0,
        end_margin: end..end,
        use_aabb: true,
    }
}

/// The spawned arena's fog data and the view distance its culling was built for.
#[derive(Resource, Clone, Debug)]
pub struct ArenaFogReach {
    pub world: i82_formats::ascii::WorldData,
    pub far: f32,
}

impl ArenaFogReach {
    pub(crate) fn new(world: &i82_formats::ascii::WorldData, cfg: &I82RenderConfig) -> Self {
        Self {
            world: world.clone(),
            far: Self::far(world, cfg),
        }
    }

    pub(crate) fn far(world: &i82_formats::ascii::WorldData, cfg: &I82RenderConfig) -> f32 {
        let (_, fog_end, clip) = effective_fog_range(world, cfg);
        fog_end.max(clip)
    }
}

/// Redoes culling distances when the fog option changes without an arena reload.
pub(crate) fn follow_fog_option(
    cfg: Res<I82RenderConfig>,
    reach: Option<ResMut<ArenaFogReach>>,
    mut culled: Query<(&mut VisibilityRange, &mut FogCulled)>,
) {
    let Some(mut reach) = reach else {
        return;
    };
    let far = ArenaFogReach::far(&reach.world, &cfg);
    if far == reach.far {
        return;
    }
    let scale = far / reach.far;
    for (mut range, mut cull) in &mut culled {
        cull.distance *= scale;
        *range = cull_range(cull.distance, cull.half_diagonal);
    }
    reach.far = far;
}

pub(crate) fn half_diagonal(positions: impl IntoIterator<Item = [f32; 3]>) -> f32 {
    let (lo, hi) = positions
        .into_iter()
        .map(Vec3::from_array)
        .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), p| {
            (lo.min(p), hi.max(p))
        });
    if lo.cmple(hi).all() {
        lo.distance(hi) * 0.5
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    #[test]
    fn water_counts_as_visible_only_where_terrain_dips_below_it() {
        let mut terrain = rt_bake::test_terrain();
        terrain.tiles[0].heights = vec![100; 9];
        assert!(terrain.blocks_below(0.5).is_empty());
        terrain.tiles[0].heights[4] = 0;
        let water = WaterBlocks(terrain.blocks_below(0.5));
        assert_eq!(water.0, [[0., 0., 64., 64.]]);

        let eye = Vec3::new(32., 5., -40.);
        let looking = |dir: Vec3| {
            let view = Transform::from_translation(eye).looking_to(dir, Vec3::Y);
            PerspectiveProjection::default().compute_frustum(&view.into())
        };
        assert!(water.in_view(&looking(Vec3::Z), eye, 0.5, 200.));
        assert!(!water.in_view(&looking(Vec3::NEG_Z), eye, 0.5, 200.));
        assert!(!water.in_view(&looking(Vec3::Z), eye, 0.5, 30.));
    }

    #[test]
    fn wide_mesh_stays_visible_until_its_near_edge_is_out_of_range() {
        // A 1024 m terrain piece with the camera 10 m outside its corner.
        let half = half_diagonal([[0.0, 0.0, 0.0], [1024.0, 40.0, 1024.0]]);
        let to_center = Vec3::new(-7.0, 0.0, -7.0).distance(Vec3::new(512.0, 20.0, 512.0));
        assert!(cull_range(210.0, half).is_visible_at_all(to_center));
        assert!(cull_range(210.0, half).is_culled(half + 300.0));
        assert_eq!(half_diagonal([]), 0.0);
    }

    #[test]
    fn wave144_water_reflection_material_toggles_mirror_and_matte_modes() {
        let mut mat = StandardMaterial::default();
        apply_water_reflection_material(&mut mat, false, true);
        assert!(mat.perceptual_roughness < 0.10);
        assert!(mat.metallic > 0.70);
        assert!(mat.reflectance > 0.85);

        apply_water_reflection_material(&mut mat, false, false);
        assert!(mat.perceptual_roughness > 0.80);
        assert_eq!(mat.metallic, 0.0);
        assert!(mat.reflectance < 0.20);
    }
}
