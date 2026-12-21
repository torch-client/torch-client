use std::collections::HashSet;
use std::io::{self, Cursor};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use azalea_protocol::connect::{Connection, transport};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

use super::classes::{Class, Phase, chunk_of, classes, id_of, write_varint};
use super::format::{self, Backing, Kind, Opened, Source};
use super::index;
use crate::platform::time::Instant;

const BURST: Duration = Duration::from_millis(10);
const READ_CHUNK: usize = 64 * 1024;
pub(crate) const SPEEDS: [f32; 7] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const TICK: Duration = Duration::from_millis(50);

struct Ctrl {
    base_ms: f64,
    anchor: Instant,
    speed: f32,
    paused: bool,
    seek: Option<u32>,
    position_ms: u32,
    duration_ms: u32,
    seeking: bool,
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
            position_ms: 0,
            duration_ms,
            seeking: false,
            ended: false,
            index,
        }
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
static TICK_MICROS: AtomicU32 = AtomicU32::new(50_000);

pub(crate) struct Status {
    pub position_ms: u32,
    pub duration_ms: u32,
    pub speed: f32,
    pub paused: bool,
    pub seeking: bool,
    pub ended: bool,
    pub index_ready: bool,
    pub following: bool,
}

pub(crate) fn status() -> Option<Status> {
    let guard = ctrl();
    let c = guard.as_ref()?;
    let index_ready = c.index.get().is_some() || c.index.failed();
    let duration_ms = match c.duration_ms {
        0 => c.index.duration_ms().unwrap_or(c.position_ms),
        d => d,
    };
    Some(Status {
        position_ms: c.position_ms,
        duration_ms,
        speed: c.speed,
        paused: c.paused,
        seeking: c.seeking,
        ended: c.ended,
        index_ready,
        following: FOLLOW.load(Ordering::Relaxed),
    })
}

pub(crate) fn free_camera() -> bool {
    super::active() && CAMERA_READY.load(Ordering::Relaxed) && !FOLLOW.load(Ordering::Relaxed)
}

pub(crate) fn tick_secs() -> f32 {
    TICK_MICROS.load(Ordering::Relaxed) as f32 / 1_000_000.0
}

fn apply_tick_period(speed: f32, paused: bool) {
    let period = (!paused).then(|| TICK.div_f32(speed));
    azalea::set_game_tick_period(period);
    TICK_MICROS.store(period.unwrap_or(TICK).as_micros() as u32, Ordering::Relaxed);
}

pub(crate) fn toggle_pause() {
    let mut guard = ctrl();
    let Some(c) = guard.as_mut() else { return };
    let now = c.now_ms();
    c.paused = !c.paused;
    c.rebase(now);
    apply_tick_period(c.speed, c.paused);
}

pub(crate) fn following() -> bool {
    super::active() && FOLLOW.load(Ordering::Relaxed)
}

pub(crate) fn step_speed(up: bool) {
    let mut guard = ctrl();
    let Some(c) = guard.as_mut() else { return };
    let at = SPEEDS.iter().position(|s| *s >= c.speed).unwrap_or(2);
    let next = if up {
        (at + 1).min(SPEEDS.len() - 1)
    } else {
        at.saturating_sub(1)
    };
    let now = c.now_ms();
    c.speed = SPEEDS[next];
    c.rebase(now);
    apply_tick_period(c.speed, c.paused);
}

pub(crate) fn seek(ms: u32) {
    if let Some(c) = ctrl().as_mut() {
        let end = match c.duration_ms {
            0 => c.index.duration_ms().unwrap_or(u32::MAX),
            d => d,
        };
        c.seek = Some(ms.min(end.max(c.position_ms)));
    }
}

pub(crate) fn seek_by(delta_ms: i64) {
    let Some(at) = ctrl().as_ref().map(|c| c.position_ms) else {
        return;
    };
    seek((i64::from(at) + delta_ms).max(0) as u32);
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
}

pub(crate) fn start(backing: Backing, kind: Kind, part: bool, name: String) -> Result<(), String> {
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
    apply_tick_period(1.0, false);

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
    apply_tick_period(1.0, false);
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
    skipped: HashSet<(i32, i32)>,
    index: index::Shared,
    ends: Option<Arc<[u32]>>,
    place_next: bool,
    config: Vec<Vec<u8>>,
    config_done: bool,
    ended: bool,
    in_bundle: bool,
    broken: bool,
    clock_started: bool,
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
            skipped: HashSet::new(),
            index,
            ends: None,
            place_next: true,
            config: Vec::new(),
            config_done: false,
            ended: false,
            in_bundle: false,
            broken: false,
            clock_started: false,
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
        write_varint(&mut self.out, frame.len() as u32);
        self.out.extend_from_slice(frame);
        if class == Class::Bundle {
            self.in_bundle = !self.in_bundle;
        }
        if !self.config_done && self.phase == Phase::Config {
            self.config.push(frame.to_vec());
            if class == Class::FinishConfig {
                self.config_done = true;
            }
        }
        self.phase = self.phase.after(class);
    }

    fn fill(&mut self) {
        self.out.clear();
        self.out_at = 0;
        let burst = *self.burst.get_or_insert_with(Instant::now);

        let seek = {
            let mut guard = ctrl();
            let Some(c) = guard.as_mut() else { return };
            let seek = c.seek.take();
            if seek.is_some() {
                c.ended = false;
            }
            seek
        };
        if let Some(target) = seek {
            if target < self.last_ms {
                self.rewind(target);
            } else {
                self.ff = Some(target);
            }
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
            if !self.clock_started && self.phase == Phase::Game {
                self.clock_started = true;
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
            Class::ChunkLoad => {
                let k = self.chunk_k as usize;
                self.chunk_k += 1;
                let key = chunk_of(class, body);
                let gone = match (self.ff, &self.ends) {
                    (Some(target), Some(ends)) => ends.get(k).is_some_and(|end| *end <= target),
                    _ => false,
                };
                match key {
                    Some(key) if gone => {
                        self.skipped.insert(key);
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
                        self.skipped.remove(&key)
                    } else {
                        self.skipped.contains(&key)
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
        }
        self.last_ms = target;
    }

    fn rewind(&mut self, target: u32) {
        if self.phase != Phase::Game || !self.config_done {
            crate::log_warn!(
                "replay",
                "cannot seek back before the recording has reached the game"
            );
            return;
        }
        let source = match self.opened.frames() {
            Ok(s) => s,
            Err(e) => {
                crate::log_warn!("replay", "cannot seek back: {e}");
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
            write_varint(&mut frame, delimiter);
            self.emit(&frame, Class::Bundle);
        }
        crate::client::bot::reset_for_replay_seek();
        let mut frame = Vec::with_capacity(1);
        write_varint(&mut frame, start_config);
        self.emit(&frame, Class::StartConfig);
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
            c.seeking = self.ff.is_some();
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
        if st.out_at >= st.out.len() {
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
