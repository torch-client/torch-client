use bevy_platform::time::Instant;
use std::{
    fmt::Debug,
    mem,
    sync::Arc,
    thread,
    time::Duration,
};

use azalea_core::tick::GameTick;
use azalea_entity::{
    EntityUpdateSystems, PlayerAbilities, indexing::EntityIdIndex, inventory::Inventory,
};
use azalea_physics::client_movement::ClientMovementState;
use azalea_protocol::packets::ConnectionProtocol;
use azalea_world::Worlds;
use bevy_app::{App, AppExit, Plugin, PluginsState, SubApp, Update};
use bevy_ecs::{
    message::MessageCursor,
    prelude::*,
    schedule::{InternedScheduleLabel, LogLevel, ScheduleBuildSettings},
};
use parking_lot::RwLock;
use tokio::sync::oneshot;
use tracing::warn;

use crate::{
    attack,
    block_update::{QueuedBlockChangedAcks, QueuedServerBlockUpdates},
    chunks::ChunkBatchInfo,
    connection::RawConnection,
    interact::BlockStatePredictionHandler,
    local_player::{Experience, Hunger, PermissionLevel, TabList, TabListResource, WorldHolder},
    mining,
    movement::LastSentLookDirection,
    player::retroactively_add_game_profile_component,
};
#[derive(Bundle)]
pub struct LocalPlayerBundle {
    pub raw_connection: RawConnection,
    pub world_holder: WorldHolder,

    pub metadata: azalea_entity::metadata::PlayerMetadataBundle,
}

#[derive(Bundle, Default)]
pub struct JoinedClientBundle {
    pub physics_state: ClientMovementState,
    pub inventory: Inventory,
    pub tab_list: TabList,
    pub block_state_prediction_handler: BlockStatePredictionHandler,
    pub queued_server_block_updates: QueuedServerBlockUpdates,
    pub queued_block_changed_acks: QueuedBlockChangedAcks,
    pub last_sent_direction: LastSentLookDirection,
    pub abilities: PlayerAbilities,
    pub permission_level: PermissionLevel,
    pub chunk_batch_info: ChunkBatchInfo,
    pub hunger: Hunger,
    pub experience: Experience,

    pub entity_id_index: EntityIdIndex,

    pub mining: mining::MineBundle,
    pub attack: attack::AttackBundle,

    pub in_game_state: InGameState,

    pub world_border: azalea_world::WorldBorder,
}

#[derive(Clone, Component, Debug, Default)]
pub struct InGameState;
#[derive(Clone, Component, Debug, Default)]
pub struct InConfigState;

pub struct AzaleaPlugin;
impl Plugin for AzaleaPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                retroactively_add_game_profile_component
                    .after(EntityUpdateSystems::Index)
                    .after(crate::join::handle_start_join_server_event),
            ),
        )
        .init_resource::<Worlds>()
        .init_resource::<TabListResource>();
    }
}

#[doc(hidden)]
pub fn start_ecs_runner(
    app: &mut SubApp,
) -> (
    Arc<RwLock<World>>,
    impl FnOnce(),
    oneshot::Receiver<AppExit>,
) {
    if app.plugins_state() != PluginsState::Cleaned {
        if app.plugins_state() == PluginsState::Adding {
            while app.plugins_state() == PluginsState::Adding {
                thread::yield_now();
            }
        }
        app.finish();
        app.cleanup();
    }

    if !matches!(std::env::var("MC_EXEC").as_deref(), Ok("mt")) {
        use bevy_ecs::schedule::{Schedules, SingleThreadedExecutor};
        let mut schedules = app.world_mut().resource_mut::<Schedules>();
        for (_, schedule) in schedules.iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
    }

    let ecs = Arc::new(RwLock::new(mem::take(app.world_mut())));

    let ecs_clone = ecs.clone();
    let outer_schedule_label = *app.update_schedule.as_ref().unwrap();

    let (appexit_tx, appexit_rx) = oneshot::channel();
    let start_running_systems = move || {
        tokio::task::spawn_local(async move {
            let appexit = run_schedule_loop(ecs_clone, outer_schedule_label).await;
            appexit_tx.send(appexit)
        });
    };

    (ecs, start_running_systems, appexit_rx)
}

static GAME_TICK_PERIOD_MICROS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1_000_000 / 20);

pub fn set_game_tick_period(period: Option<Duration>) {
    let micros = period.map_or(0, |p| (p.as_micros() as u64).max(1_000));
    GAME_TICK_PERIOD_MICROS.store(micros, std::sync::atomic::Ordering::Relaxed);
}

pub fn game_tick_period() -> Option<Duration> {
    match GAME_TICK_PERIOD_MICROS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        micros => Some(Duration::from_micros(micros)),
    }
}

async fn run_schedule_loop(
    ecs: Arc<RwLock<World>>,
    outer_schedule_label: InternedScheduleLabel,
) -> AppExit {
    let mut last_update: Option<Instant> = None;
    let mut last_tick: Option<Instant> = None;

    #[cfg(not(target_arch = "wasm32"))]
    const UPDATE_DURATION_TARGET: Duration = Duration::from_micros(1_000_000 / 60);
    #[cfg(target_arch = "wasm32")]
    const UPDATE_DURATION_TARGET: Duration = Duration::from_micros(1_000_000 / 20);
    #[cfg(target_arch = "wasm32")]
    const BACKLOG_UPDATE_DURATION: Duration = Duration::from_micros(1_000_000 / 30);
    const MIN_YIELD: Duration = Duration::from_millis(1);
    const PRE_GAME_UPDATE_DURATION: Duration = Duration::from_millis(4);
    let mut pre_game = true;
    #[cfg(target_arch = "wasm32")]
    let mut read_backlog = false;

    loop {
        let now = Instant::now();
        let tick_period = game_tick_period();
        if tick_period.is_none() {
            last_tick = None;
        }
        let update_period = if pre_game {
            PRE_GAME_UPDATE_DURATION
        } else {
            UPDATE_DURATION_TARGET
        };
        #[cfg(target_arch = "wasm32")]
        let update_period = if !pre_game && read_backlog {
            BACKLOG_UPDATE_DURATION
        } else {
            update_period
        };
        let next_update = last_update.map(|t| t + update_period);
        let next_tick = last_tick.zip(tick_period).map(|(t, p)| t + p);
        let wake = match (next_update, next_tick) {
            (Some(u), Some(t)) => Some(u.min(t)),
            (u, t) => u.or(t),
        };
        let pause = wake.map_or(Duration::ZERO, |w| w.saturating_duration_since(now));
        crate::sleep(pause.max(MIN_YIELD)).await;
        let now = Instant::now();
        last_update = Some(now);

        let mut ecs = ecs.write();

        ecs.run_schedule(outer_schedule_label);
        if let Some(game_tick_duration_target) = tick_period
            && last_tick
                .map(|last_tick| {
                    now.saturating_duration_since(last_tick) >= game_tick_duration_target
                })
                .unwrap_or(true)
        {
            if let Some(last_tick) = &mut last_tick {
                *last_tick += game_tick_duration_target;

                if (now - *last_tick) > game_tick_duration_target * 10 {
                    warn!(
                        "GameTick is more than 10 ticks behind, skipping ticks so we don't have to burst too much"
                    );
                    *last_tick = now;
                }
            } else {
                last_tick = Some(now);
            }
            ecs.run_schedule(GameTick);
        }

        pre_game = !ecs
            .query::<&RawConnection>()
            .iter(&ecs)
            .any(|conn| matches!(conn.state, ConnectionProtocol::Game));
        #[cfg(target_arch = "wasm32")]
        {
            read_backlog = ecs
                .query::<&RawConnection>()
                .iter(&ecs)
                .any(|conn| conn.read_backlog);
        }

        ecs.clear_trackers();
        if let Some(exit) = should_exit(&mut ecs) {
            ecs.clear_all();

            return exit;
        }
    }
}

fn should_exit(ecs: &mut World) -> Option<AppExit> {
    let mut reader = MessageCursor::default();

    let events = ecs.get_resource::<Messages<AppExit>>()?;
    let mut events = reader.read(events);

    if events.len() != 0 {
        return Some(
            events
                .find(|exit| exit.is_error())
                .cloned()
                .unwrap_or(AppExit::Success),
        );
    }

    None
}

pub struct AmbiguityLoggerPlugin;
impl Plugin for AmbiguityLoggerPlugin {
    fn build(&self, app: &mut App) {
        app.edit_schedule(Update, |schedule| {
            schedule.set_build_settings(ScheduleBuildSettings {
                ambiguity_detection: LogLevel::Warn,
                ..Default::default()
            });
        });
        app.edit_schedule(GameTick, |schedule| {
            schedule.set_build_settings(ScheduleBuildSettings {
                ambiguity_detection: LogLevel::Warn,
                ..Default::default()
            });
        });
    }
}
