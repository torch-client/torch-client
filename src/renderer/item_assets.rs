use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::items::dispatch::{Definitions, Leaf, Needles, leaf_key};
use crate::items::frames::ItemFrames;
use crate::items::mesh::{ItemMesh, ItemMeshes, ItemState, ModelTree, Transform as ItemTransform};
use crate::items::model::{DisplayContext, DisplayTransforms};
use crate::renderer::anim::HeldItem;

pub use crate::items::mesh::{ChargeType, ItemUse, ItemWorld, Owner};

impl ItemUse<'_> {
    pub fn of(item: &HeldItem, using: bool, use_ticks: f32) -> ItemUse<'_> {
        let charge = match (item.charged, item.rocket) {
            (false, _) => ChargeType::None,
            (true, false) => ChargeType::Arrow,
            (true, true) => ChargeType::Rocket,
        };
        ItemUse {
            using,
            use_ticks: if using { use_ticks } else { 0.0 },
            charge,
            trim: item.trim,
            block_state: item.block_state,
            has_lodestone: item.has_lodestone,
            lodestone: item.lodestone,
            bundle_selected: false,
            broken: item.broken,
            fishing_cast: false,
            use_max: item.use_duration,
            quick_charge: item.quick_charge,
            owner: None,
            selected: false,
            dye: item.dye,
            custom: item.custom.as_ref(),
            painting: item.painting.as_deref(),
        }
    }
}

#[derive(Clone)]
pub struct ItemGpu {
    pub mesh: Handle<Mesh>,
    pub texture: Handle<Image>,
    pub display: DisplayTransforms,
    pub bounds: (Vec3, Vec3),
}

impl ItemGpu {
    pub fn transform(&self, slot: &str) -> ItemTransform {
        DisplayContext::parse(slot).map_or(ItemTransform::NONE, |ctx| self.for_context(ctx))
    }

    pub fn for_context(&self, ctx: DisplayContext) -> ItemTransform {
        self.display.for_context(ctx)
    }
}

#[derive(Resource)]
pub struct ItemAssets {
    builder: ItemMeshes,
    built: HashMap<String, Built>,
    states: Vec<String>,
    uses: u64,
    animated: Vec<AnimatedItem>,
    trees: HashMap<String, Option<Arc<ModelTree>>>,
    definitions: Arc<Definitions>,
    swap: HashMap<String, (f32, bool)>,
    epoch: u32,
    world: ItemWorld,
    needles: Needles,
    local: Option<Owner>,
    fishers: Vec<i32>,
}

const MISSING_KEY: &str = "@";

const MAX_STATES: usize = 512;

#[cfg_attr(not(feature = "animated_textures"), allow(dead_code))]
struct AnimatedItem {
    key: String,
    texture: Handle<Image>,
    frames: Arc<ItemFrames>,
}

struct Built {
    args: ItemArgs,
    gpu: Option<ItemGpu>,
    used: u64,
}

#[derive(Clone)]
pub struct ItemArgs {
    key: String,
    id: String,
    ctx: String,
    state: ItemState,
    leaf: Option<u16>,
}

pub struct ItemParts {
    mesh: Mesh,
    texture: Image,
    frames: Option<Arc<ItemFrames>>,
    display: DisplayTransforms,
    bounds: (Vec3, Vec3),
}

impl ItemAssets {
    pub fn new(definitions: Arc<Definitions>) -> ItemAssets {
        ItemAssets {
            builder: ItemMeshes::new(crate::blocks::registry().assets().clone()),
            built: HashMap::new(),
            trees: HashMap::new(),
            definitions,
            swap: HashMap::new(),
            states: Vec::new(),
            uses: 0,
            animated: Vec::new(),
            epoch: 0,
            world: ItemWorld::default(),
            needles: Needles::default(),
            local: None,
            fishers: Vec::new(),
        }
    }

    pub fn begin_frame(
        &mut self,
        view: &crate::renderer::frame_view::FrameView,
        sun_angle: f32,
        moon_phase: usize,
    ) {
        let local = &view.local;
        let yaw = local.body_yaw + local.head_yaw;
        self.world = self.needles.step(
            view.game_time,
            yaw,
            sun_angle,
            moon_phase,
            view.compass_spawn,
            view.compass_death,
            crate::renderer::dimension::level_name(),
            view.world_run.runs,
        );
        self.local = view.in_world.then_some(Owner {
            pos: view.player_lerp,
            yaw,
            local: true,
            seed: 0,
        });
        self.fishers.clear();
        self.fishers.extend(
            view.entities
                .iter()
                .filter(|anim| anim.kind == azalea_registry::builtin::EntityKind::FishingBobber)
                .filter_map(|anim| anim.sample(view.partial).extras.hook_owner),
        );
    }

    pub fn fishing_cast(&self, entity_id: i32, main_hand_id: &str, main_hand: bool) -> bool {
        self.fishers.contains(&entity_id) && (main_hand_id == "fishing_rod") == main_hand
    }

    pub fn world(&self) -> ItemWorld {
        self.world
    }

    pub fn local_owner(&self) -> Option<Owner> {
        self.local
    }

    pub fn swap_animation_scale(&mut self, id: &str) -> f32 {
        self.swap_animation(id).0
    }

    pub fn plays_swap_animation(&mut self, id: &str) -> bool {
        self.swap_animation(id).1
    }

    fn swap_animation(&mut self, id: &str) -> (f32, bool) {
        if id.is_empty() {
            return (1.0, true);
        }
        if let Some(&swap) = self.swap.get(id) {
            return swap;
        }
        let swap = match self.definitions.get(id) {
            Some(definition) => definition.swap,
            None => self.builder.swap_animation(id),
        };
        self.swap.insert(id.to_owned(), swap);
        swap
    }

    pub fn reload_args(&self) -> Vec<ItemArgs> {
        self.built
            .iter()
            .filter(|(key, built)| built.gpu.is_some() && !key.contains(['@', '/']))
            .map(|(_, built)| built.args.clone())
            .collect()
    }

    pub fn rebuild(
        builder: &ItemMeshes,
        args: Vec<ItemArgs>,
    ) -> Vec<(ItemArgs, Option<ItemParts>)> {
        args.into_iter()
            .map(|args| {
                let parts = builder
                    .build(&args.id, &args.ctx, &args.state.use_(), &args.state.world)
                    .and_then(parts);
                (args, parts)
            })
            .collect()
    }

    pub fn adopt(
        &mut self,
        builder: ItemMeshes,
        definitions: Arc<Definitions>,
        rebuilt: Vec<(ItemArgs, Option<ItemParts>)>,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
    ) {
        self.builder = builder;
        self.definitions = definitions;
        self.epoch = self.epoch.wrapping_add(1);
        self.trees.clear();
        self.swap.clear();
        self.animated.clear();
        let kept: std::collections::HashSet<&str> =
            rebuilt.iter().map(|(args, _)| args.key.as_str()).collect();
        self.built
            .retain(|key, _| !key.contains(['@', '/']) && kept.contains(key.as_str()));
        for (args, parts) in rebuilt {
            let Some(gpu) = self
                .built
                .get_mut(&args.key)
                .and_then(|built| built.gpu.as_mut())
            else {
                continue;
            };
            match parts {
                Some(parts) => self
                    .animated
                    .extend(refill(gpu, args.key, parts, meshes, images)),
                None => {
                    self.built.remove(&args.key);
                }
            }
        }
        self.states.retain(|key| self.built.contains_key(key));
    }

    #[cfg(feature = "animated_textures")]
    pub fn set_animated(
        &mut self,
        on: bool,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
    ) {
        crate::items::frames::set_animated(on);
        if !on {
            self.builder.forget_frames();
        }
        let were: std::collections::HashSet<String> =
            self.animated.drain(..).map(|item| item.key).collect();
        for (key, built) in &mut self.built {
            let Built {
                args,
                gpu: Some(gpu),
                ..
            } = built
            else {
                continue;
            };
            if !on && !were.contains(key) {
                continue;
            }
            let (use_, world) = (args.state.use_(), &args.state.world);
            let tree = self
                .trees
                .entry(ItemMeshes::item_of(&args.id).to_owned())
                .or_insert_with(|| compiled(&self.definitions, &self.builder, &args.id));
            let leaf = tree
                .as_ref()
                .zip(args.leaf)
                .map(|(tree, index)| tree.leaf(index));
            let Some(parts) = self
                .builder
                .build_leaf(&args.id, leaf, &args.ctx, &use_, world)
                .and_then(parts)
            else {
                continue;
            };
            if !on || parts.frames.is_some() {
                self.animated
                    .extend(refill(gpu, key.clone(), parts, meshes, images));
            }
        }
    }

    #[cfg(feature = "animated_textures")]
    pub fn animated(&self) -> impl Iterator<Item = (AssetId<Image>, &Arc<ItemFrames>)> {
        self.animated
            .iter()
            .filter(|item| match &item.texture {
                Handle::Strong(strong) => Arc::strong_count(strong) > 2,
                Handle::Uuid(..) => true,
            })
            .map(|item| (item.texture.id(), &item.frames))
    }

    pub fn bake_icon(
        &self,
        key: &str,
        edge: u32,
        state: Option<&ItemState>,
        tree: Option<&ModelTree>,
    ) -> Option<image::RgbaImage> {
        self.builder.bake_icon(key, edge, state, tree)
    }

    fn tree(&mut self, id: &str) -> Option<&ModelTree> {
        let id = ItemMeshes::item_of(id);
        if !self.trees.contains_key(id) {
            let tree = compiled(&self.definitions, &self.builder, id);
            self.trees.insert(id.to_string(), tree);
        }
        self.trees.get(id).and_then(Option::as_deref)
    }

    pub fn branch(&mut self, id: &str, ctx: &str, use_: ItemUse) -> u64 {
        if id.is_empty() {
            return 0;
        }
        let world = self.world;
        let (leaf, state) = self.tree(id).map_or((0, 0), |tree| {
            let (leaf, state) = tree.pick(ctx, &use_, &world);
            (u32::from(leaf) + 1, state)
        });
        u64::from((self.epoch << 17) | leaf) ^ state
    }

    pub fn get(
        &mut self,
        id: &str,
        ctx: &str,
        use_: ItemUse,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
    ) -> Option<&ItemGpu> {
        if id.is_empty() {
            return None;
        }
        let world = self.world;
        self.tree(id);
        let item = ItemMeshes::item_of(id);
        let tree = self.trees.get(item).and_then(Option::as_deref);
        let mut state = 0;
        let mut leaf = None;
        let mut leaf_index = None;
        let key = match tree {
            None if id.contains('/') => Cow::Owned(format!("{id}@")),
            None => Cow::Borrowed(id),
            Some(tree) => {
                let index;
                (index, state) = tree.pick(ctx, &use_, &world);
                let picked = tree.leaf(index);
                leaf = Some(picked);
                leaf_index = Some(index);
                entry_key(id, picked, index, state)
            }
        };
        let key = if tree.is_none()
            && !self.built.contains_key(key.as_ref())
            && !self.builder.is_defined(id)
        {
            Cow::Borrowed(MISSING_KEY)
        } else {
            key
        };
        if !self.built.contains_key(key.as_ref()) {
            let mut frames = None;
            let built = self.builder.build_leaf(id, leaf, ctx, &use_, &world);
            let gpu = built.and_then(parts).map(|parts| {
                frames = parts.frames;
                ItemGpu {
                    mesh: meshes.add(parts.mesh),
                    texture: images.add(parts.texture),
                    display: parts.display,
                    bounds: parts.bounds,
                }
            });
            let args = ItemArgs {
                key: key.to_string(),
                id: id.to_owned(),
                ctx: ctx.to_owned(),
                state: ItemState::of(&use_, &world),
                leaf: leaf_index,
            };
            if state != 0 || (item != id && key != MISSING_KEY) {
                if self.states.len() >= MAX_STATES {
                    let used = |key: &String| self.built.get(key).map_or(0, |built| built.used);
                    if let Some(oldest) =
                        (0..self.states.len()).min_by_key(|&i| used(&self.states[i]))
                    {
                        let oldest = self.states.swap_remove(oldest);
                        self.built.remove(&oldest);
                        self.animated.retain(|item| item.key != oldest);
                    }
                }
                self.states.push(key.to_string());
            }
            if let (Some(frames), Some(gpu)) = (frames, &gpu) {
                self.animated.push(AnimatedItem {
                    key: key.to_string(),
                    texture: gpu.texture.clone(),
                    frames,
                });
            }
            self.built
                .insert(key.to_string(), Built { args, gpu, used: 0 });
        }
        self.uses += 1;
        let built = self.built.get_mut(key.as_ref())?;
        built.used = self.uses;
        built.gpu.as_ref()
    }
}

fn entry_key<'a>(id: &str, leaf: &'a Leaf, index: u16, state: u64) -> Cow<'a, str> {
    match leaf.icon.as_deref() {
        Some(path) if state == 0 && path.contains('/') && ItemMeshes::item_of(id) == id => {
            Cow::Borrowed(path)
        }
        _ => Cow::Owned(leaf_key(id, index, state)),
    }
}

fn compiled(definitions: &Definitions, builder: &ItemMeshes, id: &str) -> Option<Arc<ModelTree>> {
    match definitions.get(ItemMeshes::item_of(id)) {
        Some(definition) => Some(definition.tree.clone()),
        None => builder.tree(id).map(Arc::new),
    }
}

fn refill(
    gpu: &mut ItemGpu,
    key: String,
    parts: ItemParts,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
) -> Option<AnimatedItem> {
    let _ = meshes.insert(&gpu.mesh, parts.mesh);
    let _ = images.insert(&gpu.texture, parts.texture);
    gpu.display = parts.display;
    gpu.bounds = parts.bounds;
    Some(AnimatedItem {
        key,
        texture: gpu.texture.clone(),
        frames: parts.frames?,
    })
}

pub fn step_item_world(
    view: Res<crate::renderer::frame_view::FrameView>,
    environment: Res<crate::renderer::environment::Environment>,
    mut assets: ResMut<ItemAssets>,
) {
    assets.begin_frame(&view, environment.sky.sun_angle, environment.sky.moon_phase);
}

fn parts(built: ItemMesh) -> Option<ItemParts> {
    if built.vertices.is_empty() {
        return None;
    }

    #[cfg_attr(not(feature = "shader_support"), allow(unused_mut))]
    let mut texture = super::rgba_image(
        built.image.width(),
        built.image.height(),
        built.image.into_raw(),
        RenderAssetUsages::RENDER_WORLD,
    );
    #[cfg(feature = "shader_support")]
    if built.frames.is_some() {
        super::packdraw::allow_display_view(&mut texture);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        built.vertices.iter().map(|v| v.pos).collect::<Vec<_>>(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        built.vertices.iter().map(|v| v.uv).collect::<Vec<_>>(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        built.vertices.iter().map(|v| v.normal).collect::<Vec<_>>(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_COLOR,
        built
            .vertices
            .iter()
            .map(|v| {
                [
                    crate::util::mth::srgb_to_linear(v.color[0]),
                    crate::util::mth::srgb_to_linear(v.color[1]),
                    crate::util::mth::srgb_to_linear(v.color[2]),
                    1.0,
                ]
            })
            .collect::<Vec<_>>(),
    );
    mesh.insert_indices(Indices::U32(built.indices));

    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for v in &built.vertices {
        min = min.min(Vec3::from(v.pos));
        max = max.max(Vec3::from(v.pos));
    }

    Some(ItemParts {
        mesh,
        texture,
        frames: built.frames,
        display: built.display,
        bounds: (min, max),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaf_of_a_coloured_or_patterned_stack_has_a_key_of_its_own() {
        let json = crate::items::json::Json::parse(
            r#"{"type":"minecraft:condition","property":"minecraft:using_item",
            "on_false":{"type":"minecraft:model","model":"minecraft:item/a"},
            "on_true":{"type":"minecraft:model","model":"minecraft:item/b"}}"#,
        );
        let tree = ModelTree::compile(&json.unwrap()).expect("dynamic tree");
        let key = |id: &str| entry_key(id, tree.leaf(0), 0, 0).into_owned();
        assert_eq!(key("potion"), "item/a");
        assert_eq!(key("potion#ff0000"), "potion#ff0000@0");
        assert_ne!(key("potion#ff0000"), key("potion#00ff00"));
        assert_eq!(key("shield!creeper.15"), "shield!creeper.15@0");
    }
}
