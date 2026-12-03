use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea_protocol::packets::game::s_set_carried_item::ServerboundSetCarriedItem;
use azalea_registry::builtin::SoundEvent;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::registry::{Id, lunge_swap as setting, options};
use super::{Edge, Phase, store};
use crate::gui::keybinds::Bound;
use crate::items::kinetic;
use crate::session::{Gamemode, SESSION_EPOCH, SharedMutex, SlotStack};

options! {
    pub enum SpearSlot {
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

options! {
    pub enum Carrier {
        Empty = "Empty slot",
        Held = "Held item",
    }
}

const SERVER_TOLERANCE: f32 = 5.0;

const TICKER_LAG: f32 = 1.0;

const MIN_FOOD: u32 = 7;

static EDGE: Edge = Edge::new(Id::LungeSwap);

static PRESSED: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::Idle);

#[derive(Clone, Copy)]
enum Run {
    Idle,
    Carry {
        since: i64,
        epoch: u64,
        selected: u8,
        spear: u8,
    },
}

#[derive(Clone, Copy)]
struct Stab {
    sound: Option<SoundEvent>,
    min_charge: f32,
}

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !store().enabled(Id::LungeSwap) {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        PRESSED.store(true, Relaxed);
    }
}

fn carry(bot: &Client, slot: u8) {
    crate::client::outbox::send(bot, ServerboundSetCarriedItem { slot: slot as u16 });
}

fn restore(bot: &Client, selected: u8) {
    carry(bot, selected);
    crate::client::tick::request_attack_ticker_reset();
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Started => {
            *RUN.lock().unwrap() = Run::Idle;
            PRESSED.store(false, Relaxed);
        }
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::Idle);
            if let Run::Carry {
                epoch, selected, ..
            } = run
                && epoch == SESSION_EPOCH.load(Relaxed)
                && bot.selected_hotbar_slot().is_ok_and(|sel| sel == selected)
            {
                restore(bot, selected);
            }
            return;
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();

    if let Run::Carry {
        since,
        epoch,
        selected,
        spear,
    } = *run
    {
        if epoch != SESSION_EPOCH.load(Relaxed) {
            *run = Run::Idle;
            return;
        }
        if !bot.selected_hotbar_slot().is_ok_and(|sel| sel == selected) {
            *run = Run::Idle;
            crate::log_debug!("lunge", "Carry dropped: the selected slot changed");
            return;
        }
        let (hands_off, in_world) = {
            let st = shared.lock().unwrap();
            (super::hands_off(&st), st.in_world)
        };
        if hands_off {
            if in_world {
                restore(bot, selected);
            }
            *run = Run::Idle;
            crate::log_debug!("lunge", "Carry dropped: hands off");
            return;
        }
        if now - since < s.num(setting::SETTLE) as i64 {
            return;
        }
        let still = {
            let spears = hotbar_stabs(bot);
            let st = shared.lock().unwrap();
            is_lunge_spear(&st.session.hotbar, spear, |i| spears[i as usize].is_some())
                .then_some(spears[spear as usize])
                .flatten()
        };
        let Some(stab) = still else {
            restore(bot, selected);
            *run = Run::Idle;
            crate::log_debug!(
                "lunge",
                "Carry dropped: no Lunge spear in slot {}",
                spear + 1
            );
            return;
        };
        carry(bot, spear);
        crate::play::spear::stab(bot, shared, stab.sound);
        restore(bot, selected);
        *run = Run::Idle;
        crate::log_debug!(
            "lunge",
            "Stabbed from slot {} on an empty hand, back to {}",
            spear + 1,
            selected + 1
        );
        return;
    }

    if !PRESSED.swap(false, Relaxed) {
        return;
    }
    let Ok(sel) = bot.selected_hotbar_slot() else {
        return;
    };
    let (fall_flying, in_water) = (
        bot.component::<FallFlying>().is_ok_and(|f| **f),
        bot.component::<Physics>()
            .is_ok_and(|p| p.was_touching_water),
    );
    let riding = crate::client::tracking::local_vehicle_id().is_some();
    let spears = hotbar_stabs(bot);

    let st = shared.lock().unwrap();
    if super::hands_off(&st) {
        crate::log_debug!("lunge", "Skipped: hands off");
        return;
    }
    if st.session.gamemode != Gamemode::Creative && st.session.food < MIN_FOOD {
        crate::log_debug!(
            "lunge",
            "Skipped: food {} under {MIN_FOOD}",
            st.session.food
        );
        return;
    }
    if fall_flying || in_water || riding {
        crate::log_debug!(
            "lunge",
            "Skipped: fall flying {fall_flying}, in water {in_water}, riding {riding}"
        );
        return;
    }
    let hotbar = &st.session.hotbar;
    let Some(spear) = spear_slot(hotbar, sel, s.choice(setting::SPEAR), |i| {
        spears[i as usize].is_some()
    }) else {
        crate::log_debug!("lunge", "Skipped: no Lunge spear where Spear slot looks");
        return;
    };
    let Some(stab) = spears[spear as usize] else {
        return;
    };
    let held_empty = hotbar.get(sel as usize).is_none_or(SlotStack::is_empty);

    if s.choice(setting::CARRIER) == Carrier::Held || held_empty {
        let (strength, delay) = (st.session.attack_strength, st.session.attack_delay);
        drop(st);
        if !charged(strength, delay, stab.min_charge) {
            crate::log_debug!(
                "lunge",
                "Skipped: charge {strength:.2} of a {delay:.1} tick delay"
            );
            return;
        }
        if sel == spear {
            crate::play::spear::stab(bot, shared, stab.sound);
        } else {
            carry(bot, spear);
            crate::play::spear::stab(bot, shared, stab.sound);
            carry(bot, sel);
        }
        crate::log_debug!(
            "lunge",
            "Stabbed from slot {} on slot {}",
            spear + 1,
            sel + 1
        );
        return;
    }

    let Some(empty) = empty_slot(hotbar, spear) else {
        crate::log_debug!("lunge", "Skipped: no empty hotbar slot to carry on");
        return;
    };
    drop(st);
    carry(bot, empty);
    *run = Run::Carry {
        since: now,
        epoch: SESSION_EPOCH.load(Relaxed),
        selected: sel,
        spear,
    };
    crate::log_debug!(
        "lunge",
        "Carrying on empty slot {} for slot {}",
        empty + 1,
        spear + 1
    );
}

fn hotbar_stabs(bot: &Client) -> [Option<Stab>; 9] {
    let mut out = [None; 9];
    let Ok(inv) = bot.component::<Inventory>() else {
        return out;
    };
    let menu = &inv.inventory_menu;
    let start = *menu.hotbar_slots_range().start();
    for (k, slot) in out.iter_mut().enumerate() {
        let Some(data) = menu.slot(start + k).and_then(|stack| stack.as_present()) else {
            continue;
        };
        if let Some(sound) = kinetic::piercing(data) {
            *slot = Some(Stab {
                sound,
                min_charge: kinetic::minimum_attack_charge(data),
            });
        }
    }
    out
}

fn is_lunge_spear(hotbar: &[SlotStack], i: u8, piercing: impl Fn(u8) -> bool) -> bool {
    piercing(i)
        && hotbar.get(i as usize).is_some_and(|st| {
            !st.is_empty()
                && st
                    .extra
                    .enchantments
                    .iter()
                    .any(|(name, _)| name == "lunge")
        })
}

fn spear_slot(
    hotbar: &[SlotStack],
    selected: u8,
    choice: SpearSlot,
    piercing: impl Fn(u8) -> bool,
) -> Option<u8> {
    let is_spear = |i: u8| is_lunge_spear(hotbar, i, &piercing);
    match choice {
        SpearSlot::Auto if is_spear(selected) => Some(selected),
        SpearSlot::Auto => (0..9).find(|&i| is_spear(i)),
        fixed => {
            let i = fixed as u8 - 1;
            is_spear(i).then_some(i)
        }
    }
}

fn empty_slot(hotbar: &[SlotStack], spear: u8) -> Option<u8> {
    (0..9u8).find(|&i| i != spear && hotbar.get(i as usize).is_none_or(SlotStack::is_empty))
}

fn charged(strength: f32, delay: f32, min_charge: f32) -> bool {
    let delay = delay.max(1.0);
    let server = ((strength * delay).round() - TICKER_LAG).max(0.0);
    (server + SERVER_TOLERANCE) / delay >= min_charge
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lunge_spear() -> SlotStack {
        let mut st = SlotStack {
            item: "iron_spear",
            count: 1,
            ..Default::default()
        };
        st.extra
            .make_mut()
            .enchantments
            .push(("lunge".to_string(), 2));
        st
    }

    fn plain(item: &'static str) -> SlotStack {
        SlotStack {
            item,
            count: 1,
            ..Default::default()
        }
    }

    #[test]
    fn the_spear_slot_is_where_the_setting_looks() {
        let mut bar = vec![SlotStack::default(); 9];
        bar[0] = plain("diamond_sword");
        bar[2] = plain("iron_spear");
        bar[4] = lunge_spear();
        bar[7] = lunge_spear();
        let all = |_: u8| true;
        assert_eq!(
            spear_slot(&bar, 0, SpearSlot::Auto, all),
            Some(4),
            "first in the bar"
        );
        assert_eq!(
            spear_slot(&bar, 7, SpearSlot::Auto, all),
            Some(7),
            "the held one"
        );
        assert_eq!(spear_slot(&bar, 0, SpearSlot::Eight, all), Some(7));
        assert_eq!(
            spear_slot(&bar, 0, SpearSlot::Three, all),
            None,
            "a spear without Lunge"
        );
        assert_eq!(
            spear_slot(&bar, 0, SpearSlot::One, all),
            None,
            "a sword is no spear"
        );
        assert_eq!(
            spear_slot(&bar, 0, SpearSlot::Auto, |i| i != 4),
            Some(7),
            "Lunge on a stack without PIERCING_WEAPON is skipped"
        );
    }

    #[test]
    fn the_empty_slot_is_never_the_spear_slot() {
        let mut bar = vec![plain("stone"); 9];
        bar[3] = SlotStack::default();
        bar[6] = SlotStack::default();
        assert_eq!(empty_slot(&bar, 3), Some(6));
        assert_eq!(empty_slot(&bar, 0), Some(3));
        bar[6] = plain("stone");
        assert_eq!(empty_slot(&bar, 3), None);
    }

    #[test]
    fn the_charge_gate_is_the_servers_less_a_tick() {
        assert!(charged(0.0, 5.0, 1.0), "an empty hand never fails");
        assert!(!charged(0.0, 13.0, 1.0));
        assert!(!charged(8.0 / 13.0, 13.0, 1.0), "8 + 4 is short of 13");
        assert!(charged(9.0 / 13.0, 13.0, 1.0), "9 + 4 reaches 13");
        assert!(charged(0.0, 20.0, 0.0), "no minimum charge");
    }
}
