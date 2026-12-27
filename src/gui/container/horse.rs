use super::{
    GuiState, InvAction, Layout, Painter, ScreenCtx, SlotStack, Snapshot, close_window, open_window,
};

pub fn draw(
    p: &mut Painter,
    state: &mut GuiState,
    ctx: &ScreenCtx,
    snap: &Snapshot,
    columns: u8,
    out: &mut Vec<InvAction>,
) -> Option<SlotStack> {
    let layout = Layout::Horse(columns);
    let (left, top) = open_window(p, ctx, layout, "container/horse");

    if columns > 0 {
        p.sprite_part(
            "container/horse/chest_slots",
            0.0,
            0.0,
            columns as f32 * 18.0,
            54.0,
            left + 79.0,
            top + 17.0,
        );
    }

    p.sprite("container/slot", left + 7.0, top + 17.0, 18.0, 18.0);
    p.sprite("container/slot", left + 7.0, top + 35.0, 18.0, 18.0);

    close_window(p, state, ctx, snap, out, layout, (left, top), (8.0, 6.0))
}
