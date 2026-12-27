use crate::entities::geom::{BakedModel, CubeList, Grow, LayerDef, MeshDef, PartPose, PartState};
use crate::entities::models::animals::quadruped;
use crate::entities::state::EntityState;

pub fn body_layer(g: Grow) -> LayerDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    root.part_grow(
        "head",
        (0, 0),
        [-4.0, -8.0, -4.0, 8.0, 8.0, 8.0],
        g,
        PartPose::offset(0.0, 6.0, 0.0),
    );
    root.part_grow(
        "body",
        (16, 16),
        [-4.0, 0.0, -2.0, 8.0, 12.0, 4.0],
        g,
        PartPose::offset(0.0, 6.0, 0.0),
    );
    let leg = CubeList::new()
        .tex_offs(0, 16)
        .add_box_grow(-2.0, 0.0, -2.0, 4.0, 6.0, 4.0, g);
    root.legs(leg.clone(), leg, [-2.0, 2.0], 18.0, [4.0, -4.0]);
    LayerDef::create(mesh, 64, 32)
}

pub fn layer() -> LayerDef {
    body_layer(Grow::NONE)
}

pub fn armor_layer() -> LayerDef {
    body_layer(Grow::all(2.0))
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    parts[model.id("head")].look(st);
    let legs = [
        model.id("left_hind_leg"),
        model.id("right_hind_leg"),
        model.id("left_front_leg"),
        model.id("right_front_leg"),
    ];
    quadruped::walk(parts, legs, st);
}
