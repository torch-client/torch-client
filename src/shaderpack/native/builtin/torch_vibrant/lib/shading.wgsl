#import "lib/options.wgsl"
#import "lib/common.wgsl"
#import "lib/daylight.wgsl"
#import "lib/sky.wgsl"
#import "lib/shadow.wgsl"
#import "lib/grade.wgsl"

struct Lit {
    torch: vec3<f32>,
    sky: vec3<f32>,
    shade: f32,
}

const DIFFUSE_LIGHT_0: vec3<f32> = vec3<f32>(0.1616904, 0.8084521, -0.5659164);
const DIFFUSE_LIGHT_1: vec3<f32> = vec3<f32>(-0.1616904, 0.8084521, 0.5659164);

fn entity_shade(n: vec3<f32>) -> f32 {
    let lights = max(dot(DIFFUSE_LIGHT_0, n), 0.0) + max(dot(DIFFUSE_LIGHT_1, n), 0.0);
    return min(1.0, lights * 0.6 + 0.4);
}

fn light_of(s: Surface, n: vec3<f32>) -> Lit {
    let floor_light = frame.sky.light_floor;
    var block: vec3<f32>;
    var out: Lit;
    if is_terrain(s) {
        block = vec3<f32>(s.light, s.metalness);
        out.sky = s.custom.rgb;
        out.shade = s.custom.a - TAG_TERRAIN;
    } else {
        block = max(lightmap_texel(vec2<f32>(s.light.x, 0.0)) - floor_light, vec3<f32>(0.0));
        out.sky = max(lightmap_texel(vec2<f32>(0.0, s.light.y)) - floor_light, vec3<f32>(0.0));
        out.shade = entity_shade(n);
    }
    out.torch = floor_light + block * BLOCK_GAIN;
    return out;
}

fn emissive_mask(albedo: vec3<f32>) -> f32 {
    let value = max(max(albedo.r, albedo.g), albedo.b);
    let chroma = value - min(min(albedo.r, albedo.g), albedo.b);
    let saturation = chroma / max(value, 1e-5);
    let saturated = saturate(saturation * 3.125 - 0.125) * pow4(value);
    let desaturated = saturate(value * 7.0 - 6.0);
    return max(saturated, desaturated);
}

fn specular_ggx(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, roughness: f32, f0: f32) -> f32 {
    let h = normalize(v + l);
    let n_o_h = saturate(dot(n, h));
    let n_o_v = saturate(dot(n, v)) + 1e-5;
    let n_o_l = saturate(dot(n, l));
    let v_o_h = saturate(dot(v, h));
    let a = roughness * roughness;
    let a2 = a * a;
    let d_denom = n_o_h * n_o_h * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * d_denom * d_denom);
    let lambda_v = n_o_l * (n_o_v * (1.0 - a) + a);
    let lambda_l = n_o_v * (n_o_l * (1.0 - a) + a);
    let vis = 0.5 / max(lambda_v + lambda_l, 1e-4);
    let f = f0 + (1.0 - f0) * pow5(1.0 - v_o_h);
    return d * vis * f * n_o_l;
}

fn haze_color(view_dir: vec3<f32>, day: Daylight) -> vec3<f32> {
    let base = fog_linear();
    let toward = saturate(dot(view_dir, day.to_light));
    let near_horizon = 1.0 - abs(view_dir.y);
    let amount = pow4(toward) * near_horizon * FOG_SUN_TINT * sky_seen();
    return mix(base, day.sun * max(base, vec3<f32>(0.25)), amount);
}

fn ramp(d: f32, start: f32, end: f32) -> f32 {
    return saturate((d - start) / max(end - start, 1e-4));
}

fn apply_fog(color: vec3<f32>, position: vec3<f32>, day: Daylight) -> vec3<f32> {
    var c = color;
    let dist = length(position);
    let view_dir = position / max(dist, 1e-4);
    if height_fog {
        let world_y = frame.camera.position.y + position.y;
        let density = exp(-max(world_y - HEIGHT_FOG_Y, 0.0) * HEIGHT_FOG_FALLOFF);
        let ground = 1.0 - exp(-dist * HEIGHT_FOG_DENSITY * density);
        c = mix(c, haze_color(view_dir, day), ground);
    }
    if frame.sky.fog_end > 0.0 {
        let far = frame.camera.far;
        let cylinder = max(length(position.xz), abs(position.y));
        let amount = max(
            ramp(dist, frame.sky.fog_start, frame.sky.fog_end),
            ramp(cylinder, far - clamp(far * 0.1, 4.0, 64.0), far),
        );
        if amount > 0.0 {
            c = decode_display(mix(encode_display(c), frame.sky.fog_color, amount));
        }
    }
    return c;
}

fn shade_surface(s: Surface, at: FragmentInfo) -> vec4<f32> {
    if is_unlit(s) {
        return s.color;
    }
    let terrain_lit = is_terrain(s);
    if terrain_lit && s.material == MATERIAL_LAVA {
        let glow_color = s.color.rgb * (LAVA_GAIN * (s.custom.a - TAG_TERRAIN));
        return vec4<f32>(apply_fog(glow_color, at.position, daylight()), s.color.a);
    }
    let v = -at.position / max(length(at.position), 1e-4);
    let n = select(s.normal, -s.normal, !terrain_lit && !at.front_facing);
    let albedo = s.color.rgb;
    let is_water = terrain_lit && s.material == MATERIAL_WATER;
    let leafy = terrain_lit && is_foliage(s.material);
    let day = daylight();
    let lit = light_of(s, n);

    var n_o_l = dot(n, day.to_light);
    n_o_l = select(saturate(n_o_l), saturate(n_o_l * 0.5 + 0.5), leafy);
    var shadow = 0.0;
    if n_o_l > 0.0 {
        shadow = sun_shadow(at.position, n);
    }
    let visible = n_o_l * shadow;

    let hemisphere = mix(GROUND_TINT, day.ambient, n.y * 0.5 + 0.5);
    let ambient = lit.sky * AMBIENT_GAIN * hemisphere * mix(1.0, lit.shade, AMBIENT_SHADE_MIX);
    let direct = lit.sky * SUN_GAIN * day.sun * visible;
    var color = albedo * (lit.torch * lit.shade + ambient + direct);

    if s.emission > 0.0 {
        color += mix(albedo, vec3<f32>(1.0), 0.30) * (emissive_mask(albedo) * s.emission * EMISSIVE_GAIN);
    }
    if leafy {
        color += albedo * day.sun * lit.sky * (pow5(saturate(dot(-v, day.to_light))) * shadow * SSS_GAIN);
    }
    let f0 = select(F0_BLOCK, F0_WATER, is_water);
    if specular && terrain_lit && visible > 0.0 {
        color += day.sun * lit.sky * (shadow * specular_ggx(n, v, day.to_light, s.roughness, f0));
    }

    var alpha = s.color.a;
    if is_water {
        let sky_access = saturate(max(max(lit.sky.r, lit.sky.g), lit.sky.b));
        let fresnel = f0 + (1.0 - f0) * pow5(1.0 - saturate(dot(n, v)));
        let reflected = fresnel * 0.85 * sky_access;
        let mirror = reflect(-v, n);
        let mirrored = dome(vec3<f32>(mirror.x, abs(mirror.y), mirror.z), false);
        color = mix(color, mirrored * lit.sky, reflected);
        alpha = mix(alpha, 1.0, reflected);
    }

    return vec4<f32>(apply_fog(color, at.position, day), alpha);
}
