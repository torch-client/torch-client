use super::list::{BitList, Built, Entry, Preset};
use super::registry::{Category, MODULES, ModuleIx};
use crate::lang::Key;

pub(crate) const TITLE: Key = Key::of("clickgui.config.hide_modules");

pub static LIST: BitList = BitList::new(
    "hidden_modules",
    TITLE,
    140.0,
    &Category::KEYS,
    false,
    &[Preset::Clear],
    build,
);

fn build() -> Built {
    let mut rows = Vec::with_capacity(MODULES.len());
    let mut keys = Vec::with_capacity(MODULES.len());
    for m in MODULES.iter().filter(|m| m.built) {
        keys.push((m.id.0 as u32, rows.len() as u32));
        rows.push(Entry {
            group: m.category as u8,
            label: m.name.into(),
            shown: m.name_key,
            on: false,
            color: 0,
        });
    }
    (rows, keys)
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub fn hidden(id: ModuleIx) -> bool {
    LIST.key_enabled(id.0 as u32)
}
