use std::sync::atomic::Ordering;

use bevy::prelude::*;
use bevy::render::render_resource::{LoadOp, RenderPassDescriptor, StoreOp};
use bevy::render::renderer::RenderContext;
use bevy::render::view::{ExtractedView, ViewTarget};

use super::super::compile::Segment;
use super::super::entities::{EntityFrame, EntityPasses};
use super::super::node::record::{
    SegmentOps, SegmentTargets, color_attachment, copy_depth, depth_attachment_ops, draw_pools,
    entity_segment_with, segment_records,
};
use super::bind::Bindables;
use super::node::{DRAWING, atlas_and_lightmap, clear_targets, note, sampled_targets, screen_pass};
use super::render::{Pipelines, Ready};
use super::shadow::{ShadowFrame, record_shadow};
use super::walk::{Step, Walk, steps};
use crate::renderer::terrain_pool::TerrainTier;
use crate::renderer::terrain_pool::cull::{
    CullBuffers, DirectLists, TerrainViews, pack_shadow_view,
};
use crate::renderer::terrain_pool::draw::{StreamSources, TerrainBindGroup, draw_region};
use crate::renderer::terrain_pool::pools::TerrainPools;
use crate::shaderpack::native::api::{GLOBALS_GROUP, Group, TERRAIN_GROUP};
use crate::shaderpack::native::build::Built;

const FAR: f32 = 0.0;

pub(super) fn world_frame(
    world: &World,
    view: &ExtractedView,
    view_target: &ViewTarget,
    ready: Ready<'_>,
    render_context: &mut RenderContext,
) {
    #[cfg(feature = "click_gui")]
    let esp = ready.esp.filter(|_| super::esp::any(world));
    #[cfg(feature = "click_gui")]
    let esp_draws = esp.is_some();
    #[cfg(not(feature = "click_gui"))]
    let esp_draws = false;
    let Ready {
        install,
        pipelines,
        last,
        sized,
        ..
    } = ready;
    let (Some(geometry), Some(world_sized)) = (install.geometry.as_ref(), sized.world.as_ref())
    else {
        return;
    };
    let Some(plans) = world_sized.plans.as_ref() else {
        return;
    };
    let start = sized.front.load(Ordering::Relaxed);
    let Some(which) = plans.find(start) else {
        note("the targets are in a state no plan starts from");
        return;
    };
    let (plan, entity_passes) = (&plans.plans[which], &plans.entity_passes[which]);
    let Some(terrain_group) = world.resource::<TerrainBindGroup>().group.as_ref() else {
        note("the terrain's bind group has not been made");
        return;
    };
    let Some((atlas, lightmap)) = atlas_and_lightmap(world) else {
        note("the atlas or the lightmap is not uploaded");
        return;
    };
    note(DRAWING);
    let built = &install.installed.built;
    let sources = StreamSources {
        tier: world.resource::<TerrainTier>(),
        pools: world.resource::<TerrainPools>(),
        cull: world.resource::<CullBuffers>(),
        views: world.resource::<TerrainViews>(),
        lists: world.resource::<DirectLists>(),
    };
    let depth = &world_sized.depth;
    let mut walk = Walk::new(start);

    let owed = clear_targets(render_context, install, sized, &mut walk);
    let open = |t: u8| owed.open(built, usize::from(t), LoadOp::Load);
    let group_reads = || {
        built
            .geometry
            .iter()
            .flat_map(|group| sampled_targets(&group.bindings))
    };
    let end = (!install.depth_sampled).then(|| {
        if esp_draws {
            DepthEnd::Esp
        } else {
            depth_end(built, pipelines, &geometry.entity_frame, entity_passes)
        }
    });
    let ops = |segment: Segment| SegmentOps {
        open: Some(&open),
        discard_depth: end == Some(DepthEnd::Segment(segment)),
    };

    let segment = |render_context: &mut RenderContext, segment: Segment| {
        entity_segment_with(
            render_context,
            world,
            &geometry.entity_frame,
            entity_passes,
            segment,
            &depth.view,
            None,
            ops(segment),
        );
    };
    let clear_depth = |render_context: &mut RenderContext, store: StoreOp| {
        drop(
            render_context.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some(gpu_label!("native depth clear")),
                color_attachments: &[],
                depth_stencil_attachment: Some(depth_attachment_ops(
                    &depth.view,
                    LoadOp::Clear(FAR),
                    store,
                )),
                ..Default::default()
            }),
        );
    };
    let draw_group = |render_context: &mut RenderContext, index: usize, first: bool, ends: bool| {
        if geometry.reads_depth[index]
            && let Some(copy) = &world_sized.depth_copy
        {
            copy_depth(render_context, depth, copy);
        }
        let group = &plan.groups[index];
        let terrain = &pipelines.groups[index].terrain;
        if first && terrain.is_empty() {
            clear_depth(
                render_context,
                if ends {
                    StoreOp::Discard
                } else {
                    StoreOp::Store
                },
            );
        }
        for (at, (stream, pipeline)) in terrain.iter().enumerate() {
            let load = if first && at == 0 {
                LoadOp::Clear(FAR)
            } else {
                LoadOp::Load
            };
            let store = if ends && at + 1 == terrain.len() {
                StoreOp::Discard
            } else {
                StoreOp::Store
            };
            let attachments: Vec<_> = group
                .attachments
                .iter()
                .map(|a| color_attachment(&a.view, open(a.target)))
                .collect();
            let mut encoder = render_context.begin_tracked_render_pass(RenderPassDescriptor {
                label: Some(gpu_label!("native geometry")),
                color_attachments: &attachments,
                depth_stencil_attachment: Some(depth_attachment_ops(&depth.view, load, store)),
                ..Default::default()
            });
            encoder.set_render_pipeline(pipeline);
            encoder.set_bind_group(GLOBALS_GROUP as usize, &group.bind_group, &[]);
            encoder.set_bind_group(TERRAIN_GROUP as usize, terrain_group, &[]);
            draw_pools(&mut encoder, &sources, |encoder, pool| {
                let _ = draw_region(encoder, &sources, view.retained_view_entity, pool, *stream);
            });
            #[cfg(feature = "render_lod")]
            if at + 1 == terrain.len()
                && let Some(pipeline) = &pipelines.groups[index].distant
            {
                super::distant::draw(&mut encoder, world, pipeline, &group.bind_group);
            }
        }
    };

    for step in steps(built) {
        match step {
            Step::Pass(index) => {
                let bindables = Bindables {
                    install,
                    targets: &sized.targets,
                    walk,
                    scene_color: None,
                    scene_depth: Some(&depth.view),
                    atlas: Some(atlas),
                    lightmap: Some(lightmap),
                };
                let output = view_target.main_texture_view();
                screen_pass(
                    world,
                    render_context,
                    install,
                    pipelines,
                    sized,
                    &bindables,
                    &mut walk,
                    &owed,
                    index,
                    last,
                    output,
                );
            }
            Step::Shadow => {
                if let Some(shadow) = &built.shadow {
                    owed.settle(
                        render_context,
                        built,
                        sized,
                        sampled_targets(&shadow.bindings),
                    );
                }
                if let (Some(pass), Some(shadow_pipelines), Some(globals)) =
                    (&install.shadow.pass, &pipelines.shadow, &plan.shadow)
                    && pass.draws()
                {
                    let frame = ShadowFrame {
                        world,
                        globals,
                        terrain_group,
                        sources: &sources,
                        key: pack_shadow_view(view.retained_view_entity),
                        entity_frame: &geometry.entity_frame,
                        entity_passes,
                    };
                    record_shadow(render_context, pass, shadow_pipelines, &frame);
                }
            }
            Step::Opaque(group) => {
                owed.settle(render_context, built, sized, group_reads());
                let ends = end == Some(DepthEnd::Opaque);
                segment(render_context, Segment::Sky);
                match group {
                    Some(index) => {
                        draw_group(render_context, index, true, ends);
                        let writes = walk.group_writes(&built.targets, &built.geometry[index]);
                        walk.commit(&writes);
                    }
                    None => clear_depth(
                        render_context,
                        if ends {
                            StoreOp::Discard
                        } else {
                            StoreOp::Store
                        },
                    ),
                }
                segment(render_context, Segment::World);
                segment(render_context, Segment::HandSolid);
            }
            Step::Translucent(group) => {
                owed.settle(render_context, built, sized, group_reads());
                if let Some(index) = group {
                    draw_group(
                        render_context,
                        index,
                        false,
                        end == Some(DepthEnd::Translucent),
                    );
                    let writes = walk.group_writes(&built.targets, &built.geometry[index]);
                    walk.commit(&writes);
                }
                segment(render_context, Segment::WorldTranslucent);
                segment(render_context, Segment::AfterTranslucent);
                segment(render_context, Segment::HandTranslucent);
            }
        }
    }
    owed.settle(
        render_context,
        built,
        sized,
        sampled_targets(&geometry.overlay.bindings),
    );
    let display = SegmentTargets {
        depth: &depth.view,
        color: Some(std::slice::from_ref(view_target.main_texture_view())),
        draw_group: None,
    };
    entity_segment_with(
        render_context,
        world,
        &geometry.entity_frame,
        entity_passes,
        Segment::Display,
        &depth.view,
        Some(&display),
        ops(Segment::Display),
    );
    #[cfg(feature = "click_gui")]
    if let Some(pipelines) = esp {
        let store = if end == Some(DepthEnd::Esp) {
            StoreOp::Discard
        } else {
            StoreOp::Store
        };
        let depth = depth_attachment_ops(&depth.view, LoadOp::Load, store);
        geometry.esp.record(
            render_context,
            world,
            view,
            pipelines,
            view_target.main_texture_view(),
            depth,
        );
    }
    owed.settle_all(render_context, built, sized);
    sized.front.store(walk.front, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DepthEnd {
    Opaque,
    Translucent,
    Segment(Segment),
    Esp,
}

fn depth_end(
    built: &Built,
    pipelines: &Pipelines,
    frame: &EntityFrame,
    passes: &EntityPasses,
) -> DepthEnd {
    let records = |segment: Segment| segment_records(frame, passes, segment);
    let after_translucent = [
        Segment::Display,
        Segment::HandTranslucent,
        Segment::AfterTranslucent,
        Segment::WorldTranslucent,
    ];
    if let Some(segment) = after_translucent.into_iter().find(|s| records(*s)) {
        return DepthEnd::Segment(segment);
    }
    let translucent = built
        .geometry
        .iter()
        .position(|g| g.group == Group::Translucent);
    if translucent.is_some_and(|index| !pipelines.groups[index].terrain.is_empty()) {
        return DepthEnd::Translucent;
    }
    match [Segment::HandSolid, Segment::World]
        .into_iter()
        .find(|s| records(*s))
    {
        Some(segment) => DepthEnd::Segment(segment),
        None => DepthEnd::Opaque,
    }
}
