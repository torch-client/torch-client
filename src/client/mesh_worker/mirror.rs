use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;

use azalea_buf::AzBuf;
use azalea_core::position::{BlockPos, ChunkPos as AzChunkPos};
use azalea_protocol::packets::game::c_level_chunk_with_light::ClientboundLevelChunkWithLight;
use azalea_protocol::packets::game::c_light_update::ClientboundLightUpdatePacketData;
use azalea_world::{Chunk, World};
use parking_lot::RwLock;
use wasm_bindgen::{JsCast, prelude::Closure};

use super::msg::{self, ToWorker};
use crate::client::worker::{JobQueue, JobScope, Scratch};
use crate::lighting::level::LightWorker;
use crate::lighting::{ColumnPos, LightJob, SectionPos};
use crate::session::SharedMutex;
use crate::{log_error, log_info};

struct Level {
    world: Arc<RwLock<World>>,
    resident: HashMap<(i32, i32), Arc<RwLock<Chunk>>>,
    min_y: i32,
    height: u32,
    forgotten: u32,
}

const COMPACT_INTERVAL: u32 = 256;

const POST_SECTIONS: usize = 64;

struct Mirror {
    shared: Arc<SharedMutex>,
    queue: Arc<JobQueue>,
    scratch: Scratch,
    light: LightWorker,
    level: Option<Level>,
    meshed: HashSet<(i32, i32)>,
    batch: Vec<LightJob>,
    dirty: Vec<SectionPos>,
    added: Vec<ColumnPos>,
    removed: Vec<ColumnPos>,
    page_backlog: usize,
    posted: u32,
    acked: u32,
}

thread_local! {
    static MIRROR: RefCell<Option<Mirror>> = const { RefCell::new(None) };
    static CHANGED: RefCell<Vec<BlockPos>> = const { RefCell::new(Vec::new()) };
    static LOST: RefCell<Option<Vec<(i32, i32)>>> = const { RefCell::new(None) };
    static ON_MESSAGE: RefCell<Option<Closure<dyn FnMut(web_sys::MessageEvent)>>> =
        const { RefCell::new(None) };
}

fn scope() -> web_sys::DedicatedWorkerGlobalScope {
    js_sys::global().unchecked_into()
}

pub(crate) fn note_lost(cx: i32, cz: i32) -> bool {
    LOST.with(|lost| match lost.borrow_mut().as_mut() {
        Some(list) => {
            list.push((cx, cz));
            true
        }
        None => false,
    })
}

fn clear_lost() {
    LOST.with(|lost| {
        if let Some(list) = lost.borrow_mut().as_mut() {
            list.clear();
        }
    });
}

fn take_lost() -> Vec<(i32, i32)> {
    LOST.with(|lost| {
        lost.borrow_mut()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    })
}

fn post(bytes: Vec<u8>) {
    let buffer = super::host::to_buffer(&bytes);
    let _ = scope().post_message_with_transfer(&buffer, &js_sys::Array::of1(&buffer));
}

pub fn start(assets: Vec<u8>) {
    console_error_panic_hook::set_once();
    crate::diag::panic_report::install_alloc_error_hook();
    if let Err(e) = crate::load_assets(assets) {
        post(msg::failed(&format!(
            "the assets could not be unpacked: {e}"
        )));
        return;
    }
    let started = crate::platform::time::Instant::now();
    crate::bake_block_lookups();
    crate::log_debug!(
        "mesh",
        "worker baked the block atlas in {:.0} ms",
        started.elapsed().as_secs_f32() * 1000.0
    );

    if azalea_world::block_change::set_block_change_hook(Box::new(|pos, _old, _new| {
        CHANGED.with(|c| c.borrow_mut().push(pos));
    }))
    .is_err()
    {
        post(msg::failed("the block-change hook was already taken"));
        return;
    }

    LOST.with(|lost| *lost.borrow_mut() = Some(Vec::new()));
    let shared = Arc::new(SharedMutex::default());
    let queue = crate::client::worker::spawn_chunk_workers(shared.clone());
    queue.prefer_loads();
    let light = LightWorker::new(crate::client::worldsync::light_map().clone())
        .without_stats()
        .tracking_changes();
    MIRROR.with(|slot| {
        *slot.borrow_mut() = Some(Mirror {
            shared,
            queue,
            scratch: Scratch::new(),
            light,
            level: None,
            meshed: HashSet::new(),
            batch: Vec::new(),
            dirty: Vec::new(),
            added: Vec::new(),
            removed: Vec::new(),
            page_backlog: 0,
            posted: 0,
            acked: 0,
        });
    });

    let handler =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            on_message(e)
        });
    scope().set_onmessage(Some(handler.as_ref().unchecked_ref()));
    ON_MESSAGE.with(|slot| *slot.borrow_mut() = Some(handler));
    post(msg::ready());
}

fn on_message(event: web_sys::MessageEvent) {
    let data = event.data();
    let Some(buffer) = data.dyn_ref::<js_sys::ArrayBuffer>() else {
        return;
    };
    let bytes = js_sys::Uint8Array::new(buffer).to_vec();
    let Some(message) = super::tally::time(
        "decode",
        || ToWorker::decode(&bytes),
        |_| bytes.len() as u64,
    ) else {
        log_error!("mesh", "the page sent a message this worker cannot read");
        return;
    };
    MIRROR.with(|slot| {
        let Ok(mut slot) = slot.try_borrow_mut() else {
            scope().set_onmessage(None);
            post(msg::failed(
                "an earlier message panicked; the mirror is unusable",
            ));
            return;
        };
        if let Some(mirror) = slot.as_mut() {
            mirror.handle(message);
        }
    });
    super::tally::flush("worker");
}

impl Mirror {
    fn handle(&mut self, message: ToWorker) {
        super::tally::time(message.name(), || self.apply(message), |_| 0);
        let changed: Vec<BlockPos> = CHANGED.with(|c| std::mem::take(&mut *c.borrow_mut()));
        for pos in changed {
            self.on_block_changed(pos);
        }
        if !self.batch.is_empty() {
            let batch = std::mem::take(&mut self.batch);
            let jobs = batch.len() as u64;
            super::tally::time("light", || self.run_light(batch), |_| jobs);
        }
        super::tally::time("publish", || self.publish_light(), |&n| n as u64);
        super::tally::time("mesh", || self.mesh(), |&n| n as u64);
    }

    fn apply(&mut self, message: ToWorker) {
        match message {
            ToWorker::Options {
                lighting,
                smooth,
                cutout_leaves,
                biome_blend,
                fake_air,
            } => {
                crate::renderer::set_lighting_enabled(lighting);
                let moved = crate::renderer::smooth_lighting_enabled() != smooth
                    || crate::renderer::cutout_leaves_enabled() != cutout_leaves
                    || crate::renderer::biome_blend_enabled() != biome_blend
                    || crate::renderer::fake_air_pocket() != fake_air;
                crate::renderer::set_smooth_lighting(smooth);
                crate::renderer::set_cutout_leaves(cutout_leaves);
                crate::renderer::set_biome_blend(biome_blend);
                crate::renderer::set_fake_air_pocket(fake_air);
                if moved {
                    self.remesh_meshed();
                }
            }
            ToWorker::Level { dim, min_y, height } => {
                crate::renderer::dimension::set_current(crate::renderer::dimension::from_id(dim));
                if self
                    .level
                    .as_ref()
                    .is_none_or(|l| l.min_y != min_y || l.height != height)
                {
                    self.new_level(min_y, height);
                }
            }
            ToWorker::BiomeTable(table) => crate::client::worker::install_biome_table(table),
            ToWorker::Chunk {
                cx,
                cz,
                mesh,
                packet,
            } => self.chunk(cx, cz, mesh, &packet),
            ToWorker::LightUpdate { cx, cz, data } => {
                let Ok(data) =
                    ClientboundLightUpdatePacketData::azalea_read(&mut Cursor::new(&data[..]))
                else {
                    log_error!("mesh", "a light update for {cx},{cz} would not decode");
                    return;
                };
                self.batch.push(LightJob::Light {
                    col: ColumnPos { x: cx, z: cz },
                    light: crate::client::packets::server_light(&data),
                });
            }
            ToWorker::Blocks(blocks) => self.write_blocks(blocks),
            ToWorker::Hidden {
                version,
                active,
                cells,
                writes,
            } => {
                use crate::client::worldsync::hidden;
                hidden::install(version, active, &cells);
                self.write_blocks(writes);
                let Some(world) = self.level.as_ref().map(|l| l.world.clone()) else {
                    return;
                };
                for ([x, y, z], what) in cells {
                    if what == hidden::RELEASED {
                        continue;
                    }
                    for (cx, cz, scope) in
                        crate::client::worldsync::remesh_jobs(BlockPos { x, y, z })
                    {
                        if self.meshed.contains(&(cx, cz)) {
                            self.queue.push(world.clone(), cx, cz, scope);
                        }
                    }
                }
            }
            ToWorker::ColumnBiomes(columns) => self.column_biomes(&columns),
            ToWorker::Unload { cx, cz } => self.unload(cx, cz),
            ToWorker::Backlog { pending, received } => {
                self.page_backlog = pending as usize;
                self.acked = received;
            }
            ToWorker::ResetLight => {
                self.queue.reset();
                self.meshed.clear();
                clear_lost();
                self.clear_light_delta();
                self.batch.push(LightJob::Reset);
            }
            ToWorker::ResetLevel => {
                self.queue.reset();
                self.meshed.clear();
                clear_lost();
                self.level = None;
                self.clear_light_delta();
                self.batch.clear();
                self.batch.push(LightJob::Reset);
                crate::client::worker::reset_biome_table();
                crate::client::worldsync::hidden::reset();
                let mut s = self.shared.lock().unwrap();
                s.session.pending_chunks.clear();
                s.session.pending_edits.clear();
                s.session.meshed_columns.cleared();
            }
            #[cfg(feature = "shader_support")]
            ToWorker::PackIds(bytes) => {
                let ids = crate::renderer::packvertex::BlockIds::decode(&bytes).map(Arc::new);
                crate::renderer::packvertex::set_current(ids);
            }
            #[cfg(resource_packs)]
            ToWorker::Packs(layers) => {
                let started = crate::platform::time::Instant::now();
                crate::platform::assets::archive::set_selected(layers);
                crate::bake_block_lookups();
                log_info!(
                    "mesh",
                    "worker baked the block atlas again for the packs in {:.0} ms",
                    started.elapsed().as_secs_f32() * 1000.0
                );
                self.remesh_meshed();
            }
        }
    }

    fn write_blocks(&self, blocks: Vec<(i32, i32, i32, u32)>) {
        let Some(level) = self.level.as_ref() else {
            return;
        };
        let world = level.world.read();
        for (x, y, z, state) in blocks {
            let state = azalea::block::BlockState::try_from(state)
                .unwrap_or(azalea::block::BlockState::AIR);
            world.set_block_state(BlockPos { x, y, z }, state);
        }
    }

    fn remesh_meshed(&mut self) {
        if let Some(world) = self.level.as_ref().map(|l| l.world.clone()) {
            for &(cx, cz) in &self.meshed {
                self.queue.push(world.clone(), cx, cz, JobScope::Column);
            }
        }
    }

    fn clear_light_delta(&mut self) {
        self.dirty.clear();
        self.added.clear();
        self.removed.clear();
        self.light.take_changed();
    }

    fn new_level(&mut self, min_y: i32, height: u32) {
        let world = World {
            chunks: azalea_world::ChunkStorage::new(height, min_y),
            ..Default::default()
        };
        self.level = Some(Level {
            world: Arc::new(RwLock::new(world)),
            resident: HashMap::new(),
            min_y,
            height,
            forgotten: 0,
        });
        self.meshed.clear();
        self.clear_light_delta();
        self.batch.push(LightJob::Reset);
    }

    fn chunk(&mut self, cx: i32, cz: i32, mesh: Vec<(i32, i32)>, packet: &[u8]) {
        let Some(level) = self.level.as_mut() else {
            log_error!("mesh", "a chunk arrived for {cx},{cz} before its level did");
            for (x, z) in mesh {
                note_lost(x, z);
            }
            return;
        };
        let mut light = None;
        if packet.is_empty() && !level.resident.contains_key(&(cx, cz)) {
            log_error!("mesh", "column {cx},{cz} arrived with no blocks to mesh");
        }
        let decoded = (!packet.is_empty())
            .then(
                || match ClientboundLevelChunkWithLight::azalea_read(&mut Cursor::new(packet)) {
                    Ok(p) => Some(p),
                    Err(_) => {
                        log_error!("mesh", "the chunk packet for {cx},{cz} would not decode");
                        None
                    }
                },
            )
            .flatten();
        if let Some(p) = decoded {
            let (chunk, failure) = Chunk::read_lenient(
                &p.chunk_data.buffer,
                level.height,
                level.min_y,
                &p.chunk_data.heightmaps,
                crate::client::worker::installed_biome_count(),
            );
            if let Some(failure) = failure {
                crate::log_debug!(
                    "mesh",
                    "column {cx},{cz} decoded up to section {} of {}",
                    failure.section,
                    failure.sections
                );
            }
            let arc = level
                .world
                .write()
                .chunks
                .upsert(AzChunkPos { x: cx, z: cz }, chunk);
            level.resident.insert((cx, cz), arc);
            light = Some(crate::client::packets::server_light(&p.light_data));
        }
        for col in &mesh {
            self.meshed.insert(*col);
        }
        let col = ColumnPos { x: cx, z: cz };
        self.added.push(col);
        self.batch.push(LightJob::Chunk {
            world: level.world.clone(),
            col,
            mesh: mesh.into_iter().map(|(x, z)| ColumnPos { x, z }).collect(),
            light,
        });
    }

    fn column_biomes(&mut self, columns: &[(i32, i32, Vec<u8>)]) {
        let Some(level) = self.level.as_ref() else {
            return;
        };
        for (cx, cz, data) in columns {
            let Some(chunk) = level.resident.get(&(*cx, *cz)) else {
                continue;
            };
            if let Err(failure) = chunk
                .write()
                .replace_biomes(data, crate::client::worker::installed_biome_count())
            {
                crate::log_debug!(
                    "mesh",
                    "a biome update for {cx},{cz} would not decode at section {}",
                    failure.section
                );
            }
        }
        let mut seen = HashSet::new();
        let changed = columns.iter().map(|&(cx, cz, _)| (cx, cz));
        for (cx, cz) in crate::client::worldsync::biome_remesh(changed) {
            if self.meshed.contains(&(cx, cz)) && seen.insert((cx, cz)) {
                self.queue
                    .push(level.world.clone(), cx, cz, JobScope::Column);
            }
        }
    }

    fn unload(&mut self, cx: i32, cz: i32) {
        self.meshed.remove(&(cx, cz));
        self.queue.forget_chunk(cx, cz);
        self.removed.push(ColumnPos { x: cx, z: cz });
        self.batch.push(LightJob::Unload {
            col: ColumnPos { x: cx, z: cz },
        });
        let Some(level) = self.level.as_mut() else {
            return;
        };
        level.resident.remove(&(cx, cz));
        level.forgotten += 1;
        if level.forgotten >= COMPACT_INTERVAL {
            level.forgotten = 0;
            level.world.write().chunks.compact_dead();
        }
    }

    fn on_block_changed(&mut self, pos: BlockPos) {
        let Some(world) = self.level.as_ref().map(|l| l.world.clone()) else {
            return;
        };
        for (cx, cz, scope) in crate::client::worldsync::remesh_jobs(pos) {
            if self.meshed.contains(&(cx, cz)) {
                self.queue.push(world.clone(), cx, cz, scope);
            }
        }
        self.batch.push(LightJob::Block { pos });
    }

    fn run_light(&mut self, batch: Vec<LightJob>) {
        let level_world = self.level.as_ref().map(|l| l.world.clone());
        let Mirror {
            light,
            queue,
            meshed,
            dirty,
            ..
        } = self;
        let mut whole: HashSet<(i32, i32)> = HashSet::new();
        let mut on_dirty =
            |_: &Arc<RwLock<World>>,
             sections: &[SectionPos],
             to_mesh: &[(Arc<RwLock<World>>, ColumnPos)]| {
                for (world, col) in to_mesh {
                    whole.insert((col.x, col.z));
                    queue.push(world.clone(), col.x, col.z, JobScope::Column);
                }
                super::tally::count("columns queued", to_mesh.len() as u64);
                let mut relights = 0u64;
                if let Some(world) = level_world.as_ref() {
                    let w = world.read();
                    let bottom = w.chunks.min_y() >> 4;
                    for sec in sections {
                        if whole.contains(&(sec.x, sec.z)) || !meshed.contains(&(sec.x, sec.z)) {
                            continue;
                        }
                        let has_blocks = usize::try_from(sec.y - bottom).ok().is_some_and(|i| {
                            w.chunks
                                .get(&AzChunkPos { x: sec.x, z: sec.z })
                                .is_some_and(|c| {
                                    c.read().sections.get(i).is_some_and(|s| s.block_count != 0)
                                })
                        });
                        if has_blocks {
                            queue.push_relight(world.clone(), sec.x, sec.z, sec.y);
                            relights += 1;
                        }
                    }
                }
                super::tally::count("relights queued", relights);
                dirty.extend_from_slice(sections);
            };
        light.run_batch(batch, &mut on_dirty);
    }

    fn publish_light(&mut self) -> usize {
        if !crate::renderer::lighting_enabled() {
            self.clear_light_delta();
            return 0;
        }
        if self.dirty.is_empty() && self.added.is_empty() && self.removed.is_empty() {
            return 0;
        }
        let dirty = std::mem::take(&mut self.dirty);
        let mut columns = std::mem::take(&mut self.added);
        let removed = std::mem::take(&mut self.removed);
        let mut seen: HashSet<(i32, i32)> = columns.iter().map(|c| (c.x, c.z)).collect();
        for sec in &dirty {
            if seen.insert((sec.x, sec.z)) {
                columns.push(ColumnPos { x: sec.x, z: sec.z });
            }
        }
        let mut once = HashSet::new();
        let mut changed = self.light.take_changed();
        changed.retain(|sec| once.insert(*sec));
        let map = crate::client::worldsync::light_map().read();
        post(msg::light(&map, &changed, &columns, &removed));
        changed.len()
    }

    fn mesh(&mut self) -> usize {
        let in_transit = self.posted.wrapping_sub(self.acked) as usize;
        self.queue.set_backlog(self.page_backlog + in_transit);
        crate::client::worker::drain_all(
            &self.queue,
            &self.shared,
            &mut self.scratch,
            POST_SECTIONS,
        );
        let (mut chunks, mut edits, columns) = {
            let mut s = self.shared.lock().unwrap();
            (
                std::mem::take(&mut s.session.pending_chunks),
                std::mem::take(&mut s.session.pending_edits),
                s.session.meshed_columns.take_keys(),
            )
        };
        let lost = take_lost();
        for col in &lost {
            self.meshed.remove(col);
        }
        if chunks.is_empty() && edits.is_empty() && columns.is_empty() && lost.is_empty() {
            return 0;
        }
        let n = chunks.len() + edits.len();
        self.posted = self.posted.wrapping_add(n as u32);
        post(msg::sections(
            chunks.make_contiguous(),
            edits.make_contiguous(),
            &columns,
            &lost,
        ));
        n
    }
}
