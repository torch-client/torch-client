use super::kit::Tone;
use super::{
    BIND_H, ClickGuiState, ERROR, FIELD_H, Focus, INDENT, PENDING, TAB_PROFILES, TEXT_H, TIP_LINE,
    Ui, Window, field_frame, text_y,
};
use crate::gui::painter::Painter;
use crate::gui::widgets::TextBox;
use crate::lang::{tr, trf};
use crate::modules::profiles;

const PROFILES_W: f32 = 240.0;
const ROW_H: f32 = BIND_H + 4.0;
const GAP: f32 = 4.0;

#[derive(Default)]
pub(super) struct Profiles {
    names: Vec<String>,
    loaded: usize,
    read_only: bool,
    open: Option<usize>,
    deleting: bool,
    naming: Option<Naming>,
    undo: Option<String>,
    error: Option<String>,
    h: f32,
}

struct Naming {
    of: Option<String>,
    text: TextBox,
    commit: bool,
}

enum Act {
    Load(usize),
    Open(usize),
    Row(RowAct, usize),
    Delete(usize),
    New,
    Name,
    Cancel,
    Undo,
}

#[derive(Clone, Copy)]
enum RowAct {
    Overwrite,
    Rename,
    AskDelete,
}

impl Profiles {
    pub(super) fn refresh(&mut self) {
        let names = profiles::list();
        if names != self.names {
            self.open = None;
        }
        self.names = names;
        let active = profiles::active();
        self.loaded = active
            .and_then(|a| self.names.iter().position(|n| *n == a))
            .map_or(0, |i| i + 1);
        self.read_only = profiles::read_only();
        self.undo = profiles::undo_label();
        self.deleting = false;
    }

    fn name(&self, i: usize) -> Option<&str> {
        i.checked_sub(1).map(|i| self.names[i].as_str())
    }

    pub(super) fn typing(&self) -> bool {
        self.naming.is_some()
    }

    pub(super) fn keyboard(&mut self, ui: &Ui) {
        if let Some(n) = &mut self.naming {
            n.text.focused = true;
            n.text.handle_input(ui.input);
            n.commit |= ui.input.enter;
        }
    }

    pub(super) fn cancel(&mut self) -> bool {
        self.error = None;
        self.naming.take().is_some() | std::mem::take(&mut self.deleting)
    }

    fn start_naming(&mut self, of: Option<String>) {
        let mut text = TextBox::new(profiles::NAME_MAX, tr!("clickgui.profiles.name_hint")).plain();
        text.set_text(of.as_deref().unwrap_or_default());
        self.naming = Some(Naming {
            of,
            text,
            commit: false,
        });
    }

    fn act(&mut self, act: Act) {
        self.error = None;
        let done = match act {
            Act::Open(i) => {
                self.open = (self.open != Some(i)).then_some(i);
                self.deleting = false;
                return;
            }
            Act::New => return self.start_naming(None),
            Act::Row(RowAct::Rename, i) => {
                return self.start_naming(self.name(i).map(str::to_owned));
            }
            Act::Row(RowAct::AskDelete, _) => {
                self.deleting = true;
                return;
            }
            Act::Cancel => {
                self.cancel();
                return;
            }
            Act::Load(i) => profiles::load(self.name(i)),
            Act::Row(RowAct::Overwrite, i) => profiles::overwrite(self.name(i)),
            Act::Delete(i) => self.name(i).map_or(Ok(()), profiles::delete),
            Act::Undo => profiles::undo(),
            Act::Name => {
                let Some(n) = &mut self.naming else { return };
                n.commit = false;
                let done = match &n.of {
                    None => profiles::save_as(&n.text.text),
                    Some(old) => profiles::rename(old, &n.text.text),
                };
                if done.is_ok() {
                    self.naming = None;
                }
                done
            }
        };
        self.error = done.err();
        self.refresh();
    }
}

impl ClickGuiState {
    pub(super) fn profiles_window(&mut self, p: &mut Painter, ui: &Ui) {
        let active = self.focus == Focus::On(Window::Config) && self.drag.is_none();
        let content_h = self.profiles.h;
        let Some((x, top, w, view_h, scroll)) =
            self.config_shell(p, ui, TAB_PROFILES.get(), content_h, active, PROFILES_W)
        else {
            return;
        };
        let guard = p.push_clip(x, top, w, view_h);
        self.band = (top, top + view_h);
        let mut st = std::mem::take(&mut self.profiles);
        let (ix, iw) = (x + INDENT, w - 2.0 * INDENT);
        let (bottom, act) = self.profiles_rows(p, ui, &mut st, ix, top + GAP - scroll, iw, active);
        st.h = bottom + scroll - top;
        p.pop_clip(guard);
        if let Some(act) = act {
            st.act(act);
        }
        self.profiles = st;
    }

    #[allow(clippy::too_many_arguments, reason = "one window, flat arguments")]
    fn profiles_rows(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        st: &mut Profiles,
        ix: f32,
        mut cy: f32,
        iw: f32,
        active: bool,
    ) -> (f32, Option<Act>) {
        let look = self.look;
        let mut act = None;
        if st.read_only {
            cy = self.paragraph(p, ix, cy, iw, tr!("clickgui.profiles.read_only"), PENDING);
            cy = self.paragraph(
                p,
                ix,
                cy,
                iw,
                tr!("clickgui.profiles.take_over"),
                look.text_dim(),
            ) + GAP;
        }

        let load = tr!("clickgui.profiles.load");
        let loaded_text = tr!("clickgui.profiles.loaded");
        let font = &p.atlas.font;
        let lw = (font.width_str(load).max(font.width_str(loaded_text)) + 12.0).floor();
        for i in 0..=st.names.len() {
            let loaded = i == st.loaded;
            let shown = |a: RowAct| match a {
                RowAct::Overwrite => !loaded,
                RowAct::Rename => i > 0 && !(loaded && st.read_only),
                RowAct::AskDelete => i > 0 && !loaded,
            };
            let has_actions = [RowAct::Overwrite, RowAct::Rename].into_iter().any(shown);
            let open = has_actions && st.open == Some(i);

            let pressable = iw - lw - GAP;
            let lit = open || (has_actions && self.lit(ui, ix, cy, pressable, ROW_H, active));
            p.rounded_rect(
                ix,
                cy,
                iw,
                ROW_H,
                3.0,
                if lit { look.nest_hi() } else { look.nest() },
            );
            if loaded {
                p.rounded_rect(ix, cy, 2.0, ROW_H, 1.0, look.accent());
            }
            let ink = if loaded {
                look.text_title()
            } else {
                look.text()
            };
            self.label(
                p,
                profiles::title(st.name(i)),
                ix + 7.0,
                text_y(cy, ROW_H),
                pressable - 9.0,
                ink,
            );
            let bx = ix + iw - lw - 2.0;
            if loaded && !st.read_only {
                let tx = bx + ((lw - p.atlas.font.width_str(loaded_text)) * 0.5).floor();
                p.text_plain(
                    loaded_text,
                    tx,
                    text_y(cy, ROW_H),
                    look.text_dim(),
                    look.shadow,
                );
            } else if self.button(p, ui, bx, cy + 2.0, lw, BIND_H, load, Tone::Primary, active) {
                act = Some(Act::Load(i));
            }
            if has_actions && self.press(ui, ix, cy, pressable, ROW_H, active) {
                act = Some(Act::Open(i));
            }
            cy += ROW_H + 2.0;

            if open && st.deleting {
                let question = trf!(
                    "clickgui.profiles.delete_question",
                    profiles::title(st.name(i))
                );
                cy = self.paragraph(p, ix + 7.0, cy + 1.0, iw - 7.0, &question, PENDING) + 1.0;
                match self.answer(
                    p,
                    ui,
                    tr!("clickgui.profiles.delete"),
                    ix + 7.0,
                    cy,
                    iw - 7.0,
                    active,
                ) {
                    Some(true) => act = Some(Act::Delete(i)),
                    Some(false) => act = Some(Act::Cancel),
                    None => {}
                }
                cy += BIND_H + GAP;
            } else if open {
                let mut bx = ix + 7.0;
                for a in [RowAct::Overwrite, RowAct::Rename, RowAct::AskDelete]
                    .into_iter()
                    .filter(|a| shown(*a))
                {
                    let text = match a {
                        RowAct::Overwrite => tr!("clickgui.profiles.overwrite"),
                        RowAct::Rename => tr!("clickgui.profiles.rename"),
                        RowAct::AskDelete => tr!("clickgui.profiles.delete"),
                    };
                    let bw = (p.atlas.font.width_str(text) + 12.0).floor();
                    if self.button(p, ui, bx, cy, bw, BIND_H, text, Tone::Plain, active) {
                        act = Some(Act::Row(a, i));
                    }
                    bx += bw + GAP;
                }
                cy += BIND_H + GAP;
            }
        }
        cy += GAP;

        if let Some(n) = &mut st.naming {
            let title = match &n.of {
                None => tr!("clickgui.profiles.save_title").to_owned(),
                Some(old) => trf!("clickgui.profiles.rename_title", old),
            };
            self.label(p, &title, ix, cy, iw, look.text_dim());
            cy += TEXT_H + 2.0;
            let clip = field_frame(p, look, ix, cy, iw, FIELD_H, true);
            self.sync_pointer(ui, active);
            n.text.color = look.text_title();
            n.text.handle_mouse(
                &self.mouse_input,
                &p.atlas.font,
                ix + 4.0,
                cy,
                iw - 8.0,
                FIELD_H,
            );
            n.text
                .draw(p, ix + 4.0, text_y(cy, FIELD_H), iw - 8.0, FIELD_H);
            p.pop_clip(clip);
            cy += FIELD_H + GAP;
            match self.answer(p, ui, tr!("clickgui.profiles.save"), ix, cy, iw, active) {
                Some(true) => act = Some(Act::Name),
                Some(false) => act = Some(Act::Cancel),
                None if n.commit => act = Some(Act::Name),
                None => {}
            }
        } else {
            if self.button(
                p,
                ui,
                ix,
                cy,
                iw,
                BIND_H,
                tr!("clickgui.profiles.save_new"),
                Tone::Primary,
                active,
            ) {
                act = Some(Act::New);
            }
        }
        cy += BIND_H + GAP;

        let (text, tone) = match &st.undo {
            Some(text) => (text.as_str(), Tone::Plain),
            None => (tr!("clickgui.profiles.undo_none"), Tone::Idle),
        };
        if self.button(p, ui, ix, cy, iw, BIND_H, text, tone, active) && st.undo.is_some() {
            act = Some(Act::Undo);
        }
        cy += BIND_H + GAP;

        cy = match &st.error {
            Some(e) => self.paragraph(p, ix, cy, iw, e, ERROR),
            None => self.paragraph(
                p,
                ix,
                cy,
                iw,
                tr!("clickgui.profiles.note"),
                look.text_dim(),
            ),
        };
        (cy + TIP_LINE * 0.5, act)
    }

    #[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
    fn answer(
        &mut self,
        p: &mut Painter,
        ui: &Ui,
        yes: &str,
        x: f32,
        y: f32,
        w: f32,
        active: bool,
    ) -> Option<bool> {
        let half = ((w - GAP) * 0.5).floor();
        let confirmed = self.button(p, ui, x, y, half, BIND_H, yes, Tone::Primary, active);
        let cancel = tr!("clickgui.cancel");
        let cancelled = self.button(
            p,
            ui,
            x + half + GAP,
            y,
            w - half - GAP,
            BIND_H,
            cancel,
            Tone::Plain,
            active,
        );
        (confirmed || cancelled).then_some(confirmed)
    }
}
