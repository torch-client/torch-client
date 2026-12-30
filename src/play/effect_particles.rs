use azalea::ecs::query::QueryState;
use azalea::ecs::world::WorldId;
use azalea::entity::Position;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::metadata::{EffectAmbience, EffectParticles, Invisible};
use azalea::prelude::*;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_world::WorldName;

use crate::client::tick_rate::WorldTick;
use crate::play::emit::{self, Viewer};
use crate::session::{LevelParticle, ParticleEmit, SharedMutex, SideMutex};
use crate::util::javarandom::JavaRandom;

type EffectQuery = QueryState<(
    &'static WorldName,
    &'static Position,
    &'static EntityDimensions,
    &'static MinecraftEntityId,
    &'static EffectParticles,
    &'static EffectAmbience,
    &'static Invisible,
)>;

struct State {
    query: Option<(WorldId, EffectQuery)>,
    rng: Option<JavaRandom>,
}

static STATE: SideMutex<State> = SideMutex::new(State {
    query: None,
    rng: None,
});

pub(crate) fn tick(bot: &Client, shared: &SharedMutex, world_tick: &WorldTick) {
    let Some(viewer) = Viewer::of(bot) else {
        return;
    };

    let mut state = STATE.lock().unwrap();
    let State { query, rng } = &mut *state;
    let query = crate::play::entity_collect::cached_query(bot, query);
    let rng = rng.get_or_insert_with(JavaRandom::time_seeded);

    let ecs = bot.ecs.read();
    let mut emits = Vec::new();
    for (name, pos, dims, id, particles, ambience, invisible) in query.iter(&ecs) {
        if particles.0.is_empty()
            || !viewer.in_world(name)
            || !viewer.near(**pos)
            || !world_tick.entity_ticks(id.0)
        {
            continue;
        }
        let bound = if invisible.0 { 15 } else { 4 };
        let factor = if ambience.0 { 5 } else { 1 };
        if rng.next_int(bound * factor) != 0 {
            continue;
        }
        let particle = &particles.0[rng.next_int(particles.0.len() as u32) as usize];
        let (width, height) = (f64::from(dims.width), f64::from(dims.height));
        let at = emit::random_point(rng, [pos.x, pos.y, pos.z], width, height, 0.5);
        emits.push(LevelParticle::add(particle.clone(), at, [1.0; 3]));
    }
    drop(ecs);
    drop(state);

    emit::queue(shared, emits, ParticleEmit::Level);
}
