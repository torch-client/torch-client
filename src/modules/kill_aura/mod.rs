mod hop;
mod targets;
pub(crate) mod weapons;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::EntityUuid;

use self::targets::find;
use self::weapons::{Weapon, weapon_of};
use super::hands::{self, Owner};
use super::hotbar::held_or_first;
use super::outline::Outline;
use super::registry::{Id, kill_aura as setting, options};
use super::sent::{Look, eye_next_tick, look_at, ray_hits, sent_ray};
use super::steps::Walker;
use super::turn::{Shape, SilentTurn};
use super::{Edge, Phase, Store, roll_range, store, turn};
use crate::session::{CameraAim, SharedMutex, SlotStack};
use crate::util::mth::wrap_degrees;

pub use self::weapons::{HITBOX_WEAPONS, SWAP_WEAPONS, WEAPONS};

options! {
    pub enum AttackItems {
        Weapons = "Weapons",
        All = "All",
    }
}

options! {
    pub enum RotateMode {
        Camera = "Camera",
        Silent = "Silent",
        Snap = "Snap",
        OnLook = "On look",
    }
}

options! {
    pub enum ShieldMode {
        Ignore = "Ignore",
        Break = "Break",
        None = "None",
    }
}

options! {
    pub enum Priority {
        ClosestAngle = "Closest angle",
        LowestDistance = "Lowest distance",
        HighestDistance = "Highest distance",
        LowestHealth = "Lowest health",
        HighestHealth = "Highest health",
    }
}

options! {
    pub enum AgeFilter {
        Adult = "Adult",
        Baby = "Baby",
        Both = "Both",
    }
}

const OWNER: &str = "kill_aura";
const BOX_ARGB: u32 = 0x2DFF_5555;

static EDGE: Edge = Edge::new(Id::KillAura);

const PUT_BACK_WAIT: u32 = 10;
static PUT_BACK: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    attacking: bool,
    previous: Option<u8>,
    taken: Option<u8>,
    last_slot: Option<u8>,
    clock: Clock,
    target: Option<i32>,
    turn: f32,
    aim: Option<[f64; 3]>,
    silent: SilentTurn,
    snap: Option<[f64; 3]>,
    snapped: bool,
    hop: Option<AzEntity>,
    hop_wait: u32,
    stuck: u32,
    outline: Outline,
}

impl Run {
    const IDLE: Run = Run {
        attacking: false,
        previous: None,
        taken: None,
        last_slot: None,
        clock: Clock { switch: 0, hit: 0 },
        target: None,
        turn: 0.0,
        aim: None,
        silent: SilentTurn::IDLE,
        snap: None,
        snapped: false,
        hop: None,
        hop_wait: 0,
        stuck: 0,
        outline: Outline::new(OWNER, false),
    };
}

pub fn enabled() -> bool {
    store().enabled(Id::KillAura)
}

pub fn drives_camera() -> bool {
    enabled() && store().choice(setting::ROTATE) == RotateMode::Camera
}

pub(super) fn keeps_weapon() -> bool {
    enabled() && store().flag(setting::AUTO_SWITCH) && RUN.lock().unwrap().attacking
}

pub(crate) fn note_teleport() {
    if enabled() {
        PUT_BACK.store(true, Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Clock {
    switch: u32,
    hit: u32,
}

#[derive(Clone, Copy, Debug)]
struct Pace {
    custom: bool,
    delay: f32,
    full: f32,
}

impl Pace {
    fn read(s: &Store, full: f32) -> Pace {
        let custom = s.flag(setting::CUSTOM_DELAY);
        let mut delay = if custom {
            s.num(setting::HIT_DELAY)
        } else {
            0.5
        };
        if s.flag(setting::TPS_SYNC) {
            let rate = crate::client::tps::tick_rate();
            if rate > 0.0 {
                delay /= rate / 20.0;
            }
        }
        Pace {
            custom,
            delay,
            full,
        }
    }
}

impl Clock {
    fn check(&mut self, p: Pace, strength: f32) -> bool {
        if self.switch > 0 {
            self.switch -= 1;
            return false;
        }
        if p.custom {
            if (self.hit as f32) < p.delay {
                self.hit += 1;
                false
            } else {
                true
            }
        } else {
            p.full <= 0.0 || strength + p.delay / p.full >= 1.0
        }
    }

    fn snap_due(self, p: Pace, strength: f32, attacked: bool, snapped: bool) -> bool {
        let at = |k: f32, last: Option<f32>| match last {
            Some(a) => (k - a) / p.full,
            None => strength + k / p.full,
        };
        let mut c = self;
        let mut last = attacked.then_some(0.0);
        if c.check(p, at(1.0, last)) && snapped {
            c.hit = 0;
            last = Some(1.0);
        }
        c.check(p, at(2.0, last))
    }
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let s = store();
    let mut run = RUN.lock().unwrap();
    let fix = s.flag(setting::MOVE_FIX);
    teleport(bot, s, &mut run);
    match s.choice(setting::ROTATE) {
        RotateMode::Silent => {
            let want = match run.aim {
                Some(aim) => match eye_next_tick(bot) {
                    Some(eye) => Some(look_at(eye, aim)),
                    None => {
                        run.silent.drop_out();
                        return None;
                    }
                },
                None => None,
            };
            let rate = run.turn;
            let next = run
                .silent
                .next(bot, Look { yaw, pitch }, want, rate, Shape::Eased)?;
            Some((
                next.yaw,
                next.pitch,
                turn::walk_keys(flags, yaw, next.yaw, fix),
            ))
        }
        RotateMode::Snap => {
            run.silent.drop_out();
            let aim = run.snap?;
            let want = look_at(eye_next_tick(bot)?, aim);
            let sent_yaw = yaw + turn::quantise(wrap_degrees(want.yaw - yaw));
            let sent_pitch = (pitch + turn::quantise(want.pitch - pitch)).clamp(-90.0, 90.0);
            run.snapped = true;
            Some((
                sent_yaw,
                sent_pitch,
                turn::walk_keys(flags, yaw, sent_yaw, fix),
            ))
        }
        RotateMode::Camera | RotateMode::OnLook => {
            run.silent.drop_out();
            None
        }
    }
}

fn teleport(bot: &Client, s: &Store, run: &mut Run) {
    if PUT_BACK.swap(false, Relaxed) {
        run.hop_wait = PUT_BACK_WAIT;
    }
    if run.hop_wait > 0 {
        run.hop_wait -= 1;
        return;
    }
    if let Some(target) = run.hop.take()
        && hop::hop(bot, target, s.num(setting::RANGE) as f64)
    {
        run.hop_wait = (s.num(setting::TELEPORT_DELAY) as u32).saturating_sub(1);
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    pass(bot, shared);
    let target = if enabled() {
        RUN.lock().unwrap().target
    } else {
        None
    };
    super::criticals::publish_kill_aura_target(target);
}

fn pass(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let mut run = RUN.lock().unwrap();
            stop(bot, shared, s, &mut run);
            *run = Run::IDLE;
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let mut run = RUN.lock().unwrap();
    let snapped = std::mem::take(&mut run.snapped);
    let Some(me) = me(bot, shared) else {
        stop(bot, shared, s, &mut run);
        return;
    };

    if run.last_slot.is_some_and(|l| l != me.selected) {
        run.clock.switch = s.num(setting::SWITCH_DELAY) as u32;
    }
    run.last_slot = Some(me.selected);

    let now = crate::client::tracking::client_ticks();
    if hands::taken(Owner::Aura, now, hands::ANY) || paused(bot, s, &me) {
        stop(bot, shared, s, &mut run);
        return;
    }

    let mode = s.choice(setting::ROTATE);
    let multi = mode == RotateMode::Snap && s.flag(setting::MULTI);
    let max = if multi {
        s.num(setting::MAX_TARGETS) as usize
    } else {
        1
    };
    let only = match (mode, me.crosshair) {
        (RotateMode::OnLook, Some(id)) => Some(id),
        (RotateMode::OnLook, None) => {
            stop(bot, shared, s, &mut run);
            return;
        }
        _ => None,
    };
    let targets = find(bot, s, &me, only, max);
    let Some(primary) = targets.first() else {
        stop(bot, shared, s, &mut run);
        return;
    };

    let shield_break =
        s.choice(setting::SHIELD) == ShieldMode::Break && targets.iter().any(|t| t.blocking);
    let all = s.choice(setting::HOLDING) == AttackItems::All;
    let accept = |item: &str| {
        all || weapon_of(item)
            .is_some_and(|w| WEAPONS.key_enabled(w as u32) || (shield_break && w == Weapon::Axe))
    };
    let item = |i: u8| me.hotbar.get(i as usize).map_or("", |st| st.item);
    let mut held = me.selected;
    if s.flag(setting::AUTO_SWITCH) {
        let axe = |i: u8| weapon_of(item(i)) == Some(Weapon::Axe);
        let want = held_or_first(me.selected, |i| shield_break && axe(i))
            .or_else(|| held_or_first(me.selected, |i| accept(item(i))));
        if let Some(slot) = want
            && slot != me.selected
        {
            if run.previous.is_none() {
                run.previous = Some(me.selected);
            }
            run.taken = Some(slot);
            bot.set_selected_hotbar_slot(slot);
            run.clock.switch = s.num(setting::SWITCH_DELAY) as u32;
            run.last_slot = Some(slot);
            held = slot;
        }
    }
    if !accept(item(held)) {
        stop(bot, shared, s, &mut run);
        return;
    }
    run.attacking = true;

    if run.target != Some(primary.id) {
        run.turn = roll_range(s.range(setting::TURN));
        run.target = Some(primary.id);
    }
    let body = primary.body();
    run.aim = (mode == RotateMode::Silent).then_some(body);
    if mode == RotateMode::Camera {
        shared.lock().unwrap().session.kill_aura = Some(CameraAim {
            aim: body,
            turn: run.turn,
        });
    }

    let queued = bot.component::<AttackQueued>().is_ok();
    if queued {
        run.stuck += 1;
        if run.stuck as i64 >= super::auto_mace::STUCK_TICKS {
            bot.ecs
                .write()
                .entity_mut(bot.entity)
                .remove::<AttackQueued>();
            run.stuck = 0;
        }
    } else {
        run.stuck = 0;
    }

    let pace = Pace::read(s, me.full);
    let ready = run.clock.check(pace, me.strength);
    let range = s.num(setting::RANGE) as f64;
    let aimed = mode == RotateMode::OnLook
        || sent_ray(bot)
            .is_some_and(|(origin, dir)| ray_hits(origin, dir, range, primary.min, primary.max));
    let attacked = ready && aimed && !queued;
    if attacked {
        super::auto_mace::queue_attack(bot, shared, primary.entity);
        run.clock.hit = 0;
        if multi {
            for t in &targets[1..] {
                hit_after(bot, shared, t.id);
            }
        }
    }

    let hops = mode == RotateMode::Snap
        && s.flag(setting::TELEPORT)
        && !snapped
        && Walker::read(bot, shared).is_some();
    run.hop = hops.then_some(primary.entity);

    run.snap = (mode == RotateMode::Snap
        && run.clock.snap_due(pace, me.strength, attacked, snapped))
    .then_some(body);

    run.outline.show(
        s.flag(setting::RENDER)
            .then_some((primary.min, primary.max)),
        BOX_ARGB,
    );
}

fn stop(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run) {
    run.aim = None;
    run.snap = None;
    run.hop = None;
    run.target = None;
    run.outline.clear();
    if !run.attacking {
        return;
    }
    run.attacking = false;
    shared.lock().unwrap().session.kill_aura = None;
    if s.flag(setting::SWAP_BACK)
        && let Some(home) = run.previous.take()
    {
        let taken = run.taken.take();
        if let Ok(current) = bot.selected_hotbar_slot()
            && Some(current) == taken
            && current != home
        {
            bot.set_selected_hotbar_slot(home);
            run.last_slot = Some(home);
            run.clock.switch = s.num(setting::SWITCH_DELAY) as u32;
        }
    }
}

fn hit_after(bot: &Client, shared: &SharedMutex, id: i32) {
    use azalea_core::entity_id::MinecraftEntityId;
    use azalea_protocol::packets::game::ServerboundAttack;
    use azalea_protocol::packets::game::s_punch::ServerboundPunch;

    crate::client::outbox::send_after_attack(
        bot,
        ServerboundAttack {
            entity_id: MinecraftEntityId(id),
        },
    );
    crate::client::outbox::send_after_attack(bot, ServerboundPunch);
    crate::play::interaction::swing_attack(bot, shared);
    crate::play::interaction::note_entity_attack(bot);
}

struct Me {
    eye: [f64; 3],
    camera: Look,
    selected: u8,
    hotbar: Arc<[SlotStack]>,
    strength: f32,
    full: f32,
    attack_held: bool,
    crosshair: Option<i32>,
    hands_off: bool,
    uuid: Option<u128>,
}

fn me(bot: &Client, shared: &SharedMutex) -> Option<Me> {
    let selected = bot.selected_hotbar_slot().ok()?;
    let eye = bot.eye_position().ok()?;
    let uuid = bot.component::<EntityUuid>().ok().map(|u| u.as_u128());
    let st = shared.lock().unwrap();
    Some(Me {
        eye: [eye.x, eye.y, eye.z],
        camera: Look::from_camera(st.camera_yaw, st.camera_pitch),
        selected,
        hotbar: st.session.hotbar.clone(),
        strength: st.session.attack_strength,
        full: st.session.attack_delay,
        attack_held: st.session.attack_held && !st.screen_open,
        crosshair: st.session.crosshair_entity,
        hands_off: super::hands_off(&st),
        uuid,
    })
}

fn paused(bot: &Client, s: &Store, me: &Me) -> bool {
    me.hands_off
        || (s.flag(setting::PAUSE_USE)
            && (crate::play::interaction::is_using_item()
                || bot.component::<azalea::mining::Mining>().is_ok()))
        || (s.flag(setting::ONLY_CLICK) && !me.attack_held)
        || (s.flag(setting::PAUSE_LAG) && crate::client::tps::since_last_tick() >= 1.0)
        || (s.flag(setting::PAUSE_CA) && super::crystal_aura::busy())
}

#[cfg(test)]
mod tests {
    use super::*;

    const VANILLA: Pace = Pace {
        custom: false,
        delay: 0.5,
        full: 12.5,
    };

    #[test]
    fn the_custom_delay_counts_passes() {
        let p = Pace {
            custom: true,
            delay: 2.0,
            full: 12.5,
        };
        let mut c = Clock { switch: 1, hit: 0 };
        assert!(!c.check(p, 0.0), "switch delay");
        assert_eq!(c.hit, 0, "the switch delay counts no hit pass");
        assert!(!c.check(p, 0.0));
        assert!(!c.check(p, 0.0));
        assert!(c.check(p, 0.0));
        assert!(c.check(p, 0.0), "it keeps passing until a hit");
    }

    #[test]
    fn the_vanilla_delay_waits_for_the_charge() {
        let mut c = Clock { switch: 0, hit: 0 };
        assert!(!c.check(VANILLA, 0.9));
        assert!(c.check(VANILLA, 0.96));
    }

    #[test]
    fn the_snap_leads_the_hit_by_one_pass() {
        let c = Clock { switch: 0, hit: 0 };
        let step = 1.0 / VANILLA.full;
        let full_in = |passes: f32| 1.0 - 0.5 / VANILLA.full - passes * step + 0.01;
        assert!(c.snap_due(VANILLA, full_in(2.0), false, false));
        assert!(!c.snap_due(VANILLA, full_in(3.0), false, false));
        assert!(!c.snap_due(VANILLA, 1.0, false, true));
        assert!(c.snap_due(VANILLA, 1.0, false, false));
    }
}
