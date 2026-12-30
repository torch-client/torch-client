use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea_core::aabb::Aabb;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::BlockKind;
use azalea_world::World;

type Box3 = ([f64; 3], [f64; 3]);

pub(crate) const PLAYER_INTERVAL: usize = 2;
pub(crate) const MOB_INTERVAL: usize = 3;
const SPAN: usize = 2 * MOB_INTERVAL;
const TELEPORT: f64 = 2.0;
pub(crate) const STILL: f64 = 0.03;
pub(crate) const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const STEP: f64 = 0.6;
const SKIN: f64 = 1.0e-3;
const INPUT: f64 = 0.98;
const SPRINT: f64 = 1.3;
const SPRINT_JUMP: f64 = 0.2;
const AIR: f64 = 0.91;
const BURNS: f32 = 40.0;
const HURTS: f32 = 6.0;
const DEADLY: f32 = 100.0;
const DEEPEST: u32 = 24;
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
    interval: usize,
}

impl Track {
    pub fn new(id: i32, feet: [f64; 3]) -> Track {
        Track::sent_every(PLAYER_INTERVAL, id, feet)
    }

    pub fn sent_every(interval: usize, id: i32, feet: [f64; 3]) -> Track {
        Track {
            id,
            feet: [feet; SPAN + 1],
            len: 1,
            interval: interval.clamp(1, MOB_INTERVAL),
        }
    }

    pub fn then(self, feet: [f64; 3]) -> Track {
        self.then_within(feet, TELEPORT)
    }

    pub fn then_within(mut self, feet: [f64; 3], teleport: f64) -> Track {
        if distance(self.feet[0], feet) > teleport {
            return Track::sent_every(self.interval, self.id, feet);
        }
        self.feet.rotate_right(1);
        self.feet[0] = feet;
        self.len = (self.len + 1).min(SPAN + 1);
        self
    }

    pub fn speed(&self) -> [f64; 3] {
        let span = (self.len - 1).min(2 * self.interval) / self.interval * self.interval;
        if span == 0 {
            return [0.0; 3];
        }
        let over = |i: usize, n: usize| (self.feet[0][i] - self.feet[n][i]) / n as f64;
        [over(0, span), over(1, self.interval), over(2, span)]
    }

    pub fn measured(&self) -> bool {
        self.len > self.interval
    }

    pub fn level(&self) -> bool {
        let span = 2 * self.interval;
        self.len > span && self.feet[1..=span].iter().all(|f| f[1] == self.feet[0][1])
    }

    pub fn interval(&self) -> usize {
        self.interval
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

pub(crate) fn walk(
    w: &World,
    body: Box3,
    speed: [f64; 3],
    on_ground: bool,
    ticks: usize,
) -> Vec<Box3> {
    let mut at = body;
    let mut v = speed;
    let mut grounded = on_ground;
    if grounded {
        v[1] = 0.0;
    }
    let mut out = Vec::with_capacity(ticks + 1);
    out.push(at);
    for _ in 0..ticks {
        at = across(w, at, &mut v, grounded);
        v[1] = (v[1] - GRAVITY) * DRAG;
        (at, grounded) = down(w, at, &mut v);
        out.push(at);
    }
    out
}

fn across(w: &World, mut at: Box3, v: &mut [f64; 3], grounded: bool) -> Box3 {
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
    at
}

fn down(w: &World, at: Box3, v: &mut [f64; 3]) -> (Box3, bool) {
    let next = moved(at, 1, v[1]);
    if free(w, next) {
        return (next, false);
    }
    let at = fall(w, at, v[1]);
    let grounded = v[1] < 0.0;
    v[1] = 0.0;
    (at, grounded)
}

#[derive(Clone, Copy)]
pub(crate) struct Legs {
    pub speed: f64,
    pub jump: f64,
    pub friction: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct Push {
    pub dir: [f64; 2],
    pub look: [f64; 2],
    pub sprint: bool,
    pub jump: bool,
}

pub(crate) fn drive(
    w: &World,
    body: Box3,
    speed: [f64; 3],
    on_ground: bool,
    legs: &Legs,
    push: &Push,
    ticks: usize,
) -> Vec<Box3> {
    let mut at = body;
    let mut v = speed;
    let mut grounded = on_ground;
    let mut out = Vec::with_capacity(ticks + 1);
    out.push(at);
    for _ in 0..ticks {
        if grounded && push.jump {
            v[1] = v[1].max(legs.jump);
            if push.sprint {
                v[0] += push.look[0] * SPRINT_JUMP;
                v[2] += push.look[1] * SPRINT_JUMP;
            }
        }
        let friction = if grounded { legs.friction } else { 1.0 };
        let accel = match (grounded, push.sprint) {
            (true, sprint) => {
                let grip = if friction > 0.6 {
                    0.216_000_02 / friction.powi(3)
                } else {
                    1.0
                };
                legs.speed * grip * if sprint { SPRINT } else { 1.0 }
            }
            (false, true) => 0.026,
            (false, false) => 0.02,
        };
        v[0] += push.dir[0] * INPUT * accel;
        v[2] += push.dir[1] * INPUT * accel;
        if in_web(w, &at) {
            let mut slow = [v[0] * 0.25, v[1] * 0.05, v[2] * 0.25];
            at = across(w, at, &mut slow, grounded);
            (at, grounded) = down(w, at, &mut slow);
            v = [0.0; 3];
        } else {
            at = across(w, at, &mut v, grounded);
            (at, grounded) = down(w, at, &mut v);
        }
        v[0] *= friction * AIR;
        v[2] *= friction * AIR;
        v[1] = (v[1] - GRAVITY) * DRAG;
        out.push(at);
    }
    out
}

pub(crate) fn peril(w: &World, path: &[Box3]) -> f32 {
    let Some(&last) = path.last() else {
        return 0.0;
    };
    let mut cost = 0.0_f32;
    for body in path.iter().skip(1).step_by(2).chain([&last]) {
        if touches(w, body, |b| b == BlockKind::Lava) {
            cost = cost.max(BURNS);
        } else if touches(w, body, |b| {
            matches!(
                b,
                BlockKind::Fire
                    | BlockKind::SoulFire
                    | BlockKind::Cactus
                    | BlockKind::SweetBerryBush
                    | BlockKind::WitherRose
            )
        }) {
            cost = cost.max(HURTS);
        }
    }
    let top = path
        .iter()
        .map(|b| b.0[1])
        .fold(f64::NEG_INFINITY, f64::max);
    let landing = (0..=DEEPEST).find(|&n| !free(w, moved(last, 1, -f64::from(n) - 0.1)));
    let fall = match landing {
        Some(n) => (top - (last.0[1] - f64::from(n)) - 3.0).max(0.0) as f32,
        None => DEADLY,
    };
    cost.max(fall)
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

pub(crate) fn in_web(w: &World, body: &Box3) -> bool {
    touches(w, body, |b| b == BlockKind::Cobweb)
}

pub(crate) fn burns(w: &World, body: &Aabb) -> bool {
    let body = (
        [body.min.x, body.min.y, body.min.z],
        [body.max.x, body.max.y, body.max.z],
    );
    touches(w, &body, |b| {
        matches!(b, BlockKind::Lava | BlockKind::Fire | BlockKind::SoulFire)
    })
}

fn touches(w: &World, (min, max): &Box3, test: impl Fn(BlockKind) -> bool) -> bool {
    let cells = |i: usize| (min[i] + OVERLAP).floor() as i32..=(max[i] - OVERLAP).floor() as i32;
    cells(0).any(|x| {
        cells(1).any(|y| {
            cells(2).any(|z| {
                w.get_block_state(BlockPos::new(x, y, z))
                    .is_some_and(|b| test(BlockKind::from(b)))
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
    fn the_speed_is_steady_under_three_tick_updates() {
        let mut track = Track::sent_every(MOB_INTERVAL, 1, [0.0, 64.0, 0.0]);
        for tick in 1..20 {
            track = track.then([f64::from(tick / 3 * 3) * 0.2, 64.0, 0.0]);
            if tick >= 7 {
                assert!(
                    (track.speed()[0] - 0.2).abs() < 1e-9,
                    "tick {tick}: {:?}",
                    track.speed()
                );
            }
        }
        assert!(track.level());
    }

    #[test]
    fn keys_reach_the_vanilla_walking_speed() {
        let settle = |accel: f64| (0..200).fold(0.0, |v, _| (v + accel) * 0.6 * AIR) / (0.6 * AIR);
        assert!((settle(INPUT * 0.1) * 20.0 - 4.317).abs() < 0.01);
        assert!((settle(INPUT * 0.1 * SPRINT) * 20.0 - 5.612).abs() < 0.01);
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
