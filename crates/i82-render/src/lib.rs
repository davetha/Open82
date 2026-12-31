pub mod model;
pub mod realism;
pub mod rt_bake;
pub mod scene;
pub mod sky;
pub mod terrain;
pub mod texture;
pub mod water;

pub use model::{
    composite_vegas_facade_lightmap, extract_bdy_uv_triangles, raycast_bdy_paint_uv,
    vegas_facade_lightmap,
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

use bevy::light::EnvironmentMapLight;
use bevy::prelude::*;
use serde::Serialize;
use thiserror::Error;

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
    if cfg.enhanced_lighting || cfg.hardware_raytracing || cfg.realism.bits() != 0 {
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

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleBrakeLight;

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleHeadlightFlare;

#[derive(Component, Debug, Clone, Copy)]
pub struct VehiclePoliceLight {
    pub is_red: bool,
}

/// Retail DLL `0x10057668` / `0x10113bba` (R4): single white projected headlight `SpotLight`
/// anchored at the chassis SBX `HLGTL` node origin (`+X` left, `+Z` forward), active on the
/// local player vehicle when `v.headlights_lit()` is true.
#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleHeadlightProjector;

/// Retail camera-facing light flare billboard (DLL `0x100573c5..0x100575ed`, `0x1008c895`).
/// Attached to headlight, brake light, tail light, and police lightbar quads so the client
/// orients them toward the active camera with distance-scaled visibility.
#[derive(Component, Debug, Clone, Copy)]
pub struct BillboardLightFlare {
    pub base_scale: f32,
}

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

/// Attached to each vehicle root spawned by `spawn_vehicle_with_opts` carrying the original paint
/// texture name and `BDY` triangle/UV lookup table for dynamic `paintdmg.tga` dent stamping (R2).
#[derive(Component, Debug, Clone)]
pub struct VehiclePaintSurface {
    pub paint_name: String,
    pub bdy_triangles: std::sync::Arc<Vec<BdyUvTriangle>>,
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

#[derive(Component, Debug, Clone, Copy)]
pub struct VehicleWeaponTurret {
    pub slot_index: usize,
    pub base_rotation: Quat,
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

#[derive(Component, Debug, Clone)]
pub struct SbxAnimatedNode {
    pub rig_root: Entity,
    pub handgun_joint: bool,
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
        (
            base_min * cfg.fog_scale,
            base_max * cfg.fog_scale,
            base_clip * cfg.clip_scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
