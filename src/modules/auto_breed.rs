use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::{
    AbstractAgeableAgeLocked, AbstractAgeableBaby, ArmadilloState, HasEgg,
};
use azalea::entity::{ArmadilloStateKind, Attributes, Physics};
use azalea::pathfinder::player_pos_to_block_pos;
use azalea::{BlockPos, Vec3};
use azalea_registry::builtin::{EntityKind, ItemKind};
use azalea_world::{World, WorldName};

use super::auto_mine::shared::{gate, world_name};
use super::auto_web::{corners, ping_ticks};
use super::feedback::Feedback;
use super::hotbar::{Restore, held_or_first};
use super::pathfinder::{self, QuietGoal, QuietOpts, TRAVEL_IDLE, Travel, route_watch};
use super::registry::{Id, auto_breed as setting};
use super::sent::{box_distance, distance, outline_trace, ray_entry};
use super::villager_roller::looked_at;
use super::{Edge, Phase, Store, delay_ticks, hands, nearby, roll_range, store};
use crate::client::recipes::item_in_tag;
use crate::play::interaction::is_using_item;
use crate::session::{CameraAim, InteractionHand, SharedMutex};

const SCAN: i64 = 10;
const SCAN_WALK: i64 = 5;
const LOVE: i64 = 600;
const COOLDOWN: i64 = 6000;
const REFUSED: i64 = 1200;
const MOST_DOUBLED: u8 = 2;
const ANSWER: i64 = 20;
const BABY_EVERY: i64 = 1200;
const PAIR: f64 = 8.0;
const BIRTH: f64 = 4.0;
const AIM_TICKS: i64 = 60;
const MISSED: i64 = 600;
const STAND: f64 = 2.8;
const GOALS: usize = 32;
const WEIGHED: usize = 64;
const WALK_REST: i64 = 600;
const HAND_REST: i64 = 20;
const CHASES: u8 = 3;
const YIELD: i64 = 20;
const EVENTS: usize = 256;

pub(super) struct Species {
    kind: EntityKind,
    food: &'static str,
    pub(super) on: bool,
    walk: bool,
}

const fn animal(kind: EntityKind, food: &'static str) -> Species {
    Species {
        kind,
        food,
        on: true,
        walk: true,
    }
}

static SPECIES: [Species; 15] = [
    animal(EntityKind::Cow, "cow_food"),
    animal(EntityKind::Mooshroom, "cow_food"),
    animal(EntityKind::Sheep, "sheep_food"),
    animal(EntityKind::Pig, "pig_food"),
    animal(EntityKind::Chicken, "chicken_food"),
    animal(EntityKind::Rabbit, "rabbit_food"),
    animal(EntityKind::Goat, "goat_food"),
    animal(EntityKind::Bee, "bee_food"),
    animal(EntityKind::Turtle, "turtle_food"),
    animal(EntityKind::Frog, "frog_food"),
    animal(EntityKind::Sniffer, "sniffer_food"),
    animal(EntityKind::Strider, "strider_food"),
    Species {
        kind: EntityKind::Fox,
        food: "fox_food",
        on: true,
        walk: false,
    },
    Species {
        kind: EntityKind::Armadillo,
        food: "armadillo_food",
        on: true,
        walk: false,
    },
    Species {
        kind: EntityKind::Hoglin,
        food: "hoglin_food",
        on: false,
        walk: false,
    },
];

pub(super) fn species(kind: EntityKind) -> Option<&'static Species> {
    SPECIES.iter().find(|s| s.kind == kind)
}

impl Species {
    fn eats(&self, item: ItemKind) -> bool {
        let harms = self.kind == EntityKind::Bee
            && matches!(item, ItemKind::WitherRose | ItemKind::OpenEyeblossom);
        !harms && item != ItemKind::Air && item_in_tag(self.food, item) == Some(true)
    }
}

static EDGE: Edge = Edge::new(Id::AutoBreed);

static RUN: Mutex<Option<Run>> = Mutex::new(None);

static HEARTS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

static LOOK_OUT: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    store().enabled(Id::AutoBreed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn reset() {
    *RUN.lock().unwrap_or_else(PoisonError::into_inner) = None;
    LOOK_OUT.store(false, Relaxed);
    HEARTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

pub(crate) fn hearts(id: i32) {
    if !enabled() {
        return;
    }
    let mut queue = HEARTS.lock().unwrap_or_else(PoisonError::into_inner);
    if queue.len() < EVENTS {
        queue.push(id);
    }
}

pub(crate) fn note_feed(bot: &Client, id: i32, kind: EntityKind, held: Option<ItemKind>) {
    if !enabled()
        || !held
            .zip(species(kind))
            .is_some_and(|(item, s)| s.eats(item))
    {
        return;
    }
    let now = crate::client::tracking::client_ticks();
    let answer = now + ping_ticks(bot) + ANSWER;
    let mut guard = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(run) = guard.as_mut() else {
        return;
    };
    if run.seen.iter().any(|a| a.id == id && a.baby) {
        run.marks.rest(id, now + BABY_EVERY);
        run.scan_at = answer;
        if matches!(run.stage, Stage::Feed { .. }) {
            run.stage = Stage::Choose;
        }
    } else if run.marks.ask(id, now, answer) {
        run.asked = Some(id);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Asked,
    Love,
    Rest,
    Bred,
}

#[derive(Clone, Copy)]
struct Mark {
    state: State,
    until: i64,
    refusals: u8,
}

struct Marks(HashMap<i32, Mark>);

impl Marks {
    fn state(&self, id: i32, now: i64) -> Option<State> {
        self.0.get(&id).filter(|m| m.until > now).map(|m| m.state)
    }

    fn free(&self, id: i32, now: i64) -> bool {
        self.state(id, now).is_none()
    }

    fn courting(&self, id: i32, now: i64) -> bool {
        matches!(self.state(id, now), Some(State::Asked | State::Love))
    }

    fn set(&mut self, id: i32, state: State, until: i64) {
        let refusals = self.0.get(&id).map_or(0, |m| m.refusals);
        self.0.insert(
            id,
            Mark {
                state,
                until,
                refusals,
            },
        );
    }

    fn rest(&mut self, id: i32, until: i64) {
        self.set(id, State::Rest, until);
    }

    fn ask(&mut self, id: i32, now: i64, answer: i64) -> bool {
        if self.courting(id, now) || self.state(id, now) == Some(State::Bred) {
            return false;
        }
        self.set(id, State::Asked, answer);
        true
    }

    fn hearts(&mut self, id: i32, now: i64) -> bool {
        match self.state(id, now) {
            Some(State::Love) => self.bred(id, now),
            Some(State::Bred) => {}
            _ => {
                self.set(id, State::Love, now + LOVE);
                return false;
            }
        }
        true
    }

    fn bred(&mut self, id: i32, now: i64) {
        self.0.insert(
            id,
            Mark {
                state: State::Bred,
                until: now + COOLDOWN,
                refusals: 0,
            },
        );
    }

    fn expire(&mut self, now: i64) {
        self.0.retain(|_, m| {
            if m.until <= now && matches!(m.state, State::Asked | State::Love) {
                m.until = now + (REFUSED << m.refusals);
                m.state = State::Rest;
                m.refusals = (m.refusals + 1).min(MOST_DOUBLED);
            }
            m.until + COOLDOWN > now
        });
    }
}

struct Animal {
    entity: AzEntity,
    id: i32,
    species: &'static Species,
    min: [f64; 3],
    max: [f64; 3],
    away: f64,
    in_range: bool,
    baby: bool,
    ripe: bool,
}

impl Animal {
    fn feet(&self) -> [f64; 3] {
        [
            (self.min[0] + self.max[0]) * 0.5,
            self.min[1],
            (self.min[2] + self.max[2]) * 0.5,
        ]
    }

    fn pairs(&self, other: &Animal) -> bool {
        self.id != other.id
            && self.species.kind == other.species.kind
            && (0..3)
                .all(|i| self.min[i] - PAIR < other.max[i] && self.max[i] + PAIR > other.min[i])
    }
}

fn point(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        min[1] + (max[1] - min[1]) * 0.7,
        (min[2] + max[2]) * 0.5,
    ]
}

fn clickable<'a>(
    w: &World,
    eye: [f64; 3],
    reach: f64,
    a: &Animal,
    others: impl Iterator<Item = &'a Animal>,
) -> bool {
    let to = point(a.min, a.max);
    let len = distance(eye, to);
    if len < 1e-6 {
        return true;
    }
    let dir: [f64; 3] = std::array::from_fn(|i| (to[i] - eye[i]) / len);
    let Some(at) = ray_entry(eye, dir, reach, a.min, a.max) else {
        return false;
    };
    let mut others = others;
    !others.any(|o| ray_entry(eye, dir, at, o.min, o.max).is_some())
        && outline_trace(w, eye, std::array::from_fn(|i| eye[i] + dir[i] * at)).miss
}

#[derive(Clone, Copy)]
enum Stage {
    Choose,
    Feed {
        entity: AzEntity,
        id: i32,
        slot: u8,
        since: i64,
    },
    Travel {
        idle_at: i64,
        at: BlockPos,
    },
}

struct Run {
    world: Option<WorldName>,
    home: BlockPos,
    stage: Stage,
    marks: Marks,
    seen: Vec<Animal>,
    births: Vec<i32>,
    scan_at: i64,
    asked: Option<i32>,
    rest: i64,
    walk_at: i64,
    walkers: Vec<i32>,
    chases: u8,
    sealed: Vec<i32>,
    turn: f32,
    restore: Option<Restore>,
    took: Option<u8>,
    yielding: i64,
    warned: Vec<EntityKind>,
    feedback: Feedback,
}

struct View {
    now: i64,
    eye: [f64; 3],
    reach: f64,
    selected: u8,
    hotbar: [(ItemKind, i32); 9],
    walks: bool,
}

impl View {
    fn food(&self, s: &Store, species: &Species) -> Option<u8> {
        held_or_first(self.selected, |i| {
            fits(s, species, self.hotbar[usize::from(i)])
        })
    }

    fn meals(&self, s: &Store, species: &Species) -> i32 {
        let keep = s.num(setting::KEEP) as i32;
        self.hotbar
            .iter()
            .filter(|&&stack| fits(s, species, stack))
            .map(|(_, count)| count - keep)
            .sum()
    }
}

fn fits(s: &Store, species: &Species, (item, count): (ItemKind, i32)) -> bool {
    count > s.num(setting::KEEP) as i32 && species.eats(item)
}

enum Next {
    Feed {
        entity: AzEntity,
        id: i32,
        slot: u8,
    },
    Walk {
        goals: Vec<BlockPos>,
        ids: Vec<i32>,
        slot: u8,
    },
    Missing(EntityKind),
    Nothing,
}

impl Run {
    fn new(bot: &Client, home: BlockPos) -> Run {
        Run {
            world: world_name(bot),
            home,
            stage: Stage::Choose,
            marks: Marks(HashMap::new()),
            seen: Vec::new(),
            births: Vec::new(),
            scan_at: 0,
            asked: None,
            rest: 0,
            walk_at: 0,
            walkers: Vec::new(),
            chases: 0,
            sealed: Vec::new(),
            turn: 0.0,
            restore: None,
            took: None,
            yielding: 0,
            warned: Vec::new(),
            feedback: Feedback::NEW,
        }
    }

    fn hear(&mut self, now: i64) {
        let mut queue = HEARTS.lock().unwrap_or_else(PoisonError::into_inner);
        for id in queue.drain(..) {
            if self.marks.hearts(id, now) {
                self.births.push(id);
            }
        }
    }

    fn scan(&mut self, bot: &Client, s: &Store, v: &View) {
        let range = f64::from(s.num(setting::RANGE));
        let home = [
            f64::from(self.home.x) + 0.5,
            f64::from(self.home.y),
            f64::from(self.home.z) + 0.5,
        ];
        let seen = &mut self.seen;
        seen.clear();
        nearby::each(bot, |e| {
            if !super::entities::BREED.key_enabled(azalea_registry::Registry::to_u32(&e.kind)) {
                return;
            }
            let Some(species) = species(e.kind) else {
                return;
            };
            if !e.health.is_some_and(|h| h > 0.0) {
                return;
            }
            let (min, max) = corners(&e.physics.bounding_box);
            let away = box_distance(v.eye, min, max);
            let from_home = box_distance(home, min, max);
            if away > v.reach + PAIR && from_home > range + PAIR {
                return;
            }
            let on = |flag: Option<bool>| flag.unwrap_or(false);
            let baby = on(e.world.get::<AbstractAgeableBaby>(e.entity).map(|b| b.0));
            let ripe = match e.kind {
                _ if baby => !on(e
                    .world
                    .get::<AbstractAgeableAgeLocked>(e.entity)
                    .map(|l| l.0)),
                EntityKind::Turtle => !on(e.world.get::<HasEgg>(e.entity).map(|h| h.0)),
                EntityKind::Armadillo => e
                    .world
                    .get::<ArmadilloState>(e.entity)
                    .is_none_or(|st| matches!(st.0, ArmadilloStateKind::Idle)),
                _ => true,
            };
            seen.push(Animal {
                entity: e.entity,
                id: e.id,
                species,
                min,
                max,
                away,
                in_range: from_home <= range,
                baby,
                ripe,
            });
        });
        seen.sort_unstable_by(|a, b| a.away.total_cmp(&b.away));

        for id in std::mem::take(&mut self.births) {
            let Some(parent) = self.seen.iter().find(|a| a.id == id) else {
                continue;
            };
            let apart = |a: &Animal| distance(a.feet(), parent.feet());
            let partner = self
                .seen
                .iter()
                .filter(|a| a.pairs(parent) && self.marks.state(a.id, v.now) == Some(State::Love))
                .min_by(|a, b| apart(a).total_cmp(&apart(b)))
                .filter(|a| apart(a) <= BIRTH)
                .map(|a| a.id);
            if let Some(partner) = partner {
                self.marks.bred(partner, v.now);
            }
        }
    }

    fn lonely(&self, now: i64) -> Vec<&Animal> {
        let mut open: Vec<&Animal> = Vec::new();
        for a in self
            .seen
            .iter()
            .filter(|a| !a.baby && self.marks.courting(a.id, now))
        {
            match open.iter().position(|o| o.pairs(a)) {
                Some(i) => {
                    open.swap_remove(i);
                }
                None => open.push(a),
            }
        }
        open
    }

    fn walkable(&self, v: &View, a: &Animal) -> bool {
        v.walks && a.species.walk && a.in_range && !self.sealed.contains(&a.id)
    }

    fn choose(&self, bot: &Client, s: &Store, v: &View) -> Next {
        let mut foods: Vec<(EntityKind, Option<u8>, i32)> = Vec::new();
        for a in &self.seen {
            if !foods.iter().any(|(k, ..)| *k == a.species.kind) {
                foods.push((a.species.kind, v.food(s, a.species), v.meals(s, a.species)));
            }
        }
        let food = |a: &Animal, need: i32| {
            foods
                .iter()
                .find(|(k, ..)| *k == a.species.kind)
                .filter(|f| f.2 >= need)
                .and_then(|f| f.1)
        };
        let Ok(world) = bot.world() else {
            return Next::Nothing;
        };
        let world = world.read();
        let as_good = |o: &Animal, a: &Animal| {
            !a.baby
                && !o.baby
                && o.ripe
                && o.species.kind == a.species.kind
                && self.marks.free(o.id, v.now)
        };
        let sees = |a: &Animal| {
            let others = self
                .seen
                .iter()
                .take_while(|o| o.away <= v.reach)
                .filter(|o| o.id != a.id && !as_good(o, a));
            a.away <= v.reach && clickable(&world, v.eye, v.reach, a, others)
        };

        let ready: Vec<&Animal> = self
            .seen
            .iter()
            .filter(|a| !a.baby && a.ripe && self.marks.free(a.id, v.now))
            .filter(|a| self.walkable(v, a) || sees(a))
            .take(WEIGHED)
            .collect();
        let lonely = self.lonely(v.now);
        let most = s.num(setting::MOST) as usize;
        let full = |a: &Animal| {
            most > 0
                && self
                    .seen
                    .iter()
                    .filter(|b| b.in_range && b.species.kind == a.species.kind)
                    .count()
                    >= most
        };
        let closing: Vec<&Animal> = ready
            .iter()
            .copied()
            .filter(|a| lonely.iter().any(|l| l.pairs(a)))
            .collect();
        let opening: Vec<&Animal> = ready
            .iter()
            .copied()
            .filter(|a| ready.iter().any(|b| b.pairs(a)) && !full(a))
            .collect();

        for (set, need) in [(&closing, 1), (&opening, 2)] {
            let fed: Vec<(&Animal, u8)> = set
                .iter()
                .filter_map(|&a| Some((a, food(a, need)?)))
                .collect();
            if let Some(&(a, slot)) = fed.iter().find(|&&(a, _)| sees(a)) {
                return Next::Feed {
                    entity: a.entity,
                    id: a.id,
                    slot,
                };
            }
            let to: Vec<(&Animal, u8)> = fed
                .into_iter()
                .filter(|&(a, _)| self.walkable(v, a))
                .take(GOALS)
                .collect();
            if let Some(&(_, slot)) = to.first() {
                let cell = |a: &Animal| {
                    let [x, y, z] = a.feet();
                    player_pos_to_block_pos(Vec3::new(x, y, z))
                };
                return Next::Walk {
                    goals: to.iter().map(|(a, _)| cell(a)).collect(),
                    ids: to.iter().map(|(a, _)| a.id).collect(),
                    slot,
                };
            }
        }
        if s.flag(setting::BABIES) {
            let hungry =
                |a: &&Animal| a.baby && a.ripe && a.away <= v.reach && self.marks.free(a.id, v.now);
            for a in self.seen.iter().filter(hungry) {
                if let Some(slot) = food(a, 1)
                    && sees(a)
                {
                    return Next::Feed {
                        entity: a.entity,
                        id: a.id,
                        slot,
                    };
                }
            }
        }
        let short = closing.iter().find(|a| food(a, 1).is_none());
        match short.or_else(|| opening.iter().find(|a| food(a, 2).is_none())) {
            Some(a) => Next::Missing(a.species.kind),
            None => Next::Nothing,
        }
    }

    fn hold(&mut self, bot: &Client, s: &Store, v: &View, slot: u8) {
        self.took = Some(slot);
        if slot != v.selected {
            Restore::take(&mut self.restore, bot, v.selected, slot, v.now);
            self.rest = self
                .rest
                .max(v.now + delay_ticks(s.range(setting::DELAY)).max(1));
        }
    }

    fn let_go(&mut self, bot: &Client, now: i64) {
        self.took = None;
        Restore::release(&mut self.restore, bot, now, true);
    }

    fn stop_walk(&mut self, bot: &Client) {
        if matches!(self.stage, Stage::Travel { .. }) {
            pathfinder::cancel_quiet(bot);
            self.stage = Stage::Choose;
        }
    }

    fn no_way(&mut self, now: i64) {
        self.walk_at = now + WALK_REST;
        self.sealed.append(&mut self.walkers);
    }

    fn follow(&mut self, bot: &Client, v: &View) -> bool {
        let Stage::Travel { idle_at, at } = self.stage else {
            return false;
        };
        match pathfinder::travel_status() {
            Travel::Going | Travel::Idle => {
                let feet = bot.position().map_or(at, player_pos_to_block_pos);
                if let Some((idle_at, at)) = route_watch(bot, v.now, idle_at, at, feet) {
                    self.stage = Stage::Travel { idle_at, at };
                    return true;
                }
                self.no_way(v.now);
            }
            Travel::Failed => self.no_way(v.now),
            Travel::Arrived => self.chases += 1,
        }
        self.stage = Stage::Choose;
        self.scan_at = v.now;
        false
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex, tapped: bool) -> bool {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return false,
        Phase::Stopped => {
            finish(bot, shared);
            return false;
        }
        Phase::Started => {
            if super::stop_if_incompatible(shared, Id::AutoBreed, &super::CAMERA_HOLDERS) {
                return false;
            }
            finish(bot, shared);
        }
        Phase::Running => {}
    }
    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(run) = guard.as_mut() {
        run.hear(now);
        if matches!(run.stage, Stage::Choose)
            && now < run.scan_at
            && run.restore.is_none()
            && !drives_camera()
        {
            return false;
        }
    }

    let lent = is_using_item() || hands::holder(now).is_some() || super::eats(bot, shared);
    let mining = bot.is_mining() || shared.lock().unwrap().session.attack_held;
    if lent
        || mining
        || gate(shared, false).is_none()
        || pathfinder::user_route()
        || crate::play::riding::hands_busy()
    {
        if let Some(run) = guard.as_mut() {
            run.stop_walk(bot);
            run.stage = Stage::Choose;
            run.scan_at = now;
            if !lent {
                run.let_go(bot, now);
            }
        }
        publish(shared, None);
        return false;
    }
    let (Ok(feet), Ok(eye), Ok(selected)) = (
        bot.position(),
        bot.eye_position(),
        bot.selected_hotbar_slot(),
    ) else {
        publish(shared, None);
        return false;
    };
    let run = guard.get_or_insert_with(|| Run::new(bot, player_pos_to_block_pos(feet)));

    if shared.lock().unwrap().hand_move_keys != 0 {
        run.stop_walk(bot);
        run.walk_at = run.walk_at.max(now + HAND_REST);
    }
    if run.took.is_some_and(|slot| slot != selected) {
        run.took = None;
        run.restore = None;
        run.yielding = now + YIELD;
    }
    if now < run.yielding {
        run.stop_walk(bot);
        run.stage = Stage::Choose;
        publish(shared, None);
        return false;
    }

    let reach = bot
        .component::<Attributes>()
        .map_or(3.0, |a| a.entity_interaction_range.calculate());
    let mut view = View {
        now,
        eye: [eye.x, eye.y, eye.z],
        reach,
        selected,
        hotbar: hotbar(bot),
        walks: s.flag(setting::WALK) && now >= run.walk_at,
    };
    let (aim, click) = step(bot, shared, s, run, &mut view, tapped);
    let turn = run.turn;
    publish(shared, aim.map(|aim| CameraAim { aim, turn }));
    click
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    v: &mut View,
    tapped: bool,
) -> (Option<[f64; 3]>, bool) {
    const IDLE: (Option<[f64; 3]>, bool) = (None, false);
    let now = v.now;
    if let Some(id) = run.asked {
        if run.marks.state(id, now) == Some(State::Asked) {
            return IDLE;
        }
        run.asked = None;
        if run.marks.courting(id, now) {
            run.chases = 0;
        }
        run.rest = run.rest.max(now + 2);
        if matches!(run.stage, Stage::Feed { .. }) {
            run.stage = Stage::Choose;
            run.scan_at = now;
        }
    }

    if let Stage::Feed {
        entity,
        id,
        slot,
        since,
    } = run.stage
    {
        let body = bot
            .entity_component::<Physics>(entity)
            .ok()
            .map(|p| corners(&p.bounding_box));
        let near = body.filter(|(min, max)| box_distance(v.eye, *min, *max) <= v.reach);
        if let Some((min, max)) = near
            && now - since < AIM_TICKS
        {
            let ours = |looked: i32| {
                let target = run.seen.iter().find(|a| a.id == id);
                let other = run.seen.iter().find(|a| a.id == looked);
                looked == id
                    || target.zip(other).is_some_and(|(t, o)| {
                        !t.baby && !o.baby && o.ripe && o.pairs(t) && run.marks.free(looked, now)
                    })
            };
            let food = run
                .seen
                .iter()
                .find(|a| a.id == id)
                .is_some_and(|a| fits(s, a.species, v.hotbar[usize::from(slot)]));
            let click = food
                && !tapped
                && now > since
                && now >= run.rest
                && v.selected == slot
                && looked_at(bot).is_some_and(ours);
            if click {
                run.rest = now + delay_ticks(s.range(setting::DELAY)).max(4);
            }
            if food {
                return (Some(point(min, max)), click);
            }
        } else if near.is_some() {
            run.marks.rest(id, now + MISSED);
        }
        run.stage = Stage::Choose;
        run.scan_at = now;
    }

    let walking = run.follow(bot, v);
    v.walks = s.flag(setting::WALK) && now >= run.walk_at;
    if now < run.scan_at {
        if !walking {
            run.let_go(bot, now);
        }
        return IDLE;
    }
    run.scan_at = now + if walking { SCAN_WALK } else { SCAN };
    if run.world != world_name(bot) {
        let feet = bot.position().map_or(run.home, player_pos_to_block_pos);
        run.stop_walk(bot);
        let restore = run.restore.take();
        *run = Run {
            restore,
            ..Run::new(bot, feet)
        };
        return IDLE;
    }
    run.marks.expire(now);
    run.scan(bot, s, v);
    run.warned
        .retain(|k| species(*k).is_some_and(|sp| v.meals(s, sp) < 2));

    let mut next = run.choose(bot, s, v);
    if !walking && run.chases >= CHASES && matches!(next, Next::Walk { .. }) {
        run.chases = 0;
        let nearest = run
            .seen
            .iter()
            .find(|a| run.walkers.contains(&a.id))
            .map(|a| a.id);
        if let Some(id) = nearest {
            run.marks.rest(id, now + WALK_REST);
        }
        next = run.choose(bot, s, v);
    }
    if v.walks && matches!(next, Next::Missing(_) | Next::Nothing) {
        run.sealed.clear();
    }
    match next {
        Next::Feed { entity, id, slot } => {
            run.stop_walk(bot);
            run.hold(bot, s, v, slot);
            run.turn = roll_range(s.range(setting::TURN));
            run.stage = Stage::Feed {
                entity,
                id,
                slot,
                since: now,
            };
            let aim = run
                .seen
                .iter()
                .find(|a| a.id == id)
                .map(|a| point(a.min, a.max));
            (aim, false)
        }
        Next::Walk { goals, ids, slot } => {
            run.hold(bot, s, v, slot);
            if !walking {
                run.walkers = ids;
                pathfinder::goto_quiet(
                    bot,
                    QuietGoal::Within {
                        blocks: goals,
                        range: STAND,
                    },
                    QuietOpts::WALK,
                );
                let at = bot.position().map_or(run.home, player_pos_to_block_pos);
                run.stage = Stage::Travel {
                    idle_at: now + TRAVEL_IDLE,
                    at,
                };
            }
            IDLE
        }
        Next::Missing(kind) => {
            run.stop_walk(bot);
            run.let_go(bot, now);
            if s.flag(setting::FEEDBACK) && !run.warned.contains(&kind) {
                run.warned.push(kind);
                let id = kind.to_str().trim_start_matches("minecraft:");
                let name = crate::gui::tooltip::translate(&format!("entity.minecraft.{id}"), &[]);
                run.feedback.event(
                    shared,
                    now,
                    crate::lang::trf!("modmsg.auto_breed.missing", name),
                );
            }
            IDLE
        }
        Next::Nothing => {
            run.stop_walk(bot);
            run.let_go(bot, now);
            IDLE
        }
    }
}

fn hotbar(bot: &Client) -> [(ItemKind, i32); 9] {
    let mut out = [(ItemKind::Air, 0); 9];
    if let Ok(inv) = bot.component::<Inventory>() {
        for (i, o) in out.iter_mut().enumerate() {
            if let Some(stack) = inv
                .inventory_menu
                .slot(InteractionHand::Main.menu_slot(i as u8))
            {
                *o = (stack.kind(), stack.count());
            }
        }
    }
    out
}

fn finish(bot: &Client, shared: &SharedMutex) {
    let run = RUN.lock().unwrap_or_else(PoisonError::into_inner).take();
    HEARTS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    publish(shared, None);
    if let Some(mut run) = run {
        run.stop_walk(bot);
        Restore::end(run.restore, bot);
    }
}

fn publish(shared: &SharedMutex, look: Option<CameraAim>) {
    super::turn::publish_look(shared, &LOOK_OUT, look, |s| &mut s.auto_breed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_event_in_love_is_a_birth() {
        let mut m = Marks(HashMap::new());
        assert!(m.ask(1, 0, 30));
        assert!(!m.ask(1, 5, 35), "not answered yet");
        assert!(!m.hearts(1, 10));
        assert!(!m.ask(1, 20, 50), "in love already");
        assert!(m.hearts(1, 100));
        m.expire(101);
        assert!(
            m.hearts(1, 102),
            "its own birth, after one it was taken for the partner in"
        );
        assert!(!m.free(1, 100 + COOLDOWN - 1));
        assert!(m.free(1, 100 + COOLDOWN));
    }

    #[test]
    fn each_refusal_doubles_the_rest() {
        let mut m = Marks(HashMap::new());
        let mut now = 0;
        for rest in [REFUSED, REFUSED * 2, REFUSED * 4, REFUSED * 4] {
            assert!(m.ask(1, now, now + 30));
            now += 30;
            m.expire(now);
            assert!(!m.free(1, now + rest - 1));
            now += rest;
            assert!(m.free(1, now));
        }
    }

    #[test]
    fn love_that_breeds_nothing_is_a_refusal() {
        let mut m = Marks(HashMap::new());
        m.hearts(1, 0);
        m.expire(LOVE);
        assert_eq!(m.state(1, LOVE + 1), Some(State::Rest));
    }
}
