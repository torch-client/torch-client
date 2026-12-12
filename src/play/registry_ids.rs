use std::collections::HashMap;

use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::components::{
    self as comp, DataComponentTrait, EncodableDataComponent, TypedDataComponent,
};
use azalea_inventory::{DataComponentPatch, ItemStack};
use azalea_registry::builtin::DataComponentKind as K;
use azalea_registry::identifier::Identifier;
use azalea_registry::{DataRegistry, Holder, HolderSet, Registry};

pub(crate) type Remap<'a> = dyn FnMut(&'static str, u32) -> Option<u32> + 'a;

pub(crate) fn walk(stack: &mut ItemStack, f: &mut Remap) {
    let Some(data) = stack.as_present_mut() else {
        return;
    };
    walk_patch(&mut data.component_patch, f);
}

fn walk_patch(patch: &mut DataComponentPatch, f: &mut Remap) {
    let kinds: Vec<K> = patch.iter().filter_map(|(k, v)| v.map(|_| k)).collect();
    for kind in kinds {
        walk_kind(kind, &mut PatchSlot { patch, kind }, f);
    }
}

pub(crate) fn name_of(registries: &RegistryHolder, registry: &str, id: u32) -> Option<String> {
    registries
        .protocol_id_to_identifier(Identifier::new(format!("minecraft:{registry}")), id)
        .map(|k| k.to_string())
}

pub(crate) fn id_of(registries: &RegistryHolder, registry: &str, name: &str) -> Option<u32> {
    let key = Identifier::new(name);
    let index = match registry {
        "enchantment" => registries.enchantment.map.get_index_of(&key),
        "dimension_type" => registries.dimension_type.map.get_index_of(&key),
        _ => registries
            .extra
            .get(&Identifier::new(format!("minecraft:{registry}")))?
            .map
            .get_index_of(&key),
    }?;
    Some(index as u32)
}

trait Slot {
    fn get<T: DataComponentTrait>(&self) -> Option<&T>;
    fn put<T: DataComponentTrait + EncodableDataComponent>(&mut self, value: T);
    fn clear(&mut self);
}

struct PatchSlot<'a> {
    patch: &'a mut DataComponentPatch,
    kind: K,
}

impl Slot for PatchSlot<'_> {
    fn get<T: DataComponentTrait>(&self) -> Option<&T> {
        self.patch.get::<T>()
    }
    fn put<T: DataComponentTrait + EncodableDataComponent>(&mut self, value: T) {
        unsafe {
            self.patch
                .unchecked_insert_component(T::KIND, Some(value.into()))
        };
    }
    fn clear(&mut self) {
        self.patch.clear_kind(self.kind);
    }
}

struct TypedSlot<'a> {
    typed: &'a mut TypedDataComponent,
    cleared: bool,
}

impl Slot for TypedSlot<'_> {
    fn get<T: DataComponentTrait>(&self) -> Option<&T> {
        self.typed.get::<T>()
    }
    fn put<T: DataComponentTrait + EncodableDataComponent>(&mut self, value: T) {
        *self.typed = TypedDataComponent::new(value);
    }
    fn clear(&mut self) {
        self.cleared = true;
    }
}

fn edit<T, S>(slot: &mut S, f: &mut Remap, body: impl FnOnce(&mut T, &mut Remap) -> bool)
where
    T: DataComponentTrait + EncodableDataComponent,
    S: Slot,
{
    let Some(mut value) = slot.get::<T>().cloned() else {
        return;
    };
    if body(&mut value, f) {
        slot.put(value);
    } else {
        slot.clear();
    }
}

fn id<T: DataRegistry>(value: &mut T, f: &mut Remap) -> bool {
    match f(T::NAME, value.protocol_id()) {
        Some(new) => {
            *value = T::new_raw(new);
            true
        }
        None => false,
    }
}

fn holder<T: DataRegistry + Registry, D: azalea_buf::AzBuf>(
    value: &mut Holder<T, D>,
    f: &mut Remap,
) -> bool {
    match value {
        Holder::Reference(r) => id(r, f),
        Holder::Direct(_) => true,
    }
}

fn holder_set<T: DataRegistry + Registry>(set: &mut HolderSet<T, Identifier>, f: &mut Remap) {
    if let HolderSet::Direct { contents } = set {
        contents.retain_mut(|c| id(c, f));
    }
}

fn enchantments(levels: &mut HashMap<azalea_registry::data::Enchantment, i32>, f: &mut Remap) {
    *levels = levels
        .drain()
        .filter_map(|(mut e, level)| id(&mut e, f).then_some((e, level)))
        .collect();
}

fn adventure(predicate: &mut comp::AdventureModePredicate, f: &mut Remap) {
    for block in &mut predicate.predicates {
        block.components.exact.expected.retain_mut(|typed| {
            let kind = *typed.kind();
            let mut slot = TypedSlot {
                typed,
                cleared: false,
            };
            walk_kind(kind, &mut slot, f);
            !slot.cleared
        });
    }
}

fn walk_kind<S: Slot>(kind: K, slot: &mut S, f: &mut Remap) {
    match kind {
        K::Enchantments => edit(slot, f, |c: &mut comp::Enchantments, f| {
            enchantments(&mut c.levels, f);
            true
        }),
        K::StoredEnchantments => edit(slot, f, |c: &mut comp::StoredEnchantments, f| {
            enchantments(&mut c.enchantments, f);
            true
        }),
        K::Trim => edit(slot, f, |c: &mut comp::Trim, f| {
            holder(&mut c.material, f) && holder(&mut c.pattern, f)
        }),
        K::Instrument => edit(slot, f, |c: &mut comp::Instrument, f| {
            holder(&mut c.value, f)
        }),
        K::JukeboxPlayable => edit(slot, f, |c: &mut comp::JukeboxPlayable, f| {
            holder(&mut c.value, f)
        }),
        K::PaintingVariant => edit(slot, f, |c: &mut comp::PaintingVariant, f| {
            holder(&mut c.variant, f)
        }),
        K::ProvidesTrimMaterial => edit(slot, f, |c: &mut comp::ProvidesTrimMaterial, f| {
            holder(&mut c.value, f)
        }),
        K::BannerPatterns => edit(slot, f, |c: &mut comp::BannerPatterns, f| {
            c.patterns.retain_mut(|layer| holder(&mut layer.pattern, f));
            true
        }),
        K::DamageResistant => edit(slot, f, |c: &mut comp::DamageResistant, f| {
            holder_set(&mut c.types, f);
            true
        }),
        K::ProvidesBannerPatterns => edit(slot, f, |c: &mut comp::ProvidesBannerPatterns, f| {
            holder_set(&mut c.key, f);
            true
        }),
        K::BlocksAttacks => edit(slot, f, |c: &mut comp::BlocksAttacks, f| {
            if let Some(set) = &mut c.bypassed_by {
                holder_set(set, f);
            }
            for reduction in &mut c.damage_reductions {
                if let Some(set) = &mut reduction.kind {
                    holder_set(set, f);
                }
            }
            true
        }),
        K::CanPlaceOn => edit(slot, f, |c: &mut comp::CanPlaceOn, f| {
            adventure(&mut c.predicate, f);
            true
        }),
        K::CanBreak => edit(slot, f, |c: &mut comp::CanBreak, f| {
            adventure(&mut c.predicate, f);
            true
        }),
        K::DamageType => edit(slot, f, |c: &mut comp::DamageType, f| id(&mut c.value, f)),
        K::WolfVariant => edit(slot, f, |c: &mut comp::WolfVariant, f| {
            id(&mut c.variant, f)
        }),
        K::WolfSoundVariant => edit(slot, f, |c: &mut comp::WolfSoundVariant, f| {
            id(&mut c.variant, f)
        }),
        K::PigVariant => edit(slot, f, |c: &mut comp::PigVariant, f| id(&mut c.variant, f)),
        K::PigSoundVariant => edit(slot, f, |c: &mut comp::PigSoundVariant, f| {
            id(&mut c.value, f)
        }),
        K::CowVariant => edit(slot, f, |c: &mut comp::CowVariant, f| id(&mut c.variant, f)),
        K::CowSoundVariant => edit(slot, f, |c: &mut comp::CowSoundVariant, f| {
            id(&mut c.value, f)
        }),
        K::ChickenVariant => edit(slot, f, |c: &mut comp::ChickenVariant, f| {
            id(&mut c.data, f)
        }),
        K::ChickenSoundVariant => edit(slot, f, |c: &mut comp::ChickenSoundVariant, f| {
            id(&mut c.value, f)
        }),
        K::FrogVariant => edit(slot, f, |c: &mut comp::FrogVariant, f| {
            id(&mut c.variant, f)
        }),
        K::CatVariant => edit(slot, f, |c: &mut comp::CatVariant, f| id(&mut c.variant, f)),
        K::CatSoundVariant => edit(slot, f, |c: &mut comp::CatSoundVariant, f| {
            id(&mut c.value, f)
        }),
        K::ZombieNautilusVariant => edit(slot, f, |c: &mut comp::ZombieNautilusVariant, f| {
            id(&mut c.value, f)
        }),
        K::BlockTransformer => edit(slot, f, |c: &mut comp::BlockTransformer, f| {
            id(&mut c.value, f)
        }),
        K::ProvidesPotteryPattern => edit(slot, f, |c: &mut comp::ProvidesPotteryPattern, f| {
            id(&mut c.value, f)
        }),

        K::ChargedProjectiles => edit(slot, f, |c: &mut comp::ChargedProjectiles, f| {
            c.items.iter_mut().for_each(|s| walk(s, f));
            true
        }),
        K::BundleContents => edit(slot, f, |c: &mut comp::BundleContents, f| {
            c.items.iter_mut().for_each(|s| walk(s, f));
            true
        }),
        K::Container => edit(slot, f, |c: &mut comp::Container, f| {
            c.items.iter_mut().for_each(|s| walk(s, f));
            true
        }),
        K::PotDecorations => edit(slot, f, |c: &mut comp::PotDecorations, f| {
            for s in [&mut c.back, &mut c.left, &mut c.right, &mut c.front]
                .into_iter()
                .flatten()
            {
                walk(s, f);
            }
            true
        }),
        K::UseRemainder => edit(slot, f, |c: &mut comp::UseRemainder, f| {
            walk(&mut c.convert_into, f);
            true
        }),
        K::SulfurCubeContent => edit(slot, f, |c: &mut comp::SulfurCubeContent, f| {
            walk(&mut c.absorbed_block_item_stack, f);
            true
        }),

        K::CustomData
        | K::MaxStackSize
        | K::MaxDamage
        | K::Damage
        | K::Unbreakable
        | K::UseEffects
        | K::CustomName
        | K::MinimumAttackCharge
        | K::ItemName
        | K::ItemModel
        | K::Lore
        | K::Rarity
        | K::AttributeModifiers
        | K::CustomModelData
        | K::TooltipDisplay
        | K::RepairCost
        | K::CreativeSlotLock
        | K::EnchantmentGlintOverride
        | K::IntangibleProjectile
        | K::Food
        | K::Consumable
        | K::UseCooldown
        | K::Tool
        | K::Weapon
        | K::AttackRange
        | K::Enchantable
        | K::Equippable
        | K::Repairable
        | K::Glider
        | K::TooltipStyle
        | K::DeathProtection
        | K::PiercingWeapon
        | K::KineticWeapon
        | K::AttackAnimation
        | K::InteractAnimation
        | K::AdditionalTradeCost
        | K::VillagerFood
        | K::Dye
        | K::DyedColor
        | K::MapId
        | K::MapDecorations
        | K::MapPostProcessing
        | K::PotionContents
        | K::PotionDurationScale
        | K::SuspiciousStewEffects
        | K::WritableBookContent
        | K::WrittenBookContent
        | K::DebugStickState
        | K::EntityData
        | K::BucketEntityData
        | K::BlockEntityData
        | K::OminousBottleAmplifier
        | K::Recipes
        | K::LodestoneTracker
        | K::FireworkExplosion
        | K::Fireworks
        | K::Profile
        | K::NoteBlockSound
        | K::BaseColor
        | K::BlockState
        | K::Bees
        | K::Lock
        | K::ContainerLoot
        | K::BreakSound
        | K::Compostable
        | K::CookingFuel
        | K::BrewingFuel
        | K::MobVisibility
        | K::VillagerVariant
        | K::WolfCollar
        | K::FoxVariant
        | K::SalmonSize
        | K::ParrotVariant
        | K::TropicalFishPattern
        | K::TropicalFishBaseColor
        | K::TropicalFishPatternColor
        | K::MooshroomVariant
        | K::RabbitVariant
        | K::HorseVariant
        | K::LlamaVariant
        | K::AxolotlVariant
        | K::CatCollar
        | K::SheepColor
        | K::ShulkerColor
        | K::SignTextFront
        | K::SignTextBack
        | K::Waxed
        | K::DispenseBehavior
        | K::CushionColor => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azalea_registry::builtin::ItemKind;
    use azalea_registry::data::Enchantment;

    fn book(ids: &[(u32, i32)]) -> ItemStack {
        let levels = ids
            .iter()
            .map(|&(e, l)| (Enchantment::new_raw(e), l))
            .collect();
        ItemStack::new(ItemKind::EnchantedBook, 1).with_component(comp::StoredEnchantments {
            enchantments: levels,
        })
    }

    #[test]
    fn remaps_enchantments_and_drops_the_unknown() {
        let mut stack = book(&[(3, 2), (7, 1)]);
        walk(&mut stack, &mut |registry, id| {
            assert_eq!(registry, "enchantment");
            (id == 3).then_some(10)
        });
        let got = stack.get_component::<comp::StoredEnchantments>().unwrap();
        assert_eq!(got.enchantments.len(), 1);
        assert_eq!(got.enchantments.get(&Enchantment::new_raw(10)), Some(&2));
    }

    #[test]
    fn walks_into_a_bundle() {
        let inner = book(&[(5, 4)]);
        let mut stack = ItemStack::new(ItemKind::Bundle, 1).with_component(comp::BundleContents {
            items: vec![inner],
            selected_item: -1,
        });
        walk(&mut stack, &mut |_, id| Some(id + 1));
        let bundle = stack.get_component::<comp::BundleContents>().unwrap();
        let inner = bundle.items[0]
            .get_component::<comp::StoredEnchantments>()
            .unwrap();
        assert_eq!(inner.enchantments.get(&Enchantment::new_raw(6)), Some(&4));
    }
}
