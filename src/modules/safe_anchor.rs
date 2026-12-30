use std::sync::Mutex;

use azalea::Client;
use azalea::block::properties::Charges;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::movement::LastSentInput;
use azalea::physics::collision::BlockWithShape;
use azalea_core::aabb::Aabb;
use azalea_core::direction::Direction;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_registry::builtin::{BlockKind, ItemKind};
use azalea_world::World;

use super::crystal_aura;
use super::hands::{self, Owner};
use super::hotbar::{Restore, held_or_first};
use super::registry::{Id, safe_anchor as setting};
use super::sent::{Look, alignment, distance, look_at, outline_trace, sent_view, view_vector};
use super::turn::{Shape, SilentTurn};
use super::{Edge, Phase, roll_range, store};
use crate::play::interaction::{module_place, module_use_anchor};
use crate::play::placement::{has_use_interaction, replaceable};
use crate::session::{CameraAim, InteractionHand, SharedMutex};

const REACH: f64 = 4.5;
const TIMEOUT: i64 = 40;

static EDGE: Edge = Edge::new(Id::SafeAnchor);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    pending: Option<BlockPos>,
    job: Option<Job>,
    aim: Option<[f64; 3]>,
    turn: f32,
    silent: SilentTurn,
    published: bool,
    restore: Option<Restore>,
    fence: Vec<BlockPos>,
    held: bool,
    placed_at: [f64; 3],
    home: Option<Home>,
}

#[derive(Clone, Copy)]
struct Home {
    anchor: BlockPos,
    point: [f64; 3],
    until: i64,
}

impl Run {
    const IDLE: Run = Run {
        pending: None,
        job: None,
        aim: None,
        turn: 0.0,
        silent: SilentTurn::IDLE,
        published: false,
        restore: None,
        fence: Vec::new(),
        held: false,
        placed_at: [0.0; 3],
        home: None,
    };
}

#[derive(Clone, Copy)]
struct Job {
    anchor: BlockPos,
    stage: Stage,
    started: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Charge,
    Shield,
    Return,
}

enum Act {
    Wait,
    Done,
    Charge(BlockHitResult),
    Shield(BlockHitResult),
}

pub fn enabled() -> bool {
    store().enabled(Id::SafeAnchor)
}

pub fn drives_camera() -> bool {
    enabled() && !store().flag(setting::SILENT)
}

pub fn hides_blown() -> bool {
    let s = store();
    (enabled() && s.flag(setting::HIDE)
        || super::auto_anchor::enabled() && s.flag(super::registry::auto_anchor::HIDE))
        && !in_nether()
}

fn in_nether() -> bool {
    use crate::renderer::dimension::{Dimension, current};
    current() == Dimension::Nether
}

pub(crate) fn note_hand_place(bot: &Client, pos: BlockPos) {
    if !enabled() || !is_anchor(bot, pos) {
        return;
    }
    let view = sent_view(bot);
    let mut run = RUN.lock().unwrap();
    run.pending = Some(pos);
    run.home = None;
    if let Some((eye, look)) = view {
        run.placed_at = far_side(eye, view_vector(look), pos);
    }
}

fn far_side(eye: [f64; 3], dir: [f64; 3], pos: BlockPos) -> [f64; 3] {
    let lo = [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)];
    let t = (0..3)
        .filter(|&i| dir[i] != 0.0)
        .map(|i| (lo[i] + if dir[i] > 0.0 { 1.0 } else { 0.0 } - eye[i]) / dir[i])
        .fold(f64::INFINITY, f64::min);
    std::array::from_fn(|i| eye[i] + dir[i] * (t + 0.05))
}

pub fn use_gate(
    bot: &Client,
    use_held: bool,
    use_clicked: bool,
    repeated: bool,
    hit: Option<&BlockHitResult>,
) -> (bool, bool) {
    if !enabled() || crate::play::interaction::is_using_item() {
        return (use_held, use_clicked);
    }
    let mut run = RUN.lock().unwrap();
    run.held = use_held;
    if run.pending.is_some() || run.job.is_some() || run.restore.is_some() {
        return (false, false);
    }
    if (use_clicked && !repeated) || !use_held {
        run.fence.clear();
        run.home = None;
        return (use_held, use_clicked);
    }
    if run.home.is_some_and(|home| !is_anchor(bot, home.anchor)) {
        return (false, false);
    }
    let Some(hit) = hit else {
        return (use_held, use_clicked);
    };
    if store().flag(setting::HOLD) && detonates(bot, hit.block_pos) {
        run.fence.clear();
        return (use_held, use_clicked);
    }
    if run.fence.contains(&hit.block_pos) {
        return (false, false);
    }
    run.fence.clear();
    drop(run);
    if is_anchor(bot, hit.block_pos) {
        return (false, false);
    }
    (use_held, use_clicked)
}

fn detonates(bot: &Client, pos: BlockPos) -> bool {
    let Some(state) = bot.world().ok().and_then(|w| w.read().get_block_state(pos)) else {
        return false;
    };
    if BlockKind::from(state) != BlockKind::RespawnAnchor {
        return false;
    }
    let has_charge = state
        .property::<Charges>()
        .is_some_and(|c| c != Charges::_0);
    let glowstone_held = bot
        .component::<Inventory>()
        .is_ok_and(|inv| inv.held_item().kind() == ItemKind::Glowstone);
    has_charge && !glowstone_held
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let s = store();
    let mut run = RUN.lock().unwrap();
    if !s.flag(setting::SILENT) {
        run.silent.drop_out();
        return None;
    }
    let (aim, rate) = (run.aim, run.turn);
    run.silent.toward_shaped(
        bot,
        Look { yaw, pitch },
        flags,
        aim,
        rate,
        s.flag(setting::MOVE_FIX),
        Shape::Capped,
    )
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            shared.lock().unwrap().session.safe_anchor = None;
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let mut run = RUN.lock().unwrap();
    let now = crate::client::tracking::client_ticks();
    if let Some(pos) = run.pending.take()
        && is_anchor(bot, pos)
    {
        run.turn = roll_range(s.range(setting::TURN));
        run.job = Some(Job {
            anchor: pos,
            stage: Stage::Charge,
            started: now,
        });
        run.fence = vec![pos];
    }

    let busy = match run.job {
        Some(job) if now - job.started <= TIMEOUT => {
            hands::commit(Owner::SafeAnchor, now);
            if hands::taken(Owner::SafeAnchor, now, hands::ANY) {
                run.aim = None;
                true
            } else {
                step(bot, shared, &mut run, job, now)
            }
        }
        _ => false,
    };
    if !busy {
        if let Some(job) = run.job.take()
            && run.held
            && s.flag(setting::HOLD)
            && !s.flag(setting::SILENT)
            && !in_nether()
        {
            run.home = Some(Home {
                anchor: job.anchor,
                point: run.placed_at,
                until: now + TIMEOUT,
            });
        }
        run.aim = go_home(bot, &mut run, now);
    }

    if !busy || run.job.is_some_and(|job| job.stage == Stage::Return) {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }

    let camera = if s.flag(setting::SILENT) {
        None
    } else {
        run.aim
    };
    if camera.is_some() || run.published {
        run.published = camera.is_some();
        shared.lock().unwrap().session.safe_anchor = camera.map(|aim| CameraAim {
            aim,
            turn: run.turn,
        });
    }
}

fn go_home(bot: &Client, run: &mut Run, now: i64) -> Option<[f64; 3]> {
    let home = run.home?;
    if now >= home.until {
        run.home = None;
        return None;
    }
    if is_anchor(bot, home.anchor) {
        return None;
    }
    let (eye, look) = sent_view(bot)?;
    let there = trace(&bot.world().ok()?.read(), eye, look).is_some_and(|h| {
        h.block_pos == home.anchor || h.block_pos.offset_with_direction(h.direction) == home.anchor
    });
    if there {
        run.home = None;
        return None;
    }
    Some(home.point)
}

fn step(bot: &Client, shared: &SharedMutex, run: &mut Run, mut job: Job, now: i64) -> bool {
    let shield = store().flag(setting::SHIELD);
    let (selected, hotbar) = {
        let st = shared.lock().unwrap();
        if super::hands_off(&st) {
            return true;
        }
        let selected = st.session.hotbar_selected;
        let is_glowstone = |i: u8| {
            st.session
                .hotbar
                .get(i as usize)
                .is_some_and(|x| x.item == "glowstone")
        };
        let hotbar = held_or_first(selected, is_glowstone);
        (selected, hotbar)
    };
    let offhand = bot.component::<Inventory>().is_ok_and(|inv| {
        inv.inventory_menu
            .slot(45)
            .is_some_and(|st| st.kind() == ItemKind::Glowstone)
    });
    let Some((eye, look)) = sent_view(bot) else {
        return true;
    };
    let shift = bot.component::<LastSentInput>().is_ok_and(|i| i.0.shift);
    let body = match bot.component::<Physics>() {
        Ok(p) => p.bounding_box,
        Err(_) => return true,
    };

    let act = {
        let Ok(world) = bot.world() else {
            return true;
        };
        let w = world.read();
        if !w
            .get_block_state(job.anchor)
            .is_some_and(|st| BlockKind::from(st) == BlockKind::RespawnAnchor)
        {
            return false;
        }
        match job.stage {
            Stage::Charge => {
                if hotbar.is_none() && !offhand {
                    return false;
                }
                match trace(&w, eye, look).filter(|h| h.block_pos == job.anchor) {
                    Some(hit) if !shift => Act::Charge(hit),
                    Some(_) => Act::Wait,
                    None => {
                        run.aim = Some(face_point(eye, job.anchor));
                        Act::Wait
                    }
                }
            }
            Stage::Return if !run.held => Act::Done,
            Stage::Return => match trace(&w, eye, look) {
                Some(hit) if hit.block_pos == job.anchor => Act::Done,
                _ => match crystal_aura::face_point(&w, eye, job.anchor, REACH) {
                    Some(aim) => {
                        run.aim = Some(aim);
                        Act::Wait
                    }
                    None => Act::Done,
                },
            },
            Stage::Shield => match shield_support(&w, eye, look, &body, job.anchor) {
                None => Act::Done,
                Some(_) if hotbar.is_none() => Act::Done,
                Some((support, face, aim)) => {
                    match trace(&w, eye, look)
                        .filter(|h| h.block_pos == support && h.direction == face)
                    {
                        Some(hit) => Act::Shield(hit),
                        None => {
                            run.aim = Some(aim);
                            Act::Wait
                        }
                    }
                }
            },
        }
    };

    match act {
        Act::Wait => true,
        Act::Done => false,
        Act::Charge(hit) => {
            let hand = match hotbar {
                Some(slot) if slot == selected => InteractionHand::Main,
                _ if offhand => InteractionHand::Off,
                Some(slot) => {
                    Restore::take(&mut run.restore, bot, selected, slot, now);
                    InteractionHand::Main
                }
                None => return false,
            };
            module_use_anchor(bot, shared, &hit, hand);
            run.aim = None;
            if !shield {
                return false;
            }
            job.stage = Stage::Shield;
            run.job = Some(job);
            true
        }
        Act::Shield(hit) => {
            let Some(slot) = hotbar else {
                return false;
            };
            if slot != selected {
                Restore::take(&mut run.restore, bot, selected, slot, now);
            }
            module_place(bot, shared, &hit, (look.pitch, look.yaw), shift);
            run.fence.push(hit.block_pos);
            run.fence
                .push(hit.block_pos.offset_with_direction(hit.direction));
            let s = store();
            if !run.held || !s.flag(setting::HOLD) || s.flag(setting::SILENT) || in_nether() {
                return false;
            }
            run.aim = None;
            job.stage = Stage::Return;
            run.job = Some(job);
            true
        }
    }
}

fn is_anchor(bot: &Client, pos: BlockPos) -> bool {
    bot.world().ok().is_some_and(|w| {
        w.read()
            .get_block_state(pos)
            .is_some_and(|st| BlockKind::from(st) == BlockKind::RespawnAnchor)
    })
}

fn shield_support(
    w: &World,
    eye: [f64; 3],
    look: Look,
    body: &Aabb,
    anchor: BlockPos,
) -> Option<(BlockPos, Direction, [f64; 3])> {
    let (dx, dz) = (
        eye[0] - (anchor.x as f64 + 0.5),
        eye[2] - (anchor.z as f64 + 0.5),
    );
    let toward = if dx.abs() >= dz.abs() {
        if dx > 0.0 {
            Direction::East
        } else {
            Direction::West
        }
    } else if dz > 0.0 {
        Direction::South
    } else {
        Direction::North
    };
    let cell = anchor.offset_with_direction(toward);
    let state = w.get_block_state(cell)?;
    if replaceable(state, BlockKind::Glowstone) != Some(true) {
        return None;
    }
    let min = Vec3::new(cell.x as f64, cell.y as f64, cell.z as f64);
    if body.intersects_aabb(&Aabb {
        min,
        max: min + Vec3::new(1.0, 1.0, 1.0),
    }) {
        return None;
    }
    [
        Direction::Down,
        Direction::North,
        Direction::South,
        Direction::West,
        Direction::East,
    ]
    .into_iter()
    .filter(|&d| d != toward.opposite())
    .find_map(|d| {
        let support = cell.offset_with_direction(d);
        let st = w.get_block_state(support)?;
        if !st.is_collision_shape_full() || has_use_interaction(st) {
            return None;
        }
        let face = d.opposite();
        let lands = |aim: &[f64; 3]| {
            let hit = outline_trace(
                w,
                eye,
                std::array::from_fn(|i| eye[i] + (aim[i] - eye[i]) * 1.2),
            );
            let at = hit.location;
            !hit.miss
                && hit.block_pos == support
                && hit.direction == face
                && distance(eye, [at.x, at.y, at.z]) <= REACH
        };
        let near = |aim: &[f64; 3]| alignment(look, look_at(eye, *aim));
        face_points(support, face)
            .filter(lands)
            .max_by(|a, b| near(a).total_cmp(&near(b)))
            .map(|aim| (support, face, aim))
    })
}

fn face_points(pos: BlockPos, face: Direction) -> impl Iterator<Item = [f64; 3]> {
    let n = face.normal();
    let normal = [n.x, n.y, n.z];
    let base = [pos.x, pos.y, pos.z];
    [-0.3, 0.0, 0.3].into_iter().flat_map(move |a| {
        [-0.3, 0.0, 0.3].into_iter().map(move |b| {
            let mut across = [a, b].into_iter();
            std::array::from_fn(|i| {
                let off = if normal[i] != 0 {
                    normal[i] as f64 * 0.45
                } else {
                    across.next().unwrap_or(0.0)
                };
                base[i] as f64 + 0.5 + off
            })
        })
    })
}

fn face_point(eye: [f64; 3], anchor: BlockPos) -> [f64; 3] {
    let lo = [anchor.x as f64, anchor.y as f64, anchor.z as f64];
    std::array::from_fn(|i| eye[i].clamp(lo[i] + 0.2, lo[i] + 0.8))
}

fn trace(w: &World, eye: [f64; 3], look: Look) -> Option<BlockHitResult> {
    let d = view_vector(look);
    let to = [
        eye[0] + d[0] * REACH,
        eye[1] + d[1] * REACH,
        eye[2] + d[2] * REACH,
    ];
    let hit = outline_trace(w, eye, to);
    let at = hit.location;
    (!hit.miss && distance(eye, [at.x, at.y, at.z]) <= REACH).then_some(hit)
}
