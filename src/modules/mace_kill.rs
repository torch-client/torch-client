use super::criticals::Hops;
use super::registry::{Id, mace_kill as setting, options};
use super::store;
use crate::util::combat::{self, Defense};

options! {
    pub enum MaceKillServer {
        Vanilla = "Vanilla",
        Paper = "Paper",
    }
}

const VANILLA_PACKETS: u32 = 5;

const VANILLA_BUDGET: f64 = 100.0;

const MAX_FALL: f64 = 169.0;

const POPPED: f32 = 9.0;

pub fn enabled() -> bool {
    store().enabled(Id::MaceKill)
}

pub fn skip_blocked() -> bool {
    store().flag(setting::SKIP_BLOCKED)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneHit {
    pub spare: u32,
    pub fall: f64,
    pub attacks: usize,
    pub increase: f64,
    pub offset: Option<(f64, f64)>,
    pub swing: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Swing {
    pub base: f32,
    pub charge: f32,
    pub recharge: f32,
    pub crit: bool,
    pub density: u32,
    pub breach: u32,
}

impl OneHit {
    pub fn falls(&self, totems: usize, swing: &Swing, def: &Defense) -> Hops {
        let hits = (1 + totems).min(self.attacks).clamp(1, 3);
        let mut falls = Hops {
            heights: [self.fall, 0.0, 0.0],
            len: 1,
        };
        let mut last = combat::smash_hit(
            swing.base,
            swing.charge,
            swing.crit,
            self.fall,
            swing.density,
        );
        let follow =
            |fall: f64| combat::smash_hit(swing.base, swing.recharge, false, fall, swing.density);
        let dealt = |extra: f32| {
            if extra <= 0.0 {
                return 0.0;
            }
            let armored = combat::after_armor_breach(extra, def.armor, def.toughness, swing.breach);
            combat::after_magic(armored, None, def.melee)
        };
        for i in 1..hits {
            let mut fall = (falls.heights[i - 1] + self.increase).min(MAX_FALL);
            while fall < MAX_FALL && dealt(follow(fall) - last) <= POPPED {
                fall += 1.0;
            }
            if follow(fall) <= last {
                break;
            }
            falls.heights[i] = fall;
            falls.len = i + 1;
            last = follow(fall);
        }
        falls
    }

    pub fn sides(side: f64) -> [(f64, f64); 8] {
        [
            (side, 0.0),
            (-side, 0.0),
            (0.0, side),
            (0.0, -side),
            (side, side),
            (-side, -side),
            (-side, side),
            (side, -side),
        ]
    }
}

pub fn settings() -> OneHit {
    let s = store();
    let spare = s.num(setting::SPARE).round().max(0.0) as u32;
    let mut fall = s.num(setting::FALL).round() as f64;
    let mut attacks = if s.flag(setting::TOTEM) {
        (s.num(setting::HITS).round() as usize).clamp(1, 3)
    } else {
        1
    };
    if s.choice(setting::SERVER) == MaceKillServer::Vanilla {
        fall = fall.min(vanilla_reach(spare));
        attacks = 1;
    }
    OneHit {
        spare,
        fall,
        attacks,
        increase: s.num(setting::STEP).round() as f64,
        offset: s.flag(setting::OFFSET).then(|| {
            (
                s.num(setting::OFFSET_SIDE) as f64,
                s.num(setting::OFFSET_UP) as f64,
            )
        }),
        swing: s.flag(setting::SWING),
    }
}

fn vanilla_reach(spare: u32) -> f64 {
    let n = spare + 1;
    let counted = if n > VANILLA_PACKETS { 1 } else { n };
    (VANILLA_BUDGET * counted as f64).sqrt().floor()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NETHERITE: Defense = Defense {
        armor: 20.0,
        toughness: 12.0,
        protection: 16.0,
        melee: 16.0,
        resistance: None,
    };

    fn sample(attacks: usize) -> OneHit {
        OneHit {
            spare: 8,
            fall: 49.0,
            attacks,
            increase: 9.0,
            offset: None,
            swing: true,
        }
    }

    const SWING: Swing = Swing {
        base: 6.0,
        charge: 1.0,
        recharge: 0.015,
        crit: true,
        density: 0,
        breach: 0,
    };

    #[test]
    fn vanilla_reach_follows_the_packet_count() {
        assert_eq!(vanilla_reach(4), 22.0);
        assert_eq!(vanilla_reach(1), 14.0);
        assert_eq!(vanilla_reach(5), 10.0);
    }

    #[test]
    fn no_totem_means_one_hit() {
        assert_eq!(sample(3).falls(0, &SWING, &NETHERITE).heights(), &[49.0]);
        assert_eq!(sample(1).falls(2, &SWING, &NETHERITE).heights(), &[49.0]);
    }

    #[test]
    fn follow_ups_beat_the_hit_before_by_a_pop() {
        let falls = sample(3).falls(2, &SWING, &NETHERITE);
        let h = falls.heights();
        assert_eq!(h.len(), 3);
        let first = combat::smash_hit(6.0, 1.0, true, h[0], 0);
        let mut last = first;
        for &fall in &h[1..] {
            assert!(fall >= 58.0);
            let hit = combat::smash_hit(6.0, 0.015, false, fall, 0);
            assert!(hit > last);
            last = hit;
        }
    }
}
