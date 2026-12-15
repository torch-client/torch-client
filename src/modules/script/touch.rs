#![cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]

use std::sync::{Mutex, PoisonError};

use super::super::Value;
use super::super::registry::ModuleIx;
use super::super::store::store;

pub const TOUCH_SIZE: f32 = 24.0;

#[derive(Clone, Copy)]
pub struct TouchButton {
    pub slot: usize,
    pub text: &'static str,
    pub(super) module: ModuleIx,
    pub(super) key_slot: usize,
    pub(super) show_slot: usize,
}

static BUTTONS: Mutex<Vec<TouchButton>> = Mutex::new(Vec::new());

pub(super) fn set(buttons: Vec<TouchButton>) {
    *BUTTONS.lock().unwrap_or_else(PoisonError::into_inner) = buttons;
}

pub fn touch_buttons() -> Vec<TouchButton> {
    let s = store();
    BUTTONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|b| s.enabled(b.module) && matches!(s.value(b.show_slot), Some(Value::Bool(true))))
        .copied()
        .collect()
}

pub fn is_touch_slot(slot: usize) -> bool {
    BUTTONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .any(|b| b.slot == slot)
}

pub fn touch_press(b: &TouchButton) {
    if let Some(Value::Key(key)) = store().value(b.key_slot)
        && !matches!(key, crate::gui::keybinds::Bound::Unbound)
    {
        super::key_down(key.serialized_name(), key.display_name());
    }
}
