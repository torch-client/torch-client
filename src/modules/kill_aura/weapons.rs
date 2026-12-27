use std::borrow::Cow;

use crate::lang::Key;
use crate::modules::list::{BitList, Built, Entry, Preset};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Weapon {
    Sword,
    Axe,
    Pickaxe,
    Shovel,
    Hoe,
    Mace,
    Spear,
    Trident,
}

const ROWS: [(Weapon, &str, Key, bool); 8] = [
    (Weapon::Sword, "sword", Key::of("lists.weapons.sword"), true),
    (Weapon::Axe, "axe", Key::of("lists.weapons.axe"), true),
    (
        Weapon::Pickaxe,
        "pickaxe",
        Key::of("lists.weapons.pickaxe"),
        false,
    ),
    (
        Weapon::Shovel,
        "shovel",
        Key::of("lists.weapons.shovel"),
        false,
    ),
    (Weapon::Hoe, "hoe", Key::of("lists.weapons.hoe"), false),
    (Weapon::Mace, "mace", Key::of("lists.weapons.mace"), false),
    (
        Weapon::Spear,
        "spear",
        Key::of("lists.weapons.spear"),
        false,
    ),
    (
        Weapon::Trident,
        "trident",
        Key::of("lists.weapons.trident"),
        true,
    ),
];

static GROUPS: [Key; 1] = [Key::of("lists.weapons.group")];

fn build(all: bool) -> Built {
    let entries = ROWS
        .iter()
        .map(|&(_, label, shown, on)| Entry {
            group: 0,
            label: Cow::Borrowed(label),
            shown,
            on: on || all,
            color: 0,
        })
        .collect();
    let keys = ROWS
        .iter()
        .enumerate()
        .map(|(i, &(w, ..))| (w as u32, i as u32))
        .collect();
    (entries, keys)
}

fn build_weapons() -> Built {
    build(false)
}

fn build_swap_weapons() -> Built {
    build(true)
}

const fn weapon_list(key: &'static str, build: fn() -> Built) -> BitList {
    let title = Key::of("lists.weapons.title");
    BitList::new(
        key,
        title,
        168.0,
        &GROUPS,
        false,
        &[Preset::Defaults, Preset::Clear],
        build,
    )
}

pub static WEAPONS: BitList = weapon_list("kill_aura_weapons", build_weapons);

pub static SWAP_WEAPONS: BitList = weapon_list("attribute_swap_weapons", build_swap_weapons);

pub static HITBOX_WEAPONS: BitList = weapon_list("hitbox_weapons", build_swap_weapons);

pub(crate) fn weapon_of(item: &str) -> Option<Weapon> {
    Some(match item {
        "mace" => Weapon::Mace,
        "trident" => Weapon::Trident,
        i if i.ends_with("_sword") => Weapon::Sword,
        i if i.ends_with("_pickaxe") => Weapon::Pickaxe,
        i if i.ends_with("_axe") => Weapon::Axe,
        i if i.ends_with("_shovel") => Weapon::Shovel,
        i if i.ends_with("_hoe") => Weapon::Hoe,
        i if i.ends_with("_spear") => Weapon::Spear,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weapon_types_by_id() {
        assert_eq!(weapon_of("diamond_sword"), Some(Weapon::Sword));
        assert_eq!(weapon_of("netherite_axe"), Some(Weapon::Axe));
        assert_eq!(
            weapon_of("iron_pickaxe"),
            Some(Weapon::Pickaxe),
            "not an axe"
        );
        assert_eq!(weapon_of("wooden_spear"), Some(Weapon::Spear));
        assert_eq!(weapon_of("mace"), Some(Weapon::Mace));
        assert_eq!(weapon_of("trident"), Some(Weapon::Trident));
        assert_eq!(weapon_of("stick"), None);
        assert_eq!(weapon_of(""), None);
    }
}
