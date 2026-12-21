use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea_core::aabb::Aabb;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::BlockKind;
use azalea_world::World;

type Box3 = ([f64; 3], [f64; 3]);

const SPAN: usize = 4;
const TELEPORT: f64 = 2.0;
const STILL: f64 = 0.03;
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const STEP: f64 = 0.6;
const SKIN: f64 = 1.0e-3;
const OVERLAP: f64 = 0.05;

const GUESSES: [(f64, f64, f64); 4] = [
    (0.0, 1.0, 0.55),
    (0.0, 0.0, 0.15),
    (45.0, 1.0, 0.15),
    (-45.0, 1.0, 0.15),
];

#[derive(Clone, Copy)]
pub(crate) struct Track {
    pub id: i32,
    feet: [[f64; 3]; SPAN + 1],
    len: usize,
}

impl Track {
    pub fn new(id: i32, feet: [f64; 3]) -> Track {
        Track {
            id,
            feet: [feet; SPAN + 1],
            len: 1,
        }
    }

    pub fn then(mut self, feet: [f64; 3]) -> Track {
        if distance(self.feet[0], feet) > TELEPORT {
            return Track::new(self.id, feet);
        }
        self.feet.rotate_right(1);
        self.feet[0] = feet;
        self.len = (self.len + 1).min(SPAN + 1);
        self
    }

    pub fn speed(&self) -> [f64; 3] {
        let span = (self.len - 1) & !1;
        if span == 0 {
            return [0.0; 3];
        }
        let over = |i: usize, n: usize| (self.feet[0][i] - self.feet[n][i]) / n as f64;
        [over(0, span), over(1, 2), over(2, span)]
    }
}

pub(crate) struct Path {
    pub weight: f64,
    pub boxes: Vec<Box3>,
}

pub(crate) fn forecast(
    w: &World,
    body: Box3,
    speed: [f64; 3],
    on_ground: bool,
    ticks: usize,
) -> Vec<Path> {
    if in_web(w, &body) {
        return vec![Path {
            weight: 1.0,
            boxes: vec![body; ticks + 1],
        }];
    }
    let along = speed[0].hypot(speed[2]);
    if along < STILL {
        return vec![Path {
            weight: 1.0,
            boxes: walk(w, body, [0.0, speed[1], 0.0], on_ground, ticks),
        }];
    }
    GUESSES
        .iter()
        .map(|&(turn, share, weight)| {
            let (sin, cos) = turn.to_radians().sin_cos();
            let v = [
                (speed[0] * cos - speed[2] * sin) * share,
                speed[1],
                (speed[0] * sin + speed[2] * cos) * share,
            ];
            Path {
                weight,
                boxes: walk(w, body, v, on_ground, ticks),
            }
        })
        .collect()
}

fn walk(w: &World, body: Box3, speed: [f64; 3], on_ground: bool, ticks: usize) -> Vec<Box3> {
    let mut at = body;
    let mut v = speed;
    let mut grounded = on_ground;
    if grounded {
        v[1] = 0.0;
    }
    let mut out = Vec::with_capacity(ticks + 1);
    out.push(at);
    for _ in 0..ticks {
        for axis in [0, 2] {
            if v[axis] == 0.0 {
                continue;
            }
            let ahead = moved(at, axis, v[axis]);
            let over = moved(ahead, 1, STEP);
            if free(w, ahead) {
                at = ahead;
            } else if grounded && free(w, over) {
                at = fall(w, over, -STEP);
            } else {
                v[axis] = 0.0;
            }
        }
        v[1] = (v[1] - GRAVITY) * DRAG;
        let next = moved(at, 1, v[1]);
        if free(w, next) {
            at = next;
            grounded = false;
        } else {
            at = fall(w, at, v[1]);
            grounded = v[1] < 0.0;
            v[1] = 0.0;
        }
        out.push(at);
    }
    out
}

fn fall(w: &World, mut at: Box3, by: f64) -> Box3 {
    let mut step = by;
    for _ in 0..4 {
        step *= 0.5;
        let next = moved(at, 1, step);
        if free(w, next) {
            at = next;
        }
    }
    at
}

fn moved((mut min, mut max): Box3, axis: usize, by: f64) -> Box3 {
    min[axis] += by;
    max[axis] += by;
    (min, max)
}

pub(crate) fn in_web(w: &World, (min, max): &Box3) -> bool {
    let cells = |i: usize| (min[i] + OVERLAP).floor() as i32..=(max[i] - OVERLAP).floor() as i32;
    cells(0).any(|x| {
        cells(1).any(|y| {
            cells(2).any(|z| {
                w.get_block_state(BlockPos::new(x, y, z))
                    .is_some_and(|b| BlockKind::from(b) == BlockKind::Cobweb)
            })
        })
    })
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

fn free(w: &World, (min, max): Box3) -> bool {
    let body = Aabb {
        min: Vec3::new(min[0] + SKIN, min[1] + SKIN, min[2] + SKIN),
        max: Vec3::new(max[0] - SKIN, max[1] - SKIN, max[2] - SKIN),
    };
    get_block_collisions(w, &body)
        .iter()
        .all(|shape| shape.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_is_steady_under_two_tick_updates() {
        let mut track = Track::new(1, [0.0, 64.0, 0.0]);
        for tick in 1..20 {
            track = track.then([f64::from(tick / 2 * 2) * 0.2, 64.0, 0.0]);
            if tick >= 5 {
                assert!(
                    (track.speed()[0] - 0.2).abs() < 1e-9,
                    "tick {tick}: {:?}",
                    track.speed()
                );
            }
        }
    }

    #[test]
    fn a_teleport_is_no_speed() {
        let track = Track::new(1, [0.0; 3])
            .then([0.2, 0.0, 0.0])
            .then([40.0, 0.0, 0.0]);
        assert_eq!(track.speed(), [0.0; 3]);
    }

    #[test]
    fn the_guesses_add_up_to_one() {
        assert!((GUESSES.iter().map(|g| g.2).sum::<f64>() - 1.0).abs() < 1e-9);
    }
}
