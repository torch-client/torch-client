use std::cell::RefCell;
use std::sync::Mutex;

use azalea::block::BlockState;
use azalea_core::heightmap_kind::HeightmapKind;
use azalea_core::position::{ChunkBlockPos, ChunkPos};

use crate::blocks::Blocks;
use crate::lighting::{ColumnPos, FastMap, LightMap};
use crate::renderer::{BlockGeom, TintKind};
use crate::util::biome_color::{NEUTRAL, TintMap};
use crate::util::chunk_tracking::is_in_view_distance;
use crate::util::mth::{linear_to_srgb, srgb_byte_to_linear};

pub const LEVELS: u8 = 4;
pub const BASE_STEP: i32 = 2;

const OFFSETS: [usize; LEVELS as usize] = [0, 64, 80, 84];
const SQUARES: usize = 85;
#[cfg(not(target_arch = "wasm32"))]
pub const FINEST: usize = OFFSETS[1];

const DEEPEST: i32 = 48;

const MARGIN: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Square {
    pub top: i16,
    pub bottom: i16,
    pub color: [u8; 3],
    pub light: u8,
}

impl Square {
    pub const NONE: Square = Square {
        top: i16::MIN,
        bottom: i16::MIN,
        color: [0; 3],
        light: 0,
    };

    pub fn is_none(self) -> bool {
        self.top == i16::MIN
    }

    fn over(four: [Square; 4]) -> Square {
        let (mut n, mut top, mut bottom, mut color) = (0i32, 0i32, i16::MAX, [0u32; 3]);
        let (mut block, mut sky) = (0, 0);
        for s in four.into_iter().filter(|s| !s.is_none()) {
            n += 1;
            top += i32::from(s.top);
            bottom = bottom.min(s.bottom);
            for (sum, c) in color.iter_mut().zip(s.color) {
                *sum += u32::from(c) * u32::from(c);
            }
            block = block.max(s.light & 15);
            sky = sky.max(s.light >> 4);
        }
        if n < 2 {
            return Square::NONE;
        }
        Square {
            top: (top as f32 / n as f32).round() as i16,
            bottom,
            color: color.map(|sum| (sum as f32 / n as f32).sqrt().round() as u8),
            light: sky << 4 | block,
        }
    }
}

#[derive(PartialEq, Eq)]
pub struct Column {
    squares: [Square; SQUARES],
}

impl Column {
    fn new(finest: impl Fn(usize, usize) -> Square) -> Column {
        let mut squares = [Square::NONE; SQUARES];
        for z in 0..8 {
            for x in 0..8 {
                squares[z * 8 + x] = finest(x, z);
            }
        }
        for level in 1..LEVELS as usize {
            let (side, below) = (8 >> level, 16 >> level);
            for z in 0..side {
                for x in 0..side {
                    let at = |dx: usize, dz: usize| {
                        squares[OFFSETS[level - 1] + (z * 2 + dz) * below + x * 2 + dx]
                    };
                    let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                    squares[OFFSETS[level] + z * side + x] = Square::over(four);
                }
            }
        }
        Column { squares }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn of(finest: &[Square; FINEST]) -> Column {
        Column::new(|x, z| finest[z * 8 + x])
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn finest(&self) -> &[Square] {
        &self.squares[..FINEST]
    }
}

pub type Reduced = Vec<((i32, i32), Box<Column>)>;

#[derive(Default)]
pub struct Columns(FastMap<(i32, i32), Box<Column>>);

impl Columns {
    #[cfg(not(target_arch = "wasm32"))]
    pub fn iter(&self) -> impl Iterator<Item = ((i32, i32), &Column)> {
        self.0.iter().map(|(pos, column)| (*pos, &**column))
    }

    pub fn square(&self, level: u8, x: i32, z: i32) -> Option<Square> {
        let shift = LEVELS - 1 - level;
        let side = 1 << shift;
        let column = self.0.get(&(x >> shift, z >> shift))?;
        let at = (z & (side - 1)) * side + (x & (side - 1));
        Some(column.squares[OFFSETS[usize::from(level)] + at as usize])
    }

    pub fn any_in(&self, cx: i32, cz: i32, side: i32) -> bool {
        !self.0.is_empty()
            && (cz..cz + side).any(|z| (cx..cx + side).any(|x| self.0.contains_key(&(x, z))))
    }
}

#[derive(Default)]
pub struct Changes {
    pub all: bool,
    pub columns: Vec<(i32, i32)>,
}

#[derive(Default)]
struct Store {
    columns: Columns,
    changes: Changes,
    followed: Option<(i32, i32, u32)>,
    session: u32,
}

static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn with_store<T>(f: impl FnOnce(&mut Store) -> T) -> T {
    f(STORE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default())
}

pub fn with_columns<T>(f: impl FnOnce(&Columns) -> T) -> T {
    with_store(|s| f(&s.columns))
}

pub fn take_changes() -> Changes {
    with_store(|s| std::mem::take(&mut s.changes))
}

pub fn clear() {
    with_store(|s| {
        let all = s.changes.all || !s.changes.columns.is_empty() || !s.columns.0.is_empty();
        *s = Store {
            changes: Changes {
                all,
                columns: Vec::new(),
            },
            session: s.session.wrapping_add(1),
            ..Store::default()
        };
    });
}

pub fn is_kept((x, z): (i32, i32), radius: u32, (cx, cz): (i32, i32)) -> bool {
    is_in_view_distance(x, z, radius + MARGIN, cx, cz)
}

pub fn follow((x, z): (i32, i32), radius: u32) -> Option<u32> {
    if radius == 0 {
        clear();
        return None;
    }
    with_store(|s| {
        let near = |a: i32, b: i32| a.abs_diff(b) < MARGIN;
        if s.followed
            .is_some_and(|(fx, fz, r)| r == radius && near(fx, x) && near(fz, z))
        {
            return None;
        }
        s.followed = Some((x, z, radius));
        let changed = &mut s.changes.columns;
        s.columns.0.retain(|&column, _| {
            let keep = is_kept((x, z), radius, column);
            if !keep {
                changed.push(column);
            }
            keep
        });
        Some(s.session)
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn follow_again() {
    with_store(|s| s.followed = None);
}

pub fn reduce(world: &parking_lot::RwLock<azalea_world::World>, columns: &[(i32, i32)]) -> Reduced {
    if columns.is_empty() {
        return Vec::new();
    }
    let (chunks, biomes, min_y, height) = {
        let world = world.read();
        let chunks: Vec<_> = columns
            .iter()
            .filter_map(|&(x, z)| Some(((x, z), world.chunks.get(&ChunkPos::new(x, z))?)))
            .collect();
        let biomes = crate::client::worker::biome_table(&world.registries);
        (
            chunks,
            biomes,
            world.chunks.min_y(),
            world.chunks.height() as i32,
        )
    };
    let blocks = crate::blocks::registry();
    let mut reduced = Vec::with_capacity(chunks.len());
    LOOKS.with_borrow_mut(|looks| {
        looks.use_registry(&blocks);
        for (pos, chunk) in chunks {
            let chunk = chunk.read();
            let light = crate::client::tracking::read_lock(
                crate::client::worldsync::light_map(),
                "light:lod_cache",
            );
            let mut reader = Reader {
                chunk: &chunk,
                biomes: &biomes,
                light: &light,
                blocks: &blocks,
                looks,
                pos,
                min_y,
                height,
            };
            reduced.push((pos, Box::new(reader.column())));
        }
    });
    reduced
}

pub fn insert(reduced: Reduced) {
    if reduced.is_empty() {
        return;
    }
    with_store(|s| {
        for (pos, column) in reduced {
            if s.columns.0.get(&pos) != Some(&column) {
                s.columns.0.insert(pos, column);
                s.changes.columns.push(pos);
            }
        }
    });
}

#[cfg(not(target_arch = "wasm32"))]
pub fn insert_saved(session: u32, saved: Reduced) {
    with_store(|s| {
        let Some((x, z, radius)) = s.followed.filter(|_| s.session == session) else {
            return;
        };
        for (pos, column) in saved {
            if is_kept((x, z), radius, pos) && !s.columns.0.contains_key(&pos) {
                s.columns.0.insert(pos, column);
                s.changes.columns.push(pos);
            }
        }
    });
}

#[derive(Clone, Copy)]
struct Look {
    color: [f32; 3],
    tint: Option<TintMap>,
    height: i32,
}

#[derive(Default)]
struct Looks {
    generation: u32,
    states: Vec<Option<Option<Look>>>,
}

thread_local! {
    static LOOKS: RefCell<Looks> = RefCell::default();
}

impl Looks {
    fn use_registry(&mut self, blocks: &Blocks) {
        if self.generation != blocks.generation() {
            *self = Looks {
                generation: blocks.generation(),
                states: Vec::new(),
            };
        }
    }

    fn of(&mut self, state: BlockState, blocks: &Blocks) -> Option<Look> {
        let id = usize::from(state.id());
        if id >= self.states.len() {
            self.states.resize(id + 1, None);
        }
        *self.states[id].get_or_insert_with(|| look(state, blocks))
    }
}

fn look(state: BlockState, blocks: &Blocks) -> Option<Look> {
    let sprites = blocks.sprites();
    let linear = |tile: u32| sprites.average(tile).map(srgb_byte_to_linear);
    let drawn = crate::util::block_model::block_visual_in(state, blocks);
    let baked = match &drawn.geom {
        BlockGeom::Fluid { still, lava, .. } => {
            let tint = (!lava).then_some(TintMap::Water);
            return Some(Look {
                color: linear(still.tile),
                tint,
                height: 1,
            });
        }
        BlockGeom::Model(baked) => baked,
    };
    let span = |q: &crate::blocks::BakedQuad, axis: usize| {
        let at = q.pos.map(|p| p[axis]);
        at.into_iter().fold(f32::MIN, f32::max) - at.into_iter().fold(f32::MAX, f32::min)
    };
    let top = baked
        .parts
        .iter()
        .filter_map(|part| part.choices.first())
        .flat_map(|model| &model.quads)
        .filter(|q| q.normal[1] > 0.9 && span(q, 0) * span(q, 2) >= 0.25)
        .max_by(|a, b| a.pos[0][1].total_cmp(&b.pos[0][1]));
    let Some(top) = top else {
        let water = || Look {
            color: linear(sprites.mesh_tiles().water_still.tile),
            tint: Some(TintMap::Water),
            height: 1,
        };
        return drawn.waterlogged.then(water);
    };
    let middle = [0, 1].map(|axis| top.uv.iter().map(|uv| uv[axis]).sum::<f32>() / 4.0);
    let tint = match drawn.tint_kind {
        _ if top.tint < 0 => None,
        TintKind::Grass => Some(TintMap::Grass),
        TintKind::Foliage => Some(TintMap::Foliage),
        TintKind::DryFoliage => Some(TintMap::DryFoliage),
        TintKind::Water => Some(TintMap::Water),
        TintKind::None | TintKind::Redstone(_) | TintKind::Stem(_) => None,
    };
    Some(Look {
        color: linear(sprites.tile_at(middle)),
        tint,
        height: i32::from(top.pos[0][1] >= 0.5),
    })
}

struct Reader<'a> {
    chunk: &'a azalea_world::Chunk,
    biomes: &'a [u8],
    light: &'a LightMap,
    blocks: &'a Blocks,
    looks: &'a mut Looks,
    pos: (i32, i32),
    min_y: i32,
    height: i32,
}

impl Reader<'_> {
    fn column(&mut self) -> Column {
        let mut finest = [Square::NONE; 64];
        for (i, square) in finest.iter_mut().enumerate() {
            *square = self.square((i % 8) as u8 * 2, (i / 8) as u8 * 2);
        }
        Column::new(|x, z| finest[z * 8 + x])
    }

    fn state(&self, x: u8, y: i32, z: u8) -> Option<BlockState> {
        self.chunk
            .get_block_state(&ChunkBlockPos::new(x, y, z), self.min_y)
            .filter(|&state| !crate::blocks::state_is_air(state))
    }

    fn square(&mut self, x: u8, z: u8) -> Square {
        let ceiling = self.min_y + self.height - 1;
        let heights = self.chunk.heightmaps.get(&HeightmapKind::MotionBlocking);
        let start = |x, z| heights.map_or(ceiling, |h| h.get_first_available(x, z).min(ceiling));
        let (x, z) = [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)]
            .into_iter()
            .max_by_key(|&(x, z)| start(x, z))
            .unwrap_or((x, z));
        let found = (self.min_y..=start(x, z)).rev().find_map(|y| {
            let state = self.state(x, y, z)?;
            Some((y, self.looks.of(state, self.blocks)?))
        });
        let Some((y, look)) = found else {
            return Square::NONE;
        };
        let top = y + look.height;
        let mut bottom = y;
        while y - bottom < DEEPEST && self.state(x, bottom - 1, z).is_some() {
            bottom -= 1;
        }

        let quart_y = (y >> 2).clamp(self.min_y >> 2, ((self.min_y + self.height) >> 2) - 1);
        let quart = [i32::from(x) >> 2, quart_y, i32::from(z) >> 2];
        let biome =
            crate::client::envprobe::quart_biome(self.chunk, self.min_y, self.biomes, quart);
        let ratio = look.tint.map_or(NEUTRAL, |map| map.ratio(biome));
        let (cx, cz) = self.pos;
        let (block, sky) = if self.light.is_lit(ColumnPos { x: cx, z: cz }) {
            self.light
                .at(cx * 16 + i32::from(x), top, cz * 16 + i32::from(z))
        } else {
            (0, 15)
        };
        Square {
            top: top as i16,
            bottom: bottom.min(top - 1) as i16,
            color: std::array::from_fn(|i| {
                (linear_to_srgb((look.color[i] * ratio[i]).min(1.0)) * 255.0).round() as u8
            }),
            light: sky << 4 | block,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(top: i16) -> Square {
        Square {
            top,
            bottom: top - 1,
            color: [100; 3],
            light: 0xF0,
        }
    }

    #[test]
    fn every_level_covers_the_column() {
        let mut columns = Columns::default();
        columns.0.insert(
            (-1, 2),
            Box::new(Column::new(|x, _| flat(if x < 4 { 80 } else { 64 }))),
        );
        let top = |level, x, z| columns.square(level, x, z).map(|s| s.top);
        assert_eq!(
            (top(0, -8, 16), top(0, -5, 23), top(0, -4, 16)),
            (Some(80), Some(80), Some(64))
        );
        assert_eq!((top(1, -4, 8), top(1, -1, 11)), (Some(80), Some(64)));
        assert_eq!((top(2, -2, 4), top(2, -1, 5)), (Some(80), Some(64)));
        assert_eq!(top(3, -1, 2), Some(72));
        assert_eq!(top(3, 0, 2), None);
    }

    #[test]
    fn a_lone_square_does_not_fill_a_wider_one() {
        assert!(Square::over([flat(60), Square::NONE, Square::NONE, Square::NONE]).is_none());
        assert_eq!(
            Square::over([flat(60), flat(62), Square::NONE, Square::NONE]).top,
            61
        );
    }
}
