use super::registry::{Id, options, replay_recorder as setting};
use super::store;

options! {
    pub enum ReplayFormat {
        ReplayMod = "ReplayMod",
        Torch = "Torch",
    }
}

#[cfg_attr(not(feature = "replay"), allow(dead_code))]
pub fn enabled() -> bool {
    store().enabled(Id::ReplayRecorder)
}

#[cfg_attr(not(feature = "replay"), allow(dead_code))]
pub fn format() -> ReplayFormat {
    store().choice(setting::FORMAT)
}
