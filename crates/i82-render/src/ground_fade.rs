//! Retail draws terrain and roads with an alpha ramp over the last tile before the clip
//! plane, so distant hills dissolve into the sky instead of ending as fog-coloured slabs.

use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use i82_formats::ascii::WorldData;

use crate::{ArenaFogReach, I82RenderConfig, follow_fog_option};

/// Width of the ramp in meters (one terrain tile), measured from the live game.
const FADE_WIDTH: f32 = 32.0;

/// The ground blends but still writes depth, so it goes before every other transparent.
const TERRAIN_SORT_BIAS: f32 = -40_000.0;
const ROAD_SORT_BIAS: f32 = -30_000.0;

/// Tags a terrain or road mesh whose material becomes a [`FadingGroundMaterial`], or whose
/// Enhanced material dissolves at the same place.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct FadingGround {
    fade: GroundFade,
    sort_bias: f32,
}

impl FadingGround {
    /// `None` where something else hides the edge. Enhanced ground is solid, so it dissolves
    /// in a fine pattern instead of blending.
    pub(crate) fn for_arena(world: &WorldData, cfg: &I82RenderConfig) -> Option<Self> {
        if cfg.hardware_raytracing || cfg.realism.real_sky {
            return None;
        }
        // Blended ground cannot carry reflections.
        if crate::night::Pavement::for_arena(cfg, world) == Some(crate::night::Pavement::Wet) {
            return None;
        }
        let (_, fog_end, clip) = crate::effective_fog_range(world, cfg);
        let scale = clip / world.clipping_plane.max(150.0);
        let solid = cfg.enhanced_lighting || cfg.realism.aerial_haze;
        let [r, g, b, _] = world.fog.color_rgba;
        let bright = crate::realism::AerialHaze::is_daylit(Color::srgb_u8(r, g, b));
        // Bright haze thickens slowly and needs the whole draw distance to close.
        let end = if cfg.realism.aerial_haze && bright {
            fog_end.max(clip) * cfg.realism.reach()
        } else if world.fog.intensity < 1.0 {
            clip
        } else {
            // Past full fog it is a flat slab in front of the painted sky.
            clip.min(fog_end)
        };
        Some(Self {
            fade: GroundFade {
                params: if solid {
                    // Dots show more than a blend does, so they get half the room.
                    Vec4::new(end, FADE_WIDTH * 0.5 * scale, 1.0, 0.0)
                } else {
                    Vec4::new(clip / fog_end, FADE_WIDTH * scale / fog_end, 0.0, 0.0)
                },
            },
            sort_bias: TERRAIN_SORT_BIAS,
        })
    }

    /// Where solid ground dissolves: meters to its end, and how long it takes.
    pub(crate) fn solid_edge(self) -> Option<Vec4> {
        (self.fade.params.z > 0.0).then_some(self.fade.params)
    }

    pub(crate) fn road(self) -> Self {
        Self {
            sort_bias: ROAD_SORT_BIAS,
            ..self
        }
    }
}

/// Distances are multiples of the camera's fog end, so live fog changes carry over, or plain
/// meters where z is 1.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
struct GroundFade {
    params: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GroundFadeExtension {
    #[uniform(100)]
    fade: GroundFade,
}

pub type FadingGroundMaterial = ExtendedMaterial<StandardMaterial, GroundFadeExtension>;

impl MaterialExtension for GroundFadeExtension {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("ground_fade.wesl")).with_source("embedded"),
        )
    }

    fn enable_prepass() -> bool {
        false
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(true);
            // `depth_bias` is only used for draw order here.
            depth.bias.constant = 0;
        }
        Ok(())
    }
}

/// Tags scenery that is cut off at the clip plane. Batches are long and would otherwise
/// stand behind the fog as flat fog-coloured shapes in front of the sky.
#[derive(Component, Clone, Copy, Debug)]
pub struct ClippedProp;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PropClipExtension {
    #[uniform(100)]
    fade: GroundFade,
}

pub type ClippedPropMaterial = ExtendedMaterial<StandardMaterial, PropClipExtension>;

impl MaterialExtension for PropClipExtension {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("prop_clip.wesl")).with_source("embedded"),
        )
    }

    fn prepass_fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("prop_clip_prepass.wesl"))
                .with_source("embedded"),
        )
    }
}

pub struct GroundFadePlugin;

impl Plugin for GroundFadePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "ground_fade.wesl");
        embedded_asset!(app, "prop_clip.wesl");
        embedded_asset!(app, "prop_clip_prepass.wesl");
        app.add_plugins(MaterialPlugin::<FadingGroundMaterial>::default())
            .add_plugins(MaterialPlugin::<ClippedPropMaterial>::default())
            .add_systems(
                PostUpdate,
                (
                    refit_ground_fade,
                    follow_fog_option,
                    swap_ground_materials,
                    swap_prop_materials,
                )
                    .chain(),
            );
    }
}

/// Runs before [`follow_fog_option`] marks the new fog mode as applied.
fn refit_ground_fade(
    cfg: Res<I82RenderConfig>,
    reach: Option<Res<ArenaFogReach>>,
    mut ground: Query<&mut FadingGround>,
    mut fading: ResMut<Assets<FadingGroundMaterial>>,
    mut clipped: ResMut<Assets<ClippedPropMaterial>>,
    grounds: Option<ResMut<Assets<crate::outdoor::surface::GroundMaterial>>>,
) {
    let Some(fresh) = reach
        .filter(|r| r.far != ArenaFogReach::far(&r.world, &cfg))
        .and_then(|r| FadingGround::for_arena(&r.world, &cfg))
    else {
        return;
    };
    for mut tag in &mut ground {
        tag.fade = fresh.fade;
    }
    for (_, material) in fading.iter_mut() {
        material.extension.fade = fresh.fade;
    }
    for (_, material) in clipped.iter_mut() {
        material.extension.fade = fresh.fade;
    }
    if let (Some(mut grounds), Some(edge)) = (grounds, fresh.solid_edge()) {
        for (_, material) in grounds.iter_mut() {
            material.extension.set_edge(edge);
        }
    }
}

fn clipped_material(base: &StandardMaterial, fade: GroundFade) -> ClippedPropMaterial {
    let mut base = base.clone();
    // The depth pass only runs a shader, and so only leaves out the same dots, for cut-outs.
    if fade.params.z > 0.0 && base.alpha_mode == AlphaMode::Opaque {
        base.alpha_mode = AlphaMode::Mask(0.0);
    }
    ExtendedMaterial {
        base,
        extension: PropClipExtension { fade },
    }
}

/// Props keep their plain material wherever the ground does not end at the clip plane.
fn swap_prop_materials(
    mut commands: Commands,
    cfg: Res<I82RenderConfig>,
    reach: Option<Res<ArenaFogReach>>,
    props: Query<(Entity, &MeshMaterial3d<StandardMaterial>), With<ClippedProp>>,
    standard: Res<Assets<StandardMaterial>>,
    mut clipped: ResMut<Assets<ClippedPropMaterial>>,
) {
    if props.is_empty() {
        return;
    }
    let Some(fade) = reach.and_then(|r| FadingGround::for_arena(&r.world, &cfg)) else {
        return;
    };
    let mut made: HashMap<AssetId<StandardMaterial>, Handle<ClippedPropMaterial>> =
        HashMap::default();
    for (entity, material) in &props {
        let Some(base) = standard.get(&material.0) else {
            continue;
        };
        let handle = made
            .entry(material.0.id())
            .or_insert_with(|| clipped.add(clipped_material(base, fade.fade)));
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle.clone()));
    }
}

fn swap_ground_materials(
    mut commands: Commands,
    ground: Query<
        (Entity, &FadingGround, &MeshMaterial3d<StandardMaterial>),
        // Those get the edge with their own material.
        Without<crate::outdoor::surface::PendingGround>,
    >,
    standard: Res<Assets<StandardMaterial>>,
    mut fading: ResMut<Assets<FadingGroundMaterial>>,
    mut clipped: ResMut<Assets<ClippedPropMaterial>>,
) {
    let mut made: HashMap<(AssetId<StandardMaterial>, u32), Handle<FadingGroundMaterial>> =
        HashMap::default();
    let mut solid: HashMap<AssetId<StandardMaterial>, Handle<ClippedPropMaterial>> =
        HashMap::default();
    for (entity, ground, material) in &ground {
        let Some(base) = standard.get(&material.0) else {
            continue;
        };
        if ground.solid_edge().is_some() {
            let handle = solid
                .entry(material.0.id())
                .or_insert_with(|| clipped.add(clipped_material(base, ground.fade)));
            commands
                .entity(entity)
                .remove::<MeshMaterial3d<StandardMaterial>>()
                .insert(MeshMaterial3d(handle.clone()));
            continue;
        }
        let handle = made
            .entry((material.0.id(), ground.sort_bias.to_bits()))
            .or_insert_with(|| {
                fading.add(ExtendedMaterial {
                    base: StandardMaterial {
                        alpha_mode: AlphaMode::Blend,
                        depth_bias: ground.sort_bias,
                        ..base.clone()
                    },
                    extension: GroundFadeExtension { fade: ground.fade },
                })
            });
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::visibility::VisibilityRange;

    #[test]
    fn a_live_fog_change_rescales_culling_and_fade() {
        let mut world = WorldData::default();
        world.clipping_plane = 200.0;
        world.fog.max = 195.0;
        let cfg = I82RenderConfig {
            authentic_1999_fog: false,
            ..default()
        };
        let fade = FadingGround::for_arena(&world, &cfg).unwrap();
        let mut app = App::new();
        app.init_resource::<Assets<FadingGroundMaterial>>()
            .init_resource::<Assets<ClippedPropMaterial>>()
            .insert_resource(ArenaFogReach::new(&world, &cfg))
            .insert_resource(I82RenderConfig {
                authentic_1999_fog: true,
                ..cfg.clone()
            })
            .add_systems(Update, (refit_ground_fade, follow_fog_option).chain());
        let chunk = app
            .world_mut()
            .spawn((crate::hidden_beyond(700.0, 0.0), fade))
            .id();
        app.update();
        app.update();
        let range = app.world().get::<VisibilityRange>(chunk).unwrap();
        assert_eq!(range.end_margin.end, 256.0);
        let authentic = app.world().resource::<I82RenderConfig>();
        assert_eq!(
            app.world().get::<FadingGround>(chunk).copied(),
            FadingGround::for_arena(&world, authentic)
        );

        // The longer view doubles the extended one, and changes nothing under 1999 fog.
        app.world_mut().resource_mut::<I82RenderConfig>().long_view = true;
        app.update();
        let end = |app: &App| {
            let range = app.world().get::<VisibilityRange>(chunk).unwrap();
            range.end_margin.end
        };
        assert_eq!(end(&app), 256.0);
        app.world_mut()
            .resource_mut::<I82RenderConfig>()
            .authentic_1999_fog = false;
        app.update();
        assert_eq!(end(&app), 1408.0);
    }

    #[test]
    fn classic_ground_fades_over_the_last_tile_before_the_clip_plane() {
        let mut world = WorldData::default();
        world.clipping_plane = 200.0;
        world.fog.min = 145.0;
        world.fog.max = 195.0;
        let mut cfg = I82RenderConfig {
            authentic_1999_fog: true,
            ..default()
        };
        let p = FadingGround::for_arena(&world, &cfg).unwrap().fade.params;
        let alpha = |d: f32| ((p.x - d / 195.0) / p.y).clamp(0.0, 1.0);
        assert_eq!(alpha(160.0), 1.0);
        assert!((alpha(184.0) - 0.5).abs() < 1e-3);
        assert!(alpha(200.0) < 1e-3);

        // Enhanced ground dissolves over the same meters.
        assert_eq!(
            FadingGround::for_arena(&world, &cfg).unwrap().solid_edge(),
            None
        );
        cfg.enhanced_lighting = true;
        let edge = FadingGround::for_arena(&world, &cfg).unwrap().solid_edge();
        // ... but is gone where the fog is complete.
        assert_eq!(edge, Some(Vec4::new(195.0, 16.0, 1.0, 0.0)));
        cfg.realism.real_sky = true;
        assert_eq!(FadingGround::for_arena(&world, &cfg), None);
    }
}
