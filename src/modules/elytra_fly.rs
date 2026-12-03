use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea_inventory::ItemStack;
use azalea_inventory::components::{EquipmentSlot, Glider};

use super::registry::{Id, elytra_fly as setting, options};
use super::{Edge, Phase, store};
use crate::play::interaction::{is_using_item, select_hotbar_slot, send_use_item, swing_hand};
use crate::session::{InteractionHand, SharedMutex};
use crate::util::mth::wrap_degrees;

options! {
    pub enum ElytraMode {
        Vanilla = "Vanilla",
        Packet = "Packet",
        Pitch40 = "Pitch40",
        Bounce = "Bounce",
    }
}

options! {
    pub enum YawLock {
        None = "None",
        Smart = "Smart",
        Simple = "Simple",
    }
}

const CHEST_SLOT: u16 = 6;

const HOTBAR_START: u16 = 36;

static EDGE: Edge = Edge::new(Id::ElytraFly);

pub fn enabled() -> bool {
    store().enabled(Id::ElytraFly)
}

pub fn mode() -> Option<ElytraMode> {
    enabled().then(|| store().choice(setting::MODE))
}

pub fn chest_glider(inventory: &Inventory) -> bool {
    inventory
        .get_equipment(EquipmentSlot::Chest)
        .and_then(ItemStack::as_present)
        .is_some_and(|data| data.get_component::<Glider>().is_some())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PacketFlight {
    Idle,
    On(f32),
    Release,
}

static PACKET_HELD: AtomicBool = AtomicBool::new(false);

pub fn packet_flight(on_ground: bool, glider: bool) -> PacketFlight {
    let want = mode() == Some(ElytraMode::Packet) && glider && !on_ground;
    let held = PACKET_HELD.swap(want, Relaxed);
    if want {
        PacketFlight::On(store().num(setting::HORIZONTAL_SPEED) / 20.0)
    } else if held {
        PacketFlight::Release
    } else {
        PacketFlight::Idle
    }
}

pub fn packet_forcing() -> bool {
    PACKET_HELD.load(Relaxed)
}

const NO_ANGLE: u32 = 0x7FC0_0000;

static LOOK_YAW: AtomicU32 = AtomicU32::new(NO_ANGLE);
static LOOK_PITCH: AtomicU32 = AtomicU32::new(NO_ANGLE);
static LOOK_RATE: AtomicU32 = AtomicU32::new(0);
static HOVER_CLAMP: AtomicBool = AtomicBool::new(false);

const HOVER_PITCH: (f32, f32) = (-50.0, 20.0);

static KEYS: AtomicU8 = AtomicU8::new(0);

pub(crate) fn set_look(yaw: Option<f32>, pitch: Option<f32>, rate: f32) {
    let bits = |a: Option<f32>| a.map_or(NO_ANGLE, f32::to_bits);
    LOOK_YAW.store(bits(yaw), Relaxed);
    LOOK_PITCH.store(bits(pitch), Relaxed);
    LOOK_RATE.store(rate.to_bits(), Relaxed);
}

pub(crate) fn set_hover_clamp(on: bool) {
    HOVER_CLAMP.store(on, Relaxed);
}

pub(crate) fn set_keys(keys: u8) {
    KEYS.store(keys, Relaxed);
}

fn angle(bits: &AtomicU32) -> Option<f32> {
    let a = f32::from_bits(bits.load(Relaxed));
    (!a.is_nan()).then_some(a)
}

pub fn drives_camera() -> bool {
    enabled()
        && (LOOK_YAW.load(Relaxed) != NO_ANGLE
            || LOOK_PITCH.load(Relaxed) != NO_ANGLE
            || HOVER_CLAMP.load(Relaxed))
}

pub fn fly_keys() -> u8 {
    if enabled() { KEYS.load(Relaxed) } else { 0 }
}

pub fn look_step(yaw: f32, pitch: f32, dt: f32, d: (f32, f32)) -> (f32, f32) {
    let rate = f32::from_bits(LOOK_RATE.load(Relaxed));
    let want_yaw = angle(&LOOK_YAW).map(|mc| -mc - 180.0);
    let mut want_pitch = angle(&LOOK_PITCH).map(|mc| -mc);
    if HOVER_CLAMP.load(Relaxed) {
        let mc = want_pitch.map_or(-pitch, |p| -p);
        want_pitch = Some(-mc.clamp(HOVER_PITCH.0, HOVER_PITCH.1));
    }
    let rate = if rate > 0.0 { rate } else { HOVER_TURN };
    let dx = want_yaw.map_or(0.0, |w| {
        super::turn::step_capped(wrap_degrees(w - yaw), rate, dt)
    });
    let dy = want_pitch.map_or(0.0, |w| super::turn::step_capped(w - pitch, rate, dt));
    (d.0 - dx, d.1 - dy)
}

const HOVER_TURN: f32 = 360.0;

static TELEPORTED: AtomicBool = AtomicBool::new(false);

pub fn note_teleport() {
    if enabled() {
        TELEPORTED.store(true, Relaxed);
    }
}

pub(crate) fn take_teleport() -> bool {
    TELEPORTED.swap(false, Relaxed)
}

static FIREWORK_TICKS: AtomicI32 = AtomicI32::new(0);

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off | Phase::Stopped => return,
        Phase::Started => {
            FIREWORK_TICKS.store(0, Relaxed);
            if s.choice(setting::MODE) == ElytraMode::Pitch40 && !pitch40_may_start(bot, shared) {
                s.set_enabled(Id::ElytraFly, false);
                return;
            }
        }
        Phase::Running => {}
    }

    let hands_off = {
        let st = shared.lock().unwrap();
        if !st.in_world
            || st.session.dead
            || st.session.gamemode == crate::session::Gamemode::Spectator
        {
            return;
        }
        super::hands_off(&st)
    };

    if s.flag(setting::REPLENISH) {
        replenish(bot, s.num(setting::REPLENISH_SLOT) as u8);
    }
    if s.flag(setting::REPLACE) {
        replace(bot, s.num(setting::REPLACE_DURABILITY) as i32);
    }

    let steered = matches!(
        s.choice(setting::MODE),
        ElytraMode::Vanilla | ElytraMode::Packet
    );
    let gliding = bot.component::<FallFlying>().is_ok_and(|f| f.0);
    if steered && gliding && s.flag(setting::AUTO_PILOT) && s.flag(setting::USE_FIREWORKS) {
        if FIREWORK_TICKS.load(Relaxed) <= 0 && !hands_off && !is_using_item() {
            FIREWORK_TICKS.store((s.num(setting::FIREWORK_DELAY) * 20.0) as i32, Relaxed);
            use_firework(bot, shared);
        }
        FIREWORK_TICKS.fetch_sub(1, Relaxed);
    }
}

fn pitch40_may_start(bot: &Client, shared: &SharedMutex) -> bool {
    let s = store();
    let Ok(y) = bot.position().map(|p| p.y) else {
        return true;
    };
    let why = if y < f64::from(s.num(setting::PITCH40_UPPER)) {
        crate::lang::tr!("modmsg.elytra_fly.pitch40_upper")
    } else if y - 40.0 < f64::from(s.num(setting::PITCH40_LOWER)) {
        crate::lang::tr!("modmsg.elytra_fly.pitch40_lower")
    } else {
        return true;
    };
    super::chat_math::show_local_colored(
        &mut shared.lock().unwrap().session,
        why,
        crate::text::RED,
    );
    false
}

fn replenish(bot: &Client, slot: u8) {
    let from = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return;
        };
        let menu = &inv.inventory_menu;
        let rocket = |i: usize| {
            menu.slot(i)
                .and_then(ItemStack::as_present)
                .is_some_and(is_rocket)
        };
        if menu.hotbar_slots_range().any(&rocket) {
            return;
        }
        let Some(from) = menu
            .player_slots_without_hotbar_range()
            .find(|&i| rocket(i))
        else {
            return;
        };
        from as u16
    };
    crate::play::inventory_bridge::swap_with_hotbar(bot, from, slot.clamp(1, 9) - 1);
}

fn is_rocket(data: &azalea_inventory::ItemStackData) -> bool {
    data.kind == azalea_registry::builtin::ItemKind::FireworkRocket
}

fn replace(bot: &Client, threshold: i32) {
    let (from, borrow) = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return;
        };
        let menu = &inv.inventory_menu;
        let worn = menu.slot(CHEST_SLOT as usize);
        let is_glider = |st: &ItemStack| {
            st.as_present()
                .is_some_and(|d| d.get_component::<Glider>().is_some())
        };
        if !worn.is_some_and(|w| {
            is_glider(w) && super::auto_armor::uses_left(w).is_some_and(|u| u <= threshold)
        }) {
            return;
        }
        let spare = |i: &usize| {
            menu.slot(*i).is_some_and(|st| {
                is_glider(st) && super::auto_armor::uses_left(st).is_none_or(|u| u > threshold)
            })
        };
        let Some(from) = menu
            .hotbar_slots_range()
            .chain(menu.player_slots_without_hotbar_range())
            .find(spare)
        else {
            return;
        };
        (from as u16, inv.selected_hotbar_slot)
    };
    let swap = crate::play::inventory_bridge::swap_with_hotbar;
    if from >= HOTBAR_START {
        swap(bot, CHEST_SLOT, (from - HOTBAR_START) as u8);
    } else if swap(bot, from, borrow) {
        swap(bot, CHEST_SLOT, borrow);
        swap(bot, from, borrow);
    }
}

fn use_firework(bot: &Client, shared: &SharedMutex) {
    let (offhand, slot, selected) = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return;
        };
        let offhand = inv
            .get_equipment(EquipmentSlot::Offhand)
            .and_then(ItemStack::as_present)
            .is_some_and(is_rocket);
        let menu = &inv.inventory_menu;
        let slot = menu
            .hotbar_slots_range()
            .find(|&i| {
                menu.slot(i)
                    .and_then(ItemStack::as_present)
                    .is_some_and(is_rocket)
            })
            .map(|i| (i - HOTBAR_START as usize) as u8);
        (offhand, slot, inv.selected_hotbar_slot)
    };
    if offhand {
        send_use_item(bot, InteractionHand::Off);
        swing_hand(bot, shared, InteractionHand::Off);
        return;
    }
    let Some(slot) = slot else {
        return;
    };
    select_hotbar_slot(bot, slot);
    send_use_item(bot, InteractionHand::Main);
    swing_hand(bot, shared, InteractionHand::Main);
    select_hotbar_slot(bot, selected);
}
