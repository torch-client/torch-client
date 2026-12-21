use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use super::CameraView;
use super::quads::QuadMesh;
use crate::renderer::entity_material::{EntityMaterial, LightMode, Lit, diffuse_lights};
use crate::renderer::lightmap::{FIRE_BLOCK_LIGHT, cell_light, entity_light};

const WIDTH_SCALE: f32 = 1.4;
const FIRST_HALF_WIDTH: f32 = 0.5;
const QUAD_HEIGHT: f32 = 1.4;
const QUAD_STEP: f32 = 0.45;
const HALF_WIDTH_FALLOFF: f32 = 0.9;
const QUAD_DEPTH_STEP: f32 = 0.03;
const FORWARD_SHIFT: f32 = 0.3;
const FORWARD_SHIFT_PER_UNIT: f32 = 0.02;
const FIRE_SPRITES: [&str; 2] = ["fire_0", "fire_1"];
const POOL_SLACK: usize = 8;

#[derive(Component)]
pub(crate) struct FlameRoot;

struct FlameNode {
    entity: Entity,
    material: Handle<EntityMaterial>,
    key: Option<u32>,
}

#[derive(Resource, Default)]
pub(crate) struct FlameAssets {
    meshes: HashMap<u32, Option<Handle<Mesh>>>,
    generation: u32,
    nodes: Vec<FlameNode>,
}

fn flame_mesh(h: f32, rects: [[f32; 4]; 2]) -> Option<Mesh> {
    let mut out = QuadMesh::new();
    let shift = FORWARD_SHIFT - (h as i32) as f32 * FORWARD_SHIFT_PER_UNIT;
    let (mut h, mut r, mut yo, mut zo) = (h, FIRST_HALF_WIDTH, 0.0f32, 0.0f32);
    let mut ss = 0usize;
    while h > 0.0 {
        let [a, v0, b, v1] = rects[ss % 2];
        let (u0, u1) = if ss / 2 % 2 == 0 { (b, a) } else { (a, b) };
        let z = shift + zo;
        out.quad(
            [
                [-r, -yo, z],
                [r, -yo, z],
                [r, QUAD_HEIGHT - yo, z],
                [-r, QUAD_HEIGHT - yo, z],
            ],
            [[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
            [0.0, 1.0, 0.0],
        );
        h -= QUAD_STEP;
        yo -= QUAD_STEP;
        r *= HALF_WIDTH_FALLOFF;
        zo -= QUAD_DEPTH_STEP;
        ss += 1;
    }
    (!out.is_empty()).then(|| out.finish())
}

pub(crate) struct Burning {
    pos: Vec3,
    bounding_box: [f32; 2],
    light: crate::renderer::lightmap::CellLight,
}

fn flame_size([width, height]: [f32; 2]) -> Option<(f32, f32)> {
    let s = width * WIDTH_SCALE;
    let h = height / s;
    (s > 0.0 && h.is_finite()).then_some((s, h))
}

#[allow(
    clippy::too_many_arguments,
    reason = "one parameter per asset store and query it writes"
)]
pub(crate) fn sync_flames(
    mut commands: Commands,
    view: Res<crate::renderer::FrameView>,
    shared: Res<crate::renderer::systems::Shared>,
    camera_view: Res<crate::renderer::input::CameraView>,
    lightmap: Res<crate::renderer::systems::LightmapState>,
    origin: Res<crate::renderer::RenderOrigin>,
    mut flames: ResMut<FlameAssets>,
    atlas: Option<Res<crate::renderer::systems::BlockAtlasHandle>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<EntityMaterial>>,
    mut roots: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), With<FlameRoot>>,
    mut burning: Local<Vec<Burning>>,
) {
    crate::prof_span!("render:sync_flames");
    let FlameAssets {
        meshes: flame_meshes_by_key,
        generation,
        nodes,
    } = &mut *flames;
    let origin = *origin;
    let camera = CameraView::of(&view);

    let partial = view.partial;
    burning.clear();
    {
        let light = crate::client::worldsync::light_map().read();
        let lm = &lightmap.current;
        burning.extend(
            view.entities
                .iter()
                .filter(|anim| anim.display_fire())
                .map(|anim| anim.sample(partial))
                .filter(|st| super::within_view_range(st, &camera))
                .map(|st| {
                    let (_, sky) = super::entity_levels(&light, &st);
                    Burning {
                        pos: origin.to_render_array(st.pos) + Vec3::from(st.extras.render_offset),
                        bounding_box: [st.bounding_box_width, st.bounding_box_height],
                        light: cell_light(lm, FIRE_BLOCK_LIGHT, sky),
                    }
                }),
        );
    }
    let player = |feet: [f64; 3],
                  sample: &crate::renderer::anim::AnimSample,
                  body: &crate::session::PlayerBody| {
        let eye = crate::renderer::player_model::player_eye(feet, sample, body.scale);
        Burning {
            pos: origin.to_render_array(feet),
            bounding_box: body.bounding_box,
            light: entity_light(&lightmap.current, eye, true),
        }
    };
    {
        let s = shared.0.lock().unwrap();
        burning.extend(
            s.session
                .other_players
                .iter()
                .filter(|p| p.body.on_fire)
                .map(|p| player(p.anim.position(partial), &p.anim.sample(partial), &p.body)),
        );
    }
    if view.local_body.on_fire && camera_view.detached() {
        burning.push(player(view.player_lerp, &view.local, &view.local_body));
    }
    burning.retain(|b| flame_size(b.bounding_box).is_some());

    let atlas = atlas.filter(|_| !burning.is_empty());
    let sprites = atlas.and_then(|atlas| {
        let blocks = crate::blocks::registry();
        if blocks.generation() != *generation {
            *generation = blocks.generation();
            flame_meshes_by_key.clear();
            nodes.iter_mut().for_each(|node| node.key = None);
        }
        let sprites = blocks.sprites();
        let [a, b] = FIRE_SPRITES.map(|stem| sprites.tile(stem).map(|tile| sprites.uv_rect(tile)));
        Some((atlas.0.clone(), [a?, b?]))
    });
    let used = if sprites.is_some() { burning.len() } else { 0 };

    if let Some((atlas, rects)) = &sprites {
        let rotation = camera.yaw_rotation();
        let dirs = diffuse_lights(crate::renderer::dimension::current());
        for (i, flame) in burning.iter().enumerate() {
            let Some((s, h)) = flame_size(flame.bounding_box) else {
                continue;
            };
            let key = h.to_bits();
            let mesh = flame_meshes_by_key
                .entry(key)
                .or_insert_with(|| flame_mesh(h, *rects).map(|mesh| meshes.add(mesh)))
                .clone();
            let lit = Lit {
                tint: [1.0; 4],
                light: flame.light,
                dirs,
                overlay_alpha: 1.0,
                overlay_white: false,
            };
            let place = Transform {
                translation: flame.pos,
                rotation,
                scale: Vec3::splat(s),
            };

            let Some(node) = nodes.get_mut(i) else {
                nodes.push(spawn_node(
                    &mut commands,
                    &mut materials,
                    atlas,
                    mesh,
                    place,
                    lit,
                    key,
                ));
                continue;
            };
            if let Ok((mut transform, mut vis, mut slot)) = roots.get_mut(node.entity) {
                if *transform != place {
                    *transform = place;
                }
                if node.key != Some(key) {
                    node.key = Some(key);
                    if let Some(mesh) = &mesh
                        && slot.0 != *mesh
                    {
                        slot.0 = mesh.clone();
                    }
                }
                vis.set_if_neq(if mesh.is_some() {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                });
            }
            super::relight_unlit(&mut materials, &node.material, lit, LightMode::Cardinal);
        }
    }

    for node in nodes.iter().skip(used) {
        if let Ok((_, mut vis, _)) = roots.get_mut(node.entity) {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
    if nodes.len() > used + POOL_SLACK {
        for node in nodes.drain(used + POOL_SLACK..) {
            commands.entity(node.entity).despawn();
        }
    }
}

fn spawn_node(
    commands: &mut Commands,
    materials: &mut Assets<EntityMaterial>,
    atlas: &Handle<Image>,
    mesh: Option<Handle<Mesh>>,
    place: Transform,
    lit: Lit,
    key: u32,
) -> FlameNode {
    let material = materials.add(EntityMaterial::cutout(
        Some(atlas.clone()),
        super::unlit_light_mode(LightMode::Cardinal),
        lit,
    ));
    let vis = if mesh.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    #[cfg_attr(not(feature = "builtin_shaders"), allow(unused_mut))]
    let mut node = commands.spawn((
        Mesh3d(mesh.unwrap_or_default()),
        MeshMaterial3d(material.clone()),
        place,
        vis,
        FlameRoot,
        Name::new("flame"),
    ));
    #[cfg(feature = "builtin_shaders")]
    node.insert(bevy::light::NotShadowCaster);
    FlameNode {
        entity: node.id(),
        material,
        key: Some(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap()
            .to_vec()
    }

    fn uvs(mesh: &Mesh) -> Vec<[f32; 2]> {
        match mesh.attribute(Mesh::ATTRIBUTE_UV_0).unwrap() {
            bevy::mesh::VertexAttributeValues::Float32x2(v) => v.clone(),
            _ => unreachable!(),
        }
    }

    const RECTS: [[f32; 4]; 2] = [[0.0, 0.0, 0.25, 0.5], [0.5, 0.5, 0.75, 1.0]];

    #[test]
    fn a_zombie_flame_is_six_quads() {
        let (s, h) = (0.6f32 * WIDTH_SCALE, 1.95f32 / (0.6 * WIDTH_SCALE));
        assert!((s - 0.84).abs() < 1e-6);
        let quads = positions(&flame_mesh(h, RECTS).unwrap());
        assert_eq!(quads.len(), 24);
        assert_eq!([quads[0][0], quads[0][1]], [-0.5, 0.0]);
        assert_eq!([quads[2][0], quads[2][1]], [0.5, 1.4]);
        assert!((quads[0][2] - 0.26).abs() < 1e-6);
        assert!((quads[4][1] - 0.45).abs() < 1e-6);
        assert!((quads[5][0] - 0.45).abs() < 1e-6);
        assert!((quads[4][2] - 0.23).abs() < 1e-6);
    }

    #[test]
    fn quads_alternate_sprites_and_every_other_pair_is_mirrored() {
        let uv = uvs(&flame_mesh(2.0, RECTS).unwrap());
        assert_eq!(uv[0], [0.0, 0.5]);
        assert_eq!(uv[2], [0.25, 0.0]);
        assert_eq!(uv[4], [0.5, 1.0]);
        assert_eq!(uv[8], [0.25, 0.5]);
    }

    #[test]
    fn a_short_flame_is_one_fire_0_quad() {
        let mesh = flame_mesh(0.3, RECTS).unwrap();
        assert_eq!(positions(&mesh).len(), 4);
        assert!(uvs(&mesh).iter().all(|[u, v]| *u <= 0.25 && *v <= 0.5));
    }

    #[test]
    fn a_flame_with_no_height_has_no_mesh() {
        assert!(flame_mesh(0.0, RECTS).is_none());
    }

    #[test]
    fn the_flame_turns_with_the_camera_yaw_only() {
        let camera = CameraView::of(&crate::renderer::FrameView {
            camera_rotation: Quat::from_euler(EulerRot::YXZ, 0.7, -0.4, 0.0),
            ..Default::default()
        });
        let turned = camera.yaw_rotation();
        let (yaw, pitch, roll) = turned.to_euler(EulerRot::YXZ);
        assert!((yaw - 0.7).abs() < 1e-5, "{yaw}");
        assert!(pitch.abs() < 1e-5 && roll.abs() < 1e-5);
    }
}
