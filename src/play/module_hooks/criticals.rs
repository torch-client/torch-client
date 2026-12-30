use azalea::app::{App, Plugin};
use azalea::attack::{AttackQueued, TicksSinceLastAttack, get_attack_strength_scale};
use azalea::block::fluid_state::FluidKind;
use azalea::ecs::prelude::*;
use azalea::ecs::query::QueryData;
use azalea::entity::indexing::EntityIdIndex;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::{
    AbstractLivingUsingItem, AbstractLivingUsingOffhand, FallFlying, Health, Sprinting,
};
use azalea::entity::{
    ActiveEffects, Attributes, EntityKindComponent, EntityUuid, FluidOnEyes, HasClientLoaded,
    LastSentPosition, LocalEntity, LookDirection, OnClimbable, Physics, Position,
};
use azalea::movement::LastSentLookDirection;
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea::physics::jump_from_ground;
use azalea::world::{WorldName, Worlds};
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::{BlockPos, Vec3};
use azalea_core::tick::GameTick;
use azalea_inventory::components::Enchantments;
use azalea_protocol::packets::game::s_move_player_pos::ServerboundMovePlayerPos;
use azalea_protocol::packets::game::s_move_player_pos_rot::ServerboundMovePlayerPosRot;
use azalea_protocol::packets::game::s_move_player_rot::ServerboundMovePlayerRot;
use azalea_protocol::packets::game::s_move_player_status_only::ServerboundMovePlayerStatusOnly;
use azalea_protocol::packets::game::s_punch::ServerboundPunch;
use azalea_protocol::packets::game::{ServerboundAttack, ServerboundClientTickEnd};
use azalea_registry::builtin::{BlockKind, ItemKind};

use crate::modules::criticals::{
    self as module, Attack, CritMode, Hops, MINI_JUMP_SPEED, MINI_JUMP_WAIT, Plan,
};
use crate::modules::mace_kill::{Batch, OneHit, Swing};
use crate::session::Gamemode;
use crate::util::combat::Defense;

#[derive(Resource, Default)]
struct Held(Option<Pending>);

pub(crate) fn holding(bot: &azalea::Client) -> bool {
    bot.ecs
        .read()
        .get_resource::<Held>()
        .is_some_and(|h| h.0.is_some())
}

#[derive(Clone, Copy)]
struct Pending {
    client: Entity,
    target: MinecraftEntityId,
    wait: Wait,
}

#[derive(Clone, Copy)]
enum Wait {
    Peak(f64),
    Ticks(u32),
}

pub struct CriticalsPlugin;

impl Plugin for CriticalsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Held>().add_systems(
            GameTick,
            criticals
                .after(azalea::inventory::ensure_has_sent_carried_item)
                .before(azalea::attack::handle_attack_queued),
        );
    }
}

#[derive(QueryData)]
#[query_data(mutable)]
struct Player {
    entity: Entity,
    physics: &'static mut Physics,
    position: &'static mut Position,
    direction: &'static LookDirection,
    sprinting: &'static Sprinting,
    world_name: &'static WorldName,
    effects: &'static ActiveEffects,
    inventory: &'static Inventory,
    climbing: &'static OnClimbable,
    eyes: &'static FluidOnEyes,
    ids: &'static EntityIdIndex,
    since_attack: &'static mut TicksSinceLastAttack,
    attributes: &'static Attributes,
    sent_look: &'static LastSentLookDirection,
    sent_position: &'static LastSentPosition,
    fall_flying: Option<&'static FallFlying>,
    queued: Option<&'static AttackQueued>,
}

#[allow(clippy::type_complexity)]
fn criticals(
    mut query: Query<Player, (With<LocalEntity>, With<HasClientLoaded>)>,
    kinds: Query<&EntityKindComponent>,
    targets: Query<(
        Option<&Health>,
        Option<&EntityUuid>,
        Option<&AbstractLivingUsingItem>,
        Option<&AbstractLivingUsingOffhand>,
    )>,
    worlds: Res<Worlds>,
    mut held: ResMut<Held>,
    mut commands: Commands,
) {
    let on = module::enabled();
    if !on && held.0.is_none() {
        return;
    }

    for PlayerItem {
        entity,
        mut physics,
        mut position,
        direction,
        sprinting,
        world_name,
        effects,
        inventory,
        climbing,
        eyes,
        ids,
        mut since_attack,
        attributes,
        sent_look,
        sent_position,
        fall_flying,
        queued,
    } in &mut query
    {
        if let Some(p) = held.0.as_mut().filter(|p| p.client == entity) {
            let due = !on
                || match p.wait {
                    Wait::Peak(last) => {
                        p.wait = if position.y <= last {
                            Wait::Ticks(0)
                        } else {
                            Wait::Peak(position.y)
                        };
                        false
                    }
                    Wait::Ticks(0) => true,
                    Wait::Ticks(n) => {
                        p.wait = Wait::Ticks(n - 1);
                        false
                    }
                };
            if due {
                commands.trigger(SendGamePacketEvent::new(
                    entity,
                    ServerboundAttack {
                        entity_id: p.target,
                    },
                ));
                commands.trigger(SendGamePacketEvent::new(entity, ServerboundPunch));
                held.0 = None;
            }
        }
        if !on {
            continue;
        }

        let Some(queued) = queued else {
            continue;
        };
        let target = ids.get_by_ecs_entity(queued.target);
        let mace = inventory.held_item().kind() == ItemKind::Mace;
        let kind = kinds.get(queued.target).ok().map(|k| **k);
        let state = targets.get(queued.target).ok();
        let alive = state.and_then(|t| t.0).is_none_or(|h| **h > 0.0);
        let attack = Attack {
            mace,
            gliding: fall_flying.is_some_and(|f| **f),
            unsteady: !physics.on_ground()
                || **eyes == FluidKind::Water
                || physics.is_in_lava()
                || **climbing,
            cobweb: in_cobweb(&physics, world_name, &worlds),
            living: alive && kind.is_some_and(crate::play::entity_collect::is_living),
            blocked: mace
                && kind == Some(azalea_registry::builtin::EntityKind::Player)
                && state.is_some_and(|(_, uuid, using, off)| {
                    blocked(
                        target.map(|t| t.0),
                        uuid,
                        using.is_some_and(|u| u.0),
                        off.is_some_and(|o| o.0),
                    )
                }),
            target: target.map(|id| id.0),
            holding: held.0.is_some(),
        };

        match module::plan(attack) {
            Plan::Nothing => {}
            Plan::Hops(hops) => send_hops(&mut commands, entity, &physics, **position, hops),
            Plan::OneHit(plan) => {
                let Some(target) = target else {
                    continue;
                };
                if crate::client::tracking::local_vehicle_id().is_some() {
                    continue;
                }
                let Some(world) = worlds.get(world_name) else {
                    continue;
                };
                let world = world.read();
                let swing = swing(
                    inventory,
                    effects,
                    attributes,
                    since_attack.0,
                    sprinting,
                    &world,
                );
                let (totems, defense) = guard(target.0);
                let at = **position;
                let sent = **sent_position;
                let settled = sent.distance_squared_to(at) <= 1.0;
                let feet = if settled { sent } else { at };
                let mut falls = plan.falls(if settled { totems } else { 0 }, &swing, &defense);
                while falls.heights().len() > 1
                    && !column_clear(&world, &physics, feet - at, falls.top())
                {
                    falls.truncate(falls.heights().len() - 1);
                }
                let batch = plan.batch(falls);
                if !column_clear(&world, &physics, feet - at, batch.falls.top()) {
                    send_hops(
                        &mut commands,
                        entity,
                        &physics,
                        **position,
                        module::SMASH_HOP,
                    );
                    continue;
                }
                commands.entity(entity).remove::<AttackQueued>();
                since_attack.0 = 0;
                let look = LookDirection::new(sent_look.y_rot, sent_look.x_rot);
                if let Some(landing) = one_hit(
                    &mut commands,
                    entity,
                    &physics,
                    at,
                    feet,
                    look,
                    target,
                    plan,
                    batch,
                    &world,
                ) {
                    **position = landing;
                }
            }
            Plan::Hold(mode) => {
                let Some(target) = target else {
                    continue;
                };
                commands.entity(entity).remove::<AttackQueued>();
                since_attack.0 = 0;
                let wait = if mode == CritMode::Jump {
                    jump_from_ground(
                        &mut physics,
                        *position,
                        *direction,
                        *sprinting,
                        world_name,
                        &worlds,
                        effects,
                    );
                    Wait::Peak(position.y)
                } else {
                    physics.velocity.y = MINI_JUMP_SPEED;
                    Wait::Ticks(MINI_JUMP_WAIT)
                };
                held.0 = Some(Pending {
                    client: entity,
                    target,
                    wait,
                });
            }
        }
    }

    if let Some(p) = held.0
        && query.get(p.client).is_err()
    {
        held.0 = None;
    }
}

pub(super) fn end_move(commands: &mut Commands, entity: Entity) {
    if crate::util::wire_before_26_3() {
        return;
    }
    #[cfg(feature = "click_gui")]
    crate::modules::fake_player::extra_tick_end();
    commands.trigger(SendGamePacketEvent::new(entity, ServerboundClientTickEnd));
}

fn send_hops(commands: &mut Commands, entity: Entity, physics: &Physics, at: Vec3, hops: Hops) {
    let flags = crate::play::move_flags(physics, false);
    for &dy in hops.heights() {
        commands.trigger(SendGamePacketEvent::new(
            entity,
            ServerboundMovePlayerPos {
                pos: Vec3::new(at.x, at.y + dy, at.z),
                flags,
            },
        ));
        end_move(commands, entity);
    }
}

#[allow(clippy::too_many_arguments)]
fn one_hit(
    commands: &mut Commands,
    entity: Entity,
    physics: &Physics,
    at: Vec3,
    feet: Vec3,
    look: LookDirection,
    target: MinecraftEntityId,
    plan: OneHit,
    batch: Batch,
    world: &azalea::world::World,
) -> Option<Vec3> {
    let flags = crate::play::move_flags(physics, false);
    let send_move = |commands: &mut Commands, pos: Vec3| {
        commands.trigger(SendGamePacketEvent::new(
            entity,
            ServerboundMovePlayerPosRot {
                pos,
                look_direction: look,
                flags,
            },
        ));
        end_move(commands, entity);
    };
    for (fillers, fall) in batch.hits() {
        for _ in 0..fillers {
            if batch.refill {
                commands.trigger(SendGamePacketEvent::new(
                    entity,
                    ServerboundMovePlayerStatusOnly { flags },
                ));
            } else {
                commands.trigger(SendGamePacketEvent::new(
                    entity,
                    ServerboundMovePlayerRot {
                        look_direction: look,
                        flags,
                    },
                ));
            }
        }
        send_move(commands, Vec3::new(feet.x, feet.y + fall, feet.z));
        send_move(commands, feet);
        commands.trigger(SendGamePacketEvent::new(
            entity,
            ServerboundAttack { entity_id: target },
        ));
        if plan.swing {
            commands.trigger(SendGamePacketEvent::new(entity, ServerboundPunch));
        }
    }
    let (side, up) = plan.offset?;
    let mut sides = OneHit::sides(side);
    for i in (1..sides.len()).rev() {
        let j = (crate::modules::roll(0.0, (i + 1) as f32) as usize).min(i);
        sides.swap(i, j);
    }
    let landing = sides
        .iter()
        .chain(std::iter::once(&(0.0, 0.0)))
        .map(|&(dx, dz)| Vec3::new(at.x + dx, at.y + up, at.z + dz))
        .find(|&pos| free(world, physics, at, pos))
        .unwrap_or(at);
    send_move(commands, landing);
    (landing != at).then_some(landing)
}

fn column_clear(world: &azalea::world::World, physics: &Physics, delta: Vec3, height: f64) -> bool {
    let b = &physics.bounding_box;
    let max = b.max + delta;
    let column = azalea_core::aabb::Aabb {
        min: b.min + delta,
        max: Vec3::new(max.x, max.y + height, max.z),
    };
    get_block_collisions(world, &column)
        .iter()
        .all(|shape| shape.is_empty())
}

fn free(world: &azalea::world::World, physics: &Physics, from: Vec3, to: Vec3) -> bool {
    let feet = BlockPos::from(to);
    if world.get_block_state(feet).is_none() {
        return false;
    }
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                let Some(state) = world.get_block_state(feet + BlockPos::new(x, y, z)) else {
                    continue;
                };
                if matches!(
                    BlockKind::from(state),
                    BlockKind::Lava
                        | BlockKind::Fire
                        | BlockKind::SoulFire
                        | BlockKind::MagmaBlock
                        | BlockKind::Campfire
                        | BlockKind::SoulCampfire
                        | BlockKind::SweetBerryBush
                        | BlockKind::PowderSnow
                ) {
                    return false;
                }
            }
        }
    }
    let delta = to - from;
    let b = &physics.bounding_box;
    let moved = azalea_core::aabb::Aabb {
        min: b.min + delta,
        max: b.max + delta,
    };
    get_block_collisions(world, &moved)
        .iter()
        .all(|shape| shape.is_empty())
}

fn blocked(id: Option<i32>, uuid: Option<&EntityUuid>, using: bool, off_hand: bool) -> bool {
    let creative = uuid.is_some_and(|u| {
        crate::client::tablist::with_lookup(|l| l.gamemode(u.as_u128())) == Some(Gamemode::Creative)
    });
    if creative {
        return true;
    }
    id.is_some_and(|id| shield_raised(id, using, off_hand))
}

pub(crate) fn shield_raised(id: i32, using: bool, off_hand: bool) -> bool {
    using
        && crate::client::tracking::equipment()
            .lock()
            .unwrap()
            .get(&id)
            .is_some_and(|e| (if off_hand { &e.off_hand } else { &e.main_hand }).id == "shield")
}

const CHARGE_SLACK: u32 = 2;

fn swing(
    inventory: &Inventory,
    effects: &ActiveEffects,
    attributes: &Attributes,
    since_attack: u32,
    sprinting: &Sprinting,
    world: &azalea::world::World,
) -> Swing {
    let held = inventory.held_item();
    let base = crate::util::combat::attack_damage(&held, effects);
    let (mut density, mut breach) = (0, 0);
    if let Some(enchants) = held.get_component::<Enchantments>() {
        for (e, lvl) in &enchants.levels {
            match crate::play::inventory_bridge::enchantment_name(Some(&world.registries), e)
                .as_str()
            {
                "density" => density = (*lvl).max(0) as u32,
                "breach" => breach = (*lvl).max(0) as u32,
                _ => {}
            }
        }
    }
    Swing {
        base: base.max(0.0),
        charge: get_attack_strength_scale(
            since_attack.saturating_add(CHARGE_SLACK),
            attributes,
            0.5,
        ),
        recharge: get_attack_strength_scale(0, attributes, 0.5),
        crit: !**sprinting,
        density,
        breach,
    }
}

fn guard(id: i32) -> (usize, Defense) {
    let equipment = crate::client::tracking::equipment().lock().unwrap();
    let Some(e) = equipment.get(&id) else {
        return (0, Defense::default());
    };
    let totems = [&e.main_hand, &e.off_hand]
        .iter()
        .filter(|h| h.id == "totem_of_undying")
        .count();
    (totems, Defense::of(&e.worn, None))
}

fn in_cobweb(physics: &Physics, world_name: &WorldName, worlds: &Worlds) -> bool {
    let Some(world) = worlds.get(world_name) else {
        return false;
    };
    let world = world.read();
    let b = &physics.bounding_box;
    let lo = BlockPos::from(b.min);
    let hi = BlockPos::from(b.max);
    (lo.x..=hi.x).any(|x| {
        (lo.y..=hi.y).any(|y| {
            (lo.z..=hi.z).any(|z| {
                world
                    .get_block_state(BlockPos::new(x, y, z))
                    .is_some_and(|state| BlockKind::from(state) == BlockKind::Cobweb)
            })
        })
    })
}
