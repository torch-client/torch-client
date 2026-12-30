pub mod animation;
pub mod bake;
pub mod beams;
pub(crate) mod block_displays;
pub mod blockmodel;
#[cfg(cem)]
pub mod cem;
pub mod display;
pub mod elder_guardian;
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

mod material;
mod rig;

pub use material::EntityAssets;
#[cfg(test)]
use material::glow_squid_light;
use material::{
    BlockModel, entity_material, keep_name, layer_tint, max_rendered_entities, open_sheet,
    pinned_levels,
};
pub(crate) use material::{
    EntityImages, decode_entity_texture, entity_levels, env_entity_cap, light_levels, lit_by,
    load_entity_image, patch_texture, relight_unlit, repeating_nearest, reset_sheet_animations,
    sheet_animation, unlit_light_mode,
};
pub use rig::{CarriedEntities, EntityPlugin, EntityRigNode, EntityRigs, EntitySync};
#[cfg(test)]
use rig::{culling_box, still_covers, with_slack};
pub(crate) use rig::{item_display_transform, shown};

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
    anim: &animation::EntityAnim,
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

#[cfg(test)]
mod tests;
