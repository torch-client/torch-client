use std::{cmp::Ordering, sync::OnceLock};

use azalea_block::{BlockState, BlockTrait};
use azalea_core::position::BlockPos;
use azalea_inventory::components::{AdventureModePredicate, BlockPredicate, BlockStateValueMatcher};
use azalea_registry::{HolderSet, builtin::BlockKind, identifier::Identifier};
use simdnbt::owned::NbtCompound;

pub struct BlockLookup {
    pub in_tag: fn(&Identifier, BlockKind) -> bool,
    pub nbt_matches: fn(BlockPos, &NbtCompound) -> bool,
}

pub static BLOCK_LOOKUP: OnceLock<BlockLookup> = OnceLock::new();

pub fn test(predicate: &AdventureModePredicate, block: BlockState, pos: BlockPos) -> bool {
    predicate.predicates.iter().any(|p| matches(p, block, pos))
}

fn matches(predicate: &BlockPredicate, block: BlockState, pos: BlockPos) -> bool {
    let kind = block.as_block_kind();
    let named = match &predicate.blocks {
        None => true,
        Some(HolderSet::Direct { contents }) => contents.contains(&kind),
        Some(HolderSet::Named { key, .. }) => BLOCK_LOOKUP.get().is_some_and(|l| (l.in_tag)(key, kind)),
    };
    named
        && predicate.properties.as_ref().is_none_or(|matchers| {
            let block = Box::<dyn BlockTrait>::from(block);
            matchers.iter().all(|m| {
                block
                    .get_property(&m.name)
                    .is_some_and(|value| value_matches(value, &m.value_matcher))
            })
        })
        && predicate
            .nbt
            .as_ref()
            .is_none_or(|nbt| BLOCK_LOOKUP.get().is_some_and(|l| (l.nbt_matches)(pos, nbt)))
}

fn value_matches(value: &str, matcher: &BlockStateValueMatcher) -> bool {
    match matcher {
        BlockStateValueMatcher::Exact { value: wanted } => compare(value, wanted) == Some(Ordering::Equal),
        BlockStateValueMatcher::Range { min, max } => {
            min.as_deref()
                .is_none_or(|min| compare(value, min).is_some_and(Ordering::is_ge))
                && max
                    .as_deref()
                    .is_none_or(|max| compare(value, max).is_some_and(Ordering::is_le))
        }
    }
}

fn compare(value: &str, bound: &str) -> Option<Ordering> {
    if value == bound {
        return Some(Ordering::Equal);
    }
    if let (Ok(a), Ok(b)) = (value.parse::<i32>(), bound.parse::<i32>()) {
        return Some(a.cmp(&b));
    }
    match (value.parse::<bool>(), bound.parse::<bool>()) {
        (Ok(a), Ok(b)) => Some(a.cmp(&b)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use azalea_inventory::components::{BlockStatePropertyMatcher, DataComponentMatchers};

    use super::*;

    const AT: BlockPos = BlockPos { x: 0, y: 0, z: 0 };

    fn predicate(blocks: Option<Vec<BlockKind>>, properties: Option<Vec<(&str, BlockStateValueMatcher)>>) -> BlockPredicate {
        BlockPredicate {
            blocks: blocks.map(|contents| HolderSet::Direct { contents }),
            properties: properties.map(|p| {
                p.into_iter()
                    .map(|(name, value_matcher)| BlockStatePropertyMatcher { name: name.into(), value_matcher })
                    .collect()
            }),
            nbt: None,
            components: DataComponentMatchers::default(),
        }
    }

    fn any(predicates: Vec<BlockPredicate>, kind: BlockKind) -> bool {
        test(&AdventureModePredicate { predicates }, BlockState::from(kind), AT)
    }

    #[test]
    fn blocks_match_by_any_predicate() {
        let list = || {
            vec![
                predicate(Some(vec![BlockKind::Dirt]), None),
                predicate(Some(vec![BlockKind::Stone, BlockKind::Sand]), None),
            ]
        };
        assert!(any(list(), BlockKind::Dirt));
        assert!(any(list(), BlockKind::Sand));
        assert!(!any(list(), BlockKind::Cobblestone));
        assert!(!any(vec![], BlockKind::Dirt), "an empty list matches nothing");
        assert!(any(vec![predicate(None, None)], BlockKind::Dirt), "no block set is every block");
    }

    #[test]
    fn a_property_the_block_lacks_does_not_match() {
        let exact = |v: &str| BlockStateValueMatcher::Exact { value: v.into() };
        assert!(any(vec![predicate(None, Some(vec![("age", exact("0"))]))], BlockKind::Wheat));
        assert!(!any(vec![predicate(None, Some(vec![("age", exact("7"))]))], BlockKind::Wheat));
        assert!(!any(vec![predicate(None, Some(vec![("age", exact("0"))]))], BlockKind::Stone));
    }

    #[test]
    fn values_compare_as_their_property_does() {
        let range = |min: Option<&str>, max: Option<&str>| BlockStateValueMatcher::Range {
            min: min.map(Into::into),
            max: max.map(Into::into),
        };
        assert!(value_matches("10", &range(Some("9"), None)));
        assert!(!value_matches("10", &range(Some("2"), Some("9"))));
        assert!(value_matches("true", &range(Some("false"), None)));
        assert!(value_matches("north", &range(None, None)));
        assert!(value_matches("north", &range(Some("north"), Some("north"))));
        assert!(!value_matches("north", &range(Some("up"), None)));
    }
}
