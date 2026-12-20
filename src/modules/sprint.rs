use super::registry::Id;
use super::store;
use crate::session::{MOVE_FORWARD, MOVE_SNEAK, MOVE_SPRINT};

pub fn enabled() -> bool {
    store().enabled(Id::Sprint)
}

/// Sprint only while moving forward and not sneaking, as the vanilla key does.
pub fn flags(current: u8) -> u8 {
    if current & MOVE_FORWARD != 0 && current & MOVE_SNEAK == 0 {
        MOVE_SPRINT
    } else {
        0
    }
}
