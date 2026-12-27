use std::sync::RwLock;

use azalea_protocol::common::tags::TagMap;
use azalea_registry::builtin::{BlockKind, Fluid};
use azalea_registry::identifier::Identifier;

type Tags = Vec<(String, Box<[i32]>)>;

#[derive(Default)]
struct Filed {
    blocks: Tags,
    fluids: Tags,
}

crate::util::global! {
fn filed() -> RwLock<Filed>
}

fn read(tags: &TagMap, registry: &str) -> Option<Tags> {
    let entries = tags.get(&Identifier::new(registry))?;
    let mut out: Tags = entries
        .iter()
        .map(|tag| {
            (
                tag.name.to_string(),
                tag.elements.clone().into_boxed_slice(),
            )
        })
        .collect();
    out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    Some(out)
}

pub(crate) fn set(tags: &TagMap) {
    let (blocks, fluids) = (read(tags, "block"), read(tags, "fluid"));
    let mut filed = filed().write().unwrap();
    if let Some(blocks) = blocks {
        filed.blocks = blocks;
    }
    if let Some(fluids) = fluids {
        filed.fluids = fluids;
    }
}

pub(crate) fn clear() {
    *filed().write().unwrap() = Filed::default();
}

fn holding(tags: &Tags, id: i32) -> Vec<String> {
    tags.iter()
        .filter(|(_, members)| members.contains(&id))
        .map(|(name, _)| name.clone())
        .collect()
}

pub(crate) fn block_in(tag: &Identifier, kind: BlockKind) -> bool {
    let name = tag.to_string();
    let filed = filed().read().unwrap();
    let found = filed
        .blocks
        .binary_search_by(|(held, _)| held.as_str().cmp(&name));
    found.is_ok_and(|i| filed.blocks[i].1.contains(&(kind as i32)))
}

pub(crate) fn of_block(kind: BlockKind) -> Vec<String> {
    holding(&filed().read().unwrap().blocks, kind as i32)
}

pub(crate) fn of_fluid(kind: Fluid) -> Vec<String> {
    holding(&filed().read().unwrap().fluids, kind as i32)
}
