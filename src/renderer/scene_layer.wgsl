#define_import_path client::scene_layer

#import client::scene_view::view

struct Layer {
    world_from_local: mat4x4<f32>,
    params: array<vec4<f32>, 3>,
};

@group(1) @binding(0) var<uniform> layer: Layer;

fn layer_position(position: vec3<f32>) -> vec3<f32> {
    return (layer.world_from_local * vec4<f32>(position, 1.0)).xyz;
}

fn layer_clip(position: vec3<f32>) -> vec4<f32> {
    return view.clip_from_world * vec4<f32>(position, 1.0);
}
