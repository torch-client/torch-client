use crate::client::update_checker;
use crate::gui::confirmlink::draw_box;
use crate::gui::options::COLUMN_W;
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::lang::Key;

const TITLE: Key = Key::of("title.update_check.title");
const MESSAGE: Key = Key::of("title.update_check.message");

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    let buttons = [label!("gui.yes").to_owned(), label!("gui.no").to_owned()];
    match draw_box(p, ctx, TITLE.get(), MESSAGE.get(), None, &buttons, COLUMN_W) {
        Some(0) => {
            update_checker::answer(true);
            state.nav = Some(Screen::Title);
        }
        Some(_) => {
            update_checker::answer(false);
            state.nav = Some(Screen::Title);
        }
        None if ctx.input.escape => state.nav = Some(Screen::Title),
        None => {}
    }
}
