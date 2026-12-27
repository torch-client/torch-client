#import "lib/options.wgsl"
#import "lib/common.wgsl"
#import "lib/sky.wgsl"
#import "lib/grade.wgsl"

fn view_direction(uv: vec2<f32>) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let eye = frame.camera.projection_inverse * clip;
    let along = (frame.camera.view_inverse * vec4<f32>(eye.xyz / eye.w, 0.0)).xyz;
    return normalize(along);
}

fn behind(uv: vec2<f32>) -> vec3<f32> {
    let fill = backdrop(view_direction(uv));
    if FORMAT_SCENE == 1u {
        return grade(fill);
    }
    return fill;
}

fn develop(texel: vec4<f32>, fill: vec3<f32>, spread: vec3<f32>) -> vec3<f32> {
    if FORMAT_SCENE == 1u && !bloom && texel.a >= 1.0 {
        return recurve(decode_display(texel.rgb));
    }

    var hdr = from_scene(texel.rgb);

    if texel.a < 1.0 {
        hdr += fill * (1.0 - texel.a);
    }
    if bloom {
        hdr = mix(hdr, spread, BLOOM_MIX);
    }
    if FORMAT_SCENE == 1u {
        return curve(hdr);
    }
    return curve(grade(hdr));
}

const EDGE_SHARE: f32 = 0.166;
const EDGE_FLOOR: f32 = 0.0625;

const EDGE_STRIDES: vec4<f32> = vec4<f32>(1.5, 2.0, 4.0, 12.0);

fn texel_luma(texel: vec4<f32>, open: f32) -> f32 {
    return luminance(texel.rgb) + open * max(1.0 - texel.a, 0.0);
}

fn open_luma(fill: vec3<f32>) -> f32 {
    if FORMAT_SCENE == 1u {
        return luminance(encode_display(curve(fill)));
    }
    return luminance(fill);
}

fn seen_luma(l: f32) -> f32 {
    if FORMAT_SCENE == 1u {
        return l;
    }
    return sqrt(max(l, 0.0) / (1.0 + max(l, 0.0)));
}

fn luma_at(uv: vec2<f32>, open: f32) -> f32 {
    return texel_luma(textureSampleLevel(scene, linear_clamp, uv, 0.0), open);
}

fn edge_shift(uv: vec2<f32>, texel: vec2<f32>, centre: f32, sides: vec4<f32>, corners: vec4<f32>, open: f32) -> vec2<f32> {
    let level_change = abs(corners.x + corners.z - 2.0 * sides.z)
        + 2.0 * abs(sides.x + sides.y - 2.0 * centre)
        + abs(corners.y + corners.w - 2.0 * sides.w);
    let upright_change = abs(corners.x + corners.y - 2.0 * sides.x)
        + 2.0 * abs(sides.z + sides.w - 2.0 * centre)
        + abs(corners.z + corners.w - 2.0 * sides.y);
    let level = level_change >= upright_change;

    let pair = select(sides.zw, sides.xy, level);
    let change = abs(pair - vec2<f32>(centre));
    let first = change.x >= change.y;
    let other = select(pair.y, pair.x, first);
    let limit = max(change.x, change.y) * 0.25;
    let across = select(vec2<f32>(1.0, 0.0), vec2<f32>(0.0, 1.0), level) * select(1.0, -1.0, first);
    let along = select(vec2<f32>(0.0, texel.y), vec2<f32>(texel.x, 0.0), level);

    let start = uv + across * texel * 0.5;
    let middle = (centre + other) * 0.5;
    var back_length = 1.0;
    var ahead_length = 1.0;
    var back = luma_at(start - along, open) - middle;
    var ahead = luma_at(start + along, open) - middle;
    for (var i = 0u; i < 4u; i++) {
        let go_back = abs(back) < limit;
        let go_ahead = abs(ahead) < limit;
        if !go_back && !go_ahead {
            break;
        }
        let stride = EDGE_STRIDES[i];
        if go_back {
            back_length += stride;
            back = luma_at(start - along * back_length, open) - middle;
        }
        if go_ahead {
            ahead_length += stride;
            ahead = luma_at(start + along * ahead_length, open) - middle;
        }
    }

    let nearest = min(back_length, ahead_length);
    let end = select(ahead, back, back_length < ahead_length);
    if (end < 0.0) == (centre < middle) {
        return vec2<f32>(0.0);
    }
    return across * (0.5 - nearest / (back_length + ahead_length));
}

fn present(in: ScreenInput) -> vec4<f32> {
    let pixel = vec2<i32>(in.pixel);
    let texel = textureLoad(scene, pixel, 0);

    var spread = vec3<f32>(0.0);
    if bloom {
        spread = decode_glow(textureSampleLevel(glow, linear_clamp, in.uv, 0.0).rgb);
    }

    var fill = vec3<f32>(0.0);
    if !antialiasing {
        if texel.a < 1.0 {
            fill = behind(in.uv);
        }
        return vec4<f32>(post_saturate(develop(texel, fill, spread)), 1.0);
    }

    let low = max(pixel - vec2<i32>(1), vec2<i32>(0));
    let high = min(pixel + vec2<i32>(1), vec2<i32>(in.size) - vec2<i32>(1));
    let up = textureLoad(scene, vec2<i32>(pixel.x, low.y), 0);
    let down = textureLoad(scene, vec2<i32>(pixel.x, high.y), 0);
    let left = textureLoad(scene, vec2<i32>(low.x, pixel.y), 0);
    let right = textureLoad(scene, vec2<i32>(high.x, pixel.y), 0);

    var open = 0.0;
    if min(texel.a, min(min(up.a, down.a), min(left.a, right.a))) < 1.0 {
        fill = behind(in.uv);
        open = open_luma(fill);
    }
    let own = develop(texel, fill, spread);

    let centre = texel_luma(texel, open);
    let sides = vec4<f32>(texel_luma(up, open), texel_luma(down, open), texel_luma(left, open), texel_luma(right, open));
    let darkest = seen_luma(min(centre, min(min(sides.x, sides.y), min(sides.z, sides.w))));
    let brightest = seen_luma(max(centre, max(max(sides.x, sides.y), max(sides.z, sides.w))));
    if brightest - darkest < max(EDGE_FLOOR, brightest * EDGE_SHARE) {
        return vec4<f32>(post_saturate(own), 1.0);
    }

    let corners = vec4<f32>(
        texel_luma(textureLoad(scene, low, 0), open),
        texel_luma(textureLoad(scene, vec2<i32>(high.x, low.y), 0), open),
        texel_luma(textureLoad(scene, vec2<i32>(low.x, high.y), 0), open),
        texel_luma(textureLoad(scene, high, 0), open),
    );
    let shift = edge_shift(in.uv, vec2<f32>(1.0) / in.size, centre, sides, corners, open);
    let share = abs(shift.x) + abs(shift.y);
    if share <= 0.0 {
        return vec4<f32>(post_saturate(own), 1.0);
    }

    let across = select(select(down, up, shift.y < 0.0), select(right, left, shift.x < 0.0), shift.x != 0.0);
    return vec4<f32>(post_saturate(mix(own, develop(across, fill, spread), share)), 1.0);
}
