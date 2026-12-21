const PI: f32 = 3.14159265;
const TAU: f32 = 6.28318531;

const SUN_GAIN: f32 = 2.00;
const AMBIENT_GAIN: f32 = 0.60;
const BLOCK_GAIN: f32 = 2.20;
const AMBIENT_SHADE_MIX: f32 = 0.55;
const GROUND_TINT: vec3<f32> = vec3<f32>(0.85, 0.80, 0.68);

const EMISSIVE_GAIN: f32 = 2.60;
const SSS_GAIN: f32 = 2.20;
const LAVA_GAIN: f32 = 1.60;

const ROUGH_BLOCK: f32 = 0.86;
const ROUGH_WATER: f32 = 0.05;
const F0_BLOCK: f32 = 0.04;
const F0_WATER: f32 = 0.02;

const HEIGHT_FOG_Y: f32 = 62.0;
const HEIGHT_FOG_FALLOFF: f32 = 0.045;
const HEIGHT_FOG_DENSITY: f32 = 0.00085;
const FOG_SUN_TINT: f32 = 0.55;

const TAG_TERRAIN: f32 = 2.0;
const TAG_UNLIT: f32 = 4.0;

fn with_terrain_light(s: Surface, block_lit: vec3<f32>, sky_lit: vec3<f32>, shade: f32) -> Surface {
    var out = s;
    out.custom = vec4<f32>(sky_lit, TAG_TERRAIN + shade);
    out.light = block_lit.rg;
    out.metalness = block_lit.b;
    return out;
}

fn is_unlit(s: Surface) -> bool {
    return s.custom.a >= TAG_UNLIT - 0.5;
}

fn is_terrain(s: Surface) -> bool {
    return s.custom.a >= TAG_TERRAIN - 0.5 && s.custom.a < TAG_UNLIT - 0.5;
}

fn is_foliage(material: u32) -> bool {
    return material == MATERIAL_LEAVES || material == MATERIAL_PLANT || material == MATERIAL_PLANT_UPPER;
}

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn pow4(x: f32) -> f32 {
    let x2 = x * x;
    return x2 * x2;
}

fn pow5(x: f32) -> f32 {
    let x2 = x * x;
    return x2 * x2 * x;
}

fn encode_display(c: vec3<f32>) -> vec3<f32> {
    return sqrt(max(c, vec3<f32>(0.0)));
}

fn decode_display(c: vec3<f32>) -> vec3<f32> {
    return c * c;
}

fn sky_linear() -> vec3<f32> {
    return decode_display(frame.sky.sky_color);
}

fn fog_linear() -> vec3<f32> {
    return decode_display(frame.sky.fog_color);
}

fn lightmap_texel(level: vec2<f32>) -> vec3<f32> {
    let coord = clamp(level * (240.0 / 256.0) + 0.5 / 16.0, vec2<f32>(0.5 / 16.0), vec2<f32>(15.5 / 16.0));
    return textureSampleLevel(lightmap, linear_clamp, coord, 0.0).rgb;
}

fn sky_seen() -> f32 {
    return saturate(frame.player.eye_light.y * 4.0);
}
