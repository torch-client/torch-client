use super::registry::{Id, options, viewmodel as setting};
use super::store;
use crate::entities::living::SwingAnimation;

options! {
    pub enum ActiveSwingMode {
        Default = "Default",
        Alternative = "Alternative",
    }
}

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

pub fn active_swing_mode() -> ActiveSwingMode {
    let s = store();
    if s.enabled(Id::Viewmodel) {
        s.choice(setting::SWING_MODE)
    } else {
        ActiveSwingMode::Default
    }
}

pub fn speed_modifier(animation: SwingAnimation) -> SwingAnimation {
    let s = store();
    if !s.enabled(Id::Viewmodel) {
        return animation;
    }
    let ticks = s.num(setting::SPEED_MODIFIER) as i32;
    SwingAnimation {
        duration: (animation.duration + ticks).max(1),
        ..animation
    }
}

pub fn swing_offset(main_hand: bool) -> f32 {
    let s = store();
    if !s.enabled(Id::Viewmodel) {
        return 0.0;
    }
    s.num(if main_hand {
        setting::MAIN_OFFSET
    } else {
        setting::OFF_OFFSET
    })
}

pub fn disable_swing() -> bool {
    let s = store();
    s.enabled(Id::Viewmodel) && s.flag(setting::DISABLE_SWING)
}

pub fn old_animations() -> bool {
    let s = store();
    s.enabled(Id::Viewmodel) && s.flag(setting::OLD_ANIMATIONS)
}

pub fn idle_sword_slash() -> bool {
    let s = store();
    s.enabled(Id::Viewmodel) && s.flag(setting::IDLE_SWORD_SLASH)
}

pub fn disable_equip_animation() -> bool {
    let s = store();
    s.enabled(Id::Viewmodel) && s.flag(setting::DISABLE_EQUIP_ANIMATION)
}

pub fn hide_hand_models() -> bool {
    let s = store();
    s.enabled(Id::Viewmodel) && s.flag(setting::HIDE_HAND_MODELS)
}

pub fn eat_intensity() -> Option<(f32, f32)> {
    let s = store();
    if !s.enabled(Id::Viewmodel) {
        return Some((1.0, 1.0));
    }
    if s.flag(setting::CUSTOM_ANIMATION) {
        Some((s.num(setting::INTENSITY_X), s.num(setting::INTENSITY_Y)))
    } else if s.flag(setting::DISABLE_VANILLA_ANIMATION) {
        None
    } else {
        Some((1.0, 1.0))
    }
}
