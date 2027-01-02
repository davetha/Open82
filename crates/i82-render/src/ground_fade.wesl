import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

@if(DISTANCE_FOG)
import bevy_pbr::render::mesh_view_bindings::fog;

struct GroundFade {
    // x = clip plane, y = fade width, both as multiples of the fog end distance.
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ground: GroundFade;

// Along the view direction where the fog is measured that way (headlight.rs).
@if(DISTANCE_FOG)
fn reach(at: vec3<f32>) -> f32 {
    let depth = -(view.view_from_world * vec4<f32>(at, 1.0)).z;
    return select(distance(at, view.world_position.xyz), depth, fog.directional_light_exponent < 0.0);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, apply_pbr_lighting(pbr_input));
@if(DISTANCE_FOG)
    out.color.a = clamp(
        (ground.params.x - reach(in.world_position.xyz) / fog.be.y)
            / ground.params.y,
        0.0,
        1.0,
    );
    return out;
}
