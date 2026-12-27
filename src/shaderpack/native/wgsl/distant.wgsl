struct torch_distant_in {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) face: u32,
    @location(3) corner: vec3<f32>,
}

@group(3) @binding(0) var<uniform> torch_distant_eye: vec4<f32>;
@group(3) @binding(1) var torch_distant_drawn: texture_2d<f32>;

fn torch_distant_normal(torch_face: u32) -> vec3<f32> {
    if torch_face == 0u { return vec3<f32>(0.0, -1.0, 0.0); }
    if torch_face == 1u { return vec3<f32>(0.0, 1.0, 0.0); }
    if torch_face == 2u { return vec3<f32>(0.0, 0.0, -1.0); }
    if torch_face == 3u { return vec3<f32>(0.0, 0.0, 1.0); }
    if torch_face == 4u { return vec3<f32>(-1.0, 0.0, 0.0); }
    return vec3<f32>(1.0, 0.0, 0.0);
}

fn torch_distant_linear(torch_c: vec3<f32>) -> vec3<f32> {
    let torch_high = pow((torch_c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(torch_high, torch_c / 12.92, torch_c <= vec3<f32>(0.04045));
}

@vertex
fn torch_distant_vertex(torch_in: torch_distant_in) -> torch_terrain_varyings {
    let torch_normal = torch_distant_normal(torch_in.face & 255u);
    let torch_nibbles = u32(round(torch_in.color.a * 255.0));
    let torch_levels = vec2<f32>(f32(torch_nibbles & 15u), f32(torch_nibbles >> 4u));
    var torch_out: torch_terrain_varyings;
    torch_out.position = torch_in.corner + torch_in.position;
    torch_out.color = vec4<f32>(torch_distant_linear(torch_in.color.rgb), f32((torch_in.face >> 8u) & 255u) / 255.0);
    torch_out.light = torch_levels / 15.0;
    torch_out.normal = torch_normal;
    torch_out.tangent = select(vec4<f32>(1.0, 0.0, 0.0, 1.0), vec4<f32>(0.0, 0.0, 1.0, 1.0), torch_normal.x != 0.0);
    torch_out = torch_terrain_lit(torch_out, vec4<f32>(torch_levels * (16.0 / 255.0), 0.0, 0.0));
    torch_out.clip = frame.camera.projection * (frame.camera.view * vec4<f32>(torch_out.position, 1.0));
    return torch_out;
}

fn torch_distant_base(torch_v: torch_terrain_varyings) -> Surface {
    return Surface(vec4<f32>(torch_v.color.rgb, 1.0), torch_v.normal, torch_v.light, 0.0, 1.0, 0.0, 0u, vec4<f32>(0.0));
}

fn torch_distant_hidden(torch_v: torch_terrain_varyings) -> bool {
    let torch_at = torch_v.position.xz - 0.5 * torch_v.normal.xz + torch_distant_eye.xy;
    let torch_texel = vec2<i32>(floor(torch_at / 16.0));
    let torch_size = vec2<i32>(textureDimensions(torch_distant_drawn));
    if any(torch_texel < vec2<i32>(0)) || any(torch_texel >= torch_size) {
        return false;
    }
    return textureLoad(torch_distant_drawn, torch_texel, 0).r > 0.5;
}
