use std::cmp::Ordering;
use std::sync::Mutex;

use crate::modules::MS_PER_TICK;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub(in crate::modules) enum Owner {
    Clutch,
    Potion,
    Shield,
    Dodge,
    EscapeWeb,
    Pearl,
    WindCharge,
    ElytraSwap,
    FastElytra,
    Eat,
    Mace,
    Dtap,
    SafeAnchor,
    Crystal,
    Anchor,
    Cart,
    Spear,
    Web,
    Aura,
}

const COUNT: usize = Owner::Aura as usize + 1;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Rank {
    Own,
    Smash,
    Attack,
    Aura,
}

impl Owner {
    fn rank(self) -> Rank {
        use Owner::*;
        match self {
            Clutch | Potion | Shield | Dodge | EscapeWeb | Pearl | WindCharge | ElytraSwap
            | FastElytra | Eat => Rank::Own,
            Mace => Rank::Smash,
            Dtap | SafeAnchor | Crystal | Anchor | Cart | Spear | Web => Rank::Attack,
            Aura => Rank::Aura,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(in crate::modules) enum Hold {
    Working,
    Committed,
    Locked,
}

pub(in crate::modules) const ANY: f32 = f32::INFINITY;
const KEEP: f32 = 1.25;
const STALL: u32 = 60;
const COOLDOWN: f32 = 10.0;

#[derive(Clone, Copy)]
struct Claim {
    at: i64,
    hold: Hold,
    worth: f32,
    idle: u32,
}

const NONE: Claim = Claim {
    at: i64::MIN,
    hold: Hold::Working,
    worth: 0.0,
    idle: 0,
};

struct Table {
    claims: [Claim; COUNT],
    last: Option<Owner>,
}

static TABLE: Mutex<Table> = Mutex::new(Table {
    claims: [NONE; COUNT],
    last: None,
});

const OWNERS: [Owner; COUNT] = [
    Owner::Clutch,
    Owner::Potion,
    Owner::Shield,
    Owner::Dodge,
    Owner::EscapeWeb,
    Owner::Pearl,
    Owner::WindCharge,
    Owner::ElytraSwap,
    Owner::FastElytra,
    Owner::Eat,
    Owner::Mace,
    Owner::Dtap,
    Owner::SafeAnchor,
    Owner::Crystal,
    Owner::Anchor,
    Owner::Cart,
    Owner::Spear,
    Owner::Web,
    Owner::Aura,
];

impl Table {
    fn live(&self, o: Owner, now: i64) -> Option<Claim> {
        let c = self.claims[o as usize];
        let fresh = now.saturating_sub(c.at) <= 1;
        let stalled = o.rank() == Rank::Attack && c.idle > STALL;
        (fresh && !stalled).then_some(c)
    }

    fn weighed(&self, o: Owner, worth: f32) -> f32 {
        if self.last == Some(o) {
            worth * KEEP
        } else {
            worth
        }
    }

    fn blocker(&self, me: Owner, now: i64, worth: f32) -> Option<Owner> {
        let own = self.live(me, now).filter(|c| c.hold >= Hold::Committed);
        let locked = own.is_some_and(|c| c.hold == Hold::Locked);
        OWNERS.into_iter().filter(|&o| o != me).find(|&o| {
            let Some(c) = self.live(o, now) else {
                return false;
            };
            if locked || c.hold == Hold::Locked {
                return !locked;
            }
            let fixed = c.hold == Hold::Committed;
            match o.rank().cmp(&me.rank()) {
                Ordering::Greater => false,
                Ordering::Less => fixed || me.rank() != Rank::Aura,
                Ordering::Equal if fixed != own.is_some() => fixed,
                Ordering::Equal => {
                    let ours = self.weighed(me, own.map_or(worth, |c| c.worth));
                    let theirs = self.weighed(o, c.worth);
                    theirs > ours || (theirs == ours && (o as u8) < (me as u8))
                }
            }
        })
    }
}

pub(in crate::modules) fn claim(owner: Owner, now: i64, hold: Hold, worth: f32) {
    let mut t = TABLE.lock().unwrap();
    let old = t.claims[owner as usize];
    let idle = match now.saturating_sub(old.at) {
        0 => old.idle,
        1 => old.idle + 1,
        _ => 0,
    };
    t.claims[owner as usize] = Claim {
        at: now,
        hold,
        worth,
        idle,
    };
}

pub(in crate::modules) fn commit(owner: Owner, now: i64) {
    claim(owner, now, Hold::Committed, 0.0);
}

pub(in crate::modules) fn taken(me: Owner, now: i64, worth: f32) -> bool {
    waits_for(me, now, worth).is_some()
}

pub(in crate::modules) fn waits_for(me: Owner, now: i64, worth: f32) -> Option<Owner> {
    let mut t = TABLE.lock().unwrap();
    let by = t.blocker(me, now, worth);
    if by.is_some() {
        t.claims[me as usize].idle = 0;
    } else if me.rank() == Rank::Attack && worth.is_finite() {
        t.last = Some(me);
    }
    by
}

pub(in crate::modules) fn acted(owner: Owner) {
    TABLE.lock().unwrap().claims[owner as usize].idle = 0;
}

pub(in crate::modules) fn holder(now: i64) -> Option<Owner> {
    let t = TABLE.lock().unwrap();
    OWNERS.into_iter().find(|&o| {
        t.live(o, now)
            .is_some_and(|c| t.blocker(o, now, c.worth).is_none())
    })
}

pub(in crate::modules) fn worth(damage: f32, fixed: f32, delays: &[(f32, f32)]) -> f32 {
    let ticks = fixed
        + delays
            .iter()
            .map(|&(lo, hi)| (lo + hi) * 0.5 / MS_PER_TICK)
            .sum::<f32>();
    damage / ticks.max(COOLDOWN) * (1000.0 / MS_PER_TICK)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(claims: &[(Owner, Hold, f32)]) -> Table {
        let mut t = Table {
            claims: [NONE; COUNT],
            last: None,
        };
        for &(o, hold, worth) in claims {
            t.claims[o as usize] = Claim {
                at: 100,
                hold,
                worth,
                idle: 0,
            };
        }
        t
    }

    #[test]
    fn owners_are_listed_in_order() {
        for (i, o) in OWNERS.into_iter().enumerate() {
            assert_eq!(o as usize, i);
        }
    }

    #[test]
    fn the_better_move_goes_first() {
        let t = table(&[
            (Owner::Crystal, Hold::Working, 10.0),
            (Owner::Cart, Hold::Working, 20.0),
        ]);
        assert_eq!(t.blocker(Owner::Crystal, 100, 10.0), Some(Owner::Cart));
        assert_eq!(t.blocker(Owner::Cart, 100, 20.0), None);
    }

    #[test]
    fn a_committed_move_is_finished() {
        let t = table(&[
            (Owner::Crystal, Hold::Working, 50.0),
            (Owner::Cart, Hold::Committed, 0.0),
        ]);
        assert_eq!(t.blocker(Owner::Crystal, 100, 50.0), Some(Owner::Cart));
        assert_eq!(t.blocker(Owner::Cart, 100, 0.0), None);
    }

    #[test]
    fn a_stronger_rank_interrupts_but_not_a_locked_hit() {
        let t = table(&[
            (Owner::Potion, Hold::Committed, 0.0),
            (Owner::Cart, Hold::Committed, 0.0),
        ]);
        assert_eq!(t.blocker(Owner::Cart, 100, 0.0), Some(Owner::Potion));
        let t = table(&[(Owner::Mace, Hold::Locked, 0.0)]);
        assert_eq!(t.blocker(Owner::Potion, 100, ANY), Some(Owner::Mace));
    }

    #[test]
    fn kill_aura_only_waits_for_what_is_under_way() {
        let t = table(&[(Owner::Crystal, Hold::Working, 50.0)]);
        assert_eq!(t.blocker(Owner::Aura, 100, ANY), None);
        let t = table(&[(Owner::Cart, Hold::Committed, 0.0)]);
        assert_eq!(t.blocker(Owner::Aura, 100, ANY), Some(Owner::Cart));
    }

    #[test]
    fn a_claim_lapses_and_a_stalled_one_does_not_count() {
        let mut t = table(&[(Owner::Cart, Hold::Committed, 0.0)]);
        assert!(t.live(Owner::Cart, 101).is_some());
        assert!(t.live(Owner::Cart, 102).is_none());
        t.claims[Owner::Cart as usize].idle = STALL + 1;
        assert!(t.live(Owner::Cart, 100).is_none());
    }

    #[test]
    fn someone_always_has_the_hands() {
        let holds = [Hold::Working, Hold::Committed, Hold::Locked];
        for a in OWNERS {
            for b in OWNERS {
                for (ha, hb) in holds
                    .into_iter()
                    .flat_map(|x| holds.into_iter().map(move |y| (x, y)))
                {
                    if a == b || (ha, hb) == (Hold::Locked, Hold::Locked) {
                        continue;
                    }
                    let mut t = table(&[
                        (Owner::Web, Hold::Working, 11.0),
                        (a, ha, 10.0),
                        (b, hb, 12.0),
                    ]);
                    t.last = Some(Owner::Web);
                    let free = OWNERS.into_iter().any(|o| {
                        t.live(o, 100)
                            .is_some_and(|c| t.blocker(o, 100, c.worth).is_none())
                    });
                    assert!(free, "{a:?} {ha:?} {b:?} {hb:?}");
                }
            }
        }
    }
}
