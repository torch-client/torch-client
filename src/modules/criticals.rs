use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use super::mace_kill;
use super::registry::{Id, criticals as setting, options};
use super::store;

options! {
    pub enum CritMode {
        None = "None",
        Packet = "Packet",
        Bypass = "Bypass",
        Jump = "Jump",
        MiniJump = "Mini jump",
    }
}

const PACKET: &[f64] = &[0.0625, 0.0];

const BYPASS: &[f64] = &[0.11, 0.1100013579, 0.0000013579];

const SMASH_HEIGHT: f64 = 1.501;

pub const SMASH_HOP: Hops = Hops {
    heights: [0.0, SMASH_HEIGHT, 0.0],
    len: 3,
};

pub const MINI_JUMP_SPEED: f64 = 0.25;
pub const MINI_JUMP_WAIT: u32 = 4;

static KILL_AURA_TARGET: AtomicI32 = AtomicI32::new(NO_TARGET);
const NO_TARGET: i32 = i32::MIN;

pub fn enabled() -> bool {
    let s = store();
    s.enabled(Id::Criticals) || s.enabled(Id::MaceKill)
}

pub fn publish_kill_aura_target(id: Option<i32>) {
    KILL_AURA_TARGET.store(id.unwrap_or(NO_TARGET), Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Plan {
    Nothing,
    Hops(Hops),
    Hold(CritMode),
    OneHit(mace_kill::OneHit),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hops {
    pub(super) heights: [f64; 3],
    pub(super) len: usize,
}

impl Hops {
    fn of(heights: &[f64]) -> Hops {
        let mut h = [0.0; 3];
        h[..heights.len()].copy_from_slice(heights);
        Hops {
            heights: h,
            len: heights.len(),
        }
    }

    pub fn heights(&self) -> &[f64] {
        &self.heights[..self.len]
    }

    pub(crate) fn truncate(&mut self, len: usize) {
        self.len = self.len.min(len.max(1));
    }

    pub fn top(&self) -> f64 {
        self.heights[self.len - 1]
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub mace: bool,
    pub gliding: bool,
    pub unsteady: bool,
    pub cobweb: bool,
    pub living: bool,
    pub blocked: bool,
    pub target: Option<i32>,
    pub holding: bool,
}

pub fn plan(a: Attack) -> Plan {
    let s = store();
    let crits = s.enabled(Id::Criticals);
    let smash = crits && s.flag(setting::SMASH);
    if a.mace && (s.enabled(Id::MaceKill) || (smash && s.flag(setting::ONE_HIT))) {
        if a.gliding {
            return Plan::Nothing;
        }
        if !a.living || a.target.is_none() || (a.blocked && mace_kill::skip_blocked()) {
            return Plan::Nothing;
        }
        return Plan::OneHit(mace_kill::settings());
    }
    if !crits {
        return Plan::Nothing;
    }
    if a.mace && smash {
        if a.gliding {
            return Plan::Nothing;
        }
        let up = SMASH_HEIGHT + s.num(setting::HEIGHT) as f64;
        return Plan::Hops(Hops::of(&[0.0, up, 0.0]));
    }
    let mode = s.choice(setting::MODE);
    let held = matches!(mode, CritMode::Jump | CritMode::MiniJump);
    if a.unsteady || (held && a.cobweb) || !a.living {
        return Plan::Nothing;
    }
    if s.flag(setting::ONLY_KILL_AURA)
        && a.target.is_none_or(|t| t != KILL_AURA_TARGET.load(Relaxed))
    {
        return Plan::Nothing;
    }
    match mode {
        CritMode::None => Plan::Nothing,
        CritMode::Packet => Plan::Hops(Hops::of(PACKET)),
        CritMode::Bypass => Plan::Hops(Hops::of(BYPASS)),
        CritMode::Jump | CritMode::MiniJump if a.holding || a.target.is_none() => Plan::Nothing,
        CritMode::Jump | CritMode::MiniJump => Plan::Hold(mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hops_keep_their_order_and_length() {
        assert_eq!(Hops::of(PACKET).heights(), PACKET);
        assert_eq!(Hops::of(BYPASS).heights(), BYPASS);
        assert_eq!(Hops::of(&[0.0, 1.501, 0.0]).heights(), &[0.0, 1.501, 0.0]);
    }
}
