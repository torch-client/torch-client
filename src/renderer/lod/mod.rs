use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Duration;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::camera::primitives::Aabb;
use bevy::mesh::{
    Indices, Mesh, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues, VertexFormat,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::client::lod_cache;
use crate::platform::time::Instant;
use crate::renderer::dimension::{self, Dimension};
use crate::renderer::scene_layer::{LayerKind, SceneLayer};
use crate::renderer::systems::{ChunkIndex, Shared};
use crate::renderer::{FrameView, FrameViewSystems, RenderOrigin};

#[cfg(seed_lod)]
mod seed;
#[cfg(not(seed_lod))]
mod seed {
    use super::tile::{Cell, TilePos};

    #[derive(Default)]
    pub struct Seed;

    impl Seed {
        pub fn poll(&mut self, _wanted: bool, _shared: &super::Shared) -> bool {
            false
        }

        pub fn active(&self) -> bool {
            false
        }

        pub fn queue(&mut self, _tiles: Vec<TilePos>) {}

        pub fn step(&mut self) -> Option<(TilePos, Vec<Cell>)> {
            None
        }
    }
}
mod tile;

#[cfg(seed_lod)]
pub use seed::seed_changed;
use tile::{Cell, Geometry, Ground, TilePos};

pub(super) const ATTRIBUTE_COLOR: MeshVertexAttribute =
    MeshVertexAttribute::new("Lod_Color", 920, VertexFormat::Unorm8x4);
pub(super) const ATTRIBUTE_FACE: MeshVertexAttribute =
    MeshVertexAttribute::new("Lod_Face", 921, VertexFormat::Uint32);

const POLL: Duration = Duration::from_millis(250);

const REMESH: Duration = Duration::from_millis(500);

const LOOKED_AT: usize = 8;

const MASK: i32 = 256;
const RECENTRE: i32 = 32;

static CHUNKS: AtomicU32 = AtomicU32::new(0);

pub fn chunks() -> u32 {
    CHUNKS.load(Relaxed)
}

pub struct LodPlugin;

impl Plugin for LodPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "lod.wgsl");
        app.init_resource::<Lod>().add_systems(
            Update,
            (poll, make_layer, stream, follow_origin, update_drawn)
                .chain()
                .after(FrameViewSystems),
        );
    }
}

#[derive(Default)]
struct Tile {
    entity: Option<Entity>,
    seeded: Option<Vec<Cell>>,
    seen: bool,
    meshed: Option<Instant>,
    stale: bool,
}

type Selected = (i32, i32, u32, u32, u32, bool);

#[derive(Resource, Default)]
struct Lod {
    on: bool,
    dimension: Option<Dimension>,
    seed: seed::Seed,
    tiles: HashMap<TilePos, Tile>,
    wanted: Vec<TilePos>,
    selected: Option<Selected>,
    layer: Option<SceneLayer>,
    mask: Vec<u8>,
    centre: Option<(i32, i32)>,
    masked: Option<Instant>,
    compared: Option<(u64, (i32, i32))>,
}

#[derive(Component)]
struct LodTile(IVec3);

impl Lod {
    fn clear(&mut self, commands: &mut Commands) {
        for (_, tile) in self.tiles.drain() {
            if let Some(e) = tile.entity {
                commands.entity(e).despawn();
            }
        }
        self.wanted.clear();
        self.selected = None;
        CHUNKS.store(0, Relaxed);
    }
}

fn poll(
    mut commands: Commands,
    mut lod: ResMut<Lod>,
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    shared: Res<Shared>,
) {
    let lod = &mut *lod;
    let dimension = dimension::current();
    if lod.dimension != Some(dimension) {
        lod.dimension = Some(dimension);
        lod.clear(&mut commands);
    }
    if state.screen == crate::gui::Screen::LodOptions {
        return;
    }
    let o = &state.options;
    let on = o.lod_enabled && view.in_world && !crate::renderer::terrain::pack_hides_distant();
    if lod.seed.poll(on && o.lod_seed_chunks > 0, &shared) {
        lod.clear(&mut commands);
    }
    lod.on = on && dimension != Dimension::Nether && (o.lod_cache_chunks > 0 || lod.seed.active());
    if !lod.on && !lod.tiles.is_empty() {
        lod.clear(&mut commands);
    }
}

fn make_layer(
    mut lod: ResMut<Lod>,
    lightmap: Option<Res<crate::renderer::terrain::LightmapPixels>>,
    mut images: ResMut<Assets<Image>>,
) {
    if lod.layer.is_some() || !lod.on {
        return;
    }
    let Some(lightmap) = lightmap else { return };
    lod.mask = vec![0; (MASK * MASK) as usize];
    let mut layer = SceneLayer::new(LayerKind::DistantTerrain, None);
    layer.textures = [
        Some(lightmap.image.clone()),
        Some(images.add(mask_image(lod.mask.clone()))),
        None,
    ];
    lod.layer = Some(layer);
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
    let changes = lod_cache::take_changes();
    let Lod {
        on,
        seed,
        tiles,
        wanted,
        selected,
        layer,
        ..
    } = &mut *lod;
    let Some(layer) = layer.as_ref().filter(|_| *on) else {
        return;
    };
    let o = &state.options;
    let fills_in = seed.active() && o.lod_seed_chunks > 0;
    let real = o.real_chunks();
    let radius = real + o.lod_cache_chunks + if fills_in { o.lod_seed_chunks } else { 0 };
    let eye = (view.camera_world.x, view.camera_world.z);

    if let Some((pos, cells)) = seed.step()
        && let Some(tile) = tiles.get_mut(&pos)
    {
        tile.seeded = Some(cells);
        tile.stale = true;
        tile.meshed = None;
    }
    if changes.all {
        tiles.values_mut().for_each(|tile| tile.stale = true);
    }
    for (cx, cz) in changes.columns {
        for pos in TilePos::showing(cx, cz) {
            if let Some(tile) = tiles.get_mut(&pos) {
                tile.stale = true;
                tile.seen |= pos.holds(cx, cz);
            }
        }
    }

    let square = |v: f64| (v / tile::PICKED_FOR).floor() as i32;
    let key = (
        square(eye.0),
        square(eye.1),
        real,
        radius,
        o.lod_detail,
        fills_in,
    );
    let mut changed = false;
    if *selected != Some(key) {
        if selected.is_some_and(|old| old.5 != fills_in) {
            tiles.values_mut().for_each(|tile| tile.stale = true);
        }
        *selected = Some(key);
        changed = true;
        let blocks = |chunks: u32| f64::from(chunks) * 16.0;
        *wanted = tile::select(eye, blocks(radius), o.lod_bands().map(blocks), wanted);
        lod_cache::with_columns(|columns| {
            for &pos in wanted.iter() {
                tiles.entry(pos).or_insert_with(|| Tile {
                    seen: pos.any_seen(columns),
                    stale: true,
                    ..Tile::default()
                });
            }
        });
        if fills_in {
            let mut queue: Vec<TilePos> = wanted
                .iter()
                .copied()
                .filter(|p| tiles.get(p).is_some_and(|t| t.seeded.is_none()))
                .collect();
            queue.sort_by(|a, b| b.distance(eye).total_cmp(&a.distance(eye)));
            seed.queue(queue);
        }
    }

    let mut due: Vec<TilePos> = wanted
        .iter()
        .copied()
        .filter(|pos| {
            tiles.get(pos).is_some_and(|tile| {
                tile.stale
                    && (!fills_in || tile.seen || tile.seeded.is_some())
                    && tile.meshed.is_none_or(|at| at.elapsed() >= REMESH)
            })
        })
        .collect();
    due.sort_by(|a, b| a.distance(eye).total_cmp(&b.distance(eye)));
    for pos in due.into_iter().take(LOOKED_AT) {
        let Some(tile) = tiles.get_mut(&pos) else {
            continue;
        };
        let seeded = tile.seeded.as_deref().filter(|_| fills_in);
        let ground = lod_cache::with_columns(|columns| Ground::gather(pos, columns, seeded));
        let geometry = tile::build(pos, &ground, dimension::current().cardinal());
        let empty = geometry.indices.is_empty();
        if empty {
            if let Some(old) = tile.entity.take() {
                commands.entity(old).despawn();
            }
        } else {
            let mesh = SceneLayer {
                mesh: Some(meshes.add(to_mesh(geometry))),
                ..layer.clone()
            };
            if let Some(drawn) = tile.entity {
                commands.entity(drawn).insert(mesh).remove::<Aabb>();
            } else {
                let (x, z) = pos.corner();
                let corner = IVec3::new(x, 0, z);
                let at = Transform::from_translation(origin.block_to_render(corner));
                tile.entity = Some(commands.spawn((mesh, at, LodTile(corner))).id());
            }
        }
        tile.stale = false;
        tile.meshed = Some(Instant::now());
        changed = true;
        if !empty {
            break;
        }
    }

    if !changed {
        return;
    }
    let whole = |tile: &Tile| tile.meshed.is_some() && (!fills_in || tile.seeded.is_some());
    let kept: HashSet<TilePos> = wanted.iter().copied().collect();
    let gone: Vec<TilePos> = tiles
        .iter()
        .filter(|(pos, tile)| {
            !kept.contains(pos)
                && (tile.entity.is_none()
                    || wanted
                        .iter()
                        .filter(|w| w.overlaps(**pos))
                        .all(|w| tiles.get(w).is_some_and(whole)))
        })
        .map(|(pos, _)| *pos)
        .collect();
    for pos in gone {
        if let Some(e) = tiles.remove(&pos).and_then(|tile| tile.entity) {
            commands.entity(e).despawn();
        }
    }
    let far = tiles
        .iter()
        .filter(|(_, tile)| tile.entity.is_some())
        .map(|(pos, _)| pos.distance(eye) + f64::from(pos.width()))
        .fold(0.0, f64::max);
    CHUNKS.store(
        ((far / 16.0).ceil() as u32)
            .min(radius)
            .saturating_sub(real),
        Relaxed,
    );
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
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    origin: Res<RenderOrigin>,
    mut images: ResMut<Assets<Image>>,
    mut tiles: Query<&mut SceneLayer, With<LodTile>>,
) {
    let lod = &mut *lod;
    let Some(layer) = lod.layer.as_mut().filter(|_| lod.on) else {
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
    let compared = Some((index.generation(), here));
    let mut fresh = None;
    if moved || stale || lod.compared != compared {
        lod.compared = compared;
        if moved {
            lod.centre = Some(here);
        }
        let centre = lod.centre.unwrap_or(here);
        let mut mask = vec![0u8; (MASK * MASK) as usize];
        let window = state.options.real_chunks() + 1;
        let shown =
            |&(x, z): &(i32, i32)| x.abs_diff(here.0) <= window && z.abs_diff(here.1) <= window;
        for (x, z) in index.complete_columns().filter(shown) {
            let (tx, tz) = (x - centre.0 + MASK / 2, z - centre.1 + MASK / 2);
            if (0..MASK).contains(&tx) && (0..MASK).contains(&tz) {
                mask[(tz * MASK + tx) as usize] = 255;
            }
        }
        if stale {
            lod.masked = Some(Instant::now());
        }
        let went = mask.iter().zip(&lod.mask).any(|(new, old)| new < old);
        if moved || went || (stale && mask != lod.mask) {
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
    if fresh.is_none() && layer.params[0] == first {
        return;
    }
    layer.params[0] = first;
    if fresh.is_some() {
        layer.textures[1] = fresh;
    }
    for mut tile in &mut tiles {
        tile.params = layer.params;
        tile.textures.clone_from(&layer.textures);
    }
}
