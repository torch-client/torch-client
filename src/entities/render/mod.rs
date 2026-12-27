use azalea_registry::builtin::EntityKind;

use crate::entities::geom::{BakedModel, LayerDef, PartState};
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{Anchors, RenderSpec, TexturePath};

pub mod animals;
pub mod aquatic;
pub mod held;
pub mod humanoid;
pub mod monsters;
pub mod objects;

fn add_adult_and_baby(
    registry: &mut Registry,
    kinds: &[EntityKind],
    adult: RenderSpec,
    baby: RenderSpec,
) {
    registry.add_many(kinds, adult.with_visible(|st| !st.extras.is_baby));
    registry.add_many(kinds, baby.with_visible(|st| st.extras.is_baby));
}

fn saddle_spec(
    name: &'static str,
    layer: fn() -> LayerDef,
    texture: fn(&EntityState) -> TexturePath,
    setup: fn(&BakedModel, &mut [PartState], &EntityState),
) -> RenderSpec {
    RenderSpec::new(name, layer, texture, setup)
        .with_visible(|st| !st.extras.is_baby && st.extras.saddled)
        .without_hurt_overlay()
        .ignoring_invisibility()
}

fn no_anim(_model: &BakedModel, _parts: &mut [PartState], _st: &EntityState) {}

fn head_anchor(model: &BakedModel, s: &[PartState], _st: &EntityState) -> Anchors {
    Anchors {
        block: s[model.id("head")].transform().to_matrix(),
        ..Anchors::default()
    }
}

fn aged_texture(st: &EntityState, adult: &'static str, baby: &'static str) -> TexturePath {
    (if st.extras.is_baby { baby } else { adult }).into()
}

pub fn register_all(registry: &mut Registry) {
    animals::register(registry);
    aquatic::register(registry);
    humanoid::register(registry);
    monsters::register(registry);
    objects::register(registry);
    held::register(registry);
}
