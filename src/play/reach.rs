use azalea::app::{App, Plugin, Update};
use azalea::ecs::prelude::*;
use azalea::entity::attributes::AttributeInstance;
use azalea::entity::inventory::Inventory;
use azalea::entity::{Attributes, EntityKindComponent, LocalEntity};
use azalea::interact::pick::{PickBoundingBox, PickRadius, update_hit_result_component};
use azalea::physics::collision::entity_collisions::LastBoundingBox;
use azalea::player::GameProfileComponent;
use azalea_core::attribute_modifier_operation::AttributeModifierOperation;
use azalea_core::tick::GameTick;
use azalea_inventory::components::AttributeModifier;
use azalea_registry::identifier::Identifier;

use crate::modules::hitboxes;
use crate::renderer::world_draw::{self, Node};

const ENTITY_MODIFIER: &str = "torch_reach_entity";
const BLOCK_MODIFIER: &str = "torch_reach_block";

const SHOW_ARGB: u32 = 0x00_FF_FF_FF;

pub(crate) struct ReachPlugin;

impl Plugin for ReachPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, apply_reach.before(update_hit_result_component))
            .add_systems(
                GameTick,
                apply_pick_radius.after(crate::play::pick_box::step_pick_boxes),
            );
    }
}

fn put(instance: &mut AttributeInstance, id: &str, amount: f64) -> bool {
    let id = Identifier::new(id);
    if amount <= 0.0 {
        return instance.remove(&id).is_some();
    }
    let old = instance.insert(AttributeModifier {
        id,
        amount,
        operation: AttributeModifierOperation::AddValue,
    });
    old.is_none_or(|m| m.amount != amount)
}

fn apply_reach(mut local: Query<&mut Attributes, With<LocalEntity>>) {
    let (entity, block) = crate::modules::reach::bonus();
    for mut attrs in &mut local {
        let a = attrs.bypass_change_detection();
        let changed = put(&mut a.entity_interaction_range, ENTITY_MODIFIER, entity)
            | put(&mut a.block_interaction_range, BLOCK_MODIFIER, block);
        if changed {
            attrs.set_changed();
        }
    }
}

#[allow(clippy::type_complexity)]
fn apply_pick_radius(
    mut commands: Commands,
    local: Query<&Inventory, With<LocalEntity>>,
    others: Query<
        (
            Entity,
            &EntityKindComponent,
            Option<&GameProfileComponent>,
            Option<&PickRadius>,
            Option<&PickBoundingBox>,
            Option<&LastBoundingBox>,
        ),
        Without<LocalEntity>,
    >,
    widened: Query<Entity, With<PickRadius>>,
    mut shown: Local<bool>,
) {
    let expand = if hitboxes::enabled() {
        local.iter().next().map_or(0.0, |inv| {
            let item = inv.held_item().kind();
            hitboxes::expand_for_held(item.to_str().trim_start_matches("minecraft:"))
        })
    } else {
        0.0
    };
    if expand <= 0.0 {
        for e in &widened {
            commands.entity(e).remove::<PickRadius>();
        }
        if std::mem::take(&mut *shown) {
            world_draw::clear(hitboxes::OWNER);
        }
        return;
    }

    let show = hitboxes::show();
    let mut nodes = Vec::new();
    for (entity, kind, profile, radius, pick_box, last) in &others {
        if !hitboxes::widens(**kind, profile.map(|p| p.0.name.as_str())) {
            if radius.is_some() {
                commands.entity(entity).remove::<PickRadius>();
            }
            continue;
        }
        if radius.is_none_or(|r| r.0 != expand) {
            commands.entity(entity).insert(PickRadius(expand));
        }
        if show && let Some(aabb) = pick_box.map(|b| b.0).or(last.map(|b| b.0)) {
            let aabb = aabb.inflate_all(expand);
            let (min, max) = (aabb.min, aabb.max);
            nodes.push(Node::boxed(
                [min.x, min.y, min.z],
                [max.x, max.y, max.z],
                SHOW_ARGB,
                false,
            ));
        }
    }
    if show {
        world_draw::set(hitboxes::OWNER, nodes);
        *shown = true;
    } else if std::mem::take(&mut *shown) {
        world_draw::clear(hitboxes::OWNER);
    }
}
