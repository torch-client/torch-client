use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::TexturePath;
use crate::entities::models::aquatic::ghast;
use crate::entities::registry::Registry;
use crate::entities::render::add_adult_and_baby;
use crate::entities::state::EntityState;
use crate::items::model::path_or;

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::Ghast,
        RenderSpec::new(
            "ghast",
            ghast::ghast_layer,
            ghast_texture,
            ghast::ghast_setup,
        ),
    );

    add_adult_and_baby(
        registry,
        &[EntityKind::HappyGhast],
        RenderSpec::new(
            "happy_ghast",
            ghast::happy_ghast_layer,
            |_| "entity/ghast/happy_ghast".into(),
            ghast::happy_ghast_setup,
        ),
        RenderSpec::new(
            "happy_ghast_baby",
            ghast::happy_ghast_baby_layer,
            |_| "entity/ghast/happy_ghast_baby".into(),
            ghast::happy_ghast_setup,
        ),
    );
    registry.add(
        EntityKind::HappyGhast,
        RenderSpec::new(
            "happy_ghast_harness",
            ghast::harness_layer,
            harness_texture,
            ghast::harness_setup,
        )
        .with_visible(shows_adult_harness)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::HappyGhast,
        RenderSpec::new(
            "happy_ghast_baby_harness",
            ghast::baby_harness_layer,
            harness_texture,
            ghast::harness_setup,
        )
        .with_visible(shows_baby_harness)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::HappyGhast,
        RenderSpec::new(
            "happy_ghast_ropes",
            ghast::happy_ghast_ropes_layer,
            ropes_texture,
            ghast::happy_ghast_setup,
        )
        .with_visible(shows_adult_ropes)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::HappyGhast,
        RenderSpec::new(
            "happy_ghast_baby_ropes",
            ghast::happy_ghast_baby_ropes_layer,
            ropes_texture,
            ghast::happy_ghast_setup,
        )
        .with_visible(shows_baby_ropes)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
}

fn ghast_texture(st: &EntityState) -> TexturePath {
    if st.extras.charged {
        "entity/ghast/ghast_shooting".into()
    } else {
        "entity/ghast/ghast".into()
    }
}

fn shows_adult_harness(st: &EntityState) -> bool {
    !st.extras.is_baby && st.extras.body_armor.is_some()
}

fn shows_baby_harness(st: &EntityState) -> bool {
    st.extras.is_baby && st.extras.body_armor.is_some()
}

fn shows_adult_ropes(st: &EntityState) -> bool {
    shows_adult_harness(st) && st.extras.ridden
}

fn shows_baby_ropes(st: &EntityState) -> bool {
    shows_baby_harness(st) && st.extras.ridden
}

fn ropes_texture(_st: &EntityState) -> TexturePath {
    "entity/ghast/happy_ghast_ropes".into()
}

fn harness_texture(st: &EntityState) -> TexturePath {
    let asset = path_or(st.extras.body_armor, "white_harness");
    let color = asset.strip_suffix("_harness").unwrap_or("white");
    let color = if crate::util::dye::id_by_name(color).is_some() {
        color
    } else {
        "white"
    };
    format!("entity/equipment/happy_ghast_body/{color}_harness").into()
}
