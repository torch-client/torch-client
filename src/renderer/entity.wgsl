#import bevy_pbr::mesh_functions
#import bevy_pbr::mesh_view_bindings::view
#ifdef DISTANCE_FOG
#import bevy_pbr::mesh_view_bindings::fog
#endif
#import bevy_pbr::view_transformations::position_world_to_clip

#ifdef FANCY_SHADERS
#import bevy_pbr::mesh_view_bindings::lights
#import bevy_pbr::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT
#import bevy_pbr::shadows
#endif

#ifdef TONEMAP_IN_SHADER
#import bevy_core_pipeline::tonemapping::tone_mapping
#endif

#import client::vanilla_fog::{srgb_encode, srgb_decode}
#ifdef DISTANCE_FOG
#import client::vanilla_fog::vanilla_fog
#endif

const MINECRAFT_LIGHT_POWER: f32 = 0.6;
const MINECRAFT_AMBIENT_LIGHT: f32 = 0.4;

const MODE_CARDINAL: u32 = 0u;
const MODE_FLAT: u32 = 1u;
const MODE_EMISSIVE: u32 = 2u;
const MODE_TEXT: u32 = 3u;
const MODE_OUTLINE: u32 = 4u;

struct Params {
    tint: vec4<f32>,
    light: vec4<f32>,
    light0: vec4<f32>,
    light1: vec4<f32>,
    light_floor: vec4<f32>,
    light_block: vec4<f32>,
    light_sky: vec4<f32>,
    glint: vec4<f32>,
    mode: u32,
};

#ifdef FANCY_SHADERS
const SUN_GAIN: f32 = 1.60;
const AMBIENT_GAIN: f32 = 0.31;
const BLOCK_GAIN: f32 = 2.20;
const AMBIENT_SHADE_MIX: f32 = 0.55;
const GROUND_TINT: vec3<f32> = vec3(0.85, 0.80, 0.68);
#endif

@group(#{MATERIAL_BIND_GROUP}) @binding(0) var entity_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(1) var entity_sampler: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(2) var<uniform> params: Params;

#ifdef ENTITY_GLINT
#import client::glint::add_glint
@group(#{MATERIAL_BIND_GROUP}) @binding(3) var glint_texture: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(4) var glint_sampler: sampler;
#endif

#ifdef VERTEX_LIGHT
@group(#{MATERIAL_BIND_GROUP}) @binding(5) var lightmap_texture: texture_2d<f32>;
#endif

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) accum: vec2<f32>,
#ifdef FANCY_SHADERS
    @location(4) world_normal: vec3<f32>,
#endif
#ifdef VERTEX_LIGHT
    @location(5) light: vec3<f32>,
#ifdef FANCY_SHADERS
    @location(6) light_sky: vec3<f32>,
#endif
#endif
};

fn mix_light_separate(light: vec2<f32>) -> f32 {
    let clamped = max(vec2(0.0), light);
    return min(
        1.0,
        (clamped.x + clamped.y) * MINECRAFT_LIGHT_POWER + MINECRAFT_AMBIENT_LIGHT,
    );
}

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let world_from_local = mesh_functions::get_world_from_local(vertex.instance_index);
    out.world_position =
        mesh_functions::mesh_position_local_to_world(world_from_local, vec4(vertex.position, 1.0));
    out.clip_position = position_world_to_clip(out.world_position.xyz);
#ifdef SEE_THROUGH
    out.clip_position.z = out.clip_position.w * bitcast<f32>(#{HAND_BAND_FLOOR_BITS}u);
#endif
#ifdef VIEW_LAYERING_BITS
    out.clip_position.z = out.clip_position.z * bitcast<f32>(#{VIEW_LAYERING_BITS}u);
#endif
    out.uv = vertex.uv;

    let normal = mesh_functions::mesh_normal_local_to_world(vertex.normal, vertex.instance_index);
    out.color = vertex.color;
    if params.mode == MODE_CARDINAL {
        let light = vec2(dot(params.light0.xyz, normal), dot(params.light1.xyz, normal));
        out.accum = vec2(mix_light_separate(light), mix_light_separate(-light));
    } else if params.mode == MODE_TEXT {
        out.accum = vec2(1.0, 1.0);
        out.color = vertex.color;
    } else {
        out.accum = vec2(vertex.color.a, vertex.color.a);
        out.color = vec4(vertex.color.rgb, 1.0);
    }
#ifdef FANCY_SHADERS
    out.world_normal = normal;
#endif
#ifdef VERTEX_LIGHT
    let light_code = u32(max(round(length(vertex.normal)), 1.0)) - 1u;
    let levels = vec2<i32>(i32((light_code >> 4u) & 15u), i32(light_code & 15u));
#ifdef FANCY_SHADERS
    let floor_light = textureLoad(lightmap_texture, vec2<i32>(0, 0), 0).rgb;
    let block_light =
        max(textureLoad(lightmap_texture, vec2<i32>(levels.x, 0), 0).rgb - floor_light, vec3(0.0));
    out.light = floor_light + block_light * BLOCK_GAIN;
    out.light_sky =
        max(textureLoad(lightmap_texture, vec2<i32>(0, levels.y), 0).rgb - floor_light, vec3(0.0));
#else
    out.light = textureLoad(lightmap_texture, levels, 0).rgb;
#endif
#endif
    return out;
}

#ifdef FANCY_SHADERS
fn lighting(in: VertexOutput, is_front: bool, shade: f32) -> vec3<f32> {
    let n = normalize(select(-in.world_normal, in.world_normal, is_front));

    var sun_visibility = 0.0;
    var sun_color = vec3(0.0);
    if lights.n_directional_lights > 0u {
        let light = &lights.directional_lights[0];
        sun_color = (*light).color.rgb;
        let n_o_l = saturate(dot(n, (*light).direction_to_light));
        if n_o_l > 0.0 {
            var shadow = 1.0;
            if ((*light).flags & DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT) != 0u {
                let view_z = dot(vec4(
                    view.view_from_world[0].z,
                    view.view_from_world[1].z,
                    view.view_from_world[2].z,
                    view.view_from_world[3].z,
                ), in.world_position);
                shadow = shadows::fetch_directional_shadow(
                    0u, in.world_position, n, view_z, in.clip_position.xy);
            }
            sun_visibility = n_o_l * shadow;
        }
    }

#ifdef VERTEX_LIGHT
    let sky = in.light_sky;
    let base = in.light;
#else
    let sky = params.light_sky.rgb;
    let base = params.light_floor.rgb + params.light_block.rgb * BLOCK_GAIN;
#endif
    let hemisphere = mix(GROUND_TINT, lights.ambient_color.rgb, n.y * 0.5 + 0.5);
    let ambient = sky * AMBIENT_GAIN * hemisphere * mix(1.0, shade, AMBIENT_SHADE_MIX);
    let direct = sky * SUN_GAIN * sun_color * sun_visibility;
    return base * shade
        + ambient
        + direct;
}
#endif

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    var color = textureSampleLevel(entity_texture, entity_sampler, in.uv, 0.0);
    if params.mode == MODE_OUTLINE {
        if color.a == 0.0 {
            discard;
        }
        return vec4(params.tint.rgb, 1.0);
    }
    if color.a < params.light.a {
        discard;
    }
    let shade = select(in.accum.y, in.accum.x, is_front);
    color = color * in.color * params.tint;
#ifndef FANCY_SHADERS
    color = vec4(color.rgb * shade, color.a);
#endif
    if params.light1.w < 1.0 {
        let overlay_color = mix(vec3(1.0, 0.0, 0.0), vec3(1.0), params.light0.w);
        let mixed_srgb = mix(overlay_color, srgb_encode(color.rgb), params.light1.w);
        color = vec4(srgb_decode(mixed_srgb), color.a);
    }
    if params.mode != MODE_EMISSIVE {
#ifdef FANCY_SHADERS
        color = vec4(color.rgb * lighting(in, is_front, shade), color.a);
#else
#ifdef VERTEX_LIGHT
        color = vec4(color.rgb * in.light, color.a);
#else
        color = vec4(color.rgb * params.light.rgb, color.a);
#endif
#endif
    }
#ifdef ENTITY_GLINT
    color = vec4(
        add_glint(color.rgb, in.uv, params.glint.xy, params.glint.z, glint_texture, glint_sampler),
        max(color.a, params.glint.z),
    );
#endif
#ifdef DISTANCE_FOG
    if fog.mode != 0u {
        color = vanilla_fog(color, in.world_position.xyz - view.world_position);
    }
#endif
#ifdef TONEMAP_IN_SHADER
#ifndef TONEMAP_METHOD_NONE
    color = tone_mapping(color, view.color_grading);
#endif
#endif
    return color;
}
