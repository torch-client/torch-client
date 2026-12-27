use std::sync::atomic::{AtomicU32, Ordering};

use crate::gui::ScreenCtx;
use crate::gui::focus;
use crate::gui::painter::Painter;
use crate::gui::render::{EditKey, GuiInput};
use crate::platform::clipboard;
use crate::text::{Font, LINE_HEIGHT, Span, Style};

#[derive(Default)]
pub struct TextBox {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
    pub focused: bool,
    pub scroll: usize,
    pub max_len: usize,
    longer: Option<(usize, fn(&str) -> bool)>,
    pub placeholder: String,
    pub color: u32,
    pub bordered: bool,
    pub suggestion: Option<String>,
    pub no_shadow: bool,
    dragging: bool,
    pending_focus: bool,
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    keyboard_active: bool,
    pub browser_keyboard: bool,
    pub max_width: Option<f32>,
    pub strip_formatting: bool,
    pub raw: bool,
    #[cfg_attr(
        not(any(target_arch = "wasm32", target_os = "android")),
        allow(dead_code, reason = "read by the platform keyboard bridges only")
    )]
    pub(crate) multiline: bool,
    pub centered: bool,
    #[cfg_attr(
        not(any(target_arch = "wasm32", target_os = "android")),
        allow(dead_code, reason = "read by the platform keyboard bridge only")
    )]
    pub keyboard: crate::platform::keyboard::Kind,
    #[cfg_attr(
        not(any(target_arch = "wasm32", target_os = "android")),
        allow(dead_code, reason = "read by the platform keyboard bridge only")
    )]
    keyboard_id: u32,
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
static NEXT_KEYBOARD_ID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

const BORDER_INSET: f32 = 4.0;

type Limit<'a> = Option<(&'a Font, f32)>;

impl TextBox {
    pub fn new(max_len: usize, placeholder: &str) -> TextBox {
        TextBox {
            max_len,
            placeholder: placeholder.to_string(),
            color: 0xE0E0E0,
            browser_keyboard: true,
            ..Default::default()
        }
    }

    pub fn bordered(max_len: usize, placeholder: &str) -> TextBox {
        TextBox {
            bordered: true,
            ..TextBox::new(max_len, placeholder)
        }
    }

    pub fn pinned(max_len: usize, placeholder: &str) -> TextBox {
        TextBox {
            focused: true,
            browser_keyboard: false,
            ..TextBox::new(max_len, placeholder)
        }
    }

    pub fn plain(mut self) -> TextBox {
        self.keyboard = crate::platform::keyboard::Kind::Plain;
        self
    }

    pub fn longer_for(mut self, max: usize, test: fn(&str) -> bool) -> TextBox {
        self.longer = Some((max, test));
        self
    }

    fn cap(&self, whole: &str) -> usize {
        match self.longer {
            Some((max, test)) if test(whole) => max,
            _ => self.max_len,
        }
    }

    fn hard_cap(&self) -> usize {
        self.longer.map_or(self.max_len, |(max, _)| max)
    }

    fn capped(&self, mut text: String) -> String {
        if let Some((end, _)) = text.char_indices().nth(self.cap(&text)) {
            text.truncate(end);
        }
        text
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.anchor = 0;
        self.scroll = 0;
    }

    pub fn set_text(&mut self, s: &str) {
        let text = self.capped(
            s.chars()
                .filter(|c| allowed_char(*c))
                .take(self.hard_cap())
                .collect(),
        );
        self.replace_text(text);
    }

    fn replace_text(&mut self, text: String) {
        self.text = text;
        self.cursor = self.char_count();
        self.anchor = self.cursor;
        self.scroll = 0;
    }

    fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_index(&self, char_index: usize) -> usize {
        byte_at(&self.text, char_index)
    }

    fn selection_range(&self) -> (usize, usize) {
        (self.cursor.min(self.anchor), self.cursor.max(self.anchor))
    }

    fn select_all(&mut self) {
        self.anchor = 0;
        self.cursor = self.char_count();
    }

    fn selected_text(&self) -> String {
        let (a, b) = self.selection_range();
        let (ba, bb) = (self.byte_index(a), self.byte_index(b));
        self.text[ba..bb].to_string()
    }

    fn delete_span(&mut self, a: usize, b: usize) -> bool {
        let (lo, hi) = (a.min(b), a.max(b));
        if lo == hi {
            return false;
        }
        let (bl, bh) = (self.byte_index(lo), self.byte_index(hi));
        self.text.replace_range(bl..bh, "");
        self.cursor = lo;
        self.anchor = lo;
        true
    }

    fn delete_selection(&mut self) -> bool {
        self.delete_span(self.cursor, self.anchor)
    }

    fn splice_at_cursor(&mut self, s: &str) {
        let at = self.byte_index(self.cursor);
        self.text.insert_str(at, s);
        self.cursor += s.chars().count();
        self.anchor = self.cursor;
    }

    pub fn insert_text(&mut self, s: &str) {
        self.insert(s, None);
    }

    fn insert_char(&mut self, c: char, limit: Limit<'_>) -> bool {
        let mut buf = [0u8; 4];
        self.insert(c.encode_utf8(&mut buf), limit)
    }

    fn insert(&mut self, s: &str, limit: Limit<'_>) -> bool {
        let raw = self.raw;
        let filtered: String = s
            .chars()
            .filter(|&c| if raw { code_char(c) } else { allowed_char(c) })
            .take(self.hard_cap())
            .collect();
        if filtered.is_empty() && !s.is_empty() {
            return false;
        }
        let (lo, hi) = self.selection_range();
        let (bl, bh) = (self.byte_index(lo), self.byte_index(hi));
        let kept = self.char_count() - (hi - lo);
        let cap = if self.longer.is_some() && kept + filtered.chars().count() > self.max_len {
            self.cap(&[&self.text[..bl], &filtered, &self.text[bh..]].concat())
        } else {
            self.max_len
        };
        let room = cap.saturating_sub(kept);
        let add: String = filtered.chars().take(room).collect();
        if let Some((font, max)) = limit {
            let kept = font.width_str(&self.text) - font.width_str(&self.text[bl..bh]);
            if kept + font.width_str(&add) > max {
                self.cursor = lo;
                self.anchor = lo;
                return false;
            }
        }
        let deleted = self.delete_selection();
        if add.is_empty() {
            return deleted;
        }
        self.splice_at_cursor(&add);
        true
    }

    fn move_cursor_to(&mut self, pos: usize, extend: bool) {
        self.cursor = pos.min(self.char_count());
        if !extend {
            self.anchor = self.cursor;
        }
    }

    fn word_position_from(&self, dir: i32, from: usize) -> usize {
        let len = self.char_count();
        let from = from.min(len);
        if dir > 0 {
            let mut rest = self.text.chars().skip(from);
            let Some(off) = rest.by_ref().position(|c| c == ' ') else {
                return len;
            };
            from + off + 1 + rest.take_while(|&c| c == ' ').count()
        } else {
            let mut back = self.text[..self.byte_index(from)].chars().rev().peekable();
            let mut result = from;
            while back.next_if(|&c| c == ' ').is_some() {
                result -= 1;
            }
            while back.next_if(|&c| c != ' ').is_some() {
                result -= 1;
            }
            result
        }
    }

    fn word_position(&self, dir: i32) -> usize {
        self.word_position_from(dir, self.cursor)
    }

    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    pub fn sync_keyboard(&mut self) -> bool {
        self.sync_keyboard_inner(None)
    }

    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    fn sync_keyboard_inner(&mut self, limit: Limit<'_>) -> bool {
        if self.keyboard_active && !crate::platform::keyboard::has_focus() {
            self.keyboard_active = false;
        }
        #[cfg(target_os = "android")]
        let wants = self.focused && !crate::platform::keyboard::dismissed();
        #[cfg(not(target_os = "android"))]
        let wants = self.focused && self.browser_keyboard;

        if wants {
            crate::platform::keyboard::claim();
        }

        if wants && !self.keyboard_active {
            let field = self.field();
            let (text, anchor, cursor) = self.bridge();
            crate::platform::keyboard::show(field, &text, anchor, cursor);
            self.keyboard_active = true;
        } else if !wants && self.keyboard_active {
            crate::platform::keyboard::release(self.keyboard_id);
            self.keyboard_active = false;
        }
        #[cfg(target_os = "android")]
        if self.keyboard_active {
            return self.adopt_editor(limit);
        }
        #[cfg(target_arch = "wasm32")]
        if self.keyboard_active
            && self.multiline
            && let Some((text, cursor, anchor)) = crate::platform::keyboard::poll(self.keyboard_id)
        {
            return self.adopt_flat(&text, cursor, anchor);
        }
        #[cfg(target_arch = "wasm32")]
        if self.keyboard_active
            && let Some((text, cursor, anchor)) = crate::platform::keyboard::poll(self.keyboard_id)
        {
            let mut clamped = self.capped(
                text.chars()
                    .filter(|&c| {
                        if self.raw {
                            code_char(c)
                        } else {
                            allowed_char(c)
                        }
                    })
                    .take(self.hard_cap())
                    .collect(),
            );
            if let Some((font, max)) = limit
                && font.width_str(&clamped) > max
            {
                clamped = self.text.clone();
            }
            let changed = clamped != self.text;
            if changed {
                self.text = clamped.clone();
            }
            let len = self.char_count();
            self.cursor = cursor.min(len);
            self.anchor = anchor.min(len);
            if clamped != text {
                crate::platform::keyboard::sync_selection(&clamped, self.anchor, self.cursor);
            }
            return changed;
        }
        false
    }

    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    fn field(&mut self) -> crate::platform::keyboard::Field {
        if self.keyboard_id == 0 {
            self.keyboard_id = NEXT_KEYBOARD_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        crate::platform::keyboard::Field {
            id: self.keyboard_id,
            kind: self.keyboard,
            multiline: self.multiline,
            max_len: self.hard_cap(),
        }
    }

    #[cfg(target_os = "android")]
    fn adopt_editor(&mut self, limit: Limit<'_>) -> bool {
        use crate::platform::keyboard;
        let field = self.field();
        {
            let (text, anchor, cursor) = self.bridge();
            keyboard::reconcile(field, &text, anchor, cursor);
        }
        let Some((text, cursor, anchor)) = keyboard::poll(field.id) else {
            return false;
        };
        let (raw, multiline, cap) = (self.raw, self.multiline, self.cap(&text));
        let mut clamped = String::with_capacity(text.len());
        let mut kept = 0;
        let (mut caret_at, mut anchor_at) = (None, None);
        for (i, c) in text.chars().enumerate() {
            if i == cursor {
                caret_at = Some(kept);
            }
            if i == anchor {
                anchor_at = Some(kept);
            }
            let keep = if raw {
                code_char(c)
            } else {
                allowed_char(c) || (multiline && c == '\n')
            };
            if keep && kept < cap {
                clamped.push(c);
                kept += 1;
            }
        }
        let (mut cursor, mut anchor) = (caret_at.unwrap_or(kept), anchor_at.unwrap_or(kept));
        if let Some((font, max)) = limit
            && font.width_str(&clamped) > max
        {
            clamped = self.text.clone();
            (cursor, anchor) = (self.cursor, self.anchor);
        }
        let changed = clamped != self.text;
        if changed {
            self.text = clamped;
        }
        let len = self.char_count();
        self.cursor = cursor.min(len);
        self.anchor = anchor.min(len);
        let (text, anchor, cursor) = self.bridge();
        keyboard::reconcile(field, &text, anchor, cursor);
        changed
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    pub fn sync_keyboard(&mut self) -> bool {
        false
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn sync_keyboard_inner(&mut self, _limit: Limit<'_>) -> bool {
        false
    }

    pub fn note_tap(&mut self, inside: bool) {
        if inside {
            self.focused = true;
            #[cfg(target_os = "android")]
            {
                self.keyboard_active = false;
            }
            crate::platform::keyboard::note_tap(true);
        } else if self.focused {
            crate::platform::keyboard::note_tap(false);
        }
    }

    pub fn push_keyboard(&self) {
        #[cfg(target_arch = "wasm32")]
        if self.keyboard_active {
            let (text, anchor, cursor) = self.bridge();
            crate::platform::keyboard::sync_selection(&text, anchor, cursor);
        }
    }

    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    fn bridge(&self) -> (std::borrow::Cow<'_, str>, usize, usize) {
        if cfg!(target_os = "android") || !self.multiline {
            return (
                std::borrow::Cow::Borrowed(&self.text),
                self.anchor,
                self.cursor,
            );
        }
        let flat: String = self.text.chars().filter(|&c| c != '\n').collect();
        (
            std::borrow::Cow::Owned(flat),
            flat_index(&self.text, self.anchor),
            flat_index(&self.text, self.cursor),
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn adopt_flat(&mut self, polled: &str, cursor: usize, anchor: usize) -> bool {
        let (flat, _, _) = self.bridge();
        let old: Vec<char> = flat.chars().collect();
        let new: Vec<char> = polled.chars().collect();
        let mut changed = false;
        if old != new {
            let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
            let max_suffix = old.len().min(new.len()) - prefix;
            let suffix = old
                .iter()
                .rev()
                .zip(new.iter().rev())
                .take(max_suffix)
                .take_while(|(a, b)| a == b)
                .count();
            let removed = prefix..old.len() - suffix;
            let room = self
                .max_len
                .saturating_sub(self.char_count() - removed.len());
            let added: String = new[prefix..new.len() - suffix]
                .iter()
                .copied()
                .filter(|&c| allowed_char(c))
                .take(room)
                .collect();
            let start = if removed.is_empty() && flat_index(&self.text, self.cursor) == prefix {
                self.cursor
            } else {
                unflat_index(&self.text, prefix, true)
            };
            let end = if removed.is_empty() {
                start
            } else {
                unflat_index(&self.text, removed.end, false)
            };
            let (bs, be) = (self.byte_index(start), self.byte_index(end));
            self.text.replace_range(bs..be, &added);
            let caret = start + added.chars().count();
            self.cursor = caret;
            self.anchor = caret;
            changed = true;
        }
        let here = (
            flat_index(&self.text, self.cursor),
            flat_index(&self.text, self.anchor),
        );
        if here != (cursor, anchor) {
            self.cursor = unflat_index(&self.text, cursor, true);
            self.anchor = unflat_index(&self.text, anchor, true);
        }
        let (flat, a, c) = self.bridge();
        if flat != polled || (a, c) != (anchor, cursor) {
            crate::platform::keyboard::sync_selection(&flat, a, c);
        }
        changed
    }

    pub fn handle_input(&mut self, input: &GuiInput) -> bool {
        self.handle_edits(input, None, |_, _| false)
    }

    pub fn handle_edits_validated(
        &mut self,
        input: &GuiInput,
        font: &Font,
        intercept: impl FnMut(&mut TextBox, EditKey) -> bool,
    ) -> bool {
        let limit = self.max_width.map(|w| (font, w));
        self.handle_edits(input, limit, intercept)
    }

    fn handle_edits(
        &mut self,
        input: &GuiInput,
        limit: Limit<'_>,
        mut intercept: impl FnMut(&mut TextBox, EditKey) -> bool,
    ) -> bool {
        let (mut changed, live) = self.frame_input(input, limit);
        if !live {
            return changed;
        }
        if let Some(edited) = self.apply_shortcut(input, limit) {
            changed |= edited;
        }
        if self.take_browser_backspace() {
            changed |= self.apply_edit(EditKey::Backspace, input, limit);
            self.push_browser_backspace();
        }
        for &key in &input.edits {
            if intercept(self, key) {
                continue;
            }
            changed |= self.apply_edit(key, input, limit);
        }
        changed
    }

    fn frame_input(&mut self, input: &GuiInput, limit: Limit<'_>) -> (bool, bool) {
        let changed = self.sync_keyboard_inner(limit);

        if input.defocus && self.focused {
            self.focused = false;
            crate::platform::keyboard::dismiss();
            crate::gui::focus::clear();
            return (changed, false);
        }
        (changed, self.focused)
    }

    fn apply_shortcut(&mut self, input: &GuiInput, limit: Limit<'_>) -> Option<bool> {
        if input.select_all {
            self.select_all();
            return Some(false);
        }
        if input.copy {
            clipboard::set(&self.selected_text());
            return Some(false);
        }
        if input.cut {
            clipboard::set(&self.selected_text());
            return Some(self.delete_selection());
        }
        if input.paste {
            let text = clipboard::get();
            let text = if self.strip_formatting {
                strip_format_codes(&text)
            } else if self.raw {
                code_text(&text)
            } else {
                text
            };
            return Some(self.insert(&text, limit));
        }
        None
    }

    fn take_browser_backspace(&mut self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            self.keyboard_active && crate::platform::keyboard::take_backspace()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            false
        }
    }

    fn push_browser_backspace(&self) {
        #[cfg(target_arch = "wasm32")]
        {
            let (text, _, cursor) = self.bridge();
            crate::platform::keyboard::sync(&text, cursor);
        }
    }

    fn apply_edit(&mut self, key: EditKey, input: &GuiInput, limit: Limit<'_>) -> bool {
        match key {
            EditKey::Char(c) => {
                if (input.ctrl || input.edit_ctrl) && !input.alt {
                    return false;
                }
                self.insert_char(c, limit)
            }
            EditKey::Backspace => {
                if !self.delete_selection() {
                    if input.edit_ctrl {
                        let target = self.word_position(-1);
                        self.delete_span(target, self.cursor);
                    } else if self.cursor > 0 {
                        self.delete_span(self.cursor - 1, self.cursor);
                    }
                }
                true
            }
            EditKey::Delete => {
                if !self.delete_selection() {
                    if input.edit_ctrl {
                        let target = self.word_position(1);
                        self.delete_span(self.cursor, target);
                    } else if self.cursor < self.char_count() {
                        self.delete_span(self.cursor, self.cursor + 1);
                    }
                }
                true
            }
            EditKey::Left => {
                if input.edit_ctrl {
                    let pos = self.word_position(-1);
                    self.move_cursor_to(pos, input.shift);
                } else if self.cursor > 0 {
                    self.move_cursor_to(self.cursor - 1, input.shift);
                }
                false
            }
            EditKey::Right => {
                if input.edit_ctrl {
                    let pos = self.word_position(1);
                    self.move_cursor_to(pos, input.shift);
                } else if self.cursor < self.char_count() {
                    self.move_cursor_to(self.cursor + 1, input.shift);
                }
                false
            }
            EditKey::Home => {
                self.move_cursor_to(0, input.shift);
                false
            }
            EditKey::End => {
                self.move_cursor_to(self.char_count(), input.shift);
                false
            }
            EditKey::Up | EditKey::Down | EditKey::Enter => false,
        }
    }

    fn text_origin(&self, font: &Font, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        if self.centered {
            let tw = self.text_width(w);
            let mut shown = 0.0f32;
            for c in self.text.chars().skip(self.scroll) {
                let a = font.advance(c, false);
                if shown + a > tw {
                    break;
                }
                shown += a;
            }
            let y = if self.bordered {
                y + (h - 8.0) / 2.0
            } else {
                y
            };
            return (x + ((w - shown) / 2.0).floor(), y);
        }
        if self.bordered {
            (x + BORDER_INSET, y + (h - 8.0) / 2.0)
        } else {
            (x, y)
        }
    }

    fn text_width(&self, w: f32) -> f32 {
        if self.bordered {
            (w - 2.0 * BORDER_INSET).max(0.0)
        } else {
            w
        }
    }

    fn clicked_pos(&self, font: &Font, tx: f32, tw: f32, mx: f32) -> usize {
        let offset = (mx - tx).clamp(0.0, tw);
        let mut acc = 0.0;
        let mut n = 0;
        for c in self.text.chars().skip(self.scroll) {
            let a = font.advance(c, false);
            if acc + a > offset {
                break;
            }
            acc += a;
            n += 1;
        }
        self.scroll + n
    }

    pub fn handle_mouse(&mut self, input: &GuiInput, font: &Font, x: f32, y: f32, w: f32, h: f32) {
        let was = (self.cursor, self.anchor);

        if input.left_release {
            self.dragging = false;
        }

        let (tx, _ty) = self.text_origin(font, x, y, w, h);

        let tw = self.text_width(w);

        if input.left_click {
            if let Some(m) = input.mouse {
                let inside = m.x >= x && m.x <= x + w && m.y >= y && m.y <= y + h;
                self.note_tap(inside);
                if inside {
                    let pos = self.clicked_pos(font, tx, tw, m.x);
                    if input.triple_click {
                        self.select_all();
                    } else if input.double_click {
                        let start = self.word_position_from(-1, pos);
                        let end = self.word_position_from(1, pos);
                        self.move_cursor_to(start, false);
                        self.move_cursor_to(end, true);
                    } else {
                        self.move_cursor_to(pos, input.shift);
                    }
                    self.dragging = true;
                }
            }
        } else if self.dragging && input.left_down {
            if let Some(m) = input.mouse {
                if m.x < tx && self.cursor > 0 {
                    self.scroll = self.scroll.saturating_sub(1);
                    let pos = self.cursor - 1;
                    self.move_cursor_to(pos, true);
                } else if m.x > tx + tw {
                    let pos = (self.clicked_pos(font, tx, tw, tx + tw) + 1).min(self.char_count());
                    self.move_cursor_to(pos, true);
                } else {
                    let pos = self.clicked_pos(font, tx, tw, m.x);
                    self.move_cursor_to(pos, true);
                }
            }
        }

        if (self.cursor, self.anchor) != was {
            self.push_keyboard();
        }
    }

    pub fn focus(&mut self) {
        self.focused = true;
        self.pending_focus = true;
        self.cursor = self.char_count();
        self.anchor = self.cursor;
    }

    pub fn update(&mut self, p: &mut Painter, ctx: &ScreenCtx, x: f32, y: f32, w: f32, h: f32) {
        self.update_with(p, ctx, x, y, w, h, |_, _| false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_with(
        &mut self,
        p: &mut Painter,
        ctx: &ScreenCtx,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        intercept: impl FnMut(&mut TextBox, EditKey) -> bool,
    ) {
        let ring = focus::next(true);
        self.handle_mouse(ctx.input, &p.atlas.font, x, y, w, h);
        let took = std::mem::take(&mut self.pending_focus)
            || (ctx.input.left_click && ctx.hovering(x, y, w, h));
        if took {
            focus::claim();
        }
        if focus::enabled() {
            self.focused = ring || took;
        } else if took {
            self.focused = true;
        }
        #[cfg(any(target_os = "android", target_arch = "wasm32"))]
        if crate::platform::keyboard::soft() && ctx.input.left_click && !took && self.focused {
            self.focused = false;
            if ring {
                focus::clear();
            }
            crate::platform::keyboard::tap_gave_up();
        }
        #[cfg(feature = "mobile_ui")]
        if self.focused {
            keyboard_lift::note_focused_field(y + h);
        }
        self.handle_edits_validated(ctx.input, &p.atlas.font, intercept);
        self.draw(p, x, y, w, h);
    }

    pub(crate) fn scroll_to_caret(&mut self, font: &Font, w: f32) -> usize {
        self.scroll = self.scroll.min(self.cursor);
        let mut start = self.byte_index(self.scroll);
        let caret_b = self.byte_index(self.cursor);
        let mut caret_w = font.width_str(&self.text[start..caret_b]);
        while caret_w > w && self.scroll < self.cursor {
            let Some(c) = self.text[start..].chars().next() else {
                break;
            };
            caret_w -= font.advance(c, false);
            start += c.len_utf8();
            self.scroll += 1;
        }
        start
    }

    pub(in crate::gui) fn handle_read_only(&mut self, input: &GuiInput) {
        if !self.focused {
            return;
        }
        if input.select_all {
            self.select_all();
        } else if input.copy {
            clipboard::set(&self.selected_text());
        }
    }

    pub fn draw(&mut self, p: &mut Painter, x: f32, y: f32, w: f32, h: f32) {
        self.draw_formatted(p, x, y, w, h, &[]);
    }

    pub(in crate::gui) fn draw_formatted(
        &mut self,
        p: &mut Painter,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        spans: &[Span],
    ) {
        if self.browser_keyboard {
            #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
            {
                let (s, ox, oy) = p.xform();
                crate::platform::keyboard::arm_at(
                    (x * s + ox) * p.scale,
                    (y * s + oy) * p.scale,
                    w * s * p.scale,
                    h * s * p.scale,
                );
            }
        }
        if self.bordered {
            let frame_color = if self.focused {
                0xFFFF_FFFF
            } else {
                0xFFA0_A0A0
            };
            p.fill(x - 1.0, y - 1.0, w + 2.0, h + 2.0, frame_color);
            p.fill(x, y, w, h, 0xFF00_0000);
        }
        let font = &p.atlas.font;
        let (tx, text_y) = self.text_origin(font, x, y, w, h);
        let w = self.text_width(w);

        let start = self.scroll_to_caret(font, w);

        let mut shown_w = 0.0;
        let mut end = start;
        for c in self.text[start..].chars() {
            let a = font.advance(c, false);
            if shown_w + a > w {
                break;
            }
            shown_w += a;
            end += c.len_utf8();
        }
        let shown = &self.text[start..end];
        let at = |n: usize| byte_at(shown, n);

        let shadow = !self.no_shadow;
        if self.text.is_empty() && !self.focused {
            p.text_plain(&self.placeholder, tx, text_y, 0x707070, shadow);
        } else {
            let styled: usize = spans.iter().map(|s| s.text.chars().count()).sum();
            if styled > 0 && styled == self.char_count() {
                let end = self.scroll + shown.chars().count();
                let visible = crate::gui::chat::slice_spans(spans, self.scroll, end);
                p.text(&visible, tx, text_y, shadow);
            } else {
                p.text_plain(shown, tx, text_y, self.color, shadow);
            }
            let (sa, sb) = self.selection_range();
            if sa != sb {
                let a = at(sa.max(self.scroll) - self.scroll);
                let b = at(sb.max(self.scroll) - self.scroll);
                let mid = &shown[a..b];
                let x0 = tx + font.width_str(&shown[..a]);
                let x1 = (x0 + font.width_str(mid)).min(tx + w);
                draw_selection(p, mid, x0, x1, text_y, text_y - 1.0, text_y + 10.0);
            }
        }

        let len = self.char_count();
        if let Some(suggestion) = &self.suggestion
            && self.cursor >= len
            && len < self.max_len
        {
            p.text_plain(suggestion, tx + shown_w, text_y, 0x808080, shadow);
        }

        if self.focused && blink_on(p.frame) {
            let cx = tx + font.width_str(&shown[..at(self.cursor - self.scroll)]);
            draw_caret(
                p,
                cx,
                text_y,
                self.cursor >= len,
                self.color,
                shadow,
                (-1.0, 10.0),
            );
        }
    }
}

#[derive(Default)]
pub struct MultiLineTextBox {
    pub inner: TextBox,
    lines: Vec<std::ops::Range<usize>>,
    width: f32,
    stale: bool,
    pub line_limit: usize,
}

const LINE_SEEK_PIXEL_BIAS: f32 = 2.0;
const TEXT_AREA_PADDING: f32 = 4.0;

pub(crate) fn vanilla_lines(
    font: &Font,
    text: &str,
    max_width: f32,
    out: &mut Vec<std::ops::Range<usize>>,
) {
    out.clear();
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let max_width = max_width.max(1.0);
    let mut start = 0usize;
    while start < len {
        let mut width = 0.0f32;
        let mut last_space: Option<usize> = None;
        let mut had_width = false;
        let mut split: Option<usize> = None;
        for (i, &c) in chars.iter().enumerate().skip(start) {
            if c == '\n' {
                split = Some(i);
                break;
            }
            if c == ' ' {
                last_space = Some(i);
            }
            let w = font.advance(c, false);
            width += w;
            if had_width && width > max_width {
                split = Some(last_space.unwrap_or(i));
                break;
            }
            had_width |= w != 0.0;
        }
        let Some(split) = split else {
            out.push(start..len);
            break;
        };
        out.push(start..split);
        start = if matches!(chars.get(split), Some(' ' | '\n')) {
            split + 1
        } else {
            split
        };
    }
    if text.is_empty() {
        out.push(0..0);
    } else if text.ends_with('\n') {
        out.push(len..len);
    }
}

fn plain_index_at_width(font: &Font, s: &str, width: f32) -> usize {
    let mut acc = 0.0f32;
    let mut n = 0;
    for c in s.chars() {
        acc += font.advance(c, false);
        if acc > width {
            break;
        }
        n += 1;
    }
    n
}

impl MultiLineTextBox {
    pub fn new(max_len: usize, line_limit: usize) -> MultiLineTextBox {
        let mut inner = TextBox::new(max_len, "");
        inner.multiline = true;
        MultiLineTextBox {
            inner,
            lines: Vec::new(),
            width: 0.0,
            stale: true,
            line_limit,
        }
    }

    pub fn code(max_len: usize) -> MultiLineTextBox {
        let mut b = MultiLineTextBox::new(max_len, 0);
        b.inner.raw = true;
        b.inner.browser_keyboard = false;
        b.inner.keyboard = crate::platform::keyboard::Kind::Raw;
        b
    }

    pub fn insert_code(&mut self, s: &str) -> bool {
        let changed = self.inner.insert(s, None);
        self.stale |= changed;
        changed
    }

    pub fn caret_row(&mut self, font: &Font, width: f32) -> usize {
        self.relayout(font, width);
        Self::line_at(&self.lines, self.inner.cursor)
    }

    pub fn text(&self) -> &str {
        &self.inner.text
    }

    pub fn set_text(&mut self, s: &str) {
        self.inner
            .replace_text(s.chars().take(self.inner.max_len).collect());
        self.stale = true;
        self.inner.push_keyboard();
    }

    fn relayout(&mut self, font: &Font, width: f32) {
        if !self.stale && self.width == width {
            return;
        }
        vanilla_lines(font, &self.inner.text, width, &mut self.lines);
        self.width = width;
        self.stale = false;
    }

    pub fn line_count(&mut self, font: &Font, width: f32) -> usize {
        self.relayout(font, width);
        self.lines.len()
    }

    fn line_at(lines: &[std::ops::Range<usize>], cursor: usize) -> usize {
        lines
            .iter()
            .position(|r| r.start <= cursor && cursor <= r.end)
            .unwrap_or(lines.len().saturating_sub(1))
    }

    fn len(&self) -> usize {
        self.inner.char_count()
    }

    fn seek(&mut self, pos: usize, selecting: bool) {
        self.inner.move_cursor_to(pos.min(self.len()), selecting);
    }

    fn insert(&mut self, s: &str, font: &Font, width: f32) -> bool {
        let (lo, hi) = self.inner.selection_range();
        if s.is_empty() && lo == hi {
            return false;
        }
        let raw = self.inner.raw;
        let room = self.inner.max_len.saturating_sub(self.len());
        let add: String = s
            .chars()
            .filter(|&c| {
                if raw {
                    code_char(c)
                } else {
                    allowed_char(c) || c == '\n'
                }
            })
            .take(room)
            .collect();
        let (bl, bh) = (self.inner.byte_index(lo), self.inner.byte_index(hi));
        let mut candidate = String::with_capacity(self.inner.text.len() + add.len());
        candidate.push_str(&self.inner.text[..bl]);
        candidate.push_str(&add);
        candidate.push_str(&self.inner.text[bh..]);
        if self.line_limit > 0 {
            vanilla_lines(font, &candidate, width, &mut self.lines);
            self.stale = true;
            if self.lines.len() > self.line_limit {
                return false;
            }
        }
        self.inner.text = candidate;
        self.inner.cursor = lo + add.chars().count();
        self.inner.anchor = self.inner.cursor;
        self.stale = true;
        true
    }

    fn delete(&mut self, dir: isize, font: &Font, width: f32) -> bool {
        if self.inner.cursor == self.inner.anchor {
            self.inner.anchor = self.inner.cursor.saturating_add_signed(dir).min(self.len());
        }
        self.insert("", font, width)
    }

    fn previous_word(&self) -> std::ops::Range<usize> {
        let chars: Vec<char> = self.inner.text.chars().collect();
        if chars.is_empty() {
            return 0..0;
        }
        let mut start = self.inner.cursor.min(chars.len() - 1);
        while start > 0 && chars[start - 1].is_whitespace() {
            start -= 1;
        }
        while start > 0 && !chars[start - 1].is_whitespace() {
            start -= 1;
        }
        start..Self::word_end(&chars, start)
    }

    fn next_word(&self) -> std::ops::Range<usize> {
        let chars: Vec<char> = self.inner.text.chars().collect();
        if chars.is_empty() {
            return 0..0;
        }
        let mut start = self.inner.cursor.min(chars.len() - 1);
        while start < chars.len() && !chars[start].is_whitespace() {
            start += 1;
        }
        while start < chars.len() && chars[start].is_whitespace() {
            start += 1;
        }
        start..Self::word_end(&chars, start)
    }

    fn word_end(chars: &[char], from: usize) -> usize {
        let mut end = from;
        while end < chars.len() && !chars[end].is_whitespace() {
            end += 1;
        }
        end
    }

    fn seek_line(&mut self, offset: isize, selecting: bool, font: &Font, width: f32) {
        self.relayout(font, width);
        let row = Self::line_at(&self.lines, self.inner.cursor);
        let line = self.lines[row].clone();
        let x = font.width_str(char_slice(&self.inner.text, line.start..self.inner.cursor))
            + LINE_SEEK_PIXEL_BIAS;
        let target = row.saturating_add_signed(offset).min(self.lines.len() - 1);
        let target = self.lines[target].clone();
        let column = plain_index_at_width(font, char_slice(&self.inner.text, target.clone()), x);
        self.seek(target.start + column, selecting);
    }

    fn key(&mut self, key: EditKey, input: &GuiInput, font: &Font, width: f32) -> bool {
        let selecting = input.shift;
        let ctrl = input.edit_ctrl;
        match key {
            EditKey::Char(c) => {
                if (input.ctrl || ctrl) && !input.alt {
                    return false;
                }
                let mut buf = [0u8; 4];
                let ok = if self.inner.raw {
                    code_char(c)
                } else {
                    allowed_char(c)
                };
                ok && self.insert(c.encode_utf8(&mut buf), font, width)
            }
            EditKey::Enter => self.insert("\n", font, width),
            EditKey::Backspace => {
                let dir = if ctrl {
                    self.previous_word().start as isize - self.inner.cursor as isize
                } else {
                    -1
                };
                self.delete(dir, font, width)
            }
            EditKey::Delete => {
                let dir = if ctrl {
                    self.next_word().start as isize - self.inner.cursor as isize
                } else {
                    1
                };
                self.delete(dir, font, width)
            }
            EditKey::Right => {
                let pos = if ctrl {
                    self.next_word().start
                } else {
                    self.inner.cursor + 1
                };
                self.seek(pos, selecting);
                false
            }
            EditKey::Left => {
                let pos = if ctrl {
                    self.previous_word().start
                } else {
                    self.inner.cursor.saturating_sub(1)
                };
                self.seek(pos, selecting);
                false
            }
            EditKey::Down | EditKey::Up => {
                if !ctrl {
                    let offset = if key == EditKey::Down { 1 } else { -1 };
                    self.seek_line(offset, selecting, font, width);
                }
                false
            }
            EditKey::Home | EditKey::End => {
                self.relayout(font, width);
                let line = self.lines[Self::line_at(&self.lines, self.inner.cursor)].clone();
                let pos = match (key == EditKey::Home, ctrl) {
                    (true, true) => 0,
                    (true, false) => line.start,
                    (false, true) => self.len(),
                    (false, false) => line.end,
                };
                self.seek(pos, selecting);
                false
            }
        }
    }

    pub fn handle_input(&mut self, input: &GuiInput, font: &Font, width: f32) -> bool {
        self.relayout(font, width);
        if !self.inner.focused {
            let changed = self.inner.handle_input(input);
            self.stale |= changed;
            return changed;
        }
        crate::platform::keyboard::enter_is_text();

        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        let before = (self.line_limit > 0).then(|| {
            (
                self.inner.text.clone(),
                self.inner.cursor,
                self.inner.anchor,
            )
        });
        let (mut changed, live) = self.inner.frame_input(input, None);
        self.stale |= changed;
        #[cfg(any(target_arch = "wasm32", target_os = "android"))]
        if changed && let Some((text, cursor, anchor)) = before {
            vanilla_lines(font, &self.inner.text, width, &mut self.lines);
            self.stale = true;
            if self.lines.len() > self.line_limit {
                self.inner.text = text;
                self.inner.cursor = cursor;
                self.inner.anchor = anchor;
                #[cfg(target_arch = "wasm32")]
                self.inner.push_keyboard();
                changed = false;
            }
        }
        if !live {
            return changed;
        }
        let was = (self.inner.cursor, self.inner.anchor);
        let mut edited = false;
        if input.select_all {
            self.inner.cursor = self.len();
            self.inner.anchor = 0;
        } else if input.copy {
            clipboard::set(&self.inner.selected_text());
        } else if input.paste {
            let text = clipboard::get();
            let text = if self.inner.raw {
                code_text(&text)
            } else {
                text
            };
            edited |= self.insert(&text, font, width);
        } else if input.cut {
            clipboard::set(&self.inner.selected_text());
            edited |= self.insert("", font, width);
        }
        if self.inner.take_browser_backspace() {
            edited |= self.key(EditKey::Backspace, input, font, width);
        }
        for &key in &input.edits {
            edited |= self.key(key, input, font, width);
        }
        if input.page_up {
            self.seek(0, input.shift);
        } else if input.page_down {
            self.seek(self.len(), input.shift);
        }
        if edited || (self.inner.cursor, self.inner.anchor) != was {
            self.inner.push_keyboard();
        }
        changed |= edited;
        changed
    }

    pub fn handle_mouse(&mut self, input: &GuiInput, font: &Font, x: f32, y: f32, width: f32) {
        self.relayout(font, width);
        let rows = if self.line_limit > 0 {
            self.line_limit
        } else {
            self.lines.len() + 1
        };
        let area = [
            x - TEXT_AREA_PADDING,
            y - TEXT_AREA_PADDING,
            width + 2.0 * TEXT_AREA_PADDING,
            rows as f32 * LINE_HEIGHT + 2.0 * TEXT_AREA_PADDING,
        ];
        self.handle_mouse_in(input, font, x, y, width, area);
    }

    pub fn handle_mouse_in(
        &mut self,
        input: &GuiInput,
        font: &Font,
        x: f32,
        y: f32,
        width: f32,
        area: [f32; 4],
    ) {
        let was = (self.inner.cursor, self.inner.anchor);
        if input.left_release {
            self.inner.dragging = false;
        }
        let Some(m) = input.mouse else { return };
        let [ax, ay, aw, ah] = area;
        let inside = m.x >= ax && m.x < ax + aw && m.y >= ay && m.y < ay + ah;
        if input.left_click {
            if inside {
                crate::platform::keyboard::note_tap(true);
            } else if self.inner.focused {
                crate::platform::keyboard::note_tap(false);
            }
            if !inside {
                return;
            }
            if input.double_click || input.triple_click {
                let word = self.previous_word();
                self.seek(word.start, false);
                self.seek(word.end, true);
            } else {
                self.seek_point(font, x, y, width, m.x, m.y, input.shift);
            }
            self.inner.dragging = true;
        } else if self.inner.dragging && input.left_down {
            self.seek_point(font, x, y, width, m.x, m.y, true);
        }
        if (self.inner.cursor, self.inner.anchor) != was {
            self.inner.push_keyboard();
        }
    }

    #[allow(clippy::too_many_arguments, reason = "a point against a text column")]
    fn seek_point(
        &mut self,
        font: &Font,
        x: f32,
        y: f32,
        width: f32,
        mx: f32,
        my: f32,
        selecting: bool,
    ) {
        self.relayout(font, width);
        let left = (mx - x).floor();
        let row = ((my - y) / LINE_HEIGHT).floor().max(0.0) as usize;
        let line = self.lines[row.min(self.lines.len() - 1)].clone();
        let column = plain_index_at_width(font, char_slice(&self.inner.text, line.clone()), left);
        self.seek(line.start + column, selecting);
    }

    pub fn draw(&mut self, p: &mut Painter, x: f32, y: f32, width: f32, color: u32) {
        self.draw_rows(p, x, y, width, color, 0, usize::MAX);
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    pub fn draw_rows(
        &mut self,
        p: &mut Painter,
        x: f32,
        y: f32,
        width: f32,
        color: u32,
        first: usize,
        count: usize,
    ) {
        self.relayout(&p.atlas.font, width);
        let end = first.saturating_add(count).min(self.lines.len());
        if first >= end {
            return;
        }
        let (sa, sb) = self.inner.selection_range();
        let cursor = self.inner.cursor;
        let len = self.len();
        let caret_row = Self::line_at(&self.lines, cursor);
        let shadow = false;
        let text = self.inner.text.as_str();
        for row in first..end {
            let range = self.lines[row].clone();
            let line = char_slice(text, range.clone());
            let ly = y + (row - first) as f32 * LINE_HEIGHT;
            p.text_plain(line, x, ly, color, shadow);
            if sa != sb && sa <= range.end && range.start <= sb {
                let a = sa.max(range.start);
                let x0 = x + p.atlas.font.width_str(char_slice(text, range.start..a));
                let x1 = if sb > range.end {
                    x + width + TEXT_AREA_PADDING
                } else {
                    x + p.atlas.font.width_str(char_slice(text, range.start..sb))
                };
                let mid = char_slice(text, a..sb.min(range.end));
                draw_selection(p, mid, x0, x1, ly, ly, ly + LINE_HEIGHT);
            }
            if row == caret_row && self.inner.focused && blink_on(p.frame) {
                let cx = x + p
                    .atlas
                    .font
                    .width_str(char_slice(text, range.start..cursor));
                if cursor < len {
                    draw_insert_caret(p, cx, ly, LINE_HEIGHT + 1.0, color);
                } else {
                    draw_append_caret(p, cx, ly, color, shadow);
                }
            }
        }
    }
}

pub(crate) fn code_char(c: char) -> bool {
    ((c as u32) >= 32 || c == '\n') && c != '\u{7f}'
}

pub(crate) fn code_text(s: &str) -> String {
    let s = s.strip_prefix('\u{feff}').unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            '\t' => out.push_str("    "),
            c if code_char(c) => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
fn flat_index(text: &str, i: usize) -> usize {
    text.chars().take(i).filter(|&c| c != '\n').count()
}

#[cfg(target_arch = "wasm32")]
fn unflat_index(text: &str, k: usize, after_breaks: bool) -> usize {
    let mut seen = 0usize;
    for (i, c) in text.chars().enumerate() {
        if seen == k && (!after_breaks || c != '\n') {
            return i;
        }
        if c != '\n' {
            seen += 1;
        }
    }
    text.chars().count()
}

pub(crate) fn byte_at(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(i, _)| i)
}

pub(crate) fn char_slice(s: &str, r: std::ops::Range<usize>) -> &str {
    let a = byte_at(s, r.start);
    let b = a + byte_at(&s[a..], r.end.saturating_sub(r.start));
    &s[a..b]
}

pub(crate) fn blink_on(frame: u32) -> bool {
    (frame / 6) % 2 == 0
}

pub(crate) fn draw_caret(
    p: &mut Painter,
    x: f32,
    y: f32,
    append: bool,
    color: u32,
    shadow: bool,
    insert: (f32, f32),
) {
    if append {
        draw_append_caret(p, x, y, color, shadow);
    } else {
        draw_insert_caret(p, x + insert.0, y, insert.1, color);
    }
}

pub(crate) fn draw_append_caret(p: &mut Painter, x: f32, y: f32, color: u32, shadow: bool) {
    p.text_plain("_", x, y, color, shadow);
}

pub(crate) fn draw_insert_caret(p: &mut Painter, x: f32, y: f32, line_height: f32, color: u32) {
    p.fill(x, y - 1.0, 1.0, line_height + 1.0, color | 0xFF00_0000);
}

pub(crate) fn draw_selection(
    p: &mut Painter,
    text: &str,
    x0: f32,
    x1: f32,
    text_y: f32,
    top: f32,
    bottom: f32,
) {
    p.fill(x0, top, (x1 - x0).max(1.0), bottom - top, 0xFFFF_FFFF);
    p.text_plain(text, x0, text_y, 0x000000, false);
}

pub(crate) fn allowed_char(c: char) -> bool {
    c != '\u{a7}' && (c as u32) >= 32 && c != '\u{7f}'
}

fn strip_format_codes(s: &str) -> String {
    let mut chars = s.chars().filter(|&c| c != '\r').peekable();
    let mut out = String::with_capacity(s.len());
    while let Some(c) = chars.next() {
        if c == '\u{a7}'
            && chars
                .next_if(|n| {
                    n.is_ascii_hexdigit() || matches!(n.to_ascii_lowercase(), 'k'..='o' | 'r')
                })
                .is_some()
        {
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(feature = "audio")]
pub(in crate::gui) fn play_click() {
    play_ui("ui.button.click");
}

#[cfg(feature = "audio")]
pub(in crate::gui) fn play_ui(event: &str) {
    crate::audio::play(event, crate::audio::SoundCategory::Ui, 0.25, 1.0);
}

#[derive(Clone, Copy, Debug)]
pub struct HeaderFooter {
    pub header_h: f32,
    pub footer_h: f32,
}

const CONTENT_MARGIN_TOP: f32 = 30.0;

impl HeaderFooter {
    pub const DEFAULT_H: f32 = 33.0;

    pub const fn new(header_h: f32, footer_h: f32) -> HeaderFooter {
        HeaderFooter { header_h, footer_h }
    }

    pub fn title_y(&self) -> f32 {
        ((self.header_h - LINE_HEIGHT) / 2.0).floor()
    }

    pub fn footer_y(&self, vh: f32) -> f32 {
        vh - self.footer_h + ((self.footer_h - WIDGET_HEIGHT) / 2.0).round()
    }

    pub fn content_rect(&self, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
        (
            0.0,
            self.header_h,
            vw,
            (vh - self.header_h - self.footer_h).max(0.0),
        )
    }

    pub fn content_y(&self, vh: f32, content_h: f32) -> f32 {
        (self.header_h + CONTENT_MARGIN_TOP).min(vh - self.footer_h - content_h)
    }
}

const LOADING_DOTS: [&str; 4] = ["O o o", "o O o", "o o O", "o O o"];
const LOADING_DOTS_MS: u64 = 300;
pub(in crate::gui) const LOADING_DOTS_H: f32 = 2.0 * LINE_HEIGHT + 10.0;

pub(in crate::gui) fn loading_dots(p: &mut Painter, message: &str, center_x: f32, y: f32, ms: u64) {
    p.text_centered(message, center_x, y + 2.0, 0xFFFFFF, true);
    let dots = LOADING_DOTS[(ms / LOADING_DOTS_MS) as usize % LOADING_DOTS.len()];
    p.text_centered(
        dots,
        center_x,
        y + LOADING_DOTS_H - LINE_HEIGHT - 2.0,
        0x808080,
        true,
    );
}

pub fn centered_x(vw: f32) -> f32 {
    ((vw - WIDGET_WIDTH_BIG) / 2.0).floor()
}

pub(in crate::gui) const FOOTER_W: f32 = 150.0;
pub(in crate::gui) const FOOTER_GAP: f32 = 8.0;

pub(in crate::gui) fn centered_row_x(vw: f32, total_w: f32) -> f32 {
    ((vw - total_w) / 2.0).floor()
}

pub(crate) fn wrap(p: &Painter, lines: &[&str], w: f32) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let mut cur = String::new();
        for word in line.split(' ') {
            let next = if cur.is_empty() {
                word.to_owned()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && p.atlas.font.width_str(&next) > w - 4.0 {
                out.push(std::mem::replace(&mut cur, word.to_owned()));
            } else {
                cur = next;
            }
        }
        out.push(cur);
    }
    out
}

pub const WIDGET_HEIGHT: f32 = 20.0;

pub const TAB_BAR_H: f32 = 24.0;

pub fn tab_bar(p: &mut Painter, ctx: &ScreenCtx, labels: &[&str], current: usize) -> Option<usize> {
    tab_bar_with(p, ctx, labels, current, |_| true)
}

pub fn tab_layout(vw: f32, count: usize) -> (f32, f32) {
    const MAX_W: f32 = 400.0;
    const MARGIN: f32 = 14.0;
    let even = |n: f32| (n / 2.0).ceil() * 2.0;
    let tabs_w = (MAX_W.min(vw) - 2.0 * MARGIN).floor();
    let tab_w = even((tabs_w / count.max(1) as f32).floor());
    let x0 = even(((vw - tabs_w) / 2.0).floor());
    (x0, tab_w)
}

pub fn tab_bar_with(
    p: &mut Painter,
    ctx: &ScreenCtx,
    labels: &[&str],
    current: usize,
    active: impl Fn(usize) -> bool,
) -> Option<usize> {
    const INACTIVE: u32 = 0xA0_A0A0;
    let (x0, tab_w) = tab_layout(ctx.vw, labels.len());
    let right = x0 + tab_w * labels.len() as f32;
    p.sprite("header_separator", 0.0, TAB_BAR_H - 2.0, x0, 2.0);
    p.sprite(
        "header_separator",
        right,
        TAB_BAR_H - 2.0,
        (ctx.vw - right).max(0.0),
        2.0,
    );

    let mut picked = None;
    for (i, label) in labels.iter().enumerate() {
        let x = x0 + i as f32 * tab_w;
        let selected = i == current;
        let enabled = active(i);
        let color = if enabled { 0xFF_FFFF } else { INACTIVE };
        let hovered = ctx.hovering(x, 0.0, tab_w, TAB_BAR_H);
        let sprite = match (selected, false) {
            (true, false) => "widget/tab_selected",
            (true, true) => "widget/tab_selected_highlighted",
            (false, false) => "widget/tab",
            (false, true) => "widget/tab_highlighted",
        };
        p.sprite(sprite, x, 0.0, tab_w, TAB_BAR_H);
        let text_w = p.atlas.font.width_str(label);
        if selected {
            p.sprite(
                "menu_background",
                x + 2.0,
                2.0,
                tab_w - 4.0,
                TAB_BAR_H - 2.0,
            );
            let line_w = text_w.min(tab_w - 4.0);
            p.fill(
                x + ((tab_w - line_w) / 2.0).floor(),
                TAB_BAR_H - 2.0,
                line_w,
                1.0,
                0xFF00_0000 | color,
            );
        }
        let top = if selected { 0.0 } else { 3.0 };
        let y = ((top + TAB_BAR_H - LINE_HEIGHT) / 2.0).floor() + 1.0;
        p.text_plain(label, x + ((tab_w - text_w) / 2.0).floor(), y, color, true);
        if !selected && enabled && hovered && ctx.input.left_click {
            picked = Some(i);
            #[cfg(feature = "audio")]
            play_click();
        }
    }
    picked
}

pub const WIDGET_WIDTH_BIG: f32 = 200.0;

const TEXT_MARGIN: f32 = 2.0;

const LABEL_ACTIVE: u32 = crate::text::WHITE;

const LABEL_INACTIVE: u32 = 0xA0A0A0;

const HANDLE_WIDTH: f32 = 8.0;

pub(in crate::gui) fn draw_label_spans(
    p: &mut Painter,
    label: &[Span],
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let lw = p.atlas.font.width(label);
    let (left, right) = (x + TEXT_MARGIN, x + w - TEXT_MARGIN);
    let top = ((y + y + h - LINE_HEIGHT) / 2.0 + 1.0).floor();
    let room = right - left;
    if lw > room {
        use std::f64::consts::{FRAC_PI_2, TAU};
        let hidden = f64::from(lw - room);
        let time = crate::platform::time::epoch().elapsed().as_secs_f64();
        let period = (hidden * 0.5).max(3.0);
        let alpha = (FRAC_PI_2 * (TAU * time / period).cos()).sin() / 2.0 + 0.5;
        let clip = p.push_clip(left, y, room, h);
        p.text(label, left - (alpha * hidden).trunc() as f32, top, true);
        p.pop_clip(clip);
        return;
    }
    let cx = (x + w / 2.0).clamp(left + lw / 2.0, right - lw / 2.0);
    p.text(label, (cx - lw / 2.0).floor(), top, true);
}

pub(in crate::gui) fn draw_button_spans(
    p: &mut Painter,
    ctx: &ScreenCtx,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &[Span],
    active: bool,
) -> bool {
    let hovered = ctx.hovering(x, y, w, h);
    let focused = focus::next(active) && focus::by_keyboard();
    let sprite = match (active, hovered || focused) {
        (false, _) => "widget/button_disabled",
        (true, false) => "widget/button",
        (true, true) => "widget/button_highlighted",
    };
    p.sprite(sprite, x, y, w, h);
    if active {
        draw_label_spans(p, label, x, y, w, h);
    } else {
        let greyed: Vec<Span> = label
            .iter()
            .map(|s| Span {
                text: s.text.clone(),
                style: Style {
                    color: LABEL_INACTIVE,
                    ..s.style
                },
            })
            .collect();
        draw_label_spans(p, &greyed, x, y, w, h);
    }
    let clicked = active && click_in(ctx, x, y, w, h);
    #[cfg(not(feature = "mobile_ui"))]
    if clicked {
        focus::claim();
    }
    let pressed = clicked || (active && focused && ctx.input.select);
    #[cfg(feature = "audio")]
    if pressed {
        play_click();
    }
    pressed
}

pub struct Button<'a> {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub label: &'a str,
    pub active: bool,
}

impl<'a> Button<'a> {
    pub fn new(x: f32, y: f32, w: f32, h: f32, label: &'a str) -> Button<'a> {
        Button {
            x,
            y,
            w,
            h,
            label,
            active: true,
        }
    }

    pub fn draw(&self, p: &mut Painter, ctx: &ScreenCtx) -> bool {
        let label = [Span::colored(self.label, LABEL_ACTIVE)];
        draw_button_spans(p, ctx, self.x, self.y, self.w, self.h, &label, self.active)
    }
}

#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn icon_button(
    p: &mut Painter,
    ctx: &ScreenCtx,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    icon: &str,
    (icon_w, icon_h): (f32, f32),
) -> bool {
    let pressed = draw_button_spans(p, ctx, x, y, w, h, &[], true);
    let half = |n: f32| (n / 2.0).floor();
    p.sprite(
        icon,
        x + half(w) - half(icon_w),
        y + half(h) - half(icon_h),
        icon_w,
        icon_h,
    );
    pressed
}

pub(in crate::gui) fn click_in(ctx: &ScreenCtx, x: f32, y: f32, w: f32, h: f32) -> bool {
    #[cfg(not(feature = "mobile_ui"))]
    return ctx.hovering(x, y, w, h) && ctx.input.left_click;
    #[cfg(feature = "mobile_ui")]
    return ctx.hovering(x, y, w, h)
        && ctx.input.left_release
        && touch_tap::pressed_in(x, y, w, h)
        && !touch_tap::scrolled()
        && !touch_tap::held(ctx.input.time);
}

#[cfg(feature = "mobile_ui")]
pub(in crate::gui) mod keyboard_lift {
    use std::sync::atomic::{AtomicU32, Ordering};

    const NONE: u32 = u32::MAX;
    const MARGIN: f32 = 6.0;

    static FIELD_BOTTOM: AtomicU32 = AtomicU32::new(NONE);
    static LIFT: AtomicU32 = AtomicU32::new(0);

    pub(in crate::gui) fn note_focused_field(bottom: f32) {
        FIELD_BOTTOM.store(bottom.to_bits(), Ordering::Relaxed);
    }

    pub(in crate::gui) fn begin(enabled: bool, vh: f32, inset: f32, held: bool) -> f32 {
        let bottom = FIELD_BOTTOM.swap(NONE, Ordering::Relaxed);
        if enabled && held {
            return current();
        }
        let lift = if enabled && inset > 0.0 && bottom != NONE {
            let keyboard_top = vh - inset;
            (f32::from_bits(bottom) + MARGIN - keyboard_top).clamp(0.0, inset)
        } else {
            0.0
        };
        let lift = lift.floor();
        LIFT.store(lift.to_bits(), Ordering::Relaxed);
        lift
    }

    pub(in crate::gui) fn current() -> f32 {
        f32::from_bits(LIFT.load(Ordering::Relaxed))
    }
}

#[cfg(feature = "mobile_ui")]
pub(in crate::gui) mod touch_tap {
    use bevy::math::Vec2;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

    const NONE: u64 = u64::MAX;
    static PRESS: AtomicU64 = AtomicU64::new(NONE);
    static SCROLLED: AtomicBool = AtomicBool::new(false);
    static PRESS_TIME: AtomicU32 = AtomicU32::new(0);

    pub(in crate::gui) fn note_press(at: Option<Vec2>, now: f32) {
        PRESS_TIME.store(now.to_bits(), Ordering::Relaxed);
        let packed = match at {
            Some(p) => ((p.x.to_bits() as u64) << 32) | p.y.to_bits() as u64,
            None => NONE,
        };
        PRESS.store(packed, Ordering::Relaxed);
        SCROLLED.store(false, Ordering::Relaxed);
        super::SLIDER_PENDING.store(0, Ordering::Relaxed);
    }

    pub(in crate::gui) fn press_pos() -> Option<Vec2> {
        let packed = PRESS.load(Ordering::Relaxed);
        if packed == NONE {
            return None;
        }
        Some(Vec2::new(
            f32::from_bits((packed >> 32) as u32),
            f32::from_bits(packed as u32) + super::keyboard_lift::current(),
        ))
    }

    pub(in crate::gui) fn pressed_in(x: f32, y: f32, w: f32, h: f32) -> bool {
        let Some(at) = press_pos() else {
            return false;
        };
        at.x >= x && at.x < x + w && at.y >= y && at.y < y + h
    }

    pub(in crate::gui) fn mark_scrolled() {
        SCROLLED.store(true, Ordering::Relaxed);
    }

    pub(in crate::gui) fn scrolled() -> bool {
        SCROLLED.load(Ordering::Relaxed)
    }

    pub(in crate::gui) fn held(now: f32) -> bool {
        now - f32::from_bits(PRESS_TIME.load(Ordering::Relaxed))
            >= crate::gui::render::LONG_PRESS_SECS
    }
}

#[cfg(feature = "mobile_ui")]
static SLIDER_PENDING: AtomicU32 = AtomicU32::new(0);

static SLIDER_DRAG: AtomicU32 = AtomicU32::new(0);

static SLIDER_DRAG_SCALE: AtomicU32 = AtomicU32::new(0);

static SLIDER_MOUSE_ACTIVE: AtomicU32 = AtomicU32::new(0);

pub(in crate::gui) fn slider_track_cursor(
    id: u32,
    scale: f32,
    hovered: bool,
    input: &GuiInput,
) -> bool {
    if input.left_release && SLIDER_DRAG.load(Ordering::Relaxed) == id {
        SLIDER_DRAG.store(0, Ordering::Relaxed);
        super::flush_pending_options();
    }
    if SLIDER_DRAG.load(Ordering::Relaxed) == id
        && SLIDER_DRAG_SCALE.load(Ordering::Relaxed) != scale.to_bits()
    {
        SLIDER_DRAG.store(0, Ordering::Relaxed);
        super::flush_pending_options();
        return false;
    }
    #[cfg(not(feature = "mobile_ui"))]
    if input.left_click && hovered {
        SLIDER_DRAG.store(id, Ordering::Relaxed);
        SLIDER_DRAG_SCALE.store(scale.to_bits(), Ordering::Relaxed);
        return true;
    }
    #[cfg(feature = "mobile_ui")]
    if touch_slider_claims(id, scale, hovered, input) {
        return true;
    }
    input.left_down && SLIDER_DRAG.load(Ordering::Relaxed) == id
}

#[cfg(feature = "mobile_ui")]
fn touch_slider_claims(id: u32, scale: f32, hovered: bool, input: &GuiInput) -> bool {
    const SLIDER_DRAG_THRESHOLD: f32 = 4.0;

    if input.left_click {
        if hovered {
            SLIDER_PENDING.store(id, Ordering::Relaxed);
        }
        return false;
    }
    if SLIDER_PENDING.load(Ordering::Relaxed) != id {
        return false;
    }
    let (Some(at), Some(from)) = (input.mouse, touch_tap::press_pos()) else {
        return false;
    };
    if touch_tap::scrolled() {
        SLIDER_PENDING.store(0, Ordering::Relaxed);
        return false;
    }
    if input.left_release {
        SLIDER_PENDING.store(0, Ordering::Relaxed);
        return hovered;
    }
    let moved = at - from;
    if moved.x.abs() < SLIDER_DRAG_THRESHOLD || moved.x.abs() <= moved.y.abs() {
        return false;
    }
    SLIDER_PENDING.store(0, Ordering::Relaxed);
    SLIDER_DRAG.store(id, Ordering::Relaxed);
    SLIDER_DRAG_SCALE.store(scale.to_bits(), Ordering::Relaxed);
    true
}

pub(in crate::gui) fn slider_dragging() -> bool {
    SLIDER_DRAG.load(Ordering::Relaxed) != 0
}

fn map(v: f32, a: f32, b: f32, c: f32, d: f32) -> f32 {
    c + (d - c) * (v - a) / (b - a)
}

pub fn slider_fraction(value: i32, min: i32, max: i32) -> f32 {
    if max <= min {
        return 0.0;
    }
    if value <= min {
        return 0.0;
    }
    if value >= max {
        return 1.0;
    }
    map(value as f32 + 0.5, min as f32, max as f32 + 1.0, 0.0, 1.0)
}

pub fn slider_value_from_fraction(fraction: f32, min: i32, max: i32) -> i32 {
    let f = if fraction >= 1.0 {
        0.999_989_99
    } else {
        fraction.max(0.0)
    };
    let v = map(f, 0.0, 1.0, min as f32, max as f32 + 1.0).floor() as i32;
    v.clamp(min, max)
}

pub fn slider_value_from_mouse(mouse_x: f32, x: f32, w: f32, min: i32, max: i32) -> i32 {
    let travel = w - HANDLE_WIDTH;
    if travel <= 0.0 {
        return min;
    }
    let fraction = ((mouse_x - (x + HANDLE_WIDTH / 2.0)) / travel).clamp(0.0, 1.0);
    slider_value_from_fraction(fraction, min, max)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn draw_slider(
    p: &mut Painter,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    track_lit: bool,
    handle_lit: bool,
) {
    let track = if track_lit {
        "widget/slider_highlighted"
    } else {
        "widget/slider"
    };
    p.sprite(track, x, y, w, h);
    let handle = if handle_lit {
        "widget/slider_handle_highlighted"
    } else {
        "widget/slider_handle"
    };
    p.sprite(
        handle,
        x + (frac * (w - HANDLE_WIDTH)).floor(),
        y,
        HANDLE_WIDTH,
        h,
    );
}

#[cfg(any(self_update, feature = "benchmark_feature"))]
pub(in crate::gui) const BAR_H: f32 = 10.0;

#[cfg(any(self_update, feature = "benchmark_feature"))]
pub(in crate::gui) fn bar(p: &mut Painter, ctx: &ScreenCtx, y: f32, frac: f32) {
    let w = 220.0_f32.min(ctx.vw - 40.0).max(60.0).floor();
    let x = ((ctx.vw - w) * 0.5).floor();
    p.fill(x, y, w, BAR_H, 0xFF0A_0A0C);
    let filled = ((w - 2.0) * frac).floor();
    if filled >= 1.0 {
        p.fill(x + 1.0, y + 1.0, filled, BAR_H - 2.0, 0xFF4C_C46A);
    }
    p.outline(x, y, w, BAR_H, 0xFF6E_6E7A);
}

pub struct Slider<F: Fn(i32) -> String> {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub min: i32,
    pub max: i32,
    pub value: i32,
    pub label: F,
}

impl<F: Fn(i32) -> String> Slider<F> {
    pub fn draw(&self, p: &mut Painter, ctx: &ScreenCtx) -> i32 {
        self.draw_track(p, ctx)
    }

    fn draw_track(&self, p: &mut Painter, ctx: &ScreenCtx) -> i32 {
        let hovered = ctx.hovering(self.x, self.y, self.w, self.h);
        let focused = focus::next(true);
        let mut value = self.value.clamp(self.min, self.max);

        let track = slider_track_cursor(self.id, ctx.input.scale, hovered, ctx.input);
        if track && let Some(m) = ctx.mouse() {
            value = slider_value_from_mouse(m.x, self.x, self.w, self.min, self.max);
        }
        if track {
            #[cfg(not(feature = "mobile_ui"))]
            focus::claim();
            SLIDER_MOUSE_ACTIVE.store(self.id, Ordering::Relaxed);
        }
        if !focused && SLIDER_MOUSE_ACTIVE.load(Ordering::Relaxed) == self.id {
            SLIDER_MOUSE_ACTIVE.store(0, Ordering::Relaxed);
        }
        let dragging = SLIDER_DRAG.load(Ordering::Relaxed) == self.id;

        let track_lit = focused && SLIDER_MOUSE_ACTIVE.load(Ordering::Relaxed) != self.id;
        let frac = slider_fraction(value, self.min, self.max);
        draw_slider(
            p,
            self.x,
            self.y,
            self.w,
            self.h,
            frac,
            track_lit,
            hovered || dragging,
        );

        let label = (self.label)(value);
        draw_label_spans(
            p,
            &[Span::colored(label, LABEL_ACTIVE)],
            self.x,
            self.y,
            self.w,
            self.h,
        );
        value
    }

    pub fn draw_into(self, p: &mut Painter, ctx: &ScreenCtx, value: &mut u32) -> bool {
        let new = self.draw(p, ctx).clamp(self.min, self.max) as u32;
        let changed = new != *value;
        *value = new;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_pins_the_endpoints() {
        assert_eq!(slider_fraction(0, 0, 4), 0.0);
        assert_eq!(slider_fraction(4, 0, 4), 1.0);
        assert!((slider_fraction(2, 0, 4) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn fraction_round_trips_every_value() {
        for max in 1..=8 {
            for v in 0..=max {
                let f = slider_fraction(v, 0, max);
                assert_eq!(
                    slider_value_from_fraction(f, 0, max),
                    v,
                    "max {max} value {v}"
                );
            }
        }
    }

    #[test]
    fn mouse_maps_across_the_track() {
        let (x, w) = (100.0, 200.0);
        assert_eq!(slider_value_from_mouse(0.0, x, w, 0, 4), 0);
        assert_eq!(slider_value_from_mouse(x + 4.0, x, w, 0, 4), 0);
        assert_eq!(slider_value_from_mouse(x + w - 4.0, x, w, 0, 4), 4);
        assert_eq!(slider_value_from_mouse(x + w + 50.0, x, w, 0, 4), 4);
        assert_eq!(slider_value_from_mouse(x + 4.0 + 96.0, x, w, 0, 4), 2);
    }

    #[test]
    fn single_value_range_is_pinned() {
        assert_eq!(slider_fraction(0, 0, 0), 0.0);
        assert_eq!(slider_value_from_mouse(500.0, 0.0, 200.0, 0, 0), 0);
    }
}
