use azalea::ecs::prelude::*;
use azalea::entity::dimensions::{
    EntityDimensions, RemoteScale, ShulkerPeekAmount, shulker_bounding_box,
};
use azalea::entity::metadata::{AttachFace, Health};
use azalea::entity::{EntityKindComponent, LocalEntity, LookDirection, Physics, Position};
use azalea::interact::pick::PickBoundingBox;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::Vec3;
use azalea_core::tick::{Frozen, TickRateManager};

use crate::client::tracking::{MOVER_SWEEP, Mover, Pose, movers};
use crate::util::interp::{Interpolation, Target, relative_tick_speed};

#[derive(Clone, Debug)]
pub(crate) struct Walk {
    handler: Interpolation,
    pos: [f64; 3],
    y_rot: f32,
    x_rot: f32,
    old: ([f64; 3], f32, f32),
}

impl Walk {
    pub(crate) fn new(handler: Interpolation, pos: [f64; 3], y_rot: f32, x_rot: f32) -> Walk {
        Walk {
            handler,
            pos,
            y_rot,
            x_rot,
            old: (pos, y_rot, x_rot),
        }
    }

    #[allow(clippy::type_complexity)]
    pub(crate) fn state(&self) -> (&Interpolation, ([f64; 3], f32, f32), ([f64; 3], f32, f32)) {
        (&self.handler, (self.pos, self.y_rot, self.x_rot), self.old)
    }

    pub(crate) fn pose(&mut self) -> Pose<'_> {
        Pose {
            interp: &mut self.handler,
            pos: &mut self.pos,
            y_rot: &mut self.y_rot,
            x_rot: &mut self.x_rot,
            old: (&mut self.old.0, &mut self.old.1, &mut self.old.2),
        }
    }

    pub(crate) fn seat(&mut self, pos: [f64; 3]) {
        self.pos = pos;
    }
}

pub(crate) fn eased(id: i32) -> Option<(Vec3, f32)> {
    let movers = movers().lock().unwrap();
    let walk = movers.get(&id)?.walk.as_ref()?;
    Some((Vec3::new(walk.pos[0], walk.pos[1], walk.pos[2]), walk.y_rot))
}

#[allow(clippy::type_complexity)]
pub(crate) fn step_pick_boxes(
    mut commands: Commands,
    mut query: Query<
        (
            Entity,
            &Position,
            Option<&LookDirection>,
            Option<&Physics>,
            &EntityDimensions,
            &EntityKindComponent,
            Has<Health>,
            Option<&mut PickBoundingBox>,
            (
                Option<&AttachFace>,
                Option<&ShulkerPeekAmount>,
                Option<&RemoteScale>,
            ),
            &MinecraftEntityId,
        ),
        Without<LocalEntity>,
    >,
    frozen: Res<Frozen>,
    rate: Res<TickRateManager>,
) {
    let tick_speed = relative_tick_speed(rate.tickrate());
    crate::client::tracking::set_relative_tick_speed(tick_speed);
    let new_carts = crate::client::tracking::minecart_improvements();
    let driven = crate::play::riding::driven_pose().map(|d| d.id);
    let sweep = MOVER_SWEEP
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        .wrapping_add(1);
    let mut movers = movers().lock().unwrap();
    for (entity, position, look, physics, dimensions, kind, living, pick_box, shulker, id) in
        &mut query
    {
        let target = [position.x, position.y, position.z];
        let mover = movers.entry(id.0).or_insert_with(|| Mover {
            codec: physics.map_or_else(
                || azalea::entity::vec_delta_codec::VecDeltaCodec::new(**position),
                |p| p.vec_delta_codec.clone(),
            ),
            walk: None,
            seen: sweep,
        });
        mover.seen = sweep;
        let pos = if driven == Some(id.0) {
            mover.walk = None;
            target
        } else if new_carts && crate::entities::animation::is_minecart(**kind) {
            if mover.walk.take().is_some() {
                commands.entity(entity).remove::<PickBoundingBox>();
            }
            continue;
        } else if let Some(walk) = mover.walk.as_mut() {
            if frozen.entity_ticks(id.0) {
                walk.old = (walk.pos, walk.y_rot, walk.x_rot);
                walk.handler.interpolate_with(
                    Target {
                        pos: &mut walk.pos,
                        y_rot: &mut walk.y_rot,
                        x_rot: &mut walk.x_rot,
                    },
                    tick_speed,
                    |_| true,
                );
            }
            walk.pos
        } else {
            let Some(handler) = crate::client::tracking::handler_for(id.0, **kind, living) else {
                continue;
            };
            let (y_rot, x_rot) = look.map_or((0.0, 0.0), |l| (l.y_rot(), l.x_rot()));
            mover.walk = Some(Walk::new(handler, target, y_rot, x_rot));
            target
        };
        let at = Vec3::new(pos[0], pos[1], pos[2]);
        let aabb = match shulker {
            (Some(face), peek, scale) => shulker_bounding_box(
                scale.map_or(1.0, |s| s.0),
                face.0,
                peek.map_or(0.0, |p| p.0),
                at,
            ),
            _ => dimensions.make_bounding_box(at),
        };
        match pick_box {
            Some(mut pick_box) => pick_box.0 = aabb,
            None => {
                commands.entity(entity).insert(PickBoundingBox(aabb));
            }
        }
    }
    movers.retain(|_, mover| sweep.wrapping_sub(mover.seen) <= 1);
}
