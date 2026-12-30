mod fly;
mod plan;
mod rules;
mod sight;
mod spot;

pub use plan::{Cells, Region, SignText};

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use azalea::Client;
use azalea::block::BlockState;
use azalea::entity::inventory::Inventory;
use azalea::entity::{Physics, PlayerAbilities};
use azalea::pathfinder::world::{is_block_state_passable, is_block_state_standable};
use azalea::pathfinder::{PlaceRules, player_pos_to_block_pos};
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::ItemKind;
use azalea_world::World;

use super::auto_mine::shared::{
    EYE, MAX_STALLS, REACH, STALL_TICKS, aim_at, best_tool, breakable, creative_tool, eye_d2, gate,
    held_up, present, progressing, select_tool, solid, state_at, world_name,
};
use super::chat_math::tell;
use super::esp::blocks::id_of;
use super::outline::{Outline, block_box};
use super::pathfinder::{self, QuietGoal, QuietOpts, TRAVEL_IDLE, Travel};
use super::place::stock::{self, Held};
use super::place::{self, Click, Fired, Want};
use super::registry::{Id, builder as setting, options};
use super::sent::{self, Look};
use super::sign_writer::{self, How};
use super::{Edge, Phase, Store, roll_range, store};
use crate::blocks::state_is_air;
use crate::platform::time::Instant;
use crate::session::{CameraAim, SessionState, SharedMutex};
use fly::{Fly, Grid};
use plan::{
    EXPOSED_PHASE, Job, Plan, Scan, Verdict, Wrong, contained, dist2, holds, job, job_item, judge,
    refills, source,
};
use rules::{Rules, Stock, falls};
use sight::{Choice, Sight, angle, covers, least_turn, pick};
use spot::{HALF_DIAG, Spot, SpotSearch, Target, hover_point};

mod breaking;
mod clicks;
mod movement;
mod placing;

use breaking::{break_from_here, break_stage, break_step};
use clicks::{
    Cand, Clicks, Found, Reach, add_support, choose, clicks_at, in_player_box, in_reach,
    listed_throwaway, near_cands,
};
#[cfg(test)]
use clicks::{hangs, lava_safe};
#[cfg(test)]
use movement::ground_below;
use movement::{
    fly_failed, fly_step, fly_toward_unseen, land, nudge_tick, send_route, spot_step,
    step_out_cell, travel_step,
};
#[cfg(test)]
use placing::sensitive_in;
use placing::{
    fast_place, is_bucket, miss, place_stage, place_step, prefer_steady, sensitive, use_step,
};

options! {
    pub enum BuildMode {
        Legit = "Legit",
        Fast = "Fast",
    }
}

options! {
    pub enum BreakMode {
        All = "All mismatches",
        OnlyWhereNeeded = "Only where a block goes",
    }
}

const WRONG_CAP: usize = 1024;

const SCAN_BUDGET: Duration = Duration::from_millis(2);

const SCAN_BATCH: usize = 4096;

const NEAR_RADIUS: i32 = 5;

const CHANGED_CAP: usize = 4096;

const NOTES_CAP: usize = 4096;

const SOLVES_PER_TICK: usize = 6;

const SETTLE_TICKS: i64 = 10;
const SIGN_TIME: Duration = Duration::from_secs(5);

const PLACE_TRIES: u8 = 3;

const STRIKES: u8 = 3;

const STRIKE_AWAY: i64 = 200;

const MISS_TRIES: u8 = 3;

const FIRE_ANGLE: f32 = 2.0;

const YAW_MARGIN: f32 = 5.0;

const HIT_MARGIN: f64 = 0.15;

const CLICK_REACH: f64 = REACH - fly::HOLD_SLACK;

const USE_SPARE: usize = 2;

const LOOP_LIMIT: u8 = 3;

const FAILS_IN_ROW: u32 = 8;

const FAIL_WINDOW: usize = 20;
const FAIL_WINDOW_LIMIT: usize = 15;

const SPARE_SLOTS: [u8; 3] = [6, 7, 8];

const FLY_START_TICKS: i64 = 10;

const FLY_IDLE: i64 = 60;

const LAND_DEPTH: i32 = 32;

const SUPPORT_WAIT: i64 = 2 * SETTLE_TICKS;

const UNSEEN_HOP: f64 = 16.0;

const BREAK_TRIES: u8 = 3;

const GOAL_CELLS: usize = 64;

const GOAL_RANGE: f64 = 3.0;

const LAYER_NEAR: i32 = 2 * spot::SPOT_RADIUS;

const UNSEEN_RANGE: f64 = 32.0;

const UNREACHABLE_TICKS: i64 = 600;

const WAIT_TICKS: i64 = 20;

const TURN_MARGIN: i64 = 20;

const MISSING_SHOWN: usize = 3;

const FLY_COLLIDE_TICKS: u32 = 20;

const NUDGE_TICKS: i64 = 30;

const NUDGE_CLOSE: f64 = 0.02;

const WATCHDOG_TICKS: i64 = 400;

const WATCHDOG_TRIPS: u8 = 3;

const WATCHDOG_MOVE: f64 = 0.5;

const GATE_SAY_TICKS: i64 = 40;

const HOPELESS_NEAR: i32 = 6;

const SOURCE_RADIUS: i32 = 16;
const SOURCE_DEPTH: i32 = 8;

const REFILL_WAIT: i64 = 5 + SETTLE_TICKS;
const SOURCE_GIVE_UP: i64 = 60;

const SOURCE_SEARCH_TICKS: i64 = 100;

const SOURCE_TRIES: u8 = 3;

const OWNER: &str = "builder";

const BREAK_COLOR: u32 = 0x30FF_AA00;
const PLACE_COLOR: u32 = 0x3055_FF55;

static EDGE: Edge = Edge::new(Id::AutoBuild);

static RUN: Mutex<Option<Run>> = Mutex::new(None);

static PLACED_SIGNS: Mutex<Vec<PlacedSign>> = Mutex::new(Vec::new());

struct PlacedSign {
    pos: BlockPos,
    at: Instant,
    text: Option<Arc<SignText>>,
}

static NEXT: Mutex<Option<Arc<Plan>>> = Mutex::new(None);

static ACTIVE: AtomicBool = AtomicBool::new(false);

static PAUSED: AtomicBool = AtomicBool::new(false);

static STATUS: Mutex<Option<Status>> = Mutex::new(None);

static ROUTE: Mutex<Option<(Arc<Plan>, Arc<Stock>)>> = Mutex::new(None);

static CHANGED: Mutex<Changed> = Mutex::new(Changed {
    cells: Vec::new(),
    lost: false,
});

struct Changed {
    cells: Vec<BlockPos>,
    lost: bool,
}

static NOTES: Mutex<Vec<BlockPos>> = Mutex::new(Vec::new());

static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static FLY_KEYS: AtomicU8 = AtomicU8::new(0);

static DRAWN: Mutex<Outline> = Mutex::new(Outline::new(OWNER, true));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Scanning,
    Placing,
    Breaking,
    Walking,
    Paused,
    Waiting,
    Done,
}

#[derive(Clone, Debug)]
pub struct Status {
    pub state: State,
    pub note: String,
    pub placed: u32,
    pub broken: u32,
    pub left: u32,
    pub skipped: u32,
    pub total: u64,
    pub missing: Vec<(ItemKind, u32)>,
    pub target: Option<BlockPos>,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoBuild)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn fly_keys() -> u8 {
    FLY_KEYS.load(Relaxed)
}

pub fn start(regions: Vec<Region>, signs: HashMap<BlockPos, SignText>) -> Result<(), String> {
    if let Some(why) = super::incompatible_reason(Id::AutoBuild, &super::CAMERA_HOLDERS) {
        return Err(why);
    }
    let plan = Arc::new(Plan::new(regions)?.with_signs(signs));
    *STATUS.lock().unwrap_or_else(PoisonError::into_inner) = Some(Status {
        state: State::Scanning,
        note: String::new(),
        placed: 0,
        broken: 0,
        left: 0,
        skipped: 0,
        total: plan.total(),
        missing: Vec::new(),
        target: None,
    });
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(plan);
    PAUSED.store(false, Relaxed);
    store().set_enabled(Id::AutoBuild, true);
    Ok(())
}

pub fn pause(on: bool) {
    PAUSED.store(on, Relaxed);
    if on
        && let Some(st) = STATUS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        && st.state != State::Done
    {
        st.state = State::Paused;
        st.note = "Paused".to_string();
    }
}

pub fn stop() {
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = None;
    PAUSED.store(false, Relaxed);
    mark_stopped();
    store().set_enabled(Id::AutoBuild, false);
}

pub fn status() -> Option<Status> {
    STATUS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

pub fn answer_sign(session: &mut SessionState, pos: BlockPos) -> bool {
    let placed = {
        let mut placed = PLACED_SIGNS.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(i) = placed
            .iter()
            .position(|p| p.pos == pos && p.at.elapsed() < SIGN_TIME)
        else {
            return false;
        };
        placed.swap_remove(i)
    };
    sign_writer::forget(pos);
    let Some(text) = placed.text else {
        return true;
    };
    let how = How {
        delay: Duration::ZERO,
        aimed: store().choice(setting::MODE) == BuildMode::Legit,
    };
    match (text.front.clone(), text.back.clone()) {
        (Some(front), back) => sign_writer::write(session, pos, true, front, back, how),
        (None, Some(back)) => sign_writer::write(session, pos, false, back, None, how),
        (None, None) => {}
    }
    true
}

pub fn route_want(cell: BlockPos) -> Option<BlockState> {
    if !ACTIVE.load(Relaxed) {
        return None;
    }
    let (plan, stock) = ROUTE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()?;
    let want = plan.want(cell)?;
    rules::route_block(want, &stock).then_some(want)
}

pub fn note_route_place(cell: BlockPos) {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    let mut notes = NOTES.lock().unwrap_or_else(PoisonError::into_inner);
    if notes.len() < NOTES_CAP {
        notes.push(cell);
    }
}

pub fn block_changed(x: i32, y: i32, z: i32) {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    let mut changed = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    if changed.cells.len() < CHANGED_CAP {
        changed.cells.push(BlockPos::new(x, y, z));
    } else {
        changed.lost = true;
    }
}

pub fn reset() {
    *RUN.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *NEXT.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *STATUS.lock().unwrap_or_else(PoisonError::into_inner) = None;
    *ROUTE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    ACTIVE.store(false, Relaxed);
    PAUSED.store(false, Relaxed);
    LOOK_OUT.store(false, Relaxed);
    FLY_KEYS.store(0, Relaxed);
    take_changed();
    NOTES.lock().unwrap_or_else(PoisonError::into_inner).clear();
    PLACED_SIGNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
    draw(None);
}

#[derive(Clone, Copy, Debug, Default)]
struct Marks {
    strikes: u8,
    places: u8,
    breaks: u8,
    away_until: i64,
    routed: bool,
    no_fly_until: i64,
    no_walk_until: i64,
}

#[derive(Clone, Copy, Debug)]
struct Support {
    state: BlockState,
    cell: BlockPos,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Idle {
    Trying,
    Away(u32),
    Settling,
    Checking,
    NoWay(u32, Why),
    NoWater(u32),
    Refilling(BlockPos),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Why {
    NoItem,
    NoSupport,
    NoSpot,
    LookUp,
    LookDown,
    NoClick,
    Refused,
    NoRoute,
    Lava,
    NeedsPower,
    NotBreaking,
    Stuck,
}

impl Why {
    fn label(self) -> &'static str {
        self.key().english()
    }

    fn key(self) -> crate::lang::Key {
        use crate::lang::Key;
        match self {
            Why::NoItem => const { Key::of("builder.why.no_item") },
            Why::NoSupport => const { Key::of("builder.why.no_support") },
            Why::NoSpot => const { Key::of("builder.why.no_spot") },
            Why::LookUp => const { Key::of("builder.why.look_up") },
            Why::LookDown => const { Key::of("builder.why.look_down") },
            Why::NoClick => const { Key::of("builder.why.no_click") },
            Why::Refused => const { Key::of("builder.why.refused") },
            Why::NoRoute => const { Key::of("builder.why.no_route") },
            Why::Lava => const { Key::of("builder.why.lava") },
            Why::NeedsPower => const { Key::of("builder.why.needs_power") },
            Why::NotBreaking => const { Key::of("builder.why.not_breaking") },
            Why::Stuck => const { Key::of("builder.why.stuck") },
        }
    }
}

fn render(key: crate::lang::Key, args: &[String], english: bool) -> String {
    crate::util::placeholders::substitute(if english { key.english() } else { key.get() }, args)
}

fn click_why(want: BlockState, item: Option<ItemKind>) -> Why {
    use azalea::block::BlockTrait;
    let id = want.as_block_kind().to_str();
    if id.contains("iron") && Box::<dyn BlockTrait>::from(want).get_property("open") == Some("true")
    {
        return Why::NeedsPower;
    }
    match item.and_then(|i| place::vertical_need(&ItemStack::new(i, 1), want)) {
        Some(true) => Why::LookUp,
        Some(false) => Why::LookDown,
        None => Why::NoClick,
    }
}

fn spot_why(want: BlockState, item: Option<ItemKind>) -> Why {
    match click_why(want, item) {
        Why::NoClick => Why::NoSpot,
        other => other,
    }
}

fn top_why(whys: impl Iterator<Item = Why>) -> Why {
    let mut counts: HashMap<Why, usize> = HashMap::new();
    for w in whys {
        *counts.entry(w).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)))
        .map_or(Why::NoSpot, |(w, _)| w)
}

fn not_built(run: &Run, english: bool) -> String {
    const TO_BREAK: crate::lang::Key = crate::lang::Key::of("builder.not_built.to_break");
    let cells: Vec<(String, Why, BlockPos)> = run
        .wrong
        .skipped_iter()
        .chain(run.wrong.iter())
        .filter_map(|p| {
            let want = run.plan.want(p)?;
            let name = if crate::blocks::state_is_air(want) {
                render(TO_BREAK, &[], english)
            } else {
                block_name(want)
            };
            Some((name, run.why.get(&p).copied().unwrap_or(Why::NoClick), p))
        })
        .collect();
    not_built_line(&cells, english)
}

const NOT_BUILT_GROUPS: usize = 6;
const NOT_BUILT_AT: usize = 3;

fn not_built_line(cells: &[(String, Why, BlockPos)], english: bool) -> String {
    use crate::lang::Key;
    let mut groups: Vec<((String, Why), Vec<BlockPos>)> = Vec::new();
    for (name, why, at) in cells {
        match groups.iter_mut().find(|((n, w), _)| n == name && w == why) {
            Some((_, list)) => list.push(*at),
            None => groups.push(((name.clone(), *why), vec![*at])),
        }
    }
    if groups.is_empty() {
        return String::new();
    }
    groups.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
    let more = groups.len().saturating_sub(NOT_BUILT_GROUPS);
    let parts: Vec<String> = groups
        .iter()
        .take(NOT_BUILT_GROUPS)
        .map(|((name, why), at)| {
            let mut list = at.clone();
            list.sort_by_key(|p| (p.y, p.x, p.z));
            let shown: Vec<String> = list
                .iter()
                .take(NOT_BUILT_AT)
                .map(|p| format!("{} {} {}", p.x, p.y, p.z))
                .collect();
            let etc = if list.len() > NOT_BUILT_AT {
                ", ..."
            } else {
                ""
            };
            let args = [
                list.len().to_string(),
                name.clone(),
                render(why.key(), &[], english),
                shown.join(", ") + etc,
            ];
            render(const { Key::of("builder.not_built.group") }, &args, english)
        })
        .collect();
    if more > 0 {
        render(
            const { Key::of("builder.not_built.more") },
            &[parts.join("; "), more.to_string()],
            english,
        )
    } else {
        render(
            const { Key::of("builder.not_built") },
            &[parts.join("; ")],
            english,
        )
    }
}

#[derive(Default)]
struct Refill {
    source: Option<BlockPos>,
    announced: HashSet<BlockPos>,
    bad: HashSet<BlockPos>,
    tries: u8,
    gone_since: Option<i64>,
    filled_at: i64,
    searched_at: Option<i64>,
    filling: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RefillNext {
    Pour,
    Fill,
    Missing,
}

fn refill_next(water: u32, empty: u32, filling: bool) -> RefillNext {
    if filling && empty > 0 {
        RefillNext::Fill
    } else if water > 0 {
        RefillNext::Pour
    } else if empty > 0 {
        RefillNext::Fill
    } else {
        RefillNext::Missing
    }
}

#[derive(Clone, Copy)]
struct Watchdog {
    since: i64,
    pos: [f64; 3],
    trips: u8,
}

#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
struct Shot {
    face: azalea_core::direction::Direction,
    at: [f64; 3],
    look: Look,
    sent: Look,
    pos: [f64; 3],
}

impl Shot {
    fn of(click: &Click, sent: Look, pos: [f64; 3]) -> Shot {
        Shot {
            face: click.hit.direction,
            at: sight::point(click),
            look: click.look,
            sent,
            pos,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expect {
    Block(BlockState),
    Exact(BlockState),
    Drained,
    Gone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trip {
    InRow(u32),
    Ratio { ok: usize },
}

#[derive(Default)]
struct Fails {
    in_row: u32,
    recent: VecDeque<bool>,
    last: Option<BlockPos>,
}

impl Fails {
    fn note(&mut self, ok: bool, cell: BlockPos) -> Option<Trip> {
        if self.recent.len() == FAIL_WINDOW {
            self.recent.pop_front();
        }
        self.recent.push_back(ok);
        if ok {
            self.in_row = 0;
            return None;
        }
        self.in_row += 1;
        self.last = Some(cell);
        if self.in_row >= FAILS_IN_ROW {
            return Some(Trip::InRow(self.in_row));
        }
        let failed = self.recent.iter().filter(|o| !**o).count();
        (self.recent.len() == FAIL_WINDOW && failed >= FAIL_WINDOW_LIMIT).then_some(Trip::Ratio {
            ok: FAIL_WINDOW - failed,
        })
    }

    fn clear(&mut self) {
        *self = Fails::default();
    }
}

#[derive(Default)]
struct Spares {
    items: [Option<ItemKind>; SPARE_SLOTS.len()],
    next: usize,
}

impl Spares {
    fn pick(&mut self, item: ItemKind, selected: u8) -> u8 {
        if let Some(i) = self.items.iter().position(|k| *k == Some(item)) {
            return SPARE_SLOTS[i];
        }
        for _ in 0..SPARE_SLOTS.len() {
            let i = self.next;
            self.next = (self.next + 1) % SPARE_SLOTS.len();
            if SPARE_SLOTS[i] != selected {
                self.items[i] = Some(item);
                return SPARE_SLOTS[i];
            }
        }
        SPARE_SLOTS[0]
    }
}

struct Run {
    plan: Arc<Plan>,
    world: Option<azalea_world::WorldName>,
    stage: Stage,
    wrong: Wrong,
    scan: Scan,
    mode: BreakMode,
    marks: HashMap<BlockPos, Marks>,
    batch: Vec<BlockPos>,
    settling: Vec<(BlockPos, Expect, i64)>,
    shots: HashMap<BlockPos, Shot>,
    fails: Fails,
    spares: Spares,
    fly: Fly,
    click: Option<Click>,
    #[allow(dead_code)]
    click_eye: Option<[f64; 3]>,
    scaffold: HashSet<BlockPos>,
    finishing: bool,
    scrap: HashSet<BlockPos>,
    breakable: HashMap<u32, bool>,
    missing: Vec<(ItemKind, u32)>,
    fast_at: i64,
    sight: Sight,
    own: HashMap<BlockPos, i64>,
    spot: Option<SpotSearch>,
    expect: Option<BlockPos>,
    idle: Idle,
    unsupported: HashSet<BlockPos>,
    supports: HashMap<BlockPos, Support>,
    support_failed: HashSet<BlockPos>,
    loops: HashMap<(BlockPos, BlockPos), u8>,
    retried: bool,
    not_aimed: u32,
    declined: u32,
    placed: u32,
    broken: u32,
    stalls: u32,
    hold: Option<String>,
    hopeless: HashSet<BlockPos>,
    spot_settings: (bool, bool),
    refill: Refill,
    watchdog: Watchdog,
    gated_since: Option<(i64, bool)>,
    why: HashMap<BlockPos, Why>,
    nudge: Option<Nudge>,
    stepped_out: Option<(BlockPos, i64)>,
    fly_collided: u32,
    fly_watch: Option<([f64; 3], fly::Watch)>,
    watchdog_target: Option<BlockPos>,
    last_spot: Option<(BlockPos, BlockPos)>,
    bad_spots: HashSet<(BlockPos, BlockPos)>,
    holes: HashMap<BlockPos, Hole>,
    no_hole: HashSet<BlockPos>,
    vertical: HashMap<BlockState, Option<bool>>,
    left_holes: Vec<BlockPos>,
}

#[derive(Clone, Copy, Debug)]
struct Hole {
    target: BlockPos,
    kind: plan::HoleKind,
    original: Option<BlockState>,
    dug: bool,
}

#[derive(Clone, Copy, Debug)]
struct Nudge {
    cell: BlockPos,
    stand: BlockPos,
    feet: [f64; 2],
    sneak: bool,
    started: Option<i64>,
    there: bool,
}

#[derive(Clone, Copy)]
enum Stage {
    Choose,
    Spot,
    Break {
        pos: BlockPos,
        aim: [f64; 3],
        arm_at: i64,
        stall_at: i64,
        turn: f32,
        tool: Option<u8>,
    },
    Place {
        cell: BlockPos,
        want: BlockState,
        item: ItemKind,
        aim: [f64; 3],
        look: Look,
        turn: f32,
        arm_at: i64,
        give_up_at: i64,
        misses: u8,
        air: bool,
        fragile: bool,
    },
    Travel {
        idle_at: i64,
        at: BlockPos,
    },
    Fly {
        watch: fly::Watch,
    },
    Use {
        cell: BlockPos,
        want: BlockState,
        aim: [f64; 3],
        turn: f32,
        wait_until: i64,
        give_up_at: i64,
        clicks: u8,
        budget: u8,
    },
    Waiting {
        recheck_at: i64,
    },
}

impl Run {
    fn new(plan: Arc<Plan>, world: Option<azalea_world::WorldName>, mode: BreakMode) -> Run {
        Run {
            plan,
            world,
            stage: Stage::Choose,
            wrong: Wrong::new(WRONG_CAP),
            scan: Scan::new(crate::client::worldsync::chunk_generation()),
            mode,
            marks: HashMap::new(),
            batch: Vec::new(),
            settling: Vec::new(),
            shots: HashMap::new(),
            fails: Fails::default(),
            spares: Spares::default(),
            fly: Fly::default(),
            click: None,
            click_eye: None,
            scaffold: HashSet::new(),
            finishing: false,
            scrap: HashSet::new(),
            breakable: HashMap::new(),
            missing: Vec::new(),
            fast_at: i64::MIN,
            sight: Sight::new(BlockPos::new(0, i32::MIN, 0)),
            own: HashMap::new(),
            spot: None,
            expect: None,
            idle: Idle::Checking,
            unsupported: HashSet::new(),
            supports: HashMap::new(),
            support_failed: HashSet::new(),
            loops: HashMap::new(),
            retried: false,
            not_aimed: 0,
            declined: 0,
            placed: 0,
            broken: 0,
            stalls: 0,
            hold: None,
            hopeless: HashSet::new(),
            spot_settings: (false, false),
            refill: Refill::default(),
            watchdog: Watchdog {
                since: i64::MIN,
                pos: [f64::NAN; 3],
                trips: 0,
            },
            gated_since: None,
            why: HashMap::new(),
            nudge: None,
            stepped_out: None,
            fly_collided: 0,
            fly_watch: None,
            watchdog_target: None,
            last_spot: None,
            bad_spots: HashSet::new(),
            holes: HashMap::new(),
            no_hole: HashSet::new(),
            vertical: HashMap::new(),
            left_holes: Vec::new(),
        }
    }

    fn strike_why(&mut self, pos: BlockPos, now: i64, why: Why) {
        self.why.insert(pos, why);
        self.strike(pos, now);
    }

    fn skip_why(&mut self, pos: BlockPos, why: Why) {
        self.why.insert(pos, why);
        self.skip(pos);
    }

    fn worked(&mut self, now: i64) {
        self.watchdog.since = now;
        self.watchdog.trips = 0;
    }

    fn marks(&mut self, pos: BlockPos) -> &mut Marks {
        self.marks.entry(pos).or_default()
    }

    fn away(&self, pos: BlockPos, now: i64) -> bool {
        self.marks.get(&pos).is_some_and(|m| m.away_until > now)
    }

    fn skip(&mut self, pos: BlockPos) {
        self.wrong.skip(pos);
        self.scrap.remove(&pos);
    }

    fn strike(&mut self, pos: BlockPos, now: i64) {
        let m = self.marks(pos);
        m.strikes += 1;
        m.away_until = now + STRIKE_AWAY;
        m.routed = false;
        let strikes = m.strikes;
        if strikes >= STRIKES {
            self.skip(pos);
        }
    }

    fn placed_own(
        &mut self,
        cell: BlockPos,
        want: BlockState,
        eye: [f64; 3],
        now: i64,
        shot: Option<Shot>,
    ) {
        self.placed_as(cell, Expect::Block(want), eye, now, shot);
    }

    fn placed_as(
        &mut self,
        cell: BlockPos,
        expect: Expect,
        eye: [f64; 3],
        now: i64,
        shot: Option<Shot>,
    ) {
        self.worked(now);
        self.hopeless.remove(&cell);
        self.placed += 1;
        self.marks(cell).places += 1;
        if let Expect::Block(want) = expect
            && crate::session::SignEditKind::from_block(crate::blocks::block_name(want)).is_some()
        {
            let text = self
                .plan
                .sign_text(cell)
                .filter(|_| store().flag(setting::SIGNS));
            let mut placed = PLACED_SIGNS.lock().unwrap_or_else(PoisonError::into_inner);
            placed.retain(|p| p.pos != cell && p.at.elapsed() < SIGN_TIME);
            placed.push(PlacedSign {
                pos: cell,
                at: Instant::now(),
                text,
            });
        }
        self.settling.push((cell, expect, now + SETTLE_TICKS));
        self.loops.clear();
        if let Some(shot) = shot {
            self.shots.insert(cell, shot);
        }
        self.own.insert(cell, now + SETTLE_TICKS);
        self.sight.placed(cell, eye);
    }

    fn hold(&mut self, why: &str) {
        self.hold = Some(why.to_string());
        PAUSED.store(true, Relaxed);
    }
}

impl Stage {
    fn walking(&self) -> bool {
        matches!(self, Stage::Travel { .. })
    }
}

#[derive(Clone, Copy)]
struct Creative {
    on: bool,
    fly: bool,
    flying: bool,
    speed: f64,
}

struct Here {
    pos: [f64; 3],
    feet: BlockPos,
    eye: [f64; 3],
    now: i64,
    look: Look,
    held: Option<ItemKind>,
    slot: u8,
    vel: [f64; 3],
    #[allow(dead_code)]
    collided: bool,
    creative: Creative,
    air: bool,
}

struct Ended {
    chat: String,
    note: String,
}

#[derive(Default)]
struct Out {
    look: Option<CameraAim>,
    attack: bool,
    target: Option<(BlockPos, u32)>,
    done: Option<Ended>,
    lines: Vec<String>,
    keys: u8,
    toggle_fly: bool,
}

pub fn tick(bot: &Client, shared: &SharedMutex, hit: Option<&BlockHitResult>) -> bool {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return false,
        Phase::Stopped => {
            finish(bot, shared, None);
            return false;
        }
        Phase::Started => {
            if super::stop_if_incompatible(shared, Id::AutoBuild, &super::CAMERA_HOLDERS) {
                stop();
                return false;
            }
        }
        Phase::Running => {}
    }
    let next = NEXT.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(plan) = next {
        end_run(bot);
        let world = world_name(bot);
        *RUN.lock().unwrap_or_else(PoisonError::into_inner) =
            Some(Run::new(plan, world, s.choice(setting::BREAK)));
        take_changed();
        NOTES.lock().unwrap_or_else(PoisonError::into_inner).clear();
        ACTIVE.store(true, Relaxed);
    }

    let hand = shared.lock().unwrap().hand_move_keys != 0;
    let gated = gate(shared, s.flag(setting::IN_GUI)).is_none();
    let pos = bot.position().ok();
    let world = world_name(bot);

    let out = {
        let mut guard = RUN.lock().unwrap_or_else(PoisonError::into_inner);
        if guard.is_none() {
            drop(guard);
            s.set_enabled(Id::AutoBuild, false);
            tell(shared, crate::lang::tr!("builder.no_schematic"));
            return false;
        }
        let Some(run) = guard.as_mut() else {
            return false;
        };
        match held(run, pos, &world, gated, hand) {
            Err((note, gate)) => {
                pause_run(bot, run);
                write_status(run, Some(&note), 0);
                let mut out = Out::default();
                gate_line(run, gate, &mut out);
                out
            }
            Ok(pos) => {
                run.gated_since = None;
                step(bot, shared, hit, run, s, pos)
            }
        }
    };
    FLY_KEYS.store(out.keys, Relaxed);
    for line in &out.lines {
        tell(shared, line);
    }
    if out.toggle_fly {
        shared.lock().unwrap().session.fly_toggle = true;
    }
    if let Some(ended) = out.done {
        finish(bot, shared, Some(&ended));
        return false;
    }
    draw(out.target);
    publish(shared, out.look);
    out.attack
}

fn held(
    run: &mut Run,
    pos: Option<azalea_core::position::Vec3>,
    world: &Option<azalea_world::WorldName>,
    gated: bool,
    hand: bool,
) -> Result<[f64; 3], (String, Option<crate::lang::Key>)> {
    use crate::lang::Key;
    let Some(pos) = pos else {
        return Err(("Between worlds".to_string(), None));
    };
    if run.world != *world {
        return Err(("The schematic is in another world".to_string(), None));
    }
    if PAUSED.load(Relaxed) {
        return Err((
            run.hold.clone().unwrap_or_else(|| "Paused".to_string()),
            None,
        ));
    }
    if run.hold.take().is_some() {
        run.stalls = 0;
        run.fails.clear();
        run.watchdog.trips = 0;
    }
    let gate = if gated {
        const { Key::of("builder.gate.screen") }
    } else if hand {
        const { Key::of("builder.gate.walk_keys") }
    } else if pathfinder::user_route() {
        const { Key::of("builder.gate.route") }
    } else {
        return Ok([pos.x, pos.y, pos.z]);
    };
    Err((gate.english().to_string(), Some(gate)))
}

fn gate_line(run: &mut Run, gate: Option<crate::lang::Key>, out: &mut Out) {
    let now = crate::client::tracking::client_ticks();
    run.watchdog.since = now;
    let Some(gate) = gate else {
        run.gated_since = None;
        return;
    };
    let (since, said) = *run.gated_since.get_or_insert((now, false));
    if !said && now - since >= GATE_SAY_TICKS {
        out.lines
            .push(crate::lang::trf!("builder.gate_line", gate.get()));
        run.gated_since = Some((since, true));
    }
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    hit: Option<&BlockHitResult>,
    run: &mut Run,
    s: &Store,
    pos: [f64; 3],
) -> Out {
    let now = crate::client::tracking::client_ticks();
    let feet = player_pos_to_block_pos(azalea_core::position::Vec3::new(pos[0], pos[1], pos[2]));
    let eye_height = bot
        .component::<azalea::entity::dimensions::EntityDimensions>()
        .map_or(EYE, |d| f64::from(d.eye_height));
    let eye = [pos[0], pos[1] + eye_height, pos[2]];
    let look = sent::sent_view(bot).map_or(
        Look {
            yaw: 0.0,
            pitch: 0.0,
        },
        |(_, l)| l,
    );
    let held = bot
        .component::<Inventory>()
        .ok()
        .map(|inv| inv.held_item().kind());
    let slot = bot.selected_hotbar_slot().unwrap_or(0);
    let (vel, collided) = bot.component::<Physics>().map_or(([0.0; 3], false), |p| {
        (
            [p.velocity.x, p.velocity.y, p.velocity.z],
            p.horizontal_collision,
        )
    });
    let stock = Stock::read(bot);
    let creative = creative(bot, run, s, stock.creative);
    let here = Here {
        pos,
        feet,
        eye,
        now,
        look,
        held,
        slot,
        vel,
        collided,
        creative,
        air: s.flag(setting::AIR),
    };
    *ROUTE.lock().unwrap_or_else(PoisonError::into_inner) =
        Some((run.plan.clone(), Arc::new(stock.clone())));
    take_notes(run);
    let mode = s.choice(setting::BREAK);
    let fluids_changed = run.plan.set_fluids(s.flag(setting::FLUIDS));
    let changed = scan_tick(bot, run, feet, mode, fluids_changed);
    let ours: Vec<BlockPos> = changed
        .iter()
        .copied()
        .filter(|p| run.own.contains_key(p))
        .collect();
    forget_hopeless(run, &ours, (here.air, here.creative.fly), fluids_changed);
    run.own.retain(|_, until| *until > now);
    let foreign: Vec<BlockPos> = changed
        .into_iter()
        .filter(|p| !run.own.contains_key(p))
        .collect();
    run.sight.refresh(feet, eye, &foreign, NEAR_RADIUS);

    let mut out = Out::default();
    settle(bot, run, &here, &mut out);
    let stepping = nudge_tick(run, &here, &mut out);
    if out.lines.is_empty() && !stepping {
        for _ in 0..5 {
            if !stage_step(bot, shared, hit, run, s, &here, &stock, mode, &mut out)
                || out.done.is_some()
            {
                break;
            }
        }
    }
    if here.creative.on && here.creative.flying && !matches!(run.stage, Stage::Fly { .. }) {
        out.keys = match run.fly.hold {
            Some(at) => {
                let (at, slack) = match bot.world() {
                    Ok(world) => {
                        let w = world.read();
                        fly::clear_hold(at, |p| {
                            w.get_block_state(p)
                                .is_some_and(|s| !is_block_state_passable(s))
                        })
                    }
                    Err(_) => (at, [fly::HOLD_SLACK; 2]),
                };
                fly::hold_at(
                    here.pos,
                    here.vel,
                    at,
                    here.look.yaw,
                    here.creative.speed,
                    slack,
                    FLY_KEYS.load(Relaxed),
                )
            }
            None => fly::brake(here.vel, here.look.yaw),
        };
    }
    out.target = match run.stage {
        Stage::Break { pos, .. } => Some((pos, BREAK_COLOR)),
        Stage::Place { cell, .. } | Stage::Use { cell, .. } => Some((cell, PLACE_COLOR)),
        _ => None,
    };
    if out.done.is_none() {
        watchdog(bot, run, &here, &mut out);
    }
    write_status(run, None, now);
    out
}

fn forget_hopeless(
    run: &mut Run,
    changed: &[BlockPos],
    settings: (bool, bool),
    fluids_changed: bool,
) {
    if settings != run.spot_settings || fluids_changed {
        run.spot_settings = settings;
        run.hopeless.clear();
        return;
    }
    if changed.is_empty() {
        return;
    }
    let within = |c: &BlockPos, q: &BlockPos, r: i32| {
        (c.x - q.x).abs() <= r && (c.y - q.y).abs() <= r && (c.z - q.z).abs() <= r
    };
    run.hopeless
        .retain(|c| !changed.iter().any(|q| within(c, q, HOPELESS_NEAR)));
    run.bad_spots
        .retain(|(c, s)| !changed.iter().any(|q| within(c, q, 1) || q == s));
}

fn watchdog(bot: &Client, run: &mut Run, here: &Here, out: &mut Out) {
    let moved = (0..3)
        .map(|i| (here.pos[i] - run.watchdog.pos[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    let waiting = matches!(run.stage, Stage::Waiting { .. })
        || run.scan.last.is_none()
        || (matches!(run.stage, Stage::Break { .. }) && out.attack);
    if !(moved <= WATCHDOG_MOVE) || waiting || run.watchdog.since == i64::MIN {
        run.watchdog.pos = here.pos;
        run.watchdog.since = here.now;
        return;
    }
    if here.now - run.watchdog.since < WATCHDOG_TICKS {
        return;
    }
    let target = match run.stage {
        Stage::Break { pos, .. } => Some(pos),
        Stage::Place { cell, .. } | Stage::Use { cell, .. } => Some(cell),
        _ => run
            .spot
            .as_ref()
            .map(SpotSearch::cell)
            .or(run.expect)
            .or(run.batch.first().copied()),
    };
    if let Some(t) = target {
        if matches!(run.stage, Stage::Fly { .. }) {
            run.batch = vec![t];
            fly_failed(run, here);
        }
        run.strike_why(t, here.now, Why::Stuck);
    }
    pause_run(bot, run);
    run.watchdog.since = here.now;
    run.watchdog.pos = here.pos;
    if run.watchdog_target != target {
        run.watchdog.trips = 0;
        run.watchdog_target = target;
    }
    run.watchdog.trips += 1;
    if run.watchdog.trips >= WATCHDOG_TRIPS && target.is_none() {
        use crate::lang::Key;
        let args = [
            (WATCHDOG_TICKS / 20).to_string(),
            WATCHDOG_TRIPS.to_string(),
        ];
        let key = const { Key::of("builder.watchdog") };
        out.lines.push(crate::lang::trf!(
            "builder.stopped",
            render(key, &args, false)
        ));
        run.hold(&render(key, &args, true));
    }
}

#[allow(clippy::too_many_arguments)]
fn stage_step(
    bot: &Client,
    shared: &SharedMutex,
    hit: Option<&BlockHitResult>,
    run: &mut Run,
    s: &Store,
    here: &Here,
    stock: &Stock,
    mode: BreakMode,
    out: &mut Out,
) -> bool {
    match run.stage {
        Stage::Choose => choose(bot, shared, run, s, here, stock, mode, out),
        Stage::Spot => spot_step(bot, run, s, stock, here, out),
        Stage::Break { .. } => break_step(bot, run, hit, here, out),
        Stage::Place { .. } => place_step(bot, shared, run, here, mode, out),
        Stage::Travel { idle_at, at } => travel_step(bot, run, here, idle_at, at),
        Stage::Fly { watch } => fly_step(bot, run, here, watch, out),
        Stage::Use { .. } => use_step(bot, shared, run, here, out),
        Stage::Waiting { recheck_at } => {
            if here.now >= recheck_at {
                run.stage = Stage::Choose;
                true
            } else {
                false
            }
        }
    }
}

fn creative(bot: &Client, run: &mut Run, s: &Store, on: bool) -> Creative {
    let (flying, speed) =
        bot.component::<PlayerAbilities>()
            .map_or((false, fly::DEFAULT_SPEED), |a| {
                let speed = if a.flying_speed > 0.0 {
                    f64::from(a.flying_speed)
                } else {
                    fly::DEFAULT_SPEED
                };
                (a.flying, speed)
            });
    let fly = on && s.flag(setting::FLY) && !run.fly.refused;
    Creative {
        on,
        fly,
        flying,
        speed,
    }
}

fn scan_tick(
    bot: &Client,
    run: &mut Run,
    feet: BlockPos,
    mode: BreakMode,
    fluids_changed: bool,
) -> Vec<BlockPos> {
    let (changed, lost) = take_changed();
    if lost {
        run.sight.reset();
        run.hopeless.clear();
    }
    let Ok(world) = bot.world() else {
        return changed;
    };
    let fresh = run.mode != mode || fluids_changed;
    if fresh {
        run.mode = mode;
        run.wrong.clear();
    }
    let generation = crate::client::worldsync::chunk_generation();
    run.scan
        .restart_if(generation, run.wrong.len(), WRONG_CAP, lost || fresh);
    {
        let w = world.read();
        let at = |p: BlockPos| w.get_block_state(p);
        let mut kept = true;
        for pos in &changed {
            kept &= plan::recheck(&run.plan, &mut run.wrong, *pos, mode, feet, &at);
        }
        let r = NEAR_RADIUS;
        for dy in -r..=r {
            for dz in -r..=r {
                for dx in -r..=r {
                    let pos = BlockPos::new(feet.x + dx, feet.y + dy, feet.z + dz);
                    kept &= plan::recheck(&run.plan, &mut run.wrong, pos, mode, feet, &at);
                }
            }
        }
        if !kept {
            run.scan.overflowed();
        }
    }
    let start = Instant::now();
    while !run.scan.complete() && start.elapsed() < SCAN_BUDGET {
        let w = world.read();
        run.scan
            .batch(&run.plan, &mut run.wrong, feet, mode, SCAN_BATCH, &|p| {
                w.get_block_state(p)
            });
    }
    changed
}

fn take_changed() -> (Vec<BlockPos>, bool) {
    let mut c = CHANGED.lock().unwrap_or_else(PoisonError::into_inner);
    let lost = std::mem::take(&mut c.lost);
    (std::mem::take(&mut c.cells), lost)
}

fn take_notes(run: &mut Run) {
    let notes = std::mem::take(&mut *NOTES.lock().unwrap_or_else(PoisonError::into_inner));
    for cell in notes {
        if run.plan.want(cell).is_none_or(state_is_air) {
            run.scaffold.insert(cell);
        }
    }
}

fn settle(bot: &Client, run: &mut Run, here: &Here, out: &mut Out) {
    let now = here.now;
    let due: Vec<(BlockPos, Expect)> = run
        .settling
        .iter()
        .filter(|(_, _, at)| *at <= now)
        .map(|&(c, e, _)| (c, e))
        .collect();
    run.settling.retain(|(_, _, at)| *at > now);
    for (cell, expect) in due {
        let right = match expect {
            Expect::Block(want) => {
                state_at(bot, cell).is_some_and(|w| place::placement_fits(w, want))
            }
            Expect::Exact(want) => {
                state_at(bot, cell).is_some_and(|w| w == want || place::same_placement(w, want))
            }
            Expect::Drained => state_at(bot, cell).is_some_and(|w| !plan::source(w)),
            Expect::Gone => !present(bot, cell),
        };
        let trip = run.fails.note(right, cell);
        let shot = run.shots.remove(&cell);
        let _ = shot;
        if right {
            continue;
        }
        run.sight.reset();
        if run.marks(cell).places >= PLACE_TRIES {
            run.skip_why(
                cell,
                if expect == Expect::Gone {
                    Why::NotBreaking
                } else {
                    Why::Refused
                },
            );
        }
        if let Some(trip) = trip {
            let (key, args) = trip_parts(trip, cell, here.air);
            let shown = render(key, &args, false);
            out.lines.push(crate::lang::trf!("builder.stopped", shown));
            pause_run(bot, run);
            run.hold(&trip_note(trip, cell, here.air));
            return;
        }
    }
}

fn trip_note(trip: Trip, at: BlockPos, air: bool) -> String {
    let (key, args) = trip_parts(trip, at, air);
    render(key, &args, true)
}

fn trip_parts(trip: Trip, at: BlockPos, air: bool) -> (crate::lang::Key, Vec<String>) {
    use crate::lang::Key;
    let (key, mut args) = match (trip, air) {
        (Trip::InRow(n), false) => (
            const { Key::of("builder.trip.in_row") },
            vec![n.to_string()],
        ),
        (Trip::InRow(n), true) => (
            const { Key::of("builder.trip.in_row.air") },
            vec![n.to_string()],
        ),
        (Trip::Ratio { ok }, false) => (
            const { Key::of("builder.trip.ratio") },
            vec![ok.to_string(), FAIL_WINDOW.to_string()],
        ),
        (Trip::Ratio { ok }, true) => (
            const { Key::of("builder.trip.ratio.air") },
            vec![ok.to_string(), FAIL_WINDOW.to_string()],
        ),
    };
    args.extend([at.x.to_string(), at.y.to_string(), at.z.to_string()]);
    (key, args)
}

fn missing(cands: &[Cand], stock: &Stock) -> Vec<(ItemKind, u32)> {
    let mut need: HashMap<ItemKind, u32> = HashMap::new();
    for c in cands
        .iter()
        .filter(|c| matches!(c.job, Job::Place | Job::Pour | Job::Drain))
    {
        if let Some(item) = job_item(c.job, c.want).filter(|i| !stock.has(*i)) {
            *need.entry(item).or_default() += 1;
        }
    }
    let mut out: Vec<(ItemKind, u32)> = need.into_iter().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_str().cmp(b.0.to_str())));
    out
}

fn missing_note(missing: &[(ItemKind, u32)]) -> String {
    let names: Vec<String> = missing
        .iter()
        .take(MISSING_SHOWN)
        .map(|(item, n)| format!("{n} {}", item.to_str().trim_start_matches("minecraft:")))
        .collect();
    format!("Missing: {}", names.join(", "))
}

fn throwaway_ready(bot: &Client, run: &mut Run, here: &Here) -> bool {
    if !here.creative.on || pathfinder::throwaway(bot).is_some() {
        return true;
    }
    let Some(item) = listed_throwaway() else {
        return true;
    };
    let slot = run.spares.pick(item, here.slot);
    let held = stock::hold(bot, item, slot);
    matches!(held, Held::Ready(_))
}

fn refill(
    bot: &Client,
    run: &mut Run,
    s: &Store,
    stock: &Stock,
    here: &Here,
    cands: &[Cand],
    out: &mut Out,
) -> bool {
    use azalea_registry::builtin::BlockKind;

    let water =
        |c: &&Cand| c.job == Job::Pour && job_item(c.job, c.want) == Some(ItemKind::WaterBucket);
    let pours = cands.iter().filter(water).count() as u32;
    let next = refill_next(
        stock.count(ItemKind::WaterBucket),
        stock.count(ItemKind::Bucket),
        run.refill.filling,
    );
    if here.creative.on || !s.flag(setting::REFILL) || pours == 0 || next != RefillNext::Fill {
        if run.refill.filling {}
        run.refill.filling = false;
        return false;
    }
    let Ok(world) = bot.world() else {
        return false;
    };
    if run.refill.source.is_none() {
        if run
            .refill
            .searched_at
            .is_some_and(|t| here.now - t < SOURCE_SEARCH_TICKS)
        {
            run.idle = Idle::NoWater(pours);
            return false;
        }
        let near = cands.iter().find(water).map_or(here.feet, |c| c.pos);
        let found = {
            let w = world.read();
            find_source(&w, &run.plan, &run.refill.bad, here.feet, near)
        };
        match found {
            Some(p) => {
                run.refill.source = Some(p);
                run.refill.tries = 0;
                run.refill.searched_at = None;
            }
            None => {
                run.refill.searched_at = Some(here.now);
                run.idle = Idle::NoWater(pours);
                return false;
            }
        }
    }
    let Some(src) = run.refill.source else {
        return false;
    };
    if run.refill.announced.insert(src) {
        out.lines.push(crate::lang::trf!(
            "builder.water_source_found",
            src.x,
            src.y,
            src.z
        ));
    }
    if !run.refill.filling {
        run.refill.filling = true;
    }
    run.idle = Idle::Refilling(src);
    let w = world.read();
    let there = w
        .get_block_state(src)
        .is_some_and(|st| st.as_block_kind() == BlockKind::Water && source(st));
    if !there {
        let since = *run.refill.gone_since.get_or_insert(here.now);
        if here.now - since > SOURCE_GIVE_UP {
            run.refill.bad.insert(src);
            run.refill.source = None;
            run.refill.gone_since = None;
        }
        return true;
    }
    run.refill.gone_since = None;
    if here.now - run.refill.filled_at < REFILL_WAIT {
        return true;
    }
    let t = Target {
        cell: src,
        job: Job::Drain,
        want: BlockState::AIR,
        item: Some(ItemKind::Bucket),
        air: false,
    };
    if let Reach::Clicks(clicks, _) = clicks_at(&w, &t, here.eye, true)
        && let Some((click, _)) = least_turn(&clicks, here.look)
    {
        let click = click.clone();
        drop(w);
        run.stage = place_stage(
            s,
            src,
            BlockState::AIR,
            ItemKind::Bucket,
            &click,
            false,
            false,
            here,
        );
        run.click = Some(click);
        run.click_eye = Some(here.eye);
        return true;
    }
    drop(w);
    run.refill.tries += 1;
    if run.refill.tries > SOURCE_TRIES {
        run.refill.bad.insert(src);
        run.refill.source = None;
        return true;
    }
    let over = [
        f64::from(src.x) + 0.5,
        f64::from(src.y) + 1.0,
        f64::from(src.z) + 0.5,
    ];
    run.spot = Some(SpotSearch::new(t, spot::passes(false, true), over));
    run.stage = Stage::Spot;
    true
}

fn find_source(
    w: &World,
    plan: &Plan,
    bad: &HashSet<BlockPos>,
    feet: BlockPos,
    near: BlockPos,
) -> Option<BlockPos> {
    use azalea_registry::builtin::BlockKind;

    let at = |p: BlockPos| w.get_block_state(p);
    let mut best: Option<((bool, bool, i64), BlockPos)> = None;
    for centre in [feet, near] {
        for dy in -SOURCE_DEPTH..=SOURCE_DEPTH {
            for dz in -SOURCE_RADIUS..=SOURCE_RADIUS {
                for dx in -SOURCE_RADIUS..=SOURCE_RADIUS {
                    let p = BlockPos::new(centre.x + dx, centre.y + dy, centre.z + dz);
                    if at(p).is_none_or(|s| s.as_block_kind() != BlockKind::Water)
                        || bad.contains(&p)
                        || !refills(p, &at)
                    {
                        continue;
                    }
                    let own = plan.want(p).is_some();
                    let dry = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(x, z)| {
                        let n = BlockPos::new(p.x + x, p.y + 1, p.z + z);
                        let floor = BlockPos::new(n.x, n.y - 1, n.z);
                        let head = BlockPos::new(n.x, n.y + 1, n.z);
                        at(n).is_some_and(|s| is_block_state_passable(s) && !plan::pure_fluid(s))
                            && at(head).is_some_and(is_block_state_passable)
                            && at(floor).is_some_and(is_block_state_standable)
                    });
                    let key = (own, !dry, dist2(p, feet));
                    if best.is_none_or(|(k, _)| key < k) {
                        best = Some((key, p));
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn delay_ticks(s: &Store) -> i64 {
    super::delay_ticks(s.range(setting::DELAY))
}

fn turn_ticks(degrees: f32, turn: f32) -> i64 {
    (degrees / turn.max(1.0) * 20.0).ceil() as i64 + TURN_MARGIN
}

fn done_line(run: &Run, english: bool) -> String {
    use crate::lang::Key;
    let fluids = run.scan.last.map_or(0, |p| p.fluids);
    let hanging = run.unsupported.len();
    let mut args = vec![
        run.placed.to_string(),
        run.broken.to_string(),
        run.wrong.skipped().to_string(),
    ];
    let key = match (hanging > 0, fluids > 0) {
        (false, false) => const { Key::of("builder.done") },
        (true, false) => {
            args.push(hanging.to_string());
            const { Key::of("builder.done.unsupported") }
        }
        (false, true) => {
            args.push(fluids.to_string());
            const { Key::of("builder.done.fluids") }
        }
        (true, true) => {
            args.extend([hanging.to_string(), fluids.to_string()]);
            const { Key::of("builder.done.unsupported_fluids") }
        }
    };
    let done = render(key, &args, english);
    let not_built = not_built(run, english);
    let done = if not_built.is_empty() {
        done
    } else {
        format!("{done}. {not_built}")
    };
    if run.left_holes.is_empty() {
        return done;
    }
    let at: Vec<String> = run
        .left_holes
        .iter()
        .take(NOT_BUILT_AT)
        .map(|p| format!("{} {} {}", p.x, p.y, p.z))
        .collect();
    let etc = if run.left_holes.len() > NOT_BUILT_AT {
        ", ..."
    } else {
        ""
    };
    format!(
        "{done}. Left {} holes at {}{etc}",
        run.left_holes.len(),
        at.join(", ")
    )
}

fn pause_run(bot: &Client, run: &mut Run) {
    if run.stage.walking() {
        pathfinder::cancel_quiet(bot);
    }
    run.spot = None;
    run.expect = None;
    run.batch.clear();
    run.fly.clear();
    run.click = None;
    run.stage = Stage::Choose;
}

fn hold(bot: &Client, run: &mut Run, here: &Here, item: ItemKind) -> Held {
    let slot = run.spares.pick(item, here.slot);
    let held = stock::hold(bot, item, slot);
    held
}

fn write_status(run: &Run, paused: Option<&str>, now: i64) {
    let refill_note = || {
        run.refill
            .source
            .filter(|_| run.refill.filling)
            .map(|p| format!("Refilling water at {} {} {}", p.x, p.y, p.z))
    };
    let (state, note) = match (paused, run.stage) {
        (Some(why), _) => (State::Paused, why.to_string()),
        (None, Stage::Break { .. }) => (State::Breaking, String::new()),
        (None, Stage::Place { .. }) => (State::Placing, refill_note().unwrap_or_default()),
        (None, Stage::Travel { .. }) => (State::Walking, refill_note().unwrap_or_default()),
        (None, Stage::Spot) => {
            let what = run.spot.as_ref().map_or(String::new(), |s| {
                let t = &s.target;
                let name = match t.job {
                    Job::Drain if run.refill.source == Some(t.cell) => {
                        "the water source".to_string()
                    }
                    _ => block_name(t.want),
                };
                format!(" for {name}")
            });
            (
                State::Walking,
                format!("Looking for a place to stand{what}"),
            )
        }
        (None, Stage::Fly { .. }) => (State::Walking, "Flying".to_string()),
        (None, Stage::Use { .. }) => (State::Placing, "Right clicking".to_string()),
        (None, Stage::Waiting { .. }) => match run.idle {
            Idle::NoWater(n) => (
                State::Waiting,
                format!("Need water buckets or an infinite water source ({n} water)"),
            ),
            _ => (State::Waiting, missing_note(&run.missing)),
        },
        (None, Stage::Choose) if run.scan.last.is_none() => (State::Scanning, String::new()),
        (None, Stage::Choose) if run.fast_at == now => (State::Placing, String::new()),
        (None, Stage::Choose) => idle_status(run.idle),
    };
    let target = match run.stage {
        Stage::Break { pos, .. } => Some(pos),
        Stage::Place { cell, .. } | Stage::Use { cell, .. } => Some(cell),
        _ => None,
    };
    *STATUS.lock().unwrap_or_else(PoisonError::into_inner) = Some(Status {
        state,
        note,
        placed: run.placed,
        broken: run.broken,
        left: run.wrong.len() as u32,
        skipped: run.wrong.skipped() as u32,
        total: run.plan.total(),
        missing: run.missing.clone(),
        target,
    });
}

fn idle_status(idle: Idle) -> (State, String) {
    match idle {
        Idle::Trying => (State::Placing, String::new()),
        Idle::Away(n) => (State::Waiting, format!("No way to reach {n} blocks")),
        Idle::Settling => (
            State::Waiting,
            "Waiting for placements to settle".to_string(),
        ),
        Idle::Checking => (State::Waiting, "Checking the build".to_string()),
        Idle::NoWay(n, why) => (
            State::Waiting,
            format!("No way to place {n} blocks (mostly: {})", why.label()),
        ),
        Idle::NoWater(n) => (
            State::Waiting,
            format!("Need water buckets or an infinite water source ({n} water)"),
        ),
        Idle::Refilling(p) => (
            State::Waiting,
            format!(
                "Refilling water at {} {} {}: waiting for the source",
                p.x, p.y, p.z
            ),
        ),
    }
}

fn block_name(state: BlockState) -> String {
    id_of(state).replace('_', " ")
}

fn mark_stopped() {
    if let Some(st) = STATUS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_mut()
        && st.state != State::Done
    {
        st.state = State::Paused;
        st.note = "Stopped".to_string();
        st.target = None;
    }
}

fn end_run(bot: &Client) -> Option<Run> {
    let run = RUN.lock().unwrap_or_else(PoisonError::into_inner).take();
    ACTIVE.store(false, Relaxed);
    FLY_KEYS.store(0, Relaxed);
    *ROUTE.lock().unwrap_or_else(PoisonError::into_inner) = None;
    if run.as_ref().is_some_and(|r| r.stage.walking()) {
        pathfinder::cancel_quiet(bot);
    }
    run
}

fn finish(bot: &Client, shared: &SharedMutex, done: Option<&Ended>) {
    if let Some(run) = end_run(bot) {
        land(bot, shared, &run);
    }
    PAUSED.store(false, Relaxed);
    draw(None);
    publish(shared, None);
    match done {
        Some(ended) => {
            if let Some(st) = STATUS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_mut()
            {
                st.state = State::Done;
                st.note = ended.note.clone();
                st.target = None;
            }
            store().set_enabled(Id::AutoBuild, false);
            tell(shared, &ended.chat);
        }
        None => mark_stopped(),
    }
}

fn publish(shared: &SharedMutex, look: Option<CameraAim>) {
    super::turn::publish_look(shared, &LOOK_OUT, look, |s| &mut s.builder_look);
}

fn draw(target: Option<(BlockPos, u32)>) {
    let mut drawn = DRAWN.lock().unwrap_or_else(PoisonError::into_inner);
    match target {
        Some((t, color)) => drawn.show(Some(block_box(t)), color),
        None => drawn.clear(),
    }
}

#[cfg(test)]
mod tests;
