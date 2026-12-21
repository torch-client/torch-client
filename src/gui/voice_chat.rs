use crate::audio::SoundCategory;
use crate::gui::options::{
    COLUMN_STEP, COLUMN_W, GRID_LEFT_OFFSET, LAYOUT, ROW_H, ROW_INSET, draw_done, draw_title,
    toggle, volume_slider,
};
use crate::gui::painter::Painter;
use crate::gui::{GuiOptions, ScreenCtx};
use crate::voice_chat::{Status, set_enabled, status};

const STATUS_RGB: u32 = 0xA0A0A0;

pub(in crate::gui) fn draw(p: &mut Painter, options: &mut GuiOptions, ctx: &ScreenCtx) -> bool {
    let title = crate::lang::tr!("voice_chat.title");
    draw_title(p, ctx, title);

    let left = (ctx.vw / 2.0 - GRID_LEFT_OFFSET).floor();
    let y = LAYOUT.content_rect(ctx.vw, ctx.vh).1 + ROW_INSET;
    if toggle(p, ctx, left, y, title, &mut options.voice_chat) {
        crate::gui::save_options(options);
        set_enabled(options.voice_chat);
    }
    volume_slider(
        p,
        options,
        ctx,
        SoundCategory::Voice,
        left + COLUMN_STEP,
        y,
        COLUMN_W,
    );

    let line = match status() {
        Status::Absent => crate::lang::tr!("voice_chat.status.absent"),
        Status::Off => crate::lang::tr!("voice_chat.status.off"),
        Status::Connecting => crate::lang::tr!("voice_chat.status.connecting"),
        Status::Connected => crate::lang::tr!("voice_chat.status.connected"),
    };
    p.text_centered(line, ctx.vw / 2.0, y + ROW_H + ROW_INSET, STATUS_RGB, true);
    draw_done(p, ctx)
}
