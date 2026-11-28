#import "lib/options.wgsl"

const SOFT_SPREAD: f32 = 0.75;

fn view_depth(position: vec3<f32>) -> f32 {
    return -(frame.camera.view * vec4<f32>(position, 0.0)).z;
}

fn sun_shadow(position: vec3<f32>, normal: vec3<f32>) -> f32 {
    if shadow_filter != SHADOW_FILTER_SOFT {
        return shadow_light(position, normal);
    }
    if min(frame.shadow.count, 4u) == 0u || view_depth(position) > frame.shadow.distance {
        return 1.0;
    }
    let cascade = shadow_cascade(position);
    let moved = position + normal * frame.shadow.texel[cascade];
    let clip = frame.shadow.cascades[cascade] * vec4<f32>(moved, 1.0);
    let ndc = clip.xyz / clip.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let inside = all(uv >= vec2<f32>(0.0)) && all(uv <= vec2<f32>(1.0)) && ndc.z >= 0.0 && ndc.z <= 1.0;
    if !inside {
        return 1.0;
    }
    let d = SOFT_SPREAD / max(frame.shadow.resolution, 1.0);
    var lit = textureSampleCompareLevel(shadow_depth, shadow_compare, uv + vec2<f32>(-d, -d), cascade, ndc.z);
    lit += textureSampleCompareLevel(shadow_depth, shadow_compare, uv + vec2<f32>(d, -d), cascade, ndc.z);
    lit += textureSampleCompareLevel(shadow_depth, shadow_compare, uv + vec2<f32>(-d, d), cascade, ndc.z);
    lit += textureSampleCompareLevel(shadow_depth, shadow_compare, uv + vec2<f32>(d, d), cascade, ndc.z);
    return lit * 0.25;
}
