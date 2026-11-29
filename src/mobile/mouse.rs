use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    cfg!(target_os = "android") && ACTIVE.load(Ordering::Relaxed)
}

static SHOWN: AtomicBool = AtomicBool::new(false);

pub fn hides_controls(options: &crate::gui::GuiOptions) -> bool {
    active() && options.mouse_hides_controls && !SHOWN.load(Ordering::Relaxed)
}

#[cfg(target_os = "android")]
pub(super) use android::register;

#[cfg(target_os = "android")]
mod android {
    use bevy::ecs::message::MessageReader;
    use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseWheel};
    use bevy::input::touch::Touches;
    use bevy::input::{ButtonState, InputSystems};
    use bevy::prelude::*;
    use bevy::window::CursorMoved;

    use super::{ACTIVE, Ordering, SHOWN};
    use crate::gui::GuiState;

    pub(in crate::mobile) fn register(app: &mut App) {
        app.add_systems(PreUpdate, detect.after(InputSystems));
    }

    fn detect(
        mut moved: MessageReader<CursorMoved>,
        mut buttons: MessageReader<MouseButtonInput>,
        mut wheel: MessageReader<MouseWheel>,
        mut motion: MessageReader<MouseMotion>,
        touches: Res<Touches>,
        gui: Res<GuiState>,
    ) {
        let clicked = buttons
            .read()
            .filter(|b| b.state == ButtonState::Pressed)
            .count()
            > 0;
        let mouse = clicked | !moved.is_empty() | !wheel.is_empty() | !motion.is_empty();
        moved.clear();
        wheel.clear();
        motion.clear();
        if touches.any_just_pressed() {
            SHOWN.store(true, Ordering::Relaxed);
        } else if clicked {
            SHOWN.store(false, Ordering::Relaxed);
        }
        let was = ACTIVE.load(Ordering::Relaxed);
        let on = gui.options.detect_mouse && (was || mouse);
        if on == was {
            return;
        }
        SHOWN.store(false, Ordering::Relaxed);
        ACTIVE.store(on, Ordering::Relaxed);
        crate::log_info!("input", "mouse mode {}", if on { "on" } else { "off" });
        if !gui.screen.is_open() {
            if on {
                crate::platform::pointer::lock();
            } else {
                crate::platform::pointer::unlock();
            }
        }
    }
}
