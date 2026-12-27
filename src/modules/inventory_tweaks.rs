use std::cmp::Ordering;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::inventory::ContainerClickEvent;
use azalea_inventory::components::Damage;
use azalea_inventory::operations::{ClickOperation, PickupClick, QuickMoveClick, ThrowClick};
use azalea_inventory::{ItemStack, ItemStackData, Menu};
use azalea_registry::builtin::ItemKind;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::list::BitList;
use super::registry::{Id, inventory_tweaks as setting, options};
use super::{Edge, MS_PER_TICK, Phase, items, roll, store};
use crate::gui::container::window_origin;
use crate::gui::keybinds::Bound;
use crate::gui::overlay_mask::{self, Rect};
use crate::gui::painter::Painter;
use crate::gui::render::GuiInput;
use crate::gui::slots::Layout;
use crate::gui::widgets::{Button, WIDGET_HEIGHT};
use crate::gui::{GuiState, Screen, ScreenCtx, Snapshot};
use crate::lang::tr;
use crate::session::{ContainerKind, Gamemode, SharedMutex};
use crate::util::identifier::item_path;

options! {
    pub enum AutoMove {
        Off = "Off",
        Steal = "Steal",
        Store = "Store",
    }
}

options! {
    pub enum ItemFilter {
        All = "All",
        Only = "Only listed",
        Except = "All but listed",
    }
}

static EDGE: Edge = Edge::new(Id::InventoryTweaks);

static OVERRIDE: AtomicBool = AtomicBool::new(false);

static SORT_PRESSED: AtomicBool = AtomicBool::new(false);

const BUTTON_W: f32 = 50.0;
const GAP: f32 = 2.0;

const MAX_MOVES_PER_TICK: u16 = 64;
const MAX_MOVES: u16 = 512;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Request {
    Steal,
    Store,
    Sort(Part),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Container,
    Player,
}

#[derive(Default)]
pub struct SessionTweaks {
    request: Option<Request>,
    job: Option<Job>,
    auto_for: i32,
}

#[derive(Clone, Copy)]
struct Job {
    window: i32,
    what: Request,
    wait_ms: f32,
    moves: u16,
}

fn push(shared: &SharedMutex, request: Request) {
    shared.lock().unwrap().session.inventory_tweaks.request = Some(request);
}

fn on() -> bool {
    store().enabled(Id::InventoryTweaks)
}

pub fn may_drop(item: &str) -> bool {
    item.is_empty() || !on() || OVERRIDE.load(Relaxed) || !items::in_list(&items::NO_DROP, item)
}

pub fn guards_frames(kind: ItemKind) -> bool {
    on() && store().flag(setting::NO_DROP_FRAMES) && !may_drop(item_path(kind))
}

pub fn shift_drag() -> bool {
    on() && store().flag(setting::SHIFT_DRAG)
}

pub fn uncapped_bundles() -> bool {
    on() && store().flag(setting::UNCAP_BUNDLE)
}

pub fn poll_keys(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    let held = on()
        && match store().key(setting::NO_DROP_OVERRIDE) {
            Bound::Unbound => false,
            Bound::Key(code) => keys.pressed(code),
            Bound::Mouse(button) => buttons.pressed(button),
        };
    OVERRIDE.store(held, Relaxed);
    let sort = on()
        && match store().key(setting::SORT_KEY) {
            Bound::Unbound => false,
            Bound::Key(code) => keys.just_pressed(code),
            Bound::Mouse(button) => buttons.just_pressed(button),
        };
    SORT_PRESSED.store(sort, Relaxed);
}

#[derive(Default)]
pub struct Overlay {
    press: bool,
}

#[derive(Clone, Copy)]
struct View {
    layout: Layout,
    container: usize,
}

impl View {
    fn of(screen: Screen) -> Option<View> {
        match screen {
            Screen::Container(ContainerKind::Chest(rows)) => Some(View {
                layout: Layout::Chest(rows),
                container: rows as usize * 9,
            }),
            Screen::Container(ContainerKind::ShulkerBox) => Some(View {
                layout: Layout::ShulkerBox,
                container: 27,
            }),
            Screen::Inventory => Some(View {
                layout: Layout::PlayerMenu,
                container: 0,
            }),
            _ => None,
        }
    }

    fn part(self, i: usize) -> Option<Part> {
        if self.container == 0 {
            return (9..36).contains(&i).then_some(Part::Player);
        }
        if i < self.container {
            Some(Part::Container)
        } else if i < self.container + 27 {
            Some(Part::Player)
        } else {
            None
        }
    }

    fn buttons(self, ctx: &ScreenCtx) -> Option<[Rect; 3]> {
        if self.container == 0 {
            return None;
        }
        let (left, top) = window_origin(self.layout, ctx);
        let (w, _) = self.layout.size();
        let h = WIDGET_HEIGHT;
        Some(if top >= h + GAP {
            let y = top - h - GAP;
            [0.0, 1.0, 2.0].map(|i: f32| (left + i * (BUTTON_W + GAP), y, BUTTON_W, h))
        } else {
            let x = left + w + GAP;
            [0.0, 1.0, 2.0].map(|i: f32| (x, top + i * (h + GAP), BUTTON_W, h))
        })
    }
}

pub fn mask(
    state: &mut GuiState,
    ctx: &ScreenCtx,
    snap: &Snapshot,
    shared: &SharedMutex,
) -> Option<GuiInput> {
    let s = store();
    let sort_key = SORT_PRESSED.swap(false, Relaxed);
    let view = if s.enabled(Id::InventoryTweaks) {
        View::of(state.screen)
    } else {
        None
    };
    let Some(view) = view else {
        state.inventory_tweaks.press = false;
        return None;
    };
    let input = ctx.input;

    let sort = if input.middle_click && s.flag(setting::SORT) && !snap.is_creative() {
        state.slots.hovered.and_then(|i| view.part(i))
    } else {
        None
    };
    if let Some(part) = sort {
        push(shared, Request::Sort(part));
    } else if sort_key && !typing(state) {
        let whole = if view.container == 0 {
            Part::Player
        } else {
            Part::Container
        };
        let part = state
            .slots
            .hovered
            .and_then(|i| view.part(i))
            .unwrap_or(whole);
        push(shared, Request::Sort(part));
    }
    let sort = sort.is_some();

    let rects = if s.flag(setting::BUTTONS) {
        view.buttons(ctx)
    } else {
        None
    };
    let rects: &[Rect] = match &rects {
        Some(r) => r,
        None => &[],
    };
    let hit = overlay_mask::hit(&mut state.inventory_tweaks.press, input, rects);
    if !sort && !hit.over && !hit.held {
        return None;
    }
    let mut masked = input.clone();
    overlay_mask::strip(&mut masked, hit, hit.over, state.slots.drag.active());
    if sort {
        masked.middle_click = false;
    }
    Some(masked)
}

fn typing(state: &GuiState) -> bool {
    #[cfg(feature = "ui_utils")]
    if state.ui_utils.holds_keyboard() {
        return true;
    }
    state.screen == Screen::Inventory && state.recipe_book.search_focused()
}

pub fn draw(p: &mut Painter, screen: Screen, ctx: &ScreenCtx, shared: &SharedMutex) {
    let s = store();
    if !s.enabled(Id::InventoryTweaks) || !s.flag(setting::BUTTONS) {
        return;
    }
    let Some([steal, store_rect, sort]) = View::of(screen).and_then(|v| v.buttons(ctx)) else {
        return;
    };
    let steal_label = tr!("modmsg.inventory_tweaks.steal");
    let store_label = tr!("modmsg.inventory_tweaks.store");
    let sort_label = tr!("modmsg.inventory_tweaks.sort");
    for ((x, y, w, h), label, request) in [
        (steal, steal_label, Request::Steal),
        (store_rect, store_label, Request::Store),
        (sort, sort_label, Request::Sort(Part::Container)),
    ] {
        if Button::new(x, y, w, h, label).draw(p, ctx) {
            push(shared, request);
        }
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            shared.lock().unwrap().session.inventory_tweaks = SessionTweaks::default();
            return;
        }
        Phase::Started | Phase::Running => {}
    }

    auto_drop(bot, shared);

    let (request, mut job, mut auto_for) = {
        let mut guard = shared.lock().unwrap();
        let t = &mut guard.session.inventory_tweaks;
        (t.request.take(), t.job, t.auto_for)
    };
    let (window, storage, filled) = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return;
        };
        (inv.id, is_storage(inv.menu()), inv.menu_state_id() != 0)
    };

    if window == 0 {
        auto_for = 0;
    }
    if job.is_some_and(|j| j.window != window) {
        job = None;
    }
    if let Some(what) = request {
        let fits = match what {
            Request::Sort(Part::Player) => true,
            Request::Steal | Request::Store | Request::Sort(Part::Container) => storage,
        };
        if fits {
            let wait_ms = match what {
                Request::Steal | Request::Store => s.num(setting::FIRST_DELAY),
                Request::Sort(_) => 0.0,
            };
            job = Some(Job {
                window,
                what,
                wait_ms,
                moves: 0,
            });
        }
    }
    if storage && filled && auto_for != window {
        auto_for = window;
        let what = match s.choice(setting::AUTO) {
            AutoMove::Off => None,
            AutoMove::Steal => Some(Request::Steal),
            AutoMove::Store => Some(Request::Store),
        };
        if let (None, Some(what)) = (job, what) {
            job = Some(Job {
                window,
                what,
                wait_ms: s.num(setting::FIRST_DELAY),
                moves: 0,
            });
        }
    }

    if job.as_mut().is_some_and(|j| !run(bot, j)) {
        job = None;
    }

    let mut guard = shared.lock().unwrap();
    let t = &mut guard.session.inventory_tweaks;
    t.job = job;
    t.auto_for = auto_for;
}

fn run(bot: &Client, job: &mut Job) -> bool {
    let s = store();
    let (lo, hi) = s.range(setting::DELAY);
    job.wait_ms -= MS_PER_TICK;
    let mut this_tick = 0;
    while job.wait_ms <= 0.0 {
        if job.moves >= MAX_MOVES {
            return false;
        }
        if this_tick >= MAX_MOVES_PER_TICK {
            return true;
        }
        let clicks = {
            let Ok(inv) = bot.component::<Inventory>() else {
                return false;
            };
            if inv.id != job.window {
                return false;
            }
            next_move(inv.menu(), &inv.carried, job.what)
        };
        let Some(clicks) = clicks else {
            return false;
        };
        for operation in clicks {
            bot.ecs.write().trigger(ContainerClickEvent {
                entity: bot.entity,
                window_id: job.window,
                operation,
            });
        }
        job.moves += 1;
        this_tick += 1;
        job.wait_ms += roll(lo, hi);
    }
    true
}

fn is_storage(menu: &Menu) -> bool {
    matches!(
        menu,
        Menu::Generic9x1 { .. }
            | Menu::Generic9x2 { .. }
            | Menu::Generic9x3 { .. }
            | Menu::Generic9x4 { .. }
            | Menu::Generic9x5 { .. }
            | Menu::Generic9x6 { .. }
            | Menu::ShulkerBox { .. }
    )
}

fn next_move(menu: &Menu, carried: &ItemStack, what: Request) -> Option<Vec<ClickOperation>> {
    let s = store();
    let player = menu.player_slots_range();
    let container = 0..*player.start();
    match what {
        Request::Steal if s.flag(setting::STEAL_DROP) => {
            throw_one(menu, container, s.choice(setting::STEAL_FILTER))
        }
        Request::Steal => quick_move_one(
            menu,
            container,
            &items::STEAL,
            s.choice(setting::STEAL_FILTER),
        ),
        Request::Store => {
            quick_move_one(menu, player, &items::STORE, s.choice(setting::STORE_FILTER))
        }
        Request::Sort(_) if !carried.is_empty() => None,
        Request::Sort(Part::Container) if is_storage(menu) && !container.is_empty() => {
            sort_move(menu, 0..=container.end - 1)
        }
        Request::Sort(Part::Container) => None,
        Request::Sort(Part::Player) => sort_move(menu, menu.player_slots_without_hotbar_range()),
    }
}

fn quick_move_one(
    menu: &Menu,
    from: impl Iterator<Item = usize>,
    list: &BitList,
    filter: ItemFilter,
) -> Option<Vec<ClickOperation>> {
    let mut trial = menu.clone();
    for i in from {
        let Some(data) = menu.slot(i).and_then(ItemStack::as_present) else {
            continue;
        };
        if !passes(filter, list, data) {
            continue;
        }
        trial.quick_move_stack(i);
        if trial.slot(i) != menu.slot(i) {
            return Some(vec![QuickMoveClick::Left { slot: i as u16 }.into()]);
        }
    }
    None
}

fn throw_one(
    menu: &Menu,
    from: impl Iterator<Item = usize>,
    filter: ItemFilter,
) -> Option<Vec<ClickOperation>> {
    from.into_iter()
        .find(|&i| {
            menu.slot(i)
                .and_then(ItemStack::as_present)
                .is_some_and(|d| passes(filter, &items::STEAL, d))
        })
        .map(|i| vec![ThrowClick::All { slot: i as u16 }.into()])
}

fn passes(filter: ItemFilter, list: &BitList, data: &ItemStackData) -> bool {
    match filter {
        ItemFilter::All => true,
        ItemFilter::Only => items::in_list(list, item_path(data.kind)),
        ItemFilter::Except => !items::in_list(list, item_path(data.kind)),
    }
}

fn auto_drop(bot: &Client, shared: &SharedMutex) {
    if items::AUTO_DROP.selected() == 0 {
        return;
    }
    {
        let st = shared.lock().unwrap();
        if !st.in_world
            || st.slot_screen
            || st.session.dead
            || st.session.gamemode == Gamemode::Spectator
        {
            return;
        }
    }
    let s = store();
    let skip_hotbar = s.flag(setting::AUTO_DROP_SKIP_HOTBAR);
    let skip_armour = s.flag(setting::AUTO_DROP_SKIP_EQUIPPED);
    let only_full = s.flag(setting::AUTO_DROP_ONLY_FULL);
    let throws: Vec<u16> = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return;
        };
        if inv.id != 0 {
            return;
        }
        let menu = &inv.inventory_menu;
        (5..=45usize)
            .filter(|&i| !(skip_armour && (5..=8).contains(&i)))
            .filter(|&i| !(skip_hotbar && (36..=44).contains(&i)))
            .filter(|&i| {
                menu.slot(i)
                    .and_then(ItemStack::as_present)
                    .is_some_and(|d| {
                        items::in_list(&items::AUTO_DROP, item_path(d.kind))
                            && (!only_full
                                || d.count >= azalea_inventory::bundle::max_stack_size(d))
                    })
            })
            .map(|i| i as u16)
            .collect()
    };
    throw_stacks(bot, throws);
}

pub(super) fn throw_stacks(bot: &Client, slots: Vec<u16>) {
    for slot in slots {
        bot.ecs.write().trigger(ContainerClickEvent {
            entity: bot.entity,
            window_id: 0,
            operation: ThrowClick::All { slot }.into(),
        });
    }
}

fn sort_move(menu: &Menu, range: RangeInclusive<usize>) -> Option<Vec<ClickOperation>> {
    let at = |i: usize| menu.slot(i).and_then(ItemStack::as_present);
    let last = *range.end();

    for a in range.clone() {
        let Some(da) = at(a) else {
            continue;
        };
        let max = azalea_inventory::bundle::max_stack_size(da);
        if da.count >= max {
            continue;
        }
        for b in a + 1..=last {
            let Some(db) = at(b) else {
                continue;
            };
            if da.is_same_item_and_components(db) {
                let mut clicks = vec![pickup(b), pickup(a)];
                if da.count + db.count > max {
                    clicks.push(pickup(b));
                }
                return Some(clicks);
            }
        }
    }

    for i in range {
        let best = (i..=last).min_by(|&x, &y| order(at(x), at(y)))?;
        if order(at(best), at(i)) == Ordering::Less {
            let mut clicks = vec![pickup(best), pickup(i)];
            if at(i).is_some() {
                clicks.push(pickup(best));
            }
            return Some(clicks);
        }
    }
    None
}

fn order(a: Option<&ItemStackData>, b: Option<&ItemStackData>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(a), Some(b)) => a
            .kind
            .to_str()
            .cmp(b.kind.to_str())
            .then(b.count.cmp(&a.count))
            .then(damage(b).cmp(&damage(a))),
    }
}

fn damage(data: &ItemStackData) -> i32 {
    data.get_component::<Damage>().map_or(0, |d| d.amount)
}

fn pickup(slot: usize) -> ClickOperation {
    PickupClick::Left {
        slot: Some(slot as u16),
    }
    .into()
}
