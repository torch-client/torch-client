#![allow(clippy::approx_constant)]

use crate::entities::geom::{BakedModel, CubeList, LayerDef, MeshDef, PartPose, PartState};
use crate::entities::state::EntityState;

const ROD_NAMES: [&str; 12] = [
    "part0", "part1", "part2", "part3", "part4", "part5", "part6", "part7", "part8", "part9",
    "part10", "part11",
];

fn rods(age: f32, mut each: impl FnMut(usize, [f32; 3])) {
    const RINGS: [[f32; 6]; 3] = [
        [0.0, -0.1, 9.0, -2.0, 2.0, 0.25],
        [0.7853982, 0.03, 7.0, 2.0, 2.0, 0.25],
        [0.47123894, -0.05, 5.0, 11.0, 1.5, 0.5],
    ];
    for (ring, [start, spin, radius, height, step, rate]) in RINGS.into_iter().enumerate() {
        let mut angle = start + age * 3.1415927 * spin;
        for i in ring * 4..ring * 4 + 4 {
            let y = height + ((i as f32 * step + age) * rate).cos();
            each(i, [angle.cos() * radius, y, angle.sin() * radius]);
            angle += 1.0;
        }
    }
}

pub fn layer() -> LayerDef {
    let mut mesh = MeshDef::new();
    let root = mesh.root();
    root.part(
        "head",
        (0, 0),
        [-4.0, -4.0, -4.0, 8.0, 8.0, 8.0],
        PartPose::ZERO,
    );
    let rod = CubeList::new()
        .tex_offs(0, 16)
        .add_box(0.0, 0.0, 0.0, 2.0, 8.0, 2.0);

    rods(0.0, |i, [x, y, z]| {
        root.child(ROD_NAMES[i], rod.clone(), PartPose::offset(x, y, z));
    });
    LayerDef::create(mesh, 64, 32)
}

pub fn setup_anim(model: &BakedModel, parts: &mut [PartState], st: &EntityState) {
    rods(st.age_ticks, |i, [x, y, z]| {
        parts[model.id(ROD_NAMES[i])].set_pos(x, y, z)
    });
    parts[model.id("head")].look(st);
}
