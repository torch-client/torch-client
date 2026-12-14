use super::{ClickGuiState, Focus, GAP, HINT_H, Ui, Window, listed, search_field, text_y, theme};
use crate::gui::painter::Painter;
use crate::modules::registry::{Category, ModuleIx, module};
use crate::modules::store;

const RAIL_W: f32 = 142.0;
const PAD: f32 = 10.0;
const GAP_INNER: f32 = 9.0;
const RAIL_ROW_H: f32 = 27.0;
const CARD_H: f32 = 102.0;
const CARD_MIN_W: f32 = 132.0;
const SEARCH_H: f32 = 20.0;
const BACK_H: f32 = 20.0;

#[derive(Default)]
pub(super) struct State {
    category: usize,
}

impl ClickGuiState {
    pub(super) fn desktop_modules(&mut self, p: &mut Painter, ui: &Ui) {
        let look = self.look;
        let active = self.focus == Focus::On(Window::Search) && self.drag.is_none();
        let y = GAP + super::TOP_H + GAP;
        let w = (ui.vw - 2.0 * GAP).min(760.0).max(0.0);
        let h = (ui.vh - y - GAP).max(0.0);
        let x = ((ui.vw - w) * 0.5).floor();
        p.rounded_rect(x, y, w, h, look.radius, look.panel());
        self.record(Focus::On(Window::Search), x, y, w, h);
        self.band = (y, y + h);

        if w < RAIL_W + 2.0 * PAD + CARD_MIN_W || h < 90.0 {
            self.label(
                p,
                crate::lang::tr!("clickgui.desktop.window_too_small"),
                x + PAD,
                y + PAD,
                w - 2.0 * PAD,
                look.text_dim(),
            );
            return;
        }

        let rail_x = x + PAD;
        let rail_y = y + PAD;
        let rail_h = h - 2.0 * PAD;
        let grid_x = rail_x + RAIL_W + PAD;
        let grid_w = x + w - PAD - grid_x;
        p.rounded_rect(rail_x, rail_y, RAIL_W, rail_h, look.radius, look.nest());
        p.rounded_rect(grid_x, rail_y, grid_w, rail_h, look.radius, look.nest());

        self.sync_pointer(ui, active);
        self.category_rail(p, ui, rail_x, rail_y, rail_h, active);
        let searching = !self.field.text.is_empty();
        let cat = Category::ALL[self.desktop.category.min(Category::ALL.len() - 1)];
        let mut ids: Vec<ModuleIx> = if searching {
            self.matches.clone()
        } else {
            cat.modules()
                .filter(|m| listed(m.id))
                .map(|m| m.id)
                .collect()
        };
        ids.retain(|id| listed(*id));

        if let Some(id) = self.expanded.filter(|id| listed(*id)) {
            self.module_settings(p, ui, grid_x, rail_y, grid_w, rail_h, id, active);
        } else {
            self.module_grid(
                p, ui, grid_x, rail_y, grid_w, rail_h, cat, &ids, searching, active,
            );
        }
    }

    fn category_rail(&mut self, p: &mut Painter, ui: &Ui, x: f32, y: f32, h: f32, active: bool) {
        let look = self.look;
        self.label(
            p,
            crate::lang::tr!("clickgui.desktop.categories"),
            x + PAD,
            y + 7.0,
            RAIL_W - 2.0 * PAD,
            look.text_dim(),
        );
        let clip = p.push_clip(x + 2.0, y + 23.0, RAIL_W - 4.0, h - 25.0);
        self.band = (y + 23.0, y + h - SEARCH_H - PAD);
        let mut row_y = y + 26.0;
        for (i, cat) in Category::ALL.iter().enumerate() {
            let bh = RAIL_ROW_H - 3.0;
            let selected = i == self.desktop.category;
            let hovered = self.hit(ui, x + 3.0, row_y, RAIL_W - 6.0, bh);
            p.rounded_rect(
                x + 3.0,
                row_y,
                RAIL_W - 6.0,
                bh,
                4.0,
                if selected {
                    look.accent()
                } else if hovered {
                    look.nest_hi()
                } else {
                    look.header()
                },
            );
            self.label(
                p,
                cat.label(),
                x + 9.0,
                text_y(row_y, bh),
                RAIL_W - 18.0,
                if selected {
                    theme::TEXT_ON
                } else {
                    look.text()
                },
            );
            if active && ui.input.left_click && hovered {
                self.desktop.category = i;
                self.search.scroll = 0.0;
                self.expanded = None;
                self.field.clear();
                self.refresh_matches();
            }
            row_y += RAIL_ROW_H;
        }
        p.pop_clip(clip);

        let sy = y + h - SEARCH_H - PAD;
        self.band = (sy, sy + SEARCH_H);
        self.arm_search(ui, x + PAD, sy, RAIL_W - 2.0 * PAD, SEARCH_H);
        search_field(
            p,
            look,
            Some(&self.mouse_input),
            &mut self.field,
            x + PAD,
            sy,
            RAIL_W - 2.0 * PAD,
            SEARCH_H,
            crate::lang::tr!("clickgui.panel.search_hint"),
        );
        self.band = (y, y + h);
    }

    #[allow(clippy::too_many_arguments, reason = "one module view, flat geometry")]
    fn module_grid(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cat: Category,
        ids: &[ModuleIx],
        searching: bool,
        active: bool,
    ) {
        let look = self.look;
        let header_h = 30.0;
        let title = if searching {
            crate::lang::tr!("clickgui.desktop.search_results")
        } else {
            cat.label()
        };
        self.label(p, title, x + PAD, y + 7.0, w - 2.0 * PAD, look.text_title());
        let grid_y = y + header_h;
        let view_h = (h - header_h).max(0.0);
        let inner_w = (w - 2.0 * PAD).max(0.0);
        let cols = ((inner_w + GAP_INNER) / (CARD_MIN_W + GAP_INNER))
            .floor()
            .max(1.0) as usize;
        let card_w = ((inner_w - cols.saturating_sub(1) as f32 * GAP_INNER) / cols as f32)
            .floor()
            .max(1.0);
        let rows = ids.len().div_ceil(cols);
        let content_h = if ids.is_empty() {
            HINT_H + 2.0 * PAD
        } else {
            PAD + rows as f32 * (CARD_H + GAP_INNER)
        };
        let scroll = self.scroll(Window::Search, ui, active, content_h, view_h);
        let clip = p.push_clip(x, grid_y, w, view_h);
        self.band = (grid_y, grid_y + view_h);

        if ids.is_empty() {
            let message = if searching {
                crate::lang::tr!("clickgui.no_match")
            } else {
                crate::lang::tr!("clickgui.panel.nothing_allowed")
            };
            self.label(
                p,
                message,
                x + PAD,
                grid_y + PAD,
                w - 2.0 * PAD,
                look.text_dim(),
            );
        }

        for (index, &id) in ids.iter().enumerate() {
            let cx = x + PAD + (index % cols) as f32 * (card_w + GAP_INNER);
            let cy = grid_y + PAD + (index / cols) as f32 * (CARD_H + GAP_INNER) - scroll;
            if cy + CARD_H <= grid_y || cy >= grid_y + view_h {
                continue;
            }
            self.module_card(p, ui, cx, cy, card_w, id, active);
        }
        p.pop_clip(clip);
        self.band = (y, y + h);
    }

    fn module_card(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        id: ModuleIx,
        active: bool,
    ) {
        let look = self.look;
        let m = module(id);
        let on = store().armed(id);
        let hovered = self.hit(ui, x, y, w, CARD_H);
        let fill = if on {
            look.accent()
        } else if hovered {
            look.nest_hi()
        } else {
            look.header()
        };
        p.rounded_rect(x, y, w, CARD_H, look.radius + 2.0, fill);
        if hovered && let Some(mouse) = ui.mouse() {
            self.tip = Some((m.about(), mouse.x, mouse.y));
        }

        let title_y = y + 16.0;
        self.label(
            p,
            m.label(),
            x + PAD,
            title_y,
            w - 2.0 * PAD,
            if on {
                theme::TEXT_ON
            } else {
                look.text_title()
            },
        );
        let line_y = y + CARD_H - 29.0;
        p.fill(
            x + PAD,
            line_y - 6.0,
            w - 2.0 * PAD,
            1.0,
            if on { 0x40_FF_FF_FF } else { look.nest_hi() },
        );
        self.label(
            p,
            if on {
                crate::lang::tr!("clickgui.desktop.enabled")
            } else {
                crate::lang::tr!("clickgui.desktop.toggle")
            },
            x + PAD,
            line_y,
            w - 56.0,
            if on { theme::TEXT_ON } else { look.text_dim() },
        );

        let switch_w = 38.0;
        let switch_h = 18.0;
        let sx = x + w - PAD - switch_w;
        let sy = y + CARD_H - switch_h - 8.0;
        p.rounded_rect(
            sx,
            sy,
            switch_w,
            switch_h,
            switch_h * 0.5,
            if on { look.accent_hi() } else { 0xFF22_2326 },
        );
        p.rounded_rect(
            sx + if on { switch_w - switch_h + 1.0 } else { 1.0 },
            sy + 1.0,
            switch_h - 2.0,
            switch_h - 2.0,
            (switch_h - 2.0) * 0.5,
            if on { 0xFFFF_FFFF } else { 0xFF90_9090 },
        );

        if active && ui.input.left_click && hovered {
            store().toggle(id);
        } else if active && ui.input.right_click && hovered {
            self.toggle_settings(id);
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one module view, flat geometry")]
    fn module_settings(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        id: ModuleIx,
        active: bool,
    ) {
        let look = self.look;
        let header_h = 34.0;
        self.band = (y, y + h);
        let back = crate::lang::tr!("clickgui.back");
        p.rounded_rect(x + PAD, y + 6.0, 42.0, BACK_H, 4.0, look.header());
        self.label(p, back, x + PAD + 8.0, y + 12.0, 30.0, look.text());
        if self.press(ui, x + PAD, y + 6.0, 42.0, BACK_H, active) {
            self.expanded = None;
            return;
        }

        let module = module(id);
        self.label(
            p,
            module.label(),
            x + 58.0,
            y + 12.0,
            (w - 70.0).max(1.0),
            look.text_title(),
        );
        let content_y = y + header_h;
        let content_h = self.settings_height(id) + PAD;
        let view_h = (h - header_h).max(0.0);
        let scroll = self.scroll(Window::Search, ui, active, content_h, view_h);
        let clip = p.push_clip(x, content_y, w, view_h);
        self.band = (content_y, content_y + view_h);
        self.settings(p, ui, x, content_y - scroll, w, id, active);
        p.pop_clip(clip);
        self.band = (y, y + h);
    }
}
