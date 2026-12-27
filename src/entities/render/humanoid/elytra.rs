use azalea_registry::builtin::EntityKind;

use crate::entities::geom::{BakedModel, PartState};
use crate::entities::models::humanoid::elytra as model;
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{RenderSpec, TexturePath};

use super::armor::{self, LAYER_WINGS};

pub fn register(registry: &mut Registry, kinds: &[EntityKind]) {
    registry.add_many(
        kinds,
        RenderSpec::new("elytra", model::layer, texture, setup)
            .with_visible(visible)
            .with_armor_glint(armor::foil::<1>)
            .without_hurt_overlay()
            .ignoring_invisibility(),
    );
    registry.add_many(
        kinds,
        RenderSpec::new("elytra_baby", model::baby_layer, texture, setup)
            .with_visible(visible_baby)
            .with_armor_glint(armor::foil::<1>)
            .without_hurt_overlay()
            .ignoring_invisibility(),
    );
}

fn texture(st: &EntityState) -> TexturePath {
    if let Some(avatar) = st.extras.avatar.as_deref()
        && let Some(own) = avatar.skin.elytra.or(avatar.shown_cape())
        && armor::takes_player_texture(st.extras.armor_look[1])
    {
        return own.into();
    }
    armor::slot_texture(st.extras.armor_look[1], LAYER_WINGS).into()
}

fn wearing(st: &EntityState) -> bool {
    armor::has_layer(st.extras.armor_look[1], LAYER_WINGS)
}

fn visible(st: &EntityState) -> bool {
    wearing(st) && !st.extras.is_baby
}

fn visible_baby(st: &EntityState) -> bool {
    wearing(st) && st.extras.is_baby
}

fn setup(model_def: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    let (left, right) = model::wing_angles(st.extras.elytra, st.extras.crouching);
    for (name, [y, x_rot, y_rot, z_rot]) in [("left_wing", left), ("right_wing", right)] {
        let Some(id) = model_def.find(name) else {
            continue;
        };
        let part = &mut parts[id];
        part.y = y;
        part.x_rot = x_rot;
        part.y_rot = y_rot;
        part.z_rot = z_rot;
    }
}
