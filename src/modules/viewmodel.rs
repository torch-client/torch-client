use super::registry::{Id, viewmodel as setting};
use super::store;

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub pos: [f32; 3],
    pub rot: [f32; 3],
    pub scale: f32,
}

/// Where to put the hand and what it holds, or None to leave it vanilla.
pub fn pose(main_hand: bool, holding: bool) -> Option<Pose> {
    let s = store();
    if !s.enabled(Id::Viewmodel) {
        return None;
    }
    if !holding && !s.flag(setting::EMPTY_HAND) {
        return None;
    }
    Some(if main_hand {
        Pose {
            pos: [
                s.num(setting::MAIN_X),
                s.num(setting::MAIN_Y),
                s.num(setting::MAIN_Z),
            ],
            rot: [
                s.num(setting::MAIN_ROT_X),
                s.num(setting::MAIN_ROT_Y),
                s.num(setting::MAIN_ROT_Z),
            ],
            scale: s.num(setting::MAIN_SCALE),
        }
    } else {
        Pose {
            pos: [
                s.num(setting::OFF_X),
                s.num(setting::OFF_Y),
                s.num(setting::OFF_Z),
            ],
            rot: [
                s.num(setting::OFF_ROT_X),
                s.num(setting::OFF_ROT_Y),
                s.num(setting::OFF_ROT_Z),
            ],
            scale: s.num(setting::OFF_SCALE),
        }
    })
}
