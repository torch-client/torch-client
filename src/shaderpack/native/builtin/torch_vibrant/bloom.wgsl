#import "lib/common.wgsl"
#import "lib/grade.wgsl"

fn bright_at(uv: vec2<f32>) -> vec3<f32> {
    let c = textureSampleLevel(scene, linear_clamp, uv, 0.0).rgb;
    return bright_part(from_scene(c));
}

fn extract(in: ScreenInput) -> vec4<f32> {
    let t = frame.view.texel;
    var sum = bright_at(in.uv + vec2<f32>(-t.x, -t.y));
    sum += bright_at(in.uv + vec2<f32>(t.x, -t.y));
    sum += bright_at(in.uv + vec2<f32>(-t.x, t.y));
    sum += bright_at(in.uv + vec2<f32>(t.x, t.y));
    return encode_glow(sum * 0.25);
}

const BLUR_W0: f32 = 0.22702703;
const BLUR_W1: f32 = 0.31621622;
const BLUR_W2: f32 = 0.07027027;
const BLUR_O1: f32 = 1.38461538;
const BLUR_O2: f32 = 3.23076923;

fn glow_a_at(uv: vec2<f32>) -> vec3<f32> {
    return decode_glow(textureSampleLevel(glow_a, linear_clamp, uv, 0.0).rgb);
}

fn glow_b_at(uv: vec2<f32>) -> vec3<f32> {
    return decode_glow(textureSampleLevel(glow_b, linear_clamp, uv, 0.0).rgb);
}

fn blur_h(in: ScreenInput) -> vec4<f32> {
    let stride = vec2<f32>(1.0 / in.size.x, 0.0);
    var sum = glow_a_at(in.uv) * BLUR_W0;
    sum += (glow_a_at(in.uv + stride * BLUR_O1) + glow_a_at(in.uv - stride * BLUR_O1)) * BLUR_W1;
    sum += (glow_a_at(in.uv + stride * BLUR_O2) + glow_a_at(in.uv - stride * BLUR_O2)) * BLUR_W2;
    return encode_glow(sum);
}

fn blur_v(in: ScreenInput) -> vec4<f32> {
    let stride = vec2<f32>(0.0, 1.0 / in.size.y);
    var sum = glow_b_at(in.uv) * BLUR_W0;
    sum += (glow_b_at(in.uv + stride * BLUR_O1) + glow_b_at(in.uv - stride * BLUR_O1)) * BLUR_W1;
    sum += (glow_b_at(in.uv + stride * BLUR_O2) + glow_b_at(in.uv - stride * BLUR_O2)) * BLUR_W2;
    return encode_glow(sum);
}
