pub mod auto_jump;
mod blocks;
mod discrete_voxel_shape;
pub mod entity_collisions;
mod mergers;
mod shape;
mod shape_offset;
pub mod sturdy;
pub mod world_collisions;

use std::{collections::HashSet, ops::Add, sync::LazyLock};

use azalea_block::{BlockState, BlockTrait, fluid_state::FluidState};
use azalea_core::{
    aabb::Aabb,
    direction::Axis,
    math::{self, EPSILON},
    position::{BlockPos, Vec3},
};
use azalea_entity::{
    ActiveEffects, Attributes, Jumping, LookDirection, OnClimbable, Physics, PlayerAbilities, Pose,
    Position, metadata::Sprinting,
};
use azalea_registry::{builtin::BlockKind, tags::blocks::SUPPRESSES_BOUNCE};
use azalea_world::{ChunkStorage, World, WorldBorder};
use bevy_ecs::{component::Component, entity::Entity, world::Mut};
pub use blocks::BlockWithShape;
pub use discrete_voxel_shape::*;
use entity_collisions::{
    CollidableEntityQuery, VehicleCollisions, get_entity_collisions,
    get_entity_collisions_matching,
};
pub use shape::*;
pub use sturdy::{is_face_sturdy, is_solid};
use tracing::warn;

use self::world_collisions::{PowderSnowCollision, get_block_collisions_with};
use crate::{
    block_speed_factor, client_movement::ClientMovementState,
    collision::entity_collisions::AabbQuery, compute_modified_friction,
    get_block_pos_below_that_affects_movement,
    travel::{effective_gravity, no_collision_with},
};

#[derive(Clone, Component, Debug, Default)]
pub struct MovingBlocks {
    pub cells: HashSet<BlockPos>,
    pub boxes: Vec<(BlockPos, Aabb)>,
}

impl MovingBlocks {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn covers(&self, pos: BlockPos) -> bool {
        self.cells.contains(&pos)
    }
}

pub(crate) fn block_state_with(
    world: &World,
    moving: Option<&MovingBlocks>,
    pos: BlockPos,
) -> BlockState {
    if moving.is_some_and(|moving| moving.covers(pos)) {
        return BlockState::AIR;
    }
    world.get_block_state(pos).unwrap_or_default()
}

#[derive(Clone, Copy, Debug)]
pub struct BorderSource<'a> {
    pub border: &'a WorldBorder,
    pub x: f64,
    pub z: f64,
}

impl<'a> BorderSource<'a> {
    pub fn at(border: Option<&'a WorldBorder>, x: f64, z: f64) -> Option<Self> {
        Some(Self { border: border?, x, z })
    }

    pub fn collision(self, aabb: &Aabb) -> Option<VoxelShape> {
        self.border
            .is_inside_close_to_border(self.x, self.z, aabb)
            .then(|| world_border_shape(self.border))
    }
}

fn world_border_shape(border: &WorldBorder) -> VoxelShape {
    let [min_x, max_x, min_z, max_z] = border.collision_bounds();
    let mut cells = BitSetDiscreteVoxelShape::new(3, 1, 3);
    for x in 0..3 {
        for z in 0..3 {
            if (x, z) != (1, 1) {
                cells.fill(x, 0, z);
            }
        }
    }
    let (lo, hi) = (f64::NEG_INFINITY, f64::INFINITY);
    VoxelShape::Array(ArrayVoxelShape::new(
        DiscreteVoxelShape::BitSet(cells),
        [lo, min_x, max_x, hi].into(),
        [lo, hi].into(),
        [lo, min_z, max_z, hi].into(),
    ))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MoverType {
    Own,
    Player,
    Piston,
    ShulkerBox,
    Shulker,
}

impl MoveCtx<'_, '_, '_, '_> {
    fn powder_snow(&self) -> PowderSnowCollision {
        PowderSnowCollision {
            walkable: self.powder_snow_walkable,
            descending: self.physics_state.is_some_and(|state| state.trying_to_crouch),
            entity_bottom: self.position.y,
            fall_distance: self.physics.fall_distance,
            stands_on_lava: self.stands_on_lava,
            has_entity: true,
        }
    }

    pub(crate) fn border_source(&self) -> Option<BorderSource<'_>> {
        BorderSource::at(self.border, self.position.x, self.position.z)
    }
}

fn collide(ctx: &MoveCtx, movement: Vec3) -> Vec3 {
    let moving = ctx.moving;
    let powder_snow = ctx.powder_snow();
    let border = ctx.border_source();
    let entity_bounding_box = ctx.physics.bounding_box;
    let swept = entity_bounding_box
        .expand_towards(movement)
        .expand_towards(Vec3::new(0., f64::from(get_max_up_step(ctx.attributes)), 0.));
    let entity_collisions = match &ctx.vehicle_collisions {
        Some(vehicle) => get_entity_collisions_matching(
            ctx.world,
            &swept,
            Some(ctx.source_entity),
            ctx.aabb_query,
            &|entity| vehicle.collides_with(entity),
        ),
        None => get_entity_collisions(
            ctx.world,
            &swept,
            Some(ctx.source_entity),
            ctx.aabb_query,
            ctx.collidable_entity_query,
        ),
    };
    let world = ctx.world;
    let collided_delta = if movement.length_squared() == 0.0 {
        movement
    } else {
        collide_bounding_box(
            movement,
            &entity_bounding_box,
            world,
            &entity_collisions,
            powder_snow,
            border,
            moving,
        )
    };

    let x_collision = movement.x != collided_delta.x;
    let y_collision = movement.y != collided_delta.y;
    let z_collision = movement.z != collided_delta.z;

    let on_ground = ctx.physics.on_ground() || y_collision && movement.y < 0.;

    let max_up_step = f64::from(get_max_up_step(ctx.attributes));
    if max_up_step > 0. && on_ground && (x_collision || z_collision) {
        let mut step_to_delta = collide_bounding_box(
            movement.with_y(max_up_step),
            &entity_bounding_box,
            world,
            &entity_collisions,
            powder_snow,
            border,
            moving,
        );
        let directly_up_delta = collide_bounding_box(
            Vec3::ZERO.with_y(max_up_step),
            &entity_bounding_box.expand_towards(Vec3::new(movement.x, 0., movement.z)),
            world,
            &entity_collisions,
            powder_snow,
            border,
            moving,
        );
        if directly_up_delta.y < max_up_step {
            let target_movement = collide_bounding_box(
                movement.with_y(0.),
                &entity_bounding_box.move_relative(directly_up_delta),
                world,
                &entity_collisions,
                powder_snow,
                border,
                moving,
            )
            .add(directly_up_delta);
            if target_movement.horizontal_distance_squared()
                > step_to_delta.horizontal_distance_squared()
            {
                step_to_delta = target_movement;
            }
        }

        if step_to_delta.horizontal_distance_squared()
            > collided_delta.horizontal_distance_squared()
        {
            return step_to_delta.add(collide_bounding_box(
                Vec3::ZERO.with_y(-step_to_delta.y + movement.y),
                &entity_bounding_box.move_relative(step_to_delta),
                world,
                &entity_collisions,
                powder_snow,
                border,
                moving,
            ));
        }
    }

    collided_delta
}

pub struct MoveCtx<'world, 'state, 'a, 'b> {
    pub mover_type: MoverType,
    pub world: &'a World,
    pub position: Mut<'a, Position>,
    pub physics: &'a mut Physics,
    pub source_entity: Entity,
    pub aabb_query: &'a AabbQuery<'world, 'state, 'b>,
    pub collidable_entity_query: &'a CollidableEntityQuery<'world, 'state>,
    pub vehicle_collisions: Option<VehicleCollisions<'a, 'world, 'state>>,
    pub physics_state: Option<&'a ClientMovementState>,
    pub attributes: &'a Attributes,
    pub abilities: Option<&'a PlayerAbilities>,
    pub active_effects: Option<&'a ActiveEffects>,
    pub powder_snow_walkable: bool,
    pub stands_on_lava: bool,
    pub fall_flying: bool,
    pub border: Option<&'a WorldBorder>,
    pub moving: Option<&'a MovingBlocks>,

    pub direction: LookDirection,
    pub sprinting: Sprinting,
    pub on_climbable: OnClimbable,
    pub pose: Option<Pose>,
    pub jumping: Jumping,

    pub no_physics: bool,
}

pub fn move_colliding(ctx: &mut MoveCtx, mut movement: Vec3) {

    if ctx.no_physics {
        let position = &mut ctx.position;
        ***position = Vec3 {
            x: position.x + movement.x,
            y: position.y + movement.y,
            z: position.z + movement.z,
        };
        ctx.physics.horizontal_collision = false;
        ctx.physics.vertical_collision = false;
        ctx.physics.set_on_ground(false);
        return;
    }

    let stuck = ctx.physics.stuck_speed_multiplier;
    if stuck.length_squared() > 1.0e-7 {
        if ctx.mover_type != MoverType::Piston {
            movement = Vec3 {
                x: movement.x * stuck.x,
                y: movement.y * stuck.y,
                z: movement.z * stuck.z,
            };
        }
        ctx.physics.stuck_speed_multiplier = Vec3::ZERO;
        ctx.physics.velocity = Vec3::ZERO;
    }

    movement = maybe_back_off_from_edge(ctx, movement);
    let collide_result = collide(ctx, movement);

    let shift_key_down = is_shift_key_down(ctx);
    let x_collision = !math::equal(movement.x, collide_result.x);
    let z_collision = !math::equal(movement.z, collide_result.z);
    let horizontal_collision = x_collision || z_collision;
    let vertical_collision = movement.y != collide_result.y;
    let restitution = if (movement.y.abs() > 0. && vertical_collision) || horizontal_collision {
        Some(Restitution::of(ctx, shift_key_down))
    } else {
        None
    };

    let move_distance_sqr = collide_result.length_squared();

    let position = &mut ctx.position;
    let physics = &mut *ctx.physics;
    let world = ctx.world;

    if move_distance_sqr > EPSILON || movement.length_squared() - move_distance_sqr < EPSILON {

        let new_pos = {
            Vec3 {
                x: position.x + collide_result.x,
                y: position.y + collide_result.y,
                z: position.z + collide_result.z,
            }
        };

        if new_pos != ***position {
            ***position = new_pos;
        }
    }

    physics.horizontal_collision = horizontal_collision;
    physics.vertical_collision = vertical_collision;
    let on_ground = vertical_collision && movement.y < 0.;
    physics.set_on_ground(on_ground);

    physics.minor_horizontal_collision =
        horizontal_collision && is_horizontal_collision_minor(physics, ctx.direction, collide_result);

    let block_pos_below = azalea_entity::on_pos_legacy(&world.chunks, **position);
    let block_state_below = block_state_with(world, ctx.moving, block_pos_below);

    check_fall_damage(
        physics,
        collide_result.y,
        block_state_below,
        block_pos_below,
    );

    if let Some(restitution) = restitution {
        restitute_movement_after_collisions(
            physics,
            &restitution,
            block_state_below,
            x_collision,
            z_collision,
            vertical_collision,
            on_ground,
            collide_result,
        );
    }

    let flying = ctx.fall_flying || ctx.abilities.is_some_and(|a| a.flying);
    let speed_factor = if flying {
        1.0
    } else {
        block_speed_factor_with(world, ctx.moving, ***position, ctx.attributes)
    };
    if speed_factor != 1.0 {
        physics.velocity.x *= f64::from(speed_factor);
        physics.velocity.z *= f64::from(speed_factor);
    }

}

pub(crate) fn is_shift_key_down(ctx: &MoveCtx) -> bool {
    ctx.physics_state
        .map_or(ctx.pose == Some(Pose::Crouching), |state| state.trying_to_crouch)
}

struct Restitution {
    suppressing_bounce: bool,
    entity_bounciness: f64,
    gravity: f64,
    air_drag: f64,
    living: bool,
}

impl Restitution {
    fn of(ctx: &MoveCtx, shift_key_down: bool) -> Self {
        if ctx.vehicle_collisions.is_none() {
            Self {
                suppressing_bounce: shift_key_down,
                entity_bounciness: ctx.attributes.bounciness_value(),
                gravity: effective_gravity(ctx),
                air_drag: f64::from(compute_modified_friction(
                    0.98,
                    ctx.attributes.air_drag_modifier_value() as f32,
                )),
                living: true,
            }
        } else {
            Self {
                suppressing_bounce: shift_key_down,
                entity_bounciness: 0.,
                gravity: 0.04,
                air_drag: 1.0,
                living: false,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn restitute_movement_after_collisions(
    physics: &mut Physics,
    mover: &Restitution,
    effect_state: BlockState,
    x_collision: bool,
    z_collision: bool,
    vertical_collision: bool,
    vertical_collision_below: bool,
    movement: Vec3,
) {
    let mut restitution = if mover.suppressing_bounce {
        0.
    } else {
        mover.entity_bounciness
    };
    let current = physics.velocity;
    let mut after = current;
    if x_collision {
        after.x = -current.x * restitution;
    }
    if z_collision {
        after.z = -current.z * restitution;
    }

    if vertical_collision {
        if vertical_collision_below {
            #[allow(clippy::neg_cmp_op_on_partial_ord)]
            let bounces = !(-current.y <= mover.gravity)
                && !mover.suppressing_bounce
                && !SUPPRESSES_BOUNCE.contains(&BlockKind::from(effect_state));
            restitution = if bounces {
                f64::max(restitution, block_bounciness(effect_state, mover.living))
            } else {
                0.
            };
        }

        let (gravity_compensation, effective_drag) = if restitution > 0. {
            let portion_with_movement = movement.y / current.y;
            (
                portion_with_movement * mover.gravity,
                math::lerp(portion_with_movement, 1., mover.air_drag),
            )
        } else {
            (0., 1.)
        };
        after.y = (gravity_compensation - current.y) * effective_drag * restitution;
    }

    physics.velocity = after;
}

fn block_bounciness(state: BlockState, living: bool) -> f64 {
    let mut bounciness = Box::<dyn BlockTrait>::from(state)
        .behavior()
        .bounce_restitution;
    if !living {
        bounciness *= 0.8;
    }
    f64::from(bounciness)
}

fn is_horizontal_collision_minor(
    physics: &Physics,
    direction: LookDirection,
    movement: Vec3,
) -> bool {
    const MIN_LENGTH_SQR: f64 = 9.999999747378752e-6;
    const MINOR_ANGLE: f64 = 0.13962633907794952;

    let y_rot = direction.y_rot() * 0.017453292;
    let (sin, cos) = (f64::from(math::sin(y_rot)), f64::from(math::cos(y_rot)));
    let wanted_x = f64::from(physics.x_acceleration) * cos - f64::from(physics.z_acceleration) * sin;
    let wanted_z = f64::from(physics.z_acceleration) * cos + f64::from(physics.x_acceleration) * sin;

    let wanted_sqr = wanted_x * wanted_x + wanted_z * wanted_z;
    let moved_sqr = movement.x * movement.x + movement.z * movement.z;
    if wanted_sqr < MIN_LENGTH_SQR || moved_sqr < MIN_LENGTH_SQR {
        return false;
    }

    let dot = wanted_x * movement.x + wanted_z * movement.z;
    f64::acos(dot / f64::sqrt(wanted_sqr * moved_sqr)) < MINOR_ANGLE
}

pub fn block_speed_factor_for(world: &World, position: Vec3, attributes: &Attributes) -> f32 {
    block_speed_factor_with(world, None, position, attributes)
}

pub fn block_speed_factor_with(
    world: &World,
    moving: Option<&MovingBlocks>,
    position: Vec3,
    attributes: &Attributes,
) -> f32 {
    let here = BlockKind::from(block_state_with(world, moving, BlockPos::from(position)));
    let factor = block_speed_factor(here);

    let factor = if factor == 1.0 && !matches!(here, BlockKind::Water | BlockKind::BubbleColumn) {
        let below = get_block_pos_below_that_affects_movement(Position::new(position));
        block_speed_factor(BlockKind::from(block_state_with(world, moving, below)))
    } else {
        factor
    };

    if factor == 1.0 {
        return 1.0;
    }
    let efficiency = attributes.movement_efficiency.calculate() as f32;
    factor + efficiency * (1.0 - factor)
}

fn check_fall_damage(
    physics: &mut Physics,
    delta_y: f64,
    _block_state_below: BlockState,
    _block_pos_below: BlockPos,
) {
    if !physics.is_in_water() && delta_y < 0. {
        physics.fall_distance -= delta_y as f32 as f64;
    }

    if physics.on_ground() {

        physics.fall_distance = 0.;
    }
}

fn maybe_back_off_from_edge(move_ctx: &mut MoveCtx, mut movement: Vec3) -> Vec3 {
    let is_staying_on_ground_surface = move_ctx.physics_state.is_some_and(|s| s.trying_to_crouch);
    let max_up_step = get_max_up_step(move_ctx.attributes);

    let fall_ctx = CanFallAtLeastCtx {
        physics: move_ctx.physics,
        world: move_ctx.world,
        source_entity: move_ctx.source_entity,
        aabb_query: move_ctx.aabb_query,
        collidable_entity_query: move_ctx.collidable_entity_query,
        powder_snow: move_ctx.powder_snow(),
        border: move_ctx.border_source(),
        moving: move_ctx.moving,
    };

    let Some(abilities) = move_ctx.abilities else {
        return movement;
    };

    let is_backing_off = !abilities.flying
        && movement.y <= 0.
        && matches!(move_ctx.mover_type, MoverType::Own | MoverType::Player)
        && is_staying_on_ground_surface
        && is_above_ground(&fall_ctx, max_up_step);
    if !is_backing_off {
        return movement;
    }

    let min_movement = 0.05;
    let min_movement_x = movement.x.signum() * min_movement;
    let min_movement_z = movement.z.signum() * min_movement;

    while movement.x != 0. && can_fall_at_least(&fall_ctx, movement.x, 0., max_up_step as f64) {
        if movement.x.abs() <= min_movement {
            movement.x = 0.;
            break;
        }

        movement.x -= min_movement_x
    }
    while movement.z != 0. && can_fall_at_least(&fall_ctx, 0., movement.z, max_up_step as f64) {
        if movement.z.abs() <= min_movement {
            movement.z = 0.;
            break;
        }

        movement.z -= min_movement_z
    }
    while movement.x != 0.0
        && movement.z != 0.0
        && can_fall_at_least(&fall_ctx, movement.x, movement.z, max_up_step as f64)
    {
        if movement.x.abs() <= min_movement {
            movement.x = 0.;
        } else {
            movement.x -= min_movement_x;
        }
        if movement.z.abs() <= min_movement {
            movement.z = 0.;
        } else {
            movement.z -= min_movement_z;
        }
    }

    movement
}

fn get_max_up_step(attributes: &Attributes) -> f32 {
    attributes.step_height.calculate() as f32
}

fn is_above_ground(ctx: &CanFallAtLeastCtx, max_up_step: f32) -> bool {
    ctx.physics.on_ground()
        && ctx.physics.fall_distance < max_up_step as f64
        && !can_fall_at_least(ctx, 0., 0., max_up_step as f64 - ctx.physics.fall_distance)
}

pub struct CanFallAtLeastCtx<'world, 'state, 'a, 'b> {
    physics: &'a Physics,
    world: &'a World,
    source_entity: Entity,
    aabb_query: &'a AabbQuery<'world, 'state, 'b>,
    collidable_entity_query: &'a CollidableEntityQuery<'world, 'state>,
    powder_snow: PowderSnowCollision,
    border: Option<BorderSource<'a>>,
    moving: Option<&'a MovingBlocks>,
}

fn can_fall_at_least(
    ctx: &CanFallAtLeastCtx,
    delta_x: f64,
    delta_z: f64,
    max_up_step: f64,
) -> bool {
    let aabb = ctx.physics.bounding_box;
    let aabb = Aabb {
        min: Vec3 {
            x: aabb.min.x + EPSILON + delta_x,
            y: aabb.min.y - max_up_step - EPSILON,
            z: aabb.min.z + EPSILON + delta_z,
        },
        max: Vec3 {
            x: aabb.max.x - EPSILON + delta_x,
            y: aabb.min.y,
            z: aabb.max.z - EPSILON + delta_z,
        },
    };
    no_collision_with(
        ctx.world,
        Some(ctx.source_entity),
        ctx.aabb_query,
        ctx.collidable_entity_query,
        ctx.border,
        &aabb,
        false,
        ctx.powder_snow,
        ctx.moving,
    )
}

fn collide_bounding_box(
    movement: Vec3,
    entity_bounding_box: &Aabb,
    world: &World,
    entity_collisions: &[VoxelShape],
    powder_snow: PowderSnowCollision,
    border: Option<BorderSource>,
    moving: Option<&MovingBlocks>,
) -> Vec3 {
    let mut collision_boxes: Vec<VoxelShape> = Vec::with_capacity(entity_collisions.len() + 1);

    if !entity_collisions.is_empty() {
        collision_boxes.extend_from_slice(entity_collisions);
    }

    let swept = entity_bounding_box.expand_towards(movement);
    if let Some(shape) = border.and_then(|b| b.collision(&swept)) {
        collision_boxes.push(shape);
    }

    let block_collisions = get_block_collisions_with(world, &swept, powder_snow, moving);
    collision_boxes.extend(block_collisions);
    collide_with_shapes(movement, *entity_bounding_box, &collision_boxes)
}

fn collide_with_shapes(
    mut movement: Vec3,
    mut entity_box: Aabb,
    collision_boxes: &[VoxelShape],
) -> Vec3 {
    if collision_boxes.is_empty() {
        return movement;
    }

    if movement.y != 0. {
        movement.y = Shapes::collide(Axis::Y, &entity_box, collision_boxes, movement.y);
        if movement.y != 0. {
            entity_box = entity_box.move_relative(Vec3::new(0., movement.y, 0.));
        }
    }

    let more_z_movement = movement.x.abs() < movement.z.abs();

    if more_z_movement && movement.z != 0. {
        movement.z = Shapes::collide(Axis::Z, &entity_box, collision_boxes, movement.z);
        if movement.z != 0. {
            entity_box = entity_box.move_relative(Vec3::new(0., 0., movement.z));
        }
    }

    if movement.x != 0. {
        movement.x = Shapes::collide(Axis::X, &entity_box, collision_boxes, movement.x);
        if movement.x != 0. {
            entity_box = entity_box.move_relative(Vec3::new(movement.x, 0., 0.));
        }
    }

    if !more_z_movement && movement.z != 0. {
        movement.z = Shapes::collide(Axis::Z, &entity_box, collision_boxes, movement.z);
    }

    movement
}

pub fn fluid_shape(fluid: &FluidState, world: &ChunkStorage, pos: BlockPos) -> &'static VoxelShape {
    if fluid.amount == 9 {
        let fluid_state_above = world.get_fluid_state(pos.up(1)).unwrap_or_default();
        if fluid_state_above.kind == fluid.kind {
            return &BLOCK_SHAPE;
        }
    }
    if fluid.amount > 9 {
        warn!("Tried to calculate shape for fluid with height > 9: {fluid:?} at {pos}");
        return &EMPTY_SHAPE;
    }

    static FLUID_SHAPES: LazyLock<[VoxelShape; 10]> = LazyLock::new(|| {
        [
            calculate_shape_for_fluid(0),
            calculate_shape_for_fluid(1),
            calculate_shape_for_fluid(2),
            calculate_shape_for_fluid(3),
            calculate_shape_for_fluid(4),
            calculate_shape_for_fluid(5),
            calculate_shape_for_fluid(6),
            calculate_shape_for_fluid(7),
            calculate_shape_for_fluid(8),
            calculate_shape_for_fluid(9),
        ]
    });

    &FLUID_SHAPES[fluid.amount as usize]
}
fn calculate_shape_for_fluid(amount: u8) -> VoxelShape {
    box_shape(0.0, 0.0, 0.0, 1.0, (f32::from(amount) / 9.0) as f64, 1.0)
}

pub fn legacy_blocks_motion(block: BlockState) -> bool {
    if block == BlockState::AIR {
        return false;
    }

    let registry_block = BlockKind::from(block);
    legacy_calculate_solid(block)
        && registry_block != BlockKind::Cobweb
        && registry_block != BlockKind::BambooSapling
}

pub fn legacy_calculate_solid(block: BlockState) -> bool {
    let block_trait = Box::<dyn BlockTrait>::from(block);
    if let Some(solid) = block_trait.behavior().force_solid {
        return solid;
    }

    let shape = block.base_collision_shape();
    if shape.is_empty() {
        return false;
    }
    let bounds = shape.bounds();
    bounds.size() >= 0.7291666666666666 || bounds.get_size(Axis::Y) >= 1.0
}
