use crate::gui::atlas::{GuiAtlas, Region, Scaling};
use crate::gui::draw::GLINT_UV_BIAS;
use crate::items::dispatch::{ItemState, ItemUse, ItemWorld, Owner, write_leaf_key};
use crate::session::SlotStack;
use crate::text::{FaceRef, Glyph, Span, Style, font_id};
use crate::util::mth::rgb_to_linear;

pub const ITEM_SIZE: f32 = 16.0;

pub const CORNER_TL: u8 = 1;
pub const CORNER_TR: u8 = 2;
#[allow(
    dead_code,
    reason = "the mask is the whole set; only two are named yet"
)]
pub const CORNER_BR: u8 = 4;
#[allow(
    dead_code,
    reason = "the mask is the whole set; only two are named yet"
)]
pub const CORNER_BL: u8 = 8;
pub const CORNERS_TOP: u8 = CORNER_TL | CORNER_TR;
#[allow(
    dead_code,
    reason = "the mask is the whole set; only two are named yet"
)]
pub const CORNERS_BOTTOM: u8 = CORNER_BR | CORNER_BL;
pub const CORNERS_ALL: u8 = 0xF;

const CORNER_SEGMENTS: usize = 5;

const CORNER_FEATHER: f32 = 0.5;

const ARC: [[f32; 2]; CORNER_SEGMENTS + 1] = [
    [-1.0, 0.0],
    [-0.951_056_5, -0.309_017],
    [-0.809_017, -0.587_785_25],
    [-0.587_785_25, -0.809_017],
    [-0.309_017, -0.951_056_5],
    [0.0, -1.0],
];

#[cfg(feature = "click_gui")]
const ARC_ROWS: usize = 4;
#[cfg(feature = "click_gui")]
const ARC_SAGITTA: f32 = 0.05;

fn rotate_quadrant(p: [f32; 2], q: usize) -> [f32; 2] {
    let mut p = p;
    for _ in 0..q % 4 {
        p = [-p[1], p[0]];
    }
    p
}

pub struct Digits {
    buf: [u8; 10],
    start: usize,
}

impl Digits {
    pub fn new(mut n: u32) -> Digits {
        let mut d = Digits {
            buf: [b'0'; 10],
            start: 10,
        };
        loop {
            d.start -= 1;
            d.buf[d.start] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 || d.start == 0 {
                break;
            }
        }
        d
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[self.start..]).unwrap_or("0")
    }
}

pub struct Painter<'a> {
    pub atlas: &'a GuiAtlas,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub frame: u32,
    pub scale: f32,
    pub gui_textures: bool,
    glint: bool,
    leaf_key: String,
    pub textures: Vec<(u32, u64)>,
    rng: u32,
    clip: Option<[f32; 4]>,
    xform: (f32, f32, f32),
    squash: Option<[f32; 4]>,
    pub depth: Option<f32>,
    pub item_world: ItemWorld,
    pub item_owner: Option<Owner>,
    pub item_use: Option<(bool, f32)>,
    pub item_use_max: i32,
    pub fishing_cast: [bool; 2],
}

#[derive(Clone, Copy)]
pub struct ClipGuard(Option<[f32; 4]>);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Atlas,
    Unihex,
    IconPages,
}

#[derive(Default)]
pub struct PainterBuffers {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub textures: Vec<(u32, u64)>,
}

pub const ATLAS_TEXTURE: u64 = 0;

pub const VIGNETTE_TEXTURE: u64 = u64::MAX;

pub const INVERT_TEXTURE: u64 = u64::MAX - 1;

pub(crate) fn quad_tris(base: u32) -> [[u32; 3]; 2] {
    [[base, base + 2, base + 1], [base, base + 3, base + 2]]
}

pub const PLATE_DEPTH: f32 = -0.01;

const BOLD_DEPTH: f32 = 0.001;

fn text_depths(behind: bool, shadowed: bool) -> (f32, f32) {
    let front = if shadowed && !behind { 0.03 } else { 0.0 };
    (front, 0.01 + front)
}

impl<'a> Painter<'a> {
    pub fn new(atlas: &'a GuiAtlas, frame: u32) -> Self {
        Self::with_buffers(atlas, frame, PainterBuffers::default())
    }

    pub fn with_buffers(atlas: &'a GuiAtlas, frame: u32, mut bufs: PainterBuffers) -> Self {
        bufs.positions.clear();
        bufs.uvs.clear();
        bufs.colors.clear();
        bufs.indices.clear();
        bufs.textures.clear();
        Painter {
            atlas,
            positions: bufs.positions,
            uvs: bufs.uvs,
            colors: bufs.colors,
            indices: bufs.indices,
            frame,
            scale: 4.0,
            gui_textures: true,
            glint: false,
            leaf_key: String::new(),
            textures: bufs.textures,
            rng: frame.wrapping_mul(0x9E37_79B9) | 1,
            clip: None,
            xform: (1.0, 0.0, 0.0),
            squash: None,
            depth: None,
            item_world: ItemWorld::default(),
            item_owner: None,
            item_use: None,
            item_use_max: 0,
            fishing_cast: [false; 2],
        }
    }

    #[cfg(all(
        feature = "mobile_ui",
        any(feature = "tutorial", target_arch = "wasm32")
    ))]
    pub fn xform(&self) -> (f32, f32, f32) {
        self.xform
    }

    pub fn into_buffers(self) -> PainterBuffers {
        PainterBuffers {
            positions: self.positions,
            uvs: self.uvs,
            colors: self.colors,
            indices: self.indices,
            textures: self.textures,
        }
    }

    pub fn push_clip(&mut self, x: f32, y: f32, w: f32, h: f32) -> ClipGuard {
        let saved = ClipGuard(self.clip);
        let mut rect = [x, y, x + w, y + h];
        if let Some(outer) = self.clip {
            rect = [
                rect[0].max(outer[0]),
                rect[1].max(outer[1]),
                rect[2].min(outer[2]),
                rect[3].min(outer[3]),
            ];
        }
        self.clip = Some(rect);
        saved
    }

    pub fn pop_clip(&mut self, saved: ClipGuard) {
        self.clip = saved.0;
    }

    #[cfg(feature = "mobile_ui")]
    pub fn set_lift(&mut self, dy: f32) {
        self.xform = (1.0, 0.0, -dy);
    }

    fn place(&self, x: f32, y: f32) -> [f32; 3] {
        let (x, y) = match self.squash {
            Some([cx, cy, sx, sy]) => (cx + (x - cx) * sx, cy + (y - cy) * sy),
            None => (x, y),
        };
        let (s, ox, oy) = self.xform;
        [x * s + ox, y * s + oy, self.depth.unwrap_or(0.0)]
    }

    pub fn squashed<R>(
        &mut self,
        cx: f32,
        cy: f32,
        sx: f32,
        sy: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved = self.squash.replace([cx, cy, sx, sy]);
        let out = f(self);
        self.squash = saved;
        out
    }

    pub fn scaled<R>(&mut self, scale: f32, x: f32, y: f32, f: impl FnOnce(&mut Self) -> R) -> R {
        let scale = scale.max(0.0);
        self.transformed((scale, x, y), scale, x, y, f)
    }

    pub fn scaled_in<R>(
        &mut self,
        scale: f32,
        x: f32,
        y: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let scale = scale.max(0.0);
        let (s0, ox, oy) = self.xform;
        self.transformed((s0 * scale, ox + s0 * x, oy + s0 * y), scale, x, y, f)
    }

    fn transformed<R>(
        &mut self,
        xform: (f32, f32, f32),
        scale: f32,
        x: f32,
        y: f32,
        f: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved_xform = self.xform;
        let saved_clip = self.clip;
        if scale > 0.0 {
            self.clip = self.clip.map(|[x0, y0, x1, y1]| {
                [
                    (x0 - x) / scale,
                    (y0 - y) / scale,
                    (x1 - x) / scale,
                    (y1 - y) / scale,
                ]
            });
        }
        self.xform = xform;
        let out = f(self);
        self.xform = saved_xform;
        self.clip = saved_clip;
        out
    }

    fn next_rand(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    fn quad(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        color: [f32; 4],
        shear: [f32; 2],
    ) {
        self.quad_from(x, y, w, h, u0, v0, u1, v1, color, shear, Source::Atlas);
    }

    #[allow(clippy::too_many_arguments, reason = "one quad's full geometry")]
    fn quad_from(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        color: [f32; 4],
        shear: [f32; 2],
        source: Source,
    ) {
        if w <= 0.0 || h <= 0.0 || color[3] <= 0.0 {
            return;
        }
        let (x, [top, bottom]) = self.upright(x, y, h, shear);
        let Some(([x, y, w, h], [u0, v0, u1, v1])) = self.clipped([x, y, w, h], [u0, v0, u1, v1])
        else {
            return;
        };
        let ([au0, mut av0], [au1, mut av1]) = match source {
            Source::Atlas => (self.atlas.uv(u0, v0), self.atlas.uv(u1, v1)),
            Source::Unihex => self.atlas.unihex_uvs(u0, v0, u1, v1),
            Source::IconPages => self.atlas.icon_page_uvs(u0, v0, u1, v1),
        };
        if self.glint && source != Source::Unihex {
            av0 += GLINT_UV_BIAS;
            av1 += GLINT_UV_BIAS;
        }
        let corners = [
            self.place(x + top, y),
            self.place(x + w + top, y),
            self.place(x + w + bottom, y + h),
            self.place(x + bottom, y + h),
        ];
        let uvs = [[au0, av0], [au1, av0], [au1, av1], [au0, av1]];
        self.push_quad(corners, uvs, [color; 4]);
    }

    fn upright(&self, x: f32, y: f32, h: f32, shear: [f32; 2]) -> (f32, [f32; 2]) {
        let Some([_, cy0, _, cy1]) = self.clip.filter(|_| shear != [0.0; 2]) else {
            return (x, shear);
        };
        let at = |row: f32| shear[0] + (shear[1] - shear[0]) * ((row - y) / h).clamp(0.0, 1.0);
        let (top, bottom) = (at(y.max(cy0)), at((y + h).min(cy1)));
        let mid = (top + bottom) * 0.5;
        (x + mid, [top - mid, bottom - mid])
    }

    fn clipped(&self, rect: [f32; 4], uv: [f32; 4]) -> Option<([f32; 4], [f32; 4])> {
        let [x, y, w, h] = rect;
        let Some([cx0, cy0, cx1, cy1]) = self.clip else {
            return Some((rect, uv));
        };
        let [u0, v0, u1, v1] = uv;
        let (x0, y0, x1, y1) = (x.max(cx0), y.max(cy0), (x + w).min(cx1), (y + h).min(cy1));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let (nu0, nu1) = (lerp(u0, u1, (x0 - x) / w), lerp(u0, u1, (x1 - x) / w));
        let (nv0, nv1) = (lerp(v0, v1, (y0 - y) / h), lerp(v0, v1, (y1 - y) / h));
        Some(([x0, y0, x1 - x0, y1 - y0], [nu0, nv0, nu1, nv1]))
    }

    #[allow(clippy::too_many_arguments, reason = "one quad's full geometry")]
    pub fn image(&mut self, key: u64, x: f32, y: f32, w: f32, h: f32, uv: [f32; 4], argb: u32) {
        let color = unpack(argb);
        if key == ATLAS_TEXTURE || w <= 0.0 || h <= 0.0 || color[3] <= 0.0 {
            return;
        }
        let Some(([x, y, w, h], [u0, v0, u1, v1])) = self.clipped([x, y, w, h], uv) else {
            return;
        };
        self.use_texture(key);
        let corners = [
            self.place(x, y),
            self.place(x + w, y),
            self.place(x + w, y + h),
            self.place(x, y + h),
        ];
        self.push_quad(
            corners,
            [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
            [color; 4],
        );
        self.use_texture(ATLAS_TEXTURE);
    }

    pub fn vignette(&mut self, w: f32, h: f32, argb: u32) {
        let Some(sp) = self.atlas.sprite("vignette").copied() else {
            return;
        };
        self.use_texture(VIGNETTE_TEXTURE);
        let mut color = unpack(argb);
        color[3] = 1.0;
        self.region_quad(
            sp.region,
            [[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
            [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            color,
        );
        self.use_texture(ATLAS_TEXTURE);
    }

    pub fn inverted(&mut self, draw: impl FnOnce(&mut Self)) {
        self.use_texture(INVERT_TEXTURE);
        draw(self);
        self.use_texture(ATLAS_TEXTURE);
    }

    fn use_texture(&mut self, key: u64) {
        let at = self.indices.len() as u32;
        if self.textures.last().map_or(ATLAS_TEXTURE, |&(_, k)| k) == key {
            return;
        }
        match self.textures.last_mut() {
            Some(last) if last.0 == at => last.1 = key,
            _ => self.textures.push((at, key)),
        }
    }

    fn push_quad(&mut self, corners: [[f32; 3]; 4], uvs: [[f32; 2]; 4], colors: [[f32; 4]; 4]) {
        let base = self.positions.len() as u32;
        self.positions.extend_from_slice(&corners);
        self.uvs.extend_from_slice(&uvs);
        self.colors.extend_from_slice(&colors);
        self.push_tris(&quad_tris(base));
    }

    fn push_tris(&mut self, tris: &[[u32; 3]]) {
        self.indices.extend(tris.iter().flatten());
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        self.fill_linear(x, y, w, h, unpack(argb));
    }

    fn fill_linear(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let r = self.atlas.white;
        let (u, v) = (r.x as f32 + 0.5, r.y as f32 + 0.5);
        self.quad(x, y, w, h, u, v, u, v, color, [0.0; 2]);
    }

    pub fn gradient_v(&mut self, x: f32, y: f32, w: f32, h: f32, top: u32, bottom: u32) {
        let r = self.atlas.white;
        let (u, v) = (r.x as f32 + 0.5, r.y as f32 + 0.5);
        let uv = self.atlas.uv(u, v);
        let corners = [
            self.place(x, y),
            self.place(x + w, y),
            self.place(x + w, y + h),
            self.place(x, y + h),
        ];
        let (t, b) = (unpack(top), unpack(bottom));
        self.push_quad(corners, [uv; 4], [t, t, b, b]);
    }

    pub fn sprite_quad(
        &mut self,
        name: &str,
        corners: [[f32; 2]; 4],
        uv: [[f32; 2]; 4],
        argb: u32,
        additive: bool,
    ) {
        let Some(sp) = self.atlas.sprite(name).copied() else {
            return;
        };
        let mut color = unpack(argb);
        if additive {
            color[3] = -1.0;
        } else if color[3] <= 0.0 {
            return;
        }
        self.region_quad(sp.region, corners, uv, color);
    }

    pub fn region_quad(
        &mut self,
        r: Region,
        corners: [[f32; 2]; 4],
        uv: [[f32; 2]; 4],
        color: [f32; 4],
    ) {
        let positions = corners.map(|[x, y]| self.place(x, y));
        let uvs = uv.map(|[u, v]| {
            self.atlas
                .uv(r.x as f32 + u * r.w as f32, r.y as f32 + v * r.h as f32)
        });
        self.push_quad(positions, uvs, [color; 4]);
    }

    fn region_part(
        &mut self,
        r: Region,
        sx: f32,
        sy: f32,
        sw: f32,
        sh: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    ) {
        let u0 = r.x as f32 + sx;
        let v0 = r.y as f32 + sy;
        self.quad(x, y, w, h, u0, v0, u0 + sw, v0 + sh, color, [0.0; 2]);
    }

    pub fn blit_sheet(&mut self, sheet: &str, sx: f32, sy: f32, w: f32, h: f32, x: f32, y: f32) {
        self.blit_sheet_tinted(sheet, sx, sy, w, h, x, y, 0xFFFF_FFFF);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn blit_sheet_tinted(
        &mut self,
        sheet: &str,
        sx: f32,
        sy: f32,
        w: f32,
        h: f32,
        x: f32,
        y: f32,
        argb: u32,
    ) {
        let Some(r) = self.atlas.sheet(sheet) else {
            return;
        };
        self.region_part(r, sx, sy, w, h, x, y, w, h, unpack(argb));
    }

    pub fn sprite_part(&mut self, name: &str, sx: f32, sy: f32, w: f32, h: f32, x: f32, y: f32) {
        self.sprite_part_tinted(name, sx, sy, w, h, x, y, 0xFFFF_FFFF);
    }

    pub fn sprite_part_tinted(
        &mut self,
        name: &str,
        sx: f32,
        sy: f32,
        w: f32,
        h: f32,
        x: f32,
        y: f32,
        argb: u32,
    ) {
        let Some(sp) = self.atlas.sprite(name).copied() else {
            self.fill(x, y, w, h, 0xFFFF_00FF);
            return;
        };
        self.region_part(sp.region, sx, sy, w, h, x, y, w, h, unpack(argb));
    }

    pub fn sprite(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32) {
        self.sprite_tinted(name, x, y, w, h, 0xFFFF_FFFF);
    }

    pub fn sprite_tinted(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        let Some(sp) = self.atlas.sprite(name).copied() else {
            self.fill(x, y, w, h, 0xFFFF_00FF);
            return;
        };
        let color = unpack(argb);
        match sp.scaling {
            Scaling::Stretch => {
                self.region_part(
                    sp.region,
                    0.0,
                    0.0,
                    sp.region.w as f32,
                    sp.region.h as f32,
                    x,
                    y,
                    w,
                    h,
                    color,
                );
            }
            Scaling::Tile { w: tw, h: th } => {
                self.tile(sp.region, 0.0, 0.0, tw as f32, th as f32, x, y, w, h, color);
            }
            Scaling::NineSlice {
                w: sw,
                h: sh,
                border,
                stretch_inner,
            } => {
                self.nine_slice(
                    sp.region,
                    sw as f32,
                    sh as f32,
                    border,
                    stretch_inner,
                    x,
                    y,
                    w,
                    h,
                    color,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tile(
        &mut self,
        r: Region,
        sx: f32,
        sy: f32,
        tw: f32,
        th: f32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    ) {
        if tw <= 0.0 || th <= 0.0 {
            return;
        }
        let mut dy = 0.0;
        while dy < h {
            let ph = th.min(h - dy);
            let mut dx = 0.0;
            while dx < w {
                let pw = tw.min(w - dx);
                self.region_part(r, sx, sy, pw, ph, x + dx, y + dy, pw, ph, color);
                dx += tw;
            }
            dy += th;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nine_slice(
        &mut self,
        r: Region,
        sw: f32,
        sh: f32,
        border: [u32; 4],
        stretch_inner: bool,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 4],
    ) {
        let (l, t, rt, b) = (
            border[0] as f32,
            border[1] as f32,
            border[2] as f32,
            border[3] as f32,
        );
        let (l, rt) = if l + rt > w {
            (w * l / (l + rt), w * rt / (l + rt))
        } else {
            (l, rt)
        };
        let (t, b) = if t + b > h {
            (h * t / (t + b), h * b / (t + b))
        } else {
            (t, b)
        };
        let (mid_sw, mid_sh) = (sw - l - rt, sh - t - b);
        let (mid_w, mid_h) = (w - l - rt, h - t - b);

        self.region_part(r, 0.0, 0.0, l, t, x, y, l, t, color);
        self.region_part(r, sw - rt, 0.0, rt, t, x + w - rt, y, rt, t, color);
        self.region_part(r, 0.0, sh - b, l, b, x, y + h - b, l, b, color);
        self.region_part(
            r,
            sw - rt,
            sh - b,
            rt,
            b,
            x + w - rt,
            y + h - b,
            rt,
            b,
            color,
        );

        if stretch_inner {
            self.region_part(r, l, 0.0, mid_sw, t, x + l, y, mid_w, t, color);
            self.region_part(r, l, sh - b, mid_sw, b, x + l, y + h - b, mid_w, b, color);
            self.region_part(r, 0.0, t, l, mid_sh, x, y + t, l, mid_h, color);
            self.region_part(
                r,
                sw - rt,
                t,
                rt,
                mid_sh,
                x + w - rt,
                y + t,
                rt,
                mid_h,
                color,
            );
            self.region_part(r, l, t, mid_sw, mid_sh, x + l, y + t, mid_w, mid_h, color);
        } else {
            self.tile(r, l, 0.0, mid_sw, t, x + l, y, mid_w, t, color);
            self.tile(r, l, sh - b, mid_sw, b, x + l, y + h - b, mid_w, b, color);
            self.tile(r, 0.0, t, l, mid_sh, x, y + t, l, mid_h, color);
            self.tile(
                r,
                sw - rt,
                t,
                rt,
                mid_sh,
                x + w - rt,
                y + t,
                rt,
                mid_h,
                color,
            );
            self.tile(r, l, t, mid_sw, mid_sh, x + l, y + t, mid_w, mid_h, color);
        }
    }

    pub fn text(&mut self, spans: &[Span], x: f32, y: f32, shadow: bool) -> f32 {
        self.text_faded(spans, x, y, shadow, 1.0)
    }

    pub fn text_faded(&mut self, spans: &[Span], x: f32, y: f32, shadow: bool, alpha: f32) -> f32 {
        if alpha <= 0.0 {
            return x;
        }
        if crate::text::has_shadow(spans, shadow) {
            self.draw_spans(spans, x + 1.0, y + 1.0, shadow, true, alpha);
        }
        self.draw_spans(spans, x, y, shadow, false, alpha)
    }

    pub fn text_sga(&mut self, s: &str, x: f32, y: f32, argb_rgb: u32) -> f32 {
        self.glyph_run(
            s,
            font_id::ALT,
            x,
            y,
            unpack(0xFF00_0000 | argb_rgb),
            false,
            false,
            false,
        )
    }

    pub fn sga_width(&self, s: &str) -> f32 {
        let face = self.atlas.font.face(font_id::ALT);
        s.chars().map(|c| face.advance(c, false)).sum()
    }

    pub fn text_centered(&mut self, s: &str, cx: f32, y: f32, argb_rgb: u32, shadow: bool) -> f32 {
        let x = self.centered_x(s, cx);
        self.text_plain(s, x, y, argb_rgb, shadow);
        x
    }

    pub fn centered_x(&self, s: &str, cx: f32) -> f32 {
        (cx - self.atlas.font.width_str(s) / 2.0).floor()
    }

    fn draw_spans(
        &mut self,
        spans: &[Span],
        x: f32,
        y: f32,
        shadow: bool,
        behind: bool,
        alpha: f32,
    ) -> f32 {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        let mut pen = x;
        for span in spans {
            let st = span.style;
            let argb = if behind {
                st.shadow_argb(shadow, a)
            } else {
                (a << 24) | st.color
            };
            if argb >> 24 == 0 {
                pen += self.atlas.font.width(std::slice::from_ref(span));
                continue;
            }
            let start = pen;
            let steps = self
                .depth
                .map(|_| text_depths(behind, st.shadow_argb(shadow, a) != 0));
            self.depth = steps.map(|(glyphs, _)| glyphs);
            pen = self.glyph_run(
                &span.text,
                st.font,
                pen,
                y,
                unpack(argb),
                st.bold,
                st.italic,
                st.obfuscated,
            );
            self.depth = steps.map(|(_, bars)| bars);
            let x0 = if start == x { start - 1.0 } else { start };
            if st.strikethrough {
                self.fill(x0, y + 3.5, pen - x0, 1.0, argb);
            }
            if st.underline {
                self.fill(x0, y + 8.0, pen - x0, 1.0, argb);
            }
        }
        pen
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn glyph_run(
        &mut self,
        s: &str,
        font: u8,
        x: f32,
        y: f32,
        color: [f32; 4],
        bold: bool,
        italic: bool,
        obfuscated: bool,
    ) -> f32 {
        let atlas = self.atlas;
        let face = atlas.font.face(font);
        let mut pen = x;
        for ch in s.chars() {
            let ch = if obfuscated {
                self.shuffle(face, ch)
            } else {
                ch
            };
            let Some(g) = face.glyph(ch) else {
                continue;
            };
            self.glyph(face, ch, g, pen, y, color, italic);
            if bold {
                let depth = self.depth;
                self.depth = depth.map(|z| z + BOLD_DEPTH);
                self.glyph(face, ch, g, pen + 1.0, y, color, italic);
                self.depth = depth;
            }
            pen += g.advance + if bold { 1.0 } else { 0.0 };
        }
        pen
    }

    #[allow(clippy::too_many_arguments)]
    fn glyph(
        &mut self,
        face: FaceRef,
        ch: char,
        g: &Glyph,
        x: f32,
        y: f32,
        color: [f32; 4],
        italic: bool,
    ) {
        if g.rect[2] == 0 || g.rect[3] == 0 {
            return;
        }
        let slant = |g: &Glyph| if italic { g.slant() } else { [0.0; 2] };
        let unihex = face.is_unihex(ch);
        if unihex && self.gui_textures {
            let [x0, y0, w, h] = g.rect;
            self.quad_from(
                x,
                y + g.y_off,
                g.draw_w,
                g.draw_h,
                x0 as f32,
                y0 as f32,
                (x0 + w) as f32,
                (y0 + h) as f32,
                color,
                slant(g),
                Source::Unihex,
            );
            return;
        }
        let g = if unihex {
            self.atlas.font.missing_glyph()
        } else {
            *g
        };
        let r = self.atlas.glyph_region(g.rect);
        let (u0, v0) = (r.x as f32, r.y as f32);
        self.quad(
            x,
            y + g.y_off,
            g.draw_w,
            g.draw_h,
            u0,
            v0,
            u0 + r.w as f32,
            v0 + r.h as f32,
            color,
            slant(&g),
        );
    }

    fn shuffle(&mut self, face: FaceRef, ch: char) -> char {
        if ch == ' ' {
            return ch;
        }
        let pool = face.same_width_chars(ch);
        if pool.is_empty() {
            return ch;
        }
        let i = (self.next_rand() as usize) % pool.len();
        pool[i]
    }

    pub fn item_icon(&mut self, id: &str, x: f32, y: f32) {
        if id.is_empty() {
            return;
        }
        let target_px = ITEM_SIZE * self.scale;
        let Some(tier) = self.atlas.item_tier(id, target_px, self.gui_textures) else {
            match crate::items::potions::parse_tint_key(id) {
                Some((item, color)) => self.potion_layers(item, color, x, y),
                None => {
                    self.runtime_icon(id, crate::blockentities::banner::key_item(id), x, y, None)
                }
            }
            return;
        };
        self.item_tier_quad(tier, x, y, [1.0; 4]);
    }

    fn item_tier_quad(&mut self, (r, paged): (Region, bool), x: f32, y: f32, color: [f32; 4]) {
        let source = if paged {
            Source::IconPages
        } else {
            Source::Atlas
        };
        let (u0, v0) = (r.x as f32, r.y as f32);
        self.quad_from(
            x,
            y,
            ITEM_SIZE,
            ITEM_SIZE,
            u0,
            v0,
            u0 + r.w as f32,
            v0 + r.h as f32,
            color,
            [0.0; 2],
            source,
        );
    }

    pub fn stack_icon(&mut self, stack: &SlotStack, x: f32, y: f32) {
        let use_ = ItemUse {
            owner: self.owner_at(x, y),
            ..stack.item_use()
        };
        self.stack_icon_as(stack, x, y, use_);
    }

    pub fn owner_at(&self, x: f32, y: f32) -> Option<Owner> {
        self.item_owner.map(|owner| Owner {
            seed: x as i32 + y as i32 * 256,
            ..owner
        })
    }

    pub fn stack_icon_as(&mut self, stack: &SlotStack, x: f32, y: f32, use_: ItemUse) {
        if use_.bundle_selected
            && let Some(inner) = stack.bundle_selected_item()
            && let Some((back, front)) = self
                .item_icon_tree_leaf(stack.model_id(), &use_)
                .and_then(|l| l.bundle_open.clone())
            && [&back, &front]
                .iter()
                .all(|path| self.atlas.item_for_size(path, 0.0).is_some())
        {
            self.item_icon_glint(&back, x, y, stack.glint);
            let inner_use = ItemUse {
                owner: use_.owner,
                ..inner.item_use()
            };
            self.stack_icon_as(inner, x, y, inner_use);
            self.item_icon_glint(&front, x, y, stack.glint);
            return;
        }
        self.item_icon_for(
            &stack.model_key(),
            stack.model_id(),
            use_,
            x,
            y,
            stack.glint,
        );
    }

    fn item_icon_tree_leaf(
        &self,
        item: &str,
        use_: &ItemUse,
    ) -> Option<&crate::items::dispatch::Leaf> {
        let atlas = self.atlas;
        let tree = atlas.item_tree(item)?;
        Some(tree.leaf(tree.eval("gui", use_, &self.item_world)))
    }

    pub fn item_icon_for(
        &mut self,
        key: &str,
        item: &str,
        use_: ItemUse,
        x: f32,
        y: f32,
        glint: bool,
    ) {
        let atlas = self.atlas;
        let mut custom = false;
        let mut stand_in = "";
        let layered = key != item;
        let leaf = atlas.item_definition(item).map(|definition| {
            let picked = definition.tree.pick("gui", &use_, &self.item_world);
            let leaf = definition.tree.leaf(picked.0);
            custom = picked != definition.plain;
            stand_in = if layered || !(leaf.runtime || picked.1 != 0) {
                item
            } else {
                ""
            };
            (picked, leaf.icon.as_deref())
        });
        let bare = matches!(leaf, Some((_, Some(path))) if !path.contains('/'));
        if let Some(((_, 0), Some(path))) = leaf
            && !bare
            && !layered
            && atlas.item_for_size(path, 0.0).is_some()
        {
            self.item_icon_glint(path, x, y, glint);
            return;
        }
        let folder = item.contains('/');
        let baked = !folder && atlas.item_for_size(item, 0.0).is_some();
        match leaf {
            Some(((index, state), _)) if bare || !baked || custom => {
                let mut name = std::mem::take(&mut self.leaf_key);
                write_leaf_key(&mut name, key, index, state);
                self.glint = glint;
                self.runtime_icon(&name, stand_in, x, y, Some(&use_));
                self.glint = false;
                self.leaf_key = name;
            }
            None if !layered && folder => self.item_icon_glint(&format!("{item}@"), x, y, glint),
            _ => self.item_icon_glint(key, x, y, glint),
        }
    }

    pub fn item_icon_glint(&mut self, id: &str, x: f32, y: f32, glint: bool) {
        self.glint = glint;
        self.item_icon(id, x, y);
        self.glint = false;
    }

    fn potion_layers(&mut self, item: &str, color: u32, x: f32, y: f32) {
        use crate::items::potions::layer_key;

        let target_px = ITEM_SIZE * self.scale;
        let mut drew = false;
        for layer in 0..2 {
            let Some(tier) =
                self.atlas
                    .item_tier(&layer_key(item, layer), target_px, self.gui_textures)
            else {
                continue;
            };
            let tint = if layer == 0 {
                unpack(0xFF00_0000 | color)
            } else {
                [1.0; 4]
            };
            self.item_tier_quad(tier, x, y, tint);
            drew = true;
        }
        if !drew {
            self.fill(x, y, ITEM_SIZE, ITEM_SIZE, 0xFFFF_00FF);
        }
    }

    fn runtime_icon(&mut self, key: &str, stand_in: &str, x: f32, y: f32, use_: Option<&ItemUse>) {
        let target_px = ITEM_SIZE * self.scale;
        let edge = crate::items::icons::model_tier(target_px);

        let look = || use_.map(|use_| ItemState::of(use_, &self.item_world));
        if let Some(slot) = crate::gui::banner_icons::slot(key, edge, look)
            && let Some(r) = self.atlas.banner_icon(slot)
        {
            let r = Region {
                w: edge,
                h: edge,
                ..r
            };
            self.region_part(
                r,
                0.0,
                0.0,
                edge as f32,
                edge as f32,
                x,
                y,
                ITEM_SIZE,
                ITEM_SIZE,
                [1.0; 4],
            );
            return;
        }

        if let Some(tier) = self.atlas.item_tier(stand_in, target_px, self.gui_textures) {
            self.item_tier_quad(tier, x, y, [1.0; 4]);
        }
    }

    pub fn item_decorations(&mut self, x: f32, y: f32, count: u8, damage: u16, max_damage: u16) {
        self.item_decorations_colored(x, y, count, damage, max_damage, 0xFFFFFF);
    }

    pub fn item_bar(&mut self, x: f32, y: f32, width: f32, rgb: u32) {
        self.fill(x + 2.0, y + 13.0, 13.0, 2.0, 0xFF00_0000);
        self.fill(x + 2.0, y + 13.0, width, 1.0, 0xFF00_0000 | rgb);
    }

    pub fn item_decorations_colored(
        &mut self,
        x: f32,
        y: f32,
        count: u8,
        damage: u16,
        max_damage: u16,
        count_color: u32,
    ) {
        if max_damage > 0 && damage > 0 {
            let frac = 1.0 - (damage as f32 / max_damage as f32).clamp(0.0, 1.0);
            let bar = (frac * 13.0).round().max(0.0);
            self.item_bar(x, y, bar, bar_color(damage, max_damage));
        }
        if count > 1 {
            let digits = Digits::new(count as u32);
            let s = digits.as_str();
            let w = self.atlas.font.width_str(s);
            self.text_plain(s, x + 17.0 - w, y + 9.0, count_color, true);
        }
    }

    pub fn item_cooldown(&mut self, x: f32, y: f32, frac: u8) {
        if frac == 0 {
            return;
        }
        let p = frac as f32 / 255.0;
        let top = (16.0 * (1.0 - p)).floor();
        let height = (16.0 * p).ceil();
        self.fill(x, y + top, 16.0, height, 0x7FFF_FFFF);
    }

    pub fn skin_face(
        &mut self,
        face: &str,
        hat: Option<&str>,
        x: f32,
        y: f32,
        size: f32,
        flip: bool,
    ) {
        self.sprite_flipped(face, x, y, size, size, flip);
        if let Some(hat) = hat {
            self.sprite_flipped(hat, x, y, size, size, flip);
        }
    }

    fn sprite_flipped(&mut self, name: &str, x: f32, y: f32, w: f32, h: f32, flip_v: bool) {
        let Some(sp) = self.atlas.sprite(name).copied() else {
            self.fill(x, y, w, h, 0xFFFF_00FF);
            return;
        };
        self.atlas_region_flipped(sp.region, x, y, w, h, flip_v);
    }

    pub fn atlas_region_flipped(
        &mut self,
        r: Region,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        flip_v: bool,
    ) {
        let (u0, u1) = (r.x as f32, (r.x + r.w) as f32);
        let (v0, v1) = (r.y as f32, (r.y + r.h) as f32);
        let (v0, v1) = if flip_v { (v1, v0) } else { (v0, v1) };
        self.quad(x, y, w, h, u0, v0, u1, v1, [1.0; 4], [0.0; 2]);
    }

    pub fn region(&mut self, r: Region, x: f32, y: f32, w: f32, h: f32) {
        self.region_part(r, 0.0, 0.0, r.w as f32, r.h as f32, x, y, w, h, [1.0; 4]);
    }

    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    pub fn region_tinted(&mut self, r: Region, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        self.region_part(
            r,
            0.0,
            0.0,
            r.w as f32,
            r.h as f32,
            x,
            y,
            w,
            h,
            unpack(argb),
        );
    }

    pub fn slot_highlight_back(&mut self, x: f32, y: f32) {
        self.sprite(
            "container/slot_highlight_back",
            x - 4.0,
            y - 4.0,
            24.0,
            24.0,
        );
    }

    pub fn slot_highlight_front(&mut self, x: f32, y: f32) {
        self.sprite(
            "container/slot_highlight_front",
            x - 4.0,
            y - 4.0,
            24.0,
            24.0,
        );
    }

    pub fn slot_highlight(&mut self, x: f32, y: f32) {
        self.slot_highlight_back(x, y);
        self.slot_highlight_front(x, y);
    }

    pub fn rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, argb: u32) {
        self.rounded_rect_corners(x, y, w, h, r, CORNERS_ALL, argb);
    }

    pub fn rounded_rect_corners(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        corners: u8,
        argb: u32,
    ) {
        if w <= 0.0 || h <= 0.0 || argb >> 24 == 0 {
            return;
        }
        let color = unpack(argb);
        let r = r.clamp(0.0, w.min(h) * 0.5);
        if r <= 0.0 || corners == 0 {
            self.fill_linear(x, y, w, h, color);
            return;
        }
        self.fill_linear(x + r, y, w - 2.0 * r, h, color);
        self.fill_linear(x, y + r, r, h - 2.0 * r, color);
        self.fill_linear(x + w - r, y + r, r, h - 2.0 * r, color);

        let geom = [
            (x + r, y + r, x, y),
            (x + w - r, y + r, x + w - r, y),
            (x + w - r, y + h - r, x + w - r, y + h - r),
            (x + r, y + h - r, x, y + h - r),
        ];
        for (q, &(cx, cy, bx, by)) in geom.iter().enumerate() {
            if corners & (1 << q) != 0 {
                self.corner_fan(cx, cy, r, q, color, bx, by);
            } else {
                self.fill_linear(bx, by, r, r, color);
            }
        }
    }

    #[allow(clippy::too_many_arguments, reason = "one private geometry helper")]
    fn corner_fan(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        q: usize,
        color: [f32; 4],
        bx: f32,
        by: f32,
    ) {
        if let Some([x0, y0, x1, y1]) = self.clip {
            let outside = cx + r <= x0 || cy + r <= y0 || cx - r >= x1 || cy - r >= y1;
            if outside {
                return;
            }
            if cx - r < x0 || cy - r < y0 || cx + r > x1 || cy + r > y1 {
                self.fill_linear(bx, by, r, r, color);
                return;
            }
        }

        let white = self.atlas.white;
        let uv = self.atlas.uv(white.x as f32 + 0.5, white.y as f32 + 0.5);
        let solid = (r - CORNER_FEATHER).max(0.0);
        let mut faded = color;
        faded[3] = 0.0;

        let base = self.positions.len() as u32;
        let centre = self.place(cx, cy);
        self.positions.push(centre);
        self.uvs.push(uv);
        self.colors.push(color);
        for (radius, ramp) in [(solid, false), (r, true)] {
            for i in 0..=CORNER_SEGMENTS {
                let [ux, uy] = rotate_quadrant(ARC[i], q);
                let v = self.place(cx + ux * radius, cy + uy * radius);
                self.positions.push(v);
                self.uvs.push(uv);
                let end = i == 0 || i == CORNER_SEGMENTS;
                self.colors.push(if ramp && !end { faded } else { color });
            }
        }

        let inner = base + 1;
        let outer = inner + CORNER_SEGMENTS as u32 + 1;
        for i in 0..CORNER_SEGMENTS as u32 {
            self.push_tris(&[
                [base, inner + i, inner + i + 1],
                [inner + i, outer + i, inner + i + 1],
                [inner + i + 1, outer + i, outer + i + 1],
            ]);
        }
    }

    #[cfg(feature = "click_gui")]
    pub fn arc_band(
        &mut self,
        cx: f32,
        cy: f32,
        radii: [f32; 2],
        angles: [f32; 2],
        gap: f32,
        colors: [u32; 2],
    ) {
        let (r0, r1) = (radii[0].max(0.0), radii[1]);
        let sweep = angles[1] - angles[0];
        if r1 <= r0 || sweep <= 0.0 || colors.iter().all(|c| c >> 24 == 0) {
            return;
        }
        let feather = (1.0 / (self.scale * self.xform.0).max(1e-3)).min((r1 - r0) / 2.0);
        let inner_alpha = if r0 > 0.0 { 0.0 } else { 1.0 };
        let rows: [(f32, f32); ARC_ROWS] = [
            (r0, inner_alpha),
            (r0 + feather, 1.0),
            (r1 - feather, 1.0),
            (r1, 0.0),
        ];

        let steps = (sweep * r1 / (8.0 * r1 * ARC_SAGITTA).sqrt())
            .ceil()
            .clamp(1.0, 128.0) as u32;
        let closed = sweep >= std::f32::consts::TAU - 1e-4;
        let side = |t: f32| (!closed).then_some((gap / 2.0, t, 0.0));
        let inset = if closed { 0.0 } else { gap / 2.0 + feather };
        let columns = side(0.0)
            .into_iter()
            .chain((0..=steps).map(|i| (inset, i as f32 / steps as f32, 1.0)))
            .chain(side(1.0));

        let white = self.atlas.white;
        let uv = self.atlas.uv(white.x as f32 + 0.5, white.y as f32 + 0.5);
        let [inner, outer] = colors.map(unpack);
        let base = self.positions.len() as u32;
        let mut count = 0;
        for (inset, t, side_alpha) in columns {
            for (r, row_alpha) in rows {
                let back = (inset / r.max(1e-3)).min(1.0).asin().min(sweep / 2.0);
                let (sin, cos) = (angles[0] + back + t * (sweep - 2.0 * back)).sin_cos();
                let position = self.place(cx + r * sin, cy - r * cos);
                let out = (r - r0) / (r1 - r0);
                let mut color: [f32; 4] =
                    std::array::from_fn(|i| inner[i] + (outer[i] - inner[i]) * out);
                color[3] *= row_alpha * side_alpha;
                self.positions.push(position);
                self.uvs.push(uv);
                self.colors.push(color);
            }
            count += 1;
        }
        let rows = ARC_ROWS as u32;
        for column in 1..count {
            for row in 1..rows {
                let here = base + column * rows + row;
                let before = here - rows;
                self.push_tris(&[[before - 1, before, here], [before - 1, here, here - 1]]);
            }
        }
    }

    pub fn fit<'s>(&self, s: &'s str, w: f32) -> std::borrow::Cow<'s, str> {
        const ELLIPSIS: &str = "...";
        let font = &self.atlas.font;
        if font.width_str(s) <= w {
            return std::borrow::Cow::Borrowed(s);
        }
        let room = w - font.width_str(ELLIPSIS);
        let mut used = 0.0;
        let mut end = 0;
        for (i, c) in s.char_indices() {
            used += font.advance(c, false);
            if used > room {
                break;
            }
            end = i + c.len_utf8();
        }
        std::borrow::Cow::Owned(format!("{}{ELLIPSIS}", &s[..end]))
    }

    pub fn span_plain(&mut self, span: &Span, x: f32, y: f32, rgb: u32, shadow: bool) -> f32 {
        let font = span.style.font;
        let style = Style {
            color: rgb,
            font,
            shadow: span.style.shadow,
            ..Style::default()
        };
        let behind = style.shadow_argb(shadow, 255);
        if behind >> 24 != 0 {
            self.glyph_run(
                &span.text,
                font,
                x + 1.0,
                y + 1.0,
                unpack(behind),
                false,
                false,
                false,
            );
        }
        self.glyph_run(
            &span.text,
            font,
            x,
            y,
            unpack(0xFF00_0000 | rgb),
            false,
            false,
            false,
        )
    }

    pub fn text_plain(&mut self, s: &str, x: f32, y: f32, argb_rgb: u32, shadow: bool) -> f32 {
        if shadow {
            self.plain_run(s, x + 1.0, y + 1.0, Style::shadow_color(argb_rgb));
        }
        self.plain_run(s, x, y, argb_rgb)
    }

    fn plain_run(&mut self, s: &str, x: f32, y: f32, rgb: u32) -> f32 {
        self.glyph_run(
            s,
            font_id::DEFAULT,
            x,
            y,
            unpack(0xFF00_0000 | rgb),
            false,
            false,
            false,
        )
    }

    pub fn outline(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        self.fill(x, y, w, 1.0, argb);
        self.fill(x, y + h - 1.0, w, 1.0, argb);
        self.fill(x, y + 1.0, 1.0, h - 2.0, argb);
        self.fill(x + w - 1.0, y + 1.0, 1.0, h - 2.0, argb);
    }
}

pub fn argb(alpha: f32, rgb: u32) -> u32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
    (a << 24) | (rgb & 0x00FF_FFFF)
}

#[cfg(feature = "click_gui")]
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let channel = |shift: u32| {
        let (x, y) = (((a >> shift) & 0xFF) as f32, ((b >> shift) & 0xFF) as f32);
        ((x + (y - x) * t).round() as u32) << shift
    };
    channel(24) | channel(16) | channel(8) | channel(0)
}

pub fn white(alpha: f32) -> u32 {
    (crate::util::mth::as_8bit_channel(alpha) << 24) | 0x00FF_FFFF
}

pub fn unpack(argb: u32) -> [f32; 4] {
    let [r, g, b, _] = rgb_to_linear(argb);
    [r, g, b, (argb >> 24) as f32 / 255.0]
}

pub fn bar_color(damage: u16, max_damage: u16) -> u32 {
    let frac = 1.0 - (damage as f32 / max_damage.max(1) as f32).clamp(0.0, 1.0);
    hsv_to_rgb(frac / 3.0, 1.0, 1.0)
}

pub(in crate::gui) fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - f * s);
    let t = v * (1.0 - (1.0 - f) * s);
    let (r, g, b) = match (i as i32) % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    ((r * 255.0) as u32) << 16 | ((g * 255.0) as u32) << 8 | (b * 255.0) as u32
}
