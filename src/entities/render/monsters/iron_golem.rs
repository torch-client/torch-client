use azalea_registry::builtin::EntityKind;
use bevy::math::{Mat4, Vec3};
use bevy::prelude::Quat;

use crate::entities::TexturePath;
use crate::entities::geom::{BakedModel, PartState};
use crate::entities::models::monsters::iron_golem;
use crate::entities::registry::Registry;
use crate::entities::state::EntityState;
use crate::entities::{Anchors, BlockMount, BlockRef, RenderSpec, RootPose, default_root};
use crate::util::mth::DEG_TO_RAD;

pub fn register(registry: &mut Registry) {
    registry.add(
        EntityKind::IronGolem,
        RenderSpec::new(
            "iron_golem",
            iron_golem::layer,
            texture,
            iron_golem::setup_anim,
        )
        .with_root(root)
        .with_anchors(flower_arm),
    );
    registry.add(
        EntityKind::IronGolem,
        RenderSpec::new(
            "iron_golem_crackiness",
            iron_golem::layer,
            crackiness_texture,
            iron_golem::setup_anim,
        )
        .with_root(root)
        .with_visible(is_cracked),
    );
    registry.add(
        EntityKind::IronGolem,
        RenderSpec::mounted_block(
            "iron_golem_flower",
            poppy,
            BlockMount {
                on_part: true,
                pose: poppy_pose,
                hurt_overlay: false,
            },
        )
        .with_visible(|st| st.extras.offer_flower_ticks > 0)
        .ignoring_invisibility(),
    );
}

fn flower_arm(model: &BakedModel, s: &[PartState], _st: &EntityState) -> Anchors {
    Anchors {
        block: model.chain(s, model.id("right_arm")),
        ..Anchors::default()
    }
}

fn poppy(_st: &EntityState) -> Option<BlockRef> {
    use azalea::block::BlockState;
    use azalea_registry::builtin::BlockKind;
    Some(BlockRef::State(
        BlockState::from(BlockKind::Poppy).id() as u32
    ))
}

fn poppy_pose(_st: &EntityState) -> Mat4 {
    Mat4::from_translation(Vec3::new(-1.1875 + 0.5, 1.0625 + 0.5, -0.9375 + 0.5))
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_rotation_x(-90.0 * DEG_TO_RAD)
        * Mat4::from_translation(Vec3::splat(-0.5))
}

fn texture(_st: &EntityState) -> TexturePath {
    "entity/iron_golem/iron_golem".into()
}

fn crackiness_texture(st: &EntityState) -> TexturePath {
    match st.extras.crackiness {
        3 => "entity/iron_golem/iron_golem_crackiness_high".into(),
        2 => "entity/iron_golem/iron_golem_crackiness_medium".into(),
        _ => "entity/iron_golem/iron_golem_crackiness_low".into(),
    }
}

fn is_cracked(st: &EntityState) -> bool {
    st.extras.crackiness != 0
}

fn root(st: &EntityState) -> RootPose {
    let mut pose = default_root(st);
    if st.walk_speed as f64 >= 0.01 {
        const PERIOD: f32 = 13.0;
        let wp = st.walk_pos + 6.0;
        let triangle_wave = ((wp % PERIOD - 6.5).abs() - 3.25) / 3.25;
        pose.extra_rotation *= Quat::from_rotation_z((6.5 * triangle_wave).to_radians());
    }
    pose
}
