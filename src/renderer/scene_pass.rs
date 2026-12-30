use bevy::camera::{
    Camera, CameraOutputMode, Hdr, MainPassResolutionOverride, NormalizedRenderTarget,
    RenderTarget, Viewport,
};
use bevy::core_pipeline::core_3d::{
    AlphaMask3d, Opaque3d, Transparent3d, main_opaque_pass_3d, main_transparent_pass_3d,
};
use bevy::core_pipeline::oit::OrderIndependentTransparencySettings;
use bevy::core_pipeline::oit::resolve::OitResolvePipelineId;
use bevy::core_pipeline::oit::resolve::node::oit_resolve;
use bevy::core_pipeline::skybox::{SkyboxBindGroup, SkyboxPipelineId};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::ecs::schedule::ScheduleCleanupPolicy;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    BinnedRenderPhase, SortedRenderPhase, TrackedRenderPass, ViewBinnedRenderPhases,
    ViewSortedRenderPhases,
};
use bevy::render::render_resource::{PipelineCache, RenderPassDescriptor, StoreOp, TextureUsages};
use bevy::render::renderer::{RenderContext, ViewQuery};
use bevy::render::texture::{GpuImage, OutputColorAttachment};
use bevy::render::view::{
    ExtractedView, ViewDepthTexture, ViewTarget, ViewTargetAttachments, ViewUniformOffset,
};
use bevy::render::{Render, RenderApp, RenderSystems};

use crate::renderer::ssaa::{MenuBlur, SceneImage};

const ALWAYS: bool = cfg!(target_arch = "wasm32");

pub fn build(app: &mut App) {
    let merged = ALWAYS || crate::platform::env::flag("MC_MERGED_PASS");
    let skip_copy = ALWAYS || crate::platform::env::flag("MC_SKIP_SCENE_COPY");
    let state = |on: bool| if on { "on" } else { "off" };
    crate::log_info!(
        "render",
        "MC_MERGED_PASS {}, MC_SKIP_SCENE_COPY {}",
        state(merged),
        state(skip_copy)
    );

    if skip_copy {
        app.add_systems(
            PostUpdate,
            skip_scene_copy.after(crate::renderer::systems::skip_redundant_blits),
        );
        crate::gui::draw::sample_scene_main_texture(app);
    }

    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };

    if skip_copy {
        render_app.add_systems(
            Render,
            keep_scene_attachment
                .in_set(RenderSystems::PrepareViews)
                .after(bevy::render::view::prepare_view_attachments)
                .before(bevy::render::view::prepare_view_targets),
        );
    }

    if merged {
        for (name, removed) in [
            (
                "main_opaque_pass_3d",
                render_app.remove_systems_in_set(
                    Core3d,
                    main_opaque_pass_3d,
                    ScheduleCleanupPolicy::RemoveSystemsOnly,
                ),
            ),
            (
                "main_transparent_pass_3d",
                render_app.remove_systems_in_set(
                    Core3d,
                    main_transparent_pass_3d,
                    ScheduleCleanupPolicy::RemoveSystemsOnly,
                ),
            ),
        ] {
            let removed = removed.unwrap_or_else(|err| {
                panic!("MC_MERGED_PASS: could not remove {name} from Core3d ({err:?}); a Bevy update has likely moved it")
            });
            assert_eq!(
                removed, 1,
                "MC_MERGED_PASS: Core3d held {removed} {name} systems; a Bevy update has likely changed the main pass"
            );
        }
        render_app.add_systems(
            Core3d,
            merged_main_pass
                .in_set(Core3dSystems::MainPass)
                .before(oit_resolve),
        );
    }
}

struct OpaqueParts<'a> {
    opaque: &'a BinnedRenderPhase<Opaque3d>,
    alpha_mask: &'a BinnedRenderPhase<AlphaMask3d>,
    skybox: Option<(&'a SkyboxPipelineId, &'a SkyboxBindGroup)>,
    view_uniform_offset: &'a ViewUniformOffset,
}

#[allow(
    clippy::type_complexity,
    reason = "the two Bevy systems' view queries, joined"
)]
fn merged_main_pass(
    world: &World,
    view: ViewQuery<(
        &ExtractedCamera,
        &ExtractedView,
        &ViewTarget,
        &ViewDepthTexture,
        Option<&SkyboxPipelineId>,
        Option<&SkyboxBindGroup>,
        Option<&ViewUniformOffset>,
        Option<&MainPassResolutionOverride>,
        Has<OrderIndependentTransparencySettings>,
        Option<&OitResolvePipelineId>,
    )>,
    opaque_phases: Res<ViewBinnedRenderPhases<Opaque3d>>,
    alpha_mask_phases: Res<ViewBinnedRenderPhases<AlphaMask3d>>,
    transparent_phases: Res<ViewSortedRenderPhases<Transparent3d>>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let view_entity = view.entity();
    let (
        camera,
        extracted_view,
        target,
        depth,
        skybox_pipeline,
        skybox_bind_group,
        view_uniform_offset,
        resolution_override,
        has_oit,
        oit_resolve_pipeline_id,
    ) = view.into_inner();
    let retained = &extracted_view.retained_view_entity;

    let opaque = match (
        opaque_phases.get(retained),
        alpha_mask_phases.get(retained),
        view_uniform_offset,
    ) {
        (Some(opaque), Some(alpha_mask), Some(view_uniform_offset)) => Some(OpaqueParts {
            opaque,
            alpha_mask,
            skybox: skybox_pipeline.zip(skybox_bind_group),
            view_uniform_offset,
        }),
        _ => None,
    };
    let oit_ready = || {
        oit_resolve_pipeline_id.is_some_and(|id| pipeline_cache.get_render_pipeline(id.0).is_some())
    };
    let transparent = transparent_phases
        .get(retained)
        .filter(|phase| !phase.items.is_empty())
        .filter(|_| !has_oit || oit_ready());
    if opaque.is_none() && transparent.is_none() {
        return;
    }

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let viewport =
        Viewport::from_viewport_and_override(camera.viewport.as_ref(), resolution_override);

    if has_oit {
        if let Some(parts) = &opaque {
            let mut pass = open_pass(
                &mut ctx,
                "main_opaque_pass_3d",
                target,
                depth,
                StoreOp::Store,
            );
            let span = diagnostics.pass_span(&mut pass, "main_opaque_pass_3d");
            if let Some(viewport) = &viewport {
                pass.set_camera_viewport(viewport);
            }
            draw_opaque(&mut pass, world, view_entity, parts, &pipeline_cache);
            span.end(&mut pass);
        }
        if let Some(phase) = transparent {
            let mut pass = open_pass(
                &mut ctx,
                "main_transparent_pass_3d",
                target,
                depth,
                StoreOp::Store,
            );
            let span = diagnostics.pass_span(&mut pass, "main_transparent_pass_3d");
            if let Some(viewport) = &viewport {
                pass.set_camera_viewport(viewport);
            }
            draw_transparent(&mut pass, world, view_entity, phase);
            span.end(&mut pass);
        }
        return;
    }

    let mut pass = open_pass(&mut ctx, "main_pass_3d", target, depth, depth_store(depth));
    let span = diagnostics.pass_span(&mut pass, "main_pass_3d");
    if let Some(viewport) = &viewport {
        pass.set_camera_viewport(viewport);
    }
    if let Some(parts) = &opaque {
        draw_opaque(&mut pass, world, view_entity, parts, &pipeline_cache);
    }
    if let Some(phase) = transparent {
        draw_transparent(&mut pass, world, view_entity, phase);
    }
    span.end(&mut pass);
    drop(pass);

    #[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
    if camera.viewport.is_some() {
        ctx.command_encoder()
            .begin_render_pass(&RenderPassDescriptor {
                label: Some("reset_viewport_pass_3d"),
                color_attachments: &[Some(target.get_color_attachment())],
                ..Default::default()
            });
    }
}

fn depth_store(depth: &ViewDepthTexture) -> StoreOp {
    if depth
        .texture
        .usage()
        .intersects(TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC)
    {
        StoreOp::Store
    } else {
        StoreOp::Discard
    }
}

fn open_pass<'a>(
    ctx: &'a mut RenderContext,
    label: &'static str,
    target: &ViewTarget,
    depth: &ViewDepthTexture,
    store: StoreOp,
) -> TrackedRenderPass<'a> {
    ctx.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(target.get_color_attachment())],
        depth_stencil_attachment: Some(depth.get_attachment(store)),
        ..Default::default()
    })
}

fn draw_opaque<'w>(
    pass: &mut TrackedRenderPass<'w>,
    world: &'w World,
    view: Entity,
    parts: &OpaqueParts<'w>,
    pipeline_cache: &'w PipelineCache,
) {
    if !parts.opaque.is_empty()
        && let Err(err) = parts.opaque.render(pass, world, view)
    {
        error!("Error encountered while rendering the opaque phase {err:?}");
    }
    if !parts.alpha_mask.is_empty()
        && let Err(err) = parts.alpha_mask.render(pass, world, view)
    {
        error!("Error encountered while rendering the alpha mask phase {err:?}");
    }
    if let Some((skybox_pipeline, SkyboxBindGroup(skybox_bind_group))) = parts.skybox
        && let Some(pipeline) = pipeline_cache.get_render_pipeline(skybox_pipeline.0)
    {
        pass.set_render_pipeline(pipeline);
        pass.set_bind_group(
            0,
            &skybox_bind_group.0,
            &[parts.view_uniform_offset.offset, skybox_bind_group.1],
        );
        pass.draw(0..3, 0..1);
    }
}

fn draw_transparent<'w>(
    pass: &mut TrackedRenderPass<'w>,
    world: &'w World,
    view: Entity,
    phase: &SortedRenderPhase<Transparent3d>,
) {
    if let Err(err) = phase.render(pass, world, view) {
        error!("Error encountered while rendering the transparent phase {err:?}");
    }
}

#[allow(clippy::type_complexity, reason = "one query, flat")]
fn skip_scene_copy(
    scene: Option<Res<SceneImage>>,
    blur: Option<Res<MenuBlur>>,
    #[cfg(feature = "post_effects")] post: Option<Res<crate::renderer::post_effect::PostChain>>,
    #[cfg(feature = "benchmark_feature")] bench: Option<
        Res<crate::renderer::benchmark::BenchImage>,
    >,
    mut cameras: Query<(&mut Camera, &RenderTarget, Has<Hdr>, Option<&Tonemapping>)>,
) {
    let Some(handle) = scene.as_ref().and_then(|s| s.0.as_ref()) else {
        return;
    };
    #[cfg(feature = "benchmark_feature")]
    let benchmark = bench.is_some_and(|b| b.0.is_some());
    #[cfg(not(feature = "benchmark_feature"))]
    let benchmark = false;
    #[cfg(feature = "post_effects")]
    let post = post.is_some_and(|p| p.active());
    #[cfg(not(feature = "post_effects"))]
    let post = false;

    let on_image =
        |target: &RenderTarget| matches!(target, RenderTarget::Image(t) if t.handle == *handle);
    let post_processed = cameras.iter().any(|(camera, target, hdr, tonemapping)| {
        camera.is_active
            && on_image(target)
            && (hdr || tonemapping.is_some_and(|t| *t != Tonemapping::None))
    });
    if blur.is_some_and(|b| b.0)
        || post
        || benchmark
        || crate::renderer::terrain::pack_drawing()
        || post_processed
    {
        return;
    }
    for (mut camera, target, ..) in &mut cameras {
        if camera.is_active
            && on_image(target)
            && !matches!(camera.output_mode, CameraOutputMode::Skip)
        {
            camera.output_mode = CameraOutputMode::Skip;
        }
    }
}

fn keep_scene_attachment(
    scene: Option<Res<SceneImage>>,
    cameras: Query<&ExtractedCamera>,
    images: Res<RenderAssets<GpuImage>>,
    mut attachments: ResMut<ViewTargetAttachments>,
) {
    let Some(handle) = scene.as_ref().and_then(|s| s.0.as_ref()) else {
        return;
    };
    let Some(image) = images.get(handle) else {
        return;
    };
    for camera in &cameras {
        if let Some(target) = &camera.target
            && let NormalizedRenderTarget::Image(t) = target
            && t.handle == *handle
            && matches!(camera.output_mode, CameraOutputMode::Skip)
        {
            attachments.entry(target.clone()).or_insert_with(|| {
                OutputColorAttachment::new(image.texture_view.clone(), image.view_format())
            });
        }
    }
}
