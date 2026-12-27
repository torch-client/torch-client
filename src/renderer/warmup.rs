use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use bevy::asset::AssetId;
use bevy::camera::visibility::RenderLayers;
#[cfg(feature = "builtin_shaders")]
use bevy::pbr::ViewKeyCache;
use bevy::prelude::*;
use bevy::render::render_resource::{
    CachedRenderPipelineId, PipelineCache, SpecializedRenderPipelines,
};
use bevy::render::sync_world::MainEntity;
#[cfg(not(feature = "builtin_shaders"))]
use bevy::render::view::Msaa;
use bevy::render::view::{ExtractedView, ExtractedWindows};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderSystems};

use crate::entities::Blend;
use crate::gui::draw::{GuiPipeline, GuiPipelineKey, GuiPipelineKind};
use crate::platform::time::Instant;
use crate::renderer::entity_draw::{self, Style};
use crate::renderer::entity_material::{EntityLook, EntityMaterial, EntityMesh, LightMode, Lit};
use crate::renderer::scene_layer::{self, ExtractedLayers, LayerKind, ViewKey};
use crate::renderer::terrain_pool::draw::{KeyInputs, TerrainPipeline};
use crate::renderer::terrain_pool::{
    STREAM_CUTOUT, STREAM_SOLID, STREAM_WATER, TerrainTier, TerrainView,
};

const PIPELINES_PER_FRAME: usize = 1;

const START_AFTER_FRAMES: u32 = 3;

const GIVE_UP_AFTER_FRAMES: u32 = 60;

const HOLD_AT_MOST: Duration = Duration::from_secs(30);

const WORLD_LAYERS: [usize; 2] = [0, crate::renderer::hand::HAND_LAYER];

const WORLD_CAMERA_ORDER: isize = 0;

static ACTIVE: AtomicBool = AtomicBool::new(false);
static KEY_KNOWN: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicUsize = AtomicUsize::new(0);
static MENU_FRAMES: AtomicU32 = AtomicU32::new(0);
static PANORAMA_UP: AtomicBool = AtomicBool::new(false);

pub(crate) fn steer_world_camera(
    in_menu: bool,
    panorama_exists: bool,
    camera: &mut Mut<Camera>,
    layers: &mut Mut<RenderLayers>,
) -> bool {
    let up = in_menu && panorama_exists;
    PANORAMA_UP.store(up, Ordering::Relaxed);
    let frames = if up {
        MENU_FRAMES.load(Ordering::Relaxed).saturating_add(1)
    } else {
        0
    };
    MENU_FRAMES.store(frames, Ordering::Relaxed);
    let active = frames > START_AFTER_FRAMES;
    ACTIVE.store(active, Ordering::Relaxed);

    let borrow = active && !KEY_KNOWN.load(Ordering::Relaxed);
    let order = if borrow {
        crate::renderer::panorama::PANORAMA_CAMERA_ORDER - 1
    } else {
        WORLD_CAMERA_ORDER
    };
    if camera.order != order {
        camera.order = order;
    }
    if !borrow {
        return false;
    }
    if !camera.is_active {
        camera.is_active = true;
    }
    if **layers != RenderLayers::none() {
        **layers = RenderLayers::none();
    }
    true
}

pub(crate) fn holds_level_screen(opened_at: Option<Instant>) -> bool {
    PENDING.load(Ordering::Relaxed) > 0
        && (KEY_KNOWN.load(Ordering::Relaxed) || PANORAMA_UP.load(Ordering::Relaxed))
        && opened_at.is_some_and(|at| at.elapsed() < HOLD_AT_MOST)
}

pub struct WarmupPlugin;

impl Plugin for WarmupPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<WarmupState>()
            .add_systems(ExtractSchedule, collect_entities)
            .add_systems(
                Render,
                (
                    (read_view_key, collect_layers)
                        .chain()
                        .in_set(RenderSystems::Specialize),
                    warm.in_set(RenderSystems::Queue),
                    measure.in_set(RenderSystems::Cleanup),
                ),
            );
    }
}

enum Item {
    Terrain(u32),
    Hud(GuiPipelineKind),
    Layer(MainEntity),
    Entity(AssetId<Mesh>, Style),
}

struct Entry {
    item: Item,
    waited: u32,
}

#[derive(Default)]
struct Round {
    started: Option<Instant>,
    queued: u32,
    mark: Option<Instant>,
    slowest: Duration,
}

#[derive(Resource)]
struct WarmupState {
    view_key: Option<ViewKey>,
    seen_layers: HashSet<(MainEntity, LayerKind)>,
    seen_entities: HashSet<(AssetId<Mesh>, Style)>,
    listed_blocks: bool,
    entries: VecDeque<Entry>,
    round: Round,
}

impl Default for WarmupState {
    fn default() -> Self {
        let mut state = WarmupState {
            view_key: None,
            seen_layers: HashSet::new(),
            seen_entities: HashSet::new(),
            listed_blocks: false,
            entries: VecDeque::new(),
            round: Round::default(),
        };
        state.seed();
        state
    }
}

impl WarmupState {
    fn seed(&mut self) {
        let fixed = [
            Item::Terrain(STREAM_SOLID),
            Item::Terrain(STREAM_CUTOUT),
            Item::Terrain(STREAM_WATER),
            Item::Hud(GuiPipelineKind::Vignette),
            Item::Hud(GuiPipelineKind::Invert),
            Item::Hud(GuiPipelineKind::InvertSquare),
        ];
        self.entries
            .extend(fixed.into_iter().map(|item| Entry { item, waited: 0 }));
    }
}

fn block_style(blend: Blend) -> Style {
    let (mode, cutoff) = blend.alpha();
    let material = EntityMaterial::new(None, LightMode::Flat, mode, cutoff, Lit::full_bright(), 0);
    Style::of(&EntityMaterial {
        cull: true,
        ..material
    })
}

fn collect_entities(
    query: Extract<Query<(&EntityMesh, &EntityLook, Option<&RenderLayers>)>>,
    rigs: Extract<Res<crate::entities::EntityRigs>>,
    materials: Extract<Res<Assets<EntityMaterial>>>,
    mut state: ResMut<WarmupState>,
) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let world_layers = RenderLayers::from_layers(&WORLD_LAYERS);
    let rigged = query
        .iter()
        .filter(|(_, _, layers)| layers.is_none_or(|layers| layers.intersects(&world_layers)))
        .filter_map(|(mesh, look, _)| Some((mesh.0.id(), Style::of(materials.get(&look.0)?))));
    let blocks = rigs
        .displays
        .meshes()
        .map(|(mesh, blend)| (mesh, block_style(blend)));
    for pair in rigged.chain(blocks) {
        if !state.listed_blocks {
            state.listed_blocks = true;
            for blend in [Blend::Cutout, Blend::Translucent] {
                state.entries.push_back(Entry {
                    item: Item::Entity(pair.0, block_style(blend)),
                    waited: 0,
                });
            }
        }
        if state.seen_entities.insert(pair) {
            state.entries.push_back(Entry {
                item: Item::Entity(pair.0, pair.1),
                waited: 0,
            });
        }
    }
}

fn collect_layers(layers: Res<ExtractedLayers>, mut state: ResMut<WarmupState>) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    for (entity, kind) in layers.listed(RenderLayers::from_layers(&WORLD_LAYERS)) {
        if state.seen_layers.insert((entity, kind)) {
            state.entries.push_back(Entry {
                item: Item::Layer(entity),
                waited: 0,
            });
        }
    }
}

fn read_view_key(
    #[cfg(not(feature = "builtin_shaders"))] views: Query<
        (&ExtractedView, &Msaa),
        With<TerrainView>,
    >,
    #[cfg(feature = "builtin_shaders")] views: Query<&ExtractedView, With<TerrainView>>,
    #[cfg(feature = "builtin_shaders")] keys: Res<ViewKeyCache>,
    mut state: ResMut<WarmupState>,
) {
    #[cfg(not(feature = "builtin_shaders"))]
    let key = views
        .iter()
        .next()
        .map(|(view, msaa)| (view.target_format, msaa.samples()));
    #[cfg(feature = "builtin_shaders")]
    let key = views
        .iter()
        .find_map(|view| keys.get(&view.retained_view_entity).copied());
    let Some(key) = key else { return };
    if state.view_key == Some(key) {
        return;
    }
    if state.view_key.is_some() {
        state.seen_layers.clear();
        state.seen_entities.clear();
        state.listed_blocks = false;
        state.entries.clear();
        state.seed();
    }
    state.view_key = Some(key);
    KEY_KNOWN.store(true, Ordering::Relaxed);
}

enum Outcome {
    Specialized(CachedRenderPipelineId),
    Skipped,
    NotReady,
}

fn warm(world: &mut World) {
    if !ACTIVE.load(Ordering::Relaxed) {
        PENDING.store(0, Ordering::Relaxed);
        return;
    }
    let Some(view_key) = world.resource::<WarmupState>().view_key else {
        PENDING.store(
            world.resource::<WarmupState>().entries.len(),
            Ordering::Relaxed,
        );
        return;
    };
    let created = world.resource::<PipelineCache>().pipelines().count();
    #[cfg(not(feature = "builtin_shaders"))]
    let (format, samples) = view_key;
    #[cfg(feature = "builtin_shaders")]
    let (format, samples) = (view_key.target_format(), view_key.msaa_samples());
    let mut unexamined = world.resource::<WarmupState>().entries.len();
    let mut queued = 0;
    while queued < PIPELINES_PER_FRAME && unexamined > 0 {
        unexamined -= 1;
        let Some(mut entry) = world.resource_mut::<WarmupState>().entries.pop_front() else {
            break;
        };
        let outcome = match &entry.item {
            Item::Terrain(stream) => terrain(world, view_key, *stream),
            Item::Hud(kind) => hud(world, *kind),
            Item::Layer(entity) => own_pipeline(scene_layer::warm(world, *entity, format, samples)),
            Item::Entity(mesh, style) => {
                own_pipeline(entity_draw::warm(world, *mesh, *style, view_key))
            }
        };
        match outcome {
            Outcome::Specialized(id) => {
                if id.id() >= created {
                    queued += 1;
                }
            }
            Outcome::Skipped => {}
            Outcome::NotReady => {
                entry.waited += 1;
                if entry.waited < GIVE_UP_AFTER_FRAMES {
                    world.resource_mut::<WarmupState>().entries.push_back(entry);
                }
            }
        }
    }
    PENDING.store(unexamined, Ordering::Relaxed);
    if queued > 0 {
        let now = Instant::now();
        let mut state = world.resource_mut::<WarmupState>();
        state.round.started.get_or_insert(now);
        state.round.queued += queued as u32;
        state.round.mark = Some(now);
    }
}

fn own_pipeline(warmed: Option<Option<CachedRenderPipelineId>>) -> Outcome {
    match warmed {
        Some(Some(id)) => Outcome::Specialized(id),
        Some(None) => Outcome::Skipped,
        None => Outcome::NotReady,
    }
}

fn terrain(world: &mut World, view_key: ViewKey, stream: u32) -> Outcome {
    let Some(tier) = world.get_resource::<TerrainTier>() else {
        return Outcome::NotReady;
    };
    let key = KeyInputs::current(tier).main(view_key, stream);
    if world.get_resource::<TerrainPipeline>().is_none() {
        return Outcome::NotReady;
    }
    world.resource_scope(
        |world, mut pipelines: Mut<SpecializedRenderPipelines<TerrainPipeline>>| {
            let id = pipelines.specialize(
                world.resource::<PipelineCache>(),
                world.resource::<TerrainPipeline>(),
                key,
            );
            Outcome::Specialized(id)
        },
    )
}

fn hud(world: &mut World, kind: GuiPipelineKind) -> Outcome {
    let windows = world.resource::<ExtractedWindows>();
    let Some(format) = windows
        .primary
        .and_then(|window| windows.get(&window))
        .and_then(|window| window.swap_chain_texture_view_format)
    else {
        return Outcome::NotReady;
    };
    if world.get_resource::<GuiPipeline>().is_none() {
        return Outcome::NotReady;
    }
    world.resource_scope(
        |world, mut pipelines: Mut<SpecializedRenderPipelines<GuiPipeline>>| {
            let id = pipelines.specialize(
                world.resource::<PipelineCache>(),
                world.resource::<GuiPipeline>(),
                GuiPipelineKey { kind, format },
            );
            Outcome::Specialized(id)
        },
    )
}

fn measure(mut state: ResMut<WarmupState>) {
    let state = &mut *state;
    if let Some(mark) = state.round.mark.take() {
        state.round.slowest = state.round.slowest.max(mark.elapsed());
    }
    let done = state.entries.is_empty() || !ACTIVE.load(Ordering::Relaxed);
    if state.round.queued == 0 || !done {
        return;
    }
    let total = state
        .round
        .started
        .map_or(Duration::ZERO, |started| started.elapsed());
    crate::log_info!(
        "warmup",
        "linked {} pipelines ahead of the world in {} ms; slowest frame {} ms{}",
        state.round.queued,
        total.as_millis(),
        state.round.slowest.as_millis(),
        if state.entries.is_empty() {
            ""
        } else {
            " (menu closed with entries left)"
        }
    );
    state.round = Round::default();
}
