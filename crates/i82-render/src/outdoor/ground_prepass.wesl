import bevy_pbr::prepass::io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::view;
@if(PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;
@if(PREPASS_FRAGMENT && MOTION_VECTOR_PREPASS)
import bevy_pbr::render::pbr_prepass_functions::calculate_motion_vector;

@if(MAY_DISCARD)
struct GroundParams {
    span: vec4<f32>,
    look: vec4<f32>,
    tint: vec4<f32>,
    finish: vec4<f32>,
    edge: vec4<f32>,
}

@if(MAY_DISCARD)
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ground: GroundParams;

fn hash2(p: vec2<f32>) -> f32 {
    var q = fract(vec3(p.xyx) * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash2(i), hash2(i + vec2(1.0, 0.0)), u.x),
        mix(hash2(i + vec2(0.0, 1.0)), hash2(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

// Must cut the same holes as ground.wesl.
fn cut(in: VertexOutput) {
// The sun's shadow view is flat and keeps all.
@if(MAY_DISCARD) {
    if ground.edge.y > 0.0 && view.clip_from_view[3].w < 0.5 {
        let dots = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2(0.06711056, 0.00583715))));
        if (ground.edge.x - distance(in.world_position.xyz, view.world_position.xyz)) / ground.edge.y <= dots {
            discard;
        }
    }
}
@if(MAY_DISCARD && VERTEX_UVS_A) {
    let at = in.world_position.xz;
    let inside = min(in.uv.x, 1.0 - in.uv.x) * ground.tint.w;
    let line = vnoise(at * 0.7) * 0.6 + vnoise(at * 3.1) * 0.25 + vnoise(at * 13.0) * 0.15;
    if ground.tint.w > 0.0 && inside < line * ground.finish.w {
        discard;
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
