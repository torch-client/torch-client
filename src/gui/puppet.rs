use std::f32::consts::PI;
use std::sync::{Arc, Mutex, OnceLock};

use bevy::prelude::*;
use image::RgbaImage;

use crate::entities::geom;
use crate::entities::quads::QuadMesh;
use crate::entities::render::humanoid::armor::Look;
use crate::gui::atlas::{PUPPET_ARMOR_SLOT, PUPPET_SKIN_SLOT, PUPPET_SLOTS, Region};
use crate::gui::painter::Painter;
use crate::renderer::anim::AnimSample;
use crate::renderer::player_model::{
    ARMOR_LAYERS, ARMOR_PARTS, AVATAR_SCALE, BodyDraw, GHOST_ALPHA, MODEL_Y_OFFSET, OVERLAY_BITS,
    player_parts,
};
use crate::renderer::skin::SKIN_SHEET;

pub(super) const SHEET_PX: u32 = 64;
pub(super) const ARMOR_SHEET_H: u32 = 32;

const ARMOR_DRAW_ORDER: [usize; 4] = [2, 3, 1, 0];

pub struct Figure<'a> {
    pub sample: &'a AnimSample,
    pub slim: bool,
    pub parts: u8,
    pub armor: [bool; 4],
    pub body: BodyDraw,
}

pub fn show_skin(pixels: &Arc<Vec<u8>>) {
    show(PUPPET_SKIN_SLOT, pixels);
}

fn show_armor(slot: usize, pixels: &Arc<Vec<u8>>) {
    show(PUPPET_ARMOR_SLOT + slot, pixels);
}

static SHOWN: Mutex<[Option<Arc<Vec<u8>>>; PUPPET_SLOTS]> =
    Mutex::new([const { None }; PUPPET_SLOTS]);

pub(super) fn show(slot: usize, pixels: &Arc<Vec<u8>>) {
    let index = slot - PUPPET_SKIN_SLOT;
    let mut shown = SHOWN.lock().unwrap();
    if shown[index]
        .as_ref()
        .is_some_and(|s| Arc::ptr_eq(s, pixels))
    {
        return;
    }
    crate::gui::ping::note_slot(slot, pixels.clone());
    shown[index] = Some(pixels.clone());
}

pub fn follows_mouse(
    p: &mut Painter,
    figure: &Figure,
    [x0, y0, x1, y1]: [f32; 4],
    size: f32,
    offset_y: f32,
    mouse: Option<Vec2>,
) {
    let Some(skin) = p.atlas.server_icon(PUPPET_SKIN_SLOT) else {
        return;
    };
    let armor: [Option<Region>; 4] = std::array::from_fn(|slot| {
        let cell = p.atlas.server_icon(PUPPET_ARMOR_SLOT + slot)?;
        figure.armor[slot].then_some(Region {
            h: ARMOR_SHEET_H,
            ..cell
        })
    });

    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (x_angle, y_angle) = mouse.map_or((0.0, 0.0), |m| {
        (((cx - m.x) / 40.0).atan(), ((cy - m.y) / 40.0).atan())
    });
    let mut s = figure.sample.clone();
    s.body_yaw = 180.0 + x_angle * 20.0;
    s.head_yaw = x_angle * 20.0;
    s.pitch = if s.fall_flying { 0.0 } else { -y_angle * 20.0 };

    let pose = crate::renderer::player_model::pose_humanoid(&s);
    let root = crate::renderer::player_model::root_pose(&s, 1.0);
    let height = crate::session::player_dimensions(entity_pose(&s), 1.0).height;

    let view = Quat::from_rotation_z(PI) * Quat::from_rotation_x((y_angle * 20.0).to_radians());
    let lift = Vec3::new(0.0, height / 2.0 + offset_y, 0.0);
    let drop = root.model_offset + Vec3::new(0.0, -AVATAR_SCALE * MODEL_Y_OFFSET, 0.0);
    let k = AVATAR_SCALE / 16.0;
    let mirror = Quat::from_rotation_z(PI);
    let outer = view * root.rotation;
    let placed = Placed {
        parts: pose.parts().map(|part| {
            let t = crate::renderer::player_model::model_transform(&part);
            (
                outer * mirror * t.rotation,
                lift + outer * (drop + mirror * (k * t.translation)),
            )
        }),
        k,
        centre: Vec2::new(cx, cy),
        size,
    };

    let region_of = |sheet: Sheet| match sheet {
        Sheet::Skin => Some(skin),
        Sheet::Overlay(bit) => (figure.parts & (1 << bit) != 0).then_some(skin),
        Sheet::Armor(slot) => armor[slot],
    };
    let insides = figure.body != BodyDraw::Shown;
    paint(
        p,
        &geometry()[figure.slim as usize],
        &placed,
        region_of,
        insides,
        figure.body,
    );
}

pub(super) struct Placed {
    pub parts: [(Quat, Vec3); 6],
    pub k: f32,
    pub centre: Vec2,
    pub size: f32,
}

pub(super) fn paint(
    p: &mut Painter,
    model: &[Part; 6],
    placed: &Placed,
    region_of: impl Fn(Sheet) -> Option<Region>,
    insides: bool,
    body: BodyDraw,
) {
    let (at_of, k, centre, size) = (&placed.parts, placed.k, placed.centre, placed.size);
    let mut order: [usize; 6] = std::array::from_fn(|i| i);
    let depth: [f32; 6] = std::array::from_fn(|i| {
        let (turn, at) = at_of[i];
        (at + k * (turn * model[i].centre)).z
    });
    order.sort_by(|a, b| depth[*b].total_cmp(&depth[*a]));

    for part in order {
        let (turn, at) = at_of[part];
        let paint_shell =
            |p: &mut Painter, region: Region, shell: &Shell, front: bool, alpha: f32| {
                for face in &shell.faces {
                    let z = (turn * face.out).z;
                    if (front && z >= 0.0) || (!front && z <= 0.0) {
                        continue;
                    }
                    let corners = face.corners.map(|c| {
                        let v = at + k * (turn * Vec3::from(c));
                        [centre.x + v.x * size, centre.y + v.y * size]
                    });
                    p.region_quad(
                        region,
                        corners,
                        face.uv,
                        [face.shade, face.shade, face.shade, alpha],
                    );
                }
            };
        let shells = &model[part].shells;
        if insides {
            for shell in shells.iter().rev() {
                if let (Sheet::Armor(_), Some(region)) = (shell.sheet, region_of(shell.sheet)) {
                    paint_shell(p, region, shell, false, 1.0);
                }
            }
        }
        for shell in shells {
            let Some(region) = region_of(shell.sheet) else {
                continue;
            };
            let alpha = match (shell.sheet, body) {
                (Sheet::Armor(_), _) | (_, BodyDraw::Shown) => 1.0,
                (_, BodyDraw::Ghost) => GHOST_ALPHA,
                (_, BodyDraw::Hidden) => continue,
            };
            paint_shell(p, region, shell, true, alpha);
        }
    }
}

fn entity_pose(s: &AnimSample) -> azalea::entity::Pose {
    use azalea::entity::Pose;
    if s.sleeping {
        Pose::Sleeping
    } else if s.fall_flying {
        Pose::FallFlying
    } else if s.spin_attack {
        Pose::SpinAttack
    } else if s.visually_swimming {
        Pose::Swimming
    } else if s.crouching {
        Pose::Crouching
    } else {
        Pose::Standing
    }
}

pub(super) struct Face {
    corners: [[f32; 3]; 4],
    uv: [[f32; 2]; 4],
    out: Vec3,
    shade: f32,
}

#[derive(Clone, Copy)]
pub(super) enum Sheet {
    Skin,
    Overlay(u8),
    Armor(usize),
}

pub(super) struct Shell {
    pub sheet: Sheet,
    pub faces: Vec<Face>,
}

pub(super) struct Part {
    pub centre: Vec3,
    pub shells: Vec<Shell>,
}

fn geometry() -> &'static [[Part; 6]; 2] {
    static GEOMETRY: OnceLock<[[Part; 6]; 2]> = OnceLock::new();
    GEOMETRY.get_or_init(|| [model(false), model(true)])
}

fn model(slim: bool) -> [Part; 6] {
    let mut parts: [Part; 6] = std::array::from_fn(|_| Part {
        centre: Vec3::ZERO,
        shells: Vec::new(),
    });
    for (i, def) in player_parts(slim).iter().enumerate() {
        let (origin, size) = (def.origin, def.size);
        let cube = geom::CubeDef {
            tex: def.tex,
            origin,
            size,
            grow: geom::Grow::all(def.grow),
            mirror: false,
            tex_scale: [1.0, 1.0],
            faces: geom::Faces::ALL,
            #[cfg(cem)]
            cem: None,
        };
        let (part, sheet) = if i < 6 {
            (i, Sheet::Skin)
        } else {
            (i - 6, Sheet::Overlay(OVERLAY_BITS[i - 6]))
        };
        if i < 6 {
            parts[part].centre = Vec3::from(origin) + Vec3::from(size) / 2.0;
        }
        parts[part].shells.push(Shell {
            sheet,
            faces: faces(&cube, SKIN_SHEET, &Transform::IDENTITY),
        });
    }
    push_armor(&mut parts, &ARMOR_LAYERS, |_, _| Transform::IDENTITY);
    parts
}

pub(super) fn push_armor(
    parts: &mut [Part; 6],
    layers: &[fn() -> geom::LayerDef; 4],
    place: impl Fn(&geom::MeshDef, usize) -> Transform,
) {
    for slot in ARMOR_DRAW_ORDER {
        let layer = layers[slot]();
        let sheet = [layer.tex_w as f32, layer.tex_h as f32];
        for (name, part) in ARMOR_PARTS {
            let Some(node) = layer.mesh.find(name) else {
                continue;
            };
            let pose = place(&layer.mesh, part);
            for cube in node.cubes() {
                parts[part].shells.push(Shell {
                    sheet: Sheet::Armor(slot),
                    faces: faces(cube, sheet, &pose),
                });
            }
        }
    }
}

pub(super) fn faces(cube: &geom::CubeDef, sheet: [f32; 2], pose: &Transform) -> Vec<Face> {
    let mut mesh = QuadMesh::new();
    geom::push_cube(&mut mesh, cube, sheet, 1.0);
    let centre = Vec3::from(cube.origin) + Vec3::from(cube.size) / 2.0;
    mesh.positions()
        .chunks_exact(4)
        .zip(mesh.uvs().chunks_exact(4))
        .map(|(c, uv)| {
            let out = c.iter().map(|&v| Vec3::from(v)).sum::<Vec3>() / 4.0 - centre;
            let shade = if out.y.abs() > out.x.abs().max(out.z.abs()) {
                if out.y < 0.0 { 1.0 } else { 0.5 }
            } else if out.z.abs() > out.x.abs() {
                0.8
            } else {
                0.6
            };
            let corners =
                [c[0], c[1], c[2], c[3]].map(|v| pose.transform_point(Vec3::from(v)).to_array());
            Face {
                corners,
                uv: [uv[0], uv[1], uv[2], uv[3]],
                out: pose.rotation * out,
                shade,
            }
        })
        .collect()
}

#[derive(Clone, PartialEq)]
enum SkinKey {
    #[cfg(feature = "skins")]
    Url(Arc<str>),
    Default(u8),
}

#[derive(Default)]
pub struct Worn {
    sample: AnimSample,
    slim: bool,
    parts: u8,
    skin: Option<(SkinKey, Option<Arc<Vec<u8>>>)>,
    armor: [Option<(Look, Option<Arc<Vec<u8>>>)>; 4],
    trims: [Option<&'static str>; 4],
    assets_seen: u32,
    body: crate::session::PlayerBody,
    viewer: crate::session::Gamemode,
    pub(super) stand: crate::gui::stand::Stand,
}

impl Worn {
    pub fn draw(
        &self,
        p: &mut Painter,
        rect: [f32; 4],
        size: f32,
        offset_y: f32,
        mouse: Option<Vec2>,
    ) {
        if !self.skin.as_ref().is_some_and(|(_, px)| px.is_some()) {
            return;
        }
        let figure = Figure {
            sample: &self.sample,
            slim: self.slim,
            parts: self.parts,
            armor: std::array::from_fn(|i| {
                self.armor[i].as_ref().is_some_and(|(_, px)| px.is_some())
            }),
            body: crate::renderer::player_model::Body::of(&self.body, self.viewer).draw,
        };
        follows_mouse(p, &figure, rect, size, offset_y, mouse);
    }
}

pub fn update(
    mut state: ResMut<crate::gui::GuiState>,
    view: Option<Res<crate::renderer::FrameView>>,
    #[cfg(feature = "skins")] skins: Option<Res<crate::renderer::skin::SkinTextures>>,
    #[cfg(feature = "skins")] images: Res<Assets<Image>>,
) {
    use crate::gui::Screen;
    if !matches!(state.screen, Screen::Inventory | Screen::Creative) {
        return;
    }
    let Some(view) = view else { return };
    let worn = &mut state.puppet;
    worn.sample.clone_from(&view.local);
    worn.body = view.local_body;
    worn.viewer = view.gamemode;

    let generation = crate::renderer::reload::generation();
    if worn.assets_seen != generation {
        worn.assets_seen = generation;
        worn.skin = None;
        worn.armor = Default::default();
    }

    #[cfg(feature = "skins")]
    let downloaded = {
        let skin = &view.local_skin;
        worn.slim = skin.slim();
        worn.parts = skin.parts;
        skin.refs.body.as_ref().and_then(|url| {
            let image = images.get(skins.as_ref()?.get(url)?)?;
            Some((SkinKey::Url(url.clone()), image))
        })
    };
    #[cfg(feature = "skins")]
    let key = match &downloaded {
        Some((key, _)) => key.clone(),
        None => SkinKey::Default(view.local_skin.default_index),
    };
    #[cfg(not(feature = "skins"))]
    let key = {
        worn.slim = false;
        worn.parts = u8::MAX;
        SkinKey::Default(0)
    };

    if worn.skin.as_ref().is_none_or(|(seen, _)| *seen != key) {
        let pixels = match &key {
            #[cfg(feature = "skins")]
            SkinKey::Url(_) => downloaded.and_then(|(_, image)| {
                let size = image.texture_descriptor.size;
                RgbaImage::from_raw(size.width, size.height, image.data.clone()?)
            }),
            SkinKey::Default(_index) => {
                #[cfg(feature = "skins")]
                let path = crate::renderer::skin::default_skin_path(*_index);
                #[cfg(not(feature = "skins"))]
                let path = crate::renderer::skin::DEFAULT_SKIN.to_owned();
                crate::platform::assets::open_image(&crate::assets_root().join(path))
                    .ok()
                    .map(|i| i.to_rgba8())
            }
        };
        let pixels = pixels.map(|image| Arc::new(fit(image, SHEET_PX, SHEET_PX).into_raw()));
        worn.skin = Some((key, pixels));
    }
    if let Some((_, Some(pixels))) = &worn.skin {
        show_skin(pixels);
    }

    for (slot, &look) in view.local.armor.looks.iter().enumerate() {
        let trim = view.local.armor.trim[slot];
        if worn.armor[slot].as_ref().map(|(seen, _)| *seen) != Some(look)
            || worn.trims[slot] != trim
        {
            worn.trims[slot] = trim;
            worn.armor[slot] = Some((look, armor_cell(slot, look, trim)));
        }
        if let Some((_, Some(pixels))) = &worn.armor[slot] {
            show_armor(slot, pixels);
        }
    }
}

pub(super) fn armor_cell(slot: usize, look: Look, trim: Option<&str>) -> Option<Arc<Vec<u8>>> {
    use crate::entities::render::humanoid::{armor, trim as trims};
    let path = crate::renderer::player_model::armor_texture(slot, look)?;
    let mut sheet = fit(
        crate::entities::decode_entity_texture(&path)?,
        SHEET_PX,
        ARMOR_SHEET_H,
    );
    let over = trim.and_then(|trim| {
        let path = trims::texture_name(trim, armor::slot_layer_type(slot));
        crate::entities::decode_entity_texture(&path)
    });
    if let Some(over) = over {
        trims::cut_over(&mut sheet, &fit(over, SHEET_PX, ARMOR_SHEET_H));
    }
    let mut cell = RgbaImage::new(SHEET_PX, SHEET_PX);
    image::imageops::replace(&mut cell, &sheet, 0, 0);
    Some(Arc::new(cell.into_raw()))
}

pub(super) fn fit(image: RgbaImage, w: u32, h: u32) -> RgbaImage {
    if image.dimensions() == (w, h) {
        image
    } else {
        image::imageops::resize(&image, w, h, image::imageops::FilterType::Nearest)
    }
}
