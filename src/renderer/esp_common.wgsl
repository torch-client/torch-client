#define_import_path client::esp_common

fn shade_of(face: u32) -> f32 {
    if face == 0u { return 1.0; }
    if face == 1u { return 0.5; }
    if face == 2u || face == 3u { return 0.8; }
    return 0.6;
}

const FADE_BLOCKS: f32 = 24.0;

const LINE_HALF_WIDTH: f32 = 1.2;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let cutoff = c <= vec3<f32>(0.04045);
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(high, low, cutoff);
}

fn corner_uv(word: u32) -> vec2<f32> {
    let corner = word & 3u;
    return vec2<f32>(f32(corner & 1u), f32((corner >> 1u) & 1u));
}

fn edge_bits(word: u32) -> u32 {
    return (word >> 2u) & 15u;
}

fn fade_of(word: u32, blocks: f32) -> f32 {
    if ((word >> 9u) & 1u) != 0u {
        return exp(-blocks / FADE_BLOCKS);
    }
    return 1.0;
}

fn face_color(word: u32, color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(srgb_to_linear(color.rgb) * shade_of((word >> 6u) & 7u), color.a);
}

fn box_color(fill: vec4<f32>, uv: vec2<f32>, edges: u32, fade: f32) -> vec4<f32> {
    var d = 1.0e9;
    if (edges & 1u) != 0u { d = min(d, uv.x); }
    if (edges & 2u) != 0u { d = min(d, 1.0 - uv.x); }
    if (edges & 4u) != 0u { d = min(d, uv.y); }
    if (edges & 8u) != 0u { d = min(d, 1.0 - uv.y); }

    let w = clamp(fwidth(d) * LINE_HALF_WIDTH, 1.0e-6, 0.25);
    let edge = 1.0 - smoothstep(0.0, w, d);

    let bright = min(fill.rgb * 1.35 + vec3<f32>(0.08), vec3<f32>(1.0));
    return vec4<f32>(mix(fill.rgb, bright, edge), mix(fill.a, 1.0, edge) * fade);
}
