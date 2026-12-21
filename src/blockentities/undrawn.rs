use std::str::FromStr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use azalea::block::BlockState;
use azalea_registry::builtin::BlockEntityKind;
use bevy::platform::collections::HashMap;
use simdnbt::owned::Nbt;

struct Entry {
    kind: BlockEntityKind,
    raw: Option<Arc<Nbt>>,
}

#[derive(Default)]
struct Store {
    columns: HashMap<[i32; 2], HashMap<[i32; 3], Entry>>,
    kinds: HashMap<u16, Option<BlockEntityKind>>,
}

crate::util::global!(fn store_cell() -> Mutex<Store>);

fn store() -> MutexGuard<'static, Store> {
    store_cell().lock().unwrap_or_else(PoisonError::into_inner)
}

fn column(pos: [i32; 3]) -> [i32; 2] {
    [pos[0] >> 4, pos[2] >> 4]
}

pub(super) fn is_undrawn(kind: BlockEntityKind) -> bool {
    use BlockEntityKind as K;
    matches!(
        kind,
        K::Furnace
            | K::BlastFurnace
            | K::Smoker
            | K::Barrel
            | K::Hopper
            | K::Dispenser
            | K::Dropper
            | K::Crafter
            | K::BrewingStand
            | K::Jukebox
            | K::ChiseledBookshelf
            | K::Beehive
            | K::Comparator
            | K::DaylightDetector
            | K::CommandBlock
            | K::CreakingHeart
            | K::SculkSensor
            | K::CalibratedSculkSensor
            | K::SculkCatalyst
            | K::SculkShrieker
    )
}

fn kind_for_block(id: &str) -> Option<BlockEntityKind> {
    match id {
        "chain_command_block" | "repeating_command_block" => Some(BlockEntityKind::CommandBlock),
        "bee_nest" => Some(BlockEntityKind::Beehive),
        _ => BlockEntityKind::from_str(id)
            .ok()
            .filter(|&k| is_undrawn(k)),
    }
}

pub(super) fn on_chunk(at: [i32; 2], entities: Vec<([i32; 3], BlockEntityKind, Nbt)>) {
    let table: HashMap<_, _> = entities
        .into_iter()
        .map(|(pos, kind, tag)| {
            (
                pos,
                Entry {
                    kind,
                    raw: Some(Arc::new(tag)),
                },
            )
        })
        .collect();
    let mut store = store();
    if table.is_empty() {
        store.columns.remove(&at);
    } else {
        store.columns.insert(at, table);
    }
}

pub(super) fn on_data(pos: [i32; 3], kind: BlockEntityKind, tag: &Nbt) {
    if is_undrawn(kind) {
        let entry = Entry {
            kind,
            raw: Some(Arc::new(tag.clone())),
        };
        store()
            .columns
            .entry(column(pos))
            .or_default()
            .insert(pos, entry);
    }
}

pub(super) fn on_block_change(pos: [i32; 3], new: BlockState) {
    let mut store = store();
    let Store { columns, kinds } = &mut *store;
    let kind = *kinds
        .entry(new.id())
        .or_insert_with(|| kind_for_block(crate::blocks::block_name(new)));
    match kind {
        Some(kind) => {
            let table = columns.entry(column(pos)).or_default();
            if table.get(&pos).is_none_or(|e| e.kind != kind) {
                table.insert(pos, Entry { kind, raw: None });
            }
        }
        None => {
            if let Some(table) = columns.get_mut(&column(pos)) {
                table.remove(&pos);
            }
        }
    }
}

pub(super) fn on_forget_chunk(at: [i32; 2]) {
    store().columns.remove(&at);
}

pub(super) fn reset() {
    store().columns.clear();
}

pub(super) fn raw_at(pos: [i32; 3]) -> Option<(BlockEntityKind, Arc<Nbt>)> {
    let store = store();
    let entry = store.columns.get(&column(pos))?.get(&pos)?;
    Some((entry.kind, entry.raw.clone()?))
}

pub(super) fn append_kinds(out: &mut Vec<([i32; 3], BlockEntityKind)>) {
    out.extend(
        store()
            .columns
            .values()
            .flat_map(|t| t.iter())
            .map(|(pos, e)| (*pos, e.kind)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_drawn_or_undrawn_never_both() {
        for id in [
            "furnace",
            "barrel",
            "hopper",
            "crafter",
            "bee_nest",
            "chain_command_block",
            "chest",
            "oak_sign",
            "stone",
        ] {
            let here = kind_for_block(id);
            assert!(
                here.is_none() || super::super::feed::kind_for_block(id).is_none(),
                "{id}"
            );
        }
        assert_eq!(kind_for_block("bee_nest"), Some(BlockEntityKind::Beehive));
        assert_eq!(kind_for_block("chest"), None);
        assert_eq!(kind_for_block("stone"), None);
    }
}
