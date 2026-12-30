use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::{AbstractLivingUsingItem, AbstractLivingUsingOffhand, FallFlying};
use azalea::entity::{EntityUuid, Physics};
use azalea::local_player::WorldHolder;
use azalea::player::GameProfileComponent;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_registry::builtin::{Attribute, EntityKind};

use crate::client::tracking::{self, EntityAttributes};
use crate::modules::auto_web::corners;
use crate::modules::kill_aura::weapons::{Weapon, weapon_of};
use crate::modules::outline::Box3;
use crate::modules::registry::spacing;
use crate::modules::sent::{box_distance, distance};
use crate::modules::store;
use crate::session::SlotStack;
use crate::util::lead::Track;

const RANGE: f64 = 64.0;
const TELEPORT: f64 = 8.5;
const PER_TICK: f64 = 4.0;
const LATE: usize = 4;
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const TERMINAL: f64 = -3.92;
const FLAT: f64 = -0.5;
const SLOW_AFTER: f64 = 4.0;
pub(in crate::modules) const HANGS: usize = 10;
const READY: f32 = 0.9;
const REACH: f64 = 3.0;
const USUAL: f64 = 2.9;
const LEARN: f64 = 0.4;
const LEAST: f64 = 2.5;
pub(in crate::modules) const SHIELD_UP: i64 = 5;
const LINK: i64 = 25;
const QUIET: i64 = 200;
const APART: i64 = 60;
const NEAR: f64 = 8.0;
const ITEMS: usize = 8;
const GONE: usize = 128;
const EVENTS: usize = 256;

const NOTABLE: [&str; 14] = [
    "mace",
    "shield",
    "totem_of_undying",
    "end_crystal",
    "respawn_anchor",
    "tnt_minecart",
    "enchanted_golden_apple",
    "golden_apple",
    "ender_pearl",
    "wind_charge",
    "trident",
    "bow",
    "crossbow",
    "cobweb",
];

#[derive(Clone, Copy)]
pub(in crate::modules) struct Charge {
    reset: i64,
    delay: f32,
}

impl Charge {
    pub fn at(self, at: i64) -> f32 {
        (((at - self.reset) as f32 + 0.5) / self.delay).clamp(0.0, 1.0)
    }

    pub fn ready(self, at: i64) -> bool {
        self.at(at) > READY
    }

    pub fn ready_in(self, from: i64) -> usize {
        let needs = (READY * self.delay - 0.5).floor() as i64 + 1;
        usize::try_from(self.reset + needs - from).unwrap_or(0)
    }
}

fn delay_of(attack_speed: f64) -> f32 {
    (20.0 / attack_speed.max(0.05)) as f32
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Motion {
    track: Track,
    feet: [f64; 3],
    pub speed: [f64; 3],
    pub stale: usize,
    pub fallen: f64,
    pub on_ground: bool,
    pub gliding: bool,
}

impl Motion {
    fn new(id: i32, feet: [f64; 3], on_ground: bool, gliding: bool) -> Motion {
        Motion {
            track: Track::new(id, feet),
            feet,
            speed: [0.0; 3],
            stale: 0,
            fallen: 0.0,
            on_ground,
            gliding,
        }
    }

    fn then(self, feet: [f64; 3], on_ground: bool, gliding: bool) -> Motion {
        let falls = !self.on_ground && self.speed[1] < FLAT;
        let late = if falls {
            (self.stale + 1).clamp(2, LATE) - 2
        } else {
            0
        };
        let teleport = TELEPORT + PER_TICK * late as f64;
        if distance(self.feet, feet) > teleport {
            return Motion::new(self.track.id, feet, on_ground, gliding);
        }
        let stale = if feet == self.feet { self.stale + 1 } else { 0 };
        let track = self.track.then_within(feet, teleport);
        let speed = if stale > 0 && stale < HANGS {
            self.speed
        } else {
            let mut v = track.speed();
            if !on_ground && !gliding {
                v[1] = latest(v[1]);
            }
            v
        };
        let down = self.feet[1] - feet[1];
        let mut fallen = if on_ground || down < 0.0 {
            0.0
        } else {
            self.fallen + down
        };
        let told = stale == 0 || stale >= HANGS;
        if told && gliding && speed[1] > FLAT {
            fallen = fallen.min(1.0);
        } else if told && fallen >= SLOW_AFTER && speed[1] > FLAT {
            fallen = 0.0;
        }
        Motion {
            track,
            feet,
            speed,
            stale,
            fallen,
            on_ground,
            gliding,
        }
    }
}

fn latest(mean: f64) -> f64 {
    ((2.0 * mean - GRAVITY) / (1.0 + 1.0 / DRAG)).max(TERMINAL)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::modules) enum Use {
    Shield,
    Eat,
    Drink,
    Other,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(in crate::modules) struct Mace {
    pub density: u32,
    pub breach: u32,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(in crate::modules) struct Fight {
    pub landed: u32,
    pub taken: u32,
    pub combo: i32,
    last: i64,
    near: i64,
}

impl Fight {
    pub fn over(&self, now: i64) -> bool {
        self.landed + self.taken == 0
            || now - self.last > QUIET
            || (now - self.near > APART && now - self.last > APART)
    }

    fn hit(&mut self, mine: bool, now: i64) {
        if self.over(now) {
            *self = Fight::default();
        }
        let same_side = (self.combo > 0) == mine;
        self.combo = match (mine, self.combo != 0 && now - self.last <= LINK) {
            (_, true) if !same_side && now == self.last => 0,
            (_, true) if same_side => self.combo + self.combo.signum(),
            (true, _) => 1,
            (false, _) => -1,
        };
        if mine {
            self.landed += 1;
        } else {
            self.taken += 1;
        }
        self.last = now;
        self.near = now;
    }
}

#[derive(Clone)]
pub(in crate::modules) struct Known {
    pub uuid: u128,
    pub pops: u32,
    pub items: Vec<&'static str>,
    pub mace: Option<Mace>,
    pub reach: f64,
    pub fight: Fight,
}

impl Known {
    fn new(uuid: u128) -> Known {
        Known {
            uuid,
            pops: 0,
            items: Vec::new(),
            mace: None,
            reach: USUAL,
            fight: Fight::default(),
        }
    }

    fn saw(&mut self, item: &'static str) {
        let notable =
            NOTABLE.contains(&item) || item == "elytra" || item.ends_with("_spear") || is_axe(item);
        if !notable || self.items.contains(&item) {
            return;
        }
        if self.items.len() == ITEMS {
            self.items.remove(0);
        }
        self.items.push(item);
    }
}

pub(in crate::modules) fn is_axe(item: &str) -> bool {
    weapon_of(item) == Some(Weapon::Axe)
}

#[derive(Clone)]
pub(in crate::modules) struct Player {
    pub id: i32,
    pub entity: AzEntity,
    pub name: Arc<str>,
    friend: bool,
    pub body: Box3,
    pub far: f64,
    pub motion: Motion,
    pub charge: Charge,
    pub main: &'static str,
    pub using: Option<(Use, i64)>,
    pub lowered: i64,
    pub axe_at: i64,
    yaw: Option<f32>,
    pub known: Known,
}

impl Player {
    pub fn eye(&self) -> [f64; 3] {
        eye_of(&self.body)
    }

    pub fn blocks(&self, from: [f64; 3], at: i64) -> bool {
        let up = matches!(self.using, Some((Use::Shield, since)) if at - since >= SHIELD_UP);
        up && self.yaw.is_some() && self.faces(from)
    }

    pub fn faces(&self, at: [f64; 3]) -> bool {
        self.yaw.is_none_or(|yaw| {
            let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
            let eye = self.eye();
            (at[0] - eye[0]) * -sin + (at[2] - eye[2]) * cos >= 0.0
        })
    }
}

pub(in crate::modules) fn eye_of((min, max): &Box3) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        min[1] + (max[1] - min[1]) * 0.9,
        (min[2] + max[2]) * 0.5,
    ]
}

enum Event {
    Swing(i32),
    Hit { victim: i32, by: i32, melee: bool },
    Pop(i32),
}

struct State {
    players: Vec<Player>,
    gone: Vec<Known>,
    events: Vec<Event>,
    swept: i64,
}

impl State {
    const EMPTY: State = State {
        players: Vec::new(),
        gone: Vec::new(),
        events: Vec::new(),
        swept: i64::MIN,
    };

    fn leave(&mut self, known: Known) {
        self.gone.retain(|k| k.uuid != known.uuid);
        if self.gone.len() == GONE {
            self.gone.remove(0);
        }
        self.gone.push(known);
    }

    fn clear(&mut self) {
        self.events.clear();
        for p in std::mem::take(&mut self.players) {
            self.leave(p.known);
        }
    }
}

static STATE: Mutex<State> = Mutex::new(State::EMPTY);

static LIVE: AtomicBool = AtomicBool::new(false);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn wanted() -> bool {
    crate::modules::fight_hud::enabled()
        || (crate::modules::spacing::enabled() && store().flag(spacing::READ))
        || crate::modules::threats::watches_dives()
}

pub(crate) fn packet(world: &WorldHolder, packet: &ClientboundGamePacket) {
    use crate::play::entity_collect::entity_event::PROTECTED_FROM_DEATH;

    if let ClientboundGamePacket::Login(_) = packet {
        *state() = State::EMPTY;
        return;
    }
    if !LIVE.load(Relaxed) {
        return;
    }
    let event = match packet {
        ClientboundGamePacket::SwingAnimation(p) => Event::Swing(p.entity_id.0),
        ClientboundGamePacket::DamageEvent(p) => {
            let Some(by) = p.source_cause_id.0.map(|id| id.0) else {
                return;
            };
            let kind = crate::client::packets::registry_path::<azalea_registry::data::DamageKind>(
                world,
                p.source_type_id,
            );
            if kind.as_deref() == Some("thorns") {
                return;
            }
            Event::Hit {
                victim: p.entity_id.0,
                by,
                melee: p.source_direct_id.0.map(|id| id.0) == Some(by),
            }
        }
        ClientboundGamePacket::EntityEvent(p) if p.event_id == PROTECTED_FROM_DEATH => {
            Event::Pop(p.entity_id.0)
        }
        _ => return,
    };
    let mut st = state();
    if st.events.len() < EVENTS {
        st.events.push(event);
    }
}

pub(crate) fn disconnected() {
    LIVE.store(false, Relaxed);
    *state() = State::EMPTY;
}

struct Row {
    id: i32,
    entity: AzEntity,
    uuid: u128,
    name: Arc<str>,
    friend: bool,
    body: Box3,
    gliding: bool,
    using: bool,
    off_hand: bool,
}

#[derive(Default)]
struct Hands {
    ids: [&'static str; 2],
    drink: [Option<bool>; 2],
    mace: Option<Mace>,
}

fn mace_of(stacks: &[SlotStack; 2]) -> Option<Mace> {
    let stack = stacks.iter().find(|s| s.item == "mace")?;
    let level = |name: &str| {
        let found = stack.extra.enchantments.iter().find(|(id, _)| id == name);
        found.map_or(0, |&(_, level)| u32::try_from(level).unwrap_or(0))
    };
    Some(Mace {
        density: level("density"),
        breach: level("breach"),
    })
}

pub(crate) fn tick(bot: &Client) {
    if !wanted() {
        if LIVE.swap(false, Relaxed) {
            state().clear();
        }
        return;
    }
    LIVE.store(true, Relaxed);
    let now = tracking::client_ticks();
    let local = tracking::local_entity_id();
    let Some(me) = bot
        .component::<Physics>()
        .ok()
        .map(|p| corners(&p.bounding_box))
    else {
        return;
    };
    let mine = feet_of(&me);

    let mut rows: Vec<Row> = Vec::new();
    crate::modules::nearby::each(bot, |e| {
        if e.kind != EntityKind::Player || !e.health.is_some_and(|h| h > 0.0) {
            return;
        }
        let body = corners(&e.physics.bounding_box);
        if distance(feet_of(&body), mine) > RANGE {
            return;
        }
        let Some(uuid) = e.world.get::<EntityUuid>(e.entity) else {
            return;
        };
        let name = e
            .world
            .get::<GameProfileComponent>(e.entity)
            .map_or("", |p| p.0.name.as_str());
        rows.push(Row {
            id: e.id,
            entity: e.entity,
            uuid: uuid.as_u128(),
            name: Arc::from(name),
            friend: e.protected(),
            body,
            gliding: e.world.get::<FallFlying>(e.entity).is_some_and(|f| f.0),
            using: e
                .world
                .get::<AbstractLivingUsingItem>(e.entity)
                .is_some_and(|u| u.0),
            off_hand: e
                .world
                .get::<AbstractLivingUsingOffhand>(e.entity)
                .is_some_and(|o| o.0),
        });
    });
    if !rows.is_empty() {
        use crate::session::Gamemode;
        crate::client::tablist::with_lookup(|l| {
            rows.retain(|r| l.gamemode(r.uuid) != Some(Gamemode::Spectator))
        });
    }

    let hands: Vec<Hands> = {
        let map = tracking::equipment().lock().unwrap();
        let of = |r: &Row| {
            map.get(&r.id).map(|e| Hands {
                ids: [e.main_hand.id, e.off_hand.id],
                drink: [0, 1].map(|i: usize| e.consume[i].as_ref().map(|c| c.drink)),
                mace: mace_of(&e.hands),
            })
        };
        rows.iter().map(|r| of(r).unwrap_or_default()).collect()
    };
    let delays: Vec<f32> = {
        let map = tracking::attributes().lock().unwrap();
        rows.iter()
            .map(|r| {
                delay_of(EntityAttributes::of(&map, r.id).value_or_default(Attribute::AttackSpeed))
            })
            .collect()
    };
    let grounds: Vec<bool> = {
        let map = tracking::on_grounds().lock().unwrap();
        rows.iter()
            .map(|r| map.get(&r.id).copied().unwrap_or(true))
            .collect()
    };
    let yaws: Vec<Option<f32>> = {
        let map = tracking::head_yaws().lock().unwrap();
        rows.iter().map(|r| map.get(&r.id).copied()).collect()
    };

    let mut guard = state();
    let st = &mut *guard;
    let events = std::mem::take(&mut st.events);
    if st.swept != now - 1 {
        st.clear();
    }
    st.swept = now;
    let mut before = std::mem::take(&mut st.players);
    for (i, r) in rows.into_iter().enumerate() {
        let old = before
            .iter()
            .position(|p| p.id == r.id && p.known.uuid == r.uuid)
            .map(|k| before.swap_remove(k));
        let feet = feet_of(&r.body);
        let mut p = match old {
            Some(old) => Player {
                motion: old.motion.then(feet, grounds[i], r.gliding),
                ..old
            },
            None => {
                let kept = st
                    .gone
                    .iter()
                    .position(|k| k.uuid == r.uuid)
                    .map(|k| st.gone.remove(k));
                Player {
                    id: r.id,
                    entity: r.entity,
                    name: r.name.clone(),
                    friend: r.friend,
                    body: r.body,
                    far: 0.0,
                    motion: Motion::new(r.id, feet, grounds[i], r.gliding),
                    charge: Charge {
                        reset: now - i64::from(u16::MAX),
                        delay: delays[i],
                    },
                    main: hands[i].ids[0],
                    using: None,
                    lowered: i64::MIN / 2,
                    axe_at: i64::MIN / 2,
                    yaw: None,
                    known: kept.unwrap_or_else(|| Known::new(r.uuid)),
                }
            }
        };
        p.entity = r.entity;
        p.name = r.name;
        p.friend = r.friend;
        p.body = r.body;
        p.far = distance(feet, mine);
        p.yaw = yaws[i];
        p.charge.delay = delays[i];
        let h = &hands[i];
        if p.main != h.ids[0] {
            p.main = h.ids[0];
            p.charge.reset = now;
        }
        if is_axe(p.main) {
            p.axe_at = now;
        }
        for id in h.ids {
            p.known.saw(id);
        }
        if r.gliding {
            p.known.saw("elytra");
        }
        p.known.mace = h.mace.or(p.known.mace);
        let hand = usize::from(r.off_hand);
        let kind = r.using.then(|| match (h.ids[hand], h.drink[hand]) {
            ("shield", _) => Use::Shield,
            (_, Some(true)) => Use::Drink,
            (_, Some(false)) => Use::Eat,
            _ => Use::Other,
        });
        if matches!(p.using, Some((Use::Shield, _))) && kind != Some(Use::Shield) {
            p.lowered = now;
        }
        p.using = kind.map(|k| match p.using {
            Some((was, since)) if was == k => (k, since),
            _ => (k, now),
        });
        if p.far <= NEAR {
            p.known.fight.near = now;
        }
        st.players.push(p);
    }
    for p in before {
        st.leave(p.known);
    }
    let players = &mut st.players;
    for event in events {
        match event {
            Event::Swing(id) => {
                if let Some(p) = find(players, id) {
                    p.charge.reset = now;
                }
            }
            Event::Hit { victim, by, melee } => {
                if let Some(p) = find(players, by) {
                    if melee {
                        p.charge.reset = now;
                    }
                    if victim == local {
                        p.known.fight.hit(false, now);
                        if melee {
                            let from = box_distance(p.eye(), me.0, me.1).min(REACH);
                            p.known.reach =
                                (p.known.reach + (from - p.known.reach) * LEARN).max(LEAST);
                        }
                    }
                }
                if by == local
                    && let Some(p) = find(players, victim)
                {
                    p.known.fight.hit(true, now);
                }
            }
            Event::Pop(id) => {
                if let Some(p) = find(players, id) {
                    p.known.pops += 1;
                }
            }
        }
    }
}

fn find(players: &mut [Player], id: i32) -> Option<&mut Player> {
    players.iter_mut().find(|p| p.id == id)
}

fn feet_of((min, max): &Box3) -> [f64; 3] {
    [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5]
}

pub(in crate::modules) fn lands_in(bot: &Client) -> usize {
    usize::try_from(crate::modules::auto_web::ping_ticks(bot)).unwrap_or(0)
}

pub(in crate::modules) fn foes() -> Vec<Player> {
    let mut foes: Vec<Player> = state()
        .players
        .iter()
        .filter(|p| !p.friend)
        .cloned()
        .collect();
    foes.sort_by(|a, b| a.far.total_cmp(&b.far));
    foes
}

pub(in crate::modules) fn player(entity: AzEntity) -> Option<Player> {
    state().players.iter().find(|p| p.entity == entity).cloned()
}

pub(in crate::modules) fn opponent(now: i64) -> Option<Player> {
    let st = state();
    let fighting = st.players.iter().filter(|p| !p.known.fight.over(now));
    fighting.max_by_key(|p| p.known.fight.last).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sword_is_charged_after_eleven_ticks() {
        let c = Charge {
            reset: 100,
            delay: delay_of(1.6),
        };
        assert!((c.delay - 12.5).abs() < 1.0e-5);
        assert!(!c.ready(110));
        assert!(c.ready(111));
        assert_eq!(c.ready_in(100), 11);
        assert_eq!(c.ready_in(108), 3);
        assert_eq!(c.ready_in(500), 0);
        assert_eq!(c.at(500), 1.0);
    }

    #[test]
    fn the_wait_ends_on_a_charged_tick() {
        for speed in [0.6, 0.8, 1.0, 1.1, 1.6, 4.0] {
            let c = Charge {
                reset: 0,
                delay: delay_of(speed),
            };
            let wait = c.ready_in(0) as i64;
            assert!(c.ready(wait) && !c.ready(wait - 1), "speed {speed}");
        }
    }

    fn fall(top: f64, ticks: usize) -> Vec<f64> {
        let (mut y, mut v) = (top, 0.0);
        let mut out = vec![y];
        for _ in 0..ticks {
            v = (v - GRAVITY) * DRAG;
            y += v;
            out.push(y);
        }
        out
    }

    #[test]
    fn a_long_fall_is_measured_through_two_tick_updates() {
        let truth = fall(100.0, 60);
        let mut m = Motion::new(1, [0.0, 100.0, 0.0], false, false);
        for t in 1..=60 {
            let sent = t / 2 * 2;
            m = m.then([0.0, truth[sent], 0.0], false, false);
            assert!(
                (m.fallen - (100.0 - truth[sent])).abs() < 1.0e-9,
                "tick {t}: {}",
                m.fallen
            );
            assert_eq!(m.stale, t % 2);
            if t >= 4 {
                let step = truth[sent] - truth[sent - 1];
                assert!(
                    (m.speed[1] - step).abs() < 1.0e-6,
                    "tick {t}: {} for {step}",
                    m.speed[1]
                );
            }
        }
        let landed = m.then([0.0, truth[60] - 1.0, 0.0], true, false);
        assert_eq!(landed.fallen, 0.0);
    }

    #[test]
    fn a_late_place_does_not_end_a_long_fall() {
        let truth = fall(300.0, 80);
        let mut m = Motion::new(1, [0.0, 300.0, 0.0], false, false);
        for t in 1..=80 {
            let sent = if (75..78).contains(&t) { 74 } else { t / 2 * 2 };
            m = m.then([0.0, truth[sent], 0.0], false, false);
        }
        assert!(
            (m.fallen - (300.0 - truth[80])).abs() < 1.0e-9,
            "{}",
            m.fallen
        );
        let mut m = Motion::new(1, [0.0, 100.0, 0.0], true, false);
        for _ in 0..3 {
            m = m.then([0.0, 100.0, 0.0], true, false);
        }
        assert_eq!(m.then([0.0, 88.0, 0.0], false, false).fallen, 0.0);
    }

    #[test]
    fn a_slow_fall_and_a_rise_do_not_count() {
        let mut m = Motion::new(1, [0.0, 100.0, 0.0], false, false);
        for t in 1..=60 {
            m = m.then([0.0, 100.0 - 0.2 * f64::from(t / 2 * 2), 0.0], false, false);
            assert!(m.fallen < SLOW_AFTER + 0.4, "tick {t}: {}", m.fallen);
        }
        assert_eq!(m.then([0.0, 120.0, 0.0], false, false).fallen, 0.0);
        let mut m = Motion::new(1, [0.0; 3], false, false).then([0.0, -2.0, 0.0], false, false);
        assert_eq!(m.fallen, 2.0);
        m = m.then([0.0, -1.5, 0.0], false, false);
        assert_eq!(m.fallen, 0.0);
    }

    #[test]
    fn a_glide_keeps_the_fall_while_it_is_steep() {
        let mut m = Motion::new(1, [0.0, 100.0, 0.0], false, true);
        for t in 1..=10 {
            m = m.then([0.0, 100.0 - f64::from(t), 0.0], false, true);
        }
        assert_eq!(m.fallen, 10.0);
        for t in 1..=6 {
            m = m.then([f64::from(t), 90.0 - 0.1 * f64::from(t), 0.0], false, true);
        }
        assert_eq!(m.fallen, 1.0);
    }

    #[test]
    fn hits_in_a_row_make_a_combo() {
        let mut f = Fight::default();
        assert!(f.over(0));
        f.hit(true, 1000);
        f.hit(true, 1012);
        assert_eq!((f.landed, f.taken, f.combo), (2, 0, 2));
        f.hit(false, 1015);
        assert_eq!(f.combo, -1);
        f.hit(false, 1027);
        assert_eq!(f.combo, -2);
        f.hit(true, 1027);
        assert_eq!((f.landed, f.taken, f.combo), (3, 2, 0));
        f.hit(true, 1040);
        f.hit(true, 1040 + LINK + 1);
        assert_eq!(f.combo, 1);
    }

    #[test]
    fn a_fight_ends_and_the_next_starts_at_nothing() {
        let mut f = Fight::default();
        f.hit(true, 1000);
        f.near = 1000;
        assert!(!f.over(1000 + APART));
        assert!(f.over(1001 + APART));
        f.near = 1000 + QUIET;
        assert!(!f.over(1000 + QUIET));
        assert!(f.over(1001 + QUIET));
        f.hit(false, 5000);
        assert_eq!((f.landed, f.taken, f.combo), (0, 1, -1));
    }
}
