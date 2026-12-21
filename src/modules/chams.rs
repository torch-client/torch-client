use super::registry::{Id, options};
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

pub fn enabled() -> bool {
    store().enabled(Id::Chams)
}
