use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea_registry::builtin::ItemKind;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::feedback::Feedback;
use super::hotbar::Restore;
use super::registry::{Id, pearl_catch as setting};
use super::sent::Look;
use super::throws::{self, Aimer, Armed};
use super::{Edge, Phase, Store, delay_ticks, store};
use crate::gui::keybinds::Bound;
use crate::play::interaction::is_using_item;
use crate::session::SharedMutex;

const PITCH: f32 = -90.0;
const TIMEOUT: i64 = 60;

static EDGE: Edge = Edge::new(Id::PearlCatch);

static PRESSED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    job: Option<Job>,
    aimer: Aimer,
    restore: Option<Restore>,
    back_at: i64,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        aimer: Aimer::IDLE,
        restore: None,
        back_at: 0,
        feedback: Feedback::NEW,
    };
}

#[derive(Clone, Copy)]
struct Job {
    started: i64,
    look: Look,
    armed: Option<Armed>,
    charge_at: Option<i64>,
}

pub fn enabled() -> bool {
    store().enabled(Id::PearlCatch)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !enabled() {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        PRESSED.store(true, Relaxed);
    }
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
            if let Some(r) = run.restore {
                r.put_back(bot);
            }
            BUSY.store(false, Relaxed);
            LOOK_OUT.store(false, Relaxed);
            shared.lock().unwrap().session.pearl_catch = None;
            return;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            PRESSED.store(false, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let pressed = PRESSED.swap(false, Relaxed);
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let idle = run.job.is_none() && run.restore.is_none() && run.aimer.settled();
    if !pressed && idle && !LOOK_OUT.load(Relaxed) {
        BUSY.store(false, Relaxed);
        return;
    }

    let camera = throws::camera_look(shared);
    if pressed
        && run.job.is_none()
        && !super::auto_wind_charge::busy()
        && !super::escape_web::busy()
        && !super::elytra_swap::busy()
        && !super::auto_mace::swinging()
    {
        run.aimer.start(s.range(setting::TURN));
        run.job = Some(Job {
            started: now,
            look: camera,
            armed: None,
            charge_at: None,
        });
    }
    if let Some(job) = run.job {
        run.job = step(bot, shared, s, run, job, now);
    }
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }
    BUSY.store(run.job.is_some() || run.restore.is_some(), Relaxed);

    let want = run.job.map(|_| PITCH);
    let aim = run
        .aimer
        .camera(bot, camera, s.choice(setting::ROTATE), want, now);
    if aim.is_some() || LOOK_OUT.load(Relaxed) {
        LOOK_OUT.store(aim.is_some(), Relaxed);
        shared.lock().unwrap().session.pearl_catch = aim;
    }
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    now: i64,
) -> Option<Job> {
    if now > job.started + TIMEOUT || !throws::allowed(bot, shared) {
        return None;
    }
    let selected = bot.selected_hotbar_slot().ok()?;
    let pearl = throws::find(bot, selected, ItemKind::EnderPearl);
    let charge = throws::find(bot, selected, ItemKind::WindCharge);
    let item = match job.charge_at {
        None => pearl.filter(|_| charge.is_some_and(|(_, cooling)| !cooling)),
        Some(_) => charge,
    };
    if (job.charge_at.is_none() && pearl.is_none()) || charge.is_none() {
        if s.flag(setting::FEEDBACK) {
            let line = if charge.is_none() {
                crate::lang::tr!("modmsg.pearl_catch.no_charge")
            } else {
                crate::lang::tr!("modmsg.pearl_catch.no_pearl")
            };
            run.feedback.event(shared, now, line);
        }
        return None;
    }
    let Some((slot, false)) = item else {
        return Some(job);
    };

    let armed = match job.armed {
        Some(armed) if armed.lost(bot) => return None,
        Some(armed) => armed,
        None => {
            let switch = delay_ticks(s.range(setting::SWITCH));
            let mut armed = Armed::take(&mut run.restore, bot, selected, slot, switch, now);
            armed.ready = armed.ready.max(job.charge_at.unwrap_or(now));
            job.armed = Some(armed);
            armed
        }
    };
    if now < armed.ready || !throws::aimed(bot, PITCH) {
        return Some(job);
    }
    if !armed.throw(bot, shared) {
        return None;
    }
    if job.charge_at.is_none() {
        job.charge_at = Some(now + delay_ticks(s.range(setting::DELAY)).max(1));
        job.armed = None;
        return Some(job);
    }
    run.back_at = now + delay_ticks(s.range(setting::BACK)).max(1);
    if s.flag(setting::LOOK_BACK) {
        run.aimer.turn_back(job.look, now);
    }
    None
}
