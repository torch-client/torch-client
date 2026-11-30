/// Lunge Swap — attribute-swapping macro for spears.
///
/// Mechanic (MC-28289 / attribute-swapping exploit):
///   The server evaluates the attack-speed threshold from the item held *before*
///   a slot change, but grants the Lunge effect from the item held *after* the
///   change.  Swapping away from a fast carrier (empty slot = 5-tick recharge)
///   to the spear in the same tick fires a Lunge jab at the carrier's rate
///   instead of the spear's normal 13–23-tick rate.
///
/// Sequence each key-press:
///   1. Switch to the spear slot.
///   2. Send the stab packet (`ServerboundPlayerAction { action: Stab, … }`).
///   3. Swing the main hand animation.
///   4. Reset only the attack ticker (not the swap ticker) so the carrier's
///      charge reads against the carrier's delay next time.
///   5. After one tick, switch back to the carrier slot.
///
/// The module is registered under `Combat / Normal`.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;

use super::registry::{Id, lunge_swap as setting, options};
use super::{Edge, Phase, store};
use crate::client::tracking::game_time;
use crate::items::kinetic;
use crate::session::{Gamemode, SharedMutex};

// ── Carrier-slot options ─────────────────────────────────────────────────────

options! {
    pub enum CarrierSlot {
        /// Keep whatever you were holding; use the empty-slot fast path only
        /// when the spear is already in hand.
        Empty = "Empty slot",
        One   = "1",
        Two   = "2",
        Three = "3",
        Four  = "4",
        Five  = "5",
        Six   = "6",
        Seven = "7",
        Eight = "8",
        Nine  = "9",
    }
}

options! {
    pub enum SpearSlot {
        Auto  = "Auto",
        One   = "1",
        Two   = "2",
        Three = "3",
        Four  = "4",
        Five  = "5",
        Six   = "6",
        Seven = "7",
        Eight = "8",
        Nine  = "9",
    }
}

// ── Module-level edge + state ─────────────────────────────────────────────────

/// Set by the input system when the KEY binding fires; consumed each tick.
static TRIGGERED: AtomicBool = AtomicBool::new(false);

/// Called by `renderer::input::poll_module_binds` when the KEY is pressed.
pub fn press() {
    TRIGGERED.store(true, Relaxed);
}

static EDGE: Edge = Edge::new(Id::LungeSwap);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    /// Phase of the swap-stab-restore sequence.
    phase: Phase2,
    /// Hotbar slot we swapped away from (carrier); restore after the stab.
    restore: Option<u8>,
    /// Spear slot we switched to for the stab.
    spear: Option<u8>,
    /// Sound to play when the stab fires (read while still on the spear slot).
    pending_sound: Option<azalea_registry::builtin::SoundEvent>,
}

/// Two-phase state machine so the slot-change packet always precedes the stab.
///
/// On the tick the key fires:
///   1. Switch to spear slot → `ensure_has_sent_carried_item` will flush the
///      slot-change packet at end of this tick.
///   2. Record `SlotSwitched(now)` so the stab fires *next* tick (after the
///      slot packet has gone out).
///
/// Next tick:
///   3. `now > switched_at` → send the stab, record `StabSent(now)`.
///
/// Tick after that:
///   4. `now > stab_at` → restore carrier slot.
#[derive(Clone, Copy, Debug)]
enum Phase2 {
    Idle,
    /// Slot switched on `tick`; stab deferred until the following tick.
    SlotSwitched { switched_at: i64 },
    /// Stab sent on `tick`; restore deferred until the following tick.
    StabSent { stab_at: i64 },
}

impl Run {
    const IDLE: Run = Run {
        phase: Phase2::Idle,
        restore: None,
        spear: None,
        pending_sound: None,
    };
}

// ── Public surface ────────────────────────────────────────────────────────────

pub fn enabled() -> bool {
    store().enabled(Id::LungeSwap)
}

/// Called every tick by `play::interaction::handle_interaction`.
/// Returns `true` if a stab was sent this tick (so callers can gate other
/// attack paths — mirrors the bool returns in `auto_mine::tick` etc.).
pub fn tick(bot: &Client, shared: &SharedMutex) -> bool {
    let s = store();
    match EDGE.poll(&s) {
        Phase::Off => return false,
        Phase::Stopped => {
            // Restore the carrier slot if we were mid-swap when disabled.
            let mut run = RUN.lock().unwrap();
            if !matches!(run.phase, Phase2::Idle) {
                if let (Some(restore), Some(spear)) = (run.restore, run.spear) {
                    if bot.selected_hotbar_slot().is_ok_and(|slot| slot == spear) {
                        let _ = bot.set_selected_hotbar_slot(restore);
                    }
                }
            }
            *run = Run::IDLE;
            return false;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = game_time();
    let mut run = RUN.lock().unwrap();

    // ── Phase state machine ───────────────────────────────────────────────────
    match run.phase {
        Phase2::SlotSwitched { switched_at } if now > switched_at => {
            // Slot packet has gone out; send the stab this tick.
            let sound = run.pending_sound.take();
            crate::play::spear::stab(bot, shared, sound);
            run.phase = Phase2::StabSent { stab_at: now };
            return true;
        }
        Phase2::SlotSwitched { .. } => {
            // Still the same tick as the slot switch; wait.
            return false;
        }
        Phase2::StabSent { stab_at } if now > stab_at => {
            // Restore carrier slot one tick after the stab.
            if let (Some(restore), Some(spear)) = (run.restore, run.spear) {
                if bot.selected_hotbar_slot().is_ok_and(|s| s == spear) {
                    let _ = bot.set_selected_hotbar_slot(restore);
                }
            }
            *run = Run::IDLE;
            return false;
        }
        Phase2::StabSent { .. } => {
            // Still the same tick as the stab; wait.
            return false;
        }
        Phase2::Idle => {}
    }

    // ── Gate checks ──────────────────────────────────────────────────────────
    // Consume the atomic flag set by poll_module_binds.
    if !TRIGGERED.swap(false, Relaxed) {
        return false;
    }

    let (spear_choice, carrier_choice, food, attack_strength, attack_delay) = {
        let st = shared.lock().unwrap();
        if !st.in_world
            || st.screen_open
            || st.session.dead
            || st.session.gamemode == Gamemode::Spectator
        {
            return false;
        }
        (
            s.choice(setting::SPEAR),
            s.choice(setting::CARRIER),
            st.session.food,
            st.session.attack_strength,
            st.session.attack_delay,
        )
    };

    // Lunge requires food > 6 (3 hunger bars) — same gate the server enforces.
    if food <= 6 {
        crate::log_debug!("lunge_swap", "skipped: food {food} ≤ 6");
        return false;
    }

    // Attack bar must be ready. `attack_strength` is the carrier's cooldown
    // fraction; 1.0 = fully charged.  We allow 0.95+ to match the server's
    // threshold (same as AutoMace's default).
    let threshold = s.num(setting::COOLDOWN) / 100.0;
    if attack_strength < threshold {
        crate::log_debug!(
            "lunge_swap",
            "skipped: cooldown {:.2} < {:.2}",
            attack_strength,
            threshold
        );
        return false;
    }

    // ── Find spear slot ───────────────────────────────────────────────────────
    let hotbar = {
        let st = shared.lock().unwrap();
        st.session.hotbar.clone()
    };
    let current_slot = match bot.selected_hotbar_slot() {
        Ok(s) => s,
        Err(_) => return false,
    };

    let spear_slot = find_spear(&hotbar, current_slot, spear_choice);
    let Some(spear_slot) = spear_slot else {
        crate::log_debug!("lunge_swap", "skipped: no spear in hotbar");
        return false;
    };

    // ── Resolve carrier slot ──────────────────────────────────────────────────
    // "Empty slot" uses a hotbar slot with nothing in it, which recharges in
    // 5 ticks — the fastest possible attack speed.
    let carrier_slot = resolve_carrier(&hotbar, current_slot, spear_slot, carrier_choice);
    let Some(carrier_slot) = carrier_slot else {
        crate::log_debug!("lunge_swap", "skipped: no carrier slot found");
        return false;
    };

    // ── Execute: switch → spear, defer stab to next tick ────────────────────
    // The stab packet (ServerboundPlayerAction { action: Stab }) is sent via
    // client/outbox, which flushes `.before(azalea::inventory::ensure_has_sent_carried_item)`.
    // The slot-change packet only goes out inside `ensure_has_sent_carried_item`, so
    // sending the stab in the same tick as the slot switch would reach the server
    // before the carrier change.  We switch slots here and defer the stab to the
    // following tick, by which point the slot packet has already been flushed.
    if current_slot != spear_slot {
        let _ = bot.set_selected_hotbar_slot(spear_slot);
    }

    // Read the use_sound now while we can confirm we're on the spear slot.
    let sound = bot
        .component::<azalea::entity::inventory::Inventory>()
        .ok()
        .and_then(|inv| {
            kinetic::kinetic(inv.held_item().as_present()?)?.use_sound
        });

    run.phase = Phase2::SlotSwitched { switched_at: now };
    run.restore = Some(carrier_slot);
    run.spear = Some(spear_slot);
    run.pending_sound = sound;

    crate::log_debug!(
        "lunge_swap",
        "slot switch: spear={spear_slot} carrier={carrier_slot} strength={attack_strength:.2} delay={attack_delay:.1}"
    );

    // Return false here — the stab hasn't fired yet; the phase machine will
    // fire it next tick and return true then.
    false
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Return the first hotbar slot that holds a spear or trident, respecting
/// the slot-choice setting.
fn find_spear(
    hotbar: &[crate::session::SlotStack],
    selected: u8,
    choice: SpearSlot,
) -> Option<u8> {
    let is_spear = |i: u8| -> bool {
        hotbar
            .get(i as usize)
            .is_some_and(|st| !st.is_empty() && is_spear_item(st.item))
    };
    match choice {
        SpearSlot::Auto if is_spear(selected) => Some(selected),
        SpearSlot::Auto => (0u8..9).find(|&i| is_spear(i)),
        fixed => {
            let i = fixed as u8 - 1; // enum values 1–9 → indices 0–8
            is_spear(i).then_some(i)
        }
    }
}

/// Return the carrier slot.  When `carrier_choice` is `Empty`, we prefer a
/// genuinely empty slot; otherwise we fall back to the fixed slot.
fn resolve_carrier(
    hotbar: &[crate::session::SlotStack],
    current: u8,
    spear: u8,
    choice: CarrierSlot,
) -> Option<u8> {
    match choice {
        CarrierSlot::Empty => {
            // Prefer a slot that is currently empty (fastest recharge).
            let empty = (0u8..9).find(|&i| {
                i != spear
                    && hotbar
                        .get(i as usize)
                        .is_some_and(|st| st.is_empty())
            });
            // Fall back to current slot even if it has an item — still better
            // than the spear's native delay.
            empty.or(Some(current).filter(|&c| c != spear))
        }
        fixed => {
            let i = fixed as u8 - 1;
            (i != spear).then_some(i)
        }
    }
}

/// True for every spear tier.  Tridents are excluded: they have different
/// mechanics (riptide, loyalty, impaling) and their own attack behaviour;
/// treating them as spears causes Auto selection to switch to a trident and
/// send a Stab packet, which the server rejects or mis-handles.
fn is_spear_item(item: &str) -> bool {
    matches!(
        item,
        "wooden_spear"
            | "stone_spear"
            | "copper_spear"
            | "iron_spear"
            | "golden_spear"
            | "diamond_spear"
            | "netherite_spear"
    )
}
