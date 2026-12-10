use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use azalea_core::position::Vec3;

use super::registry::{Id, boat_fly as setting};
use super::{Edge, Phase, store};
use crate::play::riding::Keys;
use crate::util::mth::DEG_TO_RAD;

const SINK_TICKS: u32 = 3;

static EDGE: Edge = Edge::new(Id::BoatFly);
static CLOCK: AtomicU32 = AtomicU32::new(0);

pub fn active() -> bool {
    store().enabled(Id::BoatFly)
}

pub fn drive(velocity: &mut Vec3, y_rot: &mut f32, delta_rotation: &mut f32, keys: Keys, yaw: f32) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off | Phase::Stopped => return,
        Phase::Started => CLOCK.store(0, Relaxed),
        Phase::Running => {}
    }
    let clock = CLOCK.fetch_add(1, Relaxed);

    if s.flag(setting::LOCK_YAW) {
        *y_rot = yaw;
        *delta_rotation = 0.0;
    }

    let forward = keys.up as i32 - keys.down as i32;
    let strafe = keys.left as i32 - keys.right as i32;
    let speed = s.num(setting::SPEED) as f64 / 20.0;
    let (sin, cos) = (
        (yaw * DEG_TO_RAD).sin() as f64,
        (yaw * DEG_TO_RAD).cos() as f64,
    );
    let (mut x, mut z) = (
        -sin * forward as f64 + cos * strafe as f64,
        cos * forward as f64 + sin * strafe as f64,
    );
    let length = x.hypot(z);
    if length > 0.0 {
        x = x / length * speed;
        z = z / length * speed;
    }

    let vertical = s.num(setting::VERTICAL) as f64 / 20.0;
    let mut y = match (keys.jump, keys.sprint) {
        (true, _) => vertical,
        (false, true) => -(s.num(setting::SINK) as f64) / 20.0,
        _ => 0.0,
    };
    if y == 0.0 && s.flag(setting::ANTI_KICK) {
        let every = (s.num(setting::ANTI_KICK_DELAY).round() as u32).max(1);
        let step = s.num(setting::ANTI_KICK_DROP) as f64 / f64::from(SINK_TICKS);
        let at = clock % (every + 2 * SINK_TICKS);
        if at >= every + SINK_TICKS {
            y = step;
        } else if at >= every {
            y = -step;
        }
    }
    *velocity = Vec3::new(x, y, z);
}
