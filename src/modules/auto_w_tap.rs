use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::entity::metadata::Sprinting;

use super::registry::{Id, auto_w_tap as setting, options};
use super::{roll, store};
use crate::session::{MOVE_BACK, MOVE_FORWARD, MOVE_SPRINT};

options! {
    pub enum TapMode {
        WTap = "W-tap",
        STap = "S-tap",
    }
}

#[derive(Clone, Copy)]
struct Pending {
    sprinting: bool,
}

struct State {
    pending: Option<Pending>,
    release: u32,
    repress: bool,
}

const IDLE: State = State {
    pending: None,
    release: 0,
    repress: false,
};

static STATE: Mutex<State> = Mutex::new(IDLE);

pub fn enabled() -> bool {
    store().enabled(Id::AutoWTap)
}

pub fn observe(bot: &Client) {
    if !enabled() {
        return;
    }
    let sprinting = bot.component::<Sprinting>().is_ok_and(|sp| **sp);
    STATE.lock().unwrap().pending = Some(Pending { sprinting });
}

pub fn keys(bot: &Client, flags: u8) -> u8 {
    let mut state = STATE.lock().unwrap();
    if !enabled() {
        *state = IDLE;
        return flags;
    }

    if let Some(hit) = state.pending
        && bot.component::<AttackQueued>().is_err()
        && !crate::play::module_hooks::criticals::holding(bot)
    {
        state.pending = None;
        let s = store();
        if hit.sprinting && roll(0.0, 100.0) < s.num(setting::CHANCE) {
            let (lo, hi) = s.range(setting::RELEASE_TICKS);
            let (lo, hi) = (lo.min(hi).round(), hi.max(lo).round());
            state.release = roll(lo, hi + 1.0).min(hi).max(1.0) as u32;
        }
    }

    if flags & MOVE_FORWARD == 0 {
        state.release = 0;
        state.repress = false;
        return flags;
    }

    if state.release > 0 {
        state.release -= 1;
        state.repress = true;
        let flags = flags & !(MOVE_FORWARD | MOVE_SPRINT);
        return match store().choice(setting::MODE) {
            TapMode::WTap => flags,
            TapMode::STap => flags | MOVE_BACK,
        };
    }

    if std::mem::take(&mut state.repress) {
        flags | MOVE_SPRINT
    } else {
        flags
    }
}
