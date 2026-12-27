use std::fmt::{self, Write as _};

use crate::gui::confirmlink;
use crate::gui::focus;
use crate::gui::menu;
use crate::gui::multiplayer::{CONTENT_PAD, arrow_select};
use crate::gui::options::{draw_scrollbar, row_visible, scroll_masked};
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::widgets::{
    Button, HeaderFooter, TextBox, WIDGET_HEIGHT, centered_row_x, slider_track_cursor,
};
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::replay::play::{self, Status};
use crate::replay::store::{self, Entry};
use crate::text::LINE_HEIGHT;

const HEADER_H: f32 = 33.0;
const LAYOUT: HeaderFooter = HeaderFooter::new(HEADER_H, menu::GRID_FOOTER_H);
const ROW_W: f32 = 270.0;
const ROW_H: f32 = 36.0;
const TEXT_X: f32 = 3.0;
const GREY: u32 = 0x80_8080;
const RENAME_GAP: f32 = 4.0;
const DIALOG_BUTTON_W: f32 = 150.0;
const RENAME_MAX_LEN: usize = 64;

#[derive(Default)]
pub struct State {
    rows: Vec<Entry>,
    selected: Option<String>,
    scroll: f32,
    scroll_drag: Option<f32>,
    confirm_delete: Option<String>,
    renaming: Option<(String, TextBox)>,
    message: Option<(String, String)>,
    drag: Option<u32>,
}

impl State {
    pub fn open(&mut self) {
        *self = State::default();
        self.rows = store::scan();
    }

    pub fn controls_opened(&mut self) {
        self.drag = None;
    }

    fn rescan(&mut self) {
        self.rows = store::scan();
        if self
            .selected
            .as_ref()
            .is_some_and(|s| !self.rows.iter().any(|r| &r.name == s))
        {
            self.selected = None;
        }
    }
}

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    menu::background(p, ctx.vw, ctx.vh);
    let st = &mut state.replays;

    #[cfg(target_arch = "wasm32")]
    if let Some((name, bytes)) = crate::platform::upload::take_replay() {
        match store::add_opened(name.clone(), bytes) {
            Ok(()) => {
                st.rescan();
                st.selected = Some(name);
            }
            Err(e) => st.message = Some((crate::lang::tr!("replay.open_failed").to_owned(), e)),
        }
    }

    if let Some((title, text)) = &st.message {
        let back = [label!("gui.back").to_owned()];
        if confirmlink::draw_box(p, ctx, title, text, None, &back, DIALOG_BUTTON_W).is_some()
            || ctx.input.escape
        {
            st.message = None;
        }
        return;
    }
    if let Some(name) = st.confirm_delete.clone() {
        let buttons = [
            label!("selectWorld.deleteButton").to_owned(),
            label!("gui.cancel").to_owned(),
        ];
        let title = crate::lang::tr!("replay.delete_question");
        let text = crate::lang::trf!("replay.delete_warning", name);
        let chosen = confirmlink::draw_box(p, ctx, title, &text, None, &buttons, DIALOG_BUTTON_W);
        let answer = match chosen {
            Some(0) => Some(true),
            Some(_) => Some(false),
            None if ctx.input.escape => Some(false),
            None => None,
        };
        if let Some(confirmed) = answer {
            st.confirm_delete = None;
            if confirmed && let Err(e) = store::delete(&name) {
                st.message = Some((crate::lang::tr!("replay.delete_failed").to_owned(), e));
            }
            st.rescan();
        }
        return;
    }
    if let Some((name, mut text)) = st.renaming.take() {
        p.text_centered(
            crate::lang::tr!("replay.rename_title"),
            ctx.vw / 2.0,
            ctx.vh / 2.0 - 40.0,
            0xFF_FFFF,
            true,
        );
        let w = 200.0;
        let x = centered_row_x(ctx.vw, w);
        text.update(p, ctx, x, ctx.vh / 2.0 - 20.0, w, WIDGET_HEIGHT);
        let half = (w - RENAME_GAP) / 2.0;
        let y = ctx.vh / 2.0 + 8.0;
        let done = Button::new(x, y, half, WIDGET_HEIGHT, label!("gui.done")).draw(p, ctx)
            || ctx.input.select;
        let cancel = Button::new(
            x + half + RENAME_GAP,
            y,
            half,
            WIDGET_HEIGHT,
            label!("gui.cancel"),
        )
        .draw(p, ctx);
        if done {
            match store::rename(&name, &text.text) {
                Ok(new) => {
                    st.rescan();
                    st.selected = Some(new);
                }
                Err(e) => {
                    st.message = Some((crate::lang::tr!("replay.rename_failed").to_owned(), e))
                }
            }
        } else if !cancel && !ctx.input.escape {
            st.renaming = Some((name, text));
        }
        return;
    }

    p.text_centered(
        crate::lang::tr!("replay.title"),
        ctx.vw / 2.0,
        12.0,
        0xFF_FFFF,
        true,
    );
    if let Some(line) = crate::replay::record::last_result() {
        p.text_centered(&line, ctx.vw / 2.0, 22.0, GREY, true);
    }

    let mut sel = st
        .selected
        .as_ref()
        .and_then(|s| st.rows.iter().position(|r| &r.name == s));
    let (lx, ly, lw, lh) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let left = (ctx.vw / 2.0).floor() - (ROW_W / 2.0).floor();
    let content_h = st.rows.len() as f32 * ROW_H + 2.0 * CONTENT_PAD;
    let input = scroll_masked(
        &mut st.scroll,
        &mut st.scroll_drag,
        ctx,
        left,
        ROW_W,
        (lx, ly, lw, lh),
        content_h,
    );
    menu::list_background(p, lx, ly, lw, lh, st.scroll);
    let list_ctx = ctx.with_input(&input);

    let list_focused = focus::next(!st.rows.is_empty());
    let mut clicked: Option<(usize, bool)> = None;
    let top = (ly + CONTENT_PAD - st.scroll).floor();
    let clip = p.push_clip(lx, ly, lw, lh);
    if st.rows.is_empty() {
        p.text_centered(
            crate::lang::tr!("replay.empty"),
            ctx.vw / 2.0,
            ly + 12.0,
            GREY,
            true,
        );
    }
    for (n, row) in st.rows.iter().enumerate() {
        let y = top + n as f32 * ROW_H;
        if !row_visible(y, ROW_H, ly, lh) {
            continue;
        }
        if sel == Some(n) {
            menu::selection(p, left, y, ROW_W, ROW_H, list_focused);
        }
        draw_row(p, row, left + CONTENT_PAD + TEXT_X, y + CONTENT_PAD);
        if list_ctx.hovering(left, y, ROW_W, ROW_H) && list_ctx.input.left_click {
            focus::claim();
            clicked = Some((n, list_ctx.input.double_click));
        }
    }
    p.pop_clip(clip);
    draw_scrollbar(p, st.scroll, left, ROW_W, ly, lh, content_h);

    let mut watch_index = None;
    if let Some((n, watch)) = clicked {
        sel = Some(n);
        st.selected = Some(st.rows[n].name.clone());
        if watch {
            watch_index = Some(n);
        }
    }
    if list_focused && !ctx.input.escape {
        let before = sel;
        arrow_select(
            &mut sel,
            st.rows.len(),
            ctx.input.up_arrow,
            ctx.input.down_arrow,
        );
        if let Some(n) = sel
            && sel != before
        {
            st.selected = Some(st.rows[n].name.clone());
        }
        if ctx.input.select
            && let Some(n) = sel
        {
            watch_index = Some(n);
        }
    }

    let any = sel.is_some();
    let watch = menu::grid_button(p, ctx, (0, 0, 2), crate::lang::tr!("replay.watch"), any);
    #[cfg(not(target_arch = "wasm32"))]
    let open = menu::grid_button(
        p,
        ctx,
        (2, 0, 2),
        crate::lang::tr!("replay.open_folder"),
        true,
    );
    #[cfg(target_arch = "wasm32")]
    let open = menu::grid_button(
        p,
        ctx,
        (2, 0, 2),
        crate::lang::tr!("replay.open_file"),
        true,
    );
    let rename = menu::grid_button(p, ctx, (0, 1, 1), crate::lang::tr!("replay.rename"), any);
    let delete = menu::grid_button(p, ctx, (1, 1, 1), label!("selectWorld.delete"), any);
    let refresh = menu::grid_button(p, ctx, (2, 1, 1), crate::lang::tr!("replay.refresh"), true);
    let back = menu::grid_button(p, ctx, (3, 1, 1), label!("gui.back"), true);

    if watch && let Some(n) = sel {
        watch_index = Some(n);
    }
    if let Some(n) = watch_index {
        let name = st.rows[n].name.clone();
        match store::play(&name) {
            Ok(()) => {
                state.level_loading.begin_connect();
                state.nav = Some(Screen::LevelLoading);
            }
            Err(e) => st.message = Some((crate::lang::tr!("replay.play_failed").to_owned(), e)),
        }
        return;
    }
    if open {
        #[cfg(target_os = "android")]
        if !crate::platform::gamefiles::open() {
            crate::log_warn!("files", "no app opened the game files");
        }
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        crate::platform::url::open_folder(&store::dir());
        #[cfg(target_arch = "wasm32")]
        crate::platform::upload::choose_replay();
    }
    if rename && let Some(n) = sel {
        let name = st.rows[n].name.clone();
        let ext = format!(".{}", st.rows[n].kind.extension());
        let bare = name.strip_suffix(".part").unwrap_or(&name);
        let stem = bare.strip_suffix(ext.as_str()).unwrap_or(bare).to_owned();
        let mut text = TextBox::bordered(RENAME_MAX_LEN, "");
        text.set_text(&stem);
        text.focus();
        st.renaming = Some((name, text));
    }
    if delete && let Some(n) = sel {
        st.confirm_delete = Some(st.rows[n].name.clone());
    }
    if refresh {
        st.rescan();
    }
    if back || ctx.input.escape {
        state.nav = Some(Screen::Multiplayer);
    }
}

fn draw_row(p: &mut Painter, row: &Entry, x: f32, y: f32) {
    p.text_plain(&row.name, x, y + 1.0, 0xFF_FFFF, true);
    let (place, info) = match &row.meta {
        Some(m) => {
            let place = if m.singleplayer {
                label!("menu.singleplayer").to_owned()
            } else {
                m.server_name.clone()
            };
            let place = format!("{place} ({})", menu::format_date(m.date_ms));
            let info = format!(
                "{}, {}, {}",
                clock(m.duration_ms),
                size(row.size),
                m.mc_version
            );
            (place, info)
        }
        None if row.unfinished => (
            crate::lang::tr!("replay.unfinished").to_owned(),
            size(row.size),
        ),
        None => (
            crate::lang::tr!("replay.no_meta").to_owned(),
            size(row.size),
        ),
    };
    p.text_plain(&place, x, y + LINE_HEIGHT + 3.0, GREY, true);
    p.text_plain(&info, x, y + 2.0 * LINE_HEIGHT + 3.0, GREY, true);
}

fn write_clock(out: &mut impl fmt::Write, ms: u32) {
    let s = ms / 1000;
    let written = if s >= 3600 {
        write!(out, "{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        write!(out, "{}:{:02}", s / 60, s % 60)
    };
    debug_assert!(written.is_ok());
}

fn clock(ms: u32) -> String {
    let mut out = String::new();
    write_clock(&mut out, ms);
    out
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

#[derive(Default)]
struct Text {
    buf: [u8; 32],
    len: usize,
}

impl Text {
    fn clock(ms: u32) -> Text {
        let mut t = Text::default();
        write_clock(&mut t, ms);
        t
    }

    fn speed(speed: f32) -> Text {
        let mut t = Text::default();
        let _ = write!(t, "{speed}x");
        t
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

impl fmt::Write for Text {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.len + s.len();
        self.buf
            .get_mut(self.len..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.len = end;
        Ok(())
    }
}

const STEP_MS: i64 = 5_000;
const WHITE: u32 = 0xFF_FFFF;
const ICON: u32 = 0xFFFF_FFFF;
const ICON_H: f32 = 7.0;
const TRIANGLE_W: f32 = 4.0;

const BAR_W: f32 = 182.0;
const BAR_H: f32 = 22.0;
const BAR_HINT_H: f32 = 12.0;

const PANEL_MARGIN: f32 = 4.0;
const PANEL_PAD: f32 = 4.0;
const PANEL_MAX_W: f32 = 600.0;
const TIME_H: f32 = 11.0;
const TRACK_H: f32 = 6.0;
const TRACK_HIT_H: f32 = if cfg!(feature = "mobile_ui") {
    24.0
} else {
    16.0
};
const TRACK_ID: u32 = 0x6000;
const GAP: f32 = 2.0;
const GROUP_GAP: f32 = 4.0;
const STEP_W: f32 = 40.0;
const PLAY_W: f32 = 24.0;
const TRANSPORT_W: f32 = 2.0 * STEP_W + PLAY_W + 2.0 * GAP;
const SPEED_STEP_W: f32 = 20.0;
const SPEED_W: f32 = 36.0;
const SPEED_GROUP_W: f32 = 2.0 * SPEED_STEP_W + SPEED_W + 2.0 * GAP;
const LABEL_PAD: f32 = 8.0;

fn share(ms: u32, duration_ms: u32) -> f32 {
    if duration_ms == 0 {
        0.0
    } else {
        (f64::from(ms) / f64::from(duration_ms)).min(1.0) as f32
    }
}

fn state_word(s: &Status) -> &'static str {
    if s.seeking {
        crate::lang::tr!("replay.seeking")
    } else if s.ended {
        crate::lang::tr!("replay.ended")
    } else if s.paused {
        crate::lang::tr!("replay.paused")
    } else if !s.index_ready {
        crate::lang::tr!("replay.indexing")
    } else if s.following {
        crate::lang::tr!("replay.following")
    } else {
        ""
    }
}

fn triangle(p: &mut Painter, x: f32, y: f32, back: bool) {
    for row in 0..ICON_H as u32 {
        let w = (row as f32).min(ICON_H - 1.0 - row as f32) + 1.0;
        let x = if back { x + TRIANGLE_W - w } else { x };
        p.fill(x, y + row as f32, w, 1.0, ICON);
    }
}

fn pause_bars(p: &mut Painter, x: f32, y: f32) {
    p.fill(x, y, 2.0, ICON_H, ICON);
    p.fill(x + 4.0, y, 2.0, ICON_H, ICON);
}

fn draw_track(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, at_ms: u32, s: &Status) -> f32 {
    p.fill(x - 1.0, y - 1.0, w + 2.0, h + 2.0, 0xFF00_0000);
    p.fill(x, y, w, h, 0xFF40_4040);
    let at = (w * share(at_ms, s.duration_ms)).floor();
    let reached = (w * share(s.reached_ms.min(at_ms), s.duration_ms)).floor();
    p.fill(x, y, at, h, 0xFF2A_7A2A);
    p.fill(x, y, reached, h, 0xFF55_FF55);
    let head = x + at;
    p.fill(head - 2.0, y - 3.0, 4.0, h + 6.0, 0xFF00_0000);
    p.fill(head - 1.0, y - 2.0, 2.0, h + 4.0, ICON);
    head
}

fn draw_rewinding(p: &mut Painter, ctx: &ScreenCtx, s: &Status) {
    if s.rewinding {
        p.fill(0.0, 0.0, ctx.vw, ctx.vh, 0xA000_0000);
        p.text_centered(
            crate::lang::tr!("replay.seeking"),
            ctx.vw / 2.0,
            (ctx.vh / 2.0).floor() - 4.0,
            WHITE,
            true,
        );
    }
}

fn bar_origin(vw: f32, vh: f32) -> (f32, f32) {
    (((vw - BAR_W) / 2.0).floor(), vh - BAR_H)
}

#[cfg(feature = "mobile_ui")]
pub fn on_timeline(at: bevy::math::Vec2, vw: f32, vh: f32) -> bool {
    let (x, y) = bar_origin(vw, vh);
    crate::replay::active() && at.x >= x && at.x < x + BAR_W && at.y >= y - BAR_HINT_H
}

pub fn draw_timeline(p: &mut Painter, ctx: &ScreenCtx) {
    let Some(s) = play::status() else { return };
    draw_rewinding(p, ctx, &s);
    let (x, y) = bar_origin(ctx.vw, ctx.vh);
    p.fill(x, y, BAR_W, BAR_H, 0xB000_0000);

    if s.paused || s.ended {
        pause_bars(p, x + 5.0, y + 4.0);
    } else {
        triangle(p, x + 6.0, y + 4.0, false);
    }
    let mut time = Text::clock(s.position_ms);
    if s.duration_ms > 0 {
        let _ = time.write_str(" / ");
        write_clock(&mut time, s.duration_ms);
    }
    p.text_plain(time.as_str(), x + 16.0, y + 4.0, WHITE, true);
    let speed = Text::speed(s.speed);
    let speed_x = x + BAR_W - 5.0 - p.atlas.font.width_str(speed.as_str());
    p.text_plain(speed.as_str(), speed_x, y + 4.0, WHITE, true);
    let word = state_word(&s);
    let word_x = speed_x - 5.0 - p.atlas.font.width_str(word);
    p.text_plain(word, word_x, y + 4.0, 0xFF_FF55, true);
    draw_track(p, x + 5.0, y + 16.0, BAR_W - 10.0, 2.0, s.position_ms, &s);

    let hint = if cfg!(feature = "mobile_ui") {
        crate::lang::tr!("replay.open_touch")
    } else {
        crate::lang::tr!("replay.open_key")
    };
    p.text_centered(hint, ctx.vw / 2.0, y - BAR_HINT_H + 2.0, 0xC0_C0C0, true);
}

fn control(
    p: &mut Painter,
    ctx: &ScreenCtx,
    tip: &mut Option<&'static str>,
    (x, y, w): (f32, f32, f32),
    label: &str,
    active: bool,
    hint: &'static str,
) -> bool {
    if ctx.hovering(x, y, w, WIDGET_HEIGHT) {
        *tip = Some(hint);
    }
    Button {
        active,
        ..Button::new(x, y, w, WIDGET_HEIGHT, label)
    }
    .draw(p, ctx)
}

pub fn draw_controls(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    let Some(s) = play::status() else { return };
    draw_rewinding(p, ctx, &s);

    let exit_label = crate::lang::tr!("replay.leave");
    let follow_label = crate::lang::tr!("replay.follow");
    let free_label = crate::lang::tr!("replay.free");
    let font = &p.atlas.font;
    let exit_w = (font.width_str(exit_label) + LABEL_PAD).ceil();
    let follow_w =
        (font.width_str(follow_label).max(font.width_str(free_label)) + LABEL_PAD).ceil();

    let w = (ctx.vw - 2.0 * PANEL_MARGIN).min(PANEL_MAX_W).floor();
    let inner = w - 2.0 * PANEL_PAD;
    let one_row = TRANSPORT_W + SPEED_GROUP_W + follow_w + exit_w + 3.0 * GROUP_GAP <= inner;
    let rows = if one_row {
        WIDGET_HEIGHT
    } else {
        2.0 * WIDGET_HEIGHT + GAP
    };
    let h = 2.0 * PANEL_PAD + TIME_H + TRACK_HIT_H + rows;
    let x = ((ctx.vw - w) / 2.0).floor();
    let y = (ctx.vh - PANEL_MARGIN - h).floor();
    p.fill(x, y, w, h, 0xC000_0000);
    p.outline(x, y, w, h, 0xFF60_6060);

    let keys = crate::lang::tr!("replay.keys");
    if !cfg!(feature = "mobile_ui") && p.atlas.font.width_str(keys) <= w {
        p.text_centered(keys, ctx.vw / 2.0, y - 11.0, 0xC0_C0C0, true);
    }

    let left = x + PANEL_PAD;
    let right = left + inner;
    let (track_x, track_w) = (left + 2.0, inner - 4.0);
    let hit_y = y + PANEL_PAD + TIME_H;
    let known = s.duration_ms > 0;
    let hovered = known && ctx.hovering(track_x, hit_y, track_w, TRACK_HIT_H);
    let under_cursor = ctx.mouse().map(|m| {
        (f64::from(((m.x - track_x) / track_w).clamp(0.0, 1.0)) * f64::from(s.duration_ms)) as u32
    });
    let tracking = slider_track_cursor(TRACK_ID, ctx.input.scale, hovered, ctx.input) && known;
    let drag = &mut state.replays.drag;
    let mut at = s.position_ms;
    if tracking {
        *drag = under_cursor.or(*drag);
        at = drag.unwrap_or(at);
    } else if let Some(ms) = drag.take() {
        play::seek(ms);
        at = ms;
    }
    let track_y = hit_y + ((TRACK_HIT_H - TRACK_H) / 2.0).floor();
    let head = draw_track(p, track_x, track_y, track_w, TRACK_H, at, &s);

    let time_y = y + PANEL_PAD;
    p.text_plain(Text::clock(at).as_str(), track_x, time_y, WHITE, true);
    if known {
        let total = Text::clock(s.duration_ms);
        let total_x = track_x + track_w - p.atlas.font.width_str(total.as_str());
        p.text_plain(total.as_str(), total_x, time_y, WHITE, true);
    }
    p.text_centered(state_word(&s), ctx.vw / 2.0, time_y, 0xFF_FF55, true);

    let mut tip = None;
    let row = hit_y + TRACK_HIT_H;
    let icon_y = row + ((WIDGET_HEIGHT - ICON_H) / 2.0).floor();
    let step = crate::lang::tr!("replay.step");
    if control(
        p,
        ctx,
        &mut tip,
        (left, row, STEP_W),
        "",
        true,
        crate::lang::tr!("replay.tip_back"),
    ) {
        play::seek_by(-STEP_MS);
    }
    triangle(p, left + 6.0, icon_y, true);
    triangle(p, left + 11.0, icon_y, true);
    p.text_plain(step, left + 20.0, icon_y, WHITE, true);

    let play_x = left + STEP_W + GAP;
    if control(
        p,
        ctx,
        &mut tip,
        (play_x, row, PLAY_W),
        "",
        true,
        crate::lang::tr!("replay.tip_play"),
    ) {
        play::play_pause();
    }
    if s.paused || s.ended {
        triangle(p, play_x + 10.0, icon_y, false);
    } else {
        pause_bars(p, play_x + 9.0, icon_y);
    }

    let forward_x = play_x + PLAY_W + GAP;
    if control(
        p,
        ctx,
        &mut tip,
        (forward_x, row, STEP_W),
        "",
        true,
        crate::lang::tr!("replay.tip_forward"),
    ) {
        play::seek_by(STEP_MS);
    }
    p.text_plain(step, forward_x + 7.0, icon_y, WHITE, true);
    triangle(p, forward_x + 24.0, icon_y, false);
    triangle(p, forward_x + 29.0, icon_y, false);

    let slower_x = if one_row {
        forward_x + STEP_W + GROUP_GAP
    } else {
        right - SPEED_GROUP_W
    };
    let slowest = s.speed <= play::SPEEDS[0];
    if control(
        p,
        ctx,
        &mut tip,
        (slower_x, row, SPEED_STEP_W),
        "-",
        !slowest,
        crate::lang::tr!("replay.tip_slower"),
    ) {
        play::step_speed(false);
    }
    let speed_x = slower_x + SPEED_STEP_W + GAP;
    let speed = Text::speed(s.speed);
    if control(
        p,
        ctx,
        &mut tip,
        (speed_x, row, SPEED_W),
        speed.as_str(),
        true,
        crate::lang::tr!("replay.tip_speed"),
    ) {
        play::set_speed(1.0);
    }
    let faster_x = speed_x + SPEED_W + GAP;
    let fastest = s.speed >= play::SPEEDS[play::SPEEDS.len() - 1];
    if control(
        p,
        ctx,
        &mut tip,
        (faster_x, row, SPEED_STEP_W),
        "+",
        !fastest,
        crate::lang::tr!("replay.tip_faster"),
    ) {
        play::step_speed(true);
    }

    let (row, follow_x, follow_w, exit_w) = if one_row {
        (row, right - exit_w - GROUP_GAP - follow_w, follow_w, exit_w)
    } else {
        let half = ((inner - GROUP_GAP) / 2.0).floor();
        (row + WIDGET_HEIGHT + GAP, left, half, half)
    };
    let (label, hint) = if s.following {
        (free_label, crate::lang::tr!("replay.tip_free"))
    } else {
        (follow_label, crate::lang::tr!("replay.tip_follow"))
    };
    if control(
        p,
        ctx,
        &mut tip,
        (follow_x, row, follow_w),
        label,
        true,
        hint,
    ) {
        play::toggle_follow();
    }
    if control(
        p,
        ctx,
        &mut tip,
        (right - exit_w, row, exit_w),
        exit_label,
        true,
        crate::lang::tr!("replay.exit"),
    ) {
        exit(state);
        #[cfg(all(target_arch = "wasm32", feature = "screen_record"))]
        crate::platform::record::stop();
        return;
    }

    if tracking {
        draw_time_tip(p, ctx, at, head, track_y);
    } else if hovered && let (Some(m), Some(ms)) = (ctx.mouse(), under_cursor) {
        p.fill(m.x.floor(), track_y, 1.0, TRACK_H, 0xC0FF_FFFF);
        draw_time_tip(p, ctx, ms, m.x, track_y);
    }
    #[cfg(not(feature = "mobile_ui"))]
    {
        if let (Some(hint), Some(m)) = (tip, ctx.mouse()) {
            let line = [vec![crate::text::Span::colored(hint, WHITE)]];
            crate::gui::tooltip::draw_lines(p, &line, m.x, m.y, ctx.vw, ctx.vh);
        }
        if ctx.input.left_click && ctx.mouse().is_some() && !ctx.hovering(x, y, w, h) {
            state.nav = Some(Screen::None);
        }
    }
    #[cfg(feature = "mobile_ui")]
    let _ = tip;
}

fn draw_time_tip(p: &mut Painter, ctx: &ScreenCtx, ms: u32, cx: f32, track_y: f32) {
    let time = Text::clock(ms);
    let w = p.atlas.font.width_str(time.as_str()).ceil() + 6.0;
    let x = (cx - w / 2.0)
        .clamp(2.0, (ctx.vw - w - 2.0).max(2.0))
        .floor();
    let y = track_y - 18.0;
    p.fill(x, y, w, 13.0, 0xF010_0010);
    p.outline(x, y, w, 13.0, 0xFF50_00C0);
    p.text_plain(time.as_str(), x + 3.0, y + 3.0, WHITE, true);
}

pub fn exit(state: &mut GuiState) {
    state.disconnect = true;
    state.replays.open();
    state.nav = Some(Screen::Replays);
}

pub fn draw_recording(p: &mut Painter, ctx: &ScreenCtx) {
    if crate::replay::record::recording() {
        p.fill(ctx.vw - 10.0, 4.0, 6.0, 6.0, 0xFFE0_2020);
    }
}
