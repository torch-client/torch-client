use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use azalea_core::position::ChunkPos;

use crate::util::chunk_tracking::is_in_view_distance;

static CACHED: Mutex<Option<HashSet<(i32, i32)>>> = Mutex::new(None);

static PLAYER_CHUNK: AtomicI64 = AtomicI64::new(0);

static RADIUS: AtomicU32 = AtomicU32::new(0);

fn within(x: i32, z: i32) -> bool {
    let radius = RADIUS.load(Ordering::Relaxed);
    let here = PLAYER_CHUNK.load(Ordering::Relaxed);
    radius != 0 && is_in_view_distance((here >> 32) as i32, here as i32, radius, x, z)
}

fn with_cached<T>(f: impl FnOnce(&mut HashSet<(i32, i32)>) -> T) -> T {
    f(CACHED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_default())
}

pub fn install() {
    azalea_world::retain::set_forget_filter(keep);
}

pub fn set_radius(chunks: u32) {
    RADIUS.store(chunks, Ordering::Relaxed);
}

fn keep(pos: ChunkPos) -> bool {
    let keep = within(pos.x, pos.z);
    if keep {
        with_cached(|c| c.insert((pos.x, pos.z)));
    }
    keep
}

pub fn is_cached(cx: i32, cz: i32) -> bool {
    with_cached(|c| c.contains(&(cx, cz)))
}

pub fn reclaim(cx: i32, cz: i32) -> bool {
    with_cached(|c| c.remove(&(cx, cz)))
}

pub fn reset() {
    with_cached(HashSet::clear);
}

pub(crate) fn tick(bot: &azalea::Client, shared: &crate::session::SharedMutex, pos: azalea::Vec3) {
    let (px, pz) = ((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4);
    PLAYER_CHUNK.store((px as i64) << 32 | (pz as u32 as i64), Ordering::Relaxed);

    let (Ok(partial), Ok(world)) = (bot.partial_world(), bot.world()) else {
        return;
    };
    let mut evict = Vec::new();
    with_cached(|c| {
        c.retain(|&(x, z)| {
            let keep = within(x, z);
            if !keep {
                evict.push((x, z));
            }
            keep
        })
    });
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
