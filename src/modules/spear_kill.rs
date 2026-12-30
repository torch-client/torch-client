use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::ItemKind;

use super::auto_bow::{Target, inflate, pick};
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::Restore;
use super::outline::Outline;
use super::registry::{Id, spear_kill as setting};
use super::sent::{
    Look, box_distance, centre, cos_toward, eye_next_tick, look_at, ray_hits, sent_view,
    view_vector,
};
use super::turn::{self, Shape, SilentTurn};
use super::{Edge, Phase, Store, roll_range, store};
use crate::items::kinetic::{Kinetic, kinetic};
use crate::lang::{tr, trf};
use crate::play::interaction::{is_using_item, module_use_item, use_ticks, using_hand};
use crate::session::{InteractionHand, SharedMutex};

const MIN_REACH: f64 = 2.0;
const MAX_REACH: f64 = 4.5;
const MARGIN: f64 = 0.125;

const CONTACT: i64 = 10;
const TRIES: i64 = CONTACT + 4;
const REST: i64 = CONTACT - 2;
const LINGER: i64 = 20;
const YIELD: i64 = 40;
const RETRY: i64 = 4;

const NOTICE: f64 = 40.0;
const QUIET: i64 = 30;
const PACE: i64 = 4;
const ANSWER: i64 = 10;

const MAX_LIFT: f64 = 2.5;

const OWNER: &str = "spear_kill";
const BOX_ARGB: u32 = 0x2DFF_5555;

static EDGE: Edge = Edge::new(Id::SpearKill);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

static RUN_UP: AtomicBool = AtomicBool::new(false);
static LANDED: AtomicBool = AtomicBool::new(false);
static PUT_BACK: AtomicBool = AtomicBool::new(false);
static RAN: AtomicU32 = AtomicU32::new(NOT_RUN);
const NOT_RUN: u32 = u32::MAX;

struct Run {
    target: Option<i32>,
    aim: Option<[f64; 3]>,
    rate: f32,
    silent: SilentTurn,
    charging: bool,
    seen: i64,
    tries: i64,
    wait: i64,
    retry: i64,
    taken: Option<u8>,
    restore: Option<Restore>,
    outline: Outline,
    room: Option<f64>,
    ran_at: Option<i64>,
    verdict: Option<i64>,
    feedback: Feedback,
    quiet: i64,
}

impl Run {
    const IDLE: Run = Run {
        target: None,
        aim: None,
        rate: 0.0,
        silent: SilentTurn::IDLE,
        charging: false,
        seen: 0,
        tries: 0,
        wait: 0,
        retry: 0,
        taken: None,
        restore: None,
        outline: Outline::new(OWNER, false),
        room: None,
        ran_at: None,
        verdict: None,
        feedback: Feedback::NEW,
        quiet: 0,
    };

    fn status(&mut self, shared: &SharedMutex, s: &Store, now: i64, text: impl Into<String>) {
        if s.flag(setting::FEEDBACK) && now >= self.quiet {
            self.feedback.status(shared, now, text);
            self.quiet = now + PACE;
        }
    }

    fn result(&mut self, shared: &SharedMutex, s: &Store, now: i64, text: impl Into<String>) {
        if s.flag(setting::FEEDBACK) {
            self.feedback.event(shared, now, text);
            self.quiet = now + QUIET;
        }
    }

    fn aim_at(&mut self, s: &Store, target: Option<&Target>) {
        let id = target.map(|t| t.id);
        if id != self.target {
            self.target = id;
            self.tries = 0;
            self.verdict = None;
            self.rate = roll_range(s.range(setting::TURN));
        }
        self.aim = target.map(|t| centre(t.bounds.0, t.bounds.1));
        self.outline.show(
            target.filter(|_| s.flag(setting::RENDER)).map(|t| t.bounds),
            BOX_ARGB,
        );
    }

    fn release_slot(&mut self, bot: &Client, now: i64) {
        if !is_using_item() {
            Restore::release(&mut self.restore, bot, now, true);
            if self.restore.is_none() {
                self.taken = None;
            }
        }
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::SpearKill)
}

pub(crate) fn landed() {
    LANDED.store(true, Relaxed);
}

pub(crate) fn note_teleport() {
    PUT_BACK.store(true, Relaxed);
}

pub(crate) fn ran(blocks: f64) {
    RAN.store((blocks as f32).to_bits(), Relaxed);
}

pub(crate) fn take_run_up() -> Option<f64> {
    RUN_UP
        .swap(false, Relaxed)
        .then(|| f64::from(store().num(setting::RUN_UP)))
}

pub(crate) fn run_up_start(look: [f64; 3], length: f64, level: bool) -> [f64; 3] {
    let rise = if level {
        0.0
    } else {
        (-look[1] * length).min(MAX_LIFT)
    };
    [-look[0] * length, rise, -look[2] * length]
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = match run.aim {
        Some(aim) => {
            let Some(eye) = eye_next_tick(bot) else {
                run.silent.drop_out();
                return None;
            };
            Some(look_at(eye, aim))
        }
        None => None,
    };
    let rate = run.rate;
    let next = run
        .silent
        .next(bot, Look { yaw, pitch }, want, rate, Shape::Capped)?;
    Some((
        next.yaw,
        next.pitch,
        turn::walk_keys(flags, yaw, next.yaw, true),
    ))
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let hand = (held, clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            let mut run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            RUN_UP.store(false, Relaxed);
            run.outline.reset();
            Restore::end(run.restore, bot);
            return hand;
        }
        Phase::Started => {
            let mut run = RUN.lock().unwrap();
            *run = Run::IDLE;
            run.outline.reset();
            LANDED.store(false, Relaxed);
            PUT_BACK.store(false, Relaxed);
            RAN.store(NOT_RUN, Relaxed);
        }
        Phase::Running => {}
    }
    RUN_UP.store(false, Relaxed);
    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    let button = pass(bot, shared, s, &mut run, hand, now);
    if run.charging {
        hands::commit(Owner::Spear, now);
    }
    button
}

fn pass(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    hand: (bool, bool),
    now: i64,
) -> (bool, bool) {
    let Some(me) = Me::read(bot, shared) else {
        run.aim_at(s, None);
        run.charging = false;
        run.release_slot(bot, now);
        return hand;
    };
    if run.taken.is_some_and(|slot| slot != me.selected) {
        run.taken = None;
        run.restore = None;
        run.retry = now + YIELD;
    }

    let charge = me.held.and_then(|spear| {
        let ticks = (using_hand() == Some(InteractionHand::Main))
            .then(|| use_ticks(spear.kind))
            .flatten()?;
        Some((spear.kinetic, ticks))
    });
    results(bot, shared, s, run, now);
    let slot = me
        .slot
        .filter(|_| me.held.is_some() || s.flag(setting::SWAP));
    let may_start = s.flag(setting::AUTO)
        && slot.is_some()
        && now >= run.retry
        && !is_using_item()
        && !(hand.0 && me.held.is_none())
        && !hands::taken(Owner::Spear, now, hands::ANY)
        && !super::eats(bot, shared);

    let acts = charge.is_some() || may_start;
    let waits = !acts && !s.flag(setting::AUTO) && me.held.is_some();
    let range = f64::from(s.num(setting::RANGE)).min(MAX_REACH + f64::from(s.num(setting::RUN_UP)));
    let fov = f64::from(s.num(setting::FOV));
    let seen = (acts || waits)
        .then(|| pick(bot, me.eye, me.camera, range, fov, false, run.target))
        .flatten();
    if s.flag(setting::FEEDBACK) && now >= run.quiet {
        if s.flag(setting::AUTO) && slot.is_none() {
            let line = if me.slot.is_none() {
                tr!("modmsg.spear_kill.missing")
            } else {
                tr!("modmsg.spear_kill.hold")
            };
            run.feedback.once(shared, now, line);
        } else if acts || waits {
            match &seen {
                None => no_target(bot, shared, s, run, &me, range, fov, now),
                Some(t) if waits => {
                    let away = blocks(away(me.eye, t));
                    run.status(shared, s, now, trf!("modmsg.spear_kill.ready", away));
                }
                Some(_) => {}
            }
        }
    }
    let target = seen.filter(|_| acts);
    run.aim_at(s, target.as_ref());

    let Some((spear, ticks)) = charge else {
        run.charging = false;
        let (Some(slot), Some(_)) = (slot, &target) else {
            run.release_slot(bot, now);
            return hand;
        };
        if slot != me.selected {
            Restore::take(&mut run.restore, bot, me.selected, slot, now);
            run.taken = Some(slot);
        }
        if !module_use_item(bot, shared, InteractionHand::Main) {
            run.retry = now + RETRY;
            run.status(shared, s, now, tr!("modmsg.spear_kill.refused"));
            return hand;
        }
        run.charging = true;
        run.seen = now;
        run.tries = 0;
        run.wait = now;
        run.verdict = None;
        run.room = None;
        LANDED.store(false, Relaxed);
        return (true, false);
    };

    if ticks > spear.delay_ticks + spear.damage_ticks {
        run.charging = false;
        return (false, false);
    }
    if LANDED.swap(false, Relaxed) {
        run.wait = now + (REST - super::auto_web::ping_ticks(bot)).max(0);
        run.tries = 0;
        run.verdict = None;
        let speed = format!("{:.0}", run.room.unwrap_or(0.0) * 20.0);
        run.result(shared, s, now, trf!("modmsg.spear_kill.hit", speed));
    }
    match target {
        Some(target) => {
            run.seen = now;
            let charged = ticks + 1 >= spear.delay_ticks;
            let aimed = on_ray(bot, &target, s);
            progress(shared, s, run, &me, &target, charged, aimed, now);
            if charged && now >= run.wait && aimed {
                RUN_UP.store(true, Relaxed);
                hands::acted(Owner::Spear);
                run.ran_at = Some(now);
                run.tries += 1;
                if run.tries >= TRIES {
                    run.tries = 0;
                    run.wait = now + REST;
                    run.verdict = Some(now + super::auto_web::ping_ticks(bot) + 1);
                }
            }
        }
        None if now - run.seen > LINGER => run.charging = false,
        None => {}
    }
    if run.charging { (true, false) } else { hand }
}

fn results(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) {
    let ran = RAN.swap(NOT_RUN, Relaxed);
    if ran != NOT_RUN {
        run.room = Some(f64::from(f32::from_bits(ran)));
    }
    if PUT_BACK.swap(false, Relaxed)
        && run
            .ran_at
            .is_some_and(|at| now - at <= super::auto_web::ping_ticks(bot) + ANSWER)
    {
        run.verdict = None;
        run.result(shared, s, now, tr!("modmsg.spear_kill.put_back"));
    }
    if run.verdict.is_some_and(|at| now >= at) && !LANDED.load(Relaxed) {
        run.verdict = None;
        if run.room.is_some_and(|room| room > 0.0) {
            run.result(shared, s, now, tr!("modmsg.spear_kill.missed"));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn no_target(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    me: &Me,
    range: f64,
    fov: f64,
    now: i64,
) {
    let Some(t) = pick(bot, me.eye, me.camera, NOTICE, 360.0, true, None) else {
        run.feedback
            .once(shared, now, tr!("modmsg.spear_kill.nobody"));
        return;
    };
    let away = away(me.eye, &t);
    let cos = cos_toward(
        view_vector(me.camera),
        me.eye,
        centre(t.bounds.0, t.bounds.1),
    );
    if away > range {
        run.status(
            shared,
            s,
            now,
            trf!("modmsg.spear_kill.far", blocks(away), blocks(range)),
        );
    } else if cos.is_some_and(|c| c < (fov * 0.5).to_radians().cos()) {
        run.status(shared, s, now, tr!("modmsg.spear_kill.outside"));
    } else {
        run.status(shared, s, now, tr!("modmsg.spear_kill.wall"));
    }
}

#[allow(clippy::too_many_arguments)]
fn progress(
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    me: &Me,
    target: &Target,
    charged: bool,
    aimed: bool,
    now: i64,
) {
    let away = away(me.eye, target);
    if too_close(me.eye, target) {
        run.status(shared, s, now, tr!("modmsg.spear_kill.close"));
    } else if !charged {
        run.status(
            shared,
            s,
            now,
            trf!("modmsg.spear_kill.charging", blocks(away)),
        );
    } else if run.room == Some(0.0) {
        run.status(shared, s, now, tr!("modmsg.spear_kill.no_room"));
    } else if let Some(room) = run.room.filter(|room| MAX_REACH + room < away) {
        run.status(
            shared,
            s,
            now,
            trf!("modmsg.spear_kill.short", blocks(MAX_REACH + room)),
        );
    } else if !aimed {
        run.status(shared, s, now, tr!("modmsg.spear_kill.turning"));
    } else {
        run.status(
            shared,
            s,
            now,
            trf!("modmsg.spear_kill.striking", blocks(away)),
        );
    }
}

fn away(eye: [f64; 3], target: &Target) -> f64 {
    box_distance(eye, target.bounds.0, target.bounds.1)
}

fn blocks(distance: f64) -> String {
    format!("{distance:.1}")
}

fn too_close(eye: [f64; 3], target: &Target) -> bool {
    let (min, max) = inflate(target.bounds, MARGIN);
    let dir = view_vector(look_at(eye, centre(min, max)));
    let from = std::array::from_fn(|i| eye[i] + dir[i] * MIN_REACH);
    !ray_hits(from, dir, NOTICE, min, max)
}

fn on_ray(bot: &Client, target: &Target, s: &Store) -> bool {
    let Some((eye, look)) = sent_view(bot) else {
        return false;
    };
    let dir = view_vector(look);
    let from = std::array::from_fn(|i| eye[i] + dir[i] * MIN_REACH);
    let length = MAX_REACH - MIN_REACH + f64::from(s.num(setting::RUN_UP));
    let (min, max) = inflate(target.bounds, MARGIN);
    ray_hits(from, dir, length, min, max)
}

#[derive(Clone, Copy)]
struct Spear {
    kind: ItemKind,
    kinetic: Kinetic,
}

struct Me {
    eye: [f64; 3],
    camera: Look,
    selected: u8,
    held: Option<Spear>,
    slot: Option<u8>,
}

impl Me {
    fn read(bot: &Client, shared: &SharedMutex) -> Option<Me> {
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
        let inv = bot.component::<Inventory>().ok()?;
        let menu = &inv.inventory_menu;
        let first = *menu.hotbar_slots_range().start();
        let spear = |slot: u8| match menu.slot(first + usize::from(slot))? {
            ItemStack::Present(data) => Some(Spear {
                kind: data.kind,
                kinetic: kinetic(data)?,
            }),
            ItemStack::Empty => None,
        };
        let selected = inv.selected_hotbar_slot;
        Some(Me {
            eye: [eye.x, eye.y, eye.z],
            camera,
            selected,
            held: spear(selected),
            slot: super::hotbar::held_or_first(selected, |i| spear(i).is_some()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn speed(look: [f64; 3], start: [f64; 3]) -> f64 {
        (0..3).map(|i| -start[i] * look[i]).sum()
    }

    #[test]
    fn a_level_look_gets_the_whole_run_up() {
        let look = view_vector(Look {
            yaw: 37.0,
            pitch: 0.0,
        });
        assert!((speed(look, run_up_start(look, 9.5, false)) - 9.5).abs() < 1e-9);
        assert!((speed(look, run_up_start(look, 9.5, true)) - 9.5).abs() < 1e-9);
    }

    #[test]
    fn a_look_down_starts_no_higher_than_a_safe_fall() {
        let look = view_vector(Look {
            yaw: 0.0,
            pitch: 90.0,
        });
        let start = run_up_start(look, 9.5, false);
        assert_eq!(start[1], MAX_LIFT);
        assert!((speed(look, start) - MAX_LIFT).abs() < 1e-9);
    }

    #[test]
    fn a_look_up_starts_below_unless_level() {
        let look = view_vector(Look {
            yaw: 0.0,
            pitch: -30.0,
        });
        assert!(run_up_start(look, 8.0, false)[1] < -3.9);
        assert_eq!(run_up_start(look, 8.0, true)[1], 0.0);
    }

    #[test]
    fn a_target_inside_the_ray_start_is_too_close() {
        let at = |z: f64| Target {
            id: 1,
            gait: Default::default(),
            bounds: ([-0.3, 0.0, z - 0.3], [0.3, 1.8, z + 0.3]),
        };
        assert!(too_close([0.0, 1.62, 0.0], &at(1.0)));
        assert!(!too_close([0.0, 1.62, 0.0], &at(3.0)));
    }

    #[test]
    fn the_run_ups_outlast_the_contact_cooldown() {
        assert!(TRIES > CONTACT);
        assert!(REST < CONTACT);
    }
}
