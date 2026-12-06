use crate::platform::time::Instant;
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bevy::prelude::*;

use super::systems::{ChunkIndex, LAYER_OPAQUE, LAYER_WATER, SectionSlot, WorldCamera};
use super::terrain_pool::{TerrainOp, TerrainOps};
use super::visgraph::{Direction, VisibilitySet};

#[derive(Resource, Default)]
pub struct OcclusionState {
    section: Option<(i32, i32, i32)>,
    generation: u64,
    smart_cull: bool,
    filled_at: Option<Instant>,
    grid: Grid,
    spare: Grid,
    snapshot: VisSnapshot,
    task: Option<FillTask>,
    pub fills: u64,
}

const TERRAIN_REFILL_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Default)]
struct Grid {
    window: Window,
    sources: Vec<u8>,
    directions: Vec<u8>,
    seen: Bits,
    reached: Bits,
    list: Vec<u32>,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Window {
    origin: (i32, i32, i32),
    dim_x: usize,
    dim_y: usize,
    dim_z: usize,
}

impl Window {
    fn new(here: (i32, i32, i32), radius: i32, y_lo: i32, y_hi: i32) -> Window {
        Window {
            origin: (here.0 - radius, y_lo, here.2 - radius),
            dim_x: (2 * radius + 1) as usize,
            dim_z: (2 * radius + 1) as usize,
            dim_y: (((y_hi - y_lo) / 16) + 1).max(1) as usize,
        }
    }

    fn cells(&self) -> usize {
        self.dim_x * self.dim_y * self.dim_z
    }

    fn index(&self, pos: (i32, i32, i32)) -> Option<usize> {
        let x = pos.0 - self.origin.0;
        let z = pos.2 - self.origin.2;
        let y = (pos.1 - self.origin.1).div_euclid(16);
        if x < 0 || z < 0 || y < 0 {
            return None;
        }
        let (x, y, z) = (x as usize, y as usize, z as usize);
        if x >= self.dim_x || y >= self.dim_y || z >= self.dim_z {
            return None;
        }
        Some((y * self.dim_z + z) * self.dim_x + x)
    }

    #[cfg(test)]
    fn pos(&self, i: usize) -> (i32, i32, i32) {
        let x = i % self.dim_x;
        let z = (i / self.dim_x) % self.dim_z;
        let y = i / (self.dim_x * self.dim_z);
        (
            self.origin.0 + x as i32,
            self.origin.1 + y as i32 * 16,
            self.origin.2 + z as i32,
        )
    }
}

#[derive(Default)]
struct Bits(Vec<u64>);

impl Bits {
    fn reset(&mut self, cells: usize) {
        self.0.clear();
        self.0.resize(cells.div_ceil(64), 0);
    }

    fn get(&self, i: usize) -> bool {
        self.0[i / 64] & (1 << (i % 64)) != 0
    }

    fn set(&mut self, i: usize) {
        self.0[i / 64] |= 1 << (i % 64);
    }
}

impl Grid {
    fn resize(&mut self, here: (i32, i32, i32), radius: i32, y_lo: i32, y_hi: i32) {
        self.window = Window::new(here, radius, y_lo, y_hi);
        let cells = self.window.cells();
        self.sources.clear();
        self.sources.resize(cells, 0);
        self.directions.clear();
        self.directions.resize(cells, 0);
        self.seen.reset(cells);
        self.reached.reset(cells);
        self.list.clear();
    }

    fn index(&self, pos: (i32, i32, i32)) -> Option<usize> {
        self.window.index(pos)
    }

    fn fill<F>(&mut self, here: (i32, i32, i32), radius: i32, y_lo: i32, y_hi: i32, vis_at: F)
    where
        F: Fn((i32, i32, i32)) -> VisibilitySet,
    {
        self.resize(here, radius, y_lo, y_hi);
        let mut queue: VecDeque<(i32, i32, i32)> = VecDeque::with_capacity(1024);

        match self.index(here) {
            Some(i) => {
                self.seen.set(i);
                queue.push_back(here);
            }
            None => {
                let above = here.1 > y_hi;
                let plane = if above { y_hi } else { y_lo };
                let source = 1u8
                    << if above {
                        Direction::Down.index()
                    } else {
                        Direction::Up.index()
                    };
                let mut seeds: Vec<(i32, i32, i32)> = Vec::new();
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        let mut directions = source;
                        if dx > 0 {
                            directions |= 1 << Direction::East.index();
                        } else if dx < 0 {
                            directions |= 1 << Direction::West.index();
                        }
                        if dz > 0 {
                            directions |= 1 << Direction::South.index();
                        } else if dz < 0 {
                            directions |= 1 << Direction::North.index();
                        }
                        let pos = (here.0 + dx, plane, here.2 + dz);
                        let Some(i) = self.index(pos) else { continue };
                        self.seen.set(i);
                        self.sources[i] = source;
                        self.directions[i] = directions;
                        seeds.push(pos);
                    }
                }
                seeds.sort_by_key(|p| {
                    let dx = (p.0 - here.0) as i64;
                    let dz = (p.2 - here.2) as i64;
                    dx * dx + dz * dz
                });
                queue.extend(seeds);
            }
        }

        while let Some(pos) = queue.pop_front() {
            let Some(i) = self.index(pos) else { continue };
            let (sources, directions) = (self.sources[i], self.directions[i]);
            self.reached.set(i);
            self.list.push(i as u32);
            let vis = vis_at(pos);
            for face in Direction::ALL {
                if directions & (1 << face.opposite().index()) != 0 {
                    continue;
                }
                if sources != 0 {
                    let connected = Direction::ALL.iter().any(|src| {
                        sources & (1 << src.index()) != 0
                            && vis.visible_between(src.opposite(), face)
                    });
                    if !connected {
                        continue;
                    }
                }
                let next = step(pos, face);
                let Some(j) = self.index(next) else { continue };
                if self.seen.get(j) {
                    self.sources[j] |= 1 << face.index();
                    continue;
                }
                self.seen.set(j);
                self.sources[j] = 1 << face.index();
                self.directions[j] = directions | (1 << face.index());
                queue.push_back(next);
            }
        }
    }

    #[cfg(test)]
    fn visible_sections(&self) -> impl Iterator<Item = (i32, i32, i32)> + '_ {
        self.list.iter().map(|&i| self.window.pos(i as usize))
    }
}

#[derive(Default)]
struct VisSnapshot {
    window: Window,
    cells: Vec<VisibilitySet>,
    slots: Vec<[u32; 2]>,
    next_slot: u32,
}

const NO_SLOT: u32 = u32::MAX;

impl VisSnapshot {
    fn reload<I>(
        &mut self,
        sections: I,
        next_slot: u32,
        here: (i32, i32, i32),
        radius: i32,
        y_lo: i32,
        y_hi: i32,
    ) where
        I: Iterator<Item = ((i32, i32, i32), SectionSlot)>,
    {
        self.window = Window::new(here, radius, y_lo, y_hi);
        self.next_slot = next_slot;
        let cells = self.window.cells();
        self.cells.clear();
        self.cells.resize(cells, VisibilitySet::all());
        self.slots.clear();
        self.slots.resize(cells, [NO_SLOT; 2]);
        for (pos, section) in sections {
            if let Some(i) = self.window.index(pos) {
                self.cells[i] = section.vis;
                self.slots[i] = [
                    section.slots[LAYER_OPAQUE].unwrap_or(NO_SLOT),
                    section.slots[LAYER_WATER].unwrap_or(NO_SLOT),
                ];
            }
        }
    }

    fn at(&self, pos: (i32, i32, i32)) -> VisibilitySet {
        match self.window.index(pos) {
            Some(i) => self.cells[i],
            None => VisibilitySet::all(),
        }
    }

    fn visibility_bits(&self, grid: &Grid) -> Arc<[u32]> {
        debug_assert!(
            self.window == grid.window,
            "snapshot and grid walk different windows"
        );
        let next_slot = self.next_slot as usize;
        let mut bits = vec![0u32; next_slot.div_ceil(32).max(1)];
        for &i in &grid.list {
            for slot in self.slots[i as usize] {
                if slot != NO_SLOT {
                    bits[slot as usize / 32] |= 1 << (slot % 32);
                }
            }
        }
        if next_slot % 32 != 0 {
            bits[next_slot / 32] |= u32::MAX << (next_slot % 32);
        }
        Arc::from(bits)
    }
}

struct FillResult {
    grid: Grid,
    snapshot: VisSnapshot,
    bits: Arc<[u32]>,
    assigned_mark: u64,
    section: (i32, i32, i32),
    generation: u64,
    smart_cull: bool,
}

#[cfg(not(target_arch = "wasm32"))]
type FillTask = bevy::tasks::Task<FillResult>;
#[cfg(target_arch = "wasm32")]
type FillTask = FillResult;

struct FillJob {
    grid: Grid,
    snapshot: VisSnapshot,
    here: (i32, i32, i32),
    radius: i32,
    y_lo: i32,
    y_hi: i32,
    assigned_mark: u64,
    generation: u64,
    smart_cull: bool,
}

fn run_fill(job: FillJob) -> FillResult {
    let FillJob {
        mut grid,
        snapshot,
        here,
        radius,
        y_lo,
        y_hi,
        assigned_mark,
        generation,
        smart_cull,
    } = job;
    if smart_cull {
        grid.fill(here, radius, y_lo, y_hi, |pos| snapshot.at(pos));
    } else {
        grid.fill(here, radius, y_lo, y_hi, |_| VisibilitySet::all());
    }
    let bits = snapshot.visibility_bits(&grid);
    FillResult {
        grid,
        snapshot,
        bits,
        assigned_mark,
        section: here,
        generation,
        smart_cull,
    }
}

fn spawn_fill(job: FillJob) -> FillTask {
    #[cfg(not(target_arch = "wasm32"))]
    {
        bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { run_fill(job) })
    }
    #[cfg(target_arch = "wasm32")]
    {
        run_fill(job)
    }
}

fn install(
    state: &mut OcclusionState,
    result: FillResult,
    index: &ChunkIndex,
    here: (i32, i32, i32),
    smart_cull: bool,
    now: Instant,
) -> Option<Arc<[u32]>> {
    state.snapshot = result.snapshot;
    if result.section != here || result.smart_cull != smart_cull {
        state.spare = result.grid;
        return None;
    }
    state.spare = std::mem::replace(&mut state.grid, result.grid);
    state.section = Some(result.section);
    state.generation = result.generation;
    state.smart_cull = result.smart_cull;
    state.filled_at = Some(now);

    let mut bits = result.bits;
    match index.assigned_since(result.assigned_mark) {
        Some([]) => {}
        Some(slots) => {
            let force = |words: &mut [u32]| {
                for &slot in slots {
                    if let Some(word) = words.get_mut(slot as usize / 32) {
                        *word |= 1 << (slot % 32);
                    }
                }
            };
            match Arc::get_mut(&mut bits) {
                Some(words) => force(words),
                None => {
                    let mut words = bits.to_vec();
                    force(&mut words);
                    bits = Arc::from(words);
                }
            }
        }
        None => bits = Arc::from(vec![u32::MAX; bits.len()]),
    }
    Some(bits)
}

fn wants_smart_cull(
    eye: bevy::math::DVec3,
    free: bool,
    gamemode: crate::session::Gamemode,
) -> bool {
    let noclip = free || gamemode == crate::session::Gamemode::Spectator;
    !(noclip && crate::util::block_model::solid_at(eye))
}

fn poll_fill(task: &mut Option<FillTask>) -> Option<FillResult> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let pending = task.as_mut()?;
        let done = bevy::tasks::block_on(bevy::tasks::futures_lite::future::poll_once(pending));
        if done.is_some() {
            *task = None;
        }
        done
    }
    #[cfg(target_arch = "wasm32")]
    {
        task.take()
    }
}

fn section_of(y: f64) -> i32 {
    (y / 16.0).floor() as i32 * 16
}

fn step(pos: (i32, i32, i32), face: Direction) -> (i32, i32, i32) {
    let (x, y, z) = pos;
    match face {
        Direction::Down => (x, y - 16, z),
        Direction::Up => (x, y + 16, z),
        Direction::North => (x, y, z - 1),
        Direction::South => (x, y, z + 1),
        Direction::West => (x - 1, y, z),
        Direction::East => (x + 1, y, z),
    }
}

fn disabled() -> bool {
    static OFF: OnceLock<bool> = OnceLock::new();
    *OFF.get_or_init(|| crate::platform::env::flag("MC_NO_OCCLUSION"))
}

pub fn update_occlusion(
    mut state: ResMut<OcclusionState>,
    index: Res<ChunkIndex>,
    gui: Res<crate::gui::GuiState>,
    camera: Query<&Transform, With<WorldCamera>>,
    origin: Res<crate::renderer::RenderOrigin>,
    camera_view: Res<crate::renderer::input::CameraView>,
    view: Res<crate::renderer::frame_view::FrameView>,
    ops: Res<TerrainOps>,
    mut hiding_everything: Local<bool>,
    mut disabled_pushed: Local<bool>,
) {
    crate::prof_span!("render:update_occlusion");
    #[cfg(feature = "budget")]
    let _t = crate::diag::budget::timed(crate::diag::budget::Slot::Occlusion);
    if disabled() {
        if !*disabled_pushed && index.next_slot() > 0 {
            let words = (index.next_slot() as usize).div_ceil(32).max(1);
            ops.push(TerrainOp::Visibility(Arc::from(vec![u32::MAX; words])));
            *disabled_pushed = true;
        }
        return;
    }
    let Ok(transform) = camera.single() else {
        return;
    };

    let eye = origin.to_world(transform.translation);
    let here = (
        (eye.x / 16.0).floor() as i32,
        section_of(eye.y),
        (eye.z / 16.0).floor() as i32,
    );
    let smart_cull = wants_smart_cull(eye, camera_view.free(), view.gamemode);

    let now = Instant::now();

    let mut installed = None;
    if let Some(result) = poll_fill(&mut state.task) {
        installed = install(&mut state, result, &index, here, smart_cull, now);
    }

    let terrain_changed = state.generation != index.generation();
    let terrain_due = state
        .filled_at
        .is_none_or(|at| now.duration_since(at) >= TERRAIN_REFILL_INTERVAL);

    let moved = state.section != Some(here) || state.smart_cull != smart_cull;
    if state.task.is_none() && (moved || (terrain_changed && terrain_due)) {
        let radius = gui.options.render_distance as i32 + 1;
        let (y_lo, y_hi) = index.y_range();
        let generation = index.generation();
        let grid = std::mem::take(&mut state.spare);
        let mut snapshot = std::mem::take(&mut state.snapshot);
        snapshot.reload(
            index.sections(),
            index.next_slot(),
            here,
            radius,
            y_lo,
            y_hi,
        );
        let assigned_mark = index.assigned_mark();
        state.fills += 1;
        state.task = Some(spawn_fill(FillJob {
            grid,
            snapshot,
            here,
            radius,
            y_lo,
            y_hi,
            assigned_mark,
            generation,
            smart_cull,
        }));
    }

    #[cfg(target_arch = "wasm32")]
    if let Some(result) = poll_fill(&mut state.task) {
        if let Some(bits) = install(&mut state, result, &index, here, smart_cull, now) {
            installed = Some(bits);
        }
    }

    let Some(bits) = installed else {
        return;
    };
    ops.push(TerrainOp::Visibility(bits));
    let reached_sections = state.grid.list.len();

    crate::log_debug!(
        "render",
        "occlusion: {} indexed, {reached_sections} reached, camera {:?}",
        index.len(),
        here
    );

    let indexed = index.len();
    let anomalous = indexed >= 16 && reached_sections * 4 < indexed;
    if anomalous != *hiding_everything {
        *hiding_everything = anomalous;
        if anomalous {
            crate::log_warn!(
                "render",
                "occlusion is hiding {} of {indexed} loaded sections from section {here:?}; the \
                 flood fill reached {reached_sections} sections. If the terrain is visibly \
                 disappearing rather than being correctly culled behind rock, MC_NO_OCCLUSION=1 \
                 draws every loaded section and says whether this module is the cause.",
                indexed - reached_sections,
            );
        } else {
            crate::log_info!(
                "render",
                "occlusion is back to normal: {reached_sections} of {indexed} sections visible",
            );
        }
    }

    #[cfg(feature = "budget")]
    crate::diag::budget::note_visible_columns(reached_sections);
}

pub struct OcclusionPlugin;

impl Plugin for OcclusionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OcclusionState>()
            .add_systems(PostUpdate, update_occlusion);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::time::Instant;

    fn surface_world(ground: i32) -> impl Fn((i32, i32, i32)) -> VisibilitySet {
        move |pos: (i32, i32, i32)| {
            if pos.1 < ground {
                VisibilitySet::none()
            } else {
                VisibilitySet::all()
            }
        }
    }

    fn time_fill<F>(here: (i32, i32, i32), world: &F, runs: u32) -> (usize, f64)
    where
        F: Fn((i32, i32, i32)) -> VisibilitySet,
    {
        let (radius, y_lo, y_hi) = (33, -64, 320);
        let mut grid = Grid::default();
        grid.fill(here, radius, y_lo, y_hi, world);
        let start = Instant::now();
        for _ in 0..runs {
            grid.fill(here, radius, y_lo, y_hi, world);
        }
        (
            grid.list.len(),
            start.elapsed().as_secs_f64() * 1000.0 / runs as f64,
        )
    }

    #[test]
    fn fill_cost_at_render_distance_32() {
        let world = surface_world(64);
        let (surface, surface_ms) = time_fill((0, 80, 0), &world, 20);
        println!("surface:     {surface} reached, {surface_ms:.2} ms per fill");

        let (buried, buried_ms) = time_fill((0, 0, 0), &world, 20);
        println!("underground: {buried} reached, {buried_ms:.2} ms per fill");

        let open = |_: (i32, i32, i32)| VisibilitySet::all();
        let (air, air_ms) = time_fill((0, 80, 0), &open, 20);
        println!("open air:    {air} reached, {air_ms:.2} ms per fill");

        assert!(
            buried < surface,
            "a camera buried in solid rock reached {buried} sections, no fewer than \
             the {surface} reached in open air: the visibility sets are not \
             stopping the fill"
        );
    }

    #[test]
    fn reached_and_grid_agree() {
        let world = surface_world(64);
        let mut grid = Grid::default();
        grid.fill((0, 80, 0), 4, -64, 320, &world);
        for (&i, pos) in grid.list.iter().zip(grid.visible_sections()) {
            assert_eq!(
                grid.index(pos),
                Some(i as usize),
                "{pos:?} reached but outside the grid"
            );
            assert!(
                grid.reached.get(i as usize),
                "{pos:?} listed but not marked"
            );
        }
        assert!(!grid.reached.get(grid.index((0, -32, 0)).unwrap()));
    }

    #[test]
    fn task_bits_match_slot_lookup() {
        use std::collections::HashMap;

        let world = surface_world(64);
        let (radius, y_lo, y_hi) = (3, -64, 320);
        let mut sections: HashMap<(i32, i32, i32), SectionSlot> = HashMap::new();
        let mut next_slot = 0u32;
        let mut take = || {
            next_slot += 1;
            Some(next_slot - 1)
        };
        let mut n = 0u32;
        for cx in -radius..=radius {
            for cz in -radius..=radius {
                for sec_y in (y_lo..=y_hi).step_by(16) {
                    let pos = (cx, sec_y, cz);
                    n += 1;
                    let opaque = if n % 5 == 0 { None } else { take() };
                    let water = if n % 3 == 0 && n % 5 != 0 {
                        take()
                    } else {
                        None
                    };
                    sections.insert(
                        pos,
                        SectionSlot {
                            slots: [opaque, water],
                            vis: world(pos),
                            ..SectionSlot::default()
                        },
                    );
                }
            }
        }
        let _ = take();
        assert_ne!(
            next_slot % 32,
            0,
            "pick a shape that leaves a partial last word"
        );

        let here = (0, 80, 0);
        let mut snapshot = VisSnapshot::default();
        snapshot.reload(
            sections.iter().map(|(&p, &s)| (p, s)),
            next_slot,
            here,
            radius,
            y_lo,
            y_hi,
        );
        let result = run_fill(FillJob {
            grid: Grid::default(),
            snapshot,
            here,
            radius,
            y_lo,
            y_hi,
            assigned_mark: 0,
            generation: 0,
            smart_cull: true,
        });

        let mut expected = vec![false; next_slot as usize];
        for pos in result.grid.visible_sections() {
            if let Some(section) = sections.get(&pos) {
                for slot in section.slots.into_iter().flatten() {
                    expected[slot as usize] = true;
                }
            }
        }
        assert!(
            expected.iter().any(|&b| b),
            "the fill reached no slot at all"
        );
        assert!(
            !expected.iter().all(|&b| b),
            "the fill reached every slot, so nothing is tested"
        );

        let bits = &result.bits;
        assert_eq!(bits.len(), (next_slot as usize).div_ceil(32));
        let bit = |slot: usize| bits[slot / 32] & (1 << (slot % 32)) != 0;
        for (slot, &want) in expected.iter().enumerate() {
            assert_eq!(bit(slot), want, "slot {slot}");
        }
        for slot in next_slot as usize..bits.len() * 32 {
            assert!(
                bit(slot),
                "tail slot {slot} past next_slot must read as visible"
            );
        }
    }
}
