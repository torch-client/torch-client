use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea::entity::Physics;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, ItemKind};
use azalea_world::World;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::auto_web::{corners, is_web};
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::{Restore, held_or_first};
use super::outline::Box3;
use super::place::{Fired, Want, bucket};
use super::registry::{Id, escape_web as setting, options};
use super::scaffold::aim::WorldCells;
use super::sent::Look;
use super::throws::{self, Aimer, Armed};
use super::turn::{put_look, walk_keys};
use super::{Edge, Phase, Store, delay_ticks, store};
use crate::gui::keybinds::Bound;
use crate::play::interaction::is_using_item;
use crate::play::placement::predict_bucket;
use crate::renderer::dimension::{Dimension, current};
use crate::session::SharedMutex;

options! {
    pub enum EscapeMode {
        Bucket = "Bucket",
    }
}

const REACH: f64 = 4.5;
const TIMEOUT: i64 = 40;
const ARRIVE_TICKS: i64 = 40;
const FLOW_TICKS: i64 = 40;
const SCOOP_TICKS: i64 = 100;
const RETRY_TICKS: i64 = 10;

static EDGE: Edge = Edge::new(Id::EscapeWeb);

static PRESSED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    job: Option<Job>,
    want: Option<Look>,
    aimer: Aimer,
    restore: Option<Restore>,
    back_at: i64,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        want: None,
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
    poured: Option<Poured>,
}

#[derive(Clone, Copy)]
pub(super) struct Poured {
    cell: BlockPos,
    at: i64,
    seen: bool,
    scoop_at: i64,
}

impl Poured {
    pub fn new(cell: BlockPos, now: i64) -> Poured {
        Poured {
            cell,
            at: now,
            seen: false,
            scoop_at: now,
        }
    }

    pub fn age(&self, now: i64) -> i64 {
        now - self.at
    }

    pub fn find(&mut self, bot: &Client) -> Option<(bool, Option<Look>)> {
        let (Ok(eye), Ok(world)) = (bot.eye_position(), bot.world()) else {
            return None;
        };
        let w = world.read();
        let source = w
            .get_block_state(self.cell)
            .map(FluidState::from)
            .is_some_and(|f| f.kind == FluidKind::Water && f.is_source());
        self.seen |= source;
        let aim = if source {
            bucket::drain_candidates(&w, [eye.x, eye.y, eye.z], REACH, self.cell)
                .first()
                .map(|click| click.look)
        } else {
            None
        };
        Some((source, aim))
    }

    pub fn expected(&self, now: i64) -> bool {
        !self.seen && self.age(now) < ARRIVE_TICKS
    }

    pub fn scoop(&mut self, bot: &Client, shared: &SharedMutex, now: i64) {
        if now >= self.scoop_at && bucket::fire_drain(bot, self.cell, REACH) == Fired::Placed {
            crate::play::interaction::swing_hand(
                bot,
                shared,
                crate::session::InteractionHand::Main,
            );
            self.scoop_at = now + RETRY_TICKS;
        }
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::EscapeWeb)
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
    let want = run.want;
    let (sent_yaw, sent_pitch, flags) = run.aimer.steer_to(
        bot,
        Look { yaw, pitch },
        flags,
        store().choice(setting::ROTATE),
        want,
    )?;
    Some((sent_yaw, sent_pitch, walk_keys(flags, yaw, sent_yaw, true)))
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
            shared.lock().unwrap().session.escape_web = None;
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
        && !hands::taken(Owner::EscapeWeb, now, hands::ANY)
        && wanted(bot, shared, s, run, now)
    {
        run.aimer.start(s.range(setting::TURN));
        run.job = Some(Job {
            started: now,
            look: camera,
            armed: None,
            poured: None,
        });
    }
    run.want = None;
    if let Some(job) = run.job {
        run.job = match s.choice(setting::MODE) {
            EscapeMode::Bucket => step(bot, shared, s, run, job, camera, now),
        };
        if run.job.is_none() {
            run.want = None;
            run.back_at = now + delay_ticks(s.range(setting::BACK)).max(1);
            if s.flag(setting::LOOK_BACK) {
                run.aimer.turn_back(job.look, now);
            }
        }
    }
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }
    let busy = run.job.is_some() || run.restore.is_some();
    throws::hold_hand(&BUSY, Owner::EscapeWeb, busy, now);

    let aim = run
        .aimer
        .camera_to(bot, camera, s.choice(setting::ROTATE), run.want, now);
    put_look(shared, &LOOK_OUT, aim, |s| &mut s.escape_web);
}

fn wanted(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> bool {
    let Some(body) = body(bot) else {
        return false;
    };
    let webbed = bot
        .world()
        .is_ok_and(|world| !webs(&world.read(), &body).is_empty());
    let why = if !webbed {
        crate::lang::tr!("modmsg.escape_web.free")
    } else if current() == Dimension::Nether {
        crate::lang::tr!("modmsg.escape_web.nether")
    } else if bot
        .selected_hotbar_slot()
        .ok()
        .and_then(|held| water_slot(shared, held))
        .is_none()
    {
        crate::lang::tr!("modmsg.escape_web.missing")
    } else {
        return true;
    };
    if s.flag(setting::FEEDBACK) {
        run.feedback.event(shared, now, why);
    }
    false
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    camera: Look,
    now: i64,
) -> Option<Job> {
    if is_using_item() || bot.is_mining() {
        let over = job
            .poured
            .map_or(job.started + TIMEOUT, |p| p.at + SCOOP_TICKS);
        return (now <= over).then_some(job);
    }
    if !throws::allowed(bot, shared) || job.armed.is_some_and(|armed| armed.lost(bot)) {
        return None;
    }
    let going = match job.poured {
        None => fill(bot, shared, s, run, &mut job, camera, now),
        Some(poured) => scoop(bot, shared, s, run, &mut job, poured, now),
    };
    going.then_some(job)
}

fn fill(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    job: &mut Job,
    camera: Look,
    now: i64,
) -> bool {
    let (Some(body), Ok(eye), Ok(world)) = (body(bot), bot.eye_position(), bot.world()) else {
        return false;
    };
    let (free, plan) = {
        let w = world.read();
        let webs = webs(&w, &body);
        (
            webs.is_empty(),
            pour(&w, [eye.x, eye.y, eye.z], camera.yaw, &webs),
        )
    };
    if free || now > job.started + TIMEOUT {
        return false;
    }
    let Some((look, cell)) = plan else {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.escape_web.blocked"));
        }
        return false;
    };
    run.want = Some(look);
    if now == job.started {
        return true;
    }
    let Some(armed) = job.armed else {
        let Ok(selected) = bot.selected_hotbar_slot() else {
            return false;
        };
        let Some(slot) = water_slot(shared, selected) else {
            return false;
        };
        let switch = delay_ticks(s.range(setting::SWITCH));
        job.armed = Some(Armed::take(
            &mut run.restore,
            bot,
            selected,
            Some(slot),
            switch,
            now,
        ));
        return true;
    };
    if now >= armed.ready
        && bucket::fire_pour(bot, &Want { cell, state: None }, REACH) == Fired::Placed
    {
        crate::play::interaction::swing_hand(bot, shared, crate::session::InteractionHand::Main);
        job.poured = Some(Poured::new(cell, now));
    }
    true
}

fn scoop(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    job: &mut Job,
    mut poured: Poured,
    now: i64,
) -> bool {
    let (Some(body), Ok(world), Some((source, aim))) = (body(bot), bot.world(), poured.find(bot))
    else {
        return false;
    };
    let webbed = !webs(&world.read(), &body).is_empty();
    let waited = poured.age(now);
    if !source {
        return poured.expected(now);
    }
    job.poured = Some(poured);
    let flowed = !webbed || waited >= FLOW_TICKS;
    if !s.flag(setting::RESCOOP) {
        return !flowed;
    }
    if waited >= SCOOP_TICKS {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.escape_web.left"));
        }
        return false;
    }
    run.want = aim;
    if flowed {
        poured.scoop(bot, shared, now);
        job.poured = Some(poured);
    }
    true
}

fn pour(w: &World, eye: [f64; 3], yaw: f32, webs: &[BlockPos]) -> Option<(Look, BlockPos)> {
    let held = ItemStack::new(ItemKind::WaterBucket, 1);
    let (min_y, height) = (w.chunks.min_y(), w.chunks.height());
    let tracer = WorldCells {
        world: w,
        item: BlockKind::Air,
    };
    let level = (yaw / 90.0).round() * 90.0;
    let down = Look { yaw, pitch: 90.0 };
    let looks = [0.0, 90.0, -90.0, 180.0].map(|turn| Look {
        yaw: level + turn,
        pitch: 0.0,
    });
    std::iter::once(down).chain(looks).find_map(|look| {
        let hit = tracer.trace(eye, look, REACH)?;
        let (cell, _) = predict_bucket(&held, &hit, min_y, height, |at| w.get_block_state(at))?;
        webs.iter()
            .any(|&web| reaches(cell, web))
            .then_some((look, cell))
    })
}

fn reaches(cell: BlockPos, web: BlockPos) -> bool {
    let (dx, dy, dz) = (cell.x - web.x, cell.y - web.y, cell.z - web.z);
    matches!((dx.abs() + dz.abs(), dy), (0, 1) | (1, 0))
}

fn webs(w: &World, (min, max): &Box3) -> Vec<BlockPos> {
    const INSET: f64 = 1.0e-5;
    let cells = |i: usize| (min[i] + INSET).floor() as i32..=(max[i] - INSET).floor() as i32;
    cells(1)
        .flat_map(|y| cells(0).flat_map(move |x| cells(2).map(move |z| BlockPos::new(x, y, z))))
        .filter(|&cell| is_web(w, cell))
        .collect()
}

fn body(bot: &Client) -> Option<Box3> {
    bot.component::<Physics>()
        .ok()
        .map(|p| corners(&p.bounding_box))
}

fn water_slot(shared: &SharedMutex, selected: u8) -> Option<u8> {
    let st = shared.lock().unwrap();
    held_or_first(selected, |i| {
        st.session
            .hotbar
            .get(i as usize)
            .is_some_and(|x| x.item == "water_bucket")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_reaches_a_web_from_over_it_or_beside_it() {
        let web = BlockPos::new(0, 64, 0);
        assert!(reaches(BlockPos::new(0, 65, 0), web));
        assert!(reaches(BlockPos::new(1, 64, 0), web));
        assert!(reaches(BlockPos::new(0, 64, -1), web));
        assert!(!reaches(BlockPos::new(0, 63, 0), web));
        assert!(!reaches(BlockPos::new(1, 64, 1), web));
        assert!(!reaches(BlockPos::new(1, 65, 0), web));
    }
}
