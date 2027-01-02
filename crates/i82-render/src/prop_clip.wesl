import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing};
import bevy_pbr::render::pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT;

@if(DISTANCE_FOG)
import bevy_pbr::render::mesh_view_bindings::fog;

struct GroundFade {
    // x = clip plane as a multiple of the fog end distance. With z = 1, x and y are meters: the
    // end, and how long it takes to get there.
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> edge: GroundFade;

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    // Must leave out the same dots as prop_clip_prepass.wesl.
    if edge.params.z > 0.0 {
        let far = distance(in.world_position.xyz, view.world_position.xyz);
        let dots = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2(0.06711056, 0.00583715))));
        if (edge.params.x - far) / edge.params.y <= dots {
            discard;
        }
    }
@if(DISTANCE_FOG) {
    // Along the view direction where the fog is measured that way (headlight.rs).
    let at = in.world_position.xyz;
    let depth = -(view.view_from_world * vec4<f32>(at, 1.0)).z;
    let reach = select(distance(at, view.world_position.xyz), depth, fog.directional_light_exponent < 0.0);
    if edge.params.z == 0.0 && reach > edge.params.x * fog.be.y {
        discard;
    }
}
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    var out: FragmentOutput;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
