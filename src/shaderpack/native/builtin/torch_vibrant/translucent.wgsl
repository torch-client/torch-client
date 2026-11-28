#import "lib/options.wgsl"
#import "lib/common.wgsl"
#import "lib/world.wgsl"
#import "lib/grade.wgsl"
#import "lib/shading.wgsl"

fn encode(s: Surface, at: FragmentInfo) -> vec4<f32> {
    return to_scene(shade_surface(s, at));
}

fn water(in: TerrainInput) -> Surface {
    var s = in.base;
    s.roughness = ROUGH_BLOCK;
    if s.material == MATERIAL_WATER {
        s.roughness = ROUGH_WATER;
        if waves && abs(in.normal.y) > 0.5 {
            let n = wave_normal(local_of(in.position).xz, frame.time.seconds);
            s.normal = toward_viewer(n, in.position);
        }
    }
    s = with_terrain_light(s, in.block_lit, in.sky_lit, in.color.a);
    return s;
}

fn clouds(in: CloudInput) -> Surface {
    var s = in.base;
    s.custom = vec4<f32>(0.0, 0.0, 0.0, TAG_UNLIT);
    return s;
}

fn displace(in: VertexInput) -> vec3<f32> {
    if waves && in.material == MATERIAL_WATER {
        let local = local_of(in.position);
        return vec3<f32>(0.0, wave_height(local.xz, frame.time.seconds), 0.0);
    }
    return vec3<f32>(0.0);
}
