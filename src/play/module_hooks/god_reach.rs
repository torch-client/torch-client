use azalea::app::{App, Plugin};
use azalea::attack::TicksSinceLastAttack;
use azalea::ecs::prelude::*;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::{HasClientLoaded, LastSentPosition, LocalEntity, Physics, Position};
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea::world::{World, WorldName, Worlds};
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::{BlockPos, Vec3};
use azalea_core::tick::GameTick;
use azalea_protocol::packets::game::ServerboundAttack;
use azalea_protocol::packets::game::s_move_player_pos::ServerboundMovePlayerPos;
use azalea_protocol::packets::game::s_move_player_status_only::ServerboundMovePlayerStatusOnly;
use azalea_protocol::packets::game::s_punch::ServerboundPunch;

use crate::modules::god_reach::{self as module, Outcome, Request};
use crate::modules::sent::box_distance;
use crate::play::module_hooks::spear_kill::{legs, way_clear};
use crate::util::lead::burns;

const REACH: f64 = 5.5;
const RINGS: [f64; 4] = [2.0, 3.5, 0.0, 5.0];
const RISES: [f64; 4] = [0.0, 1.0, 2.0, -1.0];
const TURNS: [(f64, f64); 4] = [(1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (-1.0, 0.0)];
const SPOTS: usize = 8;

const LIFT: f64 = 0.05;
const CLIMBS: [f64; 20] = [
    0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 11.0, 13.0, 16.0, 20.0, 25.0, 30.0, 40.0,
    50.0, 65.0, 80.0,
];
const HAIR: f64 = 0.01;

pub struct GodReachPlugin;

impl Plugin for GodReachPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            strike
                .after(azalea::inventory::ensure_has_sent_carried_item)
                .before(azalea::attack::handle_attack_queued),
        );
    }
}

struct Trip {
    fillers: u32,
    out: Vec<Vec3>,
    back: Vec<Vec3>,
}

#[allow(clippy::type_complexity)]
fn strike(
    mut query: Query<
        (
            Entity,
            &Physics,
            &Position,
            &EntityDimensions,
            &WorldName,
            &mut LastSentPosition,
            &mut TicksSinceLastAttack,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    worlds: Res<Worlds>,
    mut commands: Commands,
) {
    let Some(request) = module::take() else {
        return;
    };
    if crate::client::tracking::local_vehicle_id().is_some() {
        return;
    }

    for (entity, physics, position, dimensions, world_name, mut last_sent, mut since_attack) in
        &mut query
    {
        let Some(world) = worlds.get(world_name) else {
            continue;
        };
        let start = **last_sent;
        let settled = start.distance_squared_to(**position) <= 1.0;
        let trip = if settled {
            find(&world.read(), dimensions, start, &request)
        } else {
            None
        };
        let Some(trip) = trip else {
            module::report(Outcome::NoWay);
            continue;
        };

        let standing = crate::play::move_flags(physics, physics.on_ground());
        for _ in 0..trip.fillers {
            commands.trigger(SendGamePacketEvent::new(
                entity,
                ServerboundMovePlayerStatusOnly { flags: standing },
            ));
        }
        let flags = crate::play::move_flags(physics, false);
        let send = |commands: &mut Commands, way: &[Vec3]| {
            for &pos in way {
                commands.trigger(SendGamePacketEvent::new(
                    entity,
                    ServerboundMovePlayerPos { pos, flags },
                ));
                super::criticals::end_move(commands, entity);
            }
        };
        send(&mut commands, &trip.out);
        commands.trigger(SendGamePacketEvent::new(
            entity,
            ServerboundAttack {
                entity_id: MinecraftEntityId(request.id),
            },
        ));
        commands.trigger(SendGamePacketEvent::new(entity, ServerboundPunch));
        send(&mut commands, &trip.back);

        since_attack.0 = 0;
        if let Some(&end) = trip.back.last() {
            **last_sent = end;
        }
        module::report(Outcome::Sent);
    }
}

fn find(
    world: &World,
    dimensions: &EntityDimensions,
    start: Vec3,
    request: &Request,
) -> Option<Trip> {
    let (min, max) = request.bounds;
    let spots: Vec<Vec3> = spots(min, max, start)
        .filter(|spot| {
            let eye = [spot.x, spot.y + f64::from(dimensions.eye_height), spot.z];
            box_distance(eye, min, max) <= REACH
                && world.get_block_state(BlockPos::from(*spot)).is_some()
                && free(world, dimensions, *spot)
                && !burns(world, &dimensions.make_bounding_box(*spot))
        })
        .take(SPOTS)
        .collect();
    let end = Vec3::new(start.x, start.y + HAIR, start.z);
    if spots.is_empty() || !free(world, dimensions, end) {
        return None;
    }

    CLIMBS.iter().find_map(|climb| {
        spots.iter().find_map(|&spot| {
            let height = start.y.max(spot.y) + LIFT + climb;
            let over = |at: Vec3| Vec3::new(at.x, height + HAIR, at.z);
            module::fillers(
                request.server,
                start,
                &[over(spot), spot, over(start), start, end],
            )?;

            let mut out = cross(world, dimensions, start, spot, height)?;
            out.push(spot);
            let mut back = cross(world, dimensions, spot, start, height)?;
            back.extend([start, end]);
            let moves: Vec<Vec3> = out.iter().chain(&back).copied().collect();
            let fillers = module::fillers(request.server, start, &moves)?;
            Some(Trip { fillers, out, back })
        })
    })
}

fn spots(min: [f64; 3], max: [f64; 3], from: Vec3) -> impl Iterator<Item = Vec3> {
    let (x, z) = ((min[0] + max[0]) * 0.5, (min[2] + max[2]) * 0.5);
    let (dx, dz) = (from.x - x, from.z - z);
    let length = dx.hypot(dz);
    let (dx, dz) = if length > 1.0e-6 {
        (dx / length, dz / length)
    } else {
        (1.0, 0.0)
    };
    RINGS.into_iter().flat_map(move |ring| {
        let turns = if ring > 0.0 { TURNS.len() } else { 1 };
        TURNS.into_iter().take(turns).flat_map(move |(cos, sin)| {
            let (ox, oz) = ((dx * cos - dz * sin) * ring, (dx * sin + dz * cos) * ring);
            RISES
                .into_iter()
                .map(move |rise| Vec3::new(x + ox, min[1] + rise + HAIR, z + oz))
        })
    })
}

fn cross(
    world: &World,
    dimensions: &EntityDimensions,
    from: Vec3,
    to: Vec3,
    height: f64,
) -> Option<Vec<Vec3>> {
    let up = Vec3::new(from.x, height, from.z);
    let over = Vec3::new(to.x, height + HAIR, to.z);
    let passes = |from: Vec3| {
        way_clear(world, dimensions, from, over)
            && !legs(dimensions, from, over)
                .iter()
                .any(|leg| burns(world, leg))
    };
    if passes(from) {
        return Some(vec![over]);
    }
    (free(world, dimensions, up) && passes(up)).then(|| vec![up, over])
}

fn free(world: &World, dimensions: &EntityDimensions, at: Vec3) -> bool {
    let body = dimensions.make_bounding_box(at).deflate_all(1.0e-7);
    get_block_collisions(world, &body)
        .iter()
        .all(|shape| shape.is_empty())
}
