#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}
#import client::vanilla_fog::{srgb_decode, vanilla_fog_of}

@group(1) @binding(1) var sky_texture: texture_2d<f32>;
@group(1) @binding(2) var sky_sampler: sampler;
@group(1) @binding(3) var portal_texture: texture_2d<f32>;
@group(1) @binding(4) var portal_sampler: sampler;

var<private> COLORS: array<vec3<f32>, 16> = array<vec3<f32>, 16>(
    vec3(0.022087, 0.098399, 0.110818),
    vec3(0.011892, 0.095924, 0.089485),
    vec3(0.027636, 0.101689, 0.100326),
    vec3(0.046564, 0.109883, 0.114838),
    vec3(0.064901, 0.117696, 0.097189),
    vec3(0.063761, 0.086895, 0.123646),
    vec3(0.084817, 0.111994, 0.166380),
    vec3(0.097489, 0.154120, 0.091064),
    vec3(0.106152, 0.131144, 0.195191),
    vec3(0.097721, 0.110188, 0.187229),
    vec3(0.133516, 0.138278, 0.148582),
    vec3(0.070006, 0.243332, 0.235792),
    vec3(0.196766, 0.142899, 0.214696),
    vec3(0.047281, 0.315338, 0.321970),
    vec3(0.204675, 0.390010, 0.302066),
    vec3(0.080955, 0.314821, 0.661491),
);

const SCALE_TRANSLATE: mat4x4<f32> = mat4x4<f32>(
    0.5, 0.0, 0.0, 0.25,
    0.0, 0.5, 0.0, 0.25,
    0.0, 0.0, 1.0, 0.0,
    0.0, 0.0, 0.0, 1.0,
);

struct Vertex {
    @location(0) position: vec3<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) tex_proj: vec4<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = layer_position(vertex.position);
    out.clip_position = layer_clip(out.world_position);
    let clip = out.clip_position;
    out.tex_proj = vec4((clip.x + clip.w) * 0.5, (clip.y + clip.w) * 0.5, clip.z, clip.w);
    return out;
}

fn rotate_z(radians: f32) -> mat2x2<f32> {
    return mat2x2<f32>(cos(radians), -sin(radians), sin(radians), cos(radians));
}

fn end_portal_layer(n: f32) -> mat4x4<f32> {
    let translate = mat4x4<f32>(
        1.0, 0.0, 0.0, 17.0 / n,
        0.0, 1.0, 0.0, (2.0 + n / 1.5) * (layer.params[0].x * 1.5),
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.0, 0.0, 1.0,
    );
    let rotate = rotate_z(radians((n * n * 4321.0 + n * 9.0) * 2.0));
    let scale = (4.5 - n / 4.0) * 2.0;
    let m = mat2x2<f32>(scale, 0.0, 0.0, scale) * rotate;
    let embedded = mat4x4<f32>(
        vec4(m[0], 0.0, 0.0),
        vec4(m[1], 0.0, 0.0),
        vec4(0.0, 0.0, 1.0, 0.0),
        vec4(0.0, 0.0, 0.0, 1.0),
    );
    return embedded * translate * SCALE_TRANSLATE;
}

fn sample_proj(t: texture_2d<f32>, s: sampler, coord: vec4<f32>) -> vec3<f32> {
    return textureSampleLevel(t, s, coord.xy / coord.w, 0.0).rgb;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var color = sample_proj(sky_texture, sky_sampler, in.tex_proj) * COLORS[0];
    let layers = i32(layer.params[0].y);
    for (var i = 0; i < layers; i++) {
        let coord = in.tex_proj * end_portal_layer(f32(i + 1));
        color += sample_proj(portal_texture, portal_sampler, coord) * COLORS[i];
    }
    let ramps = layer.params[2];
    let rel = in.world_position - view.world_position;
    return vanilla_fog_of(vec4(srgb_decode(color), 1.0), rel, layer.params[1], ramps.xy, ramps.zw);
}
