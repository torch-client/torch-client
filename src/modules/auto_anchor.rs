use std::sync::Mutex;

use azalea::Client;
use azalea::block::BlockState;
use azalea::block::properties::Charges;
use azalea::entity::inventory::Inventory;
use azalea::movement::LastSentInput;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, ItemKind};
use azalea_world::World;

use super::crystal_aura::{self, Me, Rules, Scene, click_on, face_point};
use super::hotbar::{Restore, held_or_first};
use super::outline::{Outline, block_box};
use super::place::{self, Click, Fired, Want};
use super::registry::{Id, auto_anchor as setting};
use super::sent::{Look, distance, outline_trace, sent_view, view_vector};
use super::turn::SilentTurn;
use super::{Edge, Phase, Store, delay_ticks, roll, store};
use crate::play::interaction::{is_using_item, module_click_block, module_use_on};
use crate::play::placement::replaceable;
use crate::session::{InteractionHand, SharedMutex};
use crate::util::combat::ANCHOR_POWER;

pub(super) const REACH: f64 = 4.5;
const HALF_DIAGONAL: f64 = 0.87;
pub(super) const WEIGHS: usize = 24;
const CHARGE_TICKS: i64 = 20;
const OWNER: &str = "auto_anchor";
const BOX_ARGB: u32 = 0x2D0F_FFD3;

static EDGE: Edge = Edge::new(Id::AutoAnchor);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    aim: Option<[f64; 3]>,
    cell: Option<BlockPos>,
    silent: SilentTurn,
    turn: f32,
    next_place: i64,
    next_charge: i64,
    next_detonate: i64,
    restore: Option<Restore>,
    charged: Vec<(BlockPos, i64)>,
    gone: Vec<(BlockPos, i64)>,
    outline: Outline,
    feedback: super::feedback::Feedback,
    next_why: i64,
}

impl Run {
    const IDLE: Run = Run {
        aim: None,
        cell: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        next_place: 0,
        next_charge: 0,
        next_detonate: 0,
        restore: None,
        charged: Vec::new(),
        gone: Vec::new(),
        outline: Outline::new(OWNER, false),
        feedback: super::feedback::Feedback::NEW,
        next_why: 0,
    };

    fn idle(&mut self) {
        self.aim = None;
        self.cell = None;
    }

    fn face(&mut self, s: &Store, cell: BlockPos, aim: [f64; 3]) {
        if self.cell != Some(cell) {
            let (lo, hi) = s.range(setting::TURN);
            self.turn = roll(lo, hi);
            self.cell = Some(cell);
        }
        self.aim = Some(aim);
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoAnchor)
}

pub(super) fn working() -> bool {
    enabled() && RUN.lock().unwrap().cell.is_some()
}

pub fn masks_use() -> bool {
    enabled() && !is_using_item() && RUN.lock().unwrap().restore.is_some()
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let (aim, rate) = (run.aim, run.turn);
    run.silent.toward(
        bot,
        Look { yaw, pitch },
        flags,
        aim,
        rate,
        store().flag(setting::MOVE_FIX),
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
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    if !act(bot, shared, s, run, now) {
        run.idle();
        if !is_using_item() {
            Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
        }
    }
    let shown = if s.flag(setting::RENDER) {
        run.cell
    } else {
        None
    };
    run.outline.show(shown.map(block_box), BOX_ARGB);
}

struct Stock {
    anchor: Option<u8>,
    glowstone: Option<u8>,
    spare: Option<u8>,
}

impl Stock {
    fn read(shared: &SharedMutex, selected: u8, home: Option<u8>) -> Stock {
        let st = shared.lock().unwrap();
        let item = |i: u8| st.session.hotbar.get(i as usize).map_or("", |x| x.item);
        Stock {
            anchor: held_or_first(selected, |i| item(i) == "respawn_anchor"),
            glowstone: held_or_first(selected, |i| item(i) == "glowstone"),
            spare: held_or_first(home.unwrap_or(selected), |i| item(i) != "glowstone"),
        }
    }
}

enum Plan {
    Idle,
    Anchor {
        cell: BlockPos,
        charged: bool,
        aim: [f64; 3],
        hit: Option<BlockHitResult>,
    },
    Place {
        cell: BlockPos,
        aim: [f64; 3],
        ready: bool,
    },
}

fn act(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> bool {
    use crate::renderer::dimension::{Dimension, current};

    if current() == Dimension::Nether {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .once(shared, now, crate::lang::tr!("modmsg.auto_anchor.nether"));
        }
        return false;
    }
    if super::freecam::active()
        || is_using_item()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || crystal_aura::busy()
        || super::escape_web::busy()
    {
        return false;
    }
    let Some(me) = Me::read(bot, shared) else {
        return false;
    };
    let stock = Stock::read(shared, me.selected, run.restore.map(Restore::home));
    let (anchors, offhand_glowstone) = {
        let Ok(inv) = bot.component::<Inventory>() else {
            return false;
        };
        let menu = &inv.inventory_menu;
        let anchors = stock
            .anchor
            .and_then(|slot| menu.slot(InteractionHand::Main.menu_slot(slot)).cloned());
        (
            anchors,
            menu.slot(45)
                .is_some_and(|st| st.kind() == ItemKind::Glowstone),
        )
    };
    let feedback = s.flag(setting::FEEDBACK);
    if offhand_glowstone {
        if feedback {
            run.feedback
                .status(shared, now, crate::lang::tr!("modmsg.auto_anchor.offhand"));
        }
        return false;
    }
    let rules = Rules {
        power: ANCHOR_POWER,
        self_power: ANCHOR_POWER,
        target_range: s.num(setting::TARGET_RANGE) as f64,
        min_damage: s.num(setting::MIN_DAMAGE),
        max_self: s.num(setting::MAX_SELF),
        anti_suicide: s.flag(setting::ANTI_SUICIDE),
        face: None,
        difficulty: crystal_aura::difficulty(s.flag(setting::IGNORE_PEACEFUL)),
    };
    let scene = Scene::gather(bot, &me, &rules, REACH);
    if scene.targets.is_empty() {
        if feedback {
            let line =
                crate::lang::trf!("modmsg.blast.no_target", "AutoAnchor", rules.target_range);
            run.feedback.once(shared, now, line);
        }
        return false;
    }
    let shift = bot.component::<LastSentInput>().is_ok_and(|i| i.0.shift);
    let view = sent_view(bot);

    run.charged.retain(|&(_, at)| now - at < CHARGE_TICKS);
    let asking = feedback && now >= run.next_why && now >= run.next_place;
    let mut why: Option<String> = None;
    let plan = {
        let Ok(world) = bot.world() else {
            return false;
        };
        let w = world.read();
        run.gone.retain(|&(p, at)| {
            now - at < CHARGE_TICKS
                && w.get_block_state(p)
                    .is_some_and(|b| BlockKind::from(b) == BlockKind::RespawnAnchor)
        });
        let placing = anchors
            .as_ref()
            .filter(|_| now >= run.next_place && stock.glowstone.is_some());
        let plan = choose(&w, &scene, &me, &rules, &stock, placing, run, view, shift);
        if asking && matches!(plan, Plan::Idle) {
            why = if anchors.is_none() || stock.glowstone.is_none() {
                Some(crate::lang::tr!("modmsg.auto_anchor.missing").to_string())
            } else {
                let spots: Vec<_> = cells_around(me.eye, REACH + HALF_DIAGONAL)
                    .filter(|&c| {
                        w.get_block_state(c)
                            .is_some_and(|b| replaceable(b, BlockKind::RespawnAnchor) == Some(true))
                    })
                    .filter(|&c| !scene.occupied(&me, c))
                    .map(|c| (middle(c), Some(c)))
                    .collect();
                scene
                    .why(&w, &me, &rules, spots)
                    .map(|y| y.line("AutoAnchor", &rules))
            };
        }
        plan
    };

    match plan {
        Plan::Idle => {
            if asking {
                run.next_why = now + crystal_aura::WHY_TICKS;
                if let Some(line) = why {
                    run.feedback.status(shared, now, line);
                }
            }
            false
        }
        Plan::Anchor {
            cell,
            charged,
            aim,
            hit,
        } => {
            run.face(s, cell, aim);
            let (slot, next) = if charged {
                (stock.spare, run.next_detonate)
            } else {
                (stock.glowstone, run.next_charge)
            };
            let (Some(slot), Some(hit)) = (slot, hit) else {
                return true;
            };
            if now < next {
                return true;
            }
            if slot != me.selected {
                Restore::take(&mut run.restore, bot, me.selected, slot, now);
            }
            if charged {
                module_click_block(bot, shared, &hit);
                run.charged.retain(|&(p, _)| p != cell);
                run.gone.push((cell, now));
            } else {
                module_use_on(bot, shared, &hit, InteractionHand::Main);
                run.charged.push((cell, now));
                run.next_detonate = now + delay_ticks(s.range(setting::DETONATE_DELAY));
            }
            true
        }
        Plan::Place { cell, aim, ready } => {
            run.face(s, cell, aim);
            let Some(slot) = stock.anchor.filter(|_| ready) else {
                return true;
            };
            if slot != me.selected {
                Restore::take(&mut run.restore, bot, me.selected, slot, now);
            }
            if place::fire(bot, shared, &Want { cell, state: None }, REACH) == Fired::Placed {
                run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
                run.next_charge = now + delay_ticks(s.range(setting::CHARGE_DELAY));
            }
            true
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn choose(
    w: &World,
    scene: &Scene,
    me: &Me,
    rules: &Rules,
    stock: &Stock,
    placing: Option<&ItemStack>,
    run: &Run,
    view: Option<([f64; 3], Look)>,
    shift: bool,
) -> Plan {
    let mut found: Option<(f32, BlockPos, bool, [f64; 3])> = None;
    let mut open: Vec<(f32, BlockPos)> = Vec::new();
    for cell in cells_around(me.eye, REACH + HALF_DIAGONAL) {
        let Some(state) = w.get_block_state(cell) else {
            continue;
        };
        if BlockKind::from(state) == BlockKind::RespawnAnchor {
            if run.gone.iter().any(|&(p, _)| p == cell) {
                continue;
            }
            let charged = has_charge(state) || run.charged.iter().any(|&(p, _)| p == cell);
            if (if charged {
                stock.spare
            } else {
                stock.glowstone
            })
            .is_none()
            {
                continue;
            }
            let Some(aim) = face_point(w, me.eye, cell, REACH) else {
                continue;
            };
            let beat = found.as_ref().map_or(0.0, |f| f.0);
            if let Some(d) = scene.weigh(w, me, rules, middle(cell), Some(cell), beat) {
                found = Some((d, cell, charged, aim));
            }
        } else if placing.is_some() && replaceable(state, BlockKind::RespawnAnchor) == Some(true) {
            let bound = scene.bound(rules, middle(cell));
            if bound > 0.0 {
                open.push((bound, cell));
            }
        }
    }
    if let Some((_, cell, charged, aim)) = found {
        let hit = view
            .filter(|_| !shift)
            .and_then(|(eye, look)| click_on(w, eye, look, cell, REACH));
        return Plan::Anchor {
            cell,
            charged,
            aim,
            hit,
        };
    }
    let Some(stack) = placing else {
        return Plan::Idle;
    };
    open.sort_by(|a, b| b.0.total_cmp(&a.0));
    let kept = run
        .cell
        .and_then(|c| open.iter().position(|&(_, p)| p == c));
    if let Some(i) = kept {
        open[..=i].rotate_right(1);
    }
    let mut best: Option<(f32, BlockPos, Vec<Click>)> = None;
    let mut weighed = 0;
    for (i, &(bound, cell)) in open.iter().enumerate() {
        let beat = best.as_ref().map_or(0.0, |b| b.0);
        if weighed >= WEIGHS || bound <= beat {
            break;
        }
        if scene.occupied(me, cell) {
            continue;
        }
        weighed += 1;
        let Some(d) = scene.weigh(w, me, rules, middle(cell), Some(cell), beat) else {
            continue;
        };
        let clicks = place::candidates(w, me.eye, REACH, stack, &Want { cell, state: None }, true);
        if clicks.is_empty() {
            continue;
        }
        best = Some((d, cell, clicks));
        if i == 0 && kept.is_some() {
            break;
        }
    }
    match best {
        Some((_, cell, clicks)) => {
            let at = clicks[0].hit.location;
            Plan::Place {
                cell,
                aim: [at.x, at.y, at.z],
                ready: lands_on(w, view, &clicks),
            }
        }
        None => Plan::Idle,
    }
}

pub(super) fn lands_on(w: &World, view: Option<([f64; 3], Look)>, clicks: &[Click]) -> bool {
    let Some((eye, look)) = view else {
        return false;
    };
    let d = view_vector(look);
    let hit = outline_trace(w, eye, std::array::from_fn(|i| eye[i] + d[i] * REACH));
    !hit.miss
        && clicks
            .iter()
            .any(|c| c.hit.block_pos == hit.block_pos && c.hit.direction == hit.direction)
}

fn middle(cell: BlockPos) -> [f64; 3] {
    [
        f64::from(cell.x) + 0.5,
        f64::from(cell.y) + 0.5,
        f64::from(cell.z) + 0.5,
    ]
}

fn has_charge(state: BlockState) -> bool {
    state
        .property::<Charges>()
        .is_some_and(|c| c != Charges::_0)
}

fn cells_around(eye: [f64; 3], reach: f64) -> impl Iterator<Item = BlockPos> {
    let r = reach.ceil() as i32;
    let at = eye.map(|v| v.floor() as i32);
    (-r..=r)
        .flat_map(move |dx| {
            (-r..=r).flat_map(move |dy| {
                (-r..=r).map(move |dz| BlockPos::new(at[0] + dx, at[1] + dy, at[2] + dz))
            })
        })
        .filter(move |&cell| distance(eye, middle(cell)) <= reach)
}
