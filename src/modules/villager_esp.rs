#![cfg_attr(not(feature = "click_gui"), allow(dead_code))]

use super::registry::{Id, villager_esp as setting};
use super::store;

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub rgb: u32,
    pub alpha: u8,
    pub lines: bool,
    pub tracers: bool,
    pub traders: bool,
    pub zombies: bool,
}

pub fn config() -> Option<Config> {
    let s = store();
    if !s.enabled(Id::VillagerEsp) {
        return None;
    }
    let (alpha, lines, _) = super::esp::table::look(s.choice(setting::SHAPE), s.num(setting::FILL));
    Some(Config {
        rgb: s.choice(setting::COLOR).rgb(),
        alpha,
        lines,
        tracers: s.flag(setting::TRACERS),
        traders: s.flag(setting::TRADERS),
        zombies: s.flag(setting::ZOMBIES),
    })
}
