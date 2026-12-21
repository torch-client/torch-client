use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};

use super::registry::{Id, air_jump as setting};
use super::{Edge, Phase, store};
use crate::session::{MOVE_JUMP, MOVE_SNEAK};

static EDGE: Edge = Edge::new(Id::AirJump);

static TAPPED: AtomicBool = AtomicBool::new(false);

static LEVEL: AtomicI32 = AtomicI32::new(0);

static SNEAKING: AtomicBool = AtomicBool::new(false);

pub fn tap() {
    if store().enabled(Id::AirJump) && !super::freecam::active() {
        TAPPED.store(true, Relaxed);
    }
}

pub fn poll(airborne: bool, keys: u8, layer: i32) -> bool {
    let s = store();
    let started = match EDGE.poll(s) {
        Phase::Off | Phase::Stopped => {
            TAPPED.store(false, Relaxed);
            return false;
        }
        Phase::Started => true,
        Phase::Running => false,
    };
    if started {
        LEVEL.store(layer, Relaxed);
    }
    let tapped = TAPPED.swap(false, Relaxed);
    let sneak = keys & MOVE_SNEAK != 0;
    let sneak_pressed = !SNEAKING.swap(sneak, Relaxed) && sneak && !started;
    if !airborne || super::freecam::active() || s.enabled(Id::Flight) {
        return false;
    }
    if tapped {
        LEVEL.store(layer, Relaxed);
        return true;
    }
    if sneak_pressed {
        LEVEL.fetch_sub(1, Relaxed);
    }
    s.flag(setting::MAINTAIN_LEVEL) && keys & MOVE_JUMP != 0 && layer == LEVEL.load(Relaxed)
}
