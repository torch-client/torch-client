use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::registry::{Id, auto_clicker as setting, handle, options};
use super::{Edge, Phase, delay_ticks, store};
use crate::session::SharedMutex;

options! {
    pub enum ClickMode {
        None = "None",
        Click = "Click",
        Hold = "Hold",
    }
}

static EDGE: Edge = Edge::new(Id::AutoClicker);

static COOLDOWN: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

pub fn press(
    shared: &SharedMutex,
    attack_held: bool,
    attack_clicked: bool,
    use_held: bool,
    use_clicked: bool,
) -> (bool, bool, bool, bool) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off | Phase::Stopped => return (attack_held, attack_clicked, use_held, use_clicked),
        Phase::Started => COOLDOWN.iter().for_each(|c| c.store(0, Relaxed)),
        Phase::Running => {}
    }
    if s.flag(setting::DISABLE_IN_UI) && shared.lock().unwrap().screen_open {
        return (attack_held, attack_clicked, use_held, use_clicked);
    }
    let (hold_left, click_left) = button(&COOLDOWN[0], setting::LEFT, setting::LEFT_DELAY);
    let (hold_right, click_right) = button(&COOLDOWN[1], setting::RIGHT, setting::RIGHT_DELAY);
    (
        attack_held || hold_left,
        attack_clicked || click_left,
        use_held || hold_right,
        use_clicked || click_right,
    )
}

fn button(
    cooldown: &AtomicU32,
    mode: handle::Enum<ClickMode>,
    delay: handle::Range,
) -> (bool, bool) {
    let s = store();
    match s.choice(mode) {
        ClickMode::None => (false, false),
        ClickMode::Hold => (true, false),
        ClickMode::Click => {
            let left = cooldown.load(Relaxed);
            if left > 1 {
                cooldown.store(left - 1, Relaxed);
                return (false, false);
            }
            cooldown.store(delay_ticks(s.range(delay)).max(1) as u32, Relaxed);
            (false, true)
        }
    }
}
