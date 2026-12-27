use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea_inventory::components::PotionContents;
use azalea_registry::builtin::{ItemKind, Potion};

use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::Restore;
use super::registry::{Id, auto_potion as setting};
use super::sent::{Look, outline_trace};
use super::throws::{self, Aimer, Armed};
use super::turn::put_look;
use super::{Edge, Phase, Store, delay_ticks, store};
use crate::play::interaction::is_using_item;
use crate::session::SharedMutex;

const PITCH: f32 = 90.0;
const TIMEOUT: i64 = 20;
const GROUND: f64 = 3.2;

static EDGE: Edge = Edge::new(Id::AutoPotion);

static BUSY: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    job: Option<Job>,
    aimer: Aimer,
    restore: Option<Restore>,
    next: i64,
    back_at: i64,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        aimer: Aimer::IDLE,
        restore: None,
        next: 0,
        back_at: 0,
        feedback: Feedback::NEW,
    };
}

#[derive(Clone, Copy)]
struct Job {
    started: i64,
    look: Look,
    armed: Armed,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoPotion)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = run.job.map(|_| PITCH);
    run.aimer.steer(
        bot,
        Look { yaw, pitch },
        flags,
        store().choice(setting::ROTATE),
        want,
    )
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            BUSY.store(false, Relaxed);
            LOOK_OUT.store(false, Relaxed);
            shared.lock().unwrap().session.auto_potion = None;
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let camera = throws::camera_look(shared);
    if run.job.is_none() && now >= run.next {
        run.job = start(bot, shared, s, run, camera, now);
    }
    if let Some(job) = run.job {
        run.job = step(bot, shared, s, run, job, now);
    }
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, true);
    }
    let busy = run.job.is_some() || run.restore.is_some();
    throws::hold_hand(&BUSY, Owner::Potion, busy, now);

    let want = run.job.map(|_| PITCH);
    let aim = run
        .aimer
        .camera(bot, camera, s.choice(setting::ROTATE), want, now);
    put_look(shared, &LOOK_OUT, aim, |s| &mut s.auto_potion);
}

fn start(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    camera: Look,
    now: i64,
) -> Option<Job> {
    let health = bot.health().ok()?;
    if health <= 0.0 || health > s.num(setting::HEALTH) || !throws::allowed(bot, shared) {
        return None;
    }
    let selected = bot.selected_hotbar_slot().ok()?;
    let Some((slot, cooling)) = throws::find_by(bot, selected, |d| {
        d.kind == ItemKind::SplashPotion
            && d.get_component::<PotionContents>()
                .is_some_and(|p| matches!(p.potion, Some(Potion::Healing | Potion::StrongHealing)))
    }) else {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .once(shared, now, crate::lang::tr!("modmsg.auto_potion.missing"));
        }
        return None;
    };
    if cooling || !grounded(bot) || hands::taken(Owner::Potion, now, hands::ANY) {
        return None;
    }
    run.aimer.start(s.range(setting::TURN));
    let switch = delay_ticks(s.range(setting::SWITCH));
    let armed = Armed::take(&mut run.restore, bot, selected, slot, switch, now);
    Some(Job {
        started: now,
        look: camera,
        armed,
    })
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    job: Job,
    now: i64,
) -> Option<Job> {
    if now > job.started + TIMEOUT || job.armed.lost(bot) || !throws::allowed(bot, shared) {
        return None;
    }
    if now < job.armed.ready || !throws::aimed(bot, PITCH) {
        return Some(job);
    }
    if job.armed.throw(bot, shared) {
        run.next = now + delay_ticks(s.range(setting::DELAY)).max(1);
        run.back_at = now + 1;
        run.aimer.turn_back(job.look, now);
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_potion.thrown"));
        }
    }
    None
}

fn grounded(bot: &Client) -> bool {
    let (Ok(eye), Ok(world)) = (bot.eye_position(), bot.world()) else {
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];
    !outline_trace(&world.read(), eye, [eye[0], eye[1] - GROUND, eye[2]]).miss
}
