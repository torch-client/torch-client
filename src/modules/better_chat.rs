use std::sync::Arc;

use super::registry::{Id, better_chat as setting};
use super::store;
use crate::client::bot::username;
use crate::play::dialog::Click;
use crate::session::{ChatEntry, ChatFrom};
use crate::text::Span;
use crate::text::events::{Events, Hover};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stamp {
    Minutes,
    Seconds,
}

impl Stamp {
    pub fn text(self, local: i64) -> String {
        let t = local.rem_euclid(86_400);
        let (h, m, s) = (t / 3600, t / 60 % 60, t % 60);
        match self {
            Stamp::Minutes => format!("[{h:02}:{m:02}] "),
            Stamp::Seconds => format!("[{h:02}:{m:02}:{s:02}] "),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opts {
    pub depth: usize,
    pub stamp: Option<Stamp>,
    pub extra: usize,
    pub keep_history: bool,
    pub anti_clear: bool,
    pub filter: bool,
    pub mentions: bool,
    pub mention_sound: bool,
}

impl Opts {
    pub const OFF: Opts = Opts {
        depth: 0,
        stamp: None,
        extra: 0,
        keep_history: false,
        anti_clear: false,
        filter: false,
        mentions: false,
        mention_sound: false,
    };

    pub fn now() -> Opts {
        let s = store();
        if !s.enabled(Id::BetterChat) {
            return Opts::OFF;
        }
        let whole = |h| s.num(h).round() as usize;
        Opts {
            depth: if s.flag(setting::COMPACT) {
                whole(setting::DEPTH)
            } else {
                0
            },
            stamp: s.flag(setting::TIMESTAMPS).then(|| {
                if s.flag(setting::SECONDS) {
                    Stamp::Seconds
                } else {
                    Stamp::Minutes
                }
            }),
            extra: if s.flag(setting::LONGER_HISTORY) {
                whole(setting::EXTRA_LINES)
            } else {
                0
            },
            keep_history: s.flag(setting::KEEP_HISTORY),
            anti_clear: s.flag(setting::ANTI_CLEAR),
            filter: s.flag(setting::FILTER),
            mentions: s.flag(setting::MENTIONS),
            mention_sound: s.flag(setting::MENTIONS) && s.flag(setting::MENTION_SOUND),
        }
    }
}

fn plain(spans: &[Span]) -> String {
    spans.iter().map(|s| s.text.as_str()).collect()
}

fn fold(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

fn draws(c: char, span: &Span) -> bool {
    !c.is_whitespace() || (c != '\n' && (span.style.strikethrough || span.style.underline))
}

pub fn blank(spans: &[Span]) -> bool {
    !spans.iter().any(|s| s.text.chars().any(|c| draws(c, s)))
}

pub fn worded(spans: &[Span]) -> bool {
    spans.iter().any(|s| s.text.contains(char::is_alphanumeric))
}

pub fn squeeze(spans: Vec<Span>) -> Vec<Span> {
    if !spans.iter().any(|s| s.text.contains('\n')) {
        return spans;
    }
    let mut cut = vec![false; spans.iter().map(|s| s.text.len()).sum()];
    let mut from = 0;
    let mut line_blank = true;
    let mut after_blank = false;
    let mut at = 0;
    for span in &spans {
        for (i, c) in span.text.char_indices() {
            if c == '\n' {
                if line_blank && after_blank {
                    cut[from..at + i].fill(true);
                }
                after_blank = line_blank;
                line_blank = true;
                from = at + i;
            } else if draws(c, span) {
                line_blank = false;
            }
        }
        at += span.text.len();
    }
    if line_blank && after_blank {
        cut[from..].fill(true);
    }
    super::special::cut_spans(spans, &cut)
}

#[derive(Default)]
pub struct Filter {
    source: String,
    entries: Vec<Vec<String>>,
}

impl Filter {
    pub fn refresh(&mut self) {
        let text = store().text(setting::FILTER_WORDS);
        if text != self.source {
            *self = Filter::parse(text);
        }
    }

    pub fn parse(source: String) -> Filter {
        let pieces = |line: &str| -> Vec<String> {
            line.trim()
                .split('*')
                .filter(|p| !p.is_empty())
                .map(fold)
                .collect()
        };
        let entries = source
            .lines()
            .map(pieces)
            .filter(|e| e.iter().any(|p| !p.trim().is_empty()))
            .collect();
        Filter { source, entries }
    }

    pub fn hides(&self, spans: &[Span]) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        let text = fold(&plain(spans));
        self.entries.iter().any(|pieces| {
            let mut rest = text.as_str();
            pieces.iter().all(|p| match rest.find(p.as_str()) {
                Some(i) => {
                    rest = &rest[i + p.len()..];
                    true
                }
                None => false,
            })
        })
    }
}

pub fn mark_mentions(entries: &mut [ChatEntry]) {
    if entries.is_empty() || !Opts::now().mentions {
        return;
    }
    let mention = Mention::new(&store().text(setting::MENTION_TEXT), &username());
    for e in entries {
        e.mention = mention.hits(e.from, &plain(&e.spans));
    }
}

struct Mention {
    own: String,
    needle: String,
}

impl Mention {
    fn new(stored: &str, own: &str) -> Mention {
        let typed = stored.trim();
        Mention {
            own: fold(own),
            needle: fold(if typed.is_empty() { own } else { typed }),
        }
    }

    fn hits(&self, from: ChatFrom, text: &str) -> bool {
        if from != ChatFrom::Server {
            return false;
        }
        let text = fold(text);
        !says(&text, &self.own) && has_word(&text, &self.needle)
    }
}

pub fn ding() {
    #[cfg(feature = "audio")]
    {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let now = crate::platform::time::epoch_ms();
        if now >= NEXT.load(Relaxed) {
            NEXT.store(now + 1000, Relaxed);
            crate::audio::play(
                "entity.experience_orb.pickup",
                crate::audio::SoundCategory::Ui,
                0.5,
                1.5,
            );
        }
    }
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn has_word(text: &str, needle: &str) -> bool {
    let Some(first) = needle.chars().next() else {
        return false;
    };
    let mut from = 0;
    while let Some(i) = text[from..].find(needle) {
        let at = from + i;
        if !text[..at].ends_with(in_word) && !text[at + needle.len()..].starts_with(in_word) {
            return true;
        }
        from = at + first.len_utf8();
    }
    false
}

fn says(text: &str, own: &str) -> bool {
    if own.is_empty() {
        return false;
    }
    let start = text.trim_start_matches(|c: char| !in_word(c));
    if start
        .strip_prefix(own)
        .is_some_and(|rest| !rest.starts_with(in_word))
    {
        return true;
    }
    let head = text.char_indices().find(|&(i, c)| {
        matches!(c, ':' | '>' | '»')
            && !text[i + c.len_utf8()..].starts_with(|n: char| !n.is_whitespace())
    });
    head.is_some_and(|(i, _)| {
        let head = text[..i].trim_end_matches(|c: char| !in_word(c));
        head.strip_suffix(own)
            .is_some_and(|rest| !rest.ends_with(in_word))
    })
}

#[cfg(feature = "click_gui")]
pub fn followed_name(slot: usize) -> Option<String> {
    let follows = slot == setting::MENTION_TEXT.0 as usize
        && store().with_text(slot, |t| t.trim().is_empty());
    follows.then(shown_name)
}

#[cfg(feature = "click_gui")]
fn shown_name() -> String {
    use super::name_protect::{Place, alias};
    let real = username();
    alias(Place::Chat, &real).unwrap_or(real)
}

#[cfg(feature = "click_gui")]
pub fn to_store(slot: usize, typed: &str) -> &str {
    if slot != setting::MENTION_TEXT.0 as usize {
        return typed;
    }
    unless_own(typed, &[username(), shown_name()])
}

#[cfg(feature = "click_gui")]
fn unless_own<'a>(typed: &'a str, names: &[String]) -> &'a str {
    if names.iter().any(|n| n == typed) {
        ""
    } else {
        typed
    }
}

pub fn carry_over(events: &Events) -> Events {
    let table = events.as_ref()?;
    let mut table = table.to_vec();
    for e in &mut table {
        if !matches!(
            e.click,
            Some(Click::OpenUrl(_) | Click::CopyToClipboard(_) | Click::SuggestCommand(_))
        ) {
            e.click = None;
        }
        if matches!(e.hover, Some(Hover::Item(_))) {
            e.hover = None;
        }
    }
    Some(Arc::from(table))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::Style;
    use crate::text::events::SpanEvent;

    #[test]
    fn stamp_reads_the_time_of_day() {
        let t = 86_400 + 14 * 3600 + 5 * 60 + 9;
        assert_eq!(Stamp::Minutes.text(t), "[14:05] ");
        assert_eq!(Stamp::Seconds.text(t), "[14:05:09] ");
        assert_eq!(Stamp::Seconds.text(-1), "[23:59:59] ");
    }

    #[test]
    fn blank_is_nothing_drawn() {
        assert!(blank(&[]));
        assert!(blank(&[Span::new(" \n "), Span::new("\n")]));
        assert!(!blank(&[Span::new(" "), Span::new("a")]));
        let rule = Style {
            strikethrough: true,
            ..Style::default()
        };
        assert!(!blank(&[Span {
            text: "     ".into(),
            style: rule
        }]));
        assert!(blank(&[Span {
            text: "\n".into(),
            style: rule
        }]));
    }

    #[test]
    fn squeeze_keeps_one_blank_line() {
        let squeezed = |t: &str| plain(&squeeze(vec![Span::new(t)]));
        assert_eq!(squeezed("a\nb"), "a\nb");
        assert_eq!(squeezed("a\n\nb"), "a\n\nb");
        assert_eq!(squeezed("a\n\n \n\nb"), "a\n\nb");
        assert_eq!(squeezed("\n\n\nb"), "\nb");
        assert_eq!(squeezed("a\n\n\n"), "a\n");
        assert_eq!(squeezed("\n\n\n"), "");
    }

    #[test]
    fn squeeze_across_spans_keeps_styles() {
        let link = Style {
            event: 2,
            bold: true,
            ..Style::default()
        };
        let spans = vec![
            Span::new("a\n"),
            Span {
                text: "\n\n".into(),
                style: Style::colored(0xFF0000),
            },
            Span {
                text: "\nb".into(),
                style: link,
            },
        ];
        let out = squeeze(spans);
        assert_eq!(plain(&out), "a\n\nb");
        assert_eq!(
            out.last().unwrap(),
            &Span {
                text: "\nb".into(),
                style: link
            }
        );
    }

    #[test]
    fn filter_entries_match_anywhere() {
        let f = Filter::parse("buy*now\r\n\n  Free Rank  \n*\n* *".into());
        assert_eq!(f.entries.len(), 2);
        let hides = |t: &str| f.hides(&[Span::new(t)]);
        assert!(hides("<x> BUY it all NOW!"));
        assert!(hides("buynow"));
        assert!(!hides("now you buy"));
        assert!(hides("get a free rank"));
        assert!(!hides("free"));
        assert!(f.hides(&[Span::new("free r"), Span::colored("ank", 0xFF0000)]));
        assert!(!Filter::parse(String::new()).hides(&[Span::new("x")]));
    }

    #[test]
    fn mentions_are_whole_words() {
        let m = Mention::new("", "Sam");
        let hits = |t: &str| m.hits(ChatFrom::Server, t);
        assert!(hits("<Bob> hi SAM!"));
        assert!(hits("<Bob> same, sam"));
        assert!(!hits("<Bob> the same"));
        assert!(!hits("<Bob> sam_2"));
        assert!(!m.hits(ChatFrom::Client, "hi sam"));
        assert!(!m.hits(ChatFrom::Quiet, "Bob was slain by Sam"));
    }

    #[test]
    fn own_messages_are_not_mentions() {
        let m = Mention::new("", "Steve");
        let hits = |t: &str| m.hits(ChatFrom::Server, t);
        assert!(!hits("<Steve> I am Steve"));
        assert!(!hits("[VIP] Steve: steve here"));
        assert!(!hits("[12:05] [VIP] Steve » steve here"));
        assert!(!hits("[Steve -> Bob] hi from Steve"));
        assert!(hits("[Bob -> Steve] hi"));
        assert!(hits("[VIP] Bob: Steve: look"));
        assert!(hits("Bob: hi Steve"));
        let typed = Mention::new("diamonds", "Steve");
        assert!(!typed.hits(ChatFrom::Server, "<Steve> diamonds!"));
        assert!(typed.hits(ChatFrom::Server, "<Bob> diamonds!"));
    }

    #[test]
    fn mention_text_follows_until_typed() {
        assert_eq!(Mention::new("", "Steve").needle, "steve");
        assert_eq!(Mention::new("", "Alex").needle, "alex");
        assert_eq!(Mention::new("  ", "Alex").needle, "alex");
        let m = Mention::new(" the base! ", "Alex");
        assert_eq!(m.needle, "the base!");
        assert!(m.hits(ChatFrom::Server, "<Bob> raid The Base! now"));
        assert!(!m.hits(ChatFrom::Server, "<Bob> hi Alex"));
    }

    #[cfg(feature = "click_gui")]
    #[test]
    fn own_name_saves_as_nothing() {
        let names = ["Steve".to_string(), "Me".to_string()];
        assert_eq!(unless_own("Steve", &names), "");
        assert_eq!(unless_own("Me", &names), "");
        assert_eq!(unless_own("", &names), "");
        assert_eq!(unless_own("Stev", &names), "Stev");
        assert_eq!(
            to_store(setting::FILTER_WORDS.0 as usize, &username()),
            username()
        );
        assert_eq!(to_store(setting::MENTION_TEXT.0 as usize, &username()), "");
    }

    #[test]
    fn carried_events_cannot_reach_a_server() {
        let event = |click| SpanEvent {
            click: Some(click),
            hover: None,
            insertion: None,
        };
        let events: Events = Some(Arc::from(vec![
            event(Click::RunCommand("/home".into())),
            event(Click::OpenUrl("https://example.com".into())),
            event(Click::Custom {
                id: "a:b".into(),
                payload: None,
            }),
        ]));
        let kept = carry_over(&events).unwrap();
        assert_eq!(kept.len(), 3);
        assert!(kept[0].click.is_none() && kept[2].click.is_none());
        assert_eq!(
            kept[1].click,
            Some(Click::OpenUrl("https://example.com".into()))
        );
        assert!(carry_over(&None).is_none());
    }
}
