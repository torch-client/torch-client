@group(0) @binding(0) var source: texture_2d<f32>;

struct FsrInput {
    @location(0) uv: vec2<f32>,
};

const EASU_FLAT: f32 = 0.000030517578;

const RCAS_LIMIT: f32 = 0.1875;

const RCAS_SHARPNESS: f32 = 0.870551;

fn load(at: vec2<i32>) -> vec3<f32> {
    let last = vec2<i32>(textureDimensions(source, 0)) - vec2<i32>(1);
    return textureLoad(source, clamp(at, vec2<i32>(0), last), 0).rgb;
}

fn load_root(at: vec2<i32>) -> vec3<f32> {
    return sqrt(saturate(load(at)));
}

fn luma(c: vec3<f32>) -> f32 {
    return c.b * 0.5 + (c.r * 0.5 + c.g);
}

fn easu_set(w: f32, a: f32, b: f32, c: f32, d: f32, e: f32) -> vec3<f32> {
    let dir = vec2(d - b, e - a);
    let steepest = vec2(max(abs(d - c), abs(c - b)), max(abs(e - c), abs(c - a)));
    let len = saturate(abs(dir) / max(steepest, vec2(EASU_FLAT)));
    return vec3(dir, dot(len, len)) * w;
}

fn easu_tap(
    offset: vec2<f32>,
    dir: vec2<f32>,
    stretch: vec2<f32>,
    lobe: f32,
    clip: f32,
    color: vec3<f32>,
) -> vec4<f32> {
    let v = vec2(dot(offset, dir), dot(offset, vec2(-dir.y, dir.x))) * stretch;
    let d2 = min(dot(v, v), clip);
    var base = 0.4 * d2 - 1.0;
    var window = lobe * d2 - 1.0;
    base = 1.5625 * base * base - 0.5625;
    window = window * window;
    let w = base * window;
    return vec4(color * w, w);
}

@fragment
fn easu_fragment(in: FsrInput) -> @location(0) vec4<f32> {
    let at = in.uv * vec2<f32>(textureDimensions(source, 0)) - 0.5;
    let base = vec2<i32>(floor(at));
    let pp = fract(at);

    let b = load_root(base + vec2<i32>(0, -1));
    let c = load_root(base + vec2<i32>(1, -1));
    let e = load_root(base + vec2<i32>(-1, 0));
    let f = load_root(base);
    let g = load_root(base + vec2<i32>(1, 0));
    let h = load_root(base + vec2<i32>(2, 0));
    let i = load_root(base + vec2<i32>(-1, 1));
    let j = load_root(base + vec2<i32>(0, 1));
    let k = load_root(base + vec2<i32>(1, 1));
    let l = load_root(base + vec2<i32>(2, 1));
    let n = load_root(base + vec2<i32>(0, 2));
    let o = load_root(base + vec2<i32>(1, 2));

    let fl = luma(f);
    let gl = luma(g);
    let jl = luma(j);
    let kl = luma(k);
    var edge = easu_set((1.0 - pp.x) * (1.0 - pp.y), luma(b), luma(e), fl, gl, jl);
    edge += easu_set(pp.x * (1.0 - pp.y), luma(c), fl, gl, luma(h), kl);
    edge += easu_set((1.0 - pp.x) * pp.y, fl, luma(i), jl, kl, luma(n));
    edge += easu_set(pp.x * pp.y, gl, jl, kl, luma(l), luma(o));

    var dir = vec2(1.0, 0.0);
    let dir2 = dot(edge.xy, edge.xy);
    if dir2 >= EASU_FLAT {
        dir = edge.xy * inverseSqrt(dir2);
    }
    var len = edge.z * 0.5;
    len = len * len;
    let along = 1.0 / max(abs(dir.x), abs(dir.y));
    let stretch = vec2(1.0 + (along - 1.0) * len, 1.0 - 0.5 * len);
    let lobe = 0.5 - 0.29 * len;
    let clip = 1.0 / lobe;

    var sum = easu_tap(vec2(0.0, -1.0) - pp, dir, stretch, lobe, clip, b);
    sum += easu_tap(vec2(1.0, -1.0) - pp, dir, stretch, lobe, clip, c);
    sum += easu_tap(vec2(-1.0, 1.0) - pp, dir, stretch, lobe, clip, i);
    sum += easu_tap(vec2(0.0, 1.0) - pp, dir, stretch, lobe, clip, j);
    sum += easu_tap(vec2(0.0, 0.0) - pp, dir, stretch, lobe, clip, f);
    sum += easu_tap(vec2(-1.0, 0.0) - pp, dir, stretch, lobe, clip, e);
    sum += easu_tap(vec2(1.0, 1.0) - pp, dir, stretch, lobe, clip, k);
    sum += easu_tap(vec2(2.0, 1.0) - pp, dir, stretch, lobe, clip, l);
    sum += easu_tap(vec2(2.0, 0.0) - pp, dir, stretch, lobe, clip, h);
    sum += easu_tap(vec2(1.0, 0.0) - pp, dir, stretch, lobe, clip, g);
    sum += easu_tap(vec2(1.0, 2.0) - pp, dir, stretch, lobe, clip, o);
    sum += easu_tap(vec2(0.0, 2.0) - pp, dir, stretch, lobe, clip, n);

    let low = min(min(f, g), min(j, k));
    let high = max(max(f, g), max(j, k));
    return vec4(clamp(sum.rgb / sum.a, low, high), 1.0);
}

@fragment
fn rcas_fragment(in: FsrInput) -> @location(0) vec4<f32> {
    let at = vec2<i32>(in.uv * vec2<f32>(textureDimensions(source, 0)));
    let b = load(at + vec2<i32>(0, -1));
    let d = load(at + vec2<i32>(-1, 0));
    let e = load(at);
    let f = load(at + vec2<i32>(1, 0));
    let h = load(at + vec2<i32>(0, 1));

    let low = min(min(b, d), min(f, h));
    let high = max(max(b, d), max(f, h));
    let hit_min = low / max(4.0 * high, vec3(EASU_FLAT));
    let hit_max = (1.0 - high) / min(4.0 * low - 4.0, vec3(-EASU_FLAT));
    let each = max(-hit_min, hit_max);
    let lobe = clamp(max(each.r, max(each.g, each.b)), -RCAS_LIMIT, 0.0) * RCAS_SHARPNESS;
    let root = saturate((lobe * (b + d + f + h) + e) / (4.0 * lobe + 1.0));
    return vec4(root * root, 1.0);
}
