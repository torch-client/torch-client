use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use super::registry::{Id, flight as setting, options};
use super::{Edge, Phase, store};

pub const SINK_STEP: f64 = 0.031_30;

const SINK_TICKS: u32 = 5;

static EDGE: Edge = Edge::new(Id::Flight);

static PHASE: AtomicU32 = AtomicU32::new(0);

static SINK: AtomicBool = AtomicBool::new(false);

static LAST_MODE: AtomicU8 = AtomicU8::new(FlyMode::Abilities as u8);

static SCROLLS: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
pub enum State {
    Idle,
    On(f32),
    Release,
    Drop,
    Velocity(VelocityFly),
}

#[derive(Clone, Copy, Debug)]
pub struct VelocityFly {
    pub speed: f32,
    pub vertical: f64,
    pub no_sneak: bool,
    pub drop: bool,
    pub collide: bool,
}

impl VelocityFly {
    pub fn air_speed(&self, sprinting: bool) -> f32 {
        if self.collide {
            return self.speed;
        }
        self.speed * if sprinting { 15.0 } else { 10.0 }
    }
}

options! {
    pub enum FlyMode {
        Abilities = "Abilities",
        Velocity = "Velocity",
        Collide = "Collide",
    }
}

impl FlyMode {
    pub fn velocity_based(self) -> bool {
        matches!(self, FlyMode::Velocity | FlyMode::Collide)
    }
}

options! {
    pub enum AntiKick {
        Off = "Off",
        Drop = "Drop",
        Packet = "Packet",
    }
}

pub fn poll() -> State {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return State::Idle,
        Phase::Stopped => {
            idle();
            SCROLLS.store(0, Relaxed);
            return State::Release;
        }
        Phase::Started => {
            idle();
            SCROLLS.store(0, Relaxed);
            LAST_MODE.store(s.choice(setting::MODE) as u8, Relaxed);
        }
        Phase::Running => {}
    }

    let fly = s.choice(setting::MODE);
    if LAST_MODE.swap(fly as u8, Relaxed) != fly as u8 && fly.velocity_based() {
        idle();
        return State::Release;
    }

    let collide = fly == FlyMode::Collide;
    let speed = if collide {
        s.num(setting::COLLIDE_SPEED)
    } else {
        s.num(setting::SPEED)
    };
    let velocity = |drop: bool| {
        State::Velocity(VelocityFly {
            speed,
            vertical: if collide {
                0.0
            } else {
                f64::from(speed)
                    * if s.flag(setting::VERTICAL_SPEED_MATCH) {
                        10.0
                    } else {
                        5.0
                    }
                },
            no_sneak: s.flag(setting::NO_SNEAK),
            drop,
            collide,
        })
    };
    let mode = s.choice(setting::ANTI_KICK);
    if mode == AntiKick::Off {
        idle();
        return if fly.velocity_based() {
            velocity(false)
        } else {
            State::On(speed)
        };
    }

    let every = s.num(setting::EVERY).max(1.0) as u32;
    let mut hold = s.num(setting::FOR).max(1.0) as u32;
    if mode == AntiKick::Packet {
        hold = hold.max(SINK_TICKS);
    }
    let phase = PHASE.fetch_add(1, Relaxed) % (every + hold);
    let window = phase >= every;

    let sink = window && (phase - every).is_multiple_of(2);
    SINK.store(sink && mode == AntiKick::Packet, Relaxed);
    let drop = window && mode == AntiKick::Drop;
    match fly {
        FlyMode::Velocity | FlyMode::Collide => velocity(drop),
        FlyMode::Abilities if drop => State::Drop,
        FlyMode::Abilities => State::On(speed),
    }
}

fn idle() {
    PHASE.store(0, Relaxed);
    SINK.store(false, Relaxed);
}

pub fn forcing() -> bool {
    let s = store();
    s.enabled(Id::Flight) && s.choice(setting::MODE) == FlyMode::Abilities
}

pub fn no_sneak() -> bool {
    let s = store();
    s.enabled(Id::Flight)
        && s.choice(setting::MODE) == FlyMode::Velocity
        && s.flag(setting::NO_SNEAK)
}

pub fn scroll_boost() -> bool {
    let s = store();
    s.enabled(Id::Flight) && s.flag(setting::SCROLL_BOOST)
}

pub fn take_scroll(notches: u32) {
    SCROLLS.fetch_add(notches, Relaxed);
}

pub fn scroll_boosts() -> (u32, f64) {
    let n = SCROLLS.swap(0, Relaxed);
    if n == 0 || !scroll_boost() {
        return (0, 0.0);
    }
    (n, f64::from(store().num(setting::BOOST_STRENGTH)))
}

pub fn sinking() -> bool {
    SINK.load(Relaxed)
}
