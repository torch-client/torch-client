use crate::gui::painter::Painter;
use crate::lang::Key;
use crate::util::mth::rgb_to_linear;

pub struct Accent {
    pub name: Key,
    pub base: u32,
    pub hi: u32,
}

pub static ACCENTS: &[Accent] = &[
    Accent {
        name: Key::of("clickgui.accent.emerald"),
        base: 0x2F_A8_78,
        hi: 0x38_BE_8B,
    },
    Accent {
        name: Key::of("clickgui.accent.sky"),
        base: 0x3B_8F_E0,
        hi: 0x4F_A3_F2,
    },
    Accent {
        name: Key::of("clickgui.accent.amber"),
        base: 0xD9_A2_38,
        hi: 0xF2_BA_52,
    },
    Accent {
        name: Key::of("clickgui.accent.rose"),
        base: 0xDB_57_75,
        hi: 0xF2_70_8C,
    },
    Accent {
        name: Key::of("clickgui.accent.violet"),
        base: 0x86_5C_EF,
        hi: 0x9E_74_F5,
    },
    Accent {
        name: Key::of("clickgui.accent.steel"),
        base: 0x62_72_8C,
        hi: 0x7A_8A_A3,
    },
];

pub struct Surface {
    pub name: Key,
    pub base: u32,
    pub light: bool,
}

pub static SURFACES: &[Surface] = &[
    Surface {
        name: Key::of("clickgui.surface.ink"),
        base: 0x0E_0E_0E,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.graphite"),
        base: 0x17_19_1C,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.midnight"),
        base: 0x0D_13_20,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.moss"),
        base: 0x11_18_15,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.plum"),
        base: 0x17_10_1B,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.ash"),
        base: 0x21_21_23,
        light: false,
    },
    Surface {
        name: Key::of("clickgui.surface.paper"),
        base: 0xEC_E7_DF,
        light: true,
    },
    Surface {
        name: Key::of("clickgui.surface.mist"),
        base: 0xDF_E4_EA,
        light: true,
    },
];

pub const fn lighten(rgb: u32, amount: u32) -> u32 {
    let mut out = 0;
    let mut shift = 0;
    while shift <= 16 {
        let c = (rgb >> shift) & 0xFF;
        let c = if c + amount > 0xFF { 0xFF } else { c + amount };
        out |= c << shift;
        shift += 8;
    }
    out
}

pub const fn darken(rgb: u32, amount: u32) -> u32 {
    let mut out = 0;
    let mut shift = 0;
    while shift <= 16 {
        let c = (rgb >> shift) & 0xFF;
        let c = if c < amount { 0 } else { c - amount };
        out |= c << shift;
        shift += 8;
    }
    out
}

pub const ROW: u32 = 0x00_00_00_00;
pub const ROW_HOVER: u32 = 0x22_FF_FF_FF;
pub const TRACK: u32 = 0xFF_33_33_33;
pub const KNOB: u32 = 0xFF_F2_F2_F2;

pub const TEXT_TITLE: u32 = 0xFF_FF_FF;
pub const TEXT: u32 = 0xC0_C0_C0;
pub const TEXT_DIM: u32 = 0x77_77_77;
pub const TEXT_TITLE_L: u32 = 0x14_14_16;
pub const TEXT_L: u32 = 0x36_36_3A;
pub const TEXT_DIM_L: u32 = 0x86_86_8C;
pub const TEXT_CLASH: u32 = 0xC0_A8_78;
pub const TEXT_CLASH_L: u32 = 0x7A_5C_24;

pub const ROW_HOVER_L: u32 = 0x1F_00_00_00;
pub const TRACK_L: u32 = 0xFF_C4_C0_B8;
pub const TEXT_ON: u32 = 0xF2_FF_F8;
const TEXT_ON_BRIGHT: u32 = TEXT_TITLE_L;

const LIGHT_ABOVE: f32 = 0.179;
const DARK_INK_ABOVE: f32 = 0.45;
const ACCENT_STEP: u32 = 0x18;

fn luminance(rgb: u32) -> f32 {
    let [r, g, b, _] = rgb_to_linear(rgb);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Accent,
    Surface,
    AccentHi,
    TextTitle,
    Text,
    TextDim,
    TextClash,
    TextOn,
    Header,
    Nest,
    NestHi,
    Raised,
    RowHover,
    Track,
    Knob,
}

const SLOT_COUNT: usize = Slot::Knob as usize + 1;

pub struct SlotDef {
    pub slot: Slot,
    pub id: &'static str,
    pub name: Key,
}

const fn slot(slot: Slot, id: &'static str, name: Key) -> SlotDef {
    SlotDef { slot, id, name }
}

pub static SLOTS: [SlotDef; SLOT_COUNT] = [
    slot(Slot::Accent, "accent", Key::of("clickgui.config.accent")),
    slot(Slot::Surface, "surface", Key::of("clickgui.config.surface")),
    slot(
        Slot::AccentHi,
        "accent_hover",
        Key::of("clickgui.color.accent_hover"),
    ),
    slot(
        Slot::TextTitle,
        "title_text",
        Key::of("clickgui.color.title_text"),
    ),
    slot(Slot::Text, "text", Key::of("clickgui.color.text")),
    slot(
        Slot::TextDim,
        "dim_text",
        Key::of("clickgui.color.dim_text"),
    ),
    slot(
        Slot::TextClash,
        "clash_text",
        Key::of("clickgui.color.clash_text"),
    ),
    slot(
        Slot::TextOn,
        "text_on_accent",
        Key::of("clickgui.color.text_on_accent"),
    ),
    slot(Slot::Header, "header", Key::of("clickgui.color.header")),
    slot(Slot::Nest, "nested", Key::of("clickgui.color.nested")),
    slot(
        Slot::NestHi,
        "nested_hover",
        Key::of("clickgui.color.nested_hover"),
    ),
    slot(Slot::Raised, "raised", Key::of("clickgui.color.raised")),
    slot(
        Slot::RowHover,
        "row_hover",
        Key::of("clickgui.color.row_hover"),
    ),
    slot(Slot::Track, "track", Key::of("clickgui.color.track")),
    slot(Slot::Knob, "knob", Key::of("clickgui.color.knob")),
];

impl Slot {
    pub fn def(self) -> &'static SlotDef {
        &SLOTS[self as usize]
    }

    pub fn derived(self) -> bool {
        !matches!(self, Slot::Accent | Slot::Surface)
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Custom([Option<[u8; 3]>; SLOT_COUNT]);

impl Custom {
    pub fn get(&self, slot: Slot) -> Option<u32> {
        self.0[slot as usize].map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]))
    }

    pub fn set(&mut self, slot: Slot, rgb: Option<u32>) {
        self.0[slot as usize] = rgb.map(|c| {
            let [_, r, g, b] = c.to_be_bytes();
            [r, g, b]
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub accent: u32,
    pub accent_hi: u32,
    pub surface: u32,
    pub light: bool,
    pub panel: u32,
    pub raised: u32,
    pub solid: u32,
    pub header: u32,
    pub nest: u32,
    pub nest_hi: u32,
    pub text: u32,
    pub text_title: u32,
    pub text_dim: u32,
    pub text_clash: u32,
    pub text_on: u32,
    pub row_hover: u32,
    pub track: u32,
    pub knob: u32,
}

impl Palette {
    pub fn resolve(accent: u8, surface: u8, opacity: f32, custom: &Custom) -> Palette {
        const OPAQUE: u32 = 0xFF00_0000;
        let or = |slot: Slot, derived: u32| custom.get(slot).unwrap_or(derived);

        let (accent, accent_hi, text_on) = match custom.get(Slot::Accent) {
            Some(rgb) => {
                let ink = if luminance(rgb) > DARK_INK_ABOVE {
                    TEXT_ON_BRIGHT
                } else {
                    TEXT_ON
                };
                (rgb, lighten(rgb, ACCENT_STEP), ink)
            }
            None => {
                let a = &ACCENTS[accent as usize % ACCENTS.len()];
                (a.base, a.hi, TEXT_ON)
            }
        };
        let (surface, light) = match custom.get(Slot::Surface) {
            Some(rgb) => (rgb, luminance(rgb) > LIGHT_ABOVE),
            None => {
                let s = &SURFACES[surface as usize % SURFACES.len()];
                (s.base, s.light)
            }
        };
        let shade = |slot: Slot, amount: u32| {
            let derived = if light {
                darken(surface, amount)
            } else {
                lighten(surface, amount)
            };
            OPAQUE | or(slot, derived)
        };
        let pick = |dark: u32, pale: u32| if light { pale } else { dark };
        let hover = pick(ROW_HOVER, ROW_HOVER_L);

        Palette {
            accent: OPAQUE | accent,
            accent_hi: OPAQUE | or(Slot::AccentHi, accent_hi),
            surface,
            light,
            panel: (((opacity.clamp(0.0, 1.0) * 255.0) as u32) << 24) | surface,
            raised: shade(Slot::Raised, 0x06),
            solid: OPAQUE | surface,
            header: shade(Slot::Header, 0x0E),
            nest: shade(Slot::Nest, 0x07),
            nest_hi: shade(Slot::NestHi, 0x18),
            text: or(Slot::Text, pick(TEXT, TEXT_L)),
            text_title: or(Slot::TextTitle, pick(TEXT_TITLE, TEXT_TITLE_L)),
            text_dim: or(Slot::TextDim, pick(TEXT_DIM, TEXT_DIM_L)),
            text_clash: or(Slot::TextClash, pick(TEXT_CLASH, TEXT_CLASH_L)),
            text_on: or(Slot::TextOn, text_on),
            row_hover: custom
                .get(Slot::RowHover)
                .map_or(hover, |rgb| (hover & OPAQUE) | rgb),
            track: OPAQUE | or(Slot::Track, pick(TRACK, TRACK_L)),
            knob: OPAQUE | or(Slot::Knob, KNOB),
        }
    }

    pub fn rgb(&self, slot: Slot) -> u32 {
        let color = match slot {
            Slot::Accent => self.accent,
            Slot::Surface => self.surface,
            Slot::AccentHi => self.accent_hi,
            Slot::TextTitle => self.text_title,
            Slot::Text => self.text,
            Slot::TextDim => self.text_dim,
            Slot::TextClash => self.text_clash,
            Slot::TextOn => self.text_on,
            Slot::Header => self.header,
            Slot::Nest => self.nest,
            Slot::NestHi => self.nest_hi,
            Slot::Raised => self.raised,
            Slot::RowHover => self.row_hover,
            Slot::Track => self.track,
            Slot::Knob => self.knob,
        };
        color & 0x00FF_FFFF
    }
}

const fn opaque(rgb: u32) -> u32 {
    0xFF00_0000 | rgb
}

pub fn chevron(p: &mut Painter, x: f32, y: f32, w: f32, down: bool, rgb: u32) {
    let argb = opaque(rgb);
    let rows = 3.0_f32;
    let step = w * 0.5 / rows;
    for i in 0..rows as u32 {
        let i = i as f32;
        let row = if down { i } else { rows - 1.0 - i };
        p.fill(x + i * step, y + row, w - 2.0 * i * step, 1.0, argb);
    }
}

pub fn revert(p: &mut Painter, x: f32, y: f32, rgb: u32) {
    let argb = opaque(rgb);
    p.fill(x, y, 1.0, 7.0, argb);
    for i in 0..4 {
        let i = i as f32;
        p.fill(x + 2.0 + i, y + 3.0 - i, 1.0, 1.0 + 2.0 * i, argb);
    }
}

#[cfg(feature = "module_panel")]
pub fn star(p: &mut Painter, x: f32, y: f32, filled: bool, rgb: u32) {
    let argb = opaque(rgb);
    const FILLED: [&[u8; 9]; 8] = [
        b"....#....",
        b"...###...",
        b"#########",
        b".#######.",
        b"..#####..",
        b"..#####..",
        b".###.###.",
        b".##...##.",
    ];
    const EDGE: [&[u8; 9]; 8] = [
        b"....#....",
        b"...#.#...",
        b"###...###",
        b".#.....#.",
        b"..#...#..",
        b"..#.#.#..",
        b".#.#.#.#.",
        b".##...##.",
    ];
    let rows = if filled { &FILLED } else { &EDGE };
    for (r, row) in rows.iter().enumerate() {
        let mut c = 0;
        while c < row.len() {
            if row[c] != b'#' {
                c += 1;
                continue;
            }
            let start = c;
            while c < row.len() && row[c] == b'#' {
                c += 1;
            }
            p.fill(
                x + start as f32,
                y + r as f32,
                (c - start) as f32,
                1.0,
                argb,
            );
        }
    }
}

#[cfg(feature = "module_panel")]
pub fn cross(p: &mut Painter, x: f32, y: f32, rgb: u32) {
    let argb = opaque(rgb);
    for i in 0..6 {
        let i = i as f32;
        p.fill(x + i, y + i, 2.0, 1.0, argb);
        p.fill(x + 5.0 - i, y + i, 2.0, 1.0, argb);
    }
}
