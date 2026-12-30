use std::collections::HashMap;
use std::sync::Arc;
#[cfg(feature = "builtin_shaders")]
use std::sync::atomic::AtomicU8;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use bevy::prelude::*;
use parking_lot::Mutex;

use crate::blocks::{self, Blocks};
use crate::entities::BlockRef;
use crate::entities::blockmodel::BlockMesh;
use crate::gui::atlas::GuiAtlas;
use crate::platform::time::Instant;
use crate::renderer::AtlasTables;
use crate::renderer::item_assets::{ItemArgs, ItemAssets, ItemParts};
use crate::util::particle_assets::ParticleAtlasData;

#[cfg(feature = "animated_textures")]
static ANIMATED: std::sync::LazyLock<AtomicBool> =
    std::sync::LazyLock::new(|| AtomicBool::new(crate::gui::saved_animated_textures()));

fn with_frames() -> bool {
    #[cfg(feature = "animated_textures")]
    return ANIMATED.load(Ordering::Acquire);
    #[cfg(not(feature = "animated_textures"))]
    false
}

#[cfg(feature = "animated_textures")]
fn follow_animated_textures(state: Res<crate::gui::GuiState>) {
    let wanted = state.options.animated_textures;
    if ANIMATED.load(Ordering::Relaxed) == wanted
        || state.screen == crate::gui::Screen::VideoSettings
    {
        return;
    }
    ANIMATED.store(wanted, Ordering::Release);
    request();
}

#[cfg(feature = "animated_textures")]
fn animated_items_changed(state: Res<crate::gui::GuiState>) -> bool {
    state.options.animated_items != crate::items::frames::animated()
        && !BUILDING.load(Ordering::Acquire)
        && !READY.load(Ordering::Acquire)
}

#[cfg(feature = "animated_textures")]
fn follow_animated_items(
    state: Res<crate::gui::GuiState>,
    mut items: ResMut<ItemAssets>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
) {
    items.set_animated(state.options.animated_items, &mut meshes, &mut images);
}

pub(crate) struct Atlases {
    block_image: Image,
    blocks: Blocks,
    tables: AtlasTables,
    gui: GuiAtlas,
}

pub(crate) fn build_atlases() -> Atlases {
    let started = Instant::now();
    let gui_work = || {
        let t = Instant::now();
        let gui = crate::gui::atlas::build_gui_atlas(crate::assets_root());
        crate::log_debug!("assets", "gui atlas + item icons: {:.0} ms", ms(t));
        gui
    };
    let block_work = || {
        let t = Instant::now();
        let textures_dir = crate::textures_dir().to_string_lossy().into_owned();
        let textures = crate::renderer::Textures::blocks(&textures_dir);
        let decoded = ms(t);
        let atlas = crate::renderer::build_block_atlas(&textures, &textures_dir, with_frames());
        let blocks = Blocks::load(atlas.sprites);
        crate::log_debug!(
            "assets",
            "block atlas: {:.0} ms ({decoded:.0} ms decoding {} block sprites)",
            ms(t),
            textures.block.len()
        );
        (atlas.image, atlas.tables, blocks)
    };
    #[cfg(target_arch = "wasm32")]
    let (gui, (block_image, tables, blocks)) = (gui_work(), block_work());
    #[cfg(not(target_arch = "wasm32"))]
    let (gui, (block_image, tables, blocks)) = std::thread::scope(|scope| {
        let gui = scope.spawn(gui_work);
        let block = block_work();
        (gui.join().expect("the gui atlas thread panicked"), block)
    });
    crate::log_info!("assets", "atlases ready in {:.0} ms", ms(started));
    Atlases {
        block_image,
        blocks,
        tables,
        gui,
    }
}

impl Atlases {
    pub(crate) fn install(self) -> (Image, GuiAtlas) {
        self.tables.publish();
        blocks::install(self.blocks);
        (self.block_image, self.gui)
    }
}

fn ms(since: Instant) -> f32 {
    since.elapsed().as_secs_f32() * 1000.0
}

#[derive(Default)]
struct Inputs {
    images: Vec<(AssetId<Image>, Arc<Decode>)>,
    items: Vec<ItemArgs>,
    block_meshes: Vec<(BlockRef, AssetId<Mesh>)>,
    particles: bool,
}

struct Prepared {
    atlases: Atlases,
    images: Vec<(AssetId<Image>, image::RgbaImage)>,
    items: (
        crate::items::mesh::ItemMeshes,
        Vec<(ItemArgs, Option<ItemParts>)>,
    ),
    block_meshes: Vec<(BlockRef, AssetId<Mesh>, Option<BlockMesh>)>,
    particles: Option<ParticleAtlasData>,
    ticket: Option<u64>,
    started: Instant,
}

fn build(inputs: Inputs, ticket: Option<u64>) -> Prepared {
    let started = Instant::now();
    #[cfg(resource_packs)]
    crate::resourcepacks::mount();
    reset_lazy_caches();

    let Inputs {
        images,
        items,
        block_meshes,
        particles,
    } = inputs;
    let atlases = build_atlases();
    let images = images
        .into_iter()
        .filter_map(|(id, decode)| Some((id, decode()?)))
        .collect();
    let builder = crate::items::mesh::ItemMeshes::new(atlases.blocks.assets().clone());
    let items = ItemAssets::rebuild(&builder, items);
    let block_meshes = block_meshes
        .into_iter()
        .map(|(block, id)| {
            (
                block,
                id,
                crate::entities::blockmodel::mesh_in(&atlases.blocks, block),
            )
        })
        .collect();
    let particles = particles.then(crate::util::particle_assets::build_atlas);
    Prepared {
        atlases,
        images,
        items: (builder, items),
        block_meshes,
        particles,
        ticket,
        started,
    }
}

fn reset_lazy_caches() {
    crate::gui::tooltip::reset_lang();
    crate::text::texts::reset();
    crate::util::particle_assets::reset();
    crate::entities::render::humanoid::armor::reset();
    crate::entities::reset_sheet_animations();
}

type Decode = dyn Fn() -> Option<image::RgbaImage> + Send + Sync;

static TRACKED: std::sync::LazyLock<Mutex<HashMap<AssetId<Image>, Arc<Decode>>>> =
    std::sync::LazyLock::new(Default::default);

pub(crate) fn track(
    handle: &Handle<Image>,
    decode: impl Fn() -> Option<image::RgbaImage> + Send + Sync + 'static,
) {
    TRACKED.lock().insert(handle.id(), Arc::new(decode));
}

fn refill(images: &mut Assets<Image>, id: AssetId<Image>, pixels: image::RgbaImage) {
    use bevy::render::render_resource::{Extent3d, TextureDimension};
    let Some(old) = images.get(id) else { return };
    let size = Extent3d {
        width: pixels.width(),
        height: pixels.height(),
        depth_or_array_layers: 1,
    };
    let mut image = Image::new(
        size,
        TextureDimension::D2,
        pixels.into_raw(),
        old.texture_descriptor.format,
        old.asset_usage,
    );
    image.sampler = old.sampler.clone();
    let _ = images.insert(id, image);
}

static GENERATION: AtomicU32 = AtomicU32::new(0);

pub(crate) fn generation() -> u32 {
    GENERATION.load(Ordering::Relaxed)
}

static REQUESTED: AtomicBool = AtomicBool::new(false);
static BUILDING: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static PREPARED: Mutex<Option<Prepared>> = Mutex::new(None);
static TICKETS: AtomicU64 = AtomicU64::new(0);
static COVERED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn request() -> u64 {
    let ticket = TICKETS.fetch_add(1, Ordering::AcqRel) + 1;
    REQUESTED.store(true, Ordering::Release);
    ticket
}

pub(crate) fn covers(ticket: u64) -> bool {
    COVERED.load(Ordering::Acquire) >= ticket
}

pub(crate) fn install_downloaded() {
    finish(build(Inputs::default(), None));
}

fn finish(prepared: Prepared) {
    *PREPARED.lock() = Some(prepared);
    READY.store(true, Ordering::Release);
}

struct BuildGuard {
    #[cfg(resource_packs)]
    previous: Vec<Arc<crate::platform::assets::archive::OwnedLayer>>,
}

impl Drop for BuildGuard {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        crate::log_error!(
            "resourcepacks",
            "the reload failed; the previous packs stay"
        );
        #[cfg(resource_packs)]
        crate::platform::assets::archive::set_selected(std::mem::take(&mut self.previous));
        #[cfg(feature = "audio")]
        crate::audio::packs_changed();
        reset_lazy_caches();
        BUILDING.store(false, Ordering::Release);
    }
}

fn start(world: &mut World) {
    if BUILDING.load(Ordering::Acquire)
        || READY.load(Ordering::Acquire)
        || !world.contains_resource::<crate::renderer::systems::AssetsReady>()
        || !REQUESTED.swap(false, Ordering::AcqRel)
    {
        return;
    }
    let ticket = TICKETS.load(Ordering::Acquire);
    let mut inputs = Inputs::default();
    {
        let images = world.resource::<Assets<Image>>();
        let mut tracked = TRACKED.lock();
        tracked.retain(|id, _| images.contains(*id));
        inputs.images = tracked
            .iter()
            .map(|(id, decode)| (*id, decode.clone()))
            .collect();
    }
    if let Some(items) = world.get_resource::<ItemAssets>() {
        inputs.items = items.reload_args();
    }
    if let Some(mut entities) = world.get_resource_mut::<crate::entities::EntityAssets>() {
        inputs.block_meshes = entities.block_mesh_keys();
    }
    inputs.particles = world
        .get_resource::<crate::renderer::particles::ParticleAtlas>()
        .is_some_and(|a| a.is_built());

    BUILDING.store(true, Ordering::Release);
    crate::log_debug!("resourcepacks", "reloading resources");
    let work = move || {
        let _guard = BuildGuard {
            #[cfg(resource_packs)]
            previous: crate::platform::assets::archive::selected(),
        };
        finish(build(inputs, Some(ticket)));
    };
    #[cfg(target_arch = "wasm32")]
    work();
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(e) = std::thread::Builder::new()
        .name("asset-reload".into())
        .spawn(work)
    {
        crate::log_error!("resourcepacks", "could not start the reload: {e}");
        BUILDING.store(false, Ordering::Release);
    }
}

fn adopt(world: &mut World) {
    let Some(prepared) = PREPARED.lock().take() else {
        return;
    };
    READY.store(false, Ordering::Release);
    BUILDING.store(false, Ordering::Release);
    let swap = Instant::now();
    let Prepared {
        atlases,
        images: decoded,
        items,
        block_meshes,
        particles,
        ticket,
        started,
    } = prepared;
    let Atlases {
        block_image,
        blocks: registry,
        tables,
        gui,
    } = atlases;
    let definitions = gui.item_definitions();
    tables.publish();
    blocks::install(registry);

    world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
        if let Some(block) = world.get_resource::<crate::renderer::systems::BlockAtlasHandle>() {
            let mut block_image = block_image;
            force_new_texture(&images, &block.0, &mut block_image);
            let _ = images.insert(&block.0, block_image);
        }
        if let Some(mut assets) = world.get_resource_mut::<crate::gui::render::GuiAssets>() {
            let textures = crate::gui::render::atlas_textures(&gui);
            let _ = images.insert(&assets.image, textures.atlas);
            let _ = images.insert(&assets.unihex_image, textures.unihex);
            #[cfg(target_arch = "wasm32")]
            let _ = images.insert(&assets.icon_pages_image, textures.icon_pages);
            assets.atlas = Arc::new(gui);
        }
        for (id, pixels) in decoded {
            refill(&mut images, id, pixels);
        }
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            let (builder, rebuilt) = items;
            if let Some(mut items) = world.get_resource_mut::<ItemAssets>() {
                items.adopt(builder, definitions, rebuilt, &mut meshes, &mut images);
            }
            if let Some(mut entities) = world.get_resource_mut::<crate::entities::EntityAssets>() {
                for (block, id, mesh) in block_meshes {
                    match mesh {
                        Some(built) => {
                            entities.set_block_blend(&block, built.blend);
                            let _ = meshes.insert(id, built.mesh);
                        }
                        None => entities.forget_block_mesh(&block),
                    }
                }
            }
        });
        if let Some(mut sheets) = world.get_resource_mut::<crate::entities::EntityImages>() {
            sheets.forget_missing();
        }
        if let (Some(built), Some(mut atlas)) = (
            particles,
            world.get_resource_mut::<crate::renderer::particles::ParticleAtlas>(),
        ) {
            atlas.adopt(built, &mut images);
        }
    });

    if let Some(mut writes) = world.get_resource_mut::<crate::gui::atlas_writes::AtlasWrites>() {
        writes.replaced();
    }
    crate::gui::ping::requeue_all();
    crate::gui::banner_icons::reset();
    #[cfg(feature = "skins")]
    if let Some(mut faces) = world.get_resource_mut::<crate::gui::player_faces::PlayerFaces>() {
        faces.reset();
    }
    if let Some(mut overlay) = world.get_resource_mut::<crate::renderer::overlays::BreakOverlay>() {
        overlay.forget_shown();
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
    #[cfg(feature = "builtin_shaders")]
    TOUCH.store(2, Ordering::Relaxed);
    #[cfg(feature = "audio")]
    crate::audio::packs_changed();
    world.write_message(AssetsReloaded);

    #[cfg(all(resource_packs, target_arch = "wasm32"))]
    crate::client::mesh_worker::forward_packs();
    if let Some(shared) = world.get_resource::<crate::renderer::systems::Shared>() {
        shared.0.lock().unwrap().remesh_chunks_requested = true;
    }
    match ticket {
        Some(ticket) => COVERED.store(ticket, Ordering::Release),
        None => finish_first_install(world),
    }
    crate::log_info!(
        "resourcepacks",
        "resources reloaded in {:.0} ms ({:.1} ms on the main thread)",
        ms(started),
        ms(swap)
    );
}

fn force_new_texture(images: &Assets<Image>, handle: &Handle<Image>, image: &mut Image) {
    let Some(current) = images.get(handle) else {
        return;
    };
    if current.texture_descriptor == image.texture_descriptor {
        image.texture_descriptor.label = Some("block atlas");
    }
}

fn finish_first_install(world: &mut World) {
    world.insert_resource(crate::renderer::systems::AssetsReady);
    let next = world
        .resource::<crate::gui::render::AfterDownloadScreen>()
        .0;
    world.resource_mut::<crate::gui::GuiState>().screen = next;
    crate::log_debug!("assets", "the downloaded set is live");
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    crate::client::update_checker::spawn();
    #[cfg(lua_mods)]
    crate::modules::script::init_after_install();
}

#[derive(Message)]
pub(crate) struct AssetsReloaded;

#[cfg(feature = "builtin_shaders")]
static TOUCH: AtomicU8 = AtomicU8::new(0);

#[cfg(feature = "builtin_shaders")]
fn touch_due() -> bool {
    TOUCH.load(Ordering::Relaxed) == 1
}

#[cfg(feature = "builtin_shaders")]
fn count_down_touch() {
    let _ = TOUCH.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
}

#[cfg(feature = "builtin_shaders")]
fn touch<M: Asset>(mut materials: ResMut<Assets<M>>) {
    for _ in materials.iter_mut() {}
}

#[cfg(feature = "builtin_shaders")]
pub(crate) fn touch_on_reload<M: Asset>(app: &mut App) {
    app.add_systems(Update, touch::<M>.run_if(touch_due));
}

pub struct ReloadPlugin;

impl Plugin for ReloadPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<AssetsReloaded>().add_systems(
            Update,
            (
                start.run_if(|| REQUESTED.load(Ordering::Relaxed)),
                adopt
                    .run_if(|| READY.load(Ordering::Relaxed))
                    .before(crate::gui::render::draw_gui),
            ),
        );
        #[cfg(feature = "builtin_shaders")]
        app.add_systems(Last, count_down_touch);
        #[cfg(feature = "animated_textures")]
        app.add_systems(
            Update,
            (
                follow_animated_textures,
                follow_animated_items.run_if(animated_items_changed),
            ),
        );
        #[cfg(resource_packs)]
        app.add_systems(Update, super::input::reload_resource_packs);
    }
}
