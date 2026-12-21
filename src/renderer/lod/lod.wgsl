#import bevy_pbr::mesh_functions
#import bevy_pbr::mesh_view_bindings::view
#ifdef DISTANCE_FOG
#import bevy_pbr::mesh_view_bindings::fog
#endif
#import bevy_pbr::view_transformations::position_world_to_clip
#import client::vanilla_fog::{srgb_encode, srgb_decode, vanilla_fog_ramp}

#ifdef TONEMAP_IN_SHADER
#import bevy_core_pipeline::tonemapping::tone_mapping
#endif

struct LodParams {
    first: vec4<f32>,
};

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var<uniform> params: LodParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var lightmap_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var lightmap_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var drawn: texture_2d<f32>;

struct Vertex {
    @builtin(instance_index) instance_index: u32,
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
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    let world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    out.clip_position = position_world_to_clip(world_position.xyz);
    out.world_position = world_position.xyz;
    out.inward = -0.5 * face_normal(vertex.face);
    let light = textureSampleLevel(lightmap_texture, lightmap_sampler, vec2(0.5, 15.5) / 16.0, 0.0).rgb;
    out.color = vec4(srgb_decode(vertex.color.rgb) * light, 1.0);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let chunk = floor((in.world_position.xz + in.inward.xz) / 16.0);
    let texel = vec2<i32>(chunk - params.first.xy);
    let size = vec2<i32>(textureDimensions(drawn));
    if all(texel >= vec2(0)) && all(texel < size) && textureLoad(drawn, texel, 0).r > 0.5 {
        discard;
    }

    var color = in.color;
#ifdef DISTANCE_FOG
    let rel = in.world_position - view.world_position;
    if fog.mode != 0u {
        let environmental = fog.directional_light_color.xy;
        let value = max(
            vanilla_fog_ramp(length(rel), environmental.x, environmental.y),
            vanilla_fog_ramp(max(length(rel.xz), abs(rel.y)), fog.be.x, fog.be.y),
        );
        let mixed = mix(srgb_encode(color.rgb), srgb_encode(fog.base_color.rgb), value * fog.base_color.a);
        color = vec4(srgb_decode(mixed), color.a);
    }
#endif
#ifdef TONEMAP_IN_SHADER
#ifndef TONEMAP_METHOD_NONE
    color = tone_mapping(color, view.color_grading);
#endif
#endif
    return color;
}
