use std::collections::HashMap;
use std::io::{self, Cursor};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use azalea_protocol::connect::{Connection, transport};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::classes::{Class, Phase, chunk_of, classes, id_of};
use super::format::{self, Backing, Kind, Opened, Source};
use super::index;
use crate::platform::time::Instant;
use crate::util::wire::write_varint;

const BURST: Duration = Duration::from_millis(20);
const STEP_WAIT: Duration = Duration::from_millis(300);
const CHAT_MS: u32 = 10_000;
const TITLE_MS: u32 = 2_000;
const SETTLE_TICKS: u32 = 5;
const READ_CHUNK: usize = 64 * 1024;
pub(crate) const SPEEDS: [f32; 7] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const TICK: Duration = Duration::from_millis(50);

struct Seek {
    target: u32,
    asked: Instant,
    wait: Duration,
}

struct Ctrl {
    base_ms: f64,
    anchor: Instant,
    speed: f32,
    paused: bool,
    seek: Option<Seek>,
    heading: Option<u32>,
    rewinding: bool,
    position_ms: u32,
    duration_ms: u32,
    ended: bool,
    index: index::Shared,
}

impl Ctrl {
    fn new(duration_ms: u32, index: index::Shared) -> Ctrl {
        Ctrl {
            base_ms: 0.0,
            anchor: Instant::now(),
            speed: 1.0,
            paused: false,
            seek: None,
            heading: None,
            rewinding: false,
            position_ms: 0,
            duration_ms,
            ended: false,
            index,
        }
    }

    fn target(&self) -> Option<u32> {
        self.seek.as_ref().map(|s| s.target).or(self.heading)
    }

    fn length(&self) -> u32 {
        match self.duration_ms {
            0 => self.index.duration_ms().unwrap_or(0),
            d => d,
        }
    }

    fn ask(&mut self, ms: u32, wait: Duration) {
        let end = match self.length() {
            0 => u32::MAX,
            d => d.max(self.position_ms),
        };
        self.seek = Some(Seek {
            target: ms.min(end),
            asked: Instant::now(),
            wait,
        });
    }

    fn apply_tick_period(&self) {
        let catching_up = self.heading.is_some() || SETTLING.load(Ordering::Relaxed) > 0;
        set_tick_period(if catching_up {
            Some(TICK)
        } else {
            (!self.paused).then(|| TICK.div_f32(self.speed))
        });
    }

    fn now_ms(&self) -> f64 {
        if self.paused {
            self.base_ms
        } else {
            self.base_ms + self.anchor.elapsed().as_secs_f64() * 1000.0 * f64::from(self.speed)
        }
    }

    fn rebase(&mut self, ms: f64) {
        self.base_ms = ms;
        self.anchor = Instant::now();
    }
}

static CTRL: Mutex<Option<Ctrl>> = Mutex::new(None);

fn ctrl() -> MutexGuard<'static, Option<Ctrl>> {
    CTRL.lock().unwrap_or_else(PoisonError::into_inner)
}

static RECORDED_SELF: AtomicI32 = AtomicI32::new(i32::MIN);
static PLACED: AtomicBool = AtomicBool::new(false);
static PLACED_TICKS: AtomicU32 = AtomicU32::new(0);
static CAMERA_READY: AtomicBool = AtomicBool::new(false);
static FOLLOW: AtomicBool = AtomicBool::new(false);
static SETTLING: AtomicU32 = AtomicU32::new(0);
static HOLD_CAMERA: AtomicBool = AtomicBool::new(false);
static REWOUND: AtomicBool = AtomicBool::new(false);
static TICK_MICROS: AtomicU32 = AtomicU32::new(50_000);

pub(crate) struct Status {
    pub position_ms: u32,
    pub reached_ms: u32,
    pub duration_ms: u32,
    pub speed: f32,
    pub paused: bool,
    pub seeking: bool,
    pub rewinding: bool,
    pub ended: bool,
    pub index_ready: bool,
    pub following: bool,
}

pub(crate) fn status() -> Option<Status> {
    let guard = ctrl();
    let c = guard.as_ref()?;
    let index_ready = c.index.get().is_some() || c.index.failed();
    let position_ms = c.target().unwrap_or(c.position_ms);
    Some(Status {
        position_ms,
        reached_ms: if c.heading.is_some() {
            c.position_ms.min(position_ms)
        } else {
            position_ms
        },
        duration_ms: c.length(),
        speed: c.speed,
        paused: c.paused,
        seeking: c.target().is_some(),
        rewinding: c.rewinding,
        ended: c.ended,
        index_ready,
        following: FOLLOW.load(Ordering::Relaxed),
    })
}

pub(crate) fn free_camera() -> bool {
    world_shown() && (!FOLLOW.load(Ordering::Relaxed) || HOLD_CAMERA.load(Ordering::Relaxed))
}

pub(crate) fn world_shown() -> bool {
    super::active() && CAMERA_READY.load(Ordering::Relaxed)
}

pub(crate) fn take_rewound() -> bool {
    REWOUND.load(Ordering::Relaxed) && REWOUND.swap(false, Ordering::Relaxed)
}

pub(crate) fn tick_secs() -> f32 {
    TICK_MICROS.load(Ordering::Relaxed) as f32 / 1_000_000.0
}

fn set_tick_period(period: Option<Duration>) {
    azalea::set_game_tick_period(period);
    TICK_MICROS.store(period.unwrap_or(TICK).as_micros() as u32, Ordering::Relaxed);
}

fn retime(change: impl FnOnce(&mut Ctrl)) {
    let mut guard = ctrl();
    let Some(c) = guard.as_mut() else { return };
    let now = c.now_ms();
    change(c);
    c.rebase(now);
    c.apply_tick_period();
}

pub(crate) fn toggle_pause() {
    retime(|c| c.paused = !c.paused);
}

pub(crate) fn play_pause() {
    if let Some(c) = ctrl().as_mut()
        && c.ended
        && c.target().is_none()
    {
        c.paused = false;
        c.ask(0, Duration::ZERO);
        return;
    }
    toggle_pause();
}

pub(crate) fn following() -> bool {
    super::active() && FOLLOW.load(Ordering::Relaxed) && !HOLD_CAMERA.load(Ordering::Relaxed)
}

pub(crate) fn set_speed(speed: f32) {
    retime(|c| c.speed = speed);
}

pub(crate) fn step_speed(up: bool) {
    retime(|c| {
        let at = SPEEDS.iter().position(|s| *s >= c.speed).unwrap_or(2);
        let next = if up {
            (at + 1).min(SPEEDS.len() - 1)
        } else {
            at.saturating_sub(1)
        };
        c.speed = SPEEDS[next];
    });
}

pub(crate) fn seek(ms: u32) {
    if let Some(c) = ctrl().as_mut() {
        c.ask(ms, Duration::ZERO);
    }
}

pub(crate) fn seek_end() {
    if let Some(c) = ctrl().as_mut() {
        let end = c.length();
        if end > 0 {
            c.ask(end, Duration::ZERO);
        }
    }
}

pub(crate) fn seek_by(delta_ms: i64) {
    if let Some(c) = ctrl().as_mut() {
        let from = c.target().unwrap_or(c.position_ms);
        let to = (i64::from(from) + delta_ms).clamp(0, i64::from(u32::MAX));
        c.ask(to as u32, STEP_WAIT);
    }
}

pub(crate) fn toggle_follow() {
    let follow = !FOLLOW.load(Ordering::Relaxed);
    let id = RECORDED_SELF.load(Ordering::Relaxed);
    if follow && id == i32::MIN {
        return;
    }
    FOLLOW.store(follow, Ordering::Relaxed);
    crate::client::tracking::set_camera_entity(follow.then_some(id));
}

pub(crate) fn tick() {
    if FOLLOW.load(Ordering::Relaxed) {
        let id = RECORDED_SELF.load(Ordering::Relaxed);
        if id != i32::MIN && crate::client::tracking::spectated_id() != Some(id) {
            crate::client::tracking::set_camera_entity(Some(id));
        }
    }
    if PLACED.load(Ordering::Relaxed) && !CAMERA_READY.load(Ordering::Relaxed) {
        if PLACED_TICKS.fetch_add(1, Ordering::Relaxed) >= 3 {
            CAMERA_READY.store(true, Ordering::Relaxed);
        }
    }
    if SETTLING.load(Ordering::Relaxed) > 0 && SETTLING.fetch_sub(1, Ordering::Relaxed) == 1 {
        HOLD_CAMERA.store(false, Ordering::Relaxed);
        if let Some(c) = ctrl().as_ref() {
            c.apply_tick_period();
        }
    }
}

fn reset_seek_state() {
    SETTLING.store(0, Ordering::Relaxed);
    HOLD_CAMERA.store(false, Ordering::Relaxed);
    REWOUND.store(false, Ordering::Relaxed);
    set_tick_period(Some(TICK));
}

pub(crate) fn start(backing: Backing, kind: Kind, part: bool, name: String) -> Result<(), String> {
    if crate::client::bot::busy() {
        return Err(crate::lang::tr!("client.status.still_closing").to_string());
    }
    let mut opened = if part {
        format::mcpr::open_part(backing)?
    } else {
        format::open(backing, kind)?
    };
    let index = match opened.chunk_ends.take() {
        Some(ends) => index::Shared::ready(ends),
        None => index::build(&opened),
    };
    let source = opened.frames().map_err(|e| e.to_string())?;
    let duration = opened.meta.duration_ms;
    *ctrl() = Some(Ctrl::new(duration, index.clone()));
    RECORDED_SELF.store(i32::MIN, Ordering::Relaxed);
    PLACED.store(false, Ordering::Relaxed);
    PLACED_TICKS.store(0, Ordering::Relaxed);
    CAMERA_READY.store(false, Ordering::Relaxed);
    FOLLOW.store(false, Ordering::Relaxed);
    reset_seek_state();

    let pipe = Pipe(Mutex::new(State::new(opened, source, index)));
    let connection: transport::HandshakeConn = Connection::wrap_stream(pipe);
    crate::client::parked::park(connection);
    super::PLAYING.store(true, Ordering::Relaxed);
    crate::log_info!("replay", "playing {name}");
    crate::client::bot::start_replay().inspect_err(|_| {
        crate::client::parked::discard();
        super::PLAYING.store(false, Ordering::Relaxed);
        ended();
    })
}

pub(crate) fn ended() {
    *ctrl() = None;
    reset_seek_state();
    CAMERA_READY.store(false, Ordering::Relaxed);
    PLACED.store(false, Ordering::Relaxed);
    if FOLLOW.swap(false, Ordering::Relaxed) {
        crate::client::tracking::set_camera_entity(None);
    }
    #[cfg(target_arch = "wasm32")]
    azalea_protocol::traffic::note_read_lag(Duration::ZERO, 0);
}

struct Pipe(Mutex<State>);

struct State {
    opened: Opened,
    source: Box<dyn Source>,
    frame: Vec<u8>,
    peeked: Option<u32>,
    phase: Phase,
    out: Vec<u8>,
    out_at: usize,
    last_ms: u32,
    ff: Option<u32>,
    burst: Option<Instant>,
    chunk_k: u32,
    skipped: HashMap<(i32, i32), u32>,
    index: index::Shared,
    ends: Option<Arc<[u32]>>,
    place_next: bool,
    config: Vec<Vec<u8>>,
    config_done: bool,
    ended: bool,
    in_bundle: bool,
    after_login: bool,
    broken: bool,
    clock_started: bool,
    first_ms: u32,
}

impl State {
    fn new(opened: Opened, source: Box<dyn Source>, index: index::Shared) -> State {
        State {
            opened,
            source,
            frame: Vec::new(),
            peeked: None,
            phase: Phase::Login,
            out: Vec::with_capacity(READ_CHUNK + 1024),
            out_at: 0,
            last_ms: 0,
            ff: None,
            burst: None,
            chunk_k: 0,
            skipped: HashMap::new(),
            index,
            ends: None,
            place_next: true,
            config: Vec::new(),
            config_done: false,
            ended: false,
            in_bundle: false,
            after_login: false,
            broken: false,
            clock_started: false,
            first_ms: 0,
        }
    }

    fn peek(&mut self) -> bool {
        if self.peeked.is_some() {
            return true;
        }
        if self.broken {
            return false;
        }
        match self.source.next(&mut self.frame) {
            Ok(Some(t)) => {
                self.peeked = Some(t);
                true
            }
            Ok(None) => false,
            Err(e) => {
                crate::log_warn!(
                    "replay",
                    "the recording could not be read past {} ms: {e}",
                    self.last_ms
                );
                self.broken = true;
                false
            }
        }
    }

    fn emit(&mut self, frame: &[u8], class: Class) {
        write_varint(&mut self.out, frame.len() as i32);
        self.out.extend_from_slice(frame);
        if class == Class::Bundle {
            self.in_bundle = !self.in_bundle;
        }
        self.after_login |= class == Class::LoginFinished;
        if !self.config_done && self.phase == Phase::Config {
            self.config.push(frame.to_vec());
            if class == Class::FinishConfig {
                self.config_done = true;
            }
        }
        self.phase = self.phase.after(class);
    }

    fn reaches(&self, target: u32) -> bool {
        target >= self.last_ms
            && (self.ff.is_none_or(|heading| target >= heading)
                || self.skipped.values().all(|end| *end <= target))
    }

    fn fill(&mut self) {
        self.out.clear();
        self.out_at = 0;
        let burst = *self.burst.get_or_insert_with(Instant::now);

        let seek = {
            let mut guard = ctrl();
            let Some(c) = guard.as_mut() else { return };
            let seek = c.seek.take_if(|s| {
                self.reaches(s.target.max(self.first_ms))
                    || (self.config_done && s.asked.elapsed() >= s.wait)
            });
            seek.map(|s| {
                let target = s.target.max(self.first_ms);
                let reaches = self.reaches(target);
                c.ended = false;
                c.heading = Some(target);
                c.rewinding |= !reaches;
                SETTLING.store(0, Ordering::Relaxed);
                c.apply_tick_period();
                (target, reaches)
            })
        };
        match seek {
            Some((target, true)) => self.ff = Some(target),
            Some((target, false)) => self.rewind(target),
            None => {}
        }
        let Some(mut now_ms) = ctrl().as_ref().map(|c| {
            if self.clock_started {
                c.now_ms()
            } else {
                f64::INFINITY
            }
        }) else {
            return;
        };
        if self.ff.is_some() && self.ends.is_none() {
            self.ends = self.index.get();
        }
        #[cfg(target_arch = "wasm32")]
        azalea_protocol::traffic::note_read_lag(
            if self.ff.is_some() {
                Duration::from_millis(500)
            } else {
                Duration::ZERO
            },
            usize::from(self.ff.is_some()),
        );

        while self.out.len() < READ_CHUNK {
            if self.ff.is_some() && burst.elapsed() >= BURST {
                break;
            }
            if !self.peek() {
                self.ended = true;
                if let Some(target) = self.ff.take() {
                    self.finish_seek(target.min(self.last_ms));
                }
                break;
            }
            let t = self.peeked.unwrap();
            match self.ff {
                Some(target) if t > target => {
                    self.ff = None;
                    self.finish_seek(target);
                    continue;
                }
                Some(_) => {}
                None if f64::from(t) > now_ms => break,
                None => {}
            }
            self.peeked = None;
            self.last_ms = self.last_ms.max(t);
            let frame = std::mem::take(&mut self.frame);
            self.hand_over(&frame);
            self.frame = frame;
            if self.after_login {
                break;
            }
            if !self.clock_started && self.phase == Phase::Game {
                self.clock_started = true;
                self.first_ms = t;
                now_ms = f64::from(t);
                if let Some(c) = ctrl().as_mut() {
                    c.rebase(now_ms);
                }
            }
        }
        self.publish();
    }

    fn hand_over(&mut self, frame: &[u8]) {
        let seeking = self.ff.is_some();
        let (class, body_at) = classes().frame(self.phase, frame);
        let body = &frame[body_at..];
        match class {
            Class::Drop => {}
            Class::Disconnect => self.ended = true,
            Class::Transient if seeking => {}
            Class::Chat if self.long_before_target(CHAT_MS) => {}
            Class::Title if self.long_before_target(TITLE_MS) => {}
            Class::ChunkLoad => {
                let k = self.chunk_k as usize;
                self.chunk_k += 1;
                let key = chunk_of(class, body);
                let gone = match (self.ff, &self.ends) {
                    (Some(target), Some(ends)) => ends.get(k).copied().filter(|end| *end <= target),
                    _ => None,
                };
                match (key, gone) {
                    (Some(key), Some(end)) => {
                        self.skipped.insert(key, end);
                    }
                    _ => {
                        if let Some(key) = key {
                            self.skipped.remove(&key);
                        }
                        self.emit(frame, class);
                    }
                }
            }
            Class::ChunkForget | Class::BlockAt | Class::SectionAt | Class::LightAt => {
                let skipped = chunk_of(class, body).is_some_and(|key| {
                    if class == Class::ChunkForget {
                        self.skipped.remove(&key).is_some()
                    } else {
                        self.skipped.contains_key(&key)
                    }
                });
                if !skipped {
                    self.emit(frame, class);
                }
            }
            Class::Login => {
                if let Some(id) = body.get(0..4) {
                    let id = i32::from_be_bytes(id.try_into().unwrap());
                    RECORDED_SELF.store(id, Ordering::Relaxed);
                }
                self.place_next = true;
                self.emit_rewritten(frame, class);
            }
            Class::Respawn => {
                self.place_next = true;
                self.emit_rewritten(frame, class);
            }
            Class::LoginFinished | Class::Abilities => self.emit_rewritten(frame, class),
            Class::PlayerPosition => {
                if std::mem::take(&mut self.place_next) {
                    PLACED.store(true, Ordering::Relaxed);
                    self.emit(frame, class);
                }
            }
            Class::GameEvent if !matches!(body.first(), Some(1 | 2 | 7 | 8 | 13)) => {}
            _ => self.emit(frame, class),
        }
    }

    fn long_before_target(&self, ms: u32) -> bool {
        self.ff
            .is_some_and(|target| self.last_ms.saturating_add(ms) < target)
    }

    fn emit_rewritten(&mut self, frame: &[u8], class: Class) {
        match rewrite(self.phase, frame) {
            Some(new) => self.emit(&new, class),
            None => {
                crate::log_warn_once!(
                    "replay",
                    "a {class:?} frame could not be rewritten; passing it as recorded"
                );
                self.emit(frame, class);
            }
        }
    }

    fn finish_seek(&mut self, target: u32) {
        #[cfg(target_arch = "wasm32")]
        azalea_protocol::traffic::note_read_lag(Duration::ZERO, 0);
        self.skipped.clear();
        if let Some(c) = ctrl().as_mut() {
            c.rebase(f64::from(target));
            c.heading = None;
            SETTLING.store(SETTLE_TICKS, Ordering::Relaxed);
            c.apply_tick_period();
        }
        self.last_ms = target;
    }

    fn rewind(&mut self, target: u32) {
        let source = match self.opened.frames() {
            Ok(s) => s,
            Err(e) => {
                crate::log_warn!("replay", "cannot seek back: {e}");
                SETTLING.store(1, Ordering::Relaxed);
                return;
            }
        };
        let Some(start_config) = id_of(Phase::Game, "start_configuration") else {
            return;
        };
        if self.in_bundle
            && let Some(delimiter) = id_of(Phase::Game, "bundle_delimiter")
        {
            let mut frame = Vec::with_capacity(1);
            write_varint(&mut frame, delimiter as i32);
            self.emit(&frame, Class::Bundle);
        }
        REWOUND.store(true, Ordering::Relaxed);
        HOLD_CAMERA.store(FOLLOW.load(Ordering::Relaxed), Ordering::Relaxed);
        crate::client::bot::reset_for_replay_seek();
        if self.phase == Phase::Game {
            let mut frame = Vec::with_capacity(1);
            write_varint(&mut frame, start_config as i32);
            self.emit(&frame, Class::StartConfig);
        }
        for f in std::mem::take(&mut self.config) {
            let (class, _) = classes().frame(self.phase, &f);
            self.emit(&f, class);
            self.config.push(f);
        }
        self.source = source;
        self.peeked = None;
        let mut phase = Phase::Login;
        while phase != Phase::Game {
            match self.source.next(&mut self.frame) {
                Ok(Some(_)) => phase = phase.after(classes().frame(phase, &self.frame).0),
                _ => break,
            }
        }
        self.chunk_k = 0;
        self.skipped.clear();
        self.last_ms = 0;
        self.ended = false;
        self.ff = Some(target);
    }

    fn publish(&mut self) {
        if let Some(c) = ctrl().as_mut() {
            c.position_ms = match self.ff {
                Some(_) => self.last_ms,
                None if !self.clock_started => 0,
                None => c.now_ms() as u32,
            };
            if self.ended {
                c.position_ms = self.last_ms;
                if c.duration_ms < self.last_ms {
                    c.duration_ms = self.last_ms;
                }
            }
            c.heading = self.ff;
            c.rewinding &= self.ff.is_some();
            c.ended = self.ended;
        }
    }
}

fn rewrite(phase: Phase, frame: &[u8]) -> Option<Vec<u8>> {
    use azalea::auth::game_profile::GameProfile;
    use azalea_core::entity_id::MinecraftEntityId;
    use azalea_core::game_type::GameMode;
    use azalea_protocol::packets::game::ClientboundGamePacket as G;
    use azalea_protocol::packets::login::ClientboundLoginPacket as L;
    use azalea_protocol::read::deserialize_packet;
    use azalea_protocol::write::serialize_packet;

    let bytes = match phase {
        Phase::Login => match deserialize_packet::<L>(&mut Cursor::new(frame)).ok()? {
            L::LoginFinished(mut p) => {
                p.game_profile = GameProfile::new(
                    uuid::Uuid::from_u128(super::VIEWER_UUID),
                    super::VIEWER_NAME.to_owned(),
                );
                serialize_packet(&L::LoginFinished(p)).ok()?
            }
            _ => return None,
        },
        Phase::Game => match deserialize_packet::<G>(&mut Cursor::new(frame)).ok()? {
            G::Login(mut p) => {
                p.player_id = MinecraftEntityId(super::VIEWER_ENTITY_ID);
                p.common.game_type = GameMode::Spectator;
                serialize_packet(&G::Login(p)).ok()?
            }
            G::Respawn(mut p) => {
                p.common.game_type = GameMode::Spectator;
                serialize_packet(&G::Respawn(p)).ok()?
            }
            G::PlayerAbilities(mut p) => {
                p.flags.invulnerable = true;
                p.flags.flying = true;
                p.flags.can_fly = true;
                p.flags.instant_break = false;
                serialize_packet(&G::PlayerAbilities(p)).ok()?
            }
            _ => return None,
        },
        Phase::Config => return None,
    };
    Some(bytes.into_vec())
}

impl AsyncRead for Pipe {
    fn poll_read(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let mut st = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if st.out_at >= st.out.len() && !std::mem::take(&mut st.after_login) {
            st.fill();
        }
        if st.out_at >= st.out.len() {
            st.burst = None;
            return Poll::Pending;
        }
        let n = buf.remaining().min(st.out.len() - st.out_at);
        let at = st.out_at;
        buf.put_slice(&st.out[at..at + n]);
        st.out_at += n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Pipe {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}
