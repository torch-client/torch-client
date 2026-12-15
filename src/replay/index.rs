use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::classes::{Class, Phase, chunk_of, classes};
use super::format::Opened;

pub(crate) struct Indexer {
    ends: Vec<u32>,
    live: HashMap<(i32, i32), u32>,
    phase: Phase,
    last_ms: u32,
}

impl Indexer {
    pub(crate) fn new() -> Indexer {
        Indexer {
            ends: Vec::new(),
            live: HashMap::new(),
            phase: Phase::Login,
            last_ms: 0,
        }
    }

    #[inline]
    pub(crate) fn feed(&mut self, t_ms: u32, frame: &[u8]) {
        self.last_ms = t_ms;
        let (class, body) = classes().frame(self.phase, frame);
        match class {
            Class::ChunkLoad => {
                if let Some(key) = chunk_of(class, &frame[body..]) {
                    let k = self.ends.len() as u32;
                    if let Some(old) = self.live.insert(key, k) {
                        self.ends[old as usize] = t_ms;
                    }
                }
                self.ends.push(u32::MAX);
            }
            Class::ChunkForget => {
                if let Some(key) = chunk_of(class, &frame[body..])
                    && let Some(k) = self.live.remove(&key)
                {
                    self.ends[k as usize] = t_ms;
                }
            }
            _ => {}
        }
        self.phase = self.phase.after(class);
    }

    pub(crate) fn last_ms(&self) -> u32 {
        self.last_ms
    }

    pub(crate) fn finish(self) -> Vec<u32> {
        self.ends
    }
}

#[derive(Clone, Default)]
pub(crate) struct Shared(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    ends: Option<Arc<[u32]>>,
    duration_ms: Option<u32>,
    failed: bool,
}

impl Shared {
    pub(crate) fn ready(ends: Vec<u32>) -> Shared {
        let shared = Shared::default();
        shared.0.lock().unwrap().ends = Some(ends.into());
        shared
    }

    pub(crate) fn get(&self) -> Option<Arc<[u32]>> {
        self.0.lock().unwrap().ends.clone()
    }

    pub(crate) fn failed(&self) -> bool {
        self.0.lock().unwrap().failed
    }

    pub(crate) fn duration_ms(&self) -> Option<u32> {
        self.0.lock().unwrap().duration_ms
    }

    fn set(&self, result: Result<(Vec<u32>, u32), String>) {
        let mut state = self.0.lock().unwrap();
        match result {
            Ok((ends, last)) => {
                state.ends = Some(ends.into());
                state.duration_ms = Some(last);
            }
            Err(e) => {
                crate::log_warn!(
                    "replay",
                    "could not index the replay, seeks will not skip chunks: {e}"
                );
                state.failed = true;
            }
        }
    }
}

pub(crate) fn build(opened: &Opened) -> Shared {
    let shared = Shared::default();
    let source = match opened.frames() {
        Ok(s) => s,
        Err(e) => {
            shared.set(Err(e.to_string()));
            return shared;
        }
    };
    let out = shared.clone();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let spawned = std::thread::Builder::new()
            .name("replay index".into())
            .spawn(move || {
                let mut source = source;
                let mut indexer = Indexer::new();
                let mut frame = Vec::new();
                let result = loop {
                    match source.next(&mut frame) {
                        Ok(Some(t)) => indexer.feed(t, &frame),
                        Ok(None) => break Ok(()),
                        Err(e) => break Err(e.to_string()),
                    }
                    if Arc::strong_count(&out.0) == 1 {
                        return;
                    }
                };
                let last = indexer.last_ms();
                out.set(result.map(|()| (indexer.finish(), last)));
            });
        if let Err(e) = spawned {
            shared.set(Err(e.to_string()));
        }
    }
    #[cfg(target_arch = "wasm32")]
    crate::platform::executor::spawn_detached(async move {
        let mut source = source;
        let mut indexer = Indexer::new();
        let mut frame = Vec::new();
        const SLICE: std::time::Duration = std::time::Duration::from_millis(6);
        let mut slice = crate::platform::time::Instant::now();
        let result = loop {
            match source.next(&mut frame) {
                Ok(Some(t)) => indexer.feed(t, &frame),
                Ok(None) => break Ok(()),
                Err(e) => break Err(e.to_string()),
            }
            if slice.elapsed() >= SLICE {
                if Arc::strong_count(&out.0) == 1 {
                    return;
                }
                crate::platform::time::yield_to_browser().await;
                slice = crate::platform::time::Instant::now();
            }
        };
        let last = indexer.last_ms();
        out.set(result.map(|()| (indexer.finish(), last)));
    });
    shared
}
