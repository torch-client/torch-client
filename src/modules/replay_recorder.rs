use super::registry::{Id, options, replay_recorder as setting};
use super::store;
#[cfg(feature = "replay")]
use super::{Edge, Phase};

#[cfg(feature = "replay")]
static EDGE: Edge = Edge::new(Id::ReplayRecorder);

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

#[cfg(feature = "replay")]
pub(crate) fn tick(shared: &crate::session::SharedMutex) {
    if EDGE.poll(store()) == Phase::Started && !crate::replay::record::recording() {
        super::chat_math::say(
            shared,
            crate::text::GOLD,
            crate::lang::tr!("replay.next_join"),
        );
    }
}
