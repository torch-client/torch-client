use std::collections::HashSet;
use std::hash::Hash;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::input::ButtonInput;
use bevy::input::gamepad::{Gamepad, GamepadButton};
use bevy::input::touch::Touches;
use bevy::math::Vec2;
use bevy::prelude::*;

use crate::gui::GuiState;
use crate::gui::keybinds::{Action, HOTBAR, PadInput};
use crate::gui::painter::Painter;
use crate::gui::render::GuiInput;
use crate::renderer::input::{CameraAngles, CameraView, apply_look};
use crate::renderer::systems::Shared;
use crate::session::Gamemode;

#[cfg(any(target_os = "android", test))]
mod android;
pub(crate) mod settings;

use settings::{PadAction, Profile, STORE};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Axes {
    left: Vec2,
    right: Vec2,
}

impl Axes {
    fn with_sticks_of(self, profile: &Profile) -> Axes {
        if !profile.swap_sticks {
            return self;
        }
        Axes {
            left: self.right,
            right: self.left,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Walk {
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
}

static IN_USE: AtomicBool = AtomicBool::new(false);

pub(crate) fn in_use() -> bool {
    IN_USE.load(Ordering::Relaxed)
}

const CLICK: [GamepadButton; 2] = [GamepadButton::South, GamepadButton::North];
const RIGHT_CLICK: [GamepadButton; 1] = [GamepadButton::West];
const SHIFT: [GamepadButton; 1] = [GamepadButton::North];
const CLOSE: [GamepadButton; 2] = [GamepadButton::East, GamepadButton::Start];
const DPAD: [GamepadButton; 4] = [
    GamepadButton::DPadUp,
    GamepadButton::DPadDown,
    GamepadButton::DPadLeft,
    GamepadButton::DPadRight,
];

const DIAGONAL: f32 = 0.383;
const LOOK_DEGREES_PER_SEC: Vec2 = Vec2::new(220.0, 140.0);
const CURSOR_HEIGHTS_PER_SEC: f32 = 0.9;
const CURSOR_STEP: f32 = 18.0;
const STEP_REPEAT_DELAY: f32 = 0.35;
const STEP_REPEAT: f32 = 0.09;
const SCROLL_NOTCHES_PER_SEC: f32 = 14.0;

fn read_pads<'a>(
    gamepads: impl IntoIterator<Item = &'a Gamepad>,
    profile: &Profile,
) -> (Vec<GamepadButton>, Axes) {
    let screen = |stick: Vec2| Vec2::new(stick.x, -stick.y);
    let stronger = |held: Vec2, stick: Vec2| {
        if stick.length() > held.length() {
            stick
        } else {
            held
        }
    };
    let mut pressed = Vec::new();
    let mut axes = Axes::default();
    for gamepad in gamepads {
        for button in GamepadButton::all() {
            if !pressed.contains(&button) && button_down(gamepad, button, profile) {
                pressed.push(button);
            }
        }
        axes.left = stronger(axes.left, screen(gamepad.left_stick()));
        axes.right = stronger(axes.right, screen(gamepad.right_stick()));
    }
    (pressed, axes.with_sticks_of(profile))
}

fn button_down(gamepad: &Gamepad, button: GamepadButton, profile: &Profile) -> bool {
    let tapped = gamepad.just_pressed(button);
    match button {
        GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2 => {
            let pulled = gamepad.get(button).unwrap_or(0.0) > profile.trigger_point();
            pulled || (tapped && !gamepad.pressed(button))
        }
        _ => gamepad.pressed(button) || tapped,
    }
}

fn stick_walk(stick: Vec2, deadzone: f32) -> Walk {
    let len = stick.length();
    if len < deadzone {
        return Walk::default();
    }
    let dir = stick / len;
    Walk {
        forward: dir.y < -DIAGONAL,
        back: dir.y > DIAGONAL,
        left: dir.x < -DIAGONAL,
        right: dir.x > DIAGONAL,
    }
}

fn curve(stick: Vec2, profile: &Profile) -> Vec2 {
    let deadzone = profile.look_deadzone();
    let len = stick.length();
    if len <= deadzone {
        return Vec2::ZERO;
    }
    let t = ((len - deadzone) / (1.0 - deadzone)).min(1.0);
    stick / len * t.powf(profile.look_exponent())
}

#[derive(Clone, Copy)]
struct Modes {
    flying: bool,
    toggle_sprint: bool,
    hold_sneak: bool,
}

#[derive(Resource, Default)]
pub(crate) struct Pad {
    buttons: ButtonInput<GamepadButton>,
    blocked: HashSet<GamepadButton>,
    walk: Walk,
    axes: Axes,
    in_world: bool,
    sneak: bool,
    sprint: bool,
    respawns: u32,
    cursor: Option<Vec2>,
    next_step: f32,
    scroll: f32,
}

impl Pad {
    fn down(&self, buttons: impl IntoIterator<Item = GamepadButton>) -> bool {
        self.buttons.any_pressed(buttons)
    }

    fn just(&self, buttons: impl IntoIterator<Item = GamepadButton>) -> bool {
        self.buttons.any_just_pressed(buttons)
    }

    fn released(&self, buttons: impl IntoIterator<Item = GamepadButton>) -> bool {
        self.buttons.any_just_released(buttons)
    }

    fn advance(
        &mut self,
        pressed: impl IntoIterator<Item = GamepadButton>,
        walk: Walk,
        in_world: bool,
    ) {
        let pressed: HashSet<GamepadButton> = pressed.into_iter().collect();
        if in_world != self.in_world {
            self.in_world = in_world;
            self.blocked = pressed.clone();
            self.buttons.reset_all();
        }
        self.blocked.retain(|button| pressed.contains(button));
        let held: Vec<GamepadButton> = pressed.difference(&self.blocked).copied().collect();
        hold(&mut self.buttons, &held);
        self.walk = walk;
    }

    fn stand_up(&mut self, connected: bool, respawns: u32) {
        if !connected || respawns != self.respawns {
            self.respawns = respawns;
            self.sneak = false;
        }
    }

    fn capture(&mut self) -> Option<GamepadButton> {
        let captured = settings::bindable().find(|button| self.buttons.just_pressed(*button))?;
        let fresh: Vec<GamepadButton> = self.buttons.get_just_pressed().copied().collect();
        for button in fresh {
            self.blocked.insert(button);
            self.buttons.reset(button);
        }
        Some(captured)
    }

    fn wants(&mut self, modes: Modes, map: &Profile) -> (Vec<Action>, bool) {
        if !self.in_world {
            self.sprint = false;
            return (Vec::new(), self.just(CLOSE));
        }

        let sneak_button = [map.button(PadAction::Sneak)];
        let sprint_button = [map.button(PadAction::Sprint)];
        let hold_sneak = modes.flying || modes.hold_sneak;
        if hold_sneak {
            self.sneak = false;
        } else if self.just(sneak_button) {
            self.sneak = !self.sneak;
        }
        let sneak = if hold_sneak {
            self.down(sneak_button)
        } else {
            self.sneak
        };

        let sprint = if modes.toggle_sprint {
            self.down(sprint_button)
        } else {
            if self.just(sprint_button) {
                self.sprint = true;
            }
            if !self.walk.forward {
                self.sprint = false;
            }
            self.sprint
        };

        let down = |action: PadAction| self.down([map.button(action)]);
        let held = [
            (self.walk.forward, Action::Forward),
            (self.walk.back, Action::Back),
            (self.walk.left, Action::Left),
            (self.walk.right, Action::Right),
            (down(PadAction::Jump), Action::Jump),
            (sneak, Action::Sneak),
            (sprint, Action::Sprint),
            (down(PadAction::Attack), Action::Attack),
            (down(PadAction::Use), Action::Use),
            (down(PadAction::PickBlock), Action::PickItem),
            (down(PadAction::Inventory), Action::Inventory),
            (down(PadAction::SwapOffhand), Action::SwapOffhand),
            (down(PadAction::Drop), Action::Drop),
            (down(PadAction::Perspective), Action::TogglePerspective),
            (down(PadAction::Chat), Action::Chat),
            (down(PadAction::PlayerList), Action::PlayerList),
        ];
        let actions = held
            .into_iter()
            .filter_map(|(on, action)| on.then_some(action))
            .collect();
        (actions, self.just([map.button(PadAction::Pause)]))
    }

    fn point(&mut self, axes: &Axes, size: Vec2, dt: f32, now: f32, profile: &Profile) -> Vec2 {
        let mut at = self.cursor.unwrap_or(size / 2.0);
        at += curve(axes.left, profile) * size.y * CURSOR_HEIGHTS_PER_SEC * dt;

        let axis = |minus: GamepadButton, plus: GamepadButton| {
            self.down([plus]) as i32 - self.down([minus]) as i32
        };
        let step = Vec2::new(
            axis(GamepadButton::DPadLeft, GamepadButton::DPadRight) as f32,
            axis(GamepadButton::DPadUp, GamepadButton::DPadDown) as f32,
        );
        let first = self.just(DPAD);
        if step != Vec2::ZERO && (first || now >= self.next_step) {
            at += step * CURSOR_STEP;
            let wait = if first {
                STEP_REPEAT_DELAY
            } else {
                STEP_REPEAT
            };
            self.next_step = now + wait;
        }

        let at = at.clamp(Vec2::ZERO, (size - 1.0).max(Vec2::ZERO));
        self.cursor = Some(at);
        at
    }

    fn scroll(&mut self, axes: &Axes, dt: f32, profile: &Profile) -> f32 {
        self.scroll -= curve(axes.right, profile).y * SCROLL_NOTCHES_PER_SEC * dt;
        let notches = self.scroll.trunc();
        self.scroll -= notches;
        notches
    }
}

fn hotbar_step(current: u8, step: i32) -> u8 {
    (current as i32 + step).rem_euclid(HOTBAR.len() as i32) as u8
}

fn hold<T: Copy + Eq + Hash + Send + Sync + 'static>(input: &mut ButtonInput<T>, held: &[T]) {
    input.clear();
    let let_go: Vec<T> = input
        .get_pressed()
        .filter(|button| !held.contains(button))
        .copied()
        .collect();
    for button in let_go {
        input.release(button);
    }
    for button in held {
        input.press(*button);
    }
}

fn feed(input: &mut PadInput, actions: &[Action], back: bool) {
    hold(&mut input.held, actions);
    input.back = back;
}

pub(crate) fn register(app: &mut App) {
    #[cfg(target_os = "android")]
    android::install(app);
    app.init_resource::<Pad>()
        .add_systems(PreUpdate, pad_keys.after(bevy::input::InputSystems))
        .add_systems(
            Update,
            pad_play
                .before(crate::renderer::FrameViewSystems)
                .after(crate::gui::render::collect_input)
                .before(crate::gui::render::draw_gui),
        );
}

fn pad_keys(
    gamepads: Query<&Gamepad>,
    touches: Option<Res<Touches>>,
    mut lifecycle: bevy::ecs::message::MessageReader<bevy::window::AppLifecycle>,
    mut state: ResMut<GuiState>,
    shared: Res<Shared>,
    mut pad: ResMut<Pad>,
) {
    if lifecycle
        .read()
        .any(|e| *e == bevy::window::AppLifecycle::Suspended)
    {
        STORE.lock().unwrap().flush();
    }
    let on_settings = state.screen == crate::gui::Screen::GamepadSettings;
    let (profile, capturing) = {
        let mut store = STORE.lock().unwrap();
        if !on_settings {
            store.capturing = None;
            store.flush();
        }
        (*store.profile(), store.capturing.is_some())
    };
    let (pressed, axes) = read_pads(gamepads.iter(), &profile);
    let walk = stick_walk(axes.left, profile.move_deadzone());
    if !pressed.is_empty()
        || walk != Walk::default()
        || axes.right.length() > profile.look_deadzone()
    {
        IN_USE.store(true, Ordering::Relaxed);
    } else if gamepads.is_empty() || touches.is_some_and(|t| t.any_just_pressed()) {
        IN_USE.store(false, Ordering::Relaxed);
    }

    let pad = &mut *pad;
    pad.axes = axes;
    pad.advance(pressed, walk, !state.screen.is_open());
    if capturing && let Some(button) = pad.capture() {
        let mut store = STORE.lock().unwrap();
        if let Some(action) = store.capturing.take() {
            store.profile_mut().bind(action, button);
            store.save();
        }
    }
    let (flying, respawns) = {
        let s = shared.0.lock().unwrap();
        (s.session.flying, s.respawns)
    };
    pad.stand_up(!gamepads.is_empty(), respawns);
    let modes = Modes {
        flying: pad.in_world && flying,
        toggle_sprint: state.options.toggle_sprint,
        hold_sneak: state.options.touch_sneak == crate::gui::TouchSneak::Hold,
    };
    let (actions, back) = pad.wants(modes, &profile);
    feed(&mut state.keybinds.pad, &actions, back);
}

fn pad_play(
    time: Res<Time>,
    state: Res<GuiState>,
    shared: Res<Shared>,
    camera: Res<CameraView>,
    mut pad: ResMut<Pad>,
    mut angles: ResMut<CameraAngles>,
    mut input: ResMut<GuiInput>,
) {
    let in_world = !state.screen.is_open();
    if in_world != pad.in_world || !in_use() {
        return;
    }
    let profile = *STORE.lock().unwrap().profile();
    let axes = pad.axes;
    let dt = time.delta_secs();

    if !in_world {
        let at = pad.point(&axes, input.size, dt, time.elapsed_secs(), &profile);
        crate::gui::gamepad_menu::point_with_pad(
            &mut input,
            at,
            [pad.just(CLICK), pad.down(CLICK), pad.released(CLICK)],
            [
                pad.just(RIGHT_CLICK),
                pad.down(RIGHT_CLICK),
                pad.released(RIGHT_CLICK),
            ],
            pad.down(SHIFT) || pad.released(SHIFT),
            pad.scroll(&axes, dt, &profile),
        );
        return;
    }
    pad.cursor = None;
    pad.scroll = 0.0;

    let mut turn = curve(axes.right, &profile)
        * LOOK_DEGREES_PER_SEC
        * dt
        * crate::renderer::input::look_multiplier()
        * crate::modules::zoom::look_ratio();
    if state.options.invert_mouse_x {
        turn.x = -turn.x;
    }
    if state.options.invert_mouse_y {
        turn.y = -turn.y;
    }
    if turn != Vec2::ZERO {
        apply_look(turn.x, turn.y, &mut angles, &shared, camera.free(), dt);
    }

    let step = pad.just([profile.button(PadAction::HotbarNext)]) as i32
        - pad.just([profile.button(PadAction::HotbarPrevious)]) as i32;
    if step == 0 {
        return;
    }
    let mut s = shared.0.lock().unwrap();
    if s.session.gamemode != Gamemode::Spectator {
        let current = s.session.hotbar_target.unwrap_or(s.session.hotbar_selected);
        s.session.hotbar_target = Some(hotbar_step(current, step));
    }
}

pub(crate) fn draw_cursor(p: &mut Painter, at: Vec2) {
    const EDGE: u32 = 0xFF00_0000;
    const INK: u32 = 0xFFFF_FFFF;
    let (x, y) = (at.x.round(), at.y.round());
    p.fill(x - 5.0, y - 1.0, 11.0, 3.0, EDGE);
    p.fill(x - 1.0, y - 5.0, 3.0, 11.0, EDGE);
    p.fill(x - 4.0, y, 9.0, 1.0, INK);
    p.fill(x, y - 4.0, 1.0, 9.0, INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use GamepadButton::{
        DPadDown, DPadRight, East, LeftThumb, LeftTrigger, LeftTrigger2, North, RightThumb,
        RightTrigger2, South, Start,
    };
    use bevy::input::gamepad::GamepadAxis;

    fn pad_in_world() -> Pad {
        let mut pad = Pad::default();
        pad.advance([], STILL, true);
        pad
    }

    const DEFAULT: &Profile = &Profile::DEFAULT;
    const MOVE: f32 = 0.3;
    const STILL: Walk = Walk {
        forward: false,
        back: false,
        left: false,
        right: false,
    };
    const FORWARD: Walk = Walk {
        forward: true,
        ..STILL
    };
    const ON_FOOT: Modes = Modes {
        flying: false,
        toggle_sprint: false,
        hold_sneak: false,
    };
    const FLYING: Modes = Modes {
        flying: true,
        ..ON_FOOT
    };

    #[test]
    fn two_gamepads_fold_into_one_set_of_buttons_and_sticks() {
        let mut first = Gamepad::default();
        first.digital_mut().press(South);
        first.analog_mut().set(GamepadAxis::LeftStickY, 1.0);
        first.analog_mut().set(GamepadAxis::RightStickX, 0.2);
        let mut second = Gamepad::default();
        second.digital_mut().press(East);
        second.digital_mut().release(East);
        second.analog_mut().set(GamepadAxis::LeftStickX, 0.3);
        second.analog_mut().set(GamepadAxis::RightStickX, -0.8);

        let (pressed, axes) = read_pads([&first, &second], DEFAULT);
        assert_eq!(pressed.len(), 2);
        assert!(pressed.contains(&South) && pressed.contains(&East));
        assert_eq!(axes.left, Vec2::new(0.0, -1.0));
        assert_eq!(axes.right, Vec2::new(-0.8, 0.0));

        let swapped = Profile {
            swap_sticks: true,
            ..Profile::DEFAULT
        };
        let (_, axes) = read_pads([&first, &second], &swapped);
        assert_eq!(axes.right, Vec2::new(0.0, -1.0));
    }

    #[test]
    fn the_sneak_button_holds_when_the_sneak_option_says_hold() {
        let hold = Modes {
            hold_sneak: true,
            ..ON_FOOT
        };
        let mut pad = pad_in_world();
        pad.advance([RightThumb], STILL, true);
        assert_eq!(pad.wants(hold, DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        assert!(pad.wants(hold, DEFAULT).0.is_empty());
    }

    #[test]
    fn a_resting_stick_moves_nothing() {
        assert_eq!(stick_walk(Vec2::new(0.1, -0.2), MOVE), STILL);
        assert_eq!(curve(Vec2::new(0.05, 0.05), DEFAULT), Vec2::ZERO);
    }

    #[test]
    fn the_stick_walks_in_eight_directions() {
        assert_eq!(stick_walk(Vec2::new(0.0, -1.0), MOVE), FORWARD);
        assert_eq!(
            stick_walk(Vec2::new(0.0, 1.0), MOVE),
            Walk {
                back: true,
                ..STILL
            }
        );
        assert_eq!(
            stick_walk(Vec2::new(-1.0, 0.0), MOVE),
            Walk {
                left: true,
                ..STILL
            }
        );
        assert_eq!(
            stick_walk(Vec2::new(0.7, -0.7), MOVE),
            Walk {
                right: true,
                ..FORWARD
            }
        );
        assert_eq!(stick_walk(Vec2::new(0.2, -0.9), MOVE), FORWARD);
    }

    #[test]
    fn the_look_curve_is_slow_near_the_centre_and_full_at_the_edge() {
        let half = curve(Vec2::new(0.56, 0.0), DEFAULT);
        assert!((half.x - 0.25).abs() < 1e-4);
        assert_eq!(curve(Vec2::new(0.0, -1.0), DEFAULT), Vec2::new(0.0, -1.0));
        let corner = curve(Vec2::new(1.0, 1.0), DEFAULT).length();
        assert!((corner - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_look_curve_follows_the_profile() {
        let linear = Profile {
            look_curve_tenths: 10,
            look_deadzone_pct: 20,
            ..Profile::DEFAULT
        };
        assert_eq!(curve(Vec2::new(0.15, 0.0), &linear), Vec2::ZERO);
        let half = curve(Vec2::new(0.6, 0.0), &linear);
        assert!((half.x - 0.5).abs() < 1e-4);

        let cubic = Profile {
            look_curve_tenths: 30,
            ..linear
        };
        let half = curve(Vec2::new(0.6, 0.0), &cubic);
        assert!((half.x - 0.125).abs() < 1e-4);
    }

    #[test]
    fn a_trigger_reads_by_its_analog_value_or_a_tap() {
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(RightTrigger2, 0.9);
        gamepad.digital_mut().press(LeftTrigger2);
        gamepad.digital_mut().release(LeftTrigger2);
        let (pressed, _) = read_pads([&gamepad], DEFAULT);
        assert_eq!(
            HashSet::from_iter(pressed),
            HashSet::from([LeftTrigger2, RightTrigger2])
        );
    }

    #[test]
    fn the_deadzones_follow_the_profile() {
        let mut gamepad = Gamepad::default();
        gamepad.analog_mut().set(GamepadAxis::LeftStickY, 0.4);
        gamepad.analog_mut().set(LeftTrigger2, 0.3);
        let read = |profile: &Profile| {
            let (pressed, axes) = read_pads([&gamepad], profile);
            (pressed, stick_walk(axes.left, profile.move_deadzone()))
        };
        assert_eq!(read(DEFAULT), (vec![], FORWARD));
        let profile = Profile {
            move_deadzone_pct: 60,
            trigger_point_pct: 20,
            ..Profile::DEFAULT
        };
        assert_eq!(read(&profile), (vec![LeftTrigger2], STILL));
    }

    #[test]
    fn swapped_sticks_trade_places() {
        let axes = Axes {
            left: Vec2::new(0.0, -1.0),
            right: Vec2::new(1.0, 0.0),
        };
        assert_eq!(axes.with_sticks_of(DEFAULT), axes);
        let profile = Profile {
            swap_sticks: true,
            ..Profile::DEFAULT
        };
        let held = axes.with_sticks_of(&profile);
        assert_eq!((held.left, held.right), (axes.right, axes.left));
    }

    #[test]
    fn a_rebound_action_follows_its_button() {
        let mut profile = Profile::DEFAULT;
        profile.bind(PadAction::Jump, East);
        profile.bind(PadAction::Sneak, LeftTrigger);
        let mut pad = pad_in_world();
        pad.advance([East], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, &profile).0, [Action::Jump]);
        pad.advance([South, RightThumb], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, &profile).0, [Action::Drop]);
        pad.advance([LeftTrigger], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, &profile).0, [Action::Sneak]);
    }

    #[test]
    fn a_captured_button_does_nothing_until_it_is_let_go() {
        let mut pad = Pad::default();
        pad.advance([], STILL, false);
        assert_eq!(pad.capture(), None);
        pad.advance([], FORWARD, false);
        assert_eq!(pad.capture(), None);

        pad.advance([East], STILL, false);
        assert_eq!(pad.capture(), Some(East));
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![], false));
        pad.advance([East], STILL, false);
        assert!(!pad.down([East]) && pad.capture().is_none());
        pad.advance([], STILL, false);
        assert!(!pad.released([East]));
        pad.advance([East], STILL, false);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![], true));
    }

    #[test]
    fn a_button_held_across_a_screen_change_waits_for_its_release() {
        let mut pad = Pad::default();
        pad.advance([East], STILL, false);
        pad.advance([East], STILL, true);
        assert!(!pad.down([East]) && !pad.just([East]) && !pad.released([East]));
        pad.advance([], STILL, true);
        assert!(!pad.released([East]));
        pad.advance([East], STILL, true);
        assert!(pad.just([East]));
    }

    #[test]
    fn the_stick_carries_across_a_screen_change() {
        let mut pad = Pad::default();
        pad.advance([South], FORWARD, false);
        pad.advance([South], FORWARD, true);
        assert_eq!(pad.wants(ON_FOOT, &Profile::DEFAULT).0, [Action::Forward]);
    }

    #[test]
    fn the_right_stick_click_toggles_sneak_on_foot_and_holds_it_in_flight() {
        let mut pad = pad_in_world();
        pad.advance([RightThumb], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, &Profile::DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, &Profile::DEFAULT).0, [Action::Sneak]);
        pad.advance([RightThumb], STILL, true);
        assert!(pad.wants(ON_FOOT, &Profile::DEFAULT).0.is_empty());

        pad.advance([], STILL, true);
        pad.advance([RightThumb], STILL, true);
        assert_eq!(pad.wants(FLYING, &Profile::DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        assert!(pad.wants(FLYING, &Profile::DEFAULT).0.is_empty());
    }

    #[test]
    fn a_toggled_sneak_ends_with_a_disconnect_or_a_respawn() {
        let mut pad = pad_in_world();
        pad.advance([RightThumb], STILL, true);
        pad.stand_up(true, 0);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        pad.stand_up(false, 0);
        assert!(pad.wants(ON_FOOT, DEFAULT).0.is_empty());

        pad.advance([RightThumb], STILL, true);
        pad.stand_up(true, 0);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        pad.stand_up(true, 1);
        assert!(pad.wants(ON_FOOT, DEFAULT).0.is_empty());

        pad.advance([RightThumb], STILL, true);
        pad.stand_up(true, 1);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT).0, [Action::Sneak]);
        pad.advance([], STILL, true);
        pad.stand_up(true, 1);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT).0, [Action::Sneak]);
    }

    #[test]
    fn the_left_stick_click_sprints_until_the_stick_lets_go() {
        let mut pad = pad_in_world();
        pad.advance([LeftThumb], FORWARD, true);
        assert_eq!(
            pad.wants(ON_FOOT, &Profile::DEFAULT).0,
            [Action::Forward, Action::Sprint]
        );
        pad.advance([], FORWARD, true);
        assert_eq!(
            pad.wants(ON_FOOT, &Profile::DEFAULT).0,
            [Action::Forward, Action::Sprint]
        );
        pad.advance([], STILL, true);
        assert!(pad.wants(ON_FOOT, &Profile::DEFAULT).0.is_empty());
        pad.advance([], FORWARD, true);
        assert_eq!(pad.wants(ON_FOOT, &Profile::DEFAULT).0, [Action::Forward]);
    }

    #[test]
    fn in_a_screen_only_back_reaches_the_keybinds() {
        let mut pad = Pad::default();
        pad.advance([], STILL, false);
        pad.advance([South, North], FORWARD, false);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![], false));
        pad.advance([East], STILL, false);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![], true));
        pad.advance([East], STILL, false);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![], false));
    }

    #[test]
    fn the_pause_button_is_back_and_the_triggers_are_actions() {
        let mut pad = pad_in_world();
        pad.advance([Start, RightTrigger2], STILL, true);
        assert_eq!(pad.wants(ON_FOOT, DEFAULT), (vec![Action::Attack], true));
        pad.advance([Start, LeftTrigger2, DPadDown, East], STILL, true);
        assert_eq!(
            pad.wants(ON_FOOT, DEFAULT),
            (vec![Action::Use, Action::PickItem, Action::Drop], false)
        );
    }

    #[test]
    fn the_keybinds_see_an_action_pressed_held_and_released() {
        let mut input = PadInput::default();
        feed(&mut input, &[Action::Attack, Action::Jump], true);
        assert!(input.held.just_pressed(Action::Attack) && input.back);
        feed(&mut input, &[Action::Attack], false);
        assert!(input.held.pressed(Action::Attack) && !input.held.just_pressed(Action::Attack));
        assert!(input.held.just_released(Action::Jump) && !input.back);
        feed(&mut input, &[], false);
        assert!(input.held.just_released(Action::Attack));
        assert!(!input.held.just_released(Action::Jump));
    }

    #[test]
    fn the_cursor_starts_centred_steps_by_a_slot_and_stays_on_screen() {
        let size = Vec2::new(400.0, 200.0);
        let rest = Axes::default();
        let mut pad = Pad::default();
        pad.advance([], STILL, false);
        assert_eq!(pad.point(&rest, size, 0.016, 0.0, DEFAULT), size / 2.0);

        pad.advance([DPadRight], STILL, false);
        let stepped = pad.point(&rest, size, 0.016, 1.0, DEFAULT);
        assert_eq!(stepped, size / 2.0 + Vec2::new(CURSOR_STEP, 0.0));
        pad.advance([DPadRight], STILL, false);
        assert_eq!(pad.point(&rest, size, 0.016, 1.1, DEFAULT), stepped);
        assert_eq!(
            pad.point(&rest, size, 0.016, 1.0 + STEP_REPEAT_DELAY, DEFAULT),
            stepped + Vec2::new(CURSOR_STEP, 0.0)
        );

        let push = Axes {
            left: Vec2::new(1.0, 1.0),
            ..rest
        };
        for _ in 0..600 {
            pad.point(&push, size, 0.016, 5.0, DEFAULT);
        }
        assert_eq!(pad.cursor, Some(size - 1.0));
    }

    #[test]
    fn the_right_stick_scrolls_in_whole_notches() {
        let mut pad = Pad::default();
        let up = Axes {
            right: Vec2::new(0.0, -1.0),
            ..Axes::default()
        };
        let total: f32 = (0..60).map(|_| pad.scroll(&up, 1.0 / 60.0, DEFAULT)).sum();
        assert!((total - SCROLL_NOTCHES_PER_SEC).abs() <= 1.0);
        assert!(total > 0.0);
    }

    #[test]
    fn the_bumpers_cycle_the_hotbar_around_its_ends() {
        assert_eq!(hotbar_step(8, 1), 0);
        assert_eq!(hotbar_step(0, -1), 8);
        assert_eq!(hotbar_step(3, 1), 4);
    }
}
