#import client::scene_view::view
#import client::scene_layer::{layer, layer_position, layer_clip}

const TILE: f32 = 256.0;

fn spiral(n: u32) -> vec2<f32> {
    if n == 0u {
        return vec2(0.0);
    }
    let k = i32(floor((1.0 + sqrt(4.0 * f32(n) - 3.0)) * 0.5 + 0.005));
    let m = i32(n) - k * (k - 1);
    let odd = (k & 1) == 1;
    let way = select(-1, 1, odd);
    let corner = select(k / 2, -(k - 1) / 2, odd);
    return vec2(f32(corner + way * min(m, k)), f32(corner + way * max(m - k, 0)));
}

struct Vertex {
    @builtin(instance_index) instance_index: u32,
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec3<f32>,
    @location(1) world_position: vec3<f32>,
};

@vertex
fn vertex(vertex: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let at = spiral(vertex.instance_index) * TILE;
    let sun = normalize(vec3(0.4, 1.0, 0.25));
    let light = 0.45 + 0.55 * max(dot(vertex.normal, sun), 0.0);
    out.color = vertex.color.rgb * light;
    out.world_position = layer_position(vertex.position + vec3(at.x, 0.0, at.y));
    out.clip_position = layer_clip(out.world_position);
    return out;
}

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let dist = length(in.world_position - view.world_position);
    let fog = clamp((dist - layer.params[1].x) / (layer.params[1].y - layer.params[1].x), 0.0, 1.0);
    return vec4(mix(in.color, layer.params[0].rgb, fog), 1.0);
}
