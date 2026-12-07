use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use azalea_registry::Registry;
use azalea_registry::builtin::EntityKind;

use super::kill_aura::weapons::weapon_of;
use super::registry::{Id, hitboxes as setting};
use super::store;

pub const OWNER: &str = "hitboxes";

static EXPAND: AtomicU32 = AtomicU32::new(0);
static ROLLED: AtomicBool = AtomicBool::new(false);

fn reroll() {
    let s = store();
    let chance = s.num(setting::CHANCE);
    let expand = if chance >= 100.0 || super::roll(0.0, 100.0) < chance {
        let (lo, hi) = s.range(setting::EXPAND);
        super::roll(lo, hi)
    } else {
        0.0
    };
    EXPAND.store(expand.to_bits(), Relaxed);
    ROLLED.store(true, Relaxed);
}

pub(super) fn on_attack() {
    if store().enabled(Id::Hitboxes) {
        reroll();
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::Hitboxes)
}

pub fn current() -> f32 {
    if !enabled() {
        return 0.0;
    }
    if !ROLLED.load(Relaxed) {
        reroll();
    }
    f32::from_bits(EXPAND.load(Relaxed))
}

pub fn expand_for_held(held: &str) -> f64 {
    let expand = current();
    if expand <= 0.0 {
        return 0.0;
    }
    let s = store();
    if s.flag(setting::ONLY_ON_WEAPON)
        && !weapon_of(held).is_some_and(|w| super::kill_aura::HITBOX_WEAPONS.key_enabled(w as u32))
    {
        return 0.0;
    }
    f64::from(expand)
}

pub fn widens(kind: EntityKind, name: Option<&str>) -> bool {
    if !super::entities::HITBOXES.key_enabled(kind.to_u32()) {
        return false;
    }
    !(store().flag(setting::IGNORE_FRIENDS) && name.is_some_and(super::friends::is_friend))
}

pub fn show() -> bool {
    enabled() && store().flag(setting::SHOW)
}
