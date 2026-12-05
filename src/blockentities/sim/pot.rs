use std::collections::HashMap;
use std::sync::OnceLock;

use simdnbt::owned::Nbt;

pub const SIDES: usize = 4;

const SHERD_SUFFIX: &str = "_pottery_sherd";

pub const STEMS: [&str; 23] = [
    "angler",
    "archer",
    "arms_up",
    "blade",
    "brewer",
    "burn",
    "danger",
    "explorer",
    "flow",
    "friend",
    "guster",
    "heart",
    "heartbreak",
    "howl",
    "miner",
    "mourner",
    "plenty",
    "prize",
    "scrape",
    "sheaf",
    "shelter",
    "skull",
    "snort",
];

const PATTERN_COMPONENT: &str = "minecraft:provides_pottery_pattern";
const PATTERN_REMOVED: &str = "!minecraft:provides_pottery_pattern";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Decorations {
    assets: [Option<Box<str>>; SIDES],
}

impl Decorations {
    pub fn asset(&self, side: usize) -> &str {
        self.assets[side].as_deref().unwrap_or("")
    }
}

fn default_pattern(item: &str) -> Option<&'static str> {
    let name = item.strip_prefix("minecraft:").unwrap_or(item);
    let stem = name.strip_suffix(SHERD_SUFFIX)?;
    STEMS.iter().find(|known| **known == stem).copied()
}

fn pattern_asset(key: &str) -> Box<str> {
    static ASSETS: OnceLock<HashMap<Box<str>, Box<str>>> = OnceLock::new();
    let key = key.strip_prefix("minecraft:").unwrap_or(key);
    ASSETS
        .get_or_init(|| {
            crate::util::datapack::entries("decorated_pot_pattern")
                .into_iter()
                .filter_map(|(id, json)| {
                    let asset = crate::util::datapack::bare_id(json.get("asset_id")?)?;
                    Some((Box::from(id.as_str()), Box::from(asset)))
                })
                .collect()
        })
        .get(key)
        .cloned()
        .unwrap_or_else(|| format!("{key}_pottery_pattern").into_boxed_str())
}

pub fn decode(tag: &Nbt) -> Decorations {
    let mut decorations = Decorations::default();
    let Some(sherds) = tag.compound("sherds") else {
        return decorations;
    };
    for (asset, side) in decorations
        .assets
        .iter_mut()
        .zip(["back", "left", "right", "front"])
    {
        let (item, patch) = match sherds.string(side) {
            Some(id) => (id.to_str().into_owned(), None),
            None => {
                let Some(template) = sherds.compound(side) else {
                    continue;
                };
                let Some(id) = template.string("id") else {
                    continue;
                };
                (id.to_str().into_owned(), template.compound("components"))
            }
        };
        let patched = patch.and_then(|patch| {
            if patch.contains(PATTERN_REMOVED) {
                return Some(None);
            }
            Some(Some(patch.string(PATTERN_COMPONENT)?.to_str().into_owned()))
        });
        let key = match patched {
            Some(key) => key,
            None => default_pattern(&item).map(str::to_owned),
        };
        *asset = key.as_deref().map(pattern_asset);
    }
    decorations
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WobbleStyle {
    Positive,
    Negative,
}

impl WobbleStyle {
    const fn duration(self) -> u64 {
        match self {
            WobbleStyle::Positive => 7,
            WobbleStyle::Negative => 10,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wobble {
    started_at: u64,
    style: Option<WobbleStyle>,
}

impl Wobble {
    pub fn event(&mut self, action: u8, param: u8, game_time: u64) {
        if action != 1 {
            return;
        }
        self.style = match param {
            0 => Some(WobbleStyle::Positive),
            1 => Some(WobbleStyle::Negative),
            _ => return,
        };
        self.started_at = game_time;
    }

    pub fn progress(&self, game_time: u64, partial: f32) -> Option<f32> {
        let style = self.style?;
        let elapsed = game_time.saturating_sub(self.started_at);
        Some((elapsed as f32 + partial) / style.duration() as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sherds_map_to_their_pattern_stem() {
        assert_eq!(
            default_pattern("minecraft:angler_pottery_sherd"),
            Some("angler")
        );
        assert_eq!(
            default_pattern("minecraft:heartbreak_pottery_sherd"),
            Some("heartbreak")
        );
        assert_eq!(default_pattern("minecraft:brick"), None);
        assert_eq!(default_pattern("minecraft:bogus_pottery_sherd"), None);
    }

    #[test]
    fn a_patched_pattern_wins_over_the_item() {
        use crate::blockentities::sim::test_nbt::{compound, root, string};
        use simdnbt::owned::NbtTag;
        let side = |components: Vec<(&str, NbtTag)>| {
            NbtTag::Compound(compound(vec![
                ("id", string("minecraft:angler_pottery_sherd")),
                ("components", NbtTag::Compound(compound(components))),
            ]))
        };
        let decorations = decode(&root(vec![(
            "sherds",
            NbtTag::Compound(compound(vec![
                (
                    "back",
                    side(vec![(PATTERN_COMPONENT, string("minecraft:skull"))]),
                ),
                (
                    "left",
                    side(vec![(PATTERN_REMOVED, NbtTag::Compound(compound(vec![])))]),
                ),
                ("right", string("minecraft:brick")),
                ("front", side(vec![])),
            ])),
        )]));
        assert_eq!(decorations.asset(0), "skull_pottery_pattern");
        assert_eq!(decorations.asset(1), "");
        assert_eq!(decorations.asset(2), "");
        assert_eq!(decorations.asset(3), "angler_pottery_pattern");
    }

    #[test]
    fn wobble_progress_uses_the_event_duration() {
        let mut wobble = Wobble::default();
        assert_eq!(wobble.progress(100, 0.0), None);
        wobble.event(1, 1, 100);
        assert_eq!(wobble.progress(105, 0.0), Some(0.5));
        wobble.event(1, 0, 200);
        assert_eq!(wobble.progress(203, 0.5), Some(0.5));
        wobble.event(1, 9, 300);
        assert_eq!(wobble.progress(203, 0.5), Some(0.5));
    }
}
