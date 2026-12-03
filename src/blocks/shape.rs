use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use azalea::block::{BlockState, BlockTrait};
use parking_lot::Mutex;

use super::state::{ModelRef, StateDef};
use crate::items::json::Json;
use crate::items::model::Assets;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shape {
    pub is_solid: bool,
    pub full_cube: bool,
}

static TABLE: OnceLock<Box<[OnceLock<Shape>]>> = OnceLock::new();

fn table() -> &'static [OnceLock<Shape>] {
    TABLE.get_or_init(|| {
        (0..=BlockState::MAX_STATE as usize)
            .map(|_| OnceLock::new())
            .collect()
    })
}

pub fn of(state: BlockState) -> Option<Shape> {
    let Some(slot) = table().get(state.id() as usize) else {
        return compute(state);
    };
    if let Some(hit) = slot.get() {
        return Some(*hit);
    }
    let shape = compute(state)?;
    Some(*slot.get_or_init(|| shape))
}

fn compute(state: BlockState) -> Option<Shape> {
    let block: Box<dyn BlockTrait> = Box::<dyn BlockTrait>::from(state);
    let name = block.id();
    let props = block.property_map();
    let def = definition(name)?;
    let mut out = Shape::default();
    let Some(def) = def else {
        return Some(out);
    };
    for slot in def.select(&props) {
        out.is_solid |= slot.choices.iter().all(|r| model_flags(r).0);
        out.full_cube |= slot.choices.iter().all(|r| model_flags(r).1);
    }
    Some(out)
}

fn definition(name: &'static str) -> Option<Option<Arc<StateDef>>> {
    static DEFS: Mutex<Option<HashMap<&'static str, Option<Arc<StateDef>>>>> = Mutex::new(None);
    if let Some(hit) = DEFS.lock().as_ref().and_then(|defs| defs.get(name)) {
        return Some(hit.clone());
    }
    let path = crate::assets_root().join(format!("blockstates/{name}.json"));
    let text = crate::platform::assets::read_to_string_base(path)?;
    let def = Json::parse(&text)
        .and_then(|json| StateDef::parse(&json))
        .map(Arc::new);
    DEFS.lock()
        .get_or_insert_with(HashMap::new)
        .insert(name, def.clone());
    Some(def)
}

fn model_flags(reference: &ModelRef) -> (bool, bool) {
    static ASSETS: OnceLock<Assets> = OnceLock::new();
    static FLAGS: Mutex<Option<HashMap<String, (bool, bool)>>> = Mutex::new(None);
    if let Some(hit) = FLAGS
        .lock()
        .as_ref()
        .and_then(|flags| flags.get(&reference.model))
    {
        return *hit;
    }
    let assets = ASSETS.get_or_init(|| Assets::base(crate::assets_root()));
    let flags = super::bake::shape_flags(&assets.model(&reference.model), base_opaque);
    FLAGS
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(reference.model.clone(), flags);
    flags
}

pub(super) fn base_opaque(path: &str) -> Option<bool> {
    static CACHE: Mutex<Option<HashMap<String, Option<bool>>>> = Mutex::new(None);
    let stem = path.strip_prefix("block/")?;
    if stem == "grass_block_side_overlay" {
        return None;
    }
    if let Some(hit) = CACHE.lock().as_ref().and_then(|cache| cache.get(stem)) {
        return *hit;
    }
    let file = crate::textures_dir()
        .join("block")
        .join(format!("{stem}.png"));
    let opaque = crate::platform::assets::read_base(&file)
        .and_then(|bytes| image::load_from_memory(&bytes).ok())
        .map(|image| crate::renderer::is_fully_opaque(&image.to_rgba8()));
    CACHE
        .lock()
        .get_or_insert_with(HashMap::new)
        .insert(stem.to_string(), opaque);
    opaque
}
