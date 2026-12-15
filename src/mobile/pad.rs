use bevy::math::Vec2;

use super::bedrock::{self, Key};
use crate::gui::hud_layout::{Area, ElementId, Transforms};
use crate::gui::screens::HotbarGeom;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cell {
    SneakToggle,
    Forward,
    SprintToggle,
    Left,
    Jump,
    Right,
    Inventory,
    Back,
    Pause,
}

impl Cell {
    pub const ALL: [Cell; 9] = [
        Cell::SneakToggle,
        Cell::Forward,
        Cell::SprintToggle,
        Cell::Left,
        Cell::Jump,
        Cell::Right,
        Cell::Inventory,
        Cell::Back,
        Cell::Pause,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Cell::SneakToggle => crate::lang::tr!("mobile.pad.sneak"),
            Cell::Forward => "^",
            Cell::SprintToggle => crate::lang::tr!("mobile.pad.sprint"),
            Cell::Left => "<",
            Cell::Jump => crate::lang::tr!("mobile.pad.jump"),
            Cell::Right => ">",
            Cell::Inventory => crate::lang::tr!("mobile.pad.inventory"),
            Cell::Back => "v",
            Cell::Pause => crate::lang::tr!("mobile.pad.pause"),
        }
    }
}

pub use crate::gui::TouchMovement as Movement;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Control {
    Pad(Cell),
    Stick,
    DPad,
    Key(Key),
    Use,
    Attack,
    Hotbar(u8),
    Chat,
    #[cfg(feature = "module_panel")]
    Modules,
    #[cfg(lua_mods)]
    ModKey(u8),
    Zoom,
    Look,
    LookOnly,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.x < self.x + self.w && p.y >= self.y && p.y < self.y + self.h
    }

    pub fn center(&self) -> Vec2 {
        Vec2::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Stick {
    pub center: Vec2,
    pub radius: f32,
    pub travel: f32,
}

impl Stick {
    pub fn knob(&self, at: Vec2) -> Vec2 {
        let offset = at - self.center;
        let len = offset.length();
        if len <= self.radius || len == 0.0 {
            self.center + offset
        } else {
            self.center + offset / len * self.radius
        }
    }

    pub fn direction(&self, at: Vec2) -> Option<(i8, i8)> {
        let offset = at - self.center;
        let len = offset.length();
        if len < self.travel * STICK_DEADZONE {
            return None;
        }
        let unit = offset / len;
        const SECTOR: f32 = 0.382_683_43;
        let sign = |v: f32| {
            if v > SECTOR {
                1
            } else if v < -SECTOR {
                -1
            } else {
                0
            }
        };
        Some((sign(unit.x), sign(unit.y)))
    }

    pub fn vector(&self, at: Vec2) -> Option<Vec2> {
        let offset = (at - self.center) / self.travel;
        let len = offset.length();
        if len < STICK_DEADZONE {
            return None;
        }
        let throttle = ((len - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0);
        Some(offset / len * throttle)
    }
}

pub fn top_controls_bottom(vw: f32, vh: f32) -> f32 {
    let close = Layout::new(vw, vh, 0.0, Movement::Buttons).close_button;
    close.y + close.h
}

pub fn movement_right(vw: f32, vh: f32) -> f32 {
    let l = Layout::new(vw, vh, 0.0, Movement::Joystick);
    let grid = l.pad.x + l.cell * 3.0;
    let round = l.pad.x + l.cell * (1.5 + ROUND_CELL_OFFSET + 0.5);
    let m = bedrock::Layout::new(vw, vh, bedrock::Scheme::Dpad).movement();
    grid.max(round).max(m.center.x + m.side / 2.0)
}

pub struct Layout {
    pub cell: f32,
    pub pad: Vec2,
    pub movement: Movement,
    pub stick: Option<Stick>,
    pub jump_button: Option<Rect>,
    pub bedrock: Option<bedrock::Layout>,
    pub round_cells: Option<[(Cell, Vec2); 4]>,
    pub use_button: Rect,
    pub attack_button: Option<Rect>,
    pub close_button: Rect,
    pub texting_button: Rect,
    hotbar: HotbarGeom,
    pub vw: f32,
    pub vh: f32,
}

const CELL_FRACTION: f32 = 0.16;
const CELL_MIN: f32 = 18.0;
const CELL_MAX: f32 = 44.0;
const MARGIN_FRACTION: f32 = 0.04;
const HOTBAR_H: f32 = 22.0;
const USE_SCALE: f32 = 1.35;
const STICK_RADIUS: f32 = 1.2;
const STICK_TRAVEL_ROUND: f32 = STICK_RADIUS;
const STICK_TRAVEL_PAD: f32 = 1.0;
const STICK_DEADZONE: f32 = 0.3;
const ROUND_CELL_OFFSET: f32 = 1.25;
const DPAD_DOUBLE_TAP: f32 = 0.3;
const SNEAK_DOUBLE_TAP: f32 = 0.3;

impl Layout {
    pub fn new(vw: f32, vh: f32, safe_inset: f32, movement: Movement) -> Self {
        let short = vw.min(vh);
        let cell = (short * CELL_FRACTION).clamp(CELL_MIN, CELL_MAX);
        let margin = short * MARGIN_FRACTION + safe_inset;
        let bottom = vh - HOTBAR_H - margin;
        let use_size = cell * USE_SCALE;
        let pad = Vec2::new(margin, bottom - cell * 3.0);
        let center = pad + Vec2::splat(cell * 1.5);
        let use_button = Rect {
            x: vw - margin - use_size,
            y: bottom - use_size,
            w: use_size,
            h: use_size,
        };

        let bedrock = movement
            .bedrock()
            .map(|scheme| bedrock::Layout::new(vw, vh, scheme));
        let stick = match movement {
            Movement::Buttons | Movement::BedrockDpad => None,
            Movement::Joystick => Some(Stick {
                center,
                radius: cell * STICK_RADIUS,
                travel: cell * STICK_TRAVEL_ROUND,
            }),
            Movement::PadStick => Some(Stick {
                center,
                radius: cell * 0.5,
                travel: cell * STICK_TRAVEL_PAD,
            }),
            Movement::BedrockJoystick => bedrock.map(|b| {
                let m = b.movement();
                Stick {
                    center: m.center,
                    radius: m.side / 2.0,
                    travel: m.side / 2.0,
                }
            }),
        };

        let has_stick = matches!(movement, Movement::Joystick | Movement::PadStick);
        let jump_button = has_stick.then(|| Rect {
            x: use_button.x - cell * 1.2,
            y: bottom - cell,
            w: cell,
            h: cell,
        });

        let attack_button = bedrock.is_none().then(|| Rect {
            x: use_button.x - cell * 1.2,
            y: bottom - cell * 2.2,
            w: cell,
            h: cell,
        });

        let close_button = match bedrock {
            Some(b) => {
                let (c, r) = b.close();
                let half = r * 1.2;
                Rect {
                    x: c.x - half,
                    y: c.y - half,
                    w: half * 2.0,
                    h: half * 2.0,
                }
            }
            None => Rect {
                x: vw - margin - cell,
                y: margin,
                w: cell,
                h: cell,
            },
        };
        let texting_button = Rect {
            x: vw - margin - cell * 2.0 - margin,
            y: margin,
            w: cell,
            h: cell,
        };

        let round_cells = (movement == Movement::Joystick).then(|| {
            let d = cell * ROUND_CELL_OFFSET;
            [
                (Cell::SneakToggle, center + Vec2::new(-d, -d)),
                (Cell::SprintToggle, center + Vec2::new(d, -d)),
                (Cell::Inventory, center + Vec2::new(-d, d)),
                (Cell::Pause, center + Vec2::new(d, d)),
            ]
        });

        Layout {
            cell,
            pad,
            movement,
            stick,
            jump_button,
            bedrock,
            round_cells,
            use_button,
            attack_button,
            close_button,
            texting_button,
            hotbar: HotbarGeom::new(vw, vh),
            vw,
            vh,
        }
    }

    pub fn cell_rect(&self, i: usize) -> Rect {
        Rect {
            x: self.pad.x + (i % 3) as f32 * self.cell,
            y: self.pad.y + (i / 3) as f32 * self.cell,
            w: self.cell,
            h: self.cell,
        }
    }

    pub fn hotbar_rect(&self, i: usize) -> Rect {
        let (x, y, w, _) = self.hotbar.slot_rect(i);
        Rect {
            x,
            y,
            w,
            h: self.vh - y,
        }
    }

    #[cfg(test)]
    pub fn hit(&self, p: Vec2) -> Control {
        self.hit_in(p, &Transforms::IDENTITY, &[])
    }

    pub fn hit_in(&self, screen: Vec2, xf: &Transforms, areas: &[Area]) -> Control {
        if let Some(b) = &self.bedrock {
            if let Some(key) = b.button_at(screen, xf) {
                return Control::Key(key);
            }
            if let Some(slot) = self.hotbar_at(screen, xf) {
                return Control::Hotbar(slot);
            }
            let local = xf.to_local(ElementId::Pad, screen);
            match b.scheme {
                bedrock::Scheme::Dpad if b.dpad_hit(local).is_some() => return Control::DPad,
                bedrock::Scheme::Joystick if b.movement().contains(local) => return Control::Stick,
                _ => {}
            }
            return self.area_at(screen, areas);
        }
        let p = xf.to_local(ElementId::Pad, screen);
        if let Some(jump) = self.jump_button
            && jump.contains(xf.to_local(ElementId::JumpButton, screen))
        {
            return Control::Pad(Cell::Jump);
        }
        if let Some(round) = self.round_cells {
            for (cell, at) in round {
                if p.distance(at) <= self.cell * 0.5 {
                    return Control::Pad(cell);
                }
            }
        }
        if let Some(stick) = self.stick
            && p.distance(stick.center) <= stick.radius
        {
            return Control::Stick;
        }
        if self.movement == Movement::Buttons {
            for (i, cell) in Cell::ALL.iter().enumerate() {
                if self.cell_rect(i).contains(p) {
                    return Control::Pad(*cell);
                }
            }
        } else if self.movement == Movement::PadStick {
            for (i, cell) in Cell::ALL.iter().enumerate() {
                if matches!(
                    cell,
                    Cell::SneakToggle | Cell::SprintToggle | Cell::Inventory | Cell::Pause
                ) && self.cell_rect(i).contains(p)
                {
                    return Control::Pad(*cell);
                }
            }
        }
        if self
            .use_button
            .contains(xf.to_local(ElementId::UseButton, screen))
        {
            return Control::Use;
        }
        if let Some(attack) = self.attack_button
            && xf.drawn(ElementId::AttackButton)
            && attack.contains(xf.to_local(ElementId::AttackButton, screen))
        {
            return Control::Attack;
        }
        if self
            .close_button
            .contains(xf.to_local(ElementId::ChatButton, screen))
        {
            return Control::Chat;
        }
        #[cfg(feature = "module_panel")]
        if self
            .texting_button
            .contains(xf.to_local(ElementId::ModButton, screen))
        {
            return Control::Modules;
        }
        if let Some(slot) = self.hotbar_at(screen, xf) {
            return Control::Hotbar(slot);
        }
        self.area_at(screen, areas)
    }

    fn hotbar_at(&self, screen: Vec2, xf: &Transforms) -> Option<u8> {
        if !xf.drawn(ElementId::Hotbar) {
            return None;
        }
        let p = xf.to_local(ElementId::Hotbar, screen);
        (0..9u8).find(|&i| self.hotbar_rect(i as usize).contains(p))
    }

    fn area_at(&self, screen: Vec2, areas: &[Area]) -> Control {
        match areas
            .iter()
            .filter(|a| a.rect(self.vw, self.vh).contains(screen))
            .map(|a| a.zoom)
            .max()
        {
            Some(true) => Control::Zoom,
            Some(false) => Control::LookOnly,
            None => Control::Look,
        }
    }
}

#[derive(Default)]
pub struct PadState {
    pub sneak: bool,
    pub sprint: bool,
    pub auto_walk: bool,
    last_forward: Option<f32>,
    last_jump: Option<f32>,
    last_dpad_up: Option<f32>,
    last_sneak_tap: Option<f32>,
}

impl PadState {
    pub fn press(&mut self, cell: Cell, now: f32, double_tap_secs: f32) {
        match cell {
            Cell::SneakToggle => self.sneak = !self.sneak,
            Cell::SprintToggle => self.sprint = !self.sprint,
            Cell::Forward => {
                let doubled = self
                    .last_forward
                    .is_some_and(|t| now - t <= double_tap_secs);
                if self.auto_walk {
                    self.auto_walk = false;
                    self.last_forward = None;
                } else if doubled {
                    self.auto_walk = true;
                    self.last_forward = None;
                } else {
                    self.last_forward = Some(now);
                }
            }
            _ => {}
        }
    }

    pub fn jump_double_tap(&mut self, now: f32, double_tap_secs: f32) -> bool {
        let doubled = self.last_jump.is_some_and(|t| now - t <= double_tap_secs);
        self.last_jump = if doubled { None } else { Some(now) };
        doubled
    }

    pub fn dpad_sprints(&self, now: f32) -> bool {
        self.last_dpad_up.is_some_and(|t| now - t < DPAD_DOUBLE_TAP)
    }

    pub fn dpad_up_lifted(&mut self, now: f32) {
        self.last_dpad_up = Some(now);
    }

    pub fn dpad_sneak_tap(&mut self, now: f32) {
        if self
            .last_sneak_tap
            .take()
            .is_some_and(|t| now - t < SNEAK_DOUBLE_TAP)
        {
            self.sneak = !self.sneak;
        } else {
            self.last_sneak_tap = Some(now);
        }
    }

    pub fn latched(&self, cell: Cell) -> bool {
        match cell {
            Cell::SneakToggle => self.sneak,
            Cell::SprintToggle => self.sprint,
            Cell::Forward => self.auto_walk,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VW: f32 = 427.0;
    const VH: f32 = 240.0;

    fn layout() -> Layout {
        Layout::new(VW, VH, 0.0, Movement::Buttons)
    }

    #[test]
    fn every_cell_hits_its_own_control() {
        let l = layout();
        for (i, cell) in Cell::ALL.iter().enumerate() {
            let r = l.cell_rect(i);
            let centre = Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
            assert_eq!(l.hit(centre), Control::Pad(*cell), "cell {i}");
        }
    }

    #[test]
    fn cell_boundaries_are_half_open() {
        let l = layout();
        let r = l.cell_rect(4);
        assert_eq!(l.hit(Vec2::new(r.x, r.y)), Control::Pad(Cell::Jump));
        assert_eq!(
            l.hit(Vec2::new(r.x + r.w, r.y)),
            Control::Pad(Cell::SprintToggle)
        );
        assert_eq!(l.hit(Vec2::new(r.x, r.y + r.h)), Control::Pad(Cell::Back));
        assert_eq!(
            l.hit(Vec2::new(r.x - 0.01, r.y)),
            Control::Pad(Cell::Forward)
        );
    }

    #[test]
    fn outside_every_control_is_a_look_gesture() {
        let l = layout();
        assert_eq!(l.hit(Vec2::new(VW / 2.0, VH / 3.0)), Control::Look);
        assert_eq!(
            l.hit(Vec2::new(l.pad.x + 1.0, l.pad.y - 1.0)),
            Control::Look
        );
        assert_eq!(
            l.hit(Vec2::new(l.pad.x + l.cell * 3.0 + 1.0, l.pad.y + 1.0)),
            Control::Look
        );
    }

    #[test]
    fn an_area_looks_without_attacking_and_controls_still_win() {
        let l = layout();
        let u = l.use_button;
        let area = Area {
            anchor: crate::gui::hud_layout::Anchor::TopLeft,
            offset: Vec2::new(u.x - 20.0, u.y - 40.0),
            size: Vec2::new(u.w + 40.0, u.h + 40.0),
            zoom: false,
        };
        let areas = [area];
        let xf = Transforms::IDENTITY;
        assert_eq!(
            l.hit_in(Vec2::new(u.x - 10.0, u.y - 10.0), &xf, &areas),
            Control::LookOnly
        );
        assert_eq!(l.hit_in(u.center(), &xf, &areas), Control::Use);
        assert_eq!(
            l.hit_in(Vec2::new(VW / 2.0, VH / 3.0), &xf, &areas),
            Control::Look
        );
    }

    #[test]
    fn zoom_area_answers_on_the_crosshair() {
        let l = layout();
        let xf = Transforms::IDENTITY;
        let centre = Vec2::new(VW / 2.0, VH / 2.0);
        let mut areas = crate::gui::hud_layout::default_areas();
        assert_eq!(l.hit_in(centre, &xf, &areas), Control::Zoom);
        areas.push(Area::at(
            crate::gui::hud_layout::Rect::new(0.0, 0.0, VW, VH),
            VW,
            VH,
        ));
        assert_eq!(l.hit_in(centre, &xf, &areas), Control::Zoom);
        assert_eq!(
            l.hit_in(Vec2::new(VW / 2.0, 10.0), &xf, &areas),
            Control::LookOnly
        );
    }

    #[test]
    fn use_button_and_hotbar_are_hittable() {
        let l = layout();
        let u = l.use_button;
        assert_eq!(
            l.hit(Vec2::new(u.x + u.w / 2.0, u.y + u.h / 2.0)),
            Control::Use
        );
        for i in 0..9u8 {
            let r = l.hotbar_rect(i as usize);
            assert_eq!(
                l.hit(Vec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)),
                Control::Hotbar(i)
            );
            assert_eq!(
                l.hit(Vec2::new(r.x + r.w / 2.0, VH - 0.5)),
                Control::Hotbar(i)
            );
        }
    }

    #[test]
    fn pad_clears_the_hotbar_at_every_size() {
        for (vw, vh) in [
            (427.0, 240.0),
            (320.0, 240.0),
            (640.0, 360.0),
            (240.0, 427.0),
            (1920.0, 1080.0),
        ] {
            let l = Layout::new(vw, vh, 0.0, Movement::Buttons);
            let bottom_row = l.cell_rect(6);
            let (hx, hy, hw, _) = HotbarGeom::new(vw, vh).slot_rect(0);
            let pad_right = l.pad.x + l.cell * 3.0;
            let vertical_clear = bottom_row.y + bottom_row.h <= hy;
            let horizontal_clear = pad_right <= hx || l.pad.x >= hx + hw * 9.0;
            assert!(
                vertical_clear || horizontal_clear,
                "pad overlaps the hotbar at {vw}x{vh}"
            );
            assert!(l.use_button.x + l.use_button.w <= vw);
            assert!(l.pad.y >= 0.0);
        }
    }

    #[test]
    fn attack_button_clears_use_and_jump() {
        let overlaps = |a: Rect, b: Rect| {
            a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
        };
        for (vw, vh) in [
            (427.0, 240.0),
            (640.0, 360.0),
            (240.0, 427.0),
            (1920.0, 1080.0),
        ] {
            for movement in [Movement::Buttons, Movement::Joystick, Movement::PadStick] {
                let l = Layout::new(vw, vh, 0.0, movement);
                let a = l.attack_button.expect("attack in a non-Bedrock mode");
                assert!(!overlaps(a, l.use_button), "{movement:?} {vw}x{vh}");
                if let Some(j) = l.jump_button {
                    assert!(!overlaps(a, j), "{movement:?} {vw}x{vh}");
                }
                assert!(a.y >= 0.0);
                assert_eq!(l.hit(a.center()), Control::Attack);
            }
        }
    }

    #[test]
    fn toggles_latch_and_unlatch() {
        let mut pad = PadState::default();
        assert!(!pad.sneak && !pad.sprint);
        pad.press(Cell::SneakToggle, 0.0, 0.35);
        assert!(pad.sneak && !pad.sprint);
        pad.press(Cell::SneakToggle, 1.0, 0.35);
        assert!(!pad.sneak);
        pad.press(Cell::SprintToggle, 2.0, 0.35);
        pad.press(Cell::SprintToggle, 3.0, 0.35);
        pad.press(Cell::SprintToggle, 4.0, 0.35);
        assert!(pad.sprint);
        assert!(pad.latched(Cell::SprintToggle) && !pad.latched(Cell::SneakToggle));
        pad.press(Cell::Jump, 5.0, 0.35);
        assert!(!pad.sneak && pad.sprint && !pad.auto_walk);
    }

    #[test]
    fn double_tap_forward_latches_auto_walk() {
        let mut pad = PadState::default();
        pad.press(Cell::Forward, 0.0, 0.35);
        assert!(!pad.auto_walk);
        pad.press(Cell::Forward, 0.3, 0.35);
        assert!(pad.auto_walk);
        assert!(pad.latched(Cell::Forward));

        let mut slow = PadState::default();
        for i in 0..5 {
            slow.press(Cell::Forward, i as f32, 0.35);
            assert!(!slow.auto_walk, "press {i} should not latch");
        }
    }

    #[test]
    fn any_forward_tap_cancels_auto_walk() {
        let mut pad = PadState::default();
        pad.press(Cell::Forward, 0.0, 0.35);
        pad.press(Cell::Forward, 0.2, 0.35);
        assert!(pad.auto_walk);
        pad.press(Cell::Forward, 9.0, 0.35);
        assert!(!pad.auto_walk);

        pad.press(Cell::Forward, 20.0, 0.35);
        pad.press(Cell::Forward, 20.2, 0.35);
        assert!(pad.auto_walk);
        pad.press(Cell::Forward, 20.4, 0.35);
        assert!(!pad.auto_walk);
        pad.press(Cell::Forward, 20.6, 0.35);
        assert!(
            !pad.auto_walk,
            "the pair that stopped it must not restart it"
        );
    }

    #[test]
    fn jump_double_tap_fires_only_on_the_second_close_press() {
        let mut pad = PadState::default();
        assert!(!pad.jump_double_tap(0.0, 0.35));
        assert!(pad.jump_double_tap(0.3, 0.35));

        let mut slow = PadState::default();
        for i in 0..5 {
            assert!(
                !slow.jump_double_tap(i as f32, 0.35),
                "press {i} should not double"
            );
        }
    }

    #[test]
    fn texting_button_sits_left_of_close() {
        for (vw, vh) in [(VW, VH), (VH, VW)] {
            let l = Layout::new(vw, vh, 0.0, Movement::Buttons);
            let (s, c) = (l.texting_button, l.close_button);
            assert!(s.x + s.w < c.x);
            assert_eq!((s.y, s.h), (c.y, c.h));
            assert!(s.x > 0.0);
        }
    }

    #[test]
    fn close_button_sits_clear_of_the_pad_and_the_hotbar() {
        for (vw, vh) in [(427.0, 240.0), (320.0, 240.0), (240.0, 427.0)] {
            let l = Layout::new(vw, vh, 0.0, Movement::Buttons);
            let c = l.close_button;
            assert_eq!(c.w, l.cell);
            assert!(c.x + c.w <= vw && c.y >= 0.0);
            assert!(c.y + c.h <= l.pad.y);
            assert!(c.x >= l.pad.x + l.cell * 3.0);
        }
    }

    #[test]
    fn close_button_square_opens_chat_when_no_screen_is_open() {
        let l = layout();
        let c = l.close_button;
        assert_eq!(l.hit(Vec2::new(c.x + 1.0, c.y + 1.0)), Control::Chat);
    }

    const BEDROCK: [Movement; 2] = [Movement::BedrockDpad, Movement::BedrockJoystick];
    const BEDROCK_SIZES: [(f32, f32); 2] = [(427.0, 240.0), (533.0, 240.0)];

    #[test]
    fn every_bedrock_key_hits_its_own_control() {
        for movement in BEDROCK {
            for (vw, vh) in BEDROCK_SIZES {
                let l = Layout::new(vw, vh, 0.0, movement);
                let b = l.bedrock.unwrap();
                for key in b.keys() {
                    let c = b.button(key).unwrap().center;
                    assert_eq!(
                        l.hit(c),
                        Control::Key(key),
                        "{key:?} in {movement:?} at {vw}"
                    );
                }
            }
        }
    }

    #[test]
    fn bedrock_movement_claims_its_square() {
        for (vw, vh) in BEDROCK_SIZES {
            let l = Layout::new(vw, vh, 0.0, Movement::BedrockDpad);
            let b = l.bedrock.unwrap();
            let m = b.movement();
            assert!(l.stick.is_none());
            assert_eq!(l.hit(m.center), Control::Key(Key::Sneak));
            for (_, c, _) in b.dpad_arrows() {
                assert_eq!(l.hit(c), Control::DPad);
            }
            assert_eq!(l.hit(m.center + Vec2::splat(m.side * 0.45)), Control::DPad);
            assert_ne!(
                l.hit(m.center + Vec2::new(m.side * 0.55, 0.0)),
                Control::DPad
            );

            let l = Layout::new(vw, vh, 0.0, Movement::BedrockJoystick);
            let m = l.bedrock.unwrap().movement();
            let stick = l.stick.unwrap();
            assert_eq!(stick.center, m.center);
            assert_eq!(stick.radius, m.side / 2.0);
            assert_eq!(l.hit(m.center), Control::Stick);
            assert_eq!(l.hit(m.center + Vec2::splat(m.side * 0.45)), Control::Stick);
            assert_ne!(
                l.hit(m.center + Vec2::new(m.side * 0.55, 0.0)),
                Control::Stick
            );
        }
    }

    #[test]
    fn bedrock_hotbar_slots_are_hittable() {
        for movement in BEDROCK {
            for (vw, vh) in BEDROCK_SIZES {
                let l = Layout::new(vw, vh, 0.0, movement);
                for i in 0..9u8 {
                    let r = l.hotbar_rect(i as usize);
                    assert_eq!(
                        l.hit(r.center()),
                        Control::Hotbar(i),
                        "slot {i} in {movement:?} at {vw}"
                    );
                }
            }
        }
    }

    #[test]
    fn dpad_sneak_toggles_on_a_double_tap() {
        let mut pad = PadState::default();
        pad.dpad_sneak_tap(0.0);
        assert!(!pad.sneak);
        pad.dpad_sneak_tap(0.2);
        assert!(pad.sneak);
        pad.dpad_sneak_tap(0.3);
        assert!(pad.sneak);
        pad.dpad_sneak_tap(0.4);
        assert!(!pad.sneak);

        let mut slow = PadState::default();
        for i in 0..5 {
            slow.dpad_sneak_tap(i as f32);
            assert!(!slow.sneak, "tap {i} should not toggle");
        }
    }
}
