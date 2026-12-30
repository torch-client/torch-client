use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering::Relaxed};

use azalea::Client;
use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea::ecs::prelude::{Commands, Entity, Query, With};
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::{FallFlying, IsPowered, SwellDir};
use azalea::entity::{LocalEntity, Physics};
use azalea::inventory::{ContainerClickEvent, LastSentSelectedHotbarSlot};
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::direction::Direction;
use azalea_core::position::{BlockPos, Vec3 as AzVec3};
use azalea_inventory::operations::SwapClick;
use azalea_inventory::{ItemStack, Menu};
use azalea_protocol::packets::game::s_player_action::{Action, ServerboundPlayerAction};
use azalea_protocol::packets::game::s_set_carried_item::ServerboundSetCarriedItem;
use azalea_registry::builtin::{EntityKind, ItemKind};

use super::hotbar::{Borrow, Pace, stands};
use super::registry::{Id, auto_totem as setting, options};
use super::sent::distance;
use super::store;
use crate::play::interaction::swap_hands;
use crate::session::{Gamemode, InteractionHand, SharedMutex, SharedState};

options! {
    pub enum TotemMode {
        Always = "Always",
        Smart = "Smart",
    }
}

const OFFHAND: u8 = 40;

const SETTLE_TICKS: i64 = 20;

const SAFE_FALL: f64 = 3.0;

const HARD: f32 = 1.5;

const FALL_SEARCH: f64 = 384.0;

const NONE: i32 = -1;

static NEXT: Pace = Pace::new();

static AWAIT: AtomicI64 = AtomicI64::new(0);

static POPPED: AtomicBool = AtomicBool::new(false);

static HOLD: AtomicI64 = AtomicI64::new(0);

#[derive(Clone)]
struct Sent {
    at: i64,
    slot: u16,
    instant: Option<ItemStack>,
}

static SENT: Mutex<Option<Sent>> = Mutex::new(None);

static REFUSED: AtomicBool = AtomicBool::new(false);

static STILL: AtomicBool = AtomicBool::new(false);
static STILL_SINCE: AtomicI64 = AtomicI64::new(0);

static BORROW: Borrow = Borrow::new();

static BACKUP: AtomicI32 = AtomicI32::new(NONE);

pub fn enabled() -> bool {
    store().enabled(Id::AutoTotem)
}

pub(super) fn standing() -> bool {
    enabled() && STILL.load(Relaxed)
}

pub(super) fn moving() -> bool {
    enabled() && SENT.lock().unwrap().is_some()
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Screen {
    Hand,
    Slots,
    Other,
}

pub(super) fn screen(st: &SharedState) -> Option<Screen> {
    if !st.in_world
        || st.session.dead
        || matches!(
            st.session.gamemode,
            Gamemode::Creative | Gamemode::Spectator
        )
    {
        return None;
    }
    Some(if !st.screen_open || st.chat_screen {
        Screen::Hand
    } else if st.slot_screen {
        Screen::Slots
    } else {
        Screen::Other
    })
}

pub(crate) fn note_pop() {
    if enabled() && store().flag(setting::INSTANT_REFILL) {
        POPPED.store(true, Relaxed);
    }
}

pub(crate) fn disconnected() {
    POPPED.store(false, Relaxed);
    HOLD.store(0, Relaxed);
    REFUSED.store(false, Relaxed);
    STILL.store(false, Relaxed);
    *SENT.lock().unwrap() = None;
}

fn settle(bot: &Client, now: i64) -> bool {
    let Some(sent) = SENT.lock().unwrap().clone() else {
        return false;
    };
    let slot = usize::from(sent.slot);
    let back = bot
        .component::<Inventory>()
        .is_ok_and(|inv| inv.inventory_menu.slot(slot).is_some_and(is_totem));
    if !back && sent.instant.is_some() && now < HOLD.load(Relaxed) {
        return false;
    }
    *SENT.lock().unwrap() = None;
    if back {
        HOLD.store(0, Relaxed);
        if now - sent.at <= SETTLE_TICKS {
            REFUSED.store(true, Relaxed);
        }
        return false;
    }
    let Some(totem) = sent.instant else {
        return false;
    };
    let mut ecs = bot.ecs.write();
    let Some(mut inv) = ecs.get_mut::<Inventory>(bot.entity) else {
        return false;
    };
    match inv.inventory_menu.slot_mut(slot) {
        Some(stack) if stack.is_empty() => *stack = totem,
        _ => return false,
    }
    inv.sync_player_slots(false);
    REFUSED.store(true, Relaxed);
    true
}

pub(crate) fn instant_refill(
    mut players: Query<(Entity, &mut Inventory), With<LocalEntity>>,
    mut commands: Commands,
) {
    if !POPPED.load(Relaxed) || !POPPED.swap(false, Relaxed) {
        return;
    }
    let s = store();
    if !enabled() || !s.flag(setting::INSTANT_REFILL) {
        return;
    }
    let now = crate::client::tracking::client_ticks();
    if NEXT.waiting(now) || now < AWAIT.load(Relaxed) {
        return;
    }
    let Some(shared) = crate::SHARED.get() else {
        return;
    };
    let screen = screen(&shared.lock().unwrap());
    let Some(screen) = screen else {
        return;
    };
    let Ok((entity, mut inv)) = players.single_mut() else {
        return;
    };
    if hands_of(&inv).held {
        return;
    }
    let offhand = InteractionHand::Off.menu_slot(inv.selected_hotbar_slot);
    if let Some(stack) = inv.inventory_menu.slot_mut(offhand)
        && is_totem(stack)
    {
        stack.split(1);
    }
    *SENT.lock().unwrap() = None;
    let h = hands_of(&inv);
    if h.offhand {
        return;
    }
    if s.flag(setting::ILLEGIT) && REFUSED.load(Relaxed) {
        return;
    }

    let can_click =
        s.flag(setting::ILLEGIT) || (screen == Screen::Slots && !h.no_slots && h.cursor_empty);
    if can_click {
        let Some(slot) = h.spare else {
            return;
        };
        let instant = inv.menu().slot(usize::from(slot)).cloned();
        commands.trigger(swap_click(entity, h.window, slot, OFFHAND));
        if h.window == 0 {
            *SENT.lock().unwrap() = Some(Sent {
                at: now,
                slot,
                instant,
            });
        }
        HOLD.store(now + SETTLE_TICKS, Relaxed);
    } else if screen == Screen::Hand {
        let Some(slot) = h.hotbar else {
            return;
        };
        BORROW.record(h.selected, slot);
        inv.selected_hotbar_slot = slot;
        commands
            .entity(entity)
            .insert(LastSentSelectedHotbarSlot { slot });
        crate::client::outbox::send_from(entity, ServerboundSetCarriedItem { slot: slot as u16 });
        crate::client::outbox::send_from(
            entity,
            ServerboundPlayerAction {
                action: Action::SwapItemWithOffhand,
                pos: BlockPos::new(0, 0, 0),
                direction: Direction::Down,
                seq: 0,
            },
        );
        AWAIT.store(now + SETTLE_TICKS, Relaxed);
    } else {
        return;
    }
    NEXT.pace(now, s.range(setting::DELAY));
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    BORROW.put_back(bot);
    let was_still = STILL.swap(false, Relaxed);
    if !enabled() {
        return;
    }
    let s = store();
    let now = crate::client::tracking::client_ticks();
    if NEXT.waiting(now) {
        return;
    }

    let (health, screen) = {
        let st = shared.lock().unwrap();
        let Some(screen) = screen(&st) else {
            return;
        };
        (
            st.session.health + st.session.health_display.absorption,
            screen,
        )
    };

    let Some(mut h) = hands(bot) else {
        return;
    };
    let illegit = s.flag(setting::ILLEGIT);
    let can_click = !h.no_slots
        && if illegit {
            screen != Screen::Hand
        } else {
            screen == Screen::Slots && h.cursor_empty
        };

    if h.offhand {
        AWAIT.store(0, Relaxed);
        SENT.lock()
            .unwrap()
            .take_if(|sent| now - sent.at > SETTLE_TICKS);
        if !h.held {
            BACKUP.store(NONE, Relaxed);
            let backup_click =
                !h.no_slots && screen == Screen::Slots && (illegit || h.cursor_empty);
            if s.flag(setting::MAINHAND)
                && backup_click
                && let Some(slot) = h.spare
                && in_danger(bot, shared, health)
            {
                click(bot, h.window, slot, h.selected);
                BACKUP.store(h.selected as i32, Relaxed);
                NEXT.pace(now, s.range(setting::DELAY));
            }
        }
        return;
    }
    if settle(bot, now) {
        match hands(bot) {
            Some(again) => h = again,
            None => return,
        }
    }
    if now < AWAIT.load(Relaxed) || now < HOLD.load(Relaxed) {
        return;
    }

    let backup = h.held && BACKUP.load(Relaxed) == h.selected as i32;
    if !backup && s.choice(setting::MODE) == TotemMode::Smart && !in_danger(bot, shared, health) {
        return;
    }

    let moved = if illegit {
        let source = h.spare.or((h.held && !h.no_slots).then_some(h.held_slot));
        source.is_some_and(|slot| {
            if REFUSED.load(Relaxed) {
                if !was_still {
                    STILL_SINCE.store(now, Relaxed);
                }
                STILL.store(true, Relaxed);
                let speed = bot
                    .component::<Physics>()
                    .map_or(0.0, |p| p.velocity.x.hypot(p.velocity.z));
                if !stands(now - STILL_SINCE.load(Relaxed), speed) {
                    return false;
                }
            }
            click(bot, h.window, slot, OFFHAND);
            if h.window == 0 {
                *SENT.lock().unwrap() = Some(Sent {
                    at: now,
                    slot,
                    instant: None,
                });
            }
            true
        })
    } else {
        match screen {
            Screen::Hand => {
                let borrow = if h.held { None } else { h.hotbar };
                if h.held || borrow.is_some() {
                    if let Some(k) = borrow {
                        BORROW.lend(bot, h.selected, k);
                    }
                    swap_hands(bot);
                    AWAIT.store(now + SETTLE_TICKS, Relaxed);
                    true
                } else {
                    false
                }
            }
            Screen::Slots if can_click => {
                let source = h.spare.or(h.held.then_some(h.held_slot));
                source.is_some_and(|slot| {
                    click(bot, h.window, slot, OFFHAND);
                    true
                })
            }
            _ => false,
        }
    };
    if moved {
        NEXT.pace(now, s.range(setting::DELAY));
    }
}

fn click(bot: &Client, window: i32, slot: u16, target: u8) {
    bot.ecs
        .write()
        .trigger(swap_click(bot.entity, window, slot, target));
}

fn swap_click(entity: Entity, window: i32, slot: u16, target: u8) -> ContainerClickEvent {
    ContainerClickEvent {
        entity,
        window_id: window,
        operation: SwapClick {
            source_slot: slot,
            target_slot: target,
        }
        .into(),
    }
}

struct Hands {
    window: i32,
    no_slots: bool,
    cursor_empty: bool,
    offhand: bool,
    selected: u8,
    held: bool,
    held_slot: u16,
    hotbar: Option<u8>,
    spare: Option<u16>,
}

fn hands(bot: &Client) -> Option<Hands> {
    Some(hands_of(&*bot.component::<Inventory>().ok()?))
}

fn hands_of(inv: &Inventory) -> Hands {
    let player = &inv.inventory_menu;
    let menu = inv.menu();
    let selected = inv.selected_hotbar_slot;
    let at = |m: &Menu, k: u8| *m.hotbar_slots_range().start() + k as usize;

    let held = player.slot(at(player, selected)).is_some_and(is_totem);
    let hotbar = (0..9u8)
        .filter(|&k| k != selected)
        .find(|&k| player.slot(at(player, k)).is_some_and(is_totem));

    let no_slots = matches!(menu, Menu::Lectern { .. });
    let (held_slot, spare) = if no_slots {
        (0, None)
    } else {
        let held_slot = at(menu, selected);
        let spare = menu
            .player_slots_without_hotbar_range()
            .chain(menu.hotbar_slots_range())
            .find(|&i| i != held_slot && menu.slot(i).is_some_and(is_totem));
        (held_slot as u16, spare.map(|i| i as u16))
    };

    Hands {
        window: inv.id,
        no_slots,
        cursor_empty: inv.carried.is_empty(),
        offhand: is_totem(&player.as_player().offhand),
        selected,
        held,
        held_slot,
        hotbar,
        spare,
    }
}

fn is_totem(stack: &ItemStack) -> bool {
    matches!(stack, ItemStack::Present(d) if d.kind == ItemKind::TotemOfUndying)
}

fn in_danger(bot: &Client, shared: &SharedMutex, health: f32) -> bool {
    let s = store();
    if health <= s.num(setting::HEALTH) {
        return true;
    }
    if s.flag(setting::ELYTRA) && bot.component::<FallFlying>().is_ok_and(|f| **f) {
        return true;
    }
    if s.flag(setting::FALL) && fall_damage(bot) >= health {
        return true;
    }
    if s.flag(setting::EXPLOSION) && explosion_damage(bot) >= health {
        return true;
    }
    s.flag(setting::DIVE) && dive_kills(bot, shared, health)
}

fn dive_kills(bot: &Client, shared: &SharedMutex, health: f32) -> bool {
    let Some(dives) = super::threats::dives(bot, shared) else {
        return false;
    };
    let Some(body) = bot
        .component::<Physics>()
        .ok()
        .map(|p| super::auto_web::corners(&p.bounding_box))
    else {
        return false;
    };
    let shield = offhand_shield(bot, shared);
    dives
        .strikes(std::slice::from_ref(&body), usize::MAX)
        .any(|s| s.damage >= health && !shield.is_some_and(|shield| shield_holds(&s, shield)))
}

#[derive(Clone, Copy)]
struct Shield {
    up: Option<i32>,
    min: f32,
}

fn offhand_shield(bot: &Client, shared: &SharedMutex) -> Option<Shield> {
    use super::registry::auto_shield;
    use crate::play::interaction::{is_using_item, use_ticks, using_hand};

    let s = store();
    if !super::auto_shield::enabled()
        || !s.flag(auto_shield::DIVES)
        || super::hands_off(&shared.lock().unwrap())
    {
        return None;
    }
    let selected = bot.selected_hotbar_slot().ok()?;
    let Some((None, false)) = super::throws::find(bot, selected, ItemKind::Shield) else {
        return None;
    };
    let up = use_ticks(ItemKind::Shield).filter(|_| using_hand() == Some(InteractionHand::Off));
    if up.is_none() && is_using_item() {
        return None;
    }
    Some(Shield {
        up,
        min: s.num(auto_shield::MIN_DAMAGE),
    })
}

fn shield_holds(strike: &super::threats::Strike, shield: Shield) -> bool {
    use super::reader::SHIELD_UP;
    use super::threats::RAISE;

    !strike.axe
        && match shield.up {
            Some(up) => i64::from(up) + strike.first as i64 >= SHIELD_UP,
            None => strike.first > RAISE && strike.damage >= shield.min,
        }
}

fn fall_damage(bot: &Client) -> f32 {
    let (fallen, falling) = {
        let Ok(p) = bot.component::<Physics>() else {
            return 0.0;
        };
        (p.fall_distance, !p.on_ground() && p.velocity.y < 0.0)
    };
    if !falling {
        return 0.0;
    }
    let Ok(feet) = bot.position() else {
        return 0.0;
    };
    match landing(bot, feet) {
        Landing::Ground(drop) => fall_formula(fallen + drop),
        Landing::Fluid(_) => 0.0,
        Landing::None => f32::INFINITY,
    }
}

pub(super) enum Landing {
    Ground(f64),
    Fluid(f64),
    None,
}

pub(super) fn landing(bot: &Client, feet: AzVec3) -> Landing {
    let Ok(world) = bot.world() else {
        return Landing::None;
    };
    let world = world.read();
    let hit = clip(
        &world.chunks,
        ClipContext {
            from: feet,
            to: AzVec3 {
                x: feet.x,
                y: feet.y - FALL_SEARCH,
                z: feet.z,
            },
            block_shape_type: BlockShapeType::Collider,
            fluid_pick_type: FluidPickType::Any,
            held_item: azalea_registry::builtin::ItemKind::Air,
            entity: None,
        },
    );
    if hit.miss {
        return Landing::None;
    }
    let fluid = world
        .get_block_state(hit.block_pos)
        .is_some_and(|st| FluidState::from(st).kind != FluidKind::Empty);
    if fluid {
        Landing::Fluid(feet.y - hit.location.y)
    } else {
        Landing::Ground(feet.y - hit.location.y)
    }
}

fn fall_formula(distance: f64) -> f32 {
    (distance + 1.0e-6 - SAFE_FALL).floor().max(0.0) as f32
}

fn explosion_damage(bot: &Client) -> f32 {
    let Ok(feet) = bot.position() else {
        return 0.0;
    };
    let feet = [feet.x, feet.y, feet.z];
    let mut total = 0.0;
    super::nearby::each(bot, |e| {
        let power = match e.kind {
            EntityKind::EndCrystal => 6.0,
            EntityKind::Tnt | EntityKind::TntMinecart => 4.0,
            EntityKind::Creeper => {
                let swelling = e.world.get::<SwellDir>(e.entity).is_some_and(|d| d.0 > 0);
                if !swelling {
                    return;
                }
                let charged = e.world.get::<IsPowered>(e.entity).is_some_and(|p| p.0);
                if charged { 6.0 } else { 3.0 }
            }
            _ => return,
        };
        let b = &e.physics.bounding_box;
        let at = [
            (b.min.x + b.max.x) * 0.5,
            b.min.y,
            (b.min.z + b.max.z) * 0.5,
        ];
        total += crate::util::combat::blast(power, distance(feet, at), 1.0);
    });
    total * HARD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shield_in_time_saves_the_totem() {
        use super::super::threats::{RAISE, Strike};

        let strike = |first: usize| Strike {
            id: 1,
            first,
            from: [0.0; 3],
            damage: 30.0,
            share: 30.0,
            axe: false,
        };
        let down = Shield { up: None, min: 4.0 };
        assert!(shield_holds(&strike(RAISE + 1), down));
        assert!(!shield_holds(&strike(RAISE), down));
        assert!(!shield_holds(
            &strike(RAISE + 1),
            Shield { min: 40.0, ..down }
        ));
        let up = |ticks: i32| Shield {
            up: Some(ticks),
            min: 4.0,
        };
        assert!(shield_holds(&strike(RAISE), up(0)));
        assert!(shield_holds(&strike(1), up(4)));
        assert!(!shield_holds(&strike(1), up(3)));
        assert!(!shield_holds(
            &Strike {
                axe: true,
                ..strike(1)
            },
            up(20)
        ));
    }

    #[test]
    fn fall_damage_starts_past_three_blocks() {
        assert_eq!(fall_formula(3.0), 0.0);
        assert_eq!(fall_formula(3.9), 0.0);
        assert_eq!(fall_formula(4.0), 1.0);
        assert_eq!(fall_formula(23.5), 20.0);
        assert_eq!(fall_formula(0.0), 0.0);
    }
}
