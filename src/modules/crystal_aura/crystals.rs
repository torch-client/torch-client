use azalea::Client;
use azalea::app::{App, Plugin};
use azalea::attack::handle_attack_queued;
use azalea::ecs::prelude::*;
use azalea::entity::indexing::EntityIdIndex;
use azalea::entity::inventory::Inventory;
use azalea::entity::{ActiveEffects, EntityKindComponent, LocalEntity, Position};
use azalea::interact::BlockStatePredictionHandler;
use azalea::interact::pick::{PickThrough, update_hit_result_component};
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::PhysicsSystems;
use azalea::world::WorldBorder;
use azalea_core::game_type::GameMode;
use azalea_core::position::BlockPos;
use azalea_core::tick::GameTick;
use azalea_protocol::packets::game::ServerboundGamePacket;
use azalea_registry::builtin::EntityKind;

use crate::modules::{crystal_aura, crystal_macro};

const HIDDEN_TICKS: u8 = 30;

#[derive(Component)]
pub(crate) struct Hidden {
    left: u8,
    sequence: u32,
}

pub(crate) fn hidden(world: &World, entity: Entity) -> bool {
    world.get::<Hidden>(entity).is_some()
}

fn hiding() -> bool {
    crystal_macro::hides() || crystal_aura::hides()
}

pub(crate) fn last_sequence(bot: &Client) -> u32 {
    bot.component::<BlockStatePredictionHandler>()
        .map_or(0, |b| b.last_sequence())
}

pub(crate) fn last_acknowledged(bot: &Client) -> u32 {
    bot.component::<BlockStatePredictionHandler>()
        .map_or(0, |b| b.last_acknowledged())
}

pub(crate) struct CrystalsPlugin;

impl Plugin for CrystalsPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(hide_hit).add_systems(
            GameTick,
            (
                reveal.before(handle_attack_queued),
                crystal_macro::hit_on_sight
                    .before(azalea::inventory::ensure_has_sent_carried_item)
                    .before(handle_attack_queued),
                update_hit_result_component
                    .run_if(any_match_filter::<Added<Hidden>>)
                    .after(handle_attack_queued)
                    .before(PhysicsSystems),
            ),
        );
    }
}

#[allow(clippy::type_complexity)]
fn hide_hit(
    sent: On<SendGamePacketEvent>,
    players: Query<
        (
            &EntityIdIndex,
            &Inventory,
            &ActiveEffects,
            &BlockStatePredictionHandler,
            Option<&WorldBorder>,
            Option<&GameMode>,
        ),
        With<LocalEntity>,
    >,
    crystals: Query<(&EntityKindComponent, &Position), Without<Hidden>>,
    mut commands: Commands,
) {
    let ServerboundGamePacket::Attack(attack) = &sent.packet else {
        return;
    };
    if !hiding() {
        return;
    }
    let Ok((ids, inventory, effects, blocks, border, game_mode)) = players.get(sent.sent_by) else {
        return;
    };
    let Some(target) = ids.get_by_minecraft_entity(attack.entity_id) else {
        return;
    };
    let Ok((kind, position)) = crystals.get(target) else {
        return;
    };
    if **kind != EntityKind::EndCrystal
        || game_mode == Some(&GameMode::Spectator)
        || border.is_some_and(|b| !b.is_within_block(BlockPos::from(**position)))
        || crate::util::combat::attack_damage(inventory.held_item(), effects) <= 0.0
    {
        return;
    }
    let hidden = Hidden {
        left: HIDDEN_TICKS,
        sequence: blocks.last_sequence(),
    };
    commands.entity(target).insert((hidden, PickThrough));
}

fn reveal(
    mut crystals: Query<(Entity, &mut Hidden)>,
    players: Query<&BlockStatePredictionHandler, With<LocalEntity>>,
    mut commands: Commands,
) {
    if crystals.is_empty() {
        return;
    }
    let on = hiding();
    let acknowledged = players.iter().next().map_or(0, |p| p.last_acknowledged());
    for (entity, mut hidden) in &mut crystals {
        hidden.left = hidden.left.saturating_sub(1);
        if !on || hidden.left == 0 || acknowledged > hidden.sequence {
            commands.entity(entity).remove::<(Hidden, PickThrough)>();
        }
    }
}
