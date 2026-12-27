use bevy::prelude::*;

use crate::renderer::systems::Shared;

static PUBLISHES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn publishes() -> u32 {
    PUBLISHES.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Resource, Default)]
pub struct Intent {
    move_flags: u8,
    attack_held: bool,
    use_held: bool,
    attack_clicked: bool,
    use_clicked: bool,
    attack_repeated: bool,
    use_repeated: bool,
    #[cfg(feature = "mobile_ui")]
    tap_held: Option<crate::session::TapHold>,
    #[cfg(feature = "mobile_ui")]
    tap_started: Option<crate::session::TapHold>,
    #[cfg(feature = "mobile_ui")]
    tap_clicked: Option<crate::session::TapRay>,
    pick_clicked: bool,
    pick_include_data: bool,
}

impl Intent {
    pub fn walk(&mut self, flags: u8) {
        self.move_flags |= flags;
    }

    pub fn hold(&mut self, attack: bool, use_item: bool) {
        self.attack_held |= attack;
        self.use_held |= use_item;
    }

    pub fn click(&mut self, attack: bool, use_item: bool) {
        self.attack_clicked |= attack;
        self.use_clicked |= use_item;
    }

    pub fn repeat(&mut self, attack: bool, use_item: bool) {
        self.attack_repeated |= attack;
        self.use_repeated |= use_item;
    }

    #[cfg(feature = "mobile_ui")]
    pub fn tap(
        &mut self,
        held: Option<crate::session::TapHold>,
        started: Option<crate::session::TapHold>,
        clicked: Option<crate::session::TapRay>,
    ) {
        self.tap_held = held;
        self.tap_started = started;
        self.tap_clicked = clicked;
    }

    pub fn pick(&mut self, include_data: bool) {
        self.pick_clicked = true;
        self.pick_include_data |= include_data;
    }
}

pub(crate) fn publish(
    mut intent: ResMut<Intent>,
    shared: Res<Shared>,
    state: Res<crate::gui::GuiState>,
) {
    #[cfg(feature = "mobile_ui")]
    if let Some(hold) = intent.tap_held {
        let (attack, use_item) = crate::play::interaction::held_buttons(hold.nth);
        intent.hold(attack, use_item);
    }
    #[cfg(lua_mods)]
    crate::modules::script::note_input(intent.move_flags, intent.attack_held, intent.use_held);
    crate::modules::keystrokes::update(
        &state.keybinds,
        intent.move_flags,
        [intent.attack_held, intent.use_held],
        [intent.attack_clicked, intent.use_clicked],
    );
    let mut s = shared.0.lock().unwrap();
    s.hand_move_keys = intent.move_flags;
    s.move_keys = intent.move_flags;
    if crate::modules::hooks::shapes_movement() {
        s.move_keys = crate::modules::hooks::move_flags(&s, s.move_keys);
    }
    s.move_flags = crate::modules::hooks::script_flags(s.move_keys);
    s.session.attack_held = intent.attack_held;
    s.session.use_held = intent.use_held;
    s.session.attack_clicked |= intent.attack_clicked || intent.attack_repeated;
    s.session.use_clicked |= intent.use_clicked || intent.use_repeated;
    s.session.use_pressed |= intent.use_clicked;
    #[cfg(feature = "mobile_ui")]
    {
        s.session.tap_held = intent.tap_held;
        s.session.tap_started = intent.tap_started.or(s.session.tap_started);
        s.session.tap_clicked = intent.tap_clicked.or(s.session.tap_clicked);
    }
    if intent.pick_clicked {
        s.session.pick_clicked = true;
        s.session.pick_include_data = intent.pick_include_data;
    }
    PUBLISHES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    drop(s);
    *intent = Intent::default();
}

pub(crate) fn release_on_suspend(
    mut lifecycle: bevy::ecs::message::MessageReader<bevy::window::AppLifecycle>,
    shared: Res<Shared>,
) {
    if lifecycle
        .read()
        .any(|e| *e == bevy::window::AppLifecycle::Suspended)
    {
        let mut s = shared.0.lock().unwrap();
        s.move_flags = 0;
        s.move_keys = 0;
        s.hand_move_keys = 0;
        s.session.attack_held = false;
        s.session.use_held = false;
        #[cfg(feature = "mobile_ui")]
        {
            s.session.tap_held = None;
        }
    }
}
