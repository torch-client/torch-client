#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}
#import client::vanilla_fog::vanilla_fog_of

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world_position: vec3<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = layer_position(vertex.position);
    out.clip_position = layer_clip(out.world_position);
    out.color = vertex.color * layer.params[0];
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let ramps = layer.params[2];
    return vanilla_fog_of(in.color, in.world_position - view.world_position, layer.params[1], ramps.xy, ramps.zw);
}
