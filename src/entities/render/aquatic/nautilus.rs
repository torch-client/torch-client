use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::TexturePath;
use crate::entities::models::aquatic::nautilus;
use crate::entities::registry::Registry;
use crate::entities::render::humanoid::armor;
use crate::entities::render::{add_adult_and_baby, saddle_spec};
use crate::entities::state::EntityState;
use crate::items::model::path_or;

pub fn register(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Nautilus],
        RenderSpec::new(
            "nautilus",
            nautilus::nautilus_layer,
            |_| "entity/nautilus/nautilus".into(),
            nautilus::setup_anim,
        ),
        RenderSpec::new(
            "nautilus_baby",
            nautilus::baby_layer,
            |_| "entity/nautilus/nautilus_baby".into(),
            nautilus::setup_anim,
        ),
    );
    registry.add(
        EntityKind::Nautilus,
        RenderSpec::new(
            "nautilus_armor",
            nautilus::armor_layer,
            body_armor_texture,
            nautilus::setup_anim,
        )
        .with_visible(shows_body_armor)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::Nautilus,
        saddle_spec(
            "nautilus_saddle",
            nautilus::saddle_layer,
            saddle_texture,
            nautilus::setup_anim,
        ),
    );

    registry.add(
        EntityKind::ZombieNautilus,
        RenderSpec::new(
            "zombie_nautilus",
            nautilus::nautilus_layer,
            zombie_texture,
            nautilus::setup_anim,
        )
        .with_visible(is_plain_zombie),
    );
    registry.add(
        EntityKind::ZombieNautilus,
        RenderSpec::new(
            "zombie_nautilus_coral",
            nautilus::zombie_coral_layer,
            zombie_texture,
            nautilus::zombie_coral_setup,
        )
        .with_visible(is_coral_zombie),
    );
    registry.add(
        EntityKind::ZombieNautilus,
        RenderSpec::new(
            "zombie_nautilus_armor",
            nautilus::armor_layer,
            body_armor_texture,
            nautilus::setup_anim,
        )
        .with_visible(shows_body_armor)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::ZombieNautilus,
        saddle_spec(
            "zombie_nautilus_saddle",
            nautilus::saddle_layer,
            saddle_texture,
            nautilus::setup_anim,
        ),
    );
}

fn variant(st: &EntityState) -> &str {
    path_or(st.extras.variant.as_deref(), "temperate")
}

fn is_coral_zombie(st: &EntityState) -> bool {
    variant(st) == "warm"
}

fn is_plain_zombie(st: &EntityState) -> bool {
    !is_coral_zombie(st)
}

fn zombie_texture(st: &EntityState) -> TexturePath {
    if is_coral_zombie(st) {
        "entity/nautilus/zombie_nautilus_coral".into()
    } else {
        "entity/nautilus/zombie_nautilus".into()
    }
}

fn shows_body_armor(st: &EntityState) -> bool {
    !st.extras.is_baby && armor::has_layer(st.extras.body_look, armor::LAYER_NAUTILUS_BODY)
}

fn body_armor_texture(st: &EntityState) -> TexturePath {
    armor::slot_texture(st.extras.body_look, armor::LAYER_NAUTILUS_BODY).into()
}

fn saddle_texture(_st: &EntityState) -> TexturePath {
    "entity/equipment/nautilus_saddle/saddle".into()
}
