#import client::scene_layer::{layer, layer_position}
#import client::scene_view::{view, globals}
#ifdef GLINT
#import client::glint::add_glint
#endif

@group(1) @binding(1) var piece: texture_2d<f32>;
@group(1) @binding(2) var piece_sampler: sampler;
#ifdef GLINT
@group(1) @binding(3) var glint_texture: texture_2d<f32>;
@group(1) @binding(4) var glint_sampler: sampler;
#endif

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    let hand_near = bitcast<f32>(#{HAND_NEAR_BITS}u);
    let hand_fov = bitcast<f32>(#{HAND_FOV_BITS}u);
    let hand_band = bitcast<f32>(#{HAND_BAND_BITS}u);

    let p = layer_position(vertex.position);
    let aspect = view.viewport.z / view.viewport.w;
    let f = 1.0 / tan(hand_fov * 0.5);
    let w = -p.z;

    var out: VertexOutput;
    out.clip_position = vec4<f32>(p.x * f / aspect, p.y * f, w * (1.0 - hand_band) + hand_band * hand_near, w);
    out.uv = vertex.uv;
    out.color = vertex.color * layer.params[0];
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var color = in.color * textureSample(piece, piece_sampler, in.uv);
#ifdef CUTOUT
    if color.a < 0.1 {
        discard;
    }
    color.a = 1.0;
#endif
#ifdef GLINT
    let glint = layer.params[1];
    if glint.z > 0.0 {
        color = vec4<f32>(
            add_glint(color.rgb, in.uv, glint.xy, glint.z, globals.time, glint_texture, glint_sampler),
            color.a,
        );
    }
#endif
    return color;
}
