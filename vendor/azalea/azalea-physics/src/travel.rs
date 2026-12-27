use azalea_block::{BlockTrait, fluid_state::{FluidKind, FluidState}};
use azalea_core::{
    aabb::Aabb,
    game_type::GameMode,
    math,
    position::{BlockPos, Vec3},
};
use azalea_entity::{
    ActiveEffects, Attributes, HasClientLoaded, Jumping, LocalEntity, LookDirection, OnClimbable,
    Physics, PlayerAbilities, Pose, Position,
    inventory::Inventory,
    metadata::{FallFlying, Sprinting, Swimming},
    move_relative, view_vector,
};
use azalea_inventory::components::EquipmentSlot;
use azalea_registry::builtin::{ItemKind, MobEffect};
use azalea_world::{World, WorldBorder, WorldName, Worlds};
use bevy_ecs::prelude::*;

use crate::{
    client_movement::ClientMovementState,
    collision::{
        BorderSource, MoveCtx, MoverType, MovingBlocks, Shapes,
        auto_jump::update_auto_jump,
        block_state_with,
        entity_collisions::{AabbQuery, CollidableEntityQuery, get_entity_collisions_matching},
        move_colliding,
        world_collisions::{
            PowderSnowCollision, get_block_and_liquid_collisions, get_block_collisions_with,
        },
    },
    compute_modified_friction, get_block_pos_below_that_affects_movement,
    handle_relative_friction_and_calculate_movement,
};

static FULL_WATER_EFFICIENCY: std::sync::OnceLock<fn() -> bool> = std::sync::OnceLock::new();

pub fn set_full_water_efficiency_hook(hook: fn() -> bool) -> Result<(), fn() -> bool> {
    FULL_WATER_EFFICIENCY.set(hook)
}

type GlideMoveHook = fn(&World, Vec3, Vec3) -> Option<Vec3>;
static GLIDE_MOVE: std::sync::OnceLock<GlideMoveHook> = std::sync::OnceLock::new();

pub fn set_glide_move_hook(hook: GlideMoveHook) -> Result<(), GlideMoveHook> {
    GLIDE_MOVE.set(hook)
}

#[allow(clippy::type_complexity)]
pub fn travel(
    mut query: Query<
        (
            Entity,
            &Attributes,
            &WorldName,
            &OnClimbable,
            &Jumping,
            Option<&ClientMovementState>,
            Option<&Sprinting>,
            Option<&Swimming>,
            Option<&Pose>,
            Option<&PlayerAbilities>,
            Option<&GameMode>,
            (
                Option<&ActiveEffects>,
                Option<&Inventory>,
                Option<&FallFlying>,
                Option<&WorldBorder>,
                Option<&MovingBlocks>,
            ),
            &mut Physics,
            &mut LookDirection,
            &mut Position,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    worlds: Res<Worlds>,
    aabb_query: AabbQuery,
    collidable_entity_query: CollidableEntityQuery,
) {
    for (
        entity,
        attributes,
        world_name,
        on_climbable,
        jumping,
        physics_state,
        sprinting,
        swimming,
        pose,
        abilities,
        gamemode,
        (active_effects, inventory, fall_flying, border, moving),
        mut physics,
        direction,
        position,
    ) in &mut query
    {
        let Some(world_lock) = worlds.get(world_name) else {
            continue;
        };
        let world = world_lock.read();

        let sprinting = *sprinting.unwrap_or(&Sprinting(false));
        let start = **position;

        let mut ctx = MoveCtx {
            mover_type: MoverType::Own,
            world: &world,
            position,
            physics: &mut physics,
            source_entity: entity,
            aabb_query: &aabb_query,
            collidable_entity_query: &collidable_entity_query,
            vehicle_collisions: None,
            physics_state,
            attributes,
            abilities,
            active_effects,
            powder_snow_walkable: wearing_leather_boots(inventory),
            stands_on_lava: false,
            fall_flying: fall_flying.is_some_and(|flying| **flying),
            border,
            moving,
            direction: *direction,
            sprinting,
            on_climbable: *on_climbable,
            pose: pose.copied(),
            jumping: *jumping,
            no_physics: matches!(gamemode, Some(GameMode::Spectator)),
        };

        if has_effect(&ctx, MobEffect::SlowFalling) || has_effect(&ctx, MobEffect::Levitation) {
            ctx.physics.reset_fall_distance();
        }

        if swimming.is_some_and(|s| **s) {
            apply_swim_pitch(&mut ctx);
        }

        travel_ctx(&mut ctx);
        update_auto_jump(&mut ctx, start);
    }
}

pub fn wearing_leather_boots(inventory: Option<&Inventory>) -> bool {
    inventory
        .and_then(|inventory| inventory.get_equipment(EquipmentSlot::Feet))
        .is_some_and(|boots| boots.kind() == ItemKind::LeatherBoots)
}

pub fn travel_ctx(ctx: &mut MoveCtx) {
    let standing_on_fluid = ctx.stands_on_lava
        && ctx
            .world
            .get_fluid_state(BlockPos::from(*ctx.position))
            .is_some_and(|fluid| fluid.kind == FluidKind::Lava);
    let affected_by_fluids = !ctx.abilities.is_some_and(|abilities| abilities.flying);
    if (ctx.physics.is_in_water() || ctx.physics.is_in_lava())
        && affected_by_fluids
        && !standing_on_fluid
    {
        travel_in_fluid(ctx);
    } else if ctx.fall_flying {
        travel_fall_flying(ctx);
    } else {
        travel_in_air(ctx);
    }
}

fn travel_fall_flying(ctx: &mut MoveCtx) {
    if *ctx.on_climbable {
        travel_in_air(ctx);
        return;
    }

    ctx.physics.velocity = update_fall_flying_movement(ctx);
    let velocity = ctx.physics.velocity;
    let movement = GLIDE_MOVE
        .get()
        .and_then(|hook| hook(ctx.world, **ctx.position, velocity))
        .unwrap_or(velocity);
    move_colliding(ctx, movement);

}

fn update_fall_flying_movement(ctx: &MoveCtx) -> Vec3 {
    let look = view_vector(ctx.direction);
    let lean = ctx.direction.x_rot() * 0.017453292;
    let look_horizontal = f64::sqrt(look.x * look.x + look.z * look.z);

    let mut movement = ctx.physics.velocity;
    let move_horizontal = movement.horizontal_distance();
    let gravity = effective_gravity(ctx);
    let lift = f64::cos(f64::from(lean)).powi(2);

    movement.y += gravity * (-1.0 + lift * 0.75);

    if movement.y < 0. && look_horizontal > 0. {
        let convert = movement.y * -0.1 * lift;
        movement.x += look.x * convert / look_horizontal;
        movement.y += convert;
        movement.z += look.z * convert / look_horizontal;
    }

    if lean < 0. && look_horizontal > 0. {
        let convert = move_horizontal * f64::from(-math::sin(lean)) * 0.04;
        movement.x -= look.x * convert / look_horizontal;
        movement.y += convert * 3.2;
        movement.z -= look.z * convert / look_horizontal;
    }

    if look_horizontal > 0. {
        movement.x += (look.x / look_horizontal * move_horizontal - movement.x) * 0.1;
        movement.z += (look.z / look_horizontal * move_horizontal - movement.z) * 0.1;
    }

    Vec3 {
        x: movement.x * 0.9900000095367432,
        y: movement.y * 0.9800000190734863,
        z: movement.z * 0.9900000095367432,
    }
}

fn apply_swim_pitch(ctx: &mut MoveCtx) {
    let look_y = view_vector(ctx.direction).y;
    let multiplier = if look_y < -0.2 { 0.085 } else { 0.06 };

    let head_pos = BlockPos::new(
        ctx.position.x.floor() as i32,
        (ctx.position.y + 1.0 - 0.1).floor() as i32,
        ctx.position.z.floor() as i32,
    );
    let head_in_fluid = ctx
        .world
        .get_fluid_state(head_pos)
        .is_some_and(|f| f.kind != FluidKind::Empty);

    if look_y <= 0.0 || *ctx.jumping || head_in_fluid {
        let velocity = ctx.physics.velocity;
        ctx.physics.velocity.y += (look_y - velocity.y) * multiplier;
    }
}

fn travel_in_air(ctx: &mut MoveCtx) {
    let block_pos_below = get_block_pos_below_that_affects_movement(*ctx.position);

    let block_state_below = ctx.world.chunks.get_block_state(block_pos_below);
    let chunk_below_loaded = block_state_below.is_some()
        || block_pos_below.y < ctx.world.chunks.min_y()
        || block_pos_below.y >= ctx.world.chunks.min_y() + ctx.world.chunks.height() as i32;
    let block_friction = if ctx.physics.on_ground() {
        let block_below: Box<dyn BlockTrait> =
            block_state_with(ctx.world, ctx.moving, block_pos_below).into();
        compute_modified_friction(
            block_below.behavior().friction,
            ctx.attributes.friction_modifier_value() as f32,
        )
    } else {
        1.0
    };

    let mut movement = handle_relative_friction_and_calculate_movement(ctx, block_friction);

    if let Some(levitation) = ctx
        .active_effects
        .and_then(|effects| effects.get_level(MobEffect::Levitation))
    {
        movement.y += (0.05 * f64::from(levitation + 1) - movement.y) * 0.2;
    } else if chunk_below_loaded {
        movement.y -= effective_gravity(ctx);
    } else if ctx.position.y > f64::from(ctx.world.chunks.min_y()) {
        movement.y = -0.1;
    } else {
        movement.y = 0.;
    }

    let air_drag_modifier = ctx.attributes.air_drag_modifier_value() as f32;
    let friction = block_friction * compute_modified_friction(0.91, air_drag_modifier);
    let vertical_friction = compute_modified_friction(0.98, air_drag_modifier);
    ctx.physics.velocity = Vec3 {
        x: movement.x * f64::from(friction),
        y: movement.y * f64::from(vertical_friction),
        z: movement.z * f64::from(friction),
    };
}

fn travel_in_fluid(ctx: &mut MoveCtx) {
    let moving_down = ctx.physics.velocity.y <= 0.;
    let y = ctx.position.y;
    let gravity = effective_gravity(ctx);

    let acceleration = Vec3::new(
        ctx.physics.x_acceleration as f64,
        ctx.physics.y_acceleration as f64,
        ctx.physics.z_acceleration as f64,
    );

    if ctx.physics.was_touching_water {
        let mut water_movement_speed = if *ctx.sprinting { 0.9 } else { 0.8 };
        let mut speed = 0.02;
        let mut water_efficiency_modifier =
            ctx.attributes.water_movement_efficiency.calculate() as f32;
        if !ctx.physics.on_ground() {
            water_efficiency_modifier *= 0.5;
        }
        if ctx.physics_state.is_some() && FULL_WATER_EFFICIENCY.get().is_some_and(|f| f()) {
            water_efficiency_modifier = 1.0;
        }

        if water_efficiency_modifier > 0. {
            water_movement_speed += (0.54600006 - water_movement_speed) * water_efficiency_modifier;
            speed += (ctx.attributes.movement_speed.calculate() as f32 - speed)
                * water_efficiency_modifier;
        }

        if has_effect(ctx, MobEffect::DolphinsGrace) {
            water_movement_speed = 0.96;
        }

        move_relative(ctx.physics, ctx.direction, speed, acceleration);
        move_colliding(ctx, ctx.physics.velocity);

        let mut new_velocity = ctx.physics.velocity;
        if ctx.physics.horizontal_collision && *ctx.on_climbable {
            new_velocity.y = 0.2;
        }
        new_velocity.x *= water_movement_speed as f64;
        new_velocity.y *= 0.8;
        new_velocity.z *= water_movement_speed as f64;
        ctx.physics.velocity =
            get_fluid_falling_adjusted_movement(gravity, moving_down, new_velocity, ctx.sprinting);
    } else {
        move_relative(ctx.physics, ctx.direction, 0.02, acceleration);
        move_colliding(ctx, ctx.physics.velocity);

        if ctx.physics.lava_fluid_height <= fluid_jump_threshold() {
            ctx.physics.velocity.x *= 0.5;
            ctx.physics.velocity.y *= 0.8;
            ctx.physics.velocity.z *= 0.5;
            let new_velocity = get_fluid_falling_adjusted_movement(
                gravity,
                moving_down,
                ctx.physics.velocity,
                ctx.sprinting,
            );
            ctx.physics.velocity = new_velocity;
        } else {
            ctx.physics.velocity *= 0.5;
        }

        if gravity != 0.0 {
            ctx.physics.velocity.y -= gravity / 4.0;
        }
    }

    let velocity = ctx.physics.velocity;
    if ctx.physics.horizontal_collision
        && is_free(
            ctx.world,
            ctx.source_entity,
            ctx.aabb_query,
            ctx.collidable_entity_query,
            ctx.border_source(),
            ctx.physics.bounding_box,
            velocity.up(0.6).down(ctx.position.y).up(y),
            ctx.moving,
        )
    {
        ctx.physics.velocity.y = 0.3;
    }
}

fn get_fluid_falling_adjusted_movement(
    gravity: f64,
    moving_down: bool,
    new_velocity: Vec3,
    sprinting: Sprinting,
) -> Vec3 {
    if gravity != 0. && !*sprinting {
        let new_y_velocity = if moving_down
            && (new_velocity.y - 0.005).abs() >= 0.003
            && f64::abs(new_velocity.y - gravity / 16.0) < 0.003
        {
            -0.003
        } else {
            new_velocity.y - gravity / 16.0
        };

        Vec3 {
            x: new_velocity.x,
            y: new_y_velocity,
            z: new_velocity.z,
        }
    } else {
        new_velocity
    }
}

fn is_free(
    world: &World,
    source_entity: Entity,
    aabb_query: &AabbQuery,
    collidable_entity_query: &CollidableEntityQuery,
    border: Option<BorderSource>,
    bounding_box: Aabb,
    delta: Vec3,
    moving: Option<&MovingBlocks>,
) -> bool {
    let bounding_box = bounding_box.move_relative(delta);

    no_collision_with(
        world,
        Some(source_entity),
        aabb_query,
        collidable_entity_query,
        border,
        &bounding_box,
        false,
        PowderSnowCollision::default(),
        moving,
    ) && !contains_any_liquid(world, bounding_box)
}

pub fn no_collision(
    world: &World,
    source_entity: Option<Entity>,
    aabb_query: &AabbQuery,
    collidable_entity_query: &CollidableEntityQuery,
    border: Option<BorderSource>,
    aabb: &Aabb,
    include_liquid_collisions: bool,
    powder_snow: PowderSnowCollision,
) -> bool {
    no_collision_with(
        world,
        source_entity,
        aabb_query,
        collidable_entity_query,
        border,
        aabb,
        include_liquid_collisions,
        powder_snow,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn no_collision_with(
    world: &World,
    source_entity: Option<Entity>,
    aabb_query: &AabbQuery,
    collidable_entity_query: &CollidableEntityQuery,
    border: Option<BorderSource>,
    aabb: &Aabb,
    include_liquid_collisions: bool,
    powder_snow: PowderSnowCollision,
    moving: Option<&MovingBlocks>,
) -> bool {
    no_collision_matching(
        world,
        source_entity,
        aabb_query,
        &|entity| collidable_entity_query.get(entity).is_ok(),
        border,
        aabb,
        include_liquid_collisions,
        powder_snow,
        moving,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn no_collision_matching(
    world: &World,
    source_entity: Option<Entity>,
    aabb_query: &AabbQuery,
    can_collide_with: &dyn Fn(Entity) -> bool,
    border: Option<BorderSource>,
    aabb: &Aabb,
    include_liquid_collisions: bool,
    powder_snow: PowderSnowCollision,
    moving: Option<&MovingBlocks>,
) -> bool {
    let collisions = if include_liquid_collisions {
        get_block_and_liquid_collisions(world, aabb)
    } else {
        get_block_collisions_with(world, aabb, powder_snow, moving)
    };

    for collision in collisions {
        if !collision.is_empty() {
            return false;
        }
    }

    if !get_entity_collisions_matching(
        world,
        aabb,
        source_entity,
        aabb_query,
        can_collide_with,
    )
    .is_empty()
    {
        false
    } else if source_entity.is_none() {
        true
    } else {
        let collision = border.and_then(|b| b.collision(aabb));
        if let Some(collision) = collision {
            !Shapes::matches_anywhere(&collision, &aabb.into(), |a, b| a && b)
        } else {
            true
        }
    }
}

fn contains_any_liquid(world: &World, bounding_box: Aabb) -> bool {
    let min = bounding_box.min.to_block_pos_floor();
    let max = bounding_box.max.to_block_pos_ceil();

    for x in min.x..max.x {
        for y in min.y..max.y {
            for z in min.z..max.z {
                let block_state = world
                    .chunks
                    .get_block_state(BlockPos::new(x, y, z))
                    .unwrap_or_default();
                if !FluidState::from(block_state).is_empty() {
                    return true;
                }
            }
        }
    }

    false
}

pub(crate) fn effective_gravity(ctx: &MoveCtx) -> f64 {
    let gravity = ctx.attributes.gravity.calculate();
    if ctx.physics.velocity.y <= 0. && has_effect(ctx, MobEffect::SlowFalling) {
        f64::min(gravity, 0.01)
    } else {
        gravity
    }
}

fn has_effect(ctx: &MoveCtx, effect: MobEffect) -> bool {
    ctx.active_effects.is_some_and(|effects| effects.has(effect))
}

pub fn fluid_jump_threshold() -> f64 {
    0.4
}
