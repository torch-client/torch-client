#ifdef BUILTIN_SHADERS
#import bevy_pbr::mesh_view_bindings::{view, globals}
#else
#import client::scene_view::{view, globals}
#endif

#ifdef FANCY_SHADERS
#import bevy_pbr::mesh_view_bindings::lights
#import bevy_pbr::mesh_view_types::DIRECTIONAL_LIGHT_FLAGS_SHADOWS_ENABLED_BIT
#import bevy_pbr::shadows::fetch_directional_shadow
#endif

#import client::entity_common::{
    instances, frame, entity_texture, entity_sampler, entity_position, entity_normal,
}
#import client::vanilla_fog::{srgb_encode, srgb_decode, vanilla_fog_of}

const MINECRAFT_LIGHT_POWER: f32 = 0.6;
const MINECRAFT_AMBIENT_LIGHT: f32 = 0.4;

const MODE_CARDINAL: u32 = 0u;
const MODE_EMISSIVE: u32 = 2u;
const MODE_TEXT: u32 = 3u;
const MODE_OUTLINE: u32 = 4u;

#ifdef FANCY_SHADERS
const SUN_GAIN: f32 = 1.60;
const AMBIENT_GAIN: f32 = 0.31;
const BLOCK_GAIN: f32 = 2.20;
const AMBIENT_SHADE_MIX: f32 = 0.55;
const GROUND_TINT: vec3<f32> = vec3(0.85, 0.80, 0.68);
#endif

#ifdef ENTITY_GLINT
#import client::glint::add_glint
@group(#{TEXTURE_GROUP}) @binding(2) var glint_texture: texture_2d<f32>;
@group(#{TEXTURE_GROUP}) @binding(3) var glint_sampler: sampler;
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
    @location(0) rel: vec3<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) accum: vec2<f32>,
    @location(4) @interpolate(flat) light: vec4<f32>,
    @location(5) @interpolate(flat) glint_overlay: vec4<f32>,
    @location(6) @interpolate(flat) bits: vec2<u32>,
#ifdef FANCY_SHADERS
    @location(7) world_normal: vec3<f32>,
    @location(8) @interpolate(flat) instance: u32,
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
    let index = vertex.instance_index;
    let position = entity_position(index, vertex.position);
    out.rel = position - view.world_position;
    out.clip_position = view.clip_from_world * vec4(position, 1.0);
#ifdef SEE_THROUGH
    out.clip_position.z = out.clip_position.w * bitcast<f32>(#{HAND_BAND_FLOOR_BITS}u);
#endif
#ifdef VIEW_LAYERING_BITS
    out.clip_position.z = out.clip_position.z * bitcast<f32>(#{VIEW_LAYERING_BITS}u);
#endif
    out.uv = vertex.uv;

    out.light = instances[index].light;
    out.glint_overlay = instances[index].glint_overlay;
    let bits = instances[index].bits;
    out.bits = bits.xy;
    let tint = instances[index].tint;
    out.color = vertex.color * tint;
#ifdef FANCY_SHADERS
    out.world_normal = entity_normal(index, vertex.normal);
    out.instance = index;
#endif
    if bits.x == MODE_CARDINAL {
#ifdef FANCY_SHADERS
        let normal = out.world_normal;
#else
        let normal = entity_normal(index, vertex.normal);
#endif
        let pair = 2u * bits.z;
        let light = vec2(dot(frame.diffuse[pair].xyz, normal), dot(frame.diffuse[pair + 1u].xyz, normal));
        out.accum = vec2(mix_light_separate(light), mix_light_separate(-light));
    } else if bits.x == MODE_TEXT {
        out.accum = vec2(1.0, 1.0);
    } else if bits.x == MODE_OUTLINE {
        out.accum = vec2(1.0, 1.0);
        out.color = vec4(tint.rgb, 1.0);
    } else {
        out.accum = vec2(vertex.color.a, vertex.color.a);
        out.color = vec4(vertex.color.rgb, 1.0) * tint;
    }
    return out;
}

#ifdef FANCY_SHADERS
fn lighting(in: VertexOutput, is_front: bool, shade: f32) -> vec3<f32> {
    let n = normalize(select(-in.world_normal, in.world_normal, is_front));

    let world_position = vec4(in.rel + view.world_position, 1.0);
    let light_floor = instances[in.instance].light_floor.rgb;
    let light_block = instances[in.instance].light_block.rgb;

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
                ), world_position);
                shadow = fetch_directional_shadow(
                    0u, world_position, n, view_z, in.clip_position.xy);
            }
            sun_visibility = n_o_l * shadow;
        }
    }

    let sky = instances[in.instance].light_sky.rgb;
    let base = light_floor + light_block * BLOCK_GAIN;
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
    if in.bits.x == MODE_OUTLINE {
        if color.a == 0.0 {
            discard;
        }
        return in.color;
    }
    let tested = select(color.a, color.a * in.color.a, in.bits.x == MODE_TEXT);
    if tested < in.light.a {
        discard;
    }
    let shade = select(in.accum.y, in.accum.x, is_front);
    color = color * in.color;
#ifndef FANCY_SHADERS
    color = vec4(color.rgb * shade, color.a);
#endif
    if in.glint_overlay.w < 1.0 {
        let overlay_color = mix(vec3(1.0, 0.0, 0.0), vec3(1.0), f32(in.bits.y));
        let mixed_srgb = mix(overlay_color, srgb_encode(color.rgb), in.glint_overlay.w);
        color = vec4(srgb_decode(mixed_srgb), color.a);
    }
    if in.bits.x != MODE_EMISSIVE {
#ifdef FANCY_SHADERS
        color = vec4(color.rgb * lighting(in, is_front, shade), color.a);
#else
        color = vec4(color.rgb * in.light.rgb, color.a);
#endif
    }
#ifdef ENTITY_GLINT
    color = vec4(
        add_glint(
            color.rgb, in.uv, in.glint_overlay.xy, in.glint_overlay.z, globals.time, glint_texture, glint_sampler,
        ),
        max(color.a, in.glint_overlay.z),
    );
#endif
    return vanilla_fog_of(color, in.rel, frame.fog_color, frame.fog_ramps.xy, frame.fog_ramps.zw);
}
