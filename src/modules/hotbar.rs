use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicI32, AtomicI64};

use azalea::Client;
use azalea_inventory::{ItemStack, Menu};

use super::delay_ticks;
use super::registry::options;
use crate::play::interaction::select_hotbar_slot;

options! {
    pub enum HotbarSlot {
        Auto = "Auto",
        One = "1",
        Two = "2",
        Three = "3",
        Four = "4",
        Five = "5",
        Six = "6",
        Seven = "7",
        Eight = "8",
        Nine = "9",
    }
}

impl HotbarSlot {
    pub(super) fn fixed(self) -> Option<u8> {
        (self as u8).checked_sub(1)
    }
}

fn give_back(bot: &Client, home: u8, taken: u8) {
    if bot.selected_hotbar_slot().is_ok_and(|s| s == taken) {
        select_hotbar_slot(bot, home);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Restore {
    home: u8,
    taken: u8,
    at: i64,
}

impl Restore {
    pub(super) fn take(
        restore: &mut Option<Restore>,
        bot: &Client,
        selected: u8,
        slot: u8,
        now: i64,
    ) {
        let home = restore.map_or(selected, |r| r.home);
        select_hotbar_slot(bot, slot);
        *restore = (home != slot).then_some(Restore {
            home,
            taken: slot,
            at: now,
        });
    }

    pub(super) fn home(self) -> u8 {
        self.home
    }

    pub(super) fn put_back(self, bot: &Client) {
        give_back(bot, self.home, self.taken);
    }

    pub(super) fn end(restore: Option<Restore>, bot: &Client) {
        if let Some(r) = restore {
            r.put_back(bot);
        }
    }

    pub(super) fn release(restore: &mut Option<Restore>, bot: &Client, now: i64, swap_back: bool) {
        if let Some(r) = *restore
            && r.at < now
        {
            if swap_back {
                r.put_back(bot);
            }
            *restore = None;
        }
    }
}

pub(super) struct Borrow(AtomicI32);

impl Borrow {
    const NONE: i32 = -1;

    pub(super) const fn new() -> Self {
        Borrow(AtomicI32::new(Self::NONE))
    }

    pub(super) fn lend(&self, bot: &Client, held: u8, slot: u8) {
        self.record(held, slot);
        select_hotbar_slot(bot, slot);
    }

    pub(super) fn record(&self, held: u8, slot: u8) {
        self.0.store(((held as i32) << 8) | slot as i32, Relaxed);
    }

    pub(super) fn put_back(&self, bot: &Client) {
        let b = self.0.swap(Self::NONE, Relaxed);
        if b == Self::NONE {
            return;
        }
        give_back(bot, (b >> 8) as u8, (b & 0xff) as u8);
    }
}

const STILL_LEAST: i64 = 2;
const STILL_MOST: i64 = 6;
const STANDING: f64 = 0.05;

pub(super) fn stands(up: i64, speed: f64) -> bool {
    up >= STILL_LEAST && (speed < STANDING || up >= STILL_MOST)
}

pub(super) struct Pace(AtomicI64);

impl Pace {
    pub(super) const fn new() -> Self {
        Pace(AtomicI64::new(0))
    }

    pub(super) fn waiting(&self, now: i64) -> bool {
        now < self.0.load(Relaxed)
    }

    pub(super) fn pace(&self, now: i64, delay: (f32, f32)) {
        self.0.store(now + delay_ticks(delay), Relaxed);
    }
}

pub(super) fn main_stacks(menu: &Menu) -> impl Iterator<Item = &ItemStack> {
    menu.player_slots_without_hotbar_range()
        .chain(menu.hotbar_slots_range())
        .filter_map(move |i| menu.slot(i))
}

pub(super) fn held_or_first(selected: u8, fits: impl Fn(u8) -> bool) -> Option<u8> {
    if fits(selected) {
        Some(selected)
    } else {
        (0..9).find(|&i| fits(i))
    }
}

pub(super) fn pick_slot(selected: u8, fixed: Option<u8>, fits: impl Fn(u8) -> bool) -> Option<u8> {
    match fixed {
        None => held_or_first(selected, fits),
        Some(i) => fits(i).then_some(i),
    }
}
