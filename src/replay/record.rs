use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use azalea_protocol::packets::ConnectionProtocol;

use super::classes::{Class, Phase, classes};
use super::format::{self, BLOCK_BYTES, BLOCK_MS, Kind, Meta};
use super::index::Indexer;

static RECORDING: AtomicBool = AtomicBool::new(false);
static RECORDER: Mutex<Option<Recorder>> = Mutex::new(None);
static TARGET: Mutex<Option<Option<String>>> = Mutex::new(None);
static LAST: Mutex<Option<String>> = Mutex::new(None);
#[cfg(not(target_arch = "wasm32"))]
static WRITER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn install_hook() {
    let hooked = azalea_protocol::packet_trace::set_frame_hook(Box::new(on_frame));
    if hooked.is_err() {
        crate::log_warn!(
            "replay",
            "the frame hook was taken; the replay recorder will record nothing"
        );
    }
}

pub(crate) fn note_target(address: Option<&str>) {
    *lock(&TARGET) = Some(address.map(str::to_owned));
}

pub(crate) fn last_result() -> Option<String> {
    lock(&LAST).clone()
}

pub(crate) fn current_name() -> Option<String> {
    if !RECORDING.load(Ordering::Relaxed) {
        return None;
    }
    lock(&RECORDER).as_ref().map(|r| r.name.clone())
}

pub(crate) fn recording() -> bool {
    RECORDING.load(Ordering::Relaxed)
}

fn on_frame(phase: ConnectionProtocol, frame: &[u8]) {
    if !RECORDING.load(Ordering::Relaxed) {
        if phase == ConnectionProtocol::Login
            && classes().frame(Phase::Login, frame).0 == Class::LoginFinished
            && armed()
        {
            begin();
        } else {
            return;
        }
    }
    let mut slot = lock(&RECORDER);
    if let Some(rec) = slot.as_mut() {
        rec.push_server(frame);
    }
}

fn armed() -> bool {
    !super::active() && crate::modules::replay_recorder::enabled()
}

fn kind() -> Kind {
    match crate::modules::replay_recorder::format() {
        crate::modules::replay_recorder::ReplayFormat::ReplayMod => Kind::Mcpr,
        crate::modules::replay_recorder::ReplayFormat::Torch => Kind::Torch,
    }
}

fn begin() {
    let target = lock(&TARGET).clone().flatten();
    let server = target.clone().unwrap_or_else(|| "singleplayer".to_owned());
    let kind = kind();
    let name = unique(file_name(&server, kind), kind);
    let meta = Meta::new(server, target.is_none());
    match Recorder::new(kind, name.clone(), meta) {
        Ok(rec) => {
            crate::log_info!("replay", "recording to {name}");
            *lock(&RECORDER) = Some(rec);
            RECORDING.store(true, Ordering::Relaxed);
        }
        Err(e) => {
            crate::log_error!("replay", "could not start a recording: {e}");
            *lock(&LAST) = Some(crate::lang::trf!("replay.record_failed", e));
        }
    }
}

fn file_name(server: &str, kind: Kind) -> String {
    let secs = crate::platform::time::unix_time().as_secs() as i64;
    let (year, month, day) = crate::util::calendar::civil_from_days(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    let server: String = server
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    format!(
        "{server}_{year:04}-{month:02}-{day:02}_{:02}.{:02}.{:02}.{}",
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60,
        kind.extension()
    )
}

fn unique(name: String, kind: Kind) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = super::store::dir();
        let taken = |n: &str| dir.join(n).exists() || dir.join(format!("{n}.part")).exists();
        if !taken(&name) {
            return name;
        }
        let stem = name
            .strip_suffix(&format!(".{}", kind.extension()))
            .unwrap_or(&name)
            .to_owned();
        (2..)
            .map(|i| format!("{stem}_{i}.{}", kind.extension()))
            .find(|n| !taken(n))
            .unwrap_or(name)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = kind;
        name
    }
}

pub(super) fn push_synthetic(frame: &[u8]) {
    if !RECORDING.load(Ordering::Relaxed) {
        return;
    }
    if let Some(rec) = lock(&RECORDER).as_mut() {
        rec.push(frame);
    }
}

pub(super) fn take_spawn() -> Option<i32> {
    if !RECORDING.load(Ordering::Relaxed) {
        return None;
    }
    let mut slot = lock(&RECORDER);
    let rec = slot.as_mut()?;
    if std::mem::take(&mut rec.need_spawn) && rec.self_now >= 0 {
        Some(rec.self_now)
    } else {
        None
    }
}

pub(crate) fn tick() {
    if !RECORDING.load(Ordering::Relaxed) {
        return;
    }
    if !crate::modules::replay_recorder::enabled() {
        stop();
        return;
    }
    if let Some(rec) = lock(&RECORDER).as_mut()
        && !rec.block.is_empty()
        && rec.now_ms().saturating_sub(rec.block_start) >= BLOCK_MS
    {
        rec.close_block();
    }
}

pub(crate) fn shutdown() {
    stop();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(handle) = lock(&WRITER).take() {
        let _ = handle.join();
    }
}

pub(crate) fn stop() {
    if !RECORDING.swap(false, Ordering::Relaxed) {
        return;
    }
    let Some(rec) = lock(&RECORDER).take() else {
        return;
    };
    rec.finish();
}

struct Recorder {
    kind: Kind,
    name: String,
    start: crate::platform::time::Instant,
    block: Vec<u8>,
    block_start: u32,
    prev_ms: u32,
    last_ms: u32,
    phase: Phase,
    indexer: Indexer,
    meta: Meta,
    need_spawn: bool,
    self_now: i32,
    sink: Sink,
}

enum Sink {
    #[cfg(not(target_arch = "wasm32"))]
    Thread(std::sync::mpsc::Sender<Msg>),
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Inline(Box<dyn format::Encoder>),
}

#[cfg(not(target_arch = "wasm32"))]
enum Msg {
    Block(Vec<u8>, u32, u32),
    Finish(Meta, Vec<u32>),
}

impl Recorder {
    fn new(kind: Kind, name: String, meta: Meta) -> Result<Recorder, String> {
        #[cfg(not(target_arch = "wasm32"))]
        let sink = {
            let path = super::store::dir().join(&name);
            std::fs::create_dir_all(super::store::dir()).map_err(|e| e.to_string())?;
            let encoder = format::encoder(kind, Some(&path))?;
            let (tx, rx) = std::sync::mpsc::channel();
            let shown = name.clone();
            let handle = std::thread::Builder::new()
                .name("replay writer".into())
                .spawn(move || writer(encoder, rx, shown))
                .map_err(|e| e.to_string())?;
            *lock(&WRITER) = Some(handle);
            Sink::Thread(tx)
        };
        #[cfg(target_arch = "wasm32")]
        let sink = Sink::Inline(format::encoder(kind, None)?);
        Ok(Recorder {
            kind,
            name,
            start: crate::platform::time::Instant::now(),
            block: Vec::with_capacity(BLOCK_BYTES + 64 * 1024),
            block_start: 0,
            prev_ms: 0,
            last_ms: 0,
            phase: Phase::Login,
            indexer: Indexer::new(),
            meta,
            need_spawn: false,
            self_now: -1,
            sink,
        })
    }

    fn now_ms(&self) -> u32 {
        self.start.elapsed().as_millis().min(u32::MAX as u128) as u32
    }

    fn push_server(&mut self, frame: &[u8]) {
        let (class, body) = classes().frame(self.phase, frame);
        match class {
            Class::Login => {
                if let Some(id) = frame.get(body..body + 4) {
                    let id = i32::from_be_bytes(id.try_into().unwrap());
                    if self.meta.self_id < 0 {
                        self.meta.self_id = id;
                    }
                    self.self_now = id;
                }
                self.need_spawn = true;
            }
            Class::Respawn => self.need_spawn = true,
            _ => {}
        }
        self.phase = self.phase.after(class);
        self.push(frame);
    }

    fn push(&mut self, frame: &[u8]) {
        let t = self.now_ms().max(self.last_ms);
        if self.block.is_empty() {
            self.block_start = t;
            self.prev_ms = t;
        }
        self.kind
            .append(&mut self.block, &mut self.prev_ms, t, frame);
        self.indexer.feed(t, frame);
        self.last_ms = t;
        if self.block.len() >= BLOCK_BYTES || t.saturating_sub(self.block_start) >= BLOCK_MS {
            self.close_block();
        }
    }

    fn close_block(&mut self) {
        if self.block.is_empty() {
            return;
        }
        let (start, end) = (self.block_start, self.last_ms);
        match &mut self.sink {
            #[cfg(not(target_arch = "wasm32"))]
            Sink::Thread(tx) => {
                let full =
                    std::mem::replace(&mut self.block, Vec::with_capacity(BLOCK_BYTES + 64 * 1024));
                let _ = tx.send(Msg::Block(full, start, end));
            }
            Sink::Inline(encoder) => {
                if let Err(e) = encoder.block(&self.block, start, end) {
                    crate::log_error!("replay", "writing the recording failed: {e}");
                }
                self.block.clear();
            }
        }
    }

    fn finish(mut self) {
        self.close_block();
        self.meta.duration_ms = self.last_ms;
        let ends = std::mem::replace(&mut self.indexer, Indexer::new()).finish();
        match self.sink {
            #[cfg(not(target_arch = "wasm32"))]
            Sink::Thread(tx) => {
                let _ = tx.send(Msg::Finish(self.meta, ends));
            }
            Sink::Inline(encoder) => match encoder.finish(&self.meta, &ends) {
                Ok(done) => {
                    let bytes = done.bytes.unwrap_or_default();
                    super::store::keep(&self.name, bytes);
                    saved(&self.name, done.size);
                }
                Err(e) => failed(&e),
            },
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn writer(mut encoder: Box<dyn format::Encoder>, rx: std::sync::mpsc::Receiver<Msg>, name: String) {
    let mut broken = None;
    while let Ok(msg) = rx.recv() {
        match msg {
            Msg::Block(raw, start, end) => {
                if broken.is_none()
                    && let Err(e) = encoder.block(&raw, start, end)
                {
                    crate::log_error!("replay", "writing the recording failed: {e}");
                    broken = Some(e);
                }
            }
            Msg::Finish(meta, ends) => {
                if let Some(e) = broken {
                    failed(&e);
                    return;
                }
                match encoder.finish(&meta, &ends) {
                    Ok(done) => saved(&name, done.size),
                    Err(e) => failed(&e),
                }
                return;
            }
        }
    }
}

fn saved(name: &str, size: u64) {
    let mb = format!("{:.1}", size as f64 / (1024.0 * 1024.0));
    crate::log_info!("replay", "saved {name}, {mb} MB");
    *lock(&LAST) = Some(crate::lang::trf!("replay.saved", name, mb));
}

fn failed(e: &str) {
    crate::log_error!("replay", "saving the recording failed: {e}");
    *lock(&LAST) = Some(crate::lang::trf!("replay.record_failed", e));
}
