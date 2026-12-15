pub(crate) mod classes;
pub(crate) mod format;
pub(crate) mod index;
pub(crate) mod play;
pub(crate) mod record;
pub(crate) mod selfplayer;
pub(crate) mod store;

use std::sync::atomic::{AtomicBool, Ordering};

static PLAYING: AtomicBool = AtomicBool::new(false);

#[inline]
pub(crate) fn active() -> bool {
    PLAYING.load(Ordering::Relaxed)
}

pub(crate) fn session_ended() {
    record::stop();
    if PLAYING.swap(false, Ordering::Relaxed) {
        play::ended();
    }
}

pub(crate) fn install() {
    record::install_hook();
}

pub(crate) const VIEWER_ENTITY_ID: i32 = -0x5250_4c59;

pub(crate) const VIEWER_UUID: u128 = 0x7265_706c_6179_0000_8000_0000_0000_0001;

pub(crate) const VIEWER_NAME: &str = "ReplayViewer";
