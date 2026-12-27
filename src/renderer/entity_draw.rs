use std::collections::HashMap;
use std::num::NonZeroU64;

#[cfg(feature = "builtin_shaders")]
use bevy::asset::embedded_asset;
use bevy::asset::{Asset, AssetId, UntypedAssetId, uuid::Uuid};
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::core_3d::{
    AlphaMask3d, CORE_3D_DEPTH_FORMAT, Transparent3d, TransparentSortingInfo3d,
};
use bevy::core_pipeline::prepass::{OpaqueNoLightmap3dBatchSetKey, OpaqueNoLightmap3dBinKey};
use bevy::ecs::system::SystemParamItem;
use bevy::ecs::system::lifetimeless::SRes;
use bevy::math::Affine3A;
use bevy::mesh::{MeshVertexBufferLayoutRef, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::extract_component::ExtractComponentPlugin;
use bevy::render::mesh::allocator::{MeshAllocator, MeshSlabs};
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    AddRenderCommand, BinnedRenderPhaseType, DrawFunctions, InputUniformIndex, PhaseItem,
    PhaseItemExtraIndex, RenderCommand, RenderCommandResult, TrackedRenderPass,
    ViewBinnedRenderPhases, ViewSortedRenderPhases,
};
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer_sized};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntry, BindGroupLayoutDescriptor, BindingResource, BlendState, Buffer,
    BufferBinding, BufferDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState,
    ColorWrites, CompareFunction, DepthBiasState, DepthStencilState, Face, FragmentState,
    IntoBinding, MultisampleState, PipelineCache, PrimitiveState, RenderPipelineDescriptor,
    SamplerBindingType, ShaderStages, TextureSampleType, TextureViewId, VertexState,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::{FallbackImage, GpuImage};
use bevy::render::view::ExtractedView;
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};

use super::entity_material::{
    DrawOrder, EntityLook, EntityMaterial, EntityMesh, EntityParams, LightMode, diffuse_lights,
};
use super::fog::WorldFog;
use super::outline::{GLOW_LAYER, GlowCamera};
use super::scene_layer::{self, SetView, ViewKey};
use super::systems::WorldCamera;
use super::terrain_pool::TerrainView;

#[cfg(feature = "builtin_shaders")]
mod sun;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    world_from_local: [[f32; 4]; 3],
    tint: [f32; 4],
    light: [f32; 4],
    glint_overlay: [f32; 4],
    bits: [u32; 4],
    #[cfg(feature = "builtin_shaders")]
    lights: [[f32; 4]; 3],
}

impl Instance {
    fn new(params: &EntityParams, world: &Affine3A) -> Instance {
        Instance {
            world_from_local: rows(world),
            tint: params.tint.to_array(),
            light: params.light.to_array(),
            glint_overlay: params.glint.truncate().extend(params.light1.w).to_array(),
            bits: [
                params.mode,
                u32::from(params.light0.w > 0.0),
                u32::from(params.light1.y < 0.0),
                0,
            ],
            #[cfg(feature = "builtin_shaders")]
            lights: [params.light_floor, params.light_block, params.light_sky]
                .map(|v| v.to_array()),
        }
    }
}

fn rows(world: &Affine3A) -> [[f32; 4]; 3] {
    [0, 1, 2].map(|i| world.matrix3.row(i).extend(world.translation[i]).to_array())
}

const INSTANCE_SIZE: usize = size_of::<Instance>();

const CHUNK: usize = 16384 / INSTANCE_SIZE / 16 * 16;
const CHUNK_SIZE: usize = CHUNK * INSTANCE_SIZE;
const _: () = assert!(CHUNK_SIZE.is_multiple_of(256));

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct FrameUniform {
    fog: [[f32; 4]; 2],
    diffuse: [[f32; 4]; 4],
}

const FRAME_SIZE: u64 = size_of::<FrameUniform>() as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Blend {
    None,
    Alpha,
    Premultiplied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Style {
    blend: Blend,
    depth_bias: i32,
    layering: i8,
    see_through: bool,
    glint: bool,
    water_mask: bool,
    writes_depth: bool,
    cull: bool,
}

impl Style {
    pub(crate) fn of(material: &EntityMaterial) -> Style {
        let blend = match material.alpha_mode {
            AlphaMode::Blend | AlphaMode::Multiply => Blend::Alpha,
            AlphaMode::Premultiplied | AlphaMode::Add => Blend::Premultiplied,
            AlphaMode::Opaque | AlphaMode::Mask(_) | AlphaMode::AlphaToCoverage => Blend::None,
        };
        Style {
            blend,
            depth_bias: material.depth_bias,
            layering: material.layering,
            see_through: material.see_through,
            glint: material.params.glint.z > 0.0 && material.glint_texture.is_some(),
            water_mask: material.params.mode == LightMode::WaterMask as u32,
            writes_depth: blend == Blend::None || material.writes_depth(),
            cull: material.cull,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum List {
    World,
    Glow,
    #[cfg_attr(
        not(feature = "builtin_shaders"),
        allow(dead_code, reason = "only that build has the map")
    )]
    Shadow,
}

const LISTS: usize = 3;

type Textures = (Option<AssetId<Image>>, Option<AssetId<Image>>);

fn textures_of(material: &EntityMaterial) -> Textures {
    (
        material.texture.as_ref().map(Handle::id),
        material.glint_texture.as_ref().map(Handle::id),
    )
}

struct Draw {
    entity: MainEntity,
    view: List,
    shown: bool,
    casts: bool,
    order: DrawOrder,
    style: Style,
    textures: Textures,
    mesh: AssetId<Mesh>,
    sort_bias: f32,
    place: u128,
}

impl Draw {
    fn place(
        order: DrawOrder,
        style: Style,
        (texture, _): Textures,
        mesh: AssetId<Mesh>,
        index: u32,
    ) -> u128 {
        fn low<A: Asset>(id: AssetId<A>) -> u32 {
            match id {
                AssetId::Index { index, .. } => index.to_bits() as u32,
                AssetId::Uuid { uuid } => uuid.as_u128() as u32,
            }
        }
        let flags =
            u16::from(style.see_through) | u16::from(style.glint) << 1 | u16::from(style.cull) << 2;
        let style = (style.depth_bias as u16).rotate_left(6) ^ (style.layering as u16) << 3 ^ flags;
        u128::from(order.0) << 112
            | u128::from(style) << 96
            | u128::from(texture.map_or(0, low)) << 64
            | u128::from(low(mesh)) << 32
            | u128::from(index)
    }
}

#[derive(Resource, Default)]
struct ExtractedEntities {
    draws: Vec<Draw>,
    instances: Vec<Instance>,
    frame: FrameUniform,
}

#[cfg(feature = "builtin_shaders")]
type Casting = (
    &'static InheritedVisibility,
    Has<bevy::light::NotShadowCaster>,
);
#[cfg(not(feature = "builtin_shaders"))]
type Casting = ();

fn casts(casting: <Casting as bevy::ecs::query::QueryData>::Item<'_, '_>) -> bool {
    #[cfg(feature = "builtin_shaders")]
    return casting.0.get() && !casting.1 && super::terrain::builtin_shaders_enabled();
    #[cfg(not(feature = "builtin_shaders"))]
    {
        let () = casting;
        false
    }
}

#[allow(clippy::type_complexity)]
fn extract_entities(
    meshes: Extract<
        Query<(
            Entity,
            &EntityMesh,
            &EntityLook,
            &DrawOrder,
            &GlobalTransform,
            &ViewVisibility,
            Option<&RenderLayers>,
            Casting,
        )>,
    >,
    rigs: Extract<Res<crate::entities::EntityRigs>>,
    materials: Extract<Res<Assets<EntityMaterial>>>,
    fog: Extract<Query<&WorldFog, With<WorldCamera>>>,
    mut extracted: ResMut<ExtractedEntities>,
) {
    let extracted = &mut *extracted;
    let [[a, b], [c, d]] = [
        super::dimension::Dimension::Overworld,
        super::dimension::Dimension::Nether,
    ]
    .map(diffuse_lights);
    extracted.frame = FrameUniform {
        fog: scene_layer::fog_params(fog.single().ok()).map(|v| v.to_array()),
        diffuse: [a, b, c, d].map(|v| v.extend(0.0).to_array()),
    };
    extracted.draws.clear();
    extracted.instances.clear();
    let glow = RenderLayers::layer(GLOW_LAYER);
    for (entity, mesh, look, &order, transform, visible, layers, casting) in &meshes {
        let (shown, casts) = (visible.get(), casts(casting));
        if !shown && !casts {
            continue;
        }
        let view = match layers {
            None => List::World,
            Some(layers) if layers.intersects(&RenderLayers::default()) => List::World,
            Some(layers) if layers.intersects(&glow) => List::Glow,
            Some(_) => continue,
        };
        let Some(material) = materials.get(&look.0) else {
            continue;
        };
        let (style, textures) = (Style::of(material), textures_of(material));
        extracted.draws.push(Draw {
            entity: entity.into(),
            view,
            shown,
            casts,
            order,
            style,
            textures,
            mesh: mesh.0.id(),
            sort_bias: material.phase_bias(),
            place: Draw::place(
                order,
                style,
                textures,
                mesh.0.id(),
                extracted.draws.len() as u32,
            ),
        });
        extracted
            .instances
            .push(Instance::new(&material.params, &transform.affine()));
    }

    let order = rigs.displays.order();
    for (look, parts) in rigs.displays.drawn() {
        let Some(material) = materials.get(look) else {
            continue;
        };
        let (style, textures) = (Style::of(material), textures_of(material));
        let instance = Instance::new(&material.params, &Affine3A::IDENTITY);
        for part in parts {
            let mesh = part.mesh();
            extracted.draws.push(Draw {
                entity: display_item(extracted.draws.len()),
                view: List::World,
                shown: true,
                casts: false,
                order,
                style,
                textures,
                mesh,
                sort_bias: material.phase_bias(),
                place: Draw::place(order, style, textures, mesh, extracted.draws.len() as u32),
            });
            extracted.instances.push(Instance {
                world_from_local: rows(part.world()),
                ..instance
            });
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct PipelineKey {
    style: Style,
    view: ViewKey,
    topology: PrimitiveTopology,
    layout: MeshVertexBufferLayoutRef,
    fancy: bool,
    shadow: bool,
}

#[derive(Resource)]
struct EntityPipelines {
    shader: Handle<Shader>,
    #[cfg_attr(
        not(feature = "builtin_shaders"),
        allow(dead_code, reason = "only that build draws a shadow map")
    )]
    shadow_shader: Handle<Shader>,
    instance_layout: BindGroupLayoutDescriptor,
    texture_layouts: [BindGroupLayoutDescriptor; 2],
    ready: HashMap<PipelineKey, Option<CachedRenderPipelineId>>,
    last: Option<(PipelineKey, Option<CachedRenderPipelineId>)>,
}

struct ViewPart {
    layout: Vec<BindGroupLayoutDescriptor>,
    defs: Vec<ShaderDefVal>,
}

impl EntityPipelines {
    fn new(shader: Handle<Shader>, shadow_shader: Handle<Shader>) -> EntityPipelines {
        let stages = ShaderStages::VERTEX_FRAGMENT;
        let instance_layout = BindGroupLayoutDescriptor::new(
            "entity_instances",
            &[
                uniform_buffer_sized(true, NonZeroU64::new(CHUNK_SIZE as u64)).build(0, stages),
                uniform_buffer_sized(false, NonZeroU64::new(FRAME_SIZE)).build(1, stages),
            ],
        );
        let texture_layouts = [1u32, 2].map(|textures| {
            let mut entries = Vec::new();
            for i in 0..textures {
                let stage = ShaderStages::FRAGMENT;
                entries.push(
                    texture_2d(TextureSampleType::Float { filterable: true }).build(2 * i, stage),
                );
                entries.push(sampler(SamplerBindingType::Filtering).build(2 * i + 1, stage));
            }
            BindGroupLayoutDescriptor::new("entity_textures", &entries)
        });
        EntityPipelines {
            shader,
            shadow_shader,
            instance_layout,
            texture_layouts,
            ready: HashMap::new(),
            last: None,
        }
    }

    fn get(
        &mut self,
        views: &ViewLayouts,
        cache: &PipelineCache,
        style: Style,
        mesh: &RenderMesh,
        view: ViewKey,
        shadow: bool,
    ) -> Option<CachedRenderPipelineId> {
        let key = PipelineKey {
            style,
            view,
            topology: mesh.primitive_topology(),
            layout: mesh.layout.clone(),
            #[cfg(feature = "builtin_shaders")]
            fancy: super::terrain::builtin_shaders_enabled(),
            #[cfg(not(feature = "builtin_shaders"))]
            fancy: false,
            shadow,
        };
        if let Some((last, id)) = &self.last
            && *last == key
        {
            return *id;
        }
        let id = match self.ready.get(&key) {
            Some(&id) => id,
            None => {
                let id = self
                    .describe(views, &key)
                    .map(|descriptor| cache.queue_render_pipeline(descriptor));
                self.ready.insert(key.clone(), id);
                id
            }
        };
        self.last = Some((key, id));
        id
    }

    fn describe(&self, views: &ViewLayouts, key: &PipelineKey) -> Option<RenderPipelineDescriptor> {
        let style = key.style;
        let attributes = [
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            Mesh::ATTRIBUTE_COLOR.at_shader_location(3),
        ];
        let buffer = match key.layout.0.get_layout(&attributes) {
            Ok(buffer) => buffer,
            Err(e) => {
                crate::log_warn!("render", "entity mesh not drawn: {e}");
                return None;
            }
        };
        #[cfg(feature = "builtin_shaders")]
        let ViewPart {
            mut layout,
            mut defs,
        } = views.part(key);
        #[cfg(not(feature = "builtin_shaders"))]
        let ViewPart {
            mut layout,
            mut defs,
        } = ViewPart {
            layout: vec![views.layout.clone()],
            defs: scene_layer::platform_defs(),
        };
        defs.push(ShaderDefVal::UInt("INSTANCES".into(), CHUNK as u32));
        defs.push(ShaderDefVal::UInt(
            "INSTANCE_GROUP".into(),
            layout.len() as u32,
        ));
        defs.push(ShaderDefVal::UInt(
            "TEXTURE_GROUP".into(),
            layout.len() as u32 + 1,
        ));
        layout.push(self.instance_layout.clone());
        layout.push(self.texture_layouts[usize::from(style.glint)].clone());
        #[cfg(feature = "builtin_shaders")]
        if key.shadow {
            return Some(sun::shadow_pipeline(
                self.shadow_shader.clone(),
                views,
                key,
                layout,
                defs,
                buffer,
            ));
        }

        let mut vertex_defs = defs.clone();
        if style.see_through {
            vertex_defs.push("SEE_THROUGH".into());
            vertex_defs.push(super::hand::band_floor_def());
        } else if style.layering != 0 {
            vertex_defs.push(layering_def(style.layering));
        }
        let mut fragment_defs = defs;
        if style.glint {
            fragment_defs.push("ENTITY_GLINT".into());
            fragment_defs.extend(super::glint::shader_defs());
        }
        #[cfg(not(feature = "builtin_shaders"))]
        let (format, samples) = key.view;
        #[cfg(feature = "builtin_shaders")]
        let (format, samples) = (key.view.target_format(), key.view.msaa_samples());
        Some(RenderPipelineDescriptor {
            label: Some("entity".into()),
            layout,
            vertex: VertexState {
                shader: self.shader.clone(),
                shader_defs: vertex_defs,
                entry_point: Some("vertex".into()),
                buffers: vec![buffer],
            },
            primitive: PrimitiveState {
                topology: key.topology,
                cull_mode: style.cull.then_some(Face::Back),
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(style.writes_depth),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: DepthBiasState {
                    constant: style.depth_bias,
                    ..default()
                },
            }),
            multisample: MultisampleState {
                count: samples,
                ..default()
            },
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                shader_defs: fragment_defs,
                entry_point: Some("fragment".into()),
                targets: vec![Some(ColorTargetState {
                    format,
                    blend: match style.blend {
                        Blend::None => None,
                        Blend::Alpha => Some(BlendState::ALPHA_BLENDING),
                        Blend::Premultiplied => Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    },
                    write_mask: if style.water_mask {
                        ColorWrites::empty()
                    } else {
                        ColorWrites::ALL
                    },
                })],
            }),
            ..default()
        })
    }
}

fn layering_def(bias: i8) -> ShaderDefVal {
    let k = 1.0 - bias as f32 / 4096.0;
    ShaderDefVal::UInt("VIEW_LAYERING_BITS".into(), (1.0 / k).to_bits())
}

#[cfg(not(feature = "builtin_shaders"))]
type ViewLayouts = scene_layer::SceneView;
#[cfg(feature = "builtin_shaders")]
type ViewLayouts = sun::MeshViews;

fn list_item() -> (Entity, MainEntity) {
    let entity = Entity::from_raw_u32(0xFE00_0000).expect("below u32::MAX");
    (entity, entity.into())
}

fn display_item(index: usize) -> MainEntity {
    Entity::from_raw_u32(0xFC00_0000 + index as u32)
        .expect("below u32::MAX")
        .into()
}

fn list_bin() -> UntypedAssetId {
    AssetId::<Mesh>::Uuid {
        uuid: Uuid::from_u128(0xE771_7135 << 64),
    }
    .untyped()
}

#[derive(Resource, Default)]
struct QueuedLists([Option<ViewKey>; LISTS]);

#[allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    reason = "a Bevy system's parameters"
)]
fn queue_entities(
    extracted: Res<ExtractedEntities>,
    meshes: Res<RenderAssets<RenderMesh>>,
    cache: Res<PipelineCache>,
    layouts: Res<ViewLayouts>,
    mut pipelines: ResMut<EntityPipelines>,
    mut queued: ResMut<QueuedLists>,
    solid_draws: Res<DrawFunctions<AlphaMask3d>>,
    blended_draws: Res<DrawFunctions<Transparent3d>>,
    mut solid_phases: ResMut<ViewBinnedRenderPhases<AlphaMask3d>>,
    mut blended_phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    views: Query<
        (&ExtractedView, &Msaa, Has<TerrainView>),
        Or<(With<TerrainView>, With<GlowCamera>)>,
    >,
    #[cfg(feature = "builtin_shaders")] keys: Res<bevy::pbr::ViewKeyCache>,
) {
    queued.0 = default();
    let solid_draw = solid_draws.read().id::<DrawSolid>();
    let blended_draw = blended_draws.read().id::<DrawBlended>();
    for (view, msaa, world) in &views {
        let list = if world { List::World } else { List::Glow };
        let mut phase = solid_phases.get_mut(&view.retained_view_entity);
        if let Some(phase) = &mut phase {
            phase.remove(list_item().1);
        }
        #[cfg(not(feature = "builtin_shaders"))]
        let key = (view.target_format, msaa.samples());
        #[cfg(feature = "builtin_shaders")]
        let Some(&key) = keys.get(&view.retained_view_entity) else {
            let _ = msaa;
            continue;
        };

        let shown = || {
            extracted
                .draws
                .iter()
                .enumerate()
                .filter(move |(_, draw)| draw.shown && draw.view == list)
        };
        if let Some(phase) = phase
            && shown().any(|(_, draw)| draw.style.blend == Blend::None)
        {
            queued.0[list as usize] = Some(key);
            phase.add(
                OpaqueNoLightmap3dBatchSetKey {
                    pipeline: CachedRenderPipelineId::INVALID,
                    draw_function: solid_draw,
                    material_bind_group_index: None,
                    slabs: MeshSlabs::default(),
                },
                OpaqueNoLightmap3dBinKey {
                    asset_id: list_bin(),
                },
                list_item(),
                InputUniformIndex::default(),
                BinnedRenderPhaseType::NonMesh,
            );
        }

        let Some(phase) = blended_phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        let mut blended: Vec<_> = shown()
            .filter(|(_, draw)| draw.style.blend != Blend::None)
            .collect();
        blended.sort_by_key(|(_, draw)| draw.order);
        for (index, draw) in blended {
            let Some(mesh) = meshes.get(draw.mesh) else {
                continue;
            };
            let Some(pipeline) = pipelines.get(&layouts, &cache, draw.style, mesh, key, false)
            else {
                continue;
            };
            let [x, y, z] = extracted.instances[index]
                .world_from_local
                .map(|row| Vec4::from_array(row));
            let centre = mesh.aabb_center.extend(1.0);
            phase.add_transient(Transparent3d {
                sorting_info: TransparentSortingInfo3d::Sorted {
                    mesh_center: Vec3::new(x.dot(centre), y.dot(centre), z.dot(centre)),
                    depth_bias: draw.sort_bias,
                },
                distance: 0.0,
                pipeline,
                entity: (Entity::PLACEHOLDER, draw.entity),
                draw_function: blended_draw,
                batch_range: 0..1,
                extra_index: PhaseItemExtraIndex::DynamicOffset(index as u32),
                indexed: true,
            });
        }
    }
}

struct Run {
    pipeline: CachedRenderPipelineId,
    mesh: AssetId<Mesh>,
    textures: Textures,
    group: BindGroup,
    first: u32,
    count: u32,
}

type TextureGroup = ((TextureViewId, Option<TextureViewId>), BindGroup);

#[derive(Default)]
struct SolidOrder {
    extracted: Vec<u128>,
    sorted: Vec<u128>,
}

#[derive(Resource, Default)]
struct PreparedEntities {
    instances: Vec<Instance>,
    runs: Vec<Run>,
    lists: [std::ops::Range<usize>; LISTS],
    buffer: Option<(Buffer, BindGroup)>,
    frame: Option<(Buffer, FrameUniform)>,
    textures: HashMap<Textures, TextureGroup>,
    uploaded: Vec<Instance>,
    order: [SolidOrder; LISTS],
    places: Vec<u128>,
}

enum Added {
    Joined,
    Opened(u32),
    Skipped,
}

struct Building<'a> {
    instances: &'a mut Vec<Instance>,
    runs: &'a mut Vec<Run>,
    textures: &'a mut HashMap<Textures, TextureGroup>,
    images: &'a RenderAssets<GpuImage>,
    fallback: &'a FallbackImage,
    device: &'a RenderDevice,
    cache: &'a PipelineCache,
    layouts: &'a [BindGroupLayoutDescriptor; 2],
}

fn images_of<'a>(
    images: &'a RenderAssets<GpuImage>,
    fallback: &'a FallbackImage,
    (texture, glint): Textures,
) -> Option<(&'a GpuImage, Option<&'a GpuImage>)> {
    let texture = match texture {
        Some(id) => images.get(id)?,
        None => &fallback.d2,
    };
    let glint = match glint {
        Some(id) => Some(images.get(id)?),
        None => None,
    };
    Some((texture, glint))
}

impl Building<'_> {
    fn add(
        &mut self,
        draw: &Draw,
        instance: &Instance,
        pipeline: CachedRenderPipelineId,
        join: bool,
    ) -> Added {
        let at = self.instances.len();
        if join
            && !at.is_multiple_of(CHUNK)
            && let Some(run) = self.runs.last_mut()
            && (run.pipeline, run.mesh, run.textures) == (pipeline, draw.mesh, draw.textures)
        {
            run.count += 1;
            self.instances.push(*instance);
            return Added::Joined;
        }
        let Some(group) = self.group(draw.textures) else {
            return Added::Skipped;
        };
        self.instances.push(*instance);
        self.runs.push(Run {
            pipeline,
            mesh: draw.mesh,
            textures: draw.textures,
            group,
            first: at as u32,
            count: 1,
        });
        Added::Opened(self.runs.len() as u32 - 1)
    }

    fn group(&mut self, textures: Textures) -> Option<BindGroup> {
        if let Some((_, group)) = self.textures.get(&textures) {
            return Some(group.clone());
        }
        let (texture, glint) = images_of(self.images, self.fallback, textures)?;
        let mut entries = Vec::with_capacity(4);
        for (i, image) in std::iter::once(texture).chain(glint).enumerate() {
            let i = i as u32;
            entries.push(BindGroupEntry {
                binding: 2 * i,
                resource: (&image.texture_view).into_binding(),
            });
            entries.push(BindGroupEntry {
                binding: 2 * i + 1,
                resource: (&image.sampler).into_binding(),
            });
        }
        let layout = self
            .cache
            .get_bind_group_layout(&self.layouts[usize::from(glint.is_some())]);
        let group = self
            .device
            .create_bind_group("entity_textures", &layout, &entries);
        let views = (
            texture.texture_view.id(),
            glint.map(|image| image.texture_view.id()),
        );
        self.textures.insert(textures, (views, group.clone()));
        Some(group)
    }
}

const JOIN_GAP: usize = 2;

fn join_chunks(
    changed: impl Iterator<Item = usize>,
) -> impl Iterator<Item = std::ops::Range<usize>> {
    let mut changed = changed.peekable();
    std::iter::from_fn(move || {
        let first = changed.next()?;
        let mut end = first + 1;
        while let Some(next) = changed.next_if(|&next| next <= end + JOIN_GAP) {
            end = next + 1;
        }
        Some(first..end)
    })
}

#[allow(clippy::too_many_arguments, reason = "a Bevy system's parameters")]
fn prepare_entities(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
    layouts: Res<ViewLayouts>,
    mut pipelines: ResMut<EntityPipelines>,
    extracted: Res<ExtractedEntities>,
    queued: Res<QueuedLists>,
    meshes: Res<RenderAssets<RenderMesh>>,
    images: Res<RenderAssets<GpuImage>>,
    fallback: Res<FallbackImage>,
    blended_draws: Res<DrawFunctions<Transparent3d>>,
    mut blended_phases: ResMut<ViewSortedRenderPhases<Transparent3d>>,
    mut prepared: ResMut<PreparedEntities>,
) {
    let prepared = &mut *prepared;
    prepared.instances.clear();
    prepared.runs.clear();
    prepared.textures.retain(|&textures, (views, _)| {
        images_of(&images, &fallback, textures).is_some_and(|(texture, glint)| {
            *views
                == (
                    texture.texture_view.id(),
                    glint.map(|g| g.texture_view.id()),
                )
        })
    });
    let texture_layouts = pipelines.texture_layouts.clone();
    let mut building = Building {
        instances: &mut prepared.instances,
        runs: &mut prepared.runs,
        textures: &mut prepared.textures,
        images: &images,
        fallback: &fallback,
        device: &device,
        cache: &cache,
        layouts: &texture_layouts,
    };

    let draws = &extracted.draws;
    for list in [List::World, List::Glow, List::Shadow] {
        let first = building.runs.len();
        if let Some(key) = queued.0[list as usize] {
            let shadow = list == List::Shadow;
            let places = &mut prepared.places;
            places.clear();
            places.extend(draws.iter().filter_map(|draw| {
                let listed = if shadow {
                    draw.casts
                } else {
                    draw.shown && draw.view == list && draw.style.blend == Blend::None
                };
                listed.then_some(draw.place)
            }));
            let order = &mut prepared.order[list as usize];
            if order.extracted != *places {
                std::mem::swap(&mut order.extracted, places);
                order.sorted.clone_from(&order.extracted);
                order.sorted.sort_unstable();
            }
            let mut last: Option<(Style, AssetId<Mesh>, Option<CachedRenderPipelineId>)> = None;
            let mut join = false;
            for &place in &order.sorted {
                let index = place as u32 as usize;
                let draw = &draws[index];
                let pipeline = match last {
                    Some((style, mesh, pipeline)) if (style, mesh) == (draw.style, draw.mesh) => {
                        pipeline
                    }
                    _ => meshes.get(draw.mesh).and_then(|mesh| {
                        pipelines.get(&layouts, &cache, draw.style, mesh, key, shadow)
                    }),
                };
                last = Some((draw.style, draw.mesh, pipeline));
                let Some(pipeline) = pipeline else { continue };
                join |= !matches!(
                    building.add(draw, &extracted.instances[index], pipeline, join),
                    Added::Skipped
                );
            }
        }
        prepared.lists[list as usize] = first..building.runs.len();
    }

    let blended_draw = blended_draws.read().id::<DrawBlended>();
    for phase in blended_phases.values_mut() {
        let mut head: Option<&mut Transparent3d> = None;
        for item in phase.items.values_mut() {
            let PhaseItemExtraIndex::DynamicOffset(index) = item.extra_index else {
                head = None;
                continue;
            };
            if item.draw_function != blended_draw {
                head = None;
                continue;
            }
            let (draw, instance) = (&draws[index as usize], &extracted.instances[index as usize]);
            match building.add(draw, instance, item.pipeline, head.is_some()) {
                Added::Joined => {
                    if let Some(head) = &mut head {
                        head.batch_range.end += 1;
                    }
                }
                Added::Opened(run) => {
                    item.extra_index = PhaseItemExtraIndex::DynamicOffset(run);
                    head = Some(item);
                }
                Added::Skipped => {
                    item.batch_range = 0..0;
                    head = None;
                }
            }
        }
    }
    if prepared.instances.is_empty() {
        return;
    }

    let (frame, written) = prepared.frame.get_or_insert_with(|| {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("entity_frame"),
            size: FRAME_SIZE,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::bytes_of(&extracted.frame));
        (buffer, extracted.frame)
    });
    if *written != extracted.frame {
        queue.write_buffer(frame, 0, bytemuck::bytes_of(&extracted.frame));
        *written = extracted.frame;
    }

    let needed = (prepared.instances.len().div_ceil(CHUNK) * CHUNK_SIZE) as u64;
    if prepared
        .buffer
        .as_ref()
        .is_none_or(|(buffer, _)| buffer.size() < needed)
    {
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("entity_instances"),
            size: (needed / CHUNK_SIZE as u64).next_power_of_two() * CHUNK_SIZE as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(
            "entity_instances",
            &cache.get_bind_group_layout(&pipelines.instance_layout),
            &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(BufferBinding {
                        buffer: &buffer,
                        offset: 0,
                        size: NonZeroU64::new(CHUNK_SIZE as u64),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: frame.as_entire_binding(),
                },
            ],
        );
        prepared.buffer = Some((buffer, group));
        prepared.uploaded.clear();
    }
    let Some((buffer, _)) = &prepared.buffer else {
        return;
    };
    let held = |chunk: usize| prepared.uploaded.chunks(CHUNK).nth(chunk);
    let changed = prepared
        .instances
        .chunks(CHUNK)
        .enumerate()
        .filter(|&(i, chunk)| {
            held(i).map(bytemuck::cast_slice::<_, u8>) != Some(bytemuck::cast_slice(chunk))
        })
        .map(|(i, _)| i);
    for chunks in join_chunks(changed) {
        let from = chunks.start * CHUNK;
        let to = (chunks.end * CHUNK).min(prepared.instances.len());
        let bytes = bytemuck::cast_slice(&prepared.instances[from..to]);
        queue.write_buffer(buffer, (from * INSTANCE_SIZE) as u64, bytes);
    }
    std::mem::swap(&mut prepared.instances, &mut prepared.uploaded);
}

const INSTANCE_GROUP: usize = if cfg!(feature = "builtin_shaders") {
    2
} else {
    1
};

type DrawSolid = (SetView, DrawList);
type DrawBlended = (SetView, DrawRun);

type DrawParam = (
    SRes<PreparedEntities>,
    SRes<PipelineCache>,
    SRes<RenderAssets<RenderMesh>>,
    SRes<MeshAllocator>,
);

fn draw_runs<'w>(
    pass: &mut TrackedRenderPass<'w>,
    (prepared, cache, meshes, allocator): SystemParamItem<'w, '_, DrawParam>,
    runs: impl FnOnce(&'w PreparedEntities) -> &'w [Run],
) -> RenderCommandResult {
    let (prepared, cache) = (prepared.into_inner(), cache.into_inner());
    let (meshes, allocator) = (meshes.into_inner(), allocator.into_inner());
    let Some((_, instances)) = &prepared.buffer else {
        return RenderCommandResult::Skip;
    };
    for run in runs(prepared) {
        let Some(pipeline) = cache.get_render_pipeline(run.pipeline) else {
            continue;
        };
        let (Some(mesh), Some(vertices)) =
            (meshes.get(run.mesh), allocator.mesh_vertex_slice(&run.mesh))
        else {
            continue;
        };
        pass.set_render_pipeline(pipeline);
        let chunk = run.first / CHUNK as u32;
        pass.set_bind_group(INSTANCE_GROUP, instances, &[chunk * CHUNK_SIZE as u32]);
        pass.set_bind_group(INSTANCE_GROUP + 1, &run.group, &[]);
        pass.set_vertex_buffer(0, vertices.buffer.slice(..));
        let first = run.first % CHUNK as u32;
        let range = first..first + run.count;
        match &mesh.buffer_info {
            RenderMeshBufferInfo::Indexed {
                count,
                index_format,
            } => {
                let Some(indices) = allocator.mesh_index_slice(&run.mesh) else {
                    continue;
                };
                pass.set_index_buffer(indices.buffer.slice(..), *index_format);
                let start = indices.range.start;
                pass.draw_indexed(start..start + count, vertices.range.start as i32, range);
            }
            RenderMeshBufferInfo::NonIndexed => pass.draw(vertices.range, range),
        }
    }
    RenderCommandResult::Success
}

trait SolidItem: PhaseItem {
    fn list(world_view: bool) -> List;
}

impl SolidItem for AlphaMask3d {
    fn list(world_view: bool) -> List {
        if world_view { List::World } else { List::Glow }
    }
}

struct DrawList;

impl<P: SolidItem> RenderCommand<P> for DrawList {
    type Param = DrawParam;
    type ViewQuery = Has<TerrainView>;
    type ItemQuery = ();

    fn render<'w>(
        _item: &P,
        world_view: bool,
        _entity: Option<()>,
        param: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        draw_runs(pass, param, |prepared| {
            &prepared.runs[prepared.lists[P::list(world_view) as usize].clone()]
        })
    }
}

struct DrawRun;

impl RenderCommand<Transparent3d> for DrawRun {
    type Param = DrawParam;
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        item: &Transparent3d,
        _view: (),
        _entity: Option<()>,
        param: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let PhaseItemExtraIndex::DynamicOffset(run) = item.extra_index else {
            return RenderCommandResult::Skip;
        };
        draw_runs(pass, param, |prepared| {
            prepared
                .runs
                .get(run as usize)
                .map_or(&[], std::slice::from_ref)
        })
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn warm(
    world: &mut World,
    mesh: AssetId<Mesh>,
    style: Style,
    view: ViewKey,
) -> Option<Option<CachedRenderPipelineId>> {
    world.resource_scope(|world, mut pipelines: Mut<EntityPipelines>| {
        let mesh = world.resource::<RenderAssets<RenderMesh>>().get(mesh)?;
        let layouts = world.get_resource::<ViewLayouts>()?;
        Some(pipelines.get(
            layouts,
            world.resource::<PipelineCache>(),
            style,
            mesh,
            view,
            false,
        ))
    })
}

pub(crate) struct EntityDrawPlugin;

impl Plugin for EntityDrawPlugin {
    fn build(&self, app: &mut App) {
        bevy::shader::load_shader_library!(app, "entity_common.wgsl");
        super::embed_shader(app, "renderer/entity.wgsl", include_str!("entity.wgsl"));
        #[cfg(feature = "builtin_shaders")]
        embedded_asset!(app, "entity_prepass.wgsl");
        app.add_plugins(ExtractComponentPlugin::<GlowCamera>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<ExtractedEntities>()
            .init_resource::<QueuedLists>()
            .init_resource::<PreparedEntities>()
            .add_render_command::<AlphaMask3d, DrawSolid>()
            .add_render_command::<Transparent3d, DrawBlended>()
            .add_systems(ExtractSchedule, extract_entities)
            .add_systems(
                Render,
                (
                    queue_entities.in_set(RenderSystems::QueueMeshes),
                    prepare_entities.in_set(RenderSystems::PrepareResources),
                ),
            );
        #[cfg(feature = "builtin_shaders")]
        sun::build(render_app);
    }

    fn finish(&self, app: &mut App) {
        let load = |file: &str| {
            app.world()
                .resource::<AssetServer>()
                .load(super::embedded_path(&format!("renderer/{file}")))
        };
        let pipelines = EntityPipelines::new(
            load("entity.wgsl"),
            if cfg!(feature = "builtin_shaders") {
                load("entity_prepass.wgsl")
            } else {
                Handle::default()
            },
        );
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.insert_resource(pipelines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_cover_the_changed_chunks_and_split_at_long_gaps() {
        let joined = |changed: &[usize]| join_chunks(changed.iter().copied()).collect::<Vec<_>>();
        assert!(joined(&[]).is_empty());
        assert_eq!(joined(&[4]), [4..5]);
        assert_eq!(joined(&[0, 1, 4]), [0..5]);
        assert_eq!(joined(&[0, 4, 40]), [0..1, 4..5, 40..41]);
    }
}
