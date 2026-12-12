use azalea_registry::builtin::EntityKind;
use bevy::prelude::{Quat, Vec3};

use crate::entities::TexturePath;
use crate::entities::models::humanoid::zombie;
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{RenderSpec, RootPose, rotate_around, setup_rotations};

use super::armor;
use crate::entities::render::{add_adult_and_baby, aged_texture};

pub fn register(registry: &mut Registry) {
    register_zombie(registry);
    register_husk(registry);
    register_drowned(registry);
    register_frostbite(registry);
    register_giant(registry);
}

fn register_zombie(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Zombie],
        RenderSpec::new(
            "zombie",
            zombie::zombie_layer,
            zombie_texture,
            zombie::setup_anim,
        ),
        RenderSpec::new(
            "zombie_baby",
            zombie::baby_zombie_layer,
            zombie_texture,
            zombie::setup_anim,
        ),
    );
    armor::register_set(
        registry,
        &[EntityKind::Zombie],
        [
            "zombie_helmet",
            "zombie_chestplate",
            "zombie_leggings",
            "zombie_boots",
        ],
        armor::HUMANOID,
        zombie::setup_anim,
        armor::ADULT,
    );
}

fn zombie_texture(st: &EntityState) -> TexturePath {
    aged_texture(st, "entity/zombie/zombie", "entity/zombie/zombie_baby")
}

fn register_husk(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Husk],
        RenderSpec::new("husk", zombie::husk_layer, husk_texture, zombie::setup_anim),
        RenderSpec::new(
            "husk_baby",
            zombie::baby_zombie_layer,
            husk_texture,
            zombie::setup_anim,
        ),
    );
    armor::register_set(
        registry,
        &[EntityKind::Husk],
        [
            "husk_helmet",
            "husk_chestplate",
            "husk_leggings",
            "husk_boots",
        ],
        armor::HUSK,
        zombie::setup_anim,
        armor::ADULT,
    );
}

fn husk_texture(st: &EntityState) -> TexturePath {
    aged_texture(st, "entity/zombie/husk", "entity/zombie/husk_baby")
}

fn register_drowned(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Drowned],
        RenderSpec::new(
            "drowned",
            zombie::drowned_layer,
            drowned_texture,
            zombie::drowned_setup_anim,
        )
        .with_root(drowned_root),
        RenderSpec::new(
            "drowned_baby",
            zombie::baby_drowned_layer,
            drowned_texture,
            zombie::drowned_setup_anim,
        )
        .with_root(drowned_root),
    );
    add_adult_and_baby(
        registry,
        &[EntityKind::Drowned],
        RenderSpec::new(
            "drowned_outer",
            zombie::drowned_outer_layer,
            drowned_outer_texture,
            zombie::drowned_setup_anim,
        )
        .with_root(drowned_root),
        RenderSpec::new(
            "drowned_baby_outer",
            zombie::baby_drowned_outer_layer,
            drowned_outer_texture,
            zombie::drowned_setup_anim,
        )
        .with_root(drowned_root),
    );
    armor::register_set(
        registry,
        &[EntityKind::Drowned],
        [
            "drowned_helmet",
            "drowned_chestplate",
            "drowned_leggings",
            "drowned_boots",
        ],
        armor::HUMANOID,
        zombie::drowned_setup_anim,
        armor::ADULT,
    );
}

fn register_frostbite(registry: &mut Registry) {
    add_adult_and_baby(
        registry,
        &[EntityKind::Frostbite],
        RenderSpec::new(
            "frostbite",
            zombie::drowned_layer,
            frostbite_texture,
            zombie::setup_anim,
        ),
        RenderSpec::new(
            "frostbite_baby",
            zombie::baby_zombie_layer,
            frostbite_texture,
            zombie::setup_anim,
        ),
    );
    registry.add(
        EntityKind::Frostbite,
        RenderSpec::new(
            "frostbite_outer",
            zombie::frostbite_outer_layer,
            frostbite_outer_texture,
            zombie::setup_anim,
        )
        .with_visible(|st| !st.extras.is_baby),
    );
    armor::register_set(
        registry,
        &[EntityKind::Frostbite],
        [
            "frostbite_helmet",
            "frostbite_chestplate",
            "frostbite_leggings",
            "frostbite_boots",
        ],
        armor::HUMANOID,
        zombie::setup_anim,
        armor::ADULT,
    );
}

fn frostbite_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/zombie/frostbite",
        "entity/zombie/frostbite_baby",
    )
}

fn frostbite_outer_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/zombie/frostbite_outer_layer",
        "entity/zombie/frostbite_outer_layer_baby",
    )
}

fn drowned_texture(st: &EntityState) -> TexturePath {
    aged_texture(st, "entity/zombie/drowned", "entity/zombie/drowned_baby")
}

fn drowned_outer_texture(st: &EntityState) -> TexturePath {
    aged_texture(
        st,
        "entity/zombie/drowned_outer_layer",
        "entity/zombie/drowned_outer_layer_baby",
    )
}

fn drowned_root(st: &EntityState) -> RootPose {
    let mut pose = setup_rotations(st, 90.0);
    let swim = st.extras.swim_amount;
    if swim > 0.0 {
        let degrees = swim * (-10.0 - st.x_rot);
        let about = rotate_around(
            Quat::from_rotation_x(degrees.to_radians()),
            Vec3::new(0.0, st.bounding_box_height / 2.0 / st.scale, 0.0),
        );
        pose.extra_offset += about.translation;
        pose.extra_rotation *= about.rotation;
    }
    pose
}

fn register_giant(registry: &mut Registry) {
    registry.add(
        EntityKind::Giant,
        RenderSpec::new(
            "giant",
            zombie::giant_layer,
            giant_texture,
            zombie::setup_anim,
        ),
    );
    armor::register_set(
        registry,
        &[EntityKind::Giant],
        [
            "giant_helmet",
            "giant_chestplate",
            "giant_leggings",
            "giant_boots",
        ],
        armor::GIANT,
        zombie::setup_anim,
        armor::FILLED,
    );
}

fn giant_texture(_st: &EntityState) -> TexturePath {
    "entity/zombie/zombie".into()
}
