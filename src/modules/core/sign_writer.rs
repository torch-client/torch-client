use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use azalea::Client;
use azalea::block::BlockState;
use azalea::entity::inventory::Inventory;
use azalea::inventory::LastSentSelectedHotbarSlot;
use azalea::movement::LastSentInput;
use azalea_core::direction::Direction;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_inventory::components::EquipmentSlot;

use crate::blockentities::feed::{self, SignFace};
use crate::modules::{hands, sent};
use crate::platform::time::Instant;
use crate::play::placement::facing_of;
use crate::session::{SESSION_EPOCH, SessionState, SharedMutex, SignEditKind, SignUpdateRequest};

pub type Lines = [String; 4];

const WAIT: Duration = Duration::from_secs(5);
const REACH: f64 = 4.5;

pub fn is_blank(lines: &Lines) -> bool {
    lines.iter().all(|line| line.trim().is_empty())
}

#[derive(Clone, Copy)]
pub struct How {
    pub delay: Duration,
    pub aimed: bool,
}

struct Job {
    pos: BlockPos,
    epoch: u64,
    until: Instant,
    how: How,
    front: bool,
    lines: Lines,
    other: Option<Lines>,
    step: Step,
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Write(Instant),
    Click,
    Open,
}

static JOBS: Mutex<Vec<Job>> = Mutex::new(Vec::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);

fn jobs() -> MutexGuard<'static, Vec<Job>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn add(job: Job) {
    let mut jobs = jobs();
    jobs.retain(|j| j.pos != job.pos);
    jobs.push(job);
    ACTIVE.store(true, Relaxed);
}

pub fn forget(pos: BlockPos) {
    if ACTIVE.load(Relaxed) {
        jobs().retain(|j| j.pos != pos);
    }
}

pub fn hand_click(pos: BlockPos) {
    if ACTIVE.load(Relaxed) {
        jobs().retain(|j| j.pos != pos || matches!(j.step, Step::Write(_)));
    }
}

impl Job {
    fn write(self) -> (SignUpdateRequest, Option<Job>) {
        let next = self.other.map(|lines| Job {
            pos: self.pos,
            epoch: self.epoch,
            until: Instant::now() + WAIT,
            how: self.how,
            front: !self.front,
            lines,
            other: None,
            step: Step::Click,
        });
        let update = SignUpdateRequest {
            pos: self.pos,
            front: self.front,
            lines: self.lines,
            was_blank: false,
        };
        (update, next)
    }
}

pub fn write(
    session: &mut SessionState,
    pos: BlockPos,
    front: bool,
    lines: Lines,
    other: Option<Lines>,
    how: How,
) {
    let at = Instant::now() + how.delay;
    let job = Job {
        pos,
        epoch: SESSION_EPOCH.load(Relaxed),
        until: at + WAIT,
        how,
        front,
        lines,
        other,
        step: Step::Write(at),
    };
    if !how.delay.is_zero() {
        return add(job);
    }
    forget(pos);
    let (update, next) = job.write();
    session.sign_updates.push(update);
    if let Some(next) = next {
        add(next);
    }
}

pub fn follow(pos: BlockPos, front: bool, lines: Lines, how: How) {
    add(Job {
        pos,
        epoch: SESSION_EPOCH.load(Relaxed),
        until: Instant::now() + WAIT,
        how,
        front,
        lines,
        other: None,
        step: Step::Click,
    });
}

pub fn opened(session: &mut SessionState, pos: BlockPos) -> bool {
    if !ACTIVE.load(Relaxed) {
        return false;
    }
    let epoch = SESSION_EPOCH.load(Relaxed);
    let job = {
        let mut jobs = jobs();
        let Some(i) = jobs
            .iter()
            .position(|j| j.pos == pos && j.epoch == epoch && Instant::now() < j.until)
        else {
            return false;
        };
        match jobs[i].step {
            Step::Write(_) => return true,
            Step::Click => {
                jobs.swap_remove(i);
                return false;
            }
            Step::Open => jobs.swap_remove(i),
        }
    };
    write(session, pos, job.front, job.lines, job.other, job.how);
    true
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    if !ACTIVE.load(Relaxed) {
        return;
    }
    let (now, epoch) = (Instant::now(), SESSION_EPOCH.load(Relaxed));
    let mut updates = Vec::new();
    let clicks: Vec<(BlockPos, bool, bool)> = {
        let mut jobs = jobs();
        for job in std::mem::take(&mut *jobs) {
            if job.epoch != epoch || now >= job.until {
                continue;
            }
            match job.step {
                Step::Write(at) if now >= at => {
                    let (update, next) = job.write();
                    updates.push(update);
                    jobs.extend(next);
                }
                _ => jobs.push(job),
            }
        }
        ACTIVE.store(!jobs.is_empty(), Relaxed);
        jobs.iter()
            .filter(|j| j.step == Step::Click)
            .map(|j| (j.pos, j.front, j.how.aimed))
            .collect()
    };
    if !updates.is_empty() {
        shared
            .lock()
            .unwrap()
            .session
            .sign_updates
            .append(&mut updates);
    }
    if clicks.is_empty() || !hand_free(bot, shared) {
        return;
    }
    for (pos, front, aimed) in clicks {
        let Some(sign) = feed::sign_at([pos.x, pos.y, pos.z]) else {
            continue;
        };
        let (target, written) = if front {
            (sign.front, sign.back)
        } else {
            (sign.back, sign.front)
        };
        if !face_blank(&target) {
            jobs().retain(|j| j.pos != pos || j.step != Step::Click);
            continue;
        }
        if face_blank(&written) {
            continue;
        }
        if let Some(hit) = hit_on(bot, pos, aimed) {
            click(bot, shared, pos, &hit);
            return;
        }
    }
}

fn face_blank(face: &SignFace) -> bool {
    is_blank(&face.replies)
}

fn click(bot: &Client, shared: &SharedMutex, pos: BlockPos, hit: &BlockHitResult) {
    {
        let mut jobs = jobs();
        let Some(job) = jobs
            .iter_mut()
            .find(|j| j.pos == pos && j.step == Step::Click)
        else {
            return;
        };
        job.step = Step::Open;
        job.until = Instant::now() + WAIT;
    }
    crate::play::interaction::module_click_block(bot, shared, hit);
}

fn hand_free(bot: &Client, shared: &SharedMutex) -> bool {
    if shared.lock().unwrap().screen_open
        || crate::play::interaction::is_using_item()
        || bot.is_mining()
        || hands::holder(crate::client::tracking::client_ticks()).is_some()
        || bot.component::<LastSentInput>().is_ok_and(|i| i.0.shift)
        || !slot_sent(bot)
    {
        return false;
    }
    let Ok(inventory) = bot.component::<Inventory>() else {
        return false;
    };
    match inventory.get_equipment(EquipmentSlot::Mainhand) {
        Some(ItemStack::Present(held)) => {
            let id = held.kind.to_str();
            !id.ends_with("_dye") && !id.ends_with("ink_sac") && !id.ends_with("honeycomb")
        }
        _ => true,
    }
}

fn slot_sent(bot: &Client) -> bool {
    let sent = bot
        .component::<LastSentSelectedHotbarSlot>()
        .ok()
        .map(|l| l.slot);
    sent.is_some() && sent == bot.selected_hotbar_slot().ok()
}

fn chains(state: BlockState, face: Direction) -> bool {
    let name = crate::blocks::block_name(state);
    if name.ends_with("_wall_hanging_sign") {
        let north_south = |d| matches!(d, Direction::North | Direction::South);
        let sideways = matches!(face, Direction::Up | Direction::Down);
        return sideways || facing_of(state).is_none_or(|f| north_south(f) != north_south(face));
    }
    name.ends_with("_hanging_sign") && face == Direction::Down
}

fn hit_on(bot: &Client, pos: BlockPos, aimed: bool) -> Option<BlockHitResult> {
    const EDGE: f64 = 1.0 / 16.0;
    const BOARD: [[f64; 3]; 5] = [
        [0.5, 0.5, 0.5],
        [0.5, 0.5, EDGE],
        [0.5, 0.5, 1.0 - EDGE],
        [EDGE, 0.5, 0.5],
        [1.0 - EDGE, 0.5, 0.5],
    ];
    let (eye, look) = sent::sent_view(bot)?;
    let (min, max) = crate::modules::outline::block_box(pos);
    if sent::box_distance(eye, min, max) > REACH {
        return None;
    }
    let world = bot.world().ok()?;
    let world = world.read();
    let state = world.get_block_state(pos)?;
    SignEditKind::from_block(crate::blocks::block_name(state))?;
    let trace = |to: [f64; 3]| {
        let hit = sent::outline_trace(&world, eye, to);
        (!hit.miss && hit.block_pos == pos && !chains(state, hit.direction)).then_some(hit)
    };
    let dir = sent::view_vector(look);
    let looking = trace(std::array::from_fn(|i| eye[i] + dir[i] * REACH));
    if looking.is_some() || aimed {
        return looking;
    }
    BOARD
        .iter()
        .find_map(|at| trace(std::array::from_fn(|i| min[i] + at[i])))
}
