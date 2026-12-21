use crate::platform::time::Instant;
use bevy::platform::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bevy::asset::RenderAssetUsages;
use bevy::camera::ClearColorConfig;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::light::cluster::{ClusterConfig, GlobalClusterSettings};
use bevy::math::DVec3;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use bevy::window::{CursorGrabMode, CursorOptions, PrimaryWindow};

use super::input::{
    CameraAngles, CameraView, VehicleTurnSpread, apply_gui_nav, apply_server_look,
    apply_vehicle_look, bot_movement_input, debug_spectate, flight_toggle_input, freecam_movement,
    fullscreen_key, handle_hotbar_keys, handle_hotbar_scroll, handle_keybinds, handle_mouse_input,
    handle_spectator_action_key, handle_spectator_fly_speed_scroll, mouse_look,
    pause_on_lost_focus, reload_all_chunks, toggle_advanced_tooltips, toggle_chunk_borders,
    toggle_freecam, toggle_screen, toggle_third_person, web_pointer_lock, window_focus_cursor,
};
use super::overlays::{
    BlockOutline, BlockOutlineMarker, BreakOverlay, BreakOverlayMarker, ChunkBorderMarker,
    ChunkBorderOverlay, LineMaterial, chunk_border_mesh, crumbling_mesh, outline_mesh,
    update_block_outline, update_break_overlay, update_chunk_borders,
};

const SKY_COLOR: Color = Color::srgb(0.753, 0.847, 1.0);

pub const VANILLA_FOV_DEGREES: f32 = 70.0;

pub const WORLD_NEAR: f32 = 0.05;

use super::frame_view::{FrameView, FrameViewSystems};
use super::terrain_pool::{TerrainOp, TerrainOps};
use super::visgraph::VisibilitySet;
use super::{AppState, PendingSection};
use crate::session::SharedMutex;
use crate::session::SharedState;

#[derive(Resource)]
pub struct Shared(pub Arc<SharedMutex>);

#[derive(Component)]
pub struct WorldCamera;

#[derive(Resource)]
pub struct ChunkMaterial(pub Handle<StandardMaterial>);

#[derive(Resource)]
#[allow(
    dead_code,
    reason = "resource holds the handle that keeps the asset alive"
)]
pub struct WaterMaterial(pub Handle<StandardMaterial>);

#[derive(Resource)]
pub struct LightmapState {
    flicker: f32,
    flicker_tick: u64,
    boss_tick: u64,
    flicker_rng: crate::util::javarandom::JavaRandom,
    boss_darkening: [f32; 2],
    water_vision_time: i32,
    water_vision_epoch: u32,
    pub water_vision: f32,
    #[cfg(feature = "audio")]
    eye_in_water: bool,
    pub current: super::lightmap::State,
    texels: Vec<u8>,
}

impl Default for LightmapState {
    fn default() -> Self {
        LightmapState {
            flicker: 0.0,
            flicker_tick: 0,
            boss_tick: 0,
            flicker_rng: crate::util::javarandom::JavaRandom::new(0),
            texels: Vec::new(),
            boss_darkening: [0.0; 2],
            water_vision_time: 0,
            water_vision_epoch: 0,
            water_vision: 0.0,
            #[cfg(feature = "audio")]
            eye_in_water: false,
            current: Default::default(),
        }
    }
}

fn update_environment(
    view: Res<FrameView>,
    mut env: ResMut<super::environment::Environment>,
    time: Res<Time>,
    gui: Res<crate::gui::GuiState>,
) {
    crate::prof_span!("render:update_environment");
    let ticks = view.day_ticks;
    let eye = view.tick_eye();

    let dim = super::dimension::current();
    let bases = super::environment::Bases::for_dimension(dim);
    let layer = view
        .biome
        .unwrap_or_else(|| super::environment::BiomeLayer::from(&bases));
    let delta_ticks = time.delta_secs() * 20.0;
    env.resolve(
        dim,
        ticks,
        &layer,
        gui.options.view_chunks() as i32,
        delta_ticks,
        || super::lightmap::levels_at(eye).1 as f32,
        crate::client::envprobe::camera_has_precipitation(),
        view.sky_flash && !gui.options.hide_lightning_flashes,
    );
}

pub(crate) fn update_lightmap(
    env: Res<super::environment::Environment>,
    view: Res<FrameView>,
    mut pixels: ResMut<super::terrain::LightmapPixels>,
    mut state: ResMut<LightmapState>,
    gui: Res<crate::gui::GuiState>,
) {
    crate::prof_span!("render:update_lightmap");
    let tick = view.ticks;
    let behind = tick.wrapping_sub(state.flicker_tick).min(20);
    let boss_behind = view.world_ticks.wrapping_sub(state.boss_tick).min(20);
    state.boss_tick = view.world_ticks;
    for _ in 0..boss_behind {
        state.boss_darkening[0] = state.boss_darkening[1];
        state.boss_darkening[1] =
            super::lightmap::tick_boss_darkening(state.boss_darkening[1], view.boss_darken);
    }
    let eye_in_water = {
        let [x, y, z] = view.tick_eye();
        crate::util::block_model::eye_fluid_at(x, y, z)
            == Some(crate::util::block_model::EyeFluid::Water)
    };
    #[cfg(feature = "audio")]
    {
        state.eye_in_water = eye_in_water;
    }
    let spectator = view.gamemode == crate::session::Gamemode::Spectator;
    if state.water_vision_epoch != view.health_epoch {
        state.water_vision_epoch = view.health_epoch;
        state.water_vision_time = 0;
    }
    for _ in 0..behind {
        let rng = &mut state.flicker_rng;
        let noise = [rng.next_f32(), rng.next_f32(), rng.next_f32()];
        state.flicker = super::lightmap::tick_flicker(state.flicker, noise);
        state.water_vision_time =
            super::lightmap::tick_water_vision(state.water_vision_time, eye_in_water, spectator);
    }
    state.flicker_tick = tick;

    let gamma = gui.options.gamma as f32 / 100.0;
    let dim = super::dimension::current();
    let mut lm = super::lightmap::State::sample(dim, &env.sky, state.flicker, gamma);
    if env.sky_flash {
        lm.sky_factor = 1.0;
    }
    if dim == super::dimension::Dimension::End
        && !gui.options.hide_lightning_flashes
        && !view
            .no_render
            .has(crate::modules::no_render::Part::Lightning)
    {
        let intensity = super::endflash::at(view.end_ticks).intensity;
        lm.sky_factor += if view.boss_fog {
            intensity / 3.0
        } else {
            intensity
        };
    }
    let [boss_prev, boss] = state.boss_darkening;
    state.water_vision = super::lightmap::water_vision(state.water_vision_time, eye_in_water);
    lm.apply_effects(&super::lightmap::Effects {
        night_vision: view.night_vision,
        water_vision: state.water_vision,
        conduit_power: view.conduit_power,
        darkness: view.darkness,
        darkness_age: view.local.age_ticks - (view.partial + view.world_partial),
        boss_darkening: if view.no_render.has(crate::modules::no_render::Part::BossSky) {
            0.0
        } else {
            boss_prev + (boss - boss_prev) * view.world_partial
        },
    });
    if crate::modules::fullbright::night_vision() {
        lm.night_vision_factor = 1.0;
        lm.night_vision_color = [1.0; 3];
    }
    if state.current == lm && !pixels.data.is_empty() {
        return;
    }
    state.current = lm;
    let state = &mut *state;
    super::lightmap::write_image_data(&lm, &mut state.texels);
    if pixels.data != state.texels {
        std::mem::swap(&mut pixels.data, &mut state.texels);
    }
}

#[derive(Resource)]
pub struct ChunkIndex {
    columns: HashMap<(i32, i32), Column>,
    free_slots: Vec<u32>,
    next_slot: u32,
    assigned: Vec<u32>,
    assigned_base: u64,
    generation: u64,
    y_lo: i32,
    y_hi: i32,
}

impl Default for ChunkIndex {
    fn default() -> Self {
        Self {
            columns: HashMap::new(),
            free_slots: Vec::new(),
            next_slot: 0,
            assigned: Vec::new(),
            assigned_base: 0,
            generation: 0,
            y_lo: i32::MAX,
            y_hi: i32::MIN,
        }
    }
}

#[derive(Default)]
struct Column {
    sections: HashMap<i32, SectionSlot>,
    #[cfg_attr(not(lua_mods), allow(dead_code))]
    complete: bool,
}

#[derive(Clone, Copy)]
pub struct SectionSlot {
    pub slots: [Option<u32>; 2],
    pub vis: VisibilitySet,
    pub fade_start: u32,
}

pub const LAYER_OPAQUE: usize = 0;
pub const LAYER_WATER: usize = 1;

impl Default for SectionSlot {
    fn default() -> Self {
        Self {
            slots: [None, None],
            vis: VisibilitySet::all(),
            fade_start: 0,
        }
    }
}

impl ChunkIndex {
    pub fn next_slot(&self) -> u32 {
        self.next_slot
    }

    pub fn store_section(
        &mut self,
        cx: i32,
        cz: i32,
        sec_y: i32,
        vis: VisibilitySet,
        meshes: [super::mesh::MeshBuf; 2],
        ops: &TerrainOps,
    ) {
        let origin = [cx * 16, sec_y, cz * 16];
        let Self {
            columns,
            free_slots,
            next_slot,
            assigned,
            assigned_base,
            generation,
            y_lo,
            y_hi,
        } = self;
        *y_lo = (*y_lo).min(sec_y);
        *y_hi = (*y_hi).max(sec_y + 16);
        let entry = columns
            .entry((cx, cz))
            .or_default()
            .sections
            .entry(sec_y)
            .or_insert_with(|| SectionSlot {
                fade_start: super::terrain_pool::fade_clock(),
                ..SectionSlot::default()
            });
        entry.vis = vis;
        let fade_start = entry.fade_start;

        for (layer, mesh) in meshes.into_iter().enumerate() {
            let held = entry.slots[layer];
            if mesh.is_empty() {
                if let Some(slot) = held {
                    ops.push(TerrainOp::Free { slot });
                    free_slots.push(slot);
                }
                entry.slots[layer] = None;
                continue;
            }
            let slot = match held.or_else(|| free_slots.pop()) {
                Some(slot) => slot,
                None => {
                    let slot = *next_slot;
                    *next_slot += 1;
                    slot
                }
            };
            if held.is_none() {
                assigned.push(slot);
                if assigned.len() > *next_slot as usize {
                    let cut = assigned.len() / 2;
                    assigned.drain(..cut);
                    *assigned_base += cut as u64;
                }
            }
            ops.push(TerrainOp::Upload {
                slot,
                origin,
                water: layer == LAYER_WATER,
                mesh,
                fade_start,
            });
            entry.slots[layer] = Some(slot);
        }
        *generation += 1;
    }

    pub fn assigned_mark(&self) -> u64 {
        self.assigned_base + self.assigned.len() as u64
    }

    pub fn assigned_since(&self, mark: u64) -> Option<&[u32]> {
        let start = mark.checked_sub(self.assigned_base)?;
        self.assigned.get(start as usize..)
    }

    pub fn section_compiled_and_visible(&self, cx: i32, cz: i32, sec_y: i32, fade_ms: u32) -> bool {
        self.columns
            .get(&(cx, cz))
            .and_then(|column| column.sections.get(&sec_y))
            .is_some_and(|section| {
                let now = super::terrain_pool::fade_clock();
                super::terrain_pool::section_visibility(section.fade_start, now, fade_ms) >= 0.3
            })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn mark_complete(&mut self, key: (i32, i32)) {
        self.columns.entry(key).or_default().complete = true;
    }

    #[cfg(lua_mods)]
    pub fn column_complete(&self, cx: i32, cz: i32) -> bool {
        self.columns.get(&(cx, cz)).is_some_and(|c| c.complete)
    }

    #[cfg(seed_lod)]
    pub fn complete_columns(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.columns
            .iter()
            .filter(|(_, c)| c.complete)
            .map(|(&key, _)| key)
    }

    pub fn len(&self) -> usize {
        self.columns.values().map(|c| c.sections.len()).sum()
    }

    pub fn y_range(&self) -> (i32, i32) {
        if self.y_lo > self.y_hi {
            return (0, 0);
        }
        (self.y_lo - 16, self.y_hi + 16)
    }

    pub fn sections(&self) -> impl Iterator<Item = ((i32, i32, i32), SectionSlot)> + '_ {
        self.columns.iter().flat_map(|(&(cx, cz), column)| {
            column
                .sections
                .iter()
                .map(move |(&sec_y, slot)| ((cx, sec_y, cz), *slot))
        })
    }

    pub fn clear(&mut self, ops: &TerrainOps) {
        ops.push(TerrainOp::ClearAll);
        self.columns.clear();
        self.free_slots.clear();
        self.next_slot = 0;
        self.assigned_base += self.assigned.len() as u64 + 1;
        self.assigned.clear();
        self.y_lo = i32::MAX;
        self.y_hi = i32::MIN;
        self.generation += 1;
    }

    pub fn drop_column(&mut self, key: (i32, i32), ops: &TerrainOps) {
        let Some(column) = self.columns.remove(&key) else {
            return;
        };
        for slot in column.sections.values().flat_map(|s| s.slots).flatten() {
            ops.push(TerrainOp::Free { slot });
            self.free_slots.push(slot);
        }
        self.generation += 1;
    }
}

#[derive(Resource)]
pub struct AssetsReady;

#[derive(Resource)]
pub struct BlockAtlasHandle(pub Handle<Image>);

#[derive(Resource)]
struct PendingAtlas(Image);

#[derive(Resource, Default)]
pub(crate) struct ProfVisible {
    shown: bool,
    used_as_modifier: bool,
    page: crate::gui::hud::DebugPage,
}

const FPS_WINDOW_MS: f32 = 500.0;

#[derive(Default)]
struct FpsWindow {
    ms: f32,
    frames: u32,
    shown: f32,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct RendererSetup;

fn setup(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    #[cfg(feature = "click_gui")] mut esp_materials: ResMut<
        Assets<crate::renderer::esp_material::EspMaterial>,
    >,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut cursor_opts: Query<&mut CursorOptions, With<PrimaryWindow>>,
    mut pending_atlas: ResMut<PendingAtlas>,
    start_screen: Res<crate::gui::render::StartScreen>,
) {
    let atlas = images.add(std::mem::take(&mut pending_atlas.0));
    commands.remove_resource::<PendingAtlas>();
    commands.insert_resource(BlockAtlasHandle(atlas.clone()));
    let chunk_material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(atlas.clone()),
        perceptual_roughness: 0.95,
        unlit: true,
        alpha_mode: AlphaMode::Mask(0.1),
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(ChunkMaterial(chunk_material));

    let water_material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(atlas.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.insert_resource(WaterMaterial(water_material));

    let lightmap = images.add(super::terrain::new_lightmap_image());
    commands.insert_resource(super::terrain_pool::TerrainParams {
        cutoff: if no_cutout() { 0.0 } else { 0.1 },
        ..default()
    });
    commands.insert_resource(super::terrain::LightmapPixels {
        image: lightmap.clone(),
        data: Vec::new(),
    });
    commands.insert_resource(super::terrain_pool::TerrainTextures {
        atlas: atlas.clone(),
        lightmap,
    });

    let break_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(2.0, 2.0, 2.0),
        base_color_texture: Some(atlas.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Multiply,
        ..default()
    });
    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        crumbling_mesh(
            &[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
            super::atlas::SpriteTile::PLACEHOLDER.uv_rect(super::AtlasGrid { cols: 1, rows: 1 }),
        ),
        break_mat.clone(),
        BreakOverlayMarker,
    );
    commands.insert_resource(BreakOverlay {
        pool: vec![(entity, mesh)],
        material: break_mat,
        shown: None,
    });

    let outline_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.0, 0.0, 0.0, 0.4),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        outline_mesh(&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]),
        outline_mat,
        BlockOutlineMarker,
    );
    commands.insert_resource(BlockOutline {
        entity,
        mesh,
        shown: None,
    });

    let chunk_border_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    });
    let (entity, mesh) = spawn_overlay(
        &mut commands,
        &mut meshes,
        chunk_border_mesh(-64.0, 320.0, -64.0),
        chunk_border_mat.clone(),
        ChunkBorderMarker,
    );
    commands.insert_resource(LineMaterial(chunk_border_mat));
    commands.insert_resource(ChunkBorderOverlay {
        entity,
        mesh,
        shown: None,
    });

    #[cfg(feature = "click_gui")]
    {
        let esp_mat = esp_materials.add(crate::renderer::esp_material::EspMaterial::default());
        let (entity, mesh) = spawn_overlay(
            &mut commands,
            &mut meshes,
            super::overlays::empty_esp_mesh(),
            esp_mat,
            super::overlays::EspMarker,
        );
        commands.insert_resource(super::overlays::EspOverlay {
            entity,
            mesh,
            shown: None,
        });
    }
    #[cfg(feature = "click_gui")]
    {
        use crate::renderer::esp_material::EspMaterial;
        let mut spawn = |through: bool| {
            spawn_overlay(
                &mut commands,
                &mut meshes,
                super::overlays::empty_esp_mesh(),
                esp_materials.add(EspMaterial {
                    through,
                    ..EspMaterial::default()
                }),
                super::overlays::WorldDrawMarker,
            )
        };
        let tested = spawn(false);
        let through = spawn(true);
        let path = (spawn(false), spawn(true));
        commands.insert_resource(super::overlays::WorldDrawOverlay {
            tested,
            through,
            shown: None,
        });
        commands.insert_resource(super::overlays::TrajectoryOverlay {
            tested: path.0,
            through: path.1,
            shown: false,
        });
    }
    #[cfg(feature = "click_gui")]
    {
        use crate::renderer::esp_material::EspMaterial;
        let material = esp_materials.add(EspMaterial::default());
        let boxes = spawn_overlay(
            &mut commands,
            &mut meshes,
            super::overlays::empty_esp_mesh(),
            material.clone(),
            super::overlays::PlayerEspMarker,
        );
        let tracers = spawn_overlay(
            &mut commands,
            &mut meshes,
            super::overlays::empty_esp_lines(),
            material,
            super::overlays::PlayerEspMarker,
        );
        commands.insert_resource(super::overlays::PlayerEspOverlay {
            boxes,
            tracers,
            shown: false,
            empty: false,
        });
    }
    #[cfg(lua_mods)]
    commands.insert_resource(super::ghosts::Ghosts::default());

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
        super::terrain_pool::TerrainView,
        Camera3d::default(),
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
        RenderLayers::from_layers(&[0, super::hand::HAND_LAYER]),
        Projection::Perspective(PerspectiveProjection {
            fov: VANILLA_FOV_DEGREES.to_radians(),
            near: WORLD_NEAR,
            #[cfg(seed_lod)]
            far: 8192.0,
            ..default()
        }),
        DistanceFog {
            color: SKY_COLOR,
            falloff: FogFalloff::Linear {
                start: 96.0,
                end: 160.0,
            },
            ..default()
        },
        Transform::from_xyz(0.0, 64.0, 0.0),
        no_indirect_drawing(),
    ));
}

fn take_budgeted(
    queue: &mut std::collections::VecDeque<PendingSection>,
    verts: &mut usize,
    sections: &mut usize,
) -> Vec<PendingSection> {
    if queue.is_empty() || *verts == 0 || *sections == 0 {
        return Vec::new();
    }
    let mut room = 0usize;
    let mut charged = 0usize;
    for sec in queue.iter() {
        room += 1;
        let n = sec.opaque.verts.len() + sec.water.verts.len();
        if n == 0 {
            continue;
        }
        charged += 1;
        let over = n >= *verts;
        *verts = verts.saturating_sub(n);
        if over || charged >= *sections {
            break;
        }
    }
    *sections -= charged.min(*sections);
    queue.drain(..room).collect()
}

#[derive(Debug, Clone, Copy)]
struct UploadPacer {
    scale: f32,
    baseline_ms: f32,
    last_admitted: usize,
    carried_ms: f32,
    last_rendered: bool,
}

impl Default for UploadPacer {
    fn default() -> Self {
        UploadPacer {
            scale: 1.0,
            baseline_ms: 0.0,
            last_admitted: 0,
            carried_ms: 0.0,
            last_rendered: true,
        }
    }
}

impl UploadPacer {
    const MIN_SCALE: f32 = 0.125;
    const IGNORE_MS: f32 = 500.0;

    fn slow_ms(&self) -> f32 {
        self.baseline_ms * 1.5 + 4.0
    }

    fn fast_ms(&self) -> f32 {
        self.baseline_ms * 1.2 + 2.0
    }

    fn learn(&mut self, frame_ms: f32) {
        let rate = if frame_ms < self.baseline_ms {
            0.5
        } else {
            0.1
        };
        self.baseline_ms += (frame_ms - self.baseline_ms) * rate;
    }

    fn observe(&mut self, tick_ms: f32, rendered: bool) {
        let described_rendered = std::mem::replace(&mut self.last_rendered, rendered);
        if !described_rendered {
            self.carried_ms += tick_ms;
            return;
        }
        let frame_ms = tick_ms + std::mem::take(&mut self.carried_ms);
        let uploaded = std::mem::take(&mut self.last_admitted) > 0;
        if !(frame_ms > 0.0 && frame_ms < Self::IGNORE_MS) {
            return;
        }
        if self.baseline_ms == 0.0 {
            self.baseline_ms = frame_ms;
            return;
        }
        if !uploaded {
            self.learn(frame_ms);
            return;
        }
        if frame_ms < self.baseline_ms
            || (self.scale <= Self::MIN_SCALE && frame_ms >= self.fast_ms())
        {
            self.learn(frame_ms);
        }
        if frame_ms > self.slow_ms() {
            self.scale = (self.scale * 0.5).max(Self::MIN_SCALE);
        } else if frame_ms < self.fast_ms() {
            self.scale = (self.scale * 1.25).min(1.0);
        }
    }

    fn scaled(&self, verts: usize, sections: usize) -> (usize, usize) {
        let scale = |n: usize| ((n as f32 * self.scale) as usize).max(1);
        (scale(verts), scale(sections))
    }

    fn admitted(&mut self, verts: usize) {
        self.last_admitted += verts;
    }
}

fn mesh_on_render_thread(mut scratch: Local<crate::client::worker::Scratch>) {
    if crate::client::mesh_worker::active() {
        return;
    }
    {
        #[cfg(feature = "budget")]
        let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Light);
        crate::lighting::level::pump();
    }
    let Some(queue) = crate::CHUNK_Q.get() else {
        return;
    };
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Mesh);
    crate::client::worker::drain_on_caller(queue, &mut scratch);
}

fn place_camera(
    view: &FrameView,
    camera: &CameraView,
    angles: &CameraAngles,
    origin: &mut super::RenderOrigin,
    transform: &mut Transform,
    last_zoom: &mut f32,
) {
    if camera.free() {
        let eye = camera.free_eye();
        crate::modules::freecam::publish_eye(eye.to_array(), angles.yaw, angles.pitch);
        origin.follow(eye);
        transform.translation = origin.to_render(eye);
        transform.rotation = angles.rotation();
        return;
    }
    let spectated_angles = view.spectate.map(|s| {
        let (yaw, pitch) = crate::modules::sent::Look {
            yaw: s.y_rot,
            pitch: s.x_rot,
        }
        .camera();
        CameraAngles::of(yaw, pitch)
    });
    let angles = &spectated_angles.unwrap_or_else(|| angles.drawn());
    let (feet, sleeping, bed_orientation, camera_distance) = match view.spectate {
        Some(s) => (s.feet, s.sleeping, s.bed_orientation, s.camera_distance),
        None => (
            local_camera_feet(view),
            view.sleeping,
            view.bed_orientation,
            view.camera_distance,
        ),
    };
    let [ix, iy, iz] = feet;
    let eye_world = DVec3::new(ix, iy + f64::from(view.camera_eye_height), iz);
    origin.follow(eye_world);
    let eye = origin.to_render(eye_world);
    if camera.third_person() {
        let rotation = if camera.mirrored() {
            Quat::from_rotation_y((angles.yaw + 180.0).to_radians())
                * Quat::from_rotation_x((-angles.pitch).to_radians())
        } else {
            angles.rotation()
        };
        let back = -(rotation * Vec3::NEG_Z);
        let entity = match view.spectate {
            Some(s) => azalea::physics::clip::ClipEntity {
                bottom: s.feet[1],
                descending: false,
            },
            None => azalea::physics::clip::ClipEntity {
                bottom: view.player_pos[1],
                descending: view.descending,
            },
        };
        if let Some(zoom) = max_zoom(eye_world, back.as_dvec3(), camera_distance, entity) {
            *last_zoom = zoom;
        }
        let zoom = last_zoom.min(camera_distance);
        transform.translation = eye + back * zoom;
        transform.rotation = rotation;
    } else if sleeping {
        let mc_yaw = match bed_orientation {
            Some(dir) => dir.to_y_rot() - 180.0,
            None => 0.0,
        };
        let bevy_yaw = -mc_yaw - 180.0;
        transform.translation = eye + Vec3::Y * SLEEPING_CAMERA_NUDGE;
        transform.rotation = Quat::from_rotation_y(bevy_yaw.to_radians());
    } else {
        transform.translation = eye;
        transform.rotation = angles.rotation();
    }
}

fn local_camera_feet(view: &FrameView) -> [f64; 3] {
    if view.cart_camera
        && let Some(ride) = &view.cart_ride
        && let Some(at) = ride.view.sample(view.partial)
    {
        return std::array::from_fn(|i| at.pos[i] + (view.player_pos[i] - ride.pos[i]));
    }
    view.player_lerp
}

const CAMERA_CLIP_SPREAD: f64 = 0.1;

fn max_zoom(
    eye: DVec3,
    back: DVec3,
    max: f32,
    entity: azalea::physics::clip::ClipEntity,
) -> Option<f32> {
    use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
    use azalea_core::position::Vec3 as AzVec3;

    let world = crate::client::tracking::current_world()
        .lock()
        .unwrap()
        .clone()?;
    let world = world.try_read()?;
    let az = |p: DVec3| AzVec3 {
        x: p.x,
        y: p.y,
        z: p.z,
    };
    let mut zoom = max;
    for i in 0..8u32 {
        let corner = |bit: u32| f64::from((i >> bit) & 1) * 2.0 - 1.0;
        let from = eye + DVec3::new(corner(0), corner(1), corner(2)) * CAMERA_CLIP_SPREAD;
        let to = from + back * f64::from(zoom);
        let hit = clip(
            &world.chunks,
            ClipContext {
                from: az(from),
                to: az(to),
                block_shape_type: BlockShapeType::Visual,
                fluid_pick_type: FluidPickType::None,
                held_item: azalea_registry::builtin::ItemKind::Air,
                entity: Some(entity),
            },
        );
        if !hit.miss {
            let at = DVec3::new(hit.location.x, hit.location.y, hit.location.z);
            let dist = at.distance(eye) as f32;
            if dist < zoom {
                zoom = dist;
            }
        }
    }
    Some(zoom)
}

fn poll_shared_state(
    shared: Res<Shared>,
    camera_view: Res<CameraView>,
    angles: Res<CameraAngles>,
    ops: Res<TerrainOps>,
    mut index: ResMut<ChunkIndex>,
    mut camera: Query<&mut Transform, With<WorldCamera>>,
    mut origin: ResMut<super::RenderOrigin>,
    mut last_poll_ms: Local<f32>,
    mut last_zoom: Local<f32>,
    mut dedup_seen: Local<HashSet<(i32, i32, i32)>>,
    mut dedup_keep: Local<Vec<bool>>,
    gui: Res<crate::gui::GuiState>,
    mut view: ResMut<FrameView>,
    real_time: Res<Time<bevy::time::Real>>,
    frame_gate: Res<FrameGate>,
    mut pacer: Local<UploadPacer>,
) {
    crate::prof_span!("render:poll_shared_state");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Poll);
    let poll_start = Instant::now();
    pacer.observe(real_time.delta_secs() * 1000.0, frame_gate.render);

    let lock_t0 = Instant::now();
    let mut state = shared.0.lock().unwrap();
    let lock_wait_ms = lock_t0.elapsed().as_secs_f32() * 1000.0;

    sync_bot_options(&mut state, &gui, &camera_view);
    view.fill(&state, true);
    let drawn = angles.drawn();
    view.camera_yaw += drawn.yaw - angles.yaw;
    view.camera_pitch += drawn.pitch - angles.pitch;
    if let Ok(mut transform) = camera.single_mut() {
        let mut moved = *origin;
        place_camera(
            &view,
            &camera_view,
            &angles,
            &mut moved,
            &mut transform,
            &mut last_zoom,
        );
        origin.set_if_neq(moved);
        view.camera_world = moved.to_world(transform.translation);
        view.camera_render = transform.translation;
        view.camera_rotation = transform.rotation;
        view.hurt_tilt =
            if camera_view.free() || view.no_render.has(crate::modules::no_render::Part::HurtCam) {
                Quat::IDENTITY
            } else {
                let local = &view.local;
                let strength = gui.options.damage_tilt as f32 / 100.0;
                super::anim::hurt_tilt(local.hurt_time, local.hurt_dir, local.death_time, strength)
            };
        transform.rotation *= view.hurt_tilt.inverse();
    }

    state.profiling.record_lock_wait(lock_wait_ms);
    if *last_poll_ms > 0.0 {
        state
            .profiling
            .record_poll(std::mem::take(&mut *last_poll_ms));
    }
    state.profiling.queue_depth =
        state.session.pending_chunks.len() + state.session.pending_edits.len();
    if let Some(q) = crate::CHUNK_Q.get() {
        q.set_backlog(state.session.pending_chunks.len() + state.session.pending_edits.len());
    }
    crate::client::mesh_worker::note_backlog(
        state.session.pending_chunks.len() + state.session.pending_edits.len(),
    );

    let unloaded: Vec<(i32, i32)> = std::mem::take(&mut state.session.unloaded_chunks);
    let clear_all = std::mem::take(&mut state.session.clear_chunks);

    if state.session.pending_chunks.is_empty()
        && state.session.pending_edits.is_empty()
        && state.session.meshed_columns.is_empty()
        && unloaded.is_empty()
        && !clear_all
    {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    const DEFAULT_VERT_BUDGET: usize = 30_000;
    #[cfg(not(target_arch = "wasm32"))]
    const DEFAULT_VERT_BUDGET: usize = 120_000;
    #[cfg(target_arch = "wasm32")]
    const DEFAULT_SECTION_BUDGET: usize = 24;
    #[cfg(not(target_arch = "wasm32"))]
    const DEFAULT_SECTION_BUDGET: usize = 128;
    static VERT_BUDGET: OnceLock<usize> = OnceLock::new();
    static SECTION_BUDGET: OnceLock<usize> = OnceLock::new();
    let max_verts = env_budget(&VERT_BUDGET, "MC_UPLOAD_VERTS", DEFAULT_VERT_BUDGET);
    let max_sections = env_budget(
        &SECTION_BUDGET,
        "MC_UPLOAD_SECTIONS",
        DEFAULT_SECTION_BUDGET,
    );
    const AWAITED_VERT_BUDGET: usize = 120_000;
    const AWAITED_SECTION_BUDGET: usize = 128;
    let (base_verts, base_sections) = (max_verts, max_sections);
    let awaited = view
        .player_section_ready
        .as_ref()
        .is_some_and(|ready| !ready.load(std::sync::atomic::Ordering::Relaxed));
    let (max_verts, max_sections) = if awaited {
        (
            max_verts.max(AWAITED_VERT_BUDGET),
            max_sections.max(AWAITED_SECTION_BUDGET),
        )
    } else {
        (max_verts, max_sections)
    };
    let (max_verts, max_sections) = if cfg!(target_arch = "wasm32") {
        let (verts, sections) = pacer.scaled(max_verts, max_sections);
        if awaited {
            (verts.max(base_verts), sections.max(base_sections))
        } else {
            (verts, sections)
        }
    } else {
        (max_verts, max_sections)
    };
    let mut verts = max_verts;
    let mut sections = max_sections;
    let mut pending = take_budgeted(&mut state.session.pending_edits, &mut verts, &mut sections);
    let streamed = take_budgeted(&mut state.session.pending_chunks, &mut verts, &mut sections);
    pacer.admitted(max_verts - verts);
    let session = &mut state.session;
    session.meshed_columns.taken(streamed.len());
    pending.extend(streamed);
    let mut complete = Vec::new();
    let edits_empty = session.pending_edits.is_empty();
    session.meshed_columns.resolve(edits_empty, &mut complete);
    drop(state);
    crate::log_debug!("render", "uploading {} sections", pending.len());

    crate::client::tracking::retain_loaded(&mut pending, |s| (s.chunk_x, s.chunk_z));
    if !complete.is_empty() {
        crate::client::tracking::retain_loaded(&mut complete, |&key| key);
    }

    if clear_all {
        index.clear(&ops);
    } else {
        for key in unloaded {
            index.drop_column(key, &ops);
        }
    }

    dedup_seen.clear();
    dedup_keep.clear();
    dedup_keep.extend(
        pending
            .iter()
            .rev()
            .map(|c| dedup_seen.insert((c.chunk_x, c.chunk_z, c.sec_y))),
    );
    dedup_keep.reverse();
    let mut next = 0;
    pending.retain(|_| {
        let keep = dedup_keep[next];
        next += 1;
        keep
    });

    {
        let _churn = crate::diag::alloc::scope(crate::diag::alloc::Site::Upload);
        for sec in pending {
            crate::client::worldsync::hidden::stored(
                (sec.chunk_x, sec.sec_y >> 4, sec.chunk_z),
                sec.opaque.hidden,
            );
            index.store_section(
                sec.chunk_x,
                sec.chunk_z,
                sec.sec_y,
                sec.vis,
                [sec.opaque, sec.water],
                &ops,
            );
            crate::diag::bump(crate::diag::Stat::SectionsUploaded);
        }
    }
    for key in complete {
        index.mark_complete(key);
    }

    *last_poll_ms = poll_start.elapsed().as_secs_f32() * 1000.0;
}

fn refresh_frame_view(
    shared: Res<Shared>,
    gui: Res<crate::gui::GuiState>,
    camera: Res<CameraView>,
    mut view: ResMut<FrameView>,
) {
    let mut state = shared.0.lock().unwrap();
    sync_bot_options(&mut state, &gui, &camera);
    view.fill(&state, false);
}

fn env_budget(lock: &'static OnceLock<usize>, name: &str, default: usize) -> usize {
    *lock.get_or_init(|| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(default)
    })
}

pub fn partial_ticks(state: &SharedState) -> f32 {
    state
        .session
        .last_tick_time
        .map(|t| (t.elapsed().as_secs_f32() / tick_secs()).min(1.0))
        .unwrap_or(0.0)
}

pub fn world_partial_ticks(state: &SharedState) -> f32 {
    if state.session.world_run.runs {
        partial_ticks(state)
    } else {
        1.0
    }
}

const TICK_SECS: f32 = 0.05;

#[inline]
fn tick_secs() -> f32 {
    #[cfg(feature = "replay")]
    if crate::replay::active() {
        return crate::replay::play::tick_secs();
    }
    TICK_SECS
}

pub(super) fn spawn_overlay<M: bevy::pbr::Material, K: Component>(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mesh: Mesh,
    material: Handle<M>,
    marker: K,
) -> (Entity, Handle<Mesh>) {
    let mesh = meshes.add(mesh);
    let entity = commands
        .spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::Hidden,
            marker,
        ))
        .id();

    (entity, mesh)
}

pub enum CameraStart {
    #[allow(dead_code)]
    Active,
    Inactive,
}

pub fn scene_camera(
    order: isize,
    clear_color: ClearColorConfig,
    start: CameraStart,
    layer: usize,
) -> impl Bundle {
    (
        Camera3d::default(),
        Msaa::Off,
        ClusterConfig::None,
        Camera {
            order,
            clear_color,
            is_active: matches!(start, CameraStart::Active),
            ..default()
        },
        Tonemapping::None,
        DebandDither::Disabled,
        RenderLayers::layer(layer),
    )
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

pub fn eye_height(crouching: bool) -> f32 {
    let pose = if crouching {
        azalea::entity::Pose::Crouching
    } else {
        azalea::entity::Pose::Standing
    };
    crate::session::player_dimensions(pose, 1.0).eye_height
}

const SLEEPING_CAMERA_NUDGE: f32 = 0.3;

pub fn session_eye_height(session: &crate::session::SessionState) -> f32 {
    session.local_body.eye_height
}

const NAME_TAG_SCALE: f32 = 0.025;

const NAME_TAG_RANGE: f32 = 64.0;
const NAME_TAG_RANGE_DISCRETE: f32 = 32.0;

const BELOW_NAME_RANGE: f32 = 10.0;

fn nametag_scale(
    vanilla: f32,
    distance: f32,
    mul: f32,
    sizing: crate::modules::nametags::Sizing,
) -> f32 {
    use crate::modules::nametags::Sizing;

    let base = match sizing {
        Sizing::Readable => (READABLE_NEAR - distance * READABLE_FALLOFF).max(READABLE_FAR),
        Sizing::Perspective => vanilla,
        Sizing::Constant => 1.0,
    };
    (base * mul).clamp(NAME_TAG_MIN_SCALE, NAME_TAG_MAX_SCALE)
}

const READABLE_NEAR: f32 = 0.5;
const READABLE_FAR: f32 = 0.32;
const READABLE_FALLOFF: f32 = 0.005;

const NAME_TAG_MIN_SCALE: f32 = 0.08;
const NAME_TAG_MAX_SCALE: f32 = 6.0;

const NDC_CULL: f32 = 1.25;

struct TagProjector {
    eye: Vec3,
    forward: Vec3,
    view_from_world: bevy::math::Affine3A,
    clip_from_view: Mat4,
    units_per_block: f32,
    view: Vec2,
    origin: super::RenderOrigin,
}

impl TagProjector {
    fn new(
        camera: &Camera,
        cam_tf: &Transform,
        projection: &Projection,
        view: Vec2,
        origin: super::RenderOrigin,
    ) -> Self {
        Self {
            origin,
            eye: cam_tf.translation,
            forward: *cam_tf.forward(),
            view_from_world: cam_tf.compute_affine().inverse(),
            clip_from_view: camera.clip_from_view(),
            units_per_block: match projection {
                Projection::Perspective(p) => view.y / (2.0 * (p.fov * 0.5).tan()),
                _ => view.y,
            },
            view,
        }
    }

    fn anchor(&self, feet: [f64; 3], lift: f32) -> Vec3 {
        self.origin.to_render_array(feet) + Vec3::Y * lift
    }

    fn place(&self, at: Vec3, range: f32) -> Option<(f32, f32, f32, f32)> {
        let Self {
            units_per_block: _,
            eye,
            forward,
            view_from_world,
            clip_from_view,
            view,
            origin: _,
        } = *self;
        let depth = (at - eye).dot(forward);
        if depth <= 0.05 {
            return None;
        }
        let distance = at.distance(eye);
        if distance > range {
            return None;
        }
        let ndc = clip_from_view.project_point3(view_from_world.transform_point3(at));
        if ndc.is_nan() {
            return None;
        }
        if ndc.x.abs() > NDC_CULL || ndc.y.abs() > NDC_CULL {
            return None;
        }
        Some((
            (ndc.x * 0.5 + 0.5) * view.x,
            (0.5 - ndc.y * 0.5) * view.y,
            depth,
            distance,
        ))
    }

    fn project(
        &self,
        name: &std::sync::Arc<[crate::text::Span]>,
        below: Option<&std::sync::Arc<[crate::text::Span]>>,
        at: Vec3,
        range: f32,
        below_range: f32,
    ) -> Option<crate::gui::hud::NameTag> {
        let (x, y, depth, distance) = self.place(at, range)?;
        Some(crate::gui::hud::NameTag {
            name: name.clone(),
            below: match below {
                Some(below) if distance <= below_range => below.clone(),
                _ => std::sync::Arc::default(),
            },
            x,
            y,
            scale: NAME_TAG_SCALE * self.units_per_block / depth,
            distance,
            health: None,
            max_health: crate::session::VANILLA_MAX_HEALTH,
            gamemode: crate::gui::hud::TagGamemode::Hidden,
            armor: None,
            hands: None,
            dropped_item: false,
            item_count: 0,
            discrete: false,
        })
    }
}

fn dress_player_tag(
    tag: &mut crate::gui::hud::NameTag,
    cfg: &crate::modules::nametags::Config,
    health: Option<f32>,
    max_health: f32,
    gamemode: Option<crate::session::Gamemode>,
    armor: Option<&std::sync::Arc<[crate::session::SlotStack; 4]>>,
    hands: Option<&std::sync::Arc<[crate::session::SlotStack; 2]>>,
) {
    use crate::gui::hud::TagGamemode;
    use crate::modules::nametags::Health;

    tag.scale = nametag_scale(tag.scale, tag.distance, cfg.scale, cfg.sizing);
    tag.health = health.filter(|_| cfg.health != Health::Off);
    tag.max_health = max_health;
    tag.gamemode = match (cfg.gamemode, gamemode) {
        (false, _) => TagGamemode::Hidden,
        (true, Some(mode)) => TagGamemode::Known(mode),
        (true, None) => TagGamemode::Unknown,
    };
    tag.armor = armor
        .filter(|a| cfg.armor && a.iter().any(|s| !s.is_empty()))
        .cloned();
    tag.hands = hands
        .filter(|h| cfg.held && h.iter().any(|s| !s.is_empty()))
        .cloned();
}

fn collect_player_tags(
    players: &[crate::session::OtherPlayerInfo],
    viewer: crate::session::Gamemode,
    partial: f32,
    projector: &TagProjector,
    tags: &mut Vec<crate::gui::hud::NameTag>,
) {
    let cfg = crate::modules::nametags::config();
    let on = cfg.is_some();
    let camera = crate::client::tracking::spectated_id();
    for info in players {
        if camera == Some(info.id) {
            continue;
        }
        if info.hidden_by_team && !on {
            continue;
        }
        if info.body.hidden_to(viewer) && !on {
            continue;
        }
        if info.name_tag.is_empty() {
            continue;
        }
        let feet = info.anim.position(partial);
        let height = info.body.bounding_box[1];
        let range = match (on, info.discrete) {
            (true, _) => f32::INFINITY,
            (false, true) => NAME_TAG_RANGE_DISCRETE.min(info.name_tag_distance),
            (false, false) => info.name_tag_distance,
        };
        let at = projector.anchor(feet, height + 0.5);
        let Some(mut tag) = projector.project(
            &info.name_tag,
            Some(&info.below_name),
            at,
            range,
            info.below_name_distance,
        ) else {
            continue;
        };
        tag.discrete = info.discrete;
        if let Some(cfg) = &cfg {
            let health = info.health;
            dress_player_tag(
                &mut tag,
                cfg,
                health,
                info.max_health,
                info.gamemode,
                info.armor.as_ref(),
                info.hands.as_ref(),
            );
        }
        if info.anim.layers().extra_ears {
            tag.y -= 10.0 * tag.scale;
        }
        tags.push(tag);
    }
}

fn name_tag_attachment(kind: azalea_registry::builtin::EntityKind, height: f32) -> f32 {
    match kind {
        azalea_registry::builtin::EntityKind::Sniffer => height * (2.05 / 1.75),
        _ => height,
    }
}

fn collect_nametags(
    entities: &[crate::entities::feed::EntityAnim],
    crosshair_entity: Option<i32>,
    viewer: crate::session::Gamemode,
    partial: f32,
    projector: &TagProjector,
    tags: &mut Vec<crate::gui::hud::NameTag>,
) {
    let camera = crate::client::tracking::spectated_id();
    let cfg = crate::modules::nametags::config();
    let item_labels = cfg.is_some_and(|c| c.items);
    let max_tags = cfg.and_then(|c| c.max_tags);
    for anim in entities {
        let extras = anim.shared();
        if extras.name_spans.is_empty() {
            if item_labels && !extras.item_label.is_empty() {
                let at = projector.anchor(anim.position(partial), anim.bounding_box_height() + 0.5);
                if let Some(mut tag) = projector.project(
                    &extras.item_label,
                    None,
                    at,
                    NAME_TAG_RANGE,
                    BELOW_NAME_RANGE,
                ) {
                    tag.dropped_item = true;
                    tag.item_count = extras.item_count;
                    tags.push(tag);
                }
            }
            continue;
        }
        if camera == Some(anim.id)
            && anim.is_living()
            && anim.kind != azalea_registry::builtin::EntityKind::ArmorStand
        {
            continue;
        }
        if !extras.name_visible && crosshair_entity != Some(anim.id) {
            continue;
        }
        if crate::session::invisible_to(anim.is_invisible(), viewer)
            && anim.kind != azalea_registry::builtin::EntityKind::ArmorStand
        {
            continue;
        }
        let at = projector.anchor(
            anim.position(partial),
            name_tag_attachment(anim.kind, anim.bounding_box_height()) + 0.5,
        );
        tags.extend(projector.project(
            &extras.name_spans,
            None,
            at,
            NAME_TAG_RANGE,
            BELOW_NAME_RANGE,
        ));
    }

    if let Some(max) = max_tags
        && tags.len() > max
    {
        if max == 0 {
            tags.clear();
        } else {
            tags.select_nth_unstable_by(max - 1, |a, b| a.distance.total_cmp(&b.distance));
            tags.truncate(max);
        }
    }

    tags.sort_by(|a, b| b.distance.total_cmp(&a.distance));
}

const LABEL_FOCUS: Vec2 = Vec2::new(30.0, 20.0);

fn collect_world_labels(projector: &TagProjector, out: &mut Vec<crate::gui::hud::WorldLabel>) {
    let Some(labels) = super::world_draw::labels() else {
        return;
    };
    let centre = projector.view * 0.5;
    for l in labels.iter() {
        let range = if l.range > 0.0 {
            l.range
        } else {
            f32::INFINITY
        };
        let Some((x, y, _, distance)) = projector.place(projector.anchor(l.pos, 0.0), range) else {
            continue;
        };
        let off = (Vec2::new(x, y) - centre).abs();
        out.push(crate::gui::hud::WorldLabel {
            label: l.clone(),
            x,
            y,
            distance,
            focused: off.x < LABEL_FOCUS.x && off.y < LABEL_FOCUS.y,
        });
    }
    out.sort_by(|a, b| b.distance.total_cmp(&a.distance));
}

fn collect_hud_info(
    shared: Res<Shared>,
    view: Res<FrameView>,
    time: Res<Time>,
    camera_view: Res<CameraView>,
    prof: Res<ProfVisible>,
    angles: Res<CameraAngles>,
    input: Res<crate::gui::GuiInput>,
    camera_q: Query<(&Camera, &Transform, &Projection), With<WorldCamera>>,
    terrain_stats: Res<super::terrain_pool::TerrainStats>,
    rig_node_q: Query<(), With<crate::entities::EntityRigNode>>,
    rigs: Res<crate::entities::EntityRigs>,
    block_entity_rigs: Res<crate::blockentities::BeRigs>,
    images: Res<Assets<Image>>,
    mut state: ResMut<crate::gui::GuiState>,
    (mut memory_cache, frame_gate, mut gated_ms, mut fps, origin): (
        Local<Option<(Instant, crate::gui::hud::MemoryUse)>>,
        Res<FrameGate>,
        Local<f32>,
        Local<FpsWindow>,
        Res<super::RenderOrigin>,
    ),
) {
    crate::prof_span!("render:collect_hud_info");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Hud);
    let hud_visible = !state.in_menu() && !state.hide_gui;
    let camera = camera_q.single().ok();
    let mut nametags = std::mem::take(&mut state.hud.nametags);
    nametags.clear();
    let mut world_labels = std::mem::take(&mut state.hud.world_labels);
    world_labels.clear();
    let mut frame_history = std::mem::take(&mut state.hud.frame_history);

    let (pos, gamemode, flying, in_world) =
        (view.player_lerp, view.gamemode, view.flying, view.in_world);
    let projector = match (camera, hud_visible) {
        (Some((camera, cam_tf, projection)), true) => Some(TagProjector::new(
            camera, cam_tf, projection, input.size, *origin,
        )),
        _ => None,
    };
    let locating = prof.shown && prof.page == crate::gui::hud::DebugPage::Location && in_world;
    let (status, profiling, active_effects, located) = if hud_visible || prof.shown {
        let s = {
            crate::prof_span!("hud:lock");
            shared.0.lock().unwrap()
        };
        if let Some(projector) = &projector {
            collect_player_tags(
                &s.session.other_players,
                s.session.gamemode,
                view.partial,
                projector,
                &mut nametags,
            );
        }
        (
            if hud_visible {
                s.session.status.clone()
            } else {
                None
            },
            prof.shown.then(|| s.profiling.clone()),
            if hud_visible {
                s.session.active_effects.clone()
            } else {
                Vec::new()
            },
            locating.then(|| crate::gui::debug_location::FromSession::read(&s.session)),
        )
    } else {
        (None, None, Vec::new(), None)
    };
    if let Some(projector) = &projector {
        collect_nametags(
            &view.entities,
            view.crosshair_entity,
            view.gamemode,
            view.partial,
            projector,
            &mut nametags,
        );
        collect_world_labels(projector, &mut world_labels);
    }

    #[cfg(feature = "budget")]
    crate::diag::budget::note_drawn_entities(rig_node_q.iter().count());
    #[cfg(feature = "budget")]
    crate::diag::budget::note_terrain(
        terrain_stats.0.drawn.load(AtomicOrdering::Relaxed),
        terrain_stats.0.draws.load(AtomicOrdering::Relaxed),
    );
    #[cfg(feature = "budget")]
    if let Some(sampled) = crate::diag::budget::sample() {
        crate::log_info!("budget", "frame: {}", sampled.line());
    }

    *gated_ms += time.delta_secs() * 1000.0;
    let frame_ms = if frame_gate.render {
        std::mem::take(&mut *gated_ms)
    } else {
        0.0
    };
    if frame_ms > 0.0 {
        if frame_history.len() >= crate::gui::hud::FRAME_HISTORY_LEN {
            frame_history.pop_front();
        }
        frame_history.push_back(frame_ms);
        fps.ms += frame_ms;
        fps.frames += 1;
        if fps.ms >= FPS_WINDOW_MS {
            fps.shown = 1000.0 * fps.frames as f32 / fps.ms;
            fps.ms = 0.0;
            fps.frames = 0;
        }
    }
    let fps_now = if fps.shown > 0.0 {
        fps.shown
    } else if frame_ms > 0.0 {
        1000.0 / frame_ms
    } else {
        0.0
    };

    let last_location = state.hud.debug.take().and_then(|d| d.location);
    let location = located.map(|session| {
        crate::prof_span!("hud:location");
        let eye = if camera_view.free() {
            view.camera_world.to_array()
        } else {
            [pos[0], pos[1] + f64::from(view.eye_height), pos[2]]
        };
        let look = crate::modules::sent::Look::from_camera(angles.yaw, angles.pitch);
        let world = crate::gui::debug_location::FromWorld::read(pos, eye, look, session.zoom_seed)
            .or_else(|| last_location.map(|l| l.world))
            .unwrap_or_default();
        Box::new(crate::gui::debug_location::DebugLocation {
            pos,
            yaw: look.yaw,
            pitch: look.pitch,
            day_ticks: view.day_ticks,
            run: view.world_run,
            session,
            world,
        })
    });

    let debug = prof.shown.then(|| {
        let now = Instant::now();
        let stale =
            memory_cache.is_none_or(|(at, _)| now.duration_since(at) >= MEMORY_SAMPLE_WINDOW);
        if stale {
            let fresh = measure_memory(
                &terrain_stats,
                &rig_node_q,
                &rigs,
                &block_entity_rigs,
                &images,
            );
            *memory_cache = Some((now, fresh));
        }
        crate::gui::hud::DebugInfo {
            page: prof.page,
            frame_ms,
            memory: memory_cache.map(|(_, m)| m).unwrap_or_default(),
            profiling: profiling.unwrap_or_default(),
            pipeline: {
                crate::prof_span!("hud:counts");
                crate::diag::counts()
            },
            unknown_ids: azalea::registry::unknown::snapshot(),
            worst_packet: azalea::registry::unknown::worst_packet(),
            location,
        }
    });

    let ram = {
        use crate::gui::hud_layout::{ElementId, Visibility};
        let visibility = state.hud_state.layout.get(ElementId::Ram).visibility;
        #[cfg(feature = "hud_editor")]
        let editing = state.screen == crate::gui::Screen::HudEditor;
        #[cfg(not(feature = "hud_editor"))]
        let editing = false;
        crate::diag::MEMORY_METRICS
            && (visibility == Visibility::Shown || (editing && visibility == Visibility::Hidden))
    };
    let runtime = if prof.shown || ram {
        crate::diag::runtime()
    } else {
        crate::diag::Runtime::default()
    };

    state.hud = crate::gui::hud::HudInfo {
        pos,
        gamemode,
        yaw: angles.yaw,
        flying,
        freecam: camera_view.free(),
        status,
        fps: fps_now,
        in_world,
        runtime,
        frame_history,
        nametags,
        world_labels,
        active_effects,
        debug,
    };
}

const MEMORY_SAMPLE_WINDOW: Duration = Duration::from_millis(500);

fn measure_memory(
    terrain: &super::terrain_pool::TerrainStats,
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
        entity_nodes: rig_nodes.iter().count(),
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
fn track_native_window_size(mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    let Some(native) = bevy::android::ANDROID_APP
        .get()
        .and_then(|a| a.native_window())
    else {
        return;
    };
    let (w, h) = (native.width().max(0) as u32, native.height().max(0) as u32);
    if w == 0 || h == 0 {
        return;
    }
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    if window.physical_width() != w || window.physical_height() != h {
        window.resolution.set_physical_resolution(w, h);
    }
}

#[cfg(target_os = "android")]
fn log_frame_rate(
    time: Res<Time>,
    windows: Query<&Window, With<PrimaryWindow>>,
    index: Res<ChunkIndex>,
    terrain_stats: Res<super::terrain_pool::TerrainStats>,
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<super::framerate::FramerateLimitTracker>,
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

fn log_window_geometry(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut last: Local<Option<(u32, u32, f32)>>,
) {
    let Ok(window) = windows.single() else { return };
    let now = (
        window.physical_width(),
        window.physical_height(),
        window.scale_factor(),
    );
    if *last == Some(now) {
        return;
    }
    *last = Some(now);
    let (pw, ph, scale) = now;
    crate::log_info!(
        "render",
        "window {}x{} physical ({:.0}x{:.0} logical, scale {scale}), aspect {:.3}",
        pw,
        ph,
        window.width(),
        window.height(),
        pw as f32 / ph.max(1) as f32,
    );
}

#[cfg(any(target_os = "android", target_arch = "wasm32"))]
pub(super) fn apply_cursor(_opts: Mut<CursorOptions>, _grab: CursorGrabMode, _visible: bool) {}

#[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
pub(super) fn apply_cursor(mut opts: Mut<CursorOptions>, grab: CursorGrabMode, visible: bool) {
    opts.grab_mode = grab;
    opts.visible = visible;
}

fn world_cursor() -> (CursorGrabMode, bool) {
    #[cfg(feature = "mobile_ui")]
    {
        if crate::mobile::mouse::active() {
            (CursorGrabMode::Locked, false)
        } else {
            (CursorGrabMode::None, true)
        }
    }
    #[cfg(not(feature = "mobile_ui"))]
    {
        (CursorGrabMode::Locked, false)
    }
}

pub(super) fn reset_menu_state(state: &mut crate::gui::GuiState, shared: &Shared) {
    if !state.slots.stow_on_landing()
        && state.screen == crate::gui::Screen::Creative
        && let Some(cursor) = state.slots.take_cursor()
    {
        let mut s = shared.0.lock().unwrap();
        let session = &mut s.session;
        crate::gui::slots::stow_creative_cursor(
            cursor,
            &session.menu_slots,
            &mut session.inv_actions,
        );
    }
    {
        let mut s = shared.0.lock().unwrap();
        let session = &mut s.session;
        let unselect = state.slots.stop_hovering(&session.menu_slots);
        session.inv_actions.extend(unselect);
    }
    state.slots.reset_for_screen_change();
    state.container.reset();
    state.recipe_book.reset();
    state.ghost.clear();
    state.book_clock = None;
    state.book.clear_overlay();
}

pub(super) fn enter_screen(
    next: crate::gui::Screen,
    state: &mut crate::gui::GuiState,
    shared: &Shared,
    windows: &mut Query<(&mut Window, &mut CursorOptions), With<PrimaryWindow>>,
    buttons: &ButtonInput<MouseButton>,
) {
    let was_open = state.screen.is_open();
    state.claim_buttons(buttons);
    if next != state.screen {
        crate::platform::keyboard::hide();
        crate::platform::keyboard::disarm();
        state.chat.withdraw_copy_offer();
    }
    reset_menu_state(state, shared);
    if next != state.screen {
        crate::gui::focus::clear();
    }
    #[cfg(feature = "click_gui")]
    if next == crate::gui::Screen::ClickGui && state.screen != next {
        state.clickgui.opened();
    }
    #[cfg(feature = "click_gui")]
    if state.screen == crate::gui::Screen::ClickGui && next != state.screen {
        crate::modules::flush_changed();
        crate::gui::clickgui::flush_look();
    }
    #[cfg(feature = "hud_editor")]
    if state.screen == crate::gui::Screen::HudEditor && next != state.screen {
        state.hud_state.close();
    }
    #[cfg(feature = "hud_editor")]
    if next == crate::gui::Screen::HudEditor && state.screen != next {
        state.hud_state.opened();
    }
    let advancements_closed =
        state.screen == crate::gui::Screen::Advancements && next != state.screen && !next.is_menu();
    if state.screen == crate::gui::Screen::Advancements && next != state.screen {
        state.advancements.close();
    }
    if next == crate::gui::Screen::Advancements && state.screen != next {
        state.advancements.opened();
    }
    #[cfg(lua_mods)]
    if state.screen == crate::gui::Screen::LuaList && next != state.screen {
        state.lua_list.close();
    }
    if state.screen == crate::gui::Screen::SignEdit && next != state.screen {
        let discard = std::mem::take(&mut state.sign_edit.discard)
            || (next.is_menu() && next != crate::gui::Screen::LevelLoading);
        let mut s = shared.0.lock().unwrap();
        let rev = s
            .session
            .block_entities
            .get(&state.sign_edit.key())
            .map(|info| info.rev);
        let update = state.sign_edit.close(rev);
        if !discard {
            s.session.sign_update = Some(update);
        }
        s.session.sign_edit_open_pos = None;
        if s.session.container_id != 0 && !next.is_container() {
            let id = s.session.container_id;
            s.session
                .inv_actions
                .push(crate::session::InvAction::ForgetWindow(id));
        }
    }
    #[cfg(feature = "lan_discovery")]
    if next != state.screen {
        if next == crate::gui::Screen::Multiplayer {
            state.menu.start_lan();
        } else {
            state.menu.stop_lan();
        }
    }
    let stats_opened = next == crate::gui::Screen::Statistics && state.screen != next;
    state.screen = next;
    let open = next.is_open();
    {
        let mut s = shared.0.lock().unwrap();
        s.screen_open = open;
        s.pause_screen = next == crate::gui::Screen::Pause;
        s.chat_screen = next == crate::gui::Screen::Chat;
        s.slot_screen = next.is_modal();
        if advancements_closed {
            s.session.seen_advancements.push(None);
        }
        if stats_opened {
            s.session.request_stats = true;
            state.stats.open(s.session.stats.updates);
        }
        s.session.attack_held = false;
        s.session.use_held = false;
        s.session.attack_clicked = false;
        s.session.use_clicked = false;
    }
    if open || world_cursor().0 == CursorGrabMode::None {
        crate::platform::pointer::unlock();
    } else {
        crate::platform::pointer::lock();
    }
    if let Ok((window, opts)) = windows.single_mut() {
        let (grab, visible) = world_cursor();
        apply_cursor(
            opts,
            if open { CursorGrabMode::None } else { grab },
            open || visible,
        );
        #[cfg(not(any(target_os = "android", target_arch = "wasm32")))]
        if open && !was_open {
            let mut window = window;
            let center = Vec2::new(window.width() / 2.0, window.height() / 2.0);
            window.set_cursor_position(Some(center));
        }
        #[cfg(any(target_os = "android", target_arch = "wasm32"))]
        let _ = (&window, was_open);
    }
}

fn limit_framerate(
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<super::framerate::FramerateLimitTracker>,
    mut next_frame: Local<Option<Instant>>,
) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let target = tracker.limit(&gui, view.in_world);
    let now = Instant::now();
    if target >= crate::gui::MAX_FPS_UNLIMITED {
        *next_frame = None;
        return;
    }
    let period = Duration::from_secs_f64(1.0 / target as f64);
    match next_frame.map(|deadline| deadline.min(now + period)) {
        Some(deadline) if deadline > now => {
            std::thread::sleep(deadline - now);
            *next_frame = Some(deadline + period);
        }
        Some(deadline) => {
            *next_frame = Some((deadline + period).max(now));
        }
        None => *next_frame = Some(now + period),
    }
}

#[derive(Resource)]
pub struct FrameGate {
    pub render: bool,
}

impl Default for FrameGate {
    fn default() -> Self {
        FrameGate { render: true }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn frame_gate_decision(
    now: Instant,
    deadline: Option<Instant>,
    period: Duration,
) -> (bool, Option<Instant>) {
    let tolerance = period / 4;
    match deadline {
        Some(deadline) if now + tolerance < deadline => (false, Some(deadline)),
        Some(deadline) => (true, Some((deadline + period).max(now))),
        None => (true, Some(now + period)),
    }
}

#[cfg(target_arch = "wasm32")]
fn web_frame_gate(
    gui: Res<crate::gui::GuiState>,
    mut gate: ResMut<FrameGate>,
    mut next_frame: Local<Option<Instant>>,
) {
    let target = gui.options.max_fps;
    if target >= crate::gui::MAX_FPS_UNLIMITED || gui.benchmark_running() {
        *next_frame = None;
        gate.render = true;
        return;
    }
    let period = Duration::from_secs_f64(1.0 / target as f64);
    let (render, next) = frame_gate_decision(Instant::now(), *next_frame, period);
    *next_frame = next;
    gate.render = render;
}

fn unfocused_update_mode() -> bevy::winit::UpdateMode {
    bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_secs_f64(1. / 30.))
}

#[cfg(target_arch = "wasm32")]
fn web_visibility_pacing(
    mut settings: ResMut<bevy::winit::WinitSettings>,
    mut overridden: Local<bool>,
) {
    let held = web_sys::window()
        .and_then(|w| w.document())
        .is_some_and(|d| !d.hidden());
    if held == *overridden {
        return;
    }
    *overridden = held;
    settings.unfocused_mode = if held {
        settings.focused_mode
    } else {
        unfocused_update_mode()
    };
}

#[cfg(target_arch = "wasm32")]
#[derive(Resource, Default)]
struct GatedCameras(Vec<Entity>);

#[cfg(target_arch = "wasm32")]
fn ungate_cameras(mut gated: ResMut<GatedCameras>, mut cameras: Query<&mut Camera>) {
    for entity in gated.0.drain(..) {
        if let Ok(mut camera) = cameras.get_mut(entity)
            && !camera.is_active
        {
            camera.is_active = true;
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn gate_cameras(
    gate: Res<FrameGate>,
    mut gated: ResMut<GatedCameras>,
    mut cameras: Query<(Entity, &mut Camera)>,
) {
    if gate.render {
        return;
    }
    for (entity, mut camera) in &mut cameras {
        if camera.is_active {
            camera.is_active = false;
            gated.0.push(entity);
        }
    }
}

#[cfg(all(feature = "budget", not(target_arch = "wasm32")))]
fn budget_frame_first() {
    crate::diag::budget::frame_first();
}

#[cfg(feature = "budget")]
fn budget_frame_start(
    gui: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    tracker: Res<super::framerate::FramerateLimitTracker>,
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
enum BudgetBoundary {
    PreUpdate,
    Fixed,
    Update,
    PostUpdate,
    Last,
}

#[cfg(feature = "budget")]
fn budget_frame_end(gate: Res<FrameGate>) {
    crate::diag::budget::frame_end(gate.render);
}

#[cfg(all(feature = "budget", not(target_arch = "wasm32")))]
fn budget_render_handoff() {
    crate::diag::budget::render_handoff();
}

#[cfg(feature = "budget")]
fn report_render_spans(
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
fn budget_post_start() {
    crate::diag::budget::post_start();
}

#[cfg(feature = "budget")]
fn budget_post_end() {
    crate::diag::budget::post_end();
}

#[cfg(feature = "budget")]
fn budget_render_begin() {
    crate::diag::budget::render_begin();
}

#[cfg(feature = "budget")]
fn budget_mark_upload() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Upload);
}

#[cfg(feature = "budget")]
fn budget_mark_views() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Views);
}

#[cfg(feature = "budget")]
fn budget_mark_views_after() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Views);
}

#[cfg(feature = "budget")]
fn budget_mark_acquire() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Acquire);
}

#[cfg(feature = "budget")]
fn budget_mark_prepare() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Prepare);
}

#[cfg(feature = "budget")]
fn budget_mark_graph() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Graph);
}

#[cfg(feature = "budget")]
fn budget_mark_submit() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Submit);
}

#[cfg(feature = "budget")]
fn budget_mark_present() {
    crate::diag::budget::render_mark(crate::diag::budget::Phase::Present);
}

#[cfg(feature = "budget")]
fn budget_render_end() {
    crate::diag::budget::render_end();
}

#[cfg(feature = "budget")]
fn budget_count_render_work(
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

fn note_frame() {
    crate::diag::note_frame();
}

fn sync_app_state(
    view: Res<FrameView>,
    current: Res<State<AppState>>,
    mut next: ResMut<NextState<AppState>>,
) {
    let wanted = if view.in_world {
        AppState::InGame
    } else {
        AppState::Menu
    };
    if *current.get() != wanted {
        next.set(wanted);
    }
}

#[derive(Default)]
struct ZoomEase(f32);

fn apply_fov(
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    time: Res<Time>,
    mut ease: Local<ZoomEase>,
    mut camera: Query<&mut Projection, With<WorldCamera>>,
) {
    let Ok(mut projection) = camera.single_mut() else {
        return;
    };
    if let Projection::Perspective(perspective) = &*projection {
        let modifier = view.fov_modifier;

        let zoom = crate::modules::zoom::settings();
        let (target_fov, target) = (zoom.fov, if zoom.on { 1.0 } else { 0.0 });
        let step = time.delta_secs() / zoom.duration;
        ease.0 = if ease.0 < target {
            (ease.0 + step).min(target)
        } else {
            (ease.0 - step).max(target)
        };

        let base_fov = state.options.fov as f32 + (target_fov - state.options.fov as f32) * ease.0;
        crate::modules::zoom::set_fov_ratio(base_fov / (state.options.fov as f32).max(1.0));
        let fov = modify_fov_for_death_or_fluid(
            base_fov * modifier,
            &view,
            state.options.fov_effects as f32 / 100.0,
        )
        .to_radians();
        let warp = if super::terrain::pack_drawing() {
            Mat4::IDENTITY
        } else {
            spinning_warp(
                view.portal.max(view.nausea),
                view.spin_degrees,
                state.options.screen_effects,
            )
        };
        if (perspective.fov != fov || perspective.view_warp != warp)
            && let Projection::Perspective(perspective) = &mut *projection
        {
            perspective.fov = fov;
            perspective.view_warp = warp;
        }
    }
}

fn spinning_warp(strength: f32, degrees: f32, screen_effects: u32) -> Mat4 {
    let scale = crate::gui::screen_effects::screen_effect_scale(screen_effects);
    let intensity = strength * scale * scale;
    if intensity <= 0.0 {
        return Mat4::IDENTITY;
    }
    let skew = 5.0 / (intensity * intensity + 5.0) - intensity * 0.04;
    let skew = skew * skew;
    let axis = Vec3::new(
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    );
    let angle = degrees.to_radians();
    Mat4::from_axis_angle(axis, angle)
        * Mat4::from_scale(Vec3::new(1.0 / skew, 1.0, 1.0))
        * Mat4::from_axis_angle(axis, -angle)
}

pub(crate) fn modify_fov_for_death_or_fluid(
    mut fov: f32,
    view: &FrameView,
    effect_scale: f32,
) -> f32 {
    if view.local.death_time > 0.0 {
        let scale = view.local.death_time.min(20.0);
        fov /= (1.0 - 500.0 / (scale + 500.0)) * 2.0 + 1.0;
    }
    let camera = view.camera_world;
    if crate::util::block_model::eye_fluid_at(camera.x, camera.y, camera.z).is_some() {
        fov *= 1.0 + (0.857_142_87 - 1.0) * effect_scale;
    }
    fov
}

fn trace_reextracted_meshes(
    mut events: MessageReader<AssetEvent<Mesh>>,
    meshes: Res<Assets<Mesh>>,
    holders: Query<(Entity, &Mesh3d, Option<&Name>)>,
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
            .find(|(_, handle, _)| handle.0.id() == *id)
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

fn sync_bot_options(s: &mut SharedState, state: &crate::gui::GuiState, camera: &CameraView) {
    #[cfg(feature = "render_lod")]
    crate::client::chunk_cache::set_radius(state.options.cache_radius());
    let wanted = state.options.render_distance;
    let signing = state.options.allow_signed_chat;
    let effects = state.options.fov_effects as f32 / 100.0;
    let first_person = camera.first_person();
    if s.render_distance_sent != Some(wanted) {
        s.render_distance_sent = Some(wanted);
        s.session.render_distance_request = Some(wanted);
    }
    let skin_prefs = crate::session::SkinPrefs {
        main_hand_left: state.options.main_hand_left,
        #[cfg(feature = "skins")]
        skin_parts: state.options.skin_parts,
    };
    s.skin_prefs = skin_prefs;
    if s.skin_prefs_sent != Some(skin_prefs) {
        s.skin_prefs_sent = Some(skin_prefs);
        s.session.skin_prefs_request = Some(skin_prefs);
    }
    if s.chat_signing_allowed != signing {
        s.chat_signing_allowed = signing;
    }
    s.session.fov.effects = effects;
    s.session.fov.first_person = first_person;
}

#[cfg(feature = "audio")]
fn sync_audio_listener(
    camera_q: Query<&Transform, With<WorldCamera>>,
    origin: Res<super::RenderOrigin>,
    view: Res<FrameView>,
) {
    let Ok(transform) = camera_q.single() else {
        return;
    };
    crate::audio::set_listener(
        origin.to_world(transform.translation).to_array(),
        (view.camera_rotation * Vec3::NEG_Z).into(),
        (view.camera_rotation * Vec3::X).into(),
    );
}

#[cfg(feature = "audio")]
fn tick_audio(
    time: Res<Time>,
    view: Res<FrameView>,
    gui: Res<crate::gui::GuiState>,
    lightmap: Res<LightmapState>,
    mut director: Local<crate::audio::Director>,
    mut behind: Local<f32>,
) {
    const TICK: f32 = 0.05;
    *behind += time.delta_secs();
    if *behind < TICK {
        return;
    }
    *behind = (*behind - TICK).min(TICK);
    director.tick(&crate::audio::Scene {
        in_world: view.in_world && !view.reconfiguring,
        credits: gui.screen == crate::gui::Screen::WinGame,
        creative: view.gamemode == crate::session::Gamemode::Creative,
        spectator: view.gamemode == crate::session::Gamemode::Spectator,
        boss_music: view.boss_music,
        underwater: lightmap.eye_in_water,
        feet: view.player_pos,
        eye: view.tick_eye(),
    });
}

fn sync_smooth_lighting(
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
    mut last: Local<Option<bool>>,
) {
    let wanted = state.options.smooth_lighting;
    if *last == Some(wanted) {
        return;
    }
    let had_previous_value = last.is_some();
    *last = Some(wanted);
    crate::renderer::set_smooth_lighting(wanted);
    forward_lighting_options();
    if had_previous_value {
        shared.0.lock().unwrap().remesh_chunks_requested = true;
    }
}

fn sync_mouse_options(state: Res<crate::gui::GuiState>, mut last: Local<Option<f64>>) {
    let wanted = state.options.mouse_sensitivity;
    if *last == Some(wanted) {
        return;
    }
    *last = Some(wanted);
    super::input::set_look_scale(wanted);
}

fn forward_lighting_options() {
    crate::client::mesh_worker::sync_options();
}

fn sync_cutout_leaves(
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
    mut last: Local<Option<bool>>,
) {
    let wanted = state.options.cutout_leaves;
    if *last == Some(wanted) {
        return;
    }
    let had_previous_value = last.is_some();
    *last = Some(wanted);
    crate::renderer::set_cutout_leaves(wanted);
    forward_lighting_options();
    if had_previous_value {
        shared.0.lock().unwrap().remesh_chunks_requested = true;
    }
}

fn sync_chunk_fade(
    state: Res<crate::gui::GuiState>,
    params: Option<ResMut<super::terrain_pool::TerrainParams>>,
) {
    let fade_ms = super::terrain_pool::chunk_fade_ms(state.options.chunk_fade);
    if let Some(mut params) = params
        && params.fade_ms != fade_ms
    {
        params.fade_ms = fade_ms;
    }
}

fn sync_fake_air(shared: Res<Shared>, mut last: Local<Option<u8>>) {
    let wanted = crate::modules::no_render::fake_air_pocket();
    if *last == Some(wanted) {
        return;
    }
    let had_previous_value = last.is_some();
    *last = Some(wanted);
    crate::renderer::set_fake_air_pocket(wanted);
    forward_lighting_options();
    if had_previous_value {
        shared.0.lock().unwrap().remesh_chunks_requested = true;
    }
}

fn sync_lighting_enabled(
    state: Res<crate::gui::GuiState>,
    shared: Res<Shared>,
    mut last: Local<Option<bool>>,
) {
    let wanted = state.options.lighting_enabled && !crate::modules::fullbright::active();
    if *last == Some(wanted) {
        return;
    }
    let had_previous_value = last.is_some();
    *last = Some(wanted);
    crate::renderer::set_lighting_enabled(wanted);
    forward_lighting_options();
    if had_previous_value {
        shared.0.lock().unwrap().reload_chunks_requested = true;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn sync_vsync(
    state: Res<crate::gui::GuiState>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    mut last: Local<Option<bool>>,
) {
    let wanted = state.options.vsync && !state.benchmark_running();
    if *last == Some(wanted) {
        return;
    }
    *last = Some(wanted);
    if let Ok(mut window) = windows.single_mut() {
        window.present_mode = present_override().unwrap_or(if wanted {
            bevy::window::PresentMode::AutoVsync
        } else {
            bevy::window::PresentMode::AutoNoVsync
        });
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn present_override() -> Option<bevy::window::PresentMode> {
    use bevy::window::PresentMode;
    let mode = match std::env::var("MC_PRESENT").ok()?.as_str() {
        "immediate" => PresentMode::Immediate,
        "mailbox" => PresentMode::Mailbox,
        "fifo" => PresentMode::Fifo,
        "fifo_relaxed" => PresentMode::FifoRelaxed,
        other => {
            crate::log_info!(
                "render",
                "MC_PRESENT={other} is not a present mode; ignored"
            );
            return None;
        }
    };
    crate::log_info!("render", "present mode forced to {mode:?} by MC_PRESENT");
    Some(mode)
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
const DESKTOP_FRAME_LATENCY: std::num::NonZeroU32 = std::num::NonZeroU32::new(3).unwrap();

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn frame_latency_override() -> Option<std::num::NonZeroU32> {
    let latency = std::env::var("MC_FRAME_LATENCY").ok()?.parse().ok()?;
    crate::log_info!(
        "render",
        "frame latency set to {latency} by MC_FRAME_LATENCY"
    );
    Some(latency)
}

fn auto_harness(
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
struct AutoProf {
    inited: bool,
    at: Vec<u64>,
    fired: usize,
    tag: String,
    pending: String,
}

fn dump_flamegraph(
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

fn instance_flags() -> bevy::render::settings::InstanceFlags {
    use bevy::render::settings::InstanceFlags;
    let flags = InstanceFlags::default().difference(InstanceFlags::VALIDATION_INDIRECT_CALL);
    #[cfg(feature = "opengl")]
    let flags = flags | InstanceFlags::VALIDATION;
    flags.with_env()
}

fn backends() -> Option<bevy::render::settings::Backends> {
    #[cfg(feature = "opengl")]
    return Some(bevy::render::settings::Backends::GL);
    #[cfg(not(feature = "opengl"))]
    bevy::render::settings::WgpuSettings::default().backends
}

fn withheld_features() -> Option<bevy::render::settings::WgpuFeatures> {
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
fn constrained_limits() -> Option<bevy::render::settings::WgpuLimits> {
    None
}

#[cfg(feature = "opengl")]
fn constrained_limits() -> Option<bevy::render::settings::WgpuLimits> {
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

fn toggle_prof_overlay(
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

fn select_debug_page(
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

pub fn run(
    shared: Arc<SharedMutex>,
    atlas: Image,
    gui_atlas: std::sync::Arc<crate::gui::atlas::GuiAtlas>,
    startup: crate::gui::render::StartupState,
    have_assets: bool,
) {
    let options = crate::gui::GuiOptions::default();
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let window_size = crate::gui::window_size(&options);
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    let window_size = crate::gui::WINDOW_SIZE_DEFAULT;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Torch Client".into(),
                    resolution: window_size.into(),
                    #[cfg(target_os = "android")]
                    present_mode: bevy::window::PresentMode::AutoNoVsync,
                    #[cfg(not(target_os = "android"))]
                    present_mode: bevy::window::PresentMode::AutoVsync,
                    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
                    desired_maximum_frame_latency: Some(
                        frame_latency_override().unwrap_or(DESKTOP_FRAME_LATENCY),
                    ),
                    #[cfg(target_arch = "wasm32")]
                    canvas: Some("#canvas".into()),
                    #[cfg(target_arch = "wasm32")]
                    fit_canvas_to_parent: true,
                    ..default()
                }),
                exit_condition: bevy::window::ExitCondition::OnPrimaryClosed,
                ..default()
            })
            .set(bevy::log::LogPlugin {
                custom_layer: crate::diag::custom_layers,
                fmt_layer: crate::diag::fmt_layer,
                ..default()
            })
            .set(bevy::render::RenderPlugin {
                render_creation: bevy::render::settings::RenderCreation::Automatic(Box::new(
                    bevy::render::settings::WgpuSettings {
                        backends: backends(),
                        disabled_features: withheld_features(),
                        constrained_limits: constrained_limits(),
                        instance_flags: instance_flags(),
                        ..default()
                    },
                )),
                ..default()
            })
            .set(bevy::pbr::PbrPlugin {
                use_gpu_instance_buffer_builder: !crate::platform::env::flag(
                    "MC_NO_GPU_PREPROCESS",
                ),
                ..default()
            })
            .disable::<bevy::app::PanicHandlerPlugin>(),
    )
    .add_plugins(super::gpu_guard::GpuGuardPlugin)
    .insert_resource(bevy::winit::WinitSettings {
        focused_mode: bevy::winit::UpdateMode::Continuous,
        unfocused_mode: unfocused_update_mode(),
    })
    .add_plugins(crate::gui::GuiPlugin {
        atlas: gui_atlas,
        shared: shared.clone(),
        startup,
        options,
    })
    .add_plugins(crate::blockentities::BlockEntityPlugin)
    .add_plugins(crate::renderer::player_model::PlayerModelPlugin)
    .add_plugins(crate::renderer::hand::HandPlugin)
    .add_plugins(crate::renderer::item_activation::ItemActivationPlugin)
    .add_plugins(crate::renderer::panorama::PanoramaPlugin)
    .add_plugins(crate::renderer::occlusion::OcclusionPlugin)
    .add_plugins(crate::renderer::terrain::TerrainMaterialPlugin)
    .add_plugins(crate::renderer::terrain_pool::TerrainPoolPlugin)
    .add_plugins(crate::renderer::entity_material::EntityMaterialPlugin)
    .add_plugins(crate::renderer::esp_material::EspMaterialPlugin)
    .add_plugins(crate::renderer::outline::OutlinePlugin)
    .add_plugins((
        #[cfg(seed_lod)]
        crate::renderer::lod::LodPlugin,
    ))
    .add_plugins(crate::renderer::sky::SkyPlugin)
    .add_plugins(crate::renderer::ssaa::SsaaPlugin)
    .add_plugins(crate::renderer::clouds::CloudPlugin)
    .add_plugins(crate::renderer::weather::WeatherPlugin)
    .add_plugins(crate::renderer::world_border::WorldBorderPlugin)
    .add_plugins((
        #[cfg(feature = "benchmark_feature")]
        crate::renderer::benchmark::BenchmarkPlugin,
    ))
    .add_plugins((
        #[cfg(target_arch = "wasm32")]
        crate::renderer::warmup::WarmupPlugin,
    ))
    .configure_sets(
        PostUpdate,
        super::CameraPinnedMeshes
            .before(bevy::transform::TransformSystems::Propagate)
            .before(bevy::asset::AssetEventSystems),
    )
    .add_plugins(crate::renderer::post::PostPlugin)
    .add_plugins(crate::entities::EntityPlugin)
    .add_plugins(crate::util::particles::ParticlePlugin)
    .add_plugins(crate::renderer::world_text::WorldTextPlugin)
    .add_plugins(crate::renderer::reload::ReloadPlugin)
    .add_plugins(crate::renderer::empty_mesh::EmptyMeshPlugin)
    .insert_resource(Shared(shared))
    .insert_resource(PendingAtlas(atlas))
    .insert_resource(ClearColor(SKY_COLOR))
    .init_resource::<ChunkIndex>()
    .init_resource::<CameraAngles>()
    .init_resource::<VehicleTurnSpread>()
    .init_resource::<CameraView>()
    .init_resource::<super::input::FreecamTouch>()
    .init_resource::<ProfVisible>()
    .init_resource::<FrameGate>()
    .insert_resource(crate::renderer::item_assets::ItemAssets::new())
    .add_systems(
        Update,
        crate::renderer::item_assets::step_item_world.after(FrameViewSystems),
    )
    .init_state::<AppState>()
    .add_systems(
        Startup,
        (setup.in_set(RendererSetup), disable_gpu_clustering),
    )
    .init_resource::<LightmapState>()
    .init_resource::<super::environment::Environment>()
    .init_resource::<FrameView>()
    .init_resource::<super::RenderOrigin>()
    .add_plugins(bevy::render::extract_resource::ExtractResourcePlugin::<
        super::RenderOrigin,
    >::default())
    .add_systems(
        Update,
        refresh_frame_view
            .in_set(FrameViewSystems)
            .run_if(not(in_state(AppState::InGame))),
    )
    .add_systems(
        Update,
        update_environment
            .in_set(FrameViewSystems)
            .after(refresh_frame_view)
            .after(poll_shared_state),
    )
    .add_systems(bevy::app::PostUpdate, skip_redundant_blits)
    .add_systems(Update, update_lightmap.after(FrameViewSystems))
    .add_systems(Update, sync_app_state.after(FrameViewSystems))
    .add_systems(Update, note_frame)
    .add_systems(
        Update,
        super::screenshot::warm_up.run_if(resource_added::<AssetsReady>),
    )
    .init_resource::<super::framerate::FramerateLimitTracker>()
    .add_systems(
        First,
        (super::framerate::track_input, limit_framerate)
            .chain()
            .before(bevy::time::TimeSystems),
    )
    .add_systems(
        Update,
        mesh_on_render_thread
            .before(poll_shared_state)
            .run_if(in_state(AppState::InGame)),
    )
    .add_systems(
        Update,
        collect_hud_info
            .after(FrameViewSystems)
            .before(crate::gui::render::draw_gui),
    )
    .add_systems(Update, apply_gui_nav)
    .add_systems(
        Update,
        apply_fov.after(FrameViewSystems).before(collect_hud_info),
    );
    #[cfg(feature = "audio")]
    app.add_systems(
        Update,
        (sync_audio_listener, tick_audio).after(FrameViewSystems),
    );
    #[cfg(not(target_arch = "wasm32"))]
    app.add_systems(Update, sync_vsync);
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    app.add_systems(
        Update,
        super::input::remember_window_size.after(fullscreen_key),
    );
    app.add_systems(Last, trace_reextracted_meshes)
        .add_systems(Update, sync_smooth_lighting)
        .add_systems(Update, sync_mouse_options.before(mouse_look))
        .add_systems(Update, sync_lighting_enabled)
        .add_systems(Update, sync_cutout_leaves)
        .add_systems(Update, sync_chunk_fade)
        .add_systems(Update, sync_fake_air)
        .add_systems(Update, toggle_screen.after(apply_gui_nav))
        .add_systems(
            Update,
            mouse_look
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            apply_server_look
                .before(mouse_look)
                .before(FrameViewSystems)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            apply_vehicle_look
                .after(apply_server_look)
                .before(mouse_look)
                .before(FrameViewSystems)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            poll_shared_state
                .in_set(FrameViewSystems)
                .after(mouse_look)
                .after(toggle_freecam)
                .after(toggle_third_person)
                .after(freecam_movement)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(Update, toggle_advanced_tooltips)
        .add_systems(Update, toggle_chunk_borders)
        .add_systems(Update, reload_all_chunks.run_if(in_state(AppState::InGame)))
        .add_systems(
            Update,
            crate::client::level_load::note_player_section
                .after(poll_shared_state)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(Update, debug_spectate)
        .add_systems(
            Update,
            handle_keybinds
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(Update, window_focus_cursor)
        .add_systems(
            Update,
            pause_on_lost_focus
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(Update, crate::renderer::input::track_lifecycle)
        .add_systems(Update, log_window_geometry)
        .add_systems(Update, fullscreen_key)
        .add_systems(Update, super::screenshot::key)
        .add_systems(
            Update,
            web_pointer_lock
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(Update, {
            #[cfg(feature = "click_gui")]
            {
                super::overlays::update_esp
                    .after(FrameViewSystems)
                    .run_if(in_state(AppState::InGame))
            }
            #[cfg(not(feature = "click_gui"))]
            {
                || {}
            }
        })
        .add_systems(Update, {
            #[cfg(feature = "click_gui")]
            {
                super::overlays::update_world_draw
                    .after(FrameViewSystems)
                    .run_if(in_state(AppState::InGame))
            }
            #[cfg(not(feature = "click_gui"))]
            {
                || {}
            }
        })
        .add_systems(Update, {
            #[cfg(feature = "click_gui")]
            {
                (
                    super::overlays::update_player_esp,
                    super::overlays::update_trajectory,
                )
                    .after(FrameViewSystems)
                    .run_if(in_state(AppState::InGame))
            }
            #[cfg(not(feature = "click_gui"))]
            {
                || {}
            }
        })
        .add_systems(Update, {
            #[cfg(lua_mods)]
            {
                super::ghosts::update_ghosts
                    .after(FrameViewSystems)
                    .run_if(in_state(AppState::InGame))
            }
            #[cfg(not(lua_mods))]
            {
                || {}
            }
        })
        .add_systems(Update, {
            #[cfg(lua_mods)]
            {
                super::world_images::update_world_images
                    .after(FrameViewSystems)
                    .after(update_lightmap)
            }
            #[cfg(not(lua_mods))]
            {
                || {}
            }
        })
        .add_systems(Update, toggle_freecam.run_if(in_state(AppState::InGame)))
        .add_systems(
            Update,
            super::input::poll_module_binds
                .before(toggle_freecam)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            toggle_third_person.run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            freecam_movement
                .after(toggle_freecam)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            flight_toggle_input.run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            bot_movement_input.run_if(in_state(AppState::InGame)),
        )
        .init_resource::<crate::renderer::intent::Intent>()
        .add_systems(
            Update,
            crate::renderer::intent::publish
                .after(bot_movement_input)
                .after(handle_mouse_input),
        )
        .add_systems(
            Update,
            crate::renderer::intent::release_on_suspend.after(crate::renderer::intent::publish),
        )
        .add_systems(Update, toggle_prof_overlay)
        .add_systems(Update, select_debug_page)
        .add_systems(Update, dump_flamegraph)
        .add_systems(Update, auto_harness.before(FrameViewSystems))
        .add_systems(
            Update,
            handle_hotbar_keys
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            handle_hotbar_scroll
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            handle_spectator_fly_speed_scroll.run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            handle_spectator_action_key
                .after(apply_gui_nav)
                .after(toggle_screen)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            handle_mouse_input
                .after(apply_gui_nav)
                .after(toggle_screen)
                .after(web_pointer_lock)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            (
                update_block_outline,
                update_chunk_borders,
                update_break_overlay,
            )
                .after(FrameViewSystems)
                .run_if(in_state(AppState::InGame)),
        );

    if have_assets {
        app.insert_resource(AssetsReady);
    }

    #[cfg(feature = "budget")]
    app.add_systems(First, budget_frame_start.after(limit_framerate))
        .add_systems(Last, budget_frame_end)
        .add_systems(
            PostUpdate,
            (
                budget_post_start
                    .after(crate::renderer::occlusion::update_occlusion)
                    .before(bevy::transform::TransformSystems::Propagate),
                budget_post_end.after(bevy::camera::visibility::VisibilitySystems::CheckVisibility),
            ),
        );
    #[cfg(all(feature = "budget", not(target_arch = "wasm32")))]
    app.add_systems(First, budget_frame_first.before(limit_framerate));
    #[cfg(feature = "budget")]
    {
        use crate::diag::budget::{Sched, sched_mark};
        app.add_systems(BudgetBoundary::PreUpdate, || sched_mark(Sched::First))
            .add_systems(BudgetBoundary::Fixed, || sched_mark(Sched::Pre))
            .add_systems(BudgetBoundary::Update, || sched_mark(Sched::Fixed))
            .add_systems(BudgetBoundary::PostUpdate, || sched_mark(Sched::Update))
            .add_systems(BudgetBoundary::Last, || sched_mark(Sched::PostUpdate));
        let mut order = app
            .world_mut()
            .resource_mut::<bevy::app::MainScheduleOrder>();
        order.insert_before(PreUpdate, BudgetBoundary::PreUpdate);
        order.insert_after(PreUpdate, BudgetBoundary::Fixed);
        order.insert_before(Update, BudgetBoundary::Update);
        order.insert_before(PostUpdate, BudgetBoundary::PostUpdate);
        order.insert_before(Last, BudgetBoundary::Last);
    }
    #[cfg(feature = "budget")]
    {
        let graph = cfg!(target_arch = "wasm32") || crate::platform::env::flag("MC_BUDGET_GRAPH");
        let pack_timing =
            cfg!(feature = "shader_support") && crate::platform::env::flag("MC_SHADERPACK_TIMING");
        if graph || pack_timing {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        }
        if graph {
            app.add_systems(Update, report_render_spans);
        }
    }
    #[cfg(feature = "budget")]
    if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
        use bevy::render::RenderSystems as Set;
        use bevy::render::renderer::{RenderGraph, RenderGraphSystems as GraphSet};
        #[cfg(not(target_arch = "wasm32"))]
        render_app.add_systems(bevy::render::ExtractSchedule, budget_render_handoff);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(mut extract) = render_app.take_extract() {
            render_app.set_extract(move |main_world: &mut World, render_world: &mut World| {
                crate::diag::budget::extract_start();
                extract(main_world, render_world);
                crate::diag::budget::extract_end();
            });
        }
        render_app.add_systems(
            RenderGraph,
            (
                budget_mark_graph
                    .after(GraphSet::Render)
                    .before(GraphSet::Submit),
                budget_mark_submit
                    .after(GraphSet::Submit)
                    .before(GraphSet::Finish),
            ),
        );
        render_app.add_systems(
            bevy::render::Render,
            (
                budget_render_begin.before(Set::ExtractCommands),
                budget_mark_upload
                    .after(Set::PrepareMeshes)
                    .before(Set::CreateViews),
                budget_mark_views
                    .in_set(Set::PrepareViews)
                    .before(bevy::render::view::prepare_windows),
                budget_mark_acquire
                    .in_set(Set::PrepareViews)
                    .after(bevy::render::view::prepare_windows)
                    .before(bevy::render::view::prepare_view_attachments)
                    .before(bevy::render::view::prepare_view_targets),
                budget_mark_views_after
                    .after(Set::PrepareViews)
                    .before(Set::Queue),
                budget_mark_prepare.after(Set::Prepare).before(Set::Render),
                budget_mark_present.after(Set::Render).before(Set::Cleanup),
                budget_render_end.in_set(Set::PostCleanup),
                budget_count_render_work
                    .after(Set::PhaseSort)
                    .before(Set::Render),
            ),
        );
    }

    #[cfg(target_arch = "wasm32")]
    app.init_resource::<GatedCameras>()
        .add_systems(First, (web_frame_gate, ungate_cameras).chain())
        .add_systems(Last, gate_cameras)
        .add_systems(Update, web_visibility_pacing);

    #[cfg(target_os = "android")]
    app.add_systems(Update, track_native_window_size.before(log_window_geometry))
        .add_systems(Update, log_frame_rate);

    #[cfg(feature = "opengl")]
    app.add_plugins(crate::renderer::gl_shadow_patch::GlShadowPatchPlugin);

    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
    app.add_systems(Update, crate::platform::icon::apply_window_icon);

    app.add_systems(
        Update,
        crate::diag::panic_report::record_adapter
            .run_if(resource_exists_and_changed::<bevy::render::renderer::RenderAdapterInfo>),
    );

    #[cfg(feature = "mobile_ui")]
    crate::mobile::register(&mut app);
    #[cfg(feature = "gamepad")]
    crate::gamepad::register(&mut app);
    #[cfg(not(target_arch = "wasm32"))]
    crate::renderer::scene_pass::build(&mut app);
    #[cfg(target_os = "android")]
    crate::platform::perf_hint::register(&mut app);

    if !matches!(std::env::var("MC_EXEC").as_deref(), Ok("mt")) {
        use bevy::ecs::schedule::SingleThreadedExecutor;
        let mut schedules = app
            .world_mut()
            .resource_mut::<bevy::ecs::schedule::Schedules>();
        for (_, schedule) in schedules.iter_mut() {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        if let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) {
            let mut schedules = render_app
                .world_mut()
                .resource_mut::<bevy::ecs::schedule::Schedules>();
            for (_, schedule) in schedules.iter_mut() {
                schedule.set_executor(SingleThreadedExecutor::new());
            }
        }
    }
    #[cfg(feature = "shader_support")]
    app.add_plugins(crate::renderer::packdraw::ShaderPackPlugin);

    #[cfg(target_arch = "wasm32")]
    app.add_systems(Update, super::input::toggle_web_console);
    #[cfg(target_arch = "wasm32")]
    app.add_systems(Last, super::input::run_exit_tasks_on_exit);

    #[cfg(target_os = "macos")]
    app.insert_resource(super::input::ExitTasksOnDrop);

    app.run();

    #[cfg(not(target_arch = "wasm32"))]
    super::input::run_exit_tasks();
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIXTY_HZ: Duration = Duration::from_nanos(16_666_666);

    fn settled_pacer() -> UploadPacer {
        let mut pacer = UploadPacer::default();
        for _ in 0..4 {
            pacer.observe(16.7, true);
        }
        pacer
    }

    #[test]
    fn a_long_upload_frame_halves_the_budget() {
        let mut pacer = settled_pacer();
        pacer.admitted(30_000);
        pacer.observe(33.3, true);
        assert_eq!(pacer.scaled(30_000, 24), (15_000, 12));

        let mut idle = settled_pacer();
        idle.observe(33.3, true);
        assert_eq!(idle.scaled(30_000, 24), (30_000, 24));
    }

    #[test]
    fn short_upload_frames_restore_the_budget() {
        let mut pacer = settled_pacer();
        pacer.admitted(30_000);
        pacer.observe(50.0, true);
        for _ in 0..8 {
            pacer.admitted(1);
            pacer.observe(16.7, true);
        }
        assert_eq!(pacer.scaled(30_000, 24), (30_000, 24));
    }

    #[test]
    fn the_floor_relearns_the_baseline() {
        let mut pacer = settled_pacer();
        for _ in 0..3 {
            pacer.admitted(1);
            pacer.observe(40.0, true);
        }
        assert_eq!(pacer.scaled(120_000, 128), (15_000, 16));
        for _ in 0..200 {
            pacer.admitted(1);
            pacer.observe(40.0, true);
        }
        assert_eq!(pacer.scaled(120_000, 128), (120_000, 128));
    }

    #[test]
    fn a_hidden_tab_frame_is_ignored() {
        let mut pacer = settled_pacer();
        pacer.admitted(30_000);
        pacer.observe(4_000.0, true);
        assert_eq!(pacer.scaled(30_000, 24), (30_000, 24));
    }

    #[test]
    fn a_gated_tick_is_judged_with_the_frame_after_it() {
        let mut pacer = settled_pacer();
        pacer.admitted(30_000);
        pacer.observe(50.0, false);
        assert_eq!(pacer.scaled(30_000, 24), (15_000, 12));
        pacer.admitted(100);
        pacer.observe(8.3, true);
        assert_eq!(pacer.scaled(30_000, 24), (15_000, 12));
        pacer.observe(8.3, true);
        assert_eq!(pacer.scaled(30_000, 24), (18_750, 15));
    }

    #[test]
    fn a_long_first_frame_does_not_set_the_baseline() {
        let mut pacer = UploadPacer::default();
        pacer.observe(400.0, true);
        for _ in 0..12 {
            pacer.observe(16.7, true);
        }
        pacer.admitted(30_000);
        pacer.observe(50.0, true);
        assert_eq!(pacer.scaled(30_000, 24), (15_000, 12));
    }

    #[test]
    fn the_warp_is_the_identity_without_distortion() {
        assert_eq!(spinning_warp(1.0, 90.0, 0), Mat4::IDENTITY);
        assert_eq!(spinning_warp(0.0, 90.0, 100), Mat4::IDENTITY);
        assert_ne!(spinning_warp(1.0, 90.0, 100), Mat4::IDENTITY);
    }

    #[test]
    fn a_callback_a_millisecond_early_still_draws() {
        let now = Instant::now();
        let deadline = now + Duration::from_millis(1);
        let (render, next) = frame_gate_decision(now, Some(deadline), SIXTY_HZ);
        assert!(render);
        assert_eq!(next, Some(deadline + SIXTY_HZ));
    }

    #[test]
    fn a_callback_half_a_period_early_is_gated() {
        let now = Instant::now();
        let period = Duration::from_nanos(33_333_333);
        let deadline = now + period / 2;
        let (render, next) = frame_gate_decision(now, Some(deadline), period);
        assert!(!render);
        assert_eq!(next, Some(deadline));
    }

    #[test]
    fn a_late_callback_draws_and_rebases_the_deadline() {
        let deadline = Instant::now();
        let now = deadline + Duration::from_millis(50);
        let (render, next) = frame_gate_decision(now, Some(deadline), SIXTY_HZ);
        assert!(render);
        assert!(next.unwrap() >= now);
    }

    #[test]
    fn the_first_callback_draws_and_starts_the_cadence() {
        let now = Instant::now();
        let (render, next) = frame_gate_decision(now, None, SIXTY_HZ);
        assert!(render);
        assert_eq!(next, Some(now + SIXTY_HZ));
    }
}

fn disable_gpu_clustering(settings: Option<ResMut<GlobalClusterSettings>>) {
    if let Some(mut settings) = settings {
        settings.gpu_clustering = None;
    }
}
