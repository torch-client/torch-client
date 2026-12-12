use azalea::prelude::*;
use azalea::{SprintDirection, WalkDirection};
use azalea_core::{direction::Direction, position::BlockPos as AzBlockPos};
use azalea_inventory::ItemStack;
use azalea_protocol::packets::game::{
    s_change_game_mode::ServerboundChangeGameMode,
    s_chat_command::ServerboundChatCommand,
    s_client_command::{Action as ClientCommand, ServerboundClientCommand},
    s_command_suggestion::ServerboundCommandSuggestion,
    s_edit_book::ServerboundEditBook,
    s_player_action::{Action, ServerboundPlayerAction},
    s_player_command::{Action as PlayerCommand, ServerboundPlayerCommand},
    s_seen_advancements::{Action as SeenAction, ServerboundSeenAdvancements},
    s_set_command_block::ServerboundSetCommandBlock,
    s_set_command_minecart::ServerboundSetCommandMinecart,
    s_sign_update::ServerboundSignUpdate,
    s_teleport_to_entity::ServerboundTeleportToEntity,
};
use bevy::platform::collections::HashSet;
use std::sync::Arc;

use crate::client::tracking::{
    Components, EntityAttributes, GAME_TIME, LOCAL_ANIM_ID, anim_states, equipment, flag,
    head_yaws, set_current_world,
};
use crate::client::{chat_sign, chat_text, viewwindow, worldsync};
use crate::play::entity_feed::{bed_orientation_at, collect_entities};
use crate::play::interaction;
use crate::play::inventory_bridge::{
    apply_inv_actions, attach_book_events, container_kind, potion_contents, slot_stack,
};
use crate::renderer::{AnimInput, HumanoidAnim};
use crate::session::{
    ContainerKind, DropRequest, Gamemode, InvAction, OtherPlayerInfo, SharedMutex, SlotStack,
};
use crate::{blockentities, renderer};

struct TickSnapshot {
    pos: azalea::Vec3,
    other_positions: Vec<OtherPlayerInfo>,
    local_anim: HumanoidAnim,
    #[cfg(feature = "skins")]
    local_skin: crate::client::skins::SkinState,
    entity_anims: std::sync::Arc<Vec<crate::entities::feed::EntityAnim>>,
    menu_slots: Arc<[SlotStack]>,
    hotbar: Arc<[SlotStack]>,
    armor: crate::renderer::Armor,
    head: renderer::HeldItem,
    armor_stacks: Arc<[SlotStack]>,
    carried: SlotStack,
    container_id: i32,
    container_kind: ContainerKind,
    container_title: std::sync::Arc<[crate::text::Span]>,
    /// For a jukebox menu, which of the 27 container slots carry a disc
    /// (`JukeboxPlayable`); `None` for every other menu.
    jukebox_discs: Option<[bool; 27]>,
    hotbar_sel: u8,
    health: f32,
    dead: bool,
    death_score: i32,
    food: u32,
    saturation: f32,
    air_supply: i32,
    health_display: crate::session::HealthDisplay,
    active_effects: Vec<crate::play::mob_effects::MobEffectInstance>,
    gamemode: Gamemode,
    previous_gamemode: Option<Gamemode>,
    crouching: bool,
    fall_flying: bool,
    swimming: bool,
    sleeping: bool,
    bed_orientation: Option<crate::blocks::direction::Direction>,
    camera_distance: f32,
    local_body: crate::session::PlayerBody,
    in_portal: bool,
    attack_strength: f32,
    attack_delay: f32,
    item_swap: f32,
    fov_modifier: f32,
    xp_progress: f32,
    xp_level: u32,
    border: azalea::world::WorldBorder,
    spectate: Option<crate::session::Spectate>,
}

fn is_jukebox_disc(stack: &ItemStack) -> bool {
    stack.as_present().is_some_and(|data| {
        data.count > 0
            && crate::items::component::<azalea_inventory::components::JukeboxPlayable>(data)
                .is_some()
    })
}

/// Vanilla `JukeboxMenu.getPlayingNextPos`: `current` is container data[0],
/// the slot currently playing (`-1` when nothing is playing). The scan
/// starts at `current + 1`, wraps over all 27 container slots (so the
/// current slot itself is the last candidate), and returns the first disc;
/// no disc anywhere means no next slot.
fn jukebox_playing_next(discs: &[bool; 27], current: i32) -> Option<usize> {
    let start = (current + 1).rem_euclid(discs.len() as i32) as usize;
    (0..discs.len())
        .map(|step| (start + step) % discs.len())
        .find(|&i| discs[i])
}

fn read_tick_snapshot(
    bot: &Client,
    shared: &SharedMutex,
    world_tick: &crate::client::tick_rate::WorldTick,
) -> Option<TickSnapshot> {
    if let Ok(world) = bot.world() {
        set_current_world(&world);
    }

    let pos = bot.position().ok()?;
    let local_sleeping_pos = bot
        .component::<azalea::entity::metadata::SleepingPos>()
        .ok()
        .and_then(|c| c.0);
    let pos = match local_sleeping_pos {
        Some(bed) => azalea::Vec3 {
            x: bed.x as f64 + 0.5,
            y: bed.y as f64 + 0.6875,
            z: bed.z as f64 + 0.5,
        },
        None => pos,
    };
    viewwindow::sweep_far_columns(bot, shared, pos);
    crate::client::worldsync::mesh_waiting_columns(bot);
    #[cfg(feature = "render_lod")]
    crate::client::lod::cache::tick(bot, shared, pos);

    let (mut other_positions, seen_players) = collect_other_players(bot);

    let (local_anim, reads) = tick_local_anim(bot, shared, pos);
    #[cfg(feature = "skins")]
    let local_skin = local_skin(bot, reads.skin_parts);
    let camera_id = crate::client::tracking::spectated_id();
    let (entity_anims, camera_anim) = collect_entities(
        bot,
        &seen_players,
        &mut other_positions,
        camera_id,
        reads.first_person,
        world_tick,
    );
    let spectate = camera_id.and_then(|id| {
        resolve_spectate(
            shared,
            id,
            &mut other_positions,
            camera_anim,
            reads.first_person,
        )
    });
    crate::play::tracking_emitter::tick(bot, shared, world_tick.runs());
    crate::play::effect_particles::tick(bot, shared, world_tick);
    crate::play::powder_snow::tick(bot, shared);
    crate::play::area_cloud::tick(bot, shared, world_tick);
    crate::play::arrow_particles::tick(bot, shared, world_tick);
    crate::play::item_use::tick(bot, shared, world_tick);
    #[cfg(feature = "audio")]
    crate::play::riding::sound::tick(bot);
    let end_ticks = {
        let mut s = shared.lock().unwrap();
        let clock = &mut s.session.end_clock;
        if world_tick.runs() {
            clock.tick(crate::client::tracking::game_time() + 1)
        } else {
            clock.ticks()
        }
    };
    #[cfg(feature = "audio")]
    crate::play::entity_sounds::tick(bot, end_ticks, world_tick);
    #[cfg(not(feature = "audio"))]
    let _ = end_ticks;

    if world_tick.runs() {
        GAME_TIME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    crate::client::tracking::advance_client_ticks();

    crate::client::cooldowns::tick();

    let world = bot.world().ok();
    let ticks_connected = bot.ticks_connected();

    #[cfg(feature = "audio")]
    crate::play::player_sounds::tick(bot);
    let advanced_tooltips = reads.advanced_tooltips;
    if let Ok(id) = bot.component::<azalea_core::entity_id::MinecraftEntityId>() {
        crate::client::tracking::LOCAL_ENTITY_ID.store(id.0, std::sync::atomic::Ordering::Relaxed);
    }
    let (scale, max_health, vehicle_max_health, camera_distance, armor_attribute) = {
        use azalea_registry::builtin::Attribute as Attr;
        let map = crate::client::tracking::attributes().lock().unwrap();
        let own = EntityAttributes::of(&map, crate::client::tracking::local_entity_id());
        let mount = crate::client::tracking::local_vehicle_id().and_then(|id| map.get(&id));
        (
            own.scale(),
            own.max_health(),
            mount
                .and_then(|m| m.value(Attr::MaxHealth))
                .map(|v| v as f32),
            own.camera_distance(mount),
            own.value(Attr::Armor),
        )
    };
    let (
        menu_slots,
        hotbar,
        (armor, head, armor_stacks),
        armor_value,
        carried,
        container_id,
        container_kind,
        container_title,
        jukebox_discs,
    ) = {
        let world_guard = world.as_ref().map(|w| w.read());
        let registries = world_guard.as_ref().map(|g| &g.registries);
        if let Some(registries) = registries {
            crate::items::dispatch::refresh_trims(registries);
            crate::items::kinetic::refresh_quick_charge(registries);
            publish_tip_registries(registries, ticks_connected);
        }
        let mut jukebox_discs = None;
        let menu_slots: Arc<[SlotStack]> = bot
            .menu()
            .map(|menu| {
                let lectern = matches!(menu, azalea_inventory::Menu::Lectern { .. });
                if matches!(menu, azalea_inventory::Menu::Jukebox { .. }) {
                    let mut discs = [false; 27];
                    for (i, s) in menu.slots().iter().take(27).enumerate() {
                        discs[i] = is_jukebox_disc(s);
                    }
                    jukebox_discs = Some(discs);
                }
                menu.slots()
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let mut out = slot_stack(s, registries, advanced_tooltips);
                        if lectern && i == 0 {
                            attach_book_events(s, &mut out, registries);
                        }
                        out
                    })
                    .collect()
            })
            .unwrap_or_default();
        let inventory = bot.component::<azalea::entity::inventory::Inventory>();
        let player_slots = inventory
            .as_ref()
            .map(|inv| inv.inventory_menu.slots())
            .unwrap_or_default();
        let main_hand = bot.selected_hotbar_slot().unwrap_or(0) as usize;
        let hotbar: Arc<[SlotStack]> = player_slots
            .get(36..46)
            .map(|slots| {
                slots
                    .iter()
                    .enumerate()
                    .map(|(i, s)| {
                        let mut out = slot_stack(s, registries, advanced_tooltips);
                        if i == main_hand || i == 9 {
                            attach_book_events(s, &mut out, registries);
                        }
                        out
                    })
                    .collect()
            })
            .unwrap_or_default();
        let armor_slot = |i: usize| player_slots.get(5 + i);
        let armor = crate::renderer::Armor {
            items: std::array::from_fn(|i| armor_slot(i).and_then(item_id)),
            foil: std::array::from_fn(|i| {
                armor_slot(i)
                    .and_then(ItemStack::as_present)
                    .is_some_and(crate::items::glint::has_foil)
            }),
            trim: std::array::from_fn(|i| {
                let stack = armor_slot(i)?;
                crate::entities::render::humanoid::trim::resolve(stack, item_id(stack)?, registries)
            }),
        };
        let head = armor_slot(0)
            .map(|s| held_item_patterned(s, registries))
            .unwrap_or_default();
        let armor_stacks: Arc<[SlotStack]> = match player_slots.get(5..9) {
            Some(slots) if crate::modules::extra_hud::enabled() => slots
                .iter()
                .map(|s| slot_stack(s, registries, advanced_tooltips))
                .collect(),
            _ => Arc::default(),
        };
        let carried = inventory
            .as_ref()
            .map(|inv| slot_stack(&inv.carried, registries, advanced_tooltips))
            .unwrap_or_default();
        let (container_id, kind, container_title) = inventory
            .as_ref()
            .map(|inv| {
                let kind = if inv.container_menu.is_some() {
                    container_kind(inv.menu())
                } else {
                    ContainerKind::None
                };
                let title = inv
                    .container_menu_title
                    .as_ref()
                    .map_or_else(crate::session::empty_spans, |t| {
                        chat_text::to_spans(t).into()
                    });
                (inv.id, kind, title)
            })
            .unwrap_or_else(|_| (0, ContainerKind::None, crate::session::empty_spans()));
        let armor_value = armor_value(
            armor_attribute,
            &player_slots,
            bot.selected_hotbar_slot().unwrap_or(0),
        );
        (
            menu_slots,
            hotbar,
            (armor, head, armor_stacks),
            armor_value,
            carried,
            container_id,
            kind,
            container_title,
            jukebox_discs,
        )
    };

    if let Some(world) = &world {
        use crate::blockentities::sim::PlayerSeen;
        let own_uuid = bot.profile().map(|p| p.uuid.as_u128()).unwrap_or(0);
        let (game_time, client_ticks, players) = {
            let s = shared.lock().unwrap();
            let own = PlayerSeen {
                feet: s.session.player_pos,
                uuid: own_uuid,
                height: s.session.local_body.bounding_box[1],
            };
            let others = s.session.other_players.iter().map(|p| PlayerSeen {
                feet: p.anim.position(1.0),
                uuid: p.uuid,
                height: p.body.bounding_box[1],
            });
            let players = std::iter::once(own).chain(others).collect::<Vec<_>>();
            (s.session.game_time, s.session.client_ticks, players)
        };
        let snapshot = {
            let world = world.read();
            blockentities::feed::publish(&world, game_time, &players, world_tick.runs())
        };
        blockentities::sim::flush(shared);
        if let Some(snapshot) = snapshot {
            let _old = {
                let mut s = shared.lock().unwrap();
                s.session.block_entities_version = s.session.block_entities_version.wrapping_add(1);
                std::mem::replace(&mut s.session.block_entities, snapshot)
            };
        }
        blockentities::sim::piston::publish(client_ticks);
    }

    let hotbar_sel = bot.selected_hotbar_slot().unwrap_or(0);
    let health = bot.health().unwrap_or(20.0);
    let dead = bot.component::<azalea::entity::Dead>().is_ok();
    let death_score = dead
        .then(|| {
            bot.component::<azalea::entity::metadata::Score>()
                .map(|s| s.0)
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let (food, saturation) = bot
        .hunger()
        .map(|h| (h.food, h.saturation))
        .unwrap_or((20, 5.0));
    let air_supply = {
        use azalea::entity::metadata;
        bot.component::<metadata::AirSupply>()
            .map(|c| c.0)
            .unwrap_or(crate::session::MAX_AIR_SUPPLY)
    };
    let active_effects = bot
        .component::<azalea::entity::ActiveEffects>()
        .map(|e| crate::play::mob_effects::tick_active_effects(&e))
        .unwrap_or_default();
    let gamemode = bot
        .component::<azalea_core::game_type::GameMode>()
        .ok()
        .map(|gm| Gamemode::from_azalea(*gm))
        .unwrap_or(Gamemode::Survival);
    let previous_gamemode = bot
        .component::<azalea::local_player::PreviousGameMode>()
        .ok()
        .and_then(|gm| gm.0)
        .map(Gamemode::from_azalea);
    let health_display = health_display(
        bot,
        &active_effects,
        armor_value,
        max_health,
        vehicle_max_health,
    );
    let crouching = bot
        .component::<azalea::entity::Pose>()
        .map(|p| *p == azalea::entity::Pose::Crouching)
        .unwrap_or(false);
    let (fall_flying, swimming) = {
        use azalea::entity::metadata;
        (
            flag::<metadata::FallFlying>(bot),
            flag::<metadata::Swimming>(bot),
        )
    };
    let sleeping = local_sleeping_pos.is_some();
    let bed_orientation = local_sleeping_pos.and_then(|pos| bed_orientation_at(bot, pos));
    let local_body = {
        use azalea::entity::Pose;
        let pose = if sleeping {
            Pose::Sleeping
        } else if fall_flying {
            Pose::FallFlying
        } else {
            bot.component::<Pose>().map(|p| *p).unwrap_or_default()
        };
        player_body(
            bot,
            pose,
            scale,
            gamemode == Gamemode::Spectator,
            || {
                let me = crate::client::bot::username();
                crate::client::tablist::with_lookup(|tab| tab.sees_friendly_invisible(&me, &me))
            },
            || {
                let me = crate::client::bot::username();
                crate::client::tablist::with_lookup(|tab| tab.team_color(&me))
            },
        )
    };

    let attack_delay = {
        use azalea::attack::get_attack_strength_delay;
        match bot.component::<azalea::entity::Attributes>() {
            Ok(a) => {
                crate::items::tips::publish_player(
                    a.attack_speed.base,
                    crate::client::tracking::difficulty() == 0,
                );
                get_attack_strength_delay(&a)
            }
            Err(_) => DEFAULT_ATTACK_DELAY,
        }
    };
    let (attack_ticks, swap_ticks) = attack_strength_ticker(bot, &hotbar, hotbar_sel);
    let attack_strength = if attack_delay > 0.0 {
        (attack_ticks as f32 / attack_delay).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let item_swap = if attack_delay > 0.0 {
        ((swap_ticks as f32 + 2.0) / attack_delay).clamp(0.0, 1.0)
    } else {
        1.0
    };

    let experience = bot.experience().unwrap_or_default();

    let use_hand = interaction::using_hand().unwrap_or(crate::session::InteractionHand::Main);
    let fov_modifier = tick_fov(
        bot,
        &reads,
        hotbar
            .get(use_hand.hotbar_index(hotbar_sel))
            .map_or("", |stack| stack.item),
        local_anim.use_ticks(),
    );

    Some(TickSnapshot {
        pos,
        other_positions,
        local_anim,
        #[cfg(feature = "skins")]
        local_skin,
        entity_anims,
        menu_slots,
        hotbar,
        armor,
        head,
        armor_stacks,
        carried,
        container_id,
        container_kind,
        container_title,
        jukebox_discs,
        hotbar_sel,
        health,
        dead,
        death_score,
        food,
        saturation,
        air_supply,
        health_display,
        active_effects,
        gamemode,
        previous_gamemode,
        crouching,
        fall_flying,
        swimming,
        sleeping,
        bed_orientation,
        camera_distance,
        local_body,
        in_portal: inside_nether_portal(bot, pos, &local_body),
        attack_strength,
        attack_delay,
        item_swap,
        fov_modifier,
        xp_progress: experience.progress,
        xp_level: experience.level,
        border: bot
            .component::<azalea::world::WorldBorder>()
            .map(|b| *b)
            .unwrap_or_default(),
        spectate,
    })
}

fn resolve_spectate(
    shared: &SharedMutex,
    id: i32,
    players: &mut Vec<crate::session::OtherPlayerInfo>,
    camera_anim: Option<crate::entities::feed::EntityAnim>,
    first_person: bool,
) -> Option<crate::session::Spectate> {
    use crate::session::{Spectate, SpectateTarget};

    let vehicle = crate::client::tracking::passengers()
        .lock()
        .unwrap()
        .iter()
        .find(|(_, riders)| riders.contains(&id))
        .map(|(vehicle, _)| *vehicle);
    let camera_distance = {
        let map = crate::client::tracking::attributes().lock().unwrap();
        EntityAttributes::of(&map, id).camera_distance(vehicle.and_then(|v| map.get(&v)))
    };

    if let Some(i) = players.iter().position(|p| p.id == id) {
        let info = &players[i];
        let anim = info.anim.clone();
        let eye_height = info.body.eye_height;
        if first_person && !anim.sample(1.0).sleeping {
            players.remove(i);
        }
        return Some(Spectate {
            id,
            target: SpectateTarget::Player(Box::new(anim)),
            eye_height,
            camera_distance,
            frozen: false,
        });
    }
    if let Some(anim) = camera_anim {
        return Some(Spectate {
            id,
            eye_height: anim.eye_height(),
            target: SpectateTarget::Entity(Box::new(anim)),
            camera_distance,
            frozen: false,
        });
    }
    let s = shared.lock().unwrap();
    let last = s.session.spectate.as_ref().filter(|v| v.id == id)?;
    Some(Spectate {
        frozen: true,
        ..last.clone()
    })
}

const FLYING_FOV_MODIFIER: f32 = 1.1;

const BOW_DRAW_TICKS: f32 = 20.0;
const BOW_FOV_PULL: f32 = 0.15;

const SCOPING_FOV_MODIFIER: f32 = 0.1;

const FOV_SMOOTHING: f32 = 0.5;
const FOV_MODIFIER_MIN: f32 = 0.1;
const FOV_MODIFIER_MAX: f32 = 1.5;

fn fov_target(
    bot: &Client,
    main_hand: &str,
    use_ticks: u32,
    first_person: bool,
    effect_scale: f32,
) -> f32 {
    use crate::renderer::anim::{UseAnimation, use_animation};

    let mut modifier = 1.0;

    let abilities = bot.component::<azalea::entity::PlayerAbilities>();
    if abilities.as_ref().is_ok_and(|a| a.flying) {
        modifier *= FLYING_FOV_MODIFIER;
    }

    let walking_speed = abilities.map_or(0.0, |a| a.walking_speed);
    if walking_speed != 0.0
        && let Ok(attributes) = bot.component::<azalea::entity::Attributes>()
    {
        let speed = attributes.movement_speed.calculate() as f32;
        modifier *= (speed / walking_speed + 1.0) / 2.0;
    }

    if interaction::is_using_item() {
        match use_animation(main_hand) {
            UseAnimation::Bow => {
                let draw = (use_ticks as f32 / BOW_DRAW_TICKS).min(1.0);
                modifier *= 1.0 - draw * draw * BOW_FOV_PULL;
            }
            UseAnimation::Spyglass if first_person => return SCOPING_FOV_MODIFIER,
            _ => {}
        }
    }

    1.0 + (modifier - 1.0) * effect_scale
}

fn tick_fov(bot: &Client, reads: &TickReads, main_hand: &str, use_ticks: u32) -> f32 {
    let (previous, effect_scale, first_person) =
        (reads.fov_previous, reads.fov_effects, reads.first_person);
    let target = fov_target(bot, main_hand, use_ticks, first_person, effect_scale);
    (previous + (target - previous) * FOV_SMOOTHING).clamp(FOV_MODIFIER_MIN, FOV_MODIFIER_MAX)
}

const DEFAULT_ATTACK_DELAY: f32 = 5.0;

fn attack_strength_ticker(bot: &Client, hotbar: &[SlotStack], hotbar_sel: u8) -> (u32, u32) {
    use azalea::attack::TicksSinceLastAttack;

    let held = hotbar
        .get(hotbar_sel as usize)
        .map(|s| s.item)
        .unwrap_or("");
    let since_attack = bot
        .component::<TicksSinceLastAttack>()
        .map(|t| t.0)
        .unwrap_or(u32::MAX);

    let mut ticker = TICKER
        .get_or_init(|| std::sync::Mutex::new(Ticker::default()))
        .lock()
        .unwrap();
    ticker.ticks = ticker.ticks.saturating_add(1).min(since_attack);
    ticker.swap = ticker.swap.saturating_add(1).min(since_attack);
    if ticker.main_hand != held {
        ticker.main_hand = held;
        ticker.ticks = 0;
        ticker.swap = 0;
    }
    if ATTACK_TICKER_RESET.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ticker.ticks = 0;
        ticker.swap = 0;
    }
    if ATTACK_ONLY_RESET.swap(false, std::sync::atomic::Ordering::Relaxed) {
        ticker.ticks = 0;
    }
    (ticker.ticks, ticker.swap)
}

fn take_server_look(bot: &Client) -> Option<(f32, f32)> {
    use azalea::movement::ServerSetLook;

    if !bot.component::<ServerSetLook>().is_ok() {
        return None;
    }
    let look = bot
        .component::<azalea::entity::LookDirection>()
        .ok()
        .map(|l| {
            crate::modules::sent::Look {
                yaw: l.y_rot(),
                pitch: l.x_rot(),
            }
            .camera()
        });
    bot.ecs
        .write()
        .entity_mut(bot.entity)
        .remove::<ServerSetLook>();
    look
}

static ATTACK_TICKER_RESET: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn request_attack_ticker_reset() {
    ATTACK_TICKER_RESET.store(true, std::sync::atomic::Ordering::Relaxed);
}

static ATTACK_ONLY_RESET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn request_attack_strength_only_reset() {
    ATTACK_ONLY_RESET.store(true, std::sync::atomic::Ordering::Relaxed);
}

static MOVEMENT_WRITE_REPORTED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn reset_movement_warning() {
    MOVEMENT_WRITE_REPORTED.store(false, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Default)]
struct Ticker {
    ticks: u32,
    swap: u32,
    main_hand: &'static str,
}
static TICKER: std::sync::OnceLock<std::sync::Mutex<Ticker>> = std::sync::OnceLock::new();

pub(crate) fn reset_session_locals(blocking: bool) {
    let ticker = TICKER.get_or_init(Default::default);
    let ticker = if blocking {
        ticker.lock().ok()
    } else {
        ticker.try_lock().ok()
    };
    if let Some(mut ticker) = ticker {
        *ticker = Ticker::default();
    }
    crate::items::tips::publish(None);
    TIP_TICKS.store(u64::MAX, std::sync::atomic::Ordering::Relaxed);
    #[cfg(feature = "audio")]
    crate::play::player_sounds::reset(blocking);
}

static TIP_TICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
static TIP_PRINT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn publish_tip_registries(registries: &azalea_core::registry_holder::RegistryHolder, ticks: u64) {
    use std::sync::atomic::Ordering;
    let entries: usize = registries
        .extra
        .values()
        .map(|r| r.map.len())
        .sum::<usize>()
        + registries.enchantment.map.len()
        + registries.dimension_type.map.len();
    let print = ((registries.extra.len() as u64) << 32) | entries as u64;
    let last_ticks = TIP_TICKS.swap(ticks, Ordering::Relaxed);
    let last_print = TIP_PRINT.swap(print, Ordering::Relaxed);
    if ticks < last_ticks || print != last_print {
        crate::items::tips::publish(Some(Arc::new(registries.clone())));
    }
}

fn note_movement_write(what: &str, e: impl std::fmt::Display) {
    if MOVEMENT_WRITE_REPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    crate::log_warn!(
        "net",
        "{what} could not be applied to the local player: {e}. Movement input is no longer \
         reaching the world; this is reported once per connection."
    );
}

fn trace_menu_change(
    old: &[SlotStack],
    new: &[SlotStack],
    old_carried: &SlotStack,
    new_carried: &SlotStack,
    applied_clicks: usize,
) {
    if !azalea::inventory::trace_enabled() {
        return;
    }
    let describe = |s: &SlotStack| {
        if s.is_empty() {
            "empty".to_string()
        } else {
            format!("{}x{}", s.item, s.count)
        }
    };
    if old_carried.item != new_carried.item || old_carried.count != new_carried.count {
        azalea::inventory::trace(format_args!(
            "[inv/pub] cursor: {} -> {} (applied {applied_clicks} click(s) this tick)",
            describe(old_carried),
            describe(new_carried)
        ));
    }
    for (i, (a, b)) in old.iter().zip(new).enumerate() {
        if a.item != b.item || a.count != b.count {
            azalea::inventory::trace(format_args!(
                "[inv/pub] slot {i}: {} -> {} (applied {applied_clicks} click(s) this tick)",
                describe(a),
                describe(b)
            ));
        }
    }
}

fn apply_local_trades(session: &mut crate::session::SessionState, actions: &[InvAction]) {
    if actions.is_empty() {
        return;
    }
    if session.container_kind != ContainerKind::Merchant {
        trace_trade("actions queued, but no merchant menu is open");
        return;
    }
    for action in actions {
        let InvAction::Click(op) = action else {
            continue;
        };
        if !crate::gui::slots::takes_slot(op, 2) {
            trace_trade("click did not take the result slot");
            continue;
        }
        let index = {
            let Some([buy_a, buy_b, result]) = session.menu_slots.get(..3) else {
                trace_trade("no payment slots published yet");
                return;
            };
            if result.is_empty() {
                trace_trade("result slot empty at click time");
                return;
            }
            let Some(offers) =
                crate::session::MerchantOffers::for_window(&session.merchant, session.container_id)
            else {
                trace_trade("no offers for this window");
                return;
            };
            let found = offers.active_offer(buy_a, buy_b, session.merchant_hint);
            match found {
                Some(_) => trace_trade("took a trade"),
                None => trace_trade("payment slots match no offer"),
            }
            found
        };
        if let Some(i) = index
            && let Some(offers) = session.merchant.as_mut()
        {
            let offers = Arc::make_mut(offers);
            if matches!(
                op,
                azalea_inventory::operations::ClickOperation::QuickMove(_)
            ) {
                let n = offers.quick_move_trades(&session.menu_slots, session.merchant_hint);
                trace_trade(&format!("shift-click took {n} trades"));
            } else {
                offers.notify_trade(i);
            }
        }
    }
}

fn trace_trade(what: &str) {
    azalea::inventory::trace(format_args!("[trade] {what}"));
}

fn block_distance_sqr(pos: AzBlockPos, point: [f64; 3]) -> f64 {
    let axis = |min: i32, p: f64| {
        let min = min as f64;
        (min - p).max(p - (min + 1.0)).max(0.0)
    };
    let (dx, dy, dz) = (
        axis(pos.x, point[0]),
        axis(pos.y, point[1]),
        axis(pos.z, point[2]),
    );
    dx * dx + dy * dy + dz * dz
}

pub(crate) fn handle_tick(bot: &Client, shared: &SharedMutex) {
    let _ticking = crate::diag::TickGuard::new();

    #[cfg(eagler_skins)]
    for data in crate::eagler::skins::take_outbox() {
        bot.write_packet(
            azalea_protocol::packets::game::s_custom_payload::ServerboundCustomPayload {
                identifier: crate::eagler::skins::V4_CHANNEL.into(),
                data: data.into(),
            },
        );
    }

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
    let closing = inv_actions.iter().any(|a| matches!(a, InvAction::Close));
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
    #[cfg(feature = "ui_utils")]
    crate::modules::ui_utils::tick(bot, shared);
    #[cfg(all(feature = "click_gui", not(feature = "ui_utils")))]
    crate::modules::ui_utils::tick(shared);

    let world_tick = crate::client::tick_rate::WorldTick::of(bot);
    let Some(snapshot) = read_tick_snapshot(bot, shared, &world_tick) else {
        return;
    };
    let TickSnapshot {
        pos,
        other_positions,
        local_anim,
        #[cfg(feature = "skins")]
        local_skin,
        entity_anims,
        menu_slots,
        hotbar,
        armor,
        head,
        armor_stacks,
        carried,
        container_id,
        container_kind,
        container_title,
        jukebox_discs,
        hotbar_sel,
        health,
        dead,
        death_score,
        food,
        saturation,
        air_supply,
        health_display,
        active_effects,
        gamemode,
        previous_gamemode,
        crouching,
        fall_flying,
        swimming,
        sleeping,
        bed_orientation,
        camera_distance,
        local_body,
        in_portal,
        attack_strength,
        attack_delay,
        item_swap,
        fov_modifier,
        xp_progress,
        xp_level,
        border,
        spectate,
    } = snapshot;

    let env_eye = match &spectate {
        Some(view) => {
            let feet = view.frame(1.0).feet;
            [feet[0], feet[1] + view.eye_height as f64, feet[2]]
        }
        None => [pos.x, pos.y + local_body.eye_height as f64, pos.z],
    };
    let env = crate::client::envprobe::sample(bot, env_eye);

    let _old_others;
    let _old_entities;
    let _old_spectate;
    let mut _old_menu = None;
    let mut _old_hotbar = None;
    let mut _old_armor = None;
    let mut _old_effects = None;
    let (
        (flags, hand_keys),
        auto_jump_enabled,
        yaw,
        pitch,
        hotbar_target,
        spectator_teleport_target,
        drops,
        sign_update,
        command_block_update,
        game_master_send,
        command_block_pos,
        command_minecart,
        sign_edit_open_pos,
        edit_book,
        seen_advancements,
        outgoing_chat,
        signing_state,
        swap_hands,
    ) = {
        let mut s = shared.lock().unwrap();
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
        _old_others = std::mem::replace(&mut s.session.other_players, other_positions);
        s.session.local_anim = local_anim;
        #[cfg(feature = "skins")]
        {
            s.session.local_skin = local_skin;
        }
        s.session.fov.prev = s.session.fov.cur;
        s.session.fov.cur = fov_modifier;
        _old_entities = std::mem::replace(&mut s.session.entities, entity_anims);
        s.session.status = None;
        let click_in_flight = !s.session.inv_actions.is_empty();
        let horse_open = s
            .session
            .horse
            .as_ref()
            .is_some_and(|h| !h.slots.is_empty());
        if !menu_slots.is_empty() && !click_in_flight && !horse_open {
            trace_menu_change(
                &s.session.menu_slots,
                &menu_slots,
                &s.session.carried,
                &carried,
                applied_clicks,
            );
            _old_menu = Some(std::mem::replace(&mut s.session.menu_slots, menu_slots));
        }
        if !hotbar.is_empty() && !click_in_flight {
            _old_hotbar = Some(std::mem::replace(&mut s.session.hotbar, hotbar));
        }
        if !click_in_flight {
            s.session.armor = armor;
            s.session.head = head;
            _old_armor = Some(std::mem::replace(&mut s.session.armor_stacks, armor_stacks));
        }
        let queued = if s.session.hotbar_target.is_some() {
            Vec::new()
        } else {
            std::mem::take(&mut s.session.pending_drops)
        };
        let mut drops: Vec<(DropRequest, bool)> = Vec::new();
        if gamemode != Gamemode::Spectator {
            drops.reserve(queued.len());
            let menu_at = 36 + hotbar_sel as usize;
            for drop in queued {
                let held_item = s
                    .session
                    .hotbar
                    .get(hotbar_sel as usize)
                    .filter(|st| st.count != 0)
                    .or_else(|| s.session.menu_slots.get(menu_at))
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
                let held = s
                    .session
                    .hotbar
                    .get(hotbar_sel as usize)
                    .or_else(|| s.session.menu_slots.get(menu_at))
                    .is_some_and(|st| st.count != 0);
                if s.session
                    .menu_slots
                    .get(menu_at)
                    .is_some_and(|st| st.count != 0)
                    && let Some(slot) = Arc::make_mut(&mut s.session.menu_slots).get_mut(menu_at)
                {
                    remove_from(slot);
                }
                if s.session
                    .hotbar
                    .get(hotbar_sel as usize)
                    .is_some_and(|st| st.count != 0)
                    && let Some(slot) =
                        Arc::make_mut(&mut s.session.hotbar).get_mut(hotbar_sel as usize)
                {
                    remove_from(slot);
                }
                drops.push((drop, held));
            }
        }
        if !click_in_flight {
            s.session.carried = carried;
        }
        if container_id != s.session.container_id {
            s.session.container_data = Default::default();
            s.session.merchant_hint = -1;
        }
        s.session.container_id = container_id;
        s.session.container_kind = container_kind;
        if let Some(discs) = &jukebox_discs
            && !click_in_flight
        {
            // A jukebox menu only uses container data[0] (the playing slot,
            // `-1` for none). Publish vanilla's playing-next slot in the
            // otherwise spare data[1], encoded as slot + 1 (0 = no next
            // disc), so the GUI snapshot — which already carries
            // container_data alongside menu_slots — can show the
            // "Playing Next" tooltip line without new plumbing.
            let current = i32::from(s.session.container_data[0]);
            s.session.container_data[1] =
                jukebox_playing_next(discs, current).map_or(0, |i| i as i16 + 1);
        }
        if let Some(horse) = s.session.horse.take() {
            if !horse.slots.is_empty() {
                s.session.container_kind = ContainerKind::Horse(horse.columns);
                s.session.container_id = horse.container_id;
                let changed = horse.state_id != s.session.horse_published_state_id
                    || s.session.menu_slots.len() != horse.slots.len();
                if changed && !click_in_flight {
                    s.session.horse_published_state_id = horse.state_id;
                    s.session.menu_slots = Arc::from(horse.slots.as_slice());
                    let hotbar = Arc::make_mut(&mut s.session.hotbar);
                    for (i, slot) in horse.player_slots().iter().skip(27).take(9).enumerate() {
                        if let Some(dst) = hotbar.get_mut(i) {
                            dst.clone_from(slot);
                        }
                    }
                }
            }
            s.session.horse = Some(horse);
        }
        if container_id != 0 {
            s.session.container_title = container_title;
        }
        let future_xp = match (
            container_kind,
            crate::session::MerchantOffers::for_window(&s.session.merchant, container_id),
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
        s.session.health = if s.session.health_known { health } else { 20.0 };
        if dead && !s.session.dead && !s.session.show_death_screen {
            s.respawn_requested = true;
            s.respawns = s.respawns.wrapping_add(1);
        }
        s.session.dead = dead;
        s.session.death_score = death_score;
        s.session.food = food;
        s.session.saturation = saturation;
        s.session.air_supply = air_supply;
        s.session.health_display = health_display;
        _old_effects = Some(std::mem::replace(
            &mut s.session.active_effects,
            active_effects,
        ));
        s.session.gamemode = gamemode;
        s.session.previous_gamemode = previous_gamemode;
        s.session.crouching = crouching;
        s.session.fall_flying = fall_flying;
        s.session.swimming = swimming;
        s.session.sleeping = sleeping;
        s.session.bed_orientation = bed_orientation;
        s.session.camera_distance = Some(camera_distance);
        s.session.local_body = local_body;
        #[cfg(feature = "audio")]
        if in_portal && s.session.portal_effect.cur == 0.0 {
            crate::play::player_sounds::portal_trigger();
        }
        s.session.portal_effect.tick(in_portal);
        let nausea =
            crate::play::mob_effects::effect_blend_factor(&s.session.active_effects, "nausea", 1.0);
        let portal = s.session.portal_effect.cur;
        s.session.spinning_effect.tick(portal, nausea);
        if world_tick.runs() {
            crate::play::item_pickup::tick(&mut s.session);
        }
        crate::client::hotbar_pop::tick(&mut s.session);
        crate::client::sky_flash::tick(&mut s.session, &world_tick);
        let eye_target = match &spectate {
            Some(view) => view.eye_height,
            None => crate::renderer::systems::session_eye_height(&s.session),
        };
        s.session.camera_eye.tick(eye_target);
        _old_spectate = std::mem::replace(&mut s.session.spectate, spectate);
        s.session.sleep_timer = if sleeping {
            (s.session.sleep_timer + 1).min(100)
        } else if s.session.sleep_timer > 0 {
            let next = s.session.sleep_timer + 1;
            if next >= 110 { 0 } else { next }
        } else {
            0
        };
        s.session.attack_strength = attack_strength;
        s.session.attack_delay = attack_delay;
        s.session.item_swap = item_swap;
        if s.session.xp_seen {
            if xp_progress != s.session.xp_progress {
                s.session.xp_display_tick = crate::client::tracking::client_ticks();
            }
        } else {
            s.session.xp_seen = true;
        }
        if s.session.container_kind == ContainerKind::Anvil {
            s.session.xp_display_tick = crate::client::tracking::client_ticks();
        }
        s.session.xp_progress = xp_progress;
        s.session.xp_level = xp_level;
        s.session.border = border;
        (
            (s.move_keys, s.hand_move_keys),
            crate::modules::hooks::auto_jump(s.session.auto_jump),
            s.camera_yaw,
            s.camera_pitch,
            s.session.hotbar_target.take(),
            s.session.spectator_teleport_target.take(),
            drops,
            s.session.sign_update.take(),
            s.session.command_block_update.take(),
            std::mem::take(&mut s.session.game_master_send),
            s.session.command_block_pos,
            s.session.command_minecart,
            s.session.sign_edit_open_pos,
            s.session.edit_book.take(),
            std::mem::take(&mut s.session.seen_advancements),
            std::mem::take(&mut s.session.outgoing_chat),
            (
                s.chat_signing_allowed || s.session.chat_signing_session,
                s.session.chat_signing_wait,
            ),
            std::mem::take(&mut s.session.swap_hands),
        )
    };

    let riding = crate::play::riding::tick(flags & crate::session::MOVE_JUMP != 0);
    let jump_power = riding.jump_power;
    let server_inventory = crate::play::riding::server_controlled_inventory(bot);
    let open_inventory = {
        let mut s = shared.lock().unwrap();
        s.session.server_controlled_inventory = server_inventory;
        s.session.jump_charge = riding.jump_charge;
        s.session.jump_cooldown = riding.jump_cooldown;
        s.session.hands_busy = riding.hands_busy;
        s.session.vehicle_look = riding.rider_turn.map(|t| crate::session::VehicleLook {
            seq: s.session.vehicle_look.map_or(0, |v| v.seq.wrapping_add(1)),
            turn: -t.delta,
            boat_yaw: -t.boat_yaw - 180.0,
        });
        std::mem::take(&mut s.session.open_inventory_requested) && server_inventory
    };

    if let Some(slot) = hotbar_target {
        bot.set_selected_hotbar_slot(slot);
    }

    if let Some(uuid) = spectator_teleport_target {
        bot.write_packet(ServerboundTeleportToEntity {
            uuid: uuid::Uuid::from_u128(uuid),
        });
    }

    if swap_hands {
        interaction::swap_hands(bot);
    }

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

    if let Some(update) = sign_update {
        bot.write_packet(ServerboundSignUpdate {
            pos: update.pos,
            is_front_text: update.front,
            lines: update.lines,
        });
    }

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
        let eye = [pos.x, pos.y + local_body.eye_height as f64, pos.z];
        if !still_sign || block_distance_sqr(sign_pos, eye) >= range * range {
            let mut s = shared.lock().unwrap();
            if s.session.sign_edit_open_pos == Some(sign_pos) {
                s.session.sign_edit_open_pos = None;
            }
        }
    }

    if let Some(update) = command_block_update {
        use crate::session::CommandBlockUpdate as U;
        match update {
            U::Block {
                pos,
                command,
                mode,
                track_output,
                conditional,
                automatic,
            } => {
                bot.write_packet(ServerboundSetCommandBlock {
                    pos,
                    command,
                    mode,
                    track_output,
                    conditional,
                    automatic,
                });
            }
            U::Minecart {
                id,
                command,
                track_output,
            } => {
                bot.write_packet(ServerboundSetCommandMinecart {
                    entity: id as u32,
                    command,
                    track_output,
                });
            }
        }
    }

    for packet in game_master_send {
        use crate::session::GameMasterPacket as P;
        match packet {
            P::Structure(p) => bot.write_packet(p),
            P::Jigsaw(p) => bot.write_packet(p),
            P::JigsawGenerate(p) => bot.write_packet(p),
            P::Test(p) => bot.write_packet(p),
            P::TestInstance(p) => bot.write_packet(p),
        }
    }

    if let Some(book) = edit_book {
        bot.write_packet(ServerboundEditBook {
            slot: book.slot,
            pages: book.pages,
            title: book.title,
        });
    }

    for tab in seen_advancements {
        bot.write_packet(ServerboundSeenAdvancements {
            action: if tab.is_some() {
                SeenAction::OpenedTab
            } else {
                SeenAction::ClosedScreen
            },
            tab,
        });
    }

    #[cfg(lua_mods)]
    let outgoing_chat = crate::modules::script::chatsend(bot, shared, outgoing_chat);
    let (outgoing_chat, signing) = hold_unsigned(bot, shared, outgoing_chat, signing_state);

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

    let suggestion = {
        let mut s = shared.lock().unwrap();
        s.session.suggestion_request.take()
    };
    if let Some((id, command)) = suggestion {
        bot.write_packet(ServerboundCommandSuggestion { id, command });
    }

    #[cfg(lua_mods)]
    let script_look = crate::modules::script::tick(bot, shared);
    #[cfg(not(lua_mods))]
    let script_look: Option<(f32, f32)> = None;
    let flags = crate::modules::hooks::script_flags(flags);

    let (yaw, pitch) = match take_server_look(bot) {
        Some(look) => {
            let mut s = shared.lock().unwrap();
            (s.camera_yaw, s.camera_pitch) = look;
            s.pending_look = Some(look);
            look
        }
        None => script_look.map_or((yaw, pitch), |(y, p)| {
            crate::modules::sent::Look { yaw: y, pitch: p }.camera()
        }),
    };

    let camera = crate::modules::sent::Look::from_camera(yaw, pitch);
    crate::play::riding::set_fly_input(
        camera.yaw,
        crate::play::riding::Keys {
            up: flags & 1 != 0,
            down: flags & 2 != 0,
            left: flags & 4 != 0,
            right: flags & 8 != 0,
            jump: flags & crate::session::MOVE_JUMP != 0,
            sprint: flags & crate::session::MOVE_SPRINT != 0,
        },
    );
    let (sent_yaw, sent_pitch, flags) =
        crate::modules::hooks::sent_look(bot, shared, camera.yaw, camera.pitch, flags);
    if let Err(e) = bot.set_direction(sent_yaw, sent_pitch) {
        note_movement_write("the look direction", e);
    }
    if crate::modules::pathfinder::drives(bot, hand_keys) {
        let sent = crate::modules::sent::Look {
            yaw: sent_yaw,
            pitch: sent_pitch,
        };
        let keys = crate::modules::pathfinder::steer(bot, shared, camera, sent);
        apply_movement(bot, keys, false);
    } else {
        crate::modules::pathfinder::publish_look(shared, None);
        apply_movement(bot, flags, auto_jump_enabled);
    }

    if let Some(power) = jump_power {
        let id = bot
            .component::<azalea_core::entity_id::MinecraftEntityId>()
            .ok()
            .map(|id| *id);
        if let Some(id) = id {
            bot.write_packet(ServerboundPlayerCommand {
                id,
                action: PlayerCommand::StartRidingJump,
                data: power,
            });
        }
    }
    if open_inventory {
        let id = bot
            .component::<azalea_core::entity_id::MinecraftEntityId>()
            .ok()
            .map(|id| *id);
        if let Some(id) = id {
            bot.write_packet(ServerboundPlayerCommand {
                id,
                action: PlayerCommand::OpenInventory,
                data: 0,
            });
        }
    }
    #[cfg(feature = "click_gui")]
    crate::modules::fake_player::tick(bot, shared);
    interaction::handle_interaction(bot, shared);

    viewwindow::apply_client_information_requests(bot, shared);

    let (
        quit,
        disconnect,
        reload_chunks,
        remesh_chunks,
        leave_bed,
        respawn,
        gamemode,
        request_stats,
    ) = {
        let mut s = shared.lock().unwrap();
        (
            std::mem::take(&mut s.quit_requested),
            std::mem::take(&mut s.disconnect_requested),
            std::mem::take(&mut s.reload_chunks_requested),
            std::mem::take(&mut s.remesh_chunks_requested),
            std::mem::take(&mut s.leave_bed_requested),
            std::mem::take(&mut s.respawn_requested),
            s.session.gamemode_request.take(),
            std::mem::take(&mut s.session.request_stats),
        )
    };

    if quit {
        bot.disconnect();
    }

    if disconnect {
        bot.disconnect();
    }

    if reload_chunks || crate::client::mesh_worker::take_died() {
        worldsync::reload_all_chunks(bot, shared);
    } else if remesh_chunks {
        worldsync::remesh_all_chunks(bot);
    }

    if leave_bed {
        let id = bot
            .component::<azalea_core::entity_id::MinecraftEntityId>()
            .ok()
            .map(|id| *id);
        if let Some(id) = id {
            bot.write_packet(ServerboundPlayerCommand {
                id,
                action: PlayerCommand::StopSleeping,
                data: 0,
            });
        }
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

fn send_world_options_requests(bot: &Client, shared: &SharedMutex) {
    use azalea_protocol::packets::game::{
        s_change_difficulty::ServerboundChangeDifficulty,
        s_lock_difficulty::ServerboundLockDifficulty,
        s_set_game_rule::{GameRuleEntry, ServerboundSetGameRule},
    };

    let (difficulty, lock, request_rules, set_rules) = {
        let mut s = shared.lock().unwrap();
        (
            s.session.difficulty_request.take(),
            std::mem::take(&mut s.session.lock_difficulty_request),
            std::mem::take(&mut s.session.request_gamerule_values),
            std::mem::take(&mut s.session.set_game_rules),
        )
    };
    if let Some(id) = difficulty {
        bot.write_packet(ServerboundChangeDifficulty {
            difficulty: azalea_core::difficulty::Difficulty::by_id(id),
        });
    }
    if lock {
        bot.write_packet(ServerboundLockDifficulty { locked: true });
    }
    if request_rules {
        bot.write_packet(ServerboundClientCommand {
            action: ClientCommand::RequestGameruleValues,
        });
    }
    if !set_rules.is_empty() {
        let entries = set_rules
            .into_iter()
            .map(|(id, value)| GameRuleEntry {
                key: azalea_registry::identifier::Identifier::new(format!("minecraft:{id}")),
                value,
            })
            .collect();
        bot.write_packet(ServerboundSetGameRule { entries });
    }
}

fn hold_unsigned(
    bot: &Client,
    shared: &SharedMutex,
    outgoing: Vec<String>,
    (signing, waited): (bool, u32),
) -> (Vec<String>, bool) {
    const SIGNING_WAIT_TICKS: u32 = 60;
    const UNAVAILABLE: crate::lang::Key = crate::lang::Key::of("client.chat.signing_unavailable");

    if outgoing.is_empty() || !signing {
        return (outgoing, signing);
    }
    if !chat_sign::capable(bot) {
        return (outgoing, false);
    }
    if chat_sign::ready(bot) {
        if waited != 0 {
            shared.lock().unwrap().session.chat_signing_wait = 0;
        }
        return (outgoing, true);
    }

    let mut s = shared.lock().unwrap();
    s.session.chat_signing_wait = waited + 1;
    if s.session.chat_signing_wait > SIGNING_WAIT_TICKS {
        s.session.chat_signing_wait = 0;
        s.session.chat_send_error = Some(UNAVAILABLE.get().to_string());
        return (outgoing, false);
    }
    let mut queue = outgoing;
    queue.append(&mut s.session.outgoing_chat);
    s.session.outgoing_chat = queue;
    (Vec::new(), signing)
}

fn collect_other_players(bot: &Client) -> (Vec<OtherPlayerInfo>, HashSet<i32>) {
    use azalea::entity::Pose;
    use azalea::entity::metadata;

    let heads = head_yaws().lock().unwrap();
    let equip = equipment().lock().unwrap();
    let mut anims = anim_states().lock().unwrap();
    let attributes = crate::client::tracking::attributes().lock().unwrap();
    let viewer = crate::client::bot::username();
    let avatar_metadata_trusted = avatar_metadata_trusted();
    let riders: HashSet<i32> = crate::client::tracking::passengers()
        .lock()
        .unwrap()
        .values()
        .flatten()
        .copied()
        .collect();

    let players = bot.nearby_players().unwrap_or_default();
    let mut out = Vec::with_capacity(players.len());
    let mut seen: HashSet<i32> = HashSet::new();
    seen.insert(LOCAL_ANIM_ID);

    crate::client::tablist::with_lookup(|tab| {
        for eref in players.iter() {
            let Some(p) = eref.get_component::<azalea::entity::Position>() else {
                continue;
            };
            let Some(id) = eref.get_component::<azalea_core::entity_id::MinecraftEntityId>() else {
                continue;
            };
            let id = id.0;
            seen.insert(id);

            let (y_rot, pitch) = eref
                .get_component::<azalea::entity::LookDirection>()
                .map(|l| (l.y_rot(), l.x_rot()))
                .unwrap_or((0.0, 0.0));
            let pose = eref.get_component::<Pose>().map(|p| *p).unwrap_or_default();

            let empty = crate::client::tracking::Equipment::default();
            let worn = equip.get(&id).unwrap_or(&empty);
            let health = eref.get_component::<metadata::Health>().map(|c| c.0);
            let input = AnimInput {
                pos: [p.x, p.y, p.z],
                pitch,
                head_yaw: heads.get(&id).copied().unwrap_or(y_rot),
                y_rot,
                interpolated: true,
                main_hand: worn.main_hand.clone(),
                off_hand: worn.off_hand.clone(),
                armor: crate::renderer::Armor {
                    items: [worn.helmet(), worn.chestplate, worn.leggings, worn.boots],
                    foil: worn.armor_foil,
                    trim: worn.armor_trim,
                },
                head: worn.head.clone(),
                using_offhand: flag::<metadata::AbstractLivingUsingOffhand>(eref),
                #[cfg(feature = "skins")]
                on_ground: eref
                    .get_component::<azalea::entity::Physics>()
                    .is_some_and(|p| p.on_ground()),
                crouching: pose == Pose::Crouching
                    || flag::<metadata::AbstractEntityShiftKeyDown>(eref),
                sprinting: flag::<metadata::Sprinting>(eref),
                fall_flying: flag::<metadata::FallFlying>(eref),
                visually_swimming: pose == Pose::Swimming,
                spin_attack: flag::<metadata::AutoSpinAttack>(eref),
                sleeping: pose == Pose::Sleeping,
                bed_orientation: eref
                    .get_component::<metadata::SleepingPos>()
                    .and_then(|c| c.0)
                    .and_then(|pos| bed_orientation_at(bot, pos)),
                using_item: flag::<metadata::AbstractLivingUsingItem>(eref),
                passenger: riders.contains(&id),
                main_arm_left: avatar_metadata_trusted
                    && eref
                        .get_component::<metadata::PlayerMainHand>()
                        .is_some_and(|c| c.0 == azalea::entity::HumanoidArm::Left),
                health: health.unwrap_or(20.0),
                layers: avatar_layers(
                    eref,
                    id,
                    if avatar_metadata_trusted {
                        eref.get_component::<metadata::PlayerModeCustomisation>()
                            .map_or(ALL_MODEL_PARTS, |c| c.0)
                    } else {
                        ALL_MODEL_PARTS
                    },
                    avatar_metadata_trusted,
                ),
            };

            let discrete = input.crouching;
            let anim = anims.entry(id).or_default();
            anim.tick(input);

            let profile = eref.get_component::<azalea::player::GameProfileComponent>();
            let username = profile
                .as_ref()
                .map(|g| g.0.name.clone())
                .unwrap_or_else(|| "Player".to_string());
            let tag = tab.name_tag(&username, &viewer);
            let gamemode = profile
                .as_ref()
                .and_then(|g| tab.gamemode(g.0.uuid.as_u128()));
            let attrs = EntityAttributes::of(&attributes, id);
            let body = player_body(
                eref,
                pose,
                attrs.scale(),
                gamemode == Some(Gamemode::Spectator),
                || tab.sees_friendly_invisible(&username, &viewer),
                || tab.team_color(&username),
            );
            out.push(OtherPlayerInfo {
                id,
                uuid: profile.as_ref().map_or(0, |g| g.0.uuid.as_u128()),
                username,
                name_tag: tag.name.into(),
                below_name: if tag.below.is_empty() {
                    Arc::default()
                } else {
                    tag.below.into()
                },
                hidden_by_team: tag.hidden_by_team,
                health,
                max_health: attrs.max_health(),
                body,
                gamemode,
                #[cfg(feature = "skins")]
                skin: {
                    let (refs, default_index) = profile
                        .as_ref()
                        .map(|g| tab.skin(g.0.uuid.as_u128()))
                        .unwrap_or_default();
                    crate::client::skins::SkinState {
                        refs,
                        default_index,
                        parts: if avatar_metadata_trusted {
                            eref.get_component::<metadata::PlayerModeCustomisation>()
                                .map(|c| c.0)
                                .unwrap_or(crate::client::skins::ALL_PARTS)
                        } else {
                            crate::client::skins::ALL_PARTS
                        },
                    }
                },
                discrete,
                name_tag_distance: attrs
                    .value_or_default(azalea_registry::builtin::Attribute::NameTagDistance)
                    as f32,
                below_name_distance: attrs
                    .value_or_default(azalea_registry::builtin::Attribute::BelowNameDistance)
                    as f32,
                armor: equip.get(&id).map(|e| e.armor.clone()),
                hands: equip.get(&id).map(|e| e.hands.clone()),
                anim: anim.clone(),
                cart_ride: None,
            });
        }
    });

    anims.retain(|id, _| seen.contains(id));

    (out, seen)
}

fn tick_local_anim(
    bot: &Client,
    shared: &SharedMutex,
    pos: azalea::Vec3,
) -> (HumanoidAnim, TickReads) {
    use azalea::entity::Pose;
    use azalea::entity::metadata;

    let (yaw, camera_pitch, sprinting, main_hand, off_hand, armor, head, prefs, reads) = {
        let s = shared.lock().unwrap();
        let hand = |i: usize| {
            s.session
                .hotbar
                .get(i)
                .map(|st| renderer::HeldItem {
                    id: st.item,
                    charged: st.charged,
                    count: st.count,
                    tint: st.extra.potion.as_ref().map(|c| c.color()),
                    map_id: st.map_id,
                    layers: st.extra.banner_layers.clone(),
                    glint: st.glint,
                    death_protection: st.death_protection,
                    kinetic: st.kinetic,
                    rocket: st.rocket,
                    profile_skin: None,
                    trim: st.trim,
                    block_state: st.block_state,
                    has_lodestone: st.has_lodestone,
                    lodestone: st.lodestone,
                    broken: false,
                    use_duration: 0,
                    quick_charge: 0,
                })
                .unwrap_or_default()
        };
        (
            s.camera_yaw,
            s.camera_pitch,
            s.move_flags & crate::session::MOVE_SPRINT != 0,
            hand(s.session.hotbar_selected.min(8) as usize),
            hand(9),
            s.session.armor,
            s.session.head.clone(),
            s.skin_prefs,
            TickReads {
                #[cfg(feature = "skins")]
                skin_parts: s.skin_prefs.skin_parts,
                advanced_tooltips: s.session.advanced_tooltips,
                fov_previous: s.session.fov.cur,
                fov_effects: s.session.fov.effects,
                first_person: s.session.fov.first_person,
            },
        )
    };
    let (mut main_hand, mut off_hand) = (main_hand, off_hand);
    if let Ok(inventory) = bot.component::<azalea::entity::inventory::Inventory>() {
        for (held, hand) in [
            (&mut main_hand, crate::session::InteractionHand::Main),
            (&mut off_hand, crate::session::InteractionHand::Off),
        ] {
            if let Some(stack) = inventory.get_equipment(hand.equipment()) {
                (held.broken, held.use_duration, held.quick_charge) = stack_state(stack);
            }
        }
    }
    let pose = bot.component::<Pose>().ok().map(|p| *p).unwrap_or_default();
    let local_sleeping_pos = bot
        .component::<metadata::SleepingPos>()
        .ok()
        .and_then(|c| c.0);
    let head_yaw = -yaw - 180.0;
    let using = interaction::using_hand();
    let input = AnimInput {
        pos: [pos.x, pos.y, pos.z],
        pitch: -camera_pitch,
        head_yaw,
        y_rot: head_yaw,
        interpolated: false,
        main_hand,
        off_hand,
        armor,
        head,
        using_offhand: using == Some(crate::session::InteractionHand::Off),
        main_arm_left: prefs.main_hand_left,
        crouching: pose == Pose::Crouching,
        sprinting,
        fall_flying: flag::<metadata::FallFlying>(bot),
        visually_swimming: pose == Pose::Swimming,
        spin_attack: flag::<metadata::AutoSpinAttack>(bot),
        sleeping: local_sleeping_pos.is_some(),
        bed_orientation: local_sleeping_pos.and_then(|pos| bed_orientation_at(bot, pos)),
        using_item: using.is_some(),
        passenger: crate::client::tracking::local_vehicle_id().is_some(),
        #[cfg(feature = "skins")]
        on_ground: bot
            .component::<azalea::entity::Physics>()
            .is_ok_and(|p| p.on_ground()),
        health: bot.health().unwrap_or(20.0),
        layers: avatar_layers(
            bot,
            crate::client::tracking::local_entity_id(),
            {
                #[cfg(feature = "skins")]
                let parts = prefs.skin_parts;
                #[cfg(not(feature = "skins"))]
                let parts = ALL_MODEL_PARTS;
                parts
            },
            avatar_metadata_trusted(),
        ),
    };
    let swing_effect = bot
        .component::<azalea::entity::ActiveEffects>()
        .map(|e| crate::play::mob_effects::swing_adjust(&e))
        .unwrap_or_default();
    let boat_yaw = crate::play::riding::boat_yaw();
    let mut anims = anim_states().lock().unwrap();
    let anim = anims.entry(LOCAL_ANIM_ID).or_default();
    anim.set_swing_effect(swing_effect);
    anim.tick(input);
    if let Some(boat_yaw) = boat_yaw {
        anim.turn_in_boat(boat_yaw);
    }
    (anim.clone(), reads)
}

struct TickReads {
    #[cfg(feature = "skins")]
    skin_parts: u8,
    advanced_tooltips: bool,
    fov_previous: f32,
    fov_effects: f32,
    first_person: bool,
}

const ALL_MODEL_PARTS: u8 = 0x7F;

const CAPE_PART: u8 = 1 << 0;

fn avatar_layers(
    entity: &impl Components,
    id: i32,
    parts: u8,
    trusted: bool,
) -> crate::renderer::anim::AvatarLayers {
    use azalea::entity::metadata;
    let (extra_ears, upside_down_name) = entity
        .read(|g: &azalea::player::GameProfileComponent| {
            (
                g.0.name == "deadmau5",
                crate::client::tablist::is_upside_down_name(&g.0.name),
            )
        })
        .unwrap_or_default();
    let count = |n: Option<i32>| n.map_or(0, |n| n.max(0) as u32);
    let parrot = |v: Option<Option<u32>>| if trusted { v.flatten() } else { None };
    crate::renderer::anim::AvatarLayers {
        id,
        arrows: count(entity.read(|c: &metadata::ArrowCount| c.0)),
        stingers: count(entity.read(|c: &metadata::StingerCount| c.0)),
        parrots: [
            parrot(entity.read(|c: &metadata::ShoulderParrotLeft| c.0.0)),
            parrot(entity.read(|c: &metadata::ShoulderParrotRight| c.0.0)),
        ],
        extra_ears,
        upside_down: parts & CAPE_PART != 0 && upside_down_name,
    }
}

fn avatar_metadata_trusted() -> bool {
    #[cfg(feature = "multiversion")]
    {
        crate::protocol::entity_metadata_is_native()
    }
    #[cfg(not(feature = "multiversion"))]
    {
        true
    }
}

#[cfg(feature = "skins")]
fn local_skin(bot: &Client, parts: u8) -> crate::client::skins::SkinState {
    #[cfg(eagler_skins)]
    if let Some((refs, default_index)) = crate::gui::skinpick::worn() {
        return crate::client::skins::SkinState {
            refs,
            default_index,
            parts,
        };
    }
    let uuid = bot
        .component::<azalea::player::GameProfileComponent>()
        .map(|g| g.0.uuid.as_u128())
        .unwrap_or_default();

    let (refs, default_index) = crate::client::tablist::with_lookup(|tab| tab.skin(uuid));
    crate::client::skins::SkinState {
        refs,
        default_index,
        parts,
    }
}

pub(crate) fn swing_local_player(
    off_hand: bool,
    animation: crate::entities::living::SwingAnimation,
    shared: &SharedMutex,
) -> bool {
    let left_arm = shared.lock().unwrap().skin_prefs.main_hand_left != off_hand;
    let (started, snapshot) = {
        let mut anims = anim_states().lock().unwrap();
        let anim = anims.entry(LOCAL_ANIM_ID).or_default();
        let started = anim.swing_left_arm(left_arm, animation);
        (started, anim.clone())
    };
    shared.lock().unwrap().session.local_anim = snapshot;
    started
}

fn stack_state(stack: &ItemStack) -> (bool, i32, u8) {
    let ItemStack::Present(data) = stack else {
        return (false, 0, 0);
    };
    (
        crate::play::elytra::next_damage_will_break(stack),
        interaction::use_duration(data),
        crate::items::kinetic::quick_charge(data),
    )
}

pub(crate) fn held_item(stack: &ItemStack) -> renderer::HeldItem {
    use azalea_inventory::components as comp;
    let ItemStack::Present(data) = stack else {
        return renderer::HeldItem::default();
    };
    let id = data.kind.to_str().trim_start_matches("minecraft:");
    let (has_lodestone, lodestone) = crate::items::dispatch::lodestone_of(data);
    let (broken, use_duration, quick_charge) = stack_state(stack);
    renderer::HeldItem {
        broken,
        use_duration,
        quick_charge,
        trim: crate::items::dispatch::trim_of(data),
        block_state: crate::items::dispatch::block_state_of(data),
        has_lodestone,
        lodestone,
        tint: potion_contents(data).map(|c| c.color()),
        id,
        charged: data
            .get_component::<comp::ChargedProjectiles>()
            .is_some_and(|c| !c.items.is_empty()),
        count: data.count.clamp(0, u8::MAX as i32) as u8,
        map_id: data.get_component::<comp::MapId>().map(|m| m.id),
        layers: None,
        glint: crate::items::glint::has_foil(data),
        death_protection: crate::play::inventory_bridge::death_protection(data),
        kinetic: crate::items::kinetic::kinetic(data),
        rocket: crate::play::inventory_bridge::charged_rocket(data),
        #[cfg(feature = "skins")]
        profile_skin: data
            .get_component::<comp::Profile>()
            .and_then(|p| crate::client::skins::profile_skin(&p)),
        #[cfg(not(feature = "skins"))]
        profile_skin: None,
    }
}

pub(crate) fn held_item_patterned(
    stack: &ItemStack,
    registries: Option<&azalea_core::registry_holder::RegistryHolder>,
) -> renderer::HeldItem {
    let mut item = held_item(stack);
    item.layers = stack
        .as_present()
        .and_then(|d| crate::play::inventory_bridge::banner_layers(d, registries));
    item
}

pub(crate) fn item_id(stack: &ItemStack) -> Option<&'static str> {
    let ItemStack::Present(data) = stack else {
        return None;
    };
    Some(data.kind.to_str().trim_start_matches("minecraft:"))
}

fn health_display(
    bot: &Client,
    active_effects: &[crate::play::mob_effects::MobEffectInstance],
    armor: u8,
    max_health: f32,
    vehicle_max: Option<f32>,
) -> crate::session::HealthDisplay {
    use crate::session::{HealthDisplay, HeartKind};
    use azalea::entity::metadata;
    use azalea_core::entity_id::MinecraftEntityId;

    let has = |id: &str| crate::play::mob_effects::has(active_effects, id);
    let ticks_frozen = bot
        .component::<metadata::TicksFrozen>()
        .map(|t| t.0)
        .unwrap_or(0);
    let kind = if has("poison") {
        HeartKind::Poisoned
    } else if has("wither") {
        HeartKind::Withered
    } else if ticks_frozen >= crate::play::entity_feed::TICKS_REQUIRED_TO_FREEZE {
        HeartKind::Frozen
    } else {
        HeartKind::Normal
    };

    let vehicle = crate::client::tracking::local_vehicle_id().and_then(|vehicle_id| {
        let ecs = bot.ecs.read();
        let entity = ecs
            .get::<azalea::entity::indexing::EntityIdIndex>(bot.entity)
            .and_then(|index| index.get_by_minecraft_entity(MinecraftEntityId(vehicle_id)));
        let health = entity.and_then(|e| ecs.get::<metadata::Health>(e).map(|h| h.0))?;
        let max = vehicle_max.unwrap_or(health);
        Some((health, max))
    });

    HealthDisplay {
        max_health,
        absorption: bot
            .component::<metadata::PlayerAbsorption>()
            .map(|a| a.0)
            .unwrap_or(0.0),
        armor,
        kind,
        regenerating: has("regeneration"),
        hunger_effect: has("hunger"),
        ticks_frozen,
        vehicle,
    }
}

fn inside_nether_portal(
    bot: &Client,
    pos: azalea::Vec3,
    body: &crate::session::PlayerBody,
) -> bool {
    use azalea::block::BlockTrait;
    const SHRINK: f64 = 1.0E-5;
    let Ok(world) = bot.world() else {
        return false;
    };
    let world = world.read();
    let half = body.bounding_box[0] as f64 / 2.0 - SHRINK;
    let height = body.bounding_box[1] as f64 - SHRINK;
    let min = [pos.x - half, pos.y + SHRINK, pos.z - half].map(|c| c.floor() as i32);
    let max = [pos.x + half, pos.y + height, pos.z + half].map(|c| c.floor() as i32);
    (min[0]..=max[0]).any(|x| {
        (min[1]..=max[1]).any(|y| {
            (min[2]..=max[2]).any(|z| {
                world
                    .get_block_state(AzBlockPos::new(x, y, z))
                    .is_some_and(|state| {
                        let block: Box<dyn BlockTrait> = state.into();
                        block.id() == "nether_portal"
                    })
            })
        })
    })
}

fn player_body(
    player: &impl Components,
    pose: azalea::entity::Pose,
    scale: f32,
    spectator: bool,
    team_sees: impl FnOnce() -> bool,
    team_color: impl FnOnce() -> Option<u32>,
) -> crate::session::PlayerBody {
    use azalea::entity::metadata;
    let d = crate::session::player_dimensions(pose, scale);
    let invisible = flag::<metadata::Invisible>(player);
    let outline = if flag::<metadata::CurrentlyGlowing>(player) {
        0xFF00_0000 | team_color().unwrap_or(0xFF_FFFF)
    } else {
        0
    };
    crate::session::PlayerBody {
        outline,
        invisible,
        team_sees: invisible && team_sees(),
        on_fire: flag::<metadata::OnFire>(player) && !spectator,
        scale,
        bounding_box: [d.width, d.height],
        eye_height: d.eye_height,
    }
}

fn armor_value(attribute: Option<f64>, player_slots: &[ItemStack], selected: u8) -> u8 {
    if let Some(value) = attribute {
        return value.floor() as u8;
    }
    use azalea_inventory::components as comp;
    use azalea_registry::builtin::{Attribute, ItemKind};
    use comp::EquipmentSlotGroup as Group;

    const WORN: [(usize, Group); 4] = [
        (5, Group::Head),
        (6, Group::Chest),
        (7, Group::Legs),
        (8, Group::Feet),
    ];

    let held = [
        (36 + selected.min(8) as usize, Group::Mainhand),
        (45, Group::Offhand),
    ];
    let slots = WORN.iter().chain(held.iter());

    let mut key = [None; 6];
    let mut explicit = false;
    for (dst, (slot, _)) in key.iter_mut().zip(slots.clone()) {
        if let Some(ItemStack::Present(data)) = player_slots.get(*slot) {
            *dst = Some(data.kind);
            explicit |= data.get_component::<comp::AttributeModifiers>().is_some();
        }
    }

    static ARMOR_CACHE: std::sync::Mutex<([Option<ItemKind>; 6], u8)> =
        std::sync::Mutex::new(([None; 6], 0));
    let mut cache = ARMOR_CACHE.lock().unwrap();
    if !explicit && cache.0 == key {
        return cache.1;
    }

    let mut total = 0.0f64;
    for (slot, group) in slots {
        if let Some(stack) = player_slots.get(*slot) {
            total += crate::util::combat::modifier_total(stack, *group, Attribute::Armor);
        }
    }

    let value = total.floor().clamp(0.0, u8::MAX as f64) as u8;
    *cache = (key, value);
    value
}

fn publish_passenger(bot: &Client) {
    use azalea::movement::Passenger;

    let want = crate::client::tracking::local_vehicle_id().map(|_| Passenger {
        vehicle_can_sprint: crate::play::riding::vehicle_can_sprint(),
    });
    let have = bot.component::<Passenger>().ok().map(|p| *p);
    if have == want {
        return;
    }
    let mut ecs = bot.ecs.write();
    let mut player = ecs.entity_mut(bot.entity);
    match want {
        Some(p) => {
            player.insert(p);
        }
        None => {
            player.remove::<Passenger>();
        }
    }
}

fn publish_controlled_camera(bot: &Client) {
    use azalea::movement::NotControlledCamera;

    let want = crate::client::tracking::spectated_id().is_some();
    let have = bot.component::<NotControlledCamera>().is_ok();
    if have == want {
        return;
    }
    let mut ecs = bot.ecs.write();
    let mut player = ecs.entity_mut(bot.entity);
    if want {
        player.insert(NotControlledCamera);
    } else {
        player.remove::<NotControlledCamera>();
    }
}

fn apply_movement(bot: &Client, flags: u8, auto_jump_enabled: bool) {
    let fwd = flags & 1 != 0;
    let back = flags & 2 != 0;
    let left = flags & 4 != 0;
    let right = flags & 8 != 0;
    let jump = flags & 16 != 0;
    let sneak = flags & crate::session::MOVE_SNEAK != 0;
    let sprint = flags & 32 != 0;
    publish_passenger(bot);
    publish_controlled_camera(bot);
    crate::play::riding::set_keys(crate::play::riding::Keys {
        left,
        right,
        up: fwd,
        down: back,
        jump,
        sprint,
    });

    let flying = bot
        .component::<azalea::entity::PlayerAbilities>()
        .is_ok_and(|a| a.flying);

    if let Err(e) = bot.set_crouching(sneak && !flying) {
        note_movement_write("the sneak flag", e);
    }

    let walk_dir = match (fwd, back, left, right) {
        (true, false, false, false) => WalkDirection::Forward,
        (false, true, false, false) => WalkDirection::Backward,
        (false, false, true, false) => WalkDirection::Left,
        (false, false, false, true) => WalkDirection::Right,
        (true, false, true, false) => WalkDirection::ForwardLeft,
        (true, false, false, true) => WalkDirection::ForwardRight,
        (false, true, true, false) => WalkDirection::BackwardLeft,
        (false, true, false, true) => WalkDirection::BackwardRight,
        _ => WalkDirection::None,
    };

    if sprint
        && matches!(
            walk_dir,
            WalkDirection::Forward | WalkDirection::ForwardLeft | WalkDirection::ForwardRight
        )
    {
        bot.sprint(match walk_dir {
            WalkDirection::ForwardLeft => SprintDirection::ForwardLeft,
            WalkDirection::ForwardRight => SprintDirection::ForwardRight,
            _ => SprintDirection::Forward,
        });
    } else {
        bot.walk(walk_dir);
    }

    let can_auto_jump =
        auto_jump_enabled && !sneak && crate::client::tracking::local_vehicle_id().is_none();
    let auto_jump = bot.query_self::<(
        &mut azalea::physics::client_movement::ClientMovementState,
        &mut azalea::entity::Physics,
    ), _>(|(mut state, mut physics)| {
        state.auto_jump = can_auto_jump;
        let armed = physics.auto_jump_time > 0;
        if armed {
            physics.auto_jump_time -= 1;
        }
        armed
    });
    let auto_jump = match auto_jump {
        Ok(armed) => armed,
        Err(e) => {
            note_movement_write("the auto-jump state", e);
            false
        }
    };

    if let Err(e) = bot.set_jumping(jump || auto_jump) {
        note_movement_write("the jump flag", e);
    }
}
