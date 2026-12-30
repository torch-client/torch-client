use std::sync::atomic::Ordering::Relaxed;

use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::metadata::Sprinting;
use azalea::entity::{HasClientLoaded, LastSentPosition, LocalEntity, Physics, Position};
use azalea::mining::{HOLD_TO_MINE, Mining, MiningQueued, MiningSystems};
use azalea::movement::{NotControlledCamera, send_position, send_sprinting_if_needed};
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::PhysicsSystems;
use azalea::physics::client_movement::ClientMovementState;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::game_type::GameMode;
use azalea_core::tick::GameTick;
use azalea_protocol::packets::game::s_move_player_status_only::ServerboundMovePlayerStatusOnly;
use azalea_protocol::packets::game::s_player_command::{Action, ServerboundPlayerCommand};

use super::no_fall::ClaimedGround;
use crate::modules::anti_hunger as module;

const MINING_TICKS: u8 = 6;

#[derive(Resource, Default)]
struct Told {
    sprint: Option<Entity>,
    ground: Option<Entity>,
    lied: bool,
    landing: bool,
    mining: u8,
}

pub struct AntiHungerPlugin;

impl Plugin for AntiHungerPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Told>().add_systems(
            GameTick,
            (
                ground_for_mining.before(MiningSystems),
                hide_sprint
                    .after(PhysicsSystems)
                    .after(azalea::attack::handle_attack_queued)
                    .before(send_sprinting_if_needed),
                show_sprint
                    .after(send_sprinting_if_needed)
                    .before(send_position),
                claim_air
                    .after(super::no_fall::no_fall_claim_ground)
                    .after(super::spear_kill::run_up)
                    .before(send_position),
                restore_ground
                    .after(send_position)
                    .before(crate::play::flight::flight_anti_kick),
            ),
        );
    }
}

fn applies(physics: &Physics, gamemode: Option<&GameMode>) -> bool {
    !physics.is_in_water()
        && !matches!(
            gamemode,
            Some(GameMode::Creative) | Some(GameMode::Spectator)
        )
        && crate::client::tracking::local_vehicle_id().is_none()
}

#[allow(clippy::type_complexity)]
fn hide_sprint(
    mut query: Query<
        (
            Entity,
            &MinecraftEntityId,
            &Sprinting,
            &Physics,
            Option<&GameMode>,
            &mut ClientMovementState,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    mut told: ResMut<Told>,
    mut commands: Commands,
) {
    if !module::hides_sprint() {
        return;
    }
    for (entity, id, sprinting, physics, gamemode, mut movement) in &mut query {
        if !**sprinting || !applies(physics, gamemode) {
            continue;
        }
        if movement.was_sprinting {
            commands.trigger(SendGamePacketEvent::new(
                entity,
                ServerboundPlayerCommand {
                    id: *id,
                    action: Action::StopSprinting,
                    data: 0,
                },
            ));
        }
        movement.was_sprinting = true;
        told.sprint = Some(entity);
    }
}

fn show_sprint(
    mut query: Query<&mut ClientMovementState, With<LocalEntity>>,
    mut told: ResMut<Told>,
) {
    let Some(entity) = told.sprint.take() else {
        return;
    };
    if let Ok(mut movement) = query.get_mut(entity) {
        movement.was_sprinting = false;
    }
}

#[allow(clippy::type_complexity)]
fn ground_for_mining(
    query: Query<
        (Entity, &Physics, Has<Mining>, Has<MiningQueued>),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    mut told: ResMut<Told>,
    mut commands: Commands,
) {
    if !module::hides_ground() {
        told.mining = 0;
        return;
    }
    let held = HOLD_TO_MINE.load(Relaxed);
    for (entity, physics, mining, queued) in &query {
        if !(mining || queued || held) {
            told.mining = told.mining.saturating_sub(1);
            continue;
        }
        told.mining = MINING_TICKS;
        if told.lied && physics.on_ground() {
            told.lied = false;
            commands.trigger(SendGamePacketEvent::new(
                entity,
                ServerboundMovePlayerStatusOnly {
                    flags: crate::play::move_flags(physics, true),
                },
            ));
        }
    }
}

#[allow(clippy::type_complexity)]
fn claim_air(
    mut query: Query<
        (
            Entity,
            &mut Physics,
            &Position,
            &LastSentPosition,
            Option<&GameMode>,
        ),
        (
            With<LocalEntity>,
            With<HasClientLoaded>,
            Without<NotControlledCamera>,
        ),
    >,
    no_fall: Res<ClaimedGround>,
    mut told: ResMut<Told>,
) {
    let on = module::hides_ground();
    if !on && !told.lied {
        told.landing = true;
        return;
    }
    for (entity, mut physics, position, sent, gamemode) in &mut query {
        let lied = std::mem::take(&mut told.lied);
        let grounded = physics.on_ground() && no_fall.0 != Some(entity);
        let landing = std::mem::replace(&mut told.landing, !grounded);
        if on
            && grounded
            && !landing
            && told.mining == 0
            && position.y == sent.y
            && applies(&physics, gamemode)
        {
            physics.set_on_ground(false);
            told.ground = Some(entity);
        }
        if lied && crate::client::tracking::local_vehicle_id().is_none() {
            physics.set_last_on_ground(false);
        }
    }
}

fn restore_ground(mut query: Query<&mut Physics, With<LocalEntity>>, mut told: ResMut<Told>) {
    let Some(entity) = told.ground.take() else {
        return;
    };
    told.lied = true;
    if let Ok(mut physics) = query.get_mut(entity) {
        physics.set_on_ground(true);
    }
}
