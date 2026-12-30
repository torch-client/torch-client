use crate::gui::focus;
use crate::gui::painter::Painter;
use crate::gui::render::{GuiInput, auto_gui_scale};
use crate::gui::widgets::{
    self, Button, FOOTER_GAP, FOOTER_W, HeaderFooter, Slider, WIDGET_HEIGHT, WIDGET_WIDTH_BIG,
    centered_row_x, centered_x,
};
use crate::gui::{GAMMA_MAX, GuiState, Screen, ScreenCtx, keybinds};
use crate::lang::Key;
use crate::text::LINE_HEIGHT;

mod tr {
    crate::gui::tooltip::keys! {
        title = "options.title",
        video_title = "options.videoTitle",
        video = "options.video",
        controls_title = "controls.title",
        controls = "options.controls",
        #[cfg(feature = "audio")]
        audio = "options.sounds",
        display_header = "options.video.display.header",
        quality_header = "options.video.quality.header",
        done = "gui.done",
        gui_scale = "options.guiScale",
        gui_scale_auto = "options.guiScale.auto",
        clouds = "options.renderClouds",
        particles = "options.particles",
        entity_shadows = "options.entityShadows",
        on = "options.on",
        off = "options.off",
        smooth_lighting = "options.ao",
        cutout_leaves = "options.cutoutLeaves",
        biome_blend = "options.biomeBlendRadius",
        max_framerate = "options.framerateLimit",
        unlimited = "options.framerateLimit.max",
        auto_jump = "options.autoJump",
        sprint_toggle = "options.key.toggle",
        sprint_hold = "options.key.hold",
        main_hand = "options.mainHand",
        main_hand_left = "options.mainHand.left",
        main_hand_right = "options.mainHand.right",
        #[cfg(feature = "skins")]
        cape = "options.modelPart.cape",
        #[cfg(feature = "skins")]
        jacket = "options.modelPart.jacket",
        #[cfg(feature = "skins")]
        left_sleeve = "options.modelPart.left_sleeve",
        #[cfg(feature = "skins")]
        right_sleeve = "options.modelPart.right_sleeve",
        #[cfg(feature = "skins")]
        hat = "options.modelPart.hat",
        chat_header = "options.chat.title",
        toast_advancement = "gui.advancements",
        fov = "options.fov",
        fov_normal = "options.fov.min",
        fov_quake_pro = "options.fov.max",
        brightness = "options.gamma",
        brightness_moody = "options.gamma.min",
        brightness_bright = "options.gamma.max",
        render_distance = "options.renderDistance",
        fov_effects = "options.fovEffectScale",
        screen_effects = "options.screenEffectScale",
        damage_tilt = "options.damageTiltStrength",
        hide_lightning_flashes = "options.hideLightningFlashes",
        inactivity_fps_limit = "options.inactivityFpsLimit",
        inactivity_afk = "options.inactivityFpsLimit.afk",
        inactivity_minimized = "options.inactivityFpsLimit.minimized",
        reset = "controls.reset",
        reset_all_keys = "controls.resetAll",
        mouse_settings = "options.mouse_settings",
        mouse_settings_title = "options.mouse_settings.title",
        sensitivity = "options.sensitivity",
        sensitivity_min = "options.sensitivity.min",
        sensitivity_max = "options.sensitivity.max",
        mouse_wheel_sensitivity = "options.mouseWheelSensitivity",
        discrete_mouse_scroll = "options.discrete_mouse_scroll",
        invert_mouse_x = "options.invertMouseX",
        invert_mouse_y = "options.invertMouseY",
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        fullscreen = "options.fullscreen",
    }
}

pub(in crate::gui) fn generic_value(caption: &str, value: &str) -> String {
    crate::gui::tooltip::translate(
        "options.generic_value",
        &[caption.to_owned(), value.to_owned()],
    )
}

pub(in crate::gui) fn percent_value(caption: &str, value: i32) -> String {
    crate::gui::tooltip::translate(
        "options.percent_value",
        &[caption.to_owned(), value.to_string()],
    )
}

fn chunks(n: impl std::fmt::Display) -> String {
    crate::gui::tooltip::translate("options.chunks", &[n.to_string()])
}

#[cfg(feature = "audio")]
const AUDIO_TITLE: Key = Key::of("options_screen.audio_title");

const GAME_TITLE: Key = Key::of("options_screen.game_title");
const GAME: Key = Key::of("options_screen.game");

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const STORAGE_HEADER: Key = Key::of("options_screen.storage_header");
#[cfg(feature = "asset_download")]
const CLEAR_ASSETS: Key = Key::of("options_screen.clear_assets");

#[cfg(feature = "asset_download")]
const CLEAR_ASSETS_TITLE: Key = Key::of("options_screen.clear_assets.title");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const CLEAR_ASSETS_MESSAGE: Key = Key::of("options_screen.clear_assets.message_web");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const CLEAR_ASSETS_WARNING: Key = Key::of("options_screen.clear_assets.warning_web");
#[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
const CLEAR_ASSETS_MESSAGE: Key = Key::of("options_screen.clear_assets.message");
#[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
const CLEAR_ASSETS_WARNING: Key = Key::of("options_screen.clear_assets.warning");
#[cfg(feature = "asset_download")]
const CLEAR_ASSETS_YES: Key = Key::of("options_screen.clear_assets.yes");
#[cfg(feature = "asset_download")]
const CLEAR_ASSETS_NO: Key = Key::of("options_screen.clear_assets.no");

#[cfg(feature = "builtin_shaders")]
const SHADER_QUALITY: Key = Key::of("options_screen.shader_quality");

#[cfg(feature = "builtin_shaders")]
const SHADERS: Key = Key::of("options_screen.shaders");

#[cfg(feature = "builtin_shaders")]
const PLAYER_SHADOWS: Key = Key::of("options_screen.player_shadows");

const ANTIALIASING: Key = Key::of("options_screen.antialiasing");
#[cfg(feature = "shader_support")]
const ANTIALIASING_TOOLTIP: [Key; 2] = [
    Key::of("options_screen.antialiasing.tip_1"),
    Key::of("options_screen.antialiasing.tip_2"),
];

const MENU_BLUR: Key = Key::of("options_screen.menu_blur");

#[cfg(feature = "post_effects")]
const POST_EFFECTS: Key = Key::of("options_screen.post_effects");

#[cfg(feature = "animated_textures")]
const ANIMATED_TEXTURES: Key = Key::of("options_screen.animated_textures");

#[cfg(feature = "animated_textures")]
const ANIMATED_ITEMS: Key = Key::of("options_screen.animated_items");

const LIGHTING_ENGINE: Key = Key::of("options_screen.lighting_engine");
const VSYNC: Key = Key::of("options_screen.vsync");

#[cfg(feature = "hud_editor")]
const FPS_COUNTER: Key = Key::of("options_screen.fps_counter");

const TERRAIN_CULLING: Key = Key::of("options_screen.terrain_culling");
const TERRAIN_CULLING_AUTO: Key = Key::of("options_screen.terrain_culling.auto");
const TERRAIN_CULLING_GPU: Key = Key::of("options_screen.terrain_culling.gpu");
const TERRAIN_CULLING_CPU: Key = Key::of("options_screen.terrain_culling.cpu");

#[cfg(feature = "mobile_ui")]
const TOUCH_MOVEMENT: Key = Key::of("options_screen.touch_movement");

#[cfg(feature = "mobile_ui")]
const TOUCH_SNEAK: Key = Key::of("options_screen.touch_sneak");

#[cfg(feature = "mobile_ui")]
const TOUCH_AIM: Key = Key::of("options_screen.touch_aim");

#[cfg(all(feature = "mobile_ui", target_os = "android"))]
const KEYBOARD_SUGGESTIONS: Key = Key::of("options_screen.keyboard_suggestions");

#[cfg(all(feature = "mobile_ui", target_os = "android"))]
const DETECT_MOUSE: Key = Key::of("options_screen.detect_mouse");

#[cfg(all(feature = "mobile_ui", target_os = "android"))]
const MOUSE_HIDES_CONTROLS: Key = Key::of("options_screen.mouse_hides_controls");

#[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
const BEDROCK_RETRY: Key = Key::of("options_screen.bedrock.retry");

#[cfg(feature = "mobile_ui")]
const EDIT_CONTROL_LAYOUT: Key = Key::of("options_screen.edit_control_layout");

const RESET_VIDEO: Key = Key::of("options_screen.reset_video");

const RESET_GAME: Key = Key::of("options_screen.reset_game");

#[cfg(feature = "benchmark_feature")]
const BENCHMARK: Key = Key::of("options_screen.benchmark");
#[cfg(feature = "benchmark_feature")]
const BENCHMARK_IN_WORLD: Key = Key::of("options_screen.benchmark.in_world");
#[cfg(all(feature = "benchmark_feature", feature = "shader_support"))]
const BENCHMARK_SHADER_PACK: Key = Key::of("options_screen.benchmark.shader_pack");

const RESET_ALL: Key = Key::of("options_screen.reset_all");
const RESET_ALL_TITLE: Key = Key::of("options_screen.reset_all.title");
const RESET_ALL_MESSAGE: Key = Key::of("options_screen.reset_all.message");
const RESET_ALL_YES: Key = Key::of("options_screen.reset_all.yes");

const MANAGE_STORAGE: Key = Key::of("options_screen.manage_storage");
const MANAGE_STORAGE_TITLE: Key = Key::of("options_screen.manage_storage.title");
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const OPEN_CLIENT_FOLDER: Key = Key::of("options_screen.open_client_folder");
#[cfg(feature = "asset_download")]
const CHECK_ASSETS: Key = Key::of("options_screen.check_assets");
#[cfg(feature = "asset_download")]
const NOTHING_MISSING: Key = Key::of("options_screen.nothing_missing");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const EXPORT_DATA: Key = Key::of("options_screen.export_data");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const EXPORT_FILE: &str = "torch-client-data.zip";
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const EXPORT_ASSETS: Key = Key::of("options_screen.export_assets");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const IMPORT_ASSETS: Key = Key::of("options_screen.import_assets");
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const EXPORT_TOOLTIP: [Key; 5] = [
    Key::of("options_screen.export_data.tip_1"),
    Key::of("options_screen.export_data.tip_2"),
    Key::of("options_screen.export_data.tip_3"),
    Key::of("options_screen.export_data.tip_4"),
    Key::of("options_screen.export_data.tip_5"),
];
#[cfg(self_update)]
const ENABLE_SELF_UPDATE: Key = Key::of("options_screen.enable_self_update");
#[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
const RESET_UPDATE_CHECKER: Key = Key::of("options_screen.reset_update_checker");
#[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
const UPDATE_CHECKER_RESET: Key = Key::of("options_screen.update_checker_reset");

const SPRINT_MODE: Key = Key::of("options_screen.sprint_mode");

const DOUBLE_TAP_SPRINT: Key = Key::of("options_screen.double_tap_sprint");

const ALWAYS_OP_ITEMS: Key = Key::of("options_screen.always_op_items");

#[cfg(not(target_arch = "wasm32"))]
const LOG_EVERYTHING: Key = Key::of("options_screen.log_everything");

#[cfg(feature = "skins")]
const SKIN_HEADER: Key = Key::of("options_screen.skin_header");

#[cfg(feature = "skins")]
fn skin_part_labels() -> [&'static str; 7] {
    [
        tr::cape(),
        tr::jacket(),
        tr::left_sleeve(),
        tr::right_sleeve(),
        crate::lang::tr!("options_screen.skin.left_pants_leg"),
        crate::lang::tr!("options_screen.skin.right_pants_leg"),
        tr::hat(),
    ]
}

const SIGNED_CHAT: Key = Key::of("options_screen.signed_chat");

const TOAST_HEADER: Key = Key::of("options_screen.toast_header");

const TOAST_RECIPE: Key = Key::of("options_screen.toast_recipe");
const TOAST_SYSTEM: Key = Key::of("options_screen.toast_system");

const SIGNED_CHAT_UNAVAILABLE: Key = Key::of("options_screen.signed_chat.unavailable");

const FOV_MIN: i32 = 30;
const FOV_MAX: i32 = 110;

const FOV_EFFECTS_MAX: i32 = 100;

const SCREEN_EFFECTS_MAX: i32 = 100;

const DAMAGE_TILT_MAX: i32 = 100;

pub(crate) const RENDER_DISTANCE_MIN: i32 = 2;
pub(crate) const RENDER_DISTANCE_MAX: i32 = 32;

pub(in crate::gui) const LAYOUT: HeaderFooter =
    HeaderFooter::new(HeaderFooter::DEFAULT_H, HeaderFooter::DEFAULT_H);

const GUI_SCALE_SLIDER_ID: u32 = 1;

const FOV_SLIDER_ID: u32 = 2;

const RENDER_DISTANCE_SLIDER_ID: u32 = 3;

const BRIGHTNESS_SLIDER_ID: u32 = 4;

const TOAST_TIME_SLIDER_ID: u32 = 5;

const FOV_EFFECTS_SLIDER_ID: u32 = 6;

#[cfg(feature = "audio")]
const VOLUME_SLIDER_ID_BASE: u32 = 7;

const SCREEN_EFFECTS_SLIDER_ID: u32 = 30;

const MAX_FRAMERATE_SLIDER_ID: u32 = 31;

const CHUNK_FADE_SLIDER_ID: u32 = 38;

const FRAMERATE_STEP: u32 = 10;

const ROW_SPACING: f32 = 4.0;

fn menu_content_h(entries: usize) -> f32 {
    let rows = entries.div_ceil(2) as f32;
    rows * WIDGET_HEIGHT + (rows - 1.0) * ROW_SPACING
}

pub(in crate::gui) const ROW_H: f32 = 25.0;

pub(in crate::gui) const ROW_INSET: f32 = 2.0;

pub(in crate::gui) const GRID_LEFT_OFFSET: f32 = 155.0;

pub(in crate::gui) const COLUMN_STEP: f32 = 160.0;

pub(in crate::gui) const COLUMN_W: f32 = 150.0;

pub(in crate::gui) const BIG_W: f32 = 310.0;

const HEADER_PAD_TOP: f32 = 2.0 * LINE_HEIGHT;

const HEADER_H: f32 = LINE_HEIGHT + 4.0;

const Y_DISPLAY_HEADER: f32 = 0.0;
const Y_DISPLAY_TOP_ROW: f32 = Y_DISPLAY_HEADER + HEADER_H;
const DISPLAY_TOP_ROW_H: f32 = if cfg!(any(feature = "shader_support", not(target_arch = "wasm32")))
{
    ROW_H
} else {
    0.0
};
const Y_DISPLAY_ROW_0: f32 = Y_DISPLAY_TOP_ROW + DISPLAY_TOP_ROW_H;
const Y_DISPLAY_ROW_1: f32 = Y_DISPLAY_ROW_0 + ROW_H;
const Y_DISPLAY_ROW_2: f32 = Y_DISPLAY_ROW_1 + ROW_H;
const Y_DISPLAY_ROW_3: f32 = Y_DISPLAY_ROW_2 + ROW_H;
const Y_DISPLAY_ROW_4: f32 = Y_DISPLAY_ROW_3 + ROW_H;
const Y_DISPLAY_ROW_5: f32 = Y_DISPLAY_ROW_4 + ROW_H;
const Y_QUALITY_HEADER: f32 = Y_DISPLAY_ROW_5 + ROW_H;
const Y_QUALITY_ROW_0: f32 = Y_QUALITY_HEADER + HEADER_PAD_TOP + HEADER_H;
const Y_QUALITY_ROW_1: f32 = Y_QUALITY_ROW_0 + ROW_H;
const Y_QUALITY_ROW_2: f32 = Y_QUALITY_ROW_1 + ROW_H;
const Y_QUALITY_ROW_3: f32 = Y_QUALITY_ROW_2 + ROW_H;
#[cfg(feature = "builtin_shaders")]
const Y_QUALITY_ROW_4: f32 = Y_QUALITY_ROW_3 + ROW_H;

#[cfg(feature = "builtin_shaders")]
const Y_ABOVE_LEAVES_ROW: f32 = Y_QUALITY_ROW_4;
#[cfg(not(feature = "builtin_shaders"))]
const Y_ABOVE_LEAVES_ROW: f32 = Y_QUALITY_ROW_3;

const Y_LEAVES_ROW: f32 = Y_ABOVE_LEAVES_ROW + ROW_H;

const Y_CHUNK_FADE_ROW: f32 = Y_LEAVES_ROW + ROW_H;

#[cfg(all(feature = "render_lod", not(feature = "builtin_shaders")))]
const Y_CLOUDS_ROW: f32 = Y_QUALITY_ROW_2;
#[cfg(all(feature = "render_lod", feature = "builtin_shaders"))]
const Y_CLOUDS_ROW: f32 = Y_CHUNK_FADE_ROW + ROW_H;

#[cfg(not(any(feature = "render_lod", feature = "builtin_shaders")))]
const BIOME_BLEND_CELL: (f32, f32) = (1.0, Y_QUALITY_ROW_2);
#[cfg(any(feature = "render_lod", feature = "builtin_shaders"))]
const BIOME_BLEND_CELL: (f32, f32) = (0.0, Y_CHUNK_FADE_ROW + ROW_H);

#[cfg(not(any(feature = "render_lod", feature = "builtin_shaders")))]
const Y_QUALITY_GRID_LAST: f32 = Y_CHUNK_FADE_ROW;
#[cfg(any(feature = "render_lod", feature = "builtin_shaders"))]
const Y_QUALITY_GRID_LAST: f32 = BIOME_BLEND_CELL.1;

#[cfg(any(feature = "post_effects", feature = "animated_textures"))]
const fn own_toggle_cell(n: usize) -> (f32, f32) {
    let n = match (cfg!(target_arch = "wasm32"), n) {
        (true, 0) => return (1.0, Y_CHUNK_FADE_ROW),
        (true, n) => n - 1,
        (false, n) => n,
    };
    (
        (n % 2) as f32,
        Y_QUALITY_GRID_LAST + (n / 2 + 1) as f32 * ROW_H,
    )
}

#[cfg(feature = "post_effects")]
const POST_EFFECTS_CELL: (f32, f32) = own_toggle_cell(0);
#[cfg(feature = "animated_textures")]
const ANIMATED_TEXTURES_CELL: (f32, f32) = own_toggle_cell(cfg!(feature = "post_effects") as usize);
#[cfg(feature = "animated_textures")]
const ANIMATED_ITEMS_CELL: (f32, f32) =
    own_toggle_cell(cfg!(feature = "post_effects") as usize + 1);

const OWN_TOGGLE_ROWS: usize = {
    let toggles =
        cfg!(feature = "post_effects") as usize + 2 * cfg!(feature = "animated_textures") as usize;
    toggles
        .saturating_sub(cfg!(target_arch = "wasm32") as usize)
        .div_ceil(2)
};

const Y_TOGGLES_LAST: f32 = Y_QUALITY_GRID_LAST + OWN_TOGGLE_ROWS as f32 * ROW_H;

#[cfg(feature = "render_scale")]
const Y_RENDER_SCALE_ROW: f32 = Y_TOGGLES_LAST + ROW_H;

#[cfg(feature = "render_scale")]
const Y_QUALITY_LAST: f32 = Y_RENDER_SCALE_ROW;
#[cfg(not(feature = "render_scale"))]
const Y_QUALITY_LAST: f32 = Y_TOGGLES_LAST;

const Y_RESET_ROW: f32 = Y_QUALITY_LAST + ROW_H;

const VIDEO_CONTENT_H: f32 = Y_RESET_ROW + ROW_H;

const LIST_PAD_BOTTOM: f32 = 4.0;

const VIDEO_LIST_H: f32 = VIDEO_CONTENT_H + LIST_PAD_BOTTOM;

pub(in crate::gui) const SCROLLBAR_W: f32 = 6.0;

const SCROLLBAR_MIN_H: f32 = 32.0;

const SCROLLBAR_MAX_SLACK: f32 = 8.0;

pub(in crate::gui) const SCROLLBAR_GAP: f32 = SCROLLBAR_W + 2.0;

const SCROLL_RATE: f32 = ROW_H / 2.0;

#[cfg(feature = "mobile_ui")]
const SCROLLBAR_TOUCH_PAD: f32 = 8.0;
#[cfg(not(feature = "mobile_ui"))]
const SCROLLBAR_TOUCH_PAD: f32 = 0.0;

fn scroller_height(list_h: f32, content_h: f32) -> f32 {
    let h = list_h * list_h / content_h.max(1.0);
    h.min(list_h - SCROLLBAR_MAX_SLACK).max(SCROLLBAR_MIN_H)
}

fn scroller_y(scroll: f32, max_scroll: f32, list_y: f32, list_h: f32, scroller_h: f32) -> f32 {
    if max_scroll <= 0.0 {
        return list_y;
    }
    list_y + (scroll * (list_h - scroller_h) / max_scroll).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn scroll_input(
    scroll: &mut f32,
    drag: &mut Option<f32>,
    ctx: &ScreenCtx,
    left: f32,
    row_w: f32,
    list_y: f32,
    list_h: f32,
    content_h: f32,
) {
    scroll_input_in(
        scroll,
        drag,
        ctx,
        left,
        row_w,
        (0.0, ctx.vw),
        list_y,
        list_h,
        content_h,
    );
}

#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn scroll_input_in(
    scroll: &mut f32,
    drag: &mut Option<f32>,
    ctx: &ScreenCtx,
    left: f32,
    row_w: f32,
    (list_x, list_w): (f32, f32),
    list_y: f32,
    list_h: f32,
    content_h: f32,
) {
    let max_scroll = (content_h - list_h).max(0.0);
    if max_scroll <= 0.0 {
        *scroll = 0.0;
        *drag = None;
        return;
    }

    if ctx.input.scroll != 0.0 && ctx.hovering(list_x, list_y, list_w, list_h) {
        *scroll -= ctx.input.scroll * SCROLL_RATE;
    }

    let scroller_h = scroller_height(list_h, content_h);
    let bar_x = left + row_w + SCROLLBAR_GAP;
    let over_bar = ctx.hovering(
        bar_x - SCROLLBAR_TOUCH_PAD,
        list_y,
        SCROLLBAR_W + 2.0 * SCROLLBAR_TOUCH_PAD,
        list_h,
    );

    #[cfg(feature = "mobile_ui")]
    content_drag_in(
        scroll, ctx, list_x, list_y, list_w, list_h, over_bar, max_scroll,
    );

    if !ctx.input.left_down || ctx.input.left_release {
        *drag = None;
    } else if ctx.input.left_click && over_bar {
        *drag = ctx.mouse().map(|m| m.y);
    } else if let (Some(previous), Some(m)) = (*drag, ctx.mouse()) {
        if m.y < list_y {
            *scroll = 0.0;
        } else if m.y > list_y + list_h {
            *scroll = max_scroll;
        } else {
            let per_unit = (max_scroll / (list_h - scroller_h)).max(1.0);
            *scroll += (m.y - previous) * per_unit;
        }
        *drag = Some(m.y);
    }

    *scroll = scroll.clamp(0.0, max_scroll);
}

pub(in crate::gui) fn masked_input(
    ctx: &ScreenCtx,
    rect: (f32, f32, f32, f32),
    dragging: bool,
) -> GuiInput {
    mask_input(ctx, rect, dragging, true)
}

pub(in crate::gui) fn mask_input(
    ctx: &ScreenCtx,
    rect: (f32, f32, f32, f32),
    dragging: bool,
    keep_slider_drag: bool,
) -> GuiInput {
    let (x, y, w, h) = rect;
    let over = ctx.hovering(x, y, w, h);
    let mut input = ctx.input.clone();
    if dragging || (!over && !(keep_slider_drag && widgets::slider_dragging())) {
        input.mouse = None;
    }
    if dragging || !over {
        input.left_click = false;
    }
    input
}

pub(in crate::gui) fn scroll_masked(
    scroll: &mut f32,
    drag: &mut Option<f32>,
    ctx: &ScreenCtx,
    left: f32,
    row_w: f32,
    rect: (f32, f32, f32, f32),
    content_h: f32,
) -> GuiInput {
    scroll_input_in(
        scroll,
        drag,
        ctx,
        left,
        row_w,
        (rect.0, rect.2),
        rect.1,
        rect.3,
        content_h,
    );
    masked_input(ctx, rect, drag.is_some())
}

#[cfg_attr(not(any(feature = "shader_support", resource_packs)), allow(dead_code))]
pub(in crate::gui) fn row_visible(y: f32, row_h: f32, list_y: f32, list_h: f32) -> bool {
    y + row_h >= list_y && y <= list_y + list_h
}

#[cfg(feature = "mobile_ui")]
#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn content_drag_in(
    scroll: &mut f32,
    ctx: &ScreenCtx,
    list_x: f32,
    list_y: f32,
    list_w: f32,
    list_h: f32,
    over_bar: bool,
    max_scroll: f32,
) {
    use crate::gui::widgets::touch_tap;
    use std::sync::atomic::{AtomicU32, Ordering};

    const DRAG_THRESHOLD: f32 = 4.0;
    const NO_OWNER: u32 = u32::MAX;

    static OWNER: AtomicU32 = AtomicU32::new(NO_OWNER);
    static LAST_Y: AtomicU32 = AtomicU32::new(0);
    static START_Y: AtomicU32 = AtomicU32::new(0);

    let Some(m) = ctx.mouse() else {
        OWNER.store(NO_OWNER, Ordering::Relaxed);
        return;
    };

    if !ctx.input.left_down || ctx.input.left_release {
        OWNER.store(NO_OWNER, Ordering::Relaxed);
        return;
    }

    let me = list_x.to_bits();
    if ctx.input.left_click {
        if ctx.hovering(list_x, list_y, list_w, list_h) && !over_bar {
            OWNER.store(me, Ordering::Relaxed);
            LAST_Y.store(m.y.to_bits(), Ordering::Relaxed);
            START_Y.store(m.y.to_bits(), Ordering::Relaxed);
        } else if OWNER.load(Ordering::Relaxed) == me {
            OWNER.store(NO_OWNER, Ordering::Relaxed);
        }
        return;
    }

    if OWNER.load(Ordering::Relaxed) != me {
        return;
    }
    let start = f32::from_bits(START_Y.load(Ordering::Relaxed));
    let last = f32::from_bits(LAST_Y.load(Ordering::Relaxed));
    LAST_Y.store(m.y.to_bits(), Ordering::Relaxed);
    if (m.y - start).abs() < DRAG_THRESHOLD && !touch_tap::scrolled() {
        return;
    }
    touch_tap::mark_scrolled();
    *scroll = (*scroll - (m.y - last)).clamp(0.0, max_scroll);
}

pub(in crate::gui) fn draw_scrollbar(
    p: &mut Painter,
    scroll: f32,
    left: f32,
    row_w: f32,
    list_y: f32,
    list_h: f32,
    content_h: f32,
) {
    let max_scroll = content_h - list_h;
    if max_scroll <= 0.0 {
        return;
    }
    let x = left + row_w + SCROLLBAR_GAP;
    let scroller_h = scroller_height(list_h, content_h);
    p.sprite("widget/scroller_background", x, list_y, SCROLLBAR_W, list_h);
    p.sprite(
        "widget/scroller",
        x,
        scroller_y(scroll, max_scroll, list_y, list_h, scroller_h).floor(),
        SCROLLBAR_W,
        scroller_h,
    );
}

const Y_GAME_ROW_0: f32 = 0.0;
const Y_GAME_ROW_1: f32 = Y_GAME_ROW_0 + ROW_H;
const Y_GAME_ROW_2: f32 = Y_GAME_ROW_1 + ROW_H;
const Y_CHAT_HEADER: f32 = Y_GAME_ROW_2 + ROW_H;
const Y_CHAT_ROW_0: f32 = Y_CHAT_HEADER + HEADER_PAD_TOP + HEADER_H;
const Y_TOAST_HEADER: f32 = Y_CHAT_ROW_0 + ROW_H;
const Y_TOAST_ROW_0: f32 = Y_TOAST_HEADER + HEADER_PAD_TOP + HEADER_H;
const Y_TOAST_ROW_1: f32 = Y_TOAST_ROW_0 + ROW_H;

#[cfg(feature = "skins")]
const Y_SKIN_HEADER: f32 = Y_TOAST_ROW_1 + ROW_H;
#[cfg(feature = "skins")]
const Y_SKIN_ROW_0: f32 = Y_SKIN_HEADER + HEADER_PAD_TOP + HEADER_H;
#[cfg(feature = "skins")]
const Y_SKIN_ROW_1: f32 = Y_SKIN_ROW_0 + ROW_H;
#[cfg(feature = "skins")]
const Y_SKIN_ROW_2: f32 = Y_SKIN_ROW_1 + ROW_H;
#[cfg(feature = "skins")]
const Y_SKIN_ROW_3: f32 = Y_SKIN_ROW_2 + ROW_H;

#[cfg(feature = "skins")]
const Y_GAME_LAST_GROUP_ROW: f32 = Y_SKIN_ROW_3;
#[cfg(not(feature = "skins"))]
const Y_GAME_LAST_GROUP_ROW: f32 = Y_TOAST_ROW_1;

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const Y_STORAGE_HEADER: f32 = Y_GAME_LAST_GROUP_ROW + ROW_H;
#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const Y_STORAGE_ROW_0: f32 = Y_STORAGE_HEADER + HEADER_PAD_TOP + HEADER_H;

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
const Y_GAME_AFTER_GROUPS: f32 = Y_STORAGE_ROW_0 + ROW_H;
#[cfg(not(all(target_arch = "wasm32", feature = "asset_download")))]
const Y_GAME_AFTER_GROUPS: f32 = Y_GAME_LAST_GROUP_ROW + ROW_H;

#[cfg(feature = "benchmark_feature")]
const Y_GAME_BENCHMARK_ROW: f32 = Y_GAME_AFTER_GROUPS;

#[cfg(feature = "benchmark_feature")]
const Y_GAME_RESET_ROW: f32 = Y_GAME_BENCHMARK_ROW + ROW_H;
#[cfg(not(feature = "benchmark_feature"))]
const Y_GAME_RESET_ROW: f32 = Y_GAME_AFTER_GROUPS;

const GAME_CONTENT_H: f32 = Y_GAME_RESET_ROW + ROW_H;

const GAME_LIST_H: f32 = GAME_CONTENT_H + LIST_PAD_BOTTOM;

#[cfg(feature = "audio")]
const Y_AUDIO_MASTER: f32 = 0.0;
#[cfg(feature = "audio")]
const Y_AUDIO_ROW_0: f32 = Y_AUDIO_MASTER + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_ROW_1: f32 = Y_AUDIO_ROW_0 + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_ROW_2: f32 = Y_AUDIO_ROW_1 + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_ROW_3: f32 = Y_AUDIO_ROW_2 + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_ROW_4: f32 = Y_AUDIO_ROW_3 + ROW_H;

#[cfg(feature = "audio")]
const Y_AUDIO_DEVICE: f32 = Y_AUDIO_ROW_4 + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_SUBTITLES: f32 = Y_AUDIO_DEVICE + ROW_H;
#[cfg(feature = "audio")]
const Y_AUDIO_MUSIC: f32 = Y_AUDIO_SUBTITLES + ROW_H;

#[cfg(feature = "audio")]
const AUDIO_CONTENT_H: f32 = Y_AUDIO_MUSIC + ROW_H;

#[cfg(feature = "audio")]
const AUDIO_LIST_H: f32 = AUDIO_CONTENT_H + LIST_PAD_BOTTOM;

fn fov_label(value: i32) -> String {
    match value {
        70 => generic_value(tr::fov(), tr::fov_normal()),
        FOV_MAX => generic_value(tr::fov(), tr::fov_quake_pro()),
        v => generic_value(tr::fov(), &v.to_string()),
    }
}

fn percent_or_off(caption: &str, value: i32) -> String {
    if value == 0 {
        generic_value(caption, tr::off())
    } else {
        percent_value(caption, value)
    }
}

fn render_distance_label(value: i32) -> String {
    generic_value(tr::render_distance(), &chunks(value))
}

#[cfg(feature = "render_lod")]
const LOD_OPTIONS: Key = Key::of("options_screen.lod.options");
#[cfg(feature = "render_lod")]
const LOD: Key = Key::of("options_screen.lod.enabled");
#[cfg(feature = "render_lod")]
const LOD_CHUNKS: Key = Key::of("options_screen.lod.chunks");
#[cfg(feature = "render_lod")]
const LOD_CACHE_CHUNKS: Key = Key::of("options_screen.lod.cache_chunks");
#[cfg(all(feature = "render_lod", not(target_arch = "wasm32")))]
const LOD_SAVE: Key = Key::of("options_screen.lod.save");
#[cfg(feature = "render_lod")]
const LOD_CACHE_CHUNKS_SLIDER_ID: u32 = 40;
#[cfg(feature = "render_lod")]
const LOD_DETAIL: Key = Key::of("options_screen.lod.detail");
#[cfg(feature = "render_lod")]
const LOD_DETAIL_SLIDER_ID: u32 = 41;
#[cfg(seed_lod)]
const LOD_SEED_CHUNKS: Key = Key::of("options_screen.lod.seed_chunks");
#[cfg(seed_lod)]
const LOD_SEED_CHUNKS_SLIDER_ID: u32 = 39;

#[cfg(feature = "render_lod")]
const LOD_CHUNKS_SLIDER_ID: u32 = 32;

const DAMAGE_TILT_SLIDER_ID: u32 = 34;

#[cfg(feature = "render_scale")]
const RENDER_SCALE: Key = Key::of("options_screen.render_scale");

#[cfg(feature = "render_scale")]
const UPSCALING: Key = Key::of("options_screen.upscaling");
#[cfg(feature = "render_scale")]
const UPSCALING_PIXELATED: Key = Key::of("options_screen.upscaling.pixelated");
#[cfg(feature = "render_scale")]
const UPSCALING_SMOOTH: Key = Key::of("options_screen.upscaling.smooth");
#[cfg(feature = "render_scale")]
const UPSCALING_FSR: Key = Key::of("options_screen.upscaling.fsr");

#[cfg(feature = "render_scale")]
const RENDER_SCALE_SLIDER_ID: u32 = 35;

#[cfg(feature = "render_scale")]
fn render_scale_label(step: i32) -> String {
    let percent = crate::gui::render_scale_percent(step.max(0) as u32);
    percent_value(RENDER_SCALE.get(), percent as i32)
}

fn brightness_label(value: i32) -> String {
    match value {
        0 => generic_value(tr::brightness(), tr::brightness_moody()),
        100 => generic_value(tr::brightness(), tr::brightness_bright()),
        v => percent_value(tr::brightness(), v),
    }
}

fn chunk_fade_label(value: i32) -> String {
    if value <= 0 {
        crate::gui::tooltip::translate("options.chunkFade.none", &[])
    } else {
        let seconds = format!("{:.2}", f64::from(value) / 20.0);
        crate::gui::tooltip::translate("options.chunkFade.seconds", &[seconds])
    }
}

fn toast_time_label(value: i32) -> String {
    crate::lang::trf!(
        "options_screen.toast_time",
        format_args!("{}.{}", value / 10, value % 10)
    )
}

fn max_framerate_label(fps: u32) -> String {
    if fps >= crate::gui::MAX_FPS_UNLIMITED {
        generic_value(tr::max_framerate(), tr::unlimited())
    } else {
        let value = crate::gui::tooltip::translate("options.framerate", &[fps.to_string()]);
        generic_value(tr::max_framerate(), &value)
    }
}

fn gui_scale_label(value: i32) -> String {
    if value == 0 {
        generic_value(tr::gui_scale(), tr::gui_scale_auto())
    } else {
        generic_value(tr::gui_scale(), &value.to_string())
    }
}

pub(in crate::gui) fn toggle(
    p: &mut Painter,
    ctx: &ScreenCtx,
    x: f32,
    y: f32,
    label: &str,
    value: &mut bool,
) -> bool {
    let caption = generic_value(label, if *value { tr::on() } else { tr::off() });

    if !Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &caption).draw(p, ctx) {
        return false;
    }

    *value = !*value;
    true
}

#[cfg(feature = "hud_editor")]
fn hud_toggle(
    p: &mut Painter,
    ctx: &ScreenCtx,
    state: &mut GuiState,
    (x, y): (f32, f32),
    label: &str,
    id: crate::gui::hud_layout::ElementId,
) {
    let layout = &mut state.hud_state.layout;
    let mut on = layout.get(id).visibility == crate::gui::hud_layout::Visibility::Shown;
    if toggle(p, ctx, x, y, label, &mut on) {
        layout.set_shown(id, on);
        layout.save();
    }
}

macro_rules! opt_toggle {
    ($p:ident, $ctx:ident, $state:ident; $x:expr, $y:expr, $label:expr, $field:ident) => {
        if toggle($p, $ctx, $x, $y, $label, &mut $state.options.$field) {
            crate::gui::save_options(&$state.options);
        }
    };
}

macro_rules! opt_slider {
    ($p:ident, $ctx:ident, $state:ident; $x:expr, $y:expr, $id:expr, $field:ident, $min:expr, $max:expr, $label:expr) => {
        let slider = Slider {
            id: $id,
            x: $x,
            y: $y,
            w: COLUMN_W,
            h: WIDGET_HEIGHT,
            min: $min,
            max: $max,
            value: $state.options.$field as i32,
            label: $label,
        };
        if slider.draw_into($p, $ctx, &mut $state.options.$field) {
            crate::gui::save_options(&$state.options);
        }
    };
}

#[cfg(feature = "mobile_ui")]
pub(crate) fn corner_covers_list(
    screen: Screen,
    vw: f32,
    vh: f32,
    right_of: f32,
    bottom: f32,
) -> bool {
    let list = match screen {
        Screen::VideoSettings | Screen::Controls | Screen::MouseSettings | Screen::GameSettings => {
            true
        }
        #[cfg(feature = "audio")]
        Screen::AudioSettings => true,
        #[cfg(feature = "gamepad")]
        Screen::GamepadSettings => true,
        #[cfg(all(feature = "mobile_ui", target_os = "android"))]
        Screen::GyroSettings => true,
        _ => false,
    };
    let (_, list_y, _, _) = LAYOUT.content_rect(vw, vh);
    list && bottom > list_y && right_of < vw / 2.0 - GRID_LEFT_OFFSET + BIG_W
}

pub(in crate::gui) fn draw_title(p: &mut Painter, ctx: &ScreenCtx, title: &str) {
    p.text_centered(title, ctx.vw / 2.0, LAYOUT.title_y(), 0xFFFFFF, true);
}

pub(in crate::gui) fn draw_done(p: &mut Painter, ctx: &ScreenCtx) -> bool {
    Button::new(
        centered_x(ctx.vw),
        LAYOUT.footer_y(ctx.vh),
        WIDGET_WIDTH_BIG,
        WIDGET_HEIGHT,
        tr::done(),
    )
    .draw(p, ctx)
}

const VIDEO_KEYS: &[&str] = &[
    "guiScale",
    "fov",
    "fovEffectScale",
    "screenEffectScale",
    "damageTiltStrength",
    "hideLightningFlashes",
    "renderClouds",
    "particles",
    "renderDistance",
    "gamma",
    "antialiasing",
    "menuBlur",
    #[cfg(feature = "post_effects")]
    "postEffects",
    #[cfg(feature = "animated_textures")]
    crate::gui::ANIMATED_TEXTURES_KEY,
    #[cfg(feature = "animated_textures")]
    crate::gui::ANIMATED_ITEMS_KEY,
    crate::gui::RENDER_SCALE_KEY,
    crate::gui::UPSCALING_KEY,
    "ao",
    "lightingEnabled",
    "cutoutLeaves",
    "biomeBlend",
    crate::gui::CHUNK_FADE_KEY,
    "maxFps",
    "vsync",
    "inactivityFpsLimit",
    "terrainCulling",
    "shaders",
    "shaderQuality",
    "playerShadows",
    "entityShadows",
    #[cfg(feature = "render_lod")]
    "lodEnabled",
    #[cfg(feature = "render_lod")]
    "lodChunks",
    #[cfg(feature = "render_lod")]
    "lodCacheChunks",
    #[cfg(feature = "render_lod")]
    "lodSave",
    #[cfg(feature = "render_lod")]
    "lodDetail",
    #[cfg(feature = "render_lod")]
    "lodSeedChunks",
];

const GAME_KEYS: &[&str] = &[
    "autoJump",
    "toggleSprint",
    "doubleTapSprint",
    "mainHand",
    "allowSignedChat",
    "alwaysShowOpItems",
    "logEverything",
    "toastAdvancement",
    "toastRecipe",
    "toastSystem",
    "toastDisplayTime",
];

fn reset_video_options(o: &mut crate::gui::GuiOptions) {
    crate::gui::reset_options(o, |key| VIDEO_KEYS.contains(&key));
}

#[cfg(feature = "hud_editor")]
fn reset_hud_toggles(state: &mut GuiState) {
    use crate::gui::hud_layout::{ElementId, Visibility};
    let layout = &mut state.hud_state.layout;
    for id in [ElementId::Fps, ElementId::Coords] {
        layout.set_shown(id, id.default_visibility() == Visibility::Shown);
    }
    layout.save();
}

fn reset_game_options(o: &mut crate::gui::GuiOptions) {
    crate::gui::reset_options(o, |key| {
        GAME_KEYS.contains(&key) || key.starts_with("modelPart_")
    });
}

#[cfg(feature = "mobile_ui")]
#[allow(clippy::too_many_arguments)]
fn resettable_row(
    p: &mut Painter,
    ctx: &ScreenCtx,
    options: &mut crate::gui::GuiOptions,
    (x, y): (f32, f32),
    label: &str,
    key: &str,
    changed: impl FnOnce(&crate::gui::GuiOptions) -> bool,
    press: impl FnOnce(&mut crate::gui::GuiOptions),
) -> f32 {
    if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, label).draw(p, ctx) {
        press(options);
        crate::gui::save_options(options);
    }
    let reset = Button {
        x: x + COLUMN_W + BIND_BUTTON_GAP,
        y,
        w: RESET_W,
        h: WIDGET_HEIGHT,
        label: tr::reset(),
        active: changed(options),
    };
    if reset.draw(p, ctx) {
        crate::gui::reset_options(options, |k| k == key);
        crate::gui::save_options(options);
    }
    y + WIDGET_HEIGHT + ROW_SPACING
}

#[cfg(feature = "audio")]
fn reset_audio_options(o: &mut crate::gui::GuiOptions) {
    crate::gui::reset_options(o, |key| {
        key.starts_with("soundCategory_")
            || matches!(
                key,
                "showSubtitles" | "musicFrequency" | "musicToast" | "soundDevice"
            )
    });
}

#[cfg(feature = "audio")]
fn device_caption(device: Option<&'static str>) -> String {
    use crate::audio::devices;
    match device {
        None => crate::gui::tooltip::label!("options.audioDevice.default").to_owned(),
        Some(name) if devices::fell_back() => {
            crate::lang::trf!("options_screen.device_unavailable", devices::label(name))
        }
        Some(name) => devices::label(name).to_owned(),
    }
}

#[cfg(feature = "audio")]
fn music_frequency_caption(frequency: crate::audio::MusicFrequency) -> &'static str {
    use crate::audio::MusicFrequency;
    use crate::gui::tooltip::label;
    match frequency {
        MusicFrequency::Default => label!("options.music_frequency.default"),
        MusicFrequency::Frequent => label!("options.music_frequency.frequent"),
        MusicFrequency::Constant => label!("options.music_frequency.constant"),
    }
}

#[cfg(feature = "audio")]
fn music_toast_caption(state: crate::gui::now_playing::MusicToast) -> &'static str {
    use crate::gui::now_playing::MusicToast;
    use crate::gui::tooltip::label;
    match state {
        MusicToast::Never => label!("options.musicToast.never"),
        MusicToast::Pause => label!("options.musicToast.pauseMenu"),
        MusicToast::PauseAndToast => label!("options.musicToast.pauseMenuAndToast"),
    }
}

fn open_page(state: &mut GuiState, screen: Screen) {
    state.video_scroll = 0.0;
    state.video_scroll_drag = None;
    state.game_scroll = 0.0;
    state.game_scroll_drag = None;
    state.confirm_reset_all = false;
    #[cfg(feature = "asset_download")]
    {
        state.confirm_clear_assets = false;
        state.storage_nothing_missing = false;
    }
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    {
        state.storage_update_checker_reset = false;
    }
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    {
        state.asset_transfer.import_line = None;
        state.asset_import.reset = false;
    }
    state.controls_scroll = 0.0;
    state.controls_scroll_drag = None;
    state.keybinds.capturing = None;
    #[cfg(feature = "audio")]
    if screen == Screen::AudioSettings {
        crate::audio::devices::scan();
    }
    state.nav = Some(screen);
}

const WORLD_OPTIONS: bool = !cfg!(any(target_arch = "wasm32", target_os = "android"));

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, tr::title());

    enum Entry {
        Screen(Screen),
        #[cfg(resource_packs)]
        Packs,
        #[cfg(feature = "hud_editor")]
        Hud,
        #[cfg(feature = "module_panel")]
        ClickGui,
        WorldOptions,
    }

    let mut entries = vec![
        (tr::video(), Entry::Screen(Screen::VideoSettings)),
        (tr::controls(), Entry::Screen(Screen::Controls)),
        (GAME.get(), Entry::Screen(Screen::GameSettings)),
    ];
    #[cfg(feature = "audio")]
    entries.push((tr::audio(), Entry::Screen(Screen::AudioSettings)));
    #[cfg(resource_packs)]
    entries.push((
        crate::gui::tooltip::label!("options.resourcepack"),
        Entry::Packs,
    ));
    #[cfg(feature = "hud_editor")]
    entries.push((crate::lang::tr!("options_screen.edit_hud"), Entry::Hud));
    entries.push((MANAGE_STORAGE.get(), Entry::Screen(Screen::ManageStorage)));
    #[cfg(feature = "module_panel")]
    entries.push((
        crate::lang::tr!("options_screen.open_clickgui"),
        Entry::ClickGui,
    ));
    #[cfg(feature = "replay")]
    let live = !crate::replay::active();
    #[cfg(not(feature = "replay"))]
    let live = true;
    if WORLD_OPTIONS && live && !state.options_parent.is_menu() {
        entries.push((
            crate::gui::tooltip::label!("options.worldOptions.button"),
            Entry::WorldOptions,
        ));
    }

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let top = LAYOUT.content_y(ctx.vh, menu_content_h(entries.len()));
    let row = |i: usize| top + i as f32 * (WIDGET_HEIGHT + ROW_SPACING);

    for (i, (label, entry)) in entries.iter().enumerate() {
        let x = left + (i % 2) as f32 * COLUMN_STEP;
        #[cfg_attr(not(feature = "audio"), allow(unused_mut))]
        let mut button = Button::new(x, row(i / 2), COLUMN_W, WIDGET_HEIGHT, label);
        #[cfg(feature = "audio")]
        if matches!(entry, Entry::Screen(Screen::AudioSettings)) {
            button.active = crate::audio::installed();
        }
        #[cfg(feature = "tutorial")]
        {
            let r = crate::gui::hud_layout::Rect::new(x, row(i / 2), COLUMN_W, WIDGET_HEIGHT);
            match entry {
                #[cfg(feature = "hud_editor")]
                Entry::Hud => crate::gui::tutorial::mark(crate::gui::tutorial::Spot::EditHud, r),
                Entry::Screen(Screen::ManageStorage) => {
                    crate::gui::tutorial::mark(crate::gui::tutorial::Spot::Storage, r)
                }
                _ => {}
            }
        }
        if !button.draw(p, ctx) {
            continue;
        }
        match entry {
            Entry::Screen(screen) => open_page(state, *screen),
            #[cfg(resource_packs)]
            Entry::Packs => {
                state.resourcepacks.open();
                state.nav = Some(Screen::ResourcePacks);
            }
            #[cfg(feature = "hud_editor")]
            Entry::Hud => {
                state.hud_state.parent = Screen::Options;
                state.hud_state.over_menu = state.in_menu();
                state.nav = Some(Screen::HudEditor);
            }
            #[cfg(feature = "module_panel")]
            Entry::ClickGui => {
                state.clickgui_parent = Screen::Options;
                state.nav = Some(Screen::ClickGui);
            }
            Entry::WorldOptions => {
                state.world_options.open(Screen::Options);
                state.nav = Some(Screen::WorldOptions);
            }
        }
    }

    if draw_done(p, ctx) {
        state.nav = Some(state.options_parent);
    }
}

pub fn draw_manage_storage(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    #[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
    if state.confirm_clear_assets {
        draw_clear_assets(p, state, ctx);
        return;
    }
    if state.confirm_reset_all {
        draw_reset_all(p, state, ctx);
        return;
    }

    draw_title(p, ctx, MANAGE_STORAGE_TITLE.get());

    enum Entry {
        ResetAll,
        ExportLog,
        Networking,
        #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
        ClientFolder,
        #[cfg(target_os = "android")]
        GameFiles,
        #[cfg(feature = "tutorial")]
        RestartTutorial,
        #[cfg(feature = "asset_download")]
        CheckAssets,
        #[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
        ClearAssets,
        #[cfg(self_update)]
        EnableSelfUpdate,
        #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
        ResetUpdateChecker,
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        ExportAssets,
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        ImportAssets,
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        ResetImportPrompt,
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        ExportData,
    }

    let mut entries = vec![
        (RESET_ALL.get(), Entry::ResetAll),
        (
            crate::lang::tr!("options_screen.export_log"),
            Entry::ExportLog,
        ),
        (
            crate::lang::tr!("options_screen.networking"),
            Entry::Networking,
        ),
    ];
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    entries.push((OPEN_CLIENT_FOLDER.get(), Entry::ClientFolder));
    #[cfg(target_os = "android")]
    entries.push((
        crate::lang::tr!("options_screen.open_game_files"),
        Entry::GameFiles,
    ));
    #[cfg(feature = "tutorial")]
    entries.push((
        crate::lang::tr!("options_screen.restart_tutorial"),
        Entry::RestartTutorial,
    ));
    #[cfg(feature = "asset_download")]
    entries.push((
        if state.storage_nothing_missing {
            NOTHING_MISSING.get()
        } else {
            CHECK_ASSETS.get()
        },
        Entry::CheckAssets,
    ));
    #[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
    entries.push((CLEAR_ASSETS.get(), Entry::ClearAssets));
    #[cfg(self_update)]
    entries.push((ENABLE_SELF_UPDATE.get(), Entry::EnableSelfUpdate));
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    entries.push((
        if state.storage_update_checker_reset {
            UPDATE_CHECKER_RESET.get()
        } else {
            RESET_UPDATE_CHECKER.get()
        },
        Entry::ResetUpdateChecker,
    ));
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    {
        entries.push((EXPORT_ASSETS.get(), Entry::ExportAssets));
        entries.push((IMPORT_ASSETS.get(), Entry::ImportAssets));
        if crate::platform::url::page_is_local() {
            let label = if state.asset_import.reset {
                crate::lang::tr!("options_screen.update_checker_reset")
            } else {
                crate::lang::tr!("options_screen.reset_import_prompt")
            };
            entries.push((label, Entry::ResetImportPrompt));
        }
        entries.push((EXPORT_DATA.get(), Entry::ExportData));
    }

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let top = LAYOUT.content_y(ctx.vh, menu_content_h(entries.len()));

    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    {
        if let Some(bytes) = crate::platform::upload::take_assets() {
            state.asset_transfer.import_line = Some(
                match crate::client::assets::transfer::import_into_running(&bytes) {
                    Ok(line) => (line, false),
                    Err(e) => (
                        crate::lang::trf!("options_screen.import_failed", e.long()),
                        true,
                    ),
                },
            );
        }
        if let Some((line, failed)) = &state.asset_transfer.import_line {
            let rows = entries.len().div_ceil(2) as f32;
            let below = top + rows * (WIDGET_HEIGHT + ROW_SPACING) + 2.0;
            let rgb = if *failed { 0xFF5555 } else { 0x55FF55 };
            p.text_centered(line, ctx.vw / 2.0, below, rgb, true);
        }
    }

    let cell = |i: usize| {
        (
            left + (i % 2) as f32 * COLUMN_STEP,
            top + (i / 2) as f32 * (WIDGET_HEIGHT + ROW_SPACING),
        )
    };

    for (i, (label, entry)) in entries.into_iter().enumerate() {
        let (x, y) = cell(i);
        #[cfg(feature = "tutorial")]
        if matches!(entry, Entry::RestartTutorial) {
            crate::gui::tutorial::mark(
                crate::gui::tutorial::Spot::Restart,
                crate::gui::hud_layout::Rect::new(x, y, COLUMN_W, WIDGET_HEIGHT),
            );
        }
        let active = match entry {
            #[cfg(self_update)]
            Entry::EnableSelfUpdate => crate::client::self_update::skipping(),
            #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
            Entry::ResetUpdateChecker => {
                use crate::client::update_checker::{self, Consent};
                !state.storage_update_checker_reset
                    && update_checker::consent() != Consent::Unanswered
            }
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Entry::ResetImportPrompt => {
                !state.asset_import.reset && crate::gui::assetimport::dismissed()
            }
            _ => true,
        };
        let clicked = Button {
            active,
            ..Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, label)
        }
        .draw(p, ctx);
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        if matches!(entry, Entry::ExportData)
            && let Some(m) = ctx
                .mouse()
                .filter(|_| ctx.hovering(x, y, COLUMN_W, WIDGET_HEIGHT))
        {
            let lines = EXPORT_TOOLTIP.map(|k| k.get().to_owned());
            draw_bind_tooltip(p, &lines, m.x, m.y, ctx.vw);
        }
        if !clicked {
            continue;
        }
        match entry {
            Entry::ResetAll => state.confirm_reset_all = true,
            Entry::ExportLog => {
                state.log_export.line = None;
                state.nav = Some(Screen::ExportLog);
            }
            Entry::Networking => {
                state.networking = Default::default();
                state.nav = Some(Screen::Networking);
            }
            #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
            Entry::ClientFolder => {
                crate::platform::url::open_folder(&crate::platform::storage::dir())
            }
            #[cfg(target_os = "android")]
            Entry::GameFiles => {
                if !crate::platform::gamefiles::open() {
                    crate::log_warn!("files", "no app opened the game files");
                }
            }
            #[cfg(feature = "tutorial")]
            Entry::RestartTutorial => crate::gui::tutorial::restart(state),
            #[cfg(feature = "asset_download")]
            Entry::CheckAssets => {
                state.storage_nothing_missing = !crate::gui::assetdownload::check_missing(state);
            }
            #[cfg(all(not(target_arch = "wasm32"), feature = "asset_download"))]
            Entry::ClearAssets => state.confirm_clear_assets = true,
            #[cfg(self_update)]
            Entry::EnableSelfUpdate => crate::client::self_update::enable(),
            #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
            Entry::ResetUpdateChecker => {
                crate::client::update_checker::reset();
                state.storage_update_checker_reset = true;
            }
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Entry::ExportAssets => {
                state.asset_transfer.open();
                state.asset_transfer.import_line = None;
                state.nav = Some(Screen::ExportAssets);
            }
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Entry::ImportAssets => crate::platform::upload::choose_assets(),
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Entry::ResetImportPrompt => {
                crate::gui::assetimport::reset();
                state.asset_import.reset = true;
            }
            #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
            Entry::ExportData => export_client_data(),
        }
    }

    if draw_done(p, ctx) {
        state.nav = Some(Screen::Options);
    }
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
fn export_client_data() {
    let docs = crate::platform::storage::export();
    let files: Vec<(&str, &[u8])> = docs
        .iter()
        .map(|(n, v)| (n.as_str(), v.as_bytes()))
        .collect();
    let zip = crate::util::zip::write(&files);
    if let Err(e) = crate::platform::download::save(EXPORT_FILE, &zip, "application/zip") {
        crate::log_warn!("storage", "could not export the client data: {e}");
    }
}

pub fn draw_video(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, tr::video_title());

    let max = auto_gui_scale(
        ctx.input.size.x * ctx.input.scale,
        ctx.input.size.y * ctx.input.scale,
    ) as i32;

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    #[cfg(feature = "tutorial")]
    crate::gui::tutorial::mark(
        crate::gui::tutorial::Spot::Video,
        crate::gui::hud_layout::Rect::new(list_x, list_y, list_w, list_h),
    );
    let content_h = VIDEO_LIST_H;
    let list_input = scroll_masked(
        &mut state.video_scroll,
        &mut state.video_scroll_drag,
        ctx,
        left,
        BIG_W,
        (list_x, list_y, list_w, list_h),
        content_h,
    );
    let top = (list_y - state.video_scroll).floor();
    let list_ctx = &ctx.with_input(&list_input);
    let screen_ctx = ctx;
    let ctx = list_ctx;

    let clip = p.push_clip(list_x, list_y, list_w, list_h);

    let cell = |column: f32, row_y: f32| (left + column * COLUMN_STEP, top + row_y + ROW_INSET);
    let header = |p: &mut Painter, row_y: f32, pad_top: f32, text: &str| {
        let y = top + row_y + ROW_INSET + pad_top;
        p.text_plain(text, left, y, 0xFFFFFF, true);
    };

    header(p, Y_DISPLAY_HEADER, 0.0, tr::display_header());

    #[cfg(feature = "shader_support")]
    {
        let (x, y) = cell(0.0, Y_DISPLAY_TOP_ROW);
        let packs = Button::new(
            x,
            y,
            COLUMN_W,
            WIDGET_HEIGHT,
            crate::gui::shaderpacks::SHADER_PACKS.get(),
        );
        #[cfg(feature = "tutorial")]
        crate::gui::tutorial::mark(
            crate::gui::tutorial::Spot::ShaderButton,
            crate::gui::hud_layout::Rect::new(x, y, COLUMN_W, WIDGET_HEIGHT),
        );
        if packs.draw(p, ctx) {
            state.shaderpacks.refresh();
            state.nav = Some(Screen::ShaderPacks);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        let (x, y) = cell(1.0, Y_DISPLAY_TOP_ROW);
        opt_toggle!(p, ctx, state; x, y, VSYNC.get(), vsync);
    }

    let stored_fps = state.options.max_fps;
    let stored_step = (stored_fps / FRAMERATE_STEP) as i32;
    let (x, y) = cell(0.0, Y_DISPLAY_ROW_0);
    let max_fps = Slider {
        id: MAX_FRAMERATE_SLIDER_ID,
        x,
        y,
        w: COLUMN_W,
        h: WIDGET_HEIGHT,
        min: (crate::gui::MAX_FPS_MIN / FRAMERATE_STEP) as i32,
        max: (crate::gui::MAX_FPS_UNLIMITED / FRAMERATE_STEP) as i32,
        value: stored_step,
        label: |step: i32| {
            let fps = if step == stored_step {
                stored_fps
            } else {
                step.max(0) as u32 * FRAMERATE_STEP
            };
            max_framerate_label(fps)
        },
    };
    let new_step = max_fps.draw(p, ctx);
    if new_step != stored_step {
        state.options.max_fps = (new_step.max(0) as u32 * FRAMERATE_STEP)
            .clamp(crate::gui::MAX_FPS_MIN, crate::gui::MAX_FPS_UNLIMITED);
        crate::gui::save_options(&state.options);
    }

    let (x, y) = cell(1.0, Y_DISPLAY_ROW_0);
    opt_slider!(p, ctx, state; x, y, GUI_SCALE_SLIDER_ID, gui_scale, 0, max, gui_scale_label);

    let (x, y) = cell(0.0, Y_DISPLAY_ROW_1);
    opt_slider!(p, ctx, state; x, y, BRIGHTNESS_SLIDER_ID, gamma, 0, GAMMA_MAX as i32, brightness_label);

    let (x, y) = cell(1.0, Y_DISPLAY_ROW_1);
    opt_slider!(p, ctx, state; x, y, FOV_SLIDER_ID, fov, FOV_MIN, FOV_MAX, fov_label);

    #[cfg(feature = "hud_editor")]
    {
        use crate::gui::hud_layout::ElementId;
        hud_toggle(
            p,
            ctx,
            state,
            cell(0.0, Y_DISPLAY_ROW_2),
            FPS_COUNTER.get(),
            ElementId::Fps,
        );
        hud_toggle(
            p,
            ctx,
            state,
            cell(1.0, Y_DISPLAY_ROW_2),
            ElementId::Coords.label(),
            ElementId::Coords,
        );
    }

    let (x, y) = cell(0.0, Y_DISPLAY_ROW_3);
    opt_slider!(p, ctx, state; x, y, FOV_EFFECTS_SLIDER_ID, fov_effects, 0, FOV_EFFECTS_MAX,
        |v| percent_or_off(tr::fov_effects(), v));

    let (x, y) = cell(1.0, Y_DISPLAY_ROW_3);
    opt_slider!(p, ctx, state; x, y, SCREEN_EFFECTS_SLIDER_ID, screen_effects, 0, SCREEN_EFFECTS_MAX,
        |v| percent_or_off(tr::screen_effects(), v));

    let (x, y) = cell(0.0, Y_DISPLAY_ROW_4);
    opt_slider!(p, ctx, state; x, y, DAMAGE_TILT_SLIDER_ID, damage_tilt, 0, DAMAGE_TILT_MAX,
        |v| percent_or_off(tr::damage_tilt(), v));

    #[cfg(not(target_arch = "wasm32"))]
    {
        use crate::gui::InactivityFpsLimit::{Afk, Minimized};
        let (value, next) = match state.options.inactivity_fps_limit {
            Afk => (tr::inactivity_afk(), Minimized),
            Minimized => (tr::inactivity_minimized(), Afk),
        };
        let label = generic_value(tr::inactivity_fps_limit(), value);
        let (x, y) = cell(1.0, Y_DISPLAY_ROW_4);
        if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &label).draw(p, ctx) {
            state.options.inactivity_fps_limit = next;
            crate::gui::save_options(&state.options);
        }
    }

    let (x, y) = cell(0.0, Y_DISPLAY_ROW_5);
    opt_toggle!(p, ctx, state; x, y, tr::hide_lightning_flashes(), hide_lightning_flashes);

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    {
        let (x, y) = cell(1.0, Y_DISPLAY_ROW_5);
        opt_toggle!(p, ctx, state; x, y, tr::fullscreen(), fullscreen);
    }

    header(p, Y_QUALITY_HEADER, HEADER_PAD_TOP, tr::quality_header());

    let (x, y) = cell(0.0, Y_QUALITY_ROW_0);
    opt_slider!(p, ctx, state; x, y, RENDER_DISTANCE_SLIDER_ID, render_distance,
        RENDER_DISTANCE_MIN, RENDER_DISTANCE_MAX, render_distance_label);

    #[cfg(feature = "render_lod")]
    {
        let (x, y) = cell(1.0, Y_QUALITY_ROW_0);
        if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, LOD_OPTIONS.get()).draw(p, ctx) {
            state.nav = Some(Screen::LodOptions);
        }
    }
    #[cfg(not(feature = "render_lod"))]
    draw_clouds(p, ctx, state, cell(1.0, Y_QUALITY_ROW_0));

    let (x, y) = cell(0.0, Y_QUALITY_ROW_1);
    opt_toggle!(p, ctx, state; x, y, tr::smooth_lighting(), smooth_lighting);

    let (x, y) = cell(1.0, Y_QUALITY_ROW_1);
    opt_toggle!(p, ctx, state; x, y, ANTIALIASING.get(), antialiasing);
    #[cfg(feature = "shader_support")]
    let antialiasing_hover = ctx
        .mouse()
        .filter(|_| ctx.hovering(x, y, COLUMN_W, WIDGET_HEIGHT));

    let (x, y) = cell(0.0, Y_QUALITY_ROW_2);
    opt_toggle!(p, ctx, state; x, y, LIGHTING_ENGINE.get(), lighting_enabled);

    let (x, y) = cell(BIOME_BLEND_CELL.0, BIOME_BLEND_CELL.1);
    opt_toggle!(p, ctx, state; x, y, tr::biome_blend(), biome_blend);

    #[cfg(feature = "render_lod")]
    draw_clouds(p, ctx, state, cell(1.0, Y_CLOUDS_ROW));

    let particles_label = generic_value(tr::particles(), state.options.particles.caption());
    let (x, y) = cell(0.0, Y_QUALITY_ROW_3);
    let particles = Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &particles_label);
    if particles.draw(p, ctx) {
        state.options.particles = state.options.particles.next();
        crate::gui::save_options(&state.options);
    }

    let (x, y) = cell(1.0, Y_QUALITY_ROW_3);
    opt_toggle!(p, ctx, state; x, y, tr::entity_shadows(), entity_shadows);

    let (x, y) = cell(0.0, Y_LEAVES_ROW);
    opt_toggle!(p, ctx, state; x, y, tr::cutout_leaves(), cutout_leaves);

    let (x, y) = cell(1.0, Y_LEAVES_ROW);
    opt_toggle!(p, ctx, state; x, y, MENU_BLUR.get(), menu_blur);

    #[cfg(feature = "post_effects")]
    {
        let (x, y) = cell(POST_EFFECTS_CELL.0, POST_EFFECTS_CELL.1);
        opt_toggle!(p, ctx, state; x, y, POST_EFFECTS.get(), post_effects);
    }

    #[cfg(feature = "animated_textures")]
    {
        let (x, y) = cell(ANIMATED_TEXTURES_CELL.0, ANIMATED_TEXTURES_CELL.1);
        opt_toggle!(p, ctx, state; x, y, ANIMATED_TEXTURES.get(), animated_textures);
        let (x, y) = cell(ANIMATED_ITEMS_CELL.0, ANIMATED_ITEMS_CELL.1);
        opt_toggle!(p, ctx, state; x, y, ANIMATED_ITEMS.get(), animated_items);
    }

    let (x, y) = cell(0.0, Y_CHUNK_FADE_ROW);
    opt_slider!(p, ctx, state; x, y, CHUNK_FADE_SLIDER_ID, chunk_fade, 0,
        crate::gui::CHUNK_FADE_MAX as i32, chunk_fade_label);

    #[cfg(feature = "builtin_shaders")]
    {
        let (x, y) = cell(1.0, Y_QUALITY_ROW_2);
        opt_toggle!(p, ctx, state; x, y, SHADERS.get(), shaders_enabled);

        let enabled = state.options.shaders_enabled;

        let label = generic_value(SHADER_QUALITY.get(), state.options.shader_quality.caption());
        let (x, y) = cell(0.0, Y_QUALITY_ROW_4);
        let mut quality = Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &label);
        quality.active = enabled;
        if quality.draw(p, ctx) {
            state.options.shader_quality = state.options.shader_quality.next();
            crate::gui::save_options(&state.options);
        }

        let label = generic_value(
            PLAYER_SHADOWS.get(),
            if state.options.player_shadows {
                tr::on()
            } else {
                tr::off()
            },
        );
        let (x, y) = cell(1.0, Y_QUALITY_ROW_4);
        let mut shadows = Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &label);
        shadows.active = enabled;
        if shadows.draw(p, ctx) {
            state.options.player_shadows = !state.options.player_shadows;
            crate::gui::save_options(&state.options);
        }
    }

    #[cfg(feature = "render_scale")]
    {
        let (x, y) = cell(0.0, Y_RENDER_SCALE_ROW);
        opt_slider!(p, ctx, state; x, y, RENDER_SCALE_SLIDER_ID, render_scale_step, 0,
            crate::gui::RENDER_SCALE_PERCENTS.len() as i32 - 1, render_scale_label);

        use crate::gui::Upscaling;
        let caption = match state.options.upscaling {
            Upscaling::Pixelated => UPSCALING_PIXELATED.get(),
            Upscaling::Smooth => UPSCALING_SMOOTH.get(),
            Upscaling::Fsr => UPSCALING_FSR.get(),
        };
        let label = generic_value(UPSCALING.get(), caption);
        let (x, y) = cell(1.0, Y_RENDER_SCALE_ROW);
        let upscaling = Button {
            active: crate::gui::render_scale_percent(state.options.render_scale_step) < 100,
            ..Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &label)
        };
        if upscaling.draw(p, ctx) {
            state.options.upscaling = state.options.upscaling.next();
            crate::gui::save_options(&state.options);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    {
        use crate::gui::TerrainCulling;
        let chosen = state.options.terrain_culling;
        let caption = match chosen {
            TerrainCulling::Auto => TERRAIN_CULLING_AUTO.get(),
            TerrainCulling::Gpu => TERRAIN_CULLING_GPU.get(),
            TerrainCulling::Cpu => TERRAIN_CULLING_CPU.get(),
        };
        let caption =
            if crate::gui::startup_terrain_culling().is_some_and(|running| running != chosen) {
                crate::lang::trf!("options_screen.terrain_culling.restart", caption)
            } else {
                caption.to_string()
            };
        let label = generic_value(TERRAIN_CULLING.get(), &caption);
        let (x, y) = cell(1.0, Y_CHUNK_FADE_ROW);
        if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &label).draw(p, ctx) {
            state.options.terrain_culling = chosen.next();
            crate::gui::save_options(&state.options);
        }
    }

    let (x, y) = cell(0.0, Y_RESET_ROW);
    let reset_video = Button::new(x, y, BIG_W, WIDGET_HEIGHT, RESET_VIDEO.get());
    if reset_video.draw(p, ctx) {
        reset_video_options(&mut state.options);
        #[cfg(feature = "hud_editor")]
        reset_hud_toggles(state);
        crate::gui::save_options(&state.options);
    }

    p.pop_clip(clip);
    draw_scrollbar(
        p,
        state.video_scroll,
        left,
        BIG_W,
        list_y,
        list_h,
        content_h,
    );
    #[cfg(feature = "shader_support")]
    if let Some(m) = antialiasing_hover {
        let lines = ANTIALIASING_TOOLTIP.map(|k| k.get().to_owned());
        draw_bind_tooltip(p, &lines, m.x, m.y, ctx.vw);
    }

    if draw_done(p, screen_ctx) {
        state.nav = Some(Screen::Options);
    }
}

enum BindRow {
    Category(&'static str),
    Bind(usize),
}

fn bind_rows() -> Vec<BindRow> {
    let mut rows = Vec::with_capacity(keybinds::BINDS.len() + 8);
    let mut category = "";
    for (i, def) in keybinds::BINDS.iter().enumerate() {
        if def.category != category {
            category = def.category;
            rows.push(BindRow::Category(def.category_label()));
        }
        rows.push(BindRow::Bind(i));
    }
    rows
}

const BIND_ROW_H: f32 = 20.0;

const BIND_ROW_W: f32 = 340.0;

const CHANGE_W: f32 = 75.0;
const RESET_W: f32 = 50.0;

const BIND_PADDING: f32 = 10.0;

const BIND_BUTTON_GAP: f32 = 5.0;

const BIND_SIDE_MARGIN: f32 = 4.0;
const BIND_NAME_GAP: f32 = 8.0;

const COLLISION_COLOR: u32 = 0xFFFF_FF00;
const COLLISION_W: f32 = 3.0;

fn draw_clouds(p: &mut Painter, ctx: &ScreenCtx, state: &mut GuiState, (x, y): (f32, f32)) {
    let clouds_label = generic_value(tr::clouds(), state.options.clouds.caption());
    let clouds = Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &clouds_label);
    if clouds.draw(p, ctx) {
        state.options.clouds = state.options.clouds.next();
        crate::gui::save_options(&state.options);
    }
}

#[cfg(feature = "render_lod")]
fn more_chunks(key: Key, value: i32) -> String {
    generic_value(key.get(), &chunks(format_args!("+{value}")))
}

#[cfg(seed_lod)]
pub struct LodSeed {
    field: crate::gui::widgets::TextBox,
    key: Option<crate::client::world_seed::Key>,
    stored: String,
}

#[cfg(seed_lod)]
impl Default for LodSeed {
    fn default() -> Self {
        LodSeed {
            field: crate::gui::widgets::TextBox::bordered(64, "").plain(),
            key: None,
            stored: String::new(),
        }
    }
}

#[cfg(seed_lod)]
fn draw_lod_seed(
    p: &mut Painter,
    st: &mut LodSeed,
    ctx: &ScreenCtx,
    shared: &crate::session::SharedMutex,
    y: f32,
) {
    use crate::client::world_seed::{self, Source};
    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let key = world_seed::key(shared);
    let local = crate::singleplayer::backend::is_local();
    if !crate::singleplayer::locate::available() {
        p.text_centered(
            crate::lang::tr!("options_screen.lod.no_library"),
            ctx.vw / 2.0,
            y,
            0xA0A0A0,
            true,
        );
        return;
    }
    if key.server.is_empty() && !local {
        p.text_centered(
            crate::lang::tr!("options_screen.lod.offline"),
            ctx.vw / 2.0,
            y,
            0xA0A0A0,
            true,
        );
        return;
    }
    if st.key.as_ref() != Some(&key) {
        st.stored = world_seed::typed(&key);
        st.field.set_text(&st.stored);
        st.key = Some(key.clone());
    }
    let source = world_seed::resolve(&key, &st.field.text);
    let mut status_y = y;
    if !matches!(source, Some((_, Source::World))) {
        let hint = crate::lang::tr!("options_screen.lod.seed_hint");
        if st.field.placeholder != hint {
            st.field.placeholder = hint.to_owned();
        }
        st.field
            .update(p, ctx, left, y, COLUMN_STEP + COLUMN_W, WIDGET_HEIGHT);
        if st.field.text != st.stored {
            st.stored.clone_from(&st.field.text);
            world_seed::remember(&key, &st.stored);
            crate::renderer::lod::seed_changed();
        }
        status_y += ROW_H;
    }
    const GREY: u32 = 0xA0A0A0;
    let (text, color) = match source {
        Some((_, Source::World)) => (crate::lang::tr!("options_screen.lod.seed_world"), GREY),
        Some((seed, _)) if world_seed::matches(&key, seed) == Some(false) => {
            (crate::lang::tr!("options_screen.lod.seed_wrong"), 0xFF5555)
        }
        #[cfg(feature = "click_gui")]
        Some((_, Source::Found)) => (crate::lang::tr!("options_screen.lod.seed_found"), GREY),
        Some((seed, _)) if world_seed::matches(&key, seed) == Some(true) => {
            (crate::lang::tr!("options_screen.lod.seed_right"), 0x55FF55)
        }
        Some(_) => (crate::lang::tr!("options_screen.lod.seed_unchecked"), GREY),
        None => (crate::lang::tr!("options_screen.lod.seed_none"), GREY),
    };
    p.text_centered(text, ctx.vw / 2.0, status_y, color, true);
}

#[cfg(feature = "render_lod")]
pub fn draw_lod(
    p: &mut Painter,
    state: &mut GuiState,
    ctx: &ScreenCtx,
    #[cfg_attr(not(seed_lod), allow(unused_variables))] shared: &crate::session::SharedMutex,
) {
    draw_title(p, ctx, LOD_OPTIONS.get());
    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let third_row = cfg!(any(seed_lod, not(target_arch = "wasm32")));
    let rows = if cfg!(seed_lod) {
        6.0
    } else if third_row {
        4.0
    } else {
        3.0
    };
    let y = LAYOUT.content_y(ctx.vh, ROW_H * rows);
    opt_toggle!(p, ctx, state; left, y, LOD.get(), lod_enabled);
    opt_slider!(p, ctx, state; left + COLUMN_STEP, y, LOD_DETAIL_SLIDER_ID, lod_detail,
        crate::gui::LOD_DETAIL_MIN as i32, crate::gui::LOD_DETAIL_MAX as i32, |v| more_chunks(LOD_DETAIL, v));
    let y = y + ROW_H;
    opt_slider!(p, ctx, state; left, y, LOD_CHUNKS_SLIDER_ID, lod_chunks,
        0, crate::gui::LOD_CHUNKS_MAX as i32, |v| more_chunks(LOD_CHUNKS, v));
    opt_slider!(p, ctx, state; left + COLUMN_STEP, y, LOD_CACHE_CHUNKS_SLIDER_ID, lod_cache_chunks,
        0, crate::gui::LOD_CACHE_CHUNKS_MAX as i32, |v| more_chunks(LOD_CACHE_CHUNKS, v));
    let y = y + ROW_H;
    #[cfg(seed_lod)]
    opt_slider!(p, ctx, state; left, y, LOD_SEED_CHUNKS_SLIDER_ID, lod_seed_chunks,
        0, crate::gui::LOD_SEED_CHUNKS_MAX as i32, |v| more_chunks(LOD_SEED_CHUNKS, v));
    #[cfg(not(target_arch = "wasm32"))]
    opt_toggle!(p, ctx, state; if cfg!(seed_lod) { left + COLUMN_STEP } else { left }, y, LOD_SAVE.get(), lod_save);
    let y = if third_row { y + ROW_H } else { y };
    let [near, middle, far] = state.options.lod_bands();
    if crate::renderer::terrain::pack_hides_distant() {
        p.text_centered(
            crate::lang::tr!("options_screen.lod.pack_on"),
            ctx.vw / 2.0,
            y,
            0xFF5555,
            true,
        );
    } else {
        let cache = crate::lang::trf!("options_screen.lod.cache_bands", near, middle, far);
        p.text_centered(&cache, ctx.vw / 2.0, y, 0xA0A0A0, true);
    }
    #[cfg(seed_lod)]
    {
        let seed = crate::lang::trf!("options_screen.lod.seed_bands", near, middle, far);
        p.text_centered(&seed, ctx.vw / 2.0, y + 11.0, 0xA0A0A0, true);
        draw_lod_seed(p, &mut state.lod_seed, ctx, shared, y + ROW_H);
    }
    if draw_done(p, ctx) {
        state.nav = Some(Screen::VideoSettings);
    }
}

pub fn draw_controls(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, tr::controls_title());

    let captured = state
        .keybinds
        .resolve_capture(ctx.input.pressed_key, ctx.input.pressed_mouse);
    let mut screen_input = ctx.input.clone();
    if captured {
        screen_input.left_click = false;
    }
    let screen_ctx = &ctx.with_input(&screen_input);

    let rows = bind_rows();
    let content_h = rows.len() as f32 * BIND_ROW_H;
    let list_h_total = content_h + LIST_PAD_BOTTOM;

    let row_w = BIND_ROW_W
        .min(ctx.vw - 2.0 * (SCROLLBAR_GAP + SCROLLBAR_W + BIND_SIDE_MARGIN))
        .floor();
    let left = (ctx.vw / 2.0 - row_w / 2.0).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);

    let bar_x = left + row_w + SCROLLBAR_GAP;
    let reset_x = bar_x - RESET_W - BIND_PADDING;
    let change_x = reset_x - BIND_BUTTON_GAP - CHANGE_W;

    #[cfg(not(feature = "mobile_ui"))]
    let (mouse_x, mouse_w) = (centered_x(ctx.vw), WIDGET_WIDTH_BIG);
    #[cfg(feature = "mobile_ui")]
    let (mouse_x, mouse_w) = {
        let grid_left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
        let edit = Button::new(
            grid_left,
            list_y,
            COLUMN_W,
            WIDGET_HEIGHT,
            EDIT_CONTROL_LAYOUT.get(),
        );
        #[cfg(feature = "tutorial")]
        crate::gui::tutorial::mark(
            crate::gui::tutorial::Spot::TouchLayout,
            crate::gui::hud_layout::Rect::new(edit.x, edit.y, edit.w, edit.h),
        );
        if edit.draw(p, screen_ctx) {
            state.keybinds.capturing = None;
            state.nav = Some(Screen::TouchLayout);
        }
        (grid_left + COLUMN_STEP, COLUMN_W)
    };
    let mouse = Button::new(
        mouse_x,
        list_y,
        mouse_w,
        WIDGET_HEIGHT,
        tr::mouse_settings(),
    );
    if mouse.draw(p, screen_ctx) {
        state.keybinds.capturing = None;
        state.mouse_scroll = 0.0;
        state.mouse_scroll_drag = None;
        state.nav = Some(Screen::MouseSettings);
    }
    let advance = WIDGET_HEIGHT + ROW_SPACING;
    let (list_y, list_h) = (list_y + advance, (list_h - advance).max(0.0));
    #[cfg(feature = "mobile_ui")]
    let (list_y, list_h) = {
        let label = generic_value(TOUCH_AIM.get(), state.options.touch_aim.caption());
        let row_left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
        #[cfg(target_os = "android")]
        let aim_w = {
            let available = crate::platform::gyro::available();
            let gyro = Button {
                x: row_left + COLUMN_STEP,
                y: list_y,
                w: COLUMN_W,
                h: WIDGET_HEIGHT,
                label: if available {
                    crate::lang::tr!("gyro.open")
                } else {
                    crate::lang::tr!("gyro.none")
                },
                active: available,
            };
            if gyro.draw(p, screen_ctx) {
                state.keybinds.capturing = None;
                state.gyro_scroll = 0.0;
                state.gyro_scroll_drag = None;
                state.nav = Some(Screen::GyroSettings);
            }
            COLUMN_W
        };
        #[cfg(not(target_os = "android"))]
        let aim_w = BIG_W;
        if Button::new(row_left, list_y, aim_w, WIDGET_HEIGHT, &label).draw(p, screen_ctx) {
            state.keybinds.capturing = None;
            state.options.touch_aim = state.options.touch_aim.next();
            crate::gui::save_options(&state.options);
        }
        (list_y + advance, (list_h - advance).max(0.0))
    };
    #[cfg(feature = "gamepad")]
    let (list_y, list_h) =
        crate::gui::gamepad_menu::controls_row(p, state, screen_ctx, list_y, list_h);

    scroll_input(
        &mut state.controls_scroll,
        &mut state.controls_scroll_drag,
        screen_ctx,
        left,
        row_w,
        list_y,
        list_h,
        list_h_total,
    );
    let top = (list_y - state.controls_scroll).floor();

    let list_input = mask_input(
        screen_ctx,
        (list_x, list_y, list_w, list_h),
        state.controls_scroll_drag.is_some(),
        false,
    );
    let list_ctx = &ctx.with_input(&list_input);

    focus::suspend();
    let clip = p.push_clip(list_x, list_y, list_w, list_h);
    let mut tooltip: Option<Vec<String>> = None;

    for (i, row) in rows.iter().enumerate() {
        let row_y = top + i as f32 * BIND_ROW_H;
        if !row_visible(row_y, BIND_ROW_H, list_y, list_h) {
            continue;
        }
        match row {
            BindRow::Category(name) => {
                p.text_centered(
                    name,
                    ctx.vw / 2.0,
                    row_y + BIND_ROW_H - LINE_HEIGHT - ROW_INSET,
                    0xFFFFFF,
                    true,
                );
            }
            BindRow::Bind(bind) => {
                let def = &keybinds::BINDS[*bind];
                let collisions = state.keybinds.collisions(*bind);
                let selected = state.keybinds.capturing == Some(*bind);

                let name_w = (change_x - BIND_NAME_GAP - left).max(0.0);
                let name = p.fit(def.label(), name_w);
                p.text_plain(&name, left, row_y + 6.0, 0xFFFFFF, true);

                if !collisions.is_empty() {
                    p.fill(
                        change_x - 6.0,
                        row_y + ROW_INSET - 1.0,
                        COLLISION_W,
                        BIND_ROW_H - 2.0 * ROW_INSET + 1.0,
                        COLLISION_COLOR,
                    );
                }

                let key_name = state.keybinds.row(*bind).display_name();
                let (label, color) = if selected {
                    (format!("> {key_name} <"), 0xFFFF55)
                } else if collisions.is_empty() {
                    (key_name.to_string(), 0xFFFFFF)
                } else {
                    (format!("[ {key_name} ]"), 0xFFFF55)
                };
                let change = Button::new(change_x, row_y, CHANGE_W, BIND_ROW_H, "");
                if change.draw(p, list_ctx) {
                    state.keybinds.capturing = Some(*bind);
                }
                p.text_centered(&label, change_x + CHANGE_W / 2.0, row_y + 6.0, color, true);

                if !collisions.is_empty()
                    && list_ctx.hovering(change_x, row_y, CHANGE_W, BIND_ROW_H)
                {
                    let text = crate::gui::tooltip::translate(
                        "controls.keybinds.duplicateKeybinds",
                        &[collisions.join(", ")],
                    );
                    tooltip = Some(text.split('\n').map(str::to_owned).collect());
                }

                let reset = Button {
                    x: reset_x,
                    y: row_y,
                    w: RESET_W,
                    h: BIND_ROW_H,
                    label: tr::reset(),
                    active: !state.keybinds.is_default(*bind),
                };
                if reset.draw(p, list_ctx) {
                    state.keybinds.reset(*bind);
                }
            }
        }
    }

    p.pop_clip(clip);
    focus::resume();
    draw_scrollbar(
        p,
        state.controls_scroll,
        left,
        row_w,
        list_y,
        list_h,
        list_h_total,
    );

    if let (Some(lines), Some(m)) = (tooltip, list_ctx.mouse()) {
        draw_bind_tooltip(p, &lines, m.x, m.y, ctx.vw);
    }

    let footer_left = centered_row_x(ctx.vw, 2.0 * FOOTER_W + FOOTER_GAP);
    let footer_y = LAYOUT.footer_y(ctx.vh);
    let any_changed = state.keybinds.any_rebound();
    let reset_all = Button {
        x: footer_left,
        y: footer_y,
        w: FOOTER_W,
        h: WIDGET_HEIGHT,
        label: tr::reset_all_keys(),
        active: any_changed,
    };
    if reset_all.draw(p, screen_ctx) {
        state.keybinds.reset_all();
    }
    let done = Button::new(
        footer_left + FOOTER_W + FOOTER_GAP,
        footer_y,
        FOOTER_W,
        WIDGET_HEIGHT,
        tr::done(),
    );
    if done.draw(p, screen_ctx) {
        state.keybinds.capturing = None;
        state.nav = Some(Screen::Options);
    }
}

const SENSITIVITY_SLIDER_ID: u32 = 36;

const MOUSE_WHEEL_SLIDER_ID: u32 = 37;

const SENSITIVITY_STEPS: i32 = 200;

const Y_MOUSE_ROW_0: f32 = 0.0;
const Y_MOUSE_ROW_1: f32 = Y_MOUSE_ROW_0 + ROW_H;
const Y_MOUSE_ROW_2: f32 = Y_MOUSE_ROW_1 + ROW_H;
const Y_MOUSE_RESET_ROW: f32 = Y_MOUSE_ROW_2 + ROW_H;
const MOUSE_LIST_H: f32 = Y_MOUSE_RESET_ROW + ROW_H + LIST_PAD_BOTTOM;

const RESET_MOUSE: Key = Key::of("options_screen.reset_mouse");

const MOUSE_KEYS: &[&str] = &[
    "mouseSensitivity",
    "mouseWheelSensitivity",
    "discrete_mouse_scroll",
    "invertXMouse",
    "invertYMouse",
];

fn reset_mouse_options(o: &mut crate::gui::GuiOptions) {
    crate::gui::reset_options(o, |key| MOUSE_KEYS.contains(&key));
}

fn sensitivity_label(step: i32) -> String {
    if step <= 0 {
        generic_value(tr::sensitivity(), tr::sensitivity_min())
    } else if step >= SENSITIVITY_STEPS {
        generic_value(tr::sensitivity(), tr::sensitivity_max())
    } else {
        percent_value(tr::sensitivity(), step)
    }
}

fn mouse_wheel_label(value: f64) -> String {
    generic_value(tr::mouse_wheel_sensitivity(), &format!("{value:.2}"))
}

fn mouse_wheel_step(value: f64) -> i32 {
    ((value.log10() * 100.0).round() as i32).clamp(
        crate::gui::MOUSE_WHEEL_SLIDER_MIN,
        crate::gui::MOUSE_WHEEL_SLIDER_MAX,
    )
}

pub fn draw_mouse(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    draw_title(p, ctx, tr::mouse_settings_title());

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let content_h = MOUSE_LIST_H;
    let list_input = scroll_masked(
        &mut state.mouse_scroll,
        &mut state.mouse_scroll_drag,
        ctx,
        left,
        BIG_W,
        (list_x, list_y, list_w, list_h),
        content_h,
    );
    let top = (list_y - state.mouse_scroll).floor();
    let list_ctx = &ctx.with_input(&list_input);
    let screen_ctx = ctx;
    let ctx = list_ctx;

    let clip = p.push_clip(list_x, list_y, list_w, list_h);
    let cell = |column: f32, row_y: f32| (left + column * COLUMN_STEP, top + row_y + ROW_INSET);

    let stored_step =
        (state.options.mouse_sensitivity * f64::from(SENSITIVITY_STEPS)).round() as i32;
    let (x, y) = cell(0.0, Y_MOUSE_ROW_0);
    let sensitivity = Slider {
        id: SENSITIVITY_SLIDER_ID,
        x,
        y,
        w: COLUMN_W,
        h: WIDGET_HEIGHT,
        min: 0,
        max: SENSITIVITY_STEPS,
        value: stored_step,
        label: sensitivity_label,
    };
    let new_step = sensitivity.draw(p, ctx);
    if new_step != stored_step {
        state.options.mouse_sensitivity =
            f64::from(new_step.clamp(0, SENSITIVITY_STEPS)) / f64::from(SENSITIVITY_STEPS);
        crate::gui::save_options(&state.options);
    }

    let stored_wheel = state.options.mouse_wheel_sensitivity;
    let stored_wheel_step = mouse_wheel_step(stored_wheel);
    let (x, y) = cell(1.0, Y_MOUSE_ROW_0);
    let wheel = Slider {
        id: MOUSE_WHEEL_SLIDER_ID,
        x,
        y,
        w: COLUMN_W,
        h: WIDGET_HEIGHT,
        min: crate::gui::MOUSE_WHEEL_SLIDER_MIN,
        max: crate::gui::MOUSE_WHEEL_SLIDER_MAX,
        value: stored_wheel_step,
        label: |step: i32| {
            mouse_wheel_label(if step == stored_wheel_step {
                stored_wheel
            } else {
                crate::gui::log_mouse(step)
            })
        },
    };
    let new_wheel_step = wheel.draw(p, ctx);
    if new_wheel_step != stored_wheel_step {
        state.options.mouse_wheel_sensitivity = crate::gui::log_mouse(new_wheel_step).clamp(
            crate::gui::MOUSE_WHEEL_SENSITIVITY_MIN,
            crate::gui::MOUSE_WHEEL_SENSITIVITY_MAX,
        );
        crate::gui::save_options(&state.options);
    }

    let (x, y) = cell(0.0, Y_MOUSE_ROW_1);
    opt_toggle!(p, ctx, state; x, y, tr::discrete_mouse_scroll(), discrete_mouse_scroll);

    let (x, y) = cell(1.0, Y_MOUSE_ROW_1);
    opt_toggle!(p, ctx, state; x, y, tr::invert_mouse_x(), invert_mouse_x);

    let (x, y) = cell(0.0, Y_MOUSE_ROW_2);
    opt_toggle!(p, ctx, state; x, y, tr::invert_mouse_y(), invert_mouse_y);

    let (x, y) = cell(0.0, Y_MOUSE_RESET_ROW);
    if Button::new(x, y, BIG_W, WIDGET_HEIGHT, RESET_MOUSE.get()).draw(p, ctx) {
        reset_mouse_options(&mut state.options);
        crate::gui::save_options(&state.options);
    }

    p.pop_clip(clip);
    draw_scrollbar(
        p,
        state.mouse_scroll,
        left,
        BIG_W,
        list_y,
        list_h,
        content_h,
    );

    if draw_done(p, screen_ctx) {
        state.nav = Some(Screen::Controls);
    }
}

#[cfg(feature = "mobile_ui")]
pub fn draw_touch_layout(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    let other = crate::mobile::pad::top_controls_bottom(ctx.vw, ctx.vh);
    let bedrock = crate::mobile::bedrock::Scheme::ALL
        .into_iter()
        .map(|s| crate::mobile::bedrock::Layout::new(ctx.vw, ctx.vh, s).top_bottom())
        .fold(0.0, f32::max);
    let y = (other.max(bedrock) + ROW_SPACING).ceil();
    let row_w = COLUMN_W + BIND_BUTTON_GAP + RESET_W;
    let clear = crate::mobile::pad::movement_right(ctx.vw, ctx.vh) + ROW_SPACING;
    let x = ((ctx.vw - row_w) / 2.0).floor().max(clear.ceil());
    let label = generic_value(TOUCH_MOVEMENT.get(), state.options.touch_movement.caption());
    #[cfg(feature = "tutorial")]
    crate::gui::tutorial::mark(
        crate::gui::tutorial::Spot::TouchMovement,
        crate::gui::hud_layout::Rect::new(x, y, COLUMN_W, WIDGET_HEIGHT),
    );
    let y = resettable_row(
        p,
        ctx,
        &mut state.options,
        (x, y),
        &label,
        "touchMovement",
        |o| o.touch_movement != crate::gui::TouchMovement::default(),
        |o| o.touch_movement = o.touch_movement.next(),
    );

    let label = generic_value(TOUCH_SNEAK.get(), state.options.touch_sneak.caption());
    let y = resettable_row(
        p,
        ctx,
        &mut state.options,
        (x, y),
        &label,
        "touchSneak",
        |o| o.touch_sneak != crate::gui::TouchSneak::default(),
        |o| o.touch_sneak = o.touch_sneak.next(),
    );

    #[cfg(target_os = "android")]
    let y = {
        let rows: [(Key, &str, fn(&mut crate::gui::GuiOptions) -> &mut bool); 3] = [
            (KEYBOARD_SUGGESTIONS, "keyboardSuggestions", |o| {
                &mut o.keyboard_suggestions
            }),
            (DETECT_MOUSE, "detectMouse", |o| &mut o.detect_mouse),
            (MOUSE_HIDES_CONTROLS, "mouseHidesControls", |o| {
                &mut o.mouse_hides_controls
            }),
        ];
        rows.into_iter().fold(y, |y, (name, key, field)| {
            let options = &mut state.options;
            let on = *field(options);
            let label = generic_value(name.get(), if on { tr::on() } else { tr::off() });
            resettable_row(
                p,
                ctx,
                options,
                (x, y),
                &label,
                key,
                |_| !on,
                |o| *field(o) = !on,
            )
        })
    };

    #[cfg(feature = "asset_download")]
    let (y, retry) = if state.options.touch_movement.bedrock().is_some() {
        use crate::client::bedrock_art::{self, Status};
        let (text, failed) = match bedrock_art::status() {
            Status::Fetching { done, total } => (
                Some(crate::lang::trf!(
                    "options_screen.bedrock.fetching",
                    done,
                    total
                )),
                false,
            ),
            Status::Failed(reason) => (
                Some(crate::lang::trf!("options_screen.bedrock.failed", reason)),
                true,
            ),
            Status::Idle | Status::Ready => (None, false),
        };
        if let Some(text) = text {
            let w = p.atlas.font.width_str(&text);
            let tx = (x + (row_w - w) / 2.0).min(x + row_w - w).max(0.0).floor();
            p.text_plain(&text, tx, y, 0xFF_FFFF, true);
        }
        (y + LINE_HEIGHT + ROW_SPACING, failed)
    } else {
        (y, false)
    };
    #[cfg(not(feature = "asset_download"))]
    let retry = false;

    let done_w = if retry { COLUMN_W } else { row_w };
    if Button::new(x, y, done_w, WIDGET_HEIGHT, tr::done()).draw(p, ctx) {
        state.nav = Some(Screen::Controls);
    }
    #[cfg(feature = "asset_download")]
    if retry
        && Button::new(
            x + COLUMN_W + BIND_BUTTON_GAP,
            y,
            RESET_W,
            WIDGET_HEIGHT,
            BEDROCK_RETRY.get(),
        )
        .draw(p, ctx)
    {
        crate::client::bedrock_art::retry();
    }
}

pub(in crate::gui) fn draw_bind_tooltip(
    p: &mut Painter,
    lines: &[String],
    mx: f32,
    my: f32,
    vw: f32,
) {
    let w = lines
        .iter()
        .map(|l| p.atlas.font.width_str(l))
        .fold(0.0f32, f32::max);
    let h = lines.len() as f32 * LINE_HEIGHT + (lines.len() as f32 - 1.0);
    let (x, y) = crate::gui::tooltip::position_flat(mx, my, vw, w);
    p.fill(x - 3.0, y - 3.0, w + 6.0, h + 6.0, 0xF010_0010);
    for (i, line) in lines.iter().enumerate() {
        p.text_plain(line, x, y + i as f32 * (LINE_HEIGHT + 1.0), 0xFFFFFF, true);
    }
}

fn reset_all_options(state: &mut GuiState) {
    reset_video_options(&mut state.options);
    #[cfg(feature = "hud_editor")]
    reset_hud_toggles(state);
    reset_game_options(&mut state.options);
    reset_mouse_options(&mut state.options);
    #[cfg(feature = "audio")]
    {
        reset_audio_options(&mut state.options);
        crate::audio::set_volumes(&state.options.volumes);
        crate::audio::set_subtitles(state.options.show_subtitles);
        crate::audio::set_minutes_between_songs(state.options.music_frequency);
        crate::audio::devices::set_device(state.options.sound_device);
    }
    #[cfg(voice_chat)]
    {
        crate::gui::reset_options(&mut state.options, |key| key == "voiceChat");
        crate::voice_chat::set_enabled(state.options.voice_chat);
    }
    state.keybinds.reset_all();
    crate::gui::save_options(&state.options);
}

fn draw_reset_all(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    crate::gui::screens::dim_background(p, ctx.vw, ctx.vh);
    let buttons = [
        crate::gui::tooltip::translate("gui.cancel", &[]),
        RESET_ALL_YES.get().to_owned(),
    ];
    let chosen = crate::gui::confirmlink::draw_box(
        p,
        ctx,
        RESET_ALL_TITLE.get(),
        RESET_ALL_MESSAGE.get(),
        None,
        &buttons,
        COLUMN_W,
    );
    if chosen == Some(1) {
        reset_all_options(state);
    }
    if chosen.is_some() {
        state.confirm_reset_all = false;
    }
}

#[cfg(feature = "asset_download")]
fn draw_clear_assets(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    crate::gui::screens::dim_background(p, ctx.vw, ctx.vh);
    let buttons = [
        CLEAR_ASSETS_NO.get().to_owned(),
        CLEAR_ASSETS_YES.get().to_owned(),
    ];
    let chosen = crate::gui::confirmlink::draw_box(
        p,
        ctx,
        CLEAR_ASSETS_TITLE.get(),
        CLEAR_ASSETS_MESSAGE.get(),
        Some(CLEAR_ASSETS_WARNING.get()),
        &buttons,
        COLUMN_W,
    );
    match chosen {
        Some(1) => {
            #[cfg(target_arch = "wasm32")]
            if let Err(e) = crate::client::assets::clear_web_cache() {
                crate::log_warn!("assets", "could not clear the stored archive: {e}");
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                if let Err(e) = crate::client::assets::clear_native_cache() {
                    crate::log_warn!("assets", "the cached assets were not all cleared: {e}");
                }
                state.quit = true;
            }
            state.confirm_clear_assets = false;
        }
        Some(_) => state.confirm_clear_assets = false,
        None => {}
    }
}

pub fn draw_game(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    if state.confirm_clear_assets {
        draw_clear_assets(p, state, ctx);
        return;
    }

    draw_title(p, ctx, GAME_TITLE.get());

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let content_h = GAME_LIST_H;
    let list_input = scroll_masked(
        &mut state.game_scroll,
        &mut state.game_scroll_drag,
        ctx,
        left,
        BIG_W,
        (list_x, list_y, list_w, list_h),
        content_h,
    );
    let top = (list_y - state.game_scroll).floor();
    let list_ctx = &ctx.with_input(&list_input);
    let screen_ctx = ctx;
    let ctx = list_ctx;
    let clip = p.push_clip(list_x, list_y, list_w, list_h);

    let cell = |column: f32, row_y: f32| (left + column * COLUMN_STEP, top + row_y + ROW_INSET);
    let header = |p: &mut Painter, row_y: f32, text: &str| {
        let y = top + row_y + ROW_INSET + HEADER_PAD_TOP;
        p.text_plain(text, left, y, 0xFFFFFF, true);
    };

    let (x, y) = cell(0.0, Y_GAME_ROW_0);
    opt_toggle!(p, ctx, state; x, y, tr::auto_jump(), auto_jump);

    let (x, y) = cell(1.0, Y_GAME_ROW_0);
    let caption = generic_value(
        tr::main_hand(),
        if state.options.main_hand_left {
            tr::main_hand_left()
        } else {
            tr::main_hand_right()
        },
    );
    if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &caption).draw(p, ctx) {
        state.options.main_hand_left = !state.options.main_hand_left;
        crate::gui::save_options(&state.options);
    }

    let (x, y) = cell(0.0, Y_GAME_ROW_1);
    let caption = generic_value(
        SPRINT_MODE.get(),
        if state.options.toggle_sprint {
            tr::sprint_toggle()
        } else {
            tr::sprint_hold()
        },
    );
    if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &caption).draw(p, ctx) {
        state.options.toggle_sprint = !state.options.toggle_sprint;
        crate::gui::save_options(&state.options);
    }

    let (x, y) = cell(1.0, Y_GAME_ROW_1);
    opt_toggle!(p, ctx, state; x, y, DOUBLE_TAP_SPRINT.get(), double_tap_sprint);

    let (x, y) = cell(0.0, Y_GAME_ROW_2);
    opt_toggle!(p, ctx, state; x, y, ALWAYS_OP_ITEMS.get(), always_show_op_items);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let (x, y) = cell(1.0, Y_GAME_ROW_2);
        opt_toggle!(p, ctx, state; x, y, LOG_EVERYTHING.get(), log_everything);
    }

    header(p, Y_CHAT_HEADER, tr::chat_header());

    let (x, y) = cell(0.0, Y_CHAT_ROW_0);
    let can_sign = signing_available(state);
    if can_sign {
        opt_toggle!(p, ctx, state; x, y, SIGNED_CHAT.get(), allow_signed_chat);
    } else {
        let caption = generic_value(SIGNED_CHAT.get(), tr::off());
        Button {
            active: false,
            ..Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &caption)
        }
        .draw(p, ctx);
        let reason_x = x + COLUMN_STEP;
        p.text_plain(
            SIGNED_CHAT_UNAVAILABLE.get(),
            reason_x,
            y + (WIDGET_HEIGHT - LINE_HEIGHT) / 2.0,
            0xA0A0A0,
            true,
        );
    }

    header(p, Y_TOAST_HEADER, TOAST_HEADER.get());

    let (x, y) = cell(0.0, Y_TOAST_ROW_0);
    opt_toggle!(p, ctx, state; x, y, tr::toast_advancement(), toast_advancement);
    let (x, y) = cell(1.0, Y_TOAST_ROW_0);
    opt_toggle!(p, ctx, state; x, y, TOAST_RECIPE.get(), toast_recipe);
    let (x, y) = cell(0.0, Y_TOAST_ROW_1);
    opt_toggle!(p, ctx, state; x, y, TOAST_SYSTEM.get(), toast_system);

    let (x, y) = cell(1.0, Y_TOAST_ROW_1);
    opt_slider!(p, ctx, state; x, y, TOAST_TIME_SLIDER_ID, toast_time,
        crate::gui::TOAST_TIME_MIN, crate::gui::TOAST_TIME_MAX, toast_time_label);

    #[cfg(feature = "skins")]
    {
        header(p, Y_SKIN_HEADER, SKIN_HEADER.get());
        let rows = [Y_SKIN_ROW_0, Y_SKIN_ROW_1, Y_SKIN_ROW_2, Y_SKIN_ROW_3];
        for (i, (label, bit)) in skin_part_labels()
            .into_iter()
            .zip(crate::gui::MODEL_PART_KEYS.map(|(_, bit)| bit))
            .enumerate()
        {
            let (x, y) = cell((i % 2) as f32, rows[i / 2]);
            let mut on = state.options.skin_parts & (1 << bit) != 0;
            if toggle(p, ctx, x, y, label, &mut on) {
                state.options.skin_parts ^= 1 << bit;
                crate::gui::save_options(&state.options);
            }
        }
    }

    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    {
        header(p, Y_STORAGE_HEADER, STORAGE_HEADER.get());
        let (x, y) = cell(0.0, Y_STORAGE_ROW_0);
        if Button::new(x, y, BIG_W, WIDGET_HEIGHT, CLEAR_ASSETS.get()).draw(p, ctx) {
            state.confirm_clear_assets = true;
        }
    }

    #[cfg(feature = "benchmark_feature")]
    let benchmark_tooltip = {
        let (x, y) = cell(0.0, Y_GAME_BENCHMARK_ROW);
        let blocked = benchmark_blocked(state);
        let button = Button {
            active: blocked.is_none(),
            ..Button::new(x, y, BIG_W, WIDGET_HEIGHT, BENCHMARK.get())
        };
        if button.draw(p, ctx) {
            state.benchmark.start();
            state.nav = Some(Screen::Benchmark);
        }
        blocked.zip(
            ctx.mouse()
                .filter(|_| ctx.hovering(x, y, BIG_W, WIDGET_HEIGHT)),
        )
    };

    let (x, y) = cell(0.0, Y_GAME_RESET_ROW);
    if Button::new(x, y, BIG_W, WIDGET_HEIGHT, RESET_GAME.get()).draw(p, ctx) {
        reset_game_options(&mut state.options);
        crate::gui::save_options(&state.options);
    }

    p.pop_clip(clip);
    #[cfg(feature = "benchmark_feature")]
    if let Some((reason, m)) = benchmark_tooltip {
        draw_bind_tooltip(p, &[reason.to_owned()], m.x, m.y, ctx.vw);
    }
    draw_scrollbar(p, state.game_scroll, left, BIG_W, list_y, list_h, content_h);

    if draw_done(p, screen_ctx) {
        state.nav = Some(Screen::Options);
    }
}

#[cfg(feature = "benchmark_feature")]
fn benchmark_blocked(state: &GuiState) -> Option<&'static str> {
    if !state.options_parent.is_menu() {
        return Some(BENCHMARK_IN_WORLD.get());
    }
    #[cfg(feature = "shader_support")]
    if state.shaderpacks.loaded.is_some() {
        return Some(BENCHMARK_SHADER_PACK.get());
    }
    None
}

#[cfg(feature = "audio")]
pub(in crate::gui) fn volume_slider(
    p: &mut Painter,
    options: &mut crate::gui::GuiOptions,
    ctx: &ScreenCtx,
    category: crate::audio::SoundCategory,
    x: f32,
    y: f32,
    w: f32,
) {
    let old = options.volumes[category.index()];
    let slider = Slider {
        id: VOLUME_SLIDER_ID_BASE + category.index() as u32,
        x,
        y,
        w,
        h: WIDGET_HEIGHT,
        min: 0,
        max: 100,
        value: old as i32,
        label: |v| percent_or_off(category.label(), v),
    };
    let new = slider.draw(p, ctx).clamp(0, 100) as u32;
    if new != old {
        options.volumes[category.index()] = new;
        crate::gui::save_options(options);
        crate::audio::set_volumes(&options.volumes);
        crate::audio::preview(category, new);
    }
}

#[cfg(feature = "audio")]
pub fn draw_audio(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    use crate::audio::category::SoundCategory;

    draw_title(p, ctx, AUDIO_TITLE.get());

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let (list_x, list_y, list_w, list_h) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let content_h = AUDIO_LIST_H;
    let list_input = scroll_masked(
        &mut state.video_scroll,
        &mut state.video_scroll_drag,
        ctx,
        left,
        BIG_W,
        (list_x, list_y, list_w, list_h),
        content_h,
    );
    let top = (list_y - state.video_scroll).floor();
    let screen_ctx = ctx;
    let ctx = &ctx.with_input(&list_input);
    let clip = p.push_clip(list_x, list_y, list_w, list_h);
    let cell = |column: f32, row_y: f32| (left + column * COLUMN_STEP, top + row_y + ROW_INSET);

    let (x, y) = cell(0.0, Y_AUDIO_MASTER);
    volume_slider(
        p,
        &mut state.options,
        ctx,
        SoundCategory::Master,
        x,
        y,
        BIG_W,
    );

    let rows = [
        Y_AUDIO_ROW_0,
        Y_AUDIO_ROW_1,
        Y_AUDIO_ROW_2,
        Y_AUDIO_ROW_3,
        Y_AUDIO_ROW_4,
    ];
    for (i, category) in SoundCategory::ALL
        .into_iter()
        .filter(|c| *c != SoundCategory::Master)
        .enumerate()
    {
        let row_y = rows[i / 2];
        let column = (i % 2) as f32;
        let (x, y) = cell(column, row_y);
        volume_slider(p, &mut state.options, ctx, category, x, y, COLUMN_W);
    }

    let (x, y) = cell(0.0, Y_AUDIO_SUBTITLES);
    let subtitles = crate::gui::tooltip::label!("options.showSubtitles");
    if toggle(p, ctx, x, y, subtitles, &mut state.options.show_subtitles) {
        crate::gui::save_options(&state.options);
        crate::audio::set_subtitles(state.options.show_subtitles);
    }

    let (x, y) = cell(0.0, Y_AUDIO_DEVICE);
    let device = generic_value(
        crate::gui::tooltip::label!("options.audioDevice"),
        &device_caption(state.options.sound_device),
    );
    if Button::new(x, y, BIG_W, WIDGET_HEIGHT, &device).draw(p, ctx) {
        let next = crate::audio::devices::next(state.options.sound_device);
        if next != state.options.sound_device {
            state.options.sound_device = next;
            crate::gui::save_options(&state.options);
            crate::audio::devices::set_device(next);
            crate::gui::widgets::play_click();
        }
    }

    let (x, y) = cell(0.0, Y_AUDIO_MUSIC);
    let frequency = generic_value(
        crate::gui::tooltip::label!("options.music_frequency"),
        music_frequency_caption(state.options.music_frequency),
    );
    if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &frequency).draw(p, ctx) {
        state.options.music_frequency = state.options.music_frequency.next();
        crate::gui::save_options(&state.options);
        crate::audio::set_minutes_between_songs(state.options.music_frequency);
    }
    let (x, y) = cell(1.0, Y_AUDIO_MUSIC);
    let music_toast = generic_value(
        crate::gui::tooltip::label!("options.musicToast"),
        music_toast_caption(state.options.music_toast),
    );
    if Button::new(x, y, COLUMN_W, WIDGET_HEIGHT, &music_toast).draw(p, ctx) {
        state.options.music_toast = state.options.music_toast.next();
        crate::gui::save_options(&state.options);
    }

    p.pop_clip(clip);
    draw_scrollbar(
        p,
        state.video_scroll,
        left,
        BIG_W,
        list_y,
        list_h,
        content_h,
    );

    if draw_done(p, screen_ctx) {
        state.nav = Some(Screen::Options);
    }
}

fn signing_available(state: &mut GuiState) -> bool {
    #[cfg(feature = "online_mode")]
    {
        use crate::gui::accountlist::AccountKind;
        state.profile.ensure_loaded();
        state
            .profile
            .accounts
            .active()
            .is_some_and(|a| a.kind == AccountKind::Microsoft)
    }
    #[cfg(not(feature = "online_mode"))]
    {
        let _ = state;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::GuiInput;
    use crate::gui::render::effective_gui_scale;
    use crate::gui::widgets::{slider_track_cursor, slider_value_from_mouse};

    const WIN_W: f32 = 1280.0;
    const WIN_H: f32 = 720.0;

    const CURSOR_PX: f32 = 520.0;

    fn feedback_step(option: u32) -> (f32, f32, i32) {
        let scale = effective_gui_scale(WIN_W, WIN_H, option);
        let x = centered_x(WIN_W / scale);
        let mouse_x = CURSOR_PX / scale;
        let max = auto_gui_scale(WIN_W, WIN_H) as i32;
        (
            scale,
            mouse_x,
            slider_value_from_mouse(mouse_x, x, WIDGET_WIDTH_BIG, 0, max),
        )
    }

    #[test]
    fn the_scale_feedback_loop_oscillates() {
        let mut option = 0u32;
        let mut seen = Vec::new();
        for _ in 0..8 {
            option = feedback_step(option).2.max(0) as u32;
            seen.push(option);
        }
        assert_eq!(seen, vec![1, 0, 1, 0, 1, 0, 1, 0]);
    }

    #[test]
    #[cfg(not(feature = "mobile_ui"))]
    fn a_scale_change_ends_the_drag() {
        const ID: u32 = GUI_SCALE_SLIDER_ID;
        let mut option = 0u32;
        let mut values = Vec::new();
        let mut scales = Vec::new();
        for frame in 0..8 {
            let (scale, mouse_x, from_mouse) = feedback_step(option);
            let x = centered_x(WIN_W / scale);
            let hovered = mouse_x >= x && mouse_x < x + WIDGET_WIDTH_BIG;
            let input = GuiInput {
                scale,
                left_click: frame == 0,
                left_down: true,
                ..Default::default()
            };
            if slider_track_cursor(ID, scale, hovered, &input) {
                option = from_mouse.max(0) as u32;
            }
            values.push(option);
            scales.push(scale);
        }
        slider_track_cursor(
            ID,
            1.0,
            false,
            &GuiInput {
                left_release: true,
                ..Default::default()
            },
        );

        assert_eq!(values, vec![1; 8]);
        assert_eq!(scales, vec![3.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn layout_follows_header_and_footer_layout() {
        assert_eq!(LAYOUT.title_y(), 12.0);
        assert_eq!(LAYOUT.content_y(480.0, WIDGET_HEIGHT), 63.0);
        assert_eq!(LAYOUT.footer_y(480.0), 454.0);
        assert_eq!(centered_x(854.0), 327.0);
    }

    #[test]
    fn short_window_pulls_the_content_up() {
        assert_eq!(LAYOUT.content_y(100.0, WIDGET_HEIGHT), 47.0);
    }

    #[test]
    fn video_grid_stacks_like_the_options_list() {
        const TOP: f32 = DISPLAY_TOP_ROW_H;
        assert_eq!(Y_DISPLAY_TOP_ROW, 13.0);
        assert_eq!(Y_DISPLAY_ROW_0, 13.0 + TOP);
        assert_eq!(Y_DISPLAY_ROW_1, 38.0 + TOP);
        assert_eq!(Y_DISPLAY_ROW_2, 63.0 + TOP);
        assert_eq!(Y_DISPLAY_ROW_3, 88.0 + TOP);
        assert_eq!(Y_DISPLAY_ROW_4, 113.0 + TOP);
        assert_eq!(Y_DISPLAY_ROW_5, 138.0 + TOP);
        assert_eq!(Y_QUALITY_HEADER, 163.0 + TOP);
        assert_eq!(Y_QUALITY_ROW_0, 194.0 + TOP);
        const EXTRA_ROWS: f32 = cfg!(feature = "builtin_shaders") as u32 as f32
            + cfg!(any(feature = "builtin_shaders", feature = "render_lod")) as u32 as f32
            + OWN_TOGGLE_ROWS as f32
            + cfg!(feature = "render_scale") as u32 as f32;
        assert_eq!(Y_RESET_ROW, 344.0 + TOP + EXTRA_ROWS * ROW_H);
        assert_eq!(VIDEO_CONTENT_H, Y_RESET_ROW + ROW_H);
    }

    #[test]
    fn scroller_height_follows_the_scroll_area() {
        assert_eq!(scroller_height(200.0, 400.0), 100.0);
        assert_eq!(scroller_height(200.0, 4000.0), SCROLLBAR_MIN_H);
        assert_eq!(scroller_height(200.0, 205.0), 192.0);
        assert_eq!(scroller_height(20.0, 400.0), SCROLLBAR_MIN_H);
    }

    #[test]
    fn scroller_travels_the_whole_track() {
        let (list_y, list_h, content_h) = (33.0, 200.0, 400.0);
        let max_scroll = content_h - list_h;
        let h = scroller_height(list_h, content_h);
        assert_eq!(scroller_y(0.0, max_scroll, list_y, list_h, h), list_y);
        assert_eq!(
            scroller_y(max_scroll, max_scroll, list_y, list_h, h),
            list_y + list_h - h
        );
    }

    #[test]
    #[cfg(not(any(feature = "builtin_shaders", feature = "render_scale")))]
    fn a_tall_window_has_nothing_to_scroll() {
        let (_, _, _, list_h) = LAYOUT.content_rect(854.0, 480.0);
        assert_eq!(list_h, 414.0);
        assert!(VIDEO_LIST_H < list_h);
    }

    #[test]
    fn video_columns_span_the_big_row() {
        let left = (854.0f32 / 2.0 - GRID_LEFT_OFFSET).floor();
        assert_eq!(left, 272.0);
        assert_eq!(left + COLUMN_STEP + COLUMN_W, left + BIG_W);
    }

    #[test]
    fn fov_label_matches_the_option_stringifier() {
        assert_eq!(fov_label(70), "FOV: Normal");
        assert_eq!(fov_label(110), "FOV: Quake Pro");
        assert_eq!(fov_label(90), "FOV: 90");
        assert_eq!(fov_label(30), "FOV: 30");
    }

    #[test]
    fn label_matches_the_option_stringifier() {
        assert_eq!(gui_scale_label(0), "GUI Scale: Auto");
        assert_eq!(gui_scale_label(3), "GUI Scale: 3");
    }

    #[test]
    fn max_framerate_label_matches_vanilla() {
        assert_eq!(max_framerate_label(10), "Max Framerate: 10 fps");
        assert_eq!(max_framerate_label(144), "Max Framerate: 144 fps");
        assert_eq!(max_framerate_label(260), "Max Framerate: Unlimited");
    }

    #[test]
    fn render_distance_label_matches_the_option_stringifier() {
        assert_eq!(
            render_distance_label(RENDER_DISTANCE_MIN),
            "Render Distance: 2 Chunks"
        );
        assert_eq!(render_distance_label(12), "Render Distance: 12 Chunks");
        assert_eq!(
            render_distance_label(RENDER_DISTANCE_MAX),
            "Render Distance: 32 Chunks"
        );
    }

    #[test]
    fn a_zero_percentage_reads_as_off() {
        assert_eq!(percent_or_off("Master Volume", 0), "Master Volume: OFF");
        assert_eq!(percent_or_off("Music", 55), "Music: 55%");
        assert_eq!(percent_or_off("Voice", 100), "Voice: 100%");
    }

    #[cfg(feature = "audio")]
    #[test]
    fn saved_volume_keys_match_vanillas_sound_category_names() {
        use crate::audio::category::SoundCategory;
        assert_eq!(
            format!("soundCategory_{}", SoundCategory::Master.key()),
            "soundCategory_master"
        );
        assert_eq!(
            format!("soundCategory_{}", SoundCategory::Records.key()),
            "soundCategory_record"
        );
        assert_eq!(
            format!("soundCategory_{}", SoundCategory::Voice.key()),
            "soundCategory_voice"
        );
    }

    #[cfg(feature = "audio")]
    #[test]
    fn a_saved_volume_percentage_round_trips_through_json() {
        use crate::audio::category::SoundCategory;
        use crate::gui::VOLUME_DEFAULT;

        let key = format!("soundCategory_{}", SoundCategory::Music.key());
        let json = serde_json::json!({ key.clone(): 63u32 });
        let value = |k: &str| json.get(k).cloned();

        let read_back = value(&key)
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(VOLUME_DEFAULT)
            .min(100);
        assert_eq!(read_back, 63);

        let missing = value("soundCategory_weather")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(VOLUME_DEFAULT)
            .min(100);
        assert_eq!(missing, VOLUME_DEFAULT);
    }
}
