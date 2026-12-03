use std::sync::atomic::{AtomicI32, AtomicI64, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::interact::pick::HitResultComponent;
use azalea::inventory::ContainerClickEvent;
use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::components::{
    self as comp, EquipmentSlot, EquipmentSlotGroup as Group, Equippable, Glider,
};
use azalea_inventory::operations::{ClickOperation, PickupClick, QuickMoveClick, SwapClick};
use azalea_inventory::{ItemStack, Menu};
use azalea_registry::Registry;
use azalea_registry::builtin::Attribute;

use super::registry::{Id, auto_armor as setting, options};
use super::{MS_PER_TICK, roll, store};
use crate::play::interaction::{is_using_item, select_hotbar_slot, send_use_item, swing_hand};
use crate::session::{Gamemode, InteractionHand, SharedMutex};
use crate::util::combat::modifier_total;

options! {
    pub enum ArmorProtection {
        Protection = "Protection",
        Blast = "Blast",
        Fire = "Fire",
        Projectile = "Projectile",
    }
}

const SETTLE_TICKS: i64 = 20;

const ARMOR_SLOT: u16 = 5;

const SLOTS: [(EquipmentSlot, Group); 4] = [
    (EquipmentSlot::Head, Group::Head),
    (EquipmentSlot::Chest, Group::Chest),
    (EquipmentSlot::Legs, Group::Legs),
    (EquipmentSlot::Feet, Group::Feet),
];

const ORDER: [usize; 4] = [1, 2, 0, 3];

const NONE: i32 = -1;

static NEXT: AtomicI64 = AtomicI64::new(0);

static AWAIT: AtomicI64 = AtomicI64::new(0);

static AWAIT_SLOT: AtomicI32 = AtomicI32::new(NONE);

static BORROW: AtomicI32 = AtomicI32::new(NONE);

pub fn enabled() -> bool {
    store().enabled(Id::AutoArmor)
}

#[derive(Clone, Copy, PartialEq)]
enum Screen {
    Hand,
    Slots,
    Other,
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    put_back(bot);
    if !enabled() {
        return;
    }
    let s = store();
    let now = crate::client::tracking::client_ticks();
    if now < NEXT.load(Relaxed) {
        return;
    }

    let screen = {
        let st = shared.lock().unwrap();
        if !st.in_world
            || st.session.dead
            || matches!(
                st.session.gamemode,
                Gamemode::Creative | Gamemode::Spectator
            )
        {
            return;
        }
        if !st.screen_open || st.chat_screen {
            Screen::Hand
        } else if st.slot_screen {
            Screen::Slots
        } else {
            Screen::Other
        }
    };

    let Some(inv) = read(bot) else {
        return;
    };
    if now < AWAIT.load(Relaxed) {
        if !settled(&inv) {
            return;
        }
        AWAIT.store(0, Relaxed);
        AWAIT_SLOT.store(NONE, Relaxed);
    }
    let Some(plan) = plan(bot, &inv) else {
        return;
    };

    let illegit = s.flag(setting::ILLEGIT);
    let moved = if illegit {
        inv.own_menu && inv.cursor_empty && act_illegit(bot, &inv, &plan)
    } else {
        match screen {
            Screen::Hand => s.flag(setting::HOTBAR) && act_hand(bot, shared, &inv, &plan, now),
            Screen::Slots => {
                s.flag(setting::INVENTORY)
                    && inv.own_menu
                    && inv.cursor_empty
                    && act_inventory(bot, &inv, &plan)
            }
            Screen::Other => false,
        }
    };
    if moved {
        pace(now);
    }
}

fn pace(now: i64) {
    let (lo, hi) = store().range(setting::DELAY);
    NEXT.store(now + (roll(lo, hi) / MS_PER_TICK).round() as i64, Relaxed);
}

fn put_back(bot: &Client) {
    let b = BORROW.swap(NONE, Relaxed);
    if b == NONE {
        return;
    }
    let (old, borrowed) = ((b >> 8) as u8, (b & 0xff) as u8);
    if bot.selected_hotbar_slot().is_ok_and(|s| s == borrowed) {
        select_hotbar_slot(bot, old);
    }
}

fn settled(inv: &Snapshot) -> bool {
    let a = AWAIT_SLOT.load(Relaxed);
    if a == NONE {
        return false;
    }
    let (k, kind) = ((a >> 16) as usize, (a & 0xffff) as u32);
    inv.hotbar_kinds[k] != Some(kind)
}

struct Snapshot {
    own_menu: bool,
    cursor_empty: bool,
    free: bool,
    selected: u8,
    hotbar_kinds: [Option<u32>; 9],
    worn: [ItemStack; 4],
    candidates: Vec<(u16, usize, ItemStack)>,
}

fn read(bot: &Client) -> Option<Snapshot> {
    let inv = bot.component::<Inventory>().ok()?;
    let player = &inv.inventory_menu;
    let hotbar = player.hotbar_slots_range();
    let hotbar_start = *hotbar.start();
    let mut candidates = Vec::new();
    let mut free = false;
    for i in hotbar
        .clone()
        .chain(player.player_slots_without_hotbar_range())
    {
        let Some(stack) = player.slot(i) else {
            continue;
        };
        free |= stack.is_empty();
        if let Some(armor) = armor_index(stack) {
            candidates.push((i as u16, armor, stack.clone()));
        }
    }
    let hotbar_kinds = std::array::from_fn(|k| {
        player
            .slot(hotbar_start + k)
            .and_then(|st| st.as_present())
            .map(|d| d.kind.to_u32())
    });
    Some(Snapshot {
        own_menu: matches!(inv.menu(), Menu::Player(_)),
        cursor_empty: inv.carried.is_empty(),
        free,
        selected: inv.selected_hotbar_slot,
        hotbar_kinds,
        worn: (*player.as_player().armor).clone(),
        candidates,
    })
}

fn armor_index(stack: &ItemStack) -> Option<usize> {
    let data = stack.as_present()?;
    if data.get_component::<Glider>().is_some() {
        return None;
    }
    let slot = data.get_component::<Equippable>()?.slot;
    let i = SLOTS.iter().position(|(s, _)| *s == slot)?;
    (modifier_total(stack, SLOTS[i].1, Attribute::Armor) > 0.0).then_some(i)
}

enum Plan {
    Equip {
        from: u16,
        armor: usize,
        empty: bool,
        swappable: bool,
        kind: u32,
    },
    Remove {
        armor: usize,
    },
}

fn plan(bot: &Client, inv: &Snapshot) -> Option<Plan> {
    let s = store();
    let anti_break = s.flag(setting::ANTI_BREAK);
    let break_at = s.num(setting::BREAK_AT) as i32;
    let keep_elytra = s.flag(setting::KEEP_ELYTRA);
    let low = |stack: &ItemStack| anti_break && uses_left(stack).is_some_and(|u| u <= break_at);

    if inv.candidates.is_empty() && !inv.worn.iter().any(low) {
        return None;
    }
    let world = bot.world().ok()?;
    let w = world.read();
    let reg = Some(&w.registries);

    let mut best: [Option<(i32, usize)>; 4] = [None; 4];
    for (n, (_, armor, stack)) in inv.candidates.iter().enumerate() {
        if low(stack) {
            continue;
        }
        let e = Enchants::of(stack, reg);
        if e.avoided(
            s.flag(setting::AVOID_BINDING),
            s.flag(setting::AVOID_FROST_WALKER),
        ) > 0
        {
            continue;
        }
        let score = score(stack, *armor, &e);
        if best[*armor].is_none_or(|(b, _)| score > b) {
            best[*armor] = Some((score, n));
        }
    }

    let mut remove = None;
    for armor in ORDER {
        let worn = &inv.worn[armor];
        let e = Enchants::of(worn, reg);
        if e.binding > 0 {
            continue;
        }
        if keep_elytra
            && worn
                .as_present()
                .is_some_and(|d| d.get_component::<Glider>().is_some())
        {
            continue;
        }
        let current = if worn.is_empty() || low(worn) {
            -1
        } else {
            score(worn, armor, &e)
                - 2 * e.avoided(
                    s.flag(setting::AVOID_BINDING),
                    s.flag(setting::AVOID_FROST_WALKER),
                )
        };
        if let Some((b, n)) = best[armor]
            && b > current
        {
            let (from, _, stack) = &inv.candidates[n];
            let data = stack.as_present()?;
            return Some(Plan::Equip {
                from: *from,
                armor,
                empty: worn.is_empty(),
                swappable: data
                    .get_component::<Equippable>()
                    .is_some_and(|e| e.swappable),
                kind: data.kind.to_u32(),
            });
        }
        if remove.is_none() && !worn.is_empty() && low(worn) {
            remove = Some(Plan::Remove { armor });
        }
    }
    remove
}

#[derive(Default)]
struct Enchants {
    protection: i32,
    blast: i32,
    fire: i32,
    projectile: i32,
    unbreaking: i32,
    mending: i32,
    binding: i32,
    frost_walker: i32,
}

impl Enchants {
    fn of(stack: &ItemStack, registries: Option<&RegistryHolder>) -> Enchants {
        let mut out = Enchants::default();
        let Some(enchants) = stack.get_component::<comp::Enchantments>() else {
            return out;
        };
        for (e, level) in &enchants.levels {
            let level = *level as i32;
            match crate::play::inventory_bridge::enchantment_name(registries, e).as_str() {
                "protection" => out.protection += level,
                "blast_protection" => out.blast += level,
                "fire_protection" => out.fire += level,
                "projectile_protection" => out.projectile += level,
                "unbreaking" => out.unbreaking += level,
                "mending" => out.mending += level,
                "binding_curse" => out.binding += level,
                "frost_walker" => out.frost_walker += level,
                _ => {}
            }
        }
        out
    }

    fn avoided(&self, binding: bool, frost_walker: bool) -> i32 {
        (if binding { self.binding } else { 0 })
            + (if frost_walker { self.frost_walker } else { 0 })
    }
}

fn score(stack: &ItemStack, armor: usize, e: &Enchants) -> i32 {
    let s = store();
    let preferred = if armor == 2 && s.flag(setting::BLAST_LEGGINGS) {
        e.blast
    } else {
        match s.choice(setting::PROTECTION) {
            ArmorProtection::Protection => e.protection,
            ArmorProtection::Blast => e.blast,
            ArmorProtection::Fire => e.fire,
            ArmorProtection::Projectile => e.projectile,
        }
    };
    let group = SLOTS[armor].1;
    3 * preferred
        + e.protection
        + e.blast
        + e.fire
        + e.projectile
        + e.unbreaking
        + 2 * e.mending
        + modifier_total(stack, group, Attribute::Armor) as i32
        + modifier_total(stack, group, Attribute::ArmorToughness) as i32
}

pub(super) fn uses_left(stack: &ItemStack) -> Option<i32> {
    let data = stack.as_present()?;
    if data.get_component::<comp::Unbreakable>().is_some() {
        return None;
    }
    let max = data.get_component::<comp::MaxDamage>()?.amount;
    let used = data.get_component::<comp::Damage>().map_or(0, |d| d.amount);
    Some(max - used)
}

fn act_hand(bot: &Client, shared: &SharedMutex, inv: &Snapshot, plan: &Plan, now: i64) -> bool {
    let Plan::Equip {
        from,
        swappable: true,
        kind,
        ..
    } = *plan
    else {
        return false;
    };
    let hotbar_start = 36u16;
    if from < hotbar_start || is_using_item() {
        return false;
    }
    if !bot
        .component::<HitResultComponent>()
        .is_ok_and(|h| h.miss())
    {
        return false;
    }
    let k = (from - hotbar_start) as u8;
    if k != inv.selected {
        BORROW.store(((inv.selected as i32) << 8) | k as i32, Relaxed);
        select_hotbar_slot(bot, k);
    }
    send_use_item(bot, InteractionHand::Main);
    swing_hand(bot, shared, InteractionHand::Main);
    AWAIT_SLOT.store(((k as i32) << 16) | (kind as i32 & 0xffff), Relaxed);
    AWAIT.store(now + SETTLE_TICKS, Relaxed);
    true
}

fn act_inventory(bot: &Client, inv: &Snapshot, plan: &Plan) -> bool {
    let op: ClickOperation = match *plan {
        Plan::Equip {
            from, empty: true, ..
        } => QuickMoveClick::Left { slot: from }.into(),
        Plan::Equip { from, armor, .. } if from >= 36 => SwapClick {
            source_slot: ARMOR_SLOT + armor as u16,
            target_slot: (from - 36) as u8,
        }
        .into(),
        Plan::Equip { armor, .. } | Plan::Remove { armor } if inv.free => QuickMoveClick::Left {
            slot: ARMOR_SLOT + armor as u16,
        }
        .into(),
        _ => return false,
    };
    click(bot, op);
    true
}

fn act_illegit(bot: &Client, inv: &Snapshot, plan: &Plan) -> bool {
    match *plan {
        Plan::Equip {
            from, empty: true, ..
        } => click(bot, QuickMoveClick::Left { slot: from }.into()),
        Plan::Equip { from, armor, .. } => {
            let to = ARMOR_SLOT + armor as u16;
            for slot in [from, to, from] {
                click(bot, PickupClick::Left { slot: Some(slot) }.into());
            }
        }
        Plan::Remove { armor } if inv.free => click(
            bot,
            QuickMoveClick::Left {
                slot: ARMOR_SLOT + armor as u16,
            }
            .into(),
        ),
        Plan::Remove { .. } => return false,
    }
    true
}

fn click(bot: &Client, operation: ClickOperation) {
    bot.ecs.write().trigger(ContainerClickEvent {
        entity: bot.entity,
        window_id: 0,
        operation,
    });
}
