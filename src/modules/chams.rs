use super::registry::{Id, chams as setting, options};
use super::store;

options! {
    pub enum Tint {
        Accent = "Accent",
        Red = "Red",
        Green = "Green",
        Blue = "Blue",
        Yellow = "Yellow",
        White = "White",
    }
}

impl Tint {
    /// 0xRRGGBB
    pub fn rgb(self) -> u32 {
        match self {
            Tint::Accent => super::array_list::accent().0 & 0x00FF_FFFF,
            Tint::Red => 0xFF5555,
            Tint::Green => 0x55FF55,
            Tint::Blue => 0x5555FF,
            Tint::Yellow => 0xFFFF55,
            Tint::White => 0xFFFFFF,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub argb: u32,
    pub fill: f32,
    pub outline: bool,
}

pub fn config() -> Option<Config> {
    let s = store();
    if !s.enabled(Id::Chams) {
        return None;
    }
    Some(Config {
        argb: 0xFF00_0000 | s.choice(setting::COLOR).rgb(),
        fill: (s.num(setting::FILL) / 100.0).clamp(0.0, 1.0),
        outline: s.flag(setting::OUTLINE),
    })
}
