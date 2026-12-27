use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::TexturePath;
use crate::entities::models::animals::sheep;
use crate::entities::registry::Registry;
use crate::entities::render::{add_adult_and_baby, aged_texture};
use crate::entities::state::EntityState;

use super::dye;

pub fn register(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Sheep],
        RenderSpec::new(
            "sheep",
            sheep::layer,
            |_| "entity/sheep/sheep".into(),
            sheep::setup_anim,
        ),
        RenderSpec::new(
            "sheep_baby",
            sheep::baby_layer,
            |_| "entity/sheep/sheep_baby".into(),
            sheep::setup_anim,
        ),
    );
    registry.add(
        EntityKind::Sheep,
        RenderSpec::new(
            "sheep_wool_undercoat",
            sheep::layer,
            |_| "entity/sheep/sheep_wool_undercoat".into(),
            sheep::setup_anim,
        )
        .with_visible(undercoat_visible)
        .with_tint(dye::sheep_wool_tint),
    );
    registry.add(
        EntityKind::Sheep,
        RenderSpec::new(
            "sheep_wool",
            sheep::fur_layer,
            wool_texture,
            sheep::setup_anim,
        )
        .with_visible(|st| !st.extras.sheared && !st.extras.is_baby)
        .with_tint(dye::sheep_wool_tint)
        .outlined_while_invisible(),
    );
    registry.add(
        EntityKind::Sheep,
        RenderSpec::new(
            "sheep_wool_baby",
            sheep::baby_layer,
            wool_texture,
            sheep::setup_anim,
        )
        .with_visible(|st| !st.extras.sheared && st.extras.is_baby)
        .with_tint(dye::sheep_wool_tint)
        .outlined_while_invisible(),
    );
}

fn wool_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/sheep/sheep_wool",
        "entity/sheep/sheep_wool_baby",
    )
}

fn undercoat_visible(st: &EntityState) -> bool {
    !st.extras.is_baby && (st.extras.magic_name_jeb() || st.extras.wool_color != 0)
}
