#import "lib/common.wgsl"

const EXPOSURE: f32 = 0.9330330;
const SHADOW_GAMMA: f32 = 0.92;
const HIGHLIGHT_GAIN: f32 = 1.08;
const POST_SATURATION: f32 = 1.18;

const VIBRANCE: f32 = 0.35;

const SHADOW_TINT: vec3<f32> = vec3<f32>(0.96, 0.99, 1.06);
const HIGHLIGHT_TINT: vec3<f32> = vec3<f32>(1.04, 1.00, 0.94);

fn grade(c: vec3<f32>) -> vec3<f32> {
    let level = (c.r + c.g + c.b) / 3.0;
    let shadows = 1.0 - saturate((level - 0.1) * 5.0);
    let highlights = saturate((level - 0.6) * 5.0);
    let gamma = mix(1.0, SHADOW_GAMMA, shadows);
    let gain = mix(1.0, HIGHLIGHT_GAIN, highlights);
    let graded = pow(max(c * gain, vec3<f32>(0.0)), vec3<f32>(1.0 / gamma));
    let tint = mix(SHADOW_TINT, HIGHLIGHT_TINT, smoothstep(0.02, 0.8, level));
    return graded * tint * EXPOSURE;
}

const WHITE_MIX: f32 = 0.6;

fn white_mix(top: f32) -> f32 {
    return WHITE_MIX * pow4(top);
}

fn curve(c: vec3<f32>) -> vec3<f32> {
    let linear = max(c, vec3<f32>(0.0));
    let top = max(linear.r, max(linear.g, linear.b));
    if top <= 1e-6 {
        return vec3<f32>(0.0);
    }
    let curved = 1.0 - exp(-top);
    let w = white_mix(curved);
    return curved * mix(linear / top, vec3<f32>(1.0), w);
}

fn uncurve(c: vec3<f32>) -> vec3<f32> {
    let display = max(c, vec3<f32>(0.0));
    let top = max(display.r, max(display.g, display.b));
    if top <= 1e-6 {
        return vec3<f32>(0.0);
    }
    let curved = min(top, 0.996);
    let w = white_mix(curved);
    let ratio = max((display / top - vec3<f32>(w)) / (1.0 - w), vec3<f32>(0.0));
    return ratio * -log(1.0 - curved);
}

fn recurve(c: vec3<f32>) -> vec3<f32> {
    let display = max(c, vec3<f32>(0.0));
    let top = max(display.r, max(display.g, display.b));
    return display * min(1.0, 0.996 / max(top, 1e-6));
}

fn post_saturate(c: vec3<f32>) -> vec3<f32> {
    let top = max(c.r, max(c.g, c.b));
    let chroma = (top - min(c.r, min(c.g, c.b))) / max(top, 1e-5);
    let amount = POST_SATURATION + VIBRANCE * (1.0 - chroma);
    return max(mix(vec3<f32>(luminance(c)), c, amount), vec3<f32>(0.0));
}

fn to_scene(c: vec4<f32>) -> vec4<f32> {
    if FORMAT_SCENE == 1u {
        return vec4<f32>(encode_display(curve(grade(c.rgb))), c.a);
    }
    return c;
}

fn from_scene(c: vec3<f32>) -> vec3<f32> {
    if FORMAT_SCENE == 1u {
        return uncurve(decode_display(c));
    }
    return c;
}

const BLOOM_THRESHOLD: f32 = 0.9;
const BLOOM_KNEE: f32 = 0.54;
const BLOOM_MIX: f32 = 0.22;

fn bright_part(c: vec3<f32>) -> vec3<f32> {
    let brightness = max(c.r, max(c.g, c.b));
    var soft = clamp(brightness - BLOOM_THRESHOLD + BLOOM_KNEE, 0.0, 2.0 * BLOOM_KNEE);
    soft = soft * soft / (4.0 * BLOOM_KNEE + 1e-5);
    let contribution = max(brightness - BLOOM_THRESHOLD, soft) / max(brightness, 1e-5);
    return c * contribution;
}

const GLOW_RANGE: f32 = 8.0;

fn encode_glow(c: vec3<f32>) -> vec4<f32> {
    return vec4<f32>(sqrt(clamp(c / GLOW_RANGE, vec3<f32>(0.0), vec3<f32>(1.0))), 1.0);
}

fn decode_glow(c: vec3<f32>) -> vec3<f32> {
    return c * c * GLOW_RANGE;
}
