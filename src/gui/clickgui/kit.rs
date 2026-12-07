#[cfg(feature = "module_panel")]
use bevy::prelude::Vec2;

#[cfg(any(feature = "module_panel", lua_mods))]
use super::Pane;
#[cfg(all(feature = "module_panel", lua_mods))]
use super::inside;
use super::{
    KNOB_D, Look, OPTION_H, PILL_H, PILL_W, TAB_RADIUS, TEXT_H, TRACK_H, options_h, text_y, theme,
};
use crate::gui::painter::Painter;
#[cfg(feature = "module_panel")]
use crate::gui::render::GuiInput;

#[cfg(feature = "module_panel")]
pub(super) const TAP_SLOP: f32 = 4.0;
#[cfg(feature = "module_panel")]
const HOLD_SECS: f32 = 0.35;

#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(lua_mods),
    allow(dead_code, reason = "only the click GUI's action button is built here")
)]
pub(crate) enum Tone {
    Primary,
    Plain,
    Idle,
    Action,
    ActionIdle,
}

impl Tone {
    #[cfg(lua_mods)]
    fn live(self) -> bool {
        !matches!(self, Tone::Idle | Tone::ActionIdle)
    }
}

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
pub(crate) fn paint_button(
    p: &mut Painter,
    look: Look,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    tone: Tone,
    lit: bool,
) {
    let (fill, ink) = match tone {
        Tone::Primary => (
            if lit { look.accent_hi() } else { look.accent() },
            theme::TEXT_ON,
        ),
        Tone::Plain => (
            if lit { look.nest_hi() } else { look.header() },
            look.text(),
        ),
        Tone::Idle => (look.header(), look.text_dim()),
        Tone::Action if lit => (look.accent(), theme::TEXT_ON),
        Tone::Action => (look.header(), look.text()),
        Tone::ActionIdle => (look.nest_hi(), look.text_dim()),
    };
    p.rounded_rect(x, y, w, h, 3.0, fill);
    let tw = p.atlas.font.width_str(label);
    p.text_plain(
        label,
        (x + (w - tw) * 0.5).floor(),
        text_y(y, h),
        ink,
        look.shadow,
    );
}

#[cfg(lua_mods)]
#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
pub(crate) fn button(
    p: &mut Painter,
    look: Look,
    pane: &Pane,
    tap: &Tap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    tone: Tone,
) -> bool {
    paint_button(p, look, x, y, w, h, label, tone, tap.lit(pane, x, y, w, h));
    tone.live() && tap.press(pane, x, y, w, h)
}

pub(crate) fn pill(p: &mut Painter, look: Look, x: f32, y: f32, on: bool) {
    let (w, h) = (PILL_W, PILL_H);
    p.rounded_rect(
        x,
        y,
        w,
        h,
        h * 0.5,
        if on { look.accent() } else { look.track() },
    );
    let knob = h - 1.0;
    let kx = if on { x + w - knob - 0.5 } else { x + 0.5 };
    p.rounded_rect(kx, y + 0.5, knob, knob, knob * 0.5, theme::KNOB);
}

pub(crate) fn pill_mixed(p: &mut Painter, look: Look, x: f32, y: f32) {
    let (w, h) = (PILL_W, PILL_H);
    p.rounded_rect(x, y, w, h, h * 0.5, look.accent());
    let knob = h - 1.0;
    let kx = (x + (w - knob) * 0.5).floor();
    p.rounded_rect(kx, y + 0.5, knob, knob, knob * 0.5, theme::KNOB);
}

pub(crate) fn knob(p: &mut Painter, x: f32, ty: f32) {
    let r = KNOB_D * 0.5;
    p.rounded_rect(
        x - r,
        ty + TRACK_H * 0.5 - r,
        KNOB_D,
        KNOB_D,
        r,
        theme::KNOB,
    );
}

pub(crate) fn track_span(p: &mut Painter, look: Look, x: f32, ty: f32, w: f32, from: f32, to: f32) {
    p.rounded_rect(x, ty, w, TRACK_H, TRACK_H * 0.5, look.track());
    p.rounded_rect(
        x + w * from,
        ty,
        w * (to - from),
        TRACK_H,
        TRACK_H * 0.5,
        look.accent(),
    );
}

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
pub(crate) fn dropdown_box(
    p: &mut Painter,
    look: Look,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    caption: &str,
    value: &str,
    open: bool,
    lit: bool,
) {
    p.rounded_rect(
        x,
        y,
        w,
        h,
        TAB_RADIUS,
        if lit { look.nest_hi() } else { look.header() },
    );
    let vw = p.atlas.font.width_str(value);
    let ty = text_y(y, h);
    p.text_plain(value, x + w - 12.0 - vw, ty, look.text(), look.shadow);
    let guard = p.push_clip(x + 4.0, ty - 1.0, (w - 20.0 - vw).max(0.0), TEXT_H + 2.0);
    p.text_plain(caption, x + 4.0, ty, look.text_dim(), look.shadow);
    p.pop_clip(guard);
    theme::chevron(
        p,
        x + w - 9.0,
        (y + h * 0.5).floor() - 2.0,
        6.0,
        !open,
        look.text_dim(),
    );
}

pub(crate) fn option_list(p: &mut Painter, look: Look, x: f32, y: f32, w: f32, n: usize) {
    p.rounded_rect(x, y, w, options_h(n), TAB_RADIUS, look.header());
}

#[allow(clippy::too_many_arguments, reason = "one widget, flat arguments")]
pub(crate) fn option_row(
    p: &mut Painter,
    look: Look,
    x: f32,
    y: f32,
    w: f32,
    label: &str,
    on: bool,
    lit: bool,
) {
    if on || lit {
        p.rounded_rect(
            x,
            y,
            w,
            OPTION_H,
            2.0,
            if on { look.accent() } else { look.row_hover() },
        );
    }
    p.text_plain(
        label,
        x + 5.0,
        text_y(y, OPTION_H),
        if on { theme::TEXT_ON } else { look.text() },
        look.shadow,
    );
}

#[cfg(feature = "module_panel")]
pub(crate) fn close_button(p: &mut Painter, look: Look, x: f32, y: f32, s: f32, lit: bool) {
    p.rounded_rect(
        x,
        y,
        s,
        s,
        TAB_RADIUS,
        if lit { look.accent() } else { look.header() },
    );
    let ink = if lit { theme::TEXT_ON } else { look.text() };
    theme::cross(
        p,
        x + ((s - 7.0) * 0.5).floor(),
        y + ((s - 6.0) * 0.5).floor(),
        0xFF00_0000 | ink,
    );
}

#[cfg(any(feature = "module_panel", lua_mods))]
#[derive(Clone, Copy, Default)]
pub(crate) struct Tap {
    #[cfg(feature = "module_panel")]
    at: Option<Vec2>,
    #[cfg(feature = "module_panel")]
    since: f32,
    #[cfg(feature = "module_panel")]
    moved: bool,
    #[cfg(feature = "module_panel")]
    held: bool,
    #[cfg(feature = "module_panel")]
    dead: bool,
}

#[cfg(any(feature = "module_panel", lua_mods))]
impl Tap {
    pub(crate) fn track(&mut self, pane: &Pane) {
        #[cfg(feature = "module_panel")]
        {
            let input = pane.input;
            let now = input.time;
            if input.left_click {
                *self = Tap {
                    at: pane.mouse,
                    since: now,
                    ..Tap::default()
                };
            } else if !input.left_down && !input.left_release {
                self.at = None;
            }
            if input.left_down
                && let (Some(at), Some(m)) = (self.at, pane.mouse)
            {
                self.moved |= m.distance(at) > TAP_SLOP;
                self.held |= !self.moved && now - self.since >= HOLD_SECS;
            }
        }
        #[cfg(not(feature = "module_panel"))]
        let _ = pane;
    }
}

#[cfg(feature = "module_panel")]
impl Tap {
    pub(super) fn kill(&mut self) {
        self.dead = true;
    }

    pub(super) fn at(&self) -> Option<Vec2> {
        self.at.filter(|_| !self.dead)
    }

    pub(super) fn began(&self, inside: impl FnOnce(Vec2) -> bool) -> bool {
        self.at().is_some_and(inside)
    }

    pub(super) fn released(&self, input: &GuiInput) -> bool {
        input.left_release && !self.moved && !self.held
    }

    pub(super) fn pressing(&self, input: &GuiInput) -> bool {
        input.left_down && !self.moved
    }

    pub(super) fn holding(&self, input: &GuiInput) -> bool {
        input.left_down && self.held
    }

    pub(super) fn slid(&self, input: &GuiInput, mouse: Option<Vec2>) -> bool {
        input.left_down
            && self.at().zip(mouse).is_some_and(|(a, m)| {
                let (dx, dy) = ((m.x - a.x).abs(), (m.y - a.y).abs());
                dx > TAP_SLOP && dx > dy
            })
    }
}

#[cfg(lua_mods)]
impl Tap {
    pub(crate) fn press(&self, pane: &Pane, x: f32, y: f32, w: f32, h: f32) -> bool {
        #[cfg(not(feature = "module_panel"))]
        {
            pane.input.left_click && pane.hovering(x, y, w, h)
        }
        #[cfg(feature = "module_panel")]
        {
            pane.mouse.is_some()
                && self.released(pane.input)
                && self.began(|a| inside(a, x, y, w, h))
        }
    }

    pub(crate) fn lit(&self, pane: &Pane, x: f32, y: f32, w: f32, h: f32) -> bool {
        #[cfg(not(feature = "module_panel"))]
        {
            pane.hovering(x, y, w, h)
        }
        #[cfg(feature = "module_panel")]
        {
            pane.mouse.is_some()
                && self.pressing(pane.input)
                && self.began(|a| inside(a, x, y, w, h))
        }
    }
}
