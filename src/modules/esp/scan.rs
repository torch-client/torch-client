use std::collections::HashMap;

use azalea::block::BlockState;
use azalea::physics::collision::BlockWithShape;
use azalea_core::position::{ChunkBlockPos, ChunkPos};
use azalea_world::palette::Palette;

use super::table::{Merged, NONE_ENTRY, row_of, slot_of};
use crate::modules::auto_mine::shared::is_fluid;
use crate::modules::list::NO_ROW;

const SWAR_MAX: usize = 4;

const SECTION: usize = 4096;

pub const FO: u32 = 1 << 0;
pub const BA: u32 = 1 << 1;
pub const RI: u32 = 1 << 2;
pub const LE: u32 = 1 << 3;
pub const TO: u32 = 1 << 4;
pub const BO: u32 = 1 << 5;
pub const FO_RI: u32 = 1 << 6;
pub const FO_LE: u32 = 1 << 7;
pub const BA_RI: u32 = 1 << 8;
pub const BA_LE: u32 = 1 << 9;
pub const TO_FO: u32 = 1 << 10;
pub const TO_BA: u32 = 1 << 11;
pub const TO_RI: u32 = 1 << 12;
pub const TO_LE: u32 = 1 << 13;
pub const BO_FO: u32 = 1 << 14;
pub const BO_BA: u32 = 1 << 15;
pub const BO_RI: u32 = 1 << 16;
pub const BO_LE: u32 = 1 << 17;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Found {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub neigh: u32,
    pub slot: u16,
}

pub struct Layout {
    bits: u32,
    per_word: usize,
}

impl Layout {
    fn of(bits_per_entry: u8) -> Option<Layout> {
        let bits = u32::from(bits_per_entry);
        (1..=32).contains(&bits).then(|| Layout {
            bits,
            per_word: 64 / bits as usize,
        })
    }

    fn ones(&self) -> u64 {
        let mut o = 0u64;
        for j in 0..self.per_word {
            o |= 1 << (j as u32 * self.bits);
        }
        o
    }
}

#[inline]
fn swar_word(
    word: u64,
    lay: &Layout,
    ones: u64,
    mut candidates: u64,
    base: usize,
    out: &mut impl FnMut(usize, u64),
) {
    let high = ones << (lay.bits - 1);
    let low = high - ones;
    while candidates != 0 {
        let v = candidates.trailing_zeros() as u64;
        candidates &= candidates - 1;
        let x = word ^ (v.wrapping_mul(ones));
        let mut hits = !(((x & low) + low) | x) & high;
        while hits != 0 {
            let j = hits.trailing_zeros() / lay.bits;
            hits &= hits - 1;
            let i = base + j as usize;
            if i < SECTION {
                out(i, v);
            }
        }
    }
}

#[derive(Default)]
pub struct Scratch {
    rows: Vec<u16>,
    seam: HashMap<[i32; 3], u16>,
}

pub fn scan(
    chunks: &[(
        ChunkPos,
        std::sync::Arc<parking_lot::RwLock<azalea_world::Chunk>>,
    )],
    table: &Merged,
    min_y: i32,
    centre: [i32; 3],
    cap: usize,
    scratch: &mut Scratch,
    out: &mut Vec<Found>,
) -> bool {
    crate::prof_span!("modules:esp_scan");
    out.clear();
    scratch.seam.clear();
    let range = table.max_range;
    let mut full = false;
    let mut pending: Vec<(usize, u8)> = Vec::new();
    let mut entries: Vec<u32> = Vec::with_capacity(256);

    for (pos, chunk) in chunks {
        let chunk = chunk.read();
        let (bx, bz) = (pos.x * 16, pos.z * 16);
        let sections = chunk.sections.len();
        if scratch.rows.len() < sections * SECTION {
            scratch.rows.resize(sections * SECTION, NO_ROW);
        }
        let column_start = out.len();

        for (si, section) in chunk.sections.iter().enumerate() {
            let y0 = min_y + (si as i32) * 16;
            if y0 + 16 < centre[1] - range || y0 > centre[1] + range {
                continue;
            }
            if section.block_count == 0 {
                continue;
            }
            let states = &section.states;

            entries.clear();
            let global = match &states.palette {
                Palette::SingleValue(v) => {
                    entries.push(table.entry(v.id() as u32));
                    false
                }
                Palette::Linear(v) | Palette::Hashmap(v) => {
                    entries.extend(v.iter().map(|st| table.entry(st.id() as u32)));
                    false
                }
                Palette::Global => true,
            };
            let drawn = entries.iter().filter(|&&e| e != NONE_ENTRY).count();
            if !global && drawn == 0 {
                continue;
            }

            let mut emit = |i: usize, entry: u32| {
                if out.len() >= cap {
                    full = true;
                    return;
                }
                let (lx, ly, lz) = (i & 15, i >> 8, (i >> 4) & 15);
                let (x, y, z) = (bx + lx as i32, y0 + ly as i32, bz + lz as i32);
                let slot = slot_of(entry);
                let (dx, dy, dz) = (x - centre[0], y - centre[1], z - centre[2]);
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 as u32 > table.slots[slot as usize].range2 {
                    return;
                }
                scratch.rows[si * SECTION + i] = row_of(entry);
                out.push(Found {
                    x,
                    y,
                    z,
                    neigh: 0,
                    slot,
                });
            };

            let storage = &states.storage;
            let Some(lay) = Layout::of(states.bits_per_entry) else {
                if let Some(&e) = entries.first()
                    && e != NONE_ENTRY
                {
                    for i in 0..SECTION {
                        emit(i, e);
                    }
                }
                continue;
            };

            let entry_mask = (1u64 << lay.bits) - 1;

            if !global && drawn <= SWAR_MAX && entries.len() <= 64 {
                let ones = lay.ones();
                let mask = entries
                    .iter()
                    .enumerate()
                    .filter(|&(_, &e)| e != NONE_ENTRY)
                    .fold(0u64, |m, (i, _)| m | 1 << i);
                for (w, &word) in storage.data.iter().enumerate() {
                    swar_word(word, &lay, ones, mask, w * lay.per_word, &mut |i, v| {
                        emit(i, entries[v as usize])
                    });
                }
            } else {
                for (w, &word) in storage.data.iter().enumerate() {
                    let base = w * lay.per_word;
                    if base >= SECTION {
                        break;
                    }
                    for j in 0..lay.per_word {
                        let i = base + j;
                        if i >= SECTION {
                            break;
                        }
                        let v = (word >> (j as u32 * lay.bits)) & entry_mask;
                        let e = if global {
                            table.entry(v as u32)
                        } else {
                            entries.get(v as usize).copied().unwrap_or(NONE_ENTRY)
                        };
                        if e != NONE_ENTRY {
                            emit(i, e);
                        }
                    }
                }
            }
        }

        if table.exposed {
            let height = (sections * 16) as i32;
            let at = |p: [i32; 3]| -> Side {
                let (lx, lz) = (p[0] - bx, p[2] - bz);
                if !(0..16).contains(&lx) || !(0..16).contains(&lz) {
                    return Side::Elsewhere;
                }
                if p[1] >= min_y + height {
                    return Side::Open;
                }
                match chunk.get_block_state(&ChunkBlockPos::new(lx as u8, p[1], lz as u8), min_y) {
                    Some(st) if exposes(st) => Side::Open,
                    _ => Side::Hidden,
                }
            };
            let mut keep = column_start;
            for i in column_start..out.len() {
                let f = out[i];
                let mut kept = true;
                if table.slots[f.slot as usize].exposed {
                    let (open, elsewhere) = exposed_in(&f, &at);
                    if !open {
                        if elsewhere == 0 {
                            kept = false;
                        } else {
                            pending.push((keep, elsewhere));
                        }
                    }
                }
                if kept {
                    out[keep] = f;
                    keep += 1;
                } else {
                    let (lx, lz) = ((f.x - bx) as usize, (f.z - bz) as usize);
                    let gy = (f.y - min_y) as usize;
                    scratch.rows[gy * 256 + lz * 16 + lx] = NO_ROW;
                }
            }
            out.truncate(keep);
        }

        neighbours(&mut out[column_start..], &scratch.rows, min_y, sections);
        for f in &out[column_start..] {
            let (lx, lz) = ((f.x - bx) as usize, (f.z - bz) as usize);
            let at = (f.y - min_y) as usize * 256 + lz * 16 + lx;
            if lx == 0 || lx == 15 || lz == 0 || lz == 15 {
                scratch.seam.insert([f.x, f.y, f.z], scratch.rows[at]);
            }
            scratch.rows[at] = NO_ROW;
        }
        if full {
            break;
        }
    }
    if !pending.is_empty() {
        settle_pending(chunks, min_y, &pending, out, &mut scratch.seam);
    }
    join_seams(out, &scratch.seam);
    full
}

fn join_seams(found: &mut [Found], seam: &HashMap<[i32; 3], u16>) {
    if seam.is_empty() {
        return;
    }
    for f in found.iter_mut() {
        let Some(&mine) = seam.get(&[f.x, f.y, f.z]) else {
            continue;
        };
        let (lx, lz) = (f.x.rem_euclid(16), f.z.rem_euclid(16));
        for &(bit, dx, dy, dz) in &NEIGHBOURS {
            if (0..16).contains(&(lx + dx)) && (0..16).contains(&(lz + dz)) {
                continue;
            }
            if seam.get(&[f.x + dx, f.y + dy, f.z + dz]) == Some(&mine) {
                f.neigh |= bit;
            }
        }
    }
}

const FACES: [[i32; 3]; 6] = [
    [1, 0, 0],
    [-1, 0, 0],
    [0, 1, 0],
    [0, -1, 0],
    [0, 0, 1],
    [0, 0, -1],
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Open,
    Hidden,
    Elsewhere,
}

pub(in crate::modules) fn exposes(neighbour: BlockState) -> bool {
    !neighbour.is_collision_shape_full() || is_fluid(neighbour)
}

fn exposed_in(f: &Found, at: impl Fn([i32; 3]) -> Side) -> (bool, u8) {
    let mut elsewhere = 0u8;
    for (i, d) in FACES.iter().enumerate() {
        match at([f.x + d[0], f.y + d[1], f.z + d[2]]) {
            Side::Open => return (true, 0),
            Side::Hidden => {}
            Side::Elsewhere => elsewhere |= 1 << i,
        }
    }
    (false, elsewhere)
}

fn settle_pending(
    chunks: &[(
        ChunkPos,
        std::sync::Arc<parking_lot::RwLock<azalea_world::Chunk>>,
    )],
    min_y: i32,
    pending: &[(usize, u8)],
    out: &mut Vec<Found>,
    seam: &mut HashMap<[i32; 3], u16>,
) {
    let index: HashMap<ChunkPos, usize> = chunks
        .iter()
        .enumerate()
        .map(|(i, (p, _))| (*p, i))
        .collect();
    let mut dropped: Vec<usize> = Vec::new();
    for &(i, faces) in pending {
        let f = out[i];
        let open = FACES
            .iter()
            .enumerate()
            .filter(|(k, _)| faces >> k & 1 != 0)
            .any(|(_, d)| {
                let (x, y, z) = (f.x + d[0], f.y + d[1], f.z + d[2]);
                let Some(&ci) = index.get(&ChunkPos::new(x.div_euclid(16), z.div_euclid(16)))
                else {
                    return false;
                };
                let chunk = chunks[ci].1.read();
                let cb = ChunkBlockPos::new(x.rem_euclid(16) as u8, y, z.rem_euclid(16) as u8);
                chunk.get_block_state(&cb, min_y).is_some_and(exposes)
            });
        if !open {
            dropped.push(i);
            seam.remove(&[f.x, f.y, f.z]);
        }
    }
    if dropped.is_empty() {
        return;
    }
    let mut next = dropped.iter().peekable();
    let mut i = 0;
    out.retain(|_| {
        let gone = next.peek().is_some_and(|&&d| d == i);
        if gone {
            next.next();
        }
        i += 1;
        !gone
    });
}

fn neighbours(found: &mut [Found], rows: &[u16], min_y: i32, sections: usize) {
    let height = (sections * 16) as i32;
    for f in found.iter_mut() {
        let (lx, lz) = (f.x.rem_euclid(16), f.z.rem_euclid(16));
        let gy = f.y - min_y;
        let mine = rows[(gy * 256 + lz * 16 + lx) as usize];
        let same = |dx: i32, dy: i32, dz: i32| {
            let (x, y, z) = (lx + dx, gy + dy, lz + dz);
            if !(0..16).contains(&x) || !(0..16).contains(&z) || !(0..height).contains(&y) {
                return false;
            }
            rows[(y * 256 + z * 16 + x) as usize] == mine
        };
        let mut n = 0;
        for &(bit, dx, dy, dz) in &NEIGHBOURS {
            if same(dx, dy, dz) {
                n |= bit;
            }
        }
        f.neigh = n;
    }
}

const NEIGHBOURS: [(u32, i32, i32, i32); 18] = [
    (FO, 0, 0, 1),
    (BA, 0, 0, -1),
    (RI, 1, 0, 0),
    (LE, -1, 0, 0),
    (TO, 0, 1, 0),
    (BO, 0, -1, 0),
    (FO_RI, 1, 0, 1),
    (FO_LE, -1, 0, 1),
    (BA_RI, 1, 0, -1),
    (BA_LE, -1, 0, -1),
    (TO_FO, 0, 1, 1),
    (TO_BA, 0, 1, -1),
    (TO_RI, 1, 1, 0),
    (TO_LE, -1, 1, 0),
    (BO_FO, 0, -1, 1),
    (BO_BA, 0, -1, -1),
    (BO_RI, 1, -1, 0),
    (BO_LE, -1, -1, 0),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn swar(word: u64, bits: u32, candidates: u64) -> Vec<(usize, u64)> {
        let lay = Layout {
            bits,
            per_word: 64 / bits as usize,
        };
        let ones = lay.ones();
        let mut hits = Vec::new();
        swar_word(word, &lay, ones, candidates, 0, &mut |i, v| {
            hits.push((i, v))
        });
        hits.sort_unstable();
        hits
    }

    #[test]
    fn swar_finds_each_match() {
        let mut word = 0u64;
        for j in 0..16 {
            let v = if [0, 5, 15].contains(&j) { 2u64 } else { 7 };
            word |= v << (j * 4);
        }
        assert_eq!(swar(word, 4, 1 << 2), vec![(0, 2), (5, 2), (15, 2)]);
    }

    #[test]
    fn swar_does_not_bleed_along_a_row() {
        let mut word = 2u64;
        for j in 1..16 {
            word |= 3 << (j * 4);
        }
        assert_eq!(swar(word, 4, 1 << 2), vec![(0, 2)]);
    }

    #[test]
    fn swar_ignores_the_padding() {
        let mut word = 0u64;
        for j in 1..12 {
            word |= 1 << (j * 5);
        }
        assert_eq!(swar(word, 5, 1), vec![(0, 0)]);
    }

    #[test]
    fn a_chest_is_found_in_every_palette() {
        use azalea_registry::builtin::BlockKind;
        let chest = BlockState::from(BlockKind::Chest);
        let table = Merged::of_groups(1, |st| {
            (st.as_block_kind() == BlockKind::Chest).then_some(0)
        });
        let others: Vec<BlockState> = (1..=BlockState::MAX_STATE)
            .filter_map(|id| BlockState::try_from(id).ok())
            .filter(|st| st.as_block_kind() != BlockKind::Chest)
            .collect();
        for distinct in [3usize, 100, 200, 400] {
            let mut chunk = azalea_world::Chunk::default();
            for (i, &st) in others.iter().take(distinct).enumerate() {
                let at =
                    ChunkBlockPos::new((i % 16) as u8, 1 + (i / 256) as i32, (i / 16 % 16) as u8);
                chunk.set_block_state(&at, st, 0);
            }
            chunk.set_block_state(&ChunkBlockPos::new(5, 9, 7), chest, 0);
            let chunks = [(
                ChunkPos::new(0, 0),
                std::sync::Arc::new(parking_lot::RwLock::new(chunk)),
            )];
            let mut out = Vec::new();
            scan(
                &chunks,
                &table,
                0,
                [8, 8, 8],
                100,
                &mut Scratch::default(),
                &mut out,
            );
            let at: Vec<_> = out.iter().map(|f| [f.x, f.y, f.z]).collect();
            assert_eq!(at, [[5, 9, 7]], "{distinct} other states");
        }
    }

    fn found(x: i32, y: i32, z: i32) -> Found {
        Found {
            x,
            y,
            z,
            neigh: 0,
            slot: 0,
        }
    }

    #[test]
    fn a_pair_shares_one_face() {
        let mut rows = vec![NO_ROW; 16 * 4096];
        let idx = |x: i32, y: i32, z: i32| (y * 256 + z * 16 + x) as usize;
        rows[idx(1, 5, 1)] = 7;
        let mut one = [found(1, 5, 1)];
        neighbours(&mut one, &rows, 0, 16);
        assert_eq!(one[0].neigh, 0, "a lone block has no neighbours");

        rows[idx(2, 5, 1)] = 7;
        let mut two = [found(1, 5, 1), found(2, 5, 1)];
        neighbours(&mut two, &rows, 0, 16);
        assert_eq!(two[0].neigh, RI);
        assert_eq!(two[1].neigh, LE);
    }

    #[test]
    fn a_different_row_is_not_a_neighbour() {
        let mut rows = vec![NO_ROW; 16 * 4096];
        let idx = |x: i32, y: i32, z: i32| (y * 256 + z * 16 + x) as usize;
        rows[idx(1, 5, 1)] = 7;
        rows[idx(2, 5, 1)] = 8;
        let mut two = [found(1, 5, 1), found(2, 5, 1)];
        neighbours(&mut two, &rows, 0, 16);
        assert_eq!(two[0].neigh, 0);
        assert_eq!(two[1].neigh, 0);
    }

    #[test]
    fn a_section_boundary_is_not_a_seam() {
        let mut rows = vec![NO_ROW; 16 * 4096];
        let idx = |x: i32, y: i32, z: i32| (y * 256 + z * 16 + x) as usize;
        rows[idx(3, 15, 3)] = 4;
        rows[idx(3, 16, 3)] = 4;
        let mut two = [found(3, 15 - 64, 3), found(3, 16 - 64, 3)];
        neighbours(&mut two, &rows, -64, 16);
        assert_eq!(two[0].neigh, TO);
        assert_eq!(two[1].neigh, BO);
    }

    #[test]
    fn a_chunk_border_is_not_a_seam() {
        let mut seam = HashMap::new();
        seam.insert([15, 5, 3], 4u16);
        seam.insert([16, 5, 3], 4);
        seam.insert([16, 5, 4], 4);
        seam.insert([-1, 5, 3], 9);
        let mut blocks = [found(15, 5, 3), found(16, 5, 3), found(0, 5, 3)];
        join_seams(&mut blocks, &seam);
        assert_eq!(blocks[0].neigh, RI | FO_RI);
        assert_eq!(blocks[1].neigh, LE);
        assert_eq!(blocks[2].neigh, 0, "not in seam, nothing to look up");
    }

    #[test]
    fn exposes_follows_the_neighbour_shape() {
        use azalea_registry::builtin::BlockKind;
        assert!(exposes(BlockState::AIR));
        assert!(exposes(BlockState::from(BlockKind::Water)));
        assert!(exposes(BlockState::from(BlockKind::Lava)));
        assert!(exposes(BlockState::from(BlockKind::OakSlab)));
        assert!(exposes(BlockState::from(BlockKind::Torch)));
        assert!(!exposes(BlockState::from(BlockKind::Stone)));
        assert!(!exposes(BlockState::from(BlockKind::Deepslate)));
    }

    #[test]
    fn the_drop_rule_needs_one_open_face() {
        let f = found(5, 10, 5);
        let hidden = |_: [i32; 3]| Side::Hidden;
        assert_eq!(exposed_in(&f, hidden), (false, 0));
        let above = |p: [i32; 3]| {
            if p == [5, 11, 5] {
                Side::Open
            } else {
                Side::Hidden
            }
        };
        assert_eq!(exposed_in(&f, above), (true, 0));
        let east = |p: [i32; 3]| {
            if p[0] == 6 {
                Side::Elsewhere
            } else {
                Side::Hidden
            }
        };
        assert_eq!(exposed_in(&f, east), (false, 1));
        let both = |p: [i32; 3]| match p {
            [6, _, _] | [_, _, 4] => Side::Elsewhere,
            _ => Side::Hidden,
        };
        assert_eq!(exposed_in(&f, both), (false, 1 | 1 << 5));
    }

    #[test]
    fn a_missing_diagonal_stays_clear() {
        let mut rows = vec![NO_ROW; 16 * 4096];
        let idx = |x: i32, y: i32, z: i32| (y * 256 + z * 16 + x) as usize;
        for (x, y) in [(1, 5), (2, 5), (1, 6)] {
            rows[idx(x, y, 1)] = 2;
        }
        let mut one = [found(1, 5, 1)];
        neighbours(&mut one, &rows, 0, 16);
        assert_eq!(one[0].neigh & RI, RI);
        assert_eq!(one[0].neigh & TO, TO);
        assert_eq!(one[0].neigh & TO_RI, 0, "the corner above right is empty");
    }
}
