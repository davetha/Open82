import bevy_pbr::render::forward_io::VertexOutput;
import bevy_pbr::render::mesh_view_bindings::{view, globals};

struct SkyParams {
    // xyz = direction to the sun or moon, w = cosine of its angular radius
    sun_dir: vec4<f32>,
    // rgb = radiance of the disc, w = 1 for a moon
    disc: vec4<f32>,
    // rgb = distance fog, w = sharpness of the sunward glow
    fog: vec4<f32>,
    // rgb = sunward fog glow, w = haze layer height in radians
    glow: vec4<f32>,
    // x = star brightness, y = cloud drift in radians per second, z = skyline, w = unused
    extra: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(0) var<uniform> sky: SkyParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(1) var air_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(2) var wrap: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(3) var cloud_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(4) var range_tex: texture_2d<f32>;

const TAU: f32 = 6.2831853;
const HALF_PI: f32 = 1.5707963;
const RANGE_LOW: f32 = -0.0174533;
const RANGE_SPAN: f32 = 0.2617994;

fn rows(size: f32, v: f32) -> f32 {
    // Keep the horizon row from blending with the zenith across the wrap.
    return clamp(v, 0.5 / size, 1.0 - 0.5 / size);
}

fn hash(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

fn stars(dir: vec3<f32>, pixel: f32) -> vec3<f32> {
    // One candidate per cell of a grid on the unit sphere.
    let scale = 150.0;
    let p = dir * scale;
    let cell = floor(p - 0.5);
    var light = vec3(0.0);
    for (var i = 0; i < 8; i++) {
        let c = cell + vec3(f32(i & 1), f32((i >> 1) & 1), f32(i >> 2));
        let h = hash(c + 71.0);
        if h.z < 0.93 {
            continue;
        }
        let star = normalize(c + 0.2 + 0.6 * h);
        let size = max(pixel * 0.75, 0.0006);
        let d = distance(dir, star) / size;
        let magnitude = pow(fract(h.z * 97.0), 7.0) * 1.6 + 0.10;
        let area = 0.0006 * 0.0006 / (size * size);
        let tint = mix(vec3(1.0, 0.82, 0.66), vec3(0.72, 0.84, 1.0), h.x);
        light += tint * (exp(-d * d) * magnitude * area * 1.6);
    }
    return light;
}

fn clouds(azimuth: f32, v: f32) -> vec4<f32> {
    let uv = vec2(azimuth / TAU, rows(896.0, v));
    if sky.extra.y == 0.0 {
        return textureSampleLevel(cloud_tex, wrap, uv, 0.0);
    }
    // Two copies drift with the wind and trade places before either strays far from the light
    // it was rendered with.
    let phase = globals.time * sky.extra.y;
    let a = fract(phase);
    let b = fract(phase + 0.5);
    let shift = 0.012;
    let first = textureSampleLevel(cloud_tex, wrap, uv + vec2((a - 0.5) * shift, 0.0), 0.0);
    let second = textureSampleLevel(cloud_tex, wrap, uv + vec2((b - 0.5) * shift, 0.0), 0.0);
    return mix(second, first, smoothstep(0.0, 1.0, 1.0 - abs(a * 2.0 - 1.0)));
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dir = normalize(in.world_position.xyz - view.world_position.xyz);
    let pixel = length(fwidth(dir));
    let elevation = asin(clamp(dir.y, -1.0, 1.0));
    var azimuth = atan2(dir.z, dir.x);
    azimuth = select(azimuth, azimuth + TAU, azimuth < 0.0);
    let up = max(elevation, 0.0) / HALF_PI;

    var color = textureSampleLevel(air_tex, wrap, vec2(azimuth / TAU, rows(128.0, sqrt(up))), 0.0).rgb;
    let cosine = dot(dir, sky.sun_dir.xyz);
    if sky.extra.x > 0.0 {
        // The air near the horizon swallows starlight.
        color += stars(dir, pixel) * sky.extra.x * smoothstep(0.02, 0.35, elevation);
    }
    // The disc edge spans at least one pixel.
    let angle = acos(clamp(cosine, -1.0, 1.0));
    let radius = acos(sky.sun_dir.w);
    let edge = max(pixel, radius * 0.05);
    let disc = 1.0 - smoothstep(radius - edge, radius + edge, angle);
    if disc > 0.0 {
        let limb = sqrt(max(1.0 - (angle * angle) / (radius * radius), 0.0));
        var body = sky.disc.rgb * (0.45 + 0.55 * limb);
        if sky.disc.w > 0.5 {
            // A moon: darker seas on an evenly lit face.
            let p = dir * 420.0;
            let seas = sin(p.x * 1.7 + sin(p.y * 1.3) * 1.4) * sin(p.y * 1.9 + sin(p.z * 1.1)) * 0.5 + 0.5;
            body = sky.disc.rgb * (0.62 + 0.38 * smoothstep(0.25, 0.7, seas));
        }
        color = mix(color, color + body, disc);
    }
    let cloud = clouds(azimuth, pow(up, 0.6666667));
    color = color * cloud.a + cloud.rgb;

    if sky.extra.z > 0.0 {
        let v = (elevation - RANGE_LOW) / RANGE_SPAN;
        if v < 1.0 {
            let range = textureSampleLevel(range_tex, wrap, vec2(azimuth / TAU, rows(288.0, v)), 0.0);
            color = mix(color, range.rgb, range.a);
        }
    }

    // The bottom of the sky is exactly the fog that hides the last visible ground.
    let sunward = pow(max(cosine, 0.0), sky.fog.w);
    let fog = sky.fog.rgb + sky.glow.rgb * sunward;
    let x = max(elevation, 0.0) / sky.glow.w;
    color = mix(color, fog, exp(-x * x));
    return vec4(color, 1.0);
}
