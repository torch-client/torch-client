use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::RwLock;

use crate::client::lod_cache::{self, Column, FINEST, Reduced, Square};
use crate::lighting::ColumnPos;
use crate::renderer::dimension::{self, Dimension};
use crate::util::chunk_tracking::is_in_view_distance;

type Pos = (i32, i32);

const SIDE: i32 = 32;
const COLUMNS: usize = (SIDE * SIDE) as usize;

const DISK_LIMIT: u64 = 1 << 30;

const LOAD_RADIUS: u32 = if cfg!(target_os = "android") {
    96
} else {
    u32::MAX
};

const READ_EVERY: Duration = Duration::from_millis(50);
const WRITE_AFTER: Duration = Duration::from_secs(10);

const LOOK_EVERY: u8 = 20;
const REDUCE_FOR: Duration = Duration::from_millis(1);
const REDUCED_AT_ONCE: usize = 4;

static ENABLED: AtomicBool = AtomicBool::new(false);

static SPAWNED: Mutex<Option<(String, i64)>> = Mutex::new(None);

static SAVER: Mutex<Option<Saver>> = Mutex::new(None);

static JOBS: OnceLock<Option<Sender<Job>>> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq)]
struct Level {
    address: String,
    name: String,
    seed: i64,
}

impl Level {
    fn dir(&self, root: &Path) -> PathBuf {
        root.join(folder(&self.address))
            .join(folder(&format!("{} {:x}", self.name, self.seed)))
    }
}

fn folder(text: &str) -> String {
    let readable: String = text
        .chars()
        .take(40)
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{readable}-{hash:016x}")
}

enum Job {
    Open(Level),
    Close,
    Near(Pos, u32, u32),
    Save(Vec<(Pos, Box<Finest>)>, bool),
    Flush(Option<Sender<()>>),
}

fn send(job: Job) {
    let jobs = JOBS.get_or_init(|| {
        let (jobs, taken) = channel();
        std::thread::Builder::new()
            .name("lod-disk".into())
            .spawn(move || run(taken))
            .inspect_err(|e| crate::log_warn!("lod", "saved LOD is off, no thread for it: {e}"))
            .ok()
            .map(|_| jobs)
    });
    if let Some(jobs) = jobs {
        let _ = jobs.send(job);
    }
}

#[derive(Default)]
struct Saver {
    level: Option<Level>,
    open: bool,
    arrived: HashSet<Pos>,
    queue: Vec<Pos>,
    look_in: u8,
}

fn with_saver<T>(f: impl FnOnce(&mut Saver) -> T) -> T {
    f(SAVER
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default())
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

pub fn spawned(name: String, seed: i64) {
    *SPAWNED.lock().unwrap_or_else(|e| e.into_inner()) = Some((name, seed));
}

pub fn level_reset(address: Option<String>) {
    let spawned = SPAWNED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let level = address.zip(spawned).map(|(address, (name, seed))| Level {
        address,
        name,
        seed,
    });
    let was_open = with_saver(|s| {
        std::mem::replace(
            s,
            Saver {
                level,
                ..Saver::default()
            },
        )
        .open
    });
    if was_open {
        send(Job::Close);
    }
}

pub fn arrived(pos: Pos) {
    if ENABLED.load(Ordering::Relaxed) {
        with_saver(|s| {
            if s.open {
                s.arrived.insert(pos);
            }
        });
    }
}

pub fn tick(
    partial: &RwLock<azalea_world::PartialWorld>,
    world: &RwLock<azalea_world::World>,
    here: Pos,
    radius: u32,
) {
    let on =
        ENABLED.load(Ordering::Relaxed) && radius > 0 && dimension::current() != Dimension::Nether;
    with_saver(|s| {
        let open = on && s.level.is_some();
        if open != s.open {
            s.open = open;
            s.arrived.clear();
            s.queue.clear();
            s.look_in = 0;
            match s.level.clone().filter(|_| open) {
                Some(level) => {
                    s.arrived.extend(
                        partial
                            .read()
                            .chunks
                            .loaded()
                            .map(|(pos, _)| (pos.x, pos.z)),
                    );
                    lod_cache::follow_again();
                    send(Job::Open(level));
                    lod_cache::with_columns(|columns| save(columns.iter(), true));
                }
                None => send(Job::Close),
            }
        }
        s.look_in = s.look_in.saturating_sub(1);
        if s.open && s.look_in == 0 {
            s.look_in = LOOK_EVERY;
            s.look(partial, here);
        }
    });
    let until = Instant::now() + REDUCE_FOR;
    while Instant::now() < until {
        let batch = with_saver(|s| {
            let batch = s
                .queue
                .split_off(s.queue.len().saturating_sub(REDUCED_AT_ONCE));
            for pos in &batch {
                s.arrived.remove(pos);
            }
            batch
        });
        if batch.is_empty() {
            break;
        }
        let reduced = lod_cache::reduce(world, &batch);
        save(reduced.iter().map(|(pos, column)| (*pos, &**column)), false);
    }
}

impl Saver {
    fn look(&mut self, partial: &RwLock<azalea_world::PartialWorld>, here: Pos) {
        self.queue.clear();
        if self.arrived.is_empty() {
            return;
        }
        let loaded: HashSet<Pos> = partial
            .read()
            .chunks
            .loaded()
            .map(|(pos, _)| (pos.x, pos.z))
            .collect();
        self.arrived.retain(|pos| loaded.contains(pos));
        {
            let light = crate::client::tracking::read_lock(
                crate::client::worldsync::light_map(),
                "light:lod_disk",
            );
            self.queue.extend(
                self.arrived
                    .iter()
                    .filter(|&&(x, z)| light.is_lit(ColumnPos { x, z })),
            );
        }
        self.queue
            .sort_unstable_by_key(|&pos| std::cmp::Reverse(apart(here, pos)));
    }
}

fn apart(a: Pos, b: Pos) -> i64 {
    let (dx, dz) = (
        i64::from(a.0) - i64::from(b.0),
        i64::from(a.1) - i64::from(b.1),
    );
    dx * dx + dz * dz
}

pub fn near(here: Pos, radius: u32, session: u32) {
    if with_saver(|s| s.open) {
        send(Job::Near(here, radius, session));
    }
}

pub fn reduced(columns: &[(Pos, Box<Column>)]) {
    if with_saver(|s| s.open) {
        save(columns.iter().map(|(pos, column)| (*pos, &**column)), true);
    }
}

fn save<'a>(columns: impl Iterator<Item = (Pos, &'a Column)>, in_cache: bool) {
    let finest = |column: &Column| Finest::try_from(column.finest()).ok().map(Box::new);
    let columns: Vec<_> = columns
        .filter_map(|(pos, column)| Some((pos, finest(column)?)))
        .collect();
    if !columns.is_empty() {
        send(Job::Save(columns, in_cache));
    }
}

pub fn flush() {
    if JOBS.get().is_some() {
        send(Job::Flush(None));
    }
}

pub fn shutdown() {
    if JOBS.get().is_some() {
        let (done, wait) = channel();
        send(Job::Flush(Some(done)));
        if wait.recv_timeout(Duration::from_secs(2)) == Err(RecvTimeoutError::Timeout) {
            crate::log_warn!("lod", "the last of the saved LOD was not written in time");
        }
    }
}

type Finest = [Square; FINEST];

type Region = BTreeMap<u16, Box<Finest>>;

const MAGIC: [u8; 4] = *b"TLOD";
const VERSION: u8 = 1;

const BITMAP: usize = COLUMNS / 8;
const PLANES: usize = 7;
const DEPTH: u8 = 0x3F;

fn region_of((x, z): Pos) -> Pos {
    (x.div_euclid(SIDE), z.div_euclid(SIDE))
}

fn place_of((x, z): Pos) -> u16 {
    (z.rem_euclid(SIDE) * SIDE + x.rem_euclid(SIDE)) as u16
}

fn chunk_at((rx, rz): Pos, place: usize) -> Pos {
    (
        rx * SIDE + place as i32 % SIDE,
        rz * SIDE + place as i32 / SIDE,
    )
}

fn encode(region: &Region) -> std::io::Result<Vec<u8>> {
    let squares = region.len() * FINEST;
    let mut raw = vec![0u8; BITMAP + squares * PLANES];
    let (bitmap, planes) = raw.split_at_mut(BITMAP);
    for &place in region.keys() {
        bitmap[usize::from(place) / 8] |= 1 << (place % 8);
    }
    let (mut top, mut color) = (0i16, [0u8; 3]);
    for (i, square) in region.values().flat_map(|column| column.iter()).enumerate() {
        if square.is_none() {
            continue;
        }
        let [low, high] = square.top.wrapping_sub(top).to_le_bytes();
        let depth =
            (i32::from(square.top) - i32::from(square.bottom)).clamp(1, i32::from(DEPTH)) as u8;
        let [r, g, b] = [0, 1, 2].map(|c| square.color[c].wrapping_sub(color[c]));
        for (plane, byte) in [low, high, depth, r, g, b, square.light]
            .into_iter()
            .enumerate()
        {
            planes[plane * squares + i] = byte;
        }
        (top, color) = (square.top, square.color);
    }
    let mut out = MAGIC.to_vec();
    out.push(VERSION);
    let mut packed = flate2::write::ZlibEncoder::new(out, flate2::Compression::default());
    packed.write_all(&raw)?;
    packed.finish()
}

fn decode(bytes: &[u8]) -> std::io::Result<Option<Region>> {
    let Some((&version, packed)) = bytes.strip_prefix(&MAGIC).and_then(<[u8]>::split_first) else {
        return Ok(None);
    };
    if version != VERSION {
        return Err(std::io::Error::other(format!("it is of version {version}")));
    }
    let largest = BITMAP + COLUMNS * FINEST * PLANES;
    let mut raw = Vec::new();
    if flate2::read::ZlibDecoder::new(packed)
        .take(largest as u64 + 1)
        .read_to_end(&mut raw)
        .is_err()
    {
        return Ok(None);
    }
    let Some((bitmap, planes)) = raw.split_at_checked(BITMAP) else {
        return Ok(None);
    };
    let places: Vec<u16> = (0..COLUMNS as u16)
        .filter(|p| bitmap[usize::from(*p) / 8] >> (p % 8) & 1 != 0)
        .collect();
    let squares = places.len() * FINEST;
    if planes.len() != squares * PLANES {
        return Ok(None);
    }
    let (mut top, mut color) = (0i16, [0u8; 3]);
    let mut read = (0..squares).map(|i| {
        let [low, high, depth, r, g, b, light] =
            std::array::from_fn(|plane| planes[plane * squares + i]);
        let depth = i16::from(depth & DEPTH);
        if depth == 0 {
            return Square::NONE;
        }
        top = top.wrapping_add(i16::from_le_bytes([low, high]));
        for (c, step) in color.iter_mut().zip([r, g, b]) {
            *c = c.wrapping_add(step);
        }
        Square {
            top,
            bottom: top.saturating_sub(depth),
            color,
            light,
        }
    });
    let mut region = Region::new();
    for place in places {
        let mut column = Box::new([Square::NONE; FINEST]);
        for (square, from) in column.iter_mut().zip(&mut read) {
            *square = from;
        }
        region.insert(place, column);
    }
    Ok(Some(region))
}

fn read_region(path: &Path) -> std::io::Result<Region> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Region::new()),
        Err(e) => return Err(e),
    };
    Ok(decode(&bytes)?.unwrap_or_else(|| {
        crate::log_warn!("lod", "{} is damaged and is started again", path.display());
        Region::new()
    }))
}

fn write_region(path: &Path, columns: Region) -> std::io::Result<()> {
    let mut region = read_region(path)?;
    let mut changed = false;
    for (place, column) in columns {
        if region.get(&place) != Some(&column) {
            region.insert(place, column);
            changed = true;
        }
    }
    if !changed {
        return Ok(());
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, encode(&region)?)
        .and_then(|()| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

#[derive(Clone, Copy, Default)]
struct Places([u64; COLUMNS / 64]);

impl Places {
    fn set(&mut self, place: u16) {
        self.0[usize::from(place) / 64] |= 1 << (place % 64);
    }

    fn without(&self, other: &Places) -> impl Iterator<Item = usize> + use<> {
        let left: [u64; COLUMNS / 64] = std::array::from_fn(|i| self.0[i] & !other.0[i]);
        (0..COLUMNS).filter(move |i| left[i / 64] >> (i % 64) & 1 != 0)
    }
}

#[derive(Default)]
struct Known {
    present: Option<Places>,
    given: Places,
}

#[derive(Default)]
struct Disk {
    dir: Option<PathBuf>,
    near: Option<(Pos, u32)>,
    session: u32,
    regions: HashMap<Pos, Known>,
    unsaved: HashMap<Pos, Region>,
    waiting: Option<Instant>,
    idle: bool,
}

fn run(jobs: Receiver<Job>) {
    let mut disk = Disk {
        idle: true,
        ..Disk::default()
    };
    let mut read = Instant::now();
    loop {
        let write_in = disk
            .waiting
            .map(|since| WRITE_AFTER.saturating_sub(since.elapsed()));
        let read_in = (!disk.idle).then(|| READ_EVERY.saturating_sub(read.elapsed()));
        let job = match write_in.into_iter().chain(read_in).min() {
            Some(wait) => jobs.recv_timeout(wait),
            None => jobs.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match job {
            Ok(job) => {
                disk.take(job);
                while let Ok(job) = jobs.try_recv() {
                    disk.take(job);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return disk.write(),
        }
        if disk
            .waiting
            .is_some_and(|since| since.elapsed() >= WRITE_AFTER)
        {
            disk.write();
        }
        if !disk.idle && read.elapsed() >= READ_EVERY {
            while !disk.idle && !disk.read_nearest() {}
            read = Instant::now();
        }
    }
}

impl Disk {
    fn take(&mut self, job: Job) {
        match job {
            Job::Open(level) => self.open(&crate::platform::storage::dir().join("lod"), &level),
            Job::Close => self.close(),
            Job::Near(here, radius, session) => {
                self.move_to(here, radius.min(LOAD_RADIUS), session)
            }
            Job::Save(columns, in_cache) => self.save(columns, in_cache),
            Job::Flush(done) => {
                self.write();
                if let Some(done) = done {
                    let _ = done.send(());
                }
            }
        }
    }

    fn close(&mut self) {
        self.write();
        *self = Disk {
            idle: true,
            ..Disk::default()
        };
    }

    fn open(&mut self, root: &Path, level: &Level) {
        self.close();
        let dir = level.dir(root);
        let about = format!("{}\n{}\n{:x}\n", level.address, level.name, level.seed);
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(ABOUT), about)) {
            Ok(()) => {
                prune(root, &dir, DISK_LIMIT);
                self.dir = Some(dir);
            }
            Err(e) => crate::log_warn!("lod", "LOD is not saved, {}: {e}", dir.display()),
        }
    }

    fn move_to(&mut self, here: Pos, radius: u32, session: u32) {
        if self.dir.is_none() {
            return;
        }
        if self.session != session {
            self.session = session;
            self.regions
                .values_mut()
                .for_each(|known| known.given = Places::default());
        }
        self.near = Some((here, radius));
        self.idle = false;
        let reach = radius as i32;
        let (from, to) = (
            region_of((here.0 - reach, here.1 - reach)),
            region_of((here.0 + reach, here.1 + reach)),
        );
        self.regions
            .retain(|&(x, z), _| (from.0..=to.0).contains(&x) && (from.1..=to.1).contains(&z));
        for x in from.0..=to.0 {
            for z in from.1..=to.1 {
                let known = self.regions.entry((x, z)).or_default();
                for place in known.given.without(&Places::default()).collect::<Vec<_>>() {
                    if !lod_cache::is_kept(here, radius, chunk_at((x, z), place)) {
                        known.given.0[place / 64] &= !(1 << (place % 64));
                    }
                }
            }
        }
    }

    fn save(&mut self, columns: Vec<(Pos, Box<Finest>)>, in_cache: bool) {
        if self.dir.is_none() {
            return;
        }
        self.waiting.get_or_insert_with(Instant::now);
        for (pos, column) in columns {
            let (region, place) = (region_of(pos), place_of(pos));
            if let Some(known) = self.regions.get_mut(&region) {
                if in_cache {
                    known.given.set(place);
                }
                if let Some(present) = &mut known.present {
                    present.set(place);
                }
            }
            self.unsaved
                .entry(region)
                .or_default()
                .insert(place, column);
        }
    }

    fn write(&mut self) {
        self.waiting = None;
        let unsaved = std::mem::take(&mut self.unsaved);
        let Some(dir) = &self.dir else { return };
        if !unsaved.is_empty() {
            let _ = std::fs::create_dir_all(dir);
        }
        for (region, columns) in unsaved {
            let path = file(dir, region);
            if let Err(e) = write_region(&path, columns) {
                crate::log_warn!("lod", "could not save {}: {e}", path.display());
            }
        }
    }

    fn read_nearest(&mut self) -> bool {
        let (Some(dir), Some((here, radius))) = (&self.dir, self.near) else {
            self.idle = true;
            return false;
        };
        let in_reach = |region: Pos, place: usize| {
            let (x, z) = chunk_at(region, place);
            is_in_view_distance(here.0, here.1, radius, x, z)
        };
        let nearest = self
            .regions
            .iter()
            .filter(|&(&region, known)| match &known.present {
                None => (0..COLUMNS).any(|place| in_reach(region, place)),
                Some(present) => present
                    .without(&known.given)
                    .any(|place| in_reach(region, place)),
            })
            .map(|(&region, _)| region)
            .min_by_key(|&region| apart(here, chunk_at(region, COLUMNS / 2 + SIDE as usize / 2)));
        let Some(region) = nearest else {
            self.idle = true;
            return false;
        };
        let path = file(dir, region);
        let mut columns = read_region(&path).unwrap_or_else(|e| {
            crate::log_warn!("lod", "could not read {}: {e}", path.display());
            Region::new()
        });
        if let Some(unsaved) = self.unsaved.get(&region) {
            columns.extend(
                unsaved
                    .iter()
                    .map(|(place, column)| (*place, column.clone())),
            );
        }
        let known = self.regions.entry(region).or_default();
        let mut present = Places::default();
        columns.keys().for_each(|&place| present.set(place));
        let mut saved = Reduced::new();
        for place in present.without(&known.given) {
            if in_reach(region, place)
                && let Some(column) = columns.get(&(place as u16))
            {
                saved.push((chunk_at(region, place), Box::new(Column::of(column))));
            }
        }
        for (pos, _) in &saved {
            known.given.set(place_of(*pos));
        }
        known.present = Some(present);
        let any = !saved.is_empty();
        lod_cache::insert_saved(self.session, saved);
        any
    }
}

fn file(dir: &Path, (x, z): Pos) -> PathBuf {
    dir.join(format!("r.{x}.{z}.lod"))
}

const ABOUT: &str = "world.txt";

fn prune(root: &Path, keep: &Path, limit: u64) {
    let entries = |dir: &Path, folders: bool| {
        let found = std::fs::read_dir(dir).into_iter().flatten().flatten();
        found.filter(move |e| {
            e.file_type()
                .is_ok_and(|t| if folders { t.is_dir() } else { t.is_file() })
        })
    };
    let mut worlds: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for world in entries(root, true).flat_map(|server| entries(&server.path(), true)) {
        let (mut played, mut size) = (SystemTime::UNIX_EPOCH, 0);
        for about in entries(&world.path(), false).filter_map(|file| file.metadata().ok()) {
            size += about.len();
            played = played.max(about.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        }
        worlds.push((played, size, world.path()));
    }
    let mut total: u64 = worlds.iter().map(|(_, size, _)| size).sum();
    worlds.sort();
    for (_, size, world) in worlds {
        if total <= limit {
            break;
        }
        if world == keep {
            continue;
        }
        for file in entries(&world, false) {
            let name = file.file_name();
            let ours = Path::new(&name)
                .extension()
                .is_some_and(|e| e == "lod" || e == "tmp")
                || name == ABOUT;
            if ours {
                let _ = std::fs::remove_file(file.path());
            }
        }
        let _ = std::fs::remove_dir(&world);
        if let Some(server) = world.parent() {
            let _ = std::fs::remove_dir(server);
        }
        total -= size;
        crate::log_info!(
            "lod",
            "deleted the saved LOD in {} to stay under the size limit",
            world.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(seed: i16) -> Box<Finest> {
        Box::new(std::array::from_fn(|i| {
            if i % 7 == 3 {
                return Square::NONE;
            }
            let top = seed * 31 - 64 + (i as i16 % 9) * 40;
            Square {
                top,
                bottom: top - 1 - (i as i16 % 49),
                color: [i as u8, 255 - i as u8, seed as u8],
                light: 0xF0 | i as u8 % 16,
            }
        }))
    }

    fn sample() -> Region {
        [0, 5, 31, 32, 1023]
            .into_iter()
            .map(|place| (place, column(place as i16 % 11)))
            .collect()
    }

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("lod_disk_{name}_{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_region_comes_back_as_it_was() {
        let region = sample();
        assert!(decode(&encode(&region).unwrap()).unwrap() == Some(region));
        assert!(decode(&encode(&Region::new()).unwrap()).unwrap() == Some(Region::new()));
    }

    #[test]
    fn a_damaged_file_is_not_read_and_a_newer_one_is_left_alone() {
        let whole = encode(&sample()).unwrap();
        for cut in [0, 3, 5, 20, whole.len() / 2] {
            assert!(decode(&whole[..cut]).unwrap().is_none(), "{cut}");
        }
        let mut flipped = whole.clone();
        flipped[whole.len() / 2] ^= 0x10;
        assert!(decode(&flipped).unwrap().is_none());
        let mut newer = whole;
        newer[4] = VERSION + 1;
        assert!(decode(&newer).is_err());

        let dir = Folder::new("newer");
        let path = file(&dir.0, (0, 0));
        std::fs::write(&path, &newer).unwrap();
        assert!(write_region(&path, sample()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), newer);
    }

    #[test]
    fn writing_adds_to_what_is_there() {
        let dir = Folder::new("adds");
        let path = file(&dir.0, (-1, 2));
        write_region(&path, [(7, column(1)), (8, column(2))].into()).unwrap();
        write_region(&path, [(8, column(3)), (9, column(4))].into()).unwrap();
        assert!(
            read_region(&path).unwrap() == [(7, column(1)), (8, column(3)), (9, column(4))].into()
        );
    }

    #[test]
    fn a_chunk_finds_its_place_again() {
        for pos in [
            (0, 0),
            (-1, -1),
            (-33, 64),
            (31, -32),
            (1_875_000, -1_875_000),
        ] {
            assert_eq!(chunk_at(region_of(pos), usize::from(place_of(pos))), pos);
        }
    }

    #[test]
    fn a_folder_name_holds_nothing_a_path_could_use() {
        for text in [
            "../../etc",
            "con",
            "a/b\\c:d",
            "play.example.net:25565",
            "",
            &"x".repeat(500),
        ] {
            let name = folder(text);
            assert!(
                name.len() <= 57
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
                "{name}"
            );
        }
        assert_ne!(folder("a.b"), folder("a_b"));
    }

    #[test]
    fn the_world_played_longest_ago_goes_first() {
        let root = Folder::new("prune");
        let world = |name: &str, days: u64| {
            let dir = root.0.join("server").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("r.0.0.lod");
            std::fs::write(&path, [0; 100]).unwrap();
            let at = SystemTime::UNIX_EPOCH + Duration::from_secs(days * 86400);
            std::fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(at)
                .unwrap();
            dir
        };
        let (oldest, old, new) = (world("a", 1), world("b", 2), world("c", 3));
        prune(&root.0, &oldest, 250);
        assert!(oldest.exists() && !old.exists() && new.exists());
        prune(&root.0, &oldest, 250);
        assert!(oldest.exists() && new.exists());
    }
}
