use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea_core::position::{BlockPos, Vec3};
use azalea_world::World;

use super::solve::{Shot, arrival, solve};
use crate::modules::outline::Box3;
use crate::modules::sent::{Look, centre, distance};
use crate::util::lead::{GRAVITY, STILL, Track, in_web, walk};

const PASSES: usize = 8;
const SETTLED: f64 = 0.05;
const SPARE: f64 = 3.0;
const LONGEST: f64 = 80.0;

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::modules) struct Gait {
    pub on_ground: bool,
    pub floats: bool,
    pub interval: usize,
}

pub(super) struct Meeting {
    pub look: Look,
    pub point: [f64; 3],
}

pub(super) struct Course {
    boxes: Vec<Box3>,
    lag: usize,
}

impl Course {
    pub fn still(bounds: Box3) -> Course {
        Course {
            boxes: vec![bounds],
            lag: 0,
        }
    }

    pub fn ahead(
        w: &World,
        bounds: Box3,
        gait: Gait,
        track: &Track,
        lag: usize,
        shot: &Shot,
    ) -> Course {
        let mut speed = track.speed();
        let slow = speed[0].hypot(speed[2]) < STILL;
        if in_web(w, &bounds) || (gait.on_ground && slow) {
            return Course::still(bounds);
        }
        let flight = shot.ticks_over(distance(shot.origin, centre(bounds.0, bounds.1)));
        let ticks = lag + (flight * SPARE).min(LONGEST).ceil() as usize;
        if gait.floats || in_water(w, &bounds) || (!gait.on_ground && track.level()) {
            return Course::straight(bounds, speed, lag, ticks);
        }
        if slow {
            (speed[0], speed[2]) = (0.0, 0.0);
        }
        if !gait.on_ground {
            speed[1] -= GRAVITY * (track.interval() - 1) as f64 * 0.5;
        }
        Course {
            boxes: walk(w, bounds, speed, gait.on_ground, ticks),
            lag,
        }
    }

    fn straight((min, max): Box3, speed: [f64; 3], lag: usize, ticks: usize) -> Course {
        let at =
            |corner: [f64; 3], tick: usize| [0, 1, 2].map(|i| corner[i] + speed[i] * tick as f64);
        Course {
            boxes: (0..=ticks)
                .map(|tick| (at(min, tick), at(max, tick)))
                .collect(),
            lag,
        }
    }

    pub fn during(&self, k: usize) -> Box3 {
        self.boxes[(self.lag + k).min(self.boxes.len() - 1)]
    }

    fn middle(&self, ticks: f64) -> Option<[f64; 3]> {
        let last = self.boxes.len() - 1;
        let of = |i: usize| centre(self.boxes[i].0, self.boxes[i].1);
        if last == 0 {
            return Some(of(0));
        }
        let tick = self.lag as f64 + ticks;
        if tick > last as f64 {
            return None;
        }
        let (a, b) = (of(tick as usize), of((tick as usize + 1).min(last)));
        let part = tick.fract();
        Some([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * part))
    }

    pub fn meet(&self, shot: &Shot) -> Option<Meeting> {
        let mut point = self.middle(0.0)?;
        for _ in 0..PASSES {
            let look = solve(shot, point)?;
            let (_, ticks) = arrival(shot, look, point)?;
            let next = self.middle((ticks - 0.5).max(0.0))?;
            if distance(point, next) <= SETTLED {
                return Some(Meeting { look, point });
            }
            point = next;
        }
        None
    }
}

fn in_water(w: &World, (min, max): &Box3) -> bool {
    let [x, y, z] = centre(*min, *max);
    w.get_block_state(BlockPos::from(Vec3::new(x, y, z)))
        .is_some_and(|b| FluidState::from(b).kind == FluidKind::Water)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::projectile;

    fn shot() -> Shot {
        Shot {
            flight: projectile::ARROW,
            origin: [0.0, 65.5, 0.0],
            speed: 3.0,
            shooter: [0.0; 3],
            on_ground: true,
        }
    }

    fn player(x: f64, z: f64) -> Box3 {
        ([x - 0.3, 64.0, z - 0.3], [x + 0.3, 65.8, z + 0.3])
    }

    fn hits(course: &Course, met: &Meeting) -> bool {
        let shot = shot();
        let (point, ticks) = arrival(&shot, met.look, met.point).unwrap();
        let (min, max) = course.during(ticks as usize);
        (0..3).all(|i| (min[i] - 0.05..=max[i] + 0.05).contains(&point[i]))
    }

    #[test]
    fn a_target_that_stays_is_aimed_at_where_it_is() {
        let met = Course::still(player(0.0, 30.0)).meet(&shot()).unwrap();
        assert_eq!(met.point, centre(player(0.0, 30.0).0, player(0.0, 30.0).1));
    }

    #[test]
    fn a_sprinting_target_is_met() {
        for speed in [[0.28, 0.0, 0.0], [0.0, 0.0, 0.28], [0.0, 0.0, -0.28]] {
            let course = Course::straight(player(0.0, 30.0), speed, 3, 80);
            let met = course.meet(&shot()).unwrap();
            assert!(hits(&course, &met), "{speed:?}");
        }
    }

    #[test]
    fn a_target_that_outruns_the_arrow_is_not_met() {
        let course = Course::straight(player(0.0, 30.0), [0.0, 0.0, 3.5], 0, 80);
        assert!(course.meet(&shot()).is_none());
    }
}
