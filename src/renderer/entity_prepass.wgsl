#import bevy_pbr::view_transformations::position_world_to_clip
#import client::entity_common::{instances, entity_texture, entity_sampler, entity_position}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) cutoff: f32,
#ifdef UNCLIPPED_DEPTH_ORTHO_EMULATION
    @location(2) unclipped_depth: f32,
#endif
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    out.position = position_world_to_clip(entity_position(vertex.instance_index, vertex.position));
    out.cutoff = instances[vertex.instance_index].light.a;
    out.uv = vertex.uv;

#ifdef UNCLIPPED_DEPTH_ORTHO_EMULATION
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
#endif
    return out;
}

fn casts(uv: vec2<f32>, cutoff: f32) -> bool {
    return textureSampleLevel(entity_texture, entity_sampler, uv, 0.0).a >= cutoff;
}

#ifdef UNCLIPPED_DEPTH_ORTHO_EMULATION
@fragment
fn fragment(in: VertexOutput) -> @builtin(frag_depth) f32 {
    if !casts(in.uv, in.cutoff) {
        discard;
    }
    return in.unclipped_depth;
}
#else
@fragment
fn fragment(in: VertexOutput) {
    if !casts(in.uv, in.cutoff) {
        discard;
    }
}
#endif
