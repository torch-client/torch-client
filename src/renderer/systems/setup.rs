use super::*;

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RendererSetup;

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut cursor_opts: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut pending_atlas: ResMut<PendingAtlas>,
    start_screen: Res<crate::gui::render::StartScreen>,
) {
    let atlas = images.add(std::mem::take(&mut pending_atlas.0));
    commands.remove_resource::<PendingAtlas>();
    commands.insert_resource(BlockAtlasHandle(atlas.clone()));

    let lightmap = images.add(crate::renderer::terrain::new_lightmap_image());
    commands.insert_resource(crate::renderer::terrain_pool::TerrainParams {
        cutoff: if no_cutout() { 0.0 } else { 0.1 },
        ..default()
    });
    commands.insert_resource(crate::renderer::terrain::LightmapPixels {
        image: lightmap.clone(),
        data: Vec::new(),
    });
    commands.insert_resource(crate::renderer::terrain_pool::TerrainTextures {
        atlas: atlas.clone(),
        lightmap,
    });

    let mut cracks = SceneLayer::new(LayerKind::Cracks, None);
    cracks.textures[0] = Some(atlas.clone());
    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        crumbling_mesh(
            &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            crate::renderer::atlas::SpriteTile::PLACEHOLDER
                .uv_rect(crate::renderer::AtlasGrid { cols: 1, rows: 1 }),
        ),
        cracks.clone(),
        BreakOverlayMarker,
    );
    commands.insert_resource(BreakOverlay {
        pool: vec![(entity, mesh)],
        layer: cracks,
        shown: None,
    });

    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        outline_mesh(&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]),
        flat_layer(LinearRgba::new(0.0, 0.0, 0.0, 0.4)),
        BlockOutlineMarker,
    );
    commands.insert_resource(BlockOutline {
        entity,
        mesh,
        shown: None,
    });

    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        chunk_border_mesh(-64.0, 320.0, -64.0),
        flat_layer(LinearRgba::WHITE),
        ChunkBorderMarker,
    );
    commands.insert_resource(ChunkBorderOverlay {
        entity,
        mesh,
        shown: None,
    });

    #[cfg(feature = "click_gui")]
    {
        let (entity, mesh) = spawn_esp(
            &mut commands,
            &mut meshes,
            crate::renderer::overlays::empty_esp_mesh(),
            true,
            crate::renderer::overlays::EspMarker,
        );
        commands.insert_resource(crate::renderer::overlays::EspOverlay {
            entity,
            mesh,
            shown: None,
        });
    }
    #[cfg(feature = "click_gui")]
    {
        let mut spawn = |through: bool| {
            spawn_esp(
                &mut commands,
                &mut meshes,
                crate::renderer::overlays::empty_esp_mesh(),
                through,
                crate::renderer::overlays::WorldDrawMarker,
            )
        };
        let tested = spawn(false);
        let through = spawn(true);
        let path = (spawn(false), spawn(true));
        commands.insert_resource(crate::renderer::overlays::WorldDrawOverlay {
            tested,
            through,
            shown: None,
        });
        commands.insert_resource(crate::renderer::overlays::TrajectoryOverlay {
            tested: path.0,
            through: path.1,
            shown: false,
        });
    }
    #[cfg(feature = "click_gui")]
    {
        let boxes = spawn_esp(
            &mut commands,
            &mut meshes,
            crate::renderer::overlays::empty_esp_mesh(),
            true,
            crate::renderer::overlays::PlayerEspMarker,
        );
        let tracers = spawn_esp(
            &mut commands,
            &mut meshes,
            crate::renderer::overlays::empty_esp_lines(),
            true,
            crate::renderer::overlays::PlayerEspMarker,
        );
        commands.insert_resource(crate::renderer::overlays::PlayerEspOverlay {
            boxes,
            tracers,
            shown: false,
            empty: false,
        });
    }
    #[cfg(lua_mods)]
    commands.insert_resource(crate::renderer::ghosts::Ghosts::default());

    if let Ok(opts) = cursor_opts.single_mut() {
        let open = start_screen.0.is_open();
        let (grab, visible) = world_cursor();
        apply_cursor(
            opts,
            if open { CursorGrabMode::None } else { grab },
            open || visible,
        );
    }

    commands.spawn((
        WorldCamera,
        crate::renderer::terrain_pool::TerrainView,
        Camera3d::default(),
        #[cfg(feature = "builtin_shaders")]
        ClusterConfig::None,
        Camera {
            clear_color: ClearColorConfig::Custom(SKY_COLOR),
            ..default()
        },
        Msaa::Off,
        Tonemapping::None,
        #[cfg(all(
            any(
                all(target_arch = "wasm32", not(feature = "webgpu")),
                target_os = "android"
            ),
            not(feature = "builtin_shaders")
        ))]
        DebandDither::Disabled,
        RenderLayers::from_layers(&[0, crate::renderer::hand::HAND_LAYER]),
        Projection::Perspective(PerspectiveProjection {
            fov: VANILLA_FOV_DEGREES.to_radians(),
            near: WORLD_NEAR,
            #[cfg(feature = "render_lod")]
            far: 8192.0,
            ..default()
        }),
        crate::renderer::fog::WorldFog {
            color: SKY_COLOR,
            environmental: (0.0, 0.0),
            render: (96.0, 160.0),
            edge: 0.0,
        },
        Transform::from_xyz(0.0, 64.0, 0.0),
        no_indirect_drawing(),
    ));
}

pub(crate) fn skip_redundant_blits(
    primary_window: Query<Entity, With<PrimaryWindow>>,
    mut cameras: Query<(&mut Camera, &bevy::camera::RenderTarget)>,
    mut last: Local<HashMap<bevy::camera::NormalizedRenderTarget, isize>>,
) {
    use bevy::camera::CameraOutputMode;

    let primary = primary_window.single().ok();
    last.clear();
    for (camera, target) in cameras.iter() {
        if !camera.is_active {
            continue;
        }
        let Some(target) = target.normalize(primary) else {
            continue;
        };
        let order = camera.order;
        last.entry(target)
            .and_modify(|best| *best = (*best).max(order))
            .or_insert(order);
    }

    for (mut camera, target) in cameras.iter_mut() {
        let writes = camera.is_active
            && target
                .normalize(primary)
                .is_some_and(|t| last.get(&t) == Some(&camera.order));
        let skips = matches!(camera.output_mode, CameraOutputMode::Skip);
        if writes == skips {
            camera.output_mode = if writes {
                CameraOutputMode::default()
            } else {
                CameraOutputMode::Skip
            };
        }
    }
}

fn no_cutout() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| crate::platform::env::flag("MC_NO_CUTOUT"))
}

pub(super) fn instance_flags() -> bevy::render::settings::InstanceFlags {
    use bevy::render::settings::InstanceFlags;
    let flags = InstanceFlags::default().difference(InstanceFlags::VALIDATION_INDIRECT_CALL);
    #[cfg(feature = "opengl")]
    let flags = flags | InstanceFlags::VALIDATION;
    flags.with_env()
}

pub(super) fn backends() -> Option<bevy::render::settings::Backends> {
    #[cfg(feature = "opengl")]
    return Some(bevy::render::settings::Backends::GL);
    #[cfg(not(feature = "opengl"))]
    bevy::render::settings::WgpuSettings::default().backends
}

pub(super) fn withheld_features() -> Option<bevy::render::settings::WgpuFeatures> {
    use bevy::render::settings::WgpuFeatures;
    let withheld = if cfg!(target_os = "android") {
        WgpuFeatures::TEXTURE_BINDING_ARRAY
    } else {
        WgpuFeatures::empty()
    };
    let withheld = if cfg!(feature = "budget") {
        withheld | WgpuFeatures::PIPELINE_STATISTICS_QUERY
    } else {
        withheld
    };
    (!withheld.is_empty()).then_some(withheld)
}

#[cfg(not(feature = "opengl"))]
pub(super) fn constrained_limits() -> Option<bevy::render::settings::WgpuLimits> {
    None
}

#[cfg(feature = "opengl")]
pub(super) fn constrained_limits() -> Option<bevy::render::settings::WgpuLimits> {
    const M: u32 = u32::MAX;
    Some(bevy::render::settings::WgpuLimits {
        max_texture_dimension_1d: M,
        max_texture_dimension_2d: M,
        max_texture_dimension_3d: M,
        max_texture_array_layers: M,
        max_bind_groups: M,
        max_bindings_per_bind_group: M,
        max_dynamic_uniform_buffers_per_pipeline_layout: M,
        max_dynamic_storage_buffers_per_pipeline_layout: 0,
        max_sampled_textures_per_shader_stage: M,
        max_samplers_per_shader_stage: M,
        max_storage_buffers_per_shader_stage: 0,
        max_storage_textures_per_shader_stage: 0,
        max_uniform_buffers_per_shader_stage: M,
        max_binding_array_elements_per_shader_stage: M,
        max_binding_array_acceleration_structure_elements_per_shader_stage: M,
        max_binding_array_sampler_elements_per_shader_stage: M,
        max_uniform_buffer_binding_size: u64::MAX,
        max_storage_buffer_binding_size: u64::MAX,
        max_vertex_buffers: M,
        max_buffer_size: u64::MAX,
        max_vertex_attributes: M,
        max_vertex_buffer_array_stride: M,
        max_inter_stage_shader_variables: M,
        min_uniform_buffer_offset_alignment: 1,
        min_storage_buffer_offset_alignment: 1,
        max_color_attachments: M,
        max_color_attachment_bytes_per_sample: M,
        max_compute_workgroup_storage_size: M,
        max_compute_invocations_per_workgroup: M,
        max_compute_workgroup_size_x: M,
        max_compute_workgroup_size_y: M,
        max_compute_workgroup_size_z: M,
        max_compute_workgroups_per_dimension: M,
        max_immediate_size: M,
        max_non_sampler_bindings: M,
        max_task_mesh_workgroup_total_count: M,
        max_task_mesh_workgroups_per_dimension: M,
        max_task_invocations_per_workgroup: M,
        max_task_invocations_per_dimension: M,
        max_mesh_invocations_per_workgroup: M,
        max_mesh_invocations_per_dimension: M,
        max_task_payload_size: M,
        max_mesh_output_vertices: M,
        max_mesh_output_primitives: M,
        max_mesh_output_layers: M,
        max_mesh_multiview_view_count: M,
        max_blas_primitive_count: M,
        max_blas_geometry_count: M,
        max_tlas_instance_count: M,
        max_acceleration_structures_per_shader_stage: M,
        max_multiview_view_count: M,
    })
}

#[cfg(target_os = "android")]
pub(crate) fn no_indirect_drawing() -> impl Bundle {
    bevy::render::view::NoIndirectDrawing
}

#[cfg(not(target_os = "android"))]
pub(crate) fn no_indirect_drawing() -> impl Bundle {}

#[cfg(feature = "builtin_shaders")]
pub(super) fn disable_gpu_clustering(
    settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>,
) {
    if let Some(mut settings) = settings {
        settings.gpu_clustering = None;
    }
}
