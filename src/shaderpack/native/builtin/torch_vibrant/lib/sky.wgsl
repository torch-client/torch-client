#import "lib/common.wgsl"
#import "lib/daylight.wgsl"

const DENSITY_FALLOFF: f32 = 0.45;
const SCATTER_GAIN: f32 = 0.80;
const SCATTER_TINT: vec3<f32> = vec3<f32>(1.00, 0.45, 0.20);
const MIE_GAIN: f32 = 0.50;
const SKY_SATURATION: f32 = 1.25;
const GLARE_SHARPNESS: f32 = 220.0;
const GROUND_DARKEN: f32 = 0.14;
const GLARE_GAIN: f32 = 6.0;

fn dome(dir: vec3<f32>, glare: bool) -> vec3<f32> {
    let sun_dir = frame.sky.sun;
    let up = dir.y;
    let visibility = clamp((sun_dir.y + 0.15) * 3.0, 0.0, 1.0);
    let day_height = max(sun_dir.y, 0.0);
    let horizon = fog_linear();

    let climb = pow(saturate(up), DENSITY_FALLOFF);
    var color = mix(horizon, sky_linear(), climb);
    color = max(mix(vec3<f32>(luminance(color)), color, SKY_SATURATION), vec3<f32>(0.0));

    let toward = saturate(dot(dir, sun_dir));
    let toward2 = toward * toward;
    let toward4 = toward2 * toward2;
    let toward8 = toward4 * toward4;

    let low_sun = 1.0 - saturate(day_height);
    let band = toward4 * (1.0 - saturate(up)) * low_sun * visibility;
    color = mix(color, SCATTER_TINT * max(horizon, vec3<f32>(0.35)), band * SCATTER_GAIN);
    color += horizon * (toward8 * visibility * MIE_GAIN);
    color *= mix(1.0, GROUND_DARKEN, saturate(-up * 3.0));

    if glare {
        let shine = pow(toward, GLARE_SHARPNESS) * visibility * saturate(up * 4.0 + 0.2);
        color += sun_hue() * (shine * GLARE_GAIN);
    }
    return color;
}

fn backdrop(dir: vec3<f32>) -> vec3<f32> {
    return mix(fog_linear(), dome(dir, true), sky_seen());
}
