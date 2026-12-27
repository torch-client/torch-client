use bevy::platform::collections::{HashMap, HashSet};

use azalea::ecs::entity::Entity as AzEntity;
use azalea::prelude::*;
use azalea_core::{
    aabb::Aabb,
    position::{BlockPos as AzBlockPos, Vec3 as AzVec3},
};

use crate::client::tick::{held_item, local_pose};
use crate::client::tracking::{
    EntityAttributes, add_entity_data, anim_states, entity_anims, equipment, flag, game_time,
    has_map, head_yaws, meta_index_18, on_grounds, passengers, player_anim_key, velocities,
};
use crate::entities;
use crate::entities::physics::{CollideMemo, MEMO_CELLS, RestMemo};
use crate::entities::state::{Avatar, AvatarSkin};
use crate::play::mannequin_skin;

pub(crate) mod entity_event {
    pub const ARROW_POOF: u8 = 0;
    pub const JUMP: u8 = 1;
    pub const KINETIC_HIT: u8 = 2;
    pub const START_ATTACKING: u8 = 4;
    pub const SHAKE_WETNESS: u8 = 8;
    pub const USE_ITEM_COMPLETE: u8 = 9;
    pub const EAT_GRASS: u8 = 10;
    pub const OFFER_FLOWER: u8 = 11;
    pub const SQUID_ANIM_SYNCH: u8 = 19;
    pub const REDUCED_DEBUG_INFO: u8 = 22;
    pub const FULL_DEBUG_INFO: u8 = 23;
    pub const PERMISSION_LEVEL_ALL: u8 = 24;
    pub const PERMISSION_LEVEL_OWNERS: u8 = 28;
    pub const ARMORSTAND_WOBBLE: u8 = 32;
    pub const STOP_OFFER_FLOWER: u8 = 34;
    pub const PROTECTED_FROM_DEATH: u8 = 35;
    pub const RAVAGER_STUNNED: u8 = 39;
    pub const CANCEL_SHAKE_WETNESS: u8 = 56;
    pub const START_RAM: u8 = 58;
    pub const END_RAM: u8 = 59;
    pub const TENDRILS_SHIVER: u8 = 61;
    pub const SONIC_CHARGE: u8 = 62;
    pub const ARMADILLO_PEEK: u8 = 64;
    pub const SHAKE: u8 = 66;
    pub const TNT_PRIME: u8 = 70;
    pub const BOAT_BUBBLE_DOWN: u8 = 71;
    pub const BOAT_BUBBLE_UP: u8 = 72;
}

pub(crate) use azalea::physics::TICKS_REQUIRED_TO_FREEZE;

pub(crate) const METADATA_INDEX_18: u8 = 18;

fn entity_view_scale(bot: &Client) -> f64 {
    let render_distance = bot
        .component::<azalea::ClientInformation>()
        .map_or(12, |info| info.view_distance);
    (f64::from(render_distance) / 8.0).clamp(1.0, 2.5)
}

pub(crate) fn is_living(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind;
    !matches!(
        kind,
        EntityKind::Tnt
            | EntityKind::FallingBlock
            | EntityKind::Item
            | EntityKind::ItemDisplay
            | EntityKind::BlockDisplay
            | EntityKind::TextDisplay
            | EntityKind::ExperienceOrb
            | EntityKind::Arrow
            | EntityKind::SpectralArrow
            | EntityKind::Trident
            | EntityKind::Snowball
            | EntityKind::Egg
            | EntityKind::EnderPearl
            | EntityKind::ExperienceBottle
            | EntityKind::SplashPotion
            | EntityKind::LingeringPotion
            | EntityKind::WindCharge
            | EntityKind::BreezeWindCharge
            | EntityKind::EyeOfEnder
            | EntityKind::Fireball
            | EntityKind::SmallFireball
            | EntityKind::DragonFireball
            | EntityKind::WitherSkull
            | EntityKind::ShulkerBullet
            | EntityKind::LlamaSpit
            | EntityKind::FireworkRocket
            | EntityKind::Minecart
            | EntityKind::ChestMinecart
            | EntityKind::CommandBlockMinecart
            | EntityKind::FurnaceMinecart
            | EntityKind::HopperMinecart
            | EntityKind::SpawnerMinecart
            | EntityKind::TntMinecart
            | EntityKind::ArmorStand
            | EntityKind::ItemFrame
            | EntityKind::GlowItemFrame
            | EntityKind::Painting
            | EntityKind::LeashKnot
            | EntityKind::Cushion
            | EntityKind::EndCrystal
            | EntityKind::FishingBobber
            | EntityKind::AreaEffectCloud
            | EntityKind::Marker
            | EntityKind::Interaction
            | EntityKind::LightningBolt
            | EntityKind::EvokerFangs
            | EntityKind::OminousItemSpawner
    ) && crate::play::riding::Hull::of(kind).is_none()
}

fn is_unseen(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind;
    matches!(kind, EntityKind::Interaction | EntityKind::Marker)
}

pub(crate) fn is_mob(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind;
    is_living(kind) && !matches!(kind, EntityKind::Player | EntityKind::Mannequin)
}

struct EntityView<'w>(azalea::ecs::world::EntityRef<'w>);

impl EntityView<'_> {
    fn get_component<T: azalea::ecs::component::Component>(&self) -> Option<&T> {
        self.0.get::<T>()
    }
}

impl crate::client::tracking::Components for EntityView<'_> {
    fn read<C: azalea::ecs::component::Component, R>(&self, f: impl FnOnce(&C) -> R) -> Option<R> {
        self.get_component::<C>().map(f)
    }
}

fn hanging_position(
    kind: azalea_registry::builtin::EntityKind,
    pos: [f64; 3],
    direction: entities::Direction,
) -> [f64; 3] {
    if !is_item_frame(kind) {
        return pos;
    }
    const SHIFT_TO_BLOCK_WALL: f64 = 0.46875;
    let normal = direction.normal();
    [
        pos[0].floor() + 0.5 - normal[0] as f64 * SHIFT_TO_BLOCK_WALL,
        pos[1].floor() + 0.5 - normal[1] as f64 * SHIFT_TO_BLOCK_WALL,
        pos[2].floor() + 0.5 - normal[2] as f64 * SHIFT_TO_BLOCK_WALL,
    ]
}

fn instance_of<C: azalea::ecs::component::Component>(eref: &EntityView) -> bool {
    eref.get_component::<C>().is_some()
}

fn meta<C>(eref: &EntityView) -> Option<<C as std::ops::Deref>::Target>
where
    C: azalea::ecs::component::Component + std::ops::Deref,
    <C as std::ops::Deref>::Target: Clone,
{
    eref.get_component::<C>().map(|c| (**c).clone())
}

fn panda_variant(main: u8, hidden: u8) -> i32 {
    let by_id = |id: u8| if id <= 6 { i32::from(id) } else { 0 };
    let (main, hidden) = (by_id(main), by_id(hidden));
    if matches!(main, 4 | 5) && main != hidden {
        0
    } else {
        main
    }
}

fn is_tool(id: &str) -> bool {
    matches!(id, "shears" | "mace" | "trident")
        || ["_sword", "_axe", "_pickaxe", "_shovel", "_hoe"]
            .iter()
            .any(|kind| id.ends_with(kind))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VariantKey {
    Registry(&'static str, u32),
    Inline(&'static str),
}

fn variant_key<C>(eref: &EntityView) -> Option<VariantKey>
where
    C: azalea::ecs::component::Component + std::ops::Deref,
    <C as std::ops::Deref>::Target: azalea_registry::DataRegistry,
{
    use azalea_registry::DataRegistry;
    type Value<C> = <C as std::ops::Deref>::Target;
    let value = meta::<C>(eref)?;
    Some(VariantKey::Registry(
        <Value<C> as DataRegistry>::NAME,
        value.protocol_id(),
    ))
}

fn painting_variant_key(eref: &EntityView) -> Option<VariantKey> {
    use azalea_registry::{DataRegistry, Holder, data::PaintingVariant};
    match &eref
        .get_component::<azalea::entity::metadata::PaintingVariant>()?
        .0
    {
        Holder::Reference(v) => Some(VariantKey::Registry(PaintingVariant::NAME, v.protocol_id())),
        Holder::Direct(d) => crate::util::variants::painting_from_direct(d).map(VariantKey::Inline),
    }
}

fn resolve_variant(
    registries: Option<&azalea_core::registry_holder::RegistryHolder>,
    key: Option<VariantKey>,
) -> Option<String> {
    use azalea_registry::DataRegistry;
    match key? {
        VariantKey::Registry(name, id) => {
            let registries = registries?;
            let ident = registries.protocol_id_to_identifier(azalea::Identifier::from(name), id)?;
            Some(if name == azalea_registry::data::PaintingVariant::NAME {
                crate::util::variants::painting_from_registry(registries, ident)
            } else {
                ident.to_string()
            })
        }
        VariantKey::Inline(key) => Some(key.to_owned()),
    }
}

pub(crate) fn block_state_id(state: azalea::block::BlockState) -> Option<u32> {
    (!state.is_air()).then(|| state.id() as u32)
}

fn default_display_block(
    kind: azalea_registry::builtin::EntityKind,
    has_fuel: bool,
) -> Option<u32> {
    use azalea::block::BlockTrait;
    use azalea_registry::builtin::{BlockKind, EntityKind};
    let block = match kind {
        EntityKind::ChestMinecart => BlockKind::Chest,
        EntityKind::FurnaceMinecart => BlockKind::Furnace,
        EntityKind::TntMinecart => BlockKind::Tnt,
        EntityKind::HopperMinecart => BlockKind::Hopper,
        EntityKind::SpawnerMinecart => BlockKind::Spawner,
        EntityKind::CommandBlockMinecart => BlockKind::CommandBlock,
        _ => return None,
    };
    let mut block = Box::<dyn BlockTrait>::from(block);
    if has_fuel {
        let _ = block.set_property("lit", "true");
    }
    block_state_id(block.as_block_state())
}

fn entity_pose(pose: azalea::entity::Pose) -> entities::Pose {
    use azalea::entity::Pose as A;
    use entities::Pose as P;
    match pose {
        A::Standing => P::Standing,
        A::FallFlying => P::FallFlying,
        A::Sleeping => P::Sleeping,
        A::Swimming => P::Swimming,
        A::SpinAttack => P::SpinAttack,
        A::Crouching => P::Crouching,
        A::LongJumping => P::LongJumping,
        A::Dying => P::Dying,
        A::Croaking => P::Croaking,
        A::UsingTongue => P::UsingTongue,
        A::Sitting => P::Sitting,
        A::Roaring => P::Roaring,
        A::Sniffing => P::Sniffing,
        A::Emerging => P::Emerging,
        A::Digging => P::Digging,
        A::Sliding => P::Sliding,
        A::Shooting => P::Shooting,
        A::Inhaling => P::Inhaling,
    }
}

struct MetaCache {
    kind: azalea_registry::builtin::EntityKind,
    input: entities::feed::TickInput,
    variant: Option<VariantKey>,
    head_target_ids: [i32; 2],
    sleeping_pos: Option<AzBlockPos>,
    framed_map: Option<i32>,
    skin_wait: Option<u32>,
}

crate::util::global! {
    fn meta_cache() -> std::sync::Mutex<HashMap<i32, MetaCache>>
}

struct EntityDeferred {
    variant: Option<VariantKey>,
    head_target_ids: [i32; 2],
    sleeping_pos: Option<AzBlockPos>,
    block_pos: AzBlockPos,
    eye_pos: AzBlockPos,
}

struct Pending {
    id: i32,
    kind: azalea_registry::builtin::EntityKind,
    input: entities::feed::TickInput,
    deferred: EntityDeferred,
    fresh: bool,
    animal: bool,
    camel_pose: (bool, i64),
    glow: Glow,
    framed_map: Option<i32>,
    skin_wait: Option<u32>,
}

#[derive(Clone, Copy)]
struct Mount {
    vehicle: i32,
    index: usize,
    of: usize,
}

#[allow(clippy::too_many_arguments)]
fn seat_riders(
    mounts: &HashMap<i32, Mount>,
    pending: &[Pending],
    at: &HashMap<i32, u32>,
    anims: &mut HashMap<i32, entities::feed::EntityAnim>,
    player_anims: &mut HashMap<i32, crate::renderer::HumanoidAnim>,
    players: &mut [crate::session::OtherPlayerInfo],
    local: (i32, crate::session::PlayerBody),
    world_tick: &crate::client::tick_rate::WorldTick,
) -> Vec<(i32, [f64; 3])> {
    use crate::play::riding::{
        Hull, Passenger, SeatPose, passenger_attachment, vehicle_attachment,
    };
    use crate::session::{OtherPlayerInfo, PlayerBody};
    use azalea_registry::builtin::EntityKind;

    const MAX_DEPTH: usize = 4;
    let depth = |mut id: i32| {
        let mut d = 0;
        while let Some(m) = mounts.get(&id)
            && d < MAX_DEPTH
        {
            id = m.vehicle;
            d += 1;
        }
        d
    };
    let mut order: Vec<(usize, i32)> = mounts.keys().map(|&id| (depth(id), id)).collect();
    order.sort_unstable();

    let player_body = |players: &[OtherPlayerInfo], id: i32| {
        if id == local.0 {
            return local.1;
        }
        players
            .iter()
            .find(|p| p.id == id)
            .map_or(PlayerBody::STANDING, |p| p.body)
    };
    let pending_of = |id: i32| at.get(&id).map(|&i| &pending[i as usize]);
    let mut seated = Vec::with_capacity(order.len());
    for (_, rider) in order {
        if !world_tick.entity_ticks(rider) {
            continue;
        }
        let m = mounts[&rider];
        let seated_rider = match anims.get(&rider) {
            Some(a) => Some((a.kind, a.seat_body())),
            None => player_anims.get(&rider).map(|a| {
                (
                    EntityKind::Player,
                    a.seat_body(&player_body(players, rider)),
                )
            }),
        };
        let (vehicle_kind, vehicle, ride) = match anims.get_mut(&m.vehicle) {
            Some(a) => {
                if m.index == 0 {
                    a.set_carries_mob(seated_rider.is_some_and(|(kind, _)| is_mob(kind)));
                }
                (a.kind, a.seat_body(), a.cart_ride())
            }
            None => match player_anims.get(&player_anim_key(m.vehicle)) {
                Some(a) => (
                    EntityKind::Player,
                    a.seat_body(&player_body(players, m.vehicle)),
                    None,
                ),
                None => continue,
            },
        };
        let Some((rider_kind, body)) = seated_rider else {
            continue;
        };
        let (camel_sitting, camel_pose_time) =
            pending_of(m.vehicle).map_or((false, i64::MAX), |p| p.camel_pose);
        let pose = SeatPose {
            stand: vehicle.stand,
            camel_sitting,
            camel_pose_time,
        };
        let passenger = Passenger {
            kind: rider_kind,
            animal: pending_of(rider).is_some_and(|p| p.animal),
            index: m.index,
            of: m.of,
        };
        let seat = passenger_attachment(
            vehicle_kind,
            vehicle.y_rot,
            vehicle.scale,
            vehicle.height,
            passenger,
            pose,
        );
        let drop = vehicle_attachment(rider_kind, body.scale, body.width, vehicle.width);
        let pos = [
            vehicle.pos[0] + seat.x,
            vehicle.pos[1] + seat.y - drop,
            vehicle.pos[2] + seat.z,
        ];
        let boat_turn = Hull::of(vehicle_kind)
            .filter(|_| rider_kind != EntityKind::Breeze)
            .map(|hull| {
                let max = match hull {
                    Hull::ChestBoat | Hull::ChestRaft => 1,
                    Hull::Boat | Hull::Raft => 2,
                };
                let offset = (passenger.animal && m.of == max).then_some(if rider % 2 == 0 {
                    90.0
                } else {
                    270.0
                });
                (vehicle.y_rot, offset)
            });
        if let Some(a) = anims.get_mut(&rider) {
            a.set_seated_pos(pos);
            if let Some((boat_y_rot, offset)) = boat_turn {
                a.turn_in_boat(boat_y_rot, offset);
            }
            a.set_cart_ride(ride);
        } else if let Some(a) = player_anims.get_mut(&rider) {
            a.set_seated_pos(pos);
            if let Some((boat_y_rot, _)) = boat_turn {
                a.turn_in_boat(boat_y_rot);
            }
            if let Some(p) = players.iter_mut().find(|p| p.id == rider) {
                p.anim.set_seated_pos(pos);
                if let Some((boat_y_rot, _)) = boat_turn {
                    p.anim.turn_in_boat(boat_y_rot);
                }
                p.cart_ride = ride;
            }
        }
        seated.push((rider, pos));
    }
    seated
}

fn write_back_seats(bot: &Client, seated: &[(i32, [f64; 3])]) {
    use azalea::entity::Position;
    use azalea::entity::indexing::EntityIdIndex;
    use azalea_core::entity_id::MinecraftEntityId;

    if seated.is_empty() {
        return;
    }
    {
        let mut movers = crate::client::tracking::movers().lock().unwrap();
        for &(id, pos) in seated {
            if let Some(walk) = movers.get_mut(&id).and_then(|mover| mover.walk.as_mut()) {
                walk.seat(pos);
            }
        }
    }
    let mut ecs = bot.ecs.write();
    let Some(index) = ecs.get::<EntityIdIndex>(bot.entity) else {
        return;
    };
    let found: Vec<(AzEntity, [f64; 3])> = seated
        .iter()
        .filter_map(|&(id, pos)| Some((index.get_by_minecraft_entity(MinecraftEntityId(id))?, pos)))
        .collect();
    for (entity, [x, y, z]) in found {
        if let Some(mut position) = ecs.get_mut::<Position>(entity) {
            **position = AzVec3 { x, y, z };
        }
    }
}

#[derive(Clone, Copy)]
enum Glow {
    Off,
    Team(u128),
    Fixed(u32),
}

impl Glow {
    fn outline(self) -> u32 {
        match self {
            Glow::Off => 0,
            Glow::Team(_) => 0xFFFF_FFFF,
            Glow::Fixed(rgb) => 0xFF00_0000 | rgb,
        }
    }
}

fn team_outlines(pending: &mut [Pending]) {
    if !pending.iter().any(|p| matches!(p.glow, Glow::Team(_))) {
        return;
    }
    crate::client::tablist::with_lookup(|tab| {
        let mut buf = [0u8; uuid::fmt::Hyphenated::LENGTH];
        for p in pending.iter_mut() {
            let Glow::Team(uuid) = p.glow else { continue };
            let name = uuid::Uuid::from_u128(uuid)
                .hyphenated()
                .encode_lower(&mut buf);
            if let Some(rgb) = tab.team_color(name) {
                p.input.outline = 0xFF00_0000 | rgb;
            }
        }
    });
}

fn seat_and_glow(
    eref: &EntityView<'_>,
    kind: azalea_registry::builtin::EntityKind,
    rider: bool,
) -> (bool, (bool, i64), Glow) {
    use azalea::entity::metadata;
    use azalea_registry::builtin::EntityKind;

    let animal = rider && instance_of::<metadata::AbstractAnimal>(eref);
    let camel_pose = if matches!(kind, EntityKind::Camel | EntityKind::CamelHusk) {
        crate::play::riding::camel_pose(eref.get_component::<metadata::LastPoseChangeTick>())
    } else {
        (false, i64::MAX)
    };
    let glow = if !flag::<metadata::CurrentlyGlowing>(eref) {
        Glow::Off
    } else if let Some(rgb) = eref
        .get_component::<metadata::GlowColorOverride>()
        .map(|c| c.0)
        .filter(|rgb| *rgb != -1)
    {
        Glow::Fixed(rgb as u32)
    } else {
        eref.get_component::<azalea::entity::EntityUuid>()
            .map_or(Glow::Off, |u| Glow::Team(u.as_u128()))
    };
    (animal, camel_pose, glow)
}

fn par_map<T: Sync, R: Send + 'static>(items: &[T], f: impl Fn(&T) -> R + Send + Sync) -> Vec<R> {
    let Some((pool, size)) = fan_out(items.len()) else {
        return items.iter().map(f).collect();
    };
    let total = items.len();
    let parts: Vec<Vec<R>> = pool.scope(|scope| {
        for (n, chunk) in items.chunks(size).enumerate() {
            let f = &f;
            scope.spawn(async move {
                let _churn = crate::diag::alloc::scope(crate::diag::alloc::Site::Entities);
                let mut out = Vec::with_capacity(if n == 0 { total } else { chunk.len() });
                out.extend(chunk.iter().map(f));
                out
            });
        }
    });
    let mut parts = parts.into_iter();
    let mut out = parts.next().unwrap_or_default();
    for part in parts {
        out.extend(part);
    }
    out
}

fn par_width() -> usize {
    static WIDTH: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *WIDTH.get_or_init(|| {
        std::env::var("MC_PAR")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(4)
    })
}

fn fan_out(len: usize) -> Option<(&'static bevy::tasks::ComputeTaskPool, usize)> {
    if par_width() <= 1 {
        return None;
    }

    let pool = bevy::tasks::ComputeTaskPool::try_get()?;
    let threads = par_width().min(pool.thread_num()).max(1);
    if len < threads * 2 {
        return None;
    }

    Some((pool, len.div_ceil(threads).max(1)))
}

fn par_for_each_mut<T: Send>(items: &mut [T], f: impl Fn(&mut T) + Send + Sync) {
    let Some((pool, size)) = fan_out(items.len()) else {
        items.iter_mut().for_each(f);
        return;
    };
    pool.scope(|scope| {
        for chunk in items.chunks_mut(size) {
            let f = &f;
            scope.spawn(async move {
                let _churn = crate::diag::alloc::scope(crate::diag::alloc::Site::Entities);
                chunk.iter_mut().for_each(f);
            });
        }
    });
}

fn max_fed_entities() -> usize {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| entities::env_entity_cap("MC_MAX_FED", 10_000))
}

fn max_simulated_entities() -> usize {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| entities::env_entity_cap("MC_MAX_SIMULATED", 12_000))
}

pub(crate) fn cached_query<'c, D, F>(
    bot: &Client,
    cache: &'c mut Option<(
        azalea::ecs::world::WorldId,
        azalea::ecs::query::QueryState<D, F>,
    )>,
) -> &'c mut azalea::ecs::query::QueryState<D, F>
where
    D: azalea::ecs::query::QueryData,
    F: azalea::ecs::query::QueryFilter,
{
    let stale = {
        let ecs = bot.ecs.read();
        cache.as_ref().is_none_or(|(id, _)| *id != ecs.id())
    };
    if stale {
        let mut ecs = bot.ecs.write();
        *cache = Some((ecs.id(), ecs.query_filtered::<D, F>()));
    }
    &mut cache.as_mut().expect("filled above").1
}

fn nearby_entities(bot: &Client, origin: AzVec3, cap: usize) -> Vec<(AzEntity, AzVec3, i32)> {
    use azalea::ecs::query::{QueryState, Without};
    use azalea::ecs::world::WorldId;
    use azalea::entity::{LocalEntity, Position, metadata};
    use azalea_core::entity_id::MinecraftEntityId;
    use azalea_world::WorldName;

    type NearbyQuery = QueryState<
        (
            AzEntity,
            &'static WorldName,
            &'static Position,
            &'static MinecraftEntityId,
        ),
        (Without<LocalEntity>, Without<metadata::Player>),
    >;
    static CACHE: crate::session::SideMutex<Option<(WorldId, NearbyQuery)>> =
        crate::session::SideMutex::new(None);

    let world_name = {
        let Ok(name) = bot.component::<WorldName>() else {
            return Vec::new();
        };
        name.clone()
    };

    let mut cache = CACHE.lock().unwrap();
    let query = cached_query(bot, &mut *cache);
    let ecs = bot.ecs.read();
    let mut all: Vec<(AzEntity, AzVec3, i32)> = query
        .iter(&ecs)
        .filter(|(_, name, _, _)| **name == world_name)
        .map(|(entity, _, pos, id)| (entity, **pos, id.0))
        .collect();
    drop(ecs);
    drop(cache);

    if all.len() > cap {
        all.select_nth_unstable_by_key(cap, |(_, pos, _)| {
            pos.distance_squared_to(origin).to_bits()
        });
    }
    all
}

fn is_bare_object(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind;
    matches!(
        kind,
        EntityKind::Tnt | EntityKind::FallingBlock | EntityKind::ExperienceOrb
    )
}

fn item_label(stack: &azalea_inventory::ItemStack) -> (std::sync::Arc<[crate::text::Span]>, i32) {
    let slot = crate::play::inventory_bridge::slot_stack(stack, None, false);
    if slot.is_empty() {
        return (std::sync::Arc::default(), 0);
    }
    (
        crate::gui::tooltip::styled_hover_name(&slot).into(),
        slot.count as i32,
    )
}

#[inline]
fn is_item_frame(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind;
    matches!(kind, EntityKind::ItemFrame | EntityKind::GlowItemFrame)
}

fn frame_map(
    framed: i32,
) -> (
    Option<i32>,
    Option<std::sync::Arc<crate::session::FrameMarkers>>,
) {
    match crate::client::tracking::framed_map(framed) {
        Some(markers) => (Some(framed), markers),
        None => (None, None),
    }
}

pub(crate) fn collect_entities(
    bot: &Client,
    seen_players: &HashSet<i32>,
    players: &mut [crate::session::OtherPlayerInfo],
    camera: Option<i32>,
    hide_camera: bool,
    world_tick: &crate::client::tick_rate::WorldTick,
) -> (
    std::sync::Arc<Vec<entities::feed::EntityAnim>>,
    Option<entities::feed::EntityAnim>,
) {
    use azalea::entity::dimensions::EntityDimensions;
    use azalea::entity::{EntityKindComponent, metadata};
    use azalea::entity::{LookDirection, Position};
    use azalea_core::entity_id::MinecraftEntityId;
    use azalea_registry::builtin::EntityKind;
    use entities::Pose;
    use entities::feed::{EntityAnim, TickInput, walk_factor};

    let Ok(origin) = bot.position() else {
        return (std::sync::Arc::default(), None);
    };
    let driven = crate::play::riding::driven_pose();
    let new_carts = crate::client::tracking::minecart_improvements();
    let cart_views: HashMap<i32, crate::util::minecart_lerp::LerpView> = if new_carts {
        crate::client::tracking::cart_lerps()
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, lerp)| lerp.view().active())
            .map(|(id, lerp)| (*id, lerp.view().clone()))
            .collect()
    } else {
        HashMap::new()
    };

    let heads_guard = head_yaws().lock().unwrap();
    let equip_guard = equipment().lock().unwrap();
    let meta18_guard = meta_index_18().lock().unwrap();
    let grounded_guard = on_grounds().lock().unwrap();
    let add_entity_data_guard = add_entity_data().lock().unwrap();
    let velocity_guard = velocities().lock().unwrap();
    let attributes_guard = crate::client::tracking::attributes().lock().unwrap();
    let heads = &*heads_guard;
    let equip = &*equip_guard;
    let meta18 = &*meta18_guard;
    let grounded = &*grounded_guard;
    let add_entity_data_map = &*add_entity_data_guard;
    let velocity_map = &*velocity_guard;
    let attributes_map = &*attributes_guard;
    let (riders, vehicles, mounts): (HashSet<i32>, HashSet<i32>, HashMap<i32, Mount>) = {
        let map = passengers().lock().unwrap();
        (
            map.values().flatten().copied().collect(),
            map.iter()
                .filter(|(_, list)| !list.is_empty())
                .map(|(id, _)| *id)
                .collect(),
            map.iter()
                .flat_map(|(vehicle, list)| {
                    list.iter().enumerate().map(move |(index, rider)| {
                        let mount = Mount {
                            vehicle: *vehicle,
                            index,
                            of: list.len(),
                        };
                        (*rider, mount)
                    })
                })
                .collect(),
        )
    };
    let leash_guard = crate::client::tracking::leashes().lock().unwrap();
    let leash_map = (!leash_guard.is_empty()).then_some(&*leash_guard);
    let now = game_time();
    let local_id = crate::client::tracking::local_entity_id();
    let mut local_body = crate::session::PlayerBody::STANDING;
    if vehicles.contains(&local_id) {
        let pose = local_pose(
            bot.component::<azalea::entity::Pose>()
                .map(|p| *p)
                .unwrap_or_default(),
            bot.component::<metadata::SleepingPos>()
                .is_ok_and(|p| p.0.is_some()),
            flag::<metadata::FallFlying>(bot),
        );
        local_body.scale = EntityAttributes::of(attributes_map, local_id).scale();
        let d = crate::session::player_dimensions(pose, local_body.scale);
        local_body.bounding_box = [d.width, d.height];
    }

    let feed_cap = max_fed_entities();
    let view_scale = entity_view_scale(bot);
    let ranges = crate::play::render_range::ranges(view_scale);
    let refs = {
        let _t = crate::diag::timed(crate::diag::Phase::Nearest);
        nearby_entities(bot, origin, feed_cap)
    };

    let mut seen: HashSet<i32> = HashSet::with_capacity(refs.len());
    let mut live_ids: HashSet<i32> = HashSet::with_capacity(refs.len());

    let _meta_timer = crate::diag::timed(crate::diag::Phase::Meta);
    let ecs = bot.ecs.read();
    let mut accepted: Vec<(azalea::ecs::world::EntityRef<'_>, i32, EntityKind, AzVec3)> =
        Vec::with_capacity(refs.len().min(feed_cap));
    let taken = crate::play::item_pickup::taken().lock().unwrap();
    for &(entity, pos, id) in refs.iter() {
        let Ok(entity_ref) = ecs.get_entity(entity) else {
            continue;
        };
        let view = EntityView(entity_ref);
        live_ids.insert(id);
        if taken.contains(&id) || entity_ref.contains::<crate::play::crystals::Hidden>() {
            continue;
        }
        if seen.len() >= feed_cap {
            continue;
        }
        let Some(kind) = view.get_component::<EntityKindComponent>().map(|k| **k) else {
            continue;
        };
        if !(is_unseen(kind) && vehicles.contains(&id))
            && !ranges.drawn(
                kind,
                pos.distance_squared_to(origin),
                || {
                    view.get_component::<metadata::BeamTarget>()
                        .is_some_and(|t| t.0.is_some())
                },
                || {
                    view.get_component::<metadata::AttachedToTarget>()
                        .is_some_and(|t| t.0.0.is_some())
                },
            )
        {
            continue;
        }
        seen.insert(id);
        accepted.push((entity_ref, id, kind, pos));
    }
    drop(taken);

    let mut meta_cache_guard = meta_cache().lock().unwrap();
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static FILED_AT: AtomicU64 = AtomicU64::new(0);
        if FILED_AT.swap(view_scale.to_bits(), Ordering::Relaxed) != view_scale.to_bits() {
            meta_cache_guard.clear();
        }
    }
    let mut meta_dirty_guard = crate::client::tracking::meta_dirty().lock().unwrap();
    let meta_cache_ref = &*meta_cache_guard;
    let dirty_ref = &*meta_dirty_guard;

    let mut pending: Vec<Pending> = par_map(&accepted, |&(entity_ref, id, kind, pos)| {
        let eref = &EntityView(entity_ref);

        let (y_rot, x_rot) = eref
            .get_component::<LookDirection>()
            .map(|l| (l.y_rot(), l.x_rot()))
            .unwrap_or((0.0, 0.0));

        if !dirty_ref.contains_key(&id)
            && let Some(c) = meta_cache_ref.get(&id).filter(|c| c.kind == kind)
        {
            let mut input = c.input.clone();
            let mut refiled = false;
            if let Some(framed) = c.framed_map {
                let (map, markers) = frame_map(framed);
                let same_markers = match (&input.shared.map_markers, &markers) {
                    (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
                    (None, None) => true,
                    _ => false,
                };
                if input.shared.item.map_id != map || !same_markers {
                    let shared = input.shared_mut();
                    shared.item.map_id = map;
                    shared.map_markers = markers;
                    refiled = true;
                }
            }
            let mut skin_wait = c.skin_wait;
            if skin_wait.is_some_and(|seen| seen != mannequin_skin::generation())
                && let Some(profile) = eref.get_component::<metadata::Profile>()
                && let Some(worn) = input.shared.avatar.as_deref().copied()
            {
                let (skin, wait) = mannequin_skin::resolve(profile, Some(worn.skin));
                skin_wait = wait;
                if skin != worn.skin {
                    input.shared_mut().avatar = Some(Box::new(Avatar { skin, ..worn }));
                }
                refiled = true;
            }
            input.simulate = true;
            input.pos =
                hanging_position(kind, [pos.x, pos.y, pos.z], input.shared.hanging_direction);
            input.y_rot = y_rot;
            input.x_rot = x_rot;
            input.head_rot = heads.get(&id).copied();
            input.velocity = velocity_map.get(&id).copied();
            input.on_ground = grounded.get(&id).copied().unwrap_or(false);
            input.is_passenger = riders.contains(&id);
            input.walk_halted = matches!(kind, EntityKind::Camel | EntityKind::CamelHusk)
                && (input.pose != Pose::Standing || input.shared.dash);
            input.head_targets = [None; 2];
            input.attach = None;
            input.attack_target = None;
            input.leash_holder = leash_map.and_then(|m| m.get(&id).copied());
            let (animal, camel_pose, glow) = seat_and_glow(eref, kind, input.is_passenger);
            input.outline = glow.outline();
            input.camel_pose = camel_pose;
            let deferred = EntityDeferred {
                variant: c.variant,
                head_target_ids: c.head_target_ids,
                sleeping_pos: c.sleeping_pos,
                block_pos: AzBlockPos::from(pos),
                eye_pos: AzBlockPos::from(pos.up(input.eye_height as f64)),
            };
            return Pending {
                id,
                kind,
                input,
                deferred,
                fresh: refiled,
                animal,
                camel_pose,
                glow,
                framed_map: c.framed_map,
                skin_wait,
            };
        }
        let living = is_living(kind);
        let pose = eref
            .get_component::<azalea::entity::Pose>()
            .map(|p| entity_pose(*p))
            .unwrap_or_default();
        let worn = equip.get(&id).cloned().unwrap_or_default();

        let mut eating = false;
        let health = if living {
            meta::<metadata::Health>(eref).unwrap_or(1.0)
        } else {
            1.0
        };
        let attributes = EntityAttributes::of(attributes_map, id);
        let max_health = |default: f32| {
            attributes
                .value(azalea_registry::builtin::Attribute::MaxHealth)
                .map_or(default, |v| v as f32)
        };
        let mut shared = crate::entities::state::ExtrasShared::default();

        if living {
            shared.is_baby = flag::<metadata::AbstractAgeableBaby>(eref)
                || flag::<metadata::ZombieBaby>(eref)
                || flag::<metadata::ZoglinBaby>(eref)
                || flag::<metadata::PiglinBaby>(eref);

            shared.powered = if kind == EntityKind::Wither {
                health <= max_health(300.0) / 2.0
            } else {
                flag::<metadata::IsPowered>(eref)
            };

            shared.size = meta::<metadata::AbstractCubeMobSize>(eref)
                .or_else(|| meta::<metadata::PhantomSize>(eref))
                .unwrap_or(1);

            shared.sheared =
                flag::<metadata::SheepSheared>(eref) || flag::<metadata::BoggedSheared>(eref);
            if kind == EntityKind::Sheep {
                shared.wool_color = meta18
                    .get(&id)
                    .copied()
                    .map(entities::feed::sheep_wool_color)
                    .unwrap_or(0);
            }

            shared.tame = flag::<metadata::Tame>(eref) || flag::<metadata::Tamed>(eref);
            shared.sitting = flag::<metadata::InSittingPose>(eref)
                || flag::<metadata::FoxSitting>(eref)
                || flag::<metadata::PandaSitting>(eref);
            shared.collar_color = meta::<metadata::WolfCollarColor>(eref)
                .or_else(|| meta::<metadata::CatCollarColor>(eref))
                .map(|c| c as u8)
                .unwrap_or(14);

            shared.variant_id = meta::<metadata::HorseTypeVariant>(eref)
                .or_else(|| meta::<metadata::LlamaVariant>(eref))
                .or_else(|| meta::<metadata::TropicalFishTypeVariant>(eref))
                .or_else(|| meta::<metadata::RabbitKind>(eref))
                .or_else(|| meta::<metadata::FoxKind>(eref))
                .or_else(|| meta::<metadata::MooshroomKind>(eref))
                .or_else(|| meta::<metadata::AxolotlVariant>(eref))
                .or_else(|| meta::<metadata::SalmonKind>(eref))
                .or_else(|| meta::<metadata::ParrotVariant>(eref))
                .unwrap_or(0);
            if kind == EntityKind::Panda {
                let main = meta::<metadata::MainGene>(eref).unwrap_or(0);
                let hidden = meta::<metadata::HiddenGene>(eref).unwrap_or(0);
                shared.variant_id = panda_variant(main, hidden);
                shared.scared =
                    shared.variant_id == 2 && crate::renderer::environment::thunder_level() > 0.9;
            }

            shared.attach_face = meta::<metadata::AttachFace>(eref)
                .map(entities::Direction::from)
                .unwrap_or(entities::Direction::Down);
            shared.color = meta::<metadata::ShulkerColor>(eref).unwrap_or(16);
        }
        let peek_target = if living {
            f32::from(meta::<metadata::Peek>(eref).unwrap_or(0) as i8) * 0.01
        } else {
            0.0
        };

        let open_mouth = living
            && eref
                .get_component::<metadata::AbstractHorseStanding>()
                .is_some()
            && meta18
                .get(&id)
                .copied()
                .is_some_and(entities::feed::horse_open_mouth);

        let lying = living && flag::<metadata::IsLying>(eref);
        let relax_state_one = living && flag::<metadata::RelaxStateOne>(eref);

        if !is_bare_object(kind) {
            let dropped = meta::<metadata::ItemItem>(eref);
            (shared.item_label, shared.item_count) = match (&dropped, kind) {
                (Some(stack), azalea_registry::builtin::EntityKind::Item) => item_label(stack),
                _ => (std::sync::Arc::default(), 0),
            };
            shared.item = dropped
                .or_else(|| meta::<metadata::ItemFrameItem>(eref))
                .or_else(|| meta::<metadata::ItemDisplayItemStack>(eref))
                .or_else(|| meta::<metadata::FireworksItem>(eref))
                .or_else(|| meta::<metadata::AbstractThrownItemProjectileItemStack>(eref))
                .or_else(|| meta::<metadata::EyeOfEnderItemStack>(eref))
                .or_else(|| meta::<metadata::FireballItemStack>(eref))
                .or_else(|| meta::<metadata::SmallFireballItemStack>(eref))
                .or_else(|| meta::<metadata::OminousItemSpawnerItem>(eref))
                .map(|stack| held_item(&stack))
                .unwrap_or_default();
            shared.item_rotation = meta::<metadata::Rotation>(eref).unwrap_or(0);
        }

        let spawn_data = add_entity_data_map.get(&id).copied();
        let spawned_direction = || {
            spawn_data
                .and_then(|data| u8::try_from(data).ok())
                .filter(|&data| data < 6)
                .map(entities::Direction::from_index)
                .unwrap_or(entities::Direction::South)
        };
        match kind {
            EntityKind::ItemFrame | EntityKind::GlowItemFrame => {
                shared.hanging_direction = match meta::<metadata::ItemFrameDirection>(eref)
                    .map(entities::Direction::from)
                {
                    Some(dir) if dir != entities::Direction::South => dir,
                    _ => spawned_direction(),
                };
            }
            EntityKind::Painting => shared.hanging_direction = spawned_direction(),
            EntityKind::FishingBobber => shared.hook_owner = spawn_data,
            EntityKind::ExperienceOrb => {
                shared.xp_value = meta::<metadata::Value>(eref).unwrap_or(0);
            }
            EntityKind::Cushion => {
                shared.color = meta::<metadata::CushionColor>(eref).map_or(0, |c| c as u8);
            }
            _ => {}
        }

        let framed_map = if is_item_frame(kind) {
            shared.item.map_id
        } else {
            None
        };
        if let Some(map) = shared.item.map_id
            && !has_map(map)
        {
            shared.item.map_id = None;
        }
        if let Some(framed) = framed_map {
            shared.map_markers = frame_map(framed).1;
        }

        if living {
            if let Some(data) = meta::<metadata::VillagerVillagerData>(eref)
                .or_else(|| meta::<metadata::ZombieVillagerVillagerData>(eref))
            {
                shared.villager_kind = Some(data.kind.to_str());
                shared.villager_profession = Some(data.profession.to_str());
                shared.villager_level = data.level;
            }

            shared.interested =
                flag::<metadata::WolfInterested>(eref) || flag::<metadata::FoxInterested>(eref);
            shared.anger_ticks = meta::<metadata::WolfAngerEndTime>(eref)
                .or_else(|| meta::<metadata::BeeAngerEndTime>(eref))
                .filter(|end| *end > 0)
                .map(|end| (end - now).clamp(0, i32::MAX as i64) as i32)
                .unwrap_or(0);
        }

        if living {
            shared.crouching = pose == Pose::Crouching || flag::<metadata::FoxCrouching>(eref);
            shared.sleeping = flag::<metadata::Sleeping>(eref);
            shared.pouncing = flag::<metadata::Pouncing>(eref);
            shared.faceplanted = flag::<metadata::Faceplanted>(eref);

            shared.on_back = flag::<metadata::OnBack>(eref);
            shared.panda_rolling = flag::<metadata::PandaRolling>(eref);
            shared.bee_rolling = flag::<metadata::BeeRolling>(eref);
            shared.unhappy_counter = meta::<metadata::PandaUnhappyCounter>(eref)
                .or_else(|| meta::<metadata::AbstractVillagerUnhappyCounter>(eref))
                .unwrap_or(0);

            shared.left_horn = meta::<metadata::HasLeftHorn>(eref).unwrap_or(true);
            shared.right_horn = meta::<metadata::HasRightHorn>(eref).unwrap_or(true);

            shared.standing = flag::<metadata::PolarBearStanding>(eref);
            shared.anger_level = meta::<metadata::ClientAngerLevel>(eref).unwrap_or(0);

            shared.has_pumpkin = meta::<metadata::HasPumpkin>(eref).unwrap_or(true);

            shared.charged = if kind == EntityKind::Ghast {
                flag::<metadata::IsCharging>(eref)
            } else {
                flag::<metadata::Charged>(eref)
            };
            shared.moving = flag::<metadata::Moving>(eref);
            shared.attack_target = meta::<metadata::AttackTarget>(eref).unwrap_or(0);

            shared.resting = flag::<metadata::Resting>(eref);
            shared.dancing = flag::<metadata::Dancing>(eref) || flag::<metadata::IsDancing>(eref);
        }

        shared.saddled = worn.saddle.is_some();
        let ridden = vehicles.contains(&id);
        shared.ridden = ridden;
        shared.passenger = riders.contains(&id);
        if living {
            shared.has_chest = flag::<metadata::Chest>(eref);
            eating = flag::<metadata::Eating>(eref)
                || meta::<metadata::EatCounter>(eref).is_some_and(|c| c > 0);
            shared.rearing = flag::<metadata::AbstractHorseStanding>(eref);
            shared.dash =
                flag::<metadata::CamelDash>(eref) || flag::<metadata::AbstractNautilusDash>(eref);

            shared.sniffer_state = meta::<metadata::SnifferState>(eref)
                .map(|s| {
                    use azalea::entity::SnifferStateKind as S;
                    match s {
                        S::Idling => 0,
                        S::FeelingHappy => 1,
                        S::Scenting => 2,
                        S::Sniffing => 3,
                        S::Searching => 4,
                        S::Digging => 5,
                        S::Rising => 6,
                    }
                })
                .unwrap_or(0);
            shared.armadillo_state = meta::<metadata::ArmadilloState>(eref)
                .map(|s| {
                    use azalea::entity::ArmadilloStateKind as S;
                    match s {
                        S::Idle => 0,
                        S::Rolling => 1,
                        S::Scared => 2,
                        S::Unrolling => 3,
                    }
                })
                .unwrap_or(0);
            shared.copper_golem_state = meta::<metadata::CopperGolemState>(eref)
                .map(|s| {
                    use azalea::entity::CopperGolemStateKind as S;
                    match s {
                        S::Idle => 0,
                        S::GettingItem => 1,
                        S::GettingNoItem => 2,
                        S::DroppingItem => 3,
                        S::DroppingNoItem => 4,
                    }
                })
                .unwrap_or(0);
            shared.weather_state = meta::<metadata::WeatherState>(eref)
                .map(|s| {
                    use azalea::entity::WeatheringCopperStateKind as S;
                    match s {
                        S::Unaffected => 0,
                        S::Exposed => 1,
                        S::Weathered => 2,
                        S::Oxidized => 3,
                    }
                })
                .unwrap_or(0);
            shared.has_egg = flag::<metadata::HasEgg>(eref);
            shared.laying_egg = flag::<metadata::LayingEgg>(eref);
            shared.tearing_down = flag::<metadata::IsTearingDown>(eref);
            shared.active = flag::<metadata::IsActive>(eref);

            shared.puff_state = meta::<metadata::PuffState>(eref).unwrap_or(0);

            shared.carried_block = meta::<metadata::CarryState>(eref).and_then(block_state_id);
            shared.creepy = flag::<metadata::Creepy>(eref);

            shared.spell = meta::<metadata::SpellCasting>(eref).unwrap_or(0);
            shared.charging_crossbow = flag::<metadata::PillagerIsChargingCrossbow>(eref)
                || flag::<metadata::PiglinIsChargingCrossbow>(eref);
            shared.celebrating = flag::<metadata::IsCelebrating>(eref);

            shared.dragon_phase = meta::<metadata::Phase>(eref).unwrap_or(0);
        }

        let mut paddling_left = false;
        let mut paddling_right = false;
        if instance_of::<metadata::AbstractVehicle>(eref) {
            paddling_left = flag::<metadata::PaddleLeft>(eref);
            paddling_right = flag::<metadata::PaddleRight>(eref);
            shared.bubble_time = meta::<metadata::BubbleTime>(eref).unwrap_or(0) as f32;
            shared.hurt_time = meta::<metadata::Hurt>(eref).unwrap_or(0) as f32;
            shared.hurt_dir = meta::<metadata::Hurtdir>(eref).unwrap_or(1) as f32;
            shared.damage = meta::<metadata::Damage>(eref).unwrap_or(0.0);
            shared.display_block = meta::<metadata::CustomDisplayBlock>(eref)
                .and_then(block_state_id)
                .or_else(|| default_display_block(kind, flag::<metadata::Fuel>(eref)));
            shared.display_offset = meta::<metadata::DisplayOffset>(eref).unwrap_or(0);
        }

        shared.block_state = meta::<metadata::TntBlockState>(eref)
            .and_then(block_state_id)
            .or_else(|| {
                (kind == EntityKind::FallingBlock)
                    .then(|| add_entity_data_map.get(&id).copied())
                    .flatten()
                    .and_then(|data| azalea::block::BlockState::try_from(data).ok())
                    .and_then(block_state_id)
            })
            .or_else(|| {
                (kind == EntityKind::SulfurCube)
                    .then_some(worn.body_block)
                    .flatten()
            })
            .or_else(|| {
                (kind == EntityKind::CopperGolem)
                    .then_some(worn.saddle_block)
                    .flatten()
            });
        shared.fuse = meta::<metadata::Fuse>(eref).unwrap_or(0);

        if instance_of::<metadata::AbstractArrow>(eref) {
            shared.in_ground = flag::<metadata::InGround>(eref);
            shared.arrow_tipped = meta::<metadata::EffectColor>(eref).is_some_and(|c| c > 0);
        }

        if instance_of::<metadata::ArmorStand>(eref) {
            shared.small = flag::<metadata::Small>(eref);
            shared.show_arms = flag::<metadata::ShowArms>(eref);
            shared.show_base_plate = meta::<metadata::ShowBasePlate>(eref).unwrap_or(true);
            let stand_pose = |rot: Option<azalea::entity::Rotations>| {
                rot.map(|r| [r.x.to_radians(), r.y.to_radians(), r.z.to_radians()])
                    .unwrap_or([0.0; 3])
            };
            shared.stand_pose = [
                stand_pose(meta::<metadata::HeadPose>(eref)),
                stand_pose(meta::<metadata::BodyPose>(eref)),
                stand_pose(meta::<metadata::LeftArmPose>(eref)),
                stand_pose(meta::<metadata::RightArmPose>(eref)),
                stand_pose(meta::<metadata::LeftLegPose>(eref)),
                stand_pose(meta::<metadata::RightLegPose>(eref)),
            ];
        }

        shared.main_hand = worn.main_hand;
        shared.off_hand = worn.off_hand;
        shared.head = worn.head;
        shared.armor_look = worn.armor_look;
        shared.armor_foil = worn.armor_foil;
        shared.armor_trim = worn.armor_trim;
        shared.body_armor = worn.body_armor;
        shared.body_look = worn.body_look;
        let mut skin_wait = None;
        if kind == EntityKind::Mannequin {
            let worn = meta_cache_ref
                .get(&id)
                .filter(|c| c.kind == kind)
                .and_then(|c| c.input.shared.avatar.as_deref())
                .map(|avatar| avatar.skin);
            let mut avatar = Avatar {
                skin: worn.unwrap_or(AvatarSkin::DEFAULT),
                parts: meta::<metadata::PlayerModeCustomisation>(eref).unwrap_or(Avatar::ALL_PARTS),
                arrows: meta::<metadata::ArrowCount>(eref).unwrap_or(0).max(0) as u32,
                stingers: meta::<metadata::StingerCount>(eref).unwrap_or(0).max(0) as u32,
            };
            if let Some(profile) = eref.get_component::<metadata::Profile>() {
                (avatar.skin, skin_wait) = mannequin_skin::resolve(profile, worn);
            }
            shared.avatar = Some(Box::new(avatar));
            shared.left_handed = meta::<metadata::PlayerMainHand>(eref)
                .is_some_and(|arm| matches!(arm, azalea::entity::HumanoidArm::Left));
        } else if living {
            shared.left_handed = flag::<metadata::LeftHanded>(eref);
        }
        if kind == EntityKind::SulfurCube
            && let Some(id) = shared.body_armor.filter(|id| entities::is_skull(id))
        {
            shared.head = crate::renderer::anim::HeldItem {
                id,
                count: 1,
                ..Default::default()
            };
            shared.block_state = None;
        }
        if matches!(kind, EntityKind::Piglin | EntityKind::PiglinBrute) {
            shared.holding_tool = is_tool(shared.main_hand.id);
        }

        let custom_name = meta::<metadata::CustomName>(eref).flatten();
        shared.name_spans = custom_name
            .as_ref()
            .map(|text| crate::client::chat_text::to_spans(text).into())
            .unwrap_or_default();
        shared.name = custom_name.map(|text| text.to_string());
        shared.name_visible = flag::<metadata::CustomNameVisible>(eref);

        shared.sprinting = flag::<metadata::Sprinting>(eref);
        if living {
            shared.sneezing = flag::<metadata::Sneezing>(eref);
            shared.sneeze_time = meta::<metadata::SneezeCounter>(eref).unwrap_or(0);
            shared.suffocating = flag::<metadata::Suffocating>(eref);
            shared.can_move = meta::<metadata::CanMove>(eref).unwrap_or(true);
        }

        if matches!(kind, EntityKind::Wolf) {
            shared.tail_angle = if shared.anger_ticks > 0 {
                1.539_380_4
            } else if shared.tame {
                let max = max_health(40.0);
                let damaged = (max - health) / max;
                (0.55 - damaged * 0.4) * std::f32::consts::PI
            } else {
                0.628_318_55
            };
        }

        if living {
            shared.has_stinger = !flag::<metadata::HasStung>(eref);
            shared.has_nectar = flag::<metadata::HasNectar>(eref);
        }

        shared.fall_flying = flag::<metadata::FallFlying>(eref);
        if living {
            shared.using_item = flag::<metadata::AbstractLivingUsingItem>(eref);
            shared.use_offhand = flag::<metadata::AbstractLivingUsingOffhand>(eref);
            let use_item = match (shared.using_item, shared.use_offhand) {
                (false, _) => None,
                (true, true) => Some(&shared.off_hand),
                (true, false) => Some(&shared.main_hand),
            };
            shared.max_crossbow_charge = crate::items::kinetic::crossbow_charge_ticks(
                use_item.map_or(0, |item| item.quick_charge),
            );
            shared.aggressive = flag::<metadata::Aggressive>(eref);
            shared.charging = meta::<metadata::VexFlags>(eref).is_some_and(|f| f & 0x01 != 0);
        }

        if living {
            shared.invulnerable_ticks = meta::<metadata::Inv>(eref).unwrap_or(0) as f32;
        }
        let head_target_ids = if living {
            [
                meta::<metadata::TargetB>(eref).unwrap_or(0),
                meta::<metadata::TargetC>(eref).unwrap_or(0),
            ]
        } else {
            [0, 0]
        };

        if kind == EntityKind::IronGolem {
            let fraction = health / max_health(100.0);
            shared.crackiness = match fraction {
                f if f < 0.25 => 3,
                f if f < 0.5 => 2,
                f if f < 0.75 => 1,
                _ => 0,
            };
        }

        if kind == EntityKind::WitherSkull {
            shared.skull_dangerous = flag::<metadata::Dangerous>(eref);
        }
        if kind == EntityKind::FireworkRocket {
            shared.shot_at_angle = flag::<metadata::ShotAtAngle>(eref);
        }
        if kind == EntityKind::Trident {
            shared.trident_foil = flag::<metadata::Foil>(eref);
        }
        if kind == EntityKind::EndCrystal {
            shared.shows_bottom = meta::<metadata::ShowBottom>(eref).unwrap_or(true);
            shared.beam_target = meta::<metadata::BeamTarget>(eref)
                .flatten()
                .map(|p| [p.x, p.y, p.z]);
        }
        if instance_of::<metadata::AbstractDisplay>(eref) {
            shared.brightness_override = meta::<metadata::BrightnessOverride>(eref).unwrap_or(-1);
            if let Some(block) =
                meta::<metadata::BlockDisplayBlockState>(eref).and_then(block_state_id)
            {
                shared.display_block = Some(block);
            }
            let quat = |q: azalea::entity::Quaternion| [q.x, q.y, q.z, q.w];
            let vec3 = |v: azalea_core::position::Vec3f32| [v.x, v.y, v.z];
            let d = crate::entities::state::Display::default();
            let mut display = crate::entities::state::Display {
                billboard: crate::entities::state::Billboard::from_id(
                    meta::<metadata::BillboardRenderConstraints>(eref).unwrap_or(0),
                ),
                translation: meta::<metadata::Translation>(eref)
                    .map(vec3)
                    .unwrap_or(d.translation),
                scale: meta::<metadata::Scale>(eref).map(vec3).unwrap_or(d.scale),
                left_rotation: meta::<metadata::LeftRotation>(eref)
                    .map(quat)
                    .unwrap_or(d.left_rotation),
                right_rotation: meta::<metadata::RightRotation>(eref)
                    .map(quat)
                    .unwrap_or(d.right_rotation),
                view_range: meta::<metadata::ViewRange>(eref).unwrap_or(d.view_range)
                    * view_scale as f32,
                width: meta::<metadata::AbstractDisplayWidth>(eref).unwrap_or(d.width),
                height: meta::<metadata::AbstractDisplayHeight>(eref).unwrap_or(d.height),
                ..d
            };
            if instance_of::<metadata::TextDisplay>(eref) {
                display.text = meta::<metadata::Text>(eref)
                    .map(|text| crate::client::chat_text::to_spans(&text))
                    .unwrap_or_default();
                display.line_width = meta::<metadata::LineWidth>(eref)
                    .map(|w| w as f32)
                    .unwrap_or(display.line_width);
                display.background = meta::<metadata::BackgroundColor>(eref)
                    .map(|c| c as u32)
                    .unwrap_or(display.background);
                display.opacity = meta::<metadata::TextOpacity>(eref).unwrap_or(display.opacity);
                display.flags = meta::<metadata::StyleFlags>(eref).unwrap_or(display.flags);
            }
            if instance_of::<metadata::ItemDisplay>(eref) {
                use crate::items::model::DisplayContext;
                display.item_context = meta::<metadata::ItemDisplayItemDisplay>(eref)
                    .and_then(|id| DisplayContext::ALL.get(usize::from(id).checked_sub(1)?))
                    .map_or("none", |ctx| ctx.name());
            }
            shared.display = Some(Box::new(display));
        }
        if living {
            shared.dark_ticks_remaining = meta::<metadata::DarkTicksRemaining>(eref).unwrap_or(0);
        }

        let dimensions = eref
            .get_component::<EntityDimensions>()
            .map(|d| (d.width, d.height, d.eye_height))
            .unwrap_or_else(|| {
                let d = EntityDimensions::from(kind);
                (d.width, d.height, d.eye_height)
            });
        let scale = attributes.scale();

        let now_pos = hanging_position(kind, [pos.x, pos.y, pos.z], shared.hanging_direction);
        let halted = matches!(kind, EntityKind::Camel | EntityKind::CamelHusk)
            && (pose != Pose::Standing || shared.dash);

        let is_auto_spin_attack = living && flag::<metadata::AutoSpinAttack>(eref);
        let swell_dir = if living {
            meta::<metadata::SwellDir>(eref).unwrap_or(-1)
        } else {
            -1
        };
        let ignited = living && flag::<metadata::IsIgnited>(eref);
        let max_fuse = meta::<metadata::MaxFuse>(eref).unwrap_or(-1);
        let playing_dead = living && flag::<metadata::PlayingDead>(eref);
        let no_ai = matches!(
            kind,
            EntityKind::Rabbit
                | EntityKind::CopperGolem
                | EntityKind::EnderDragon
                | EntityKind::Piglin
                | EntityKind::PiglinBrute
                | EntityKind::Hoglin
        ) && flag::<metadata::NoAi>(eref);

        let frozen =
            meta::<metadata::TicksFrozen>(eref).is_some_and(|t| t >= TICKS_REQUIRED_TO_FREEZE);
        let zombifies = |immune: bool| {
            !immune
                && !no_ai
                && crate::renderer::dimension::current()
                    != crate::renderer::dimension::Dimension::Nether
        };
        let is_shaking = match kind {
            EntityKind::Skeleton => flag::<metadata::StrayConversion>(eref),
            EntityKind::Zombie | EntityKind::Husk | EntityKind::Drowned => {
                frozen || flag::<metadata::DrownedConversion>(eref)
            }
            EntityKind::ZombieVillager => frozen || flag::<metadata::Converting>(eref),
            EntityKind::Piglin | EntityKind::PiglinBrute => {
                frozen || zombifies(flag::<metadata::AbstractPiglinImmuneToZombification>(eref))
            }
            EntityKind::Hoglin => {
                frozen || zombifies(flag::<metadata::HoglinImmuneToZombification>(eref))
            }
            EntityKind::Strider => frozen || shared.suffocating,
            _ => frozen,
        };

        let (animal, camel_pose, glow) = seat_and_glow(eref, kind, riders.contains(&id));
        let input = TickInput {
            simulate: true,
            pos: now_pos,
            y_rot,
            head_rot: heads.get(&id).copied(),
            x_rot,
            is_living: eref.get_component::<metadata::Health>().is_some(),
            pose,
            dead: health <= 0.0,
            is_in_water: false,
            is_in_lava: false,
            velocity: velocity_map.get(&id).copied(),
            is_shaking,
            is_auto_spin_attack,
            is_invisible: flag::<metadata::Invisible>(eref),
            display_fire: flag::<metadata::OnFire>(eref),
            scale,
            bounding_box_width: dimensions.0,
            bounding_box_height: dimensions.1,
            eye_height: dimensions.2,
            bed_orientation: None,
            walk_factor: walk_factor(kind),
            walk_halted: halted,
            is_passenger: riders.contains(&id),
            swell_dir,
            ignited,
            max_fuse,
            peek_target,
            paddling_left,
            paddling_right,
            lying,
            relax_state_one,
            on_ground: grounded.get(&id).copied().unwrap_or(false),
            playing_dead,
            open_mouth,
            head_targets: [None; 2],
            attached_to: if kind == EntityKind::FireworkRocket {
                eref.get_component::<metadata::AttachedToTarget>()
                    .and_then(|t| t.0.0)
            } else {
                None
            },
            attach: None,
            attack_target: None,
            shared: std::sync::Arc::new(shared),
            eating,
            driven: false,
            leash_holder: leash_map.and_then(|m| m.get(&id).copied()),
            outline: glow.outline(),
            camel_pose,
            no_ai,
            dragon_egg_y: None,
            crystals: None,
        };

        let deferred = EntityDeferred {
            head_target_ids,
            variant: if living {
                variant_key::<metadata::WolfVariant>(eref)
                    .or_else(|| variant_key::<metadata::CatVariant>(eref))
                    .or_else(|| variant_key::<metadata::CowVariant>(eref))
                    .or_else(|| variant_key::<metadata::PigVariant>(eref))
                    .or_else(|| variant_key::<metadata::ChickenVariant>(eref))
                    .or_else(|| variant_key::<metadata::FrogVariant>(eref))
                    .or_else(|| painting_variant_key(eref))
                    .or_else(|| variant_key::<metadata::ZombieNautilusVariant>(eref))
            } else {
                painting_variant_key(eref)
            },
            sleeping_pos: if living {
                meta::<metadata::SleepingPos>(eref).flatten()
            } else {
                None
            },
            block_pos: AzBlockPos::from(pos),
            eye_pos: AzBlockPos::from(pos.up(dimensions.2 as f64)),
        };
        Pending {
            id,
            kind,
            input,
            deferred,
            fresh: true,
            animal,
            camel_pose,
            glow,
            framed_map,
            skin_wait,
        }
    });
    drop(ecs);
    drop(_meta_timer);
    drop(heads_guard);
    drop(equip_guard);
    drop(meta18_guard);
    drop(grounded_guard);
    drop(add_entity_data_guard);
    drop(velocity_guard);
    drop(attributes_guard);
    drop(leash_guard);
    team_outlines(&mut pending);

    let cap = max_simulated_entities();
    if pending.len() > cap {
        let eye = origin;
        let key = |e: &Pending| {
            let p = e.input.pos;
            let (dx, dy, dz) = (p[0] - eye.x, p[1] - eye.y, p[2] - eye.z);
            (((dx * dx + dy * dy + dz * dz).sqrt() * 0.5) as i32, e.id)
        };
        pending.select_nth_unstable_by_key(cap, key);
        for entry in pending[cap..].iter_mut() {
            entry.input.simulate = false;
        }
    }

    if pending
        .iter()
        .any(|p| p.deferred.head_target_ids != [0, 0] || p.input.shared.attack_target != 0)
    {
        use azalea::ecs::query::With;
        use entities::state::TargetBody;
        let mut bodies: HashMap<i32, TargetBody> = HashMap::with_capacity(pending.len());
        for Pending { id, input, .. } in &pending {
            bodies.insert(
                *id,
                TargetBody {
                    feet: input.pos,
                    height: input.bounding_box_height,
                    eye_height: input.eye_height,
                },
            );
        }
        let players = bot
            .nearest_entities::<With<metadata::Player>>()
            .unwrap_or_default();
        let attributes = crate::client::tracking::attributes().lock().unwrap();
        for eref in players.iter() {
            let Some(pos) = eref.get_component::<Position>().map(|p| **p) else {
                continue;
            };
            let Some(pid) = eref.get_component::<MinecraftEntityId>().map(|i| i.0) else {
                continue;
            };
            let pose = eref
                .get_component::<azalea::entity::Pose>()
                .map(|p| *p)
                .unwrap_or_default();
            let scale = EntityAttributes::of(&attributes, pid).scale();
            let dimensions = crate::session::player_dimensions(pose, scale);
            bodies.insert(
                pid,
                TargetBody {
                    feet: [pos.x, pos.y, pos.z],
                    height: dimensions.height,
                    eye_height: dimensions.eye_height,
                },
            );
        }
        drop(attributes);
        for Pending {
            input,
            deferred: extra,
            ..
        } in &mut pending
        {
            for i in 0..2 {
                let target = extra.head_target_ids[i];
                input.head_targets[i] = (target != 0)
                    .then(|| bodies.get(&target).map(TargetBody::eye))
                    .flatten();
            }
            let target = input.shared.attack_target;
            input.attack_target = (target != 0)
                .then(|| bodies.get(&target).copied())
                .flatten();
        }
    }

    if pending.iter().any(|p| p.input.attached_to.is_some()) {
        resolve_attachments(bot, &mut pending);
    }

    if pending.iter().any(|p| p.kind == EntityKind::EnderDragon) {
        let crystals: std::sync::Arc<[entities::feed::CrystalBody]> = pending
            .iter()
            .filter(|p| p.kind == EntityKind::EndCrystal)
            .map(|p| entities::feed::CrystalBody {
                id: p.id,
                pos: p.input.pos,
                width: p.input.bounding_box_width,
                height: p.input.bounding_box_height,
            })
            .collect();
        for p in pending
            .iter_mut()
            .filter(|p| p.kind == EntityKind::EnderDragon)
        {
            p.input.crystals = Some(crystals.clone());
        }
    }

    let _world_timer = crate::diag::timed(crate::diag::Phase::World);
    {
        let world = bot.world().ok();
        let guard = world.as_ref().map(|w| w.read());
        let level = guard.as_deref();
        let registries = level.map(|g| &g.registries);
        par_for_each_mut(&mut pending, |entry| {
            let Pending {
                kind,
                input,
                deferred: extra,
                fresh,
                ..
            } = entry;
            if entities::feed::is_display(*kind) {
                return;
            }
            use azalea::block::fluid_state::FluidKind;
            use azalea::entity::dimensions::EntityDimensions;
            let bed = extra
                .sleeping_pos
                .and_then(|pos| level.and_then(|g| g.get_block_state(pos)))
                .and_then(bed_orientation);
            let feet = level
                .and_then(|g| g.get_fluid_state(extra.block_pos))
                .map(|f| f.kind);
            let eyes = level
                .and_then(|g| g.get_fluid_state(extra.eye_pos))
                .map(|f| f.kind);
            let variant = (*fresh || (input.shared.variant.is_none() && extra.variant.is_some()))
                .then(|| resolve_variant(registries, extra.variant));

            input.bed_orientation = bed;
            if bed.is_some() {
                input.eye_height = EntityDimensions::from(*kind).eye_height * input.scale;
            }
            input.is_in_water = matches!(feet, Some(FluidKind::Water));
            input.is_in_lava = matches!(feet, Some(FluidKind::Lava));
            if *kind == EntityKind::EnderDragon {
                input.dragon_egg_y = level.and_then(|g| {
                    crate::util::particles::column_height(
                        g,
                        [0, 0, 0],
                        azalea_core::heightmap_kind::HeightmapKind::MotionBlockingNoLeaves,
                    )
                });
            }
            let on_land = !matches!(feet, Some(FluidKind::Water));
            let under_water = match (crate::play::riding::Hull::of(*kind), level) {
                (Some(_), Some(g)) => {
                    let [x, y, z] = input.pos;
                    let hull = EntityDimensions::from(*kind)
                        .make_bounding_box(azalea_core::position::Vec3::new(x, y, z));
                    crate::play::riding::hull_under_water(g, &hull)
                }
                _ => matches!(eyes, Some(FluidKind::Water)),
            };
            let variant_moved = variant.as_ref().is_some_and(|v| *v != input.shared.variant);
            if variant_moved
                || input.shared.on_land != on_land
                || input.shared.under_water != under_water
            {
                let shared = input.shared_mut();
                if let Some(variant) = variant {
                    shared.variant = variant;
                }
                shared.on_land = on_land;
                shared.under_water = under_water;
            }
        });
    }

    let first_seen: Vec<i32> = pending
        .iter()
        .filter(|p| p.fresh && !meta_cache_ref.contains_key(&p.id))
        .map(|p| p.id)
        .collect();

    for Pending {
        id,
        kind,
        input,
        deferred: extra,
        fresh,
        framed_map,
        skin_wait,
        ..
    } in &pending
    {
        if *fresh {
            if input.shared.anger_ticks == 0 {
                meta_cache_guard.insert(
                    *id,
                    MetaCache {
                        kind: *kind,
                        input: input.clone(),
                        variant: extra.variant,
                        head_target_ids: extra.head_target_ids,
                        sleeping_pos: extra.sleeping_pos,
                        framed_map: *framed_map,
                        skin_wait: *skin_wait,
                    },
                );
            } else {
                meta_cache_guard.remove(id);
            }
            if let Some(n) = meta_dirty_guard.get_mut(id) {
                *n -= 1;
                if *n == 0 {
                    meta_dirty_guard.remove(id);
                }
            }
        }
    }
    for id in first_seen {
        meta_dirty_guard.entry(id).or_insert(1);
    }
    drop(meta_cache_guard);
    drop(meta_dirty_guard);

    let uncontrolled: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter(|(_, p)| p.input.paddling_left || p.input.paddling_right)
        .filter(|(_, p)| {
            let first = mounts
                .iter()
                .find(|(_, m)| m.vehicle == p.id && m.index == 0)
                .map(|(rider, _)| *rider);
            first.is_none_or(|rider| {
                pending
                    .iter()
                    .find(|q| q.id == rider)
                    .is_some_and(|q| !q.input.is_living)
            })
        })
        .map(|(i, _)| i)
        .collect();
    for i in uncontrolled {
        pending[i].input.paddling_left = false;
        pending[i].input.paddling_right = false;
    }

    if let Some(d) = driven
        && let Some(p) = pending.iter_mut().find(|p| p.id == d.id)
    {
        p.input.driven = true;
        p.input.pos = [d.pos.x, d.pos.y, d.pos.z];
        p.input.y_rot = d.y_rot;
        p.input.x_rot = d.x_rot;
        if let Some([left, right]) = d.paddles {
            p.input.paddling_left = left;
            p.input.paddling_right = right;
        }
    }

    drop(_world_timer);
    let _anim_timer = crate::diag::timed(crate::diag::Phase::Anim);
    let world = bot.world().ok();
    let guard = world.as_ref().map(|w| w.read());
    let chunk_level = guard.as_ref().map(|g| ChunkLevel { world: g });
    let level: &(dyn entities::physics::Level + Sync) = match &chunk_level {
        Some(level) => level,
        None => &entities::physics::Void,
    };
    if world_tick.runs() {
        crate::client::tracking::tick_display_clock();
    }
    let display_clock = crate::client::tracking::display_clock();
    let mut displays = pending
        .iter()
        .any(|p| entities::feed::is_display(p.kind))
        .then(|| {
            (
                crate::client::tracking::movers().lock().unwrap(),
                crate::client::tracking::displays().lock().unwrap(),
            )
        });
    let mut anims = entity_anims().lock().unwrap();
    let mut ticked: Vec<i32> = Vec::with_capacity(pending.len());
    let _tick_timer = crate::diag::timed(crate::diag::Phase::Tick);

    let mut at: HashMap<i32, u32> = HashMap::with_capacity(pending.len());
    for (i, entry) in pending.iter().enumerate() {
        let (id, kind) = (entry.id, entry.kind);
        let anim = anims.entry(id).or_insert_with(|| EntityAnim::new(id, kind));
        if anim.kind != kind {
            *anim = EntityAnim::new(id, kind);
        }
        if new_carts {
            anim.set_cart_lerp(cart_views.get(&id));
        }
        if let Some((movers, displays)) = displays.as_mut()
            && entities::feed::is_display(kind)
        {
            if !anim.is_started() {
                match movers.get(&id).and_then(|mover| mover.walk.as_ref()) {
                    Some(walk) => {
                        let (handler, now, old) = walk.state();
                        anim.start_display(handler, now, old);
                    }
                    None => {
                        let length = displays
                            .get(&id)
                            .map_or(0, |display| display.pos_rot_duration());
                        let handler = crate::util::interp::Interpolation::linear(length);
                        let at = (entry.input.pos, entry.input.y_rot, entry.input.x_rot);
                        anim.start_display(&handler, at, at);
                    }
                }
            }
            if let Some(display) = displays.get_mut(&id) {
                if world_tick.entity_ticks(id) {
                    display.tick(display_clock);
                }
                anim.set_display(display.anim());
            }
        }
        ticked.push(id);
        at.insert(id, i as u32);
    }
    drop(displays);

    let mut work: Vec<(&mut EntityAnim, &TickInput, bool)> = Vec::with_capacity(ticked.len());
    for (id, anim) in anims.iter_mut() {
        if let Some(&i) = at.get(id) {
            anim.set_frozen(world_tick.entity_frozen(*id));
            work.push((
                anim,
                &pending[i as usize].input,
                world_tick.entity_ticks(*id),
            ));
        }
    }
    par_for_each_mut(&mut work, |(anim, input, ticks)| {
        if *ticks {
            anim.tick_in(input, level);
        } else {
            anim.tick_frozen(input, level);
        }
    });
    drop(work);

    drop(_tick_timer);
    let _snap_timer = crate::diag::timed(crate::diag::Phase::Snapshot);
    let mut seated = Vec::new();
    let pairs: HashMap<i32, (f32, f32)> = if mounts.is_empty() {
        HashMap::new()
    } else {
        let mut player_anims = anim_states().lock().unwrap();
        seated = seat_riders(
            &mounts,
            &pending,
            &at,
            &mut anims,
            &mut player_anims,
            players,
            (local_id, local_body),
            world_tick,
        );
        mounts
            .iter()
            .filter_map(|(rider, &Mount { vehicle, .. })| {
                let vehicle = &vehicle;
                let pair = anims
                    .get(vehicle)
                    .filter(|anim| anim.is_living())
                    .map(|anim| anim.body_rot_pair())
                    .or_else(|| {
                        player_anims
                            .get(&player_anim_key(*vehicle))
                            .map(|anim| anim.body_yaw_pair())
                    })?;
                Some((*rider, pair))
            })
            .collect()
    };
    for id in &ticked {
        if let Some(anim) = anims.get_mut(id) {
            let pair = pairs.get(id).copied().filter(|_| anim.is_living());
            anim.set_vehicle_body_rot(pair);
        }
    }
    let camera_anim = camera.and_then(|id| anims.get(&id)).cloned();
    let hidden = camera.filter(|_| hide_camera);
    let live: Vec<&EntityAnim> = ticked
        .iter()
        .filter(|id| Some(**id) != hidden)
        .filter_map(|id| anims.get(id))
        .filter(|anim| !is_unseen(anim.kind))
        .collect();
    let out = publish_snapshot(&live);

    drop(_snap_timer);
    drop(_anim_timer);
    let _evict_timer = crate::diag::timed(crate::diag::Phase::Evict);
    anims.retain(|id, _| seen.contains(id));
    drop(anims);
    drop(chunk_level);
    drop(guard);
    drop(world);
    write_back_seats(bot, &seated);
    let only_live = |id: &i32| live_ids.contains(id);
    let live = |id: &i32| live_ids.contains(id) || seen_players.contains(id);
    evict(meta_index_18(), only_live);
    evict(add_entity_data(), only_live);
    evict(crate::client::tracking::displays(), only_live);
    meta_cache().lock().unwrap().retain(|id, _| only_live(id));
    evict(crate::client::tracking::meta_dirty(), only_live);
    evict(velocities(), only_live);
    evict(crate::client::tracking::cart_lerps(), only_live);
    crate::play::item_pickup::taken()
        .lock()
        .unwrap()
        .retain(only_live);
    evict(crate::client::tracking::leashes(), only_live);
    let local = crate::client::tracking::local_entity_id();
    evict(crate::client::tracking::attributes(), |id| {
        live(id) || *id == local
    });
    evict(passengers(), |id| live(id) || *id == local);
    evict(on_grounds(), live);
    evict(head_yaws(), live);
    evict(equipment(), live);

    (out, camera_anim)
}

type SnapshotRing = [Option<std::sync::Arc<Vec<entities::feed::EntityAnim>>>; 2];

const SNAPSHOT_SLACK: usize = 2;

static SNAPSHOTS: crate::session::SideMutex<SnapshotRing> =
    crate::session::SideMutex::new([None, None]);

fn resolve_attachments(bot: &Client, pending: &mut [Pending]) {
    use azalea::ecs::query::With;
    use azalea::entity::{LookDirection, Physics, Position, metadata};
    use entities::feed::Attachment;

    struct Target {
        feet: [f64; 3],
        velocity: [f64; 3],
        hand: [f64; 3],
    }
    let local = crate::client::tracking::local_entity_id();
    let wanted: HashSet<i32> = pending
        .iter()
        .filter_map(|p| p.input.attached_to)
        .map(|id| id as i32)
        .collect();
    let motions: HashMap<i32, [f64; 3]> = {
        let velocities = velocities().lock().unwrap();
        wanted
            .iter()
            .filter_map(|id| velocities.get(id).map(|(v, _)| (*id, *v)))
            .collect()
    };
    let motion = |id: i32| motions.get(&id).copied().unwrap_or([0.0; 3]);
    let mut targets: HashMap<i32, Target> = HashMap::new();
    for p in pending
        .iter()
        .filter(|p| wanted.contains(&p.id) && p.input.is_living)
    {
        targets.insert(
            p.id,
            Target {
                feet: p.input.pos,
                velocity: motion(p.id),
                hand: [0.0; 3],
            },
        );
    }
    let main_hand_left_local = crate::SHARED
        .get()
        .and_then(|shared| shared.try_lock().ok())
        .is_some_and(|shared| shared.skin_prefs.main_hand_left);
    for eref in bot
        .nearest_entities::<With<metadata::Player>>()
        .unwrap_or_default()
        .iter()
    {
        let Some(id) = eref
            .get_component::<azalea_core::entity_id::MinecraftEntityId>()
            .map(|i| i.0)
        else {
            continue;
        };
        if !wanted.contains(&id) {
            continue;
        }
        let Some(pos) = eref.get_component::<Position>().map(|p| **p) else {
            continue;
        };
        let velocity = if id == local {
            eref.get_component::<Physics>()
                .map_or([0.0; 3], |p| [p.velocity.x, p.velocity.y, p.velocity.z])
        } else {
            motion(id)
        };
        let gliding = eref
            .get_component::<metadata::FallFlying>()
            .is_some_and(|f| f.0);
        let yaw = eref
            .get_component::<LookDirection>()
            .map(|look| look.y_rot())
            .filter(|_| gliding);
        let hand = match yaw {
            Some(yaw) => {
                let left = if id == local {
                    main_hand_left_local
                } else {
                    eref.get_component::<metadata::PlayerMainHand>()
                        .is_some_and(|h| matches!(h.0, azalea::entity::HumanoidArm::Left))
                };
                let yaw = yaw + if left { -80.0 } else { 80.0 };
                let (sin, cos) = (-yaw * crate::util::mth::DEG_TO_RAD).sin_cos();
                [f64::from(sin) * 0.5, 0.0, f64::from(cos) * 0.5]
            }
            None => [0.0; 3],
        };
        targets.insert(
            id,
            Target {
                feet: [pos.x, pos.y, pos.z],
                velocity,
                hand,
            },
        );
    }
    for p in pending.iter_mut() {
        let Some(target) = p.input.attached_to.and_then(|id| targets.get(&(id as i32))) else {
            continue;
        };
        let [x, y, z] = [0, 1, 2].map(|i| target.feet[i] + target.hand[i]);
        p.input.attach = Some(Attachment {
            pos: [x, y, z],
            velocity: target.velocity,
        });
    }
}

fn publish_snapshot(
    live: &[&entities::feed::EntityAnim],
) -> std::sync::Arc<Vec<entities::feed::EntityAnim>> {
    let mut ring = SNAPSHOTS.lock().unwrap();
    let recycled = ring[1].take().and_then(|mut spare| {
        let buf = std::sync::Arc::get_mut(&mut spare)?;
        if buf.capacity() > live.len().saturating_mul(SNAPSHOT_SLACK) {
            return None;
        }
        buf.truncate(live.len());
        let reused = buf.len();
        let mut pairs: Vec<(&mut entities::feed::EntityAnim, &entities::feed::EntityAnim)> =
            buf.iter_mut().zip(live.iter().copied()).collect();
        par_for_each_mut(&mut pairs, |(dst, src)| dst.refresh_snapshot(src));
        drop(pairs);
        buf.extend(live[reused..].iter().map(|anim| (*anim).clone()));
        Some(spare)
    });
    let out =
        recycled.unwrap_or_else(|| std::sync::Arc::new(par_map(live, |anim| (*anim).clone())));
    ring[1] = ring[0].replace(out.clone());
    out
}

pub(crate) fn reset_snapshots() {
    if let Ok(mut ring) = SNAPSHOTS.try_lock() {
        *ring = [None, None];
    }
}

fn evict<V>(map: &crate::session::SideMutex<HashMap<i32, V>>, keep: impl Fn(&i32) -> bool) {
    map.lock().unwrap().retain(|id, _| keep(id));
}

struct ChunkLevel<'a> {
    world: &'a azalea_world::World,
}

impl ChunkLevel<'_> {
    fn block(&self, pos: [i32; 3]) -> Option<Box<dyn azalea::block::BlockTrait>> {
        let pos = AzBlockPos::new(pos[0], pos[1], pos[2]);
        self.world.get_block_state(pos).map(|state| state.into())
    }
}

const MAX_FAST_CELLS: usize = 64;

fn collide_check() -> bool {
    static CHECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CHECK.get_or_init(|| crate::platform::env::flag("MC_COLLIDE_CHECK"))
}

fn comp(v: AzVec3, axis: usize) -> f64 {
    match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    }
}

fn cube_collide(axis: usize, entity: &Aabb, cell: AzBlockPos, mut movement: f64) -> f64 {
    use azalea_core::math::EPSILON;

    if movement.abs() < EPSILON {
        return 0.0;
    }
    let corner = [cell.x as f64, cell.y as f64, cell.z as f64];
    let lo = |i: usize| corner[i];
    let hi = |i: usize| corner[i] + 1.0;

    for other in [(axis + 1) % 3, (axis + 2) % 3] {
        if !(comp(entity.min, other) + EPSILON < hi(other)
            && comp(entity.max, other) - EPSILON >= lo(other))
        {
            return movement;
        }
    }

    if movement > 0.0 {
        if comp(entity.max, axis) - EPSILON < lo(axis) {
            let gap = lo(axis) - comp(entity.max, axis);
            if gap >= -EPSILON {
                movement = movement.min(gap);
            }
        }
    } else if comp(entity.min, axis) + EPSILON >= hi(axis) {
        let gap = hi(axis) - comp(entity.min, axis);
        if gap <= EPSILON {
            movement = movement.max(gap);
        }
    }
    movement
}

fn scan_range(area: &Aabb) -> ([i32; 3], [i32; 3]) {
    use azalea_core::math::EPSILON;

    let lo = [
        (area.min.x - EPSILON).floor() as i32 - 1,
        (area.min.y - EPSILON).floor() as i32 - 1,
        (area.min.z - EPSILON).floor() as i32 - 1,
    ];
    let hi = [
        (area.max.x + EPSILON).floor() as i32 + 1,
        (area.max.y + EPSILON).floor() as i32 + 1,
        (area.max.z + EPSILON).floor() as i32 + 1,
    ];
    (lo, hi)
}

fn unit_cube(pos: AzBlockPos) -> Aabb {
    Aabb {
        min: pos.to_vec3_floored(),
        max: (pos + 1).to_vec3_floored(),
    }
}

const UNLOADED_VERSION: u64 = 0;

const _: () = assert!(MEMO_CELLS <= MAX_FAST_CELLS);

fn sweep_cubes(axis: usize, entity: &Aabb, cells: &[AzBlockPos], mut movement: f64) -> f64 {
    use azalea_core::math::EPSILON;

    for cell in cells {
        if movement.abs() < EPSILON {
            return 0.0;
        }
        movement = cube_collide(axis, entity, *cell, movement);
    }
    movement
}

impl ChunkLevel<'_> {
    fn full_cube_cells(&self, area: &Aabb, out: &mut [AzBlockPos]) -> Option<usize> {
        let (lo, hi) = scan_range(area);
        let mut found = 0;
        let whole = self.scan_cubes(
            lo,
            hi,
            |_, _, _| {},
            |pos| {
                if !area.intersects_aabb(&unit_cube(pos)) {
                    return true;
                }
                if found == out.len() {
                    return false;
                }
                out[found] = pos;
                found += 1;
                true
            },
        );
        whole.then_some(found)
    }

    fn scan_cubes(
        &self,
        lo: [i32; 3],
        hi: [i32; 3],
        mut column: impl FnMut(i32, i32, u64),
        mut full: impl FnMut(AzBlockPos) -> bool,
    ) -> bool {
        use azalea_core::position::{ChunkBlockPos, ChunkPos, ChunkSectionPos};
        use azalea_physics::collision::BlockWithShape;

        let min_y = self.world.chunks.min_y();
        let section = ChunkSectionPos::block_to_section_coord;
        for chunk_x in section(lo[0])..=section(hi[0]) {
            for chunk_z in section(lo[2])..=section(hi[2]) {
                let chunk = self.world.chunks.get(&ChunkPos::new(chunk_x, chunk_z));
                let Some(chunk) = chunk.as_deref().map(|c| c.read()) else {
                    column(chunk_x, chunk_z, UNLOADED_VERSION);
                    continue;
                };
                column(chunk_x, chunk_z, chunk.version());
                for x in lo[0].max(chunk_x * 16)..=hi[0].min(chunk_x * 16 + 15) {
                    for z in lo[2].max(chunk_z * 16)..=hi[2].min(chunk_z * 16 + 15) {
                        for y in lo[1]..=hi[1] {
                            let pos = AzBlockPos::new(x, y, z);
                            let Some(state) =
                                chunk.get_block_state(&ChunkBlockPos::from(pos), min_y)
                            else {
                                continue;
                            };
                            if state.is_collision_shape_empty() {
                                continue;
                            }
                            if !state.is_collision_shape_full() || !full(pos) {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        true
    }

    fn memo_current(&self, memo: &CollideMemo) -> bool {
        use azalea_core::position::ChunkPos;

        memo.columns[..memo.column_count]
            .iter()
            .all(|&(x, z, version)| {
                let now = self
                    .world
                    .chunks
                    .get(&ChunkPos::new(x, z))
                    .map_or(UNLOADED_VERSION, |c| c.read().version());
                now == version
            })
    }

    fn fill_memo(&self, lo: [i32; 3], hi: [i32; 3], memo: &mut CollideMemo) -> bool {
        memo.filled = false;
        memo.lo = lo;
        memo.hi = hi;
        memo.column_count = 0;
        memo.cell_count = 0;
        let CollideMemo {
            columns,
            column_count,
            cells,
            cell_count,
            ..
        } = &mut *memo;
        let whole = self.scan_cubes(
            lo,
            hi,
            |x, z, version| {
                if *column_count == columns.len() {
                    columns[columns.len() - 1] = (x, z, u64::MAX);
                    return;
                }
                columns[*column_count] = (x, z, version);
                *column_count += 1;
            },
            |pos| {
                cells[*cell_count] = [
                    (pos.x - lo[0]) as u8,
                    (pos.y - lo[1]) as u8,
                    (pos.z - lo[2]) as u8,
                ];
                *cell_count += 1;
                true
            },
        );
        memo.filled = whole;
        whole
    }

    fn collide_shapes(&self, mut aabb: Aabb, mut movement: AzVec3) -> [f64; 3] {
        use azalea_core::direction::Axis;
        use azalea_physics::collision::{Shapes, world_collisions::get_block_collisions};

        let shapes = get_block_collisions(self.world, &aabb.expand_towards(movement));
        if shapes.is_empty() {
            return [movement.x, movement.y, movement.z];
        }

        if movement.y != 0.0 {
            movement.y = Shapes::collide(Axis::Y, &aabb, &shapes, movement.y);
            if movement.y != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(0.0, movement.y, 0.0));
            }
        }
        let z_first = movement.x.abs() < movement.z.abs();
        if z_first && movement.z != 0.0 {
            movement.z = Shapes::collide(Axis::Z, &aabb, &shapes, movement.z);
            if movement.z != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(0.0, 0.0, movement.z));
            }
        }
        if movement.x != 0.0 {
            movement.x = Shapes::collide(Axis::X, &aabb, &shapes, movement.x);
            if movement.x != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(movement.x, 0.0, 0.0));
            }
        }
        if !z_first && movement.z != 0.0 {
            movement.z = Shapes::collide(Axis::Z, &aabb, &shapes, movement.z);
        }
        [movement.x, movement.y, movement.z]
    }

    fn collide_cubes(
        &self,
        mut aabb: Aabb,
        mut movement: AzVec3,
        cells: &[AzBlockPos],
    ) -> [f64; 3] {
        let (entry_box, entry_movement) = (aabb, movement);
        if movement.y != 0.0 {
            movement.y = sweep_cubes(1, &aabb, cells, movement.y);
            if movement.y != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(0.0, movement.y, 0.0));
            }
        }
        let z_first = movement.x.abs() < movement.z.abs();
        if z_first && movement.z != 0.0 {
            movement.z = sweep_cubes(2, &aabb, cells, movement.z);
            if movement.z != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(0.0, 0.0, movement.z));
            }
        }
        if movement.x != 0.0 {
            movement.x = sweep_cubes(0, &aabb, cells, movement.x);
            if movement.x != 0.0 {
                aabb = aabb.move_relative(AzVec3::new(movement.x, 0.0, 0.0));
            }
        }
        if !z_first && movement.z != 0.0 {
            movement.z = sweep_cubes(2, &aabb, cells, movement.z);
        }
        let fast = [movement.x, movement.y, movement.z];
        if collide_check() {
            let slow = self.collide_shapes(entry_box, entry_movement);
            for axis in 0..3 {
                if (fast[axis] - slow[axis]).abs() > 1.0e-9 {
                    crate::log_warn!(
                        "phys",
                        "collision disagreement on axis {axis}: fast {:?} against general {:?}, \
                         box {:?}..{:?} moving {:?}",
                        fast,
                        slow,
                        entry_box.min,
                        entry_box.max,
                        entry_movement
                    );
                    break;
                }
            }
        }
        fast
    }
}

fn query(min: [f64; 3], max: [f64; 3], movement: [f64; 3]) -> (Aabb, AzVec3) {
    (
        Aabb {
            min: AzVec3::new(min[0], min[1], min[2]),
            max: AzVec3::new(max[0], max[1], max[2]),
        },
        AzVec3::new(movement[0], movement[1], movement[2]),
    )
}

#[cfg(feature = "click_gui")]
pub(crate) fn collide_box(
    world: &azalea_world::World,
    min: [f64; 3],
    max: [f64; 3],
    movement: [f64; 3],
) -> [f64; 3] {
    entities::physics::Level::collide(&ChunkLevel { world }, min, max, movement)
}

impl entities::physics::Level for ChunkLevel<'_> {
    fn rail(&self, pos: [i32; 3]) -> Option<crate::util::rail::RailShape> {
        let pos = AzBlockPos::new(pos[0], pos[1], pos[2]);
        self.world
            .get_block_state(pos)
            .and_then(crate::util::rail::shape_of)
    }

    fn collide(&self, min: [f64; 3], max: [f64; 3], movement: [f64; 3]) -> [f64; 3] {
        let (aabb, movement) = query(min, max, movement);
        let mut cells = [AzBlockPos::new(0, 0, 0); MAX_FAST_CELLS];
        let Some(found) = self.full_cube_cells(&aabb.expand_towards(movement), &mut cells) else {
            return self.collide_shapes(aabb, movement);
        };
        self.collide_cubes(aabb, movement, &cells[..found])
    }

    fn collide_resting(
        &self,
        min: [f64; 3],
        max: [f64; 3],
        movement: [f64; 3],
        memo: &mut RestMemo,
    ) -> [f64; 3] {
        let (aabb, delta) = query(min, max, movement);
        let area = aabb.expand_towards(delta);
        let (lo, hi) = scan_range(&area);
        let widths = (0..3).map(|i| hi[i] as i64 - lo[i] as i64 + 1);
        let fits = widths.clone().all(|w| w > 0) && widths.product::<i64>() <= MEMO_CELLS as i64;
        if !fits {
            return self.collide(min, max, movement);
        }

        let memo = memo.get();
        let covered = memo.filled && (0..3).all(|i| memo.lo[i] <= lo[i] && hi[i] <= memo.hi[i]);
        if !(covered && self.memo_current(memo)) && !self.fill_memo(lo, hi, memo) {
            return self.collide_shapes(aabb, delta);
        }

        let mut cells = [AzBlockPos::new(0, 0, 0); MEMO_CELLS];
        let mut found = 0;
        for offset in &memo.cells[..memo.cell_count] {
            let pos = AzBlockPos::new(
                memo.lo[0] + offset[0] as i32,
                memo.lo[1] + offset[1] as i32,
                memo.lo[2] + offset[2] as i32,
            );
            if area.intersects_aabb(&unit_cube(pos)) {
                cells[found] = pos;
                found += 1;
            }
        }
        self.collide_cubes(aabb, delta, &cells[..found])
    }

    fn friction(&self, pos: [i32; 3]) -> f32 {
        self.block(pos)
            .map(|block| block.behavior().friction)
            .unwrap_or(0.6)
    }

    fn speed_factor(&self, pos: [i32; 3]) -> (f32, bool) {
        use azalea::registry::builtin::BlockKind;

        let pos = AzBlockPos::new(pos[0], pos[1], pos[2]);
        let Some(kind) = self.world.get_block_state(pos).map(BlockKind::from) else {
            return (1.0, false);
        };
        (
            azalea::physics::block_speed_factor(kind),
            matches!(kind, BlockKind::Water | BlockKind::BubbleColumn),
        )
    }
}

pub(crate) fn bed_orientation_at(bot: &Client, pos: AzBlockPos) -> Option<entities::Direction> {
    let world = bot.world().ok()?;
    let guard = world.read();
    bed_orientation(guard.get_block_state(pos)?)
}

#[inline]
fn bed_orientation(state: azalea::block::BlockState) -> Option<entities::Direction> {
    use azalea::block::BlockTrait;
    let block: Box<dyn BlockTrait> = state.into();
    if !block.id().ends_with("_bed") {
        return None;
    }
    match block.get_property("facing")? {
        "north" => Some(entities::Direction::North),
        "south" => Some(entities::Direction::South),
        "west" => Some(entities::Direction::West),
        "east" => Some(entities::Direction::East),
        _ => None,
    }
}
