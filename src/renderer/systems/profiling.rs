use super::*;

#[derive(Resource, Default)]
pub(crate) struct ProfVisible {
    pub(super) shown: bool,
    used_as_modifier: bool,
    pub(super) page: crate::gui::hud::DebugPage,
}

pub(super) const FPS_WINDOW_MS: f32 = 500.0;

#[derive(Default)]
pub(super) struct FpsWindow {
    pub(super) ms: f32,
    pub(super) frames: u32,
    pub(super) shown: f32,
}

pub(super) const MEMORY_SAMPLE_WINDOW: Duration = Duration::from_millis(500);

pub(super) fn measure_memory(
    terrain: &crate::renderer::terrain_pool::TerrainStats,
    rig_nodes: &Query<(), With<crate::entities::EntityRigNode>>,
    rigs: &crate::entities::EntityRigs,
    block_entity_rigs: &crate::blockentities::BeRigs,
    images: &Assets<Image>,
) -> crate::gui::hud::MemoryUse {
    let terrain_bytes = terrain.0.used_bytes.load(AtomicOrdering::Relaxed);
    let sections = terrain.0.live_slots.load(AtomicOrdering::Relaxed);

    let (world_bytes, world_chunks) = measure_world_bytes();
    let (light_bytes, light_sections) = crate::client::worldsync::light_map().read().bytes();

    let mut texture_bytes = 0u64;
    let mut textures = 0usize;
    for (_, image) in images.iter() {
        let size = image.texture_descriptor.size;
        let texel = image
            .texture_descriptor
            .format
            .block_copy_size(None)
            .unwrap_or(0) as u64;
        texture_bytes +=
            size.width as u64 * size.height as u64 * size.depth_or_array_layers as u64 * texel;
        textures += 1;
    }

    let (light_engine_bytes, light_engine_sections) = crate::lighting::level::engine_bytes();
    let (baked_bytes, baked_states, baked_models) = crate::blocks::cache_bytes();

    crate::gui::hud::MemoryUse {
        terrain_bytes,
        sections,
        world_bytes,
        world_chunks,
        light_bytes,
        light_sections,
        light_engine_bytes,
        light_engine_sections,
        baked_bytes,
        baked_states,
        baked_models,
        texture_bytes,
        textures,
        entities: rigs.len(),
        entity_nodes: rig_nodes.iter().count() + rigs.displays.len(),
        block_entities: block_entity_rigs.len(),
    }
}

fn measure_world_bytes() -> (u64, usize) {
    let last = || {
        (
            LAST_WORLD_BYTES.load(AtomicOrdering::Relaxed),
            LAST_WORLD_CHUNKS.load(AtomicOrdering::Relaxed) as usize,
        )
    };
    let Some(world) = crate::client::tracking::current_world()
        .lock()
        .unwrap()
        .clone()
    else {
        return (0, 0);
    };
    let Some(world) = world.try_read() else {
        return last();
    };
    let mut bytes = 0u64;
    let mut chunk_count = 0usize;
    for pos in world.chunks.chunks().iter() {
        let Some(chunk) = world.chunks.get(pos) else {
            continue;
        };
        let Some(chunk) = chunk.try_read() else {
            return last();
        };
        for section in chunk.sections.iter() {
            bytes += (section.states.storage.data.len() * 8) as u64;
            bytes += (section.biomes.storage.data.len() * 8) as u64;
        }
        chunk_count += 1;
    }

    LAST_WORLD_BYTES.store(bytes, AtomicOrdering::Relaxed);
    LAST_WORLD_CHUNKS.store(chunk_count as u64, AtomicOrdering::Relaxed);
    (bytes, chunk_count)
}

static LAST_WORLD_BYTES: AtomicU64 = AtomicU64::new(0);
static LAST_WORLD_CHUNKS: AtomicU64 = AtomicU64::new(0);

#[cfg(target_os = "android")]
pub(super) fn log_frame_rate(
    time: Res<Time>,
    windows: Query<&Window, With<PrimaryWindow>>,
    index: Res<ChunkIndex>,
    terrain_stats: Res<crate::renderer::terrain_pool::TerrainStats>,
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<crate::renderer::framerate::FramerateLimitTracker>,
    device: Res<bevy::render::renderer::RenderDevice>,
    #[cfg(feature = "shader_support")] adapter: Res<bevy::render::renderer::RenderAdapter>,
    mut frames: Local<u32>,
    mut since: Local<f32>,
    mut limits_logged: Local<bool>,
) {
    if !crate::diag::debug_on("render") {
        return;
    }
    const REPORT_EVERY: f32 = 5.0;
    *frames += 1;
    *since += time.delta_secs();
    if *since < REPORT_EVERY {
        return;
    }
    if !*limits_logged {
        *limits_logged = true;
        let limits = device.limits();
        crate::log_info!(
            "render",
            "gpu limits: texture 2d {}, texture layers {}, uniform binding {}, storage binding \
             {}, buffer {}, vertex buffers {}, vertex attributes {}",
            limits.max_texture_dimension_2d,
            limits.max_texture_array_layers,
            limits.max_uniform_buffer_binding_size,
            limits.max_storage_buffer_binding_size,
            limits.max_buffer_size,
            limits.max_vertex_buffers,
            limits.max_vertex_attributes,
        );
        use bevy::render::settings::WgpuFeatures;
        let features = device.features();
        let has = |feature: WgpuFeatures| features.contains(feature);
        #[cfg(feature = "shader_support")]
        let driver = {
            let vulkan = unsafe { adapter.as_hal::<wgpu::hal::api::Vulkan>() }.map(|hal| {
                let raw = hal.shared_instance().raw_instance();
                let supported =
                    unsafe { raw.get_physical_device_features(hal.raw_physical_device()) };
                let limits = hal.physical_device_capabilities().properties().limits;
                (
                    supported.multi_draw_indirect != 0,
                    limits.max_draw_indirect_count,
                )
            });
            match vulkan {
                Some((multi_draw, max_count)) => format!(
                    ", vulkan multiDrawIndirect {multi_draw}, maxDrawIndirectCount {max_count}"
                ),
                None => ", vulkan n/a".to_string(),
            }
        };
        #[cfg(not(feature = "shader_support"))]
        let driver = "";
        crate::log_info!(
            "render",
            "gpu features: multi_draw_indirect_count {}, indirect_first_instance {}, shader_f16 {}, \
             timestamp_query {}, timestamp_query_inside_passes {}, texture_compression_astc {}{}",
            has(WgpuFeatures::MULTI_DRAW_INDIRECT_COUNT),
            has(WgpuFeatures::INDIRECT_FIRST_INSTANCE),
            has(WgpuFeatures::SHADER_F16),
            has(WgpuFeatures::TIMESTAMP_QUERY),
            has(WgpuFeatures::TIMESTAMP_QUERY_INSIDE_PASSES),
            has(WgpuFeatures::TEXTURE_COMPRESSION_ASTC),
            driver,
        );
    }
    let focused = windows.single().map(|w| w.focused).unwrap_or(false);
    let drawn = terrain_stats.0.drawn.load(AtomicOrdering::Relaxed);
    let live = terrain_stats.0.live_slots.load(AtomicOrdering::Relaxed);
    let draws = terrain_stats.0.draws.load(AtomicOrdering::Relaxed);
    crate::log_info!(
        "render",
        "{:.1} fps ({:.1} ms a frame) over {:.0}s, focused {focused}, {} sections indexed, \
         {drawn}/{live} slots drawn in {draws} draws",
        *frames as f32 / *since,
        *since * 1000.0 / *frames as f32,
        *since,
        index.len(),
    );
    let c = crate::diag::counts();
    let cap = tracker.limit(&gui, view.in_world);
    crate::log_info!(
        "render",
        "render distance {} chunks, supersampling {}, frame cap {}",
        gui.options.render_distance,
        if gui.options.antialiasing {
            "on"
        } else {
            "off"
        },
        if cap >= crate::gui::MAX_FPS_UNLIMITED {
            "unlimited".to_string()
        } else {
            format!("{cap} fps")
        },
    );
    crate::log_info!(
        "render",
        "pipeline: {} packets, {} columns received ({} with undecodable sections, {} swept), \
         {} lit ({} light jobs dropped), {} mesh jobs, {} sections meshed ({} panicked, {} \
         columns queued again, {} left unbuilt, {} meshed before a neighbour), {} uploaded",
        c[crate::diag::Stat::ChunkPacketsSeen],
        c[crate::diag::Stat::ChunksReceived],
        c[crate::diag::Stat::ChunkDecodeFailed],
        c[crate::diag::Stat::ChunksSwept],
        c[crate::diag::Stat::ColumnsLit],
        c[crate::diag::Stat::LightJobsDropped],
        c[crate::diag::Stat::MeshJobs],
        c[crate::diag::Stat::SectionsMeshed],
        c[crate::diag::Stat::MeshPanics],
        c[crate::diag::Stat::MeshRequeued],
        c[crate::diag::Stat::MeshGaveUp],
        c[crate::diag::Stat::MeshedWithoutNeighbours],
        c[crate::diag::Stat::SectionsUploaded],
    );
    *frames = 0;
    *since = 0.0;
}

#[cfg(all(feature = "budget", not(target_arch = "wasm32")))]
pub(super) fn budget_frame_first() {
    crate::diag::budget::frame_first();
}

#[cfg(feature = "budget")]
pub(super) fn budget_frame_start(
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<crate::renderer::framerate::FramerateLimitTracker>,
) {
    crate::diag::budget::frame_start();
    let cap = tracker.limit(&gui, view.in_world);
    let period = if cap == 0 || cap >= crate::gui::MAX_FPS_UNLIMITED {
        0
    } else {
        1_000_000 / u64::from(cap)
    };
    crate::diag::budget::set_frame_period(period);
}

#[cfg(feature = "budget")]
#[derive(bevy::ecs::schedule::ScheduleLabel, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum BudgetBoundary {
    PreUpdate,
    Fixed,
    Update,
    PostUpdate,
    Last,
}

#[cfg(feature = "budget")]
pub(super) fn budget_frame_end(gate: Res<FrameGate>) {
    crate::diag::budget::frame_end(gate.render);
}

#[cfg(all(feature = "budget", not(target_arch = "wasm32")))]
pub(super) fn budget_render_handoff() {
    crate::diag::budget::render_handoff();
}

#[cfg(feature = "budget")]
pub(super) fn report_render_spans(
    diagnostics: Res<bevy::diagnostic::DiagnosticsStore>,
    mut last: Local<Option<Instant>>,
) {
    let now = Instant::now();
    if last.is_some_and(|at| now.duration_since(at) < Duration::from_secs(1)) {
        return;
    }
    *last = Some(now);

    for (suffix, label) in [("/elapsed_cpu", "cpu"), ("/elapsed_gpu", "gpu")] {
        let mut spans: Vec<(String, f64)> = diagnostics
            .iter()
            .filter_map(|diagnostic| {
                let path = diagnostic.path().as_str();
                let node = path.strip_prefix("render/")?.strip_suffix(suffix)?;
                Some((node.to_owned(), diagnostic.smoothed()?))
            })
            .collect();
        if spans.is_empty() {
            continue;
        }
        let total: f64 = spans.iter().map(|(_, ms)| ms).sum();
        spans.sort_by(|a, b| b.1.total_cmp(&a.1));
        spans.truncate(8);
        let line = spans
            .iter()
            .map(|(node, ms)| format!("{node} {ms:.3}"))
            .collect::<Vec<_>>()
            .join("  ");
        crate::log_info!("render", "graph {label} total {total:.2} ms | {line}");
    }
}

#[cfg(feature = "budget")]
pub(super) fn budget_post_start() {
    crate::diag::budget::post_start();
}

#[cfg(feature = "budget")]
pub(crate) fn budget_post_end() {
    crate::diag::budget::post_end();
}

#[cfg(feature = "budget")]
pub(super) fn budget_render_begin() {
    crate::diag::budget::render_begin();
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_upload() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Upload);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_views() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Views);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_views_after() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Views);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_acquire() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Acquire);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_prepare() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Prepare);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_graph() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Graph);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_submit() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Submit);
}

#[cfg(feature = "budget")]
pub(super) fn budget_mark_present() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Present);
}

#[cfg(feature = "budget")]
pub(super) fn budget_render_end() {
    crate::diag::budget::render_end();
}

#[cfg(feature = "budget")]
pub(super) fn budget_count_render_work(
    opaque: Res<
        bevy::render::render_phase::ViewBinnedRenderPhases<bevy::core_pipeline::core_3d::Opaque3d>,
    >,
    alpha_mask: Res<
        bevy::render::render_phase::ViewBinnedRenderPhases<
            bevy::core_pipeline::core_3d::AlphaMask3d,
        >,
    >,
    transparent: Res<
        bevy::render::render_phase::ViewSortedRenderPhases<
            bevy::core_pipeline::core_3d::Transparent3d,
        >,
    >,
) {
    fn binned<I: bevy::render::render_phase::BinnedPhaseItem>(
        phases: &bevy::render::render_phase::ViewBinnedRenderPhases<I>,
    ) -> usize {
        phases
            .values()
            .map(|phase| {
                phase.batchable_meshes.len()
                    + phase
                        .unbatchable_meshes
                        .values()
                        .map(|bin| bin.entities.len())
                        .sum::<usize>()
                    + phase
                        .non_mesh_items
                        .values()
                        .map(|bin| bin.entities.len())
                        .sum::<usize>()
            })
            .sum()
    }

    let items = binned(&opaque)
        + binned(&alpha_mask)
        + transparent
            .values()
            .map(|phase| phase.items.len())
            .sum::<usize>();
    crate::diag::budget::note_render_work(opaque.len(), items);
}

pub(super) fn trace_reextracted_meshes(
    mut events: MessageReader<AssetEvent<Mesh>>,
    meshes: Res<Assets<Mesh>>,
    holders: Query<(
        Entity,
        AnyOf<(&Mesh3d, &crate::renderer::entity_material::EntityMesh)>,
        Option<&Name>,
    )>,
    mut reported: Local<HashSet<AssetId<Mesh>>>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = event else {
            continue;
        };
        let Some(mesh) = meshes.get(*id) else {
            continue;
        };
        if mesh.asset_usage != RenderAssetUsages::RENDER_WORLD {
            continue;
        }
        if mesh.try_attribute_option(Mesh::ATTRIBUTE_POSITION).is_ok() {
            continue;
        }
        if !reported.insert(*id) {
            continue;
        }
        let held_by = holders
            .iter()
            .find(|(_, (bevys, ours), _)| {
                bevys
                    .map(|mesh| mesh.0.id())
                    .or(ours.map(|mesh| mesh.0.id()))
                    == Some(*id)
            })
            .map(|(entity, _, name)| {
                format!("{entity:?} ({})", name.map_or("unnamed", |n| n.as_str()))
            })
            .unwrap_or_else(|| "no entity".to_string());
        crate::log_warn!(
            "render",
            "mesh {:?} on {held_by} ({:?}) is being asked to extract twice; its data \
             was already taken, so it will not be uploaded and has stopped drawing.",
            id,
            mesh.primitive_topology()
        );
    }
}

pub(super) fn auto_harness(
    time: Res<Time<bevy::time::Real>>,
    mut angles: ResMut<CameraAngles>,
    shared: Res<Shared>,
    mut cfg: Local<Option<(f32, Option<u64>)>>,
    mut exit: bevy::ecs::message::MessageWriter<bevy::app::AppExit>,
) {
    let (look, quit_at) = *cfg.get_or_insert_with(|| {
        (
            std::env::var("MC_AUTO_LOOK")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0),
            std::env::var("MC_EXIT_AFTER_MS")
                .ok()
                .and_then(|v| v.parse().ok()),
        )
    });
    if let Some(q) = quit_at
        && time.elapsed().as_millis() as u64 >= q
    {
        exit.write(bevy::app::AppExit::Success);
    }
    if look == 0.0 {
        return;
    }
    angles.yaw += look * time.delta_secs();
    let mut s = shared.0.lock().unwrap();
    s.camera_yaw = angles.yaw;
    s.camera_pitch = angles.pitch;
}

#[cfg_attr(
    not(feature = "profiling"),
    allow(
        dead_code,
        reason = "read only by dump_flamegraph's profiling-gated body"
    )
)]
#[derive(Default)]
pub(super) struct AutoProf {
    inited: bool,
    pub(super) at: Vec<u64>,
    fired: usize,
    pub(super) tag: String,
    pub(super) pending: String,
}

pub(super) fn dump_flamegraph(
    keys: Res<ButtonInput<KeyCode>>,
    mut auto: Local<AutoProf>,
    time: Res<Time<bevy::time::Real>>,
) {
    #[cfg(feature = "profiling")]
    {
        let mut path_owned = String::from("flamegraph.html");
        if !auto.inited {
            auto.inited = true;
            auto.tag = std::env::var("MC_PROF_TAG").unwrap_or_else(|_| "cap".into());
            if let Ok(v) = std::env::var("MC_PROF_AT") {
                auto.at = v
                    .split(',')
                    .filter_map(|x| x.trim().parse::<u64>().ok())
                    .collect();
                auto.at.sort_unstable();
            }
        }
        let elapsed_ms = time.elapsed().as_millis() as u64;
        let mut auto_fire = false;
        if auto.fired < auto.at.len() && elapsed_ms >= auto.at[auto.fired] {
            let at = auto.at[auto.fired];
            auto.fired += 1;
            auto.pending = format!("flame_{}_{}.html", auto.tag, at);
            auto_fire = true;
        }
        if !auto.pending.is_empty() {
            path_owned = auto.pending.clone();
        }
        let path: &str = &path_owned;
        if keys.just_pressed(KeyCode::F9) || auto_fire {
            let window = crate::diag::profiling::window();
            crate::diag::profiling::arm(window);
            let _ = crate::diag::thread_cpu();
            crate::log_info!("prof", "capturing {} ms", window.as_millis());
        }
        if crate::diag::profiling::capture_elapsed() {
            let cpu = crate::diag::thread_cpu();
            for t in cpu.iter().take(8) {
                crate::log_info!("prof", "cpu {:>6.1}%  {}", t.percent, t.name);
            }
            match crate::diag::profiling::dump_html(path, &cpu) {
                Ok(()) => crate::log_info!("prof", "wrote {path}"),
                Err(e) => crate::log_error!("prof", "failed to write {path}: {e}"),
            }
            auto.pending.clear();
        }
    }
    #[cfg(not(feature = "profiling"))]
    let _ = (&mut *auto, &time);
    #[cfg(not(feature = "profiling"))]
    if keys.just_pressed(KeyCode::F9) {
        crate::log_warn!(
            "prof",
            "F9 pressed but this build has no --features profiling"
        );
    }
}

pub(super) fn toggle_prof_overlay(
    keys: Res<ButtonInput<KeyCode>>,
    mut visible: ResMut<ProfVisible>,
    shared: ResMut<Shared>,
    state: Res<crate::gui::GuiState>,
) {
    let Some(modifier) = state
        .keybinds
        .key(crate::gui::keybinds::Action::DebugModifier)
    else {
        return;
    };
    if keys.just_pressed(modifier) {
        visible.used_as_modifier = false;
    }
    if keys.pressed(modifier) && keys.get_just_pressed().any(|k| *k != modifier) {
        visible.used_as_modifier = true;
    }
    if !keys.just_released(modifier) {
        return;
    }
    if visible.used_as_modifier {
        visible.used_as_modifier = false;
        return;
    }
    visible.toggle(&shared);
}

impl ProfVisible {
    pub(crate) fn toggle(&mut self, shared: &Shared) {
        self.shown = !self.shown;
        if self.shown {
            shared.0.lock().unwrap().profiling.reset_peaks();
        }
    }
}

pub(super) fn select_debug_page(
    keys: Res<ButtonInput<KeyCode>>,
    mut visible: ResMut<ProfVisible>,
    state: Res<crate::gui::GuiState>,
) {
    let held = state
        .keybinds
        .key(crate::gui::keybinds::Action::DebugModifier)
        .is_some_and(|modifier| keys.pressed(modifier));
    if !held {
        return;
    }
    const PAGES: [(KeyCode, crate::gui::hud::DebugPage); 8] = [
        (KeyCode::Digit1, crate::gui::hud::DebugPage::Overview),
        (KeyCode::Digit2, crate::gui::hud::DebugPage::Performance),
        (KeyCode::Digit3, crate::gui::hud::DebugPage::World),
        (KeyCode::Digit4, crate::gui::hud::DebugPage::Network),
        (KeyCode::Digit5, crate::gui::hud::DebugPage::Workers),
        (KeyCode::Digit6, crate::gui::hud::DebugPage::Memory),
        (KeyCode::Digit7, crate::gui::hud::DebugPage::Location),
        (KeyCode::Digit0, crate::gui::hud::DebugPage::Help),
    ];
    for (key, page) in PAGES {
        if keys.just_pressed(key) {
            visible.page = page;
            visible.shown = true;
        }
    }
}
