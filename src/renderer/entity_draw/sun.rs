use bevy::mesh::VertexBufferLayout;
use bevy::pbr::{
    LightEntity, LightKeyCache, MeshPipeline, MeshPipelineKey, PrepassPipeline,
    SetPrepassViewBindGroup, SetPrepassViewEmptyBindGroup, Shadow, ShadowBatchSetKey, ShadowBinKey,
    ViewLightEntities, init_prepass_pipeline,
};
use bevy::render::RenderStartup;
use bevy::render::render_resource::SpecializedMeshPipeline;

use super::*;

#[derive(Resource)]
pub(super) struct MeshViews {
    mesh: MeshPipeline,
    prepass: PrepassPipeline,
}

impl MeshViews {
    pub(super) fn part(&self, key: &PipelineKey) -> ViewPart {
        let mut part = if key.shadow {
            ViewPart {
                layout: vec![
                    self.prepass.view_layout_no_motion_vectors.clone(),
                    self.prepass.empty_layout.clone(),
                ],
                defs: vec!["PREPASS_PIPELINE".into(), "DEPTH_PREPASS".into()],
            }
        } else {
            let view = key.view
                | MeshPipelineKey::from_primitive_topology_and_strip_index(key.topology, None);
            let mut descriptor = self
                .mesh
                .specialize(view, &key.layout)
                .expect("the layout was asked for its position already");
            descriptor.layout.truncate(2);
            ViewPart {
                layout: descriptor.layout,
                defs: descriptor.vertex.shader_defs,
            }
        };
        part.defs.push("BUILTIN_SHADERS".into());
        if key.fancy && !key.shadow {
            part.defs.push("FANCY_SHADERS".into());
        }
        part
    }
}

fn init_mesh_views(mut commands: Commands, mesh: Res<MeshPipeline>, prepass: Res<PrepassPipeline>) {
    commands.insert_resource(MeshViews {
        mesh: mesh.clone(),
        prepass: prepass.clone(),
    });
}

pub(super) fn shadow_pipeline(
    shader: Handle<Shader>,
    views: &MeshViews,
    key: &PipelineKey,
    layout: Vec<BindGroupLayoutDescriptor>,
    mut defs: Vec<ShaderDefVal>,
    buffer: VertexBufferLayout,
) -> RenderPipelineDescriptor {
    let unclipped = key.view.contains(MeshPipelineKey::UNCLIPPED_DEPTH_ORTHO);
    if unclipped && !views.prepass.depth_clip_control_supported {
        defs.push("UNCLIPPED_DEPTH_ORTHO_EMULATION".into());
    }
    RenderPipelineDescriptor {
        label: Some("entity_shadow".into()),
        layout,
        vertex: VertexState {
            shader: shader.clone(),
            shader_defs: defs.clone(),
            entry_point: Some("vertex".into()),
            buffers: vec![buffer],
        },
        primitive: PrimitiveState {
            topology: key.topology,
            cull_mode: None,
            unclipped_depth: unclipped && views.prepass.depth_clip_control_supported,
            ..default()
        },
        depth_stencil: Some(DepthStencilState {
            format: CORE_3D_DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(CompareFunction::GreaterEqual),
            stencil: default(),
            bias: DepthBiasState {
                constant: key.style.depth_bias,
                ..default()
            },
        }),
        fragment: Some(FragmentState {
            shader,
            shader_defs: defs,
            entry_point: Some("fragment".into()),
            targets: vec![],
        }),
        ..default()
    }
}

fn queue_casters(
    extracted: Res<ExtractedEntities>,
    keys: Res<LightKeyCache>,
    draws: Res<DrawFunctions<Shadow>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Shadow>>,
    cameras: Query<&ViewLightEntities, With<TerrainView>>,
    light_views: Query<(&ExtractedView, &LightEntity)>,
    mut queued: ResMut<QueuedLists>,
) {
    let draw_function = draws.read().id::<DrawCasters>();
    let casters = extracted.draws.iter().any(|draw| draw.casts);
    for &light in cameras.iter().flat_map(|lights| &lights.lights) {
        let Ok((view, LightEntity::Directional { .. })) = light_views.get(light) else {
            continue;
        };
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else {
            continue;
        };
        phase.remove(list_item().1);
        let Some(&key) = keys.get(&view.retained_view_entity).filter(|_| casters) else {
            continue;
        };
        queued.0[List::Shadow as usize] = Some(key);
        phase.add(
            ShadowBatchSetKey {
                pipeline: CachedRenderPipelineId::INVALID,
                draw_function,
                material_bind_group_index: None,
                slabs: MeshSlabs::default(),
            },
            ShadowBinKey {
                asset_id: list_bin(),
            },
            list_item(),
            InputUniformIndex::default(),
            BinnedRenderPhaseType::NonMesh,
        );
    }
}

type DrawCasters = (
    SetPrepassViewBindGroup<0>,
    SetPrepassViewEmptyBindGroup<1>,
    DrawList,
);

impl SolidItem for Shadow {
    fn list(_world_view: bool) -> List {
        List::Shadow
    }
}

pub(super) fn build(render_app: &mut bevy::app::SubApp) {
    render_app
        .add_render_command::<Shadow, DrawCasters>()
        .add_systems(RenderStartup, init_mesh_views.after(init_prepass_pipeline))
        .add_systems(
            Render,
            queue_casters
                .in_set(RenderSystems::QueueMeshes)
                .after(queue_entities),
        );
}
