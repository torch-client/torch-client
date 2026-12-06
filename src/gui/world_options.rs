use crate::gui::focus;
use crate::gui::menu;
use crate::gui::op_blocks::{cycle, on_off, step};
use crate::gui::options::{LAYOUT, draw_scrollbar, draw_title, generic_value, scroll_masked};
use crate::gui::painter::Painter;
use crate::gui::tooltip::{label, translate};
use crate::gui::widgets::{self, Button, FOOTER_GAP, FOOTER_W, WIDGET_HEIGHT, centered_row_x};
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::session::{GAME_MASTER_LEVEL, SharedMutex};
use crate::text::{Span, Style};

const WIDGET_W: f32 = 150.0;
#[cfg(singleplayer)]
const WIDE_W: f32 = 308.0;
const LOCK_W: f32 = 20.0;
const COLUMN_GAP: f32 = 8.0;
const ROW_GAP: f32 = 4.0;
const CELL_PADDING: f32 = 8.0;
const CONTENT_SPACING: f32 = 8.0;
const HEADER_PADDING: f32 = 4.0;
const HEADER_H: f32 = crate::text::LINE_HEIGHT + 2.0 * HEADER_PADDING;
const GRID_W: f32 = 2.0 * WIDGET_W + COLUMN_GAP;
const CONFIRM_BUTTON_W: f32 = 150.0;
const TOOLTIP_W: f32 = 170.0;
const DIFFICULTIES: [u8; 4] = [0, 1, 2, 3];

#[derive(Default)]
pub struct State {
    opened: bool,
    parent: Screen,
    initial_difficulty: u8,
    wanted_difficulty: u8,
    seen_difficulty: u8,
    initial_locked: bool,
    wanted_locked: bool,
    gamemaster: bool,
    lock_prompt: bool,
    #[cfg(singleplayer)]
    port_box: widgets::TextBox,
    scroll: f32,
    scroll_drag: Option<f32>,
}

struct World {
    difficulty: u8,
    locked: bool,
    hardcore: bool,
    gamemaster: bool,
    #[cfg(singleplayer)]
    host: Option<(crate::singleplayer::store::GameMode, bool)>,
    #[cfg(singleplayer)]
    gamemode: crate::session::Gamemode,
}

impl World {
    fn read(
        shared: &SharedMutex,
        op_level: u8,
        hardcore: bool,
        gamemode: crate::session::Gamemode,
    ) -> World {
        #[cfg(not(singleplayer))]
        let _ = gamemode;
        let locked = shared
            .lock()
            .unwrap()
            .session
            .server_info
            .difficulty_locked
            .unwrap_or(false);
        World {
            difficulty: crate::client::tracking::difficulty(),
            locked,
            hardcore,
            gamemaster: op_level >= GAME_MASTER_LEVEL,
            #[cfg(singleplayer)]
            host: crate::singleplayer::backend::host_settings(),
            #[cfg(singleplayer)]
            gamemode,
        }
    }

    fn is_host(&self) -> bool {
        #[cfg(singleplayer)]
        return self.host.is_some();
        #[cfg(not(singleplayer))]
        false
    }

    fn difficulty_locked(&self) -> bool {
        self.locked || self.hardcore
    }
}

impl State {
    #[allow(
        dead_code,
        reason = "nothing opens the screen yet; see the module docs"
    )]
    pub fn open(&mut self, parent: Screen) {
        self.opened = false;
        self.parent = parent;
    }

    fn init(&mut self, world: &World) {
        *self = State {
            opened: true,
            parent: self.parent,
            initial_difficulty: world.difficulty,
            wanted_difficulty: world.difficulty,
            seen_difficulty: world.difficulty,
            initial_locked: world.difficulty_locked(),
            wanted_locked: world.difficulty_locked(),
            gamemaster: world.gamemaster,
            #[cfg(singleplayer)]
            port_box: widgets::TextBox::bordered(32, &translate("lanServer.port", &[])).plain(),
            ..State::default()
        };
    }

    pub fn close(&mut self) -> Screen {
        self.opened = false;
        let parent = std::mem::take(&mut self.parent);
        if parent == Screen::None {
            Screen::Pause
        } else {
            parent
        }
    }

    fn has_changes(&self) -> bool {
        self.wanted_difficulty != self.initial_difficulty
            || self.wanted_locked != self.initial_locked
    }
}

enum Action {
    Apply,
    Close,
    #[cfg(singleplayer)]
    GameRules,
}

pub fn draw(
    p: &mut Painter,
    state: &mut GuiState,
    ctx: &ScreenCtx,
    shared: &SharedMutex,
    op_level: u8,
    hardcore: bool,
    gamemode: crate::session::Gamemode,
) {
    let world = World::read(shared, op_level, hardcore, gamemode);
    let st = &mut state.world_options;
    if !st.opened {
        st.init(&world);
    }

    let lost = st.gamemaster && !world.gamemaster;
    st.gamemaster = world.gamemaster;
    if lost && !world.is_host() {
        let back = st.close();
        state.nav = Some(back);
        return;
    }
    if world.difficulty != st.seen_difficulty {
        st.seen_difficulty = world.difficulty;
        st.initial_difficulty = world.difficulty;
        st.wanted_difficulty = world.difficulty;
    }

    crate::gui::screens::dim_background(p, ctx.vw, ctx.vh);
    if st.lock_prompt {
        lock_prompt(p, state, ctx, shared);
        return;
    }

    let mut action = None;
    let mut tip: Option<String> = None;
    let host = world.is_host();

    let general_h = HEADER_H
        + if host {
            4.0 * (ROW_GAP + WIDGET_HEIGHT)
        } else {
            2.0 * (ROW_GAP + WIDGET_HEIGHT)
        };
    let multiplayer_h = HEADER_H + 2.0 * (ROW_GAP + WIDGET_HEIGHT);
    let mut content_h = general_h + 2.0 * CELL_PADDING;
    if host {
        content_h += CONTENT_SPACING + multiplayer_h + 2.0 * CELL_PADDING;
    }
    let content_w = GRID_W + 2.0 * CELL_PADDING;
    let (lx, ly, lw, lh) = LAYOUT.content_rect(ctx.vw, ctx.vh);
    let left = centered_row_x(ctx.vw, content_w);
    let input = scroll_masked(
        &mut st.scroll,
        &mut st.scroll_drag,
        ctx,
        left,
        content_w,
        (lx, ly, lw, lh),
        content_h,
    );
    menu::list_background(p, lx, ly, lw, lh, st.scroll);
    let list = ctx.with_input(&input);
    let gx = left + CELL_PADDING;
    let mut y = (ly - st.scroll).floor() + CELL_PADDING;
    let clip = p.push_clip(lx, ly, lw, lh);

    category_header(p, label!("options.worldOptions.general.title"), gx, y);
    y += HEADER_H + ROW_GAP;
    let mut column = 0;
    #[cfg(singleplayer)]
    if let Some((game_mode, allow_commands)) = world.host {
        host_rows(
            p,
            &list,
            &mut tip,
            gx,
            &mut y,
            &world,
            game_mode,
            allow_commands,
        );
        column = 1;
    }

    let (dx, dy) = cell(gx, &mut y, &mut column);
    let (difficulty_active, difficulty_tip) = if !world.gamemaster && !host {
        (
            false,
            Some("options.worldOptions.difficulty.disabled.operator.tooltip"),
        )
    } else if world.locked {
        (
            false,
            Some("options.worldOptions.difficulty.disabled.locked.tooltip"),
        )
    } else if world.hardcore {
        (
            false,
            Some("options.worldOptions.difficulty.disabled.hardcore.tooltip"),
        )
    } else {
        (true, None)
    };
    let caption = generic_value(
        label!("options.difficulty"),
        &difficulty_name(st.wanted_difficulty),
    );
    let button = Button {
        active: difficulty_active,
        ..Button::new(dx, dy, WIDGET_W - LOCK_W, WIDGET_HEIGHT, &caption)
    };
    let delta = cycle(p, &list, &button);
    if delta != 0 {
        st.wanted_difficulty = step(&DIFFICULTIES, st.wanted_difficulty, delta);
    }
    if let Some(key) = difficulty_tip
        && list.hovering(dx, dy, WIDGET_W - LOCK_W, WIDGET_HEIGHT)
    {
        tip = Some(translate(key, &[]));
    }
    if lock_button(
        p,
        &list,
        dx + WIDGET_W - LOCK_W,
        dy,
        st.wanted_locked,
        difficulty_active,
    ) {
        st.wanted_locked = !st.wanted_locked;
    }

    let (rx, ry) = cell(gx, &mut y, &mut column);
    #[cfg(singleplayer)]
    let (rules_hardcore, rules_allowed) = match world.host {
        Some((_, allow_commands)) => (world.hardcore, allow_commands),
        None => (false, world.gamemaster),
    };
    #[cfg(not(singleplayer))]
    let (rules_hardcore, rules_allowed) = (false, false);
    let button = Button {
        active: !rules_hardcore && rules_allowed,
        ..Button::new(
            rx,
            ry,
            WIDGET_W,
            WIDGET_HEIGHT,
            label!("editGamerule.inGame.button"),
        )
    };
    if button.draw(p, &list) {
        #[cfg(singleplayer)]
        {
            action = Some(Action::GameRules);
        }
    }
    if list.hovering(rx, ry, WIDGET_W, WIDGET_HEIGHT) {
        if rules_hardcore {
            tip = Some(translate(
                "editGamerule.inGame.disabled.hardcore.tooltip",
                &[],
            ));
        } else if !rules_allowed && cfg!(singleplayer) {
            tip = Some(translate("editGamerule.inGame.disabled.tooltip", &[]));
        }
    }

    let (sx, sy) = cell(gx, &mut y, &mut column);
    let button = Button {
        active: false,
        ..Button::new(
            sx,
            sy,
            WIDGET_W,
            WIDGET_HEIGHT,
            label!("restrictions_screen.button"),
        )
    };
    button.draw(p, &list);

    #[cfg(singleplayer)]
    if host {
        y += -ROW_GAP + CELL_PADDING + CONTENT_SPACING + CELL_PADDING;
        multiplayer_rows(
            p,
            &list,
            &mut tip,
            gx,
            y,
            &world,
            &mut state.world_options.port_box,
        );
    }
    p.pop_clip(clip);
    let st = &mut state.world_options;
    draw_scrollbar(p, st.scroll, left, content_w, ly, lh, content_h);

    let footer_x = centered_row_x(ctx.vw, 2.0 * FOOTER_W + FOOTER_GAP);
    let footer_y = LAYOUT.footer_y(ctx.vh);
    let apply = Button {
        active: st.has_changes(),
        ..Button::new(
            footer_x,
            footer_y,
            FOOTER_W,
            WIDGET_HEIGHT,
            label!("menu.multiplayerOptions.applyChanges"),
        )
    };
    if apply.draw(p, ctx) {
        action = Some(Action::Apply);
    }
    let cancel = Button::new(
        footer_x + FOOTER_W + FOOTER_GAP,
        footer_y,
        FOOTER_W,
        WIDGET_HEIGHT,
        label!("gui.cancel"),
    );
    if cancel.draw(p, ctx) || ctx.input.escape {
        action = Some(Action::Close);
    }

    draw_title(p, ctx, label!("options.worldOptions.title"));
    if let Some(text) = tip {
        hover_tooltip(p, ctx, &text);
    }

    match action {
        Some(Action::Apply) if st.wanted_locked != st.initial_locked => st.lock_prompt = true,
        Some(Action::Apply) => {
            apply_changes(st, shared);
            let back = st.close();
            state.nav = Some(back);
        }
        Some(Action::Close) => state.nav = Some(st.close()),
        #[cfg(singleplayer)]
        Some(Action::GameRules) => {
            state.worlds.gamerules.open_in_world(world.gamemaster);
            let mut s = shared.lock().unwrap();
            s.session.gamerule_values = None;
            s.session.request_gamerule_values = true;
            state.nav = Some(Screen::InWorldGameRules);
        }
        None => {}
    }
}

#[cfg(singleplayer)]
#[allow(clippy::too_many_arguments)]
fn host_rows(
    p: &mut Painter,
    ctx: &ScreenCtx,
    tip: &mut Option<String>,
    gx: f32,
    y: &mut f32,
    world: &World,
    game_mode: crate::singleplayer::store::GameMode,
    allow_commands: bool,
) {
    use crate::session::Gamemode;
    use crate::singleplayer::store::GameMode;

    let default_mode = match game_mode {
        GameMode::Creative => Gamemode::Creative,
        GameMode::Survival | GameMode::Hardcore => Gamemode::Survival,
    };
    let personal_mode = world.gamemode;
    let unsupported = crate::gui::worlds::unsupported_text();

    let rows = [
        (label!("options.worldOptions.game_mode"), default_mode),
        (
            label!("options.worldOptions.personal_game_mode"),
            personal_mode,
        ),
    ];
    for (caption, mode) in rows {
        let text = generic_value(caption, crate::gui::hud::gamemode_name(mode));
        Button {
            active: false,
            ..Button::new(gx, *y, WIDE_W, WIDGET_HEIGHT, &text)
        }
        .draw(p, ctx);
        if ctx.hovering(gx, *y, WIDE_W, WIDGET_HEIGHT) {
            *tip = Some(if world.hardcore {
                translate("options.worldOptions.game_mode.disabled.tooltip", &[])
            } else {
                unsupported.clone()
            });
        }
        *y += WIDGET_HEIGHT + ROW_GAP;
    }

    let text = generic_value(label!("selectWorld.allowCommands"), on_off(allow_commands));
    Button {
        active: false,
        ..Button::new(gx, *y, WIDGET_W, WIDGET_HEIGHT, &text)
    }
    .draw(p, ctx);
    if ctx.hovering(gx, *y, WIDGET_W, WIDGET_HEIGHT) {
        *tip = Some(if world.hardcore {
            translate("options.worldOptions.allow_commands.disabled.tooltip", &[])
        } else {
            unsupported
        });
    }
}

#[cfg(singleplayer)]
fn multiplayer_rows(
    p: &mut Painter,
    ctx: &ScreenCtx,
    tip: &mut Option<String>,
    gx: f32,
    mut y: f32,
    world: &World,
    port_box: &mut widgets::TextBox,
) {
    category_header(p, label!("options.worldOptions.multiplayer.title"), gx, y);
    y += HEADER_H + ROW_GAP;
    let right = gx + WIDGET_W + COLUMN_GAP;

    let text = generic_value(label!("menu.multiplayerOptions.lan"), on_off(false));
    Button {
        active: false,
        ..Button::new(gx, y, WIDGET_W, WIDGET_HEIGHT, &text)
    }
    .draw(p, ctx);
    if ctx.hovering(gx, y, WIDGET_W, WIDGET_HEIGHT) {
        *tip = Some(crate::gui::worlds::unsupported_text());
    }
    focus::next(false);
    port_box.draw(p, right, y, WIDGET_W, WIDGET_HEIGHT);
    if ctx.hovering(right, y, WIDGET_W, WIDGET_HEIGHT) {
        *tip = Some(translate("lanServer.port", &[]));
    }
    y += WIDGET_HEIGHT + ROW_GAP;

    let text = generic_value(
        label!("options.worldOptions.guest.command_access"),
        on_off(false),
    );
    Button {
        active: false,
        ..Button::new(gx, y, WIDGET_W, WIDGET_HEIGHT, &text)
    }
    .draw(p, ctx);
    if ctx.hovering(gx, y, WIDGET_W, WIDGET_HEIGHT) {
        *tip = Some(translate(
            "options.worldOptions.guest.command_access.disabled.scope.tooltip",
            &[],
        ));
    }
    let text = generic_value(
        label!("options.worldOptions.guest.force_game_mode"),
        on_off(true),
    );
    Button {
        active: false,
        ..Button::new(right, y, WIDGET_W, WIDGET_HEIGHT, &text)
    }
    .draw(p, ctx);
    if ctx.hovering(right, y, WIDGET_W, WIDGET_HEIGHT) {
        let key = if world.hardcore {
            "options.worldOptions.guest.force_game_mode.off.hardcore.tooltip"
        } else {
            "options.worldOptions.guest.force_game_mode.off.scope.tooltip"
        };
        *tip = Some(translate(key, &[]));
    }
}

fn lock_prompt(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx, shared: &SharedMutex) {
    let st = &mut state.world_options;
    let buttons = [translate("gui.yes", &[]), translate("gui.no", &[])];
    let message = translate(
        "difficulty.lock.question",
        &[difficulty_name(st.wanted_difficulty)],
    );
    let chosen = crate::gui::confirmlink::draw_box(
        p,
        ctx,
        &translate("difficulty.lock.title", &[]),
        &message,
        None,
        &buttons,
        CONFIRM_BUTTON_W,
    );
    match chosen {
        Some(0) => {
            st.lock_prompt = false;
            apply_changes(st, shared);
            let back = st.close();
            state.nav = Some(back);
        }
        Some(_) => st.lock_prompt = false,
        None if ctx.input.escape => st.lock_prompt = false,
        None => {}
    }
}

fn apply_changes(st: &State, shared: &SharedMutex) {
    let mut s = shared.lock().unwrap();
    if st.wanted_difficulty != st.initial_difficulty {
        s.session.difficulty_request = Some(st.wanted_difficulty);
    }
    if st.wanted_locked != st.initial_locked {
        s.session.lock_difficulty_request = true;
    }
}

fn cell(gx: f32, y: &mut f32, column: &mut usize) -> (f32, f32) {
    let at = (gx + *column as f32 * (WIDGET_W + COLUMN_GAP), *y);
    *column += 1;
    if *column == 2 {
        *column = 0;
        *y += WIDGET_HEIGHT + ROW_GAP;
    }
    at
}

fn category_header(p: &mut Painter, text: &str, gx: f32, y: f32) {
    let spans = [Span {
        text: text.into(),
        style: Style {
            bold: true,
            underline: true,
            ..Style::colored(0xFFFFFF)
        },
    }];
    let w = p.atlas.font.width(&spans) + 2.0 * HEADER_PADDING;
    let x = gx + ((GRID_W - w) / 2.0).floor();
    p.text(&spans, x + HEADER_PADDING, y + HEADER_PADDING, true);
}

fn difficulty_name(id: u8) -> String {
    let key = match id {
        0 => "options.difficulty.peaceful",
        1 => "options.difficulty.easy",
        2 => "options.difficulty.normal",
        _ => "options.difficulty.hard",
    };
    translate(key, &[])
}

fn lock_button(
    p: &mut Painter,
    ctx: &ScreenCtx,
    x: f32,
    y: f32,
    locked: bool,
    active: bool,
) -> bool {
    let hovered = ctx.hovering(x, y, LOCK_W, WIDGET_HEIGHT);
    let focused = focus::next(active) && focus::by_keyboard();
    let sprite = match (locked, active, hovered || focused) {
        (true, false, _) => "widget/locked_button_disabled",
        (true, true, true) => "widget/locked_button_highlighted",
        (true, true, false) => "widget/locked_button",
        (false, false, _) => "widget/unlocked_button_disabled",
        (false, true, true) => "widget/unlocked_button_highlighted",
        (false, true, false) => "widget/unlocked_button",
    };
    p.sprite(sprite, x, y, LOCK_W, WIDGET_HEIGHT);
    let clicked = active && widgets::click_in(ctx, x, y, LOCK_W, WIDGET_HEIGHT);
    #[cfg(not(feature = "mobile_ui"))]
    if clicked {
        focus::claim();
    }
    let pressed = clicked || (active && focused && ctx.input.select);
    #[cfg(feature = "audio")]
    if pressed {
        widgets::play_click();
    }
    pressed
}

fn hover_tooltip(p: &mut Painter, ctx: &ScreenCtx, text: &str) {
    if let Some(m) = ctx.mouse() {
        let lines = p
            .atlas
            .font
            .wrap(&[Span::colored(text, 0xFFFFFF)], TOOLTIP_W);
        crate::gui::tooltip::draw_lines(p, &lines, m.x, m.y, ctx.vw, ctx.vh);
    }
}
