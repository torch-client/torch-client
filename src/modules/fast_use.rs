use azalea_registry::builtin::ItemKind;

use super::inventory_tweaks::ItemFilter;
use super::registry::{Id, fast_use as setting};
use super::{items, store};
use crate::util::identifier::item_path;

pub fn repeat_delay(held: impl FnOnce() -> Option<ItemKind>) -> Option<u32> {
    let s = store();
    if !s.enabled(Id::FastUse) {
        return None;
    }
    let fast = match s.choice(setting::FILTER) {
        ItemFilter::All => true,
        ItemFilter::Only => listed(held()?),
        ItemFilter::Except => !listed(held()?),
    };
    fast.then(|| s.num(setting::DELAY).round().max(1.0) as u32)
}

fn listed(kind: ItemKind) -> bool {
    let id = item_path(kind);
    items::in_list(&items::FAST_USE, id)
        || store().flag(setting::BLOCKS) && crate::items::placed::placed_block(id).is_some()
}
