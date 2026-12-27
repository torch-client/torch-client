use crate::util::biome_color::{NEUTRAL, TintMap, blend_sources};
use crate::util::mth::SRGB_BYTES;

const CELLS: usize = 6;
const LAYER_CELLS: usize = CELLS * CELLS;
const FIRST_OWN: usize = CELLS + 1;
const FULL: u16 = 25;

type Layer = [u8; LAYER_CELLS];

pub type BlendCells = [Layer; 4];

#[inline]
pub fn blend_cell(dx: i32, dz: i32, x: u8, z: u8) -> usize {
    let at = |d: i32, cell: u8| (4 * d + 1 + i32::from(cell)) as usize;
    at(dz, z) * CELLS + at(dx, x)
}

struct Table {
    layer: u8,
    colour: [[u8; 3]; 256],
    ratio: [[f32; 3]; 256],
}

#[derive(Default)]
pub struct BiomeBlend {
    cells: Vec<BlendCells>,
    tables: Vec<Table>,
    section: usize,
    mixed: u8,
}

impl BiomeBlend {
    pub fn begin(&mut self, sections: usize) {
        self.cells.clear();
        self.cells.resize(sections, [[u8::MAX; LAYER_CELLS]; 4]);
        self.mixed = 0;
        self.tables.resize_with(TintMap::COUNT, || Table {
            layer: u8::MAX,
            colour: [[0; 3]; 256],
            ratio: [NEUTRAL; 256],
        });
    }

    pub fn cells_mut(&mut self, section: usize) -> &mut BlendCells {
        &mut self.cells[section]
    }

    pub fn select(&mut self, section: usize) -> bool {
        self.section = section;
        self.mixed = 0;
        for (i, layer) in self.cells[section].iter().enumerate() {
            self.mixed |= u8::from(is_mixed(layer)) << i;
        }
        for table in &mut self.tables {
            table.layer = u8::MAX;
        }
        self.mixed != 0
    }

    #[inline]
    pub fn ratio(&mut self, map: TintMap, x: i32, y: i32, z: i32) -> Option<[f32; 3]> {
        self.table(map, y).map(|t| t.ratio[column(x, z)])
    }

    #[cfg(feature = "shader_support")]
    #[inline]
    pub fn pack(&mut self, map: TintMap, x: i32, y: i32, z: i32) -> Option<[f32; 3]> {
        self.table(map, y)
            .map(|t| t.colour[column(x, z)].map(|c| f32::from(c) / 255.0))
    }

    #[inline]
    fn table(&mut self, map: TintMap, y: i32) -> Option<&Table> {
        let layer = ((y & 15) >> 2) as usize;
        if self.mixed & (1 << layer) == 0 {
            return None;
        }
        let table = &mut self.tables[map as usize];
        if table.layer != layer as u8 {
            table.fill(map, &self.cells[self.section][layer]);
            table.layer = layer as u8;
        }
        Some(table)
    }
}

#[inline]
fn column(x: i32, z: i32) -> usize {
    ((z & 15) << 4 | (x & 15)) as usize
}

fn is_mixed(layer: &Layer) -> bool {
    let own = layer[FIRST_OWN];
    if layer.iter().all(|&c| c == own) {
        return false;
    }
    layer.iter().enumerate().any(|(i, &c)| {
        let inside = (1..=4).contains(&(i / CELLS)) && (1..=4).contains(&(i % CELLS));
        c != own && (inside || c != u8::MAX)
    })
}

impl Table {
    fn fill(&mut self, map: TintMap, layer: &Layer) {
        let Some((sources, plains)) = blend_sources(map, layer) else {
            self.colour.fill([255; 3]);
            self.ratio.fill(NEUTRAL);
            return;
        };
        let linear = &*SRGB_BYTES;
        let base = plains.map(|c| linear[usize::from(c)].max(1e-4));
        let ratio = |c: [u8; 3]| -> [f32; 3] {
            std::array::from_fn(|i| linear[usize::from(c[i])] / base[i])
        };
        if sources[0][3] != 0 && sources.iter().all(|s| *s == sources[0]) {
            let colour = [0, 1, 2].map(|i| sources[0][i] as u8);
            self.colour.fill(colour);
            self.ratio.fill(ratio(colour));
            return;
        }
        average(&sources, plains, &mut self.colour);
        for (out, &colour) in self.ratio.iter_mut().zip(&self.colour) {
            *out = ratio(colour);
        }
    }
}

#[inline]
fn span(i: usize) -> (usize, u16, u16) {
    match i % 4 {
        0 => (i / 4, 2, 3),
        1 => (i / 4, 1, 4),
        2 => (i / 4 + 1, 4, 1),
        _ => (i / 4 + 1, 3, 2),
    }
}

fn average(sources: &[[u16; 4]; LAYER_CELLS], plains: [u8; 3], out: &mut [[u8; 3]; 256]) {
    let mix = |a: [u16; 4], wa: u16, b: [u16; 4], wb: u16| -> [u16; 4] {
        std::array::from_fn(|i| a[i] * wa + b[i] * wb)
    };
    let mut rows = [[[0u16; 4]; 16]; CELLS];
    for (row, cells) in rows.iter_mut().zip(sources.chunks_exact(CELLS)) {
        for (x, sum) in row.iter_mut().enumerate() {
            let (cell, near, far) = span(x);
            *sum = mix(cells[cell], near, cells[cell + 1], far);
        }
    }
    for (z, line) in out.chunks_exact_mut(16).enumerate() {
        let (cell, near, far) = span(z);
        for (x, colour) in line.iter_mut().enumerate() {
            let [r, g, b, count] = mix(rows[cell][x], near, rows[cell + 1][x], far);
            *colour = match count {
                0 => plains,
                FULL => [r, g, b].map(|sum| (sum / FULL) as u8),
                _ => [r, g, b].map(|sum| (sum / count) as u8),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAINS: [u8; 3] = [9, 8, 7];

    fn averaged(sources: &[[u16; 4]; LAYER_CELLS]) -> [[u8; 3]; 256] {
        let mut out = [[0; 3]; 256];
        average(sources, PLAINS, &mut out);
        out
    }

    #[test]
    fn one_colour_averages_to_itself() {
        assert_eq!(
            averaged(&[[145, 189, 89, 1]; LAYER_CELLS]),
            [[145, 189, 89]; 256]
        );
        assert_eq!(averaged(&[[0; 4]; LAYER_CELLS]), [PLAINS; 256]);
    }

    #[test]
    fn the_cell_sums_match_a_5x5_walk() {
        let mut sources: [[u16; 4]; LAYER_CELLS] =
            std::array::from_fn(|i| [i as u16 * 7, 255 - i as u16 * 5, i as u16 * 91 % 256, 1]);
        sources[FIRST_OWN] = [0; 4];
        let got = averaged(&sources);
        for z in 0..16 {
            for x in 0..16 {
                let mut sum = [0u16; 4];
                for wz in z..z + 5 {
                    for wx in x..x + 5 {
                        let source = sources[(wz + 2) / 4 * CELLS + (wx + 2) / 4];
                        for (sum, channel) in sum.iter_mut().zip(source) {
                            *sum += channel;
                        }
                    }
                }
                let want = [0, 1, 2].map(|i| (sum[i] / sum[3]) as u8);
                assert_eq!(got[z * 16 + x], want, "column {x},{z}");
            }
        }
    }

    #[test]
    fn only_known_biomes_make_a_layer_mixed() {
        let mut layer = [3u8; LAYER_CELLS];
        assert!(!is_mixed(&layer));
        layer[blend_cell(-1, 0, 3, 2)] = u8::MAX;
        assert!(!is_mixed(&layer), "a missing neighbour");
        layer[blend_cell(1, 1, 0, 0)] = 4;
        assert!(is_mixed(&layer), "another biome over the corner");
        let mut layer = [3u8; LAYER_CELLS];
        layer[blend_cell(0, 0, 3, 3)] = u8::MAX;
        assert!(is_mixed(&layer), "an unknown biome inside");
    }
}
