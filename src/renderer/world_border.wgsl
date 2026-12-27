#import client::scene_view::{view, globals}
#import client::scene_layer::{layer, layer_position, layer_clip}

@group(1) @binding(1) var forcefield_texture: texture_2d<f32>;
@group(1) @binding(2) var forcefield_sampler: sampler;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) wall: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) alpha: f32,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let cam = view.world_position;
    let b = layer.params[0];
    let rd = layer.params[1].a;
    var distances = vec4(b.w - cam.z, cam.x - b.x, cam.z - b.z, b.y - cam.x);
    if distances[vertex.wall] >= rd {
        out.clip_position = vec4(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    out.clip_position = layer_clip(layer_position(vertex.position));

    out.uv = vertex.uv + fract(globals.time / 3.0);

    let nearest = min(min(distances.x, distances.y), min(distances.z, distances.w));
    out.alpha = clamp(pow(max(1.0 - nearest / rd, 0.0), 4.0), 0.0, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel = textureSample(forcefield_texture, forcefield_sampler, in.uv);
    if texel.a == 0.0 {
        discard;
    }
    return texel * vec4(layer.params[1].rgb, in.alpha);
}
