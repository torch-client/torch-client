use crate::entities::geom::{BakedModel, CubeList, Grow, LayerDef, MeshDef, PartPose, PartState};
use crate::entities::state::EntityState;

pub fn adult_mesh(g: Grow) -> MeshDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    root.child(
        "head",
        CubeList::new()
            .tex_offs(0, 0)
            .add_box_grow(-2.0, -14.0, -10.0, 4.0, 4.0, 9.0, g)
            .tex_offs(0, 14)
            .add_box_grow(-4.0, -16.0, -6.0, 8.0, 18.0, 6.0, g)
            .tex_offs(17, 0)
            .add_box_grow(-4.0, -19.0, -4.0, 3.0, 3.0, 2.0, g)
            .tex_offs(17, 0)
            .add_box_grow(1.0, -19.0, -4.0, 3.0, 3.0, 2.0, g),
        PartPose::offset(0.0, 7.0, -6.0),
    );
    root.part_grow(
        "body",
        (29, 0),
        [-6.0, -10.0, -7.0, 12.0, 18.0, 10.0],
        g,
        PartPose::offset_rotation(0.0, 5.0, 2.0, std::f32::consts::FRAC_PI_2, 0.0, 0.0),
    );
    root.part_grow(
        "right_chest",
        (45, 28),
        [-3.0, 0.0, 0.0, 8.0, 8.0, 3.0],
        g,
        PartPose::offset_rotation(-8.5, 3.0, 3.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0),
    );
    root.part_grow(
        "left_chest",
        (45, 41),
        [-3.0, 0.0, 0.0, 8.0, 8.0, 3.0],
        g,
        PartPose::offset_rotation(5.5, 3.0, 3.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0),
    );
    let leg = CubeList::new()
        .tex_offs(29, 29)
        .add_box_grow(-2.0, 0.0, -2.0, 4.0, 14.0, 4.0, g);
    root.legs(leg.clone(), leg, [-3.5, 3.5], 10.0, [6.0, -5.0]);
    mesh
}

pub fn baby_mesh(g: Grow) -> MeshDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    root.child(
        "head",
        CubeList::new()
            .tex_offs(0, 0)
            .add_box_grow(-3.0, -9.0, -4.0, 6.0, 11.0, 4.0, g)
            .tex_offs(0, 15)
            .add_box_grow(-1.5, -7.0, -7.0, 3.0, 3.0, 3.0, g)
            .tex_offs(20, 4)
            .add_box_grow(0.5, -11.0, -3.0, 2.0, 2.0, 2.0, g)
            .tex_offs(20, 0)
            .add_box_grow(-2.5, -11.0, -3.0, 2.0, 2.0, 2.0, g),
        PartPose::offset(0.0, 12.0, -4.0),
    );
    root.part_grow(
        "right_hind_leg",
        (0, 45),
        [-1.4, -0.5, -1.5, 3.0, 8.0, 3.0],
        g,
        PartPose::offset(-2.5, 16.5, 4.5),
    );
    root.part_grow(
        "left_hind_leg",
        (12, 45),
        [-1.6, -0.5, -1.5, 3.0, 8.0, 3.0],
        g,
        PartPose::offset(2.5, 16.5, 4.5),
    );
    root.part_grow(
        "right_front_leg",
        (0, 34),
        [-1.4, -0.5, -1.5, 3.0, 8.0, 3.0],
        g,
        PartPose::offset(-2.5, 16.5, -3.5),
    );
    root.part_grow(
        "left_front_leg",
        (12, 34),
        [-1.6, -0.5, -1.5, 3.0, 8.0, 3.0],
        g,
        PartPose::offset(2.5, 16.5, -3.5),
    );
    root.part_grow(
        "body",
        (0, 15),
        [-4.0, -3.0, -8.5, 8.0, 6.0, 13.0],
        g,
        PartPose::offset(0.0, 14.0, 2.5),
    );
    root.part_grow(
        "right_chest",
        (45, 28),
        [-3.0, 0.0, 0.0, 8.0, 8.0, 3.0],
        g,
        PartPose::offset_rotation(-8.5, 4.0, 3.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0),
    );
    root.part_grow(
        "left_chest",
        (45, 41),
        [-3.0, 0.0, 0.0, 8.0, 8.0, 3.0],
        g,
        PartPose::offset_rotation(5.5, 4.0, 3.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0),
    );
    mesh
}

pub fn layer() -> LayerDef {
    LayerDef::create(adult_mesh(Grow::NONE), 128, 64)
}

pub fn decor_layer() -> LayerDef {
    LayerDef::create(adult_mesh(Grow::all(0.5)), 128, 64)
}

pub fn baby_layer() -> LayerDef {
    LayerDef::create(baby_mesh(Grow::NONE), 64, 64)
}

pub fn baby_decor_layer() -> LayerDef {
    LayerDef::create(baby_mesh(Grow::all(0.2)), 64, 64)
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    super::quadruped::setup_anim(model, parts, st);

    let chest = st.extras.has_chest && !st.extras.is_baby;
    parts[model.id("right_chest")].visible = chest;
    parts[model.id("left_chest")].visible = chest;
}
