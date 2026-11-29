#![cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "compiled off Android only for its unit tests")
)]

use super::keyboard::{Field, Kind, Nav, Typed};

const UNCLAIMED_PUMPS: u8 = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Raw = 0,
    Plain = 1,
    Prose = 2,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Op {
    Apply {
        epoch: u32,
        mode: Mode,
        multiline: bool,
        max_len: usize,
        content: Option<(String, usize, usize)>,
        raise: bool,
    },
    Hide {
        epoch: u32,
    },
}

#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct State {
    text: String,
    anchor: usize,
    cursor: usize,
}

impl State {
    fn new(text: &str, anchor: usize, cursor: usize) -> Self {
        Self {
            text: text.to_owned(),
            anchor,
            cursor,
        }
    }

    fn same(&self, text: &str, anchor: usize, cursor: usize) -> bool {
        self.text == text && self.anchor == anchor && self.cursor == cursor
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sent {
    Nothing,
    Hidden,
    Shown,
}

pub(crate) struct Mirror {
    owner: Option<Field>,
    epoch: u32,
    since: u32,
    held: State,
    held_valid: bool,
    sent: Sent,
    send_content: bool,
    send_setup: bool,
    raise: bool,
    hide: bool,
    editor: bool,
    pending: Option<State>,
    enter: bool,
    held_enter: bool,
    tab: Option<bool>,
    escape: bool,
    up: bool,
    down: bool,
    page_up: bool,
    page_down: bool,
    typed: Vec<Typed>,
    unclaimed: u8,
    failed: bool,
}

impl Mirror {
    pub(crate) const fn new() -> Self {
        Self {
            owner: None,
            epoch: 0,
            since: 0,
            held: State {
                text: String::new(),
                anchor: 0,
                cursor: 0,
            },
            held_valid: false,
            sent: Sent::Nothing,
            send_content: false,
            send_setup: false,
            raise: false,
            hide: false,
            editor: true,
            pending: None,
            enter: false,
            held_enter: false,
            tab: None,
            escape: false,
            up: false,
            down: false,
            page_up: false,
            page_down: false,
            typed: Vec::new(),
            unclaimed: 0,
            failed: false,
        }
    }

    pub(crate) fn owner(&self) -> Option<Field> {
        self.owner
    }

    pub(crate) fn generation(&self) -> u32 {
        self.epoch
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn set_failed(&mut self) -> bool {
        !std::mem::replace(&mut self.failed, true)
    }

    fn bump(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
    }

    fn mode(&self) -> Mode {
        match self.owner {
            Some(field) if self.editor => match field.kind {
                Kind::Prose => Mode::Prose,
                Kind::Plain => Mode::Plain,
                Kind::Raw => Mode::Raw,
            },
            _ => Mode::Raw,
        }
    }

    fn adopt(&mut self, field: Field, text: &str, anchor: usize, cursor: usize) {
        let new_owner = self.owner.map(|f| f.id) != Some(field.id);
        let setup = self.owner != Some(field);
        self.owner = Some(field);
        if self.mode() == Mode::Raw {
            self.held_valid = false;
            self.pending = None;
            if new_owner {
                self.bump();
            }
            if setup {
                self.send_setup = true;
            }
        } else if new_owner || !self.held_valid || !self.held.same(text, anchor, cursor) {
            self.bump();
            self.held = State::new(text, anchor, cursor);
            self.held_valid = true;
            self.pending = None;
            self.send_content = true;
        } else if setup {
            self.send_setup = true;
        }
        if new_owner {
            self.since = self.epoch;
        }
    }

    pub(crate) fn show(&mut self, field: Field, text: &str, anchor: usize, cursor: usize) {
        self.adopt(field, text, anchor, cursor);
        self.raise = true;
        self.hide = false;
        self.unclaimed = 0;
    }

    pub(crate) fn reconcile(&mut self, field: Field, text: &str, anchor: usize, cursor: usize) {
        if self.owner.map(|f| f.id) == Some(field.id) {
            self.adopt(field, text, anchor, cursor);
        }
    }

    pub(crate) fn release(&mut self, id: u32) -> bool {
        if self.owner.map(|f| f.id) == Some(id) {
            self.hide();
            true
        } else {
            false
        }
    }

    pub(crate) fn hide(&mut self) {
        self.owner = None;
        self.bump();
        self.since = self.epoch;
        self.held = State::default();
        self.held_valid = false;
        self.pending = None;
        self.clear_latches();
        self.send_content = false;
        self.send_setup = false;
        self.raise = false;
        self.hide = true;
        self.unclaimed = 0;
    }

    fn clear_latches(&mut self) {
        self.enter = false;
        self.held_enter = false;
        self.tab = None;
        self.escape = false;
        self.up = false;
        self.down = false;
        self.page_up = false;
        self.page_down = false;
        self.typed.clear();
    }

    pub(crate) fn reassert(&mut self) {
        if self.owner.is_some() {
            self.raise = true;
        }
    }

    pub(crate) fn claim(&mut self) {
        self.unclaimed = 0;
    }

    pub(crate) fn poll(&mut self, id: u32) -> Option<(String, usize, usize)> {
        if self.owner.map(|f| f.id) != Some(id) || self.mode() == Mode::Raw {
            return None;
        }
        let edit = self.pending.take()?;
        self.held = edit.clone();
        self.held_valid = true;
        Some((edit.text, edit.cursor, edit.anchor))
    }

    pub(crate) fn begin_pump(&mut self, editor: bool) -> Option<Op> {
        if std::mem::take(&mut self.held_enter) {
            self.enter = true;
        }
        if editor != self.editor {
            let was = self.mode();
            self.editor = editor;
            let now = self.mode();
            if self.owner.is_some() && now != was {
                if now == Mode::Raw {
                    self.held_valid = false;
                    self.pending = None;
                    self.send_setup = true;
                } else {
                    self.held_valid = false;
                    self.send_setup = false;
                    self.send_content = false;
                }
            }
        }
        self.unclaimed = self.unclaimed.saturating_add(1);
        if self.owner.is_some() && self.unclaimed >= UNCLAIMED_PUMPS {
            self.hide();
        }

        if let Some(field) = self.owner {
            let content = std::mem::take(&mut self.send_content);
            let setup = std::mem::take(&mut self.send_setup);
            let raise = std::mem::take(&mut self.raise);
            if !content && !setup && !raise {
                return None;
            }
            self.hide = false;
            self.sent = Sent::Shown;
            let mode = self.mode();
            let content = (content && mode != Mode::Raw).then(|| {
                let text = &self.held.text;
                (
                    text.clone(),
                    char_to_units(text, self.held.anchor),
                    char_to_units(text, self.held.cursor),
                )
            });
            return Some(Op::Apply {
                epoch: self.epoch,
                mode,
                multiline: field.multiline,
                max_len: field.max_len,
                content,
                raise,
            });
        }
        if std::mem::take(&mut self.hide) && self.sent == Sent::Shown {
            self.sent = Sent::Hidden;
            return Some(Op::Hide { epoch: self.epoch });
        }
        None
    }

    pub(crate) fn feed(&mut self, event: &str) -> Option<String> {
        let mut chars = event.chars();
        let tag = chars.next()?;
        let rest = chars.as_str();
        if tag == 'X' {
            return self.set_failed().then(|| rest.to_owned());
        }
        self.owner?;
        match tag {
            'E' => {
                let (head, text) = rest.split_once('\n')?;
                let mut nums = head.split(' ');
                let epoch = parse_epoch(nums.next()?)?;
                let start = parse_units(nums.next()?)?;
                let end = parse_units(nums.next()?)?;
                if epoch != self.epoch || self.mode() == Mode::Raw {
                    return None;
                }
                self.pending = Some(State {
                    text: text.to_owned(),
                    anchor: units_to_char(text, start),
                    cursor: units_to_char(text, end),
                });
            }
            'A' => {
                if self.current(parse_epoch(rest)?) {
                    self.action();
                }
            }
            'K' => {
                let (epoch, name) = rest.split_once(' ')?;
                if self.current(parse_epoch(epoch)?) {
                    self.key(name);
                }
            }
            'T' => {
                let (epoch, text) = rest.split_once('\n')?;
                if self.current(parse_epoch(epoch)?) {
                    for c in text.chars() {
                        if c == '\n' {
                            self.raw_enter();
                        } else if !c.is_control() {
                            self.typed.push(Typed::Char(c));
                        }
                    }
                }
            }
            _ => {}
        }
        None
    }

    fn current(&self, epoch: u32) -> bool {
        epoch >= self.since
    }

    fn action(&mut self) {
        if self.pending.is_some() {
            self.held_enter = true;
        } else {
            self.enter = true;
        }
    }

    fn raw_enter(&mut self) {
        if self.typed.is_empty() {
            self.enter = true;
        } else {
            self.held_enter = true;
        }
    }

    fn key(&mut self, name: &str) {
        match name {
            "up" => self.up = true,
            "down" => self.down = true,
            "pgup" => self.page_up = true,
            "pgdn" => self.page_down = true,
            "tab" => self.tab = Some(self.tab.unwrap_or(false)),
            "stab" => self.tab = Some(true),
            "esc" => self.escape = true,
            "enter" if self.mode() == Mode::Raw => self.raw_enter(),
            "enter" => self.action(),
            "bksp" => self.typed.push(Typed::Backspace),
            "del" => self.typed.push(Typed::Delete),
            _ => {}
        }
    }

    pub(crate) fn take_enter(&mut self) -> bool {
        std::mem::take(&mut self.enter)
    }

    pub(crate) fn take_tab(&mut self) -> Option<bool> {
        self.tab.take()
    }

    pub(crate) fn take_escape(&mut self) -> bool {
        std::mem::take(&mut self.escape)
    }

    pub(crate) fn take_nav(&mut self) -> Nav {
        Nav {
            up: std::mem::take(&mut self.up),
            down: std::mem::take(&mut self.down),
            page_up: std::mem::take(&mut self.page_up),
            page_down: std::mem::take(&mut self.page_down),
        }
    }

    pub(crate) fn take_typed(&mut self, out: &mut Vec<Typed>) {
        out.append(&mut self.typed);
    }
}

fn parse_epoch(s: &str) -> Option<u32> {
    s.parse::<i64>().ok().map(|g| g as u32)
}

fn parse_units(s: &str) -> Option<usize> {
    s.parse::<i64>().ok().map(|u| u.max(0) as usize)
}

pub(crate) fn char_to_units(text: &str, chars: usize) -> usize {
    text.chars().take(chars).map(char::len_utf16).sum()
}

pub(crate) fn units_to_char(text: &str, units: usize) -> usize {
    let mut seen = 0;
    for (i, c) in text.chars().enumerate() {
        if seen >= units {
            return i;
        }
        seen += c.len_utf16();
    }
    text.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Field = Field {
        id: 1,
        kind: Kind::Prose,
        multiline: false,
        max_len: 256,
    };
    const B: Field = Field {
        id: 2,
        kind: Kind::Plain,
        multiline: false,
        max_len: 32,
    };

    fn apply_epoch(op: Option<Op>) -> u32 {
        match op {
            Some(Op::Apply { epoch, .. }) => epoch,
            other => panic!("expected an apply, got {other:?}"),
        }
    }

    fn parts(op: Option<Op>) -> (u32, Option<(String, usize, usize)>, bool) {
        match op {
            Some(Op::Apply {
                epoch,
                content,
                raise,
                ..
            }) => (epoch, content, raise),
            other => panic!("expected an apply, got {other:?}"),
        }
    }

    fn shown() -> (Mirror, u32) {
        let mut m = Mirror::new();
        m.show(A, "hello", 5, 5);
        let epoch = apply_epoch(m.begin_pump(true));
        (m, epoch)
    }

    #[test]
    fn show_applies_with_utf16_selection() {
        let mut m = Mirror::new();
        m.show(A, "a\u{1F600}b", 1, 3);
        assert_eq!(
            m.begin_pump(true),
            Some(Op::Apply {
                epoch: 1,
                mode: Mode::Prose,
                multiline: false,
                max_len: 256,
                content: Some(("a\u{1F600}b".into(), 1, 4)),
                raise: true,
            })
        );
        assert_eq!(m.begin_pump(true), None);
        assert_eq!(m.owner(), Some(A));
    }

    #[test]
    fn show_unchanged_raises_without_content_and_keeps_inflight_edit() {
        let (mut m, epoch) = shown();
        m.claim();
        m.show(A, "hello", 5, 5);
        assert_eq!(parts(m.begin_pump(true)), (epoch, None, true));
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        assert_eq!(m.poll(A.id), Some(("hello!".into(), 6, 6)));
    }

    #[test]
    fn show_with_changes_bumps_and_drops_pending() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 4 4\nhell"));
        m.show(A, "hello", 2, 2);
        let (e, content, raise) = parts(m.begin_pump(true));
        assert_eq!(e, epoch + 1);
        assert_eq!(content, Some(("hello".into(), 2, 2)));
        assert!(raise);
        assert_eq!(m.poll(A.id), None);
    }

    #[test]
    fn show_setup_change_keeps_epoch() {
        let (mut m, epoch) = shown();
        m.claim();
        m.show(Field { max_len: 8, ..A }, "hello", 5, 5);
        match m.begin_pump(true) {
            Some(Op::Apply {
                epoch: e,
                max_len,
                content,
                raise,
                ..
            }) => {
                assert_eq!(e, epoch);
                assert_eq!(max_len, 8);
                assert_eq!(content, None);
                assert!(raise);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn edit_of_current_epoch_is_polled() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        assert_eq!(m.poll(B.id), None);
        assert_eq!(m.poll(A.id), Some(("hello!".into(), 6, 6)));
        assert_eq!(m.poll(A.id), None);
        m.reconcile(A, "hello!", 6, 6);
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn poll_reports_cursor_then_anchor() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 1 3\nhello"));
        assert_eq!(m.poll(A.id), Some(("hello".into(), 3, 1)));
    }

    #[test]
    fn edit_converts_astral_offsets_to_chars() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 2 3\n\u{1F600}x"));
        assert_eq!(m.poll(A.id), Some(("\u{1F600}x".into(), 2, 1)));
    }

    #[test]
    fn edit_text_may_contain_line_breaks() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 3 3\na\nb"));
        assert_eq!(m.poll(A.id), Some(("a\nb".into(), 3, 3)));
    }

    #[test]
    fn stale_edit_is_dropped() {
        let (mut m, epoch) = shown();
        m.reconcile(A, "hello world", 11, 11);
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        assert_eq!(m.poll(A.id), None);
    }

    #[test]
    fn newer_edit_replaces_older() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        m.feed(&format!("E{epoch} 7 7\nhello!!"));
        assert_eq!(m.poll(A.id), Some(("hello!!".into(), 7, 7)));
    }

    #[test]
    fn reconcile_game_wins_with_content_and_no_raise() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        m.reconcile(A, "help", 4, 4);
        assert_eq!(m.poll(A.id), None);
        assert_eq!(
            parts(m.begin_pump(true)),
            (epoch + 1, Some(("help".into(), 4, 4)), false)
        );
    }

    #[test]
    fn reconcile_selection_only_is_sent() {
        let (mut m, epoch) = shown();
        m.reconcile(A, "hello", 0, 5);
        assert_eq!(
            parts(m.begin_pump(true)),
            (epoch + 1, Some(("hello".into(), 0, 5)), false)
        );
    }

    #[test]
    fn reconcile_unchanged_sends_nothing() {
        let (mut m, _) = shown();
        m.reconcile(A, "hello", 5, 5);
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn reconcile_ignores_other_fields() {
        let (mut m, _) = shown();
        m.reconcile(B, "other", 0, 0);
        assert_eq!(m.begin_pump(true), None);
        assert_eq!(m.owner(), Some(A));
    }

    #[test]
    fn reconcile_line_mode_change_is_setup_only() {
        let (mut m, epoch) = shown();
        m.reconcile(
            Field {
                multiline: true,
                ..A
            },
            "hello",
            5,
            5,
        );
        match m.begin_pump(true) {
            Some(Op::Apply {
                epoch: e,
                multiline,
                content,
                raise,
                ..
            }) => {
                assert_eq!(e, epoch);
                assert!(multiline);
                assert_eq!(content, None);
                assert!(!raise);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn kind_change_alone_keeps_inflight_edit() {
        let (mut m, epoch) = shown();
        m.claim();
        let plain = Field {
            kind: Kind::Plain,
            ..A
        };
        m.reconcile(plain, "hello", 5, 5);
        match m.begin_pump(true) {
            Some(Op::Apply {
                epoch: e,
                mode,
                content,
                raise,
                ..
            }) => {
                assert_eq!(e, epoch);
                assert_eq!(mode, Mode::Plain);
                assert_eq!(content, None);
                assert!(!raise);
            }
            other => panic!("{other:?}"),
        }
        m.feed(&format!("E{epoch} 6 6\nhello/"));
        assert_eq!(m.poll(A.id), Some(("hello/".into(), 6, 6)));
    }

    #[test]
    fn show_and_reconcile_in_one_frame_merge() {
        let (mut m, epoch) = shown();
        m.claim();
        m.show(A, "hello", 5, 5);
        m.reconcile(A, "help", 4, 4);
        assert_eq!(
            parts(m.begin_pump(true)),
            (epoch + 1, Some(("help".into(), 4, 4)), true)
        );
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn reconcile_raw_text_is_not_sent() {
        let raw = Field {
            kind: Kind::Raw,
            ..A
        };
        let mut m = Mirror::new();
        m.show(raw, "", 0, 0);
        assert!(matches!(
            m.begin_pump(true),
            Some(Op::Apply {
                mode: Mode::Raw,
                ..
            })
        ));
        m.reconcile(raw, "abc", 3, 3);
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn raw_apply_carries_no_content() {
        let mut m = Mirror::new();
        m.show(A, "hello", 5, 5);
        match m.begin_pump(false) {
            Some(Op::Apply {
                mode,
                content,
                raise,
                ..
            }) => {
                assert_eq!(mode, Mode::Raw);
                assert_eq!(content, None);
                assert!(raise);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn modes_follow_kind() {
        for (kind, mode) in [
            (Kind::Prose, Mode::Prose),
            (Kind::Plain, Mode::Plain),
            (Kind::Raw, Mode::Raw),
        ] {
            let mut m = Mirror::new();
            m.show(Field { kind, ..A }, "", 0, 0);
            assert!(matches!(m.begin_pump(true), Some(Op::Apply { mode: got, .. }) if got == mode));
        }
    }

    #[test]
    fn editor_to_raw_is_one_setup_only_apply() {
        let (mut m, epoch) = shown();
        m.claim();
        match m.begin_pump(false) {
            Some(Op::Apply {
                epoch: e,
                mode,
                content,
                raise,
                ..
            }) => {
                assert_eq!(e, epoch);
                assert_eq!(mode, Mode::Raw);
                assert_eq!(content, None);
                assert!(!raise);
            }
            other => panic!("{other:?}"),
        }
        for _ in 0..3 {
            m.claim();
            m.reconcile(A, "hello there", 11, 11);
            assert_eq!(m.begin_pump(false), None);
        }
    }

    #[test]
    fn raw_to_editor_waits_for_one_content_apply() {
        let (mut m, epoch) = shown();
        m.claim();
        let _ = m.begin_pump(false);
        m.claim();
        m.reconcile(A, "hello there", 11, 11);
        assert_eq!(m.begin_pump(false), None);
        m.claim();
        assert_eq!(m.begin_pump(true), None);
        m.claim();
        m.reconcile(A, "hello there", 11, 11);
        match m.begin_pump(true) {
            Some(Op::Apply {
                epoch: e,
                mode,
                content,
                raise,
                ..
            }) => {
                assert_eq!(e, epoch + 1);
                assert_eq!(mode, Mode::Prose);
                assert_eq!(content, Some(("hello there".into(), 11, 11)));
                assert!(!raise);
            }
            other => panic!("{other:?}"),
        }
        m.claim();
        m.reconcile(A, "hello there", 11, 11);
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn flipping_editor_on_a_raw_field_sends_nothing() {
        let raw = Field {
            kind: Kind::Raw,
            ..A
        };
        let mut m = Mirror::new();
        m.show(raw, "", 0, 0);
        let epoch = apply_epoch(m.begin_pump(true));
        m.claim();
        assert_eq!(m.begin_pump(false), None);
        m.claim();
        assert_eq!(m.begin_pump(true), None);
        m.reconcile(raw, "abc", 3, 3);
        assert_eq!(m.begin_pump(true), None);
        assert_eq!(m.generation(), epoch);
    }

    #[test]
    fn raw_kind_turning_prose_sends_content() {
        let raw = Field {
            kind: Kind::Raw,
            ..A
        };
        let mut m = Mirror::new();
        m.show(raw, "", 0, 0);
        let epoch = apply_epoch(m.begin_pump(true));
        m.claim();
        m.reconcile(A, "abc", 3, 3);
        let (e, content, raise) = parts(m.begin_pump(true));
        assert_eq!(e, epoch + 1);
        assert_eq!(content, Some(("abc".into(), 3, 3)));
        assert!(!raise);
    }

    #[test]
    fn typing_into_raw_field_sends_nothing_after_the_first() {
        let raw = Field {
            kind: Kind::Raw,
            ..A
        };
        let mut m = Mirror::new();
        m.show(raw, "", 0, 0);
        let epoch = apply_epoch(m.begin_pump(true));
        let mut text = String::new();
        for c in "typing".chars() {
            m.feed(&format!("T{epoch}\n{c}"));
            let mut typed = Vec::new();
            m.take_typed(&mut typed);
            assert_eq!(typed, vec![Typed::Char(c)]);
            text.push(c);
            let n = text.chars().count();
            m.reconcile(raw, &text, n, n);
            m.claim();
            assert_eq!(m.begin_pump(true), None);
        }
        assert_eq!(m.generation(), epoch);
    }

    #[test]
    fn raw_field_ignores_edits_and_polls_nothing() {
        let raw = Field {
            kind: Kind::Raw,
            ..A
        };
        let mut m = Mirror::new();
        m.show(raw, "abc", 3, 3);
        let epoch = apply_epoch(m.begin_pump(true));
        m.feed(&format!("E{epoch} 1 1\nx"));
        assert_eq!(m.poll(raw.id), None);
        m.show(raw, "abcd", 4, 4);
        assert_eq!(parts(m.begin_pump(true)), (epoch, None, true));
    }

    #[test]
    fn release_only_by_owner() {
        let (mut m, _) = shown();
        assert!(!m.release(B.id));
        assert_eq!(m.owner(), Some(A));
        assert!(m.release(A.id));
        assert_eq!(m.owner(), None);
        assert!(matches!(m.begin_pump(true), Some(Op::Hide { .. })));
    }

    #[test]
    fn hide_clears_everything() {
        let (mut m, epoch) = shown();
        m.feed(&format!("K{epoch} esc"));
        m.feed(&format!("K{epoch} tab"));
        m.feed(&format!("K{epoch} up"));
        m.feed(&format!("T{epoch}\nab"));
        m.feed(&format!("E{epoch} 1 1\nx"));
        m.feed(&format!("A{epoch}"));
        m.hide();
        assert_eq!(m.owner(), None);
        assert!(!m.take_escape());
        assert_eq!(m.take_tab(), None);
        assert!(!m.take_nav().up);
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert!(typed.is_empty());
        assert_eq!(m.poll(A.id), None);
        assert_eq!(m.begin_pump(true), Some(Op::Hide { epoch: epoch + 1 }));
        assert!(!m.take_enter());
    }

    #[test]
    fn hide_with_nothing_shown_sends_nothing() {
        let mut m = Mirror::new();
        m.hide();
        assert_eq!(m.begin_pump(true), None);
        let (mut m, _) = shown();
        m.hide();
        assert!(matches!(m.begin_pump(true), Some(Op::Hide { .. })));
        m.hide();
        assert_eq!(m.begin_pump(true), None);
    }

    #[test]
    fn one_op_per_pump_is_the_net_result() {
        let (mut m, _) = shown();
        m.hide();
        m.show(B, "x", 1, 1);
        assert!(matches!(
            m.begin_pump(true),
            Some(Op::Apply { max_len: 32, .. })
        ));
        m.claim();
        m.show(A, "y", 0, 0);
        m.hide();
        assert!(matches!(m.begin_pump(true), Some(Op::Hide { .. })));
    }

    #[test]
    fn reshow_after_hide_sends_content() {
        let (mut m, epoch) = shown();
        m.hide();
        m.show(A, "hello", 5, 5);
        assert_eq!(
            parts(m.begin_pump(true)),
            (epoch + 2, Some(("hello".into(), 5, 5)), true)
        );
    }

    #[test]
    fn reassert_raises_only_with_owner() {
        let mut m = Mirror::new();
        m.reassert();
        assert_eq!(m.begin_pump(true), None);
        let (mut m, epoch) = shown();
        m.claim();
        m.reassert();
        assert_eq!(parts(m.begin_pump(true)), (epoch, None, true));
    }

    #[test]
    fn stale_keys_are_dropped_after_hide() {
        let (mut m, epoch) = shown();
        m.hide();
        m.show(A, "hello", 5, 5);
        let _ = m.begin_pump(true);
        m.feed(&format!("K{epoch} esc"));
        m.feed(&format!("A{epoch}"));
        m.feed(&format!("K{epoch} tab"));
        m.feed(&format!("T{epoch}\nz"));
        assert!(!m.take_escape());
        assert!(!m.take_enter());
        assert_eq!(m.take_tab(), None);
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert!(typed.is_empty());
    }

    #[test]
    fn stale_keys_are_dropped_after_owner_change() {
        let (mut m, epoch) = shown();
        m.show(B, "", 0, 0);
        let _ = m.begin_pump(true);
        m.feed(&format!("K{epoch} esc"));
        assert!(!m.take_escape());
    }

    #[test]
    fn keys_survive_a_content_change_of_the_same_field() {
        let (mut m, epoch) = shown();
        m.reconcile(A, "hello world", 11, 11);
        m.feed(&format!("K{epoch} esc"));
        m.feed(&format!("K{epoch} pgdn"));
        assert!(m.take_escape());
        assert!(!m.take_escape());
        let nav = m.take_nav();
        assert!(nav.page_down && !nav.page_up && !nav.up && !nav.down);
    }

    #[test]
    fn events_without_owner_are_dropped() {
        let mut m = Mirror::new();
        m.feed("K0 esc");
        assert!(!m.take_escape());
    }

    #[test]
    fn nav_and_tab_keys() {
        let (mut m, epoch) = shown();
        for name in ["up", "down", "pgup", "pgdn"] {
            m.feed(&format!("K{epoch} {name}"));
        }
        let nav = m.take_nav();
        assert!(nav.up && nav.down && nav.page_up && nav.page_down);
        assert!(!m.take_nav().up);
        m.feed(&format!("K{epoch} tab"));
        assert_eq!(m.take_tab(), Some(false));
        m.feed(&format!("K{epoch} stab"));
        assert_eq!(m.take_tab(), Some(true));
        m.feed(&format!("K{epoch} stab"));
        m.feed(&format!("K{epoch} tab"));
        assert_eq!(m.take_tab(), Some(true));
        assert_eq!(m.take_tab(), None);
    }

    #[test]
    fn action_without_pending_edit_is_immediate() {
        let (mut m, epoch) = shown();
        m.feed(&format!("A{epoch}"));
        assert!(m.take_enter());
        assert!(!m.take_enter());
    }

    #[test]
    fn action_behind_pending_edit_waits_a_pump() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} 6 6\nhello!"));
        m.feed(&format!("A{epoch}"));
        assert!(!m.take_enter());
        assert_eq!(m.poll(A.id), Some(("hello!".into(), 6, 6)));
        m.claim();
        let _ = m.begin_pump(true);
        assert!(m.take_enter());
    }

    #[test]
    fn editor_enter_key_is_an_action() {
        let (mut m, epoch) = shown();
        m.feed(&format!("K{epoch} enter"));
        assert!(m.take_enter());
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert!(typed.is_empty());
    }

    #[test]
    fn raw_input_becomes_typed() {
        let mut m = Mirror::new();
        m.show(
            Field {
                kind: Kind::Raw,
                ..A
            },
            "",
            0,
            0,
        );
        let epoch = apply_epoch(m.begin_pump(true));
        m.feed(&format!("T{epoch}\na\u{1F600}"));
        m.feed(&format!("K{epoch} bksp"));
        m.feed(&format!("K{epoch} del"));
        m.feed(&format!("T{epoch}\nx\u{7}\ry"));
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert_eq!(
            typed,
            vec![
                Typed::Char('a'),
                Typed::Char('\u{1F600}'),
                Typed::Backspace,
                Typed::Delete,
                Typed::Char('x'),
                Typed::Char('y'),
            ]
        );
        assert!(!m.take_enter());
        let mut again = Vec::new();
        m.take_typed(&mut again);
        assert!(again.is_empty());
    }

    #[test]
    fn raw_enter_alone_is_immediate() {
        let mut m = Mirror::new();
        m.show(
            Field {
                kind: Kind::Raw,
                ..A
            },
            "",
            0,
            0,
        );
        let epoch = apply_epoch(m.begin_pump(true));
        m.feed(&format!("K{epoch} enter"));
        assert!(m.take_enter());
        m.feed(&format!("T{epoch}\n\n"));
        assert!(m.take_enter());
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert!(typed.is_empty());
    }

    #[test]
    fn raw_enter_waits_behind_typed_chars() {
        let mut m = Mirror::new();
        m.show(
            Field {
                kind: Kind::Raw,
                ..A
            },
            "",
            0,
            0,
        );
        let epoch = apply_epoch(m.begin_pump(true));
        m.feed(&format!("T{epoch}\nhi\n"));
        assert!(!m.take_enter());
        let mut typed = Vec::new();
        m.take_typed(&mut typed);
        assert_eq!(typed, vec![Typed::Char('h'), Typed::Char('i')]);
        m.claim();
        let _ = m.begin_pump(true);
        assert!(m.take_enter());
    }

    #[test]
    fn stale_raw_enter_is_dropped() {
        let mut m = Mirror::new();
        m.show(
            Field {
                kind: Kind::Raw,
                ..A
            },
            "",
            0,
            0,
        );
        let old = apply_epoch(m.begin_pump(true));
        m.hide();
        m.show(
            Field {
                kind: Kind::Raw,
                ..A
            },
            "",
            0,
            0,
        );
        let _ = m.begin_pump(true);
        m.feed(&format!("K{old} enter"));
        m.feed(&format!("T{old}\n\n"));
        assert!(!m.take_enter());
    }

    #[test]
    fn setting_off_makes_enter_raw() {
        let mut m = Mirror::new();
        m.show(A, "", 0, 0);
        let epoch = apply_epoch(m.begin_pump(false));
        m.feed(&format!("T{epoch}\na"));
        m.feed(&format!("K{epoch} enter"));
        assert!(!m.take_enter());
        m.claim();
        let _ = m.begin_pump(false);
        assert!(m.take_enter());
    }

    #[test]
    fn unclaimed_field_loses_keyboard_after_three_pumps() {
        let (mut m, _) = shown();
        assert!(m.begin_pump(true).is_none());
        assert_eq!(m.owner(), Some(A));
        assert!(matches!(m.begin_pump(true), Some(Op::Hide { .. })));
        assert_eq!(m.owner(), None);
    }

    #[test]
    fn claimed_field_keeps_keyboard() {
        let (mut m, _) = shown();
        for _ in 0..10 {
            m.claim();
            assert!(m.begin_pump(true).is_none());
        }
        assert_eq!(m.owner(), Some(A));
    }

    #[test]
    fn error_event_fails_once() {
        let mut m = Mirror::new();
        assert!(!m.failed());
        assert_eq!(
            m.feed("Xjava.lang.IllegalStateException: boom"),
            Some("java.lang.IllegalStateException: boom".into())
        );
        assert!(m.failed());
        assert_eq!(m.feed("Xagain"), None);
        assert!(!m.set_failed());
    }

    #[test]
    fn malformed_events_are_ignored() {
        let (mut m, epoch) = shown();
        let bad = [
            String::new(),
            "E".into(),
            "Ex 1 1\nhi".into(),
            format!("E{epoch} 1\nhi"),
            format!("E{epoch} 1 1"),
            "Kx esc".into(),
            "K".into(),
            "A".into(),
            "Ttext".into(),
            "Q1".into(),
        ];
        for event in &bad {
            assert_eq!(m.feed(event), None);
        }
        m.feed(&format!("K{epoch} nonsense"));
        assert_eq!(m.poll(A.id), None);
        assert!(!m.take_enter() && !m.take_escape());
        assert!(!m.failed());
    }

    #[test]
    fn negative_selection_clamps_to_start() {
        let (mut m, epoch) = shown();
        m.feed(&format!("E{epoch} -1 -1\nhi"));
        assert_eq!(m.poll(A.id), Some(("hi".into(), 0, 0)));
    }

    #[test]
    fn negative_epoch_round_trips() {
        let mut m = Mirror::new();
        m.epoch = u32::MAX - 1;
        m.show(A, "hi", 2, 2);
        let epoch = apply_epoch(m.begin_pump(true));
        assert_eq!(epoch, u32::MAX);
        m.feed(&format!("E{} 1 1\nh", epoch as i32));
        assert_eq!(m.poll(A.id), Some(("h".into(), 1, 1)));
    }

    #[test]
    fn utf16_conversions() {
        let s = "a\u{1F600}b\u{e9}";
        assert_eq!(char_to_units(s, 0), 0);
        assert_eq!(char_to_units(s, 1), 1);
        assert_eq!(char_to_units(s, 2), 3);
        assert_eq!(char_to_units(s, 3), 4);
        assert_eq!(char_to_units(s, 4), 5);
        assert_eq!(char_to_units(s, 99), 5);
        assert_eq!(units_to_char(s, 0), 0);
        assert_eq!(units_to_char(s, 1), 1);
        assert_eq!(units_to_char(s, 2), 2);
        assert_eq!(units_to_char(s, 3), 2);
        assert_eq!(units_to_char(s, 4), 3);
        assert_eq!(units_to_char(s, 5), 4);
        assert_eq!(units_to_char(s, 99), 4);
        assert_eq!(units_to_char("", 3), 0);
        for i in 0..=4 {
            assert_eq!(units_to_char(s, char_to_units(s, i)), i);
        }
    }
}
