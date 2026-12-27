#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}
#import client::vanilla_fog::{srgb_decode, vanilla_fog_of}

@group(1) @binding(1) var lightmap_texture: texture_2d<f32>;
@group(1) @binding(2) var lightmap_sampler: sampler;
@group(1) @binding(3) var drawn: texture_2d<f32>;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) face: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world_position: vec3<f32>,
    @location(2) @interpolate(flat) inward: vec3<f32>,
};

fn face_normal(face: u32) -> vec3<f32> {
    if face == 0u { return vec3(0.0, -1.0, 0.0); }
    if face == 1u { return vec3(0.0, 1.0, 0.0); }
    if face == 2u { return vec3(0.0, 0.0, -1.0); }
    if face == 3u { return vec3(0.0, 0.0, 1.0); }
    if face == 4u { return vec3(-1.0, 0.0, 0.0); }
    return vec3(1.0, 0.0, 0.0);
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = layer_position(vertex.position);
    out.clip_position = layer_clip(out.world_position);
    out.inward = -0.5 * face_normal(vertex.face & 255u);
    let shade = f32((vertex.face >> 8u) & 255u) / 255.0;
    let levels = u32(round(vertex.color.a * 255.0));
    let at = (vec2(f32(levels & 15u), f32(levels >> 4u)) + 0.5) / 16.0;
    let light = textureSampleLevel(lightmap_texture, lightmap_sampler, at, 0.0).rgb;
    out.color = vec4(srgb_decode(vertex.color.rgb * shade) * light, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let chunk = floor((in.world_position.xz + in.inward.xz) / 16.0);
    let texel = vec2<i32>(chunk - layer.params[0].xy);
    let size = vec2<i32>(textureDimensions(drawn));
    if all(texel >= vec2(0)) && all(texel < size) && textureLoad(drawn, texel, 0).r > 0.5 {
        discard;
    }

    let ramps = layer.params[2];
    return vanilla_fog_of(in.color, in.world_position - view.world_position, layer.params[1], ramps.xy, ramps.zw);
}
