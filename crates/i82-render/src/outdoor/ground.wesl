import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::alpha_discard;
import bevy_pbr::render::mesh_view_bindings::view;

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{VertexOutput, FragmentOutput};
@if(PREPASS_PIPELINE)
import bevy_pbr::deferred::functions::deferred_output;
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
@if(!PREPASS_PIPELINE)
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

struct GroundParams {
    // Meters covered by one repeat of detail A, detail B, rock detail and the original art. On
    // paving, w is how much the art is lightened instead.
    span: vec4<f32>,
    // x = 1 for natural ground, y = 1 for a transition tile, z = wetness, w = rock on slopes
    look: vec4<f32>,
    // rgb = material tint, w = road width in meters, 0 for terrain
    tint: vec4<f32>,
    // Roughness of A, B (or the least a road may have) and rock, and how far a road edge frays, in meters.
    finish: vec4<f32>,
    // Meters to where the ground is gone, and over how many it dissolves. 0 = nowhere.
    edge: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> ground: GroundParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var color_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var tile: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var color_b: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var mask_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var edge: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var detail_a: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var detail_b: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var detail_rock: texture_2d<f32>;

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

// Two copies with different offsets hide the repeat, after Quilez, "Texture Repetition" (2017).
struct Patch {
    a: vec2<f32>,
    b: vec2<f32>,
    f: f32,
}

fn patch_at(uv: vec2<f32>) -> Patch {
    let k = vnoise(uv * 0.85) * 8.0;
    let i = floor(k);
    var p: Patch;
    p.a = uv + sin(vec2(3.0, 7.0) * i);
    p.b = uv + sin(vec2(3.0, 7.0) * (i + 1.0));
    p.f = smoothstep(0.25, 0.75, k - i);
    return p;
}

fn free_sample(tex: texture_2d<f32>, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>) -> vec4<f32> {
    let p = patch_at(uv);
    if p.f <= 0.0 {
        return textureSampleGrad(tex, tile, p.a, dx, dy);
    }
    if p.f >= 1.0 {
        return textureSampleGrad(tex, tile, p.b, dx, dy);
    }
    return mix(
        textureSampleGrad(tex, tile, p.a, dx, dy),
        textureSampleGrad(tex, tile, p.b, dx, dy),
        p.f,
    );
}

struct Layer {
    rgb: vec3<f32>,
    // Uphill direction and steepness of the fine relief, in world space.
    grad: vec3<f32>,
    height: f32,
    shade: f32,
    rough: f32,
}

fn detail(tex: texture_2d<f32>, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, span: f32) -> vec4<f32> {
    let t = free_sample(tex, uv / span, dx / span, dy / span);
    return vec4((t.xy - 0.50196) * 4.0, t.z, t.w * 2.0);
}

fn art(tex: texture_2d<f32>, uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, far: f32) -> vec3<f32> {
    let s = ground.span.w;
    let near = free_sample(tex, uv / s, dx / s, dy / s).rgb;
    if far <= 0.0 {
        return near;
    }
    // A second, larger scale keeps distant slopes from turning into an even grain.
    let q = mat2x2<f32>(0.809, 0.588, -0.588, 0.809) * uv;
    let w = s * 4.3;
    let wide = free_sample(tex, q / w, dx / w, dy / w).rgb;
    // Air and distance flatten texel contrast, which the 1999 art has far too much of.
    let mean = textureSampleLevel(tex, tile, uv, 8.0).rgb;
    return mix(mix(near, wide, far), mean, far * 0.75);
}

fn ridge(p: vec2<f32>) -> f32 {
    let a = 1.0 - abs(vnoise(p) * 2.0 - 1.0);
    let b = 1.0 - abs(vnoise(p * 2.7 + 11.0) * 2.0 - 1.0);
    let c = vnoise(p * 6.1 + 29.0);
    return a * 0.50 + b * b * 0.28 + c * 0.22;
}

// Gullies and ledges too large for the detail maps: slope in xy, brightness in z.
fn crag(uv: vec2<f32>) -> vec3<f32> {
    let bend = vec2(vnoise(uv * 0.11), vnoise(uv * 0.11 + 19.0)) * 5.0;
    let p = (uv + bend) * vec2(0.16, 0.20);
    let e = 0.09;
    let h = ridge(p);
    let slope = vec2(ridge(p + vec2(e, 0.0)) - h, ridge(p + vec2(0.0, e)) - h) / e;
    return vec3(slope * 0.27, (h - 0.52) * 0.85);
}

// One flat projection of natural ground.
fn natural(
    uv: vec2<f32>, dx: vec2<f32>, dy: vec2<f32>, u: vec3<f32>, v: vec3<f32>,
    share_b: f32, rock: f32, far: f32,
) -> Layer {
    var l: Layer;
    var d = detail(detail_a, uv, dx, dy, ground.span.x);
    l.rgb = art(color_a, uv, dx, dy, far);
    l.rough = ground.finish.x;
    if share_b > 0.0 {
        let e = detail(detail_b, uv, dx, dy, ground.span.y);
        // The taller surface wins, so gravel spills into sand instead of fading into it.
        let m = smoothstep(0.32, 0.68, share_b + (e.z - d.z) * 0.35 * (1.0 - abs(share_b * 2.0 - 1.0)));
        d = mix(d, e, m);
        l.rgb = mix(l.rgb, art(color_b, uv, dx, dy, far), m);
        l.rough = mix(l.rough, ground.finish.y, m);
    }
    if rock > 0.0 {
        let r = detail(detail_rock, uv, dx, dy, ground.span.z);
        let m = smoothstep(0.30, 0.70, rock + (r.z - d.z) * 0.4);
        d = mix(d, r, m);
        l.rough = mix(l.rough, ground.finish.z, m);
        let c = crag(uv);
        d = vec4(d.xy + c.xy * rock, d.z, d.w * (1.0 + c.z * rock));
    }
    l.grad = u * d.x + v * d.y;
    l.height = d.z;
    l.shade = d.w;
    return l;
}

fn fray(uv: vec2<f32>, at: vec2<f32>) -> bool {
    // Distance to the nearer road edge in meters against a broken line.
    let inside = min(uv.x, 1.0 - uv.x) * ground.tint.w;
    let line = vnoise(at * 0.7) * 0.6 + vnoise(at * 3.1) * 0.25 + vnoise(at * 13.0) * 0.15;
    return inside < line * ground.finish.w;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let p = in.world_position.xyz;
    // Must leave out the same dots as ground_prepass.wesl.
    if ground.edge.y > 0.0 {
        let dots = fract(52.9829189 * fract(dot(floor(in.position.xy), vec2(0.06711056, 0.00583715))));
        if (ground.edge.x - distance(p, view.world_position.xyz)) / ground.edge.y <= dots {
            discard;
        }
    }
@if(VERTEX_UVS_A) {
    if ground.tint.w > 0.0 && fray(in.uv, p.xz) {
        discard;
    }
}
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let bias = exp2(view.mip_bias);
    let dx = dpdx(p) * bias;
    let dy = dpdy(p) * bias;
    let distance = distance(p, view.world_position.xyz);
    let n = normalize(in.world_normal);
    var tone = vec3(1.0);
@if(VERTEX_COLORS)
    // The bake darkens shade for a sun without shadows, and this sun casts its own.
    tone = mix(in.color.rgb, vec3(1.0), 0.3);

    // Slow drifts in brightness and warmth, larger than any tile.
    let m = vnoise(p.xz / 7.3) * 0.40 + vnoise(p.xz / 23.0 + 9.0) * 0.35 + vnoise(p.xz / 81.0 + 4.0) * 0.25;
    let drift = (m - 0.5) * 2.0;

    var l: Layer;
    if ground.look.x > 0.5 {
        let far = smoothstep(18.0, 130.0, distance) * 0.62;
        var share_b = 0.0;
@if(VERTEX_UVS_A) {
        if ground.look.y > 0.5 {
            let wobble = vec2(vnoise(p.xz * 0.9), vnoise(p.xz * 0.9 + 37.0)) - 0.5;
            share_b = textureSample(mask_tex, edge, in.uv + wobble * 0.05).r;
        }
}
        let rock = ground.look.w * smoothstep(0.86, 0.66, n.y + drift * 0.05);
        // Steep faces are drawn from the side, or the art would smear down them.
        var w = pow(abs(n), vec3(5.0));
        w /= w.x + w.y + w.z;
        w = max(w - 0.06, vec3(0.0));
        w /= w.x + w.y + w.z;
        l.rgb = vec3(0.0);
        let X = vec3(1.0, 0.0, 0.0);
        let Y = vec3(0.0, 1.0, 0.0);
        let Z = vec3(0.0, 0.0, 1.0);
        if w.y > 0.0 {
            let s = natural(p.xz, dx.xz, dy.xz, X, Z, share_b, rock, far);
            l.rgb += s.rgb * w.y;
            l.grad += s.grad * w.y;
            l.height += s.height * w.y;
            l.shade += s.shade * w.y;
            l.rough += s.rough * w.y;
        }
        if w.x > 0.0 {
            let s = natural(p.zy, dx.zy, dy.zy, Z, Y, share_b, rock, far);
            l.rgb += s.rgb * w.x;
            l.grad += s.grad * w.x;
            l.height += s.height * w.x;
            l.shade += s.shade * w.x;
            l.rough += s.rough * w.x;
        }
        if w.z > 0.0 {
            let s = natural(p.xy, dx.xy, dy.xy, X, Y, share_b, rock, far);
            l.rgb += s.rgb * w.z;
            l.grad += s.grad * w.z;
            l.height += s.height * w.z;
            l.shade += s.shade * w.z;
            l.rough += s.rough * w.z;
        }
        l.rgb *= tone * ground.tint.rgb;
        // Snow shows dirt patches at once, so it only drifts a little.
        let vary = drift * select(1.0, 0.25, ground.look.w < 0.7);
        l.rgb *= vec3(1.0 + vary * 0.24, 1.0 + vary * 0.21, 1.0 + vary * 0.15);
    } else {
        // Paving keeps its painted lines and joints. Only the fine texture is new.
        let d = detail(detail_a, p.xz, dx.xz, dy.xz, ground.span.x);
        l.rgb = pbr_input.material.base_color.rgb * ((1.0 + drift * 0.13) * ground.span.w);
        l.grad = vec3(d.x, 0.0, d.y);
        l.height = d.z;
        l.shade = d.w;
        // Polish and standing water from the material's own map stay in charge.
        l.rough = max(pbr_input.material.perceptual_roughness, ground.finish.y);
    }

    let wet = ground.look.z;
    if ground.look.x > 0.5 {
        // Water runs off steep rock, which would otherwise mirror the whole sky.
        let soaked = wet * (0.55 + 0.45 * (1.0 - l.height)) * smoothstep(0.45, 0.85, n.y);
        l.rgb *= 1.0 - 0.28 * soaked;
        l.rough = mix(l.rough, 0.42, soaked * 0.8);
    }
    // Snow glows from inside, so its hollows are barely darker.
    let snow = ground.look.x > 0.5 && ground.look.w < 0.7;
    let cavity = mix(select(0.70, 0.95, snow), 1.0, smoothstep(0.05, 0.50, l.height));
    pbr_input.material.base_color = vec4(l.rgb * l.shade, 1.0);
    pbr_input.material.perceptual_roughness = clamp(l.rough, 0.08, 1.0);
    pbr_input.material.metallic = 0.0;
    pbr_input.diffuse_occlusion *= cavity;
    pbr_input.specular_occlusion *= cavity;
    let grad = l.grad - n * dot(l.grad, n);
    pbr_input.N = normalize(n - grad);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );

@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, apply_pbr_lighting(pbr_input));
    return out;
}
