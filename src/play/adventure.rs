use azalea::Client;
use azalea::interact::adventure::{BLOCK_LOOKUP, BlockLookup};
use azalea_core::game_type::GameMode;
use azalea_core::position::BlockPos;
use simdnbt::owned::{NbtCompound, NbtTag};

pub(crate) fn install() {
    let _ = BLOCK_LOOKUP.set(BlockLookup {
        in_tag: crate::client::block_tags::block_in,
        nbt_matches,
    });
}

pub(crate) fn break_restricted(bot: &Client, pos: BlockPos) -> bool {
    let (Ok(world), Ok(inventory)) = (
        bot.world(),
        bot.component::<azalea::entity::inventory::Inventory>(),
    ) else {
        return true;
    };
    let world = world.read();
    azalea::interact::check_is_interaction_restricted(&world, pos, &GameMode::Adventure, &inventory)
}

fn nbt_matches(pos: BlockPos, wanted: &NbtCompound) -> bool {
    crate::blockentities::feed::game_master_tag([pos.x, pos.y, pos.z])
        .and_then(|(_, tag)| tag)
        .is_some_and(|tag| compound_matches(wanted, &tag))
}

fn compound_matches(wanted: &NbtCompound, actual: &NbtCompound) -> bool {
    wanted.iter().all(|(name, tag)| {
        actual
            .get(&name.to_str())
            .is_some_and(|held| tag_matches(tag, held))
    })
}

fn tag_matches(wanted: &NbtTag, actual: &NbtTag) -> bool {
    match (wanted, actual) {
        (NbtTag::Compound(wanted), NbtTag::Compound(actual)) => compound_matches(wanted, actual),
        (NbtTag::List(wanted), NbtTag::List(actual)) => {
            let (wanted, actual) = (wanted.as_nbt_tags(), actual.as_nbt_tags());
            if wanted.is_empty() {
                return actual.is_empty();
            }
            actual.len() >= wanted.len()
                && wanted
                    .iter()
                    .all(|w| actual.iter().any(|a| tag_matches(w, a)))
        }
        _ => wanted == actual,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compound(values: Vec<(&str, NbtTag)>) -> NbtCompound {
        NbtCompound::from_values(values.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    #[test]
    fn a_compound_may_hold_more_than_is_wanted() {
        let held = compound(vec![("a", NbtTag::Int(1)), ("b", NbtTag::Byte(2))]);
        assert!(compound_matches(
            &compound(vec![("a", NbtTag::Int(1))]),
            &held
        ));
        assert!(!compound_matches(
            &compound(vec![("a", NbtTag::Int(2))]),
            &held
        ));
        assert!(
            !compound_matches(&compound(vec![("a", NbtTag::Byte(1))]), &held),
            "the types differ"
        );
        assert!(!compound_matches(
            &compound(vec![("c", NbtTag::Int(1))]),
            &held
        ));
    }

    #[test]
    fn a_list_matches_in_any_order() {
        let list = |v: Vec<i32>| NbtTag::List(v.into());
        assert!(tag_matches(&list(vec![3, 1]), &list(vec![1, 2, 3])));
        assert!(!tag_matches(&list(vec![4]), &list(vec![1, 2, 3])));
        assert!(
            !tag_matches(&list(vec![]), &list(vec![1])),
            "an empty list wants an empty one"
        );
        assert!(tag_matches(&list(vec![]), &list(vec![])));
    }
}
