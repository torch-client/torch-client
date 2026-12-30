use std::sync::Mutex;

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::Health;
use azalea_registry::builtin::ItemKind;

use super::auto_web::corners;
use super::lead::{self, Path};
use super::outline::Box3;
use super::reader::{self, Player, Use, eye_of};
use super::registry::{Id, spacing as setting};
use super::sent::{WALK_KEYS, box_distance, centre, keys_toward};
use super::steps::{Walker, peril};
use super::{Store, delay_ticks, roll, store};
use crate::session::{
    MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK, MOVE_SPRINT, SharedMutex,
};

const AHEAD: usize = 8;
const IN: f64 = 0.2;
const OUT: f64 = 0.4;
const FAR: f64 = 1.5;
const GIVE_UP: f64 = 16.0;
const POPPED: i64 = 20;
const BLOCKED: f64 = 0.15;
const DRIFT: f32 = 2.0;

const READ: usize = 12;
const FOES: usize = 3;
const CLOSE: f64 = 10.0;
const LEAD: usize = 8;
const REACH: f64 = 3.0;
const SURE: f64 = 2.9;
const SLACK: f64 = 0.15;
const CHARGED: f32 = 0.9;
const NEARER: f64 = 0.92;
const CLICK: f64 = 0.25;
const STAGGERED: f64 = 0.5;
const BUSY: f64 = 0.3;
const UNARMED: f64 = 0.4;
const TURNED: f64 = 0.2;
const RUN_UP: f64 = 1.25;
const CAUTION: (f64, f64) = (0.5, 2.0);
const LOSING: f64 = 1.5;
const PLACE: usize = 4;
const OFF: f64 = 0.15;
const SIDE: f64 = 0.05;
const KEEP: f64 = 0.08;
const PRESS: f64 = 0.01;

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    target: Option<(AzEntity, i64)>,
    side: f64,
    turns: i64,
    totem: bool,
    popped: i64,
    kept: Option<(f64, f64)>,
}

impl Run {
    const IDLE: Run = Run {
        target: None,
        side: 1.0,
        turns: 0,
        totem: false,
        popped: i64::MIN / 2,
        kept: None,
    };
}

pub fn enabled() -> bool {
    store().enabled(Id::Spacing)
}

pub fn observe(target: AzEntity) {
    if enabled() {
        RUN.lock().unwrap().target = Some((target, crate::client::tracking::client_ticks()));
    }
}

pub fn keys(bot: &Client, shared: &SharedMutex, yaw: f32, hand: u8, keys: u8) -> u8 {
    let s = store();
    let own = hand & (MOVE_BACK | MOVE_LEFT | MOVE_RIGHT) != 0;
    if own
        || (s.flag(setting::WITH_FORWARD) && hand & MOVE_FORWARD == 0)
        || super::hands_off(&shared.lock().unwrap())
    {
        return keys;
    }
    choose(bot, shared, s, yaw, hand).map_or(keys, |walk| keys & !(WALK_KEYS | MOVE_SPRINT) | walk)
}

fn choose(bot: &Client, shared: &SharedMutex, s: &Store, yaw: f32, hand: u8) -> Option<u8> {
    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    let (target, at) = run.target?;
    let follow = (s.num(setting::FOLLOW_TIME) * 20.0) as i64;
    let alive = bot
        .entity_component::<Health>(target)
        .is_ok_and(|h| h.0 > 0.0);
    if now - at > follow || !alive {
        run.target = None;
        return None;
    }
    let bounds = corners(&bot.entity_component::<Physics>(target).ok()?.bounding_box);
    let eye = bot.eye_position().ok()?;
    let eye = [eye.x, eye.y, eye.z];
    let far = box_distance(eye, bounds.0, bounds.1);
    if far > GIVE_UP {
        run.target = None;
        return None;
    }
    let me = Walker::read(bot, shared)?;

    let totem = bot.component::<Inventory>().is_ok_and(|inv| {
        inv.inventory_menu
            .slot(45)
            .is_some_and(|x| x.kind() == ItemKind::TotemOfUndying)
    });
    if std::mem::replace(&mut run.totem, totem) && !totem {
        run.popped = now;
    }
    let away = (s.flag(setting::EATING) && (super::auto_eat::eating() || super::eats(bot, shared)))
        || bot.health().is_ok_and(|h| h <= s.num(setting::LOW_HEALTH))
        || (s.flag(setting::TOTEM) && now - run.popped < POPPED);

    if now >= run.turns {
        let side = if roll(0.0, 1.0) < 0.5 { 1.0 } else { -1.0 };
        if side != run.side {
            run.kept = None;
        }
        run.side = side;
        run.turns = now + delay_ticks(s.range(setting::STRAFE_TIME)).max(1);
    }
    let want = f64::from(s.num(setting::DISTANCE));
    let on = if away || far < want - OUT {
        -1.0
    } else if far > want + IN {
        1.0
    } else {
        0.0
    };
    let strafes = s.flag(setting::STRAFE) && far < want + FAR;

    let mid = centre(bounds.0, bounds.1);
    let (dx, dz) = (mid[0] - eye[0], mid[2] - eye[2]);
    let long = dx.hypot(dz);
    if long < 1.0e-3 {
        return None;
    }
    let to = [dx / long, dz / long];
    let way = |on: f64, side: f64| {
        let keys =
            keys_toward(to[0] * on - to[1] * side, to[1] * on + to[0] * side, yaw).unwrap_or(0);
        if keys & MOVE_FORWARD != 0 && (on > 0.0 || hand & MOVE_SPRINT != 0) {
            keys | MOVE_SPRINT
        } else {
            keys
        }
    };
    let read = if s.flag(setting::READ) {
        Read::of(bot, shared, target, eye, now)
    } else {
        None
    };
    let world = bot.world().ok()?;
    let w = world.read();
    let held = hand & (MOVE_JUMP | MOVE_SNEAK);
    let calm = peril(&w, &me.path(&w, held, yaw, AHEAD)) + if me.on_ground { 0.0 } else { DRIFT };
    let step = |keys: u8| {
        let path = me.path(&w, keys | held, yaw, AHEAD);
        (peril(&w, &path) <= calm, moved(&path) >= BLOCKED)
    };
    if let Some(read) = read {
        let caution = f64::from(s.num(setting::CAUTION)) / 100.0;
        let sides: &[f64] = if strafes { &[0.0, 1.0, -1.0] } else { &[0.0] };
        let foes = read.forecast(&w, eye, now);
        let calm =
            peril(&w, &me.path(&w, held, yaw, READ)) + if me.on_ground { 0.0 } else { DRIFT };
        let mut best: Option<(f64, u8, (f64, f64))> = None;
        for on in [0.0, 1.0, -1.0] {
            for &side in sides {
                let keys = way(on, side);
                let path = me.path(&w, keys | held, yaw, READ);
                if peril(&w, &path) > calm {
                    continue;
                }
                let run_up = on > 0.0 && keys & MOVE_SPRINT != 0;
                let mine = Mine {
                    counts: if run_up { RUN_UP } else { 1.0 },
                    ..read.mine
                };
                let mut score = worth(
                    &path,
                    eye[1] - me.body.0[1],
                    &mine,
                    &foes,
                    want,
                    away,
                    caution,
                );
                if side == run.side && moved(&path) >= BLOCKED {
                    score += SIDE;
                }
                if run.kept == Some((on, side)) && (on, side) != (0.0, 0.0) {
                    score += KEEP;
                }
                if on > 0.0 && side == 0.0 && far > want + IN && !away {
                    score += PRESS;
                }
                if best.is_none_or(|(b, ..)| score > b) {
                    best = Some((score, keys, (on, side)));
                }
            }
        }
        let (keys, chosen) = best.map_or((0, (0.0, 0.0)), |(_, keys, chosen)| (keys, chosen));
        if chosen.1 != 0.0 {
            run.side = chosen.1;
        }
        run.kept = Some(chosen);
        return Some(keys);
    }
    run.kept = None;
    if strafes {
        for side in [run.side, -run.side] {
            let keys = way(on, side);
            if step(keys) == (true, true) {
                run.side = side;
                return Some(keys);
            }
        }
    }
    let straight = way(on, 0.0);
    Some(if on != 0.0 && step(straight).0 {
        straight
    } else {
        0
    })
}

fn moved(path: &[Box3]) -> f64 {
    match (path.first(), path.last()) {
        (Some(a), Some(b)) => (b.0[0] - a.0[0]).hypot(b.0[2] - a.0[2]),
        _ => 0.0,
    }
}

struct Read {
    target: Player,
    others: Vec<Player>,
    mine: Mine,
    lag: usize,
}

#[derive(Clone, Copy)]
struct Mine {
    ready: usize,
    lands: bool,
    counts: f64,
}

struct Foe {
    paths: Vec<Path>,
    lag: usize,
    ready: usize,
    reach: f64,
    threat: f64,
    target: bool,
}

impl Read {
    fn of(
        bot: &Client,
        shared: &SharedMutex,
        target: AzEntity,
        eye: [f64; 3],
        now: i64,
    ) -> Option<Read> {
        let target = reader::player(target)?;
        let lag = reader::lands_in(bot).min(LEAD);
        let mut others = reader::foes();
        others.retain(|p| p.id != target.id && p.far <= CLOSE && !p.motion.gliding);
        others.truncate(FOES - 1);
        let (strength, delay, axe) = {
            let st = shared.lock().unwrap();
            let held = st
                .session
                .hotbar
                .get(usize::from(st.session.hotbar_selected));
            (
                st.session.attack_strength,
                st.session.attack_delay,
                held.is_some_and(|x| reader::is_axe(x.item)),
            )
        };
        let ready = if strength > CHARGED {
            0
        } else {
            ((CHARGED - strength) * delay).floor().max(0.0) as usize + 1
        };
        let lands = axe || !target.blocks(eye, now + lag as i64);
        Some(Read {
            target,
            others,
            mine: Mine {
                ready,
                lands,
                counts: 1.0,
            },
            lag,
        })
    }

    fn forecast(&self, w: &azalea_world::World, eye: [f64; 3], now: i64) -> Vec<Foe> {
        let foe = |p: &Player, target: bool| {
            let losing = if target && p.known.fight.combo <= -2 && !p.known.fight.over(now) {
                LOSING
            } else {
                1.0
            };
            let busy = if matches!(p.using, Some((Use::Shield | Use::Eat | Use::Drink, _))) {
                BUSY
            } else {
                1.0
            };
            let armed = if super::triggerbot::is_weapon(p.main) {
                1.0
            } else {
                UNARMED
            };
            let turned = if p.faces(eye) { 1.0 } else { TURNED };
            Foe {
                paths: lead::forecast(
                    w,
                    p.body,
                    p.motion.speed,
                    p.motion.on_ground,
                    READ + self.lag,
                ),
                lag: self.lag,
                ready: p.charge.ready_in(now + self.lag as i64),
                reach: p.known.reach,
                threat: losing * busy * armed * turned,
                target,
            }
        };
        std::iter::once(foe(&self.target, true))
            .chain(self.others.iter().map(|p| foe(p, false)))
            .collect()
    }
}

fn within(gap: f64, sure: f64, most: f64) -> f64 {
    ((most - gap) / (most - sure).max(1.0e-6)).clamp(0.0, 1.0)
}

fn hit(ready: usize, steps: usize, chance: impl Fn(usize) -> f64) -> f64 {
    let (mut value, mut nearer, mut left) = (0.0, 1.0, 1.0);
    for step in 1..=steps {
        nearer *= NEARER;
        if step >= ready {
            let comes = left * CLICK * chance(step);
            value += nearer * comes;
            left -= comes;
        }
    }
    value
}

fn mean(foe: &Foe, f: impl Fn(&Path) -> f64) -> f64 {
    foe.paths.iter().map(|p| p.weight * f(p)).sum()
}

fn worth(
    path: &[Box3],
    eye: f64,
    mine: &Mine,
    foes: &[Foe],
    want: f64,
    away: bool,
    caution: f64,
) -> f64 {
    let Some(steps) = path.len().checked_sub(1) else {
        return 0.0;
    };
    let my_eye = |step: usize| {
        let (min, max) = path[step];
        [
            (min[0] + max[0]) * 0.5,
            min[1] + eye,
            (min[2] + max[2]) * 0.5,
        ]
    };
    let gap = |p: &Path, lag: usize, step: usize| {
        let at = p.boxes.get(step + lag).or(p.boxes.last());
        at.map_or(f64::INFINITY, |b| box_distance(my_eye(step), b.0, b.1))
    };

    let target = foes.iter().find(|f| f.target);
    let given = match target {
        Some(t) if mine.lands && !away => {
            mine.counts
                * hit(mine.ready, steps, |step| {
                    mean(t, |p| within(gap(p, 0, step), SURE, REACH))
                })
        }
        _ => 0.0,
    };
    let taken: f64 = foes
        .iter()
        .map(|foe| {
            let value = hit(foe.ready, steps, |step| {
                mean(foe, |p| {
                    let Some(b) = p.boxes.get(step + foe.lag).or(p.boxes.last()) else {
                        return 0.0;
                    };
                    let (min, max) = path[step];
                    within(
                        box_distance(eye_of(b), min, max),
                        foe.reach.min(REACH),
                        REACH + SLACK,
                    )
                })
            });
            let first = if foe.target && given > 0.0 {
                given / (given + value)
            } else {
                0.0
            };
            value * foe.threat * (1.0 - (1.0 - STAGGERED) * first)
        })
        .sum();
    let weigh = if away {
        CAUTION.1
    } else {
        CAUTION.0 + (CAUTION.1 - CAUTION.0) * caution.clamp(0.0, 1.0)
    };
    let far = target.map_or(want, |t| mean(t, |p| gap(p, t.lag, PLACE.min(steps))));
    let place = if away {
        far.min(GIVE_UP)
    } else {
        -(far - want).abs()
    };
    given - weigh * taken + OFF * place
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: f64 = 1.62;

    fn stands(x: f64) -> Box3 {
        ([x - 0.3, 0.0, -0.3], [x + 0.3, 1.8, 0.3])
    }

    fn walks(gap: f64, speed: f64) -> Vec<Box3> {
        (0..=READ)
            .map(|t| stands(gap + 0.3 + speed * t as f64))
            .collect()
    }

    fn foe(ready: usize) -> Foe {
        let paths = vec![Path {
            weight: 1.0,
            boxes: vec![stands(0.0); READ + 3],
        }];
        Foe {
            paths,
            lag: 2,
            ready,
            reach: SURE,
            threat: 1.0,
            target: true,
        }
    }

    fn best(gap: f64, mine: usize, theirs: usize, away: bool, caution: f64) -> f64 {
        let score = |speed: f64| {
            let mine = Mine {
                ready: mine,
                lands: true,
                counts: if speed < 0.0 { RUN_UP } else { 1.0 },
            };
            worth(
                &walks(gap, speed),
                EYE,
                &mine,
                &[foe(theirs)],
                2.8,
                away,
                caution,
            )
        };
        [0.0, -0.2, 0.2]
            .into_iter()
            .max_by(|a, b| score(*a).total_cmp(&score(*b)))
            .unwrap()
    }

    #[test]
    fn a_spent_swing_is_stepped_in_on() {
        assert_eq!(best(3.6, 0, READ, false, 0.5), -0.2);
        assert_eq!(best(3.6, 0, READ, false, 1.0), -0.2);
    }

    #[test]
    fn a_charged_enemy_is_stepped_away_from_while_spent() {
        assert_eq!(best(2.8, READ, 0, false, 0.5), 0.2);
        assert_eq!(best(2.8, READ, 0, false, 1.0), 0.2);
    }

    #[test]
    fn an_even_trade_is_up_to_caution() {
        assert_eq!(best(3.6, 0, 0, false, 0.5), -0.2);
        assert_eq!(best(3.6, 0, 0, false, 1.0), 0.0);
    }

    #[test]
    fn away_is_away() {
        for theirs in [0, READ] {
            assert_eq!(best(2.8, 0, theirs, true, 0.0), 0.2);
        }
    }

    #[test]
    fn a_blocked_hit_is_worth_nothing() {
        let path = walks(2.8, 0.0);
        let score = |lands: bool| {
            worth(
                &path,
                EYE,
                &Mine {
                    ready: 0,
                    lands,
                    counts: 1.0,
                },
                &[foe(READ)],
                2.8,
                false,
                0.5,
            )
        };
        assert!(score(true) > score(false) + 0.3);
    }

    #[test]
    fn a_nearer_hit_weighs_more() {
        let at = |ready: usize| hit(ready, READ, |_| 1.0);
        assert!(at(0) > at(5) && at(5) > at(READ) && at(READ) > 0.0);
        assert_eq!(at(READ + 1), 0.0);
        assert!(at(0) < 1.0);
    }
}
