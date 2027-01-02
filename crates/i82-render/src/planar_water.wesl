import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{fog, view};

struct PlanarWaterUniform {
    refl_view_proj: mat4x4<f32>,
    uv_scale_offset: vec4<f32>,
    tint_alpha: vec4<f32>,
    fog_color_start: vec4<f32>,
    fog_end_refl_strength: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> water: PlanarWaterUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var water_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var water_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var refl_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var refl_sampler: sampler;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let tiled_uv = in.uv * water.uv_scale_offset.xy + water.uv_scale_offset.zw;
    let surface_sample = textureSample(water_tex, water_sampler, tiled_uv).rgb;
    let base_rgb = surface_sample * water.tint_alpha.rgb;

    let clip = water.refl_view_proj * vec4<f32>(in.world_position.xyz, 1.0);
    let inv_w = 1.0 / max(abs(clip.w), 0.0001);
    let ndc = clip.xy * inv_w;
    let raw_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let enhanced_mode = water.fog_end_refl_strength.w >= 0.5;
    let ripple = select(
        0.0,
        sin(in.world_position.x * 0.45 + water.fog_end_refl_strength.z * 2.1)
            * cos(in.world_position.z * 0.45 - water.fog_end_refl_strength.z * 1.7)
            * 0.0035,
        enhanced_mode,
    );
    let refl_uv = clamp(raw_uv + vec2<f32>(ripple, ripple * 0.6), vec2<f32>(0.001), vec2<f32>(0.999));
    let refl_rgb = textureSample(refl_tex, refl_sampler, refl_uv).rgb;

    let to_eye = view.world_position.xyz - in.world_position.xyz;
    let dist = length(to_eye);
    let n_dot_v = clamp(abs(to_eye.y) / max(dist, 0.001), 0.0, 1.0);
    // Retail R1 (`0x100e4540`, `og_08`): crisp plain 50% mirror blend in Classic mode;
    // keep Fresnel view-angle modulation only in Enhanced mode.
    let refl_mix = select(
        clamp(water.fog_end_refl_strength.y * 0.5, 0.0, 0.5),
        clamp(water.fog_end_refl_strength.y * mix(0.78, 0.36, pow(n_dot_v, 0.75)), 0.0, 0.85),
        enhanced_mode,
    );

    var rgb = mix(base_rgb, refl_rgb, refl_mix);

    let fog_start = water.fog_color_start.w;
    let fog_end = max(water.fog_end_refl_strength.x, fog_start + 1.0);
    let depth = -(view.view_from_world * vec4<f32>(in.world_position.xyz, 1.0)).z;
    let reach = select(dist, depth, fog.directional_light_exponent < 0.0);
    let fog_t = clamp((reach - fog_start) / (fog_end - fog_start), 0.0, 1.0) * fog.base_color.a;
    rgb = mix(rgb, water.fog_color_start.rgb, fog_t);

    let alpha = select(
        clamp(water.tint_alpha.a, 0.45, 0.92),
        clamp(mix(water.tint_alpha.a, 0.92, refl_mix * 0.65), 0.35, 0.96),
        enhanced_mode,
    );
    return vec4<f32>(rgb, alpha);
}
