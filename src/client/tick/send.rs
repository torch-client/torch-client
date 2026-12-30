use super::*;

pub(super) fn apply_queued_clicks(bot: &Client, shared: &SharedMutex) -> usize {
    let (inv_actions, horse, advanced_tooltips) = {
        let mut s = shared.lock().unwrap();
        let actions = std::mem::take(&mut s.session.inv_actions);
        if let Some(hint) = actions.iter().rev().find_map(|a| match a {
            InvAction::SelectTrade(item) => Some(*item as i32),
            _ => None,
        }) {
            s.session.merchant_hint = hint;
        }
        apply_local_trades(&mut s.session, &actions);
        for action in &actions {
            if let InvAction::SlotStateChanged { slot, enabled } = *action
                && let Some(d) = s.session.container_data.get_mut(slot as usize)
            {
                *d = i16::from(!enabled);
            }
        }
        let horse = if actions.is_empty() {
            None
        } else {
            s.session.horse.clone()
        };
        (actions, horse, s.session.advanced_tooltips)
    };
    let applied_clicks = inv_actions.len();
    let horse_id = horse.as_ref().map(|h| h.container_id);
    let closing = inv_actions.iter().any(|a| match a {
        InvAction::Close => true,
        InvAction::CloseWindow(id) => horse_id == Some(*id),
        _ => false,
    });
    let applied = apply_inv_actions(bot, inv_actions, horse, advanced_tooltips);
    if applied.creative_cursor.is_some()
        || !applied.horse_selected.is_empty()
        || !applied.chat.is_empty()
        || applied.saved_hotbars.is_some()
    {
        let mut s = shared.lock().unwrap();
        let session = &mut s.session;
        if applied.saved_hotbars.is_some() {
            session.saved_hotbars = applied.saved_hotbars;
        }
        #[cfg(feature = "click_gui")]
        for line in applied.chat {
            crate::modules::chat_math::show_local_spans(session, line);
        }
        if applied.creative_cursor.is_some() {
            session.creative_cursor = applied.creative_cursor;
        }
        if let Some(horse) = &mut session.horse
            && !applied.horse_selected.is_empty()
        {
            for (slot, selected) in applied.horse_selected {
                if let Some(bundle) = horse.slots.get_mut(slot).and_then(|s| s.bundle.as_mut()) {
                    Arc::make_mut(bundle).selected = selected;
                }
            }
            session.horse_published_state_id = horse.state_id.wrapping_add(1);
        }
    }
    crate::client::recipes::send_queued(bot, shared);
    if closing {
        shared.lock().unwrap().session.horse = None;
    }
    applied_clicks
}

pub(super) fn send_drops(
    bot: &Client,
    shared: &SharedMutex,
    drops: Vec<(DropRequest, bool)>,
    hotbar_sel: u8,
) {
    for (drop, held) in drops {
        crate::client::outbox::send(
            bot,
            ServerboundPlayerAction {
                action: match drop {
                    DropRequest::HeldItem => Action::DropItem,
                    DropRequest::HeldStack => Action::DropAllItems,
                },
                pos: AzBlockPos::new(0, 0, 0),
                direction: Direction::Down,
                seq: 0,
            },
        );
        {
            let idx = 36 + hotbar_sel as usize;
            let mut ecs = bot.ecs.write();
            if let Some(mut inv) = ecs.get_mut::<azalea::entity::inventory::Inventory>(bot.entity)
                && let Some(slot) = inv.inventory_menu.slot_mut(idx)
                && let ItemStack::Present(data) = slot
            {
                let remove = match drop {
                    DropRequest::HeldItem => 1,
                    DropRequest::HeldStack => data.count,
                };
                data.count -= remove.min(data.count);
                if data.count == 0 {
                    *slot = ItemStack::Empty;
                }
            }
        }
        if held {
            swing_local_player(
                false,
                crate::entities::living::SwingAnimation::DEFAULT,
                shared,
            );
            crate::client::outbox::send_legacy_swing(bot, false);
        }
    }
}

pub(super) fn close_stale_editors(
    bot: &Client,
    shared: &SharedMutex,
    command_block_pos: Option<AzBlockPos>,
    command_minecart: Option<i32>,
    sign_edit_open_pos: Option<AzBlockPos>,
    eye: [f64; 3],
) {
    if let Some(pos) = command_block_pos
        && let Ok(world) = bot.world()
        && world
            .read()
            .get_block_state(pos)
            .and_then(crate::play::interaction::command_block_mode)
            .is_none()
    {
        shared.lock().unwrap().session.command_block_pos = None;
    }
    if let Some(id) = command_minecart {
        let gone = bot
            .ecs
            .read()
            .get::<azalea::entity::indexing::EntityIdIndex>(bot.entity)
            .is_none_or(|index| {
                index
                    .get_by_minecraft_entity(azalea_core::entity_id::MinecraftEntityId(id))
                    .is_none()
            });
        if gone {
            let mut s = shared.lock().unwrap();
            if s.session.command_minecart == Some(id) {
                s.session.command_minecart = None;
            }
        }
    }

    if let Some(sign_pos) = sign_edit_open_pos {
        let still_sign = bot
            .world()
            .ok()
            .and_then(|world| world.read().get_block_state(sign_pos))
            .is_some_and(|state| {
                crate::session::SignEditKind::from_block(crate::blocks::block_name(state)).is_some()
            });
        let range = bot
            .component::<azalea::entity::Attributes>()
            .map(|a| a.block_interaction_range.calculate())
            .unwrap_or(
                crate::client::tracking::ranged(
                    azalea_registry::builtin::Attribute::BlockInteractionRange,
                )
                .default,
            )
            + 4.0;
        if !still_sign || block_distance_sqr(sign_pos, eye) >= range * range {
            let mut s = shared.lock().unwrap();
            if s.session.sign_edit_open_pos == Some(sign_pos) {
                s.session.sign_edit_open_pos = None;
            }
        }
    }
}

pub(super) fn send_chat(bot: &Client, outgoing_chat: Vec<String>, signing: bool) {
    for line in outgoing_chat {
        let is_command = line.starts_with('/');
        let content: String = line
            .strip_prefix('/')
            .unwrap_or(&line)
            .chars()
            .filter(|c| *c != '§' && *c >= ' ' && *c != '\x7F')
            .take(256)
            .collect();
        if content.is_empty() {
            continue;
        }
        if is_command {
            bot.write_packet(ServerboundChatCommand { command: content });
        } else {
            bot.write_packet(chat_sign::chat_packet(bot, content, signing));
        }
        #[cfg(target_arch = "wasm32")]
        crate::client::chat_trace::written();
    }
}

pub(super) fn run_end_of_tick_requests(bot: &Client, shared: &SharedMutex) {
    let (reload_chunks, remesh_chunks, leave_bed, respawn, gamemode, request_stats) = {
        let mut s = shared.lock().unwrap();
        (
            std::mem::take(&mut s.reload_chunks_requested),
            std::mem::take(&mut s.remesh_chunks_requested),
            std::mem::take(&mut s.leave_bed_requested),
            std::mem::take(&mut s.respawn_requested),
            s.session.gamemode_request.take(),
            std::mem::take(&mut s.session.request_stats),
        )
    };

    if reload_chunks || crate::client::mesh_worker::take_died() {
        worldsync::reload_all_chunks(bot, shared);
    } else if remesh_chunks {
        worldsync::remesh_all_chunks(bot);
    }

    if leave_bed {
        send_player_command(bot, PlayerCommand::StopSleeping, 0);
    }

    if respawn {
        bot.write_packet(ServerboundClientCommand {
            action: ClientCommand::PerformRespawn,
        });
    }

    if request_stats {
        bot.write_packet(ServerboundClientCommand {
            action: ClientCommand::RequestStats,
        });
    }

    if let Some(mode) = gamemode {
        bot.write_packet(ServerboundChangeGameMode {
            mode: mode.to_azalea(),
        });
    }

    send_world_options_requests(bot, shared);
}
