use std::collections::VecDeque;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::inventory::ContainerClickEvent;
use azalea_inventory::operations::ThrowClick;
use azalea_inventory::{ItemStack, Menu};
use azalea_registry::builtin::ItemKind;

use super::chat_math::{RED, say};
use super::inventory_tweaks::may_drop;
use super::registry::{self, Id, commands as setting};
use super::store;
use crate::lang::{tr, trf};
use crate::session::{Gamemode, SharedMutex};

const SLOTS: RangeInclusive<u16> = 1..=45;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    All,
    Item(ItemKind),
}

pub struct Job {
    what: What,
    slots: Option<VecDeque<u16>>,
}

static BUSY: AtomicBool = AtomicBool::new(false);

pub fn request(shared: &SharedMutex, what: What) {
    let mut s = shared.lock().unwrap();
    s.session.drop_items = Some(Job { what, slots: None });
    BUSY.store(true, Relaxed);
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    if !BUSY.load(Relaxed) {
        return;
    }
    let mut job = {
        let mut s = shared.lock().unwrap();
        let job = s.session.drop_items.take();
        let Some(job) =
            job.filter(|_| !s.session.dead && s.session.gamemode != Gamemode::Spectator)
        else {
            BUSY.store(false, Relaxed);
            return;
        };
        job
    };
    if run(bot, shared, &mut job) {
        shared.lock().unwrap().session.drop_items.get_or_insert(job);
    }
}

fn run(bot: &Client, shared: &SharedMutex, job: &mut Job) -> bool {
    let mut note = None;
    let throws: Vec<u16> = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return true;
        };
        if inv.id != 0 || inv.carried.is_present() {
            return true;
        }
        let menu = &inv.inventory_menu;
        let what = job.what;
        let slots = job.slots.get_or_insert_with(|| {
            let (slots, said) = list(menu, what);
            note = said;
            slots
        });
        let mut left = store().num(setting::DROP_SPEED) as usize;
        let mut throws = Vec::new();
        while left > 0
            && let Some(slot) = slots.pop_front()
        {
            if held(menu, slot, what).is_some_and(may_drop) {
                throws.push(slot);
                left -= 1;
            }
        }
        throws
    };
    if let Some(text) = note {
        say(shared, RED, text);
    }
    for slot in throws {
        bot.ecs.write().trigger(ContainerClickEvent {
            entity: bot.entity,
            window_id: 0,
            operation: ThrowClick::All { slot }.into(),
        });
    }
    job.slots.as_ref().is_some_and(|s| !s.is_empty())
}

fn held(menu: &Menu, slot: u16, what: What) -> Option<&'static str> {
    let kind = menu
        .slot(slot as usize)
        .and_then(ItemStack::as_present)?
        .kind;
    (what == What::All || what == What::Item(kind)).then(|| bare(kind))
}

fn list(menu: &Menu, what: What) -> (VecDeque<u16>, Option<String>) {
    let (slots, kept): (VecDeque<u16>, VecDeque<u16>) = SLOTS
        .filter(|&i| held(menu, i, what).is_some())
        .partition(|&i| held(menu, i, what).is_some_and(may_drop));
    let note = if !kept.is_empty() {
        let module = registry::module(Id::InventoryTweaks).label();
        Some(trf!("commands.drop.kept", module, kept.len()))
    } else if slots.is_empty() {
        Some(match what {
            What::All => tr!("commands.drop.empty").to_string(),
            What::Item(kind) => trf!("commands.drop.none", bare(kind)),
        })
    } else {
        None
    };
    (slots, note)
}

fn bare(kind: ItemKind) -> &'static str {
    kind.to_str().trim_start_matches("minecraft:")
}
