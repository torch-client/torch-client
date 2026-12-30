use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow, WindowFocused};

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use super::systems::{Shared, WorldCamera, enter_screen};
use crate::gui::keybinds::Action;
use crate::platform::time::Instant;
use crate::session::{
    DropRequest, GAME_MASTER_LEVEL, Gamemode, InvAction, MOVE_BACK, MOVE_DESCEND, MOVE_FORWARD,
    MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK, MOVE_SPRINT,
};
use azalea::movement::LookTurn;

#[derive(Resource, Default)]
pub(crate) struct CameraAngles {
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    glides: std::collections::VecDeque<Glide>,
}

struct Glide {
    at: Instant,
    yaw: f32,
    pitch: f32,
}

const GLIDE: f32 = 0.05;

static SMOOTH_ROTATIONS: AtomicBool = AtomicBool::new(true);

#[cfg(feature = "click_gui")]
pub(crate) fn set_smooth_rotations(on: bool) {
    SMOOTH_ROTATIONS.store(on, Relaxed);
}

impl CameraAngles {
    pub(crate) fn of(yaw: f32, pitch: f32) -> Self {
        CameraAngles {
            yaw,
            pitch,
            ..default()
        }
    }

    fn glide(&mut self, yaw: f32, pitch: f32) {
        if (yaw, pitch) == (0.0, 0.0) || !SMOOTH_ROTATIONS.load(Relaxed) {
            return;
        }
        while self
            .glides
            .front()
            .is_some_and(|g| g.at.elapsed().as_secs_f32() >= GLIDE)
        {
            self.glides.pop_front();
        }
        self.glides.push_back(Glide {
            at: Instant::now(),
            yaw,
            pitch,
        });
    }

    pub(crate) fn drawn(&self) -> CameraAngles {
        let (mut yaw, mut pitch) = (self.yaw, self.pitch);
        for g in &self.glides {
            let left = (1.0 - g.at.elapsed().as_secs_f32() / GLIDE).max(0.0);
            yaw -= g.yaw * left;
            pitch -= g.pitch * left;
        }
        CameraAngles::of(yaw, pitch.clamp(-89., 89.))
    }

    pub(crate) fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw.to_radians())
            * Quat::from_rotation_x(self.pitch.to_radians())
    }
}

#[derive(Resource, Default)]
pub struct CameraView {
    perspective: Perspective,
    free: bool,
    free_eye: bevy::math::DVec3,
}

impl CameraView {
    pub fn free(&self) -> bool {
        self.free
    }

    pub fn third_person(&self) -> bool {
        self.perspective != Perspective::FirstPerson && !self.free
    }

    pub fn mirrored(&self) -> bool {
        self.perspective == Perspective::ThirdPersonFront
    }

    pub fn detached(&self) -> bool {
        self.perspective != Perspective::FirstPerson || self.free
    }

    pub fn first_person(&self) -> bool {
        !self.detached()
    }

    pub fn free_eye(&self) -> bevy::math::DVec3 {
        self.free_eye
    }

    pub fn cycle_perspective(&mut self) {
        self.perspective = self.perspective.cycle();
    }
}

#[derive(Resource, Default)]
pub struct FreecamTouch {
    pub dir: Vec2,
    pub up: bool,
    pub down: bool,
    pub sprint: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Perspective {
    #[default]
    FirstPerson,
    ThirdPersonBack,
    ThirdPersonFront,
}

impl Perspective {
    fn cycle(self) -> Self {
        match self {
            Self::FirstPerson => Self::ThirdPersonBack,
            Self::ThirdPersonBack => Self::ThirdPersonFront,
            Self::ThirdPersonFront => Self::FirstPerson,
        }
    }
}

pub(crate) fn run_exit_tasks() {
    static RAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if RAN.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    save_on_session_end();
    #[cfg(feature = "replay")]
    crate::replay::record::shutdown();
    crate::client::bot::shutdown_connection();
    #[cfg(all(feature = "render_lod", not(target_arch = "wasm32")))]
    crate::client::lod_disk::shutdown();
    #[cfg(singleplayer)]
    crate::singleplayer::backend::shutdown();
}

#[cfg(target_os = "macos")]
#[derive(Resource)]
pub(crate) struct ExitTasksOnDrop;

#[cfg(target_os = "macos")]
impl Drop for ExitTasksOnDrop {
    fn drop(&mut self) {
        run_exit_tasks();
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn run_exit_tasks_on_exit(mut exit: bevy::ecs::message::MessageReader<AppExit>) {
    if exit.read().next().is_some() {
        run_exit_tasks();
    }
}

#[inline]
pub(crate) fn save_on_session_end() {
    #[cfg(lua_mods)]
    crate::modules::script::leave();
    crate::modules::pathfinder::reset();
    crate::modules::fly_follower::reset();
    crate::modules::auto_mine::reset();
    crate::modules::ore_miner::reset();
    crate::modules::builder::reset();
    crate::modules::farmer::reset();
    crate::modules::villager_roller::reset();
    crate::modules::auto_breed::reset();
    crate::modules::save();
    #[cfg(feature = "click_gui")]
    crate::gui::clickgui::flush_look();
    crate::gui::command_history::save();
}

fn reset_session_gui(
    state: &mut crate::gui::GuiState,
    #[cfg(feature = "skins")] faces: &mut crate::gui::player_faces::PlayerFaces,
) {
    save_on_session_end();
    reset_session_screens(
        state,
        #[cfg(feature = "skins")]
        faces,
    );
}

fn reset_session_screens(
    state: &mut crate::gui::GuiState,
    #[cfg(feature = "skins")] faces: &mut crate::gui::player_faces::PlayerFaces,
) {
    state
        .chat
        .reset_for_session(crate::modules::better_chat::Opts::now().keep_history);
    state.hud = Default::default();
    state.hud_overlays = Default::default();
    state.toasts.clear();
    state.advancements = Default::default();
    state.level_loading.connecting = false;
    #[cfg(feature = "skins")]
    faces.reset();
}

struct NavPoll {
    ended: Option<Option<Vec<crate::text::Span>>>,
    transfer_ready: bool,
    transfer_unseen: bool,
    in_world: bool,
    container_id: i32,
    container_kind: crate::session::ContainerKind,
    reopen: bool,
    sign_editor_open: Option<crate::session::SignEditRequest>,
    signing_prompt: bool,
    server_pack_prompt: bool,
    book_open: Option<crate::session::InteractionHand>,
    book_edit_open: Option<crate::session::BookEditRequest>,
    command_block_open: Option<crate::session::CommandBlockOpen>,
    game_master_open: Option<crate::session::GameMasterOpen>,
    dialog_show: Option<std::sync::Arc<crate::play::dialog::Dialog>>,
    dialog_clear: bool,
    win_game: bool,
    code_of_conduct: Option<String>,
    reconfiguring: bool,
    level_loading: Option<crate::session::LevelLoading>,
    level_ready: bool,
    sleeping: bool,
    dead: bool,
    death_opening: Option<(Option<Vec<crate::text::Span>>, i32, bool)>,
}

pub(super) fn apply_gui_nav(
    buttons: Res<ButtonInput<MouseButton>>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
    mut windows: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut exit: bevy::ecs::message::MessageWriter<AppExit>,
    mut last_container_id: Local<i32>,
    mut join_waiting: Local<bool>,
    #[cfg(feature = "skins")] mut faces: ResMut<crate::gui::player_faces::PlayerFaces>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    if std::mem::take(&mut state.quit) {
        {
            let mut s = shared.0.lock().unwrap();
            s.quit_requested = true;
            s.transfer = None;
        }
        #[cfg(target_os = "android")]
        if bevy::android::ANDROID_APP.get().is_some() {
            run_exit_tasks();
            crate::step("quit pressed, finishing the activity");
            crate::finish_and_exit();
        }
        exit.write(AppExit::Success);
        return;
    }
    if std::mem::take(&mut state.disconnect) {
        state.connect = None;
        #[cfg(feature = "lan_discovery")]
        {
            state.connect_lan = false;
        }
        #[cfg(singleplayer)]
        let local = crate::gui::worlds::session::leave(&mut state, false);
        #[cfg(not(singleplayer))]
        let local = false;
        if !local {
            crate::client::bot::request_disconnect();
        }
        reset_session_gui(
            &mut state,
            #[cfg(feature = "skins")]
            &mut faces,
        );
    }
    #[cfg(feature = "replay")]
    if crate::replay::play::take_rewound() {
        state.chat.reset_for_session(false);
        state.hud_overlays = Default::default();
        state.toasts.clear();
    }
    #[cfg(feature = "online_mode")]
    crate::gui::bannotice::poll(&mut state);
    use crate::gui::Screen;
    let poll = {
        let mut s = shared.0.lock().unwrap();
        let ended = std::mem::replace(&mut s.disconnected_pending, false)
            .then(|| s.disconnect_reason.take());
        let dead = s.session.dead;
        let death_opening = dead
            && (state.screen == Screen::None
                || state.screen.is_modal()
                || state.screen.is_voice_chat()
                || matches!(
                    state.screen,
                    Screen::Advancements | Screen::Statistics | Screen::GameModeSwitcher
                ))
            && s.session.show_death_screen;
        NavPoll {
            ended,
            transfer_ready: s
                .transfer
                .as_mut()
                .is_some_and(|t| t.ready && !std::mem::replace(&mut t.claimed, true)),
            transfer_unseen: std::mem::take(&mut s.transfer_unseen),
            in_world: s.in_world,
            container_id: s.session.container_id,
            container_kind: s.session.container_kind,
            #[cfg(feature = "ui_utils")]
            reopen: std::mem::take(&mut s.session.ui_utils.reopen),
            #[cfg(not(feature = "ui_utils"))]
            reopen: false,
            #[cfg(lua_mods)]
            sign_editor_open: (s.session.sign_editor_open)
                .take_if(|r| r.offered || !crate::modules::script::wants_signs()),
            #[cfg(not(lua_mods))]
            sign_editor_open: s.session.sign_editor_open.take(),
            signing_prompt: std::mem::take(&mut s.session.chat_signing_prompt),
            server_pack_prompt: std::mem::take(&mut s.session.server_packs.open_prompt),
            book_open: s.session.book_open.take(),
            book_edit_open: s.session.book_edit_open.take(),
            command_block_open: s.session.command_block_open.take(),
            game_master_open: s.session.game_master_open.take(),
            dialog_show: s.session.dialog_show.take(),
            dialog_clear: std::mem::take(&mut s.session.dialog_clear),
            win_game: std::mem::take(&mut s.session.win_game),
            code_of_conduct: s.session.code_of_conduct.take(),
            reconfiguring: s.session.reconfiguring,
            level_loading: s.session.level_loading,
            level_ready: s.session.level_ready,
            sleeping: s.session.sleeping,
            dead,
            death_opening: death_opening.then(|| {
                (
                    s.session.death_cause.clone(),
                    s.session.death_score,
                    s.session.hardcore,
                )
            }),
        }
    };
    if poll.transfer_ready || poll.transfer_unseen {
        if poll.transfer_ready {
            save_on_session_end();
        }
        reset_session_screens(
            &mut state,
            #[cfg(feature = "skins")]
            &mut faces,
        );
        if poll.transfer_ready && state.connect.is_none() {
            crate::client::bot::start_transfer();
        }
        state.nav = Some(if poll.in_world {
            Screen::None
        } else {
            state.level_loading.begin_transfer();
            Screen::LevelLoading
        });
    }
    if let Some(reason) = poll.ended {
        reset_session_gui(
            &mut state,
            #[cfg(feature = "skins")]
            &mut faces,
        );
        state.nav = Some(crate::gui::Screen::Disconnected);
        state.disconnect_reason = reason;
        *join_waiting = false;
        #[cfg(singleplayer)]
        crate::gui::worlds::session::leave(&mut state, true);
    }
    if state.connect.is_none() {
        *join_waiting = false;
    }
    if state.connect.is_some() && crate::client::bot::closing() {
        if !std::mem::replace(&mut *join_waiting, true) {
            state.level_loading.begin_connect();
            state.nav = Some(Screen::LevelLoading);
        }
    } else if let Some(address) = state.connect.take() {
        let shown = std::mem::take(&mut *join_waiting);
        #[cfg(feature = "lan_discovery")]
        let started = if std::mem::take(&mut state.connect_lan) {
            crate::client::bot::start_lan(address)
        } else {
            crate::client::bot::start_bot(address)
        };
        #[cfg(not(feature = "lan_discovery"))]
        let started = crate::client::bot::start_bot(address);
        match started {
            Ok(()) if shown => {}
            Ok(()) => {
                state.level_loading.begin_connect();
                state.nav = Some(Screen::LevelLoading);
            }
            Err(reason) if poll.transfer_ready => {
                crate::log_warn!("net", "the Join was not started: {reason}");
                crate::client::bot::start_transfer();
            }
            Err(reason) => {
                state.level_loading.connecting = false;
                state.disconnect_reason = Some(crate::text::parse_formatted(&reason));
                state.nav = Some(Screen::Disconnected);
            }
        }
        let mut s = shared.0.lock().unwrap();
        s.render_distance_sent = None;
        s.skin_prefs_sent = None;
    }
    #[cfg(singleplayer)]
    if crate::gui::worlds::session::frame(&mut state) {
        shared.0.lock().unwrap().disconnected_pending = false;
        reset_session_gui(
            &mut state,
            #[cfg(feature = "skins")]
            &mut faces,
        );
    }
    let (container_id, kind) = (poll.container_id, poll.container_kind);
    if (container_id != *last_container_id || poll.reopen) && container_id != 0 {
        if kind.is_some() {
            crate::renderer::systems::reset_menu_state(&mut state, &shared);
            state.nav = Some(Screen::Container(kind));
        } else if state.screen.is_container() {
            crate::renderer::systems::reset_menu_state(&mut state, &shared);
            state.nav = Some(Screen::None);
        }
    } else if container_id == 0 && state.screen.is_container() {
        state.nav = Some(Screen::None);
    }
    *last_container_id = container_id;

    if state.nav != Some(Screen::Disconnected) && !poll.reconfiguring {
        #[cfg(target_arch = "wasm32")]
        let warming = crate::renderer::warmup::holds_level_screen(state.level_loading.opened_at);
        #[cfg(not(target_arch = "wasm32"))]
        let warming = false;
        #[cfg(feature = "replay")]
        let stays_down = crate::replay::play::world_shown();
        #[cfg(not(feature = "replay"))]
        let stays_down = false;
        match poll.level_loading {
            Some(_) if stays_down && state.screen != Screen::LevelLoading => {}
            Some(load) if load.id != state.level_loading.shown_id => {
                state.level_loading.open(load.id, load.reason);
                state.nav = Some(Screen::LevelLoading);
            }
            None if state.screen == Screen::LevelLoading
                && state.nav.is_none()
                && !warming
                && (!state.level_loading.connecting || poll.level_ready) =>
            {
                state.level_loading.connecting = false;
                state.nav = Some(Screen::None);
            }
            Some(_)
                if state.screen == Screen::LevelLoading
                    && state.nav.is_none()
                    && state.level_loading.overdue()
                    && !warming =>
            {
                state.nav = Some(Screen::None);
            }
            _ => {}
        }
    }

    let sign_editor_open = poll.sign_editor_open;
    let signing_prompt = poll.signing_prompt;
    let book_open = poll.book_open;
    let book_edit_open = poll.book_edit_open;
    let command_block_open = poll.command_block_open;
    if let Some(req) = command_block_open {
        state.command_block.open(req);
        state.nav = Some(Screen::CommandBlock);
    }
    if let Some(req) = poll.game_master_open {
        state.nav = Some(state.op_blocks.open(req, &shared.0));
    }
    if let Some(req) = sign_editor_open {
        let pos = req.pos;
        if state.screen == Screen::SignEdit {
            let mut s = shared.0.lock().unwrap();
            s.session.sign_updates.push(state.sign_edit.close(None));
        }
        state.sign_edit.open(req);
        state.nav = Some(Screen::SignEdit);
        shared.0.lock().unwrap().session.sign_edit_open_pos = Some(pos);
    }

    if book_open.is_some() || book_edit_open.is_some() {
        let (view, edit) = {
            let s = shared.0.lock().unwrap();
            let selected = s.session.hotbar_selected;
            let book_of = |hand: crate::session::InteractionHand| {
                s.session
                    .hotbar
                    .get(hand.hotbar_index(selected))
                    .and_then(|slot| slot.extra.book.as_deref())
                    .cloned()
            };
            (
                book_open.and_then(&book_of),
                book_edit_open.and_then(|req| book_of(req.hand).map(|book| (req, book, selected))),
            )
        };
        if let Some(book) = view {
            state.book.open_view(&book);
            state.nav = Some(Screen::BookView);
        } else if let Some((req, book, selected)) = edit {
            state.book.open_edit(&book, req.hand, selected, &req.author);
            state.nav = Some(Screen::BookEdit);
        }
    }

    if let Some(dialog) = poll.dialog_show {
        let current = state.screen;
        state.dialog.show(dialog, current);
        state.nav = Some(Screen::Dialog);
    }
    if poll.dialog_clear && state.screen == Screen::Dialog {
        state.nav = Some(state.dialog.clear());
    }

    if signing_prompt && state.screen != Screen::SignedChatPrompt {
        state.nav = Some(Screen::SignedChatPrompt);
    }

    if poll.server_pack_prompt
        && state.screen != Screen::ServerPackPrompt
        && state.nav != Some(Screen::Disconnected)
    {
        state.server_pack_parent = state.nav.unwrap_or(state.screen);
        state.nav = Some(Screen::ServerPackPrompt);
    }

    if state.nav != Some(Screen::Disconnected) {
        if poll.win_game {
            state.win.open();
            state.nav = Some(Screen::WinGame);
        }
        if let Some(text) = poll.code_of_conduct {
            let parent = state.nav.unwrap_or(state.screen);
            state.config_phase.open_code_of_conduct(&text, parent);
            state.nav = Some(Screen::CodeOfConduct);
        }
    }
    #[cfg(feature = "replay")]
    let stays_down = crate::replay::play::world_shown();
    #[cfg(not(feature = "replay"))]
    let stays_down = false;
    if state.nav.is_none() {
        if poll.reconfiguring
            && !stays_down
            && (!state.screen_is_menu() || state.screen == Screen::LevelLoading)
            && !matches!(
                state.screen,
                Screen::Reconfiguring
                    | Screen::CodeOfConduct
                    | Screen::Dialog
                    | Screen::ServerPackPrompt
            )
        {
            state.config_phase.open_reconfig();
            state.nav = Some(Screen::Reconfiguring);
        } else if !poll.reconfiguring && state.screen == Screen::Reconfiguring {
            state.nav = Some(Screen::None);
        }
    }

    if state.nav.is_none() {
        let (sleeping, dead) = (poll.sleeping, poll.dead);
        if let Some((cause, score, hardcore)) = poll.death_opening {
            state.death.open(cause, score, hardcore);
            state.nav = Some(Screen::Death);
        } else if !dead && state.screen == Screen::Death {
            state.nav = Some(Screen::None);
        } else if sleeping && state.screen == Screen::None {
            state.chat.open("");
            state.nav = Some(Screen::Sleep);
        } else if !sleeping && state.screen == Screen::Sleep {
            if state.chat.has_draft() {
                state.nav = Some(Screen::Chat);
            } else {
                state.chat.close();
                state.nav = Some(Screen::None);
            }
        }
    }

    #[cfg(lua_mods)]
    crate::gui::lua_list::poll(&mut state);

    let Some(next) = state.nav.take() else { return };
    #[cfg(feature = "ui_utils")]
    let (silent_close, silent_sign) = state.ui_utils.take_skips();
    #[cfg(not(feature = "ui_utils"))]
    let (silent_close, silent_sign) = (false, false);
    if next == state.screen {
        return;
    }
    let is_container_screen = |s: Screen| s.is_modal();
    let closed_by_server = state.screen.is_container() && container_id == 0;
    if is_container_screen(state.screen)
        && !is_container_screen(next)
        && !matches!(next, Screen::Dialog | Screen::SignEdit)
        && !silent_close
        && !closed_by_server
    {
        let close = if state.screen.is_container() {
            InvAction::CloseWindow(container_id)
        } else {
            InvAction::Close
        };
        shared.0.lock().unwrap().session.inv_actions.push(close);
    }
    if state.screen == Screen::Dialog && next != Screen::Dialog {
        state.dialog.clear();
    }
    if state.screen == Screen::CommandBlock && next != Screen::CommandBlock {
        let mut s = shared.0.lock().unwrap();
        s.session.command_block_pos = None;
        s.session.command_minecart = None;
        s.session.command_block_data = None;
    }
    if state.screen == Screen::TestInstanceBlock && next != Screen::TestInstanceBlock {
        let mut s = shared.0.lock().unwrap();
        s.session.test_instance_pos = None;
        s.session.test_instance_status.clear();
    }
    state.sign_edit.discard = silent_sign;
    enter_screen(next, &mut state, &shared, &mut windows, &buttons);
}

pub(super) fn mouse_look(
    motion: Res<AccumulatedMouseMotion>,
    keys: Res<ButtonInput<KeyCode>>,
    mut angles: ResMut<CameraAngles>,
    shared: Res<Shared>,
    camera: Res<CameraView>,
    state: Res<crate::gui::GuiState>,
    time: Res<Time>,
    mut arrow_bank: Local<Vec2>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    #[cfg(feature = "mobile_ui")]
    if !crate::mobile::mouse::active() {
        return;
    }
    {
        let hand = if state.screen.is_open() || !crate::platform::pointer::is_locked() {
            Vec2::ZERO
        } else {
            #[cfg(feature = "click_gui")]
            let taken = crate::modules::radial_menu::steer(motion.delta);
            #[cfg(not(feature = "click_gui"))]
            let taken = false;
            if taken {
                Vec2::ZERO
            } else {
                hand_turn(motion.delta, &state.options)
            }
        };
        let hand = hand
            + crate::modules::inventory_move::arrows(
                &keys,
                &state,
                time.delta_secs(),
                &mut arrow_bank,
            );
        if hand == Vec2::ZERO && !crate::modules::hooks::drives_look() {
            return;
        }
        apply_look(
            hand.x,
            hand.y,
            &mut angles,
            &shared,
            camera.free(),
            time.delta_secs(),
        );
    }
}

fn hand_turn(delta: Vec2, options: &crate::gui::GuiOptions) -> Vec2 {
    let mut hand = delta * look_scale() * crate::modules::zoom::look_ratio();
    if options.invert_mouse_x {
        hand.x = -hand.x;
    }
    if options.invert_mouse_y {
        hand.y = -hand.y;
    }
    hand
}

const TURN_DEGREES_PER_UNIT: f32 = 0.15;

static LOOK_SCALE_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(TURN_DEGREES_PER_UNIT.to_bits());

pub(crate) fn look_scale() -> f32 {
    f32::from_bits(LOOK_SCALE_BITS.load(std::sync::atomic::Ordering::Relaxed))
}

#[cfg(any(feature = "mobile_ui", feature = "gamepad"))]
pub(crate) fn look_multiplier() -> f32 {
    look_scale() / TURN_DEGREES_PER_UNIT
}

pub(crate) fn set_look_scale(sensitivity: f64) {
    let ss = sensitivity.clamp(0.0, 1.0) * 0.6 + 0.2;
    let scale = (ss * ss * ss * 8.0) as f32 * TURN_DEGREES_PER_UNIT;
    LOOK_SCALE_BITS.store(scale.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

pub(super) fn apply_server_look(
    mut angles: ResMut<CameraAngles>,
    shared: Res<Shared>,
    camera: Res<CameraView>,
) {
    let mut s = shared.0.lock().unwrap();
    let Some(look) = s.pending_look.take() else {
        return;
    };
    if camera.free() {
        return;
    }
    let yaw = look.yaw.apply(angles.yaw);
    let pitch = look.pitch.apply(angles.pitch).clamp(-89., 89.);
    if look.glide {
        let turn = crate::util::mth::wrap_degrees(yaw - angles.yaw);
        let tilt = pitch - angles.pitch;
        angles.glide(turn, tilt);
    } else {
        for glide in &mut angles.glides {
            if matches!(look.yaw, LookTurn::To(_)) {
                glide.yaw = 0.0;
            }
            if matches!(look.pitch, LookTurn::To(_)) {
                glide.pitch = 0.0;
            }
        }
        let by = |axis: LookTurn, moved: f32| {
            if matches!(axis, LookTurn::By(_)) {
                moved
            } else {
                0.0
            }
        };
        let (turn, tilt) = (
            by(look.yaw, yaw - angles.yaw),
            by(look.pitch, pitch - angles.pitch),
        );
        angles.glide(turn, tilt);
    }
    angles.yaw = yaw;
    angles.pitch = pitch;
    s.camera_yaw = yaw;
    s.camera_pitch = pitch;
}

#[derive(Resource, Default)]
pub(super) struct VehicleTurnSpread {
    seq: Option<u32>,
    turn: f32,
    applied: f32,
}

pub(super) fn apply_vehicle_look(
    mut angles: ResMut<CameraAngles>,
    mut spread: ResMut<VehicleTurnSpread>,
    shared: Res<Shared>,
    camera: Res<CameraView>,
) {
    let mut s = shared.0.lock().unwrap();
    let Some(look) = s.session.vehicle_look else {
        *spread = VehicleTurnSpread::default();
        return;
    };
    if camera.free() {
        *spread = VehicleTurnSpread::default();
        return;
    }
    if spread.seq != Some(look.seq) {
        angles.yaw += spread.turn - spread.applied;
        *spread = VehicleTurnSpread {
            seq: Some(look.seq),
            turn: look.turn,
            applied: 0.0,
        };
    }
    let partial = super::systems::partial_ticks(&s);
    let target = look.turn * partial;
    angles.yaw += target - spread.applied;
    spread.applied = target;
    clamp_to_hull(&mut angles, look, partial);
    publish_look(&angles, &mut s);
}

fn publish_look(angles: &CameraAngles, s: &mut crate::session::SharedState) {
    let (yaw, pitch) = match s.pending_look {
        Some(look) => (
            look.yaw.apply(angles.yaw),
            look.pitch.apply(angles.pitch).clamp(-89., 89.),
        ),
        None => (angles.yaw, angles.pitch),
    };
    s.camera_yaw = yaw;
    s.camera_pitch = pitch;
}

fn clamp_to_hull(angles: &mut CameraAngles, look: crate::session::VehicleLook, partial: f32) {
    let hull = look.boat_yaw - look.turn * (1.0 - partial);
    let delta = crate::util::mth::wrap_degrees(angles.yaw - hull);
    let limit = crate::play::riding::RIDER_YAW_LIMIT;
    let clip = delta.clamp(-limit, limit) - delta;
    angles.yaw += clip;
    let mut clip = clip;
    for glide in angles.glides.iter_mut().rev() {
        if glide.yaw * clip < 0.0 {
            let taken = clip.abs().min(glide.yaw.abs()).copysign(clip);
            glide.yaw += taken;
            clip -= taken;
        }
    }
}

pub(crate) fn apply_look(
    dx: f32,
    dy: f32,
    angles: &mut CameraAngles,
    shared: &Shared,
    freecam_active: bool,
    dt: f32,
) {
    let hand = (dx, dy);
    let ((dx, dy), hand) = if !freecam_active && crate::modules::hooks::shapes_look() {
        let s = shared.0.lock().unwrap();
        crate::modules::hooks::look_delta(&s, angles.yaw, angles.pitch, dt, hand)
    } else {
        (hand, hand)
    };

    angles.yaw -= dx;
    let by_hand = (angles.pitch - hand.1).clamp(-89., 89.);
    angles.pitch = (angles.pitch - dy).clamp(-89., 89.);
    let tilt = angles.pitch - by_hand;
    angles.glide(hand.0 - dx, tilt);
    if freecam_active {
        return;
    }
    let mut s = shared.0.lock().unwrap();
    if let Some(look) = s.session.vehicle_look {
        clamp_to_hull(angles, look, super::systems::partial_ticks(&s));
    }
    publish_look(angles, &mut s);
}

pub(crate) fn bot_movement_input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    camera: Res<CameraView>,
    time: Res<Time>,
    shared: Res<Shared>,
    state: Res<crate::gui::GuiState>,
    mut intent: ResMut<crate::renderer::intent::Intent>,
    mut last_forward_tap: Local<Option<f32>>,
    mut sprint_latch: Local<bool>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    let toggle_mode = state.options.toggle_sprint;
    let allowed = crate::modules::inventory_move::allowed(&state);
    if camera.free() || allowed == 0 || crate::gui::keyboard_elsewhere() {
        *last_forward_tap = None;
        if !toggle_mode {
            *sprint_latch = false;
        }
        return;
    }
    let binds = &state.keybinds;
    let down = |action| binds.down(action, &keys, &buttons);
    let fwd = down(Action::Forward);
    let back = down(Action::Back);
    let left = down(Action::Left);
    let right = down(Action::Right);
    let jump = down(Action::Jump);
    let shift = allowed & MOVE_SNEAK != 0 && down(Action::Sneak);
    let sprint_key = down(Action::Sprint);
    let may_sprint = allowed & MOVE_SPRINT != 0;

    let (flying, blind) = {
        let mut s = shared.0.lock().unwrap();
        s.session.auto_jump = state.options.auto_jump;
        let blind = crate::play::mob_effects::has(&s.session.active_effects, "blindness");
        (s.session.flying, blind)
    };
    let now = time.elapsed_secs();
    if may_sprint && state.options.double_tap_sprint && binds.just(Action::Forward, &keys, &buttons)
    {
        if last_forward_tap.is_some_and(|t| now - t <= FLY_DOUBLE_TAP_SECS) {
            *sprint_latch = !toggle_mode || !*sprint_latch;
            *last_forward_tap = None;
        } else {
            *last_forward_tap = Some(now);
        }
    }
    let sprint = if toggle_mode {
        if may_sprint && binds.just(Action::Sprint, &keys, &buttons) {
            *sprint_latch = !*sprint_latch;
        }
        *sprint_latch && !shift
    } else {
        if !fwd || shift || blind {
            *sprint_latch = false;
        }
        sprint_key || *sprint_latch
    };
    let descend = flying && shift;

    let held = (fwd as u8) * MOVE_FORWARD
        | (back as u8) * MOVE_BACK
        | (left as u8) * MOVE_LEFT
        | (right as u8) * MOVE_RIGHT
        | (jump as u8) * MOVE_JUMP
        | (sprint as u8) * MOVE_SPRINT
        | (descend as u8) * MOVE_DESCEND
        | (shift as u8) * MOVE_SNEAK;
    intent.walk(held & allowed);
}

pub(super) const FLY_DOUBLE_TAP_SECS: f32 = 7.0 / 20.0;

pub(super) fn flight_toggle_input(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    camera: Res<CameraView>,
    time: Res<Time>,
    shared: Res<Shared>,
    mut last_tap: Local<Option<f32>>,
    state: Res<crate::gui::GuiState>,
) {
    if !state.keybinds.just(Action::Jump, &keys, &buttons)
        || camera.free()
        || crate::modules::inventory_move::allowed(&state) & MOVE_JUMP == 0
    {
        return;
    }
    let now = time.elapsed_secs();
    if !state.screen.is_open() {
        crate::modules::auto_wind_charge::tap(now);
        crate::modules::air_jump::tap();
    }
    let doubled = last_tap.is_some_and(|t| now - t <= FLY_DOUBLE_TAP_SECS);
    if !doubled {
        *last_tap = Some(now);
        return;
    }
    *last_tap = None;

    let mut s = shared.0.lock().unwrap();
    if matches!(s.session.gamemode, Gamemode::Creative | Gamemode::Spectator) {
        s.session.fly_toggle = true;
    }
}

pub(super) fn window_focus_cursor(
    mut events: bevy::ecs::message::MessageReader<WindowFocused>,
    mut cursor_opts: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    for ev in events.read() {
        if !ev.focused {
            if let Ok(opts) = cursor_opts.single_mut() {
                super::systems::apply_cursor(opts, CursorGrabMode::None, true);
            }
        }
    }
}

pub(super) fn pause_on_lost_focus(
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    view: Res<super::FrameView>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
    mut windows: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut last_active: Local<f32>,
) {
    if cfg!(feature = "mobile_ui") {
        return;
    }
    let now = time.elapsed_secs();
    let focused = windows.single().map_or(true, |(window, _)| {
        crate::platform::keyboard::window_active(window.focused)
    });
    if focused || !view.in_world {
        *last_active = now;
        return;
    }
    if now - *last_active > 0.5 && !state.screen.is_open() {
        crate::log_info!("input", "pausing: window lost focus");
        enter_screen(
            crate::gui::Screen::Pause,
            &mut state,
            &shared,
            &mut windows,
            &buttons,
        );
    }
}

pub(super) fn track_lifecycle(
    mut lifecycle: bevy::ecs::message::MessageReader<bevy::window::AppLifecycle>,
) {
    for event in lifecycle.read() {
        match event {
            bevy::window::AppLifecycle::Suspended => {
                crate::platform::notify::suspended();
                if let Some(q) = crate::CHUNK_Q.get() {
                    q.set_paused(true);
                }
                crate::client::bot::start_in_background();
                #[cfg(all(feature = "render_lod", not(target_arch = "wasm32")))]
                crate::client::lod_disk::flush();
                #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
                crate::audio::devices::set_suspended(true);
                #[cfg(singleplayer)]
                crate::singleplayer::backend::set_paused(true);
            }
            bevy::window::AppLifecycle::Running => {
                crate::platform::notify::resumed();
                if let Some(q) = crate::CHUNK_Q.get() {
                    q.set_paused(false);
                }
                #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
                crate::audio::devices::set_suspended(false);
            }
            _ => {}
        }
    }
}

pub(super) fn drop_world_caches(#[cfg(resource_packs)] mut state: ResMut<crate::gui::GuiState>) {
    super::maps::clear();
    #[cfg(resource_packs)]
    state.resourcepacks.forget_server();
}

pub(super) fn web_pointer_lock(
    buttons: Res<ButtonInput<MouseButton>>,
    shared: Res<Shared>,
    #[cfg_attr(feature = "mobile_ui", allow(unused_mut))] mut state: ResMut<crate::gui::GuiState>,
    #[cfg_attr(feature = "mobile_ui", allow(unused_mut))] mut windows: Query<
        (&mut Window, &mut CursorOptions),
        With<PrimaryWindow>,
    >,
    mut held_frames: Local<u32>,
    time: Res<Time>,
    mut screen_seen: Local<f32>,
) {
    #[cfg(feature = "mobile_ui")]
    {
        let _ = (
            buttons,
            shared,
            state,
            windows,
            held_frames,
            time,
            screen_seen,
        );
        return;
    }
    #[cfg(not(feature = "mobile_ui"))]
    {
        if !cfg!(target_arch = "wasm32") {
            return;
        }
        let claimed = crate::platform::pointer::take_claimed();
        let now = time.elapsed_secs();
        if state.screen.is_open() {
            *screen_seen = now;
            if crate::platform::pointer::is_locked() {
                crate::platform::pointer::unlock();
            }
            *held_frames = 0;
            return;
        }
        let pressed =
            buttons.just_pressed(MouseButton::Left) || buttons.just_pressed(MouseButton::Right);
        if crate::platform::pointer::is_locked() {
            if claimed && pressed {
                state.claim_buttons(&buttons);
            }
            *held_frames = held_frames.saturating_add(1);
            return;
        }
        const SETTLED: u32 = 3;
        const CLOSE_GRACE: f32 = 0.6;
        if std::mem::take(&mut *held_frames) >= SETTLED && now - *screen_seen > CLOSE_GRACE {
            crate::log_info!("input", "pausing: pointer lock lost");
            enter_screen(
                crate::gui::Screen::Pause,
                &mut state,
                &shared,
                &mut windows,
                &buttons,
            );
            return;
        }
        if pressed {
            crate::platform::pointer::lock();
            state.claim_buttons(&buttons);
        }
    }
}

pub(super) fn fullscreen_key(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    #[cfg_attr(any(target_arch = "wasm32", target_os = "android"), allow(unused_mut))]
    mut state: ResMut<crate::gui::GuiState>,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))] mut windows: Query<
        (&mut Window, Option<&bevy::window::OnMonitor>),
        With<bevy::window::PrimaryWindow>,
    >,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))] monitors: Query<
        &bevy::window::Monitor,
    >,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))] time: Res<
        Time<bevy::time::Real>,
    >,
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))] mut last_toggle: Local<
        Option<f64>,
    >,
    #[cfg(target_arch = "wasm32")] mut captured: Local<bool>,
) {
    let pressed = state.keybinds.just(Action::Fullscreen, &keys, &buttons);

    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    {
        use bevy::window::{MonitorSelection, WindowMode};
        const ECHO_SECS: f64 = 0.5;
        let now = time.elapsed_secs_f64();
        let echo = last_toggle.is_some_and(|at| now - at < ECHO_SECS);
        if pressed && !echo {
            state.options.fullscreen = !state.options.fullscreen;
            crate::gui::save_options(&state.options);
        }
        let wanted = state.options.fullscreen;
        if let Ok((window, Some(on))) = windows.single()
            && let Ok(monitor) = monitors.get(on.0)
        {
            let scale = window.scale_factor();
            let size = crate::gui::window_size(&state.options);
            if size != crate::gui::WINDOW_SIZE_DEFAULT
                && covers_monitor(size.0 as f32 * scale, size.1 as f32 * scale, monitor)
            {
                (state.options.window_width, state.options.window_height) =
                    crate::gui::WINDOW_SIZE_DEFAULT;
                crate::gui::save_options(&state.options);
            }
        }
        if let Ok((mut window, _)) = windows.single_mut()
            && matches!(window.mode, WindowMode::Windowed) == wanted
        {
            window.mode = if wanted {
                WindowMode::BorderlessFullscreen(MonitorSelection::Current)
            } else {
                WindowMode::Windowed
            };
            *last_toggle = Some(now);
        }
    }

    #[cfg(target_arch = "wasm32")]
    {
        if pressed {
            crate::platform::fullscreen::toggle();
        }
        let fullscreen = crate::platform::fullscreen::is_fullscreen();
        if fullscreen != *captured {
            *captured = fullscreen;
            crate::platform::fullscreen::capture_escape(fullscreen);
        }
    }

    #[cfg(target_os = "android")]
    let _ = pressed;
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn covers_monitor(width: f32, height: f32, monitor: &bevy::window::Monitor) -> bool {
    width.round() >= monitor.physical_width as f32
        && height.round() >= monitor.physical_height as f32
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub(super) fn remember_window_size(
    mut resized: bevy::ecs::message::MessageReader<bevy::window::WindowResized>,
    windows: Query<(Entity, &Window, Option<&bevy::window::OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<&bevy::window::Monitor>,
    time: Res<Time<bevy::time::Real>>,
    mut state: ResMut<crate::gui::GuiState>,
    mut last_resize: Local<Option<f64>>,
) {
    const SETTLE_SECS: f64 = 0.5;
    let Ok((entity, window, on)) = windows.single() else {
        resized.clear();
        return;
    };
    let now = time.elapsed_secs_f64();
    if resized.read().any(|e| e.window == entity) {
        *last_resize = Some(now);
        return;
    }
    let Some(at) = *last_resize else {
        return;
    };
    if now - at < SETTLE_SECS {
        return;
    }
    *last_resize = None;
    if state.options.fullscreen || !matches!(window.mode, bevy::window::WindowMode::Windowed) {
        return;
    }
    if let Some(monitor) = on.and_then(|on| monitors.get(on.0).ok())
        && covers_monitor(
            window.physical_width() as f32,
            window.physical_height() as f32,
            monitor,
        )
    {
        return;
    }
    let size = (
        window.width().round() as u32,
        window.height().round() as u32,
    );
    if size.0 == 0 || size.1 == 0 || size == crate::gui::window_size(&state.options) {
        return;
    }
    state.options.window_width = size.0;
    state.options.window_height = size.1;
    crate::gui::save_options(&state.options);
}

pub(super) fn poll_module_binds(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    shared: Res<Shared>,
    state: Res<crate::gui::GuiState>,
) {
    use crate::gui::keybinds::Bound;
    use crate::modules::store;

    #[cfg(lua_mods)]
    crate::modules::script::poll_keys(
        &keys,
        &buttons,
        state.screen.is_open(),
        state.screen == crate::gui::Screen::LuaList,
    );
    crate::modules::inventory_tweaks::poll_keys(&keys, &buttons);
    if state.screen.is_open() {
        return;
    }
    #[cfg(feature = "ui_utils")]
    crate::modules::ui_utils::poll_restore(&keys, &buttons);
    crate::modules::lunge_swap::poll_key(&keys, &buttons);
    crate::modules::pearl_catch::poll_key(&keys, &buttons);
    crate::modules::escape_web::poll_key(&keys, &buttons);
    crate::modules::elytra_swap::poll_key(&keys, &buttons);
    crate::modules::auto_wind_charge::poll_key(&keys, &buttons);
    crate::modules::dash::poll_key(&keys, &buttons);
    crate::modules::fly_follower::poll_key(&keys, &buttons);
    #[cfg(lua_mods)]
    if crate::modules::script::wants_keys() {
        let pressed = (keys.get_just_pressed().map(|&k| Bound::Key(k)))
            .chain(buttons.get_just_pressed().map(|&b| Bound::Mouse(b)));
        for bound in pressed {
            let key = bound.serialized_name();
            if key != Bound::Unbound.serialized_name() {
                crate::modules::script::key_down(key, bound.display_name());
            }
        }
    }
    for m in crate::modules::registry::modules() {
        let id = m.id;
        let pressed = match store().bind(id) {
            Bound::Unbound => false,
            Bound::Key(code) => keys.just_pressed(code),
            Bound::Mouse(button) => buttons.just_pressed(button),
        };
        if pressed {
            store().toggle(id);
            crate::modules::commands::key_toggled(&shared.0, id);
        }
    }
}

#[cfg(feature = "click_gui")]
pub(super) fn poll_radial_menu(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    shared: Res<Shared>,
    state: Res<crate::gui::GuiState>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let focused = windows
        .single()
        .is_ok_and(|w| crate::platform::keyboard::window_active(w.focused));
    #[cfg(feature = "mobile_ui")]
    let focused = focused && crate::mobile::mouse::active();
    let free = focused && !state.screen.is_open() && !crate::gui::keyboard_elsewhere();
    crate::modules::radial_menu::poll_key(&keys, &buttons, &shared.0, free);
}

pub(super) fn toggle_third_person(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut camera: ResMut<CameraView>,
    state: Res<crate::gui::GuiState>,
) {
    if state.screen.is_open() {
        return;
    }
    if state
        .keybinds
        .just(Action::TogglePerspective, &keys, &buttons)
    {
        camera.cycle_perspective();
    }
}

pub(super) fn toggle_freecam(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut view: ResMut<CameraView>,
    mut angles: ResMut<CameraAngles>,
    shared: Res<Shared>,
    camera: Query<&Transform, With<WorldCamera>>,
    origin: Res<super::RenderOrigin>,
    state: Res<crate::gui::GuiState>,
) {
    if !state.screen.is_open() && state.keybinds.just(Action::Freecam, &keys, &buttons) {
        #[cfg(feature = "replay")]
        let in_replay = crate::replay::active();
        #[cfg(not(feature = "replay"))]
        let in_replay = false;
        if in_replay {
            #[cfg(feature = "replay")]
            crate::replay::play::toggle_follow();
        } else {
            crate::modules::freecam::toggle();
            crate::modules::commands::key_toggled(&shared.0, crate::modules::registry::Id::Freecam);
        }
    }
    let want = crate::modules::freecam::active();
    if want == view.free {
        return;
    }
    view.free = want;
    if want {
        if let Ok(t) = camera.single() {
            view.free_eye = origin.to_world(t.translation);
        }
    } else {
        let mut s = shared.0.lock().unwrap();
        angles.yaw = s.camera_yaw;
        angles.pitch = s.camera_pitch;
        s.pending_look = s.pending_look.filter(|look| look.glide);
    }
}

pub(crate) fn freecam_movement(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut view: ResMut<CameraView>,
    angles: Res<CameraAngles>,
    time: Res<Time>,
    state: Res<crate::gui::GuiState>,
    mut touch: ResMut<FreecamTouch>,
) {
    let touch = std::mem::take(&mut *touch);
    let allowed = crate::modules::inventory_move::allowed(&state);
    if !view.free || allowed == 0 {
        return;
    }
    let binds = &state.keybinds;
    let down = |action| binds.down(action, &keys, &buttons);
    let sprint = allowed & MOVE_SPRINT != 0 && down(Action::Sprint);
    let speed = crate::modules::freecam::speed(sprint || touch.sprint);
    let dt = time.delta_secs();
    let eye = &mut view.free_eye;
    let step = |dir: Vec3| (dir * speed * dt).as_dvec3();

    let yaw_rad = angles.yaw.to_radians();
    let forward = Vec3::new(-yaw_rad.sin(), 0.0, -yaw_rad.cos());
    let right = Vec3::new(yaw_rad.cos(), 0.0, -yaw_rad.sin());

    if down(Action::Forward) {
        *eye += step(forward);
    }
    if down(Action::Back) {
        *eye -= step(forward);
    }
    if down(Action::Right) {
        *eye += step(right);
    }
    if down(Action::Left) {
        *eye -= step(right);
    }
    if (allowed & MOVE_JUMP != 0 && down(Action::Jump)) || touch.up {
        *eye += step(Vec3::Y);
    }
    if (allowed & MOVE_SNEAK != 0 && down(Action::Sneak)) || touch.down {
        *eye -= step(Vec3::Y);
    }
    if touch.dir != Vec2::ZERO {
        *eye += step(forward * touch.dir.y + right * touch.dir.x);
    }
}

pub(crate) fn handle_mouse_input(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut key_events: MessageReader<bevy::input::keyboard::KeyboardInput>,
    shared: Res<Shared>,
    state: ResMut<crate::gui::GuiState>,
    intent: ResMut<crate::renderer::intent::Intent>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    let key_events: Vec<_> = key_events.read().collect();
    #[cfg(feature = "mobile_ui")]
    if !crate::mobile::mouse::active()
        && !state
            .keybinds
            .pad
            .held
            .any_pressed([Action::Attack, Action::Use, Action::PickItem])
    {
        return;
    }
    handle_mouse_input_desktop(buttons, keys, &key_events, shared, state, intent);
}

fn handle_mouse_input_desktop(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    key_events: &[&bevy::input::keyboard::KeyboardInput],
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
    mut intent: ResMut<crate::renderer::intent::Intent>,
) {
    if state.screen.is_open() {
        state.claim_buttons(&buttons);
        shared.0.lock().unwrap().session.clear_clicks();
        return;
    }
    state.screen_buttons.retain(|b| buttons.pressed(*b));
    let binds = &state.keybinds;
    let owned = state.screen_buttons.as_slice();
    let elsewhere = crate::gui::keyboard_elsewhere();
    let ours = |a| {
        !binds.screen_owned(a, owned)
            && !(elsewhere && matches!(binds.bound(a), crate::gui::keybinds::Bound::Key(_)))
    };
    let down = |a| ours(a) && binds.down(a, &keys, &buttons);
    let just = |a| ours(a) && binds.just(a, &keys, &buttons);
    let clicked = |a| ours(a) && binds.clicks(a, key_events.iter().copied(), &buttons) > 0;
    intent.hold(down(Action::Attack), down(Action::Use));
    intent.click(just(Action::Attack), just(Action::Use));
    intent.repeat(clicked(Action::Attack), clicked(Action::Use));
    if clicked(Action::PickItem) {
        intent.pick(keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight));
    }
}

pub(super) fn handle_hotbar_keys(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
) {
    if state.screen.is_open() {
        return;
    }
    for (i, action) in crate::gui::keybinds::HOTBAR.into_iter().enumerate() {
        if state.keybinds.just(action, &keys, &buttons) {
            let mut s = shared.0.lock().unwrap();
            if s.session.gamemode == Gamemode::Spectator {
                let tab_list = s.session.tab_list.clone();
                drop(s);
                if let Some(uuid) =
                    state
                        .spectator_menu
                        .on_hotbar_selected(i as u8, &tab_list, time.elapsed_secs())
                {
                    shared.0.lock().unwrap().session.spectator_teleport_target = Some(uuid);
                }
            } else if s.session.gamemode == Gamemode::Creative
                && (state
                    .keybinds
                    .down(Action::LoadHotbarActivator, &keys, &buttons)
                    || state
                        .keybinds
                        .down(Action::SaveHotbarActivator, &keys, &buttons))
            {
                if state
                    .keybinds
                    .down(Action::LoadHotbarActivator, &keys, &buttons)
                {
                    s.session.inv_actions.push(InvAction::LoadHotbar(i as u8));
                } else {
                    s.session.inv_actions.push(InvAction::SaveHotbar(i as u8));
                    let text = crate::gui::tooltip::translate(
                        "inventory.hotbarSaved",
                        &[
                            state
                                .keybinds
                                .bound(Action::LoadHotbarActivator)
                                .display_name()
                                .to_owned(),
                            state.keybinds.bound(action).display_name().to_owned(),
                        ],
                    );
                    s.session.set_action_bar(vec![crate::text::Span::new(text)]);
                }
            } else {
                s.session.hotbar_target = Some(i as u8);
            }
            break;
        }
    }
}

pub(super) fn handle_spectator_action_key(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
) {
    if state.screen.is_open() {
        return;
    }
    if !state
        .keybinds
        .just(Action::SpectatorAction, &keys, &buttons)
    {
        return;
    }
    let s = shared.0.lock().unwrap();
    if s.session.gamemode != Gamemode::Spectator {
        return;
    }
    let tab_list = s.session.tab_list.clone();
    drop(s);
    if let Some(uuid) = state
        .spectator_menu
        .on_action_key(&tab_list, time.elapsed_secs())
    {
        shared.0.lock().unwrap().session.spectator_teleport_target = Some(uuid);
    }
}

pub(crate) fn wheel_notches(wheel: &AccumulatedMouseScroll) -> Vec2 {
    const PIXELS_PER_NOTCH: f32 = 100.0;
    #[cfg(target_arch = "wasm32")]
    const LINES_PER_NOTCH: f32 = 3.0;
    #[cfg(not(target_arch = "wasm32"))]
    const LINES_PER_NOTCH: f32 = 1.0;

    let per = match wheel.unit {
        MouseScrollUnit::Line => LINES_PER_NOTCH,
        MouseScrollUnit::Pixel => PIXELS_PER_NOTCH,
    };
    wheel.delta / per
}

pub(crate) fn scroll_notches(
    wheel: &AccumulatedMouseScroll,
    options: &crate::gui::GuiOptions,
) -> Vec2 {
    let notches = wheel_notches(wheel);
    let sensitivity = options.mouse_wheel_sensitivity as f32;
    let axis = |v: f32| {
        let v = if !options.discrete_mouse_scroll || v == 0.0 {
            v
        } else {
            v.signum()
        };
        v * sensitivity
    };
    Vec2::new(axis(notches.x), axis(notches.y))
}

pub(crate) fn accumulate_scroll(acc: &mut (f64, f64), dx: f64, dy: f64) -> (i32, i32) {
    if dx == 0.0 && dy == 0.0 {
        return (0, 0);
    }
    let signum = |v: f64| if v == 0.0 { 0.0 } else { v.signum() };
    if acc.0 != 0.0 && signum(dx) != signum(acc.0) {
        acc.0 = 0.0;
    }
    if acc.1 != 0.0 && signum(dy) != signum(acc.1) {
        acc.1 = 0.0;
    }
    acc.0 += dx;
    acc.1 += dy;
    let (wx, wy) = (acc.0.trunc() as i32, acc.1.trunc() as i32);
    if wx == 0 && wy == 0 {
        return (0, 0);
    }
    acc.0 -= wx as f64;
    acc.1 -= wy as f64;
    (wx, wy)
}

pub(crate) fn next_scroll_selection(wheel: f64, current: i32, limit: i32) -> i32 {
    let step = if wheel > 0.0 {
        1
    } else if wheel < 0.0 {
        -1
    } else {
        0
    };
    let mut selected = (current - step).max(-1);
    while selected < 0 {
        selected += limit;
    }
    while selected >= limit {
        selected -= limit;
    }
    selected
}

pub(super) fn handle_hotbar_scroll(
    wheel: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
    shared: Res<Shared>,
    state: Res<crate::gui::GuiState>,
    mut acc: Local<(f64, f64)>,
) {
    if state.screen.is_open() {
        return;
    }
    let notches = scroll_notches(&wheel, &state.options);
    let (dx, dy) = (notches.x as f64, notches.y as f64);
    if dx == 0.0 && dy == 0.0 {
        return;
    }
    #[cfg(lua_mods)]
    if crate::modules::script::scroll(if dy == 0.0 { -dx as f32 } else { dy as f32 }) {
        return;
    }
    if crate::modules::dash::claims_scroll(keys.pressed(KeyCode::AltLeft)) {
        let (wx, wy) = accumulate_scroll(&mut acc, dx, dy);
        crate::modules::dash::take_scroll(wx.unsigned_abs() + wy.unsigned_abs());
        return;
    }
    let mut s = shared.0.lock().unwrap();
    if s.session.gamemode == Gamemode::Spectator {
        return;
    }
    let (wx, wy) = accumulate_scroll(&mut acc, dx, dy);
    if wx == 0 && wy == 0 {
        return;
    }
    let notches = if wy == 0 { -wx } else { wy };

    let current = s.session.hotbar_target.unwrap_or(s.session.hotbar_selected) as i32;
    let next = next_scroll_selection(notches as f64, current, HOTBAR_SLOTS);
    if next != current {
        s.session.hotbar_target = Some(next as u8);
    }
}

pub(super) const HOTBAR_SLOTS: i32 = 9;

pub(super) fn handle_spectator_fly_speed_scroll(
    wheel: Res<AccumulatedMouseScroll>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
    mut acc: Local<(f64, f64)>,
) {
    if state.screen.is_open() {
        return;
    }
    let dy = scroll_notches(&wheel, &state.options).y;
    if dy == 0.0 {
        return;
    }
    #[cfg(lua_mods)]
    if crate::modules::script::scroll_claimed() {
        return;
    }
    if crate::modules::dash::claims_scroll(keys.pressed(KeyCode::AltLeft)) {
        return;
    }
    let mut s = shared.0.lock().unwrap();
    if s.session.gamemode != Gamemode::Spectator {
        return;
    }
    if !state.spectator_menu.is_open() {
        s.session.fly_speed_scroll += dy * 0.005;
        return;
    }
    let tab_list = s.session.tab_list.clone();
    drop(s);
    let (_, notches) = accumulate_scroll(&mut acc, 0.0, dy as f64);
    if notches != 0 {
        state
            .spectator_menu
            .on_scroll(notches, &tab_list, time.elapsed_secs());
    }
}

pub(crate) fn send_typed(shared: &crate::session::SharedMutex, line: String) {
    let Some(line) = crate::modules::commands::intercept(shared, line) else {
        return;
    };
    #[cfg(feature = "click_gui")]
    crate::modules::login_manager::typed(shared, &line);
    #[cfg(target_arch = "wasm32")]
    crate::client::chat_trace::queued(&line);
    #[cfg(lua_mods)]
    {
        let _ = shared;
        crate::modules::script::typed(line);
    }
    #[cfg(not(lua_mods))]
    shared.lock().unwrap().session.outgoing_chat.push(line);
}

pub(super) fn toggle_screen(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    shared: Res<Shared>,
    mut state: ResMut<crate::gui::GuiState>,
    mut windows: Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    gui_input: Res<crate::gui::GuiInput>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    use crate::gui::Screen;

    if crate::gui::keyboard_elsewhere() {
        return;
    }

    let field_escape = !state.screen_is_menu() && crate::platform::keyboard::take_escape();

    let guard = std::mem::take(&mut state.keybinds.escape_guard);
    if state.keybinds.capturing.is_some() || (guard && state.keybinds.escape_pressed(&keys)) {
        return;
    }

    #[cfg(feature = "click_gui")]
    {
        let click_gui = state.keybinds.just(Action::ClickGui, &keys, &buttons);
        if state.screen == Screen::ClickGui {
            let click_gui = click_gui && !state.clickgui.typing();
            let escape =
                (state.keybinds.escape_pressed(&keys) || field_escape) && !state.clickgui.escape();
            if click_gui || escape {
                let back = state.clickgui_parent;
                enter_screen(back, &mut state, &shared, &mut windows, &buttons);
            }
            return;
        }
        if click_gui && (state.screen == Screen::None || state.screen_is_menu()) {
            state.clickgui_parent = state.screen;
            enter_screen(
                Screen::ClickGui,
                &mut state,
                &shared,
                &mut windows,
                &buttons,
            );
            return;
        }
    }

    #[cfg(feature = "hud_editor")]
    {
        let hud_key = state.keybinds.just(Action::HudEditor, &keys, &buttons);
        if state.screen == Screen::HudEditor {
            let escape =
                (state.keybinds.escape_pressed(&keys) || field_escape) && !state.hud_state.escape();
            if hud_key || escape {
                let back = state.hud_state.parent;
                enter_screen(back, &mut state, &shared, &mut windows, &buttons);
            }
            return;
        }
        if hud_key && (state.screen == Screen::None || state.screen_is_menu()) {
            state.hud_state.parent = state.screen;
            state.hud_state.over_menu = state.screen_is_menu();
            enter_screen(
                Screen::HudEditor,
                &mut state,
                &shared,
                &mut windows,
                &buttons,
            );
            return;
        }
    }

    let creative_search_focused =
        state.screen == Screen::Creative && state.creative.search_focused();
    #[cfg(feature = "ui_utils")]
    let ui_utils_typing = state.ui_utils.holds_keyboard();
    #[cfg(not(feature = "ui_utils"))]
    let ui_utils_typing = false;
    let toggle_key = state.keybinds.just(Action::Inventory, &keys, &buttons)
        && !state.screen.chat_open()
        && state.screen != Screen::SignEdit
        && state.screen != Screen::CommandBlock
        && !state.screen.is_op_block_editor()
        && !matches!(
            state.screen,
            Screen::BookView | Screen::BookEdit | Screen::BookSign
        )
        && !state.screen.is_local_overlay()
        && !creative_search_focused
        && !state.anvil_typing()
        && !ui_utils_typing;
    let close_key = state.keybinds.escape_pressed(&keys) || field_escape;
    #[cfg(feature = "ui_utils")]
    let close_key = close_key && !state.ui_utils.take_escape();
    #[cfg(lua_mods)]
    let close_key = close_key
        || (state.screen == Screen::LuaList
            && keys.just_pressed(KeyCode::ShiftRight)
            && state.lua_list.windowed());
    #[cfg(target_arch = "wasm32")]
    let pause_key = state.keybinds.just(Action::Pause, &keys, &buttons);
    #[cfg(not(target_arch = "wasm32"))]
    let pause_key = false;
    let enter_from_field = state.screen.chat_open() && crate::platform::keyboard::take_enter();
    let submit_key = state.screen.chat_open()
        && (keys.just_pressed(KeyCode::Enter)
            || keys.just_pressed(KeyCode::NumpadEnter)
            || enter_from_field);

    if state.screen_is_menu() {
        return;
    }

    #[cfg(voice_chat)]
    let voice_key = state.keybinds.just(Action::VoiceChat, &keys, &buttons);
    #[cfg(not(voice_chat))]
    let voice_key = false;
    #[cfg(feature = "replay")]
    let replay_key = crate::replay::active()
        && (keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter));
    #[cfg(not(feature = "replay"))]
    let replay_key = false;

    #[cfg(lua_mods)]
    let lua_escape = close_key && state.screen == Screen::LuaList && state.lua_list.escape();
    #[cfg(not(lua_mods))]
    let lua_escape = false;

    let next = if state.screen == Screen::Pause || state.screen.is_options() {
        if close_key || (pause_key && state.screen == Screen::Pause) {
            #[cfg(feature = "shader_support")]
            let stepped_within = (state.screen == Screen::ShaderOptions
                && state.shaderpacks.pop_screen())
                || (state.screen == Screen::ShaderPacks && state.shaderpacks.cancel_prompt());
            #[cfg(not(feature = "shader_support"))]
            let stepped_within = false;
            #[cfg(resource_packs)]
            let stepped_within = stepped_within
                || (state.screen == Screen::ResourcePacks && state.resourcepacks.cancel_prompt());
            #[cfg(resource_packs)]
            if state.screen == Screen::ResourcePacks && !stepped_within {
                state.resourcepacks.apply();
            }

            if stepped_within {
                None
            } else {
                Some(match state.screen {
                    Screen::Options => state.options_parent,
                    #[cfg(feature = "render_lod")]
                    Screen::LodOptions => Screen::VideoSettings,
                    #[cfg(feature = "shader_support")]
                    Screen::ShaderPacks => Screen::VideoSettings,
                    #[cfg(feature = "shader_support")]
                    Screen::ShaderOptions => Screen::ShaderPacks,
                    #[cfg(explore_modrinth)]
                    Screen::ExplorePacks => Screen::ResourcePacks,
                    #[cfg(feature = "mobile_ui")]
                    Screen::TouchLayout => Screen::Controls,
                    Screen::MouseSettings => Screen::Controls,
                    #[cfg(feature = "gamepad")]
                    Screen::GamepadSettings => Screen::Controls,
                    #[cfg(all(feature = "mobile_ui", target_os = "android"))]
                    Screen::GyroSettings => Screen::Controls,
                    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
                    Screen::ExportAssets => Screen::ManageStorage,
                    Screen::ExportLog => Screen::ManageStorage,
                    Screen::Networking => Screen::ManageStorage,
                    #[cfg(feature = "benchmark_feature")]
                    Screen::Benchmark => Screen::GameSettings,
                    s if s.is_options() => Screen::Options,
                    _ => Screen::None,
                })
            }
        } else {
            None
        }
    } else if state.screen == Screen::Chat {
        if (close_key || submit_key) && state.chat.dismiss_link_prompt() {
            None
        } else if close_key && state.chat.hide_suggestions() {
            None
        } else if close_key || submit_key {
            if submit_key && let Some(line) = state.chat.submit() {
                send_typed(&shared.0, line);
            }
            if submit_key && crate::gui::chat::texting() {
                None
            } else {
                state.chat.close();
                Some(Screen::None)
            }
        } else {
            None
        }
    } else if state.screen == Screen::CommandBlock {
        if close_key && state.command_block.hide_suggestions() {
            None
        } else if close_key {
            Some(Screen::None)
        } else {
            None
        }
    } else if state.screen == Screen::Dialog {
        if close_key {
            let out = state.dialog.on_escape(&shared.0);
            if let Some(command) = out.chat {
                state.chat.open(&command);
                Some(Screen::Chat)
            } else {
                out.nav
            }
        } else {
            None
        }
    } else if state.screen == Screen::Sleep {
        let taken = ((close_key || submit_key) && state.chat.dismiss_link_prompt())
            || (close_key && state.chat.hide_suggestions());
        if !taken && submit_key {
            if let Some(line) = state.chat.submit() {
                send_typed(&shared.0, line);
            }
        } else if !taken && close_key {
            shared.0.lock().unwrap().leave_bed_requested = true;
        }
        None
    } else if matches!(
        state.screen,
        Screen::WinGame | Screen::CodeOfConduct | Screen::Reconfiguring | Screen::ServerPackPrompt
    ) {
        None
    } else if state.screen == Screen::Death {
        None
    } else if state.screen == Screen::GameModeSwitcher {
        if state.keybinds.just(Action::SwitchGameMode, &keys, &buttons) {
            state.gamemode_switcher.select_next();
        }
        if state
            .keybinds
            .released(Action::DebugModifier, &keys, &buttons)
        {
            switch_gamemode(state.gamemode_switcher.hovered(), &shared);
            Some(Screen::None)
        } else if close_key {
            Some(Screen::None)
        } else {
            None
        }
    } else if state.screen == Screen::Statistics {
        close_key.then_some(Screen::Pause)
    } else if state.screen == Screen::Credits {
        None
    } else if state.screen == Screen::WorldOptions {
        None
    } else if is_in_world_game_rules(state.screen) {
        None
    } else if state.screen == Screen::Advancements {
        if close_key {
            Some(state.advancements.parent)
        } else if state.keybinds.just(Action::Advancements, &keys, &buttons) {
            Some(Screen::None)
        } else {
            None
        }
    } else if state.screen.is_voice_chat() {
        (close_key || voice_key).then_some(Screen::None)
    } else if state.screen.is_replay_controls() {
        (close_key || replay_key).then_some(Screen::None)
    } else if close_key
        && matches!(
            state.screen,
            Screen::BookView | Screen::Container(crate::session::ContainerKind::Lectern)
        )
        && {
            let lectern = state.screen != Screen::BookView;
            state.book.escape_overlay(lectern, &shared.0)
        }
    {
        None
    } else if state.screen.is_open() {
        if lua_escape {
            None
        } else if (toggle_key || close_key)
            && crate::gui::recipe_book_ghost::key_before_close(
                &state,
                &shared.0,
                close_key,
                gui_input.size.x,
            )
        {
            None
        } else if toggle_key || close_key {
            Some(Screen::None)
        } else {
            None
        }
    } else if state.keybinds.down(Action::DebugModifier, &keys, &buttons)
        && !(close_key || pause_key)
    {
        if state.keybinds.just(Action::SwitchGameMode, &keys, &buttons) {
            open_gamemode_switcher(&mut state, &shared)
        } else {
            None
        }
    } else if toggle_key {
        let (creative, server_inventory) = {
            let mut s = shared.0.lock().unwrap();
            let server_inventory = s.session.server_controlled_inventory
                && crate::client::tracking::local_vehicle_id().is_some();
            s.session.open_inventory_requested |= server_inventory;
            (s.session.gamemode == Gamemode::Creative, server_inventory)
        };
        if server_inventory {
            None
        } else if creative {
            state.creative.open();
            Some(Screen::Creative)
        } else {
            Some(Screen::Inventory)
        }
    } else if state.keybinds.just(Action::Advancements, &keys, &buttons) {
        state.advancements.parent = Screen::None;
        Some(Screen::Advancements)
    } else if voice_key {
        voice_chat_screen()
    } else if replay_key {
        replay_controls_screen()
    } else if state.keybinds.just(Action::Chat, &keys, &buttons) {
        state.chat.open("");
        Some(Screen::Chat)
    } else if state.keybinds.just(Action::Command, &keys, &buttons) {
        state.chat.open("/");
        Some(Screen::Chat)
    } else if let Some((_, prefix)) = keys
        .get_just_pressed()
        .next()
        .and_then(|_| crate::modules::commands::open_key())
        .filter(|(key, _)| keys.just_pressed(*key))
    {
        state.chat.open(&prefix);
        Some(Screen::Chat)
    } else if close_key || pause_key {
        Some(Screen::Pause)
    } else {
        None
    };

    let Some(next) = next else { return };
    if next == Screen::None && state.screen.is_modal() {
        let mut s = shared.0.lock().unwrap();
        let close = if state.screen.is_container() {
            InvAction::CloseWindow(s.session.container_id)
        } else {
            InvAction::Close
        };
        s.session.inv_actions.push(close);
    }
    enter_screen(next, &mut state, &shared, &mut windows, &buttons);
}

fn voice_chat_screen() -> Option<crate::gui::Screen> {
    #[cfg(voice_chat)]
    {
        Some(crate::gui::Screen::VoiceChat)
    }
    #[cfg(not(voice_chat))]
    {
        None
    }
}

fn replay_controls_screen() -> Option<crate::gui::Screen> {
    #[cfg(feature = "replay")]
    {
        Some(crate::gui::Screen::ReplayControls)
    }
    #[cfg(not(feature = "replay"))]
    {
        None
    }
}

fn is_in_world_game_rules(screen: crate::gui::Screen) -> bool {
    #[cfg(singleplayer)]
    return screen == crate::gui::Screen::InWorldGameRules;
    #[cfg(not(singleplayer))]
    {
        let _ = screen;
        false
    }
}

fn debug_combo(
    action: Action,
    keys: &ButtonInput<KeyCode>,
    buttons: &ButtonInput<MouseButton>,
    state: &crate::gui::GuiState,
) -> bool {
    !state.screen.is_open()
        && state.keybinds.down(Action::DebugModifier, keys, buttons)
        && state.keybinds.just(action, keys, buttons)
}

fn debug_feedback(session: &mut crate::session::SessionState, key: &str) {
    use crate::text::{Span, Style};
    let prefix = Style {
        bold: true,
        ..Style::colored(0xFFFF55)
    };
    let spans = vec![
        Span {
            text: format!("{} ", crate::gui::tooltip::translate("debug.prefix", &[])),
            style: prefix,
        },
        Span::colored(crate::gui::tooltip::translate(key, &[]), 0xFF_FFFF),
    ];
    session
        .chat_incoming
        .push(crate::session::ChatEntry::client(
            crate::session::ChatTag::System,
            spans,
        ));
}

fn open_gamemode_switcher(
    state: &mut crate::gui::GuiState,
    shared: &Shared,
) -> Option<crate::gui::Screen> {
    let mut s = shared.0.lock().unwrap();
    if !s.in_world {
        return None;
    }
    if s.session.op_level < GAME_MASTER_LEVEL {
        debug_feedback(&mut s.session, "debug.gamemodes.error");
        return None;
    }
    state
        .gamemode_switcher
        .open(s.session.gamemode, s.session.previous_gamemode);
    Some(crate::gui::Screen::GameModeSwitcher)
}

fn switch_gamemode(to: Gamemode, shared: &Shared) {
    let mut s = shared.0.lock().unwrap();
    if s.in_world && to != s.session.gamemode && s.session.op_level >= GAME_MASTER_LEVEL {
        s.session.gamemode_request = Some(to);
    }
}

pub(super) fn debug_spectate(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
) {
    if !debug_combo(Action::DebugSpectate, &keys, &buttons, &state) {
        return;
    }
    let mut s = shared.0.lock().unwrap();
    if !s.in_world || s.session.op_level < GAME_MASTER_LEVEL {
        debug_feedback(&mut s.session, "debug.creative_spectator.error");
        return;
    }
    s.session.gamemode_request = Some(if s.session.gamemode != Gamemode::Spectator {
        Gamemode::Spectator
    } else {
        s.session.previous_gamemode.unwrap_or(Gamemode::Creative)
    });
}

pub(super) fn toggle_advanced_tooltips(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut state: ResMut<crate::gui::GuiState>,
    shared: Res<Shared>,
) {
    if debug_combo(Action::AdvancedTooltips, &keys, &buttons, &state) {
        state.advanced_tooltips = !state.advanced_tooltips;
        shared.0.lock().unwrap().session.advanced_tooltips = state.advanced_tooltips;
    }
}

pub(super) fn toggle_chunk_borders(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut state: ResMut<crate::gui::GuiState>,
) {
    if debug_combo(Action::ChunkBorders, &keys, &buttons, &state) {
        state.chunk_borders = !state.chunk_borders;
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn toggle_web_console(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    state: Res<crate::gui::GuiState>,
) {
    if !state.keybinds.down(Action::DebugModifier, &keys, &buttons)
        || !state.keybinds.just(Action::WebConsole, &keys, &buttons)
    {
        return;
    }
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else {
        return;
    };
    let (Some(status), Some(console)) = (
        doc.get_element_by_id("status"),
        doc.get_element_by_id("console"),
    ) else {
        return;
    };
    let open = status.class_name().contains("quiet");
    status.set_class_name(if open { "overlay" } else { "overlay quiet" });
    if open {
        console.set_scroll_top(i32::MAX);
    }
}

#[cfg(resource_packs)]
pub(super) fn reload_resource_packs(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
) {
    if !debug_combo(Action::ReloadResourcePacks, &keys, &buttons, &state) {
        return;
    }
    crate::renderer::reload::request();
    debug_feedback(
        &mut shared.0.lock().unwrap().session,
        "debug.reload_resourcepacks.message",
    );
}

pub(super) fn reload_all_chunks(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
) {
    if debug_combo(Action::ReloadChunks, &keys, &buttons, &state) {
        shared.0.lock().unwrap().reload_chunks_requested = true;
    }
}

pub(super) fn handle_keybinds(
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut key_events: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut state: ResMut<crate::gui::GuiState>,
    shared: Res<Shared>,
) {
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Input);
    let drop_clicks = state
        .keybinds
        .clicks(Action::Drop, key_events.read(), &buttons);
    let drop_clicks = if crate::gui::keyboard_elsewhere() {
        0
    } else {
        drop_clicks
    };

    let held = state.keybinds.down(Action::PlayerList, &keys, &buttons) && !state.screen.is_open();
    if state.tab_list_held != held {
        state.tab_list_held = held;
    }

    #[cfg(feature = "replay")]
    if crate::replay::active()
        && (!state.screen.is_open() || state.screen.is_replay_controls())
        && !crate::gui::keyboard_elsewhere()
    {
        use crate::replay::play;
        if keys.just_pressed(KeyCode::KeyP) {
            play::play_pause();
        }
        if keys.just_pressed(KeyCode::Home) {
            play::seek(0);
        }
        if keys.just_pressed(KeyCode::End) {
            play::seek_end();
        }
        if keys.just_pressed(KeyCode::ArrowLeft) {
            play::seek_by(-5_000);
        }
        if keys.just_pressed(KeyCode::ArrowRight) {
            play::seek_by(5_000);
        }
        if keys.just_pressed(KeyCode::Comma) {
            play::step_speed(false);
        }
        if keys.just_pressed(KeyCode::Period) {
            play::step_speed(true);
        }
        let c = keys.just_pressed(KeyCode::KeyC);
        let freecam = state.keybinds.just(Action::Freecam, &keys, &buttons);
        let follow = if state.screen.is_open() {
            c || freecam
        } else {
            c && !freecam
        };
        if follow {
            play::toggle_follow();
        }
    }

    if state.screen.is_open() {
        return;
    }

    if state.keybinds.just(Action::ToggleGui, &keys, &buttons) {
        state.hide_gui = !state.hide_gui;
    }

    if state.keybinds.just(Action::SwapOffhand, &keys, &buttons) {
        shared.0.lock().unwrap().session.swap_hands = true;
    }

    if drop_clicks > 0 {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let drop = if ctrl {
            DropRequest::HeldStack
        } else {
            DropRequest::HeldItem
        };
        let mut s = shared.0.lock().unwrap();
        s.session
            .pending_drops
            .extend(std::iter::repeat_n(drop, drop_clicks as usize));
    }
}

#[cfg(test)]
mod tests {
    use super::{HOTBAR_SLOTS, accumulate_scroll, next_scroll_selection};

    #[test]
    fn scroll_direction_matches_vanilla() {
        assert_eq!(next_scroll_selection(1.0, 4, HOTBAR_SLOTS), 3);
        assert_eq!(next_scroll_selection(-1.0, 4, HOTBAR_SLOTS), 5);
        assert_eq!(next_scroll_selection(0.0, 4, HOTBAR_SLOTS), 4);
    }

    #[test]
    fn scroll_wraps_at_both_ends() {
        assert_eq!(next_scroll_selection(1.0, 0, HOTBAR_SLOTS), 8);
        assert_eq!(next_scroll_selection(-1.0, 8, HOTBAR_SLOTS), 0);
    }

    #[test]
    fn multi_notch_scroll_moves_one_slot() {
        assert_eq!(next_scroll_selection(3.0, 4, HOTBAR_SLOTS), 3);
        assert_eq!(next_scroll_selection(-7.0, 4, HOTBAR_SLOTS), 5);
        assert_eq!(next_scroll_selection(9.0, 0, HOTBAR_SLOTS), 8);
    }

    #[test]
    fn scroll_accumulator_banks_fractions() {
        let mut acc = (0.0, 0.0);
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.4), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.4), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.4), (0, 1));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.9), (0, 1));
    }

    #[test]
    fn scroll_accumulator_resets_on_reversal() {
        let mut acc = (0.0, 0.0);
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.9), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, -0.9), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, -0.2), (0, -1));
    }

    #[test]
    fn scroll_accumulator_keeps_a_negative_fraction_over_idle_frames() {
        let mut acc = (0.0, 0.0);
        assert_eq!(accumulate_scroll(&mut acc, 0.0, -0.6), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 0.0), (0, 0));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, -0.6), (0, -1));
    }

    #[test]
    fn scroll_accumulator_passes_whole_notches() {
        let mut acc = (0.0, 0.0);
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 1.0), (0, 1));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, -1.0), (0, -1));
        assert_eq!(accumulate_scroll(&mut acc, 0.0, 2.0), (0, 2));
        assert_eq!(acc.1, 0.0);
    }

    #[test]
    fn repeated_notches_walk_the_hotbar() {
        let mut slot = 1;
        for _ in 0..3 {
            slot = next_scroll_selection(1.0, slot, HOTBAR_SLOTS);
        }
        assert_eq!(slot, 7);
        for _ in 0..3 {
            slot = next_scroll_selection(-1.0, slot, HOTBAR_SLOTS);
        }
        assert_eq!(slot, 1);
    }
}
