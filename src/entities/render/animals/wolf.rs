use azalea_registry::builtin::EntityKind;

use crate::entities::RenderSpec;
use crate::entities::TexturePath;
use crate::entities::models::animals::wolf;
use crate::entities::registry::Registry;
use crate::entities::render::{add_adult_and_baby, aged_texture};
use crate::entities::state::EntityState;
use crate::items::model::path_or;
use crate::util::mth::srgb_to_linear;

use super::dye;

pub fn register(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Wolf],
        RenderSpec::new("wolf", wolf::layer, texture, wolf::setup_anim).with_tint(wet_shade),
        RenderSpec::new(
            "wolf_baby",
            wolf::baby_layer,
            texture,
            wolf::baby_setup_anim,
        )
        .with_tint(wet_shade),
    );
    registry.add(
        EntityKind::Wolf,
        RenderSpec::new(
            "wolf_armor",
            wolf::armor_layer,
            armor_texture,
            wolf::setup_anim,
        )
        .with_visible(|st| !st.extras.is_baby && st.extras.body_armor.is_some())
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::Wolf,
        RenderSpec::new("wolf_collar", wolf::layer, collar_texture, wolf::setup_anim)
            .with_visible(|st| st.extras.tame && !st.extras.is_baby)
            .with_tint(|st| dye::dye_tint(st.extras.collar_color))
            .without_hurt_overlay(),
    );
    registry.add(
        EntityKind::Wolf,
        RenderSpec::new(
            "wolf_collar_baby",
            wolf::baby_layer,
            collar_texture,
            wolf::baby_setup_anim,
        )
        .with_visible(|st| st.extras.tame && st.extras.is_baby)
        .with_tint(|st| dye::dye_tint(st.extras.collar_color))
        .without_hurt_overlay(),
    );
}

fn wet_shade(st: &EntityState) -> [f32; 4] {
    let shade = st.extras.wet_shade;
    let shade = if shade < 1.0 {
        srgb_to_linear(shade)
    } else {
        1.0
    };
    [shade, shade, shade, 1.0]
}

fn texture(st: &EntityState) -> TexturePath {
    let variant = path_or(st.extras.variant.as_deref(), "pale");
    let angry = st.extras.anger_ticks > 0;
    if let Some(entry) = crate::util::variants::wolf(variant) {
        return entry
            .texture(st.extras.tame, angry, st.extras.is_baby)
            .into();
    }
    let base = if variant == "pale" {
        "wolf".to_string()
    } else {
        format!("wolf_{variant}")
    };
    let state = if st.extras.tame {
        "_tame"
    } else if angry {
        "_angry"
    } else {
        ""
    };
    let baby = if st.extras.is_baby { "_baby" } else { "" };
    format!("entity/wolf/{base}{state}{baby}").into()
}

fn armor_texture(_st: &EntityState) -> TexturePath {
    "entity/equipment/wolf_body/armadillo_scute".into()
}

fn collar_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/wolf/wolf_collar",
        "entity/wolf/wolf_collar_baby",
    )
}
