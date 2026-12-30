use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::ecs::prelude::{Commands, Entity, Query, With};
use azalea::entity::{EntityKindComponent, LocalEntity, Physics, Position};
use azalea::interact::pick::HitResultComponent;
use azalea_core::aabb::Aabb;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::hit_result::{BlockHitResult, HitResult};
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::{BlockKind, EntityKind};

use super::crystal_aura::crystals;
use super::crystal_aura::{
    BLOCK_REACH, CrystalReplace, ENTITY_REACH, aim_in_reach, click_on, sees_box,
};
use super::registry::{Id, crystal_macro as setting};
use super::sent::{Look, box_distance, sent_view};
use super::turn::SilentTurn;
use super::{Edge, Phase, delay_ticks, roll_range, store};
use crate::play::interaction::{is_using_item, module_use_on};
use crate::session::{InteractionHand, SharedMutex};

const RETRY_TICKS: i64 = 4;
const PENDING_TICKS: i64 = 20;

static EDGE: Edge = Edge::new(Id::CrystalMacro);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    next_place: i64,
    next_break: i64,
    last_hit: Option<(i32, i64)>,
    pending: Option<(BlockPos, i64, u32)>,
    armed: bool,
    sighted: Option<i32>,
    target: Option<(i32, i64)>,
    aim: Option<[f64; 3]>,
    turn: f32,
    silent: SilentTurn,
}

impl Run {
    fn just_hit(&self, id: i32, now: i64) -> bool {
        self.last_hit
            .is_some_and(|(last, at)| last == id && now - at < RETRY_TICKS)
    }

    fn note_hit(&mut self, id: i32, now: i64) {
        self.last_hit = Some((id, now));
        self.pending = None;
        self.next_break = now + delay_ticks(store().range(setting::BREAK_DELAY));
    }

    fn waits(&self, bot: &Client, base: BlockPos, now: i64) -> bool {
        self.pending.is_some_and(|(at_base, at, sequence)| {
            at_base == base
                && now - at < PENDING_TICKS
                && crystals::last_acknowledged(bot) < sequence
        })
    }

    fn note_place(&mut self, bot: &Client, base: BlockPos, now: i64) {
        self.pending = Some((base, now, crystals::last_sequence(bot)));
        self.next_place = now + delay_ticks(store().range(setting::PLACE_DELAY));
    }

    const IDLE: Run = Run {
        next_place: 0,
        next_break: 0,
        last_hit: None,
        pending: None,
        armed: false,
        sighted: None,
        target: None,
        aim: None,
        turn: 0.0,
        silent: SilentTurn::IDLE,
    };
}

pub fn enabled() -> bool {
    store().enabled(Id::CrystalMacro)
}

pub(crate) fn hides() -> bool {
    enabled()
        && store().flag(setting::HIDE)
        && store().choice(setting::REPLACE) != CrystalReplace::Legit
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let (aim, rate) = (run.aim, run.turn);
    run.silent
        .toward(bot, Look { yaw, pitch }, flags, aim, rate, true)
}

pub(crate) fn hit_on_sight(
    mut commands: Commands,
    local: Query<(Entity, &HitResultComponent, Option<&AttackQueued>), With<LocalEntity>>,
    entities: Query<(&EntityKindComponent, &MinecraftEntityId)>,
) {
    if !enabled() {
        return;
    }
    let mut run = RUN.lock().unwrap();
    if !std::mem::take(&mut run.armed) || is_using_item() {
        return;
    }
    let now = crate::client::tracking::client_ticks() + 1;
    let Some((player, crosshair, queued)) = local.iter().next() else {
        return;
    };
    let HitResult::Entity(hit) = &**crosshair else {
        return;
    };
    let Ok((kind, id)) = entities.get(hit.entity) else {
        return;
    };
    if kind.0 != EntityKind::EndCrystal
        || queued.is_some()
        || now < run.next_break
        || run.just_hit(id.0, now)
    {
        return;
    }
    commands
        .entity(player)
        .insert(AttackQueued { target: hit.entity });
    run.sighted = Some(id.0);
}

pub fn tick(
    bot: &Client,
    shared: &SharedMutex,
    crosshair: Option<&HitResult>,
    held: bool,
    hands_busy: bool,
) -> bool {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return false,
        Phase::Stopped => {
            *RUN.lock().unwrap() = Run::IDLE;
            return false;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }
    let ready = held && !hands_busy && !bot.is_mining() && !is_using_item() && {
        let st = shared.lock().unwrap();
        !super::hands_off(&st)
            && st
                .session
                .hotbar
                .get(st.session.hotbar_selected as usize)
                .is_some_and(|x| x.item == "end_crystal")
    };

    let mut run = RUN.lock().unwrap();
    let now = crate::client::tracking::client_ticks();
    if let Some(id) = run.sighted.take() {
        crate::play::interaction::swing_attack(bot, shared);
        crate::play::interaction::note_entity_attack(bot);
        run.note_hit(id, now);
    }
    let replace = s.choice(setting::REPLACE);
    run.armed = ready
        && s.flag(setting::REQUIRE_LOOK)
        && replace != CrystalReplace::SameTick
        && !super::freecam::active();
    if !ready {
        run.target = None;
        run.aim = None;
        return false;
    }

    if !s.flag(setting::REQUIRE_LOOK) && silent_break(bot, shared, &mut run, crosshair, now) {
        return true;
    }
    run.target = None;
    run.aim = None;

    match crosshair {
        Some(HitResult::Entity(e)) => {
            if !bot
                .entity_component::<EntityKindComponent>(e.entity)
                .is_ok_and(|k| k.0 == EntityKind::EndCrystal)
            {
                return false;
            }
            let Ok(id) = bot
                .entity_component::<MinecraftEntityId>(e.entity)
                .map(|id| id.0)
            else {
                return false;
            };
            let fresh = !run.just_hit(id, now);
            if fresh && now >= run.next_break && bot.component::<AttackQueued>().is_err() {
                bot.attack(e.entity);
                crate::play::interaction::swing_attack(bot, shared);
                crate::play::interaction::note_entity_attack(bot);
                run.note_hit(id, now);
                if replace == CrystalReplace::SameTick {
                    place_through(bot, shared, &mut run, e.entity, id, now, true);
                }
            } else if !fresh && replace != CrystalReplace::Legit {
                place_through(bot, shared, &mut run, e.entity, id, now, false);
            }
            true
        }
        Some(HitResult::Block(hit)) if !hit.miss => {
            let ignore = run
                .last_hit
                .filter(|&(_, at)| replace != CrystalReplace::Legit && now - at < RETRY_TICKS)
                .map(|(id, _)| id);
            if !can_place(bot, hit, ignore) {
                return false;
            }
            if now >= run.next_place && !run.waits(bot, hit.block_pos, now) {
                module_use_on(bot, shared, hit, InteractionHand::Main);
                run.note_place(bot, hit.block_pos, now);
            }
            true
        }
        _ => false,
    }
}

fn silent_break(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    crosshair: Option<&HitResult>,
    now: i64,
) -> bool {
    let s = store();
    let Ok(eye) = bot.eye_position() else {
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];
    let reach = f64::from(ENTITY_REACH);
    let cells_above = |base: azalea_core::position::BlockPos| {
        let min = Vec3::new(base.x as f64, base.y as f64 + 1.0, base.z as f64);
        Aabb {
            min,
            max: min + Vec3::new(1.0, 2.0, 1.0),
        }
    };
    let looked_entity = match crosshair {
        Some(HitResult::Entity(e)) => Some(e.entity),
        _ => None,
    };
    let looked_base = match crosshair {
        Some(HitResult::Block(hit)) if !hit.miss => Some(cells_above(hit.block_pos)),
        _ => None,
    };
    let pending_base = run
        .pending
        .filter(|&(_, at, _)| now - at < PENDING_TICKS)
        .map(|(base, ..)| cells_above(base));

    let mut best: Option<(
        i32,
        azalea::ecs::entity::Entity,
        [f64; 3],
        [f64; 3],
        [f64; 3],
        f64,
    )> = None;
    let chosen = run.target.map(|(id, _)| id);
    let mut kept = false;
    super::nearby::each(bot, |e| {
        if e.kind != EntityKind::EndCrystal {
            return;
        }
        let b = &e.physics.bounding_box;
        let on_base = |cells: &Option<Aabb>| cells.as_ref().is_some_and(|c| b.intersects_aabb(c));
        if looked_entity != Some(e.entity) && !on_base(&looked_base) && !on_base(&pending_base) {
            return;
        }
        let (min, max) = super::auto_web::corners(b);
        let Some(aim) = aim_in_reach(eye, min, max, reach) else {
            return;
        };
        let d = box_distance(eye, min, max);
        if chosen == Some(e.id) {
            kept = true;
            best = Some((e.id, e.entity, min, max, aim, d));
        } else if !kept && best.as_ref().is_none_or(|x| d < x.5) {
            best = Some((e.id, e.entity, min, max, aim, d));
        }
    });
    let Some((id, entity, min, max, aim, _)) = best else {
        run.target = None;
        run.aim = None;
        return false;
    };

    if run.target.is_none_or(|(t, _)| t != id) {
        run.target = Some((id, now));
        run.turn = roll_range(s.range(setting::TURN));
    }
    run.aim = Some(aim);
    let chosen_at = run.target.map_or(now, |(_, at)| at);

    let waited = now - chosen_at >= s.num(setting::SILENT_DELAY).round() as i64;
    let fresh = !run.just_hit(id, now) && bot.entity_component::<crystals::Hidden>(entity).is_err();
    if waited && fresh && bot.component::<AttackQueued>().is_err() {
        let lands = sent_view(bot).is_some_and(|(sent_eye, look)| {
            bot.world()
                .is_ok_and(|world| sees_box(&world.read(), sent_eye, look, reach, min, max))
        });
        if lands {
            bot.attack(entity);
            crate::play::interaction::swing_attack(bot, shared);
            crate::play::interaction::note_entity_attack(bot);
            run.last_hit = Some((id, now));
            run.pending = None;
            if s.choice(setting::REPLACE) == CrystalReplace::SameTick {
                place_through(bot, shared, run, entity, id, now, true);
            }
        }
    } else if !fresh && s.choice(setting::REPLACE) != CrystalReplace::Legit {
        place_through(bot, shared, run, entity, id, now, false);
    }
    true
}

fn place_through(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    crystal: azalea::ecs::entity::Entity,
    id: i32,
    now: i64,
    after_attack: bool,
) {
    if now < run.next_place {
        return;
    }
    let Ok(pos) = bot.entity_component::<Position>(crystal).map(|p| **p) else {
        return;
    };
    let base = BlockPos::new(
        pos.x.floor() as i32,
        pos.y.floor() as i32 - 1,
        pos.z.floor() as i32,
    );
    let Some((eye, look)) = sent_view(bot) else {
        return;
    };
    let hit = {
        let Ok(world) = bot.world() else {
            return;
        };
        click_on(&world.read(), eye, look, base, f64::from(BLOCK_REACH))
    };
    let Some(hit) = hit else {
        return;
    };
    if run.waits(bot, base, now) || !can_place(bot, &hit, Some(id)) {
        return;
    }
    if after_attack {
        crate::play::interaction::module_use_on_after_attack(
            bot,
            shared,
            &hit,
            InteractionHand::Main,
        );
    } else {
        module_use_on(bot, shared, &hit, InteractionHand::Main);
    }
    run.note_place(bot, base, now);
}

fn can_place(bot: &Client, hit: &BlockHitResult, ignore: Option<i32>) -> bool {
    let above = hit.block_pos.up(1);
    {
        let Ok(world) = bot.world() else {
            return false;
        };
        let w = world.read();
        let base = w.get_block_state(hit.block_pos).map(BlockKind::from);
        if !matches!(base, Some(BlockKind::Obsidian | BlockKind::Bedrock)) {
            return false;
        }
        let air = w.get_block_state(above).map(BlockKind::from);
        if !matches!(
            air,
            Some(BlockKind::Air | BlockKind::CaveAir | BlockKind::VoidAir)
        ) {
            return false;
        }
    }
    let min = Vec3::new(above.x as f64, above.y as f64, above.z as f64);
    let cells = Aabb {
        min,
        max: min + Vec3::new(1.0, 2.0, 1.0),
    };
    if bot
        .component::<Physics>()
        .is_ok_and(|p| p.bounding_box.intersects_aabb(&cells))
    {
        return false;
    }
    let see_past = store().choice(setting::REPLACE) != CrystalReplace::Legit;
    let mut blocked = false;
    super::nearby::each(bot, |e| {
        blocked |= Some(e.id) != ignore
            && e.physics.bounding_box.intersects_aabb(&cells)
            && !(see_past && crystals::hidden(e.world, e.entity));
    });
    !blocked
}
