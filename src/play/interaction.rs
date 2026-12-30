use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering},
};

#[cfg(feature = "mobile_ui")]
mod tap;
#[cfg(feature = "mobile_ui")]
pub(crate) use tap::held_buttons;

use azalea::Client;
use azalea::block::BlockState;
use azalea::mining::{
    HOLD_TO_MINE, MINING_WAITS, MineBlockPos, MineDelay, MineProgress, Mining, PAUSE_MINING,
    StopMiningBlockEvent,
};
use azalea::physics::collision::BlockWithShape;
use azalea_core::direction::Direction;
use azalea_core::game_type::GameMode;
use azalea_core::hit_result::{BlockHitResult, HitResult};
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_inventory::components::AttackRange;
use azalea_protocol::packets::game::s_player_action::{Action, ServerboundPlayerAction};
use azalea_registry::builtin::ItemKind;

use crate::entities::living::SwingAnimation;
use crate::items::consume::Consumption;
use crate::play::placement::AnchorClick;
use crate::session::{
    BreakingBlock, CommandBlockMode, InteractionHand, ParticleSpawn, SharedMutex, TargetedBlock,
};
use crate::util::identifier::item_path;

const DESTROY_DELAY: u32 = 5;
const RIGHT_CLICK_DELAY: u32 = 4;

static BREAK_DELAY: AtomicU32 = AtomicU32::new(0);
static PLACE_DELAY: AtomicU32 = AtomicU32::new(0);
static MISS_TIME: AtomicI32 = AtomicI32::new(0);
const MISS_TICKS: i32 = 10;
const SCREEN_MISS_TIME: i32 = 10000;
static SEEN_PUBLISHES: AtomicU32 = AtomicU32::new(0);
static USE_ITEM: Mutex<UseItem> = Mutex::new(UseItem::IDLE);
static SERVER_USING_ITEM: AtomicBool = AtomicBool::new(false);
static USE_COMPLETED: AtomicBool = AtomicBool::new(false);

struct UseItem {
    started: bool,
    item: Option<ItemKind>,
    consume: Option<Consumption>,
    remaining: i32,
    duration: i32,
    hand: InteractionHand,
}

impl UseItem {
    const IDLE: UseItem = UseItem {
        started: false,
        item: None,
        consume: None,
        remaining: 0,
        duration: 0,
        hand: InteractionHand::Main,
    };
}

static WAS_MINING: AtomicBool = AtomicBool::new(false);

static LOCAL_BREAK: Mutex<Vec<(BlockPos, crate::platform::time::Instant)>> = Mutex::new(Vec::new());

const LOCAL_BREAK_TTL: std::time::Duration = std::time::Duration::from_secs(1);

pub(crate) fn install_local_break_hook() {
    let _ = azalea::mining::ON_LOCAL_BREAK.set(note_local_break);
    crate::play::adventure::install();
}

fn note_local_break(pos: BlockPos) {
    if let Ok(mut breaks) = LOCAL_BREAK.lock() {
        breaks.retain(|(named, at)| *named != pos && at.elapsed() <= LOCAL_BREAK_TTL);
        breaks.push((pos, crate::platform::time::Instant::now()));
    }
}

pub(crate) fn take_local_break(pos: BlockPos) -> bool {
    let Ok(mut breaks) = LOCAL_BREAK.lock() else {
        return false;
    };
    breaks.retain(|(_, at)| at.elapsed() <= LOCAL_BREAK_TTL);
    let Some(i) = breaks.iter().position(|(named, _)| *named == pos) else {
        return false;
    };
    breaks.swap_remove(i);
    true
}

pub(crate) fn reset_session_state() {
    BREAK_DELAY.store(0, Ordering::Relaxed);
    PLACE_DELAY.store(0, Ordering::Relaxed);
    SERVER_USING_ITEM.store(false, Ordering::Relaxed);
    USE_COMPLETED.store(false, Ordering::Relaxed);
    WAS_MINING.store(false, Ordering::Relaxed);
    MISS_TIME.store(0, Ordering::Relaxed);
    HOLD_TO_MINE.store(false, Ordering::Relaxed);
    PAUSE_MINING.store(false, Ordering::Relaxed);
    MINING_WAITS.store(false, Ordering::Relaxed);
    if let Some(mut use_item) = lock_unless_busy(&USE_ITEM) {
        *use_item = UseItem::IDLE;
    }
    if let Some(mut local_break) = lock_unless_busy(&LOCAL_BREAK) {
        local_break.clear();
    }
}

fn lock_unless_busy<T>(mutex: &Mutex<T>) -> Option<std::sync::MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(std::sync::TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

pub fn handle_interaction(bot: &Client, shared: &SharedMutex) {
    let hit = block_hit(bot);

    let freecam = freecam_click(bot);
    let crosshair = match &freecam {
        FreecamClick::At(h) => Some(h.clone()),
        FreecamClick::Nothing => None,
        FreecamClick::Attached | FreecamClick::Swallow => bot.hit_result().ok(),
    };
    #[cfg(feature = "mobile_ui")]
    let tap = tap::take(bot, shared).filter(|_| matches!(freecam, FreecamClick::Attached));
    #[cfg(feature = "mobile_ui")]
    let (tapped, freecam) = match &tap {
        Some(tap::Tap { hit: Some(h), .. }) => (true, FreecamClick::At(h.clone())),
        Some(_) => (true, freecam),
        None => (false, freecam),
    };
    #[cfg(not(feature = "mobile_ui"))]
    let tapped = false;
    let clicked_hit = match &freecam {
        FreecamClick::At(h) => Some(h.clone()),
        _ => crosshair.clone(),
    };
    let hand_hit = match &freecam {
        FreecamClick::At(HitResult::Block(h)) => Some(h.clone()).filter(|h| !h.miss),
        FreecamClick::At(HitResult::Entity(_)) | FreecamClick::Nothing => None,
        FreecamClick::Attached | FreecamClick::Swallow => hit.clone(),
    };

    let target = hand_hit
        .as_ref()
        .filter(|h| within_border(bot, h.block_pos))
        .and_then(|h| {
            let state = bot.world().ok()?.read().get_block_state(h.block_pos)?;
            Some(TargetedBlock {
                pos: [h.block_pos.x, h.block_pos.y, h.block_pos.z],
                boxes: outline_boxes(state, h.block_pos, main_hand_kind(bot)),
            })
        });

    let remote: Vec<([i32; 3], u8)> = {
        let mut s = shared.lock().unwrap();
        let aged = u32::from(s.session.world_run.runs);
        let feet = s.session.player_pos;
        let remote = &mut s.session.remote_breaking;
        remote.retain(|_, r| {
            r.age += aged;
            r.age <= REMOTE_BREAK_TIMEOUT
        });
        if remote.len() > MAX_REMOTE_BREAKS {
            let d2 = |r: &crate::session::RemoteBreak| {
                (0..3)
                    .map(|i| (f64::from(r.pos[i]) + 0.5 - feet[i]).powi(2))
                    .sum::<f64>()
            };
            let mut near: Vec<(f64, i32)> = remote.iter().map(|(&id, r)| (d2(r), id)).collect();
            near.select_nth_unstable_by(MAX_REMOTE_BREAKS, |a, b| a.0.total_cmp(&b.0));
            for (_, id) in near.drain(MAX_REMOTE_BREAKS..) {
                remote.remove(&id);
            }
        }
        let mut out: Vec<_> = remote.values().map(|r| (r.pos, r.stage)).collect();
        out.sort_unstable();
        out
    };

    let (local, mining_particle) = mining_overlay(bot);
    let breaking = breaking_overlays(bot, local, &remote);
    let targeted_entity = living_target(bot, crosshair.as_ref())
        && crosshair.as_ref().is_none_or(|hit| {
            active_attack_range(bot)
                .is_none_or(|range| in_attack_range(bot, &range, hit.location()))
        });
    let crosshair_entity = picked_entity(bot, crosshair.as_ref());
    let crosshair_entity_type = match &crosshair {
        Some(HitResult::Entity(hit)) => bot
            .entity_component::<azalea::entity::EntityKindComponent>(hit.entity)
            .ok()
            .map(|kind| kind.0.to_str()),
        _ => None,
    };
    let crosshair_block = match &crosshair {
        Some(HitResult::Block(h)) if !h.miss => Some(crate::session::CrosshairBlock {
            pos: [h.block_pos.x, h.block_pos.y, h.block_pos.z],
            at: [h.location.x, h.location.y, h.location.z],
        }),
        _ => None,
    };

    let (script_click, use_repeated);
    let (attack_held, attack_clicked, use_held, use_clicked, pick, attack_strength, screen) = {
        let mut s = shared.lock().unwrap();
        s.session.targeted_block = target;
        s.session.targeted_entity = targeted_entity;
        s.session.crosshair_entity = crosshair_entity;
        s.session.crosshair_entity_type = crosshair_entity_type;
        s.session.crosshair_block = crosshair_block;
        let attack_strength = s.session.attack_strength;
        s.session.breaking = breaking;
        if let Some(spawn) = mining_particle {
            crate::session::push_particle_emit(
                &mut s.session.particle_emits,
                crate::session::ParticleEmit::Block(spawn),
            );
        }
        let script = !tapped && std::mem::take(&mut s.session.script_attack);
        script_click = script && !s.screen_open;
        let pressed = !tapped && std::mem::take(&mut s.session.use_pressed);
        use_repeated = !tapped && s.session.use_clicked && !pressed;
        if s.screen_open {
            s.session.attack_clicked = false;
            s.session.use_clicked = false;
            s.session.pick_clicked = false;
            (false, false, false, false, None, attack_strength, true)
        } else if tapped {
            (false, false, false, false, None, attack_strength, false)
        } else {
            (
                s.session.attack_held,
                std::mem::take(&mut s.session.attack_clicked),
                s.session.use_held,
                std::mem::take(&mut s.session.use_clicked),
                std::mem::take(&mut s.session.pick_clicked).then_some(s.session.pick_include_data),
                attack_strength,
                false,
            )
        }
    };

    #[cfg(feature = "mobile_ui")]
    let (attack_held, attack_clicked, use_held, use_clicked) = match &tap {
        Some(t) => (t.attack_held, t.attack_clicked, t.use_held, t.use_clicked),
        None => (attack_held, attack_clicked, use_held, use_clicked),
    };

    let miss = miss_step(MISS_TIME.load(Ordering::Relaxed), screen, attack_held);
    MISS_TIME.store(miss.left, Ordering::Relaxed);
    let (hand_down, hand_clicked) = (attack_held, attack_clicked && !miss.refuses_click);
    let attack_clicked = hand_clicked || script_click;

    let (attack_held, attack_clicked, use_held, use_clicked) = crate::modules::auto_clicker::press(
        shared,
        attack_held,
        attack_clicked,
        use_held,
        use_clicked,
    );

    let (attack_held, attack_clicked, use_held, use_clicked) =
        crate::modules::auto_mine::pick_gate(attack_held, attack_clicked, use_held, use_clicked);
    let (use_held, use_clicked) = crate::modules::safe_anchor::use_gate(
        bot,
        use_held,
        use_clicked,
        use_repeated,
        hand_hit.as_ref(),
    );
    let (use_held, use_clicked) =
        crate::modules::auto_bow::use_gate(bot, shared, use_held, use_clicked);
    let (attack_held, attack_clicked, use_held, use_clicked) = match freecam {
        FreecamClick::Swallow | FreecamClick::Nothing => (false, false, false, false),
        FreecamClick::Attached | FreecamClick::At(_) => {
            (attack_held, attack_clicked, use_held, use_clicked)
        }
    };
    let forced_face = matches!(&freecam, FreecamClick::At(HitResult::Block(h)) if !h.miss);

    if let Some(include_data) = pick
        && !is_using_item()
    {
        apply_pick_block(bot, include_data);
    }
    let hands_busy = crate::play::riding::hands_busy();
    let attack_clicked = attack_clicked && !hands_busy;
    let publishes = crate::renderer::intent::publishes();
    let confirmed = SEEN_PUBLISHES.swap(publishes, Ordering::Relaxed) != publishes;
    let (use_held, use_clicked) = if crate::modules::crystal_macro::tick(
        bot,
        shared,
        crosshair.as_ref(),
        use_held && confirmed,
        hands_busy,
    ) {
        (false, false)
    } else {
        (use_held, use_clicked)
    };
    let (use_held, use_clicked) =
        crate::modules::auto_potion::use_gate(bot, shared, use_held, use_clicked);
    let (use_held, use_clicked) =
        crate::modules::auto_eat::use_gate(bot, shared, use_held, use_clicked);
    let attack_held = attack_held && !crate::modules::auto_eat::eating();
    let (use_held, use_clicked) =
        crate::modules::auto_shield::use_gate(bot, shared, use_held, use_clicked);
    let (use_held, use_clicked) =
        crate::modules::auto_cart::use_gate(bot, shared, use_held, use_clicked);
    let (use_held, use_clicked) =
        crate::modules::spear_kill::use_gate(bot, shared, use_held, use_clicked);
    let (attack_held, attack_clicked) = if crate::modules::god_reach::tick(
        bot,
        shared,
        attack_clicked && !tapped,
        attack_held && !tapped,
        matches!(clicked_hit, Some(HitResult::Entity(_))),
        attack_strength,
    ) {
        (false, false)
    } else {
        (attack_held, attack_clicked)
    };
    #[cfg(feature = "mobile_ui")]
    let attack_entity = attack_clicked || (attack_held && attack_strength >= 1.0 && !hands_busy);
    #[cfg(not(feature = "mobile_ui"))]
    let attack_entity = attack_clicked;
    crate::modules::esp::tick(bot, shared);

    crate::modules::seed_cracker::tick(bot, shared);

    crate::modules::basefinder::tick(bot, shared);

    #[cfg(feature = "world_download")]
    crate::modules::world_download::tick(bot, shared);

    crate::modules::new_chunks::tick(shared);
    crate::modules::coord_logger::tick();
    crate::modules::gamemode_notifier::tick(bot);
    crate::modules::name_protect::tick(shared);
    crate::modules::logout_spots::tick(shared);
    crate::modules::locator_esp::tick(shared);

    crate::modules::aim_assist::tick(bot, shared);

    crate::modules::auto_sell::tick(bot, shared);

    crate::modules::spam::tick(shared);

    crate::modules::mass_tpa::tick(shared);
    crate::modules::message_aura::tick(bot, shared);
    crate::modules::anti_afk::tick(bot, shared);

    crate::modules::auto_totem::tick(bot, shared);

    crate::modules::auto_armor::tick(bot, shared);

    crate::modules::elytra_fly::tick(bot, shared);

    crate::modules::air_place::tick(bot);

    crate::modules::inventory_tweaks::tick(bot, shared);
    #[cfg(feature = "click_gui")]
    crate::modules::drop_items::tick(bot, shared);
    crate::modules::xcarry::tick(bot);

    let miss_held = attack_held && miss.refuses_hold;
    let attack_held = attack_held && !miss_held;
    let hand_attack_held = attack_held;
    let attack_held = crate::modules::auto_mine::tick(bot, shared, hit.as_ref()) || attack_held;
    let attack_held = crate::modules::pathfinder::attack(shared, hit.as_ref()) || attack_held;
    let attack_held = crate::modules::ore_miner::tick(bot, shared, hit.as_ref()) || attack_held;
    let attack_held = crate::modules::builder::tick(bot, shared, hit.as_ref()) || attack_held;
    let attack_held = crate::modules::farmer::tick(bot, shared, hit.as_ref()) || attack_held;
    let attack_held =
        crate::modules::villager_roller::tick(bot, shared, hit.as_ref()) || attack_held;
    let use_clicked = crate::modules::villager_roller::take_click() || use_clicked;
    let use_clicked = crate::modules::auto_breed::tick(bot, shared, tapped) || use_clicked;

    crate::modules::auto_dodge::tick(bot, shared);
    crate::modules::auto_wind_charge::tick(bot, shared);
    crate::modules::pearl_catch::tick(bot, shared);
    crate::modules::escape_web::tick(bot, shared);
    crate::modules::auto_clutch::tick(bot, shared);
    crate::modules::elytra_swap::tick(bot, shared);
    crate::modules::sign_writer::tick(bot, shared);
    let (use_held, use_clicked) = if crate::modules::throws::busy() && !is_using_item() {
        (false, false)
    } else {
        (use_held, use_clicked)
    };

    let (use_held, use_clicked) = crate::modules::fast_elytra::use_gate(
        bot,
        shared,
        use_held,
        use_clicked,
        crosshair.as_ref(),
    );

    crate::modules::auto_mace::tick(bot, shared);

    crate::modules::lunge_swap::tick(bot, shared);

    crate::modules::auto_dtap::tick(bot, shared);
    let (use_held, use_clicked) = if crate::modules::auto_dtap::masks_use() {
        (false, false)
    } else {
        (use_held, use_clicked)
    };

    crate::modules::crystal_aura::tick(bot, shared);

    crate::modules::auto_anchor::tick(bot, shared);
    let (use_held, use_clicked) = if crate::modules::auto_anchor::masks_use() {
        (false, false)
    } else {
        (use_held, use_clicked)
    };

    crate::modules::auto_web::tick(bot, shared);
    let (use_held, use_clicked) = if crate::modules::auto_web::masks_use() {
        (false, false)
    } else {
        (use_held, use_clicked)
    };

    crate::modules::kill_aura::tick(bot, shared);

    crate::modules::safe_anchor::tick(bot, shared);

    crate::modules::scaffold::tick(bot, shared);

    crate::modules::pathfinder::place_tick(bot, shared);
    crate::modules::fly_follower::tick(bot, shared);
    crate::modules::pathfinder::tick(bot, shared);
    #[cfg(feature = "click_gui")]
    crate::modules::locate::tick(bot, shared);

    sync_server_using_item(bot, shared);
    let was_using = is_using_item();
    if was_using && !use_held {
        release_using_item(bot);
    }
    let attack_clicked = attack_clicked && !was_using;
    let attack_entity = attack_entity && !was_using;
    let paused = was_using && use_held;
    let miss_paused = miss_held && !attack_held;

    let attack_entity = attack_entity
        || (!tapped && crate::modules::triggerbot::ready(was_using) && {
            let mut kind = crosshair_kind(bot, crosshair.as_ref());
            if kind == Some(azalea_registry::builtin::EntityKind::Player)
                && crate::modules::friends::guarding()
                && let Some(HitResult::Entity(hit)) = crosshair.as_ref()
                && bot
                    .entity_component::<azalea::player::GameProfileComponent>(hit.entity)
                    .is_ok_and(|p| crate::modules::friends::is_friend(&p.0.name))
            {
                kind = None;
            }
            let (strength, weapon) = {
                let s = shared.lock().unwrap();
                let weapon = s
                    .session
                    .hotbar
                    .get(s.session.hotbar_selected as usize)
                    .is_some_and(|st| {
                        !st.is_empty() && crate::modules::triggerbot::is_weapon(st.item)
                    });
                (s.session.attack_strength, weapon)
            };
            crate::modules::triggerbot::should_attack(kind, strength, weapon)
        });

    if game_mode(bot) == Some(GameMode::Spectator) {
        if attack_clicked {
            let target = match &clicked_hit {
                Some(HitResult::Entity(e)) => bot
                    .entity_component::<azalea_core::entity_id::MinecraftEntityId>(e.entity)
                    .map(|id| *id)
                    .ok(),
                _ => None,
            };
            bot.write_packet(
                azalea_protocol::packets::game::s_spectator_action::ServerboundSpectatorAction {
                    spectate_entity_id: azalea_core::entity_id::OptionalEntityId(target),
                },
            );
        }
        apply_break(
            bot,
            shared,
            hand_hit.as_ref(),
            attack_held,
            attack_clicked,
            forced_face,
            hand_attack_held,
        );
        apply_place(
            bot,
            shared,
            use_held,
            use_clicked,
            hands_busy,
            confirmed,
            was_using,
            None,
        );
        publish_item_in_use(bot);
        return;
    }

    crate::modules::attribute_swap::tick(bot, shared, attack_entity, clicked_hit.as_ref());

    let weapon = if attack_entity || (attack_held && !paused) {
        crate::play::spear::held_weapon(bot)
    } else {
        crate::play::spear::HeldWeapon::default()
    };
    let attack_entity = attack_entity && !weapon.cannot_attack(attack_strength);
    let attack_clicked = attack_clicked && !weapon.cannot_attack(attack_strength);
    let piercing = weapon.piercing.is_some();
    if let Some(sound) = weapon.piercing
        && attack_entity
        && !hands_busy
        && game_mode(bot) != Some(GameMode::Spectator)
    {
        crate::play::spear::stab(bot, shared, sound);
    }

    let mut hand_target = None;
    let attacked_entity = !piercing
        && attack_entity
        && match &clicked_hit {
            Some(HitResult::Entity(e))
                if weapon
                    .range
                    .is_some_and(|range| !in_attack_range(bot, &range, e.location)) =>
            {
                if attack_clicked {
                    swing_attack(bot, shared);
                    send_punch(bot);
                }
                attack_clicked
            }
            #[cfg(lua_mods)]
            Some(HitResult::Entity(e)) if crate::modules::script::attack(bot, shared, e.entity) => {
                true
            }
            Some(HitResult::Entity(e)) => {
                bot.attack(e.entity);
                swing_attack(bot, shared);
                note_entity_attack(bot);
                crate::modules::sprint_reset::on_hit(bot, e.entity);
                hand_target = Some(e.entity);
                true
            }
            _ => false,
        };
    if crate::modules::auto_w_tap::enabled()
        || crate::modules::spacing::enabled()
        || crate::modules::auto_dtap::enabled()
    {
        let target = hand_target.or_else(|| {
            bot.component::<azalea::attack::AttackQueued>()
                .ok()
                .map(|q| q.target)
        });
        if let Some(target) = target
            && bot
                .entity_component::<azalea::entity::metadata::Health>(target)
                .is_ok_and(|h| h.0 > 0.0)
        {
            crate::modules::auto_w_tap::observe(bot);
            crate::modules::spacing::observe(target);
            crate::modules::auto_dtap::observe(bot, target);
        }
    }

    if !piercing && attack_clicked && !attacked_entity && hand_hit.is_none() {
        if hand_clicked && game_mode(bot) != Some(GameMode::Creative) {
            MISS_TIME.store(after_miss(hand_down), Ordering::Relaxed);
        }
        crate::client::tick::request_attack_ticker_reset();
        swing_attack(bot, shared);
        send_punch(bot);
    }

    if attack_clicked || attack_entity {
        crate::modules::reach::on_attack();
    }

    let mines = !(piercing || paused || (miss_paused && !attack_clicked));
    let (attack_held, attack_clicked) = crate::modules::auto_tool::gate(
        bot,
        shared,
        hand_hit.as_ref().filter(|_| mines),
        crate::modules::auto_tool::Press {
            down: hand_down || hand_attack_held || attack_clicked,
            held: attack_held,
            clicked: attack_clicked,
            own: !forced_face,
        },
    );
    let started = if !mines {
        pause_break();
        None
    } else {
        apply_break(
            bot,
            shared,
            hand_hit.as_ref(),
            attack_held,
            attack_clicked,
            forced_face,
            hand_attack_held,
        )
    };
    let restore = match &freecam {
        FreecamClick::At(h) if use_held || use_clicked => swap_hit_result(bot, h.clone()),
        _ => None,
    };
    let place = || {
        apply_place(
            bot,
            shared,
            use_held,
            use_clicked,
            hands_busy,
            confirmed,
            was_using,
            started,
        )
    };
    #[cfg(feature = "mobile_ui")]
    match tap.as_ref().and_then(|t| t.look) {
        Some(look) => tap::turned(bot, look, place),
        None => place(),
    }
    #[cfg(not(feature = "mobile_ui"))]
    place();
    if let Some(old) = restore {
        swap_hit_result(bot, old);
    }
    if attack_held && !was_using && is_using_item() {
        pause_break();
    }
    publish_item_in_use(bot);
}

fn publish_item_in_use(bot: &Client) {
    use azalea::movement::ItemInUse;
    use azalea_inventory::components::UseEffects;

    let want = using_hand().map(|hand| {
        let effects = bot
            .component::<azalea::entity::inventory::Inventory>()
            .ok()
            .and_then(|inv| {
                inv.get_equipment(hand.equipment())?
                    .get_component::<UseEffects>()
                    .map(|e| e.into_owned())
            })
            .unwrap_or_default();
        ItemInUse {
            speed_multiplier: effects.speed_multiplier,
            can_sprint: effects.can_sprint,
            offhand: hand == InteractionHand::Off,
        }
    });
    publish_component(bot, want);
}

#[inline]
pub(crate) fn publish_component<C>(bot: &Client, want: Option<C>)
where
    C: azalea::ecs::component::Component + Copy + PartialEq,
{
    let have = bot.component::<C>().ok().map(|c| *c);
    if have == want {
        return;
    }
    let mut ecs = bot.ecs.write();
    let mut player = ecs.entity_mut(bot.entity);
    match want {
        Some(c) => {
            player.insert(c);
        }
        None => {
            player.remove::<C>();
        }
    }
}

const REMOTE_BREAK_TIMEOUT: u32 = 400;

const MAX_REMOTE_BREAKS: usize = 1024;

fn outline_boxes(state: BlockState, pos: BlockPos, held: ItemKind) -> Vec<[f32; 6]> {
    let shape = match azalea::physics::clip::holding_outline(state, held) {
        Some(full) => std::borrow::Cow::Borrowed(full),
        None => state.outline_shape(pos),
    };
    shape
        .to_aabbs()
        .iter()
        .map(|a| {
            [
                a.min.x as f32,
                a.min.y as f32,
                a.min.z as f32,
                a.max.x as f32,
                a.max.y as f32,
                a.max.z as f32,
            ]
        })
        .collect()
}

fn breaking_overlays(
    bot: &Client,
    local: Option<BreakingBlock>,
    remote: &[([i32; 3], u8)],
) -> Vec<BreakingBlock> {
    let mut out: Vec<BreakingBlock> = local.into_iter().collect();
    if remote.is_empty() {
        return out;
    }
    let Ok(world) = bot.world() else { return out };
    let world = world.read();
    for &(pos, stage) in remote {
        if let Some(b) = out.iter_mut().find(|b| b.pos == pos) {
            b.stage = b.stage.max(stage);
            continue;
        }
        let block = BlockPos::new(pos[0], pos[1], pos[2]);
        let Some(state) = world.get_block_state(block) else {
            continue;
        };
        out.push(BreakingBlock {
            pos,
            stage,
            boxes: outline_boxes(state, block, ItemKind::Air),
        });
    }
    out
}

fn mining_overlay(bot: &Client) -> (Option<BreakingBlock>, Option<ParticleSpawn>) {
    let legacy = crate::util::wire_before_26_3();
    let mining = bot.component::<Mining>().ok().map(|m| (m.pos, m.dir));
    let started = {
        let mut last = MINING_START.lock().unwrap();
        let before = std::mem::replace(&mut *last, mining.as_ref().map(|m| m.0));
        mining.filter(|m| before != Some(m.0))
    };
    let (breaking, tick_spawn) = match mining_overlay_block(bot) {
        Some((breaking, spawn)) => (
            Some(breaking),
            (!PAUSE_MINING.load(Ordering::Relaxed)).then_some(spawn),
        ),
        None => (None, None),
    };
    if legacy {
        return (breaking, tick_spawn);
    }
    let start_spawn = started.and_then(|(pos, dir)| {
        let state = bot
            .world()
            .ok()
            .and_then(|w| w.read().get_block_state(pos))?;
        if state.is_air() {
            return None;
        }
        #[cfg(feature = "audio")]
        crate::play::player_sounds::mine_hit(pos, state);
        let n = dir.normal_vec3();
        Some(ParticleSpawn {
            pos: [pos.x, pos.y, pos.z],
            state,
            mining: true,
            face: [n.x as f32, n.y as f32, n.z as f32],
        })
    });
    (breaking, start_spawn)
}

static MINING_START: Mutex<Option<BlockPos>> = Mutex::new(None);

fn mining_overlay_block(bot: &Client) -> Option<(BreakingBlock, ParticleSpawn)> {
    let pos = bot.component::<MineBlockPos>().ok().and_then(|p| p.0)?;
    let stage = bot
        .component::<MineProgress>()
        .ok()
        .and_then(|p| p.destroy_stage())?;
    let state = bot
        .world()
        .ok()
        .and_then(|w| w.read().get_block_state(pos))?;
    let breaking = BreakingBlock {
        pos: [pos.x, pos.y, pos.z],
        stage: stage.min(9) as u8,
        boxes: outline_boxes(state, pos, ItemKind::Air),
    };
    let face = match block_hit(bot) {
        Some(h) if h.block_pos == pos => {
            let n = h.direction.normal_vec3();
            [n.x as f32, n.y as f32, n.z as f32]
        }
        _ => [0.0, 1.0, 0.0],
    };
    let spawn = ParticleSpawn {
        pos: breaking.pos,
        state,
        mining: true,
        face,
    };
    Some((breaking, spawn))
}

enum FreecamClick {
    Attached,
    Swallow,
    At(HitResult),
    Nothing,
}

const FREECAM_PICK: f64 = 128.0;

pub(crate) fn module_aims_body() -> bool {
    crate::modules::auto_mine::enabled()
        || crate::modules::ore_miner::enabled()
        || crate::modules::builder::enabled()
        || crate::modules::farmer::enabled()
        || crate::modules::villager_roller::enabled()
        || crate::modules::auto_breed::drives_camera()
        || crate::modules::pathfinder::mining()
        || crate::modules::pathfinder::placing()
}

fn freecam_click(bot: &Client) -> FreecamClick {
    use crate::modules::freecam::{self, InputMode};

    if !freecam::active() {
        return FreecamClick::Attached;
    }
    if module_aims_body() {
        return FreecamClick::Swallow;
    }
    match freecam::input_mode() {
        InputMode::None => return FreecamClick::Swallow,
        InputMode::Player => return FreecamClick::Attached,
        InputMode::Camera => {}
    }
    let (Ok(body), Ok(attrs)) = (
        bot.eye_position(),
        bot.component::<azalea::entity::Attributes>(),
    ) else {
        return FreecamClick::Nothing;
    };
    let block_range = attrs.block_interaction_range.calculate() + 1.0;
    let entity_range = attrs.entity_interaction_range.calculate();
    drop(attrs);
    let held_item = main_hand_kind(bot);
    let Some(hit) = freecam::pick(bot, FREECAM_PICK, held_item) else {
        return FreecamClick::Nothing;
    };
    let d2 = |min: [f64; 3], max: [f64; 3]| {
        let gap = |e: f64, lo: f64, hi: f64| (lo - e).max(0.0).max(e - hi);
        gap(body.x, min[0], max[0]).powi(2)
            + gap(body.y, min[1], max[1]).powi(2)
            + gap(body.z, min[2], max[2]).powi(2)
    };
    let reachable = match &hit {
        HitResult::Block(b) if !b.miss => {
            let p = b.block_pos;
            let lo = [f64::from(p.x), f64::from(p.y), f64::from(p.z)];
            d2(lo, lo.map(|v| v + 1.0)) < block_range * block_range
        }
        HitResult::Block(_) => false,
        HitResult::Entity(e) => bot
            .entity_component::<azalea::physics::collision::entity_collisions::LastBoundingBox>(
                e.entity,
            )
            .is_ok_and(|b| {
                let (min, max) = (b.0.min, b.0.max);
                d2([min.x, min.y, min.z], [max.x, max.y, max.z]) < entity_range * entity_range
            }),
    };
    if reachable {
        FreecamClick::At(hit)
    } else {
        FreecamClick::Nothing
    }
}

fn swap_hit_result(bot: &Client, with: HitResult) -> Option<HitResult> {
    let mut ecs = bot.ecs.write();
    let mut current = ecs.get_mut::<azalea::interact::pick::HitResultComponent>(bot.entity)?;
    Some(std::mem::replace(&mut **current, with))
}

fn block_hit(bot: &Client) -> Option<BlockHitResult> {
    match bot.hit_result().ok()? {
        HitResult::Block(b) if !b.miss => Some(b),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct MissStep {
    refuses_click: bool,
    refuses_hold: bool,
    left: i32,
}

fn miss_step(miss: i32, screen: bool, down: bool) -> MissStep {
    if screen {
        return MissStep {
            refuses_click: false,
            refuses_hold: false,
            left: SCREEN_MISS_TIME,
        };
    }
    MissStep {
        refuses_click: miss > 0,
        refuses_hold: down && miss > 0,
        left: if down { (miss - 1).max(0) } else { 0 },
    }
}

fn after_miss(down: bool) -> i32 {
    if down { MISS_TICKS - 1 } else { 0 }
}

fn pause_break() {
    HOLD_TO_MINE.store(false, Ordering::Relaxed);
    PAUSE_MINING.store(true, Ordering::Relaxed);
}

fn active_attack_range(bot: &Client) -> Option<AttackRange> {
    let hand = using_hand().unwrap_or(InteractionHand::Main);
    let inventory = bot
        .component::<azalea::entity::inventory::Inventory>()
        .ok()?;
    let held = inventory.get_equipment(hand.equipment())?.as_present()?;
    crate::items::component::<AttackRange>(held).map(|range| *range)
}

fn in_attack_range(bot: &Client, range: &AttackRange, at: azalea_core::position::Vec3) -> bool {
    let Ok(eye) = bot.eye_position() else {
        return true;
    };
    let creative = game_mode(bot) == Some(GameMode::Creative);
    range.is_in_range(
        creative,
        at.distance_squared_to(eye).sqrt(),
        crate::modules::reach::bonus().0,
    )
}

fn within_entity_range(bot: &Client, entity: azalea::ecs::entity::Entity) -> bool {
    let bounds = match bot.entity_component::<azalea::interact::pick::PickBoundingBox>(entity) {
        Ok(b) => b.0,
        Err(_) => match bot
            .entity_component::<azalea::physics::collision::entity_collisions::LastBoundingBox>(
                entity,
            ) {
            Ok(b) => b.0,
            Err(_) => return true,
        },
    };
    let Ok(eye) = bot.eye_position() else {
        return true;
    };
    let Ok(range) = bot
        .component::<azalea::entity::Attributes>()
        .map(|attrs| attrs.entity_interaction_range.calculate())
    else {
        return true;
    };
    let gap = |e: f64, lo: f64, hi: f64| (lo - e).max(0.0).max(e - hi);
    let d2 = gap(eye.x, bounds.min.x, bounds.max.x).powi(2)
        + gap(eye.y, bounds.min.y, bounds.max.y).powi(2)
        + gap(eye.z, bounds.min.z, bounds.max.z).powi(2);
    d2 < range * range
}

fn break_finished(was_mining: bool, mining_now: bool, mine_delay: u32) -> bool {
    was_mining && !mining_now && mine_delay > 0
}

fn break_step(
    creative: bool,
    clicked: bool,
    delay: u32,
    finished: bool,
    mining_at: Option<BlockPos>,
    target: Option<BlockPos>,
) -> (bool, u32) {
    let delay = if finished { DESTROY_DELAY } else { delay };

    if !clicked && delay > 0 {
        return (false, delay - 1);
    }
    let Some(target) = target else {
        return (false, delay);
    };

    if creative {
        return (true, DESTROY_DELAY);
    }

    if mining_at == Some(target) {
        return (false, delay);
    }
    (true, delay)
}

fn delay_after_click(delay: u32, broke: impl FnOnce() -> bool) -> u32 {
    if delay > 0 && !broke() {
        delay - 1
    } else {
        delay
    }
}

fn apply_break(
    bot: &Client,
    shared: &SharedMutex,
    hit: Option<&BlockHitResult>,
    held: bool,
    clicked: bool,
    forced_face: bool,
    hand_held: bool,
) -> Option<BlockPos> {
    let game_mode = game_mode(bot).unwrap_or(GameMode::Survival);
    let creative = game_mode == GameMode::Creative;
    let (held, clicked) = match game_mode {
        GameMode::Spectator => (false, false),
        _ => (held, clicked),
    };

    let mining_at = if bot.is_mining() {
        bot.component::<MineBlockPos>().ok().and_then(|p| p.0)
    } else {
        None
    };
    let was_mining = WAS_MINING.swap(mining_at.is_some(), Ordering::Relaxed);

    PAUSE_MINING.store(false, Ordering::Relaxed);
    MINING_WAITS.store(false, Ordering::Relaxed);
    if !held && !clicked {
        BREAK_DELAY.store(0, Ordering::Relaxed);
        if mining_at.is_some() {
            bot.ecs
                .write()
                .write_message(StopMiningBlockEvent { entity: bot.entity });
            crate::client::tick::request_attack_ticker_reset();
        }
        return None;
    }

    let (mining_at, was_mining) = if hit.is_none() && mining_at.is_some() {
        bot.ecs
            .write()
            .write_message(StopMiningBlockEvent { entity: bot.entity });
        crate::client::tick::request_attack_ticker_reset();
        WAS_MINING.store(false, Ordering::Relaxed);
        (None, false)
    } else {
        (mining_at, was_mining)
    };

    sync_permission_level(bot, shared);

    let target = hit.map(|h| h.block_pos);
    let gone = clicked && target.is_some_and(|pos| is_air(bot, pos));
    let clicked = clicked && !gone;
    let refused = target.is_some_and(|pos| {
        !within_border(bot, pos)
            || (game_mode == GameMode::Adventure
                && (clicked || mining_at != Some(pos))
                && crate::play::adventure::break_restricted(bot, pos))
    });
    let parked = refused && mining_at.is_some() && mining_at != target;
    PAUSE_MINING.store(parked, Ordering::Relaxed);
    let finished = break_finished(
        was_mining,
        mining_at.is_some(),
        bot.component::<MineDelay>().map_or(0, |d| d.0),
    );
    let waiting = BREAK_DELAY.load(Ordering::Relaxed);
    let (start, delay) = break_step(
        creative,
        clicked,
        waiting,
        finished,
        mining_at,
        target.filter(|_| !refused && (held || !gone)),
    );
    let counting = finished || waiting > 0;
    let started = target.filter(|_| start && clicked && !creative);
    let delay = if clicked && !creative && target.is_some() {
        delay_after_click(delay, || {
            started.is_some_and(|pos| breaks_at_once(bot, pos))
        })
    } else {
        delay
    };
    BREAK_DELAY.store(delay, Ordering::Relaxed);
    MINING_WAITS.store(counting && !creative, Ordering::Relaxed);
    let hold_in_tick =
        start && !clicked && hand_held && !creative && !forced_face && mining_at.is_none();
    HOLD_TO_MINE.store(hold_in_tick, Ordering::Relaxed);
    if start && !hold_in_tick {
        let pos = hit
            .expect("break_step only starts when there is a target")
            .block_pos;
        if forced_face {
            let face = hit.expect("checked above").direction;
            bot.start_mining_with_face(pos, face, !clicked);
        } else {
            bot.start_mining_with(pos, !clicked);
        }
    }

    let owed_punch =
        hit.is_some() && !hold_in_tick && !start && (clicked || (counting && mining_at.is_none()));
    if owed_punch {
        send_punch(bot);
    }
    if start || (mining_at.is_some() && !parked) || owed_punch {
        swing_mining(bot, shared);
    }
    started
}

fn is_air(bot: &Client, pos: BlockPos) -> bool {
    bot.world()
        .ok()
        .and_then(|w| w.read().get_block_state(pos))
        .is_some_and(|s| s.is_air())
}

fn breaks_at_once(bot: &Client, pos: BlockPos) -> bool {
    azalea::mining::breaks_at_once(&bot.ecs.read(), bot.entity, pos)
}

fn place_step(
    game_mode: GameMode,
    clicked: bool,
    held: bool,
    delay: u32,
    already_using: bool,
    use_item: impl FnOnce() -> bool,
) -> (bool, u32) {
    let delay = delay.saturating_sub(1);
    if already_using {
        return (false, delay);
    }
    if !clicked && !(held && delay == 0) {
        return (false, delay);
    }

    let used = use_item();
    let swing = used && game_mode != GameMode::Spectator;
    (swing, RIGHT_CLICK_DELAY)
}

#[allow(clippy::too_many_arguments)]
fn apply_place(
    bot: &Client,
    shared: &SharedMutex,
    held: bool,
    clicked: bool,
    hands_busy: bool,
    confirmed: bool,
    was_using: bool,
    started: Option<BlockPos>,
) {
    let game_mode = game_mode(bot).unwrap_or(GameMode::Survival);
    #[cfg(lua_mods)]
    let offered = clicked && !hands_busy && !was_using;
    #[cfg(lua_mods)]
    if offered && crate::modules::script::use_item(bot, shared) {
        updating_using_item(bot, shared);
        return;
    }
    let mut swung = InteractionHand::Main;
    let mut fast = None;
    let (swing, delay) = place_step(
        game_mode,
        clicked,
        held && confirmed,
        PLACE_DELAY.load(Ordering::Relaxed),
        was_using,
        || {
            if hands_busy || bot.is_mining() || started.is_some_and(|pos| !breaks_at_once(bot, pos))
            {
                return false;
            }
            #[cfg(lua_mods)]
            if !offered && crate::modules::script::use_item(bot, shared) {
                return false;
            }
            let secondary_use = shared.lock().unwrap().move_flags & crate::session::MOVE_SNEAK != 0;
            let hit = bot.hit_result().ok();
            let click = Click {
                hit: hit.as_ref(),
                secondary_use,
                fresh: clicked,
                spectator: game_mode == GameMode::Spectator,
            };
            for hand in InteractionHand::BOTH {
                if !crate::client::tracking::items_enabled() && held_item_kind(bot, hand).is_some()
                {
                    return false;
                }
                let repeat = crate::modules::fast_use::repeat_delay(|| held_item_kind(bot, hand));
                if hand == InteractionHand::Main {
                    fast = repeat;
                }
                if let Used::Done { swing } = use_hand(bot, shared, hand, &click) {
                    fast = repeat;
                    swung = hand;
                    return swing;
                }
            }
            false
        },
    );
    PLACE_DELAY.store(fast.unwrap_or(delay), Ordering::Relaxed);
    if swing {
        swing_hand(bot, shared, swung);
    }
    updating_using_item(bot, shared);
}

struct Click<'a> {
    hit: Option<&'a HitResult>,
    secondary_use: bool,
    fresh: bool,
    spectator: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Used {
    Pass,
    Done { swing: bool },
}

fn anti_drop_use(bot: &Client, hand: InteractionHand, hit: Option<&HitResult>) -> bool {
    use azalea_registry::builtin::{BlockKind, EntityKind};

    let Some(stack) = hand_stack(bot, hand) else {
        return false;
    };
    if !crate::modules::inventory_tweaks::guards_frames(stack.kind) {
        return false;
    }
    match hit {
        Some(HitResult::Entity(h)) => bot
            .entity_component::<azalea::entity::EntityKindComponent>(h.entity)
            .is_ok_and(|k| matches!(**k, EntityKind::ItemFrame | EntityKind::GlowItemFrame)),
        Some(HitResult::Block(h)) if !h.miss && hand == InteractionHand::Main => bot
            .world()
            .ok()
            .and_then(|w| w.read().get_block_state(h.block_pos))
            .is_some_and(|s| s.as_block_kind() == BlockKind::DecoratedPot),
        _ => false,
    }
}

fn use_hand(bot: &Client, shared: &SharedMutex, hand: InteractionHand, click: &Click) -> Used {
    if anti_drop_use(bot, hand, click.hit) {
        return Used::Done { swing: false };
    }
    if predict_place(bot, shared, click.secondary_use, hand) {
        consume_held_item(bot, hand);
        item_used(shared, hand);
        return Used::Done { swing: true };
    }
    let block_takes_it = matches!(click.hit, Some(HitResult::Block(hit))
        if !hit.miss && !click.spectator && used_block_interaction(bot, shared, hit, hand, click.secondary_use));
    let entity_first = matches!(click.hit, Some(HitResult::Entity(_)));
    if !block_takes_it && !entity_first && predict_bucket_use(bot, shared, hand) {
        item_used(shared, hand);
        return Used::Done { swing: true };
    }
    let stack = hand_stack(bot, hand);
    match click.hit {
        Some(HitResult::Entity(hit)) => {
            let block = bot
                .entity_component::<azalea::entity::Position>(hit.entity)
                .map(|pos| pos.to_block_pos_floor());
            if block.is_ok_and(|block| !within_border(bot, block)) {
                return Used::Done { swing: false };
            }
            let answer =
                if active_attack_range(bot).is_some() && !within_entity_range(bot, hit.entity) {
                    EntityUse::Pass
                } else {
                    interact_entity(bot, shared, hit, click, hand, stack.map(|s| s.kind))
                };
            match answer {
                EntityUse::Success => return Used::Done { swing: true },
                EntityUse::Unknown => return Used::Done { swing: false },
                EntityUse::Pass => {
                    if predict_bucket_use(bot, shared, hand) {
                        item_used(shared, hand);
                        return Used::Done { swing: true };
                    }
                }
            }
        }
        Some(HitResult::Block(hit)) if !hit.miss => {
            if !within_border(bot, hit.block_pos) {
                return Used::Done { swing: false };
            }
            let consumed = block_takes_it;
            if consumed {
                open_game_master_block(bot, shared, hit);
            }
            let anchor = if consumed {
                anchor_answer(bot, hit, hand)
            } else {
                None
            };
            if click.fresh {
                crate::modules::sign_writer::hand_click(hit.block_pos);
            }
            send_use_item_on(bot, hit, consumed, hand);
            #[cfg(feature = "audio")]
            if consumed && let Some(stack) = stack.as_ref().filter(|s| !s.on_cooldown) {
                use crate::play::player_sounds as sounds;
                if sounds::item_runs_past_block(bot, stack.kind, hit) {
                    sounds::item_used_on(
                        bot,
                        shared,
                        stack.kind,
                        hit,
                        axe_declines(bot, hand, click),
                    );
                }
                sounds::bottle_on_hive(bot, stack.kind, hit);
            }
            if let Some(answer) = anchor {
                let charged = matches!(answer, AnchorClick::Charge(_));
                if charged {
                    consume_held_item(bot, hand);
                    item_used(shared, hand);
                }
                return Used::Done { swing: charged };
            }
            if consumed {
                let light = bot
                    .world()
                    .ok()
                    .and_then(|w| w.read().get_block_state(hit.block_pos))
                    .is_some_and(|s| {
                        s.as_block_kind() == azalea_registry::builtin::BlockKind::Light
                    });
                return Used::Done { swing: !light };
            }
            if click.spectator {
                return Used::Done { swing: false };
            }
            if let Some(stack) = stack
                && !stack.on_cooldown
            {
                #[cfg(feature = "audio")]
                crate::play::player_sounds::item_used_on(
                    bot,
                    shared,
                    stack.kind,
                    hit,
                    axe_declines(bot, hand, click),
                );
                if stack.kind == ItemKind::FireworkRocket && !fall_flying(bot) {
                    return Used::Done { swing: true };
                }
                if stack.use_on_ends {
                    if stack.consumable && stack.use_duration > 0 {
                        start_use(bot, shared, hand, &stack);
                    }
                    return Used::Done { swing: false };
                }
            }
        }
        _ => {}
    }
    let missed = match click.hit {
        Some(HitResult::Block(hit)) => hit.miss,
        Some(HitResult::Entity(_)) => false,
        None => true,
    };
    if missed
        && !click.spectator
        && crate::modules::air_place::use_on_air(bot, shared, hand, fall_flying(bot))
    {
        return Used::Done { swing: false };
    }
    match stack {
        Some(stack) => use_item(bot, shared, hand, stack, click),
        None => Used::Pass,
    }
}

#[cfg(feature = "audio")]
fn axe_declines(bot: &Client, hand: InteractionHand, click: &Click) -> bool {
    use azalea_inventory::components::BlocksAttacks;

    hand == InteractionHand::Main
        && !click.secondary_use
        && bot
            .component::<azalea::entity::inventory::Inventory>()
            .is_ok_and(|inv| {
                inv.get_equipment(InteractionHand::Off.equipment())
                    .and_then(ItemStack::as_present)
                    .is_some_and(|off| off.get_component::<BlocksAttacks>().is_some())
            })
}

fn within_border(bot: &Client, pos: BlockPos) -> bool {
    bot.component::<azalea::world::WorldBorder>()
        .map_or(true, |b| b.is_within_block(pos))
}

fn interact_entity(
    bot: &Client,
    shared: &SharedMutex,
    hit: &azalea_core::hit_result::EntityHitResult,
    click: &Click,
    hand: InteractionHand,
    held: Option<ItemKind>,
) -> EntityUse {
    use azalea_protocol::packets::game::ServerboundInteract;

    let target = bot
        .entity_component::<azalea_core::entity_id::MinecraftEntityId>(hit.entity)
        .ok();
    let fed = target.as_ref().map(|id| id.0);
    let at = bot
        .entity_component::<azalea::entity::Position>(hit.entity)
        .ok();
    let sneak = bot
        .component::<azalea::physics::client_movement::ClientMovementState>()
        .is_ok_and(|m| m.trying_to_crouch);
    if let (Some(entity_id), Some(at)) = (target, at) {
        #[cfg(feature = "multiversion")]
        crate::protocol::hop::note_held_name_tag(
            hand == InteractionHand::Off,
            held == Some(ItemKind::NameTag),
        );
        crate::client::outbox::send(
            bot,
            ServerboundInteract {
                entity_id: *entity_id,
                hand: hand.packet(),
                location: azalea_core::delta::LpVec3::from(hit.location - **at),
                using_secondary_action: sneak,
            },
        );
    }

    if click.spectator {
        return EntityUse::Pass;
    }
    let Some(target) = entity_target(bot, hit.entity) else {
        return EntityUse::Unknown;
    };
    #[cfg(feature = "audio")]
    if let Some(item) = held {
        crate::play::player_sounds::dye_sheep(bot, hit.entity, item);
    }
    if target.kind == azalea_registry::builtin::EntityKind::CommandBlockMinecart {
        if !can_use_game_master_blocks(bot, shared) {
            return EntityUse::Pass;
        }
        open_command_minecart(bot, shared, hit.entity);
        return EntityUse::Success;
    }
    if let Some(id) = fed {
        crate::modules::auto_breed::note_feed(bot, id, target.kind, held);
    }
    entity_use(target, click.secondary_use, held)
}

#[derive(Clone, Copy, Debug)]
struct EntityTarget {
    kind: azalea_registry::builtin::EntityKind,
    has_riders: bool,
    out_of_control_ticks: Option<f32>,
}

fn entity_target(bot: &Client, entity: azalea::ecs::entity::Entity) -> Option<EntityTarget> {
    use azalea::entity::dimensions::EntityDimensions;
    use azalea::entity::{EntityKindComponent, Position};
    use azalea_core::entity_id::MinecraftEntityId;

    let (kind, pos, id) = {
        let ecs = bot.ecs.read();
        (
            **ecs.get::<EntityKindComponent>(entity)?,
            **ecs.get::<Position>(entity)?,
            ecs.get::<MinecraftEntityId>(entity)?.0,
        )
    };
    let has_riders = crate::client::tracking::passengers()
        .lock()
        .unwrap()
        .get(&id)
        .is_some_and(|riders| !riders.is_empty());
    let counted = crate::client::tracking::entity_anims()
        .lock()
        .unwrap()
        .get(&id)
        .filter(|a| a.kind == kind)
        .map(|a| a.out_of_control_ticks());
    let out_of_control_ticks = counted.or_else(|| {
        let under_water = crate::play::riding::Hull::of(kind).is_some() && {
            let hull = EntityDimensions::from(kind).make_bounding_box(pos);
            bot.world()
                .is_ok_and(|world| crate::play::riding::hull_under_water(&world.read(), &hull))
        };
        (!under_water).then_some(0.0)
    });
    Some(EntityTarget {
        kind,
        has_riders,
        out_of_control_ticks,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EntityUse {
    Success,
    Pass,
    Unknown,
}

fn entity_use(target: EntityTarget, secondary_use: bool, held: Option<ItemKind>) -> EntityUse {
    use azalea_registry::builtin::EntityKind;

    let boat = crate::play::riding::Hull::of(target.kind).is_some();
    if !boat && target.kind != EntityKind::Minecart {
        return other_entity_use(target.kind, held);
    }
    if matches!(held, Some(ItemKind::Lead | ItemKind::Shears)) {
        return EntityUse::Unknown;
    }
    if secondary_use {
        return EntityUse::Pass;
    }
    if boat {
        match target.out_of_control_ticks {
            None => return EntityUse::Unknown,
            Some(ticks) if ticks >= 60.0 => return EntityUse::Pass,
            Some(_) => {}
        }
    } else if target.has_riders {
        return EntityUse::Pass;
    }
    EntityUse::Success
}

fn other_entity_use(
    kind: azalea_registry::builtin::EntityKind,
    held: Option<ItemKind>,
) -> EntityUse {
    use crate::client::recipes::item_in_tag;
    use azalea_registry::builtin::EntityKind as E;

    if kind == E::Player {
        return if held == Some(ItemKind::Shears) {
            EntityUse::Unknown
        } else {
            EntityUse::Pass
        };
    }
    if matches!(
        kind,
        E::Horse
            | E::Donkey
            | E::Mule
            | E::Llama
            | E::TraderLlama
            | E::ZombieHorse
            | E::SkeletonHorse
            | E::Camel
            | E::CamelHusk
            | E::Pig
            | E::Strider
            | E::Nautilus
            | E::ZombieNautilus
            | E::HappyGhast
            | E::Wolf
            | E::Cat
            | E::Parrot
            | E::Panda
            | E::Allay
            | E::CopperGolem
            | E::Villager
            | E::WanderingTrader
            | E::ArmorStand
            | E::ItemFrame
            | E::GlowItemFrame
            | E::LeashKnot
            | E::Cushion
            | E::Interaction
            | E::ChestMinecart
            | E::FurnaceMinecart
            | E::HopperMinecart
            | E::TntMinecart
            | E::SpawnerMinecart
            | E::CommandBlockMinecart
    ) {
        return EntityUse::Unknown;
    }
    let Some(item) = held else {
        return EntityUse::Pass;
    };
    let id = item.to_str();
    if matches!(
        item,
        ItemKind::Lead | ItemKind::Shears | ItemKind::NameTag | ItemKind::Saddle
    ) || id.ends_with("_spawn_egg")
        || id.ends_with("_harness")
        || id.ends_with("nautilus_armor")
    {
        return EntityUse::Unknown;
    }
    let food =
        |tag: &str| item == ItemKind::GoldenDandelion || item_in_tag(tag, item) != Some(false);
    let claimed = match kind {
        E::Cow => item == ItemKind::Bucket || food("cow_food"),
        E::Mooshroom => {
            item == ItemKind::Bowl
                || item_in_tag("small_flowers", item) != Some(false)
                || food("cow_food")
        }
        E::Sheep => id.ends_with("_dye") || food("sheep_food"),
        E::Goat => item == ItemKind::Bucket || food("goat_food"),
        E::Chicken => food("chicken_food"),
        E::Rabbit => food("rabbit_food"),
        E::Fox => food("fox_food"),
        E::Frog => food("frog_food"),
        E::Turtle => food("turtle_food"),
        E::Sniffer => food("sniffer_food"),
        E::Hoglin => food("hoglin_food"),
        E::Bee => food("bee_food"),
        E::Ocelot => food("ocelot_food"),
        E::Armadillo => item == ItemKind::Brush || food("armadillo_food"),
        E::Axolotl => item == ItemKind::WaterBucket || food("axolotl_food"),
        E::Cod | E::Salmon | E::Pufferfish | E::TropicalFish => item == ItemKind::WaterBucket,
        E::Tadpole => matches!(
            item,
            ItemKind::WaterBucket | ItemKind::SlimeBall | ItemKind::GoldenDandelion
        ),
        E::Dolphin => item_in_tag("fishes", item) != Some(false),
        E::IronGolem => item == ItemKind::IronIngot,
        E::Creeper => matches!(item, ItemKind::FlintAndSteel | ItemKind::FireCharge),
        E::ZombieVillager => item == ItemKind::GoldenApple,
        E::Piglin => item == ItemKind::GoldIngot,
        _ => false,
    };
    if claimed {
        EntityUse::Unknown
    } else {
        EntityUse::Pass
    }
}

fn use_item(
    bot: &Client,
    shared: &SharedMutex,
    hand: InteractionHand,
    stack: HandStack,
    click: &Click,
) -> Used {
    if click.spectator {
        return Used::Pass;
    }
    send_use_item(bot, hand);
    if stack.on_cooldown {
        return Used::Pass;
    }
    if stack.kind == ItemKind::Trident && !crate::play::riptide::can_start_use(bot, hand) {
        return Used::Pass;
    }
    let used = if stack.use_duration > 0 && stack.kind != ItemKind::Brush {
        if !start_use(bot, shared, hand, &stack) {
            return Used::Pass;
        }
        #[cfg(feature = "audio")]
        if stack.kind == ItemKind::Spyglass {
            crate::play::player_sounds::spyglass(bot, true);
        }
        Used::Done {
            swing: is_bundle(stack.kind),
        }
    } else {
        let used = match instant_use(bot, hand, &stack) {
            Used::Pass => return Used::Pass,
            used => used,
        };
        if stack.consumable
            && let Some(consume) = hand_consumption(bot, hand).filter(|c| c.ticks <= 0)
        {
            crate::play::item_use::emit_local(
                bot,
                shared,
                stack.kind,
                &consume,
                crate::play::item_use::FINISH_PARTICLES,
            );
        }
        used
    };
    if stack.kind == ItemKind::WritableBook && click.fresh {
        open_book_editor(bot, shared, hand);
    }
    item_used(shared, hand);
    used
}

fn start_use(bot: &Client, shared: &SharedMutex, hand: InteractionHand, stack: &HandStack) -> bool {
    if stack.needs_appetite && !can_eat(bot) {
        return false;
    }
    start_using_item(
        stack.kind,
        stack.use_duration,
        hand,
        hand_consumption(bot, hand),
    );
    crate::play::spear::charge_started(bot, shared, hand);
    true
}

fn hand_consumption(bot: &Client, hand: InteractionHand) -> Option<Consumption> {
    let inventory = bot
        .component::<azalea::entity::inventory::Inventory>()
        .ok()?;
    inventory
        .get_equipment(hand.equipment())?
        .as_present()
        .and_then(Consumption::of)
}

fn fall_flying(bot: &Client) -> bool {
    bot.component::<azalea::entity::metadata::FallFlying>()
        .is_ok_and(|f| f.0)
}

fn can_eat(bot: &Client) -> bool {
    if bot
        .component::<azalea::entity::PlayerAbilities>()
        .is_ok_and(|abilities| abilities.invulnerable)
    {
        return true;
    }
    bot.hunger().is_ok_and(|hunger| hunger.food < 20)
}

#[derive(Clone, Copy)]
struct HandStack {
    kind: ItemKind,
    use_duration: i32,
    consumable: bool,
    needs_appetite: bool,
    swappable: bool,
    on_cooldown: bool,
    use_on_ends: bool,
}

fn hand_stack(bot: &Client, hand: InteractionHand) -> Option<HandStack> {
    use azalea_inventory::components::{Consumable, Equippable, Food};

    let inventory = bot
        .component::<azalea::entity::inventory::Inventory>()
        .ok()?;
    let ItemStack::Present(data) = inventory.get_equipment(hand.equipment())? else {
        return None;
    };
    Some(HandStack {
        kind: data.kind,
        use_duration: use_duration(data),
        consumable: crate::items::component::<Consumable>(data).is_some(),
        needs_appetite: data
            .get_component::<Food>()
            .is_some_and(|f| !f.can_always_eat),
        swappable: data
            .get_component::<Equippable>()
            .is_some_and(|e| e.swappable),
        on_cooldown: crate::client::cooldowns::stack_percent(data) > 0,
        use_on_ends: data.known_kind().is_some_and(use_on_ends),
    })
}

fn use_on_ends(kind: ItemKind) -> bool {
    use ItemKind as I;
    if matches!(kind, I::LilyPad | I::Frogspawn) {
        return false;
    }
    let id = item_path(kind);
    matches!(
        kind,
        I::Painting
            | I::ItemFrame
            | I::GlowItemFrame
            | I::EndCrystal
            | I::Brush
            | I::FlintAndSteel
            | I::ArmorStand
            | I::FireCharge
            | I::DebugStick
    ) || id.ends_with("_spawn_egg")
        || id.ends_with("minecart")
        || crate::items::placed::placed_block(id).is_some()
}

fn instant_use(bot: &Client, hand: InteractionHand, stack: &HandStack) -> Used {
    use ItemKind as I;
    use azalea::block::fluid_state::{FluidKind, FluidState};
    use azalea::physics::clip::FluidPickType as Fluid;

    const SUCCESS: Used = Used::Done { swing: true };
    const CONSUME: Used = Used::Done { swing: false };
    let pass_unless = |done: bool, used: Used| if done { used } else { Used::Pass };
    let fluid_at = |state: Option<BlockState>| {
        state.map_or(FluidState::from(BlockState::AIR), FluidState::from)
    };

    let id = item_path(stack.kind);
    match stack.kind {
        I::CarrotOnAStick | I::WarpedFungusOnAStick => Used::Pass,
        I::FireworkRocket => pass_unless(fall_flying(bot), SUCCESS),
        I::EnderEye => pass_unless(
            !pov_hit(bot, Fluid::None)
                .is_some_and(|state| crate::blocks::block_name(state) == "end_portal_frame"),
            CONSUME,
        ),
        I::Bow => {
            if !has_ammo(bot, false) {
                return Used::Pass;
            }
            start_using_item(stack.kind, HELD_INDEFINITELY, hand, None);
            CONSUME
        }
        I::Crossbow => {
            if !crossbow_charged(bot, hand) {
                if !has_ammo(bot, true) {
                    return Used::Pass;
                }
                start_using_item(stack.kind, HELD_INDEFINITELY, hand, None);
            }
            CONSUME
        }
        I::Bucket => pass_unless(
            fluid_at(pov_hit(bot, Fluid::SourceOnly)).is_source(),
            SUCCESS,
        ),
        I::WaterBucket
        | I::LavaBucket
        | I::PufferfishBucket
        | I::SalmonBucket
        | I::CodBucket
        | I::TropicalFishBucket
        | I::AxolotlBucket
        | I::TadpoleBucket => pass_unless(pov_hit(bot, Fluid::None).is_some(), SUCCESS),
        I::GlassBottle => {
            let fills = fluid_at(pov_hit(bot, Fluid::SourceOnly)).kind == FluidKind::Water;
            #[cfg(feature = "audio")]
            if fills {
                crate::play::player_sounds::bottle_filled(bot);
            }
            pass_unless(fills, SUCCESS)
        }
        I::WritableBook
        | I::WrittenBook
        | I::WindCharge
        | I::SplashPotion
        | I::LingeringPotion
        | I::KnowledgeBook
        | I::Snowball
        | I::Map
        | I::Egg
        | I::BlueEgg
        | I::BrownEgg
        | I::FishingRod
        | I::ExperienceBottle
        | I::EnderPearl => SUCCESS,
        I::GoatHorn => {
            #[cfg(feature = "audio")]
            crate::play::player_sounds::goat_horn(bot, hand);
            start_using_item(stack.kind, 140, hand, None);
            CONSUME
        }
        _ if id.ends_with("_boat") || id.ends_with("_raft") => pass_unless(boat_fits(bot), SUCCESS),
        _ if id.ends_with("_spawn_egg") => {
            pass_unless(pov_hit(bot, Fluid::SourceOnly).is_some(), SUCCESS)
        }
        _ if stack.consumable => pass_unless(!stack.needs_appetite || can_eat(bot), CONSUME),
        _ if stack.swappable => SUCCESS,
        _ => Used::Pass,
    }
}

fn pov_hit(bot: &Client, fluid: azalea::physics::clip::FluidPickType) -> Option<BlockState> {
    let hit = pov_block_hit(bot, fluid)?;
    bot.world().ok()?.read().get_block_state(hit.block_pos)
}

fn boat_fits(bot: &Client) -> bool {
    use azalea::ecs::prelude::{Query, Res};
    use azalea::ecs::system::SystemState;
    use azalea::entity::dimensions::EntityDimensions;
    use azalea::entity::{EntityKindComponent, LookDirection, Physics, view_vector};
    use azalea::interact::pick::{MaybePickableEntityQuery, PickBoxQuery};
    use azalea::physics::collision::BorderSource;
    use azalea::physics::collision::Shapes;
    use azalea::physics::collision::entity_collisions::{
        AabbQuery, VehicleCollidableQuery, get_entities, get_entity_collisions_matching,
    };
    use azalea::physics::collision::world_collisions::{
        PowderSnowCollision, get_block_collisions_for,
    };
    use azalea::world::{WorldBorder, WorldName, Worlds};
    use azalea_registry::builtin::EntityKind;

    const RANGE: f64 = 5.0;

    let Some(hit) = pov_block_hit(bot, azalea::physics::clip::FluidPickType::Any) else {
        return false;
    };
    let Ok(eye) = bot.eye_position() else {
        return false;
    };
    let mut ecs = bot.ecs.write();
    let mut state = SystemState::<(
        Query<(&WorldName, &Physics, &LookDirection, Option<&WorldBorder>)>,
        Res<Worlds>,
        AabbQuery,
        MaybePickableEntityQuery,
        PickBoxQuery,
        VehicleCollidableQuery,
    )>::new(&mut ecs);
    let Ok((local, worlds, aabb_query, pickable, pick_boxes, collidable)) = state.get(&ecs) else {
        return false;
    };
    let Ok((name, physics, look, border)) = local.get(bot.entity) else {
        return false;
    };
    let Some(world) = worlds.get(name) else {
        return false;
    };
    let world = world.read();

    let search = physics
        .bounding_box
        .expand_towards(view_vector(*look) * RANGE)
        .inflate_all(1.0);
    let is_pickable = |e: azalea::ecs::entity::Entity| {
        pickable
            .get(e)
            .is_ok_and(|(stand, arrow)| stand.is_none_or(|s| !s.0) && arrow.is_none_or(|a| !a.0))
    };
    let in_entity = get_entities(&world, Some(bot.entity), &search, &is_pickable, &aabb_query)
        .into_iter()
        .any(|(e, aabb)| {
            let aabb = pick_boxes.get(e).map_or(aabb, |b| b.0);
            let kind = ecs.get::<EntityKindComponent>(e).map(|k| **k);
            let radius = match kind {
                Some(EntityKind::Arrow | EntityKind::SpectralArrow | EntityKind::Trident) => {
                    return false;
                }
                Some(
                    EntityKind::Fireball
                    | EntityKind::WindCharge
                    | EntityKind::BreezeWindCharge
                    | EntityKind::ShulkerBullet,
                ) => 1.0,
                _ => 0.0,
            };
            aabb.inflate_all(radius).contains(eye)
        });
    if in_entity {
        return false;
    }

    let at = hit.location;
    let boat = EntityDimensions::from(EntityKind::OakBoat).make_bounding_box(at);
    let context = PowderSnowCollision {
        entity_bottom: boat.min.y,
        has_entity: true,
        ..Default::default()
    };
    if get_block_collisions_for(&world, &boat, context)
        .iter()
        .any(|shape| !shape.is_empty())
    {
        return false;
    }
    let pushes = |e: azalea::ecs::entity::Entity| collidable.get(e).is_ok();
    if !get_entity_collisions_matching(&world, &boat, None, &aabb_query, &pushes).is_empty() {
        return false;
    }
    BorderSource::at(border, at.x, at.z)
        .and_then(|b| b.collision(&boat))
        .is_none_or(|wall| !Shapes::matches_anywhere(&wall, &(&boat).into(), |a, b| a && b))
}

fn main_hand_kind(bot: &Client) -> ItemKind {
    bot.component::<azalea::entity::inventory::Inventory>()
        .map(|inv| inv.held_item().kind())
        .unwrap_or(ItemKind::Air)
}

pub(crate) fn pov_block_hit(
    bot: &Client,
    fluid: azalea::physics::clip::FluidPickType,
) -> Option<BlockHitResult> {
    use azalea::physics::clip::{BlockShapeType, ClipContext, clip};

    let eye = bot.eye_position().ok()?;
    let look = *bot.component::<azalea::entity::LookDirection>().ok()?;
    let range = bot
        .component::<azalea::entity::Attributes>()
        .ok()?
        .block_interaction_range
        .calculate();
    let held_item = main_hand_kind(bot);
    let world = bot.world().ok()?;
    let world = world.read();
    let hit = clip(
        &world.chunks,
        ClipContext {
            from: eye,
            to: eye + azalea::entity::view_vector(look) * range,
            block_shape_type: BlockShapeType::Outline,
            fluid_pick_type: fluid,
            held_item,
            entity: None,
        },
    );
    (!hit.miss).then_some(hit)
}

pub(crate) fn has_ammo(bot: &Client, fireworks: bool) -> bool {
    if bot
        .component::<azalea::entity::PlayerAbilities>()
        .is_ok_and(|a| a.instant_break)
    {
        return true;
    }
    let Ok(inventory) = bot.component::<azalea::entity::inventory::Inventory>() else {
        return false;
    };
    let selected = inventory.selected_hotbar_slot;
    let in_hand = |i: usize| {
        i == InteractionHand::Main.menu_slot(selected)
            || i == InteractionHand::Off.menu_slot(selected)
    };
    (9..=45).any(|i| match inventory.inventory_menu.slot(i) {
        Some(ItemStack::Present(data)) => {
            matches!(
                data.kind,
                ItemKind::Arrow | ItemKind::TippedArrow | ItemKind::SpectralArrow
            ) || (fireworks && data.kind == ItemKind::FireworkRocket && in_hand(i))
        }
        _ => false,
    })
}

fn crossbow_charged(bot: &Client, hand: InteractionHand) -> bool {
    use azalea_inventory::components::ChargedProjectiles;

    bot.component::<azalea::entity::inventory::Inventory>()
        .is_ok_and(|inventory| {
            inventory
                .get_equipment(hand.equipment())
                .is_some_and(|stack| {
                    stack
                        .get_component::<ChargedProjectiles>()
                        .is_some_and(|c| !c.items.is_empty())
                })
        })
}

pub(crate) fn is_using_item() -> bool {
    USE_ITEM.lock().unwrap().started
}

pub(crate) fn use_ticks(kind: ItemKind) -> Option<i32> {
    let use_item = USE_ITEM.lock().unwrap();
    (use_item.started && use_item.item == Some(kind))
        .then(|| use_item.duration - use_item.remaining)
}

pub(crate) fn using_hand() -> Option<InteractionHand> {
    let use_item = USE_ITEM.lock().unwrap();
    use_item.started.then_some(use_item.hand)
}

fn start_using_item(
    kind: ItemKind,
    duration: i32,
    hand: InteractionHand,
    consume: Option<Consumption>,
) {
    let mut use_item = USE_ITEM.lock().unwrap();
    if use_item.started {
        return;
    }
    use_item.started = true;
    use_item.item = Some(kind);
    use_item.consume = consume;
    use_item.remaining = duration;
    use_item.duration = duration;
    use_item.hand = hand;
}

fn stop_using_item() {
    let mut use_item = USE_ITEM.lock().unwrap();
    *use_item = UseItem {
        hand: use_item.hand,
        ..UseItem::IDLE
    };
}

pub(crate) fn note_use_completed() {
    USE_COMPLETED.store(true, Ordering::Relaxed);
}

fn complete_using_item(bot: &Client, shared: &SharedMutex) {
    let (item, consume, hand) = {
        let mut use_item = USE_ITEM.lock().unwrap();
        if !use_item.started {
            return;
        }
        (use_item.item, use_item.consume.take(), use_item.hand)
    };
    let (Some(kind), Some(consume)) = (item, consume) else {
        #[cfg(feature = "audio")]
        if item == Some(ItemKind::Spyglass) {
            crate::play::player_sounds::spyglass(bot, false);
        }
        stop_using_item();
        return;
    };
    crate::play::item_use::emit_local(
        bot,
        shared,
        kind,
        &consume,
        crate::play::item_use::FINISH_PARTICLES,
    );
    let more_left = bot
        .component::<azalea::entity::inventory::Inventory>()
        .is_ok_and(|inventory| {
            inventory
                .get_equipment(hand.equipment())
                .and_then(ItemStack::as_present)
                .is_some_and(|held| held.kind == kind && held.count > 1)
        });
    if more_left {
        stop_using_item();
    }
}

fn release_using_item(bot: &Client) {
    crate::client::outbox::send(
        bot,
        ServerboundPlayerAction {
            action: Action::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            direction: Direction::Down,
            seq: 0,
        },
    );
    let (item, remaining, hand) = {
        let use_item = USE_ITEM.lock().unwrap();
        (use_item.item, use_item.remaining, use_item.hand)
    };
    if item == Some(ItemKind::Trident) && held_item_kind(bot, hand) == item {
        crate::play::riptide::release(bot, hand, HELD_INDEFINITELY - remaining);
    }
    #[cfg(feature = "audio")]
    if item == Some(ItemKind::Spyglass) && held_item_kind(bot, hand) == item {
        crate::play::player_sounds::spyglass(bot, false);
    }
    stop_using_item();
}

fn updating_using_item(bot: &Client, shared: &SharedMutex) {
    let (started, item, hand) = {
        let use_item = USE_ITEM.lock().unwrap();
        (use_item.started, use_item.item, use_item.hand)
    };
    if !started {
        return;
    }
    if held_item_kind(bot, hand) != item {
        stop_using_item();
        return;
    }
    let (due, _remaining) = {
        let mut use_item = USE_ITEM.lock().unwrap();
        let remaining = use_item.remaining;
        use_item.remaining -= 1;
        let due = use_item
            .consume
            .as_ref()
            .filter(|consume| consume.should_emit(remaining))
            .cloned();
        (due, remaining)
    };
    #[cfg(feature = "audio")]
    if item == Some(ItemKind::Brush)
        && _remaining >= 0
        && (BRUSH_USE_DURATION - _remaining + 1) % 10 == 5
        && let Some(hit) = block_hit(bot)
        && let Ok(world) = bot.world()
        && let Some(state) = world.read().get_block_state(hit.block_pos)
    {
        crate::play::player_sounds::brush_stroke(state, hit.block_pos);
    }
    #[cfg(feature = "audio")]
    if item.is_some_and(is_bundle)
        && _remaining > 0
        && (_remaining == BUNDLE_USE_DURATION
            || (_remaining < BUNDLE_USE_DURATION - 10 && _remaining % 2 == 0))
    {
        crate::play::player_sounds::bundle_drop(bot, hand, _remaining == BUNDLE_USE_DURATION);
    }
    if let (Some(consume), Some(kind)) = (due, item) {
        crate::play::item_use::emit_local(
            bot,
            shared,
            kind,
            &consume,
            crate::play::item_use::USE_TICK_PARTICLES,
        );
    }
}

fn sync_server_using_item(bot: &Client, shared: &SharedMutex) {
    let completed = USE_COMPLETED.swap(false, Ordering::Relaxed);
    if completed {
        complete_using_item(bot, shared);
    }
    let server_using = bot
        .component::<azalea::entity::metadata::AbstractLivingUsingItem>()
        .map(|using| using.0)
        .unwrap_or(false);
    if SERVER_USING_ITEM.swap(server_using, Ordering::Relaxed) == server_using {
        return;
    }
    match (server_using, is_using_item()) {
        (true, false) if !completed => {
            let hand = if bot
                .component::<azalea::entity::metadata::AbstractLivingUsingOffhand>()
                .is_ok_and(|off| off.0)
            {
                InteractionHand::Off
            } else {
                InteractionHand::Main
            };
            if let Some(stack) = hand_stack(bot, hand) {
                start_using_item(
                    stack.kind,
                    stack.use_duration,
                    hand,
                    hand_consumption(bot, hand),
                );
            }
        }
        (false, true) => stop_using_item(),
        _ => {}
    }
}

#[inline]
pub(crate) fn game_mode(bot: &Client) -> Option<GameMode> {
    bot.component::<GameMode>().map(|gm| *gm).ok()
}

fn held_item_kind(bot: &Client, hand: InteractionHand) -> Option<ItemKind> {
    let inventory = bot
        .component::<azalea::entity::inventory::Inventory>()
        .ok()?;
    match inventory.get_equipment(hand.equipment())? {
        ItemStack::Present(data) => Some(data.kind),
        ItemStack::Empty => None,
    }
}

pub(crate) fn use_duration(held: &azalea_inventory::ItemStackData) -> i32 {
    use crate::items::component;
    use azalea_inventory::components::{BlocksAttacks, KineticWeapon};

    match held.kind {
        ItemKind::Trident => return HELD_INDEFINITELY,
        ItemKind::Spyglass => return SPYGLASS_USE_DURATION,
        ItemKind::Brush => return BRUSH_USE_DURATION,
        ItemKind::Bow | ItemKind::Crossbow | ItemKind::GoatHorn | ItemKind::EnderEye => return 0,
        kind if is_bundle(kind) => return BUNDLE_USE_DURATION,
        _ => {}
    }
    if let Some(consume) = Consumption::of(held) {
        return consume.ticks;
    }
    if component::<BlocksAttacks>(held).is_some() || component::<KineticWeapon>(held).is_some() {
        HELD_INDEFINITELY
    } else {
        0
    }
}

const SPYGLASS_USE_DURATION: i32 = 1200;
const BRUSH_USE_DURATION: i32 = 200;
const BUNDLE_USE_DURATION: i32 = 200;

fn is_bundle(kind: ItemKind) -> bool {
    azalea_inventory::bundle::is_bundle(kind)
}

const HELD_INDEFINITELY: i32 = 72000;

fn send_use_item_on(bot: &Client, hit: &BlockHitResult, interacted: bool, hand: InteractionHand) {
    use azalea_protocol::packets::game::s_use_item_on::ServerboundUseItemOn;

    let Some(seq) = next_sequence(bot) else {
        return;
    };
    if interacted {
        predict_open_toggle(bot, hit);
        predict_anchor(bot, hit, hand);
    }
    crate::modules::threats::note_use(hit);
    crate::client::outbox::send(
        bot,
        ServerboundUseItemOn {
            hand: hand.packet(),
            block_hit: hit.into(),
            seq,
        },
    );
}

#[cfg(lua_mods)]
pub(crate) fn place_at(
    bot: &Client,
    hit: &BlockHitResult,
    offhand: bool,
    slot: Option<u8>,
    sneak: bool,
) {
    use azalea::movement::LastSentInput;
    use azalea_protocol::packets::game::{
        s_interact::InteractionHand, s_player_input::ServerboundPlayerInput,
        s_use_item_on::ServerboundUseItemOn,
    };

    if let Some(slot) = slot {
        select_hotbar_slot(bot, slot);
    }
    let input = bot
        .component::<LastSentInput>()
        .map(|i| i.0.clone())
        .unwrap_or_default();
    let press = sneak && !input.shift;
    if press {
        crate::client::outbox::send(
            bot,
            ServerboundPlayerInput {
                shift: true,
                ..input.clone()
            },
        );
    }
    if let Some(seq) = next_sequence(bot) {
        crate::client::outbox::send(
            bot,
            ServerboundUseItemOn {
                hand: if offhand {
                    InteractionHand::OffHand
                } else {
                    InteractionHand::MainHand
                },
                block_hit: hit.into(),
                seq,
            },
        );
    }
    if press {
        crate::client::outbox::send(bot, input);
    }
}

fn predict_open_toggle(bot: &Client, hit: &BlockHitResult) {
    if bot.is_mining() {
        return;
    }
    if game_mode(bot) == Some(GameMode::Spectator) {
        return;
    }
    let Ok(world) = bot.world() else {
        return;
    };

    #[cfg(feature = "audio")]
    {
        let clicked = world.read().get_block_state(hit.block_pos);
        let may_build = game_mode(bot) != Some(GameMode::Adventure);
        if let Some(clicked) = clicked {
            crate::play::player_sounds::block_used(clicked, hit.block_pos, may_build);
        }
    }

    let writes = {
        let world = world.read();
        let Some(old) = world.get_block_state(hit.block_pos) else {
            return;
        };
        let Some(new) = crate::play::placement::toggled_open(old) else {
            return;
        };
        let mut writes = vec![(hit.block_pos, old, new)];
        if let Some(other) = crate::play::placement::door_other_half(old, new, hit.block_pos, |p| {
            world.get_block_state(p)
        }) {
            writes.push(other);
        }
        writes
    };
    write_predicted(bot, &writes);
}

fn anchor_answer(bot: &Client, hit: &BlockHitResult, hand: InteractionHand) -> Option<AnchorClick> {
    let state = bot
        .world()
        .ok()
        .and_then(|w| w.read().get_block_state(hit.block_pos))?;
    if state.as_block_kind() != azalea_registry::builtin::BlockKind::RespawnAnchor {
        return None;
    }
    let (held, offhand) = (
        held_item_kind(bot, hand),
        held_item_kind(bot, InteractionHand::Off),
    );
    crate::play::placement::anchor_click(state, hand == InteractionHand::Main, held, offhand)
}

fn predict_anchor(bot: &Client, hit: &BlockHitResult, hand: InteractionHand) {
    let new = match anchor_answer(bot, hit, hand) {
        Some(AnchorClick::Charge(new)) => new,
        Some(AnchorClick::Detonate) if crate::modules::safe_anchor::hides_blown() => {
            BlockState::AIR
        }
        _ => return,
    };
    if bot.is_mining() || game_mode(bot) == Some(GameMode::Spectator) {
        return;
    }
    let old = bot
        .world()
        .ok()
        .and_then(|w| w.read().get_block_state(hit.block_pos));
    if let Some(old) = old {
        write_predicted(bot, &[(hit.block_pos, old, new)]);
    }
}

fn write_predicted(bot: &Client, writes: &[(BlockPos, BlockState, BlockState)]) {
    use azalea::interact::BlockStatePredictionHandler;

    let (Ok(world), Ok(player_pos)) = (bot.world(), bot.position()) else {
        return;
    };
    {
        let mut ecs = bot.ecs.write();
        let Some(mut handler) = ecs.get_mut::<BlockStatePredictionHandler>(bot.entity) else {
            return;
        };
        for (pos, old, _) in writes {
            handler.retain_known_server_state(*pos, *old, player_pos);
        }
    }

    let world = world.read();
    for (pos, _, new) in writes {
        world.set_block_state(*pos, *new);
    }
}

pub(crate) fn hand_animation(bot: &Client, hand: InteractionHand, attack: bool) -> SwingAnimation {
    let Ok(inventory) = bot.component::<azalea::entity::inventory::Inventory>() else {
        return SwingAnimation::DEFAULT;
    };
    match inventory
        .get_equipment(hand.equipment())
        .and_then(|s| s.as_present())
    {
        Some(data) if attack || crate::util::wire_before_26_3() => {
            crate::items::kinetic::attack_animation(data)
        }
        Some(data) => crate::items::kinetic::interact_animation(data),
        None => SwingAnimation::DEFAULT,
    }
}

pub(crate) fn swing_attack(bot: &Client, shared: &SharedMutex) {
    let animation = crate::renderer::hand_clips::attack(
        hand_animation(bot, InteractionHand::Main, true),
        || {
            !matches!(
                held_item_kind(bot, InteractionHand::Main),
                None | Some(ItemKind::Crossbow | ItemKind::FilledMap | ItemKind::FishingRod)
            )
        },
    );
    crate::client::tick::swing_local_player(false, animation, shared);
}

fn swing_mining(bot: &Client, shared: &SharedMutex) {
    let animation = hand_animation(bot, InteractionHand::Main, true);
    crate::client::tick::swing_local_player(false, animation, shared);
}

pub(crate) fn swing_hand(bot: &Client, shared: &SharedMutex, hand: InteractionHand) {
    let animation = hand_animation(bot, hand, false);
    crate::client::tick::swing_local_player(hand == InteractionHand::Off, animation, shared);
    crate::client::outbox::send_legacy_swing(bot, hand == InteractionHand::Off);
}

pub(crate) fn note_entity_attack(bot: &Client) {
    if bot
        .component::<azalea::entity::PlayerAbilities>()
        .is_ok_and(|a| a.instant_break)
    {
        BREAK_DELAY.store(DESTROY_DELAY, Ordering::Relaxed);
    }
}

pub(crate) fn send_punch(bot: &Client) {
    crate::client::outbox::send(
        bot,
        azalea_protocol::packets::game::s_punch::ServerboundPunch,
    );
}

fn item_used(shared: &SharedMutex, hand: InteractionHand) {
    let mut s = shared.lock().unwrap();
    let used = &mut s.session.item_used[hand as usize];
    *used = used.wrapping_add(1);
}

fn consume_held_item(bot: &Client, hand: InteractionHand) {
    edit_held_slot(bot, hand, |slot| {
        if let ItemStack::Present(data) = slot {
            data.count -= 1.min(data.count);
            if data.count == 0 {
                *slot = ItemStack::Empty;
            }
        }
    });
}

fn edit_held_slot(bot: &Client, hand: InteractionHand, edit: impl FnOnce(&mut ItemStack)) {
    if game_mode(bot) != Some(GameMode::Survival) {
        return;
    }
    let Ok(selected) = bot.selected_hotbar_slot() else {
        return;
    };
    let mut ecs = bot.ecs.write();
    if let Some(mut inv) = ecs.get_mut::<azalea::entity::inventory::Inventory>(bot.entity)
        && let Some(slot) = inv.inventory_menu.slot_mut(hand.menu_slot(selected))
    {
        edit(slot);
    }
}

fn fill_held_bucket(bot: &Client, filled: ItemKind, hand: InteractionHand) {
    edit_held_slot(bot, hand, |slot| {
        if let ItemStack::Present(data) = slot
            && data.kind == ItemKind::Bucket
            && data.count == 1
        {
            data.kind = filled;
        }
    });
}

fn used_block_interaction(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    hand: InteractionHand,
    secondary_use: bool,
) -> bool {
    let has_item = bot
        .component::<azalea::entity::inventory::Inventory>()
        .is_ok_and(|inv| {
            InteractionHand::BOTH.iter().any(|hand| {
                inv.get_equipment(hand.equipment())
                    .is_some_and(|s| !s.is_empty())
            })
        });
    if secondary_use && has_item {
        return false;
    }
    if let Some(answer) = anchor_answer(bot, hit, hand) {
        return answer != AnchorClick::Pass;
    }
    if hand == InteractionHand::Off {
        return false;
    }
    let Ok(world) = bot.world() else { return false };
    let state = world.read().get_block_state(hit.block_pos);
    let held = held_item_kind(bot, hand);
    let Some(state) = state else { return false };
    if crate::play::placement::is_game_master_block(state.as_block_kind()) {
        return can_use_game_master_blocks(bot, shared);
    }
    crate::play::placement::has_use_interaction(state) || cauldron_takes(state, held)
}

fn cauldron_takes(state: BlockState, held: Option<ItemKind>) -> bool {
    use azalea_registry::builtin::BlockKind;
    let fills = matches!(
        held,
        Some(ItemKind::WaterBucket | ItemKind::LavaBucket | ItemKind::PowderSnowBucket)
    );
    match state.as_block_kind() {
        BlockKind::Cauldron => fills,
        BlockKind::LavaCauldron => fills || held == Some(ItemKind::Bucket),
        _ => false,
    }
}

fn can_use_game_master_blocks(bot: &Client, shared: &SharedMutex) -> bool {
    game_mode(bot) == Some(GameMode::Creative)
        && shared.lock().unwrap().session.op_level >= crate::session::GAME_MASTER_LEVEL
}

fn sync_permission_level(bot: &Client, shared: &SharedMutex) {
    use azalea::local_player::PermissionLevel;

    let level = shared.lock().unwrap().session.op_level;
    let synced = bot
        .component::<PermissionLevel>()
        .is_ok_and(|held| held.0 == level);
    if !synced {
        bot.ecs
            .write()
            .entity_mut(bot.entity)
            .insert(PermissionLevel(level));
    }
}

fn open_game_master_block(bot: &Client, shared: &SharedMutex, hit: &BlockHitResult) {
    if !can_use_game_master_blocks(bot, shared) {
        return;
    }
    let Ok(world) = bot.world() else { return };
    let Some(state) = world.read().get_block_state(hit.block_pos) else {
        return;
    };
    match command_block_mode(state) {
        Some(mode) => open_command_block(shared, hit, state, mode),
        None => open_operator_block(shared, hit, state),
    }
}

fn open_operator_block(shared: &SharedMutex, hit: &BlockHitResult, state: BlockState) {
    use crate::blockentities::game_master::{
        JigsawEdit, StructureEdit, TestBlockEdit, TestInstanceEdit,
    };
    use crate::session::GameMasterOpen;
    use azalea_registry::builtin::BlockEntityKind;

    let pos = hit.block_pos;
    let Some((kind, tag)) = crate::blockentities::feed::game_master_tag([pos.x, pos.y, pos.z])
    else {
        return;
    };
    let block = Box::<dyn azalea::block::BlockTrait>::from(state);
    let tag = tag.as_deref();
    let open = match (crate::blocks::block_name(state), kind) {
        ("structure_block", BlockEntityKind::StructureBlock) => {
            GameMasterOpen::Structure(pos, StructureEdit::decode(tag, block.get_property("mode")))
        }
        ("jigsaw", BlockEntityKind::Jigsaw) => GameMasterOpen::Jigsaw(
            pos,
            JigsawEdit::decode(tag, block.get_property("orientation").unwrap_or("")),
        ),
        ("test_block", BlockEntityKind::TestBlock) => {
            GameMasterOpen::Test(pos, TestBlockEdit::decode(tag, block.get_property("mode")))
        }
        ("test_instance_block", BlockEntityKind::TestInstanceBlock) => {
            GameMasterOpen::TestInstance(pos, TestInstanceEdit::decode(tag))
        }
        _ => return,
    };
    let mut s = shared.lock().unwrap();
    if let GameMasterOpen::TestInstance(..) = open {
        s.session.test_instance_pos = Some(pos);
        s.session.test_instance_status.clear();
    }
    s.session.game_master_open = Some(open);
}

fn open_command_block(
    shared: &SharedMutex,
    hit: &BlockHitResult,
    state: BlockState,
    mode: CommandBlockMode,
) {
    let conditional = Box::<dyn azalea::block::BlockTrait>::from(state).get_property("conditional")
        == Some("true");
    let mut s = shared.lock().unwrap();
    s.session.command_block_open = Some(crate::session::CommandBlockOpen::Block {
        pos: hit.block_pos,
        mode,
        conditional,
    });
    s.session.command_block_pos = Some(hit.block_pos);
    s.session.command_minecart = None;
}

fn open_command_minecart(bot: &Client, shared: &SharedMutex, entity: azalea::ecs::entity::Entity) {
    use azalea::entity::metadata::{CommandName, LastOutput};
    use azalea_core::entity_id::MinecraftEntityId;

    let (id, data) = {
        let ecs = bot.ecs.read();
        let Some(id) = ecs.get::<MinecraftEntityId>(entity) else {
            return;
        };
        (
            id.0,
            crate::session::CommandBlockData {
                command: ecs
                    .get::<CommandName>(entity)
                    .map(|c| c.to_string())
                    .unwrap_or_default(),
                track_output: true,
                last_output: ecs
                    .get::<LastOutput>(entity)
                    .map(|output| crate::client::chat_text::to_plain(output))
                    .unwrap_or_default(),
                automatic: false,
            },
        )
    };
    let mut s = shared.lock().unwrap();
    s.session.command_block_open = Some(crate::session::CommandBlockOpen::Minecart { id, data });
    s.session.command_block_pos = None;
    s.session.command_minecart = Some(id);
}

pub(crate) fn command_block_mode(state: azalea::block::BlockState) -> Option<CommandBlockMode> {
    match crate::blocks::block_name(state) {
        "command_block" => Some(CommandBlockMode::Redstone),
        "repeating_command_block" => Some(CommandBlockMode::Auto),
        "chain_command_block" => Some(CommandBlockMode::Sequence),
        _ => None,
    }
}

fn predict_place(
    bot: &Client,
    shared: &SharedMutex,
    secondary_use: bool,
    hand: InteractionHand,
) -> bool {
    let Some(pos) = place_predicted(bot, shared, secondary_use, None, hand) else {
        return false;
    };
    crate::modules::scaffold::note_hand_place(pos);
    crate::modules::safe_anchor::note_hand_place(bot, pos);
    true
}

fn place_predicted(
    bot: &Client,
    shared: &SharedMutex,
    secondary_use: bool,
    aimed: Option<(BlockHitResult, (f32, f32))>,
    hand: InteractionHand,
) -> Option<BlockPos> {
    use azalea_protocol::packets::game::s_use_item_on::ServerboundUseItemOn;

    let predicted = predict_use(bot, shared, UseKind::Place, secondary_use, aimed, hand)?;
    crate::modules::threats::note_use(&predicted.hit);
    crate::client::outbox::send(
        bot,
        ServerboundUseItemOn {
            hand: hand.packet(),
            block_hit: (&predicted.hit).into(),
            seq: predicted.seq,
        },
    );
    Some(predicted.pos)
}

pub(crate) fn module_place(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    look: (f32, f32),
    secondary_use: bool,
) -> bool {
    module_place_in(bot, shared, hit, look, secondary_use, InteractionHand::Main)
}

pub(crate) fn module_place_in(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    look: (f32, f32),
    secondary_use: bool,
    hand: InteractionHand,
) -> bool {
    if place_predicted(bot, shared, secondary_use, Some((hit.clone(), look)), hand).is_none() {
        return false;
    }
    consume_held_item(bot, hand);
    item_used(shared, hand);
    swing_hand(bot, shared, hand);
    true
}

pub(crate) fn module_use_on(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    hand: InteractionHand,
) {
    send_use_item_on(bot, hit, false, hand);
    consume_held_item(bot, hand);
    item_used(shared, hand);
    swing_hand(bot, shared, hand);
}

pub(crate) fn module_use_on_after_attack(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    hand: InteractionHand,
) {
    use azalea_protocol::packets::game::s_use_item_on::ServerboundUseItemOn;

    let Some(seq) = next_sequence(bot) else {
        return;
    };
    crate::modules::threats::note_use(hit);
    crate::client::outbox::send_after_attack(
        bot,
        ServerboundUseItemOn {
            hand: hand.packet(),
            block_hit: hit.into(),
            seq,
        },
    );
    consume_held_item(bot, hand);
    item_used(shared, hand);
    let animation = hand_animation(bot, hand, false);
    crate::client::tick::swing_local_player(hand == InteractionHand::Off, animation, shared);
}

pub(crate) fn module_use_anchor(
    bot: &Client,
    shared: &SharedMutex,
    hit: &BlockHitResult,
    hand: InteractionHand,
) {
    let charges = matches!(anchor_answer(bot, hit, hand), Some(AnchorClick::Charge(_)));
    send_use_item_on(bot, hit, true, hand);
    if charges {
        consume_held_item(bot, hand);
        item_used(shared, hand);
        swing_hand(bot, shared, hand);
    }
}

pub(crate) fn module_click_block(bot: &Client, shared: &SharedMutex, hit: &BlockHitResult) {
    send_use_item_on(bot, hit, false, InteractionHand::Main);
    swing_hand(bot, shared, InteractionHand::Main);
}

pub(crate) fn module_light(bot: &Client, shared: &SharedMutex, hit: &BlockHitResult) {
    #[cfg(feature = "audio")]
    crate::play::player_sounds::item_used_on(bot, shared, ItemKind::FlintAndSteel, hit, false);
    module_click_block(bot, shared, hit);
}

pub(crate) fn module_use_item(bot: &Client, shared: &SharedMutex, hand: InteractionHand) -> bool {
    let game_mode = game_mode(bot).unwrap_or(GameMode::Survival);
    if game_mode == GameMode::Spectator
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || is_using_item()
    {
        return false;
    }
    let Some(stack) = hand_stack(bot, hand) else {
        return false;
    };
    let click = Click {
        hit: None,
        secondary_use: false,
        fresh: true,
        spectator: false,
    };
    let used = use_item(bot, shared, hand, stack, &click);
    PLACE_DELAY.store(RIGHT_CLICK_DELAY, Ordering::Relaxed);
    match used {
        Used::Done { swing } => {
            if swing {
                swing_hand(bot, shared, hand);
            }
            true
        }
        Used::Pass => false,
    }
}

pub(crate) fn hold_off_repeat() {
    PLACE_DELAY.store(RIGHT_CLICK_DELAY, Ordering::Relaxed);
}

pub(crate) fn select_hotbar_slot(bot: &Client, slot: u8) {
    use azalea::inventory::LastSentSelectedHotbarSlot;
    use azalea_protocol::packets::game::s_set_carried_item::ServerboundSetCarriedItem;

    if !bot.selected_hotbar_slot().is_ok_and(|s| s != slot) {
        return;
    }
    bot.set_selected_hotbar_slot(slot);
    crate::client::outbox::send(bot, ServerboundSetCarriedItem { slot: slot as u16 });
    bot.ecs
        .write()
        .entity_mut(bot.entity)
        .insert(LastSentSelectedHotbarSlot { slot });
}

pub(crate) fn swap_hands(bot: &Client) {
    crate::client::outbox::send(
        bot,
        ServerboundPlayerAction {
            action: Action::SwapItemWithOffhand,
            pos: BlockPos::new(0, 0, 0),
            direction: Direction::Down,
            seq: 0,
        },
    );
}

fn predict_bucket_use(bot: &Client, shared: &SharedMutex, hand: InteractionHand) -> bool {
    use azalea_protocol::packets::game::ServerboundUseItem;
    use azalea_protocol::packets::game::s_use_item_on::ServerboundUseItemOn;

    let Some(predicted) = predict_use(bot, shared, UseKind::Bucket, false, None, hand) else {
        return false;
    };

    if let Some((hit, seq)) = &predicted.use_on {
        crate::client::outbox::send(
            bot,
            ServerboundUseItemOn {
                hand: hand.packet(),
                block_hit: hit.into(),
                seq: *seq,
            },
        );
    }
    #[cfg(feature = "mobile_ui")]
    tap::note_use_packet();
    crate::client::outbox::send(
        bot,
        ServerboundUseItem {
            hand: hand.packet(),
            seq: predicted.seq,
            x_rot: predicted.x_rot,
            y_rot: predicted.y_rot,
        },
    );
    if predicted.evaporated {
        evaporate(shared, predicted.pos);
    }
    true
}

fn evaporate(shared: &SharedMutex, pos: BlockPos) {
    use crate::session::{LevelParticle, ParticleEmit, push_particle_emits};
    use crate::util::javarandom::JavaRandom;
    use crate::util::level_events::{Bus, play};

    let mut rng = JavaRandom::time_seeded();
    let pitch = 2.6 + (rng.next_f32() - rng.next_f32()) * 0.8;
    let at = crate::util::block_centre([pos.x, pos.y, pos.z]).to_array();
    play("block.fire.extinguish", Bus::Blocks, at, 0.5, pitch);
    let smoke = (0..8).map(|_| {
        let [x, y, z] = [rng.next_f32(), rng.next_f32(), rng.next_f32()];
        ParticleEmit::Level(LevelParticle::add(
            azalea::entity::particle::Particle::LargeSmoke,
            [
                f64::from(pos.x as f32 + x),
                f64::from(pos.y as f32 + y),
                f64::from(pos.z as f32 + z),
            ],
            [0.0; 3],
        ))
    });
    push_particle_emits(&mut shared.lock().unwrap().session.particle_emits, smoke);
}

fn open_book_editor(bot: &Client, shared: &SharedMutex, hand: InteractionHand) {
    let author = bot.username();
    shared.lock().unwrap().session.book_edit_open =
        Some(crate::session::BookEditRequest { hand, author });
}

pub(crate) fn next_sequence(bot: &Client) -> Option<u32> {
    use azalea::interact::BlockStatePredictionHandler;

    let mut ecs = bot.ecs.write();
    let mut handler = ecs.get_mut::<BlockStatePredictionHandler>(bot.entity)?;
    crate::modules::hotbar::note_use();
    Some(handler.start_predicting())
}

pub(crate) fn send_use_item(bot: &Client, hand: InteractionHand) {
    use azalea_protocol::packets::game::ServerboundUseItem;

    let Ok(look) = bot.component::<azalea::entity::LookDirection>() else {
        return;
    };
    let (x_rot, y_rot) = (look.x_rot(), look.y_rot());
    drop(look);

    let Some(seq) = next_sequence(bot) else {
        return;
    };

    #[cfg(feature = "mobile_ui")]
    tap::note_use_packet();
    crate::client::outbox::send(
        bot,
        ServerboundUseItem {
            hand: hand.packet(),
            seq,
            x_rot,
            y_rot,
        },
    );
}

enum UseKind {
    Place,
    Bucket,
}

enum BucketAction {
    Empty(ItemKind),
    Evaporate,
    Fill(ItemKind),
}

struct PlannedWrite {
    pos: BlockPos,
    new: BlockState,
    old: BlockState,
    bucket: Option<BucketAction>,
}

struct Predicted {
    hit: BlockHitResult,
    pos: BlockPos,
    x_rot: f32,
    y_rot: f32,
    seq: u32,
    use_on: Option<(BlockHitResult, u32)>,
    evaporated: bool,
}

fn predict_use(
    bot: &Client,
    shared: &SharedMutex,
    kind: UseKind,
    secondary_use: bool,
    aimed: Option<(BlockHitResult, (f32, f32))>,
    hand: InteractionHand,
) -> Option<Predicted> {
    use azalea::interact::BlockStatePredictionHandler;

    let creative = match game_mode(bot) {
        Some(GameMode::Survival) => false,
        Some(GameMode::Creative) => true,
        _ => return None,
    };

    if matches!(kind, UseKind::Place)
        && held_item_kind(bot, hand)
            .and_then(|item| crate::items::placed::placed_block(item_path(item)))
            .is_some_and(crate::play::placement::is_game_master_block)
        && !can_use_game_master_blocks(bot, shared)
    {
        return None;
    }

    if bot.is_mining() {
        return None;
    }

    let crosshair = block_hit(bot);
    let (hit, (x_rot, y_rot)) = match aimed {
        Some(aimed) => aimed,
        None => {
            let fills = matches!(kind, UseKind::Bucket)
                && held_item_kind(bot, hand) == Some(ItemKind::Bucket);
            let hit = if fills {
                pov_block_hit(bot, azalea::physics::clip::FluidPickType::SourceOnly)?
            } else {
                crosshair.clone()?
            };
            let look = bot.component::<azalea::entity::LookDirection>().ok()?;
            (hit, (look.x_rot(), look.y_rot()))
        }
    };
    if !within_border(bot, hit.block_pos)
        || crosshair
            .as_ref()
            .is_some_and(|c| !within_border(bot, c.block_pos))
    {
        return None;
    }
    let (Ok(world), Ok(inventory), Ok(player_pos), Ok(physics)) = (
        bot.world(),
        bot.component::<azalea::entity::inventory::Inventory>(),
        bot.position(),
        bot.component::<azalea::entity::Physics>(),
    ) else {
        return None;
    };
    let player_box = physics.bounding_box;
    drop(physics);

    let predicted = {
        let world = world.read();
        let held = inventory.get_equipment(hand.equipment())?;
        let min_y = world.chunks.min_y();
        let height = world.chunks.height();

        let placed = match kind {
            UseKind::Place => crate::play::placement::predict(
                held,
                &hit,
                y_rot,
                x_rot,
                secondary_use,
                min_y,
                height,
                |pos| world.get_block_state(pos),
            )
            .filter(|&(pos, state)| {
                crate::play::placement::is_unobstructed(state, pos, &[player_box])
            })
            .map(|(pos, state)| (pos, state, None)),
            UseKind::Bucket => match held {
                ItemStack::Present(item)
                    if crate::play::placement::bucket_fluid(item.kind).is_some() =>
                {
                    let evaporates = crate::play::placement::bucket_fluid(item.kind)
                        == Some(azalea_registry::builtin::BlockKind::Water)
                        && crate::renderer::dimension::current()
                            == crate::renderer::dimension::Dimension::Nether;
                    crate::play::placement::predict_bucket(held, &hit, min_y, height, |pos| {
                        world.get_block_state(pos)
                    })
                    .map(|(pos, state)| {
                        let action = if evaporates {
                            BucketAction::Evaporate
                        } else {
                            BucketAction::Empty(item.kind)
                        };
                        (pos, state, Some(action))
                    })
                }
                _ => crate::play::placement::predict_bucket_fill(held, &hit, creative, |pos| {
                    world.get_block_state(pos)
                })
                .map(|(pos, new, filled)| (pos, new, Some(BucketAction::Fill(filled)))),
            },
        };

        placed.and_then(|(pos, new, bucket)| {
            world.get_block_state(pos).map(|old| PlannedWrite {
                pos,
                new: if matches!(bucket, Some(BucketAction::Evaporate)) {
                    old
                } else {
                    new
                },
                old,
                bucket,
            })
        })
    };
    drop(inventory);
    let PlannedWrite {
        pos,
        new: state,
        old: old_state,
        bucket: bucket_action,
    } = predicted?;

    let (seq, use_on) = {
        let mut ecs = bot.ecs.write();
        let mut handler = ecs.get_mut::<BlockStatePredictionHandler>(bot.entity)?;
        let use_on = crosshair
            .filter(|_| matches!(kind, UseKind::Bucket))
            .map(|hit| (hit, handler.start_predicting()));
        let seq = handler.start_predicting();
        crate::modules::hotbar::note_use();
        handler.retain_known_server_state(pos, old_state, player_pos);
        (seq, use_on)
    };

    if state != old_state {
        world.read().set_block_state(pos, state);
    }
    let evaporated = matches!(bucket_action, Some(BucketAction::Evaporate));

    match bucket_action {
        Some(BucketAction::Empty(bucket)) => {
            use crate::util::level_events::{Bus, play};
            let (event, bus) = match bucket {
                ItemKind::LavaBucket => ("item.bucket.empty_lava", Bus::Blocks),
                ItemKind::WaterBucket => ("item.bucket.empty", Bus::Blocks),
                ItemKind::AxolotlBucket => ("item.bucket.empty_axolotl", Bus::Neutral),
                ItemKind::TadpoleBucket => ("item.bucket.empty_tadpole", Bus::Neutral),
                _ => ("item.bucket.empty_fish", Bus::Neutral),
            };
            play(
                event,
                bus,
                crate::util::block_centre([pos.x, pos.y, pos.z]).to_array(),
                1.0,
                1.0,
            );
        }
        Some(BucketAction::Evaporate) => {}
        Some(BucketAction::Fill(filled)) => {
            use crate::util::level_events::{Bus, play};
            fill_held_bucket(bot, filled, hand);
            let event = match filled {
                ItemKind::LavaBucket => "item.bucket.fill_lava",
                ItemKind::PowderSnowBucket => "item.bucket.fill_powder_snow",
                _ => "item.bucket.fill",
            };
            play(
                event,
                Bus::Players,
                [player_pos.x, player_pos.y, player_pos.z],
                1.0,
                1.0,
            );
        }
        None => {
            #[cfg(feature = "audio")]
            {
                let group = crate::blocks::sound_types::of(state);
                let at = crate::util::block_centre([pos.x, pos.y, pos.z]).to_array();
                let event =
                    if state.as_block_kind() == azalea_registry::builtin::BlockKind::PowderSnow {
                        "item.bucket.empty_powder_snow"
                    } else {
                        group.place_event
                    };
                crate::audio::play_at(
                    event,
                    crate::audio::SoundCategory::Blocks,
                    at,
                    (group.volume + 1.0) / 2.0,
                    group.pitch * 0.8,
                );
            }
        }
    }

    Some(Predicted {
        hit,
        pos,
        x_rot,
        y_rot,
        seq,
        use_on,
        evaporated,
    })
}

fn living_target(bot: &Client, crosshair: Option<&HitResult>) -> bool {
    let Some(HitResult::Entity(hit)) = crosshair else {
        return false;
    };
    bot.entity_component::<azalea::entity::metadata::Health>(hit.entity)
        .map(|h| h.0 > 0.0)
        .unwrap_or(false)
}

fn crosshair_kind(
    bot: &Client,
    crosshair: Option<&HitResult>,
) -> Option<azalea_registry::builtin::EntityKind> {
    if !living_target(bot, crosshair) {
        return None;
    }
    let Some(HitResult::Entity(hit)) = crosshair else {
        return None;
    };
    bot.entity_component::<azalea::entity::EntityKindComponent>(hit.entity)
        .ok()
        .map(|k| k.0)
}

fn picked_entity(bot: &Client, crosshair: Option<&HitResult>) -> Option<i32> {
    let Some(HitResult::Entity(hit)) = crosshair else {
        return None;
    };
    bot.entity_component::<azalea_core::entity_id::MinecraftEntityId>(hit.entity)
        .map(|id| id.0)
        .ok()
}

fn apply_pick_block(bot: &Client, ctrl: bool) {
    use azalea_protocol::packets::game::{
        s_pick_item_from_block::ServerboundPickItemFromBlock,
        s_pick_item_from_entity::ServerboundPickItemFromEntity,
    };

    match bot.hit_result() {
        Ok(HitResult::Block(b)) if !b.miss => {
            bot.write_packet(ServerboundPickItemFromBlock {
                pos: b.block_pos,
                include_data: ctrl,
            });
        }
        Ok(HitResult::Entity(e)) => {
            let Ok(id) = bot
                .entity_component::<azalea_core::entity_id::MinecraftEntityId>(e.entity)
                .map(|id| *id)
            else {
                return;
            };
            bot.write_packet(ServerboundPickItemFromEntity {
                id,
                include_data: ctrl,
            });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: BlockPos = BlockPos { x: 1, y: 2, z: 3 };
    const Q: BlockPos = BlockPos { x: 1, y: 2, z: 4 };

    #[test]
    fn a_click_spends_a_tick_of_the_delay() {
        assert_eq!(
            delay_after_click(DESTROY_DELAY, || false),
            DESTROY_DELAY - 1
        );
        assert_eq!(delay_after_click(DESTROY_DELAY, || true), DESTROY_DELAY);
        assert_eq!(delay_after_click(0, || panic!("not asked")), 0);

        assert_eq!(break_step(false, true, 3, false, None, Some(P)), (true, 3));
        assert_eq!(
            break_step(false, false, 2, false, Some(P), Some(P)),
            (false, 1)
        );
    }

    #[test]
    fn miss_time_runs_ten_ticks_or_until_release() {
        assert_eq!(
            miss_step(0, false, true),
            MissStep {
                refuses_click: false,
                refuses_hold: false,
                left: 0
            }
        );
        let mut left = after_miss(true);
        let mut refused = 0;
        while miss_step(left, false, true).refuses_hold {
            left = miss_step(left, false, true).left;
            refused += 1;
        }
        assert_eq!(refused, MISS_TICKS - 1);

        let up = miss_step(after_miss(true), false, false);
        assert_eq!(
            up,
            MissStep {
                refuses_click: true,
                refuses_hold: false,
                left: 0
            }
        );
        assert!(!miss_step(up.left, false, true).refuses_click);
        assert_eq!(after_miss(false), 0);
    }

    #[test]
    fn a_screen_leaves_a_long_miss_time() {
        let open = miss_step(0, true, false);
        assert_eq!(
            open,
            MissStep {
                refuses_click: false,
                refuses_hold: false,
                left: SCREEN_MISS_TIME
            }
        );
        let closed = miss_step(open.left, false, true);
        assert!(closed.refuses_click && closed.refuses_hold);
        assert_eq!(miss_step(closed.left, false, false).left, 0);
    }

    #[test]
    fn attack_range_reads_both_ends() {
        let stack = ItemStack::new(ItemKind::IronSpear, 1);
        let range = *crate::items::component::<AttackRange>(stack.as_present().unwrap()).unwrap();
        assert!(!range.is_in_range(false, 1.8, 0.0));
        assert!(range.is_in_range(false, 1.9, 0.0));
        assert!(range.is_in_range(false, 4.6, 0.0));
        assert!(!range.is_in_range(false, 4.7, 0.0));
        assert!(range.is_in_range(false, 4.7, 0.5));
        assert!(range.is_in_range(true, 6.6, 0.0));
        assert!(!range.is_in_range(true, 6.7, 0.0));
    }

    fn target(kind: azalea_registry::builtin::EntityKind) -> EntityTarget {
        EntityTarget {
            kind,
            has_riders: false,
            out_of_control_ticks: Some(0.0),
        }
    }

    #[test]
    fn a_boat_click_swings_and_a_sneak_passes() {
        use azalea_registry::builtin::EntityKind;
        for kind in [EntityKind::OakBoat, EntityKind::BambooChestRaft] {
            assert_eq!(entity_use(target(kind), false, None), EntityUse::Success);
            assert_eq!(
                entity_use(target(kind), false, Some(ItemKind::Bread)),
                EntityUse::Success
            );
            assert_eq!(
                entity_use(target(kind), true, Some(ItemKind::Bread)),
                EntityUse::Pass
            );
        }
    }

    #[test]
    fn entity_use_declines_what_it_cannot_know() {
        use azalea_registry::builtin::EntityKind;
        let ridden = |kind| EntityTarget {
            has_riders: true,
            ..target(kind)
        };
        assert_eq!(
            entity_use(ridden(EntityKind::OakBoat), false, None),
            EntityUse::Success
        );
        assert_eq!(
            entity_use(ridden(EntityKind::Minecart), false, None),
            EntityUse::Pass
        );
        assert_eq!(
            entity_use(target(EntityKind::Minecart), false, None),
            EntityUse::Success
        );

        let sunk = EntityTarget {
            out_of_control_ticks: None,
            ..target(EntityKind::OakBoat)
        };
        assert_eq!(entity_use(sunk, false, None), EntityUse::Unknown);
        let adrift = EntityTarget {
            out_of_control_ticks: Some(60.0),
            ..target(EntityKind::OakBoat)
        };
        assert_eq!(entity_use(adrift, false, None), EntityUse::Pass);
        assert_eq!(
            entity_use(target(EntityKind::OakBoat), false, Some(ItemKind::Lead)),
            EntityUse::Unknown
        );
        assert_eq!(
            entity_use(target(EntityKind::Villager), false, None),
            EntityUse::Unknown
        );
        assert_eq!(
            entity_use(target(EntityKind::ChestMinecart), false, None),
            EntityUse::Unknown
        );
    }

    #[test]
    fn entity_use_passes_items_mobs_ignore() {
        use azalea_registry::builtin::EntityKind;
        for item in [
            ItemKind::Bow,
            ItemKind::Shield,
            ItemKind::Bread,
            ItemKind::Potion,
        ] {
            assert_eq!(
                entity_use(target(EntityKind::Player), false, Some(item)),
                EntityUse::Pass
            );
            assert_eq!(
                entity_use(target(EntityKind::Zombie), false, Some(item)),
                EntityUse::Pass
            );
            assert_eq!(
                entity_use(target(EntityKind::Villager), false, Some(item)),
                EntityUse::Unknown
            );
        }
        assert_eq!(
            entity_use(target(EntityKind::Cow), false, Some(ItemKind::Bucket)),
            EntityUse::Unknown
        );
        assert_eq!(
            entity_use(target(EntityKind::Zombie), false, Some(ItemKind::NameTag)),
            EntityUse::Unknown
        );
        assert_eq!(
            entity_use(
                target(EntityKind::Creeper),
                false,
                Some(ItemKind::FlintAndSteel)
            ),
            EntityUse::Unknown
        );
        assert_eq!(
            entity_use(target(EntityKind::Player), false, Some(ItemKind::Shears)),
            EntityUse::Unknown
        );
    }

    #[test]
    fn use_on_ends_for_block_items_and_the_never_pass_overrides() {
        for item in [
            ItemKind::Dirt,
            ItemKind::Torch,
            ItemKind::SweetBerries,
            ItemKind::WheatSeeds,
            ItemKind::PigSpawnEgg,
            ItemKind::Minecart,
            ItemKind::ChestMinecart,
            ItemKind::ItemFrame,
            ItemKind::FlintAndSteel,
        ] {
            assert!(use_on_ends(item), "{item:?}");
        }
        for item in [
            ItemKind::DiamondSword,
            ItemKind::Shield,
            ItemKind::Bread,
            ItemKind::Bucket,
            ItemKind::WaterBucket,
            ItemKind::Wheat,
            ItemKind::TotemOfUndying,
            ItemKind::LilyPad,
        ] {
            assert!(!use_on_ends(item), "{item:?}");
        }
    }

    #[test]
    fn creative_holds_the_destroy_delay() {
        let (start, delay) = break_step(true, true, 0, false, None, Some(P));
        assert!(start);
        assert_eq!(delay, DESTROY_DELAY);

        let mut delay = delay;
        for _ in 0..DESTROY_DELAY {
            let (start, next) = break_step(true, false, delay, false, None, Some(P));
            assert!(!start, "creative broke a block during the delay");
            delay = next;
        }
        assert_eq!(delay, 0);
        assert_eq!(break_step(true, false, delay, false, None, Some(P)).0, true);
    }

    #[test]
    fn survival_starts_once_then_leaves_azalea_to_continue() {
        let (start, delay) = break_step(false, true, 0, false, None, Some(P));
        assert!(start);
        assert_eq!(delay, 0, "survival must not arm the delay while mining");

        for _ in 0..10 {
            assert_eq!(
                break_step(false, false, 0, false, Some(P), Some(P)),
                (false, 0)
            );
        }
    }

    #[test]
    fn survival_restarts_on_target_change() {
        assert_eq!(
            break_step(false, false, 0, false, Some(P), Some(Q)),
            (true, 0)
        );
    }

    #[test]
    fn survival_arms_the_delay_when_the_break_finishes() {
        let (start, delay) = break_step(false, false, 0, true, None, Some(Q));
        assert!(!start);
        assert_eq!(
            delay,
            DESTROY_DELAY - 1,
            "the finishing tick also decrements"
        );
    }

    #[test]
    fn only_a_finished_break_arms_the_delay() {
        assert!(break_finished(true, false, DESTROY_DELAY));
        assert!(
            !break_finished(true, false, 0),
            "a block gone to air is not a finish"
        );
        assert!(!break_finished(true, true, DESTROY_DELAY), "still mining");
        assert!(
            !break_finished(false, false, DESTROY_DELAY),
            "creative sets MineDelay with no Mining"
        );
        let (start, delay) = break_step(false, false, 0, false, None, Some(Q));
        assert!(start, "the block behind starts on the same tick");
        assert_eq!(delay, 0);
    }

    #[test]
    fn a_held_button_waits_out_the_delay() {
        let (swing, delay) = place_step(GameMode::Creative, true, false, 0, false, || true);
        assert!(swing);
        assert_eq!(delay, RIGHT_CLICK_DELAY);

        let mut delay = delay;
        for _ in 1..RIGHT_CLICK_DELAY {
            let (swing, next) = place_step(GameMode::Creative, false, true, delay, false, || {
                panic!("used during the delay")
            });
            assert!(!swing, "the arm swung on a repeat the delay refused");
            delay = next;
        }
        assert_eq!(delay, 1);
    }

    #[test]
    fn a_fresh_click_ignores_the_delay() {
        let mut uses = 0;
        let (_, delay) = place_step(
            GameMode::Survival,
            true,
            true,
            RIGHT_CLICK_DELAY,
            false,
            || {
                uses += 1;
                true
            },
        );
        assert_eq!(uses, 1);
        assert_eq!(delay, RIGHT_CLICK_DELAY);
    }

    #[test]
    fn a_held_right_click_swings_on_every_repeat() {
        let mut delay = 0;
        let mut swings = 0;
        let mut uses = 0;
        for _ in 0..21 {
            let (swing, next) = place_step(GameMode::Survival, false, true, delay, false, || {
                uses += 1;
                true
            });
            swings += swing as u32;
            delay = next;
        }
        assert_eq!(uses, 6);
        assert_eq!(swings, 6);
    }

    #[test]
    fn a_use_that_consumed_nothing_does_not_swing() {
        assert_eq!(
            place_step(GameMode::Survival, true, false, 0, false, || false),
            (false, RIGHT_CLICK_DELAY)
        );
    }

    #[test]
    fn a_spectator_never_swings() {
        assert_eq!(
            place_step(GameMode::Spectator, true, false, 0, false, || true),
            (false, RIGHT_CLICK_DELAY)
        );
        assert_eq!(
            place_step(GameMode::Spectator, false, true, 0, false, || true),
            (false, RIGHT_CLICK_DELAY)
        );
    }

    #[test]
    fn an_untouched_button_does_nothing() {
        assert_eq!(
            place_step(GameMode::Creative, false, false, 0, false, || panic!(
                "used without a button"
            )),
            (false, 0)
        );
    }

    #[test]
    fn a_use_already_in_progress_is_not_restarted() {
        assert_eq!(
            place_step(GameMode::Survival, false, true, 0, true, || panic!(
                "restarted a use that was already running"
            )),
            (false, 0)
        );
    }

    #[test]
    fn a_click_during_a_use_is_swallowed() {
        assert_eq!(
            place_step(GameMode::Survival, true, true, 0, true, || panic!(
                "a click restarted a use that was already running"
            )),
            (false, 0)
        );
    }

    #[test]
    fn no_target_does_nothing() {
        assert_eq!(break_step(false, true, 0, false, None, None), (false, 0));
        assert_eq!(break_step(true, true, 0, false, None, None), (false, 0));
    }

    #[test]
    fn the_use_item_state_machine_starts_ticks_down_and_stops() {
        const APPLE: ItemKind = ItemKind::Apple;
        stop_using_item();

        start_using_item(APPLE, 32, InteractionHand::Off, None);
        assert_eq!(using_hand(), Some(InteractionHand::Off));
        assert_eq!(USE_ITEM.lock().unwrap().remaining, 32);

        start_using_item(ItemKind::Bread, 32, InteractionHand::Main, None);
        assert_eq!(USE_ITEM.lock().unwrap().item, Some(APPLE));
        assert_eq!(using_hand(), Some(InteractionHand::Off));
        assert_eq!(USE_ITEM.lock().unwrap().remaining, 32);

        stop_using_item();
        assert!(!is_using_item());
        assert_eq!(USE_ITEM.lock().unwrap().item, None);
        assert_eq!(USE_ITEM.lock().unwrap().remaining, 0);
    }

    #[test]
    fn the_countdown_runs_past_zero_and_leaves_the_use_running() {
        stop_using_item();
        start_using_item(ItemKind::Apple, 2, InteractionHand::Main, None);

        for expected in [1, 0, -1, -2] {
            USE_ITEM.lock().unwrap().remaining -= 1;
            assert_eq!(USE_ITEM.lock().unwrap().remaining, expected);
            assert!(
                is_using_item(),
                "the use ended on its own; only the server, a release or an \
                 item change may end one"
            );
        }

        stop_using_item();
        assert!(!is_using_item());
    }
}
