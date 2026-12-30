use super::*;
use crate::session::{SessionState, SharedState};

pub(super) struct TickIntents {
    pub(super) flags: u8,
    pub(super) hand_keys: u8,
    pub(super) auto_jump_enabled: bool,
    pub(super) yaw: f32,
    pub(super) pitch: f32,
    pub(super) hotbar_target: Option<u8>,
    pub(super) spectator_teleport_target: Option<u128>,
    pub(super) drops: Vec<(DropRequest, bool)>,
    pub(super) sign_updates: Vec<crate::session::SignUpdateRequest>,
    pub(super) command_block_update: Option<crate::session::CommandBlockUpdate>,
    pub(super) game_master_send: Vec<crate::session::GameMasterPacket>,
    pub(super) command_block_pos: Option<AzBlockPos>,
    pub(super) command_minecart: Option<i32>,
    pub(super) sign_edit_open_pos: Option<AzBlockPos>,
    pub(super) edit_book: Option<crate::session::EditBookRequest>,
    pub(super) seen_advancements: Vec<Option<azalea_registry::identifier::Identifier>>,
    pub(super) outgoing_chat: Vec<String>,
    pub(super) signing_state: (bool, u32),
    pub(super) swap_hands: bool,
}

pub(super) fn publish_tick(
    s: &mut SharedState,
    read: &mut TickSnapshot,
    env: Option<crate::renderer::environment::BiomeLayer>,
    world_tick: &crate::client::tick_rate::WorldTick,
    applied_clicks: usize,
) -> TickIntents {
    let (pos, hotbar_sel) = (read.pos, read.hotbar_sel);
    s.session.player_pos_prev = s.session.player_pos;
    s.session.player_pos = [pos.x, pos.y, pos.z];
    s.session.cart_ride = crate::play::riding::cart_lerp::local_ride();
    s.session.last_tick_time = Some(crate::platform::time::Instant::now());
    s.session.tick_rate = crate::session::TickRate(world_tick.rate);
    s.session.world_run = world_tick.run;
    s.session.client_ticks = s.session.client_ticks.wrapping_add(1);
    if world_tick.runs() {
        s.session.world_ticks = s.session.world_ticks.wrapping_add(1);
        s.session.game_time = s.session.game_time.wrapping_add(1);
        s.session.day_clock.advance();
    }
    if let Some(env) = env {
        s.session.env_prev = s.session.env.or(Some(env));
        s.session.env = Some(env);
    }
    std::mem::swap(&mut s.session.other_players, &mut read.other_positions);
    std::mem::swap(&mut s.session.local_anim, &mut read.local_anim);
    #[cfg(feature = "skins")]
    {
        std::mem::swap(&mut s.session.local_skin, &mut read.local_skin);
    }
    s.session.fov.prev = s.session.fov.cur;
    s.session.fov.cur = read.fov_modifier;
    std::mem::swap(&mut s.session.entities, &mut read.entity_anims);
    s.session.status = None;
    let click_in_flight = !s.session.inv_actions.is_empty();
    let horse_open = s
        .session
        .horse
        .as_ref()
        .is_some_and(|h| !h.slots.is_empty());
    if !read.menu_slots.is_empty() && !click_in_flight && !horse_open {
        trace_menu_change(
            &s.session.menu_slots,
            &read.menu_slots,
            &s.session.carried,
            &read.carried,
            applied_clicks,
        );
        std::mem::swap(&mut s.session.menu_slots, &mut read.menu_slots);
    }
    if !read.hotbar.is_empty() && !click_in_flight {
        std::mem::swap(&mut s.session.hotbar, &mut read.hotbar);
    }
    if !click_in_flight {
        s.session.armor = read.armor;
        std::mem::swap(&mut s.session.head, &mut read.head);
        std::mem::swap(&mut s.session.armor_stacks, &mut read.armor_stacks);
    } else {
        std::mem::swap(&mut read.extra_hud.held, &mut s.session.extra_hud.held);
    }
    if s.session.current_address.is_none() {
        read.extra_hud.ping = None;
    }
    std::mem::swap(&mut s.session.extra_hud, &mut read.extra_hud);
    let drops = predict_drops(&mut s.session, hotbar_sel, read.gamemode);
    if !click_in_flight {
        std::mem::swap(&mut s.session.carried, &mut read.carried);
    }
    if read.container_id != s.session.container_id {
        s.session.container_data = Default::default();
        s.session.merchant_hint = -1;
    }
    s.session.container_id = read.container_id;
    s.session.container_kind = read.container_kind;
    publish_horse_menu(&mut s.session, click_in_flight);
    if read.container_id != 0 {
        std::mem::swap(&mut s.session.container_title, &mut read.container_title);
    }
    let future_xp = match (
        read.container_kind,
        crate::session::MerchantOffers::for_window(&s.session.merchant, read.container_id),
        s.session.menu_slots.get(..3),
    ) {
        (ContainerKind::Merchant, Some(offers), Some([a, b, result])) if !result.is_empty() => {
            offers.future_xp(a, b, s.session.merchant_hint)
        }
        _ => 0,
    };
    s.session.merchant_future_xp = future_xp;
    s.session.hotbar_selected = hotbar_sel;
    if !s.session.health_known && s.session.last_set_health.is_some() {
        s.session.health_known = true;
        s.session.health_epoch = s.session.health_epoch.wrapping_add(1);
    }
    s.session.health = if s.session.health_known {
        read.health
    } else {
        20.0
    };
    if read.dead && !s.session.dead && !s.session.show_death_screen {
        s.respawn_requested = true;
        s.respawns = s.respawns.wrapping_add(1);
    }
    s.session.dead = read.dead;
    s.session.death_score = read.death_score;
    s.session.food = read.food;
    s.session.saturation = read.saturation;
    s.session.air_supply = read.air_supply;
    s.session.health_display = read.health_display;
    std::mem::swap(&mut s.session.active_effects, &mut read.active_effects);
    s.session.gamemode = read.gamemode;
    s.session.previous_gamemode = read.previous_gamemode;
    s.session.crouching = read.crouching;
    s.session.fall_flying = read.fall_flying;
    s.session.swimming = read.swimming;
    s.session.sleeping = read.sleeping;
    s.session.bed_orientation = read.bed_orientation;
    s.session.camera_distance = Some(read.camera_distance);
    s.session.local_body = read.local_body;
    #[cfg(feature = "audio")]
    if read.in_portal && s.session.portal_effect.cur == 0.0 {
        crate::play::player_sounds::portal_trigger();
    }
    s.session.portal_effect.tick(read.in_portal);
    let nausea =
        crate::play::mob_effects::effect_blend_factor(&s.session.active_effects, "nausea", 1.0);
    let portal = s.session.portal_effect.cur;
    s.session.spinning_effect.tick(portal, nausea);
    if world_tick.runs() {
        crate::play::item_pickup::tick(&mut s.session);
    }
    crate::client::hotbar_pop::tick(&mut s.session);
    crate::client::sky_flash::tick(&mut s.session, world_tick);
    let eye_target = match &read.spectate {
        Some(view) => view.eye_height,
        None => crate::renderer::systems::session_eye_height(&s.session),
    };
    s.session.camera_eye.tick(eye_target);
    std::mem::swap(&mut s.session.spectate, &mut read.spectate);
    s.session.sleep_timer = if read.sleeping {
        (s.session.sleep_timer + 1).min(100)
    } else if s.session.sleep_timer > 0 {
        let next = s.session.sleep_timer + 1;
        if next >= 110 { 0 } else { next }
    } else {
        0
    };
    s.session.attack_strength = read.attack_strength;
    s.session.attack_delay = read.attack_delay;
    s.session.item_swap = read.item_swap;
    if s.session.xp_seen {
        if read.xp_progress != s.session.xp_progress {
            s.session.xp_display_tick = crate::client::tracking::client_ticks();
        }
    } else {
        s.session.xp_seen = true;
    }
    if s.session.container_kind == ContainerKind::Anvil {
        s.session.xp_display_tick = crate::client::tracking::client_ticks();
    }
    s.session.xp_progress = read.xp_progress;
    s.session.xp_level = read.xp_level;
    s.session.border = read.border;
    TickIntents {
        flags: s.move_keys,
        hand_keys: s.hand_move_keys,
        auto_jump_enabled: crate::modules::hooks::auto_jump(s.session.auto_jump),
        yaw: s.camera_yaw,
        pitch: s.camera_pitch,
        hotbar_target: s.session.hotbar_target.take(),
        spectator_teleport_target: s.session.spectator_teleport_target.take(),
        drops,
        sign_updates: std::mem::take(&mut s.session.sign_updates),
        command_block_update: s.session.command_block_update.take(),
        game_master_send: std::mem::take(&mut s.session.game_master_send),
        command_block_pos: s.session.command_block_pos,
        command_minecart: s.session.command_minecart,
        sign_edit_open_pos: s.session.sign_edit_open_pos,
        edit_book: s.session.edit_book.take(),
        seen_advancements: std::mem::take(&mut s.session.seen_advancements),
        outgoing_chat: std::mem::take(&mut s.session.outgoing_chat),
        signing_state: (
            s.chat_signing_allowed || s.session.chat_signing_session,
            s.session.chat_signing_wait,
        ),
        swap_hands: std::mem::take(&mut s.session.swap_hands),
    }
}

fn predict_drops(
    session: &mut SessionState,
    hotbar_sel: u8,
    gamemode: Gamemode,
) -> Vec<(DropRequest, bool)> {
    let queued = if session.hotbar_target.is_some() {
        Vec::new()
    } else {
        std::mem::take(&mut session.pending_drops)
    };
    let mut drops: Vec<(DropRequest, bool)> = Vec::new();
    if gamemode != Gamemode::Spectator {
        drops.reserve(queued.len());
        let menu_at = 36 + hotbar_sel as usize;
        for drop in queued {
            let held_item = session
                .hotbar
                .get(hotbar_sel as usize)
                .filter(|st| st.count != 0)
                .or_else(|| session.menu_slots.get(menu_at))
                .map_or("", |st| st.item);
            if !crate::modules::inventory_tweaks::may_drop(held_item) {
                continue;
            }
            let remove_from = |slot: &mut SlotStack| {
                if slot.count == 0 {
                    return;
                }
                let remove = match drop {
                    DropRequest::HeldItem => 1,
                    DropRequest::HeldStack => slot.count,
                };
                slot.count -= remove;
                if slot.count == 0 {
                    *slot = SlotStack::default();
                }
            };
            let held = session
                .hotbar
                .get(hotbar_sel as usize)
                .or_else(|| session.menu_slots.get(menu_at))
                .is_some_and(|st| st.count != 0);
            if session
                .menu_slots
                .get(menu_at)
                .is_some_and(|st| st.count != 0)
                && let Some(slot) = Arc::make_mut(&mut session.menu_slots).get_mut(menu_at)
            {
                remove_from(slot);
            }
            if session
                .hotbar
                .get(hotbar_sel as usize)
                .is_some_and(|st| st.count != 0)
                && let Some(slot) = Arc::make_mut(&mut session.hotbar).get_mut(hotbar_sel as usize)
            {
                remove_from(slot);
            }
            drops.push((drop, held));
        }
    }
    drops
}

fn publish_horse_menu(session: &mut SessionState, click_in_flight: bool) {
    if let Some(horse) = session.horse.take() {
        if !horse.slots.is_empty() {
            session.container_kind = ContainerKind::Horse(horse.columns);
            session.container_id = horse.container_id;
            let changed = horse.state_id != session.horse_published_state_id
                || session.menu_slots.len() != horse.slots.len();
            if changed && !click_in_flight {
                session.horse_published_state_id = horse.state_id;
                session.menu_slots = Arc::from(horse.slots.as_slice());
                let hotbar = Arc::make_mut(&mut session.hotbar);
                for (i, slot) in horse.player_slots().iter().skip(27).take(9).enumerate() {
                    if let Some(dst) = hotbar.get_mut(i) {
                        dst.clone_from(slot);
                    }
                }
            }
        }
        session.horse = Some(horse);
    }
}
