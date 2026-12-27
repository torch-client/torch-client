use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::client::world_seed;
use crate::platform::time::Instant;
use crate::renderer::dimension::{self, Dimension};
use crate::renderer::systems::Shared;
use crate::singleplayer::locate::{self, Surface, TwSurfacePoint, TwSurfaceTile};
use crate::util::biome_color;

use super::tile::{Cell, SEED_CELLS, SEED_SIDE, TilePos, shade};

const POLL: Duration = Duration::from_millis(250);

const IN_FLIGHT: usize = 8;

const POINTS: usize = (SEED_SIDE * SEED_SIDE) as usize;
const SEA_LEVEL: i32 = 63;

static TYPED: AtomicU32 = AtomicU32::new(0);

pub fn seed_changed() {
    TYPED.fetch_add(1, Relaxed);
}

#[derive(Default)]
pub struct Seed {
    source: Option<Source>,
    typed: Option<(world_seed::Key, u32, String)>,
    polled: Option<Instant>,
}

impl Seed {
    pub fn poll(&mut self, wanted: bool, shared: &Shared) -> bool {
        let on = wanted
            && (self.source.is_some() || dimension::current() == Dimension::Overworld)
            && locate::available();
        if on && self.polled.is_some_and(|at| at.elapsed() < POLL) {
            return false;
        }
        let seed = if on {
            self.polled = Some(Instant::now());
            let key = world_seed::key(&shared.0);
            let edits = TYPED.load(Relaxed);
            if !self
                .typed
                .as_ref()
                .is_some_and(|(k, n, _)| *k == key && *n == edits)
            {
                let text = world_seed::typed(&key);
                self.typed = Some((key, edits, text));
            }
            self.typed
                .as_ref()
                .and_then(|(key, _, text)| world_seed::resolve(key, text))
                .map(|(seed, _)| seed)
        } else {
            self.polled = None;
            None
        };
        if self.source.as_ref().map(|s| s.seed) == seed {
            return false;
        }
        self.source = seed.map(Source::new);
        true
    }

    pub fn active(&self) -> bool {
        dimension::current() == Dimension::Overworld
            && self
                .source
                .as_ref()
                .is_some_and(|s| !s.failed && !matches!(s.surface.get(), Some(None)))
    }

    pub fn queue(&mut self, tiles: Vec<TilePos>) {
        if let Some(source) = &mut self.source {
            source.queue = tiles;
            source.queue.retain(|pos| !source.asked.contains(pos));
        }
    }

    pub fn step(&mut self) -> Option<(TilePos, Vec<Cell>)> {
        self.source.as_mut()?.step()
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
            let _ = surface.set(None);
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

    fn step(&mut self) -> Option<(TilePos, Vec<Cell>)> {
        let surface = self.surface.get()?.as_ref()?;
        if self.failed {
            return None;
        }
        while self.asked.len() < IN_FLIGHT
            && let Some(pos) = self.queue.pop()
        {
            surface.request(samples(pos));
            self.asked.push(pos);
        }
        if self.asked.is_empty() {
            return None;
        }
        let (tile, points) = match surface.poll(POINTS) {
            Ok(polled) => polled?,
            Err(e) => {
                crate::log_warn!("lod", "no more seeded terrain: {e}");
                self.failed = true;
                return None;
            }
        };
        let i = self.asked.iter().position(|&p| samples(p) == tile)?;
        let pos = self.asked.swap_remove(i);
        if points.len() != POINTS {
            return None;
        }
        let looks = self.looks.get_or_insert_with(|| Looks::read(surface));
        Some((pos, cells(&points, looks, self.seed, pos)))
    }
}

fn samples(pos: TilePos) -> TwSurfaceTile {
    let step = pos.width() / SEED_CELLS;
    let (x, z) = pos.corner();
    let start = step / 2 / 4 * 4 - step;
    TwSurfaceTile {
        x: x + start,
        z: z + start,
        step: step as u32,
        size: SEED_SIDE as u32,
    }
}

fn cells(points: &[TwSurfacePoint], looks: &Looks, seed: i64, pos: TilePos) -> Vec<Cell> {
    let at = |i: usize| (i as i32 % SEED_SIDE - 1, i as i32 / SEED_SIDE - 1);
    points
        .iter()
        .enumerate()
        .map(|(i, &point)| {
            let (cx, cz) = at(i);
            let roll = hash(seed, pos.x * SEED_CELLS + cx, pos.z * SEED_CELLS + cz);
            looks
                .0
                .get(usize::from(point.biome))
                .map_or(Cell::NONE, |look| cell(look, point, pos.level, roll))
        })
        .collect()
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

struct Looks(Vec<Look>);

impl Looks {
    fn read(surface: &Surface) -> Looks {
        let names = (0..).map_while(|id| surface.biome(id));
        Looks(
            names
                .map(|name| Look::of(name.strip_prefix("minecraft:").unwrap_or(&name)))
                .collect(),
        )
    }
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
        return Cell::seeded(SEA_LEVEL, look.water, look.water);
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
            return Cell::seeded(height, ground, wall);
        }
        let leaves = shade(look.leaves, 0.85 + 0.25 * vary);
        return Cell::seeded(
            height + look.tree_height + (vary * 3.0) as i32,
            leaves,
            leaves,
        );
    }
    let cover = (look.trees * 1.3).min(1.0);
    let color = shade(mix(ground, look.leaves, cover), 0.94 + 0.12 * vary * cover);
    Cell::seeded(
        height + (look.tree_height as f32 * cover * (0.6 + 0.4 * vary)) as i32,
        color,
        color,
    )
}
