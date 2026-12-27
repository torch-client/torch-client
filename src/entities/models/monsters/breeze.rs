#![allow(clippy::approx_constant)]

use crate::entities::geom::{BakedModel, CubeList, LayerDef, MeshDef, PartPose, PartState};
use crate::entities::keyframe;
use crate::entities::models::monsters::breeze_anim;
use crate::entities::state::EntityState;

fn base_mesh() -> MeshDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    let body = root.child("body", CubeList::new(), PartPose::offset(0.0, 0.0, 0.0));
    let rods = body.child("rods", CubeList::new(), PartPose::offset(0.0, 8.0, 0.0));
    for (name, pose) in [
        (
            "rod_1",
            PartPose::offset_rotation(2.5981, -3.0, 1.5, -2.7489, -1.0472, 3.1416),
        ),
        (
            "rod_2",
            PartPose::offset_rotation(-2.5981, -3.0, 1.5, -2.7489, 1.0472, 3.1416),
        ),
        (
            "rod_3",
            PartPose::offset_rotation(0.0, -3.0, -3.0, 0.3927, 0.0, 0.0),
        ),
    ] {
        rods.part(name, (0, 17), [-1.0, 0.0, -3.0, 2.0, 8.0, 2.0], pose);
    }
    let head_cubes = CubeList::new()
        .tex_offs(4, 24)
        .add_box(-5.0, -5.0, -4.2, 10.0, 3.0, 4.0)
        .tex_offs(0, 0)
        .add_box(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0);
    let head = body.child("head", head_cubes.clone(), PartPose::offset(0.0, 4.0, 0.0));
    head.child("eyes", head_cubes, PartPose::offset(0.0, 0.0, 0.0));

    let wind_body = root.child(
        "wind_body",
        CubeList::new(),
        PartPose::offset(0.0, 0.0, 0.0),
    );
    let wind_bottom = wind_body.part(
        "wind_bottom",
        (1, 83),
        [-2.5, -7.0, -2.5, 5.0, 7.0, 5.0],
        PartPose::offset(0.0, 24.0, 0.0),
    );
    let wind_mid = wind_bottom.child(
        "wind_mid",
        CubeList::new()
            .tex_offs(74, 28)
            .add_box(-6.0, -6.0, -6.0, 12.0, 6.0, 12.0)
            .tex_offs(78, 32)
            .add_box(-4.0, -6.0, -4.0, 8.0, 6.0, 8.0)
            .tex_offs(49, 71)
            .add_box(-2.5, -6.0, -2.5, 5.0, 6.0, 5.0),
        PartPose::offset(0.0, -7.0, 0.0),
    );
    wind_mid.child(
        "wind_top",
        CubeList::new()
            .tex_offs(0, 0)
            .add_box(-9.0, -8.0, -9.0, 18.0, 8.0, 18.0)
            .tex_offs(6, 6)
            .add_box(-6.0, -8.0, -6.0, 12.0, 8.0, 12.0)
            .tex_offs(105, 57)
            .add_box(-2.5, -8.0, -2.5, 5.0, 8.0, 5.0),
        PartPose::offset(0.0, -6.0, 0.0),
    );
    mesh
}

pub fn layer() -> LayerDef {
    LayerDef::create(
        base_mesh().retain(|name| matches!(name, "head" | "eyes" | "rod_1" | "rod_2" | "rod_3")),
        32,
        32,
    )
}

pub fn wind_layer() -> LayerDef {
    LayerDef::create(
        base_mesh().retain(|name| matches!(name, "wind_bottom" | "wind_mid" | "wind_top")),
        128,
        128,
    )
}

pub fn eyes_layer() -> LayerDef {
    LayerDef::create(base_mesh().retain(|name| name == "eyes"), 32, 32)
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    use crate::entities::state::anim_slot::breeze as slot;
    let states = &st.extras.anim;
    let age = st.age_ticks;
    keyframe::apply_state(&breeze_anim::IDLE, model, parts, states[slot::IDLE], age);
    keyframe::apply_state(&breeze_anim::SHOOT, model, parts, states[slot::SHOOT], age);
    keyframe::apply_state(&breeze_anim::SLIDE, model, parts, states[slot::SLIDE], age);
    keyframe::apply_state(
        &breeze_anim::SLIDE_BACK,
        model,
        parts,
        states[slot::SLIDE_BACK],
        age,
    );
    keyframe::apply_state(
        &breeze_anim::INHALE,
        model,
        parts,
        states[slot::INHALE],
        age,
    );
    keyframe::apply_state(
        &breeze_anim::JUMP,
        model,
        parts,
        states[slot::LONG_JUMP],
        age,
    );
}
