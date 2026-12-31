use bevy::asset::{AssetPath, embedded_asset, embedded_path};
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::shader::ShaderRef;

pub const WATER_RENDER_LAYER: usize = 1;

#[derive(Component)]
pub struct WaterReflectionCamera;

#[derive(Resource, Clone)]
pub struct WaterReflectionTarget {
    pub image: Handle<Image>,
}

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct PlanarWaterUniform {
    pub refl_view_proj: Mat4,
    pub uv_scale_offset: Vec4,
    pub tint_alpha: Vec4,
    pub fog_color_start: Vec4,
    pub fog_end_refl_strength: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PlanarWaterMaterial {
    #[uniform(0)]
    pub params: PlanarWaterUniform,
    #[texture(1)]
    #[sampler(2)]
    pub water_texture: Option<Handle<Image>>,
    #[texture(3)]
    #[sampler(4)]
    pub reflection_texture: Option<Handle<Image>>,
}

impl Material for PlanarWaterMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("planar_water.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }

    fn enable_prepass() -> bool {
        false
    }
}

pub struct PlanarWaterPlugin;

impl Plugin for PlanarWaterPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "planar_water.wesl");
        app.add_plugins(MaterialPlugin::<PlanarWaterMaterial>::default());
    }
}

pub const WATER_REFLECTION_WIDTH: u32 = 1024;
pub const WATER_REFLECTION_HEIGHT: u32 = 576;

pub fn create_water_reflection_target(images: &mut Assets<Image>) -> Handle<Image> {
    let size = Extent3d {
        width: WATER_REFLECTION_WIDTH,
        height: WATER_REFLECTION_HEIGHT,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Bgra8UnormSrgb,
        default(),
    );
    image.texture_descriptor.usage =
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    images.add(image)
}

pub fn compute_reflected_camera_transform(main_tf: &GlobalTransform, water_y: f32) -> Transform {
    let pos = main_tf.translation();
    let fwd = main_tf.forward().as_vec3().normalize_or(Vec3::NEG_Z);
    let right = main_tf.right().as_vec3().normalize_or(Vec3::X);

    let refl_pos = Vec3::new(pos.x, 2.0 * water_y - pos.y, pos.z);
    let refl_fwd = Vec3::new(fwd.x, -fwd.y, fwd.z).normalize_or(Vec3::NEG_Z);
    let refl_right = Vec3::new(right.x, -right.y, right.z).normalize_or(Vec3::X);
    let refl_up = refl_right.cross(refl_fwd).normalize_or(Vec3::Y);
    Transform::from_translation(refl_pos).looking_to(refl_fwd, refl_up)
}

pub fn water_surface_render_layers() -> RenderLayers {
    RenderLayers::layer(WATER_RENDER_LAYER)
}

pub fn main_camera_render_layers() -> RenderLayers {
    RenderLayers::from_layers(&[0, WATER_RENDER_LAYER])
}

pub fn reflection_camera_render_layers() -> RenderLayers {
    RenderLayers::layer(0)
}

pub fn spawn_water_reflection_camera(
    commands: &mut Commands,
    target_image: Handle<Image>,
) -> Entity {
    commands
        .spawn((
            WaterReflectionCamera,
            Camera3d::default(),
            Tonemapping::None,
            DebandDither::Disabled,
            Msaa::Off,
            DistanceFog::default(),
            Camera {
                order: -1,
                is_active: false,
                ..default()
            },
            RenderTarget::Image(target_image.into()),
            reflection_camera_render_layers(),
            Projection::Perspective(PerspectiveProjection {
                fov: 65.0_f32.to_radians(),
                near: 0.25,
                far: 4000.0,
                ..default()
            }),
            Transform::IDENTITY,
        ))
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::camera::CameraProjection;

    #[test]
    fn wave146_planar_water_mirror_camera_reflects_point_on_plane_identically() {
        let water_y = 0.5_f32;
        let main =
            Transform::from_xyz(12.0, 8.5, 24.0).looking_at(Vec3::new(12.0, 0.5, -16.0), Vec3::Y);
        let main_gtf = GlobalTransform::from(main);
        let refl = compute_reflected_camera_transform(&main_gtf, water_y);

        assert!((refl.translation.x - 12.0).abs() < 1e-5);
        assert!((refl.translation.y - (2.0 * water_y - 8.5)).abs() < 1e-5);
        assert!((refl.translation.z - 24.0).abs() < 1e-5);

        let proj = PerspectiveProjection {
            fov: 65.0_f32.to_radians(),
            aspect_ratio: 16.0 / 9.0,
            near: 0.2,
            far: 4000.0,
            ..default()
        };
        let p_mat = proj.get_clip_from_view();
        let main_vp = p_mat * main.to_matrix().inverse();
        let refl_vp = p_mat * refl.to_matrix().inverse();

        let p_water = Vec3::new(15.0, water_y, -4.0);
        let mc = main_vp * p_water.extend(1.0);
        let rc = refl_vp * p_water.extend(1.0);
        let m_ndc = mc.truncate() / mc.w;
        let r_ndc = rc.truncate() / rc.w;
        assert!(
            (m_ndc.x - r_ndc.x).abs() < 1e-4,
            "horizontal NDC must match: {m_ndc} vs {r_ndc}"
        );
        assert!(
            (m_ndc.y + r_ndc.y).abs() < 1e-4,
            "vertical NDC must mirror cleanly: {m_ndc} vs {r_ndc}"
        );
    }
}
