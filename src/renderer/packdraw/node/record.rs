use bevy::ecs::world::World;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::TrackedRenderPass;
use bevy::render::render_resource::{
    BindGroup, Buffer, LoadOp, Operations, RenderPassColorAttachment,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, StoreOp, Texture, TextureView,
};
use bevy::render::renderer::RenderContext;

use super::super::compile::{PACK_QUADS_SET, PACK_SET, Segment};
use super::super::entities::{
    ENTITY_INSTANCE_SIZE, EntityBatch, EntityFrame, EntityPasses, entity_layout_matches,
};
use super::super::plan::{Attachment, EntityPass};
use crate::renderer::terrain_pool::draw::StreamSources;

pub(super) fn clear_op([r, g, b, a]: [f32; 4]) -> LoadOp<wgpu::Color> {
    LoadOp::Clear(wgpu::Color {
        r: f64::from(r),
        g: f64::from(g),
        b: f64::from(b),
        a: f64::from(a),
    })
}

pub(in crate::renderer::packdraw) fn color_attachment(
    view: &TextureView,
    load: LoadOp<wgpu::Color>,
) -> Option<RenderPassColorAttachment<'_>> {
    Some(RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load,
            store: StoreOp::Store,
        },
    })
}

pub(in crate::renderer::packdraw) fn load_attachments(
    attachments: &[Attachment],
) -> Vec<Option<RenderPassColorAttachment<'_>>> {
    attachments
        .iter()
        .map(|a| color_attachment(&a.view, LoadOp::Load))
        .collect()
}

pub(in crate::renderer::packdraw) fn depth_attachment(
    view: &TextureView,
    load: LoadOp<f32>,
) -> RenderPassDepthStencilAttachment<'_> {
    depth_attachment_ops(view, load, StoreOp::Store)
}

pub(in crate::renderer::packdraw) fn depth_attachment_ops(
    view: &TextureView,
    load: LoadOp<f32>,
    store: StoreOp,
) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations { load, store }),
        stencil_ops: None,
    }
}

pub(super) fn copy_whole(encoder: &mut wgpu::CommandEncoder, from: &Texture, to: &Texture) {
    encoder.copy_texture_to_texture(from.as_image_copy(), to.as_image_copy(), from.size());
}

pub(in crate::renderer::packdraw) fn copy_depth(
    render_context: &mut bevy::render::renderer::RenderContext,
    from: &super::super::targets::Target,
    to: &super::super::targets::Target,
) {
    #[cfg(not(all(target_arch = "wasm32", not(feature = "webgpu"))))]
    copy_whole(render_context.command_encoder(), &from.texture, &to.texture);
    #[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
    {
        let device = render_context.render_device().clone();
        super::super::rawviews::copy_depth(
            &device,
            render_context.command_encoder(),
            &from.view,
            &to.view,
        );
    }
}

pub(in crate::renderer::packdraw) struct SegmentTargets<'a> {
    pub(in crate::renderer::packdraw) depth: &'a TextureView,
    pub(in crate::renderer::packdraw) color: Option<&'a [TextureView]>,
    pub(in crate::renderer::packdraw) draw_group: Option<(u32, &'a BindGroup)>,
}

#[derive(Clone, Copy, Default)]
pub(in crate::renderer::packdraw) struct SegmentOps<'a> {
    pub(in crate::renderer::packdraw) open: Option<&'a dyn Fn(u8) -> LoadOp<wgpu::Color>>,
    pub(in crate::renderer::packdraw) discard_depth: bool,
}

pub(in crate::renderer::packdraw) fn segment_range(
    frame: &EntityFrame,
    segment: Segment,
) -> std::ops::Range<usize> {
    let start = frame
        .entity_batches
        .partition_point(|b| b.segment < segment);
    start..start + frame.entity_batches[start..].partition_point(|b| b.segment == segment)
}

#[cfg(feature = "native_shaders")]
pub(in crate::renderer::packdraw) fn segment_records(
    frame: &EntityFrame,
    passes: &EntityPasses,
    segment: Segment,
) -> bool {
    frame.entity_buffer.is_some()
        && any_pass(&frame.entity_batches[segment_range(frame, segment)], passes)
}

fn any_pass(batches: &[EntityBatch], passes: &EntityPasses) -> bool {
    batches.iter().any(|b| passes[b.pass.index()].is_some())
}

pub(in crate::renderer::packdraw) fn entity_segment(
    render_context: &mut RenderContext,
    world: &World,
    frame: &EntityFrame,
    passes: &EntityPasses,
    segment: Segment,
    main_depth: &TextureView,
    own: Option<&SegmentTargets<'_>>,
) {
    entity_segment_with(
        render_context,
        world,
        frame,
        passes,
        segment,
        main_depth,
        own,
        SegmentOps::default(),
    );
}

#[allow(clippy::too_many_arguments)]
pub(in crate::renderer::packdraw) fn entity_segment_with(
    render_context: &mut RenderContext,
    world: &World,
    frame: &EntityFrame,
    passes: &EntityPasses,
    segment: Segment,
    main_depth: &TextureView,
    own: Option<&SegmentTargets<'_>>,
    ops: SegmentOps<'_>,
) {
    let Some(instances) = frame.entity_buffer.as_ref() else {
        return;
    };
    let end = segment_range(frame, segment).end;
    let meshes = world.resource::<RenderAssets<bevy::render::mesh::RenderMesh>>();
    let allocator = world.resource::<bevy::render::mesh::allocator::MeshAllocator>();
    let mut at = segment_range(frame, segment).start;
    while at < end {
        let kind = frame.entity_batches[at].pass;
        let run = at
            + frame.entity_batches[at..end]
                .iter()
                .take_while(|b| b.pass == kind)
                .count();
        let batches = &frame.entity_batches[at..run];
        at = run;
        let Some(entities) = &passes[kind.index()] else {
            continue;
        };
        let own = own.filter(|_| matches!(segment, Segment::Shadow | Segment::Display));
        let attachments: Vec<Option<RenderPassColorAttachment<'_>>> =
            match own.and_then(|s| s.color) {
                Some(views) => views
                    .iter()
                    .map(|view| color_attachment(view, LoadOp::Load))
                    .collect(),
                None => entities
                    .attachments
                    .iter()
                    .map(|a| {
                        color_attachment(
                            &a.view,
                            ops.open.map_or(LoadOp::Load, |open| open(a.target)),
                        )
                    })
                    .collect(),
            };
        let depth_view = match segment {
            Segment::Sky => None,
            Segment::Shadow | Segment::Display => own.map(|s| s.depth),
            _ => Some(main_depth),
        };
        let store = if ops.discard_depth && !any_pass(&frame.entity_batches[at..end], passes) {
            StoreOp::Discard
        } else {
            StoreOp::Store
        };
        let depth = depth_view.map(|view| depth_attachment_ops(view, LoadOp::Load, store));
        let mut encoder = render_context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some(gpu_label!("entities")),
            color_attachments: &attachments,
            depth_stencil_attachment: depth,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        if let Some((index, group)) = own.and_then(|s| s.draw_group) {
            encoder.set_bind_group(index as usize, group, &[]);
        }
        draw_batches(
            &mut encoder,
            meshes,
            allocator,
            instances,
            entities,
            batches,
        );
    }
}

#[cfg(feature = "native_shaders")]
pub(in crate::renderer::packdraw) fn shadow_casters_into<'w>(
    encoder: &mut TrackedRenderPass<'w>,
    world: &'w World,
    frame: &'w EntityFrame,
    passes: &'w EntityPasses,
    draw_group: (u32, &'w BindGroup),
) {
    let Some(instances) = frame.entity_buffer.as_ref() else {
        return;
    };
    let range = segment_range(frame, Segment::Shadow);
    if !any_pass(&frame.entity_batches[range.clone()], passes) {
        return;
    }
    let meshes = world.resource::<RenderAssets<bevy::render::mesh::RenderMesh>>();
    let allocator = world.resource::<bevy::render::mesh::allocator::MeshAllocator>();
    encoder.set_bind_group(draw_group.0 as usize, draw_group.1, &[]);
    let (mut at, end) = (range.start, range.end);
    while at < end {
        let kind = frame.entity_batches[at].pass;
        let run = at
            + frame.entity_batches[at..end]
                .iter()
                .take_while(|b| b.pass == kind)
                .count();
        let batches = &frame.entity_batches[at..run];
        at = run;
        let Some(entities) = &passes[kind.index()] else {
            continue;
        };
        draw_batches(encoder, meshes, allocator, instances, entities, batches);
    }
}

fn draw_batches<'w>(
    encoder: &mut TrackedRenderPass<'w>,
    meshes: &'w RenderAssets<bevy::render::mesh::RenderMesh>,
    allocator: &'w bevy::render::mesh::allocator::MeshAllocator,
    instances: &'w Buffer,
    entities: &'w EntityPass,
    batches: &[EntityBatch],
) {
    let (opaque, blend) = (&entities.opaque, &entities.blend);
    for batch in batches {
        let (Some(mesh), Some(vertices), Some(textured)) = (
            meshes.get(batch.mesh),
            allocator.mesh_vertex_slice(&batch.mesh),
            entities.groups.get(&batch.texture),
        ) else {
            continue;
        };
        if !entity_layout_matches(mesh.layout.0.layout()) {
            continue;
        }
        encoder.set_render_pipeline(if batch.blend { blend } else { opaque });
        encoder.set_bind_group(PACK_SET as usize, textured, &[]);
        encoder.set_vertex_buffer(0, vertices.buffer.slice(..));
        let from = u64::from(batch.first) * ENTITY_INSTANCE_SIZE;
        encoder.set_vertex_buffer(
            1,
            instances.slice(from..from + u64::from(batch.count) * ENTITY_INSTANCE_SIZE),
        );
        let base = vertices.range.start;
        match &mesh.buffer_info {
            bevy::render::mesh::RenderMeshBufferInfo::Indexed {
                count,
                index_format,
            } => {
                let Some(indices) = allocator.mesh_index_slice(&batch.mesh) else {
                    continue;
                };
                encoder.set_index_buffer(indices.buffer.slice(..), *index_format);
                let first = indices.range.start;
                encoder.draw_indexed(first..first + count, base as i32, 0..batch.count);
            }
            bevy::render::mesh::RenderMeshBufferInfo::NonIndexed => {
                encoder.draw(base..base + mesh.vertex_count, 0..batch.count);
            }
        }
    }
}

pub(in crate::renderer::packdraw) fn draw_pools<'w>(
    encoder: &mut TrackedRenderPass<'w>,
    sources: &StreamSources<'w>,
    mut draw: impl FnMut(&mut TrackedRenderPass<'w>, u32),
) {
    for (pool, quads) in sources
        .pools
        .pools
        .iter()
        .enumerate()
        .filter_map(|(at, p)| Some((at, p.pack_quads.as_ref()?)))
    {
        encoder.set_bind_group(PACK_QUADS_SET as usize, &quads.group, &[]);
        draw(encoder, pool as u32);
    }
}
