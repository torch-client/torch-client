use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::{LookDirection, Physics, Position};
use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea_core::aabb::Aabb;
use azalea_core::direction::Axis;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::BlockKind;
use azalea_world::World;

use crate::modules::auto_web::corners;
use crate::modules::roll;
use crate::modules::sent::{Look, box_distance, centre, view_vector};
use crate::play::module_hooks::spear_kill::way_clear;
use crate::util::combat::clear;
use crate::util::lead::{in_web, peril};

const TRIES: usize = 24;
const BEHIND: usize = 16;
const SLACK: f64 = 0.5;
const STEP_SLACK: f64 = 0.3;
const BAND: f64 = 0.5;
const NEAREST: f64 = 0.5;
const SHORTEST: f64 = 1.0;
const LONGEST: f64 = 9.0;
const UP: f64 = 1.0;
const DOWN: f64 = 3.0;
const LIFT: f64 = 1.0e-3;
const STANDING: f64 = -0.0784;

pub(super) fn hop(bot: &Client, target: AzEntity, range: f64) -> bool {
    let Some((spot, body)) = find(bot, target, range) else {
        return false;
    };
    {
        let mut ecs = bot.ecs.write();
        let Some(mut position) = ecs.get_mut::<Position>(bot.entity) else {
            return false;
        };
        *position = Position::new(spot);
        if let Some(mut physics) = ecs.get_mut::<Physics>(bot.entity) {
            physics.set_old_pos(Position::new(spot));
            physics.velocity = Vec3::new(0.0, STANDING, 0.0);
            physics.bounding_box = body;
        }
    }
    #[cfg(feature = "audio")]
    crate::play::player_sounds::forget_step_origin();
    true
}

fn find(bot: &Client, target: AzEntity, range: f64) -> Option<(Vec3, Aabb)> {
    let at = **bot.component::<Position>().ok()?;
    let grounded = bot.component::<Physics>().ok()?.on_ground();
    let dimensions = bot.component::<EntityDimensions>().ok()?.clone();
    let (min, max) = corners(&bot.entity_component::<Physics>(target).ok()?.bounding_box);
    let facing = bot
        .entity_component::<LookDirection>(target)
        .map_or(0.0, |l| l.y_rot());

    let world = bot.world().ok()?;
    let w = world.read();
    let mid = centre(min, max);
    let half = (max[0] - min[0]) * 0.5;
    let far = (range - SLACK).max(NEAREST);
    let near = (far - BAND).max(NEAREST);
    (0..TRIES).find_map(|i| {
        let arc = if i < BEHIND { 90.0 } else { 180.0 };
        let yaw = facing + 180.0 + (roll(0.0, 2.0) - 1.0) * arc;
        let dir = view_vector(Look { yaw, pitch: 0.0 });
        let out = half / dir[0].abs().max(dir[2].abs()) + f64::from(roll(near as f32, far as f32));
        let spot = floor(
            &w,
            &dimensions,
            mid[0] + dir[0] * out,
            min[1],
            mid[2] + dir[2] * out,
        )?;
        let eye = [spot.x, spot.y + f64::from(dimensions.eye_height), spot.z];
        let body = dimensions.make_bounding_box(spot);
        let good = (SHORTEST..=LONGEST).contains(&at.distance_to(spot))
            && box_distance(eye, min, max) <= far + STEP_SLACK
            && safe(&w, spot, &body)
            && clear(
                &w.chunks,
                Vec3::new(eye[0], eye[1], eye[2]),
                Vec3::new(mid[0], mid[1], mid[2]),
            )
            && reachable(&w, &dimensions, at, spot, grounded);
        good.then_some((spot, body))
    })
}

fn floor(w: &World, dimensions: &EntityDimensions, x: f64, level: f64, z: f64) -> Option<Vec3> {
    let foot = dimensions.make_bounding_box(Vec3::new(x, level, z));
    let column = Aabb {
        min: Vec3::new(foot.min.x, level - DOWN, foot.min.z),
        max: Vec3::new(foot.max.x, level + UP, foot.max.z),
    };
    let mut tops: Vec<f64> = get_block_collisions(w, &column)
        .iter()
        .filter(|shape| !shape.is_empty())
        .map(|shape| shape.max(Axis::Y))
        .filter(|&top| top <= level + UP)
        .collect();
    tops.sort_by(|a, b| b.total_cmp(a));
    tops.into_iter()
        .map(|top| Vec3::new(x, top + LIFT, z))
        .find(|&spot| {
            let body = dimensions.make_bounding_box(spot);
            get_block_collisions(w, &body)
                .iter()
                .all(|shape| shape.is_empty())
        })
}

fn safe(w: &World, spot: Vec3, body: &Aabb) -> bool {
    let body = corners(body);
    let wet = w
        .get_block_state(BlockPos::from(spot))
        .is_some_and(|b| BlockKind::from(b) == BlockKind::Water);
    !wet && !in_web(w, &body) && peril(w, &[body]) <= 0.0
}

fn reachable(
    w: &World,
    dimensions: &EntityDimensions,
    from: Vec3,
    to: Vec3,
    grounded: bool,
) -> bool {
    let over = if grounded { to.y.max(from.y) } else { to.y };
    let via = Vec3::new(to.x, over, to.z);
    way_clear(w, dimensions, from, via) && way_clear(w, dimensions, via, to)
}
