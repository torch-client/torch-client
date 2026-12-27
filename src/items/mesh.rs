use std::collections::HashMap;
use std::sync::Arc;

use image::RgbaImage;

use crate::blockentities::banner::BannerLayer;
use crate::entities::quads::QUAD_INDICES;

use super::dispatch::Leaf;
use super::frames::{self, ItemFrames, Placed, TexFrames};
use super::icons::{
    LAYERS, Part, Synthetic, banner_quads, collect_leaf, draw_icon, leaf_parts, missing_quads,
    part_quads, parts_of, rgb_of, shield_quads, synthetic_quads, tint_at, transform_quads,
};
use super::model::{
    Assets, DIR_SHADE, DOWN, DisplayTransforms, EAST, NORTH, Resolved, SOUTH, Tex, UP, WEST,
    corner_uv, face_positions,
};
use super::raster::{self, Quad};

pub use super::dispatch::{ChargeType, ItemState, ItemUse, ItemWorld, ModelTree, Owner};
pub use super::model::Transform;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
    pub normal: [f32; 3],
}

pub struct ItemMesh {
    pub vertices: Vec<ItemVertex>,
    pub indices: Vec<u32>,
    pub image: RgbaImage,
    pub frames: Option<Arc<ItemFrames>>,
    pub display: DisplayTransforms,
    #[allow(dead_code, reason = "asserted on by this module's tests")]
    pub generated: bool,
}

pub struct ItemMeshes {
    assets: Arc<Assets>,
}

impl ItemMeshes {
    pub fn new(assets: Arc<Assets>) -> ItemMeshes {
        ItemMeshes { assets }
    }

    pub fn swap_animation(&self, id: &str) -> (f32, bool) {
        self.assets
            .item(id)
            .map_or((1.0, true), |doc| super::dispatch::swap_animation(&doc))
    }

    #[cfg(feature = "animated_textures")]
    pub fn forget_frames(&self) {
        self.assets.forget_frames();
    }

    pub fn tree(&self, id: &str) -> Option<ModelTree> {
        self.definition(id)?
            .get("model")
            .and_then(ModelTree::compile)
    }

    pub fn is_defined(&self, id: &str) -> bool {
        self.definition(id)
            .is_some_and(|doc| doc.get("model").is_some())
    }

    fn definition(&self, id: &str) -> Option<Arc<super::json::Json>> {
        self.assets.item(Self::item_of(id))
    }

    pub fn item_of(id: &str) -> &str {
        match crate::items::potions::parse_tint_key(id) {
            Some((item, _)) => item,
            None => crate::blockentities::banner::key_item(id),
        }
    }

    pub fn bake_pattern_icon(&self, key: &str, edge: u32) -> Option<image::RgbaImage> {
        let (item, layers) = crate::blockentities::banner::parse_model_key(key)?;
        let doc = self.assets.item(item)?;
        let root = doc.get("model")?;

        let parts = parts_of(
            &self.assets,
            root,
            "gui",
            &ItemUse::NONE,
            &ItemWorld::default(),
        );
        let mut quads = Vec::new();
        let model = parts.iter().find_map(|part| match &part.synthetic {
            Some(Synthetic::Banner(color, local)) => {
                banner_quads(&self.assets, *color, &layers, *local, &mut quads);
                Some(&part.model)
            }
            Some(Synthetic::Shield(local)) => {
                shield_quads(&self.assets, &layers, *local, &mut quads);
                Some(&part.model)
            }
            _ => None,
        })?;
        if quads.is_empty() {
            return None;
        }
        let transform = self.assets.model(model).gui.unwrap_or_else(|| {
            self.assets
                .model("block/block")
                .gui
                .unwrap_or(Transform::NONE)
        });
        Some(raster::render(&quads, &transform, edge))
    }

    pub fn bake_icon(
        &self,
        key: &str,
        edge: u32,
        state: Option<&ItemState>,
        tree: Option<&ModelTree>,
    ) -> Option<image::RgbaImage> {
        let (id, leaf) = super::dispatch::parse_leaf_key(key);
        if leaf.is_none() && crate::blockentities::banner::is_model_key(key) {
            return self.bake_pattern_icon(key, edge);
        }
        let assets = &*self.assets;
        let (id, layers, tint) = parse_model_key(id);
        let mut parts = match leaf.zip(tree) {
            Some((leaf, tree)) => {
                let leaf = tree.leaves().get(usize::from(leaf))?;
                let mut parts = Vec::new();
                let use_ = state.map_or(ItemUse::NONE, ItemState::use_);
                let world = state.map_or_else(ItemWorld::default, |state| state.world);
                collect_leaf(assets, leaf, "gui", &use_, &world, &mut parts);
                parts
            }
            None => {
                let doc = assets.item(id);
                let Some(root) = doc.as_deref().and_then(|doc| doc.get("model")) else {
                    return Some(raster::render(&missing_quads(), &Transform::NONE, edge));
                };
                parts_of(assets, root, "gui", &ItemUse::NONE, &ItemWorld::default())
            }
        };
        override_tint(&mut parts, tint);
        draw_icon(assets, &parts, &layers, edge)
    }

    pub fn build(
        &self,
        id: &str,
        ctx: &str,
        use_: &ItemUse,
        world: &ItemWorld,
    ) -> Option<ItemMesh> {
        let tree = self.tree(id);
        let leaf = tree
            .as_ref()
            .map(|tree| tree.leaf(tree.eval(ctx, use_, world)));
        self.build_leaf(id, leaf, ctx, use_, world)
    }

    pub fn build_leaf(
        &self,
        id: &str,
        leaf: Option<&Leaf>,
        ctx: &str,
        use_: &ItemUse,
        world: &ItemWorld,
    ) -> Option<ItemMesh> {
        let assets = &*self.assets;
        let (id, banner_layers, tint_override) = parse_model_key(id);
        if id.is_empty() {
            return None;
        }
        let mut parts: Vec<Part> = Vec::new();
        match leaf {
            Some(leaf) => collect_leaf(assets, leaf, ctx, use_, world, &mut parts),
            None => {
                let doc = assets.item(id);
                let Some(root) = doc.as_deref().and_then(|doc| doc.get("model")) else {
                    return finish(
                        &missing_quads(),
                        &Animated::new(),
                        DisplayTransforms::default(),
                        false,
                    );
                };
                parts = leaf_parts(assets, root, None, ctx, use_, world);
            }
        }
        override_tint(&mut parts, tint_override);

        let mut quads: Vec<Quad> = Vec::new();
        let mut display: Option<DisplayTransforms> = None;
        let mut generated = false;
        let mut synthesised = false;
        let mut animated = Animated::new();

        for part in &parts {
            let model = assets.model(&part.model);
            if frames::animated() {
                find_frames(assets, &model, &mut animated);
            }
            let before = quads.len();
            match &part.synthetic {
                Some(synthetic) => {
                    synthetic_quads(assets, synthetic, &model, &banner_layers, &mut quads);
                }
                None if model.generated => {
                    generated |=
                        extruded_sprite(assets, &model, &part.tints, &animated, &mut quads);
                }
                None => part_quads(assets, part, &model, &mut quads),
            }
            transform_quads(&mut quads[before..], part.transform);
            if quads.len() > before {
                synthesised |= part.synthetic.is_some();
                display.get_or_insert(model.display);
            }
        }

        if quads.is_empty() {
            return None;
        }

        let mut display = display.unwrap_or_default();
        if display.is_empty() && synthesised {
            display = assets.model("block/block").display;
        }
        finish(&quads, &animated, display, generated)
    }
}

fn parse_model_key(key: &str) -> (&str, Vec<BannerLayer>, Option<[f32; 3]>) {
    let (id, layers) =
        crate::blockentities::banner::parse_model_key(key).unwrap_or((key, Vec::new()));
    match crate::items::potions::parse_tint_key(id) {
        Some((item, color)) => (item, layers, Some(rgb_of(color as i32))),
        None => (id, layers, None),
    }
}

fn override_tint(parts: &mut [Part], tint: Option<[f32; 3]>) {
    let Some(tint) = tint else { return };
    for first in parts.iter_mut().filter_map(|part| part.tints.first_mut()) {
        *first = tint;
    }
}

fn finish(
    quads: &[Quad],
    animated: &Animated,
    display: DisplayTransforms,
    generated: bool,
) -> Option<ItemMesh> {
    let packed = Packed::of(quads, animated);
    let (vertices, indices) = triangulate(quads, &packed);
    let Packed { image, frames, .. } = packed;
    (!vertices.is_empty()).then_some(ItemMesh {
        vertices,
        indices,
        image,
        frames,
        display,
        generated,
    })
}

type Animated = HashMap<usize, Arc<TexFrames>>;

fn find_frames(assets: &Assets, model: &Resolved, out: &mut Animated) {
    for slot in model.textures.keys() {
        let Some(path) = model.texture_path(slot) else {
            continue;
        };
        let Some(tex) = assets.texture(&path) else {
            continue;
        };
        if let Some(frames) = assets.frames(&path, &tex) {
            out.insert(Arc::as_ptr(&tex) as usize, frames);
        }
    }
}

const MIN_Z: f32 = 7.5;
const MAX_Z: f32 = 8.5;

const UV_SHRINK: f32 = 0.1;

fn extruded_sprite(
    assets: &Assets,
    model: &Resolved,
    tints: &[[f32; 3]],
    animated: &Animated,
    out: &mut Vec<Quad>,
) -> bool {
    let mut drew = false;
    for (index, layer) in LAYERS.iter().enumerate() {
        if !model.textures.contains_key(*layer) {
            break;
        }
        let Some(path) = model.texture_path(&format!("#{}", layer)) else {
            break;
        };
        let Some(tex) = assets.texture(&path) else {
            break;
        };
        let tint = tint_at(tints, index as i32);
        let frames = animated.get(&(Arc::as_ptr(&tex) as usize));
        sprite_faces(&tex, frames.map(|frames| &**frames), tint, out);
        drew = true;
    }
    drew
}

fn sprite_faces(tex: &Arc<Tex>, frames: Option<&TexFrames>, tint: [f32; 3], out: &mut Vec<Quad>) {
    let from = [0.0, 0.0, MIN_Z];
    let to = [16.0, 16.0, MAX_Z];
    push_quad(out, from, to, SOUTH, [0.0, 0.0, 16.0, 16.0], tex, tint);
    push_quad(out, from, to, NORTH, [16.0, 0.0, 0.0, 16.0], tex, tint);

    let xs = 16.0 / tex.w as f32;
    let ys = 16.0 / tex.h as f32;
    let edge = |x: i32, y: i32, dx: i32, dy: i32| match frames {
        Some(tex) => (0..tex.count())
            .any(|f| !tex.transparent(f, x, y) && tex.transparent(f, x + dx, y + dy)),
        None => !transparent(tex, x, y) && transparent(tex, x + dx, y + dy),
    };
    for y in 0..tex.h {
        for x in 0..tex.w {
            let (xi, yi) = (x as i32, y as i32);
            let (u0, u1) = (
                (x as f32 + UV_SHRINK) * xs,
                (x as f32 + 1.0 - UV_SHRINK) * xs,
            );
            let (vh0, vh1) = (
                (y as f32 + UV_SHRINK) * ys,
                (y as f32 + 1.0 - UV_SHRINK) * ys,
            );
            let (x0, x1) = (x as f32 * xs, (x as f32 + 1.0) * xs);
            let (y_top, y_bottom) = (16.0 - y as f32 * ys, 16.0 - (y as f32 + 1.0) * ys);
            if edge(xi, yi, 0, -1) {
                push_quad(
                    out,
                    [x0, y_top, MIN_Z],
                    [x1, y_top, MAX_Z],
                    UP,
                    [u0, vh0, u1, vh1],
                    tex,
                    tint,
                );
            }
            if edge(xi, yi, 0, 1) {
                push_quad(
                    out,
                    [x0, y_bottom, MIN_Z],
                    [x1, y_bottom, MAX_Z],
                    DOWN,
                    [u0, vh0, u1, vh1],
                    tex,
                    tint,
                );
            }
            let (vv0, vv1) = (vh1, vh0);
            if edge(xi, yi, -1, 0) {
                push_quad(
                    out,
                    [x0, y_top, MIN_Z],
                    [x0, y_bottom, MAX_Z],
                    EAST,
                    [u0, vv0, u1, vv1],
                    tex,
                    tint,
                );
            }
            if edge(xi, yi, 1, 0) {
                push_quad(
                    out,
                    [x1, y_top, MIN_Z],
                    [x1, y_bottom, MAX_Z],
                    WEST,
                    [u0, vv0, u1, vv1],
                    tex,
                    tint,
                );
            }
        }
    }
}

fn transparent(tex: &Tex, x: i32, y: i32) -> bool {
    if x < 0 || y < 0 || x >= tex.w as i32 || y >= tex.h as i32 {
        return true;
    }
    tex.get(x as u32, y as u32)[3] == 0
}

fn push_quad(
    out: &mut Vec<Quad>,
    from: [f32; 3],
    to: [f32; 3],
    dir: usize,
    uv: [f32; 4],
    tex: &Arc<Tex>,
    tint: [f32; 3],
) {
    let scaled_from = [from[0] / 16.0, from[1] / 16.0, from[2] / 16.0];
    let scaled_to = [to[0] / 16.0, to[1] / 16.0, to[2] / 16.0];
    let mut corners = [[0.0f32; 2]; 4];
    for (i, c) in corners.iter_mut().enumerate() {
        let [u, v] = corner_uv(uv, 0, i);
        *c = [u / 16.0, v / 16.0];
    }
    let shade = DIR_SHADE[dir];
    out.push(Quad {
        pos: face_positions(scaled_from, scaled_to, dir),
        uv: corners,
        tex: tex.clone(),
        color: [tint[0] * shade, tint[1] * shade, tint[2] * shade],
    });
}

struct Packed {
    image: RgbaImage,
    slots: HashMap<usize, [u32; 4]>,
    frames: Option<Arc<ItemFrames>>,
}

impl Packed {
    fn of(quads: &[Quad], animated: &Animated) -> Packed {
        let mut order: Vec<(usize, &Arc<Tex>)> = Vec::new();
        for quad in quads {
            let key = Arc::as_ptr(&quad.tex) as usize;
            if !order.iter().any(|(k, _)| *k == key) {
                order.push((key, &quad.tex));
            }
        }
        let width: u32 = order.iter().map(|(_, t)| t.w).sum();
        let height: u32 = order.iter().map(|(_, t)| t.h).max().unwrap_or(1);
        let mut image = RgbaImage::new(width.max(1), height.max(1));
        let mut slots = HashMap::with_capacity(order.len());
        let mut placed = Vec::new();
        let mut x = 0u32;
        for (key, tex) in order {
            for ty in 0..tex.h {
                for tx in 0..tex.w {
                    image.put_pixel(x + tx, ty, image::Rgba(tex.get(tx, ty)));
                }
            }
            slots.insert(key, [x, 0, tex.w, tex.h]);
            if let Some(frames) = animated.get(&key) {
                placed.push(Placed {
                    x,
                    tex: frames.clone(),
                });
            }
            x += tex.w;
        }
        let size = (image.width(), image.height());
        let frames = (!placed.is_empty()).then(|| Arc::new(ItemFrames::new(size, placed)));
        Packed {
            image,
            slots,
            frames,
        }
    }

    fn remap(&self, tex: &Arc<Tex>, uv: [f32; 2]) -> [f32; 2] {
        let Some([x, y, w, h]) = self.slots.get(&(Arc::as_ptr(tex) as usize)).copied() else {
            return uv;
        };
        [
            (x as f32 + uv[0] * w as f32) / self.image.width() as f32,
            (y as f32 + uv[1] * h as f32) / self.image.height() as f32,
        ]
    }
}

fn quad_normal(pos: &[[f32; 3]; 4]) -> Option<[f32; 3]> {
    let mut n = [0.0f32; 3];
    for i in 0..4 {
        let a = pos[i];
        let b = pos[(i + 1) & 3];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !len.is_finite() || len < 1e-9 {
        return None;
    }
    Some([n[0] / len, n[1] / len, n[2] / len])
}

fn triangulate(quads: &[Quad], packed: &Packed) -> (Vec<ItemVertex>, Vec<u32>) {
    let mut vertices = Vec::with_capacity(quads.len() * 4);
    let mut indices = Vec::with_capacity(quads.len() * 6);
    for quad in quads {
        let Some(normal) = quad_normal(&quad.pos) else {
            continue;
        };
        let base = vertices.len() as u32;
        for i in 0..4 {
            vertices.push(ItemVertex {
                pos: quad.pos[i],
                uv: packed.remap(&quad.tex, quad.uv[i]),
                color: quad.color,
                normal,
            });
        }
        indices.extend(QUAD_INDICES.map(|i| base + i));
    }
    (vertices, indices)
}

#[cfg(test)]
fn apply_transform(p: [f32; 3], t: &Transform, left_hand: bool) -> [f32; 3] {
    let sign = if left_hand { -1.0 } else { 1.0 };
    let rotation = [t.rotation[0], t.rotation[1] * sign, t.rotation[2] * sign];
    let translation = [t.translation[0] * sign, t.translation[1], t.translation[2]];
    let centred = [
        (p[0] - 0.5) * t.scale[0],
        (p[1] - 0.5) * t.scale[1],
        (p[2] - 0.5) * t.scale[2],
    ];
    let rotated = raster::rotate_xyz(centred, rotation);
    [
        rotated[0] + translation[0],
        rotated[1] + translation[1],
        rotated[2] + translation[2],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::model::DisplayContext;

    const ASSETS: &str = "reference/minecraft-26.3/assets/minecraft";

    fn meshes() -> Option<ItemMeshes> {
        if !std::path::Path::new(ASSETS).exists() {
            eprintln!("assets missing, skipping");
            return None;
        }
        Some(ItemMeshes::new(crate::blocks::registry().assets().clone()))
    }

    #[test]
    fn a_branch_left_out_draws_the_missing_model() {
        let meshes = ItemMeshes::new(Arc::new(Assets::new(std::path::Path::new("none"))));
        let select =
            r#"{"type":"minecraft:select","property":"minecraft:display_context","cases":[]}"#;
        let vertices = |src: &str| {
            let tree = ModelTree::compile(&crate::items::json::Json::parse(src).unwrap())
                .expect("dynamic tree");
            let (use_, world) = (ItemUse::NONE, ItemWorld::default());
            let leaf = tree.leaf(tree.eval("gui", &use_, &world));
            meshes
                .build_leaf("x:y", Some(leaf), "gui", &use_, &world)
                .map(|mesh| mesh.vertices.len())
        };
        assert_eq!(vertices(select), Some(24));
        let layered = format!(r#"{{"type":"minecraft:composite","models":[{select},{select}]}}"#);
        assert_eq!(vertices(&layered), Some(48));
    }

    #[test]
    fn sprite_item_is_extruded() {
        let Some(meshes) = meshes() else { return };
        let mesh = meshes
            .build(
                "diamond_sword",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("diamond_sword");
        assert!(mesh.generated);
        assert_eq!(mesh.indices.len(), mesh.vertices.len() / 4 * 6);
        assert!(
            mesh.vertices.len() > 4 * 20,
            "only {} vertices",
            mesh.vertices.len()
        );

        let mut depths: Vec<f32> = mesh.vertices.iter().map(|v| v.pos[2]).collect();
        depths.sort_by(f32::total_cmp);
        assert!((depths[0] - MIN_Z / 16.0).abs() < 1e-6);
        assert!((depths[depths.len() - 1] - MAX_Z / 16.0).abs() < 1e-6);

        for v in &mesh.vertices {
            assert!(v.uv[0] >= 0.0 && v.uv[0] <= 1.0, "u {:?}", v.uv);
            assert!(v.uv[1] >= 0.0 && v.uv[1] <= 1.0, "v {:?}", v.uv);
            for axis in 0..3 {
                assert!(
                    v.pos[axis] >= -1e-6 && v.pos[axis] <= 1.0 + 1e-6,
                    "pos {:?}",
                    v.pos
                );
            }
            let len =
                (v.normal[0] * v.normal[0] + v.normal[1] * v.normal[1] + v.normal[2] * v.normal[2])
                    .sqrt();
            assert!((len - 1.0).abs() < 1e-4, "normal {:?}", v.normal);
        }
        assert_eq!((mesh.image.width(), mesh.image.height()), (16, 16));
    }

    #[test]
    fn block_item_is_a_cube() {
        let Some(meshes) = meshes() else { return };
        let mesh = meshes
            .build(
                "stone",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("stone");
        assert!(!mesh.generated);
        assert_eq!(mesh.vertices.len(), 6 * 4);
        assert_eq!(mesh.indices.len(), 6 * 6);
        let mut normals: Vec<[i32; 3]> = mesh
            .vertices
            .chunks(4)
            .map(|face| {
                let n = face[0].normal;
                [
                    n[0].round() as i32,
                    n[1].round() as i32,
                    n[2].round() as i32,
                ]
            })
            .collect();
        normals.sort_unstable();
        assert_eq!(
            normals,
            [
                [-1, 0, 0],
                [0, -1, 0],
                [0, 0, -1],
                [0, 0, 1],
                [0, 1, 0],
                [1, 0, 0]
            ]
        );
        assert!(
            mesh.display
                .get(DisplayContext::ThirdPersonRightHand)
                .is_some()
        );
    }

    #[test]
    fn chest_gets_synthetic_geometry() {
        let Some(meshes) = meshes() else { return };
        let mesh = meshes
            .build(
                "chest",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("chest");
        assert_eq!(mesh.vertices.len(), 3 * 6 * 4);
        assert!(
            mesh.display
                .get(DisplayContext::ThirdPersonRightHand)
                .is_some()
        );
    }

    #[test]
    fn skull_gets_synthetic_geometry() {
        let Some(meshes) = meshes() else { return };
        let mesh = meshes
            .build(
                "skeleton_skull",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("skeleton_skull");
        assert_eq!(mesh.vertices.len(), 6 * 4);
    }

    #[test]
    fn pot_and_statue_get_synthetic_geometry() {
        let Some(meshes) = meshes() else { return };
        for id in [
            "decorated_pot",
            "copper_golem_statue",
            "exposed_copper_golem_statue",
            "waxed_oxidized_copper_golem_statue",
        ] {
            let mesh = meshes
                .build(
                    id,
                    "thirdperson_righthand",
                    &ItemUse::NONE,
                    &ItemWorld::default(),
                )
                .unwrap_or_else(|| panic!("{id}"));
            assert!(!mesh.generated, "{id}");
            assert!(!mesh.vertices.is_empty(), "{id}");
            assert_eq!(mesh.indices.len(), mesh.vertices.len() / 4 * 6, "{id}");
            assert!(
                mesh.display
                    .get(DisplayContext::ThirdPersonRightHand)
                    .is_some(),
                "{id}",
            );
            for v in &mesh.vertices {
                assert!(v.pos.iter().all(|c| c.is_finite()), "{id} {:?}", v.pos);
                assert!(v.uv.iter().all(|c| c.is_finite()), "{id} {:?}", v.uv);
                assert!(
                    v.normal.iter().all(|c| c.is_finite()),
                    "{id} {:?}",
                    v.normal
                );
            }
        }
    }

    #[test]
    fn transform_matches_hand_computed_point() {
        let Some(meshes) = meshes() else { return };
        let mesh = meshes
            .build(
                "diamond_sword",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("diamond_sword");
        let t = mesh
            .display
            .get(DisplayContext::ThirdPersonRightHand)
            .expect("slot");
        assert_eq!(t.rotation, [0.0, -90.0, 55.0]);

        let right = apply_transform([1.0, 0.5, 0.5], &t, false);
        for (got, want) in right.iter().zip([0.0, 0.59813962, 0.27501999].iter()) {
            assert!((got - want).abs() < 1e-5, "{:?} != {:?}", right, want);
        }
        let left = apply_transform([1.0, 0.5, 0.5], &t, true);
        for (got, want) in left.iter().zip([0.0, -0.09813962, -0.21251999].iter()) {
            assert!((got - want).abs() < 1e-5, "{:?} != {:?}", left, want);
        }
    }

    #[test]
    fn an_animated_sprite_is_outlined_over_every_frame() {
        let strip = RgbaImage::from_fn(2, 4, |x, y| {
            image::Rgba([
                255,
                255,
                255,
                if (x, y) == (0, 0) || (x, y) == (1, 3) {
                    255
                } else {
                    0
                },
            ])
        });
        let frames = Arc::new(frames::tests::cut(r#"{"animation":{}}"#, &strip).unwrap());
        let first = (0..4).map(|i| strip.get_pixel(i % 2, i / 2).0).collect();
        let tex = Arc::new(Tex {
            w: 2,
            h: 2,
            px: first,
            layout: None,
        });
        let still = Arc::new(Tex {
            w: 3,
            h: 1,
            px: vec![[9; 4]; 3],
            layout: None,
        });

        let (mut one, mut both) = (Vec::new(), Vec::new());
        sprite_faces(&tex, None, [1.0; 3], &mut one);
        sprite_faces(&tex, Some(&frames), [1.0; 3], &mut both);
        assert_eq!((one.len(), both.len()), (2 + 4, 2 + 8));

        let mut quads = Vec::new();
        sprite_faces(&still, None, [1.0; 3], &mut quads);
        quads.append(&mut both);
        let packed = Packed::of(
            &quads,
            &Animated::from([(Arc::as_ptr(&tex) as usize, frames)]),
        );
        let animated = packed.frames.expect("one sprite animates");
        assert_eq!(
            (animated.size, animated.sprites.len(), animated.sprites[0].x),
            ((5, 2), 1, 3)
        );
        assert!(Packed::of(&quads, &Animated::new()).frames.is_none());
    }

    #[test]
    fn no_transform_only_recentres() {
        let p = [0.25, 1.0, 0.0];
        assert_eq!(
            apply_transform(p, &Transform::NONE, false),
            [-0.25, 0.5, -0.5]
        );
        assert_eq!(
            apply_transform(p, &Transform::NONE, true),
            [-0.25, 0.5, -0.5]
        );
    }

    #[test]
    fn unknown_id_is_the_missing_cube() {
        let Some(meshes) = meshes() else { return };
        for id in [
            "not_a_real_item",
            "carsim:delorean",
            "../../etc/passwd",
            "a:../../b",
        ] {
            let mesh = meshes
                .build(id, "gui", &ItemUse::NONE, &ItemWorld::default())
                .expect(id);
            assert_eq!(mesh.vertices.len(), 24, "{id}");
            assert!(mesh.display.is_empty(), "{id}");
        }
        assert!(
            meshes
                .build("", "gui", &ItemUse::NONE, &ItemWorld::default())
                .is_none()
        );
    }

    #[test]
    fn display_context_picks_the_selected_case() {
        let Some(meshes) = meshes() else { return };
        assert!(meshes.tree("trident").is_some());
        assert!(meshes.tree("stone").is_none());

        let framed = meshes
            .build("trident", "fixed", &ItemUse::NONE, &ItemWorld::default())
            .expect("framed trident");
        assert!(framed.generated, "the fixed case is the flat sprite model");
        let held = meshes
            .build(
                "trident",
                "thirdperson_righthand",
                &ItemUse::NONE,
                &ItemWorld::default(),
            )
            .expect("held trident");
        assert!(!held.generated);
        assert_ne!(framed.vertices.len(), held.vertices.len());
    }
}
