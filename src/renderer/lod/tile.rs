use crate::singleplayer::locate::{Surface, TwSurfacePoint, TwSurfaceTile};
use crate::util::biome_color;

const CELLS: i32 = 64;
const SIDE: i32 = CELLS + 2;
pub const POINTS: usize = (SIDE * SIDE) as usize;
const BASE_STEP: i32 = 4;
const MAX_LEVEL: u8 = 3;
const SEA_LEVEL: i32 = 63;

const UP: usize = 1;
const SIDES: [(usize, i32, i32); 4] = [(2, 0, -1), (3, 0, 1), (4, -1, 0), (5, 1, 0)];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TilePos {
    pub level: u8,
    pub x: i32,
    pub z: i32,
}

impl TilePos {
    fn step(self) -> i32 {
        BASE_STEP << self.level
    }

    fn width(self) -> i32 {
        CELLS * self.step()
    }

    pub fn corner(self) -> (i32, i32) {
        (self.x * self.width(), self.z * self.width())
    }

    pub fn samples(self) -> TwSurfaceTile {
        let step = self.step();
        let (x, z) = self.corner();
        let start = step / 2 / 4 * 4 - step;
        TwSurfaceTile {
            x: x + start,
            z: z + start,
            step: step as u32,
            size: SIDE as u32,
        }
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
}

pub fn select(eye: (f64, f64), radius: f64) -> Vec<TilePos> {
    fn visit(pos: TilePos, eye: (f64, f64), radius: f64, out: &mut Vec<TilePos>) {
        let distance = pos.distance(eye);
        if distance > radius {
            return;
        }
        if pos.level == 0 || distance >= f64::from(pos.width()) {
            out.push(pos);
            return;
        }
        for i in 0..4 {
            let child = TilePos {
                level: pos.level - 1,
                x: pos.x * 2 + (i & 1),
                z: pos.z * 2 + (i >> 1),
            };
            visit(child, eye, radius, out);
        }
    }
    let width = f64::from(CELLS * (BASE_STEP << MAX_LEVEL));
    let cell = |v: f64| (v / width).floor() as i32;
    let mut out = Vec::new();
    for x in cell(eye.0 - radius)..=cell(eye.0 + radius) {
        for z in cell(eye.1 - radius)..=cell(eye.1 + radius) {
            visit(
                TilePos {
                    level: MAX_LEVEL,
                    x,
                    z,
                },
                eye,
                radius,
                &mut out,
            );
        }
    }
    out
}

struct Look {
    ground: [u8; 3],
    water: [u8; 3],
    leaves: [u8; 3],
    trees: f32,
    tree_height: i32,
    snow_from: i32,
}

const GRASS: [u8; 3] = [149, 149, 149];
const LEAVES: [u8; 3] = [148, 149, 148];
const WATER: [u8; 3] = [178, 178, 178];
const SAND: [u8; 3] = [219, 208, 164];
const STONE: [u8; 3] = [126, 126, 126];
const SNOW: [u8; 3] = [249, 254, 254];
const ICE: [u8; 3] = [146, 184, 254];
const GRAVEL: [u8; 3] = [133, 129, 128];
const PODZOL: [u8; 3] = [95, 65, 24];
const MYCELIUM: [u8; 3] = [112, 99, 102];
const MUD: [u8; 3] = [61, 58, 61];
const CALCITE: [u8; 3] = [225, 226, 222];
const ORANGE_TERRACOTTA: [u8; 3] = [162, 84, 38];
const CHERRY_LEAVES: [u8; 3] = [233, 177, 204];
const PALE_LEAVES: [u8; 3] = [122, 127, 119];
const EVERGREEN: [u8; 3] = [0x61, 0x99, 0x61];
const BIRCH: [u8; 3] = [0x80, 0xA7, 0x55];

fn tint(a: [u8; 3], b: [u8; 3]) -> [u8; 3] {
    std::array::from_fn(|i| (u16::from(a[i]) * u16::from(b[i]) / 255) as u8)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t) as u8)
}

fn shade(c: [u8; 3], by: f32) -> [u8; 3] {
    c.map(|v| (f32::from(v) * by).min(255.0) as u8)
}

impl Look {
    fn of(name: &str) -> Look {
        let index = biome_color::biome_index(name).unwrap_or(u8::MAX);
        let env = biome_color::env(index);
        let tints = biome_color::absolute(index);
        let grass = tint(GRASS, tints.grass);
        let ground = match name {
            "desert" | "beach" | "snowy_beach" => SAND,
            "badlands" | "eroded_badlands" | "wooded_badlands" => ORANGE_TERRACOTTA,
            "stony_shore" => STONE,
            "stony_peaks" => CALCITE,
            "windswept_gravelly_hills" => GRAVEL,
            "old_growth_pine_taiga" | "old_growth_spruce_taiga" => PODZOL,
            "mushroom_fields" => MYCELIUM,
            "mangrove_swamp" => MUD,
            _ => grass,
        };
        let leaves = match name {
            "cherry_grove" => CHERRY_LEAVES,
            "pale_garden" => PALE_LEAVES,
            "birch_forest" | "old_growth_birch_forest" => tint(LEAVES, BIRCH),
            "taiga"
            | "snowy_taiga"
            | "old_growth_pine_taiga"
            | "old_growth_spruce_taiga"
            | "grove"
            | "windswept_hills"
            | "windswept_forest" => tint(LEAVES, EVERGREEN),
            _ => tint(LEAVES, tints.foliage),
        };
        let (trees, tree_height) = match name {
            "dark_forest" => (0.85, 8),
            "pale_garden" => (0.8, 8),
            "mangrove_swamp" => (0.75, 8),
            "jungle" | "bamboo_jungle" => (0.75, 13),
            "old_growth_pine_taiga" | "old_growth_spruce_taiga" => (0.55, 15),
            "old_growth_birch_forest" => (0.5, 10),
            "forest" | "birch_forest" | "dappled_forest" => (0.5, 6),
            "taiga" | "snowy_taiga" => (0.5, 8),
            "grove" | "flower_forest" | "windswept_forest" => (0.3, 7),
            "cherry_grove" | "swamp" | "wooded_badlands" => (0.25, 7),
            "sparse_jungle" => (0.12, 8),
            "savanna" | "savanna_plateau" | "windswept_savanna" => (0.06, 6),
            "windswept_hills" => (0.04, 7),
            "plains" | "sunflower_plains" | "snowy_plains" | "meadow" => (0.005, 6),
            _ => (0.0, 0),
        };
        let snow_from = if !env.has_precipitation {
            i32::MAX
        } else if env.temperature < 0.15 {
            i32::MIN
        } else {
            80 + ((env.temperature - 0.15) * 800.0) as i32
        };
        let water = if snow_from == i32::MIN {
            ICE
        } else {
            tint(WATER, tints.water)
        };
        Look {
            ground,
            water,
            leaves,
            trees,
            tree_height,
            snow_from,
        }
    }
}

pub struct Looks(Vec<Look>);

impl Looks {
    pub fn read(surface: &Surface) -> Looks {
        let names = (0..).map_while(|id| surface.biome(id));
        Looks(
            names
                .map(|name| Look::of(name.strip_prefix("minecraft:").unwrap_or(&name)))
                .collect(),
        )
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
    fn quad(&mut self, corners: [[f32; 3]; 4], color: [u8; 3], face: usize, shades: &[f32; 6]) {
        let base = self.positions.len() as u32;
        let [r, g, b] = shade(color, shades[face]);
        self.positions.extend(corners);
        self.colors.extend([[r, g, b, 255]; 4]);
        self.faces.extend([face as u32; 4]);
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
struct Cell {
    top: i32,
    color: [u8; 3],
    wall: [u8; 3],
}

fn hash(seed: i64, x: i32, z: i32) -> u64 {
    let mut h = seed as u64 ^ (u64::from(x as u32) << 32 | u64::from(z as u32));
    h = h.wrapping_add(0x9E37_79B9_7F4A_7C15);
    h = (h ^ (h >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    h ^ (h >> 31)
}

fn cell(look: &Look, point: TwSurfacePoint, level: u8, roll: u64) -> Cell {
    let height = i32::from(point.height);
    if height < SEA_LEVEL {
        return Cell {
            top: SEA_LEVEL,
            color: look.water,
            wall: look.water,
        };
    }
    let ground = if height >= look.snow_from {
        SNOW
    } else {
        look.ground
    };
    let chance = (roll & 0xFFFF) as f32 / 65536.0;
    let vary = (roll >> 16 & 0xFF) as f32 / 255.0;
    if level < 2 {
        if chance >= look.trees {
            let wall = if ground == look.ground {
                mix(ground, STONE, 0.35)
            } else {
                ground
            };
            return Cell {
                top: height,
                color: ground,
                wall,
            };
        }
        let leaves = shade(look.leaves, 0.85 + 0.25 * vary);
        return Cell {
            top: height + look.tree_height + (vary * 3.0) as i32,
            color: leaves,
            wall: leaves,
        };
    }
    let cover = (look.trees * 1.3).min(1.0);
    let color = shade(mix(ground, look.leaves, cover), 0.94 + 0.12 * vary * cover);
    Cell {
        top: height + (look.tree_height as f32 * cover * (0.6 + 0.4 * vary)) as i32,
        color,
        wall: color,
    }
}

pub fn build(
    points: &[TwSurfacePoint],
    looks: &Looks,
    seed: i64,
    pos: TilePos,
    shades: &[f32; 6],
) -> Geometry {
    let step = pos.step();
    let cells: Vec<Cell> = points
        .iter()
        .enumerate()
        .map(|(i, &point)| {
            let (cx, cz) = (i as i32 % SIDE - 1, i as i32 / SIDE - 1);
            let roll = hash(seed, pos.x * CELLS + cx, pos.z * CELLS + cz);
            looks
                .0
                .get(usize::from(point.biome))
                .map_or(Cell::default(), |look| cell(look, point, pos.level, roll))
        })
        .collect();
    let at = |x: i32, z: i32| cells[((z + 1) * SIDE + x + 1) as usize];

    let mut out = Geometry::default();
    let block = |v: i32| (v * step) as f32;
    for z in 0..CELLS {
        let mut x = 0;
        while x < CELLS {
            let here = at(x, z);
            let mut end = x + 1;
            while end < CELLS && at(end, z) == here {
                end += 1;
            }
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
            out.quad(top, here.color, UP, shades);
            x = end;
        }
        for x in 0..CELLS {
            let here = at(x, z);
            for (face, dx, dz) in SIDES {
                let (nx, nz) = (x + dx, z + dz);
                let mut bottom = at(nx, nz).top;
                if !(0..CELLS).contains(&nx) || !(0..CELLS).contains(&nz) {
                    bottom = bottom.min(here.top) - step * 2;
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
                out.quad(corners, here.wall, face, shades);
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
        let tiles = select((100.0, -37.0), 3072.0);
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
            UP,
            &[1.0; 6],
        );
        let p = |i: usize| bevy::math::Vec3::from(g.positions[g.indices[i] as usize]);
        assert!((p(1) - p(0)).cross(p(2) - p(0)).y > 0.0);
    }
}
