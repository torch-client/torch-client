mod events;

use std::{collections::HashSet, sync::Arc};

use azalea_core::{
    entity_id::MinecraftEntityId,
    game_type::GameMode,
    position::{ChunkPos, Vec3},
};
use azalea_entity::{
    Dead, EntityBundle, EntityDataValue, EntityKindComponent, EntityUuid, LoadedBy, LocalEntity,
    LookDirection, Physics, PlayerAbilities, Position,
    dimensions::RemoteScale,
    effect_events::{AddEffectEvent, RemoveEffectsEvent},
    indexing::{EntityChunkPos, EntityIdIndex, EntityUuidIndex},
    inventory::Inventory,
    metadata::{self, Health, PlayerMetadataBundle, Sprinting, apply_metadata},
};
use azalea_physics::collision::entity_collisions::LastBoundingBox;
use azalea_protocol::packets::{
    ConnectionProtocol,
    game::{
        c_move_entity_pos_rot::{CompactLookDirection, VecDelta},
        *,
    },
};
use azalea_protocol::common::movements::MoveFlags;
use azalea_registry::builtin::EntityKind;
use azalea_world::{PartialWorld, WorldName, Worlds};
use bevy_ecs::prelude::*;
pub use events::*;
use tracing::{debug, error, warn};

use crate::{
    ClientInformation, ClientMovementState,
    block_update::{QueuedBlockChangedAcks, QueuedServerBlockUpdates},
    chunks,
    client_chat::{ChatPacket, ChatReceivedEvent},
    connection::RawConnection,
    cookies::{RequestCookieEvent, StoreCookieEvent},
    disconnect::DisconnectEvent,
    interact::pick::PickBoundingBox,
    inventory::{
        ClientsideCloseContainerEvent, CloseContainerEvent, MenuOpenedEvent,
        SetContainerContentEvent,
    },
    local_player::{Experience, Hunger, PreviousGameMode, TabList, TabListResource, WorldHolder},
    movement::{KnockbackData, KnockbackEvent},
    packet::{
        as_system, declare_packet_handlers,
        relative_updates::{EntityUpdateQuery, RelativeEntityUpdate, should_apply_entity_update},
    },
    player::{GameProfileComponent, PlayerInfo},
    tick_counter::TicksConnected,
};

pub(crate) fn entity_data<'p>(
    ecs: &mut World,
    player: Entity,
    packets: impl IntoIterator<Item = &'p ClientboundSetEntityData>,
) {
    as_system::<(
        Commands,
        Query<(&EntityIdIndex, &WorldHolder)>,
        Query<&EntityKindComponent>,
        EntityUpdateQuery,
        Query<(
            &mut metadata::TransformationInterpolationStartDeltaTicks,
            &mut metadata::TransformationInterpolationDuration,
            &mut metadata::PosRotInterpolationDuration,
            &mut metadata::Translation,
            &mut metadata::Scale,
            &mut metadata::LeftRotation,
            &mut metadata::RightRotation,
        )>,
    )>(
        ecs,
        |(mut commands, query, entity_kind_query, mut entity_update_query, mut transformations)| {
            let (entity_id_index, world_holder) = query.get(player).unwrap();
            let mut partial_world = world_holder.partial.write();

            for p in packets {
                let Some(entity) = entity_id_index.get_by_minecraft_entity(p.id) else {
                    debug!(
                        "Server sent an entity data packet for an entity id ({}) that we don't know about",
                        p.id
                    );
                    continue;
                };

                let Ok(entity_kind) = entity_kind_query.get(entity) else {
                    debug!(
                        "Server sent an entity data packet for an entity id ({}) that we have indexed as {entity} but they don't have EntityKind. Maybe a second local client that just disconnected?",
                        p.id
                    );
                    continue;
                };
                let entity_kind = **entity_kind;

                debug!("Got set entity data packet {p:?} for entity {entity} of kind {entity_kind:?}");

                if !should_apply_entity_update(
                    &mut commands,
                    &mut partial_world,
                    entity,
                    entity_update_query.reborrow(),
                ) {
                    continue;
                }

                let mut transformation = transformations.get_mut(entity).ok();
                let mut items = Vec::new();
                for item in &p.packed_items.0 {
                    if let Some((delta, duration, pos_rot, translation, scale, left, right)) =
                        transformation.as_mut()
                    {
                        match (item.index, &item.value) {
                            (8, EntityDataValue::Int(v)) => delta.0 = *v,
                            (9, EntityDataValue::Int(v)) => duration.0 = *v,
                            (10, EntityDataValue::Int(v)) => pos_rot.0 = *v,
                            (11, EntityDataValue::Vector3(v)) => translation.0 = v.clone(),
                            (12, EntityDataValue::Vector3(v)) => scale.0 = v.clone(),
                            (13, EntityDataValue::Quaternion(v)) => left.0 = v.clone(),
                            (14, EntityDataValue::Quaternion(v)) => right.0 = v.clone(),
                            _ => items.push(item.clone()),
                        }
                    } else {
                        items.push(item.clone());
                    }
                }
                if items.is_empty() {
                    continue;
                }
                if let Err(e) = apply_metadata(&mut commands.entity(entity), entity_kind, items) {
                    warn!("{e}");
                }
            }
        },
    );
}

pub(crate) fn position_syncs<'p>(
    ecs: &mut World,
    player: Entity,
    packets: impl IntoIterator<Item = &'p ClientboundEntityPositionSync>,
) {
    as_system::<(
        Commands,
        Query<(&EntityIdIndex, &WorldHolder)>,
        Query<(
            &mut Physics,
            &mut Position,
            &mut LookDirection,
            Option<&LocalEntity>,
        )>,
        EntityUpdateQuery,
    )>(
        ecs,
        |(mut commands, query, mut entity_query, mut entity_update_query)| {
            let (entity_id_index, world_holder) = query.get(player).unwrap();
            let mut partial_world = world_holder.partial.write();

            for p in packets {
                let Some(entity) = entity_id_index.get_by_minecraft_entity(p.id) else {
                    debug!("Got teleport entity packet for unknown entity id {}", p.id);
                    continue;
                };

                let new_position = p.position.end_position();
                let new_on_ground = p.on_ground;
                let new_look_direction = p.look_direction;

                if !should_apply_entity_update(
                    &mut commands,
                    &mut partial_world,
                    entity,
                    entity_update_query.reborrow(),
                ) {
                    continue;
                }

                let Ok((mut physics, mut position, mut look_direction, local_entity)) =
                    entity_query.get_mut(entity)
                else {
                    continue;
                };

                physics.vec_delta_codec.set_base(new_position);

                let is_client_authoritative = local_entity.is_some();
                if is_client_authoritative {
                    debug!("Ignoring entity position sync packet for local player");
                    continue;
                }

                physics.set_on_ground(new_on_ground);

                if **position != new_position {
                    **position = new_position;
                }

                if *look_direction != new_look_direction {
                    *look_direction = new_look_direction;
                }
            }
        },
    );
}

pub fn process_packet(ecs: &mut World, player: Entity, packet: &ClientboundGamePacket) {
    let mut handler = GamePacketHandler { player, ecs };

    declare_packet_handlers!(
        ClientboundGamePacket,
        packet,
        handler,
        [
            login,
            set_chunk_cache_radius,
            chunk_batch_start,
            chunk_batch_finished,
            custom_payload,
            change_difficulty,
            commands,
            player_abilities,
            set_cursor_item,
            update_tags,
            disconnect,
            update_recipes,
            entity_event,
            player_position,
            player_info_update,
            player_info_remove,
            set_chunk_cache_center,
            chunks_biomes,
            light_update,
            level_chunk_with_light,
            add_entity,
            set_entity_data,
            update_attributes,
            set_entity_motion,
            set_entity_link,
            initialize_border,
            set_time,
            set_default_spawn_position,
            set_health,
            set_experience,
            teleport_entity,
            update_advancements,
            rotate_head,
            move_entity_pos,
            move_entity_pos_rot,
            move_entity_rot,
            keep_alive,
            remove_entities,
            player_chat,
            system_chat,
            disguised_chat,
            sound,
            level_event,
            block_update,
            animate,
            section_blocks_update,
            game_event,
            level_particles,
            server_data,
            set_equipment,
            update_mob_effect,
            award_stats,
            block_changed_ack,
            block_destruction,
            block_entity_data,
            block_event,
            boss_event,
            command_suggestions,
            container_set_content,
            container_set_data,
            container_set_slot,
            container_close,
            cooldown,
            custom_chat_completions,
            delete_chat,
            explode,
            forget_level_chunk,
            mount_screen_open,
            map_item_data,
            merchant_offers,
            move_vehicle,
            open_book,
            open_screen,
            open_sign_editor,
            ping,
            place_ghost_recipe,
            player_combat_end,
            player_combat_enter,
            player_combat_kill,
            player_look_at,
            remove_mob_effect,
            resource_pack_push,
            resource_pack_pop,
            respawn,
            start_configuration,
            entity_position_sync,
            select_advancements_tab,
            set_action_bar_text,
            set_border_center,
            set_border_lerp_size,
            set_border_size,
            set_border_warning_delay,
            set_border_warning_distance,
            set_camera,
            set_display_objective,
            set_objective,
            set_passengers,
            set_player_team,
            set_score,
            set_simulation_distance,
            set_subtitle_text,
            set_title_text,
            set_titles_animation,
            clear_titles,
            sound_entity,
            stop_sound,
            tab_list,
            tag_query,
            take_item_entity,
            bundle_delimiter,
            damage_event,
            hurt_animation,
            ticking_state,
            ticking_step,
            reset_score,
            cookie_request,
            debug_sample,
            pong_response,
            store_cookie,
            transfer,
            move_minecart_along_track,
            set_held_slot,
            set_player_inventory,
            projectile_power,
            custom_report_details,
            server_links,
            player_rotation,
            recipe_book_add,
            recipe_book_remove,
            recipe_book_settings,
            test_instance_block_status,
            waypoint,
            clear_dialog,
            show_dialog,
            debug_block_value,
            debug_chunk_value,
            debug_entity_value,
            debug_event,
            game_test_highlight_pos,
            low_disk_space_warning,
            game_rule_values,
            post_effects,
            swing_animation,
            add_transient_block,
        ]
    );
}

fn clear_queued_block_updates(ecs: &mut World, player: Entity) {
    as_system::<Query<&mut QueuedServerBlockUpdates>>(ecs, |mut query| {
        if let Ok(mut queued) = query.get_mut(player) {
            queued.list.clear();
        }
    });
}

fn remove_from_chunk_index(world: &mut azalea_world::World, entity: Entity, chunk: Option<ChunkPos>) {
    if let Some(chunk) = chunk
        && let Some(entities) = world.entities_by_chunk.get_mut(&chunk)
        && entities.remove(&entity)
    {
        if entities.is_empty() {
            world.entities_by_chunk.remove(&chunk);
        }
        return;
    }
    world.entities_by_chunk.retain(|_, entities| {
        entities.remove(&entity);
        !entities.is_empty()
    });
}

fn level_height(
    common: &azalea_protocol::packets::common::CommonPlayerSpawnInfo,
    registries: &azalea_core::registry_holder::RegistryHolder,
) -> (u32, i32) {
    match common.dimension_type(registries) {
        Some((_, data)) => (data.height, data.min_y),
        None => {
            warn!(
                "the level {} names a dimension type this client cannot resolve; resetting it \
                 at the overworld's 384 blocks from y = -64",
                common.dimension
            );
            (384, -64)
        }
    }
}

pub struct GamePacketHandler<'a> {
    pub ecs: &'a mut World,
    pub player: Entity,
}
impl GamePacketHandler<'_> {
    pub fn login(&mut self, p: &ClientboundLogin) {
        debug!("Got login packet");
        clear_queued_block_updates(self.ecs, self.player);

        as_system::<(
            Commands,
            Query<
                (
                    &GameProfileComponent,
                    &ClientInformation,
                    Option<&mut WorldName>,
                    Option<&mut LoadedBy>,
                    &mut EntityIdIndex,
                    &mut WorldHolder,
                ),
                With<LocalEntity>,
            >,
            MessageWriter<WorldLoadedEvent>,
            ResMut<Worlds>,
            ResMut<EntityUuidIndex>,
            Query<&mut LoadedBy, Without<LocalEntity>>,
        )>(
            self.ecs,
            |(
                mut commands,
                mut query,
                mut world_loaded_events,
                mut worlds,
                mut entity_uuid_index,
                mut loaded_by_query,
            )| {
                let (
                    game_profile,
                    _client_information,
                    world_name,
                    loaded_by,
                    mut entity_id_index,
                    mut world_holder,
                ) = query.get_mut(self.player).unwrap();

                let new_world_name = WorldName(p.common.dimension.clone());

                if let Some(mut world_name) = world_name {
                    *world_name = new_world_name.clone();
                } else {
                    commands.entity(self.player).insert(new_world_name.clone());
                }

                let weak_world;
                {
                    let client_registries = &world_holder.shared.read().registries;

                    let (height, min_y) = level_height(&p.common, client_registries);

                    weak_world = worlds.get_or_insert(
                        new_world_name.clone(),
                        height,
                        min_y,
                        client_registries,
                    );
                    world_loaded_events.write(WorldLoadedEvent {
                        entity: self.player,
                        name: new_world_name.clone(),
                        world: Arc::downgrade(&weak_world),
                    });
                }

                *world_holder.partial.write() = PartialWorld::new(
                    azalea_world::chunk::calculate_chunk_storage_range(
                        azalea_world::retain::note_server_radius(p.chunk_radius),
                    ),
                    Some(self.player),
                );
                {
                    let client_registries = world_holder.shared.read().registries.clone();
                    let shared_registries = &mut weak_world.write().registries;
                    shared_registries.extend(client_registries);
                }
                world_holder.shared = weak_world;

                let entity_bundle = EntityBundle::new(
                    game_profile.uuid,
                    Vec3::ZERO,
                    EntityKind::Player,
                    new_world_name,
                );
                let entity_id = p.player_id;
                commands.entity(self.player).insert((
                    entity_id,
                    p.common.game_type,
                    PreviousGameMode(p.common.previous_game_type.into()),
                    entity_bundle,
                    TicksConnected(0),
                ));
                crate::loading::start_waiting_for_new_level(
                    &mut commands,
                    self.player,
                    crate::loading::LevelLoadingReason::Other,
                );

                azalea_entity::indexing::add_entity_to_indexes(
                    entity_id,
                    self.player,
                    Some(game_profile.uuid),
                    &mut entity_id_index,
                    &mut entity_uuid_index,
                    &mut world_holder.shared.write(),
                );

                for mut loaded_by in &mut loaded_by_query.iter_mut() {
                    loaded_by.remove(&self.player);
                }

                if let Some(mut loaded_by) = loaded_by {
                    loaded_by.insert(self.player);
                } else {
                    commands
                        .entity(self.player)
                        .insert(LoadedBy(HashSet::from_iter(vec![self.player])));
                }
            },
        );
    }

    pub fn set_chunk_cache_radius(&mut self, p: &ClientboundSetChunkCacheRadius) {
        debug!("Got set chunk cache radius packet {p:?}");

        as_system::<Query<&WorldHolder>>(self.ecs, |mut query| {
            let world_holder = query.get_mut(self.player).unwrap();
            world_holder
                .partial
                .write()
                .chunks
                .update_view_radius(azalea_world::chunk::calculate_chunk_storage_range(
                    azalea_world::retain::note_server_radius(p.radius),
                ));
        });
    }

    pub fn chunk_batch_start(&mut self, _p: &ClientboundChunkBatchStart) {
        debug!("Got chunk batch start");

        as_system::<(Query<&mut chunks::ChunkBatchInfo>, MessageWriter<_>)>(
            self.ecs,
            |(mut query, mut events)| {
                if let Ok(mut info) = query.get_mut(self.player) {
                    chunks::start_chunk_batch(&mut info);
                }
                events.write(chunks::ChunkBatchStartEvent {
                    entity: self.player,
                });
            },
        );
    }

    pub fn chunk_batch_finished(&mut self, p: &ClientboundChunkBatchFinished) {
        debug!("Got chunk batch finished {p:?}");

        as_system::<(Commands, Query<&mut chunks::ChunkBatchInfo>, MessageWriter<_>)>(
            self.ecs,
            |(mut commands, mut query, mut events)| {
                if let Ok(mut info) = query.get_mut(self.player) {
                    let desired_chunks_per_tick =
                        chunks::finish_chunk_batch(&mut info, p.batch_size);
                    commands.trigger(SendGamePacketEvent::new(
                        self.player,
                        azalea_protocol::packets::game::s_chunk_batch_received::ServerboundChunkBatchReceived {
                            desired_chunks_per_tick,
                        },
                    ));
                }
                events.write(chunks::ChunkBatchFinishedEvent {
                    entity: self.player,
                    batch_size: p.batch_size,
                });
            },
        );
    }

    pub fn custom_payload(&mut self, p: &ClientboundCustomPayload) {
        debug!("Got custom payload packet {p:?}");
    }

    pub fn change_difficulty(&mut self, p: &ClientboundChangeDifficulty) {
        debug!("Got difficulty packet {p:?}");
    }

    pub fn commands(&mut self, _p: &ClientboundCommands) {
        debug!("Got declare commands packet");
    }

    pub fn player_abilities(&mut self, p: &ClientboundPlayerAbilities) {
        debug!("Got player abilities packet {p:?}");

        as_system::<Query<&mut PlayerAbilities>>(self.ecs, |mut query| {
            let mut player_abilities = query.get_mut(self.player).unwrap();

            *player_abilities = PlayerAbilities::from(p);
        });
    }

    pub fn set_cursor_item(&mut self, p: &ClientboundSetCursorItem) {
        debug!("Got set cursor item packet {p:?}");
        as_system::<Query<&mut Inventory>>(self.ecs, |mut query| {
            if let Ok(mut inventory) = query.get_mut(self.player) {
                inventory.carried = p.contents.clone();
            }
        });
    }

    pub fn update_tags(&mut self, _p: &ClientboundUpdateTags) {
        debug!("Got update tags packet");
    }

    pub fn disconnect(&mut self, p: &ClientboundDisconnect) {
        warn!("Got disconnect packet {p:?}");

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(DisconnectEvent {
                entity: self.player,
                reason: Some(p.reason.clone()),
            });
        });
    }

    pub fn update_recipes(&mut self, _p: &ClientboundUpdateRecipes) {
        debug!("Got update recipes packet");
    }

    pub fn entity_event(&mut self, _p: &ClientboundEntityEvent) {
    }

    pub fn player_position(&mut self, p: &ClientboundPlayerPosition) {
        debug!("Got player position packet {p:?}");

        as_system::<(
            Query<(
                &mut Physics,
                &mut LookDirection,
                &mut Position,
                Option<&crate::movement::ServerSetLook>,
            )>,
            Commands,
        )>(self.ecs, |(mut query, mut commands)| {
            let Ok((mut physics, mut direction, mut position, pending)) =
                query.get_mut(self.player)
            else {
                return;
            };

            p.relative
                .apply(&p.change, &mut position, &mut direction, &mut physics);
            physics.set_old_pos(*position);
            use crate::movement::{LookTurn, ServerSetLook};
            let turn = &p.change.look_direction;
            let look = ServerSetLook {
                yaw: LookTurn::of(p.relative.y_rot, turn.y_rot(), direction.y_rot()),
                pitch: LookTurn::of(p.relative.x_rot, turn.x_rot(), direction.x_rot()),
            };
            commands
                .entity(self.player)
                .insert(pending.map_or(look, |p| p.then(look)));

            commands.trigger(SendGamePacketEvent::new(
                self.player,
                ServerboundAcceptTeleportation {
                    id: p.id,
                    position: **position,
                    direction: *direction,
                },
            ));
            if crate::join::HANDSHAKE_PROTOCOL.load(std::sync::atomic::Ordering::Relaxed) < 777 {
                commands.trigger(SendGamePacketEvent::new(
                    self.player,
                    ServerboundMovePlayerPosRot {
                        pos: **position,
                        look_direction: *direction,
                        flags: MoveFlags::default(),
                    },
                ));
            }

        });
    }

    pub fn player_info_update(&mut self, p: &ClientboundPlayerInfoUpdate) {
        debug!("Got player info packet {p:?}");

        as_system::<(
            Query<&mut TabList>,
            MessageWriter<AddPlayerEvent>,
            MessageWriter<UpdatePlayerEvent>,
            ResMut<TabListResource>,
        )>(
            self.ecs,
            |(
                mut query,
                mut add_player_events,
                mut update_player_events,
                mut tab_list_resource,
            )| {
                let mut tab_list = query.get_mut(self.player).unwrap();

                for updated_info in &p.entries {
                    if p.actions.add_player {
                        let info = PlayerInfo {
                            profile: updated_info.profile.clone(),
                            uuid: updated_info.profile.uuid,
                            gamemode: updated_info.game_mode,
                            latency: updated_info.latency,
                            display_name: updated_info.display_name.clone(),
                        };
                        tab_list.insert(updated_info.profile.uuid, info.clone());
                        add_player_events.write(AddPlayerEvent {
                            entity: self.player,
                            info,
                        });
                    } else if let Some(info) = tab_list.get_mut(&updated_info.profile.uuid) {
                        if p.actions.update_game_mode {
                            info.gamemode = updated_info.game_mode;
                        }
                        if p.actions.update_latency {
                            info.latency = updated_info.latency;
                        }
                        if p.actions.update_display_name {
                            info.display_name.clone_from(&updated_info.display_name);
                        }
                        update_player_events.write(UpdatePlayerEvent {
                            entity: self.player,
                            info: info.clone(),
                        });
                    } else {
                        let uuid = updated_info.profile.uuid;
                        debug!("Ignoring PlayerInfoUpdate for unknown player {uuid}");
                    }
                }

                *tab_list_resource = tab_list.clone().into();
            },
        );
    }

    pub fn player_info_remove(&mut self, p: &ClientboundPlayerInfoRemove) {
        debug!("Got chunk cache center packet {p:?}");

        as_system::<(
            Query<&mut TabList>,
            MessageWriter<RemovePlayerEvent>,
            ResMut<TabListResource>,
        )>(
            self.ecs,
            |(mut query, mut remove_player_events, mut tab_list_resource)| {
                let mut tab_list = query.get_mut(self.player).unwrap();

                for uuid in &p.profile_ids {
                    if let Some(info) = tab_list.remove(uuid) {
                        remove_player_events.write(RemovePlayerEvent {
                            entity: self.player,
                            info,
                        });
                    }
                    tab_list_resource.remove(uuid);
                }
            },
        );
    }

    pub fn set_chunk_cache_center(&mut self, p: &ClientboundSetChunkCacheCenter) {
        debug!("Got chunk cache center packet {p:?}");

        as_system::<Query<&WorldHolder>>(self.ecs, |mut query| {
            let world_holder = query.get_mut(self.player).unwrap();
            let mut partial_world = world_holder.partial.write();

            partial_world
                .chunks
                .update_view_center(ChunkPos::new(p.x, p.z));
        });
    }

    pub fn chunks_biomes(&mut self, p: &ClientboundChunksBiomes) {
        debug!(
            "Got chunks biomes packet for {} columns",
            p.chunk_biome_data.len()
        );

        as_system::<Query<&WorldHolder>>(self.ecs, |query| {
            let Ok(world_holder) = query.get(self.player) else {
                return;
            };
            let biome_registry_len =
                azalea_world::chunk::biome_registry_len(&world_holder.shared.read().registries);
            for data in &p.chunk_biome_data {
                let chunk = world_holder
                    .partial
                    .read()
                    .chunks
                    .limited_get(&data.pos)
                    .cloned();
                let Some(chunk) = chunk else {
                    warn!(
                        "Ignoring biomes for a column that is not present: {}, {}",
                        data.pos.x, data.pos.z
                    );
                    continue;
                };
                let replaced = chunk.write().replace_biomes(&data.buffer, biome_registry_len);
                if let Err(failure) = replaced {
                    azalea_world::chunk::report_decode_failure(data.pos, &failure);
                }
            }
        });
    }

    pub fn light_update(&mut self, _p: &ClientboundLightUpdate) {
    }

    pub fn level_chunk_with_light(&mut self, p: &ClientboundLevelChunkWithLight) {
        debug!("Got chunk with light packet {} {}", p.x, p.z);

        as_system::<(
            Query<(&WorldHolder, Option<&mut QueuedServerBlockUpdates>)>,
            MessageWriter<_>,
        )>(self.ecs, |(mut query, mut events)| {
            if let Ok((world_holder, queued)) = query.get_mut(self.player) {
                chunks::store_chunk(world_holder, p);
                if let Some(mut queued) = queued {
                    let pos = ChunkPos::new(p.x, p.z);
                    queued.list.retain(|(block, _)| ChunkPos::from(block) != pos);
                }
            }
            events.write(chunks::ReceiveChunkEvent {
                entity: self.player,
                pos: ChunkPos::new(p.x, p.z),
            });
        });
    }

    pub fn add_entity(&mut self, p: &ClientboundAddEntity) {
        debug!("Got add entity packet {p:?}");

        as_system::<(
            Commands,
            Query<(&mut EntityIdIndex, Option<&WorldName>, Option<&TabList>)>,
            Query<(
                &mut LoadedBy,
                Has<LocalEntity>,
                Option<&EntityKindComponent>,
                Option<&EntityUuid>,
                Option<&EntityChunkPos>,
            )>,
            Query<Entity>,
            Res<Worlds>,
            ResMut<EntityUuidIndex>,
        )>(
            self.ecs,
            |(
                mut commands,
                mut query,
                mut loaded_by_query,
                entity_query,
                worlds,
                mut entity_uuid_index,
            )| {
                let (mut entity_id_index, world_name, tab_list) =
                    query.get_mut(self.player).unwrap();

                let entity_id = p.id;

                let Some(world_name) = world_name else {
                    warn!("got add player packet but we haven't gotten a login packet yet");
                    return;
                };

                let world = worlds.get(world_name).unwrap();
                let existing = world.read().entity_by_id.get(&entity_id).copied();
                if let Some(ecs_entity) = existing {
                    let Ok((mut loaded_by, is_local, old_kind, old_uuid, old_chunk)) =
                        loaded_by_query.get_mut(ecs_entity)
                    else {

                        let entity_in_ecs = entity_query.get(ecs_entity).is_ok();

                        if entity_in_ecs {
                            error!(
                                "LoadedBy for entity {entity_id:?} ({ecs_entity:?}) isn't in the ecs, but the entity is in entity_by_id"
                            );
                        } else {
                            error!(
                                "Entity {entity_id:?} ({ecs_entity:?}) isn't in the ecs, but the entity is in entity_by_id"
                            );
                        }
                        return;
                    };

                    let replaced = loaded_by.is_empty() && !is_local;
                    loaded_by.insert(self.player);

                    if !replaced {
                        entity_id_index.insert(entity_id, ecs_entity);

                        debug!("added to LoadedBy of entity {ecs_entity:?} with id {entity_id:?}");
                        return;
                    }

                    let old_kind = old_kind.map(|kind| **kind);
                    let old_uuid = old_uuid.map(|uuid| **uuid);
                    let old_chunk = old_chunk.map(|chunk| **chunk);
                    if let Some(old_uuid) = old_uuid
                        .filter(|uuid| *uuid != p.uuid && entity_uuid_index.get(uuid) == Some(ecs_entity))
                    {
                        entity_uuid_index.remove(&old_uuid);
                    }

                    if old_kind == Some(p.entity_type) {
                        {
                            let mut world_mut = world.write();
                            remove_from_chunk_index(&mut world_mut, ecs_entity, old_chunk);
                            world_mut
                                .entities_by_chunk
                                .entry(ChunkPos::from(&p.position))
                                .or_default()
                                .insert(ecs_entity);
                            azalea_entity::indexing::add_entity_to_indexes(
                                entity_id,
                                ecs_entity,
                                Some(p.uuid),
                                &mut entity_id_index,
                                &mut entity_uuid_index,
                                &mut world_mut,
                            );
                        }

                        let mut entity_commands = commands.entity(ecs_entity);
                        entity_commands
                            .insert(p.as_entity_bundle(world_name.to_owned()))
                            .remove::<(Dead, RemoteScale)>();
                        match tab_list.and_then(|tab_list| tab_list.get(&p.uuid)) {
                            Some(player_info) => {
                                entity_commands
                                    .insert(GameProfileComponent(player_info.profile.clone()));
                            }
                            None => {
                                entity_commands.remove::<GameProfileComponent>();
                            }
                        }
                        p.apply_metadata(&mut entity_commands);

                        debug!(
                            "re-created entity {ecs_entity:?} with id {entity_id:?} at {pos:?}",
                            pos = p.position
                        );
                        return;
                    }

                    remove_from_chunk_index(&mut world.write(), ecs_entity, old_chunk);
                    entity_id_index.remove_by_ecs_entity(ecs_entity);
                    commands.queue(move |ecs: &mut World| {
                        let mut indexes = ecs.query::<&mut EntityIdIndex>();
                        for mut index in indexes.iter_mut(ecs) {
                            index.remove_by_ecs_entity(ecs_entity);
                        }
                    });
                    commands.entity(ecs_entity).despawn();
                    debug!(
                        "despawned entity {ecs_entity:?} with id {entity_id:?}, re-added as {kind:?}",
                        kind = p.entity_type
                    );
                };

                let bundle = p.as_entity_bundle(world_name.to_owned());
                let loaded_by = LoadedBy(HashSet::from([self.player]));
                let bounds = bundle.physics.bounding_box;
                let boxes = (LastBoundingBox(bounds), PickBoundingBox(bounds));
                let is_display = matches!(
                    p.entity_type,
                    EntityKind::BlockDisplay | EntityKind::ItemDisplay | EntityKind::TextDisplay
                );
                let mut spawned = match p.entity_type {
                    EntityKind::BlockDisplay => commands.spawn((
                        entity_id,
                        loaded_by,
                        bundle,
                        metadata::BlockDisplayMetadataBundle::default(),
                        boxes,
                    )),
                    EntityKind::ItemDisplay => commands.spawn((
                        entity_id,
                        loaded_by,
                        bundle,
                        metadata::ItemDisplayMetadataBundle::default(),
                        boxes,
                    )),
                    EntityKind::TextDisplay => commands.spawn((
                        entity_id,
                        loaded_by,
                        bundle,
                        metadata::TextDisplayMetadataBundle::default(),
                        boxes,
                    )),
                    _ => commands.spawn((entity_id, loaded_by, bundle)),
                };
                let ecs_entity: Entity = spawned.id();
                debug!(
                    "spawned entity {ecs_entity:?} with id {entity_id:?} at {pos:?}",
                    pos = p.position
                );

                azalea_entity::indexing::add_entity_to_indexes(
                    entity_id,
                    ecs_entity,
                    Some(p.uuid),
                    &mut entity_id_index,
                    &mut entity_uuid_index,
                    &mut world.write(),
                );

                if let Some(tab_list) = tab_list {
                    if let Some(player_info) = tab_list.get(&p.uuid) {
                        spawned.insert(GameProfileComponent(player_info.profile.clone()));
                    }
                }

                if !is_display {
                    p.apply_metadata(&mut spawned);
                }
            },
        );
    }

    pub fn set_entity_data(&mut self, p: &ClientboundSetEntityData) {
        entity_data(self.ecs, self.player, [p]);
    }

    pub fn update_attributes(&mut self, p: &ClientboundUpdateAttributes) {
        as_system::<(
            Commands,
            Query<(&MinecraftEntityId, &mut azalea_entity::Attributes, &EntityIdIndex)>,
        )>(self.ecs, |(mut commands, mut query)| {
            let Ok((id, mut attributes, index)) = query.get_mut(self.player) else {
                return;
            };
            if *id != p.entity_id {
                let Some(entity) = index.get_by_minecraft_entity(p.entity_id) else {
                    return;
                };
                for value in &p.values {
                    if value.attribute == azalea_registry::builtin::Attribute::Scale {
                        let mut instance = azalea_entity::attributes::AttributeInstance::new(value.base);
                        instance.apply_snapshot(value.base, &value.modifiers);
                        let scale = instance.calculate();
                        let scale = if scale.is_nan() { 0.0625 } else { scale.clamp(0.0625, 16.0) };
                        commands.entity(entity).insert(azalea_entity::dimensions::RemoteScale(scale as f32));
                    }
                }
                return;
            }
            for value in &p.values {
                if let Some(instance) = attributes.get_mut(value.attribute) {
                    instance.apply_snapshot(value.base, &value.modifiers);
                }
            }
        });
    }

    pub fn set_entity_motion(&mut self, p: &ClientboundSetEntityMotion) {

        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            EntityUpdateQuery,
        )>(self.ecs, |(mut commands, query, entity_update_query)| {
            let (entity_id_index, world_holder) = query.get(self.player).unwrap();

            let Some(entity) = entity_id_index.get_by_minecraft_entity(p.id) else {
                debug!(
                    "Got set entity motion packet for unknown entity id {}",
                    p.id
                );
                return;
            };

            let data = KnockbackData::Set(p.delta.to_vec3());

            if should_apply_entity_update(
                &mut commands,
                &mut world_holder.partial.write(),
                entity,
                entity_update_query,
            ) {
                commands.trigger(KnockbackEvent { entity, data });
            }
        });
    }

    pub fn set_entity_link(&mut self, p: &ClientboundSetEntityLink) {
        debug!("Got set entity link packet {p:?}");
    }

    pub fn initialize_border(&mut self, p: &ClientboundInitializeBorder) {
        debug!("Got initialize border packet {p:?}");
        self.with_border(|border| {
            border.set_center(p.new_center_x, p.new_center_z);
            let lerp_time = p.lerp_time as i64;
            if lerp_time > 0 {
                border.lerp_size_between(p.old_size, p.new_size, lerp_time);
            } else {
                border.set_size(p.new_size);
            }
            border.absolute_max_size = p.new_absolute_max_size as i32;
            border.warning_blocks = p.warning_blocks as i32;
            border.warning_time = p.warning_time as i32;
        });
    }

    fn with_border(&mut self, f: impl FnOnce(&mut azalea_world::WorldBorder)) {
        as_system::<Query<&mut azalea_world::WorldBorder>>(self.ecs, |mut query| {
            if let Ok(mut border) = query.get_mut(self.player) {
                f(&mut border);
            }
        });
    }

    pub fn set_time(&mut self, _p: &ClientboundSetTime) {
    }

    pub fn set_default_spawn_position(&mut self, p: &ClientboundSetDefaultSpawnPosition) {
        debug!("Got set default spawn position packet {p:?}");
    }

    pub fn set_health(&mut self, p: &ClientboundSetHealth) {
        debug!("Got set health packet {p:?}");

        as_system::<Query<(&mut Health, &mut Hunger)>>(self.ecs, |mut query| {
            let (mut health, mut hunger) = query.get_mut(self.player).unwrap();

            **health = p.health;
            (hunger.food, hunger.saturation) = (p.food, p.saturation);

        });
    }

    pub fn set_experience(&mut self, p: &ClientboundSetExperience) {
        debug!("Got set experience packet {p:?}");

        as_system::<Query<&mut Experience>>(self.ecs, |mut query| {
            let mut experience = query.get_mut(self.player).unwrap();
            experience.progress = p.experience_progress;
            experience.level = p.experience_level;
            experience.total = p.total_experience;
        });
    }

    pub fn teleport_entity(&mut self, p: &ClientboundTeleportEntity) {
        debug!("Got teleport entity packet {p:?}");

        as_system::<(Commands, Query<(&EntityIdIndex, &WorldHolder)>)>(
            self.ecs,
            |(mut commands, query)| {
                let (entity_id_index, world_holder) = query.get(self.player).unwrap();

                let Some(entity) = entity_id_index.get_by_minecraft_entity(p.id) else {
                    warn!("Got teleport entity packet for unknown entity id {}", p.id);
                    return;
                };
                if entity == self.player {
                    debug!("Ignoring teleport entity packet for the local player");
                    return;
                }

                let relative = p.relative.clone();
                let change = p.change.clone();

                commands.entity(entity).queue(RelativeEntityUpdate::new(
                    world_holder.partial.clone(),
                    move |entity| {
                        let entity_id = entity.id();
                        entity.world_scope(move |world| {
                            let mut query =
                                world.query::<(&mut Physics, &mut LookDirection, &mut Position)>();
                            let (mut physics, mut look_direction, mut position) =
                                query.get_mut(world, entity_id).unwrap();
                            let old_position = *position;
                            relative.apply(
                                &change,
                                &mut position,
                                &mut look_direction,
                                &mut physics,
                            );
                            physics.set_old_pos(old_position);
                        });
                    },
                ));
            },
        );
    }

    pub fn update_advancements(&mut self, p: &ClientboundUpdateAdvancements) {
        debug!("Got update advancements packet {p:?}");
    }

    pub fn rotate_head(&mut self, _p: &ClientboundRotateHead) {}

    pub fn move_entity_pos(&mut self, p: &ClientboundMoveEntityPos) {
        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            MoveEntityQuery,
            EntityUpdateQuery,
        )>(
            self.ecs,
            |(commands, player_query, entity_query, entity_update_query)| {
                move_entity(
                    self.player,
                    commands,
                    MoveEntity {
                        entity_id: p.entity_id,
                        delta: Some(p.delta.clone()),
                        look_direction: None,
                        on_ground: p.properties.on_ground(),
                    },
                    player_query,
                    entity_query,
                    entity_update_query,
                );
            },
        );
    }
    pub fn move_entity_pos_rot(&mut self, p: &ClientboundMoveEntityPosRot) {
        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            MoveEntityQuery,
            EntityUpdateQuery,
        )>(
            self.ecs,
            |(commands, player_query, entity_query, entity_update_query)| {
                move_entity(
                    self.player,
                    commands,
                    MoveEntity {
                        entity_id: p.entity_id,
                        delta: Some(p.delta.clone()),
                        look_direction: Some(p.look_direction),
                        on_ground: p.properties.on_ground(),
                    },
                    player_query,
                    entity_query,
                    entity_update_query,
                );
            },
        );
    }
    pub fn move_entity_rot(&mut self, p: &ClientboundMoveEntityRot) {
        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            MoveEntityQuery,
            EntityUpdateQuery,
        )>(
            self.ecs,
            |(commands, player_query, entity_query, entity_update_query)| {
                move_entity(
                    self.player,
                    commands,
                    MoveEntity {
                        entity_id: p.entity_id,
                        delta: None,
                        look_direction: Some(p.look_direction),
                        on_ground: p.on_ground,
                    },
                    player_query,
                    entity_query,
                    entity_update_query,
                );
            },
        );
    }

    pub fn keep_alive(&mut self, p: &ClientboundKeepAlive) {
        debug!("Got keep alive packet {p:?} for {:?}", self.player);

        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(KeepAliveEvent {
                entity: self.player,
                id: p.id,
            });
            commands.trigger(SendGamePacketEvent::new(
                self.player,
                ServerboundKeepAlive { id: p.id },
            ));
        });
    }

    pub fn remove_entities(&mut self, p: &ClientboundRemoveEntities) {
        debug!("Got remove entities packet {p:?}");

        as_system::<(Query<&mut EntityIdIndex>, Query<&mut LoadedBy>)>(
            self.ecs,
            |(mut query, mut entity_query)| {
                let Ok(mut entity_id_index) = query.get_mut(self.player) else {
                    warn!("our local player doesn't have EntityIdIndex");
                    return;
                };

                for &id in &p.entity_ids {
                    let Some(entity) = entity_id_index.remove_by_minecraft_entity(id) else {
                        debug!(
                            "Tried to remove entity with id {id} but it wasn't in the EntityIdIndex. This may be expected on certain server setups (like if they're using VeryManyPlayers)."
                        );
                        continue;
                    };
                    let Ok(mut loaded_by) = entity_query.get_mut(entity) else {
                        warn!(
                            "tried to despawn entity {id} but it doesn't have a LoadedBy component",
                        );
                        continue;
                    };

                    loaded_by.remove(&self.player);
                }
            },
        );
    }
    pub fn player_chat(&mut self, p: &ClientboundPlayerChat) {
        debug!("Got player chat packet {p:?}");

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(ChatReceivedEvent {
                entity: self.player,
                packet: ChatPacket::Player(Arc::new(p.clone())),
            });
        });
    }

    pub fn system_chat(&mut self, p: &ClientboundSystemChat) {
        debug!("Got system chat packet {p:?}");

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(ChatReceivedEvent {
                entity: self.player,
                packet: ChatPacket::System(Arc::new(p.clone())),
            });
        });
    }

    pub fn disguised_chat(&mut self, p: &ClientboundDisguisedChat) {
        debug!("Got disguised chat packet {p:?}");

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(ChatReceivedEvent {
                entity: self.player,
                packet: ChatPacket::Disguised(Arc::new(p.clone())),
            });
        });
    }

    pub fn sound(&mut self, _p: &ClientboundSound) {}

    pub fn level_event(&mut self, p: &ClientboundLevelEvent) {
        debug!("Got level event packet {p:?}");
    }

    pub fn block_update(&mut self, p: &ClientboundBlockUpdate) {
        debug!("Got block update packet {p:?}");

        as_system::<Query<&mut QueuedServerBlockUpdates>>(self.ecs, |mut query| {
            let mut queued = query.get_mut(self.player).unwrap();
            queued.list.push((p.pos, p.block_state));
        });
    }

    pub fn animate(&mut self, p: &ClientboundAnimate) {
        debug!("Got animate packet {p:?}");
    }

    pub fn section_blocks_update(&mut self, p: &ClientboundSectionBlocksUpdate) {
        debug!("Got section blocks update packet {p:?}");

        as_system::<Query<&mut QueuedServerBlockUpdates>>(self.ecs, |mut query| {
            let mut queued = query.get_mut(self.player).unwrap();
            for new_state in &p.states {
                let pos = p.section_pos + new_state.pos;
                queued.list.push((pos, new_state.state));
            }
        });
    }

    pub fn game_event(&mut self, p: &ClientboundGameEvent) {
        use azalea_protocol::packets::game::c_game_event::EventType;

        debug!("Got game event packet {p:?}");

        #[allow(clippy::single_match)]
        match p.event {
            EventType::ChangeGameMode => {
                as_system::<Query<(&mut GameMode, &mut PreviousGameMode)>>(
                    self.ecs,
                    |mut query| {
                        let (mut game_mode, mut previous) = query.get_mut(self.player).unwrap();
                        if let Some(new_game_mode) = GameMode::from_id(p.param as u8) {
                            if new_game_mode != *game_mode {
                                previous.0 = Some(*game_mode);
                            }
                            *game_mode = new_game_mode;
                        }
                    },
                );
            }
            EventType::WaitForLevelChunks => {
                if let Some(mut tracker) = self
                    .ecs
                    .get_mut::<crate::loading::LevelLoadTracker>(self.player)
                {
                    tracker.loading_packets_received();
                }
            }
            _ => {}
        }
    }

    pub fn level_particles(&mut self, p: &ClientboundLevelParticles) {
        debug!("Got level particles packet {p:?}");
    }

    pub fn server_data(&mut self, p: &ClientboundServerData) {
        debug!("Got server data packet {p:?}");
    }

    pub fn set_equipment(&mut self, p: &ClientboundSetEquipment) {
        debug!("Got set equipment packet {p:?}");
    }

    pub fn update_mob_effect(&mut self, p: &ClientboundUpdateMobEffect) {
        debug!("Got update mob effect packet {p:?}");

        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            EntityUpdateQuery,
        )>(self.ecs, |(mut commands, query, entity_update_query)| {
            let (entity_id_index, world_holder) = query.get(self.player).unwrap();

            let Some(entity) = entity_id_index.get_by_minecraft_entity(p.entity_id) else {
                debug!(
                    "Got update mob effect packet for unknown entity id {}",
                    p.entity_id
                );
                return;
            };

            if !should_apply_entity_update(
                &mut commands,
                &mut world_holder.partial.write(),
                entity,
                entity_update_query,
            ) {
                return;
            }

            commands.trigger(AddEffectEvent {
                entity,
                id: p.mob_effect,
                data: p.data.clone(),
            });
        });
    }

    pub fn award_stats(&mut self, _p: &ClientboundAwardStats) {}

    pub fn block_changed_ack(&mut self, p: &ClientboundBlockChangedAck) {
        as_system::<Query<&mut QueuedBlockChangedAcks>>(self.ecs, |mut query| {
            let mut queued = query.get_mut(self.player).unwrap();
            queued.latest_seq = Some(p.seq);
        });
    }

    pub fn block_destruction(&mut self, _p: &ClientboundBlockDestruction) {}

    pub fn block_entity_data(&mut self, _p: &ClientboundBlockEntityData) {}

    pub fn block_event(&mut self, p: &ClientboundBlockEvent) {
        debug!("Got block event packet {p:?}");
    }

    pub fn boss_event(&mut self, _p: &ClientboundBossEvent) {}

    pub fn command_suggestions(&mut self, _p: &ClientboundCommandSuggestions) {}

    pub fn container_set_content(&mut self, p: &ClientboundContainerSetContent) {
        debug!("Got container set content packet {p:?}");
        crate::inventory::trace(format_args!(
            "SetContent id={} state={} slots={}",
            p.container_id,
            p.state_id,
            p.items.len()
        ));

        as_system::<(Commands, Query<&mut Inventory>)>(self.ecs, |(mut commands, mut query)| {
            let mut inventory = query.get_mut(self.player).unwrap();

            if p.container_id == 0 {
                for (i, slot) in p.items.iter().enumerate() {
                    if let Some(slot_mut) = inventory.inventory_menu.slot_mut(i) {
                        *slot_mut = slot.clone();
                    }
                }
                inventory.state_id = p.state_id;
                inventory.carried = p.carried_item.clone();
                inventory.sync_player_slots(false);
            } else {
                commands.trigger(SetContainerContentEvent {
                    entity: self.player,
                    slots: p.items.clone(),
                    container_id: p.container_id,
                    state_id: p.state_id,
                    carried_item: p.carried_item.clone(),
                });
            }
        });
    }

    pub fn container_set_data(&mut self, p: &ClientboundContainerSetData) {
        debug!("Got container set data packet {p:?}");

        as_system::<Query<&mut Inventory>>(self.ecs, |mut query| {
            let mut inventory = query.get_mut(self.player).unwrap();
            if p.container_id == inventory.id {
                inventory.set_crafter_slot_disabled(p.id as usize, p.value == 1);
            }
        });
    }

    pub fn container_set_slot(&mut self, p: &ClientboundContainerSetSlot) {
        debug!("Got container set slot packet {p:?}");
        crate::inventory::trace(format_args!(
            "SetSlot id={} state={} slot={} item={:?}",
            p.container_id, p.state_id, p.slot, p.item_stack
        ));

        as_system::<Query<&mut Inventory>>(self.ecs, |mut query| {
            let mut inventory = query.get_mut(self.player).unwrap();

            if p.container_id == -1 {
                inventory.carried = p.item_stack.clone();
            } else if p.container_id == -2 {
                if let Some(slot) = inventory.inventory_menu.slot_mut(p.slot.into()) {
                    *slot = p.item_stack.clone();
                }
                inventory.sync_player_slots(false);
            } else if p.container_id == 0 {
                if let Some(slot) = inventory.inventory_menu.slot_mut(p.slot.into()) {
                    *slot = p.item_stack.clone();
                }
                inventory.state_id = p.state_id;
                inventory.sync_player_slots(false);
            } else if p.container_id == inventory.id {
                if let Some(slot) = inventory.menu_mut().slot_mut(p.slot.into()) {
                    *slot = p.item_stack.clone();
                }
                inventory.container_state_id = p.state_id;
                inventory.sync_player_slots(true);
            }
        });
    }

    pub fn container_close(&mut self, p: &ClientboundContainerClose) {

        debug!("Got container close packet {p:?}");

        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(ClientsideCloseContainerEvent {
                entity: self.player,
            });
        });
    }

    pub fn cooldown(&mut self, _p: &ClientboundCooldown) {}

    pub fn custom_chat_completions(&mut self, _p: &ClientboundCustomChatCompletions) {}

    pub fn delete_chat(&mut self, _p: &ClientboundDeleteChat) {}

    pub fn explode(&mut self, p: &ClientboundExplode) {
        debug!("Got explode packet {p:?}");

        as_system::<Commands>(self.ecs, |mut knockback_events| {
            if let Some(knockback) = p.player_knockback {
                knockback_events.trigger(KnockbackEvent {
                    entity: self.player,
                    data: KnockbackData::Add(knockback),
                });
            }
        });
    }

    pub fn forget_level_chunk(&mut self, p: &ClientboundForgetLevelChunk) {
        debug!("Got forget level chunk packet {p:?}");

        if azalea_world::retain::keeps_forgotten(p.pos) {
            return;
        }

        as_system::<Query<&WorldHolder>>(self.ecs, |mut query| {
            let local_player = query.get_mut(self.player).unwrap();

            let mut partial_world = local_player.partial.write();

            partial_world.chunks.limited_set(&p.pos, None);
        });
    }

    pub fn mount_screen_open(&mut self, _p: &ClientboundMountScreenOpen) {}

    pub fn map_item_data(&mut self, _p: &ClientboundMapItemData) {}

    pub fn merchant_offers(&mut self, _p: &ClientboundMerchantOffers) {}

    pub fn move_vehicle(&mut self, _p: &ClientboundMoveVehicle) {}

    pub fn open_book(&mut self, _p: &ClientboundOpenBook) {}

    pub fn open_screen(&mut self, p: &ClientboundOpenScreen) {
        debug!("Got open screen packet {p:?}");

        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(MenuOpenedEvent {
                entity: self.player,
                window_id: p.container_id,
                menu_type: p.menu_type,
                title: p.title.to_owned(),
            });
        });
    }

    pub fn open_sign_editor(&mut self, _p: &ClientboundOpenSignEditor) {}

    pub fn ping(&mut self, p: &ClientboundPing) {
        debug!("Got ping packet {p:?}");

        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(GamePingEvent {
                entity: self.player,
                packet: p.clone(),
            });
        });
    }

    pub fn place_ghost_recipe(&mut self, _p: &ClientboundPlaceGhostRecipe) {}

    pub fn player_combat_end(&mut self, _p: &ClientboundPlayerCombatEnd) {}

    pub fn player_combat_enter(&mut self, _p: &ClientboundPlayerCombatEnter) {}

    pub fn player_combat_kill(&mut self, p: &ClientboundPlayerCombatKill) {
        debug!("Got player kill packet {p:?}");

        as_system::<(
            Commands,
            Query<(&MinecraftEntityId, Option<&Dead>)>,
            MessageWriter<_>,
        )>(self.ecs, |(mut commands, mut query, mut events)| {
            let (entity_id, dead) = query.get_mut(self.player).unwrap();

            if *entity_id == p.player_id && dead.is_none() {
                commands.entity(self.player).insert(Dead);
                events.write(DeathEvent {
                    entity: self.player,
                    packet: Some(p.clone()),
                });
            }
        });
    }

    pub fn player_look_at(&mut self, p: &ClientboundPlayerLookAt) {
        use azalea_entity::dimensions::EntityDimensions;
        use azalea_protocol::packets::game::c_player_look_at::Anchor;

        debug!("Got player look at packet {p:?}");

        as_system::<(
            Query<(&EntityIdIndex, &Position, &EntityDimensions, &mut LookDirection)>,
            Query<(&Position, &EntityDimensions), Without<LocalEntity>>,
            Commands,
        )>(self.ecs, |(mut query, targets, mut commands)| {
            let Ok((index, position, dimensions, mut direction)) = query.get_mut(self.player)
            else {
                return;
            };
            let anchored = |at: &Position, size: &EntityDimensions, anchor: Anchor| {
                let lift = match anchor {
                    Anchor::Feet => 0.0,
                    Anchor::Eyes => f64::from(size.eye_height),
                };
                Vec3::new(at.x, at.y + lift, at.z)
            };
            let to = p
                .entity
                .as_ref()
                .and_then(|at| {
                    let entity =
                        index.get_by_minecraft_entity(MinecraftEntityId(at.entity as i32))?;
                    let (position, dimensions) = targets.get(entity).ok()?;
                    Some(anchored(position, dimensions, at.to_anchor))
                })
                .unwrap_or(p.pos);
            let from = anchored(position, dimensions, p.from_anchor);

            let (xd, yd, zd) = (to.x - from.x, to.y - from.y, to.z - from.z);
            let sd = (xd * xd + zd * zd).sqrt();
            let wrap = |degrees: f32| (degrees + 180.0).rem_euclid(360.0) - 180.0;
            let x_rot = wrap((-(yd.atan2(sd) * 57.295_776_367_187_5)) as f32);
            let y_rot = wrap((zd.atan2(xd) * 57.295_776_367_187_5) as f32 - 90.0);
            *direction = LookDirection::new(y_rot, x_rot);
            commands
                .entity(self.player)
                .insert(crate::movement::ServerSetLook {
                    yaw: crate::movement::LookTurn::To(direction.y_rot()),
                    pitch: crate::movement::LookTurn::To(direction.x_rot()),
                });
        });
    }

    pub fn remove_mob_effect(&mut self, p: &ClientboundRemoveMobEffect) {
        debug!("Got remove mob effect packet {p:?}");

        as_system::<(
            Commands,
            Query<(&EntityIdIndex, &WorldHolder)>,
            EntityUpdateQuery,
        )>(self.ecs, |(mut commands, query, entity_update_query)| {
            let (entity_id_index, world_holder) = query.get(self.player).unwrap();

            let Some(entity) = entity_id_index.get_by_minecraft_entity(p.entity_id) else {
                debug!(
                    "Got remove mob effect packet for unknown entity id {}",
                    p.entity_id
                );
                return;
            };

            if !should_apply_entity_update(
                &mut commands,
                &mut world_holder.partial.write(),
                entity,
                entity_update_query,
            ) {
                return;
            }

            commands.trigger(RemoveEffectsEvent {
                entity,
                effects: vec![p.effect],
            });
        });
    }

    pub fn resource_pack_push(&mut self, p: &ClientboundResourcePackPush) {
        debug!("Got resource pack packet {p:?}");

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(ResourcePackEvent {
                entity: self.player,
                id: p.id,
                url: p.url.to_owned(),
                hash: p.hash.to_owned(),
                required: p.required,
                prompt: p.prompt.to_owned(),
            });
        });
    }

    pub fn resource_pack_pop(&mut self, _p: &ClientboundResourcePackPop) {}

    pub fn respawn(&mut self, p: &ClientboundRespawn) {
        debug!("Got respawn packet {p:?}");
        clear_queued_block_updates(self.ecs, self.player);

        as_system::<(Commands, Query<&Inventory>)>(self.ecs, |(mut commands, query)| {
            if let Ok(inventory) = query.get(self.player)
                && inventory.container_menu.is_some()
            {
                commands.trigger(CloseContainerEvent {
                    entity: self.player,
                    id: inventory.id,
                });
            }
        });

        as_system::<(
            Commands,
            Query<
                (
                    &mut WorldHolder,
                    &GameProfileComponent,
                    &ClientInformation,
                    Option<&mut WorldName>,
                    Has<Dead>,
                    Option<&Sprinting>,
                    Option<&mut ClientMovementState>,
                    Option<&azalea_entity::Attributes>,
                ),
                With<LocalEntity>,
            >,
            MessageWriter<_>,
            ResMut<Worlds>,
            Query<&mut LoadedBy, Without<LocalEntity>>,
        )>(
            self.ecs,
            |(mut commands, mut query, mut events, mut worlds, mut loaded_by_query)| {
                let Ok((
                    mut world_holder,
                    game_profile,
                    _client_information,
                    world_name,
                    player_dead,
                    sprinting,
                    movement_state,
                    old_attributes,
                )) = query.get_mut(self.player)
                else {
                    warn!("Got respawn packet but player doesn't have the required components");
                    return;
                };

                let new_world_name = WorldName(p.common.dimension.clone());

                if world_name.as_deref() != Some(&new_world_name) {
                    commands
                        .entity(self.player)
                        .insert(azalea_world::WorldBorder::default());
                }

                let loading_reason = crate::loading::determine_level_loading_reason(
                    player_dead,
                    &new_world_name.0,
                    world_name.as_deref().map_or(&new_world_name.0, |old| &old.0),
                );

                if let Some(mut world_name) = world_name {
                    *world_name = new_world_name.clone();
                } else {
                    commands.entity(self.player).insert(new_world_name.clone());
                }

                let weak_world;
                {
                    let client_registries = &world_holder.shared.read().registries;
                    let (height, min_y) = level_height(&p.common, client_registries);

                    weak_world = worlds.get_or_insert(
                        new_world_name.clone(),
                        height,
                        min_y,
                        client_registries,
                    );
                    events.write(WorldLoadedEvent {
                        entity: self.player,
                        name: new_world_name.clone(),
                        world: Arc::downgrade(&weak_world),
                    });
                }

                let kept_radius = world_holder.partial.read().chunks.chunk_radius();
                *world_holder.partial.write() = PartialWorld::new(kept_radius, Some(self.player));
                world_holder.shared = weak_world;

                for mut loaded_by in &mut loaded_by_query.iter_mut() {
                    loaded_by.remove(&self.player);
                }

                let mut entity_bundle = EntityBundle::new(
                    game_profile.uuid,
                    Vec3::ZERO,
                    EntityKind::Player,
                    new_world_name,
                );
                const KEEP_ATTRIBUTE_MODIFIERS: u8 = 1;
                if let Some(old) = old_attributes {
                    if (p.data_to_keep & KEEP_ATTRIBUTE_MODIFIERS) != 0 {
                        entity_bundle.attributes = old.clone();
                    } else {
                        entity_bundle.attributes.assign_base_values(old);
                    }
                }
                commands.entity(self.player).insert((
                    p.common.game_type,
                    PreviousGameMode(p.common.previous_game_type.into()),
                    entity_bundle,
                ));

                const KEEP_ENTITY_DATA: u8 = 2;
                let keep_entity_data = (p.data_to_keep & KEEP_ENTITY_DATA) != 0;
                let was_sprinting = sprinting.is_some_and(|s| **s);
                if !keep_entity_data {
                    commands
                        .entity(self.player)
                        .insert(PlayerMetadataBundle::default())
                        .insert(Health(20.0))
                        .remove::<crate::movement::LastSentInput>();
                }
                if let Some(mut movement_state) = movement_state {
                    movement_state.was_sprinting = keep_entity_data && was_sprinting;
                }

                commands.entity(self.player).remove::<Dead>();
                crate::loading::start_waiting_for_new_level(
                    &mut commands,
                    self.player,
                    loading_reason,
                );
            },
        )
    }

    pub fn start_configuration(&mut self, _p: &ClientboundStartConfiguration) {
        debug!("Got start configuration packet");

        as_system::<(Commands, Query<(&mut RawConnection, &mut WorldHolder)>)>(
            self.ecs,
            |(mut commands, mut query)| {
                let Some((mut raw_conn, mut world_holder)) = query.get_mut(self.player).ok() else {
                    warn!("Got start configuration packet but player doesn't have a RawConnection");
                    return;
                };
                raw_conn.state = ConnectionProtocol::Configuration;

                commands.trigger(SendGamePacketEvent::new(
                    self.player,
                    ServerboundConfigurationAcknowledged,
                ));

                commands
                    .entity(self.player)
                    .insert(crate::client::InConfigState)
                    .remove::<crate::JoinedClientBundle>()
                    .remove::<EntityBundle>();

                world_holder.reset();
            },
        );
    }

    pub fn entity_position_sync(&mut self, p: &ClientboundEntityPositionSync) {
        position_syncs(self.ecs, self.player, [p]);
    }

    pub fn select_advancements_tab(&mut self, _p: &ClientboundSelectAdvancementsTab) {}
    pub fn set_action_bar_text(&mut self, _p: &ClientboundSetActionBarText) {}
    pub fn set_border_center(&mut self, p: &ClientboundSetBorderCenter) {
        self.with_border(|b| b.set_center(p.new_center_x, p.new_center_z));
    }
    pub fn set_border_lerp_size(&mut self, p: &ClientboundSetBorderLerpSize) {
        self.with_border(|b| b.lerp_size_between(p.old_size, p.new_size, p.lerp_time as i64));
    }
    pub fn set_border_size(&mut self, p: &ClientboundSetBorderSize) {
        self.with_border(|b| b.set_size(p.size));
    }
    pub fn set_border_warning_delay(&mut self, p: &ClientboundSetBorderWarningDelay) {
        self.with_border(|b| b.warning_time = p.warning_delay as i32);
    }
    pub fn set_border_warning_distance(&mut self, p: &ClientboundSetBorderWarningDistance) {
        self.with_border(|b| b.warning_blocks = p.warning_blocks as i32);
    }
    pub fn set_camera(&mut self, _p: &ClientboundSetCamera) {}
    pub fn set_display_objective(&mut self, _p: &ClientboundSetDisplayObjective) {}
    pub fn set_objective(&mut self, _p: &ClientboundSetObjective) {}
    pub fn set_passengers(&mut self, _p: &ClientboundSetPassengers) {}
    pub fn set_player_team(&mut self, p: &ClientboundSetPlayerTeam) {
        debug!("Got set player team packet {p:?}");
    }
    pub fn set_score(&mut self, _p: &ClientboundSetScore) {}
    pub fn set_simulation_distance(&mut self, _p: &ClientboundSetSimulationDistance) {}
    pub fn set_subtitle_text(&mut self, _p: &ClientboundSetSubtitleText) {}
    pub fn set_title_text(&mut self, _p: &ClientboundSetTitleText) {}
    pub fn set_titles_animation(&mut self, _p: &ClientboundSetTitlesAnimation) {}
    pub fn clear_titles(&mut self, _p: &ClientboundClearTitles) {}
    pub fn sound_entity(&mut self, _p: &ClientboundSoundEntity) {}
    pub fn stop_sound(&mut self, _p: &ClientboundStopSound) {}
    pub fn tab_list(&mut self, _p: &ClientboundTabList) {}
    pub fn tag_query(&mut self, _p: &ClientboundTagQuery) {}
    pub fn take_item_entity(&mut self, _p: &ClientboundTakeItemEntity) {}
    pub fn bundle_delimiter(&mut self, _p: &ClientboundBundleDelimiter) {}
    pub fn damage_event(&mut self, _p: &ClientboundDamageEvent) {}
    pub fn hurt_animation(&mut self, _p: &ClientboundHurtAnimation) {}
    pub fn ticking_state(&mut self, p: &ClientboundTickingState) {
        if let Some(mut rate) = self
            .ecs
            .get_resource_mut::<azalea_core::tick::TickRateManager>()
        {
            rate.set_tick_rate(p.tick_rate);
            rate.set_frozen(p.is_frozen);
        }
    }
    pub fn ticking_step(&mut self, p: &ClientboundTickingStep) {
        if let Some(mut rate) = self
            .ecs
            .get_resource_mut::<azalea_core::tick::TickRateManager>()
        {
            rate.set_frozen_ticks_to_run(p.tick_steps as i32);
        }
    }
    pub fn reset_score(&mut self, _p: &ClientboundResetScore) {}
    pub fn cookie_request(&mut self, p: &ClientboundCookieRequest) {
        debug!("Got cookie request packet {p:?}");
        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(RequestCookieEvent {
                entity: self.player,
                key: p.key.clone(),
            });
        });
    }
    pub fn store_cookie(&mut self, p: &ClientboundStoreCookie) {
        debug!("Got store cookie packet {p:?}");
        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(StoreCookieEvent {
                entity: self.player,
                key: p.key.clone(),
                payload: p.payload.clone(),
            });
        });
    }
    pub fn debug_sample(&mut self, _p: &ClientboundDebugSample) {}
    pub fn pong_response(&mut self, _p: &ClientboundPongResponse) {}
    pub fn transfer(&mut self, p: &ClientboundTransfer) {
        debug!("Got transfer packet {p:?}");

        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(crate::cookies::TransferEvent {
                entity: self.player,
                host: p.host.clone(),
                port: p.port,
            });
        });
    }
    pub fn move_minecart_along_track(&mut self, _p: &ClientboundMoveMinecartAlongTrack) {}
    pub fn set_held_slot(&mut self, p: &ClientboundSetHeldSlot) {
        debug!("Got set held slot packet {p:?}");

        as_system::<Query<&mut Inventory>>(self.ecs, |mut query| {
            let mut inventory = query.get_mut(self.player).unwrap();
            if p.slot <= 8 {
                inventory.selected_hotbar_slot = p.slot as u8;
            }
        });
    }
    pub fn set_player_inventory(&mut self, p: &ClientboundSetPlayerInventory) {
        debug!("Got set player inventory packet {p:?}");
        crate::inventory::trace(format_args!(
            "SetPlayerInventory slot={} item={:?}",
            p.slot, p.contents
        ));

        let menu_slot = match p.slot {
            hotbar @ 0..=8 => 36 + hotbar,
            main @ 9..=35 => main,
            armor @ 36..=39 => 44 - armor,
            40 => 45,
            _ => return,
        };
        as_system::<Query<&mut Inventory>>(self.ecs, |mut query| {
            let mut inventory = query.get_mut(self.player).unwrap();
            if let Some(slot) = inventory.inventory_menu.slot_mut(menu_slot as usize) {
                *slot = p.contents.clone();
            }
            inventory.sync_player_slots(false);
        });
    }
    pub fn projectile_power(&mut self, _p: &ClientboundProjectilePower) {}
    pub fn custom_report_details(&mut self, _p: &ClientboundCustomReportDetails) {}
    pub fn server_links(&mut self, _p: &ClientboundServerLinks) {}
    pub fn player_rotation(&mut self, p: &ClientboundPlayerRotation) {
        debug!("Got player rotation packet {p:?}");

        use crate::movement::{LookTurn, ServerSetLook};
        as_system::<(Query<(&mut LookDirection, Option<&ServerSetLook>)>, Commands)>(
            self.ecs,
            |(mut query, mut commands)| {
                let Ok((mut direction, pending)) = query.get_mut(self.player) else {
                    return;
                };
                let y_rot = if p.relative_y {
                    direction.y_rot() + p.y_rot
                } else {
                    p.y_rot
                };
                let x_rot = if p.relative_x {
                    direction.x_rot() + p.x_rot
                } else {
                    p.x_rot
                };
                *direction = LookDirection::new(y_rot, x_rot);
                let look = ServerSetLook {
                    yaw: LookTurn::of(p.relative_y, p.y_rot, p.y_rot),
                    pitch: LookTurn::of(p.relative_x, p.x_rot, direction.x_rot()),
                };
                commands
                    .entity(self.player)
                    .insert(pending.map_or(look, |p| p.then(look)));
                commands.trigger(SendGamePacketEvent::new(
                    self.player,
                    ServerboundMovePlayerRot {
                        look_direction: *direction,
                        flags: MoveFlags::default(),
                    },
                ));
            },
        );
    }
    pub fn recipe_book_add(&mut self, _p: &ClientboundRecipeBookAdd) {}
    pub fn recipe_book_remove(&mut self, _p: &ClientboundRecipeBookRemove) {}
    pub fn recipe_book_settings(&mut self, _p: &ClientboundRecipeBookSettings) {}
    pub fn test_instance_block_status(&mut self, _p: &ClientboundTestInstanceBlockStatus) {}
    pub fn waypoint(&mut self, _p: &ClientboundWaypoint) {}

    pub fn clear_dialog(&mut self, p: &ClientboundClearDialog) {
        debug!("Got clear dialog packet {p:?}");
    }
    pub fn show_dialog(&mut self, p: &ClientboundShowDialog) {
        debug!("Got show dialog packet {p:?}");
    }

    pub fn debug_block_value(&mut self, p: &ClientboundDebugBlockValue) {
        debug!("Got debug block value packet {p:?}");
    }
    pub fn debug_chunk_value(&mut self, p: &ClientboundDebugChunkValue) {
        debug!("Got debug chunk value packet {p:?}");
    }
    pub fn debug_entity_value(&mut self, p: &ClientboundDebugEntityValue) {
        debug!("Got debug entity value packet {p:?}");
    }

    pub fn debug_event(&mut self, p: &ClientboundDebugEvent) {
        debug!("Got debug event packet {p:?}");
    }
    pub fn game_test_highlight_pos(&mut self, p: &ClientboundGameTestHighlightPos) {
        debug!("Got game test highlight pos packet {p:?}");
    }

    pub fn low_disk_space_warning(&mut self, p: &ClientboundLowDiskSpaceWarning) {
        debug!("Got low disk space warning packet {p:?}");
    }

    pub fn game_rule_values(&mut self, p: &ClientboundGameRuleValues) {
        debug!("Got game rule values packet {p:?}");
    }

    pub fn post_effects(&mut self, p: &ClientboundPostEffects) {
        debug!("Got post effects packet {p:?}");
    }
    pub fn swing_animation(&mut self, p: &ClientboundSwingAnimation) {
        debug!("Got swing animation packet {p:?}");
    }
    pub fn add_transient_block(&mut self, p: &ClientboundAddTransientBlock) {
        debug!("Got add transient block packet {p:?}");
    }
}

struct MoveEntity {
    pub entity_id: MinecraftEntityId,
    pub delta: Option<VecDelta>,
    pub look_direction: Option<CompactLookDirection>,
    pub on_ground: bool,
}

type MoveEntityQuery<'world, 'state, 'a> =
    Query<'world, 'state, (&'a mut Physics, &'a mut Position, &'a mut LookDirection)>;

fn move_entity(
    player_entity: Entity,
    mut commands: Commands,
    p: MoveEntity,
    player_query: Query<(&EntityIdIndex, &WorldHolder)>,
    mut entity_query: MoveEntityQuery,
    entity_update_query: EntityUpdateQuery,
) {
    let (entity_id_index, world_holder) = player_query.get(player_entity).unwrap();

    let entity_id = p.entity_id;
    let entity = entity_id_index.get_by_minecraft_entity(entity_id);

    let Some(entity) = entity else {
        debug!("Got move entity packet for unknown entity id {entity_id}");
        return;
    };

    let Ok((mut physics, mut position, mut look_direction)) = entity_query.get_mut(entity) else {
        debug!("Got move entity packet for entity with missing components {entity_id}");
        return;
    };

    if entity == player_entity {
        if let Some(new_delta) = p.delta {
            let new_position = new_delta.decode(&physics.vec_delta_codec).end_position();
            physics.vec_delta_codec.set_base(new_position);
        }
        return;
    }

    if !should_apply_entity_update(
        &mut commands,
        &mut world_holder.partial.write(),
        entity,
        entity_update_query,
    ) {
        return;
    }

    if let Some(new_delta) = p.delta {
        let new_position = new_delta.decode(&physics.vec_delta_codec).end_position();
        physics.vec_delta_codec.set_base(new_position);

        if new_position != **position {
            **position = new_position;
        }
    }

    if let Some(new_look_direction) = p.look_direction {
        let new_look_direction = new_look_direction.into();
        if new_look_direction != *look_direction {
            *look_direction = new_look_direction;
        }
    }

    physics.set_on_ground(p.on_ground);
}
