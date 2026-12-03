use super::render::GuiInput;

pub type Rect = (f32, f32, f32, f32);

#[derive(Clone, Copy)]
pub struct Hit {
    pub over: bool,
    pub held: bool,
}

pub fn hit(press: &mut bool, input: &GuiInput, rects: &[Rect]) -> Hit {
    let over = input.mouse.is_some_and(|m| {
        rects
            .iter()
            .any(|&(x, y, w, h)| m.x >= x && m.x < x + w && m.y >= y && m.y < y + h)
    });
    if over && (input.left_click || input.right_click) {
        *press = true;
    }
    let held = *press;
    if input.left_release || input.right_release {
        *press = false;
    }
    Hit { over, held }
}

pub fn strip(masked: &mut GuiInput, hit: Hit, block: bool, keep_release: bool) {
    if hit.held {
        masked.left_release = false;
        masked.right_release = false;
    }
    if block {
        masked.left_click = false;
        masked.right_click = false;
        masked.middle_click = false;
        masked.double_click = false;
        if !keep_release {
            masked.left_release = false;
            masked.right_release = false;
        }
        masked.scroll = 0.0;
        masked.scroll_x = 0.0;
    }
}
