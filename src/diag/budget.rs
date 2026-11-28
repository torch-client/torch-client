#![cfg_attr(not(feature = "budget"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use super::runtime::{current_cpu, thread_cpu_us};
use crate::platform::time::{Instant, epoch};

fn now_us() -> u64 {
    Instant::now().duration_since(epoch()).as_micros() as u64
}

static OURS: AtomicU64 = AtomicU64::new(0);
static OURS_CPU: AtomicU64 = AtomicU64::new(0);

counted! {
    pub enum Slot / SLOT_COUNT {
        Light,
        Mesh,
        Gui,
        Occlusion,
        Poll,
        Hand,
        Post,
        Entities,
        Particles,
        Input,
        Hud,
    }
}

static SLOTS: [AtomicU64; SLOT_COUNT] = [const { AtomicU64::new(0) }; SLOT_COUNT];

counted! {
    pub enum Sched / SCHED_COUNT {
        First,
        Pre,
        Fixed,
        Update,
        PostUpdate,
        Last,
    }
}

static SCHED: [AtomicU64; SCHED_COUNT] = [const { AtomicU64::new(0) }; SCHED_COUNT];
static SCHED_FRAME: [AtomicU64; SCHED_COUNT] = [const { AtomicU64::new(0) }; SCHED_COUNT];
static SCHED_AT: AtomicU64 = AtomicU64::new(0);

static VISIBLE_COLUMNS: AtomicU64 = AtomicU64::new(0);
static VISIBLE_VERTS: AtomicU64 = AtomicU64::new(0);
static DRAWN_ENTITIES: AtomicU64 = AtomicU64::new(0);
static TERRAIN_DRAWN: AtomicU64 = AtomicU64::new(0);
static TERRAIN_DRAWS: AtomicU64 = AtomicU64::new(0);

static VIEWS: AtomicU64 = AtomicU64::new(0);
static ITEMS: AtomicU64 = AtomicU64::new(0);
static BOT: AtomicU64 = AtomicU64::new(0);
static BOT_CPU: AtomicU64 = AtomicU64::new(0);
static BOT_UPDATES: AtomicU64 = AtomicU64::new(0);

counted! {
    pub enum Phase / PHASE_COUNT {
        Upload,
        Views,
        Acquire,
        Prepare,
        Graph,
        Submit,
        Present,
        End,
    }
}

static PHASES: [AtomicU64; PHASE_COUNT] = [const { AtomicU64::new(0) }; PHASE_COUNT];
static RENDER_CPU: AtomicU64 = AtomicU64::new(0);
static FRAMES: AtomicU64 = AtomicU64::new(0);
static RENDERED: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);

static CAP: AtomicU64 = AtomicU64::new(0);
static WAIT: AtomicU64 = AtomicU64::new(0);
static EXT: AtomicU64 = AtomicU64::new(0);
static SYNC: AtomicU64 = AtomicU64::new(0);
static IDLE: AtomicU64 = AtomicU64::new(0);
static FRAME_MAX: AtomicU64 = AtomicU64::new(0);

static OURS_AT: AtomicU64 = AtomicU64::new(0);
static OURS_CPU_AT: AtomicU64 = AtomicU64::new(0);
static CAP_AT: AtomicU64 = AtomicU64::new(0);
static CAP_FRAME: AtomicU64 = AtomicU64::new(0);
static OURS_FRAME: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_arch = "wasm32"))]
static FIRST_AT: AtomicU64 = AtomicU64::new(0);
static MAIN_DONE_AT: AtomicU64 = AtomicU64::new(0);
static RENDER_DONE_AT: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_arch = "wasm32"))]
static LAST_WAIT: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_arch = "wasm32"))]
static EXT_AT: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_arch = "wasm32"))]
static LAST_EXT: AtomicU64 = AtomicU64::new(0);
static BOT_AT: AtomicU64 = AtomicU64::new(0);
static BOT_CPU_AT: AtomicU64 = AtomicU64::new(0);
static RENDER_AT: AtomicU64 = AtomicU64::new(0);
static RENDER_BEGIN_AT: AtomicU64 = AtomicU64::new(0);
static RENDER_CPU_AT: AtomicU64 = AtomicU64::new(0);
static POST_AT: AtomicU64 = AtomicU64::new(0);
static WINDOW_AT: AtomicU64 = AtomicU64::new(0);

static FRAME_PERIOD: AtomicU64 = AtomicU64::new(0);
static PREV_FRAME_P50: AtomicU64 = AtomicU64::new(0);
static SAMPLED: AtomicBool = AtomicBool::new(false);
#[cfg(not(target_arch = "wasm32"))]
static HITCH_SINCE: AtomicU64 = AtomicU64::new(0);
#[cfg(not(target_arch = "wasm32"))]
static HITCH_LOGGED: AtomicU32 = AtomicU32::new(0);

const WINDOW: Duration = Duration::from_millis(500);

fn window() -> Duration {
    static CHOSEN: std::sync::OnceLock<Duration> = std::sync::OnceLock::new();
    *CHOSEN.get_or_init(|| {
        std::env::var("MC_BUDGET_SECS")
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .filter(|secs| *secs > 0)
            .map_or(WINDOW, Duration::from_secs)
    })
}

#[cfg(not(target_arch = "wasm32"))]
const HITCH_FACTOR: f64 = 2.0;

#[cfg(not(target_arch = "wasm32"))]
const HITCHES_PER_SECOND: u32 = 4;

const SAMPLE_CAP: usize = 256;

struct Samples {
    len: AtomicUsize,
    values: [AtomicU32; SAMPLE_CAP],
}

impl Samples {
    const fn new() -> Self {
        Self {
            len: AtomicUsize::new(0),
            values: [const { AtomicU32::new(0) }; SAMPLE_CAP],
        }
    }

    fn push(&self, us: u64) {
        let at = self.len.fetch_add(1, Relaxed);
        if let Some(slot) = self.values.get(at) {
            slot.store(us.min(u64::from(u32::MAX)) as u32, Relaxed);
        }
    }

    fn take(&self) -> Vec<u32> {
        let len = self.len.swap(0, Relaxed).min(SAMPLE_CAP);
        self.values[..len].iter().map(|v| v.load(Relaxed)).collect()
    }
}

static FRAME_TIMES: Samples = Samples::new();
static OURS_TIMES: Samples = Samples::new();
static RENDER_TIMES: Samples = Samples::new();

const CORE_SLOTS: usize = 16;

static CORES_MAIN: [AtomicU32; CORE_SLOTS] = [const { AtomicU32::new(0) }; CORE_SLOTS];
static CORES_RENDER: [AtomicU32; CORE_SLOTS] = [const { AtomicU32::new(0) }; CORE_SLOTS];

fn note_core(counts: &[AtomicU32; CORE_SLOTS]) {
    if let Some(cpu) = current_cpu() {
        counts[cpu.min(CORE_SLOTS - 1)].fetch_add(1, Relaxed);
    }
}

fn take_cores(counts: &[AtomicU32; CORE_SLOTS]) -> [u32; CORE_SLOTS] {
    std::array::from_fn(|i| counts[i].swap(0, Relaxed))
}

pub fn set_frame_period(us: u64) {
    FRAME_PERIOD.store(us, Relaxed);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn frame_first() {
    let now = now_us();
    let previous = FIRST_AT.swap(now, Relaxed);
    let main_done = MAIN_DONE_AT.swap(0, Relaxed);
    let wait = LAST_WAIT.swap(0, Relaxed);
    let ext = LAST_EXT.swap(0, Relaxed);
    let sync = if main_done != 0 {
        let sync = now
            .saturating_sub(main_done)
            .saturating_sub(wait)
            .saturating_sub(ext);
        SYNC.fetch_add(sync, Relaxed);
        sync
    } else {
        0
    };
    let sampled = SAMPLED.swap(false, Relaxed);
    if previous != 0 {
        let interval = now.saturating_sub(previous);
        FRAME_MAX.fetch_max(interval, Relaxed);
        FRAME_TIMES.push(interval);
        check_hitch(now, interval, wait, ext, sync, sampled);
    }
    CAP_AT.store(now, Relaxed);
}

#[cfg(not(target_arch = "wasm32"))]
fn check_hitch(now: u64, interval: u64, wait: u64, ext: u64, sync: u64, sampled: bool) {
    let period = FRAME_PERIOD.load(Relaxed);
    let base = if period != 0 {
        period
    } else {
        PREV_FRAME_P50.load(Relaxed)
    };
    if base == 0 || interval as f64 <= HITCH_FACTOR * base as f64 {
        return;
    }
    if now.saturating_sub(HITCH_SINCE.load(Relaxed)) >= 1_000_000 {
        HITCH_SINCE.store(now, Relaxed);
        HITCH_LOGGED.store(0, Relaxed);
    }
    if HITCH_LOGGED.fetch_add(1, Relaxed) >= HITCHES_PER_SECOND {
        return;
    }
    let piece = |sched: Sched| ms(SCHED_FRAME[sched as usize].load(Relaxed));
    crate::log_info!(
        "budget",
        "hitch {:.1}ms: us {:.1} (first {:.1} pre {:.1} fixed {:.1} update {:.1} postupd {:.1} \
         last {:.1}) wait {:.1} ext {:.1} sync {:.1} cap {:.1} | sampled {}",
        ms(interval),
        ms(OURS_FRAME.load(Relaxed)),
        piece(Sched::First),
        piece(Sched::Pre),
        piece(Sched::Fixed),
        piece(Sched::Update),
        piece(Sched::PostUpdate),
        piece(Sched::Last),
        ms(wait),
        ms(ext),
        ms(sync),
        ms(CAP_FRAME.load(Relaxed)),
        if sampled { "yes" } else { "no" },
    );
}

pub fn frame_start() {
    let now = now_us();
    CAP_FRAME.store(close_at(now, &CAP_AT, &CAP), Relaxed);
    OURS_AT.store(now, Relaxed);
    SCHED_AT.store(now, Relaxed);
    for piece in &SCHED_FRAME {
        piece.store(0, Relaxed);
    }
    cpu_open(&OURS_CPU_AT);
    note_core(&CORES_MAIN);
}

pub fn sched_mark(piece: Sched) {
    let now = now_us();
    let elapsed = close_at(now, &SCHED_AT, &SCHED[piece as usize]);
    SCHED_FRAME[piece as usize].store(elapsed, Relaxed);
    SCHED_AT.store(now, Relaxed);
}

pub fn frame_end(rendered: bool) {
    let now = now_us();
    let last = close_at(now, &SCHED_AT, &SCHED[Sched::Last as usize]);
    SCHED_FRAME[Sched::Last as usize].store(last, Relaxed);
    let ours = close_at(now, &OURS_AT, &OURS);
    OURS_FRAME.store(ours, Relaxed);
    OURS_TIMES.push(ours);
    cpu_close(&OURS_CPU_AT, &OURS_CPU);
    MAIN_DONE_AT.store(now, Relaxed);
    FRAMES.fetch_add(1, Relaxed);
    if rendered {
        RENDERED.fetch_add(1, Relaxed);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn render_handoff() {
    let main_done = MAIN_DONE_AT.load(Relaxed);
    let render_done = RENDER_DONE_AT.swap(0, Relaxed);
    if main_done == 0 || render_done == 0 {
        return;
    }
    let wait = render_done.saturating_sub(main_done);
    WAIT.fetch_add(wait, Relaxed);
    LAST_WAIT.store(wait, Relaxed);
    IDLE.fetch_add(main_done.saturating_sub(render_done), Relaxed);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn extract_start() {
    EXT_AT.store(now_us(), Relaxed);
}

#[cfg(not(target_arch = "wasm32"))]
pub fn extract_end() {
    LAST_EXT.store(close_at(now_us(), &EXT_AT, &EXT), Relaxed);
}

pub fn render_begin() {
    let now = now_us();
    RENDER_AT.store(now, Relaxed);
    RENDER_BEGIN_AT.store(now, Relaxed);
    cpu_open(&RENDER_CPU_AT);
    note_core(&CORES_RENDER);
}

pub fn render_mark(phase: Phase) {
    let now = now_us();
    close_at(now, &RENDER_AT, &PHASES[phase as usize]);
    RENDER_AT.store(now, Relaxed);
}

pub fn render_end() {
    let now = now_us();
    close_at(now, &RENDER_AT, &PHASES[Phase::End as usize]);
    cpu_close(&RENDER_CPU_AT, &RENDER_CPU);
    let began = RENDER_BEGIN_AT.swap(0, Relaxed);
    if began != 0 {
        RENDER_TIMES.push(now.saturating_sub(began));
    }
    RENDER_DONE_AT.store(now, Relaxed);
}

pub fn bot_start() {
    BOT_AT.store(now_us(), Relaxed);
    cpu_open(&BOT_CPU_AT);
}

pub fn bot_end() {
    close(&BOT_AT, &BOT);
    cpu_close(&BOT_CPU_AT, &BOT_CPU);
    BOT_UPDATES.fetch_add(1, Relaxed);
}

pub fn note_tick() {
    TICKS.fetch_add(1, Relaxed);
}

pub fn add(slot: Slot, elapsed: Duration) {
    SLOTS[slot as usize].fetch_add(elapsed.as_micros() as u64, Relaxed);
}

pub fn timed(slot: Slot) -> Timer {
    Timer {
        slot,
        started: Instant::now(),
    }
}

pub struct Timer {
    slot: Slot,
    started: Instant,
}

impl Drop for Timer {
    fn drop(&mut self) {
        add(self.slot, self.started.elapsed());
    }
}

pub fn post_start() {
    POST_AT.store(now_us(), Relaxed);
}

pub fn post_end() {
    close(&POST_AT, &SLOTS[Slot::Post as usize]);
}

pub fn note_visible_columns(n: usize) {
    VISIBLE_COLUMNS.store(n as u64, Relaxed);
}

pub fn note_visible_verts(n: usize) {
    VISIBLE_VERTS.store(n as u64, Relaxed);
}

pub fn note_drawn_entities(n: usize) {
    DRAWN_ENTITIES.store(n as u64, Relaxed);
}

pub fn note_terrain(drawn: usize, draws: usize) {
    TERRAIN_DRAWN.store(drawn as u64, Relaxed);
    TERRAIN_DRAWS.store(draws as u64, Relaxed);
}

pub fn note_render_work(views: usize, items: usize) {
    VIEWS.store(views as u64, Relaxed);
    ITEMS.store(items as u64, Relaxed);
}

fn close(open: &AtomicU64, total: &AtomicU64) {
    close_at(now_us(), open, total);
}

fn close_at(now: u64, open: &AtomicU64, total: &AtomicU64) -> u64 {
    let started = open.swap(0, Relaxed);
    if started == 0 {
        return 0;
    }
    let elapsed = now.saturating_sub(started);
    total.fetch_add(elapsed, Relaxed);
    elapsed
}

fn cpu_open(at: &AtomicU64) {
    if let Some(cpu) = thread_cpu_us() {
        at.store(cpu.max(1), Relaxed);
    }
}

fn cpu_close(at: &AtomicU64, total: &AtomicU64) {
    if let Some(cpu) = thread_cpu_us() {
        close_at(cpu, at, total);
    }
}

fn percentiles(mut values: Vec<u32>) -> (u64, u64) {
    if values.is_empty() {
        return (0, 0);
    }
    values.sort_unstable();
    let at = |percent: usize| u64::from(values[(values.len() - 1) * percent / 100]);
    (at(50), at(95))
}

#[derive(Clone, Default, PartialEq)]
pub struct Budget {
    pub frame_ms: f32,
    pub frame_p50_ms: f32,
    pub frame_p95_ms: f32,
    pub frame_max_ms: f32,
    pub ours_ms: f32,
    pub ours_p50_ms: f32,
    pub ours_p95_ms: f32,
    pub ours_cpu_ms: Option<f32>,
    pub sched: [f32; SCHED_COUNT],
    pub wait_ms: f32,
    pub ext_ms: f32,
    pub sync_ms: f32,
    pub cap_ms: f32,
    pub gfx_ms: f32,
    pub phases: [f32; PHASE_COUNT],
    pub idle_ms: f32,
    pub render_cpu_ms: Option<f32>,
    pub render_p50_ms: f32,
    pub render_p95_ms: f32,
    pub slots: [f32; SLOT_COUNT],
    pub rest_ms: f32,
    pub columns: u64,
    pub verts: u64,
    pub entities: u64,
    pub views: u64,
    pub items: u64,
    pub terrain_drawn: u64,
    pub terrain_draws: u64,
    pub bot_ms: f32,
    pub bot_rate: f32,
    pub bot_cpu_ms: Option<f32>,
    pub gpu_busy: Option<u32>,
    pub outside_ms: f32,
    pub tps: f32,
    pub cores_main: [u32; CORE_SLOTS],
    pub cores_render: [u32; CORE_SLOTS],
    pub clusters: Vec<Vec<usize>>,
    pub freq: Vec<(usize, u32, u32)>,
    pub majflt: Option<u64>,
    pub threads: Vec<(String, f32)>,
}

impl Budget {
    fn slot(&self, slot: Slot) -> f32 {
        self.slots[slot as usize]
    }

    fn phase(&self, phase: Phase) -> f32 {
        self.phases[phase as usize]
    }

    fn sched_piece(&self, sched: Sched) -> f32 {
        self.sched[sched as usize]
    }

    fn phase_fields(&self) -> String {
        format!(
            "upl {:.1} vw {:.1} acq {:.1} pre {:.1} graph {:.1} sub {:.1} pres {:.1} end {:.1}",
            self.phase(Phase::Upload),
            self.phase(Phase::Views),
            self.phase(Phase::Acquire),
            self.phase(Phase::Prepare),
            self.phase(Phase::Graph),
            self.phase(Phase::Submit),
            self.phase(Phase::Present),
            self.phase(Phase::End),
        )
    }

    fn gpu_suffix(&self) -> String {
        match self.gpu_busy {
            Some(busy) => format!(" gpu {busy}%"),
            None => String::new(),
        }
    }

    fn core_split(&self, counts: &[u32; CORE_SLOTS]) -> String {
        let total: u32 = counts.iter().sum();
        if total == 0 {
            return String::new();
        }
        if self.clusters.is_empty() {
            return counts
                .iter()
                .enumerate()
                .filter(|(_, n)| **n > 0)
                .map(|(core, n)| format!("{core}:{n}"))
                .collect::<Vec<_>>()
                .join(" ");
        }
        self.clusters
            .iter()
            .map(|cores| {
                let n: u32 = cores.iter().filter_map(|core| counts.get(*core)).sum();
                let first = cores.first().copied().unwrap_or(0);
                let last = cores.last().copied().unwrap_or(0);
                let label = if first == last {
                    format!("{first}")
                } else {
                    format!("{first}-{last}")
                };
                format!("{label}:{:.0}%", n as f32 * 100.0 / total as f32)
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    pub fn lines(&self) -> Vec<String> {
        if cfg!(target_arch = "wasm32") {
            self.web_lines()
        } else {
            self.native_lines()
        }
    }

    fn native_lines(&self) -> Vec<String> {
        let cpu = |ms: Option<f32>| ms.map_or(String::new(), |ms| format!(" cpu {ms:.1}"));
        let mut lines = vec![
            format!(
                "frame {:.1} p50 {:.1} p95 {:.1} max {:.1}",
                self.frame_ms, self.frame_p50_ms, self.frame_p95_ms, self.frame_max_ms,
            ),
            format!(
                "main us {:.1} p50 {:.1} p95 {:.1}{} wait {:.1} ext {:.1} sync {:.1} cap {:.1}",
                self.ours_ms,
                self.ours_p50_ms,
                self.ours_p95_ms,
                cpu(self.ours_cpu_ms),
                self.wait_ms,
                self.ext_ms,
                self.sync_ms,
                self.cap_ms,
            ),
            format!(
                "sched first {:.1} pre {:.1} fixed {:.1} update {:.1} postupd {:.1} last {:.1}",
                self.sched_piece(Sched::First),
                self.sched_piece(Sched::Pre),
                self.sched_piece(Sched::Fixed),
                self.sched_piece(Sched::Update),
                self.sched_piece(Sched::PostUpdate),
                self.sched_piece(Sched::Last),
            ),
            format!(
                "render {} idle {:.1}{} p50 {:.1} p95 {:.1}{}",
                self.phase_fields(),
                self.idle_ms,
                cpu(self.render_cpu_ms),
                self.render_p50_ms,
                self.render_p95_ms,
                self.gpu_suffix(),
            ),
            format!(
                "bot {:.1} x{:.0}/s{} {:.0}tps",
                self.bot_ms,
                self.bot_rate,
                cpu(self.bot_cpu_ms),
                self.tps,
            ),
            format!(
                "us: gui {:.1} occ {:.1} poll {:.1} hand {:.1} post {:.1} ent {:.1} part {:.1} \
                 in {:.1} hud {:.1} lt {:.1} ms {:.1} rest {:.1}",
                self.slot(Slot::Gui),
                self.slot(Slot::Occlusion),
                self.slot(Slot::Poll),
                self.slot(Slot::Hand),
                self.slot(Slot::Post),
                self.slot(Slot::Entities),
                self.slot(Slot::Particles),
                self.slot(Slot::Input),
                self.slot(Slot::Hud),
                self.slot(Slot::Light),
                self.slot(Slot::Mesh),
                self.rest_ms,
            ),
            format!(
                "world c{} v{:.2}M e{} | views {} items {} | terrain {} in {} draws",
                self.columns,
                self.verts as f32 / 1.0e6,
                self.entities,
                self.views,
                self.items,
                self.terrain_drawn,
                self.terrain_draws,
            ),
        ];
        let (main, render) = (
            self.core_split(&self.cores_main),
            self.core_split(&self.cores_render),
        );
        if !main.is_empty() || !render.is_empty() {
            lines.push(format!("cores main {main} | render {render}"));
        }
        if !self.freq.is_empty() {
            let freq: Vec<String> = self
                .freq
                .iter()
                .map(|(core, cur, max)| format!("{core}:{cur}/{max}"))
                .collect();
            lines.push(format!("freq {}", freq.join(" ")));
        }
        if let Some(majflt) = self.majflt {
            lines.push(format!("majflt {majflt}"));
        }
        if !self.threads.is_empty() {
            let threads: Vec<String> = self
                .threads
                .iter()
                .map(|(name, percent)| format!("{name} {percent:.0}%"))
                .collect();
            lines.push(format!("threads {}", threads.join(" ")));
        }
        lines
    }

    fn web_lines(&self) -> Vec<String> {
        vec![
            format!(
                "{:.1}ms us {:.1} gfx {:.1} bot {:.1} out {:.1}",
                self.frame_ms, self.ours_ms, self.gfx_ms, self.bot_ms, self.outside_ms
            ),
            format!("{}{}", self.phase_fields(), self.gpu_suffix()),
            format!(
                "gui {:.1} occ {:.1} poll {:.1} ent {:.1} part {:.1}",
                self.slot(Slot::Gui),
                self.slot(Slot::Occlusion),
                self.slot(Slot::Poll),
                self.slot(Slot::Entities),
                self.slot(Slot::Particles),
            ),
            format!(
                "hand {:.1} post {:.1} in {:.1} hud {:.1} rest {:.1}",
                self.slot(Slot::Hand),
                self.slot(Slot::Post),
                self.slot(Slot::Input),
                self.slot(Slot::Hud),
                self.rest_ms,
            ),
            format!(
                "lt {:.1} ms {:.1} c{} v{:.2}M e{} {:.0}tps",
                self.slot(Slot::Light),
                self.slot(Slot::Mesh),
                self.columns,
                self.verts as f32 / 1.0e6,
                self.entities,
                self.tps,
            ),
            format!("views {} items {}", self.views, self.items),
        ]
    }

    pub fn line(&self) -> String {
        self.lines().join(" | ")
    }
}

pub fn sample() -> Option<Budget> {
    let now = now_us();
    let opened = WINDOW_AT.load(Relaxed);
    if opened == 0 {
        for total in [
            &OURS,
            &OURS_CPU,
            &BOT,
            &BOT_CPU,
            &BOT_UPDATES,
            &RENDER_CPU,
            &FRAMES,
            &RENDERED,
            &TICKS,
            &CAP,
            &WAIT,
            &EXT,
            &SYNC,
            &IDLE,
            &FRAME_MAX,
        ] {
            total.store(0, Relaxed);
        }
        for total in SLOTS.iter().chain(PHASES.iter()).chain(SCHED.iter()) {
            total.store(0, Relaxed);
        }
        for samples in [&FRAME_TIMES, &OURS_TIMES, &RENDER_TIMES] {
            samples.take();
        }
        take_cores(&CORES_MAIN);
        take_cores(&CORES_RENDER);
        WINDOW_AT.store(now, Relaxed);
        return None;
    }
    let span_us = now - opened;
    if span_us < window().as_micros() as u64 {
        return None;
    }
    WINDOW_AT.store(now, Relaxed);
    SAMPLED.store(true, Relaxed);
    let secs = span_us as f32 / 1_000_000.0;

    let frames = FRAMES.swap(0, Relaxed).max(1) as f32;
    let per_frame = |total: u64| ms(total) / frames;
    let drawn = RENDERED.swap(0, Relaxed).max(1) as f32;
    let per_drawn = |total: u64| ms(total) / drawn;
    let updates = BOT_UPDATES.swap(0, Relaxed);
    let per_update = |total: u64| ms(total) / updates.max(1) as f32;

    let cpu_known =
        thread_cpu_us().is_some() && !matches!(std::env::var("MC_EXEC").as_deref(), Ok("mt"));
    let ours = per_frame(OURS.swap(0, Relaxed));
    let ours_cpu = per_frame(OURS_CPU.swap(0, Relaxed));
    let mut phases = [0.0f32; PHASE_COUNT];
    for (out, total) in phases.iter_mut().zip(PHASES.iter()) {
        *out = per_drawn(total.swap(0, Relaxed));
    }
    let gfx: f32 = phases.iter().sum();
    let render_cpu = per_drawn(RENDER_CPU.swap(0, Relaxed));
    let bot_total = BOT.swap(0, Relaxed);
    let bot = if cfg!(target_arch = "wasm32") {
        per_frame(bot_total)
    } else {
        per_update(bot_total)
    };
    let bot_cpu = per_update(BOT_CPU.swap(0, Relaxed));
    let frame = per_frame(span_us);
    let ticks = TICKS.swap(0, Relaxed) as f32;
    let mut slots = [0.0f32; SLOT_COUNT];
    for (out, total) in slots.iter_mut().zip(SLOTS.iter()) {
        *out = per_frame(total.swap(0, Relaxed));
    }
    let mut sched = [0.0f32; SCHED_COUNT];
    for (out, total) in sched.iter_mut().zip(SCHED.iter()) {
        *out = per_frame(total.swap(0, Relaxed));
    }
    let (frame_p50, frame_p95) = percentiles(FRAME_TIMES.take());
    if frame_p50 != 0 {
        PREV_FRAME_P50.store(frame_p50, Relaxed);
    }
    let (ours_p50, ours_p95) = percentiles(OURS_TIMES.take());
    let (render_p50, render_p95) = percentiles(RENDER_TIMES.take());
    let background = background();
    Some(Budget {
        frame_ms: frame,
        frame_p50_ms: ms(frame_p50),
        frame_p95_ms: ms(frame_p95),
        frame_max_ms: ms(FRAME_MAX.swap(0, Relaxed)),
        ours_ms: ours,
        ours_p50_ms: ms(ours_p50),
        ours_p95_ms: ms(ours_p95),
        ours_cpu_ms: cpu_known.then_some(ours_cpu),
        sched,
        wait_ms: per_frame(WAIT.swap(0, Relaxed)),
        ext_ms: per_frame(EXT.swap(0, Relaxed)),
        sync_ms: per_frame(SYNC.swap(0, Relaxed)),
        cap_ms: per_frame(CAP.swap(0, Relaxed)),
        gfx_ms: gfx,
        phases,
        idle_ms: per_drawn(IDLE.swap(0, Relaxed)),
        render_cpu_ms: cpu_known.then_some(render_cpu),
        render_p50_ms: ms(render_p50),
        render_p95_ms: ms(render_p95),
        slots,
        rest_ms: ours - slots.iter().sum::<f32>(),
        bot_ms: bot,
        bot_rate: updates as f32 / secs,
        bot_cpu_ms: cpu_known.then_some(bot_cpu),
        gpu_busy: gpu_busy_percent(),
        outside_ms: frame - ours - gfx - bot,
        tps: ticks / secs,
        columns: VISIBLE_COLUMNS.load(Relaxed),
        verts: VISIBLE_VERTS.load(Relaxed),
        entities: DRAWN_ENTITIES.load(Relaxed),
        views: VIEWS.load(Relaxed),
        items: ITEMS.load(Relaxed),
        terrain_drawn: TERRAIN_DRAWN.load(Relaxed),
        terrain_draws: TERRAIN_DRAWS.load(Relaxed),
        cores_main: take_cores(&CORES_MAIN),
        cores_render: take_cores(&CORES_RENDER),
        clusters: background.clusters,
        freq: background.freq,
        majflt: background.majflt,
        threads: background.threads,
    })
}

fn ms(us: u64) -> f32 {
    us as f32 / 1000.0
}

#[derive(Clone, Default)]
struct Background {
    threads: Vec<(String, f32)>,
    clusters: Vec<Vec<usize>>,
    freq: Vec<(usize, u32, u32)>,
    majflt: Option<u64>,
}

#[cfg(not(target_arch = "wasm32"))]
fn background() -> Background {
    use std::sync::{Mutex, Once};

    static LATEST: Mutex<Option<Background>> = Mutex::new(None);
    static STARTED: Once = Once::new();

    STARTED.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("budget-cpu".to_string())
            .spawn(|| {
                let policies = cpufreq_policies();
                let clusters: Vec<Vec<usize>> =
                    policies.iter().map(|policy| policy.cores.clone()).collect();
                let mut faults_before = super::runtime::major_faults();
                loop {
                    std::thread::sleep(window());
                    let threads: Vec<(String, f32)> = super::thread_cpu()
                        .into_iter()
                        .take(8)
                        .map(|thread| (thread.name, thread.percent))
                        .collect();
                    let freq = policies
                        .iter()
                        .filter_map(|policy| {
                            let cur = read_khz(&policy.dir.join("scaling_cur_freq"))?;
                            Some((policy.cores[0], cur / 1000, policy.max_khz? / 1000))
                        })
                        .collect();
                    let faults = super::runtime::major_faults();
                    let majflt = match (faults_before, faults) {
                        (Some(before), Some(after)) => Some(after.saturating_sub(before)),
                        _ => None,
                    };
                    faults_before = faults;
                    if let Ok(mut latest) = LATEST.lock() {
                        *latest = Some(Background {
                            threads,
                            clusters: clusters.clone(),
                            freq,
                            majflt,
                        });
                    }
                }
            });
    });
    LATEST
        .lock()
        .ok()
        .and_then(|latest| latest.clone())
        .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
fn background() -> Background {
    Background::default()
}

#[cfg(not(target_arch = "wasm32"))]
struct Policy {
    dir: std::path::PathBuf,
    cores: Vec<usize>,
    max_khz: Option<u32>,
}

#[cfg(not(target_arch = "wasm32"))]
fn cpufreq_policies() -> Vec<Policy> {
    if !cfg!(any(target_os = "linux", target_os = "android")) {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir("/sys/devices/system/cpu/cpufreq") else {
        return Vec::new();
    };
    let mut policies: Vec<Policy> = entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("policy"))
        .filter_map(|entry| {
            let dir = entry.path();
            let text = std::fs::read_to_string(dir.join("related_cpus")).ok()?;
            let mut cores = parse_cpu_list(&text);
            cores.sort_unstable();
            cores.dedup();
            if cores.is_empty() {
                return None;
            }
            let max_khz = read_khz(&dir.join("cpuinfo_max_freq"));
            Some(Policy {
                dir,
                cores,
                max_khz,
            })
        })
        .collect();
    policies.sort_by_key(|policy| policy.cores[0]);
    policies
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_cpu_list(text: &str) -> Vec<usize> {
    let mut cores = Vec::new();
    for part in text.split(|c: char| c.is_whitespace() || c == ',') {
        if part.is_empty() {
            continue;
        }
        match part.split_once('-') {
            Some((from, to)) => {
                if let (Ok(from), Ok(to)) = (from.parse::<usize>(), to.parse::<usize>()) {
                    cores.extend(from..=to);
                }
            }
            None => cores.extend(part.parse::<usize>().ok()),
        }
    }
    cores
}

#[cfg(all(feature = "mobile_ui", target_os = "android"))]
pub(crate) fn fastest_core_max_mhz() -> Option<u32> {
    cpufreq_policies()
        .iter()
        .filter_map(|policy| policy.max_khz)
        .max()
        .map(|khz| khz / 1000)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_khz(path: &std::path::Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn gpu_busy_percent() -> Option<u32> {
    None
}
