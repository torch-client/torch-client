use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::entity::{EntityKindComponent, Physics, Position};
use azalea_core::aabb::Aabb;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::hit_result::{BlockHitResult, HitResult};
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::{BlockKind, EntityKind};

use super::crystal_aura::{
    BLOCK_REACH, CrystalReplace, ENTITY_REACH, aim_in_reach, click_on, sees_box,
};
use super::registry::{Id, crystal_macro as setting};
use super::sent::{Look, box_distance, look_at, sent_view};
use super::turn::{self, Shape, SilentTurn};
use super::{Edge, Phase, delay_ticks, roll, store};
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
    pending: Option<(azalea_core::position::BlockPos, i64)>,
    clock: i64,
    target: Option<(i32, i64)>,
    aim: Option<[f64; 3]>,
    turn: f32,
    silent: SilentTurn,
}

impl Run {
    const IDLE: Run = Run {
        next_place: 0,
        next_break: 0,
        last_hit: None,
        pending: None,
        clock: 0,
        target: None,
        aim: None,
        turn: 0.0,
        silent: SilentTurn::IDLE,
    };
}

pub fn enabled() -> bool {
    store().enabled(Id::CrystalMacro)
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = match run.aim {
        Some(aim) => {
            let Ok(eye) = bot.eye_position() else {
                run.silent.drop_out();
                return None;
            };
            Some(look_at([eye.x, eye.y, eye.z], aim))
        }
        None => None,
    };
    let rate = run.turn;
    let next = run
        .silent
        .next(bot, Look { yaw, pitch }, want, rate, Shape::Eased)?;
    Some((
        next.yaw,
        next.pitch,
        turn::walk_keys(flags, yaw, next.yaw, true),
    ))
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
    run.clock += 1;
    let now = run.clock;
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

    let replace = s.choice(setting::REPLACE);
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
            let fresh = !run
                .last_hit
                .is_some_and(|(last, at)| last == id && now - at < RETRY_TICKS);
            if fresh && now >= run.next_break && bot.component::<AttackQueued>().is_err() {
                bot.attack(e.entity);
                crate::play::interaction::swing_attack(bot, shared);
                crate::play::interaction::note_entity_attack(bot);
                run.last_hit = Some((id, now));
                run.pending = None;
                run.next_break = now + delay_ticks(s.range(setting::BREAK_DELAY));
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
            let waiting = run
                .pending
                .is_some_and(|(base, at)| base == hit.block_pos && now - at < PENDING_TICKS);
            if now >= run.next_place && !waiting {
                module_use_on(bot, shared, hit, InteractionHand::Main);
                run.pending = Some((hit.block_pos, now));
                run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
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
        .filter(|&(_, at)| now - at < PENDING_TICKS)
        .map(|(base, _)| cells_above(base));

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
        let (min, max) = ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]);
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
        let (lo, hi) = s.range(setting::TURN);
        run.turn = roll(lo, hi);
    }
    run.aim = Some(aim);
    let chosen_at = run.target.map_or(now, |(_, at)| at);

    let waited = now - chosen_at >= s.num(setting::SILENT_DELAY).round() as i64;
    let fresh = !run
        .last_hit
        .is_some_and(|(last, at)| last == id && now - at < RETRY_TICKS);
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
    let Ok(pos) = bot.entity_component::<Position>(crystal) else {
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
    let waiting = run
        .pending
        .is_some_and(|(at_base, at)| at_base == base && now - at < PENDING_TICKS);
    if waiting || !can_place(bot, &hit, Some(id)) {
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
    run.pending = Some((base, now));
    run.next_place = now + delay_ticks(store().range(setting::PLACE_DELAY));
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
    let mut blocked = false;
    super::nearby::each(bot, |e| {
        blocked |= Some(e.id) != ignore && e.physics.bounding_box.intersects_aabb(&cells);
    });
    !blocked
}
