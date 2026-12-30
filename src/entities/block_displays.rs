use std::ops::Range;
use std::sync::Arc;

use azalea_registry::builtin::EntityKind;
use bevy::camera::primitives::{Aabb, Frustum};
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::animation::{DisplayGroup, EntityAnim};
use super::display::RenderState;
use super::state::DisplayPose;
use super::{
    Blend, BlockModel, CameraView, EntityAssets, EntityRigs, Registry, display_orientation,
    display_quat, in_view_range, lit_by, pinned_levels,
};
use crate::renderer::entity_material::{DrawOrder, EntityMaterial, diffuse_lights};
use crate::renderer::lightmap::{cell_of, levels_in};
use crate::renderer::systems::{BlockAtlasHandle, LightmapState, WorldCamera};
use crate::renderer::{FrameView, RenderOrigin};

pub(super) type CapKey = (i32, i32, i32);

pub(super) fn cut_to_cap(entries: &mut Vec<(CapKey, usize)>, cap: usize) {
    if entries.len() <= cap {
        return;
    }
    entries.select_nth_unstable_by_key(cap, |&(key, _)| key);
    let (bucket, group, _) = entries[cap].0;
    entries.truncate(cap);
    let whole = |&((b, g, _), _): &(CapKey, usize)| (b, g) != (bucket, group);
    if entries.iter().any(whole) {
        entries.retain(whole);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Root {
    rotation: Quat,
    translation: Vec3,
}

struct Group {
    anim: u32,
    first_id: i32,
    parts: Range<u32>,
    blended: u32,
    root: Option<Root>,
    looks: [Option<u32>; 2],
}

impl Group {
    fn runs(&self) -> [(Blend, Range<u32>); 2] {
        [
            (Blend::Cutout, self.parts.start..self.blended),
            (Blend::Translucent, self.blended..self.parts.end),
        ]
    }
}

pub(crate) struct Part {
    id: i32,
    anim: u32,
    group: u32,
    mesh: Handle<Mesh>,
    state: Arc<RenderState>,
    progress: Option<f32>,
    local: Affine3A,
    world: Affine3A,
    stale: bool,
    leaving: bool,
    handed_over: bool,
}

impl Part {
    pub(crate) fn mesh(&self) -> AssetId<Mesh> {
        self.mesh.id()
    }

    pub(crate) fn world(&self) -> &Affine3A {
        &self.world
    }
}

struct Placed {
    group: u32,
    id: i32,
    anim: u32,
    mesh: Handle<Mesh>,
    blended: bool,
    leaving: bool,
}

#[derive(Default)]
pub(crate) struct BlockDisplays {
    snapshot: Option<Arc<Vec<EntityAnim>>>,
    allowed: bool,
    capped: bool,
    parts: Vec<Part>,
    groups: Vec<Group>,
    by_id: HashMap<i32, u32>,
    rest: Vec<u32>,
    leaving: usize,
    looks: Vec<(((u8, u8), Blend), Handle<EntityMaterial>)>,
    order: DrawOrder,
    old_parts: Vec<Part>,
    old_groups: Vec<Group>,
    by_key: HashMap<DisplayGroup, u32>,
    placed: Vec<Placed>,
}

fn inherit(root: &mut Option<Root>, old: Option<Root>) -> bool {
    old.is_some_and(|old| *root.get_or_insert(old) == old)
}

impl BlockDisplays {
    pub(super) fn plan(
        &mut self,
        snapshot: &Arc<Vec<EntityAnim>>,
        chosen: Option<&[(CapKey, usize)]>,
        allowed: bool,
        mut model: impl FnMut(u32) -> Option<BlockModel>,
    ) {
        let same = self
            .snapshot
            .as_ref()
            .is_some_and(|held| Arc::ptr_eq(held, snapshot));
        let capped = chosen.is_some();
        if same && !capped && !self.capped && allowed == self.allowed {
            return;
        }
        self.snapshot = Some(snapshot.clone());
        (self.allowed, self.capped) = (allowed, capped);
        std::mem::swap(&mut self.parts, &mut self.old_parts);
        std::mem::swap(&mut self.groups, &mut self.old_groups);
        self.parts.clear();
        self.groups.clear();
        self.by_key.clear();
        self.placed.clear();
        self.rest.clear();
        self.leaving = 0;

        let mut last: Option<(DisplayGroup, u32)> = None;
        let mut sort = |i: usize| {
            let anim = &snapshot[i];
            let Some(display) = anim.block_display() else {
                self.rest.push(i as u32);
                return;
            };
            let leaving = !(allowed && display.plain);
            if leaving {
                self.rest.push(i as u32);
                let drawn = self
                    .by_id
                    .get(&anim.id)
                    .is_some_and(|&old| !self.old_parts[old as usize].handed_over);
                if !drawn {
                    return;
                }
            }
            let Some(BlockModel { mesh, blend }) = model(display.block) else {
                return;
            };
            let group = match last {
                Some((key, group)) if key == display.key => group,
                _ => *self.by_key.entry(display.key).or_insert_with(|| {
                    self.groups.push(Group {
                        anim: i as u32,
                        first_id: anim.id,
                        parts: 0..0,
                        blended: 0,
                        root: None,
                        looks: [None; 2],
                    });
                    self.groups.len() as u32 - 1
                }),
            };
            last = Some((display.key, group));
            let first_id = &mut self.groups[group as usize].first_id;
            *first_id = anim.id.min(*first_id);
            let blended = blend == Blend::Translucent;
            self.placed.push(Placed {
                group,
                id: anim.id,
                anim: i as u32,
                mesh,
                blended,
                leaving,
            });
        };
        match chosen {
            None => (0..snapshot.len()).for_each(&mut sort),
            Some(chosen) => chosen.iter().for_each(|&(_, i)| sort(i)),
        }

        self.placed
            .sort_unstable_by_key(|p| (self.groups[p.group as usize].first_id, p.blended, p.id));
        for placed in self.placed.drain(..) {
            let Some((state, _)) = snapshot[placed.anim as usize].display_state(0.0) else {
                continue;
            };
            let group = &mut self.groups[placed.group as usize];
            let at = self.parts.len() as u32;
            if group.parts.is_empty() {
                (group.parts, group.blended) = (at..at, at);
            }
            group.parts.end = at + 1;
            if !placed.blended {
                group.blended = at + 1;
            }
            let mut part = Part {
                id: placed.id,
                anim: placed.anim,
                group: placed.group,
                mesh: placed.mesh,
                state: state.clone(),
                progress: None,
                local: Affine3A::IDENTITY,
                world: Affine3A::IDENTITY,
                stale: true,
                leaving: placed.leaving,
                handed_over: false,
            };
            let old = self
                .by_id
                .get(&placed.id)
                .map(|&old| &self.old_parts[old as usize]);
            if let Some(old) = old.filter(|old| Arc::ptr_eq(&old.state, state)) {
                (part.progress, part.local, part.world) = (old.progress, old.local, old.world);
                part.stale = old.stale
                    || !inherit(&mut group.root, self.old_groups[old.group as usize].root);
            }
            self.leaving += usize::from(part.leaving);
            self.parts.push(part);
        }
        self.by_id.clear();
        self.by_id.extend(
            self.parts
                .iter()
                .enumerate()
                .map(|(i, part)| (part.id, i as u32)),
        );
        self.old_parts.clear();
        self.old_groups.clear();
    }

    pub(super) fn rest(&self) -> &[u32] {
        &self.rest
    }

    pub(super) fn leaving(&self, id: i32) -> bool {
        self.leaving > 0
            && self.by_id.get(&id).is_some_and(|&i| {
                let part = &self.parts[i as usize];
                part.leaving && !part.handed_over
            })
    }

    pub(super) fn hand_over(&mut self, id: i32) {
        if !self.leaving(id) {
            return;
        }
        let part = &mut self.parts[self.by_id[&id] as usize];
        (part.handed_over, part.stale) = (true, true);
        self.leaving -= 1;
    }

    pub(crate) fn len(&self) -> usize {
        self.parts.len() - self.parts.iter().filter(|part| part.leaving).count()
    }

    pub(crate) fn drawn(
        &self,
    ) -> impl Iterator<Item = (&Handle<EntityMaterial>, impl Iterator<Item = &Part>)> {
        self.groups.iter().flat_map(move |group| {
            group
                .looks
                .into_iter()
                .zip(group.runs())
                .filter_map(move |(look, (_, parts))| {
                    let (_, look) = self.looks.get(look? as usize)?;
                    let parts = &self.parts[parts.start as usize..parts.end as usize];
                    Some((look, parts.iter().filter(|part| !part.handed_over)))
                })
        })
    }

    pub(crate) fn order(&self) -> DrawOrder {
        self.order
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn meshes(&self) -> impl Iterator<Item = (AssetId<Mesh>, Blend)> {
        self.groups
            .iter()
            .flat_map(Group::runs)
            .flat_map(move |(blend, parts)| {
                self.parts[parts.start as usize..parts.end as usize]
                    .iter()
                    .map(move |part| (part.mesh(), blend))
            })
    }
}

fn local_matrix(pose: &DisplayPose) -> Affine3A {
    Affine3A::from_scale_rotation_translation(
        Vec3::from(pose.scale),
        display_quat(pose.left_rotation),
        Vec3::from(pose.translation),
    ) * Affine3A::from_quat(display_quat(pose.right_rotation))
}

fn culling_bounds(width: f32, height: f32, base: Vec3) -> Option<Aabb> {
    (width != 0.0 && height != 0.0).then(|| Aabb {
        center: (base + Vec3::Y * (height * 0.5)).into(),
        half_extents: (Vec3::new(width + 1.0, height + 1.0, width + 1.0) * 0.5)
            .abs()
            .into(),
    })
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(super) fn pose_block_displays(
    view: Res<FrameView>,
    registry: Res<Registry>,
    origin: Res<RenderOrigin>,
    atlas: Res<BlockAtlasHandle>,
    lightmap: Res<LightmapState>,
    cameras: Query<&Frustum, With<WorldCamera>>,
    mut rigs: ResMut<EntityRigs>,
    mut assets: ResMut<EntityAssets>,
    mut materials: ResMut<Assets<EntityMaterial>>,
) {
    let displays = &mut rigs.displays;
    displays.looks.clear();
    if displays.parts.is_empty() {
        return;
    }
    let Some(snapshot) = displays.snapshot.as_deref() else {
        return;
    };
    let Some(&layer) = registry.specs_for(EntityKind::BlockDisplay).first() else {
        return;
    };
    crate::prof_span!("render:block_displays");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Entities);
    let spec = &registry.specs[layer];
    displays.order = DrawOrder(layer as u16);
    let camera = CameraView::of(&view);
    let frustum = cameras.single().ok();
    let dirs = diffuse_lights(crate::renderer::dimension::current());
    let light = crate::client::worldsync::light_map().read();

    let looks = &mut displays.looks;
    let mut look_at = |levels: (u8, u8), blend: Blend| {
        let known = looks.iter().position(|(at, _)| *at == (levels, blend));
        known.unwrap_or_else(|| {
            let lit = lit_by(
                assets.lights.get(&lightmap.current, levels.0, levels.1),
                dirs,
            );
            let material =
                assets.block_material(spec, blend, lit, levels, &atlas.0, &mut materials);
            looks.push(((levels, blend), material));
            looks.len() - 1
        }) as u32
    };

    for group in &mut displays.groups {
        group.looks = [None; 2];
        let anim = &snapshot[group.anim as usize];
        let shared = anim.shared();
        let Some(display) = shared.display.as_deref() else {
            continue;
        };
        if group.parts.is_empty() {
            continue;
        }
        let (pos, yaw, pitch) = anim.display_placement(view.partial);
        if !in_view_range(display.view_range, pos, &camera) {
            continue;
        }
        let translation = origin.to_render_array(pos);
        if let Some(frustum) = frustum
            && let Some(bounds) = culling_bounds(display.width, display.height, translation)
            && !frustum.intersects_obb(&bounds, &Affine3A::IDENTITY, true, false)
        {
            continue;
        }
        let levels = pinned_levels(shared.brightness_override).unwrap_or_else(|| {
            levels_in(
                &light,
                cell_of([pos[0], pos[1] + f64::from(anim.eye_height()), pos[2]]),
            )
        });
        group.looks = group
            .runs()
            .map(|(blend, parts)| (!parts.is_empty()).then(|| look_at(levels, blend)));

        let root = Root {
            rotation: display_orientation(display.billboard, yaw, pitch, &camera),
            translation,
        };
        let moved = group.root.replace(root) != Some(root);
        let placed = Affine3A::from_rotation_translation(root.rotation, root.translation);
        for part in &mut displays.parts[group.parts.start as usize..group.parts.end as usize] {
            if part.handed_over {
                continue;
            }
            let progress = if part.state.eases() {
                snapshot[part.anim as usize]
                    .display_state(view.partial)
                    .map_or(1.0, |(_, progress)| progress)
            } else {
                1.0
            };
            if part.progress != Some(progress) {
                part.local = local_matrix(&part.state.pose(progress));
                part.progress = Some(progress);
                part.stale = true;
            }
            if moved || part.stale {
                part.world = placed * part.local;
                part.stale = false;
            }
        }
    }
}

pub(super) fn forget_block_displays(mut rigs: ResMut<EntityRigs>) {
    rigs.displays = BlockDisplays::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(bucket: i32, group: i32, id: i32) -> (CapKey, usize) {
        ((bucket, group, id), id as usize)
    }

    fn ids(entries: &[(CapKey, usize)]) -> Vec<i32> {
        let mut ids: Vec<i32> = entries.iter().map(|&((_, _, id), _)| id).collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn a_group_the_cap_cuts_goes_whole() {
        let mut entries = vec![
            entry(5, 7, 9),
            entry(5, 7, 7),
            entry(1, 1, 1),
            entry(5, 7, 8),
            entry(2, 2, 2),
        ];
        cut_to_cap(&mut entries, 4);
        assert_eq!(ids(&entries), [1, 2]);
    }

    #[test]
    fn the_cap_leaves_whole_groups_alone() {
        let mut entries = vec![
            entry(5, 9, 9),
            entry(1, 3, 3),
            entry(1, 3, 4),
            entry(2, 2, 2),
        ];
        cut_to_cap(&mut entries, 3);
        assert_eq!(ids(&entries), [2, 3, 4]);
        cut_to_cap(&mut entries, 3);
        assert_eq!(ids(&entries), [2, 3, 4]);
    }

    #[test]
    fn a_group_larger_than_the_cap_is_cut_by_id() {
        let mut entries: Vec<_> = (1..=5).map(|id| entry(0, 1, id)).collect();
        cut_to_cap(&mut entries, 2);
        assert_eq!(ids(&entries), [1, 2]);
    }

    #[test]
    fn a_root_is_inherited_only_by_parts_that_agree() {
        let at = |x| {
            Some(Root {
                rotation: Quat::IDENTITY,
                translation: Vec3::X * x,
            })
        };
        let mut root = None;
        assert!(!inherit(&mut root, None));
        assert!(inherit(&mut root, at(1.0)));
        assert_eq!(root, at(1.0));
        assert!(inherit(&mut root, at(1.0)));
        assert!(!inherit(&mut root, at(2.0)));
        assert_eq!(root, at(1.0));
    }

    #[test]
    fn the_matrices_are_the_rigs() {
        for scale in [[2.0; 3], [2.0, 0.5, -1.0]] {
            let pose = DisplayPose {
                translation: [1.0, -2.0, 0.5],
                scale,
                left_rotation: Quat::from_rotation_y(0.7).to_array(),
                right_rotation: Quat::from_rotation_x(0.4).to_array(),
            };
            let outer = Quat::from_rotation_y(1.2);
            let (transform, leftover) =
                super::super::display_transform(&pose, outer, Quat::IDENTITY);
            let rig = transform.compute_affine()
                * Affine3A::from_quat(leftover.unwrap_or(Quat::IDENTITY));
            let here = Affine3A::from_quat(outer) * local_matrix(&pose);
            assert!(here.abs_diff_eq(rig, 1.0e-5), "{here:?} is not {rig:?}");
        }
    }

    #[test]
    fn the_culling_box_is_vanillas() {
        let bounds = culling_bounds(2.0, 4.0, Vec3::new(10.0, 60.0, 10.0)).expect("it has a size");
        assert_eq!(Vec3::from(bounds.min()), Vec3::new(8.5, 59.5, 8.5));
        assert_eq!(Vec3::from(bounds.max()), Vec3::new(11.5, 64.5, 11.5));
        assert!(culling_bounds(0.0, 4.0, Vec3::ZERO).is_none());
        assert!(culling_bounds(2.0, 0.0, Vec3::ZERO).is_none());
    }

    const HERE: [f64; 3] = [1.0, 64.0, 1.0];
    const THERE: [f64; 3] = [9.0, 64.0, 1.0];
    const GLASS: u32 = 2;

    fn plan(displays: &mut BlockDisplays, list: Vec<EntityAnim>, allowed: bool) {
        displays.plan(&Arc::new(list), None, allowed, |block| {
            let blend = if block == GLASS {
                Blend::Translucent
            } else {
                Blend::Cutout
            };
            (block != 0).then(|| BlockModel {
                mesh: Handle::default(),
                blend,
            })
        });
    }

    fn part_ids(displays: &BlockDisplays) -> Vec<i32> {
        displays.parts.iter().map(|part| part.id).collect()
    }

    #[test]
    fn displays_in_one_place_are_one_group() {
        let mut displays = BlockDisplays::default();
        let list = vec![
            EntityAnim::test_block_display(8, HERE, 1, 0),
            EntityAnim::test_block_display(5, THERE, 1, 0),
            EntityAnim::new(2, EntityKind::Pig),
            EntityAnim::test_block_display(3, HERE, 1, 0),
            EntityAnim::test_block_display(4, HERE, 0, 0),
        ];
        plan(&mut displays, list, true);
        assert_eq!(part_ids(&displays), [3, 8, 5]);
        assert_eq!(
            displays
                .groups
                .iter()
                .map(|g| g.parts.clone())
                .collect::<Vec<_>>(),
            [0..2, 2..3]
        );
        assert_eq!(displays.rest(), [2]);
    }

    #[test]
    fn blended_parts_come_after_the_rest_of_their_group() {
        let mut displays = BlockDisplays::default();
        let list = vec![
            EntityAnim::test_block_display(3, HERE, GLASS, 0),
            EntityAnim::test_block_display(4, HERE, 1, 0),
            EntityAnim::test_block_display(5, HERE, GLASS, 0),
            EntityAnim::test_block_display(6, HERE, 1, 0),
            EntityAnim::test_block_display(7, THERE, GLASS, 0),
        ];
        plan(&mut displays, list, true);
        assert_eq!(part_ids(&displays), [4, 6, 3, 5, 7]);
        let runs: Vec<_> = displays
            .groups
            .iter()
            .map(|group| group.runs().map(|(_, parts)| parts))
            .collect();
        assert_eq!(runs, [[0..2, 2..4], [4..4, 4..5]]);
    }

    #[test]
    fn a_part_is_handed_over_once() {
        let mut displays = BlockDisplays::default();
        let list = |outline| {
            vec![
                EntityAnim::test_block_display(3, HERE, 1, outline),
                EntityAnim::test_block_display(4, HERE, 1, 0),
            ]
        };
        plan(&mut displays, list(0), true);
        assert!(!displays.leaving(3) && displays.rest().is_empty());
        plan(&mut displays, list(1), true);
        assert!(displays.leaving(3) && !displays.leaving(4));
        assert_eq!(
            (part_ids(&displays), displays.rest(), displays.len()),
            (vec![3, 4], &[0][..], 1)
        );
        displays.hand_over(3);
        assert!(!displays.leaving(3));
        plan(&mut displays, list(1), true);
        assert_eq!((part_ids(&displays), displays.rest()), (vec![4], &[0][..]));
        plan(&mut displays, list(0), true);
        assert_eq!(
            (part_ids(&displays), displays.rest().len()),
            (vec![3, 4], 0)
        );
    }

    #[test]
    fn a_shader_pack_takes_them_all() {
        let mut displays = BlockDisplays::default();
        plan(
            &mut displays,
            vec![EntityAnim::test_block_display(3, HERE, 1, 0)],
            false,
        );
        assert!(part_ids(&displays).is_empty());
        assert_eq!(displays.rest(), [0]);
    }
}
