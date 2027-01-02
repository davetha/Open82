//! The original's headlight falls off gently and ignores how the surface faces. Bevy's spot light
//! gives a white patch at the bumper and darkness beyond it, so its shader gets a special case.
//! The other patches mend Bevy's clear coat and bring back the 1999 sunlight and fog.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy::shader::{Shader, Source};

/// 60 m (0x10113bba). The extra half millimetre marks the beam for the shader.
pub const BEAM_RANGE: f32 = 60.0005;
/// Lumens of a fully lit beam. The shader only looks at the fraction of this.
pub const BEAM_INTENSITY: f32 = 2_800_000.0;

/// Shadow bias of a sun that lights like the original. That sun casts no shadow maps, so the
/// number is free to tell the shader.
pub const RETAIL_SUN_MARK: f32 = -1982.0;
/// Illuminance that lights a surface facing such a sun fully, at Bevy's default exposure.
pub const RETAIL_FULL_SUN: f32 = std::f32::consts::PI * RETAIL_FULL_AMBIENT;
/// Ambient light that shows a picture as it is, at the same exposure.
pub const RETAIL_FULL_AMBIENT: f32 = 998.0;
/// Fog exponent that measures fog along the view direction like the original (0x1016a081),
/// instead of in a sphere around the camera.
pub const FLAT_FOG_MARK: f32 = -1.0;

const SUN_DIRECTION: &str = "let L = (*light).direction_to_light.xyz;
    var derived_input = derive_lighting_input(N, V, L);";
const FOG_DISTANCE: &str = "let distance = length(view_to_world);";

/// Strength of a retail sun or ambient light whose screen value is this. The original adds its
/// lights and multiplies them with the picture in screen values (0x10117510, 0x10176745); start
/// of t04 and a picture of that place from 1999 agree.
pub fn retail_level(screen: f32) -> f32 {
    screen.clamp(0.0, 1.0).powf(SCREEN_GAMMA)
}

pub const SCREEN_GAMMA: f32 = 2.2;

/// 0x1011097c: the square of the cosine, with no shine.
fn with_retail_sun(source: &str) -> Option<String> {
    let mark = RETAIL_SUN_MARK * 0.5;
    let sun = format!(
        "if (*light).shadow_depth_bias < {mark:.1} {{
        return (*input).diffuse_color * {RETAIL_FULL_AMBIENT:.1}
            * (pow(retail_light(N), vec3({SCREEN_GAMMA})) - pow(retail_ambient(), vec3({SCREEN_GAMMA})));
    }}
    {SUN_DIRECTION}"
    );
    let sums = format!(
        "
fn retail_lit() -> bool {{
    return view_bindings::lights.directional_lights[0].shadow_depth_bias < {mark:.1};
}}

fn retail_ambient() -> vec3<f32> {{
    let level = view_bindings::lights.ambient_color.rgb / {RETAIL_FULL_AMBIENT:.1};
    return pow(saturate(level), vec3(1.0 / {SCREEN_GAMMA}));
}}

fn retail_light(N: vec3<f32>) -> vec3<f32> {{
    let sun = &view_bindings::lights.directional_lights[0];
    let facing = saturate(dot(N, (*sun).direction_to_light.xyz));
    let level = pow(saturate((*sun).color.rgb / {RETAIL_FULL_SUN:.1}), vec3(1.0 / {SCREEN_GAMMA}));
    return saturate(retail_ambient() + level * facing * facing);
}}
"
    );
    (source.matches(SUN_DIRECTION).count() == 1)
        .then(|| source.replace(SUN_DIRECTION, &sun) + &sums)
}

const AMBIENT_DIFFUSE: &str =
    "let diffuse_ambient = EnvBRDFApprox(diffuse_color, F_AB(1.0, NdotV));";

/// Bevy lets through 45 % of the ambient light. The original shows all of it.
fn with_retail_ambient(source: &str) -> Option<String> {
    let whole = format!(
        "let retail = lights.directional_lights[0].shadow_depth_bias < {:.1};
    let diffuse_ambient = select(EnvBRDFApprox(diffuse_color, F_AB(1.0, NdotV)), diffuse_color, retail);",
        RETAIL_SUN_MARK * 0.5
    );
    (source.matches(AMBIENT_DIFFUSE).count() == 1).then(|| source.replace(AMBIENT_DIFFUSE, &whole))
}

const METAL_DIFFUSE: &str = "    let diffuse_color = calculate_diffuse_color(
        output_color.rgb,
        metallic,";

/// Bevy darkens what shines like metal. The original only adds the mirrored sky (0x10131e00).
fn with_retail_paint(source: &str) -> Option<String> {
    let full = format!(
        "    let retail = view_bindings::lights.directional_lights[0].shadow_depth_bias < {:.1};
    let diffuse_color = calculate_diffuse_color(
        output_color.rgb,
        select(metallic, 0.0, retail),",
        RETAIL_SUN_MARK * 0.5
    );
    (source.matches(METAL_DIFFUSE).count() == 1).then(|| source.replace(METAL_DIFFUSE, &full))
}

fn with_flat_fog(source: &str) -> Option<String> {
    let flat = "let distance = select(
        length(view_to_world),
        -view_transformations::position_world_to_view(fragment_world_position).z,
        fog_params.directional_light_exponent < 0.0,
    );";
    (source.matches(FOG_DISTANCE).count() == 1).then(|| source.replace(FOG_DISTANCE, flat))
}

const FOG_RAMP: &str = "fog_color.a *= 1.0 - clamp((end - distance) / (end - start), 0.0, 1.0);";

/// The original's fog mixes the colours on the screen (0x1016a976), not the light behind them.
fn with_screen_fog(source: &str) -> Option<String> {
    let mixed = format!(
        "{FOG_RAMP}
    if (fog_params.directional_light_exponent < 0.0) {{
        let seen = pow(max(input_color.rgb, vec3(0.0)), vec3(1.0 / 2.2));
        let fog = pow(max(fog_color.rgb, vec3(0.0)), vec3(1.0 / 2.2));
        return vec4<f32>(pow(mix(seen, fog, fog_color.a), vec3(2.2)), input_color.a);
    }}"
    );
    (source.matches(FOG_RAMP).count() == 1).then(|| source.replace(FOG_RAMP, &mixed))
}

/// `PointLight::radius` of a lamp that lights like the original, and how bright it is at most.
pub const RETAIL_LAMP_MARK: f32 = -1.0;
pub const RETAIL_LAMP_INTENSITY: f32 = 4.0 * std::f32::consts::PI * 1000.0;

const LAMP_START: &str = "let light_to_frag = (*light).position_radius.xyz - P;
    let L = normalize(light_to_frag);";

/// 0x10111e85: a lamp adds half its colour times `1 - d²/r²`, whichever way the surface faces.
fn with_retail_lamps(source: &str) -> Option<String> {
    let lamp = format!(
        "if (*light).position_radius.w < 0.0 {{
        let away = (*light).position_radius.xyz - P;
        let reach = saturate(1.0 - dot(away, away) * (*light).color_inverse_square_range.w);
        let level = pow((*light).color_inverse_square_range.rgb / 1000.0, vec3(1.0 / {SCREEN_GAMMA}));
        return diffuse_color * retail_more(N, level * 0.5 * reach) / view_bindings::view.exposure;
    }}
    {LAMP_START}"
    );
    // All lights of a place are added up before the picture is applied, so each needs the others.
    let sum = format!(
        "
var<private> retail_sum: vec3<f32> = vec3<f32>(0.0);

fn retail_more(N: vec3<f32>, more: vec3<f32>) -> vec3<f32> {{
    let base = select(vec3(0.2), retail_light(N), retail_lit());
    let before = saturate(base + retail_sum);
    retail_sum += more;
    return pow(saturate(base + retail_sum), vec3({SCREEN_GAMMA})) - pow(before, vec3({SCREEN_GAMMA}));
}}
"
    );
    (source.matches(LAMP_START).count() == 1).then(|| source.replace(LAMP_START, &lamp) + &sum)
}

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
                Some(
                    with_beam(source)
                        .and_then(|s| with_retail_sun(&s))
                        .and_then(|s| with_retail_lamps(&s)),
                )
            } else if s.path.ends_with("pbr_ambient.wesl") {
                Some(with_retail_ambient(source))
            } else if s.path.ends_with("pbr_functions.wesl") {
                Some(with_flat_fog(source).and_then(|s| with_retail_paint(&s)))
            } else if s.path.ends_with("render/fog.wesl") {
                Some(with_screen_fog(source))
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
            Some(None) => {
                error!("A Bevy shader changed: headlights, sun, fog or car paint look wrong")
            }
            None => {}
        }
    }
}

/// 0x10113b60: `0.5 * (1 - d²/R²)`, fading evenly over the edge of the cone (0x10115224), added to the vertex light before the picture is applied.
/// That sum was made in screen values. Lights of the new presets count as a dim 0.2.
fn with_beam(source: &str) -> Option<String> {
    let full = BEAM_INTENSITY / (4.0 * std::f32::consts::PI);
    let mark = 1.0 / (BEAM_RANGE * BEAM_RANGE);
    let beam = format!(
        "if abs((*light).color_inverse_square_range.w - {mark:e}) < 1e-9 {{
        let reach = saturate(1.0 - dot(light_to_frag, light_to_frag) * {mark:e});
        let level = pow((*light).color_inverse_square_range.rgb / {full:.1}, vec3(1.0 / {SCREEN_GAMMA}));
        return (*input).diffuse_color * retail_more((*input).layers[LAYER_BASE].N, level * 0.5 * reach * attenuation)
            / view_bindings::view.exposure;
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
    fn the_sun_and_fog_lines_are_replaced_once() {
        let sun = with_retail_sun(&format!("a {SUN_DIRECTION} b")).unwrap();
        assert!(sun.contains("facing * facing") && sun.contains("< -991.0"));
        let ambient = with_retail_ambient(AMBIENT_DIFFUSE).unwrap();
        assert!(ambient.contains("diffuse_color, retail)") && ambient.contains("< -991.0"));
        let paint = with_retail_paint(METAL_DIFFUSE).unwrap();
        assert!(paint.contains("select(metallic, 0.0, retail)") && paint.contains("< -991.0"));
        assert!(with_flat_fog(&format!("{FOG_DISTANCE}{FOG_DISTANCE}")).is_none());
        let fog = with_screen_fog(&format!("a {FOG_RAMP} b")).unwrap();
        assert!(fog.contains(FOG_RAMP) && fog.contains("mix(seen, fog, fog_color.a)"));
        assert!(with_screen_fog("something else").is_none());
        assert!(
            with_flat_fog(FOG_DISTANCE)
                .unwrap()
                .contains("position_world_to_view")
        );
    }

    #[test]
    fn bevy_still_has_the_line_the_beam_replaces() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()));
        app.init_asset::<Shader>();
        let shader = Shader::from_wesl(
            format!("fn f() {{ {SUN_DIRECTION} {LAMP_START} {SPOT_RETURN} }}"),
            "x/pbr_lighting.wesl",
        );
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
