pub mod aim;
#[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
pub mod art;
pub mod bedrock;
#[cfg(any(target_os = "android", test))]
pub mod gyro;
pub mod look;
pub mod mouse;
pub mod pad;
pub mod pointer;

use bevy::input::ButtonInput;
use bevy::input::mouse::MouseButton;
use bevy::input::touch::Touches;
use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::gui::hud_layout::{ElementId, Hud, Rect, Transforms};
use crate::gui::painter::Painter;
use crate::gui::render::effective_gui_scale;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::renderer::input::{CameraAngles, CameraView, FreecamTouch, apply_look};
use crate::renderer::systems::Shared;
use crate::session::{
    Gamemode, MOVE_BACK, MOVE_DESCEND, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK,
    MOVE_SPRINT, TapHold,
};
use bedrock::Key;
use look::{LastTap, LookTrack, MobileConfig, ZoomTaps};
use pad::{Cell, Control, Layout, Movement, PadState, Stick};
use pointer::{Pointer, PointerId};

struct Owner {
    id: PointerId,
    claim: Claim,
    seen: bool,
}

#[derive(Clone, Copy)]
enum Claim {
    Pad(Cell),
    Stick {
        at: Vec2,
    },
    DPad {
        cell: (i8, i8),
        sprint: bool,
    },
    Key(Key),
    Use,
    Attack,
    Hotbar,
    Chat,
    #[cfg(feature = "module_panel")]
    Modules,
    #[cfg(lua_mods)]
    ModKey(u8),
    Look(LookTrack),
    LookOnly(LookTrack),
    Zoom(LookTrack),
}

impl Claim {
    fn new(control: Control, pos: Vec2, now: f32, stick_at: impl FnOnce() -> Vec2) -> Claim {
        match control {
            Control::Pad(cell) => Claim::Pad(cell),
            Control::Stick => Claim::Stick { at: stick_at() },
            Control::DPad => Claim::DPad {
                cell: (0, 0),
                sprint: false,
            },
            Control::Key(key) => Claim::Key(key),
            Control::Use => Claim::Use,
            Control::Attack => Claim::Attack,
            Control::Hotbar(_) => Claim::Hotbar,
            Control::Chat => Claim::Chat,
            #[cfg(feature = "module_panel")]
            Control::Modules => Claim::Modules,
            #[cfg(lua_mods)]
            Control::ModKey(slot) => Claim::ModKey(slot),
            Control::Look => Claim::Look(LookTrack::new(pos, now)),
            Control::LookOnly => Claim::LookOnly(LookTrack::new(pos, now)),
            Control::Zoom => Claim::Zoom(LookTrack::new(pos, now)),
        }
    }
}

#[derive(Default)]
pub struct MobileUi {
    pub cfg: MobileConfig,
    pad: PadState,
    pointers: Vec<Pointer>,
    owners: Vec<Owner>,
    held: Held,
    last_tap: Option<LastTap>,
    hold_hints: Vec<(Vec2, f32)>,
    zoom: ZoomTaps,
    #[cfg(target_os = "android")]
    gyro: gyro::Gyro,
    holds: u32,
    seen_respawns: u32,
    flying: bool,
}

#[derive(Default)]
struct Held {
    cells: u16,
    use_button: bool,
    attack_button: bool,
    stick_at: Option<Vec2>,
    dpad: Option<(i8, i8)>,
    dpad_sprint: bool,
    keys: u16,
    #[cfg(lua_mods)]
    mod_keys: u16,
}

impl MobileUi {
    fn pressed(&self, i: usize) -> bool {
        self.held.cells & (1 << i) != 0
    }

    fn release_all(&mut self) {
        self.owners.clear();
        self.held = Held::default();
        self.last_tap = None;
        self.hold_hints.clear();
        crate::modules::zoom::set_touch(self.zoom.latched);
    }
}

pub fn register(app: &mut App) {
    app.add_systems(
        Update,
        mobile_input
            .before(crate::renderer::intent::publish)
            .before(crate::renderer::input::freecam_movement)
            .before(crate::renderer::FrameViewSystems)
            .after(crate::gui::render::collect_input)
            .before(crate::gui::render::draw_gui)
            .run_if(pad_is_drawn),
    );
    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    art::register(app);
    #[cfg(target_os = "android")]
    mouse::register(app);
}

fn pad_is_drawn(state: Res<GuiState>) -> bool {
    #[cfg(feature = "hud_editor")]
    if state.screen == Screen::HudEditor {
        return true;
    }
    !state.in_menu()
}

#[allow(clippy::too_many_arguments)]
fn mobile_input(
    windows: Query<&Window, With<PrimaryWindow>>,
    touches: Res<Touches>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    shared: Res<Shared>,
    mut gui: ResMut<GuiState>,
    mut gui_input: ResMut<crate::gui::render::GuiInput>,
    mut angles: ResMut<CameraAngles>,
    mut camera_view: ResMut<CameraView>,
    mut debug_overlay: ResMut<crate::renderer::systems::ProfVisible>,
    mut intent: ResMut<crate::renderer::intent::Intent>,
    mut freecam_touch: ResMut<FreecamTouch>,
    view: Res<crate::renderer::FrameView>,
    camera: Query<&Projection, With<crate::renderer::systems::WorldCamera>>,
) {
    let Ok(window) = windows.single() else { return };
    let gui = &mut *gui;

    let (win_w, win_h) = (
        window.physical_width() as f32,
        window.physical_height() as f32,
    );
    let scale = effective_gui_scale(win_w, win_h, gui.options.gui_scale);
    let layout = Layout::new(
        win_w / scale,
        win_h / scale,
        gui.mobile.cfg.safe_inset,
        gui.options.touch_movement,
    );
    let now = time.elapsed_secs();
    let base_fov = gui.options.fov as f32;

    let mouse_is_finger = !mouse::active() || gui.screen.is_open();
    let ui = &mut gui.mobile;
    let cfg = ui.cfg;
    pointer::gather(
        &mut ui.pointers,
        &touches,
        &buttons,
        window
            .physical_cursor_position()
            .filter(|_| mouse_is_finger),
        scale,
        window.scale_factor(),
    );

    let xf: Transforms = gui.hud_state.frames.transforms;

    #[cfg(feature = "hud_editor")]
    if gui.screen == Screen::HudEditor {
        gui.hud_state
            .set_touches(ui.pointers.iter().filter(|p| !p.released).map(|p| p.pos));
        ui.release_all();
        return;
    }

    #[cfg(lua_mods)]
    {
        let on_canvas = gui.screen == Screen::LuaList;
        gui.lua_list.set_touches(
            ui.pointers
                .iter()
                .filter(|p| on_canvas && !p.released)
                .map(|p| p.pos),
        );
    }

    if gui.screen.is_open() {
        let on_close = |at: Vec2| match layout.bedrock {
            Some(b) => {
                let (c, r) = b.close();
                at.distance(c) <= r * 1.2
            }
            None => layout
                .close_button
                .contains(xf.to_local(ElementId::ChatButton, at)),
        };
        let closed = closable(gui.screen, &layout)
            && ui.pointers.iter().any(|p| p.pressed && on_close(p.pos));
        let swapped = gui.screen == Screen::Chat
            && crate::platform::orientation::SUPPORTED
            && ui.pointers.iter().any(|p| {
                p.pressed
                    && layout
                        .texting_button
                        .contains(xf.to_local(ElementId::ChatButton, p.pos))
            });
        ui.release_all();
        if closed {
            let next = close_target(gui);
            gui.nav = Some(next);
            swallow_click(&mut gui_input);
        } else if swapped {
            crate::gui::chat::set_texting(!crate::gui::chat::texting());
            swallow_click(&mut gui_input);
        }
        return;
    }
    #[cfg(target_os = "android")]
    let gyro_turn = gui.mobile.gyro.turn(&gui.options);
    #[cfg(not(target_os = "android"))]
    let gyro_turn = Vec2::ZERO;

    if gui.hide_gui {
        if gyro_turn != Vec2::ZERO {
            let free = camera_view.free();
            apply_look(
                gyro_turn.x,
                gyro_turn.y,
                &mut angles,
                &shared,
                free,
                time.delta_secs(),
            );
        }
        gui.mobile.release_all();
        let mut s = shared.0.lock().unwrap();
        s.session.attack_held = false;
        s.session.use_held = false;
        s.session.tap_held = None;
        return;
    }

    let sneak_hold = gui.options.touch_sneak == crate::gui::TouchSneak::Hold;
    let aim = (gui.options.touch_aim == crate::gui::TouchAim::Tap
        && !camera_view.free()
        && !crate::modules::auto_mine::picking_corners()
        && !crate::play::interaction::module_aims_body())
    .then(|| {
        aim::Aim::new(
            &view,
            camera.single().ok()?,
            Vec2::new(win_w, win_h) / scale,
        )
    })
    .flatten();
    let ui = &mut gui.mobile;
    let MobileUi {
        pad,
        pointers,
        owners,
        held,
        last_tap,
        hold_hints,
        zoom,
        holds,
        seen_respawns,
        flying: last_flying,
        ..
    } = ui;
    let was_flying = *last_flying;
    let scheme = layout.bedrock.map(|b| b.scheme);

    for owner in owners.iter_mut() {
        owner.seen = false;
    }

    let mut nav: Option<Screen> = None;
    let mut hotbar: Option<u8> = None;
    let mut attack_click = false;
    let mut use_click = false;
    let mut tap_click = None;
    let mut tap_started = None;
    let mut fly_toggle = false;
    let mut drop_item = false;
    let mut swap_hands = false;
    let mut look_delta = Vec2::ZERO;
    let mut claimed = false;

    #[cfg(lua_mods)]
    let mod_keys = if pointers.iter().any(|p| p.pressed) {
        crate::modules::script::touch_buttons()
    } else {
        Vec::new()
    };

    for p in pointers.iter() {
        #[cfg(feature = "replay")]
        if p.pressed && crate::gui::replays::on_timeline(p.pos, layout.vw, layout.vh) {
            nav = Some(Screen::ReplayControls);
            claimed = true;
            owners.retain(|o| o.id != p.id);
            owners.push(Owner {
                id: p.id,
                claim: Claim::Chat,
                seen: true,
            });
            continue;
        }
        if p.pressed {
            let areas = &gui.hud_state.layout.areas;
            let mut control = if aim.is_some() {
                let own: Vec<_> = areas
                    .iter()
                    .filter(|a| !crate::gui::hud_layout::untouched(a))
                    .copied()
                    .collect();
                layout.hit_in(p.pos, &xf, &own)
            } else {
                layout.hit_in(p.pos, &xf, areas)
            };
            #[cfg(lua_mods)]
            if let Some(b) = mod_keys.iter().find(|b| mod_key_hit(b.slot, p.pos, &xf)) {
                crate::modules::script::touch_press(b);
                control = Control::ModKey(b.slot as u8);
            }
            if control == Control::DPad
                && owners
                    .iter()
                    .any(|o| o.id != p.id && matches!(o.claim, Claim::DPad { .. }))
            {
                control = Control::Look;
            }
            match control {
                Control::Pad(Cell::Inventory) | Control::Key(Key::Inventory) => {
                    nav = inventory_screen(&shared).or(nav);
                }
                Control::Pad(Cell::Pause) | Control::Key(Key::Pause) => nav = Some(Screen::Pause),
                Control::Pad(Cell::Jump) | Control::Key(Key::Jump) => {
                    crate::modules::auto_wind_charge::tap(now);
                    crate::modules::air_jump::tap();
                    fly_toggle |= pad.jump_double_tap(now, cfg.double_tap_secs);
                }
                Control::Pad(Cell::SneakToggle) if sneak_hold => {}
                Control::Pad(cell) => pad.press(cell, now, cfg.double_tap_secs),
                Control::Hotbar(slot) => hotbar = Some(slot),
                Control::Use | Control::Key(Key::Use) => use_click = true,
                Control::Attack | Control::Key(Key::Attack) => attack_click = true,
                Control::Chat | Control::Key(Key::Chat) => {
                    gui.chat.open("");
                    nav = Some(Screen::Chat);
                }
                Control::Key(Key::Command) => {
                    gui.chat.open("/");
                    nav = Some(Screen::Chat);
                }
                #[cfg(feature = "module_panel")]
                Control::Modules | Control::Key(Key::Mods) => {
                    gui.clickgui_parent = Screen::None;
                    nav = Some(Screen::ClickGui);
                }
                #[cfg(not(feature = "module_panel"))]
                Control::Key(Key::Mods) => {}
                Control::Zoom => zoom.press(now, &cfg),
                Control::Key(Key::Sneak) if sneak_hold || was_flying => {}
                Control::Key(Key::Sneak) if scheme == Some(bedrock::Scheme::Dpad) => {
                    pad.dpad_sneak_tap(now)
                }
                Control::Key(Key::Sneak) => pad.press(Cell::SneakToggle, now, cfg.double_tap_secs),
                Control::Key(Key::Sprint) => {}
                Control::Key(Key::Camera) => camera_view.cycle_perspective(),
                Control::Key(Key::Debug) => debug_overlay.toggle(&shared),
                Control::Key(Key::Drop) => drop_item = true,
                Control::Key(Key::Offhand) => swap_hands = true,
                Control::Stick | Control::DPad | Control::Look | Control::LookOnly => {}
                #[cfg(lua_mods)]
                Control::ModKey(_) => {}
            }
            let camera = matches!(control, Control::Look | Control::LookOnly | Control::Zoom);
            claimed |= !camera;
            let local = xf.to_local(ElementId::Pad, p.pos);
            let mut claim = Claim::new(control, p.pos, now, || local);
            if let Claim::DPad { cell, sprint } = &mut claim {
                *cell = layout.bedrock.map_or((0, 0), |b| b.dpad_cell(local));
                *sprint = cell.1 == -1 && pad.dpad_sprints(now);
            }
            owners.retain(|o| o.id != p.id);
            owners.push(Owner {
                id: p.id,
                claim,
                seen: true,
            });
            continue;
        }

        let Some(owner) = owners.iter_mut().find(|o| o.id == p.id) else {
            continue;
        };
        owner.seen = !p.released;
        let (track, attacks) = match &mut owner.claim {
            Claim::Stick { at } => {
                *at = xf.to_local(ElementId::Pad, p.pos);
                continue;
            }
            Claim::DPad { cell, sprint } => {
                let local = xf.to_local(ElementId::Pad, p.pos);
                *cell = layout.bedrock.map_or((0, 0), |b| b.dpad_cell(local));
                if cell.1 != -1 {
                    *sprint = false;
                }
                if p.released && *cell == (0, -1) {
                    pad.dpad_up_lifted(now);
                }
                continue;
            }
            Claim::Look(track) => (track, true),
            Claim::LookOnly(track) => (track, false),
            Claim::Zoom(track) => (track, false),
            Claim::Pad(_)
            | Claim::Key(_)
            | Claim::Use
            | Claim::Attack
            | Claim::Hotbar
            | Claim::Chat => continue,
            #[cfg(feature = "module_panel")]
            Claim::Modules => continue,
            #[cfg(lua_mods)]
            Claim::ModKey(_) => continue,
        };
        let moved = track.advance(p.pos);
        look_delta += moved;
        if let (true, Some(aim)) = (attacks, &aim) {
            if track.settle(now, &cfg, holds) {
                tap_started = aim.ray(track.last).map(|ray| TapHold { ray, nth: *holds });
            } else if p.released && track.is_tap(now, &cfg) {
                tap_click = aim.ray(track.last);
            }
        } else if attacks && p.released && track.is_tap(now, &cfg) {
            if last_tap.is_some_and(|t| t.doubles(track.start, now, &cfg)) {
                use_click = true;
                *last_tap = None;
            } else {
                attack_click = true;
                *last_tap = Some(LastTap {
                    pos: track.start,
                    time: now,
                });
            }
        }
        if let (true, Claim::Zoom(track)) = (p.released, owner.claim) {
            zoom.release(track.is_tap(now, &cfg), now);
        }
    }
    owners.retain(|o| o.seen);
    if aim.is_some() && zoom.latched {
        zoom.latched = gui
            .hud_state
            .layout
            .areas
            .iter()
            .any(|a| a.zoom && !crate::gui::hud_layout::untouched(a));
    }

    let mut move_bits = 0u8;
    let mut stick_vec: Option<Vec2> = None;
    let mut attack_held = false;
    let mut use_held = false;
    let mut tap_held = None;
    let mut zoom_held = false;
    let mut sprint_key = false;
    *held = Held::default();
    hold_hints.clear();
    for owner in owners.iter() {
        match owner.claim {
            Claim::Pad(cell) => {
                held.cells |= 1 << cell.index();
                move_bits |= match cell {
                    Cell::Forward => MOVE_FORWARD,
                    Cell::Back => MOVE_BACK,
                    Cell::Left => MOVE_LEFT,
                    Cell::Right => MOVE_RIGHT,
                    Cell::Jump => MOVE_JUMP,
                    _ => 0,
                };
            }
            Claim::Stick { at } => {
                let Some(stick) = layout.stick else { continue };
                held.stick_at = Some(stick.knob(at));
                stick_vec = stick.vector(at);
                if let Some(direction) = stick.direction(at) {
                    move_bits |= direction_bits(direction);
                }
            }
            Claim::DPad { cell, sprint } => {
                held.dpad = Some(cell);
                held.dpad_sprint |= sprint;
                move_bits |= direction_bits(cell);
            }
            Claim::Key(key) => {
                held.keys |= key.bit();
                match key {
                    Key::Jump => move_bits |= MOVE_JUMP,
                    Key::Attack => attack_held = true,
                    Key::Use => use_held = true,
                    Key::Sneak => held.cells |= 1 << Cell::SneakToggle.index(),
                    Key::Sprint => sprint_key = true,
                    _ => {}
                }
            }
            Claim::Use => {
                held.use_button = true;
                use_held = true;
            }
            Claim::Attack => {
                held.attack_button = true;
                attack_held = true;
            }
            Claim::Look(track) => {
                if let Some(aim) = &aim {
                    if let Some(nth) = track.held {
                        tap_held = tap_held
                            .or_else(|| aim.ray(track.last).map(|ray| TapHold { ray, nth }));
                    }
                    let dragging = track.held.is_none() && track.max_dist > cfg.drag_threshold;
                    hold_hints.push((
                        track.last,
                        if dragging {
                            0.0
                        } else {
                            track.progress(now, &cfg)
                        },
                    ));
                    continue;
                }
                if track.attacking(now, &cfg) {
                    attack_held = true;
                }
                hold_hints.push((track.last, track.progress(now, &cfg)));
            }
            Claim::LookOnly(track) => hold_hints.push((track.last, 0.0)),
            Claim::Zoom(track) => zoom_held |= zoom.nth >= 2 && !track.is_tap(now, &cfg),
            Claim::Hotbar | Claim::Chat => {}
            #[cfg(feature = "module_panel")]
            Claim::Modules => {}
            #[cfg(lua_mods)]
            Claim::ModKey(slot) => held.mod_keys |= 1 << slot,
        }
    }
    if layout.movement != Movement::Buttons {
        pad.auto_walk = false;
    }
    if pad.auto_walk {
        move_bits |= MOVE_FORWARD;
    }
    if layout.bedrock.is_some() {
        pad.sprint = false;
    }
    let sneak = if sneak_hold {
        pad.sneak = false;
        held.cells & (1 << Cell::SneakToggle.index()) != 0
    } else {
        pad.sneak || (was_flying && held.keys & Key::Sneak.bit() != 0)
    };
    let sprint = pad.sprint || held.dpad_sprint || sprint_key;

    crate::modules::zoom::set_touch(zoom_held || zoom.latched);
    let mut turn = gyro_turn;
    if look_delta != Vec2::ZERO {
        let z = crate::modules::zoom::settings();
        let zoom_ratio = if z.on && base_fov > 0.0 {
            (z.fov / base_fov).min(1.0)
        } else {
            1.0
        };
        let sens = zoom_ratio * crate::renderer::input::look_multiplier();
        turn += look_delta * cfg.look_deg_per_unit * sens;
    }
    if turn != Vec2::ZERO {
        apply_look(
            turn.x,
            turn.y,
            &mut angles,
            &shared,
            camera_view.free(),
            time.delta_secs(),
        );
    } else if crate::modules::hooks::drives_look() {
        apply_look(
            0.0,
            0.0,
            &mut angles,
            &shared,
            camera_view.free(),
            time.delta_secs(),
        );
    }

    if claimed {
        swallow_click(&mut gui_input);
    }

    if let Some(next) = nav {
        gui.nav = Some(next);
    }

    let free = camera_view.free();
    let fly_toggle = fly_toggle && !free;

    let (flying, respawns) = {
        let mut s = shared.0.lock().unwrap();
        if fly_toggle && matches!(s.session.gamemode, Gamemode::Creative | Gamemode::Spectator) {
            s.session.fly_toggle = true;
        }
        if let Some(slot) = hotbar {
            s.session.hotbar_target = Some(slot);
        }
        if drop_item {
            s.session
                .pending_drops
                .push(crate::session::DropRequest::HeldItem);
        }
        if swap_hands {
            s.session.swap_hands = true;
        }
        (s.session.flying, s.respawns)
    };
    *last_flying = flying;
    let sneak = if *seen_respawns != respawns {
        *seen_respawns = respawns;
        pad.sneak = false;
        sneak && sneak_hold
    } else {
        sneak
    };
    if free {
        let bit = |b: u8| if move_bits & b != 0 { 1.0 } else { 0.0 };
        let dir = match stick_vec {
            Some(v) => Vec2::new(v.x, -v.y),
            None => Vec2::new(
                bit(MOVE_RIGHT) - bit(MOVE_LEFT),
                bit(MOVE_FORWARD) - bit(MOVE_BACK),
            )
            .normalize_or_zero(),
        };
        *freecam_touch = FreecamTouch {
            dir,
            up: move_bits & MOVE_JUMP != 0,
            down: sneak,
            sprint,
        };
        intent.hold(attack_held, use_held);
        intent.click(attack_click, use_click);
        return;
    }
    let descend = flying && sneak;
    intent.walk(
        move_bits
            | (sneak as u8) * MOVE_SNEAK
            | (descend as u8) * MOVE_DESCEND
            | (sprint as u8) * MOVE_SPRINT,
    );
    intent.hold(attack_held, use_held);
    intent.click(attack_click, use_click);
    if !(attack_held || use_held || attack_click || use_click) {
        intent.tap(tap_held, tap_started, tap_click);
    }
}

fn swallow_click(input: &mut crate::gui::render::GuiInput) {
    input.left_click = false;
    input.left_down = false;
    input.left_release = false;
    input.double_click = false;
    input.triple_click = false;
}

fn closable(screen: Screen, layout: &Layout) -> bool {
    #[cfg(feature = "module_panel")]
    if screen == Screen::ClickGui {
        return false;
    }
    if screen == Screen::TouchLayout {
        return false;
    }
    let close = layout.close_button;
    if crate::gui::options::corner_covers_list(
        screen,
        layout.vw,
        layout.vh,
        close.x,
        close.y + close.h,
    ) {
        return false;
    }
    !matches!(
        screen,
        Screen::Death | Screen::ServerPackPrompt | Screen::CodeOfConduct | Screen::Reconfiguring
    )
}

fn close_target(gui: &mut GuiState) -> Screen {
    match gui.screen {
        Screen::Options => gui.options_parent,
        Screen::VideoSettings | Screen::Controls | Screen::GameSettings | Screen::ManageStorage => {
            Screen::Options
        }
        #[cfg(feature = "render_lod")]
        Screen::LodOptions => Screen::VideoSettings,
        Screen::MouseSettings => Screen::Controls,
        #[cfg(feature = "gamepad")]
        Screen::GamepadSettings => Screen::Controls,
        #[cfg(target_os = "android")]
        Screen::GyroSettings => Screen::Controls,
        #[cfg(resource_packs)]
        Screen::ResourcePacks => Screen::Options,
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        Screen::ExportAssets => Screen::ManageStorage,
        Screen::ExportLog => Screen::ManageStorage,
        Screen::Networking => Screen::ManageStorage,
        #[cfg(feature = "benchmark_feature")]
        Screen::Benchmark => Screen::GameSettings,
        #[cfg(explore_modrinth)]
        Screen::ExplorePacks => Screen::ResourcePacks,
        #[cfg(feature = "shader_support")]
        Screen::ShaderPacks => Screen::VideoSettings,
        #[cfg(feature = "shader_support")]
        Screen::ShaderOptions if gui.shaderpacks.pop_screen() => Screen::ShaderOptions,
        #[cfg(feature = "shader_support")]
        Screen::ShaderOptions => Screen::ShaderPacks,
        Screen::Advancements => gui.advancements.parent,
        Screen::Statistics => Screen::Pause,
        Screen::Credits => gui.credits_parent,
        Screen::WorldOptions => gui.world_options.close(),
        #[cfg(singleplayer)]
        Screen::InWorldGameRules => Screen::WorldOptions,
        Screen::WinGame => {
            gui.win.skip();
            Screen::WinGame
        }
        #[cfg(feature = "click_gui")]
        Screen::ClickGui if gui.clickgui.escape() => Screen::ClickGui,
        #[cfg(feature = "click_gui")]
        Screen::ClickGui => gui.clickgui_parent,
        Screen::Chat => {
            gui.chat.close();
            Screen::None
        }
        _ => Screen::None,
    }
}

fn inventory_screen(shared: &Shared) -> Option<Screen> {
    let mut s = shared.0.lock().unwrap();
    if s.session.server_controlled_inventory
        && crate::client::tracking::local_vehicle_id().is_some()
    {
        s.session.open_inventory_requested = true;
        None
    } else if s.session.gamemode == Gamemode::Creative {
        Some(Screen::Creative)
    } else {
        Some(Screen::Inventory)
    }
}

const FACE: u32 = 0x5010_1014;
const FACE_PRESSED: u32 = 0xA0E0_E0E0;
const FACE_LATCHED: u32 = 0xE0_5CC8_4A;
const BORDER: u32 = 0x80FF_FFFF;
const BORDER_LATCHED: u32 = 0xFFD8_FFA0;
const LABEL: u32 = crate::text::WHITE;
const LABEL_PRESSED: u32 = 0x20_2020;
const LINE_H: f32 = 8.0;
const GAP: f32 = 1.5;

pub struct View<'a> {
    pub ui: &'a MobileUi,
    pub movement: Movement,
    pub screen: Screen,
    pub hide_gui: bool,
    pub in_menu: bool,
    pub editing: bool,
}

pub fn draw(p: &mut Painter, ctx: &ScreenCtx, view: View, hud: &mut Hud) {
    let shown = view.editing || view.screen == Screen::TouchLayout;
    if view.in_menu && !shown {
        return;
    }
    let ui = view.ui;
    let (vw, vh) = (ctx.vw, ctx.vh);
    let layout = Layout::new(vw, vh, ui.cfg.safe_inset, view.movement);
    if view.screen.is_open() && !shown {
        if closable(view.screen, &layout) {
            match layout.bedrock {
                Some(b) => {
                    let (c, r) = b.close();
                    disc(p, c, r, CLOSE_FACE);
                    let w = p.atlas.font.width_str("X");
                    p.text_plain(
                        "X",
                        (c.x - w / 2.0).round(),
                        (c.y - LINE_H / 2.0).round(),
                        CLOSE_INK,
                        false,
                    );
                }
                None => hud.draw(p, vw, vh, ElementId::ChatButton, |p| {
                    button(p, layout.close_button, "X", false, false);
                }),
            }
            if view.screen == Screen::Chat && crate::platform::orientation::SUPPORTED {
                hud.follow(p, vw, vh, ElementId::ChatButton, |p| {
                    #[cfg(feature = "tutorial")]
                    crate::gui::tutorial::mark_in(
                        p,
                        crate::gui::tutorial::Spot::Swap,
                        layout.texting_button,
                    );
                    button(
                        p,
                        layout.texting_button,
                        crate::lang::tr!("mobile.swap"),
                        false,
                        crate::gui::chat::texting(),
                    );
                });
            }
        }
        return;
    }
    if view.hide_gui && !shown {
        return;
    }
    #[cfg(lua_mods)]
    draw_mod_keys(p, vw, vh, ui, hud);
    if let Some(b) = layout.bedrock {
        #[cfg(feature = "asset_download")]
        crate::client::bedrock_art::request();
        draw_bedrock(p, vw, vh, &b, layout.stick, ui, hud);
        draw_hold_hints(p, &layout, ui);
        return;
    }
    hud.draw(p, vw, vh, ElementId::Pad, |p| {
        match layout.movement {
            Movement::Buttons => {
                for (i, cell) in Cell::ALL.iter().enumerate() {
                    button(
                        p,
                        layout.cell_rect(i),
                        cell.label(),
                        ui.pressed(i),
                        ui.pad.latched(*cell),
                    );
                }
            }
            Movement::PadStick => {
                for (i, cell) in Cell::ALL.iter().enumerate() {
                    if *cell == Cell::Jump {
                        continue;
                    }
                    let pressable = matches!(
                        cell,
                        Cell::SneakToggle | Cell::SprintToggle | Cell::Inventory | Cell::Pause
                    );
                    button(
                        p,
                        layout.cell_rect(i),
                        cell.label(),
                        pressable && ui.pressed(i),
                        ui.pad.latched(*cell),
                    );
                }
            }
            Movement::BedrockDpad | Movement::BedrockJoystick => {}
            Movement::Joystick => {
                if let Some(round) = layout.round_cells {
                    for (cell, at) in round {
                        round_button(
                            p,
                            at,
                            layout.cell * 0.5,
                            cell.label(),
                            ui.pressed(cell.index()),
                            ui.pad.latched(cell),
                        );
                    }
                }
            }
        }
        if let Some(stick) = layout.stick {
            draw_stick(p, stick, ui.held.stick_at);
        }
    });
    if let Some(jump) = layout.jump_button {
        hud.draw(p, vw, vh, ElementId::JumpButton, |p| {
            round_button(
                p,
                jump.center(),
                jump.w * 0.5,
                crate::lang::tr!("mobile.jump"),
                ui.pressed(Cell::Jump.index()),
                false,
            );
        });
    }
    if let Some(attack) = layout.attack_button {
        hud.draw(p, vw, vh, ElementId::AttackButton, |p| {
            round_button(
                p,
                attack.center(),
                attack.w * 0.5,
                crate::lang::tr!("mobile.attack"),
                ui.held.attack_button,
                false,
            );
        });
    }
    hud.draw(p, vw, vh, ElementId::UseButton, |p| {
        button(
            p,
            layout.use_button,
            crate::lang::tr!("mobile.use"),
            ui.held.use_button,
            false,
        );
    });
    hud.draw(p, vw, vh, ElementId::ChatButton, |p| {
        button(
            p,
            layout.close_button,
            crate::lang::tr!("mobile.chat"),
            false,
            false,
        );
    });
    #[cfg(feature = "module_panel")]
    hud.draw(p, vw, vh, ElementId::ModButton, |p| {
        button(
            p,
            layout.texting_button,
            crate::lang::tr!("mobile.mod"),
            false,
            false,
        );
    });

    draw_hold_hints(p, &layout, ui);
}

#[cfg(lua_mods)]
const MOD_KEY_RECT: Rect = Rect::new(
    0.0,
    0.0,
    crate::modules::script::TOUCH_SIZE,
    crate::modules::script::TOUCH_SIZE,
);

#[cfg(lua_mods)]
fn draw_mod_keys(p: &mut Painter, vw: f32, vh: f32, ui: &MobileUi, hud: &mut Hud) {
    for b in crate::modules::script::touch_buttons() {
        let held = ui.held.mod_keys & (1 << b.slot) != 0;
        hud.draw(p, vw, vh, ElementId::mod_panel_slot(b.slot), |p| {
            button(p, MOD_KEY_RECT, b.text, held, false);
        });
    }
}

#[cfg(lua_mods)]
fn mod_key_hit(slot: usize, at: Vec2, xf: &Transforms) -> bool {
    let id = ElementId::mod_panel_slot(slot);
    xf.drawn(id) && MOD_KEY_RECT.contains(xf.to_local(id, at))
}

fn draw_hold_hints(p: &mut Painter, layout: &Layout, ui: &MobileUi) {
    let radius = layout.cell * HINT_RADIUS;
    for (at, progress) in &ui.hold_hints {
        ring(p, *at, radius, HINT_EDGE, BORDER);
        disc(p, *at, (radius - HINT_EDGE) * progress, BORDER);
    }
}

fn draw_bedrock(
    p: &mut Painter,
    vw: f32,
    vh: f32,
    b: &bedrock::Layout,
    stick: Option<Stick>,
    ui: &MobileUi,
    hud: &mut Hud,
) {
    let lit = bedrock::Lit {
        art: bedrock::art_ready(p.atlas),
        flying: ui.flying,
        keys: ui.held.keys | if ui.pad.sneak { Key::Sneak.bit() } else { 0 },
        dpad: ui.held.dpad,
        stick: match (stick, ui.held.stick_at) {
            (Some(s), Some(at)) if s.radius > 0.0 => (at - s.center) / s.radius,
            _ => Vec2::ZERO,
        },
    };
    hud.draw(p, vw, vh, ElementId::Pad, |p| {
        match (b.scheme, stick) {
            (bedrock::Scheme::Joystick, _) if lit.art => bedrock::draw_stick(p, b, &lit),
            (bedrock::Scheme::Joystick, Some(stick)) => draw_stick(p, stick, ui.held.stick_at),
            (bedrock::Scheme::Joystick, None) => {}
            (bedrock::Scheme::Dpad, _) => bedrock::draw_dpad(p, b, &lit),
        }
        bedrock::draw_group(p, b, ElementId::Pad, &lit);
    });
    for element in [
        ElementId::JumpButton,
        ElementId::UseButton,
        ElementId::ChatButton,
    ] {
        hud.draw(p, vw, vh, element, |p| {
            bedrock::draw_group(p, b, element, &lit)
        });
    }
    hud.follow(p, vw, vh, ElementId::Hotbar, |p| {
        bedrock::draw_group(p, b, ElementId::Hotbar, &lit);
    });
}

const CLOSE_FACE: u32 = 0xB30D_0E13;
const CLOSE_INK: u32 = 0xD9FF_FFFF;

fn draw_stick(p: &mut Painter, stick: Stick, at: Option<Vec2>) {
    disc(p, stick.center, stick.radius, FACE);
    ring(p, stick.center, stick.radius, STICK_EDGE, BORDER);
    let knob = at.unwrap_or(stick.center);
    let knob_r = (stick.radius * STICK_KNOB).max(STICK_EDGE);
    disc(
        p,
        knob,
        knob_r,
        if at.is_some() { FACE_PRESSED } else { FACE },
    );
    ring(p, knob, knob_r, STICK_EDGE, BORDER);
}

fn round_button(p: &mut Painter, c: Vec2, r: f32, label: &str, pressed: bool, latched: bool) {
    let (face, edge, border) = button_style(pressed, latched);
    disc(p, c, r, face);
    ring(p, c, r, edge, border);
    let text_w = p.atlas.font.width_str(label);
    let (x, y) = ((c.x - text_w / 2.0).round(), (c.y - LINE_H / 2.0).round());
    button_label(p, label, x, y, pressed || latched);
}

fn button_style(pressed: bool, latched: bool) -> (u32, f32, u32) {
    let face = if pressed {
        FACE_PRESSED
    } else if latched {
        FACE_LATCHED
    } else {
        FACE
    };
    let (edge, border) = if latched {
        (2.0, BORDER_LATCHED)
    } else {
        (1.0, BORDER)
    };
    (face, edge, border)
}

fn button_label(p: &mut Painter, label: &str, x: f32, y: f32, lit: bool) {
    p.text_plain(label, x, y, if lit { LABEL_PRESSED } else { LABEL }, !lit);
}

const STICK_EDGE: f32 = 1.0;
const STICK_KNOB: f32 = 0.45;

const HINT_RADIUS: f32 = 0.45;
const HINT_EDGE: f32 = 1.5;

fn disc(p: &mut Painter, c: Vec2, r: f32, argb: u32) {
    scan(c, r, |y, dx| p.fill(c.x - dx, y, dx * 2.0, 1.0, argb));
}

fn ring(p: &mut Painter, c: Vec2, r: f32, thickness: f32, argb: u32) {
    let inner = (r - thickness).max(0.0);
    scan(c, r, |y, dx| {
        let dy = y + 0.5 - c.y;
        let inner_dx = inner * inner - dy * dy;
        if inner_dx <= 0.0 {
            p.fill(c.x - dx, y, dx * 2.0, 1.0, argb);
            return;
        }
        let ix = inner_dx.sqrt();
        p.fill(c.x - dx, y, dx - ix, 1.0, argb);
        p.fill(c.x + ix, y, dx - ix, 1.0, argb);
    });
}

fn scan(c: Vec2, r: f32, mut row: impl FnMut(f32, f32)) {
    if r <= 0.0 {
        return;
    }
    let top = (c.y - r).floor();
    let rows = (r * 2.0).ceil() as i32;
    for i in 0..=rows {
        let y = top + i as f32;
        let dy = y + 0.5 - c.y;
        let dx2 = r * r - dy * dy;
        if dx2 <= 0.0 {
            continue;
        }
        row(y, dx2.sqrt());
    }
}

fn button(p: &mut Painter, r: Rect, label: &str, pressed: bool, latched: bool) {
    let (x, y, w, h) = (r.x + GAP, r.y + GAP, r.w - GAP * 2.0, r.h - GAP * 2.0);
    let (face, edge, border) = button_style(pressed, latched);
    p.fill(x, y, w, h, face);
    p.fill(x, y, w, edge, border);
    p.fill(x, y + h - edge, w, edge, border);
    p.fill(x, y, edge, h, border);
    p.fill(x + w - edge, y, edge, h, border);
    if latched {
        p.fill(
            x + edge,
            y + h - edge * 3.0,
            w - edge * 2.0,
            edge,
            BORDER_LATCHED,
        );
    }

    let text_w = p.atlas.font.width_str(label);
    let (lx, ly) = (
        (x + (w - text_w) / 2.0).round(),
        (y + (h - LINE_H) / 2.0).round(),
    );
    button_label(p, label, lx, ly, pressed || latched);
}

fn direction_bits((x, y): (i8, i8)) -> u8 {
    let across = match x {
        1.. => MOVE_RIGHT,
        0 => 0,
        _ => MOVE_LEFT,
    };
    let along = match y {
        1.. => MOVE_BACK,
        0 => 0,
        _ => MOVE_FORWARD,
    };
    across | along
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scanned_circle_stays_inside_its_radius() {
        for r in [1.0_f32, 2.5, 7.0, 17.3, 40.0] {
            let c = Vec2::new(100.25, 50.75);
            let mut rows = 0;
            scan(c, r, |y, dx| {
                rows += 1;
                assert!(dx <= r, "row at {y} is wider than the circle");
                assert!(y + 1.0 > c.y - r && y < c.y + r, "row at {y} is outside");
            });
            assert!(rows > 0, "radius {r} drew nothing");
            assert!(rows <= (r * 2.0).ceil() as i32 + 1);
        }
    }

    #[test]
    fn empty_circle_draws_nothing() {
        let mut rows = 0;
        scan(Vec2::ZERO, 0.0, |_, _| rows += 1);
        assert_eq!(rows, 0);
    }
}
