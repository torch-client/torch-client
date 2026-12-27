#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}
#import client::vanilla_fog::vanilla_fog_of

@group(1) @binding(1) var sprite_texture: texture_2d<f32>;
@group(1) @binding(2) var sprite_sampler: sampler;
@group(1) @binding(3) var lightmap_texture: texture_2d<f32>;

struct Vertex {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) world_position: vec3<f32>,
};

fn lightmap(block: u32, sky: u32) -> vec3<f32> {
    return textureLoad(lightmap_texture, vec2<i32>(i32(block), i32(sky)), 0).rgb;
}

fn light_at(block: u32, sky: u32) -> vec3<f32> {
#ifdef BUILTIN_SHADERS
    let gain = layer.params[0];
    if gain.a > 0.0 {
        let ambient = lightmap(0u, 0u);
        let torches = max(lightmap(block, 0u) - ambient, vec3(0.0));
        let daylight = max(lightmap(0u, sky) - ambient, vec3(0.0));
        return ambient + torches * gain.a + daylight * gain.rgb;
    }
#endif
    return lightmap(block, sky);
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.world_position = layer_position(vertex.position);
    out.clip_position = layer_clip(out.world_position);
    out.uv = vertex.uv;
    let levels = u32(max(round(length(vertex.normal)), 1.0)) - 1u;
    out.color = vec4(vertex.color.rgb * light_at((levels >> 4u) & 15u, levels & 15u), vertex.color.a);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    var color = textureSampleLevel(sprite_texture, sprite_sampler, in.uv, 0.0) * in.color;
    if color.a < 0.1 {
        discard;
    }
    let haze = layer.params[1];
    if haze.a > 0.0 {
        let ramps = layer.params[2];
        color = vanilla_fog_of(color, in.world_position - view.world_position, haze, ramps.xy, ramps.zw);
    }
    return color;
}
