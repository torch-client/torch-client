use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::{HasClientLoaded, LocalEntity, LookDirection, Physics, view_vector};
use azalea::physics::PhysicsSystems;
use azalea_core::tick::GameTick;

use crate::modules::dash as module;

pub struct DashPlugin;

impl Plugin for DashPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            dash.before(PhysicsSystems)
                .after(crate::play::flight::flight_pre_physics),
        );
    }
}

fn dash(
    mut query: Query<(&mut Physics, &LookDirection), (With<LocalEntity>, With<HasClientLoaded>)>,
) {
    let n = module::boosts();
    let (flight_n, flight_strength) = crate::modules::flight::scroll_boosts();
    if n + flight_n == 0 || crate::client::tracking::local_vehicle_id().is_some() {
        return;
    }
    let strength = module::strength();
    for (mut physics, direction) in &mut query {
        let look = view_vector(*direction);
        for (count, strength) in [(n, strength), (flight_n, flight_strength)] {
            let push = look * strength;
            for _ in 0..count {
                physics.velocity = physics.velocity * 0.5 + push;
            }
        }
    }
}
