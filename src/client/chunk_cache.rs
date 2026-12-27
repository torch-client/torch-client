use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use azalea_core::position::ChunkPos;

use crate::client::lod_cache;
#[cfg(not(target_arch = "wasm32"))]
use crate::client::lod_disk;
use crate::renderer::dimension::{self, Dimension};
use crate::util::chunk_tracking::is_in_view_distance;

static CACHED: Mutex<Option<HashMap<(i32, i32), u8>>> = Mutex::new(None);

const HANDOVER_TICKS: u8 = 20;
const REDUCED_PER_TICK: usize = 16;

static PLAYER_CHUNK: AtomicI64 = AtomicI64::new(0);

static RADIUS: AtomicU32 = AtomicU32::new(0);
static LOD_RADIUS: AtomicU32 = AtomicU32::new(0);

fn within(radius: &AtomicU32, x: i32, z: i32) -> bool {
    let radius = radius.load(Ordering::Relaxed);
    let here = PLAYER_CHUNK.load(Ordering::Relaxed);
    radius != 0 && is_in_view_distance((here >> 32) as i32, here as i32, radius, x, z)
}

fn reduces(x: i32, z: i32) -> bool {
    dimension::current() != Dimension::Nether && within(&LOD_RADIUS, x, z)
}

fn with_cached<T>(f: impl FnOnce(&mut HashMap<(i32, i32), u8>) -> T) -> T {
    f(CACHED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default())
}

pub fn install() {
    azalea_world::retain::set_forget_filter(keep);
}

pub fn set_radius(chunks: u32, lod_chunks: u32) {
    RADIUS.store(chunks, Ordering::Relaxed);
    LOD_RADIUS.store(lod_chunks, Ordering::Relaxed);
}

pub fn keep(pos: ChunkPos) -> bool {
    let keep = within(&RADIUS, pos.x, pos.z) || reduces(pos.x, pos.z);
    if keep {
        with_cached(|c| c.insert((pos.x, pos.z), 0));
    }
    keep
}

pub fn is_cached(cx: i32, cz: i32) -> bool {
    with_cached(|c| c.contains_key(&(cx, cz)))
}

pub fn reclaim(cx: i32, cz: i32) -> bool {
    with_cached(|c| c.remove(&(cx, cz)).is_some())
}

pub(crate) fn reset(
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    shared: &crate::session::SharedMutex,
) {
    with_cached(HashMap::clear);
    lod_cache::clear();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let address = shared.lock().unwrap().session.server_key();
        lod_disk::level_reset(address);
    }
}

pub(crate) fn tick(bot: &azalea::Client, shared: &crate::session::SharedMutex, pos: azalea::Vec3) {
    let (Ok(partial), Ok(world)) = (bot.partial_world(), bot.world()) else {
        return;
    };
    if !crate::client::viewwindow::is_positioned(&partial.read()) {
        return;
    }
    let (px, pz) = ((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4);
    PLAYER_CHUNK.store((px as i64) << 32 | (pz as u32 as i64), Ordering::Relaxed);
    let radius = LOD_RADIUS.load(Ordering::Relaxed);
    #[cfg(not(target_arch = "wasm32"))]
    lod_disk::tick(&partial, &world, (px, pz), radius);
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))]
    let looked = lod_cache::follow((px, pz), radius);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(session) = looked {
        lod_disk::near((px, pz), radius, session);
    }

    let (mut evict, mut reduce) = (Vec::new(), Vec::new());
    with_cached(|c| {
        c.retain(|&(x, z), left| {
            if within(&RADIUS, x, z) {
                *left = 0;
                return true;
            }
            if *left == 0 && reduces(x, z) {
                if reduce.len() < REDUCED_PER_TICK {
                    reduce.push((x, z));
                    *left = HANDOVER_TICKS;
                }
                return true;
            }
            *left = left.saturating_sub(1);
            if *left == 0 {
                evict.push((x, z));
            }
            *left != 0
        })
    });
    let reduced = lod_cache::reduce(&world, &reduce);
    #[cfg(not(target_arch = "wasm32"))]
    lod_disk::reduced(&reduced);
    lod_cache::insert(reduced);
    if evict.is_empty() {
        return;
    }
    let holder = azalea::local_player::WorldHolder {
        partial: partial.clone(),
        shared: world,
    };
    for (cx, cz) in evict {
        partial.write().chunks.forget_held(&ChunkPos::new(cx, cz));
        crate::client::worldsync::forget_chunk(&holder, shared, cx, cz);
    }
}
