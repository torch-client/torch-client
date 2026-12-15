use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::Physics;
use azalea_registry::builtin::ItemKind;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::feedback::Feedback;
use super::hotbar::Restore;
use super::registry::options;
use super::registry::{Id, auto_wind_charge as setting};
use super::sent::{Look, outline_trace};
use super::throws::{self, Aimer, Armed};
use super::{Edge, Phase, Store, delay_ticks, store};
use crate::gui::keybinds::Bound;
use crate::play::interaction::is_using_item;
use crate::session::SharedMutex;

options! {
    pub enum WindTrigger {
        Jump = "Jump",
        DoubleTap = "Double tap",
        Key = "Key",
    }
}

const PITCH: f32 = 90.0;
const TIMEOUT: i64 = 40;
const LANDING_NEAR: f64 = 1.5;
const LANDING_TICKS: f64 = 8.0;
const COOLDOWN: i64 = 10;
const LAUNCH_TICKS: i64 = 20;

static EDGE: Edge = Edge::new(Id::AutoWindCharge);

static TAPPED: AtomicBool = AtomicBool::new(false);
static LAST_TAP: Mutex<Option<f32>> = Mutex::new(None);

static BUSY: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);
static THROWN_AT: AtomicI64 = AtomicI64::new(i64::MIN / 2);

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
    starts: i64,
    look: Look,
    armed: Option<Armed>,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoWindCharge)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn launching() -> bool {
    enabled()
        && (0..=LAUNCH_TICKS)
            .contains(&(crate::client::tracking::client_ticks() - THROWN_AT.load(Relaxed)))
}

pub fn tap(now: f32) {
    if !enabled() {
        return;
    }
    match store().choice(setting::TRIGGER) {
        WindTrigger::Jump => TAPPED.store(true, Relaxed),
        WindTrigger::DoubleTap => {
            let window = store().num(setting::WINDOW) / 1000.0;
            let mut last = LAST_TAP.lock().unwrap();
            if last.is_some_and(|t| now - t <= window) {
                *last = None;
                TAPPED.store(true, Relaxed);
            } else {
                *last = Some(now);
            }
        }
        WindTrigger::Key => {}
    }
}

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !enabled() || store().choice(setting::TRIGGER) != WindTrigger::Key {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        TAPPED.store(true, Relaxed);
    }
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = run.job.and_then(|j| j.armed).map(|_| PITCH);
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
            shared.lock().unwrap().session.auto_wind_charge = None;
            return;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            TAPPED.store(false, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let tapped = TAPPED.swap(false, Relaxed);
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let idle = run.job.is_none() && run.restore.is_none() && run.aimer.settled();
    if !tapped && idle && !LOOK_OUT.load(Relaxed) {
        BUSY.store(false, Relaxed);
        return;
    }

    let camera = throws::camera_look(shared);
    if tapped
        && run.job.is_none()
        && !super::pearl_catch::busy()
        && !super::escape_web::busy()
        && !super::elytra_swap::busy()
        && wanted(bot, s, now)
    {
        run.aimer.start(s.range(setting::TURN));
        run.job = Some(Job {
            starts: now + delay_ticks(s.range(setting::DELAY)),
            look: camera,
            armed: None,
        });
    }
    if let Some(job) = run.job {
        run.job = step(bot, shared, s, run, job, now);
    }
    if run.job.is_some() && s.flag(setting::LANDING) {
        let _ = bot.set_jumping(false);
    }
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }
    let armed = run.job.is_some_and(|j| j.armed.is_some());
    BUSY.store(armed || run.restore.is_some(), Relaxed);

    let want = armed.then_some(PITCH);
    let aim = run
        .aimer
        .camera(bot, camera, s.choice(setting::ROTATE), want, now);
    if aim.is_some() || LOOK_OUT.load(Relaxed) {
        LOOK_OUT.store(aim.is_some(), Relaxed);
        shared.lock().unwrap().session.auto_wind_charge = aim;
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
    if now > job.starts + TIMEOUT || !throws::allowed(bot, shared) {
        return None;
    }
    if now < job.starts {
        return Some(job);
    }

    let selected = bot.selected_hotbar_slot().ok()?;
    let Some((slot, cooling)) = throws::find(bot, selected, ItemKind::WindCharge) else {
        if s.flag(setting::FEEDBACK) {
            run.feedback.event(
                shared,
                now,
                crate::lang::tr!("modmsg.auto_wind_charge.missing"),
            );
        }
        return None;
    };
    if cooling || now - THROWN_AT.load(Relaxed) < COOLDOWN {
        return Some(job);
    }

    let Some(armed) = job.armed else {
        if super::auto_mace::engaged() || !near_ground(bot, s) {
            return Some(job);
        }
        let switch = delay_ticks(s.range(setting::SWITCH));
        job.armed = Some(Armed::take(
            &mut run.restore,
            bot,
            selected,
            slot,
            switch,
            now,
        ));
        return Some(job);
    };
    if armed.lost(bot) {
        return None;
    }
    let on_ground = bot.component::<Physics>().is_ok_and(|p| p.on_ground());
    if !throws::aimed(bot, PITCH) || now < armed.ready || (s.flag(setting::LANDING) && !on_ground) {
        return Some(job);
    }
    if !armed.throw(bot, shared) {
        return None;
    }
    THROWN_AT.store(now, Relaxed);
    run.back_at = now + delay_ticks(s.range(setting::BACK)).max(1);
    if s.flag(setting::LOOK_BACK) {
        run.aimer.turn_back(job.look, now);
    }
    if s.flag(setting::JUMP) && on_ground {
        let _ = bot.set_jumping(true);
    }
    None
}

fn wanted(bot: &Client, s: &Store, now: i64) -> bool {
    if s.choice(setting::TRIGGER) != WindTrigger::Jump {
        return true;
    }
    !bot.crouching()
        && !bot
            .component::<Physics>()
            .is_ok_and(|p| p.is_in_water() || p.is_in_lava())
        && now - THROWN_AT.load(Relaxed) >= COOLDOWN
        && bot
            .selected_hotbar_slot()
            .ok()
            .and_then(|selected| throws::find(bot, selected, ItemKind::WindCharge))
            .is_some_and(|(_, cooling)| !cooling)
}

fn near_ground(bot: &Client, s: &Store) -> bool {
    let Ok((on_ground, fall)) = bot
        .component::<Physics>()
        .map(|p| (p.on_ground(), (-p.velocity.y).max(0.0)))
    else {
        return false;
    };
    if on_ground {
        return true;
    }
    let depth = if s.flag(setting::LANDING) {
        LANDING_NEAR + fall * LANDING_TICKS
    } else {
        s.num(setting::MAX_HEIGHT) as f64 + fall
    };
    let (Ok(feet), Ok(world)) = (bot.position(), bot.world()) else {
        return false;
    };
    let w = world.read();
    !outline_trace(
        &w,
        [feet.x, feet.y, feet.z],
        [feet.x, feet.y - depth, feet.z],
    )
    .miss
}
