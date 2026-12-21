struct EspView {
    clip_from_world: mat4x4<f32>,
    camera: vec3<f32>,
    band_floor: f32,
    line: vec4<f32>,
}

@group(0) @binding(0) var<uniform> esp: EspView;

struct EspVertex {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) word: u32,
}

struct EspVaryings {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) edges: u32,
    @location(3) fade: f32,
}

fn project(in: EspVertex) -> EspVaryings {
    var out: EspVaryings;
    out.clip = esp.clip_from_world * vec4<f32>(in.position, 1.0);
    out.color = face_color(in.word, in.color);
    out.uv = corner_uv(in.word);
    out.edges = edge_bits(in.word);
    out.fade = fade_of(in.word, distance(in.position, esp.camera));
    return out;
}

@vertex
fn vertex_tested(in: EspVertex) -> EspVaryings {
    return project(in);
}

@vertex
fn vertex_through(in: EspVertex) -> EspVaryings {
    var out = project(in);
    out.clip.z = out.clip.w * esp.band_floor;
    return out;
}

@fragment
fn fragment(in: EspVaryings) -> @location(0) vec4<f32> {
    let color = box_color(in.color, in.uv, in.edges, in.fade, esp.line.x);
    if color.a < 0.004 {
        discard;
    }
    return color;
}
