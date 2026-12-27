use bevy::prelude::{ButtonInput, KeyCode, Vec2};

use super::registry::{Id, inventory_move as setting};
use super::store;
use crate::gui::keybinds::{Action, Bound};
use crate::gui::{GuiState, Screen};
use crate::session::{
    ContainerKind, MOVE_BACK, MOVE_DESCEND, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT,
    MOVE_SNEAK, MOVE_SPRINT,
};

const MAX_STEP: f32 = 100.0;

fn active(gui: &GuiState) -> bool {
    store().enabled(Id::InventoryMove)
        && gui.screen.is_modal()
        && gui.screen != Screen::Container(ContainerKind::Lectern)
        && !gui.slot_screen_typing()
}

pub fn allowed(gui: &GuiState) -> u8 {
    if !gui.screen.is_open() || gui.screen.is_replay_controls() {
        return u8::MAX;
    }
    if !active(gui) {
        return 0;
    }
    let s = store();
    let mut keys = MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT;
    if s.flag(setting::JUMP) {
        keys |= MOVE_JUMP;
    }
    if s.flag(setting::SNEAK) {
        keys |= MOVE_SNEAK | MOVE_DESCEND;
    }
    if s.flag(setting::SPRINT) {
        keys |= MOVE_SPRINT;
    }
    keys
}

pub fn takes_space(gui: &GuiState) -> bool {
    active(gui)
        && store().flag(setting::JUMP)
        && gui.keybinds.bound(Action::Jump) == Bound::Key(KeyCode::Space)
}

pub fn arrows(keys: &ButtonInput<KeyCode>, gui: &GuiState, dt: f32, bank: &mut Vec2) -> Vec2 {
    let axis = |less, more| keys.pressed(more) as i8 as f32 - keys.pressed(less) as i8 as f32;
    let dir = if active(gui) && store().flag(setting::ARROWS) && !crate::gui::keyboard_elsewhere() {
        Vec2::new(
            axis(KeyCode::ArrowLeft, KeyCode::ArrowRight),
            axis(KeyCode::ArrowUp, KeyCode::ArrowDown),
        )
    } else {
        Vec2::ZERO
    };
    if dir == Vec2::ZERO {
        *bank = Vec2::ZERO;
        return Vec2::ZERO;
    }
    *bank += dir * (store().num(setting::ROTATE_SPEED) * dt).min(MAX_STEP);
    let turn = Vec2::new(super::turn::quantise(bank.x), super::turn::quantise(bank.y));
    *bank -= turn;
    turn
}
