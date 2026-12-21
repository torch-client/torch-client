use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::Extract;
use bevy::render::mesh::allocator::MeshAllocator;
use bevy::render::mesh::{RenderMesh, RenderMeshBufferInfo};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    BindGroup, BindGroupEntry, BindGroupLayout, BindGroupLayoutEntry, BindingType, BlendState,
    Buffer, BufferBindingType, BufferDescriptor, BufferUsages, ColorTargetState, ColorWrites,
    CompareFunction, DepthStencilState, LoadOp, PrimitiveState, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, RenderPipeline, ShaderStages, TextureFormat, TextureView,
};
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue};
use bevy::render::view::ExtractedView;

use super::super::node::record::color_attachment;
use super::super::targets::DEPTH_FORMAT;
use super::super::{GPU_LABEL, pipeline_label};
use super::install::NativeInstalled;
use crate::renderer::esp_material::EspMaterial;
use crate::renderer::hand::HAND_DEPTH_BAND;

const IMPORT_PATH: &str = "#define_import_path client::esp_common";

fn module_text() -> String {
    let common = include_str!("../../esp_common.wgsl").replacen(IMPORT_PATH, "", 1);
    format!("{common}\n{}", include_str!("esp.wgsl"))
}

const VIEW_FLOATS: usize = 24;
const VIEW_BYTES: u64 = (VIEW_FLOATS * size_of::<f32>()) as u64;

const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Unorm8x4, 2 => Uint32];
const STRIDE: u64 = 20;

#[derive(Resource, Default)]
pub(super) struct EspDraws(Vec<(AssetId<Mesh>, bool)>);

pub(super) fn extract_esp(
    meshes: Extract<Query<(&Mesh3d, &MeshMaterial3d<EspMaterial>, &ViewVisibility)>>,
    materials: Extract<Res<Assets<EspMaterial>>>,
    mut draws: ResMut<EspDraws>,
) {
    draws.0.clear();
    for (mesh, material, visible) in &meshes {
        if visible.get()
            && let Some(material) = materials.get(&material.0)
        {
            draws.0.push((mesh.0.id(), material.through));
        }
    }
}

pub(super) fn any(world: &World) -> bool {
    world
        .get_resource::<EspDraws>()
        .is_some_and(|draws| !draws.0.is_empty())
}

pub(super) struct Esp {
    pub(super) layout: BindGroupLayout,
    uniform: Buffer,
    group: BindGroup,
}

pub(super) struct EspPipelines {
    tested: RenderPipeline,
    through: RenderPipeline,
    lines: RenderPipeline,
}

impl Esp {
    pub(super) fn new(device: &RenderDevice) -> Esp {
        let layout = device.create_bind_group_layout(
            gpu_label!("native esp"),
            &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: std::num::NonZeroU64::new(VIEW_BYTES),
                },
                count: None,
            }],
        );
        let uniform = device.create_buffer(&BufferDescriptor {
            label: Some(gpu_label!("native esp view")),
            size: VIEW_BYTES,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(
            gpu_label!("native esp"),
            &layout,
            &[BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        );
        Esp {
            layout,
            uniform,
            group,
        }
    }

    fn write(&self, queue: &RenderQueue, view: &ExtractedView) {
        let world_from_view = view.world_from_view.to_matrix();
        let clip_from_world = view.clip_from_view * world_from_view.inverse();
        let camera = world_from_view.w_axis.truncate();
        let mut floats = [0.0f32; VIEW_FLOATS];
        floats[..16].copy_from_slice(&clip_from_world.to_cols_array());
        floats[16..20].copy_from_slice(&camera.extend(1.0 - HAND_DEPTH_BAND).to_array());
        floats[20..].copy_from_slice(&EspMaterial::default().params.line.to_array());
        queue.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&floats));
    }

    pub(super) fn record(
        &self,
        render_context: &mut RenderContext,
        world: &World,
        view: &ExtractedView,
        pipelines: &EspPipelines,
        color: &TextureView,
        depth: RenderPassDepthStencilAttachment<'_>,
    ) {
        self.write(world.resource::<RenderQueue>(), view);
        let draws = world.resource::<EspDraws>();
        let meshes = world.resource::<RenderAssets<RenderMesh>>();
        let allocator = world.resource::<MeshAllocator>();
        let attachments = [color_attachment(color, LoadOp::Load)];
        let mut encoder = render_context.begin_tracked_render_pass(RenderPassDescriptor {
            label: Some(gpu_label!("native esp")),
            color_attachments: &attachments,
            depth_stencil_attachment: Some(depth),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        for &(id, through) in &draws.0 {
            let (Some(mesh), Some(vertices), Some(indices)) = (
                meshes.get(id),
                allocator.mesh_vertex_slice(&id),
                allocator.mesh_index_slice(&id),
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
            encoder.set_render_pipeline(match (mesh.primitive_topology(), through) {
                (PrimitiveTopology::LineList, _) => &pipelines.lines,
                (_, true) => &pipelines.through,
                (_, false) => &pipelines.tested,
            });
            encoder.set_bind_group(0, &self.group, &[]);
            encoder.set_vertex_buffer(0, vertices.buffer.slice(..));
            encoder.set_index_buffer(indices.buffer.slice(..), *index_format);
            let first = indices.range.start;
            encoder.draw_indexed(first..first + count, vertices.range.start as i32, 0..1);
        }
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

pub(super) fn esp_pipelines(
    device: &RenderDevice,
    installed: &NativeInstalled,
    group: &BindGroupLayout,
    format: TextureFormat,
) -> EspPipelines {
    let generation = installed.generation;
    let module = device.create_and_validate_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(&format!(
            "{GPU_LABEL}/{}/{generation}/esp.wgsl",
            installed.name
        )),
        source: wgpu::ShaderSource::Wgsl(module_text().into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(&pipeline_label(generation, format_args!("native esp"))),
        bind_group_layouts: &[Some(&**group)],
        immediate_size: 0,
    });
    let buffers = [wgpu::VertexBufferLayout {
        array_stride: STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &ATTRIBUTES,
    }];
    let targets = [Some(ColorTargetState {
        format,
        blend: Some(BlendState::ALPHA_BLENDING),
        write_mask: ColorWrites::ALL,
    })];
    let make = |entry: &str, topology: PrimitiveTopology| -> RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(&pipeline_label(
                generation,
                format_args!("native esp {entry} {topology:?}"),
            )),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: PrimitiveState {
                topology,
                cull_mode: None,
                ..default()
            },
            depth_stencil: Some(DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    EspPipelines {
        tested: make("vertex_tested", PrimitiveTopology::TriangleList),
        through: make("vertex_through", PrimitiveTopology::TriangleList),
        lines: make("vertex_through", PrimitiveTopology::LineList),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_module_validates() {
        let text = module_text();
        assert!(!text.contains(IMPORT_PATH));
        let module = naga::front::wgsl::parse_str(&text)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{e:?}"));
        for entry in ["vertex_tested", "vertex_through", "fragment"] {
            assert!(
                module.entry_points.iter().any(|e| e.name == entry),
                "{entry}"
            );
        }
    }
}
