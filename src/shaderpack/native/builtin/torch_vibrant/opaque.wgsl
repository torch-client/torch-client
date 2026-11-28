#import "lib/options.wgsl"
#import "lib/common.wgsl"
#import "lib/world.wgsl"
#import "lib/sky.wgsl"
#import "lib/grade.wgsl"
#import "lib/shading.wgsl"

fn encode(s: Surface, at: FragmentInfo) -> vec4<f32> {
    var c = shade_surface(s, at);
    if is_terrain(s) {
        c.a = 1.0;
    }
    return to_scene(c);
}

const SUN_DISC_GAIN: f32 = 4.0;

fn sky(in: SkyInput) -> Surface {
    var s = in.base;
    let added = in.part == SKY_PART_SUN || in.part == SKY_PART_MOON || in.part == SKY_PART_STARS
        || in.part == SKY_PART_END_FLASH;
    if in.part == SKY_PART_SUN {
        let peak = max(s.color.r, max(s.color.g, s.color.b));
        s.color = vec4<f32>(sun_hue() * SUN_DISC_GAIN, s.color.a * min(peak, 1.0));
    } else if added {
        let peak = max(s.color.r, max(s.color.g, s.color.b));
        if peak > 0.0 {
            s.color = vec4<f32>(s.color.rgb / peak, s.color.a * min(peak, 1.0));
        } else {
            s.color = vec4<f32>(0.0);
        }
    }
    s.custom = vec4<f32>(0.0, 0.0, 0.0, TAG_UNLIT);
    return s;
}

fn terrain(in: TerrainInput) -> Surface {
    var s = in.base;
    s.roughness = ROUGH_BLOCK;
    if s.material == MATERIAL_LAVA {
        s.emission = 1.0;
        if waves && abs(in.normal.y) > 0.5 {
            let n = wave_normal(local_of(in.position).xz, frame.time.seconds * 0.5);
            s.normal = toward_viewer(n, in.position);
        }
    }
    s = with_terrain_light(s, in.block_lit, in.sky_lit, in.color.a);
    return s;
}

fn entity(in: EntityInput) -> Surface {
    var s = in.base;
    if in.overlay.a > 0.0 {
        let display = pow(max(s.color.rgb, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
        let flashed = mix(display, in.overlay.rgb, in.overlay.a);
        s.color = vec4<f32>(pow(flashed, vec3<f32>(2.2)), s.color.a);
    }
    return s;
}

fn displace(in: VertexInput) -> vec3<f32> {
    let local = local_of(in.position);
    let t = frame.time.seconds;
    if in.material == MATERIAL_LAVA {
        if waves {
            return vec3<f32>(0.0, wave_height(local.xz, t * 0.5) * 0.33, 0.0);
        }
        return vec3<f32>(0.0);
    }
    if !wind {
        return vec3<f32>(0.0);
    }
    let height = clamp(0.5 - in.mid_block.y, 0.0, 1.0);
    var weight = 0.0;
    var freq = WIND_FREQ_PLANT;
    if in.material == MATERIAL_PLANT {
        weight = WIND_PLANT * height;
    } else if in.material == MATERIAL_PLANT_UPPER {
        weight = WIND_PLANT * (1.0 + height);
    } else if in.material == MATERIAL_LEAVES {
        weight = WIND_LEAF;
        freq = WIND_FREQ_LEAF;
    }
    if weight == 0.0 {
        return vec3<f32>(0.0);
    }
    return wind_offset(local, t * WIND_SPEED, freq) * weight;
}
