const W: i32 = 18;
const LAYER: i32 = W * W;
const LAVA_BIT: u8 = 0x80;

pub struct Occupancy {
    x_base: i32,
    z_base: i32,
    y_base: i32,
    y_count: i32,
    solid: Vec<u64>,
    filled: Vec<u64>,
    seen: Vec<u64>,
    full: Vec<u64>,
    light: Vec<u8>,
    emission: Vec<u8>,
    emissive: Vec<u64>,
    fluid: Vec<u8>,
    cull_group: Vec<u32>,
    biome: Vec<u8>,
}

impl Occupancy {
    pub fn new(x_base: i32, z_base: i32, y_base: i32, y_count: i32) -> Self {
        let mut occ = Self {
            x_base: 0,
            z_base: 0,
            y_base: 0,
            y_count: 0,
            solid: Vec::new(),
            filled: Vec::new(),
            seen: Vec::new(),
            full: Vec::new(),
            light: Vec::new(),
            emission: Vec::new(),
            emissive: Vec::new(),
            fluid: Vec::new(),
            cull_group: Vec::new(),
            biome: Vec::new(),
        };
        occ.reset(x_base, z_base, y_base, y_count);
        occ
    }

    pub fn reset(&mut self, x_base: i32, z_base: i32, y_base: i32, y_count: i32) {
        self.x_base = x_base;
        self.z_base = z_base;
        self.y_base = y_base;
        self.y_count = y_count;
        let cells = (LAYER * y_count) as usize;
        self.solid.clear();
        self.solid.resize(cells.div_ceil(64), 0);
        self.filled.clear();
        self.filled.resize(cells.div_ceil(64), 0);
        self.full.clear();
        self.full.resize(cells.div_ceil(64), 0);
        self.fluid.clear();
        self.fluid.resize(cells, 0);
        self.emission.clear();
        self.emission.resize(cells, 0);
        self.emissive.clear();
        self.emissive.resize(cells.div_ceil(64), 0);
        self.light.clear();
        self.light.resize(cells, 0xF0);
        self.cull_group.clear();
        self.cull_group.resize(cells, 0);
        self.biome.clear();
        self.biome.resize(cells, u8::MAX);
    }

    #[inline]
    pub fn covers_y(&self, y: i32) -> bool {
        y >= self.y_base && y < self.y_base + self.y_count
    }

    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let px = x - self.x_base + 1;
        let pz = z - self.z_base + 1;
        let py = y - self.y_base;
        if px < 0 || px >= W || pz < 0 || pz >= W || py < 0 || py >= self.y_count {
            return None;
        }
        Some((py * LAYER + px * W + pz) as usize)
    }

    #[inline]
    pub fn set_solid(&mut self, x: i32, y: i32, z: i32) {
        if let Some(i) = self.index(x, y, z) {
            bit_set(&mut self.solid, i);
        }
    }

    #[inline]
    pub fn set_filled(&mut self, x: i32, y: i32, z: i32) {
        if let Some(i) = self.index(x, y, z) {
            bit_set(&mut self.filled, i);
        }
    }

    #[inline]
    pub fn set_full_cube(&mut self, x: i32, y: i32, z: i32) {
        if let Some(i) = self.index(x, y, z) {
            bit_set(&mut self.full, i);
        }
    }

    #[inline]
    pub fn set_emission(&mut self, x: i32, y: i32, z: i32, emission: u8) {
        if let Some(i) = self.index(x, y, z) {
            self.emission[i] = emission;
        }
    }

    #[inline]
    pub fn set_emissive(&mut self, x: i32, y: i32, z: i32) {
        if let Some(i) = self.index(x, y, z) {
            bit_set(&mut self.emissive, i);
        }
    }

    #[inline]
    pub fn is_emissive(&self, x: i32, y: i32, z: i32) -> bool {
        match self.index(x, y, z) {
            Some(i) => bit_get(&self.emissive, i),
            None => false,
        }
    }

    #[inline]
    pub fn set_cull_group(&mut self, x: i32, y: i32, z: i32, group: u32) {
        if let Some(i) = self.index(x, y, z) {
            self.cull_group[i] = group;
        }
    }

    #[inline]
    pub fn set_biome(&mut self, x: i32, y: i32, z: i32, biome: u8) {
        if let Some(i) = self.index(x, y, z) {
            self.biome[i] = biome;
        }
    }

    #[inline]
    pub fn biome(&self, x: i32, y: i32, z: i32) -> u8 {
        match self.index(x, y, z) {
            Some(i) => self.biome[i],
            None => u8::MAX,
        }
    }

    #[inline]
    pub fn set_light(&mut self, x: i32, y: i32, z: i32, block: u8, sky: u8) {
        if let Some(i) = self.index(x, y, z) {
            self.light[i] = (block & 15) | (sky & 15) << 4;
        }
    }

    pub fn set_light_z_run(&mut self, x: i32, y: i32, z0: i32, z1: i32, block: u8, sky: u8) {
        match (self.index(x, y, z0), self.index(x, y, z1)) {
            (Some(a), Some(b)) if a <= b => self.light[a..=b].fill((block & 15) | (sky & 15) << 4),
            _ => {
                for z in z0..=z1 {
                    self.set_light(x, y, z, block, sky);
                }
            }
        }
    }

    #[inline]
    pub fn fill_light_constant(&mut self, block: u8, sky: u8) {
        self.light.fill((block & 15) | (sky & 15) << 4);
    }

    #[inline]
    pub fn y_window(&self) -> (i32, i32) {
        (self.y_base, self.y_count)
    }

    #[inline]
    pub fn origin(&self) -> (i32, i32) {
        (self.x_base, self.z_base)
    }

    #[inline]
    pub fn is_full_cube(&self, x: i32, y: i32, z: i32) -> bool {
        match self.index(x, y, z) {
            Some(i) => bit_get(&self.full, i),
            None => false,
        }
    }

    #[inline]
    pub fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        match self.index(x, y, z) {
            Some(i) => self.light[i] & 15,
            None => 0,
        }
    }

    #[inline]
    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        match self.index(x, y, z) {
            Some(i) => self.light[i] >> 4,
            None => 15,
        }
    }

    #[inline]
    pub fn emission(&self, x: i32, y: i32, z: i32) -> u8 {
        match self.index(x, y, z) {
            Some(i) => self.emission[i],
            None => 0,
        }
    }

    #[inline]
    pub fn set_fluid(&mut self, x: i32, y: i32, z: i32, amount: u8, lava: bool) {
        if let Some(i) = self.index(x, y, z) {
            self.fluid[i] = amount | if lava { LAVA_BIT } else { 0 };
        }
    }

    #[inline]
    pub fn same_fluid(&self, x: i32, y: i32, z: i32, lava: bool) -> bool {
        match self.index(x, y, z) {
            Some(i) => self.fluid[i] != 0 && (self.fluid[i] & LAVA_BIT != 0) == lava,
            None => false,
        }
    }

    #[inline]
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        match self.index(x, y, z) {
            Some(i) => bit_get(&self.solid, i),
            None => false,
        }
    }

    #[inline]
    pub fn same_cull_group(&self, x: i32, y: i32, z: i32, group: u32) -> bool {
        if group == 0 {
            return false;
        }
        match self.index(x, y, z) {
            Some(i) => self.cull_group[i] == group,
            None => false,
        }
    }

    #[inline]
    pub fn takes_fluid_overlay(&self, x: i32, y: i32, z: i32) -> bool {
        use crate::util::block_model::{MANGROVE_ROOTS_CULL_GROUP, POWDER_SNOW_CULL_GROUP};
        match self.index(x, y, z) {
            Some(i) => {
                let group = self.cull_group[i];
                group != 0 && group != POWDER_SNOW_CULL_GROUP && group != MANGROVE_ROOTS_CULL_GROUP
            }
            None => false,
        }
    }

    #[inline]
    pub fn fluid_amount(&self, x: i32, y: i32, z: i32) -> u8 {
        match self.index(x, y, z) {
            Some(i) => self.fluid[i] & !LAVA_BIT,
            None => 0,
        }
    }

    #[inline]
    pub fn fluid_own_height(&self, x: i32, y: i32, z: i32) -> f32 {
        let amount = self.fluid_amount(x, y, z);
        if amount == 0 {
            0.0
        } else {
            super::fluid_surface(amount)
        }
    }

    #[inline]
    pub fn enclosed(&self, x: i32, y: i32, z: i32) -> bool {
        self.is_solid(x, y + 1, z)
            && self.is_solid(x, y - 1, z)
            && self.is_solid(x + 1, y, z)
            && self.is_solid(x - 1, y, z)
            && self.is_solid(x, y, z + 1)
            && self.is_solid(x, y, z - 1)
    }
}

pub enum Beyond {
    Solid,
    Air,
    Open,
}

const STEPS: [[i32; 3]; 6] = [
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
    [0, -1, 0],
    [0, 1, 0],
];

impl Occupancy {
    pub fn seal_air_pockets(
        &mut self,
        max: usize,
        hidden: impl Fn([i32; 3]) -> bool,
        mut beyond: impl FnMut([i32; 3]) -> Beyond,
    ) {
        let cells = (LAYER * self.y_count) as usize;
        self.seen.clear();
        self.seen.resize(cells.div_ceil(64), 0);
        let max = max.clamp(1, 8);
        let mut pocket = [[0i32; 3]; 8];
        for w in 0..self.filled.len() {
            let mut open = !(self.filled[w] | self.solid[w]);
            let tail = cells - w * 64;
            if tail < 64 {
                open &= (1u64 << tail) - 1;
            }
            while open != 0 {
                let start = w * 64 + open.trailing_zeros() as usize;
                open &= open - 1;
                if bit_get(&self.seen, start) {
                    continue;
                }
                bit_set(&mut self.seen, start);
                pocket[0] = self.world(start);
                let mut len = 1;
                let mut head = 0;
                let mut sealed = true;
                'grow: while head < len {
                    let [x, y, z] = pocket[head];
                    head += 1;
                    for [dx, dy, dz] in STEPS {
                        let next = [x + dx, y + dy, z + dz];
                        if pocket[..len].contains(&next) {
                            continue;
                        }
                        match self.index(next[0], next[1], next[2]) {
                            Some(i) => {
                                if bit_get(&self.solid, i) {
                                    continue;
                                }
                                if bit_get(&self.filled, i) || bit_get(&self.seen, i) {
                                    sealed = false;
                                    break 'grow;
                                }
                                bit_set(&mut self.seen, i);
                            }
                            None => match beyond(next) {
                                Beyond::Solid => continue,
                                Beyond::Air => {}
                                Beyond::Open => {
                                    sealed = false;
                                    break 'grow;
                                }
                            },
                        }
                        if len == max {
                            sealed = false;
                            break 'grow;
                        }
                        pocket[len] = next;
                        len += 1;
                    }
                }
                if sealed && !pocket[..len].iter().any(|&c| hidden(c)) {
                    for &[x, y, z] in &pocket[..len] {
                        if let Some(i) = self.index(x, y, z) {
                            bit_set(&mut self.solid, i);
                        }
                    }
                }
            }
        }
    }

    #[inline]
    fn world(&self, i: usize) -> [i32; 3] {
        let i = i as i32;
        let (py, rest) = (i / LAYER, i % LAYER);
        let (px, pz) = (rest / W, rest % W);
        [px + self.x_base - 1, py + self.y_base, pz + self.z_base - 1]
    }
}

#[inline]
fn bit_get(bits: &[u64], i: usize) -> bool {
    bits[i >> 6] & (1u64 << (i & 63)) != 0
}

#[inline]
fn bit_set(bits: &mut [u64], i: usize) {
    bits[i >> 6] |= 1u64 << (i & 63);
}
