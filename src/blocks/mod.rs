use crate::platform::time::Instant;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use parking_lot::RwLock;

use crate::items::json::Json;
use crate::items::model::{Assets, Resolved};
use crate::renderer::Sprites;

pub mod ambient;
pub mod bake;
pub mod direction;
pub mod facing;
pub mod rand;
pub mod rotation;
pub mod shape;
#[cfg(feature = "audio")]
pub mod sound_types;
pub mod state;

#[cfg(test)]
pub(crate) mod tests;

pub use bake::{BakedBlock, BakedModel, BakedQuad};
use state::{ModelRef, Rot, StateDef};

pub(crate) fn is_air(kind: azalea_registry::builtin::BlockKind) -> bool {
    use azalea_registry::builtin::BlockKind;
    matches!(
        kind,
        BlockKind::Air | BlockKind::CaveAir | BlockKind::VoidAir
    )
}

pub(crate) fn state_is_air(state: azalea::block::BlockState) -> bool {
    is_air(state.as_block_kind())
}

type ModelKey = (String, Rot);

pub struct Blocks {
    defs: HashMap<String, Vec<StateDef>>,
    models: RwLock<HashMap<ModelKey, Arc<BakedModel>>>,
    baked: RwLock<HashMap<u16, Arc<BakedBlock>>>,
    sprites: Sprites,
    assets: Arc<Assets>,
    generation: u32,
    missing_defs: AtomicU32,
    missing_textures: AtomicU32,
}

static REGISTRY: RwLock<Option<Arc<Blocks>>> = RwLock::new(None);
static GENERATION: AtomicU32 = AtomicU32::new(0);

pub fn registry() -> Arc<Blocks> {
    if let Some(blocks) = REGISTRY.read().as_ref() {
        return blocks.clone();
    }
    REGISTRY
        .write()
        .get_or_insert_with(|| Arc::new(Blocks::load(Sprites::default())))
        .clone()
}

pub fn block_name(state: azalea::block::BlockState) -> &'static str {
    Box::<dyn azalea::block::BlockTrait>::from(state).id()
}

fn read_layers(name: &str) -> Vec<StateDef> {
    let mut layers = Vec::new();
    let path = crate::assets_root().join(format!("blockstates/{name}.json"));
    for text in crate::platform::assets::read_stack(path).iter().rev() {
        let Some(json) = Json::parse(text) else {
            crate::log_warn!("blocks", "{name}.json did not parse");
            continue;
        };
        match StateDef::parse(&json) {
            Some(def) => layers.push(def),
            None => crate::log_warn!("blocks", "{name}.json has no variants/multipart"),
        }
    }
    layers
}

pub(crate) fn added_tints<T: Copy>(
    added: &HashSet<&str>,
    tint_of: impl Fn(&str) -> Option<T>,
) -> HashMap<String, T> {
    let root = crate::assets_root();
    let assets = Assets::new(root);
    let mut names: Vec<String> = crate::platform::assets::read_dir(root.join("blockstates"))
        .iter()
        .filter_map(|path| Some(path.file_stem()?.to_str()?.to_owned()))
        .collect();
    names.sort_unstable();
    let mut out = HashMap::new();
    for name in names {
        let Some(tint) = tint_of(&name) else { continue };
        let particles = !matches!(name.as_str(), "grass_block" | "pink_petals" | "wildflowers");
        for def in read_layers(&name) {
            for reference in def.slots().flat_map(|slot| &slot.choices) {
                for sprite in tinted_sprites(&assets.model(&reference.model), particles) {
                    if added.contains(sprite.as_str()) {
                        out.entry(sprite).or_insert(tint);
                    }
                }
            }
        }
    }
    out
}

fn tinted_sprites(model: &Resolved, particles: bool) -> Vec<String> {
    let (mut tinted, mut plain) = (Vec::new(), Vec::new());
    for face in model.elements.iter().flat_map(|elem| &elem.faces) {
        if let Some(sprite) = model.texture_path(&face.texture) {
            let used = if face.tint >= 0 {
                &mut tinted
            } else {
                &mut plain
            };
            used.push(sprite);
        }
    }
    if particles {
        tinted.extend(
            model
                .texture_path("particle")
                .filter(|sprite| !plain.contains(sprite)),
        );
    }
    tinted
        .iter()
        .map(|path| bake::sprite_key(path).to_owned())
        .collect()
}

pub fn install(blocks: Blocks) {
    *REGISTRY.write() = Some(Arc::new(blocks));
}

pub fn cache_bytes() -> (u64, usize, usize) {
    REGISTRY
        .read()
        .as_ref()
        .map_or((0, 0, 0), |blocks| blocks.cache_bytes())
}

impl Blocks {
    pub fn load(sprites: Sprites) -> Blocks {
        let started = Instant::now();
        let root = crate::assets_root();
        let assets = Arc::new(Assets::new(root));
        let mut defs = HashMap::new();
        let dir = root.join("blockstates");
        let blockstates = crate::platform::assets::read_dir(&dir);
        if blockstates.is_empty() && crate::assets_present() {
            crate::log_warn!("blocks", "cannot read {}", dir.display());
        }
        for path in blockstates {
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let layers = read_layers(name);
            if !layers.is_empty() {
                defs.insert(name.to_string(), layers);
            }
        }
        crate::log_info!(
            "blocks",
            "{} blockstates parsed in {:.1} ms",
            defs.len(),
            started.elapsed().as_secs_f32() * 1000.0
        );
        Blocks {
            defs,
            models: RwLock::new(HashMap::new()),
            baked: RwLock::new(HashMap::new()),
            sprites,
            assets,
            generation: GENERATION.fetch_add(1, Ordering::Relaxed) + 1,
            missing_defs: AtomicU32::new(0),
            missing_textures: AtomicU32::new(0),
        }
    }

    pub fn sprites(&self) -> &Sprites {
        &self.sprites
    }

    pub fn assets(&self) -> &Arc<Assets> {
        &self.assets
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn cache_bytes(&self) -> (u64, usize, usize) {
        let models = self.models.read();
        let quad = std::mem::size_of::<bake::BakedQuad>() as u64;
        let bytes = models.values().map(|m| m.quads.len() as u64 * quad).sum();
        (bytes, self.baked.read().len(), models.len())
    }

    pub fn baked(&self, state_id: u16, name: &str, props: &HashMap<&str, &str>) -> Arc<BakedBlock> {
        if let Some(hit) = self.baked.read().get(&state_id) {
            return hit.clone();
        }
        let built = Arc::new(self.build(name, props));
        self.baked.write().insert(state_id, built.clone());
        built
    }

    fn build(&self, name: &str, props: &HashMap<&str, &str>) -> BakedBlock {
        let Some(layers) = self.defs.get(name) else {
            self.missing_defs.fetch_add(1, Ordering::Relaxed);
            return BakedBlock::default();
        };
        let Some(def) = layers
            .iter()
            .find(|def| def.covers(props))
            .or(layers.first())
        else {
            return BakedBlock::default();
        };
        let mut out = BakedBlock::default();
        for slot in def.select(props) {
            let part = bake::bake_slot(slot, |r| self.model(r));
            out.cull_all &= part
                .choices
                .iter()
                .all(|m| m.quads.iter().all(|q| q.cull.is_some()));
            out.ambient_occlusion &= part.choices.iter().all(|m| m.ambient_occlusion);
            out.randomized |= part.choices.len() > 1;
            out.parts.push(part);
        }
        out
    }

    fn model(&self, reference: &ModelRef) -> Arc<BakedModel> {
        let key = (reference.model.clone(), reference.rot);
        if let Some(hit) = self.models.read().get(&key) {
            return hit.clone();
        }
        let built = Arc::new(bake::bake_model(
            &self.assets,
            &reference.model,
            reference.rot,
            &self.sprites,
        ));
        if built.missing_textures > 0 {
            self.missing_textures
                .fetch_add(built.missing_textures, Ordering::Relaxed);
        }
        self.models.write().insert(key, built.clone());
        built
    }

    #[cfg(test)]
    pub fn definition_count(&self) -> usize {
        self.defs.len()
    }

    #[cfg(test)]
    pub fn definition_for_test(&self, name: &str) -> Option<&StateDef> {
        self.defs.get(name).and_then(|layers| layers.first())
    }

    #[cfg(test)]
    pub fn misses(&self) -> (u32, u32) {
        (
            self.missing_defs.load(Ordering::Relaxed),
            self.missing_textures.load(Ordering::Relaxed),
        )
    }
}
