#[cfg(not(feature = "module_panel"))]
mod columns;
pub(crate) mod kit;
#[cfg(lua_mods)]
mod mod_editor;
#[cfg(lua_mods)]
pub(crate) mod mods;
#[cfg(lua_mods)]
mod mods_explore;
#[cfg(feature = "module_panel")]
mod panel;
mod picker;
mod profiles;
pub(crate) mod theme;

use std::borrow::Cow;

use bevy::prelude::Vec2;

use crate::gui::keybinds::Bound;
use crate::lang::Key;
use crate::modules::better_chat;
use crate::modules::list::BitList;
use crate::modules::registry::{
    Category, Kind, Mode, ModuleDef, ModuleIx, SettingDef, module, module_count, option_label,
    section,
};
use crate::modules::{Value, store};
use crate::text::contains_ci;
use picker::{Picker, Row};
use theme::{Custom, Palette, Slot};

use crate::gui::ScreenCtx;
#[cfg(not(feature = "module_panel"))]
use crate::gui::painter;
use crate::gui::painter::Painter;
use crate::gui::render::GuiInput;
use crate::gui::widgets::{MultiLineTextBox, TextBox};

fn listed(id: ModuleIx) -> bool {
    store().allowed(id) && !crate::modules::hidden::hidden(id)
}

const GAP: f32 = 4.0;
const TOUCH: bool = cfg!(feature = "module_panel");
const TOP_H: f32 = if TOUCH { 24.0 } else { 16.0 };
const HEADER_H: f32 = 15.0;
const PAD_BOTTOM: f32 = 4.0;
const INDENT: f32 = 5.0;

const RESET_W: f32 = 7.0;
const RESET_EDGE: f32 = 3.0;

const TOGGLE_H: f32 = if TOUCH { 20.0 } else { 12.0 };
const SLIDER_H: f32 = if TOUCH { 26.0 } else { 19.0 };
const TRACK_Y: f32 = if TOUCH { 18.0 } else { 13.0 };
const TRACK_H: f32 = if TOUCH { 4.0 } else { 2.0 };
const KNOB_D: f32 = if TOUCH { 12.0 } else { 6.0 };
const ENUM_H: f32 = if TOUCH { 22.0 } else { 15.0 };
const CHOICE_H: f32 = ENUM_H - 3.0;
const SHOW_BIND: bool = !cfg!(target_os = "android");
const BIND_H: f32 = if TOUCH { 20.0 } else { 12.0 };
const SECTION_H: f32 = if TOUCH { 20.0 } else { 13.0 };
const BLOCK_H: f32 = if TOUCH { 20.0 } else { 12.0 };
const CHIP: f32 = if TOUCH { 14.0 } else { 9.0 };
const CHANNEL_H: f32 = if TOUCH { 30.0 } else { 22.0 };
const CHANNELS_H: f32 = 3.0 * CHANNEL_H;
const LIST_H: f32 = if TOUCH { 22.0 } else { 13.0 };
const TEXTBOX_ROW_H: f32 = 13.0 + FIELD_H + 3.0;
const OPTION_H: f32 = if TOUCH { 20.0 } else { 11.0 };

fn section_title(m: &ModuleDef, slot: usize) -> Option<Key> {
    let title = section(slot)?;
    (slot..m.slots().end)
        .take_while(|&s| s == slot || section(s).is_none())
        .any(|s| store().visible(m, s))
        .then_some(title)
}

fn options_h(n: usize) -> f32 {
    2.0 + n as f32 * OPTION_H
}
const SWATCH: f32 = if TOUCH { 16.0 } else { 11.0 };
const SWATCH_H: f32 = 15.0 + SWATCH;
const TEXT_H: f32 = 8.0;

const POP_SECS: f32 = 0.16;
const POP_FROM: f32 = 0.93;

#[cfg(not(feature = "module_panel"))]
const BUTTON_W: f32 = PROFILE_W;
const BUTTON_H: f32 = if TOUCH { 20.0 } else { 12.0 };
pub(crate) const PILL_W: f32 = if TOUCH { 24.0 } else { 16.0 };
pub(crate) const PILL_H: f32 = if TOUCH { 12.0 } else { 8.0 };

const SEARCH_ROWS: usize = 6;

const TIP_W: f32 = 118.0;
const TIP_PAD: f32 = 4.0;
const TIP_LINE: f32 = 10.0;
const FIELD_H: f32 = if TOUCH { 18.0 } else { 13.0 };
const HINT_H: f32 = 11.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    Setting(u16),
    Channel(u8),
    Color(Slot, u8),
    Config(Cfg),
    #[cfg(not(feature = "module_panel"))]
    BarProfile,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cfg {
    Profile,
    Scale,
    Opacity,
    Radius,
    RowHeight,
    ColumnWidth,
}

#[derive(Clone, Copy)]
enum CfgRow {
    Profile,
    Accent,
    Surface,
    Scale,
    Slider {
        ctl: Cfg,
        name: &'static str,
        label: Key,
        min: f32,
        max: f32,
        decimals: u8,
        shown: f32,
        whole: bool,
        field: fn(&mut Look) -> &mut f32,
    },
    Toggle {
        name: &'static str,
        label: Key,
        field: fn(&mut Look) -> &mut bool,
    },
    List {
        label: Key,
        list: &'static BitList,
    },
    Advanced,
}

const ACCENT_STRIP: &str = "Accent strip";

fn cfg_shown(row: CfgRow) -> bool {
    !(TOUCH
        && matches!(
            row,
            CfgRow::Slider {
                ctl: Cfg::RowHeight | Cfg::ColumnWidth,
                ..
            } | CfgRow::Toggle {
                name: ACCENT_STRIP,
                ..
            }
        ))
}

const CFG: &[CfgRow] = &[
    CfgRow::Profile,
    CfgRow::Accent,
    CfgRow::Surface,
    CfgRow::Scale,
    CfgRow::Slider {
        ctl: Cfg::Opacity,
        name: "Opacity",
        label: Key::of("clickgui.config.opacity"),
        min: 30.0,
        max: 100.0,
        decimals: 0,
        shown: 100.0,
        whole: false,
        field: |l| &mut l.opacity,
    },
    CfgRow::Slider {
        ctl: Cfg::Radius,
        name: "Corner radius",
        label: Key::of("clickgui.config.corner_radius"),
        min: 0.0,
        max: 8.0,
        decimals: 1,
        shown: 1.0,
        whole: false,
        field: |l| &mut l.radius,
    },
    CfgRow::Slider {
        ctl: Cfg::RowHeight,
        name: "Row height",
        label: Key::of("clickgui.config.row_height"),
        min: 11.0,
        max: 18.0,
        decimals: 0,
        shown: 1.0,
        whole: true,
        field: |l| &mut l.row_h,
    },
    CfgRow::Slider {
        ctl: Cfg::ColumnWidth,
        name: "Column width",
        label: Key::of("clickgui.config.column_width"),
        min: 86.0,
        max: 150.0,
        decimals: 0,
        shown: 1.0,
        whole: true,
        field: |l| &mut l.panel_w,
    },
    CfgRow::Toggle {
        name: "Dim background",
        label: Key::of("clickgui.config.dim_background"),
        field: |l| &mut l.scrim,
    },
    CfgRow::Toggle {
        name: "Open animation",
        label: Key::of("clickgui.config.open_animation"),
        field: |l| &mut l.animate,
    },
    CfgRow::Toggle {
        name: ACCENT_STRIP,
        label: Key::of("clickgui.config.accent_strip"),
        field: |l| &mut l.strip,
    },
    CfgRow::Toggle {
        name: "Text shadow",
        label: Key::of("clickgui.config.text_shadow"),
        field: |l| &mut l.shadow,
    },
    CfgRow::Toggle {
        name: "Attack friends",
        label: Key::of("clickgui.config.attack_friends"),
        field: |l| &mut l.attack_friends,
    },
    CfgRow::Toggle {
        name: "Smooth rotations",
        label: Key::of("clickgui.config.smooth_rotations"),
        field: |l| &mut l.smooth_rotations,
    },
    CfgRow::Toggle {
        name: "Module feedback",
        label: Key::of("clickgui.config.module_feedback"),
        field: |l| &mut l.module_feedback,
    },
    #[cfg(feature = "audio")]
    CfgRow::Toggle {
        name: "UI Sounds",
        label: Key::of("clickgui.config.ui_sounds"),
        field: |l| &mut l.ui_sounds,
    },
    CfgRow::List {
        label: crate::modules::hidden::TITLE,
        list: &crate::modules::hidden::LIST,
    },
    CfgRow::Advanced,
];

#[cfg(not(feature = "module_panel"))]
const PROFILE_W: f32 = 92.0;

#[cfg(not(feature = "module_panel"))]
const PROFILE_TIP: Key = Key::of("clickgui.mode.tip");

const SCALE_MIN: f32 = 0.6;
const SCALE_MAX: f32 = 1.8;
const AUTO_SCALE_MIN: f32 = 0.6;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Look {
    accent: u8,
    surface: u8,
    custom: Custom,
    pal: Palette,
    pub(crate) scale: f32,
    opacity: f32,
    pub(crate) radius: f32,
    pub(crate) row_h: f32,
    panel_w: f32,
    animate: bool,
    strip: bool,
    pub(crate) shadow: bool,
    scrim: bool,
    attack_friends: bool,
    smooth_rotations: bool,
    module_feedback: bool,
    #[cfg(feature = "audio")]
    ui_sounds: bool,
    #[cfg(feature = "audio")]
    play_hover: bool,
}

const SCRIM: u32 = 0x73_00_00_00;

const OVERLAY_SCRIM: u32 = 0x59_00_00_00;

impl Default for Look {
    fn default() -> Self {
        let (accent, surface, opacity) = (0, 0, 0.95);
        let custom = Custom::default();
        Look {
            accent,
            surface,
            custom,
            pal: Palette::resolve(accent, surface, opacity, &custom),
            scale: 0.86,
            opacity,
            radius: 4.0,
            row_h: 13.0,
            panel_w: 106.0,
            animate: true,
            strip: false,
            shadow: false,
            scrim: true,
            attack_friends: false,
            smooth_rotations: true,
            module_feedback: false,
            #[cfg(feature = "audio")]
            ui_sounds: false,
            #[cfg(feature = "audio")]
            play_hover: false,
        }
    }
}

const PENDING: u32 = crate::text::YELLOW;
const ERROR: u32 = crate::text::RED;

static LOOK_REPLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn look_replaced() {
    saved_look().0.publish();
    LOOK_REPLACED.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn saved_look() -> (Look, bool) {
    let saved = crate::platform::storage::CLICKGUI.load();
    saved.map_or((Look::default(), false), |text| Look::from_json(&text))
}

static PENDING_LOOK: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn flush_look() {
    let pending = PENDING_LOOK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(text) = pending {
        crate::platform::storage::CLICKGUI.store(&text);
    }
}

impl Look {
    fn publish(&self) {
        crate::modules::friends::set_attack(self.attack_friends);
        crate::renderer::input::set_smooth_rotations(self.smooth_rotations);
        crate::modules::commands::set_feedback(self.module_feedback);
    }

    fn resolve(&mut self) {
        self.pal = Palette::resolve(self.accent, self.surface, self.opacity, &self.custom);
    }

    fn to_json(self, scale_set: bool) -> String {
        let mut map = serde_json::Map::new();
        map.insert("accent".into(), self.accent.into());
        map.insert("surface".into(), self.surface.into());
        let mut colors = serde_json::Map::new();
        for d in &theme::SLOTS {
            if let Some(rgb) = self.custom.get(d.slot) {
                colors.insert(d.id.into(), format!("#{rgb:06X}").into());
            }
        }
        if !colors.is_empty() {
            map.insert("colors".into(), colors.into());
        }
        if scale_set {
            map.insert("scale".into(), self.scale.into());
        }
        let mut look = self;
        for row in CFG {
            match *row {
                CfgRow::Slider { name, field, .. } => {
                    map.insert(name.into(), (*field(&mut look)).into());
                }
                CfgRow::Toggle { name, field, .. } => {
                    map.insert(name.into(), (*field(&mut look)).into());
                }
                CfgRow::Profile
                | CfgRow::Accent
                | CfgRow::Surface
                | CfgRow::Scale
                | CfgRow::List { .. }
                | CfgRow::Advanced => {}
            }
        }
        serde_json::Value::Object(map).to_string()
    }

    fn from_json(text: &str) -> (Look, bool) {
        let mut look = Look::default();
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str(text) else {
            return (look, false);
        };
        let index = |key: &str, len: usize| {
            map.get(key)
                .and_then(|v| v.as_u64())
                .filter(|&i| (i as usize) < len)
                .map(|i| i as u8)
        };
        if let Some(i) = index("accent", theme::ACCENTS.len()) {
            look.accent = i;
        }
        if let Some(i) = index("surface", theme::SURFACES.len()) {
            look.surface = i;
        }
        if let Some(serde_json::Value::Object(colors)) = map.get("colors") {
            for d in &theme::SLOTS {
                let rgb = colors.get(d.id).and_then(crate::util::datapack::hex_rgb);
                look.custom.set(d.slot, rgb);
            }
        }
        let scale = map
            .get("scale")
            .and_then(|v| v.as_f64())
            .map(|s| (s as f32).clamp(SCALE_MIN, SCALE_MAX));
        if let Some(s) = scale {
            look.scale = s;
        }
        for row in CFG {
            match *row {
                CfgRow::Slider {
                    name,
                    min,
                    max,
                    shown,
                    whole,
                    field,
                    ..
                } => {
                    if let Some(v) = map.get(name).and_then(|v| v.as_f64()) {
                        let v = (v as f32 * shown).clamp(min, max);
                        *field(&mut look) = if whole { v.round() } else { v } / shown;
                    }
                }
                CfgRow::Toggle { name, field, .. } => {
                    if let Some(on) = map.get(name).and_then(|v| v.as_bool()) {
                        *field(&mut look) = on;
                    }
                }
                CfgRow::Profile
                | CfgRow::Accent
                | CfgRow::Surface
                | CfgRow::Scale
                | CfgRow::List { .. }
                | CfgRow::Advanced => {}
            }
        }
        look.resolve();
        (look, scale.is_some())
    }

    pub(crate) fn accent(self) -> u32 {
        self.pal.accent
    }

    pub(crate) fn accent_hi(self) -> u32 {
        self.pal.accent_hi
    }

    #[allow(dead_code, reason = "the shader designer's canvas is the one caller")]
    pub(crate) fn light(self) -> bool {
        self.pal.light
    }

    pub(crate) fn text(self) -> u32 {
        self.pal.text
    }

    pub(crate) fn text_title(self) -> u32 {
        self.pal.text_title
    }

    pub(crate) fn text_dim(self) -> u32 {
        self.pal.text_dim
    }

    fn text_clash(self) -> u32 {
        self.pal.text_clash
    }

    pub(crate) fn text_on(self) -> u32 {
        self.pal.text_on
    }

    pub(crate) fn row_hover(self) -> u32 {
        self.pal.row_hover
    }

    pub(crate) fn track(self) -> u32 {
        self.pal.track
    }

    pub(crate) fn knob(self) -> u32 {
        self.pal.knob
    }

    pub(crate) fn panel(self) -> u32 {
        self.pal.panel
    }

    pub(crate) fn raised(self) -> u32 {
        self.pal.raised
    }

    pub(crate) fn solid(self) -> u32 {
        self.pal.solid
    }

    pub(crate) fn header(self) -> u32 {
        self.pal.header
    }

    pub(crate) fn nest(self) -> u32 {
        self.pal.nest
    }

    pub(crate) fn nest_hi(self) -> u32 {
        self.pal.nest_hi
    }
}

#[derive(Clone, Copy)]
struct Panel {
    x: f32,
    y: f32,
    collapsed: bool,
    scroll: f32,
}

impl Panel {
    const fn at(x: f32, y: f32) -> Panel {
        Panel {
            x,
            y,
            collapsed: false,
            scroll: 0.0,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Window {
    Column(u8),
    Search,
    Config,
    Overlay,
    #[cfg(feature = "module_panel")]
    Grid,
    #[cfg(feature = "module_panel")]
    Sheet,
}

#[derive(Clone, Copy)]
enum Drag {
    #[cfg(not(feature = "module_panel"))]
    Window {
        window: Window,
        dx: f32,
        dy: f32,
    },
    Slider {
        id: Control,
        handle: u8,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    None,
    Bar,
    On(Window),
}

#[derive(Clone, Copy)]
struct Hit {
    focus: Focus,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Editor {
    slot: u16,
    id: ModuleIx,
    title: String,
    max_len: usize,
    text: MultiLineTextBox,
    scroll: TextScroll,
}

struct TextScroll {
    top: usize,
    caret: usize,
}

impl TextScroll {
    const START: Self = Self {
        top: 0,
        caret: usize::MAX,
    };

    fn update(
        &mut self,
        text: &mut MultiLineTextBox,
        font: &crate::text::Font,
        width: f32,
        rows: usize,
        wheel: f32,
    ) -> usize {
        let caret = text.inner.cursor;
        if caret != self.caret {
            self.caret = caret;
            let row = text.caret_row(font, width);
            self.top = self.top.clamp((row + 1).saturating_sub(rows), row);
        }
        if wheel != 0.0 {
            let step = (wheel * TEXT_WHEEL_ROWS).round() as isize;
            self.top = (self.top as isize - step).max(0) as usize;
        }
        let lines = text.line_count(font, width);
        self.top = self.top.min(lines.saturating_sub(rows));
        lines
    }
}

enum Overlay {
    Picker(Picker),
    Editor(Editor),
}

struct FieldEdit {
    slot: u16,
    text: TextBox,
}

struct NumberEdit {
    ctl: Control,
    handle: u8,
    text: TextBox,
    commit: bool,
}

enum KeyOwner {
    None,
    Capture(BindTarget),
    Field(FieldEdit),
    Number(NumberEdit),
}

#[derive(Clone, Copy, PartialEq)]
enum BindTarget {
    Module(ModuleIx),
    Setting(u16),
}

impl BindTarget {
    fn set(self, b: Bound) {
        match self {
            BindTarget::Module(id) => store().set_bind(id, b),
            BindTarget::Setting(slot) => store().set_value(slot as usize, Value::Key(b)),
        }
    }
}

impl KeyOwner {
    fn capture(&self) -> Option<BindTarget> {
        match self {
            KeyOwner::Capture(id) => Some(*id),
            _ => None,
        }
    }

    fn field(&self) -> Option<&FieldEdit> {
        match self {
            KeyOwner::Field(f) => Some(f),
            _ => None,
        }
    }

    fn drop_field(&mut self) {
        if matches!(self, KeyOwner::Field(_)) {
            *self = KeyOwner::None;
        }
    }

    fn field_on(&mut self, slot: u16) -> Option<&mut FieldEdit> {
        match self {
            KeyOwner::Field(f) if f.slot == slot => Some(f),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
struct TextSpec {
    max_len: usize,
    expand: bool,
    hint: &'static str,
}

#[derive(Clone, Copy, PartialEq)]
enum Keys {
    Capture(BindTarget),
    Overlay,
    Field,
    Number,
    Search,
    #[cfg(lua_mods)]
    ModEditor,
    ProfileName,
    Nothing,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Modules,
    Config,
    #[cfg(lua_mods)]
    Mods,
    Profiles,
}

const TAB_MODULES: Key = Key::of("clickgui.tab.modules");
const TAB_CONFIG: Key = Key::of("clickgui.tab.config");
#[cfg(lua_mods)]
const TAB_MODS: Key = Key::of("clickgui.tab.mods");
const TAB_PROFILES: Key = Key::of("clickgui.tab.profiles");

const TAB_COUNT: usize = [
    (),
    (),
    #[cfg(lua_mods)]
    (),
    (),
]
.len();
const TABS: [(Tab, Key); TAB_COUNT] = [
    (Tab::Modules, TAB_MODULES),
    (Tab::Config, TAB_CONFIG),
    #[cfg(lua_mods)]
    (Tab::Mods, TAB_MODS),
    (Tab::Profiles, TAB_PROFILES),
];

const TAB_PAD: f32 = 9.0;
const STRIP_PAD: f32 = 2.0;
const TAB_RADIUS: f32 = 3.5;

#[derive(Clone, Copy)]
pub(crate) struct Pane<'a> {
    pub input: &'a GuiInput,
    pub mouse: Option<Vec2>,
}

impl Pane<'_> {
    pub fn mouse(&self) -> Option<Vec2> {
        self.mouse
    }

    pub fn hovering(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        self.mouse.is_some_and(|m| inside(m, x, y, w, h))
    }

    pub fn copy_pointer(&self, dst: &mut GuiInput, click: bool) {
        dst.mouse = self.mouse;
        dst.left_click = self.input.left_click && click;
        dst.left_down = self.input.left_down;
        dst.left_release = self.input.left_release;
        dst.shift = self.input.shift;
        dst.double_click = self.input.double_click;
        dst.triple_click = self.input.triple_click;
    }
}

struct Ui<'a> {
    pane: Pane<'a>,
    binds: &'a crate::gui::keybinds::KeyBinds,
    vw: f32,
    vh: f32,
}

impl<'a> std::ops::Deref for Ui<'a> {
    type Target = Pane<'a>;
    fn deref(&self) -> &Pane<'a> {
        &self.pane
    }
}

impl std::ops::DerefMut for Ui<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.pane
    }
}

const COLUMNS: usize = Category::ALL.len();

pub struct ClickGuiState {
    look: Look,
    tab: Tab,
    panels: [Panel; COLUMNS],
    order: Vec<u8>,
    expanded: Option<ModuleIx>,
    folded: Vec<u16>,
    advanced: bool,
    color_open: Option<Slot>,
    dropdown: Option<Control>,
    profile_seen: (Mode, u32),
    lang_seen: u32,
    drag: Option<Drag>,
    focus: Focus,
    hits: Vec<Hit>,
    band: (f32, f32),
    search: Panel,
    config: Panel,
    field: TextBox,
    mouse_input: GuiInput,
    matches: Vec<ModuleIx>,
    #[cfg(lua_mods)]
    scripts_seen: u32,
    #[cfg(lua_mods)]
    mods_h: f32,
    #[cfg(lua_mods)]
    mod_selected: Option<String>,
    #[cfg(lua_mods)]
    mod_detail_h: f32,
    #[cfg(lua_mods)]
    mod_drop: Vec<crate::modules::script::Candidate>,
    #[cfg(lua_mods)]
    mod_uninstall: Option<String>,
    #[cfg(lua_mods)]
    drop_card_h: f32,
    profiles: profiles::Profiles,
    #[cfg(lua_mods)]
    mod_editor: Option<mod_editor::ModEditor>,
    #[cfg(lua_mods)]
    mod_explore: bool,
    #[cfg(lua_mods)]
    explore_h: Vec<f32>,
    selected: usize,
    match_top: usize,
    scratch: String,
    owner: KeyOwner,
    overlay: Option<Overlay>,
    overlay_win: Panel,
    tip: Option<(Cow<'static, str>, f32, f32)>,
    tip_lines: Vec<(usize, usize)>,
    capture_rect: Option<(f32, f32, f32, f32)>,
    placed: bool,
    placed_vw: f32,
    applied: f32,
    scale_set: bool,
    saved: (Look, bool),
    opened_at: Option<f32>,
    #[cfg(not(feature = "module_panel"))]
    strips: columns::Strips,
    #[cfg(feature = "audio")]
    hover_row: Option<ModuleIx>,
    #[cfg(feature = "audio")]
    hover_last: Option<ModuleIx>,
    #[cfg(feature = "module_panel")]
    modules: panel::State,
    close: bool,
}

impl Default for ClickGuiState {
    fn default() -> Self {
        let (look, scale_set) = saved_look();
        look.publish();
        crate::modules::friends::load();
        ClickGuiState {
            look,
            saved: (look, scale_set),
            tab: Tab::Modules,
            panels: [Panel::at(0.0, 0.0); COLUMNS],
            order: (0..COLUMNS as u8).collect(),
            expanded: None,
            folded: Vec::new(),
            advanced: false,
            color_open: None,
            dropdown: None,
            profile_seen: (store().profile(), crate::modules::hidden::LIST.generation()),
            lang_seen: 0,
            drag: None,
            focus: Focus::None,
            hits: Vec::with_capacity(COLUMNS + 5),
            band: (0.0, 0.0),
            search: Panel::at(0.0, 0.0),
            config: Panel::at(0.0, 0.0),
            field: TextBox::pinned(48, ""),
            mouse_input: GuiInput::default(),
            matches: Vec::with_capacity(module_count()),
            #[cfg(lua_mods)]
            scripts_seen: crate::modules::registry::generation(),
            #[cfg(lua_mods)]
            mods_h: 0.0,
            #[cfg(lua_mods)]
            mod_selected: None,
            #[cfg(lua_mods)]
            mod_detail_h: 0.0,
            #[cfg(lua_mods)]
            mod_drop: Vec::new(),
            #[cfg(lua_mods)]
            mod_uninstall: None,
            #[cfg(lua_mods)]
            drop_card_h: 0.0,
            profiles: profiles::Profiles::default(),
            #[cfg(lua_mods)]
            mod_editor: None,
            #[cfg(lua_mods)]
            mod_explore: false,
            #[cfg(lua_mods)]
            explore_h: Vec::new(),
            selected: 0,
            match_top: 0,
            scratch: String::with_capacity(16),
            owner: KeyOwner::None,
            overlay: None,
            overlay_win: Panel::at(0.0, 0.0),
            tip: None,
            tip_lines: Vec::with_capacity(4),
            capture_rect: None,
            placed: false,
            placed_vw: 0.0,
            applied: look.scale,
            scale_set,
            opened_at: None,
            #[cfg(not(feature = "module_panel"))]
            strips: columns::Strips::default(),
            #[cfg(feature = "audio")]
            hover_row: None,
            #[cfg(feature = "audio")]
            hover_last: None,
            #[cfg(feature = "module_panel")]
            modules: panel::State::default(),
            close: false,
        }
    }
}

pub fn draw(
    p: &mut Painter,
    st: &mut ClickGuiState,
    binds: &crate::gui::keybinds::KeyBinds,
    ctx: &ScreenCtx,
) {
    if LOOK_REPLACED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        st.reload_look();
    }
    if !st.dragging_scale() {
        st.applied = st.look.scale.clamp(SCALE_MIN, SCALE_MAX);
    }
    let s = st.applied;
    let mut ui = Ui {
        pane: Pane {
            input: ctx.input,
            mouse: ctx.mouse().map(|m| m / s),
        },
        binds,
        vw: ctx.vw / s,
        vh: ctx.vh / s,
    };

    #[cfg(lua_mods)]
    st.sync_scripts();
    st.place(&mut ui);
    let s = st.applied;
    st.tab_key(&ui);
    st.profile_key(&ui);
    st.keyboard(&ui);
    st.pointer(&ui);

    if st.look.scrim {
        p.fill(0.0, 0.0, ctx.vw, ctx.vh, SCRIM);
    }

    let pop = st.pop(ctx.input.time);
    let total = s * pop;
    let (cx, cy) = (ctx.vw * 0.5, ctx.vh * 0.5);
    p.scaled(total, cx * (1.0 - pop), cy * (1.0 - pop), |p| {
        st.contents(p, &ui)
    });
    #[cfg(feature = "audio")]
    st.hover_sound();
}

pub(crate) fn text_y(top: f32, h: f32) -> f32 {
    (top + (h - TEXT_H) * 0.5).floor()
}

#[cfg(not(feature = "module_panel"))]
fn profile_x(vw: f32) -> f32 {
    (vw - GAP - PROFILE_W).floor()
}

const EPS: f32 = 1e-3;

fn inside(at: Vec2, x: f32, y: f32, w: f32, h: f32) -> bool {
    at.x >= x && at.x < x + w && at.y >= y && at.y < y + h
}

fn differs(a: f32, b: f32) -> bool {
    (a - b).abs() >= EPS
}

fn editor_title(id: ModuleIx, slot: u16) -> String {
    let mut title = String::with_capacity(32);
    title.push_str(module(id).label());
    if let Some(d) = crate::modules::registry::setting(slot as usize) {
        title.push_str(" / ");
        title.push_str(d.label());
    }
    title
}

fn changed(slot: usize, kind: Kind) -> bool {
    match (kind, store().value(slot), Value::default_of(kind)) {
        (Kind::Text { default, .. }, _, _) => !store().with_text(slot, |t| t == default),
        (_, Some(Value::Num(a)), Some(Value::Num(b))) => differs(a, b),
        (_, Some(Value::Range(a0, a1)), Some(Value::Range(b0, b1))) => {
            differs(a0, b0) || differs(a1, b1)
        }
        (_, Some(a), Some(b)) => a != b,
        _ => false,
    }
}

impl ClickGuiState {
    fn reload_look(&mut self) {
        let (mut look, scale_set) = saved_look();
        if !scale_set {
            look.scale = self.look.scale;
        }
        self.look = look;
        self.scale_set = scale_set;
        self.saved = (look, scale_set);
        self.owner = KeyOwner::None;
        self.overlay = None;
        self.dropdown = None;
        self.color_open = None;
    }

    pub fn typing(&self) -> bool {
        match self.keys() {
            Keys::ProfileName => true,
            #[cfg(lua_mods)]
            Keys::ModEditor => true,
            _ => false,
        }
    }

    fn contents(&mut self, p: &mut Painter, ui: &Ui) {
        self.tip = None;
        self.hits.clear();
        let profile = (store().profile(), crate::modules::hidden::LIST.generation());
        if self.profile_seen != profile {
            self.profile_seen = profile;
            self.refresh_matches();
        }
        let lang = crate::lang::epoch();
        if self.lang_seen != lang {
            self.lang_seen = lang;
            self.refresh_matches();
            match &mut self.overlay {
                Some(Overlay::Editor(e)) => e.title = editor_title(e.id, e.slot),
                Some(Overlay::Picker(k)) => k.built = None,
                _ => {}
            }
            #[cfg(lua_mods)]
            self.relabel_mod_editor();
            self.profiles.refresh();
        }
        self.top_bar(p, ui);
        match self.tab {
            Tab::Modules => {
                #[cfg(not(feature = "module_panel"))]
                self.columns(p, ui);
                #[cfg(feature = "module_panel")]
                self.module_panel(p, ui);
                self.overlay_window(p, ui);
            }
            Tab::Config => {
                self.config_window(p, ui);
                self.overlay_window(p, ui);
            }
            #[cfg(lua_mods)]
            Tab::Mods => self.mods_window(p, ui),
            Tab::Profiles => self.profiles_window(p, ui),
        }
        #[cfg(not(feature = "module_panel"))]
        self.profile_control(p, ui);
        #[cfg(feature = "module_panel")]
        {
            let (x, y, w, h) = panel::tab_bar_rect(ui);
            self.record(Focus::Bar, x, y, w, h);
        }
        self.tooltip(p, ui);
    }

    fn tooltip(&mut self, p: &mut Painter, ui: &Ui) {
        let Some((text, mx, my)) = self.tip.take() else {
            return;
        };
        let look = self.look;
        let inner = TIP_W - 2.0 * TIP_PAD;
        self.wrap(p, &text, inner);
        let lines = self.tip_lines.len() as f32;
        let w = TIP_W;
        let h = 2.0 * TIP_PAD + lines * TIP_LINE;

        let x = (mx + 9.0).min(ui.vw - w - 2.0).max(2.0).floor();
        let y = if TOUCH && my - 14.0 - h >= 2.0 {
            my - 14.0 - h
        } else if my + 6.0 + h > ui.vh {
            (my - 6.0 - h).max(2.0)
        } else {
            my + 6.0
        }
        .floor();

        p.rounded_rect(x, y, w, h, look.radius, look.solid());
        p.fill(
            x,
            y + look.radius,
            1.5,
            h - 2.0 * look.radius,
            look.accent(),
        );
        for (i, &(a, b)) in self.tip_lines.iter().enumerate() {
            p.text_plain(
                &text[a..b],
                x + TIP_PAD,
                y + TIP_PAD + i as f32 * TIP_LINE,
                look.text(),
                look.shadow,
            );
        }
    }

    fn wrap(&mut self, p: &Painter, text: &str, w: f32) {
        self.tip_lines.clear();
        let font = &p.atlas.font;
        let space = font.advance(' ', false);
        let (mut start, mut end, mut width) = (0usize, 0usize, 0.0f32);
        for (at, word) in text.split_whitespace().map(|s| {
            let at = s.as_ptr() as usize - text.as_ptr() as usize;
            (at, s)
        }) {
            let ww = font.width_str(word);
            if ww > w {
                if end > start {
                    self.tip_lines.push((start, end));
                }
                (start, width) = (at, 0.0);
                for (i, c) in word.char_indices() {
                    let cw = font.advance(c, false);
                    if width + cw > w && at + i > start {
                        self.tip_lines.push((start, at + i));
                        (start, width) = (at + i, 0.0);
                    }
                    width += cw;
                }
                end = at + word.len();
                continue;
            }
            let gap = if end == start { 0.0 } else { space };
            if end > start && width + gap + ww > w {
                self.tip_lines.push((start, end));
                (start, width) = (at, ww);
            } else {
                width += gap + ww;
            }
            end = at + word.len();
        }
        if end > start {
            self.tip_lines.push((start, end));
        }
    }

    pub fn escape(&mut self) -> bool {
        #[cfg(lua_mods)]
        self.sync_scripts();
        #[cfg(lua_mods)]
        if self.mod_typing() {
            self.cancel_mod_editor();
            return true;
        }
        if self.tab == Tab::Profiles && self.profiles.cancel() {
            return true;
        }
        #[cfg(lua_mods)]
        if self.tab == Tab::Mods && self.mod_explore {
            self.close_explore();
            return true;
        }
        #[cfg(lua_mods)]
        if !self.mod_drop.is_empty() {
            self.answer_mod_drop(false);
            return true;
        }
        #[cfg(lua_mods)]
        if self.mod_uninstall.take().is_some() {
            return true;
        }
        match self.keys() {
            Keys::Capture(target) => {
                target.set(Bound::Unbound);
                self.owner = KeyOwner::None;
            }
            Keys::Overlay => self.overlay = None,
            Keys::Field | Keys::Number => self.owner = KeyOwner::None,
            #[cfg(feature = "module_panel")]
            Keys::Search if self.expanded.is_some() => self.close_sheet(),
            Keys::Search | Keys::Nothing => return false,
            #[cfg(lua_mods)]
            Keys::ModEditor => {}
            Keys::ProfileName => {}
        }
        true
    }

    fn keys(&self) -> Keys {
        #[cfg(lua_mods)]
        if self.mod_typing() {
            return Keys::ModEditor;
        }
        if self.tab == Tab::Profiles && self.profiles.typing() {
            return Keys::ProfileName;
        }
        if let Some(target) = self.owner.capture()
            && self.capture_alive(target)
        {
            Keys::Capture(target)
        } else if self.overlay.is_some() {
            Keys::Overlay
        } else if self.owner.field().is_some_and(|f| self.field_alive(f.slot)) {
            Keys::Field
        } else if let KeyOwner::Number(n) = &self.owner
            && self.number_alive(n.ctl)
        {
            Keys::Number
        } else if self.tab == Tab::Modules {
            Keys::Search
        } else {
            Keys::Nothing
        }
    }

    fn block_open(&self, id: ModuleIx) -> bool {
        self.tab == Tab::Modules
            && self.expanded == Some(id)
            && listed(id)
            && !self.panels[module(id).category as usize].collapsed
    }

    fn field_alive(&self, slot: u16) -> bool {
        self.expanded
            .is_some_and(|id| module(id).slots().contains(&(slot as usize)) && self.block_open(id))
    }

    fn capture_alive(&self, target: BindTarget) -> bool {
        match target {
            BindTarget::Module(id) => self.block_open(id),
            BindTarget::Setting(slot) => self.field_alive(slot),
        }
    }

    fn number_alive(&self, ctl: Control) -> bool {
        match ctl {
            Control::Setting(slot) => self.field_alive(slot),
            Control::Config(_) => self.tab == Tab::Config,
            Control::Color(slot, _) => self.tab == Tab::Config && self.color_open == Some(slot),
            _ => false,
        }
    }

    pub fn opened(&mut self) {
        self.opened_at = None;
        #[cfg(not(feature = "module_panel"))]
        self.strips.forget(0);
        self.close = false;
        self.field.clear();
        self.field.focused = true;
        crate::platform::keyboard::dismiss();
        self.matches.clear();
        self.selected = 0;
        self.match_top = 0;
        #[cfg(feature = "module_panel")]
        self.modules.opened();
        self.profiles.cancel();
        self.profiles.refresh();
    }

    pub fn take_close(&mut self) -> bool {
        std::mem::take(&mut self.close)
    }

    fn pop(&mut self, now: f32) -> f32 {
        let at = *self.opened_at.get_or_insert(now);
        if !self.look.animate {
            return 1.0;
        }
        let t = ((now - at) / POP_SECS).clamp(0.0, 1.0);
        POP_FROM + (1.0 - POP_FROM) * (1.0 - (1.0 - t).powi(3))
    }

    fn place(&mut self, ui: &mut Ui) {
        let top = GAP + TOP_H + GAP;
        if !self.placed {
            self.placed = true;
            let n = self.panels.len() as f32 + 1.0;
            #[cfg(not(feature = "module_panel"))]
            let need = n * (self.look.panel_w + GAP) + GAP;
            #[cfg(feature = "module_panel")]
            let need = panel::MIN_W + 2.0 * GAP;
            if !self.scale_set && need > ui.vw {
                let was = self.look.scale;
                self.look.scale = (was * ui.vw / need).clamp(AUTO_SCALE_MIN, was);
                let ratio = was / self.look.scale;
                ui.vw *= ratio;
                ui.vh *= ratio;
                ui.mouse = ui.mouse.map(|m| m * ratio);
                self.applied = self.look.scale;
            }
            let step = (self.look.panel_w + GAP).min(((ui.vw - 2.0 * GAP) / n).max(24.0));
            for (i, panel) in self.panels.iter_mut().enumerate() {
                panel.x = (GAP + i as f32 * step).floor();
                panel.y = top;
            }
            self.search.x = (GAP + self.panels.len() as f32 * step).floor();
            self.search.y = top;
            self.config.x = ((ui.vw - CONFIG_W) * 0.5).floor();
            self.config.y = top;
            self.placed_vw = ui.vw;
        }

        let shift = ((ui.vw - self.placed_vw) * 0.5).trunc();
        if shift != 0.0 {
            self.placed_vw += shift * 2.0;
            self.config.x += shift;
            self.overlay_win.x += shift;
        }

        let (w, right) = (self.look.panel_w, (ui.vw - 24.0).floor());
        let overlay_w = self.overlay_w();
        let bottom = (ui.vh - HEADER_H).max(0.0).floor();
        for (panel, pw) in self.panels.iter_mut().map(|p| (p, w)).chain([
            (&mut self.search, w),
            (&mut self.config, CONFIG_W),
            (&mut self.overlay_win, overlay_w),
        ]) {
            panel.x = panel.x.clamp((GAP - pw + 24.0).min(right), right);
            panel.y = panel.y.clamp(0.0, bottom);
        }
    }

    fn pointer(&mut self, ui: &Ui) {
        if !ui.input.left_down {
            self.drag = None;
        }
        match self.drag {
            #[cfg(not(feature = "module_panel"))]
            Some(Drag::Window { window, dx, dy }) => {
                if let Some(m) = ui.mouse() {
                    let p = self.window_mut(window);
                    p.x = (m.x - dx).round();
                    p.y = (m.y - dy).round();
                }
                self.focus = Focus::On(window);
                return;
            }
            Some(Drag::Slider { .. }) => return,
            None => {}
        }

        let found = self
            .hits
            .iter()
            .rev()
            .find(|h| self.live(h.focus) && ui.hovering(h.x, h.y, h.w, h.h))
            .map(|h| h.focus);
        self.focus = found.unwrap_or(Focus::None);
        #[cfg(feature = "module_panel")]
        self.track_touch(ui);
        let press = ui.input.left_click || ui.input.right_click;
        #[cfg(feature = "audio")]
        if press && self.look.ui_sounds && self.focus != Focus::None {
            crate::gui::widgets::play_click();
        }
        if press
            && let Focus::On(Window::Column(pi)) = self.focus
            && let Some(i) = self.order.iter().position(|&o| o == pi)
        {
            let v = self.order.remove(i);
            self.order.push(v);
        }
        if press
            && matches!(self.overlay, Some(Overlay::Editor(_)))
            && self.focus != Focus::On(Window::Overlay)
        {
            self.overlay = None;
        }
    }

    #[cfg(feature = "audio")]
    fn play_hover(&self) {
        if self.look.play_hover {
            crate::audio::play("ui.button.click", crate::audio::SoundCategory::Ui, 0.1, 1.6);
        }
    }

    #[cfg(feature = "audio")]
    fn hover_sound(&mut self) {
        let now = self.hover_row.take();
        if now.is_some() && now != self.hover_last {
            self.play_hover();
        }
        self.hover_last = now;
    }

    fn live(&self, focus: Focus) -> bool {
        match focus {
            Focus::None => false,
            Focus::Bar => true,
            Focus::On(Window::Column(_) | Window::Search) => self.tab == Tab::Modules,
            #[cfg(feature = "module_panel")]
            Focus::On(Window::Grid | Window::Sheet) => self.tab == Tab::Modules,
            Focus::On(Window::Config) => self.config_tab(),
            Focus::On(Window::Overlay) => {
                self.overlay.is_some() && matches!(self.tab, Tab::Modules | Tab::Config)
            }
        }
    }

    fn config_tab(&self) -> bool {
        #[cfg(lua_mods)]
        if self.tab == Tab::Mods {
            return true;
        }
        matches!(self.tab, Tab::Config | Tab::Profiles)
    }

    fn record(&mut self, focus: Focus, x: f32, y: f32, w: f32, h: f32) {
        self.hits.push(Hit { focus, x, y, w, h });
    }

    fn window_mut(&mut self, window: Window) -> &mut Panel {
        match window {
            Window::Column(i) => &mut self.panels[i as usize],
            Window::Search => &mut self.search,
            Window::Config => &mut self.config,
            Window::Overlay => &mut self.overlay_win,
            #[cfg(feature = "module_panel")]
            Window::Grid | Window::Sheet => self.modules.view(window),
        }
    }

    fn keyboard(&mut self, ui: &Ui) {
        let stale = match &self.owner {
            KeyOwner::None => false,
            KeyOwner::Capture(target) => !self.capture_alive(*target),
            KeyOwner::Field(f) => !self.field_alive(f.slot),
            KeyOwner::Number(n) => !self.number_alive(n.ctl),
        };
        if stale {
            self.owner = KeyOwner::None;
        }
        let tapped = crate::platform::keyboard::take_zone_tap();
        self.field.browser_keyboard =
            tapped || (self.field.browser_keyboard && crate::platform::keyboard::has_focus());
        let owns_keyboard = matches!(
            self.keys(),
            Keys::Number | Keys::Overlay | Keys::ProfileName
        ) || (self.field.browser_keyboard
            && matches!(self.keys(), Keys::Search))
            || (cfg!(target_os = "android") && matches!(self.keys(), Keys::Search | Keys::Field));
        if !owns_keyboard && crate::platform::keyboard::has_focus() {
            crate::platform::keyboard::hide();
        }
        match self.keys() {
            Keys::Capture(target) => {
                if let Some(key) = ui.input.pressed_key {
                    if key != bevy::prelude::KeyCode::Escape {
                        target.set(Bound::Key(key));
                        self.owner = KeyOwner::None;
                    }
                } else if let Some(button) = ui.input.pressed_mouse {
                    let on_button = button == bevy::prelude::MouseButton::Left
                        && self
                            .capture_rect
                            .is_some_and(|(x, y, w, h)| ui.hovering(x, y, w, h));
                    if !on_button {
                        target.set(Bound::Mouse(button));
                        self.owner = KeyOwner::None;
                    }
                }
            }
            Keys::Overlay | Keys::Nothing => {}
            #[cfg(lua_mods)]
            Keys::ModEditor => {}
            Keys::ProfileName => self.profiles.keyboard(ui),
            Keys::Field => {
                let KeyOwner::Field(f) = &mut self.owner else {
                    return;
                };
                f.text.focused = true;
                if f.text.handle_input(ui.input) {
                    let slot = f.slot as usize;
                    store().set_text_at(slot, better_chat::to_store(slot, &f.text.text));
                }
            }
            Keys::Number => {
                let KeyOwner::Number(n) = &mut self.owner else {
                    return;
                };
                n.text.focused = true;
                if n.text.handle_input(ui.input) && n.text.text.chars().any(|c| !is_number_char(c))
                {
                    let kept: String = n.text.text.chars().filter(|&c| is_number_char(c)).collect();
                    n.text.set_text(&kept);
                }
                n.commit |= ui.input.enter;
            }
            Keys::Search => self.search_keys(ui),
        }
    }

    fn arm_search(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32) {
        if matches!(self.keys(), Keys::Search) {
            crate::platform::keyboard::arm_zone(x / ui.vw, y / ui.vh, w / ui.vw, h / ui.vh);
        }
    }

    fn search_keys(&mut self, ui: &Ui) {
        self.field.focused = true;
        if self.field.handle_input(ui.input) {
            self.refresh_matches();
            #[cfg(feature = "module_panel")]
            self.close_sheet();
        }
        if self.matches.is_empty() {
            return;
        }
        if ui.input.down_arrow {
            self.selected = (self.selected + 1) % self.matches.len();
        }
        if ui.input.up_arrow {
            self.selected = (self.selected + self.matches.len() - 1) % self.matches.len();
        }
        #[cfg(feature = "audio")]
        if ui.input.down_arrow || ui.input.up_arrow {
            self.play_hover();
        }
        self.match_top = self
            .match_top
            .min(self.selected)
            .max((self.selected + 1).saturating_sub(SEARCH_ROWS))
            .min(self.matches.len().saturating_sub(SEARCH_ROWS));
        if ui.input.enter
            && let Some(&id) = self.matches.get(self.selected)
        {
            if ui.input.shift {
                self.toggle_settings(id);
            } else {
                store().toggle(id);
            }
        }
    }

    fn refresh_matches(&mut self) {
        self.matches.clear();
        self.selected = 0;
        self.match_top = 0;
        if self.field.text.is_empty() {
            return;
        }
        let q = &self.field.text;
        for m in Category::ALL.iter().flat_map(|c| c.modules()) {
            if listed(m.id)
                && (contains_ci(m.label(), q)
                    || contains_ci(m.name, q)
                    || m.aliases().iter().any(|a| contains_ci(a, q)))
            {
                self.matches.push(m.id);
            }
        }
    }

    fn hit(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32) -> bool {
        ui.mouse().is_some_and(|m| self.band_has(m, x, y, w, h))
    }

    fn band_has(&self, at: Vec2, x: f32, y: f32, w: f32, h: f32) -> bool {
        let (top, bottom) = self.band;
        let (y0, y1) = (y.max(top), (y + h).min(bottom));
        inside(at, x, y0, w, y1 - y0)
    }

    #[cfg(not(feature = "module_panel"))]
    fn press(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32, active: bool) -> bool {
        active && ui.input.left_click && self.hit(ui, x, y, w, h)
    }

    #[cfg(not(feature = "module_panel"))]
    fn lit(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32, active: bool) -> bool {
        active && self.hit(ui, x, y, w, h)
    }

    #[cfg(not(feature = "module_panel"))]
    fn hint(&self, ui: &Ui, x: f32, y: f32, w: f32, h: f32, active: bool) -> bool {
        active && self.hit(ui, x, y, w, h)
    }

    #[cfg(not(feature = "module_panel"))]
    fn fit(&self, content_h: f32, y: f32, vh: f32) -> f32 {
        content_h.min((vh - y - HEADER_H - GAP).max(3.0 * self.look.row_h))
    }

    fn overlay_w(&self) -> f32 {
        match &self.overlay {
            Some(Overlay::Picker(k)) => k.list.width,
            Some(Overlay::Editor(_)) => EDITOR_W,
            None => crate::modules::list::widest(),
        }
    }

    fn open_editor(
        &mut self,
        slot: u16,
        id: ModuleIx,
        max_len: usize,
        font: &crate::text::Font,
        ui: &Ui,
    ) {
        let limit = if max_len > EDITOR_SCROLL_LEN {
            0
        } else {
            EDITOR_MAX_LINES
        };
        let mut text = MultiLineTextBox::new(max_len, limit);
        text.set_text(&store().text_at(slot as usize));
        text.inner.focused = true;
        text.inner.browser_keyboard = true;
        let lines = text.line_count(font, EDITOR_W - 2.0 * EDITOR_PAD);
        self.overlay = Some(Overlay::Editor(Editor {
            slot,
            id,
            title: editor_title(id, slot),
            max_len,
            text,
            scroll: TextScroll::START,
        }));
        self.owner.drop_field();
        #[cfg(feature = "module_panel")]
        self.modules.sheet_opened();
        let top = GAP + TOP_H + GAP;
        let h = HEADER_H + editor_view_of(lines);
        self.overlay_win = Panel::at(
            ((ui.vw - EDITOR_W) * 0.5).floor(),
            (top + ((ui.vh - GAP - top - h) / 3.0).max(0.0)).floor(),
        );
    }

    fn open_picker(&mut self, list: &'static BitList, ui: &Ui) {
        self.overlay = Some(Overlay::Picker(Picker::new(list)));
        #[cfg(feature = "module_panel")]
        self.modules.sheet_opened();
        self.overlay_win = Panel::at(((ui.vw - list.width) * 0.5).floor(), GAP + TOP_H + GAP);
    }

    fn settings_height(&self, id: ModuleIx) -> f32 {
        let m = module(id);
        let mut h = 6.0 + (if SHOW_BIND { BIND_H } else { 0.0 });
        let mut folded = false;
        for (slot, d) in m.slots().zip(m.settings()) {
            if section_title(m, slot).is_some() {
                h += SECTION_H;
                folded = self.folded.contains(&(slot as u16));
            }
            if !folded && store().visible(m, slot) {
                h += self.setting_height(slot, d);
            }
        }
        h
    }

    fn release_slots(&mut self, drop: impl Fn(u16) -> bool) {
        let stale = match &self.owner {
            KeyOwner::None | KeyOwner::Capture(BindTarget::Module(_)) => false,
            KeyOwner::Capture(BindTarget::Setting(s)) => drop(*s),
            KeyOwner::Field(f) => drop(f.slot),
            KeyOwner::Number(n) => matches!(n.ctl, Control::Setting(s) if drop(s)),
        };
        if stale {
            self.owner = KeyOwner::None;
        }
        if matches!(&self.overlay, Some(Overlay::Editor(e)) if drop(e.slot)) {
            self.overlay = None;
        }
        if matches!(self.dropdown, Some(Control::Setting(s)) if drop(s)) {
            self.dropdown = None;
        }
        if matches!(self.drag, Some(Drag::Slider { id: Control::Setting(s), .. }) if drop(s)) {
            self.drag = None;
        }
    }

    fn hide_row(&mut self, slot: usize, d: &SettingDef) {
        let slot = slot as u16;
        self.release_slots(|s| s == slot);
        let picking = matches!(
            (d.kind, &self.overlay),
            (Kind::List { list }, Some(Overlay::Picker(p))) if std::ptr::eq(list, p.list)
        );
        if picking {
            self.overlay = None;
        }
    }

    fn setting_height(&self, slot: usize, d: &SettingDef) -> f32 {
        match d.kind {
            Kind::Toggle { .. } => TOGGLE_H,
            Kind::Slider { .. } | Kind::Range { .. } => SLIDER_H,
            Kind::Enum { options, .. } => {
                if self.dropdown == Some(Control::Setting(slot as u16)) {
                    ENUM_H + options_h(options.len())
                } else {
                    ENUM_H
                }
            }
            Kind::List { .. } => LIST_H,
            Kind::Text { .. } => TEXTBOX_ROW_H,
            Kind::Key { .. } | Kind::Button { .. } => BIND_H,
        }
    }

    fn top_bar(&mut self, p: &mut Painter, ui: &Ui) {
        let active = self.focus == Focus::Bar && self.drag.is_none();
        #[cfg(not(feature = "module_panel"))]
        let y = GAP;
        self.band = (0.0, ui.vh);

        #[cfg(not(feature = "module_panel"))]
        {
            let look = self.look;
            let hovered = active && ui.hovering(GAP, y, BUTTON_W, BUTTON_H);
            let label = crate::lang::tr!("clickgui.reset_layout");
            kit::paint_button(
                p,
                look,
                GAP,
                y,
                BUTTON_W,
                BUTTON_H,
                label,
                kit::Tone::Action,
                hovered,
            );
            if hovered && ui.input.left_click {
                self.reset_layout();
            }
        }

        #[cfg(feature = "module_panel")]
        self.tab_bar(p, ui, active);
        #[cfg(not(feature = "module_panel"))]
        self.tab_strip(p, ui, y, active);
    }

    #[cfg(not(feature = "module_panel"))]
    fn tab_strip(&mut self, p: &mut Painter, ui: &Ui, y: f32, active: bool) {
        let look = self.look;
        let widths =
            TABS.map(|(_, name)| (p.atlas.font.width_str(name.get()) + 2.0 * TAB_PAD).floor());
        let strip_w = widths.iter().sum::<f32>() + 2.0 * STRIP_PAD;
        let sx = ((ui.vw - strip_w) * 0.5).floor();
        p.rounded_rect(sx, y, strip_w, BUTTON_H, TAB_RADIUS, look.header());

        let mut tx = sx + STRIP_PAD;
        for (i, (tab, name)) in TABS.into_iter().enumerate() {
            let tw = widths[i];
            let on = self.tab == tab;
            let over = active && ui.hovering(tx, y + 1.0, tw, BUTTON_H - 2.0);
            if on || over {
                p.rounded_rect(
                    tx,
                    y + 1.0,
                    tw,
                    BUTTON_H - 2.0,
                    TAB_RADIUS - 1.0,
                    if on { look.accent() } else { look.row_hover() },
                );
            }
            p.text_plain(
                name.get(),
                (tx + TAB_PAD).floor(),
                text_y(y, BUTTON_H),
                if on { look.text_on() } else { look.text() },
                look.shadow,
            );
            if over && ui.input.left_click {
                self.set_tab(tab);
            }
            tx += tw;
        }
    }

    #[cfg(not(feature = "module_panel"))]
    fn profile_control(&mut self, p: &mut Painter, ui: &Ui) {
        let active = self.focus == Focus::Bar && self.drag.is_none();
        let x = profile_x(ui.vw);
        self.band = (0.0, ui.vh);
        if !active && ui.input.left_click {
            self.dropdown = self.dropdown.filter(|d| *d != Control::BarProfile);
        }
        let hovered = self.hint(ui, x, GAP, PROFILE_W, CHOICE_H, active);
        let now = store().profile();
        let picked = self.choice(
            p,
            ui,
            x,
            GAP,
            PROFILE_W,
            crate::lang::tr!("clickgui.mode"),
            now as u8,
            &Mode::NAMES,
            &Mode::KEYS,
            Control::BarProfile,
            active,
        );
        if picked != now as u8 {
            store().set_profile(Mode::ALL[picked as usize]);
        }
        if hovered
            && self.dropdown != Some(Control::BarProfile)
            && let Some(cursor) = ui.mouse()
        {
            self.tip = Some((PROFILE_TIP.get().into(), cursor.x, cursor.y));
        }
        self.record(Focus::Bar, 0.0, 0.0, ui.vw, GAP + TOP_H);
        if self.dropdown == Some(Control::BarProfile) {
            let h = CHOICE_H + options_h(Mode::ALL.len());
            self.record(Focus::Bar, x, GAP, PROFILE_W, h);
        }
    }

    fn profile_key(&self, ui: &Ui) {
        if matches!(self.keys(), Keys::Capture(_)) {
            return;
        }
        #[cfg(lua_mods)]
        if self.keys() == Keys::ModEditor {
            return;
        }
        let step = ui.input.profile_up as i8 - ui.input.profile_down as i8;
        if step != 0 {
            store().set_profile(store().profile().step(step));
        }
    }

    fn tab_key(&mut self, ui: &Ui) {
        if !ui.input.tab || matches!(self.keys(), Keys::Capture(_)) {
            return;
        }
        #[cfg(lua_mods)]
        if self.keys() == Keys::ModEditor {
            return;
        }
        let here = TABS.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
        let step = if ui.input.shift { TABS.len() - 1 } else { 1 };
        self.set_tab(TABS[(here + step) % TABS.len()].0);
    }

    fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.dropdown = None;
        self.profiles.cancel();
        if tab == Tab::Profiles {
            self.profiles.refresh();
        }
    }

    #[cfg(not(feature = "module_panel"))]
    fn reset_layout(&mut self) {
        for panel in self
            .panels
            .iter_mut()
            .chain([&mut self.search, &mut self.config])
        {
            panel.collapsed = false;
            panel.scroll = 0.0;
        }
        self.order.clear();
        self.order.extend(0..COLUMNS as u8);
        if matches!(self.overlay, Some(Overlay::Editor(_))) {
            self.overlay = None;
        }
        self.expanded = None;
        self.folded.clear();
        self.advanced = false;
        self.color_open = None;
        self.dropdown = None;
        self.drag = None;
        self.placed = false;
    }

    #[cfg(not(feature = "module_panel"))]
    #[allow(
        clippy::too_many_arguments,
        reason = "one window chrome, flat arguments"
    )]
    fn title_bar(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        window: Window,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        collapsed: bool,
        active: bool,
    ) {
        let look = self.look;
        let corners = if collapsed {
            painter::CORNERS_ALL
        } else {
            painter::CORNERS_TOP
        };
        p.rounded_rect_corners(x, y, w, HEADER_H, look.radius, corners, look.header());
        p.text_plain(
            name,
            x + 8.0,
            text_y(y, HEADER_H),
            look.text_title(),
            look.shadow,
        );
        if active && ui.hovering(x, y, w, HEADER_H) {
            if ui.input.right_click {
                self.window_mut(window).collapsed = !collapsed;
            } else if ui.input.left_click
                && let Some(m) = ui.mouse()
            {
                self.drag = Some(Drag::Window {
                    window,
                    dx: m.x - x,
                    dy: m.y - y,
                });
            }
        }
    }

    fn scroll(
        &mut self,
        window: Window,
        ui: &Ui,
        active: bool,
        content_h: f32,
        view_h: f32,
    ) -> f32 {
        let limit = (content_h - view_h).max(0.0).floor();
        let step = 3.0 * self.look.row_h;
        let panel = self.window_mut(window);
        if active && ui.input.scroll != 0.0 && limit > 0.0 {
            panel.scroll -= ui.input.scroll * step;
        }
        panel.scroll = panel.scroll.clamp(0.0, limit);
        panel.scroll
    }

    fn outlined(&self) -> Option<ModuleIx> {
        self.matches.get(self.selected).copied()
    }

    pub(crate) fn look(&self) -> Look {
        self.look
    }

    fn dragging_scale(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag::Slider {
                id: Control::Config(Cfg::Scale),
                ..
            })
        )
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn settings(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        id: ModuleIx,
        active: bool,
    ) -> f32 {
        let look = self.look;
        let h = self.settings_height(id);
        p.fill(x, y, w, h, look.nest());
        p.fill(x, y, 1.5, h, look.accent());

        let ix = x + INDENT;
        let rx = x + w - RESET_EDGE - RESET_W;
        let iw = rx - ix - 2.0;
        let mut sy = y + 3.0;
        if SHOW_BIND {
            self.bind_row(p, ui, ix, sy, rx - ix - 2.0, id, active);
            sy += BIND_H;
        }
        let m = module(id);
        let mut folded = false;
        for (slot, d) in m.slots().zip(m.settings()) {
            if let Some(title) = section_title(m, slot) {
                folded = self.section_row(
                    p,
                    ui,
                    ix,
                    sy,
                    x + w - RESET_EDGE - ix,
                    slot as u16,
                    title.get(),
                    active,
                );
                sy += SECTION_H;
            }
            if folded || !store().visible(m, slot) {
                self.hide_row(slot, d);
                continue;
            }
            let ctl = Control::Setting(slot as u16);
            let row_h = self.setting_height(slot, d);
            let about = d.about();
            if !about.is_empty() && self.hint(ui, x, sy, w, row_h, active) {
                if let Some(cursor) = ui.mouse() {
                    self.tip = Some((about.into(), cursor.x, cursor.y));
                }
            }
            let name = d.label();
            let label_y = match d.kind {
                Kind::Toggle { .. } => text_y(sy, TOGGLE_H),
                Kind::Enum { .. } => text_y(sy, ENUM_H - 3.0),
                Kind::Key { .. } | Kind::Button { .. } => text_y(sy, BIND_H),
                _ => sy + 1.0,
            };
            if self.revert(p, ui, rx, label_y, changed(slot, d.kind), active) {
                if matches!(&self.owner, KeyOwner::Number(n) if n.ctl == ctl)
                    || self.owner.capture() == Some(BindTarget::Setting(slot as u16))
                {
                    self.owner = KeyOwner::None;
                }
                match d.kind {
                    Kind::Text { default, .. } => self.set_text(slot as u16, default),
                    kind => {
                        if let Some(v) = Value::default_of(kind) {
                            store().set_value(slot, v);
                        }
                    }
                }
                if self.dropdown == Some(ctl) {
                    self.dropdown = None;
                }
            }
            match (d.kind, store().value(slot)) {
                (Kind::Toggle { .. }, Some(Value::Bool(on))) => {
                    let v = self.toggle(p, ui, ix, sy, iw, name, on, active);
                    if v != on {
                        store().set_value(slot, Value::Bool(v));
                    }
                }
                (
                    Kind::Slider {
                        min, max, decimals, ..
                    },
                    Some(Value::Num(v)),
                ) => {
                    let was = v;
                    let v = self.slider(
                        p,
                        ui,
                        ix,
                        sy,
                        iw,
                        name,
                        v,
                        min,
                        max,
                        crate::modules::registry::typed_max(slot, max),
                        decimals,
                        crate::modules::registry::slider_log(slot),
                        ctl,
                        active,
                    );
                    if v != was {
                        store().set_value(slot, Value::Num(v));
                    }
                }
                (
                    Kind::Range {
                        min,
                        max,
                        decimals,
                        log,
                        ..
                    },
                    Some(Value::Range(lo, hi)),
                ) => {
                    let was = (lo, hi);
                    let (lo, hi) = self.range(
                        p, ui, ix, sy, iw, name, lo, hi, min, max, decimals, log, ctl, active,
                    );
                    if (lo, hi) != was {
                        store().set_value(slot, Value::Range(lo, hi));
                    }
                }
                (Kind::Enum { options, keys, .. }, Some(Value::Choice(index))) => {
                    let v = self.choice(p, ui, ix, sy, iw, name, index, options, keys, ctl, active);
                    if v != index {
                        store().set_value(slot, Value::Choice(v));
                    }
                }
                (Kind::List { list }, _) => {
                    self.list_button(p, ui, ix, sy, iw, name, list, active);
                }
                (Kind::Key { .. }, Some(Value::Key(bound))) => {
                    let target = BindTarget::Setting(slot as u16);
                    self.bind_button(p, ui, ix, sy, iw, name, target, bound, None, active);
                }
                (
                    Kind::Button {
                        text,
                        text_key,
                        key,
                    },
                    _,
                ) => {
                    let builtin = (id.0 as usize) < crate::modules::registry::COUNT;
                    let live = builtin || store().enabled(id);
                    let text = text_key.or(text);
                    let label = if builtin {
                        crate::modules::builtin_button_text(id, key, text, ui.input.time)
                    } else {
                        text
                    };
                    if self.action_button(p, ui, ix, sy, iw, name, label, live, active) {
                        if builtin {
                            if crate::modules::builtin_button(id, key, ui.input.time)
                                == crate::modules::ButtonAction::Close
                            {
                                self.close = true;
                            }
                        } else {
                            #[cfg(lua_mods)]
                            crate::modules::script::setting_button(id, key);
                            #[cfg(not(lua_mods))]
                            let _ = key;
                        }
                    }
                }
                (
                    Kind::Text {
                        max_len,
                        expand,
                        hint,
                        hint_key,
                        ..
                    },
                    _,
                ) => {
                    let hint = hint_key.or(hint);
                    self.text_field(
                        p,
                        ui,
                        ix,
                        sy,
                        iw,
                        name,
                        slot as u16,
                        id,
                        TextSpec {
                            max_len,
                            expand,
                            hint,
                        },
                        active,
                    );
                }
                _ => {}
            }
            sy += self.setting_height(slot, d);
        }
        y + h
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn section_row(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        slot: u16,
        title: &str,
        active: bool,
    ) -> bool {
        if self.press(ui, x, y, w, SECTION_H, active) {
            match self.folded.iter().position(|s| *s == slot) {
                Some(i) => {
                    self.folded.swap_remove(i);
                }
                None => self.folded.push(slot),
            }
        }
        let folded = self.folded.contains(&slot);
        self.section_line(p, ui, x, y, w, title, folded, active);
        folded
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn section_line(
        &self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        title: &str,
        folded: bool,
        active: bool,
    ) {
        const CHEVRON_W: f32 = 6.0;
        const TEXT_GAP: f32 = 3.0;
        let look = self.look;
        let hovered = self.lit(ui, x, y, w, SECTION_H, active);

        let line_w = w - CHEVRON_W - TEXT_GAP;
        let line_y = (y + SECTION_H * 0.5).floor();
        let title_w = p.atlas.font.width_str(title);
        let side = ((line_w - title_w) * 0.5 - TEXT_GAP).floor().max(0.0);
        let title_x = x + side + TEXT_GAP;
        let right_x = title_x + title_w + TEXT_GAP;
        p.fill(x, line_y, side, 1.0, look.track());
        p.fill(
            right_x,
            line_y,
            (x + line_w - right_x).max(0.0),
            1.0,
            look.track(),
        );
        self.label(
            p,
            title,
            title_x,
            text_y(y, SECTION_H),
            x + line_w - title_x,
            look.text_title(),
        );
        let mark = if hovered {
            look.text_title()
        } else {
            look.text_dim()
        };
        theme::chevron(p, x + w - CHEVRON_W, line_y - 1.0, CHEVRON_W, !folded, mark);
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn paragraph(&mut self, p: &mut Painter, x: f32, y: f32, w: f32, text: &str, argb: u32) -> f32 {
        self.wrap(p, text, w);
        for (i, &(a, b)) in self.tip_lines.iter().enumerate() {
            self.label(p, &text[a..b], x, y + i as f32 * TIP_LINE, w, argb);
        }
        y + self.tip_lines.len().max(1) as f32 * TIP_LINE
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn button(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        text: &str,
        style: kit::Tone,
        active: bool,
    ) -> bool {
        let lit = self.lit(ui, x, y, w, h, active);
        kit::paint_button(p, self.look, x, y, w, h, text, style, lit);
        self.press(ui, x, y, w, h, active)
    }

    fn sync_pointer(&mut self, ui: &Ui, active: bool) {
        ui.copy_pointer(&mut self.mouse_input, active);
    }

    fn set_text(&mut self, slot: u16, text: &str) {
        store().set_text_at(slot as usize, text);
        if let Some(f) = self.owner.field_on(slot) {
            match better_chat::followed_name(slot as usize) {
                Some(name) => f.text.set_text(&name),
                None => f.text.set_text(text),
            }
        }
        if let Some(Overlay::Editor(e)) = self.overlay.as_mut()
            && e.slot == slot
        {
            e.text.set_text(text);
        }
    }

    fn overlay_window(&mut self, p: &mut Painter, ui: &Ui) {
        let Some(overlay) = self.overlay.take() else {
            return;
        };
        let m = ui.vw.max(ui.vh);
        p.fill(-m, -m, ui.vw + 2.0 * m, ui.vh + 2.0 * m, OVERLAY_SCRIM);
        self.overlay = match overlay {
            Overlay::Picker(k) => self.picker_window(p, ui, k).map(Overlay::Picker),
            Overlay::Editor(e) => self.editor_window(p, ui, e).map(Overlay::Editor),
        };
    }

    fn picker_window(&mut self, p: &mut Painter, ui: &Ui, mut k: Picker) -> Option<Picker> {
        let list = k.list;
        let look = self.look;
        let active = self.focus == Focus::On(Window::Overlay) && self.drag.is_none();

        k.query.focused = true;
        let dirty = k.query.handle_input(ui.input);
        if dirty {
            self.overlay_win.scroll = 0.0;
        }
        k.rebuild(dirty);
        let rows = k.rows.len();
        let content = rows as f32 * BLOCK_H + k.channels.map_or(0.0, |_| CHANNELS_H) + PAD_BOTTOM;
        #[cfg(not(feature = "module_panel"))]
        let (x, y, pw, view, scroll) = {
            let Panel {
                x, y, collapsed, ..
            } = self.overlay_win;
            let pw = list.width;
            if collapsed {
                p.rounded_rect(x, y, pw, HEADER_H, look.radius, look.raised());
                self.record(Focus::On(Window::Overlay), x, y, pw, HEADER_H);
                self.title_bar(p, ui, Window::Overlay, x, y, pw, list.title(), true, active);
                return Some(k);
            }
            let head = HEADER_H + picker_head(list);
            let view = self.fit(content, y + head - HEADER_H, ui.vh);
            let scroll = self.scroll(Window::Overlay, ui, active, content, view);

            p.rounded_rect(x, y, pw, head + view, look.radius, look.raised());
            self.record(Focus::On(Window::Overlay), x, y, pw, head + view);
            self.title_bar(
                p,
                ui,
                Window::Overlay,
                x,
                y,
                pw,
                list.title(),
                false,
                active,
            );
            (x, y + HEADER_H, pw, view, scroll)
        };
        #[cfg(feature = "module_panel")]
        let sheet = self.overlay_sheet(p, ui, list.title(), picker_head(list), content, active)?;
        #[cfg(feature = "module_panel")]
        let panel::SheetArea {
            x,
            y,
            w: pw,
            view,
            scroll,
            ..
        } = sheet;

        let fy = y + 3.0;
        self.sync_pointer(ui, active);
        search_field(
            p,
            look,
            Some(&self.mouse_input),
            &mut k.query,
            x + 5.0,
            fy,
            pw - 10.0,
            FIELD_H,
            crate::lang::tr!("clickgui.picker.search_hint"),
        );

        if !list.presets.is_empty() {
            let py = fy + FIELD_H + 3.0;
            let step = (pw - 10.0) / list.presets.len() as f32;
            for (i, &preset) in list.presets.iter().enumerate() {
                let bx = (x + 5.0 + i as f32 * step).floor();
                let bw = step.floor() - 2.0;
                let over = self.lit(ui, bx, py, bw, PRESET_H - 4.0, active);
                kit::paint_button(
                    p,
                    look,
                    bx,
                    py,
                    bw,
                    PRESET_H - 4.0,
                    preset.label(),
                    kit::Tone::Action,
                    over,
                );
                if self.press(ui, bx, py, bw, PRESET_H - 4.0, active) {
                    list.apply_preset(preset);
                }
            }
        }

        let top = y + picker_head(list);
        let guard = p.push_clip(x, top, pw, view);
        self.band = (top, top + view);
        let first = (scroll / BLOCK_H).floor().max(0.0) as usize;
        let last = (((scroll + view) / BLOCK_H).ceil() as usize + 1).min(rows);
        let mut ry = top - scroll + first as f32 * BLOCK_H;
        for r in first..last {
            let Some(&row) = k.rows.get(r) else {
                break;
            };
            match row {
                Row::Header(g) => self.picker_header(p, ui, &mut k, x, ry, pw, g as usize, active),
                Row::Item(i) => {
                    ry = self.picker_item(p, ui, &mut k, x, ry, pw, i as usize, active);
                    continue;
                }
            }
            ry += BLOCK_H;
        }
        p.pop_clip(guard);
        #[cfg(feature = "module_panel")]
        p.pop_clip(sheet.clip);
        Some(k)
    }

    fn editor_window(&mut self, p: &mut Painter, ui: &Ui, mut e: Editor) -> Option<Editor> {
        let look = self.look;
        let active = self.focus == Focus::On(Window::Overlay) && self.drag.is_none();
        #[cfg(not(feature = "module_panel"))]
        let ew = EDITOR_W;
        #[cfg(feature = "module_panel")]
        let ew = panel::frame(ui).2;
        let inner_w = ew - 2.0 * EDITOR_PAD;

        if ui.input.enter {
            return None;
        }

        e.text.inner.focused = true;
        if e.text.handle_input(ui.input, &p.atlas.font, inner_w) {
            store().set_text_at(e.slot as usize, e.text.text());
        }
        let lines = e.text.line_count(&p.atlas.font, inner_w);
        let view = editor_view_of(lines);

        #[cfg(not(feature = "module_panel"))]
        let (x, y) = {
            let Panel {
                x, y, collapsed, ..
            } = self.overlay_win;
            let shown = if collapsed { 0.0 } else { view };
            p.rounded_rect(x, y, EDITOR_W, HEADER_H + shown, look.radius, look.raised());
            self.record(Focus::On(Window::Overlay), x, y, EDITOR_W, HEADER_H + shown);
            self.title_bar(
                p,
                ui,
                Window::Overlay,
                x,
                y,
                EDITOR_W,
                &e.title,
                collapsed,
                active,
            );
            if collapsed {
                return Some(e);
            }
            (x, y + HEADER_H)
        };
        #[cfg(feature = "module_panel")]
        let sheet = self.overlay_sheet(p, ui, &e.title, view, 0.0, active)?;
        #[cfg(feature = "module_panel")]
        let (x, y) = (sheet.x, sheet.y);

        let box_h = editor_box_h(lines);
        let (bx, by, bw) = (x + 5.0, y + 3.0, ew - 10.0);
        field_box(p, look, bx, by, bw, box_h, true);

        self.band = (y, y + view);
        self.sync_pointer(ui, active);
        let tx = x + EDITOR_PAD;
        let ty = by + 3.0;
        if e.text.line_limit == 0 {
            let rows = EDITOR_MAX_LINES;
            let in_box = self.hit(ui, bx, by, bw, box_h);
            let wheel = if active && in_box {
                ui.input.scroll
            } else {
                0.0
            };
            let lines = e
                .scroll
                .update(&mut e.text, &p.atlas.font, inner_w, rows, wheel);
            let top = e.scroll.top;
            if in_box {
                let shift = top as f32 * crate::text::LINE_HEIGHT;
                e.text
                    .handle_mouse(&self.mouse_input, &p.atlas.font, tx, ty - shift, inner_w);
            }
            e.text
                .draw_rows(p, tx, ty, inner_w, look.text_title(), top, rows);
            scroll_thumb(p, look, bx, by, bw, box_h, rows, lines, top);
        } else {
            e.text
                .handle_mouse(&self.mouse_input, &p.atlas.font, tx, ty, inner_w);
            e.text.draw(p, tx, ty, inner_w, look.text_title());
        }

        let used = e.text.text().chars().count();
        self.scratch.clear();
        {
            use std::fmt::Write;
            let _ = write!(self.scratch, "{used}/{}", e.max_len);
        }
        let cw = p.atlas.font.width_str(&self.scratch);
        let cy = by + box_h + 4.0;
        p.text_plain(
            &self.scratch,
            (x + ew - 5.0 - cw).floor(),
            cy,
            if used >= e.max_len {
                look.accent()
            } else {
                look.text_dim()
            },
            look.shadow,
        );
        #[cfg(not(feature = "module_panel"))]
        p.text_plain(
            crate::lang::tr!("clickgui.editor.enter_to_close"),
            x + 5.0,
            cy,
            look.text_dim(),
            look.shadow,
        );
        #[cfg(feature = "module_panel")]
        p.pop_clip(sheet.clip);
        Some(e)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn picker_header(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        k: &mut Picker,
        x: f32,
        y: f32,
        pw: f32,
        g: usize,
        active: bool,
    ) {
        let look = self.look;
        let list = k.list;
        let open = k.is_open(g);
        let (on, total) = list.group_on(g);
        let lit = TOUCH && self.lit(ui, x, y, pw, BLOCK_H, active);
        p.fill(
            x,
            y,
            pw,
            BLOCK_H,
            if lit { look.nest_hi() } else { look.nest() },
        );
        theme::chevron(
            p,
            x + 5.0,
            (y + BLOCK_H * 0.5).floor() - 2.0,
            6.0,
            !open,
            look.text_dim(),
        );
        self.scratch.clear();
        {
            use std::fmt::Write;
            let _ = write!(self.scratch, "{on}/{total}");
        }
        let cw = p.atlas.font.width_str(&self.scratch);
        let sw = PILL_W + 6.0;
        self.label(
            p,
            list.group(g),
            x + 14.0,
            text_y(y, BLOCK_H),
            pw - 14.0 - sw - cw - 8.0,
            look.text_title(),
        );
        p.text_plain(
            &self.scratch,
            x + pw - sw - cw - 4.0,
            text_y(y, BLOCK_H),
            look.text_dim(),
            look.shadow,
        );
        let all = on == total && total > 0;
        let (px, py) = (x + pw - PILL_W - 4.0, y + (BLOCK_H - PILL_H) * 0.5);
        if on > 0 && !all {
            kit::pill_mixed(p, look, px, py);
        } else {
            kit::pill(p, look, px, py, all);
        }
        if self.press(ui, px, y, PILL_W + 4.0, BLOCK_H, active) {
            list.set_group(g, !all);
            return;
        }
        if self.press(ui, x, y, pw, BLOCK_H, active) {
            k.toggle_group(g);
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn picker_item(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        k: &mut Picker,
        x: f32,
        y: f32,
        pw: f32,
        i: usize,
        active: bool,
    ) -> f32 {
        let list = k.list;
        let on = list.enabled(i);
        let chip = if list.colored { CHIP } else { 0.0 };
        let inset = 10.0;
        let w = pw - inset - 6.0 - chip - if list.colored { 4.0 } else { 0.0 };

        if self.toggle(p, ui, x + inset, y, w, list.shown(i), on, active) != on {
            list.set_enabled(i, !on);
        }

        let mut ry = y + BLOCK_H;
        if list.colored {
            let rgb = list.color(i);
            let open = k.channels == Some(i as u32);
            if self.color_chip(p, ui, x + pw - chip - 6.0, y, rgb, open, active) {
                k.channels = (!open).then_some(i as u32);
            }
            if open {
                let out = self.channels(
                    p,
                    ui,
                    x + inset,
                    ry,
                    pw - inset - 8.0,
                    rgb,
                    Control::Channel,
                    active,
                );
                ry += CHANNELS_H;
                if out != rgb {
                    list.set_color(i, out);
                }
            }
        }
        ry
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn color_chip(
        &self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        rgb: u32,
        open: bool,
        active: bool,
    ) -> bool {
        let cy = y + ((BLOCK_H - (CHIP - 2.0)) * 0.5).floor();
        if open || self.lit(ui, x - 1.0, cy - 1.0, CHIP + 2.0, CHIP, active) {
            p.rounded_rect(
                x - 1.5,
                cy - 1.5,
                CHIP + 3.0,
                CHIP + 3.0,
                3.0,
                self.look.knob(),
            );
        }
        p.rounded_rect(x, cy, CHIP, CHIP - 2.0, 2.0, 0xFF00_0000 | rgb);
        self.press(ui, x - 1.0, cy - 1.0, CHIP + 2.0, CHIP, active)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn channels(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        rgb: u32,
        id: impl Fn(u8) -> Control,
        active: bool,
    ) -> u32 {
        let mut out = 0;
        for (c, (name, shift)) in [("R", 16), ("G", 8), ("B", 0)].into_iter().enumerate() {
            let v = self.slider(
                p,
                ui,
                x,
                y + 3.0 + c as f32 * CHANNEL_H,
                w,
                name,
                ((rgb >> shift) & 0xFF) as f32,
                0.0,
                255.0,
                255.0,
                0,
                false,
                id(c as u8),
                active,
            );
            out |= (v.round().clamp(0.0, 255.0) as u32) << shift;
        }
        out
    }

    fn cfg_row_h(&self, row: CfgRow) -> f32 {
        match row {
            CfgRow::Profile if self.dropdown == Some(Control::Config(Cfg::Profile)) => {
                ENUM_H + options_h(Mode::ALL.len())
            }
            CfgRow::Profile => ENUM_H,
            CfgRow::Accent => SWATCH_H + self.open_channels_h(Slot::Accent),
            CfgRow::Surface => SWATCH_H + self.open_channels_h(Slot::Surface),
            CfgRow::Scale | CfgRow::Slider { .. } => SLIDER_H,
            CfgRow::Toggle { .. } => TOGGLE_H,
            CfgRow::List { .. } => LIST_H,
            CfgRow::Advanced if self.advanced => {
                let derived = theme::SLOTS.iter().filter(|d| d.slot.derived());
                SECTION_H
                    + derived
                        .map(|d| BLOCK_H + self.open_channels_h(d.slot))
                        .sum::<f32>()
            }
            CfgRow::Advanced => SECTION_H,
        }
    }

    fn open_channels_h(&self, slot: Slot) -> f32 {
        if self.color_open == Some(slot) {
            CHANNELS_H
        } else {
            0.0
        }
    }

    fn config_content_h(&self) -> f32 {
        6.0 + CFG
            .iter()
            .filter(|&&row| cfg_shown(row))
            .map(|&row| self.cfg_row_h(row))
            .sum::<f32>()
    }

    #[allow(clippy::too_many_arguments, reason = "one window, flat arguments")]
    fn config_shell(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        title: &str,
        content_h: f32,
        active: bool,
        w: f32,
    ) -> Option<(f32, f32, f32, f32, f32)> {
        #[cfg(not(feature = "module_panel"))]
        {
            let look = self.look;
            let Panel {
                x, y, collapsed, ..
            } = self.config;
            let w = w.min(ui.vw - 2.0 * GAP).max(CONFIG_W);
            let x = if w > CONFIG_W {
                (x + (CONFIG_W - w) * 0.5)
                    .clamp(GAP, (ui.vw - w - GAP).max(GAP))
                    .floor()
            } else {
                x
            };
            let content_h = if collapsed { 0.0 } else { content_h };
            let view_h = self.fit(content_h, y, ui.vh);
            let scroll = self.scroll(Window::Config, ui, active, content_h, view_h);

            p.rounded_rect(x, y, w, HEADER_H + view_h, look.radius, look.panel());
            self.record(Focus::On(Window::Config), x, y, w, HEADER_H + view_h);
            self.title_bar(p, ui, Window::Config, x, y, w, title, collapsed, active);
            if collapsed {
                return None;
            }
            Some((x, y + HEADER_H, w, view_h, scroll))
        }
        #[cfg(feature = "module_panel")]
        {
            let _ = w;
            Some(self.config_frame(p, ui, title, content_h, active))
        }
    }

    fn config_window(&mut self, p: &mut Painter, ui: &Ui) {
        let look = self.look;
        let active = self.focus == Focus::On(Window::Config) && self.drag.is_none();
        let content_h = self.config_content_h();
        let Some((x, top, cw, view_h, scroll)) =
            self.config_shell(p, ui, TAB_CONFIG.get(), content_h, active, CONFIG_W)
        else {
            return;
        };

        let guard = p.push_clip(x, top, cw, view_h);
        self.band = (top, top + view_h);
        let ix = x + INDENT;
        let rx = x + cw - RESET_EDGE - RESET_W;
        let iw = rx - ix - 2.0;
        let mut cy = top + 3.0 - scroll;
        let def = Look::default();
        let mut open = self.color_open;

        for &row in CFG {
            if !cfg_shown(row) {
                continue;
            }
            match row {
                CfgRow::Profile => {
                    let profile = store().profile();
                    let picked = self.choice(
                        p,
                        ui,
                        ix,
                        cy,
                        iw,
                        crate::lang::tr!("clickgui.mode"),
                        profile as u8,
                        &Mode::NAMES,
                        &Mode::KEYS,
                        Control::Config(Cfg::Profile),
                        active,
                    );
                    if picked != profile as u8 {
                        store().set_profile(Mode::ALL[picked as usize]);
                    }
                }
                CfgRow::Accent => {
                    self.swatches(p, ui, ix, cy, iw, rx, Slot::Accent, &mut open, active)
                }
                CfgRow::Surface => {
                    self.swatches(p, ui, ix, cy, iw, rx, Slot::Surface, &mut open, active)
                }
                CfgRow::Scale => self.scale_row(p, ui, ix, cy, iw, rx, active),
                CfgRow::Slider {
                    ctl,
                    label,
                    min,
                    max,
                    decimals,
                    shown,
                    whole,
                    field,
                    ..
                } => {
                    let now = *field(&mut { look });
                    let v = self.slider(
                        p,
                        ui,
                        ix,
                        cy,
                        iw,
                        label.get(),
                        now * shown,
                        min,
                        max,
                        max,
                        decimals,
                        false,
                        Control::Config(ctl),
                        active,
                    );
                    if v != now * shown {
                        *field(&mut self.look) = if whole { v.round() } else { v } / shown;
                    }
                    let was = *field(&mut { def });
                    if self.revert(p, ui, rx, cy + 1.0, differs(now, was), active) {
                        *field(&mut self.look) = was;
                    }
                }
                CfgRow::Toggle { label, field, .. } => {
                    let on = *field(&mut { look });
                    if self.toggle(p, ui, ix, cy, iw, label.get(), on, active) != on {
                        *field(&mut self.look) = !on;
                    }
                    let was = *field(&mut { def });
                    if self.revert(p, ui, rx, text_y(cy, TOGGLE_H), on != was, active) {
                        *field(&mut self.look) = was;
                    }
                }
                CfgRow::List { label, list } => {
                    self.list_button(p, ui, ix, cy, iw, label.get(), list, active);
                }
                CfgRow::Advanced => self.advanced_rows(p, ui, ix, cy, iw, rx, &mut open, active),
            }
            cy += self.cfg_row_h(row);
        }
        self.color_open = open;

        p.pop_clip(guard);

        if (self.look, self.scale_set) != self.saved {
            self.look.resolve();
            self.saved = (self.look, self.scale_set);
            self.look.publish();
            *PENDING_LOOK.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(self.look.to_json(self.scale_set));
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn scale_row(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        ix: f32,
        cy: f32,
        iw: f32,
        rx: f32,
        active: bool,
    ) {
        let was = self.look.scale * 100.0;
        let s = self.slider(
            p,
            ui,
            ix,
            cy,
            iw,
            crate::lang::tr!("clickgui.config.scale"),
            was,
            SCALE_MIN * 100.0,
            SCALE_MAX * 100.0,
            SCALE_MAX * 100.0,
            0,
            false,
            Control::Config(Cfg::Scale),
            active,
        );
        self.look.scale = (s / 100.0).clamp(SCALE_MIN, SCALE_MAX);
        self.scale_set |= self.dragging_scale() || s != was;
        if self.revert(p, ui, rx, cy + 1.0, self.scale_set, active) {
            self.look.scale = Look::default().scale;
            self.scale_set = false;
            self.placed = false;
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn swatches(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        rx: f32,
        slot: Slot,
        open: &mut Option<Slot>,
        active: bool,
    ) {
        let (look, def) = (self.look, Look::default());
        let shadow = look.shadow;
        let accents = slot == Slot::Accent;
        let (index, shipped, count) = if accents {
            (look.accent, def.accent, theme::ACCENTS.len())
        } else {
            (look.surface, def.surface, theme::SURFACES.len())
        };
        let custom = look.custom.get(slot);
        let is_open = self.color_open == Some(slot);
        let picked_name = if custom.is_some() {
            crate::lang::tr!("clickgui.config.custom")
        } else if accents {
            theme::ACCENTS[index as usize % count].name.get()
        } else {
            theme::SURFACES[index as usize % count].name.get()
        };
        let nw = p.atlas.font.width_str(picked_name);
        p.text_plain(picked_name, x + w - nw, y + 1.0, look.text_dim(), shadow);
        self.label(
            p,
            slot.def().name.get(),
            x,
            y + 1.0,
            w - nw - 4.0,
            look.text(),
        );
        let step = SWATCH + 3.0;
        let sy = y + 11.0;
        let mut picked = None;
        for i in 0..=count {
            let sx = x + i as f32 * step;
            let own = i == count;
            let rgb = if own {
                custom
            } else if accents {
                Some(theme::ACCENTS[i].base)
            } else {
                Some(theme::SURFACES[i].base)
            };
            let over = self.lit(ui, sx, sy, SWATCH, SWATCH, active) || (own && is_open);
            let on = if own {
                custom.is_some()
            } else {
                custom.is_none() && i as u8 == index
            };
            if on || over {
                p.rounded_rect(
                    sx - 1.5,
                    sy - 1.5,
                    SWATCH + 3.0,
                    SWATCH + 3.0,
                    4.0,
                    if on { look.knob() } else { look.row_hover() },
                );
            }
            let fill = match rgb {
                Some(rgb) if accents => 0xFF00_0000 | rgb,
                Some(rgb) => 0xFF00_0000 | theme::lighten(rgb, 0x1E),
                None => look.nest_hi(),
            };
            p.rounded_rect(sx, sy, SWATCH, SWATCH, 3.0, fill);
            if rgb.is_none() {
                let (inset, thick) = if TOUCH { (5.0, 2.0) } else { (3.0, 1.0) };
                let (long, mid) = (SWATCH - 2.0 * inset, (SWATCH - thick) * 0.5);
                let ink = 0xFF00_0000 | look.text();
                p.fill(sx + inset, sy + mid, long, thick, ink);
                p.fill(sx + mid, sy + inset, thick, long, ink);
            }
            if self.press(ui, sx, sy, SWATCH, SWATCH, active) {
                if own {
                    *open = (!is_open).then_some(slot);
                } else {
                    picked = Some(i as u8);
                }
            }
        }

        if self.revert(
            p,
            ui,
            rx,
            y + 1.0,
            custom.is_some() || index != shipped,
            active,
        ) {
            picked = Some(shipped);
        }
        if is_open {
            self.color_sliders(p, ui, x, y + SWATCH_H, w, slot, active);
        }
        if let Some(i) = picked {
            self.look.custom.set(slot, None);
            if accents {
                self.look.accent = i;
            } else {
                self.look.surface = i;
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn color_sliders(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        slot: Slot,
        active: bool,
    ) {
        let rgb = self.look.pal.rgb(slot);
        let out = self.channels(p, ui, x, y, w, rgb, |c| Control::Color(slot, c), active);
        if out != rgb {
            self.look.custom.set(slot, Some(out));
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn advanced_rows(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        rx: f32,
        open: &mut Option<Slot>,
        active: bool,
    ) {
        let (look, shown) = (self.look, self.advanced);
        let title = crate::lang::tr!("clickgui.config.advanced");
        self.section_line(p, ui, x, y, w, title, !shown, active);
        let mut ry = y + SECTION_H;
        for d in theme::SLOTS.iter().filter(|d| shown && d.slot.derived()) {
            let is_open = self.color_open == Some(d.slot);
            let cx = x + w - CHIP - 4.0;
            self.label(
                p,
                d.name.get(),
                x,
                text_y(ry, BLOCK_H),
                cx - x - 4.0,
                look.text(),
            );
            if self.color_chip(p, ui, cx, ry, look.pal.rgb(d.slot), is_open, active) {
                *open = (!is_open).then_some(d.slot);
            }
            let custom = look.custom.get(d.slot).is_some();
            let revert = self.revert(p, ui, rx, text_y(ry, BLOCK_H), custom, active);
            ry += BLOCK_H;
            if is_open {
                self.color_sliders(p, ui, x, ry, w, d.slot, active);
                ry += CHANNELS_H;
            }
            if revert {
                self.look.custom.set(d.slot, None);
            }
        }
        if self.press(ui, x, y, w, SECTION_H, active) {
            self.advanced = !shown;
            if shown {
                *open = open.filter(|slot| !slot.derived());
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn toggle(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        on: bool,
        active: bool,
    ) -> bool {
        let look = self.look;
        if TOUCH && self.lit(ui, x, y, w, TOGGLE_H, active) {
            p.rounded_rect(x - 2.0, y, w + 4.0, TOGGLE_H, 2.0, look.row_hover());
        }
        self.label(
            p,
            name,
            x,
            text_y(y, TOGGLE_H),
            w - PILL_W - 4.0,
            if on { look.text() } else { look.text_dim() },
        );
        kit::pill(p, look, x + w - PILL_W, y + (TOGGLE_H - PILL_H) * 0.5, on);
        on ^ self.press(ui, x, y, w, TOGGLE_H, active)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn list_button(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        list: &'static BitList,
        active: bool,
    ) {
        let look = self.look;
        let open = matches!(&self.overlay, Some(Overlay::Picker(k)) if std::ptr::eq(k.list, list));
        self.scratch.clear();
        {
            use std::fmt::Write;
            let _ = write!(self.scratch, "{}", list.selected());
        }
        let bw = (p.atlas.font.width_str(&self.scratch) + 16.0).max(30.0);
        let bx = x + w - bw;
        let hovered = self.lit(ui, bx, y, bw, LIST_H - 2.0, active);

        self.label(p, name, x, text_y(y, LIST_H), w - bw - 4.0, look.text());
        value_box(p, look, bx, y, bw, LIST_H - 2.0, open, hovered);
        p.text_plain(
            &self.scratch,
            bx + 5.0,
            text_y(y, LIST_H - 2.0),
            if open { look.text_on() } else { look.text() },
            look.shadow,
        );
        theme::chevron(
            p,
            bx + bw - 9.0,
            (y + (LIST_H - 2.0) * 0.5).floor() - 2.0,
            6.0,
            !open,
            if open {
                look.text_on()
            } else {
                look.text_dim()
            },
        );
        if self.press(ui, bx, y, bw, LIST_H - 2.0, active) {
            if open {
                self.overlay = None;
            } else {
                self.open_picker(list, ui);
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn text_field(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &'static str,
        slot: u16,
        id: ModuleIx,
        spec: TextSpec,
        active: bool,
    ) {
        let TextSpec {
            max_len,
            expand,
            hint,
        } = spec;
        let look = self.look;
        let cw = if expand { 9.0 } else { 0.0 };
        self.label(p, name, x, y + 1.0, w - cw, look.text());
        if expand {
            let cx = x + w - 7.0;
            let (hx, hw) = if TOUCH {
                (x + w - 24.0, 26.0)
            } else {
                (cx - 2.0, cw)
            };
            let over = self.lit(ui, hx, y, hw, 11.0, active);
            theme::chevron(
                p,
                cx,
                y + 3.0,
                6.0,
                true,
                if over { look.accent() } else { look.text_dim() },
            );
            if self.press(ui, hx, y, hw, 11.0, active) {
                self.open_editor(slot, id, max_len, &p.atlas.font, ui);
            }
        }

        let fy = y + 13.0;
        let hovered = active && self.hit(ui, x, fy, w, FIELD_H);
        let mine = self.owner.field_on(slot).is_some();
        if !mine && self.press(ui, x, fy, w, FIELD_H, active) {
            let mut text = TextBox::pinned(max_len, "");
            match better_chat::followed_name(slot as usize) {
                Some(name) => text.set_text(&name),
                None => store().with_text(slot as usize, |t| text.set_text(t)),
            }
            self.owner = KeyOwner::Field(FieldEdit { slot, text });
        } else if active && ui.input.left_click && !hovered && mine {
            self.owner = KeyOwner::None;
        }

        let focused = self.owner.field_on(slot).is_some();
        let guard = field_frame(p, look, x, fy, w, FIELD_H, focused);
        if focused {
            self.sync_pointer(ui, active);
        }
        if let Some(f) = self.owner.field_on(slot) {
            f.text.color = look.text_title();
            f.text.handle_mouse(
                &self.mouse_input,
                &p.atlas.font,
                x + 4.0,
                fy,
                w - 8.0,
                FIELD_H,
            );
            f.text
                .draw(p, x + 4.0, text_y(fy, FIELD_H), w - 8.0, FIELD_H);
        } else if let Some(name) = better_chat::followed_name(slot as usize) {
            p.text_plain(
                &name,
                x + 4.0,
                text_y(fy, FIELD_H),
                look.text_title(),
                look.shadow,
            );
        } else {
            let shadow = look.shadow;
            store().with_text(slot as usize, |t| {
                if t.is_empty() {
                    p.text_plain(hint, x + 9.0, text_y(fy, FIELD_H), look.text_dim(), shadow);
                } else {
                    p.text_plain(t, x + 4.0, text_y(fy, FIELD_H), look.text_title(), shadow);
                }
            });
        }
        p.pop_clip(guard);
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn bind_row(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        id: ModuleIx,
        active: bool,
    ) {
        let bound = store().bind(id);
        let name = crate::lang::tr!("clickgui.bind");
        self.bind_button(
            p,
            ui,
            x,
            y,
            w,
            name,
            BindTarget::Module(id),
            bound,
            ui.binds.game_use(bound),
            active,
        );

        let rx = x + w + 2.0;
        if self.revert(
            p,
            ui,
            rx,
            text_y(y, BIND_H),
            bound != Bound::Unbound,
            active,
        ) {
            store().set_bind(id, Bound::Unbound);
            if self.owner.capture().is_some() {
                self.owner = KeyOwner::None;
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn bind_button(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        target: BindTarget,
        bound: Bound,
        clash: Option<&'static str>,
        active: bool,
    ) {
        let look = self.look;
        let capturing = self.owner.capture() == Some(target);
        let label = if capturing {
            "> ? <"
        } else {
            bound.display_name()
        };
        let lw = p.atlas.font.width_str(label);
        let bw = (lw + 8.0).max(28.0);
        let bx = x + w - bw;
        let hovered = self.lit(ui, bx, y, bw, BIND_H - 1.0, active);
        if capturing {
            self.capture_rect = Some((bx, y, bw, BIND_H - 1.0));
        } else if hovered
            && let Some(other) = clash
            && let Some(cursor) = ui.mouse()
        {
            let tip = crate::lang::trf!("clickgui.bind.also", other);
            self.tip = Some((tip.into(), cursor.x, cursor.y));
        }

        let name_argb = match target {
            BindTarget::Module(_) => look.text_dim(),
            BindTarget::Setting(_) => look.text(),
        };
        self.label(p, name, x, text_y(y, BIND_H), w - bw - 4.0, name_argb);
        value_box(p, look, bx, y, bw, BIND_H - 1.0, capturing, hovered);
        p.text_plain(
            label,
            (bx + (bw - lw) * 0.5).floor(),
            text_y(y, BIND_H - 1.0),
            if capturing {
                look.text_on()
            } else if bound == Bound::Unbound {
                look.text_dim()
            } else if clash.is_some() {
                look.text_clash()
            } else {
                look.text()
            },
            look.shadow,
        );
        if self.press(ui, bx, y, bw, BIND_H - 1.0, active) {
            self.owner = if capturing {
                KeyOwner::None
            } else {
                KeyOwner::Capture(target)
            };
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn action_button(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        text: &str,
        live: bool,
        active: bool,
    ) -> bool {
        let look = self.look;
        let tw = p.atlas.font.width_str(text);
        let bw = (tw + 10.0).max(34.0);
        let bx = x + w - bw;
        let h = BIND_H - 1.0;
        let hovered = live && self.lit(ui, bx, y, bw, h, active);
        self.label(
            p,
            name,
            x,
            text_y(y, BIND_H),
            w - bw - 4.0,
            if live { look.text() } else { look.text_dim() },
        );
        let tone = if live {
            kit::Tone::Action
        } else {
            kit::Tone::ActionIdle
        };
        kit::paint_button(p, look, bx, y, bw, h, text, tone, hovered);
        live && self.press(ui, bx, y, bw, h, active)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn slider(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        value: f32,
        min: f32,
        max: f32,
        typed_max: f32,
        decimals: u8,
        log: bool,
        id: Control,
        active: bool,
    ) -> f32 {
        let look = self.look;
        let mut v = value;
        let ty = y + TRACK_Y;
        if self.grab(ui, id, 0, x, w, y, active)
            && let Some(t) = self.track_t(ui, x, w)
        {
            v = track_value(t, min, max, log);
        }

        let (tw, typed) = self.readout(p, ui, x + w, y, v, min, typed_max, decimals, id, 0, active);
        if let Some(t) = typed {
            v = t;
        }
        let f = track_t_of(v, min, max, log);
        self.label(p, name, x, y + 1.0, w - tw - 4.0, look.text());

        kit::track_span(p, look, x, ty, w, 0.0, f);
        kit::knob(p, look, x + w * f, ty);
        v
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn range(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        low: f32,
        high: f32,
        min: f32,
        max: f32,
        decimals: u8,
        log: bool,
        id: Control,
        active: bool,
    ) -> (f32, f32) {
        let look = self.look;
        let (mut lo, mut hi) = (low, high);
        let ty = y + TRACK_Y;

        let nearer = self
            .track_t(ui, x, w)
            .map(|t| {
                let at = |v| (t - track_t_of(v, min, max, log)).abs();
                if lo == hi {
                    u8::from(t > track_t_of(lo, min, max, log))
                } else {
                    u8::from(at(hi) < at(lo))
                }
            })
            .unwrap_or(0);
        if self.grab(ui, id, nearer, x, w, y, active)
            && let Some(t) = self.track_t(ui, x, w)
            && let Some(Drag::Slider { handle, .. }) = self.drag
        {
            let v = track_value(t, min, max, log);
            if handle == 0 {
                lo = v.min(hi);
            } else {
                hi = v.max(lo);
            }
        }

        let (hw, typed_hi) = self.readout(p, ui, x + w, y, hi, min, max, decimals, id, 1, active);
        let sep_w = p.atlas.font.width_str(RANGE_SEP);
        let sep_x = x + w - hw - sep_w;
        p.text_plain(RANGE_SEP, sep_x, y + 1.0, look.text_dim(), look.shadow);
        let (lw, typed_lo) = self.readout(p, ui, sep_x, y, lo, min, max, decimals, id, 0, active);
        if let Some(v) = typed_lo {
            lo = v;
            hi = hi.max(v);
        }
        if let Some(v) = typed_hi {
            hi = v;
            lo = lo.min(v);
        }
        let (fl, fh) = (track_t_of(lo, min, max, log), track_t_of(hi, min, max, log));
        self.label(p, name, x, y + 1.0, w - hw - sep_w - lw - 4.0, look.text());

        kit::track_span(p, look, x, ty, w, fl, fh);
        kit::knob(p, look, x + w * fl, ty);
        kit::knob(p, look, x + w * fh, ty);
        (lo, hi)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn choice(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        name: &str,
        index: u8,
        options: &'static [&'static str],
        keys: &'static [Key],
        id: Control,
        active: bool,
    ) -> u8 {
        let look = self.look;
        let mut index = index;
        let shown = |i: usize| option_label(options, keys, i);
        let open = self.dropdown == Some(id);
        let box_h = CHOICE_H;
        let hovered = self.lit(ui, x, y, w, box_h, active);
        kit::dropdown_box(
            p,
            look,
            x,
            y,
            w,
            box_h,
            name,
            shown(index as usize),
            open,
            hovered,
        );
        if self.press(ui, x, y, w, box_h, active) {
            self.dropdown = if open { None } else { Some(id) };
        }
        if !open {
            return index;
        }

        kit::option_list(p, look, x, y + box_h, w, options.len());
        let mut oy = y + box_h + options_h(0);
        for i in 0..options.len() {
            let on = i as u8 == index;
            let over = self.lit(ui, x, oy, w, OPTION_H, active);
            kit::option_row(p, look, x, oy, w, shown(i), on, over);
            if self.press(ui, x, oy, w, OPTION_H, active) {
                index = i as u8;
                self.dropdown = None;
            }
            oy += OPTION_H;
        }
        index
    }

    #[cfg(not(feature = "module_panel"))]
    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn grab(
        &mut self,
        ui: &Ui,
        id: Control,
        handle: u8,
        x: f32,
        w: f32,
        y: f32,
        active: bool,
    ) -> bool {
        if active && ui.input.left_click && self.hit(ui, x - 3.0, y + 8.0, w + 6.0, SLIDER_H - 8.0)
        {
            self.drag = Some(Drag::Slider { id, handle });
        }
        matches!(self.drag, Some(Drag::Slider { id: d, .. }) if d == id)
    }

    fn revert(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        changed: bool,
        active: bool,
    ) -> bool {
        if !changed {
            return false;
        }
        let (hx, hy, hw, hh) = if TOUCH {
            (x - 5.0, y - 6.0, RESET_W + 8.0, 19.0)
        } else {
            (x - 1.0, y - 1.0, RESET_W + 2.0, 10.0)
        };
        let hovered = self.lit(ui, hx, hy, hw, hh, active);
        theme::revert(
            p,
            x,
            y,
            if hovered {
                self.look.accent_hi()
            } else {
                self.look.text_dim()
            },
        );
        self.press(ui, hx, hy, hw, hh, active)
    }

    fn track_t(&self, ui: &Ui, x: f32, w: f32) -> Option<f32> {
        ui.mouse().map(|m| ((m.x - x) / w).clamp(0.0, 1.0))
    }

    fn label(&self, p: &mut Painter, name: &str, x: f32, y: f32, w: f32, argb: u32) {
        let guard = p.push_clip(x, y - 1.0, w.max(0.0), TEXT_H + 2.0);
        p.text_plain(name, x, y, argb, self.look.shadow);
        p.pop_clip(guard);
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn readout(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        right: f32,
        y: f32,
        v: f32,
        min: f32,
        max: f32,
        decimals: u8,
        ctl: Control,
        handle: u8,
        active: bool,
    ) -> (f32, Option<f32>) {
        let look = self.look;
        let (bx, by) = (right - NUMBER_W, y - 1.0);
        let in_box = active && self.hit(ui, bx, by, NUMBER_W, NUMBER_H);
        if let KeyOwner::Number(n) = &mut self.owner
            && n.ctl == ctl
            && n.handle == handle
        {
            if n.commit || (ui.input.left_click && !in_box) {
                let typed = parse_number(&n.text.text, min, max, decimals);
                self.owner = KeyOwner::None;
                return (NUMBER_W, typed);
            }
            p.rounded_rect(bx, by, NUMBER_W, NUMBER_H, 2.0, look.nest());
            p.fill(
                bx + 1.0,
                by + NUMBER_H - 1.0,
                NUMBER_W - 2.0,
                1.0,
                look.accent(),
            );
            n.text.color = look.text_title();
            n.text.draw(p, bx + 2.0, y + 1.0, NUMBER_W - 4.0, TEXT_H);
            return (NUMBER_W, None);
        }

        self.number(v, decimals);
        let tw = p.atlas.font.width_str(&self.scratch);
        let pad = if TOUCH { 6.0 } else { 1.0 };
        let (hx, hw) = (right - tw - pad, tw + 2.0 * pad);
        let typeable =
            !matches!(ctl, Control::Channel(_)) && !matches!(self.owner, KeyOwner::Number(_));
        let over = typeable && self.lit(ui, hx, by, hw, NUMBER_H, active);
        p.text_plain(
            &self.scratch,
            right - tw,
            y + 1.0,
            if over { look.text() } else { look.text_dim() },
            look.shadow,
        );
        if typeable && self.press(ui, hx, by, hw, NUMBER_H, active) {
            let mut text = TextBox::new(NUMBER_LEN, "").plain();
            text.set_text(&self.scratch);
            text.anchor = 0;
            self.owner = KeyOwner::Number(NumberEdit {
                ctl,
                handle,
                text,
                commit: false,
            });
        }
        (tw, None)
    }

    fn number(&mut self, v: f32, decimals: u8) {
        use std::fmt::Write;
        self.scratch.clear();
        let _ = match decimals {
            0 => write!(self.scratch, "{v:.0}"),
            1 => write!(self.scratch, "{v:.1}"),
            _ => write!(self.scratch, "{v:.2}"),
        };
    }
}

const NUMBER_W: f32 = 30.0;
const NUMBER_H: f32 = 9.0;
const NUMBER_LEN: usize = 10;
const RANGE_SEP: &str = " - ";

fn track_t_of(v: f32, min: f32, max: f32, log: bool) -> f32 {
    let t = if log {
        (v / min).ln() / (max / min).ln()
    } else {
        (v - min) / (max - min).max(f32::EPSILON)
    };
    t.max(0.0).min(1.0)
}

fn track_value(t: f32, min: f32, max: f32, log: bool) -> f32 {
    if log {
        min * (max / min).powf(t)
    } else {
        min + (max - min) * t
    }
}

fn is_number_char(c: char) -> bool {
    c.is_ascii_digit() || c == '.' || c == '-'
}

fn parse_number(s: &str, min: f32, max: f32, decimals: u8) -> Option<f32> {
    let v: f32 = s.trim().parse().ok()?;
    let scale = 10f32.powi(i32::from(decimals.min(2)));
    Some(((v * scale).round() / scale).clamp(min, max))
}

const CONFIG_W: f32 = 150.0;
const EDITOR_W: f32 = 240.0;
const EDITOR_MIN_LINES: usize = 2;
const EDITOR_MAX_LINES: usize = 8;
const EDITOR_SCROLL_LEN: usize = 512;
const TEXT_WHEEL_ROWS: f32 = 3.0;
const EDITOR_PAD: f32 = 7.0;

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
pub(crate) fn search_field(
    p: &mut Painter,
    look: Look,
    pointer: Option<&GuiInput>,
    field: &mut TextBox,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hint: &str,
) {
    let guard = field_frame(p, look, x, y, w, h, true);
    field.color = look.text_title();
    if let Some(pointer) = pointer {
        field.handle_mouse(pointer, &p.atlas.font, x + 4.0, y, w - 8.0, h);
    }
    if field.text.is_empty() {
        p.text_plain(hint, x + 9.0, text_y(y, h), look.text_dim(), look.shadow);
    }
    field.draw(p, x + 4.0, text_y(y, h), w - 8.0, h);
    p.pop_clip(guard);
}

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
fn value_box(p: &mut Painter, look: Look, x: f32, y: f32, w: f32, h: f32, on: bool, hovered: bool) {
    let fill = if on {
        look.accent()
    } else if hovered {
        look.nest_hi()
    } else {
        look.header()
    };
    p.rounded_rect(x, y, w, h, 3.0, fill);
}

fn field_box(p: &mut Painter, look: Look, x: f32, y: f32, w: f32, h: f32, underline: bool) {
    p.rounded_rect(x, y, w, h, 3.0, look.nest());
    if underline {
        p.fill(x + 2.0, y + h - 1.0, w - 4.0, 1.0, look.accent());
    }
}

fn field_frame(
    p: &mut Painter,
    look: Look,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    underline: bool,
) -> crate::gui::painter::ClipGuard {
    field_box(p, look, x, y, w, h, underline);
    p.push_clip(x + 3.0, y, w - 6.0, h)
}

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
fn scroll_thumb(
    p: &mut Painter,
    look: Look,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rows: usize,
    lines: usize,
    top: usize,
) {
    if lines <= rows {
        return;
    }
    let track = h - 4.0;
    let thumb = (track * rows as f32 / lines as f32).max(6.0);
    let at = (track - thumb) * top as f32 / (lines - rows) as f32;
    p.rounded_rect(
        x + w - 3.0,
        y + 2.0 + at,
        2.0,
        thumb,
        1.0,
        0xFF00_0000 | look.text_dim(),
    );
}

fn editor_box_h(lines: usize) -> f32 {
    3.0 + lines.clamp(EDITOR_MIN_LINES, EDITOR_MAX_LINES) as f32 * crate::text::LINE_HEIGHT
}

fn editor_view_of(lines: usize) -> f32 {
    3.0 + editor_box_h(lines) + 4.0 + TEXT_H + PAD_BOTTOM
}

const PRESET_H: f32 = if TOUCH { 22.0 } else { 15.0 };

fn picker_head(list: &BitList) -> f32 {
    FIELD_H
        + 6.0
        + if list.presets.is_empty() {
            0.0
        } else {
            PRESET_H
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_maps_back_to_its_value() {
        for log in [false, true] {
            for v in [1.0, 20.0, 333.0, 1200.0] {
                let back = track_value(track_t_of(v, 1.0, 1200.0, log), 1.0, 1200.0, log);
                assert!(
                    (back - v).abs() < v * 1e-4,
                    "{v} came back as {back}, log {log}"
                );
            }
        }
        let t = track_t_of(20.0, 1.0, 1200.0, true);
        assert!((t - 0.4225).abs() < 1e-3, "{t}");
        assert_eq!(
            track_t_of(0.0, 1.0, 1200.0, true),
            0.0,
            "below a log track's floor"
        );
        assert_eq!(track_t_of(5.0, 5.0, 5.0, true), 0.0, "zero-width log track");
    }

    #[test]
    fn slots_are_listed_in_order() {
        for (i, d) in theme::SLOTS.iter().enumerate() {
            assert_eq!(d.slot as usize, i, "{}", d.id);
        }
    }

    #[test]
    fn a_preset_look_has_the_shipped_colours() {
        let ink = Look::default();
        assert_eq!((ink.accent(), ink.accent_hi()), (0xFF2F_A878, 0xFF38_BE8B));
        assert_eq!((ink.panel(), ink.solid()), (0xF20E_0E0E, 0xFF0E_0E0E));
        assert_eq!((ink.header(), ink.nest()), (0xFF1C_1C1C, 0xFF15_1515));
        assert_eq!((ink.nest_hi(), ink.raised()), (0xFF26_2626, 0xFF14_1414));
        assert_eq!(
            (ink.text(), ink.text_on(), ink.knob()),
            (theme::TEXT, theme::TEXT_ON, theme::KNOB)
        );
        assert_eq!(
            (ink.row_hover(), ink.track()),
            (theme::ROW_HOVER, theme::TRACK)
        );

        let (paper, _) = Look::from_json(r#"{"accent": 2, "surface": 6}"#);
        assert_eq!(
            (paper.accent(), paper.accent_hi()),
            (0xFFD9_A238, 0xFFF2_BA52)
        );
        assert_eq!((paper.header(), paper.nest()), (0xFFDE_D9D1, 0xFFE5_E0D8));
        assert_eq!(
            (paper.nest_hi(), paper.raised()),
            (0xFFD4_CFC7, 0xFFE6_E1D9)
        );
        assert_eq!(
            (paper.text(), paper.text_on(), paper.knob()),
            (theme::TEXT_L, theme::TEXT_ON, theme::KNOB)
        );
        assert_eq!(
            (paper.row_hover(), paper.track()),
            (theme::ROW_HOVER_L, theme::TRACK_L)
        );
    }

    #[test]
    fn custom_colours_derive_like_the_presets() {
        let mut look = Look::default();
        for a in theme::ACCENTS {
            look.custom.set(Slot::Accent, Some(a.base));
            look.resolve();
            assert_eq!(
                (look.accent(), look.text_on()),
                (0xFF00_0000 | a.base, theme::TEXT_ON)
            );
        }
        for s in theme::SURFACES {
            look.custom.set(Slot::Surface, Some(s.base));
            look.resolve();
            assert_eq!(
                (look.solid(), look.light()),
                (0xFF00_0000 | s.base, s.light)
            );
        }
        look.custom.set(Slot::Accent, Some(0xFF_F0_80));
        look.custom.set(Slot::RowHover, Some(0x12_34_56));
        look.custom.set(Slot::Header, Some(0x65_43_21));
        look.resolve();
        assert_eq!(look.text_on(), theme::TEXT_TITLE_L);
        assert_eq!(look.row_hover(), 0x1F12_3456);
        assert_eq!(look.header(), 0xFF65_4321);
    }

    #[test]
    fn a_saved_look_keeps_its_custom_colours() {
        let mut look = Look::default();
        look.accent = 3;
        look.custom.set(Slot::Accent, Some(0x01_02_03));
        look.custom.set(Slot::Surface, Some(0xFF_FF_FF));
        look.custom.set(Slot::Knob, Some(0x00_00_00));
        look.resolve();
        let (back, scale_set) = Look::from_json(&look.to_json(false));
        assert!(!scale_set);
        assert_eq!(back.accent, 3);
        assert!(back.custom == look.custom && back.pal == look.pal);
        assert!(!Look::default().to_json(false).contains("colors"));
    }

    #[test]
    fn a_malformed_saved_colour_is_ignored() {
        let shipped = Look::default();
        for colors in [
            "7",
            "null",
            r##"{"accent": 7, "text": "red", "knob": "#12345", "track": "#ééé", "nope": "#123456"}"##,
        ] {
            let (look, _) = Look::from_json(&format!(r#"{{"accent": 200, "colors": {colors}}}"#));
            assert!(look == shipped, "{colors}");
        }
    }

    #[test]
    fn a_typed_number_is_rounded_and_clamped() {
        assert_eq!(parse_number("47", 1.0, 1200.0, 0), Some(47.0));
        assert_eq!(parse_number(" 2.6 ", 1.0, 1200.0, 0), Some(3.0));
        assert_eq!(parse_number("0.056", 0.0, 0.2, 2), Some(0.06));
        assert_eq!(parse_number("99999", 1.0, 1200.0, 0), Some(1200.0));
        assert_eq!(parse_number("-4", 1.0, 1200.0, 0), Some(1.0));
        assert_eq!(parse_number("", 1.0, 1200.0, 0), None);
        assert_eq!(parse_number("1-2", 1.0, 1200.0, 0), None);
    }
}
