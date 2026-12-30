use std::sync::{Arc, Mutex};

use azalea::Client;
use azalea::block::BlockState;
use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::InGround;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::{BlockKind, EntityKind};
use azalea_registry::tags;
use azalea_world::World;

use crate::modules::auto_anchor::{cells_around, middle};
use crate::modules::crystal_aura::{Body, Me};
use crate::modules::outline::Box3;
use crate::modules::reader::{self, Mace, Player};
use crate::modules::registry::{auto_dodge, auto_shield, auto_totem};
use crate::modules::sent::{box_distance, distance, ray_entry};
use crate::session::SharedMutex;
use crate::util::combat::{
    self, ANCHOR_POWER, CRYSTAL_POWER, Defense, TNT_MINECART_MAX_POWER, TNT_MINECART_POWER,
};
use crate::util::lead::{in_web, walk};
use crate::util::projectile::ARROW;

pub(in crate::modules) const AHEAD: usize = 16;
const WHEN: [(usize, f32); 4] = [(3, 0.2), (7, 0.35), (11, 0.25), (AHEAD, 0.2)];
const HANDS: f64 = 6.0;
const BOW: f64 = 32.0;
const ANCHORS: f64 = 7.0;
const MOST: usize = 4;
const MINE: i64 = 60;
const HIT_GROW: f64 = 0.6;
const ARROW_DAMAGE: f64 = 2.0;
const SPENT: f64 = 0.3;

const DIVERS: usize = 4;
const DIVE: usize = 40;
pub(in crate::modules) const RAISE: usize = reader::SHIELD_UP as usize + 3;
const AXE: i64 = 60;
const SMASH: f64 = 1.5;
const MACE: f32 = 6.0;
const REACH: f64 = 3.0;
const STEER: f64 = 0.026 * 0.98;
const AIR: f64 = 0.91;
const LANDED: f64 = 0.01;
const SIGHT: f64 = 8.0;

#[derive(Clone, Copy)]
pub(in crate::modules) struct Kinds {
    pub carts: bool,
    pub crystals: bool,
    pub anchors: bool,
    pub arrows: bool,
    pub own: bool,
    pub dives: bool,
}

#[derive(Clone, Copy)]
pub(in crate::modules) enum Source {
    Cart(AzEntity),
    Crystal,
    Anchor,
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Blast {
    pub source: Source,
    pub center: [f64; 3],
    pub bounds: Option<Box3>,
    power: f32,
    own: bool,
}

struct Shot {
    path: Vec<[f64; 3]>,
    damage: f32,
}

pub(in crate::modules) struct Threats {
    blasts: Vec<Blast>,
    shots: Vec<Shot>,
    dives: Option<Arc<Dives>>,
    defense: Defense,
    difficulty: u8,
    lag: usize,
}

struct Dive {
    id: i32,
    feet: Vec<[f64; 3]>,
    fallen: f64,
    eye: f64,
    mace: Mace,
    axe: bool,
}

pub(in crate::modules) struct Dives {
    list: Vec<Dive>,
    defense: Defense,
    lag: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::modules) struct Strike {
    pub id: i32,
    pub first: usize,
    pub from: [f64; 3],
    pub damage: f32,
    pub share: f32,
    pub axe: bool,
}

#[derive(Clone, Copy)]
struct Arrow {
    id: i32,
    named: [f64; 3],
    seq: Option<u64>,
    pos: [f64; 3],
    vel: [f64; 3],
    at: i64,
}

struct State {
    read: Option<(i64, Arc<Threats>)>,
    arrows: Vec<Arrow>,
    used: Vec<(BlockPos, i64)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    read: None,
    arrows: Vec::new(),
    used: Vec::new(),
});

static DIVES: Mutex<Option<(i64, Option<Arc<Dives>>)>> = Mutex::new(None);

pub(crate) fn note_use(hit: &BlockHitResult) {
    if !crate::modules::auto_dodge::enabled() && !crate::modules::auto_shield::enabled() {
        return;
    }
    let now = crate::client::tracking::client_ticks();
    let mut state = STATE.lock().unwrap();
    state.used.retain(|&(_, at)| now - at < MINE);
    let cell = hit.block_pos;
    for cell in [cell, cell.offset_with_direction(hit.direction), cell.up(1)] {
        match state.used.iter_mut().find(|(c, _)| *c == cell) {
            Some((_, at)) => *at = now,
            None => state.used.push((cell, now)),
        }
    }
}

pub(in crate::modules) fn now(bot: &Client, shared: &SharedMutex) -> Option<Arc<Threats>> {
    let now = crate::client::tracking::client_ticks();
    if let Some((at, threats)) = &STATE.lock().unwrap().read
        && *at == now
    {
        return Some(threats.clone());
    }
    let me = Me::read(bot, shared).filter(|me| !me.invulnerable)?;
    let dives = dives(bot, shared);
    let threats = Arc::new(read(bot, &me, dives, now));
    STATE.lock().unwrap().read = Some((now, threats.clone()));
    Some(threats)
}

pub(in crate::modules) fn watches_dives() -> bool {
    use crate::modules::auto_totem::TotemMode;

    let s = crate::modules::store();
    (crate::modules::auto_dodge::enabled() && s.flag(auto_dodge::DIVES))
        || (crate::modules::auto_shield::enabled() && s.flag(auto_shield::DIVES))
        || (crate::modules::auto_totem::enabled()
            && s.flag(auto_totem::DIVE)
            && (s.choice(auto_totem::MODE) == TotemMode::Smart || s.flag(auto_totem::MAINHAND)))
}

pub(in crate::modules) fn dives(bot: &Client, shared: &SharedMutex) -> Option<Arc<Dives>> {
    let now = crate::client::tracking::client_ticks();
    if let Some((at, dives)) = &*DIVES.lock().unwrap()
        && *at == now
    {
        return dives.clone();
    }
    let dives = read_dives(bot, shared, now).map(Arc::new);
    *DIVES.lock().unwrap() = Some((now, dives.clone()));
    dives
}

fn read_dives(bot: &Client, shared: &SharedMutex, now: i64) -> Option<Dives> {
    let mut divers = reader::foes();
    divers.retain(|p| {
        p.known.mace.is_some()
            && !p.motion.on_ground
            && !p.motion.gliding
            && p.motion.stale < reader::HANGS
    });
    if !divers.is_empty() {
        use crate::session::Gamemode;
        crate::client::tablist::with_lookup(|l| {
            divers.retain(|p| l.gamemode(p.known.uuid) != Some(Gamemode::Creative))
        });
    }
    divers.truncate(DIVERS);
    if divers.is_empty() {
        return None;
    }
    let resistance = {
        let st = shared.lock().unwrap();
        crate::modules::auto_totem::screen(&st)?;
        crate::play::mob_effects::find(&st.session.active_effects, "resistance")
            .map(|e| e.amplifier)
    };
    let defense = crate::modules::crystal_aura::defense(bot, resistance)?;
    let lag = reader::lands_in(bot);
    let body = crate::modules::auto_web::corners(
        &bot.component::<azalea::entity::Physics>()
            .ok()?
            .bounding_box,
    );
    let world = bot.world().ok()?;
    let w = world.read();
    let list: Vec<Dive> = divers
        .iter()
        .filter_map(|p| dive(&w, p, &body, now))
        .collect();
    (!list.is_empty()).then_some(Dives { list, defense, lag })
}

fn at_feet(w: &World, (min, max): &Box3) -> Option<BlockState> {
    let feet = [
        (min[0] + max[0]) * 0.5,
        min[1] + 0.01,
        (min[2] + max[2]) * 0.5,
    ]
    .map(|v| v.floor() as i32);
    w.get_block_state(BlockPos::new(feet[0], feet[1], feet[2]))
}

fn swims(w: &World, body: &Box3) -> bool {
    at_feet(w, body).is_some_and(|b| FluidState::from(b).kind != FluidKind::Empty)
}

fn climbs(w: &World, body: &Box3) -> bool {
    at_feet(w, body).is_some_and(|b| tags::blocks::CLIMBABLE.contains(&BlockKind::from(b)))
}

fn dive(w: &World, p: &Player, body: &Box3, now: i64) -> Option<Dive> {
    if in_web(w, &p.body) || climbs(w, &p.body) {
        return None;
    }
    let eye = p.eye()[1] - p.body.0[1];
    let mut boxes = walk(w, p.body, p.motion.speed, false, p.motion.stale + DIVE);
    if let Some(wet) = boxes.iter().position(|b| swims(w, b)) {
        boxes.truncate(wet);
    }
    let (feet, fallen) = airborne(&boxes, p.motion.speed[1], p.motion.stale, p.motion.fallen);
    let (first, end) = (feet.first()?[1], feet.last()?[1]);
    let top = feet.iter().map(|f| f[1]).fold(first, f64::max);
    if (fallen + first).max(top) - end <= SMASH {
        return None;
    }
    let mid = crate::modules::sent::centre(body.0, body.1);
    let sees = feet.iter().map(|f| [f[0], f[1] + eye, f[2]]).any(|from| {
        box_distance(from, body.0, body.1) <= SIGHT
            && combat::clear(
                &w.chunks,
                Vec3::new(from[0], from[1], from[2]),
                Vec3::new(mid[0], mid[1], mid[2]),
            )
    });
    sees.then_some(Dive {
        id: p.id,
        feet,
        fallen,
        eye,
        mace: p.known.mace.unwrap_or_default(),
        axe: now - p.axe_at <= AXE,
    })
}

fn airborne(boxes: &[Box3], speed: f64, stale: usize, mut fallen: f64) -> (Vec<[f64; 3]>, f64) {
    let mut feet: Vec<[f64; 3]> = Vec::with_capacity(boxes.len());
    let mut step = (-speed).max(0.0);
    let mut last: Option<f64> = None;
    for (i, (min, max)) in boxes.iter().enumerate() {
        if let Some(y) = last {
            let drop = y - min[1];
            if step > 0.0 && drop < step - LANDED {
                break;
            }
            step = drop.max(0.0);
            if i <= stale {
                fallen = after(fallen, drop);
            }
        }
        last = Some(min[1]);
        if i >= stale {
            feet.push([(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5]);
        }
    }
    (feet, fallen)
}

fn after(fallen: f64, drop: f64) -> f64 {
    if drop < 0.0 { 0.0 } else { fallen + drop }
}

fn reaches(eye: [f64; 3], (min, max): &Box3, drift: f64) -> f64 {
    let gap = |i: usize| (min[i] - eye[i]).max(eye[i] - max[i]).max(0.0);
    let up = gap(1);
    if up >= REACH {
        return 0.0;
    }
    let over = gap(0).hypot(gap(2)) - (REACH * REACH - up * up).sqrt();
    if over <= 0.0 {
        1.0
    } else {
        (1.0 - over / drift.max(1.0e-9)).max(0.0)
    }
}

impl Dive {
    fn strike(
        &self,
        lag: usize,
        path: &[Box3],
        steps: usize,
        deals: impl Fn(f64) -> f32,
    ) -> Option<Strike> {
        let stay = path.last()?;
        let mut fallen = self.fallen;
        let (mut speed, mut drift) = (0.0, 0.0);
        let mut strike: Option<Strike> = None;
        for (tick, step) in self
            .feet
            .windows(2)
            .enumerate()
            .map(|(i, step)| (i + 1, step))
        {
            fallen = after(fallen, step[0][1] - step[1][1]);
            speed = speed * AIR + STEER;
            drift += speed;
            if tick < lag || fallen <= SMASH {
                continue;
            }
            let at = tick - lag;
            if at > steps {
                break;
            }
            let from = step[1];
            let eye = [from[0], from[1] + self.eye, from[2]];
            let likely = reaches(eye, path.get(at).unwrap_or(stay), drift);
            if likely <= 0.0 {
                continue;
            }
            let damage = deals(fallen);
            let s = strike.get_or_insert(Strike {
                id: self.id,
                first: at,
                from,
                damage: 0.0,
                share: 0.0,
                axe: self.axe,
            });
            s.damage = s.damage.max(damage);
            s.share = s.share.max(damage * likely as f32);
        }
        strike
    }
}

impl Dives {
    pub fn strikes(&self, path: &[Box3], steps: usize) -> impl Iterator<Item = Strike> {
        self.list.iter().filter_map(move |d| {
            d.strike(self.lag, path, steps, |fallen| {
                let raw = combat::smash_hit(MACE, 1.0, true, fallen, d.mace.density);
                let worn = combat::after_armor_breach(
                    raw,
                    self.defense.armor,
                    self.defense.toughness,
                    d.mace.breach,
                );
                combat::after_magic(worn, self.defense.resistance, self.defense.melee)
            })
        })
    }
}

fn read(bot: &Client, me: &Me, dives: Option<Arc<Dives>>, now: i64) -> Threats {
    use crate::renderer::dimension::{Dimension, current};

    let lag = reader::lands_in(bot);
    let mut foes: Vec<[f64; 3]> = Vec::new();
    let mut blasts: Vec<Blast> = Vec::new();
    let mut arrows: Vec<(i32, [f64; 3])> = Vec::new();
    crate::modules::nearby::each(bot, |e| {
        let body = Body::of(&e.physics.bounding_box);
        let far = distance(body.feet, me.body.feet);
        let mut blast = |source, power: f32| {
            if far <= f64::from(power) * 2.0 {
                blasts.push(Blast {
                    source,
                    center: body.feet,
                    bounds: Some((body.min, body.max)),
                    power,
                    own: false,
                });
            }
        };
        match e.kind {
            EntityKind::Player if e.health.is_some_and(|h| h > 0.0) && !e.protected() => {
                foes.push(body.feet)
            }
            EntityKind::TntMinecart => {
                blast(
                    Source::Cart(e.entity),
                    (TNT_MINECART_POWER + TNT_MINECART_MAX_POWER) * 0.5,
                );
            }
            EntityKind::EndCrystal => blast(Source::Crystal, CRYSTAL_POWER),
            EntityKind::Arrow | EntityKind::SpectralArrow | EntityKind::Trident
                if !e.world.get::<InGround>(e.entity).is_some_and(|g| g.0) =>
            {
                arrows.push((e.id, body.feet));
            }
            _ => {}
        }
    });

    if !arrows.is_empty() {
        let local = crate::client::tracking::local_entity_id();
        let owners = crate::client::tracking::add_entity_data().lock().unwrap();
        arrows.retain(|(id, _)| owners.get(id) != Some(&local));
    }

    let world = bot.world().ok();
    let w = world.as_ref().map(|w| w.read());
    let near = |at: [f64; 3], reach: f64| foes.iter().any(|&f| distance(f, at) <= reach);
    if let Some(w) = &w
        && near(me.body.feet, ANCHORS + HANDS)
        && current() != Dimension::Nether
    {
        let anchor = |state: BlockState| BlockKind::from(state) == BlockKind::RespawnAnchor;
        for cell in
            cells_around(me.eye, ANCHORS).filter(|&c| w.get_block_state(c).is_some_and(anchor))
        {
            let center = middle(cell);
            blasts.push(Blast {
                source: Source::Anchor,
                center,
                bounds: None,
                power: ANCHOR_POWER,
                own: false,
            });
        }
    }
    blasts.retain(|b| {
        near(
            b.center,
            if matches!(b.source, Source::Cart(_)) {
                BOW
            } else {
                HANDS
            },
        )
    });

    let difficulty = crate::client::tracking::difficulty();
    let most = |b: &Blast| {
        combat::explosion(
            b.power,
            b.center,
            me.body.feet,
            1.0,
            &me.defense,
            difficulty,
        )
    };

    let mut state = STATE.lock().unwrap();
    for b in &mut blasts {
        let cell = BlockPos::new(
            b.center[0].floor() as i32,
            b.center[1].floor() as i32,
            b.center[2].floor() as i32,
        );
        b.own = state
            .used
            .iter()
            .any(|&(c, at)| c == cell && now - at < MINE);
    }
    blasts.sort_by(|a, b| a.own.cmp(&b.own).then(most(b).total_cmp(&most(a))));
    blasts.truncate(MOST);

    let flights = track(&mut state.arrows, &arrows, now);
    let shots = match &w {
        Some(w) => flights.iter().filter_map(|a| shot(w, me, a, lag)).collect(),
        None => Vec::new(),
    };
    Threats {
        blasts,
        shots,
        dives,
        defense: me.defense,
        difficulty,
        lag,
    }
}

fn track(known: &mut Vec<Arrow>, seen: &[(i32, [f64; 3])], now: i64) -> Vec<Arrow> {
    if seen.is_empty() {
        known.clear();
        return Vec::new();
    }
    let velocities = crate::client::tracking::velocities().lock().unwrap();
    let flights: Vec<Arrow> = seen
        .iter()
        .map(|&(id, named)| {
            let packet = velocities.get(&id).copied();
            let mut a = match known.iter().find(|a| a.id == id && now - a.at == 1) {
                Some(old) => {
                    let (pos, vel) = ARROW.step(old.pos, old.vel);
                    Arrow {
                        pos: if named == old.named { pos } else { named },
                        vel,
                        named,
                        at: now,
                        ..*old
                    }
                }
                None => Arrow {
                    id,
                    named,
                    seq: None,
                    pos: named,
                    vel: [0.0; 3],
                    at: now,
                },
            };
            if let Some((vel, seq)) = packet
                && a.seq != Some(seq)
            {
                a.vel = vel;
                a.seq = Some(seq);
            }
            a
        })
        .collect();
    known.clone_from(&flights);
    flights
}

fn shot(w: &World, me: &Me, arrow: &Arrow, lag: usize) -> Option<Shot> {
    let speed = distance(arrow.vel, [0.0; 3]);
    let reach = speed * (lag + AHEAD) as f64 + HANDS;
    if speed < SPENT || distance(arrow.pos, me.body.feet) > reach {
        return None;
    }
    let at = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    let mut path = vec![arrow.pos];
    for (_, from, to) in ARROW.segments(arrow.pos, arrow.vel).take(lag + AHEAD) {
        if !combat::clear(&w.chunks, at(from), at(to)) {
            break;
        }
        path.push(to);
    }
    let raw = (speed * ARROW_DAMAGE).ceil() as f32;
    let worn = combat::after_armor(raw, me.defense.armor, me.defense.toughness);
    Some(Shot {
        path,
        damage: combat::after_magic(worn, me.defense.resistance, 0.0),
    })
}

impl Kinds {
    fn admits(self, b: &Blast) -> bool {
        (self.own || !b.own)
            && match b.source {
                Source::Cart(_) => self.carts,
                Source::Crystal => self.crystals,
                Source::Anchor => self.anchors,
            }
    }
}

impl Threats {
    pub fn quiet(&self, kinds: Kinds) -> bool {
        !(kinds.arrows && !self.shots.is_empty())
            && !(kinds.dives && self.dives.is_some())
            && !self.blasts.iter().any(|b| kinds.admits(b))
    }

    fn dives(&self, kinds: Kinds) -> Option<&Dives> {
        self.dives.as_deref().filter(|_| kinds.dives)
    }

    pub fn dive(&self, kinds: Kinds, path: &[Box3], min: f32) -> Option<Strike> {
        self.dives(kinds)?
            .strikes(path, RAISE)
            .filter(|s| s.share >= min)
            .min_by_key(|s| s.first)
    }

    pub fn blasts(&self, kinds: Kinds) -> impl Iterator<Item = &Blast> {
        self.blasts.iter().filter(move |b| kinds.admits(b))
    }

    pub fn deals(&self, w: &World, blast: &Blast, body: &Box3) -> f32 {
        let feet = [
            (body.0[0] + body.1[0]) * 0.5,
            body.0[1],
            (body.0[2] + body.1[2]) * 0.5,
        ];
        if combat::blast(blast.power, distance(feet, blast.center), 1.0) <= 0.0 {
            return 0.0;
        }
        let seen = cover(w, blast, body);
        combat::explosion(
            blast.power,
            blast.center,
            feet,
            seen,
            &self.defense,
            self.difficulty,
        )
    }

    pub fn expected(&self, w: &World, kinds: Kinds, path: &[Box3], arrow: f32) -> f32 {
        let Some(last) = path.last() else {
            return 0.0;
        };
        let at = |tick: usize| path.get(tick).unwrap_or(last);
        let blast = self
            .blasts(kinds)
            .map(|b| {
                WHEN.iter()
                    .map(|&(tick, share)| self.deals(w, b, at(tick)) * share)
                    .sum::<f32>()
            })
            .fold(0.0, f32::max);
        let dive = self.dives(kinds).map_or(0.0, |d| {
            d.strikes(path, AHEAD).map(|s| s.share).fold(0.0, f32::max)
        });
        blast.max(dive)
            + self
                .landing(kinds, at)
                .map(|s| s.damage.max(arrow))
                .sum::<f32>()
    }

    fn landing<'a>(
        &'a self,
        kinds: Kinds,
        at: impl Fn(usize) -> &'a Box3,
    ) -> impl Iterator<Item = &'a Shot> {
        self.shots
            .iter()
            .filter(move |s| kinds.arrows && self.lands(s, &at))
    }

    fn lands<'a>(&self, s: &Shot, at: &impl Fn(usize) -> &'a Box3) -> bool {
        s.path
            .windows(2)
            .enumerate()
            .skip(self.lag.saturating_sub(1))
            .any(|(i, step)| {
                let &(min, max) = at((i + 1).saturating_sub(self.lag));
                let far = distance(step[0], step[1]);
                let dir = std::array::from_fn(|k| (step[1][k] - step[0][k]) / far.max(1.0e-9));
                ray_entry(
                    step[0],
                    dir,
                    far,
                    min.map(|v| v - HIT_GROW),
                    max.map(|v| v + HIT_GROW),
                )
                .is_some()
            })
    }

    pub fn worst(&self, w: &World, kinds: Kinds, body: &Box3, min: f32) -> Option<[f64; 3]> {
        if let Some(s) = self.landing(kinds, |_| body).find(|s| s.damage >= min) {
            return Some(s.path[0]);
        }
        self.blasts(kinds)
            .map(|b| (b.center, self.deals(w, b, body)))
            .filter(|&(_, damage)| damage >= min)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(center, _)| center)
    }
}

fn cover(w: &World, blast: &Blast, body: &Box3) -> f32 {
    const UP: [f64; 3] = [0.1, 0.5, 0.9];
    let (x, z) = ((body.0[0] + body.1[0]) * 0.5, (body.0[2] + body.1[2]) * 0.5);
    let seen = UP
        .iter()
        .filter(|&&up| {
            let to = [x, body.0[1] + (body.1[1] - body.0[1]) * up, z];
            let mut from = blast.center;
            if matches!(blast.source, Source::Anchor) {
                let d: [f64; 3] = std::array::from_fn(|i| to[i] - from[i]);
                let long = d.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
                if long <= 0.51 {
                    return true;
                }
                from = std::array::from_fn(|i| from[i] + d[i] * 0.51 / long);
            }
            combat::clear(
                &w.chunks,
                Vec3::new(from[0], from[1], from[2]),
                Vec3::new(to[0], to[1], to[2]),
            )
        })
        .count();
    seen as f32 / UP.len() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_likelihoods_add_up() {
        assert!((WHEN.iter().map(|w| w.1).sum::<f32>() - 1.0).abs() < 1.0e-6);
        assert!(WHEN.iter().all(|w| w.0 <= AHEAD));
    }

    #[test]
    fn an_arrow_flies_on_between_updates() {
        let old = Arrow {
            id: 1,
            named: [0.0; 3],
            seq: None,
            pos: [0.0; 3],
            vel: [1.0, 0.0, 0.0],
            at: 9,
        };
        let mut known = vec![old];
        let now = track(&mut known, &[(1, [0.0; 3])], 10);
        assert_eq!(now[0].pos, [1.0, 0.0, 0.0]);
        let now = track(&mut known, &[(1, [5.0, 0.0, 0.0])], 11);
        assert_eq!(now[0].pos, [5.0, 0.0, 0.0]);
    }

    const EYE: f64 = 1.62;

    fn stands(x: f64, y: f64) -> Box3 {
        ([x - 0.3, y, -0.3], [x + 0.3, y + 1.8, 0.3])
    }

    fn fall(x: f64, top: f64, mut v: f64) -> Vec<Box3> {
        let mut y = top;
        let mut out = vec![stands(x, y)];
        while y > 0.0 {
            v = (v - 0.08) * 0.98;
            y = (y + v).max(0.0);
            out.push(stands(x, y));
        }
        out.extend([stands(x, 0.0); 3]);
        out
    }

    fn dive_of(boxes: &[Box3], speed: f64, stale: usize, fallen: f64) -> Dive {
        let (feet, fallen) = airborne(boxes, speed, stale, fallen);
        Dive {
            id: 7,
            feet,
            fallen,
            eye: EYE,
            mace: Mace::default(),
            axe: false,
        }
    }

    fn raw(fallen: f64) -> f32 {
        combat::smash_hit(MACE, 1.0, true, fallen, 0)
    }

    #[test]
    fn a_fall_ends_the_tick_before_it_lands() {
        let boxes = fall(0.0, 20.0, 0.0);
        let (feet, fallen) = airborne(&boxes, 0.0, 0, 0.0);
        assert_eq!(fallen, 0.0);
        let last = feet.last().unwrap()[1];
        assert!(last > 0.0 && last < 2.0, "{last}");
        let (feet, _) = airborne(
            &[stands(0.0, 0.4), stands(0.0, 0.0), stands(0.0, 0.0)],
            -1.5,
            0,
            18.0,
        );
        assert_eq!(feet.len(), 1);
    }

    #[test]
    fn a_dive_seen_every_second_tick_is_met_on_time() {
        let truth = fall(0.0, 20.0, 0.0);
        let me = [stands(0.0, 0.0)];
        let whole = dive_of(&truth, 0.0, 0, 0.0)
            .strike(0, &me, usize::MAX, raw)
            .unwrap();
        for now in 6..whole.first {
            let sent = now / 2 * 2;
            let y = |t: usize| truth[t].0[1];
            let speed = y(sent) - y(sent - 1);
            let boxes = fall(0.0, y(sent), speed);
            let seen = dive_of(&boxes, speed, now - sent, 20.0 - y(sent));
            let hit = seen.strike(0, &me, usize::MAX, raw).unwrap();
            assert!(
                (now + hit.first).abs_diff(whole.first) <= 1,
                "tick {now}: {} for {}",
                now + hit.first,
                whole.first
            );
            assert!(
                (hit.damage - whole.damage).abs() < 0.5,
                "tick {now}: {} for {}",
                hit.damage,
                whole.damage
            );
        }
    }

    #[test]
    fn the_ping_comes_off_a_dive() {
        let boxes = fall(0.0, 20.0, 0.0);
        let me = [stands(0.0, 0.0)];
        let d = dive_of(&boxes, 0.0, 0, 0.0);
        let near = d.strike(0, &me, usize::MAX, raw).unwrap();
        let far = d.strike(5, &me, usize::MAX, raw).unwrap();
        assert_eq!(far.first + 5, near.first);
        assert_eq!(d.strike(60, &me, usize::MAX, raw), None);
    }

    #[test]
    fn a_dive_is_not_due_early() {
        let me = [stands(0.0, 0.0)];
        let high = dive_of(&fall(0.0, 40.0, 0.0), 0.0, 0, 0.0);
        assert_eq!(high.strike(0, &me, RAISE, raw), None);
        let low = dive_of(&fall(0.0, 8.0, -1.0), -1.0, 0, 12.0);
        assert!(
            low.strike(0, &me, RAISE, raw)
                .is_some_and(|s| s.first <= RAISE)
        );
    }

    #[test]
    fn walking_away_from_a_dive_pays_off() {
        let d = dive_of(&fall(0.0, 20.0, 0.0), 0.0, 0, 0.0);
        let share = |x: f64| {
            d.strike(0, &[stands(x, 0.0)], usize::MAX, raw)
                .map_or(0.0, |s| s.share)
        };
        assert!(share(0.0) > share(4.5));
        assert!(share(4.5) > share(5.5));
        assert!(share(5.5) > 0.0);
        assert_eq!(share(20.0), 0.0);
    }

    #[test]
    fn a_jump_is_no_dive() {
        let mut y = 0.0;
        let mut v = 0.42;
        let mut boxes = vec![stands(0.0, 0.0)];
        for _ in 0..12 {
            y = f64::max(y + v, 0.0);
            v = (v - 0.08) * 0.98;
            boxes.push(stands(0.0, y));
        }
        let d = dive_of(&boxes, 0.42, 0, 0.0);
        assert_eq!(d.strike(0, &[stands(1.0, 0.0)], usize::MAX, raw), None);
    }
}
