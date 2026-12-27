#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}
#import client::vanilla_fog::{srgb_encode, srgb_decode, vanilla_fog_of}

@group(1) @binding(1) var atlas: texture_2d<f32>;
@group(1) @binding(2) var atlas_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_position: vec3<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = layer_position(vertex.position);
    out.clip_position = layer_clip(out.world_position);
    out.uv = vertex.uv;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSampleLevel(atlas, atlas_sampler, in.uv, 0.0);
    if texel.a < 0.1 {
        discard;
    }
    let ramps = layer.params[2];
    let color = vanilla_fog_of(texel, in.world_position - view.world_position, layer.params[1], ramps.xy, ramps.zw);
    return vec4(srgb_decode(2.0 * srgb_encode(color.rgb)) * 0.5, color.a);
}
