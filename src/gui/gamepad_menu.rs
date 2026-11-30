use bevy::prelude::Vec2;

use crate::gui::render::GuiInput;

pub(crate) fn point_with_pad(
    input: &mut GuiInput,
    at: Vec2,
    left: [bool; 3],
    right: [bool; 3],
    shift: bool,
    scroll: f32,
) {
    input.mouse = Some(at);
    input.pad_cursor = true;
    [input.left_click, input.left_down, input.left_release] = left;
    [input.right_click, input.right_down, input.right_release] = right;
    input.shift |= shift;
    input.scroll += scroll;
    #[cfg(feature = "mobile_ui")]
    if input.left_click {
        crate::gui::widgets::touch_tap::note_press(input.mouse, input.time);
    }
}
