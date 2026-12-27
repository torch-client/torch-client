#[cfg(any(singleplayer, feature = "replay"))]
use crate::gui::ScreenCtx;
use crate::gui::painter::Painter;
#[cfg(any(singleplayer, feature = "replay"))]
use crate::gui::widgets::{Button, WIDGET_HEIGHT, centered_row_x};

pub fn background(p: &mut Painter, vw: f32, vh: f32) {
    p.sprite("menu_background", 0.0, 0.0, vw, vh);
}

pub fn dirt_background(p: &mut Painter, vw: f32, vh: f32) {
    p.sprite("dirt_background", 0.0, 0.0, vw, vh);
}

pub fn list_background(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, scroll: f32) {
    let offset = scroll.trunc().rem_euclid(32.0);
    let guard = p.push_clip(x, y, w, h);
    p.sprite("menu_list_background", x, y - offset, w, h + offset);
    p.pop_clip(guard);
    p.sprite("header_separator", x, y - 2.0, w, 2.0);
    p.sprite("footer_separator", x, y + h, w, 2.0);
}

pub(in crate::gui) fn selection(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, focused: bool) {
    let border = if focused { 0xFFFF_FFFF } else { 0xFF80_8080 };
    p.fill(x, y, w, h, border);
    p.fill(x + 1.0, y + 1.0, w - 2.0, h - 2.0, 0xFF00_0000);
}

#[cfg(any(singleplayer, feature = "replay"))]
pub(in crate::gui) const GRID_FOOTER_H: f32 = 60.0;

#[cfg(any(singleplayer, feature = "replay"))]
pub(in crate::gui) fn grid_button(
    p: &mut Painter,
    ctx: &ScreenCtx,
    (col, row, span): (u8, u8, u8),
    label: &str,
    active: bool,
) -> bool {
    const COL_W: f32 = 71.0;
    const COL_GAP: f32 = 8.0;
    const ROW_GAP: f32 = 4.0;
    const GRID_W: f32 = 4.0 * COL_W + 3.0 * COL_GAP;
    let top =
        ctx.vh - GRID_FOOTER_H + ((GRID_FOOTER_H - 2.0 * WIDGET_HEIGHT - ROW_GAP) / 2.0).floor();
    let x = centered_row_x(ctx.vw, GRID_W) + col as f32 * (COL_W + COL_GAP);
    let y = top + row as f32 * (WIDGET_HEIGHT + ROW_GAP);
    let w = span as f32 * (COL_W + COL_GAP) - COL_GAP;
    Button {
        active,
        ..Button::new(x, y, w, WIDGET_HEIGHT, label)
    }
    .draw(p, ctx)
}

#[cfg(any(singleplayer, feature = "replay"))]
pub(in crate::gui) fn format_date(millis: u64) -> String {
    let secs = (millis / 1000) as i64;
    let (year, month, day) = crate::util::calendar::civil_from_days(secs.div_euclid(86_400));
    let minutes = secs.rem_euclid(86_400) / 60;
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        minutes / 60,
        minutes % 60
    )
}
