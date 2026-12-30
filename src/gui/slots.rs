use azalea_inventory::operations::{
    ClickOperation, CloneClick, PickupAllClick, PickupClick, QuickCraftClick, QuickCraftKind,
    QuickCraftStatus, QuickMoveClick, SwapClick, ThrowClick,
};

use crate::gui::painter::{ITEM_SIZE, Painter};
use crate::gui::render::GuiInput;
use crate::gui::{ScreenCtx, Snapshot};
use crate::session::{CreativeAnswer, Gamemode, InvAction, SlotStack};

pub const INV_W: f32 = 176.0;
pub const INV_H: f32 = 166.0;

pub const CONTAINER_W: f32 = 176.0;

pub const MENU_SLOTS: usize = 46;

pub const PLAYER_SLOTS: usize = 36;

pub const SLOT_PITCH: f32 = 18.0;

const CAPPED_COUNT_COLOR: u32 = crate::text::YELLOW;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    PlayerMenu,
    Chest(u8),
    Crafting,
    Furnace,
    Hopper,
    ShulkerBox,
    Dispenser,
    Crafter(u16),
    Grindstone,
    Enchantment,
    Loom,
    Stonecutter,
    Cartography,
    Smithing,
    Beacon,
    BrewingStand,
    Merchant,
    Horse(u8),
    Anvil,
}

fn standard_inventory(k: usize, x: f32, y: f32) -> (f32, f32) {
    if k < 27 {
        (x + (k % 9) as f32 * 18.0, y + (k / 9) as f32 * 18.0)
    } else {
        (x + (k - 27) as f32 * 18.0, y + 58.0)
    }
}

#[derive(Clone, Copy, Debug)]
enum SlotRule {
    Any,
    Output,
    One,
    Only(&'static [&'static str]),
    OneOnly(&'static [&'static str]),
    FitsInContainer,
    Display,
}

impl SlotRule {
    fn may_place(self, item: &str) -> bool {
        match self {
            SlotRule::Any | SlotRule::One => true,
            SlotRule::Output | SlotRule::Display => false,
            SlotRule::Only(items) | SlotRule::OneOnly(items) => items.contains(&item),
            SlotRule::FitsInContainer => !item.ends_with("shulker_box"),
        }
    }

    fn one_only(self) -> bool {
        matches!(self, SlotRule::One | SlotRule::OneOnly(_))
    }
}

#[derive(Clone, Copy, Debug)]
struct SlotDef {
    pos: (f32, f32),
    icon: Option<&'static str>,
    rule: SlotRule,
}

const fn slot(x: f32, y: f32) -> SlotDef {
    SlotDef {
        pos: (x, y),
        icon: None,
        rule: SlotRule::Any,
    }
}

const fn output(x: f32, y: f32) -> SlotDef {
    SlotDef {
        pos: (x, y),
        icon: None,
        rule: SlotRule::Output,
    }
}

const fn special(x: f32, y: f32, icon: Option<&'static str>, rule: SlotRule) -> SlotDef {
    SlotDef {
        pos: (x, y),
        icon,
        rule,
    }
}

#[derive(Debug)]
struct MenuDef {
    size: (f32, f32),
    own: &'static [SlotDef],
    inv: (f32, f32),
    past_end: Option<(f32, f32)>,
    tail: &'static [SlotDef],
}

impl MenuDef {
    fn slot_count(&self) -> usize {
        self.own.len() + PLAYER_SLOTS + self.tail.len()
    }

    fn slot(&self, i: usize) -> Option<&SlotDef> {
        self.own.get(i).or_else(|| {
            i.checked_sub(self.own.len() + PLAYER_SLOTS)
                .and_then(|k| self.tail.get(k))
        })
    }

    fn slot_pos(&self, i: usize) -> (f32, f32) {
        if let Some(def) = self.slot(i) {
            return def.pos;
        }
        match self.past_end {
            Some(pos) if i >= self.slot_count() => pos,
            _ => standard_inventory(i - self.own.len(), self.inv.0, self.inv.1),
        }
    }

    fn rule(&self, i: usize) -> SlotRule {
        self.slot(i).map_or(SlotRule::Any, |def| def.rule)
    }
}

const STANDARD: MenuDef = MenuDef {
    size: (INV_W, INV_H),
    own: &[],
    inv: (8.0, 84.0),
    past_end: None,
    tail: &[],
};

static CRAFTING: MenuDef = MenuDef {
    size: (INV_W, INV_H),
    own: &[
        output(124.0, 35.0),
        slot(30.0, 17.0),
        slot(48.0, 17.0),
        slot(66.0, 17.0),
        slot(30.0, 35.0),
        slot(48.0, 35.0),
        slot(66.0, 35.0),
        slot(30.0, 53.0),
        slot(48.0, 53.0),
        slot(66.0, 53.0),
    ],
    inv: (8.0, 84.0),
    past_end: Some((77.0, 62.0)),
    tail: &[],
};

static FURNACE: MenuDef = MenuDef {
    size: (INV_W, INV_H),
    own: &[slot(56.0, 17.0), slot(56.0, 53.0), output(116.0, 35.0)],
    inv: (8.0, 84.0),
    past_end: Some((77.0, 62.0)),
    tail: &[],
};

static HOPPER: MenuDef = MenuDef {
    size: (INV_W, 133.0),
    own: &[
        slot(44.0, 20.0),
        slot(62.0, 20.0),
        slot(80.0, 20.0),
        slot(98.0, 20.0),
        slot(116.0, 20.0),
    ],
    inv: (8.0, 51.0),
    past_end: None,
    tail: &[],
};

const fn grid<const N: usize>(x: f32, y: f32, cols: usize, rule: SlotRule) -> [SlotDef; N] {
    let mut out = [slot(0.0, 0.0); N];
    let mut i = 0;
    while i < N {
        out[i] = special(
            x + (i % cols) as f32 * 18.0,
            y + (i / cols) as f32 * 18.0,
            None,
            rule,
        );
        i += 1;
    }
    out
}

static SHULKER_BOX: MenuDef = MenuDef {
    size: (INV_W, 167.0),
    own: &grid::<27>(8.0, 18.0, 9, SlotRule::FitsInContainer),
    inv: (8.0, 84.0),
    past_end: None,
    tail: &[],
};

static DISPENSER: MenuDef = MenuDef {
    own: &grid::<9>(62.0, 17.0, 3, SlotRule::Any),
    ..STANDARD
};

static CRAFTER: MenuDef = MenuDef {
    own: &grid::<9>(26.0, 17.0, 3, SlotRule::Any),
    tail: &[special(134.0, 35.0, None, SlotRule::Display)],
    ..STANDARD
};

static GRINDSTONE: MenuDef = MenuDef {
    own: &[slot(49.0, 19.0), slot(49.0, 40.0), output(129.0, 34.0)],
    ..STANDARD
};

static ENCHANTMENT: MenuDef = MenuDef {
    own: &[
        special(15.0, 47.0, None, SlotRule::One),
        special(
            35.0,
            47.0,
            Some("container/slot/lapis_lazuli"),
            SlotRule::Only(&["lapis_lazuli"]),
        ),
    ],
    ..STANDARD
};

static LOOM: MenuDef = MenuDef {
    own: &[
        special(13.0, 26.0, Some("container/slot/banner"), SlotRule::Any),
        special(33.0, 26.0, Some("container/slot/dye"), SlotRule::Any),
        special(
            23.0,
            45.0,
            Some("container/slot/banner_pattern"),
            SlotRule::Any,
        ),
        output(143.0, 57.0),
    ],
    ..STANDARD
};

static STONECUTTER: MenuDef = MenuDef {
    own: &[slot(20.0, 33.0), output(143.0, 33.0)],
    ..STANDARD
};

static CARTOGRAPHY: MenuDef = MenuDef {
    own: &[slot(15.0, 15.0), slot(15.0, 52.0), output(145.0, 39.0)],
    ..STANDARD
};

static SMITHING: MenuDef = MenuDef {
    own: &[
        special(
            8.0,
            48.0,
            Some("container/slot/smithing_template_armor_trim"),
            SlotRule::Any,
        ),
        slot(26.0, 48.0),
        slot(44.0, 48.0),
        output(98.0, 48.0),
    ],
    ..STANDARD
};

static ANVIL: MenuDef = MenuDef {
    own: &[slot(27.0, 47.0), slot(76.0, 47.0), output(134.0, 47.0)],
    ..STANDARD
};

static BEACON: MenuDef = MenuDef {
    size: (230.0, 219.0),
    own: &[special(
        136.0,
        110.0,
        None,
        SlotRule::OneOnly(&BEACON_PAYMENT_ITEMS),
    )],
    inv: (36.0, 137.0),
    past_end: None,
    tail: &[],
};

static BREWING_STAND: MenuDef = MenuDef {
    own: &[
        special(
            56.0,
            51.0,
            Some("container/slot/potion"),
            SlotRule::OneOnly(&POTION_SLOT_ITEMS),
        ),
        special(
            79.0,
            58.0,
            Some("container/slot/potion"),
            SlotRule::OneOnly(&POTION_SLOT_ITEMS),
        ),
        special(
            102.0,
            51.0,
            Some("container/slot/potion"),
            SlotRule::OneOnly(&POTION_SLOT_ITEMS),
        ),
        slot(79.0, 17.0),
        special(
            17.0,
            17.0,
            Some("container/slot/brewing_fuel"),
            SlotRule::Only(&BREWING_FUEL),
        ),
    ],
    ..STANDARD
};

static MERCHANT: MenuDef = MenuDef {
    size: (276.0, INV_H),
    own: &[slot(136.0, 37.0), slot(162.0, 37.0), output(220.0, 37.0)],
    inv: (108.0, 84.0),
    past_end: None,
    tail: &[],
};

impl Layout {
    fn def(self) -> Option<&'static MenuDef> {
        Some(match self {
            Layout::PlayerMenu | Layout::Chest(_) | Layout::Horse(_) => return None,
            Layout::Crafting => &CRAFTING,
            Layout::Furnace => &FURNACE,
            Layout::Hopper => &HOPPER,
            Layout::ShulkerBox => &SHULKER_BOX,
            Layout::Dispenser => &DISPENSER,
            Layout::Crafter(_) => &CRAFTER,
            Layout::Grindstone => &GRINDSTONE,
            Layout::Enchantment => &ENCHANTMENT,
            Layout::Loom => &LOOM,
            Layout::Stonecutter => &STONECUTTER,
            Layout::Cartography => &CARTOGRAPHY,
            Layout::Smithing => &SMITHING,
            Layout::Anvil => &ANVIL,
            Layout::Beacon => &BEACON,
            Layout::BrewingStand => &BREWING_STAND,
            Layout::Merchant => &MERCHANT,
        })
    }

    pub fn size(self) -> (f32, f32) {
        if let Some(def) = self.def() {
            return def.size;
        }
        match self {
            Layout::Chest(rows) => (CONTAINER_W, 114.0 + rows as f32 * 18.0),
            _ => (INV_W, INV_H),
        }
    }

    pub fn slot_count(self) -> usize {
        if let Some(def) = self.def() {
            return def.slot_count();
        }
        match self {
            Layout::Chest(rows) => PLAYER_SLOTS + rows as usize * 9,
            Layout::Horse(columns) => PLAYER_SLOTS + 2 + columns as usize * 3,
            _ => MENU_SLOTS,
        }
    }

    pub fn slot_pos(self, i: usize) -> (f32, f32) {
        if let Some(def) = self.def() {
            return def.slot_pos(i);
        }
        match self {
            Layout::Horse(columns) => {
                let chest = columns as usize * 3;
                match i {
                    0 => (8.0, 18.0),
                    1 => (8.0, 36.0),
                    _ if i < 2 + chest => {
                        let k = i - 2;
                        (
                            80.0 + (k % columns as usize) as f32 * 18.0,
                            18.0 + (k / columns as usize) as f32 * 18.0,
                        )
                    }
                    _ => standard_inventory(i - 2 - chest, 8.0, 84.0),
                }
            }
            Layout::Chest(rows) => {
                let chest_slots = rows as usize * 9;
                if i < chest_slots {
                    return (8.0 + (i % 9) as f32 * 18.0, 18.0 + (i / 9) as f32 * 18.0);
                }
                standard_inventory(i - chest_slots, 8.0, 18.0 + rows as f32 * 18.0 + 13.0)
            }
            _ => match i {
                0 => (154.0, 28.0),
                1..=4 => {
                    let k = i - 1;
                    (98.0 + (k % 2) as f32 * 18.0, 18.0 + (k / 2) as f32 * 18.0)
                }
                5..=8 => (8.0, 8.0 + (i - 5) as f32 * 18.0),
                9..=44 => standard_inventory(i - 9, 8.0, 84.0),
                _ => (77.0, 62.0),
            },
        }
    }

    pub fn empty_icon(self, i: usize) -> Option<&'static str> {
        if let Some(def) = self.def() {
            return def.slot(i).and_then(|s| s.icon);
        }
        Some(match (self, i) {
            (Layout::PlayerMenu, 5) => "container/slot/helmet",
            (Layout::PlayerMenu, 6) => "container/slot/chestplate",
            (Layout::PlayerMenu, 7) => "container/slot/leggings",
            (Layout::PlayerMenu, 8) => "container/slot/boots",
            (Layout::PlayerMenu, OFFHAND_SLOT) => "container/slot/shield",
            (Layout::Horse(_), 0) => "container/slot/saddle",
            (Layout::Horse(_), 1) => "container/slot/horse_armor",
            _ => return None,
        })
    }

    pub fn may_place(self, slot: usize, item: &str) -> bool {
        if item.is_empty() || self.slot_disabled(slot) {
            return false;
        }
        if let Some(def) = self.def() {
            return def.rule(slot).may_place(item);
        }
        match self {
            Layout::PlayerMenu if slot == 0 => false,
            Layout::PlayerMenu if ARMOR_SLOTS.contains(&slot) => {
                armor_slot_for(item) == Some(8 - slot)
            }
            _ => true,
        }
    }

    fn is_output(self, slot: usize) -> bool {
        match self.def() {
            Some(def) => matches!(def.rule(slot), SlotRule::Output),
            None => self == Layout::PlayerMenu && slot == 0,
        }
    }

    pub fn may_pickup(self, slot: usize) -> bool {
        self.def()
            .is_none_or(|def| !matches!(def.rule(slot), SlotRule::Display))
    }

    pub fn slot_disabled(self, slot: usize) -> bool {
        matches!(self, Layout::Crafter(mask) if slot < 9 && mask >> slot & 1 == 1)
    }

    pub fn mode(self, gamemode: Gamemode) -> Mode {
        match (self, gamemode) {
            (Layout::PlayerMenu, Gamemode::Creative) => Mode::Local,
            _ => Mode::Protocol,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Protocol,
    Local,
}

#[derive(Default)]
pub struct SlotState {
    pub drag: Drag,
    pub last_click_slot: Option<usize>,
    pub cursor: Option<SlotStack>,
    cursor_base: SlotStack,
    cursor_age: u8,
    pub menu_preview: MenuPreview,
    bundle_hover: Option<(usize, i32)>,
    pub wheel_on_bundle: bool,
    bundle_click_pending: bool,
    stow_bundle_answer: bool,
    pub rest: Option<(f32, f32)>,
    pub hovered: Option<usize>,
    pub shift_drag_last: Option<usize>,
    #[cfg(feature = "mobile_ui")]
    pub touch_slots: Vec<[f32; 4]>,
    #[cfg(feature = "mobile_ui")]
    pub touch_lift: f32,
    #[cfg(feature = "mobile_ui")]
    pub tooltip_anchor: Option<(f32, f32)>,
}

impl SlotState {
    pub fn reset_for_screen_change(&mut self) {
        self.drag.clear();
        self.last_click_slot = None;
        self.cursor = None;
        self.cursor_age = 0;
        self.menu_preview = MenuPreview::default();
        self.bundle_hover = None;
        self.wheel_on_bundle = false;
        self.bundle_click_pending = false;
        self.rest = None;
        self.hovered = None;
        self.shift_drag_last = None;
    }

    pub fn stop_hovering(&mut self, slots: &[SlotStack]) -> Option<InvAction> {
        let (slot, wire_slot) = self.bundle_hover.take()?;
        slots.get(slot)?.bundle.as_ref()?;
        Some(InvAction::BundleSelect {
            slot: slot as u16,
            wire_slot,
            step: 0,
        })
    }

    pub fn land_bundle_click(
        &mut self,
        answer: CreativeAnswer,
        snap: &Snapshot,
        out: &mut Vec<InvAction>,
    ) {
        let pending = std::mem::take(&mut self.bundle_click_pending);
        if std::mem::take(&mut self.stow_bundle_answer) {
            if !answer.cursor.is_empty() {
                stow_creative_cursor(answer.cursor, &answer.slots, out);
            }
        } else if pending {
            self.set_cursor(answer.cursor, snap);
        }
    }

    pub fn stow_on_landing(&mut self) -> bool {
        self.stow_bundle_answer |= self.bundle_click_pending;
        self.bundle_click_pending
    }

    pub(crate) fn clicks_held(&self) -> bool {
        self.bundle_click_pending
    }

    pub(crate) fn note_bundle_click(&mut self, out: &[InvAction]) {
        if out
            .iter()
            .any(|a| matches!(a, InvAction::CreativeBundleClick { .. }))
        {
            self.bundle_click_pending = true;
            self.stow_bundle_answer = false;
        }
    }

    #[cfg(feature = "mobile_ui")]
    pub fn note_touch_slot(&mut self, x: f32, y: f32) {
        self.touch_slots
            .push([x - 1.0, y - 1.0, SLOT_PITCH, SLOT_PITCH]);
    }

    #[cfg(feature = "mobile_ui")]
    pub fn touch_slot_at(&self, m: bevy::math::Vec2) -> bool {
        let (mx, my) = (m.x, m.y + self.touch_lift);
        self.touch_slots
            .iter()
            .any(|&[x, y, w, h]| mx >= x && mx < x + w && my >= y && my < y + h)
    }

    pub fn take_cursor(&mut self) -> Option<SlotStack> {
        self.cursor.take().filter(|c| !c.is_empty())
    }

    pub fn cursor(&self, snap: &Snapshot) -> SlotStack {
        self.cursor.clone().unwrap_or_else(|| snap.carried.clone())
    }

    pub fn set_cursor(&mut self, cursor: SlotStack, snap: &Snapshot) {
        if cursor == snap.carried {
            self.cursor = None;
            return;
        }
        if self.cursor.as_ref() != Some(&cursor) {
            self.cursor_base = snap.carried.clone();
            self.cursor_age = 0;
        }
        self.cursor = Some(cursor);
    }

    fn retire_cursor(&mut self, snap: &Snapshot) {
        if self.cursor.is_none() {
            return;
        }
        self.cursor_age = self.cursor_age.saturating_add(1);
        if snap.carried != self.cursor_base || self.cursor_age >= COMMIT_MAX_FRAMES {
            self.cursor = None;
        }
    }

    pub fn display_cursor(&self, snap: &Snapshot) -> SlotStack {
        let mut cursor = self.cursor(snap);
        match self.drag.remainder {
            Some(0) => SlotStack::default(),
            Some(left) => {
                cursor.count = left;
                cursor
            }
            None => cursor,
        }
    }
}

#[derive(Default)]
pub struct Drag {
    pub kind: Option<DragKind>,
    pub slots: Vec<usize>,
    pub double: bool,
    pub remainder: Option<u8>,
    pub committed: bool,
    pub commit_carried: SlotStack,
    pub commit_age: u8,
}

const COMMIT_MAX_FRAMES: u8 = 40;

#[derive(Default)]
pub struct MenuPreview {
    slots: Option<Vec<SlotStack>>,
    base: Vec<SlotStack>,
    age: u8,
}

impl MenuPreview {
    fn set(&mut self, slots: Vec<SlotStack>, snap: &Snapshot) {
        self.base = (0..slots.len()).map(|i| snap.slot(i).clone()).collect();
        self.slots = Some(slots);
        self.age = 0;
    }

    fn slot(&self, i: usize) -> Option<&SlotStack> {
        self.slots.as_ref().and_then(|s| s.get(i))
    }
}

fn retire_menu_preview(preview: &mut MenuPreview, snap: &Snapshot, count: usize) {
    let Some(slots) = &preview.slots else { return };
    preview.age = preview.age.saturating_add(1);
    let landed = (0..count).all(|i| snap.slot(i) == &slots[i]);
    let moved = (0..count).any(|i| preview.base.get(i).is_some_and(|b| snap.slot(i) != b));
    if landed || moved || preview.age >= COMMIT_MAX_FRAMES {
        preview.slots = None;
    }
}

impl Drag {
    pub fn active(&self) -> bool {
        self.kind.is_some() && !self.committed
    }

    fn clear(&mut self) {
        self.kind = None;
        self.slots.clear();
        self.double = false;
        self.remainder = None;
        self.committed = false;
        self.commit_age = 0;
    }

    fn commit(&mut self, carried: SlotStack) {
        self.double = false;
        self.committed = true;
        self.commit_carried = carried;
        self.commit_age = 0;
    }

    fn recalculate_remainder(&mut self, layout: Layout, snap: &Snapshot, carried: &SlotStack) {
        let Some(kind) = self.kind else { return };
        if carried.is_empty() || self.slots.is_empty() {
            self.remainder = None;
            return;
        }
        let mut left = carried.count as i32;
        for &slot in &self.slots {
            let existing = snap.slot(slot).count;
            let cap = slot_capacity(layout, slot, carried.item);
            let taken = drag_slot_count(kind, self.slots.len(), carried, existing, cap);
            left -= i32::from(taken).saturating_sub(i32::from(existing)).max(0);
        }
        self.remainder = Some(left.max(0) as u8);
    }

    fn slot_preview(
        &self,
        layout: Layout,
        slot: usize,
        snap: &Snapshot,
        carried: &SlotStack,
    ) -> Option<(SlotStack, bool)> {
        let kind = self.kind?;
        if carried.is_empty() || !self.slots.contains(&slot) {
            return None;
        }
        let existing = snap.slot(slot).count;
        let cap = slot_capacity(layout, slot, carried.item);
        let want = kind
            .place_count(carried.count, self.slots.len())
            .saturating_add(existing);
        let mut preview = carried.clone();
        preview.count = want.min(cap);
        Some((preview, want > cap))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DragKind {
    Left,
    Right,
    Middle,
}

impl DragKind {
    fn azalea(self) -> QuickCraftKind {
        match self {
            DragKind::Left => QuickCraftKind::Left,
            DragKind::Right => QuickCraftKind::Right,
            DragKind::Middle => QuickCraftKind::Middle,
        }
    }

    fn place_count(self, carried: u8, slots: usize) -> u8 {
        match self {
            DragKind::Left => carried / slots.max(1) as u8,
            DragKind::Right => 1,
            DragKind::Middle => u8::MAX,
        }
    }
}

fn slot_capacity(layout: Layout, slot: usize, item: &str) -> u8 {
    let one_only = match layout.def() {
        Some(def) => def.rule(slot).one_only(),
        None => match layout {
            Layout::PlayerMenu => ARMOR_SLOTS.contains(&slot),
            Layout::Horse(_) => slot <= 1,
            _ => false,
        },
    };
    let container = if one_only { 1 } else { CONTAINER_MAX_STACK };
    container.min(item_max_stack(item))
}

fn drag_slot_count(kind: DragKind, slots: usize, carried: &SlotStack, existing: u8, cap: u8) -> u8 {
    kind.place_count(carried.count, slots)
        .saturating_add(existing)
        .min(cap)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SlotClick {
    Pickup { right: bool },
    QuickMove { right: bool },
    Swap { button: u8 },
    Clone,
    Throw { all: bool },
    PickupAll,
}

pub fn resolve_slot_clicks(
    input: &GuiInput,
    carried_empty: bool,
    creative: bool,
    slot_has_item: bool,
) -> Vec<SlotClick> {
    let mut out = Vec::new();
    if input.middle_click && creative && carried_empty {
        out.push(SlotClick::Clone);
    } else if carried_empty {
        for right in [false, true] {
            let pressed = if right {
                input.right_click
            } else {
                input.left_click
            };
            if pressed {
                out.push(if input.shift {
                    SlotClick::QuickMove { right }
                } else {
                    SlotClick::Pickup { right }
                });
            }
        }
    }
    if carried_empty {
        for (i, pressed) in input.hotbar_keys.iter().enumerate() {
            if *pressed {
                out.push(SlotClick::Swap { button: i as u8 });
            }
        }
        if input.drop_key && slot_has_item {
            out.push(SlotClick::Throw { all: input.ctrl });
        }
        if input.swap_key {
            out.push(SlotClick::Swap { button: 40 });
        }
    }
    out
}

pub fn takes_slot(op: &ClickOperation, slot: u16) -> bool {
    match op {
        ClickOperation::Pickup(PickupClick::Left { slot: s } | PickupClick::Right { slot: s }) => {
            *s == Some(slot)
        }
        ClickOperation::QuickMove(
            QuickMoveClick::Left { slot: s } | QuickMoveClick::Right { slot: s },
        ) => *s == slot,
        ClickOperation::Throw(ThrowClick::Single { slot: s } | ThrowClick::All { slot: s }) => {
            *s == slot
        }
        ClickOperation::Swap(swap) => swap.source_slot == slot,
        _ => false,
    }
}

pub fn click_operation(click: SlotClick, slot: usize) -> ClickOperation {
    let s = slot as u16;
    match click {
        SlotClick::Pickup { right: false } => PickupClick::Left { slot: Some(s) }.into(),
        SlotClick::Pickup { right: true } => PickupClick::Right { slot: Some(s) }.into(),
        SlotClick::QuickMove { right: false } => QuickMoveClick::Left { slot: s }.into(),
        SlotClick::QuickMove { right: true } => QuickMoveClick::Right { slot: s }.into(),
        SlotClick::Swap { button } => SwapClick {
            source_slot: s,
            target_slot: button,
        }
        .into(),
        SlotClick::Clone => ClickOperation::Clone(CloneClick { slot: s }),
        SlotClick::Throw { all: true } => ThrowClick::All { slot: s }.into(),
        SlotClick::Throw { all: false } => ThrowClick::Single { slot: s }.into(),
        SlotClick::PickupAll => PickupAllClick {
            slot: s,
            reversed: false,
        }
        .into(),
    }
}

pub fn emit_outside_click(
    mode: Mode,
    right: bool,
    cursor: &mut SlotStack,
    out: &mut Vec<InvAction>,
) {
    if cursor.is_empty() {
        return;
    }
    if mode == Mode::Protocol {
        out.push(InvAction::Click(if right {
            PickupClick::RightOutside.into()
        } else {
            PickupClick::LeftOutside.into()
        }));
        return;
    }
    let count = if right { 1 } else { cursor.count };
    let mut stack = cursor.clone();
    stack.count = count;
    out.push(InvAction::CreativeDrop {
        stack: stack.into(),
    });
    cursor.count -= count;
    if cursor.count == 0 {
        *cursor = SlotStack::default();
    }
}

pub fn stow_creative_cursor(mut cursor: SlotStack, slots: &[SlotStack], out: &mut Vec<InvAction>) {
    if slots.len() >= MENU_SLOTS {
        let max = item_max_stack(cursor.item);
        for i in HOTBAR_SLOTS.chain(INV_SLOTS) {
            let existing = &slots[i];
            if !MenuModel::same_item(&cursor, existing) || existing.count >= max {
                continue;
            }
            let moved = (max - existing.count).min(cursor.count);
            let mut merged = existing.clone();
            merged.count += moved;
            out.push(InvAction::CreativeSet {
                slot: i as u16,
                stack: merged.into(),
            });
            cursor.count -= moved;
            if cursor.count == 0 {
                return;
            }
        }
        if let Some(i) = HOTBAR_SLOTS.chain(INV_SLOTS).find(|i| slots[*i].is_empty()) {
            out.push(InvAction::CreativeSet {
                slot: i as u16,
                stack: cursor.into(),
            });
            return;
        }
    }
    out.push(InvAction::CreativeDrop {
        stack: cursor.into(),
    });
}

const BEACON_PAYMENT_ITEMS: [&str; 5] = [
    "netherite_ingot",
    "emerald",
    "diamond",
    "gold_ingot",
    "iron_ingot",
];

const BREWING_FUEL: [&str; 1] = ["blaze_powder"];

const POTION_SLOT_ITEMS: [&str; 4] = [
    "potion",
    "splash_potion",
    "lingering_potion",
    "glass_bottle",
];

const CONTAINER_MAX_STACK: u8 = 99;

const ARMOR_SLOTS: std::ops::Range<usize> = 5..9;
const INV_SLOTS: std::ops::Range<usize> = 9..36;
const HOTBAR_SLOTS: std::ops::Range<usize> = 36..45;
const OFFHAND_SLOT: usize = 45;

fn armor_slot_for(id: &str) -> Option<usize> {
    Some(match id {
        _ if id.ends_with("_boots") => 0,
        _ if id.ends_with("_leggings") => 1,
        _ if id.ends_with("_chestplate") || id == "elytra" => 2,
        _ if id.ends_with("_helmet") || id == "carved_pumpkin" || id.ends_with("_head") => 3,
        _ => return None,
    })
}

fn is_offhand_item(id: &str) -> bool {
    id == "shield"
}

fn item_max_stack(id: &str) -> u8 {
    crate::items::generated::item(id)
        .map(|d| d.max_stack)
        .unwrap_or(64)
}

pub struct MenuModel {
    pub slots: Vec<SlotStack>,
    pub cursor: SlotStack,
    layout: Layout,
    pub picker: bool,
}

impl MenuModel {
    pub fn from_snapshot(snap: &Snapshot, cursor: SlotStack) -> MenuModel {
        MenuModel::for_layout(Layout::PlayerMenu, snap, cursor)
    }

    pub fn for_layout(layout: Layout, snap: &Snapshot, cursor: SlotStack) -> MenuModel {
        MenuModel {
            slots: (0..layout.slot_count())
                .map(|i| snap.slot(i).clone())
                .collect(),
            cursor,
            layout,
            picker: false,
        }
    }

    fn is_bundle_click(&self, click: SlotClick, slot: usize) -> bool {
        let SlotClick::Pickup { right } = click else {
            return false;
        };
        self.cursor.bundle.is_some()
            || (self.slots[slot].bundle.is_some() && (right || !self.cursor.is_empty()))
    }

    pub(crate) fn unselect_bundle(&self, click: SlotClick, slot: usize, out: &mut Vec<InvAction>) {
        if matches!(click, SlotClick::QuickMove { .. } | SlotClick::Swap { .. })
            && self.slots[slot].bundle.is_some()
        {
            let offset = if self.picker && HOTBAR_SLOTS.contains(&slot) {
                9
            } else {
                0
            };
            out.push(InvAction::BundleSelect {
                slot: slot as u16,
                wire_slot: (slot + offset) as i32,
                step: 0,
            });
        }
    }

    fn slot_max(&self, slot: usize, stack: &SlotStack) -> u8 {
        slot_capacity(self.layout, slot, stack.item)
    }

    fn safe_insert(&mut self, slot: usize, take: u8) {
        if self.cursor.is_empty() {
            return;
        }
        let room = self
            .slot_max(slot, &self.cursor.clone())
            .saturating_sub(self.slots[slot].count);
        let moved = take.min(self.cursor.count).min(room);
        if moved == 0 {
            return;
        }
        if self.slots[slot].is_empty() {
            let mut placed = self.cursor.clone();
            placed.count = moved;
            self.slots[slot] = placed;
        } else {
            self.slots[slot].count += moved;
        }
        self.cursor.count -= moved;
        if self.cursor.count == 0 {
            self.cursor = SlotStack::default();
        }
    }

    fn take(&mut self, slot: usize, count: u8) -> SlotStack {
        let mut taken = self.slots[slot].clone();
        if taken.is_empty() || count == 0 {
            return SlotStack::default();
        }
        let count = count.min(taken.count);
        taken.count = count;
        self.slots[slot].count -= count;
        if self.slots[slot].count == 0 {
            self.slots[slot] = SlotStack::default();
        }
        taken
    }

    fn same_item(a: &SlotStack, b: &SlotStack) -> bool {
        !a.is_empty()
            && !b.is_empty()
            && a.item == b.item
            && a.extra.potion == b.extra.potion
            && a.raw == b.raw
    }

    pub fn pickup(&mut self, slot: usize, right: bool) {
        if !self.layout.may_pickup(slot) {
            return;
        }
        if self.layout.is_output(slot) {
            self.take_output(slot);
            return;
        }
        let clicked = self.slots[slot].clone();
        let may_place = self.cursor.is_empty() || self.layout.may_place(slot, self.cursor.item);
        if clicked.is_empty() {
            if !self.cursor.is_empty() && may_place {
                let take = if right { 1 } else { self.cursor.count };
                self.safe_insert(slot, take);
            }
        } else if self.cursor.is_empty() {
            let take = if right {
                clicked.count.div_ceil(2)
            } else {
                clicked.count
            };
            self.cursor = self.take(slot, take);
        } else if Self::same_item(&self.cursor, &clicked) && may_place {
            let take = if right { 1 } else { self.cursor.count };
            self.safe_insert(slot, take);
        } else if may_place && self.cursor.count <= self.slot_max(slot, &self.cursor.clone()) {
            std::mem::swap(&mut self.cursor, &mut self.slots[slot]);
        }
    }

    fn take_output(&mut self, slot: usize) {
        let result = self.slots[slot].clone();
        if result.is_empty() {
            return;
        }
        if self.cursor.is_empty() {
            self.cursor = result;
        } else if Self::same_item(&self.cursor, &result)
            && self.cursor.count + result.count <= item_max_stack(result.item)
        {
            self.cursor.count += result.count;
        } else {
            return;
        }
        self.slots[slot] = SlotStack::default();
    }

    pub fn pickup_all(&mut self, slot: usize) {
        if self.cursor.is_empty() {
            return;
        }
        if !self.slots[slot].is_empty() {
            return;
        }
        let max = item_max_stack(self.cursor.item);
        for pass in 0..2 {
            for i in 0..self.slots.len() {
                if self.cursor.count >= max {
                    return;
                }
                if !Self::same_item(&self.cursor, &self.slots[i]) {
                    continue;
                }
                if pass == 0 && self.slots[i].count >= item_max_stack(self.slots[i].item) {
                    continue;
                }
                let room = max - self.cursor.count;
                let moved = room.min(self.slots[i].count);
                self.cursor.count += moved;
                self.slots[i].count -= moved;
                if self.slots[i].count == 0 {
                    self.slots[i] = SlotStack::default();
                }
            }
        }
    }

    pub fn quick_craft(&mut self, kind: DragKind, slots: &[usize]) {
        if self.cursor.is_empty() || slots.is_empty() {
            return;
        }
        if slots.len() == 1 {
            self.pickup(slots[0], kind == DragKind::Right);
            return;
        }
        let carried = self.cursor.clone();
        let mut remaining = carried.count as i32;
        for &slot in slots {
            let existing = self.slots[slot].clone();
            if !existing.is_empty() && !Self::same_item(&carried, &existing) {
                continue;
            }
            let cap = self.slot_max(slot, &carried);
            let new_count = drag_slot_count(kind, slots.len(), &carried, existing.count, cap);
            if new_count <= existing.count {
                continue;
            }
            let mut placed = carried.clone();
            placed.count = new_count;
            self.slots[slot] = placed;
            remaining -= (new_count - existing.count) as i32;
        }
        if remaining <= 0 {
            self.cursor = SlotStack::default();
        } else {
            self.cursor.count = remaining as u8;
        }
    }

    pub fn quick_move(&mut self, slot: usize) {
        while self.quick_move_stack(slot) {}
    }

    fn quick_move_stack(&mut self, slot: usize) -> bool {
        let stack = self.slots[slot].clone();
        if stack.is_empty() {
            return false;
        }
        let armor = armor_slot_for(stack.item).map(|k| 8 - k);
        if slot < 9 {
            self.move_stack_to(slot, 9, 45, slot == 0)
        } else if let Some(pos) = armor
            && self.slots[pos].is_empty()
        {
            self.move_stack_to(slot, pos, pos + 1, false)
        } else if is_offhand_item(stack.item) && self.slots[OFFHAND_SLOT].is_empty() {
            self.move_stack_to(slot, OFFHAND_SLOT, OFFHAND_SLOT + 1, false)
        } else if INV_SLOTS.contains(&slot) {
            self.move_stack_to(slot, 36, 45, false)
        } else if HOTBAR_SLOTS.contains(&slot) {
            self.move_stack_to(slot, 9, 36, false)
        } else {
            self.move_stack_to(slot, 9, 45, false)
        }
    }

    fn move_stack_to(&mut self, from: usize, start: usize, end: usize, backwards: bool) -> bool {
        let mut changed = false;
        let order: Vec<usize> = if backwards {
            (start..end).rev().collect()
        } else {
            (start..end).collect()
        };

        if item_max_stack(&self.slots[from].item) > 1 {
            for &dest in &order {
                if dest == from || self.slots[from].is_empty() {
                    continue;
                }
                let src = self.slots[from].clone();
                if !Self::same_item(&src, &self.slots[dest]) {
                    continue;
                }
                let room = self
                    .slot_max(dest, &src)
                    .saturating_sub(self.slots[dest].count);
                let moved = room.min(src.count);
                if moved > 0 {
                    self.slots[dest].count += moved;
                    self.slots[from].count -= moved;
                    if self.slots[from].count == 0 {
                        self.slots[from] = SlotStack::default();
                    }
                    changed = true;
                }
            }
        }

        for &dest in &order {
            if dest == from || self.slots[from].is_empty() {
                continue;
            }
            if !self.slots[dest].is_empty() {
                continue;
            }
            let src = self.slots[from].clone();
            let moved = self.slot_max(dest, &src).min(src.count);
            if moved == 0 {
                continue;
            }
            let mut placed = src;
            placed.count = moved;
            self.slots[dest] = placed;
            self.slots[from].count -= moved;
            if self.slots[from].count == 0 {
                self.slots[from] = SlotStack::default();
            }
            changed = true;
        }
        changed
    }

    pub fn swap(&mut self, slot: usize, button: u8) {
        let target = match button {
            0..=8 => 36 + button as usize,
            40 => OFFHAND_SLOT,
            _ => return,
        };
        if target == slot {
            return;
        }
        let source = self.slots[target].clone();
        let clicked = self.slots[slot].clone();
        if source.is_empty() && clicked.is_empty() {
            return;
        }
        if source.is_empty() {
            self.slots[target] = clicked;
            self.slots[slot] = SlotStack::default();
            return;
        }
        if !self.layout.may_place(slot, source.item) {
            return;
        }
        let max = self.slot_max(slot, &source);
        if source.count > max {
            if clicked.is_empty() {
                let moved = self.take(target, max);
                self.slots[slot] = moved;
            }
            return;
        }
        self.slots[target] = clicked;
        self.slots[slot] = source;
    }

    pub fn clone_slot(&mut self, slot: usize) {
        if !self.cursor.is_empty() || self.slots[slot].is_empty() {
            return;
        }
        let mut copy = self.slots[slot].clone();
        copy.count = item_max_stack(copy.item);
        self.cursor = copy;
    }

    pub fn throw(&mut self, slot: usize, all: bool) -> SlotStack {
        if !self.cursor.is_empty() {
            return SlotStack::default();
        }
        let count = if all { self.slots[slot].count } else { 1 };
        self.take(slot, count)
    }

    pub fn emit_creative_sets(&self, snap: &Snapshot, out: &mut Vec<InvAction>) {
        for i in 1..MENU_SLOTS {
            if self.slots[i] != *snap.slot(i) {
                out.push(InvAction::CreativeSet {
                    slot: i as u16,
                    stack: self.slots[i].clone().into(),
                });
            }
        }
    }
}

fn crafter_toggle(
    click: SlotClick,
    slot: usize,
    snap: &Snapshot,
    menu: &mut MenuModel,
    out: &mut Vec<InvAction>,
) {
    let Layout::Crafter(mask) = menu.layout else {
        return;
    };
    if slot >= 9 || !menu.slots[slot].is_empty() || snap.gamemode == Gamemode::Spectator {
        return;
    }
    let disabled = menu.layout.slot_disabled(slot);
    let enabled = match click {
        SlotClick::Pickup { .. } if disabled => true,
        SlotClick::Pickup { .. } if menu.cursor.is_empty() => false,
        SlotClick::Swap { button } if disabled => {
            let item = match button {
                0..=8 => snap.hotbar(button as usize),
                40 => snap.offhand(),
                _ => return,
            };
            if item.is_empty() {
                return;
            }
            true
        }
        _ => return,
    };
    out.push(InvAction::SlotStateChanged {
        slot: slot as u8,
        enabled,
    });
    let bit = 1 << slot;
    menu.layout = Layout::Crafter(if enabled { mask & !bit } else { mask | bit });
}

fn predicts(mode: Mode, layout: Layout, click: SlotClick, menu: &MenuModel, slot: usize) -> bool {
    !menu.is_bundle_click(click, slot)
        && (mode == Mode::Local
            || layout == Layout::PlayerMenu
            || matches!(click, SlotClick::Pickup { .. }))
}

pub fn apply_click(
    mode: Mode,
    layout: Layout,
    click: SlotClick,
    slot: usize,
    menu: &mut MenuModel,
    out: &mut Vec<InvAction>,
) {
    menu.unselect_bundle(click, slot, out);
    if mode == Mode::Protocol {
        out.push(InvAction::Click(click_operation(click, slot)));
    } else if let SlotClick::Pickup { right } = click
        && menu.is_bundle_click(click, slot)
    {
        out.push(InvAction::CreativeBundleClick {
            slot: slot as u16,
            right,
            cursor: menu.cursor.clone().into(),
        });
    }
    if !predicts(mode, layout, click, menu, slot) {
        return;
    }
    match click {
        SlotClick::Pickup { right } => menu.pickup(slot, right),
        SlotClick::QuickMove { .. } => menu.quick_move(slot),
        SlotClick::Swap { button } => menu.swap(slot, button),
        SlotClick::Clone => menu.clone_slot(slot),
        SlotClick::PickupAll => menu.pickup_all(slot),
        SlotClick::Throw { all } => {
            let dropped = menu.throw(slot, all);
            if mode == Mode::Local && !dropped.is_empty() {
                out.push(InvAction::CreativeDrop {
                    stack: dropped.into(),
                });
            }
        }
    }
}

pub fn slot_clicks(
    input: &GuiInput,
    mode: Mode,
    layout: Layout,
    slot: usize,
    snap: &Snapshot,
    cursor: &SlotStack,
    out: &mut Vec<InvAction>,
) -> (SlotStack, Option<Vec<SlotStack>>) {
    let mut clicks = resolve_slot_clicks(
        input,
        cursor.is_empty(),
        snap.is_creative(),
        !snap.slot(slot).is_empty(),
    );
    if !crate::modules::inventory_tweaks::may_drop(snap.slot(slot).item) {
        clicks.retain(|c| !matches!(c, SlotClick::Throw { .. }));
    }
    if clicks.is_empty() {
        return (cursor.clone(), None);
    }
    let mut menu = MenuModel::for_layout(layout, snap, cursor.clone());
    let predicted = clicks
        .iter()
        .all(|c| predicts(mode, layout, *c, &menu, slot));
    for click in clicks {
        crafter_toggle(click, slot, snap, &mut menu, out);
        apply_click(mode, layout, click, slot, &mut menu, out);
    }
    match mode {
        Mode::Local => {
            menu.emit_creative_sets(snap, out);
            (menu.cursor, None)
        }
        Mode::Protocol if predicted => (menu.cursor, Some(menu.slots)),
        Mode::Protocol => (cursor.clone(), None),
    }
}

pub fn panel(
    p: &mut Painter,
    layout: Layout,
    origin: (f32, f32),
    ctx: &ScreenCtx,
    snap: &Snapshot,
    state: &mut SlotState,
    out: &mut Vec<InvAction>,
) -> Option<SlotStack> {
    let (left, top) = origin;
    let mode = layout.mode(snap.gamemode);
    let count = snap.menu_slots.len().min(layout.slot_count());
    let hovered_index = (0..count).find(|i| {
        let (sx, sy) = layout.slot_pos(*i);
        ctx.hovering(left + sx - 1.0, top + sy - 1.0, SLOT_PITCH, SLOT_PITCH)
    });
    #[cfg(feature = "mobile_ui")]
    let hovered_index = hovered_index.or_else(|| {
        let at = (0..count).map(|i| {
            let (sx, sy) = layout.slot_pos(i);
            (i, (left + sx, top + sy))
        });
        nearest_slot(ctx, at)
    });
    state.hovered = hovered_index;
    if let Some(i) = hovered_index {
        let (sx, sy) = layout.slot_pos(i);
        state.rest = Some((left + sx, top + sy));
        #[cfg(feature = "mobile_ui")]
        {
            state.tooltip_anchor = state.rest;
        }
    }
    bundle_mouse(
        ctx.input,
        snap,
        hovered_index.map(|i| (i, i as i32)),
        state,
        out,
    );

    retire_committed_drag(&mut state.drag, snap);
    retire_menu_preview(&mut state.menu_preview, snap, count);
    if mode == Mode::Protocol {
        state.retire_cursor(snap);
    }

    let mut cursor = state.cursor(snap);

    let click_slot = hovered_index.filter(|_| !state.clicks_held());
    let drag_consumed_click = drag_step(ctx, snap, layout, click_slot, state, &mut cursor, out);

    if let Some(i) = hovered_index
        && layout.may_pickup(i)
    {
        let (sx, sy) = layout.slot_pos(i);
        p.slot_highlight_back(left + sx, top + sy);
    }

    for i in 0..count {
        let (sx, sy) = layout.slot_pos(i);
        #[cfg(feature = "mobile_ui")]
        state.note_touch_slot(left + sx, top + sy);
        draw_menu_slot(
            p,
            layout,
            i,
            snap,
            &state.drag,
            &cursor,
            state.menu_preview.slot(i),
            (left + sx, top + sy),
        );
    }

    let mut hovered = None;

    if let Some(i) = hovered_index {
        let (sx, sy) = layout.slot_pos(i);
        if layout.may_pickup(i) {
            p.slot_highlight_front(left + sx, top + sy);
        }
        let stack = snap.slot(i);
        if !stack.is_empty() {
            hovered = Some(stack.clone());
        }
        if !drag_consumed_click && click_slot.is_some() {
            let (new_cursor, preview) = slot_clicks(ctx.input, mode, layout, i, snap, &cursor, out);
            cursor = new_cursor;
            if let Some(slots) = preview {
                state.menu_preview.set(slots, snap);
            }
        }
    }
    shift_drag(ctx, snap, layout, mode, click_slot, state, &mut cursor, out);

    let (w, h) = layout.size();
    let outside = !ctx.hovering(
        left - THROW_MARGIN,
        top - THROW_MARGIN,
        w + 2.0 * THROW_MARGIN,
        h + 2.0 * THROW_MARGIN,
    );
    if outside
        && !drag_consumed_click
        && !state.clicks_held()
        && crate::modules::inventory_tweaks::may_drop(cursor.item)
    {
        for right in [false, true] {
            let released = if right {
                ctx.input.right_release
            } else {
                ctx.input.left_release
            };
            if released {
                emit_outside_click(mode, right, &mut cursor, out);
            }
        }
    }

    #[cfg(feature = "mobile_ui")]
    {
        if !outside {
            touch_release_place(
                ctx,
                snap,
                layout,
                mode,
                hovered_index,
                drag_consumed_click,
                state,
                &mut cursor,
                out,
            );
        }
        let target = if outside {
            DropTarget::World
        } else if let Some(i) = hovered_index {
            let (sx, sy) = layout.slot_pos(i);
            DropTarget::Slot((left + sx, top + sy), layout.may_place(i, cursor.item))
        } else {
            DropTarget::None
        };
        draw_drop_feedback(p, ctx, target, &cursor);
    }

    state.note_bundle_click(out);
    state.set_cursor(cursor, snap);
    hovered
}

#[allow(clippy::too_many_arguments)]
fn shift_drag(
    ctx: &ScreenCtx,
    snap: &Snapshot,
    layout: Layout,
    mode: Mode,
    slot: Option<usize>,
    state: &mut SlotState,
    cursor: &mut SlotStack,
    out: &mut Vec<InvAction>,
) {
    let input = ctx.input;
    if !input.left_down || !input.shift {
        state.shift_drag_last = None;
        return;
    }
    let Some(i) = slot else {
        return;
    };
    if state.shift_drag_last == Some(i) {
        return;
    }
    state.shift_drag_last = Some(i);
    if input.left_click
        || mode != Mode::Protocol
        || !cursor.is_empty()
        || snap.slot(i).is_empty()
        || !layout.may_pickup(i)
        || !crate::modules::inventory_tweaks::shift_drag()
    {
        return;
    }
    let click = GuiInput {
        left_click: true,
        right_click: false,
        middle_click: false,
        double_click: false,
        hotbar_keys: [false; 9],
        drop_key: false,
        swap_key: false,
        ..input.clone()
    };
    let (new_cursor, preview) = slot_clicks(&click, mode, layout, i, snap, cursor, out);
    *cursor = new_cursor;
    if let Some(slots) = preview {
        state.menu_preview.set(slots, snap);
    }
}

pub(crate) fn bundle_mouse(
    input: &GuiInput,
    snap: &Snapshot,
    hovered: Option<(usize, i32)>,
    state: &mut SlotState,
    out: &mut Vec<InvAction>,
) {
    use azalea_inventory::bundle::number_of_items_to_show;

    if state.bundle_hover != hovered {
        out.extend(state.stop_hovering(&snap.menu_slots));
        state.bundle_hover = hovered;
    }
    let bundle = hovered.and_then(|(slot, _)| snap.slot(slot).bundle.as_ref());
    state.wheel_on_bundle = bundle.is_some_and(|b| number_of_items_to_show(b.items.len()) > 0);
    let wheel = if input.scroll != 0.0 {
        input.scroll
    } else {
        -input.scroll_x
    };
    if state.wheel_on_bundle
        && wheel != 0.0
        && let Some((slot, wire_slot)) = hovered
    {
        out.push(InvAction::BundleSelect {
            slot: slot as u16,
            wire_slot,
            step: wheel.signum() as i8,
        });
    }
}

#[cfg(feature = "mobile_ui")]
const SNAP_REACH: f32 = SLOT_PITCH / 2.0 + 4.0;

#[cfg(feature = "mobile_ui")]
pub(crate) fn nearest_slot(
    ctx: &ScreenCtx,
    slots: impl Iterator<Item = (usize, (f32, f32))>,
) -> Option<usize> {
    let m = ctx.mouse()?;
    slots
        .map(|(i, (x, y))| {
            let (dx, dy) = ((m.x - x - 8.0).abs(), (m.y - y - 8.0).abs());
            (i, dx.max(dy))
        })
        .filter(|(_, d)| *d <= SNAP_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(feature = "mobile_ui")]
pub(crate) const THROW_MARGIN: f32 = SLOT_PITCH / 2.0;
#[cfg(not(feature = "mobile_ui"))]
pub(crate) const THROW_MARGIN: f32 = 0.0;

fn retire_committed_drag(drag: &mut Drag, snap: &Snapshot) {
    if !drag.committed {
        return;
    }
    drag.commit_age = drag.commit_age.saturating_add(1);
    if snap.carried != drag.commit_carried || drag.commit_age >= COMMIT_MAX_FRAMES {
        drag.clear();
    }
}

pub(crate) fn drag_step(
    ctx: &ScreenCtx,
    snap: &Snapshot,
    layout: Layout,
    hovered: Option<usize>,
    state: &mut SlotState,
    cursor: &mut SlotStack,
    out: &mut Vec<InvAction>,
) -> bool {
    let input = ctx.input;
    let mode = layout.mode(snap.gamemode);
    let mut consumed = false;

    if !state.drag.active()
        && !cursor.is_empty()
        && let Some(slot) = hovered
    {
        let kind = if input.left_click {
            Some(DragKind::Left)
        } else if input.right_click {
            Some(DragKind::Right)
        } else if input.middle_click && snap.is_creative() {
            Some(DragKind::Middle)
        } else {
            None
        };
        if let Some(kind) = kind {
            consumed = true;
            state.drag.clear();
            state.drag.kind = Some(kind);
            state.drag.double =
                kind == DragKind::Left && input.double_click && state.last_click_slot == Some(slot);
        }
    }
    if input.left_click || input.right_click {
        state.last_click_slot = hovered;
    }

    #[cfg(feature = "mobile_ui")]
    if state.drag.active()
        && state.drag.kind == Some(DragKind::Left)
        && state.drag.slots.first().copied() != hovered
    {
        state.drag.slots.clear();
        state.drag.remainder = None;
    }
    if state.drag.active()
        && let Some(slot) = hovered
        && !state.drag.slots.contains(&slot)
    {
        let kind = state.drag.kind.expect("checked active");
        let room = kind == DragKind::Middle || (cursor.count as usize) > state.drag.slots.len();
        let target = snap.slot(slot);
        let replaceable = target.is_empty()
            || (MenuModel::same_item(target, cursor)
                && target.count < slot_capacity(layout, slot, cursor.item));
        if room && replaceable && layout.may_place(slot, cursor.item) {
            state.drag.slots.push(slot);
            state.drag.recalculate_remainder(layout, snap, cursor);
        }
    }

    let aborted = match state.drag.kind {
        Some(DragKind::Left) => input.right_click,
        Some(DragKind::Right) => input.left_click,
        Some(DragKind::Middle) => input.left_click || input.right_click,
        None => false,
    };
    if aborted {
        state.drag.clear();
        return consumed;
    }

    if !state.drag.active() {
        return consumed;
    }
    let released = match state.drag.kind {
        Some(DragKind::Left) => !input.left_down,
        Some(DragKind::Right) => !input.right_down,
        Some(DragKind::Middle) => !input.middle_down,
        None => return consumed,
    };
    if !released {
        return consumed;
    }

    let kind = state.drag.kind.expect("checked active");
    let slots = state.drag.slots.clone();
    let double = state.drag.double;
    match mode {
        Mode::Local => state.drag.clear(),
        Mode::Protocol => state.drag.commit(snap.carried.clone()),
    }

    if double && let Some(&slot) = slots.first() {
        *cursor = apply_one(
            mode,
            layout,
            SlotClick::PickupAll,
            slot,
            snap,
            cursor,
            state,
            out,
        );
        return true;
    }

    if cursor.is_empty() {
        return consumed;
    }
    if slots.len() < 2 {
        if kind == DragKind::Middle {
            return true;
        }
        let click = SlotClick::Pickup {
            right: kind == DragKind::Right,
        };
        if let Some(slot) = slots.first().copied().or(hovered) {
            *cursor = apply_one(mode, layout, click, slot, snap, cursor, state, out);
        }
        return true;
    }

    match mode {
        Mode::Protocol => {
            let az = kind.azalea();
            let mut push = |status| {
                out.push(InvAction::Click(ClickOperation::QuickCraft(
                    QuickCraftClick {
                        kind: az.clone(),
                        status,
                    },
                )));
            };
            push(QuickCraftStatus::Start);
            for &slot in &slots {
                push(QuickCraftStatus::Add { slot: slot as u16 });
            }
            push(QuickCraftStatus::End);
        }
        Mode::Local => {
            let mut menu = MenuModel::from_snapshot(snap, cursor.clone());
            menu.quick_craft(kind, &slots);
            menu.emit_creative_sets(snap, out);
            *cursor = menu.cursor;
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
fn apply_one(
    mode: Mode,
    layout: Layout,
    click: SlotClick,
    slot: usize,
    snap: &Snapshot,
    cursor: &SlotStack,
    state: &mut SlotState,
    out: &mut Vec<InvAction>,
) -> SlotStack {
    let mut menu = MenuModel::for_layout(layout, snap, cursor.clone());
    crafter_toggle(click, slot, snap, &mut menu, out);
    let predicted = predicts(mode, layout, click, &menu, slot);
    apply_click(mode, layout, click, slot, &mut menu, out);
    match mode {
        Mode::Local => {
            menu.emit_creative_sets(snap, out);
            menu.cursor
        }
        Mode::Protocol if predicted => {
            state.drag.clear();
            state.menu_preview.set(menu.slots, snap);
            menu.cursor
        }
        Mode::Protocol => cursor.clone(),
    }
}

#[cfg(feature = "mobile_ui")]
const DROP_OK: u32 = 0xFF55_FF55;
#[cfg(feature = "mobile_ui")]
const DROP_BACK: u32 = 0xFFFF_5555;
#[cfg(feature = "mobile_ui")]
const DROP_WORLD: u32 = 0xFFFF_AA00;

#[cfg(feature = "mobile_ui")]
#[allow(clippy::too_many_arguments)]
pub(crate) fn touch_release_place(
    ctx: &ScreenCtx,
    snap: &Snapshot,
    layout: Layout,
    mode: Mode,
    hovered: Option<usize>,
    drag_consumed: bool,
    state: &mut SlotState,
    cursor: &mut SlotStack,
    out: &mut Vec<InvAction>,
) -> bool {
    let released = ctx.input.left_release || ctx.input.right_release;
    if drag_consumed || !released || cursor.is_empty() || state.drag.active() || state.clicks_held()
    {
        return false;
    }
    let origin = state.last_click_slot;
    let target = match hovered {
        Some(slot) if Some(slot) == origin => return false,
        Some(slot) if layout.may_place(slot, cursor.item) => Some(slot),
        _ => origin,
    };
    let Some(target) = target else {
        return false;
    };
    *cursor = apply_one(
        mode,
        layout,
        SlotClick::Pickup { right: false },
        target,
        snap,
        cursor,
        state,
        out,
    );
    true
}

#[cfg(feature = "mobile_ui")]
#[derive(Clone, Copy)]
pub(crate) enum DropTarget {
    Slot((f32, f32), bool),
    World,
    Destroy,
    None,
}

#[cfg(feature = "mobile_ui")]
pub(crate) fn draw_drop_feedback(
    p: &mut Painter,
    ctx: &ScreenCtx,
    target: DropTarget,
    cursor: &SlotStack,
) {
    if cursor.is_empty() || !ctx.input.left_down {
        return;
    }
    let (x, y, w, h, colour) = match target {
        DropTarget::Slot((sx, sy), ok) => (
            sx - 1.0,
            sy - 1.0,
            SLOT_PITCH,
            SLOT_PITCH,
            if ok { DROP_OK } else { DROP_BACK },
        ),
        DropTarget::World | DropTarget::Destroy => {
            let Some(m) = ctx.mouse() else { return };
            let colour = match target {
                DropTarget::World => DROP_WORLD,
                _ => DROP_BACK,
            };
            (m.x - 9.0, m.y - 9.0, 18.0, 18.0, colour)
        }
        DropTarget::None => return,
    };
    p.outline(x, y, w, h, colour);
}

pub fn draw_menu_slot(
    p: &mut Painter,
    layout: Layout,
    i: usize,
    snap: &Snapshot,
    drag: &Drag,
    cursor: &SlotStack,
    menu_preview: Option<&SlotStack>,
    at: (f32, f32),
) {
    let (x, y) = at;
    match drag.slot_preview(layout, i, snap, cursor) {
        Some((preview, capped)) => {
            let color = if capped { CAPPED_COUNT_COLOR } else { 0xFFFFFF };
            p.stack_icon(&preview, x, y);
            p.item_decorations_colored(x, y, preview.count, 0, 0, color);
        }
        None => draw_slot(
            p,
            layout,
            i,
            menu_preview.unwrap_or_else(|| snap.slot(i)),
            x,
            y,
        ),
    }
}

pub fn draw_slot(p: &mut Painter, layout: Layout, i: usize, stack: &SlotStack, x: f32, y: f32) {
    if stack.is_empty() {
        if layout.slot_disabled(i) {
            p.sprite(
                "container/crafter/disabled_slot",
                x - 1.0,
                y - 1.0,
                18.0,
                18.0,
            );
        } else if let Some(sprite) = layout.empty_icon(i) {
            p.sprite(sprite, x, y, ITEM_SIZE, ITEM_SIZE);
        }
        return;
    }
    draw_stack(p, stack, x, y);
}

pub fn draw_stack(p: &mut Painter, stack: &SlotStack, x: f32, y: f32) {
    draw_stack_held(p, stack, x, y, None, None, 0.0);
}

pub fn draw_stack_held(
    p: &mut Painter,
    stack: &SlotStack,
    x: f32,
    y: f32,
    use_ticks: Option<f32>,
    hand: Option<bool>,
    pop: f32,
) {
    if stack.is_empty() {
        return;
    }
    let use_ = crate::items::dispatch::ItemUse {
        using: use_ticks.is_some(),
        use_ticks: use_ticks.unwrap_or(0.0),
        use_max: if use_ticks.is_some() {
            p.item_use_max
        } else {
            0
        },
        fishing_cast: hand.is_some_and(|offhand| p.fishing_cast[usize::from(offhand)]),
        selected: hand == Some(false),
        owner: p.owner_at(x, y),
        ..stack.item_use()
    };
    if pop > 0.0 {
        let squeeze = 1.0 + pop / f32::from(crate::client::hotbar_pop::POP_TIME);
        p.squashed(
            x + 8.0,
            y + 12.0,
            1.0 / squeeze,
            (squeeze + 1.0) / 2.0,
            |p| {
                p.stack_icon_as(stack, x, y, use_);
            },
        );
    } else {
        p.stack_icon_as(stack, x, y, use_);
    }
    if let Some(bundle) = &stack.bundle
        && let Some((width, color)) =
            azalea_inventory::bundle::bar(azalea_inventory::bundle::weight_safe(bundle.weight))
    {
        p.item_bar(x, y, f32::from(width), color);
    }
    p.item_decorations(x, y, stack.count, stack.damage, stack.max_damage);
    p.item_cooldown(x, y, stack.cooldown);
}

#[cfg(test)]
mod tests;
