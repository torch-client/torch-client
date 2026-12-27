use azalea_core::aabb::Aabb;
use azalea_entity::{
    Physics,
    metadata::{AbstractBoat, AbstractLiving, AbstractVehicle, ArmorStand, Bat, Shulker},
};
use azalea_world::World;
use bevy_ecs::{
    component::Component,
    entity::Entity,
    query::{Changed, Or, With, Without},
    system::{Commands, Query},
};
use tracing::error;

use super::VoxelShape;

pub type CollidableEntityQuery<'world, 'state> = Query<'world, 'state, (), CollidableEntityFilter>;
pub type CollidableEntityFilter = Or<(With<AbstractBoat>, With<Shulker>)>;

pub type VehicleCollidableFilter = (
    Or<(With<AbstractLiving>, With<AbstractVehicle>, With<Shulker>)>,
    Without<ArmorStand>,
    Without<Bat>,
);
pub type VehicleCollidableQuery<'world, 'state> =
    Query<'world, 'state, (), VehicleCollidableFilter>;

pub struct VehicleCollisions<'a, 'world, 'state> {
    pub query: &'a VehicleCollidableQuery<'world, 'state>,
    pub passengers: &'a [Entity],
}

impl VehicleCollisions<'_, '_, '_> {
    pub fn collides_with(&self, entity: Entity) -> bool {
        self.query.get(entity).is_ok() && !self.passengers.contains(&entity)
    }
}

#[derive(Clone, Component, Debug, Eq, PartialEq)]
pub struct SameVehicle(pub Vec<Entity>);

#[derive(Component)]
pub struct LastBoundingBox(pub Aabb);

pub type AabbQuery<'world, 'state, 'a> = Query<'world, 'state, &'a LastBoundingBox>;

pub fn update_last_bounding_box(
    mut commands: Commands,
    mut query: Query<(Entity, Option<&mut LastBoundingBox>, &Physics), Changed<Physics>>,
) {
    for (entity, mut last_bounding_box, physics) in &mut query {
        if let Some(last_bounding_box) = last_bounding_box.as_mut() {
            last_bounding_box.0 = physics.bounding_box;
        } else {
            commands
                .entity(entity)
                .insert(LastBoundingBox(physics.bounding_box));
        }
    }
}

pub fn get_entity_collisions(
    world: &World,
    aabb: &Aabb,
    source_entity: Option<Entity>,
    aabb_query: &AabbQuery,
    collidable_entity_query: &CollidableEntityQuery,
) -> Vec<VoxelShape> {
    get_entity_collisions_matching(world, aabb, source_entity, aabb_query, &|entity| {
        collidable_entity_query.get(entity).is_ok()
    })
}

pub fn get_entity_collisions_matching(
    world: &World,
    aabb: &Aabb,
    source_entity: Option<Entity>,
    aabb_query: &AabbQuery,
    predicate: &dyn Fn(Entity) -> bool,
) -> Vec<VoxelShape> {
    if aabb.size() < 1.0E-7 {
        return vec![];
    }

    let collidable_entities = get_entities(
        world,
        source_entity,
        &aabb.inflate_all(1.0E-7),
        predicate,
        aabb_query,
    );

    collidable_entities
        .into_iter()
        .map(|(_entity, aabb)| VoxelShape::from(aabb))
        .collect()
}

pub fn get_entities(
    world: &World,
    source_entity: Option<Entity>,
    aabb: &Aabb,
    predicate: &dyn Fn(Entity) -> bool,
    aabb_query: &AabbQuery,
) -> Vec<(Entity, Aabb)> {
    let mut matches = Vec::new();

    super::world_collisions::for_entities_in_chunks_colliding_with(
        world,
        aabb,
        |_chunk_pos, entities_in_chunk| {
            for &candidate in entities_in_chunk {
                if Some(candidate) != source_entity && predicate(candidate) {
                    let Ok(candidate_aabb) = aabb_query.get(candidate) else {
                        error!(
                            "Entity {candidate} (found from for_entities_in_chunks_colliding_with) is missing required components."
                        );
                        continue;
                    };
                    let candidate_aabb = &candidate_aabb.0;

                    if aabb.intersects_aabb(candidate_aabb) {
                        matches.push((candidate, candidate_aabb.to_owned()));
                    }
                }
            }
        },
    );

    matches
}
