use crate::entities::render::humanoid::armor::Look;
use crate::session::SideMutex;
use crate::util::global;
use std::sync::{Arc, atomic::AtomicU64};

use bevy::platform::collections::{HashMap, HashSet};

use crate::{
    entities,
    renderer::{self, HumanoidAnim},
};
use azalea::prelude::*;
use azalea_registry::builtin::Attribute as Attr;

#[inline]
pub(crate) fn read_lock<'a, T>(
    lock: &'a parking_lot::RwLock<T>,
    site: &'static str,
) -> parking_lot::RwLockReadGuard<'a, T> {
    let _ = site;
    lock.read()
}

global! {
pub(crate) fn meshed_chunks() -> SideMutex<HashSet<(i32, i32)>>
}

global! {
pub(crate) fn received_chunks() -> SideMutex<HashSet<(i32, i32)>>
}

pub(crate) fn reset_chunk_tracking() {
    received_chunks().lock().unwrap().clear();
    meshed_chunks().lock().unwrap().clear();
}

pub(crate) fn reset_chunk_tracking_best_effort() {
    if let Ok(mut m) = received_chunks().try_lock() {
        m.clear();
    }
    if let Ok(mut m) = meshed_chunks().try_lock() {
        m.clear();
    }
}

global! {
pub(crate) fn anim_states() -> SideMutex<HashMap<i32, HumanoidAnim>>
}

global! {
pub(crate) fn local_swing() -> SideMutex<[crate::entities::living::SwingAnimation; 2]>
}

pub(crate) const LOCAL_ANIM_ID: i32 = -1;

pub(crate) fn player_anim_key(id: i32) -> i32 {
    if id == local_entity_id() {
        LOCAL_ANIM_ID
    } else {
        id
    }
}

global! {
pub(crate) fn entity_anims() -> SideMutex<HashMap<i32, entities::animation::EntityAnim>>
}

pub(crate) fn on_living_anim(
    id: i32,
    on_player: impl FnOnce(&mut HumanoidAnim),
    on_entity: impl FnOnce(&mut entities::animation::EntityAnim),
) {
    if let Some(anim) = anim_states().lock().unwrap().get_mut(&player_anim_key(id)) {
        on_player(anim);
    }
    if let Some(anim) = entity_anims().lock().unwrap().get_mut(&id) {
        on_entity(anim);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Equipment {
    pub main_hand: renderer::HeldItem,
    pub off_hand: renderer::HeldItem,
    pub consume: [Option<crate::items::consume::Consumption>; 2],
    pub swing: [crate::entities::living::SwingAnimation; 2],
    pub head: renderer::HeldItem,
    pub chestplate: Option<&'static str>,
    pub leggings: Option<&'static str>,
    pub boots: Option<&'static str>,
    pub armor_look: [Look; 4],
    pub armor_foil: [bool; 4],
    pub armor_trim: [Option<&'static str>; 4],
    pub worn: [crate::util::combat::Worn; 4],
    pub armor: Arc<[crate::session::SlotStack; 4]>,
    pub hands: Arc<[crate::session::SlotStack; 2]>,
    pub body_armor: Option<&'static str>,
    pub body_look: Look,
    pub body_block: Option<u32>,
    pub saddle: Option<&'static str>,
    pub saddle_block: Option<u32>,
    #[cfg(feature = "world_download")]
    pub stacks: [azalea_inventory::ItemStack; 8],
}

global! {
pub(crate) fn equipment() -> SideMutex<HashMap<i32, Equipment>>
}

#[derive(Clone, Debug, Default)]
pub(crate) struct EntityAttributes(HashMap<Attr, azalea::entity::attributes::AttributeInstance>);

impl EntityAttributes {
    pub fn of(map: &HashMap<i32, EntityAttributes>, id: i32) -> &EntityAttributes {
        static NONE: std::sync::LazyLock<EntityAttributes> =
            std::sync::LazyLock::new(Default::default);
        map.get(&id).unwrap_or(&NONE)
    }

    pub fn value(&self, attribute: Attr) -> Option<f64> {
        self.0
            .get(&attribute)
            .map(|instance| ranged(attribute).sanitize(instance.calculate()))
    }

    pub fn value_or_default(&self, attribute: Attr) -> f64 {
        self.value(attribute).unwrap_or(ranged(attribute).default)
    }

    pub fn scale(&self) -> f32 {
        self.value_or_default(Attr::Scale) as f32
    }

    pub fn max_health(&self) -> f32 {
        self.value_or_default(Attr::MaxHealth) as f32
    }

    pub fn camera_distance(&self, mount: Option<&EntityAttributes>) -> f32 {
        let scaled =
            |a: &EntityAttributes| a.scale() * a.value_or_default(Attr::CameraDistance) as f32;
        let own = scaled(self);
        own.max(mount.map_or(own, scaled))
    }

    fn replace(
        &mut self,
        snapshot: &azalea_protocol::packets::game::c_update_attributes::AttributeSnapshot,
    ) {
        self.0
            .entry(snapshot.attribute)
            .or_insert_with(|| azalea::entity::attributes::AttributeInstance::new(snapshot.base))
            .apply_snapshot(snapshot.base, &snapshot.modifiers);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct RangedAttribute {
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

impl RangedAttribute {
    pub fn sanitize(self, value: f64) -> f64 {
        if value.is_nan() {
            self.min
        } else {
            value.clamp(self.min, self.max)
        }
    }
}

pub(crate) const fn ranged(attribute: Attr) -> RangedAttribute {
    let (default, min, max) = match attribute {
        Attr::AirDragModifier => (1.0, 0.0, 2048.0),
        Attr::BelowNameDistance => (10.0, 0.0, 512.0),
        Attr::Bounciness => (0.0, 0.0, 1.0),
        Attr::FrictionModifier => (1.0, 0.0, 2048.0),
        Attr::NameTagDistance => (64.0, 0.0, 512.0),
        Attr::Armor => (0.0, 0.0, 30.0),
        Attr::ArmorToughness => (0.0, 0.0, 20.0),
        Attr::AttackDamage => (2.0, 0.0, 2048.0),
        Attr::AttackKnockback => (0.0, 0.0, 5.0),
        Attr::AttackSpeed => (4.0, 0.0, 1024.0),
        Attr::BlockBreakSpeed => (1.0, 0.0, 1024.0),
        Attr::BlockInteractionRange => (4.5, 0.0, 64.0),
        Attr::BurningTime => (1.0, 0.0, 1024.0),
        Attr::CameraDistance => (4.0, 0.0, 32.0),
        Attr::ExplosionKnockbackResistance => (0.0, 0.0, 1.0),
        Attr::EntityInteractionRange => (3.0, 0.0, 64.0),
        Attr::FallDamageMultiplier => (1.0, 0.0, 100.0),
        Attr::FlyingSpeed => (0.4, 0.0, 1024.0),
        Attr::FollowRange => (32.0, 0.0, 2048.0),
        Attr::Gravity => (0.08, -1.0, 1.0),
        Attr::JumpStrength => (0.41999998688697815, 0.0, 32.0),
        Attr::KnockbackResistance => (0.0, -2.0, 1.0),
        Attr::Luck => (0.0, -1024.0, 1024.0),
        Attr::MaxAbsorption => (0.0, 0.0, 2048.0),
        Attr::MaxHealth => (20.0, 1.0, 1024.0),
        Attr::MiningEfficiency => (0.0, 0.0, 1024.0),
        Attr::MovementEfficiency => (0.0, 0.0, 1.0),
        Attr::MovementSpeed => (0.7, 0.0, 1024.0),
        Attr::OxygenBonus => (0.0, 0.0, 1024.0),
        Attr::SafeFallDistance => (3.0, -1024.0, 1024.0),
        Attr::Scale => (1.0, 0.0625, 16.0),
        Attr::SneakingSpeed => (0.3, 0.0, 1.0),
        Attr::SpawnReinforcements => (0.0, 0.0, 1.0),
        Attr::StepHeight => (0.6, 0.0, 10.0),
        Attr::SubmergedMiningSpeed => (0.2, 0.0, 20.0),
        Attr::SweepingDamageRatio => (0.0, 0.0, 1.0),
        Attr::TemptRange => (10.0, 0.0, 2048.0),
        Attr::WaterMovementEfficiency => (0.0, 0.0, 1.0),
        Attr::WaypointTransmitRange => (0.0, 0.0, 6.0E7),
        Attr::WaypointReceiveRange => (0.0, 0.0, 6.0E7),
    };
    RangedAttribute { default, min, max }
}

pub(crate) const DEFAULT_CAMERA_DISTANCE: f64 = ranged(Attr::CameraDistance).default;

global! {
pub(crate) fn attributes() -> SideMutex<HashMap<i32, EntityAttributes>>
}

pub(crate) fn update_attributes(
    packet: &azalea_protocol::packets::game::c_update_attributes::ClientboundUpdateAttributes,
) {
    let mut max_health = false;
    {
        let mut map = attributes().lock().unwrap();
        let entry = map.entry(packet.entity_id.0).or_default();
        for snapshot in &packet.values {
            max_health |= snapshot.attribute == Attr::MaxHealth;
            entry.replace(snapshot);
        }
    }
    if max_health {
        mark_meta_dirty(packet.entity_id.0);
    }
}

pub(crate) static LOCAL_ENTITY_ID: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(i32::MIN);

pub(crate) fn local_entity_id() -> i32 {
    LOCAL_ENTITY_ID.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) static CAMERA_ENTITY_ID: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(i32::MIN);

pub(crate) fn spectated_id() -> Option<i32> {
    match CAMERA_ENTITY_ID.load(std::sync::atomic::Ordering::Relaxed) {
        i32::MIN => None,
        id if id == local_entity_id() => None,
        id => Some(id),
    }
}

pub(crate) fn set_camera_entity(id: Option<i32>) {
    CAMERA_ENTITY_ID.store(id.unwrap_or(i32::MIN), std::sync::atomic::Ordering::Relaxed);
}

pub(crate) static LOCAL_VEHICLE_ID: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(-1);

pub(crate) static MINECART_IMPROVEMENTS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn minecart_improvements() -> bool {
    MINECART_IMPROVEMENTS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) static VANILLA_FEATURES: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

pub(crate) fn items_enabled() -> bool {
    VANILLA_FEATURES.load(std::sync::atomic::Ordering::Relaxed)
}

static POST_EFFECTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

static POST_EFFECTS_VERSION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn set_post_effects(ids: Vec<String>) {
    *POST_EFFECTS.lock().unwrap() = ids;
    POST_EFFECTS_VERSION.fetch_add(1, std::sync::atomic::Ordering::Release);
}

#[cfg(feature = "post_effects")]
pub(crate) fn post_effects_version() -> u32 {
    POST_EFFECTS_VERSION.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(feature = "post_effects")]
pub(crate) fn post_effects() -> Vec<String> {
    POST_EFFECTS.lock().unwrap().clone()
}

pub(crate) fn local_vehicle_id() -> Option<i32> {
    match LOCAL_VEHICLE_ID.load(std::sync::atomic::Ordering::Relaxed) {
        -1 => None,
        id => Some(id),
    }
}

pub(crate) trait Components {
    fn read<C: azalea::ecs::component::Component, R>(&self, f: impl FnOnce(&C) -> R) -> Option<R>;
}

impl Components for azalea::EntityRef {
    fn read<C: azalea::ecs::component::Component, R>(&self, f: impl FnOnce(&C) -> R) -> Option<R> {
        self.get_component::<C>().map(|c| f(&c))
    }
}

impl Components for Client {
    fn read<C: azalea::ecs::component::Component, R>(&self, f: impl FnOnce(&C) -> R) -> Option<R> {
        self.component::<C>().ok().map(|c| f(&c))
    }
}

pub(crate) fn flag<C>(entity: &impl Components) -> bool
where
    C: azalea::ecs::component::Component + std::ops::Deref<Target = bool>,
{
    entity.read(|c: &C| **c).unwrap_or(false)
}

global! {
pub(crate) fn meta_index_18() -> SideMutex<HashMap<i32, u8>>
}

global! {
pub(crate) fn meta_dirty() -> SideMutex<HashMap<i32, u8>>
}

pub(crate) fn mark_meta_dirty(id: i32) {
    meta_dirty().lock().unwrap().insert(id, 2);
}

pub(crate) const MAP_EDGE: usize = 128;
pub(crate) const MAP_BYTES: usize = MAP_EDGE * MAP_EDGE;

struct StoredMap {
    colors: Box<[u8; MAP_BYTES]>,
    scale: u8,
    locked: bool,
    markers: Option<Arc<crate::session::FrameMarkers>>,
}

global! {
fn maps() -> SideMutex<HashMap<i32, StoredMap>>
}

#[allow(clippy::too_many_arguments, reason = "one packet's fields, flat")]
pub(crate) fn apply_map_patch(
    id: i32,
    scale: u8,
    locked: bool,
    start_x: u8,
    start_y: u8,
    width: u8,
    height: u8,
    colors: &[u8],
    decorations: Option<&[crate::session::MapDecoration]>,
) -> crate::session::MapRect {
    let mut maps = maps().lock().unwrap();
    let map = maps.entry(id).or_insert_with(|| StoredMap {
        colors: Box::new([0u8; MAP_BYTES]),
        scale,
        locked,
        markers: None,
    });
    for x in 0..width as usize {
        for y in 0..height as usize {
            let Some(color) = colors.get(x + y * width as usize) else {
                continue;
            };
            let (dx, dy) = (start_x as usize + x, start_y as usize + y);
            if dx < MAP_EDGE && dy < MAP_EDGE {
                map.colors[dx + dy * MAP_EDGE] = *color;
            }
        }
    }
    if let Some(decorations) = decorations {
        replace_frame_markers(map, decorations);
    }
    patch_rect(start_x, start_y, width, height)
}

fn patch_rect(start_x: u8, start_y: u8, width: u8, height: u8) -> crate::session::MapRect {
    let end = |start: u8, len: u8| (start as usize + len as usize).min(MAP_EDGE) as u8;
    let edge = MAP_EDGE as u8;
    crate::session::MapRect {
        x0: start_x.min(edge),
        y0: start_y.min(edge),
        x1: end(start_x, width),
        y1: end(start_y, height),
    }
}

pub(crate) fn with_map_colors<R>(id: i32, f: impl FnOnce(&[u8; MAP_BYTES]) -> R) -> Option<R> {
    let maps = maps().lock().unwrap();
    Some(f(&*maps.get(&id)?.colors))
}

pub(crate) fn map_meta(id: i32) -> Option<(u8, bool)> {
    let maps = maps().lock().unwrap();
    maps.get(&id).map(|map| (map.scale, map.locked))
}

fn replace_frame_markers(map: &mut StoredMap, decorations: &[crate::session::MapDecoration]) {
    use std::hash::{Hash, Hasher};
    let list: Vec<crate::session::MapDecoration> = decorations
        .iter()
        .filter(|d| crate::renderer::maps::shows_on_item_frame(d.kind))
        .cloned()
        .collect();
    if list.is_empty() {
        map.markers = None;
        return;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    for d in &list {
        (d.kind, d.x, d.y, d.rot).hash(&mut hasher);
    }
    map.markers = Some(Arc::new(crate::session::FrameMarkers {
        list,
        key: hasher.finish(),
    }));
}

pub(crate) fn has_map(id: i32) -> bool {
    maps().lock().unwrap().contains_key(&id)
}

pub(crate) fn framed_map(id: i32) -> Option<Option<Arc<crate::session::FrameMarkers>>> {
    Some(maps().lock().unwrap().get(&id)?.markers.clone())
}

pub(crate) fn reset_maps() {
    maps().lock().unwrap().clear();
}

global! {
pub(crate) fn on_grounds() -> SideMutex<HashMap<i32, bool>>
}

#[inline]
pub(crate) fn set_on_ground(id: i32, on_ground: bool) {
    on_grounds().lock().unwrap().insert(id, on_ground);
}

global! {
pub(crate) fn velocities() -> SideMutex<HashMap<i32, ([f64; 3], u64)>>
}
static VELOCITY_SEQ: AtomicU64 = AtomicU64::new(1);

pub(crate) fn record_velocity(id: i32, delta: azalea_core::position::Vec3) {
    let seq = VELOCITY_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    velocities()
        .lock()
        .unwrap()
        .insert(id, ([delta.x, delta.y, delta.z], seq));
}

global! {
pub(crate) fn add_entity_data() -> SideMutex<HashMap<i32, i32>>
}

global! {
pub(crate) fn passengers() -> SideMutex<HashMap<i32, Vec<i32>>>
}

global! {
pub(crate) fn leashes() -> SideMutex<HashMap<i32, i32>>
}

pub(crate) static GAME_TIME: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub(crate) fn game_time() -> i64 {
    GAME_TIME.load(std::sync::atomic::Ordering::Relaxed)
}

static CLIENT_TICKS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1 << 20);

pub(crate) fn client_ticks() -> i64 {
    CLIENT_TICKS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn advance_client_ticks() {
    CLIENT_TICKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) static DIFFICULTY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

pub(crate) fn difficulty() -> u8 {
    DIFFICULTY.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn overworld_clock(
    world: &azalea::local_player::WorldHolder,
    packet: &azalea_protocol::packets::game::c_set_time::ClientboundSetTime,
) -> Option<crate::session::WorldClock> {
    use azalea_core::data_registry::DataRegistryWithKey;
    use azalea_registry::data::WorldClockKey;

    let guard = world.shared.read();
    let registries = &guard.registries;

    let state = packet
        .clock_updates
        .iter()
        .find(|(id, _)| id.key_owned(registries) == Some(WorldClockKey::Overworld))
        .or_else(|| {
            (packet.clock_updates.len() == 1).then(|| packet.clock_updates.iter().next())?
        })?
        .1;

    Some(crate::session::WorldClock {
        ticks: state.total_ticks as i64 as f64 + f64::from(clock_partial(state.partial_tick)),
        rate: clock_rate(state.rate),
        drift: 0.0,
    })
}

pub(crate) fn end_clock(
    world: &azalea::local_player::WorldHolder,
    packet: &azalea_protocol::packets::game::c_set_time::ClientboundSetTime,
) -> Option<(i64, f32, f32)> {
    use azalea_core::data_registry::DataRegistryWithKey;
    use azalea_registry::data::WorldClockKey;

    let guard = world.shared.read();
    let (_, state) = packet
        .clock_updates
        .iter()
        .find(|(id, _)| id.key_owned(&guard.registries) == Some(WorldClockKey::TheEnd))?;
    Some((
        state.total_ticks as i64,
        clock_partial(state.partial_tick),
        clock_rate(state.rate),
    ))
}

fn clock_rate(rate: f32) -> f32 {
    if rate.is_finite() { rate.max(0.0) } else { 0.0 }
}

fn clock_partial(partial: f32) -> f32 {
    if partial.is_finite() { partial } else { 0.0 }
}

global! {
pub(crate) fn cart_lerps() -> SideMutex<HashMap<i32, crate::util::minecart_lerp::CartLerp>>
}

global! {
pub(crate) fn head_yaws() -> SideMutex<HashMap<i32, f32>>
}

pub(crate) fn retain_loaded<T>(items: &mut Vec<T>, key: impl Fn(&T) -> (i32, i32)) {
    let loaded = meshed_chunks().lock().unwrap();
    items.retain(|item| loaded.contains(&key(item)));
}

global! {
pub(crate) fn current_world() -> SideMutex<Option<Arc<parking_lot::RwLock<azalea_world::World>>>>
}

pub(crate) fn set_current_world(world: &Arc<parking_lot::RwLock<azalea_world::World>>) {
    let mut slot = current_world().lock().unwrap();
    if slot.as_ref().is_none_or(|w| !Arc::ptr_eq(w, world)) {
        *slot = Some(world.clone());
    }
}

static RELATIVE_TICK_SPEED: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0x3f80_0000);

pub(crate) fn relative_tick_speed() -> f32 {
    f32::from_bits(RELATIVE_TICK_SPEED.load(std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn set_relative_tick_speed(speed: f32) {
    RELATIVE_TICK_SPEED.store(speed.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

const MAX_INTERPOLATION_DISTANCE_SQR: f64 = 4096.0;

fn distance_sqr(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum()
}

pub(crate) struct Mover {
    pub(crate) codec: azalea::entity::vec_delta_codec::VecDeltaCodec,
    pub(crate) walk: Option<crate::play::pick_box::Walk>,
    pub(crate) seen: u32,
}

global! {
pub(crate) fn movers() -> SideMutex<HashMap<i32, Mover>>
}

pub(crate) static MOVER_SWEEP: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn entity_added(
    id: i32,
    kind: azalea_registry::builtin::EntityKind,
    pos: azalea_core::position::Vec3,
    y_rot: f32,
    x_rot: f32,
) {
    let display = entities::animation::is_display(kind);
    movers().lock().unwrap().insert(
        id,
        Mover {
            codec: azalea::entity::vec_delta_codec::VecDeltaCodec::new(pos),
            walk: display.then(|| {
                crate::play::pick_box::Walk::new(
                    crate::util::interp::Interpolation::linear(0),
                    [pos.x, pos.y, pos.z],
                    y_rot,
                    x_rot,
                )
            }),
            seen: MOVER_SWEEP.load(std::sync::atomic::Ordering::Relaxed),
        },
    );
    let mut displays = displays().lock().unwrap();
    if display {
        displays.insert(id, entities::display::Tracked::new(display_clock()));
        drop(displays);
        entity_anims().lock().unwrap().remove(&id);
    } else {
        displays.remove(&id);
    }
}

global! {
pub(crate) fn displays() -> SideMutex<HashMap<i32, entities::display::Tracked>>
}

static DISPLAY_CLOCK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn display_clock() -> u32 {
    DISPLAY_CLOCK.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn tick_display_clock() {
    DISPLAY_CLOCK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn display_data(id: i32, items: &[azalea::entity::EntityDataItem]) -> bool {
    let only_moves;
    let length = {
        let mut displays = displays().lock().unwrap();
        let Some(display) = displays.get_mut(&id) else {
            return false;
        };
        let length = display.data(items, display_clock());
        only_moves =
            display.anim().render_state(0.0).is_some() && entities::display::only_moves(items);
        length
    };
    let Some(length) = length else {
        return only_moves;
    };
    if let Some(walk) = movers()
        .lock()
        .unwrap()
        .get_mut(&id)
        .and_then(|mover| mover.walk.as_mut())
    {
        walk.pose().interp.set_interpolation_length(length);
    }
    if let Some(pose) = entity_anims()
        .lock()
        .unwrap()
        .get_mut(&id)
        .and_then(|anim| anim.pose())
    {
        pose.interp.set_interpolation_length(length);
    }
    only_moves
}

pub(crate) fn handler_for(
    id: i32,
    kind: azalea_registry::builtin::EntityKind,
    is_living: bool,
) -> Option<crate::util::interp::Interpolation> {
    let mut handler = entities::animation::interpolation_for(kind, is_living)?;
    if entities::animation::is_display(kind)
        && let Some(display) = displays().lock().unwrap().get(&id)
    {
        handler.set_interpolation_length(display.pos_rot_duration());
    }
    Some(handler)
}

pub(crate) struct Pose<'a> {
    pub interp: &'a mut crate::util::interp::Interpolation,
    pub pos: &'a mut [f64; 3],
    pub y_rot: &'a mut f32,
    pub x_rot: &'a mut f32,
    pub old: (&'a mut [f64; 3], &'a mut f32, &'a mut f32),
}

impl<'a> Pose<'a> {
    pub(crate) fn of_core(core: &'a mut crate::entities::living::LivingCore) -> Option<Pose<'a>> {
        let crate::entities::living::LivingCore {
            interp: Some(interp),
            pos,
            pos_old,
            y_rot,
            y_rot_old,
            x_rot,
            x_rot_old,
            ..
        } = core
        else {
            return None;
        };
        Some(Pose {
            interp,
            pos,
            y_rot,
            x_rot,
            old: (pos_old, y_rot_old, x_rot_old),
        })
    }

    fn interpolate_to(self, path: Option<&PositionPath>, rotation: Option<(f32, f32)>) {
        let Pose {
            interp,
            pos,
            y_rot,
            x_rot,
            old,
        } = self;
        let entity = crate::util::interp::Target {
            pos: &mut *pos,
            y_rot: &mut *y_rot,
            x_rot: &mut *x_rot,
        };
        if interp.interpolate_to(entity, path, rotation) {
            let (pos_old, y_old, x_old) = old;
            *pos_old = *pos;
            *y_old = *y_rot;
            *x_old = *x_rot;
        }
    }
}

enum EntityMove<'a> {
    Move {
        path: Option<&'a PositionPath>,
        rotation: Option<(f32, f32)>,
    },
    Sync {
        path: &'a PositionPath,
        y_rot: f32,
        x_rot: f32,
    },
    Teleport {
        change: &'a azalea_protocol::common::movements::PositionMoveRotation,
        relative: &'a azalea_protocol::common::movements::RelativeMovements,
    },
}

use azalea_protocol::packets::game::c_entity_position_sync::PositionPath;

fn calculate_absolute(
    source: ([f64; 3], f32, f32),
    change: &azalea_protocol::common::movements::PositionMoveRotation,
    relative: &azalea_protocol::common::movements::RelativeMovements,
) -> ([f64; 3], f32, f32) {
    let offset = |rel: bool, v: f64| if rel { v } else { 0.0 };
    let pos = [
        offset(relative.x, source.0[0]) + change.pos.x,
        offset(relative.y, source.0[1]) + change.pos.y,
        offset(relative.z, source.0[2]) + change.pos.z,
    ];
    let y_rot = if relative.y_rot { source.1 } else { 0.0 } + change.look_direction.y_rot();
    let x_rot = (if relative.x_rot { source.2 } else { 0.0 } + change.look_direction.x_rot())
        .clamp(-90.0, 90.0);
    (pos, y_rot, x_rot)
}

impl EntityMove<'_> {
    fn apply(&self, pose: Pose<'_>) {
        use crate::util::interp::{set_x_rot, set_y_rot};
        let Pose {
            interp,
            pos,
            y_rot,
            x_rot,
            old,
        } = pose;
        match *self {
            EntityMove::Move { path, rotation } => Pose {
                interp,
                pos,
                y_rot,
                x_rot,
                old,
            }
            .interpolate_to(path, rotation),
            EntityMove::Sync {
                path,
                y_rot: new_y,
                x_rot: new_x,
            } => {
                let end = path.end_position();
                let end = [end.x, end.y, end.z];
                if distance_sqr(*pos, end) > MAX_INTERPOLATION_DISTANCE_SQR {
                    *pos = end;
                    set_y_rot(y_rot, new_y);
                    set_x_rot(x_rot, new_x);
                    let (pos_old, y_old, x_old) = old;
                    *pos_old = end;
                    *y_old = *y_rot;
                    *x_old = *x_rot;
                } else {
                    Pose {
                        interp,
                        pos,
                        y_rot,
                        x_rot,
                        old,
                    }
                    .interpolate_to(Some(path), Some((new_y, new_x)));
                }
            }
            EntityMove::Teleport { change, relative } => {
                let current = interp.target().unwrap_or((*pos, *y_rot, *x_rot));
                let (new_pos, new_y, new_x) = calculate_absolute(current, change, relative);
                if distance_sqr(current.0, new_pos) > MAX_INTERPOLATION_DISTANCE_SQR {
                    *pos = new_pos;
                    set_y_rot(y_rot, new_y);
                    set_x_rot(x_rot, new_x);
                    let (pos_old, y_old, x_old) = old;
                    let (p, y, x) =
                        calculate_absolute((*pos_old, *y_old, *x_old), change, relative);
                    *pos_old = p;
                    *y_old = y;
                    *x_old = x;
                } else {
                    let path = PositionPath::Linear(azalea_core::position::Vec3::new(
                        new_pos[0], new_pos[1], new_pos[2],
                    ));
                    Pose {
                        interp,
                        pos,
                        y_rot,
                        x_rot,
                        old,
                    }
                    .interpolate_to(Some(&path), Some((new_y, new_x)));
                }
            }
        }
    }
}

fn apply_move(id: i32, mover: Option<&mut Mover>, m: &EntityMove<'_>) {
    if let Some(walk) = mover.and_then(|mover| mover.walk.as_mut()) {
        m.apply(walk.pose());
    }
    on_living_anim(
        id,
        |anim| {
            if let Some(pose) = anim.pose() {
                m.apply(pose);
            }
        },
        |anim| {
            if let Some(pose) = anim.pose() {
                m.apply(pose);
            }
        },
    );
}

pub(crate) fn move_entity(
    id: i32,
    delta: Option<&azalea_protocol::packets::game::c_move_entity_pos_rot::VecDelta>,
    rotation: Option<(f32, f32)>,
) {
    if id == local_entity_id() {
        return;
    }
    let driven = crate::play::riding::drives(id);
    let mut movers = movers().lock().unwrap();
    let mut mover = movers.get_mut(&id);
    let path = match (delta, mover.as_deref_mut()) {
        (Some(delta), Some(mover)) => {
            let path = delta.decode(&mover.codec);
            mover.codec.set_base(path.end_position());
            Some(path)
        }
        (Some(_), None) => return,
        (None, _) => None,
    };
    if driven {
        return;
    }
    let m = EntityMove::Move {
        path: path.as_ref(),
        rotation,
    };
    apply_move(id, mover, &m);
}

pub(crate) fn sync_entity(id: i32, path: &PositionPath, y_rot: f32, x_rot: f32) {
    if id == local_entity_id() {
        return;
    }
    let driven = crate::play::riding::drives(id);
    let mut movers = movers().lock().unwrap();
    let mut mover = movers.get_mut(&id);
    if let Some(mover) = mover.as_deref_mut() {
        mover.codec.set_base(path.end_position());
    }
    if driven || matches!(path, PositionPath::Stepped(steps) if steps.is_empty()) {
        return;
    }
    apply_move(id, mover, &EntityMove::Sync { path, y_rot, x_rot });
}

pub(crate) fn teleport_entity(
    id: i32,
    change: &azalea_protocol::common::movements::PositionMoveRotation,
    relative: &azalea_protocol::common::movements::RelativeMovements,
) {
    if id == local_entity_id() || crate::play::riding::drives(id) {
        return;
    }
    let mut movers = movers().lock().unwrap();
    apply_move(
        id,
        movers.get_mut(&id),
        &EntityMove::Teleport { change, relative },
    );
}

#[cfg(test)]
mod map_tests {
    use super::*;

    #[test]
    fn patch_rect_is_cut_to_the_map() {
        let r = patch_rect(120, 0, 20, 128);
        assert_eq!((r.x0, r.y0, r.x1, r.y1), (120, 0, 128, 128));
        assert!(patch_rect(0, 0, 0, 0).is_empty());
        assert!(patch_rect(5, 5, 1, 0).is_empty());
        let column = patch_rect(7, 0, 1, 128);
        assert_eq!((column.x0, column.x1), (7, 8));
    }
}
