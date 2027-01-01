import bevy_pbr::prepass::io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
import bevy_pbr::render::pbr_prepass_functions::prepass_sample_color_and_alpha_discard;
@if(PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(PREPASS_FRAGMENT && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions::calculate_motion_vector;

@if(MAY_DISCARD)
struct GroundFade {
    params: vec4<f32>,
}

@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> edge: GroundFade;

// Must leave out the same dots as prop_clip.wesl. The sun's shadow view is flat and keeps all.
fn cut(in: VertexOutput) {
    prepass_sample_color_and_alpha_discard(in);
@if(MAY_DISCARD) {
    if edge.params.z > 0.0 && view.clip_from_view[3].w < 0.5 {
        let far = distance(in.world_position.xyz, view.world_position.xyz);
        let dots = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2(0.06711056, 0.00583715))));
        if (edge.params.x - far) / edge.params.y <= dots {
            discard;
        }
    }
}
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    cut(in);
    var out: FragmentOutput;
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
@if(NORMAL_PREPASS)
    out.normal = vec4(normalize(in.world_normal) * 0.5 + 0.5, 1.0);
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = calculate_motion_vector(in.world_position, in.previous_world_position);
    return out;
}

@if(!PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) {
    cut(in);
}
