use crate::entities::geom::{BakedModel, Grow, LayerDef, MeshDef, PartPose, PartState};
use crate::entities::models::humanoid::humanoid::{self, ArmPoses, Limbs};
use crate::entities::state::EntityState;

pub fn layer() -> LayerDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    let head = root.part(
        "head",
        (0, 0),
        [-4.0, -8.0, -4.0, 8.0, 8.0, 8.0],
        PartPose::offset(0.0, -13.0, 0.0),
    );
    head.part_grow(
        "hat",
        (0, 16),
        [-4.0, -8.0, -4.0, 8.0, 8.0, 8.0],
        Grow::all(-0.5),
        PartPose::ZERO,
    );
    root.part(
        "body",
        (32, 16),
        [-4.0, 0.0, -2.0, 8.0, 12.0, 4.0],
        PartPose::offset(0.0, -14.0, 0.0),
    );
    root.part(
        "right_arm",
        (56, 0),
        [-1.0, -2.0, -1.0, 2.0, 30.0, 2.0],
        PartPose::offset(-5.0, -12.0, 0.0),
    );
    root.part_mirror(
        "left_arm",
        (56, 0),
        [-1.0, -2.0, -1.0, 2.0, 30.0, 2.0],
        Grow::NONE,
        PartPose::offset(5.0, -12.0, 0.0),
    );
    root.part(
        "right_leg",
        (56, 0),
        [-1.0, 0.0, -1.0, 2.0, 30.0, 2.0],
        PartPose::offset(-2.0, -5.0, 0.0),
    );
    root.part_mirror(
        "left_leg",
        (56, 0),
        [-1.0, 0.0, -1.0, 2.0, 30.0, 2.0],
        Grow::NONE,
        PartPose::offset(2.0, -5.0, 0.0),
    );
    LayerDef::create(mesh, 64, 32)
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    let mut l = Limbs::load(model, parts);
    humanoid::pose_humanoid(&mut l, st, ArmPoses::default());
    l.head.visible = true;
    for limb in [
        &mut l.right_arm,
        &mut l.left_arm,
        &mut l.right_leg,
        &mut l.left_leg,
    ] {
        limb.x_rot = (limb.x_rot * 0.5).clamp(-0.4, 0.4);
    }
    if st.extras.carried_block.is_some() {
        l.right_arm.x_rot = -0.5;
        l.left_arm.x_rot = -0.5;
        l.right_arm.z_rot = 0.05;
        l.left_arm.z_rot = -0.05;
    }
    if st.extras.creepy {
        l.head.y -= 5.0;
        parts[model.id("hat")].y += 5.0;
    }
    l.store(parts);
}
