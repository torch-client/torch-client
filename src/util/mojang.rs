use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::platform::time::Instant;

const SPACING: Duration = Duration::from_millis(500);

static NEXT: Mutex<Option<Instant>> = Mutex::new(None);

fn reserve() -> Duration {
    let mut next = NEXT.lock().unwrap_or_else(PoisonError::into_inner);
    let now = Instant::now();
    let turn = next.map_or(now, |t| t.max(now));
    *next = Some(turn + SPACING);
    turn.duration_since(now)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn wait_turn() {
    std::thread::sleep(reserve());
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn wait_turn() {
    crate::platform::time::sleep(reserve()).await;
}
