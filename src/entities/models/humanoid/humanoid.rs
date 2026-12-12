use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

use crate::entities::geom::{
    BakedModel, CubeList, Grow, LayerDef, MeshDef, PartDef, PartId, PartPose, PartState,
};
use crate::entities::living::SwingKind;
use crate::entities::state::EntityState;
use crate::renderer::anim::{ArmPose, HeldItem, UseAnimation, use_animation};

use crate::util::mth::ease::{in_out_expo, in_out_sine, in_quad, out_quart};
pub use crate::util::mth::rot_lerp_rad;
pub use crate::util::mth::{DEG_TO_RAD, RAD_TO_DEG};
use crate::util::mth::{lerp, progress};

pub const OVERLAY_SCALE: f32 = 0.25;

pub const HAT_OVERLAY_SCALE: f32 = 0.5;

pub const LEGGINGS_OVERLAY_SCALE: f32 = -0.1;

const DUCK_WALK_ROTATION: f32 = 0.005;

const SPYGLASS_ARM_ROT_Y: f32 = 0.261_799_4;
const SPYGLASS_ARM_ROT_X: f32 = 1.919_862_2;
const SPYGLASS_ARM_CROUCH_ROT_X: f32 = 0.261_799_4;

const HIGHEST_SHIELD_BLOCKING_ANGLE: f32 = -1.396_263_4;
pub(crate) const LOWEST_SHIELD_BLOCKING_ANGLE: f32 = 0.436_332_32;

pub(crate) const HORIZONTAL_SHIELD_MOVEMENT_LIMIT: f32 = 0.523_598_8;

const TOOT_HORN_XROT_BASE: f32 = 1.483_529_8;
const TOOT_HORN_YROT_BASE: f32 = 0.523_598_8;

pub fn create_mesh(g: Grow, y_offset: f32) -> MeshDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    let head = root.child(
        "head",
        CubeList::new()
            .tex_offs(0, 0)
            .add_box_grow(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, g),
        PartPose::offset(0.0, 0.0 + y_offset, 0.0),
    );
    head.child(
        "hat",
        CubeList::new().tex_offs(32, 0).add_box_grow(
            -4.0,
            -8.0,
            -4.0,
            8.0,
            8.0,
            8.0,
            g.extend(HAT_OVERLAY_SCALE),
        ),
        PartPose::ZERO,
    );
    root.child(
        "body",
        CubeList::new()
            .tex_offs(16, 16)
            .add_box_grow(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0, g),
        PartPose::offset(0.0, 0.0 + y_offset, 0.0),
    );
    root.child(
        "right_arm",
        CubeList::new()
            .tex_offs(40, 16)
            .add_box_grow(-3.0, -2.0, -2.0, 4.0, 12.0, 4.0, g),
        PartPose::offset(-5.0, 2.0 + y_offset, 0.0),
    );
    root.child(
        "left_arm",
        CubeList::new()
            .tex_offs(40, 16)
            .mirror()
            .add_box_grow(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0, g),
        PartPose::offset(5.0, 2.0 + y_offset, 0.0),
    );
    root.child(
        "right_leg",
        CubeList::new()
            .tex_offs(0, 16)
            .add_box_grow(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, g),
        PartPose::offset(-1.9, 12.0 + y_offset, 0.0),
    );
    root.child(
        "left_leg",
        CubeList::new()
            .tex_offs(0, 16)
            .mirror()
            .add_box_grow(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, g),
        PartPose::offset(1.9, 12.0 + y_offset, 0.0),
    );
    mesh
}

pub fn player_mesh(g: Grow, slim: bool) -> MeshDef {
    let mut mesh = create_mesh(g, 0.0);
    let root = mesh.root();
    if slim {
        let left_arm = root.child(
            "left_arm",
            CubeList::new()
                .tex_offs(32, 48)
                .add_box_grow(-1.0, -2.0, -2.0, 3.0, 12.0, 4.0, g),
            PartPose::offset(5.0, 2.0, 0.0),
        );
        left_arm.child(
            "left_sleeve",
            CubeList::new().tex_offs(48, 48).add_box_grow(
                -1.0,
                -2.0,
                -2.0,
                3.0,
                12.0,
                4.0,
                g.extend(OVERLAY_SCALE),
            ),
            PartPose::ZERO,
        );
        let right_arm = root.child(
            "right_arm",
            CubeList::new()
                .tex_offs(40, 16)
                .add_box_grow(-2.0, -2.0, -2.0, 3.0, 12.0, 4.0, g),
            PartPose::offset(-5.0, 2.0, 0.0),
        );
        right_arm.child(
            "right_sleeve",
            CubeList::new().tex_offs(40, 32).add_box_grow(
                -2.0,
                -2.0,
                -2.0,
                3.0,
                12.0,
                4.0,
                g.extend(OVERLAY_SCALE),
            ),
            PartPose::ZERO,
        );
    } else {
        let left_arm = root.child(
            "left_arm",
            CubeList::new()
                .tex_offs(32, 48)
                .add_box_grow(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0, g),
            PartPose::offset(5.0, 2.0, 0.0),
        );
        left_arm.child(
            "left_sleeve",
            CubeList::new().tex_offs(48, 48).add_box_grow(
                -1.0,
                -2.0,
                -2.0,
                4.0,
                12.0,
                4.0,
                g.extend(OVERLAY_SCALE),
            ),
            PartPose::ZERO,
        );
        root.get("right_arm").child(
            "right_sleeve",
            CubeList::new().tex_offs(40, 32).add_box_grow(
                -3.0,
                -2.0,
                -2.0,
                4.0,
                12.0,
                4.0,
                g.extend(OVERLAY_SCALE),
            ),
            PartPose::ZERO,
        );
    }
    let left_leg = root.child(
        "left_leg",
        CubeList::new()
            .tex_offs(16, 48)
            .add_box_grow(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, g),
        PartPose::offset(1.9, 12.0, 0.0),
    );
    left_leg.child(
        "left_pants",
        CubeList::new().tex_offs(0, 48).add_box_grow(
            -2.0,
            0.0,
            -2.0,
            4.0,
            12.0,
            4.0,
            g.extend(OVERLAY_SCALE),
        ),
        PartPose::ZERO,
    );
    root.get("right_leg").child(
        "right_pants",
        CubeList::new().tex_offs(0, 32).add_box_grow(
            -2.0,
            0.0,
            -2.0,
            4.0,
            12.0,
            4.0,
            g.extend(OVERLAY_SCALE),
        ),
        PartPose::ZERO,
    );
    root.get("body").child(
        "jacket",
        CubeList::new().tex_offs(16, 32).add_box_grow(
            -4.0,
            0.0,
            -2.0,
            8.0,
            12.0,
            4.0,
            g.extend(OVERLAY_SCALE),
        ),
        PartPose::ZERO,
    );
    mesh
}

pub fn scaling(mesh: MeshDef, factor: f32) -> MeshDef {
    let y_offset = 24.016 * (1.0 - factor);
    mesh.transformed(|pose| pose.scaled(factor).translated(0.0, y_offset, 0.0))
}

#[derive(Clone, Copy, Debug)]
pub struct BabyTransform {
    pub scale_head: bool,
    pub baby_y_head_offset: f32,
    pub baby_z_head_offset: f32,
    pub baby_head_scale: f32,
    pub baby_body_scale: f32,
    pub body_y_offset: f32,
}

impl BabyTransform {
    pub const HUMANOID: BabyTransform = BabyTransform {
        scale_head: true,
        baby_y_head_offset: 16.0,
        baby_z_head_offset: 0.0,
        baby_head_scale: 2.0,
        baby_body_scale: 2.0,
        body_y_offset: 24.0,
    };
}

pub fn baby_transform(
    mesh: MeshDef,
    t: BabyTransform,
    parts: &[&str],
    head_parts: &[&str],
) -> MeshDef {
    let head_scale = if t.scale_head {
        1.5 / t.baby_head_scale
    } else {
        1.0
    };
    let body_scale = 1.0 / t.baby_body_scale;
    let mut mesh = mesh;
    let root = mesh.root();
    for name in parts {
        let is_head = head_parts.contains(name);
        root.get(name).transformed(|pose| {
            if is_head {
                pose.translated(0.0, t.baby_y_head_offset, t.baby_z_head_offset)
                    .scaled(head_scale)
            } else {
                pose.translated(0.0, t.body_y_offset, 0.0)
                    .scaled(body_scale)
            }
        });
    }
    mesh
}

pub fn humanoid_layer() -> LayerDef {
    LayerDef::create(create_mesh(Grow::NONE, 0.0), 64, 64)
}

pub fn clear_cubes(root: &mut PartDef, paths: &[&str]) {
    for path in paths {
        match path.rsplit_once('/') {
            Some((parent, name)) => {
                root.get(parent).clear_child(name);
            }
            None => {
                root.clear_child(path);
            }
        }
    }
}

pub struct Limbs {
    pub head: PartState,
    pub body: PartState,
    pub right_arm: PartState,
    pub left_arm: PartState,
    pub right_leg: PartState,
    pub left_leg: PartState,
    ids: [PartId; 6],
}

impl Limbs {
    pub fn load(model: &BakedModel, parts: &[PartState]) -> Limbs {
        let ids = [
            model.id("head"),
            model.id("body"),
            model.id("right_arm"),
            model.id("left_arm"),
            model.id("right_leg"),
            model.id("left_leg"),
        ];
        Limbs {
            head: parts[ids[0]],
            body: parts[ids[1]],
            right_arm: parts[ids[2]],
            left_arm: parts[ids[3]],
            right_leg: parts[ids[4]],
            left_leg: parts[ids[5]],
            ids,
        }
    }

    pub(crate) fn from_parts(parts: [PartState; 6]) -> Limbs {
        let [head, body, right_arm, left_arm, right_leg, left_leg] = parts;
        Limbs {
            head,
            body,
            right_arm,
            left_arm,
            right_leg,
            left_leg,
            ids: [0, 1, 2, 3, 4, 5],
        }
    }

    pub fn store(&self, parts: &mut [PartState]) {
        parts[self.ids[0]] = self.head;
        parts[self.ids[1]] = self.body;
        parts[self.ids[2]] = self.right_arm;
        parts[self.ids[3]] = self.left_arm;
        parts[self.ids[4]] = self.right_leg;
        parts[self.ids[5]] = self.left_leg;
    }

    pub fn arm(&mut self, left: bool) -> &mut PartState {
        if left {
            &mut self.left_arm
        } else {
            &mut self.right_arm
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ArmPoses {
    pub right: ArmPose,
    pub left: ArmPose,
}

pub fn mob_arm_pose(item: &HeldItem, stab: bool) -> ArmPose {
    if stab || use_animation(&item.id) == UseAnimation::Spear {
        ArmPose::Spear
    } else {
        ArmPose::Empty
    }
}

pub fn mob_arm_poses(st: &EntityState) -> ArmPoses {
    let (right_item, left_item) = if st.extras.left_handed {
        (&st.extras.off_hand, &st.extras.main_hand)
    } else {
        (&st.extras.main_hand, &st.extras.off_hand)
    };
    let stab = st.swing_kind == Some(SwingKind::Stab);
    ArmPoses {
        right: mob_arm_pose(right_item, stab && !st.swing_left),
        left: mob_arm_pose(left_item, stab && st.swing_left),
    }
}

fn quadratic_arm_update(x: f32) -> f32 {
    -65.0 * x + x * x
}

pub fn bob_model_part(part: &mut PartState, age_ticks: f32, scale: f32) {
    part.z_rot += scale * ((age_ticks * 0.09).cos() * 0.05 + 0.05);
    part.x_rot += scale * (age_ticks * 0.067).sin() * 0.05;
}

pub fn bob_arms(l: &mut Limbs, age_ticks: f32) {
    bob_model_part(&mut l.right_arm, age_ticks, 1.0);
    bob_model_part(&mut l.left_arm, age_ticks, -1.0);
}

pub fn animate_crossbow_charge(
    holding: &mut PartState,
    pulling: &mut PartState,
    max_charge_duration: f32,
    ticks_using_item: f32,
    holding_in_right_arm: bool,
) {
    let sign = if holding_in_right_arm { 1.0 } else { -1.0 };
    holding.y_rot = -0.8 * sign;
    holding.x_rot = -0.970_796_35;
    pulling.x_rot = holding.x_rot;
    let use_ticks = ticks_using_item.clamp(0.0, max_charge_duration);
    let alpha = if max_charge_duration > 0.0 {
        use_ticks / max_charge_duration
    } else {
        0.0
    };
    pulling.y_rot = lerp(alpha, 0.4, 0.85) * sign;
    pulling.x_rot = lerp(alpha, pulling.x_rot, -FRAC_PI_2);
}

pub fn animate_crossbow_hold(
    holding: &mut PartState,
    shooting: &mut PartState,
    head: &PartState,
    holding_in_right_arm: bool,
) {
    let sign = if holding_in_right_arm { 1.0 } else { -1.0 };
    holding.y_rot = -0.3 * sign + head.y_rot;
    shooting.y_rot = 0.6 * sign + head.y_rot;
    holding.x_rot = -FRAC_PI_2 + head.x_rot + 0.1;
    shooting.x_rot = -1.5 + head.x_rot;
}

pub fn crossbow_charge(l: &mut Limbs, right: bool, max_charge: f32, ticks_using_item: f32) {
    let (holding, pulling) = if right {
        (&mut l.right_arm, &mut l.left_arm)
    } else {
        (&mut l.left_arm, &mut l.right_arm)
    };
    animate_crossbow_charge(holding, pulling, max_charge, ticks_using_item, right);
}

pub fn crossbow_hold(l: &mut Limbs, right: bool) {
    let head = l.head;
    let (holding, shooting) = if right {
        (&mut l.right_arm, &mut l.left_arm)
    } else {
        (&mut l.left_arm, &mut l.right_arm)
    };
    animate_crossbow_hold(holding, shooting, &head, right);
}

pub fn swing_weapon_down(l: &mut Limbs, main_arm_right: bool, attack_time: f32, age_ticks: f32) {
    let attack2 = (attack_time * PI).sin();
    let attack = ((1.0 - (1.0 - attack_time) * (1.0 - attack_time)) * PI).sin();
    l.right_arm.z_rot = 0.0;
    l.left_arm.z_rot = 0.0;
    l.right_arm.y_rot = 0.157_079_64;
    l.left_arm.y_rot = -0.157_079_64;
    if main_arm_right {
        l.right_arm.x_rot = -1.884_955_8 + (age_ticks * 0.09).cos() * 0.15;
        l.left_arm.x_rot = -0.0 + (age_ticks * 0.19).cos() * 0.5;
        l.right_arm.x_rot += attack2 * 2.2 - attack * 0.4;
        l.left_arm.x_rot += attack2 * 1.2 - attack * 0.4;
    } else {
        l.right_arm.x_rot = -0.0 + (age_ticks * 0.19).cos() * 0.5;
        l.left_arm.x_rot = -1.884_955_8 + (age_ticks * 0.09).cos() * 0.15;
        l.right_arm.x_rot += attack2 * 1.2 - attack * 0.4;
        l.left_arm.x_rot += attack2 * 2.2 - attack * 0.4;
    }
    bob_arms(l, age_ticks);
}

pub fn animate_zombie_arms(l: &mut Limbs, st: &EntityState, aggressive: bool, poses: ArmPoses) {
    if poses.right == ArmPose::Spear || poses.left == ArmPose::Spear {
        return;
    }
    let raise_arms = !st.extras.is_baby || st.extras.main_hand.is_empty();
    let arm_drop = if raise_arms {
        -PI / if aggressive { 1.5 } else { 2.25 }
    } else {
        0.0
    };
    let swing = st.attack_time;
    let attack_y = if raise_arms { 1.0 } else { -1.0 } * (swing * PI).sin();
    let attack_x = ((1.0 - (1.0 - swing) * (1.0 - swing)) * PI).sin();
    let x_rot = arm_drop + attack_y * 1.2 - attack_x * 0.4;
    let y_rot = 0.1 - attack_y * 0.6;
    if poses.right != ArmPose::ThrowTrident {
        l.right_arm.x_rot = x_rot;
        l.right_arm.y_rot = if raise_arms { -y_rot } else { y_rot };
        l.right_arm.z_rot = 0.0;
    }
    if poses.left != ArmPose::ThrowTrident {
        l.left_arm.x_rot = x_rot;
        l.left_arm.y_rot = if raise_arms { y_rot } else { -y_rot };
        l.left_arm.z_rot = 0.0;
    }
}

pub fn zombie_setup_attack(l: &mut Limbs, st: &EntityState, poses: ArmPoses) {
    setup_attack_animation(l, st, poses);
    animate_zombie_arms(l, st, st.extras.aggressive, poses);
}

fn pose_blocking_arm(arm: &mut PartState, head: &PartState, right: bool) {
    arm.x_rot = arm.x_rot * 0.5 - 0.942_477_9
        + head
            .x_rot
            .clamp(HIGHEST_SHIELD_BLOCKING_ANGLE, LOWEST_SHIELD_BLOCKING_ANGLE);
    arm.y_rot = (if right { -30.0 } else { 30.0 }) * DEG_TO_RAD
        + head.y_rot.clamp(
            -HORIZONTAL_SHIELD_MOVEMENT_LIMIT,
            HORIZONTAL_SHIELD_MOVEMENT_LIMIT,
        );
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ArmInputs {
    pub ticks_using_item: f32,
    pub max_crossbow_charge: f32,
    pub crouching: bool,
    pub fall_flying: bool,
    pub swim_amount: f32,
    pub charging: [Option<crate::items::kinetic::Kinetic>; 2],
}

impl ArmInputs {
    fn of(st: &EntityState) -> ArmInputs {
        ArmInputs {
            ticks_using_item: st.extras.ticks_using_item,
            max_crossbow_charge: st.extras.max_crossbow_charge,
            crouching: st.extras.crouching,
            fall_flying: st.extras.fall_flying,
            swim_amount: st.extras.swim_amount,
            charging: {
                let e = &st.extras;
                let (right, left) = if is_undead_state(st.kind) {
                    (&e.main_hand, &e.main_hand)
                } else if e.left_handed {
                    (&e.off_hand, &e.main_hand)
                } else {
                    (&e.main_hand, &e.off_hand)
                };
                crate::renderer::anim::sway_charging(e.using_item, e.use_offhand, right, left)
            },
        }
    }
}

fn is_undead_state(kind: azalea_registry::builtin::EntityKind) -> bool {
    use azalea_registry::builtin::EntityKind as K;
    matches!(
        kind,
        K::Zombie
            | K::Husk
            | K::Drowned
            | K::Frostbite
            | K::Giant
            | K::ZombieVillager
            | K::ZombifiedPiglin
    )
}

pub fn mob_charging(st: &EntityState) -> [Option<crate::items::kinetic::Kinetic>; 2] {
    let e = &st.extras;
    crate::renderer::anim::charging_arms(
        e.using_item,
        e.use_offhand,
        e.left_handed,
        &e.main_hand,
        &e.off_hand,
    )
}

fn spear_third_person_hand_use(
    arm: &mut PartState,
    head: &PartState,
    inputs: &ArmInputs,
    holding_in_right_arm: bool,
) {
    let invert = if holding_in_right_arm { 1.0 } else { -1.0 };
    arm.y_rot = -0.1 * invert + head.y_rot;
    arm.x_rot = -FRAC_PI_2 + head.x_rot + 0.8;
    if inputs.fall_flying || inputs.swim_amount > 0.0 {
        arm.x_rot -= 0.959_931_1;
    }
    arm.y_rot = DEG_TO_RAD * (RAD_TO_DEG * arm.y_rot).clamp(-60.0, 60.0);
    arm.x_rot = DEG_TO_RAD * (RAD_TO_DEG * arm.x_rot).clamp(-120.0, 30.0);
    let Some(kinetic) = inputs.charging[usize::from(!holding_in_right_arm)] else {
        return;
    };
    if inputs.ticks_using_item <= 0.0 {
        return;
    }
    let p = kinetic.use_params(inputs.ticks_using_item);
    arm.y_rot += -invert * p.sway_fast * DEG_TO_RAD * p.sway_intensity;
    arm.z_rot += -invert * p.sway_slow * DEG_TO_RAD * p.sway_intensity * 0.5;
    arm.x_rot += DEG_TO_RAD
        * (-40.0 * p.raise_start + 30.0 * p.raise_middle - 20.0 * p.raise_end
            + 20.0 * p.lower
            + 10.0 * p.raise_back
            + 0.6 * p.sway_slow * p.sway_intensity);
}

fn pose_arm(
    arm: &mut PartState,
    other: &mut PartState,
    head: &PartState,
    inputs: &ArmInputs,
    pose: ArmPose,
    right: bool,
) {
    let invert = if right { 1.0 } else { -1.0 };
    match pose {
        ArmPose::Empty => {
            arm.y_rot = 0.0;
        }
        ArmPose::Item => {
            arm.x_rot = arm.x_rot * 0.5 - 0.314_159_27;
            arm.y_rot = 0.0;
        }
        ArmPose::Block => {
            pose_blocking_arm(arm, head, right);
        }
        ArmPose::BowAndArrow => {
            arm.y_rot = -0.1 * invert + head.y_rot;
            other.y_rot = 0.1 * invert + head.y_rot + 0.4 * invert;
            arm.x_rot = -FRAC_PI_2 + head.x_rot;
            other.x_rot = -FRAC_PI_2 + head.x_rot;
        }
        ArmPose::ThrowTrident => {
            arm.x_rot = arm.x_rot * 0.5 - PI;
            arm.y_rot = 0.0;
        }
        ArmPose::CrossbowCharge => {
            animate_crossbow_charge(
                arm,
                other,
                inputs.max_crossbow_charge,
                inputs.ticks_using_item,
                right,
            );
        }
        ArmPose::CrossbowHold => {
            animate_crossbow_hold(arm, other, head, right);
        }
        ArmPose::Spyglass => {
            arm.x_rot = (head.x_rot
                - SPYGLASS_ARM_ROT_X
                - if inputs.crouching {
                    SPYGLASS_ARM_CROUCH_ROT_X
                } else {
                    0.0
                })
            .clamp(-2.4, 3.3);
            arm.y_rot = head.y_rot - SPYGLASS_ARM_ROT_Y * invert;
        }
        ArmPose::TootHorn => {
            arm.x_rot = head.x_rot.clamp(-1.2, 1.2) - TOOT_HORN_XROT_BASE;
            arm.y_rot = head.y_rot - TOOT_HORN_YROT_BASE * invert;
        }
        ArmPose::Brush => {
            arm.x_rot = arm.x_rot * 0.5 - 0.628_318_55;
            arm.y_rot = 0.0;
        }
        ArmPose::Spear => {
            spear_third_person_hand_use(arm, head, inputs, right);
        }
    }
}

pub fn setup_attack_animation(l: &mut Limbs, st: &EntityState, _poses: ArmPoses) {
    let swing = st.swing_kind.map(|kind| (st.swing_left, kind));
    attack_animation(l, st.attack_time, swing, st.age_scale);
}

pub(crate) fn attack_animation(
    l: &mut Limbs,
    attack_time: f32,
    swing: Option<(bool, SwingKind)>,
    age_scale: f32,
) {
    let Some((swing_left, kind)) = swing else {
        return;
    };
    if attack_time <= 0.0 {
        return;
    }
    let head_x_rot = l.head.x_rot;
    attack_swing(
        &mut l.body,
        &mut l.right_arm,
        &mut l.left_arm,
        head_x_rot,
        attack_time,
        swing_left,
        age_scale,
        kind,
    );
}

#[allow(clippy::too_many_arguments)]
fn attack_swing(
    body: &mut PartState,
    right_arm: &mut PartState,
    left_arm: &mut PartState,
    head_x_rot: f32,
    attack_time: f32,
    swing_left: bool,
    age_scale: f32,
    kind: SwingKind,
) {
    body.y_rot = (attack_time.sqrt() * TAU).sin() * 0.2;
    if swing_left {
        body.y_rot *= -1.0;
    }
    right_arm.z = body.y_rot.sin() * 5.0 * age_scale;
    right_arm.x = -body.y_rot.cos() * 5.0 * age_scale;
    left_arm.z = -body.y_rot.sin() * 5.0 * age_scale;
    left_arm.x = body.y_rot.cos() * 5.0 * age_scale;
    right_arm.y_rot += body.y_rot;
    left_arm.y_rot += body.y_rot;
    left_arm.x_rot += body.y_rot;

    let body_yaw = body.y_rot;
    match kind {
        SwingKind::None => {}
        SwingKind::Stab => {
            right_arm.y_rot -= body_yaw;
            left_arm.y_rot -= body_yaw;
            left_arm.x_rot -= body_yaw;
            let prepare = in_out_sine(progress(attack_time, 0.0, 0.05));
            let attack = in_quad(progress(attack_time, 0.05, 0.2));
            let retract = in_out_expo(progress(attack_time, 0.4, 1.0));
            let arm = if swing_left { left_arm } else { right_arm };
            arm.x_rot += (90.0 * prepare - 120.0 * attack + 30.0 * retract) * DEG_TO_RAD;
        }
        SwingKind::Whack => {
            let swing = out_quart(attack_time);
            let arc = (swing * PI).sin();
            let aim = (attack_time * PI).sin() * -(head_x_rot - 0.7) * 0.75;
            let arm = if swing_left { left_arm } else { right_arm };
            arm.x_rot -= arc * 1.2 + aim;
            arm.y_rot += body_yaw * 2.0;
            arm.z_rot += (attack_time * PI).sin() * -0.4;
        }
    }
}

pub fn pose_humanoid_with(
    l: &mut Limbs,
    st: &EntityState,
    poses: ArmPoses,
    setup_attack: fn(&mut Limbs, &EntityState, ArmPoses),
) {
    pose_humanoid_overrides(l, st, poses, setup_attack, None);
}

pub fn pose_humanoid_overrides(
    l: &mut Limbs,
    st: &EntityState,
    poses: ArmPoses,
    setup_attack: fn(&mut Limbs, &EntityState, ArmPoses),
    setup_swim: Option<fn(&mut Limbs, &EntityState, f32, f32)>,
) {
    let input = HumanoidIn {
        x_rot: st.x_rot,
        y_rot: st.y_rot,
        walk_pos: st.walk_pos,
        walk_speed: st.walk_speed,
        speed_value: st.extras.speed_value,
        passenger: st.extras.passenger,
        left_handed: st.extras.left_handed,
        using_item: st.extras.using_item,
        use_offhand: st.extras.use_offhand,
        poses,
        arm: ArmInputs::of(st),
        age_ticks: st.age_ticks,
        swing_left: st.swing_kind.map(|_| st.swing_left),
    };
    match setup_swim {
        Some(swim) => pose_core(
            l,
            &input,
            |l| setup_attack(l, st, poses),
            Some(&mut |l: &mut Limbs, pos: f32, amount: f32| swim(l, st, pos, amount)),
        ),
        None => pose_core(l, &input, |l| setup_attack(l, st, poses), None),
    }
}

pub(crate) struct HumanoidIn {
    pub x_rot: f32,
    pub y_rot: f32,
    pub walk_pos: f32,
    pub walk_speed: f32,
    pub speed_value: f32,
    pub passenger: bool,
    pub left_handed: bool,
    pub using_item: bool,
    pub use_offhand: bool,
    pub poses: ArmPoses,
    pub arm: ArmInputs,
    pub age_ticks: f32,
    pub swing_left: Option<bool>,
}

pub(crate) fn pose_core(
    l: &mut Limbs,
    i: &HumanoidIn,
    setup_attack: impl FnOnce(&mut Limbs),
    setup_swim: Option<&mut dyn FnMut(&mut Limbs, f32, f32)>,
) {
    let swim_amount = i.arm.swim_amount;
    let fall_flying = i.arm.fall_flying;
    let poses = i.poses;

    l.head.x_rot = i.x_rot * DEG_TO_RAD;
    l.head.y_rot = i.y_rot * DEG_TO_RAD;
    if fall_flying {
        l.head.x_rot = -FRAC_PI_4;
    }

    let pos = i.walk_pos;
    let speed = i.walk_speed;
    let speed_value = i.speed_value.max(1.0);
    l.right_arm.x_rot = (pos * 0.6662 + PI).cos() * 2.0 * speed * 0.5 / speed_value;
    l.left_arm.x_rot = (pos * 0.6662).cos() * 2.0 * speed * 0.5 / speed_value;
    l.right_leg.x_rot = (pos * 0.6662).cos() * 1.4 * speed / speed_value;
    l.left_leg.x_rot = (pos * 0.6662 + PI).cos() * 1.4 * speed / speed_value;
    l.right_leg.y_rot = DUCK_WALK_ROTATION;
    l.left_leg.y_rot = -DUCK_WALK_ROTATION;
    l.right_leg.z_rot = DUCK_WALK_ROTATION;
    l.left_leg.z_rot = -DUCK_WALK_ROTATION;

    if i.passenger {
        l.right_arm.x_rot += -0.628_318_55;
        l.left_arm.x_rot += -0.628_318_55;
        l.right_leg.x_rot = -1.413_716_7;
        l.right_leg.y_rot = 0.314_159_27;
        l.right_leg.z_rot = 0.078_539_82;
        l.left_leg.x_rot = -1.413_716_7;
        l.left_leg.y_rot = -0.314_159_27;
        l.left_leg.z_rot = -0.078_539_82;
    }

    let right_handed = !i.left_handed;
    let right_first = if i.using_item {
        (!i.use_offhand) == right_handed
    } else {
        let two_handed = if right_handed {
            poses.left.two_handed()
        } else {
            poses.right.two_handed()
        };
        right_handed == two_handed
    };
    let head = l.head;
    let inputs = &i.arm;
    let (right, left) = (&mut l.right_arm, &mut l.left_arm);
    if right_first {
        pose_arm(right, left, &head, inputs, poses.right, true);
        if !poses.right.affects_offhand_pose() {
            pose_arm(left, right, &head, inputs, poses.left, false);
        }
    } else {
        pose_arm(left, right, &head, inputs, poses.left, false);
        if !poses.left.affects_offhand_pose() {
            pose_arm(right, left, &head, inputs, poses.right, true);
        }
    }

    setup_attack(l);

    if i.arm.crouching {
        l.body.x_rot = 0.5;
        l.right_arm.x_rot += 0.4;
        l.left_arm.x_rot += 0.4;
        l.right_leg.z += 4.0;
        l.left_leg.z += 4.0;
        l.head.y += 4.2;
        l.body.y += 3.2;
        l.left_arm.y += 3.2;
        l.right_arm.y += 3.2;
    }

    if poses.right != ArmPose::Spyglass {
        bob_model_part(&mut l.right_arm, i.age_ticks, 1.0);
    }
    if poses.left != ArmPose::Spyglass {
        bob_model_part(&mut l.left_arm, i.age_ticks, -1.0);
    }

    if swim_amount > 0.0 {
        if let Some(swim) = setup_swim {
            swim(l, pos, swim_amount);
            return;
        }
        if !fall_flying {
            l.head.x_rot = rot_lerp_rad(swim_amount, l.head.x_rot, -FRAC_PI_4);
        }
        let swim_pos = pos % 26.0;
        let right_swim = if poses.right != ArmPose::Spear && i.swing_left != Some(false) {
            swim_amount
        } else {
            0.0
        };
        let left_swim = if poses.left != ArmPose::Spear && i.swing_left != Some(true) {
            swim_amount
        } else {
            0.0
        };
        if !i.using_item {
            swim_arms(
                &mut l.right_arm,
                &mut l.left_arm,
                swim_pos,
                right_swim,
                left_swim,
            );
        }
        l.left_leg.x_rot = lerp(
            swim_amount,
            l.left_leg.x_rot,
            0.3 * (pos * 0.333_333_34 + PI).cos(),
        );
        l.right_leg.x_rot = lerp(
            swim_amount,
            l.right_leg.x_rot,
            0.3 * (pos * 0.333_333_34).cos(),
        );
    }
}

fn swim_arms(
    right_arm: &mut PartState,
    left_arm: &mut PartState,
    swim_pos: f32,
    right_swim: f32,
    left_swim: f32,
) {
    let reach = quadratic_arm_update(swim_pos) / quadratic_arm_update(14.0);
    if swim_pos < 14.0 {
        left_arm.x_rot = rot_lerp_rad(left_swim, left_arm.x_rot, 0.0);
        right_arm.x_rot = lerp(right_swim, right_arm.x_rot, 0.0);
        left_arm.y_rot = rot_lerp_rad(left_swim, left_arm.y_rot, PI);
        right_arm.y_rot = lerp(right_swim, right_arm.y_rot, PI);
        left_arm.z_rot = rot_lerp_rad(left_swim, left_arm.z_rot, PI + 1.870_796_4 * reach);
        right_arm.z_rot = lerp(right_swim, right_arm.z_rot, PI - 1.870_796_4 * reach);
    } else if swim_pos < 22.0 {
        let t = (swim_pos - 14.0) / 8.0;
        left_arm.x_rot = rot_lerp_rad(left_swim, left_arm.x_rot, FRAC_PI_2 * t);
        right_arm.x_rot = lerp(right_swim, right_arm.x_rot, FRAC_PI_2 * t);
        left_arm.y_rot = rot_lerp_rad(left_swim, left_arm.y_rot, PI);
        right_arm.y_rot = lerp(right_swim, right_arm.y_rot, PI);
        left_arm.z_rot = rot_lerp_rad(left_swim, left_arm.z_rot, 5.012_389 - 1.870_796_4 * t);
        right_arm.z_rot = lerp(right_swim, right_arm.z_rot, 1.270_796_3 + 1.870_796_4 * t);
    } else if swim_pos < 26.0 {
        let t = (swim_pos - 22.0) / 4.0;
        left_arm.x_rot = rot_lerp_rad(left_swim, left_arm.x_rot, FRAC_PI_2 - FRAC_PI_2 * t);
        right_arm.x_rot = lerp(right_swim, right_arm.x_rot, FRAC_PI_2 - FRAC_PI_2 * t);
        left_arm.y_rot = rot_lerp_rad(left_swim, left_arm.y_rot, PI);
        right_arm.y_rot = lerp(right_swim, right_arm.y_rot, PI);
        left_arm.z_rot = rot_lerp_rad(left_swim, left_arm.z_rot, PI);
        right_arm.z_rot = lerp(right_swim, right_arm.z_rot, PI);
    }
}

pub fn pose_humanoid(l: &mut Limbs, st: &EntityState, poses: ArmPoses) {
    pose_humanoid_with(l, st, poses, setup_attack_animation);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::geom::bake;
    use azalea_registry::builtin::EntityKind;

    #[test]
    fn humanoid_mesh_has_the_parts_setup_anim_writes() {
        let baked = bake(&humanoid_layer());
        for name in [
            "head",
            "hat",
            "body",
            "right_arm",
            "left_arm",
            "right_leg",
            "left_leg",
        ] {
            assert!(baked.find(name).is_some(), "missing {name}");
        }
        let mut parts = baked.rest_pose();
        let st = EntityState::new(0, EntityKind::Zombie);
        let mut limbs = Limbs::load(&baked, &parts);
        pose_humanoid(&mut limbs, &st, mob_arm_poses(&st));
        limbs.store(&mut parts);
    }

    #[test]
    fn scaling_keeps_the_feet_on_the_ground() {
        let baked = bake(&LayerDef::create(
            scaling(create_mesh(Grow::NONE, 0.0), 6.0),
            64,
            64,
        ));
        let root = baked.parts[0].initial;
        assert_eq!(root.x_scale, 6.0);
        assert!((root.y - -120.08).abs() < 1e-3, "{}", root.y);
    }
}
