use std::path::PathBuf;
use std::sync::{Arc, PoisonError};

use crate::gui::clickgui::kit::{self, Tap, Tone};
use crate::gui::clickgui::{Look, Pane};
use crate::gui::painter::{CORNERS_TOP, Painter};
use crate::gui::widgets::TextBox;
use crate::gui::{GuiState, Screen, ScreenCtx, options};
use crate::modules::script::{self, DragPart, FileAsk, OverPrompt, UiButton, UiForm, UiList};
use crate::platform::packfs::{self, Kind};

const PANEL_MAX_W: f32 = 260.0;
const MARGIN: f32 = 16.0;
const PAD: f32 = 5.0;
const ROW_PAD: f32 = 3.0;
const HEAD_H: f32 = 16.0;
const ROW_H: f32 = 12.0;
const ICON_ROW_H: f32 = 18.0;
const ICON: f32 = 16.0;
const BUTTON_PAD: f32 = 3.0;
const BUTTON_GAP: f32 = 2.0;
const FIELD_H: f32 = 20.0;
const PROMPT_MAX: usize = 256;
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const PATH_MAX: usize = 4096;
const FOOT_H: f32 = 13.0;
const DETAIL_GAP: f32 = 8.0;
const GLYPH_H: f32 = 8.0;

#[derive(Default)]
pub struct LuaListState {
    list: Option<Arc<UiList>>,
    scroll: f32,
    drag: Option<f32>,
    field: TextBox,
    field_for: u64,
    file_for: u64,
    file_error: Option<String>,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    path_open: bool,
    canvas_press: Option<CanvasPress>,
    canvas_middle: Option<CanvasPress>,
    #[cfg(feature = "mobile_ui")]
    touches: Vec<bevy::math::Vec2>,
    #[cfg(feature = "mobile_ui")]
    pinch: Option<(bevy::math::Vec2, f32)>,
    tap: Tap,
}

pub(crate) fn file_card_is_up(state: &GuiState) -> bool {
    state.screen == Screen::LuaList
        && state
            .lua_list
            .list
            .as_ref()
            .is_some_and(|l| matches!(l.form, UiForm::File(_)))
}

fn read_dropped(paths: &[PathBuf]) -> Result<(String, Vec<u8>), String> {
    let path = &paths[0];
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if packfs::kind(path) != Some(Kind::File) {
        return Err(crate::lang::trf!("lua_list.file.not_a_file", name));
    }
    if packfs::len(path).unwrap_or(0) > script::FILE_MAX {
        return Err(crate::lang::trf!(
            "lua_list.file.too_big",
            name,
            script::FILE_MAX >> 20
        ));
    }
    packfs::read(path)
        .map(|bytes| (name.clone(), bytes))
        .map_err(|e| crate::lang::trf!("lua_list.file.unreadable", name, e))
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn typed_path(text: &str) -> PathBuf {
    let text = text.trim();
    let bare = ['"', '\'']
        .iter()
        .find_map(|&q| text.strip_prefix(q)?.strip_suffix(q))
        .unwrap_or(text);
    if let Some(rest) = bare.strip_prefix('~')
        && (rest.is_empty() || rest.starts_with(std::path::is_separator))
        && let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))
    {
        return PathBuf::from(home).join(rest.trim_start_matches(std::path::is_separator));
    }
    PathBuf::from(bare)
}

impl LuaListState {
    #[cfg(feature = "mobile_ui")]
    pub(crate) fn set_touches(&mut self, touches: impl Iterator<Item = bevy::math::Vec2>) {
        self.touches.clear();
        self.touches.extend(touches);
    }

    fn drop_presses(&mut self) {
        self.canvas_press = None;
        self.canvas_middle = None;
    }

    pub fn close(&mut self) {
        self.drag = None;
        self.drop_presses();
        #[cfg(feature = "mobile_ui")]
        {
            self.pinch = None;
        }
        if let Some(list) = self.list.take() {
            script::ui_closed(list.serial);
        }
    }

    pub fn windowed(&self) -> bool {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if self.typing_path() {
            return false;
        }
        self.list
            .as_ref()
            .is_some_and(|l| matches!(l.form, UiForm::Rows | UiForm::File(_)))
    }

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    fn typing_path(&self) -> bool {
        self.path_open
            && self
                .list
                .as_ref()
                .is_some_and(|l| l.serial == self.file_for && matches!(l.form, UiForm::File(_)))
    }

    pub fn escape(&mut self) -> bool {
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        if self.typing_path() {
            self.path_open = false;
            release_field(self);
            return true;
        }
        let Some(list) = self
            .list
            .as_ref()
            .filter(|l| matches!(l.form, UiForm::Canvas(Some(_))))
        else {
            return false;
        };
        script::ui_prompt(list.serial, None);
        release_field(self);
        true
    }
}

pub fn poll(state: &mut GuiState) {
    let want = script::ui();
    let free = state.screen == Screen::None || over_click_gui(state);
    let st = &mut state.lua_list;
    if state.screen == Screen::LuaList {
        match want {
            None => {
                st.list = None;
                st.drop_presses();
                if state.nav.is_none() {
                    state.nav = Some(Screen::None);
                }
            }
            Some(list) if st.list.as_ref().is_none_or(|l| l.serial != list.serial) => {
                if !st.list.as_ref().is_some_and(|old| list.same_canvas(old)) {
                    st.drop_presses();
                }
                st.list = Some(list);
            }
            Some(_) => {}
        }
    } else if let Some(list) = want
        && free
        && state.nav.is_none()
    {
        st.list = Some(list);
        st.scroll = 0.0;
        st.drag = None;
        state.nav = Some(Screen::LuaList);
    }
}

fn over_click_gui(state: &GuiState) -> bool {
    #[cfg(feature = "click_gui")]
    {
        state.screen == Screen::ClickGui && !state.clickgui_over_menu()
    }
    #[cfg(not(feature = "click_gui"))]
    {
        let _ = state;
        false
    }
}

fn draw_card(p: &mut Painter, ctx: &ScreenCtx, look: Look, title: &str, h: f32) -> (f32, f32, f32) {
    let w = PANEL_MAX_W.min(ctx.vw - 2.0 * MARGIN).floor();
    let x = ((ctx.vw - w) / 2.0).floor();
    let y = ((ctx.vh - h) / 2.0).floor();
    p.rounded_rect(x, y, w, h, look.radius, look.panel());
    p.rounded_rect_corners(x, y, w, HEAD_H, look.radius, CORNERS_TOP, look.header());
    p.fill(x, y + HEAD_H - 1.0, w, 1.0, look.accent());
    let title = p.fit(title, w - 2.0 * PAD);
    p.text_centered(
        &title,
        x + w / 2.0,
        y + ((HEAD_H - GLYPH_H) / 2.0).floor(),
        look.text_title(),
        look.shadow,
    );
    (x, y, w)
}

#[allow(clippy::too_many_arguments)]
fn draw_prompt(
    p: &mut Painter,
    st: &mut LuaListState,
    look: Look,
    ctx: &ScreenCtx,
    serial: u64,
    title: &str,
    default: &str,
    ok: &str,
    cancel: bool,
) -> Option<Option<String>> {
    if st.field_for != serial {
        st.field = TextBox::bordered(PROMPT_MAX, "");
        st.field.set_text(default);
        st.field.focus();
        st.field_for = serial;
    }
    let (x, y, panel_w) = draw_card(
        p,
        ctx,
        look,
        title,
        HEAD_H + 3.0 * PAD + FIELD_H + ROW_H + 2.0,
    );

    let fy = y + HEAD_H + PAD;
    st.field
        .update(p, ctx, x + PAD, fy, panel_w - 2.0 * PAD, FIELD_H);
    let by = fy + FIELD_H + PAD;
    let right = x + panel_w - PAD;
    let (done_w, done) = card_button(p, look, ctx, &st.tap, right, by, ok, Tone::Primary);
    if ctx.input.enter || done {
        return Some(Some(st.field.text.clone()));
    }
    if cancel
        && card_button(
            p,
            look,
            ctx,
            &st.tap,
            right - done_w - BUTTON_GAP,
            by,
            crate::lang::tr!("lua_list.cancel"),
            Tone::Plain,
        )
        .1
    {
        return Some(None);
    }
    None
}

fn release_field(st: &mut LuaListState) {
    st.field.focused = false;
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    st.field.sync_keyboard();
}

#[allow(clippy::too_many_arguments)]
fn card_button(
    p: &mut Painter,
    look: Look,
    ctx: &ScreenCtx,
    tap: &Tap,
    right: f32,
    y: f32,
    label: &str,
    tone: Tone,
) -> (f32, bool) {
    let bw = (p.atlas.font.width_str(label) + 4.0 * BUTTON_PAD).floor();
    let bx = right - bw;
    let pane = Pane {
        input: ctx.input,
        mouse: ctx.mouse(),
    };
    (
        bw,
        kit::button(p, look, &pane, tap, bx, y, bw, ROW_H + 2.0, label, tone),
    )
}

const ERROR: u32 = 0xFF_55_55;

fn draw_file(
    p: &mut Painter,
    st: &mut LuaListState,
    look: Look,
    ctx: &ScreenCtx,
    list: &UiList,
    ask: &FileAsk,
) {
    use crate::lang::{tr, trf};
    if st.file_for != list.serial {
        st.file_for = list.serial;
        st.file_error = None;
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        {
            st.path_open = false;
        }
        #[cfg(target_arch = "wasm32")]
        let _ = crate::platform::upload::take_mod_file();
    }

    let dropped = crate::gui::drops::take(crate::gui::drops::Owner::LuaFile);
    #[cfg_attr(target_os = "android", allow(unused_mut))]
    let mut file = (!dropped.is_empty()).then(|| read_dropped(&dropped));
    #[cfg(target_arch = "wasm32")]
    {
        crate::platform::upload::discard(&dropped);
        if let Some(chosen) = crate::platform::upload::take_mod_file() {
            file = Some(Ok(chosen));
        }
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    if st.path_open {
        let title = tr!("lua_list.file.path_title");
        let answer = draw_prompt(
            p,
            st,
            look,
            ctx,
            list.serial,
            title,
            "",
            tr!("lua_list.ok"),
            true,
        );
        let typed = match answer {
            Some(Some(text)) if text.trim().is_empty() => None,
            Some(Some(text)) => Some(typed_path(&text)),
            Some(None) => {
                st.path_open = false;
                release_field(st);
                return;
            }
            None => None,
        };
        if let Some(path) = typed {
            file = Some(read_dropped(&[path]));
        }
        if file.is_none() {
            return;
        }
        st.path_open = false;
        release_field(st);
    }
    match file {
        Some(Ok((name, bytes))) => match script::ui_file(list.serial, &name, &bytes) {
            Ok(()) => {
                st.list = None;
                return;
            }
            Err(why) => st.file_error = Some(why),
        },
        Some(Err(why)) => st.file_error = Some(why),
        None => {}
    }

    let accepts = if ask.accept.is_empty() {
        tr!("lua_list.file.any").to_string()
    } else {
        trf!("lua_list.file.takes", ask.accept.join(", "))
    };
    let lines = [
        (trf!("lua_list.file.asks", ask.mod_id), look.text_dim()),
        (accepts, look.text_dim()),
        match &st.file_error {
            Some(why) => (why.clone(), ERROR),
            #[cfg(target_arch = "wasm32")]
            None => (tr!("lua_list.file.hint_web").to_string(), look.text_dim()),
            #[cfg(not(target_arch = "wasm32"))]
            None => (
                tr!("lua_list.file.hint_native").to_string(),
                look.text_dim(),
            ),
        },
    ];
    let panel_h = HEAD_H + 3.0 * PAD + lines.len() as f32 * ROW_H + ROW_H + 2.0;
    let (x, y, panel_w) = draw_card(p, ctx, look, &list.title, panel_h);

    let mut ly = y + HEAD_H + PAD;
    for (text, rgb) in &lines {
        let text = p.fit(text, panel_w - 2.0 * PAD);
        p.text_plain(
            &text,
            x + PAD,
            ly + ((ROW_H - GLYPH_H) / 2.0).floor(),
            *rgb,
            look.shadow,
        );
        ly += ROW_H;
    }
    let by = ly + PAD;
    let right = x + panel_w - PAD;
    let (cancel_w, cancel) = card_button(
        p,
        look,
        ctx,
        &st.tap,
        right,
        by,
        tr!("lua_list.cancel"),
        Tone::Plain,
    );
    #[cfg(target_arch = "wasm32")]
    if card_button(
        p,
        look,
        ctx,
        &st.tap,
        right - cancel_w - BUTTON_GAP,
        by,
        tr!("lua_list.file.choose"),
        Tone::Primary,
    )
    .1
    {
        crate::platform::upload::choose_mod_file(&ask.accept);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    if card_button(
        p,
        look,
        ctx,
        &st.tap,
        right - cancel_w - BUTTON_GAP,
        by,
        tr!("lua_list.file.path"),
        Tone::Primary,
    )
    .1
    {
        if st.field_for != list.serial {
            st.field = TextBox::bordered(PATH_MAX, "");
            st.field_for = list.serial;
        }
        st.field.focus();
        st.path_open = true;
    }
    #[cfg(target_os = "android")]
    let _ = cancel_w;
    if cancel {
        st.list = None;
        script::ui_closed(list.serial);
    }
}

const BACKDROP: u32 = 0xFF_10_12_14;
#[cfg(not(feature = "mobile_ui"))]
const DRAG_SLOP: f32 = 3.0;
#[cfg(feature = "mobile_ui")]
const DRAG_SLOP: f32 = 6.0;
const ZOOM_STEP: f64 = 1.25;

#[derive(Clone, Copy)]
pub struct CanvasPress {
    start: bevy::math::Vec2,
    last: bevy::math::Vec2,
    drag: bool,
    #[cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]
    since: f32,
    held: bool,
    does: Does,
}

#[derive(Clone, Copy, PartialEq)]
enum Does {
    Pan,
    Draw,
    Drawing,
    Nothing,
}

impl CanvasPress {
    fn new(at: bevy::math::Vec2, since: f32, does: Does) -> CanvasPress {
        CanvasPress {
            start: at,
            last: at,
            drag: false,
            since,
            held: false,
            does,
        }
    }
}

fn pan(cam: &mut script::Camera, from: bevy::math::Vec2, to: bevy::math::Vec2) {
    cam.x -= f64::from(to.x - from.x) / cam.scale;
    cam.y -= f64::from(to.y - from.y) / cam.scale;
}

fn drag_point(cam: &script::Camera, at: bevy::math::Vec2) -> [f64; 4] {
    let [x, y] = cam.canvas_at(at.x, at.y);
    [x, y, f64::from(at.x), f64::from(at.y)]
}

fn draw_canvas(
    p: &mut Painter,
    st: &mut LuaListState,
    look: Look,
    ctx: &ScreenCtx,
    list: &UiList,
    over: Option<&OverPrompt>,
) {
    let input = ctx.input;
    let mut clicks: Vec<(UiButton, bevy::math::Vec2)> = Vec::new();
    let mut part = DragPart::default();
    if over.is_some() {
        part.last = st.canvas_press.is_some_and(|p| p.does == Does::Drawing);
        st.drop_presses();
    }
    #[cfg(feature = "mobile_ui")]
    let pinching = over.is_none() && st.touches.len() >= 2;
    #[cfg(not(feature = "mobile_ui"))]
    let pinching = false;
    let cam = {
        let mut cam = script::CANVAS_CAMERA
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        cam.vw = ctx.vw;
        cam.vh = ctx.vh;
        cam.mouse = ctx.mouse().map(|m| [m.x, m.y]);
        #[cfg(feature = "mobile_ui")]
        {
            if pinching {
                let (a, b) = (st.touches[0], st.touches[1]);
                let (mid, spread) = ((a + b) * 0.5, a.distance(b).max(1.0));
                if let Some((last_mid, last_spread)) = st.pinch {
                    let before = cam.canvas_at(last_mid.x, last_mid.y);
                    let zoomed = cam.scale * f64::from(spread / last_spread);
                    cam.scale =
                        zoomed.clamp(*script::Camera::SCALE.start(), *script::Camera::SCALE.end());
                    let after = cam.canvas_at(mid.x, mid.y);
                    cam.x += before[0] - after[0];
                    cam.y += before[1] - after[1];
                }
                st.pinch = Some((mid, spread));
            } else {
                st.pinch = None;
            }
        }
        if let Some(m) = ctx.mouse().filter(|_| over.is_none()) {
            if input.left_click {
                let does = if cam.draw { Does::Draw } else { Does::Pan };
                st.canvas_press = Some(CanvasPress::new(m, input.time, does));
            }
            if let Some(press) = &mut st.canvas_press
                && input.left_down
            {
                press.drag |= pinching || press.start.distance(m) > DRAG_SLOP;
                if press.does != Does::Pan && (pinching || press.held) {
                    part.last = press.does == Does::Drawing;
                    part.cancelled = part.last;
                    press.does = Does::Nothing;
                }
                if press.drag && !pinching {
                    match press.does {
                        Does::Pan => pan(&mut cam, press.last, m),
                        Does::Draw => {
                            part.first = true;
                            part.points
                                .extend([drag_point(&cam, press.start), drag_point(&cam, m)]);
                            press.does = Does::Drawing;
                        }
                        Does::Drawing if m != press.last => part.points.push(drag_point(&cam, m)),
                        Does::Drawing | Does::Nothing => {}
                    }
                }
                press.last = m;
                #[cfg(feature = "mobile_ui")]
                if !press.drag
                    && !press.held
                    && input.time - press.since >= crate::gui::render::LONG_PRESS_SECS
                {
                    press.held = true;
                    clicks.push((UiButton::Right, press.start));
                }
            }
            if input.right_click {
                clicks.push((UiButton::Right, m));
            }
            if input.middle_click {
                if cam.draw {
                    st.canvas_middle = Some(CanvasPress::new(m, input.time, Does::Pan));
                } else {
                    clicks.push((UiButton::Middle, m));
                }
            }
            if let Some(press) = &mut st.canvas_middle
                && input.middle_down
            {
                press.drag |= press.start.distance(m) > DRAG_SLOP;
                if press.drag {
                    pan(&mut cam, press.last, m);
                }
                press.last = m;
            }
            if input.scroll != 0.0 {
                let before = cam.canvas_at(m.x, m.y);
                let zoomed = cam.scale * ZOOM_STEP.powf(f64::from(input.scroll));
                cam.scale =
                    zoomed.clamp(*script::Camera::SCALE.start(), *script::Camera::SCALE.end());
                let after = cam.canvas_at(m.x, m.y);
                cam.x += before[0] - after[0];
                cam.y += before[1] - after[1];
            }
        }
        if input.left_release || !input.left_down {
            if let Some(press) = st.canvas_press.take() {
                if press.does == Does::Drawing {
                    part.last = true;
                    if let Some(m) = ctx.mouse().filter(|&m| m != press.last) {
                        part.points.push(drag_point(&cam, m));
                    }
                } else if !press.drag && !press.held {
                    clicks.push((UiButton::Left, press.start));
                }
            }
        }
        if !input.middle_down
            && let Some(press) = st.canvas_middle.take()
            && !press.drag
        {
            clicks.push((UiButton::Middle, press.start));
        }
        *cam
    };
    if part != DragPart::default() {
        script::ui_canvas_drag(list, part);
    }
    for (button, at) in clicks {
        script::ui_canvas_click(list.serial, button, at.x, at.y);
    }

    p.fill(0.0, 0.0, ctx.vw, ctx.vh, BACKDROP);
    script::draw_canvas(p, cam, ctx.vw, ctx.vh);
    script::draw_canvas_overlay(p);
    p.fill(0.0, 0.0, ctx.vw, HEAD_H, look.header());
    p.fill(0.0, HEAD_H - 1.0, ctx.vw, 1.0, look.accent());
    let title = p.fit(&list.title, ctx.vw - 2.0 * PAD);
    p.text_centered(
        &title,
        ctx.vw / 2.0,
        ((HEAD_H - GLYPH_H) / 2.0).floor(),
        look.text_title(),
        look.shadow,
    );

    if let Some(over) = over
        && let Some(answer) = draw_prompt(
            p,
            st,
            look,
            ctx,
            list.serial,
            &over.title,
            &over.default,
            crate::lang::tr!("lua_list.done"),
            true,
        )
    {
        script::ui_prompt(list.serial, answer);
        release_field(st);
    }
}

fn buttons_w(p: &Painter, labels: &[String]) -> f32 {
    labels
        .iter()
        .map(|l| (p.atlas.font.width_str(l) + 2.0 * BUTTON_PAD).floor() + BUTTON_GAP)
        .sum()
}

pub fn draw(p: &mut Painter, st: &mut LuaListState, look: Look, ctx: &ScreenCtx) {
    st.tap.track(&Pane {
        input: ctx.input,
        mouse: ctx.mouse(),
    });
    let Some(list) = st.list.clone() else {
        return;
    };
    match &list.form {
        UiForm::Rows => {}
        UiForm::Prompt(default) => {
            if let Some(answer) = draw_prompt(
                p,
                st,
                look,
                ctx,
                list.serial,
                &list.title,
                default,
                crate::lang::tr!("lua_list.done"),
                false,
            ) {
                st.list = None;
                script::ui_prompt(list.serial, answer);
            }
            return;
        }
        UiForm::File(ask) => return draw_file(p, st, look, ctx, &list, ask),
        UiForm::Canvas(over) => return draw_canvas(p, st, look, ctx, &list, over.as_ref()),
    }
    let rows = list.rows.len();
    let row_h = if list.rows.iter().any(|r| r.item.is_some()) {
        ICON_ROW_H
    } else {
        ROW_H
    };
    let content_h = rows as f32 * row_h;
    let foot_h = if list.footer.is_empty() { 0.0 } else { FOOT_H };

    let room = (ctx.vh - 2.0 * MARGIN - HEAD_H - foot_h - 2.0 * PAD).max(row_h);
    let list_h = content_h.min(room).max(row_h);
    let panel_h = HEAD_H + 2.0 * PAD + list_h + foot_h;
    let (x, y, panel_w) = draw_card(p, ctx, look, &list.title, panel_h);

    let overflow = content_h > list_h;
    let list_x = x + PAD;
    let list_y = y + HEAD_H + PAD;
    let bar = if overflow {
        options::SCROLLBAR_GAP + options::SCROLLBAR_W
    } else {
        0.0
    };
    let row_w = panel_w - 2.0 * PAD - bar;

    let max_scroll = (content_h - list_h).max(0.0);
    let keys = ctx.input.down_arrow as i32 - ctx.input.up_arrow as i32;
    let pages = ctx.input.page_down as i32 - ctx.input.page_up as i32;
    st.scroll = (st.scroll + keys as f32 * row_h + pages as f32 * list_h).clamp(0.0, max_scroll);
    options::scroll_input_in(
        &mut st.scroll,
        &mut st.drag,
        ctx,
        list_x,
        row_w,
        (x, panel_w),
        list_y,
        list_h,
        content_h,
    );
    let input = options::masked_input(ctx, (list_x, list_y, row_w, list_h), st.drag.is_some());
    let rctx = ctx.with_input(&input);
    let button = if input.left_click {
        Some(UiButton::Left)
    } else if input.right_click {
        Some(UiButton::Right)
    } else if input.middle_click {
        Some(UiButton::Middle)
    } else {
        None
    };

    let clip = p.push_clip(list_x, list_y, row_w, list_h);
    let first = (st.scroll / row_h) as usize;
    let shown = (list_h / row_h).ceil() as usize + 1;
    for (i, row) in list.rows.iter().enumerate().skip(first).take(shown) {
        let ry = (list_y + i as f32 * row_h - st.scroll).floor();
        let mut tx = list_x + ROW_PAD;
        let mut text_w = row_w - 2.0 * ROW_PAD;
        let hovered = rctx.hovering(list_x, ry, row_w, row_h);
        if hovered {
            p.fill(list_x, ry, row_w, row_h, look.row_hover());
        }
        let mut pressed = None;
        if !row.buttons.is_empty() {
            let mut bx = list_x + row_w - ROW_PAD - buttons_w(p, &row.buttons) + BUTTON_GAP;
            let bh = ROW_H - 2.0;
            let by = ry + ((row_h - bh) / 2.0).floor();
            for (b, label) in row.buttons.iter().enumerate() {
                let bw = (p.atlas.font.width_str(label) + 2.0 * BUTTON_PAD).floor();
                let over = rctx.hovering(bx, by, bw, bh);
                kit::paint_button(p, look, bx, by, bw, bh, label, Tone::Action, over);
                if over {
                    pressed = Some(b);
                }
                bx += bw + BUTTON_GAP;
            }
            text_w -= buttons_w(p, &row.buttons) + DETAIL_GAP;
        }
        if hovered && let Some(b) = button {
            script::ui_click(list.serial, i, b, pressed);
        }
        if let Some(id) = row.item {
            p.item_icon(id, tx, ry + ((row_h - ICON) / 2.0).floor());
            tx += ICON + ROW_PAD;
            text_w -= ICON + ROW_PAD;
        }
        let ty = ry + ((row_h - GLYPH_H) / 2.0).floor();
        let mut left_w = text_w;
        if !row.detail.is_empty() {
            let detail = p.fit(&row.detail, text_w / 2.0);
            let dw = p.atlas.font.width_str(&detail);
            p.text_plain(&detail, tx + text_w - dw, ty, look.text_dim(), look.shadow);
            left_w = text_w - dw - DETAIL_GAP;
        }
        let text = p.fit(&row.text, left_w.max(0.0));
        p.text_plain(&text, tx, ty, row.rgb & 0xFF_FFFF, look.shadow);
    }
    p.pop_clip(clip);
    options::draw_scrollbar(p, st.scroll, list_x, row_w, list_y, list_h, content_h);

    if foot_h > 0.0 {
        let footer = p.fit(&list.footer, panel_w - 2.0 * PAD);
        let fy = y + panel_h - foot_h + ((foot_h - GLYPH_H) / 2.0).floor() - 1.0;
        p.text_centered(&footer, x + panel_w / 2.0, fy, look.text_dim(), look.shadow);
    }
}
