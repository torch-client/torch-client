pub mod bake;
pub mod beams;
pub(crate) mod block_displays;
pub mod blockmodel;
#[cfg(cem)]
pub mod cem;
pub mod display;
pub mod elder_guardian;
pub mod feed;
pub mod fishing_line;
pub mod flame;
pub mod geom;
pub mod keyframe;
pub mod leash;
pub mod living;
pub mod models;
pub mod physics;
pub mod quads;
pub mod registry;
pub mod render;
pub mod shadow;
pub mod state;

use bevy::platform::collections::HashMap;

use azalea_registry::builtin::EntityKind;
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{NoAutoAabb, NoFrustumCulling};
use bevy::math::DVec3;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

pub use registry::Registry;
pub use state::{Billboard, Carried, Carrier, Direction, EntityState, Pose};

pub use crate::renderer::entity_material::LightMode;
use crate::renderer::entity_material::{
    ALPHA_CUTOUT, DrawOrder, EntityLook, EntityMaterial, EntityMesh, Lit, SharedMaterials,
    diffuse_lights,
};
use crate::renderer::player_model::{BodyDraw, GHOST_ALPHA};
use crate::renderer::{FrameView, RenderOrigin};
use geom::{BakedModel, LayerDef, PartState, PosedPart};

pub const MODEL_Y_OFFSET: f32 = -1.501;

#[derive(Clone, Copy, Debug)]
pub struct RootPose {
    pub world_offset: Vec3,
    pub rotation: Quat,
    pub scale: f32,
    pub extra_rotation: Quat,
    pub extra_offset: Vec3,
    pub hook: Transform,
}

impl Default for RootPose {
    fn default() -> Self {
        RootPose {
            world_offset: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: 1.0,
            extra_rotation: Quat::IDENTITY,
            extra_offset: Vec3::ZERO,
            hook: Transform::IDENTITY,
        }
    }
}

pub fn hook_scale_then_translate(scale: Vec3, translate: Vec3) -> Transform {
    Transform {
        translation: scale * translate,
        rotation: Quat::IDENTITY,
        scale,
    }
}

pub fn rotate_around(rotation: Quat, pivot: Vec3) -> Transform {
    Transform {
        translation: pivot - rotation * pivot,
        rotation,
        scale: Vec3::ONE,
    }
}

pub struct RotationState {
    pub body_rot: f32,
    pub is_shaking: bool,
    pub age_ticks: f32,
    pub death_time: f32,
    pub is_auto_spin_attack: bool,
    pub x_rot: f32,
    pub sleeping: bool,
    pub bed_orientation: Option<Direction>,
    pub eye_height: f32,
    pub is_upside_down: bool,
    pub bounding_box_height: f32,
    pub scale: f32,
}

fn sleep_rotation(bed: Option<Direction>, body_rot: f32) -> f32 {
    match bed {
        None => body_rot,
        Some(Direction::South) => 90.0,
        Some(Direction::North) => 270.0,
        Some(Direction::East) => 180.0,
        Some(_) => 0.0,
    }
}

pub fn living_rotations(s: &RotationState, flip_degrees: f32) -> RootPose {
    let mut pose = RootPose {
        scale: s.scale,
        ..RootPose::default()
    };

    if s.sleeping
        && let Some(dir) = s.bed_orientation
    {
        let head_offset = s.eye_height - 0.1;
        pose.world_offset = Vec3::new(
            -dir.step_x() * head_offset,
            0.0,
            -dir.step_z() * head_offset,
        );
    }

    let mut body_rot = s.body_rot;
    if s.is_shaking {
        body_rot += (s.age_ticks.floor() * 3.25).cos() * std::f32::consts::PI * 0.4;
    }

    if !s.sleeping {
        pose.rotation = Quat::from_rotation_y((180.0 - body_rot).to_radians());
    }

    if s.death_time > 0.0 {
        let fall = ((s.death_time - 1.0) / 20.0 * 1.6).sqrt().min(1.0);
        pose.extra_rotation = Quat::from_rotation_z((fall * flip_degrees).to_radians());
    } else if s.is_auto_spin_attack {
        pose.extra_rotation = Quat::from_rotation_x((-90.0 - s.x_rot).to_radians())
            * Quat::from_rotation_y((s.age_ticks * -75.0).to_radians());
    } else if s.sleeping {
        pose.extra_rotation =
            Quat::from_rotation_y(sleep_rotation(s.bed_orientation, body_rot).to_radians())
                * Quat::from_rotation_z(flip_degrees.to_radians())
                * Quat::from_rotation_y(270.0_f32.to_radians());
    } else if s.is_upside_down {
        pose.extra_offset = Vec3::new(0.0, (s.bounding_box_height + 0.1) / s.scale, 0.0);
        pose.extra_rotation = Quat::from_rotation_z(std::f32::consts::PI);
    }
    pose
}

pub fn setup_rotations(st: &EntityState, flip_degrees: f32) -> RootPose {
    let mut pose = living_rotations(
        &RotationState {
            body_rot: st.body_rot,
            is_shaking: st.is_shaking,
            age_ticks: st.age_ticks,
            death_time: st.death_time,
            is_auto_spin_attack: st.is_auto_spin_attack,
            x_rot: st.x_rot,
            sleeping: st.has_pose(Pose::Sleeping),
            bed_orientation: st.bed_orientation,
            eye_height: st.eye_height,
            is_upside_down: st.is_upside_down,
            bounding_box_height: st.bounding_box_height,
            scale: st.scale,
        },
        flip_degrees,
    );

    pose.world_offset += Vec3::from(st.extras.render_offset);

    pose
}

pub fn default_root(st: &EntityState) -> RootPose {
    setup_rotations(st, 90.0)
}

pub fn always_visible(_st: &EntityState) -> bool {
    true
}

pub fn no_tint(_st: &EntityState) -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

pub fn no_glint(_st: &EntityState) -> bool {
    false
}

pub fn own_levels(_st: &EntityState, levels: (u8, u8)) -> (u8, u8) {
    levels
}

pub(crate) fn hurt_overlay_alpha(has_red_overlay: bool) -> f32 {
    if has_red_overlay { 0.698 } else { 1.0 }
}

fn fuse_flash_alpha(st: &EntityState, spec: &RenderSpec) -> Option<f32> {
    (spec.fuse_flash)(st).then_some(0.25)
}

fn overlay_alpha(st: &EntityState, spec: &RenderSpec) -> f32 {
    fuse_flash_alpha(st, spec)
        .unwrap_or_else(|| hurt_overlay_alpha(st.has_red_overlay && !spec.no_hurt_overlay))
}

pub fn no_fuse_flash(_st: &EntityState) -> bool {
    false
}

#[derive(Clone, Copy, Debug)]
pub struct CameraView {
    pub orientation: Quat,
    pub position: Vec3,
    pub world: DVec3,
    pub yaw: f32,
    pub pitch: f32,
}

impl CameraView {
    pub fn of(view: &FrameView) -> CameraView {
        let orientation = view.camera_rotation;
        let (yaw, pitch, _) = orientation.to_euler(EulerRot::YXZ);
        CameraView {
            orientation,
            position: view.camera_render,
            world: view.camera_world,
            yaw,
            pitch,
        }
    }

    pub fn distance_squared_to(&self, pos: [f64; 3]) -> f32 {
        Vec3::from_array(crate::util::offset_f32(self.world.to_array(), pos)).length_squared()
    }

    pub fn yaw_rotation(&self) -> Quat {
        Quat::from_rotation_y(self.yaw)
    }
}

impl Default for CameraView {
    fn default() -> Self {
        CameraView {
            orientation: Quat::IDENTITY,
            position: Vec3::ZERO,
            world: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
        }
    }
}

pub const VIEW_RANGE_BLOCKS: f32 = 64.0;

pub fn display_quat(q: [f32; 4]) -> Quat {
    Quat::from_xyzw(q[0], q[1], q[2], q[3])
}

fn within_view_range(st: &EntityState, camera: &CameraView) -> bool {
    let Some(display) = st.extras.display.as_deref() else {
        return true;
    };
    in_view_range(display.view_range, st.pos, camera)
}

fn in_view_range(view_range: f32, pos: [f64; 3], camera: &CameraView) -> bool {
    let limit = view_range * VIEW_RANGE_BLOCKS;
    camera.distance_squared_to(pos) <= limit * limit
}

pub fn display_orientation(
    billboard: Billboard,
    entity_yaw: f32,
    entity_pitch: f32,
    camera: &CameraView,
) -> Quat {
    let yaw = match billboard {
        Billboard::Center | Billboard::Vertical => camera.yaw,
        Billboard::Fixed | Billboard::Horizontal => -entity_yaw.to_radians(),
    };
    let pitch = match billboard {
        Billboard::Center | Billboard::Horizontal => camera.pitch,
        Billboard::Fixed | Billboard::Vertical => entity_pitch.to_radians(),
    };
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

pub fn display_transform(
    display: &state::DisplayPose,
    outer: Quat,
    inner: Quat,
) -> (Transform, Option<Quat>) {
    let left = display_quat(display.left_rotation);
    let below = display_quat(display.right_rotation) * inner;
    let (rotation, leftover) = if display.uniform_scale() {
        (left * below, None)
    } else if display.no_right_rotation() && inner == Quat::IDENTITY {
        (left, None)
    } else {
        (left, Some(below))
    };
    let transform = Transform {
        translation: outer * Vec3::from(display.translation),
        rotation: outer * rotation,
        scale: Vec3::from(display.scale),
    };
    (transform, leftover)
}

pub fn display_root(
    st: &EntityState,
    camera: &CameraView,
    inner: Quat,
) -> (Transform, Option<Quat>) {
    let Some(display) = st.extras.display.as_deref() else {
        return (Transform::IDENTITY, None);
    };
    let orientation = display_orientation(display.billboard, st.body_rot, st.x_rot, camera);
    let pose = st.extras.display_pose().unwrap_or_else(|| display.pose());
    display_transform(&pose, orientation, inner)
}

pub enum RootHook {
    Plain(fn(&EntityState) -> RootPose),
    Camera(fn(&EntityState, &CameraView) -> RootPose),
}

impl RootHook {
    pub(crate) fn pose(&self, st: &EntityState, camera: &CameraView) -> RootPose {
        match self {
            RootHook::Plain(f) => f(st),
            RootHook::Camera(f) => f(st, camera),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Blend {
    Cutout,
    Translucent,
    Additive,
    WaterMask,
    Ghost,
}

pub type TexturePath = std::borrow::Cow<'static, str>;

pub struct ModelGeom {
    pub layer: fn() -> LayerDef,
    pub texture: fn(&EntityState) -> TexturePath,
    pub setup: fn(&BakedModel, &mut [PartState], &EntityState),
    pub anchor: Option<Anchor>,
}

pub struct ItemGeom {
    pub item: fn(&EntityState) -> TexturePath,
    pub display: &'static str,
    pub display_of: Option<fn(&EntityState) -> &'static str>,
    pub inner: fn(&EntityState) -> Transform,
    pub cluster: Option<ItemCluster>,
    pub lift: ItemLift,
    pub anchor: Option<Anchor>,
}

impl ItemGeom {
    fn display_for(&self, st: &EntityState) -> &'static str {
        self.display_of.map_or(self.display, |of| of(st))
    }

    fn holds(&self, st: &EntityState) -> bool {
        match self.anchor {
            Some(Anchor::Hand { right }) => !hand_stack(st, right).is_empty(),
            _ => true,
        }
    }

    fn stack<'a>(
        &self,
        st: &'a EntityState,
    ) -> Option<(&'a crate::renderer::anim::HeldItem, bool)> {
        let e = &st.extras;
        Some(match self.anchor? {
            Anchor::Hand { right } => {
                let main = right != e.left_handed;
                (hand_stack(st, right), e.using_item && e.use_offhand != main)
            }
            Anchor::Head(_) => (&e.head, false),
            Anchor::Carry => (&e.main_hand, e.using_item && !e.use_offhand),
        })
    }

    fn foil(&self, st: &EntityState) -> bool {
        match self.anchor {
            None => st.extras.item.glint,
            Some(Anchor::Hand { right }) => hand_stack(st, right).glint,
            Some(Anchor::Head(_)) => st.extras.armor_foil[0] && !is_skull(st.extras.head.id),
            Some(Anchor::Carry) => st.extras.main_hand.glint,
        }
    }
}

fn item_owner(st: &EntityState) -> crate::renderer::item_assets::Owner {
    let yaw = match st.kind {
        EntityKind::ItemFrame | EntityKind::GlowItemFrame => {
            let (facing, correction) = match st.extras.hanging_direction {
                Direction::Up => (-90.0, 90.0),
                Direction::Down => (-90.0, -90.0),
                horizontal => (horizontal.to_y_rot(), 0.0),
            };
            let turns = st.extras.item_rotation as f32 * 45.0;
            crate::util::mth::wrap_degrees(180.0 + facing + turns + correction)
        }
        EntityKind::Item => {
            let spin =
                (st.age_ticks.floor() + 0.5) / 20.0 + render::objects::thrown::bob_offset(st.id);
            180.0 - spin.to_degrees()
        }
        _ => st.body_rot,
    };
    crate::renderer::item_assets::Owner {
        pos: st.pos,
        yaw,
        local: false,
        seed: st.id,
    }
}

pub fn hand_stack(st: &EntityState, right: bool) -> &crate::renderer::anim::HeldItem {
    if right != st.extras.left_handed {
        &st.extras.main_hand
    } else {
        &st.extras.off_hand
    }
}

pub fn is_skull(item: &str) -> bool {
    item.ends_with("_skull") || item.ends_with("_head")
}

#[derive(Clone, Copy)]
pub enum Anchor {
    Hand { right: bool },
    Head(HeadTransforms),
    Carry,
}

#[derive(Clone, Copy)]
pub struct HeadTransforms {
    pub y_offset: f32,
    pub skull_y_offset: f32,
    pub horizontal_scale: f32,
}

impl HeadTransforms {
    pub const DEFAULT: HeadTransforms = HeadTransforms {
        y_offset: 0.0,
        skull_y_offset: 0.0,
        horizontal_scale: 1.0,
    };
}

#[derive(Clone, Copy)]
pub struct Anchors {
    pub hands: [Mat4; 2],
    pub head: Mat4,
    pub carry: Mat4,
    pub block: Mat4,
}

impl Default for Anchors {
    fn default() -> Anchors {
        Anchors {
            hands: [Mat4::IDENTITY; 2],
            head: Mat4::IDENTITY,
            carry: Mat4::IDENTITY,
            block: Mat4::IDENTITY,
        }
    }
}

pub type AnchorHook = fn(&BakedModel, &[PartState], &EntityState) -> Anchors;

fn holds_anything(st: &EntityState) -> bool {
    !st.extras.main_hand.is_empty() || !st.extras.off_hand.is_empty() || !st.extras.head.is_empty()
}

fn wants_anchors(st: &EntityState, spec_ids: &[usize], registry: &Registry) -> bool {
    holds_anything(st)
        || spec_ids.iter().any(|&i| {
            let spec = &registry.specs[i];
            matches!(&spec.geom, Geom::Block(BlockGeom { mount: Some(mount), .. }) if mount.on_part)
                && (spec.visible)(st)
        })
}

fn draws_nothing(
    anim: &feed::EntityAnim,
    registry: &Registry,
    viewer: crate::session::Gamemode,
) -> bool {
    let bare = if anim.kind == EntityKind::ItemDisplay {
        anim.shared().item.is_empty()
    } else {
        crate::session::invisible_to(anim.is_invisible(), viewer)
            && registry
                .specs_for(anim.kind)
                .iter()
                .all(|&i| registry.specs[i].respects_invisibility)
    };
    bare && anim.outline() == 0 && !anim.display_fire() && anim.leash_holder().is_none()
}

pub(crate) fn layer_base(root: &RootPose) -> Mat4 {
    Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * root.hook.to_matrix()
        * Mat4::from_translation(Vec3::new(0.0, MODEL_Y_OFFSET, 0.0))
}

fn held_anchors(
    hook: AnchorHook,
    model: &BakedModel,
    states: &[PartState],
    st: &EntityState,
    root: &RootPose,
) -> (RootPose, Anchors) {
    let base = layer_base(root);
    let a = hook(model, states, st);
    let anchors = Anchors {
        hands: a.hands.map(|m| base * m),
        head: base * a.head,
        carry: base * a.carry,
        block: base * a.block,
    };
    (
        RootPose {
            hook: Transform::IDENTITY,
            ..*root
        },
        anchors,
    )
}

pub(crate) const SKULL_ITEM_UNDO: Transform = Transform {
    translation: Vec3::new(-0.5, 0.0, 0.5),
    rotation: Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
    scale: Vec3::ONE,
};

fn anchored_pose(anchor: Anchor, anchors: &Anchors, st: &EntityState) -> Mat4 {
    match anchor {
        Anchor::Hand { right } => {
            let baby = st.extras.is_baby && st.kind != EntityKind::ArmorStand;
            use crate::renderer::player_model::{
                SpearState, hand_offset, hand_rotation, spear_item_pose,
            };
            let rot = hand_rotation();
            let off = hand_offset(!right, baby) / 16.0;
            let hand = anchors.hands[usize::from(!right)]
                * Mat4::from_rotation_translation(rot, rot * off);
            let stab = st.swing_kind == Some(crate::entities::living::SwingKind::Stab);
            if !stab
                && st.extras.main_hand.kinetic.is_none()
                && st.extras.off_hand.kinetic.is_none()
            {
                return hand;
            }
            let armed_only = matches!(
                st.kind,
                EntityKind::Vex | EntityKind::Allay | EntityKind::CopperGolem
            );
            let poses = models::humanoid::humanoid::mob_arm_poses(st);
            let spear = SpearState {
                arm_poses: [poses.right, poses.left],
                charging: models::humanoid::humanoid::mob_charging(st),
                attack_time: st.attack_time,
                attack_left: st.swing_left,
                stab,
                main_kinetic: st.extras.main_hand.kinetic,
                ticks_using_item: if armed_only {
                    0.0
                } else {
                    st.extras.ticks_using_item
                },
                ticks_since_kinetic_hit: st.extras.ticks_since_kinetic_hit,
            };
            hand * spear_item_pose(&spear, right)
        }
        Anchor::Head(t) => {
            Mat4::from_scale(Vec3::new(t.horizontal_scale, 1.0, t.horizontal_scale))
                * anchors.head
                * head_item_pose(t, is_skull(st.extras.head.id))
        }
        Anchor::Carry => anchors.carry,
    }
}

pub(crate) fn head_item_pose(t: HeadTransforms, skull: bool) -> Mat4 {
    if skull {
        Mat4::from_scale_rotation_translation(
            Vec3::splat(1.1875),
            Quat::IDENTITY,
            Vec3::new(0.0, t.skull_y_offset, 0.0),
        )
    } else {
        Mat4::from_translation(Vec3::new(0.0, -0.25 + t.y_offset, 0.0))
            * Mat4::from_rotation_y(std::f32::consts::PI)
            * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ItemLift {
    None,
    Hover,
    Bottom,
    Center,
}

impl ItemLift {
    fn offset(self, min_y: f32, max_y: f32) -> f32 {
        match self {
            ItemLift::None => 0.0,
            ItemLift::Hover => -min_y + ITEM_MIN_HOVER_HEIGHT,
            ItemLift::Bottom => -min_y,
            ItemLift::Center => -min_y - (max_y - min_y) / 2.0,
        }
    }
}

pub struct ItemCluster {
    pub count: fn(&EntityState) -> u32,
    pub seed: fn(&EntityState) -> i64,
}

pub fn rendered_amount(count: u32) -> usize {
    match count {
        0..=1 => 1,
        2..=16 => 2,
        17..=32 => 3,
        33..=48 => 4,
        _ => 5,
    }
}

const ITEM_MIN_HOVER_HEIGHT: f32 = 0.0625;

const ITEM_BUNDLE_OFFSET_SCALE: f32 = 0.15;

const FLAT_ITEM_DEPTH_THRESHOLD: f32 = 0.0625;

const ITEM_COPIES_MAX: usize = 5;

fn cluster_offsets(count: usize, depth: f32, seed: i64, mut out: impl FnMut(Vec3)) {
    let mut rng = crate::util::javarandom::JavaRandom::new(seed);
    let signed = |rng: &mut crate::util::javarandom::JavaRandom| rng.next_f32() * 2.0 - 1.0;
    if depth > FLAT_ITEM_DEPTH_THRESHOLD {
        out(Vec3::ZERO);
        for _ in 1..count {
            let x = signed(&mut rng) * ITEM_BUNDLE_OFFSET_SCALE;
            let y = signed(&mut rng) * ITEM_BUNDLE_OFFSET_SCALE;
            let z = signed(&mut rng) * ITEM_BUNDLE_OFFSET_SCALE;
            out(Vec3::new(x, y, z));
        }
    } else {
        let step = depth * 1.5;
        let mut z = -step * (count as f32 - 1.0) / 2.0;
        out(Vec3::new(0.0, 0.0, z));
        for _ in 1..count {
            z += step;
            let x = signed(&mut rng) * ITEM_BUNDLE_OFFSET_SCALE * 0.5;
            let y = signed(&mut rng) * ITEM_BUNDLE_OFFSET_SCALE * 0.5;
            out(Vec3::new(x, y, z));
        }
    }
}

pub fn display_bounds(bounds: (Vec3, Vec3), display: &Transform) -> (Vec3, Vec3) {
    let (lo, hi) = bounds;
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for i in 0..8 {
        let corner = Vec3::new(
            if i & 1 == 0 { lo.x } else { hi.x },
            if i & 2 == 0 { lo.y } else { hi.y },
            if i & 4 == 0 { lo.z } else { hi.z },
        );
        let moved = display.transform_point(corner);
        min = min.min(moved);
        max = max.max(moved);
    }
    (min, max)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum BlockRef {
    State(u32),
    Model(FrameModel),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum FrameModel {
    Frame,
    FrameMap,
    GlowFrame,
    GlowFrameMap,
}

impl FrameModel {
    pub fn path(self) -> &'static str {
        match self {
            FrameModel::Frame => "block/item_frame",
            FrameModel::FrameMap => "block/item_frame_map",
            FrameModel::GlowFrame => "block/glow_item_frame",
            FrameModel::GlowFrameMap => "block/glow_item_frame_map",
        }
    }
}

pub struct BlockGeom {
    pub block: fn(&EntityState) -> Option<BlockRef>,
    pub mount: Option<BlockMount>,
}

#[derive(Clone, Copy)]
pub struct BlockMount {
    pub on_part: bool,
    pub pose: fn(&EntityState) -> Mat4,
    pub hurt_overlay: bool,
}

pub struct BuiltGeom {
    pub key: fn(&EntityState) -> TexturePath,
    pub build: fn(&EntityState) -> Mesh,
    pub texture: fn(&EntityState) -> Option<TexturePath>,
}

pub enum Geom {
    Model(ModelGeom),
    Item(ItemGeom),
    Block(BlockGeom),
    Built(BuiltGeom),
}

pub struct RenderSpec {
    pub name: &'static str,
    pub geom: Geom,
    pub root: RootHook,
    pub visible: fn(&EntityState) -> bool,
    pub blend: Blend,
    pub depth_bias: i32,
    pub sort_bias: f32,
    pub layering: i8,
    pub cull: bool,
    pub tint: fn(&EntityState) -> [f32; 4],
    pub respects_invisibility: bool,
    pub outlined_while_invisible: bool,
    pub light: Option<LightMode>,
    pub levels: fn(&EntityState, (u8, u8)) -> (u8, u8),
    pub armor_glint: fn(&EntityState) -> bool,
    pub entity_glint: fn(&EntityState) -> bool,
    pub anchors: Option<AnchorHook>,
    pub fuse_flash: fn(&EntityState) -> bool,
    pub no_hurt_overlay: bool,
    pub cutoff: Option<fn(&EntityState) -> f32>,
}

impl RenderSpec {
    pub fn new(
        name: &'static str,
        layer: fn() -> LayerDef,
        texture: fn(&EntityState) -> TexturePath,
        setup: fn(&BakedModel, &mut [PartState], &EntityState),
    ) -> RenderSpec {
        RenderSpec::with_geom(
            name,
            Geom::Model(ModelGeom {
                layer,
                texture,
                setup,
                anchor: None,
            }),
        )
    }

    pub fn item(
        name: &'static str,
        item: fn(&EntityState) -> TexturePath,
        display: &'static str,
        inner: fn(&EntityState) -> Transform,
    ) -> RenderSpec {
        RenderSpec::with_geom(
            name,
            Geom::Item(ItemGeom {
                item,
                display,
                display_of: None,
                inner,
                cluster: None,
                lift: ItemLift::None,
                anchor: None,
            }),
        )
    }

    pub fn with_item_cluster(
        mut self,
        count: fn(&EntityState) -> u32,
        seed: fn(&EntityState) -> i64,
    ) -> RenderSpec {
        if let Geom::Item(geom) = &mut self.geom {
            geom.cluster = Some(ItemCluster { count, seed });
        }
        self
    }

    pub fn with_display_of(mut self, display_of: fn(&EntityState) -> &'static str) -> RenderSpec {
        if let Geom::Item(geom) = &mut self.geom {
            geom.display_of = Some(display_of);
        }
        self
    }

    pub fn with_anchor(mut self, anchor: Anchor) -> RenderSpec {
        match &mut self.geom {
            Geom::Item(geom) => geom.anchor = Some(anchor),
            Geom::Model(geom) => geom.anchor = Some(anchor),
            _ => {}
        }
        self
    }

    pub fn with_item_lift(mut self, lift: ItemLift) -> RenderSpec {
        if let Geom::Item(geom) = &mut self.geom {
            geom.lift = lift;
        }
        self
    }

    pub fn block(name: &'static str, block: fn(&EntityState) -> Option<BlockRef>) -> RenderSpec {
        RenderSpec::with_geom(name, Geom::Block(BlockGeom { block, mount: None }))
    }

    pub fn mounted_block(
        name: &'static str,
        block: fn(&EntityState) -> Option<BlockRef>,
        mount: BlockMount,
    ) -> RenderSpec {
        RenderSpec::with_geom(
            name,
            Geom::Block(BlockGeom {
                block,
                mount: Some(mount),
            }),
        )
    }

    pub fn with_anchors(mut self, hook: AnchorHook) -> RenderSpec {
        self.anchors = Some(hook);
        self
    }

    pub fn built(
        name: &'static str,
        key: fn(&EntityState) -> TexturePath,
        build: fn(&EntityState) -> Mesh,
        texture: fn(&EntityState) -> Option<TexturePath>,
    ) -> RenderSpec {
        RenderSpec::with_geom(
            name,
            Geom::Built(BuiltGeom {
                key,
                build,
                texture,
            }),
        )
    }

    pub fn with_sort_bias(mut self, sort_bias: f32) -> RenderSpec {
        self.sort_bias = sort_bias;
        self
    }

    fn with_geom(name: &'static str, geom: Geom) -> RenderSpec {
        RenderSpec {
            name,
            geom,
            root: RootHook::Plain(default_root),
            visible: always_visible,
            blend: Blend::Cutout,
            depth_bias: 0,
            sort_bias: 0.0,
            layering: 0,
            cull: false,
            tint: no_tint,
            respects_invisibility: true,
            outlined_while_invisible: false,
            light: None,
            levels: own_levels,
            armor_glint: no_glint,
            entity_glint: no_glint,
            anchors: None,
            fuse_flash: no_fuse_flash,
            no_hurt_overlay: false,
            cutoff: None,
        }
    }

    pub fn with_cutoff(mut self, cutoff: fn(&EntityState) -> f32) -> RenderSpec {
        self.cutoff = Some(cutoff);
        self
    }

    pub fn with_fuse_flash(mut self, lit: fn(&EntityState) -> bool) -> RenderSpec {
        self.fuse_flash = lit;
        self
    }

    pub fn without_hurt_overlay(mut self) -> RenderSpec {
        self.no_hurt_overlay = true;
        self
    }

    pub fn with_levels(mut self, levels: fn(&EntityState, (u8, u8)) -> (u8, u8)) -> RenderSpec {
        self.levels = levels;
        self
    }

    pub fn with_root(mut self, root: fn(&EntityState) -> RootPose) -> RenderSpec {
        self.root = RootHook::Plain(root);
        self
    }

    pub fn with_camera_root(
        mut self,
        root: fn(&EntityState, &CameraView) -> RootPose,
    ) -> RenderSpec {
        self.root = RootHook::Camera(root);
        self
    }

    pub fn with_visible(mut self, visible: fn(&EntityState) -> bool) -> RenderSpec {
        self.visible = visible;
        self
    }

    pub fn with_blend(mut self, blend: Blend) -> RenderSpec {
        self.blend = blend;
        self
    }

    pub fn with_depth_bias(mut self, depth_bias: i32) -> RenderSpec {
        self.depth_bias = depth_bias;
        self
    }

    pub fn with_culling(mut self) -> RenderSpec {
        self.cull = true;
        self
    }

    pub fn with_layering(mut self, layering: i8) -> RenderSpec {
        self.layering = layering;
        self
    }

    pub fn with_tint(mut self, tint: fn(&EntityState) -> [f32; 4]) -> RenderSpec {
        self.tint = tint;
        self
    }

    pub fn with_armor_glint(mut self, foil: fn(&EntityState) -> bool) -> RenderSpec {
        self.armor_glint = foil;
        self
    }

    pub fn with_entity_glint(mut self, foil: fn(&EntityState) -> bool) -> RenderSpec {
        self.entity_glint = foil;
        self
    }

    pub fn with_light(mut self, light: LightMode) -> RenderSpec {
        self.light = Some(light);
        self
    }

    pub fn default_light(&self) -> LightMode {
        match (self.blend, &self.geom) {
            (Blend::Additive, _) => LightMode::Emissive,
            (Blend::WaterMask, _) => LightMode::WaterMask,
            (_, Geom::Model(_) | Geom::Built(_)) => LightMode::Cardinal,
            (_, Geom::Item(_) | Geom::Block(_)) => LightMode::Flat,
        }
    }

    pub fn light_mode(&self) -> LightMode {
        self.light.unwrap_or_else(|| self.default_light())
    }

    pub fn effective_light_mode(&self) -> LightMode {
        unlit_light_mode(self.light_mode())
    }

    pub fn ignoring_invisibility(mut self) -> RenderSpec {
        self.respects_invisibility = false;
        self
    }

    pub fn outlined_while_invisible(mut self) -> RenderSpec {
        self.outlined_while_invisible = true;
        self
    }

    #[cfg(test)]
    pub fn model(&self) -> Option<&ModelGeom> {
        match &self.geom {
            Geom::Model(model) => Some(model),
            _ => None,
        }
    }
}

pub fn no_inner(_st: &EntityState) -> Transform {
    Transform::IDENTITY
}

pub struct GpuSpec {
    pub model: BakedModel,
}

#[derive(Resource, Default)]
pub struct EntityAssets {
    specs: Vec<Option<GpuSpec>>,
    block_meshes: HashMap<BlockRef, Option<BlockModel>>,
    block_meshes_unshaded: bool,
    built_meshes: HashMap<(usize, String), Handle<Mesh>>,
    materials: SharedMaterials<MaterialKey, MAX_SHARED_MATERIALS>,
    glint_texture: Option<Handle<Image>>,
    armor_glint_texture: Option<Handle<Image>>,
    lights: crate::renderer::lightmap::LightCells,
}

#[derive(Clone)]
struct BlockModel {
    mesh: Handle<Mesh>,
    blend: Blend,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct MaterialKey {
    texture: Option<AssetId<Image>>,
    mode: u32,
    blend: Blend,
    depth_bias: i32,
    sort_bias: u32,
    layering: i8,
    cull: bool,
    tint: [u32; 4],
    levels: (u8, u8),
    dirs: [[u32; 3]; 2],
    overlay_alpha: u32,
    overlay_white: bool,
    glint: [u32; 4],
}

impl MaterialKey {
    fn new(
        texture: Option<&Handle<Image>>,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
    ) -> Self {
        MaterialKey {
            texture: texture.map(Handle::id),
            mode: spec.effective_light_mode() as u32,
            blend,
            depth_bias: spec.depth_bias,
            sort_bias: spec.sort_bias.to_bits(),
            layering: spec.layering,
            cull: spec.cull,
            tint: lit.tint.map(f32::to_bits),
            levels,
            dirs: lit.dirs.map(|d| d.to_array().map(f32::to_bits)),
            overlay_alpha: lit.overlay_alpha.to_bits(),
            overlay_white: lit.overlay_white,
            glint: glint.to_array().map(f32::to_bits),
        }
    }
}

const MAX_SHARED_MATERIALS: usize = 4096;

fn max_rendered_entities() -> usize {
    static MAX: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *MAX.get_or_init(|| env_entity_cap("MC_MAX_ENTITIES", 10_000))
}

pub(crate) fn env_entity_cap(var: &str, default: usize) -> usize {
    std::env::var(var)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(default)
}

impl EntityAssets {
    #[cfg_attr(not(cem), allow(unused_variables))]
    fn spec(&mut self, idx: usize, name: &'static str, model: &ModelGeom) -> &GpuSpec {
        if self.specs.len() <= idx {
            self.specs.resize_with(idx + 1, || None);
        }
        self.specs[idx].get_or_insert_with(|| {
            let layer = (model.layer)();
            #[cfg(cem)]
            let layer = cem::layer(name, layer);
            GpuSpec {
                model: geom::bake(&layer),
            }
        })
    }

    #[cfg(cem)]
    pub(crate) fn forget_models(&mut self) {
        self.specs.clear();
    }

    fn material(
        &mut self,
        texture: Option<Handle<Image>>,
        spec: &RenderSpec,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        self.blended_material(texture, spec, spec.blend, lit, levels, glint, materials)
    }

    #[allow(clippy::too_many_arguments)]
    fn blended_material(
        &mut self,
        texture: Option<Handle<Image>>,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        let key = MaterialKey::new(texture.as_ref(), spec, blend, lit, levels, glint);
        let glint_texture = if glint.z <= 0.0 {
            None
        } else if crate::renderer::glint::is_armor(glint) {
            self.armor_glint_texture.clone()
        } else {
            self.glint_texture.clone()
        };
        self.materials.get(key, lit, materials, || {
            entity_material(texture, spec, blend, lit).with_glint(glint, glint_texture)
        })
    }

    fn item_glint(&self, glint: bool, texture: &Handle<Image>, images: &Assets<Image>) -> Vec4 {
        let glint = glint && self.glint_texture.is_some();
        crate::renderer::glint::scale(glint, Some(texture), images)
    }

    fn armor_glint(&self, spec: &RenderSpec, st: &EntityState) -> Vec4 {
        let foil = self.armor_glint_texture.is_some() && (spec.armor_glint)(st);
        if foil {
            crate::renderer::glint::ARMOR
        } else if self.glint_texture.is_some() && (spec.entity_glint)(st) {
            crate::renderer::glint::ENTITY
        } else {
            Vec4::ZERO
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn layer_material(
        &mut self,
        path: &str,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        glint: Vec4,
        entity_images: &mut EntityImages,
        images: &mut Assets<Image>,
        materials: &mut Assets<EntityMaterial>,
    ) -> Option<(Handle<EntityMaterial>, Handle<Image>)> {
        let texture = entity_images.get(path, images)?;
        let material = self.blended_material(
            Some(texture.clone()),
            spec,
            blend,
            lit,
            levels,
            glint,
            materials,
        );
        Some((material, texture))
    }

    fn block_material(
        &mut self,
        spec: &RenderSpec,
        blend: Blend,
        lit: Lit,
        levels: (u8, u8),
        atlas: &Handle<Image>,
        materials: &mut Assets<EntityMaterial>,
    ) -> Handle<EntityMaterial> {
        self.blended_material(
            Some(atlas.clone()),
            spec,
            blend,
            lit,
            levels,
            Vec4::ZERO,
            materials,
        )
    }

    fn block_model(&mut self, block: &BlockRef, meshes: &mut Assets<Mesh>) -> Option<BlockModel> {
        if let Some(cached) = self.block_meshes.get(block) {
            return cached.clone();
        }
        let built = blockmodel::mesh(*block).map(|built| BlockModel {
            mesh: meshes.add(built.mesh),
            blend: built.blend,
        });
        self.block_meshes.insert(*block, built.clone());
        built
    }

    pub(crate) fn block_mesh_keys(&mut self) -> Vec<(BlockRef, AssetId<Mesh>)> {
        self.block_meshes.retain(|_, mesh| mesh.is_some());
        self.block_meshes
            .iter()
            .filter_map(|(block, model)| Some((*block, model.as_ref()?.mesh.id())))
            .collect()
    }

    pub(crate) fn set_block_blend(&mut self, block: &BlockRef, blend: Blend) {
        if let Some(Some(model)) = self.block_meshes.get_mut(block) {
            model.blend = blend;
        }
    }

    pub(crate) fn forget_block_mesh(&mut self, block: &BlockRef) {
        self.block_meshes.remove(block);
    }

    fn sync_block_mesh_shade(&mut self, meshes: &mut Assets<Mesh>) {
        let unshaded = !crate::renderer::lighting_enabled();
        if unshaded == self.block_meshes_unshaded {
            return;
        }
        self.block_meshes_unshaded = unshaded;
        for (block, model) in &self.block_meshes {
            let (Some(model), Some(rebuilt)) = (model, blockmodel::mesh(*block)) else {
                continue;
            };
            let _ = meshes.insert(model.mesh.id(), rebuilt.mesh);
        }
    }

    fn built_mesh(
        &mut self,
        idx: usize,
        key: &str,
        geom: &BuiltGeom,
        st: &EntityState,
        meshes: &mut Assets<Mesh>,
    ) -> Handle<Mesh> {
        if let Some(cached) = self.built_meshes.get(&(idx, key.to_string())) {
            return cached.clone();
        }
        let handle = meshes.add((geom.build)(st));
        self.built_meshes
            .insert((idx, key.to_string()), handle.clone());
        handle
    }
}

pub(crate) fn repeating_nearest() -> bevy::image::ImageSampler {
    use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::nearest()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SheetAnimation {
    pub frames: u32,
    pub height: u32,
    pub frametime: u32,
}

static SHEET_ANIMATIONS: std::sync::LazyLock<
    parking_lot::Mutex<HashMap<String, Option<SheetAnimation>>>,
> = std::sync::LazyLock::new(Default::default);

pub(crate) fn reset_sheet_animations() {
    SHEET_ANIMATIONS.lock().clear();
}

pub(crate) fn sheet_animation(path: &str) -> Option<SheetAnimation> {
    let cache = &*SHEET_ANIMATIONS;
    if let Some(known) = cache.lock().get(path) {
        return *known;
    }
    let read = || {
        let png = crate::assets_root().join(format!("textures/{path}.png"));
        let meta = crate::platform::assets::read_to_string(png.with_extension("png.mcmeta"))?;
        let json: serde_json::Value = serde_json::from_str(&meta).ok()?;
        let anim = json.get("animation")?;
        let sheet = crate::platform::assets::open_image(&png).ok()?;
        let (width, sheet_height) = (sheet.width(), sheet.height());
        let num = |key: &str| {
            anim.get(key)
                .and_then(serde_json::Value::as_u64)
                .map(|v| v as u32)
        };
        let height = num("height").unwrap_or(width).max(1);
        Some(SheetAnimation {
            frames: (sheet_height / height).max(1),
            height,
            frametime: num("frametime").unwrap_or(1).max(1),
        })
    };
    let found = read();
    cache.lock().insert(path.to_string(), found);
    found
}

#[derive(Resource, Default)]
pub(crate) struct EntityImages {
    nearest: HashMap<String, Option<Handle<Image>>>,
    tiled: HashMap<String, Option<Handle<Image>>>,
}

impl EntityImages {
    pub(crate) fn get(&mut self, path: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
        self.load(path, false, images)
    }

    #[cfg(feature = "skins")]
    pub(crate) fn provide(&mut self, path: String, handle: Handle<Image>) {
        self.nearest.insert(path, Some(handle));
    }

    #[cfg(cem)]
    pub(crate) fn forget(&mut self, ours: fn(&str) -> bool) {
        self.nearest.retain(|path, _| !ours(path));
        self.tiled.retain(|path, _| !ours(path));
    }

    pub(crate) fn forget_missing(&mut self) {
        self.nearest.retain(|_, image| image.is_some());
        self.tiled.retain(|_, image| image.is_some());
    }

    pub(crate) fn tiled(
        &mut self,
        path: &str,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        self.load(path, true, images)
    }

    fn load(
        &mut self,
        path: &str,
        tiled: bool,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let cache = if tiled {
            &mut self.tiled
        } else {
            &mut self.nearest
        };
        if let Some(cached) = cache.get(path) {
            return cached.clone();
        }
        let handle = load_entity_image(path, images);
        match &handle {
            Some(handle) if tiled => {
                if let Some(mut image) = images.get_mut(handle) {
                    image.sampler = repeating_nearest();
                }
            }
            Some(_) => {}
            None => match path.strip_prefix(crate::entities::render::humanoid::armor::STACK_PREFIX)
            {
                Some(rest) => warn!("equipment stack would not compose: {rest}"),
                None => match path
                    .strip_prefix(crate::entities::render::humanoid::trim::TRIM_PREFIX)
                {
                    Some(rest) => warn!("armour trim sprite not made by any atlas source: {rest}"),
                    None => warn!("entity texture not found: textures/{path}.png"),
                },
            },
        }
        cache.insert(path.to_string(), handle.clone());
        handle
    }
}

pub(crate) fn load_entity_image(path: &str, images: &mut Assets<Image>) -> Option<Handle<Image>> {
    let decoded = decode_entity_texture(path)?;
    let (w, h) = decoded.dimensions();
    let image =
        crate::renderer::rgba_image(w, h, decoded.into_raw(), RenderAssetUsages::RENDER_WORLD);
    let handle = images.add(image);
    let path = path.to_owned();
    crate::renderer::reload::track(&handle, move || decode_entity_texture(&path));
    Some(handle)
}

pub(crate) fn open_sheet(path: &str) -> Option<image::RgbaImage> {
    use crate::platform::assets;
    let image = match path.split_once(':') {
        Some((namespace, path)) => image::load_from_memory(&assets::read_namespaced(
            namespace,
            &format!("textures/{path}.png"),
        )?),
        None => assets::open_image(crate::assets_root().join(format!("textures/{path}.png"))),
    };
    Some(image.ok()?.to_rgba8())
}

const MAX_PATCH_TEXTURES: usize = 4096;

pub(crate) fn patch_texture(id: &azalea_registry::identifier::Identifier) -> Option<&'static str> {
    use crate::util::identifier::{DEFAULT_NAMESPACE, plain_parts, valid_namespace, valid_path};
    use std::collections::BTreeSet;
    static SEEN: parking_lot::Mutex<BTreeSet<&'static str>> =
        parking_lot::Mutex::new(BTreeSet::new());

    let (namespace, path) = (id.namespace(), id.path());
    if !valid_namespace(namespace) || !valid_path(path) || !plain_parts(path) {
        return None;
    }
    let name = match namespace {
        DEFAULT_NAMESPACE => path.to_owned(),
        _ => format!("{namespace}:{path}"),
    };
    keep_name(&mut SEEN.lock(), name, MAX_PATCH_TEXTURES)
}

pub(crate) fn keep_name(
    seen: &mut std::collections::BTreeSet<&'static str>,
    name: String,
    max: usize,
) -> Option<&'static str> {
    if let Some(&known) = seen.get(name.as_str()) {
        return Some(known);
    }
    if seen.len() >= max {
        return None;
    }
    let name: &'static str = Box::leak(name.into_boxed_str());
    seen.insert(name);
    Some(name)
}

pub(crate) fn decode_entity_texture(path: &str) -> Option<image::RgbaImage> {
    #[cfg(cem)]
    if let Some(decoded) = cem::decode(path) {
        return decoded;
    }
    let (path, frame) = match path.rsplit_once('#') {
        Some((sheet, frame)) => (sheet, frame.parse::<u32>().ok()),
        None => (path, None),
    };
    use crate::entities::render::humanoid::{armor, trim};
    let mut decoded = if let Some(rest) = path.strip_prefix(armor::STACK_PREFIX) {
        armor::stack(rest)?
    } else if let Some(rest) = path.strip_prefix(trim::TRIM_PREFIX) {
        trim::permuted(rest)?
    } else if let Some(rest) =
        path.strip_prefix(crate::entities::render::monsters::dragon::DISSOLVE_PREFIX)
    {
        crate::entities::render::monsters::dragon::dissolve(rest)?
    } else {
        open_sheet(path)?
    };
    if let Some(frame) = frame {
        let anim = sheet_animation(path)?;
        let y = (frame % anim.frames) * anim.height;
        decoded =
            image::imageops::crop_imm(&decoded, 0, y, decoded.width(), anim.height).to_image();
    }
    Some(decoded)
}

impl Blend {
    pub(crate) fn alpha(self) -> (AlphaMode, f32) {
        match self {
            Blend::Cutout => (AlphaMode::Mask(ALPHA_CUTOUT), ALPHA_CUTOUT),
            Blend::Translucent | Blend::Ghost => (AlphaMode::Blend, ALPHA_CUTOUT),
            Blend::Additive => (AlphaMode::Add, 0.0),
            Blend::WaterMask => (AlphaMode::Blend, 0.0),
        }
    }
}

pub(crate) fn unlit_light_mode(mode: LightMode) -> LightMode {
    match mode {
        LightMode::Cardinal if !crate::renderer::lighting_enabled() => LightMode::Flat,
        mode => mode,
    }
}

#[inline]
pub(crate) fn lit_by(light: crate::renderer::lightmap::CellLight, dirs: [Vec3; 2]) -> Lit {
    Lit {
        tint: [1.0; 4],
        light,
        dirs,
        overlay_alpha: 1.0,
        overlay_white: false,
    }
}

pub(crate) fn relight_unlit(
    materials: &mut Assets<EntityMaterial>,
    handle: &Handle<EntityMaterial>,
    lit: Lit,
    mode: LightMode,
) {
    EntityMaterial::relight(materials, handle, lit);
    let wanted = unlit_light_mode(mode) as u32;
    if materials
        .get(handle)
        .is_some_and(|m| m.params.mode != wanted)
        && let Some(mut material) = materials.get_mut(handle)
    {
        material.params.mode = wanted;
    }
}

fn entity_material(
    texture: Option<Handle<Image>>,
    spec: &RenderSpec,
    blend: Blend,
    lit: Lit,
) -> EntityMaterial {
    let (alpha_mode, cutoff) = blend.alpha();
    let mut material = EntityMaterial::new(
        texture,
        spec.effective_light_mode(),
        alpha_mode,
        cutoff,
        lit,
        spec.depth_bias,
    );
    material.sort_bias = spec.sort_bias;
    material.layering = spec.layering;
    material.cull = spec.cull || blend == Blend::Ghost;
    material
}

fn layer_tint(spec: &RenderSpec, st: &EntityState, ghost: bool) -> [f32; 4] {
    let mut tint = (spec.tint)(st);
    if ghost {
        tint[3] *= GHOST_ALPHA;
    }
    tint
}

pub(crate) fn light_levels(st: &EntityState) -> (u8, u8) {
    entity_levels(&crate::client::worldsync::light_map().read(), st)
}

pub(crate) fn entity_levels(
    light: &crate::lighting::level::LightMap,
    st: &EntityState,
) -> (u8, u8) {
    if let Some(levels) = st.frozen_light {
        return levels;
    }
    if st.kind == EntityKind::FallingBlock {
        return block_model_levels(light, st);
    }
    if let Some(levels) = pinned_levels(st.extras.brightness_override) {
        return levels;
    }
    use crate::renderer::lightmap::{cell_of, levels_in};
    let eye = [st.pos[0], st.pos[1] + f64::from(st.eye_height), st.pos[2]];
    let (block, sky) = levels_in(light, cell_of(eye));
    (block_light_level(st, block), sky)
}

fn pinned_levels(packed: i32) -> Option<(u8, u8)> {
    (packed != -1).then_some((((packed >> 4) & 15) as u8, ((packed >> 20) & 15) as u8))
}

fn block_model_levels(light: &crate::lighting::level::LightMap, st: &EntityState) -> (u8, u8) {
    let x = st.pos[0].floor() as i32;
    let y = (st.pos[1] + f64::from(st.bounding_box_height)).floor() as i32;
    let z = st.pos[2].floor() as i32;
    let cells = [
        (x, y, z),
        (x + 1, y, z),
        (x - 1, y, z),
        (x, y + 1, z),
        (x, y - 1, z),
        (x, y, z + 1),
        (x, y, z - 1),
    ];
    crate::renderer::lightmap::resolved_levels(light.avg_at(&cells))
}

fn block_light_level(st: &EntityState, cell: u8) -> u8 {
    let base = crate::renderer::lightmap::fire_block_light(cell, st.display_fire);
    match st.kind {
        EntityKind::MagmaCube
        | EntityKind::Vex
        | EntityKind::Wither
        | EntityKind::WitherSkull
        | EntityKind::ShulkerBullet
        | EntityKind::Blaze
        | EntityKind::Allay
        | EntityKind::DragonFireball
        | EntityKind::EyeOfEnder
        | EntityKind::Fireball
        | EntityKind::SmallFireball => 15,
        EntityKind::GlowSquid => {
            let glow = glow_squid_light(st.extras.dark_ticks_remaining);
            if glow == 15 { 15 } else { glow.max(base) }
        }
        EntityKind::GlowItemFrame => base.max(5),
        EntityKind::ExperienceOrb => (base + 7).min(15),
        _ => base,
    }
}

fn glow_squid_light(dark_ticks: i32) -> u8 {
    let factor = 1.0 - dark_ticks as f32 / 10.0;
    let level = if factor < 0.0 {
        0.0
    } else if factor > 1.0 {
        15.0
    } else {
        factor * 15.0
    };
    level as u8
}

#[cfg(test)]
mod display_tests {
    use super::*;

    fn reference(display: &state::DisplayPose, outer: Quat) -> bevy::math::Mat4 {
        use bevy::math::Mat4;
        Mat4::from_quat(outer)
            * Mat4::from_translation(Vec3::from(display.translation))
            * Mat4::from_quat(display_quat(display.left_rotation))
            * Mat4::from_scale(Vec3::from(display.scale))
            * Mat4::from_quat(display_quat(display.right_rotation))
    }

    fn drawn(display: &state::DisplayPose, outer: Quat) -> bevy::math::Mat4 {
        let (transform, leftover) = display_transform(display, outer, Quat::IDENTITY);
        let mut m = transform.to_matrix();
        if let Some(right) = leftover {
            m *= bevy::math::Mat4::from_quat(right);
        }
        m
    }

    fn close(a: bevy::math::Mat4, b: bevy::math::Mat4) -> bool {
        a.to_cols_array()
            .iter()
            .zip(b.to_cols_array().iter())
            .all(|(x, y)| (x - y).abs() < 1.0e-5)
    }

    #[test]
    fn a_uniform_scale_folds_the_right_rotation_away() {
        let right = Quat::from_rotation_x(0.7);
        let display = state::DisplayPose {
            scale: [2.0; 3],
            right_rotation: right.to_array(),
            translation: [1.0, 2.0, 3.0],
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_y(0.3);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_none());
        assert!(close(drawn(&display, outer), reference(&display, outer)));
    }

    #[test]
    fn no_right_rotation_folds_at_any_scale() {
        let display = state::DisplayPose {
            scale: [3.0, 0.5, 1.0],
            left_rotation: Quat::from_rotation_z(0.4).to_array(),
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_y(1.1);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_none());
        assert!(close(drawn(&display, outer), reference(&display, outer)));
    }

    #[test]
    fn a_shear_is_left_over_and_reproduces_the_reference() {
        let display = state::DisplayPose {
            scale: [2.0, 0.5, 1.0],
            right_rotation: Quat::from_rotation_y(0.9).to_array(),
            translation: [0.0, 1.0, 0.0],
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_x(0.2);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_some(), "a shear must not be folded away");
        assert!(close(drawn(&display, outer), reference(&display, outer)));
        let folded = Transform {
            translation: outer * Vec3::from(display.translation),
            rotation: outer * display_quat(display.right_rotation),
            scale: Vec3::from(display.scale),
        };
        assert!(!close(folded.to_matrix(), reference(&display, outer)));
    }

    #[test]
    fn view_range_culls_only_displays() {
        let mut st = EntityState::new(0, EntityKind::BlockDisplay);
        let camera = CameraView::default();
        st.pos = [0.0, 0.0, 100.0];
        assert!(within_view_range(&st, &camera), "a pig is never culled");

        st.extras.shared_mut().display = Some(Box::new(state::Display {
            view_range: 1.0,
            ..state::Display::default()
        }));
        assert!(within_view_range(&st, &camera));
        st.pos = [0.0, 0.0, 65.0];
        assert!(!within_view_range(&st, &camera));
    }
}

#[cfg(test)]
mod patch_texture_tests {
    #[test]
    fn names_stop_at_the_cap() {
        let mut seen = std::collections::BTreeSet::new();
        let mut keep = |name: &str| super::keep_name(&mut seen, name.to_owned(), 2);
        assert_eq!(keep("a"), Some("a"));
        assert_eq!(keep("b"), Some("b"));
        assert_eq!(keep("c"), None);
        assert_eq!(keep("a"), Some("a"));
    }
}

#[cfg(test)]
mod display_culling_tests {
    use super::*;

    fn part(base: Vec3) -> (Transform, Option<Quat>) {
        let composed = Transform {
            translation: base + Vec3::new(0.3, 1.2, -0.7),
            rotation: Quat::from_euler(EulerRot::YXZ, 0.8, -0.4, 0.2),
            scale: Vec3::new(0.5, 2.0, -1.5),
        };
        (composed, Some(Quat::from_rotation_z(0.6)))
    }

    #[test]
    fn the_local_box_contains_the_world_box() {
        let base = Vec3::new(10.0, 64.0, -20.0);
        let (composed, leftover) = part(base);
        let stored = with_slack(&culling_box(3.0, 2.0, base, &composed, leftover).unwrap());
        let inverse = (composed.to_matrix() * Mat4::from_quat(leftover.unwrap())).inverse();
        for corner in 0..8 {
            let pick = |bit: i32, low: f32, high: f32| if corner & bit == 0 { low } else { high };
            let world = base + Vec3::new(pick(1, -1.5, 1.5), pick(2, 0.0, 2.0), pick(4, -1.5, 1.5));
            let off = (inverse.transform_point3(world) - Vec3::from(stored.center)).abs();
            assert!(
                off.cmple(Vec3::from(stored.half_extents)).all(),
                "{corner}: {off}"
            );
        }
    }

    #[test]
    fn moving_keeps_the_stored_box() {
        let need = |base: Vec3| {
            let (composed, leftover) = part(base);
            culling_box(3.0, 2.0, base, &composed, leftover).unwrap()
        };
        let stored = with_slack(&need(Vec3::new(10.0, 64.0, -20.0)));
        assert!(still_covers(
            &stored,
            &need(Vec3::new(913.37, 71.9, -640.21))
        ));
        let mut other = need(Vec3::ZERO);
        other.half_extents *= 1.1;
        assert!(!still_covers(&stored, &other));
        other.half_extents *= 0.5;
        assert!(!still_covers(&stored, &other));
    }

    #[test]
    fn a_flat_display_has_no_box() {
        let flat = Transform::from_scale(Vec3::new(1.0, 0.0, 1.0));
        assert!(culling_box(1.0, 1.0, Vec3::ZERO, &flat, None).is_none());
    }
}

#[cfg(test)]
mod light_tests {
    use super::*;

    #[test]
    fn an_unhit_glow_squid_is_full_bright() {
        assert_eq!(glow_squid_light(0), 15);
    }

    #[test]
    fn a_hit_glow_squid_stays_dark_until_the_last_ten_ticks() {
        assert_eq!(glow_squid_light(100), 0);
        assert_eq!(glow_squid_light(11), 0);
        assert_eq!(glow_squid_light(10), 0);
        assert_eq!(glow_squid_light(5), 7);
        assert_eq!(glow_squid_light(1), 13);
    }

    #[test]
    fn a_display_brightness_override_unpacks_to_its_two_levels() {
        let packed = (7i32 << 4) | (3i32 << 20);
        assert_eq!((packed >> 4) & 15, 7);
        assert_eq!((packed >> 20) & 15, 3);
    }
}

struct SingleNode {
    node: Entity,
    copies: Vec<Entity>,
    key: GeomKey,
    display: Transform,
    bounds: Option<(Vec3, Vec3)>,
    material: Option<Handle<EntityMaterial>>,
    collapsed: bool,
    held: Option<Box<crate::renderer::anim::HeldItem>>,
    branch: u64,
}

impl SingleNode {
    fn new(node: Entity, copies: Vec<Entity>, collapsed: bool) -> SingleNode {
        SingleNode {
            node,
            copies,
            key: GeomKey::Unresolved,
            display: Transform::IDENTITY,
            bounds: None,
            material: None,
            collapsed,
            held: None,
            branch: 0,
        }
    }
}

#[cfg(feature = "skins")]
type WornSkins<'w> = Option<ResMut<'w, crate::renderer::skin::SkinTextures>>;
#[cfg(not(feature = "skins"))]
type WornSkins<'w> = Option<Res<'w, NoSkins>>;
#[cfg(not(feature = "skins"))]
#[derive(Resource)]
struct NoSkins;

#[cfg(feature = "skins")]
fn worn_skin(
    skins: &mut WornSkins,
    entity_images: &mut EntityImages,
    images: &mut Assets<Image>,
    geom: &ItemGeom,
    st: &EntityState,
) -> Option<Handle<Image>> {
    if !matches!(geom.anchor, Some(Anchor::Head(_))) {
        return None;
    }
    let skin = st.extras.head.profile_skin.as_ref()?;
    skins.as_mut()?.profile_texture(skin, entity_images, images)
}
#[cfg(not(feature = "skins"))]
fn worn_skin(
    _skins: &mut WornSkins,
    _entity_images: &mut EntityImages,
    _images: &mut Assets<Image>,
    _geom: &ItemGeom,
    _st: &EntityState,
) -> Option<Handle<Image>> {
    None
}

#[derive(PartialEq)]
enum GeomKey {
    Unresolved,
    Named(Box<str>),
    Block(BlockRef),
}

impl GeomKey {
    fn resolved(&self) -> bool {
        match self {
            GeomKey::Unresolved => false,
            GeomKey::Named(name) => !name.is_empty(),
            GeomKey::Block(_) => true,
        }
    }

    fn is_named(&self, name: &str) -> bool {
        matches!(self, GeomKey::Named(held) if &**held == name)
    }
}

enum RigBody {
    Baked(BakedRig),
    Single(SingleNode),
}

struct BakedRig {
    node: Entity,
    mesh: Option<Handle<Mesh>>,
    baked: Option<BakedPose>,
}

#[derive(PartialEq)]
struct BakedPose {
    states: Vec<PartState>,
    base: Mat4,
}

struct LayerRig {
    spec: usize,
    pose_root: Entity,
    extra: Entity,
    hook: Entity,
    body: RigBody,
    texture: TexturePath,
    material: Option<Handle<EntityMaterial>>,
    tex: Option<Handle<Image>>,
    blend: Option<Blend>,
    lit: Lit,
    glint: Vec4,
    states: Vec<PartState>,
    glow: u32,
    outline_only: bool,
}

impl LayerRig {
    fn new(spec: usize, node: Entity, body: RigBody) -> LayerRig {
        LayerRig {
            spec,
            pose_root: node,
            extra: node,
            hook: node,
            body,
            texture: TexturePath::Borrowed(""),
            material: None,
            tex: None,
            blend: None,
            lit: Lit::full_bright(),
            glint: Vec4::ZERO,
            states: Vec::new(),
            glow: 0,
            outline_only: false,
        }
    }
}

struct EntityRig {
    kind: EntityKind,
    carried: Option<Carried>,
    layers: Vec<Option<LayerRig>>,
}

#[derive(Resource, Default)]
pub struct EntityRigs {
    live: HashMap<i32, EntityRig>,
    pub(crate) displays: block_displays::BlockDisplays,
}

impl EntityRigs {
    pub fn contains(&self, id: i32) -> bool {
        self.live.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.live.len() + self.displays.len()
    }

    #[cfg(cem)]
    pub(crate) fn despawn_all(&mut self, commands: &mut Commands) {
        for (_, rig) in self.live.drain() {
            for layer in rig.layers.iter().flatten() {
                commands.entity(layer.pose_root).despawn();
            }
        }
    }

    #[cfg(feature = "shader_support")]
    pub(crate) fn roots(&self) -> impl Iterator<Item = (Entity, EntityKind)> + '_ {
        self.live.values().flat_map(|rig| {
            rig.layers
                .iter()
                .flatten()
                .map(move |layer| (layer.pose_root, rig.kind))
        })
    }
}

#[derive(Component)]
pub struct EntityRigNode;

#[derive(Resource, Default)]
pub struct CarriedEntities(pub Vec<EntityState>);

#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct EntitySync;

pub struct EntityPlugin;

impl Plugin for EntityPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EntityAssets>()
            .init_resource::<EntityRigs>()
            .init_resource::<CarriedEntities>()
            .init_resource::<crate::renderer::maps::MapTextures>()
            .insert_resource(Registry::build())
            .add_systems(
                Update,
                (
                    crate::renderer::maps::upload_maps,
                    sync_entities.in_set(EntitySync),
                )
                    .chain()
                    .after(crate::renderer::FrameViewSystems)
                    .run_if(in_state(crate::renderer::AppState::InGame)),
            )
            .add_systems(
                OnExit(crate::renderer::AppState::InGame),
                block_displays::forget_block_displays,
            );
        let pose = block_displays::pose_block_displays
            .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
            .run_if(in_state(crate::renderer::AppState::InGame));
        #[cfg(feature = "budget")]
        let pose = pose.after(crate::renderer::systems::budget_post_end);
        app.add_systems(PostUpdate, pose);
        app.init_resource::<flame::FlameAssets>()
            .init_resource::<EntityImages>()
            .init_resource::<fishing_line::FishingLines>()
            .init_resource::<shadow::EntityShadows>()
            .init_resource::<leash::Leashes>()
            .init_resource::<elder_guardian::ElderGuardianCurse>()
            .init_resource::<beams::Beams>()
            .add_systems(
                Update,
                (
                    flame::sync_flames,
                    fishing_line::sync_fishing_lines,
                    shadow::sync_shadows.run_if(shadow::enabled),
                    shadow::hide_shadows.run_if(not(shadow::enabled)),
                    leash::sync_leashes,
                    elder_guardian::sync_elder_guardian,
                    beams::sync_beams,
                )
                    .after(crate::renderer::FrameViewSystems)
                    .run_if(in_state(crate::renderer::AppState::InGame)),
            )
            .add_systems(
                OnExit(crate::renderer::AppState::InGame),
                (
                    elder_guardian::clear_elder_guardian,
                    leash::clear_leashes,
                    beams::clear_beams,
                    shadow::hide_shadows,
                ),
            );
        #[cfg(cem)]
        app.add_systems(OnExit(crate::renderer::AppState::InGame), cem::forget);
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_entities(
    mut commands: Commands,
    view: Res<crate::renderer::FrameView>,
    registry: Res<Registry>,
    mut assets: ResMut<EntityAssets>,
    mut rigs: ResMut<EntityRigs>,
    (mut images, mut entity_images): (ResMut<Assets<Image>>, ResMut<EntityImages>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<EntityMaterial>>,
    mut item_assets: ResMut<crate::renderer::item_assets::ItemAssets>,
    (
        map_textures,
        block_atlas,
        lightmap,
        carried,
        origin,
        glint_texture,
        armor_glint_texture,
        mut skins,
    ): (
        Res<crate::renderer::maps::MapTextures>,
        Res<crate::renderer::systems::BlockAtlasHandle>,
        Res<crate::renderer::systems::LightmapState>,
        Res<CarriedEntities>,
        Res<RenderOrigin>,
        Option<Res<crate::renderer::glint::GlintTexture>>,
        Option<Res<crate::renderer::glint::ArmorGlintTexture>>,
        WornSkins<'_>,
    ),
    mut nodes: Query<(&mut Transform, &mut Visibility), With<EntityRigNode>>,
    (mut globals, mut culling): (
        Query<&mut GlobalTransform, With<EntityRigNode>>,
        Query<(Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>), With<EntityRigNode>>,
    ),
    mut mats: Query<&mut EntityLook>,
    (mut variant_tick, mut frame, mut seen, mut idx, mut first_ids, mut glowing): (
        Local<u32>,
        Local<Vec<EntityState>>,
        Local<HashMap<i32, (EntityKind, Option<Carried>)>>,
        Local<Vec<(block_displays::CapKey, usize)>>,
        Local<HashMap<[u64; 3], i32>>,
        Local<HashMap<i32, u32>>,
    ),
) {
    crate::prof_span!("render:sync_entities");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Entities);
    *variant_tick = variant_tick.wrapping_add(1);
    let recompute_variants = *variant_tick % 4 == 0;
    let origin = *origin;
    let camera = CameraView::of(&view);
    if assets.glint_texture.is_none()
        && let Some(glint) = &glint_texture
    {
        assets.glint_texture = Some(glint.0.clone());
    }
    if assets.armor_glint_texture.is_none()
        && let Some(glint) = &armor_glint_texture
    {
        assets.armor_glint_texture = Some(glint.0.clone());
    }
    assets.sync_block_mesh_shade(&mut meshes);

    let cap = max_rendered_entities();
    let anims = &*view.entities;
    let partial = view.partial;
    let chosen = if anims.len() <= cap {
        None
    } else {
        let first_ids = &mut *first_ids;
        first_ids.clear();
        for anim in anims.iter().filter(|anim| feed::is_display(anim.kind)) {
            let first = first_ids
                .entry(anim.position(partial).map(f64::to_bits))
                .or_insert(anim.id);
            *first = anim.id.min(*first);
        }
        let idx = &mut *idx;
        idx.clear();
        idx.extend(anims.iter().enumerate().map(|(i, anim)| {
            let pos = anim.position(partial);
            let d = camera.distance_squared_to(pos).sqrt();
            let group = if feed::is_display(anim.kind) {
                first_ids.get(&pos.map(f64::to_bits))
            } else {
                None
            };
            (
                ((d * 0.5) as i32, group.copied().unwrap_or(anim.id), anim.id),
                i,
            )
        }));
        block_displays::cut_to_cap(idx, cap);
        Some(idx.as_slice())
    };
    let rigs = &mut *rigs;
    rigs.displays.plan(
        &view.entities,
        chosen,
        !crate::renderer::terrain::pack_drawing(),
        |block| assets.block_model(&BlockRef::State(block), &mut meshes),
    );
    let rest = rigs.displays.rest().iter().map(|&i| &anims[i as usize]);
    let frame = &mut *frame;
    frame.clear();
    frame.extend(
        rest.clone()
            .filter(|e| !draws_nothing(e, &registry, view.gamemode))
            .map(|e| e.sample(partial)),
    );
    if !view.item_pickups.is_empty() {
        let replaced: std::collections::HashSet<i32> = view
            .item_pickups
            .iter()
            .filter_map(|p| p.replaces())
            .collect();
        if !replaced.is_empty() {
            frame.retain(|st| !replaced.contains(&st.id));
        }
        frame.extend(
            view.item_pickups
                .iter()
                .filter(|p| p.drawn())
                .map(|p| p.sample(view.world_partial)),
        );
    }
    beams::aim_guardians(frame, &view);
    let glowing = &mut *glowing;
    glowing.clear();
    glowing.extend(
        rest.filter(|a| a.outline() != 0)
            .map(|a| (a.id, a.outline())),
    );

    let seen = &mut *seen;
    seen.clear();
    seen.reserve(frame.len());
    for st in frame.iter().chain(&carried.0) {
        seen.insert(st.id, (st.kind, st.carrier.and_then(|c| c.specs)));
    }
    rigs.live.retain(|id, rig| {
        let keep = seen.get(id) == Some(&(rig.kind, rig.carried));
        if !keep {
            for layer in rig.layers.iter().flatten() {
                commands.entity(layer.pose_root).despawn();
            }
        }
        keep
    });

    let dirs = diffuse_lights(crate::renderer::dimension::current());
    let light = crate::client::worldsync::light_map().read();
    assets.lights.begin(&lightmap.current);
    assets.materials.begin_frame();

    let mut copy_locals: Vec<Transform> = Vec::new();
    let mut posed: Vec<PosedPart> = Vec::new();
    let mut hidden_states: Vec<PartState> = Vec::new();

    for st in frame.iter().chain(&carried.0) {
        let spec_ids = registry.specs_for_state(st);
        if spec_ids.is_empty() {
            continue;
        }
        let in_range = within_view_range(st, &camera);
        let levels = entity_levels(&light, st);
        let lit = lit_by(
            assets.lights.get(&lightmap.current, levels.0, levels.1),
            dirs,
        );

        let rig = rigs.live.entry(st.id).or_insert_with(|| EntityRig {
            kind: st.kind,
            carried: st.carrier.and_then(|c| c.specs),
            layers: spec_ids.iter().map(|_| None).collect(),
        });
        let mut held: Option<(RootPose, Anchors)> = None;
        let mut body_seen = false;
        let hidden = crate::session::invisible_to(st.is_invisible, view.gamemode);
        let body = BodyDraw::of(st.is_invisible, hidden);

        for (slot, &idx) in rig.layers.iter_mut().zip(spec_ids) {
            let spec = &registry.specs[idx];
            let (levels, lit) = match (spec.levels)(st, levels) {
                own if own == levels => (levels, lit),
                own => (
                    own,
                    Lit {
                        light: assets.lights.get(&lightmap.current, own.0, own.1),
                        ..lit
                    },
                ),
            };
            let flash = fuse_flash_alpha(st, spec);
            let lit = Lit {
                overlay_alpha: flash.unwrap_or(1.0),
                overlay_white: flash.is_some(),
                ..lit
            };
            let glow = match glowing.get(&st.id) {
                Some(&argb)
                    if !matches!(spec.geom, Geom::Built(_)) && display_leftover(st).is_none() =>
                {
                    argb
                }
                _ => 0,
            };
            let is_body = !body_seen
                && spec.respects_invisibility
                && matches!(spec.geom, Geom::Model(_))
                && (spec.visible)(st);
            body_seen |= is_body;
            let ghost = is_body && body == BodyDraw::Ghost;
            let gone = spec.respects_invisibility && st.is_invisible && !ghost;
            let outline_only = gone
                && in_range
                && glow != 0
                && (is_body || spec.outlined_while_invisible)
                && (spec.visible)(st)
                && !matches!(spec.light_mode(), LightMode::Emissive | LightMode::Text)
                && !crate::renderer::terrain::pack_drawing();
            let show = outline_only
                || in_range
                    && !gone
                    && (spec.visible)(st)
                    && match &spec.geom {
                        Geom::Item(geom) => geom.holds(st),
                        _ => true,
                    };
            if !show
                && gone
                && in_range
                && let Some(hook) = spec.anchors
                && let Geom::Model(model) = &spec.geom
                && wants_anchors(st, spec_ids, &registry)
                && (spec.visible)(st)
            {
                let gpu = assets.spec(idx, spec.name, model);
                hidden_states.clear();
                hidden_states.extend(gpu.model.parts.iter().map(|p| PartState::from(p.initial)));
                gpu.model.reset_pose(&mut hidden_states);
                (model.setup)(&gpu.model, &mut hidden_states, st);
                let root = spec.root.pose(st, &camera);
                held = Some(held_anchors(hook, &gpu.model, &hidden_states, st, &root));
            }
            if slot.is_none() {
                if !show {
                    continue;
                }
                *slot = Some(spawn_layer(
                    &mut commands,
                    &mut assets,
                    idx,
                    spec,
                    st,
                    ghost,
                    lit,
                    levels,
                    &mut entity_images,
                    &mut images,
                    &mut materials,
                ));
                continue;
            }
            let layer = slot.as_mut().unwrap();
            if let Ok((_, mut visibility)) = nodes.get_mut(layer.pose_root) {
                visibility.set_if_neq(shown(show));
            }
            crate::renderer::outline::set_glowing(
                &mut commands,
                layer.pose_root,
                &mut layer.glow,
                glow,
            );
            crate::renderer::outline::set_outline_only(
                &mut commands,
                layer.pose_root,
                &mut layer.outline_only,
                outline_only,
            );
            if !show {
                continue;
            }

            let anchor = match &spec.geom {
                Geom::Item(geom) => geom.anchor,
                Geom::Model(geom) => geom.anchor,
                _ => None,
            };
            let mount = match &spec.geom {
                Geom::Block(geom) => geom.mount,
                _ => None,
            };
            if matches!(spec.geom, Geom::Model(_)) {
                layer.blend = ghost.then_some(Blend::Ghost);
            }
            let lit = Lit {
                tint: layer_tint(spec, st, ghost),
                overlay_alpha: if anchor.is_some() || mount.is_some_and(|m| !m.hurt_overlay) {
                    1.0
                } else {
                    overlay_alpha(st, spec)
                },
                ..lit
            };
            let mut placement = Transform::IDENTITY;
            copy_locals.clear();
            let mut root = match (anchor, mount, &held) {
                (Some(_), _, Some((root, _))) => *root,
                (_, Some(mount), Some((root, _))) if mount.on_part => *root,
                _ => spec.root.pose(st, &camera),
            };
            match (&spec.geom, &mut layer.body) {
                (Geom::Model(model), RigBody::Baked(baked)) => {
                    if recompute_variants {
                        let texture = model_texture(spec, model, st);
                        let glint = assets.armor_glint(spec, st);
                        if texture != layer.texture || glint != layer.glint || layer.tex.is_none() {
                            if let Some((material, tex)) = assets.layer_material(
                                &texture,
                                spec,
                                layer.blend.unwrap_or(spec.blend),
                                lit,
                                levels,
                                glint,
                                &mut entity_images,
                                &mut images,
                                &mut materials,
                            ) {
                                if let Ok(mut slot) = mats.get_mut(baked.node) {
                                    slot.0 = material.clone();
                                } else {
                                    commands
                                        .entity(baked.node)
                                        .insert(EntityLook(material.clone()));
                                }
                                layer.material = Some(material);
                                layer.tex = Some(tex);
                                layer.lit = lit;
                                layer.texture = texture;
                                layer.glint = glint;
                            } else if texture != layer.texture {
                                if layer.tex.take().is_some() {
                                    commands.entity(baked.node).remove::<EntityLook>();
                                }
                                layer.material = None;
                                layer.texture = texture;
                                layer.glint = glint;
                            }
                        }
                    }
                    let gpu = assets.specs[layer.spec]
                        .as_ref()
                        .expect("a baked layer's spec is baked when the layer spawns");
                    gpu.model.reset_pose(&mut layer.states);
                    (model.setup)(&gpu.model, &mut layer.states, st);
                    if let Some(hook) = spec.anchors
                        && wants_anchors(st, spec_ids, &registry)
                    {
                        held = Some(held_anchors(hook, &gpu.model, &layer.states, st, &root));
                    }
                    let base = match (anchor, &held) {
                        (None, _) => layer_base(&root),
                        (Some(anchor), Some((_, anchors))) => anchored_pose(anchor, anchors, st),
                        (Some(_), None) => continue,
                    };

                    let stale = baked
                        .baked
                        .as_ref()
                        .is_none_or(|b| b.states != layer.states || b.base != base);
                    if stale {
                        gpu.model.pose_parts(&layer.states, base, &mut posed);
                        let aabb = match &baked.mesh {
                            Some(handle) => meshes.get_mut(handle).map(|mut mesh| {
                                bake::layer(&mut mesh, &gpu.model, &posed, &layer.states)
                            }),
                            None => {
                                let mut mesh = Mesh::new(
                                    PrimitiveTopology::TriangleList,
                                    RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
                                );
                                let aabb =
                                    bake::layer(&mut mesh, &gpu.model, &posed, &layer.states);
                                if mesh.count_vertices() > 0 {
                                    let handle = meshes.add(mesh);
                                    commands
                                        .entity(baked.node)
                                        .insert(EntityMesh(handle.clone()));
                                    baked.mesh = Some(handle);
                                }
                                Some(aabb)
                            }
                        };
                        if let Some(aabb) = aabb {
                            commands.entity(baked.node).insert(aabb);
                            let prev = baked.baked.get_or_insert_with(|| BakedPose {
                                states: Vec::new(),
                                base: Mat4::IDENTITY,
                            });
                            prev.states.clear();
                            prev.states.extend_from_slice(&layer.states);
                            prev.base = base;
                        }
                    }
                }
                (Geom::Item(geom), RigBody::Single(single)) => {
                    use crate::renderer::item_assets::ItemUse;
                    let context = geom.display_for(st);
                    let owner = Some(item_owner(st));
                    let anchored = geom.stack(st).map(|(stack, using)| {
                        let use_ = ItemUse {
                            owner,
                            ..ItemUse::of(stack, using, st.extras.ticks_using_item)
                        };
                        let branch = item_assets.branch(stack.model_id(), context, use_);
                        let changed = branch != single.branch
                            || single.held.as_deref().is_none_or(|prev| {
                                !prev.same_model(stack) || prev.profile_skin != stack.profile_skin
                            });
                        (stack, use_, branch, changed)
                    });
                    let item = match anchored {
                        Some((stack, _, branch, true)) => {
                            single.held = Some(Box::new(stack.clone()));
                            single.branch = branch;
                            Some((geom.item)(st))
                        }
                        Some(_) => None,
                        None if recompute_variants => {
                            let use_ = ItemUse {
                                owner,
                                ..ItemUse::of(&st.extras.item, false, 0.0)
                            };
                            let branch =
                                item_assets.branch(st.extras.item.model_id(), context, use_);
                            let item = (geom.item)(st);
                            (branch != single.branch || !single.key.is_named(&item)).then(|| {
                                single.branch = branch;
                                item
                            })
                        }
                        None => None,
                    };
                    let use_ = anchored.map_or_else(
                        || ItemUse {
                            owner,
                            ..ItemUse::of(&st.extras.item, false, 0.0)
                        },
                        |(_, use_, ..)| use_,
                    );
                    if let Some(item) = item {
                        single.key = GeomKey::Named(Box::from(&*item));
                        let skin = worn_skin(&mut skins, &mut entity_images, &mut images, geom, st);
                        let built = item_assets
                            .get(&item, context, use_, &mut meshes, &mut images)
                            .map(|gpu| {
                                (
                                    gpu.mesh.clone(),
                                    skin.unwrap_or_else(|| gpu.texture.clone()),
                                    gpu.transform(context),
                                    gpu.bounds,
                                )
                            });
                        let built = built.map(|(mesh, texture, display, bounds)| {
                            let glint = assets.item_glint(geom.foil(st), &texture, &images);
                            let material = assets.material(
                                Some(texture.clone()),
                                spec,
                                lit,
                                levels,
                                glint,
                                &mut materials,
                            );
                            (mesh, material, texture, display, bounds, glint)
                        });
                        match built {
                            Some((mesh, material, texture, display, bounds, glint)) => {
                                single.display = match geom.anchor {
                                    Some(Anchor::Head(_)) if is_skull(st.extras.head.id) => {
                                        SKULL_ITEM_UNDO
                                    }
                                    Some(Anchor::Hand { right }) => item_display_transform(
                                        &crate::renderer::player_model::handed(&display, !right),
                                    ),
                                    _ => item_display_transform(&display),
                                };
                                single.bounds = Some(display_bounds(bounds, &single.display));
                                layer.material = Some(material.clone());
                                layer.tex = Some(texture);
                                layer.lit = lit;
                                layer.glint = glint;
                                insert_copies(&mut commands, &single.copies, &mesh, &material);
                            }
                            None => {
                                single.display = Transform::IDENTITY;
                                single.bounds = None;
                                clear_copies(&mut commands, &single.copies);
                            }
                        }
                    } else if recompute_variants
                        && single.bounds.is_some()
                        && let Some(skin) =
                            worn_skin(&mut skins, &mut entity_images, &mut images, geom, st)
                        && layer.tex.as_ref() != Some(&skin)
                    {
                        let material = assets.material(
                            Some(skin.clone()),
                            spec,
                            lit,
                            levels,
                            layer.glint,
                            &mut materials,
                        );
                        point_copies(&single.copies, &material, &mut mats);
                        layer.material = Some(material);
                        layer.tex = Some(skin);
                        layer.lit = lit;
                    } else if recompute_variants
                        && single.bounds.is_some()
                        && (geom.foil(st) || layer.glint.z > 0.0)
                        && let Some(texture) = layer.tex.clone()
                    {
                        let glint = assets.item_glint(geom.foil(st), &texture, &images);
                        if glint != layer.glint {
                            let material = assets.material(
                                Some(texture),
                                spec,
                                lit,
                                levels,
                                glint,
                                &mut materials,
                            );
                            point_copies(&single.copies, &material, &mut mats);
                            layer.material = Some(material);
                            layer.lit = lit;
                            layer.glint = glint;
                        }
                    }
                    let pose = match geom.anchor {
                        None => Some((geom.inner)(st)),
                        Some(anchor) => held
                            .as_ref()
                            .map(|(_, a)| Transform::from_matrix(anchored_pose(anchor, a, st))),
                    };
                    if let Some(pose) = pose
                        && let Some((min, max)) = single.bounds
                    {
                        placement = pose;
                        placement.translation.y += geom.lift.offset(min.y, max.y);
                        let (count, seed) = match &geom.cluster {
                            Some(cluster) => {
                                (rendered_amount((cluster.count)(st)), (cluster.seed)(st))
                            }
                            None => (1, 0),
                        };
                        let display = single.display;
                        cluster_offsets(count, max.z - min.z, seed, |offset| {
                            copy_locals
                                .push(Transform::from_translation(offset).mul_transform(display));
                        });
                    }
                }
                (Geom::Block(geom), RigBody::Single(single)) => {
                    let taking_over = rigs.displays.leaving(st.id);
                    if recompute_variants || taking_over {
                        let block = (geom.block)(st);
                        let key = match block {
                            Some(block) => GeomKey::Block(block),
                            None => GeomKey::Unresolved,
                        };
                        if key != single.key {
                            single.key = key;
                            let built = block.as_ref().and_then(|b| {
                                let BlockModel { mesh, blend } =
                                    assets.block_model(b, &mut meshes)?;
                                let atlas = block_atlas.0.clone();
                                let material = assets.block_material(
                                    spec,
                                    blend,
                                    lit,
                                    levels,
                                    &atlas,
                                    &mut materials,
                                );
                                Some((mesh, blend, material, atlas))
                            });
                            match built {
                                Some((mesh, blend, material, atlas)) => {
                                    layer.blend = Some(blend);
                                    layer.material = Some(material.clone());
                                    layer.tex = Some(atlas);
                                    layer.lit = lit;
                                    insert_copies(&mut commands, &single.copies, &mesh, &material);
                                }
                                None => {
                                    single.key = GeomKey::Unresolved;
                                    clear_copies(&mut commands, &single.copies);
                                }
                            }
                        }
                    }
                    if taking_over {
                        rigs.displays.hand_over(st.id);
                    }
                    if single.key.resolved() {
                        match mount {
                            None => copy_locals.push(Transform::IDENTITY),
                            Some(mount) => {
                                let start = if mount.on_part {
                                    held.as_ref().map(|(_, anchors)| anchors.block)
                                } else {
                                    let base = layer_base(&root);
                                    root.hook = Transform::IDENTITY;
                                    Some(base)
                                };
                                if let Some(start) = start {
                                    placement = Transform::from_matrix(start * (mount.pose)(st));
                                    copy_locals.push(Transform::IDENTITY);
                                }
                            }
                        }
                    }
                }
                (Geom::Built(geom), RigBody::Single(single)) => {
                    if recompute_variants {
                        let texture = (geom.texture)(st);
                        let key = (geom.key)(st);
                        if !single.key.is_named(&key) {
                            single.key = GeomKey::Named(Box::from(&*key));
                            let mesh = assets.built_mesh(layer.spec, &key, geom, st, &mut meshes);
                            let image = match &texture {
                                Some(path)
                                    if path
                                        .starts_with(crate::renderer::maps::MAP_TEXTURE_PREFIX) =>
                                {
                                    map_textures.get(path)
                                }
                                Some(path)
                                    if &**path == crate::renderer::maps::DECORATION_ATLAS =>
                                {
                                    map_textures.sheet()
                                }
                                Some(path) => entity_images.get(path, &mut images),
                                None => None,
                            };
                            if texture.is_some() && image.is_none() {
                                single.key = GeomKey::Unresolved;
                            }
                            let material = single.material.clone().unwrap_or_else(|| {
                                let handle = materials.add(entity_material(
                                    image.clone(),
                                    spec,
                                    spec.blend,
                                    lit,
                                ));
                                single.material = Some(handle.clone());
                                layer.material = Some(handle.clone());
                                handle
                            });
                            if let Some(mut handle) = materials.get_mut(&material) {
                                handle.texture = image;
                            }
                            insert_copies(&mut commands, &single.copies, &mesh, &material);
                            layer.texture = texture.unwrap_or_default();
                        }
                    }
                    if single.key.resolved() {
                        copy_locals.push(Transform::IDENTITY);
                    }
                }
                _ => continue,
            }

            if lit != layer.lit {
                match &spec.geom {
                    Geom::Built(_) => {
                        if let Some(mut material) =
                            layer.material.as_ref().and_then(|h| materials.get_mut(h))
                        {
                            material.params.set(lit);
                        }
                    }
                    _ => {
                        if layer.material.is_some() {
                            let material = assets.blended_material(
                                layer.tex.clone(),
                                spec,
                                layer.blend.unwrap_or(spec.blend),
                                lit,
                                levels,
                                layer.glint,
                                &mut materials,
                            );
                            set_layer_material(layer, &material, &mut mats);
                        }
                    }
                }
                layer.lit = lit;
            }

            if let Some(cutoff) = spec.cutoff.map(|f| f(st))
                && let Some(handle) = layer.material.as_ref()
                && materials
                    .get(handle)
                    .is_some_and(|m| m.params.light.w != cutoff)
                && let Some(mut material) = materials.get_mut(handle)
            {
                material.params.light.w = cutoff;
            }

            apply_layer(
                layer,
                &root,
                st,
                origin,
                &placement,
                &copy_locals,
                &mut nodes,
                &mut globals,
                &mut culling,
                &mut commands,
            );
        }
    }
}

fn set_layer_material(
    layer: &mut LayerRig,
    material: &Handle<EntityMaterial>,
    mats: &mut Query<&mut EntityLook>,
) {
    match &layer.body {
        RigBody::Baked(baked) => point_copies(&[baked.node], material, mats),
        RigBody::Single(single) => point_copies(&single.copies, material, mats),
    }
    layer.material = Some(material.clone());
}

fn point_copies(
    nodes: &[Entity],
    material: &Handle<EntityMaterial>,
    mats: &mut Query<&mut EntityLook>,
) {
    for &node in nodes {
        if let Ok(mut slot) = mats.get_mut(node) {
            if slot.0 != *material {
                slot.0 = material.clone();
            }
        }
    }
}

fn insert_copies(
    commands: &mut Commands,
    copies: &[Entity],
    mesh: &Handle<Mesh>,
    material: &Handle<EntityMaterial>,
) {
    for &copy in copies {
        commands
            .entity(copy)
            .insert((EntityMesh(mesh.clone()), EntityLook(material.clone())));
    }
}

fn clear_copies(commands: &mut Commands, copies: &[Entity]) {
    for &copy in copies {
        commands
            .entity(copy)
            .remove::<EntityMesh>()
            .remove::<EntityLook>();
    }
}

pub(crate) fn item_display_transform(t: &crate::items::mesh::Transform) -> Transform {
    const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;
    let rotation = Quat::from_rotation_x(t.rotation[0] * DEG_TO_RAD)
        * Quat::from_rotation_y(t.rotation[1] * DEG_TO_RAD)
        * Quat::from_rotation_z(t.rotation[2] * DEG_TO_RAD);
    let scale = Vec3::from(t.scale);
    Transform {
        translation: Vec3::from(t.translation) + rotation * (scale * -0.5),
        rotation,
        scale,
    }
}

fn spawn_chain(commands: &mut Commands) -> (Entity, Entity, Entity) {
    let pose_root = commands
        .spawn((Transform::default(), Visibility::Hidden, EntityRigNode))
        .id();
    let extra = commands
        .spawn((Transform::default(), Visibility::Inherited, EntityRigNode))
        .id();
    let hook = commands
        .spawn((Transform::default(), Visibility::Inherited, EntityRigNode))
        .id();
    commands.entity(pose_root).add_child(extra);
    (pose_root, extra, hook)
}

#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per asset store it writes"
)]
fn spawn_layer(
    commands: &mut Commands,
    assets: &mut EntityAssets,
    idx: usize,
    spec: &RenderSpec,
    st: &EntityState,
    ghost: bool,
    lit: Lit,
    levels: (u8, u8),
    entity_images: &mut EntityImages,
    images: &mut Assets<Image>,
    materials: &mut Assets<EntityMaterial>,
) -> LayerRig {
    match &spec.geom {
        Geom::Model(model) => {
            let texture = model_texture(spec, model, st);
            let blend = ghost.then_some(Blend::Ghost);
            let lit = Lit {
                tint: layer_tint(spec, st, ghost),
                overlay_alpha: overlay_alpha(st, spec),
                ..lit
            };
            let glint = assets.armor_glint(spec, st);
            let (material, tex) = match assets.layer_material(
                &texture,
                spec,
                blend.unwrap_or(spec.blend),
                lit,
                levels,
                glint,
                entity_images,
                images,
                materials,
            ) {
                Some((material, tex)) => (Some(material), Some(tex)),
                None => (None, None),
            };
            let states = assets.spec(idx, spec.name, model).model.rest_pose();
            let mut rig = spawn_model_rig(
                commands, idx, states, spec.name, texture, lit, material, tex,
            );
            rig.glint = glint;
            rig.blend = blend;
            rig
        }
        _ => {
            let copies = match &spec.geom {
                Geom::Item(geom) if geom.cluster.is_some() => ITEM_COPIES_MAX,
                _ => 1,
            };
            spawn_single_rig(commands, idx, spec.name, copies)
        }
    }
}

#[cfg_attr(not(cem), allow(unused_variables))]
fn model_texture(spec: &RenderSpec, model: &ModelGeom, st: &EntityState) -> TexturePath {
    let texture = (model.texture)(st);
    #[cfg(cem)]
    let texture = cem::texture(spec.name, texture);
    texture
}

#[allow(
    clippy::too_many_arguments,
    reason = "the spawn inputs, each resolved by a different caller step"
)]
fn spawn_model_rig(
    commands: &mut Commands,
    idx: usize,
    states: Vec<PartState>,
    name: &'static str,
    texture: TexturePath,
    lit: Lit,
    material: Option<Handle<EntityMaterial>>,
    tex: Option<Handle<Image>>,
) -> LayerRig {
    let mut node = commands.spawn((
        Transform::default(),
        Visibility::Hidden,
        EntityRigNode,
        DrawOrder(idx as u16),
        Name::new(name),
        bake::empty_aabb(),
    ));
    #[cfg(feature = "builtin_shaders")]
    node.insert(bevy::light::NotShadowCaster);
    if let Some(material) = &material {
        node.insert(EntityLook(material.clone()));
    }
    let node = node.id();

    let body = RigBody::Baked(BakedRig {
        node,
        mesh: None,
        baked: None,
    });
    LayerRig {
        texture,
        material,
        tex,
        lit,
        states,
        ..LayerRig::new(idx, node, body)
    }
}

fn spawn_single_rig(
    commands: &mut Commands,
    idx: usize,
    name: &'static str,
    copy_count: usize,
) -> LayerRig {
    let collapsed = copy_count == 1;
    if collapsed {
        #[cfg_attr(not(feature = "builtin_shaders"), allow(unused_mut))]
        let mut node = commands.spawn((
            Transform::default(),
            Visibility::Hidden,
            EntityRigNode,
            DrawOrder(idx as u16),
            Name::new(name),
        ));
        #[cfg(feature = "builtin_shaders")]
        node.insert(bevy::light::NotShadowCaster);
        let node = node.id();
        return LayerRig::new(
            idx,
            node,
            RigBody::Single(SingleNode::new(node, vec![node], true)),
        );
    }

    let (pose_root, extra, hook) = spawn_chain(commands);
    let node = commands
        .spawn((
            Transform::default(),
            Visibility::Inherited,
            EntityRigNode,
            Name::new(name),
        ))
        .id();
    commands.entity(extra).add_child(hook);
    commands.entity(hook).add_child(node);

    let copies: Vec<Entity> = (0..copy_count)
        .map(|_| {
            #[cfg_attr(not(feature = "builtin_shaders"), allow(unused_mut))]
            let mut copy = commands.spawn((
                Transform::default(),
                Visibility::Hidden,
                EntityRigNode,
                DrawOrder(idx as u16),
            ));
            #[cfg(feature = "builtin_shaders")]
            copy.insert(bevy::light::NotShadowCaster);
            let copy = copy.id();
            commands.entity(node).add_child(copy);
            copy
        })
        .collect();

    LayerRig {
        extra,
        hook,
        ..LayerRig::new(
            idx,
            pose_root,
            RigBody::Single(SingleNode::new(node, copies, false)),
        )
    }
}

fn display_leftover(st: &EntityState) -> Option<Quat> {
    if st.kind != EntityKind::BlockDisplay {
        return None;
    }
    let pose = st.extras.display_pose()?;
    (!pose.no_right_rotation() && !pose.uniform_scale()).then(|| display_quat(pose.right_rotation))
}

fn write_sheared(
    globals: &mut Query<&mut GlobalTransform, With<EntityRigNode>>,
    node: Entity,
    composed: Transform,
    right: Quat,
) {
    let Ok(mut global) = globals.get_mut(node) else {
        return;
    };
    let want = GlobalTransform::from(composed).mul_transform(Transform::from_rotation(right));
    if *global != want {
        *global = want;
    }
}

fn culling_box(
    width: f32,
    height: f32,
    base: Vec3,
    composed: &Transform,
    leftover: Option<Quat>,
) -> Option<Aabb> {
    let mut linear = Mat3::from_quat(composed.rotation) * Mat3::from_diagonal(composed.scale);
    if let Some(right) = leftover {
        linear *= Mat3::from_quat(right);
    }
    let inverse = linear.inverse();
    let centre = inverse * (base - composed.translation + Vec3::new(0.0, height * 0.5, 0.0));
    let half = inverse.abs() * (Vec3::new(width, height, width) * 0.5).abs();
    (centre.is_finite() && half.is_finite()).then(|| Aabb {
        center: centre.into(),
        half_extents: half.into(),
    })
}

const CULLING_SLACK: f32 = 1.0 / 32.0;

fn with_slack(need: &Aabb) -> Aabb {
    Aabb {
        center: need.center,
        half_extents: need.half_extents * (1.0 + CULLING_SLACK),
    }
}

fn still_covers(stored: &Aabb, need: &Aabb) -> bool {
    let off = (stored.center - need.center).abs();
    (off + need.half_extents).cmple(stored.half_extents).all()
        && (off + stored.half_extents)
            .cmple(need.half_extents * (1.0 + 2.0 * CULLING_SLACK))
            .all()
}

fn apply_display_culling(
    commands: &mut Commands,
    culling: &mut Query<
        (Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>),
        With<EntityRigNode>,
    >,
    node: Entity,
    st: &EntityState,
    origin: RenderOrigin,
    composed: Transform,
    leftover: Option<Quat>,
) {
    let Some(display) = st.extras.display.as_deref() else {
        return;
    };
    let Ok((current, no_culling, own_aabb)) = culling.get_mut(node) else {
        return;
    };
    let (w, h) = (display.width, display.height);
    let mut never_cull = || {
        if !no_culling {
            commands.entity(node).insert(NoFrustumCulling);
        }
        if own_aabb {
            commands.entity(node).remove::<NoAutoAabb>();
        }
    };
    if w == 0.0 || h == 0.0 {
        never_cull();
        return;
    }
    let base = Vec3::from(origin.to_render_array(st.pos));
    let Some(need) = culling_box(w + 1.0, h + 1.0, base - Vec3::Y * 0.5, &composed, leftover)
    else {
        never_cull();
        return;
    };
    match current {
        Some(current) if still_covers(&current, &need) => {}
        Some(mut current) => *current = with_slack(&need),
        None => {
            commands.entity(node).insert(with_slack(&need));
        }
    }
    if !own_aabb {
        commands.entity(node).insert(NoAutoAabb);
    }
    if no_culling {
        commands.entity(node).remove::<NoFrustumCulling>();
    }
}

#[inline]
pub(crate) fn shown(show: bool) -> Visibility {
    if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

fn pose_root(st: &EntityState, root: &RootPose, origin: RenderOrigin) -> Transform {
    let own = Transform {
        translation: root.world_offset,
        rotation: root.rotation,
        scale: Vec3::splat(root.scale),
    };
    let anchor = Transform::from_translation(origin.to_render_array(st.pos));
    match st.carrier {
        Some(carrier) => anchor.mul_transform(carrier.pose).mul_transform(own),
        None => anchor.mul_transform(own),
    }
}

#[inline]
fn pose_root_extra(st: &EntityState, root: &RootPose, origin: RenderOrigin) -> Transform {
    pose_root(st, root, origin).mul_transform(Transform {
        translation: root.extra_offset,
        rotation: root.extra_rotation,
        scale: Vec3::ONE,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "the pose inputs plus the two sinks"
)]
fn apply_layer(
    layer: &LayerRig,
    root: &RootPose,
    st: &EntityState,
    origin: RenderOrigin,
    placement: &Transform,
    copy_locals: &[Transform],
    nodes: &mut Query<(&mut Transform, &mut Visibility), With<EntityRigNode>>,
    globals: &mut Query<&mut GlobalTransform, With<EntityRigNode>>,
    culling: &mut Query<
        (Option<&mut Aabb>, Has<NoFrustumCulling>, Has<NoAutoAabb>),
        With<EntityRigNode>,
    >,
    commands: &mut Commands,
) {
    if let RigBody::Baked(baked) = &layer.body {
        if let Ok((mut t, _)) = nodes.get_mut(baked.node) {
            t.set_if_neq(pose_root_extra(st, root, origin));
        }
        return;
    }

    if let RigBody::Single(single) = &layer.body
        && single.collapsed
    {
        let Ok((mut t, mut visibility)) = nodes.get_mut(single.node) else {
            return;
        };
        let want = match copy_locals.first() {
            Some(local) => {
                let composed = pose_root_extra(st, root, origin)
                    .mul_transform(root.hook)
                    .mul_transform(*placement)
                    .mul_transform(*local);
                let leftover = display_leftover(st);
                match leftover {
                    None => {
                        if !t.set_if_neq(composed) && st.kind == EntityKind::BlockDisplay {
                            write_sheared(globals, single.node, composed, Quat::IDENTITY);
                        }
                    }
                    Some(right) => write_sheared(globals, single.node, composed, right),
                }
                apply_display_culling(
                    commands,
                    culling,
                    single.node,
                    st,
                    origin,
                    composed,
                    leftover,
                );
                Visibility::Inherited
            }
            None => Visibility::Hidden,
        };
        visibility.set_if_neq(want);
        return;
    }

    if let Ok((mut t, _)) = nodes.get_mut(layer.pose_root) {
        t.set_if_neq(pose_root(st, root, origin));
    }
    if let Ok((mut t, _)) = nodes.get_mut(layer.extra) {
        let scale = t.scale;
        t.set_if_neq(Transform {
            translation: root.extra_offset,
            rotation: root.extra_rotation,
            scale,
        });
    }
    if let Ok((mut t, _)) = nodes.get_mut(layer.hook) {
        t.set_if_neq(root.hook);
    }

    match &layer.body {
        RigBody::Baked(_) => {}
        RigBody::Single(single) => {
            if let Ok((mut t, _)) = nodes.get_mut(single.node) {
                t.set_if_neq(*placement);
            }
            for (i, &copy) in single.copies.iter().enumerate() {
                let Ok((mut t, mut visibility)) = nodes.get_mut(copy) else {
                    continue;
                };
                let want = match copy_locals.get(i) {
                    Some(local) => {
                        t.set_if_neq(*local);
                        Visibility::Inherited
                    }
                    None => Visibility::Hidden,
                };
                visibility.set_if_neq(want);
            }
        }
    }
}
