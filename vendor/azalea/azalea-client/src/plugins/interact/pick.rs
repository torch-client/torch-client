use azalea_core::{
    aabb::Aabb,
    direction::Direction,
    game_type::GameMode,
    hit_result::{BlockHitResult, EntityHitResult, HitResult},
    position::Vec3,
};
use azalea_entity::{
    Attributes, Dead, LocalEntity, LookDirection, Physics, Position,
    dimensions::EntityDimensions,
    inventory::Inventory,
    metadata::{
        AbstractBoat, AbstractLiving, AbstractMinecart, ArmorStand,
        ArmorStandMarker, EndCrystal, FallingBlock, InGround, Interaction, ItemFrame,
        LeashKnot, Painting, ShulkerBullet, Tnt,
    },
    view_vector,
};
use azalea_inventory::components::{AttackRange, EquipmentSlot};
use azalea_physics::{
    clip::{BlockShapeType, ClipContext, FluidPickType},
    collision::entity_collisions::{AabbQuery, get_entities},
};
use azalea_registry::builtin::ItemKind;
use azalea_world::{World, WorldName, Worlds};
use bevy_ecs::prelude::*;
use derive_more::{Deref, DerefMut};

use crate::movement::ItemInUse;

#[doc(alias("looking at", "looking at block", "crosshair"))]
#[derive(Clone, Component, Debug, Deref, DerefMut)]
pub struct HitResultComponent(HitResult);

#[derive(Clone, Component, Copy, Debug)]
pub struct PickBoundingBox(pub Aabb);

pub type PickBoxQuery<'world, 'state, 'a> = Query<'world, 'state, &'a PickBoundingBox>;

#[derive(Clone, Component, Copy, Debug)]
pub struct PickRadius(pub f64);

#[derive(Clone, Component, Copy, Debug)]
pub struct PickThrough;

pub type PickRadiusQuery<'world, 'state, 'a> = Query<'world, 'state, &'a PickRadius>;

#[allow(clippy::type_complexity)]
pub fn update_hit_result_component(
    mut commands: Commands,
    mut query: Query<
        (
            Entity,
            Option<&mut HitResultComponent>,
            &Position,
            &EntityDimensions,
            &LookDirection,
            &WorldName,
            &Physics,
            &Attributes,
            Option<&Inventory>,
            Option<&ItemInUse>,
            Option<&GameMode>,
        ),
        With<LocalEntity>,
    >,
    worlds: Res<Worlds>,
    aabb_query: AabbQuery,
    pickable_query: MaybePickableEntityQuery,
    pick_box_query: PickBoxQuery,
    pick_radius_query: PickRadiusQuery,
) {
    for (
        entity,
        hit_result_ref,
        position,
        dimensions,
        look_direction,
        world_name,
        physics,
        attributes,
        inventory,
        item_in_use,
        game_mode,
    ) in &mut query
    {
        let block_pick_range = attributes.block_interaction_range.calculate();
        let entity_pick_range = attributes.entity_interaction_range.calculate();

        let eye_position = position.up(dimensions.eye_height.into());

        let Some(world_lock) = worlds.get(world_name) else {
            continue;
        };
        let world = world_lock.read();

        let opts = PickOpts {
            source_entity: entity,
            look_direction: *look_direction,
            eye_position,
            aabb: &physics.bounding_box,
            world: &world,
            entity_pick_range,
            block_pick_range,
            aabb_query: &aabb_query,
            pickable_query: &pickable_query,
            pick_box_query: &pick_box_query,
            pick_radius_query: &pick_radius_query,
            held_item: inventory.map_or(ItemKind::Air, |inv| inv.held_item().kind()),
            skip: &[],
        };
        let ranged = active_attack_range(inventory, item_in_use, game_mode).and_then(|range| {
            let creative = game_mode == Some(&GameMode::Creative);
            pick_in_attack_range(&opts, &range, creative, physics.velocity)
        });
        let hit_result = ranged.unwrap_or_else(|| pick(opts));
        if let Some(mut hit_result_ref) = hit_result_ref {
            **hit_result_ref = hit_result;
        } else {
            commands
                .entity(entity)
                .insert(HitResultComponent(hit_result));
        }
    }
}

fn active_attack_range(
    inventory: Option<&Inventory>,
    item_in_use: Option<&ItemInUse>,
    game_mode: Option<&GameMode>,
) -> Option<AttackRange> {
    let slot = if item_in_use.is_some_and(|u| u.offhand) {
        EquipmentSlot::Offhand
    } else {
        EquipmentSlot::Mainhand
    };
    let item = inventory?.get_equipment(slot)?.as_present()?;
    let range = item.get_unless_removed::<AttackRange>()?;
    (game_mode != Some(&GameMode::Spectator)).then_some(*range)
}

pub type MaybePickableEntityQuery<'world, 'state, 'a> = Query<
    'world,
    'state,
    (Option<&'a ArmorStandMarker>, Option<&'a InGround>),
    (
        Or<(
            (With<Tnt>, Without<Dead>),
            (With<FallingBlock>, Without<Dead>),
            (With<AbstractMinecart>, Without<Dead>),
            (With<AbstractBoat>, Without<Dead>),
            With<ArmorStand>,
            With<EndCrystal>,
            With<Interaction>,
            With<ShulkerBullet>,
            (With<AbstractLiving>, Without<Dead>),
            With<ItemFrame>,
            With<Painting>,
            With<LeashKnot>,
        )>,
        Without<PickThrough>,
    ),
>;

pub struct PickOpts<'world, 'state, 'a, 'b, 'c, 'd, 'e> {
    source_entity: Entity,
    look_direction: LookDirection,
    eye_position: Vec3,
    aabb: &'a Aabb,
    world: &'a World,
    entity_pick_range: f64,
    block_pick_range: f64,
    aabb_query: &'a AabbQuery<'world, 'state, 'b>,
    pickable_query: &'a MaybePickableEntityQuery<'world, 'state, 'c>,
    pick_box_query: &'a PickBoxQuery<'world, 'state, 'd>,
    pick_radius_query: &'a PickRadiusQuery<'world, 'state, 'e>,
    held_item: ItemKind,
    skip: &'a [Entity],
}

pub fn pick(opts: PickOpts<'_, '_, '_, '_, '_, '_, '_>) -> HitResult {

    let mut max_range = opts.entity_pick_range.max(opts.block_pick_range);
    let mut max_range_squared = max_range.powi(2);

    let block_hit_result = pick_block(
        opts.look_direction,
        opts.eye_position,
        &opts.world.chunks,
        max_range,
        opts.held_item,
    );
    let block_hit_result_dist_squared = block_hit_result
        .location
        .distance_squared_to(opts.eye_position);
    if !block_hit_result.miss {
        max_range_squared = block_hit_result_dist_squared;
        max_range = block_hit_result_dist_squared.sqrt();
    }

    let view_vector = view_vector(opts.look_direction);
    let end_position = opts.eye_position + (view_vector * max_range);
    let inflate_by = 1.;
    let pick_aabb = opts
        .aabb
        .expand_towards(view_vector * max_range)
        .inflate_all(inflate_by);

    let is_pickable = |entity: Entity| is_pickable(&opts, entity);
    let entity_hit_result = pick_entity(PickEntityOpts {
        source_entity: opts.source_entity,
        eye_position: opts.eye_position,
        end_position,
        world: opts.world,
        pick_range_squared: max_range_squared,
        predicate: &is_pickable,
        aabb: &pick_aabb,
        aabb_query: opts.aabb_query,
        pick_box_query: opts.pick_box_query,
        pick_radius_query: opts.pick_radius_query,
    });

    if let Some(entity_hit_result) = entity_hit_result
        && entity_hit_result
            .location
            .distance_squared_to(opts.eye_position)
            < block_hit_result_dist_squared
    {
        filter_hit_result(
            HitResult::Entity(entity_hit_result),
            opts.eye_position,
            opts.entity_pick_range,
        )
    } else {
        filter_hit_result(
            HitResult::Block(block_hit_result),
            opts.eye_position,
            opts.block_pick_range,
        )
    }
}

fn is_pickable(opts: &PickOpts<'_, '_, '_, '_, '_, '_, '_>, entity: Entity) -> bool {
    if entity == opts.source_entity || opts.skip.contains(&entity) {
        return false;
    }

    if let Ok((armor_stand_marker, arrow_in_ground)) = opts.pickable_query.get(entity) {
        !(armor_stand_marker == Some(&ArmorStandMarker(true))
            || arrow_in_ground == Some(&InGround(true)))
    } else {
        false
    }
}

fn pick_in_attack_range(
    opts: &PickOpts<'_, '_, '_, '_, '_, '_, '_>,
    range: &AttackRange,
    creative: bool,
    velocity: Vec3,
) -> Option<HitResult> {
    let eye = opts.eye_position;
    let clip = |from: Vec3, to: Vec3| {
        azalea_physics::clip::clip(
            &opts.world.chunks,
            ClipContext {
                from,
                to,
                block_shape_type: BlockShapeType::Outline,
                fluid_pick_type: FluidPickType::None,
                held_item: opts.held_item,
                entity: None,
            },
        )
    };
    let look = view_vector(opts.look_direction);
    let (min, max) = range.player_reach(creative);
    let from = eye + (look * f64::from(min));
    let mut to = eye + (look * (f64::from(max) + velocity.dot(look).max(0.)));

    let block = clip(eye, to);
    let block_result = || {
        let in_range = !block.miss && block.location.closer_than(eye, opts.block_pick_range);
        in_range.then(|| HitResult::Block(block.clone()))
    };
    if !block.miss {
        to = block.location;
        if eye.distance_squared_to(to) < eye.distance_squared_to(from) {
            return block_result();
        }
    }

    let margin = f64::from(range.hitbox_margin);
    let area = Aabb::of_size(from, margin, margin, margin)
        .expand_towards(to - from)
        .inflate_all(1.);
    let mut nearest = f64::MAX;
    let mut hit = None;
    for (candidate, target_box) in get_entities(
        opts.world,
        Some(opts.source_entity),
        &area,
        &|entity: Entity| is_pickable(opts, entity),
        opts.aabb_query,
    ) {
        let radius = opts.pick_radius_query.get(candidate).map_or(0., |r| r.0);
        let bounds = opts
            .pick_box_query
            .get(candidate)
            .map_or(target_box, |b| b.0)
            .inflate_all(radius);
        let location = if bounds.contains(from) {
            Some(from)
        } else {
            bounds.clip(from, to).or_else(|| {
                if margin <= 0. {
                    return None;
                }
                let outside = bounds.inflate_all(margin).clip(from, to)?;
                let centre = bounds.get_center();
                let wall = clip(outside, centre);
                bounds.clip(outside, if wall.miss { centre } else { wall.location })
            })
        };
        let Some(location) = location else {
            continue;
        };
        let distance = eye.distance_squared_to(location);
        if distance < nearest {
            nearest = distance;
            hit = Some(EntityHitResult { location, entity: candidate });
        }
    }
    hit.map(HitResult::Entity).or_else(block_result)
}

#[allow(clippy::too_many_arguments)]
pub fn pick_from(
    ecs: &mut bevy_ecs::world::World,
    source_entity: Entity,
    eye_position: Vec3,
    look_direction: LookDirection,
    aabb: Aabb,
    entity_pick_range: f64,
    block_pick_range: f64,
    held_item: ItemKind,
    skip: &[Entity],
) -> Option<HitResult> {
    let mut state = bevy_ecs::system::SystemState::<(
        Query<&WorldName>,
        Res<Worlds>,
        AabbQuery,
        MaybePickableEntityQuery,
        PickBoxQuery,
        PickRadiusQuery,
    )>::new(ecs);
    let (names, worlds, aabb_query, pickable_query, pick_box_query, pick_radius_query) =
        state.get(ecs).ok()?;
    let world_lock = worlds.get(names.get(source_entity).ok()?)?;
    let world = world_lock.read();
    Some(pick(PickOpts {
        source_entity,
        look_direction,
        eye_position,
        aabb: &aabb,
        world: &world,
        entity_pick_range,
        block_pick_range,
        aabb_query: &aabb_query,
        pickable_query: &pickable_query,
        pick_box_query: &pick_box_query,
        pick_radius_query: &pick_radius_query,
        held_item,
        skip,
    }))
}

fn filter_hit_result(hit_result: HitResult, eye_position: Vec3, range: f64) -> HitResult {
    let location = hit_result.location();
    if !location.closer_than(eye_position, range) {
        let direction = Direction::nearest(location - eye_position);
        HitResult::new_miss(location, direction, location.into())
    } else {
        hit_result
    }
}

pub fn pick_block(
    look_direction: LookDirection,
    eye_position: Vec3,
    chunks: &azalea_world::ChunkStorage,
    pick_range: f64,
    held_item: ItemKind,
) -> BlockHitResult {
    let view_vector = view_vector(look_direction);
    let end_position = eye_position + (view_vector * pick_range);

    azalea_physics::clip::clip(
        chunks,
        ClipContext {
            from: eye_position,
            to: end_position,
            block_shape_type: BlockShapeType::Outline,
            fluid_pick_type: FluidPickType::None,
            held_item,
            entity: None,
        },
    )
}

struct PickEntityOpts<'world, 'state, 'a, 'b, 'd, 'e> {
    source_entity: Entity,
    eye_position: Vec3,
    end_position: Vec3,
    world: &'a azalea_world::World,
    pick_range_squared: f64,
    predicate: &'a dyn Fn(Entity) -> bool,
    aabb: &'a Aabb,
    aabb_query: &'a AabbQuery<'world, 'state, 'b>,
    pick_box_query: &'a PickBoxQuery<'world, 'state, 'd>,
    pick_radius_query: &'a PickRadiusQuery<'world, 'state, 'e>,
}

fn pick_entity(opts: PickEntityOpts) -> Option<EntityHitResult> {
    let mut picked_distance_squared = opts.pick_range_squared;
    let mut result = None;

    for (candidate, candidate_aabb) in get_entities(
        opts.world,
        Some(opts.source_entity),
        opts.aabb,
        opts.predicate,
        opts.aabb_query,
    ) {
        let candidate_pick_radius = 0.
            + opts
                .pick_radius_query
                .get(candidate)
                .map_or(0., |r| r.0);
        let candidate_aabb = opts
            .pick_box_query
            .get(candidate)
            .map_or(candidate_aabb, |b| b.0);
        let candidate_aabb = candidate_aabb.inflate_all(candidate_pick_radius);
        let clip_location = candidate_aabb.clip(opts.eye_position, opts.end_position);

        if candidate_aabb.contains(opts.eye_position) {
            if picked_distance_squared >= 0. {
                result = Some(EntityHitResult {
                    location: clip_location.unwrap_or(opts.eye_position),
                    entity: candidate,
                });
                picked_distance_squared = 0.;
            }
        } else if let Some(clip_location) = clip_location {
            let distance_squared = opts.eye_position.distance_squared_to(clip_location);
            if distance_squared < picked_distance_squared || picked_distance_squared == 0. {
                result = Some(EntityHitResult {
                    location: clip_location,
                    entity: candidate,
                });
                picked_distance_squared = distance_squared;
            }
        }
    }

    result
}
