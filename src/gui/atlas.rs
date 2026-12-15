use bevy::platform::collections::HashMap;
use std::path::Path;

use image::RgbaImage;

use crate::items::dispatch::ModelTree;
use crate::items::icons::{ItemIcons, PACK_WIDTH, bake_item_icons};
use crate::text::{Font, UNIHEX_LAYER_SIDE};

pub const SERVER_ICON_PX: u32 = 64;

pub const SERVER_ICON_SLOTS: usize = 20;

pub const PACK_ICON_SLOTS: usize = 12;

pub const ICON_SLOTS: usize = SERVER_ICON_SLOTS + PACK_ICON_SLOTS;

const SERVER_ICON_COLUMNS: usize = 8;

pub const BANNER_ICON_PX: u32 = crate::items::icons::MODEL_ICON;

pub const BANNER_ICON_SLOTS: usize = 8;

const BANNER_ICON_COLUMNS: usize = 4;

pub const PLAYER_FACE_SLOTS: usize = 80;

const PLAYER_FACE_COLUMNS: usize = 10;

const PLAYER_FACE_W: u32 = SKIN_HEAD_SIZE * 2;
const PLAYER_FACE_H: u32 = SKIN_HEAD_SIZE;

#[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
pub const TOUCH_ART_W: u32 = 384;
#[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
pub const TOUCH_ART_H: u32 = 168;

pub(crate) const SKIN_HEAD_U: u32 = 8;
pub(crate) const SKIN_HEAD_V: u32 = 8;
pub(crate) const SKIN_HAT_U: u32 = 40;
pub(crate) const SKIN_HEAD_SIZE: u32 = 8;

#[derive(Clone, Copy, Debug)]
struct ReservedGrid {
    origin: (u32, u32),
    cell_w: u32,
    cell_h: u32,
    columns: usize,
    slots: usize,
}

impl ReservedGrid {
    const fn new(cell_w: u32, cell_h: u32, columns: usize, slots: usize) -> ReservedGrid {
        ReservedGrid {
            origin: (0, 0),
            cell_w,
            cell_h,
            columns,
            slots,
        }
    }

    fn at(self, origin: (u32, u32)) -> ReservedGrid {
        ReservedGrid { origin, ..self }
    }

    fn blank(&self) -> RgbaImage {
        let rows = self.slots.div_ceil(self.columns) as u32;
        RgbaImage::new(self.columns as u32 * self.cell_w, rows * self.cell_h)
    }

    fn cell(&self, slot: usize) -> Option<(u32, u32)> {
        if slot >= self.slots {
            return None;
        }
        Some((
            self.origin.0 + (slot % self.columns) as u32 * self.cell_w,
            self.origin.1 + (slot / self.columns) as u32 * self.cell_h,
        ))
    }
}

const SERVER_ICON_GRID: ReservedGrid = ReservedGrid::new(
    SERVER_ICON_PX,
    SERVER_ICON_PX,
    SERVER_ICON_COLUMNS,
    ICON_SLOTS + PUPPET_SLOTS,
);

pub const PUPPET_SKIN_SLOT: usize = ICON_SLOTS;
pub const PUPPET_ARMOR_SLOT: usize = ICON_SLOTS + 1;
pub const PUPPET_STAND_SLOT: usize = ICON_SLOTS + 5;
pub const PUPPET_STAND_ARMOR_SLOT: usize = ICON_SLOTS + 6;
pub const PUPPET_SLOTS: usize = 7;

const BANNER_ICON_GRID: ReservedGrid = ReservedGrid::new(
    BANNER_ICON_PX,
    BANNER_ICON_PX,
    BANNER_ICON_COLUMNS,
    BANNER_ICON_SLOTS,
);
const PLAYER_FACE_GRID: ReservedGrid = ReservedGrid::new(
    PLAYER_FACE_W,
    PLAYER_FACE_H,
    PLAYER_FACE_COLUMNS,
    PLAYER_FACE_SLOTS,
);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Copy, Debug)]
pub enum Scaling {
    Stretch,
    Tile {
        w: u32,
        h: u32,
    },
    NineSlice {
        w: u32,
        h: u32,
        border: [u32; 4],
        stretch_inner: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    pub region: Region,
    pub scaling: Scaling,
}

pub struct AtlasPixels {
    pub rgba: RgbaImage,
    pub unihex: Vec<u8>,
    pub icon_pages: RgbaImage,
}

pub struct GuiAtlas {
    width: u32,
    height: u32,
    pixels: std::sync::Mutex<Option<AtlasPixels>>,
    sprites: HashMap<String, Sprite>,
    sheets: HashMap<String, Region>,
    items: HashMap<String, Vec<(u32, Region, bool)>>,
    icon_page_h: u32,
    item_trees: std::collections::HashMap<String, ModelTree>,
    font_origin: (u32, u32),
    server_icons: ReservedGrid,
    banner_icons: ReservedGrid,
    player_faces: ReservedGrid,
    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    touch_art: Option<Region>,
    pub white: Region,
    pub font: Font,
}

impl GuiAtlas {
    pub fn sprite(&self, name: &str) -> Option<&Sprite> {
        self.sprites.get(name)
    }

    pub fn sheet(&self, name: &str) -> Option<Region> {
        self.sheets.get(name).copied()
    }

    pub fn item_for_size(&self, id: &str, target_px: f32) -> Option<Region> {
        self.item_tier(id, target_px, false).map(|(r, _)| r)
    }

    pub fn item_tier(&self, id: &str, target_px: f32, paged: bool) -> Option<(Region, bool)> {
        let mut last = None;
        for &(size, r, in_pages) in self
            .items
            .get(id)?
            .iter()
            .filter(|(.., in_pages)| paged || !in_pages)
        {
            if size as f32 + 0.5 >= target_px {
                return Some((r, in_pages));
            }
            last = Some((r, in_pages));
        }
        last
    }

    pub fn item_tree(&self, id: &str) -> Option<&ModelTree> {
        self.item_trees.get(id)
    }

    pub fn banner_icon(&self, slot: usize) -> Option<Region> {
        let (x, y) = self.banner_icons.cell(slot)?;
        Some(Region {
            x,
            y,
            w: BANNER_ICON_PX,
            h: BANNER_ICON_PX,
        })
    }

    pub fn server_icon(&self, slot: usize) -> Option<Region> {
        let (x, y) = self.server_icons.cell(slot)?;
        Some(Region {
            x,
            y,
            w: SERVER_ICON_PX,
            h: SERVER_ICON_PX,
        })
    }

    #[cfg(feature = "skins")]
    pub fn player_face(&self, slot: usize) -> Option<(Region, Region)> {
        let (x, y) = self.player_faces.cell(slot)?;
        let cell = |x| Region {
            x,
            y,
            w: SKIN_HEAD_SIZE,
            h: SKIN_HEAD_SIZE,
        };
        Some((cell(x), cell(x + SKIN_HEAD_SIZE)))
    }

    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    pub fn touch_art(&self) -> Option<Region> {
        self.touch_art
    }

    pub fn glyph_region(&self, rect: [u32; 4]) -> Region {
        Region {
            x: self.font_origin.0 + rect[0],
            y: self.font_origin.1 + rect[1],
            w: rect[2],
            h: rect[3],
        }
    }

    pub fn boot() -> GuiAtlas {
        let (font, font_pixels) = Font::builtin();
        let page = &font_pixels.pages;
        let (w, h) = (page.width(), page.height());
        let mut image = RgbaImage::new(w.max(1), h + 1);
        for y in 0..h {
            for x in 0..w {
                image.put_pixel(x, y, *page.get_pixel(x, y));
            }
        }
        image.put_pixel(0, h, image::Rgba([255, 255, 255, 255]));

        GuiAtlas {
            width: image.width(),
            height: image.height(),
            pixels: std::sync::Mutex::new(Some(AtlasPixels {
                rgba: image,
                unihex: font_pixels.unihex,
                icon_pages: RgbaImage::new(0, 0),
            })),
            sprites: HashMap::new(),
            sheets: HashMap::new(),
            items: HashMap::new(),
            icon_page_h: 0,
            item_trees: std::collections::HashMap::new(),
            font_origin: (0, 0),
            server_icons: SERVER_ICON_GRID,
            banner_icons: BANNER_ICON_GRID,
            player_faces: PLAYER_FACE_GRID,
            #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
            touch_art: None,
            white: Region {
                x: 0,
                y: h,
                w: 1,
                h: 1,
            },
            font,
        }
    }

    pub fn uv(&self, px: f32, py: f32) -> [f32; 2] {
        [px / self.width as f32, py / self.height as f32]
    }

    pub fn glint_uv(&self) -> Option<[f32; 4]> {
        let r = self.sprite(GLINT_SPRITE)?.region;
        let [u0, v0] = self.uv(r.x as f32, r.y as f32);
        let [du, dv] = self.uv(r.w as f32, r.h as f32);
        Some([u0, v0, du, dv])
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    #[cfg_attr(
        not(target_arch = "wasm32"),
        allow(dead_code, reason = "the pages are uploaded on the web only")
    )]
    pub fn icon_page_h(&self) -> u32 {
        self.icon_page_h
    }

    pub fn take_pixels(&self) -> Option<AtlasPixels> {
        self.pixels
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub fn unihex_uvs(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> ([f32; 2], [f32; 2]) {
        let side = UNIHEX_LAYER_SIDE as f32;
        layer_uvs(
            crate::gui::draw::UNIHEX_UV_BIAS,
            side,
            side,
            [u0, v0, u1, v1],
        )
    }

    pub fn icon_page_uvs(&self, u0: f32, v0: f32, u1: f32, v1: f32) -> ([f32; 2], [f32; 2]) {
        let page_h = self.icon_page_h.max(1) as f32;
        let ([a0, b0], [a1, b1]) = layer_uvs(
            crate::gui::draw::ICON_UV_BIAS,
            PACK_WIDTH as f32,
            page_h,
            [u0, v0, u1, v1],
        );
        ([-a0, b0], [-a1, b1])
    }
}

fn layer_uvs(
    bias: f32,
    side: f32,
    layer_h: f32,
    [u0, v0, u1, v1]: [f32; 4],
) -> ([f32; 2], [f32; 2]) {
    use crate::gui::draw::{UNIHEX_U_INSET, UNIHEX_U_SPAN};
    let layer = ((v0 + v1) * 0.5 / layer_h).floor();
    let u = |px: f32| bias + layer + UNIHEX_U_INSET + px / side * UNIHEX_U_SPAN;
    let v = |py: f32| (py - layer * layer_h) / layer_h;
    ([u(u0), v(v0)], [u(u1), v(v1)])
}

struct Sheet {
    key: &'static str,
    w: u32,
    h: u32,
}

const SHEETS: &[Sheet] = &[
    Sheet {
        key: "container/generic_54",
        w: 176,
        h: 222,
    },
    Sheet {
        key: "container/inventory",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/crafting_table",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/furnace",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/blast_furnace",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/smoker",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/creative_inventory/tab_items",
        w: 195,
        h: 136,
    },
    Sheet {
        key: "container/creative_inventory/tab_item_search",
        w: 195,
        h: 136,
    },
    Sheet {
        key: "container/creative_inventory/tab_inventory",
        w: 195,
        h: 136,
    },
    Sheet {
        key: "container/enchanting_table",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/grindstone",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/loom",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/stonecutter",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/cartography_table",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/smithing",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/anvil",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/brewing_stand",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/hopper",
        w: 176,
        h: 133,
    },
    Sheet {
        key: "container/shulker_box",
        w: 176,
        h: 167,
    },
    Sheet {
        key: "container/dispenser",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/crafter",
        w: 176,
        h: 166,
    },
    Sheet {
        key: "container/beacon",
        w: 230,
        h: 219,
    },
    Sheet {
        key: "container/villager",
        w: 276,
        h: 166,
    },
    Sheet {
        key: crate::gui::gamemode_switcher::SHEET,
        w: 125,
        h: 75,
    },
    Sheet {
        key: "book",
        w: 192,
        h: 192,
    },
    Sheet {
        key: "recipe_book",
        w: 148,
        h: 167,
    },
    Sheet {
        key: "advancements/window",
        w: 252,
        h: 140,
    },
    Sheet {
        key: "advancements/backgrounds/stone",
        w: 16,
        h: 16,
    },
    Sheet {
        key: "advancements/backgrounds/nether",
        w: 16,
        h: 16,
    },
    Sheet {
        key: "advancements/backgrounds/end",
        w: 16,
        h: 16,
    },
    Sheet {
        key: "advancements/backgrounds/adventure",
        w: 16,
        h: 16,
    },
    Sheet {
        key: "advancements/backgrounds/husbandry",
        w: 16,
        h: 16,
    },
];

pub const MISSING_TEXTURE: &str = "missingno";

fn missing_texture() -> image::RgbaImage {
    image::RgbaImage::from_fn(16, 16, |x, y| {
        if (y < 8) ^ (x < 8) {
            image::Rgba([0xF8, 0x00, 0xF8, 0xFF])
        } else {
            image::Rgba([0x00, 0x00, 0x00, 0xFF])
        }
    })
}

struct Extra {
    key: &'static str,
    path: &'static str,
    alt_path: Option<&'static str>,
    size: (u32, u32),
    crop_h: Option<u32>,
    nearest: bool,
    scaling: Scaling,
}

pub const GLINT_SPRITE: &str = "enchanted_glint";

const EXTRAS: &[Extra] = &[
    Extra {
        key: "menu_background",
        path: "gui/menu_background.png",
        alt_path: None,
        size: (32, 32),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Tile { w: 32, h: 32 },
    },
    Extra {
        key: "menu_list_background",
        path: "gui/menu_list_background.png",
        alt_path: None,
        size: (32, 32),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Tile { w: 32, h: 32 },
    },
    Extra {
        key: "header_separator",
        path: "gui/header_separator.png",
        alt_path: None,
        size: (32, 2),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Tile { w: 32, h: 2 },
    },
    Extra {
        key: "footer_separator",
        path: "gui/footer_separator.png",
        alt_path: None,
        size: (32, 2),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Tile { w: 32, h: 2 },
    },
    Extra {
        key: "title/minecraft",
        path: "gui/title/minecraft.png",
        alt_path: None,
        size: (256, 64),
        crop_h: Some(44),
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "title/edition",
        path: "gui/title/edition.png",
        alt_path: None,
        size: (128, 16),
        crop_h: Some(14),
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "unknown_server",
        path: "misc/unknown_server.png",
        alt_path: None,
        size: (32, 32),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "powder_snow_outline",
        path: "misc/powder_snow_outline.png",
        alt_path: None,
        size: (256, 256),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "vignette",
        path: "misc/vignette.png",
        alt_path: None,
        size: (256, 256),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "nausea_overlay",
        path: "misc/nausea.png",
        alt_path: None,
        size: (256, 256),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "underwater",
        path: "misc/underwater.png",
        alt_path: None,
        size: (16, 16),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "pumpkin_blur",
        path: "misc/pumpkinblur.png",
        alt_path: None,
        size: (256, 256),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "spyglass_scope",
        path: "misc/spyglass_scope.png",
        alt_path: None,
        size: (256, 256),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: GLINT_SPRITE,
        path: "misc/enchanted_glint_item.png",
        alt_path: None,
        size: (128, 128),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "fire_overlay",
        path: "block/fire_1.png",
        alt_path: None,
        size: (16, 512),
        crop_h: Some(16),
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "portal_overlay",
        path: "block/nether_portal.png",
        alt_path: None,
        size: (16, 512),
        crop_h: None,
        nearest: true,
        scaling: Scaling::Stretch,
    },
    Extra {
        key: "pack_icon",
        path: "gui/pack.png",
        alt_path: Some("../../../pack.png"),
        size: (32, 32),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
    #[cfg(resource_packs)]
    Extra {
        key: "unknown_pack",
        path: "misc/unknown_pack.png",
        alt_path: None,
        size: (32, 32),
        crop_h: None,
        nearest: false,
        scaling: Scaling::Stretch,
    },
];

fn bake_banner_layers(assets: &Path) -> Vec<Entry> {
    const FACE: (u32, u32, u32, u32) = (1, 1, 20, 40);
    const SWATCH: (u32, u32) = (5, 10);

    let dir = assets.join("textures").join("entity").join("banner");
    let mut files = Vec::new();
    collect_pngs(&dir, &dir, &mut files);
    files.sort();

    files
        .into_iter()
        .filter_map(|(name, path)| {
            let mut img = crate::platform::assets::open_image(&path).ok()?.to_rgba8();
            if img.width() < FACE.0 + FACE.2 || img.height() < FACE.1 + FACE.3 {
                return None;
            }
            let face = image::imageops::crop(&mut img, FACE.0, FACE.1, FACE.2, FACE.3).to_image();
            let swatch = image::imageops::resize(
                &face,
                SWATCH.0,
                SWATCH.1,
                image::imageops::FilterType::Triangle,
            );
            Some(Entry {
                kind: Kind::Sprite,
                key: format!("banner/{name}"),
                image: swatch,
                scaling: Scaling::Stretch,
            })
        })
        .collect()
}

fn load_sga(assets: &Path) -> Option<Entry> {
    let path = assets.join("textures").join("font").join("ascii_sga.png");
    let image = crate::platform::assets::open_image(&path).ok()?.to_rgba8();
    Some(Entry {
        kind: Kind::Sprite,
        key: SGA_SPRITE.to_string(),
        image,
        scaling: Scaling::Stretch,
    })
}

pub const SGA_SPRITE: &str = "font/ascii_sga";

pub const SGA_CELL: f32 = 8.0;

static SGA_ADVANCE: crate::util::reload::Reloadable<[u8; 128]> =
    crate::util::reload::Reloadable::new(|| {
        let path = crate::assets_root().join("textures/font/ascii_sga.png");
        crate::platform::assets::open_image(&path)
            .map_or([0; 128], |image| sga_advances(&image.to_rgba8()))
    });

pub(crate) fn reset_sga() {
    SGA_ADVANCE.reset();
}

pub fn sga_advance(c: char) -> f32 {
    let table = SGA_ADVANCE.get();
    let i = c as usize;
    if i < table.len() {
        table[i] as f32
    } else {
        0.0
    }
}

fn sga_advances(image: &RgbaImage) -> [u8; 128] {
    let mut out = [0u8; 128];
    let cell = SGA_CELL as u32;
    for (i, slot) in out.iter_mut().enumerate() {
        let (cx, cy) = ((i as u32 % 16) * cell, (i as u32 / 16) * cell);
        if cx + cell > image.width() || cy + cell > image.height() {
            continue;
        }
        let mut used = 0;
        for x in 0..cell {
            for y in 0..cell {
                if image.get_pixel(cx + x, cy + y)[3] != 0 {
                    used = x + 1;
                    break;
                }
            }
        }
        *slot = if used == 0 { 0 } else { (used + 1) as u8 };
    }
    out[b' ' as usize] = 4;
    out
}

const DIRT_TILE: u32 = 256;

fn dirt_tile(textures: &Path) -> Option<RgbaImage> {
    let img = crate::platform::assets::open_image(&textures.join("block/dirt.png")).ok()?;
    let cell = image::imageops::resize(
        &img.to_rgba8(),
        32,
        32,
        image::imageops::FilterType::Nearest,
    );
    let mut out = RgbaImage::new(DIRT_TILE, DIRT_TILE);
    for cy in 0..DIRT_TILE / 32 {
        for cx in 0..DIRT_TILE / 32 {
            let mut h = cx.wrapping_mul(0x9E37_79B1) ^ cy.wrapping_mul(0x85EB_CA6B);
            h ^= h >> 15;
            h = h.wrapping_mul(0x2C1B_3C6D);
            h ^= h >> 12;
            let k = 0x40 as f32 / 255.0;
            for y in 0..32 {
                for x in 0..32 {
                    let (sx, sy) = if h & 4 != 0 { (y, x) } else { (x, y) };
                    let sx = if h & 1 != 0 { 31 - sx } else { sx };
                    let sy = if h & 2 != 0 { 31 - sy } else { sy };
                    let src = cell.get_pixel(sx, sy).0;
                    let c = |v: u8| (v as f32 * k) as u8;
                    out.put_pixel(
                        cx * 32 + x,
                        cy * 32 + y,
                        image::Rgba([c(src[0]), c(src[1]), c(src[2]), 255]),
                    );
                }
            }
        }
    }
    Some(out)
}

fn load_extra(textures: &Path, extra: &Extra) -> Option<RgbaImage> {
    let path = textures.join(extra.path);
    let img = match crate::platform::assets::open_image(&path) {
        Ok(img) => img.to_rgba8(),
        Err(e) => {
            let Some(alt) = extra.alt_path.map(|alt| textures.join(alt)) else {
                crate::log_warn!("atlas", "gui: missing {}: {e}", path.display());
                return None;
            };
            match crate::platform::assets::open_image(&alt) {
                Ok(img) => img.to_rgba8(),
                Err(e) => {
                    crate::log_warn!(
                        "atlas",
                        "gui: missing {} and {}: {e}",
                        path.display(),
                        alt.display()
                    );
                    return None;
                }
            }
        }
    };
    let filter = if extra.nearest {
        image::imageops::FilterType::Nearest
    } else {
        image::imageops::FilterType::CatmullRom
    };
    let (w, h) = extra.size;
    let mut img = if img.dimensions() == extra.size {
        img
    } else {
        image::imageops::resize(&img, w, h, filter)
    };
    if let Some(crop) = extra.crop_h
        && crop < h
    {
        img = image::imageops::crop(&mut img, 0, 0, w, crop).to_image();
    }
    Some(img)
}

pub fn build_gui_atlas(assets: &Path) -> GuiAtlas {
    let t0 = crate::platform::time::Instant::now();
    let gui_dir = assets.join("textures/gui");

    let mut entries: Vec<Entry> = Vec::new();

    entries.push(Entry {
        kind: Kind::White,
        key: String::new(),
        image: RgbaImage::from_pixel(1, 1, image::Rgba([255, 255, 255, 255])),
        scaling: Scaling::Stretch,
    });

    let sprites_dir = gui_dir.join("sprites");
    let mut sprite_files = Vec::new();
    collect_pngs(&sprites_dir, &sprites_dir, &mut sprite_files);
    for (key, path) in sprite_files {
        let Ok(img) = crate::platform::assets::open_gui_image(&path) else {
            continue;
        };
        let scaling = read_scaling(&path, img.width(), img.height());
        entries.push(Entry {
            kind: Kind::Sprite,
            key,
            image: img,
            scaling,
        });
    }

    let textures = assets.join("textures");

    let mob_effect_dir = textures.join("mob_effect");
    let mut effect_files = Vec::new();
    collect_pngs(&mob_effect_dir, &mob_effect_dir, &mut effect_files);
    for (name, path) in effect_files {
        let Ok(img) = crate::platform::assets::open_gui_image(&path) else {
            continue;
        };
        entries.push(Entry {
            kind: Kind::Sprite,
            key: crate::play::mob_effects::sprite(&name),
            image: img,
            scaling: Scaling::Stretch,
        });
    }

    for extra in EXTRAS {
        let Some(img) = load_extra(&textures, extra) else {
            continue;
        };
        entries.push(Entry {
            kind: Kind::Sprite,
            key: extra.key.to_string(),
            image: img,
            scaling: extra.scaling,
        });
    }

    if let Some(image) = dirt_tile(&textures) {
        entries.push(Entry {
            kind: Kind::Sprite,
            key: "dirt_background".to_string(),
            image,
            scaling: Scaling::Tile {
                w: DIRT_TILE,
                h: DIRT_TILE,
            },
        });
    }

    for skin in &crate::gui::tablist::DEFAULT_SKINS {
        let path = textures.join(format!("entity/player/{}.png", skin.path));
        let Ok(img) = crate::platform::assets::open_image(&path) else {
            crate::log_warn!("atlas", "gui: missing skin {}", path.display());
            continue;
        };
        let mut img = img.to_rgba8();
        for (key, sx) in [(skin.face, SKIN_HEAD_U), (skin.hat, SKIN_HAT_U)] {
            if img.width() < sx + SKIN_HEAD_SIZE || img.height() < SKIN_HEAD_V + SKIN_HEAD_SIZE {
                continue;
            }
            entries.push(Entry {
                kind: Kind::Sprite,
                key: key.to_string(),
                image: image::imageops::crop(
                    &mut img,
                    sx,
                    SKIN_HEAD_V,
                    SKIN_HEAD_SIZE,
                    SKIN_HEAD_SIZE,
                )
                .to_image(),
                scaling: Scaling::Stretch,
            });
        }
    }

    for wood in crate::blockentities::render::sign::WOODS {
        let hanging = textures.join(format!("gui/hanging_signs/{wood}.png"));
        match crate::platform::assets::open_gui_image(&hanging) {
            Ok(img) => entries.push(Entry {
                kind: Kind::Sprite,
                key: crate::gui::sign_edit::hanging_sprite(wood),
                image: img,
                scaling: Scaling::Stretch,
            }),
            Err(_) => crate::log_warn!("atlas", "gui: missing {}", hanging.display()),
        }
        let plain = textures.join(format!("gui/signs/{wood}.png"));
        let Ok(img) = crate::platform::assets::open_gui_image(&plain) else {
            crate::log_warn!("atlas", "gui: missing {}", plain.display());
            continue;
        };
        let [width, _] = crate::gui::sign_edit::SIGN_TEXTURE_SIZE;
        let k = (img.width() / width).max(1);
        let rows = (crate::gui::sign_edit::WALL_SIGN_ROWS * k).min(img.height());
        let wall = image::imageops::crop_imm(&img, 0, 0, img.width(), rows).to_image();
        entries.push(Entry {
            kind: Kind::Sprite,
            key: crate::gui::sign_edit::standing_sprite(wood),
            image: img,
            scaling: Scaling::Stretch,
        });
        entries.push(Entry {
            kind: Kind::Sprite,
            key: crate::gui::sign_edit::wall_sprite(wood),
            image: wall,
            scaling: Scaling::Stretch,
        });
    }

    for sheet in SHEETS {
        let path = gui_dir.join(format!("{}.png", sheet.key));
        let Ok(mut img) = crate::platform::assets::open_gui_image(&path) else {
            crate::log_warn!("atlas", "gui: missing sheet {}", path.display());
            continue;
        };
        let (w, h) = (sheet.w.min(img.width()), sheet.h.min(img.height()));
        let image = if (w, h) == (img.width(), img.height()) {
            img
        } else {
            image::imageops::crop(&mut img, 0, 0, w, h).to_image()
        };
        entries.push(Entry {
            kind: Kind::Sheet,
            key: sheet.key.to_string(),
            image,
            scaling: Scaling::Stretch,
        });
    }
    entries.push(Entry {
        kind: Kind::Sheet,
        key: MISSING_TEXTURE.to_string(),
        image: missing_texture(),
        scaling: Scaling::Stretch,
    });

    entries.extend(bake_banner_layers(assets));

    entries.push(Entry {
        kind: Kind::Sheet,
        key: crate::renderer::maps::DECORATION_ATLAS.to_string(),
        image: crate::renderer::maps::decoration_pixels(assets),
        scaling: Scaling::Stretch,
    });

    if let Some(sga) = load_sga(assets) {
        entries.push(sga);
    }

    let (font, font_pixels) = Font::load(assets);
    let unihex = font_pixels.unihex;
    entries.push(Entry {
        kind: Kind::Font,
        key: String::new(),
        image: font_pixels.pages,
        scaling: Scaling::Stretch,
    });

    entries.push(Entry {
        kind: Kind::ServerIcons,
        key: String::new(),
        image: SERVER_ICON_GRID.blank(),
        scaling: Scaling::Stretch,
    });

    entries.push(Entry {
        kind: Kind::BannerIcons,
        key: String::new(),
        image: BANNER_ICON_GRID.blank(),
        scaling: Scaling::Stretch,
    });

    #[cfg(feature = "skins")]
    {
        entries.push(Entry {
            kind: Kind::PlayerFaces,
            key: String::new(),
            image: PLAYER_FACE_GRID.blank(),
            scaling: Scaling::Stretch,
        });
    }

    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    entries.push(Entry {
        kind: Kind::TouchArt,
        key: String::new(),
        image: RgbaImage::new(TOUCH_ART_W, TOUCH_ART_H),
        scaling: Scaling::Stretch,
    });

    let icons: ItemIcons = bake_item_icons(assets);
    let icon_map = icons.map;
    let item_trees = icons.trees;
    let (icon_pages, icon_page_h) = (icons.pages, icons.page_h);
    entries.push(Entry {
        kind: Kind::Items,
        key: String::new(),
        image: icons.image,
        scaling: Scaling::Stretch,
    });

    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(entries[i].image.height()));

    const WIDTH: u32 = 2048;
    const MAX_SIDE: u32 = if cfg!(target_arch = "wasm32") {
        2048
    } else {
        4096
    };
    const PAD: u32 = 1;
    let mut placements: Vec<Region> = vec![
        Region {
            x: 0,
            y: 0,
            w: 0,
            h: 0
        };
        entries.len()
    ];
    #[cfg(target_arch = "wasm32")]
    let (width, height) = pack_web(&entries, &order, &mut placements, WIDTH, PAD);
    #[cfg(not(target_arch = "wasm32"))]
    let (width, height) = {
        let mut shelf_of = vec![0usize; entries.len()];
        let shelves = shelve_entries(&entries, &order, WIDTH, PAD, &mut placements, &mut shelf_of);

        let total = shelves.iter().sum::<u32>() + PAD * (shelves.len() as u32 - 1);
        let tallest = shelves.iter().copied().max().unwrap_or(0);
        let columns = total.div_ceil(MAX_SIDE).max(1);
        let mut stacked = stack_shelves(&shelves, PAD, total.div_ceil(columns).max(tallest));
        if stacked.1 > columns {
            stacked = stack_shelves(&shelves, PAD, MAX_SIDE.max(tallest));
        }
        let (shelf_at, columns, stacked_height) = stacked;
        for (i, placement) in placements.iter_mut().enumerate() {
            let (column, top) = shelf_at[shelf_of[i]];
            placement.x += column * WIDTH;
            placement.y = top;
        }
        (columns * WIDTH, stacked_height)
    };
    let height = height.max(64);
    if width.max(height) > MAX_SIDE {
        crate::log_warn!(
            "atlas",
            "gui atlas {width}×{height} is over {MAX_SIDE}, the 2D texture size this build keeps to"
        );
    }

    let mut image = RgbaImage::new(width, height);
    let mut sprites = HashMap::new();
    let mut sheets = HashMap::new();
    let mut font_origin = (0, 0);
    let mut items_origin = (0, 0);
    let mut server_icons = SERVER_ICON_GRID;
    let mut banner_icons = BANNER_ICON_GRID;
    let mut player_faces = PLAYER_FACE_GRID;
    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    let mut touch_art = None;
    let mut white = Region {
        x: 0,
        y: 0,
        w: 1,
        h: 1,
    };

    for (i, entry) in entries.into_iter().enumerate() {
        let r = placements[i];
        blit(&mut image, &entry.image, r.x, r.y);
        match entry.kind {
            Kind::White => white = r,
            Kind::Sprite => {
                sprites.insert(
                    entry.key,
                    Sprite {
                        region: r,
                        scaling: entry.scaling,
                    },
                );
            }
            Kind::Sheet => {
                sheets.insert(entry.key, r);
            }
            Kind::Font => font_origin = (r.x, r.y),
            Kind::Items => items_origin = (r.x, r.y),
            Kind::ServerIcons => server_icons = SERVER_ICON_GRID.at((r.x, r.y)),
            Kind::BannerIcons => banner_icons = BANNER_ICON_GRID.at((r.x, r.y)),
            Kind::PlayerFaces => player_faces = PLAYER_FACE_GRID.at((r.x, r.y)),
            #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
            Kind::TouchArt => touch_art = Some(r),
        }
    }

    let items = icon_map
        .into_iter()
        .map(|(id, tiers)| {
            let count = tiers.len();
            let regions = tiers
                .into_iter()
                .map(|(size, rect)| {
                    let paged = crate::items::icons::paged_tier(count, size);
                    let origin = if paged { (0, 0) } else { items_origin };
                    (
                        size,
                        Region {
                            x: origin.0 + rect[0],
                            y: origin.1 + rect[1],
                            w: rect[2],
                            h: rect[3],
                        },
                        paged,
                    )
                })
                .collect::<Vec<_>>();
            (id, regions)
        })
        .collect::<HashMap<_, _>>();

    crate::log_debug!(
        "atlas",
        "gui {}×{}, {} sprites, {} sheets, {} item icons, {:.0} ms",
        width,
        height,
        sprites.len(),
        sheets.len(),
        items.len(),
        t0.elapsed().as_secs_f32() * 1000.0
    );

    GuiAtlas {
        width: image.width(),
        height: image.height(),
        pixels: std::sync::Mutex::new(Some(AtlasPixels {
            rgba: image,
            unihex,
            icon_pages,
        })),
        sprites,
        sheets,
        items,
        icon_page_h,
        item_trees,
        font_origin,
        server_icons,
        banner_icons,
        player_faces,
        #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
        touch_art,
        white,
        font,
    }
}

enum Kind {
    White,
    Sprite,
    Sheet,
    Font,
    Items,
    ServerIcons,
    BannerIcons,
    PlayerFaces,
    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    TouchArt,
}

struct Entry {
    kind: Kind,
    key: String,
    image: RgbaImage,
    scaling: Scaling,
}

fn collect_pngs(root: &Path, dir: &Path, out: &mut Vec<(String, std::path::PathBuf)>) {
    for path in crate::platform::assets::walk(dir) {
        if path.extension().and_then(|x| x.to_str()) == Some("png") {
            let rel = path.strip_prefix(root).unwrap().with_extension("");
            out.push((rel.to_string_lossy().replace('\\', "/"), path));
        }
    }
}

fn read_scaling(png_path: &Path, w: u32, h: u32) -> Scaling {
    let meta_path = png_path.with_extension("png.mcmeta");
    let Some(text) = crate::platform::assets::read_to_string(&meta_path) else {
        return Scaling::Stretch;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Scaling::Stretch;
    };
    let Some(s) = json.get("gui").and_then(|g| g.get("scaling")) else {
        return Scaling::Stretch;
    };
    let ty = s.get("type").and_then(|t| t.as_str()).unwrap_or("stretch");
    let num = |k: &str, d: u32| s.get(k).and_then(|v| v.as_u64()).unwrap_or(d as u64) as u32;
    match ty {
        "tile" => Scaling::Tile {
            w: num("width", w),
            h: num("height", h),
        },
        "nine_slice" => {
            let border = match s.get("border") {
                Some(serde_json::Value::Number(n)) => {
                    let b = n.as_u64().unwrap_or(0) as u32;
                    [b; 4]
                }
                Some(o) => {
                    let g = |k: &str| o.get(k).and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    [g("left"), g("top"), g("right"), g("bottom")]
                }
                None => [0; 4],
            };
            Scaling::NineSlice {
                w: num("width", w),
                h: num("height", h),
                border,
                stretch_inner: s
                    .get("stretch_inner")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            }
        }
        _ => Scaling::Stretch,
    }
}

fn shelve_entries(
    entries: &[Entry],
    order: &[usize],
    width: u32,
    pad: u32,
    placements: &mut [Region],
    shelf_of: &mut [usize],
) -> Vec<u32> {
    let mut shelves: Vec<u32> = Vec::new();
    let (mut sx, mut shelf_h) = (0u32, 0u32);
    for &i in order {
        let (w, h) = (entries[i].image.width(), entries[i].image.height());
        if sx + w > width {
            shelves.push(shelf_h);
            sx = 0;
            shelf_h = 0;
        }
        shelf_of[i] = shelves.len();
        placements[i] = Region { x: sx, y: 0, w, h };
        sx += w + pad;
        shelf_h = shelf_h.max(h);
    }
    shelves.push(shelf_h);
    shelves
}

#[cfg(target_arch = "wasm32")]
fn pack_web(
    entries: &[Entry],
    order: &[usize],
    placements: &mut [Region],
    width: u32,
    pad: u32,
) -> (u32, u32) {
    let find = |kind: fn(&Kind) -> bool| entries.iter().position(|e| kind(&e.kind));
    let items = find(|k| matches!(k, Kind::Items));
    let font = find(|k| matches!(k, Kind::Font));
    let size = |i: Option<usize>| {
        i.map_or((0, 0), |i| {
            (entries[i].image.width(), entries[i].image.height())
        })
    };
    let (items_w, items_h) = size(items);
    let (font_w, font_h) = size(font);

    let top = if items_h > 0 { items_h + pad } else { 0 };
    let left = if font_w > 0 { font_w + pad } else { 0 };
    if let Some(i) = items {
        placements[i] = Region {
            x: 0,
            y: 0,
            w: items_w,
            h: items_h,
        };
    }
    if let Some(i) = font {
        placements[i] = Region {
            x: 0,
            y: top,
            w: font_w,
            h: font_h,
        };
    }

    let rest: Vec<usize> = order
        .iter()
        .copied()
        .filter(|&i| Some(i) != items && Some(i) != font)
        .collect();
    let mut shelf_of = vec![0usize; entries.len()];
    let shelves = shelve_entries(entries, &rest, width - left, pad, placements, &mut shelf_of);
    let (shelf_at, _, stacked) = stack_shelves(&shelves, pad, u32::MAX);
    for &i in &rest {
        placements[i].x += left;
        placements[i].y = top + shelf_at[shelf_of[i]].1;
    }
    (width, top + stacked.max(font_h))
}

fn stack_shelves(shelves: &[u32], pad: u32, limit: u32) -> (Vec<(u32, u32)>, u32, u32) {
    let mut at = Vec::with_capacity(shelves.len());
    let (mut column, mut y, mut height) = (0u32, 0u32, 0u32);
    for &h in shelves {
        if y > 0 && y + h > limit {
            column += 1;
            y = 0;
        }
        at.push((column, y));
        height = height.max(y + h);
        y += h + pad;
    }
    (at, column + 1, height)
}

fn blit(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    for (sx, sy, p) in src.enumerate_pixels() {
        let (dx, dy) = (x + sx, y + sy);
        if dx < dst.width() && dy < dst.height() {
            dst.put_pixel(dx, dy, *p);
        }
    }
}
