use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex};

use super::registry::{Id, mass_tpa as setting, options};
use super::{Edge, Phase, roll, store};
use crate::platform::time::Instant;
use crate::session::SharedMutex;

options! {
    pub enum TpaSource {
        Auto = "Auto",
        Completion = "Completion",
        Tablist = "Tablist",
        Custom = "Custom",
    }
}

const COMPLETION_WAIT: u32 = 40;

static EDGE: Edge = Edge::new(Id::MassTpa);

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::default()));

#[derive(Default)]
struct State {
    countdown: u32,
    sent: HashSet<String>,
    recent: HashMap<String, Instant>,
    present: Option<HashSet<String>>,
    asking: Option<(u32, u32)>,
    completions: Option<Vec<String>>,
}

pub fn tick(shared: &SharedMutex) {
    let s = store();
    let mut st = STATE.lock().unwrap();
    if CLEAR.swap(false, Relaxed) {
        st.recent.clear();
        st.sent.clear();
    }
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            st.asking = None;
            st.completions = None;
            return;
        }
        Phase::Started => {
            st.countdown = 0;
            st.sent.clear();
            st.present = None;
            st.asking = None;
            st.completions = None;
        }
        Phase::Running => {}
    }
    if st.countdown > 0 {
        st.countdown -= 1;
        return;
    }

    let command = s.text(setting::COMMAND);
    let command = command.trim().trim_start_matches('/').trim();
    if command.is_empty() {
        return;
    }
    let mode = s.choice(setting::MODE);

    let mut shared = shared.lock().unwrap();
    let session = &mut shared.session;

    if matches!(mode, TpaSource::Auto | TpaSource::Completion) && st.completions.is_none() {
        match st.asking {
            None => {
                if session.suggestion_request.is_none() {
                    let id = crate::play::commands::next_request_id();
                    session.suggestion_request = Some((id, format!("/{command} ")));
                    st.asking = Some((id, 0));
                }
                return;
            }
            Some((id, waited)) => {
                if session
                    .suggestion_reply
                    .as_ref()
                    .is_some_and(|(r, _)| *r == id)
                {
                    let (_, reply) = session.suggestion_reply.take().unwrap();
                    let names = reply
                        .list
                        .into_iter()
                        .map(|s| s.text)
                        .filter(|t| super::friends::valid_name(t))
                        .collect();
                    st.completions = Some(names);
                    st.asking = None;
                } else if waited < COMPLETION_WAIT {
                    st.asking = Some((id, waited + 1));
                    return;
                } else {
                    st.completions = Some(Vec::new());
                    st.asking = None;
                }
            }
        }
    }

    let names: Vec<String> = match mode {
        TpaSource::Custom => s
            .text(setting::CUSTOM)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect(),
        TpaSource::Tablist => session.player_names.clone(),
        TpaSource::Completion => st.completions.take().unwrap_or_default(),
        TpaSource::Auto => match st.completions.take() {
            Some(c) if !c.is_empty() => c,
            _ => session.player_names.clone(),
        },
    };

    let me = crate::client::bot::username().to_lowercase();
    let skip_friends = s.flag(setting::SKIP_FRIENDS);
    let only_new = s.flag(setting::ONLY_NEW) && mode != TpaSource::Custom;
    let remember = s
        .flag(setting::REMEMBER)
        .then(|| std::time::Duration::from_secs_f32(s.num(setting::REMEMBER_TIME).max(0.0)));
    match remember {
        Some(keep) => st.recent.retain(|_, at| at.elapsed() < keep),
        None => st.recent.clear(),
    }
    if only_new && st.present.is_none() {
        let mut present: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
        present.extend(session.player_names.iter().map(|n| n.to_lowercase()));
        st.present = Some(present);
        st.countdown = delay(s);
        return;
    }

    let candidates: Vec<&String> = names
        .iter()
        .filter(|n| {
            let key = n.to_lowercase();
            key != me
                && !(skip_friends && super::friends::is_friend(n))
                && !st.sent.contains(&key)
                && !st.recent.contains_key(&key)
                && !(only_new && st.present.as_ref().is_some_and(|p| p.contains(&key)))
        })
        .collect();

    let Some(&name) = (if s.flag(setting::RANDOM) && !candidates.is_empty() {
        let i = (roll(0.0, candidates.len() as f32) as usize).min(candidates.len() - 1);
        candidates.get(i)
    } else {
        candidates.first()
    }) else {
        st.countdown = delay(s);
        if s.flag(setting::LOOP) {
            st.sent.clear();
        } else if !only_new {
            let done = crate::lang::tr!("modmsg.mass_tpa.done");
            super::chat_math::show_local_colored(session, done, crate::text::GRAY);
            s.set_enabled(Id::MassTpa, false);
        }
        return;
    };

    let key = name.to_lowercase();
    session.outgoing_chat.push(format!("/{command} {name}"));
    st.sent.insert(key.clone());
    if remember.is_some() {
        st.recent.insert(key, Instant::now());
    }
    st.countdown = delay(s);
}

fn delay(s: &super::Store) -> u32 {
    ((s.num(setting::DELAY) * 1000.0 / super::MS_PER_TICK).round() as u32).max(1)
}

static CLEAR: AtomicBool = AtomicBool::new(false);

pub fn button(key: &str) {
    if key == "clear_recents" {
        CLEAR.store(true, Relaxed);
    }
}
