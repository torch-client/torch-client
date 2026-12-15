use crate::gui::confirmlink;
use crate::gui::focus;
use crate::gui::menu;
use crate::gui::multiplayer::{CONTENT_PAD, arrow_select};
use crate::gui::options::{draw_scrollbar, row_visible, scroll_masked};
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::widgets::{Button, HeaderFooter, TextBox, WIDGET_HEIGHT, centered_row_x};
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::replay::store::{self, Entry};
use crate::text::LINE_HEIGHT;

const HEADER_H: f32 = 33.0;
const FOOTER_H: f32 = 60.0;
const LAYOUT: HeaderFooter = HeaderFooter::new(HEADER_H, FOOTER_H);
const ROW_W: f32 = 270.0;
const ROW_H: f32 = 36.0;
const TEXT_X: f32 = 3.0;
const GREY: u32 = 0x80_8080;
const COL_W: f32 = 71.0;
const COL_GAP: f32 = 8.0;
const ROW_GAP: f32 = 4.0;
const WIDE_W: f32 = 2.0 * COL_W + COL_GAP;
const GRID_W: f32 = 4.0 * COL_W + 3.0 * COL_GAP;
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
}

impl State {
    pub fn open(&mut self) {
        *self = State::default();
        self.rows = store::scan();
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
        let half = (w - ROW_GAP) / 2.0;
        let y = ctx.vh / 2.0 + 8.0;
        let done = Button::new(x, y, half, WIDGET_HEIGHT, label!("gui.done")).draw(p, ctx)
            || ctx.input.select;
        let cancel = Button::new(
            x + half + ROW_GAP,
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
            let border = if list_focused {
                0xFFFF_FFFF
            } else {
                0xFF80_8080
            };
            p.fill(left, y, ROW_W, ROW_H, border);
            p.fill(left + 1.0, y + 1.0, ROW_W - 2.0, ROW_H - 2.0, 0xFF00_0000);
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

    let row1 = ctx.vh - FOOTER_H + ((FOOTER_H - 2.0 * WIDGET_HEIGHT - ROW_GAP) / 2.0).floor();
    let row2 = row1 + WIDGET_HEIGHT + ROW_GAP;
    let x0 = centered_row_x(ctx.vw, GRID_W);
    let col = |c: f32| x0 + c * (COL_W + COL_GAP);
    let button = |x: f32, y: f32, w: f32, label: &'static str, active: bool| Button {
        active,
        ..Button::new(x, y, w, WIDGET_HEIGHT, label)
    };
    let any = sel.is_some();
    let watch = button(
        col(0.0),
        row1,
        WIDE_W,
        crate::lang::tr!("replay.watch"),
        any,
    )
    .draw(p, ctx);
    #[cfg(not(target_arch = "wasm32"))]
    let open = button(
        col(2.0),
        row1,
        WIDE_W,
        crate::lang::tr!("replay.open_folder"),
        true,
    )
    .draw(p, ctx);
    #[cfg(target_arch = "wasm32")]
    let open = button(
        col(2.0),
        row1,
        WIDE_W,
        crate::lang::tr!("replay.open_file"),
        true,
    )
    .draw(p, ctx);
    let rename = button(
        col(0.0),
        row2,
        COL_W,
        crate::lang::tr!("replay.rename"),
        any,
    )
    .draw(p, ctx);
    let delete = button(col(1.0), row2, COL_W, label!("selectWorld.delete"), any).draw(p, ctx);
    let refresh = button(
        col(2.0),
        row2,
        COL_W,
        crate::lang::tr!("replay.refresh"),
        true,
    )
    .draw(p, ctx);
    let back = button(col(3.0), row2, COL_W, label!("gui.back"), true).draw(p, ctx);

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
        #[cfg(not(target_arch = "wasm32"))]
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
            let place = format!("{place} ({})", format_date(m.date_ms));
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

fn format_date(millis: u64) -> String {
    let secs = (millis / 1000) as i64;
    let (year, month, day) = crate::util::calendar::civil_from_days(secs.div_euclid(86_400));
    let minutes = secs.rem_euclid(86_400) / 60;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        minutes / 60,
        minutes % 60
    )
}

fn clock(ms: u32) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn size(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

const BAR_W: f32 = 182.0;
const BAR_H: f32 = 5.0;

pub fn draw_timeline(p: &mut Painter, ctx: &ScreenCtx) {
    let Some(s) = crate::replay::play::status() else {
        return;
    };
    let x = (ctx.vw / 2.0 - BAR_W / 2.0).floor();
    let y = 6.0;
    p.fill(x - 1.0, y - 1.0, BAR_W + 2.0, BAR_H + 2.0, 0xC000_0000);
    let done = if s.duration_ms == 0 {
        0.0
    } else {
        (s.position_ms as f32 / s.duration_ms as f32).clamp(0.0, 1.0)
    };
    p.fill(x, y, (BAR_W * done).floor(), BAR_H, 0xFF55_FF55);

    let state = if s.seeking {
        crate::lang::tr!("replay.seeking")
    } else if s.ended {
        crate::lang::tr!("replay.ended")
    } else if s.paused {
        crate::lang::tr!("replay.paused")
    } else if s.following {
        crate::lang::tr!("replay.following")
    } else if !s.index_ready {
        crate::lang::tr!("replay.indexing")
    } else {
        ""
    };
    let speed = if s.speed == s.speed.trunc() {
        format!("{}x", s.speed as u32)
    } else {
        format!("{}x", s.speed)
    };
    let line = format!(
        "{} / {}  {speed}  {state}",
        clock(s.position_ms),
        clock(s.duration_ms)
    );
    p.text_centered(&line, ctx.vw / 2.0, y + BAR_H + 4.0, 0xFF_FFFF, true);
    p.text_centered(
        crate::lang::tr!("replay.keys"),
        ctx.vw / 2.0,
        y + BAR_H + 4.0 + LINE_HEIGHT + 1.0,
        GREY,
        true,
    );
}

pub fn draw_recording(p: &mut Painter, ctx: &ScreenCtx) {
    if crate::replay::record::recording() {
        p.fill(ctx.vw - 10.0, 4.0, 6.0, 6.0, 0xFFE0_2020);
    }
}
