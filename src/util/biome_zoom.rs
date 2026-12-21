fn lcg(rval: i64, c: i64) -> i64 {
    rval.wrapping_mul(
        rval.wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407),
    )
    .wrapping_add(c)
}

fn fiddle(rval: i64) -> f64 {
    ((rval >> 24).rem_euclid(1024) as f64 / 1024.0 - 0.5) * 0.9
}

fn fiddled_distance(seed: i64, corner: [i32; 3], d: [f64; 3]) -> f64 {
    let mut rval = seed;
    for _ in 0..2 {
        for c in corner {
            rval = lcg(rval, c as i64);
        }
    }
    let fx = fiddle(rval);
    rval = lcg(rval, seed);
    let fy = fiddle(rval);
    rval = lcg(rval, seed);
    let fz = fiddle(rval);
    (d[2] + fz).powi(2) + (d[1] + fy).powi(2) + (d[0] + fx).powi(2)
}

pub(crate) fn zoomed_quart(zoom_seed: i64, x: i32, y: i32, z: i32) -> [i32; 3] {
    let abs = [x - 2, y - 2, z - 2];
    let parent = abs.map(|v| v >> 2);
    let fract = abs.map(|v| (v & 3) as f64 / 4.0);
    let mut best = 0;
    let mut best_distance = f64::INFINITY;
    for i in 0..8 {
        let even = [i & 4 == 0, i & 2 == 0, i & 1 == 0];
        let corner = [0, 1, 2].map(|a| if even[a] { parent[a] } else { parent[a] + 1 });
        let distance = [0, 1, 2].map(|a| if even[a] { fract[a] } else { fract[a] - 1.0 });
        let next = fiddled_distance(zoom_seed, corner, distance);
        if best_distance > next {
            best = i;
            best_distance = next;
        }
    }
    [
        if best & 4 == 0 {
            parent[0]
        } else {
            parent[0] + 1
        },
        if best & 2 == 0 {
            parent[1]
        } else {
            parent[1] + 1
        },
        if best & 1 == 0 {
            parent[2]
        } else {
            parent[2] + 1
        },
    ]
}
