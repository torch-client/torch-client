use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::registry::{Id, dash as setting};
use super::{Edge, Phase, store};
use crate::gui::keybinds::Bound;

static EDGE: Edge = Edge::new(Id::Dash);

static TIMER: AtomicU32 = AtomicU32::new(0);

static SCROLLS: AtomicU32 = AtomicU32::new(0);

static TAPS: AtomicU32 = AtomicU32::new(0);

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !store().enabled(Id::Dash) {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        TAPS.fetch_add(1, Relaxed);
    }
}

fn keyed() -> bool {
    !matches!(store().key(setting::KEY), Bound::Unbound)
}

pub fn boosts() -> u32 {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => {
            TAPS.store(0, Relaxed);
            return 0;
        }
        Phase::Stopped => {
            SCROLLS.store(0, Relaxed);
            TAPS.store(0, Relaxed);
            return 0;
        }
        Phase::Started => {
            TIMER.store(interval(), Relaxed);
            SCROLLS.store(0, Relaxed);
            TAPS.store(0, Relaxed);
            if !s.flag(setting::AUTO_BOOST) && !s.flag(setting::SCROLL_BOOST) && !keyed() {
                s.set_enabled(Id::Dash, false);
                return 1;
            }
        }
        Phase::Running => {}
    }
    let mut n = SCROLLS.swap(0, Relaxed) + TAPS.swap(0, Relaxed);
    if s.flag(setting::AUTO_BOOST) {
        match TIMER.load(Relaxed) {
            0 => {
                n += 1;
                TIMER.store(interval(), Relaxed);
            }
            t => TIMER.store(t - 1, Relaxed),
        }
    }
    n
}

pub fn strength() -> f64 {
    f64::from(store().num(setting::STRENGTH))
}

fn interval() -> u32 {
    store().num(setting::INTERVAL).round() as u32
}

fn scroll_boost() -> bool {
    store().enabled(Id::Dash) && store().flag(setting::SCROLL_BOOST)
}

pub fn claims_scroll(left_alt: bool) -> bool {
    left_alt && (scroll_boost() || super::flight::scroll_boost())
}

pub fn take_scroll(notches: u32) {
    if notches == 0 {
        return;
    }
    if scroll_boost() {
        SCROLLS.fetch_add(notches, Relaxed);
    } else {
        super::flight::take_scroll(notches);
    }
}
