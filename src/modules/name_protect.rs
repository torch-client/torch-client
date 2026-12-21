use std::borrow::Cow;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use bevy::platform::collections::HashMap;

use super::registry::{Id, name_protect as setting};
use super::{friends, store};
use crate::session::{ChatEntry, SharedMutex};
use crate::text::Span;
use crate::text::events::Hover;

const FALLBACK: &str = "Player";

const OTHER_LEN: Range<usize> = 3..17;

#[derive(Clone, Copy)]
pub enum Place {
    Chat,
    Tab,
    Tags,
    Screen,
}

#[derive(Clone, PartialEq)]
struct Config {
    own: String,
    alias: String,
    others: Option<String>,
    numbered: bool,
    skip_friends: bool,
    places: [bool; 4],
}

fn config() -> Option<Config> {
    let s = store();
    if !s.enabled(Id::NameProtect) {
        return None;
    }
    let name = |text: String| match text.trim() {
        "" => FALLBACK.to_owned(),
        t => t.to_owned(),
    };
    Some(Config {
        own: crate::client::bot::username(),
        alias: name(s.text(setting::NAME)),
        others: s
            .flag(setting::OTHERS)
            .then(|| name(s.text(setting::OTHER_NAME))),
        numbered: s.flag(setting::NUMBERED),
        skip_friends: s.flag(setting::SKIP_FRIENDS),
        places: [
            s.flag(setting::CHAT),
            s.flag(setting::TAB_LIST),
            s.flag(setting::NAMETAGS),
            s.flag(setting::SCREEN),
        ],
    })
}

#[derive(Default)]
struct State {
    config: Option<Config>,
    published: bool,
    numbers: HashMap<String, u32>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

static LIVE: AtomicBool = AtomicBool::new(false);

fn state() -> MutexGuard<'static, State> {
    let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
    if s.config.is_none() {
        s.config = config();
        s.published = false;
        LIVE.store(true, Relaxed);
    }
    s
}

fn with<R>(place: Place, f: impl FnOnce(&Rules) -> R) -> Option<R> {
    if !store().enabled(Id::NameProtect) {
        return None;
    }
    let s = state();
    let config = s.config.as_ref().filter(|c| c.places[place as usize])?;
    Some(f(&Rules {
        config,
        numbers: &s.numbers,
    }))
}

pub fn tick(shared: &SharedMutex) {
    if !store().enabled(Id::NameProtect) && !LIVE.load(Relaxed) {
        return;
    }
    let now = config();
    {
        let mut s = STATE.lock().unwrap_or_else(PoisonError::into_inner);
        if s.published && s.config == now {
            return;
        }
        LIVE.store(now.is_some(), Relaxed);
        s.config = now;
        s.published = true;
    }
    crate::client::tablist::republish(shared);
    crate::client::bossbar::republish(shared);
}

pub fn online<S: AsRef<str>>(names: &[S]) {
    if !store().enabled(Id::NameProtect) {
        return;
    }
    let mut guard = state();
    let s = &mut *guard;
    let Some(config) = s.config.as_ref().filter(|c| c.others.is_some()) else {
        return;
    };
    for name in names {
        let name = core(name.as_ref());
        if !OTHER_LEN.contains(&name.len())
            || !name.bytes().all(in_name)
            || name.eq_ignore_ascii_case(core(&config.own))
        {
            continue;
        }
        let next = s.numbers.len() as u32 + 1;
        s.numbers.entry(name.to_ascii_lowercase()).or_insert(next);
    }
}

pub fn reset() {
    STATE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .numbers
        .clear();
}

pub fn alias(place: Place, name: &str) -> Option<String> {
    with(place, |r| r.name(name).map(Cow::into_owned)).flatten()
}

pub fn protect(place: Place, mut spans: Vec<Span>) -> Vec<Span> {
    with(place, |r| r.replace(&mut spans));
    spans
}

pub fn chat(entry: &mut ChatEntry) {
    with(Place::Chat, |r| {
        r.replace(&mut entry.spans);
        if let Some(original) = &mut entry.original {
            let mut spans = vec![Span::new(std::mem::take(original))];
            r.replace(&mut spans);
            *original = spans.into_iter().map(|s| s.text).collect();
        }
        if let Some(events) = &mut entry.events
            && events
                .iter()
                .any(|e| matches!(e.hover, Some(Hover::Lines(_))))
        {
            let mut table = events.to_vec();
            for event in &mut table {
                if let Some(Hover::Lines(lines)) = &mut event.hover {
                    lines.iter_mut().for_each(|line| r.replace(line));
                }
            }
            *events = Arc::from(table);
        }
    });
}

fn in_name(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn core(name: &str) -> &str {
    name.trim_matches(|c: char| !c.is_ascii() || !in_name(c as u8))
}

struct Rules<'a> {
    config: &'a Config,
    numbers: &'a HashMap<String, u32>,
}

impl Rules<'_> {
    fn name(&self, name: &str) -> Option<Cow<'_, str>> {
        if name.eq_ignore_ascii_case(&self.config.own) {
            return Some(Cow::Borrowed(&self.config.alias));
        }
        self.word(core(name))
    }

    fn word(&self, word: &str) -> Option<Cow<'_, str>> {
        let c = self.config;
        if !word.is_empty() && word.eq_ignore_ascii_case(core(&c.own)) {
            return Some(Cow::Borrowed(&c.alias));
        }
        let other = c.others.as_deref()?;
        if !OTHER_LEN.contains(&word.len()) {
            return None;
        }
        let mut lower = [0u8; OTHER_LEN.end];
        let lower = &mut lower[..word.len()];
        lower.copy_from_slice(word.as_bytes());
        lower.make_ascii_lowercase();
        let number = self.numbers.get(std::str::from_utf8(lower).ok()?)?;
        if c.skip_friends && friends::is_friend(word) {
            return None;
        }
        Some(if c.numbered {
            Cow::Owned(format!("{other}{number}"))
        } else {
            Cow::Borrowed(other)
        })
    }

    fn replace(&self, spans: &mut Vec<Span>) {
        let found = {
            let whole: Cow<str> = match spans.as_slice() {
                [] => return,
                [one] => Cow::Borrowed(&one.text),
                many => Cow::Owned(many.iter().map(|s| s.text.as_str()).collect()),
            };
            self.find(&whole, spans)
        };
        if found.is_empty() {
            return;
        }
        let mut at = 0;
        for span in spans.iter_mut() {
            let (start, end) = (at, at + span.text.len());
            at = end;
            let mut text = String::with_capacity(span.text.len());
            let mut kept = start;
            for (range, alias) in found.iter().filter(|(r, _)| r.start < end && r.end > start) {
                if range.start >= start {
                    text.push_str(&span.text[kept - start..range.start - start]);
                    text.push_str(alias);
                }
                kept = range.end.min(end);
            }
            text.push_str(&span.text[kept - start..]);
            span.text = text;
        }
        spans.retain(|s| !s.text.is_empty());
    }

    fn find(&self, text: &str, spans: &[Span]) -> Vec<(Range<usize>, Cow<'_, str>)> {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if !in_name(bytes[i]) {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && in_name(bytes[i]) {
                i += 1;
            }
            if let Some(alias) = self.word(&text[start..i]) {
                out.push((start..i, alias));
                continue;
            }
            if spans.len() == 1 {
                continue;
            }
            let mut at = 0;
            for span in spans {
                let (from, to) = (at.max(start), (at + span.text.len()).min(i));
                at += span.text.len();
                if from < to
                    && to - from < i - start
                    && let Some(alias) = self.word(&text[from..to])
                {
                    out.push((from..to, alias));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(others: bool, spans: &[&str]) -> Vec<String> {
        let config = Config {
            own: "Steve".into(),
            alias: "Me".into(),
            others: others.then(|| "Player".into()),
            numbered: true,
            skip_friends: false,
            places: [true; 4],
        };
        let numbers = [("alex".to_owned(), 1), ("notch".to_owned(), 2)]
            .into_iter()
            .collect();
        let mut spans: Vec<Span> = spans.iter().map(|s| Span::new(*s)).collect();
        Rules {
            config: &config,
            numbers: &numbers,
        }
        .replace(&mut spans);
        spans.into_iter().map(|s| s.text).collect()
    }

    #[test]
    fn own_name_is_replaced_as_a_whole_word_in_any_case() {
        assert_eq!(
            run(false, &["<Steve> hi steve, not Steven"]),
            ["<Me> hi Me, not Steven"]
        );
    }

    #[test]
    fn others_only_with_the_switch() {
        assert_eq!(run(false, &["Alex hit Steve"]), ["Alex hit Me"]);
        assert_eq!(
            run(true, &["Alex hit Steve and Notch"]),
            ["Player1 hit Me and Player2"]
        );
    }

    #[test]
    fn a_name_split_over_spans_goes_into_the_first() {
        assert_eq!(run(false, &["<S", "te", "ve> hi"]), ["<Me", "> hi"]);
    }

    #[test]
    fn a_rank_against_a_name_is_kept() {
        assert_eq!(run(false, &["VIP", "Steve", ": é"]), ["VIP", "Me", ": é"]);
    }
}
