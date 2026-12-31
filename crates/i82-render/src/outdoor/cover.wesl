import bevy_pbr::render::mesh_functions;
import bevy_pbr::render::view_transformations::position_world_to_clip;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@if(PREPASS_PIPELINE)
import bevy_render::globals::Globals;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{Vertex, VertexOutput, decompress_vertex};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::mesh_view_bindings::globals;

// Bevy's prepass view layout has this buffer but its shaders do not declare it.
@if(PREPASS_PIPELINE)
@group(0) @binding(1) var<uniform> globals: Globals;

struct CoverParams {
    // xyz = the driver's eye, w = distance where plants have shrunk to nothing
    focus: vec4<f32>,
    // xy = wind direction, z = strength
    wind: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> cover: CoverParams;

// `stem` leads from the vertex to the plant's root. Its w says how far the vertex sways.
fn place(p: vec3<f32>, stem: vec4<f32>, time: f32) -> vec3<f32> {
    let root = p + stem.xyz;
    let near = 1.0 - smoothstep(0.62, 1.0, distance(root, cover.focus.xyz) / cover.focus.w);
    let gust = sin(time * 1.3 - dot(root.xz, cover.wind.xy) * 0.35) * 0.5 + 0.6;
    let flutter = sin(time * 5.1 + root.x * 3.7 + root.z * 5.3) * 0.25;
    let sway = cover.wind.xy * (stem.w * cover.wind.z * (gust + flutter));
    return root - stem.xyz * near + vec3(sway.x, 0.0, sway.y) * near;
}

@vertex
fn vertex(raw: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let vertex = decompress_vertex(raw, raw.instance_index);
    // Depth-only passes strip normals and tangents, so the stem travels as texture coordinates.
    let stem = vec4(vertex.uv.x, vertex.uv_b.x, vertex.uv.y, vertex.uv_b.y);
    let world_from_local = mesh_functions::get_world_from_local(raw.instance_index);
    let still = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    out.world_position = vec4(place(still.xyz, stem, globals.time), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
@if(PREPASS_PIPELINE && UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(!PREPASS_PIPELINE || NORMAL_PREPASS_OR_DEFERRED_PREPASS)
    out.world_normal = vertex.normal;
    out.uv = vertex.uv;
    out.uv_b = vertex.uv_b;
    out.color = vertex.color;
@if(PREPASS_PIPELINE && MOTION_VECTOR_PREPASS)
    out.previous_world_position = vec4(place(still.xyz, stem, globals.time - globals.delta_time), 1.0);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = raw.instance_index;
    return out;
}
