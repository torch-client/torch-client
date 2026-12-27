use crate::entities::geom::{CubeList, Grow, LayerDef, MeshDef, PartPose};

use super::humanoid;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Slot {
    Head,
    Chest,
    Legs,
    Feet,
}

impl Slot {
    const ALL: [Slot; 4] = [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet];

    fn cleared(self) -> &'static [&'static str] {
        match self {
            Slot::Head => &["body", "right_arm", "left_arm", "right_leg", "left_leg"],
            Slot::Chest => &["head", "head/hat", "right_leg", "left_leg"],
            Slot::Legs => &["head", "head/hat", "right_arm", "left_arm"],
            Slot::Feet => &["head", "head/hat", "body", "right_arm", "left_arm"],
        }
    }

    fn deformation(self, inner: Grow, outer: Grow) -> Grow {
        match self {
            Slot::Legs => inner,
            _ => outer,
        }
    }
}

pub const INNER_ARMOR_DEFORMATION: Grow = Grow::all(0.5);

pub const OUTER_ARMOR_DEFORMATION: Grow = Grow::all(1.0);

pub const PIGLIN_OUTER_ARMOR_DEFORMATION: Grow = Grow::all(1.02);

fn base_armor_mesh(g: Grow) -> MeshDef {
    let mut mesh = humanoid::create_mesh(g, 0.0);
    let leg = g.extend(humanoid::LEGGINGS_OVERLAY_SCALE);
    let root = mesh.root();
    root.part_grow(
        "right_leg",
        (0, 16),
        [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
        leg,
        PartPose::offset(-1.9, 12.0, 0.0),
    );
    root.part_mirror(
        "left_leg",
        (0, 16),
        [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
        leg,
        PartPose::offset(1.9, 12.0, 0.0),
    );
    mesh
}

pub fn humanoid_armor_layer(slot: Slot, inner: Grow, outer: Grow) -> LayerDef {
    let mut mesh = base_armor_mesh(slot.deformation(inner, outer));
    humanoid::clear_cubes(mesh.root(), slot.cleared());
    LayerDef::create(mesh, 64, 32)
}

pub fn zombie_villager_armor_layer(slot: Slot, inner: Grow, outer: Grow) -> LayerDef {
    let g = slot.deformation(inner, outer);
    let mut mesh = humanoid::create_mesh(g, 0.0);
    {
        let root = mesh.root();
        root.part_grow(
            "head",
            (0, 0),
            [-4.0, -10.0, -4.0, 8.0, 8.0, 8.0],
            g,
            PartPose::ZERO,
        );
        root.part_grow(
            "body",
            (16, 16),
            [-4.0, 0.0, -2.0, 8.0, 12.0, 4.0],
            g.extend(0.1),
            PartPose::ZERO,
        );
        root.part_grow(
            "right_leg",
            (0, 16),
            [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
            g.extend(0.1),
            PartPose::offset(-2.0, 12.0, 0.0),
        );
        root.part_mirror(
            "left_leg",
            (0, 16),
            [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
            g.extend(0.1),
            PartPose::offset(2.0, 12.0, 0.0),
        );
        root.get("head/hat")
            .child("hat_rim", CubeList::new(), PartPose::ZERO);
    }
    humanoid::clear_cubes(mesh.root(), slot.cleared());
    LayerDef::create(mesh, 64, 32)
}

pub fn armor_stand_armor_layer(slot: Slot, inner: Grow, outer: Grow) -> LayerDef {
    let g = slot.deformation(inner, outer);
    let mut mesh = humanoid::create_mesh(g, 0.0);
    {
        let root = mesh.root();
        let head = root.part_grow(
            "head",
            (0, 0),
            [-4.0, -8.0, -4.0, 8.0, 8.0, 8.0],
            g,
            PartPose::offset(0.0, 1.0, 0.0),
        );
        head.part_grow(
            "hat",
            (32, 0),
            [-4.0, -8.0, -4.0, 8.0, 8.0, 8.0],
            g.extend(humanoid::HAT_OVERLAY_SCALE),
            PartPose::ZERO,
        );
        let leg = g.extend(humanoid::LEGGINGS_OVERLAY_SCALE);
        root.part_grow(
            "right_leg",
            (0, 16),
            [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
            leg,
            PartPose::offset(-1.9, 11.0, 0.0),
        );
        root.part_mirror(
            "left_leg",
            (0, 16),
            [-2.0, 0.0, -2.0, 4.0, 12.0, 4.0],
            leg,
            PartPose::offset(1.9, 11.0, 0.0),
        );
    }
    humanoid::clear_cubes(mesh.root(), slot.cleared());
    LayerDef::create(mesh, 64, 32)
}

fn scaled(layer: LayerDef, factor: f32) -> LayerDef {
    LayerDef {
        mesh: layer.mesh.scaling(factor),
        ..layer
    }
}

fn baby(layer: LayerDef) -> LayerDef {
    let mesh = humanoid::baby_transform(
        layer.mesh,
        humanoid::BabyTransform::HUMANOID,
        &[
            "head",
            "body",
            "right_arm",
            "left_arm",
            "right_leg",
            "left_leg",
        ],
        &["head"],
    );
    LayerDef { mesh, ..layer }
}

fn humanoid_set(slot: Slot) -> LayerDef {
    humanoid_armor_layer(slot, INNER_ARMOR_DEFORMATION, OUTER_ARMOR_DEFORMATION)
}

pub fn humanoid_helmet() -> LayerDef {
    humanoid_set(Slot::Head)
}
pub fn humanoid_chestplate() -> LayerDef {
    humanoid_set(Slot::Chest)
}
pub fn humanoid_leggings() -> LayerDef {
    humanoid_set(Slot::Legs)
}
pub fn humanoid_boots() -> LayerDef {
    humanoid_set(Slot::Feet)
}

pub fn husk<const SLOT: usize>() -> LayerDef {
    scaled(humanoid_set(Slot::ALL[SLOT]), 1.0625)
}

pub fn wither_skeleton<const SLOT: usize>() -> LayerDef {
    scaled(humanoid_set(Slot::ALL[SLOT]), 1.2)
}

pub fn giant<const SLOT: usize>() -> LayerDef {
    scaled(humanoid_set(Slot::ALL[SLOT]), 6.0)
}

pub fn piglin<const SLOT: usize>() -> LayerDef {
    humanoid_armor_layer(
        Slot::ALL[SLOT],
        INNER_ARMOR_DEFORMATION,
        PIGLIN_OUTER_ARMOR_DEFORMATION,
    )
}

pub fn zombie_villager<const SLOT: usize>() -> LayerDef {
    zombie_villager_armor_layer(
        Slot::ALL[SLOT],
        INNER_ARMOR_DEFORMATION,
        OUTER_ARMOR_DEFORMATION,
    )
}

pub fn armor_stand<const SLOT: usize>() -> LayerDef {
    armor_stand_armor_layer(
        Slot::ALL[SLOT],
        INNER_ARMOR_DEFORMATION,
        OUTER_ARMOR_DEFORMATION,
    )
}

pub fn armor_stand_small<const SLOT: usize>() -> LayerDef {
    baby(armor_stand::<SLOT>())
}
