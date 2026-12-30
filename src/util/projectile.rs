#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Flight {
    pub eye_drop: f64,
    pub gravity: f64,
    pub drag: f64,
    pub falls_first: bool,
}

pub(crate) const ARROW: Flight = Flight {
    eye_drop: 0.1_f32 as f64,
    gravity: 0.05,
    drag: 0.99_f32 as f64,
    falls_first: false,
};

pub(crate) const ROCKET: Flight = Flight {
    eye_drop: 0.15_f32 as f64,
    gravity: 0.0,
    drag: 1.0,
    falls_first: false,
};

pub(crate) const WIND_CHARGE: Flight = Flight {
    eye_drop: 0.0,
    gravity: 0.0,
    drag: 1.0,
    falls_first: false,
};

pub(crate) const fn thrown(gravity: f64) -> Flight {
    Flight {
        eye_drop: 0.1_f32 as f64,
        gravity,
        drag: 0.99_f32 as f64,
        falls_first: true,
    }
}

pub(crate) const CROSSBOW_ARROW: f64 = 3.15_f32 as f64;

pub(crate) const CROSSBOW_ROCKET: f64 = 1.6_f32 as f64;

const FAN_STEP: f64 = 10.0;

pub(crate) const MAX_DRAW: i32 = 20;

pub(crate) const MIN_DRAW: i32 = 3;

const MAX_TICKS: usize = 200;

pub(crate) fn power(time_held: i32) -> f32 {
    let pow = time_held.max(0) as f32 / 20.0;
    ((pow * pow + pow * 2.0) / 3.0).min(1.0)
}

pub(crate) fn bow_speed(time_held: i32) -> f64 {
    power(time_held) as f64 * 3.0
}

pub(crate) fn margin(k: usize) -> f64 {
    ((k as f64 + 1.0 - 2.0) / 20.0).clamp(0.0, 0.3)
}

pub(crate) fn fan(arrows: usize) -> impl Iterator<Item = f64> {
    let sides = arrows.saturating_sub(1) / 2;
    std::iter::once(0.0).chain((1..=sides).flat_map(|i| {
        let off = FAN_STEP * i as f64;
        [-off, off]
    }))
}

pub(crate) fn turned(dir: [f64; 3], up: [f64; 3], degrees: f64) -> [f64; 3] {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let side = [
        up[1] * dir[2] - up[2] * dir[1],
        up[2] * dir[0] - up[0] * dir[2],
        up[0] * dir[1] - up[1] * dir[0],
    ];
    [0, 1, 2].map(|i| dir[i] * cos + side[i] * sin)
}

pub(crate) fn launch(dir: [f64; 3], speed: f64, shooter: [f64; 3], on_ground: bool) -> [f64; 3] {
    [
        dir[0] * speed + shooter[0],
        dir[1] * speed + if on_ground { 0.0 } else { shooter[1] },
        dir[2] * speed + shooter[2],
    ]
}

impl Flight {
    pub fn origin(&self, eye: [f64; 3]) -> [f64; 3] {
        [eye[0], eye[1] - self.eye_drop, eye[2]]
    }

    pub fn step(&self, pos: [f64; 3], vel: [f64; 3]) -> ([f64; 3], [f64; 3]) {
        if self.falls_first {
            let vel = [
                vel[0] * self.drag,
                (vel[1] - self.gravity) * self.drag,
                vel[2] * self.drag,
            ];
            return ([pos[0] + vel[0], pos[1] + vel[1], pos[2] + vel[2]], vel);
        }
        (
            [pos[0] + vel[0], pos[1] + vel[1], pos[2] + vel[2]],
            [
                vel[0] * self.drag,
                vel[1] * self.drag - self.gravity,
                vel[2] * self.drag,
            ],
        )
    }

    pub fn segments(
        self,
        from: [f64; 3],
        vel: [f64; 3],
    ) -> impl Iterator<Item = (usize, [f64; 3], [f64; 3])> {
        let mut state = (from, vel);
        (0..MAX_TICKS).map(move |k| {
            let (pos, vel) = self.step(state.0, state.1);
            let seg = (k, state.0, pos);
            state = (pos, vel);
            seg
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_follows_the_draw() {
        assert_eq!(power(0), 0.0);
        assert_eq!(power(MAX_DRAW), 1.0);
        assert_eq!(power(MAX_DRAW * 3), 1.0);
        assert!(power(MIN_DRAW - 1) < 0.1);
        assert!(power(MIN_DRAW) >= 0.1);
    }

    #[test]
    fn multishot_fans_out_around_the_look() {
        assert_eq!(fan(1).collect::<Vec<_>>(), [0.0]);
        assert_eq!(fan(3).collect::<Vec<_>>(), [0.0, -10.0, 10.0]);
        let (dir, up) = ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        let side = turned(dir, up, 10.0);
        assert!((side[2] - 10.0_f64.to_radians().cos()).abs() < 1e-12);
        assert!((side[0] - 10.0_f64.to_radians().sin()).abs() < 1e-12);
        assert_eq!(side[1], 0.0);
    }

    #[test]
    fn an_arrow_moves_then_drags_then_falls() {
        let (pos, vel) = ARROW.step([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        assert_eq!(pos, [1.0, 1.0, 0.0]);
        assert_eq!(vel, [ARROW.drag, ARROW.drag - ARROW.gravity, 0.0]);
    }

    #[test]
    fn a_throw_falls_then_drags_then_moves() {
        let snowball = thrown(0.03);
        let (pos, vel) = snowball.step([0.0, 0.0, 0.0], [1.0, 1.0, 0.0]);
        assert_eq!(vel, [snowball.drag, (1.0 - 0.03) * snowball.drag, 0.0]);
        assert_eq!(pos, vel);
    }

    #[test]
    fn a_rocket_flies_straight() {
        let (pos, vel) = ROCKET.step([0.0, 0.0, 0.0], [0.0, 1.6, 0.0]);
        assert_eq!(pos, [0.0, 1.6, 0.0]);
        assert_eq!(vel, [0.0, 1.6, 0.0]);
    }
}
