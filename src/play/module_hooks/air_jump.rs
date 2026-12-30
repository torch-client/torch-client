use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::metadata::Sprinting;
use azalea::entity::{
    ActiveEffects, HasClientLoaded, LocalEntity, LookDirection, Physics, PlayerAbilities, Position,
};
use azalea::physics::{PhysicsSystems, ai_step, jump_from_ground, travel::travel};
use azalea::world::{WorldName, Worlds};
use azalea_core::tick::GameTick;

use crate::modules::air_jump as module;

pub struct AirJumpPlugin;

impl Plugin for AirJumpPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            air_jump
                .in_set(PhysicsSystems)
                .after(ai_step)
                .after(crate::play::flight::flight_pre_travel)
                .before(crate::play::module_hooks::speed::speed_pre_travel)
                .before(travel),
        );
    }
}

#[allow(clippy::type_complexity)]
fn air_jump(
    mut query: Query<
        (
            &mut Physics,
            &Position,
            &LookDirection,
            &WorldName,
            &ActiveEffects,
            Option<&Sprinting>,
            Option<&PlayerAbilities>,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    worlds: Res<Worlds>,
) {
    let Some(shared) = crate::SHARED.get() else {
        return;
    };
    for (mut physics, position, direction, world_name, effects, sprinting, abilities) in &mut query
    {
        let airborne = !physics.on_ground()
            && !abilities.is_some_and(|a| a.flying)
            && crate::client::tracking::local_vehicle_id().is_none();
        let keys = shared.lock().unwrap().move_flags;
        if module::poll(airborne, keys, position.y.floor() as i32) {
            jump_from_ground(
                &mut physics,
                *position,
                *direction,
                Sprinting(sprinting.is_some_and(|s| **s)),
                world_name,
                &worlds,
                effects,
            );
        }
    }
}
