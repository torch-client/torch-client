use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::registry::{Id, auto_sign as setting};
use super::sign_writer::{self, How, Lines};
use super::{roll_range, store};
use crate::session::{SESSION_EPOCH, SessionState, SignEditRequest, SignUpdateRequest};

struct Saved {
    lines: Lines,
    stamp: (u32, u64),
}

static SAVED: Mutex<Option<Saved>> = Mutex::new(None);

fn stamp() -> (u32, u64) {
    (
        store().toggle_count(Id::AutoSign),
        SESSION_EPOCH.load(Relaxed),
    )
}

fn how() -> How {
    let s = store();
    let ms = if s.flag(setting::DELAY) {
        roll_range(s.range(setting::DELAY_TIME))
    } else {
        0.0
    };
    How {
        delay: Duration::from_millis(ms as u64),
        aimed: false,
    }
}

pub fn sent(update: &SignUpdateRequest) {
    if !store().enabled(Id::AutoSign) || !update.was_blank || sign_writer::is_blank(&update.lines) {
        return;
    }
    {
        let stamp = stamp();
        let mut saved = SAVED.lock().unwrap_or_else(PoisonError::into_inner);
        if saved.as_ref().is_none_or(|s| s.stamp != stamp) {
            *saved = Some(Saved {
                lines: update.lines.clone(),
                stamp,
            });
        }
    }
    if store().flag(setting::BOTH) {
        sign_writer::follow(update.pos, !update.front, update.lines.clone(), how());
    }
}

pub fn answer(session: &mut SessionState, req: &SignEditRequest) -> bool {
    if !store().enabled(Id::AutoSign) || !req.blank {
        return false;
    }
    let lines = match &*SAVED.lock().unwrap_or_else(PoisonError::into_inner) {
        Some(saved) if saved.stamp == stamp() => saved.lines.clone(),
        _ => return false,
    };
    let other = store().flag(setting::BOTH).then(|| lines.clone());
    sign_writer::write(session, req.pos, req.front, lines, other, how());
    true
}
