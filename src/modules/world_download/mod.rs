mod entities;
mod litematic;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

use azalea_core::position::ChunkPos;

use super::registry::{Id, world_download as setting};
use super::{Edge, Phase, store};
use crate::lang::{tr, trf};
use crate::renderer::world_draw::{self, Node};
use crate::session::SharedMutex;
use crate::text::{GOLD, GREEN, RED};
use entities::Entity;
use litematic::{Column, Job};

static EDGE: Edge = Edge::new(Id::WorldDownload);

const OWNER: &str = "world_download";

const MISSING_ARGB: u32 = 0x50_FF_8C_00;

const COPIES_PER_TICK: usize = 32;

const EXTRAS_EVERY: u32 = 20;

#[cfg(target_arch = "wasm32")]
const WEB_MAX_RADIUS: u32 = 32;

#[cfg(target_arch = "wasm32")]
const MIME: &str = "application/octet-stream";

static REQUEST: AtomicBool = AtomicBool::new(false);
static CONNECTION: AtomicU32 = AtomicU32::new(0);
static RECORDING: AtomicU32 = AtomicU32::new(0);
static LEVEL: Mutex<String> = Mutex::new(String::new());
static STATE: Mutex<Option<Recording>> = Mutex::new(None);
static SAVES: Mutex<Saves> = Mutex::new(Saves {
    writing: false,
    waiting: VecDeque::new(),
});
static DONE: Mutex<Vec<Report>> = Mutex::new(Vec::new());
static DONE_ANY: AtomicBool = AtomicBool::new(false);

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PICKED: std::cell::RefCell<Option<(u32, crate::platform::download::Picked)>> =
        const { std::cell::RefCell::new(None) };
    static PICKING: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Report {
    connection: u32,
    text: String,
    rgb: u32,
}

struct Saves {
    writing: bool,
    waiting: VecDeque<Save>,
}

struct Save {
    job: Job,
    chunks: usize,
    connection: u32,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    fresh: bool,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    recording: u32,
}

struct Recording {
    id: u32,
    level: String,
    centre: (i32, i32),
    radius: u32,
    min_y: i32,
    circle: Vec<(i32, i32)>,
    columns: HashMap<(i32, i32), Kept>,
    entities: HashMap<u128, Entity>,
    ticks: u32,
    paused: bool,
    drawn: Option<usize>,
}

struct Kept {
    version: u64,
    column: Column,
}

impl Recording {
    fn wants(&self, (x, z): (i32, i32)) -> bool {
        crate::util::chunk_tracking::is_in_view_distance(
            self.centre.0,
            self.centre.1,
            self.radius,
            x,
            z,
        )
    }

    fn complete(&self) -> bool {
        self.columns.len() >= self.circle.len()
    }
}

pub fn request() {
    REQUEST.store(true, Relaxed);
}

pub fn spawned(level: &str) {
    let mut last = lock(&LEVEL);
    if *last != level {
        *last = level.to_owned();
    }
}

pub fn logged_in() {
    connection_ended();
}

pub fn disconnected() {
    connection_ended();
}

fn connection_ended() {
    if let Some(rec) = take_recording() {
        world_draw::clear(OWNER);
        store().set_enabled(Id::WorldDownload, false);
        crate::log_debug!("world_download", "{}", tr!("world_download.disconnected"));
        save(None, &rec, false);
    }
    CONNECTION.fetch_add(1, Relaxed);
}

fn take_recording() -> Option<Recording> {
    #[cfg(not(target_arch = "wasm32"))]
    for _ in 0..40 {
        if let Ok(mut slot) = STATE.try_lock() {
            return slot.take();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    STATE.try_lock().ok().and_then(|mut slot| slot.take())
}

pub fn tick(bot: &azalea::Client, shared: &SharedMutex) {
    if DONE_ANY.swap(false, Relaxed) {
        print_done(shared);
    }
    let phase = EDGE.poll(store());
    let asked = REQUEST.swap(false, Relaxed);
    let level = lock(&LEVEL).clone();
    match phase {
        Phase::Off => {
            if asked {
                once(bot, shared);
            }
            return;
        }
        Phase::Stopped => {
            world_draw::clear(OWNER);
            let rec = lock(&STATE).take();
            match rec {
                Some(rec) => stop(bot, shared, rec, &level),
                None if asked => once(bot, shared),
                None => {}
            }
            return;
        }
        Phase::Started => {
            if let Some(old) = lock(&STATE).take() {
                stop(bot, shared, old, &level);
            }
            let rec = begin(bot, shared);
            announce(shared, &rec);
            #[cfg(target_arch = "wasm32")]
            ask_for_file(rec.id);
            *lock(&STATE) = Some(rec);
        }
        Phase::Running => {}
    }

    let mut slot = lock(&STATE);
    let Some(rec) = slot.as_mut() else { return };
    if rec.level != level {
        if !rec.paused {
            rec.paused = true;
            rec.drawn = None;
            world_draw::clear(OWNER);
            super::chat_math::say(shared, GOLD, trf!("world_download.paused", rec.level));
        }
        if asked {
            save(Some(shared), rec, true);
        }
        return;
    }
    if rec.paused {
        rec.paused = false;
        super::chat_math::say(shared, GOLD, tr!("world_download.resumed"));
    }

    capture(bot, rec, Some(COPIES_PER_TICK));
    rec.ticks = rec.ticks.wrapping_add(1);
    #[cfg(target_arch = "wasm32")]
    let complete = rec.complete() && PICKING.with(|p| p.get()) != Some(rec.id);
    #[cfg(not(target_arch = "wasm32"))]
    let complete = rec.complete();
    if complete || asked || rec.ticks.is_multiple_of(EXTRAS_EVERY) {
        extras(bot, rec);
    }
    if complete {
        let rec = slot.take();
        drop(slot);
        world_draw::clear(OWNER);
        store().set_enabled(Id::WorldDownload, false);
        if let Some(rec) = rec {
            save(Some(shared), &rec, false);
        }
        return;
    }
    draw(rec);
    if asked {
        save(Some(shared), rec, true);
    }
}

fn stop(bot: &azalea::Client, shared: &SharedMutex, mut rec: Recording, level: &str) {
    if rec.level == level {
        capture(bot, &mut rec, None);
        extras(bot, &mut rec);
    }
    save(Some(shared), &rec, true);
}

fn begin(bot: &azalea::Client, shared: &SharedMutex) -> Recording {
    let s = store();
    let centre = shared.lock().unwrap().session.chunk_pos();
    let streamed = crate::client::worldsync::streamed_radius(bot);
    let radius = match (s.flag(setting::LOADED), streamed) {
        (true, Some(r)) => r,
        _ => s.num(setting::RADIUS).round().max(1.0) as u32,
    };
    #[cfg(target_arch = "wasm32")]
    let radius = if radius > WEB_MAX_RADIUS {
        super::chat_math::say(shared, GOLD, trf!("world_download.web_cap", WEB_MAX_RADIUS));
        WEB_MAX_RADIUS
    } else {
        radius
    };
    let min_y = bot.world().map(|w| w.read().chunks.min_y()).unwrap_or(-64);
    let mut rec = Recording {
        id: RECORDING.fetch_add(1, Relaxed),
        level: lock(&LEVEL).clone(),
        centre,
        radius,
        min_y,
        circle: Vec::new(),
        columns: HashMap::new(),
        entities: HashMap::new(),
        ticks: 0,
        paused: false,
        drawn: None,
    };
    let r = radius as i32;
    rec.circle = (centre.0 - r..=centre.0 + r)
        .flat_map(|x| (centre.1 - r..=centre.1 + r).map(move |z| (x, z)))
        .filter(|&at| rec.wants(at))
        .collect();
    rec
}

fn announce(shared: &SharedMutex, rec: &Recording) {
    let text = trf!(
        "world_download.recording",
        rec.circle.len(),
        rec.centre.0,
        rec.centre.1
    );
    super::chat_math::say(shared, GOLD, text);
}

fn once(bot: &azalea::Client, shared: &SharedMutex) {
    let mut rec = begin(bot, shared);
    capture(bot, &mut rec, None);
    extras(bot, &mut rec);
    save(Some(shared), &rec, true);
}

fn capture(bot: &azalea::Client, rec: &mut Recording, budget: Option<usize>) {
    let Ok(world) = bot.world() else { return };
    let w = world.read();
    let mut left = budget.unwrap_or(usize::MAX);
    for new in [true, false] {
        for i in 0..rec.circle.len() {
            if left == 0 {
                return;
            }
            let at = rec.circle[i];
            let old = rec.columns.get(&at);
            if old.is_some() == new {
                continue;
            }
            let Some(chunk) = w.chunks.get(&ChunkPos::new(at.0, at.1)) else {
                continue;
            };
            let chunk = chunk.read();
            let version = chunk.version();
            if old.is_some_and(|k| k.version == version) {
                continue;
            }
            let sections = chunk.sections.iter().map(|s| s.states.clone()).collect();
            let block_entities = old
                .map(|k| k.column.block_entities.clone())
                .unwrap_or_default();
            rec.columns.insert(
                at,
                Kept {
                    version,
                    column: Column {
                        sections,
                        block_entities,
                    },
                },
            );
            left -= 1;
        }
    }
}

fn extras(bot: &azalea::Client, rec: &mut Recording) {
    let raws = entities::snapshot(bot);
    let Ok(world) = bot.world() else { return };
    let loaded: HashSet<(i32, i32)> = {
        let w = world.read();
        rec.columns
            .keys()
            .copied()
            .filter(|&(x, z)| w.chunks.get(&ChunkPos::new(x, z)).is_some())
            .collect()
    };
    let mut tiles = crate::blockentities::feed::raw_by_column(|c| loaded.contains(&c));
    for at in &loaded {
        if let Some(kept) = rec.columns.get_mut(at) {
            kept.column.block_entities = tiles.remove(at).unwrap_or_default();
        }
    }
    let w = world.read();
    for raw in raws {
        if rec.wants(raw.column) {
            let entity = raw.finish(Some(&w.registries));
            rec.entities.insert(entity.key, entity);
        }
    }
}

fn draw(rec: &mut Recording) {
    if rec.drawn == Some(rec.columns.len()) {
        return;
    }
    rec.drawn = Some(rec.columns.len());
    let y = f64::from(rec.min_y);
    let nodes = rec
        .circle
        .iter()
        .filter(|at| !rec.columns.contains_key(at))
        .map(|&(cx, cz)| {
            let (x0, z0) = (f64::from(cx * 16), f64::from(cz * 16));
            Node::boxed(
                [x0, y, z0],
                [x0 + 16.0, y + 0.05, z0 + 16.0],
                MISSING_ARGB,
                true,
            )
        })
        .collect();
    world_draw::set(OWNER, nodes);
}

fn save(shared: Option<&SharedMutex>, rec: &Recording, fresh: bool) {
    let say = |rgb: u32, text: String| match shared {
        Some(shared) => super::chat_math::say(shared, rgb, text),
        None => crate::log_info!("world_download", "{text}"),
    };
    if rec.columns.is_empty() {
        return say(RED, tr!("world_download.nothing").to_string());
    }
    let chunks = rec.columns.len();
    let r = rec.radius as i32;
    let secs = crate::platform::screenshot::epoch_secs();
    let job = Job {
        name: crate::platform::screenshot::eu_timestamp(secs),
        min_y: rec.min_y,
        from: (rec.centre.0 - r, rec.centre.1 - r),
        to: (rec.centre.0 + r, rec.centre.1 + r),
        columns: rec
            .columns
            .iter()
            .map(|(at, k)| (*at, k.column.clone()))
            .collect(),
        entities: rec.entities.values().cloned().collect(),
        level: rec.level.clone(),
        now_ms: secs * 1000,
    };
    let save = Save {
        job,
        chunks,
        connection: CONNECTION.load(Relaxed),
        fresh,
        recording: rec.id,
    };
    let now = {
        let mut saves = lock(&SAVES);
        if saves.writing {
            saves.waiting.push_back(save);
            None
        } else {
            saves.writing = true;
            Some(save)
        }
    };
    match now {
        Some(save) => {
            say(GOLD, trf!("world_download.saving", chunks));
            start(save);
        }
        None => say(GOLD, tr!("world_download.queued").to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn start(save: Save) {
    let Save {
        mut job,
        chunks,
        connection,
        ..
    } = save;
    let dir = crate::platform::screenshot::dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return finished(
            connection,
            chunks,
            "",
            Err(format!("{}: {e}", dir.display())),
        );
    }
    let (file, path) = crate::platform::screenshot::free_name(&dir, &job.name, "litematic");
    job.name = file.trim_end_matches(".litematic").to_string();
    let worker = move || {
        let written = bevy::tasks::block_on(litematic::encode(job)).and_then(|bytes| {
            std::fs::write(&path, &bytes)
                .map(|()| bytes.len())
                .map_err(|e| format!("{}: {e}", path.display()))
        });
        finished(connection, chunks, &file, written);
    };
    if let Err(e) = std::thread::Builder::new()
        .name("world-download".into())
        .spawn(worker)
    {
        finished(connection, chunks, "", Err(e.to_string()));
    }
}

#[cfg(target_arch = "wasm32")]
fn start(save: Save) {
    let Save {
        job,
        chunks,
        connection,
        fresh,
        recording,
    } = save;
    let suggested = format!("{}.litematic", job.name);
    wasm_bindgen_futures::spawn_local(async move {
        use crate::platform::download::{self, Pick};
        let kept = PICKED.with(|p| {
            p.borrow()
                .as_ref()
                .filter(|(of, _)| *of == recording)
                .map(|(_, h)| h.clone())
        });
        let handle = match kept {
            Some(h) => Some(h),
            None if fresh => {
                match download::pick(&suggested, "Litematica schematic", MIME, ".litematic").await {
                    Ok(Pick::Chosen(h)) => Some(h),
                    Ok(Pick::Cancelled) => {
                        return finished(
                            connection,
                            chunks,
                            "",
                            Err(tr!("world_download.not_saved").to_string()),
                        );
                    }
                    Ok(Pick::Unsupported) => None,
                    Err(e) => {
                        crate::log_warn!("world_download", "save picker: {e}");
                        None
                    }
                }
            }
            None => None,
        };
        let mut file = suggested.clone();
        let written = match litematic::encode(job).await {
            Ok(bytes) => {
                let mut to_handle = Err(String::new());
                if let Some(h) = &handle {
                    to_handle = download::write_picked(h, &bytes).await;
                    match &to_handle {
                        Ok(()) => file = h.name().unwrap_or(file),
                        Err(e) => {
                            crate::log_warn!("world_download", "writing the chosen file: {e}")
                        }
                    }
                }
                to_handle
                    .or_else(|_| download::save(&suggested, &bytes, MIME))
                    .map(|()| bytes.len())
            }
            Err(e) => Err(e),
        };
        finished(connection, chunks, &file, written);
    });
}

#[cfg(target_arch = "wasm32")]
fn ask_for_file(id: u32) {
    let stamp =
        crate::platform::screenshot::eu_timestamp(crate::platform::screenshot::epoch_secs());
    let file = format!("{stamp}.litematic");
    let connection = CONNECTION.load(Relaxed);
    PICKING.with(|p| p.set(Some(id)));
    wasm_bindgen_futures::spawn_local(async move {
        use crate::platform::download::{self, Pick};
        let picked = download::pick(&file, "Litematica schematic", MIME, ".litematic").await;
        PICKING.with(|p| {
            if p.get() == Some(id) {
                p.set(None);
            }
        });
        match picked {
            Ok(Pick::Chosen(h)) => PICKED.with(|p| *p.borrow_mut() = Some((id, h))),
            Ok(Pick::Cancelled) => {
                let mut slot = lock(&STATE);
                if slot.as_ref().is_some_and(|r| r.id == id) {
                    *slot = None;
                    drop(slot);
                    world_draw::clear(OWNER);
                    store().set_enabled(Id::WorldDownload, false);
                    report(connection, tr!("world_download.cancelled").to_string(), RED);
                }
            }
            Ok(Pick::Unsupported) => {}
            Err(e) => crate::log_warn!("world_download", "save picker: {e}"),
        }
    });
}

fn finished(connection: u32, chunks: usize, file: &str, written: Result<usize, String>) {
    match written {
        Ok(bytes) => {
            let mb = format!("{:.1}", bytes as f64 / 1_000_000.0);
            report(
                connection,
                trf!("world_download.saved", chunks, mb, file),
                GREEN,
            );
        }
        Err(e) => report(connection, trf!("world_download.failed", e), RED),
    }
    let next = {
        let mut saves = lock(&SAVES);
        let next = saves.waiting.pop_front();
        saves.writing = next.is_some();
        next
    };
    if let Some(next) = next {
        report(
            next.connection,
            trf!("world_download.saving", next.chunks),
            GOLD,
        );
        start(next);
    }
}

fn report(connection: u32, text: String, rgb: u32) {
    crate::log_info!("world_download", "{text}");
    lock(&DONE).push(Report {
        connection,
        text,
        rgb,
    });
    DONE_ANY.store(true, Relaxed);
}

fn print_done(shared: &SharedMutex) {
    let now = CONNECTION.load(Relaxed);
    let done = std::mem::take(&mut *lock(&DONE));
    for r in done {
        if r.connection == now {
            super::chat_math::say(shared, r.rgb, r.text);
        }
    }
}
