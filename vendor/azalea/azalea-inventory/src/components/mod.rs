mod profile;
mod typed;

use core::f64;
use std::{
    any::Any,
    collections::HashMap,
    fmt::{self, Debug, Display},
    io::{self, Cursor},
    mem::ManuallyDrop,
};

use azalea_buf::{AzBuf, AzBufVar, BufReadError, BufReadErrorRepr};
use azalea_chat::FormattedText;
use azalea_core::{
    attribute_modifier_operation::AttributeModifierOperation,
    checksum::{Checksum, get_checksum},
    codec_utils::*,
    filterable::Filterable,
    position::GlobalPos,
    registry_holder::RegistryHolder,
    sound::CustomSound,
};
use azalea_registry::{
    Holder, HolderSet,
    builtin::{
        Attribute, BlockKind, DataComponentKind, EntityKind, ItemKind, MobEffect, Potion,
        SoundEvent, VillagerKind,
    },
    data::{self, BannerPatternKind, DamageKind, Enchantment, TrimMaterial, TrimPattern},
    identifier::Identifier,
};
pub use profile::*;
pub use typed::*;
use serde::{Serialize, Serializer, ser::SerializeMap};
use simdnbt::owned::{Nbt, NbtCompound};
use tracing::trace;

use crate::{ItemStack, item::consume_effect::ConsumeEffect};

pub trait DataComponentTrait:
    Send + Sync + Any + Clone + Serialize + Into<DataComponentUnion>
{
    const KIND: DataComponentKind;
}

pub trait EncodableDataComponent: Send + Sync + Any + Debug {
    fn encode(&self, buf: &mut Vec<u8>) -> io::Result<()>;
    fn crc_hash(&self, registries: &RegistryHolder) -> Checksum;
    fn clone(&self) -> Box<dyn EncodableDataComponent>;
    fn eq(&self, other: &dyn EncodableDataComponent) -> bool;
}

impl<T> EncodableDataComponent for T
where
    T: DataComponentTrait + Clone + AzBuf + PartialEq + Debug,
{
    fn encode(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.azalea_write(buf)
    }
    fn crc_hash(&self, registries: &RegistryHolder) -> Checksum {
        get_checksum(self, registries).expect("serializing data components should always succeed")
    }
    fn clone(&self) -> Box<dyn EncodableDataComponent> {
        let cloned = self.clone();
        Box::new(cloned)
    }
    fn eq(&self, other: &dyn EncodableDataComponent) -> bool {
        let other_any: &dyn Any = other;
        match other_any.downcast_ref::<T>() {
            Some(other) => self == other,
            _ => false,
        }
    }
}

#[macro_export]
macro_rules! define_data_components {
    ( $( $x:ident ),* $(,)? ) => {
        #[allow(non_snake_case)]
        pub union DataComponentUnion {
            $( $x: ManuallyDrop<$x>, )*
        }
        impl DataComponentUnion {
            pub unsafe fn serialize_entry_as<S: SerializeMap>(
                &self,
                serializer: &mut S,
                kind: DataComponentKind,
            ) -> Result<(), S::Error> {
                match kind {
                    $( DataComponentKind::$x => { unsafe { serializer.serialize_entry(&kind, &*self.$x) } }, )*
                }
            }
            pub unsafe fn serialize_as<S: Serializer>(
                &self,
                serializer: S,
                kind: DataComponentKind,
            ) -> Result<S::Ok, S::Error> {
                match kind {
                    $( DataComponentKind::$x => { unsafe { (&*self.$x).serialize(serializer) } }, )*
                }
            }
            pub unsafe fn drop_as(&mut self, kind: DataComponentKind) {
                match kind {
                    $( DataComponentKind::$x => { unsafe { ManuallyDrop::drop(&mut self.$x) } }, )*
                }
            }
            pub unsafe fn as_kind(&self, kind: DataComponentKind) -> &dyn EncodableDataComponent {
                match kind {
                    $( DataComponentKind::$x => { unsafe { &**(&self.$x as &ManuallyDrop<dyn EncodableDataComponent>) } }, )*
                }
            }
            pub fn azalea_read_as(
                kind: DataComponentKind,
                buf: &mut Cursor<&[u8]>,
            ) -> Result<Self, BufReadError> {
                trace!("Reading data component {kind}");

                Ok(match kind {
                    $( DataComponentKind::$x => {
                        let v = $x::azalea_read(buf)?;
                        Self { $x: ManuallyDrop::new(v) }
                    }, )*
                })
            }
            pub unsafe fn azalea_write_as(
                &self,
                kind: DataComponentKind,
                buf: &mut impl std::io::Write,
            ) -> io::Result<()> {
                let mut value = Vec::new();
                match kind {
                    $( DataComponentKind::$x => unsafe { self.$x.encode(&mut value)? }, )*
                };
                buf.write_all(&value)?;

                Ok(())
            }
            pub unsafe fn clone_as(
                &self,
                kind: DataComponentKind,
            ) -> Self {
                match kind {
                    $( DataComponentKind::$x => {
                        Self { $x: unsafe { self.$x.clone() } }
                    }, )*
                }
            }
            pub unsafe fn eq_as(
                &self,
                other: &Self,
                kind: DataComponentKind,
            ) -> bool {
                match kind {
                    $( DataComponentKind::$x => unsafe { self.$x.eq(&other.$x) }, )*
                }
            }
        }
        $(
            impl From<$x> for DataComponentUnion {
                fn from(value: $x) -> Self {
                    DataComponentUnion { $x: ManuallyDrop::new(value) }
                }
            }
        )*

        $(
            impl DataComponentTrait for $x {
                const KIND: DataComponentKind = DataComponentKind::$x;
            }
        )*
    };
}

define_data_components!(
    CustomData,
    MaxStackSize,
    MaxDamage,
    Damage,
    Unbreakable,
    CustomName,
    ItemName,
    ItemModel,
    Lore,
    Rarity,
    Enchantments,
    CanPlaceOn,
    CanBreak,
    AttributeModifiers,
    CustomModelData,
    TooltipDisplay,
    DispenseBehavior,
    RepairCost,
    CreativeSlotLock,
    EnchantmentGlintOverride,
    IntangibleProjectile,
    Food,
    Consumable,
    UseRemainder,
    UseCooldown,
    DamageResistant,
    Tool,
    Weapon,
    Enchantable,
    Equippable,
    Repairable,
    Glider,
    TooltipStyle,
    DeathProtection,
    BlocksAttacks,
    StoredEnchantments,
    DyedColor,
    MapId,
    MapDecorations,
    MapPostProcessing,
    ChargedProjectiles,
    BundleContents,
    PotionContents,
    PotionDurationScale,
    SuspiciousStewEffects,
    WritableBookContent,
    WrittenBookContent,
    Trim,
    DebugStickState,
    EntityData,
    BucketEntityData,
    BlockEntityData,
    Instrument,
    ProvidesTrimMaterial,
    OminousBottleAmplifier,
    JukeboxPlayable,
    ProvidesBannerPatterns,
    Recipes,
    LodestoneTracker,
    FireworkExplosion,
    Fireworks,
    Profile,
    NoteBlockSound,
    BannerPatterns,
    BaseColor,
    PotDecorations,
    Container,
    BlockState,
    Bees,
    Lock,
    ContainerLoot,
    BreakSound,
    VillagerVariant,
    WolfVariant,
    WolfSoundVariant,
    WolfCollar,
    FoxVariant,
    SalmonSize,
    ParrotVariant,
    TropicalFishPattern,
    TropicalFishBaseColor,
    TropicalFishPatternColor,
    MooshroomVariant,
    RabbitVariant,
    PigVariant,
    CowVariant,
    ChickenVariant,
    FrogVariant,
    HorseVariant,
    PaintingVariant,
    LlamaVariant,
    AxolotlVariant,
    CatVariant,
    CatCollar,
    SheepColor,
    ShulkerColor,
    UseEffects,
    MinimumAttackCharge,
    DamageType,
    PiercingWeapon,
    KineticWeapon,
    ZombieNautilusVariant,
    AttackRange,
    AdditionalTradeCost,
    Dye,
    PigSoundVariant,
    CowSoundVariant,
    ChickenSoundVariant,
    CatSoundVariant,
    SulfurCubeContent,
    BlockTransformer,
    ProvidesPotteryPattern,
    AttackAnimation,
    InteractAnimation,
    VillagerFood,
    Compostable,
    CookingFuel,
    BrewingFuel,
    MobVisibility,
    SignTextFront,
    SignTextBack,
    Waxed,
    CushionColor,
);

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CustomData {
    pub nbt: Nbt,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MaxStackSize {
    #[var]
    pub count: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MaxDamage {
    #[var]
    pub amount: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Damage {
    #[var]
    pub amount: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Unbreakable;

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CustomName {
    pub name: FormattedText,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ItemName {
    pub name: FormattedText,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Lore {
    pub lines: Vec<FormattedText>,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

#[derive(AzBuf, Clone, Default, PartialEq, Serialize, Debug)]
#[serde(transparent)]
pub struct Enchantments {
    #[var]
    pub levels: HashMap<Enchantment, i32>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub enum BlockStateValueMatcher {
    Range {
        min: Option<String>,
        max: Option<String>,
    },
    Exact {
        value: String,
    },
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BlockStatePropertyMatcher {
    pub name: String,
    pub value_matcher: BlockStateValueMatcher,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BlockPredicate {
    #[serde(skip_serializing_if = "is_default")]
    pub blocks: Option<HolderSet<BlockKind, Identifier>>,
    #[serde(skip_serializing_if = "is_default")]
    pub properties: Option<Vec<BlockStatePropertyMatcher>>,
    #[serde(skip_serializing_if = "is_default")]
    pub nbt: Option<NbtCompound>,
    #[serde(skip)]
    pub components: DataComponentMatchers,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AdventureModePredicate {
    #[serde(serialize_with = "flatten_array")]
    pub predicates: Vec<BlockPredicate>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CanPlaceOn {
    pub predicate: AdventureModePredicate,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CanBreak {
    pub predicate: AdventureModePredicate,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentSlotGroup {
    Any,
    Mainhand,
    Offhand,
    Hand,
    Feet,
    Legs,
    Chest,
    Head,
    Armor,
    Body,
    Saddle,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct AttributeModifier {
    pub id: Identifier,
    pub amount: f64,
    pub operation: AttributeModifierOperation,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct AttributeModifiersEntry {
    #[serde(rename = "type")]
    pub kind: Attribute,
    #[serde(flatten)]
    pub modifier: AttributeModifier,
    pub slot: EquipmentSlotGroup,
    #[serde(skip_serializing_if = "is_default")]
    pub display: AttributeModifierDisplay,
}

#[derive(AzBuf, Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AttributeModifiers {
    pub modifiers: Vec<AttributeModifiersEntry>,
}

#[derive(AzBuf, Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AttributeModifierDisplay {
    #[default]
    Default,
    Hidden,
    Override {
        text: FormattedText,
    },
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct CustomModelData {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub floats: Vec<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub strings: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<i32>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct RepairCost {
    #[var]
    pub cost: u32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct CreativeSlotLock;

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct EnchantmentGlintOverride {
    pub show_glint: bool,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct IntangibleProjectile {
    pub nbt: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct MobEffectDetails {
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub amplifier: i32,
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub duration: i32,
    #[serde(skip_serializing_if = "is_default")]
    pub ambient: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub show_particles: bool,
    pub show_icon: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub hidden_effect: Option<Box<MobEffectDetails>>,
}
impl MobEffectDetails {
    pub const fn new() -> Self {
        MobEffectDetails {
            amplifier: 0,
            duration: 0,
            ambient: false,
            show_particles: true,
            show_icon: true,
            hidden_effect: None,
        }
    }
}
impl Default for MobEffectDetails {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct MobEffectInstance {
    pub id: MobEffect,
    #[serde(flatten)]
    pub details: MobEffectDetails,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct PossibleEffect {
    pub effect: MobEffectInstance,
    pub probability: f32,
}

#[derive(AzBuf, Clone, Debug, Default, PartialEq, Serialize)]
pub struct Food {
    #[var]
    pub nutrition: i32,
    pub saturation: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub can_always_eat: bool,
}

impl Food {
    pub const fn new() -> Self {
        Food {
            nutrition: 0,
            saturation: 0.,
            can_always_eat: false,
        }
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct ToolRule {
    pub blocks: HolderSet<BlockKind, Identifier>,
    #[serde(skip_serializing_if = "is_default")]
    pub speed: Option<f32>,
    #[serde(skip_serializing_if = "is_default")]
    pub correct_for_drops: Option<bool>,
}
impl ToolRule {
    pub const fn new() -> Self {
        ToolRule {
            blocks: HolderSet::Direct { contents: vec![] },
            speed: None,
            correct_for_drops: None,
        }
    }
}
impl Default for ToolRule {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Tool {
    #[serde(serialize_with = "flatten_array")]
    pub rules: Vec<ToolRule>,
    #[serde(skip_serializing_if = "is_default")]
    pub default_mining_speed: f32,
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub damage_per_block: i32,
    #[serde(skip_serializing_if = "is_default")]
    pub can_destroy_blocks_in_creative: bool,
}

impl Tool {
    pub const fn new() -> Self {
        Tool {
            rules: vec![],
            default_mining_speed: 1.,
            damage_per_block: 1,
            can_destroy_blocks_in_creative: true,
        }
    }
}
impl Default for Tool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct StoredEnchantments {
    #[var]
    pub enchantments: HashMap<Enchantment, i32>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DyedColor {
    pub rgb: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MapId {
    #[var]
    pub id: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MapDecorations {
    pub decorations: NbtCompound,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
pub enum MapPostProcessing {
    Lock,
    Scale,
}

fn read_templates(buf: &mut Cursor<&[u8]>, optional: bool) -> Result<Vec<ItemStack>, BufReadError> {
    let len = u32::azalea_read_var(buf)? as usize;
    let mut items = Vec::with_capacity(len.min(256));
    for _ in 0..len {
        items.push(if optional && !bool::azalea_read(buf)? {
            ItemStack::Empty
        } else {
            ItemStack::read_template(buf)?
        });
    }
    Ok(items)
}

fn write_templates(items: &[ItemStack], buf: &mut impl io::Write, optional: bool) -> io::Result<()> {
    (items.len() as u32).azalea_write_var(buf)?;
    for item in items {
        if optional {
            let present = item.is_present();
            present.azalea_write(buf)?;
            if !present {
                continue;
            }
        }
        item.write_template(buf)?;
    }
    Ok(())
}

macro_rules! template_list {
    ($ty:ident, $optional:literal) => {
        impl AzBuf for $ty {
            fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
                Ok(Self { items: read_templates(buf, $optional)? })
            }
            fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
                write_templates(&self.items, buf, $optional)
            }
        }
    };
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ChargedProjectiles {
    pub items: Vec<ItemStack>,
}
template_list!(ChargedProjectiles, false);

#[derive(Clone, Debug, Serialize)]
#[serde(transparent)]
pub struct BundleContents {
    pub items: Vec<ItemStack>,
    #[serde(skip)]
    pub selected_item: i32,
}
impl PartialEq for BundleContents {
    fn eq(&self, other: &Self) -> bool {
        self.items == other.items
    }
}
impl AzBuf for BundleContents {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(Self {
            items: read_templates(buf, false)?,
            selected_item: crate::bundle::NO_SELECTED_ITEM,
        })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        write_templates(&self.items, buf, false)
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct PotionContents {
    #[serde(skip_serializing_if = "is_default")]
    pub potion: Option<Potion>,
    #[serde(skip_serializing_if = "is_default")]
    pub custom_color: Option<i32>,
    #[serde(skip_serializing_if = "is_default")]
    pub custom_effects: Vec<MobEffectInstance>,
    #[serde(skip_serializing_if = "is_default")]
    pub custom_name: Option<String>,
}

impl PotionContents {
    pub const fn new() -> Self {
        PotionContents {
            potion: None,
            custom_color: None,
            custom_effects: vec![],
            custom_name: None,
        }
    }
}
impl Default for PotionContents {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct SuspiciousStewEffect {
    #[serde(rename = "id")]
    pub effect: MobEffect,
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub duration: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SuspiciousStewEffects {
    pub effects: Vec<SuspiciousStewEffect>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct WritableBookContent {
    pub pages: Vec<Filterable<String>>,
}

#[derive(AzBuf, Clone, PartialEq, Serialize, Debug)]
pub struct WrittenBookContent {
    #[limit(32)]
    pub title: Filterable<String>,
    pub author: String,
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub generation: i32,
    #[serde(skip_serializing_if = "is_default")]
    pub pages: Vec<Filterable<FormattedText>>,
    #[serde(skip_serializing_if = "is_default")]
    pub resolved: bool,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Trim {
    pub material: Holder<TrimMaterial, DirectTrimMaterial>,
    pub pattern: Holder<TrimPattern, DirectTrimPattern>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct DirectTrimPattern {
    pub asset_id: Identifier,
    pub description: FormattedText,
    pub decal: bool,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DebugStickState {
    pub properties: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct EntityData {
    #[serde(rename = "id")]
    pub kind: EntityKind,
    #[serde(flatten)]
    pub data: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct BucketEntityData {
    pub entity: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BlockEntityData {
    #[serde(rename = "id")]
    pub kind: azalea_registry::builtin::BlockEntityKind,
    #[serde(flatten)]
    pub data: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Instrument {
    pub value: Holder<azalea_registry::data::Instrument, InstrumentData>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct InstrumentData {
    pub sound_event: Holder<SoundEvent, azalea_core::sound::CustomSound>,
    pub use_duration: f32,
    pub range: f32,
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub durability_damage: i32,
    pub description: FormattedText,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct OminousBottleAmplifier {
    #[var]
    pub amplifier: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Recipes {
    pub recipes: simdnbt::owned::NbtTag,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct LodestoneTracker {
    #[serde(skip_serializing_if = "is_default")]
    pub target: Option<GlobalPos>,
    #[serde(skip_serializing_if = "is_true")]
    pub tracked: bool,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FireworkExplosionShape {
    SmallBall,
    LargeBall,
    Star,
    Creeper,
    Burst,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct FireworkExplosion {
    pub shape: FireworkExplosionShape,
    #[serde(skip_serializing_if = "is_default")]
    pub colors: Vec<i32>,
    #[serde(skip_serializing_if = "is_default")]
    pub fade_colors: Vec<i32>,
    #[serde(skip_serializing_if = "is_default")]
    pub has_trail: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub has_twinkle: bool,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Fireworks {
    #[var]
    #[serde(skip_serializing_if = "is_default")]
    pub flight_duration: i32,
    #[limit(256)]
    pub explosions: Vec<FireworkExplosion>,
}

impl Fireworks {
    pub const fn new() -> Self {
        Fireworks {
            flight_duration: 0,
            explosions: vec![],
        }
    }
}
impl Default for Fireworks {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct NoteBlockSound {
    pub sound: Identifier,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BannerPatternData {
    pub asset_id: Identifier,
    pub translation_key: String,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BannerPatternLayer {
    pub pattern: Holder<BannerPatternKind, BannerPatternData>,
    #[var]
    pub color: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct BannerPatterns {
    pub patterns: Vec<BannerPatternLayer>,
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DyeColor {
    #[default]
    White,
    Orange,
    Magenta,
    LightBlue,
    Yellow,
    Lime,
    Pink,
    Gray,
    LightGray,
    Cyan,
    Purple,
    Blue,
    Brown,
    Green,
    Red,
    Black,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct BaseColor {
    pub color: DyeColor,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PotDecorations {
    pub back: Option<ItemStack>,
    pub left: Option<ItemStack>,
    pub right: Option<ItemStack>,
    pub front: Option<ItemStack>,
}

impl AzBuf for PotDecorations {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        fn side(buf: &mut Cursor<&[u8]>) -> Result<Option<ItemStack>, BufReadError> {
            Ok(if bool::azalea_read(buf)? {
                Some(ItemStack::read_template(buf)?)
            } else {
                None
            })
        }
        Ok(Self {
            back: side(buf)?,
            left: side(buf)?,
            right: side(buf)?,
            front: side(buf)?,
        })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        for side in [&self.back, &self.left, &self.right, &self.front] {
            side.is_some().azalea_write(buf)?;
            if let Some(stack) = side {
                stack.write_template(buf)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Container {
    pub items: Vec<ItemStack>,
}
template_list!(Container, true);

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct BlockState {
    pub properties: HashMap<String, String>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BeehiveOccupant {
    #[serde(rename = "id")]
    pub kind: EntityKind,
    #[serde(skip_serializing_if = "is_default")]
    pub entity_data: NbtCompound,
    #[var]
    pub ticks_in_hive: i32,
    #[var]
    pub min_ticks_in_hive: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Bees {
    pub occupants: Vec<BeehiveOccupant>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Lock {
    pub predicate: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct ContainerLoot {
    pub loot_table: NbtCompound,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct JukeboxPlayable {
    pub value: Holder<azalea_registry::data::JukeboxSong, JukeboxSongData>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct JukeboxSongData {
    pub sound_event: Holder<SoundEvent, CustomSound>,
    pub description: FormattedText,
    pub length_in_seconds: f32,
    #[var]
    pub comparator_output: i32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Consumable {
    #[serde(skip_serializing_if = "is_default")]
    pub consume_seconds: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub animation: ItemUseAnimation,
    #[serde(skip_serializing_if = "is_default_eat_sound")]
    pub sound: Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
    #[serde(skip_serializing_if = "is_default")]
    pub has_consume_particles: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub on_consume_effects: Vec<ConsumeEffect>,
}
fn is_default_eat_sound(sound: &Option<azalea_registry::Holder<SoundEvent, CustomSound>>) -> bool {
    // 26.4's codec has no default for `sound` (absent decodes to empty),
    // while the builder defaults to the generic eat sound. Both forms are
    // omitted from the serialized representation.
    sound.is_none()
        || matches!(
            sound,
            Some(azalea_registry::Holder::Reference(SoundEvent::EntityGenericEat))
        )
}

impl Consumable {
    pub const fn new() -> Self {
        Self {
            consume_seconds: 1.6,
            animation: ItemUseAnimation::Eat,
            sound: Some(azalea_registry::Holder::Reference(SoundEvent::EntityGenericEat)),
            has_consume_particles: true,
            on_consume_effects: Vec::new(),
        }
    }
}
impl Default for Consumable {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemUseAnimation {
    #[default]
    None,
    Eat,
    Drink,
    #[serde(rename = "block")]
    BlockKind,
    Bow,
    Trident,
    Crossbow,
    Spyglass,
    TootHorn,
    Brush,
    Bundle,
    Spear,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct UseRemainder {
    pub convert_into: ItemStack,
}
impl AzBuf for UseRemainder {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(Self { convert_into: ItemStack::read_template(buf)? })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        self.convert_into.write_template(buf)
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct UseCooldown {
    pub seconds: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub cooldown_group: Option<Identifier>,
}

impl UseCooldown {
    pub const fn new() -> Self {
        Self {
            seconds: 0.,
            cooldown_group: None,
        }
    }
}
impl Default for UseCooldown {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Enchantable {
    #[var]
    pub value: u32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Repairable {
    pub items: HolderSet<ItemKind, Identifier>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ItemModel {
    pub resource_location: Identifier,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct DamageResistant {
    pub types: HolderSet<DamageKind, Identifier>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Equippable {
    pub slot: EquipmentSlot,
    #[serde(skip_serializing_if = "is_default_equip_sound")]
    pub equip_sound: Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
    #[serde(skip_serializing_if = "is_default")]
    pub asset_id: Option<Identifier>,
    #[serde(skip_serializing_if = "is_default")]
    pub camera_overlay: Option<Identifier>,
    #[serde(skip_serializing_if = "is_default")]
    pub allowed_entities: Option<HolderSet<EntityKind, Identifier>>,
    #[serde(skip_serializing_if = "is_true")]
    pub dispensable: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub swappable: bool,
    #[serde(skip_serializing_if = "is_true")]
    pub damage_on_hurt: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub equip_on_interact: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub can_be_sheared: bool,
    #[serde(skip_serializing_if = "is_default_shearing_sound")]
    pub shearing_sound: Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
}
fn is_default_equip_sound(sound: &Option<azalea_registry::Holder<SoundEvent, CustomSound>>) -> bool {
    // As with `Consumable::sound`: 26.4's codec defaults to absent, while the
    // builder defaults to the generic equip sound. Omit both forms.
    sound.is_none()
        || matches!(
            sound,
            Some(azalea_registry::Holder::Reference(SoundEvent::ItemArmorEquipGeneric))
        )
}
fn is_default_shearing_sound(
    sound: &Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
) -> bool {
    sound.is_none()
        || matches!(
            sound,
            Some(azalea_registry::Holder::Reference(SoundEvent::ItemShearsSnip))
        )
}

impl AzBuf for Equippable {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let slot_id = u32::azalea_read_var(buf)?;
        let slot = EquipmentSlot::from_id(slot_id).ok_or_else(|| {
            BufReadError::from(BufReadErrorRepr::UnexpectedEnumVariant { id: slot_id as i32 })
        })?;
        Ok(Self {
            slot,
            equip_sound: AzBuf::azalea_read(buf)?,
            asset_id: AzBuf::azalea_read(buf)?,
            camera_overlay: AzBuf::azalea_read(buf)?,
            allowed_entities: AzBuf::azalea_read(buf)?,
            dispensable: AzBuf::azalea_read(buf)?,
            swappable: AzBuf::azalea_read(buf)?,
            damage_on_hurt: AzBuf::azalea_read(buf)?,
            equip_on_interact: AzBuf::azalea_read(buf)?,
            can_be_sheared: AzBuf::azalea_read(buf)?,
            shearing_sound: AzBuf::azalea_read(buf)?,
        })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        self.slot.id().azalea_write_var(buf)?;
        self.equip_sound.azalea_write(buf)?;
        self.asset_id.azalea_write(buf)?;
        self.camera_overlay.azalea_write(buf)?;
        self.allowed_entities.azalea_write(buf)?;
        self.dispensable.azalea_write(buf)?;
        self.swappable.azalea_write(buf)?;
        self.damage_on_hurt.azalea_write(buf)?;
        self.equip_on_interact.azalea_write(buf)?;
        self.can_be_sheared.azalea_write(buf)?;
        self.shearing_sound.azalea_write(buf)
    }
}

impl Equippable {
    pub const fn new() -> Self {
        Self {
            slot: EquipmentSlot::Body,
            equip_sound: Some(azalea_registry::Holder::Reference(
                SoundEvent::ItemArmorEquipGeneric,
            )),
            asset_id: None,
            camera_overlay: None,
            allowed_entities: None,
            dispensable: true,
            swappable: true,
            damage_on_hurt: true,
            equip_on_interact: false,
            can_be_sheared: false,
            shearing_sound: Some(azalea_registry::Holder::Reference(SoundEvent::ItemShearsSnip)),
        }
    }
}
impl Default for Equippable {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentSlot {
    Mainhand,
    Offhand,
    Feet,
    Legs,
    Chest,
    Head,
    Body,
    Saddle,
}
impl EquipmentSlot {
    #[must_use]
    pub fn from_byte(byte: u8) -> Option<Self> {
        let value = match byte {
            0 => Self::Mainhand,
            1 => Self::Offhand,
            2 => Self::Feet,
            3 => Self::Legs,
            4 => Self::Chest,
            5 => Self::Head,
            6 => Self::Body,
            7 => Self::Saddle,
            _ => return None,
        };
        Some(value)
    }
    #[must_use]
    pub fn from_id(id: u32) -> Option<Self> {
        let value = match id {
            0 => Self::Mainhand,
            1 => Self::Feet,
            2 => Self::Legs,
            3 => Self::Chest,
            4 => Self::Head,
            5 => Self::Offhand,
            6 => Self::Body,
            7 => Self::Saddle,
            _ => return None,
        };
        Some(value)
    }
    pub fn id(self) -> u32 {
        match self {
            Self::Mainhand => 0,
            Self::Feet => 1,
            Self::Legs => 2,
            Self::Chest => 3,
            Self::Head => 4,
            Self::Offhand => 5,
            Self::Body => 6,
            Self::Saddle => 7,
        }
    }
    pub fn values() -> [Self; 8] {
        [
            Self::Mainhand,
            Self::Offhand,
            Self::Feet,
            Self::Legs,
            Self::Chest,
            Self::Head,
            Self::Body,
            Self::Saddle,
        ]
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Mainhand => "mainhand",
            Self::Offhand => "offhand",
            Self::Feet => "feet",
            Self::Legs => "legs",
            Self::Chest => "chest",
            Self::Head => "head",
            Self::Body => "body",
            Self::Saddle => "saddle",
        }
    }
}
impl Display for EquipmentSlot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Glider;

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct TooltipStyle {
    pub resource_location: Identifier,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct DeathProtection {
    pub death_effects: Vec<ConsumeEffect>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct Weapon {
    #[var]
    #[serde(skip_serializing_if = "is_default_item_damage_per_attack")]
    pub item_damage_per_attack: i32,
    #[serde(skip_serializing_if = "is_default")]
    pub disable_blocking_for_seconds: f32,
}
fn is_default_item_damage_per_attack(value: &i32) -> bool {
    *value == 1
}

impl Weapon {
    pub const fn new() -> Self {
        Self {
            item_damage_per_attack: 1,
            disable_blocking_for_seconds: 0.,
        }
    }
}
impl Default for Weapon {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PotionDurationScale {
    pub value: f32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct VillagerVariant {
    pub variant: VillagerKind,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct WolfVariant {
    pub variant: data::WolfVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct WolfCollar {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct FoxVariant {
    pub variant: FoxVariantKind,
}

#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum FoxVariantKind {
    #[default]
    Red,
    Snow,
}
impl Display for FoxVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Red => write!(f, "minecraft:red"),
            Self::Snow => write!(f, "minecraft:snow"),
        }
    }
}
impl Serialize for FoxVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SalmonSize {
    Small,
    Medium,
    Large,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ParrotVariant {
    pub variant: ParrotVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, PartialEq)]
pub enum ParrotVariantKind {
    RedBlue,
    Blue,
    Green,
    YellowBlue,
    Gray,
}
impl Display for ParrotVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RedBlue => write!(f, "minecraft:red_blue"),
            Self::Blue => write!(f, "minecraft:blue"),
            Self::Green => write!(f, "minecraft:green"),
            Self::YellowBlue => write!(f, "minecraft:yellow_blue"),
            Self::Gray => write!(f, "minecraft:gray"),
        }
    }
}
impl Serialize for ParrotVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TropicalFishPattern {
    Kob = 0,
    Sunstreak = 256,
    Snooper = 512,
    Dasher = 768,
    Brinely = 1024,
    Spotty = 1280,
    Flopper = 1,
    Stripey = 257,
    Glitter = 513,
    Blockfish = 769,
    Betty = 1025,
    Clayfish = 1281,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct TropicalFishBaseColor {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct TropicalFishPatternColor {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MooshroomVariant {
    pub variant: MooshroomVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum MooshroomVariantKind {
    #[default]
    Red,
    Brown,
}
impl Display for MooshroomVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Red => write!(f, "minecraft:red"),
            Self::Brown => write!(f, "minecraft:brown"),
        }
    }
}
impl Serialize for MooshroomVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct RabbitVariant {
    pub variant: RabbitVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum RabbitVariantKind {
    #[default]
    Brown = 0,
    White = 1,
    Black = 2,
    WhiteSplotched = 3,
    Gold = 4,
    Salt = 5,
    Evil = 99,
}
impl Display for RabbitVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Brown => write!(f, "minecraft:brown"),
            Self::White => write!(f, "minecraft:white"),
            Self::Black => write!(f, "minecraft:black"),
            Self::WhiteSplotched => write!(f, "minecraft:white_splotched"),
            Self::Gold => write!(f, "minecraft:gold"),
            Self::Salt => write!(f, "minecraft:salt"),
            Self::Evil => write!(f, "minecraft:evil"),
        }
    }
}
impl Serialize for RabbitVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PigVariant {
    pub variant: data::PigVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct FrogVariant {
    pub variant: data::FrogVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct HorseVariant {
    pub variant: HorseVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum HorseVariantKind {
    #[default]
    White,
    Creamy,
    Chestnut,
    Brown,
    Black,
    Gray,
    DarkBrown,
}
impl Display for HorseVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::White => write!(f, "minecraft:white"),
            Self::Creamy => write!(f, "minecraft:creamy"),
            Self::Chestnut => write!(f, "minecraft:chestnut"),
            Self::Brown => write!(f, "minecraft:brown"),
            Self::Black => write!(f, "minecraft:black"),
            Self::Gray => write!(f, "minecraft:gray"),
            Self::DarkBrown => write!(f, "minecraft:dark_brown"),
        }
    }
}
impl Serialize for HorseVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct PaintingVariant {
    pub variant: Holder<data::PaintingVariant, PaintingVariantData>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct PaintingVariantData {
    #[var]
    pub width: i32,
    #[var]
    pub height: i32,
    pub asset_id: Identifier,
    #[serde(skip_serializing_if = "is_default")]
    pub title: Option<FormattedText>,
    #[serde(skip_serializing_if = "is_default")]
    pub author: Option<FormattedText>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct LlamaVariant {
    pub variant: LlamaVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum LlamaVariantKind {
    #[default]
    Creamy,
    White,
    Brown,
    Gray,
}
impl Display for LlamaVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Creamy => write!(f, "minecraft:creamy"),
            Self::White => write!(f, "minecraft:white"),
            Self::Brown => write!(f, "minecraft:brown"),
            Self::Gray => write!(f, "minecraft:gray"),
        }
    }
}
impl Serialize for LlamaVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AxolotlVariant {
    pub variant: AxolotlVariantKind,
}
#[derive(AzBuf, Clone, Copy, Debug, Default, PartialEq)]
pub enum AxolotlVariantKind {
    #[default]
    Lucy,
    Wild,
    Gold,
    Cyan,
    Blue,
}
impl Display for AxolotlVariantKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lucy => write!(f, "minecraft:lucy"),
            Self::Wild => write!(f, "minecraft:wild"),
            Self::Gold => write!(f, "minecraft:gold"),
            Self::Cyan => write!(f, "minecraft:cyan"),
            Self::Blue => write!(f, "minecraft:blue"),
        }
    }
}
impl Serialize for AxolotlVariantKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CatVariant {
    pub variant: data::CatVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CatCollar {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct SheepColor {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ShulkerColor {
    pub color: DyeColor,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct TooltipDisplay {
    #[serde(skip_serializing_if = "is_true")]
    pub split_lines: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub hide_tooltip: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub hidden_components: Vec<DataComponentKind>,
}

impl TooltipDisplay {
    pub const fn new() -> Self {
        Self {
            split_lines: true,
            hide_tooltip: false,
            hidden_components: Vec::new(),
        }
    }
}
impl Default for TooltipDisplay {
    fn default() -> Self {
        Self::new()
    }
}

/// The 26.4 `dispense_behavior` component. Vanilla stores a holder of a list of
/// behaviors; the client only needs the holder id for now. Inline behaviors are
/// rare (custom items) and are rejected rather than silently corrupting the
/// rest of the component stream.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DispenseBehavior {
    pub holder: u32,
}

impl AzBuf for DispenseBehavior {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let id = u32::azalea_read_var(buf)?;
        if id == 0 {
            return Err(BufReadError::from(
                BufReadErrorRepr::UnexpectedEnumVariant { id: 0 },
            ));
        }
        Ok(Self { holder: id - 1 })
    }

    fn azalea_write(&self, buf: &mut impl std::io::Write) -> io::Result<()> {
        (self.holder + 1).azalea_write_var(buf)
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct BlocksAttacks {
    #[serde(skip_serializing_if = "is_default")]
    pub block_delay_seconds: f32,
    #[serde(skip_serializing_if = "is_default_disable_cooldown_scale")]
    pub disable_cooldown_scale: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub damage_reductions: Vec<DamageReduction>,
    #[serde(skip_serializing_if = "is_default")]
    pub item_damage: ItemDamageFunction,
    #[serde(skip_serializing_if = "is_default")]
    pub bypassed_by: Option<HolderSet<DamageKind, Identifier>>,
    #[serde(skip_serializing_if = "is_default")]
    pub block_sound: Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
    #[serde(skip_serializing_if = "is_default")]
    pub disabled_sound: Option<azalea_registry::Holder<SoundEvent, CustomSound>>,
}
fn is_default_disable_cooldown_scale(value: &f32) -> bool {
    *value == 1.
}

impl BlocksAttacks {
    pub fn new() -> Self {
        Self {
            block_delay_seconds: 0.,
            disable_cooldown_scale: 1.,
            damage_reductions: vec![DamageReduction {
                horizontal_blocking_angle: 90.,
                kind: None,
                base: 0.,
                factor: 1.,
            }],
            item_damage: ItemDamageFunction::default(),
            bypassed_by: None,
            block_sound: None,
            disabled_sound: None,
        }
    }
}
impl Default for BlocksAttacks {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct DamageReduction {
    #[serde(skip_serializing_if = "is_default_horizontal_blocking_angle")]
    pub horizontal_blocking_angle: f32,
    #[serde(skip_serializing_if = "is_default")]
    pub kind: Option<HolderSet<DamageKind, Identifier>>,
    pub base: f32,
    pub factor: f32,
}
fn is_default_horizontal_blocking_angle(value: &f32) -> bool {
    *value == 90.
}
#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct ItemDamageFunction {
    pub threshold: f32,
    pub base: f32,
    pub factor: f32,
}
impl Default for ItemDamageFunction {
    fn default() -> Self {
        ItemDamageFunction {
            threshold: 1.,
            base: 0.,
            factor: 1.,
        }
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ProvidesTrimMaterial {
    pub value: Holder<azalea_registry::data::TrimMaterial, DirectTrimMaterial>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct DirectTrimMaterial {
    pub palette_id: Identifier,
    pub description: FormattedText,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ProvidesBannerPatterns {
    pub key: HolderSet<BannerPatternKind, Identifier>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct BreakSound {
    pub sound: azalea_registry::Holder<SoundEvent, CustomSound>,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct WolfSoundVariant {
    pub variant: azalea_registry::data::WolfSoundVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct CowVariant {
    pub variant: azalea_registry::data::CowVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ChickenVariant {
    pub data: azalea_registry::data::ChickenVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct ZombieNautilusVariant {
    pub value: azalea_registry::data::ZombieNautilusVariant,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct UseEffects {
    pub can_sprint: bool,
    pub interact_vibrations: bool,
    pub speed_multiplier: f32,
}
impl UseEffects {
    pub const fn new() -> Self {
        Self {
            can_sprint: false,
            interact_vibrations: true,
            speed_multiplier: 0.2,
        }
    }
}
impl Default for UseEffects {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct MinimumAttackCharge {
    pub value: f32,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DamageType {
    pub value: azalea_registry::data::DamageKind,
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct PiercingWeapon {
    pub deals_knockback: bool,
    pub dismounts: bool,
    pub sound: Option<Holder<SoundEvent, azalea_core::sound::CustomSound>>,
    pub hit_sound: Option<Holder<SoundEvent, azalea_core::sound::CustomSound>>,
}
impl PiercingWeapon {
    pub const fn new() -> Self {
        Self {
            deals_knockback: true,
            dismounts: false,
            sound: None,
            hit_sound: None,
        }
    }
}
impl Default for PiercingWeapon {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct KineticWeapon {
    #[var]
    pub contact_cooldown_ticks: i32,
    #[var]
    pub delay_ticks: i32,
    pub dismount_conditions: Option<KineticWeaponCondition>,
    pub knockback_conditions: Option<KineticWeaponCondition>,
    pub damage_conditions: Option<KineticWeaponCondition>,
    pub forward_movement: f32,
    pub damage_multiplier: f32,
    pub sound: Option<Holder<SoundEvent, azalea_core::sound::CustomSound>>,
    pub hit_sound: Option<Holder<SoundEvent, azalea_core::sound::CustomSound>>,
}
impl KineticWeapon {
    pub const fn new() -> Self {
        Self {
            contact_cooldown_ticks: 10,
            delay_ticks: 0,
            dismount_conditions: None,
            knockback_conditions: None,
            damage_conditions: None,
            forward_movement: 0.,
            damage_multiplier: 1.,
            sound: None,
            hit_sound: None,
        }
    }
}
impl Default for KineticWeapon {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct KineticWeaponCondition {
    #[var]
    pub max_duration_ticks: i32,
    pub min_speed: f32,
    pub min_relative_speed: f32,
}
impl KineticWeaponCondition {
    pub const fn new() -> Self {
        Self {
            max_duration_ticks: 0,
            min_speed: 0.,
            min_relative_speed: 0.,
        }
    }
}
impl Default for KineticWeaponCondition {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(AzBuf, Clone, Debug, PartialEq, Serialize)]
pub struct AttackRange {
    pub min_reach: f32,
    pub max_reach: f32,
    pub min_creative_reach: f32,
    pub max_creative_reach: f32,
    pub hitbox_margin: f32,
    pub mob_factor: f32,
}
impl AttackRange {
    pub const fn new() -> Self {
        Self {
            min_reach: 0.,
            max_reach: 3.,
            min_creative_reach: 0.,
            max_creative_reach: 5.,
            hitbox_margin: 0.3,
            mob_factor: 1.,
        }
    }
}
impl Default for AttackRange {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct AdditionalTradeCost {
    #[var]
    pub cost: i32,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct Dye {
    pub color: DyeColor,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct PigSoundVariant {
    pub value: azalea_registry::data::PigSoundVariant,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct CowSoundVariant {
    pub value: azalea_registry::data::CowSoundVariant,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct ChickenSoundVariant {
    pub value: azalea_registry::data::ChickenSoundVariant,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct CatSoundVariant {
    pub value: azalea_registry::data::CatSoundVariant,
}

#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(transparent)]
pub struct SulfurCubeContent {
    pub absorbed_block_item_stack: ItemStack,
}
impl AzBuf for SulfurCubeContent {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(Self {
            absorbed_block_item_stack: ItemStack::read_template(buf)?,
        })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        self.absorbed_block_item_stack.write_template(buf)
    }
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct BlockTransformer {
    pub value: azalea_registry::data::BlockTransformer,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct ProvidesPotteryPattern {
    pub value: azalea_registry::data::DecoratedPotPattern,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct AttackAnimation {
    pub value: SwingAnimation,
}
#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct SwingAnimation {
    #[serde(rename = "type")]
    pub kind: SwingAnimationKind,
    #[var]
    pub duration: i32,
}
impl SwingAnimation {
    pub const fn new() -> Self {
        Self {
            kind: SwingAnimationKind::Whack,
            duration: 6,
        }
    }
}
impl Default for SwingAnimation {
    fn default() -> Self {
        Self::new()
    }
}
#[derive(AzBuf, Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SwingAnimationKind {
    None,
    Whack,
    Stab,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct InteractAnimation {
    pub value: SwingAnimation,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct VillagerFood {
    #[var]
    pub nutrition: i32,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct Compostable {
    pub layers: ResolvableInt,
}
#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub enum ResolvableInt {
    Reference { context_int_provider: Identifier },
    Constant { value: i32 },
}
#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub enum ResolvableFloat {
    Reference { context_float_provider: Identifier },
    Constant { value: f32 },
}
impl Default for ResolvableInt {
    fn default() -> Self {
        Self::Constant { value: 0 }
    }
}
impl Default for ResolvableFloat {
    fn default() -> Self {
        Self::Constant { value: 0. }
    }
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize, Default)]
pub struct CookingFuel {
    pub burn_time: ResolvableInt,
    pub speed_multiplier: ResolvableFloat,
}
impl CookingFuel {
    pub const fn new() -> Self {
        Self {
            burn_time: ResolvableInt::Constant { value: 0 },
            speed_multiplier: ResolvableFloat::Constant { value: 0. },
        }
    }
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct BrewingFuel {
    pub uses: ResolvableInt,
    pub speed_multiplier: ResolvableFloat,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct MobVisibility {
    pub targeting_entity_types: HolderSet<EntityKind, Identifier>,
    pub visibility: f32,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct SignTextFront {
    pub value: SignText,
}
#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
#[serde(transparent)]
pub struct SignTextBack {
    pub value: SignText,
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize, Default)]
pub struct SignText {
    pub messages: [FormattedText; 4],
    pub filtered_messages_for_serialization: Option<[FormattedText; 4]>,
    pub color: DyeColor,
    pub has_glowing_text: bool,
}
impl SignText {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct Waxed;

#[derive(Clone, PartialEq, AzBuf, Debug, Serialize)]
pub struct CushionColor {
    pub value: DyeColor,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_write_inline_instrument() {
        let contents = [
            0, 1,
            0x40, 0xE0, 0, 0,
            0x43, 0x80, 0, 0,
            2,
            0x0A, 0x08, 0, 4, b't', b'e', b'x', b't', 0, 1, b'a', 0,
        ];
        let mut buf = Cursor::new(contents.as_slice());
        let instrument = Instrument::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        let Holder::Direct(data) = &instrument.value else {
            panic!("expected an inline instrument");
        };
        assert_eq!(data.use_duration, 7.0);
        assert_eq!(data.range, 256.0);
        assert_eq!(data.durability_damage, 2);

        let mut out = Vec::new();
        instrument.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }

    #[test]
    fn test_read_write_inline_trim() {
        let contents = [
            0, 3, b'a', b':', b'b',
            0x0A, 0x08, 0, 4, b't', b'e', b'x', b't', 0, 1, b'a', 0,
            0, 3, b'a', b':', b'c',
            0x0A, 0x08, 0, 4, b't', b'e', b'x', b't', 0, 1, b'a', 0,
            1,
        ];
        let mut buf = Cursor::new(contents.as_slice());
        let trim = Trim::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        let Holder::Direct(material) = &trim.material else {
            panic!("expected an inline trim material");
        };
        assert_eq!(material.palette_id, Identifier::new("a:b"));
        let Holder::Direct(pattern) = &trim.pattern else {
            panic!("expected an inline trim pattern");
        };
        assert_eq!(pattern.asset_id, Identifier::new("a:c"));
        assert!(pattern.decal);

        let mut out = Vec::new();
        trim.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }

    #[test]
    fn test_read_write_pot_decorations_templates() {
        let contents = [1, 1, 1, 0, 0, 0, 0, 1, 2, 3, 0, 0];
        let mut buf = Cursor::new(contents.as_slice());
        let pot = PotDecorations::azalea_read(&mut buf).unwrap();
        assert_eq!(buf.position(), contents.len() as u64);
        assert_eq!(pot.back, Some(ItemStack::from(ItemKind::Stone)));
        assert_eq!(pot.left, None);
        assert_eq!(pot.right, None);
        assert_eq!(pot.front, Some(ItemStack::from((ItemKind::Granite, 3))));

        let mut out = Vec::new();
        pot.azalea_write(&mut out).unwrap();
        assert_eq!(out, contents);
    }
}
