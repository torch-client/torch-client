use azalea::Client;
use azalea::block::BlockTrait;
use azalea::entity::attributes::sprinting_modifier;
use azalea::entity::metadata::FallFlying;
use azalea::entity::{Attributes, Physics, PlayerAbilities};
use azalea_core::position::BlockPos;
use azalea_world::World;

use crate::modules::auto_web::corners;
use crate::modules::outline::Box3;
use crate::modules::sent::{DIRS, WALK_KEYS};
use crate::play::interaction::is_using_item;
use crate::session::{MOVE_FORWARD, MOVE_JUMP, MOVE_SNEAK, MOVE_SPRINT, SharedMutex};
pub(in crate::modules) use crate::util::lead::peril;
use crate::util::lead::{Legs, Push, drive};

const JUMP: f64 = 0.42;
const USING: f64 = 0.2;

pub(in crate::modules) struct Walker {
    pub body: Box3,
    vel: [f64; 3],
    pub on_ground: bool,
    speed: f64,
    jump: f64,
    sprints: bool,
    share: f64,
    sneak: f64,
}

impl Walker {
    pub fn read(bot: &Client, shared: &SharedMutex) -> Option<Walker> {
        let route = crate::modules::pathfinder::driving();
        if route
            || crate::modules::freecam::active()
            || crate::client::tracking::local_vehicle_id().is_some()
        {
            return None;
        }
        if bot.component::<PlayerAbilities>().is_ok_and(|a| a.flying)
            || bot.component::<FallFlying>().is_ok_and(|f| **f)
        {
            return None;
        }
        let boost = {
            let st = shared.lock().unwrap();
            crate::play::mob_effects::find(&st.session.active_effects, "jump_boost")
                .map_or(0, |e| e.amplifier + 1)
        };
        let (speed, sneak) = {
            let attributes = bot.component::<Attributes>().ok()?;
            let mut speed = attributes.movement_speed.clone();
            speed.remove(&sprinting_modifier().id);
            (speed.calculate(), attributes.sneaking_speed.calculate())
        };
        let using = is_using_item();
        let sprints = !using && bot.hunger().is_ok_and(|h| h.is_enough_to_sprint());
        let p = bot.component::<Physics>().ok()?;
        if p.is_in_water() || p.is_in_lava() {
            return None;
        }
        Some(Walker {
            body: corners(&p.bounding_box),
            vel: [p.velocity.x, p.velocity.y, p.velocity.z],
            on_ground: p.on_ground(),
            speed,
            jump: JUMP + 0.1 * f64::from(boost),
            sprints,
            share: if using { USING } else { 1.0 },
            sneak,
        })
    }

    pub fn path(&self, w: &World, keys: u8, yaw: f32, ticks: usize) -> Vec<Box3> {
        let along = |yaw: f32| {
            let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
            [-sin, cos]
        };
        let sneaks = keys & MOVE_SNEAK != 0;
        let share = if sneaks {
            self.share * self.sneak
        } else {
            self.share
        };
        let dir = match DIRS.iter().position(|&d| d == keys & WALK_KEYS) {
            Some(i) => along(yaw + i as f32 * 45.0).map(|v| v * share),
            None => [0.0; 2],
        };
        let push = Push {
            dir,
            look: along(yaw),
            sprint: self.sprints && !sneaks && keys & MOVE_SPRINT != 0 && keys & MOVE_FORWARD != 0,
            jump: keys & MOVE_JUMP != 0,
        };
        let legs = Legs {
            speed: self.speed,
            jump: self.jump,
            friction: self.friction(w),
        };
        drive(w, self.body, self.vel, self.on_ground, &legs, &push, ticks)
    }

    fn friction(&self, w: &World) -> f64 {
        let (min, max) = self.body;
        let below = BlockPos::new(
            ((min[0] + max[0]) * 0.5).floor() as i32,
            (min[1] - 0.500_001).floor() as i32,
            ((min[2] + max[2]) * 0.5).floor() as i32,
        );
        w.get_block_state(below).map_or(0.6, |state| {
            f64::from(Box::<dyn BlockTrait>::from(state).behavior().friction)
        })
    }
}
