use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::{HasClientLoaded, LocalEntity, Physics};
use azalea::physics::PhysicsSystems;
use azalea::physics::travel::travel;
use azalea_core::tick::GameTick;

use crate::modules::flight::{SINK_STEP, State};
use crate::modules::fly_follower as module;
use crate::play::flight::{FlightDemand, PreTravelVelocityY, flight_pre_travel};

pub struct FlyFollowerPlugin;

impl Plugin for FlyFollowerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            follow_pre_travel
                .in_set(PhysicsSystems)
                .after(flight_pre_travel)
                .after(super::speed::speed_pre_travel)
                .after(super::elytra_fly::fly_pre_travel)
                .before(travel),
        );
    }
}

fn follow_pre_travel(
    mut query: Query<(Entity, &mut Physics), (With<LocalEntity>, With<HasClientLoaded>)>,
    demand: Res<FlightDemand>,
    mut pre_travel_y: ResMut<PreTravelVelocityY>,
) {
    let sink = match demand.0 {
        State::Idle | State::Release => return,
        State::On(_) => false,
        State::Drop => true,
        State::Velocity(fly) => fly.drop,
    };
    let Some(mut motion) = module::motion() else {
        return;
    };
    if sink {
        motion.y = motion.y.min(-SINK_STEP);
    }
    for (entity, mut physics) in &mut query {
        physics.velocity = motion;
        physics.x_acceleration = 0.0;
        physics.z_acceleration = 0.0;
        if let Some(y) = pre_travel_y.0.get_mut(&entity) {
            *y = motion.y;
        }
    }
}
