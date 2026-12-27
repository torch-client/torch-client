use std::collections::HashMap;

use bevy::asset::AssetId;
use bevy::camera::NormalizedRenderTarget;
use bevy::color::LinearRgba;
use bevy::core_pipeline::schedule::camera_driver;
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntries, BindGroupEntry, BindGroupLayoutDescriptor, BindGroupLayoutEntry,
    BindingResource, BindingType, Buffer, BufferBindingType, BufferDescriptor,
    BufferInitDescriptor, BufferUsages, CachedRenderPipelineId, ColorTargetState, ColorWrites,
    Extent3d, FilterMode, FragmentState, LoadOp, Operations, PipelineCache,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler,
    SamplerBindingType, SamplerDescriptor, ShaderStages, StoreOp, TextureDescriptor,
    TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    TextureViewDescriptor, TextureViewDimension, TextureViewId, VertexState,
};
use bevy::render::renderer::{
    RenderAdapter, RenderContext, RenderDevice, RenderGraph, RenderGraphSystems, RenderQueue,
    ViewQuery,
};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedWindows, ViewDepthTexture};
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::shader::Shader;

use super::plan::{self, Load, Slot, Step};
use super::{Effect, Kind, PostChain, PostGlobals, Program};
use crate::gui::draw::{GuiPlanSystems, GuiShaders, ScenePost, blit_layout, gui_pass};
use crate::renderer::ssaa::{FsrUpscale, MenuBlur, SceneImage};
use crate::renderer::systems::WORLD_NEAR;
use crate::renderer::terrain_pool::TerrainView;

const FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;
const SCENE_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

const GLOBALS_SIZE: usize = 48;
const GLINT_ALPHA: f32 = 0.75;
const MENU_BLUR_RADIUS: i32 = 5;

struct Shared {
    nearest: Sampler,
    linear: Sampler,
    globals: Buffer,
    encode: CachedRenderPipelineId,
    decode: CachedRenderPipelineId,
}

struct DepthCopy {
    format: TextureFormat,
    pipeline: CachedRenderPipelineId,
    curve: Buffer,
}

enum BuiltStep {
    Clear {
        target: usize,
        color: [f32; 4],
    },
    Draw {
        pipeline: CachedRenderPipelineId,
        group: BindGroup,
        target: usize,
        load: Load,
    },
}

struct Built {
    serial: u32,
    scene: TextureViewId,
    window: (u32, u32),
    size: (u32, u32),
    views: Vec<TextureView>,
    depth: Option<TextureView>,
    persistent: Vec<(usize, [f32; 4])>,
    encode: BindGroup,
    steps: Vec<BuiltStep>,
    result: BindGroup,
    reads_globals: bool,
    ran: bool,
}

#[derive(Resource, Default)]
struct PostRun {
    shared: Option<Shared>,
    depth: Option<DepthCopy>,
    pipelines: Pipelines,
    built: Option<Built>,
    refused: Option<(u32, (u32, u32))>,
    frame: Option<Frame>,
}

struct Frame {
    clear_persistent: bool,
    write_back: Option<TextureView>,
}

pub(super) fn build(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<PostRun>()
        .add_systems(
            Render,
            prepare_post
                .in_set(RenderSystems::PrepareViews)
                .before(GuiPlanSystems),
        )
        .add_systems(
            Core3d,
            copy_depth
                .after(Core3dSystems::MainPass)
                .before(Core3dSystems::EarlyPostProcess),
        )
        .add_systems(
            RenderGraph,
            post_pass
                .in_set(RenderGraphSystems::Render)
                .after(camera_driver)
                .before(gui_pass),
        );
}

#[allow(clippy::too_many_arguments, reason = "one system, flat arguments")]
fn prepare_post(
    mut run: ResMut<PostRun>,
    mut shown: ResMut<ScenePost>,
    chain: Option<Res<PostChain>>,
    globals: Option<Res<PostGlobals>>,
    scene: Option<Res<SceneImage>>,
    (menu_blur, fsr): (Option<Res<MenuBlur>>, Option<Res<FsrUpscale>>),
    cameras: Query<&ExtractedCamera>,
    windows: Res<ExtractedWindows>,
    images: Res<RenderAssets<GpuImage>>,
    shaders: Res<GuiShaders>,
    (device, adapter): (Res<RenderDevice>, Res<RenderAdapter>),
    queue: Res<RenderQueue>,
    cache: Res<PipelineCache>,
) {
    let run = &mut *run;
    run.frame = None;
    if shown.0.is_some() {
        shown.0 = None;
    }
    let Some(chain) = chain.filter(|c| c.active()) else {
        run.built = None;
        return;
    };
    if menu_blur.is_some_and(|b| b.0) {
        return;
    }
    let Some(handle) = scene.as_ref().and_then(|s| s.0.as_ref()) else {
        return;
    };
    let drawn = cameras.iter().any(
        |camera| matches!(&camera.target, Some(NormalizedRenderTarget::Image(t)) if t.handle == *handle),
    );
    let Some(scene) = images.get(handle).filter(|_| drawn) else {
        return;
    };
    let Some(window) = windows.primary.and_then(|id| windows.get(&id)) else {
        return;
    };
    let window = (window.physical_width.max(1), window.physical_height.max(1));

    let shared = run
        .shared
        .get_or_insert_with(|| shared(&device, &cache, &shaders));
    let current = run.built.as_ref().is_some_and(|b| {
        b.serial == chain.serial && b.scene == scene.texture_view.id() && b.window == window
    });
    if !current {
        run.built = None;
        let from = scene.texture_descriptor.size;
        let size = (from.width.min(window.0), from.height.min(window.1));
        if run.refused == Some((chain.serial, size)) {
            return;
        }
        let max_side = device.limits().max_texture_dimension_2d;
        let plan = match plan::plan(chain.effects.iter().map(|e| &**e), size, max_side) {
            Ok(plan) => plan,
            Err(e) => {
                crate::log_warn!("render", "post effects are not drawn: {e}");
                run.refused = Some((chain.serial, size));
                return;
            }
        };
        if chain.reads_depth() && run.depth.is_none() {
            run.depth = DepthCopy::new(&device, &adapter, &cache, &shaders);
            if run.depth.is_none() {
                crate::log_warn!(
                    "render",
                    "post effects are not drawn: this GPU has no format to read depth in"
                );
                run.refused = Some((chain.serial, size));
                return;
            }
        }
        let depth_format = run
            .depth
            .as_ref()
            .filter(|_| chain.reads_depth())
            .map(|d| d.format);
        let maker = Maker {
            device: &device,
            cache: &cache,
            images: &images,
            shared,
        };
        let Some(built) = maker.build(
            &chain,
            plan,
            scene,
            window,
            size,
            depth_format,
            &mut run.pipelines,
        ) else {
            return;
        };
        run.built = Some(built);
    }
    let Some(built) = &mut run.built else { return };

    let write_back = fsr.is_some_and(|f| f.0);
    let ready = |id: CachedRenderPipelineId| cache.get_render_pipeline(id).is_some();
    let depth = run.depth.as_ref().filter(|_| built.depth.is_some());
    let all = ready(shared.encode)
        && depth.is_none_or(|d| ready(d.pipeline))
        && (!write_back || ready(shared.decode))
        && built.steps.iter().all(|step| match step {
            BuiltStep::Clear { .. } => true,
            BuiltStep::Draw { pipeline, .. } => ready(*pipeline),
        });
    if !all {
        return;
    }
    if let Some(globals) = globals {
        if built.reads_globals {
            queue.write_buffer(&shared.globals, 0, &globals_bytes(&globals, built.size));
        }
        if let Some(depth) = depth {
            let curve = depth_curve(globals.depth_far);
            let mut bytes = [0; 16];
            bytes[..4].copy_from_slice(&curve[0].to_le_bytes());
            bytes[4..8].copy_from_slice(&curve[1].to_le_bytes());
            queue.write_buffer(&depth.curve, 0, &bytes);
        }
    }
    run.frame = Some(Frame {
        clear_persistent: !std::mem::replace(&mut built.ran, true),
        write_back: write_back.then(|| scene.texture_view.clone()),
    });
    if !write_back {
        shown.0 = Some(built.result.clone());
    }
}

fn shared(device: &RenderDevice, cache: &PipelineCache, shaders: &GuiShaders) -> Shared {
    let sampler = |label, filter| {
        device.create_sampler(&SamplerDescriptor {
            label: Some(label),
            mag_filter: filter,
            min_filter: filter,
            ..default()
        })
    };
    let convert = |label: &'static str, entry: &'static str, format| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![blit_layout()],
            vertex: VertexState {
                shader: shaders.blit.clone(),
                entry_point: Some("blit_vertex".into()),
                ..default()
            },
            fragment: Some(FragmentState {
                shader: shaders.blit.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(opaque(format))],
                ..default()
            }),
            ..default()
        })
    };
    Shared {
        nearest: sampler("post_nearest", FilterMode::Nearest),
        linear: sampler("post_linear", FilterMode::Linear),
        globals: device.create_buffer(&BufferDescriptor {
            label: Some("post_globals"),
            size: GLOBALS_SIZE as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        }),
        encode: convert("post_encode", "post_encode_fragment", FORMAT),
        decode: convert("post_decode", "post_blit_fragment", SCENE_FORMAT),
    }
}

fn depth_curve(far: f32) -> [f32; 2] {
    let range = far - WORLD_NEAR;
    [far / range, -WORLD_NEAR / range]
}

impl DepthCopy {
    fn new(
        device: &RenderDevice,
        adapter: &RenderAdapter,
        cache: &PipelineCache,
        shaders: &GuiShaders,
    ) -> Option<DepthCopy> {
        let filters = device
            .features()
            .contains(wgpu::Features::FLOAT32_FILTERABLE);
        let format = [
            (TextureFormat::R32Float, filters),
            (TextureFormat::R16Float, true),
        ]
        .into_iter()
        .filter(|(_, filters)| *filters)
        .map(|(format, _)| format)
        .find(|format| {
            let features = adapter.get_texture_format_features(*format);
            features
                .allowed_usages
                .contains(TextureUsages::RENDER_ATTACHMENT)
        })?;
        let pipeline = cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("post_depth".into()),
            layout: vec![depth_layout()],
            vertex: VertexState {
                shader: shaders.blit.clone(),
                entry_point: Some("blit_vertex".into()),
                ..default()
            },
            fragment: Some(FragmentState {
                shader: shaders.blit.clone(),
                entry_point: Some("post_depth_fragment".into()),
                targets: vec![Some(opaque(format))],
                ..default()
            }),
            ..default()
        });
        let curve = device.create_buffer(&BufferDescriptor {
            label: Some("post_depth_curve"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Some(DepthCopy {
            format,
            pipeline,
            curve,
        })
    }
}

fn depth_layout() -> BindGroupLayoutDescriptor {
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    BindGroupLayoutDescriptor::new(
        "post_depth",
        &[
            entry(
                0,
                BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: false },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            entry(
                2,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
        ],
    )
}

fn opaque(format: TextureFormat) -> ColorTargetState {
    ColorTargetState {
        format,
        blend: None,
        write_mask: ColorWrites::ALL,
    }
}

fn globals_bytes(globals: &PostGlobals, size: (u32, u32)) -> [u8; GLOBALS_SIZE] {
    let block = globals.camera_block;
    let offset = globals.camera_offset;
    let words = [
        block.x.to_le_bytes(),
        block.y.to_le_bytes(),
        block.z.to_le_bytes(),
        GLINT_ALPHA.to_le_bytes(),
        offset.x.to_le_bytes(),
        offset.y.to_le_bytes(),
        offset.z.to_le_bytes(),
        globals.game_time.to_le_bytes(),
        (size.0 as f32).to_le_bytes(),
        (size.1 as f32).to_le_bytes(),
        MENU_BLUR_RADIUS.to_le_bytes(),
        0i32.to_le_bytes(),
    ];
    let mut out = [0; GLOBALS_SIZE];
    for (slot, word) in out.chunks_exact_mut(4).zip(words) {
        slot.copy_from_slice(&word);
    }
    out
}

type Pipelines = HashMap<
    (AssetId<Shader>, AssetId<Shader>),
    (BindGroupLayoutDescriptor, CachedRenderPipelineId),
>;

struct Maker<'a> {
    device: &'a RenderDevice,
    cache: &'a PipelineCache,
    images: &'a RenderAssets<GpuImage>,
    shared: &'a Shared,
}

impl Maker<'_> {
    #[allow(clippy::too_many_arguments, reason = "one call, flat arguments")]
    fn build(
        &self,
        chain: &PostChain,
        plan: plan::Plan,
        scene: &GpuImage,
        window: (u32, u32),
        size: (u32, u32),
        depth: Option<TextureFormat>,
        pipelines: &mut Pipelines,
    ) -> Option<Built> {
        let mut images = Vec::with_capacity(chain.effects.len());
        for effect in &chain.effects {
            images.push(
                effect
                    .images
                    .iter()
                    .map(|i| self.images.get(i))
                    .collect::<Option<Vec<_>>>()?,
            );
        }
        let views: Vec<TextureView> = plan
            .textures
            .iter()
            .map(|t| self.texture(t.size, FORMAT))
            .collect();
        let depth = depth.map(|format| self.texture(size, format));
        let persistent = plan
            .textures
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.persistent.map(|color| (i, color)))
            .collect();

        let mut reads_globals = false;
        let steps =
            plan.steps
                .iter()
                .map(|step| match step {
                    Step::Clear { texture, color } => BuiltStep::Clear {
                        target: *texture,
                        color: *color,
                    },
                    Step::Draw {
                        effect,
                        pass,
                        inputs,
                        output,
                        load,
                    } => {
                        let bound: Vec<(&TextureView, (u32, u32))> = inputs
                            .iter()
                            .map(|slot| match slot {
                                Slot::Target(t) => (&views[*t], plan.textures[*t].size),
                                Slot::Depth => (depth.as_ref().unwrap_or(&views[0]), size),
                                Slot::Image(i) => {
                                    let image = images[*effect][*i];
                                    let size = image.texture_descriptor.size;
                                    (&image.texture_view, (size.width, size.height))
                                }
                            })
                            .collect();
                        let effect = &chain.effects[*effect];
                        let program = &effect.programs[effect.pass_programs[*pass]];
                        reads_globals |= program.bindings.iter().any(
                            |b| matches!(&b.kind, Kind::Block { name, .. } if name == "Globals"),
                        );
                        let (layout, pipeline) = pipelines
                            .entry((program.vertex.id(), program.fragment.id()))
                            .or_insert_with(|| self.pipeline(program));
                        let group = self.group(
                            effect,
                            *pass,
                            program,
                            layout,
                            &bound,
                            plan.textures[*output].size,
                        );
                        BuiltStep::Draw {
                            pipeline: *pipeline,
                            group,
                            target: *output,
                            load: *load,
                        }
                    }
                })
                .collect();

        let blit = self.cache.get_bind_group_layout(&blit_layout());
        let convert = |view: &TextureView| {
            self.device.create_bind_group(
                "post_convert",
                &blit,
                &BindGroupEntries::sequential((view, &scene.sampler)),
            )
        };
        Some(Built {
            serial: chain.serial,
            scene: scene.texture_view.id(),
            window,
            size,
            persistent,
            encode: convert(&scene.texture_view),
            result: convert(&views[plan.result]),
            views,
            depth,
            steps,
            reads_globals,
            ran: false,
        })
    }

    fn texture(&self, size: (u32, u32), format: TextureFormat) -> TextureView {
        self.device
            .create_texture(&TextureDescriptor {
                label: Some("post_target"),
                size: Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&TextureViewDescriptor::default())
    }

    fn pipeline(&self, program: &Program) -> (BindGroupLayoutDescriptor, CachedRenderPipelineId) {
        let entries: Vec<BindGroupLayoutEntry> = program
            .bindings
            .iter()
            .map(|b| BindGroupLayoutEntry {
                binding: b.binding,
                visibility: b.stages,
                ty: match b.kind {
                    Kind::Texture(_) => BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    Kind::Sampler(_) => BindingType::Sampler(SamplerBindingType::Filtering),
                    Kind::Block { .. } => BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                },
                count: None,
            })
            .collect();
        let layout = BindGroupLayoutDescriptor::new("post_pass", &entries);
        let pipeline = self.cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some("post_pass".into()),
            layout: vec![layout.clone()],
            vertex: VertexState {
                shader: program.vertex.clone(),
                entry_point: Some("main".into()),
                ..default()
            },
            fragment: Some(FragmentState {
                shader: program.fragment.clone(),
                entry_point: Some("main".into()),
                targets: vec![Some(opaque(FORMAT))],
                ..default()
            }),
            ..default()
        });
        (layout, pipeline)
    }

    fn group(
        &self,
        effect: &Effect,
        pass: usize,
        program: &Program,
        layout: &BindGroupLayoutDescriptor,
        inputs: &[(&TextureView, (u32, u32))],
        output: (u32, u32),
    ) -> BindGroup {
        let pass = &effect.config.passes[pass];
        let input = |name: &str| {
            pass.inputs
                .iter()
                .position(|i| i.sampler == name)
                .unwrap_or(0)
        };
        let sizes = || {
            std::iter::once(output)
                .chain(inputs.iter().map(|(_, size)| *size))
                .flat_map(|(w, h)| [w as f32, h as f32])
                .flat_map(f32::to_le_bytes)
                .collect::<Vec<u8>>()
        };
        let buffers: Vec<Option<Buffer>> = program
            .bindings
            .iter()
            .map(|b| {
                let Kind::Block { name, size } = &b.kind else {
                    return None;
                };
                let mut bytes = match pass.uniforms.iter().find(|(n, _)| n == name) {
                    Some((_, bytes)) => bytes.clone(),
                    None if name == "Globals" => return None,
                    None => sizes(),
                };
                bytes.resize(bytes.len().max(*size as usize).next_multiple_of(16), 0);
                Some(self.device.create_buffer_with_data(&BufferInitDescriptor {
                    label: Some("post_uniforms"),
                    contents: &bytes,
                    usage: BufferUsages::UNIFORM,
                }))
            })
            .collect();
        let entries: Vec<BindGroupEntry> = program
            .bindings
            .iter()
            .zip(&buffers)
            .map(|(b, buffer)| BindGroupEntry {
                binding: b.binding,
                resource: match &b.kind {
                    Kind::Texture(name) => BindingResource::TextureView(inputs[input(name)].0),
                    Kind::Sampler(name) => {
                        BindingResource::Sampler(match pass.inputs[input(name)].bilinear {
                            true => &self.shared.linear,
                            false => &self.shared.nearest,
                        })
                    }
                    Kind::Block { .. } => buffer
                        .as_ref()
                        .unwrap_or(&self.shared.globals)
                        .as_entire_binding(),
                },
            })
            .collect();
        self.device.create_bind_group(
            "post_pass",
            &self.cache.get_bind_group_layout(layout),
            &entries,
        )
    }
}

fn copy_depth(
    view: ViewQuery<(Option<&ViewDepthTexture>, Has<TerrainView>)>,
    run: Res<PostRun>,
    cache: Res<PipelineCache>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (Some(depth), true) = view.into_inner() else {
        return;
    };
    let (Some(_), Some(built), Some(copy)) = (&run.frame, &run.built, &run.depth) else {
        return;
    };
    let Some(target) = &built.depth else { return };
    if !depth
        .texture
        .usage()
        .contains(TextureUsages::TEXTURE_BINDING)
    {
        return;
    }
    let group = device.create_bind_group(
        "post_depth",
        &cache.get_bind_group_layout(&depth_layout()),
        &[
            BindGroupEntry {
                binding: 0,
                resource: BindingResource::TextureView(depth.view()),
            },
            BindGroupEntry {
                binding: 2,
                resource: copy.curve.as_entire_binding(),
            },
        ],
    );
    draw(
        &mut ctx,
        &cache,
        target,
        BLACK,
        Some((copy.pipeline, &group)),
    );
}

const BLACK: Load = Load::Clear([0.0; 4]);

fn draw(
    ctx: &mut RenderContext,
    cache: &PipelineCache,
    target: &TextureView,
    load: Load,
    what: Option<(CachedRenderPipelineId, &BindGroup)>,
) {
    let recorder = ctx.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let load = match load {
        Load::Clear([r, g, b, a]) => LoadOp::Clear(LinearRgba::new(r, g, b, a).into()),
        Load::Keep => LoadOp::Load,
    };
    let mut pass = ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some("post_effect"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        })],
        ..default()
    });
    let span = recorder.pass_span(&mut pass, "post_effect");
    if let Some((id, group)) = what
        && let Some(pipeline) = cache.get_render_pipeline(id)
    {
        pass.set_render_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
    }
    span.end(&mut pass);
}

fn post_pass(run: Res<PostRun>, cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (Some(frame), Some(built), Some(shared)) = (&run.frame, &run.built, &run.shared) else {
        return;
    };
    let mut draw =
        |target: &TextureView, load: Load, what: Option<(CachedRenderPipelineId, &BindGroup)>| {
            draw(&mut ctx, &cache, target, load, what);
        };

    if frame.clear_persistent {
        for (target, color) in &built.persistent {
            draw(&built.views[*target], Load::Clear(*color), None);
        }
    }
    draw(&built.views[0], BLACK, Some((shared.encode, &built.encode)));
    for step in &built.steps {
        match step {
            BuiltStep::Clear { target, color } => {
                draw(&built.views[*target], Load::Clear(*color), None)
            }
            BuiltStep::Draw {
                pipeline,
                group,
                target,
                load,
            } => {
                draw(&built.views[*target], *load, Some((*pipeline, group)));
            }
        }
    }
    if let Some(scene) = &frame.write_back {
        draw(scene, BLACK, Some((shared.decode, &built.result)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_gets_vanillas_far_plane() {
        let far = 2048.0;
        let [scale, offset] = depth_curve(far);
        for w in [WORLD_NEAR, 1.0, 40.0, 700.0, far] {
            let vanilla = WORLD_NEAR * (far - w) / (w * (far - WORLD_NEAR));
            assert!(
                (WORLD_NEAR / w * scale + offset - vanilla).abs() < 1e-6,
                "{w}"
            );
        }
        assert!(offset < 0.0, "the sky's 0 clamps to 0");
    }
}
