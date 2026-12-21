#![cfg_attr(not(feature = "click_gui"), allow(dead_code))]

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::registry::{Category, Id, MODULES, ModuleIx, array_list as setting, options};
use super::{hidden, store};
use crate::gui::Snapshot;
use crate::gui::painter::Painter;

options! {
    pub enum ListSort {
        Length = "Length",
        Alphabetical = "Alphabetical",
    }
}

pub const HUD_W: f32 = 110.0;
pub const HUD_H: f32 = 160.0;

const ROW_H: f32 = 10.0;
const PAD: f32 = 3.0;
const BAR_W: f32 = 2.0;
const PLATE: u32 = 0x6E00_0000;

static ACCENT: AtomicU32 = AtomicU32::new(0xFF2F_B386);
static ACCENT_HI: AtomicU32 = AtomicU32::new(0xFF5C_D6A8);

/// The click GUI's accent, handed over each frame by the HUD.
pub fn set_accent(base: u32, hi: u32) {
    ACCENT.store(base, Relaxed);
    ACCENT_HI.store(hi, Relaxed);
}

pub fn accent() -> (u32, u32) {
    (ACCENT.load(Relaxed), ACCENT_HI.load(Relaxed))
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        (x + (y - x) * t).round() as u32 & 0xFF
    };
    ch(16) << 16 | ch(8) << 8 | ch(0)
}

pub fn draw(p: &mut Painter, _snap: &Snapshot) {
    let s = store();
    let me = ModuleIx::from(Id::ArrayList);
    let lower = s.flag(setting::LOWERCASE);
    let skip_render = s.flag(setting::HIDE_RENDER);

    let mut rows: Vec<(String, f32)> = Vec::new();
    for m in MODULES.iter().filter(|m| m.built) {
        if m.id == me || !s.enabled(m.id) || hidden::hidden(m.id) {
            continue;
        }
        if skip_render && matches!(m.category, Category::Render) {
            continue;
        }
        let label = if lower {
            m.label().to_lowercase()
        } else {
            m.label().to_string()
        };
        let width = p.atlas.font.width_str(&label);
        rows.push((label, width));
    }
    match s.choice(setting::SORT) {
        ListSort::Length => rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0))),
        ListSort::Alphabetical => rows.sort_by(|a, b| a.0.cmp(&b.0)),
    }

    let background = s.flag(setting::BACKGROUND);
    let bar = s.flag(setting::BAR);
    let (base, hi) = accent();
    let last = rows.len().saturating_sub(1).max(1) as f32;
    let mut y = 0.0;
    for (i, (label, width)) in rows.iter().enumerate() {
        let tint = mix(base & 0x00FF_FFFF, hi & 0x00FF_FFFF, i as f32 / last);
        let plate = width + PAD * 2.0 + if bar { BAR_W } else { 0.0 };
        let x = HUD_W - plate;
        if background {
            p.fill(x, y, plate, ROW_H, PLATE);
        }
        if bar {
            p.fill(HUD_W - BAR_W, y, BAR_W, ROW_H, 0xFF00_0000 | tint);
        }
        p.text_plain(label, x + PAD, y + 1.0, tint, true);
        y += ROW_H;
    }
}
