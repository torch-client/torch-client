use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::{
    HasClientLoaded, LastSentPosition, LocalEntity, LookDirection, Physics, Position,
};
use azalea::movement::NotControlledCamera;
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea::world::{World, WorldName, Worlds};
use azalea_core::aabb::Aabb;
use azalea_core::position::{BlockPos, Vec3};
use azalea_core::tick::GameTick;
use azalea_protocol::packets::game::s_move_player_pos::ServerboundMovePlayerPos;
use azalea_protocol::packets::game::s_move_player_status_only::ServerboundMovePlayerStatusOnly;

use crate::modules::sent::{Look, view_vector};
use crate::modules::spear_kill as module;

const STEP: f64 = 0.5;

const LEAST: f64 = 1.0;

const BUDGET: f64 = 100.0;
const COUNTED: u32 = 5;

pub struct SpearKillPlugin;

impl Plugin for SpearKillPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            run_up
                .after(crate::play::flight::flight_sink)
                .before(azalea::movement::send_position),
        );
    }
}

#[allow(clippy::type_complexity)]
pub(super) fn run_up(
    mut query: Query<
        (
            Entity,
            &Physics,
            &Position,
            &LookDirection,
            &EntityDimensions,
            &WorldName,
            &mut LastSentPosition,
        ),
        (
            With<LocalEntity>,
            With<HasClientLoaded>,
            Without<NotControlledCamera>,
        ),
    >,
    worlds: Res<Worlds>,
    mut commands: Commands,
) {
    let Some(length) = module::take_run_up() else {
        return;
    };
    if crate::client::tracking::local_vehicle_id().is_some() {
        return;
    }

    for (entity, physics, position, direction, dimensions, world_name, mut last_sent) in &mut query
    {
        let Some(world) = worlds.get(world_name) else {
            continue;
        };
        let look = view_vector(Look {
            yaw: direction.y_rot(),
            pitch: direction.x_rot(),
        });
        let sent = **last_sent;
        let Some((speed, start)) =
            find_start(&world.read(), dimensions, sent, **position, look, length)
        else {
            module::ran(0.0);
            continue;
        };
        module::ran(speed);

        let flags = crate::play::move_flags(physics, physics.on_ground());
        for _ in 1..packets(start.distance_to(sent)) {
            commands.trigger(SendGamePacketEvent::new(
                entity,
                ServerboundMovePlayerStatusOnly { flags },
            ));
        }
        commands.trigger(SendGamePacketEvent::new(
            entity,
            ServerboundMovePlayerPos { pos: start, flags },
        ));
        super::criticals::end_move(&mut commands, entity);
        **last_sent = start;
    }
}

fn packets(blocks: f64) -> u32 {
    ((blocks * blocks / BUDGET).ceil() as u32).clamp(1, COUNTED)
}

fn find_start(
    world: &World,
    dimensions: &EntityDimensions,
    sent: Vec3,
    at: Vec3,
    look: [f64; 3],
    length: f64,
) -> Option<(f64, Vec3)> {
    let mut best: Option<(f64, Vec3)> = None;
    for level in [false, true] {
        let mut blocks = length;
        while blocks >= LEAST {
            let [x, y, z] = module::run_up_start(look, blocks, level);
            let speed = -(x * look[0] + y * look[1] + z * look[2]);
            if speed < LEAST || best.is_some_and(|(most, _)| most >= speed) {
                break;
            }
            let start = Vec3::new(at.x + x, at.y + y, at.z + z);
            if world.get_block_state(BlockPos::from(start)).is_some()
                && way_clear(world, dimensions, sent, start)
                && way_clear(world, dimensions, start, at)
            {
                best = Some((speed, start));
                break;
            }
            blocks -= STEP;
        }
    }
    best
}

pub(crate) fn way_clear(
    world: &World,
    dimensions: &EntityDimensions,
    from: Vec3,
    to: Vec3,
) -> bool {
    legs(dimensions, from, to).iter().all(|swept| {
        get_block_collisions(world, swept)
            .iter()
            .all(|shape| shape.is_empty())
    })
}

pub(crate) fn legs(dimensions: &EntityDimensions, from: Vec3, to: Vec3) -> [Aabb; 3] {
    let (dx, dy, dz) = (to.x - from.x, to.y - from.y, to.z - from.z);
    let (along_x, along_z) = (Vec3::new(dx, 0.0, 0.0), Vec3::new(0.0, 0.0, dz));
    let across = if dx.abs() < dz.abs() {
        [along_z, along_x]
    } else {
        [along_x, along_z]
    };
    let mut at = from;
    [Vec3::new(0.0, dy, 0.0), across[0], across[1]].map(|leg| {
        let swept = dimensions
            .make_bounding_box(at)
            .deflate_all(1.0e-7)
            .expand_towards(leg);
        at = Vec3::new(at.x + leg.x, at.y + leg.y, at.z + leg.z);
        swept
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn longer_run_ups_need_more_packets() {
        assert_eq!(packets(9.5), 1);
        assert_eq!(packets(10.5), 2);
        assert_eq!(packets(22.0), 5);
    }
}
