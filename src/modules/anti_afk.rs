use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

use azalea::Client;
use azalea::movement::LastSentLookDirection;
use azalea::player::GameProfileComponent;
use azalea_registry::builtin::EntityKind;

use super::auto_mine::shared::{leave, low_health};
use super::registry::{self, Id, anti_afk as setting};
use super::sent::Look;
use super::turn::{Shape, SilentTurn, walk_keys};
use super::{Edge, Phase, Store, chat_math, roll, roll_range, store};
use crate::lang::{tr, trf};
use crate::platform::time::epoch_ms;
use crate::session::{
    ContainerKind, MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK,
    SharedMutex,
};
use crate::util::mth::wrap_degrees;

const QUIET_MS: u64 = 3_000;
const AWAY_MS: u64 = 30_000;
const LOOK_AROUND: i64 = 10;
const NAMES: usize = 8;
const NAMES_KEPT: usize = 256;

const ARRIVED: f32 = 2.0;

static EDGE: Edge = Edge::new(Id::AntiAfk);

static LAST_INPUT: AtomicU64 = AtomicU64::new(0);

static HELD: AtomicU8 = AtomicU8::new(0);

static MAY_SPIN: AtomicBool = AtomicBool::new(false);
static TURNED: AtomicBool = AtomicBool::new(false);

static STATE: Mutex<State> = Mutex::new(State {
    next: 0,
    hold: 0,
    health: None,
    trip: None,
});
static SPIN: Mutex<Spin> = Mutex::new(Spin::IDLE);

struct State {
    next: i64,
    hold: i64,
    health: Option<f32>,
    trip: Option<Trip>,
}

struct Trip {
    since: u64,
    until: u64,
    damage: f32,
    died: bool,
    whispers: u32,
    whispered: Vec<String>,
    near: Vec<String>,
}

#[derive(Clone, Copy)]
enum Action {
    Jump,
    Swing,
    Sneak,
}

pub fn note_input() {
    LAST_INPUT.store(epoch_ms(), Relaxed);
}

pub fn whispered(name: &str) {
    if let Some(trip) = &mut STATE.lock().unwrap().trip {
        trip.whispers += 1;
        remember(&mut trip.whispered, name);
    }
}

fn remember(names: &mut Vec<String>, name: &str) {
    if names.len() < NAMES_KEPT && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
        names.push(name.to_owned());
    }
}

struct Now {
    health: Option<f32>,
    dead: bool,
    hand: bool,
    flying: bool,
    gliding: bool,
    sleeping: bool,
    container: bool,
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    let now = {
        let st = shared.lock().unwrap();
        if st.session_ended {
            return;
        }
        let ses = &st.session;
        Now {
            health: ses.health_known.then_some(ses.health),
            dead: ses.dead,
            hand: st.hand_move_keys != 0 || ses.attack_held || ses.use_held,
            flying: ses.flying,
            gliding: ses.fall_flying,
            sleeping: ses.sleeping,
            container: ses.container_kind != ContainerKind::None,
        }
    };

    let mut st = STATE.lock().unwrap();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            HELD.store(0, Relaxed);
            MAY_SPIN.store(false, Relaxed);
            let trip = st.trip.take();
            drop(st);
            tell(shared, s, trip);
            return;
        }
        Phase::Started => {
            HELD.store(0, Relaxed);
            st.next = wait(s);
            st.hold = 0;
            st.health = None;
        }
        Phase::Running => {}
    }

    if now.hand {
        note_input();
        st.next = wait(s);
    }
    let last = LAST_INPUT.load(Relaxed);
    let clock = epoch_ms();
    let quiet = clock.saturating_sub(last);

    if quiet >= AWAY_MS {
        if away(bot, shared, s, &mut st, &now, last, clock) {
            HELD.store(0, Relaxed);
            MAY_SPIN.store(false, Relaxed);
            s.set_enabled(Id::AntiAfk, false);
            return;
        }
    } else if let Some(trip) = st.trip.take() {
        tell(shared, s, Some(trip));
    }
    st.health = now.health;

    let free = quiet >= QUIET_MS && !now.dead && !now.sleeping && !now.container && !busy(bot, s);
    let still = free && !now.gliding && !s.enabled(Id::AutoClicker);
    MAY_SPIN.store(still && s.flag(setting::SPIN), Relaxed);

    if st.hold > 0 {
        st.hold -= 1;
        if st.hold == 0 || !free {
            st.hold = 0;
            HELD.store(0, Relaxed);
        }
        return;
    }
    st.next -= 1;
    if st.next > 0 || !free {
        return;
    }
    let Some(action) = choose(s, &now) else {
        return;
    };
    st.next = wait(s);
    match action {
        Action::Swing => {
            drop(st);
            crate::play::interaction::swing_attack(bot, shared);
            crate::play::interaction::send_punch(bot);
        }
        Action::Jump => {
            st.hold = roll(2.0, 4.0) as i64;
            HELD.store(MOVE_JUMP, Relaxed);
        }
        Action::Sneak => {
            st.hold = roll(4.0, 14.0) as i64;
            HELD.store(MOVE_SNEAK, Relaxed);
        }
    }
}

fn wait(s: &Store) -> i64 {
    ((roll_range(s.range(setting::EVERY)) * 1000.0 / super::MS_PER_TICK).round() as i64).max(1)
}

fn busy(bot: &Client, s: &Store) -> bool {
    super::pathfinder::driving()
        || super::ATTACK_HOLDERS.iter().any(|&id| s.enabled(id))
        || super::auto_breed::drives_camera()
        || super::hands::holder(crate::client::tracking::client_ticks()).is_some()
        || crate::play::interaction::is_using_item()
        || bot.is_mining()
}

fn choose(s: &Store, now: &Now) -> Option<Action> {
    let aloft = now.flying || now.gliding;
    let riding = crate::client::tracking::local_vehicle_id().is_some();
    let on = [
        (s.flag(setting::JUMP) && !aloft, Action::Jump),
        (s.flag(setting::SWING), Action::Swing),
        (s.flag(setting::SNEAK) && !aloft && !riding, Action::Sneak),
    ];
    let count = on.iter().filter(|(ok, _)| *ok).count();
    let pick = (roll(0.0, count as f32) as usize).min(count.checked_sub(1)?);
    on.iter()
        .filter(|(ok, _)| *ok)
        .nth(pick)
        .map(|&(_, action)| action)
}

fn away(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    st: &mut State,
    now: &Now,
    last: u64,
    clock: u64,
) -> bool {
    let trip = st.trip.get_or_insert_with(|| Trip {
        since: last,
        until: clock,
        damage: 0.0,
        died: false,
        whispers: 0,
        whispered: Vec::new(),
        near: Vec::new(),
    });
    trip.until = clock;
    let hurt = match (st.health, now.health) {
        (Some(before), Some(after)) => (before - after).max(0.0),
        _ => 0.0,
    };
    trip.damage += hurt;
    trip.died |= now.dead;

    let leaves = s.flag(setting::LEAVE) && !now.dead;
    let label = registry::module(Id::AntiAfk).label();
    if leaves {
        if low_health(shared, s.num(setting::LEAVE_HEALTH), label) {
            return true;
        }
        if hurt > 0.0 && s.flag(setting::LEAVE_DAMAGE) {
            let text = trf!("modmsg.anti_afk.left_damage", label, format!("{hurt:.1}"));
            leave(&mut shared.lock().unwrap(), &text);
            return true;
        }
    }

    let watch = leaves && s.flag(setting::LEAVE_PLAYERS);
    if !(watch || s.flag(setting::SUMMARY))
        || crate::client::tracking::client_ticks() % LOOK_AROUND != 0
    {
        return false;
    }
    let range = s.num(setting::LEAVE_RANGE);
    let mut intruder = None;
    for (name, distance) in players(bot, shared) {
        if watch
            && distance <= f64::from(range)
            && intruder.is_none()
            && !super::friends::is_friend(&name)
        {
            intruder = Some(name.clone());
        }
        remember(&mut trip.near, &name);
    }
    let Some(name) = intruder else {
        return false;
    };
    let text = trf!(
        "modmsg.anti_afk.left_player",
        label,
        name,
        format!("{range:.0}")
    );
    leave(&mut shared.lock().unwrap(), &text);
    true
}

fn players(bot: &Client, shared: &SharedMutex) -> Vec<(String, f64)> {
    let Ok(at) = bot.position() else {
        return Vec::new();
    };
    let mut seen: Vec<(String, f64)> = Vec::new();
    super::nearby::each(bot, |e| {
        if e.kind != EntityKind::Player {
            return;
        }
        if let Some(profile) = e.world.get::<GameProfileComponent>(e.entity) {
            let b = &e.physics.bounding_box;
            let (dx, dy, dz) = (
                (b.min.x + b.max.x) / 2.0 - at.x,
                b.min.y - at.y,
                (b.min.z + b.max.z) / 2.0 - at.z,
            );
            seen.push((profile.0.name.clone(), (dx * dx + dy * dy + dz * dz).sqrt()));
        }
    });
    if !seen.is_empty() {
        let shared = shared.lock().unwrap();
        seen.retain(|(name, _)| {
            shared
                .session
                .player_names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(name))
        });
    }
    seen
}

fn tell(shared: &SharedMutex, s: &Store, trip: Option<Trip>) {
    let Some(trip) = trip.filter(|_| s.flag(setting::SUMMARY)) else {
        return;
    };
    let secs = trip.until.saturating_sub(trip.since) / 1000;
    let time = if secs < 60 {
        trf!("modmsg.anti_afk.seconds", secs)
    } else if secs < 3600 {
        trf!("modmsg.anti_afk.minutes", secs / 60)
    } else {
        trf!("modmsg.anti_afk.hours", secs / 3600, secs / 60 % 60)
    };
    let whispers = if trip.whispers == 0 {
        "0".to_owned()
    } else {
        format!("{} ({})", trip.whispers, listed(&trip.whispered))
    };
    let near = listed(&trip.near);
    let label = registry::module(Id::AntiAfk).label();
    let damage = format!("{:.1}", trip.damage);
    let mut text = trf!(
        "modmsg.anti_afk.summary",
        label,
        time,
        damage,
        whispers,
        near
    );
    if trip.died {
        text.push_str(". ");
        text.push_str(tr!("modmsg.anti_afk.died"));
    }
    chat_math::tell(shared, &text);
}

fn listed(names: &[String]) -> String {
    if names.is_empty() {
        return tr!("modmsg.anti_afk.nobody").to_owned();
    }
    let shown = names[..names.len().min(NAMES)].join(", ");
    match names.len().saturating_sub(NAMES) {
        0 => shown,
        more => trf!("modmsg.anti_afk.more", shown, more),
    }
}

pub fn keys() -> u8 {
    HELD.load(Relaxed)
}

pub fn steers() -> bool {
    MAY_SPIN.load(Relaxed) || TURNED.load(Relaxed)
}

struct Spin {
    turn: SilentTurn,
    goal: Option<Look>,
    rate: f32,
    rest: i64,
    right: bool,
}

impl Spin {
    const IDLE: Spin = Spin {
        turn: SilentTurn::IDLE,
        goal: None,
        rate: 90.0,
        rest: 0,
        right: true,
    };

    fn leg(&mut self, from: Look) {
        if roll(0.0, 1.0) < 0.25 {
            self.right = !self.right;
        }
        let sweep = roll(35.0, 165.0) * if self.right { 1.0 } else { -1.0 };
        self.goal = Some(Look {
            yaw: from.yaw + sweep,
            pitch: roll(0.0, 50.0) - 20.0,
        });
        self.rate = roll_range(store().range(setting::SPIN_SPEED));
        self.rest = roll(4.0, 60.0) as i64;
    }
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> (f32, f32, u8) {
    let camera = Look { yaw, pitch };
    let mut spin = SPIN.lock().unwrap();
    let walking = flags & (MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT) != 0;
    if MAY_SPIN.load(Relaxed) && !walking {
        let from = bot
            .component::<LastSentLookDirection>()
            .map_or(camera, |l| Look {
                yaw: l.y_rot,
                pitch: l.x_rot,
            });
        let goal = spin.goal;
        match goal {
            None => spin.leg(from),
            Some(goal)
                if wrap_degrees(goal.yaw - from.yaw).abs() < ARRIVED
                    && (goal.pitch - from.pitch).abs() < ARRIVED =>
            {
                spin.rest -= 1;
                if spin.rest <= 0 {
                    spin.leg(from);
                }
            }
            Some(_) => {}
        }
    } else {
        spin.goal = None;
    }
    let (goal, rate) = (spin.goal, spin.rate);
    let next = spin.turn.next(bot, camera, goal, rate, Shape::Eased);
    TURNED.store(next.is_some(), Relaxed);
    match next {
        Some(l) => (l.yaw, l.pitch, walk_keys(flags, yaw, l.yaw, true)),
        None => (yaw, pitch, flags),
    }
}
