use std::{sync::Arc, time::Duration};

use azalea_core::position::BlockPos;
use bevy_ecs::prelude::*;
use parking_lot::RwLock;

use crate::pathfinder::{
    astar::{PathfinderTimeout, YieldFn},
    goals::Goal,
    moves::{self, SuccessorsFn},
    placing::PlaceRules,
    safety::MoveSafety,
};

#[derive(Message)]
#[non_exhaustive]
pub struct GotoEvent {
    pub entity: Entity,
    pub goal: Arc<dyn Goal>,
    pub opts: PathfinderOpts,
    pub(crate) continuation: bool,
}

impl GotoEvent {
    pub fn new(entity: Entity, goal: impl Goal + 'static, opts: PathfinderOpts) -> Self {
        Self {
            entity,
            goal: Arc::new(goal),
            opts,
            continuation: false,
        }
    }
}

pub type VerifyFn = fn(
    world: &Arc<RwLock<azalea_world::World>>,
    start: BlockPos,
    path: &[BlockPos],
    round: u32,
    cancelled: &dyn Fn() -> bool,
) -> PathVerdict;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathVerdict {
    Accept,
    Truncate(usize),
    Retry,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct PathfinderOpts {
    pub(crate) successors_fn: SuccessorsFn,
    pub(crate) allow_mining: bool,
    pub(crate) retry_on_no_path: bool,
    pub(crate) min_timeout: PathfinderTimeout,
    pub(crate) max_timeout: PathfinderTimeout,
    pub(crate) yield_fn: Option<YieldFn>,
    pub(crate) placing: Option<Arc<dyn PlaceRules>>,
    pub(crate) safety: MoveSafety,
    pub(crate) verify_fn: Option<VerifyFn>,
    pub(crate) continuation_timeout: Option<PathfinderTimeout>,
}

impl PathfinderOpts {
    pub const fn new() -> Self {
        Self {
            successors_fn: moves::default_move,
            allow_mining: true,
            retry_on_no_path: true,
            min_timeout: PathfinderTimeout::Time(Duration::from_secs(1)),
            max_timeout: PathfinderTimeout::Time(Duration::from_secs(5)),
            yield_fn: None,
            placing: None,
            safety: MoveSafety::new(),
            verify_fn: None,
            continuation_timeout: None,
        }
    }
    pub fn continuation_timeout(mut self, timeout: Option<PathfinderTimeout>) -> Self {
        self.continuation_timeout = timeout;
        self
    }
    pub fn verify_fn(mut self, verify_fn: Option<VerifyFn>) -> Self {
        self.verify_fn = verify_fn;
        self
    }
    pub fn safety(mut self, safety: MoveSafety) -> Self {
        self.safety = safety;
        self
    }
    pub fn placing(mut self, rules: Option<Arc<dyn PlaceRules>>) -> Self {
        self.placing = rules;
        self
    }
    pub fn yield_fn(mut self, yield_fn: YieldFn) -> Self {
        self.yield_fn = Some(yield_fn);
        self
    }
    pub fn successors_fn(mut self, successors_fn: SuccessorsFn) -> Self {
        self.successors_fn = successors_fn;
        self
    }
    pub fn allow_mining(mut self, allow_mining: bool) -> Self {
        self.allow_mining = allow_mining;
        self
    }
    pub fn retry_on_no_path(mut self, retry_on_no_path: bool) -> Self {
        self.retry_on_no_path = retry_on_no_path;
        self
    }
    pub fn min_timeout(mut self, min_timeout: impl Into<PathfinderTimeout>) -> Self {
        self.min_timeout = min_timeout.into();
        self
    }
    pub fn max_timeout(mut self, max_timeout: impl Into<PathfinderTimeout>) -> Self {
        self.max_timeout = max_timeout.into();
        self
    }
}
impl Default for PathfinderOpts {
    fn default() -> Self {
        Self::new()
    }
}
