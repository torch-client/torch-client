use super::kit::Tone;
use super::mods::{CARD_PAD, ERROR, MODS_W, OK, card};
use super::{BIND_H, ClickGuiState, FIELD_H, Focus, INDENT, TEXT_H, TIP_LINE, Ui, Window, theme};
use crate::gui::ScreenCtx;
use crate::gui::painter::Painter;
use crate::gui::widgets::TextBox;
use crate::lang::{tr, trf};
use crate::modules::profiles;
use crate::modules::registry::Mode;
use crate::modules::store;

enum Act {
    New,
    Import,
    Export,
    LoadTier(Mode),
    LoadSaved(String),
    DuplicateTier(Mode),
    Rename(String),
    Delete(String),
}

struct Entry {
    name: String,
    sub: String,
    active: bool,
    buttons: Vec<(&'static str, Tone, Act)>,
}

const ROW_H: f32 = 2.0 * CARD_PAD + 2.0 * TIP_LINE;
const ROW_GAP: f32 = 4.0;

impl ClickGuiState {
    pub(super) fn profile_window(&mut self, p: &mut Painter, ui: &Ui) {
        if self.profile_rename.is_some() {
            self.rename_window(p, ui);
            return;
        }

        #[cfg(target_arch = "wasm32")]
        if let Some((_, bytes)) = crate::platform::upload::take_profile() {
            match String::from_utf8(bytes)
                .ok()
                .and_then(|text| profiles::import(&text))
            {
                Some(name) => self.profile_note(true, trf!("clickgui.profiles.imported", name)),
                None => {
                    self.profile_note(false, tr!("clickgui.profiles.import_failed").to_string())
                }
            }
        }

        let look = self.look;
        let active = self.focus == Focus::On(Window::Config) && self.drag.is_none();
        let Some((x, top, cw, view_h, scroll)) = self.config_shell(
            p,
            ui,
            tr!("clickgui.profiles.title"),
            self.profile_h,
            active,
            MODS_W,
        ) else {
            return;
        };
        let guard = p.push_clip(x, top, cw, view_h);
        self.band = (top, top + view_h);
        let ix = x + INDENT;
        let iw = cw - 2.0 * INDENT;
        let bh = BIND_H - 1.0;
        let mut cy = top + 4.0 - scroll;
        let mut act = None;

        let cell = ((iw - 8.0) / 3.0).floor();
        let top_row = [
            (tr!("clickgui.profiles.new"), Tone::Primary, Act::New),
            (tr!("clickgui.profiles.import"), Tone::Plain, Act::Import),
            (tr!("clickgui.profiles.export"), Tone::Plain, Act::Export),
        ];
        for (k, (label, tone, chosen)) in top_row.into_iter().enumerate() {
            let bx = ix + k as f32 * (cell + 4.0);
            if self.button(p, ui, bx, cy, cell, bh, label, tone, active) {
                act = Some(chosen);
            }
        }
        cy += bh + 4.0;

        let tier = store().profile();
        let saved_active = profiles::active();
        let shown = saved_active
            .clone()
            .unwrap_or_else(|| tier.label().to_string());
        let line = trf!("clickgui.profiles.active_line", shown, profiles::count_on());
        cy = self.paragraph(p, ix, cy, iw, &line, look.text_dim());
        if !self.profile_msg.is_empty() {
            let msg = self.profile_msg.clone();
            let ink = if self.profile_ok { OK } else { ERROR };
            cy = self.paragraph(p, ix, cy, iw, &msg, ink);
        }
        cy += 3.0;

        let mut entries = Vec::new();
        for mode in [Mode::Blatant, Mode::Normal, Mode::Legit] {
            let on_now = saved_active.is_none() && tier == mode;
            let sub = if on_now {
                trf!("clickgui.profiles.tier_on", profiles::count_on())
            } else {
                trf!("clickgui.profiles.tier_pool", profiles::allowed(mode))
            };
            let mut buttons = Vec::new();
            if !on_now {
                buttons.push((
                    tr!("clickgui.profiles.load"),
                    Tone::Primary,
                    Act::LoadTier(mode),
                ));
            }
            buttons.push((
                tr!("clickgui.profiles.duplicate"),
                Tone::Plain,
                Act::DuplicateTier(mode),
            ));
            entries.push(Entry {
                name: mode.label().to_string(),
                sub,
                active: on_now,
                buttons,
            });
        }
        let now = profiles::now_secs();
        for row in profiles::rows() {
            let days = now.saturating_sub(row.saved) / 86_400;
            let sub = match days {
                0 => trf!("clickgui.profiles.saved_today", row.on),
                1 => trf!("clickgui.profiles.saved_yesterday", row.on),
                n => trf!("clickgui.profiles.saved_days", row.on, n),
            };
            let mut buttons = Vec::new();
            if !row.active {
                buttons.push((
                    tr!("clickgui.profiles.load"),
                    Tone::Primary,
                    Act::LoadSaved(row.name.clone()),
                ));
            }
            buttons.push((
                tr!("clickgui.profiles.rename"),
                Tone::Plain,
                Act::Rename(row.name.clone()),
            ));
            buttons.push((
                tr!("clickgui.profiles.delete"),
                Tone::Plain,
                Act::Delete(row.name.clone()),
            ));
            entries.push(Entry {
                name: row.name,
                sub,
                active: row.active,
                buttons,
            });
        }

        for e in entries {
            let strip = if e.active {
                look.accent()
            } else {
                look.nest_hi()
            };
            let (cx, cw, body) = card(p, look, ix, cy, iw, ROW_H, strip);
            let widths: Vec<f32> = e
                .buttons
                .iter()
                .map(|b| (p.atlas.font.width_str(b.0) + 12.0).floor())
                .collect();
            let total = widths.iter().sum::<f32>() + 4.0 * widths.len().saturating_sub(1) as f32;
            let room = (cw - total - 4.0).max(0.0);

            let nw = p.atlas.font.width_str(&e.name);
            self.label(p, &e.name, cx, body, room, look.text_title());
            if e.active {
                let tag = tr!("clickgui.profiles.active_tag");
                let tw = p.atlas.font.width_str(tag);
                let tx = cx + nw + 5.0;
                if tx + tw + 6.0 <= cx + room {
                    p.rounded_rect(tx, body - 1.0, tw + 6.0, TEXT_H + 3.0, 2.0, look.accent());
                    p.text_plain(tag, tx + 3.0, body, theme::TEXT_ON, look.shadow);
                }
            }
            self.label(p, &e.sub, cx, body + TIP_LINE, room, look.text_dim());

            let by = (cy + (ROW_H - bh) * 0.5).floor();
            let mut bx = cx + cw - total;
            for ((label, tone, chosen), w) in e.buttons.into_iter().zip(widths) {
                if self.button(p, ui, bx, by, w, bh, label, tone, active) {
                    act = Some(chosen);
                }
                bx += w + 4.0;
            }
            cy += ROW_H + ROW_GAP;
        }
        cy += 2.0;

        self.profile_h = cy + scroll - top;
        p.pop_clip(guard);
        self.run_profile_act(act);
    }

    fn rename_window(&mut self, p: &mut Painter, ui: &Ui) {
        let Some((name, mut field)) = self.profile_rename.take() else {
            return;
        };
        let look = self.look;
        self.band = (0.0, ui.vh);
        p.fill(0.0, 0.0, ui.vw, ui.vh, 0xA000_0000);

        let w = 170.0_f32.min(ui.vw - 16.0).max(0.0);
        let h = 52.0;
        let x = ((ui.vw - w) * 0.5).floor();
        let y = ((ui.vh - h) * 0.5).floor();
        p.rounded_rect(x, y, w, h, look.radius, look.panel());
        p.text_centered(
            tr!("clickgui.profiles.rename"),
            ui.vw * 0.5,
            y + 4.0,
            look.text_title(),
            look.shadow,
        );

        let ctx = ScreenCtx {
            input: ui.input,
            vw: ui.vw,
            vh: ui.vh,
        };
        field.update(p, &ctx, x + 7.0, y + 16.0, w - 14.0, FIELD_H);

        let gap = 4.0;
        let button_w = (w - 14.0 - gap) * 0.5;
        let by = y + 35.0;
        let done = self.button(
            p,
            ui,
            x + 7.0,
            by,
            button_w,
            BIND_H,
            tr!("lua_list.done"),
            Tone::Primary,
            true,
        );
        let cancel = self.button(
            p,
            ui,
            x + 7.0 + button_w + gap,
            by,
            button_w,
            BIND_H,
            tr!("lua_list.cancel"),
            Tone::Plain,
            true,
        );

        if done || (field.focused && ui.input.enter) {
            match profiles::rename(&name, &field.text) {
                Some(new) => self.profile_note(true, trf!("clickgui.profiles.renamed", new)),
                None => {
                    self.profile_note(false, tr!("clickgui.profiles.rename_failed").to_string())
                }
            }
        } else if cancel || ui.input.escape {
            self.profile_msg.clear();
        } else {
            self.profile_rename = Some((name, field));
        }
    }

    fn profile_note(&mut self, ok: bool, text: String) {
        self.profile_msg = text;
        self.profile_ok = ok;
    }

    fn run_profile_act(&mut self, act: Option<Act>) {
        let Some(act) = act else {
            return;
        };
        match act {
            Act::New => {
                let name = profiles::save_current();
                self.profile_note(true, trf!("clickgui.profiles.saved_as", name));
            }
            Act::Import => {
                #[cfg(target_arch = "wasm32")]
                crate::platform::upload::choose_profile();
                #[cfg(not(target_arch = "wasm32"))]
                match profiles::import(&crate::platform::clipboard::get()) {
                    Some(name) => self.profile_note(true, trf!("clickgui.profiles.imported", name)),
                    None => {
                        self.profile_note(false, tr!("clickgui.profiles.import_failed").to_string())
                    }
                }
            }
            Act::Export => {
                let (name, text) = profiles::export_current();
                #[cfg(target_arch = "wasm32")]
                match crate::platform::download::save(
                    "config.json",
                    text.as_bytes(),
                    "application/json",
                ) {
                    Ok(()) => self.profile_note(true, trf!("clickgui.profiles.downloaded", name)),
                    Err(e) => {
                        crate::log_warn!("profiles", "could not download config.json: {e}");
                        self.profile_note(false, e);
                    }
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    crate::platform::clipboard::set(&text);
                    self.profile_note(true, trf!("clickgui.profiles.exported", name));
                }
            }
            Act::LoadTier(mode) => {
                profiles::load_tier(mode);
                self.profile_note(true, trf!("clickgui.profiles.loaded", mode.label()));
            }
            Act::LoadSaved(name) => {
                if profiles::load(&name) {
                    self.profile_note(true, trf!("clickgui.profiles.loaded", name));
                }
            }
            Act::DuplicateTier(mode) => {
                let name = profiles::save_tier_copy(mode);
                self.profile_note(true, trf!("clickgui.profiles.saved_as", name));
            }
            Act::Rename(name) => {
                let mut field = TextBox::bordered(24, "");
                field.set_text(&name);
                field.focus();
                self.profile_rename = Some((name, field));
            }
            Act::Delete(name) => {
                profiles::delete(&name);
                self.profile_msg.clear();
            }
        }
    }
}
