use super::registry::{Id, animations as setting};
use super::store;
use crate::entities::living::SwingAnimation;

pub fn enabled() -> bool {
    store().enabled(Id::Animations)
}

/// Stretches or squeezes how long your own swing plays. 1 leaves it alone.
pub fn scale(animation: SwingAnimation) -> SwingAnimation {
    if !enabled() {
        return animation;
    }
    let speed = store().num(setting::SWING_SPEED).clamp(0.1, 4.0);
    SwingAnimation {
        duration: ((animation.duration as f32 / speed).round() as i32).max(1),
        ..animation
    }
}
