use std::collections::HashSet;

use crate::client::lod_cache::{self, Columns, Square};

pub const SEED_CELLS: i32 = 32;
pub const SEED_SIDE: i32 = SEED_CELLS + 2;
const SEEN_CELLS: i32 = 64;
const BASE_WIDTH: i32 = SEEN_CELLS * lod_cache::BASE_STEP;
const MAX_LEVEL: u8 = lod_cache::LEVELS - 1;

pub const PICKED_FOR: f64 = 64.0;
const BUFFER: f64 = PICKED_FOR;

const UP: usize = 1;
const SIDES: [(usize, i32, i32); 4] = [(2, 0, -1), (3, 0, 1), (4, -1, 0), (5, 1, 0)];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TilePos {
    pub level: u8,
    pub x: i32,
    pub z: i32,
}

impl TilePos {
    pub fn width(self) -> i32 {
        BASE_WIDTH << self.level
    }

    pub fn corner(self) -> (i32, i32) {
        (self.x * self.width(), self.z * self.width())
    }

    pub fn distance(self, eye: (f64, f64)) -> f64 {
        let (x, z) = self.corner();
        let gap = |lo: i32, at: f64| {
            (f64::from(lo) - at)
                .max(at - f64::from(lo + self.width()))
                .max(0.0)
        };
        gap(x, eye.0).hypot(gap(z, eye.1))
    }

    pub fn overlaps(self, other: TilePos) -> bool {
        let (fine, coarse) = if self.level <= other.level {
            (self, other)
        } else {
            (other, self)
        };
        let shift = coarse.level - fine.level;
        fine.x >> shift == coarse.x && fine.z >> shift == coarse.z
    }

    fn chunks(self) -> i32 {
        self.width() / 16
    }

    pub fn holds(self, cx: i32, cz: i32) -> bool {
        let chunks = self.chunks();
        cx.div_euclid(chunks) == self.x && cz.div_euclid(chunks) == self.z
    }

    pub fn any_seen(self, columns: &Columns) -> bool {
        let chunks = self.chunks();
        columns.any_in(self.x * chunks, self.z * chunks, chunks)
    }

    pub fn showing(cx: i32, cz: i32) -> impl Iterator<Item = TilePos> {
        (0..=MAX_LEVEL).flat_map(move |level| {
            let chunks = (BASE_WIDTH / 16) << level;
            let span = move |c: i32| (c - 1).div_euclid(chunks)..=(c + 1).div_euclid(chunks);
            span(cz).flat_map(move |z| span(cx).map(move |x| TilePos { level, x, z }))
        })
    }
}

pub fn select(
    eye: (f64, f64),
    radius: f64,
    bands: [f64; MAX_LEVEL as usize],
    before: &[TilePos],
) -> Vec<TilePos> {
    struct Visit<'a> {
        eye: (f64, f64),
        radius: f64,
        bands: [f64; MAX_LEVEL as usize],
        split: HashSet<TilePos>,
        out: &'a mut Vec<TilePos>,
    }
    fn visit(pos: TilePos, v: &mut Visit) {
        let distance = pos.distance(v.eye);
        if distance > v.radius {
            return;
        }
        let buffer = if v.split.contains(&pos) { BUFFER } else { 0.0 };
        if pos.level == 0 || distance >= v.bands[usize::from(pos.level) - 1] + buffer {
            v.out.push(pos);
            return;
        }
        for i in 0..4 {
            visit(
                TilePos {
                    level: pos.level - 1,
                    x: pos.x * 2 + (i & 1),
                    z: pos.z * 2 + (i >> 1),
                },
                v,
            );
        }
    }
    let mut split = HashSet::new();
    for &tile in before {
        let mut pos = tile;
        while pos.level < MAX_LEVEL {
            pos = TilePos {
                level: pos.level + 1,
                x: pos.x >> 1,
                z: pos.z >> 1,
            };
            if !split.insert(pos) {
                break;
            }
        }
    }
    let width = f64::from(BASE_WIDTH << MAX_LEVEL);
    let cell = |v: f64| (v / width).floor() as i32;
    let mut out = Vec::new();
    let mut v = Visit {
        eye,
        radius,
        bands,
        split,
        out: &mut out,
    };
    for x in cell(eye.0 - radius)..=cell(eye.0 + radius) {
        for z in cell(eye.1 - radius)..=cell(eye.1 + radius) {
            visit(
                TilePos {
                    level: MAX_LEVEL,
                    x,
                    z,
                },
                &mut v,
            );
        }
    }
    out
}

#[cfg(seed_lod)]
pub fn shade(c: [u8; 3], by: f32) -> [u8; 3] {
    c.map(|v| (f32::from(v) * by).min(255.0) as u8)
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    top: i32,
    bottom: i32,
    color: [u8; 3],
    wall: [u8; 3],
    light: u8,
}

impl Cell {
    pub const NONE: Cell = Cell {
        top: i32::MIN,
        bottom: i32::MIN,
        color: [0; 3],
        wall: [0; 3],
        light: 0,
    };

    #[cfg(seed_lod)]
    pub fn seeded(top: i32, color: [u8; 3], wall: [u8; 3]) -> Cell {
        Cell {
            top,
            bottom: top - 32,
            color,
            wall,
            light: 0xF0,
        }
    }

    fn seen(square: Square) -> Cell {
        if square.is_none() {
            return Cell::NONE;
        }
        let (top, bottom) = (i32::from(square.top), i32::from(square.bottom));
        Cell {
            top,
            bottom,
            color: square.color,
            wall: square.color,
            light: square.light,
        }
    }

    fn is_none(self) -> bool {
        self.top == i32::MIN
    }

    fn level_with(self, other: Cell) -> bool {
        (self.top, self.color, self.light) == (other.top, other.color, other.light)
    }
}

pub struct Ground {
    cells: Vec<Cell>,
    side: i32,
}

impl Ground {
    pub fn gather(pos: TilePos, columns: &Columns, seeded: Option<&[Cell]>) -> Ground {
        if !pos.any_seen(columns) {
            return Ground {
                side: SEED_CELLS,
                cells: seeded.map_or(Vec::new(), <[Cell]>::to_vec),
            };
        }
        let mut cells = Vec::with_capacity(((SEEN_CELLS + 2) * (SEEN_CELLS + 2)) as usize);
        for z in -1..=SEEN_CELLS {
            for x in -1..=SEEN_CELLS {
                let square =
                    columns.square(pos.level, pos.x * SEEN_CELLS + x, pos.z * SEEN_CELLS + z);
                cells.push(match (square, seeded) {
                    (Some(square), _) => Cell::seen(square),
                    (None, Some(seeded)) => {
                        let (x, z) = (x.div_euclid(2) + 1, z.div_euclid(2) + 1);
                        seeded[(z * SEED_SIDE + x) as usize]
                    }
                    (None, None) => Cell::NONE,
                });
            }
        }
        Ground {
            cells,
            side: SEEN_CELLS,
        }
    }

    fn at(&self, x: i32, z: i32) -> Cell {
        self.cells[((z + 1) * (self.side + 2) + x + 1) as usize]
    }
}

#[derive(Default)]
pub struct Geometry {
    pub positions: Vec<[f32; 3]>,
    pub colors: Vec<[u8; 4]>,
    pub faces: Vec<u32>,
    pub indices: Vec<u32>,
}

impl Geometry {
    fn quad(
        &mut self,
        corners: [[f32; 3]; 4],
        color: [u8; 3],
        light: u8,
        face: usize,
        shades: &[f32; 6],
    ) {
        let base = self.positions.len() as u32;
        let [r, g, b] = color;
        let shade = (shades[face] * 255.0).round() as u32;
        self.positions.extend(corners);
        self.colors.extend([[r, g, b, light]; 4]);
        self.faces.extend([face as u32 | shade << 8; 4]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
}

pub fn build(pos: TilePos, ground: &Ground, shades: &[f32; 6]) -> Geometry {
    let mut out = Geometry::default();
    if ground.cells.is_empty() {
        return out;
    }
    let side = ground.side;
    let step = pos.width() / side;
    let block = |v: i32| (v * step) as f32;
    for z in 0..side {
        let mut x = 0;
        while x < side {
            let here = ground.at(x, z);
            let mut end = x + 1;
            while end < side && ground.at(end, z).level_with(here) {
                end += 1;
            }
            if !here.is_none() {
                let (west, east, north, south, y) = (
                    block(x),
                    block(end),
                    block(z),
                    block(z + 1),
                    here.top as f32,
                );
                let top = [
                    [west, y, north],
                    [west, y, south],
                    [east, y, south],
                    [east, y, north],
                ];
                out.quad(top, here.color, here.light, UP, shades);
            }
            x = end;
        }
        for x in 0..side {
            let here = ground.at(x, z);
            if here.is_none() {
                continue;
            }
            for (face, dx, dz) in SIDES {
                let (nx, nz) = (x + dx, z + dz);
                let next = ground.at(nx, nz);
                let mut bottom = if next.is_none() {
                    here.bottom
                } else {
                    next.top
                };
                if !(0..side).contains(&nx) || !(0..side).contains(&nz) {
                    bottom = bottom.min(here.top) - step * 2 - 8;
                }
                if bottom >= here.top {
                    continue;
                }
                let (west, east, north, south) = (block(x), block(x + 1), block(z), block(z + 1));
                let (low, high) = (bottom as f32, here.top as f32);
                let ((ax, az), (bx, bz)) = match face {
                    2 => ((east, north), (west, north)),
                    3 => ((west, south), (east, south)),
                    4 => ((west, north), (west, south)),
                    _ => ((east, south), (east, north)),
                };
                let corners = [[ax, high, az], [ax, low, az], [bx, low, bz], [bx, high, bz]];
                out.quad(corners, here.wall, here.light, face, shades);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_covers_the_radius_once() {
        let tiles = select((100.0, -37.0), 3072.0, [384.0, 640.0, 1152.0], &[]);
        for (i, a) in tiles.iter().enumerate() {
            assert!(tiles[i + 1..].iter().all(|b| !a.overlaps(*b)), "{a:?}");
        }
        for (x, z) in [(100, -37), (-2900, -37), (100, 3000), (2000, -2000)] {
            let holds = |t: &&TilePos| {
                let (cx, cz) = t.corner();
                (cx..cx + t.width()).contains(&x) && (cz..cz + t.width()).contains(&z)
            };
            assert_eq!(tiles.iter().filter(holds).count(), 1, "{x} {z}");
        }
    }

    #[test]
    fn a_band_holds_nothing_coarser_than_its_level() {
        let (eye, bands) = ((100.0, -37.0), [384.0, 640.0, 1152.0]);
        for tile in select(eye, 3072.0, bands, &[]) {
            if tile.level > 0 {
                assert!(
                    tile.distance(eye) >= bands[usize::from(tile.level) - 1],
                    "{tile:?}"
                );
            }
        }
    }

    #[test]
    fn a_split_tile_stays_split_inside_the_buffer() {
        let pick =
            |x: f64, before: &[TilePos]| select((x, 0.0), 3072.0, [384.0, 640.0, 1152.0], before);
        let tile = TilePos {
            level: 1,
            x: 2,
            z: 0,
        };
        assert!(pick(127.0, &[]).contains(&tile));
        let near = pick(129.0, &[]);
        assert!(!near.contains(&tile));
        assert!(!pick(127.0, &near).contains(&tile));
        assert!(pick(129.0 - BUFFER - 2.0, &near).contains(&tile));
    }

    #[test]
    fn a_chunk_shows_in_its_own_tile_and_the_one_it_borders() {
        let shown: Vec<TilePos> = TilePos::showing(8, 3).collect();
        for x in [0, 1] {
            assert!(shown.contains(&TilePos { level: 0, x, z: 0 }));
        }
        assert!(!shown.contains(&TilePos {
            level: 0,
            x: 2,
            z: 0
        }));
        assert!(shown.contains(&TilePos {
            level: 3,
            x: 0,
            z: 0
        }));
    }

    #[test]
    fn quads_face_outwards() {
        let mut g = Geometry::default();
        g.quad(
            [
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
            ],
            [9; 3],
            0xF0,
            UP,
            &[1.0; 6],
        );
        let p = |i: usize| bevy::math::Vec3::from(g.positions[g.indices[i] as usize]);
        assert!((p(1) - p(0)).cross(p(2) - p(0)).y > 0.0);
    }
}
