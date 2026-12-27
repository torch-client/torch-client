use std::sync::Mutex;

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::Health;
use azalea_registry::builtin::ItemKind;

use super::auto_web::corners;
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

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    target: Option<(AzEntity, i64)>,
    side: f64,
    turns: i64,
    totem: bool,
    popped: i64,
}

impl Run {
    const IDLE: Run = Run {
        target: None,
        side: 1.0,
        turns: 0,
        totem: false,
        popped: i64::MIN / 2,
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
        run.side = if roll(0.0, 1.0) < 0.5 { 1.0 } else { -1.0 };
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
    let world = bot.world().ok()?;
    let w = world.read();
    let held = hand & (MOVE_JUMP | MOVE_SNEAK);
    let calm = peril(&w, &me.path(&w, held, yaw, AHEAD)) + if me.on_ground { 0.0 } else { DRIFT };
    let step = |keys: u8| {
        let path = me.path(&w, keys | held, yaw, AHEAD);
        let moves = match (path.first(), path.last()) {
            (Some(a), Some(b)) => (b.0[0] - a.0[0]).hypot(b.0[2] - a.0[2]) >= BLOCKED,
            _ => false,
        };
        (peril(&w, &path) <= calm, moves)
    };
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
