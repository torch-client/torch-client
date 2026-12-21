#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "only Android's editor is set up per kind")
)]
pub(crate) enum Kind {
    #[default]
    Prose,
    Plain,
    #[allow(
        dead_code,
        reason = "only the code editor asks for it, and not every build has one"
    )]
    Raw,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "only Android's editor reads the setup")
)]
pub(crate) struct Field {
    pub id: u32,
    pub kind: Kind,
    pub multiline: bool,
    pub max_len: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[cfg_attr(
    not(target_os = "android"),
    allow(dead_code, reason = "only Android's raw fields produce typed input")
)]
pub(crate) enum Typed {
    Char(char),
    Backspace,
    Delete,
    #[allow(dead_code, reason = "a raw Enter is reported through take_enter")]
    Enter,
}

#[cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn show(field: Field, text: &str, anchor: usize, cursor: usize) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = field;
        web::show(text, anchor, cursor);
    }
    #[cfg(target_os = "android")]
    android::show(field, text, anchor, cursor);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let _ = (field, text, anchor, cursor);
}

#[cfg(target_os = "android")]
pub(crate) fn reconcile(field: Field, text: &str, anchor: usize, cursor: usize) {
    android::reconcile(field, text, anchor, cursor);
}

#[cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn release(id: u32) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = id;
        web::hide();
    }
    #[cfg(target_os = "android")]
    if android::release(id) {
        android::set_dismissed(false);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let _ = id;
}

pub(crate) fn hide() {
    #[cfg(target_arch = "wasm32")]
    web::hide();
    #[cfg(target_os = "android")]
    {
        android::set_dismissed(false);
        android::hide();
    }
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn pump(editor: bool) {
    #[cfg(target_os = "android")]
    android::pump(editor);
    #[cfg(not(target_os = "android"))]
    let _ = editor;
}

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub(crate) fn take_typed(out: &mut Vec<Typed>) {
    #[cfg(target_os = "android")]
    android::take_typed(out);
    #[cfg(not(target_os = "android"))]
    let _ = out;
}

pub(crate) fn arm() {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::arm();
}

#[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
pub(crate) fn arm_at(x: f32, y: f32, w: f32, h: f32) {
    touch::arm_at(x, y, w, h);
}

#[cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn claim() {
    arm();
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::unprime();
    #[cfg(all(target_arch = "wasm32", not(feature = "mobile_ui")))]
    web::note_claim();
    #[cfg(target_os = "android")]
    android::claim();
}

pub(crate) fn disarm() {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::disarm();
}

pub(crate) fn arm_zone(x: f32, y: f32, w: f32, h: f32) {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::arm_zone(x, y, w, h);
    #[cfg(not(all(target_arch = "wasm32", feature = "mobile_ui")))]
    let _ = (x, y, w, h);
}

pub(crate) fn take_zone_tap() -> bool {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    return touch::take_zone_tap();
    #[cfg(not(all(target_arch = "wasm32", feature = "mobile_ui")))]
    false
}

pub(crate) fn settle() {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::settle();
    #[cfg(all(target_arch = "wasm32", not(feature = "mobile_ui")))]
    web::release_unclaimed();
}

pub(crate) fn dismiss() {
    #[cfg(target_os = "android")]
    {
        if android::pinned() {
            return;
        }
        android::set_dismissed(true);
        android::hide();
    }
}

#[cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]
pub(crate) fn pin(on: bool) {
    #[cfg(target_os = "android")]
    {
        android::set_pinned(on);
        if on {
            android::set_dismissed(false);
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

#[cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]
pub(crate) fn reassert() {
    #[cfg(target_os = "android")]
    if android::wanted() && !android::dismissed() {
        android::reassert();
    }
}

#[cfg_attr(
    not(target_os = "android"),
    allow(
        dead_code,
        reason = "read only by the Android arm of TextBox::sync_keyboard"
    )
)]
pub(crate) fn dismissed() -> bool {
    #[cfg(target_os = "android")]
    return android::dismissed();
    #[cfg(not(target_os = "android"))]
    false
}

pub(crate) fn enter_is_text() {
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    ENTER_IS_TEXT.store(true, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
static ENTER_IS_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) fn take_enter_is_text() -> bool {
    ENTER_IS_TEXT.swap(false, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub(crate) fn soft() -> bool {
    #[cfg(target_os = "android")]
    return true;
    #[cfg(target_arch = "wasm32")]
    return web::soft();
}

#[cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn tap_gave_up() {
    #[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
    touch::skip_tap();
}

pub(crate) fn note_tap(inside: bool) {
    #[cfg(target_os = "android")]
    android::note_tap(inside);
    #[cfg(not(target_os = "android"))]
    let _ = inside;
}

pub(crate) fn resolve_taps() {
    #[cfg(target_os = "android")]
    if android::take_outside_tap() {
        crate::log_debug!(
            "input",
            "tap outside the text field: dismissing the keyboard"
        );
        dismiss();
    }
}

pub(crate) fn has_focus() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::has_focus();
    #[cfg(target_os = "android")]
    return android::wanted();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    false
}

pub(crate) fn window_active(window_focused: bool) -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::page_focused().unwrap_or(window_focused);
    #[cfg(not(target_arch = "wasm32"))]
    window_focused
}

pub(crate) fn inset_px() -> f32 {
    #[cfg(target_arch = "wasm32")]
    let px = web::inset_px();
    #[cfg(target_os = "android")]
    let px = android::inset_px();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let px = 0.0;
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    log_inset(px);
    px
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
fn log_inset(px: f32) {
    use std::sync::atomic::{AtomicI32, Ordering};
    static LAST: AtomicI32 = AtomicI32::new(-1);
    let now = px as i32;
    if LAST.swap(now, Ordering::Relaxed) != now {
        crate::log_info!("input", "soft keyboard: {now}px of window covered");
    }
}

#[cfg_attr(
    not(any(target_arch = "wasm32", target_os = "android")),
    allow(dead_code)
)]
pub(crate) fn poll(id: u32) -> Option<(String, usize, usize)> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = id;
        return web::poll();
    }
    #[cfg(target_os = "android")]
    return android::poll(id);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    {
        let _ = id;
        None
    }
}

pub(crate) fn take_enter() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::take_enter();
    #[cfg(target_os = "android")]
    return android::take_enter();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    false
}

pub(crate) fn take_tab() -> Option<bool> {
    #[cfg(target_arch = "wasm32")]
    return web::take_tab();
    #[cfg(target_os = "android")]
    return android::take_tab();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    None
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn take_backspace() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::take_backspace();
    #[cfg(not(target_arch = "wasm32"))]
    false
}

#[derive(Default)]
pub(crate) struct Nav {
    pub up: bool,
    pub down: bool,
    pub page_up: bool,
    pub page_down: bool,
}

pub(crate) fn take_escape() -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::take_escape();
    #[cfg(target_os = "android")]
    return android::take_escape();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    false
}

pub(crate) fn take_nav() -> Nav {
    #[cfg(target_arch = "wasm32")]
    return web::take_nav();
    #[cfg(target_os = "android")]
    return android::take_nav();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    Nav::default()
}

pub(crate) fn take_field_key(key: bevy::input::keyboard::KeyCode) -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::take_field_key(&format!("{key:?}"));
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = key;
        false
    }
}

pub(crate) fn take_screen_keys() -> FieldKeys {
    #[cfg(target_arch = "wasm32")]
    return FieldKeys(web::take_screen_keys());
    #[cfg(not(target_arch = "wasm32"))]
    FieldKeys::default()
}

#[derive(Default)]
pub(crate) struct FieldKeys(#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))] Vec<String>);

impl FieldKeys {
    pub(crate) fn contains(&self, key: bevy::input::keyboard::KeyCode) -> bool {
        #[cfg(target_arch = "wasm32")]
        return {
            let code = format!("{key:?}");
            self.0.iter().any(|k| *k == code)
        };
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = key;
            false
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn sync(text: &str, cursor: usize) {
    sync_selection(text, cursor, cursor);
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn sync_selection(text: &str, anchor: usize, cursor: usize) {
    #[cfg(target_arch = "wasm32")]
    web::sync_selection(text, anchor, cursor);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (text, anchor, cursor);
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn install_devtools_passthrough() {
    web::install_devtools_passthrough();
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::sync::atomic::{AtomicBool, Ordering};

    use wasm_bindgen::{JsCast, prelude::Closure};
    use web_sys::{HtmlInputElement, KeyboardEvent};

    const ID: &str = "mc-text-input";

    static ENTER: AtomicBool = AtomicBool::new(false);
    static BACKSPACE: AtomicBool = AtomicBool::new(false);
    static TAB: AtomicBool = AtomicBool::new(false);
    static TAB_SHIFT: AtomicBool = AtomicBool::new(false);
    static ESCAPE: AtomicBool = AtomicBool::new(false);
    static UP: AtomicBool = AtomicBool::new(false);
    static DOWN: AtomicBool = AtomicBool::new(false);
    static PAGE_UP: AtomicBool = AtomicBool::new(false);
    static PAGE_DOWN: AtomicBool = AtomicBool::new(false);
    static F12: AtomicBool = AtomicBool::new(false);

    thread_local! {
        static FIELD_KEYS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
        static SCREEN_KEYS: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    const FIELD_KEYS_CAP: usize = 32;

    pub(super) fn take_field_key(code: &str) -> bool {
        FIELD_KEYS.with_borrow_mut(|keys| {
            let hit = keys.iter().any(|k| k == code);
            keys.clear();
            hit
        })
    }

    pub(super) fn take_screen_keys() -> Vec<String> {
        SCREEN_KEYS.with_borrow_mut(std::mem::take)
    }

    #[cfg(not(feature = "mobile_ui"))]
    static CLAIMED: AtomicBool = AtomicBool::new(false);
    #[cfg(not(feature = "mobile_ui"))]
    static UNCLAIMED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
    #[cfg(not(feature = "mobile_ui"))]
    const UNCLAIMED_FRAMES: u8 = 2;

    #[cfg(not(feature = "mobile_ui"))]
    pub(super) fn note_claim() {
        CLAIMED.store(true, Ordering::Relaxed);
    }

    #[cfg(not(feature = "mobile_ui"))]
    pub(super) fn release_unclaimed() {
        if CLAIMED.swap(false, Ordering::Relaxed) || !has_focus() {
            UNCLAIMED.store(0, Ordering::Relaxed);
            return;
        }
        if UNCLAIMED.fetch_add(1, Ordering::Relaxed) + 1 >= UNCLAIMED_FRAMES {
            UNCLAIMED.store(0, Ordering::Relaxed);
            crate::log_debug!(
                "input",
                "no text field claimed the keyboard: returning it to the canvas"
            );
            hide();
        }
    }

    pub(super) fn install_devtools_passthrough() {
        let Some(window) = web_sys::window() else {
            return;
        };
        let on_keydown = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if event.key() == "F12" {
                F12.store(true, Ordering::Relaxed);
                event.stop_propagation();
            }
        });
        let _ = window.add_event_listener_with_callback_and_bool(
            "keydown",
            on_keydown.as_ref().unchecked_ref(),
            true,
        );
        on_keydown.forget();
    }

    pub(super) fn field() -> Option<HtmlInputElement> {
        let doc = web_sys::window()?.document()?;
        if let Some(el) = doc.get_element_by_id(ID) {
            return el.dyn_into().ok();
        }
        let el: HtmlInputElement = doc.create_element("input").ok()?.dyn_into().ok()?;
        el.set_id(ID);
        let _ = el.set_attribute("autocomplete", "off");
        let _ = el.set_attribute("autocapitalize", "off");
        let _ = el.set_attribute("autocorrect", "off");
        let _ = el.set_attribute("spellcheck", "false");
        let style = el.style();
        let _ = style.set_property("position", "fixed");
        let _ = style.set_property("top", "-1000px");
        let _ = style.set_property("left", "0");
        let _ = style.set_property("opacity", "0");
        let _ = style.set_property("font-size", "16px");
        doc.body()?.append_child(&el).ok()?;

        let on_blur = Closure::<dyn FnMut()>::new(|| {
            #[cfg(feature = "mobile_ui")]
            super::touch::release_zone();
            if let Some(canvas) = canvas() {
                let _ = canvas.focus();
            }
        });
        let _ = el.add_event_listener_with_callback("blur", on_blur.as_ref().unchecked_ref());
        on_blur.forget();

        let on_keydown = Closure::<dyn FnMut(KeyboardEvent)>::new(|event: KeyboardEvent| {
            if !event.repeat() {
                let code = event.code();
                for latch in [&FIELD_KEYS, &SCREEN_KEYS] {
                    latch.with_borrow_mut(|keys| {
                        if keys.len() < FIELD_KEYS_CAP {
                            keys.push(code.clone());
                        }
                    });
                }
            }
            match event.key().as_str() {
                "Enter" => ENTER.store(true, Ordering::Relaxed),
                "Backspace" => {
                    BACKSPACE.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "Escape" => {
                    ESCAPE.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "ArrowUp" => {
                    UP.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "ArrowDown" => {
                    DOWN.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "PageUp" => {
                    PAGE_UP.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "PageDown" => {
                    PAGE_DOWN.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                "Tab" => {
                    TAB_SHIFT.store(event.shift_key(), Ordering::Relaxed);
                    TAB.store(true, Ordering::Relaxed);
                    event.prevent_default();
                }
                _ => {}
            }
        });
        let _ = el.add_event_listener_with_callback("keydown", on_keydown.as_ref().unchecked_ref());
        on_keydown.forget();

        Some(el)
    }

    pub(super) fn canvas() -> Option<web_sys::HtmlElement> {
        web_sys::window()?
            .document()?
            .get_element_by_id("canvas")?
            .dyn_into()
            .ok()
    }

    pub(super) fn px_per_css() -> f64 {
        let dpr = web_sys::window().map_or(1.0, |w| w.device_pixel_ratio());
        let Some(canvas) = canvas().and_then(|c| c.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            return dpr;
        };
        let width = canvas.get_bounding_client_rect().width();
        if width > 0.0 && canvas.width() > 0 {
            f64::from(canvas.width()) / width
        } else {
            dpr
        }
    }

    pub(super) fn show(text: &str, anchor: usize, cursor: usize) {
        sync_selection(text, anchor, cursor);
        if let Some(el) = field() {
            let _ = el.focus();
            sync_selection(text, anchor, cursor);
        }
    }

    pub(super) fn hide() {
        if let Some(el) = field() {
            let _ = el.blur();
        }
    }

    pub(super) fn sync_selection(text: &str, anchor: usize, cursor: usize) {
        let Some(el) = field() else { return };
        if el.value() != text {
            el.set_value(text);
        }
        let units = |chars: usize| -> u32 {
            text.chars()
                .take(chars)
                .map(|c| c.len_utf16() as u32)
                .sum::<u32>()
        };
        let (a, c) = (units(anchor), units(cursor));
        let dir = if c < a { "backward" } else { "forward" };
        let _ = el.set_selection_range_with_direction(a.min(c), a.max(c), dir);
    }

    pub(super) fn take_enter() -> bool {
        let _ = field();
        ENTER.swap(false, Ordering::Relaxed)
    }

    pub(super) fn take_tab() -> Option<bool> {
        let _ = field();
        TAB.swap(false, Ordering::Relaxed)
            .then(|| TAB_SHIFT.load(Ordering::Relaxed))
    }

    pub(super) fn take_escape() -> bool {
        let _ = field();
        ESCAPE.swap(false, Ordering::Relaxed)
    }

    pub(super) fn take_nav() -> super::Nav {
        let _ = field();
        super::Nav {
            up: UP.swap(false, Ordering::Relaxed),
            down: DOWN.swap(false, Ordering::Relaxed),
            page_up: PAGE_UP.swap(false, Ordering::Relaxed),
            page_down: PAGE_DOWN.swap(false, Ordering::Relaxed),
        }
    }

    pub(super) fn take_backspace() -> bool {
        let _ = field();
        BACKSPACE.swap(false, Ordering::Relaxed)
    }

    pub(super) fn inset_px() -> f32 {
        let Some(win) = web_sys::window() else {
            return 0.0;
        };
        let Some(vv) = win.visual_viewport() else {
            return 0.0;
        };
        let Some(inner) = win.inner_height().ok().and_then(|v| v.as_f64()) else {
            return 0.0;
        };
        let covered = (inner - (vv.height() + vv.offset_top())).max(0.0);
        if covered > SOFT_MIN_CSS && win.navigator().max_touch_points() > 0 && has_focus() {
            SOFT.store(true, Ordering::Relaxed);
        }
        (covered * px_per_css()) as f32
    }

    const SOFT_MIN_CSS: f64 = 120.0;
    static SOFT: AtomicBool = AtomicBool::new(false);

    pub(super) fn soft() -> bool {
        SOFT.load(Ordering::Relaxed)
    }

    pub(super) fn has_focus() -> bool {
        let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
            return false;
        };
        let Some(el) = doc.get_element_by_id(ID) else {
            return false;
        };
        doc.active_element().is_some_and(|active| active == el)
    }

    pub(super) fn page_focused() -> Option<bool> {
        web_sys::window()?.document()?.has_focus().ok()
    }

    pub(super) fn poll() -> Option<(String, usize, usize)> {
        let el = field()?;
        let value = el.value();
        let to_char = |units: u32| -> usize {
            let mut seen = 0u32;
            for (i, c) in value.chars().enumerate() {
                if seen >= units {
                    return i;
                }
                seen += c.len_utf16() as u32;
            }
            value.chars().count()
        };
        let start = el.selection_start().ok().flatten().map(to_char);
        let end = el.selection_end().ok().flatten().map(to_char);
        let backward = el
            .selection_direction()
            .ok()
            .flatten()
            .is_some_and(|d| d == "backward");
        let (cursor, anchor) = match (start, end) {
            (Some(s), Some(e)) if backward => (s, e),
            (Some(s), Some(e)) => (e, s),
            (s, e) => {
                let pos = e.or(s).unwrap_or(0);
                (pos, pos)
            }
        };
        Some((value, cursor, anchor))
    }
}

#[cfg(all(target_arch = "wasm32", feature = "mobile_ui"))]
mod touch {
    use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};

    use wasm_bindgen::{JsCast, prelude::Closure};
    use web_sys::{HtmlInputElement, TouchEvent};

    use super::web::{canvas, field, has_focus, hide, px_per_css};

    const ARM_WINDOW_MS: f64 = 250.0;
    const SETTLE_FRAMES: u8 = 3;

    static ARMED_AT: AtomicU64 = AtomicU64::new(0);
    static LISTENERS: AtomicBool = AtomicBool::new(false);
    static PRIMED: AtomicBool = AtomicBool::new(false);
    static PRIMED_AGE: AtomicU8 = AtomicU8::new(0);
    static ZONE_AT: AtomicU64 = AtomicU64::new(0);
    static ZONE: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
    static ZONE_TAP: AtomicBool = AtomicBool::new(false);
    static ZONE_HELD: AtomicBool = AtomicBool::new(false);

    pub(super) fn arm() {
        ARMED_AT.store(js_sys::Date::now().to_bits(), Ordering::Relaxed);
        install();
    }

    static FIELDS: std::sync::Mutex<Vec<(f64, [f32; 4])>> = std::sync::Mutex::new(Vec::new());

    pub(super) fn arm_at(x: f32, y: f32, w: f32, h: f32) {
        let now = js_sys::Date::now();
        let rect = [x, y, w, h];
        if let Ok(mut fields) = FIELDS.lock() {
            fields.retain(|(at, r)| now - at <= ARM_WINDOW_MS && *r != rect);
            fields.push((now, rect));
        }
        install();
    }

    fn on_field(client: (f64, f64)) -> bool {
        let Some(canvas) = canvas() else { return false };
        let dpr = px_per_css();
        let bounds = canvas.get_bounding_client_rect();
        let px = ((client.0 - bounds.left()) * dpr) as f32;
        let py = ((client.1 - bounds.top()) * dpr) as f32;
        let now = js_sys::Date::now();
        FIELDS.lock().is_ok_and(|fields| {
            fields.iter().any(|(at, [x, y, w, h])| {
                now - at <= ARM_WINDOW_MS && px >= *x && px <= x + w && py >= *y && py <= y + h
            })
        })
    }

    pub(super) fn arm_zone(x: f32, y: f32, w: f32, h: f32) {
        ZONE_AT.store(js_sys::Date::now().to_bits(), Ordering::Relaxed);
        for (slot, v) in ZONE.iter().zip([x, y, w, h]) {
            slot.store(v.to_bits(), Ordering::Relaxed);
        }
        install();
    }

    const SKIP_WINDOW_MS: f64 = 1000.0;
    static SKIP_AT: AtomicU64 = AtomicU64::new(0);

    pub(super) fn skip_tap() {
        SKIP_AT.store(js_sys::Date::now().to_bits(), Ordering::Relaxed);
    }

    pub(super) fn disarm() {
        ARMED_AT.store(0, Ordering::Relaxed);
        ZONE_AT.store(0, Ordering::Relaxed);
    }

    pub(super) fn take_zone_tap() -> bool {
        ZONE_TAP.swap(false, Ordering::Relaxed)
    }

    pub(super) fn release_zone() {
        ZONE_HELD.store(false, Ordering::Relaxed);
    }

    pub(super) fn unprime() {
        PRIMED.store(false, Ordering::Relaxed);
    }

    fn refocus(el: &HtmlInputElement) {
        let start = el.selection_start().ok().flatten();
        let end = el.selection_end().ok().flatten();
        let _ = el.blur();
        let _ = el.focus();
        if let (Some(start), Some(end)) = (start, end) {
            let _ = el.set_selection_range(start, end);
        }
    }

    fn prime(cycle: bool, client: Option<(f64, f64)>) {
        let armed = f64::from_bits(ARMED_AT.load(Ordering::Relaxed));
        let held = has_focus();
        let vouched = js_sys::Date::now() - armed <= ARM_WINDOW_MS || client.is_some_and(on_field);
        if !vouched || (held && !cycle) {
            return;
        }
        let skipped = f64::from_bits(SKIP_AT.load(Ordering::Relaxed));
        if !held && !client.is_some_and(on_field) && js_sys::Date::now() - skipped < SKIP_WINDOW_MS
        {
            return;
        }
        let Some(el) = field() else { return };
        if held {
            refocus(&el);
        } else {
            let _ = el.focus();
            PRIMED_AGE.store(0, Ordering::Relaxed);
            PRIMED.store(true, Ordering::Relaxed);
        }
    }

    fn zone_hit(event: &TouchEvent) -> Option<bool> {
        let at = f64::from_bits(ZONE_AT.load(Ordering::Relaxed));
        if js_sys::Date::now() - at > ARM_WINDOW_MS {
            return None;
        }
        let touch = event.changed_touches().get(0)?;
        let rect = canvas()?.get_bounding_client_rect();
        if rect.width() <= 0.0 || rect.height() <= 0.0 {
            return None;
        }
        let fx = ((f64::from(touch.client_x()) - rect.left()) / rect.width()) as f32;
        let fy = ((f64::from(touch.client_y()) - rect.top()) / rect.height()) as f32;
        let [x, y, w, h] = [0, 1, 2, 3].map(|i| f32::from_bits(ZONE[i].load(Ordering::Relaxed)));
        let inside = fx >= x && fx <= x + w && fy >= y && fy <= y + h;
        crate::log_debug!(
            "input",
            "keyboard zone {}: ({fx:.3}, {fy:.3}) against ({x:.3}, {y:.3}) {w:.3}x{h:.3}, inside: {inside}",
            event.type_(),
        );
        Some(inside)
    }

    fn claim_zone() {
        ZONE_TAP.store(true, Ordering::Relaxed);
        ZONE_HELD.store(true, Ordering::Relaxed);
    }

    fn zone_press(event: &TouchEvent) {
        if zone_hit(event) == Some(true)
            && let Some(el) = field()
        {
            let _ = el.focus();
            claim_zone();
        }
    }

    fn zone_touch(event: &TouchEvent) -> bool {
        let Some(inside) = zone_hit(event) else {
            return false;
        };
        if inside {
            if let Some(el) = field() {
                if has_focus() {
                    refocus(&el);
                } else {
                    let _ = el.focus();
                }
                claim_zone();
            }
            return true;
        }
        if ZONE_HELD.swap(false, Ordering::Relaxed) {
            ARMED_AT.store(0, Ordering::Relaxed);
            hide();
            return true;
        }
        false
    }

    fn install() {
        if LISTENERS.swap(true, Ordering::Relaxed) {
            return;
        }
        let (Some(canvas), Some(_)) = (canvas(), field()) else {
            LISTENERS.store(false, Ordering::Relaxed);
            return;
        };
        let on_press =
            Closure::<dyn FnMut(TouchEvent)>::new(|event: TouchEvent| zone_press(&event));
        let _ = canvas
            .add_event_listener_with_callback("touchstart", on_press.as_ref().unchecked_ref());
        on_press.forget();
        let on_touch = Closure::<dyn FnMut(TouchEvent)>::new(|event: TouchEvent| {
            if !zone_touch(&event) {
                let at = event
                    .changed_touches()
                    .get(0)
                    .map(|t| (f64::from(t.client_x()), f64::from(t.client_y())));
                prime(true, at);
            }
        });
        let _ =
            canvas.add_event_listener_with_callback("touchend", on_touch.as_ref().unchecked_ref());
        on_touch.forget();
        let on_click =
            Closure::<dyn FnMut(wasm_bindgen::JsValue)>::new(|event: wasm_bindgen::JsValue| {
                let coord = |name: &str| {
                    js_sys::Reflect::get(&event, &wasm_bindgen::JsValue::from_str(name))
                        .ok()
                        .and_then(|v| v.as_f64())
                };
                prime(false, coord("clientX").zip(coord("clientY")));
            });
        let _ = canvas.add_event_listener_with_callback("click", on_click.as_ref().unchecked_ref());
        on_click.forget();
    }

    pub(super) fn settle() {
        if !PRIMED.load(Ordering::Relaxed) {
            return;
        }
        if PRIMED_AGE.fetch_add(1, Ordering::Relaxed) + 1 >= SETTLE_FRAMES {
            PRIMED.store(false, Ordering::Relaxed);
            hide();
        }
    }
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use std::sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering},
    };

    use bevy::android::android_activity::AndroidApp;
    use jni::{
        Env, JValue, JavaVM,
        errors::Result,
        jni_sig, jni_str,
        objects::{Global, JClass, JObject, JObjectArray, JString},
    };

    use super::{Field, Nav, Typed};
    use crate::platform::text_mirror::{Mirror, Op};

    static WANTED: AtomicBool = AtomicBool::new(false);

    static MIRROR: Mutex<Mirror> = Mutex::new(Mirror::new());

    static CLASS: OnceLock<Global<JClass<'static>>> = OnceLock::new();

    fn mirror() -> MutexGuard<'static, Mirror> {
        MIRROR.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sync_wanted(m: &Mirror) {
        let on = m.owner().is_some();
        if WANTED.swap(on, Ordering::Relaxed) != on {
            crate::log_info!(
                "input",
                "soft keyboard: {}",
                if on { "show" } else { "hide" }
            );
        }
    }

    pub(super) fn show(field: Field, text: &str, anchor: usize, cursor: usize) {
        let mut m = mirror();
        m.show(field, text, anchor, cursor);
        sync_wanted(&m);
    }

    pub(super) fn reconcile(field: Field, text: &str, anchor: usize, cursor: usize) {
        mirror().reconcile(field, text, anchor, cursor);
    }

    pub(super) fn release(id: u32) -> bool {
        let mut m = mirror();
        let released = m.release(id);
        sync_wanted(&m);
        released
    }

    pub(super) fn hide() {
        let mut m = mirror();
        m.hide();
        sync_wanted(&m);
    }

    pub(super) fn reassert() {
        mirror().reassert();
    }

    pub(super) fn claim() {
        mirror().claim();
    }

    pub(super) fn poll(id: u32) -> Option<(String, usize, usize)> {
        mirror().poll(id)
    }

    pub(super) fn take_enter() -> bool {
        mirror().take_enter()
    }

    pub(super) fn take_tab() -> Option<bool> {
        mirror().take_tab()
    }

    pub(super) fn take_escape() -> bool {
        mirror().take_escape()
    }

    pub(super) fn take_nav() -> Nav {
        mirror().take_nav()
    }

    pub(super) fn take_typed(out: &mut Vec<Typed>) {
        mirror().take_typed(out);
    }

    pub(super) fn pump(editor: bool) {
        let (op, owned, failed) = {
            let mut m = mirror();
            let op = m.begin_pump(editor);
            sync_wanted(&m);
            (op, m.owner().is_some(), m.failed())
        };
        if let Some(op) = op {
            if failed {
                match op {
                    Op::Apply { raise: true, .. } => plain(true),
                    Op::Hide { .. } => plain(false),
                    Op::Apply { .. } => {}
                }
            } else {
                match send(&op) {
                    Some(Ok(())) => {}
                    Some(Err(e)) => fail(&e.to_string()),
                    None => crate::log_warn!("input", "soft keyboard: no AndroidApp yet"),
                }
            }
        }
        if !owned || failed {
            return;
        }
        let events = match drain() {
            Some(Ok(events)) => events,
            Some(Err(e)) => {
                fail(&e.to_string());
                return;
            }
            None => return,
        };
        if events.is_empty() {
            return;
        }
        let failure = {
            let mut m = mirror();
            let mut failure = None;
            for event in &events {
                if let Some(message) = m.feed(event) {
                    failure = Some(message);
                }
            }
            failure
        };
        if let Some(message) = failure {
            abandon(&message);
        }
    }

    fn fail(message: &str) {
        if mirror().set_failed() {
            abandon(message);
        }
    }

    fn abandon(message: &str) {
        crate::log_warn!(
            "input",
            "soft keyboard: text editor failed, using plain key events from now on: {message}"
        );
        let (owned, epoch) = {
            let m = mirror();
            (m.owner().is_some(), m.generation())
        };
        let _ = send(&Op::Hide { epoch });
        plain(owned);
    }

    fn plain(on: bool) {
        let Some(app) = bevy::android::ANDROID_APP.get() else {
            crate::log_warn!("input", "soft keyboard: no AndroidApp yet");
            return;
        };
        if on {
            app.show_soft_input(false);
        } else {
            app.hide_soft_input(false);
        }
    }

    fn class(
        env: &mut Env<'_>,
        activity: &JObject<'_>,
    ) -> Result<&'static Global<JClass<'static>>> {
        if let Some(class) = CLASS.get() {
            return Ok(class);
        }
        let local =
            crate::platform::java::app_class(env, activity, "com.torchclient.game.TextMirror")?;
        let global = env.new_global_ref(&local)?;
        Ok(CLASS.get_or_init(|| global))
    }

    fn send(op: &Op) -> Option<Result<()>> {
        crate::platform::java::with_activity(|env, activity| {
            let class = class(env, activity)?;
            match op {
                Op::Apply {
                    epoch,
                    mode,
                    multiline,
                    max_len,
                    content,
                    raise,
                } => {
                    let (text, sel_start, sel_end) = match content {
                        Some((text, start, end)) => (text.as_str(), *start, *end),
                        None => ("", 0, 0),
                    };
                    let text: JObject = env.new_string(text)?.into();
                    let int = |v: usize| i32::try_from(v).unwrap_or(i32::MAX);
                    env.call_static_method(
                        class,
                        jni_str!("apply"),
                        jni_sig!("(Landroid/app/Activity;IIZIZLjava/lang/String;IIZ)V"),
                        &[
                            JValue::Object(activity),
                            JValue::Int(*epoch as i32),
                            JValue::Int(*mode as i32),
                            JValue::Bool(*multiline),
                            JValue::Int(int(*max_len)),
                            JValue::Bool(content.is_some()),
                            JValue::Object(&text),
                            JValue::Int(int(sel_start)),
                            JValue::Int(int(sel_end)),
                            JValue::Bool(*raise),
                        ],
                    )?;
                }
                Op::Hide { epoch } => {
                    env.call_static_method(
                        class,
                        jni_str!("hide"),
                        jni_sig!("(Landroid/app/Activity;I)V"),
                        &[JValue::Object(activity), JValue::Int(*epoch as i32)],
                    )?;
                }
            }
            Ok(())
        })
    }

    fn drain() -> Option<Result<Vec<String>>> {
        crate::platform::java::with_activity(|env, activity| {
            let class = class(env, activity)?;
            let array = env
                .call_static_method(
                    class,
                    jni_str!("drain"),
                    jni_sig!("()[Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if array.is_null() {
                return Ok(Vec::new());
            }
            let array = env.cast_local::<JObjectArray>(array)?;
            let len = array.len(env)?;
            let mut events = Vec::with_capacity(len);
            for i in 0..len {
                let event = array.get_element(env, i)?;
                let event = env.cast_local::<JString>(event)?;
                events.push(event.try_to_string(env)?);
                env.delete_local_ref(event);
            }
            Ok(events)
        })
    }

    pub(super) fn wanted() -> bool {
        WANTED.load(Ordering::Relaxed)
    }

    static DISMISSED: AtomicBool = AtomicBool::new(false);
    static PINNED: AtomicBool = AtomicBool::new(false);

    pub(super) fn set_pinned(on: bool) {
        PINNED.store(on, Ordering::Relaxed);
    }

    pub(super) fn pinned() -> bool {
        PINNED.load(Ordering::Relaxed)
    }
    static TAP_OUTSIDE: AtomicBool = AtomicBool::new(false);
    static TAP_INSIDE: AtomicBool = AtomicBool::new(false);

    pub(super) fn set_dismissed(on: bool) {
        DISMISSED.store(on, Ordering::Relaxed);
    }

    pub(super) fn dismissed() -> bool {
        DISMISSED.load(Ordering::Relaxed)
    }

    pub(super) fn note_tap(inside: bool) {
        if inside {
            TAP_INSIDE.store(true, Ordering::Relaxed);
            DISMISSED.store(false, Ordering::Relaxed);
        } else {
            TAP_OUTSIDE.store(true, Ordering::Relaxed);
        }
    }

    pub(super) fn take_outside_tap() -> bool {
        let outside = TAP_OUTSIDE.swap(false, Ordering::Relaxed);
        let inside = TAP_INSIDE.swap(false, Ordering::Relaxed);
        outside && !inside
    }

    pub(super) fn inset_px() -> f32 {
        const POLL_MS: u64 = 50;
        static CACHED: AtomicI32 = AtomicI32::new(0);
        static NEXT_READ_MS: AtomicU64 = AtomicU64::new(0);

        let now = crate::platform::time::epoch_ms();
        if now >= NEXT_READ_MS.load(Ordering::Relaxed) {
            NEXT_READ_MS.store(now + POLL_MS, Ordering::Relaxed);
            CACHED.store(read_ime_inset().unwrap_or(0), Ordering::Relaxed);
        }
        CACHED.load(Ordering::Relaxed) as f32
    }

    fn read_ime_inset() -> Option<i32> {
        let app = bevy::android::ANDROID_APP.get()?;
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
        vm.attach_current_thread(|env| {
            let bottom = ime_bottom(env, app);
            if bottom.is_err() {
                env.exception_clear();
            }
            bottom
        })
        .ok()
    }

    fn ime_bottom(env: &mut Env<'_>, app: &AndroidApp) -> Result<i32> {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let window = env
            .call_method(
                &activity,
                jni_str!("getWindow"),
                jni_sig!("()Landroid/view/Window;"),
                &[],
            )?
            .l()?;
        let decor = env
            .call_method(
                &window,
                jni_str!("getDecorView"),
                jni_sig!("()Landroid/view/View;"),
                &[],
            )?
            .l()?;
        let insets = env
            .call_method(
                &decor,
                jni_str!("getRootWindowInsets"),
                jni_sig!("()Landroid/view/WindowInsets;"),
                &[],
            )?
            .l()?;
        let kind = env
            .call_static_method(
                jni_str!("android/view/WindowInsets$Type"),
                jni_str!("ime"),
                jni_sig!("()I"),
                &[],
            )?
            .i()?;
        let ime = env
            .call_method(
                &insets,
                jni_str!("getInsets"),
                jni_sig!("(I)Landroid/graphics/Insets;"),
                &[JValue::Int(kind)],
            )?
            .l()?;
        env.get_field(&ime, jni_str!("bottom"), jni_sig!("I"))?.i()
    }
}
