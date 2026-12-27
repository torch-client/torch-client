use std::sync::{Arc, Mutex};

use azalea::Client;
use azalea::block::BlockState;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::InGround;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::{BlockKind, EntityKind};
use azalea_world::World;

use super::auto_anchor::{cells_around, middle};
use super::crystal_aura::{Body, Me};
use super::outline::Box3;
use super::sent::{distance, ray_entry};
use crate::session::SharedMutex;
use crate::util::combat::{
    self, ANCHOR_POWER, CRYSTAL_POWER, Defense, TNT_MINECART_MAX_POWER, TNT_MINECART_POWER,
};
use crate::util::projectile::ARROW;

pub(super) const AHEAD: usize = 16;
const WHEN: [(usize, f32); 4] = [(3, 0.2), (7, 0.35), (11, 0.25), (AHEAD, 0.2)];
const HANDS: f64 = 6.0;
const BOW: f64 = 32.0;
const ANCHORS: f64 = 7.0;
const MOST: usize = 4;
const MINE: i64 = 60;
const HIT_GROW: f64 = 0.6;
const ARROW_DAMAGE: f64 = 2.0;
const SPENT: f64 = 0.3;

#[derive(Clone, Copy)]
pub(super) struct Kinds {
    pub carts: bool,
    pub crystals: bool,
    pub anchors: bool,
    pub arrows: bool,
    pub own: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Source {
    Cart(AzEntity),
    Crystal,
    Anchor,
}

#[derive(Clone, Copy)]
pub(super) struct Blast {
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

pub(super) struct Threats {
    blasts: Vec<Blast>,
    shots: Vec<Shot>,
    defense: Defense,
    difficulty: u8,
    lag: usize,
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

pub(crate) fn note_use(hit: &BlockHitResult) {
    if !super::auto_dodge::enabled() && !super::auto_shield::enabled() {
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

pub(super) fn now(bot: &Client, shared: &SharedMutex) -> Option<Arc<Threats>> {
    let now = crate::client::tracking::client_ticks();
    if let Some((at, threats)) = &STATE.lock().unwrap().read
        && *at == now
    {
        return Some(threats.clone());
    }
    let me = Me::read(bot, shared).filter(|me| !me.invulnerable)?;
    let threats = Arc::new(read(bot, &me, now));
    STATE.lock().unwrap().read = Some((now, threats.clone()));
    Some(threats)
}

fn read(bot: &Client, me: &Me, now: i64) -> Threats {
    use crate::renderer::dimension::{Dimension, current};

    let lag = super::auto_web::ping_ticks(bot) as usize;
    let mut foes: Vec<[f64; 3]> = Vec::new();
    let mut blasts: Vec<Blast> = Vec::new();
    let mut arrows: Vec<(i32, [f64; 3])> = Vec::new();
    super::nearby::each(bot, |e| {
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
        !(kinds.arrows && !self.shots.is_empty()) && !self.blasts.iter().any(|b| kinds.admits(b))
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
        blast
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
}
