use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bevy::asset::{Asset, RenderAssetUsages, embedded_asset};
use bevy::mesh::{
    Indices, Mesh, MeshVertexAttribute, MeshVertexBufferLayoutRef, PrimitiveTopology,
    VertexAttributeValues, VertexFormat,
};
use bevy::pbr::{Material, MaterialPipeline, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
    TextureDimension, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::client::world_seed;
use crate::platform::time::Instant;
use crate::renderer::dimension::{self, Dimension};
use crate::renderer::systems::{ChunkIndex, Shared};
use crate::renderer::{FrameView, FrameViewSystems, RenderOrigin};
use crate::singleplayer::locate::{self, Surface};

mod tile;

use tile::{Geometry, Looks, TilePos};

const ATTRIBUTE_COLOR: MeshVertexAttribute =
    MeshVertexAttribute::new("Lod_Color", 920, VertexFormat::Unorm8x4);
const ATTRIBUTE_FACE: MeshVertexAttribute =
    MeshVertexAttribute::new("Lod_Face", 921, VertexFormat::Uint32);

const POLL: Duration = Duration::from_millis(250);

const IN_FLIGHT: usize = 8;

const MASK: i32 = 256;
const RECENTRE: i32 = 32;

static CHUNKS: AtomicU32 = AtomicU32::new(0);

pub fn chunks() -> u32 {
    CHUNKS.load(Relaxed)
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct LodParams {
    first: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Clone)]
struct LodMaterial {
    #[uniform(0)]
    params: LodParams,
    #[texture(1)]
    #[sampler(2)]
    lightmap: Handle<Image>,
    #[texture(3)]
    drawn: Handle<Image>,
}

impl Material for LodMaterial {
    crate::renderer::material_shader_fns!();
    crate::renderer::material_no_prepass_no_shadows!();

    fn specialize(
        _pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            ATTRIBUTE_COLOR.at_shader_location(1),
            ATTRIBUTE_FACE.at_shader_location(2),
        ])?];
        Ok(())
    }
}

fn shader() -> ShaderRef {
    super::embedded_shader("renderer/lod/lod.wgsl")
}

pub struct LodPlugin;

impl Plugin for LodPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lod.wgsl");
        app.add_plugins(MaterialPlugin::<LodMaterial>::default())
            .init_resource::<Lod>()
            .add_systems(
                Update,
                (
                    poll_seed,
                    make_material,
                    stream,
                    follow_origin,
                    update_drawn,
                )
                    .chain()
                    .after(FrameViewSystems),
            );
    }
}

struct Source {
    seed: i64,
    surface: Arc<OnceLock<Option<Surface>>>,
    looks: Option<Looks>,
    queue: Vec<TilePos>,
    asked: Vec<TilePos>,
    failed: bool,
}

impl Source {
    fn new(seed: i64) -> Source {
        let surface = Arc::new(OnceLock::new());
        let slot = Arc::clone(&surface);
        let open = move || {
            let opened = locate::open_surface(seed)
                .inspect_err(|e| crate::log_warn!("lod", "no seeded terrain: {e}"))
                .ok();
            let _ = slot.set(opened);
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = std::thread::Builder::new()
            .name("lod-open".into())
            .spawn(open)
        {
            crate::log_warn!("lod", "no seeded terrain: {e}");
        }
        #[cfg(target_arch = "wasm32")]
        open();
        Source {
            seed,
            surface,
            looks: None,
            queue: Vec::new(),
            asked: Vec::new(),
            failed: false,
        }
    }

    fn step(&mut self) -> Option<(TilePos, Geometry)> {
        let surface = self.surface.get()?.as_ref()?;
        if self.failed {
            return None;
        }
        while self.asked.len() < IN_FLIGHT
            && let Some(pos) = self.queue.pop()
        {
            surface.request(pos.samples());
            self.asked.push(pos);
        }
        if self.asked.is_empty() {
            return None;
        }
        let (tile, points) = match surface.poll(tile::POINTS) {
            Ok(polled) => polled?,
            Err(e) => {
                crate::log_warn!("lod", "no more seeded terrain: {e}");
                self.failed = true;
                return None;
            }
        };
        let i = self.asked.iter().position(|p| p.samples() == tile)?;
        let pos = self.asked.swap_remove(i);
        if points.len() != tile::POINTS {
            return None;
        }
        let looks = self.looks.get_or_insert_with(|| Looks::read(surface));
        Some((
            pos,
            tile::build(
                &points,
                looks,
                self.seed,
                pos,
                Dimension::Overworld.cardinal(),
            ),
        ))
    }
}

enum Tile {
    Building,
    Drawn(Entity),
}

#[derive(Resource, Default)]
struct Lod {
    source: Option<Source>,
    tiles: HashMap<TilePos, Tile>,
    wanted: Vec<TilePos>,
    selected: Option<(i32, i32, u32)>,
    typed: Option<(world_seed::Key, u32, String)>,
    polled: Option<Instant>,
    material: Option<Handle<LodMaterial>>,
    mask: Vec<u8>,
    centre: Option<(i32, i32)>,
    masked: Option<Instant>,
}

static TYPED: AtomicU32 = AtomicU32::new(0);

pub fn seed_changed() {
    TYPED.fetch_add(1, Relaxed);
}

#[derive(Component)]
struct LodTile(IVec3);

impl Lod {
    fn clear(&mut self, commands: &mut Commands) {
        for (_, tile) in self.tiles.drain() {
            if let Tile::Drawn(e) = tile {
                commands.entity(e).despawn();
            }
        }
        self.wanted.clear();
        self.selected = None;
    }
}

fn pack_draws() -> bool {
    #[cfg(feature = "shader_support")]
    return crate::renderer::packvertex::active();
    #[cfg(not(feature = "shader_support"))]
    false
}

fn poll_seed(
    mut commands: Commands,
    mut lod: ResMut<Lod>,
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    shared: Res<Shared>,
) {
    if dimension::current() != Dimension::Overworld && lod.selected.is_some() {
        lod.clear(&mut commands);
        CHUNKS.store(0, Relaxed);
    }
    if state.screen == crate::gui::Screen::LodOptions {
        return;
    }
    let o = &state.options;
    let on = o.lod_enabled
        && o.lod_seed_chunks > 0
        && view.in_world
        && !pack_draws()
        && (lod.source.is_some() || dimension::current() == Dimension::Overworld)
        && locate::available();
    if on && lod.polled.is_some_and(|at| at.elapsed() < POLL) {
        return;
    }
    let seed = if on {
        lod.polled = Some(Instant::now());
        let key = world_seed::key(&shared.0);
        let edits = TYPED.load(Relaxed);
        if !lod
            .typed
            .as_ref()
            .is_some_and(|(k, n, _)| *k == key && *n == edits)
        {
            let text = world_seed::typed(&key);
            lod.typed = Some((key, edits, text));
        }
        lod.typed
            .as_ref()
            .and_then(|(key, _, text)| world_seed::resolve(key, text))
            .map(|(seed, _)| seed)
    } else {
        lod.polled = None;
        None
    };
    if lod.source.as_ref().map(|s| s.seed) != seed {
        lod.clear(&mut commands);
        lod.source = seed.map(Source::new);
        CHUNKS.store(0, Relaxed);
    }
}

fn make_material(
    mut lod: ResMut<Lod>,
    lightmap: Option<Res<crate::renderer::terrain::LightmapPixels>>,
    mut materials: ResMut<Assets<LodMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    if lod.material.is_some() || lod.source.is_none() {
        return;
    }
    let Some(lightmap) = lightmap else { return };
    lod.mask = vec![0; (MASK * MASK) as usize];
    let material = LodMaterial {
        params: LodParams::default(),
        lightmap: lightmap.image.clone(),
        drawn: images.add(mask_image(lod.mask.clone())),
    };
    lod.material = Some(materials.add(material));
}

fn mask_image(data: Vec<u8>) -> Image {
    let size = Extent3d {
        width: MASK as u32,
        height: MASK as u32,
        depth_or_array_layers: 1,
    };
    Image::new(
        size,
        TextureDimension::D2,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn to_mesh(g: Geometry) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, g.positions);
    mesh.insert_attribute(ATTRIBUTE_COLOR, VertexAttributeValues::Unorm8x4(g.colors));
    mesh.insert_attribute(ATTRIBUTE_FACE, VertexAttributeValues::Uint32(g.faces));
    mesh.insert_indices(Indices::U32(g.indices));
    mesh
}

fn stream(
    mut commands: Commands,
    mut lod: ResMut<Lod>,
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    origin: Res<RenderOrigin>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let lod = &mut *lod;
    let (Some(source), Some(material)) = (&mut lod.source, &lod.material) else {
        return;
    };
    if dimension::current() != Dimension::Overworld {
        return;
    }
    let radius = state.options.real_chunks() + state.options.lod_seed_chunks;
    let eye = (view.camera_world.x, view.camera_world.z);
    let square = |v: f64| (v / 64.0).floor() as i32;
    let key = (square(eye.0), square(eye.1), radius);
    let mut changed = false;

    if let Some((pos, geometry)) = source.step()
        && matches!(lod.tiles.get(&pos), Some(Tile::Building))
    {
        let (x, z) = pos.corner();
        let corner = IVec3::new(x, 0, z);
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(to_mesh(geometry))),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(origin.block_to_render(corner)),
                LodTile(corner),
            ))
            .id();
        lod.tiles.insert(pos, Tile::Drawn(entity));
        CHUNKS.store(state.options.lod_seed_chunks, Relaxed);
        changed = true;
    }

    if lod.selected != Some(key) {
        lod.selected = Some(key);
        changed = true;
        lod.wanted = tile::select(eye, f64::from(radius) * 16.0);
        if CHUNKS.load(Relaxed) != 0 {
            CHUNKS.store(state.options.lod_seed_chunks, Relaxed);
        }
        for pos in &lod.wanted {
            lod.tiles.entry(*pos).or_insert(Tile::Building);
        }
        let mut queue: Vec<TilePos> = lod
            .wanted
            .iter()
            .copied()
            .filter(|p| matches!(lod.tiles.get(p), Some(Tile::Building)))
            .filter(|p| !source.asked.contains(p))
            .collect();
        queue.sort_by(|a, b| b.distance(eye).total_cmp(&a.distance(eye)));
        source.queue = queue;
    }

    if changed {
        let Lod { tiles, wanted, .. } = lod;
        let gone: Vec<TilePos> = tiles
            .iter()
            .filter(|(pos, tile)| {
                !wanted.contains(pos)
                    && (matches!(tile, Tile::Building)
                        || wanted
                            .iter()
                            .filter(|w| w.overlaps(**pos))
                            .all(|w| matches!(tiles.get(w), Some(Tile::Drawn(_)))))
            })
            .map(|(pos, _)| *pos)
            .collect();
        for pos in gone {
            if let Some(Tile::Drawn(e)) = tiles.remove(&pos) {
                commands.entity(e).despawn();
            }
        }
    }
}

fn follow_origin(origin: Res<RenderOrigin>, mut tiles: Query<(&LodTile, &mut Transform)>) {
    if origin.is_changed() {
        for (tile, mut at) in &mut tiles {
            at.translation = origin.block_to_render(tile.0);
        }
    }
}

fn update_drawn(
    mut lod: ResMut<Lod>,
    index: Res<ChunkIndex>,
    view: Res<FrameView>,
    origin: Res<RenderOrigin>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<LodMaterial>>,
) {
    let lod = &mut *lod;
    let Some(handle) = lod.material.as_ref().filter(|_| lod.source.is_some()) else {
        return;
    };
    let here = (
        (view.camera_world.x / 16.0).floor() as i32,
        (view.camera_world.z / 16.0).floor() as i32,
    );
    let moved = lod
        .centre
        .is_none_or(|c| (c.0 - here.0).abs() > RECENTRE || (c.1 - here.1).abs() > RECENTRE);
    let stale = lod.masked.is_none_or(|at| at.elapsed() >= POLL);
    let mut fresh = None;
    if moved || stale {
        if moved {
            lod.centre = Some(here);
        }
        let centre = lod.centre.unwrap_or(here);
        let mut mask = vec![0u8; (MASK * MASK) as usize];
        for (x, z) in index.complete_columns() {
            let (tx, tz) = (x - centre.0 + MASK / 2, z - centre.1 + MASK / 2);
            if (0..MASK).contains(&tx) && (0..MASK).contains(&tz) {
                mask[(tz * MASK + tx) as usize] = 255;
            }
        }
        lod.masked = Some(Instant::now());
        if moved || mask != lod.mask {
            lod.mask.clone_from(&mask);
            fresh = Some(images.add(mask_image(mask)));
        }
    }
    let centre = lod.centre.unwrap_or(here);
    let base = origin.block();
    let first = Vec4::new(
        (centre.0 - MASK / 2 - base.x.div_euclid(16)) as f32,
        (centre.1 - MASK / 2 - base.z.div_euclid(16)) as f32,
        0.0,
        0.0,
    );
    if (fresh.is_some()
        || materials
            .get(handle)
            .is_some_and(|m| m.params.first != first))
        && let Some(mut m) = materials.get_mut(handle)
    {
        m.params.first = first;
        if let Some(image) = fresh {
            m.drawn = image;
        }
    }
}
