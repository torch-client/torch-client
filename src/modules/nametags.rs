use super::registry::{Id, nametags as setting, options};
use super::store;

pub use super::extra_hud::Durability;

options! {
    pub enum Sizing {
        Readable = "Readable",
        Perspective = "Perspective",
        Constant = "Constant",
    }
}

options! {
    pub enum Health {
        Off = "Off",
        Number = "Number",
        Bar = "Bar",
        Both = "Both",
    }
}

impl Health {
    pub fn number(self) -> bool {
        matches!(self, Health::Number | Health::Both)
    }

    pub fn bar(self) -> bool {
        matches!(self, Health::Bar | Health::Both)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub scale: f32,
    pub sizing: Sizing,
    pub health: Health,
    pub gamemode: bool,
    pub distance: bool,
    pub max_tags: Option<usize>,
    pub armor: bool,
    pub held: bool,
    pub durability: Durability,
    pub enchants: bool,
    pub items: bool,
    pub item_count: bool,
    pub item_distance: bool,
}

pub fn config() -> Option<Config> {
    let s = store();
    if !s.enabled(Id::Nametags) {
        return None;
    }
    Some(Config {
        scale: s.num(setting::SCALE),
        sizing: s.choice(setting::SIZING),
        health: s.choice(setting::HEALTH),
        gamemode: s.flag(setting::GAMEMODE),
        distance: s.flag(setting::DISTANCE),
        max_tags: s
            .flag(setting::CULL)
            .then(|| s.num(setting::MAX_TAGS) as usize),
        armor: s.flag(setting::ARMOR),
        held: s.flag(setting::HELD),
        durability: s.choice(setting::DURABILITY),
        enchants: s.flag(setting::ENCHANTS),
        items: s.flag(setting::ITEMS),
        item_count: s.flag(setting::ITEM_COUNT),
        item_distance: s.flag(setting::ITEM_DISTANCE),
    })
}

#[cfg(all(test, feature = "click_gui"))]
mod tests {
    use super::*;

    #[test]
    fn config_follows_the_registry() {
        let s = store();
        assert!(!s.enabled(Id::Nametags));
        assert!(config().is_none());

        s.set_enabled(Id::Nametags, true);
        let cfg = config().expect("on");
        assert_eq!(cfg.sizing, Sizing::Readable);
        assert!((cfg.scale - 1.6).abs() < 1e-6);
        assert_eq!(cfg.health, Health::Number);
        assert!(cfg.health.number() && !cfg.health.bar());
        assert!(cfg.gamemode && cfg.distance);
        assert_eq!(cfg.max_tags, None);
        assert!(cfg.armor && cfg.held && cfg.enchants);
        assert!(!cfg.items && cfg.item_count && !cfg.item_distance);
        assert_eq!(cfg.durability, Durability::Percent);
        s.set_enabled(Id::Nametags, false);
    }
}
