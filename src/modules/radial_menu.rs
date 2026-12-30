use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};

use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;
use bevy::math::Vec2;

use super::registry::{self, Id, radial_menu as setting};
use super::store;
use crate::gui::clickgui::Look;
use crate::gui::keybinds::Bound;
use crate::gui::painter::{ITEM_SIZE, Painter, argb, mix};
use crate::session::SharedMutex;
use crate::text::{LINE_HEIGHT, Span};
use crate::util::mth::lerp;

struct Slice {
    id: Id,
    icon: &'static str,
}

const SLICES: [Slice; 6] = [
    Slice {
        id: Id::KillAura,
        icon: "netherite_sword",
    },
    Slice {
        id: Id::AutoTotem,
        icon: "totem_of_undying",
    },
    Slice {
        id: Id::Flight,
        icon: "elytra",
    },
    Slice {
        id: Id::Scaffold,
        icon: "scaffolding",
    },
    Slice {
        id: Id::Freecam,
        icon: "ender_eye",
    },
    Slice {
        id: Id::Fullbright,
        icon: "lantern",
    },
];
const COUNT: usize = SLICES.len();
const STEP: f32 = TAU / COUNT as f32;

const REACH: f32 = 15.0;
const DEAD: f32 = 5.0;

const HUB: f32 = 36.0;
const INNER: f32 = 40.0;
const OUTER: f32 = 100.0;
const MIDDLE: f32 = 69.0;
const GROW: f32 = 6.0;
const SHIFT: f32 = 3.0;
const ICON_GROW: f32 = 0.25;
const GAP: f32 = 3.0;
const RIM: f32 = 2.0;
const RIM_INSET: f32 = 2.5;
const SHADOW: f32 = 150.0;
const SHADOW_ALPHA: f32 = 0.5;
const MARK: f32 = 0.35;
const MARGIN: f32 = 4.0;
const LABEL_W: f32 = 56.0;
const HUB_W: f32 = 62.0;

const OPEN_SECS: f32 = 0.22;
const CLOSE_SECS: f32 = 0.12;
const POP_FROM: f32 = 0.9;
const SLIDE_FROM: f32 = 0.75;
const EASE: f32 = 18.0;
const MAX_STEP: f32 = 0.1;

#[derive(Clone, Copy)]
struct Menu {
    open: bool,
    aim: Vec2,
    hover: Option<usize>,
    shown: f32,
    heat: [f32; COUNT],
    lit: [f32; COUNT],
    last: Option<f32>,
}

impl Menu {
    const IDLE: Menu = Menu {
        open: false,
        aim: Vec2::ZERO,
        hover: None,
        shown: 0.0,
        heat: [0.0; COUNT],
        lit: [0.0; COUNT],
        last: None,
    };

    fn advance(&mut self, now: f32, animate: bool) -> Option<Menu> {
        let stale = self.last.is_none_or(|last| now - last > MAX_STEP);
        if !self.open && (self.shown <= 0.0 || stale) {
            self.shown = 0.0;
            self.last = None;
            return None;
        }
        let dt = self
            .last
            .replace(now)
            .map_or(0.0, |last| (now - last).clamp(0.0, MAX_STEP));
        self.shown = match (animate, self.open) {
            (false, open) => f32::from(open),
            (true, true) => (self.shown + dt / OPEN_SECS).min(1.0),
            (true, false) => (self.shown - dt / CLOSE_SECS).max(0.0),
        };
        let share = if animate {
            1.0 - (-dt * EASE).exp()
        } else {
            1.0
        };
        for (i, slice) in SLICES.iter().enumerate() {
            self.heat[i] = lerp(share, self.heat[i], f32::from(self.hover == Some(i)));
            self.lit[i] = lerp(share, self.lit[i], f32::from(store().armed(slice.id)));
        }
        (self.shown > 0.0).then_some(*self)
    }
}

static OPEN: AtomicBool = AtomicBool::new(false);
static MENU: Mutex<Menu> = Mutex::new(Menu::IDLE);

fn menu() -> MutexGuard<'static, Menu> {
    MENU.lock().unwrap_or_else(PoisonError::into_inner)
}

fn slice_at(aim: Vec2) -> Option<usize> {
    if aim.length() < DEAD {
        return None;
    }
    let turns = aim.x.atan2(-aim.y).rem_euclid(TAU) / STEP;
    Some((turns + 0.5) as usize % COUNT)
}

pub(crate) fn poll_key(
    keys: &ButtonInput<KeyCode>,
    buttons: &ButtonInput<MouseButton>,
    shared: &SharedMutex,
    free: bool,
) {
    let s = store();
    if !s.enabled(Id::RadialMenu) || !free {
        if OPEN.load(Relaxed) {
            close(false);
        }
        return;
    }
    let (pressed, held, released) = match s.key(setting::KEY) {
        Bound::Unbound => (false, false, false),
        Bound::Key(k) => (keys.just_pressed(k), keys.pressed(k), keys.just_released(k)),
        Bound::Mouse(b) => (
            buttons.just_pressed(b),
            buttons.pressed(b),
            buttons.just_released(b),
        ),
    };
    if !OPEN.load(Relaxed) {
        if pressed && held {
            open();
        }
    } else if !held && let Some(i) = close(released) {
        let id = SLICES[i].id;
        s.toggle(id);
        super::commands::key_toggled(shared, id);
    }
}

fn open() {
    let mut m = menu();
    *m = Menu {
        open: true,
        shown: m.shown,
        lit: std::array::from_fn(|i| f32::from(store().armed(SLICES[i].id))),
        last: m.last,
        ..Menu::IDLE
    };
    OPEN.store(true, Relaxed);
}

fn close(pick: bool) -> Option<usize> {
    let mut m = menu();
    m.open = false;
    if !pick {
        m.hover = None;
    }
    OPEN.store(false, Relaxed);
    m.hover
}

pub(crate) fn steer(delta: Vec2) -> bool {
    if !OPEN.load(Relaxed) {
        return false;
    }
    if delta != Vec2::ZERO {
        let mut m = menu();
        m.aim = (m.aim + delta * crate::renderer::input::look_scale()).clamp_length_max(REACH);
        m.hover = slice_at(m.aim);
    }
    true
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn faded(color: u32, by: f32) -> u32 {
    argb((color >> 24) as f32 / 255.0 * by, color)
}

fn label(p: &mut Painter, text: &str, at: Vec2, w: f32, px: f32, rgb: u32, alpha: f32) {
    let text = p.fit(text, w);
    let x = at.x - p.atlas.font.width_str(&text) / 2.0;
    let snap = |v: f32| (v * px).round() / px;
    let spans = [Span::colored(text, rgb & 0xFF_FFFF)];
    p.text_faded(&spans, snap(x), snap(at.y), false, alpha);
}

pub(crate) fn draw(p: &mut Painter, vw: f32, vh: f32, look: Look, now: f32) {
    let s = store();
    if !s.enabled(Id::RadialMenu) {
        return;
    }
    let Some(m) = menu().advance(now, s.flag(setting::ANIMATE)) else {
        return;
    };
    let open = ease_out(m.shown);
    let fit = ((vw.min(vh) / 2.0 - MARGIN) / (OUTER + GROW)).clamp(0.1, 1.0);
    let size = fit * lerp(open, POP_FROM, 1.0);
    p.scaled(size, (vw / 2.0).floor(), (vh / 2.0).floor(), |p| {
        let px = p.scale * size;
        p.arc_band(
            0.0,
            0.0,
            [0.0, SHADOW],
            [0.0, TAU],
            0.0,
            [argb(SHADOW_ALPHA * open, 0), 0],
        );
        for i in 0..COUNT {
            draw_slice(p, look, &m, i, open, px);
        }
        draw_hub(p, look, &m, open, px);
    });
}

fn draw_slice(p: &mut Painter, look: Look, m: &Menu, i: usize, arrived: f32, px: f32) {
    let slice = &SLICES[i];
    let (heat, lit) = (m.heat[i], m.lit[i]);
    let middle = STEP * i as f32;
    let angles = [middle - STEP / 2.0, middle + STEP / 2.0];
    let slide = lerp(arrived, SLIDE_FROM, 1.0);
    let edge = OUTER * slide + GROW * heat;

    let fill = [look.accent(), look.accent_hi()].map(|hot| mix(look.panel(), hot, heat));
    p.arc_band(
        0.0,
        0.0,
        [INNER * slide, edge],
        angles,
        GAP,
        fill.map(|c| faded(c, arrived)),
    );

    let rim = mix(
        mix(look.track(), look.accent(), lit),
        mix(look.accent(), look.knob(), lit),
        heat,
    );
    let rim_edge = edge - RIM_INSET;
    let rim_gap = GAP + 2.0 * RIM_INSET;
    p.arc_band(
        0.0,
        0.0,
        [rim_edge - RIM, rim_edge],
        angles,
        rim_gap,
        [faded(rim, arrived); 2],
    );

    let at = Vec2::new(middle.sin(), -middle.cos()) * (MIDDLE * slide + SHIFT * heat);
    let icon_y = at.y - 5.0;
    let icon = arrived * (1.0 + ICON_GROW * heat);
    let device = std::mem::replace(&mut p.scale, px * icon);
    p.squashed(at.x, icon_y, icon, icon, |p| {
        p.item_icon(slice.icon, at.x - ITEM_SIZE / 2.0, icon_y - ITEM_SIZE / 2.0);
    });
    p.scale = device;

    let cold = if held_back(slice.id) {
        look.text_dim()
    } else {
        mix(look.text(), look.text_title(), lit)
    };
    let name = registry::module(slice.id).label();
    label(
        p,
        name,
        at + Vec2::new(0.0, 6.0),
        LABEL_W,
        px,
        mix(cold, look.text_on(), heat),
        arrived,
    );
}

fn held_back(id: Id) -> bool {
    store().armed(id) && !store().allowed(id)
}

fn draw_hub(p: &mut Painter, look: Look, m: &Menu, open: f32, px: f32) {
    p.arc_band(
        0.0,
        0.0,
        [0.0, HUB],
        [0.0, TAU],
        0.0,
        [faded(look.panel(), open); 2],
    );
    p.arc_band(
        0.0,
        0.0,
        [HUB - 1.0, HUB],
        [0.0, TAU],
        0.0,
        [faded(look.track(), open); 2],
    );
    let near = (m.aim.length() / DEAD).min(1.0);
    if near > 0.0 {
        let to = m.aim.x.atan2(-m.aim.y);
        p.arc_band(
            0.0,
            0.0,
            [HUB - 2.5, HUB],
            [to - MARK, to + MARK],
            0.0,
            [faded(look.accent(), open * near); 2],
        );
    }

    let Some(i) = m.hover else {
        label(
            p,
            crate::lang::tr!("modmsg.radial_menu.cancel"),
            Vec2::new(0.0, -4.0),
            HUB_W,
            px,
            look.text_dim(),
            open,
        );
        return;
    };
    let id = SLICES[i].id;
    let (state, rgb) = if held_back(id) {
        (
            crate::lang::tr!("modmsg.radial_menu.held_back"),
            look.text_dim(),
        )
    } else if store().armed(id) {
        (crate::lang::tr!("commands.state.enabled"), look.accent_hi())
    } else {
        (crate::lang::tr!("commands.state.disabled"), look.text_dim())
    };
    label(
        p,
        registry::module(id).label(),
        Vec2::new(0.0, -LINE_HEIGHT),
        HUB_W,
        px,
        look.text_title(),
        open,
    );
    label(p, state, Vec2::new(0.0, 1.0), HUB_W, px, rgb, open);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_run_clockwise_from_the_top() {
        assert_eq!(slice_at(Vec2::ZERO), None);
        assert_eq!(slice_at(Vec2::new(0.0, -DEAD * 0.9)), None);
        assert_eq!(slice_at(Vec2::new(0.0, -REACH)), Some(0));
        assert_eq!(slice_at(Vec2::new(-1.0, -REACH)), Some(0));
        assert_eq!(slice_at(Vec2::new(REACH, -REACH)), Some(1));
        assert_eq!(slice_at(Vec2::new(0.0, REACH)), Some(3));
        assert_eq!(slice_at(Vec2::new(-REACH, -REACH)), Some(5));
    }
}
