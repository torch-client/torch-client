use crate::{log_debug, log_error, log_info, log_warn};
use azalea::FormattedText;
use azalea::prelude::*;
use std::sync::Mutex;
#[cfg(not(target_arch = "wasm32"))]
use std::thread;

use crate::SHARED;
use crate::client::tracking::{
    anim_states, attributes, current_world, equipment, head_yaws, reset_chunk_tracking,
    reset_chunk_tracking_best_effort,
};
use crate::client::{
    bossbar, chat_recv, chat_sign, cooldowns, packets, tablist, tick, viewwindow, worldsync,
};
use crate::play::{flight, module_hooks::no_fall};
use crate::{blockentities, lighting};

static USERNAME: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());

pub(crate) fn set_username(name: String) {
    *USERNAME.write().unwrap() = name;
}

pub(crate) fn username() -> String {
    let name = USERNAME.read().unwrap();
    if name.is_empty() {
        crate::platform::cli::DEFAULT_USERNAME.to_string()
    } else {
        name.clone()
    }
}

async fn run_client(
    account: Account,
    address: &azalea_protocol::address::ResolvedAddr,
    generation: u64,
    bridged: bool,
    local: bool,
) -> azalea::app::AppExit {
    ClientBuilder::new_without_plugins()
        .add_plugins({
            use azalea::app::PluginGroup;
            let group = azalea::DefaultPlugins
                .build()
                .disable::<bevy::log::LogPlugin>()
                .disable::<azalea::brand::BrandPlugin>();
            #[cfg(feature = "online_mode")]
            let group = group.disable::<azalea::chat_signing::ChatSigningPlugin>();
            let group = if std::env::var_os("MC_SCHEDULE_AMBIGUITY").is_some() {
                group
            } else {
                group.disable::<azalea::AmbiguityLoggerPlugin>()
            };
            group
        })
        .add_plugins({
            use azalea::app::PluginGroup;
            azalea::bot::DefaultBotPlugins
                .build()
                .disable::<azalea::auto_reconnect::AutoReconnectPlugin>()
                .disable::<azalea::auto_respawn::AutoRespawnPlugin>()
                .disable::<azalea::accept_resource_packs::AcceptResourcePacksPlugin>()
        })
        .add_plugins(chat_sign::ChatSigningPlugin)
        .add_plugins(crate::client::outbox::OutboxPlugin)
        .add_plugins(crate::client::tick_rate::TickRatePlugin)
        .add_plugins(flight::FlightPlugin)
        .add_plugins(crate::play::elytra::ElytraPlugin)
        .add_plugins(crate::play::module_hooks::elytra_fly::ElytraFlyPlugin)
        .add_plugins(crate::play::riptide::RiptidePlugin)
        .add_plugins(crate::play::geyser::GeyserPlugin)
        .add_plugins(crate::play::push::PushPlugin)
        .add_plugins(crate::play::module_hooks::reach::ReachPlugin)
        .add_plugins(crate::modules::crystal_aura::crystals::CrystalsPlugin)
        .add_plugins(crate::play::piston_push::PistonPushPlugin)
        .add_plugins(no_fall::NoFallPlugin)
        .add_plugins(crate::play::module_hooks::anti_hunger::AntiHungerPlugin)
        .add_plugins(crate::play::module_hooks::criticals::CriticalsPlugin)
        .add_plugins(crate::play::module_hooks::spear_kill::SpearKillPlugin)
        .add_plugins(crate::play::module_hooks::god_reach::GodReachPlugin)
        .add_plugins(crate::play::module_hooks::vclip::VClipPlugin)
        .add_plugins(crate::play::module_hooks::dash::DashPlugin)
        .add_plugins(crate::play::module_hooks::fly_follower::FlyFollowerPlugin)
        .add_plugins(crate::play::riding::RidingPlugin)
        .add_plugins(crate::play::module_hooks::speed::SpeedPlugin)
        .add_plugins(crate::play::module_hooks::air_jump::AirJumpPlugin)
        .add_plugins(crate::play::module_hooks::velocity::VelocityPlugin)
        .add_plugins(|app: &mut azalea::app::App| {
            app.add_systems(
                azalea_core::tick::GameTick,
                crate::play::pick_box::step_pick_boxes,
            );
        })
        .add_plugins(PacketRelayPlugin)
        .add_plugins(ProtocolPlugin)
        .add_plugins(crate::client::dialogs::ConfigRelayPlugin)
        .add_plugins(crate::client::brand::BrandPlugin)
        .add_plugins(crate::client::server_packs::ServerPackPlugin)
        .add_plugins(crate::client::server_screens::CodeOfConductPlugin)
        .add_plugins(BotHeartbeatPlugin)
        .set_handler(handle)
        .set_state(State {
            generation,
            bridged,
            local,
            transferring: Default::default(),
        })
        .start(account, address)
        .await
}

static BOT_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static BOT_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

static LEAKED_BOT_THREADS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn leaked_bot_threads() -> u32 {
    LEAKED_BOT_THREADS.load(std::sync::atomic::Ordering::Relaxed)
}

const DISCONNECT_LOCK_WAIT: std::time::Duration = std::time::Duration::from_millis(250);

static LIVE_CLIENT: Mutex<Option<Client>> = Mutex::new(None);

fn close_connection() -> bool {
    let Ok(guard) = LIVE_CLIENT.try_lock() else {
        return false;
    };
    let Some(client) = guard.as_ref() else {
        return true;
    };
    let Some(mut ecs) = client.ecs.try_write() else {
        return false;
    };
    ecs.write_message(azalea::disconnect::DisconnectEvent {
        entity: client.entity,
        reason: None,
    });
    true
}

pub(crate) fn shutdown_connection() {
    if let Some(shared) = SHARED.get()
        && let Ok(mut s) = shared.try_lock()
    {
        s.transfer = None;
    }
    close_connection();
    #[cfg(all(unix, not(target_arch = "wasm32")))]
    azalea_protocol::connect::force_close_last_tcp();
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
pub(crate) fn install_exit_signal_handlers() {
    const SIGNALS: [i32; 2] = [2, 15];
    const SIG_DFL: usize = 0;

    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }

    unsafe extern "C" fn sever(sig: i32) {
        unsafe extern "C" {
            fn signal(sig: i32, handler: usize) -> usize;
            fn raise(sig: i32) -> i32;
        }
        azalea_protocol::connect::force_close_last_tcp();
        unsafe {
            signal(sig, SIG_DFL);
            raise(sig);
        }
    }

    let handler = sever as unsafe extern "C" fn(i32);
    for sig in SIGNALS {
        unsafe {
            signal(sig, handler as usize);
        }
    }
}

#[cfg(not(all(unix, not(target_arch = "wasm32"))))]
pub(crate) fn install_exit_signal_handlers() {}

pub struct PacketRelayPlugin;

impl azalea::app::Plugin for PacketRelayPlugin {
    fn build(&self, app: &mut azalea::app::App) {
        azalea::connection::set_game_packet_observer(relay_packet);
        app.add_observer(on_transfer);
        app.add_systems(azalea::app::Last, carry_cookies);
        app.add_systems(azalea::app::Update, leave);
        app.add_systems(azalea::app::Update, crate::client::level_load::publish);
        #[cfg(feature = "audio")]
        app.add_systems(
            azalea::app::Update,
            crate::client::server_sounds::play_server_sounds,
        );
        app.add_systems(
            azalea::app::Update,
            crate::play::event_particles::emit_event_particles,
        );
        app.add_systems(
            azalea::app::Update,
            crate::modules::auto_totem::instant_refill,
        );
    }
}

pub(crate) struct ProtocolPlugin;

impl azalea::app::Plugin for ProtocolPlugin {
    #[cfg_attr(
        not(feature = "multiversion"),
        expect(unused_variables, reason = "no system to add without the feature")
    )]
    fn build(&self, app: &mut azalea::app::App) {
        #[cfg(feature = "multiversion")]
        {
            use azalea::ecs::prelude::IntoScheduleConfigs as _;
            app.add_systems(
                azalea::app::PreUpdate,
                install_translator.before(azalea::connection::read_packets),
            );
        }
    }
}

#[cfg(feature = "multiversion")]
fn install_translator(
    mut connections: azalea::ecs::prelude::Query<
        &mut azalea::connection::RawConnection,
        azalea::ecs::prelude::Added<azalea::connection::RawConnection>,
    >,
) {
    for mut connection in &mut connections {
        connection.translator = crate::protocol::translator();
        if connection.translator.is_some() {
            log_info!(
                "net",
                "wire translator installed for protocol {}",
                crate::protocol::session()
            );
        }
    }
}

fn wake_up(
    ecs: &mut azalea::ecs::prelude::World,
    entity: azalea::ecs::prelude::Entity,
    packet: &azalea_protocol::packets::game::ClientboundGamePacket,
) {
    use azalea_protocol::packets::game::{ClientboundGamePacket, c_animate::AnimationAction};
    let ClientboundGamePacket::Animate(p) = packet else {
        return;
    };
    if p.action != AnimationAction::WakeUp {
        return;
    }
    let Some(target) = ecs
        .get::<azalea::entity::indexing::EntityIdIndex>(entity)
        .and_then(|index| index.get_by_minecraft_entity(p.id))
    else {
        return;
    };
    if let Some(mut pose) = ecs.get_mut::<azalea::entity::Pose>(target) {
        *pose = azalea::entity::Pose::Standing;
    }
    if let Some(mut sleeping) = ecs.get_mut::<azalea::entity::metadata::SleepingPos>(target) {
        sleeping.0 = None;
    }
}

pub(crate) fn relay_packet(
    ecs: &mut azalea::ecs::prelude::World,
    entity: azalea::ecs::prelude::Entity,
    packet: &azalea_protocol::packets::game::ClientboundGamePacket,
) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    if ecs.get::<State>(entity).is_some_and(State::over) {
        return;
    }
    crate::client::server_packs::game_packet(shared, packet);
    wake_up(ecs, entity, packet);
    use azalea_protocol::packets::game::ClientboundGamePacket;
    if matches!(
        packet,
        ClientboundGamePacket::PlayerRotation(_)
            | ClientboundGamePacket::PlayerPosition(_)
            | ClientboundGamePacket::PlayerLookAt(_)
    ) && let Ok(mut player) = ecs.get_entity_mut(entity)
        && let Some(look) = player.take::<azalea::movement::ServerSetLook>()
        && !(matches!(packet, ClientboundGamePacket::PlayerPosition(_))
            && crate::client::tracking::local_vehicle_id().is_some())
    {
        crate::client::tick::adopt_server_look(shared, look, None);
    }
    #[cfg(feature = "click_gui")]
    crate::modules::fake_player::incoming(packet);
    let Some(world) = ecs
        .get::<azalea::local_player::WorldHolder>(entity)
        .map(|w| azalea::local_player::WorldHolder {
            partial: w.partial.clone(),
            shared: w.shared.clone(),
        })
    else {
        return;
    };
    let started = crate::platform::time::Instant::now();
    packets::handle_packet(&world, shared, packet);
    crate::diag::note_event(started.elapsed().as_nanos() as u64, true);
}

fn on_transfer(
    event: azalea::ecs::observer::On<azalea::cookies::TransferEvent>,
    mut commands: azalea::ecs::prelude::Commands,
    query: azalea::ecs::prelude::Query<(
        &State,
        &azalea::connection::RawConnection,
        azalea::ecs::prelude::Has<azalea::InConfigState>,
    )>,
    disconnects: azalea::ecs::prelude::Res<
        azalea::ecs::message::Messages<azalea::disconnect::DisconnectEvent>,
    >,
    mut exits: azalea::ecs::prelude::ResMut<azalea::ecs::message::Messages<azalea::app::AppExit>>,
) {
    let Ok((state, connection, in_config)) = query.get(event.entity) else {
        log_warn!(
            "net",
            "a transfer arrived before the connection had its state; ignoring it"
        );
        return;
    };
    let Some(shared) = SHARED.get() else { return };
    if state.over() {
        return;
    }
    let ending = !connection.is_alive()
        || !exits.is_empty()
        || disconnects
            .get_cursor()
            .read(&disconnects)
            .any(|d| d.entity == event.entity);
    if ending {
        log_info!(
            "net",
            "a transfer arrived on a connection that is already ending; ignoring it"
        );
        return;
    }
    let asked: String = event.host.chars().take(255).collect();
    log_info!(
        "net",
        "the server transferred this client to {asked:?} port {}",
        event.port
    );
    let target = if state.bridged || state.local {
        Err(crate::lang::tr!("client.status.transfer_unsupported").to_string())
    } else {
        crate::platform::address::transfer_target(&event.host, event.port)
            .ok_or_else(|| crate::gui::tooltip::translate("connect.failed.transfer", &[]))
    };

    let replies = {
        let mut s = shared.lock().unwrap();
        if stale_generation(state) || s.session_ended || s.quit_requested {
            return;
        }
        state
            .transferring
            .store(true, std::sync::atomic::Ordering::SeqCst);
        s.session.server_packs.settle();
        let target = if s.session.server_packs.left() {
            Err(crate::client::server_packs::declined_reason())
        } else {
            target
        };
        let replies = s.session.server_packs.take_replies();
        match target {
            Ok((host, port)) => {
                let server_packs = s.session.server_packs.detach(in_config);
                let pack_address = s.session.pack_address.take();
                s.transfer = Some(Box::new(crate::session::Transfer {
                    host,
                    port,
                    cookies: Default::default(),
                    server_packs,
                    pack_address,
                    ready: false,
                    claimed: false,
                }));
                s.session_ended = true;
                s.clear_session(crate::gui::tooltip::translate("connect.transferring", &[]));
            }
            Err(reason) => {
                log_warn!("net", "the transfer ends here: {reason}");
                let spans = crate::text::parse_formatted(&reason);
                s.end_session(reason, Some(spans));
            }
        }
        replies
    };
    crate::client::server_packs::send_replies(&mut commands, event.entity, in_config, replies);
    crate::diag::on_disconnected();
    reset_session_side_tables(false);
    exits.write(azalea::app::AppExit::Success);
}

fn carry_cookies(query: azalea::ecs::prelude::Query<(&State, &azalea::cookies::ServerCookies)>) {
    for (state, cookies) in &query {
        if !state.transferring() || stale_generation(state) {
            continue;
        }
        let Some(shared) = SHARED.get() else { return };
        if let Some(transfer) = shared.lock().unwrap().transfer.as_mut() {
            transfer.cookies = cookies.map.clone();
        }
    }
}

fn leave(
    query: azalea::ecs::prelude::Query<(azalea::ecs::prelude::Entity, &State)>,
    mut exits: azalea::ecs::prelude::ResMut<azalea::ecs::message::Messages<azalea::app::AppExit>>,
    mut disconnect: azalea::ecs::prelude::MessageWriter<azalea::disconnect::DisconnectEvent>,
) {
    if !exits.is_empty() {
        return;
    }
    let Ok((entity, state)) = query.single() else {
        return;
    };
    let Some(shared) = SHARED.get() else { return };
    if stale_generation(state) {
        exits.write(azalea::app::AppExit::Success);
        return;
    }
    if state.over() {
        return;
    }
    let asked = {
        let Ok(mut s) = shared.try_lock() else { return };
        std::mem::take(&mut s.disconnect_requested) | std::mem::take(&mut s.quit_requested)
    };
    if asked {
        disconnect.write(azalea::disconnect::DisconnectEvent {
            entity,
            reason: None,
        });
    }
}

fn transfer_ready() {
    let Some(shared) = SHARED.get() else { return };
    {
        let mut s = shared.lock().unwrap();
        let Some(transfer) = s.transfer.as_mut() else {
            return;
        };
        transfer.ready = true;
    }
    start_in_background();
}

pub(crate) fn start_in_background() {
    let Some(shared) = SHARED.get() else { return };
    {
        let mut s = shared.lock().unwrap();
        if !crate::platform::notify::backgrounded() {
            return;
        }
        match s.transfer.as_mut() {
            Some(transfer) if transfer.ready && !transfer.claimed => transfer.claimed = true,
            _ => return,
        }
        s.transfer_unseen = true;
    }
    crate::renderer::input::save_on_session_end();
    start_transfer();
}

pub(crate) fn start_transfer() {
    let Some(shared) = SHARED.get() else { return };
    let transfer = shared.lock().unwrap().transfer.take_if(|t| t.ready);
    let Some(transfer) = transfer else { return };
    let address = crate::platform::address::transfer_name(&transfer.host, transfer.port);
    if let Err(reason) = start(address, Some(transfer), false, false) {
        log_warn!("net", "the transfer was not started: {reason}");
    }
}

pub struct BotHeartbeatPlugin;

impl azalea::app::Plugin for BotHeartbeatPlugin {
    fn build(&self, app: &mut azalea::app::App) {
        app.add_systems(azalea::app::Update, bot_heartbeat);
        #[cfg(feature = "budget")]
        app.add_systems(azalea::app::First, bot_budget_start)
            .add_systems(azalea::app::Last, bot_budget_end)
            .add_systems(azalea_core::tick::GameTick, bot_budget_tick);
    }
}

#[cfg(feature = "budget")]
fn bot_budget_start() {
    crate::diag::budget::bot_start();
}

#[cfg(feature = "budget")]
fn bot_budget_end() {
    crate::diag::budget::bot_end();
}

#[cfg(feature = "budget")]
fn bot_budget_tick() {
    crate::diag::budget::note_tick();
}

fn bot_heartbeat(
    mut updates: azalea::ecs::prelude::Local<u32>,
    mut since: azalea::ecs::prelude::Local<Option<crate::platform::time::Instant>>,
) {
    crate::diag::note_bot_update();
    *updates += 1;
    let now = crate::platform::time::Instant::now();
    let started = since.get_or_insert(now);
    if now.duration_since(*started) >= std::time::Duration::from_secs(1) {
        log_debug!(
            "net",
            "bot app alive: {} updates in the last second",
            *updates
        );
        *updates = 0;
        *started = now;
    }
}

pub(crate) fn busy() -> bool {
    BOT_STARTED.load(std::sync::atomic::Ordering::SeqCst)
}

pub(crate) fn closing() -> bool {
    busy()
        && SHARED
            .get()
            .is_some_and(|shared| shared.lock().unwrap().session_ended)
}

static LEFT: tokio::sync::Notify = tokio::sync::Notify::const_new();

async fn left(generation: u64) {
    loop {
        let mut woken = std::pin::pin!(LEFT.notified());
        woken.as_mut().enable();
        let over = SHARED
            .get()
            .is_none_or(|shared| shared.lock().unwrap().session_ended)
            || generation != BOT_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
        if over {
            return;
        }
        woken.await;
    }
}

async fn until_left<F: Future>(generation: u64, work: F) -> Option<F::Output> {
    use std::task::Poll;
    let mut work = std::pin::pin!(work);
    let mut left = std::pin::pin!(left(generation));
    std::future::poll_fn(move |cx| {
        if left.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        work.as_mut().poll(cx).map(Some)
    })
    .await
}

pub(crate) fn start_bot(address: String) -> Result<(), String> {
    if let Err(reason) = crate::platform::address::check(&address) {
        log_error!("net", "{reason}");
        if let Some(shared) = SHARED.get() {
            shared.lock().unwrap().session.status = Some(reason.clone().into());
        }
        return Err(reason);
    }
    start(address, None, false, false)
}

#[cfg(feature = "lan_discovery")]
pub(crate) fn start_lan(address: String) -> Result<(), String> {
    start(address, None, false, true)
}

#[cfg(singleplayer)]
pub(crate) fn start_local(name: String) -> Result<(), String> {
    start(name, None, true, false)
}

#[cfg(feature = "replay")]
pub(crate) fn start_replay() -> Result<(), String> {
    start(crate::replay::VIEWER_NAME.to_owned(), None, true, false)
}

#[cfg(feature = "replay")]
pub(crate) fn reset_for_replay_seek() {
    reset_side_tables(false);
}

fn start(
    address: String,
    transfer: Option<Box<crate::session::Transfer>>,
    local: bool,
    lan: bool,
) -> Result<(), String> {
    if BOT_STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        log_warn!(
            "net",
            "already connected; ignoring a second connection to {address}"
        );
        if let (Some(transfer), Some(shared)) = (transfer, SHARED.get()) {
            let s = shared.lock().unwrap();
            transfer.server_packs.abandon(&s.session.server_packs);
        }
        return Err(crate::lang::tr!("client.status.still_closing").to_string());
    }
    log_info!("net", "connecting to {address}");
    let generation = BOT_GENERATION.load(std::sync::atomic::Ordering::SeqCst);
    let (dial, carried) = match transfer {
        Some(transfer) => {
            let t = *transfer;
            let server = azalea_protocol::address::ServerAddr {
                host: t.host,
                port: t.port,
            };
            let cookies = azalea::cookies::ServerCookies { map: t.cookies };
            (
                Some((server, cookies)),
                Some((t.server_packs, t.pack_address)),
            )
        }
        None => (None, None),
    };
    if let Some(shared) = SHARED.get() {
        let mut s = shared.lock().unwrap();
        if carried.is_none() {
            s.transfer = None;
            s.transfer_unseen = false;
        }
        s.session.status = Some(crate::lang::trf!("client.status.connecting", address).into());
        s.session.current_address = (!local).then(|| address.clone());
        #[cfg(feature = "replay")]
        crate::replay::record::note_target((!local).then_some(address.as_str()));
        match carried {
            Some((server_packs, pack_address)) => {
                let policy = pack_address
                    .as_deref()
                    .map(crate::gui::serverlist::pack_policy)
                    .unwrap_or_default();
                s.session.server_packs.resume(server_packs, policy);
                s.session.pack_address = pack_address;
                s.session.render_distance_request = s.render_distance_sent;
                s.session.skin_prefs_request = s.skin_prefs_sent;
            }
            None if local => s.session.server_packs.begin(Default::default()),
            None => {
                s.session
                    .server_packs
                    .begin(crate::gui::serverlist::pack_policy(&address));
                s.session.pack_address = Some(address.clone());
            }
        }
        s.disconnect_requested = false;
        s.quit_requested = false;
        s.reload_chunks_requested = false;
        s.remesh_chunks_requested = false;
        s.session_ended = false;
        s.end_notice = None;
        azalea::connection::STOP_READING.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(target_arch = "wasm32")]
    let spawn_connection = |body: Box<dyn FnOnce() + 'static>| {
        body();
        true
    };
    #[cfg(not(target_arch = "wasm32"))]
    let spawn_connection = |body: Box<dyn FnOnce() + Send + 'static>| match thread::Builder::new()
        .name("bot".into())
        .spawn(move || {
            crate::diag::alloc::label_thread(crate::diag::alloc::Site::Bot);
            body()
        }) {
        Ok(_) => true,
        Err(e) => {
            log_error!("net", "could not start the bot thread: {e}");
            false
        }
    };
    if dial.is_some() {
        crate::platform::notify::transferred(&address);
    } else {
        crate::platform::notify::connected(&address);
    }
    crate::diag::set_watching(true);
    let spawned = spawn_connection(Box::new(move || {
        struct BotThreadObituary {
            generation: u64,
        }
        impl Drop for BotThreadObituary {
            fn drop(&mut self) {
                if std::thread::panicking() {
                    log_error!(
                        "net",
                        "the bot thread is unwinding from a panic: the connection is gone and \
                         no further packet will be read or answered. The panic report above is \
                         the cause."
                    );
                } else {
                    log_warn!(
                        "net",
                        "the bot thread has ended, so no further packet will be read or \
                         answered."
                    );
                }
                if BOT_GENERATION.load(std::sync::atomic::Ordering::SeqCst) != self.generation {
                    let _ = LEAKED_BOT_THREADS.try_update(
                        std::sync::atomic::Ordering::Relaxed,
                        std::sync::atomic::Ordering::Relaxed,
                        |n| Some(n.saturating_sub(1)),
                    );
                    return;
                }
                if let Ok(mut live) = LIVE_CLIENT.try_lock() {
                    *live = None;
                }
                #[cfg(all(unix, not(target_arch = "wasm32")))]
                azalea_protocol::connect::forget_last_tcp();
                crate::diag::note_bot_stopped();
                let (first, notice, transferring) =
                    SHARED.get().map_or((false, None, false), |shared| {
                        let mut s = shared.lock().unwrap();
                        if std::thread::panicking() && s.transfer.take().is_some() {
                            s.session_ended = false;
                        }
                        let status = if s.transfer.is_some() {
                            crate::gui::tooltip::translate("connect.transferring", &[])
                        } else {
                            crate::lang::tr!("client.status.connection_lost").to_string()
                        };
                        let first = s.end_session(status, None);
                        (first, s.end_notice.take(), s.transfer.is_some())
                    });
                if first || transferring {
                    reset_session_side_tables(false);
                }
                crate::client::worker::reset_biome_table();
                if !transferring {
                    crate::platform::notify::disconnected(notice.as_deref());
                }
                crate::diag::set_watching(false);
                BOT_STARTED.store(false, std::sync::atomic::Ordering::SeqCst);
                if transferring {
                    transfer_ready();
                }
            }
        }
        crate::platform::executor::spawn(async move {
            let _obituary = BotThreadObituary { generation };
            let prepared = until_left(generation, prepare_connection(&address, dial, local, lan));
            let Some(prepared) = prepared.await else {
                log_info!("net", "left before the connection to {address} was made");
                return;
            };
            let Prepared {
                account,
                target,
                cookies,
                bridged,
            } = match prepared {
                Ok(prepared) => prepared,
                Err((status, spans)) => {
                    if let Some(shared) = SHARED.get() {
                        shared.lock().unwrap().end_session(status, Some(spans));
                    }
                    return;
                }
            };
            if !arm_connection(generation, cookies, bridged || local, lan) {
                #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
                if bridged {
                    crate::client::parked::discard();
                }
                return;
            }
            let result = run_client(account, &target, generation, bridged, local).await;
            match result {
                azalea::app::AppExit::Success => log_warn!(
                    "net",
                    "the azalea app returned cleanly, which ends the connection. If you did not \
                     ask to disconnect, something inside the app asked it to exit."
                ),
                azalea::app::AppExit::Error(code) => log_error!("net", "azalea exited: {code:?}"),
            }
        });
    }));
    if !spawned {
        crate::platform::notify::disconnected(None);
        crate::diag::set_watching(false);
        BOT_STARTED.store(false, std::sync::atomic::Ordering::SeqCst);
        if let Some(shared) = SHARED.get() {
            let status = crate::lang::tr!("client.status.thread_failed").to_string();
            let spans = crate::text::parse_formatted(&status);
            shared.lock().unwrap().end_session(status, Some(spans));
        }
    }
    Ok(())
}

struct Prepared {
    account: Account,
    target: azalea_protocol::address::ResolvedAddr,
    cookies: Option<azalea::cookies::ServerCookies>,
    bridged: bool,
}

type NotConnected = (String, Vec<crate::text::Span>);

async fn prepare_connection(
    address: &str,
    dial: Option<(
        azalea_protocol::address::ServerAddr,
        azalea::cookies::ServerCookies,
    )>,
    local: bool,
    lan: bool,
) -> Result<Prepared, NotConnected> {
    use azalea_protocol::address::{ResolvableAddr, ResolvedAddr, ServerAddr};

    fn plain(reason: String) -> NotConnected {
        let spans = crate::text::parse_formatted(&reason);
        (reason, spans)
    }

    #[cfg(feature = "online_mode")]
    let account = if local {
        Account::offline(&username())
    } else {
        match crate::client::auth::account().await {
            Ok(account) => account,
            Err(reason) if lan => {
                log_warn!("net", "joining the LAN world without a session: {reason}");
                let name = crate::gui::accountlist::active_username().unwrap_or_else(username);
                Account::offline(&name)
            }
            Err(reason) => {
                log_error!("net", "{reason}");
                return Err(plain(reason));
            }
        }
    };
    #[cfg(not(feature = "online_mode"))]
    let account = {
        let _ = lan;
        Account::offline(&username())
    };

    #[cfg(feature = "multiversion")]
    if local {
        crate::protocol::set_session(None);
    } else if dial.is_none() {
        crate::protocol::detect(address).await;
    }

    if local {
        let target = ResolvedAddr {
            server: ServerAddr {
                host: "localhost".to_string(),
                port: 0,
            },
            socket: std::net::SocketAddr::from((std::net::Ipv4Addr::LOCALHOST, 0)),
        };
        return Ok(Prepared {
            account,
            target,
            cookies: None,
            bridged: false,
        });
    }

    #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
    if dial.is_none() {
        let url = crate::platform::address::normalize(address);
        match crate::eagler::prepare(&url, account.username()).await {
            Ok(Some(target)) => {
                return Ok(Prepared {
                    account,
                    target,
                    cookies: None,
                    bridged: true,
                });
            }
            Ok(None) => {}
            Err(e) => {
                if let Some(refused) = e.downcast_ref::<crate::eagler::Refused>() {
                    log_warn!("net", "{address} refused the login: {refused}");
                    let status = crate::lang::trf!("client.status.refused", refused);
                    return Err((status, refused.reason.clone()));
                }
                log_warn!("net", "could not reach {address}: {e}");
                return Err(plain(crate::lang::trf!(
                    "client.status.could_not_connect",
                    e
                )));
            }
        }
    }

    let (resolved, cookies) = match dial {
        Some((server, cookies)) => (ResolvedAddr::new(server).await, Some(cookies)),
        None => {
            let name = crate::platform::address::normalize(address);
            (ResolvableAddr::resolve(name).await, None)
        }
    };
    match resolved {
        Ok(target) => Ok(Prepared {
            account,
            target,
            cookies,
            bridged: false,
        }),
        Err(e) => {
            log_warn!("net", "could not resolve {address}: {e}");
            Err(plain(crate::gui::tooltip::translate(
                "disconnect.genericReason",
                &[crate::gui::tooltip::translate(
                    "disconnect.unknownHost",
                    &[],
                )],
            )))
        }
    }
}

fn arm_connection(
    generation: u64,
    cookies: Option<azalea::cookies::ServerCookies>,
    use_transport: bool,
    lan: bool,
) -> bool {
    let Some(shared) = SHARED.get() else {
        return false;
    };
    let s = shared.lock().unwrap();
    if s.session_ended || generation != BOT_GENERATION.load(std::sync::atomic::Ordering::SeqCst) {
        return false;
    }
    *azalea::join::NEXT_TRANSFER.lock() = cookies;
    azalea::join::USE_TRANSPORT.store(use_transport, std::sync::atomic::Ordering::SeqCst);
    azalea::join::LAN_SERVER.store(lan, std::sync::atomic::Ordering::SeqCst);
    true
}

#[derive(Clone, Component, Default)]
pub struct State {
    generation: u64,
    bridged: bool,
    local: bool,
    transferring: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl State {
    fn transferring(&self) -> bool {
        self.transferring.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub(crate) fn local(&self) -> bool {
        self.local
    }

    pub(crate) fn over(&self) -> bool {
        self.transferring() || stale_generation(self)
    }
}

fn stale_generation(state: &State) -> bool {
    state.generation != BOT_GENERATION.load(std::sync::atomic::Ordering::SeqCst)
}

async fn handle(bot: Client, event: Event, state: State) -> eyre::Result<()> {
    if stale_generation(&state) {
        bot.exit();
        return Ok(());
    }
    if state.transferring() {
        return Ok(());
    }
    let shared = match SHARED.get() {
        Some(s) => s,
        None => return Ok(()),
    };
    let started = crate::platform::time::Instant::now();
    let result = handle_event(bot, event, shared).await;
    crate::diag::note_event(started.elapsed().as_nanos() as u64, false);
    result
}

async fn handle_event(
    bot: Client,
    event: Event,
    shared: &'static crate::session::SharedMutex,
) -> eyre::Result<()> {
    match event {
        Event::Init => {
            viewwindow::apply_client_information_requests(&bot, shared);
        }
        Event::Login => {
            crate::diag::on_connected();
            if let Ok(mut live) = LIVE_CLIENT.try_lock() {
                *live = Some(bot.clone());
            }
            log_info!(
                "net",
                "connected; waiting for the server to stream the world"
            );
            {
                let mut s = shared.lock().unwrap();
                s.session.status =
                    Some(crate::lang::tr!("client.status.waiting_for_chunks").into());
                if !s.session_ended {
                    s.in_world = true;
                }
            }
            #[cfg(lua_mods)]
            crate::modules::script::joined();
        }
        Event::Spawn => {
            crate::diag::on_spawned();
            log_info!("net", "spawned; the world is up");
            #[cfg(lua_mods)]
            crate::modules::script::spawned();
            let mut s = shared.lock().unwrap();
            if s.session_ended {
                return Ok(());
            }
            s.in_world = true;
            if let Ok(pos) = bot.position() {
                s.session.player_pos = [pos.x, pos.y, pos.z];
                s.session.status = Some(
                    crate::lang::trf!(
                        "client.status.spawned",
                        format!("{:.1}", pos.x),
                        format!("{:.1}", pos.y),
                        format!("{:.1}", pos.z)
                    )
                    .into(),
                );
            }
        }
        Event::Tick => {
            tick::handle_tick(&bot, shared);
        }
        Event::ReceiveChunk(_) => {}
        Event::Chat(m) => chat_recv::handle_chat(&bot, shared, m),
        Event::Death(packet) => {
            let cause = packet.map(|p| crate::client::chat_text::to_spans(&p.message));
            #[cfg(lua_mods)]
            crate::modules::script::died(cause.iter().flatten().map(|s| s.text.as_str()).collect());
            let mut s = shared.lock().unwrap();
            s.session.death_cause = cause;
        }
        Event::Disconnect(reason) => {
            let msg = reason
                .as_ref()
                .map(|r| r.to_string())
                .unwrap_or_else(|| "no reason".to_string());
            crate::diag::on_disconnected();
            log_warn!("net", "disconnected: {msg}");
            bot.exit();
            reset_session_side_tables(false);

            let Ok(mut s) = shared.try_lock_for(DISCONNECT_LOCK_WAIT) else {
                log_warn!(
                    "net",
                    "the shared state stayed locked for longer than the disconnect handler was \
                     willing to wait, so the disconnect screen will not say why this connection \
                     ended. The connection is closed either way."
                );
                return Ok(());
            };
            let status = match &reason {
                Some(_) => crate::lang::trf!("client.status.disconnected_because", msg.as_str()),
                None => crate::lang::tr!("client.status.connection_lost").to_string(),
            };
            s.end_session(
                status,
                reason.as_ref().map(crate::client::chat_text::to_spans),
            );
            if let Some(FormattedText::Translatable(t)) = &reason
                && matches!(
                    t.key.as_str(),
                    "multiplayer.disconnect.chat_validation_failed"
                        | "multiplayer.disconnect.too_many_pending_chats"
                        | "multiplayer.disconnect.illegal_characters"
                )
            {
                s.session.chat_send_error = Some(msg);
            }
            drop(s);
        }
        Event::ConnectionFailed(err) => {
            crate::diag::on_disconnected();
            log_error!("net", "connection failed: {err}");
            bot.exit();
            let Ok(mut s) = shared.try_lock_for(DISCONNECT_LOCK_WAIT) else {
                log_warn!(
                    "net",
                    "the shared state stayed locked for longer than the failed-connection handler \
                     was willing to wait, so the menu will not say why the connection failed."
                );
                return Ok(());
            };
            let status = crate::lang::trf!("client.status.connection_failed", err);
            let spans = crate::text::parse_formatted(&status);
            s.end_session(status, Some(spans));
            drop(s);
        }
        _ => {}
    }
    Ok(())
}

fn reset_session_side_tables(blocking: bool) {
    #[cfg(feature = "replay")]
    crate::replay::session_ended();
    reset_side_tables(blocking);
}

fn reset_side_tables(blocking: bool) {
    fn clear<T: Default>(table: &crate::session::SideMutex<T>, blocking: bool) {
        let guard = if blocking {
            table.lock().ok()
        } else {
            table.try_lock().ok()
        };
        if let Some(mut guard) = guard {
            *guard = T::default();
        }
    }

    azalea::registry::unknown::reset();
    crate::blockentities::transient_blocks::clear();
    crate::client::tracking::set_post_effects(Vec::new());
    #[cfg(feature = "seed_cracker")]
    crate::modules::seed_cracker::disconnected();
    crate::modules::sound_esp::disconnected();
    crate::modules::locator_esp::disconnected();
    crate::modules::basefinder::disconnected();
    crate::modules::auto_totem::disconnected();
    crate::modules::reader::disconnected();
    crate::modules::message_aura::disconnected();
    #[cfg(feature = "click_gui")]
    crate::modules::locate::disconnected();
    #[cfg(feature = "click_gui")]
    crate::modules::fake_player::disconnected();
    #[cfg(feature = "world_download")]
    crate::modules::world_download::disconnected();
    #[cfg(voice_chat)]
    crate::voice_chat::disconnected();
    if let Some(q) = crate::CHUNK_Q.get() {
        q.next_level();
    }
    if blocking {
        reset_chunk_tracking();
    } else {
        reset_chunk_tracking_best_effort();
    }
    if let Some(q) = crate::CHUNK_Q.get() {
        q.reset();
    }
    if !crate::client::mesh_worker::forward_reset_level() {
        worldsync::send_light(lighting::LightJob::Reset);
    }

    clear(current_world(), blocking);
    clear(anim_states(), blocking);
    clear(head_yaws(), blocking);
    clear(equipment(), blocking);
    clear(attributes(), blocking);
    {
        use crate::client::tracking::{
            add_entity_data, cart_lerps, displays, entity_anims, leashes, meta_dirty,
            meta_index_18, on_grounds, passengers, velocities,
        };
        clear(cart_lerps(), false);
        crate::client::tracking::MINECART_IMPROVEMENTS
            .store(false, std::sync::atomic::Ordering::Relaxed);
        crate::client::tracking::VANILLA_FEATURES.store(true, std::sync::atomic::Ordering::Relaxed);
        clear(entity_anims(), false);
        clear(displays(), false);
        clear(meta_index_18(), false);
        clear(meta_dirty(), false);
        clear(on_grounds(), false);
        clear(velocities(), false);
        clear(add_entity_data(), false);
        clear(passengers(), false);
        clear(leashes(), false);
        crate::play::tracking_emitter::reset();
        crate::play::item_use::reset();
        crate::play::arrow_particles::reset();
        crate::play::entity_collect::reset_snapshots();
        #[cfg(feature = "audio")]
        crate::play::riding::sound::reset();
        #[cfg(feature = "audio")]
        crate::play::entity_sounds::reset();
    }
    crate::client::tracking::LOCAL_ENTITY_ID.store(i32::MIN, std::sync::atomic::Ordering::Relaxed);
    crate::client::tracking::set_camera_entity(None);
    crate::play::riding::reset(blocking);
    crate::play::rockets::reset(blocking);
    crate::play::interaction::reset_session_state();
    tick::reset_session_locals(blocking);

    tablist::reset();
    bossbar::reset();
    cooldowns::reset();
    crate::client::tracking::reset_maps();
    blockentities::feed::reset();
    crate::play::dialog::clear_tags();
    crate::client::recipes::clear_item_tags();
    crate::client::block_tags::clear();
    crate::client::packets::reset_unsecure_warning();
    crate::client::packets::reset_bad_light_layers();
    tick::reset_movement_warning();
}

pub(crate) fn request_disconnect() {
    let Some(shared) = SHARED.get() else { return };
    reset_session_side_tables(true);

    let mut s = shared.lock().unwrap();
    s.disconnect_requested = true;
    let live = !std::mem::replace(&mut s.session_ended, true);
    azalea::connection::STOP_READING.store(true, std::sync::atomic::Ordering::Relaxed);
    s.transfer_unseen = false;
    let cancelled = s.transfer.take();
    s.clear_session(crate::lang::tr!("client.status.disconnected").to_string());
    drop(s);
    LEFT.notify_waiters();
    if busy() {
        crate::diag::note_leaving();
    }
    #[cfg(all(unix, not(target_arch = "wasm32")))]
    if live {
        azalea_protocol::connect::force_close_last_tcp();
    }
    #[cfg(not(all(unix, not(target_arch = "wasm32"))))]
    let _ = live;
    if cancelled.is_some() {
        crate::platform::notify::disconnected(None);
    }
}

pub(crate) fn force_disconnect() -> bool {
    let Some(shared) = SHARED.get() else {
        return true;
    };
    let Ok(mut s) = shared.try_lock() else {
        return false;
    };
    if !crate::diag::force_disconnect_pending()
        || !BOT_STARTED.load(std::sync::atomic::Ordering::SeqCst)
    {
        return true;
    }
    if s.transfer.take().is_some() {
        s.session_ended = false;
    }
    let status = crate::lang::tr!("client.status.stalled").to_string();
    let spans = crate::text::parse_formatted(crate::lang::tr!("client.status.stalled_reason"));
    s.end_session(status, Some(spans));
    let notice = s.end_notice.take();
    drop(s);

    if !close_connection() {
        log_warn!(
            "net",
            "the bot app's own ECS could not be reached to ask it to close the connection, so \
             the socket is being severed directly instead."
        );
    }
    #[cfg(all(unix, not(target_arch = "wasm32")))]
    azalea_protocol::connect::force_close_last_tcp();
    if let Ok(mut live) = LIVE_CLIENT.try_lock() {
        *live = None;
    }
    crate::platform::notify::disconnected(notice.as_deref());
    crate::diag::set_watching(false);
    crate::diag::note_bot_stopped();
    BOT_GENERATION.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    BOT_STARTED.store(false, std::sync::atomic::Ordering::SeqCst);
    LEAKED_BOT_THREADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);

    reset_session_side_tables(false);
    true
}
