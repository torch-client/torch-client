use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::platform::time::epoch;

const SAMPLES: usize = 20;
const FULL: f32 = 20.0;
const SETTLE_MS: u64 = 4000;
const NEVER: u64 = u64::MAX;

struct Ring {
    rates: [f32; SAMPLES],
    next: usize,
}

static RING: Mutex<Ring> = Mutex::new(Ring {
    rates: [0.0; SAMPLES],
    next: 0,
});
static JOINED: AtomicU64 = AtomicU64::new(NEVER);
static LAST: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

pub(crate) fn on_join() {
    let now = now_ms();
    let mut ring = RING.lock().unwrap();
    ring.rates = [0.0; SAMPLES];
    ring.next = 0;
    JOINED.store(now, Ordering::Relaxed);
    LAST.store(now, Ordering::Relaxed);
}

pub(crate) fn on_set_time() {
    let now = now_ms();
    let elapsed = now.saturating_sub(LAST.swap(now, Ordering::Relaxed)) as f32 / 1000.0;
    let mut ring = RING.lock().unwrap();
    let at = ring.next;
    ring.rates[at] = (FULL / elapsed).clamp(0.0, FULL);
    ring.next = (at + 1) % SAMPLES;
}

fn settled(now: u64) -> bool {
    let joined = JOINED.load(Ordering::Relaxed);
    joined != NEVER && now.saturating_sub(joined) >= SETTLE_MS
}

pub fn tick_rate() -> f32 {
    if !settled(now_ms()) {
        return FULL;
    }
    let ring = RING.lock().unwrap();
    let (sum, count) = ring
        .rates
        .iter()
        .filter(|&&rate| rate > 0.0)
        .fold((0.0, 0u32), |(sum, count), &rate| (sum + rate, count + 1));
    if count == 0 { FULL } else { sum / count as f32 }
}

pub fn since_last_tick() -> f32 {
    let now = now_ms();
    if !settled(now) {
        return 0.0;
    }
    now.saturating_sub(LAST.load(Ordering::Relaxed)) as f32 / 1000.0
}
