#import "lib/options.wgsl"
#import "lib/common.wgsl"
#import "lib/sky.wgsl"
#import "lib/grade.wgsl"

fn view_direction(uv: vec2<f32>) -> vec3<f32> {
    let clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 1.0, 1.0);
    let eye = frame.camera.projection_inverse * clip;
    let along = (frame.camera.view_inverse * vec4<f32>(eye.xyz / eye.w, 0.0)).xyz;
    return normalize(along);
}

fn present(in: ScreenInput) -> vec4<f32> {
    let texel = textureLoad(scene, in.pixel, 0);

    if FORMAT_SCENE == 1u && !bloom && texel.a >= 1.0 {
        let display = recurve(decode_display(texel.rgb));
        return vec4<f32>(post_saturate(display), 1.0);
    }

    var hdr = from_scene(texel.rgb);

    if texel.a < 1.0 {
        var fill = backdrop(view_direction(in.uv));
        if FORMAT_SCENE == 1u {
            fill = grade(fill);
        }
        hdr += fill * (1.0 - texel.a);
    }

    if bloom {
        let spread = decode_glow(textureSampleLevel(glow, linear_clamp, in.uv, 0.0).rgb);
        hdr = mix(hdr, spread, BLOOM_MIX);
    }

    var display: vec3<f32>;
    if FORMAT_SCENE == 1u {
        display = curve(hdr);
    } else {
        display = curve(grade(hdr));
    }
    return vec4<f32>(post_saturate(display), 1.0);
}
