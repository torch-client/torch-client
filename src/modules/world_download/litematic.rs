use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use azalea::block::{BlockState, BlockTrait};
use azalea_world::palette::{Palette, PalettedContainer};
use simdnbt::owned::{Nbt, NbtCompound, NbtList, NbtTag};

use super::entities::Entity;

const DATA_VERSION: i32 = 4903;
const SCHEMATIC_VERSION: i32 = 7;
const SCHEMATIC_SUB_VERSION: i32 = 1;
const REGION: &str = "World";

const END: u8 = 0;
const COMPOUND: u8 = 10;
const LONG_ARRAY: u8 = 12;

#[derive(Clone)]
pub(super) struct Column {
    pub sections: Arc<[PalettedContainer<BlockState>]>,
    pub block_entities: Vec<([i32; 3], String, Arc<Nbt>)>,
}

pub(super) struct Job {
    pub name: String,
    pub min_y: i32,
    pub from: (i32, i32),
    pub to: (i32, i32),
    pub columns: HashMap<(i32, i32), Column>,
    pub entities: Vec<Entity>,
    pub level: String,
    pub now_ms: i64,
}

enum Local {
    Air,
    Table(Vec<u32>),
    Global,
}

struct GlobalPalette {
    states: Vec<BlockState>,
    empty: Vec<bool>,
    index: HashMap<BlockState, u32>,
}

impl GlobalPalette {
    fn new() -> Self {
        GlobalPalette {
            states: vec![BlockState::AIR],
            empty: vec![true],
            index: HashMap::from([(BlockState::AIR, 0)]),
        }
    }

    fn id(&mut self, state: BlockState) -> u32 {
        if let Some(&id) = self.index.get(&state) {
            return id;
        }
        let id = self.states.len() as u32;
        self.states.push(state);
        self.empty.push(is_empty(state));
        self.index.insert(state, id);
        id
    }
}

fn is_empty(state: BlockState) -> bool {
    use azalea_registry::builtin::BlockKind;
    matches!(
        BlockKind::from(state),
        BlockKind::Air | BlockKind::CaveAir | BlockKind::VoidAir
    )
}

pub(super) async fn encode(job: Job) -> Result<Vec<u8>, String> {
    let sx = ((job.to.0 - job.from.0 + 1) * 16) as usize;
    let sz = ((job.to.1 - job.from.1 + 1) * 16) as usize;
    let (x0, z0) = (job.from.0 * 16, job.from.1 * 16);

    let mut palette = GlobalPalette::new();
    let mut locals: HashMap<(i32, i32), Vec<Local>> = HashMap::with_capacity(job.columns.len());
    let (mut lowest, mut highest) = (i32::MAX, i32::MIN);
    let mut total_blocks: i64 = 0;
    for (&at, column) in &job.columns {
        let mut maps = Vec::with_capacity(column.sections.len());
        for (s, states) in column.sections.iter().enumerate() {
            let local = match &states.palette {
                Palette::SingleValue(v) if is_empty(*v) => Local::Air,
                Palette::SingleValue(v) => Local::Table(vec![palette.id(*v)]),
                Palette::Linear(v) | Palette::Hashmap(v) => {
                    Local::Table(v.iter().map(|&st| palette.id(st)).collect())
                }
                Palette::Global => Local::Global,
            };
            let base = job.min_y + 16 * s as i32;
            let mut seen_any = false;
            let mut count = 0i64;
            let mut first = i32::MAX;
            let mut last = i32::MIN;
            let mut note = |i: usize, solid: bool| {
                if solid {
                    let y = base + (i >> 8) as i32;
                    first = first.min(y);
                    last = last.max(y);
                    count += 1;
                    seen_any = true;
                }
            };
            match &local {
                Local::Air => {}
                Local::Table(table) => {
                    let solid: Vec<bool> =
                        table.iter().map(|&g| !palette.empty[g as usize]).collect();
                    for i in 0..4096 {
                        let p = states.storage.get(i) as usize;
                        note(i, solid.get(p).copied().unwrap_or(false));
                    }
                }
                Local::Global => {
                    for i in 0..4096 {
                        let st = states.get_at_index(i);
                        palette.id(st);
                        note(i, !is_empty(st));
                    }
                }
            }
            if seen_any {
                lowest = lowest.min(first);
                highest = highest.max(last);
                total_blocks += count;
            }
            maps.push(local);
        }
        locals.insert(at, maps);
        slice().await;
    }
    if lowest > highest {
        return Err("every captured block is air".to_string());
    }
    let sy = (highest - lowest + 1) as usize;
    let volume = sx as u64 * sy as u64 * sz as u64;
    let bits = bits_for(palette.states.len());
    let longs = (volume * u64::from(bits)).div_ceil(64);
    let longs =
        i32::try_from(longs).map_err(|_| "the area is too large for one region".to_string())?;
    let origin = [x0, lowest, z0];

    let mut head = NbtCompound::new();
    head.insert("MinecraftDataVersion", NbtTag::Int(DATA_VERSION));
    head.insert("Version", NbtTag::Int(SCHEMATIC_VERSION));
    head.insert("SubVersion", NbtTag::Int(SCHEMATIC_SUB_VERSION));
    head.insert(
        "Metadata",
        NbtTag::Compound(metadata(
            &job,
            origin,
            [sx as i32, sy as i32, sz as i32],
            volume,
            total_blocks,
        )),
    );

    let mut region = NbtCompound::new();
    region.insert("Position", NbtTag::Compound(xyz([0, 0, 0])));
    region.insert(
        "Size",
        NbtTag::Compound(xyz([sx as i32, sy as i32, sz as i32])),
    );
    region.insert(
        "BlockStatePalette",
        NbtTag::List(NbtList::Compound(
            palette.states.iter().map(|&s| state_tag(s)).collect(),
        )),
    );
    let inside = |p: [i32; 3]| {
        (0..3).all(|i| p[i] >= origin[i])
            && p[0] < origin[0] + sx as i32
            && p[1] <= highest
            && p[2] < origin[2] + sz as i32
    };
    let mut tiles = Vec::new();
    let entities: Vec<NbtCompound> = job
        .entities
        .iter()
        .filter(|e| {
            job.columns.contains_key(&(
                (e.pos[0].floor() as i32) >> 4,
                (e.pos[2].floor() as i32) >> 4,
            ))
        })
        .map(|e| e.relative(origin))
        .collect();
    for column in job.columns.values() {
        for (pos, id, raw) in &column.block_entities {
            if !inside(*pos) {
                continue;
            }
            let mut tag = match &**raw {
                Nbt::Some(base) => NbtCompound::clone(base),
                Nbt::None => NbtCompound::new(),
            };
            tag.insert("id", NbtTag::String(id.as_str().into()));
            tag.insert("x", NbtTag::Int(pos[0] - origin[0]));
            tag.insert("y", NbtTag::Int(pos[1] - origin[1]));
            tag.insert("z", NbtTag::Int(pos[2] - origin[2]));
            tiles.push(tag);
        }
    }
    region.insert("TileEntities", NbtTag::List(NbtList::Compound(tiles)));
    region.insert("Entities", NbtTag::List(NbtList::Compound(entities)));
    region.insert(
        "PendingBlockTicks",
        NbtTag::List(NbtList::Compound(Vec::new())),
    );
    region.insert(
        "PendingFluidTicks",
        NbtTag::List(NbtList::Compound(Vec::new())),
    );

    let io = |e: std::io::Error| format!("could not compress the file: {e}");
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    let mut buf = Vec::with_capacity(1 << 16);
    buf.push(COMPOUND);
    name(&mut buf, "");
    entries(&mut buf, &head);
    named(&mut buf, COMPOUND, "Regions");
    named(&mut buf, COMPOUND, REGION);
    entries(&mut buf, &region);
    drop(region);
    named(&mut buf, LONG_ARRAY, "BlockStates");
    buf.extend_from_slice(&longs.to_be_bytes());
    gz.write_all(&buf).map_err(io)?;
    buf.clear();

    let mut packer = Packer {
        bits,
        acc: 0,
        filled: 0,
        out: buf,
        written: 0,
    };
    let air: Vec<Local> = Vec::new();
    for y in lowest..=highest {
        let s = ((y - job.min_y) >> 4) as usize;
        let ly = ((y - job.min_y) & 15) as usize;
        for z in 0..sz {
            let wz = z0 + z as i32;
            let lz = (wz & 15) as usize;
            for cx in job.from.0..=job.to.0 {
                let at = (cx, wz >> 4);
                let maps = locals.get(&at).unwrap_or(&air);
                let column = job.columns.get(&at);
                let first = (ly << 8) | (lz << 4);
                match (maps.get(s), column.and_then(|c| c.sections.get(s))) {
                    (Some(Local::Table(table)), Some(states)) => {
                        for i in first..first + 16 {
                            packer.push(
                                table
                                    .get(states.storage.get(i) as usize)
                                    .copied()
                                    .unwrap_or(0),
                            );
                        }
                    }
                    (Some(Local::Global), Some(states)) => {
                        for i in first..first + 16 {
                            packer.push(
                                palette
                                    .index
                                    .get(&states.get_at_index(i))
                                    .copied()
                                    .unwrap_or(0),
                            );
                        }
                    }
                    _ => {
                        for _ in 0..16 {
                            packer.push(0);
                        }
                    }
                }
            }
            if packer.out.len() >= 1 << 16 {
                gz.write_all(&packer.out).map_err(io)?;
                packer.out.clear();
            }
        }
        slice().await;
    }
    packer.finish();
    debug_assert_eq!(packer.written, longs as u64);
    let mut tail = std::mem::take(&mut packer.out);
    tail.extend_from_slice(&[END, END, END]);
    gz.write_all(&tail).map_err(io)?;
    gz.finish().map_err(io)
}

struct Packer {
    bits: u32,
    acc: u128,
    filled: u32,
    out: Vec<u8>,
    written: u64,
}

impl Packer {
    #[inline]
    fn push(&mut self, v: u32) {
        self.acc |= u128::from(v) << self.filled;
        self.filled += self.bits;
        if self.filled >= 64 {
            self.out.extend_from_slice(&(self.acc as u64).to_be_bytes());
            self.acc >>= 64;
            self.filled -= 64;
            self.written += 1;
        }
    }

    fn finish(&mut self) {
        if self.filled > 0 {
            self.out.extend_from_slice(&(self.acc as u64).to_be_bytes());
            self.acc = 0;
            self.filled = 0;
            self.written += 1;
        }
    }
}

fn bits_for(n: usize) -> u32 {
    let mut b = 0;
    while b < 32 && (1usize << b) < n {
        b += 1;
    }
    b.max(2)
}

fn state_tag(state: BlockState) -> NbtCompound {
    let block: Box<dyn BlockTrait> = Box::<dyn BlockTrait>::from(state);
    let mut tag = NbtCompound::new();
    tag.insert(
        "Name",
        NbtTag::String(format!("minecraft:{}", block.id()).as_str().into()),
    );
    let props = block.property_map();
    if !props.is_empty() {
        let mut sorted: Vec<_> = props.into_iter().collect();
        sorted.sort_unstable();
        let mut p = NbtCompound::new();
        for (k, v) in sorted {
            p.insert(k, NbtTag::String(v.into()));
        }
        tag.insert("Properties", NbtTag::Compound(p));
    }
    tag
}

fn metadata(
    job: &Job,
    origin: [i32; 3],
    size: [i32; 3],
    volume: u64,
    total_blocks: i64,
) -> NbtCompound {
    let mut m = NbtCompound::new();
    m.insert("Name", NbtTag::String(job.name.as_str().into()));
    m.insert("Author", NbtTag::String("".into()));
    let description = format!(
        "{} from {} {} {}",
        job.level, origin[0], origin[1], origin[2]
    );
    m.insert("Description", NbtTag::String(description.as_str().into()));
    m.insert("RegionCount", NbtTag::Int(1));
    m.insert("TotalVolume", NbtTag::Long(volume as i64));
    m.insert("TotalBlocks", NbtTag::Long(total_blocks));
    m.insert("TimeCreated", NbtTag::Long(job.now_ms));
    m.insert("TimeModified", NbtTag::Long(job.now_ms));
    m.insert("EnclosingSize", NbtTag::Compound(xyz(size)));
    m
}

fn xyz(v: [i32; 3]) -> NbtCompound {
    let mut c = NbtCompound::new();
    c.insert("x", NbtTag::Int(v[0]));
    c.insert("y", NbtTag::Int(v[1]));
    c.insert("z", NbtTag::Int(v[2]));
    c
}

fn name(buf: &mut Vec<u8>, n: &str) {
    buf.extend_from_slice(&(n.len() as u16).to_be_bytes());
    buf.extend_from_slice(n.as_bytes());
}

fn named(buf: &mut Vec<u8>, id: u8, n: &str) {
    buf.push(id);
    name(buf, n);
}

fn entries(buf: &mut Vec<u8>, c: &NbtCompound) {
    c.write(buf);
    let end = buf.pop();
    debug_assert_eq!(end, Some(END));
}

async fn slice() {
    #[cfg(target_arch = "wasm32")]
    crate::platform::time::yield_to_browser().await;
}

#[cfg(test)]
mod tests {
    use super::{Packer, bits_for};

    fn entry(longs: &[i64], bits: u32, i: usize) -> u32 {
        let mask = (1u64 << bits) - 1;
        let bit = i * bits as usize;
        let (k, shift) = (bit / 64, (bit % 64) as u32);
        let lo = (longs[k] as u64) >> shift;
        let hi = if shift + bits > 64 {
            (longs[k + 1] as u64) << (64 - shift)
        } else {
            0
        };
        ((lo | hi) & mask) as u32
    }

    #[test]
    fn packed_entries_read_back() {
        for bits in [2, 5, 7, 9, 13] {
            let values: Vec<u32> = (0..500u32)
                .map(|i| (i * 2_654_435_761u32.wrapping_add(i)) & ((1 << bits) - 1))
                .collect();
            let mut p = Packer {
                bits,
                acc: 0,
                filled: 0,
                out: Vec::new(),
                written: 0,
            };
            for &v in &values {
                p.push(v);
            }
            p.finish();
            let longs: Vec<i64> = p
                .out
                .chunks(8)
                .map(|c| i64::from_be_bytes(c.try_into().unwrap()))
                .collect();
            assert_eq!(
                longs.len() as u64,
                (values.len() as u64 * u64::from(bits)).div_ceil(64)
            );
            for (i, &v) in values.iter().enumerate() {
                assert_eq!(entry(&longs, bits, i), v, "bits {bits} entry {i}");
            }
        }
    }

    #[test]
    fn widths_match_litematica() {
        assert_eq!(bits_for(1), 2);
        assert_eq!(bits_for(4), 2);
        assert_eq!(bits_for(5), 3);
        assert_eq!(bits_for(256), 8);
        assert_eq!(bits_for(257), 9);
    }
}
