use azalea::local_player::WorldHolder;
use azalea_protocol::common::bitset::BitSet;
use azalea_protocol::packets::common::CommonPlayerSpawnInfo;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_protocol::packets::game::c_add_entity::unpack_degrees;
use azalea_protocol::packets::game::c_block_entity_data::ClientboundBlockEntityData;
use azalea_protocol::packets::game::c_game_event::EventType;
use azalea_protocol::packets::game::c_light_update::ClientboundLightUpdatePacketData;
use azalea_protocol::packets::game::c_waypoint::ClientboundWaypoint;
use std::sync::Arc;

use crate::blockentities;
use crate::client::tick::{held_item_patterned, item_id};
use crate::client::tracking::{
    GAME_TIME, LOCAL_ANIM_ID, LOCAL_VEHICLE_ID, add_entity_data, anim_states, apply_map_patch,
    entity_anims, equipment, head_yaws, mark_meta_dirty, meta_index_18, on_living_anim,
    overworld_clock, passengers, record_velocity, set_on_ground,
};
use crate::client::{viewwindow, worldsync};
use crate::entities::animation::EntityAnim;
use crate::lighting::ServerLight;
use crate::lighting::data_layer::{DataLayer, SIZE as LAYER_SIZE};
use crate::play::commands;
use crate::play::entity_collect::{METADATA_INDEX_18, entity_event};
use crate::renderer::HumanoidAnim;
use crate::renderer::environment;
use crate::session::{
    ChatEntry, ChatTag, MapDecoration, MapUpdate, SessionState, SharedMutex, WaypointInfo,
    WaypointKey, WaypointPos,
};
use crate::util::identifier::item_path;

thread_local! {
    static LAST_BLOCK_UPDATE: std::cell::Cell<
        Option<(azalea::BlockPos, azalea::block::BlockState)>,
    > = const { std::cell::Cell::new(None) };
}

fn new_local_player(session: &mut SessionState, common: &CommonPlayerSpawnInfo) {
    let info = &mut session.server_info;
    info.dimension = Some(common.dimension.to_string());
    info.hashed_seed = Some(common.seed);
    info.flat = Some(common.is_flat);
    session.health_epoch = session.health_epoch.wrapping_add(1);
    session.last_set_health = None;
    session.remote_breaking.clear();
    session.item_pickups.clear();
    session.item_activation = None;
    session.last_death.clone_from(&common.last_death_location);
}

pub(crate) fn handle_packet(
    world: &WorldHolder,
    shared: &SharedMutex,
    packet: &ClientboundGamePacket,
) {
    #[cfg(lua_mods)]
    crate::modules::script::packet(packet);
    crate::modules::sound_esp::packet(packet);
    crate::modules::reader::packet(world, packet);
    crate::modules::auto_clutch::packet(packet);
    crate::modules::new_chunks::packet(world, packet);
    crate::modules::coord_logger::packet(shared, packet);
    #[cfg(voice_chat)]
    crate::voice_chat::packet(packet);
    #[cfg(lua_mods)]
    if let ClientboundGamePacket::TagQuery(p) = packet {
        crate::modules::script::tag_query(p);
    }
    #[cfg(eagler_skins)]
    if let ClientboundGamePacket::CustomPayload(p) = packet
        && p.identifier.to_string() == crate::eagler::skins::V4_CHANNEL
    {
        crate::eagler::skins::receive_plugin(&p.data);
    }
    if let ClientboundGamePacket::Login(p) = packet {
        crate::client::tracking::LOCAL_ENTITY_ID
            .store(p.player_id.0, std::sync::atomic::Ordering::Relaxed);
        crate::client::tracking::set_camera_entity(None);
        LOCAL_VEHICLE_ID.store(-1, std::sync::atomic::Ordering::Relaxed);
        let mut s = shared.lock().unwrap();
        s.session.hardcore = p.hardcore;
        s.session.show_death_screen = p.show_death_screen;
        crate::log_info!(
            "gamerule",
            "reduced debug info {}",
            if p.reduced_debug_info { "on" } else { "off" }
        );
        let info = &mut s.session.server_info;
        info.max_players = Some(p.max_players);
        info.view_distance = Some(p.chunk_radius);
        info.simulation_distance = Some(p.simulation_distance);
        info.enforces_secure_chat = Some(p.enforces_secure_chat);
        info.online_mode = Some(p.online_mode);
        info.reduced_debug_info = Some(p.reduced_debug_info);
        new_local_player(&mut s.session, &p.common);
        s.session.chat_ack_pending = 0;
        s.session.chat_ack_last = None;
        drop(s);
        crate::play::tracking_emitter::reset();
        unsecure_server_warning(shared, p.enforces_secure_chat);
        crate::client::tick::request_attack_ticker_reset();
    }
    crate::play::inventory_bridge::log_server_answer(packet);
    if let ClientboundGamePacket::Respawn(p) = packet {
        crate::client::tracking::set_camera_entity(None);
        LOCAL_VEHICLE_ID.store(-1, std::sync::atomic::Ordering::Relaxed);
        let mut s = shared.lock().unwrap();
        new_local_player(&mut s.session, &p.common);
        s.session.horse = None;
        s.session.death_cause = None;
        drop(s);
        crate::play::tracking_emitter::reset();
        if let Some(anim) = anim_states().lock().unwrap().get_mut(&LOCAL_ANIM_ID) {
            anim.reset_hurt();
        }
        crate::client::tick::request_attack_ticker_reset();
    }
    if let ClientboundGamePacket::SetCamera(p) = packet {
        let id = p.camera_id.0;
        if id == crate::client::tracking::local_entity_id() {
            crate::client::tracking::set_camera_entity(None);
        } else if world.shared.read().entity_by_id.contains_key(&p.camera_id) {
            crate::client::tracking::set_camera_entity(Some(id));
        }
    }
    if let ClientboundGamePacket::SetHealth(p) = packet {
        let last = shared
            .lock()
            .unwrap()
            .session
            .last_set_health
            .replace(p.health);
        if last.is_some_and(|health| p.health < health)
            && let Some(anim) = anim_states().lock().unwrap().get_mut(&LOCAL_ANIM_ID)
        {
            anim.hurt();
        }
    }
    if let ClientboundGamePacket::SetDefaultSpawnPosition(p) = packet {
        shared.lock().unwrap().session.spawn_pos = Some(p.global_pos.clone());
    }
    #[cfg(feature = "audio")]
    if matches!(packet, ClientboundGamePacket::PlayerPosition(_)) {
        crate::play::player_sounds::forget_step_origin();
    }
    if matches!(packet, ClientboundGamePacket::PlayerPosition(_)) {
        crate::modules::elytra_fly::note_teleport();
        crate::modules::spear_kill::note_teleport();
        crate::modules::god_reach::note_teleport();
        crate::modules::kill_aura::note_teleport();
    }
    if matches!(
        packet,
        ClientboundGamePacket::PlayerPosition(_) | ClientboundGamePacket::MoveVehicle(_)
    ) {
        crate::modules::extra_hud::widgets::note_teleport();
    }
    if let ClientboundGamePacket::PlayerPosition(p) = packet
        && !p.relative.x
        && !p.relative.z
    {
        viewwindow::note_player_positioned(&world.partial.read());
    }

    trace(packet);
    if let ClientboundGamePacket::BlockUpdate(p) = packet {
        LAST_BLOCK_UPDATE.set(Some((p.pos, p.block_state)));
    }
    #[cfg(target_arch = "wasm32")]
    match packet {
        ClientboundGamePacket::BlockUpdate(_) => {
            crate::client::mesh_worker::tally::count("server block updates", 1)
        }
        ClientboundGamePacket::SectionBlocksUpdate(p) => crate::client::mesh_worker::tally::count(
            "server section updates",
            p.states.len() as u64,
        ),
        _ => {}
    }
    weather(packet);
    chunk_accounting(packet);
    server_lighting(world, packet);
    block_entities(world, shared, packet);
    animations(packet);
    entity_state(shared, packet);
    maps(shared, packet);
    session_state(world, shared, packet);
    level_lifecycle(world, shared, packet);
    crate::modules::gamemode_notifier::packet(shared, packet);
    crate::modules::logout_spots::packet(packet);
    crate::modules::locator_esp::packet(packet);
    crate::client::tablist::packet(shared, packet);
    crate::client::bossbar::packet(shared, packet);
    crate::client::sky_flash::packet(shared, packet);
    crate::client::hotbar_pop::packet(shared, packet);
    crate::client::cooldowns::packet(packet);
    crate::client::advancements::packet(world, shared, packet);
    crate::client::recipes::packet(world, shared, packet);
    crate::client::stats::packet(shared, packet);
    crate::client::server_screens::packet(shared, packet);
}

static UNSECURE_SEEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn unsecure_server_warning(shared: &SharedMutex, enforces_secure_chat: bool) {
    use std::sync::atomic::Ordering;

    if enforces_secure_chat || UNSECURE_SEEN.swap(true, Ordering::Relaxed) {
        return;
    }
    crate::session::queue_toasts(
        shared,
        [crate::gui::toast::ToastEvent::System {
            id: crate::gui::toast::SystemId::UnsecureServerWarning,
            title: crate::text::styled(
                &crate::gui::tooltip::translate("multiplayer.unsecureserver.toast.title", &[]),
                crate::text::Style::default(),
            ),
            message: crate::text::styled(
                &crate::gui::tooltip::translate("multiplayer.unsecureserver.toast", &[]),
                crate::text::Style::default(),
            ),
            multiline: true,
        }],
    );
}

static CUSHIONS: std::sync::Mutex<std::collections::BTreeSet<i32>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

fn onboard_hint(shared: &SharedMutex, cushion: bool) {
    use crate::gui::keybinds::{Action, KeyBinds};

    let key = KeyBinds::default()
        .bound(Action::Sneak)
        .display_name()
        .to_string();
    let text = crate::gui::tooltip::translate(
        if cushion {
            "mount.sit"
        } else {
            "mount.onboard"
        },
        &[key],
    );
    shared
        .lock()
        .unwrap()
        .session
        .set_action_bar(vec![crate::text::Span::new(text)]);
}

fn demo_event(shared: &SharedMutex, param: f32) {
    use crate::gui::keybinds::{Action, KeyBinds};
    use crate::gui::tooltip::translate;

    let binds = KeyBinds::default();
    let key = |action| binds.bound(action).display_name().to_string();
    let movement = || [Action::Forward, Action::Left, Action::Back, Action::Right].map(key);
    let lines = if param == 0.0 {
        vec![
            translate("demo.help.title", &[]),
            translate("demo.help.movementShort", &movement()),
            translate("demo.help.movementMouse", &[]),
            translate("demo.help.jump", &[key(Action::Jump)]),
            translate("demo.help.inventory", &[key(Action::Inventory)]),
            translate("demo.help.fullWrapped", &[]),
        ]
    } else if param == 101.0 {
        vec![translate("demo.help.movement", &movement())]
    } else if param == 102.0 {
        vec![translate("demo.help.jump", &[key(Action::Jump)])]
    } else if param == 103.0 {
        vec![translate("demo.help.inventory", &[key(Action::Inventory)])]
    } else if param == 104.0 {
        vec![translate("demo.day.6", &[key(Action::Screenshot)])]
    } else {
        return;
    };
    let mut s = shared.lock().unwrap();
    for line in lines {
        s.session.chat_incoming.push(ChatEntry::client(
            ChatTag::System,
            vec![crate::text::Span::colored(line, 0xFF_FFFF)],
        ));
    }
}

pub(crate) fn reset_unsecure_warning() {
    UNSECURE_SEEN.store(false, std::sync::atomic::Ordering::Relaxed);
}

fn trace(packet: &ClientboundGamePacket) {
    use azalea_protocol::packets::ProtocolPacket;
    crate::diag::note_packet(packet.name());
    if !crate::diag::tracing_packets() {
        return;
    }
    match packet {
        ClientboundGamePacket::TickingState(p) => {
            crate::diag::note_packet_detail(&format!(
                "tick rate {}, frozen {} (a frozen server still sends chunks)",
                p.tick_rate, p.is_frozen
            ));
        }
        ClientboundGamePacket::SetChunkCacheRadius(p) => {
            crate::diag::note_packet_detail(&format!(
                "server will stream {} chunks around the player",
                p.radius
            ));
        }
        ClientboundGamePacket::SetSimulationDistance(p) => {
            crate::diag::note_packet_detail(&format!(
                "simulation distance {}",
                p.simulation_distance
            ));
        }
        ClientboundGamePacket::GameEvent(p) => {
            crate::diag::note_packet_detail(&format!("{:?}", p.event));
        }
        _ => {}
    }
}

fn weather(packet: &ClientboundGamePacket) {
    let ClientboundGamePacket::GameEvent(p) = packet else {
        return;
    };
    match p.event {
        EventType::StartRaining => environment::set_rain_level(0.0),
        EventType::StopRaining => environment::set_rain_level(1.0),
        EventType::RainLevelChange => environment::set_rain_level(p.param),
        EventType::ThunderLevelChange => environment::set_thunder_level(p.param),
        _ => {}
    }
}

pub(crate) fn server_light(data: &ClientboundLightUpdatePacketData) -> ServerLight {
    ServerLight {
        sky: read_section_list(
            &data.sky_y_mask,
            &data.empty_sky_y_mask,
            &data.sky_updates[..],
        ),
        block: read_section_list(
            &data.block_y_mask,
            &data.empty_block_y_mask,
            &data.block_updates[..],
        ),
    }
}

fn read_section_list(
    y_mask: &BitSet,
    empty_mask: &BitSet,
    updates: &[Box<[u8]>],
) -> Vec<Option<DataLayer>> {
    fn bit(mask: &BitSet, i: usize) -> bool {
        mask.data
            .get(i / 8)
            .is_some_and(|byte| byte & (1u8 << (i % 8)) != 0)
    }
    let count = (y_mask.data.len().max(empty_mask.data.len())) * 8;
    let mut next = updates.iter();
    let mut out = Vec::with_capacity(count);

    for i in 0..count {
        let have_data = bit(y_mask, i);
        let have_empty = bit(empty_mask, i);
        out.push(match (have_data, have_empty) {
            (true, _) => next.next().and_then(|bytes| layer_from_bytes(bytes)),
            (false, true) => Some(DataLayer::empty()),
            (false, false) => None,
        });
    }

    out
}

fn layer_from_bytes(bytes: &[u8]) -> Option<DataLayer> {
    let Ok(array): Result<&[u8; LAYER_SIZE], _> = bytes.try_into() else {
        note_bad_light_layer(bytes.len());
        return None;
    };
    Some(DataLayer::from_wire(array))
}

static BAD_LIGHT_LAYERS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

const BAD_LIGHT_REPORT_EVERY: u32 = 1024;

pub(crate) fn reset_bad_light_layers() {
    BAD_LIGHT_LAYERS.store(0, std::sync::atomic::Ordering::Relaxed);
}

fn note_bad_light_layer(len: usize) {
    let seen = BAD_LIGHT_LAYERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if seen == 0 {
        crate::log_warn!(
            "light",
            "server sent a {len}-byte light layer, expected {LAYER_SIZE}; that section will read \
             as unlit. Further malformed layers are counted rather than logged."
        );
    } else if (seen + 1) % BAD_LIGHT_REPORT_EVERY == 0 {
        crate::log_warn!(
            "light",
            "{} malformed light layers from this server so far; those sections read as unlit",
            seen + 1
        );
    }
}

fn horse_slots(
    world: &WorldHolder,
    shared: &SharedMutex,
    container_id: i32,
    items: &[azalea_inventory::ItemStack],
) -> Option<Vec<crate::session::SlotStack>> {
    use crate::play::inventory_bridge::slot_stack;

    let advanced_tooltips = {
        let s = shared.lock().unwrap();
        let horse = s.session.horse.as_ref()?;
        if horse.container_id != container_id {
            return None;
        }
        s.session.advanced_tooltips
    };

    let world = world.shared.read();
    let registries = Some(&world.registries);
    Some(
        items
            .iter()
            .map(|i| slot_stack(i, registries, advanced_tooltips))
            .collect(),
    )
}

fn block_item_state(stack: &azalea_inventory::ItemStack) -> Option<u32> {
    use azalea::block::{BlockState, BlockTrait};
    use std::str::FromStr;

    let data = stack.as_present()?;
    let kind = azalea_registry::builtin::BlockKind::from_str(data.known_kind()?.to_str()).ok()?;
    let mut block = Box::<dyn BlockTrait>::from(BlockState::from(kind));
    if let Some(props) = data.get_component::<azalea_inventory::components::BlockState>() {
        for (name, value) in &props.properties {
            let _ = block.set_property(name, value);
        }
    }
    crate::play::entity_collect::block_state_id(block.as_block_state())
}

fn enchantment_id(world: &WorldHolder, clue: i16) -> Option<Box<str>> {
    if clue < 0 {
        return None;
    }
    registry_path::<azalea_registry::data::Enchantment>(world, clue as u32)
}

pub(crate) fn registry_path<R: azalea_registry::DataRegistry>(
    world: &WorldHolder,
    id: u32,
) -> Option<Box<str>> {
    use azalea_core::data_registry::DataRegistryWithKey;

    let world = world.shared.read();
    let entry = R::new_raw(id);
    let key = entry.key_owned(&world.registries)?;
    Some(Box::from(
        azalea_registry::DataRegistryKey::into_ident(key).path(),
    ))
}

fn modified_cost_count(
    base: i32,
    demand: i32,
    price_multiplier: f32,
    special_price_diff: i32,
) -> i32 {
    let surcharge = (base as f32 * demand.max(0) as f32 * price_multiplier).floor() as i32;
    base.saturating_add(surcharge.max(0))
        .saturating_add(special_price_diff)
        .max(1)
}

fn merchant_offers(
    world: &WorldHolder,
    p: &azalea_protocol::packets::game::c_merchant_offers::ClientboundMerchantOffers,
) -> crate::session::MerchantOffers {
    use crate::play::inventory_bridge::slot_stack;

    let world = world.shared.read();
    let registries = Some(&world.registries);
    let stack = |s: &azalea_inventory::ItemStack| slot_stack(s, registries, false);

    let offers = p
        .offers
        .iter()
        .map(|o| {
            let base = o.base_cost_a.count;
            let charged =
                modified_cost_count(base, o.demand, o.price_multiplier, o.special_price_diff);

            let mut cost_a = stack(&azalea_inventory::ItemStack::Present(
                o.base_cost_a.clone().into_item_stack(),
            ));
            let max_stack = crate::items::generated::item(cost_a.item).map_or(64, |d| d.max_stack);
            cost_a.count = charged.clamp(1, max_stack.max(1) as i32) as u8;
            let mut base_cost_a = cost_a.clone();
            base_cost_a.count = base.clamp(1, 255) as u8;

            crate::session::MerchantOffer {
                cost_a,
                base_cost_a,
                cost_b: o
                    .cost_b
                    .clone()
                    .map(|c| stack(&azalea_inventory::ItemStack::Present(c.into_item_stack())))
                    .unwrap_or_default(),
                result: stack(&o.result),
                out_of_stock: o.out_of_stock,
                uses: o.uses.max(0) as u32,
                max_uses: o.max_uses.max(0) as u32,
                xp: o.xp.max(0) as u32,
            }
        })
        .collect();

    crate::session::MerchantOffers {
        container_id: p.container_id,
        offers,
        level: p.villager_level,
        xp: p.villager_xp,
        show_progress: p.show_progress,
        can_restock: p.can_restock,
    }
}

fn stonecutter_recipes(
    world: &WorldHolder,
    p: &azalea_protocol::packets::game::c_update_recipes::ClientboundUpdateRecipes,
) -> Vec<crate::session::StonecutterRecipe> {
    let world = world.shared.read();
    let registries = Some(&world.registries);

    p.stonecutter_recipes
        .iter()
        .filter_map(|entry| {
            let azalea_registry::HolderSet::Direct { contents } = &entry.input.allowed else {
                return None;
            };
            let mut input: Vec<Box<str>> = contents.iter().map(|k| item_path(*k).into()).collect();
            input.sort_unstable();
            let result = slot_display_stack(&entry.recipe.option_display, registries)?;
            Some(crate::session::StonecutterRecipe {
                input: input.into_boxed_slice(),
                result,
            })
        })
        .collect()
}

fn slot_display_stack(
    display: &azalea_protocol::common::recipe::SlotDisplayData,
    registries: Option<&azalea_core::registry_holder::RegistryHolder>,
) -> Option<crate::session::SlotStack> {
    use crate::play::inventory_bridge::slot_stack;
    use azalea_protocol::common::recipe::SlotDisplayData as D;

    match display {
        D::Item(i) => {
            let item = item_path(i.item);
            (!item.is_empty()).then(|| crate::session::SlotStack {
                item,
                count: 1,
                ..Default::default()
            })
        }
        D::ItemStack(i) => Some(slot_stack(&i.stack, registries, false)),
        D::Composite(c) => c
            .contents
            .iter()
            .find_map(|d| slot_display_stack(d, registries)),
        _ => None,
    }
}

fn chunk_accounting(packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::LevelChunkWithLight(p) => {
            crate::diag::note_chunk_packet();
            viewwindow::note_stream_reach(p.x, p.z);
        }
        ClientboundGamePacket::SetChunkCacheCenter(p) => {
            crate::diag::note_cache_center((p.x, p.z));
        }
        _ => {}
    }
}

fn server_lighting(world: &WorldHolder, packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::LevelChunkWithLight(p) => {
            worldsync::note_chunk_received(&world.shared, p.x, p.z, worldsync::Arrival::Packet(p));
        }
        ClientboundGamePacket::LightUpdate(p) => {
            if !crate::client::mesh_worker::offer_light_update(p.x, p.z, &p.light_data) {
                worldsync::send_server_light(p.x, p.z, server_light(&p.light_data));
            }
        }
        ClientboundGamePacket::ChunksBiomes(p) => worldsync::note_biomes_changed(world, p),
        _ => {}
    }
}

fn block_entities(world: &WorldHolder, shared: &SharedMutex, packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::LevelChunkWithLight(p) => {
            blockentities::feed::on_chunk(p.x, p.z, &p.chunk_data.block_entities);
        }
        ClientboundGamePacket::BlockEntityData(p) => {
            blockentities::feed::on_block_entity_data(p);
            command_block_data(shared, p);
        }
        ClientboundGamePacket::BlockEvent(p) => {
            let destroyed = blockentities::feed::on_block_event(p, &world.shared);
            if !destroyed.is_empty() {
                let mut s = shared.lock().unwrap();
                for (pos, data) in destroyed {
                    crate::session::push_particle_emit(
                        &mut s.session.particle_emits,
                        crate::session::ParticleEmit::Event(crate::session::LevelEventEmit {
                            id: 2001,
                            pos,
                            data,
                            global: false,
                        }),
                    );
                }
            }
        }
        ClientboundGamePacket::BlockUpdate(p) => {
            blockentities::sim::piston::on_server_updates(std::iter::once((p.pos, p.block_state)));
        }
        ClientboundGamePacket::SectionBlocksUpdate(p) => {
            blockentities::sim::piston::on_server_updates(
                p.states.iter().map(|s| (p.section_pos + s.pos, s.state)),
            );
        }
        ClientboundGamePacket::BlockChangedAck(_) => blockentities::sim::piston::on_ack(),
        ClientboundGamePacket::TestInstanceBlockStatus(p) => test_instance_status(shared, p),
        _ => {}
    }
}

fn test_instance_status(
    shared: &SharedMutex,
    packet: &azalea_protocol::packets::game::c_test_instance_block_status::ClientboundTestInstanceBlockStatus,
) {
    let Some(pos) = shared.lock().unwrap().session.test_instance_pos else {
        return;
    };
    let error = blockentities::feed::game_master_tag([pos.x, pos.y, pos.z])
        .and_then(|(_, tag)| tag)
        .and_then(|tag| blockentities::game_master::test_instance_error(&tag));
    let status = crate::session::TestInstanceStatus {
        status: crate::client::chat_text::to_spans(&packet.status),
        size: packet.size.map(|s| [s.x, s.y, s.z]),
        error,
    };
    let mut s = shared.lock().unwrap();
    if s.session.test_instance_pos == Some(pos) {
        s.session.test_instance_status.push(status);
    }
}

fn command_block_data(shared: &SharedMutex, packet: &ClientboundBlockEntityData) {
    let mut s = shared.lock().unwrap();
    if s.session.command_block_pos != Some(packet.pos) {
        return;
    }
    let track_output = packet.tag.byte("TrackOutput").unwrap_or(1) != 0;
    let last_output = if track_output {
        packet
            .tag
            .get("LastOutput")
            .and_then(crate::client::chat_text::from_nbt_tag)
            .map(|text| crate::client::chat_text::to_plain(&text))
            .unwrap_or_default()
    } else {
        String::new()
    };
    s.session.command_block_data = Some(crate::session::CommandBlockData {
        command: packet
            .tag
            .string("Command")
            .map(|c| c.to_string())
            .unwrap_or_default(),
        track_output,
        last_output,
        automatic: packet.tag.byte("auto").unwrap_or(0) != 0,
    });
}

fn animations(packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::RotateHead(p) => {
            head_yaws()
                .lock()
                .unwrap()
                .insert(p.entity_id.0, unpack_degrees(p.y_head_rot));
        }
        ClientboundGamePacket::Animate(p) => {
            use azalea_protocol::packets::game::c_animate::AnimationAction;
            let crit = match p.action {
                AnimationAction::CriticalHit => Some(azalea::entity::particle::Particle::Crit),
                AnimationAction::MagicCriticalHit => {
                    Some(azalea::entity::particle::Particle::EnchantedHit)
                }
                _ => None,
            };
            if let Some(particle) = crit {
                crate::play::tracking_emitter::start(
                    p.id.0,
                    particle,
                    crate::play::tracking_emitter::DEFAULT_LIFE,
                    None,
                );
            }
        }
        ClientboundGamePacket::SwingAnimation(p) => {
            use azalea_protocol::packets::game::s_interact::InteractionHand;
            let off_hand = p.hand == InteractionHand::OffHand;
            let ours = p.entity_id.0 == crate::client::tracking::local_entity_id();
            let held = crate::util::wire_before_26_3()
                .then(|| {
                    if ours {
                        let held = crate::client::tracking::local_swing().lock().unwrap();
                        return Some(held[usize::from(off_hand)]);
                    }
                    equipment()
                        .lock()
                        .unwrap()
                        .get(&p.entity_id.0)
                        .map(|e| e.swing[usize::from(off_hand)])
                })
                .flatten();
            let animation =
                held.unwrap_or_else(|| crate::entities::living::SwingAnimation::from(&p.animation));
            let id = if ours { LOCAL_ANIM_ID } else { p.entity_id.0 };
            anim_states()
                .lock()
                .unwrap()
                .entry(id)
                .or_default()
                .swing_hand(off_hand, animation);
            if let Some(anim) = entity_anims().lock().unwrap().get_mut(&p.entity_id.0) {
                anim.swing_hand(off_hand, animation);
            }
        }
        ClientboundGamePacket::ProjectilePower(p) => {
            if let Some(anim) = entity_anims().lock().unwrap().get_mut(&p.id.0) {
                anim.set_acceleration_power(p.acceleration_power);
            }
        }
        ClientboundGamePacket::HurtAnimation(p) => {
            on_living_anim(p.id.0, |anim| anim.hurt_from(p.yaw), EntityAnim::hurt);
        }
        ClientboundGamePacket::DamageEvent(p) => {
            on_living_anim(p.entity_id.0, HumanoidAnim::damage, EntityAnim::damage);
        }
        ClientboundGamePacket::EntityEvent(p) if p.event_id == entity_event::KINETIC_HIT => {
            crate::play::spear::kinetic_hit(p.entity_id.0);
        }
        ClientboundGamePacket::EntityEvent(p)
            if p.event_id == entity_event::USE_ITEM_COMPLETE
                && p.entity_id.0 == crate::client::tracking::local_entity_id() =>
        {
            crate::play::interaction::note_use_completed();
        }
        ClientboundGamePacket::EntityEvent(p)
            if p.event_id == entity_event::BOAT_BUBBLE_DOWN
                || p.event_id == entity_event::BOAT_BUBBLE_UP =>
        {
            crate::play::riding::note_bubble_column(
                p.entity_id.0,
                p.event_id == entity_event::BOAT_BUBBLE_DOWN,
            );
        }
        ClientboundGamePacket::EntityEvent(p) if p.event_id == entity_event::ARROW_POOF => {
            crate::play::arrow_particles::poof(p.entity_id.0);
        }
        ClientboundGamePacket::EntityEvent(p) if p.event_id == entity_event::IN_LOVE_HEARTS => {
            crate::modules::auto_breed::hearts(p.entity_id.0);
        }
        ClientboundGamePacket::EntityEvent(p) => {
            if let Some(anim) = entity_anims().lock().unwrap().get_mut(&p.entity_id.0) {
                match p.event_id {
                    entity_event::JUMP => anim.jump(),
                    entity_event::START_ATTACKING => anim.attack_animation(),
                    entity_event::SQUID_ANIM_SYNCH => anim.squid_anim_sync(),
                    entity_event::START_RAM => anim.lower_head(true),
                    entity_event::END_RAM => anim.lower_head(false),
                    entity_event::SHAKE_WETNESS => anim.shake_wetness(),
                    entity_event::CANCEL_SHAKE_WETNESS => anim.cancel_shake(),
                    entity_event::EAT_GRASS => anim.eat_grass(),
                    entity_event::OFFER_FLOWER => anim.offer_flower(true),
                    entity_event::STOP_OFFER_FLOWER => anim.offer_flower(false),
                    entity_event::ARMORSTAND_WOBBLE => anim.wiggle(),
                    entity_event::RAVAGER_STUNNED => anim.stunned(),
                    entity_event::TENDRILS_SHIVER => anim.tendril_shiver(),
                    entity_event::SONIC_CHARGE => anim.sonic_charge(),
                    entity_event::ARMADILLO_PEEK => anim.armadillo_peek(),
                    entity_event::SHAKE => anim.creaking_shake(),
                    entity_event::TNT_PRIME => anim.prime_tnt_minecart(),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn maps(shared: &SharedMutex, packet: &ClientboundGamePacket) {
    let ClientboundGamePacket::MapItemData(p) = packet else {
        return;
    };
    let id = p.map_id as i32;
    let decorations: Option<Arc<Vec<MapDecoration>>> = p.decorations.as_ref().map(|list| {
        Arc::new(
            list.iter()
                .map(|d| MapDecoration {
                    kind: d.decoration_type as u8,
                    x: d.x,
                    y: d.y,
                    rot: d.rot as u8 & 15,
                    name: d
                        .name
                        .as_ref()
                        .map(|name| crate::client::chat_text::to_spans(name).into()),
                })
                .collect(),
        )
    });
    let list = decorations.as_deref().map(Vec::as_slice);
    let dirty = match &p.color_patch.0 {
        Some(patch) => apply_map_patch(
            id,
            p.scale,
            p.locked,
            patch.start_x,
            patch.start_y,
            patch.width,
            patch.height,
            &patch.map_colors,
            list,
        ),
        None => apply_map_patch(id, p.scale, p.locked, 0, 0, 0, 0, &[], list),
    };
    let mut s = shared.lock().unwrap();
    match s.session.map_updates.iter_mut().find(|u| u.id == id) {
        Some(pending) => {
            pending.dirty = pending.dirty.union(dirty);
            if decorations.is_some() {
                pending.decorations = decorations;
            }
        }
        None => s.session.map_updates.push(MapUpdate {
            id,
            dirty,
            decorations,
        }),
    }
}

fn entity_state(shared: &SharedMutex, packet: &ClientboundGamePacket) {
    use std::sync::atomic::Ordering;

    match packet {
        ClientboundGamePacket::SetPassengers(p) => {
            let new: Vec<i32> = p.passengers.iter().map(|id| id.0).collect();
            for id in &new {
                mark_meta_dirty(*id);
            }
            mark_meta_dirty(p.vehicle.0);
            let local = crate::client::tracking::local_entity_id();
            if new.contains(&local) {
                LOCAL_VEHICLE_ID.store(p.vehicle.0, Ordering::Relaxed);
                crate::play::riding::forget_removed_vehicle(None);
            } else if LOCAL_VEHICLE_ID.load(Ordering::Relaxed) == p.vehicle.0 {
                LOCAL_VEHICLE_ID.store(-1, Ordering::Relaxed);
            }
            let boarded = new.contains(&local);
            let old = passengers().lock().unwrap().insert(p.vehicle.0, new);
            if boarded && !old.as_ref().is_some_and(|o| o.contains(&local)) {
                crate::play::riding::note_boarded(p.vehicle.0);
                let cushion = CUSHIONS.lock().unwrap().contains(&p.vehicle.0);
                onboard_hint(shared, cushion);
            }
            for id in old.into_iter().flatten() {
                mark_meta_dirty(id);
            }
        }
        ClientboundGamePacket::SetEntityLink(p) => {
            let mut map = crate::client::tracking::leashes().lock().unwrap();
            match p.dest_id.0 {
                0 => map.remove(&p.source_id.0),
                holder => map.insert(p.source_id.0, holder),
            };
        }
        ClientboundGamePacket::UpdateAttributes(p) => {
            crate::client::tracking::update_attributes(p);
        }
        ClientboundGamePacket::MoveVehicle(p) => {
            crate::play::riding::note_vehicle_correction(
                p.pos,
                p.look_direction.y_rot(),
                p.look_direction.x_rot(),
            );
        }
        ClientboundGamePacket::AddEntity(p) => {
            crate::play::riding::forget_removed_vehicle(Some(p.id.0));
            mark_meta_dirty(p.id.0);
            crate::client::tracking::entity_added(
                p.id.0,
                p.entity_type,
                p.position,
                unpack_degrees(p.y_rot),
                unpack_degrees(p.x_rot),
            );
            use azalea_registry::builtin::EntityKind;
            {
                let mut cushions = CUSHIONS.lock().unwrap();
                if p.entity_type == EntityKind::Cushion {
                    cushions.insert(p.id.0);
                } else {
                    cushions.remove(&p.id.0);
                }
            }
            if matches!(
                p.entity_type,
                EntityKind::FallingBlock
                    | EntityKind::ItemFrame
                    | EntityKind::GlowItemFrame
                    | EntityKind::Painting
                    | EntityKind::FishingBobber
                    | EntityKind::Arrow
                    | EntityKind::SpectralArrow
                    | EntityKind::Trident
            ) {
                add_entity_data().lock().unwrap().insert(p.id.0, p.data);
            }
            record_velocity(p.id.0, p.movement.to_vec3());
            head_yaws()
                .lock()
                .unwrap()
                .insert(p.id.0, unpack_degrees(p.y_head_rot));
        }
        ClientboundGamePacket::SetEntityMotion(p) => {
            record_velocity(p.id.0, p.delta.to_vec3());
        }
        ClientboundGamePacket::MoveMinecartAlongTrack(p) => {
            if crate::client::tracking::minecart_improvements() {
                let steps = p
                    .lerp_steps
                    .iter()
                    .map(|s| crate::util::minecart_lerp::Step {
                        pos: [s.position.x, s.position.y, s.position.z],
                        movement: [s.movement.x, s.movement.y, s.movement.z],
                        y_rot: unpack_degrees(s.y_rot as i8),
                        x_rot: unpack_degrees(s.x_rot as i8),
                        weight: s.weight,
                    });
                crate::client::tracking::cart_lerps()
                    .lock()
                    .unwrap()
                    .entry(p.entity_id.0)
                    .or_default()
                    .push(steps);
            }
        }
        ClientboundGamePacket::SetEntityData(p) => {
            use azalea::entity::EntityDataValue;
            if crate::client::tracking::display_data(p.id.0, &p.packed_items.0) {
                return;
            }
            mark_meta_dirty(p.id.0);
            if p.packed_items
                .0
                .iter()
                .any(|item| matches!(item.value, EntityDataValue::Direction(_)))
            {
                crate::log_debug!(
                    "itemframe",
                    "set_entity_data id={} items={:?}",
                    p.id.0,
                    p.packed_items.0
                );
            }
            for item in &p.packed_items.0 {
                if item.index == METADATA_INDEX_18
                    && let EntityDataValue::Byte(bits) = item.value
                {
                    meta_index_18().lock().unwrap().insert(p.id.0, bits);
                }
            }
        }
        ClientboundGamePacket::MoveEntityPos(p) => {
            set_on_ground(p.entity_id.0, p.properties.on_ground());
            crate::client::tracking::move_entity(p.entity_id.0, Some(&p.delta), None);
        }
        ClientboundGamePacket::MoveEntityPosRot(p) => {
            set_on_ground(p.entity_id.0, p.properties.on_ground());
            let rotation = (
                unpack_degrees(p.look_direction.y_rot),
                unpack_degrees(p.look_direction.x_rot),
            );
            crate::client::tracking::move_entity(p.entity_id.0, Some(&p.delta), Some(rotation));
        }
        ClientboundGamePacket::MoveEntityRot(p) => {
            set_on_ground(p.entity_id.0, p.on_ground);
            let rotation = (
                unpack_degrees(p.look_direction.y_rot),
                unpack_degrees(p.look_direction.x_rot),
            );
            crate::client::tracking::move_entity(p.entity_id.0, None, Some(rotation));
        }
        ClientboundGamePacket::TeleportEntity(p) => {
            set_on_ground(p.id.0, p.on_ground);
            crate::play::riding::note_vehicle_teleport(p);
            crate::play::riding::note_removed_vehicle_teleport(p);
            crate::client::tracking::teleport_entity(p.id.0, &p.change, &p.relative);
        }
        ClientboundGamePacket::RemoveEntities(p) => {
            let ids: Vec<i32> = p.entity_ids.iter().map(|id| id.0).collect();
            crate::play::riding::note_removed(&ids);
            if crate::client::tracking::local_vehicle_id().is_some_and(|id| ids.contains(&id)) {
                LOCAL_VEHICLE_ID.store(-1, Ordering::Relaxed);
            }
        }
        ClientboundGamePacket::EntityPositionSync(p) => {
            set_on_ground(p.id.0, p.on_ground);
            crate::client::tracking::sync_entity(
                p.id.0,
                &p.position,
                p.look_direction.y_rot(),
                p.look_direction.x_rot(),
            );
        }
        _ => {}
    }
}

fn session_state(world: &WorldHolder, shared: &SharedMutex, packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::PostEffects(p) => crate::client::tracking::set_post_effects(
            p.post_effects.iter().map(ToString::to_string).collect(),
        ),
        ClientboundGamePacket::AddTransientBlock(p) => crate::blockentities::transient_blocks::add(
            [p.pos.x, p.pos.y, p.pos.z],
            u32::from(p.block_state),
        ),
        ClientboundGamePacket::TakeItemEntity(p) => crate::play::item_pickup::take(shared, p),
        ClientboundGamePacket::BlockDestruction(p) => {
            let remote = &mut shared.lock().unwrap().session.remote_breaking;
            if p.progress <= 9 {
                remote.insert(
                    p.id.0,
                    crate::session::RemoteBreak {
                        pos: [p.pos.x, p.pos.y, p.pos.z],
                        stage: p.progress,
                        age: 0,
                    },
                );
            } else {
                remote.remove(&p.id.0);
            }
        }
        ClientboundGamePacket::EntityEvent(p)
            if (entity_event::PERMISSION_LEVEL_ALL..=entity_event::PERMISSION_LEVEL_OWNERS)
                .contains(&p.event_id)
                && p.entity_id.0 == crate::client::tracking::local_entity_id() =>
        {
            shared.lock().unwrap().session.op_level =
                p.event_id - entity_event::PERMISSION_LEVEL_ALL;
        }
        ClientboundGamePacket::EntityEvent(p)
            if p.event_id == entity_event::PROTECTED_FROM_DEATH =>
        {
            crate::play::totem::protected_from_death(shared, p.entity_id.0);
        }
        ClientboundGamePacket::GameEvent(p) if p.event == EventType::ImmediateRespawn => {
            shared.lock().unwrap().session.show_death_screen = p.param == 0.0;
        }
        ClientboundGamePacket::GameEvent(p) if p.event == EventType::GuardianElderEffect => {
            let mut s = shared.lock().unwrap();
            s.session.elder_guardian_effects += 1;
            #[cfg(feature = "audio")]
            if (p.param + 0.5).floor() as i32 == 1 {
                let at = s.session.player_pos;
                drop(s);
                crate::audio::play_at(
                    "entity.elder_guardian.curse",
                    crate::audio::SoundCategory::Hostile,
                    at,
                    1.0,
                    1.0,
                );
            }
        }
        ClientboundGamePacket::GameEvent(p) if p.event == EventType::DemoEvent => {
            demo_event(shared, p.param);
        }
        ClientboundGamePacket::EntityEvent(p)
            if (p.event_id == entity_event::REDUCED_DEBUG_INFO
                || p.event_id == entity_event::FULL_DEBUG_INFO)
                && p.entity_id.0 == crate::client::tracking::local_entity_id() =>
        {
            let on = p.event_id == entity_event::REDUCED_DEBUG_INFO;
            crate::log_info!(
                "gamerule",
                "reduced debug info {}",
                if on { "on" } else { "off" }
            );
            shared
                .lock()
                .unwrap()
                .session
                .server_info
                .reduced_debug_info = Some(on);
        }
        ClientboundGamePacket::OpenSignEditor(p) => {
            use crate::session::SignEditKind;
            let world_block = world
                .shared
                .read()
                .get_block_state(p.pos)
                .map(|state| crate::blocks::block_name(state).to_string());
            let updated_block = LAST_BLOCK_UPDATE
                .get()
                .filter(|(pos, _)| *pos == p.pos)
                .map(|(_, state)| crate::blocks::block_name(state));
            let key = [p.pos.x, p.pos.y, p.pos.z];
            let sign = blockentities::feed::sign_at(key);
            let mut s = shared.lock().unwrap();
            let entry = s.session.block_entities.get(&key);
            let Some((kind, wood)) = entry
                .and_then(|info| SignEditKind::from_block(&info.state.block))
                .or_else(|| world_block.as_deref().and_then(SignEditKind::from_block))
                .or_else(|| updated_block.and_then(SignEditKind::from_block))
            else {
                crate::log_warn!(
                    "sign",
                    "ignoring OpenSignEditor at {:?}: no sign there",
                    p.pos
                );
                return;
            };
            let face = sign
                .map(|sign| {
                    if p.is_front_text {
                        sign.front
                    } else {
                        sign.back
                    }
                })
                .unwrap_or_default();
            let in_world = world_block
                .as_deref()
                .and_then(SignEditKind::from_block)
                .is_some();
            let blank = in_world
                && s.session.container_id == 0
                && face.replies.iter().all(|line| line.trim().is_empty());
            let req = crate::session::SignEditRequest {
                pos: p.pos,
                front: p.is_front_text,
                kind,
                wood,
                face,
                blank,
                #[cfg(lua_mods)]
                offered: false,
            };
            #[cfg(lua_mods)]
            let mods_first = crate::modules::script::wants_signs();
            #[cfg(not(lua_mods))]
            let mods_first = false;
            let session = &mut s.session;
            if !crate::modules::builder::answer_sign(session, p.pos)
                && !crate::modules::sign_writer::opened(session, p.pos)
                && (mods_first || !crate::modules::auto_sign::answer(session, &req))
            {
                session.sign_editor_open = Some(req);
            }
        }
        ClientboundGamePacket::OpenBook(p) => {
            shared.lock().unwrap().session.book_open = Some(hand(p.hand));
        }
        ClientboundGamePacket::ContainerSetData(p) => {
            let clue = (p.id as usize)
                .checked_sub(4)
                .filter(|row| *row < 3)
                .map(|row| (row, enchantment_id(world, p.value as i16)));

            let mut s = shared.lock().unwrap();
            if let Some(slot) = s.session.container_data.get_mut(p.id as usize) {
                *slot = p.value as i16;
            }
            if let Some((row, name)) = clue {
                s.session.enchant_clues[row] = name;
            }
        }
        ClientboundGamePacket::MountScreenOpen(p) => {
            let mut s = shared.lock().unwrap();
            s.session.horse = Some(crate::session::HorseMenu {
                container_id: p.container_id,
                columns: p.inventory_columns.min(5) as u8,
                state_id: 0,
                slots: Vec::new(),
            });
            s.session.horse_published_state_id = u32::MAX;
        }
        ClientboundGamePacket::ContainerSetContent(p) => {
            let Some(slots) = horse_slots(world, shared, p.container_id, &p.items) else {
                return;
            };
            let mut s = shared.lock().unwrap();
            if let Some(horse) = s.session.horse.as_mut() {
                horse.slots = slots;
                horse.state_id = p.state_id;
            }
        }
        ClientboundGamePacket::ContainerSetSlot(p) => {
            let Some(mut slots) = horse_slots(
                world,
                shared,
                p.container_id,
                std::slice::from_ref(&p.item_stack),
            ) else {
                return;
            };
            let mut s = shared.lock().unwrap();
            if let Some(horse) = s.session.horse.as_mut()
                && let Some(dst) = horse.slots.get_mut(p.slot as usize)
            {
                *dst = slots.remove(0);
                horse.state_id = p.state_id;
            }
        }
        ClientboundGamePacket::ContainerClose(_) => {
            shared.lock().unwrap().session.horse = None;
        }
        ClientboundGamePacket::MerchantOffers(p) => {
            let offers = merchant_offers(world, p);
            shared.lock().unwrap().session.merchant = Some(Arc::new(offers));
        }
        ClientboundGamePacket::UpdateRecipes(p) => {
            let recipes = stonecutter_recipes(world, p);
            shared.lock().unwrap().session.stonecutter_recipes = recipes.into();
        }
        ClientboundGamePacket::Commands(p) => {
            let tree = commands::CommandTree::from_stubs(&p.entries, p.root_index);
            shared.lock().unwrap().session.command_tree = Some(Arc::new(tree));
        }
        ClientboundGamePacket::CommandSuggestions(p) => {
            let range = commands::Range::between(
                p.suggestions.range().start(),
                p.suggestions.range().end(),
            );
            let list = p
                .suggestions
                .list()
                .iter()
                .map(|s| commands::Suggestion {
                    range,
                    text: s.text(),
                    tooltip: s.tooltip.clone(),
                })
                .collect();
            shared.lock().unwrap().session.suggestion_reply =
                Some((p.id, commands::Suggestions { range, list }));
        }
        ClientboundGamePacket::CustomChatCompletions(p) => {
            use azalea_protocol::packets::game::c_custom_chat_completions::Action;
            let mut s = shared.lock().unwrap();
            match p.action {
                Action::Add => s
                    .session
                    .custom_completions
                    .extend(p.entries.iter().cloned()),
                Action::Remove => s
                    .session
                    .custom_completions
                    .retain(|e| !p.entries.contains(e)),
                Action::Set => s.session.custom_completions = p.entries.clone(),
            }
        }
        ClientboundGamePacket::SetEquipment(p) => {
            use crate::entities::render::humanoid::armor::Look;
            use azalea_inventory::components::{BannerPatterns, EquipmentSlot};
            mark_meta_dirty(p.entity_id.0);
            let patterned = p.slots.slots.iter().any(|(_, s)| {
                s.as_present().is_some_and(|d| {
                    d.get_component::<BannerPatterns>().is_some()
                        || d.get_component::<azalea_inventory::components::Trim>()
                            .is_some()
                        || d.get_component::<azalea_inventory::components::Enchantments>()
                            .is_some_and(|e| !e.levels.is_empty())
                })
            });
            let (mut main_hand, mut off_hand, mut head) = (None, None, None);
            let mut looks = [Look::default(); 4];
            let mut trims: [Option<&'static str>; 4] = [None; 4];
            let mut worn = [crate::util::combat::Worn::default(); 4];
            let mut stacks: [Option<crate::session::SlotStack>; 4] = Default::default();
            let mut hand_stacks: [Option<crate::session::SlotStack>; 2] = Default::default();
            {
                let guard = patterned.then(|| world.shared.read());
                let registries = guard.as_deref().map(|w| &w.registries);
                let item =
                    |stack: &azalea_inventory::ItemStack| held_item_patterned(stack, registries);
                let trim = |stack: &azalea_inventory::ItemStack, look: Look| {
                    look.asset().and_then(|asset| {
                        crate::entities::render::humanoid::trim::resolve(stack, asset, registries)
                    })
                };
                use azalea_inventory::components::EquipmentSlotGroup as Group;
                let wear = |stack: &azalea_inventory::ItemStack, group: Group| {
                    crate::util::combat::Worn::of(stack, group, registries)
                };
                let gui = |stack: &azalea_inventory::ItemStack| {
                    Some(crate::play::inventory_bridge::slot_stack(
                        stack, registries, false,
                    ))
                };
                for (slot, stack) in &p.slots.slots {
                    match slot {
                        EquipmentSlot::Mainhand => {
                            main_hand = Some(item(stack));
                            hand_stacks[0] = gui(stack);
                        }
                        EquipmentSlot::Offhand => {
                            off_hand = Some(item(stack));
                            hand_stacks[1] = gui(stack);
                        }
                        EquipmentSlot::Head => {
                            head = Some(item(stack));
                            looks[0] = Look::of(stack, *slot);
                            trims[0] = trim(stack, looks[0]);
                            worn[0] = wear(stack, Group::Head);
                            stacks[0] = gui(stack);
                        }
                        EquipmentSlot::Chest => {
                            looks[1] = Look::of(stack, *slot);
                            trims[1] = trim(stack, looks[1]);
                            worn[1] = wear(stack, Group::Chest);
                            stacks[1] = gui(stack);
                        }
                        EquipmentSlot::Legs => {
                            looks[2] = Look::of(stack, *slot);
                            trims[2] = trim(stack, looks[2]);
                            worn[2] = wear(stack, Group::Legs);
                            stacks[2] = gui(stack);
                        }
                        EquipmentSlot::Feet => {
                            looks[3] = Look::of(stack, *slot);
                            trims[3] = trim(stack, looks[3]);
                            worn[3] = wear(stack, Group::Feet);
                            stacks[3] = gui(stack);
                        }
                        _ => {}
                    }
                }
            }
            let mut map = equipment().lock().unwrap();
            let entry = map.entry(p.entity_id.0).or_default();
            #[cfg(feature = "world_download")]
            for (slot, stack) in &p.slots.slots {
                entry.stacks[*slot as usize] = stack.clone();
            }
            let foil = |stack: &azalea_inventory::ItemStack| {
                stack
                    .as_present()
                    .is_some_and(crate::items::glint::has_foil)
            };
            let consume = |stack: &azalea_inventory::ItemStack| {
                stack
                    .as_present()
                    .and_then(crate::items::consume::Consumption::of)
            };
            let swing = |stack: &azalea_inventory::ItemStack| {
                stack
                    .as_present()
                    .map(crate::items::kinetic::attack_animation)
                    .unwrap_or_default()
            };
            for (slot, stack) in &p.slots.slots {
                match slot {
                    EquipmentSlot::Mainhand => {
                        entry.main_hand = main_hand.take().unwrap_or_default();
                        entry.consume[0] = consume(stack);
                        entry.swing[0] = swing(stack);
                    }
                    EquipmentSlot::Offhand => {
                        entry.off_hand = off_hand.take().unwrap_or_default();
                        entry.consume[1] = consume(stack);
                        entry.swing[1] = swing(stack);
                    }
                    EquipmentSlot::Head => {
                        entry.head = head.take().unwrap_or_default();
                        entry.armor_look[0] = looks[0];
                        entry.armor_foil[0] = foil(stack);
                        entry.armor_trim[0] = trims[0];
                        entry.worn[0] = worn[0];
                    }
                    EquipmentSlot::Chest => {
                        entry.chestplate = item_id(stack);
                        entry.armor_look[1] = looks[1];
                        entry.armor_foil[1] = foil(stack);
                        entry.armor_trim[1] = trims[1];
                        entry.worn[1] = worn[1];
                    }
                    EquipmentSlot::Legs => {
                        entry.leggings = item_id(stack);
                        entry.armor_look[2] = looks[2];
                        entry.armor_foil[2] = foil(stack);
                        entry.armor_trim[2] = trims[2];
                        entry.worn[2] = worn[2];
                    }
                    EquipmentSlot::Feet => {
                        entry.boots = item_id(stack);
                        entry.armor_look[3] = looks[3];
                        entry.armor_foil[3] = foil(stack);
                        entry.armor_trim[3] = trims[3];
                        entry.worn[3] = worn[3];
                    }
                    EquipmentSlot::Body => {
                        entry.body_armor = item_id(stack);
                        entry.body_look = Look::of(stack, *slot);
                        entry.body_block = block_item_state(stack);
                    }
                    EquipmentSlot::Saddle => {
                        entry.saddle = item_id(stack);
                        entry.saddle_block = block_item_state(stack);
                    }
                }
            }
            if stacks.iter().any(Option::is_some) {
                let armor = Arc::make_mut(&mut entry.armor);
                for (dst, src) in armor.iter_mut().zip(stacks) {
                    if let Some(src) = src {
                        *dst = src;
                    }
                }
            }
            if hand_stacks.iter().any(Option::is_some) {
                let hands = Arc::make_mut(&mut entry.hands);
                for (dst, src) in hands.iter_mut().zip(hand_stacks) {
                    if let Some(src) = src {
                        *dst = src;
                    }
                }
            }
            let swing = entry.swing;
            drop(map);
            crate::client::tracking::on_living_anim(
                p.entity_id.0,
                |anim| anim.follow_held_swing(swing),
                |anim| anim.follow_held_swing(swing),
            );
        }
        ClientboundGamePacket::ChangeDifficulty(p) => {
            crate::client::tracking::DIFFICULTY
                .store(p.difficulty as u8, std::sync::atomic::Ordering::Relaxed);
            shared.lock().unwrap().session.server_info.difficulty_locked = Some(p.locked);
        }
        ClientboundGamePacket::GameRuleValues(p) => {
            let values = p
                .values
                .iter()
                .map(|(rule, value)| {
                    let id = rule.to_str();
                    (
                        id.strip_prefix("minecraft:").unwrap_or(id).to_owned(),
                        value.clone(),
                    )
                })
                .collect();
            shared.lock().unwrap().session.gamerule_values = Some(values);
        }
        ClientboundGamePacket::SetChunkCacheRadius(p) => {
            shared.lock().unwrap().session.server_info.view_distance = Some(p.radius);
        }
        ClientboundGamePacket::SetSimulationDistance(p) => {
            shared
                .lock()
                .unwrap()
                .session
                .server_info
                .simulation_distance = Some(p.simulation_distance);
        }
        ClientboundGamePacket::CustomPayload(p) => {
            crate::client::dialogs::brand(shared, &p.identifier, &p.data)
        }
        ClientboundGamePacket::SetTime(p) => {
            crate::client::tps::on_set_time();
            GAME_TIME.store(p.game_time as i64, std::sync::atomic::Ordering::Relaxed);
            let clock = overworld_clock(world, p);
            let end = crate::client::tracking::end_clock(world, p);
            let mut s = shared.lock().unwrap();
            match end {
                Some((ticks, partial, rate)) => {
                    s.session
                        .end_clock
                        .set(p.game_time as i64, ticks, partial, rate)
                }
                None => {
                    s.session.end_clock.tick(p.game_time as i64);
                }
            }
            s.session.game_time = p.game_time as u64;
            if let Some(clock) = clock {
                let runs = s.session.world_run.runs;
                s.session.day_clock.resync(clock, runs);
            }
        }
        ClientboundGamePacket::SetActionBarText(p) => {
            let spans = crate::client::chat_text::to_spans(&p.text);
            shared.lock().unwrap().session.set_action_bar(spans);
        }
        ClientboundGamePacket::SetTitleText(p) => {
            let spans = crate::client::chat_text::to_spans(&p.text);
            shared.lock().unwrap().session.set_title(spans);
        }
        ClientboundGamePacket::SetSubtitleText(p) => {
            let spans = crate::client::chat_text::to_spans(&p.text);
            shared.lock().unwrap().session.set_subtitle(spans);
        }
        ClientboundGamePacket::SetTitlesAnimation(p) => {
            shared.lock().unwrap().session.set_title_times(
                p.fade_in as i32,
                p.stay as i32,
                p.fade_out as i32,
            );
        }
        ClientboundGamePacket::ClearTitles(p) => {
            shared.lock().unwrap().session.clear_titles(p.reset_times);
        }
        ClientboundGamePacket::ShowDialog(p) => {
            let dialog = {
                let world = world.shared.read();
                crate::play::dialog::parse_holder(&p.dialog, &world.registries)
            };
            if let Some(dialog) = dialog {
                shared.lock().unwrap().session.dialog_show = Some(dialog);
            }
        }
        ClientboundGamePacket::ClearDialog(_) => {
            shared.lock().unwrap().session.dialog_clear = true;
        }
        ClientboundGamePacket::ServerLinks(p) => {
            shared.lock().unwrap().session.server_links = crate::client::dialogs::links(&p.links);
        }
        ClientboundGamePacket::UpdateTags(p) => {
            crate::client::dialogs::update_tags(&p.tags);
        }
        ClientboundGamePacket::Waypoint(p) => waypoint(shared, p),
        ClientboundGamePacket::LevelParticles(p) => level_particles(shared, p),
        ClientboundGamePacket::Explode(p) => {
            let mut s = shared.lock().unwrap();
            crate::session::push_particle_emit(
                &mut s.session.particle_emits,
                crate::session::ParticleEmit::Explosion(crate::session::ExplosionEmit {
                    center: [p.center.x, p.center.y, p.center.z],
                    radius: p.radius,
                    block_count: p.block_count,
                    particle: p.explosion_particle.clone(),
                    block_particles: p.block_particles[..p
                        .block_particles
                        .len()
                        .min(crate::session::MAX_EXPLOSION_BLOCK_PARTICLES)]
                        .to_vec(),
                }),
            );
        }
        ClientboundGamePacket::LevelEvent(p) if matches!(p.event_type, 1010 | 1011) => {
            jukebox_event(
                world,
                shared,
                p.event_type,
                [p.pos.x, p.pos.y, p.pos.z],
                p.data,
            );
        }
        #[cfg(feature = "audio")]
        ClientboundGamePacket::DamageEvent(p)
            if p.entity_id.0 == crate::client::tracking::local_entity_id() =>
        {
            local_hurt(world, shared, p.source_type_id);
        }
        #[cfg(feature = "audio")]
        ClientboundGamePacket::EntityEvent(p)
            if p.event_id == 3 && p.entity_id.0 == crate::client::tracking::local_entity_id() =>
        {
            let at = shared.lock().unwrap().session.player_pos;
            crate::play::player_sounds::death(at);
        }
        ClientboundGamePacket::LevelEvent(p) => {
            let mut s = shared.lock().unwrap();
            crate::session::push_particle_emit(
                &mut s.session.particle_emits,
                crate::session::ParticleEmit::Event(crate::session::LevelEventEmit {
                    id: p.event_type,
                    pos: [p.pos.x, p.pos.y, p.pos.z],
                    data: p.data,
                    global: p.global_event,
                }),
            );
        }
        _ => {}
    }
}

#[cfg(feature = "audio")]
fn local_hurt(world: &WorldHolder, shared: &SharedMutex, id: u32) {
    let path = registry_path::<azalea_registry::data::DamageKind>(world, id);
    let at = shared.lock().unwrap().session.player_pos;
    crate::play::player_sounds::hurt(path.as_deref(), at);
}

#[cfg_attr(not(feature = "audio"), allow(unused_variables))]
fn jukebox_event(world: &WorldHolder, shared: &SharedMutex, id: u32, pos: [i32; 3], data: u32) {
    if id == 1011 {
        #[cfg(feature = "audio")]
        crate::audio::jukebox_stop(pos);
        return;
    }
    let path = registry_path::<azalea_registry::data::JukeboxSong>(world, data);
    let Some(song) = path.and_then(|path| crate::util::datapack::entry("jukebox_song", &path))
    else {
        return;
    };
    #[cfg(feature = "audio")]
    if let Some(event) = song
        .get("sound_event")
        .and_then(crate::util::datapack::bare_id)
    {
        crate::audio::jukebox_start(pos, event);
    }
    let description = song
        .get("description")
        .and_then(|d| d.get("translate"))
        .and_then(|key| key.as_str());
    if let Some(key) = description {
        use crate::gui::tooltip::translate;
        let line = translate("record.nowPlaying", &[translate(key, &[])]);
        shared
            .lock()
            .unwrap()
            .session
            .set_now_playing(vec![crate::text::Span::new(line)]);
    }
}

fn level_particles(
    shared: &SharedMutex,
    p: &azalea_protocol::packets::game::c_level_particles::ClientboundLevelParticles,
) {
    let mut s = shared.lock().unwrap();
    crate::session::push_particle_emit(
        &mut s.session.particle_emits,
        crate::session::ParticleEmit::Level(crate::session::LevelParticle {
            particle: p.particle.clone(),
            pos: [p.pos.x, p.pos.y, p.pos.z],
            dist: [p.x_dist, p.y_dist, p.z_dist],
            max_speed: [p.x_max_speed, p.y_max_speed, p.z_max_speed],
            count: p.count,
            randomization: p.randomization_kind,
            override_limiter: p.override_limiter,
            always_show: p.always_show,
        }),
    );
}

pub(crate) fn waypoint_parts(p: &ClientboundWaypoint) -> (WaypointKey, Option<WaypointInfo>) {
    use azalea_protocol::packets::game::c_waypoint::{
        WaypointData, WaypointIdentifier, WaypointOperation,
    };

    let key = match &p.waypoint.identifier {
        WaypointIdentifier::Uuid(u) => WaypointKey::Uuid(u.as_u128()),
        WaypointIdentifier::String(s) => WaypointKey::Name(s.clone()),
    };
    if matches!(p.operation, WaypointOperation::Untrack) {
        return (key, None);
    }
    let pos = match &p.waypoint.data {
        WaypointData::Empty => return (key, None),
        WaypointData::Vec3i(v) => WaypointPos::Block([v.x, v.y, v.z]),
        WaypointData::Chunk { x, z } => WaypointPos::Chunk { x: *x, z: *z },
        WaypointData::Azimuth { angle } => WaypointPos::Azimuth(*angle),
    };
    let info = WaypointInfo {
        id: key.clone(),
        style: p.waypoint.icon.style.path().to_string(),
        foreign_style: p.waypoint.icon.style.namespace() != "minecraft",
        color: p
            .waypoint
            .icon
            .color
            .map(|c| [c.red(), c.green(), c.blue()].map(|v| v as f32 / 255.0)),
        pos,
    };
    (key, Some(info))
}

fn waypoint(shared: &SharedMutex, p: &ClientboundWaypoint) {
    let (key, info) = waypoint_parts(p);
    let mut s = shared.lock().unwrap();
    let Some(info) = info else {
        Arc::make_mut(&mut s.session.waypoints).retain(|w| w.id != key);
        return;
    };
    let waypoints = Arc::make_mut(&mut s.session.waypoints);
    if let Some(existing) = waypoints.iter_mut().find(|w| w.id == key) {
        *existing = info;
    } else {
        waypoints.push(info);
    }
}

fn level_lifecycle(world: &WorldHolder, shared: &SharedMutex, packet: &ClientboundGamePacket) {
    match packet {
        ClientboundGamePacket::ForgetLevelChunk(p) => {
            #[cfg(feature = "render_lod")]
            if crate::client::chunk_cache::is_cached(p.pos.x, p.pos.z) {
                return;
            }
            worldsync::forget_chunk(world, shared, p.pos.x, p.pos.z);
        }
        ClientboundGamePacket::Respawn(p) => {
            #[cfg(feature = "audio")]
            {
                crate::audio::level_respawn(!crate::renderer::dimension::is_current_level(
                    &p.common.dimension,
                ));
                crate::play::player_sounds::reset(false);
            }
            worldsync::set_dimension(world, &p.common);
            worldsync::reset_level(world, shared);
        }
        ClientboundGamePacket::Login(p) => {
            #[cfg(feature = "audio")]
            crate::audio::level_login();
            crate::client::worker::reset_biome_table();
            {
                let level = world.shared.read();
                crate::items::dispatch::refresh_trims(&level.registries);
                crate::items::dispatch::refresh_paintings(&level.registries);
                crate::items::kinetic::refresh_quick_charge(&level.registries);
            }
            #[cfg(feature = "audio")]
            crate::audio::publish_synced(&world.shared.read().registries);
            #[cfg(feature = "seed_cracker")]
            crate::modules::seed_cracker::logged_in();
            crate::modules::basefinder::logged_in();
            #[cfg(feature = "world_download")]
            crate::modules::world_download::logged_in();
            worldsync::set_dimension(world, &p.common);
            worldsync::reset_level(world, shared);
            worldsync::drop_maps(shared);
        }
        ClientboundGamePacket::StartConfiguration(_) => crate::client::worker::reset_biome_table(),
        _ => {}
    }
}

fn hand(
    h: azalea_protocol::packets::game::s_interact::InteractionHand,
) -> crate::session::InteractionHand {
    use azalea_protocol::packets::game::s_interact::InteractionHand as Az;
    match h {
        Az::MainHand => crate::session::InteractionHand::Main,
        Az::OffHand => crate::session::InteractionHand::Off,
    }
}

#[cfg(test)]
mod merchant_price_tests {
    use super::modified_cost_count;

    #[test]
    fn plain_offer_charges_the_base_price() {
        assert_eq!(modified_cost_count(12, 0, 0.05, 0), 12);
    }

    #[test]
    fn demand_adds_a_surcharge() {
        assert_eq!(modified_cost_count(20, 3, 0.05, 0), 23);
        assert_eq!(modified_cost_count(20, -8, 0.05, 0), 20);
    }

    #[test]
    fn special_price_discounts_down_to_one() {
        assert_eq!(modified_cost_count(10, 0, 0.0, -3), 7);
        assert_eq!(modified_cost_count(10, 0, 0.0, -400), 1);
    }

    #[test]
    fn hostile_values_saturate_instead_of_overflowing() {
        assert_eq!(modified_cost_count(i32::MAX, 0, 0.0, 1), i32::MAX);
        assert_eq!(modified_cost_count(i32::MAX, 1, 1.0, i32::MAX), i32::MAX);
        assert_eq!(modified_cost_count(i32::MAX, i32::MAX, 1.0, 0), i32::MAX);
        assert_eq!(modified_cost_count(i32::MIN, 0, 0.0, i32::MIN), 1);
    }

    #[test]
    fn non_finite_multipliers_are_bounded() {
        assert_eq!(modified_cost_count(2, 1, f32::INFINITY, 0), i32::MAX);
        assert_eq!(modified_cost_count(2, 1, f32::NAN, 0), 2);
        assert_eq!(modified_cost_count(2, 1, f32::NEG_INFINITY, 0), 2);
    }
}
