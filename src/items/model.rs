use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use bevy::math::{Mat3, Vec3};

use super::frames::TexFrames;
use super::json::Json;
use super::raster;
use crate::blocks::direction::Direction;
use crate::renderer::atlas_meta::{AnimLayout, FrameRect, SpriteLayout, parse_meta};

pub const DOWN: usize = Direction::Down.index();
pub const UP: usize = Direction::Up.index();
pub const NORTH: usize = Direction::North.index();
pub const SOUTH: usize = Direction::South.index();
pub const WEST: usize = Direction::West.index();
pub const EAST: usize = Direction::East.index();

pub const DIR_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

pub const DIR_SHADE: [f32; 6] = [0.5, 1.0, 0.8, 0.8, 0.6, 0.6];

pub fn dir_by_name(name: &str) -> Option<usize> {
    DIR_NAMES.iter().position(|n| *n == name)
}

pub(crate) const FACE_CORNERS: [[[bool; 3]; 4]; 6] = [
    [
        [false, false, true],
        [false, false, false],
        [true, false, false],
        [true, false, true],
    ],
    [
        [false, true, false],
        [false, true, true],
        [true, true, true],
        [true, true, false],
    ],
    [
        [true, true, false],
        [true, false, false],
        [false, false, false],
        [false, true, false],
    ],
    [
        [false, true, true],
        [false, false, true],
        [true, false, true],
        [true, true, true],
    ],
    [
        [false, true, false],
        [false, false, false],
        [false, false, true],
        [false, true, true],
    ],
    [
        [true, true, true],
        [true, false, true],
        [true, false, false],
        [true, true, false],
    ],
];

pub fn face_positions(from: [f32; 3], to: [f32; 3], dir: usize) -> [[f32; 3]; 4] {
    let mut out = [[0.0f32; 3]; 4];
    for (v, sel) in out.iter_mut().zip(FACE_CORNERS[dir].iter()) {
        for axis in 0..3 {
            v[axis] = if sel[axis] { to[axis] } else { from[axis] };
        }
    }
    out
}

pub fn default_face_uv(from: [f32; 3], to: [f32; 3], dir: usize) -> [f32; 4] {
    match dir {
        DOWN => [from[0], 16.0 - to[2], to[0], 16.0 - from[2]],
        UP => [from[0], from[2], to[0], to[2]],
        NORTH => [16.0 - to[0], 16.0 - to[1], 16.0 - from[0], 16.0 - from[1]],
        SOUTH => [from[0], 16.0 - to[1], to[0], 16.0 - from[1]],
        WEST => [from[2], 16.0 - to[1], to[2], 16.0 - from[1]],
        _ => [16.0 - to[2], 16.0 - to[1], 16.0 - from[2], 16.0 - from[1]],
    }
}

pub fn corner_uv(uv: [f32; 4], quadrant: u8, index: usize) -> [f32; 2] {
    let i = (index + quadrant as usize) & 3;
    let u = if i == 0 || i == 1 { uv[0] } else { uv[2] };
    let v = if i == 0 || i == 3 { uv[1] } else { uv[3] };
    [u, v]
}

#[derive(Debug, Clone, Copy)]
pub struct ElemRot {
    pub origin: [f32; 3],
    pub turn: Turn,
}

#[derive(Debug, Clone, Copy)]
pub enum Turn {
    Axis {
        axis: usize,
        angle: f32,
        rescale: bool,
    },
    Matrix(Mat3),
}

impl Turn {
    fn euler([x, y, z]: [f32; 3], rescale: bool) -> Turn {
        let mut matrix = Mat3::from_rotation_z(z.to_radians())
            * Mat3::from_rotation_y(y.to_radians())
            * Mat3::from_rotation_x(x.to_radians());
        if rescale {
            for axis in [&mut matrix.x_axis, &mut matrix.y_axis, &mut matrix.z_axis] {
                let longest = axis.abs().max_element();
                *axis /= longest;
            }
        }
        Turn::Matrix(matrix)
    }
}

impl ElemRot {
    fn parse(node: &Json) -> Option<ElemRot> {
        let rescale = node.get("rescale").and_then(Json::as_bool).unwrap_or(false);
        let turn = if node.get("axis").is_some() || node.get("angle").is_some() {
            let axis = match node.get("axis").and_then(Json::as_str)? {
                "x" => 0,
                "y" => 1,
                _ => 2,
            };
            Turn::Axis {
                axis,
                angle: node.get("angle").and_then(Json::as_f32).unwrap_or(0.0),
                rescale,
            }
        } else {
            let angles = ["x", "y", "z"].map(|key| node.get(key));
            if angles.iter().all(Option::is_none) {
                return None;
            }
            Turn::euler(
                angles.map(|angle| angle.and_then(Json::as_f32).unwrap_or(0.0)),
                rescale,
            )
        };
        Some(ElemRot {
            origin: node
                .get("origin")
                .and_then(Json::as_vec3)
                .unwrap_or([8.0; 3]),
            turn,
        })
    }

    pub fn apply(&self, corners: &mut [[f32; 3]; 4]) {
        let origin = self.origin.map(|c| c / 16.0);
        for p in corners {
            *p = match self.turn {
                Turn::Axis {
                    axis,
                    angle,
                    rescale,
                } => raster::rotate_axis(*p, origin, axis, angle, rescale),
                Turn::Matrix(matrix) => {
                    let origin = Vec3::from(origin);
                    (matrix * (Vec3::from(*p) - origin) + origin).to_array()
                }
            };
        }
    }

    pub fn face_dir(&self, corners: &[[f32; 3]; 4], dir: usize) -> usize {
        match self.turn {
            Turn::Axis { .. } => dir,
            Turn::Matrix(_) => closest_dir(corner_normal(corners)),
        }
    }
}

pub(crate) fn corner_normal(corners: &[[f32; 3]; 4]) -> [f32; 3] {
    let [a, b, c] = [corners[0], corners[1], corners[2]].map(Vec3::from);
    (b - a).cross(c - a).to_array()
}

fn closest_dir(normal: [f32; 3]) -> usize {
    let mut best = (UP, 0.0);
    for dir in Direction::ALL {
        let along = Vec3::from(normal).dot(Vec3::from(dir.normal()));
        if along > best.1 {
            best = (dir.index(), along);
        }
    }
    best.0
}

#[derive(Debug, Clone)]
pub struct FaceDef {
    pub dir: usize,
    pub texture: String,
    pub uv: Option<[f32; 4]>,
    pub quadrant: u8,
    pub tint: i32,
    pub cull: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct Elem {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rotation: Option<ElemRot>,
    pub shade_override: Option<usize>,
    pub light_emission: u8,
    pub faces: Vec<FaceDef>,
}

#[derive(Debug, Clone, Copy)]
pub struct Transform {
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub scale: [f32; 3],
}

impl Transform {
    pub const NONE: Transform = Transform {
        rotation: [0.0; 3],
        translation: [0.0; 3],
        scale: [1.0; 3],
    };

    fn parse(node: &Json) -> Transform {
        let rotation = node
            .get("rotation")
            .and_then(Json::as_vec3)
            .unwrap_or([0.0; 3]);
        let mut translation = node
            .get("translation")
            .and_then(Json::as_vec3)
            .unwrap_or([0.0; 3]);
        for t in translation.iter_mut() {
            *t = (*t * 0.0625).clamp(-5.0, 5.0);
        }
        let mut scale = node
            .get("scale")
            .and_then(Json::as_vec3)
            .unwrap_or([1.0; 3]);
        for s in scale.iter_mut() {
            *s = s.clamp(-4.0, 4.0);
        }
        Transform {
            rotation,
            translation,
            scale,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DisplayContext {
    ThirdPersonLeftHand,
    ThirdPersonRightHand,
    FirstPersonLeftHand,
    FirstPersonRightHand,
    Head,
    Gui,
    Ground,
    Fixed,
    OnShelf,
}

impl DisplayContext {
    pub const ALL: [DisplayContext; 9] = [
        DisplayContext::ThirdPersonLeftHand,
        DisplayContext::ThirdPersonRightHand,
        DisplayContext::FirstPersonLeftHand,
        DisplayContext::FirstPersonRightHand,
        DisplayContext::Head,
        DisplayContext::Gui,
        DisplayContext::Ground,
        DisplayContext::Fixed,
        DisplayContext::OnShelf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            DisplayContext::ThirdPersonLeftHand => "thirdperson_lefthand",
            DisplayContext::ThirdPersonRightHand => "thirdperson_righthand",
            DisplayContext::FirstPersonLeftHand => "firstperson_lefthand",
            DisplayContext::FirstPersonRightHand => "firstperson_righthand",
            DisplayContext::Head => "head",
            DisplayContext::Gui => "gui",
            DisplayContext::Ground => "ground",
            DisplayContext::Fixed => "fixed",
            DisplayContext::OnShelf => "on_shelf",
        }
    }

    pub fn parse(name: &str) -> Option<DisplayContext> {
        DisplayContext::ALL
            .into_iter()
            .find(|ctx| ctx.name() == name)
    }

    pub fn right_hand_of(self) -> Option<DisplayContext> {
        match self {
            DisplayContext::ThirdPersonLeftHand => Some(DisplayContext::ThirdPersonRightHand),
            DisplayContext::FirstPersonLeftHand => Some(DisplayContext::FirstPersonRightHand),
            _ => None,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct DisplayTransforms([Option<Transform>; 9]);

impl DisplayTransforms {
    pub fn get(&self, ctx: DisplayContext) -> Option<Transform> {
        self.0[ctx.index()]
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }

    pub fn for_context(&self, ctx: DisplayContext) -> Transform {
        self.get(ctx)
            .or_else(|| ctx.right_hand_of().and_then(|right| self.get(right)))
            .unwrap_or(Transform::NONE)
    }

    fn set_if_absent(&mut self, ctx: DisplayContext, transform: impl FnOnce() -> Transform) {
        let slot = &mut self.0[ctx.index()];
        if slot.is_none() {
            *slot = Some(transform());
        }
    }
}

#[derive(Debug)]
pub struct Resolved {
    pub textures: HashMap<String, String>,
    pub elements: Vec<Elem>,
    pub gui: Option<Transform>,
    pub display: DisplayTransforms,
    pub generated: bool,
    pub ambient_occlusion: bool,
}

impl Default for Resolved {
    fn default() -> Self {
        Self {
            textures: HashMap::new(),
            elements: Vec::new(),
            gui: None,
            display: DisplayTransforms::default(),
            generated: false,
            ambient_occlusion: true,
        }
    }
}

impl Resolved {
    pub fn texture_path(&self, reference: &str) -> Option<String> {
        let mut name = reference.strip_prefix('#').unwrap_or(reference);
        for _ in 0..8 {
            let value = self.textures.get(name)?;
            match value.strip_prefix('#') {
                Some(next) => name = next,
                None => return Some(asset_id(value).to_string()),
            }
        }
        None
    }
}

pub fn strip_namespace(name: &str) -> &str {
    name.split_once(':').map(|(_, rest)| rest).unwrap_or(name)
}

pub(crate) fn path_or<'a>(id: Option<&'a str>, default: &'a str) -> &'a str {
    id.map_or(default, strip_namespace)
}

fn cached<T: Clone>(map: &Mutex<HashMap<String, T>>, key: &str, make: impl FnOnce() -> T) -> T {
    if let Some(hit) = map.lock().unwrap().get(key) {
        return hit.clone();
    }
    let made = make();
    map.lock().unwrap().insert(key.to_string(), made.clone());
    made
}

pub fn asset_id(name: &str) -> &str {
    match name.split_once(':') {
        Some(("" | crate::util::identifier::DEFAULT_NAMESPACE, path)) => path,
        _ => name,
    }
}

fn in_folder(folder: &str, id: &str) -> String {
    match id.split_once(':') {
        Some((namespace, path)) => format!("{namespace}:{folder}/{path}"),
        None => format!("{folder}/{id}"),
    }
}

fn climbs(path: &str) -> bool {
    path.split(['/', '\\', ':']).any(|part| part == "..")
}

pub struct Tex {
    pub w: u32,
    pub h: u32,
    pub px: Vec<[u8; 4]>,
    pub layout: Option<Box<AnimLayout>>,
}

impl Tex {
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let x = x.min(self.w.saturating_sub(1));
        let y = y.min(self.h.saturating_sub(1));
        self.px[(y * self.w + x) as usize]
    }

    pub fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        let x = (u * self.w as f32).floor().clamp(0.0, self.w as f32 - 1.0) as u32;
        let y = (v * self.h as f32).floor().clamp(0.0, self.h as f32 - 1.0) as u32;
        self.get(x, y)
    }
}

pub struct Assets {
    root: PathBuf,
    files: Mutex<HashMap<String, Option<Arc<Json>>>>,
    models: Mutex<HashMap<String, Arc<Resolved>>>,
    textures: Mutex<HashMap<String, Option<Arc<Tex>>>>,
    frames: Mutex<HashMap<String, Option<Arc<TexFrames>>>>,
    permutations: std::sync::OnceLock<Box<[Permutations]>>,
    base: bool,
}

struct Permutations {
    textures: Vec<String>,
    key: String,
    permutations: Vec<(String, String)>,
    separator: String,
}

impl Assets {
    pub fn new(root: &Path) -> Assets {
        Assets {
            root: root.to_path_buf(),
            files: Mutex::new(HashMap::new()),
            models: Mutex::new(HashMap::new()),
            textures: Mutex::new(HashMap::new()),
            frames: Mutex::new(HashMap::new()),
            permutations: std::sync::OnceLock::new(),
            base: false,
        }
    }

    pub fn base(root: &Path) -> Assets {
        Assets {
            base: true,
            ..Assets::new(root)
        }
    }

    fn read_permutations(&self) -> Box<[Permutations]> {
        let mut out = Vec::new();
        for text in crate::platform::assets::read_stack(self.root.join("atlases/items.json")) {
            let Some(doc) = Json::parse(&text) else {
                continue;
            };
            let id = |json: &Json| json.as_str().map(|s| asset_id(s).to_string());
            for source in doc.get("sources").map(Json::arr).unwrap_or_default() {
                let kind = source
                    .get("type")
                    .and_then(Json::as_str)
                    .map(strip_namespace);
                if kind != Some("paletted_permutations") {
                    continue;
                }
                let Some(key) = source.get("palette_key").and_then(id) else {
                    continue;
                };
                let permutations = match source.get("permutations") {
                    Some(Json::Obj(entries)) => entries
                        .iter()
                        .filter_map(|(suffix, palette)| Some((suffix.clone(), id(palette)?)))
                        .collect(),
                    _ => Vec::new(),
                };
                out.push(Permutations {
                    textures: source
                        .get("textures")
                        .map(Json::arr)
                        .unwrap_or_default()
                        .iter()
                        .filter_map(id)
                        .collect(),
                    key,
                    permutations,
                    separator: source
                        .get("separator")
                        .and_then(Json::as_str)
                        .unwrap_or("_")
                        .to_string(),
                });
            }
        }
        out.into_boxed_slice()
    }

    fn permuted(&self, path: &str) -> Option<Tex> {
        let sources = self.permutations.get_or_init(|| self.read_permutations());
        let (base, key, palette) = sources.iter().find_map(|source| {
            source.textures.iter().find_map(|texture| {
                let suffix = path
                    .strip_prefix(texture.as_str())?
                    .strip_prefix(source.separator.as_str())?;
                let (_, palette) = source
                    .permutations
                    .iter()
                    .find(|(name, _)| name == suffix)?;
                Some((texture, &source.key, palette))
            })
        })?;
        let (base, key, values) = (
            self.texture(base)?,
            self.texture(&in_folder("palettes", key))?,
            self.texture(&in_folder("palettes", palette))?,
        );
        if key.px.len() != values.px.len() {
            return None;
        }
        let rgb = |p: [u8; 4]| [p[0], p[1], p[2]];
        let px = base
            .px
            .iter()
            .map(|&pixel| {
                if pixel[3] == 0 {
                    return pixel;
                }
                let value = key
                    .px
                    .iter()
                    .zip(&values.px)
                    .find(|(k, _)| k[3] != 0 && rgb(**k) == rgb(pixel))
                    .map_or([pixel[0], pixel[1], pixel[2], 255], |(_, v)| *v);
                let alpha = (u32::from(pixel[3]) * u32::from(value[3]) / 255) as u8;
                [value[0], value[1], value[2], alpha]
            })
            .collect();
        Some(Tex {
            w: base.w,
            h: base.h,
            px,
            layout: None,
        })
    }

    pub fn item(&self, id: &str) -> Option<Arc<Json>> {
        self.json(&format!("{}.json", in_folder("items", id)))
    }

    pub(super) fn item_uncached(&self, id: &str) -> Option<Json> {
        self.read_json(&format!("{}.json", in_folder("items", id)))
    }

    pub fn json(&self, relative: &str) -> Option<Arc<Json>> {
        cached(&self.files, relative, || {
            self.read_json(relative).map(Arc::new)
        })
    }

    fn read_json(&self, relative: &str) -> Option<Json> {
        let text = if climbs(relative) {
            None
        } else if let Some((namespace, rest)) = relative.split_once(':') {
            (!self.base)
                .then(|| crate::platform::assets::read_namespaced_to_string(namespace, rest))
                .flatten()
        } else if self.base {
            crate::platform::assets::read_to_string_base(self.root.join(relative))
        } else {
            crate::platform::assets::read_to_string(self.root.join(relative))
        };
        text.and_then(|text| Json::parse(&text))
    }

    pub fn texture(&self, path: &str) -> Option<Arc<Tex>> {
        cached(&self.textures, path, || {
            self.decode_texture(path).map(Arc::new)
        })
    }

    fn decode_texture(&self, path: &str) -> Option<Tex> {
        if climbs(path) {
            return None;
        }
        let file = format!("{}.png", in_folder("textures", path));
        let Some(img) = self.open_png(&file) else {
            return self.permuted(path);
        };
        let (w, h) = (img.width(), img.height());
        if w == 0 || h == 0 {
            return None;
        }
        let metadata: Option<Cow<'_, [u8]>> = match file.split_once(':') {
            Some((namespace, rest)) => {
                crate::platform::assets::read_namespaced_metadata(namespace, rest).map(Cow::Owned)
            }
            None => crate::platform::assets::read_metadata(self.root.join(&file)),
        };
        let layout = metadata
            .and_then(|bytes| parse_meta(&bytes))
            .map(|meta| SpriteLayout::of(Some(&meta), w, h));
        let rect = layout
            .as_ref()
            .and_then(SpriteLayout::first_rect)
            .unwrap_or(FrameRect {
                x: 0,
                y: 0,
                w,
                h: if h > w && h % w == 0 { w } else { h },
            });
        let mut px = Vec::with_capacity((rect.w * rect.h) as usize);
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                px.push(img.get_pixel(x, y).0);
            }
        }
        let layout = match layout {
            Some(SpriteLayout::Animated(layout)) => Some(Box::new(layout)),
            _ => None,
        };
        Some(Tex {
            w: rect.w,
            h: rect.h,
            px,
            layout,
        })
    }

    fn open_png(&self, file: &str) -> Option<image::RgbaImage> {
        let img = match file.split_once(':') {
            Some((namespace, rest)) => crate::platform::assets::read_namespaced(namespace, rest)
                .and_then(|bytes| image::load_from_memory(&bytes).ok()),
            None => crate::platform::assets::open_image(self.root.join(file)).ok(),
        };
        Some(img?.to_rgba8())
    }

    pub fn frames(&self, path: &str, tex: &Tex) -> Option<Arc<TexFrames>> {
        let layout = tex.layout.as_deref()?;
        cached(&self.frames, path, || {
            let image = self.open_png(&format!("{}.png", in_folder("textures", path)))?;
            let frames = TexFrames::cut(layout, &image);
            if frames.is_none() {
                crate::log_warn!("assets", "{path} has too many frames to animate");
            }
            frames.map(Arc::new)
        })
    }

    #[cfg(feature = "animated_textures")]
    pub fn forget_frames(&self) {
        *self.frames.lock().unwrap() = HashMap::new();
    }

    pub fn colormap(&self, name: &str, x: u32, y: u32) -> [f32; 3] {
        match self.texture(&format!("colormap/{}", name)) {
            Some(tex) => {
                let p = tex.get(x, y);
                [
                    p[0] as f32 / 255.0,
                    p[1] as f32 / 255.0,
                    p[2] as f32 / 255.0,
                ]
            }
            None => [1.0, 1.0, 1.0],
        }
    }

    pub fn model(&self, path: &str) -> Arc<Resolved> {
        let key = asset_id(path);
        cached(&self.models, key, || Arc::new(self.resolve_chain(key)))
    }

    fn resolve_chain(&self, path: &str) -> Resolved {
        let mut chain: Vec<Arc<Json>> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut generated = false;
        let mut current = path.to_string();
        for _ in 0..16 {
            if current.starts_with("builtin/") {
                generated = current == "builtin/generated";
                break;
            }
            if seen.contains(&current) {
                break;
            }
            seen.push(current.clone());
            let Some(node) = self.json(&format!("{}.json", in_folder("models", &current))) else {
                break;
            };
            let parent = node
                .get("parent")
                .and_then(Json::as_str)
                .map(|p| asset_id(p).to_string());
            chain.push(node);
            match parent {
                Some(p) => current = p,
                None => break,
            }
        }

        let mut out = Resolved {
            generated,
            ..Resolved::default()
        };
        for node in chain.iter() {
            if let Some(Json::Bool(flag)) = node.get("ambientocclusion") {
                out.ambient_occlusion = *flag;
                break;
            }
        }

        for node in chain.iter().rev() {
            if let Some(Json::Obj(fields)) = node.get("textures") {
                for (k, v) in fields {
                    let value = v
                        .as_str()
                        .or_else(|| v.get("sprite").and_then(Json::as_str));
                    if let Some(s) = value {
                        out.textures.insert(k.clone(), s.to_string());
                    }
                }
            }
        }
        for node in chain.iter() {
            if out.elements.is_empty() {
                if let Some(elements) = node.get("elements") {
                    out.elements = parse_elements(elements);
                }
            }
            if out.gui.is_none() {
                if let Some(gui) = node.get("display").and_then(|d| d.get("gui")) {
                    out.gui = Some(Transform::parse(gui));
                }
            }
            if let Some(Json::Obj(slots)) = node.get("display") {
                for (name, value) in slots {
                    if let Some(ctx) = DisplayContext::parse(name) {
                        out.display.set_if_absent(ctx, || Transform::parse(value));
                    }
                }
            }
        }
        out
    }
}

pub(crate) fn parse_elements(node: &Json) -> Vec<Elem> {
    let mut out = Vec::new();
    for e in node.arr() {
        let Some(from) = e.get("from").and_then(Json::as_vec3) else {
            continue;
        };
        let Some(to) = e.get("to").and_then(Json::as_vec3) else {
            continue;
        };
        let rotation = e.get("rotation").and_then(ElemRot::parse);
        let shade_override = e
            .get("shade_direction_override")
            .and_then(Json::as_str)
            .and_then(dir_by_name);
        let light_emission = match e.get("light_emission") {
            Some(Json::Num(n)) if n.fract() == 0.0 && (0.0..=15.0).contains(n) => *n as u8,
            _ => 0,
        };
        let mut faces = Vec::new();
        if let Some(Json::Obj(fields)) = e.get("faces") {
            for (name, face) in fields {
                let Some(dir) = dir_by_name(name) else {
                    continue;
                };
                let Some(texture) = face.get("texture").and_then(Json::as_str) else {
                    continue;
                };
                faces.push(FaceDef {
                    dir,
                    texture: texture.to_string(),
                    uv: face.get("uv").and_then(Json::as_vec4),
                    quadrant: ((face.get("rotation").and_then(Json::as_i32).unwrap_or(0) / 90) & 3)
                        as u8,
                    tint: face.get("tintindex").and_then(Json::as_i32).unwrap_or(-1),
                    cull: face
                        .get("cullface")
                        .and_then(Json::as_str)
                        .and_then(dir_by_name),
                });
            }
        }
        out.push(Elem {
            from,
            to,
            rotation,
            shade_override,
            light_emission,
            faces,
        });
    }
    out
}
