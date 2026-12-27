#define_import_path client::vanilla_fog

fn srgb_encode(c: vec3<f32>) -> vec3<f32> {
    let low = c * 12.92;
    let high = 1.055 * pow(c, vec3(1.0 / 2.4)) - 0.055;
    return select(high, low, c <= vec3(0.0031308));
}

fn srgb_decode(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + 0.055) / 1.055, vec3(2.4));
    return select(high, low, c <= vec3(0.04045));
}

fn vanilla_fog_ramp(distance: f32, start: f32, end: f32) -> f32 {
    if distance <= start {
        return 0.0;
    } else if distance >= end {
        return 1.0;
    }
    return (distance - start) / (end - start);
}

fn vanilla_fog_of(
    color: vec4<f32>,
    rel: vec3<f32>,
    base: vec4<f32>,
    environmental: vec2<f32>,
    render: vec2<f32>,
) -> vec4<f32> {
    let spherical = length(rel);
    let cylindrical = max(length(rel.xz), abs(rel.y));
    let value = max(
        vanilla_fog_ramp(spherical, environmental.x, environmental.y),
        vanilla_fog_ramp(cylindrical, render.x, render.y),
    );
    let t = value * base.a;
#ifdef WEBGL2
    if t <= 0.0 {
        return color;
    }
    if t >= 1.0 {
        return vec4(base.rgb, color.a);
    }
    let linear = max(color.rgb, vec3(0.0));
    let haze = base.rgb;
    let encoded = fog_fit_encode(linear);
    let encoded_haze = fog_fit_encode(haze);
    let fitted = fog_fit_decode(mix(encoded, encoded_haze, t))
        + (1.0 - t) * (linear - fog_fit_decode(encoded))
        + t * (haze - fog_fit_decode(encoded_haze));
    return vec4(fitted, color.a);
#else
    let mixed = mix(srgb_encode(color.rgb), srgb_encode(base.rgb), t);
    return vec4(srgb_decode(mixed), color.a);
#endif
}

#ifdef WEBGL2
fn fog_fit_encode(c: vec3<f32>) -> vec3<f32> {
    let r = sqrt(c);
    return r * (1.1507096 + c * 0.011304) - c * 0.163385;
}

fn fog_fit_decode(y: vec3<f32>) -> vec3<f32> {
    return y * y * (0.7359407 + y * (0.2287882 + y * 0.0367181));
}
#endif
