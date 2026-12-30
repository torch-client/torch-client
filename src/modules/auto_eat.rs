use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea_inventory::ItemStack;
use azalea_inventory::components::{Consumable, Food};
use azalea_registry::builtin::ItemKind;

use super::hands::{self, Hold, Owner};
use super::hotbar::Restore;
use super::registry::{Id, auto_eat as setting, options};
use super::{Edge, Phase, store};
use crate::play::interaction::{hold_off_repeat, is_using_item, module_use_item, using_hand};
use crate::session::{InteractionHand, SharedMutex};

options! {
    pub enum EatWhen {
        Any = "Any",
        Both = "Both",
        Health = "Health",
        Hunger = "Hunger",
    }
}

static EDGE: Edge = Edge::new(Id::AutoEat);

static EATING: AtomicBool = AtomicBool::new(false);

const RETRY: i64 = 4;

const LONGEST_BITE: i64 = 100;

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    restore: Option<Restore>,
    eating: bool,
    started_at: i64,
    retry_at: i64,
}

impl Run {
    const IDLE: Run = Run {
        restore: None,
        eating: false,
        started_at: 0,
        retry_at: 0,
    };
}

pub fn eating() -> bool {
    EATING.load(Relaxed) || super::auto_potion::drinking()
}

pub(super) fn slot() -> Option<Restore> {
    RUN.lock().unwrap().restore
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let hand = (held, clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            EATING.store(false, Relaxed);
            Restore::end(run.restore, bot);
            return hand;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            EATING.store(false, Relaxed);
        }
        Phase::Running => {}
    }
    let mut run = RUN.lock().unwrap();
    let now = crate::client::tracking::client_ticks();

    if run.eating {
        if is_using_item() {
            if now - run.started_at > LONGEST_BITE {
                run.eating = false;
                EATING.store(false, Relaxed);
                run.retry_at = now + LONGEST_BITE;
                Restore::release(&mut run.restore, bot, now, true);
                return (false, false);
            }
            hold_off_repeat();
            hands::claim(Owner::Eat, now, Hold::Working, 0.0);
            return (true, false);
        }
        run.eating = false;
        EATING.store(false, Relaxed);
    }

    let wanted = {
        let st = shared.lock().unwrap();
        !super::hands_off(&st)
    } && !is_using_item()
        && !crate::play::riding::hands_busy()
        && !bot.is_mining()
        && !hands::taken(Owner::Eat, now, hands::ANY);

    let pick = wanted.then(|| choose(bot, s)).flatten();
    let Some((slot, hand_used)) = pick else {
        Restore::release(&mut run.restore, bot, now, true);
        return hand;
    };
    if now < run.retry_at {
        return hand;
    }

    if let Some(slot) = slot {
        let Ok(selected) = bot.selected_hotbar_slot() else {
            return hand;
        };
        Restore::take(&mut run.restore, bot, selected, slot, now);
    }
    if module_use_item(bot, shared, hand_used) && using_hand() == Some(hand_used) {
        run.eating = true;
        run.started_at = now;
        EATING.store(true, Relaxed);
        hands::claim(Owner::Eat, now, Hold::Working, 0.0);
        return (true, false);
    }
    run.retry_at = now + RETRY;
    hand
}

fn choose(bot: &Client, s: &super::Store) -> Option<(Option<u8>, InteractionHand)> {
    let food = bot.hunger().map(|h| h.food as i32).unwrap_or(20);
    let health = bot.health().unwrap_or(20.0);
    let low_health = health <= s.num(setting::HEALTH);
    let low_hunger = food as f32 <= s.num(setting::HUNGER);
    let due = match s.choice(setting::WHEN) {
        EatWhen::Any => low_health || low_hunger,
        EatWhen::Both => low_health && low_hunger,
        EatWhen::Health => low_health,
        EatWhen::Hunger => low_hunger,
    };
    if !due {
        return None;
    }

    let apples = Apples {
        golden: s.flag(setting::GOLDEN_APPLES),
        enchanted: s.flag(setting::ENCHANTED_APPLES),
    };
    let selected = bot.selected_hotbar_slot().ok()?;
    let inventory = bot.component::<Inventory>().ok()?;
    let menu = &inventory.inventory_menu;
    let first = *menu.hotbar_slots_range().start();

    let mut best: Option<(i32, Option<u8>)> = None;
    let mut consider = |stack: &ItemStack, slot: Option<u8>| {
        if let Some(n) = nutrition(stack, food, apples)
            && best.is_none_or(|(b, _)| n > b)
        {
            best = Some((n, slot));
        }
    };
    consider(&menu.as_player().offhand, None);
    if let Some(stack) = menu.slot(first + selected as usize) {
        consider(stack, Some(selected));
    }
    for k in (0..9u8).filter(|&k| k != selected) {
        if let Some(stack) = menu.slot(first + k as usize) {
            consider(stack, Some(k));
        }
    }
    let (_, slot) = best?;
    Some((
        slot,
        if slot.is_none() {
            InteractionHand::Off
        } else {
            InteractionHand::Main
        },
    ))
}

fn nutrition(stack: &ItemStack, food: i32, apples: Apples) -> Option<i32> {
    let ItemStack::Present(data) = stack else {
        return None;
    };
    data.get_component::<Consumable>()?;
    let eats = data.get_component::<Food>()?;
    if harmful(data.kind) || !apples.allow(data.kind) {
        return None;
    }
    (food < 20 || eats.can_always_eat).then_some(eats.nutrition)
}

#[derive(Clone, Copy)]
struct Apples {
    golden: bool,
    enchanted: bool,
}

impl Apples {
    fn allow(self, kind: ItemKind) -> bool {
        match kind {
            ItemKind::GoldenApple => self.golden,
            ItemKind::EnchantedGoldenApple => self.enchanted,
            _ => true,
        }
    }
}

fn harmful(kind: ItemKind) -> bool {
    matches!(
        kind,
        ItemKind::Chicken
            | ItemKind::RottenFlesh
            | ItemKind::SpiderEye
            | ItemKind::PoisonousPotato
            | ItemKind::Pufferfish
            | ItemKind::ChorusFruit
            | ItemKind::SuspiciousStew
    )
}
