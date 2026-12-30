use std::sync::Mutex;

use azalea::Client;
use azalea::entity::Physics;
use azalea_registry::builtin::ItemKind;

use super::hands::{self, Owner};
use super::hotbar::Restore;
use super::registry::{Id, auto_shield as setting};
use super::sent::{Look, look_at, sent_view};
use super::threats::{self, Kinds};
use super::turn::SilentTurn;
use super::{Edge, Phase, Store, auto_dodge, roll_range, store, throws};
use crate::play::interaction::{hold_off_repeat, is_using_item, module_use_item, using_hand};
use crate::session::{InteractionHand, SharedMutex};
use crate::util::mth::wrap_degrees;

const SHORTEST: i64 = 8;
const LONGEST: i64 = 30;
const REST: i64 = 20;
const LINGER: i64 = 3;
const RETRY: i64 = 4;
const COVERED: f32 = 70.0;

static EDGE: Edge = Edge::new(Id::AutoShield);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    up: Option<i64>,
    dived: i64,
    next: i64,
    retry: i64,
    aim: Option<[f64; 3]>,
    silent: SilentTurn,
    turn: f32,
    restore: Option<Restore>,
}

impl Run {
    const IDLE: Run = Run {
        up: None,
        dived: i64::MIN / 2,
        next: 0,
        retry: 0,
        aim: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        restore: None,
    };
}

#[derive(Clone, Copy)]
struct Danger {
    from: [f64; 3],
    dive: bool,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoShield)
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let (aim, rate) = (run.aim, run.turn);
    run.silent
        .toward(bot, Look { yaw, pitch }, flags, aim, rate, true)
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let hand = (held, clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            return if run.up.is_some() {
                (false, false)
            } else {
                hand
            };
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }
    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let threat = danger(bot, shared, s, now);

    if threat.is_some_and(|t| t.dive) {
        run.dived = now;
    }

    if let Some(at) = run.up {
        let still = is_using_item();
        let due = now - at < SHORTEST
            || now - run.dived <= LINGER
            || (threat.is_some() && now - at < LONGEST);
        if still && due {
            hold_off_repeat();
            hands::commit(Owner::Shield, now);
            run.aim = threat.and_then(|t| turn_to(bot, s, t.from)).or(run.aim);
            return (true, false);
        }
        run.up = None;
        run.aim = None;
        run.next = now + REST;
        return if still { (false, false) } else { hand };
    }
    if !is_using_item() {
        Restore::release(&mut run.restore, bot, now, true);
    }
    let Some(Danger { from, dive }) = threat else {
        return hand;
    };
    if now < run.retry
        || (now < run.next && !dive)
        || is_using_item()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || hands::taken(Owner::Shield, now, hands::ANY)
    {
        return hand;
    }
    let Ok(selected) = bot.selected_hotbar_slot() else {
        return hand;
    };
    let found = throws::find(bot, selected, ItemKind::Shield)
        .filter(|&(slot, _)| slot.is_none() || s.flag(setting::HOTBAR));
    let Some((slot, false)) = found else {
        return hand;
    };
    let arm = if slot.is_some() {
        InteractionHand::Main
    } else {
        InteractionHand::Off
    };
    if let Some(slot) = slot.filter(|&i| i != selected) {
        Restore::take(&mut run.restore, bot, selected, slot, now);
    }
    if module_use_item(bot, shared, arm) && using_hand() == Some(arm) {
        run.turn = roll_range(s.range(setting::TURN));
        run.up = Some(now);
        run.aim = turn_to(bot, s, from);
        hands::commit(Owner::Shield, now);
        return (true, false);
    }
    run.retry = now + RETRY;
    hand
}

fn danger(bot: &Client, shared: &SharedMutex, s: &Store, now: i64) -> Option<Danger> {
    let blasts = s.flag(setting::BLASTS);
    let kinds = Kinds {
        carts: blasts,
        crystals: blasts,
        anchors: blasts,
        arrows: s.flag(setting::ARROWS),
        own: false,
        dives: s.flag(setting::DIVES),
    };
    let threats = threats::now(bot, shared)?;
    if threats.quiet(kinds) {
        return None;
    }
    let min = s.num(setting::MIN_DAMAGE);
    let way = if auto_dodge::enabled() {
        auto_dodge::way(now)
    } else {
        None
    };
    let body = super::auto_web::corners(&bot.component::<Physics>().ok()?.bounding_box);
    let selected = bot.selected_hotbar_slot().ok()?;
    let totem = matches!(
        throws::find(bot, selected, ItemKind::TotemOfUndying),
        Some((None, _))
    );
    let world = bot.world().ok()?;
    let w = world.read();
    if way
        .as_ref()
        .is_some_and(|way| threats.expected(&w, kinds, way, 0.0) < min)
    {
        return None;
    }
    let dive = threats.dive(
        kinds,
        way.as_deref().unwrap_or(std::slice::from_ref(&body)),
        min,
    );
    if let Some(dive) = dive.filter(|d| !(d.axe && totem)) {
        return Some(Danger {
            from: dive.from,
            dive: true,
        });
    }
    threats
        .worst(&w, kinds, &body, min)
        .map(|from| Danger { from, dive: false })
}

fn turn_to(bot: &Client, s: &Store, from: [f64; 3]) -> Option<[f64; 3]> {
    if !s.flag(setting::FACE) {
        return None;
    }
    let (eye, look) = sent_view(bot)?;
    let level = [from[0], eye[1], from[2]];
    (wrap_degrees(look_at(eye, level).yaw - look.yaw).abs() > COVERED).then_some(level)
}
