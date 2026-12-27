use std::io::{self, Cursor, Write};

use azalea_buf::{AzBuf, AzBufVar, BufReadError};
use azalea_chat::FormattedText;
use azalea_core::{
    direction::Direction,
    position::{BlockPos, GlobalPos, Vec3f32},
};
use azalea_inventory::{
    ItemStack,
    components::{self, DyeColor},
};
use azalea_registry::builtin::{VillagerKind, VillagerProfession};
use derive_more::Deref;
use tracing::trace;
use uuid::Uuid;

use crate::particle::Particle;

#[derive(Clone, Debug, Deref, PartialEq)]
pub struct EntityMetadataItems(pub Vec<EntityDataItem>);

#[derive(Clone, Debug, PartialEq)]
pub struct EntityDataItem {
    pub index: u8,
    pub value: EntityDataValue,
}

impl AzBuf for EntityMetadataItems {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let mut metadata = Vec::new();
        loop {
            let id = u8::azalea_read(buf)?;
            if id == 0xff {
                break;
            }
            let value = EntityDataValue::azalea_read(buf)?;
            trace!("{value:?}");
            metadata.push(EntityDataItem { index: id, value });
        }
        Ok(EntityMetadataItems(metadata))
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        for item in &self.0 {
            item.index.azalea_write(buf)?;
            item.value.azalea_write(buf)?;
        }
        0xffu8.azalea_write(buf)?;
        Ok(())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq)]
pub enum EntityDataValue {
    Byte(u8),
    Int(#[var] i32),
    Long(#[var] i64),
    Float(f32),
    String(Box<str>),
    FormattedText(Box<FormattedText>),
    OptionalFormattedText(Option<Box<FormattedText>>),
    ItemStack(ItemStack),
    Boolean(bool),
    Rotations(Rotations),
    BlockPos(BlockPos),
    OptionalBlockPos(Option<BlockPos>),
    Direction(Direction),
    OptionalLivingEntityReference(Option<Uuid>),
    BlockState(azalea_block::BlockState),
    OptionalBlockState(azalea_block::BlockState),
    Particle(Particle),
    Particles(Box<[Particle]>),
    VillagerData(VillagerData),
    OptionalUnsignedInt(OptionalUnsignedInt),
    Pose(Pose),
    CatVariant(azalea_registry::data::CatVariant),
    CatSoundVariant(azalea_registry::data::CatSoundVariant),
    CowVariant(azalea_registry::data::CowVariant),
    CowSoundVariant(azalea_registry::data::CowSoundVariant),
    WolfVariant(azalea_registry::data::WolfVariant),
    WolfSoundVariant(azalea_registry::data::WolfSoundVariant),
    FrogVariant(azalea_registry::data::FrogVariant),
    PigVariant(azalea_registry::data::PigVariant),
    PigSoundVariant(azalea_registry::data::PigSoundVariant),
    ChickenVariant(azalea_registry::data::ChickenVariant),
    ChickenSoundVariant(azalea_registry::data::ChickenSoundVariant),
    ZombieNautilusVariant(azalea_registry::data::ZombieNautilusVariant),
    OptionalGlobalPos(Option<Box<GlobalPos>>),
    PaintingVariant(PaintingVariantHolder),
    SnifferState(SnifferStateKind),
    ArmadilloState(ArmadilloStateKind),
    CopperGolemState(CopperGolemStateKind),
    WeatheringCopperState(WeatheringCopperStateKind),
    Vector3(Vec3f32),
    Quaternion(Quaternion),
    ResolvableProfile(components::Profile),
    HumanoidArm(HumanoidArm),
    DyeColor(DyeColor),
}

const _: () = assert!(size_of::<EntityDataValue>() == 24);

macro_rules! into_variant {
    ($($method:ident => $variant:ident($inner:ty)),* $(,)?) => {
        impl EntityDataValue {
            $(pub fn $method(self) -> Result<$inner, Self> {
                match self {
                    Self::$variant(value) => Ok(value),
                    other => Err(other),
                }
            })*
        }
    };
}

into_variant! {
    into_byte => Byte(u8),
    into_int => Int(i32),
    into_long => Long(i64),
    into_float => Float(f32),
    into_string => String(Box<str>),
    into_formatted_text => FormattedText(Box<FormattedText>),
    into_optional_formatted_text => OptionalFormattedText(Option<Box<FormattedText>>),
    into_item_stack => ItemStack(ItemStack),
    into_boolean => Boolean(bool),
    into_rotations => Rotations(Rotations),
    into_block_pos => BlockPos(BlockPos),
    into_optional_block_pos => OptionalBlockPos(Option<BlockPos>),
    into_direction => Direction(Direction),
    into_optional_living_entity_reference => OptionalLivingEntityReference(Option<Uuid>),
    into_block_state => BlockState(azalea_block::BlockState),
    into_optional_block_state => OptionalBlockState(azalea_block::BlockState),
    into_particle => Particle(Particle),
    into_particles => Particles(Box<[Particle]>),
    into_villager_data => VillagerData(VillagerData),
    into_optional_unsigned_int => OptionalUnsignedInt(OptionalUnsignedInt),
    into_pose => Pose(Pose),
    into_cat_variant => CatVariant(azalea_registry::data::CatVariant),
    into_cat_sound_variant => CatSoundVariant(azalea_registry::data::CatSoundVariant),
    into_cow_variant => CowVariant(azalea_registry::data::CowVariant),
    into_cow_sound_variant => CowSoundVariant(azalea_registry::data::CowSoundVariant),
    into_wolf_variant => WolfVariant(azalea_registry::data::WolfVariant),
    into_wolf_sound_variant => WolfSoundVariant(azalea_registry::data::WolfSoundVariant),
    into_frog_variant => FrogVariant(azalea_registry::data::FrogVariant),
    into_pig_variant => PigVariant(azalea_registry::data::PigVariant),
    into_pig_sound_variant => PigSoundVariant(azalea_registry::data::PigSoundVariant),
    into_chicken_variant => ChickenVariant(azalea_registry::data::ChickenVariant),
    into_chicken_sound_variant => ChickenSoundVariant(azalea_registry::data::ChickenSoundVariant),
    into_zombie_nautilus_variant => ZombieNautilusVariant(azalea_registry::data::ZombieNautilusVariant),
    into_optional_global_pos => OptionalGlobalPos(Option<Box<GlobalPos>>),
    into_painting_variant => PaintingVariant(PaintingVariantHolder),
    into_sniffer_state => SnifferState(SnifferStateKind),
    into_armadillo_state => ArmadilloState(ArmadilloStateKind),
    into_copper_golem_state => CopperGolemState(CopperGolemStateKind),
    into_weathering_copper_state => WeatheringCopperState(WeatheringCopperStateKind),
    into_vector3 => Vector3(Vec3f32),
    into_quaternion => Quaternion(Quaternion),
    into_resolvable_profile => ResolvableProfile(components::Profile),
    into_humanoid_arm => HumanoidArm(HumanoidArm),
    into_dye_color => DyeColor(DyeColor),
}

pub type PaintingVariantHolder = azalea_registry::Holder<
    azalea_registry::data::PaintingVariant,
    Box<components::PaintingVariantData>,
>;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct OptionalUnsignedInt(pub Option<u32>);

#[derive(AzBuf, Clone, Debug, PartialEq, Default)]
pub struct Quaternion {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum ArmadilloStateKind {
    #[default]
    Idle,
    Rolling,
    Scared,
    Unrolling,
}

impl AzBuf for OptionalUnsignedInt {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let val = u32::azalea_read_var(buf)?;
        Ok(OptionalUnsignedInt(if val == 0 {
            None
        } else {
            Some(val - 1)
        }))
    }
    fn azalea_write(&self, buf: &mut impl Write) -> io::Result<()> {
        match self.0 {
            Some(val) => (val + 1).azalea_write_var(buf),
            None => 0u32.azalea_write_var(buf),
        }
    }
}

#[derive(AzBuf, Clone, Debug, Default, PartialEq)]
pub struct Rotations {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[cfg_attr(feature = "bevy_ecs", derive(bevy_ecs::component::Component))]
#[derive(AzBuf, Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Pose {
    #[default]
    Standing = 0,
    FallFlying,
    Sleeping,
    Swimming,
    SpinAttack,
    Crouching,
    LongJumping,
    Dying,
    Croaking,
    UsingTongue,
    Sitting,
    Roaring,
    Sniffing,
    Emerging,
    Digging,
    Sliding,
    Shooting,
    Inhaling,
}

#[derive(AzBuf, Clone, Debug, PartialEq)]
pub struct VillagerData {
    pub kind: VillagerKind,
    pub profession: VillagerProfession,
    #[var]
    pub level: u32,
}

#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum SnifferStateKind {
    #[default]
    Idling,
    FeelingHappy,
    Scenting,
    Sniffing,
    Searching,
    Digging,
    Rising,
}

#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum CopperGolemStateKind {
    #[default]
    Idle,
    GettingItem,
    GettingNoItem,
    DroppingItem,
    DroppingNoItem,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum WeatheringCopperStateKind {
    #[default]
    Unaffected,
    Exposed,
    Weathered,
    Oxidized,
}

#[derive(AzBuf, Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HumanoidArm {
    Left = 0,
    #[default]
    Right = 1,
}
