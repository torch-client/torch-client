use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use azalea_registry::Registry;
use azalea_registry::builtin::ItemKind;

use crate::lang::Key;
use crate::modules::list::{BitList, Built, Entry};

const TITLE: Key = Key::of("lists.items.title");

static GROUPS: [Key; 1] = [Key::of("lists.items.group.items")];

fn build() -> Built {
    let mut entries = Vec::with_capacity(1500);
    for id in 0u32.. {
        if !ItemKind::is_valid_id(id) {
            break;
        }
        let Some(kind) = <ItemKind as Registry>::from_u32(id) else {
            break;
        };
        if kind == ItemKind::Air {
            continue;
        }
        entries.push(Entry {
            group: 0,
            label: Cow::Owned(kind.to_str().trim_start_matches("minecraft:").to_string()),
            shown: Key::NONE,
            on: false,
            color: 0,
        });
    }
    (entries, Vec::new())
}

pub static LIST: BitList = BitList::new("items", TITLE, 214.0, &GROUPS, false, &[], build);

pub static STEAL: BitList = BitList::new("steal_items", TITLE, 214.0, &GROUPS, false, &[], build);

pub static STORE: BitList = BitList::new("store_items", TITLE, 214.0, &GROUPS, false, &[], build);

pub static NO_DROP: BitList =
    BitList::new("no_drop_items", TITLE, 214.0, &GROUPS, false, &[], build);

pub static AUTO_DROP: BitList =
    BitList::new("auto_drop_items", TITLE, 214.0, &GROUPS, false, &[], build);

pub static FAST_USE: BitList =
    BitList::new("fast_use_items", TITLE, 214.0, &GROUPS, false, &[], build);

static BY_NAME: OnceLock<HashMap<String, u16>> = OnceLock::new();

fn by_name() -> &'static HashMap<String, u16> {
    BY_NAME.get_or_init(|| {
        (0..LIST.count())
            .map(|i| (LIST.label(i).to_string(), i as u16))
            .collect()
    })
}

pub fn item_selected(item: &str) -> bool {
    in_list(&LIST, item)
}

pub fn in_list(list: &BitList, item: &str) -> bool {
    match by_name().get(item) {
        Some(&i) => list.enabled(i as usize),
        None => false,
    }
}
