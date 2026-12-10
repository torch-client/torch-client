use std::collections::{HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};

use azalea::player::GameProfileComponent;
use azalea_registry::builtin::EntityKind;

use super::registry::{Id, message_aura as setting};
use super::{Edge, MS_PER_TICK, Phase, store};
use crate::session::SharedMutex;

const QUEUE_CAP: usize = 256;

static EDGE: Edge = Edge::new(Id::MessageAura);

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

#[derive(Default)]
struct State {
    countdown: u32,
    seen: HashSet<String>,
    queued: HashSet<String>,
    queue: VecDeque<String>,
}

pub(crate) fn disconnected() {
    *STATE.lock().unwrap() = State::default();
}

pub fn tick(bot: &azalea::Client, shared: &SharedMutex) {
    let s = store();
    let mut st = STATE.lock().unwrap();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            *st = State::default();
            return;
        }
        Phase::Started => *st = State::default(),
        Phase::Running => {}
    }

    let command = s.text(setting::COMMAND);
    let command = command.trim().trim_start_matches('/').trim();
    let message = s.text(setting::MESSAGE);
    let message = message.trim();
    if command.is_empty() || message.is_empty() {
        *st = State::default();
        return;
    }

    let mut here: Vec<String> = Vec::new();
    super::nearby::each(bot, |e| {
        if e.kind != EntityKind::Player {
            return;
        }
        if let Some(profile) = e.world.get::<GameProfileComponent>(e.entity) {
            here.push(profile.0.name.clone());
        }
    });

    let me = crate::client::bot::username().to_lowercase();
    let skip_friends = s.flag(setting::SKIP_FRIENDS);
    let once = s.flag(setting::ONCE);
    let mut shared = shared.lock().unwrap();
    let session = &mut shared.session;

    let mut now: HashSet<String> = HashSet::with_capacity(here.len());
    for name in here {
        let key = name.to_lowercase();
        if key == me || !super::friends::valid_name(&name) || !now.insert(key.clone()) {
            continue;
        }
        if st.seen.contains(&key) {
            continue;
        }
        if !session
            .player_names
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&name))
        {
            now.remove(&key);
            continue;
        }
        if (skip_friends && super::friends::is_friend(&name))
            || (once && st.queued.contains(&key))
            || st.queue.iter().any(|q| q.eq_ignore_ascii_case(&name))
            || st.queue.len() >= QUEUE_CAP
        {
            continue;
        }
        st.queued.insert(key);
        st.queue.push_back(name);
    }
    st.seen = now;

    if st.countdown > 0 {
        st.countdown -= 1;
        return;
    }
    let Some(name) = st.queue.pop_front() else {
        return;
    };
    session
        .outgoing_chat
        .push(format!("/{command} {name} {message}"));
    st.countdown = ((s.num(setting::DELAY) * 1000.0 / MS_PER_TICK).round() as u32).max(1);
}
