use crate::modules::sent::{Look, look_at, view_vector};
use crate::util::mth::wrap_degrees;
use crate::util::projectile::{self, Flight};

const FALL_LIMIT: f64 = 128.0;

const SCAN_STEP: f32 = 2.0;

const BISECTIONS: usize = 24;

const PEAK_STEPS: usize = 40;

const YAW_PASSES: usize = 3;

const YAW_DONE: f32 = 0.01;

#[derive(Clone, Copy, Debug)]
pub(in crate::modules) struct Shot {
    pub flight: Flight,
    pub origin: [f64; 3],
    pub speed: f64,
    pub shooter: [f64; 3],
    pub on_ground: bool,
}

impl Shot {
    pub fn launch(&self, look: Look) -> [f64; 3] {
        self.launch_turned(look, 0.0)
    }

    pub fn launch_turned(&self, look: Look, degrees: f64) -> [f64; 3] {
        let up = view_vector(Look {
            yaw: look.yaw,
            pitch: look.pitch - 90.0,
        });
        let dir = projectile::turned(view_vector(look), up, degrees);
        projectile::launch(dir, self.speed, self.shooter, self.on_ground)
    }

    pub(super) fn ticks_over(&self, blocks: f64) -> f64 {
        let ticks = blocks / self.speed.max(1e-6);
        let drag = self.flight.drag;
        if drag >= 1.0 {
            return ticks;
        }
        let left = 1.0 - ticks * (1.0 - drag);
        if left > 0.0 {
            left.ln() / drag.ln()
        } else {
            f64::INFINITY
        }
    }
}

fn reach(shot: &Shot, look: Look, target: [f64; 3]) -> Option<[f64; 3]> {
    arrival(shot, look, target).map(|(point, _)| point)
}

pub(super) fn arrival(shot: &Shot, look: Look, target: [f64; 3]) -> Option<([f64; 3], f64)> {
    let (dx, dz) = (target[0] - shot.origin[0], target[2] - shot.origin[2]);
    let distance = (dx * dx + dz * dz).sqrt();
    if distance < 1e-6 {
        return None;
    }
    let (ux, uz) = (dx / distance, dz / distance);
    let along = |p: [f64; 3]| (p[0] - shot.origin[0]) * ux + (p[2] - shot.origin[2]) * uz;
    for (k, a, b) in shot.flight.segments(shot.origin, shot.launch(look)) {
        let (ta, tb) = (along(a), along(b));
        if tb >= distance {
            let t = if tb > ta {
                (distance - ta) / (tb - ta)
            } else {
                0.0
            };
            let point = [
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
            ];
            return Some((point, k as f64 + t));
        }
        if tb <= ta || b[1] < target[1] - FALL_LIMIT {
            return None;
        }
    }
    None
}

fn height_error(shot: &Shot, look: Look, target: [f64; 3]) -> f64 {
    reach(shot, look, target).map_or(f64::NEG_INFINITY, |q| q[1] - target[1])
}

fn solve_pitch(shot: &Shot, yaw: f32, target: [f64; 3]) -> Option<f32> {
    let error = |pitch: f32| height_error(shot, Look { yaw, pitch }, target);
    let mut best: Option<(f32, f64)> = None;
    let mut under = 90.0_f32;
    let mut pitch = under - SCAN_STEP;
    while pitch >= -90.0 {
        let e = error(pitch);
        if e >= 0.0 {
            return Some(bisect(&error, under, pitch));
        }
        if e.is_finite() && best.is_none_or(|(_, b)| e > b) {
            best = Some((pitch, e));
        }
        under = pitch;
        pitch -= SCAN_STEP;
    }
    let (around, _) = best?;
    let below = (around + SCAN_STEP).min(90.0);
    let (mut lo, mut hi) = ((around - SCAN_STEP).max(-90.0), below);
    for _ in 0..PEAK_STEPS {
        let (a, b) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if error(a) < error(b) {
            lo = a;
        } else {
            hi = b;
        }
    }
    let peak = (lo + hi) * 0.5;
    (error(peak) >= 0.0).then(|| bisect(&error, below, peak))
}

fn bisect(error: &impl Fn(f32) -> f64, mut under: f32, mut over: f32) -> f32 {
    for _ in 0..BISECTIONS {
        let mid = (under + over) * 0.5;
        if error(mid) >= 0.0 {
            over = mid;
        } else {
            under = mid;
        }
    }
    over
}

pub(in crate::modules) fn solve(shot: &Shot, target: [f64; 3]) -> Option<Look> {
    let want = look_at(shot.origin, target).yaw;
    let mut look = Look {
        yaw: want,
        pitch: solve_pitch(shot, want, target)?,
    };
    for _ in 0..YAW_PASSES {
        let Some(q) = reach(shot, look, target) else {
            break;
        };
        let off = wrap_degrees(want - look_at(shot.origin, q).yaw);
        if off.abs() < YAW_DONE {
            break;
        }
        look.yaw += off;
        look.pitch = solve_pitch(shot, look.yaw, target)?;
    }
    look.yaw = wrap_degrees(look.yaw);
    Some(look)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(speed: f64) -> Shot {
        Shot {
            flight: projectile::ARROW,
            origin: [0.0, 64.0, 0.0],
            speed,
            shooter: [0.0; 3],
            on_ground: true,
        }
    }

    fn miss(q: [f64; 3], t: [f64; 3]) -> f64 {
        ((q[0] - t[0]).powi(2) + (q[1] - t[1]).powi(2) + (q[2] - t[2]).powi(2)).sqrt()
    }

    #[test]
    fn a_solved_shot_reaches_its_target() {
        let shot = standing(3.0);
        for target in [
            [0.0, 64.0, 10.0],
            [25.0, 70.0, 25.0],
            [-40.0, 50.0, 10.0],
            [0.0, 64.0, -60.0],
        ] {
            let look = solve(&shot, target).expect("in range");
            let q = reach(&shot, look, target).expect("reaches");
            assert!(
                miss(q, target) < 0.05,
                "{target:?}: missed by {} at {look:?}",
                miss(q, target)
            );
        }
    }

    #[test]
    fn a_level_shot_aims_high() {
        let look = solve(&standing(3.0), [0.0, 64.0, 30.0]).unwrap();
        assert!(look.pitch < 0.0 && look.pitch > -15.0, "{look:?}");
    }

    #[test]
    fn a_target_near_the_range_limit_is_found() {
        let shot = standing(3.0);
        let target = [0.0, 64.0, 116.26];
        let look = solve(&shot, target).expect("in range");
        let q = reach(&shot, look, target).expect("reaches");
        assert!(
            miss(q, target) < 0.05,
            "missed by {} at {look:?}",
            miss(q, target)
        );
    }

    #[test]
    fn out_of_range_is_none() {
        assert!(solve(&standing(3.0), [0.0, 64.0, 400.0]).is_none());
        assert!(
            solve(
                &standing(projectile::bow_speed(projectile::MIN_DRAW)),
                [0.0, 64.0, 40.0]
            )
            .is_none()
        );
    }

    #[test]
    fn a_rocket_aims_straight_at_its_target() {
        let shot = Shot {
            flight: projectile::ROCKET,
            speed: projectile::CROSSBOW_ROCKET,
            ..standing(0.0)
        };
        let target = [10.0, 70.0, 30.0];
        let look = solve(&shot, target).unwrap();
        let line = look_at(shot.origin, target);
        assert!(
            (look.yaw - line.yaw).abs() < 0.01 && (look.pitch - line.pitch).abs() < 0.01,
            "{look:?} against {line:?}"
        );
    }

    #[test]
    fn a_strafing_shooter_is_corrected() {
        let shot = Shot {
            shooter: [0.25, 0.0, 0.0],
            ..standing(3.0)
        };
        let target = [0.0, 64.0, 30.0];
        let look = solve(&shot, target).unwrap();
        assert!(look.yaw.abs() > 1.0, "no correction: {look:?}");
        let q = reach(&shot, look, target).unwrap();
        assert!(
            (q[0] - target[0]).abs() < 0.1 && (q[1] - target[1]).abs() < 0.1,
            "{q:?}"
        );
    }
}
