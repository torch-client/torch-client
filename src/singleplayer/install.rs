use std::sync::Mutex;

use crate::client::release::Progress;

mod web;
pub(crate) use web::{start, unsupported_local_page};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    Idle,
    Asking,
    Downloading,
    Installing,
    Done,
    Failed(String),
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);
static PROGRESS: Progress = Progress::new();

fn set_stage(stage: Stage) {
    *STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = stage;
}

pub(crate) fn stage() -> Stage {
    STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

pub(crate) fn progress() -> (u64, u64) {
    PROGRESS.get()
}

fn begin() -> bool {
    {
        let mut stage = STAGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !matches!(*stage, Stage::Idle | Stage::Failed(_)) {
            return false;
        }
        *stage = Stage::Asking;
    }
    PROGRESS.reset();
    true
}

pub(crate) fn cancel() {
    PROGRESS.cancel();
}

pub(crate) fn dismiss() {
    let mut stage = STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if matches!(*stage, Stage::Failed(_)) {
        *stage = Stage::Idle;
    }
}
