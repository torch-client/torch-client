#import "lib/common.wgsl"

fn block_turns(b: i32, rate: f32) -> f32 {
    let per_block = rate / TAU;
    let high = b >> 10u;
    let low = b & 1023;
    return fract(f32(high) * fract(per_block * 1024.0)) + fract(f32(low) * per_block);
}

fn world_angle(rate: vec2<f32>, local: vec2<f32>) -> f32 {
    let b = frame.camera.block;
    let turns = block_turns(b.x, rate.x) + block_turns(b.z, rate.y);
    return TAU * fract(turns) + dot(rate, local);
}

fn local_of(position: vec3<f32>) -> vec3<f32> {
    return frame.camera.fraction + position;
}

fn wave_height(local: vec2<f32>, t: f32) -> f32 {
    let a = sin(world_angle(vec2<f32>(0.55, 0.0), local) + t * 1.30)
        + sin(world_angle(vec2<f32>(0.0, 0.42), local) - t * 0.90);
    let b = sin(world_angle(vec2<f32>(0.29, 0.29), local) + t * 0.65);
    return (a * 0.5 + b) * 0.028;
}

fn wave_normal(local: vec2<f32>, t: f32) -> vec3<f32> {
    let along = cos(world_angle(vec2<f32>(0.29, 0.29), local) + t * 0.65) * 0.29;
    let dx = (cos(world_angle(vec2<f32>(0.55, 0.0), local) + t * 1.30) * 0.55 * 0.5 + along) * 0.028;
    let dz = (cos(world_angle(vec2<f32>(0.0, 0.42), local) - t * 0.90) * 0.42 * 0.5 + along) * 0.028;
    return normalize(vec3<f32>(-dx, 1.0, -dz));
}

fn toward_viewer(n: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    return select(-n, n, dot(n, -position) > 0.0);
}

const WIND_LEAF: f32 = 0.045;
const WIND_PLANT: f32 = 0.115;
const WIND_SPEED: f32 = 1.0;
const WIND_FREQ_PLANT: f32 = 0.42;
const WIND_FREQ_LEAF: f32 = 0.05;

fn wind_offset(local: vec3<f32>, t: f32, freq: f32) -> vec3<f32> {
    let xz = local.xz;
    let sway = sin(world_angle(vec2<f32>(freq, freq), xz) + t * 1.7)
        + 0.5 * sin(world_angle(vec2<f32>(freq * 1.7, -freq * 1.1), xz) + t * 2.6);
    let lift = cos(world_angle(vec2<f32>(-freq * 0.4, freq * 0.9), xz) + t * 1.3);
    return vec3<f32>(sway, lift * 0.25, lift * 0.8);
}
