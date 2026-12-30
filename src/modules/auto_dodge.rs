use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea_world::World;

use super::crystal_aura::sees_box;
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::outline::Box3;
use super::registry::{Id, auto_dodge as setting};
use super::sent::{DIRS, Look, WALK_KEYS, centre, look_at, sent_view};
use super::steps::{Walker, peril};
use super::threats::{self, AHEAD, Kinds, Source, Threats};
use super::turn::SilentTurn;
use super::{Edge, Phase, Store, roll_range, store};
use crate::lang::{tr, trf};
use crate::session::{MOVE_FORWARD, MOVE_JUMP, MOVE_SNEAK, MOVE_SPRINT, SharedMutex};

const WORTH_IT: f32 = 0.75;
const KEPT: f32 = 0.85;
const TURN_COST: f32 = 0.05;
const REACH: f64 = 3.0;
const CHARGE: f32 = 0.8;

static EDGE: Edge = Edge::new(Id::AutoDodge);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    keys: Option<u8>,
    way: Option<(i64, Vec<Box3>)>,
    aim: Option<[f64; 3]>,
    silent: SilentTurn,
    turn: f32,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        keys: None,
        way: None,
        aim: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        feedback: Feedback::NEW,
    };
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoDodge)
}

pub(super) fn way(now: i64) -> Option<Vec<Box3>> {
    RUN.lock()
        .unwrap()
        .way
        .as_ref()
        .filter(|(at, _)| *at == now)
        .map(|(_, path)| path.clone())
}

fn kinds(s: &Store) -> Kinds {
    Kinds {
        carts: s.flag(setting::CARTS),
        crystals: s.flag(setting::CRYSTALS),
        anchors: s.flag(setting::ANCHORS),
        arrows: s.flag(setting::ARROWS),
        own: s.flag(setting::OWN),
        dives: s.flag(setting::DIVES),
    }
}

pub fn keys(bot: &Client, shared: &SharedMutex, yaw: f32, hand: u8) -> Option<u8> {
    let mut run = RUN.lock().unwrap();
    let was = run.keys.take();
    let s = store();
    let threats = threats::now(bot, shared)?;
    let kinds = kinds(s);
    if threats.quiet(kinds) {
        return None;
    }
    let me = Walker::read(bot, shared)?;
    let world = bot.world().ok()?;
    let (choice, path) = {
        let w = world.read();
        let choice = choose(&w, &threats, kinds, &me, s, yaw, hand, was);
        let path = me.path(&w, choice.keys.unwrap_or(hand), yaw, AHEAD);
        (choice, path)
    };
    let now = crate::client::tracking::client_ticks();
    run.way = Some((now, path));
    let keys = choice.keys?;
    run.keys = Some(keys);
    if was.is_none() && s.flag(setting::FEEDBACK) {
        let line = trf!(
            "modmsg.auto_dodge.dodge",
            format!("{:.0}", choice.before),
            format!("{:.0}", choice.after)
        );
        run.feedback.event(shared, now, line);
    }
    Some(hand & !(WALK_KEYS | MOVE_JUMP | MOVE_SPRINT | MOVE_SNEAK) | keys)
}

struct Choice {
    keys: Option<u8>,
    before: f32,
    after: f32,
}

#[allow(clippy::too_many_arguments)]
fn choose(
    w: &World,
    t: &Threats,
    kinds: Kinds,
    me: &Walker,
    s: &Store,
    yaw: f32,
    hand: u8,
    was: Option<u8>,
) -> Choice {
    let min = s.num(setting::MIN_DAMAGE);
    let cost = |keys: u8| {
        let path = me.path(w, keys, yaw, AHEAD);
        (t.expected(w, kinds, &path, min), peril(w, &path))
    };
    let (before, risk) = cost(hand);
    let calm = peril(w, &me.path(w, 0, yaw, AHEAD));
    let risk = (risk - calm).max(0.0);
    let stay = Choice {
        keys: None,
        before,
        after: before,
    };
    if before < min || before <= 0.0 {
        return stay;
    }
    let heading = DIRS.iter().position(|&d| d == hand & WALK_KEYS);
    let jumps: &[u8] = if s.flag(setting::JUMP) {
        &[0, MOVE_JUMP]
    } else {
        &[0]
    };
    let ways = std::iter::once((0, 0.0)).chain(DIRS.iter().enumerate().map(|(i, &dir)| {
        let off = heading.map_or(0, |h| {
            let d = h.abs_diff(i);
            d.min(DIRS.len() - d)
        });
        (
            if dir & MOVE_FORWARD != 0 {
                dir | MOVE_SPRINT
            } else {
                dir
            },
            off as f32 * TURN_COST,
        )
    }));
    let best = ways
        .flat_map(|(dir, off)| jumps.iter().map(move |&jump| (dir | jump, off)))
        .map(|(keys, off)| {
            let (damage, risk) = cost(keys);
            let total = damage + (risk - calm).max(0.0);
            (
                keys,
                damage,
                if was == Some(keys) {
                    total * KEPT
                } else {
                    total + off
                },
            )
        })
        .min_by(|a, b| a.2.total_cmp(&b.2));
    match best {
        Some((keys, after, total)) if total <= (before + risk) * WORTH_IT => Choice {
            keys: Some(keys),
            before,
            after,
        },
        _ => stay,
    }
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let (aim, rate) = (run.aim, run.turn);
    run.silent
        .toward(bot, Look { yaw, pitch }, flags, aim, rate, true)
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped | Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }
    if !enabled() {
        return;
    }
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    if !s.flag(setting::BREAK_CARTS) || hit_cart(bot, shared, s, run).is_none() {
        run.aim = None;
    }
}

fn hit_cart(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run) -> Option<()> {
    use crate::play::interaction::is_using_item;

    let now = crate::client::tracking::client_ticks();
    let threats = threats::now(bot, shared)?;
    let carts = Kinds {
        carts: true,
        crystals: false,
        anchors: false,
        arrows: false,
        own: false,
        dives: false,
    };
    if threats.quiet(carts)
        || super::freecam::active()
        || is_using_item()
        || crate::play::riding::hands_busy()
        || hands::taken(Owner::Dodge, now, hands::ANY)
    {
        return None;
    }
    let armed = {
        let st = shared.lock().unwrap();
        let held = st
            .session
            .hotbar
            .get(usize::from(st.session.hotbar_selected));
        held.is_some_and(|x| super::triggerbot::is_weapon(x.item))
            && st.session.attack_strength >= CHARGE
    };
    if !armed {
        return None;
    }
    let (eye, look) = sent_view(bot)?;
    let body = super::auto_web::corners(
        &bot.component::<azalea::entity::Physics>()
            .ok()?
            .bounding_box,
    );
    let min = s.num(setting::MIN_DAMAGE);
    let (cart, bounds, aimed) = {
        let world = bot.world().ok()?;
        let w = world.read();
        let near = threats
            .blasts(carts)
            .filter(|b| threats.deals(&w, b, &body) >= min)
            .find_map(|b| match (b.source, b.bounds) {
                (Source::Cart(entity), Some((min, max)))
                    if sees_box(&w, eye, look_at(eye, centre(min, max)), REACH, min, max) =>
                {
                    Some((entity, (min, max)))
                }
                _ => None,
            });
        let (cart, bounds) = near?;
        (
            cart,
            bounds,
            sees_box(&w, eye, look, REACH, bounds.0, bounds.1),
        )
    };
    if run.aim.is_none() {
        run.turn = roll_range(s.range(setting::TURN));
    }
    run.aim = Some(centre(bounds.0, bounds.1));
    hands::commit(Owner::Dodge, now);
    if aimed && bot.component::<AttackQueued>().is_err() {
        super::auto_mace::queue_attack(bot, shared, cart);
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, tr!("modmsg.auto_dodge.cart"));
        }
    }
    Some(())
}
