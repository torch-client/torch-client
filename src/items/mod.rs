pub mod consume;
pub mod dispatch;
pub mod frames;
pub(crate) mod generated;
pub mod glint;
pub mod icons;
pub(crate) mod json;
pub mod kinetic;
pub mod local_time;
pub mod mesh;
pub mod model;
pub mod placed;
pub mod potions;
pub mod raster;
pub(crate) mod tips;

use std::borrow::Cow;
use std::sync::Arc;

use azalea_inventory::ItemStackData;
use azalea_inventory::components::{DataComponentTrait, ItemModel};

pub(crate) fn component<T: DataComponentTrait>(data: &ItemStackData) -> Option<Cow<'_, T>> {
    data.get_unless_removed::<T>()
}

pub(crate) fn model_override(data: &ItemStackData) -> Option<Arc<str>> {
    let (_, value) = data
        .component_patch
        .iter()
        .find(|(kind, _)| *kind == ItemModel::KIND)?;
    if value.is_none() {
        return Some(Arc::from(""));
    }
    let model = data.component_patch.get::<ItemModel>()?;
    named_model(data.kind.to_str(), &model.resource_location.to_string())
}

pub(crate) fn codec_model_override(
    item: &str,
    components: Option<&simdnbt::owned::NbtCompound>,
) -> Option<Arc<str>> {
    let components = components?;
    if components.contains("!minecraft:item_model") || components.contains("!item_model") {
        return Some(Arc::from(""));
    }
    let model = components
        .string("minecraft:item_model")
        .or_else(|| components.string("item_model"))?;
    named_model(item, &model.to_str())
}

fn named_model(item: &str, model: &str) -> Option<Arc<str>> {
    let model = crate::util::identifier::parse(model)?;
    let model = model::asset_id(&model);
    (model != model::asset_id(item)).then(|| Arc::from(model))
}

pub(crate) fn model_key<'a>(
    model: &'a str,
    layers: Option<&[crate::blockentities::banner::BannerLayer]>,
    potion_color: impl FnOnce() -> Option<u32>,
) -> Cow<'a, str> {
    if let Some(layers) = layers.filter(|layers| !layers.is_empty())
        && crate::blockentities::banner::draws_layers(model)
    {
        return Cow::Owned(crate::blockentities::banner::model_key(model, layers));
    }
    if potions::is_potion_item(model)
        && let Some(color) = potion_color()
    {
        return Cow::Owned(potions::tint_key(model, color));
    }
    Cow::Borrowed(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_override_is_kept_only_when_it_changes_something() {
        assert_eq!(named_model("minecraft:stick", "minecraft:stick"), None);
        assert_eq!(named_model("stick", "stick"), None);
        assert_eq!(named_model("minecraft:stick", "Bad Id"), None);
        assert_eq!(
            named_model("minecraft:stick", "minecraft:apple").as_deref(),
            Some("apple")
        );
        assert_eq!(
            named_model("minecraft:stick", "carsim:delorean").as_deref(),
            Some("carsim:delorean")
        );
    }

    #[test]
    fn a_tint_belongs_to_the_model_that_reads_it() {
        assert_eq!(
            model_key("potion", None, || Some(0x12_3456)),
            "potion#123456"
        );
        assert_eq!(
            model_key("carsim:potion", None, || Some(0x12_3456)),
            "carsim:potion"
        );
        assert_eq!(model_key("stick", None, || None), "stick");
    }
}
