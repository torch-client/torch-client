use azalea_registry::builtin::EntityKind;
use bevy::prelude::{Quat, Vec3};

use crate::entities::TexturePath;
use crate::entities::models::humanoid::{armor_stand, mannequin};
use crate::entities::registry::Registry;
use crate::entities::state::{EntityState, Pose};
use crate::entities::{RenderSpec, RootPose, hook_scale_then_translate};

use super::armor;

const AVATAR_SCALE: f32 = 0.937_5;

const CROUCH_RENDER_OFFSET_Y: f32 = -2.0 / 16.0;

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::ArmorStand,
        RenderSpec::new(
            "armor_stand",
            armor_stand::armor_stand_layer,
            armor_stand_texture,
            armor_stand::setup_anim,
        )
        .with_root(armor_stand_root)
        .with_visible(is_big),
    );
    registry.add(
        EntityKind::ArmorStand,
        RenderSpec::new(
            "armor_stand_small",
            armor_stand::armor_stand_small_layer,
            armor_stand_texture,
            armor_stand::setup_anim,
        )
        .with_root(armor_stand_root)
        .with_visible(is_small),
    );
    armor::register_set(
        registry,
        &[EntityKind::ArmorStand],
        [
            "armor_stand_helmet",
            "armor_stand_chestplate",
            "armor_stand_leggings",
            "armor_stand_boots",
        ],
        armor::ARMOR_STAND,
        armor_stand::armor_setup_anim,
        armor::BIG_STAND,
    );
    armor::register_set(
        registry,
        &[EntityKind::ArmorStand],
        [
            "armor_stand_small_helmet",
            "armor_stand_small_chestplate",
            "armor_stand_small_leggings",
            "armor_stand_small_boots",
        ],
        armor::ARMOR_STAND_SMALL,
        armor_stand::armor_setup_anim,
        armor::SMALL_STAND,
    );

    registry.add(
        EntityKind::Mannequin,
        RenderSpec::new(
            "mannequin",
            mannequin::wide_layer,
            mannequin_texture,
            mannequin::body_setup_anim,
        )
        .with_root(avatar_root)
        .with_visible(|st| !st.extras.avatar().skin.slim),
    );
    registry.add(
        EntityKind::Mannequin,
        RenderSpec::new(
            "mannequin_slim",
            mannequin::slim_layer,
            mannequin_texture,
            mannequin::body_setup_anim,
        )
        .with_root(avatar_root)
        .with_visible(|st| st.extras.avatar().skin.slim),
    );
    registry.add(
        EntityKind::Mannequin,
        RenderSpec::new(
            "mannequin_cape",
            mannequin::cape_layer,
            cape_texture,
            |model, parts, st| {
                let over_chestplate =
                    armor::has_layer(st.extras.armor_look[1], armor::LAYER_HUMANOID);
                mannequin::cape_setup_anim(model, parts, st, over_chestplate);
            },
        )
        .with_root(avatar_root)
        .with_visible(cape_shown)
        .without_hurt_overlay(),
    );
    registry.add(
        EntityKind::Mannequin,
        RenderSpec::new(
            "mannequin_arrows",
            mannequin::arrows_layer,
            |_| "entity/projectiles/arrow".into(),
            mannequin::arrows_setup_anim,
        )
        .with_root(avatar_root)
        .with_visible(|st| st.extras.avatar().arrows > 0)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    registry.add(
        EntityKind::Mannequin,
        RenderSpec::new(
            "mannequin_stingers",
            mannequin::stingers_layer,
            |_| "entity/bee/bee_stinger".into(),
            mannequin::stingers_setup_anim,
        )
        .with_root(avatar_root)
        .with_visible(|st| st.extras.avatar().stingers > 0)
        .without_hurt_overlay()
        .ignoring_invisibility(),
    );
    armor::register_set(
        registry,
        &[EntityKind::Mannequin],
        [
            "mannequin_helmet",
            "mannequin_chestplate",
            "mannequin_leggings",
            "mannequin_boots",
        ],
        armor::HUMANOID,
        mannequin::setup_anim,
        armor::FILLED,
    );
}

fn is_big(st: &EntityState) -> bool {
    !st.extras.small
}

fn is_small(st: &EntityState) -> bool {
    st.extras.small
}

fn armor_stand_texture(_st: &EntityState) -> TexturePath {
    "entity/armorstand/armorstand".into()
}

fn mannequin_texture(st: &EntityState) -> TexturePath {
    st.extras.avatar().skin.body.into()
}

fn cape_texture(st: &EntityState) -> TexturePath {
    let skin = st.extras.avatar().skin;
    skin.cape.unwrap_or(skin.body).into()
}

fn cape_shown(st: &EntityState) -> bool {
    st.extras.avatar().shown_cape().is_some()
        && !armor::has_layer(st.extras.armor_look[1], armor::LAYER_WINGS)
}

fn armor_stand_root(st: &EntityState) -> RootPose {
    let mut rotation = Quat::from_rotation_y((180.0 - st.body_rot).to_radians());
    if st.extras.wiggle < 5.0 {
        rotation *= Quat::from_rotation_y(
            ((st.extras.wiggle / 1.5 * std::f32::consts::PI).sin() * 3.0).to_radians(),
        );
    }
    RootPose {
        rotation,
        scale: st.scale,
        ..RootPose::default()
    }
}

fn avatar_root(st: &EntityState) -> RootPose {
    let mut pose = crate::entities::setup_rotations(st, 90.0);
    pose.hook = hook_scale_then_translate(Vec3::splat(AVATAR_SCALE), Vec3::ZERO);
    let swim = st.extras.swim_amount;
    if st.extras.fall_flying {
        if !st.is_auto_spin_attack {
            let degrees = st.extras.fall_flying_scale * (-90.0 - st.x_rot);
            pose.extra_rotation *= Quat::from_rotation_x(degrees.to_radians());
        }
        pose.extra_rotation *= Quat::from_rotation_y(st.extras.flying_y_rot);
    } else if swim > 0.0 {
        let flat = if st.is_in_water {
            -90.0 - st.x_rot
        } else {
            -90.0
        };
        pose.extra_rotation *= Quat::from_rotation_x((swim * flat).to_radians());
        if st.has_pose(Pose::Swimming) {
            pose.extra_offset += pose.extra_rotation * Vec3::new(0.0, -1.0, 0.3);
        }
    }
    if st.extras.crouching {
        pose.world_offset.y += st.scale * CROUCH_RENDER_OFFSET_Y;
    }
    pose
}
