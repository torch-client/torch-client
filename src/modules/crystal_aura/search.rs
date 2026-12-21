use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::PlayerAbsorption;
use azalea_core::direction::Direction;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, EntityKind};
use azalea_world::World;

use super::Me;
use crate::modules::place::{self, Click, Want};
use crate::modules::sent::{Look, box_distance, distance, outline_trace, ray_entry, view_vector};
use crate::play::placement::replaceable;
use crate::util::combat::{self, Defense, seen_percent, seen_percent_on_new_block};

const FACE_MIN: f32 = 1.5;

#[derive(Clone, Copy)]
pub(in crate::modules) struct Body {
    pub feet: [f64; 3],
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Body {
    pub fn of(b: &azalea_core::aabb::Aabb) -> Body {
        let (min, max) = ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]);
        Body {
            feet: [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5],
            min,
            max,
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Target {
    pub id: i32,
    pub on_ground: bool,
    body: Body,
    defense: Defense,
    min: f32,
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Crystal {
    pub id: i32,
    pub entity: AzEntity,
    pub body: Body,
}

impl Crystal {
    pub fn cell(&self) -> BlockPos {
        let f = self.body.feet;
        BlockPos::new(
            f[0].floor() as i32,
            f[1].floor() as i32,
            f[2].floor() as i32,
        )
    }
}

#[derive(Clone, Copy)]
pub(in crate::modules) struct Rules {
    pub power: f32,
    pub self_power: f32,
    pub target_range: f64,
    pub min_damage: f32,
    pub max_self: f32,
    pub anti_suicide: bool,
    pub face: Option<(f32, f32)>,
    pub difficulty: u8,
}

pub(in crate::modules) fn difficulty(ignore_peaceful: bool) -> u8 {
    match crate::client::tracking::difficulty() {
        0 if ignore_peaceful => 2,
        d => d,
    }
}

pub(in crate::modules) enum Why {
    Peaceful,
    Weak(f32),
    Risky(f32),
}

impl Why {
    pub fn line(&self, name: &str, rules: &Rules) -> String {
        match *self {
            Why::Peaceful => crate::lang::trf!("modmsg.blast.peaceful", name),
            Why::Weak(d) => {
                crate::lang::trf!(
                    "modmsg.blast.weak",
                    name,
                    format!("{d:.1}"),
                    rules.min_damage
                )
            }
            Why::Risky(d) if d > rules.max_self => {
                crate::lang::trf!(
                    "modmsg.blast.risky",
                    name,
                    format!("{d:.1}"),
                    rules.max_self
                )
            }
            Why::Risky(_) => crate::lang::trf!("modmsg.blast.suicide", name),
        }
    }
}

pub(in crate::modules) enum NoBase {
    None,
    Blocked,
    Hidden,
    Blast(Why),
}

enum Miss {
    NotBase,
    Blocked,
    Hidden,
}

const WHY_SPOTS: usize = 12;

const CELL_WEIGHS: usize = 24;

#[derive(Clone)]
pub(in crate::modules) struct Scene {
    pub targets: Vec<Target>,
    pub crystals: Vec<Crystal>,
    boxes: Vec<Obstacle>,
}

#[derive(Clone, Copy)]
struct Obstacle {
    id: i32,
    min: [f64; 3],
    max: [f64; 3],
    solid: bool,
}

impl Scene {
    pub fn gather(bot: &azalea::Client, me: &Me, rules: &Rules, reach: f64) -> Scene {
        let mut targets = Vec::new();
        let mut crystals = Vec::new();
        let mut boxes = Vec::new();
        let near = reach + 4.0;
        crate::modules::nearby::each(bot, |e| {
            let body = Body::of(&e.physics.bounding_box);
            let from_eye = box_distance(me.eye, body.min, body.max);
            if from_eye <= near {
                let solid = !matches!(
                    e.kind,
                    EntityKind::Item
                        | EntityKind::ExperienceOrb
                        | EntityKind::Arrow
                        | EntityKind::SpectralArrow
                );
                boxes.push(Obstacle {
                    id: e.id,
                    min: body.min,
                    max: body.max,
                    solid,
                });
            }
            if e.kind == EntityKind::EndCrystal {
                if from_eye <= near {
                    crystals.push(Crystal {
                        id: e.id,
                        entity: e.entity,
                        body,
                    });
                }
                return;
            }
            let Some(health) = e.health.filter(|&h| h > 0.0) else {
                return;
            };
            if !crate::modules::entities::kind_enabled(e.kind)
                || distance(body.feet, me.body.feet) > rules.target_range
                || e.protected()
            {
                return;
            }
            let absorption = e
                .world
                .get::<PlayerAbsorption>(e.entity)
                .map_or(0.0, |a| a.0);
            targets.push((e.id, body, e.physics.on_ground(), health + absorption));
        });

        let equipment = crate::client::tracking::equipment().lock().unwrap();
        let targets = targets
            .into_iter()
            .map(|(id, body, on_ground, health)| {
                let worn = equipment.get(&id).map(|e| e.worn).unwrap_or_default();
                let face = rules.face.is_some_and(|(at_health, at_durability)| {
                    health <= at_health
                        || worn
                            .iter()
                            .any(|w| w.present && w.durability * 100.0 <= at_durability)
                });
                Target {
                    id,
                    on_ground,
                    body,
                    defense: Defense::of(&worn, None),
                    min: if face {
                        rules.min_damage.min(FACE_MIN)
                    } else {
                        rules.min_damage
                    },
                }
            })
            .collect();
        Scene {
            targets,
            crystals,
            boxes,
        }
    }

    pub fn weigh(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        center: [f64; 3],
        gone: Option<BlockPos>,
        beat: f32,
    ) -> Option<f32> {
        self.weigh_seen(me, rules, center, beat, |body| {
            seen_percent(&w.chunks, center, body.min, body.max, gone)
        })
    }

    pub fn weigh_shielded(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        center: [f64; 3],
        added: BlockPos,
        beat: f32,
    ) -> Option<f32> {
        self.weigh_seen(me, rules, center, beat, |body| {
            combat::seen_percent_with(&w.chunks, center, body.min, body.max, added)
        })
    }

    fn weigh_seen(
        &self,
        me: &Me,
        rules: &Rules,
        center: [f64; 3],
        beat: f32,
        seen: impl Fn(&Body) -> f32,
    ) -> Option<f32> {
        let hurt = |power: f32, body: &Body, def: &Defense, exposure: f32| {
            combat::explosion(power, center, body.feet, exposure, def, rules.difficulty)
        };
        let own = |exposure: f32| me.blast(rules, center, exposure);
        let safe = |d: f32| me.safe(rules, d);
        if !safe(own(1.0)) && !safe(own(seen(&me.body))) {
            return None;
        }
        let mut best: Option<f32> = None;
        for t in &self.targets {
            let bound = hurt(rules.power, &t.body, &t.defense, 1.0);
            if bound < t.min || bound <= beat || best.is_some_and(|b| bound <= b) {
                continue;
            }
            let d = hurt(rules.power, &t.body, &t.defense, seen(&t.body));
            if d >= t.min && d > beat && best.is_none_or(|b| d > b) {
                best = Some(d);
            }
        }
        best
    }

    pub fn bound(&self, rules: &Rules, center: [f64; 3]) -> f32 {
        self.targets
            .iter()
            .filter_map(|t| {
                let d = combat::explosion(
                    rules.power,
                    center,
                    t.body.feet,
                    1.0,
                    &t.defense,
                    rules.difficulty,
                );
                (d >= t.min).then_some(d)
            })
            .fold(0.0, f32::max)
    }

    pub fn why(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        mut spots: Vec<([f64; 3], Option<BlockPos>)>,
    ) -> Option<Why> {
        if rules.difficulty == 0 {
            return Some(Why::Peaceful);
        }
        let deals = |t: &Target, center: [f64; 3], exposure: f32| {
            combat::explosion(
                rules.power,
                center,
                t.body.feet,
                exposure,
                &t.defense,
                rules.difficulty,
            )
        };
        let bound = |c: [f64; 3]| {
            self.targets
                .iter()
                .map(|t| deals(t, c, 1.0))
                .fold(0.0, f32::max)
        };
        spots.sort_by(|a, b| bound(b.0).total_cmp(&bound(a.0)));
        let (mut most, mut least): (Option<f32>, Option<f32>) = (None, None);
        for (center, gone) in spots.into_iter().take(WHY_SPOTS) {
            let seen = |body: &Body| seen_percent(&w.chunks, center, body.min, body.max, gone);
            let mut enough = false;
            for t in &self.targets {
                let d = deals(t, center, seen(&t.body));
                most = Some(most.map_or(d, |m| m.max(d)));
                enough |= d >= t.min;
            }
            if enough {
                let own = me.blast(rules, center, seen(&me.body));
                least = Some(least.map_or(own, |l| l.min(own)));
            }
        }
        match least {
            Some(own) if me.safe(rules, own) => None,
            Some(own) => Some(Why::Risky(own)),
            None => most.map(Why::Weak),
        }
    }

    pub fn moved(&self, to: impl Fn(i32, &Body) -> Body) -> Scene {
        let mut scene = self.clone();
        for t in &mut scene.targets {
            t.body = to(t.id, &t.body);
        }
        scene
    }

    pub fn bodies(&self) -> impl Iterator<Item = (i32, Body, bool)> + '_ {
        self.targets.iter().map(|t| (t.id, t.body, t.on_ground))
    }

    pub fn feet(&self) -> impl Iterator<Item = [f64; 3]> + '_ {
        self.targets.iter().map(|t| t.body.feet)
    }

    pub fn keep_within(&mut self, at: [f64; 3], range: f64) {
        self.targets.retain(|t| distance(t.body.feet, at) <= range);
    }

    pub fn occupied(&self, me: &Me, cell: BlockPos) -> bool {
        let lo = [f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)];
        let hits =
            |min: [f64; 3], max: [f64; 3]| (0..3).all(|i| lo[i] < max[i] && lo[i] + 1.0 > min[i]);
        hits(me.body.min, me.body.max) || self.boxes.iter().any(|o| o.solid && hits(o.min, o.max))
    }

    pub fn first_entity(
        &self,
        from: [f64; 3],
        dir: [f64; 3],
        len: f64,
        grow: f64,
        skip: Option<i32>,
    ) -> Option<f64> {
        self.boxes
            .iter()
            .filter(|o| o.solid && Some(o.id) != skip)
            .filter_map(|o| {
                ray_entry(
                    from,
                    dir,
                    len,
                    o.min.map(|v| v - grow),
                    o.max.map(|v| v + grow),
                )
            })
            .min_by(f64::total_cmp)
    }

    pub fn best_crystal(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        reach: f64,
        walls: bool,
        skip: impl Fn(i32) -> bool,
    ) -> Option<(Crystal, Option<[f64; 3]>)> {
        let mut best: Option<(f32, Crystal, Option<[f64; 3]>)> = None;
        for c in &self.crystals {
            if skip(c.id) || box_distance(me.eye, c.body.min, c.body.max) > reach {
                continue;
            }
            let inside = (0..3).all(|i| me.eye[i] >= c.body.min[i] && me.eye[i] <= c.body.max[i]);
            let aim = if inside {
                None
            } else {
                match aim_in_reach(me.eye, c.body.min, c.body.max, reach) {
                    Some(p) => Some(p),
                    None => continue,
                }
            };
            if !walls && aim.is_some_and(|p| blocked(w, me.eye, p)) {
                continue;
            }
            let beat = best.as_ref().map_or(0.0, |b| b.0);
            if let Some(d) = self.weigh(w, me, rules, c.body.feet, None, beat) {
                best = Some((d, *c, aim));
            }
        }
        best.map(|(_, c, aim)| (c, aim))
    }

    pub fn best_base(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        reach: f64,
        walls: bool,
        break_reach: Option<f64>,
        gone: impl Fn(i32) -> bool,
    ) -> Option<(BlockPos, [f64; 3], f32)> {
        let mut best: Option<(BlockPos, [f64; 3], f32)> = None;
        for (base, top) in bases(me.eye, reach) {
            let Ok(aim) = self.base_at(w, me, base, top, reach, walls, break_reach, &gone) else {
                continue;
            };
            let beat = best.as_ref().map_or(0.0, |b| b.2);
            if let Some(d) = self.weigh(w, me, rules, top, None, beat) {
                best = Some((base, aim, d));
            }
        }
        best
    }

    #[allow(clippy::too_many_arguments)]
    pub fn best_cell(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        reach: f64,
        walls: bool,
        break_reach: Option<f64>,
        gone: impl Fn(i32) -> bool,
        obsidian: &ItemStack,
        kept: Option<BlockPos>,
    ) -> Option<(BlockPos, Vec<Click>)> {
        let mut open: Vec<(f32, BlockPos, [f64; 3])> = bases(me.eye, reach)
            .filter(|&(cell, _)| {
                w.get_block_state(cell)
                    .is_some_and(|s| replaceable(s, BlockKind::Obsidian) == Some(true))
                    && w.get_block_state(cell.up(1)).is_some_and(|s| s.is_air())
            })
            .filter_map(|(cell, top)| {
                let bound = self.bound(rules, top);
                (bound > 0.0).then_some((bound, cell, top))
            })
            .collect();
        open.sort_by(|a, b| b.0.total_cmp(&a.0));
        let kept = kept.and_then(|k| open.iter().position(|o| o.1 == k));
        if let Some(i) = kept {
            open[..=i].rotate_right(1);
        }
        let mut best: Option<(f32, BlockPos, Vec<Click>)> = None;
        let mut weighed = 0;
        for (i, &(bound, cell, top)) in open.iter().enumerate() {
            let beat = best.as_ref().map_or(0.0, |b| b.0);
            if weighed >= CELL_WEIGHS || bound <= beat {
                break;
            }
            if self.occupied(me, cell)
                || self.obstructed(me, cell, &gone)
                || break_reach.is_some_and(|hit| !can_hit(me.eye, crystal_box(cell), hit))
                || !(walls || clear_to(w, me.eye, cell, reach))
            {
                continue;
            }
            let clicks = place::candidates(
                w,
                me.eye,
                reach,
                obsidian,
                &Want { cell, state: None },
                !walls,
            );
            if clicks.is_empty() {
                continue;
            }
            weighed += 1;
            let seen = |body: &Body| seen_percent_on_new_block(&w.chunks, top, body.min, body.max);
            let Some(d) = self.weigh_seen(me, rules, top, beat, seen) else {
                continue;
            };
            best = Some((d, cell, clicks));
            if i == 0 && kept.is_some() {
                break;
            }
        }
        best.map(|(_, cell, clicks)| (cell, clicks))
    }

    pub fn no_base(
        &self,
        w: &World,
        me: &Me,
        rules: &Rules,
        reach: f64,
        walls: bool,
        break_reach: Option<f64>,
        gone: impl Fn(i32) -> bool,
    ) -> Option<NoBase> {
        let (mut spots, mut blocked, mut hidden) = (Vec::new(), false, false);
        for (base, top) in bases(me.eye, reach) {
            match self.base_at(w, me, base, top, reach, walls, break_reach, &gone) {
                Ok(_) => spots.push((top, None)),
                Err(Miss::NotBase) => {}
                Err(Miss::Blocked) => blocked = true,
                Err(Miss::Hidden) => hidden = true,
            }
        }
        if !spots.is_empty() {
            self.why(w, me, rules, spots).map(NoBase::Blast)
        } else if hidden {
            Some(NoBase::Hidden)
        } else if blocked {
            Some(NoBase::Blocked)
        } else {
            Some(NoBase::None)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn base_at(
        &self,
        w: &World,
        me: &Me,
        base: BlockPos,
        top: [f64; 3],
        reach: f64,
        walls: bool,
        break_reach: Option<f64>,
        gone: &impl Fn(i32) -> bool,
    ) -> Result<[f64; 3], Miss> {
        let based = w.get_block_state(base).is_some_and(|s| {
            matches!(BlockKind::from(s), BlockKind::Obsidian | BlockKind::Bedrock)
        });
        if !based || !w.get_block_state(base.up(1)).is_some_and(|s| s.is_air()) {
            return Err(Miss::NotBase);
        }
        if self.obstructed(me, base, gone) {
            return Err(Miss::Blocked);
        }
        if let Some(hit) = break_reach
            && !can_hit(me.eye, crystal_box(base), hit)
        {
            return Err(Miss::Hidden);
        }
        let aim = if walls {
            Some(top)
        } else {
            face_point(w, me.eye, base, reach)
        };
        aim.ok_or(Miss::Hidden)
    }

    fn obstructed(&self, me: &Me, base: BlockPos, gone: &impl Fn(i32) -> bool) -> bool {
        let lo = [base.x as f64, base.y as f64 + 1.0, base.z as f64];
        let hi = [lo[0] + 1.0, lo[1] + 2.0, lo[2] + 1.0];
        let hits = |min: [f64; 3], max: [f64; 3]| (0..3).all(|i| lo[i] < max[i] && hi[i] > min[i]);
        hits(me.body.min, me.body.max)
            || self.boxes.iter().any(|o| hits(o.min, o.max) && !gone(o.id))
    }
}

fn bases(eye: [f64; 3], reach: f64) -> impl Iterator<Item = (BlockPos, [f64; 3])> {
    let r = reach.ceil() as i32 + 1;
    let at = eye.map(|v| v.floor() as i32);
    (-r..=r)
        .flat_map(move |dx| {
            (-r..=r).flat_map(move |dy| {
                (-r..=r).map(move |dz| BlockPos::new(at[0] + dx, at[1] + dy, at[2] + dz))
            })
        })
        .map(|base| {
            (
                base,
                [
                    f64::from(base.x) + 0.5,
                    f64::from(base.y) + 1.0,
                    f64::from(base.z) + 0.5,
                ],
            )
        })
        .filter(move |&(_, top)| distance(eye, top) <= reach)
}

pub(in crate::modules) fn click_on(
    w: &World,
    eye: [f64; 3],
    look: Look,
    base: BlockPos,
    reach: f64,
) -> Option<BlockHitResult> {
    look_hit(w, eye, look, reach).filter(|hit| hit.block_pos == base)
}

pub(super) fn look_hit(w: &World, eye: [f64; 3], look: Look, reach: f64) -> Option<BlockHitResult> {
    let d = view_vector(look);
    let to = [
        eye[0] + d[0] * reach,
        eye[1] + d[1] * reach,
        eye[2] + d[2] * reach,
    ];
    let hit = outline_trace(w, eye, to);
    (!hit.miss && distance(eye, [hit.location.x, hit.location.y, hit.location.z]) <= reach)
        .then_some(hit)
}

pub(crate) fn sees_box(
    w: &World,
    eye: [f64; 3],
    look: Look,
    reach: f64,
    min: [f64; 3],
    max: [f64; 3],
) -> bool {
    let d = view_vector(look);
    let Some(t) = ray_entry(eye, d, reach, min, max) else {
        return false;
    };
    t <= 0.0
        || !blocked(
            w,
            eye,
            [eye[0] + d[0] * t, eye[1] + d[1] * t, eye[2] + d[2] * t],
        )
}

pub(super) fn top_click(base: BlockPos) -> BlockHitResult {
    BlockHitResult {
        location: Vec3::new(
            base.x as f64 + 0.5,
            base.y as f64 + 1.0,
            base.z as f64 + 0.5,
        ),
        miss: false,
        direction: Direction::Up,
        block_pos: base,
        inside: false,
        world_border: false,
    }
}

pub(in crate::modules) fn face_point(
    w: &World,
    eye: [f64; 3],
    base: BlockPos,
    reach: f64,
) -> Option<[f64; 3]> {
    face_aims(base).into_iter().find(|&p| {
        let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
        let to = [
            eye[0] + d[0] * 1.2,
            eye[1] + d[1] * 1.2,
            eye[2] + d[2] * 1.2,
        ];
        let hit = outline_trace(w, eye, to);
        !hit.miss
            && hit.block_pos == base
            && distance(eye, [hit.location.x, hit.location.y, hit.location.z]) <= reach
    })
}

fn face_aims(base: BlockPos) -> [[f64; 3]; 2] {
    let (x, y, z) = (base.x as f64 + 0.5, base.y as f64, base.z as f64 + 0.5);
    [[x, y + 0.95, z], [x, y + 0.5, z]]
}

fn clear_to(w: &World, eye: [f64; 3], cell: BlockPos, reach: f64) -> bool {
    face_aims(cell).into_iter().any(|p| {
        let hit = outline_trace(w, eye, p);
        distance(eye, p) <= reach && (hit.miss || hit.block_pos == cell)
    })
}

fn crystal_box(base: BlockPos) -> ([f64; 3], [f64; 3]) {
    let (x, y, z) = (
        base.x as f64 + 0.5,
        base.y as f64 + 1.0,
        base.z as f64 + 0.5,
    );
    ([x - 1.0, y, z - 1.0], [x + 1.0, y + 2.0, z + 1.0])
}

fn can_hit(eye: [f64; 3], (min, max): ([f64; 3], [f64; 3]), reach: f64) -> bool {
    (0..3).all(|i| eye[i] >= min[i] && eye[i] <= max[i])
        || aim_in_reach(eye, min, max, reach).is_some()
}

const AIM_DEPTHS: [f64; 3] = [0.5, 0.25, 0.1];
const AIM_SLACK: f64 = 0.05;

pub(crate) fn aim_in_reach(
    eye: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    reach: f64,
) -> Option<[f64; 3]> {
    AIM_DEPTHS
        .iter()
        .map(|&depth| aim_into(eye, min, max, depth))
        .find(|p| {
            let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            let dir = [d[0] / len, d[1] / len, d[2] / len];
            ray_entry(eye, dir, reach, min, max).is_some_and(|t| t <= reach - AIM_SLACK)
        })
}

fn aim_into(eye: [f64; 3], min: [f64; 3], max: [f64; 3], depth: f64) -> [f64; 3] {
    let core = [
        (min[0] + max[0]) * 0.5,
        min[1] + (max[1] - min[1]) * 0.4,
        (min[2] + max[2]) * 0.5,
    ];
    std::array::from_fn(|i| {
        let near = eye[i].clamp(min[i], max[i]);
        near + (core[i] - near) * depth
    })
}

fn blocked(w: &World, eye: [f64; 3], to: [f64; 3]) -> bool {
    !outline_trace(w, eye, to).miss
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_aim_point_is_inside_the_box() {
        let (min, max) = ([0.0, 65.0, 0.0], [2.0, 67.0, 2.0]);
        let p = aim_in_reach([5.0, 70.0, 1.0], min, max, 8.0).unwrap();
        assert!((0..3).all(|i| p[i] > min[i] && p[i] < max[i]), "{p:?}");
    }

    #[test]
    fn a_box_in_reach_only_at_its_edge_is_aimed_shallow_or_skipped() {
        let (min, max) = ([0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        assert!(aim_in_reach([5.0, 1.0, 1.0], min, max, 3.0).is_none());
        let eye = [4.68, 3.0, 1.0];
        let p = aim_in_reach(eye, min, max, 3.0).unwrap();
        assert!(p != aim_into(eye, min, max, 0.5), "{p:?}");
    }
}
