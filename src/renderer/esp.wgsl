#import client::scene_view::view
#import client::scene_layer::{layer_position, layer_clip}
#import client::esp_common::{corner_uv, edge_bits, fade_of, face_color, box_color}

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) packed: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) edges: u32,
    @location(3) fade: f32,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let position = layer_position(vertex.position);
    out.clip_position = layer_clip(position);
#ifndef DEPTH_TESTED
    out.clip_position.z = out.clip_position.w * bitcast<f32>(#{HAND_BAND_FLOOR_BITS}u);
#endif

    out.uv = corner_uv(vertex.packed);
    out.edges = edge_bits(vertex.packed);
    out.fade = fade_of(vertex.packed, distance(position, view.world_position));
    out.color = face_color(vertex.packed, vertex.color);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = box_color(in.color, in.uv, in.edges, in.fade);

    if color.a < 0.004 {
        discard;
    }
    return color;
}
