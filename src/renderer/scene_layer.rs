use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use bevy::asset::prelude::AssetChanged;
use bevy::asset::{AsAssetId, AssetId, embedded_asset};
use bevy::camera::primitives::{Aabb, MeshAabb};
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers, VisibilitySystems};
use bevy::core_pipeline::core_3d::{CORE_3D_DEPTH_FORMAT, Transparent3d, TransparentSortingInfo3d};
use bevy::ecs::query::QueryFilter;
use bevy::ecs::system::SystemParamItem;
use bevy::ecs::system::lifetimeless::{Read, SRes};
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeDescriptor};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::globals::{GlobalsBuffer, GlobalsUniform};
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    AddRenderCommand, DrawFunctions, PhaseItem, PhaseItemExtraIndex, RenderCommand,
    RenderCommandResult, SetItemPipeline, TrackedRenderPass, ViewSortedRenderPhases,
};
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, uniform_buffer, uniform_buffer_sized,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntry, BindGroupLayoutDescriptor, BlendFactor as F, BlendState, Buffer,
    BufferDescriptor, BufferId, BufferUsages, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, Face, FragmentState,
    IntoBinding, MultisampleState, PipelineCache, PrimitiveState, RenderPipelineDescriptor,
    SamplerBindingType, ShaderStages, TextureFormat, TextureSampleType, TextureViewId, VertexState,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, ViewUniform, ViewUniformOffset, ViewUniforms};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};

use super::fog::WorldFog;
use super::systems::WorldCamera;

pub(crate) const PARAMS: usize = 3;
const MAX_TEXTURES: usize = 3;

const SOLID_SORT_BIAS: f32 = f32::NEG_INFINITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LayerKind {
    WorldBorder,
    Weather,
    Clouds {
        culled: bool,
    },
    #[cfg_attr(
        not(feature = "click_gui"),
        allow(dead_code, reason = "only click GUI modules draw with it")
    )]
    Esp {
        through: bool,
    },
    Sky {
        additive: bool,
        textured: bool,
    },
    Particles {
        translucent: bool,
    },
    Hand {
        step: u8,
        glint: bool,
        blended: bool,
    },
    Flat,
    Cracks,
    EndPortal,
    #[cfg(feature = "render_lod")]
    DistantTerrain,
    Panorama,
    GlowComposite,
    #[cfg(feature = "benchmark_feature")]
    Benchmark,
}

const SHADERS: &[&str] = &[
    "renderer/world_border.wgsl",
    "renderer/weather.wgsl",
    "renderer/clouds.wgsl",
    "renderer/esp.wgsl",
    "renderer/sky_parts.wgsl",
    "renderer/particles.wgsl",
    "renderer/hand.wgsl",
    "renderer/flat.wgsl",
    "renderer/cracks.wgsl",
    "renderer/panorama.wgsl",
    "renderer/outline_composite.wgsl",
    "blockentities/render/end_portal.wgsl",
    #[cfg(feature = "render_lod")]
    "renderer/lod/lod.wgsl",
    #[cfg(feature = "benchmark_feature")]
    "renderer/benchmark/benchmark.wgsl",
];

impl LayerKind {
    fn shader(self) -> &'static str {
        match self {
            LayerKind::WorldBorder => "renderer/world_border.wgsl",
            LayerKind::Weather => "renderer/weather.wgsl",
            LayerKind::Clouds { .. } => "renderer/clouds.wgsl",
            LayerKind::Esp { .. } => "renderer/esp.wgsl",
            LayerKind::Sky { .. } => "renderer/sky_parts.wgsl",
            LayerKind::Particles { .. } => "renderer/particles.wgsl",
            LayerKind::Hand { .. } => "renderer/hand.wgsl",
            LayerKind::Flat => "renderer/flat.wgsl",
            LayerKind::Cracks => "renderer/cracks.wgsl",
            LayerKind::EndPortal => "blockentities/render/end_portal.wgsl",
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => "renderer/lod/lod.wgsl",
            LayerKind::Panorama => "renderer/panorama.wgsl",
            LayerKind::GlowComposite => "renderer/outline_composite.wgsl",
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => "renderer/benchmark/benchmark.wgsl",
        }
    }

    fn label(self) -> &'static str {
        match self {
            LayerKind::WorldBorder => "world_border",
            LayerKind::Weather => "weather",
            LayerKind::Clouds { .. } => "clouds",
            LayerKind::Esp { .. } => "esp",
            LayerKind::Sky { .. } => "sky",
            LayerKind::Particles { .. } => "particles",
            LayerKind::Hand { .. } => "hand",
            LayerKind::Flat => "flat",
            LayerKind::Cracks => "cracks",
            LayerKind::EndPortal => "end_portal",
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => "distant_terrain",
            LayerKind::Panorama => "panorama",
            LayerKind::GlowComposite => "glow_composite",
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => "benchmark",
        }
    }

    fn textures(self) -> usize {
        match self {
            LayerKind::WorldBorder => 1,
            LayerKind::Weather => 3,
            LayerKind::Particles { .. } => 2,
            LayerKind::Sky { textured, .. } => usize::from(textured),
            LayerKind::Hand { glint, .. } => 1 + usize::from(glint),
            LayerKind::Cracks | LayerKind::Panorama | LayerKind::GlowComposite => 1,
            LayerKind::EndPortal => 2,
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => 2,
            LayerKind::Clouds { .. } | LayerKind::Esp { .. } | LayerKind::Flat => 0,
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => 0,
        }
    }

    fn attributes(self) -> Vec<VertexAttributeDescriptor> {
        let position = Mesh::ATTRIBUTE_POSITION.at_shader_location(0);
        match self {
            LayerKind::WorldBorder => vec![
                position,
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                super::world_border::ATTRIBUTE_WALL.at_shader_location(2),
            ],
            LayerKind::Weather => vec![
                position,
                super::weather::ATTRIBUTE_UV.at_shader_location(1),
                super::weather::ATTRIBUTE_COLUMN.at_shader_location(2),
                super::weather::ATTRIBUTE_PACKED.at_shader_location(3),
            ],
            LayerKind::Clouds { .. } | LayerKind::Flat => {
                vec![position, Mesh::ATTRIBUTE_COLOR.at_shader_location(1)]
            }
            LayerKind::Cracks | LayerKind::Panorama => {
                vec![position, Mesh::ATTRIBUTE_UV_0.at_shader_location(1)]
            }
            LayerKind::EndPortal | LayerKind::GlowComposite => vec![position],
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => vec![
                position,
                super::lod::ATTRIBUTE_COLOR.at_shader_location(1),
                super::lod::ATTRIBUTE_FACE.at_shader_location(2),
            ],
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => vec![
                position,
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
            ],
            LayerKind::Esp { .. } => vec![
                position,
                super::esp_material::ATTRIBUTE_COLOR.at_shader_location(1),
                super::esp_material::ATTRIBUTE_PACKED.at_shader_location(2),
            ],
            LayerKind::Sky { textured, .. } => {
                let mut attributes = vec![position, Mesh::ATTRIBUTE_COLOR.at_shader_location(1)];
                if textured {
                    attributes.push(Mesh::ATTRIBUTE_UV_0.at_shader_location(2));
                }
                attributes
            }
            LayerKind::Particles { .. } => vec![
                position,
                Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
                Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
            ],
            LayerKind::Hand { .. } => vec![
                position,
                Mesh::ATTRIBUTE_UV_0.at_shader_location(1),
                Mesh::ATTRIBUTE_COLOR.at_shader_location(2),
            ],
        }
    }

    fn fogged(self) -> bool {
        #[cfg(feature = "render_lod")]
        if self == LayerKind::DistantTerrain {
            return true;
        }
        matches!(
            self,
            LayerKind::Weather
                | LayerKind::Particles { .. }
                | LayerKind::Flat
                | LayerKind::Cracks
                | LayerKind::EndPortal
        )
    }

    fn solid(self) -> bool {
        match self {
            LayerKind::Particles { translucent } => !translucent,
            LayerKind::Hand { blended, .. } => !blended,
            LayerKind::EndPortal | LayerKind::Panorama => true,
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => true,
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => true,
            _ => false,
        }
    }

    fn blend(self) -> Option<BlendState> {
        match self {
            LayerKind::WorldBorder => Some(super::blend(F::SrcAlpha, F::One, F::One, F::Zero)),
            LayerKind::Sky { additive: true, .. } => {
                Some(super::blend(F::SrcAlpha, F::One, F::Zero, F::One))
            }
            LayerKind::Cracks => Some(super::blend(F::Dst, F::Src, F::Zero, F::One)),
            LayerKind::GlowComposite => Some(super::blend(
                F::SrcAlpha,
                F::OneMinusSrcAlpha,
                F::Zero,
                F::One,
            )),
            _ if self.solid() => None,
            _ => Some(BlendState::ALPHA_BLENDING),
        }
    }

    fn depth_compare(self) -> CompareFunction {
        if self == LayerKind::GlowComposite {
            CompareFunction::Always
        } else {
            CompareFunction::GreaterEqual
        }
    }

    fn depth_bias(self) -> DepthBiasState {
        match self {
            LayerKind::WorldBorder => DepthBiasState {
                constant: 3,
                slope_scale: 3.0,
                clamp: 0.0,
            },
            LayerKind::Hand { step, .. } => DepthBiasState {
                constant: i32::from(step) * super::hand::STEP_BIAS,
                ..default()
            },
            _ => DepthBiasState::default(),
        }
    }

    fn cull_mode(self) -> Option<Face> {
        match self {
            LayerKind::Clouds { culled: true } | LayerKind::Cracks => Some(Face::Back),
            #[cfg(feature = "render_lod")]
            LayerKind::DistantTerrain => Some(Face::Back),
            #[cfg(feature = "benchmark_feature")]
            LayerKind::Benchmark => Some(Face::Back),
            _ => None,
        }
    }

    fn defs(self) -> Vec<ShaderDefVal> {
        let mut defs = platform_defs();
        match self {
            LayerKind::Esp { through } => {
                defs.push(super::hand::band_floor_def());
                if !through {
                    defs.push("DEPTH_TESTED".into());
                }
            }
            LayerKind::Sky { textured: true, .. } => defs.push("TEXTURED".into()),
            LayerKind::Hand { glint, .. } => {
                defs.extend(super::hand::projection_defs());
                if self.solid() {
                    defs.push("CUTOUT".into());
                }
                if glint {
                    defs.push("GLINT".into());
                    defs.extend(super::glint::shader_defs());
                }
            }
            #[cfg(feature = "builtin_shaders")]
            LayerKind::Particles { .. } => defs.push("BUILTIN_SHADERS".into()),
            _ => {}
        }
        defs
    }
}

pub(super) fn platform_defs() -> Vec<ShaderDefVal> {
    if cfg!(all(target_arch = "wasm32", not(feature = "webgpu"))) {
        vec!["WEBGL2".into()]
    } else {
        Vec::new()
    }
}

#[derive(Component, Clone)]
#[require(Transform, Visibility)]
pub(crate) struct SceneLayer {
    pub(crate) kind: LayerKind,
    pub(crate) mesh: Option<Handle<Mesh>>,
    pub(crate) textures: [Option<Handle<Image>>; MAX_TEXTURES],
    pub(crate) params: [Vec4; PARAMS],
    pub(crate) sort_bias: f32,
    pub(crate) instances: u32,
}

impl SceneLayer {
    pub(crate) fn new(kind: LayerKind, mesh: Option<Handle<Mesh>>) -> SceneLayer {
        SceneLayer {
            kind,
            mesh,
            textures: [None, None, None],
            params: [Vec4::ZERO; PARAMS],
            sort_bias: if kind.solid() { SOLID_SORT_BIAS } else { 0.0 },
            instances: 1,
        }
    }
}

impl AsAssetId for SceneLayer {
    type Asset = Mesh;

    fn as_asset_id(&self) -> AssetId<Mesh> {
        self.mesh.as_ref().map_or(AssetId::invalid(), Handle::id)
    }
}

pub(super) fn update_bounds<C: Component + AsAssetId<Asset = Mesh>, F: QueryFilter + 'static>(
    mut commands: Commands,
    meshes: Res<Assets<Mesh>>,
    mut drawn: Query<(Entity, &C, Option<&mut Aabb>), (F, Without<NoFrustumCulling>)>,
) {
    for (entity, mesh, bounds) in &mut drawn {
        let Some(aabb) = meshes
            .get(mesh.as_asset_id())
            .and_then(|mesh| mesh.compute_aabb())
        else {
            continue;
        };
        match bounds {
            Some(mut bounds) => *bounds = aabb,
            None => {
                commands.entity(entity).try_insert(aabb);
            }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct LayerUniform {
    world_from_local: [[f32; 4]; 4],
    params: [[f32; 4]; PARAMS],
}

const UNIFORM_SIZE: u64 = size_of::<LayerUniform>() as u64;

struct ExtractedLayer {
    entity: MainEntity,
    kind: LayerKind,
    mesh: AssetId<Mesh>,
    textures: [Option<AssetId<Image>>; MAX_TEXTURES],
    uniform: LayerUniform,
    sort_bias: f32,
    instances: u32,
    layers: RenderLayers,
    shown: bool,
}

#[derive(Resource, Default)]
pub(crate) struct ExtractedLayers(Vec<ExtractedLayer>);

pub(super) fn fog_params(fog: Option<&WorldFog>) -> [Vec4; 2] {
    let Some(fog) = fog else {
        return [Vec4::ZERO; 2];
    };
    let (environmental, render) = (fog.environmental, fog.render);
    [
        fog.color.to_linear().to_vec4(),
        Vec4::new(environmental.0, environmental.1, render.0, render.1),
    ]
}

fn extract_layers(
    layers: Extract<
        Query<(
            Entity,
            &SceneLayer,
            &GlobalTransform,
            &ViewVisibility,
            Option<&RenderLayers>,
        )>,
    >,
    fog: Extract<Query<&WorldFog, With<WorldCamera>>>,
    mut extracted: ResMut<ExtractedLayers>,
) {
    extracted.0.clear();
    let [haze, ramps] = fog_params(fog.single().ok());
    for (entity, layer, transform, visible, on) in &layers {
        let Some(mesh) = &layer.mesh else { continue };
        let params = if layer.kind.fogged() {
            [layer.params[0], haze, ramps]
        } else {
            layer.params
        };
        extracted.0.push(ExtractedLayer {
            entity: entity.into(),
            kind: layer.kind,
            mesh: mesh.id(),
            textures: layer
                .textures
                .each_ref()
                .map(|texture| texture.as_ref().map(Handle::id)),
            uniform: LayerUniform {
                world_from_local: transform.to_matrix().to_cols_array_2d(),
                params: params.map(|param| param.to_array()),
            },
            sort_bias: layer.sort_bias,
            instances: layer.instances,
            layers: on.cloned().unwrap_or_default(),
            shown: visible.get(),
        });
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    kind: LayerKind,
    topology: PrimitiveTopology,
    layout: MeshVertexBufferLayoutRef,
    format: TextureFormat,
    samples: u32,
}

#[derive(Resource)]
pub(crate) struct LayerPipelines {
    shaders: HashMap<&'static str, Handle<Shader>>,
    layouts: [BindGroupLayoutDescriptor; MAX_TEXTURES + 1],
    ready: HashMap<PipelineKey, Option<CachedRenderPipelineId>>,
    queued: bool,
}

impl LayerPipelines {
    fn new(shaders: HashMap<&'static str, Handle<Shader>>) -> LayerPipelines {
        let stages = ShaderStages::VERTEX_FRAGMENT;
        let layouts = std::array::from_fn(|textures| {
            let mut entries =
                vec![uniform_buffer_sized(false, NonZeroU64::new(UNIFORM_SIZE)).build(0, stages)];
            for i in 0..textures as u32 {
                entries.push(
                    texture_2d(TextureSampleType::Float { filterable: true })
                        .build(1 + 2 * i, stages),
                );
                entries.push(sampler(SamplerBindingType::Filtering).build(2 + 2 * i, stages));
            }
            BindGroupLayoutDescriptor::new("scene_layer", &entries)
        });
        LayerPipelines {
            shaders,
            layouts,
            ready: HashMap::new(),
            queued: false,
        }
    }

    fn get(
        &mut self,
        view: &SceneView,
        cache: &PipelineCache,
        kind: LayerKind,
        mesh: &RenderMesh,
        format: TextureFormat,
        samples: u32,
    ) -> Option<CachedRenderPipelineId> {
        let key = PipelineKey {
            kind,
            topology: mesh.primitive_topology(),
            layout: mesh.layout.clone(),
            format,
            samples,
        };
        if let Some(&id) = self.ready.get(&key) {
            return id;
        }
        let id = self
            .describe(view, &key)
            .map(|descriptor| cache.queue_render_pipeline(descriptor));
        self.ready.insert(key, id);
        id
    }

    fn describe(&self, view: &SceneView, key: &PipelineKey) -> Option<RenderPipelineDescriptor> {
        let kind = key.kind;
        let buffer = match key.layout.0.get_layout(&kind.attributes()) {
            Ok(buffer) => buffer,
            Err(e) => {
                crate::log_warn!("render", "{} layer not drawn: {e}", kind.label());
                return None;
            }
        };
        let shader = self.shaders[kind.shader()].clone();
        let shader_defs = kind.defs();
        Some(RenderPipelineDescriptor {
            label: Some(kind.label().into()),
            layout: vec![view.layout.clone(), self.layouts[kind.textures()].clone()],
            vertex: VertexState {
                shader: shader.clone(),
                shader_defs: shader_defs.clone(),
                entry_point: Some("vertex".into()),
                buffers: vec![buffer],
            },
            primitive: PrimitiveState {
                topology: key.topology,
                cull_mode: kind.cull_mode(),
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(kind.solid()),
                depth_compare: Some(kind.depth_compare()),
                stencil: default(),
                bias: kind.depth_bias(),
            }),
            multisample: MultisampleState {
                count: key.samples,
                ..default()
            },
            fragment: Some(FragmentState {
                shader,
                shader_defs,
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState {
                    format: key.format,
                    blend: kind.blend(),
                    write_mask: if kind == LayerKind::GlowComposite {
                        ColorWrites::COLOR
                    } else {
                        ColorWrites::ALL
                    },
                })],
            }),
            ..default()
        })
    }
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn queue_layers(
    layers: Res<ExtractedLayers>,
    meshes: Res<RenderAssets<RenderMesh>>,
    cache: Res<PipelineCache>,
    scene_view: Res<SceneView>,
    mut pipelines: ResMut<LayerPipelines>,
    draws: Res<DrawFunctions<Transparent3d>>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    views: Query<(&ExtractedView, &Msaa, Option<&RenderLayers>), With<ExtractedCamera>>,
) {
    pipelines.queued = false;
    let draw_function = draws.read().id::<DrawSceneLayer>();
    let world = RenderLayers::default();
    for (view, msaa, on) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let on = on.unwrap_or(&world);
        for layer in layers
            .0
            .iter()
            .filter(|layer| layer.shown && layer.layers.intersects(on))
        {
            let Some(mesh) = meshes.get(layer.mesh) else {
                continue;
            };
            let Some(pipeline) = pipelines.get(
                &scene_view,
                &cache,
                layer.kind,
                mesh,
                view.target_format,
                msaa.samples(),
            ) else {
                continue;
            };
            let model = Mat4::from_cols_array_2d(&layer.uniform.world_from_local);
            pipelines.queued = true;
            phase.add_transient(Transparent3d {
                sorting_info: TransparentSortingInfo3d::Sorted {
                    mesh_center: model.transform_point3(mesh.aabb_center),
                    depth_bias: layer.sort_bias,
                },
                distance: 0.0,
                pipeline,
                entity: (Entity::PLACEHOLDER, layer.entity),
                draw_function,
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::None,
                indexed: true,
            });
        }
    }
}

#[cfg(not(feature = "builtin_shaders"))]
pub(crate) type ViewKey = (TextureFormat, u32);
#[cfg(feature = "builtin_shaders")]
pub(crate) type ViewKey = bevy::pbr::MeshPipelineKey;

#[cfg(not(feature = "builtin_shaders"))]
pub(crate) type SetView = SetSceneView<0>;
#[cfg(feature = "builtin_shaders")]
pub(crate) type SetView = (
    bevy::pbr::SetMeshViewBindGroup<0>,
    bevy::pbr::SetMeshViewBindingArrayBindGroup<1>,
);

#[derive(Resource)]
pub(crate) struct SceneView {
    pub(super) layout: BindGroupLayoutDescriptor,
    group: Option<((BufferId, BufferId), BindGroup)>,
}

impl SceneView {
    fn new() -> SceneView {
        let stages = ShaderStages::VERTEX_FRAGMENT;
        let layout = BindGroupLayoutDescriptor::new(
            "scene_view",
            &[
                uniform_buffer::<ViewUniform>(true).build(0, stages),
                uniform_buffer::<GlobalsUniform>(false).build(1, stages),
            ],
        );
        SceneView {
            layout,
            group: None,
        }
    }
}

fn prepare_scene_view(
    device: Res<RenderDevice>,
    cache: Res<PipelineCache>,
    view_uniforms: Res<ViewUniforms>,
    globals: Res<GlobalsBuffer>,
    mut scene_view: ResMut<SceneView>,
) {
    let (Some(view_buffer), Some(globals_buffer), Some(view), Some(globals)) = (
        view_uniforms.uniforms.buffer(),
        globals.buffer.buffer(),
        view_uniforms.uniforms.binding(),
        globals.buffer.binding(),
    ) else {
        return;
    };
    let key = (view_buffer.id(), globals_buffer.id());
    if scene_view
        .group
        .as_ref()
        .is_some_and(|(built, _)| *built == key)
    {
        return;
    }
    let group = device.create_bind_group(
        "scene_view",
        &cache.get_bind_group_layout(&scene_view.layout),
        &[
            BindGroupEntry {
                binding: 0,
                resource: view,
            },
            BindGroupEntry {
                binding: 1,
                resource: globals,
            },
        ],
    );
    scene_view.group = Some((key, group));
}

pub(crate) struct SetSceneView<const I: usize>;

impl<P: PhaseItem, const I: usize> RenderCommand<P> for SetSceneView<I> {
    type Param = SRes<SceneView>;
    type ViewQuery = Read<ViewUniformOffset>;
    type ItemQuery = ();

    fn render<'w>(
        _item: &P,
        view: &'w ViewUniformOffset,
        _entity: Option<()>,
        scene_view: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some((_, group)) = &scene_view.into_inner().group else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(I, group, &[view.offset]);
        RenderCommandResult::Success
    }
}

struct PreparedLayer {
    mesh: AssetId<Mesh>,
    instances: u32,
    buffer: Buffer,
    written: Option<LayerUniform>,
    group: Option<([Option<TextureViewId>; MAX_TEXTURES], BindGroup)>,
}

#[derive(Resource, Default)]
pub(crate) struct LayerBindings {
    layers: HashMap<MainEntity, PreparedLayer>,
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn prepare_layers(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    pipelines: Res<LayerPipelines>,
    layers: Res<ExtractedLayers>,
    images: Res<RenderAssets<GpuImage>>,
    mut bindings: ResMut<LayerBindings>,
) {
    if bindings.layers.len() > layers.0.len() {
        let live: HashSet<MainEntity> = layers.0.iter().map(|layer| layer.entity).collect();
        bindings.layers.retain(|entity, _| live.contains(entity));
    }
    if !pipelines.queued {
        return;
    }
    for layer in layers.0.iter().filter(|layer| layer.shown) {
        let prepared = bindings
            .layers
            .entry(layer.entity)
            .or_insert_with(|| PreparedLayer {
                mesh: layer.mesh,
                instances: layer.instances,
                buffer: device.create_buffer(&BufferDescriptor {
                    label: Some("scene_layer"),
                    size: UNIFORM_SIZE,
                    usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }),
                written: None,
                group: None,
            });
        prepared.mesh = layer.mesh;
        prepared.instances = layer.instances;
        if prepared.written != Some(layer.uniform) {
            queue.write_buffer(&prepared.buffer, 0, bytemuck::bytes_of(&layer.uniform));
            prepared.written = Some(layer.uniform);
        }

        let count = layer.kind.textures();
        let bound = layer
            .textures
            .map(|texture| texture.and_then(|id| images.get(id)));
        if bound[..count].iter().any(Option::is_none) {
            prepared.group = None;
            continue;
        }
        let key = bound.map(|image| image.map(|image| image.texture_view.id()));
        if prepared
            .group
            .as_ref()
            .is_some_and(|(built, _)| *built == key)
        {
            continue;
        }
        let mut entries = vec![BindGroupEntry {
            binding: 0,
            resource: prepared.buffer.as_entire_binding(),
        }];
        for (i, image) in bound[..count].iter().flatten().enumerate() {
            let i = i as u32;
            entries.push(BindGroupEntry {
                binding: 1 + 2 * i,
                resource: (&image.texture_view).into_binding(),
            });
            entries.push(BindGroupEntry {
                binding: 2 + 2 * i,
                resource: (&image.sampler).into_binding(),
            });
        }
        let group = device.create_bind_group(
            layer.kind.label(),
            &cache.get_bind_group_layout(&pipelines.layouts[count]),
            &entries,
        );
        prepared.group = Some((key, group));
    }
}

type DrawSceneLayer = (SetItemPipeline, SetSceneView<0>, DrawLayer);

struct DrawLayer;

impl RenderCommand<Transparent3d> for DrawLayer {
    type Param = (
        SRes<LayerBindings>,
        SRes<RenderAssets<RenderMesh>>,
        SRes<MeshAllocator>,
    );
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        item: &Transparent3d,
        _view: (),
        _entity: Option<()>,
        (bindings, meshes, allocator): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let bindings = bindings.into_inner();
        let allocator = allocator.into_inner();
        let Some(layer) = bindings.layers.get(&item.main_entity()) else {
            return RenderCommandResult::Skip;
        };
        let Some((_, group)) = &layer.group else {
            return RenderCommandResult::Skip;
        };
        let (Some(mesh), Some(vertices)) = (
            meshes.into_inner().get(layer.mesh),
            allocator.mesh_vertex_slice(&layer.mesh),
        ) else {
            return RenderCommandResult::Skip;
        };
        pass.set_bind_group(1, group, &[]);
        pass.set_vertex_buffer(0, vertices.buffer.slice(..));
        let instances = 0..layer.instances;
        match &mesh.buffer_info {
            RenderMeshBufferInfo::Indexed {
                count,
                index_format,
            } => {
                let Some(indices) = allocator.mesh_index_slice(&layer.mesh) else {
                    return RenderCommandResult::Skip;
                };
                pass.set_index_buffer(indices.buffer.slice(..), *index_format);
                let first = indices.range.start;
                pass.draw_indexed(first..first + count, vertices.range.start as i32, instances);
            }
            RenderMeshBufferInfo::NonIndexed => pass.draw(vertices.range.clone(), instances),
        }
        RenderCommandResult::Success
    }
}

#[cfg(target_arch = "wasm32")]
impl ExtractedLayers {
    pub(crate) fn listed(
        &self,
        on: RenderLayers,
    ) -> impl Iterator<Item = (MainEntity, LayerKind)> + '_ {
        self.0
            .iter()
            .filter(move |layer| layer.layers.intersects(&on))
            .map(|layer| (layer.entity, layer.kind))
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn warm(
    world: &mut World,
    entity: MainEntity,
    format: TextureFormat,
    samples: u32,
) -> Option<Option<CachedRenderPipelineId>> {
    world.resource_scope(|world, mut pipelines: Mut<LayerPipelines>| {
        let layers = world.resource::<ExtractedLayers>();
        let layer = layers.0.iter().find(|layer| layer.entity == entity)?;
        let mesh = world
            .resource::<RenderAssets<RenderMesh>>()
            .get(layer.mesh)?;
        Some(pipelines.get(
            world.resource::<SceneView>(),
            world.resource::<PipelineCache>(),
            layer.kind,
            mesh,
            format,
            samples,
        ))
    })
}

pub(crate) struct SceneLayerPlugin;

impl Plugin for SceneLayerPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "scene_view.wgsl");
        bevy::shader::load_shader_library!(app, "scene_layer.wgsl");
        bevy::shader::load_shader_library!(app, "esp_common.wgsl");
        embedded_asset!(app, "world_border.wgsl");
        embedded_asset!(app, "weather.wgsl");
        embedded_asset!(app, "clouds.wgsl");
        embedded_asset!(app, "esp.wgsl");
        embedded_asset!(app, "sky_parts.wgsl");
        embedded_asset!(app, "particles.wgsl");
        embedded_asset!(app, "hand.wgsl");
        embedded_asset!(app, "flat.wgsl");
        embedded_asset!(app, "cracks.wgsl");
        embedded_asset!(app, "panorama.wgsl");
        embedded_asset!(app, "outline_composite.wgsl");
        app.add_systems(
            PostUpdate,
            update_bounds::<SceneLayer, Or<(AssetChanged<SceneLayer>, Without<Aabb>)>>
                .in_set(VisibilitySystems::CalculateBounds),
        );
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<ExtractedLayers>()
            .init_resource::<LayerBindings>()
            .add_render_command::<Transparent3d, DrawSceneLayer>()
            .add_systems(ExtractSchedule, extract_layers)
            .add_systems(
                Render,
                (
                    queue_layers.in_set(RenderSystems::QueueMeshes),
                    (prepare_scene_view, prepare_layers).in_set(RenderSystems::PrepareBindGroups),
                ),
            );
    }

    fn finish(&self, app: &mut App) {
        let shaders = {
            let assets = app.world().resource::<AssetServer>();
            SHADERS
                .iter()
                .map(|&path| (path, assets.load(super::embedded_path(path))))
                .collect()
        };
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app
                .insert_resource(LayerPipelines::new(shaders))
                .insert_resource(SceneView::new());
        }
    }
}
