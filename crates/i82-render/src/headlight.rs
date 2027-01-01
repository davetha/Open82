//! The original's headlight falls off gently and ignores how the surface faces. Bevy's spot light
//! gives a white patch at the bumper and darkness beyond it, so its shader gets a special case.
//! The second patch here mends Bevy's clear coat.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy::shader::{Shader, Source};

/// 60 m (0x10113bba). The extra half millimetre marks the beam for the shader.
pub const BEAM_RANGE: f32 = 60.0005;
/// Lumens of a fully lit beam. The shader only looks at the fraction of this.
pub const BEAM_INTENSITY: f32 = 2_800_000.0;

const SPOT_RETURN: &str = "return point_light * spot_attenuation * texture_sample;";

/// Bevy 0.20.1 leaves the clear coat without a normal when ambient occlusion brings the normal
/// prepass. Car paint and wet rock then mirrored all light, as if seen edge-on.
const PREPASS_NORMAL: &str = "pbr_input.N = prepass_utils::prepass_normal(in.position, 0u);";

fn with_coat_normal(source: &str) -> Option<String> {
    let both = format!(
        "{{ {PREPASS_NORMAL} pbr_input.clearcoat_N = normalize(pbr_input.world_normal); }}"
    );
    (source.matches(PREPASS_NORMAL).count() == 1).then(|| source.replace(PREPASS_NORMAL, &both))
}

pub struct HeadlightPlugin;

impl Plugin for HeadlightPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreUpdate, patch_bevy_shaders);
    }
}

fn patch_bevy_shaders(
    mut events: MessageReader<AssetEvent<Shader>>,
    mut shaders: ResMut<Assets<Shader>>,
) {
    for event in events.read() {
        let AssetEvent::Added { id } = event else {
            continue;
        };
        let patched = shaders.get(*id).and_then(|s| {
            let source = s.source.as_str();
            if s.path.ends_with("pbr_lighting.wesl") {
                Some(with_beam(source))
            } else if s.path.ends_with("pbr_fragment.wesl") {
                Some(with_coat_normal(source))
            } else {
                None
            }
        });
        match patched {
            Some(Some(source)) => {
                if let Some(mut shader) = shaders.get_mut(*id) {
                    shader.source = Source::Wesl(Cow::Owned(source));
                }
            }
            Some(None) => error!("A Bevy shader changed: headlights or car paint look wrong"),
            None => {}
        }
    }
}

/// 0x10113b60: `0.5 * (1 - d²/R²)`, added to the vertex light before the picture is applied.
/// That sum was made in gamma space. The gain is taken from a dim 0.2, a usual night level.
fn with_beam(source: &str) -> Option<String> {
    let full = BEAM_INTENSITY / (4.0 * std::f32::consts::PI);
    let mark = 1.0 / (BEAM_RANGE * BEAM_RANGE);
    let beam = format!(
        "if abs((*light).color_inverse_square_range.w - {mark:e}) < 1e-9 {{
        let reach = saturate(1.0 - dot(light_to_frag, light_to_frag) * {mark:e});
        return (*input).diffuse_color * (*light).color_inverse_square_range.rgb / {full:.1}
            * (pow(0.2 + 0.5 * reach, 2.2) - pow(0.2, 2.2)) * spot_attenuation / view_bindings::view.exposure;
    }}
    {SPOT_RETURN}"
    );
    (source.matches(SPOT_RETURN).count() == 1).then(|| source.replace(SPOT_RETURN, &beam))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clear_coat_gets_a_normal() {
        let fixed = with_coat_normal(&format!("@if(X)\n{PREPASS_NORMAL}\n@else")).unwrap();
        assert!(fixed.contains("{ pbr_input.N") && fixed.contains("clearcoat_N = normalize"));
        assert!(with_coat_normal("something else").is_none());
    }

    #[test]
    fn bevy_still_has_the_line_the_beam_replaces() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.init_asset::<Shader>();
        let shader =
            Shader::from_wesl(format!("fn f() {{ {SPOT_RETURN} }}"), "x/pbr_lighting.wesl");
        let handle = app.world_mut().resource_mut::<Assets<Shader>>().add(shader);
        app.add_plugins(HeadlightPlugin);
        app.update();
        app.update();
        let shaders = app.world().resource::<Assets<Shader>>();
        assert!(
            shaders
                .get(&handle)
                .unwrap()
                .source
                .as_str()
                .contains("reach")
        );
    }
}
