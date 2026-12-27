use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use azalea_protocol::packets::game::ClientboundGamePacket;

use super::name_protect::{Place, alias};
use super::registry::{Id, logout_spots as setting};
use super::{Edge, Phase, store};
use crate::lang::trf;
use crate::platform::time::Instant;
use crate::renderer::world_draw::{self, Label, Node};
use crate::session::SharedMutex;

static EDGE: Edge = Edge::new(Id::LogoutSpots);

const OWNER: &str = "logout_spots";

const SEEN_TICKS: u64 = 40;
const REFRESH_TICKS: u64 = 20;
const FLAT_HEIGHT: f64 = 0.02;
const BOX_ARGB: u32 = 0x37_FF_00_FF;
const GREEN: u32 = 0xFF_19_E1_19;
const ORANGE: u32 = 0xFF_E1_69_19;
const RED: u32 = 0xFF_E1_19_19;
const WHITE: u32 = 0xFF_FF_FF_FF;

#[derive(Clone)]
struct Sighting {
    name: String,
    feet: [f64; 3],
    size: [f32; 2],
    health: Option<f32>,
    max_health: f32,
    tick: u64,
}

struct Spot {
    uuid: u128,
    seen: Sighting,
    dimension: String,
    at: Instant,
}

#[derive(Default)]
struct State {
    now: u64,
    seen: HashMap<u128, Sighting>,
    pending: Vec<u128>,
    spots: HashMap<String, Vec<Spot>>,
    address: Option<String>,
    dimension: Option<String>,
    dirty: bool,
    published: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    f(guard.get_or_insert_with(State::default))
}

pub fn packet(packet: &ClientboundGamePacket) {
    let ClientboundGamePacket::PlayerInfoRemove(p) = packet else {
        return;
    };
    if !store().enabled(Id::LogoutSpots) {
        return;
    }
    let uuids = p.profile_ids.iter().map(|u| u.as_u128());
    #[cfg(feature = "click_gui")]
    let uuids = uuids.filter(|&u| !super::fake_player::owns(u));
    with(|st| st.pending.extend(uuids));
}

pub fn button(key: &str) {
    if key == "clear" {
        with(|st| {
            st.spots.clear();
            st.dirty = true;
        });
        world_draw::clear(OWNER);
    }
}

pub fn tick(shared: &SharedMutex) {
    let s = store();
    let persist = s.flag(setting::PERSIST);
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            with(|st| {
                st.seen.clear();
                st.pending.clear();
                if !persist {
                    st.spots.clear();
                }
                st.dirty = true;
            });
            world_draw::clear(OWNER);
            return;
        }
        Phase::Started => with(|st| st.dirty = true),
        Phase::Running => {}
    }

    let (address, dimension, players) = {
        let g = shared.lock().unwrap();
        let players: Vec<(u128, Sighting)> = g
            .session
            .other_players
            .iter()
            .filter(|p| p.uuid != 0)
            .map(|p| {
                (
                    p.uuid,
                    Sighting {
                        name: p.username.clone(),
                        feet: p.anim.position(1.0),
                        size: p.body.bounding_box,
                        health: p.health,
                        max_health: p.max_health,
                        tick: 0,
                    },
                )
            })
            .collect();
        (
            g.session.current_address.clone(),
            g.session.server_info.dimension.clone(),
            players,
        )
    };

    let mut notices = Vec::new();
    let publish = with(|st| {
        st.now += 1;
        let now = st.now;

        if st.address != address {
            if !persist {
                st.spots.clear();
            }
            st.seen.clear();
            st.pending.clear();
            st.address = address.clone();
            st.dirty = true;
        }
        if st.dimension != dimension {
            if !persist
                && st.dimension.is_some()
                && let Some(a) = &address
            {
                st.spots.remove(a);
            }
            st.seen.clear();
            st.dimension = dimension.clone();
            st.dirty = true;
        }
        let (Some(address), Some(dimension)) = (address, dimension) else {
            st.pending.clear();
            return st.dirty;
        };

        let here = st.spots.entry(address.clone()).or_default();
        let before = here.len();
        here.retain(|spot| !players.iter().any(|(uuid, _)| *uuid == spot.uuid));
        if here.len() != before {
            st.dirty = true;
        }

        for (uuid, mut sighting) in players {
            sighting.tick = now;
            st.seen.insert(uuid, sighting);
        }

        for uuid in std::mem::take(&mut st.pending) {
            let Some(seen) = st.seen.remove(&uuid) else {
                continue;
            };
            if now - seen.tick > SEEN_TICKS {
                continue;
            }
            if s.flag(setting::NOTIFY) {
                let [x, y, z] = seen.feet.map(|v| v.floor() as i64);
                notices.push(trf!("modmsg.logout_spots.logged_out", seen.name, x, y, z));
            }
            let here = st.spots.entry(address.clone()).or_default();
            here.retain(|spot| spot.uuid != uuid);
            here.push(Spot {
                uuid,
                seen,
                dimension: dimension.clone(),
                at: Instant::now(),
            });
            st.dirty = true;
        }
        st.seen.retain(|_, seen| now - seen.tick <= SEEN_TICKS);

        let showing = st.spots.get(&address).is_some_and(|v| !v.is_empty());
        st.dirty || (showing && now - st.published >= REFRESH_TICKS)
    });

    if !notices.is_empty() {
        let mut g = shared.lock().unwrap();
        for text in &notices {
            super::chat_math::show_local_colored(&mut g.session, text, crate::text::YELLOW);
        }
    }
    if publish {
        draw();
    }
}

fn health_argb(health: Option<f32>, max: f32) -> u32 {
    let Some(health) = health else { return WHITE };
    let part = if max > 0.0 { health / max } else { 1.0 };
    if part <= 0.333 {
        RED
    } else if part <= 0.666 {
        ORANGE
    } else {
        GREEN
    }
}

pub(super) fn ago(at: Instant) -> String {
    let secs = at.elapsed().as_secs();
    if secs < 60 {
        trf!("modmsg.logout_spots.ago_seconds", secs)
    } else if secs < 3600 {
        trf!("modmsg.logout_spots.ago_minutes", secs / 60)
    } else {
        trf!("modmsg.logout_spots.ago_hours", secs / 3600)
    }
}

fn draw() {
    let s = store();
    let full = s.flag(setting::FULL_HEIGHT);
    let through = s.flag(setting::THROUGH_WALLS);
    let scale = s.num(setting::SCALE);
    let (nodes, labels) = with(|st| {
        st.dirty = false;
        st.published = st.now;
        let mut nodes = Vec::new();
        let mut labels = Vec::new();
        let (Some(address), Some(dimension)) = (&st.address, &st.dimension) else {
            return (nodes, labels);
        };
        for spot in st.spots.get(address).into_iter().flatten() {
            if &spot.dimension != dimension {
                continue;
            }
            let seen = &spot.seen;
            let [x, y, z] = seen.feet;
            let half = f64::from(seen.size[0]) / 2.0;
            let height = f64::from(seen.size[1]);
            let top = if full { height } else { FLAT_HEIGHT };
            nodes.push(Node::boxed(
                [x - half, y, z - half],
                [x + half, y + top, z + half],
                BOX_ARGB,
                through,
            ));
            let sub = match seen.health {
                Some(h) => trf!("modmsg.logout_spots.health", h.round() as i32, ago(spot.at)),
                None => ago(spot.at),
            };
            labels.push(Label {
                pos: [x, y + height + 0.5, z],
                text: Arc::from(
                    alias(Place::Tags, &seen.name)
                        .as_deref()
                        .unwrap_or(&seen.name),
                ),
                sub: Arc::from(sub),
                focus: Arc::from(""),
                distance: true,
                argb: health_argb(seen.health, seen.max_health),
                scale,
                range: 0.0,
                lift: 0.0,
            });
        }
        (nodes, labels)
    });
    world_draw::set(OWNER, nodes);
    world_draw::set_labels(OWNER, labels);
}
