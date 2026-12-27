#import client::scene_layer::{layer_position, layer_clip}

@group(1) @binding(1) var face: texture_2d<f32>;
@group(1) @binding(2) var face_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = layer_clip(layer_position(vertex.position));
    out.uv = vertex.uv;
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    return vec4(textureSample(face, face_sampler, in.uv).rgb, 1.0);
}
