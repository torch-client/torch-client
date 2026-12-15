pub mod basic;
pub mod parkour;
pub mod place;
pub mod swim;
pub mod uncommon;

use std::{
    fmt::{self, Debug},
    sync::Arc,
};

use azalea_block::BlockState;
use azalea_client::{
    ClientMovementState, SprintDirection, StartSprintEvent, StartWalkEvent, WalkDirection,
    inventory::SetSelectedHotbarSlotEvent, mining::StartMiningBlockEvent,
};
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::Menu;
use azalea_registry::builtin::BlockKind;
use azalea_entity::LookDirection;
use azalea_world::World;
use bevy_ecs::{
    component::Component, entity::Entity, message::MessageWriter, system::Commands,
    world::EntityWorldMut,
};
use parking_lot::RwLock;
use tracing::trace;

use super::{
    astar,
    custom_state::CustomPathfinderStateRef,
    mining::MiningCache,
    positions::RelBlockPos,
    placing::PlaceRules,
    world::{CachedWorld, is_block_state_passable, is_block_state_standable},
};
use crate::{
    auto_tool::best_tool_in_hotbar_for_block,
    bot::{JumpEvent, LookAtEvent, direction_looking_at},
    pathfinder::player_pos_to_block_pos,
};

type Edge = astar::Edge<RelBlockPos, MoveData>;

pub type SuccessorsFn = fn(&mut MovesCtx, RelBlockPos);

pub const BARITONE_COMPAT: bool = false;

pub fn default_move(ctx: &mut MovesCtx, node: RelBlockPos) {
    basic::basic_move(ctx, node);
    parkour::parkour_move(ctx, node);
    uncommon::uncommon_move(ctx, node);
    place::place_move(ctx, node);
}

#[derive(Clone)]
pub struct MoveData {
    pub execute: &'static (dyn Fn(ExecuteCtx) + Send + Sync),
    pub is_reached: &'static (dyn Fn(IsReachedCtx) -> bool + Send + Sync),
}
impl Debug for MoveData {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MoveData")
            .finish()
    }
}

pub struct ExecuteCtx<'s, 'w1, 'w2, 'w3, 'w4, 'w5, 'w6, 'a> {
    pub entity: Entity,
    pub target: BlockPos,
    pub start: BlockPos,
    pub position: Vec3,
    pub physics: &'a azalea_entity::Physics,
    pub swimming: bool,
    pub is_currently_mining: bool,
    pub can_mine: bool,
    pub world: Arc<RwLock<World>>,
    pub menu: &'a Menu,

    pub commands: &'a mut Commands<'w1, 's>,
    pub look_at_events: &'a mut MessageWriter<'w2, LookAtEvent>,
    pub sprint_events: &'a mut MessageWriter<'w3, StartSprintEvent>,
    pub walk_events: &'a mut MessageWriter<'w4, StartWalkEvent>,
    pub jump_events: &'a mut MessageWriter<'w5, JumpEvent>,
    pub start_mining_events: &'a mut MessageWriter<'w6, StartMiningBlockEvent>,
    pub intent: Option<&'a mut ExecutorIntent>,
}

#[derive(Clone, Copy, Component, Debug, Default, PartialEq)]
pub struct ExecutorIntent {
    pub look_target: Option<Vec3>,
    pub world_dir: Option<(f64, f64)>,
    pub sprint: bool,
    pub jump: bool,
    pub sneak: bool,
    pub mine: Option<BlockPos>,
    pub place: Option<BlockPos>,
    pub hold: bool,
    walk: WalkDirection,
    walk_world: Option<(f64, f64)>,
}

impl ExecutorIntent {
    pub fn resolve(&mut self, position: Vec3, look: Option<&LookDirection>) {
        if let Some(dir) = self.walk_world {
            self.world_dir = Some(dir);
            return;
        }
        let offset = match self.walk {
            WalkDirection::None => {
                self.world_dir = None;
                return;
            }
            WalkDirection::Forward => 0.0,
            WalkDirection::ForwardRight => 45.0,
            WalkDirection::Right => 90.0,
            WalkDirection::BackwardRight => 135.0,
            WalkDirection::Backward => 180.0,
            WalkDirection::BackwardLeft => -135.0,
            WalkDirection::Left => -90.0,
            WalkDirection::ForwardLeft => -45.0,
        };
        let target_yaw = self.look_target.and_then(|t| {
            let (dx, dz) = (t.x - position.x, t.z - position.z);
            (dx * dx + dz * dz > 1e-8).then(|| direction_looking_at(position, t).y_rot() as f64)
        });
        let Some(yaw) = target_yaw.or_else(|| look.map(|l| l.y_rot() as f64)) else {
            self.world_dir = None;
            return;
        };
        let heading = (yaw + offset).to_radians();
        self.world_dir = Some((-heading.sin(), heading.cos()));
    }
}

impl ExecuteCtx<'_, '_, '_, '_, '_, '_, '_, '_> {
    pub fn on_tick_start(&mut self) {
        self.set_sneaking(false);
    }

    pub fn look_at(&mut self, position: Vec3) {
        let position = Vec3 {
            x: position.x,
            y: self.position.up(1.53).y,
            z: position.z,
        };
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.look_target = Some(position);
            return;
        }
        self.look_at_events.write(LookAtEvent {
            entity: self.entity,
            position,
        });
    }

    pub fn look_at_exact(&mut self, position: Vec3) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.look_target = Some(position);
            return;
        }
        self.look_at_events.write(LookAtEvent {
            entity: self.entity,
            position,
        });
    }

    pub fn sprint(&mut self, direction: SprintDirection) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.walk = WalkDirection::from(direction);
            intent.sprint = true;
            intent.walk_world = None;
            return;
        }
        self.sprint_events.write(StartSprintEvent {
            entity: self.entity,
            direction,
        });
    }

    pub fn walk(&mut self, direction: WalkDirection) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.walk = direction;
            intent.sprint = false;
            intent.walk_world = None;
            return;
        }
        self.walk_events.write(StartWalkEvent {
            entity: self.entity,
            direction,
        });
    }

    pub fn walk_world(&mut self, dx: f64, dz: f64) {
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-6 {
            self.walk(WalkDirection::None);
            return;
        }
        let dir = (dx / len, dz / len);
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.walk = WalkDirection::None;
            intent.sprint = false;
            intent.walk_world = Some(dir);
            return;
        }
        let ahead = self.position + Vec3::new(dir.0, 0., dir.1);
        self.look_at(ahead);
        self.walk(WalkDirection::Forward);
    }

    pub fn place(&mut self, cell: BlockPos) -> bool {
        if self.intent.is_none() {
            return false;
        }
        let state = self.world.read().get_block_state(cell).unwrap_or_default();
        if is_block_state_standable(state) {
            return false;
        }
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.place = Some(cell);
        }
        true
    }

    pub fn hold(&mut self) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.hold = true;
        }
    }

    pub fn jump(&mut self) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.jump = true;
            return;
        }
        self.jump_events.write(JumpEvent {
            entity: self.entity,
        });
    }

    fn set_sneaking(&mut self, sneaking: bool) {
        if let Some(intent) = self.intent.as_deref_mut() {
            intent.sneak = sneaking;
            return;
        }
        self.commands
            .entity(self.entity)
            .queue(move |mut entity: EntityWorldMut<'_>| {
                if let Some(mut physics_state) = entity.get_mut::<ClientMovementState>() {
                    physics_state.trying_to_crouch = sneaking;
                }
            });
    }
    pub fn sneak(&mut self) {
        self.set_sneaking(true);
    }

    pub fn jump_if_in_water(&mut self) {
        if self.physics.is_in_water() {
            self.jump();
        }
    }

    pub fn should_mine(&mut self, block: BlockPos) -> bool {
        let block_state = self.world.read().get_block_state(block).unwrap_or_default();
        should_mine_block_state(block_state)
    }

    pub fn mine(&mut self, block: BlockPos) -> bool {
        if !self.can_mine {
            return false;
        }

        let block_state = self.world.read().get_block_state(block).unwrap_or_default();
        if is_block_state_passable(block_state) {
            return false;
        }

        if self.intent.is_some() {
            self.walk(WalkDirection::None);
            self.look_at_exact(block.center());
            if let Some(intent) = self.intent.as_deref_mut() {
                intent.mine = Some(block);
            }
            return true;
        }

        let best_tool_result = best_tool_in_hotbar_for_block(block_state, self.menu);
        trace!("best tool for {block_state:?}: {best_tool_result:?}");

        self.commands.trigger(SetSelectedHotbarSlotEvent {
            entity: self.entity,
            slot: best_tool_result.index as u8,
        });

        self.is_currently_mining = true;

        self.walk(WalkDirection::None);
        self.look_at_exact(block.center());
        self.start_mining_events.write(StartMiningBlockEvent {
            entity: self.entity,
            position: block,
            force: true,
            continuing: false,
        });

        true
    }

    pub fn mine_while_at_start(&mut self, block: BlockPos) -> bool {
        let horizontal_distance_from_start = (self.start.center() - self.position)
            .horizontal_distance_squared()
            .sqrt();
        let at_start_position = self.is_currently_mining
            || (player_pos_to_block_pos(self.position) == self.start
                && horizontal_distance_from_start < 0.25);

        if self.should_mine(block) {
            if at_start_position {
                self.look_at(block.center());
                self.mine(block);
            } else {
                self.look_at(self.start.center());
                self.walk(WalkDirection::Forward);
            }
            true
        } else {
            false
        }
    }

    pub fn get_block_state(&self, block: BlockPos) -> BlockState {
        self.world.read().get_block_state(block).unwrap_or_default()
    }
}

pub fn should_mine_block_state(block_state: BlockState) -> bool {
    if is_block_state_passable(block_state) || BlockKind::from(block_state) == BlockKind::Water {
        return false;
    }

    true
}

pub struct IsReachedCtx<'a> {
    pub target: BlockPos,
    pub start: BlockPos,
    pub position: Vec3,
    pub physics: &'a azalea_entity::Physics,
}

#[must_use]
pub fn default_is_reached(
    IsReachedCtx {
        position,
        target,
        physics,
        ..
    }: IsReachedCtx,
) -> bool {
    let block_pos = player_pos_to_block_pos(position);
    if block_pos == target {
        return true;
    }
    if physics.is_in_water() && block_pos.down(1) == target {
        return true;
    }

    false
}

pub struct MovesCtx<'a> {
    pub edges: &'a mut Vec<Edge>,
    pub world: &'a CachedWorld,
    pub mining_cache: &'a MiningCache,
    pub custom_state: &'a CustomPathfinderStateRef,
    pub placing: Option<&'a dyn PlaceRules>,
}
