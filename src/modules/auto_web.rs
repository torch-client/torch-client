use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::{EntityUuid, Physics};
use azalea::local_player::TabList;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, EntityKind};
use azalea_world::World;

use super::feedback::Feedback;
use super::hotbar::{Restore, held_or_first};
use super::kill_aura::Priority;
use super::lead::{Path, Track, forecast};
use super::outline::{Box3, Outline, block_box};
use super::place::{self, Click, Fired, Want};
use super::registry::{Id, auto_web as setting, options};
use super::sent::{
    Look, box_distance, centre, cos_toward, distance, outline_trace, ray_entry, sent_view,
    view_vector,
};
use super::throws::ThrowRotate;
use super::turn::SilentTurn;
use super::{Edge, Phase, Store, delay_ticks, roll, store};
use crate::play::interaction::is_using_item;
use crate::play::placement::replaceable;
use crate::session::{CameraAim, InteractionHand, SharedMutex};

options! {
    pub enum WebShape {
        Feet = "Feet",
        Head = "Head",
        Double = "Double imprison",
    }
}

const REACH: f64 = 4.5;
const OVERLAP: f64 = 0.05;
const SELF_MARGIN: f64 = 0.2;
const SOLVES: usize = 8;
const YIELD_TICKS: i64 = 20;
const WINDOW: usize = 6;
const FADE: f64 = 0.85;
const KEEP: f64 = 1.5;
const NEARLY: f64 = 0.5;
const SLOT_HOLD: i64 = 3;
const MOST_LEAD: i64 = 20;
const MOST_PING: i64 = 10;
const ON_FACE: f32 = 8.0;
const OWNER: &str = "auto_web";
const BOX_ARGB: u32 = 0x2DFF_FFFF;

static EDGE: Edge = Edge::new(Id::AutoWeb);

static WORKING: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    aim: Option<[f64; 3]>,
    cell: Option<BlockPos>,
    silent: SilentTurn,
    turn: f32,
    published: bool,
    target: Option<i32>,
    react: i64,
    next_place: i64,
    switched: i64,
    restore: Option<Restore>,
    took: u8,
    worked: i64,
    yielding: i64,
    motion: Vec<Track>,
    outline: Outline,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        aim: None,
        cell: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        published: false,
        target: None,
        react: 0,
        next_place: 0,
        switched: 0,
        restore: None,
        took: 0,
        worked: 0,
        yielding: 0,
        motion: Vec::new(),
        outline: Outline::new(OWNER, false),
        feedback: Feedback::NEW,
    };
}

struct Victim {
    id: i32,
    body: Box3,
    speed: [f64; 3],
    on_ground: bool,
    rank: f64,
}

struct Group {
    caught: bool,
    cells: Vec<(BlockPos, f64)>,
}

struct Plan {
    id: i32,
    cell: BlockPos,
    click: Click,
    also: Vec<BlockPos>,
}

struct Search<'a> {
    s: &'a Store,
    eye: [f64; 3],
    look: Look,
    body: Box3,
    reach: f64,
    walls: bool,
    stack: &'a ItemStack,
    boxes: &'a [(i32, Box3)],
    ping: i64,
    wait: i64,
    turn: Option<f32>,
    target: Option<i32>,
    cell: Option<BlockPos>,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoWeb)
}

pub fn drives_camera() -> bool {
    enabled() && store().choice(setting::ROTATE) == ThrowRotate::Legit
}

pub(super) fn working() -> bool {
    enabled() && WORKING.load(Relaxed)
}

pub(super) fn hand_over() -> Option<u8> {
    RUN.lock().unwrap().restore.take().map(Restore::home)
}

pub fn masks_use() -> bool {
    enabled() && !is_using_item() && RUN.lock().unwrap().restore.is_some()
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let s = store();
    let mut run = RUN.lock().unwrap();
    if s.choice(setting::ROTATE) != ThrowRotate::Silent {
        run.silent.drop_out();
        return None;
    }
    let (aim, rate) = (run.aim, run.turn);
    run.silent.toward(
        bot,
        Look { yaw, pitch },
        flags,
        aim,
        rate,
        s.flag(setting::MOVE_FIX),
    )
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let mut run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            if let Some(r) = run.restore {
                r.put_back(bot);
            }
            run.outline.reset();
            WORKING.store(false, Relaxed);
            shared.lock().unwrap().session.auto_web = None;
            return;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            WORKING.store(false, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let working = act(bot, shared, s, run, now);
    WORKING.store(working, Relaxed);
    if working {
        run.worked = now;
    } else {
        run.aim = None;
        run.cell = None;
        let keep = now - run.worked < SLOT_HOLD
            && !super::throws::busy()
            && !super::crystal_aura::busy()
            && !super::auto_anchor::working()
            && !super::auto_cart::committed();
        if !keep && !is_using_item() {
            Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
        }
    }

    let shown = if s.flag(setting::RENDER) {
        run.cell
    } else {
        None
    };
    run.outline.show(shown.map(block_box), BOX_ARGB);

    let camera = run
        .aim
        .filter(|_| s.choice(setting::ROTATE) == ThrowRotate::Legit);
    if camera.is_some() || run.published {
        run.published = camera.is_some();
        shared.lock().unwrap().session.auto_web = camera.map(|aim| CameraAim {
            aim,
            turn: run.turn,
        });
    }
}

fn act(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> bool {
    if super::freecam::active()
        || is_using_item()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || super::crystal_aura::busy()
        || super::auto_anchor::working()
        || super::throws::busy()
        || super::auto_cart::committed()
        || super::eats(bot, shared)
    {
        run.motion.clear();
        return false;
    }
    let Ok(selected) = bot.selected_hotbar_slot() else {
        return false;
    };
    let (slot, camera) = {
        let st = shared.lock().unwrap();
        if super::hands_off(&st) {
            return false;
        }
        let web = |i: u8| {
            st.session
                .hotbar
                .get(i as usize)
                .is_some_and(|x| x.item == "cobweb")
        };
        let slot = if s.flag(setting::SWITCH) {
            held_or_first(selected, web)
        } else {
            web(selected).then_some(selected)
        };
        (slot, Look::from_camera(st.camera_yaw, st.camera_pitch))
    };
    if run.restore.is_some() && selected != run.took {
        run.restore = None;
        run.yielding = now + YIELD_TICKS;
    }
    if now < run.yielding {
        return false;
    }

    let Ok(eye) = bot.eye_position() else {
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];
    let body = match bot.component::<Physics>() {
        Ok(p) => corners(&p.bounding_box),
        Err(_) => return false,
    };
    let (victims, boxes) = gather(bot, s, run, eye, camera);
    if victims.is_empty() {
        run.target = None;
        return false;
    }
    let Some(slot) = slot else {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .once(shared, now, crate::lang::tr!("modmsg.auto_web.missing"));
        }
        return false;
    };
    let Some(stack) = bot.component::<Inventory>().ok().and_then(|inv| {
        inv.inventory_menu
            .slot(InteractionHand::Main.menu_slot(slot))
            .cloned()
    }) else {
        return false;
    };

    let snap = s.choice(setting::ROTATE) == ThrowRotate::Snap;
    let range = f64::from(s.num(setting::RANGE));
    let view = sent_view(bot);
    let search = Search {
        s,
        eye,
        look: view.map_or(camera, |(_, look)| look),
        body,
        reach: if snap { range } else { range.min(REACH) },
        walls: snap && s.flag(setting::WALLS),
        stack: &stack,
        boxes: &boxes,
        ping: ping_ticks(bot) + s.num(setting::LEAD).round() as i64,
        wait: run
            .react
            .max(run.next_place)
            .max(run.switched)
            .saturating_sub(now)
            .max(0),
        turn: (!snap).then(|| {
            let (lo, hi) = s.range(setting::TURN);
            if run.cell.is_some() {
                run.turn
            } else {
                (lo + hi) * 0.5
            }
        }),
        target: run.target,
        cell: run.cell,
    };
    let Some(plan) = next_web(bot, &search, &victims) else {
        return false;
    };

    if run.target != Some(plan.id) {
        run.target = Some(plan.id);
        run.react = now + delay_ticks(s.range(setting::REACTION));
    }
    if now < run.react {
        run.aim = None;
        run.cell = None;
        return true;
    }
    if run.cell != Some(plan.cell) {
        let (lo, hi) = s.range(setting::TURN);
        run.turn = roll(lo, hi);
        run.cell = Some(plan.cell);
    }
    run.aim = (!snap).then(|| point(&plan.click));
    if slot != selected {
        Restore::take(&mut run.restore, bot, selected, slot, now);
        run.took = slot;
        run.switched = now + delay_ticks(s.range(setting::SWITCH_DELAY));
    }
    if now < run.next_place || now < run.switched {
        return true;
    }

    let placed = if snap {
        snap_webs(bot, shared, &search, &victims, plan)
    } else {
        view.is_some_and(|(eye, look)| unblocked(bot, &boxes, eye, look, search.reach))
            && std::iter::once(plan.cell).chain(plan.also).any(|cell| {
                place::fire(bot, shared, &Want { cell, state: None }, search.reach) == Fired::Placed
            })
    };
    if placed {
        run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
    }
    true
}

fn snap_webs(
    bot: &Client,
    shared: &SharedMutex,
    search: &Search,
    victims: &[Victim],
    first: Plan,
) -> bool {
    let most = search.s.num(setting::PER_TICK) as usize;
    let mut plan = Some(first);
    let mut placed = 0;
    while placed < most
        && let Some(p) = plan
        && place::fire_fast(bot, shared, &p.click)
    {
        placed += 1;
        plan = if placed < most {
            next_web(bot, search, victims)
        } else {
            None
        };
    }
    if placed > 0 {
        place::restore_look(bot);
    }
    placed > 0
}

fn gather(
    bot: &Client,
    s: &Store,
    run: &mut Run,
    eye: [f64; 3],
    camera: Look,
) -> (Vec<Victim>, Vec<(i32, Box3)>) {
    let range = f64::from(s.num(setting::TARGET_RANGE));
    let half_fov = f64::from(s.num(setting::FOV)) * 0.5;
    let priority = s.choice(setting::PRIORITY);
    let forward = view_vector(camera);

    let mut victims = Vec::new();
    let mut boxes = Vec::new();
    let mut motion = Vec::new();
    super::nearby::each(bot, |e| {
        let (min, max) = corners(&e.physics.bounding_box);
        let dist = box_distance(eye, min, max);
        if (e.health.is_some() || e.kind == EntityKind::EndCrystal) && dist <= REACH + 2.0 {
            boxes.push((e.id, (min, max)));
        }
        let Some(health) = e.health.filter(|&h| h > 0.0) else {
            return;
        };
        if dist > range || !super::entities::kind_enabled(e.kind) || e.protected() {
            return;
        }
        let feet = [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5];
        let track = match run.motion.iter().find(|t| t.id == e.id) {
            Some(track) => track.then(feet),
            None => Track::new(e.id, feet),
        };
        motion.push(track);
        let angle =
            cos_toward(forward, eye, centre(min, max)).map_or(0.0, |c| c.acos().to_degrees());
        if angle > half_fov {
            return;
        }
        victims.push(Victim {
            id: e.id,
            body: (min, max),
            speed: track.speed(),
            on_ground: e.physics.on_ground(),
            rank: match priority {
                Priority::ClosestAngle => angle,
                Priority::LowestDistance => dist,
                Priority::HighestDistance => -dist,
                Priority::LowestHealth => f64::from(health),
                Priority::HighestHealth => -f64::from(health),
            },
        });
    });
    run.motion = motion;
    let target = run.target;
    victims.sort_by(|a, b| {
        (target != Some(a.id))
            .cmp(&(target != Some(b.id)))
            .then(a.rank.total_cmp(&b.rank))
    });
    (victims, boxes)
}

impl Search<'_> {
    fn click_in(&self, body: &Box3) -> i64 {
        let Some(rate) = self.turn else {
            return self.wait;
        };
        let to = match self.cell {
            Some(cell) => {
                let (min, max) = block_box(cell);
                centre(min, max)
            }
            None => [
                (body.0[0] + body.1[0]) * 0.5,
                body.0[1],
                (body.0[2] + body.1[2]) * 0.5,
            ],
        };
        let off =
            cos_toward(view_vector(self.look), self.eye, to).map_or(0.0, |c| c.acos().to_degrees());
        self.wait.max(turn_ticks(off as f32, rate))
    }

    fn lead(&self, body: &Box3) -> usize {
        (self.click_in(body) + self.ping).clamp(0, MOST_LEAD) as usize
    }
}

fn turn_ticks(mut off: f32, rate: f32) -> i64 {
    let tick = super::MS_PER_TICK / 1000.0;
    let mut ticks = 0;
    while off > ON_FACE && ticks < MOST_LEAD {
        off -= (off * super::turn::ease(tick)).min(rate * tick);
        ticks += 1;
    }
    ticks
}

pub(super) fn ping_ticks(bot: &Client) -> i64 {
    let uuid = bot.component::<EntityUuid>().ok().map(|id| **id);
    let ms = uuid
        .and_then(|uuid| {
            bot.component::<TabList>()
                .ok()
                .and_then(|list| list.get(&uuid).map(|p| p.latency))
        })
        .unwrap_or(0);
    (f64::from(ms.max(0)) / f64::from(super::MS_PER_TICK))
        .round()
        .min(MOST_PING as f64) as i64
        + 1
}

fn next_web(bot: &Client, search: &Search, victims: &[Victim]) -> Option<Plan> {
    let world = bot.world().ok()?;
    let w = world.read();
    let mut solves = 0;
    for v in victims {
        if search.s.flag(setting::GROUND) && !v.on_ground && !in_web(&w, &v.body) {
            continue;
        }
        let lead = search.lead(&v.body);
        let paths = if in_web(&w, &v.body) {
            vec![Path {
                weight: 1.0,
                boxes: vec![v.body; lead + WINDOW + 1],
            }]
        } else {
            forecast(&w, v.body, v.speed, v.on_ground, lead + WINDOW)
        };
        let then = paths[0].boxes[(search.click_in(&v.body).max(0) as usize).min(lead)];
        let boxes: Vec<Box3> = search
            .boxes
            .iter()
            .map(|&(id, b)| if id == v.id { then } else { b })
            .collect();
        let kept = search.cell.filter(|_| search.target == Some(v.id));
        for group in groups(&w, search.s, &paths, lead, kept) {
            if group.caught {
                continue;
            }
            let usable = |cell: BlockPos| {
                open(&w, cell)
                    && !(search.s.flag(setting::AVOID_SELF) && near_body(&search.body, cell))
            };
            for &(cell, score) in &group.cells {
                if !usable(cell) {
                    continue;
                }
                if solves == SOLVES {
                    return None;
                }
                solves += 1;
                if let Some(click) = best_click(&w, search, &boxes, cell) {
                    let also = group
                        .cells
                        .iter()
                        .filter(|&&(c, other)| c != cell && other >= score * NEARLY && usable(c))
                        .map(|&(c, _)| c)
                        .collect();
                    return Some(Plan {
                        id: v.id,
                        cell,
                        click,
                        also,
                    });
                }
            }
        }
    }
    None
}

fn best_click(w: &World, search: &Search, boxes: &[Box3], cell: BlockPos) -> Option<Click> {
    let forward = view_vector(search.look);
    let turn = |c: &Click| cos_toward(forward, search.eye, point(c)).unwrap_or(1.0);
    place::candidates(
        w,
        search.eye,
        search.reach,
        search.stack,
        &Want { cell, state: None },
        !search.walls,
    )
    .into_iter()
    .filter(|c| search.walls || clear(boxes, search.eye, point(c)))
    .max_by(|a, b| turn(a).total_cmp(&turn(b)))
}

fn groups(w: &World, s: &Store, paths: &[Path], lead: usize, kept: Option<BlockPos>) -> Vec<Group> {
    let body = paths[0].boxes[lead];
    let columns = columns(body.0, body.1);
    let Some(&(x, z)) = columns.first() else {
        return Vec::new();
    };
    let (feet, head) = (row(w, &body, false), row(w, &body, true));
    let levels: Vec<(bool, i32)> = match s.choice(setting::SHAPE) {
        WebShape::Feet => vec![(false, feet)],
        WebShape::Head => vec![(true, head)],
        WebShape::Double if head == feet => vec![(false, feet)],
        WebShape::Double => vec![(false, feet), (true, head)],
    };
    let single = |cell: BlockPos| Group {
        caught: is_web(w, cell),
        cells: vec![(cell, 1.0)],
    };

    let mut out: Vec<Group> = Vec::new();
    for &(top, y) in &levels {
        if s.flag(setting::COVER) {
            out.extend(columns.iter().map(|&(x, z)| single(BlockPos::new(x, y, z))));
            continue;
        }
        let caught = paths[0].boxes.iter().any(|b| {
            let y = row(w, b, top);
            self::columns(b.0, b.1)
                .into_iter()
                .any(|(x, z)| is_web(w, BlockPos::new(x, y, z)))
        });
        let cells = if caught {
            Vec::new()
        } else {
            rank(paths, lead, kept, |b| row(w, b, top))
        };
        out.push(Group { caught, cells });
    }
    let levels: Vec<i32> = levels.into_iter().map(|(_, y)| y).collect();
    for n in 1..=s.num(setting::AROUND) as i32 {
        for &y in &levels {
            for dx in -n..=n {
                let dz = n - dx.abs();
                out.push(single(BlockPos::new(x + dx, y, z + dz)));
                if dz != 0 {
                    out.push(single(BlockPos::new(x + dx, y, z - dz)));
                }
            }
        }
    }
    let top = levels.last().copied().unwrap_or(feet);
    for n in 1..=s.num(setting::ABOVE) as i32 {
        let cells: Vec<BlockPos> = columns
            .iter()
            .map(|&(x, z)| BlockPos::new(x, top + n, z))
            .collect();
        if s.flag(setting::COVER) {
            out.extend(cells.into_iter().map(single));
        } else {
            let caught = cells.iter().any(|&c| is_web(w, c));
            out.push(Group {
                caught,
                cells: cells.into_iter().map(|c| (c, 1.0)).collect(),
            });
        }
    }
    out
}

fn row(w: &World, (min, max): &Box3, top: bool) -> i32 {
    let mut feet = (min[1] + OVERLAP).floor() as i32;
    if let Some(&(x, z)) = columns(*min, *max).first() {
        let at = BlockPos::new(x, feet, z);
        if !open(w, at) && !is_web(w, at) {
            feet += 1;
        }
    }
    if top {
        ((max[1] - OVERLAP).floor() as i32).max(feet)
    } else {
        feet
    }
}

fn rank(
    paths: &[Path],
    lead: usize,
    kept: Option<BlockPos>,
    y: impl Fn(&Box3) -> i32,
) -> Vec<(BlockPos, f64)> {
    let mut cells: Vec<(BlockPos, f64)> = Vec::new();
    for path in paths {
        let mut worth = path.weight;
        for b in path.boxes.iter().skip(lead) {
            let y = y(b);
            for (x, z) in columns(b.0, b.1) {
                let cell = BlockPos::new(x, y, z);
                match cells.iter_mut().find(|c| c.0 == cell) {
                    Some(c) => c.1 += worth,
                    None => cells.push((cell, worth)),
                }
            }
            worth *= FADE;
        }
    }
    if let Some(c) = cells.iter_mut().find(|c| kept == Some(c.0)) {
        c.1 *= KEEP;
    }
    cells.sort_by(|a, b| b.1.total_cmp(&a.1));
    cells
}

fn columns(min: [f64; 3], max: [f64; 3]) -> Vec<(i32, i32)> {
    let cells = |i: usize| (min[i] + OVERLAP).floor() as i32..=(max[i] - OVERLAP).floor() as i32;
    let filled = |i: usize, c: i32| max[i].min(f64::from(c) + 1.0) - min[i].max(f64::from(c));
    let mut out: Vec<(i32, i32)> = cells(0)
        .flat_map(|x| cells(2).map(move |z| (x, z)))
        .collect();
    let area = |&(x, z): &(i32, i32)| filled(0, x) * filled(2, z);
    out.sort_by(|a, b| area(b).total_cmp(&area(a)));
    out
}

fn in_web(w: &World, (min, max): &Box3) -> bool {
    let (low, high) = (
        (min[1] + OVERLAP).floor() as i32,
        (max[1] - OVERLAP).floor() as i32,
    );
    columns(*min, *max)
        .into_iter()
        .any(|(x, z)| (low..=high).any(|y| is_web(w, BlockPos::new(x, y, z))))
}

pub(super) fn is_web(w: &World, cell: BlockPos) -> bool {
    w.get_block_state(cell)
        .is_some_and(|b| BlockKind::from(b) == BlockKind::Cobweb)
}

fn open(w: &World, cell: BlockPos) -> bool {
    w.get_block_state(cell)
        .is_some_and(|b| replaceable(b, BlockKind::Cobweb) == Some(true))
}

fn near_body((min, max): &Box3, cell: BlockPos) -> bool {
    let (lo, hi) = block_box(cell);
    (0..3).all(|i| lo[i] < max[i] + SELF_MARGIN && hi[i] > min[i] - SELF_MARGIN)
}

fn unblocked(bot: &Client, boxes: &[(i32, Box3)], eye: [f64; 3], look: Look, reach: f64) -> bool {
    let d = view_vector(look);
    let Ok(world) = bot.world() else {
        return false;
    };
    let hit = outline_trace(
        &world.read(),
        eye,
        std::array::from_fn(|i| eye[i] + d[i] * reach),
    );
    let boxes: Vec<Box3> = boxes.iter().map(|b| b.1).collect();
    !hit.miss
        && clear(
            &boxes,
            eye,
            [hit.location.x, hit.location.y, hit.location.z],
        )
}

fn clear(boxes: &[Box3], eye: [f64; 3], to: [f64; 3]) -> bool {
    let len = distance(eye, to);
    if len < 1e-6 {
        return true;
    }
    let dir = std::array::from_fn(|i| (to[i] - eye[i]) / len);
    !boxes
        .iter()
        .any(|&(min, max)| ray_entry(eye, dir, len, min, max).is_some())
}

fn point(click: &Click) -> [f64; 3] {
    let at = click.hit.location;
    [at.x, at.y, at.z]
}

pub(super) fn corners(b: &azalea_core::aabb::Aabb) -> Box3 {
    ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_over_an_edge_is_in_both_columns_fullest_first() {
        assert_eq!(columns([0.2, 64.0, 0.2], [0.8, 65.8, 0.8]), vec![(0, 0)]);
        assert_eq!(
            columns([0.8, 64.0, 0.2], [1.4, 65.8, 0.8]),
            vec![(1, 0), (0, 0)]
        );
        assert_eq!(
            columns([-0.4, 64.0, 0.2], [0.2, 65.8, 0.8]),
            vec![(-1, 0), (0, 0)]
        );
    }

    #[test]
    fn the_best_cell_is_ahead_of_a_walker() {
        let boxes = (0..=10)
            .map(|t| f64::from(t) * 0.2)
            .map(|x| ([x - 0.1, 64.0, 0.2], [x + 0.5, 65.8, 0.8]));
        let paths = [Path {
            weight: 1.0,
            boxes: boxes.collect(),
        }];
        let best = |kept| rank(&paths, 4, kept, |_| 64)[0].0;
        assert_eq!(best(None), BlockPos::new(1, 64, 0));
        assert_eq!(best(Some(BlockPos::new(1, 64, 0))), BlockPos::new(1, 64, 0));
    }

    #[test]
    fn a_wider_turn_takes_longer() {
        assert_eq!(turn_ticks(5.0, 400.0), 0);
        assert!(turn_ticks(90.0, 400.0) > turn_ticks(30.0, 400.0));
    }

    #[test]
    fn an_entity_on_the_line_blocks_the_click() {
        let boxes = [([1.0, 0.0, -0.3], [1.6, 1.8, 0.3])];
        assert!(!clear(&boxes, [0.0, 1.6, 0.0], [3.0, 1.0, 0.0]));
        assert!(clear(&boxes, [0.0, 1.6, 0.0], [0.9, 0.0, 0.0]));
    }
}
