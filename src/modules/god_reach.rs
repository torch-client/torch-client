use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea_core::position::Vec3;

use super::auto_bow::pick;
use super::feedback::Feedback;
use super::mace_kill::MaceKillServer;
use super::outline::{Box3, Outline};
use super::registry::{Id, god_reach as setting};
use super::sent::{Look, box_distance};
use super::{Edge, Phase, Store, store};
use crate::lang::{tr, trf};
use crate::play::interaction::{is_using_item, note_entity_attack, swing_attack};
use crate::session::SharedMutex;

const VANILLA_RANGE: f64 = 22.0;
const RETRY: i64 = 10;
const ANSWER: i64 = 10;

const OWNER: &str = "god_reach";
const BOX_ARGB: u32 = 0x2DFF_5555;

static EDGE: Edge = Edge::new(Id::GodReach);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);
static REQUEST: Mutex<Option<Request>> = Mutex::new(None);
static OUTCOME: Mutex<Option<Outcome>> = Mutex::new(None);
static PUT_BACK: AtomicBool = AtomicBool::new(false);

pub(crate) struct Request {
    pub id: i32,
    pub bounds: Box3,
    pub server: MaceKillServer,
}

#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Sent,
    NoWay,
}

struct Run {
    outline: Outline,
    feedback: Feedback,
    taken: bool,
    away: f64,
    sent_at: Option<i64>,
    retry: i64,
}

impl Run {
    const IDLE: Run = Run {
        outline: Outline::new(OWNER, true),
        feedback: Feedback::NEW,
        taken: false,
        away: 0.0,
        sent_at: None,
        retry: 0,
    };
}

pub(crate) fn take() -> Option<Request> {
    if !store().enabled(Id::GodReach) {
        return None;
    }
    REQUEST.lock().unwrap().take()
}

pub(crate) fn report(outcome: Outcome) {
    *OUTCOME.lock().unwrap() = Some(outcome);
}

pub(crate) fn note_teleport() {
    PUT_BACK.store(true, Relaxed);
}

pub fn tick(
    bot: &Client,
    shared: &SharedMutex,
    clicked: bool,
    held: bool,
    aimed: bool,
    charge: f32,
) -> bool {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return false,
        phase @ (Phase::Stopped | Phase::Started) => {
            let mut run = RUN.lock().unwrap();
            *run = Run::IDLE;
            run.outline.reset();
            *REQUEST.lock().unwrap() = None;
            *OUTCOME.lock().unwrap() = None;
            PUT_BACK.store(false, Relaxed);
            if matches!(phase, Phase::Stopped) {
                return false;
            }
        }
        Phase::Running => {}
    }
    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    run.taken &= held;
    results(bot, shared, s, &mut run, now);

    let target = if aimed { None } else { aim(bot, shared, s) };
    run.outline.show(
        target
            .as_ref()
            .filter(|_| s.flag(setting::RENDER))
            .map(|t| t.bounds),
        BOX_ARGB,
    );
    let auto = s.flag(setting::AUTO) && charge >= 1.0 && now >= run.retry;
    let Some(target) = target.filter(|_| (clicked || auto) && can_attack(bot, charge)) else {
        return run.taken;
    };

    run.away = target.away;
    run.taken |= clicked;
    *REQUEST.lock().unwrap() = Some(Request {
        id: target.id,
        bounds: target.bounds,
        server: s.choice(setting::SERVER),
    });
    swing_attack(bot, shared);
    note_entity_attack(bot);
    clicked || run.taken
}

struct Aimed {
    id: i32,
    bounds: Box3,
    away: f64,
}

fn aim(bot: &Client, shared: &SharedMutex, s: &Store) -> Option<Aimed> {
    if super::freecam::active() || crate::client::tracking::local_vehicle_id().is_some() {
        return None;
    }
    let camera = {
        let st = shared.lock().unwrap();
        if super::hands_off(&st) {
            return None;
        }
        Look::from_camera(st.camera_yaw, st.camera_pitch)
    };
    let eye = bot.eye_position().ok()?;
    let eye = [eye.x, eye.y, eye.z];
    let mut range = f64::from(s.num(setting::RANGE));
    if s.choice(setting::SERVER) == MaceKillServer::Vanilla {
        range = range.min(VANILLA_RANGE);
    }
    let t = pick(
        bot,
        eye,
        camera,
        range,
        f64::from(s.num(setting::FOV)),
        s.flag(setting::WALLS),
        None,
    )?;
    Some(Aimed {
        id: t.id,
        away: box_distance(eye, t.bounds.0, t.bounds.1),
        bounds: t.bounds,
    })
}

fn can_attack(bot: &Client, charge: f32) -> bool {
    if is_using_item() {
        return false;
    }
    let weapon = crate::play::spear::held_weapon(bot);
    weapon.piercing.is_none() && !weapon.cannot_attack(charge)
}

fn results(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) {
    let says = s.flag(setting::FEEDBACK);
    match OUTCOME.lock().unwrap().take() {
        Some(Outcome::Sent) => {
            run.sent_at = Some(now);
            if says {
                let away = format!("{:.0}", run.away);
                run.feedback
                    .event(shared, now, trf!("modmsg.god_reach.sent", away));
            }
        }
        Some(Outcome::NoWay) => {
            run.retry = now + RETRY;
            if says {
                run.feedback
                    .event(shared, now, tr!("modmsg.god_reach.no_way"));
            }
        }
        None => {}
    }
    if PUT_BACK.swap(false, Relaxed)
        && run
            .sent_at
            .take_if(|at| now - *at <= super::auto_web::ping_ticks(bot) + ANSWER)
            .is_some()
        && says
    {
        run.feedback
            .event(shared, now, tr!("modmsg.god_reach.put_back"));
    }
}

const DRIFT: f64 = 0.3;
const VANILLA_BUDGET: f64 = 100.0;
const COUNTED: u32 = 5;
const PAPER_BLOCKS: f64 = 10.0;
const PAPER_ALLOWANCE: u32 = 20;

pub(crate) fn fillers(server: MaceKillServer, start: Vec3, moves: &[Vec3]) -> Option<u32> {
    let (least, most) = match server {
        MaceKillServer::Vanilla => (0, COUNTED - 1),
        MaceKillServer::Paper => (1, PAPER_ALLOWANCE - 1),
    };
    (least..=most).find(|&n| (0..=1).all(|before| takes(server, start, moves, before + n)))
}

fn takes(server: MaceKillServer, start: Vec3, moves: &[Vec3], sent: u32) -> bool {
    let mut last = start;
    moves.iter().zip(0u32..).all(|(&to, i)| {
        let n = sent + i + 1;
        let away = start.distance_to(to) + DRIFT;
        let step = last.distance_to(to) + DRIFT;
        last = to;
        match server {
            MaceKillServer::Vanilla => {
                let counted = if n > COUNTED { 1 } else { n };
                away * away <= VANILLA_BUDGET * f64::from(counted)
            }
            MaceKillServer::Paper => {
                let left = PAPER_ALLOWANCE.saturating_sub(i).max(COUNTED);
                let counted = if n > left { 1 } else { n };
                away.max(step) <= PAPER_BLOCKS * f64::from(counted)
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Vec3 = Vec3 {
        x: 0.0,
        y: 64.0,
        z: 0.0,
    };

    fn trip(far: f64, climb: f64) -> [Vec3; 5] {
        let up = 64.0 + climb;
        [
            Vec3::new(far, up, 0.0),
            Vec3::new(far, 64.0, 0.0),
            Vec3::new(0.0, up, 0.0),
            START,
            Vec3::new(0.0, 64.01, 0.0),
        ]
    }

    #[test]
    fn vanilla_takes_seventeen_blocks_and_no_more() {
        assert_eq!(
            fillers(MaceKillServer::Vanilla, START, &trip(8.0, 0.05)),
            Some(0)
        );
        assert_eq!(
            fillers(MaceKillServer::Vanilla, START, &trip(16.0, 0.05)),
            Some(2)
        );
        assert_eq!(
            fillers(MaceKillServer::Vanilla, START, &trip(18.0, 0.05)),
            None
        );
    }

    #[test]
    fn paper_takes_a_hundred_over_a_hill() {
        assert_eq!(
            fillers(MaceKillServer::Paper, START, &trip(100.0, 5.0)),
            Some(10)
        );
        assert_eq!(
            fillers(MaceKillServer::Paper, START, &trip(100.0, 30.0)),
            Some(10)
        );
        assert_eq!(
            fillers(MaceKillServer::Paper, START, &trip(170.0, 5.0)),
            None
        );
    }
}
