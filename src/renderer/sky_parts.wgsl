#import client::scene_layer::{layer, layer_position, layer_clip}

#ifdef TEXTURED
@group(1) @binding(1) var sprite: texture_2d<f32>;
@group(1) @binding(2) var sprite_sampler: sampler;
#endif

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
#ifdef TEXTURED
    @location(2) uv: vec2<f32>,
#endif
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
#ifdef TEXTURED
    @location(1) uv: vec2<f32>,
#endif
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.clip_position = layer_clip(layer_position(vertex.position));
    out.clip_position.z = 0.0;
    out.color = vertex.color;
#ifdef TEXTURED
    out.uv = vertex.uv;
#endif
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var color = in.color * layer.params[0];
#ifdef TEXTURED
    color *= textureSample(sprite, sprite_sampler, in.uv);
#endif
    return color;
}
