use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::TrackedRenderPass;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutEntry, BindingResource, BindingType,
    Buffer, BufferBindingType, BufferDescriptor, BufferUsages, RenderPipeline, ShaderStages,
    TextureSampleType, TextureViewDimension,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;

use super::render::NativeRender;
use crate::renderer::scene_layer::{LayerKind, SceneLayer};
use crate::shaderpack::native::api::{DISTANT_GROUP, GLOBALS_GROUP};

const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Uint32];
const STRIDE: u64 = 20;

const CORNER: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![3 => Float32x3];
const CORNER_BYTES: u64 = 12;

const EYE_BYTES: u64 = 16;

pub(super) fn vertex_layouts() -> Vec<bevy::mesh::VertexBufferLayout> {
    let layout = |array_stride, step_mode, attributes: &[wgpu::VertexAttribute]| {
        bevy::mesh::VertexBufferLayout {
            array_stride,
            step_mode,
            attributes: attributes.to_vec(),
        }
    };
    vec![
        layout(STRIDE, wgpu::VertexStepMode::Vertex, &ATTRIBUTES),
        layout(CORNER_BYTES, wgpu::VertexStepMode::Instance, &CORNER),
    ]
}

pub(super) fn group_layout(device: &RenderDevice) -> BindGroupLayout {
    let entry = |binding, ty| BindGroupLayoutEntry {
        binding,
        visibility: ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(
        gpu_label!("native distant terrain"),
        &[
            entry(
                0,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(EYE_BYTES),
                },
            ),
            entry(
                1,
                BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
        ],
    )
}

#[derive(Resource, Default)]
pub(super) struct DistantDraws {
    tiles: Vec<(AssetId<Mesh>, Vec3)>,
    drawn: Option<(AssetId<Image>, Vec2)>,
    corners: Option<Buffer>,
    eye: Option<Buffer>,
    group: Option<BindGroup>,
}

pub(super) fn extract_distant(
    layers: Extract<Query<(&SceneLayer, &Transform, &ViewVisibility)>>,
    mut draws: ResMut<DistantDraws>,
) {
    draws.tiles.clear();
    draws.drawn = None;
    for (layer, at, visible) in &layers {
        if layer.kind == LayerKind::DistantTerrain
            && visible.get()
            && let (Some(mesh), Some(drawn)) = (&layer.mesh, &layer.textures[1])
        {
            draws.tiles.push((mesh.id(), at.translation));
            draws.drawn = Some((drawn.id(), layer.params[0].truncate().truncate()));
        }
    }
}

pub(super) fn prepare_distant(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    images: Res<RenderAssets<GpuImage>>,
    render: Res<NativeRender>,
    mut draws: ResMut<DistantDraws>,
) {
    let draws = &mut *draws;
    draws.group = None;
    let Some(geometry) = render
        .install
        .as_deref()
        .and_then(|install| install.geometry.as_ref())
    else {
        return;
    };
    let Some((drawn, first)) = draws.drawn else {
        return;
    };
    let Some(drawn) = images.get(drawn) else {
        return;
    };
    let camera = geometry.camera;

    let corners: Vec<[f32; 3]> = draws
        .tiles
        .iter()
        .map(|(_, corner)| (*corner - camera).to_array())
        .collect();
    let bytes: &[u8] = bytemuck::cast_slice(&corners);
    let buffer = |label, size, usage| {
        device.create_buffer(&BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    };
    if draws
        .corners
        .as_ref()
        .is_none_or(|b| b.size() < bytes.len() as u64)
    {
        let size = (bytes.len() as u64).next_power_of_two();
        draws.corners = Some(buffer(
            gpu_label!("native distant corners"),
            size,
            BufferUsages::VERTEX | BufferUsages::COPY_DST,
        ));
    }
    let eye = draws.eye.get_or_insert_with(|| {
        buffer(
            gpu_label!("native distant eye"),
            EYE_BYTES,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        )
    });
    if let Some(corners) = &draws.corners {
        queue.write_buffer(corners, 0, bytes);
    }
    let from = [
        camera.x - first.x * 16.0,
        camera.z - first.y * 16.0,
        0.0,
        0.0,
    ];
    queue.write_buffer(eye, 0, bytemuck::cast_slice(&from));
    draws.group = Some(device.create_bind_group(
        gpu_label!("native distant terrain"),
        &geometry.distant,
        &[
            BindGroupEntry {
                binding: 0,
                resource: eye.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(&drawn.texture_view),
            },
        ],
    ));
}

pub(super) fn draw<'w>(
    encoder: &mut TrackedRenderPass<'w>,
    world: &'w World,
    pipeline: &'w RenderPipeline,
    globals: &'w BindGroup,
) {
    let draws = world.resource::<DistantDraws>();
    let (Some(group), Some(corners)) = (&draws.group, &draws.corners) else {
        return;
    };
    let meshes = world.resource::<RenderAssets<RenderMesh>>();
    let allocator = world.resource::<MeshAllocator>();
    encoder.set_render_pipeline(pipeline);
    encoder.set_bind_group(GLOBALS_GROUP as usize, globals, &[]);
    encoder.set_bind_group(DISTANT_GROUP as usize, group, &[]);
    for (at, (id, _)) in draws.tiles.iter().enumerate() {
        let (Some(mesh), Some(vertices), Some(indices)) = (
            meshes.get(*id),
            allocator.mesh_vertex_slice(id),
            allocator.mesh_index_slice(id),
        ) else {
            continue;
        };
        let RenderMeshBufferInfo::Indexed {
            count,
            index_format,
        } = &mesh.buffer_info
        else {
            continue;
        };
        if !layout_matches(mesh.layout.0.layout()) {
            continue;
        }
        encoder.set_vertex_buffer(0, vertices.buffer.slice(..));
        let from = at as u64 * CORNER_BYTES;
        encoder.set_vertex_buffer(1, corners.slice(from..from + CORNER_BYTES));
        encoder.set_index_buffer(indices.buffer.slice(..), *index_format);
        let first = indices.range.start;
        encoder.draw_indexed(first..first + count, vertices.range.start as i32, 0..1);
    }
}

fn layout_matches(layout: &bevy::mesh::VertexBufferLayout) -> bool {
    layout.array_stride == STRIDE
        && layout.attributes.len() == ATTRIBUTES.len()
        && layout
            .attributes
            .iter()
            .zip(&ATTRIBUTES)
            .all(|(a, b)| a.format == b.format && a.offset == b.offset)
}
