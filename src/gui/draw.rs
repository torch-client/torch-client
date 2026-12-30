use bevy::asset::embedded_asset;
use bevy::camera::{CameraOutputMode, ClearColor, NormalizedRenderTarget};
use bevy::color::LinearRgba;
use bevy::core_pipeline::schedule::camera_driver;
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::mesh::VertexBufferLayout;
use bevy::prelude::*;
use bevy::render::camera::{ExtractedCamera, SortedCameras};
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use std::num::NonZeroU64;

use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_2d_array, uniform_buffer_sized,
};
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries,
    BlendFactor as F, BlendState, CachedRenderPipelineId, ColorTargetState, ColorWrites, Extent3d,
    FilterMode, FragmentState, IndexFormat, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, SpecializedRenderPipeline,
    SpecializedRenderPipelines, StoreOp, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewId,
    VertexAttribute, VertexFormat, VertexState, VertexStepMode,
};
use bevy::render::renderer::{
    FlushCommands, RenderContext, RenderDevice, RenderGraph, RenderGraphSystems,
};
use bevy::render::texture::{GpuImage, OutputColorAttachment};
use bevy::render::view::{ExtractedWindows, ViewTarget, ViewTargetAttachments};
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shader::{Shader, ShaderDefVal};
use bevy::window::WindowRef;

use super::pool::{GLINT_UNIFORM_SIZE, GUI_VERTEX_STRIDE, GuiPool, GuiTextures};
use crate::renderer::ssaa::{FsrUpscale, MenuBlur, SceneImage};

pub const UNIHEX_UV_BIAS: f32 = 2.0;

pub const UNIHEX_U_INSET: f32 = 0.25;
pub const UNIHEX_U_SPAN: f32 = 0.5;

pub const GLINT_UV_BIAS: f32 = 2.0;

pub const ICON_UV_BIAS: f32 = 2.0;

fn gui_vertex_layout() -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride: GUI_VERTEX_STRIDE,
        step_mode: VertexStepMode::Vertex,
        attributes: vec![
            VertexAttribute {
                format: VertexFormat::Float32x2,
                offset: 0,
                shader_location: 0,
            },
            VertexAttribute {
                format: VertexFormat::Float32x2,
                offset: 8,
                shader_location: 1,
            },
            VertexAttribute {
                format: VertexFormat::Float32x4,
                offset: 16,
                shader_location: 2,
            },
        ],
    }
}

#[derive(Resource, Default)]
pub struct GuiBindGroup {
    pub group: Option<BindGroup>,
    key: Option<Vec<TextureViewId>>,
}

#[derive(Resource, Default)]
pub struct GuiImageViews(pub std::collections::HashMap<u64, (TextureView, Sampler)>);

#[derive(Resource, Default)]
pub(crate) struct GuiImageGroups(std::collections::HashMap<u64, (TextureViewId, BindGroup)>);

#[derive(Resource, Default)]
struct SceneBlitBindGroup {
    image: Option<(TextureViewId, BindGroup)>,
    main_allowed: bool,
    main_target: Option<ViewTarget>,
    main: Vec<((TextureViewId, TextureViewId), BindGroup)>,
}

#[derive(Resource, Default)]
pub(crate) struct ScenePost(pub(crate) Option<BindGroup>);

#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct GuiPlanSystems;

pub(crate) fn sample_scene_main_texture(app: &mut App) {
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .world_mut()
            .get_resource_or_insert_with(SceneBlitBindGroup::default)
            .main_allowed = true;
    }
}

#[derive(Resource)]
pub struct GuiPipeline {
    shaders: GuiShaders,
    gui_layout: BindGroupLayoutDescriptor,
    blit_layout: BindGroupLayoutDescriptor,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuiPipelineKind {
    Gui,
    Blit,
    PostBlit,
    Vignette,
    Invert,
    InvertSquare,
    BlurDown,
    BlurUp,
    FsrUpscale,
    FsrSharpen,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct GuiPipelineKey {
    pub kind: GuiPipelineKind,
    pub format: TextureFormat,
}

fn two_texture_layout() -> BindGroupLayoutDescriptor {
    let entries = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            texture_2d(TextureSampleType::Float { filterable: true }),
            sampler(SamplerBindingType::Filtering),
            texture_2d_array(TextureSampleType::Float { filterable: true }),
            sampler(SamplerBindingType::Filtering),
            uniform_buffer_sized(false, NonZeroU64::new(GLINT_UNIFORM_SIZE)),
            #[cfg(target_arch = "wasm32")]
            texture_2d_array(TextureSampleType::Float { filterable: true }),
        ),
    );
    BindGroupLayoutDescriptor::new("gui", &entries)
}

pub(crate) fn blit_layout() -> BindGroupLayoutDescriptor {
    let entries = BindGroupLayoutEntries::sequential(
        ShaderStages::FRAGMENT,
        (
            texture_2d(TextureSampleType::Float { filterable: true }),
            sampler(SamplerBindingType::Filtering),
        ),
    );
    BindGroupLayoutDescriptor::new("gui_scene_blit", &entries)
}

impl SpecializedRenderPipeline for GuiPipeline {
    type Key = GuiPipelineKey;

    fn specialize(&self, key: Self::Key) -> RenderPipelineDescriptor {
        let glint_def = || {
            #[cfg_attr(not(target_arch = "wasm32"), allow(unused_mut))]
            let mut defs = vec![ShaderDefVal::UInt(
                "GLINT_ROTATION_BITS".into(),
                crate::items::glint::ROTATION.to_bits(),
            )];
            #[cfg(target_arch = "wasm32")]
            defs.push(ShaderDefVal::Bool("ICON_PAGES".into(), true));
            defs
        };
        let quads = |label: &'static str, fragment_entry: &'static str, blend: BlendState| {
            (
                label,
                &self.shaders.gui,
                self.gui_layout.clone(),
                "vertex",
                fragment_entry,
                vec![gui_vertex_layout()],
                Some(blend),
                glint_def(),
            )
        };
        let (label, shader, layout, vertex_entry, fragment_entry, buffers, blend, defs) =
            match key.kind {
                GuiPipelineKind::Gui => {
                    quads("gui", "fragment", BlendState::PREMULTIPLIED_ALPHA_BLENDING)
                }
                GuiPipelineKind::Vignette => quads(
                    "gui_vignette",
                    "vignette_fragment",
                    crate::renderer::blend(F::Zero, F::OneMinusSrc, F::Zero, F::One),
                ),
                GuiPipelineKind::Invert => quads(
                    "gui_invert",
                    "invert_fragment",
                    crate::renderer::blend(F::OneMinusDst, F::OneMinusSrcAlpha, F::Zero, F::One),
                ),
                GuiPipelineKind::InvertSquare => quads(
                    "gui_invert_square",
                    "invert_square_fragment",
                    crate::renderer::blend(F::Zero, F::Dst, F::Zero, F::One),
                ),
                GuiPipelineKind::Blit
                | GuiPipelineKind::PostBlit
                | GuiPipelineKind::BlurDown
                | GuiPipelineKind::BlurUp => (
                    match key.kind {
                        GuiPipelineKind::BlurDown => "gui_blur_down",
                        GuiPipelineKind::BlurUp => "gui_blur_up",
                        GuiPipelineKind::PostBlit => "gui_post_blit",
                        _ => "gui_scene_blit",
                    },
                    &self.shaders.blit,
                    self.blit_layout.clone(),
                    "blit_vertex",
                    match key.kind {
                        GuiPipelineKind::BlurDown => "blur_down_fragment",
                        GuiPipelineKind::BlurUp => "blur_up_fragment",
                        GuiPipelineKind::PostBlit => "post_blit_fragment",
                        _ => "blit_fragment",
                    },
                    Vec::new(),
                    None,
                    Vec::new(),
                ),
                GuiPipelineKind::FsrUpscale | GuiPipelineKind::FsrSharpen => {
                    let (label, entry) = match key.kind {
                        GuiPipelineKind::FsrUpscale => ("gui_fsr_upscale", "easu_fragment"),
                        _ => ("gui_fsr_sharpen", "rcas_fragment"),
                    };
                    (
                        label,
                        &self.shaders.fsr,
                        self.blit_layout.clone(),
                        "blit_vertex",
                        entry,
                        Vec::new(),
                        None,
                        Vec::new(),
                    )
                }
            };
        let vertex_shader = match key.kind {
            GuiPipelineKind::FsrUpscale | GuiPipelineKind::FsrSharpen => &self.shaders.blit,
            _ => shader,
        };
        RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout],
            vertex: VertexState {
                shader: vertex_shader.clone(),
                shader_defs: defs.clone(),
                entry_point: Some(vertex_entry.into()),
                buffers,
            },
            fragment: Some(FragmentState {
                shader: shader.clone(),
                shader_defs: defs,
                entry_point: Some(fragment_entry.into()),
                targets: vec![Some(ColorTargetState {
                    format: key.format,
                    blend,
                    write_mask: ColorWrites::ALL,
                })],
            }),
            ..default()
        }
    }
}

struct WindowPass {
    window: Entity,
    target: NormalizedRenderTarget,
    clear: LinearRgba,
    blit: Option<CachedRenderPipelineId>,
    gui: Option<CachedRenderPipelineId>,
    post: Option<CachedRenderPipelineId>,
    vignette: Option<CachedRenderPipelineId>,
    invert: Option<(CachedRenderPipelineId, CachedRenderPipelineId)>,
    blur: Option<BlurPipelines>,
    fsr: Option<FsrPipelines>,
}

#[derive(Clone, Copy)]
struct FsrPipelines {
    upscale: CachedRenderPipelineId,
    sharpen: CachedRenderPipelineId,
}

const FSR_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

#[derive(Resource, Default)]
struct FsrTarget(Option<FsrImage>);

struct FsrImage {
    size: (u32, u32),
    view: TextureView,
    group: BindGroup,
}

impl FsrTarget {
    fn ensure(
        &mut self,
        device: &RenderDevice,
        layout: &bevy::render::render_resource::BindGroupLayout,
        sampler: &Sampler,
        size: (u32, u32),
    ) {
        if self.0.as_ref().is_some_and(|image| image.size == size) {
            return;
        }
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("gui_fsr"),
            size: Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: FSR_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        let group = device.create_bind_group(
            "gui_fsr",
            layout,
            &BindGroupEntries::sequential((&view, sampler)),
        );
        self.0 = Some(FsrImage { size, view, group });
    }
}

#[derive(Clone, Copy)]
struct BlurPipelines {
    down: CachedRenderPipelineId,
    up: CachedRenderPipelineId,
    up_window: CachedRenderPipelineId,
}

const BLUR_LEVELS: usize = 3;

const BLUR_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

#[derive(Resource, Default)]
struct BlurChain {
    sampler: Option<Sampler>,
    source: Option<TextureViewId>,
    levels: Vec<TextureView>,
    down: Vec<BindGroup>,
    up: Vec<BindGroup>,
}

impl BlurChain {
    fn ensure(
        &mut self,
        device: &RenderDevice,
        layout: &bevy::render::render_resource::BindGroupLayout,
        scene: &GpuImage,
    ) {
        let id = scene.texture_view.id();
        if self.source == Some(id) {
            return;
        }
        let sampler = self
            .sampler
            .get_or_insert_with(|| {
                device.create_sampler(&SamplerDescriptor {
                    label: Some("gui_blur"),
                    mag_filter: FilterMode::Linear,
                    min_filter: FilterMode::Linear,
                    ..default()
                })
            })
            .clone();
        let size = scene.texture_descriptor.size;
        self.levels = (1..=BLUR_LEVELS as u32)
            .map(|n| {
                let texture = device.create_texture(&TextureDescriptor {
                    label: Some("gui_blur_level"),
                    size: Extent3d {
                        width: (size.width >> n).max(1),
                        height: (size.height >> n).max(1),
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: BLUR_FORMAT,
                    usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                texture.create_view(&TextureViewDescriptor::default())
            })
            .collect();
        let group = |view: &TextureView| {
            device.create_bind_group(
                "gui_blur",
                layout,
                &BindGroupEntries::sequential((view, &sampler)),
            )
        };
        self.down = std::iter::once(&scene.texture_view)
            .chain(self.levels[..BLUR_LEVELS - 1].iter())
            .map(&group)
            .collect();
        self.up = self.levels.iter().map(&group).collect();
        self.source = Some(id);
    }
}

fn full_pass(
    ctx: &mut RenderContext,
    label: &'static str,
    pipeline: &bevy::render::render_resource::RenderPipeline,
    group: &BindGroup,
    target: &TextureView,
) {
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load: LoadOp::Clear(LinearRgba::BLACK.into()),
                store: StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        ..Default::default()
    });
    pass.set_render_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

#[derive(Resource, Default)]
struct GuiPlan(Vec<WindowPass>);

fn prepare_gui_bind_group(
    device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    pipeline: Res<GuiPipeline>,
    textures: Option<Res<GuiTextures>>,
    images: Res<RenderAssets<GpuImage>>,
    pool: Res<GuiPool>,
    mut bind_group: ResMut<GuiBindGroup>,
) {
    let Some(textures) = textures else { return };
    let Some(atlas) = images.get(&textures.atlas) else {
        return;
    };
    let Some(shared) = SharedViews::get(&textures, &images) else {
        return;
    };
    let Some(glint) = &pool.glint else { return };

    let key = shared.key(atlas.texture_view.id());
    if bind_group.key.as_ref() == Some(&key) && bind_group.group.is_some() {
        return;
    }

    let layout = pipeline_cache.get_bind_group_layout(&pipeline.gui_layout);
    bind_group.group = Some(shared.group(
        &device,
        "gui",
        &layout,
        &atlas.texture_view,
        &atlas.sampler,
        glint,
    ));
    bind_group.key = Some(key);
}

struct SharedViews<'a> {
    unihex: &'a GpuImage,
    #[cfg(target_arch = "wasm32")]
    icon_pages: &'a GpuImage,
}

impl<'a> SharedViews<'a> {
    fn get(textures: &GuiTextures, images: &'a RenderAssets<GpuImage>) -> Option<Self> {
        Some(Self {
            unihex: images.get(&textures.unihex)?,
            #[cfg(target_arch = "wasm32")]
            icon_pages: images.get(&textures.icon_pages)?,
        })
    }

    fn key(&self, atlas: TextureViewId) -> Vec<TextureViewId> {
        let mut key = vec![atlas, self.unihex.texture_view.id()];
        #[cfg(target_arch = "wasm32")]
        key.push(self.icon_pages.texture_view.id());
        key
    }

    fn group(
        &self,
        device: &RenderDevice,
        label: &'static str,
        layout: &bevy::render::render_resource::BindGroupLayout,
        view: &TextureView,
        sampler: &Sampler,
        glint: &bevy::render::render_resource::Buffer,
    ) -> BindGroup {
        let entries = BindGroupEntries::sequential((
            view,
            sampler,
            &self.unihex.texture_view,
            &self.unihex.sampler,
            glint.as_entire_binding(),
            #[cfg(target_arch = "wasm32")]
            &self.icon_pages.texture_view,
        ));
        device.create_bind_group(label, layout, &entries)
    }
}

#[allow(clippy::too_many_arguments, reason = "one system, flat arguments")]
pub(crate) fn prepare_gui_image_groups(
    device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    pipeline: Res<GuiPipeline>,
    textures: Option<Res<GuiTextures>>,
    images: Res<RenderAssets<GpuImage>>,
    pool: Res<GuiPool>,
    views: Res<GuiImageViews>,
    mut groups: ResMut<GuiImageGroups>,
) {
    groups.0.retain(|key, _| views.0.contains_key(key));
    if views.0.is_empty() {
        return;
    }
    let Some(shared) = textures.as_ref().and_then(|t| SharedViews::get(t, &images)) else {
        return;
    };
    let Some(glint) = &pool.glint else { return };
    let layout = pipeline_cache.get_bind_group_layout(&pipeline.gui_layout);
    for (&key, (view, sampler)) in &views.0 {
        if groups.0.get(&key).is_some_and(|(id, _)| *id == view.id()) {
            continue;
        }
        let group = shared.group(&device, "gui_image", &layout, view, sampler, glint);
        groups.0.insert(key, (view.id(), group));
    }
}

#[derive(Resource, Default)]
struct GuiSwapchainRequests(Vec<Entity>);

#[allow(clippy::too_many_arguments, reason = "one system, flat arguments")]
fn plan_gui_passes(
    mut plan: ResMut<GuiPlan>,
    pool: Res<GuiPool>,
    windows: Res<ExtractedWindows>,
    cameras: Query<(&ExtractedCamera, Option<&ViewTarget>)>,
    scene: Option<Res<SceneImage>>,
    images: Res<RenderAssets<GpuImage>>,
    clear_color: Res<ClearColor>,
    mut attachments: ResMut<ViewTargetAttachments>,
    device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    gui_pipeline: Res<GuiPipeline>,
    mut pipelines: ResMut<SpecializedRenderPipelines<GuiPipeline>>,
    mut blit_group: ResMut<SceneBlitBindGroup>,
    (menu_blur, fsr_upscale, scene_post): (
        Option<Res<MenuBlur>>,
        Option<Res<FsrUpscale>>,
        Res<ScenePost>,
    ),
    (mut blur_chain, mut fsr_target): (ResMut<BlurChain>, ResMut<FsrTarget>),
    #[cfg(feature = "benchmark_feature")] bench: Option<
        Res<crate::renderer::benchmark::BenchImage>,
    >,
) {
    plan.0.clear();

    #[cfg(feature = "benchmark_feature")]
    let bench_image = bench.as_ref().and_then(|b| b.0.as_ref());
    #[cfg(not(feature = "benchmark_feature"))]
    let bench_image: Option<&Handle<Image>> = None;

    let scene_image = bench_image
        .or_else(|| scene.as_ref().and_then(|s| s.0.as_ref()))
        .filter(|handle| {
            cameras.iter().any(|(camera, _)| {
                matches!(&camera.target, Some(NormalizedRenderTarget::Image(t)) if t.handle == **handle)
            })
        })
        .and_then(|handle| images.get(handle));
    if let Some(image) = scene_image {
        let id = image.texture_view.id();
        if blit_group
            .image
            .as_ref()
            .is_none_or(|(cached, _)| *cached != id)
        {
            let layout = pipeline_cache.get_bind_group_layout(&gui_pipeline.blit_layout);
            let group = device.create_bind_group(
                "gui_scene_blit",
                &layout,
                &BindGroupEntries::sequential((&image.texture_view, &image.sampler)),
            );
            blit_group.image = Some((id, group));
        }
    }
    if bench_image.is_none() && scene.as_ref().is_none_or(|s| s.0.is_none()) {
        blit_group.image = None;
        blit_group.main.clear();
    }
    let blur_wanted = bench_image.is_none() && menu_blur.is_some_and(|b| b.0);
    if blur_wanted && let Some(image) = scene_image {
        let layout = pipeline_cache.get_bind_group_layout(&gui_pipeline.blit_layout);
        blur_chain.ensure(&device, &layout, image);
    }
    let fsr_wanted = bench_image.is_none() && !blur_wanted && fsr_upscale.is_some_and(|f| f.0);
    if !fsr_wanted {
        fsr_target.0 = None;
    }

    let scene_blit = &mut *blit_group;
    scene_blit.main_target = None;
    if scene_blit.main_allowed
        && bench_image.is_none()
        && !blur_wanted
        && let Some(handle) = scene.as_ref().and_then(|s| s.0.as_ref())
        && let Some(image) = scene_image
    {
        let on_image = |camera: &ExtractedCamera| matches!(&camera.target, Some(NormalizedRenderTarget::Image(t)) if t.handle == *handle);
        let all_skip = cameras
            .iter()
            .filter(|&(camera, _)| on_image(camera))
            .all(|(camera, _)| matches!(camera.output_mode, CameraOutputMode::Skip));
        let last = cameras
            .iter()
            .filter(|&(camera, _)| on_image(camera))
            .filter_map(|(camera, target)| target.map(|target| (camera.order, target)))
            .max_by_key(|(order, _)| *order)
            .map(|(_, target)| target);
        if all_skip && let Some(target) = last {
            let image_id = image.texture_view.id();
            let views = [target.main_texture_view(), target.main_texture_other_view()];
            scene_blit.main.retain(|((main, cached), _)| {
                *cached == image_id && views.iter().any(|v| v.id() == *main)
            });
            for view in views {
                if scene_blit
                    .main
                    .iter()
                    .any(|((main, _), _)| *main == view.id())
                {
                    continue;
                }
                let layout = pipeline_cache.get_bind_group_layout(&gui_pipeline.blit_layout);
                let group = device.create_bind_group(
                    "gui_scene_blit",
                    &layout,
                    &BindGroupEntries::sequential((view, &image.sampler)),
                );
                scene_blit.main.push(((view.id(), image_id), group));
            }
            scene_blit.main_target = Some(target.clone());
        }
    }

    for (&window, extracted) in windows.iter() {
        let primary = windows.primary == Some(window);
        let wants_blit = primary && scene_image.is_some();
        let has_ranges = pool
            .ranges
            .iter()
            .any(|r| r.window == window && r.index_count > 0);
        if !has_ranges && !wants_blit {
            continue;
        }
        let (Some(view), Some(view_format)) = (
            extracted.swap_chain_texture_view.as_ref(),
            extracted.swap_chain_texture_view_format,
        ) else {
            continue;
        };

        let Some(target) = WindowRef::Entity(window)
            .normalize(None)
            .map(NormalizedRenderTarget::Window)
        else {
            continue;
        };
        let format = attachments
            .entry(target.clone())
            .or_insert_with(|| OutputColorAttachment::new(view.clone(), view_format))
            .view_format;

        let mut specialize = |kind, format| {
            let id = pipelines.specialize(
                &pipeline_cache,
                &gui_pipeline,
                GuiPipelineKey { kind, format },
            );
            pipeline_cache.get_render_pipeline(id).map(|_| id)
        };
        let blit = if wants_blit {
            match specialize(GuiPipelineKind::Blit, format) {
                Some(id) => Some(id),
                None => continue,
            }
        } else {
            None
        };
        let post = (wants_blit
            && bench_image.is_none()
            && !blur_wanted
            && !fsr_wanted
            && scene_post.0.is_some())
        .then(|| specialize(GuiPipelineKind::PostBlit, format))
        .flatten();
        let gui = if !has_ranges {
            None
        } else {
            match specialize(GuiPipelineKind::Gui, format) {
                Some(id) => Some(id),
                None => continue,
            }
        };
        let vignette = pool
            .ranges
            .iter()
            .any(|r| r.window == window && r.texture == super::painter::VIGNETTE_TEXTURE)
            .then(|| specialize(GuiPipelineKind::Vignette, format))
            .flatten();
        let invert = if pool
            .ranges
            .iter()
            .any(|r| r.window == window && r.texture == super::painter::INVERT_TEXTURE)
        {
            let invert = specialize(GuiPipelineKind::Invert, format);
            let square = specialize(GuiPipelineKind::InvertSquare, format);
            invert.zip(square)
        } else {
            None
        };
        let blur = if wants_blit && blur_wanted {
            match (
                specialize(GuiPipelineKind::BlurDown, BLUR_FORMAT),
                specialize(GuiPipelineKind::BlurUp, BLUR_FORMAT),
                specialize(GuiPipelineKind::BlurUp, format),
            ) {
                (Some(down), Some(up), Some(up_window)) => Some(BlurPipelines {
                    down,
                    up,
                    up_window,
                }),
                _ => None,
            }
        } else {
            None
        };
        let fsr = if wants_blit
            && fsr_wanted
            && let Some(image) = scene_image
        {
            let layout = pipeline_cache.get_bind_group_layout(&gui_pipeline.blit_layout);
            let size = (extracted.physical_width, extracted.physical_height);
            fsr_target.ensure(&device, &layout, &image.sampler, size);
            match (
                specialize(GuiPipelineKind::FsrUpscale, FSR_FORMAT),
                specialize(GuiPipelineKind::FsrSharpen, format),
            ) {
                (Some(upscale), Some(sharpen)) => Some(FsrPipelines { upscale, sharpen }),
                _ => None,
            }
        } else {
            None
        };

        plan.0.push(WindowPass {
            window,
            target,
            clear: if primary {
                clear_color.0.to_linear()
            } else {
                LinearRgba::BLACK
            },
            blit,
            post,
            gui,
            vignette,
            invert,
            blur,
            fsr,
        });
    }
}

fn request_gui_swapchains(
    mut requested: ResMut<GuiSwapchainRequests>,
    mut windows: ResMut<ExtractedWindows>,
    pool: Res<GuiPool>,
) {
    requested.0.clear();
    let primary = windows.primary;
    for (&id, window) in windows.iter_mut() {
        let drawn = primary == Some(id)
            || pool
                .ranges
                .iter()
                .any(|r| r.window == id && r.index_count > 0);
        if drawn && !window.needs_initial_present {
            window.needs_initial_present = true;
            requested.0.push(id);
        }
    }
}

fn settle_gui_swapchains(
    requested: Res<GuiSwapchainRequests>,
    mut windows: ResMut<ExtractedWindows>,
) {
    for id in &requested.0 {
        if let Some(window) = windows.get_mut(id) {
            window.needs_initial_present = false;
        }
    }
}

fn clear_uncovered_windows(
    sorted: Res<SortedCameras>,
    windows: Res<ExtractedWindows>,
    plan: Res<GuiPlan>,
    clear: Res<ClearColor>,
    mut ctx: RenderContext,
) {
    for (id, window) in windows.iter() {
        let camera = sorted.0.iter().any(|camera| {
            matches!(&camera.target, Some(NormalizedRenderTarget::Window(w)) if w.entity() == *id)
        });
        if camera || plan.0.iter().any(|pass| pass.window == *id) {
            continue;
        }
        if !window.needs_initial_present {
            continue;
        }
        let Some(view) = &window.swap_chain_texture_view else {
            continue;
        };
        ctx.command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("no_camera_clear_pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(clear.to_linear().into()),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                ..Default::default()
            });
    }
}

fn submit_commands(
    mut flush: FlushCommands,
    plan: Res<GuiPlan>,
    windows: Res<ExtractedWindows>,
    mut sent: Local<[u32; 3]>,
) {
    if cfg!(target_os = "android") {
        let (kind, what) = if !plan.0.is_empty() {
            (0, "interface")
        } else if windows
            .values()
            .any(|w| w.needs_initial_present && w.swap_chain_texture_view.is_some())
        {
            (1, "initial present, no interface yet")
        } else {
            (2, "nothing to present")
        };
        sent[kind] = sent[kind].saturating_add(1);
        let count = sent[kind];
        if count <= 3 || (count <= 1024 && count.is_power_of_two()) {
            crate::log_info!("render", "submitting frame: {what}, number {count}");
        }
    }
    flush.flush();
}

pub(crate) fn gui_pass(world: &World, mut ctx: RenderContext) {
    let plan = world.resource::<GuiPlan>();
    if plan.0.is_empty() {
        return;
    }
    let attachments = world.resource::<ViewTargetAttachments>();
    let pipeline_cache = world.resource::<PipelineCache>();
    let pool = world.resource::<GuiPool>();
    let gui_group = world.resource::<GuiBindGroup>().group.as_ref();
    let image_groups = world.resource::<GuiImageGroups>();
    let scene_blit = world.resource::<SceneBlitBindGroup>();
    let blit_group = match &scene_blit.main_target {
        Some(target) => {
            let id = target.main_texture_view().id();
            scene_blit
                .main
                .iter()
                .find(|((main, _), _)| *main == id)
                .map(|(_, group)| group)
        }
        None => scene_blit.image.as_ref().map(|(_, group)| group),
    };
    let chain = world.resource::<BlurChain>();
    let fsr_image = world.resource::<FsrTarget>().0.as_ref();
    let scene_post = world.resource::<ScenePost>().0.as_ref();

    let recorder = ctx.diagnostic_recorder();
    let recorder = recorder.as_deref();
    for pass in &plan.0 {
        let Some(attachment) = attachments.get(&pass.target) else {
            continue;
        };

        let blur = pass.blur.and_then(|ids| {
            let get = |id| pipeline_cache.get_render_pipeline(id);
            let ready = chain.levels.len() == BLUR_LEVELS
                && chain.down.len() == BLUR_LEVELS
                && chain.up.len() == BLUR_LEVELS;
            Some((get(ids.down)?, get(ids.up)?, get(ids.up_window)?)).filter(|_| ready)
        });
        if let Some((down, up, _)) = blur {
            for i in 0..BLUR_LEVELS {
                full_pass(&mut ctx, "gui_blur", down, &chain.down[i], &chain.levels[i]);
            }
            for i in (1..BLUR_LEVELS).rev() {
                full_pass(&mut ctx, "gui_blur", up, &chain.up[i], &chain.levels[i - 1]);
            }
        }

        let fsr = pass.fsr.and_then(|ids| {
            let get = |id| pipeline_cache.get_render_pipeline(id);
            Some((
                get(ids.upscale)?,
                get(ids.sharpen)?,
                blit_group?,
                fsr_image?,
            ))
        });
        if let Some((upscale, _, scene, image)) = fsr {
            full_pass(&mut ctx, "gui_fsr_upscale", upscale, scene, &image.view);
        }

        let mut render_pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some("gui"),
            color_attachments: &[Some(attachment.get_attachment(Some(pass.clear)))],
            depth_stencil_attachment: None,
            ..Default::default()
        });
        let span = recorder.pass_span(&mut render_pass, "gui");

        if let Some((_, _, up_window)) = blur {
            render_pass.set_render_pipeline(up_window);
            render_pass.set_bind_group(0, &chain.up[0], &[]);
            render_pass.draw(0..3, 0..1);
        } else if let Some((_, sharpen, _, image)) = fsr {
            render_pass.set_render_pipeline(sharpen);
            render_pass.set_bind_group(0, &image.group, &[]);
            render_pass.draw(0..3, 0..1);
        } else if let (Some(id), Some(group)) = (pass.post, scene_post)
            && let Some(pipeline) = pipeline_cache.get_render_pipeline(id)
        {
            render_pass.set_render_pipeline(pipeline);
            render_pass.set_bind_group(0, group, &[]);
            render_pass.draw(0..3, 0..1);
        } else if let (Some(id), Some(group)) = (pass.blit, blit_group)
            && let Some(pipeline) = pipeline_cache.get_render_pipeline(id)
        {
            render_pass.set_render_pipeline(pipeline);
            render_pass.set_bind_group(0, group, &[]);
            render_pass.draw(0..3, 0..1);
        }

        if let (Some(id), Some(group), Some(vertices), Some(indices)) =
            (pass.gui, gui_group, &pool.vertices, &pool.indices)
            && let Some(pipeline) = pipeline_cache.get_render_pipeline(id)
        {
            render_pass.set_render_pipeline(pipeline);
            render_pass.set_bind_group(0, group, &[]);
            render_pass.set_vertex_buffer(0, vertices.slice(..));
            render_pass.set_index_buffer(indices.slice(..), IndexFormat::Uint32);
            let atlas = crate::gui::painter::ATLAS_TEXTURE;
            let mut bound = atlas;
            let vignette = pass
                .vignette
                .and_then(|id| pipeline_cache.get_render_pipeline(id));
            let invert = pass.invert.and_then(|(invert, square)| {
                pipeline_cache
                    .get_render_pipeline(invert)
                    .zip(pipeline_cache.get_render_pipeline(square))
            });
            for range in &pool.ranges {
                if range.window != pass.window || range.index_count == 0 {
                    continue;
                }
                if range.texture == crate::gui::painter::VIGNETTE_TEXTURE {
                    if let Some(vignette) = vignette {
                        if bound != atlas {
                            render_pass.set_bind_group(0, group, &[]);
                            bound = atlas;
                        }
                        render_pass.set_render_pipeline(vignette);
                        render_pass.draw_indexed(
                            range.first_index..range.first_index + range.index_count,
                            range.base_vertex,
                            0..1,
                        );
                        render_pass.set_render_pipeline(pipeline);
                    }
                    continue;
                }
                if range.texture == crate::gui::painter::INVERT_TEXTURE {
                    if bound != atlas {
                        render_pass.set_bind_group(0, group, &[]);
                        bound = atlas;
                    }
                    let indices = range.first_index..range.first_index + range.index_count;
                    if let Some((invert, square)) = invert {
                        render_pass.set_render_pipeline(invert);
                        render_pass.draw_indexed(indices.clone(), range.base_vertex, 0..1);
                        render_pass.set_render_pipeline(square);
                        render_pass.draw_indexed(indices.clone(), range.base_vertex, 0..1);
                        render_pass.draw_indexed(indices, range.base_vertex, 0..1);
                        render_pass.set_render_pipeline(pipeline);
                    } else {
                        render_pass.draw_indexed(indices, range.base_vertex, 0..1);
                    }
                    continue;
                }
                if range.texture != bound {
                    let next = if range.texture == atlas {
                        Some(group)
                    } else {
                        image_groups.0.get(&range.texture).map(|(_, g)| g)
                    };
                    let Some(next) = next else { continue };
                    render_pass.set_bind_group(0, next, &[]);
                    bound = range.texture;
                }
                render_pass.draw_indexed(
                    range.first_index..range.first_index + range.index_count,
                    range.base_vertex,
                    0..1,
                );
            }
        }
        span.end(&mut render_pass);
    }
}

fn present_gui_windows(plan: Res<GuiPlan>, mut windows: ResMut<ExtractedWindows>) {
    for pass in &plan.0 {
        if let Some(window) = windows.get_mut(&pass.window) {
            window.present();
        }
    }
}

#[derive(Resource, Clone)]
pub struct GuiShaders {
    pub gui: Handle<Shader>,
    pub blit: Handle<Shader>,
    pub fsr: Handle<Shader>,
}

fn init_gui_pipeline(mut commands: Commands, shaders: Res<GuiShaders>) {
    commands.insert_resource(GuiPipeline {
        shaders: shaders.clone(),
        gui_layout: two_texture_layout(),
        blit_layout: blit_layout(),
    });
}

pub fn build(app: &mut App) {
    embedded_asset!(app, "gui.wgsl");
    embedded_asset!(app, "scene_blit.wgsl");
    embedded_asset!(app, "fsr.wgsl");
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<GuiPool>()
        .init_resource::<GuiBindGroup>()
        .init_resource::<GuiImageViews>()
        .init_resource::<GuiImageGroups>()
        .init_resource::<SceneBlitBindGroup>()
        .init_resource::<ScenePost>()
        .init_resource::<BlurChain>()
        .init_resource::<FsrTarget>()
        .init_resource::<GuiPlan>()
        .init_resource::<GuiSwapchainRequests>()
        .init_resource::<SpecializedRenderPipelines<GuiPipeline>>()
        .add_systems(RenderStartup, init_gui_pipeline)
        .add_systems(bevy::render::ExtractSchedule, crate::gui::pool::extract_gui)
        .add_systems(
            Render,
            (
                request_gui_swapchains
                    .in_set(RenderSystems::PrepareViews)
                    .before(bevy::render::view::prepare_windows),
                settle_gui_swapchains
                    .in_set(RenderSystems::PrepareViews)
                    .after(bevy::render::view::prepare_windows),
                plan_gui_passes
                    .in_set(RenderSystems::PrepareViews)
                    .in_set(GuiPlanSystems)
                    .after(bevy::render::view::prepare_view_targets),
                prepare_gui_bind_group.in_set(RenderSystems::PrepareBindGroups),
                prepare_gui_image_groups.in_set(RenderSystems::PrepareBindGroups),
                crate::gui::map_view::bind_map_images
                    .in_set(RenderSystems::PrepareBindGroups)
                    .before(prepare_gui_image_groups),
                present_gui_windows
                    .in_set(RenderSystems::Render)
                    .after(bevy::render::renderer::render_system),
            ),
        );

    render_app.add_systems(
        RenderGraph,
        (clear_uncovered_windows, gui_pass)
            .chain()
            .in_set(RenderGraphSystems::Render)
            .after(camera_driver),
    );
}

pub fn finish(app: &mut App) {
    let server = app.world().resource::<AssetServer>();
    let shaders = GuiShaders {
        gui: server.load(crate::renderer::embedded_path("gui/gui.wgsl")),
        blit: server.load(crate::renderer::embedded_path("gui/scene_blit.wgsl")),
        fsr: server.load(crate::renderer::embedded_path("gui/fsr.wgsl")),
    };
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app.insert_resource(shaders);

    let removed = render_app
        .remove_systems_in_set(
            RenderGraph,
            RenderGraphSystems::Submit,
            ScheduleCleanupPolicy::RemoveSystemsOnly,
        )
        .expect("CorePipelinePlugin fills the Submit set before finish");
    assert_eq!(
        removed, 2,
        "RenderGraphSystems::Submit no longer holds what gui::draw replaces"
    );
    render_app.add_systems(
        RenderGraph,
        submit_commands.in_set(RenderGraphSystems::Submit),
    );
}
