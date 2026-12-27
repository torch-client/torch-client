use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use azalea_protocol::packets::game::ClientboundGamePacket;

use super::logout_spots::ago;
use super::name_protect::{Place, alias};
use super::registry::{Id, esp as setting};
use super::{friends, store};
use crate::lang::{tr, trf};
use crate::platform::time::Instant;
use crate::renderer::world_draw::{self, Label};
use crate::session::{SharedMutex, WaypointKey, WaypointPos};

const OWNER: &str = "locator_esp";

const REFRESH_TICKS: u64 = 20;
pub const SIZE: [f32; 2] = [0.6, 1.8];
const DRAWN_DISTANCE: f64 = 64.0;
const LABEL_LIFT: f32 = 26.0;
const WHITE: u32 = 0xFF_FF_FF_FF;

struct Seen {
    name: Option<Arc<str>>,
    x: f64,
    z: f64,
    y: Option<f64>,
    chunk: bool,
    dimension: Option<Arc<str>>,
    when: Instant,
    live: bool,
    visible: bool,
    tick: u64,
}

#[derive(Default)]
struct State {
    tick: u64,
    players: HashMap<u128, Seen>,
    dimension: Option<Arc<str>>,
    dirty: bool,
    showing: bool,
    published: u64,
}

impl State {
    fn place(&mut self, uuid: u128, [x, z]: [f64; 2], y: Option<f64>, chunk: bool) -> &mut Seen {
        let dimension = &self.dimension;
        let when = Instant::now();
        let seen = self.players.entry(uuid).or_insert_with(|| Seen {
            name: None,
            x,
            z,
            y,
            chunk,
            dimension: dimension.clone(),
            when,
            live: false,
            visible: false,
            tick: 0,
        });
        if seen.dimension != *dimension {
            seen.dimension.clone_from(dimension);
            seen.y = None;
        }
        seen.x = x;
        seen.z = z;
        seen.y = y.or(seen.y);
        seen.chunk = chunk;
        seen.when = when;
        seen
    }

    fn waypoint(&mut self, uuid: u128, pos: Option<WaypointPos>) {
        let (at, y, chunk) = match pos {
            Some(WaypointPos::Block([x, y, z])) => (
                [f64::from(x) + 0.5, f64::from(z) + 0.5],
                Some(f64::from(y)),
                false,
            ),
            Some(WaypointPos::Chunk { x, z }) => (
                [f64::from(x) * 16.0 + 8.0, f64::from(z) * 16.0 + 8.0],
                None,
                true,
            ),
            Some(WaypointPos::Azimuth(_)) | None => {
                if let Some(seen) = self.players.get_mut(&uuid)
                    && seen.live
                {
                    seen.live = false;
                    seen.when = Instant::now();
                    self.dirty |= !seen.visible;
                }
                return;
            }
        };
        let seen = self.place(uuid, at, y, chunk);
        seen.live = true;
        let shown = !seen.visible;
        self.dirty |= shown;
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

static LIVE: AtomicBool = AtomicBool::new(false);

static ACCENT: AtomicU32 = AtomicU32::new(WHITE);

pub struct Marker {
    pub name: Arc<str>,
    pub feet: [f64; 3],
}

static MARKERS: Mutex<Option<Arc<Vec<Marker>>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    f(guard.get_or_insert_with(State::default))
}

fn publish(markers: Vec<Marker>, labels: Vec<Label>) {
    let markers = (!markers.is_empty()).then(|| Arc::new(markers));
    *MARKERS.lock().unwrap_or_else(PoisonError::into_inner) = markers;
    world_draw::set_labels(OWNER, labels);
}

pub fn markers() -> Option<Arc<Vec<Marker>>> {
    MARKERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

pub fn note_accent(argb: u32) {
    ACCENT.store(argb, Relaxed);
}

pub fn drawn_feet(feet: [f64; 3], eye: [f64; 3]) -> [f64; 3] {
    let half = f64::from(SIZE[1]) / 2.0;
    let [dx, dy, dz] = [feet[0] - eye[0], feet[1] + half - eye[1], feet[2] - eye[2]];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if distance <= DRAWN_DISTANCE {
        return feet;
    }
    let k = DRAWN_DISTANCE / distance;
    [eye[0] + dx * k, eye[1] + dy * k - half, eye[2] + dz * k]
}

fn forget() {
    LIVE.store(false, Relaxed);
    *STATE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    publish(Vec::new(), Vec::new());
}

pub fn disconnected() {
    if LIVE.load(Relaxed) {
        forget();
    }
}

pub fn packet(packet: &ClientboundGamePacket) {
    if !LIVE.load(Relaxed) {
        return;
    }
    let enter = |dimension: String| {
        with(|st| {
            st.dimension = Some(dimension.into());
            st.dirty = true;
        });
    };
    match packet {
        ClientboundGamePacket::Waypoint(p) => {
            let (key, info) = crate::client::packets::waypoint_parts(p);
            if let WaypointKey::Uuid(uuid) = key {
                with(|st| st.waypoint(uuid, info.map(|i| i.pos)));
            }
        }
        ClientboundGamePacket::PlayerInfoRemove(p) => with(|st| {
            for id in &p.profile_ids {
                st.dirty |= st.players.remove(&id.as_u128()).is_some();
            }
        }),
        ClientboundGamePacket::Login(p) => enter(p.common.dimension.to_string()),
        ClientboundGamePacket::Respawn(p) => enter(p.common.dimension.to_string()),
        ClientboundGamePacket::StartConfiguration(_) => {
            with(|st| st.players.clear());
            publish(Vec::new(), Vec::new());
        }
        _ => {}
    }
}

pub fn tick(shared: &SharedMutex) {
    let s = store();
    let started = !LIVE.load(Relaxed);
    if !(s.enabled(Id::Esp) && s.flag(setting::LOCATOR_BAR)) {
        if !started {
            forget();
        }
        return;
    }

    let (players, viewer_y, start) = {
        let g = shared.lock().unwrap();
        let players: Vec<(u128, [f64; 3])> = g
            .session
            .other_players
            .iter()
            .filter(|p| p.uuid != 0 && p.gamemode.is_some())
            .map(|p| (p.uuid, p.anim.position(1.0)))
            .collect();
        let start = started.then(|| {
            (
                g.session.server_info.dimension.clone(),
                g.session.waypoints.clone(),
            )
        });
        (players, g.session.player_pos[1], start)
    };

    let drawn = with(|st| {
        if let Some((dimension, waypoints)) = start {
            *st = State {
                dimension: dimension.map(Arc::from),
                dirty: true,
                ..State::default()
            };
            for w in waypoints.iter() {
                if let WaypointKey::Uuid(uuid) = w.id {
                    st.waypoint(uuid, Some(w.pos));
                }
            }
        }
        st.tick += 1;
        let tick = st.tick;

        let mut changed = false;
        for (uuid, [x, y, z]) in players {
            let seen = st.place(uuid, [x, z], Some(y), false);
            changed |= !seen.visible;
            seen.visible = true;
            seen.tick = tick;
        }
        for seen in st.players.values_mut() {
            if seen.visible && seen.tick != tick {
                seen.visible = false;
                changed = true;
            }
        }
        if st.players.values().any(|seen| seen.name.is_none()) {
            crate::client::tablist::with_lookup(|tab| {
                for (uuid, seen) in &mut st.players {
                    if seen.name.is_none() {
                        seen.name = tab.name(*uuid).map(Arc::from);
                        changed |= seen.name.is_some();
                    }
                }
            });
            st.players
                .retain(|_, seen| seen.name.is_some() || seen.live || seen.visible);
        }

        st.dirty |= changed;
        let due = st.showing && tick - st.published >= REFRESH_TICKS;
        (st.dirty || due).then(|| build(st, viewer_y))
    });
    LIVE.store(true, Relaxed);
    if let Some((markers, labels)) = drawn {
        publish(markers, labels);
    }
}

fn build(st: &mut State, viewer_y: f64) -> (Vec<Marker>, Vec<Label>) {
    let friend_color = store().flag(setting::FRIEND_COLOR);
    let mut markers = Vec::new();
    let mut labels = Vec::new();
    for seen in st.players.values() {
        let Some(name) = &seen.name else { continue };
        if seen.visible || seen.dimension != st.dimension {
            continue;
        }
        let feet = [seen.x, seen.y.unwrap_or(viewer_y), seen.z];
        let sub = match (seen.chunk, seen.live) {
            (false, true) => String::new(),
            (true, true) => tr!("modmsg.esp.chunk").to_string(),
            (false, false) => trf!("modmsg.esp.last_seen", ago(seen.when)),
            (true, false) => trf!("modmsg.esp.chunk_last_seen", ago(seen.when)),
        };
        let friend = friend_color && friends::is_friend(name);
        labels.push(Label {
            pos: [feet[0], feet[1] + f64::from(SIZE[1]) + 0.5, feet[2]],
            text: alias(Place::Tags, name).map_or_else(|| name.clone(), Arc::from),
            sub: Arc::from(sub),
            focus: Arc::from(""),
            distance: true,
            argb: if friend { ACCENT.load(Relaxed) } else { WHITE },
            scale: 1.0,
            range: 0.0,
            lift: LABEL_LIFT,
        });
        markers.push(Marker {
            name: name.clone(),
            feet,
        });
    }
    st.dirty = false;
    st.showing = !markers.is_empty();
    st.published = st.tick;
    (markers, labels)
}
