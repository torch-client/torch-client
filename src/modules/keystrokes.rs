use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};

use super::edge::{Edge, Phase};
use super::registry::{Id, keystrokes as setting};
use super::store;
use crate::gui::Snapshot;
use crate::gui::keybinds::{Action, Bound, KeyBinds};
use crate::gui::painter::Painter;
use crate::session::{MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT};

const KEY_W: f32 = 24.0;
const KEY_H: f32 = 16.0;
const JUMP_H: f32 = 12.0;
const BUTTON_H: f32 = 22.0;
const GAP: f32 = 2.0;

pub const WIDTH: f32 = KEY_W * 3.0 + GAP * 2.0;
pub const HEIGHT: f32 = KEY_H * 2.0 + JUMP_H + BUTTON_H + GAP * 3.0;

const BUTTON_W: f32 = (WIDTH - GAP) / 2.0;
const JUMP_Y: f32 = (KEY_H + GAP) * 2.0;
const BUTTON_Y: f32 = JUMP_Y + JUMP_H + GAP;

const BOXES: [(Action, [f32; 4]); 7] = [
    (Action::Forward, [KEY_W + GAP, 0.0, KEY_W, KEY_H]),
    (Action::Left, [0.0, KEY_H + GAP, KEY_W, KEY_H]),
    (Action::Back, [KEY_W + GAP, KEY_H + GAP, KEY_W, KEY_H]),
    (
        Action::Right,
        [(KEY_W + GAP) * 2.0, KEY_H + GAP, KEY_W, KEY_H],
    ),
    (Action::Jump, [0.0, JUMP_Y, WIDTH, JUMP_H]),
    (Action::Attack, [0.0, BUTTON_Y, BUTTON_W, BUTTON_H]),
    (Action::Use, [BUTTON_W + GAP, BUTTON_Y, BUTTON_W, BUTTON_H]),
];
const ATTACK: usize = 5;

#[derive(Default)]
struct Clicks(VecDeque<u64>);

impl Clicks {
    const WINDOW_MS: u64 = 1000;

    fn press(&mut self, now: u64) {
        self.0.push_back(now);
        while self
            .0
            .front()
            .is_some_and(|&at| now - at >= Self::WINDOW_MS)
        {
            self.0.pop_front();
        }
    }

    fn count(&self, now: u64) -> usize {
        self.0
            .iter()
            .filter(|&&at| now.saturating_sub(at) < Self::WINDOW_MS)
            .count()
    }
}

struct State {
    held: [bool; 7],
    bound: [Bound; 7],
    clicks: [Clicks; 2],
}

impl State {
    const fn new() -> State {
        State {
            held: [false; 7],
            bound: [Bound::Unbound; 7],
            clicks: [Clicks(VecDeque::new()), Clicks(VecDeque::new())],
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::new());
static EDGE: Edge = Edge::new(Id::Keystrokes);

pub(crate) fn update(binds: &KeyBinds, walk: u8, held: [bool; 2], pressed: [bool; 2]) {
    let phase = EDGE.poll(store());
    if phase == Phase::Off {
        return;
    }
    let mut st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if phase != Phase::Running {
        *st = State::new();
    }
    if phase == Phase::Stopped {
        return;
    }
    let down = |bit: u8| walk & bit != 0;
    st.held = [
        down(MOVE_FORWARD),
        down(MOVE_LEFT),
        down(MOVE_BACK),
        down(MOVE_RIGHT),
        down(MOVE_JUMP),
        held[0],
        held[1],
    ];
    st.bound = BOXES.map(|(action, _)| binds.bound(action));
    let now = crate::platform::time::epoch_ms();
    for (clicks, pressed) in st.clicks.iter_mut().zip(pressed) {
        if pressed {
            clicks.press(now);
        }
    }
}

fn fit(name: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(name) <= max {
        return name.to_owned();
    }
    let mut short: String = if name.contains(' ') {
        name.split_whitespace()
            .filter_map(|word| word.chars().next())
            .collect()
    } else {
        name.to_owned()
    };
    while width(&short) > max && short.pop().is_some() {}
    short
}

pub fn draw(p: &mut Painter, _: &Snapshot) {
    let now = crate::platform::time::epoch_ms();
    let (held, bound, clicks) = {
        let st = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        (
            st.held,
            st.bound,
            [st.clicks[0].count(now), st.clicks[1].count(now)],
        )
    };
    let cps = store().flag(setting::CPS);
    for (i, (_, [x, y, w, h])) in BOXES.into_iter().enumerate() {
        let (back, rgb) = if held[i] {
            (0xE6FF_FFFF, 0x10_1010)
        } else {
            (0x7000_0000, 0xFF_FFFF)
        };
        p.fill(x, y, w, h, back);
        let name = match bound[i] {
            Bound::Unbound => "-".to_owned(),
            key => fit(key.display_name(), w - 2.0, |s| p.atlas.font.width_str(s)),
        };
        let mut line = |text: &str, y: f32| p.text_centered(text, x + w / 2.0, y, rgb, !held[i]);
        if cps && i >= ATTACK {
            line(&name, y + 2.0);
            line(
                &crate::lang::trf!("modmsg.keystrokes.cps", clicks[i - ATTACK]),
                y + 12.0,
            );
        } else {
            line(&name, y + (h - 8.0) / 2.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_count_for_one_second() {
        let mut c = Clicks::default();
        assert_eq!(c.count(5000), 0);
        for at in [5000, 5400, 5400, 5999] {
            c.press(at);
        }
        assert_eq!(c.count(5999), 4);
        assert_eq!(c.count(6000), 3);
        assert_eq!(c.count(6400), 1);
        assert_eq!(c.count(6999), 0);
        c.press(9000);
        assert_eq!(c.0.len(), 1, "old presses are dropped");
    }

    #[test]
    fn long_key_names_fit_their_box() {
        let fit = |name| fit(name, 22.0, |s| s.chars().count() as f32 * 6.0);
        assert_eq!(fit("W"), "W");
        assert_eq!(fit("Left Control"), "LC");
        assert_eq!(fit("Keypad 8"), "K8");
        assert_eq!(fit("Backspace"), "Bac");
    }
}
