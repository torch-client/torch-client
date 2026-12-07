use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use super::registry::{Id, reach as setting};
use super::store;

const ENTITY_TOLERANCE: f32 = 3.0;
const BLOCK_TOLERANCE: f32 = 1.0;
const CAP_SLACK: f32 = 0.1;

static ENTITY: AtomicU32 = AtomicU32::new(0);
static BLOCK: AtomicU32 = AtomicU32::new(0);
static ROLLED: AtomicBool = AtomicBool::new(false);

fn reroll() {
    let s = store();
    let chance = s.num(setting::CHANCE);
    let hit = chance >= 100.0 || super::roll(0.0, 100.0) < chance;
    let (entity, block) = if hit {
        let (lo, hi) = s.range(setting::ENTITY);
        let entity = super::roll(lo, hi);
        let (lo, hi) = s.range(setting::BLOCK);
        (entity, super::roll(lo, hi))
    } else {
        (0.0, 0.0)
    };
    ENTITY.store(entity.to_bits(), Relaxed);
    BLOCK.store(block.to_bits(), Relaxed);
    ROLLED.store(true, Relaxed);
}

pub fn on_attack() {
    if store().enabled(Id::Reach) {
        reroll();
    }
    super::hitboxes::on_attack();
}

pub fn bonus() -> (f64, f64) {
    let s = store();
    if !s.enabled(Id::Reach) {
        return (0.0, 0.0);
    }
    if !ROLLED.load(Relaxed) {
        reroll();
    }
    let mut entity = f32::from_bits(ENTITY.load(Relaxed));
    let mut block = f32::from_bits(BLOCK.load(Relaxed));
    if s.flag(setting::VANILLA_CAP) {
        let margin = super::hitboxes::current() * 3f32.sqrt();
        entity = entity.min(ENTITY_TOLERANCE - CAP_SLACK - margin).max(0.0);
        block = block.min(BLOCK_TOLERANCE - CAP_SLACK).max(0.0);
    }
    (f64::from(entity), f64::from(block))
}
