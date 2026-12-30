use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use azalea::Client;
use azalea::Vec3 as AzVec3;
use azalea::attack::AttackQueued;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::{
    AbstractLivingUsingItem, AbstractLivingUsingOffhand, FallFlying, Sprinting,
};
use azalea::entity::{EntityKindComponent, Physics};
use azalea_registry::builtin::EntityKind;

use super::auto_totem::{Landing, landing};
use super::feedback::Feedback;
use super::hands::{self, Hold, Owner};
use super::hotbar::{HotbarSlot, Restore, held_or_first, pick_slot};
use super::kill_aura::weapons::{Weapon, weapon_of};
use super::lead::{forecast, track};
use super::outline::Box3;
use super::registry::{Id, auto_mace as setting, options};
use super::sent::{
    DIRS, Look, WALK_KEYS, box_distance, centre, cos_toward, eye_next_tick, look_at, ray_hits,
    sent_ray, view_vector,
};
use super::steps::{Walker, peril};
use super::turn::{Shape, SilentTurn};
use super::{Edge, Phase, Store, roll_range, store, turn};
use crate::session::{
    CameraAim, MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK, MOVE_SPRINT,
    SharedMutex, SlotStack,
};
use crate::util::fall::{AIR_FRICTION, airborne_path};

options! {
    pub enum AimPoint {
        Body = "Body",
        Head = "Head",
        Center = "Center",
        Nearest = "Nearest",
    }
}

pub(crate) const STUCK_TICKS: i64 = 5;

const HORIZON: usize = 60;

const MARGIN: usize = 1;

const LEAD: usize = 2;

const FAR: f64 = 1000.0;

const TARGET_SLACK: f64 = 0.5;

const SPRINT_TICKS: usize = 2;

const STOP_SPRINT_LEAD: usize = SPRINT_TICKS + 4;

const STEER_AHEAD: usize = 40;

const AIR_PUSH: f64 = 0.026 * 0.98;

const CLOSE: f64 = 0.5;

const STICK: f64 = 0.15;

const DRIFT: f32 = 2.0;

const SLAM_TICKS: i64 = 10;

const STUN_TICKS: i64 = 20;

const CRIT_CHARGE: f32 = 0.95;
const CHARGE_RANGE: f64 = 10.0;
const SWORD_TICKS: usize = 15;
const FIST_TICKS: usize = 6;

static EDGE: Edge = Edge::new(Id::AutoMace);

static SLAM_AT: AtomicI64 = AtomicI64::new(i64::MIN);

pub(super) fn slamming() -> bool {
    SLAM_AT.load(Relaxed) == crate::client::tracking::client_ticks()
}

pub(super) fn engaged() -> bool {
    enabled() && {
        let run = RUN.lock().unwrap();
        run.swung.is_some() || run.stun.is_some() || run.target.is_some()
    }
}

#[derive(Clone, Copy)]
pub(super) enum Smash {
    None,
    Ahead { by: i64, entity: AzEntity },
    Out(i64),
}

pub(super) fn smash(now: i64) -> Smash {
    if !enabled() {
        return Smash::None;
    }
    let run = RUN.lock().unwrap();
    match (run.hit_at, run.hope) {
        (Some(at), _) => Smash::Out(at),
        (None, Some((by, entity))) if by >= now => Smash::Ahead { by, entity },
        _ => Smash::None,
    }
}

pub(super) fn drops_sprint() -> bool {
    enabled() && RUN.lock().unwrap().stop_sprint
}

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    target: Option<Target>,
    toward: Option<Toward>,
    walk: u8,
    silent: SilentTurn,
    turn: f32,
    swung: Option<Swung>,
    stop_sprint: bool,
    stun: Option<(i32, i64)>,
    stunned: Vec<(i32, i64)>,
    home: Option<Restore>,
    struck: Option<(i32, f64)>,
    hit_at: Option<i64>,
    hope: Option<(i64, AzEntity)>,
    reason: Option<Reason>,
    fallen: Fallen,
    feedback: Feedback,
}

pub(super) struct Fallen {
    last_y: Option<f64>,
    spent: f64,
}

impl Fallen {
    pub const NEW: Fallen = Fallen {
        last_y: None,
        spent: 0.0,
    };

    pub fn count(&mut self, bot: &Client) -> f64 {
        let Ok((total, down)) = bot
            .component::<Physics>()
            .map(|p| (p.fall_distance, p.velocity.y))
        else {
            return 0.0;
        };
        let y = bot.position().ok().map(|p| p.y);
        if let (Some(before), Some(y)) = (self.last_y, y)
            && y > before
        {
            self.spent = total;
        }
        self.last_y = y;
        if down > -0.5 && bot.component::<FallFlying>().is_ok_and(|f| **f) {
            self.spent = self.spent.max(total - 1.0);
        }
        if total < self.spent {
            self.spent = 0.0;
        }
        total - self.spent
    }
}

impl Run {
    const IDLE: Run = Run {
        stun: None,
        stunned: Vec::new(),
        home: None,
        target: None,
        toward: None,
        walk: 0,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        swung: None,
        stop_sprint: false,
        struck: None,
        hit_at: None,
        hope: None,
        reason: None,
        fallen: Fallen::NEW,
        feedback: Feedback::NEW,
    };
}

struct Target {
    id: i32,
    aim: [f64; 3],
}

struct Toward {
    id: i32,
    entity: AzEntity,
    at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reason {
    NoFall,
    Hands,
    NoTarget,
    Approach,
    Strength,
    RayMiss,
    Swung,
}

fn note(run: &mut Run, why: Reason) {
    if run.reason != Some(why) {
        run.reason = Some(why);
        crate::log_debug!("mace", "{why:?}");
    }
}

#[derive(Clone, Copy)]
struct Swung {
    mace: u8,
    restore: Option<u8>,
    queued_at: i64,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoMace)
}

pub fn drives_camera() -> bool {
    enabled() && !store().flag(setting::SILENT)
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> (f32, f32, u8) {
    let mut run = RUN.lock().unwrap();
    let (yaw, pitch, flags) = steer_look(bot, &mut run, yaw, pitch, flags);
    let flags = if run.stop_sprint {
        flags & !(MOVE_FORWARD | MOVE_SPRINT)
    } else {
        flags
    };
    (yaw, pitch, flags)
}

fn steer_look(bot: &Client, run: &mut Run, yaw: f32, pitch: f32, flags: u8) -> (f32, f32, u8) {
    let s = store();
    if !s.flag(setting::SILENT) {
        run.silent.drop_out();
        return (yaw, pitch, flags);
    }
    let want = match &run.target {
        Some(t) => {
            let Some(eye) = eye_next_tick(bot) else {
                run.silent.drop_out();
                return (yaw, pitch, flags);
            };
            Some(look_at(eye, t.aim))
        }
        None => None,
    };
    let shape = if want.is_some() {
        Shape::Capped
    } else {
        Shape::Eased
    };
    let rate = run.turn;
    match run.silent.next(bot, Look { yaw, pitch }, want, rate, shape) {
        Some(next) => (
            next.yaw,
            next.pitch,
            turn::walk_keys(flags, yaw, next.yaw, s.flag(setting::MOVE_FIX)),
        ),
        None => (yaw, pitch, flags),
    }
}

pub fn keys(bot: &Client, shared: &SharedMutex, yaw: f32, hand: u8, keys: u8) -> u8 {
    let s = store();
    if !s.flag(setting::STEER) || hand & (MOVE_BACK | MOVE_LEFT | MOVE_RIGHT) != 0 {
        return keys;
    }
    let mut run = RUN.lock().unwrap();
    let was = std::mem::take(&mut run.walk);
    let Some(walk) = carry(bot, shared, s, &run, yaw, hand, was) else {
        return keys;
    };
    run.walk = walk & WALK_KEYS;
    keys & !(WALK_KEYS | MOVE_SPRINT) | walk
}

fn carry(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &Run,
    yaw: f32,
    hand: u8,
    was: u8,
) -> Option<u8> {
    let toward = run.toward.as_ref()?;
    if super::hands_off(&shared.lock().unwrap()) {
        return None;
    }
    let me = Walker::read(bot, shared)?;
    if me.on_ground {
        return None;
    }
    let (body, on_ground) = {
        let p = bot.entity_component::<Physics>(toward.entity).ok()?;
        (super::auto_web::corners(&p.bounding_box), p.on_ground())
    };
    let sprinting = bot.component::<Sprinting>().is_ok_and(|f| **f);
    let speed = track(toward.id, feet_of(body)).speed();
    let now = crate::client::tracking::client_ticks();
    let ticks = usize::try_from(toward.at - now).unwrap_or(0).max(1);

    let stop = s.flag(setting::STOP_SPRINT);
    let late = ticks <= STOP_SPRINT_LEAD;
    let forward = !(run.stop_sprint || (stop && late && sprinting));
    let sprint = if stop { !late } else { hand & MOVE_SPRINT != 0 };
    let with_sprint = |keys: u8| {
        if sprint && keys & MOVE_FORWARD != 0 {
            keys | MOVE_SPRINT
        } else {
            keys
        }
    };

    let world = bot.world().ok()?;
    let w = world.read();
    let guesses: Vec<(f64, Box3)> = forecast(&w, body, speed, on_ground, ticks)
        .iter()
        .filter_map(|p| Some((p.weight, *p.boxes.last()?)))
        .collect();
    let end = |path: &[Box3]| {
        let feet = feet_of(path.last().copied().unwrap_or(me.body));
        [feet[0], feet[2]]
    };
    let held = hand & (MOVE_JUMP | MOVE_SNEAK);
    let coast = me.path(&w, held, yaw, ticks);
    let from = end(&coast);
    let still = miss(from, &guesses);
    let close = if was == 0 { CLOSE } else { CLOSE * 0.5 };
    if still <= close {
        return Some(0);
    }
    let calm = peril(&w, &coast) + DRIFT;
    let ways: Vec<(u8, f64)> = DIRS
        .into_iter()
        .filter(|dir| forward || dir & MOVE_FORWARD == 0)
        .filter_map(|dir| {
            let path = me.path(&w, with_sprint(dir) | held, yaw, ticks);
            (peril(&w, &path) <= calm).then(|| (dir, nearest_miss(from, end(&path), &guesses)))
        })
        .collect();
    Some(with_sprint(best_keys(still, &ways, was)))
}

fn best_keys(still: f64, ways: &[(u8, f64)], was: u8) -> u8 {
    let score = |(keys, miss): (u8, f64)| if keys == was { miss - STICK } else { miss };
    std::iter::once((0, still))
        .chain(ways.iter().copied())
        .min_by(|&a, &b| score(a).total_cmp(&score(b)))
        .map_or(0, |way| way.0)
}

fn miss(at: [f64; 2], guesses: &[(f64, Box3)]) -> f64 {
    guesses
        .iter()
        .map(|(weight, (min, max))| {
            let dx = (min[0] - at[0]).max(0.0).max(at[0] - max[0]);
            let dz = (min[2] - at[1]).max(0.0).max(at[1] - max[2]);
            weight * dx.hypot(dz)
        })
        .sum()
}

fn nearest_miss(from: [f64; 2], to: [f64; 2], guesses: &[(f64, Box3)]) -> f64 {
    [0.25, 0.5, 0.75, 1.0]
        .into_iter()
        .map(|t| {
            miss(
                [
                    from[0] + (to[0] - from[0]) * t,
                    from[1] + (to[1] - from[1]) * t,
                ],
                guesses,
            )
        })
        .fold(f64::INFINITY, f64::min)
}

fn feet_of((min, max): Box3) -> [f64; 3] {
    [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5]
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            if let Some(sw) = run.swung {
                settle(bot, sw, s.flag(setting::SWAP_BACK));
            }
            Restore::end(run.home, bot);
            shared.lock().unwrap().session.auto_mace = None;
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    pass(bot, shared, s, &mut run, now);
    if run.swung.is_some() || run.stun.is_some() {
        hands::claim(Owner::Mace, now, Hold::Locked, 0.0);
    } else if run.target.is_some() {
        hands::commit(Owner::Mace, now);
    }
}

fn pass(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) {
    let fall = run.fallen.count(bot);
    run.hope = None;
    let feedback = s.flag(setting::FEEDBACK);
    if run.struck.is_some_and(|(_, at)| fall < at) {
        run.struck = None;
        run.hit_at = None;
    }
    let kept = run.toward.take().map(|t| t.id);

    if let Some(sw) = run.swung {
        let queued = bot.component::<AttackQueued>().is_ok();
        if queued && now - sw.queued_at < STUCK_TICKS {
            return;
        }
        if queued {
            bot.ecs
                .write()
                .entity_mut(bot.entity)
                .remove::<AttackQueued>();
        }
        run.swung = None;
        settle(bot, sw, s.flag(setting::SWAP_BACK));
    }

    if run.stun.is_some_and(|(_, at)| now - at >= SLAM_TICKS) {
        run.stun = None;
        Restore::release(&mut run.home, bot, now, s.flag(setting::SWAP_BACK));
        if feedback {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_mace.no_follow"));
        }
    }
    run.stunned.retain(|&(_, at)| now - at < STUN_TICKS);

    if hands::taken(Owner::Mace, now, hands::ANY) {
        run.target = None;
        run.stop_sprint = false;
        shared.lock().unwrap().session.auto_mace = None;
        return;
    }

    let silent = s.flag(setting::SILENT);
    let ready = match ready(bot, shared, fall) {
        Ok(r) => r,
        Err(why) => {
            if feedback && run.target.is_some() && run.swung.is_none() {
                let line = match (why, run.reason) {
                    (Reason::Hands, _) => Some(crate::lang::tr!("modmsg.auto_mace.fail_hands")),
                    (_, Some(Reason::RayMiss)) => {
                        Some(crate::lang::tr!("modmsg.auto_mace.fail_aim"))
                    }
                    (_, Some(Reason::Strength)) => {
                        Some(crate::lang::tr!("modmsg.auto_mace.fail_charge"))
                    }
                    (_, Some(Reason::Approach)) => {
                        Some(crate::lang::tr!("modmsg.auto_mace.fail_reach"))
                    }
                    _ => None,
                };
                if let Some(line) = line {
                    run.feedback.event(shared, now, line);
                }
            }
            run.target = None;
            run.stop_sprint = false;
            shared.lock().unwrap().session.auto_mace = None;
            if run.stun.is_none() {
                Restore::release(&mut run.home, bot, now, true);
            }
            note(run, why);
            return;
        }
    };
    let range = s.num(setting::RANGE) as f64;
    let min_fall = s.num(setting::MIN_FALL) as f64;
    let aim = s.choice(setting::AIM);
    let search = |wide: Option<Wide>| {
        pick(
            bot,
            &ready,
            range,
            s.num(setting::FOV),
            s.flag(setting::WALLS),
            aim,
            wide,
        )
    };
    let picked = search(None);
    if s.flag(setting::STEER) && run.struck.is_none() {
        let wide = if picked.is_none() {
            search(Some(Wide { min_fall, kept }))
        } else {
            None
        };
        run.toward = picked.as_ref().or(wide.as_ref()).and_then(|f| {
            let at = steer_tick(
                &ready.path,
                ready.eye_height,
                ready.fall,
                min_fall,
                f.min,
                f.max,
                f.vel,
                range,
            )?;
            Some(Toward {
                id: f.id,
                entity: f.entity,
                at: now + at as i64,
            })
        });
    }
    let Some(found) = picked else {
        run.target = None;
        run.stop_sprint = false;
        shared.lock().unwrap().session.auto_mace = None;
        note(run, Reason::NoTarget);
        return;
    };
    if s.flag(setting::ATTRIBUTE_SWAP)
        && run.home.is_none()
        && run.stun.is_none()
        && run.struck.is_none()
    {
        attribute_swap(bot, shared, run, &ready, &found, now);
    }

    if run.target.as_ref().is_none_or(|t| t.id != found.id) {
        run.turn = roll_range(s.range(setting::TURN));
    }
    let vel = found.vel;
    let feet = ready
        .path
        .get(LEAD)
        .or(ready.path.last())
        .copied()
        .unwrap_or(ready.eye);
    let eye = [feet[0], feet[1] + ready.eye_height, feet[2]];
    let ahead = |b: [f64; 3]| {
        [
            b[0] + vel[0] * LEAD as f64,
            b[1],
            b[2] + vel[2] * LEAD as f64,
        ]
    };
    let point = aim_point(ahead(found.min), ahead(found.max), eye, aim);
    run.target = Some(Target {
        id: found.id,
        aim: point,
    });
    shared.lock().unwrap().session.auto_mace = (!silent).then(|| {
        let dir = view_vector(look_at(eye, point));
        CameraAim {
            aim: std::array::from_fn(|i| ready.eye[i] + dir[i] * FAR),
            turn: run.turn,
        }
    });

    if run.struck.is_some_and(|(id, _)| id == found.id) {
        run.stop_sprint = false;
        return;
    }

    let last = last_in_reach(
        &ready.path,
        ready.eye_height,
        ready.fall,
        min_fall,
        found.min,
        found.max,
        vel,
        range,
    );
    let charge = Charge {
        strength: ready.strength,
        delay: ready.delay,
        threshold: s.num(setting::COOLDOWN) / 100.0,
        sprinting: ready.sprinting,
        stop_sprint: s.flag(setting::STOP_SPRINT),
    };
    let wait = s.flag(setting::WAIT_CHARGE);
    run.hope = last
        .filter(|&l| !wait || charge.charged(l))
        .map(|l| (now + l as i64, found.entity));
    run.stop_sprint = charge.stop_sprint
        && (charge.sprinting || run.stop_sprint)
        && last.is_some_and(|l| l <= STOP_SPRINT_LEAD && charge.crit_within(l));

    if box_distance(ready.eye, found.min, found.max) > range {
        note(run, Reason::Approach);
        return;
    }
    let last = last.unwrap_or(0);
    let Ok(current) = bot.selected_hotbar_slot() else {
        return;
    };
    let shield = shielded(bot, &found);
    let axe = if shield
        && s.flag(setting::STUN)
        && run.stun.is_none()
        && last >= 1
        && !run.stunned.iter().any(|&(id, _)| id == found.id)
    {
        let st = shared.lock().unwrap();
        axe_slot(&st.session.hotbar, current)
    } else {
        None
    };
    let slam = run.stun.is_some_and(|(id, _)| id == found.id);
    if axe.is_none() {
        if ready.fall < min_fall {
            note(run, Reason::Approach);
            return;
        }
        if !slam && !swing_now(&charge, last, wait) {
            note(run, Reason::Strength);
            return;
        }
    }
    let Some((origin, dir)) = sent_ray(bot) else {
        return;
    };
    if !ray_hits(origin, dir, range, found.min, found.max) {
        note(run, Reason::RayMiss);
        return;
    }

    if let Some(axe) = axe {
        if axe != current {
            Restore::take(&mut run.home, bot, current, axe, now);
        }
        queue_attack(bot, shared, found.entity);
        SLAM_AT.store(now, Relaxed);
        run.stun = Some((found.id, now));
        run.stunned.push((found.id, now));
        run.swung = Some(Swung {
            mace: axe,
            restore: None,
            queued_at: now,
        });
        if feedback {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_mace.axe"));
        }
        crate::log_debug!("mace", "Stun: last tick in reach {last}");
        return;
    }

    if slam {
        SLAM_AT.store(now, Relaxed);
    }
    run.stun = None;
    let home = run.home.take().map_or(current, Restore::home);
    if current != ready.mace {
        bot.set_selected_hotbar_slot(ready.mace);
    }
    let restore = (home != ready.mace).then_some(home);
    queue_attack(bot, shared, found.entity);
    run.swung = Some(Swung {
        mace: ready.mace,
        restore,
        queued_at: now,
    });
    run.struck = Some((found.id, ready.fall));
    run.hit_at = (slam || !shield).then_some(now);
    run.stop_sprint = false;
    if feedback {
        let fell = format!("{:.1}", ready.fall);
        let line = if slam {
            crate::lang::trf!("modmsg.auto_mace.slam", fell)
        } else if shield {
            if !s.flag(setting::STUN) {
                crate::lang::tr!("modmsg.auto_mace.shield_off").to_string()
            } else if axe_slot(&shared.lock().unwrap().session.hotbar, current).is_none() {
                crate::lang::tr!("modmsg.auto_mace.shield_no_axe").to_string()
            } else {
                crate::lang::tr!("modmsg.auto_mace.shield_late").to_string()
            }
        } else if ready.strength <= 0.9 {
            crate::lang::trf!(
                "modmsg.auto_mace.smash_charge",
                fell,
                format!("{:.0}", ready.strength * 100.0)
            )
        } else if ready.sprinting {
            crate::lang::trf!("modmsg.auto_mace.smash_sprint", fell)
        } else {
            crate::lang::trf!("modmsg.auto_mace.smash_crit", fell)
        };
        run.feedback.event(shared, now, line);
    }
    run.reason = Some(Reason::Swung);
    crate::log_debug!(
        "mace",
        "Swung: strength {:.2}, fall {:.1}, last tick in reach {last}, crit {}",
        ready.strength,
        ready.fall,
        charge.crit_ready(0)
    );
}

fn attribute_swap(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    ready: &Ready,
    found: &Found,
    now: i64,
) {
    let left = ready.path.len();
    let Ok(current) = bot.selected_hotbar_slot() else {
        return;
    };
    if current != ready.mace || ready.strength + left as f32 / ready.delay.max(1.0) >= CRIT_CHARGE {
        return;
    }
    let slot = {
        let st = shared.lock().unwrap();
        let bar = &st.session.hotbar;
        let find = |fits: &dyn Fn(&SlotStack) -> bool| {
            (0..9u8).find(|&i| bar.get(i as usize).is_some_and(fits))
        };
        let sword = find(&|s| !s.is_empty() && weapon_of(s.item) == Some(Weapon::Sword))
            .filter(|_| left >= SWORD_TICKS);
        sword.or_else(|| find(&|s| s.is_empty()).filter(|_| left >= FIST_TICKS))
    };
    let Some(slot) = slot else {
        return;
    };
    let eye = ready.eye;
    let (x, z) = (
        (found.min[0] + found.max[0]) * 0.5 - eye[0],
        (found.min[2] + found.max[2]) * 0.5 - eye[2],
    );
    let near = x.hypot(z) <= CHARGE_RANGE && found.min[1] <= eye[1];
    if near {
        Restore::take(&mut run.home, bot, current, slot, now);
    }
}

pub(super) fn queue_attack(bot: &Client, shared: &SharedMutex, target: AzEntity) {
    bot.ecs
        .write()
        .entity_mut(bot.entity)
        .insert(AttackQueued { target });
    crate::play::interaction::swing_attack(bot, shared);
    crate::play::interaction::note_entity_attack(bot);
}

fn shielded(bot: &Client, found: &Found) -> bool {
    let using = bot
        .entity_component::<AbstractLivingUsingItem>(found.entity)
        .is_ok_and(|u| u.0);
    let off_hand = bot
        .entity_component::<AbstractLivingUsingOffhand>(found.entity)
        .is_ok_and(|o| o.0);
    bot.entity_component::<EntityKindComponent>(found.entity)
        .is_ok_and(|k| **k == EntityKind::Player)
        && crate::play::module_hooks::criticals::shield_raised(found.id, using, off_hand)
}

fn axe_slot(hotbar: &[SlotStack], selected: u8) -> Option<u8> {
    held_or_first(selected, |i| {
        hotbar
            .get(i as usize)
            .is_some_and(|st| weapon_of(st.item) == Some(Weapon::Axe))
    })
}

struct Ready {
    eye: [f64; 3],
    eye_height: f64,
    path: Vec<[f64; 3]>,
    fall: f64,
    camera: Look,
    strength: f32,
    delay: f32,
    sprinting: bool,
    mace: u8,
}

fn ready(bot: &Client, shared: &SharedMutex, fall: f64) -> Result<Ready, Reason> {
    let s = store();
    let min_fall = s.num(setting::MIN_FALL) as f64;
    let vel = {
        let physics = bot.component::<Physics>().map_err(|_| Reason::NoFall)?;
        if physics.on_ground() || physics.was_touching_water {
            return Err(Reason::NoFall);
        }
        let v = physics.velocity;
        [v.x, v.y, v.z]
    };
    if bot.component::<FallFlying>().is_ok_and(|f| **f) {
        return Err(Reason::NoFall);
    }

    let (camera, strength, delay, mace) = {
        let st = shared.lock().unwrap();
        if super::hands_off(&st) {
            return Err(Reason::Hands);
        }
        let mace = mace_slot(
            &st.session.hotbar,
            st.session.hotbar_selected,
            s.choice(setting::SLOT),
        )
        .ok_or(Reason::Hands)?;
        let camera = Look::from_camera(st.camera_yaw, st.camera_pitch);
        (
            camera,
            st.session.attack_strength,
            st.session.attack_delay,
            mace,
        )
    };
    let sprinting = bot.component::<Sprinting>().is_ok_and(|f| **f);

    let feet = bot.position().map_err(|_| Reason::NoFall)?;
    let eye = bot.eye_position().map_err(|_| Reason::NoFall)?;
    let floor = [
        (0.0, 0.0),
        (0.3, 0.3),
        (0.3, -0.3),
        (-0.3, 0.3),
        (-0.3, -0.3),
    ]
    .into_iter()
    .filter_map(|(dx, dz)| {
        match landing(
            bot,
            AzVec3 {
                x: feet.x + dx,
                y: feet.y,
                z: feet.z + dz,
            },
        ) {
            Landing::Ground(drop) | Landing::Fluid(drop) => Some(feet.y - drop),
            Landing::None => None,
        }
    })
    .reduce(f64::max);
    if floor.is_some_and(|f| fall + (feet.y - f) < min_fall) {
        return Err(Reason::NoFall);
    }
    let path = airborne_path([feet.x, feet.y, feet.z], vel, floor, HORIZON);
    if path.is_empty() {
        return Err(Reason::NoFall);
    }

    Ok(Ready {
        eye: [eye.x, eye.y, eye.z],
        eye_height: eye.y - feet.y,
        path,
        fall,
        camera,
        strength,
        delay,
        sprinting,
        mace,
    })
}

struct Charge {
    strength: f32,
    delay: f32,
    threshold: f32,
    sprinting: bool,
    stop_sprint: bool,
}

impl Charge {
    fn charged(&self, k: usize) -> bool {
        self.strength + k as f32 / self.delay.max(1.0) >= self.threshold
    }

    fn crit_ready(&self, k: usize) -> bool {
        self.charged(k) && (!self.sprinting || (self.stop_sprint && k >= SPRINT_TICKS))
    }

    fn crit_within(&self, last: usize) -> bool {
        (0..=last).any(|k| self.crit_ready(k))
    }
}

fn swing_now(c: &Charge, last: usize, wait: bool) -> bool {
    if wait {
        return c.charged(0);
    }
    c.crit_ready(0) || last <= MARGIN
}

#[allow(clippy::too_many_arguments)]
fn last_in_reach(
    path: &[[f64; 3]],
    eye_height: f64,
    fall: f64,
    min_fall: f64,
    min: [f64; 3],
    max: [f64; 3],
    vel: [f64; 3],
    range: f64,
) -> Option<usize> {
    let mut fallen = fall;
    let mut prev = path.first()?[1];
    let mut last = None;
    for (k, p) in path.iter().enumerate() {
        fallen += (prev - p[1]).max(0.0);
        prev = p[1];
        let t = k as f64;
        let shift = |b: [f64; 3]| [b[0] + vel[0] * t, b[1], b[2] + vel[2] * t];
        let eye = [p[0], p[1] + eye_height, p[2]];
        if fallen >= min_fall && box_distance(eye, shift(min), shift(max)) <= range {
            last = Some(k);
        }
    }
    last
}

#[allow(clippy::too_many_arguments)]
fn steer_tick(
    path: &[[f64; 3]],
    eye_height: f64,
    fall: f64,
    min_fall: f64,
    min: [f64; 3],
    max: [f64; 3],
    vel: [f64; 3],
    range: f64,
) -> Option<usize> {
    let mut fallen = fall;
    let mut prev = path.first()?[1];
    let mut first = None;
    for (k, p) in path.iter().enumerate().take(STEER_AHEAD + 1) {
        fallen += (prev - p[1]).max(0.0);
        prev = p[1];
        let eye = p[1] + eye_height;
        let up = (min[1] - eye).max(0.0).max(eye - max[1]);
        if fallen < min_fall || up > range {
            continue;
        }
        let first = *first.get_or_insert(k);
        let t = k as f64;
        let gap = |i: usize| {
            (min[i] + vel[i] * t - p[i])
                .max(0.0)
                .max(p[i] - max[i] - vel[i] * t)
        };
        let across = (gap(0).hypot(gap(2)) - air_drift(k)).max(0.0);
        if across.hypot(up) <= range {
            return Some(first);
        }
    }
    None
}

fn air_drift(ticks: usize) -> f64 {
    let lost = 1.0 - AIR_FRICTION;
    AIR_PUSH / lost * (ticks as f64 - AIR_FRICTION * (1.0 - AIR_FRICTION.powi(ticks as i32)) / lost)
}

fn settle(bot: &Client, sw: Swung, swap_back: bool) {
    if !swap_back {
        return;
    }
    if let Some(slot) = sw.restore
        && bot.selected_hotbar_slot().is_ok_and(|s| s == sw.mace)
    {
        bot.set_selected_hotbar_slot(slot);
    }
}

fn mace_slot(hotbar: &[SlotStack], selected: u8, choice: HotbarSlot) -> Option<u8> {
    let is_mace = |i: u8| {
        hotbar
            .get(i as usize)
            .is_some_and(|st| !st.is_empty() && st.item == "mace")
    };
    pick_slot(selected, choice.fixed(), is_mace)
}

struct Found {
    id: i32,
    entity: AzEntity,
    min: [f64; 3],
    max: [f64; 3],
    vel: [f64; 3],
}

#[derive(Clone, Copy)]
struct Wide {
    min_fall: f64,
    kept: Option<i32>,
}

fn pick(
    bot: &Client,
    ready: &Ready,
    range: f64,
    fov: f32,
    walls: bool,
    aim: AimPoint,
    wide: Option<Wide>,
) -> Option<Found> {
    let cone = (fov < 360.0).then(|| ((fov as f64) * 0.5).to_radians().cos());
    let eye = ready.eye;
    let mut found = candidates(bot, ready, view_vector(ready.camera), range, cone, wide);
    let kept = wide.and_then(|w| w.kept);
    let new = |f: &Found| kept != Some(f.id);
    found.sort_by(|a, b| new(&a.1).cmp(&new(&b.1)).then(a.0.total_cmp(&b.0)));
    found.into_iter().map(|(_, f)| f).find(|f| {
        walls || {
            let to = aim_point(f.min, f.max, eye, aim);
            super::aim_assist::visible(bot, eye, to)
        }
    })
}

fn candidates(
    bot: &Client,
    ready: &Ready,
    forward: [f64; 3],
    range: f64,
    cone: Option<f64>,
    wide: Option<Wide>,
) -> Vec<(f64, Found)> {
    let eye = ready.eye;
    let reach = range + TARGET_SLACK;
    let drift = if wide.is_some() {
        air_drift(STEER_AHEAD)
    } else {
        0.0
    };
    let travel = match (ready.path.first(), ready.path.last()) {
        (Some(a), Some(b)) => {
            ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
        }
        _ => 0.0,
    };
    let mut out = Vec::new();
    super::nearby::each(bot, |e| {
        if !e.health.is_some_and(|h| h > 0.0)
            || !super::entities::kind_enabled(e.kind)
            || e.protected()
        {
            return;
        }
        let (min, max) = super::auto_web::corners(&e.physics.bounding_box);
        let dist = box_distance(eye, min, max);
        if dist > reach + travel + drift {
            return;
        }
        let speed = track(e.id, feet_of((min, max))).speed();
        let vel = [speed[0], 0.0, speed[2]];
        let fits = match wide {
            None => {
                dist <= reach
                    || last_in_reach(
                        &ready.path,
                        ready.eye_height,
                        0.0,
                        f64::NEG_INFINITY,
                        min,
                        max,
                        [0.0; 3],
                        reach,
                    )
                    .is_some()
            }
            Some(w) => steer_tick(
                &ready.path,
                ready.eye_height,
                ready.fall,
                w.min_fall,
                min,
                max,
                vel,
                range,
            )
            .is_some(),
        };
        if !fits {
            return;
        }
        if let Some(limit) = cone {
            if cos_toward(forward, eye, centre(min, max)).is_some_and(|cos| cos < limit) {
                return;
            }
        }
        out.push((
            dist,
            Found {
                id: e.id,
                entity: e.entity,
                min,
                max,
                vel,
            },
        ));
    });
    out
}

fn aim_point(min: [f64; 3], max: [f64; 3], eye: [f64; 3], at: AimPoint) -> [f64; 3] {
    let mid = |i: usize| (min[i] + max[i]) * 0.5;
    let up = |f: f64| min[1] + (max[1] - min[1]) * f;
    match at {
        AimPoint::Center => [mid(0), mid(1), mid(2)],
        AimPoint::Head => [mid(0), (max[1] - 0.1).max(mid(1)), mid(2)],
        AimPoint::Body => [mid(0), up(0.6), mid(2)],
        AimPoint::Nearest => {
            let near = [
                eye[0].clamp(min[0], max[0]),
                eye[1].clamp(min[1], max[1]),
                eye[2].clamp(min[2], max[2]),
            ];
            let core = [mid(0), up(0.4), mid(2)];
            [
                near[0] + (core[0] - near[0]) * 0.3,
                near[1] + (core[1] - near[1]) * 0.3,
                near[2] + (core[2] - near[2]) * 0.3,
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: [f64; 3] = [-0.3, 64.0, -0.3];
    const MAX: [f64; 3] = [0.3, 65.8, 0.3];

    #[test]
    fn a_ray_hits_a_box_in_front_and_in_reach_only() {
        let eye = [0.0, 65.5, -2.0];
        let ahead = [0.0, 0.0, 1.0];
        assert!(ray_hits(eye, ahead, 3.0, MIN, MAX));
        assert!(!ray_hits(eye, ahead, 1.5, MIN, MAX), "short of the face");
        assert!(!ray_hits(eye, [0.0, 0.0, -1.0], 3.0, MIN, MAX), "behind");
        assert!(!ray_hits(eye, [1.0, 0.0, 0.0], 3.0, MIN, MAX), "beside");
        assert!(ray_hits([0.1, 67.0, 0.1], [0.0, -1.0, 0.0], 3.0, MIN, MAX));
        assert!(ray_hits([0.0, 65.0, 0.0], ahead, 0.1, MIN, MAX));
    }

    #[test]
    fn distance_is_to_the_box_not_its_centre() {
        assert_eq!(box_distance([0.0, 65.0, 0.0], MIN, MAX), 0.0);
        assert!((box_distance([0.0, 65.0, -2.3], MIN, MAX) - 2.0).abs() < 1e-9);
        assert!((box_distance([0.0, 68.8, 0.0], MIN, MAX) - 3.0).abs() < 1e-9);
    }

    #[test]
    fn every_aim_point_is_inside_the_box() {
        let small = ([0.0, 64.0, 0.0], [0.4, 64.7, 0.4]);
        for (min, max) in [(MIN, MAX), small] {
            for eye in [[0.0, 70.0, 0.0], [3.0, 65.0, -1.0], [0.1, 64.2, 0.1]] {
                for at in [
                    AimPoint::Body,
                    AimPoint::Head,
                    AimPoint::Center,
                    AimPoint::Nearest,
                ] {
                    let p = aim_point(min, max, eye, at);
                    assert!(
                        (0..3).all(|i| p[i] >= min[i] && p[i] <= max[i]),
                        "{at:?} from {eye:?} is {p:?}"
                    );
                }
            }
        }
    }

    const EYE: f64 = 1.62;

    fn fall_from(drop: f64) -> Vec<[f64; 3]> {
        airborne_path([0.0, MIN[1] + drop, 0.0], [0.0; 3], Some(MIN[1]), HORIZON)
    }

    #[test]
    fn a_ten_block_fall_is_in_reach_for_three_ticks() {
        let path = fall_from(10.0);
        assert_eq!(path.len(), 18);
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 3.0, MIN, MAX, [0.0; 3], 3.0),
            Some(17)
        );
        let eye = |k: usize| [path[k][0], path[k][1] + EYE, path[k][2]];
        assert!(box_distance(eye(15), MIN, MAX) <= 3.0);
        assert!(
            box_distance(eye(14), MIN, MAX) > 3.0,
            "the tick before is out of reach"
        );
    }

    #[test]
    fn a_twenty_block_fall_is_in_reach_for_two_ticks() {
        let path = fall_from(20.0);
        assert_eq!(path.len(), 25);
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 3.0, MIN, MAX, [0.0; 3], 3.0),
            Some(24)
        );
        let eye = [path[22][0], path[22][1] + EYE, path[22][2]];
        assert!(box_distance(eye, MIN, MAX) > 3.0);
    }

    #[test]
    fn min_fall_is_counted_per_tick() {
        let path = fall_from(10.0);
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 9.0, MIN, MAX, [0.0; 3], 3.0),
            Some(17)
        );
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 10.0, MIN, MAX, [0.0; 3], 3.0),
            None
        );
        assert_eq!(
            last_in_reach(&path, EYE, 1.0, 10.0, MIN, MAX, [0.0; 3], 3.0),
            Some(17)
        );
    }

    #[test]
    fn a_target_that_moves_away_is_out_of_reach() {
        let path = fall_from(10.0);
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 3.0, MIN, MAX, [1.0, 0.0, 0.0], 3.0),
            None
        );
    }

    fn aside(x: f64) -> Box3 {
        ([MIN[0] + x, MIN[1], MIN[2]], [MAX[0] + x, MAX[1], MAX[2]])
    }

    #[test]
    fn steering_is_for_what_the_keys_can_reach() {
        assert!((air_drift(1) - AIR_PUSH).abs() < 1e-9);
        assert!((air_drift(17) - 2.53).abs() < 0.01);
        let path = fall_from(10.0);
        let at = |(min, max): Box3, min_fall: f64, vel: [f64; 3]| {
            steer_tick(&path, EYE, 0.0, min_fall, min, max, vel, 3.0)
        };
        let (min, max) = aside(4.0);
        assert_eq!(
            last_in_reach(&path, EYE, 0.0, 3.0, min, max, [0.0; 3], 3.0),
            None
        );
        assert_eq!(
            at(aside(4.0), 3.0, [0.0; 3]),
            Some(15),
            "the first tick in reach by height"
        );
        assert_eq!(
            at(aside(4.0), 9.0, [0.0; 3]),
            Some(17),
            "past `Min fall` only on the last"
        );
        assert_eq!(at(aside(10.0), 3.0, [0.0; 3]), None);
        assert_eq!(at(aside(4.0), 3.0, [1.0, 0.0, 0.0]), None, "gone by then");
    }

    #[test]
    fn a_way_counts_for_the_nearest_it_gets() {
        let guesses = [(1.0, aside(0.0))];
        assert!((miss([2.0, 0.0], &guesses) - 1.7).abs() < 1e-9);
        assert_eq!(miss([0.2, -0.2], &guesses), 0.0, "over the box");
        assert_eq!(nearest_miss([2.0, 0.0], [-2.0, 0.0], &guesses), 0.0);
        assert!(nearest_miss([2.0, 0.0], [4.0, 0.0], &guesses) > 1.7);
        let split = [(0.5, aside(0.0)), (0.5, aside(2.0))];
        assert!(
            (miss([0.0, 0.0], &split) - 0.85).abs() < 1e-9,
            "each guess by its weight"
        );
    }

    #[test]
    fn the_keys_change_only_for_a_better_way() {
        let ways = [(MOVE_FORWARD, 0.4), (MOVE_LEFT, 0.5), (MOVE_BACK, 3.0)];
        assert_eq!(best_keys(2.0, &ways, 0), MOVE_FORWARD);
        assert_eq!(
            best_keys(2.0, &ways, MOVE_LEFT),
            MOVE_LEFT,
            "within `STICK` of the best"
        );
        assert_eq!(best_keys(2.0, &ways, MOVE_BACK), MOVE_FORWARD);
        assert_eq!(best_keys(0.5, &ways, 0), 0, "no key does as well");
        assert_eq!(best_keys(2.0, &[], MOVE_LEFT), 0, "every way refused");
    }

    fn charge(strength: f32, sprinting: bool, stop_sprint: bool) -> Charge {
        Charge {
            strength,
            delay: 10.0,
            threshold: 0.95,
            sprinting,
            stop_sprint,
        }
    }

    #[test]
    fn short_of_the_charge_it_swings_at_the_last_tick() {
        assert!(swing_now(&charge(1.0, false, true), 10, false));
        let half = charge(0.5, false, true);
        assert!(!half.charged(4) && half.charged(5), "a tenth a tick");
        assert!(!swing_now(&half, 10, false), "a later tick is in reach");
        assert!(swing_now(&half, MARGIN, false));
        assert!(swing_now(&half, 0, false));
        assert!(!swing_now(&half, 0, true), "the hard gate");
        assert!(
            swing_now(&charge(1.0, true, false), 0, true),
            "the hard gate ignores sprint"
        );
    }

    #[test]
    fn a_sprint_delays_the_crit() {
        let sprinting = charge(1.0, true, true);
        assert!(!sprinting.crit_ready(0));
        assert!(sprinting.crit_ready(SPRINT_TICKS));
        assert!(
            !swing_now(&sprinting, 5, false),
            "waits for the sprint to end"
        );
        assert!(sprinting.crit_within(SPRINT_TICKS) && !sprinting.crit_within(SPRINT_TICKS - 1));
        let kept = charge(1.0, true, false);
        assert!(!kept.crit_within(10), "no crit while the sprint is kept");
        assert!(
            swing_now(&kept, MARGIN, false),
            "but the smash still goes in"
        );
    }

    #[test]
    fn the_mace_slot_is_where_the_setting_looks() {
        let mace = SlotStack {
            item: "mace",
            count: 1,
            ..Default::default()
        };
        let sword = SlotStack {
            item: "diamond_sword",
            count: 1,
            ..Default::default()
        };
        let mut bar = vec![SlotStack::default(); 9];
        bar[0] = sword.clone();
        bar[4] = mace.clone();
        bar[7] = mace;
        assert_eq!(
            mace_slot(&bar, 0, HotbarSlot::Auto),
            Some(4),
            "first in the bar"
        );
        assert_eq!(
            mace_slot(&bar, 7, HotbarSlot::Auto),
            Some(7),
            "the held one"
        );
        assert_eq!(mace_slot(&bar, 0, HotbarSlot::Eight), Some(7));
        assert_eq!(
            mace_slot(&bar, 0, HotbarSlot::One),
            None,
            "a sword is no mace"
        );
        bar[4] = sword;
        bar[7] = SlotStack::default();
        assert_eq!(mace_slot(&bar, 0, HotbarSlot::Auto), None);
    }
}
