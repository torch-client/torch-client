#import "lib/common.wgsl"

const SUN_SUNRISE: vec3<f32> = vec3<f32>(1.910634, 0.451794, 0.197572);
const SUN_MORNING: vec3<f32> = vec3<f32>(1.786860, 0.890338, 0.212802);
const SUN_DAY: vec3<f32> = vec3<f32>(1.408800, 1.206682, 0.807018);
const SUN_NIGHT: vec3<f32> = vec3<f32>(0.022812, 0.035449, 0.064239);

const AMBIENT_SUNRISE: vec3<f32> = vec3<f32>(0.075050, 0.044883, 0.082567);
const AMBIENT_MORNING: vec3<f32> = vec3<f32>(0.144185, 0.119567, 0.096247);
const AMBIENT_DAY: vec3<f32> = vec3<f32>(0.094690, 0.111129, 0.154182);
const AMBIENT_NIGHT: vec3<f32> = vec3<f32>(0.004373, 0.006796, 0.011331);

const PALETTE_TINT: f32 = 1.0;
const AMBIENT_DAY_LEVEL: f32 = 0.651306;
const MOON_INTENSITY: f32 = 0.22;

struct Daylight {
    to_light: vec3<f32>,
    sun: vec3<f32>,
    ambient: vec3<f32>,
    visibility: f32,
}

fn palette_hue(c: vec3<f32>) -> vec3<f32> {
    return mix(vec3<f32>(1.0), c / max(luminance(c), 1e-6), PALETTE_TINT);
}

fn daylight() -> Daylight {
    let sun_dir = frame.sky.sun;
    let brightness = max(sun_dir.y, 0.0);
    let visibility = clamp((sun_dir.y + 0.15) * 3.0, 0.0, 1.0);
    let rise = sqrt(brightness);
    let dfade = 1.0 - pow(1.0 - brightness, 1.5);

    let sun_low = mix(SUN_SUNRISE, SUN_MORNING, rise);
    let sun_mix = mix(SUN_NIGHT, mix(sun_low, SUN_DAY, dfade), visibility);
    let ambient_low = mix(AMBIENT_SUNRISE, AMBIENT_MORNING, rise);
    let ambient_mix = mix(AMBIENT_NIGHT, mix(ambient_low, AMBIENT_DAY, dfade), visibility);

    var out: Daylight;
    out.to_light = select(frame.sky.moon, sun_dir, sun_dir.y > 0.0);
    out.sun = palette_hue(sun_mix) * (MOON_INTENSITY + (1.0 - MOON_INTENSITY) * visibility);
    out.ambient = palette_hue(ambient_mix) * AMBIENT_DAY_LEVEL;
    out.visibility = visibility;
    return out;
}

fn sun_hue() -> vec3<f32> {
    let sun = daylight().sun;
    return sun / max(luminance(sun), 1e-4);
}
