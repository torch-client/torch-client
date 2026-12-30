use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering::Relaxed};

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::ecs::world::World;
use azalea::entity::indexing::EntityIdIndex;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::Sprinting;
use azalea::entity::{
    ActiveEffects, EntityDataItem, EntityDataValue, EntityMetadataItems, LookDirection, Physics,
    Position,
};
use azalea::physics::collision::world_collisions::get_block_collisions;
use azalea_core::aabb::Aabb;
use azalea_core::delta::LpVec3;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_inventory::components::{Enchantments, EquipmentSlot, EquipmentSlotGroup};
use azalea_protocol::packets::Packet;
use azalea_protocol::packets::game::c_entity_position_sync::PositionPath;
use azalea_protocol::packets::game::c_player_info_update::{ActionEnumSet, PlayerInfoEntry};
use azalea_protocol::packets::game::c_set_equipment::EquipmentSlots;
use azalea_protocol::packets::game::s_player_command::Action as PlayerCommand;
use azalea_protocol::packets::game::{
    ClientboundAddEntity, ClientboundEntityEvent, ClientboundEntityPositionSync,
    ClientboundGamePacket, ClientboundHurtAnimation, ClientboundPlayerInfoRemove,
    ClientboundPlayerInfoUpdate, ClientboundRemoveEntities, ClientboundRotateHead,
    ClientboundSetEntityData, ClientboundSetEntityMotion, ClientboundSetEquipment,
    ServerboundGamePacket,
};
use azalea_registry::builtin::{Attribute, EntityKind, ItemKind, MobEffect};
use uuid::Uuid;

use super::chat_math::{GREEN, RED, say};
use super::kill_aura::weapons::{Weapon, weapon_of};
use crate::lang::{tr, trf};
use crate::session::SharedMutex;
use crate::util::combat::{self, Defense};
use crate::util::fall::{AIR_FRICTION, DRAG, GRAVITY};
use crate::util::javarandom::JavaRandom;

const WIDTH: f64 = 0.6;
const HEIGHT: f64 = 1.8;
const FIRST_ID: i32 = -9_000_000;
const LAST_ID: i32 = -10_000_000;
const COOLDOWN: u32 = 20;
const SHIELD_DOWN: u32 = 100;
const DEATH_TICKS: u32 = 20;
const WARN_TICKS: u32 = 40;
const SERVER_REACH: f64 = 6.0;
const UUIDS: u128 = 0xfa4e_0000_0000_4000_8000_0000_0000_0000;
const WALK: f64 = 0.13;
const AIR_WALK: f64 = 0.026;
const GROUND_FRICTION: f64 = 0.6 * AIR_FRICTION;
const JUMP: f64 = 0.42;
const NEAR: f64 = 3.0;
const CLOSER: std::ops::Range<f64> = 5.0..9.5;
const CLOSER_RISE: i32 = 3;
const CLOSER_TRIES: u32 = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Still,
    Strafe,
    Circle,
    Chase,
    Run,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Armor {
    None,
    Leather,
    Chainmail,
    Iron,
    Gold,
    Diamond,
    Netherite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Health(f32),
    Totems(u32),
    Armor(Armor),
    Hold(ItemKind),
    Shield(bool),
    Motion(Motion),
    Jump(bool),
    Face(bool),
    Respawn(bool),
    Here,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Closer,
    Freecam,
}

#[derive(Clone, Debug)]
pub enum Request {
    Spawn(Option<String>),
    Remove(Option<String>),
    Rename { to: String, who: Option<String> },
    Change(Change, Option<String>),
    Place(Place, Option<String>),
    List,
}

static REQUESTS: Mutex<Vec<Request>> = Mutex::new(Vec::new());

pub fn request(r: Request) {
    REQUESTS.lock().unwrap().push(r);
}

static COUNT: AtomicUsize = AtomicUsize::new(0);
static METER: Mutex<Meter> = Mutex::new(Meter::NEW);
static EXTRA_ENDS: AtomicU32 = AtomicU32::new(0);
static BLASTS: Mutex<Vec<(Vec3, f32)>> = Mutex::new(Vec::new());

fn is_dummy(id: i32) -> bool {
    id <= FIRST_ID && id > LAST_ID
}

fn uuid_of(id: i32) -> Uuid {
    Uuid::from_u128(UUIDS | u128::from(id.unsigned_abs()))
}

pub(crate) fn owns(uuid: u128) -> bool {
    uuid & !0xffff_ffff == UUIDS
}

#[derive(Clone, Copy, Debug)]
struct Hit {
    id: i32,
    charge: u32,
    fall: f64,
    ground: bool,
    slot: u8,
    settled: u8,
    sprinting: bool,
    commands: u32,
    feet: Option<[f64; 3]>,
}

struct Meter {
    feet: Option<[f64; 3]>,
    fall: f64,
    ground: bool,
    charge: u32,
    slot: Option<u8>,
    settled: Option<u8>,
    sprinting: Option<bool>,
    commands: u32,
    kinds: [ItemKind; 9],
    last_kind: ItemKind,
    positions: u32,
    doubled: bool,
    hits: Vec<Hit>,
}

impl Meter {
    const NEW: Meter = Meter {
        feet: None,
        fall: 0.0,
        ground: true,
        charge: 0,
        slot: None,
        settled: None,
        sprinting: None,
        commands: 0,
        kinds: [ItemKind::Air; 9],
        last_kind: ItemKind::Air,
        positions: 0,
        doubled: false,
        hits: Vec::new(),
    };

    fn moved(&mut self, to: Option<Vec3>, ground: bool) {
        let dy = match (self.feet, to) {
            (Some(a), Some(b)) => b.y - a[1],
            _ => 0.0,
        };
        if ground {
            self.fall = 0.0;
        } else if dy < 0.0 {
            self.fall -= dy;
        }
        if dy > 0.0 {
            self.fall = 0.0;
        }
        self.ground = ground;
        if let Some(p) = to {
            self.feet = Some([p.x, p.y, p.z]);
            self.positions += 1;
            self.doubled |= self.positions > 1;
        }
    }

    fn read(&mut self, packet: &ServerboundGamePacket) -> bool {
        match packet {
            ServerboundGamePacket::MovePlayerPos(p) => self.moved(Some(p.pos), p.flags.on_ground),
            ServerboundGamePacket::MovePlayerPosRot(p) => {
                self.moved(Some(p.pos), p.flags.on_ground)
            }
            ServerboundGamePacket::MovePlayerRot(p) => self.moved(None, p.flags.on_ground),
            ServerboundGamePacket::MovePlayerStatusOnly(p) => self.moved(None, p.flags.on_ground),
            ServerboundGamePacket::ClientTickEnd(_) => {
                self.positions = 0;
                if EXTRA_ENDS
                    .try_update(Relaxed, Relaxed, |n| n.checked_sub(1))
                    .is_ok()
                {
                    return true;
                }
                self.charge = self.charge.saturating_add(1);
                let slot = self.slot.unwrap_or(0);
                let kind = self.kinds[usize::from(slot.min(8))];
                if kind != self.last_kind {
                    self.charge = 0;
                }
                self.last_kind = kind;
                self.settled = Some(slot);
            }
            ServerboundGamePacket::SetCarriedItem(p) if p.slot < 9 => {
                self.slot = Some(p.slot as u8)
            }
            ServerboundGamePacket::PlayerCommand(p) => {
                self.commands = self.commands.wrapping_add(1);
                match p.action {
                    PlayerCommand::StartSprinting => self.sprinting = Some(true),
                    PlayerCommand::StopSprinting => self.sprinting = Some(false),
                    _ => {}
                }
            }
            ServerboundGamePacket::Punch(_) => self.charge = 0,
            ServerboundGamePacket::Attack(p) => {
                let id = p.entity_id.0;
                if is_dummy(id) {
                    let slot = self.slot.unwrap_or(0);
                    self.hits.push(Hit {
                        id,
                        charge: self.charge,
                        fall: self.fall,
                        ground: self.ground,
                        slot,
                        settled: self.settled.unwrap_or(slot),
                        sprinting: self.sprinting.unwrap_or(false),
                        commands: self.commands,
                        feet: self.feet,
                    });
                }
                self.charge = 0;
                return !is_dummy(id);
            }
            ServerboundGamePacket::Interact(p) => return !is_dummy(p.entity_id.0),
            _ => {}
        }
        true
    }
}

fn outgoing(packet: &ServerboundGamePacket) -> bool {
    if COUNT.load(Relaxed) > 0 && !METER.lock().unwrap().read(packet) {
        return false;
    }
    #[cfg(feature = "ui_utils")]
    return super::ui_utils::filter(packet);
    #[cfg(not(feature = "ui_utils"))]
    true
}

pub fn install() {
    let _ = azalea::packet::game::set_outgoing_game_filter(outgoing);
}

pub(crate) fn extra_tick_end() {
    if COUNT.load(Relaxed) > 0 {
        EXTRA_ENDS.fetch_add(1, Relaxed);
    }
}

pub(crate) fn incoming(packet: &ClientboundGamePacket) {
    if COUNT.load(Relaxed) == 0 {
        return;
    }
    if let ClientboundGamePacket::Explode(p) = packet {
        BLASTS.lock().unwrap().push((p.center, p.radius));
    }
}

static ENDED: AtomicBool = AtomicBool::new(false);

pub(crate) fn disconnected() {
    ENDED.store(true, Relaxed);
    COUNT.store(0, Relaxed);
}

pub(crate) fn names() -> Vec<String> {
    NAMES.lock().unwrap().clone()
}

fn forget() {
    COUNT.store(0, Relaxed);
    EXTRA_ENDS.store(0, Relaxed);
    *METER.lock().unwrap() = Meter::NEW;
    BLASTS.lock().unwrap().clear();
    NAMES.lock().unwrap().clear();
}

static FAKES: Mutex<Vec<Fake>> = Mutex::new(Vec::new());
static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static NEXT_ID: AtomicI32 = AtomicI32::new(FIRST_ID);

struct Fake {
    id: i32,
    uuid: Uuid,
    name: String,
    pos: [f64; 3],
    vel: [f64; 3],
    ground: bool,
    yaw: f32,
    pitch: f32,
    health: f32,
    max_health: f32,
    absorption: f32,
    totems: u32,
    armor: Armor,
    hold: ItemKind,
    shield: bool,
    stunned: u32,
    cooldown: u32,
    last_hurt: f32,
    flash: bool,
    smashed: bool,
    motion: Motion,
    jump: bool,
    facing: bool,
    respawn: bool,
    dead: Option<u32>,
    age: u32,
}

impl Fake {
    fn new(name: String, pos: [f64; 3]) -> Fake {
        let id = NEXT_ID.fetch_sub(1, Relaxed);
        Fake {
            id,
            uuid: uuid_of(id),
            name,
            pos,
            vel: [0.0; 3],
            ground: false,
            yaw: 0.0,
            pitch: 0.0,
            health: 20.0,
            max_health: 20.0,
            absorption: 0.0,
            totems: 0,
            armor: Armor::None,
            hold: ItemKind::Air,
            shield: false,
            stunned: 0,
            cooldown: 0,
            last_hurt: 0.0,
            flash: false,
            smashed: false,
            motion: Motion::Still,
            jump: false,
            facing: true,
            respawn: true,
            dead: None,
            age: 0,
        }
    }

    fn renew(&mut self) {
        self.id = NEXT_ID.fetch_sub(1, Relaxed);
        self.uuid = uuid_of(self.id);
    }

    fn is(&self, who: &Option<String>) -> bool {
        who.as_ref()
            .is_none_or(|w| w.eq_ignore_ascii_case(&self.name))
    }

    fn blocking(&self) -> bool {
        self.shield && self.stunned == 0 && self.dead.is_none()
    }

    fn bounds(&self) -> ([f64; 3], [f64; 3]) {
        let [x, y, z] = self.pos;
        let w = WIDTH / 2.0;
        ([x - w, y, z - w], [x + w, y + HEIGHT, z + w])
    }

    fn left(&self) -> String {
        format!("{:.1}", self.health + self.absorption)
    }

    fn spawn(&self, ecs: &mut World, me: AzEntity) {
        let mut entry = PlayerInfoEntry {
            listed: true,
            ..Default::default()
        };
        entry.profile.uuid = self.uuid;
        entry.profile.name = self.name.clone();
        feed(
            ecs,
            me,
            ClientboundPlayerInfoUpdate {
                actions: ActionEnumSet {
                    add_player: true,
                    initialize_chat: false,
                    update_game_mode: true,
                    update_listed: true,
                    update_latency: true,
                    update_display_name: false,
                    update_list_order: false,
                    update_hat: false,
                },
                entries: vec![entry],
            },
        );
        feed(
            ecs,
            me,
            ClientboundAddEntity {
                id: MinecraftEntityId(self.id),
                uuid: self.uuid,
                entity_type: EntityKind::Player,
                modded_type: None,
                position: vec3(self.pos),
                movement: LpVec3::Zero,
                x_rot: pack(self.pitch),
                y_rot: pack(self.yaw),
                y_head_rot: pack(self.yaw),
                data: 0,
            },
        );
        self.send_data(ecs, me);
        self.send_equipment(ecs, me);
    }

    fn despawn(&self, ecs: &mut World, me: AzEntity) {
        feed(
            ecs,
            me,
            ClientboundRemoveEntities {
                entity_ids: vec![MinecraftEntityId(self.id)],
            },
        );
        feed(
            ecs,
            me,
            ClientboundPlayerInfoRemove {
                profile_ids: vec![self.uuid],
            },
        );
    }

    fn send_data(&self, ecs: &mut World, me: AzEntity) {
        let flags = if self.blocking() { 0x1 | 0x2 } else { 0 };
        feed(
            ecs,
            me,
            ClientboundSetEntityData {
                id: MinecraftEntityId(self.id),
                packed_items: EntityMetadataItems(vec![
                    EntityDataItem {
                        index: 8,
                        value: EntityDataValue::Byte(flags),
                    },
                    EntityDataItem {
                        index: 9,
                        value: EntityDataValue::Float(self.health.max(0.0)),
                    },
                ]),
            },
        );
    }

    fn send_equipment(&self, ecs: &mut World, me: AzEntity) {
        use ItemKind as I;
        let [head, chest, legs, feet] = match self.armor {
            Armor::None => [I::Air; 4],
            Armor::Leather => [
                I::LeatherHelmet,
                I::LeatherChestplate,
                I::LeatherLeggings,
                I::LeatherBoots,
            ],
            Armor::Chainmail => [
                I::ChainmailHelmet,
                I::ChainmailChestplate,
                I::ChainmailLeggings,
                I::ChainmailBoots,
            ],
            Armor::Iron => [
                I::IronHelmet,
                I::IronChestplate,
                I::IronLeggings,
                I::IronBoots,
            ],
            Armor::Gold => [
                I::GoldenHelmet,
                I::GoldenChestplate,
                I::GoldenLeggings,
                I::GoldenBoots,
            ],
            Armor::Diamond => [
                I::DiamondHelmet,
                I::DiamondChestplate,
                I::DiamondLeggings,
                I::DiamondBoots,
            ],
            Armor::Netherite => [
                I::NetheriteHelmet,
                I::NetheriteChestplate,
                I::NetheriteLeggings,
                I::NetheriteBoots,
            ],
        };
        let totem = self.totems > 0;
        let off = match (self.shield, totem) {
            (true, _) => I::Shield,
            (false, true) => I::TotemOfUndying,
            (false, false) => I::Air,
        };
        let main = if self.shield && totem {
            I::TotemOfUndying
        } else {
            self.hold
        };
        let slots = [
            (EquipmentSlot::Mainhand, main),
            (EquipmentSlot::Offhand, off),
            (EquipmentSlot::Feet, feet),
            (EquipmentSlot::Legs, legs),
            (EquipmentSlot::Chest, chest),
            (EquipmentSlot::Head, head),
        ];
        feed(
            ecs,
            me,
            ClientboundSetEquipment {
                entity_id: MinecraftEntityId(self.id),
                slots: EquipmentSlots {
                    slots: slots
                        .map(|(slot, kind)| (slot, ItemStack::new(kind, 1)))
                        .to_vec(),
                },
            },
        );
    }

    fn send_position(&self, ecs: &mut World, me: AzEntity) {
        let id = MinecraftEntityId(self.id);
        feed(
            ecs,
            me,
            ClientboundEntityPositionSync {
                id,
                position: PositionPath::Linear(vec3(self.pos)),
                look_direction: LookDirection::new(self.yaw, self.pitch),
                on_ground: self.ground,
            },
        );
        feed(
            ecs,
            me,
            ClientboundRotateHead {
                entity_id: id,
                y_head_rot: pack(self.yaw),
            },
        );
    }

    fn step(&mut self, world: &azalea_world::World, player: [f64; 3]) {
        let [x, y, z] = self.pos;
        if world
            .get_block_state(BlockPos::new(
                x.floor() as i32,
                y.floor() as i32,
                z.floor() as i32,
            ))
            .is_none()
        {
            self.vel = [0.0; 3];
            return;
        }
        self.age = self.age.wrapping_add(1);
        let (dx, dz) = (player[0] - x, player[2] - z);
        let away = dx.hypot(dz);
        let toward = if away > 1e-6 {
            [dx / away, dz / away]
        } else {
            [0.0, 0.0]
        };
        let side = [-toward[1], toward[0]];
        let wish = match self.motion {
            Motion::Still => [0.0; 2],
            Motion::Strafe if self.age / 20 % 2 == 0 => side,
            Motion::Strafe => [-side[0], -side[1]],
            Motion::Circle => {
                let pull = (away - NEAR).clamp(-1.0, 1.0);
                let (a, b) = (side[0] + toward[0] * pull, side[1] + toward[1] * pull);
                let n = a.hypot(b).max(1e-6);
                [a / n, b / n]
            }
            Motion::Chase if away > NEAR => toward,
            Motion::Chase => [0.0; 2],
            Motion::Run => (f64::from(self.age) / 21.0).sin_cos().into(),
        };
        if self.ground && self.jump {
            self.vel[1] = JUMP;
        }
        let push = if self.ground { WALK } else { AIR_WALK };
        self.vel[0] += wish[0] * push;
        self.vel[2] += wish[1] * push;
        let friction = if self.ground {
            GROUND_FRICTION
        } else {
            AIR_FRICTION
        };

        let (min, max) = self.bounds();
        let moved = crate::play::entity_collect::collide_box(world, min, max, self.vel);
        for i in 0..3 {
            self.pos[i] += moved[i];
        }
        let hit = [0, 1, 2].map(|i| (moved[i] - self.vel[i]).abs() > 1e-7);
        self.ground = hit[1] && self.vel[1] < 0.0;
        let walled = (hit[0] || hit[2]) && wish != [0.0; 2];
        for i in 0..3 {
            if hit[i] {
                self.vel[i] = 0.0;
            }
        }
        self.vel[0] *= friction;
        self.vel[1] = (self.vel[1] - GRAVITY) * DRAG;
        self.vel[2] *= friction;
        if walled && self.ground {
            self.vel[1] = JUMP;
        }
    }

    fn look(&mut self, eye: [f64; 3]) {
        let from = [self.pos[0], self.pos[1] + 1.62, self.pos[2]];
        let look = super::sent::look_at(from, eye);
        (self.yaw, self.pitch) = if self.facing {
            (look.yaw, look.pitch)
        } else {
            (look.yaw + 180.0, 0.0)
        };
    }

    fn knock(&mut self, power: f64, from: [f64; 3]) {
        let (dx, dz) = (self.pos[0] - from[0], self.pos[2] - from[2]);
        let n = dx.hypot(dz);
        if n < 1e-6 {
            return;
        }
        self.vel[0] = self.vel[0] / 2.0 + dx / n * power;
        self.vel[2] = self.vel[2] / 2.0 + dz / n * power;
        if self.ground {
            self.vel[1] = (self.vel[1] / 2.0 + power).min(0.4);
        }
    }

    fn covers(&self, from: [f64; 3]) -> bool {
        let d = super::sent::view_vector(super::sent::Look {
            yaw: self.yaw,
            pitch: 0.0,
        });
        d[0] * (from[0] - self.pos[0]) + d[2] * (from[2] - self.pos[2]) > 0.0
    }

    fn hurt(&mut self, damage: f32, reduce: impl Fn(f32) -> f32) -> Option<(f32, bool)> {
        let whole = self.cooldown <= 10;
        let counted = if whole {
            self.cooldown = COOLDOWN;
            self.flash = true;
            damage
        } else if damage <= self.last_hurt {
            return None;
        } else {
            damage - self.last_hurt
        };
        self.last_hurt = damage;
        let dealt = reduce(counted);
        let soaked = dealt.min(self.absorption);
        self.absorption -= soaked;
        self.health -= dealt - soaked;
        Some((dealt, whole))
    }
}

struct Striker {
    feet: [f64; 3],
    effects: f32,
    weapons: Vec<Arm>,
}

#[derive(Clone, Copy)]
struct Arm {
    damage: f32,
    delay: f32,
    mace: bool,
    axe: bool,
    sharpness: u32,
    density: u32,
    breach: u32,
}

impl Striker {
    fn read(bot: &Client, feet: [f64; 3]) -> Option<Striker> {
        let effects = bot.component::<ActiveEffects>().map_or(0.0, |fx| {
            let level = |e| fx.get_level(e).map_or(0.0, |amp| (amp + 1) as f32);
            3.0 * level(MobEffect::Strength) - 4.0 * level(MobEffect::Weakness)
        });
        let world = bot.world().ok()?;
        let (stacks, _) = hotbar(bot)?;
        let world = world.read();
        let weapons = stacks
            .iter()
            .map(|stack| {
                let total =
                    |a| combat::modifier_total(stack, EquipmentSlotGroup::Mainhand, a) as f32;
                let mut arm = Arm {
                    damage: total(Attribute::AttackDamage),
                    delay: 20.0 / (4.0 + total(Attribute::AttackSpeed)).max(0.01),
                    mace: stack.kind() == ItemKind::Mace,
                    axe: weapon_of(&item_name(stack)) == Some(Weapon::Axe),
                    sharpness: 0,
                    density: 0,
                    breach: 0,
                };
                if let Some(enchants) = stack.get_component::<Enchantments>() {
                    for (e, lvl) in &enchants.levels {
                        let lvl = (*lvl).max(0) as u32;
                        match crate::play::inventory_bridge::enchantment_name(
                            Some(&world.registries),
                            e,
                        )
                        .as_str()
                        {
                            "sharpness" => arm.sharpness = lvl,
                            "density" => arm.density = lvl,
                            "breach" => arm.breach = lvl,
                            _ => {}
                        }
                    }
                }
                arm
            })
            .collect();
        Some(Striker {
            feet,
            effects,
            weapons,
        })
    }
}

fn hotbar(bot: &Client) -> Option<(Vec<ItemStack>, u8)> {
    let inv = bot.component::<Inventory>().ok()?;
    let menu = &inv.inventory_menu;
    let first = *menu.hotbar_slots_range().start();
    let stacks = (0..9)
        .map(|i| menu.slot(first + i).cloned().unwrap_or_default())
        .collect();
    Some((stacks, inv.selected_hotbar_slot))
}

fn item_name(stack: &ItemStack) -> String {
    let id = stack.kind().to_string();
    id.strip_prefix("minecraft:")
        .map_or(id.clone(), str::to_string)
}

fn defense(id: i32) -> Defense {
    let equipment = crate::client::tracking::equipment().lock().unwrap();
    equipment
        .get(&id)
        .map_or(Defense::default(), |e| Defense::of(&e.worn, None))
}

fn strike(f: &mut Fake, hit: &Hit, by: &Striker) -> (u32, String) {
    let (arm, settled) = (
        by.weapons[usize::from(hit.slot.min(8))],
        by.weapons[usize::from(hit.settled.min(8))],
    );
    let feet = hit.feet.unwrap_or(by.feet);
    let (min, max) = f.bounds();
    let eye = [feet[0], feet[1] + 1.62, feet[2]];
    let gap: f64 = (0..3)
        .map(|i| (min[i] - eye[i]).max(eye[i] - max[i]).max(0.0).powi(2))
        .sum();
    if gap >= SERVER_REACH * SERVER_REACH {
        return (
            RED,
            trf!(
                "commands.fakeplayer.far",
                f.name,
                format!("{:.1}", gap.sqrt())
            ),
        );
    }
    let charge = ((hit.charge as f32 + 0.5) / settled.delay).clamp(0.0, 1.0);
    let base = (1.0 + settled.damage + by.effects).max(0.0);
    let magic = if arm.sharpness > 0 {
        charge * (0.5 * arm.sharpness as f32 + 0.5)
    } else {
        0.0
    };
    let full = charge > 0.9;
    let crit = full && hit.fall > 0.0 && !hit.ground && !hit.sprinting;
    let smash = arm.mace && hit.fall > 1.5;
    let fall = if arm.mace { hit.fall } else { 0.0 };
    let damage = combat::smash_hit(base, charge, crit, fall, arm.density) + magic;

    if f.blocking() && f.covers(feet) {
        if f.cooldown <= 10 {
            f.cooldown = COOLDOWN;
            f.last_hurt = 0.0;
        }
        if arm.axe {
            f.stunned = SHIELD_DOWN;
            return (GREEN, trf!("commands.fakeplayer.stunned", f.name));
        }
        return (RED, trf!("commands.fakeplayer.blocked", f.name));
    }
    let def = defense(f.id);
    let dealt = f.hurt(damage, |d| {
        combat::after_magic(
            combat::after_armor_breach(d, def.armor, def.toughness, arm.breach),
            None,
            def.melee,
        )
    });
    let Some((dealt, whole)) = dealt else {
        return (RED, trf!("commands.fakeplayer.immune", f.name));
    };
    if whole {
        f.knock(0.4, feet);
    }
    let mut m = METER.lock().unwrap();
    if hit.sprinting && full {
        f.knock(0.5, feet);
        if m.commands == hit.commands {
            m.sprinting = Some(false);
        }
    }
    if smash {
        m.fall = (m.fall - hit.fall).max(0.0);
        f.smashed = true;
    }
    drop(m);
    let mut how = String::new();
    if smash {
        how.push_str(tr!("commands.fakeplayer.smash"));
    }
    if crit {
        how.push_str(tr!("commands.fakeplayer.critical"));
    }
    let charge = format!("{:.0}", charge * 100.0);
    let (dealt, fell) = (format!("{dealt:.1}"), format!("{:.1}", hit.fall));
    (
        GREEN,
        trf!(
            "commands.fakeplayer.hit",
            f.name,
            dealt,
            charge,
            fell,
            how,
            f.left()
        ),
    )
}

fn explode(f: &mut Fake, world: &azalea_world::World, center: Vec3, power: f32) -> Option<String> {
    let at = [center.x, center.y, center.z];
    let cell = BlockPos::new(
        at[0].floor() as i32,
        at[1].floor() as i32,
        at[2].floor() as i32,
    );
    let (min, max) = f.bounds();
    let d: [f64; 3] = std::array::from_fn(|i| f.pos[i] - at[i]);
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let exposure = combat::seen_percent(&world.chunks, at, min, max, Some(cell));
    let raw = combat::blast(power, distance, exposure);
    if raw <= 0.0 {
        return None;
    }
    let raw = match crate::client::tracking::difficulty() {
        0 => raw,
        d => combat::scale_difficulty(raw, d),
    };
    let def = defense(f.id);
    let blocked = f.blocking() && f.covers(at);
    let dealt = if blocked {
        None
    } else {
        f.hurt(raw, |d| {
            combat::after_magic(
                combat::after_armor(d, def.armor, def.toughness),
                None,
                def.protection,
            )
        })
    };
    let away = [d[0], d[1] + 1.62, d[2]];
    let length = (away[0] * away[0] + away[1] * away[1] + away[2] * away[2])
        .sqrt()
        .max(1e-6);
    let push = (1.0 - distance / (f64::from(power) * 2.0)).max(0.0) * f64::from(exposure);
    for i in 0..3 {
        f.vel[i] += away[i] / length * push;
    }
    if blocked {
        return Some(trf!("commands.fakeplayer.blocked", f.name));
    }
    let (dealt, _) = dealt?;
    let (dealt, power) = (format!("{dealt:.1}"), format!("{power:.1}"));
    Some(trf!(
        "commands.fakeplayer.blast",
        f.name,
        dealt,
        power,
        f.left()
    ))
}

fn feed(ecs: &mut World, me: AzEntity, packet: impl Packet<ClientboundGamePacket>) {
    let packet = packet.into_variant();
    azalea::packet::game::process_packet(ecs, me, &packet);
    crate::client::bot::relay_packet(ecs, me, &packet);
}

fn vec3(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

fn pack(degrees: f32) -> i8 {
    (degrees * 256.0 / 360.0).floor() as i32 as i8
}

pub(crate) fn tick(bot: &Client, shared: &SharedMutex) {
    if ENDED.swap(false, Relaxed) {
        FAKES.lock().unwrap().clear();
        forget();
    }
    let requests = std::mem::take(&mut *REQUESTS.lock().unwrap());
    if requests.is_empty() && COUNT.load(Relaxed) == 0 {
        return;
    }
    if !shared.lock().unwrap().in_world {
        return;
    }
    let (Ok(world), Ok(feet), Ok(look)) = (
        bot.world(),
        bot.component::<Position>().map(|p| [p.x, p.y, p.z]),
        bot.component::<LookDirection>().map(|l| l.y_rot()),
    ) else {
        return;
    };
    let me = bot.entity;
    let mut out: Vec<(u32, String)> = Vec::new();
    let mut fakes = FAKES.lock().unwrap();

    let here = BlockPos::new(
        feet[0].floor() as i32,
        feet[1].floor() as i32,
        feet[2].floor() as i32,
    );
    let loaded = world.read().get_block_state(here).is_some();
    let gone: Vec<usize> = {
        let Ok(index) = bot.component::<EntityIdIndex>() else {
            return;
        };
        (0..fakes.len())
            .filter(|&i| {
                index
                    .get_by_minecraft_entity(MinecraftEntityId(fakes[i].id))
                    .is_none()
            })
            .collect()
    };
    if let Some((stacks, selected)) = hotbar(bot) {
        let sprinting = bot.component::<Sprinting>().is_ok_and(|s| **s);
        let mut m = METER.lock().unwrap();
        for (kind, stack) in m.kinds.iter_mut().zip(&stacks) {
            *kind = stack.kind();
        }
        m.slot.get_or_insert(selected);
        m.sprinting.get_or_insert(sprinting);
    }

    let ahead = {
        let d = super::sent::view_vector(super::sent::Look {
            yaw: look,
            pitch: 0.0,
        });
        let w = WIDTH / 2.0;
        let min = [feet[0] - w, feet[1], feet[2] - w];
        let max = [feet[0] + w, feet[1] + HEIGHT, feet[2] + w];
        let go = [d[0] * NEAR, 0.0, d[2] * NEAR];
        let moved = crate::play::entity_collect::collide_box(&world.read(), min, max, go);
        [feet[0] + moved[0], feet[1], feet[2] + moved[2]]
    };
    for i in gone {
        let f = &mut fakes[i];
        if !loaded || f.dead.is_some() {
            continue;
        }
        feed(
            &mut bot.ecs.write(),
            me,
            ClientboundPlayerInfoRemove {
                profile_ids: vec![f.uuid],
            },
        );
        f.renew();
        (f.pos, f.vel) = (ahead, [0.0; 3]);
        f.spawn(&mut bot.ecs.write(), me);
    }
    let mut rng = JavaRandom::time_seeded();
    for r in requests {
        answer(
            bot,
            &mut fakes,
            r,
            ahead,
            &mut out,
            &mut |place| match place {
                Place::Closer => closer_spot(&world.read(), feet, &mut rng),
                Place::Freecam => freecam_spot(&world.read(), super::freecam::eye()?),
            },
        );
    }

    let (hits, doubled) = {
        let mut m = METER.lock().unwrap();
        (std::mem::take(&mut m.hits), std::mem::take(&mut m.doubled))
    };
    let blasts = std::mem::take(&mut *BLASTS.lock().unwrap());
    let striker = if hits.is_empty() {
        None
    } else {
        Striker::read(bot, feet)
    };
    let eye = [feet[0], feet[1] + 1.62, feet[2]];

    for f in fakes.iter_mut() {
        let (before, shown) = (f.health, f.blocking());
        if f.dead.is_none() {
            f.stunned = f.stunned.saturating_sub(1);
            f.cooldown = f.cooldown.saturating_sub(1);
            if let Some(by) = &striker {
                let id = f.id;
                for hit in hits.iter().filter(|h| h.id == id) {
                    if f.health > 0.0 {
                        out.push(strike(f, hit, by));
                        settle(bot, f, &mut out);
                    }
                }
            }
            for &(center, power) in &blasts {
                if f.health <= 0.0 {
                    break;
                }
                let line = explode(f, &world.read(), center, power);
                if let Some(line) = line {
                    out.push((GREEN, line));
                    settle(bot, f, &mut out);
                }
            }
            f.step(&world.read(), feet);
            f.look(eye);
        }
        if std::mem::take(&mut f.smashed)
            && let Ok(v) = bot.component::<Physics>().map(|p| p.velocity)
            && let Ok(id) = bot.component::<MinecraftEntityId>().map(|id| *id)
        {
            let delta = LpVec3::from_vec3(Vec3::new(v.x, 0.01, v.z));
            feed(
                &mut bot.ecs.write(),
                me,
                ClientboundSetEntityMotion { id, delta },
            );
        }
        let mut ecs = bot.ecs.write();
        if f.health != before || f.blocking() != shown {
            f.send_data(&mut ecs, me);
        }
        if std::mem::take(&mut f.flash) {
            feed(
                &mut ecs,
                me,
                ClientboundHurtAnimation {
                    id: MinecraftEntityId(f.id),
                    yaw: 0.0,
                },
            );
        }
        match &mut f.dead {
            None => f.send_position(&mut ecs, me),
            Some(t) => *t += 1,
        }
    }

    let mut i = 0;
    while i < fakes.len() {
        if fakes[i].dead.is_none_or(|t| t <= DEATH_TICKS) {
            i += 1;
            continue;
        }
        let mut f = fakes.remove(i);
        let mut ecs = bot.ecs.write();
        f.despawn(&mut ecs, me);
        if f.respawn {
            f.renew();
            f.dead = None;
            f.pos = ahead;
            f.vel = [0.0; 3];
            f.health = f.max_health;
            f.absorption = 0.0;
            (f.stunned, f.cooldown, f.last_hurt) = (0, 0, 0.0);
            f.spawn(&mut ecs, me);
            fakes.insert(i, f);
            i += 1;
        }
    }

    COUNT.store(fakes.len(), Relaxed);
    *NAMES.lock().unwrap() = fakes.iter().map(|f| f.name.clone()).collect();
    let empty = fakes.is_empty();
    drop(fakes);
    if empty {
        forget();
    }

    static WARN: AtomicUsize = AtomicUsize::new(0);
    let wait = WARN.load(Relaxed);
    if doubled && wait == 0 {
        WARN.store(WARN_TICKS as usize, Relaxed);
        out.push((RED, tr!("commands.fakeplayer.doubled").to_string()));
    } else if wait > 0 {
        WARN.store(wait - 1, Relaxed);
    }
    for (color, line) in out {
        say(shared, color, line);
    }
}

fn settle(bot: &Client, f: &mut Fake, out: &mut Vec<(u32, String)>) {
    if f.health > 0.0 {
        return;
    }
    let id = MinecraftEntityId(f.id);
    let mut ecs = bot.ecs.write();
    if f.totems > 0 {
        f.totems -= 1;
        f.health = 1.0;
        f.absorption = 8.0;
        feed(
            &mut ecs,
            bot.entity,
            ClientboundEntityEvent {
                entity_id: id,
                event_id: 35,
            },
        );
        f.send_equipment(&mut ecs, bot.entity);
        out.push((RED, trf!("commands.fakeplayer.popped", f.name, f.totems)));
    } else {
        f.dead = Some(0);
        feed(
            &mut ecs,
            bot.entity,
            ClientboundEntityEvent {
                entity_id: id,
                event_id: 3,
            },
        );
        out.push((GREEN, trf!("commands.fakeplayer.died", f.name)));
    }
}

fn fits(world: &azalea_world::World, pos: [f64; 3]) -> bool {
    let [x, y, z] = pos;
    if world
        .get_block_state(BlockPos::new(
            x.floor() as i32,
            y.floor() as i32,
            z.floor() as i32,
        ))
        .is_none()
    {
        return false;
    }
    let w = WIDTH / 2.0;
    let body = Aabb {
        min: Vec3::new(x - w, y, z - w),
        max: Vec3::new(x + w, y + HEIGHT, z + w),
    };
    get_block_collisions(world, &body).is_empty()
}

fn closer_spot(
    world: &azalea_world::World,
    feet: [f64; 3],
    rng: &mut JavaRandom,
) -> Option<[f64; 3]> {
    let w = WIDTH / 2.0;
    for _ in 0..CLOSER_TRIES {
        let angle = rng.next_f64() * std::f64::consts::TAU;
        let away = CLOSER.start + rng.next_f64() * (CLOSER.end - CLOSER.start);
        let (x, z) = (feet[0] + angle.cos() * away, feet[2] + angle.sin() * away);
        for rise in (0..=CLOSER_RISE).flat_map(|r| [r, -r]) {
            let y = feet[1].floor() + f64::from(rise);
            let cell = BlockPos::new(x.floor() as i32, y as i32, z.floor() as i32);
            let dry = world.get_fluid_state(cell).is_some_and(|f| f.amount == 0);
            if !dry || !fits(world, [x, y, z]) {
                continue;
            }
            let (min, max) = ([x - w, y, z - w], [x + w, y + HEIGHT, z + w]);
            let drop =
                crate::play::entity_collect::collide_box(world, min, max, [0.0, -1.0, 0.0])[1];
            if drop > -1.0 {
                return Some([x, y + drop, z]);
            }
        }
    }
    None
}

fn freecam_spot(world: &azalea_world::World, eye: [f64; 3]) -> Option<[f64; 3]> {
    let [x, y, z] = eye;
    [y - 1.62, y.floor(), y]
        .map(|y| [x, y, z])
        .into_iter()
        .find(|&p| fits(world, p))
}

fn answer(
    bot: &Client,
    fakes: &mut Vec<Fake>,
    r: Request,
    ahead: [f64; 3],
    out: &mut Vec<(u32, String)>,
    spot: &mut dyn FnMut(Place) -> Option<[f64; 3]>,
) {
    let me = bot.entity;
    let found = |fakes: &[Fake], who: &Option<String>| fakes.iter().any(|f| f.is(who));
    let none = || (RED, tr!("commands.fakeplayer.none").to_string());
    match r {
        Request::Spawn(name) => {
            let name = name.unwrap_or_else(|| {
                let taken = |n: &str| fakes.iter().any(|f| f.name.eq_ignore_ascii_case(n));
                (1..)
                    .map(|i| format!("Dummy{i}"))
                    .find(|n| !taken(n))
                    .unwrap_or_default()
            });
            if fakes.iter().any(|f| f.name.eq_ignore_ascii_case(&name)) {
                out.push((RED, trf!("commands.fakeplayer.taken", name)));
                return;
            }
            let f = Fake::new(name, ahead);
            f.spawn(&mut bot.ecs.write(), me);
            out.push((GREEN, trf!("commands.fakeplayer.spawned", f.name)));
            fakes.push(f);
            COUNT.store(fakes.len(), Relaxed);
        }
        Request::Remove(who) => {
            if !found(fakes, &who) {
                return out.push(none());
            }
            let mut ecs = bot.ecs.write();
            fakes.retain(|f| {
                if !f.is(&who) {
                    return true;
                }
                f.despawn(&mut ecs, me);
                out.push((GREEN, trf!("commands.fakeplayer.removed", f.name)));
                false
            });
        }
        Request::Rename { to, who } => {
            let Some(i) = fakes.iter().position(|f| f.is(&who)) else {
                return out.push(none());
            };
            if fakes
                .iter()
                .enumerate()
                .any(|(j, f)| j != i && f.name.eq_ignore_ascii_case(&to))
            {
                return out.push((RED, trf!("commands.fakeplayer.taken", to)));
            }
            let f = &mut fakes[i];
            let old = std::mem::replace(&mut f.name, to);
            if f.dead.is_none() {
                let mut ecs = bot.ecs.write();
                f.despawn(&mut ecs, me);
                f.renew();
                f.spawn(&mut ecs, me);
            }
            out.push((GREEN, trf!("commands.fakeplayer.renamed", old, f.name)));
        }
        Request::Change(change, who) => {
            if !found(fakes, &who) {
                return out.push(none());
            }
            let mut ecs = bot.ecs.write();
            for f in fakes.iter_mut().filter(|f| f.is(&who)) {
                match change {
                    Change::Health(h) => (f.max_health, f.health, f.absorption) = (h, h, 0.0),
                    Change::Totems(n) => f.totems = n,
                    Change::Armor(a) => f.armor = a,
                    Change::Hold(kind) => f.hold = kind,
                    Change::Shield(on) => (f.shield, f.stunned) = (on, 0),
                    Change::Motion(m) => f.motion = m,
                    Change::Jump(on) => f.jump = on,
                    Change::Face(toward) => f.facing = toward,
                    Change::Respawn(on) => f.respawn = on,
                    Change::Here => (f.pos, f.vel) = (ahead, [0.0; 3]),
                }
                if f.dead.is_none() {
                    f.send_data(&mut ecs, me);
                    f.send_equipment(&mut ecs, me);
                }
                out.push((GREEN, trf!("commands.fakeplayer.changed", f.name)));
            }
        }
        Request::Place(place, who) => {
            let failed = || match place {
                Place::Freecam if super::freecam::eye().is_none() => {
                    (RED, tr!("commands.fakeplayer.no_freecam").to_string())
                }
                _ => (RED, tr!("commands.fakeplayer.no_spot").to_string()),
            };
            if !found(fakes, &who) {
                return match spot(place) {
                    Some(pos) => answer(bot, fakes, Request::Spawn(who), pos, out, spot),
                    None => out.push(failed()),
                };
            }
            for f in fakes.iter_mut().filter(|f| f.is(&who)) {
                let Some(pos) = spot(place) else {
                    return out.push(failed());
                };
                (f.pos, f.vel) = (pos, [0.0; 3]);
                out.push((GREEN, trf!("commands.fakeplayer.changed", f.name)));
            }
        }
        Request::List => {
            if fakes.is_empty() {
                return out.push(none());
            }
            for f in fakes.iter() {
                out.push((
                    GREEN,
                    trf!("commands.fakeplayer.line", f.name, f.left(), f.totems),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fall_counts_down_moves_and_a_rise_clears_it() {
        let mut m = Meter::NEW;
        m.moved(Some(Vec3::new(0.0, 70.0, 0.0)), false);
        m.moved(Some(Vec3::new(0.0, 67.0, 0.0)), false);
        assert_eq!(m.fall, 3.0);
        m.moved(Some(Vec3::new(0.0, 80.0, 0.0)), false);
        assert_eq!(m.fall, 0.0);
        m.moved(Some(Vec3::new(0.0, 70.0, 0.0)), false);
        assert_eq!(m.fall, 10.0);
        m.moved(None, true);
        assert_eq!(m.fall, 0.0);
    }

    #[test]
    fn the_cooldown_only_lets_a_harder_hit_through() {
        let mut f = Fake::new("Dummy".into(), [0.0; 3]);
        assert_eq!(f.hurt(5.0, |d| d), Some((5.0, true)));
        assert_eq!(f.hurt(4.0, |d| d), None);
        assert_eq!(f.hurt(8.0, |d| d), Some((3.0, false)));
        assert_eq!(f.health, 12.0);
    }
}
