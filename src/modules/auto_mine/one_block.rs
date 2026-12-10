use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea::block::BlockState;
use azalea::mining::MineBlockPos;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;

use super::shared::{REACH, aim_at, eye_d2, sees, state_at};
use super::{Cell, area, cell, draw};
use crate::modules::registry::auto_mine as setting;
use crate::modules::{Store, delay_ticks, roll};
use crate::session::{MineIntent, SharedMutex};

static LOCK: Mutex<Option<Lock>> = Mutex::new(None);

struct Lock {
    pos: BlockPos,
    world: azalea_world::WorldName,
    seen: Option<BlockState>,
    diggable: bool,
    aim: Option<[f64; 3]>,
    arm_at: i64,
    turn: f32,
}

pub fn release() {
    *LOCK.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

pub fn tick(bot: &Client, shared: &SharedMutex, hit: Option<&BlockHitResult>, s: &Store) -> bool {
    let open = super::gate(shared, s).is_some();
    let Some(world) = bot
        .component::<azalea_world::WorldName>()
        .ok()
        .map(|n| n.clone())
    else {
        super::clear(shared);
        return false;
    };
    let mut guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if guard.is_none() {
        area::stop_run(bot);
        if let Some(h) = hit.filter(|_| open) {
            *guard = Some(Lock {
                pos: h.block_pos,
                world: world.clone(),
                seen: None,
                diggable: false,
                aim: None,
                arm_at: 0,
                turn: 0.0,
            });
        }
    }
    let Some(lock) = guard.as_mut().filter(|l| l.world == world) else {
        draw::clear();
        super::clear(shared);
        return false;
    };
    draw::block(lock.pos);
    if !open {
        super::clear(shared);
        return false;
    }

    let now = crate::client::tracking::client_ticks();
    let state = state_at(bot, lock.pos);
    if state != lock.seen {
        lock.seen = state;
        lock.diggable = matches!(cell(bot, lock.pos), Cell::Diggable);
        lock.aim = None;
        let progressing = bot.component::<MineBlockPos>().ok().and_then(|p| p.0) == Some(lock.pos);
        if lock.diggable && !(progressing && lock.turn > 0.0) {
            let (lo, hi) = s.range(setting::TURN);
            lock.turn = roll(lo, hi);
            lock.arm_at = now + delay_ticks(s.range(setting::DELAY));
        }
    }

    let on_target = hit.is_some_and(|h| h.block_pos == lock.pos);
    let mut intent = MineIntent {
        aim: None,
        forward: false,
        turn: 0.0,
    };
    if lock.diggable && !on_target {
        lock.aim = aim(bot, lock);
        intent.aim = lock.aim;
        intent.turn = lock.turn;
    }
    let attack = lock.diggable && on_target && now >= lock.arm_at;
    drop(guard);
    super::publish(shared, intent);
    attack
}

fn aim(bot: &Client, lock: &Lock) -> Option<[f64; 3]> {
    let eye = bot.eye_position().ok()?;
    let eye = [eye.x, eye.y, eye.z];
    if eye_d2(lock.pos, eye) > (REACH + 1.0).powi(2) {
        return None;
    }
    let world = bot.world().ok()?;
    let world = world.read();
    lock.aim
        .filter(|&p| sees(&world.chunks, eye, lock.pos, p))
        .or_else(|| aim_at(&world.chunks, eye, lock.pos, lock.seen?))
}
