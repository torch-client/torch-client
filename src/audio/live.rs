use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

pub trait Live: Send + Sync {
    fn fill(&self, out: &mut [f32]);
}

const BLOCK: usize = 960;

const RUN: usize = 34 * BLOCK;

static WANTED: Mutex<(Option<Arc<dyn Live>>, bool)> = Mutex::new((None, false));

pub(super) fn want(live: Option<Arc<dyn Live>>) {
    *WANTED.lock() = (live, true);
}

pub(super) fn changed() -> bool {
    WANTED.lock().1
}

#[derive(Default)]
pub(super) struct Output(Option<rodio::Sink>);

impl Output {
    pub(super) fn follow(&mut self, handle: &rodio::OutputStreamHandle, reopened: bool) {
        let mut wanted = WANTED.lock();
        if !std::mem::take(&mut wanted.1) && !reopened {
            return;
        }
        let live = wanted.0.clone();
        drop(wanted);
        self.0 = live.and_then(|live| {
            let sink = rodio::Sink::try_new(handle).ok()?;
            sink.append(Source {
                live,
                block: [0.0; BLOCK],
                at: BLOCK,
            });
            Some(sink)
        });
    }
}

struct Source {
    live: Arc<dyn Live>,
    block: [f32; BLOCK],
    at: usize,
}

impl Iterator for Source {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at == BLOCK {
            self.live.fill(&mut self.block);
            self.at = 0;
        }
        let sample = self.block[self.at];
        self.at += 1;
        Some(sample)
    }
}

impl rodio::Source for Source {
    fn current_frame_len(&self) -> Option<usize> {
        Some(RUN)
    }

    fn channels(&self) -> u16 {
        2
    }

    fn sample_rate(&self) -> u32 {
        48_000
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
