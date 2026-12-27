use std::f32::consts::PI;

use bevy::math::{EulerRot, Vec3};

use crate::entities::geom::{BakedModel, CubeList, Grow, LayerDef, PartPose, PartState};
use crate::entities::state::{Avatar, EntityState};
use crate::renderer::anim::arm_poses;
use crate::renderer::player_model::{avatar_layers, player_parts};

use super::humanoid::{self, ArmPoses, Limbs};

pub fn wide_layer() -> LayerDef {
    LayerDef::create(humanoid::player_mesh(Grow::NONE, false), 64, 64)
}

pub fn slim_layer() -> LayerDef {
    LayerDef::create(humanoid::player_mesh(Grow::NONE, true), 64, 64)
}

pub fn cape_layer() -> LayerDef {
    let mut mesh = humanoid::player_mesh(Grow::NONE, false).retain(|_| false);
    mesh.root().get("body").child(
        "cape",
        CubeList::new().tex_offs(0, 0).add_box_tex_scale(
            -5.0,
            0.0,
            -1.0,
            10.0,
            16.0,
            1.0,
            Grow::NONE,
            1.0,
            0.5,
        ),
        PartPose::offset_rotation(0.0, 0.0, 2.0, 0.0, PI, 0.0),
    );
    LayerDef::create(mesh, 64, 64)
}

fn avatar_arm_poses(st: &EntityState) -> ArmPoses {
    let using_hand = if st.extras.using_item {
        Some(st.extras.use_offhand)
    } else {
        None
    };
    let (main, off) = arm_poses(
        &st.extras.main_hand,
        &st.extras.off_hand,
        using_hand,
        st.swing_kind
            .map(|kind| (st.swing_left != st.extras.left_handed, kind)),
    );
    if st.extras.left_handed {
        ArmPoses {
            right: off,
            left: main,
        }
    } else {
        ArmPoses {
            right: main,
            left: off,
        }
    }
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    let mut l = Limbs::load(model, parts);
    humanoid::pose_humanoid(&mut l, st, avatar_arm_poses(st));
    l.store(parts);
}

const OVERLAYS: [(&str, u8); 6] = [
    ("jacket", 1),
    ("left_sleeve", 2),
    ("right_sleeve", 3),
    ("left_pants", 4),
    ("right_pants", 5),
    ("hat", 6),
];

pub fn body_setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    setup_anim(model, parts, st);
    let avatar = st.extras.avatar();
    if avatar.parts & Avatar::ALL_PARTS == Avatar::ALL_PARTS {
        return;
    }
    for (name, bit) in OVERLAYS {
        if let Some(id) = model.find(name) {
            parts[id].visible = avatar.shows(bit);
        }
    }
}

const OVER_CHESTPLATE: Vec3 = Vec3::new(0.0, -0.053_125 * 16.0, 0.068_75 * 16.0);

pub fn cape_setup_anim(
    model: &BakedModel,
    parts: &mut [PartState],
    st: &EntityState,
    over_chestplate: bool,
) {
    setup_anim(model, parts, st);
    if over_chestplate {
        let Vec3 { x, y, z } = OVER_CHESTPLATE;
        parts[model.id("body")].offset_pos(x, y, z);
    }
    let (z, y, x) =
        crate::renderer::player_model::cape_rotation(st.extras.cape).to_euler(EulerRot::ZYX);
    parts[model.id("cape")].set_rotation(x, y, z);
}

const MAX_STUCK: usize = 30;

fn stuck_layer(item: LayerDef) -> LayerDef {
    let mut mesh = humanoid::player_mesh(Grow::NONE, false).retain(|_| false);
    for i in 0..MAX_STUCK {
        mesh.root().graft(&format!("stuck_{i}"), item.mesh.clone());
    }
    LayerDef::create(mesh, item.tex_w, item.tex_h)
}

pub fn arrows_layer() -> LayerDef {
    stuck_layer(crate::entities::models::objects::projectile::arrow_layer())
}

pub fn stingers_layer() -> LayerDef {
    stuck_layer(crate::entities::models::aquatic::bee::stinger_layer())
}

pub fn arrows_setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    stuck_setup_anim(model, parts, st, st.extras.avatar().arrows, false);
}

pub fn stingers_setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    stuck_setup_anim(model, parts, st, st.extras.avatar().stingers, true);
}

fn stuck_setup_anim(
    model: &BakedModel,
    parts: &mut [PartState],
    st: &EntityState,
    count: u32,
    on_surface: bool,
) {
    setup_anim(model, parts, st);
    let children = &model.parts[0].children;
    let items = &children[children.len() - MAX_STUCK..];
    for &item in items {
        parts[item].visible = false;
    }
    let slim = st.extras.avatar().skin.slim;
    let count = count.min(MAX_STUCK as u32);
    for (&item, (part, local)) in items
        .iter()
        .zip(avatar_layers::placements(st.id, count, slim, on_surface))
    {
        let body = parts[model.id(player_parts(slim)[part].name)].transform();
        let at = body.transform_point(local.translation / 16.0) * 16.0;
        let (z, y, x) = (body.rotation * local.rotation).to_euler(EulerRot::ZYX);
        let state = &mut parts[item];
        state.set_pos(at.x, at.y, at.z);
        state.set_rotation(x, y, z);
        state.visible = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::geom::bake;
    use azalea_registry::builtin::EntityKind;

    fn mannequin(avatar: Avatar) -> EntityState {
        let mut st = EntityState::new(0, EntityKind::Mannequin);
        st.extras.shared_mut().avatar = Some(Box::new(avatar));
        st
    }

    #[test]
    fn a_hidden_layer_hides_its_part() {
        for (hidden, bit) in OVERLAYS {
            let st = mannequin(Avatar {
                parts: Avatar::ALL_PARTS & !(1 << bit),
                ..Avatar::DEFAULT
            });
            for layer in [wide_layer(), slim_layer()] {
                let model = bake(&layer);
                let mut parts = model.rest_pose();
                body_setup_anim(&model, &mut parts, &st);
                for (name, _) in OVERLAYS {
                    assert_eq!(
                        parts[model.id(name)].visible,
                        name != hidden,
                        "{name} with {hidden} off"
                    );
                }
            }
        }
    }

    #[test]
    fn stuck_items_follow_the_body() {
        let model = bake(&arrows_layer());
        let items = model.parts[0].children[model.parts[0].children.len() - MAX_STUCK..].to_vec();
        for (count, shown) in [(0, 0), (5, 5), (200, MAX_STUCK)] {
            let st = mannequin(Avatar {
                arrows: count,
                ..Avatar::DEFAULT
            });
            let mut parts = model.rest_pose();
            arrows_setup_anim(&model, &mut parts, &st);
            assert_eq!(items.iter().filter(|&&id| parts[id].visible).count(), shown);
            for (&id, (part, local)) in
                items
                    .iter()
                    .zip(avatar_layers::placements(0, shown as u32, true, false))
            {
                let body = parts[model.id(player_parts(true)[part].name)].transform();
                let got = parts[id].transform();
                assert!(
                    (got.translation - body.transform_point(local.translation / 16.0)).length()
                        < 1e-5
                );
                assert!(got.rotation.dot(body.rotation * local.rotation).abs() > 0.999_99);
            }
        }
    }

    #[test]
    fn the_cape_part_takes_the_whole_rotation() {
        let model = bake(&cape_layer());
        for cape in [[0.0; 3], [32.0, 150.0, 20.0], [-6.0, 40.0, -20.0]] {
            let mut st = mannequin(Avatar::DEFAULT);
            st.extras.cape = cape;
            let mut parts = model.rest_pose();
            cape_setup_anim(&model, &mut parts, &st, false);
            let got = parts[model.id("cape")].transform().rotation;
            let want = crate::renderer::player_model::cape_rotation(cape);
            assert!(
                got.dot(want).abs() > 0.999_99,
                "{cape:?}: {got:?} against {want:?}"
            );
        }
    }
}
