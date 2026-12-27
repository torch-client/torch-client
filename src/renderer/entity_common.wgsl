#define_import_path client::entity_common

struct Instance {
    world_from_local: array<vec4<f32>, 3>,
    tint: vec4<f32>,
    light: vec4<f32>,
    glint_overlay: vec4<f32>,
    bits: vec4<u32>,
#ifdef BUILTIN_SHADERS
    light_floor: vec4<f32>,
    light_block: vec4<f32>,
    light_sky: vec4<f32>,
#endif
};

struct Frame {
    fog_color: vec4<f32>,
    fog_ramps: vec4<f32>,
    diffuse: array<vec4<f32>, 4>,
};

@group(#{INSTANCE_GROUP}) @binding(0) var<uniform> instances: array<Instance, #{INSTANCES}>;
@group(#{INSTANCE_GROUP}) @binding(1) var<uniform> frame: Frame;

@group(#{TEXTURE_GROUP}) @binding(0) var entity_texture: texture_2d<f32>;
@group(#{TEXTURE_GROUP}) @binding(1) var entity_sampler: sampler;

fn entity_position(index: u32, position: vec3<f32>) -> vec3<f32> {
    let p = vec4(position, 1.0);
    return vec3(
        dot(instances[index].world_from_local[0], p),
        dot(instances[index].world_from_local[1], p),
        dot(instances[index].world_from_local[2], p),
    );
}

fn entity_normal(index: u32, normal: vec3<f32>) -> vec3<f32> {
    let x = instances[index].world_from_local[0].xyz;
    let y = instances[index].world_from_local[1].xyz;
    let z = instances[index].world_from_local[2].xyz;
    let yz = cross(y, z);
    let turned = vec3(dot(yz, normal), dot(cross(z, x), normal), dot(cross(x, y), normal));
    if all(turned == vec3(0.0)) {
        return normal;
    }
    return normalize(turned) * select(1.0, -1.0, dot(x, yz) < 0.0);
}
