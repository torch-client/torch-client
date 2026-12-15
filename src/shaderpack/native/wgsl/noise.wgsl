fn torch_pcg2(torch_v: vec2<u32>) -> vec2<u32> {
    var torch_h = torch_v * 1664525u + 1013904223u;
    torch_h.x += torch_h.y * 1664525u;
    torch_h.y += torch_h.x * 1664525u;
    torch_h ^= torch_h >> vec2<u32>(16u);
    torch_h.x += torch_h.y * 1664525u;
    torch_h.y += torch_h.x * 1664525u;
    torch_h ^= torch_h >> vec2<u32>(16u);
    return torch_h;
}

fn torch_pcg3(torch_v: vec3<u32>) -> vec3<u32> {
    var torch_h = torch_v * 1664525u + 1013904223u;
    torch_h.x += torch_h.y * torch_h.z;
    torch_h.y += torch_h.z * torch_h.x;
    torch_h.z += torch_h.x * torch_h.y;
    torch_h ^= torch_h >> vec3<u32>(16u);
    torch_h.x += torch_h.y * torch_h.z;
    torch_h.y += torch_h.z * torch_h.x;
    torch_h.z += torch_h.x * torch_h.y;
    return torch_h;
}

fn torch_unit(torch_h: u32) -> f32 {
    return f32(torch_h >> 8u) * (1.0 / 16777216.0);
}

fn torch_unit2(torch_h: vec2<u32>) -> vec2<f32> {
    return vec2<f32>(torch_h >> vec2<u32>(8u)) * (1.0 / 16777216.0);
}

fn torch_unit3(torch_h: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(torch_h >> vec3<u32>(8u)) * (1.0 / 16777216.0);
}

fn torch_cell2(torch_c: vec2<i32>) -> vec2<u32> {
    return torch_pcg2(bitcast<vec2<u32>>(torch_c));
}

fn torch_cell3(torch_c: vec3<i32>) -> vec3<u32> {
    return torch_pcg3(bitcast<vec3<u32>>(torch_c));
}

fn torch_fade2(torch_t: vec2<f32>) -> vec2<f32> {
    return torch_t * torch_t * torch_t * (torch_t * (torch_t * 6.0 - 15.0) + 10.0);
}

fn torch_fade3(torch_t: vec3<f32>) -> vec3<f32> {
    return torch_t * torch_t * torch_t * (torch_t * (torch_t * 6.0 - 15.0) + 10.0);
}

fn hash21(p: vec2<f32>) -> f32 {
    return torch_unit(torch_pcg2(bitcast<vec2<u32>>(p)).x);
}

fn hash22(p: vec2<f32>) -> vec2<f32> {
    return torch_unit2(torch_pcg2(bitcast<vec2<u32>>(p)));
}

fn hash31(p: vec3<f32>) -> f32 {
    return torch_unit(torch_pcg3(bitcast<vec3<u32>>(p)).x);
}

fn hash33(p: vec3<f32>) -> vec3<f32> {
    return torch_unit3(torch_pcg3(bitcast<vec3<u32>>(p)));
}

fn torch_value2(torch_c: vec2<i32>) -> f32 {
    return torch_unit(torch_cell2(torch_c).x);
}

fn torch_value3(torch_c: vec3<i32>) -> f32 {
    return torch_unit(torch_cell3(torch_c).x);
}

fn value_noise2(p: vec2<f32>) -> f32 {
    let torch_i = floor(p);
    let torch_c = vec2<i32>(torch_i);
    let torch_u = torch_fade2(p - torch_i);
    let torch_y0 = mix(torch_value2(torch_c), torch_value2(torch_c + vec2<i32>(1, 0)), torch_u.x);
    let torch_y1 = mix(torch_value2(torch_c + vec2<i32>(0, 1)), torch_value2(torch_c + vec2<i32>(1, 1)), torch_u.x);
    return mix(torch_y0, torch_y1, torch_u.y);
}

fn value_noise3(p: vec3<f32>) -> f32 {
    let torch_i = floor(p);
    let torch_c = vec3<i32>(torch_i);
    let torch_u = torch_fade3(p - torch_i);
    let torch_a = mix(torch_value3(torch_c), torch_value3(torch_c + vec3<i32>(1, 0, 0)), torch_u.x);
    let torch_b = mix(torch_value3(torch_c + vec3<i32>(0, 1, 0)), torch_value3(torch_c + vec3<i32>(1, 1, 0)), torch_u.x);
    let torch_d = mix(torch_value3(torch_c + vec3<i32>(0, 0, 1)), torch_value3(torch_c + vec3<i32>(1, 0, 1)), torch_u.x);
    let torch_e = mix(torch_value3(torch_c + vec3<i32>(0, 1, 1)), torch_value3(torch_c + vec3<i32>(1, 1, 1)), torch_u.x);
    return mix(mix(torch_a, torch_b, torch_u.y), mix(torch_d, torch_e, torch_u.y), torch_u.z);
}

fn torch_grad2(torch_h: u32, torch_f: vec2<f32>) -> f32 {
    let torch_s = 1.0 - 2.0 * vec2<f32>(f32(torch_h & 1u), f32((torch_h >> 1u) & 1u));
    let torch_axis = select(vec2<f32>(torch_s.x, 0.0), vec2<f32>(0.0, torch_s.y), (torch_h & 8u) != 0u);
    let torch_g = select(torch_s * 0.70710678, torch_axis, (torch_h & 4u) != 0u);
    return dot(torch_g, torch_f);
}

fn torch_grad3(torch_h: u32, torch_f: vec3<f32>) -> f32 {
    let torch_k = torch_h & 15u;
    let torch_u = select(torch_f.y, torch_f.x, torch_k < 8u);
    let torch_v = select(select(torch_f.z, torch_f.x, torch_k == 12u || torch_k == 14u), torch_f.y, torch_k < 4u);
    return select(-torch_u, torch_u, (torch_k & 1u) == 0u) + select(-torch_v, torch_v, (torch_k & 2u) == 0u);
}

fn torch_corner2(torch_c: vec2<i32>, torch_o: vec2<i32>, torch_f: vec2<f32>) -> f32 {
    return torch_grad2(torch_cell2(torch_c + torch_o).x, torch_f - vec2<f32>(torch_o));
}

fn torch_corner3(torch_c: vec3<i32>, torch_o: vec3<i32>, torch_f: vec3<f32>) -> f32 {
    return torch_grad3(torch_cell3(torch_c + torch_o).x, torch_f - vec3<f32>(torch_o));
}

fn torch_gradient2(p: vec2<f32>) -> f32 {
    let torch_i = floor(p);
    let torch_c = vec2<i32>(torch_i);
    let torch_f = p - torch_i;
    let torch_u = torch_fade2(torch_f);
    let torch_y0 = mix(torch_corner2(torch_c, vec2<i32>(0, 0), torch_f), torch_corner2(torch_c, vec2<i32>(1, 0), torch_f), torch_u.x);
    let torch_y1 = mix(torch_corner2(torch_c, vec2<i32>(0, 1), torch_f), torch_corner2(torch_c, vec2<i32>(1, 1), torch_f), torch_u.x);
    return mix(torch_y0, torch_y1, torch_u.y) * 0.70710678;
}

fn torch_gradient3(p: vec3<f32>) -> f32 {
    let torch_i = floor(p);
    let torch_c = vec3<i32>(torch_i);
    let torch_f = p - torch_i;
    let torch_u = torch_fade3(torch_f);
    let torch_a = mix(torch_corner3(torch_c, vec3<i32>(0, 0, 0), torch_f), torch_corner3(torch_c, vec3<i32>(1, 0, 0), torch_f), torch_u.x);
    let torch_b = mix(torch_corner3(torch_c, vec3<i32>(0, 1, 0), torch_f), torch_corner3(torch_c, vec3<i32>(1, 1, 0), torch_f), torch_u.x);
    let torch_d = mix(torch_corner3(torch_c, vec3<i32>(0, 0, 1), torch_f), torch_corner3(torch_c, vec3<i32>(1, 0, 1), torch_f), torch_u.x);
    let torch_e = mix(torch_corner3(torch_c, vec3<i32>(0, 1, 1), torch_f), torch_corner3(torch_c, vec3<i32>(1, 1, 1), torch_f), torch_u.x);
    let torch_n = mix(mix(torch_a, torch_b, torch_u.y), mix(torch_d, torch_e, torch_u.y), torch_u.z);
    return 0.5 * torch_n;
}

fn gradient_noise2(p: vec2<f32>) -> f32 {
    return clamp(0.5 + torch_gradient2(p), 0.0, 1.0);
}

fn gradient_noise3(p: vec3<f32>) -> f32 {
    return clamp(0.5 + torch_gradient3(p), 0.0, 1.0);
}

fn torch_simplex_corner(torch_c: vec2<i32>, torch_x: vec2<f32>) -> f32 {
    let torch_t = max(0.5 - dot(torch_x, torch_x), 0.0);
    let torch_t2 = torch_t * torch_t;
    return torch_t2 * torch_t2 * torch_grad3(torch_cell2(torch_c).x, vec3<f32>(torch_x, 0.0));
}

fn simplex_noise2(p: vec2<f32>) -> f32 {
    let torch_skew = 0.36602540378;
    let torch_unskew = 0.21132486540;
    let torch_i = floor(p + (p.x + p.y) * torch_skew);
    let torch_x0 = p - torch_i + (torch_i.x + torch_i.y) * torch_unskew;
    let torch_o = select(vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 0.0), torch_x0.x > torch_x0.y);
    let torch_x1 = torch_x0 - torch_o + torch_unskew;
    let torch_x2 = torch_x0 - 1.0 + 2.0 * torch_unskew;
    let torch_c = vec2<i32>(torch_i);
    let torch_n = torch_simplex_corner(torch_c, torch_x0)
        + torch_simplex_corner(torch_c + vec2<i32>(torch_o), torch_x1)
        + torch_simplex_corner(torch_c + vec2<i32>(1, 1), torch_x2);
    return clamp(0.5 + 35.0 * torch_n, 0.0, 1.0);
}

fn cell_noise2(p: vec2<f32>) -> vec2<f32> {
    let torch_i = floor(p);
    let torch_c = vec2<i32>(torch_i);
    let torch_f = p - torch_i;
    var torch_d = vec2<f32>(64.0);
    for (var torch_y = -1; torch_y <= 1; torch_y += 1) {
        for (var torch_x = -1; torch_x <= 1; torch_x += 1) {
            let torch_o = vec2<i32>(torch_x, torch_y);
            let torch_r = vec2<f32>(torch_o) + torch_unit2(torch_cell2(torch_c + torch_o)) - torch_f;
            let torch_l = dot(torch_r, torch_r);
            if torch_l < torch_d.x {
                torch_d = vec2<f32>(torch_l, torch_d.x);
            } else if torch_l < torch_d.y {
                torch_d.y = torch_l;
            }
        }
    }
    return sqrt(torch_d);
}

fn cell_noise3(p: vec3<f32>) -> vec2<f32> {
    let torch_i = floor(p);
    let torch_c = vec3<i32>(torch_i);
    let torch_f = p - torch_i;
    var torch_d = vec2<f32>(64.0);
    for (var torch_z = -1; torch_z <= 1; torch_z += 1) {
        for (var torch_y = -1; torch_y <= 1; torch_y += 1) {
            for (var torch_x = -1; torch_x <= 1; torch_x += 1) {
                let torch_o = vec3<i32>(torch_x, torch_y, torch_z);
                let torch_r = vec3<f32>(torch_o) + torch_unit3(torch_cell3(torch_c + torch_o)) - torch_f;
                let torch_l = dot(torch_r, torch_r);
                if torch_l < torch_d.x {
                    torch_d = vec2<f32>(torch_l, torch_d.x);
                } else if torch_l < torch_d.y {
                    torch_d.y = torch_l;
                }
            }
        }
    }
    return sqrt(torch_d);
}

fn fbm2(p: vec2<f32>, octaves: i32, lacunarity: f32, gain: f32) -> f32 {
    let torch_n = clamp(octaves, 1, 8);
    var torch_q = p;
    var torch_amp = 1.0;
    var torch_sum = 0.0;
    var torch_norm = 0.0;
    for (var torch_k = 0; torch_k < 8; torch_k += 1) {
        if torch_k >= torch_n {
            break;
        }
        torch_sum += torch_amp * torch_gradient2(torch_q);
        torch_norm += abs(torch_amp);
        torch_amp *= gain;
        torch_q = torch_q * lacunarity + vec2<f32>(19.19, 7.31);
    }
    return clamp(0.5 + torch_sum / torch_norm, 0.0, 1.0);
}

fn fbm3(p: vec3<f32>, octaves: i32, lacunarity: f32, gain: f32) -> f32 {
    let torch_n = clamp(octaves, 1, 8);
    var torch_q = p;
    var torch_amp = 1.0;
    var torch_sum = 0.0;
    var torch_norm = 0.0;
    for (var torch_k = 0; torch_k < 8; torch_k += 1) {
        if torch_k >= torch_n {
            break;
        }
        torch_sum += torch_amp * torch_gradient3(torch_q);
        torch_norm += abs(torch_amp);
        torch_amp *= gain;
        torch_q = torch_q * lacunarity + vec3<f32>(19.19, 7.31, 13.73);
    }
    return clamp(0.5 + torch_sum / torch_norm, 0.0, 1.0);
}
