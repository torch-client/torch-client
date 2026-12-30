use super::registry::{Id, anti_hunger as setting};
use super::store;

pub fn hides_sprint() -> bool {
    let s = store();
    s.enabled(Id::AntiHunger) && s.flag(setting::SPRINT)
}

pub fn hides_ground() -> bool {
    let s = store();
    s.enabled(Id::AntiHunger) && s.flag(setting::ON_GROUND)
}
