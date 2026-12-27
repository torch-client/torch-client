use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use bevy::asset::RenderAssetUsages;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::entity_material::{
    ALPHA_CUTOUT, EntityLook, EntityMaterial, EntityMesh, LightMode, Lit, NoPackShadow,
    diffuse_lights,
};
use super::lightmap::{self, CellLight};
use super::origin::RenderOrigin;
use super::systems::{LightmapState, WorldCamera};
use super::world_draw;

const RELIGHT: f32 = 0.25;
const PROBE: f32 = 0.1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Alpha {
    Opaque,
    Cutout,
    Blend,
}

impl Alpha {
    pub fn of(rgba: &[u8]) -> Alpha {
        let mut out = Alpha::Opaque;
        for px in rgba.chunks_exact(4) {
            match px[3] {
                255 => {}
                0 => out = Alpha::Cutout,
                _ => return Alpha::Blend,
            }
        }
        out
    }
}

#[derive(Debug)]
pub struct Picture {
    key: u64,
    pub w: u32,
    pub h: u32,
    gone: AtomicBool,
}

enum Op {
    Add {
        key: u64,
        w: u32,
        h: u32,
        rgba: Vec<u8>,
        alpha: Alpha,
    },
    Remove(u64),
}

static OPS: Mutex<Vec<Op>> = Mutex::new(Vec::new());

fn send(op: Op) {
    OPS.lock().unwrap_or_else(PoisonError::into_inner).push(op);
}

impl Picture {
    pub fn new(w: u32, h: u32) -> Arc<Picture> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Arc::new(Picture {
            key: NEXT.fetch_add(1, Relaxed),
            w,
            h,
            gone: AtomicBool::new(false),
        })
    }

    pub fn fill(&self, rgba: Vec<u8>, alpha: Alpha) {
        send(Op::Add {
            key: self.key,
            w: self.w,
            h: self.h,
            rgba,
            alpha,
        });
    }

    pub fn alive(&self) -> bool {
        !self.gone.load(Relaxed)
    }

    pub fn free(&self) -> bool {
        let first = !self.gone.swap(true, Relaxed);
        if first {
            send(Op::Remove(self.key));
        }
        first
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        self.free();
    }
}

struct Shown {
    entity: Entity,
    material: Handle<EntityMaterial>,
    node: world_draw::Image,
}

#[derive(Default)]
pub(super) struct State {
    quad: Option<Handle<Mesh>>,
    pictures: HashMap<u64, (Handle<Image>, Alpha)>,
    shown: HashMap<u64, Shown>,
    scene: Option<Arc<Vec<world_draw::Image>>>,
    origin: RenderOrigin,
    since_light: f32,
}

#[derive(Component)]
pub(super) struct WorldImage;

fn quad() -> Mesh {
    let corners: [([f32; 3], [f32; 2]); 4] = [
        ([-0.5, -0.5, 0.0], [0.0, 1.0]),
        ([0.5, -0.5, 0.0], [1.0, 1.0]),
        ([0.5, 0.5, 0.0], [1.0, 0.0]),
        ([-0.5, 0.5, 0.0], [0.0, 0.0]),
    ];
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners.map(|(p, _)| p).to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, corners.map(|(_, uv)| uv).to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; 4]);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

fn rotation([yaw, pitch, roll]: [f32; 3]) -> Quat {
    Quat::from_rotation_y(-yaw.to_radians())
        * Quat::from_rotation_x(pitch.to_radians())
        * Quat::from_rotation_z(roll.to_radians())
}

fn lit(node: &world_draw::Image, lightmap: &LightmapState) -> Lit {
    let light = if node.full_bright {
        CellLight::full_bright()
    } else {
        let out = (rotation(node.rotation) * Vec3::Z * PROBE)
            .as_dvec3()
            .to_array();
        let at: [f64; 3] = std::array::from_fn(|i| node.pos[i] + out[i]);
        lightmap::entity_light(&lightmap.current, at, false)
    };
    Lit {
        tint: [1.0, 1.0, 1.0, node.alpha],
        light,
        dirs: diffuse_lights(super::dimension::current()),
        ..Lit::full_bright()
    }
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
pub(super) fn update_world_images(
    mut commands: Commands,
    mut state: Local<State>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<EntityMaterial>>,
    lightmap: Res<LightmapState>,
    origin: Res<RenderOrigin>,
    time: Res<Time>,
    camera: Query<&Transform, (With<WorldCamera>, Without<WorldImage>)>,
    mut placed: Query<(&mut Transform, &mut Visibility), With<WorldImage>>,
) {
    let state = &mut *state;
    let scene = world_draw::images();
    let ops = std::mem::take(&mut *OPS.lock().unwrap_or_else(PoisonError::into_inner));
    if scene.is_none() && state.scene.is_none() && ops.is_empty() {
        return;
    }

    let mut changed = !ops.is_empty();
    for op in ops {
        match op {
            Op::Add {
                key,
                w,
                h,
                rgba,
                alpha,
            } => {
                #[allow(unused_mut, reason = "the view format is shader_support only")]
                let mut image = super::rgba_image(w, h, rgba, RenderAssetUsages::RENDER_WORLD);
                #[cfg(feature = "shader_support")]
                super::packdraw::allow_display_view(&mut image);
                state.pictures.insert(key, (images.add(image), alpha));
            }
            Op::Remove(key) => {
                state.pictures.remove(&key);
            }
        }
    }
    changed |= match (&state.scene, &scene) {
        (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
        (None, None) => false,
        _ => true,
    };

    if changed {
        let nodes = scene.as_deref().map_or(&[][..], Vec::as_slice);
        let ids: std::collections::HashSet<u64> = nodes.iter().map(|n| n.id).collect();
        let pictures = &state.pictures;
        state.shown.retain(|id, s| {
            let keep = ids.contains(id) && pictures.contains_key(&s.node.picture.key);
            if !keep {
                commands.entity(s.entity).despawn();
            }
            keep
        });
        for node in nodes {
            let Some((texture, alpha)) = state.pictures.get(&node.picture.key) else {
                continue;
            };
            if state.shown.contains_key(&node.id) {
                continue;
            }
            let alpha_mode = match alpha {
                _ if node.alpha < 1.0 => AlphaMode::Blend,
                Alpha::Opaque => AlphaMode::Opaque,
                Alpha::Cutout => AlphaMode::Mask(ALPHA_CUTOUT),
                Alpha::Blend => AlphaMode::Blend,
            };
            let mode = if node.full_bright {
                LightMode::Flat
            } else {
                LightMode::Cardinal
            };
            let cutoff = if node.alpha < 1.0 { 0.0 } else { ALPHA_CUTOUT };
            let material = materials.add(EntityMaterial::new(
                Some(texture.clone()),
                mode,
                alpha_mode,
                cutoff,
                lit(node, &lightmap),
                0,
            ));
            let mesh = state.quad.get_or_insert_with(|| meshes.add(quad())).clone();
            let at = Transform {
                translation: origin.to_render_array(node.pos),
                rotation: rotation(node.rotation),
                scale: Vec3::new(node.size[0], node.size[1], 1.0),
            };
            #[allow(unused_mut, reason = "the shadow opt-out is builtin_shaders only")]
            let mut e = commands.spawn((
                EntityMesh(mesh),
                EntityLook(material.clone()),
                at,
                Visibility::Visible,
                NoPackShadow,
                WorldImage,
            ));
            #[cfg(feature = "builtin_shaders")]
            e.insert(bevy::light::NotShadowCaster);
            state.shown.insert(
                node.id,
                Shown {
                    entity: e.id(),
                    material,
                    node: node.clone(),
                },
            );
        }
        state.scene = scene;
    }

    let moved = state.origin != *origin;
    state.origin = *origin;
    state.since_light += time.delta_secs();
    let relight = state.since_light >= RELIGHT;
    if relight {
        state.since_light = 0.0;
    }
    let eye = camera.single().ok().map(|t| origin.to_world(t.translation));
    for s in state.shown.values() {
        let Ok((mut transform, mut visibility)) = placed.get_mut(s.entity) else {
            continue;
        };
        if moved {
            transform.translation = origin.to_render_array(s.node.pos);
        }
        let near = eye.is_none_or(|eye| {
            eye.distance(DVec3::from_array(s.node.pos)) <= f64::from(s.node.range)
        });
        visibility.set_if_neq(if near {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
        if relight && near && !s.node.full_bright {
            EntityMaterial::relight(&mut materials, &s.material, lit(&s.node, &lightmap));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alpha_is_the_least_the_texels_need() {
        assert_eq!(Alpha::of(&[1, 2, 3, 255, 4, 5, 6, 255]), Alpha::Opaque);
        assert_eq!(Alpha::of(&[1, 2, 3, 255, 4, 5, 6, 0]), Alpha::Cutout);
        assert_eq!(Alpha::of(&[1, 2, 3, 0, 4, 5, 6, 9]), Alpha::Blend);
    }

    #[test]
    fn it_faces_the_way_a_player_would() {
        let faces = |r| rotation(r) * Vec3::Z;
        assert!(faces([0.0; 3]).abs_diff_eq(Vec3::Z, 1e-5));
        assert!(faces([90.0, 0.0, 0.0]).abs_diff_eq(Vec3::NEG_X, 1e-5));
        assert!(faces([0.0, 90.0, 0.0]).abs_diff_eq(Vec3::NEG_Y, 1e-5));
    }
}
